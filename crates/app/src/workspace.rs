//! Center area: panes with free tabs (drag to reorder, move, or split), editors and previews.
use crate::app::{Dialog, Doc, DragTab, Gui, Mode, Request, RunJob, Target};
use crate::codekeys;
use crate::completion;
use crate::icons;
use crate::live;
use crate::notemenu::NoteAction;
use crate::output::{Click, Keys, Slot};
use crate::syntax;
use crate::theme::{c, icon_font, mix, radius, semibold};
use crate::views::{banner, code_block};
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Align, FontId, Frame, Id, Layout, Margin, Rect, RichText, Sense, pos2, vec2,
};
use egui_commonmark::{Alert, AlertBundle, CommonMarkViewer};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::rc::Rc;

const HEADER: f32 = 44.0;
const GAP: f32 = 12.0;

struct GroupLayout {
    strip: Rect,
    card: Rect,
    chips: Vec<Rect>,
}

enum TabEvent {
    None,
    Select,
    Close,
    CloseOthers,
    SplitRight,
    SplitDown,
    CloseRight,
    CloseSaved,
    CloseAll,
    CopyPath,
    CopyRelPath,
    Reveal,
    Pin,
    NewWindow(bool),
    DragStart,
}

impl Gui {
    pub fn workspace(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        // Columns side by side; panes inside a column are stacked top to bottom.
        let mut cols: Vec<Vec<usize>> = Vec::new();
        for (i, g) in self.groups.iter().enumerate() {
            match cols.last_mut() {
                Some(col) if g.stacked => col.push(i),
                _ => cols.push(vec![i]),
            }
        }
        let n = cols.len();
        let usable = (area.width() - GAP * (n as f32 - 1.0)).max(100.0);
        let total: f32 = cols
            .iter()
            .map(|c| self.groups[c[0]].weight)
            .sum::<f32>()
            .max(0.01);
        let mut rects = vec![Rect::NOTHING; self.groups.len()];
        let mut x = area.left();
        let mut col_rects = Vec::new();
        for col in &cols {
            let w = usable * self.groups[col[0]].weight / total;
            let col_rect = Rect::from_min_size(pos2(x, area.top()), vec2(w, area.height()));
            col_rects.push(col_rect);
            let rows_usable = (area.height() - GAP * (col.len() as f32 - 1.0)).max(100.0);
            let rows_total: f32 = col
                .iter()
                .map(|g| self.groups[*g].vweight)
                .sum::<f32>()
                .max(0.01);
            let mut y = area.top();
            for g in col {
                let h = rows_usable * self.groups[*g].vweight / rows_total;
                rects[*g] = Rect::from_min_size(pos2(x, y), vec2(w, h));
                y += h + GAP;
            }
            x += w + GAP;
        }
        // Draggable dividers between columns.
        for i in 0..n.saturating_sub(1) {
            let (a, b) = (cols[i][0], cols[i + 1][0]);
            let handle = Rect::from_min_max(
                pos2(col_rects[i].right(), area.top() + HEADER + 8.0),
                pos2(col_rects[i + 1].left(), area.bottom()),
            );
            let r = ui.interact(
                handle.expand2(vec2(3.0, 0.0)),
                Id::unique(("pane-split", i)),
                Sense::drag(),
            );
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                ui.painter().rect_filled(
                    Rect::from_center_size(handle.center(), vec2(4.0, 48.0)),
                    radius(2.0),
                    c::outline(),
                );
            }
            if r.dragged() {
                let dw = r.drag_delta().x / usable * total;
                let min = 0.15 * total * 0.5;
                if self.groups[a].weight + dw > min && self.groups[b].weight - dw > min {
                    self.groups[a].weight += dw;
                    self.groups[b].weight -= dw;
                }
            }
        }
        // ... and between stacked panes.
        for col in &cols {
            let rows_usable = (area.height() - GAP * (col.len() as f32 - 1.0)).max(100.0);
            let rows_total: f32 = col
                .iter()
                .map(|g| self.groups[*g].vweight)
                .sum::<f32>()
                .max(0.01);
            for k in 0..col.len().saturating_sub(1) {
                let (a, b) = (col[k], col[k + 1]);
                let handle = Rect::from_min_max(
                    pos2(rects[a].left(), rects[a].bottom()),
                    pos2(rects[a].right(), rects[b].top()),
                );
                let r = ui.interact(
                    handle.expand2(vec2(0.0, 3.0)),
                    Id::unique(("pane-vsplit", a)),
                    Sense::drag(),
                );
                if r.hovered() || r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    ui.painter().rect_filled(
                        Rect::from_center_size(handle.center(), vec2(48.0, 4.0)),
                        radius(2.0),
                        c::outline(),
                    );
                }
                if r.dragged() {
                    let dh = r.drag_delta().y / rows_usable * rows_total;
                    let min = 0.15 * rows_total * 0.5;
                    if self.groups[a].vweight + dh > min && self.groups[b].vweight - dh > min {
                        self.groups[a].vweight += dh;
                        self.groups[b].vweight -= dh;
                    }
                }
            }
        }
        let mut layouts = Vec::new();
        for (gi, rect) in rects.iter().enumerate() {
            let rect = *rect;
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(rect).id_salt(("group", gi)),
                |ui| {
                    ui.set_clip_rect(rect.expand(2.0));
                    let l = self.group_ui(ui, gi, rect);
                    layouts.push(l);
                },
            );
        }
        self.drag_and_drop(ui.ctx(), &layouts);
    }

    fn group_ui(&mut self, ui: &mut egui::Ui, gi: usize, rect: Rect) -> GroupLayout {
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
        let card = Rect::from_min_max(pos2(rect.left(), rect.top() + HEADER + 8.0), rect.max);
        let pressed = ui.input(|i| i.pointer.any_pressed());
        if pressed
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| rect.contains(p))
            && self.dialog.is_none()
        {
            self.focus = gi;
        }
        let current = self.groups[gi].current().cloned();
        let markdown = current.as_ref().is_some_and(Doc::is_markdown);
        // Line numbers only exist in the source.
        if markdown
            && matches!(current, Some(Doc::File { .. }))
            && self
                .jump
                .as_ref()
                .is_some_and(|(d, ..)| Some(d) == current.as_ref())
        {
            self.groups[gi].mode = Mode::Source;
        }
        let show_mode = markdown && rect.width() > 430.0;
        let controls_w = 40.0 + 8.0 + if show_mode { 160.0 + 8.0 } else { 0.0 };
        let strip = Rect::from_min_size(
            header.min,
            vec2((header.width() - controls_w).max(60.0), HEADER),
        );
        let controls = Rect::from_min_max(pos2(strip.right(), header.top()), header.max);

        // Tabs.
        let mut new_tab = false;
        let mut chips = Vec::new();
        let mut events: Vec<(usize, TabEvent)> = Vec::new();
        ui.scope_builder(egui::UiBuilder::new().max_rect(strip), |ui| {
            egui::ScrollArea::horizontal()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .id_salt(("tab-strip", gi))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(2.0);
                        let dragging = self.drag.as_ref().map(|d| d.doc.clone());
                        for (i, doc) in self.groups[gi].docs.iter().enumerate() {
                            let dirty = self.tab(doc).is_some_and(|t| t.dirty());
                            let icon = match doc {
                                Doc::Note(_) => icons::DESCRIPTION,
                                Doc::File { .. } | Doc::External(_) => icons::CODE,
                                Doc::NewTab(_) => icons::ADD,
                                Doc::Graph => icons::ACCOUNT_TREE,
                                Doc::Settings => icons::SETTINGS,
                                Doc::Terminal => icons::TERMINAL,
                            };
                            let (ev, r) = tab_chip(
                                ui,
                                icon,
                                &doc.title(),
                                i == self.groups[gi].active,
                                dirty,
                                dragging.as_ref() == Some(doc),
                                (gi, i),
                                self.pinned.contains(&doc.key()),
                                !matches!(doc, Doc::Note(_) | Doc::File { .. } | Doc::External(_)),
                            );
                            chips.push(r);
                            events.push((i, ev));
                        }
                        // Right next to the last tab, like Obsidian.
                        if widgets::icon_button_sm(
                            ui,
                            icons::ADD,
                            "New tab (Ctrl+T)",
                            Kind::Standard,
                        )
                        .clicked()
                        {
                            new_tab = true;
                        }
                    });
                });
        });
        // Controls: mode switch, new tab, tab list.
        let mut pick = None;
        let mut mode = self.groups[gi].mode;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(controls)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let r = widgets::icon_button_sm(
                    ui,
                    icons::KEYBOARD_ARROW_DOWN,
                    "Open tabs",
                    Kind::Standard,
                );
                egui::Popup::menu(&r).show(|ui| {
                    widgets::menu(ui, widgets::MENU);
                    for (i, d) in self.groups[gi].docs.iter().enumerate() {
                        let icon = match d {
                            Doc::Note(_) => icons::DESCRIPTION,
                            Doc::File { .. } | Doc::External(_) => icons::CODE,
                            Doc::Graph => icons::ACCOUNT_TREE,
                            Doc::Settings => icons::SETTINGS,
                            Doc::Terminal => icons::TERMINAL,
                            Doc::NewTab(_) => icons::ADD,
                        };
                        if widgets::menu_choice(ui, icon, &d.title(), i == self.groups[gi].active)
                            .clicked()
                        {
                            pick = Some(i);
                            ui.close();
                        }
                    }
                });
                if show_mode {
                    ui.add_space(8.0);
                    widgets::segmented_icons(
                        ui,
                        &mut mode,
                        &[
                            (Mode::Read, icons::AUTO_STORIES, "Reading view"),
                            (
                                Mode::Split,
                                icons::VERTICAL_SPLIT,
                                "Source and reading side by side",
                            ),
                            (Mode::Source, icons::CODE, "Source"),
                            (Mode::Live, icons::EDIT_NOTE, "Live preview"),
                        ],
                        ("mode", gi),
                    );
                }
            },
        );
        self.groups[gi].mode = mode;
        if let Some(i) = pick {
            self.groups[gi].active = i;
        }
        if new_tab {
            self.focus = gi;
            self.new_tab();
        }
        for (i, ev) in events {
            match ev {
                TabEvent::Select => {
                    self.groups[gi].active = i;
                    self.focus = gi;
                }
                TabEvent::Close => self.close_in(gi, i),
                TabEvent::CloseOthers
                | TabEvent::CloseRight
                | TabEvent::CloseSaved
                | TabEvent::CloseAll => {
                    let docs = self.groups[gi].docs.clone();
                    let doomed: Vec<Doc> = docs
                        .iter()
                        .enumerate()
                        .filter(|(n, d)| {
                            !self.pinned.contains(&d.key())
                                && match ev {
                                    TabEvent::CloseOthers => *n != i,
                                    TabEvent::CloseRight => *n > i,
                                    TabEvent::CloseSaved => !self.tab(d).is_some_and(|t| t.dirty()),
                                    _ => true,
                                }
                        })
                        .map(|(_, d)| d.clone())
                        .collect();
                    for d in doomed {
                        self.close_doc(&d, false);
                    }
                }
                TabEvent::CopyPath | TabEvent::CopyRelPath => {
                    let d = self.groups[gi].docs[i].clone();
                    let text = if matches!(ev, TabEvent::CopyPath) {
                        self.doc_path(&d).map(|p| p.to_string_lossy().into_owned())
                    } else {
                        Gui::doc_rel_path(&d)
                    };
                    if let Some(t) = text {
                        self.copy(t, "Path copied");
                    }
                }
                TabEvent::Reveal => {
                    let d = self.groups[gi].docs[i].clone();
                    self.reveal_doc(&d);
                }
                TabEvent::Pin => {
                    let key = self.groups[gi].docs[i].key();
                    if !self.pinned.remove(&key) {
                        self.pinned.insert(key);
                    }
                }
                TabEvent::NewWindow(move_it) => {
                    let d = self.groups[gi].docs[i].clone();
                    self.open_in_new_window(&d);
                    if move_it {
                        self.close_doc(&d, false);
                    }
                }
                TabEvent::SplitRight => {
                    let d = self.groups[gi].docs[i].clone();
                    self.move_doc(&d, Target::Split(gi, true));
                }
                TabEvent::SplitDown => {
                    let d = self.groups[gi].docs[i].clone();
                    self.move_doc(&d, Target::Stack(gi, true));
                }
                TabEvent::DragStart => {
                    self.drag = Some(DragTab {
                        doc: self.groups[gi].docs[i].clone(),
                    });
                    self.groups[gi].active = i;
                    self.focus = gi;
                }
                TabEvent::None => {}
            }
            if gi >= self.groups.len() {
                break;
            }
        }
        if gi >= self.groups.len() {
            return GroupLayout { strip, card, chips };
        }

        // Content.
        let focused = gi == self.focus && self.groups.len() > 1;
        let current = self.groups[gi].current().cloned();
        let mode = self.groups[gi].mode;
        match current {
            None => self.paint_card(ui, card, focused, |me, ui| {
                me.message_state(
                    ui,
                    icons::EDIT_NOTE,
                    "Nothing open yet",
                    "Start a note or open one from the sidebar.",
                    false,
                )
            }),
            Some(Doc::NewTab(_)) => {
                self.paint_card(ui, card, focused, |me, ui| me.new_tab_page(ui, gi))
            }
            Some(Doc::Graph) => self.paint_card(ui, card, focused, |me, ui| me.graph_page(ui)),
            Some(Doc::Terminal) => {
                self.paint_card(ui, card, focused, |me, ui| me.terminal_page(ui))
            }
            Some(Doc::Settings) => self.paint_card(ui, card, focused, |me, ui| {
                let inner = ui.max_rect().shrink2(vec2(28.0, 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    me.settings_page(ui)
                });
            }),
            Some(doc @ (Doc::File { .. } | Doc::External(_))) if !doc.is_markdown() => {
                self.paint_card(ui, card, focused, |me, ui| me.editor(ui, &doc, false))
            }
            Some(doc) => match mode {
                Mode::Split => {
                    let half = (card.width() - GAP) / 2.0;
                    let left = Rect::from_min_size(card.min, vec2(half, card.height()));
                    let right = Rect::from_min_size(
                        pos2(card.left() + half + GAP, card.top()),
                        vec2(half, card.height()),
                    );
                    self.paint_card(ui, left, focused, |me, ui| me.editor(ui, &doc, false));
                    self.paint_card_fill(ui, right, c::container(), focused, |me, ui| {
                        let inner = ui.max_rect().shrink2(vec2(20.0, 20.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                            me.preview(ui, &doc)
                        });
                    });
                }
                Mode::Read => self.paint_card(ui, card, focused, |me, ui| {
                    let pad =
                        ((ui.max_rect().width() - crate::settings::read_width()) / 2.0).max(24.0);
                    let inner = Rect::from_min_max(
                        pos2(ui.max_rect().left() + pad, ui.max_rect().top() + 20.0),
                        pos2(ui.max_rect().right() - pad, ui.max_rect().bottom() - 8.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        me.preview(ui, &doc)
                    });
                }),
                Mode::Source => {
                    self.paint_card(ui, card, focused, |me, ui| me.editor(ui, &doc, false))
                }
                Mode::Live => self.paint_card(ui, card, focused, |me, ui| {
                    let pad = ((ui.max_rect().width() - 860.0) / 2.0).max(8.0);
                    let inner = Rect::from_min_max(
                        pos2(ui.max_rect().left() + pad, ui.max_rect().top() + 8.0),
                        pos2(ui.max_rect().right() - pad, ui.max_rect().bottom()),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        me.editor(ui, &doc, true)
                    });
                }),
            },
        }
        GroupLayout { strip, card, chips }
    }

    fn paint_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        focused: bool,
        f: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        self.paint_card_fill(ui, rect, c::container_low(), focused, f);
    }

    fn paint_card_fill(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        fill: egui::Color32,
        focused: bool,
        f: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        ui.painter().rect_filled(rect, radius(28.0), fill);
        if focused {
            ui.painter().rect_stroke(
                rect,
                radius(28.0),
                egui::Stroke::new(1.5, c::primary().gamma_multiply(0.45)),
                egui::StrokeKind::Inside,
            );
        }
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .id_salt(("card", rect.min.x as i32)),
            |ui| {
                ui.set_clip_rect(rect);
                f(self, ui);
            },
        );
    }

    /// Obsidian's empty tab: start a note or jump to a file.
    fn new_tab_page(&mut self, ui: &mut egui::Ui, gi: usize) {
        let rect = ui.max_rect();
        let body = Rect::from_center_size(rect.center() - vec2(0.0, 20.0), vec2(250.0, 220.0));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                if widgets::wide_action(ui, icons::EDIT_SQUARE, "New note", Some("Ctrl+N"))
                    .clicked()
                {
                    self.focus = gi;
                    self.quick_note("");
                }
                if widgets::wide_action(ui, icons::SEARCH, "Go to file", Some("Ctrl+O")).clicked() {
                    self.focus = gi;
                    self.dialog = Some(Dialog::Switcher {
                        query: String::new(),
                        selected: 0,
                    });
                }
                ui.add_space(2.0);
                if widgets::button(ui, "Close tab", None, Kind::Text).clicked() {
                    let at = self.groups[gi].active;
                    self.close_in(gi, at);
                }
            },
        );
    }

    fn drag_and_drop(&mut self, ctx: &egui::Context, layouts: &[GroupLayout]) {
        let Some(drag) = &self.drag else { return };
        let pos = ctx.pointer_latest_pos();
        let released = ctx.input(|i| i.pointer.any_released());
        let cancelled = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::unique("dnd"),
        ));
        let tint = c::primary().gamma_multiply(0.20);
        let mut target = None;
        if let Some(p) = pos {
            for (gi, l) in layouts.iter().enumerate() {
                if l.strip.contains(p) {
                    let idx = l
                        .chips
                        .iter()
                        .position(|c| p.x < c.center().x)
                        .unwrap_or(l.chips.len());
                    let x = l
                        .chips
                        .get(idx)
                        .map(|c| c.left() - 3.0)
                        .or_else(|| l.chips.last().map(|c| c.right() + 3.0))
                        .unwrap_or(l.strip.left());
                    painter.rect_filled(
                        Rect::from_center_size(pos2(x, l.strip.center().y), vec2(3.0, 28.0)),
                        radius(2.0),
                        c::primary(),
                    );
                    target = Some(Target::Tab(gi, idx));
                    break;
                }
                if l.card.contains(p) {
                    let w = l.card.width();
                    let h = l.card.height();
                    if p.y > l.card.bottom() - h * 0.22
                        && p.x > l.card.left() + w * 0.28
                        && p.x < l.card.right() - w * 0.28
                    {
                        painter.rect_filled(
                            Rect::from_min_size(
                                pos2(l.card.left(), l.card.center().y),
                                vec2(w, h * 0.5),
                            ),
                            radius(28.0),
                            tint,
                        );
                        target = Some(Target::Stack(gi, true));
                    } else if p.y < l.card.top() + h * 0.22
                        && p.x > l.card.left() + w * 0.28
                        && p.x < l.card.right() - w * 0.28
                    {
                        painter.rect_filled(
                            Rect::from_min_size(l.card.min, vec2(w, h * 0.5)),
                            radius(28.0),
                            tint,
                        );
                        target = Some(Target::Stack(gi, false));
                    } else if p.x < l.card.left() + w * 0.28 {
                        painter.rect_filled(
                            Rect::from_min_size(l.card.min, vec2(w * 0.5, l.card.height())),
                            radius(28.0),
                            tint,
                        );
                        target = Some(Target::Split(gi, false));
                    } else if p.x > l.card.right() - w * 0.28 {
                        painter.rect_filled(
                            Rect::from_min_size(
                                pos2(l.card.center().x, l.card.top()),
                                vec2(w * 0.5, l.card.height()),
                            ),
                            radius(28.0),
                            tint,
                        );
                        target = Some(Target::Split(gi, true));
                    } else {
                        painter.rect_filled(l.card, radius(28.0), tint);
                        target = Some(Target::Group(gi));
                    }
                    break;
                }
            }
            // Ghost chip under the pointer.
            egui::Area::new(Id::unique("drag-ghost"))
                .order(egui::Order::Tooltip)
                .fixed_pos(p + vec2(12.0, 10.0))
                .interactable(false)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(c::secondary_container())
                        .corner_radius(radius(20.0))
                        .inner_margin(Margin::symmetric(16, 9))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(drag.doc.title())
                                    .font(FontId::new(14.0, semibold()))
                                    .color(c::on_secondary_container()),
                            );
                        });
                });
        }
        if cancelled
            || (released && target.is_none())
            || (!ctx.input(|i| i.pointer.any_down()) && !released)
        {
            self.drag = None;
        } else if released && let (Some(t), Some(d)) = (target, self.drag.take()) {
            self.move_doc(&d.doc, t);
        }
        ctx.request_repaint();
    }

    // ---- editors ------------------------------------------------------------

    pub fn editor(&mut self, ui: &mut egui::Ui, doc: &Doc, live: bool) {
        if let Doc::File { repo, path } = doc {
            if crate::media::of(path).is_some() || self.binary_files.contains(&doc.key()) {
                self.media_view(ui, doc, repo, path);
            } else if live && doc.is_markdown() {
                self.note_editor(ui, doc, true);
            } else {
                self.code_editor(ui, doc);
            }
        } else if matches!(doc, Doc::External(_)) {
            self.code_editor(ui, doc);
        } else {
            self.note_editor(ui, doc, live);
        }
    }

    fn note_editor(&mut self, ui: &mut egui::Ui, doc: &Doc, live: bool) {
        let ctx = ui.ctx().clone();
        let id = completion::editor_id(doc);
        self.completion_keys(&ctx, doc);
        let down = self.backend_down;
        let blame = self.blame_info(doc);
        let idle = self.dialog.is_none() && ctx.memory(|m| m.focused().is_none());
        let note = &doc.render_name();
        let folder = self.picture_folder(doc);
        let outputs = &self.outputs;
        // Not `tab_mut`: the outputs stay readable next to it.
        let Some(tab) = self.tabs.iter_mut().find(|t| t.doc == *doc) else {
            return;
        };
        if !tab.loaded {
            if !down {
                ui.centered_and_justified(|ui| ui.spinner());
            }
            return;
        }
        if idle && live {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let cursor_line = tab.cursor.map(|c| live::line_of(&tab.text, c));
        let segments = Rc::clone(&tab.preview);
        let cite_segs: Vec<&Value> = segments
            .iter()
            .filter(|s| str_of(s, "type") == "cite")
            .collect();
        let n_cites = tab
            .text
            .split('\n')
            .scan(false, |fence, l| {
                let t = l.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    *fence = !*fence;
                    return Some(false);
                }
                Some(!*fence && t.starts_with("![[") && t.ends_with("]]") && !t[3..].contains("[["))
            })
            .filter(|x| *x)
            .count();
        let (run_blocks, run_cites) = if live {
            crate::output::slots(note, &tab.text, &tab.preview, outputs)
        } else {
            Default::default()
        };
        let heights: Vec<f32> = if live && n_cites == cite_segs.len() {
            cite_segs
                .iter()
                .zip(&run_cites)
                .map(|(s, slot)| cite_height(s) + slot.as_ref().map_or(0.0, Slot::height))
                .collect()
        } else {
            Vec::new()
        };
        let room = |open: usize| run_blocks.get(&open).map_or(0.0, Slot::height);
        let mut run: Option<(Click, RunJob)> = None;
        // Ctrl+Enter runs the block around the caret.
        if let Some(slot) = cursor_line
            .and_then(|l| {
                live::code_blocks(&tab.text)
                    .into_iter()
                    .find(|(open, _, code)| {
                        (*open..=open + code.split('\n').count() + 1).contains(&l)
                    })
            })
            .and_then(|b| run_blocks.get(&b.0))
            && ctx.memory(|m| m.has_focus(id))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
        {
            run = Some((Click::Run, slot.job.clone()));
        }
        let mut blocks: Vec<live::Block> = Vec::new();
        let mut goto: Option<(String, String, usize, usize)> = None;
        let mut goto_copy: Option<String> = None;
        let mut open_note: Option<String> = None;
        let mut code_to_copy: Option<String> = None;
        let mut reviewed: Option<(String, String)> = None;
        let mut bundle = false;
        let mut render_page = false;
        let mut caret = None;
        egui::ScrollArea::vertical()
            .id_salt(("editor", doc.key()))
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, width: f32| {
                    if live {
                        let (job, found) = live::layout(
                            buf.as_str(),
                            cursor_line,
                            width,
                            &heights,
                            &room,
                            &|t| crate::table::grid(ui, t, width).heights,
                            &|src| {
                                let uri = if src.contains("://") {
                                    src.to_string()
                                } else {
                                    format!("{folder}{src}")
                                };
                                crate::media::in_note(ui, &uri, width)
                                    .map(|(_, size)| (uri, size.y + 2.0 * PICTURE_GAP))
                            },
                        );
                        blocks = found;
                        return ui.fonts_mut(|f| f.layout_job(job));
                    }
                    let mut job =
                        syntax::code_job(buf.as_str(), "md", crate::settings::code_size(), width);
                    job.wrap.max_width = width;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let size = ui.available_size();
                let backdrop = ui.painter().add(egui::Shape::Noop);
                let mut edit = egui::TextEdit::multiline(&mut tab.text)
                    .id(id)
                    .frame(Frame::new().inner_margin(Margin::symmetric(22, 14)))
                    .desired_width(f32::INFINITY)
                    .min_size(size)
                    .lock_focus(true)
                    .hint_text("Start writing. The first line becomes the title.")
                    .layouter(&mut layouter);
                if live {
                    edit = edit.font(FontId::new(
                        crate::settings::text_size(),
                        egui::FontFamily::Proportional,
                    ));
                } else {
                    edit = edit.code_editor();
                }
                // A right click (or Ctrl+click on a link) must not move the caret or turn a card back into source.
                let (right_press, ctrl_press) = ui.input(|i| {
                    (
                        i.pointer.button_pressed(egui::PointerButton::Secondary),
                        i.pointer.button_pressed(egui::PointerButton::Primary)
                            && i.modifiers.command,
                    )
                });
                let before =
                    egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
                let output = edit.show(ui);
                if (right_press || ctrl_press)
                    && let Some(range) = before
                {
                    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), id);
                }
                if output.response.changed() {
                    tab.edited = std::time::Instant::now();
                }
                if let (Some(lines), Some(cur)) = (&blame, tab.cursor)
                    && output.response.has_focus()
                {
                    crate::blame::paint(ui, &output, &tab.text, cur, lines, tab.dirty());
                }
                let Painted {
                    hovered,
                    copy_clicked,
                    code_copied,
                    reviewed: review_clicked,
                    run: clicked,
                    in_table,
                } = if live {
                    paint_blocks(
                        ui,
                        backdrop,
                        &output,
                        &blocks,
                        &cite_segs,
                        cursor_line,
                        &tab.text,
                        &run_blocks,
                        &run_cites,
                    )
                } else {
                    Painted::default()
                };
                if clicked.is_some() {
                    run = clicked;
                }
                // A click on a table puts the caret where the text was, although the table turns into source right away.
                let press = id.with("table-press");
                let (pressed, held, moved) = ui.input(|i| {
                    (
                        i.pointer.button_pressed(egui::PointerButton::Primary),
                        i.pointer.primary_down() || i.pointer.primary_released(),
                        i.pointer.is_decidedly_dragging(),
                    )
                });
                if pressed
                    && !ctrl_press
                    && output.response.hovered()
                    && let Some(idx) = in_table
                {
                    ui.data_mut(|d| d.insert_temp(press, idx));
                }
                let table_caret = ui.data(|d| d.get_temp::<usize>(press));
                if let Some(idx) = table_caret {
                    if held && !moved {
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(idx),
                            )));
                        state.store(ui.ctx(), id);
                        tab.cursor = Some(idx);
                    } else {
                        ui.data_mut(|d| d.remove::<usize>(press));
                    }
                }
                if let Some(code) = code_copied {
                    code_to_copy = Some(code);
                }
                if let Some(seg) = review_clicked.and_then(|i| cite_segs.get(i)) {
                    reviewed = Some((
                        str_of(seg, "cite").to_string(),
                        str_of(seg, "hash").to_string(),
                    ));
                }
                if let Some(i) = copy_clicked {
                    code_to_copy = Some(str_of(cite_segs[i], "code").to_string());
                }
                if ctrl_press {
                    let pos = ui.input(|i| i.pointer.interact_pos());
                    if let Some(t) = hovered
                        .and_then(|i| cite_segs.get(i))
                        .and_then(|s| cite_target(s))
                    {
                        goto = Some(t);
                    } else if let Some(pos) = pos
                        && output.response.rect.contains(pos)
                    {
                        let idx = in_table.unwrap_or_else(|| {
                            usize::from(
                                output.galley.cursor_from_pos(pos - output.galley_pos).index,
                            )
                        });
                        match crate::edit::link_at(&tab.text, idx) {
                            Some(crate::edit::LinkAt::Url(url)) => {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url))
                            }
                            Some(crate::edit::LinkAt::Wiki(inner))
                                if inner.contains(':') && inner.contains('/') =>
                            {
                                goto = cite_target(&serde_json::json!({"cite": inner}));
                            }
                            Some(crate::edit::LinkAt::Wiki(inner)) => open_note = Some(inner),
                            None => {}
                        }
                    }
                }
                // Remember which card a right click started on (the menu opens a frame later).
                if right_press {
                    ui.data_mut(|d| d.insert_temp(id.with("cite-hit"), hovered));
                }
                let hit: Option<usize> = ui
                    .data(|d| d.get_temp::<Option<usize>>(id.with("cite-hit")))
                    .flatten();
                let target = hit
                    .and_then(|i| cite_segs.get(i))
                    .and_then(|s| cite_target(s));
                let mut pending: Option<NoteAction> = None;
                output.response.context_menu(|ui| {
                    widgets::menu(ui, widgets::MENU);
                    if let Some((repo, path, line, last)) = &target {
                        if widgets::menu_item(
                            ui,
                            icons::OPEN_IN_NEW,
                            &format!("Go to {path}, line {line}"),
                            false,
                        )
                        .clicked()
                        {
                            goto = Some((repo.clone(), path.clone(), *line, *last));
                            ui.close();
                        }
                        if widgets::menu_item(ui, icons::CONTENT_COPY, "Copy code", false).clicked()
                        {
                            code_to_copy =
                                Some(str_of(cite_segs[hit.unwrap_or(0)], "code").to_string());
                            ui.close();
                        }
                        if widgets::menu_item(ui, icons::FORMAT_QUOTE, "Copy citation", false)
                            .clicked()
                        {
                            goto_copy =
                                Some(str_of(cite_segs[hit.unwrap_or(0)], "cite").to_string());
                            ui.close();
                        }
                        if let Some(Some(slot)) = hit.and_then(|i| run_cites.get(i))
                            && !slot.running
                            && widgets::menu_item(ui, icons::PLAY_ARROW, "Run this code", false)
                                .clicked()
                        {
                            run = Some((Click::Run, slot.job.clone()));
                            ui.close();
                        }
                        ui.separator();
                    }
                    pending = crate::notemenu::note_menu(ui);
                });
                if let Some(action) = pending {
                    match action {
                        NoteAction::Copy | NoteAction::Cut
                            if target.is_some() && before.is_none_or(|r| r.is_empty()) =>
                        {
                            code_to_copy =
                                Some(str_of(cite_segs[hit.unwrap_or(0)], "code").to_string());
                        }
                        NoteAction::Bundle => bundle = true,
                        NoteAction::Render => render_page = true,
                        other => {
                            let range = egui::TextEdit::load_state(ui.ctx(), id)
                                .and_then(|s| s.cursor.char_range())
                                .map_or(
                                    (tab.text.chars().count(), tab.text.chars().count()),
                                    |r| {
                                        (
                                            usize::from(r.primary.index),
                                            usize::from(r.secondary.index),
                                        )
                                    },
                                );
                            let new = crate::notemenu::apply(ui.ctx(), &mut tab.text, range, other);
                            tab.edited = std::time::Instant::now();
                            if let Some((a, b)) = new {
                                let mut state =
                                    egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(a),
                                        egui::text::CCursor::new(b),
                                    )));
                                state.store(ui.ctx(), id);
                            }
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                    }
                }
                if let Some(range) = output
                    .cursor_range
                    .filter(|_| !right_press && !ctrl_press && table_caret.is_none())
                {
                    let idx = usize::from(range.primary.index);
                    tab.cursor = Some(idx);
                    if output.response.has_focus() && range.is_empty() {
                        let rect = output.galley.pos_from_cursor(range.primary);
                        let anchor = output.galley_pos + rect.left_bottom().to_vec2();
                        let byte = tab
                            .text
                            .char_indices()
                            .nth(idx)
                            .map_or(tab.text.len(), |(b, _)| b);
                        let line_start = tab.text[..byte].rfind('\n').map_or(0, |p| p + 1);
                        let line_end = tab.text[byte..]
                            .find('\n')
                            .map_or(tab.text.len(), |p| byte + p);
                        caret = Some((
                            tab.text[line_start..byte].to_string(),
                            tab.text[byte..line_end].to_string(),
                            idx,
                            anchor,
                        ));
                    }
                }
            });
        if let Some((click, job)) = run {
            self.output_click(click, job);
        }
        if let Some((cite, hash)) = reviewed {
            self.mark_reviewed(doc, &cite, &hash);
        }
        if bundle {
            self.open_bundle();
        }
        if render_page {
            self.render_page(doc);
        }
        if let Some((repo, path, line, last)) = goto {
            self.goto_source(&repo, &path, line, last);
        }
        if let Some(cite) = goto_copy {
            self.copy(
                format!(
                    "![[{}]]",
                    cite.trim_start_matches("![[").trim_end_matches("]]")
                ),
                "Citation copied",
            );
        }
        if let Some(name) = open_note {
            self.open_link(&name);
        }
        if let Some(code) = code_to_copy {
            self.copy(code, "Code copied");
        }
        match caret {
            Some((prefix, after, idx, anchor)) => {
                self.update_completion(doc, &prefix, &after, idx, anchor)
            }
            None => {
                let over_popup = self
                    .comp_rect
                    .zip(ctx.input(|i| i.pointer.latest_pos()))
                    .is_some_and(|(r, p)| r.expand(4.0).contains(p));
                if self.completion.as_ref().is_some_and(|c| c.doc == *doc)
                    && !ctx.memory(|m| m.has_focus(id))
                    && !over_popup
                {
                    self.completion = None;
                }
            }
        }
    }

    /// File editor: line numbers, syntax highlighting, auto-indent, citation menu.
    fn code_editor(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let ctx = ui.ctx().clone();
        let id = completion::editor_id(doc);
        let down = self.backend_down;
        let (repo, path) = match doc.clone() {
            Doc::File { repo, path } => (repo, path),
            Doc::External(path) => (String::new(), path),
            _ => return,
        };
        let read_only = matches!(doc, Doc::External(_));
        self.code_popup_keys(&ctx, doc);
        let blame = if read_only {
            None
        } else {
            self.blame_info(doc)
        };
        let view = self.code_view(doc);
        let find_state = self.find.clone().filter(|f| f.doc == *doc);
        let Some(tab) = self.tab_mut(doc) else { return };
        if !tab.loaded {
            if !down {
                ui.centered_and_justified(|ui| ui.spinner());
            }
            return;
        }
        let lang = path
            .rsplit('.')
            .next()
            .filter(|e| *e != path)
            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or("txt"))
            .to_string();
        let before = tab.text.clone();
        // Characters that open or narrow suggestions (pairs insert them themselves).
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect()
        });
        if !read_only {
            let editing = crate::codekeys::handle(&ctx, id, &mut tab.text, &lang);
            if code_keys(&ctx, id, &mut tab.text) || editing {
                tab.edited = std::time::Instant::now();
            }
        }
        let symbols = tab.symbols.clone();
        let full = ui.max_rect();
        let bar = ui.scope(|ui| breadcrumb(ui, &repo, &path)).response.rect;
        let status = Rect::from_min_max(
            pos2(full.center().x, bar.top()),
            pos2(full.right() - 16.0, bar.bottom()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(status)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| self.code_status(ui, doc),
        );
        ui.add_space(2.0);
        self.code_banner(ui, doc);
        let panel = self.panel_height(doc);
        let area = Rect::from_min_max(full.min, full.max - vec2(0.0, panel));
        // Before the panel: drawing it moves the cursor to the bottom.
        let body = Rect::from_min_max(
            pos2(area.left(), ui.cursor().top().min(area.bottom())),
            area.max,
        );
        if panel > 0.0 {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(Rect::from_min_max(
                    pos2(full.left(), area.bottom()),
                    full.max,
                )),
                |ui| self.code_panel(ui, doc),
            );
        }
        let mut out: Option<crate::lsp::EditorOut> = None;
        let place = self.lsp.jump.take_if(|(d, _, _)| d == doc);
        let mut find_count = 0usize;
        let mut find_scrolled = false;
        let mut action = None;
        let mut note_link: Option<String> = None;
        let jump_line = match &self.jump {
            Some((d, line, last)) if d == doc => Some((*line, *last)),
            _ => None,
        };
        if jump_line.is_some() {
            self.jump = None;
        }
        let Some(tab) = self.tab_mut(doc) else { return };
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::both()
                .id_salt(("code", doc.key()))
                .auto_shrink(false)
                .show(ui, |ui| {
                    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _w: f32| {
                        let job = syntax::code_job(
                            buf.as_str(),
                            &lang,
                            crate::settings::code_size(),
                            f32::INFINITY,
                        );
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let size = ui.available_size();
                    // A right click moves the caret and drops the selection: remember the one from before.
                    let sel_key = id.with("selection");
                    let menu_open = egui::Popup::is_any_open(ui.ctx());
                    let pressed =
                        ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
                    let down = ui.input(|i| {
                        i.pointer.button_down(egui::PointerButton::Secondary)
                            || i.pointer.button_released(egui::PointerButton::Secondary)
                    });
                    if (pressed && !menu_open) || (!menu_open && !down) {
                        let now = egui::TextEdit::load_state(ui.ctx(), id)
                            .and_then(|s| s.cursor.char_range())
                            .map(|r| {
                                (usize::from(r.primary.index), usize::from(r.secondary.index))
                            });
                        ui.data_mut(|d| d.insert_temp(sel_key, now));
                    }
                    let remembered: Option<(usize, usize)> = ui
                        .data(|d| d.get_temp::<Option<(usize, usize)>>(sel_key))
                        .flatten();
                    let mut fixed: &str = &before;
                    let buffer: &mut dyn egui::TextBuffer =
                        if read_only { &mut fixed } else { &mut tab.text };
                    let output = egui::TextEdit::multiline(buffer)
                        .id(id)
                        .font(FontId::new(
                            crate::settings::code_size(),
                            egui::FontFamily::Monospace,
                        ))
                        .frame(Frame::new().inner_margin(Margin {
                            left: 70,
                            right: 24,
                            top: 12,
                            bottom: 48,
                        }))
                        .desired_width(size.x)
                        .min_size(size)
                        .lock_focus(true)
                        .layouter(&mut layouter)
                        .show(ui);
                    if output.response.changed() {
                        tab.edited = std::time::Instant::now();
                    }
                    if pressed
                        && !menu_open
                        && let Some((p, q)) = remembered
                        && p != q
                    {
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(q),
                                egui::text::CCursor::new(p),
                            )));
                        state.store(ui.ctx(), id);
                    }
                    if let Some(f) = find_state.as_ref().filter(|f| !f.query.is_empty()) {
                        let matches = find_matches(&tab.text, &f.query);
                        find_count = matches.len();
                        let clip = ui.clip_rect();
                        let origin = output.galley_pos.to_vec2();
                        let now = f.current % matches.len().max(1);
                        for (n, (s, l)) in matches.iter().enumerate() {
                            let r1 = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(*s))
                                .translate(origin);
                            let r2 = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(s + l))
                                .translate(origin);
                            if r1.top() > clip.bottom() {
                                break;
                            }
                            if r2.bottom() < clip.top()
                                || (r1.center().y - r2.center().y).abs() > 2.0
                            {
                                continue;
                            }
                            let rect = Rect::from_min_max(r1.left_top(), r2.right_bottom());
                            let color = if n == now {
                                c::primary().gamma_multiply(0.55)
                            } else {
                                c::warn().gamma_multiply(0.28)
                            };
                            ui.painter()
                                .rect_filled(rect.expand2(vec2(1.0, 0.0)), 3.0, color);
                        }
                        if f.goto
                            && let Some((s, l)) = matches.get(now)
                        {
                            let r1 = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(*s))
                                .translate(origin);
                            let r2 = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(s + l))
                                .translate(origin);
                            ui.scroll_to_rect(
                                Rect::from_min_max(r1.left_top(), r2.right_bottom())
                                    .expand2(vec2(60.0, 60.0)),
                                Some(Align::Center),
                            );
                            find_scrolled = true;
                        }
                    }
                    let geom = crate::lsp::Geom {
                        galley: output.galley.clone(),
                        pos: output.galley_pos,
                        clip: ui.clip_rect(),
                    };
                    crate::lsp::paint(ui, &geom, &view, output.response.rect.left());
                    // Char under the pointer, only where there is text.
                    let over = ui
                        .input(|i| i.pointer.hover_pos())
                        .filter(|p| output.response.contains_pointer() && geom.clip.contains(*p))
                        .and_then(|p| {
                            let idx = usize::from(
                                output.galley.cursor_from_pos(p - output.galley_pos).index,
                            );
                            let row = geom.char_rect(idx);
                            (row.y_range().contains(p.y) && (p.x - row.left()).abs() < 12.0)
                                .then_some(idx)
                        });
                    let (ctrl, clicked) =
                        ui.input(|i| (i.modifiers.command, i.pointer.primary_clicked()));
                    let mut jump_to = None;
                    // Links in "Cited in [[note]]" comments.
                    for (s, e) in crate::citecomments::links(&tab.text) {
                        let (r1, r2) = (geom.char_rect(s), geom.char_rect(e));
                        ui.painter().line_segment(
                            [r1.left_bottom(), r2.left_bottom()],
                            egui::Stroke::new(1.0, c::primary().gamma_multiply(0.6)),
                        );
                    }
                    let link = over.and_then(|i| crate::citecomments::link_at(&tab.text, i));
                    if let Some((s, e, name)) = &link {
                        if ctrl {
                            let (r1, r2) = (geom.char_rect(*s), geom.char_rect(*e));
                            ui.painter().line_segment(
                                [r1.left_bottom(), r2.left_bottom()],
                                egui::Stroke::new(1.8, c::primary()),
                            );
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            if clicked {
                                note_link = Some(name.clone());
                            }
                        } else {
                            (*output.response)
                                .clone()
                                .on_hover_text_at_pointer(format!("Ctrl+click to open {name}"));
                        }
                    } else if ctrl
                        && let Some((idx, (s, e, _))) =
                            over.and_then(|i| Some((i, codekeys::word_at(&tab.text, i)?)))
                    {
                        let (r1, r2) = (geom.char_rect(s), geom.char_rect(e));
                        ui.painter().line_segment(
                            [r1.left_bottom(), r2.left_bottom()],
                            egui::Stroke::new(1.3, c::primary()),
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if clicked {
                            jump_to = Some(idx.clamp(s, e.saturating_sub(1).max(s)));
                        }
                    }
                    // The place under a right click, for the context menu.
                    if pressed
                        && !menu_open
                        && let Some(p) = ui
                            .input(|i| i.pointer.interact_pos())
                            .filter(|p| output.response.rect.contains(*p))
                    {
                        let idx =
                            usize::from(output.galley.cursor_from_pos(p - output.galley_pos).index);
                        ui.data_mut(|d| d.insert_temp(id.with("menu-at"), idx));
                    }
                    if let Some((_, start, end)) = place {
                        let (s, e) = (
                            crate::lsp::text::from_lsp(&tab.text, start.0, start.1),
                            crate::lsp::text::from_lsp(&tab.text, end.0, end.1),
                        );
                        ui.scroll_to_rect(
                            geom.char_rect(s).expand2(vec2(80.0, 40.0)),
                            Some(Align::Center),
                        );
                        let mut state =
                            egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(s),
                                egui::text::CCursor::new(e),
                            )));
                        state.store(ui.ctx(), id);
                        tab.cursor = Some(e);
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    if let Some((line, last)) = jump_line {
                        // Rows of the whole section, so it can be scrolled into view and selected.
                        let mut n = 1;
                        let mut span: Option<Rect> = None;
                        for placed in &output.galley.rows {
                            if n >= line && n <= last {
                                let r = placed.rect().translate(output.galley_pos.to_vec2());
                                span = Some(span.map_or(r, |s| s.union(r)));
                            }
                            if placed.ends_with_newline {
                                n += 1;
                            }
                        }
                        if let Some(rect) = span {
                            let view = ui.clip_rect().height();
                            if rect.height() + 60.0 < view {
                                ui.scroll_to_rect(
                                    rect.expand2(vec2(0.0, 40.0)),
                                    Some(Align::Center),
                                );
                            } else {
                                ui.scroll_to_rect(
                                    Rect::from_min_size(rect.min, vec2(1.0, view - 60.0)),
                                    Some(Align::TOP),
                                );
                            }
                            let lens: Vec<usize> =
                                tab.text.split('\n').map(|l| l.chars().count()).collect();
                            let start: usize = lens.iter().take(line - 1).map(|l| l + 1).sum();
                            let finish: usize = lens
                                .iter()
                                .take(last)
                                .map(|l| l + 1)
                                .sum::<usize>()
                                .saturating_sub(1)
                                .max(start);
                            let mut state =
                                egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(start),
                                    egui::text::CCursor::new(finish),
                                )));
                            state.store(ui.ctx(), id);
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                    }
                    // Gutter and current line.
                    let origin = output.galley_pos;
                    let left = output.response.rect.left();
                    let cursor_row = output.cursor_range.map(|r| r.primary);
                    let mut line_no = 0;
                    let painter = ui.painter();
                    for placed in &output.galley.rows {
                        let rect = placed.rect().translate(origin.to_vec2());
                        line_no += 1;
                        painter.text(
                            pos2(left + 56.0, rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            line_no.to_string(),
                            FontId::new(12.5, egui::FontFamily::Monospace),
                            c::outline(),
                        );
                        if let Some(cur) = cursor_row {
                            let r = output.galley.pos_from_cursor(cur);
                            if (r.center().y + origin.y - rect.center().y).abs() < 2.0 {
                                painter.rect_filled(
                                    egui::Rect::from_min_max(
                                        pos2(left + 64.0, rect.top()),
                                        pos2(output.response.rect.right(), rect.bottom()),
                                    ),
                                    0.0,
                                    c::on_surface().gamma_multiply(0.045),
                                );
                            }
                        }
                    }
                    if place.is_none()
                        && let Some(range) = output.cursor_range
                    {
                        tab.cursor = Some(usize::from(range.primary.index));
                    }
                    if let (Some(lines), Some(cur)) = (&blame, tab.cursor)
                        && output.response.has_focus()
                    {
                        crate::blame::paint(ui, &output, &tab.text, cur, lines, tab.dirty());
                    }
                    // Selection → citation.
                    let sel = remembered.map(|(p, q)| (p.min(q), p.max(q)));
                    let text = &tab.text;
                    let mut command = None;
                    let at: usize = ui.data(|d| d.get_temp(id.with("menu-at"))).unwrap_or(0);
                    output.response.context_menu(|ui| {
                        widgets::menu(ui, widgets::MENU_WIDE);
                        if let Some(cmd) = crate::lsp::menu(ui, &view) {
                            command = Some((cmd, at, sel.filter(|(a, b)| a != b)));
                        }
                        ui.separator();
                        action = citation_menu(ui, text, sel, &symbols, &repo, &path);
                        ui.separator();
                        if widgets::menu_item(ui, icons::INVENTORY_2, "Create bundle…", false)
                            .clicked()
                        {
                            action = Some(MenuAction::Bundle);
                            ui.close();
                        }
                    });
                    out = Some(crate::lsp::EditorOut {
                        geom,
                        focused: output.response.has_focus(),
                        changed: tab.text != before,
                        caret: tab.cursor,
                        hover: over,
                        jump: jump_to,
                        command,
                    });
                });
        });
        if let Some(out) = out {
            self.code_events(&ctx, doc, out, &typed);
        }
        if let Some(mut f) = find_state {
            f.goto &= !find_scrolled;
            self.find_bar(&ctx, doc, area, f, find_count);
        }
        if let Some(name) = note_link {
            // Never creates a note: the comment may come from another notebook.
            if self.notes.contains(&name) {
                self.open(Doc::Note(name));
            } else {
                self.status = format!("{name} isn't in this notebook");
            }
        }
        match action {
            Some(MenuAction::Copy(t, msg)) => self.copy(t, msg),
            Some(MenuAction::Bundle) => self.open_bundle(),
            None => {}
        }
    }

    /// Search field over the top right corner of a code editor.
    fn find_bar(
        &mut self,
        ctx: &egui::Context,
        doc: &Doc,
        area: Rect,
        mut f: crate::app::Find,
        count: usize,
    ) {
        let mut close = false;
        let width = 330.0;
        egui::Area::new(egui::Id::unique(("find-bar", doc.key())))
            .order(egui::Order::Foreground)
            .fixed_pos(area.right_top() + vec2(-width - 18.0, 40.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(c::overlay())
                    .corner_radius(radius(14.0))
                    .stroke(egui::Stroke::new(1.0, c::outline_variant()))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 16,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let field = ui.add(
                                egui::TextEdit::singleline(&mut f.query)
                                    .id(egui::Id::unique(("find-input", doc.key())))
                                    .hint_text("Find")
                                    .align(egui::Align2::LEFT_CENTER)
                                    .frame(Frame::new())
                                    .desired_width(150.0),
                            );
                            if f.focus {
                                field.request_focus();
                                f.focus = false;
                            }
                            if field.changed() {
                                f.current = 0;
                                f.goto = true;
                            }
                            let label = if f.query.is_empty() {
                                String::new()
                            } else if count == 0 {
                                "No results".into()
                            } else {
                                format!("{} of {}", f.current % count + 1, count)
                            };
                            ui.label(
                                RichText::new(label)
                                    .size(12.0)
                                    .color(c::on_surface_variant()),
                            );
                            let step = |f: &mut crate::app::Find, back: bool| {
                                if count > 0 {
                                    f.current = if back {
                                        (f.current % count + count - 1) % count
                                    } else {
                                        (f.current + 1) % count
                                    };
                                    f.goto = true;
                                }
                            };
                            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let back = ui.input(|i| i.modifiers.shift);
                                step(&mut f, back);
                                field.request_focus();
                            }
                            if widgets::icon_button_sm(
                                ui,
                                icons::KEYBOARD_ARROW_UP,
                                "Previous match",
                                Kind::Standard,
                            )
                            .clicked()
                            {
                                step(&mut f, true);
                            }
                            if widgets::icon_button_sm(
                                ui,
                                icons::KEYBOARD_ARROW_DOWN,
                                "Next match",
                                Kind::Standard,
                            )
                            .clicked()
                            {
                                step(&mut f, false);
                            }
                            if widgets::icon_button_sm(
                                ui,
                                icons::CLOSE,
                                "Close (Esc)",
                                Kind::Standard,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                            if (field.has_focus() || field.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.find = None;
            ctx.memory_mut(|m| m.request_focus(completion::editor_id(doc)));
        } else {
            self.find = Some(f);
        }
    }

    /// Relative addresses of pictures start here.
    fn picture_folder(&self, doc: &Doc) -> String {
        self.doc_path(doc)
            .and_then(|p| p.parent().map(|p| format!("file://{}/", p.display())))
            .unwrap_or_else(|| "file://".into())
    }

    pub fn preview(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let note = doc.render_name();
        // Pictures are looked up next to the document.
        let folder = self.picture_folder(doc);
        let mut relative: Option<String> = None;
        let Some(tab) = self.tab(doc) else { return };
        let segments = Rc::clone(&tab.preview);
        let loading = !tab.loaded || (tab.rendered.is_none() && segments.is_empty());
        let mut jump = None;
        let mut history = None;
        let mut reviewed = None;
        let mut run: Option<(Click, RunJob)> = None;
        let (mut block_keys, mut cite_keys) = (Keys::default(), Keys::default());
        let mut bundle = false;
        let mut source: Option<(String, String, usize, usize)> = None;
        let mut copied: Option<String> = None;
        let mut code_to_copy: Option<String> = None;
        // Registered first, so cards and buttons above keep their clicks.
        let page = ui.interact(
            ui.max_rect(),
            ui.scope_id().with(("preview-page", doc.key())),
            Sense::click(),
        );
        let mut render_page = false;
        page.context_menu(|ui| {
            widgets::menu(ui, widgets::MENU);
            if widgets::menu_item(ui, icons::INVENTORY_2, "Create bundle…", false).clicked() {
                bundle = true;
                ui.close();
            }
            if widgets::menu_item(ui, icons::HTML, "Render page…", false).clicked() {
                render_page = true;
                ui.close();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt(("preview-scroll", doc.key()))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.0);
                ui.add_space(4.0);
                if loading && !self.backend_down {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.spinner();
                    });
                }
                for (i, seg) in segments.iter().enumerate() {
                    ui.push_id(i, |ui| match str_of(seg, "type") {
                        "text" => {
                            let md = str_of(seg, "text");
                            let in_repo = matches!(doc, Doc::File { .. });
                            let links: Vec<String> = pulldown_cmark::Parser::new(md)
                                .filter_map(|e| {
                                    if let pulldown_cmark::Event::Start(
                                        pulldown_cmark::Tag::Link { dest_url, .. },
                                    ) = e
                                    {
                                        Some(dest_url.to_string())
                                    } else {
                                        None
                                    }
                                })
                                .filter(|l| {
                                    l.starts_with("zb:")
                                        || (in_repo && !l.starts_with('#') && !l.contains(':'))
                                })
                                .collect();
                            self.markdown.link_hooks_clear();
                            for l in &links {
                                self.markdown.add_link_hook(l.clone());
                            }
                            ui.scope(|ui| {
                                // Rows of wrapped text must not inherit the 40 dp control height.
                                ui.spacing_mut().interact_size.y = 18.0;
                                crate::theme::reading(ui);
                                CommonMarkViewer::new()
                                    .alerts(alerts())
                                    .default_implicit_uri_scheme(folder.as_str())
                                    .show(ui, &mut self.markdown, &live::plain_callouts(md));
                            });
                            if let Some(l) = links
                                .iter()
                                .find(|l| self.markdown.get_link_hook(l) == Some(true))
                            {
                                match l.strip_prefix("zb:") {
                                    Some(name) => jump = Some(name.replace("%20", " ")),
                                    None => relative = Some(l.clone()),
                                }
                            }
                        }
                        "cite" => {
                            let cite = str_of(seg, "cite");
                            // Counted for every citation, like the live editor does.
                            let job = (seg["runnable"] == true)
                                .then(|| crate::output::cite_job(&note, seg, &mut cite_keys));
                            let out = job.as_ref().and_then(|j| self.outputs.get(&j.key));
                            // Registered before the card's own widgets so buttons inside keep priority.
                            let card_id = egui::Id::unique(("cite-card", doc.key(), i));
                            let last: Option<Rect> = ui.data(|d| d.get_temp(card_id));
                            if let Some(r) = last.and_then(|r| cite_target(seg).map(|t| (r, t))) {
                                let resp = ui.interact(r.0, card_id.with("menu"), Sense::click());
                                let (repo, path, line, last) = r.1;
                                resp.context_menu(|ui| {
                                    widgets::menu(ui, widgets::MENU);
                                    if widgets::menu_item(
                                        ui,
                                        icons::OPEN_IN_NEW,
                                        &format!("Go to {path}, line {line}"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        source = Some((repo.clone(), path.clone(), line, last));
                                        ui.close();
                                    }
                                    if job.as_ref().is_some_and(|_| {
                                        widgets::menu_item(
                                            ui,
                                            icons::PLAY_ARROW,
                                            "Run this code",
                                            false,
                                        )
                                        .clicked()
                                    }) {
                                        run = job.clone().map(|j| (Click::Run, j));
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        icons::CONTENT_COPY,
                                        "Copy code",
                                        false,
                                    )
                                    .clicked()
                                    {
                                        code_to_copy = Some(str_of(seg, "code").to_string());
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        icons::FORMAT_QUOTE,
                                        "Copy citation",
                                        false,
                                    )
                                    .clicked()
                                    {
                                        copied = Some(cite.to_string());
                                        ui.close();
                                    }
                                });
                            }
                            let shown =
                                widgets::card(c::container_high(), 22.0, 16).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui
                                            .allocate_exact_size(vec2(24.0, 28.0), Sense::hover());
                                        ui.painter().text(
                                            r.center(),
                                            egui::Align2::CENTER_CENTER,
                                            icons::FORMAT_QUOTE,
                                            icon_font(true, 22.0),
                                            c::primary(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(str_of(seg, "title"))
                                                    .font(FontId::new(15.0, semibold())),
                                            )
                                            .truncate(),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if let Some(job) = &job {
                                                    run_button(ui, job, out, &mut run);
                                                }
                                                if seg["error"].is_null()
                                                    && widgets::icon_button(
                                                        ui,
                                                        icons::CONTENT_COPY,
                                                        "Copy code",
                                                        Kind::Standard,
                                                    )
                                                    .clicked()
                                                {
                                                    code_to_copy =
                                                        Some(str_of(seg, "code").to_string());
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    icons::HISTORY,
                                                    "Show history of this citation",
                                                    Kind::Standard,
                                                )
                                                .clicked()
                                                {
                                                    history = Some(cite.to_string());
                                                }
                                                if let Some(rev) = seg["pinned"].as_str() {
                                                    widgets::chip(
                                                        ui,
                                                        Some(icons::LOCK),
                                                        rev,
                                                        c::secondary_container(),
                                                        c::on_secondary_container(),
                                                    );
                                                }
                                                if let Some(start) = seg["start"].as_u64() {
                                                    widgets::chip(
                                                        ui,
                                                        None,
                                                        &widgets::lines_label(
                                                            start,
                                                            seg["end"].as_u64(),
                                                        ),
                                                        c::secondary_container(),
                                                        c::on_secondary_container(),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                    if let Some(error) = seg["error"].as_str() {
                                        ui.add_space(6.0);
                                        banner(
                                            ui,
                                            c::error_container(),
                                            c::on_error_container(),
                                            icons::ERROR,
                                            error,
                                            |_| {},
                                        );
                                        return;
                                    }
                                    if let Some(hint) = review_hint(seg) {
                                        ui.add_space(6.0);
                                        banner(
                                            ui,
                                            c::warn_container(),
                                            c::warn(),
                                            icons::WARNING,
                                            hint,
                                            |ui| {
                                                if widgets::button(
                                                    ui,
                                                    "Mark as reviewed",
                                                    Some(icons::DONE_ALL),
                                                    Kind::Tonal,
                                                )
                                                .clicked()
                                                {
                                                    reviewed = Some((
                                                        cite.to_string(),
                                                        str_of(seg, "hash").to_string(),
                                                    ));
                                                }
                                            },
                                        );
                                    }
                                    ui.add_space(6.0);
                                    code_block(ui, str_of(seg, "code"), str_of(seg, "lang"));
                                    if let (Some(job), Some((ok, text))) = (&job, out) {
                                        ui.add_space(8.0);
                                        if let Some(click) = crate::output::show(
                                            ui,
                                            None,
                                            *ok,
                                            text,
                                            card_id.with("out"),
                                        ) {
                                            run = Some((click, job.clone()));
                                        }
                                    }
                                });
                            ui.data_mut(|d| d.insert_temp(card_id, shown.response.rect));
                        }
                        _ => {
                            let (lang, code) = (str_of(seg, "lang"), str_of(seg, "code"));
                            let runnable = seg["runnable"] == true;
                            let key = if runnable {
                                block_keys.next(&note, lang, code)
                            } else {
                                String::new()
                            };
                            let job = RunJob {
                                lang: lang.into(),
                                code: code.into(),
                                key,
                                cite: None,
                            };
                            let out = self.outputs.get(&job.key);
                            widgets::card(c::container_high(), 22.0, 16).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    widgets::chip(
                                        ui,
                                        Some(icons::TERMINAL),
                                        if lang.is_empty() { "text" } else { lang },
                                        c::secondary_container(),
                                        c::on_secondary_container(),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if runnable {
                                            run_button(ui, &job, out, &mut run);
                                        }
                                        if widgets::icon_button(
                                            ui,
                                            icons::CONTENT_COPY,
                                            "Copy code",
                                            Kind::Standard,
                                        )
                                        .clicked()
                                        {
                                            code_to_copy = Some(code.to_string());
                                        }
                                    });
                                });
                                ui.add_space(6.0);
                                code_block(ui, code, lang);
                                if let Some((ok, text)) = out {
                                    ui.add_space(8.0);
                                    if let Some(click) = crate::output::show(
                                        ui,
                                        None,
                                        *ok,
                                        text,
                                        egui::Id::unique(("out", &job.key)),
                                    ) {
                                        run = Some((click, job.clone()));
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        if bundle {
            self.open_bundle();
        }
        if render_page {
            self.render_page(doc);
        }
        if let Some((repo, path, line, last)) = source {
            self.goto_source(&repo, &path, line, last);
        }
        if let Some(code) = code_to_copy {
            self.copy(code, "Code copied");
        }
        if let Some(cite) = copied {
            self.copy(
                format!(
                    "![[{}]]",
                    cite.trim_start_matches("![[").trim_end_matches("]]")
                ),
                "Citation copied",
            );
        }
        if let Some(name) = jump {
            self.open_link(&name);
        }
        if let Some(link) = relative {
            self.open_relative(doc, &link);
        }
        if let Some(cite) = history {
            self.send(Request::History, "cite.history", json!({"cite": cite}));
            self.dialog = Some(Dialog::History {
                cite,
                versions: None,
                selected: 0,
            });
        }
        if let Some((cite, hash)) = reviewed {
            self.mark_reviewed(doc, &cite, &hash);
        }
        if let Some((click, job)) = run {
            self.output_click(click, job);
        }
    }

    /// The text still fits this version of the cited code.
    fn mark_reviewed(&mut self, doc: &Doc, cite: &str, hash: &str) {
        self.send(
            Request::Reviewed(doc.clone()),
            "cite.reviewed",
            json!({"note": doc.render_name(), "cite": cite, "hash": hash}),
        );
    }
}

fn run_button(
    ui: &mut egui::Ui,
    job: &RunJob,
    out: Option<&(bool, String)>,
    run: &mut Option<(Click, RunJob)>,
) {
    let running = out.is_some_and(|o| o.1 == crate::output::RUNNING);
    let (label, icon, kind, click) = if running {
        ("Stop", icons::STOP, Kind::Tonal, Click::Stop)
    } else {
        ("Run", icons::PLAY_ARROW, Kind::Filled, Click::Run)
    };
    if widgets::button(ui, label, Some(icon), kind).clicked() {
        *run = Some((click, job.clone()));
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// A tab as a pill: icon, title, and a close button that replaces the unsaved dot on hover.
#[allow(clippy::too_many_arguments)]
fn tab_chip(
    ui: &mut egui::Ui,
    icon: char,
    title: &str,
    selected: bool,
    dirty: bool,
    being_dragged: bool,
    salt: (usize, usize),
    pinned: bool,
    page: bool,
) -> (TabEvent, Rect) {
    let font = FontId::new(
        14.0,
        if selected {
            semibold()
        } else {
            egui::FontFamily::Proportional
        },
    );
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_string(), font.clone(), c::on_surface());
    let width = (galley.size().x + 16.0 + 24.0 + 8.0 + 32.0 + 8.0).clamp(96.0, 240.0);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click_and_drag());
    let close_rect =
        Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(26.0, 26.0));
    let close = ui.interact(close_rect, r.id.with(("close", salt)), Sense::click());
    let sel = ui
        .ctx()
        .animate_bool_with_time(r.id.with("sel"), selected, 0.2);
    let hover =
        ui.ctx()
            .animate_bool_with_time(r.id.with("hov"), r.hovered() || close.hovered(), 0.12);
    let fg = mix(c::on_surface_variant(), c::on_secondary_container(), sel)
        .gamma_multiply(if being_dragged { 0.4 } else { 1.0 });
    let p = ui.painter();
    p.rect_filled(
        rect,
        radius(19.0),
        mix(egui::Color32::TRANSPARENT, c::secondary_container(), sel),
    );
    if hover > 0.0 && sel < 1.0 {
        p.rect_filled(rect, radius(19.0), fg.gamma_multiply(0.08 * hover));
    }
    p.text(
        pos2(rect.left() + 20.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        icon,
        icon_font(selected, 20.0),
        fg,
    );
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font, fg);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 16.0 - 24.0 - 8.0 - 36.0);
    let g = p.layout_job(job);
    p.galley(
        pos2(rect.left() + 38.0, rect.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    if pinned {
        p.text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::PUSH_PIN,
            icon_font(true, 16.0),
            fg.gamma_multiply(0.8),
        );
    } else if dirty && !close.hovered() {
        p.circle_filled(close_rect.center(), 4.5, c::primary());
    } else if hover > 0.01 || selected {
        if close.hovered() {
            p.circle_filled(close_rect.center(), 13.0, fg.gamma_multiply(0.14));
        }
        p.text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::CLOSE,
            icon_font(false, 18.0),
            fg.gamma_multiply(0.45 + 0.55 * hover.max(sel)),
        );
    }
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut event = TabEvent::None;
    r.context_menu(|ui| {
        widgets::menu(ui, widgets::MENU);
        let mut item = |ui: &mut egui::Ui, icon: char, label: &str, ev: TabEvent| {
            if widgets::menu_item(ui, icon, label, false).clicked() {
                event = ev;
                ui.close();
            }
        };
        item(ui, icons::CLOSE, "Close", TabEvent::Close);
        item(ui, icons::TAB_CLOSE, "Close others", TabEvent::CloseOthers);
        item(
            ui,
            icons::TAB_CLOSE,
            "Close to the right",
            TabEvent::CloseRight,
        );
        item(ui, icons::DONE_ALL, "Close saved", TabEvent::CloseSaved);
        item(ui, icons::CLOSE, "Close all", TabEvent::CloseAll);
        if !page {
            ui.separator();
            item(ui, icons::CONTENT_COPY, "Copy path", TabEvent::CopyPath);
            item(
                ui,
                icons::CONTENT_COPY,
                "Copy relative path",
                TabEvent::CopyRelPath,
            );
            ui.separator();
            item(
                ui,
                icons::FOLDER_OPEN,
                "Reveal in explorer",
                TabEvent::Reveal,
            );
        }
        ui.separator();
        item(
            ui,
            icons::PUSH_PIN,
            if pinned { "Unpin" } else { "Pin" },
            TabEvent::Pin,
        );
        ui.separator();
        item(
            ui,
            icons::SPLITSCREEN_RIGHT,
            "Split right",
            TabEvent::SplitRight,
        );
        item(
            ui,
            icons::SPLITSCREEN_BOTTOM,
            "Split down",
            TabEvent::SplitDown,
        );
        if !page {
            ui.separator();
            item(
                ui,
                icons::OPEN_IN_NEW,
                "Move into new window",
                TabEvent::NewWindow(true),
            );
            item(
                ui,
                icons::OPEN_IN_NEW,
                "Copy into new window",
                TabEvent::NewWindow(false),
            );
        }
    });
    if !matches!(event, TabEvent::None) {
        return (event, rect);
    }
    let ev = if (close.clicked() && !pinned) || (r.middle_clicked() && !pinned) {
        TabEvent::Close
    } else if r.drag_started() {
        TabEvent::DragStart
    } else if r.clicked() {
        TabEvent::Select
    } else {
        TabEvent::None
    };
    (ev, rect)
}

enum MenuAction {
    Copy(String, &'static str),
    Bundle,
}

/// Path of a file, like the breadcrumb bar of an IDE.
pub(crate) fn breadcrumb(ui: &mut egui::Ui, repo: &str, path: &str) {
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        let parts: Vec<&str> = std::iter::once(repo).chain(path.split('/')).collect();
        let chevron = crate::lucide::glyph("chevron-right").unwrap_or('>');
        for (n, part) in parts.iter().enumerate() {
            if n > 0 {
                ui.label(
                    RichText::new(chevron)
                        .font(crate::lucide::font(12.0))
                        .color(c::outline()),
                );
            }
            if n + 1 == parts.len() {
                let (g, tint) = crate::filetype::glyph(part);
                ui.label(RichText::new(g).font(crate::lucide::font(13.0)).color(tint));
                ui.label(RichText::new(*part).size(12.5).color(c::on_surface()));
            } else {
                ui.label(
                    RichText::new(*part)
                        .size(12.5)
                        .color(c::on_surface_variant()),
                );
            }
        }
    });
}

/// Case-insensitive (ASCII) matches as (start char, length in chars); at most 2000.
fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let hay = text.to_ascii_lowercase();
    let needle = query.to_ascii_lowercase();
    let len = needle.chars().count();
    let mut out = Vec::new();
    let (mut from, mut chars_before, mut last_byte) = (0, 0usize, 0usize);
    while let Some(p) = hay[from..].find(&needle) {
        let at = from + p;
        chars_before += text[last_byte..at].chars().count();
        last_byte = at;
        out.push((chars_before, len));
        if out.len() >= 2000 {
            break;
        }
        from = at + needle.len().max(1);
    }
    out
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Tab / Shift+Tab indent and auto-indent on Enter. Returns true if the text changed.
fn code_keys(ctx: &egui::Context, id: Id, text: &mut String) -> bool {
    use egui::text::{CCursor, CCursorRange};
    use egui::{Key, Modifiers};
    if !ctx.memory(|m| m.has_focus(id)) {
        return false;
    }
    let Some(mut state) = egui::TextEdit::load_state(ctx, id) else {
        return false;
    };
    let Some(range) = state.cursor.char_range() else {
        return false;
    };
    let (a, b) = (
        usize::from(range.primary.index).min(usize::from(range.secondary.index)),
        usize::from(range.primary.index).max(usize::from(range.secondary.index)),
    );
    let (tab, back, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Tab),
            i.consume_key(Modifiers::SHIFT, Key::Tab),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    if !(tab || back || enter) {
        return false;
    }
    let indent = "    ";
    let new_range = if enter {
        let (ba, bb) = (byte_at(text, a), byte_at(text, b));
        let line_start = text[..ba].rfind('\n').map_or(0, |p| p + 1);
        let lead: String = text[line_start..ba]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let before = text[..ba].trim_end_matches([' ', '\t']).chars().last();
        let after = text[bb..].chars().next();
        let opens = matches!(before, Some('{' | '(' | '[' | ':'));
        let closes = matches!(
            (before, after),
            (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
        );
        let mut ins = format!("\n{lead}{}", if opens { indent } else { "" });
        let at = a + ins.chars().count();
        if closes {
            ins.push_str(&format!("\n{lead}"));
        }
        text.replace_range(ba..bb, &ins);
        CCursorRange::one(CCursor::new(at))
    } else if a == b && tab {
        let ba = byte_at(text, a);
        text.insert_str(ba, indent);
        CCursorRange::one(CCursor::new(a + indent.len()))
    } else {
        // Indent or dedent every selected line.
        let ba = byte_at(text, a);
        let first = text[..ba].rfind('\n').map_or(0, |p| p + 1);
        let bb = byte_at(text, b);
        let last_end = text[bb..].find('\n').map_or(text.len(), |p| bb + p);
        let block = text[first..last_end].to_string();
        let mut delta_first = 0i64;
        let mut delta_total = 0i64;
        let mut out = String::new();
        for (n, line) in block.split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            if tab {
                out.push_str(indent);
                out.push_str(line);
                delta_total += indent.len() as i64;
                if n == 0 {
                    delta_first = indent.len() as i64;
                }
            } else {
                let strip = line.chars().take(4).take_while(|c| *c == ' ').count();
                out.push_str(&line[strip..]);
                delta_total -= strip as i64;
                if n == 0 {
                    delta_first = -(strip as i64);
                }
            }
        }
        text.replace_range(first..last_end, &out);
        let shift = |i: usize, d: i64| (i as i64 + d).max(0) as usize;
        CCursorRange::two(
            CCursor::new(shift(a, delta_first)),
            CCursor::new(shift(b, delta_total)),
        )
    };
    state.cursor.set_char_range(Some(new_range));
    state.store(ctx, id);
    true
}

/// GitHub and Obsidian callout types, in both lower and upper case.
fn alerts() -> AlertBundle {
    let kinds = [
        "note",
        "info",
        "tip",
        "hint",
        "success",
        "important",
        "question",
        "warning",
        "caution",
        "danger",
        "error",
        "bug",
        "quote",
        "example",
    ];
    let mut list = Vec::new();
    for k in kinds {
        let (accent, _) = live::callout(k);
        let pretty = live::capitalized(k);
        for id in [k.to_string(), k.to_uppercase()] {
            list.push(Alert {
                accent_color: accent,
                icon: '•',
                identifier: id,
                identifier_rendered: pretty.clone(),
            });
        }
    }
    AlertBundle::from_alerts(list)
}

fn cite_code_size() -> f32 {
    (crate::settings::code_size() - 1.0).max(9.0)
}

fn cite_line() -> f32 {
    cite_code_size() * 1.55
}

/// Entries that copy the selection, as a citation or as text.
fn citation_menu(
    ui: &mut egui::Ui,
    text: &str,
    sel: Option<(usize, usize)>,
    symbols: &[Value],
    repo: &str,
    path: &str,
) -> Option<MenuAction> {
    let mut action = None;
    let (a, b) = sel.filter(|(a, b)| a != b).unwrap_or((0, 0));
    if b > a {
        let first = live::line_of(text, a) + 1;
        let last = live::line_of(text, b.saturating_sub(1).max(a)) + 1;
        let range = if first == last {
            format!("#L{first}")
        } else {
            format!("#L{first}-L{last}")
        };
        let label = if first == last {
            format!("Copy citation (line {first})")
        } else {
            format!("Copy citation (lines {first}–{last})")
        };
        if widgets::menu_item(ui, icons::FORMAT_QUOTE, &label, false).clicked() {
            action = Some(MenuAction::Copy(
                format!("![[{repo}:{path}{range}]]"),
                "Citation copied",
            ));
            ui.close();
        }
        let inner = symbols
            .iter()
            .filter(|s| {
                s["start"].as_u64().is_some_and(|x| x as usize <= first)
                    && s["end"].as_u64().is_some_and(|x| x as usize >= last)
            })
            .min_by_key(|s| s["end"].as_u64().unwrap_or(0) - s["start"].as_u64().unwrap_or(0));
        if let Some(sym) = inner {
            let name = sym["name"].as_str().unwrap_or_default();
            if widgets::menu_item(
                ui,
                icons::DATA_OBJECT,
                &format!("Copy citation ({name})"),
                false,
            )
            .clicked()
            {
                action = Some(MenuAction::Copy(
                    format!("![[{repo}:{path}::{name}]]"),
                    "Citation copied",
                ));
                ui.close();
            }
        }
        let selected: String = text.chars().skip(a).take(b - a).collect();
        if widgets::menu_item(ui, icons::CONTENT_COPY, "Copy", false).clicked() {
            action = Some(MenuAction::Copy(selected, "Copied"));
            ui.close();
        }
    } else if widgets::menu_item(ui, icons::FORMAT_QUOTE, "Copy citation (whole file)", false)
        .clicked()
    {
        action = Some(MenuAction::Copy(
            format!("![[{repo}:{path}]]"),
            "Citation copied",
        ));
        ui.close();
    }
    action
}

/// Space above and below a picture in the live editor.
const PICTURE_GAP: f32 = 8.0;

/// Vertical space reserved for a citation card inside the live editor.
fn cite_height(seg: &Value) -> f32 {
    if seg["error"].as_str().is_some() {
        return 84.0;
    }
    let lines = str_of(seg, "code").lines().count().clamp(1, 40) as f32;
    64.0 + lines * cite_line() + 20.0 + review_hint(seg).map_or(0.0, |_| HINT)
}

/// Height of the line in a live card that asks for a review.
const HINT: f32 = 40.0;

/// Why the text around a citation needs a look, if it does.
fn review_hint(seg: &Value) -> Option<&'static str> {
    if seg["stale"] == true {
        Some("This code changed since you last checked.")
    } else if seg["unreviewed"] == true {
        Some("Not reviewed yet: written outside of ProBook.")
    } else {
        None
    }
}

/// What happened on the painted blocks of a live note.
#[derive(Default)]
struct Painted {
    hovered: Option<usize>,
    copy_clicked: Option<usize>,
    code_copied: Option<String>,
    reviewed: Option<usize>,
    run: Option<(Click, RunJob)>,
    /// Character of the note under the pointer, if that is a table.
    in_table: Option<usize>,
}

/// Draws code blocks, callouts and citation cards behind/over the editor text.
#[allow(clippy::too_many_arguments)]
fn paint_blocks(
    ui: &mut egui::Ui,
    backdrop: egui::layers::ShapeIdx,
    out: &egui::text_edit::TextEditOutput,
    blocks: &[live::Block],
    cites: &[&Value],
    cursor_line: Option<usize>,
    source: &str,
    run_blocks: &HashMap<usize, Slot>,
    run_cites: &[Option<Slot>],
) -> Painted {
    let mut run = None;
    // Shown last: they are widgets of their own on top of the text.
    let mut outputs: Vec<(Rect, &Slot, Id)> = Vec::new();
    let mut hovered = None;
    let mut in_table = None;
    let mut copy_clicked = None;
    let mut code_copied: Option<String> = None;
    let mut reviewed = None;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let origin = out.galley_pos;
    let mut lines: Vec<(f32, f32)> = Vec::new();
    let mut top = None;
    let mut bottom = 0.0;
    for row in &out.galley.rows {
        let r = row.rect();
        top.get_or_insert(r.top());
        bottom = r.bottom();
        if row.ends_with_newline {
            lines.push((top.take().unwrap_or(r.top()) + origin.y, bottom + origin.y));
        }
    }
    if let Some(t) = top {
        lines.push((t + origin.y, bottom + origin.y));
    }
    let (left, right) = (origin.x - 12.0, out.response.rect.right() - 10.0);
    let painter = ui.painter().clone();
    let mut shapes: Vec<egui::Shape> = Vec::new();
    for block in blocks {
        match block {
            live::Block::Code { open, close, lang } => {
                let (Some(a), Some(b)) = (lines.get(*open), lines.get(*close)) else {
                    continue;
                };
                let editing = cursor_line.is_some_and(|l| l >= *open && l <= *close);
                let rect = egui::Rect::from_min_max(
                    pos2(origin.x - 20.0, a.0 + 2.0),
                    pos2(right, b.1 + 10.0),
                );
                shapes.push(egui::Shape::rect_filled(
                    rect,
                    radius(18.0),
                    c::container_high(),
                ));
                let head_mid = a.0 + 2.0 + (a.1 - a.0 - 2.0).min(live::CODE_HEADER) / 2.0;
                if !editing {
                    let name = if lang.is_empty() {
                        "text"
                    } else {
                        lang.as_str()
                    };
                    let g = painter.layout_no_wrap(
                        name.to_string(),
                        FontId::new(14.5, semibold()),
                        c::on_surface(),
                    );
                    shapes.push(egui::Shape::galley(
                        pos2(rect.left() + 44.0, head_mid - g.size().y / 2.0),
                        g,
                        c::on_surface(),
                    ));
                    painter.text(
                        pos2(rect.left() + 22.0, head_mid),
                        egui::Align2::CENTER_CENTER,
                        icons::CODE,
                        icon_font(true, 20.0),
                        c::primary(),
                    );
                }
                let slot = run_blocks.get(open);
                let end = b.1 - slot.map_or(0.0, Slot::height);
                let inner = egui::Rect::from_min_max(
                    pos2(origin.x - 8.0, a.1 - 2.0),
                    pos2(right - 12.0, end + 2.0),
                );
                if let Some(slot) = slot {
                    let id = ui.scope_id().with(("code-run", *open));
                    if let Some(click) = crate::output::button(
                        ui,
                        pos2(rect.right() - 56.0, head_mid),
                        slot.running,
                        id,
                    ) {
                        run = Some((click, slot.job.clone()));
                    }
                    if editing && slot.output.is_some() {
                        let fence = source.split('\n').nth(*close).unwrap_or_default();
                        painter.text(
                            pos2(origin.x, end),
                            egui::Align2::LEFT_BOTTOM,
                            fence,
                            FontId::new(crate::settings::code_size(), egui::FontFamily::Monospace),
                            c::outline(),
                        );
                    }
                    if slot.output.is_some() {
                        outputs.push((
                            egui::Rect::from_min_max(
                                pos2(inner.left(), end + 10.0),
                                pos2(inner.right(), b.1 + 2.0),
                            ),
                            slot,
                            id,
                        ));
                    }
                }
                shapes.push(egui::Shape::rect_filled(
                    inner,
                    radius(12.0),
                    c::container_low(),
                ));
                // One-click copy of the code.
                let copy = egui::Rect::from_center_size(
                    pos2(rect.right() - 24.0, head_mid),
                    vec2(30.0, 30.0),
                );
                let resp = ui.interact(
                    copy,
                    ui.scope_id().with(("code-copy", *open)),
                    crate::output::ON_TEXT,
                );
                if resp.hovered() {
                    shapes.push(egui::Shape::rect_filled(
                        copy,
                        radius(15.0),
                        c::on_surface().gamma_multiply(0.1),
                    ));
                }
                painter.text(
                    copy.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::CONTENT_COPY,
                    icon_font(false, 17.0),
                    c::on_surface_variant(),
                );
                if resp
                    .on_hover_text("Copy code")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let body: Vec<&str> = source
                        .split('\n')
                        .skip(open + 1)
                        .take(close.saturating_sub(open + 1))
                        .collect();
                    code_copied = Some(body.join("\n"));
                }
            }
            live::Block::Callout {
                start,
                end,
                kind,
                title,
            } => {
                let (Some(a), Some(b)) = (lines.get(*start), lines.get(*end)) else {
                    continue;
                };
                let (fg, bg) = live::callout(kind);
                let rect = egui::Rect::from_min_max(pos2(left, a.0 - 5.0), pos2(right, b.1 + 5.0));
                shapes.push(egui::Shape::rect_filled(rect, radius(10.0), bg));
                shapes.push(egui::Shape::rect_filled(
                    egui::Rect::from_min_max(
                        rect.left_top(),
                        pos2(rect.left() + 4.0, rect.bottom()),
                    ),
                    radius(2.0),
                    fg,
                ));
                if !title && cursor_line != Some(*start) {
                    let name = live::capitalized(kind);
                    // Covers the (transparent) "[!kind]" tag with the callout's name.
                    let g = painter.layout_no_wrap(
                        name,
                        FontId::new(crate::settings::text_size(), semibold()),
                        fg,
                    );
                    let at = pos2(origin.x, (a.0 + a.1) / 2.0 - g.size().y / 2.0);
                    shapes.push(egui::Shape::galley(at, g, fg));
                }
            }
            live::Block::Image { line, uri } => {
                if let (Some(row), Some((image, size))) = (
                    lines.get(*line),
                    crate::media::in_note(ui, uri, out.galley.job.wrap.max_width),
                ) {
                    image.paint_at(
                        ui,
                        Rect::from_min_size(pos2(origin.x, row.0 + PICTURE_GAP), size),
                    );
                }
            }
            live::Block::Table(t) => {
                let tops: Vec<f32> = (t.start..=t.end)
                    .filter(|n| *n != t.start + 1)
                    .filter_map(|n| lines.get(n).map(|l| l.0))
                    .collect();
                let grid = crate::table::grid(ui, t, out.galley.job.wrap.max_width);
                if tops.len() != grid.heights.len() {
                    continue;
                }
                if let Some((row, at)) =
                    crate::table::paint(ui, &mut shapes, t, &grid, origin.x, &tops, pointer)
                {
                    let line = t.start + if row == 0 { 0 } else { row + 1 };
                    in_table = Some(
                        source
                            .split('\n')
                            .take(line)
                            .map(|l| l.chars().count() + 1)
                            .sum::<usize>()
                            + at,
                    );
                }
            }
            live::Block::Cite { line, index } => {
                let (Some(a), Some(seg)) = (lines.get(*line), cites.get(*index)) else {
                    continue;
                };
                if cursor_line == Some(*line) || a.1 - a.0 < 30.0 {
                    continue;
                }
                let rect = egui::Rect::from_min_max(pos2(left, a.0 + 4.0), pos2(right, a.1 - 4.0));
                if pointer.is_some_and(|p| rect.contains(p)) {
                    hovered = Some(*index);
                }
                shapes.push(egui::Shape::rect_filled(
                    rect,
                    radius(18.0),
                    c::container_high(),
                ));
                let title = format!("{} · {}", str_of(seg, "title"), "");
                let title = title.trim_end_matches([' ', '·']).to_string();
                let g =
                    painter.layout_no_wrap(title, FontId::new(14.5, semibold()), c::on_surface());
                shapes.push(egui::Shape::galley(
                    pos2(rect.left() + 44.0, rect.top() + 15.0),
                    g,
                    c::on_surface(),
                ));
                painter.text(
                    pos2(rect.left() + 22.0, rect.top() + 25.0),
                    egui::Align2::CENTER_CENTER,
                    icons::FORMAT_QUOTE,
                    icon_font(true, 20.0),
                    c::primary(),
                );
                if let Some(error) = seg["error"].as_str() {
                    let g = painter.layout(
                        error.to_string(),
                        FontId::new(13.5, egui::FontFamily::Proportional),
                        c::error(),
                        rect.width() - 40.0,
                    );
                    shapes.push(egui::Shape::galley(
                        pos2(rect.left() + 20.0, rect.top() + 48.0),
                        g,
                        c::error(),
                    ));
                    continue;
                }
                // One-click copy in the corner.
                let copy = egui::Rect::from_center_size(
                    pos2(rect.right() - 24.0, rect.top() + 25.0),
                    vec2(30.0, 30.0),
                );
                let resp = ui.interact(
                    copy,
                    ui.scope_id().with(("cite-copy", *index)),
                    crate::output::ON_TEXT,
                );
                if resp.hovered() {
                    shapes.push(egui::Shape::rect_filled(
                        copy,
                        radius(15.0),
                        c::on_surface().gamma_multiply(0.1),
                    ));
                }
                painter.text(
                    copy.center(),
                    egui::Align2::CENTER_CENTER,
                    icons::CONTENT_COPY,
                    icon_font(false, 17.0),
                    c::on_surface_variant(),
                );
                if resp
                    .on_hover_text("Copy code")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    copy_clicked = Some(*index);
                }
                let slot = run_cites.get(*index).and_then(|s| s.as_ref());
                let id = ui.scope_id().with(("cite-run", *index));
                if let Some(slot) = slot
                    && let Some(click) = crate::output::button(
                        ui,
                        pos2(rect.right() - 56.0, rect.top() + 25.0),
                        slot.running,
                        id,
                    )
                {
                    run = Some((click, slot.job.clone()));
                }
                let chip_right = rect.right() - if slot.is_some() { 80.0 } else { 48.0 };
                if let Some(start) = seg["start"].as_u64() {
                    let g = painter.layout_no_wrap(
                        widgets::lines_label(start, seg["end"].as_u64()),
                        FontId::new(12.0, egui::FontFamily::Proportional),
                        c::on_secondary_container(),
                    );
                    let chip = egui::Rect::from_center_size(
                        pos2(chip_right - g.size().x / 2.0, rect.top() + 25.0),
                        g.size() + vec2(18.0, 8.0),
                    );
                    shapes.push(egui::Shape::rect_filled(
                        chip,
                        radius(10.0),
                        c::secondary_container(),
                    ));
                    shapes.push(egui::Shape::galley(
                        chip.center() - g.size() / 2.0,
                        g,
                        c::on_secondary_container(),
                    ));
                }
                let hint = review_hint(seg);
                if let Some(text) = hint {
                    let strip = egui::Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.top() + 48.0),
                        vec2(rect.width() - 24.0, HINT - 6.0),
                    );
                    shapes.push(egui::Shape::rect_filled(
                        strip,
                        radius(12.0),
                        c::warn_container(),
                    ));
                    if review_strip(ui, &painter, strip, text, *index) {
                        reviewed = Some(*index);
                    }
                }
                let inner = egui::Rect::from_min_max(
                    pos2(
                        rect.left() + 12.0,
                        rect.top() + 50.0 + hint.map_or(0.0, |_| HINT),
                    ),
                    pos2(
                        rect.right() - 12.0,
                        rect.bottom() - 10.0 - slot.map_or(0.0, Slot::height),
                    ),
                );
                if let Some(slot) = slot.filter(|s| s.output.is_some()) {
                    outputs.push((
                        egui::Rect::from_min_max(
                            pos2(inner.left(), inner.bottom() + 8.0),
                            pos2(inner.right(), rect.bottom() - 10.0),
                        ),
                        slot,
                        id,
                    ));
                }
                shapes.push(egui::Shape::rect_filled(
                    inner,
                    radius(12.0),
                    c::container_low(),
                ));
                let code: String = str_of(seg, "code")
                    .lines()
                    .take(40)
                    .collect::<Vec<_>>()
                    .join("\n");
                let job =
                    syntax::code_job(&code, str_of(seg, "lang"), cite_code_size(), f32::INFINITY);
                let g = painter.fonts_mut(|f| f.layout_job(job));
                let clipped =
                    painter.with_clip_rect(painter.clip_rect().intersect(inner.shrink(2.0)));
                clipped.galley(inner.min + vec2(12.0, 8.0), g, c::on_surface());
            }
        }
    }
    painter.set(backdrop, egui::Shape::Vec(shapes));
    for (rect, slot, id) in outputs {
        if let Some((ok, text)) = &slot.output
            && let Some(click) = crate::output::show(ui, Some(rect), *ok, text, id)
        {
            run = Some((click, slot.job.clone()));
        }
    }
    Painted {
        hovered,
        copy_clicked,
        code_copied,
        reviewed,
        run,
        in_table,
    }
}

/// Warning with a "Mark as reviewed" button inside a live card. Returns true on a click.
fn review_strip(
    ui: &egui::Ui,
    painter: &egui::Painter,
    strip: Rect,
    text: &str,
    index: usize,
) -> bool {
    let middle = strip.center().y;
    painter.text(
        pos2(strip.left() + 18.0, middle),
        egui::Align2::CENTER_CENTER,
        icons::WARNING,
        icon_font(true, 17.0),
        c::warn(),
    );
    let label = painter.layout_no_wrap(
        "Mark as reviewed".into(),
        FontId::new(13.0, semibold()),
        c::warn(),
    );
    let button = Rect::from_center_size(
        pos2(strip.right() - 14.0 - label.size().x / 2.0, middle),
        label.size() + vec2(20.0, 8.0),
    );
    let id = ui.scope_id().with(("cite-review", index));
    let r = ui.interact(button, id, crate::output::ON_TEXT);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mark as reviewed"));
    if r.hovered() {
        painter.rect_filled(button, radius(12.0), c::warn().gamma_multiply(0.15));
    }
    painter.galley(button.center() - label.size() / 2.0, label, c::warn());
    let room = Rect::from_min_max(
        pos2(strip.left() + 34.0, strip.top()),
        pos2(button.left() - 6.0, strip.bottom()),
    );
    painter
        .with_clip_rect(room.intersect(painter.clip_rect()))
        .text(
            room.left_center(),
            egui::Align2::LEFT_CENTER,
            text,
            FontId::new(13.0, egui::FontFamily::Proportional),
            c::warn(),
        );
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// `repo`, `path` and the first line of a citation segment from the backend.
fn cite_target(seg: &Value) -> Option<(String, String, usize, usize)> {
    let raw = str_of(seg, "cite")
        .trim()
        .trim_start_matches("![[")
        .trim_end_matches("]]");
    let (repo, rest) = raw.split_once(':')?;
    let end = ["::", "#L", "@"]
        .iter()
        .filter_map(|m| rest.find(m))
        .min()
        .unwrap_or(rest.len());
    let line = seg["start"]
        .as_u64()
        .map(|l| l as usize)
        .or_else(|| {
            rest.split_once("#L")
                .and_then(|(_, l)| l.split(['-', '@']).next()?.parse().ok())
        })
        .unwrap_or(1);
    let last = seg["end"].as_u64().map_or(line, |l| l as usize);
    Some((repo.to_string(), rest[..end].to_string(), line, last))
}
