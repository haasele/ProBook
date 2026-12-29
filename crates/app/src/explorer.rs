//! Left side: icon ribbon and the file explorer (folders, notes, search, repositories).
use crate::app::{Dialog, Doc, Gui, NodeKind, Pick, Request};
use crate::icons;
use crate::theme::{c, icon_font, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, Align, FontId, Frame, Layout, Margin, RichText, Sense, pos2, vec2};
use serde_json::json;
use std::collections::BTreeMap;

const SIDEBAR_MIN: f32 = 220.0;
const SIDEBAR_MAX: f32 = 700.0;

#[derive(Default)]
struct Node {
    folders: BTreeMap<String, Node>,
    notes: Vec<String>,
}

fn build(notes: &[String], folders: &[String]) -> Node {
    let mut root = Node::default();
    fn insert<'a>(root: &'a mut Node, path: &str) -> &'a mut Node {
        let mut node = root;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            node = node.folders.entry(part.to_string()).or_default();
        }
        node
    }
    for f in folders {
        insert(&mut root, f);
    }
    for n in notes {
        let parent = n.rsplit_once('/').map_or("", |(p, _)| p);
        insert(&mut root, parent).notes.push(n.clone());
    }
    root
}

enum Act {
    Open(String),
    Toggle(String),
    NewNote(String),
    NewFolder(String),
    Rename(NodeKind, String),
    Delete(NodeKind, String),
    LoadSymbols(String, String),
    OpenFile(String, String),
    Cite(String),
    CopyCite(String),
    /// Folder click: open (and create on first use) the folder's own note.
    OpenFolderNote(String),
    DeleteFolderNote(String),
    OpenRight(String),
    NewWindow(String),
    Copy(NodeKind, String),
    Text(String, &'static str),
    Reveal(NodeKind, String),
    OpenDefault(NodeKind, String),
    ChangeIcon(String, String),
    RemoveIcon(String),
    Export(String),
    /// Entry of the repository menu: command, repository, path, folder?
    File(crate::files::FileCmd, String, String, bool),
    RenameStart(NodeKind, String),
    RenameTo(NodeKind, String, String),
    RenameEnd,
    DragStart(NodeKind, String),
    DragEnd,
    /// Move a note or folder into a folder ("" = notebook root).
    Move(NodeKind, String, String),
}

/// File name derived from a note's first line, Obsidian-style but safe: the case stays, spaces and
/// characters that break paths or links go ("My new File" → "MynewFile").
pub fn title_slug(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    if line.starts_with("```") || line.starts_with("---") || line.starts_with("![[") {
        return None;
    }
    let slug: String = line
        .trim_start_matches(['#', '>', ' '])
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control() && !"\\/:*?\"<>|#[]^`~".contains(*ch))
        .take(60)
        .collect();
    let slug = slug.trim_start_matches('.').to_string();
    (!slug.is_empty()).then_some(slug)
}

/// Obsidian-style folder note: `Projects/Projects.md` belongs to the folder `Projects`.
pub fn folder_note(folder: &str) -> String {
    format!("{folder}/{}", folder.rsplit('/').next().unwrap_or(folder))
}

/// Folded parts of the sidebar, kept in `expanded` like folded repositories.
pub const NOTES_CLOSED: &str = "closed:section:notes";
pub const CODE_CLOSED: &str = "closed:section:code";

fn small_button(ui: &mut egui::Ui, icon: char, tip: &str, on: bool) -> bool {
    widgets::icon_toggle_sized(ui, icon, tip, Kind::Standard, on, None, 28.0).clicked()
}

impl Gui {
    /// Narrow strip with the global actions.
    pub fn ribbon(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(2.0);
            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            widgets::blob(
                ui.painter(),
                r.center(),
                16.0,
                8.0,
                0.08,
                0.0,
                c::primary_container(),
            );
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                icons::AUTO_STORIES,
                icon_font(true, 19.0),
                c::on_primary_container(),
            );
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(2.0);
                if widgets::icon_toggle(
                    ui,
                    icons::SETTINGS,
                    "Settings",
                    Kind::Standard,
                    self.groups.get(self.focus).and_then(|g| g.current()) == Some(&Doc::Settings),
                    None,
                )
                .clicked()
                {
                    self.open(Doc::Settings);
                }
                if widgets::icon_toggle(
                    ui,
                    icons::TERMINAL,
                    "Terminal",
                    Kind::Standard,
                    self.groups.get(self.focus).and_then(|g| g.current()) == Some(&Doc::Terminal),
                    None,
                )
                .clicked()
                {
                    self.open(Doc::Terminal);
                }
                let tip = if self.vault_changes > 0 {
                    "Source control (uncommitted changes)"
                } else {
                    "Source control"
                };
                let badge = (self.vault_changes > 0).then_some(self.vault_changes);
                if widgets::icon_toggle(
                    ui,
                    icons::ACCOUNT_TREE,
                    tip,
                    Kind::Standard,
                    self.groups.get(self.focus).and_then(|g| g.current()) == Some(&Doc::Graph),
                    badge,
                )
                .clicked()
                {
                    self.open(Doc::Graph);
                }
                let (icon, tip) = if self.sidebar_open {
                    (icons::LEFT_PANEL_CLOSE, "Hide sidebar")
                } else {
                    (icons::LEFT_PANEL_OPEN, "Show sidebar")
                };
                if widgets::icon_button(ui, icon, tip, Kind::Standard).clicked() {
                    self.sidebar_open = !self.sidebar_open;
                }
            });
        });
    }

    pub fn sidebar_panel(&mut self, ui: &mut egui::Ui) {
        let a = ui.ctx().animate_bool_with_time_and_easing(
            egui::Id::unique("sidebar-open"),
            self.sidebar_open,
            0.28,
            crate::theme::ease_out,
        );
        if a < 0.01 {
            return;
        }
        // Leaves room for the editor in a narrow window.
        let max = (ui.available_width() - 320.0).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        let width = self.config.settings.sidebar_width.min(max);
        egui::Panel::left("side")
            .exact_size(width * a)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(c::surface()).inner_margin(Margin {
                left: 0,
                right: 4,
                top: 12,
                bottom: 12,
            }))
            .show(ui, |ui| {
                ui.set_width(width - 12.0);
                self.sidebar(ui);
            });
    }

    /// The sidebar's border: drag to resize, double-click for the default width.
    /// Drawn after the workspace, which would take the pointer otherwise.
    pub fn sidebar_grip(&mut self, ui: &mut egui::Ui, sidebar: egui::Rect) {
        if !self.sidebar_open || sidebar.width() < SIDEBAR_MIN {
            return;
        }
        let edge = sidebar.right();
        let grip = egui::Rect::from_x_y_ranges(edge - 4.0..=edge + 4.0, sidebar.y_range());
        let r = ui
            .interact(
                grip,
                egui::Id::unique("sidebar-grip"),
                Sense::click_and_drag(),
            )
            .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
        if r.hovered() || r.dragged() {
            ui.painter().vline(
                edge,
                grip.y_range().shrink(12.0),
                egui::Stroke::new(2.0, c::primary()),
            );
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            self.config.settings.sidebar_width =
                (p.x - sidebar.left()).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        }
        if r.double_clicked() {
            self.config.settings.sidebar_width = crate::config::Settings::default().sidebar_width;
        }
        if r.drag_stopped() || r.double_clicked() {
            self.save_config();
        }
    }

    /// Notes above, code below, both at once. Each part folds and scrolls on its own.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        const HEADER: f32 = 32.0;
        const GRIP: f32 = 8.0;
        let footer = 74.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        let (notes_open, code_open) = (
            !self.expanded.contains(NOTES_CLOSED),
            !self.expanded.contains(CODE_CLOSED),
        );
        let room = (ui.available_height() - footer - 2.0 * HEADER - GRIP).max(80.0);
        // Neither part takes more than it needs while the other one could use the space.
        let ids = (
            egui::Id::unique("notes-height"),
            egui::Id::unique("code-height"),
        );
        let (notes_need, code_need) = ui.data(|d| {
            (
                d.get_temp(ids.0).unwrap_or(room),
                d.get_temp(ids.1).unwrap_or(room),
            )
        });
        let share = room * self.config.settings.sidebar_split;
        let notes_height = match (notes_open, code_open) {
            (false, _) => 0.0,
            // The folded title stays right below the notes instead of dropping to the bottom.
            (true, false) => room.min(notes_need),
            (true, true) => share.max(room - code_need).min(notes_need),
        };

        self.section_header(ui, HEADER, "Notes", NOTES_CLOSED, Self::notes_buttons);
        let top = ui.cursor().top();
        if notes_open {
            egui::ScrollArea::vertical()
                .id_salt("notes")
                .auto_shrink(false)
                .max_height(notes_height)
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 6.0);
                    let need = self.file_tree(ui);
                    if need != notes_need {
                        ui.data_mut(|d| d.insert_temp(ids.0, need));
                        ui.ctx().request_repaint();
                    }
                });
        }
        let (grip, _) = ui.allocate_exact_size(vec2(ui.available_width(), GRIP), Sense::hover());
        self.section_header(ui, HEADER, "Code", CODE_CLOSED, Self::code_buttons);
        let code_height = room - notes_height;
        if code_open {
            let out = egui::ScrollArea::vertical()
                .id_salt("code")
                .auto_shrink(false)
                .max_height(code_height)
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 6.0);
                    self.repo_tree(ui);
                });
            if out.content_size.y != code_need {
                ui.data_mut(|d| d.insert_temp(ids.1, out.content_size.y));
                ui.ctx().request_repaint();
            }
        } else {
            ui.add_space(code_height);
        }
        if notes_open && code_open {
            let r = ui
                .interact(grip, egui::Id::unique("sidebar-split"), Sense::drag())
                .on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical);
            let color = if r.hovered() || r.dragged() {
                c::primary()
            } else {
                c::outline_variant()
            };
            ui.painter().hline(
                grip.x_range().shrink(8.0),
                grip.center().y,
                egui::Stroke::new(1.0, color),
            );
            if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
                self.config.settings.sidebar_split = ((p.y - top) / room).clamp(0.15, 0.85);
            }
            if r.drag_stopped() {
                self.save_config();
            }
        }
        ui.add_space(4.0);
        self.notebook_card(ui);
    }

    /// Title that folds its part of the sidebar, with the part's buttons on the right.
    fn section_header(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        title: &str,
        closed: &str,
        buttons: fn(&mut Self, &mut egui::Ui),
    ) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let open = !self.expanded.contains(closed);
        if r.hovered() {
            ui.painter()
                .rect_filled(rect, radius(8.0), c::on_surface().gamma_multiply(0.05));
        }
        widgets::paint_icon(
            ui.painter(),
            pos2(rect.left() + 12.0, rect.center().y),
            if open {
                icons::EXPAND_MORE
            } else {
                icons::CHEVRON_RIGHT
            },
            18.0,
            c::on_surface_variant(),
            false,
        );
        ui.painter().text(
            pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::new(13.5, semibold()),
            c::on_surface(),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            && !self.expanded.remove(closed)
        {
            self.expanded.insert(closed.to_string());
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(4.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                buttons(self, ui);
            },
        );
    }

    // Both rows are laid out from the right.
    fn notes_buttons(&mut self, ui: &mut egui::Ui) {
        let any = self.folders.iter().any(|f| self.expanded.contains(f));
        let (icon, tip) = if any {
            (icons::UNFOLD_LESS, "Collapse all folders")
        } else {
            (icons::UNFOLD_MORE, "Expand all folders")
        };
        if small_button(ui, icon, tip, false) {
            for f in &self.folders {
                if any {
                    self.expanded.remove(f);
                } else {
                    self.expanded.insert(f.clone());
                }
            }
        }
        if small_button(
            ui,
            icons::SORT_BY_ALPHA,
            if self.sort_desc {
                "Sorted Z to A"
            } else {
                "Sorted A to Z"
            },
            self.sort_desc,
        ) {
            self.sort_desc = !self.sort_desc;
        }
        if small_button(ui, icons::CREATE_NEW_FOLDER, "New folder", false) {
            self.dialog = Some(Dialog::NewFolder {
                name: String::new(),
            });
        }
        if small_button(ui, icons::NOTE_ADD, "New note", false) {
            self.quick_note("");
        }
    }

    fn code_buttons(&mut self, ui: &mut egui::Ui) {
        // A notebook belongs to exactly one repository.
        if self.repos.is_empty() {
            if small_button(ui, icons::ADD_LINK, "Add repository", false) {
                self.dialog = Some(Dialog::AddRepo {
                    url: String::new(),
                    name: String::new(),
                });
            }
            return;
        }
        if small_button(ui, icons::UNFOLD_LESS, "Collapse all folders", false) {
            self.expanded.retain(|k| !k.starts_with("rf:"));
        }
        let on = self.cite_comments();
        let tip = if on {
            "Comments above cited code are on. Click to remove them"
        } else {
            "Write a comment with links to your notes above cited code"
        };
        if small_button(ui, icons::ADD_COMMENT, tip, on) {
            self.toggle_cite_comments();
        }
    }

    fn notebook_card(&mut self, ui: &mut egui::Ui) {
        let name_of = |p: &str| {
            std::path::Path::new(p)
                .file_name()
                .map_or_else(|| p.to_string(), |n| n.to_string_lossy().into_owned())
        };
        let name = name_of(&self.vault);
        let card = widgets::card(c::container(), 20.0, 6).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(24.0, 40.0), Sense::hover());
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::FOLDER,
                    icon_font(true, 22.0),
                    c::primary(),
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("Notebook")
                            .size(11.5)
                            .color(c::on_surface_variant()),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(&name).font(FontId::new(14.0, semibold())))
                            .truncate(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32.0, 40.0), Sense::hover());
                    ui.painter().text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        icons::SWAP_HORIZ,
                        icon_font(false, 20.0),
                        c::on_surface_variant(),
                    );
                });
            });
        });
        let resp = ui
            .interact(
                card.response.rect,
                ui.scope_id().with("notebook-card"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let vaults = self.config.vaults.clone();
        let current = self.vault.clone();
        let mut switch_to = None;
        let mut forget = None;
        let mut browse = false;
        egui::Popup::menu(&resp)
            .align(egui::RectAlign::TOP_START)
            .show(|ui| {
                widgets::menu(ui, 300.0);
                for v in &vaults {
                    let here = *v == current;
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    if r.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            radius(10.0),
                            c::on_surface().gamma_multiply(widgets::MENU_HOVER),
                        );
                    }
                    ui.painter().text(
                        pos2(rect.left() + 20.0, rect.center().y),
                        egui::Align2::CENTER_CENTER,
                        icons::FOLDER,
                        icon_font(here, 20.0),
                        if here {
                            c::primary()
                        } else {
                            c::on_surface_variant()
                        },
                    );
                    ui.painter().text(
                        pos2(rect.left() + 40.0, rect.center().y - 8.0),
                        egui::Align2::LEFT_CENTER,
                        name_of(v),
                        FontId::new(14.0, semibold()),
                        c::on_surface(),
                    );
                    let short = v.replacen(&*crate::platform::home().to_string_lossy(), "~", 1);
                    let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                        rect.min,
                        pos2(rect.right() - 36.0, rect.bottom()),
                    ));
                    clip.text(
                        pos2(rect.left() + 40.0, rect.center().y + 9.0),
                        egui::Align2::LEFT_CENTER,
                        short,
                        FontId::new(11.5, egui::FontFamily::Proportional),
                        c::outline(),
                    );
                    if here {
                        ui.painter().text(
                            pos2(rect.right() - 18.0, rect.center().y),
                            egui::Align2::CENTER_CENTER,
                            icons::CHECK,
                            icon_font(false, 20.0),
                            c::primary(),
                        );
                    } else {
                        let x = egui::Rect::from_center_size(
                            pos2(rect.right() - 18.0, rect.center().y),
                            vec2(26.0, 26.0),
                        );
                        let xr = ui.interact(x, r.id.with("forget"), Sense::click());
                        if r.hovered() || xr.hovered() {
                            ui.painter().text(
                                x.center(),
                                egui::Align2::CENTER_CENTER,
                                icons::CLOSE,
                                icon_font(false, 17.0),
                                if xr.hovered() {
                                    c::error()
                                } else {
                                    c::outline()
                                },
                            );
                        }
                        if xr.on_hover_text("Remove from this list").clicked() {
                            forget = Some(v.clone());
                        } else if r.clicked() {
                            switch_to = Some(v.clone());
                            ui.close();
                        }
                    }
                }
                ui.separator();
                if widgets::menu_item(ui, icons::FOLDER_OPEN, "Open folder as notebook…", false)
                    .clicked()
                {
                    browse = true;
                    ui.close();
                }
            });
        if let Some(v) = forget {
            self.config.vaults.retain(|x| *x != v);
            self.save_config();
        }
        if let Some(v) = switch_to {
            self.switch_vault(v);
        }
        if browse && !self.picking {
            let (ctx, start) = (ui.ctx().clone(), self.vault.clone());
            self.pick_folder(&ctx, Pick::SwitchVault, &start);
        }
    }

    /// Returns the height the tree needs.
    fn file_tree(&mut self, ui: &mut egui::Ui) -> f32 {
        const DROP: f32 = 28.0;
        let top = ui.cursor().top();
        if self.notes.is_empty() && self.folders.is_empty() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                widgets::supporting(ui, "No notes yet. Use the icons above to create one.");
            });
            return ui.cursor().top() - top + 8.0;
        }
        let root = build(&self.notes, &self.folders);
        let current = self.active_doc();
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut acts = Vec::new();
        self.tree_level(ui, &root, "", 0, &current, &mut acts);
        let need = ui.cursor().top() - top + DROP;
        // Right-click on empty space.
        let rest = ui.allocate_response(
            vec2(ui.available_width(), ui.available_height().max(DROP)),
            Sense::click(),
        );
        if let Some((kind, path)) = &self.drag_node {
            let pos = ui.input(|i| i.pointer.interact_pos());
            let released = ui.input(|i| i.pointer.any_released());
            let no_folder_drop = !acts.iter().any(|a| matches!(a, Act::Move(..)));
            if let Some(pos) = pos {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                let layer =
                    egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("explorer-drag"));
                let painter = ui.ctx().layer_painter(layer);
                let label = path.rsplit('/').next().unwrap_or(path);
                let g = painter.layout_no_wrap(
                    label.to_string(),
                    FontId::proportional(13.0),
                    c::on_secondary_container(),
                );
                let r =
                    egui::Rect::from_min_size(pos + vec2(12.0, 8.0), g.size() + vec2(20.0, 10.0));
                painter.rect_filled(r, radius(8.0), c::secondary_container());
                painter.galley(r.min + vec2(10.0, 5.0), g, c::on_secondary_container());
                if rest.rect.contains(pos) && path.contains('/') {
                    painter.rect_stroke(
                        rest.rect.shrink(2.0),
                        radius(8.0),
                        egui::Stroke::new(1.5, c::primary()),
                        egui::StrokeKind::Inside,
                    );
                    if released && no_folder_drop {
                        acts.push(Act::Move(*kind, path.clone(), String::new()));
                    }
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                acts.push(Act::DragEnd);
            }
        }
        rest.context_menu(|ui| {
            widgets::menu(ui, widgets::MENU);
            if widgets::menu_item(ui, icons::NOTE_ADD, "New note", false).clicked() {
                acts.push(Act::NewNote(String::new()));
                ui.close();
            }
            if widgets::menu_item(ui, icons::CREATE_NEW_FOLDER, "New folder", false).clicked() {
                acts.push(Act::NewFolder(String::new()));
                ui.close();
            }
        });
        self.apply(acts);
        need
    }

    /// What the explorer shows: the note's first line while the file name is derived from it
    /// ("MynewFile" shows as "My new File"), otherwise the file name.
    fn display_name(&self, full: &str) -> String {
        let leaf = full.rsplit('/').next().unwrap_or(full);
        let live = self
            .tab(&Doc::Note(full.to_string()))
            .filter(|t| t.loaded)
            .map(|t| t.text.as_str());
        let first = live
            .or_else(|| self.titles.get(full).map(String::as_str))
            .unwrap_or_default();
        if title_slug(first).as_deref() == Some(leaf) {
            let shown = first
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or(leaf)
                .trim_start_matches(['#', '>', ' '])
                .trim();
            if !shown.is_empty() {
                return shown.to_string();
            }
        }
        leaf.to_string()
    }

    fn icon_for(&self, key: &str) -> Option<(char, egui::Color32)> {
        let pick = self.config.icon(&self.vault, key)?;
        let glyph = crate::lucide::glyph(&pick.name)?;
        Some((
            glyph,
            pick.color
                .map_or(c::primary(), |[r, g, b]| egui::Color32::from_rgb(r, g, b)),
        ))
    }

    fn path_menu(&self, ui: &mut egui::Ui, kind: NodeKind, path: &str, acts: &mut Vec<Act>) {
        widgets::submenu_item(ui, icons::CONTENT_COPY, "Copy path", |ui| {
            if widgets::menu_item(ui, icons::CONTENT_COPY, "From notebook root", false).clicked() {
                let suffix = if kind == NodeKind::Note { ".md" } else { "" };
                acts.push(Act::Text(format!("notes/{path}{suffix}"), "Path copied"));
                ui.close();
            }
            if widgets::menu_item(ui, icons::CONTENT_COPY, "Absolute path", false).clicked() {
                let (root, _) = crate::config::locate(&self.vault);
                let suffix = if kind == NodeKind::Note { ".md" } else { "" };
                acts.push(Act::Text(
                    root.join("notes")
                        .join(format!("{path}{suffix}"))
                        .to_string_lossy()
                        .into_owned(),
                    "Path copied",
                ));
                ui.close();
            }
            if kind == NodeKind::Note
                && widgets::menu_item(ui, icons::LINK, "Wiki link", false).clicked()
            {
                acts.push(Act::Text(format!("[[{path}]]"), "Link copied"));
                ui.close();
            }
        });
    }

    fn note_menu(&self, ui: &mut egui::Ui, full: &str, acts: &mut Vec<Act>) {
        let key = format!("n:{full}");
        widgets::menu(ui, widgets::MENU);
        if widgets::menu_item(ui, icons::SPLITSCREEN_RIGHT, "Open to the right", false).clicked() {
            acts.push(Act::OpenRight(full.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::OPEN_IN_NEW, "Open in new window", false).clicked() {
            acts.push(Act::NewWindow(full.to_string()));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::PALETTE, "Change icon…", false).clicked() {
            acts.push(Act::ChangeIcon(key.clone(), full.to_string()));
            ui.close();
        }
        if self.config.icon(&self.vault, &key).is_some()
            && widgets::menu_item(ui, icons::CLOSE, "Remove icon", false).clicked()
        {
            acts.push(Act::RemoveIcon(key));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::EDIT, "Rename", false).clicked() {
            acts.push(Act::RenameStart(NodeKind::Note, full.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::DRIVE_FILE_MOVE, "Move to…", false).clicked() {
            acts.push(Act::Rename(NodeKind::Note, full.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::CONTENT_COPY, "Make a copy", false).clicked() {
            acts.push(Act::Copy(NodeKind::Note, full.to_string()));
            ui.close();
        }
        ui.separator();
        self.path_menu(ui, NodeKind::Note, full, acts);
        ui.separator();
        if widgets::menu_item(ui, icons::OPEN_IN_BROWSER, "Open in default app", false).clicked() {
            acts.push(Act::OpenDefault(NodeKind::Note, full.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::FOLDER_OPEN, "Show in system explorer", false).clicked() {
            acts.push(Act::Reveal(NodeKind::Note, full.to_string()));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::IOS_SHARE, "Export to PDF…", false).clicked() {
            acts.push(Act::Export(full.to_string()));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::DELETE, "Delete file", true).clicked() {
            acts.push(Act::Delete(NodeKind::Note, full.to_string()));
            ui.close();
        }
    }

    fn folder_menu(&self, ui: &mut egui::Ui, path: &str, acts: &mut Vec<Act>) {
        let key = format!("d:{path}");
        let has_note = self.notes.contains(&folder_note(path));
        widgets::menu(ui, widgets::MENU);
        if widgets::menu_item(ui, icons::NOTE_ADD, "New note", false).clicked() {
            acts.push(Act::NewNote(path.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::CREATE_NEW_FOLDER, "New folder", false).clicked() {
            acts.push(Act::NewFolder(path.to_string()));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::PALETTE, "Change icon or color…", false).clicked() {
            acts.push(Act::ChangeIcon(key.clone(), path.to_string()));
            ui.close();
        }
        if self.config.icon(&self.vault, &key).is_some()
            && widgets::menu_item(ui, icons::CLOSE, "Remove icon", false).clicked()
        {
            acts.push(Act::RemoveIcon(key));
            ui.close();
        }
        ui.separator();
        if widgets::menu_item(ui, icons::EDIT, "Rename", false).clicked() {
            acts.push(Act::RenameStart(NodeKind::Folder, path.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::DRIVE_FILE_MOVE, "Move to…", false).clicked() {
            acts.push(Act::Rename(NodeKind::Folder, path.to_string()));
            ui.close();
        }
        if widgets::menu_item(ui, icons::FOLDER_COPY, "Make a copy", false).clicked() {
            acts.push(Act::Copy(NodeKind::Folder, path.to_string()));
            ui.close();
        }
        ui.separator();
        self.path_menu(ui, NodeKind::Folder, path, acts);
        ui.separator();
        if widgets::menu_item(ui, icons::FOLDER_OPEN, "Show in system explorer", false).clicked() {
            acts.push(Act::Reveal(NodeKind::Folder, path.to_string()));
            ui.close();
        }
        ui.separator();
        widgets::submenu_item(ui, icons::DESCRIPTION, "Folder note", |ui| {
            if widgets::menu_item(
                ui,
                icons::NOTE_ADD,
                if has_note {
                    "Open folder note"
                } else {
                    "Create folder note"
                },
                false,
            )
            .clicked()
            {
                acts.push(Act::OpenFolderNote(path.to_string()));
                ui.close();
            }
            if has_note
                && widgets::menu_item(ui, icons::DELETE, "Delete folder note", true).clicked()
            {
                acts.push(Act::DeleteFolderNote(path.to_string()));
                ui.close();
            }
        });
        ui.separator();
        if widgets::menu_item(ui, icons::DELETE, "Delete folder", true).clicked() {
            acts.push(Act::Delete(NodeKind::Folder, path.to_string()));
            ui.close();
        }
    }

    /// One explorer row: inline rename editor, drag source and (for folders) drop target.
    #[allow(clippy::too_many_arguments)]
    fn node_row(
        &self,
        ui: &mut egui::Ui,
        kind: NodeKind,
        path: &str,
        depth: usize,
        chevron: Option<bool>,
        label: &str,
        selected: bool,
        strong: bool,
        icon: Option<(char, egui::Color32)>,
        acts: &mut Vec<Act>,
    ) -> Option<egui::Response> {
        if self
            .renaming
            .as_ref()
            .is_some_and(|(k, p)| *k == kind && p == path)
        {
            self.rename_edit(ui, kind, path, depth, icon, acts);
            return None;
        }
        let row = widgets::tree_row_icon(ui, depth, chevron, label, selected, strong, icon);
        if row.drag_started() {
            acts.push(Act::DragStart(kind, path.to_string()));
        }
        if let Some((dk, dp)) = &self.drag_node
            && kind == NodeKind::Folder
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && row.rect.contains(pos)
            && !(*dk == NodeKind::Folder && (dp == path || path.starts_with(&format!("{dp}/"))))
            && dp.rsplit_once('/').map_or("", |(p, _)| p) != path
        {
            ui.painter().rect_stroke(
                row.rect,
                crate::theme::radius(8.0),
                egui::Stroke::new(1.5, c::primary()),
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_filled(
                row.rect,
                crate::theme::radius(8.0),
                c::primary().gamma_multiply(0.12),
            );
            if ui.input(|i| i.pointer.any_released()) {
                acts.push(Act::Move(*dk, dp.clone(), path.to_string()));
            }
        }
        Some(row)
    }

    fn rename_edit(
        &self,
        ui: &mut egui::Ui,
        kind: NodeKind,
        path: &str,
        depth: usize,
        icon: Option<(char, egui::Color32)>,
        acts: &mut Vec<Act>,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let leaf = path.rsplit('/').next().unwrap_or(path);
        let id = egui::Id::unique(("rename", path));
        let edit_id = id.with("edit");
        ui.painter()
            .rect_filled(rect, radius(8.0), c::container_highest());
        ui.painter().rect_stroke(
            rect,
            radius(8.0),
            egui::Stroke::new(1.5, c::primary()),
            egui::StrokeKind::Inside,
        );
        let mut x = rect.left() + 4.0 + depth as f32 * 14.0 + 20.0;
        if let Some((glyph, color)) = icon {
            ui.painter().text(
                pos2(x + 7.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                glyph,
                crate::lucide::font(15.0),
                color,
            );
            x += 20.0;
        }
        let mut buf: String = ui
            .data(|d| d.get_temp(id))
            .unwrap_or_else(|| leaf.to_string());
        let area = egui::Rect::from_min_max(
            pos2(x, rect.top() + 2.0),
            pos2(rect.right() - 6.0, rect.bottom() - 2.0),
        );
        let resp = ui.put(
            area,
            egui::TextEdit::singleline(&mut buf)
                .id(edit_id)
                .frame(Frame::new())
                .margin(Margin::symmetric(0, 3))
                .font(FontId::proportional(13.0))
                .desired_width(f32::INFINITY),
        );
        if !ui.data(|d| d.get_temp::<bool>(id.with("init")).unwrap_or(false)) {
            ui.data_mut(|d| d.insert_temp(id.with("init"), true));
            resp.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(leaf.chars().count()),
                )));
            state.store(ui.ctx(), edit_id);
        }
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
        if resp.lost_focus() {
            let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
            ui.data_mut(|d| {
                d.remove::<String>(id);
                d.remove::<bool>(id.with("init"));
            });
            if !cancelled {
                acts.push(Act::RenameTo(kind, path.to_string(), buf));
            }
            acts.push(Act::RenameEnd);
        }
    }

    fn tree_level(
        &self,
        ui: &mut egui::Ui,
        node: &Node,
        prefix: &str,
        depth: usize,
        current: &Option<Doc>,
        acts: &mut Vec<Act>,
    ) {
        let mut folders: Vec<&String> = node.folders.keys().collect();
        folders.sort_by_key(|k| k.to_lowercase());
        let mut notes: Vec<&String> = node.notes.iter().collect();
        notes.sort_by_key(|n| n.rsplit('/').next().unwrap_or(n).to_lowercase());
        if self.sort_desc {
            folders.reverse();
            notes.reverse();
        }
        for name in folders {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let open = self.expanded.contains(&path);
            let note = folder_note(&path);
            let selected = current.as_ref() == Some(&Doc::Note(note.clone()));
            let Some(row) = self.node_row(
                ui,
                NodeKind::Folder,
                &path,
                depth,
                Some(open),
                name,
                selected,
                true,
                self.icon_for(&format!("d:{path}")),
                acts,
            ) else {
                if open {
                    self.tree_level(ui, &node.folders[name], &path, depth + 1, current, acts);
                }
                continue;
            };
            if row.clicked() {
                // The chevron only folds; the rest of the row also opens the folder's note.
                let on_chevron = row
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x < row.rect.left() + 4.0 + depth as f32 * 14.0 + 18.0);
                if on_chevron {
                    acts.push(Act::Toggle(path.clone()));
                } else {
                    acts.push(Act::OpenFolderNote(path.clone()));
                }
            }
            row.context_menu(|ui| self.folder_menu(ui, &path, acts));
            if open {
                let top = row.rect.bottom();
                self.tree_level(ui, &node.folders[name], &path, depth + 1, current, acts);
                let x = row.rect.left() + 4.0 + depth as f32 * 14.0 + 8.0;
                let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
                if bottom > top {
                    ui.painter().line_segment(
                        [pos2(x, top), pos2(x, bottom)],
                        egui::Stroke::new(1.0, c::outline_variant()),
                    );
                }
            }
        }
        for full in notes {
            // A folder's own note is reached through the folder row.
            if prefix
                .rsplit('/')
                .next()
                .is_some_and(|leaf| !prefix.is_empty() && *full == format!("{prefix}/{leaf}"))
            {
                continue;
            }
            let short = self.display_name(full);
            let short = short.as_str();
            let selected = current.as_ref() == Some(&Doc::Note(full.clone()));
            let Some(row) = self.node_row(
                ui,
                NodeKind::Note,
                full,
                depth,
                None,
                short,
                selected,
                false,
                self.icon_for(&format!("n:{full}")),
                acts,
            ) else {
                continue;
            };
            if row.clicked() {
                acts.push(Act::Open(full.clone()));
            }
            row.context_menu(|ui| self.note_menu(ui, full, acts));
        }
    }

    fn repo_tree(&mut self, ui: &mut egui::Ui) {
        if self.repos.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                widgets::supporting(ui, "Add a repository to quote its code.");
            });
            return;
        }
        // Git state of the files, refreshed after every change of the tree.
        if self.repo_status_stale && !self.backend_down {
            self.repo_status_stale = false;
            let names: Vec<String> = self
                .repos
                .iter()
                .filter_map(|r| r["name"].as_str().map(String::from))
                .collect();
            for name in names {
                self.send(
                    Request::RepoStatus(name.clone()),
                    "git.status",
                    json!({"repo": name}),
                );
            }
        }
        let mut acts = Vec::new();
        let current = self.active_doc();
        ui.spacing_mut().item_spacing.y = 0.0;
        for repo in &self.repos {
            let name = repo["name"].as_str().unwrap_or_default();
            let changes = repo["changes"].as_u64().unwrap_or(0);
            let key = format!("closed:repo:{name}");
            let open = !self.expanded.contains(&key);
            // Repository header: name in small capitals, branch and change count on the right.
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(
                    rect,
                    crate::theme::radius(6.0),
                    c::on_surface().gamma_multiply(0.05),
                );
            }
            widgets::paint_icon(
                ui.painter(),
                pos2(rect.left() + 12.0, rect.center().y),
                if open {
                    icons::EXPAND_MORE
                } else {
                    icons::CHEVRON_RIGHT
                },
                16.0,
                c::outline(),
                false,
            );
            let right = {
                let branch = self.repo_branch.get(name).cloned().unwrap_or_default();
                let mut x = rect.right() - 10.0;
                if changes > 0 {
                    let g = ui.painter().layout_no_wrap(
                        changes.to_string(),
                        FontId::new(11.0, semibold()),
                        c::on_primary(),
                    );
                    let chip = egui::Rect::from_center_size(
                        pos2(x - g.size().x / 2.0 - 6.0, rect.center().y),
                        g.size() + vec2(12.0, 4.0),
                    );
                    ui.painter().rect_filled(chip, radius(9.0), c::primary());
                    ui.painter()
                        .galley(chip.center() - g.size() / 2.0, g, c::on_primary());
                    x = chip.left() - 6.0;
                }
                if !branch.is_empty() {
                    let g = ui.painter().layout_no_wrap(
                        branch,
                        FontId::new(11.5, egui::FontFamily::Proportional),
                        c::on_surface_variant(),
                    );
                    ui.painter().galley(
                        pos2(x - g.size().x, rect.center().y - g.size().y / 2.0),
                        g.clone(),
                        c::on_surface_variant(),
                    );
                    ui.painter().text(
                        pos2(x - g.size().x - 10.0, rect.center().y),
                        egui::Align2::CENTER_CENTER,
                        crate::lucide::glyph("git-branch").unwrap_or(' '),
                        crate::lucide::font(12.0),
                        c::on_surface_variant(),
                    );
                    x -= g.size().x + 22.0;
                }
                x
            };
            let mut job = egui::text::LayoutJob::simple_singleline(
                name.to_uppercase(),
                FontId::new(11.5, semibold()),
                c::on_surface(),
            );
            job.wrap =
                egui::text::TextWrapping::truncate_at_width((right - rect.left() - 36.0).max(30.0));
            let g = ui.painter().layout_job(job);
            ui.painter().galley(
                pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0),
                g,
                c::on_surface(),
            );
            resp.context_menu(|ui| {
                widgets::menu(ui, widgets::MENU);
                for (cmd, icon, label) in [
                    (crate::files::FileCmd::NewFile, icons::NOTE_ADD, "New file…"),
                    (
                        crate::files::FileCmd::NewFolder,
                        icons::CREATE_NEW_FOLDER,
                        "New folder…",
                    ),
                    (
                        crate::files::FileCmd::Terminal,
                        icons::TERMINAL,
                        "Open in integrated terminal",
                    ),
                    (crate::files::FileCmd::Paste, icons::CONTENT_PASTE, "Paste"),
                ] {
                    if (cmd != crate::files::FileCmd::Paste || self.files.clipboard.is_some())
                        && widgets::menu_item(ui, icon, label, false).clicked()
                    {
                        acts.push(Act::File(cmd, name.to_string(), String::new(), true));
                        ui.close();
                    }
                }
            });
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                acts.push(Act::Toggle(key));
            }
            if !open {
                continue;
            }
            let files: Vec<String> = repo["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            let folders: Vec<String> = repo["folders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            let root = build(&files, &folders);
            let status = self.repo_status.get(name);
            self.repo_level(ui, name, &root, "", 0, &current, status, &mut acts);
            ui.add_space(8.0);
        }
        self.apply(acts);
    }

    fn git_color(letter: char) -> egui::Color32 {
        match letter {
            'U' | 'A' => crate::graph::good(),
            'D' => c::error(),
            'R' => c::tertiary(),
            _ => c::warn(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn repo_level(
        &self,
        ui: &mut egui::Ui,
        repo: &str,
        node: &Node,
        prefix: &str,
        depth: usize,
        current: &Option<Doc>,
        status: Option<&std::collections::HashMap<String, char>>,
        acts: &mut Vec<Act>,
    ) {
        let mut folders: Vec<&String> = node.folders.keys().collect();
        folders.sort_by_key(|k| k.to_lowercase());
        let mut files: Vec<&String> = node.notes.iter().collect();
        files.sort_by_key(|n| n.rsplit('/').next().unwrap_or(n).to_lowercase());
        for name in folders {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let key = format!("rf:{repo}:{path}");
            let open = self.expanded.contains(&key);
            // Folders show a dot when something below them changed.
            let dir_prefix = format!("{path}/");
            let changed = status.and_then(|s| {
                s.iter()
                    .filter(|(p, _)| p.starts_with(&dir_prefix))
                    .map(|(_, l)| *l)
                    .max_by_key(|l| u8::from(*l == 'M'))
            });
            let glyph =
                crate::lucide::glyph(if open { "folder-open" } else { "folder" }).unwrap_or(' ');
            let git = widgets::RowGit {
                dot: changed.map(Self::git_color),
                name_color: changed.map(|l| Self::git_color(l).gamma_multiply(0.9)),
                letter: None,
            };
            let row = widgets::fs_row(
                ui,
                depth,
                Some(open),
                name,
                false,
                (glyph, c::on_surface_variant()),
                git,
            );
            if row.clicked() {
                acts.push(Act::Toggle(key));
            }
            row.context_menu(|ui| {
                widgets::menu(ui, widgets::MENU);
                if let Some(cmd) = self.file_menu(ui, true) {
                    acts.push(Act::File(cmd, repo.to_string(), path.clone(), true));
                }
            });
            if open {
                let top = row.rect.bottom();
                self.repo_level(
                    ui,
                    repo,
                    &node.folders[name],
                    &path,
                    depth + 1,
                    current,
                    status,
                    acts,
                );
                let x = row.rect.left() + 4.0 + depth as f32 * 12.0 + 7.0;
                let bottom = ui.cursor().top();
                if bottom > top {
                    ui.painter().line_segment(
                        [pos2(x, top), pos2(x, bottom)],
                        egui::Stroke::new(1.0, c::outline_variant()),
                    );
                }
            }
        }
        for path in files {
            let short = path.rsplit('/').next().unwrap_or(path);
            let doc = Doc::File {
                repo: repo.to_string(),
                path: path.clone(),
            };
            let symbols = self.symbols.get(&(repo.to_string(), path.clone()));
            let key = format!("sym:{repo}:{path}");
            let sym_open = self.expanded.contains(&key);
            // A chevron appears once symbols are known (or not yet looked up).
            let chevron = match symbols {
                Some(s) if s.is_empty() => None,
                _ => Some(sym_open),
            };
            let letter = status.and_then(|s| s.get(path)).copied();
            let git = widgets::RowGit {
                letter: letter.map(|l| (l, Self::git_color(l))),
                name_color: letter.map(Self::git_color),
                dot: None,
            };
            let row = widgets::fs_row(
                ui,
                depth,
                chevron,
                short,
                current.as_ref() == Some(&doc),
                crate::filetype::glyph(short),
                git,
            );
            if row.clicked() {
                let on_chevron = row
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x < row.rect.left() + 4.0 + depth as f32 * 12.0 + 16.0);
                if on_chevron && chevron.is_some() {
                    acts.push(Act::Toggle(key.clone()));
                    if symbols.is_none() {
                        acts.push(Act::LoadSymbols(repo.to_string(), path.clone()));
                    }
                } else {
                    acts.push(Act::OpenFile(repo.to_string(), path.clone()));
                }
            }
            row.context_menu(|ui| {
                widgets::menu(ui, widgets::MENU);
                if widgets::menu_item(ui, icons::FORMAT_QUOTE, "Copy citation (whole file)", false)
                    .clicked()
                {
                    acts.push(Act::CopyCite(format!("![[{repo}:{path}]]")));
                    ui.close();
                }
                ui.separator();
                if let Some(cmd) = self.file_menu(ui, false) {
                    acts.push(Act::File(cmd, repo.to_string(), path.clone(), false));
                }
            });
            if sym_open {
                for symbol in symbols.into_iter().flatten() {
                    let s = symbol["name"].as_str().unwrap_or_default();
                    let cite = format!("![[{repo}:{path}::{s}]]");
                    let glyph = crate::lucide::glyph("braces").unwrap_or(' ');
                    let r = widgets::fs_row(
                        ui,
                        depth + 1,
                        None,
                        s,
                        false,
                        (glyph, c::tertiary()),
                        Default::default(),
                    )
                    .on_hover_text("Insert citation (right-click to copy)");
                    if r.clicked() {
                        acts.push(Act::Cite(cite.clone()));
                    }
                    r.context_menu(|ui| {
                        widgets::menu(ui, widgets::MENU);
                        if widgets::menu_item(ui, icons::FORMAT_QUOTE, "Copy citation", false)
                            .clicked()
                        {
                            acts.push(Act::CopyCite(cite.clone()));
                            ui.close();
                        }
                    });
                }
            }
        }
    }

    /// File system path of a note or folder.
    fn notes_path(&self, kind: NodeKind, name: &str) -> std::path::PathBuf {
        let (root, _) = crate::config::locate(&self.vault);
        let base = root.join("notes");
        if kind == NodeKind::Note {
            base.join(format!("{name}.md"))
        } else {
            base.join(name)
        }
    }

    fn apply(&mut self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Open(n) => self.open(Doc::Note(n)),
                Act::Toggle(p) => {
                    if !self.expanded.remove(&p) {
                        self.expanded.insert(p);
                    }
                }
                Act::NewNote(parent) => self.quick_note(&parent),
                Act::NewFolder(parent) => {
                    let name = if parent.is_empty() {
                        String::new()
                    } else {
                        format!("{parent}/")
                    };
                    self.dialog = Some(Dialog::NewFolder { name });
                }
                Act::Rename(kind, old) => {
                    self.dialog = Some(Dialog::Rename {
                        kind,
                        name: old.clone(),
                        old,
                    })
                }
                Act::Delete(kind, name) => self.dialog = Some(Dialog::Delete { kind, name }),
                Act::LoadSymbols(repo, path) => {
                    let params = json!({"repo": repo, "path": path});
                    self.send(Request::Symbols(repo, path), "file.read", params);
                }
                Act::OpenFile(repo, path) => self.open(Doc::File { repo, path }),
                Act::Cite(c) => {
                    if matches!(self.active_doc(), Some(Doc::Note(_))) {
                        self.insert_cite(&c);
                        self.status = "Citation inserted".into();
                    } else {
                        self.copy(c, "Citation copied");
                    }
                }
                Act::CopyCite(c) => self.copy(c, "Citation copied"),
                Act::OpenFolderNote(folder) => {
                    let note = folder_note(&folder);
                    self.expanded.insert(folder);
                    if self.notes.contains(&note) {
                        self.open(Doc::Note(note));
                    } else {
                        // First click: the folder gets its note.
                        self.notes.push(note.clone());
                        let title = note.rsplit('/').next().unwrap_or(&note).to_string();
                        self.send(
                            Request::Action,
                            "note.write",
                            json!({"name": note, "text": format!("# {title}\n")}),
                        );
                        self.open_with(Doc::Note(note), true);
                    }
                }
                Act::DeleteFolderNote(folder) => {
                    self.delete_node(NodeKind::Note, &folder_note(&folder))
                }
                Act::OpenRight(note) => {
                    let doc = Doc::Note(note);
                    self.open(doc.clone());
                    if let Some((g, _)) = self.locate(&doc) {
                        self.move_doc(&doc, crate::app::Target::Split(g, true));
                    }
                }
                Act::NewWindow(note) => self.open_in_new_window(&Doc::Note(note)),
                Act::Copy(kind, name) => {
                    let method = if kind == NodeKind::Note {
                        "note.copy"
                    } else {
                        "folder.copy"
                    };
                    self.send(Request::Action, method, json!({"name": name}));
                }
                Act::Text(text, message) => self.copy(text, message),
                Act::OpenDefault(kind, name) => {
                    self.open_default(&self.notes_path(kind, &name));
                }
                Act::Reveal(kind, name) => {
                    // Notes: their folder. Folders: the folder itself.
                    let target = self.notes_path(kind, &name);
                    let shown = if kind == NodeKind::Note {
                        target
                            .parent()
                            .map(std::path::Path::to_path_buf)
                            .unwrap_or(target)
                    } else {
                        target
                    };
                    self.open_default(&shown);
                }
                Act::ChangeIcon(key, label) => {
                    let current = self.config.icon(&self.vault, &key).cloned();
                    self.dialog = Some(Dialog::Icon {
                        key,
                        label,
                        query: String::new(),
                        color: current.as_ref().and_then(|p| p.color),
                    });
                }
                Act::RemoveIcon(key) => {
                    let vault = self.vault.clone();
                    self.config.set_icon(&vault, &key, None);
                    self.save_config();
                }
                Act::File(cmd, repo, path, folder) => self.file_command(cmd, repo, path, folder),
                Act::RenameStart(kind, path) => self.renaming = Some((kind, path)),
                Act::RenameEnd => self.renaming = None,
                Act::RenameTo(kind, old, leaf) => {
                    let leaf = leaf.trim().replace(['/', '\\'], "");
                    if !leaf.is_empty() {
                        let new = old
                            .rsplit_once('/')
                            .map_or(leaf.clone(), |(p, _)| format!("{p}/{leaf}"));
                        if new != old {
                            self.rename_node(kind, &old, &new);
                        }
                    }
                }
                Act::DragStart(kind, path) => self.drag_node = Some((kind, path)),
                Act::DragEnd => self.drag_node = None,
                Act::Move(kind, from, folder) => {
                    let leaf = from.rsplit('/').next().unwrap_or(&from).to_string();
                    let new = if folder.is_empty() {
                        leaf
                    } else {
                        format!("{folder}/{leaf}")
                    };
                    if new != from {
                        if !folder.is_empty() {
                            self.expanded.insert(folder);
                        }
                        self.rename_node(kind, &from, &new);
                    }
                }
                Act::Export(note) => {
                    let doc = Doc::Note(note);
                    self.open(doc.clone());
                    self.pending_render = Some(doc);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::title_slug;

    #[test]
    fn slug_keeps_case_and_drops_spaces() {
        assert_eq!(
            title_slug("# My new File\nrest").as_deref(),
            Some("MynewFile")
        );
        assert_eq!(
            title_slug("\n\nHallo Welt: Teil/2").as_deref(),
            Some("HalloWeltTeil2")
        );
        assert_eq!(title_slug("```py\nx"), None);
        assert_eq!(title_slug("   \n"), None);
        assert_eq!(title_slug("# ..hidden").as_deref(), Some("hidden"));
    }
}
