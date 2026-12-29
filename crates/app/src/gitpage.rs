//! Git management tab: branch, remote actions, staging, commit and working-tree diffs.
use crate::app::{Gui, Request};
use crate::icons;
use crate::theme::{c, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Status {
    pub loaded_for: Option<Option<String>>,
    pub data: Value,
    pub message: String,
    pub new_branch: String,
    /// 0 closed, 1 new branch, 2 add remote.
    pub panel: u8,
    /// (path, staged) of the file whose diff is shown.
    pub file: Option<(String, bool)>,
    pub diff: Vec<String>,
    /// Collapsed sections: repositories, changes.
    pub collapsed: [bool; 2],
}

fn kind_label(code: &str, untracked: bool) -> (&'static str, egui::Color32) {
    if untracked {
        return ("U", c::primary());
    }
    match code {
        "A" => ("A", super::graph::good()),
        "D" => ("D", c::error()),
        "R" => ("R", c::tertiary()),
        _ => ("M", c::warn()),
    }
}

impl Gui {
    fn git_repo(&self) -> Option<String> {
        self.graph.repo.clone()
    }

    pub fn git_reload(&mut self) {
        self.git.loaded_for = None;
    }

    /// Runs a write action and refreshes status, history and the sync badge afterwards.
    fn git_do(&mut self, method: &str, params: Value) {
        self.status = "Working…".into();
        self.send(Request::GitDone, method, params);
    }

    pub fn git_reply(&mut self, request: &Request, result: &Value) {
        match request {
            Request::GitStatus(repo) if *repo == self.git_repo() => {
                self.git.data = result.clone();
                self.git.loaded_for = Some(repo.clone());
                // Keep the diff in sync with what still exists.
                if let Some((p, _)) = &self.git.file {
                    let still = result["files"]
                        .as_array()
                        .is_some_and(|f| f.iter().any(|e| e["path"].as_str() == Some(p)));
                    if !still {
                        self.git.file = None;
                        self.git.diff.clear();
                    }
                }
            }
            Request::GitDiff(path) if self.git.file.as_ref().is_some_and(|(p, _)| p == path) => {
                self.git.diff = result["diff"]
                    .as_str()
                    .unwrap_or_default()
                    .lines()
                    .map(String::from)
                    .collect();
            }
            Request::GitDone => {
                if let Some(m) = result["message"].as_str().filter(|m| !m.is_empty()) {
                    self.status = m.into();
                }
                self.git.loaded_for = None;
                self.graph.loaded_for = None;
                self.blame_asked.clear();
                self.refresh_tree();
            }
            _ => {}
        }
    }

    /// Small caps section header with a fold chevron, like VS Code's side bar.
    fn section(ui: &mut egui::Ui, title: &str, count: Option<usize>, folded: &mut bool) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, radius(6.0), c::on_surface().gamma_multiply(0.05));
        }
        widgets::paint_icon(
            ui.painter(),
            egui::pos2(rect.left() + 12.0, rect.center().y),
            if *folded {
                icons::CHEVRON_RIGHT
            } else {
                icons::EXPAND_MORE
            },
            16.0,
            c::outline(),
            false,
        );
        let g = ui.painter().layout_no_wrap(
            title.to_uppercase(),
            egui::FontId::new(11.5, semibold()),
            c::on_surface(),
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0),
            g.clone(),
            c::on_surface(),
        );
        if let Some(n) = count.filter(|n| *n > 0) {
            let b = ui.painter().layout_no_wrap(
                n.to_string(),
                egui::FontId::new(11.0, semibold()),
                c::on_primary(),
            );
            let chip = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 26.0 + g.size().x + 18.0, rect.center().y),
                b.size() + vec2(12.0, 4.0),
            );
            ui.painter().rect_filled(chip, radius(9.0), c::primary());
            ui.painter()
                .galley(chip.center() - b.size() / 2.0, b, c::on_primary());
        }
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *folded = !*folded;
        }
    }

    /// Left column of the Git page: repositories, and for the Changes tab the commit box and files.
    /// Returns nothing; actions are sent from here.
    pub fn git_left(&mut self, ui: &mut egui::Ui, with_changes: bool) {
        let repo = self.git_repo();
        if self.git.loaded_for.as_ref() != Some(&repo)
            && !self.backend_down
            && !self.waiting(|r| matches!(r, Request::GitStatus(_)))
        {
            self.send(
                Request::GitStatus(repo.clone()),
                "git.status",
                json!({"repo": repo}),
            );
        }
        let data = self.git.data.clone();
        let branch = data["branch"].as_str().map(String::from);
        let remote = data["remote"].as_bool().unwrap_or(false);
        let (ahead, behind) = (
            data["ahead"].as_u64().unwrap_or(0),
            data["behind"].as_u64().unwrap_or(0),
        );
        let files: Vec<Value> = data["files"].as_array().cloned().unwrap_or_default();
        let branches: Vec<String> = data["branches"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b.as_str().map(String::from))
            .collect();
        let repos: Vec<(String, u64)> = self
            .repos
            .iter()
            .filter_map(|r| {
                Some((
                    r["name"].as_str()?.to_string(),
                    r["changes"].as_u64().unwrap_or(0),
                ))
            })
            .collect();
        let mut stage: Vec<(String, bool)> = Vec::new();
        let mut open_diff: Option<(String, bool)> = None;
        let mut action: Option<&str> = None;
        let mut switch: Option<(String, bool)> = None;
        let mut commit = false;
        let mut remote_url: Option<String> = None;
        let mut pick: Option<Option<String>> = None;
        let staged: Vec<&Value> = files
            .iter()
            .filter(|f| f["staged"].as_str().is_some_and(|s| !s.is_empty()))
            .collect();
        let changed: Vec<&Value> = files
            .iter()
            .filter(|f| {
                f["unstaged"].as_str().is_some_and(|s| !s.is_empty())
                    || f["untracked"].as_bool() == Some(true)
            })
            .collect();
        let mut collapsed = self.git.collapsed;

        egui::ScrollArea::vertical()
            .id_salt("git-left")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                Self::section(ui, "Repositories", Some(repos.len() + 1), &mut collapsed[0]);
                if !collapsed[0] {
                    let mut rows: Vec<(Option<String>, String, u64)> =
                        vec![(None, "Notebook".into(), self.vault_changes)];
                    rows.extend(
                        repos
                            .iter()
                            .map(|(n, ch)| (Some(n.clone()), n.clone(), *ch)),
                    );
                    for (key, label, changes) in rows {
                        let selected = self.graph.repo == key;
                        let (rect, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                        if selected {
                            ui.painter()
                                .rect_filled(rect, radius(6.0), c::secondary_container());
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                radius(6.0),
                                c::on_surface().gamma_multiply(0.05),
                            );
                        }
                        let fg = if selected {
                            c::on_secondary_container()
                        } else {
                            c::on_surface()
                        };
                        let glyph = crate::lucide::glyph(if key.is_none() {
                            "notebook"
                        } else {
                            "git-fork"
                        })
                        .unwrap_or(' ');
                        ui.painter().text(
                            egui::pos2(rect.left() + 22.0, rect.center().y),
                            egui::Align2::CENTER_CENTER,
                            glyph,
                            crate::lucide::font(15.0),
                            if selected { fg } else { c::primary() },
                        );
                        let mut x = rect.right() - 10.0;
                        if changes > 0 {
                            let b = ui.painter().layout_no_wrap(
                                changes.to_string(),
                                egui::FontId::new(11.0, semibold()),
                                c::on_primary(),
                            );
                            let chip = egui::Rect::from_center_size(
                                egui::pos2(x - b.size().x / 2.0 - 6.0, rect.center().y),
                                b.size() + vec2(12.0, 4.0),
                            );
                            ui.painter().rect_filled(chip, radius(9.0), c::primary());
                            ui.painter()
                                .galley(chip.center() - b.size() / 2.0, b, c::on_primary());
                            x = chip.left() - 6.0;
                        }
                        if selected && let Some(b) = &branch {
                            let g = ui.painter().layout_no_wrap(
                                b.clone(),
                                egui::FontId::new(11.5, egui::FontFamily::Proportional),
                                fg.gamma_multiply(0.8),
                            );
                            ui.painter().galley(
                                egui::pos2(x - g.size().x, rect.center().y - g.size().y / 2.0),
                                g.clone(),
                                fg.gamma_multiply(0.8),
                            );
                            x -= g.size().x + 8.0;
                        }
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            label.clone(),
                            egui::FontId::new(
                                13.5,
                                if selected {
                                    semibold()
                                } else {
                                    egui::FontFamily::Proportional
                                },
                            ),
                            fg,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                            (x - rect.left() - 40.0).max(30.0),
                        );
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(
                            egui::pos2(rect.left() + 38.0, rect.center().y - g.size().y / 2.0),
                            g,
                            fg,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && !selected
                        {
                            pick = Some(key.clone());
                        }
                        if selected {
                            // Branch, sync state and remote actions of the selected repository.
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_space(30.0);
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let name = branch.clone().unwrap_or_else(|| "detached".into());
                                let b = widgets::button(
                                    ui,
                                    &name,
                                    Some(icons::FORK_RIGHT),
                                    Kind::Tonal,
                                );
                                egui::Popup::menu(&b)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        widgets::menu(ui, widgets::MENU);
                                        for n in &branches {
                                            if widgets::menu_choice(
                                                ui,
                                                icons::FORK_RIGHT,
                                                n,
                                                branch.as_deref() == Some(n),
                                            )
                                            .clicked()
                                                && branch.as_deref() != Some(n)
                                            {
                                                switch = Some((n.clone(), false));
                                                ui.close();
                                            }
                                        }
                                    });
                                if widgets::icon_button_sm(
                                    ui,
                                    icons::ADD,
                                    "New branch",
                                    Kind::Standard,
                                )
                                .clicked()
                                {
                                    self.git.panel = if self.git.panel == 1 { 0 } else { 1 };
                                    self.git.new_branch.clear();
                                }
                                if remote {
                                    ui.add_enabled_ui(true, |ui| {
                                        if widgets::icon_button_sm(
                                            ui,
                                            icons::REFRESH,
                                            "Fetch",
                                            Kind::Standard,
                                        )
                                        .clicked()
                                        {
                                            action = Some("fetch");
                                        }
                                        if widgets::icon_button_sm(
                                            ui,
                                            icons::CLOUD_DOWNLOAD,
                                            &format!("Pull ({behind} behind)"),
                                            Kind::Standard,
                                        )
                                        .clicked()
                                        {
                                            action = Some("pull");
                                        }
                                        if widgets::icon_button_sm(
                                            ui,
                                            icons::CLOUD_UPLOAD,
                                            &format!("Push ({ahead} ahead)"),
                                            Kind::Standard,
                                        )
                                        .clicked()
                                        {
                                            action = Some("push");
                                        }
                                    });
                                    if ahead + behind > 0 {
                                        ui.label(
                                            RichText::new(format!("↑{ahead} ↓{behind}"))
                                                .size(12.0)
                                                .color(c::on_surface_variant()),
                                        );
                                    }
                                } else if widgets::button(
                                    ui,
                                    "Add remote…",
                                    Some(icons::LINK),
                                    Kind::Text,
                                )
                                .clicked()
                                {
                                    self.git.panel = if self.git.panel == 2 { 0 } else { 2 };
                                    self.git.new_branch.clear();
                                }
                                let auto = self.auto_update;
                                if widgets::icon_toggle(
                                    ui,
                                    icons::SYNC,
                                    if auto {
                                        "Automatic fetching is on"
                                    } else {
                                        "Automatic fetching is off"
                                    },
                                    Kind::Standard,
                                    auto,
                                    None,
                                )
                                .clicked()
                                {
                                    self.auto_update = !auto;
                                }
                            });
                            if self.git.panel != 0 {
                                ui.add_space(4.0);
                                let (hint, icon, go, salt) = if self.git.panel == 1 {
                                    (
                                        "New branch name",
                                        icons::FORK_RIGHT,
                                        "Create and switch",
                                        "git-new-branch",
                                    )
                                } else {
                                    (
                                        "https://… or git@host:owner/repo.git",
                                        icons::LINK,
                                        "Add remote",
                                        "git-new-remote",
                                    )
                                };
                                let field = widgets::text_field(
                                    ui,
                                    &mut self.git.new_branch,
                                    hint,
                                    icon,
                                    salt,
                                );
                                let value = self.git.new_branch.trim().to_string();
                                let enter = field.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                ui.horizontal(|ui| {
                                    ui.add_enabled_ui(!value.is_empty(), |ui| {
                                        if widgets::button(ui, go, None, Kind::Filled).clicked()
                                            || (enter && !value.is_empty())
                                        {
                                            if self.git.panel == 1 {
                                                switch = Some((value.clone(), true));
                                            } else {
                                                remote_url = Some(value.clone());
                                            }
                                            self.git.panel = 0;
                                            self.git.new_branch.clear();
                                        }
                                    });
                                    if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                                        self.git.panel = 0;
                                    }
                                });
                            }
                            ui.add_space(8.0);
                        }
                    }
                }
                ui.add_space(6.0);
                if !with_changes {
                    return;
                }
                Self::section(ui, "Changes", Some(files.len()), &mut collapsed[1]);
                if collapsed[1] {
                    return;
                }
                ui.add_space(4.0);
                let message = &mut self.git.message;
                let edit = ui.add(
                    egui::TextEdit::multiline(message)
                        .hint_text("Message (Ctrl+Enter to commit)")
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                let ready = !staged.is_empty() && !self.git.message.trim().is_empty();
                if edit.has_focus()
                    && ready
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
                {
                    commit = true;
                }
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(ready, |ui| {
                        let w = ui.available_width() - 112.0;
                        ui.allocate_ui(vec2(w, 36.0), |ui| {
                            ui.set_width(w);
                            let label = if staged.is_empty() {
                                "Commit".to_string()
                            } else {
                                format!("Commit {}", staged.len())
                            };
                            let why = if staged.is_empty() {
                                "Stage a change first"
                            } else {
                                "Write a message first"
                            };
                            if widgets::button(ui, &label, Some(icons::CHECK), Kind::Filled)
                                .on_disabled_hover_text(why)
                                .clicked()
                            {
                                commit = true;
                            }
                        });
                    });
                    ui.add_enabled_ui(!changed.is_empty(), |ui| {
                        if widgets::button(ui, "Stage all", None, Kind::Text).clicked() {
                            for f in &changed {
                                stage.push((f["path"].as_str().unwrap_or_default().into(), true));
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                let current = self.git.file.clone();
                let group = |ui: &mut egui::Ui,
                             title: &str,
                             items: &[&Value],
                             staged_group: bool,
                             stage: &mut Vec<(String, bool)>,
                             open: &mut Option<(String, bool)>| {
                    if items.is_empty() {
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("{title} ({})", items.len()))
                                .font(egui::FontId::new(12.5, semibold()))
                                .color(c::on_surface_variant()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (icon, tip) = if staged_group {
                                (icons::ARROW_BACK, "Unstage all")
                            } else {
                                (icons::ADD, "Stage all")
                            };
                            if widgets::icon_button_sm(ui, icon, tip, Kind::Standard).clicked() {
                                for f in items {
                                    stage.push((
                                        f["path"].as_str().unwrap_or_default().into(),
                                        !staged_group,
                                    ));
                                }
                            }
                        });
                    });
                    for f in items {
                        let path = f["path"].as_str().unwrap_or_default();
                        let code = if staged_group {
                            f["staged"].as_str().unwrap_or("M")
                        } else {
                            f["unstaged"].as_str().unwrap_or("M")
                        };
                        let (letter, color) = kind_label(
                            code,
                            f["untracked"].as_bool() == Some(true) && !staged_group,
                        );
                        let (rect, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                        let here = current
                            .as_ref()
                            .is_some_and(|(p, s)| p == path && *s == staged_group);
                        let over = ui.rect_contains_pointer(rect);
                        if here {
                            ui.painter()
                                .rect_filled(rect, radius(6.0), c::secondary_container());
                        } else if over {
                            ui.painter().rect_filled(
                                rect,
                                radius(6.0),
                                c::on_surface().gamma_multiply(0.06),
                            );
                        }
                        // A new folder ends with a slash.
                        let whole = path.trim_end_matches('/');
                        let name = whole.rsplit('/').next().unwrap_or(whole);
                        let dir = whole[..whole.len() - name.len()].trim_end_matches('/');
                        let (glyph, tint) = crate::filetype::glyph(name);
                        ui.painter().text(
                            rect.left_center() + vec2(18.0, 0.0),
                            egui::Align2::CENTER_CENTER,
                            glyph,
                            crate::lucide::font(14.0),
                            tint,
                        );
                        let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                            rect.left_top(),
                            rect.right_bottom() - vec2(34.0, 0.0),
                        ));
                        let g = clip.layout_no_wrap(
                            name.to_string(),
                            egui::FontId::new(13.0, egui::FontFamily::Proportional),
                            color,
                        );
                        let nw = g.size().x;
                        clip.galley(rect.left_center() + vec2(34.0, -g.size().y / 2.0), g, color);
                        if !dir.is_empty() {
                            clip.text(
                                rect.left_center() + vec2(40.0 + nw, 0.0),
                                egui::Align2::LEFT_CENTER,
                                dir,
                                egui::FontId::new(11.5, egui::FontFamily::Proportional),
                                c::outline(),
                            );
                        }
                        if over {
                            let btn = egui::Rect::from_center_size(
                                rect.right_center() - vec2(18.0, 0.0),
                                vec2(26.0, 26.0),
                            );
                            let mut ui_b = ui.new_child(egui::UiBuilder::new().max_rect(btn));
                            let (icon, tip) = if staged_group {
                                (icons::ARROW_BACK, "Unstage")
                            } else {
                                (icons::ADD, "Stage")
                            };
                            if widgets::icon_button_sm(&mut ui_b, icon, tip, Kind::Standard)
                                .clicked()
                            {
                                stage.push((path.to_string(), !staged_group));
                                continue;
                            }
                        } else {
                            ui.painter().text(
                                rect.right_center() - vec2(16.0, 0.0),
                                egui::Align2::CENTER_CENTER,
                                letter,
                                egui::FontId::new(11.5, semibold()),
                                color,
                            );
                        }
                        if resp.clicked() {
                            *open = Some((path.to_string(), staged_group));
                        }
                    }
                    ui.add_space(6.0);
                };
                group(
                    ui,
                    "Staged changes",
                    &staged,
                    true,
                    &mut stage,
                    &mut open_diff,
                );
                group(ui, "Changes", &changed, false, &mut stage, &mut open_diff);
                if files.is_empty() {
                    let text = if self.git.loaded_for.is_none() {
                        "Loading…"
                    } else {
                        "Everything is committed"
                    };
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new(text).color(c::on_surface_variant()));
                    });
                }
            });
        self.git.collapsed = collapsed;
        if let Some(p) = pick {
            self.graph.repo = p;
            self.git_reload();
            self.graph.loaded_for = None;
            self.git.panel = 0;
        }
        let repo = self.git_repo();
        if let Some((name, create)) = switch {
            self.git_do(
                "git.switch",
                json!({"branch": name, "repo": repo, "create": create}),
            );
        }
        if let Some(url) = remote_url {
            self.git_do("git.remote_add", json!({"url": url, "repo": repo}));
        }
        if let Some(a) = action {
            self.git_do("git.remote", json!({"action": a, "repo": repo}));
        }
        // Stage or unstage per direction (grouped to keep the number of requests small).
        for want in [true, false] {
            let paths: Vec<&String> = stage
                .iter()
                .filter(|(_, s)| *s == want)
                .map(|(p, _)| p)
                .collect();
            if !paths.is_empty() {
                self.git_do(
                    "git.stage",
                    json!({"paths": paths, "repo": repo, "stage": want}),
                );
            }
        }
        if commit {
            let message = std::mem::take(&mut self.git.message);
            self.git_do("git.commit", json!({"message": message, "repo": repo}));
        }
        if let Some((path, staged)) = open_diff {
            self.git.diff.clear();
            self.git.file = Some((path.clone(), staged));
            self.send(
                Request::GitDiff(path.clone()),
                "git.diff",
                json!({"path": path, "repo": repo, "staged": staged}),
            );
        }
    }

    /// Right side of the Changes tab: the diff of the picked file.
    pub fn git_diff_pane(&mut self, ui: &mut egui::Ui) {
        let diff = std::mem::take(&mut self.git.diff);
        let waiting = self.git.file.is_some() && diff.is_empty();
        Self::diff_lines(
            ui,
            &diff,
            "git-diff",
            if waiting {
                "Loading…"
            } else {
                "Pick a file to see its changes"
            },
        );
        self.git.diff = diff;
    }
}
