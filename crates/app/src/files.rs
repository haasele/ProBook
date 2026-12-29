//! What can be done with a repository file besides editing it: run, compare, history, move, delete.
use crate::app::{Doc, Gui, Request, Target};
use crate::icons;
use crate::theme::{c, radius, semibold};
use crate::widgets::{self, Kind};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self, FontId, Key, Margin, RichText, Sense, pos2, vec2};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NameFor {
    File,
    Folder,
    Rename,
}

pub enum FileDialog {
    /// `path` is the folder for new entries, or the entry to rename.
    Name {
        repo: String,
        path: String,
        what: NameFor,
        name: String,
        focus: bool,
    },
    Delete {
        repo: String,
        path: String,
    },
    Diff {
        title: String,
        lines: Option<Vec<String>>,
    },
    Timeline {
        doc: Doc,
        commits: Option<Vec<Value>>,
        selected: usize,
        asked: Option<String>,
        lines: Vec<String>,
    },
}

#[derive(Default)]
pub struct State {
    /// Repository, path and whether it was cut.
    pub clipboard: Option<(String, String, bool)>,
    pub compare: Option<Doc>,
    pub dialog: Option<FileDialog>,
}

/// Entries of the file and folder menus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileCmd {
    Side,
    Reveal,
    DefaultApp,
    Terminal,
    SelectCompare,
    Compare,
    Changes,
    History,
    Cut,
    Copy,
    Paste,
    CopyPath,
    CopyRelative,
    CopyRemote,
    Run,
    Tests,
    NewFile,
    NewFolder,
    Rename,
    Delete,
}

/// Quotes one word for a POSIX shell. `None` for names with control characters: typed into a
/// terminal they would act as keys.
pub fn quote(word: &str) -> Option<String> {
    if word.chars().any(char::is_control) {
        return None;
    }
    // A leading dash would be read as an option.
    let word = if word.starts_with('-') {
        format!("./{word}")
    } else {
        word.to_string()
    };
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@".contains(c));
    Some(if plain {
        word
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    })
}

/// Innermost folder above `file` (inside `root`) that has one of the files.
fn project(root: &Path, file: &Path, markers: &[&str]) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root))
        .find(|d| markers.iter().any(|m| d.join(m).is_file()))
        .map(Path::to_path_buf)
}

/// Folder and command that run a file or its tests.
pub fn runner(root: &Path, file: &Path, tests: bool) -> Option<(PathBuf, String)> {
    let ext = file.extension()?.to_string_lossy().to_lowercase();
    let here = file.parent()?.to_path_buf();
    let at = |dir: &Path| quote(&file.strip_prefix(dir).ok()?.to_string_lossy());
    let markers: &[&str] = match ext.as_str() {
        "py" => &["pyproject.toml", "pytest.ini", "setup.py"],
        "rs" => &["Cargo.toml"],
        "go" => &["go.mod"],
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" => &["package.json"],
        "java" | "kt" => &["pom.xml", "build.gradle", "build.gradle.kts"],
        "rb" => &["Gemfile"],
        "php" => &["composer.json"],
        "cs" => &[],
        _ => &[],
    };
    let project = project(root, file, markers);
    let dir = project.clone().unwrap_or_else(|| root.to_path_buf());
    let f = at(&dir)?;
    let folder = quote(&format!(
        "./{}",
        here.strip_prefix(&dir).ok()?.to_string_lossy()
    ))?;
    let uv = dir.join("uv.lock").is_file();
    let command = match (ext.as_str(), tests) {
        ("py", false) if uv => format!("uv run python {f}"),
        ("py", false) => format!("python3 {f}"),
        ("py", true) if uv => format!("uv run pytest {f}"),
        ("py", true) => format!("python3 -m pytest {f}"),
        ("rs", _) => {
            project.as_ref()?;
            if tests {
                "cargo test".into()
            } else {
                "cargo run".into()
            }
        }
        ("go", false) => format!("go run {folder}"),
        ("go", true) => format!("go test {folder}"),
        ("js" | "mjs" | "cjs" | "ts" | "mts", false) => format!("bun {f}"),
        ("ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts", true) => {
            project.as_ref()?;
            format!("bun run test {f}")
        }
        ("sh" | "bash", false) => format!("bash {f}"),
        ("rb", false) => format!("ruby {f}"),
        ("rb", true) => format!("bundle exec rspec {f}"),
        ("php", false) => format!("php {f}"),
        ("php", true) => format!("vendor/bin/phpunit {f}"),
        ("lua", false) => format!("lua {f}"),
        ("java", false) => format!("java {f}"),
        ("java" | "kt", true) => {
            if dir.join("pom.xml").is_file() {
                "mvn test".into()
            } else {
                "gradle test".into()
            }
        }
        ("cs", _) => {
            if tests {
                "dotnet test".into()
            } else {
                "dotnet run".into()
            }
        }
        _ => return None,
    };
    Some((dir, command))
}

/// Opens a file or folder in the program the system has for it.
pub fn open_default(target: &Path) -> Result<()> {
    let mut child = crate::platform::command(crate::platform::opener())
        .arg(target)
        .spawn()
        .with_context(|| format!("{} could not be opened", target.display()))?;
    // Waited for elsewhere, otherwise every opened file leaves a dead process behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The text of a file outside the notebook, such as a library a definition leads to.
pub fn read_external(path: &Path) -> Result<String> {
    const LIMIT: u64 = 20_000_000;
    let about = || format!("{} could not be read", path.display());
    let meta = std::fs::metadata(path).with_context(about)?;
    ensure!(meta.is_file(), "{} is not a file", path.display());
    ensure!(
        meta.len() < LIMIT,
        "{} is too big to be shown",
        path.display()
    );
    let bytes = std::fs::read(path).with_context(about)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl Gui {
    pub fn run_file(&mut self, doc: &Doc, tests: bool) {
        let Doc::File { repo, path } = doc else {
            return;
        };
        let (Some(root), Some(file)) = (self.repo_root(repo), self.doc_file(doc)) else {
            return;
        };
        if let Some(i) = self.tabs.iter().position(|t| t.doc == *doc) {
            self.save(i);
        }
        match runner(&root, &file, tests) {
            Some((dir, command)) => self.run_in_terminal(&dir, Some(&command)),
            None => {
                self.status = format!(
                    "ProBook doesn't know how to {} {}",
                    if tests { "test" } else { "run" },
                    path.rsplit('/').next().unwrap_or(path)
                )
            }
        }
    }

    pub fn open_changes(&mut self, doc: &Doc) {
        let Doc::File { repo, path } = doc else {
            return;
        };
        self.save_all();
        self.files.dialog = Some(FileDialog::Diff {
            title: format!("Changes in {path} since the last commit"),
            lines: None,
        });
        self.send(
            Request::FileDiff,
            "file.changes",
            json!({"repo": repo, "path": path}),
        );
    }

    pub fn open_timeline(&mut self, doc: &Doc) {
        let Doc::File { repo, path } = doc else {
            return;
        };
        self.files.dialog = Some(FileDialog::Timeline {
            doc: doc.clone(),
            commits: None,
            selected: 0,
            asked: None,
            lines: vec![],
        });
        self.send(
            Request::FileHistory,
            "file.history",
            json!({"repo": repo, "path": path}),
        );
    }

    pub fn file_reply(&mut self, request: &Request, result: &Value) {
        let diff: Vec<String> = result["diff"]
            .as_str()
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        match (request, &mut self.files.dialog) {
            (Request::FileDiff, Some(FileDialog::Diff { lines, .. })) => *lines = Some(diff),
            (Request::FileHistory, Some(FileDialog::Timeline { commits, .. })) => {
                *commits = Some(result["commits"].as_array().cloned().unwrap_or_default())
            }
            (Request::FileCommit(id), Some(FileDialog::Timeline { asked, lines, .. }))
                if asked.as_ref() == Some(id) =>
            {
                *lines = diff
            }
            _ => {}
        }
    }

    pub fn file_command(&mut self, cmd: FileCmd, repo: String, path: String, folder: bool) {
        let doc = Doc::File {
            repo: repo.clone(),
            path: path.clone(),
        };
        let full = self.doc_path(&doc);
        // New and pasted entries go into the folder itself, or next to the file.
        let parent = if folder {
            path.clone()
        } else {
            path.rsplit_once('/')
                .map_or(String::new(), |(p, _)| p.to_string())
        };
        match cmd {
            FileCmd::Side => {
                self.open(doc.clone());
                if let Some((g, _)) = self.locate(&doc) {
                    self.move_doc(&doc, Target::Split(g, true));
                }
            }
            FileCmd::Reveal | FileCmd::DefaultApp => {
                let file = full.as_deref();
                let target = if cmd == FileCmd::Reveal && !folder {
                    file.and_then(Path::parent)
                } else {
                    file
                };
                if let Some(target) = target {
                    self.open_default(target);
                }
            }
            FileCmd::Terminal => {
                let dir = if folder {
                    full
                } else {
                    full.and_then(|p| p.parent().map(Path::to_path_buf))
                };
                if let Some(d) = dir {
                    self.run_in_terminal(&d, None);
                }
            }
            FileCmd::SelectCompare => {
                self.files.compare = Some(doc);
                self.status =
                    format!("{path} selected. Pick \"Compare with selected\" on another file.");
            }
            FileCmd::Compare => {
                if let Some(Doc::File { repo: ar, path: ap }) = self.files.compare.clone() {
                    self.files.dialog = Some(FileDialog::Diff {
                        title: format!("{ap} compared with {path}"),
                        lines: None,
                    });
                    self.send(
                        Request::FileDiff,
                        "file.compare",
                        json!({"a_repo": ar, "a_path": ap, "b_repo": repo, "b_path": path}),
                    );
                }
            }
            FileCmd::Changes => self.open_changes(&doc),
            FileCmd::History => self.open_timeline(&doc),
            FileCmd::Cut | FileCmd::Copy => {
                self.files.clipboard = Some((repo, path, cmd == FileCmd::Cut));
                self.status = if cmd == FileCmd::Cut {
                    "Cut. Paste it on a folder."
                } else {
                    "Copied. Paste it on a folder."
                }
                .into();
            }
            FileCmd::Paste => {
                let Some((from_repo, from, cut)) = self.files.clipboard.clone() else {
                    return;
                };
                if from_repo != repo {
                    self.status = "Files can only be pasted inside the same repository".into();
                    return;
                }
                if cut {
                    self.files.clipboard = None;
                    let leaf = from.rsplit('/').next().unwrap_or(&from);
                    let new = if parent.is_empty() {
                        leaf.to_string()
                    } else {
                        format!("{parent}/{leaf}")
                    };
                    self.rename_file(Doc::File { repo, path: from }, new);
                } else {
                    self.send(
                        Request::FileOp(None),
                        "file.copy",
                        json!({"repo": repo, "path": from, "folder": parent}),
                    );
                }
            }
            FileCmd::CopyPath => {
                if let Some(p) = full {
                    self.copy(p.to_string_lossy().into_owned(), "Path copied");
                }
            }
            FileCmd::CopyRelative => self.copy(path, "Path copied"),
            FileCmd::CopyRemote => self.send(
                Request::RemoteUrl,
                "file.remote_url",
                json!({"repo": repo, "path": path}),
            ),
            FileCmd::Run => self.run_file(&doc, false),
            FileCmd::Tests => self.run_file(&doc, true),
            FileCmd::NewFile | FileCmd::NewFolder => {
                let what = if cmd == FileCmd::NewFile {
                    NameFor::File
                } else {
                    NameFor::Folder
                };
                self.files.dialog = Some(FileDialog::Name {
                    repo,
                    path: parent,
                    what,
                    name: String::new(),
                    focus: true,
                });
            }
            FileCmd::Rename => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                self.files.dialog = Some(FileDialog::Name {
                    repo,
                    path,
                    what: NameFor::Rename,
                    name,
                    focus: true,
                });
            }
            FileCmd::Delete => self.files.dialog = Some(FileDialog::Delete { repo, path }),
        }
    }

    pub fn file_menu(&self, ui: &mut egui::Ui, folder: bool) -> Option<FileCmd> {
        let mut out = None;
        let mut item = |ui: &mut egui::Ui, cmd: FileCmd, icon: char, label: &str| {
            if widgets::menu_item(ui, icon, label, cmd == FileCmd::Delete).clicked() {
                out = Some(cmd);
                ui.close();
            }
        };
        if folder {
            item(ui, FileCmd::NewFile, icons::NOTE_ADD, "New file…");
            item(
                ui,
                FileCmd::NewFolder,
                icons::CREATE_NEW_FOLDER,
                "New folder…",
            );
            ui.separator();
        } else {
            item(
                ui,
                FileCmd::Side,
                icons::SPLITSCREEN_RIGHT,
                "Open to the side",
            );
            item(
                ui,
                FileCmd::DefaultApp,
                icons::OPEN_IN_BROWSER,
                "Open in default app",
            );
        }
        item(
            ui,
            FileCmd::Reveal,
            icons::FOLDER_OPEN,
            if folder {
                "Open folder"
            } else {
                "Open containing folder"
            },
        );
        item(
            ui,
            FileCmd::Terminal,
            icons::TERMINAL,
            "Open in integrated terminal",
        );
        ui.separator();
        if !folder {
            item(
                ui,
                FileCmd::SelectCompare,
                icons::SWAP_HORIZ,
                "Select for compare",
            );
            if self.files.compare.is_some() {
                item(
                    ui,
                    FileCmd::Compare,
                    icons::SWAP_HORIZ,
                    "Compare with selected",
                );
            }
            item(ui, FileCmd::Changes, icons::COMMIT, "Open changes");
            item(ui, FileCmd::History, icons::HISTORY, "File history");
            ui.separator();
        }
        item(ui, FileCmd::Cut, icons::CONTENT_CUT, "Cut");
        item(ui, FileCmd::Copy, icons::FOLDER_COPY, "Copy");
        if self.files.clipboard.is_some() {
            item(ui, FileCmd::Paste, icons::CONTENT_PASTE, "Paste");
        }
        ui.separator();
        item(ui, FileCmd::CopyPath, icons::CONTENT_COPY, "Copy path");
        item(
            ui,
            FileCmd::CopyRelative,
            icons::CONTENT_COPY,
            "Copy relative path",
        );
        if !folder {
            item(ui, FileCmd::CopyRemote, icons::LINK, "Copy remote file URL");
            ui.separator();
            item(ui, FileCmd::Run, icons::PLAY_ARROW, "Run file in terminal");
            item(ui, FileCmd::Tests, icons::TASK_ALT, "Run tests");
        }
        ui.separator();
        item(
            ui,
            FileCmd::Rename,
            icons::DRIVE_FILE_RENAME_OUTLINE,
            "Rename…",
        );
        item(ui, FileCmd::Delete, icons::DELETE, "Delete");
        out
    }

    pub fn file_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.files.dialog.take() else {
            return;
        };
        let wide = matches!(
            dialog,
            FileDialog::Diff { .. } | FileDialog::Timeline { .. }
        );
        let screen = ctx.content_rect().size();
        let size = if wide {
            vec2((screen.x - 80.0).min(1200.0), (screen.y - 110.0).min(820.0))
        } else {
            vec2(460.0, 0.0)
        };
        let frame = egui::Frame::new()
            .fill(c::overlay())
            .corner_radius(radius(28.0))
            .inner_margin(Margin::same(24))
            .shadow(egui::Shadow {
                offset: [0, 8],
                blur: 32,
                spread: 0,
                color: egui::Color32::from_black_alpha(120),
            });
        let mut done = false;
        let mut submit: Option<(String, String, NameFor, String)> = None;
        let mut delete: Option<(String, String)> = None;
        let mut commit: Option<(String, String, String)> = None;
        let modal = egui::Modal::new(egui::Id::unique("file-dialog"))
            .frame(frame)
            .backdrop_color(c::SCRIM)
            .show(ctx, |ui| {
                ui.set_width(size.x);
                match &mut dialog {
                    FileDialog::Name {
                        repo,
                        path,
                        what,
                        name,
                        focus,
                    } => {
                        let (icon, title, action) = match what {
                            NameFor::File => (icons::NOTE_ADD, "New file", "Create"),
                            NameFor::Folder => (icons::CREATE_NEW_FOLDER, "New folder", "Create"),
                            NameFor::Rename => {
                                (icons::DRIVE_FILE_RENAME_OUTLINE, "Rename", "Rename")
                            }
                        };
                        widgets::dialog_title(ui, icon, title);
                        let place = if *what == NameFor::Rename {
                            path.rsplit_once('/').map_or("", |(p, _)| p)
                        } else {
                            path.as_str()
                        };
                        widgets::supporting(
                            ui,
                            &format!(
                                "In {repo}{}{place}",
                                if place.is_empty() { "" } else { "/" }
                            ),
                        );
                        ui.add_space(8.0);
                        let field = widgets::text_field(ui, name, "Name", icon, "file-name");
                        if std::mem::take(focus) {
                            field.request_focus();
                        }
                        let go = ui.input(|i| i.key_pressed(Key::Enter));
                        widgets::dialog_actions(ui, |ui| {
                            let ok = !name.trim().is_empty();
                            if ui
                                .add_enabled_ui(ok, |ui| {
                                    widgets::button(ui, action, Some(icons::CHECK), Kind::Filled)
                                        .clicked()
                                })
                                .inner
                                || (go && ok)
                            {
                                submit = Some((
                                    repo.clone(),
                                    path.clone(),
                                    *what,
                                    name.trim().trim_matches('/').to_string(),
                                ));
                                done = true;
                            }
                            done |= widgets::button(ui, "Cancel", None, Kind::Text).clicked();
                        });
                    }
                    FileDialog::Delete { repo, path } => {
                        widgets::dialog_title(ui, icons::DELETE, "Move to trash?");
                        widgets::supporting(ui, &format!("{repo}/{path}"));
                        widgets::supporting(
                            ui,
                            "You can restore it from the trash of your desktop.",
                        );
                        widgets::dialog_actions(ui, |ui| {
                            if widgets::button(
                                ui,
                                "Move to trash",
                                Some(icons::DELETE),
                                Kind::Filled,
                            )
                            .clicked()
                            {
                                delete = Some((repo.clone(), path.clone()));
                                done = true;
                            }
                            done |= widgets::button(ui, "Cancel", None, Kind::Text).clicked();
                        });
                    }
                    FileDialog::Diff { title, lines } => {
                        ui.set_height(size.y);
                        done = head(ui, icons::COMMIT, title);
                        match lines {
                            Some(l) => Self::diff_lines(ui, l, "file-diff", "No differences"),
                            None => {
                                ui.centered_and_justified(|ui| ui.spinner());
                            }
                        }
                    }
                    FileDialog::Timeline {
                        doc,
                        commits,
                        selected,
                        asked,
                        lines,
                    } => {
                        ui.set_height(size.y);
                        done = head(ui, icons::HISTORY, &format!("History of {}", doc.title()));
                        let Some(commits) = commits else {
                            ui.centered_and_justified(|ui| ui.spinner());
                            return;
                        };
                        let area = ui.available_rect_before_wrap();
                        let (list, right) = area
                            .split_left_right_at_x(area.left() + (area.width() * 0.32).min(340.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                            if commits.is_empty() {
                                ui.label(
                                    RichText::new("No commit contains this file yet.")
                                        .color(c::on_surface_variant()),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .id_salt("timeline")
                                .auto_shrink(false)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for (n, co) in commits.iter().enumerate() {
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width() - 8.0, 44.0),
                                            Sense::click(),
                                        );
                                        if n == *selected || resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                radius(10.0),
                                                if n == *selected {
                                                    c::secondary_container()
                                                } else {
                                                    c::on_surface().gamma_multiply(0.06)
                                                },
                                            );
                                        }
                                        let line = |text: String, font: FontId, color, y: f32| {
                                            let mut job = egui::text::LayoutJob::simple_singleline(
                                                text, font, color,
                                            );
                                            job.wrap = egui::text::TextWrapping::truncate_at_width(
                                                r.width() - 20.0,
                                            );
                                            let g = ui.painter().layout_job(job);
                                            ui.painter().galley(
                                                pos2(r.left() + 10.0, r.top() + y),
                                                g,
                                                color,
                                            );
                                        };
                                        line(
                                            co["subject"].as_str().unwrap_or_default().to_string(),
                                            FontId::new(13.0, semibold()),
                                            c::on_surface(),
                                            6.0,
                                        );
                                        line(
                                            format!(
                                                "{}, {}",
                                                co["author"].as_str().unwrap_or_default(),
                                                co["date"].as_str().unwrap_or_default()
                                            ),
                                            FontId::new(11.5, egui::FontFamily::Proportional),
                                            c::on_surface_variant(),
                                            24.0,
                                        );
                                        if resp.clicked() {
                                            *selected = n;
                                        }
                                    }
                                });
                        });
                        if let (Some(co), Doc::File { repo, .. }) = (commits.get(*selected), &*doc)
                        {
                            let id = co["id"].as_str().unwrap_or_default().to_string();
                            if asked.as_ref() != Some(&id) {
                                *asked = Some(id.clone());
                                lines.clear();
                                commit = Some((
                                    repo.clone(),
                                    id,
                                    co["path"].as_str().unwrap_or_default().to_string(),
                                ));
                            }
                        }
                        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                            Self::diff_lines(ui, lines, "timeline-diff", "Loading…")
                        });
                    }
                }
            });
        if let Some((repo, id, path)) = commit {
            self.send(
                Request::FileCommit(id.clone()),
                "commit.diff",
                json!({"repo": repo, "id": id, "path": path}),
            );
        }
        if let Some((repo, path)) = delete {
            for doc in self.docs_below(&repo, &path) {
                self.close_doc(&doc, true);
            }
            self.send(
                Request::FileOp(None),
                "file.delete",
                json!({"repo": repo, "path": path}),
            );
        }
        if let Some((repo, path, what, name)) = submit {
            match what {
                NameFor::Rename => {
                    let new = path
                        .rsplit_once('/')
                        .map_or(name.clone(), |(p, _)| format!("{p}/{name}"));
                    self.rename_file(Doc::File { repo, path }, new);
                }
                _ => {
                    let new = if path.is_empty() {
                        name
                    } else {
                        format!("{path}/{name}")
                    };
                    let folder = what == NameFor::Folder;
                    let made = Doc::File {
                        repo: repo.clone(),
                        path: new.clone(),
                    };
                    // The answer opens the new file.
                    self.send(
                        Request::FileOp((!folder).then(|| (made.clone(), made))),
                        "file.create",
                        json!({"repo": repo, "path": new, "folder": folder}),
                    );
                }
            }
        }
        if !done && !modal.should_close() {
            self.files.dialog = Some(dialog);
        }
    }

    /// Open documents that are this file or lie in this folder.
    pub fn docs_below(&self, repo: &str, path: &str) -> Vec<Doc> {
        let prefix = format!("{path}/");
        self.tabs.iter().map(|t| t.doc.clone()).filter(|d| matches!(d, Doc::File { repo: r, path: p } if r == repo && (p == path || p.starts_with(&prefix)))).collect()
    }
}

fn head(ui: &mut egui::Ui, icon: char, title: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icon)
                .font(crate::theme::icon_font(false, 20.0))
                .color(c::primary()),
        );
        ui.label(RichText::new(title).font(FontId::new(16.0, semibold())));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::icon_button_sm(ui, icons::CLOSE, "Close (Esc)", Kind::Standard).clicked()
        })
        .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_files_say_why_they_cannot_be_read() {
        let dir = std::env::temp_dir().join(format!("probook-external-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lib.py");
        std::fs::write(&file, "x = 1\n").unwrap();
        assert_eq!(read_external(&file).unwrap(), "x = 1\n");
        let missing = read_external(&dir.join("gone.py")).unwrap_err();
        assert!(format!("{missing:#}").contains("gone.py"));
        assert!(
            read_external(&dir)
                .unwrap_err()
                .to_string()
                .contains("not a file")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shell_words_are_quoted() {
        assert_eq!(quote("src/a.py").as_deref(), Some("src/a.py"));
        assert_eq!(quote("my file.py").as_deref(), Some("'my file.py'"));
        assert_eq!(
            quote("a';rm -rf ~;'.py").as_deref(),
            Some("'a'\\'';rm -rf ~;'\\''.py'")
        );
        assert_eq!(quote("-c").as_deref(), Some("./-c"));
        assert_eq!(quote("$(x)").as_deref(), Some("'$(x)'"));
        assert_eq!(quote("a\nb"), None);
        assert_eq!(quote("a\u{3}b"), None);
    }

    #[test]
    fn runners_use_the_project() {
        let dir = std::env::temp_dir().join(format!("probook-runner-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("app/tests"));
        let _ = std::fs::write(dir.join("app/pyproject.toml"), "");
        let run = |f: &str, t: bool| runner(&dir, &dir.join(f), t);
        assert_eq!(
            run("app/tests/x.py", true),
            Some((dir.join("app"), "python3 -m pytest tests/x.py".into()))
        );
        let _ = std::fs::write(dir.join("app/uv.lock"), "");
        assert_eq!(
            run("app/tests/x.py", true),
            Some((dir.join("app"), "uv run pytest tests/x.py".into()))
        );
        assert_eq!(
            run("a b.sh", false),
            Some((dir.clone(), "bash 'a b.sh'".into()))
        );
        assert_eq!(run("x.rs", false), None); // no Cargo.toml
        assert_eq!(run("x.txt", false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
