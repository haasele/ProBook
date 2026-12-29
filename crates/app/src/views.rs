//! Material 3 Expressive interface: navigation drawer, tab chips, editor and preview cards, dialogs.
use crate::app::{Dialog, Doc, Gui, Mode, NodeKind, Pick, Request, Screen};
use crate::icons;
use crate::intro::{self, Outcome};
use crate::theme::{c, icon_font, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Align, FontId, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, pos2, vec2,
};
use serde_json::{Value, json};

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn code_view(ui: &mut egui::Ui, code: &str, lang: &str) {
    let job = crate::syntax::code_job(
        code,
        lang,
        crate::settings::code_size() - 0.5,
        ui.available_width(),
    );
    ui.add(egui::Label::new(job).wrap());
}

/// Code in a recessed rounded container.
pub(crate) fn code_block(ui: &mut egui::Ui, code: &str, lang: &str) {
    widgets::card(c::container_low(), 14.0, 14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        code_view(ui, code, lang);
    });
}

pub(crate) fn banner(
    ui: &mut egui::Ui,
    bg: egui::Color32,
    fg: egui::Color32,
    icon: char,
    message: &str,
    action: impl FnOnce(&mut egui::Ui),
) {
    widgets::card(bg, 16.0, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                icon,
                icon_font(true, 22.0),
                fg,
            );
            ui.add(egui::Label::new(RichText::new(message).color(fg)).wrap());
            ui.with_layout(Layout::right_to_left(Align::Center), action);
        });
    });
}

impl Gui {
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let now = ui.ctx().input(|i| i.time);
        match self.screen {
            Screen::Splash => {
                if intro::splash(ui, now) {
                    self.screen = if self.opened {
                        Screen::Main
                    } else {
                        Screen::Onboarding
                    };
                }
            }
            Screen::Onboarding => {
                match intro::onboarding(ui, &mut self.onboarding, now, self.picking) {
                    Outcome::PickFolder => {
                        let start = self.onboarding.vault.clone();
                        let ctx = ui.ctx().clone();
                        self.pick_folder(&ctx, Pick::OnboardingVault, &start);
                    }
                    Outcome::Finish => self.finish_onboarding(),
                    Outcome::Running => {}
                }
            }
            Screen::Main => self.draw_main(ui, now),
        }
    }

    fn draw_main(&mut self, ui: &mut egui::Ui, now: f64) {
        self.code_shortcuts(&ui.ctx().clone());
        self.shortcuts(ui);
        egui::Panel::left("ribbon")
            .exact_size(60.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(c::surface()).inner_margin(Margin {
                left: 10,
                right: 4,
                top: 12,
                bottom: 12,
            }))
            .show(ui, |ui| self.ribbon(ui));
        let left = ui.available_rect_before_wrap();
        self.sidebar_panel(ui);
        let sidebar = egui::Rect::from_min_max(
            left.min,
            egui::pos2(ui.available_rect_before_wrap().left(), left.bottom()),
        );
        egui::CentralPanel::default()
            .frame(Frame::new().fill(c::surface()).inner_margin(Margin {
                left: 0,
                right: 12,
                top: 12,
                bottom: 12,
            }))
            .show(ui, |ui| {
                if self.backend_down {
                    let rect = ui.available_rect_before_wrap();
                    ui.painter()
                        .rect_filled(rect, radius(28.0), c::container_low());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        self.backend_error(ui)
                    });
                } else {
                    self.workspace(ui);
                }
            });
        self.sidebar_grip(ui, sidebar);
        self.watch_shift(ui.ctx());
        self.dialogs(ui.ctx());
        self.file_dialogs(ui.ctx());
        self.code_overlays(ui.ctx());
        self.spotlight(ui.ctx());
        self.completion_popup(ui.ctx());
        self.toast_layer(ui.ctx(), now);
    }

    fn toast_layer(&mut self, ctx: &egui::Context, now: f64) {
        // Taken, so the same message shows again when it comes a second time.
        if !self.status.is_empty() {
            self.toast = std::mem::take(&mut self.status);
            self.toast_at = now;
        }
        let time = if self.toast.starts_with("Error") {
            9.0
        } else {
            4.5
        };
        let visible = !self.toast.is_empty() && now - self.toast_at < time;
        if visible {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        widgets::snackbar(ctx, egui::Id::unique("snackbar"), &self.toast, visible);
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        if self.dialog.is_some()
            || self.files.dialog.is_some()
            || self.lsp.picker.is_some()
            || self.lsp.plan.is_some()
        {
            return;
        }
        let hit = |ui: &egui::Ui, key| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if hit(ui, Key::S) {
            self.save_all();
            self.announce_save = self.waiting(|r| matches!(r, crate::app::Request::Save(..)));
            if !self.announce_save {
                self.status = "Everything is saved".into();
            }
        }
        if hit(ui, Key::P) || hit(ui, Key::O) {
            self.dialog = Some(Dialog::Switcher {
                query: String::new(),
                selected: 0,
            });
        }
        if let Some(Doc::Note(n)) = self.active_doc()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2))
        {
            self.renaming = Some((NodeKind::Note, n));
        }
        if hit(ui, Key::F)
            && let Some(doc @ (Doc::File { .. } | Doc::External(_))) = self.active_doc()
        {
            let query = self
                .find
                .as_ref()
                .map(|f| f.query.clone())
                .unwrap_or_default();
            self.find = Some(crate::app::Find {
                doc,
                query,
                current: 0,
                goto: true,
                focus: true,
            });
        }
        if hit(ui, Key::N) {
            self.quick_note("");
        }
        if hit(ui, Key::T) {
            self.new_tab();
        }
        if hit(ui, Key::E) {
            let g = &mut self.groups[self.focus];
            g.mode = match g.mode {
                Mode::Live => Mode::Source,
                Mode::Source => Mode::Split,
                Mode::Split => Mode::Read,
                Mode::Read => Mode::Live,
            };
        }
        if hit(ui, Key::W) {
            let (g, i) = (self.focus, self.groups[self.focus].active);
            self.close_in(g, i);
        }
    }

    pub(crate) fn backend_error(&mut self, ui: &mut egui::Ui) {
        self.message_state(
            ui,
            icons::ERROR,
            "The backend isn't running",
            "ProBook needs uv and its Python backend. Check that uv is installed, then try again.",
            true,
        );
    }

    /// Centered illustration, headline, text and actions.
    pub(crate) fn message_state(
        &mut self,
        ui: &mut egui::Ui,
        icon: char,
        title: &str,
        body: &str,
        retry: bool,
    ) {
        let rect = ui.max_rect();
        let t = ui.ctx().input(|i| i.time) as f32;
        let (bg, fg) = if retry {
            (c::error_container(), c::on_error_container())
        } else {
            (c::primary_container(), c::on_primary_container())
        };
        let center = pos2(rect.center().x, rect.center().y - 90.0);
        widgets::blob(ui.painter(), center, 62.0, 8.0, 0.07, t * 0.15, bg);
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            icon,
            icon_font(true, 56.0),
            fg,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        let body_rect = egui::Rect::from_min_size(
            pos2(rect.center().x - 230.0, center.y + 90.0),
            vec2(460.0, 200.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.label(RichText::new(title).font(FontId::new(24.0, semibold())));
                ui.add(
                    egui::Label::new(RichText::new(body).color(c::on_surface_variant()))
                        .halign(Align::Center),
                );
                ui.add_space(14.0);
                if retry {
                    widgets::center_row(ui, "retry", |ui| {
                        if widgets::button(ui, "Try again", Some(icons::REFRESH), Kind::Filled)
                            .clicked()
                        {
                            self.restart_backend();
                        }
                    });
                } else {
                    widgets::center_row(ui, "empty", |ui| {
                        if widgets::button(ui, "New note", Some(icons::NOTE_ADD), Kind::Filled)
                            .clicked()
                        {
                            self.quick_note("");
                        }
                        if widgets::button(ui, "Go to file", Some(icons::SEARCH), Kind::Tonal)
                            .clicked()
                        {
                            self.dialog = Some(Dialog::Switcher {
                                query: String::new(),
                                selected: 0,
                            });
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Ctrl+N new note, Ctrl+O go to file, Shift twice to search")
                            .size(12.5)
                            .color(c::outline()),
                    );
                }
            },
        );
    }

    /// Notes and repository files by name. True when something was opened.
    fn switcher(
        &mut self,
        ui: &mut egui::Ui,
        query: &mut String,
        selected: &mut usize,
        enter: bool,
    ) -> bool {
        const SHOWN: usize = 9;
        widgets::dialog_title(ui, icons::SEARCH, "Go to file");
        let field = widgets::text_field(
            ui,
            query,
            "Search notes and files",
            icons::SEARCH,
            "switcher",
        );
        field.request_focus();
        let q = query.trim().to_lowercase();
        let notes = self
            .notes
            .iter()
            .filter(|n| n.to_lowercase().contains(&q))
            .map(|n| (n.clone(), Doc::Note(n.clone())));
        let files = self.repos.iter().filter(|_| !q.is_empty()).flat_map(|r| {
            let repo = r["name"].as_str().unwrap_or_default();
            r["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| f.as_str())
                .map(move |f| {
                    (
                        format!("{repo}/{f}"),
                        Doc::File {
                            repo: repo.into(),
                            path: f.into(),
                        },
                    )
                })
        });
        let mut hits: Vec<(String, Doc)> = notes
            .take(200)
            .chain(
                files
                    .filter(|(l, _)| l.to_lowercase().contains(&q))
                    .take(200),
            )
            .collect();
        // Matches in the name itself come before matches in a folder.
        hits.sort_by_key(|(l, _)| {
            !l.rsplit('/')
                .next()
                .unwrap_or(l)
                .to_lowercase()
                .contains(&q)
        });
        hits.truncate(SHOWN);
        if field.changed() {
            *selected = 0;
        }
        ui.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                *selected = (*selected + 1).min(hits.len().saturating_sub(1));
            }
            if i.key_pressed(Key::ArrowUp) {
                *selected = selected.saturating_sub(1);
            }
        });
        ui.add_space(6.0);
        if hits.is_empty() {
            widgets::supporting(ui, "No note or file matches your search.");
        }
        let mut done = false;
        for (i, (label, doc)) in hits.into_iter().enumerate() {
            let icon = if matches!(doc, Doc::Note(_)) {
                icons::DESCRIPTION
            } else {
                icons::CODE
            };
            if widgets::nav_row(ui, icon, &label, i == *selected, None).clicked()
                || (i == *selected && enter)
            {
                self.open(doc);
                done = true;
            }
        }
        done
    }

    /// Icon and color of a note or folder. True when the dialog is finished.
    fn icon_picker(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        label: &str,
        query: &mut String,
        color: &mut Option<[u8; 3]>,
    ) -> bool {
        let mut done = false;
        widgets::dialog_title(ui, icons::PALETTE, &format!("Icon for {label}"));
        widgets::text_field(ui, query, "Search icons", icons::SEARCH, "icon-search");
        ui.add_space(8.0);
        let vault = self.vault.clone();
        let current = self.config.icon(&vault, key).cloned();
        let mut new_color = *color;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if widgets::chip_toggle(ui, "Default color", new_color.is_none()).clicked() {
                new_color = None;
            }
            for rgb in c::SWATCHES {
                let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                ui.painter().circle_filled(
                    rect.center(),
                    10.0,
                    egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                );
                if new_color == Some(rgb) {
                    ui.painter().circle_stroke(
                        rect.center(),
                        13.0,
                        egui::Stroke::new(2.0, c::on_surface()),
                    );
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    new_color = Some(rgb);
                }
            }
            let mut custom = new_color.unwrap_or([0x8b, 0x6d, 0xf0]);
            if egui::color_picker::color_edit_button_srgb(ui, &mut custom).changed() {
                new_color = Some(custom);
            }
        });
        ui.add_space(8.0);
        // Changing the color applies at once to an icon that is already set.
        if new_color != *color {
            *color = new_color;
            if let Some(p) = &current {
                self.config.set_icon(
                    &vault,
                    key,
                    Some(crate::config::IconPick {
                        name: p.name.clone(),
                        color: new_color,
                    }),
                );
                self.save_config();
            }
        }
        let q = query.to_lowercase();
        let shown: Vec<&(String, char)> = crate::lucide::all()
            .iter()
            .filter(|(n, _)| q.is_empty() || n.contains(&q))
            .collect();
        let per_row = 10;
        let tint = color.map_or(c::on_surface(), |[r, g, b]| {
            egui::Color32::from_rgb(r, g, b)
        });
        let mut picked: Option<String> = None;
        if shown.is_empty() {
            widgets::supporting(ui, "No icon matches.");
        }
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show_rows(ui, 44.0, shown.len().div_ceil(per_row), |ui, rows| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for row in rows {
                    ui.horizontal(|ui| {
                        for (name, glyph) in shown.iter().skip(row * per_row).take(per_row) {
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(48.0, 44.0), Sense::click());
                            let here = current.as_ref().is_some_and(|p| &p.name == name);
                            if here {
                                ui.painter().rect_filled(
                                    rect.shrink(3.0),
                                    radius(10.0),
                                    c::secondary_container(),
                                );
                            } else if r.hovered() {
                                ui.painter().rect_filled(
                                    rect.shrink(3.0),
                                    radius(10.0),
                                    c::on_surface().gamma_multiply(0.08),
                                );
                            }
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                *glyph,
                                crate::lucide::font(21.0),
                                tint,
                            );
                            if r.on_hover_text(name.as_str())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                picked = Some(name.clone());
                            }
                        }
                    });
                }
            });
        if let Some(name) = picked {
            self.config.set_icon(
                &vault,
                key,
                Some(crate::config::IconPick {
                    name,
                    color: *color,
                }),
            );
            self.save_config();
            done = true;
        }
        widgets::dialog_actions(ui, |ui| {
            if widgets::button(ui, "Close", None, Kind::Text).clicked() {
                done = true;
            }
            if current.is_some()
                && widgets::button(ui, "Remove icon", Some(icons::DELETE), Kind::Tonal).clicked()
            {
                self.config.set_icon(&vault, key, None);
                self.save_config();
                done = true;
            }
        });
        done
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut done = false;
        let frame = Frame::new()
            .fill(c::overlay())
            .corner_radius(radius(28.0))
            .inner_margin(Margin::same(24))
            .shadow(egui::Shadow {
                offset: [0, 8],
                blur: 32,
                spread: 0,
                color: egui::Color32::from_black_alpha(120),
            });
        let modal = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(c::SCRIM).show(ctx, |ui| {
            ui.set_width(500.0);
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            match &mut dialog {
                Dialog::Switcher { query, selected } => done = self.switcher(ui, query, selected, enter),
                Dialog::Icon { key, label, query, color } => done = self.icon_picker(ui, key, label, query, color),
                Dialog::NewFolder { name } => {
                    widgets::dialog_title(ui, icons::CREATE_NEW_FOLDER, "New folder");
                    widgets::text_field(ui, name, "Folder name", icons::FOLDER, "new-folder").request_focus();
                    ui.add_space(4.0);
                    widgets::supporting(ui, "Use / to nest it, for example projects/2026.");
                    let clean = name.trim().trim_matches('/').to_string();
                    widgets::dialog_actions(ui, |ui| {
                        let create = widgets::button(ui, "Create", Some(icons::CHECK), Kind::Filled).clicked();
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                        if (create || enter) && !clean.is_empty() {
                            self.create_folder(&clean);
                            done = true;
                        }
                    });
                }
                Dialog::Rename { kind, old, name } => {
                    let what = if *kind == NodeKind::Note { "note" } else { "folder" };
                    widgets::dialog_title(ui, icons::DRIVE_FILE_RENAME_OUTLINE, &format!("Move or rename {what}"));
                    widgets::text_field(ui, name, "New name", icons::EDIT, "rename").request_focus();
                    ui.add_space(4.0);
                    widgets::supporting(ui, "Change the path to move it into another folder.");
                    let clean = name.trim().trim_end_matches(".md").trim_matches('/').to_string();
                    widgets::dialog_actions(ui, |ui| {
                        let go = widgets::button(ui, "Rename", Some(icons::CHECK), Kind::Filled).clicked();
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                        if (go || enter) && !clean.is_empty() {
                            self.rename_node(*kind, old, &clean);
                            done = true;
                        }
                    });
                }
                Dialog::Delete { kind, name } => {
                    let what = if *kind == NodeKind::Note { "note" } else { "folder" };
                    widgets::dialog_title(ui, icons::DELETE, &format!("Delete {what}?"));
                    let detail = if *kind == NodeKind::Folder { "The folder and everything in it moves to the trash of your desktop." } else { "The note moves to the trash of your desktop." };
                    banner(ui, c::error_container(), c::on_error_container(), icons::WARNING, &format!("{name}. {detail}"), |_| {});
                    widgets::dialog_actions(ui, |ui| {
                        if widgets::button(ui, "Move to trash", Some(icons::DELETE), Kind::Filled).clicked() {
                            self.delete_node(*kind, name);
                            done = true;
                        }
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::AddRepo { url, name } => {
                    widgets::dialog_title(ui, icons::ADD_LINK, "Add repository");
                    widgets::supporting(ui, "Mount an application as a Git submodule to quote its code.");
                    ui.add_space(8.0);
                    widgets::text_field(ui, url, "Git URL or local folder", icons::LINK, "repo-url");
                    ui.add_space(4.0);
                    ui.add_enabled_ui(!self.picking, |ui| {
                        if widgets::button(ui, "Browse folder…", Some(icons::FOLDER_OPEN), Kind::Outlined).clicked() {
                            let (ctx, start) = (ui.ctx().clone(), url.clone());
                            self.pick_folder(&ctx, Pick::RepoFolder, &start);
                        }
                    });
                    ui.add_space(4.0);
                    widgets::text_field(ui, name, "Name inside repositories/", icons::FOLDER, "repo-name");
                    if name.is_empty() && !url.is_empty() {
                        let guess = url.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next().unwrap_or("").trim_end_matches(".git").to_string();
                        if !guess.is_empty() {
                            widgets::supporting(ui, &format!("Name will be \"{guess}\" if you leave this empty."));
                        }
                    }
                    let (url_v, name_v) = (url.trim().to_string(), name.trim().to_string());
                    let guess = url_v.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next().unwrap_or("").trim_end_matches(".git").to_string();
                    let final_name = if name_v.is_empty() { guess } else { name_v };
                    widgets::dialog_actions(ui, |ui| {
                        if widgets::button(ui, "Add", Some(icons::CHECK), Kind::Filled).clicked() && !url_v.is_empty() && !final_name.is_empty() {
                            self.send(Request::Action, "repo.add", json!({"url": url_v, "name": final_name}));
                            self.status = "Cloning repository…".into();
                            done = true;
                        }
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Bundle { name, revs } => {
                    widgets::dialog_title(ui, icons::INVENTORY_2, "Create bundle");
                    widgets::supporting(ui, "Freeze the notebook and each repository at a fixed version.");
                    ui.add_space(8.0);
                    widgets::text_field(ui, name, "Bundle name, for example v2.1", icons::BOOKMARK_ADDED, "bundle");
                    ui.add_space(6.0);
                    for repo in &self.repos {
                        let repo_name = text(repo, "name").to_string();
                        let rev = revs.entry(repo_name.clone()).or_default();
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(24.0, 36.0), Sense::hover());
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icons::FOLDER, icon_font(true, 20.0), c::primary());
                            ui.label(&repo_name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                egui::ComboBox::from_id_salt(&repo_name)
                                    .selected_text(if rev.is_empty() { "Current state" } else { rev.as_str() })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(rev, String::new(), "Current state");
                                        for tag in repo["tags"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                                            ui.selectable_value(rev, tag.to_string(), tag);
                                        }
                                    });
                            });
                        });
                    }
                    widgets::dialog_actions(ui, |ui| {
                        if widgets::button(ui, "Create", Some(icons::CHECK), Kind::Filled).clicked() && !name.trim().is_empty() {
                            self.send(Request::Action, "bundle.create", json!({"name": name, "revs": revs}));
                            done = true;
                        }
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::History { cite, versions, selected } => {
                    widgets::dialog_title(ui, icons::HISTORY, "Citation history");
                    ui.add(egui::Label::new(RichText::new(cite.as_str()).monospace().size(12.5).color(c::on_surface_variant())).truncate());
                    ui.add_space(6.0);
                    match versions {
                        None => {
                            ui.vertical_centered(|ui| {
                                ui.add_space(20.0);
                                ui.spinner();
                                ui.add_space(20.0);
                            });
                        }
                        Some(v) if v.is_empty() => widgets::supporting(ui, "This code isn't in any commit yet. Its history starts with the first commit that contains it."),
                        Some(v) => {
                            egui::ScrollArea::vertical().id_salt("commits").max_height(190.0).show(ui, |ui| {
                                for (i, c) in v.iter().enumerate() {
                                    let id = text(c, "id");
                                    let line = format!("{}  {}  {}", text(c, "date"), &id[..8.min(id.len())], text(c, "subject"));
                                    if widgets::nav_row(ui, icons::COMMIT, &line, *selected == i, None).clicked() {
                                        *selected = i;
                                    }
                                }
                            });
                            if let Some(c) = v.get(*selected) {
                                ui.add_space(8.0);
                                egui::ScrollArea::vertical().id_salt("diff").max_height(300.0).show(ui, |ui| {
                                    code_block(ui, text(c, "diff"), "diff");
                                });
                            }
                        }
                    }
                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                        done = true;
                    }
                    let chosen = versions.as_ref().and_then(|v| v.get(*selected)).map(|c| text(c, "id").to_string());
                    widgets::dialog_actions(ui, |ui| {
                        if let Some(id) = chosen
                            && widgets::button(ui, "Cite this version", Some(icons::FORMAT_QUOTE), Kind::Filled).clicked()
                        {
                            let base = cite.trim_end_matches("]]");
                            let base = base.rsplit_once('@').map_or(base, |(a, _)| a);
                            let pinned = format!("{base}@{}]]", &id[..12.min(id.len())]);
                            self.insert_cite(&pinned);
                            done = true;
                        }
                        if widgets::button(ui, "Close", None, Kind::Tonal).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Run(job) => {
                    widgets::dialog_title(ui, icons::PLAY_CIRCLE, "Run this code?");
                    banner(ui, c::warn_container(), c::warn(), icons::WARNING, "It runs with your permissions and without a sandbox.", |_| {});
                    if let Some(cite) = &job.cite {
                        ui.add_space(4.0);
                        let repo = cite.trim_start_matches("![[").split(':').next().unwrap_or_default();
                        widgets::supporting(ui, &format!("It runs inside “{repo}” and uses the packages of that project. Python may download them first."));
                    }
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| code_block(ui, &job.code, &job.lang));
                    widgets::dialog_actions(ui, |ui| {
                        if widgets::button(ui, "Run", Some(icons::PLAY_ARROW), Kind::Filled).clicked() {
                            self.run_code(job.clone());
                            done = true;
                        }
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            done = true;
                        }
                    });
                }
            }
        });
        if !done && !modal.should_close() {
            self.dialog = Some(dialog);
        }
    }
}
