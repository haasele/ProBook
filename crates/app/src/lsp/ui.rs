//! What the language servers know, drawn on and around the code editor.
use super::commands::{COMMANDS, Cmd, find, take};
use super::servers::{self, Server};
use super::{Ask, Diag, Entry, Location, Node, Panel, Run, text};
use crate::app::{Doc, Gui};
use crate::completion::editor_id;
use crate::icons;
use crate::theme::{c, icon_font, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Galley, Key as K, Margin,
    Modifiers, Pos2, Rect, RichText, Sense, pos2, vec2,
};
use egui_commonmark::CommonMarkViewer;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const ACTIONS: &str = "Code actions";
pub const OUTLINE: &str = "Go to symbol in file";
pub const SYMBOLS: &str = "Go to symbol in project";
pub const PALETTE: &str = "Command palette";
const HOVER_DELAY: Duration = Duration::from_millis(350);
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(250);
const PANEL_H: f32 = 230.0;

/// Where the text of an editor is on screen.
#[derive(Clone)]
pub struct Geom {
    pub galley: Arc<Galley>,
    pub pos: Pos2,
    pub clip: Rect,
}

impl Geom {
    pub fn char_rect(&self, idx: usize) -> Rect {
        self.galley
            .pos_from_cursor(egui::text::CCursor::new(idx))
            .translate(self.pos.to_vec2())
    }

    /// A row of the text. Code never wraps, so rows are lines.
    pub fn line(&self, line: usize) -> Option<Rect> {
        self.galley
            .rows
            .get(line)
            .map(|r| r.rect().translate(self.pos.to_vec2()))
    }

    /// Part of a line between two UTF-16 columns.
    fn span(&self, line: usize, from: usize, to: usize) -> Option<Rect> {
        let row = self.galley.rows.get(line)?;
        let x = |col: usize| {
            let mut units = 0;
            row.row
                .glyphs
                .iter()
                .find(|g| {
                    let hit = units >= col;
                    units += g.chr.len_utf16();
                    hit
                })
                .map_or(row.row.size.x, |g| g.pos.x)
        };
        let r = row.rect().translate(self.pos.to_vec2());
        Some(Rect::from_min_max(
            pos2(r.left() + x(from), r.top()),
            pos2(r.left() + x(to).max(x(from)), r.bottom()),
        ))
    }
}

/// What happened in the editor this frame.
pub struct EditorOut {
    pub geom: Geom,
    pub focused: bool,
    pub changed: bool,
    pub caret: Option<usize>,
    /// Char under the pointer, if it is over text.
    pub hover: Option<usize>,
    /// Ctrl+click on this char.
    pub jump: Option<usize>,
    /// Chosen in the context menu, with its place and selection.
    pub command: Option<(Cmd, usize, Option<super::Span>)>,
}

pub struct View {
    pub diags: Vec<Arc<Vec<Diag>>>,
    pub highlights: Vec<(usize, usize)>,
    /// Menu entries that a running server can answer.
    pub enabled: Vec<Cmd>,
    pub why_not: String,
    pub read_only: bool,
}

pub fn severity_color(severity: u8) -> Color32 {
    match severity {
        1 => c::error(),
        2 => c::warn(),
        3 => c::primary(),
        _ => c::outline(),
    }
}

pub fn symbol_kind(kind: u64) -> &'static str {
    [
        "",
        "file",
        "module",
        "namespace",
        "package",
        "class",
        "method",
        "property",
        "field",
        "constructor",
        "enum",
        "interface",
        "function",
        "variable",
        "constant",
        "string",
        "number",
        "boolean",
        "array",
        "object",
        "key",
        "null",
        "enum member",
        "struct",
        "event",
        "operator",
        "type parameter",
    ]
    .get(kind as usize)
    .copied()
    .unwrap_or("")
}

pub fn symbol_icon(kind: u64) -> char {
    match kind {
        5 | 10 | 11 | 23 => icons::DEPLOYED_CODE,
        6 | 9 | 12 => icons::CODE_BLOCKS,
        2..=4 => icons::INVENTORY_2,
        _ => icons::DATA_OBJECT,
    }
}

fn completion_kind(kind: u64) -> (char, &'static str) {
    match kind {
        2..=4 => (icons::CODE_BLOCKS, "function"),
        5 | 10 => (icons::DATA_OBJECT, "property"),
        6 => (icons::DATA_OBJECT, "variable"),
        7 | 8 | 13 | 22 => (icons::DEPLOYED_CODE, "type"),
        9 => (icons::INVENTORY_2, "module"),
        14 => (icons::BOLT, "keyword"),
        15 => (icons::EXTENSION, "snippet"),
        17 | 19 => (icons::FOLDER, "file"),
        21 | 20 => (icons::DATA_OBJECT, "constant"),
        _ => (icons::TEXT_FIELDS, ""),
    }
}

fn card() -> Frame {
    Frame::new()
        .fill(c::overlay())
        .corner_radius(radius(12.0))
        .stroke(egui::Stroke::new(1.0, c::outline_variant()))
        .shadow(egui::Shadow {
            offset: [0, 5],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(110),
        })
}

/// Markdown from a server. Code blocks look like the editor, everything else like small text.
fn documentation(ui: &mut egui::Ui, cache: &mut egui_commonmark::CommonMarkCache, text: &str) {
    for (code, part) in fences(text) {
        match code {
            Some(lang) => {
                let mut job = crate::syntax::code_job(&part, &lang, 12.5, f32::INFINITY);
                job.wrap.max_width = ui.available_width();
                ui.add(egui::Label::new(job).selectable(true));
            }
            None => {
                ui.scope(|ui| {
                    for (style, font) in &mut ui.style_mut().text_styles {
                        if *style == egui::TextStyle::Body {
                            font.size = 13.0;
                        }
                    }
                    crate::theme::reading(ui);
                    CommonMarkViewer::new().show(
                        ui,
                        cache,
                        part.trim_start().trim_start_matches("---"),
                    );
                });
            }
        }
    }
}

/// Splits Markdown into fenced code (with its language) and the text around it.
fn fences(text: &str) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    let mut open: Option<String> = None;
    let mut part = String::new();
    for line in text.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("```") {
            out.push((open.clone(), std::mem::take(&mut part)));
            open = if open.is_some() {
                None
            } else {
                Some(rest.trim().to_string())
            };
        } else {
            part.push_str(line);
            part.push('\n');
        }
    }
    out.push((open, part));
    out.retain(|(_, p)| !p.trim().is_empty() && p.trim() != "---");
    out.iter_mut()
        .filter(|(c, _)| c.is_some())
        .for_each(|(_, p)| *p = p.trim_end().to_string());
    out
}

fn elide(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

/// Wavy lines, dots in the margin and marked occurrences.
pub fn paint(ui: &egui::Ui, geom: &Geom, view: &View, left: f32) {
    let painter = ui.painter();
    for (s, e) in &view.highlights {
        let (a, b) = (geom.char_rect(*s), geom.char_rect(*e));
        if a.bottom() >= geom.clip.top()
            && a.top() <= geom.clip.bottom()
            && (a.center().y - b.center().y).abs() < 2.0
        {
            painter.rect_filled(
                Rect::from_min_max(a.left_top(), b.right_bottom()),
                3.0,
                c::primary().gamma_multiply(0.2),
            );
        }
    }
    for d in view.diags.iter().flat_map(|d| d.iter()) {
        let color = severity_color(d.severity);
        for line in d.start.0..=d.end.0.min(d.start.0 + 200) {
            let Some(row) = geom.line(line) else { break };
            if row.bottom() < geom.clip.top() {
                continue;
            }
            if row.top() > geom.clip.bottom() {
                break;
            }
            if line == d.start.0 && d.severity <= 2 {
                painter.circle_filled(pos2(left + 9.0, row.center().y), 3.5, color);
            }
            let from = if line == d.start.0 { d.start.1 } else { 0 };
            let to = if line == d.end.0 { d.end.1 } else { usize::MAX };
            let Some(r) = geom.span(line, from, to) else {
                continue;
            };
            let (x0, x1) = (r.left(), r.right().max(r.left() + 7.0));
            let y = r.bottom() - 2.5;
            if d.severity >= 4 {
                painter.extend(egui::Shape::dotted_line(
                    &[pos2(x0, y), pos2(x1.min(x0 + 24.0), y)],
                    color,
                    4.0,
                    1.0,
                ));
                continue;
            }
            let n = ((x1 - x0) / 2.5).ceil().min(400.0) as usize;
            let wave = (0..=n)
                .map(|i| {
                    pos2(
                        (x0 + i as f32 * 2.5).min(x1),
                        y + if i % 2 == 0 { 1.2 } else { -1.2 },
                    )
                })
                .collect();
            painter.add(egui::Shape::line(wave, egui::Stroke::new(1.2, color)));
        }
    }
}

/// Menu of the code editor, in VS Code's order.
pub fn menu(ui: &mut egui::Ui, view: &View) -> Option<Cmd> {
    let mut chosen = None;
    widgets::menu(ui, widgets::MENU_WIDE);
    let mut item = |ui: &mut egui::Ui, cmd: Cmd| {
        let Some(s) = find(cmd) else { return };
        let on = view.enabled.contains(&cmd);
        if widgets::menu_row(
            ui,
            s.cmd.icon(),
            s.label,
            &s.keys(),
            on.then_some(()).ok_or(view.why_not.as_str()),
        )
        .clicked()
        {
            chosen = Some(cmd);
            ui.close();
        }
    };
    for cmd in [
        Cmd::Definition,
        Cmd::Declaration,
        Cmd::TypeDefinition,
        Cmd::Implementations,
        Cmd::References,
    ] {
        item(ui, cmd);
    }
    widgets::submenu_item(ui, icons::VISIBILITY, "Peek", |ui| {
        for cmd in [
            Cmd::PeekDefinition,
            Cmd::PeekDeclaration,
            Cmd::PeekTypeDefinition,
            Cmd::PeekImplementations,
            Cmd::PeekReferences,
        ] {
            item(ui, cmd);
        }
    });
    ui.separator();
    for cmd in [
        Cmd::FindReferences,
        Cmd::FindImplementations,
        Cmd::CallHierarchy,
        Cmd::TypeHierarchy,
    ] {
        item(ui, cmd);
    }
    ui.separator();
    if !view.read_only {
        for cmd in [
            Cmd::Rename,
            Cmd::ChangeAll,
            Cmd::Format,
            Cmd::FormatSelection,
            Cmd::Refactor,
            Cmd::SourceAction,
            Cmd::QuickFix,
        ] {
            item(ui, cmd);
        }
        ui.separator();
        for cmd in [
            Cmd::RunFile,
            Cmd::RunTests,
            Cmd::OpenChanges,
            Cmd::FileHistory,
        ] {
            item(ui, cmd);
        }
        ui.separator();
    }
    item(ui, Cmd::Palette);
    chosen
}

impl Gui {
    pub fn code_view(&self, doc: &Doc) -> View {
        let path = self.doc_file(doc);
        let mut diags: Vec<Arc<Vec<Diag>>> = path
            .and_then(|p| self.lsp.diags.get(&p))
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        diags.sort_by_key(|d| d.first().map(|d| d.source.clone()));
        let highlights = match (&self.lsp.highlights, self.tab(doc)) {
            (Some((d, t, places)), Some(tab)) if d == doc && *t == tab.text => places.clone(),
            _ => vec![],
        };
        let read_only = matches!(doc, Doc::External(_));
        // Ask each client once instead of once per menu entry.
        let clients = self.doc_clients(doc);
        let enabled = COMMANDS
            .iter()
            .filter(|s| {
                s.feature.is_empty()
                    || clients
                        .iter()
                        .any(|c| c.ready && super::offers(&c.caps, s.feature))
            })
            .map(|s| s.cmd)
            .collect();
        View {
            diags,
            highlights,
            enabled,
            why_not: self.why_not(doc),
            read_only,
        }
    }

    /// Reacts to the editor's frame: hover, jumps, typing, marked occurrences.
    pub fn code_events(&mut self, ctx: &egui::Context, doc: &Doc, out: EditorOut, typed: &str) {
        self.lsp.geom.insert(doc.key(), out.geom.clone());
        if out.focused {
            self.lsp.focused = Some(doc.clone());
        } else if self.lsp.focused.as_ref() == Some(doc) {
            self.lsp.focused = None;
        }
        if let Some((cmd, at, sel)) = out.command {
            self.run_code_command(cmd, doc, at, sel);
        }
        if let Some(at) = out.jump {
            self.run_code_command(Cmd::Definition, doc, at, None);
        }
        if out.changed {
            self.lsp.hover = None;
            if let Some(caret) = out.caret {
                self.code_typed(doc, caret, typed);
            }
        }
        if let (true, Some(caret)) = (out.focused, out.caret) {
            // Suggestions and parameter hints belong to the place where they were asked for.
            if let Some(comp) = &self.lsp.completion
                && comp.doc == *doc
                && !out.changed
                && self.tab(doc).is_some_and(|t| {
                    let n = t
                        .text
                        .chars()
                        .skip(comp.start)
                        .take(caret.saturating_sub(comp.start))
                        .filter(|c| !(c.is_alphanumeric() || *c == '_' || *c == '$'))
                        .count();
                    caret < comp.start || n > 0
                })
            {
                self.lsp.completion = None;
            }
            if self.lsp.signature.as_ref().is_some_and(|s| s.doc == *doc)
                && self.tab(doc).is_some_and(|t| {
                    self.lsp
                        .signature
                        .as_ref()
                        .is_some_and(|s| s.line != text::to_lsp(&t.text, caret).0)
                })
            {
                self.lsp.signature = None;
            }
            match &self.lsp.caret {
                Some((d, i, at)) if d == doc && *i == caret => {
                    let stale = self.lsp.highlights.as_ref().is_none_or(|(hd, t, places)| {
                        hd != doc
                            || self.tab(doc).is_none_or(|x| x.text != *t)
                            || !places.iter().any(|(s, e)| (*s..=*e).contains(&caret))
                    });
                    if at.elapsed() > HIGHLIGHT_DELAY && stale {
                        // Asked once per caret position.
                        self.lsp.caret = Some((
                            doc.clone(),
                            caret,
                            Instant::now() + Duration::from_secs(3600),
                        ));
                        self.lsp.highlights = None;
                        if self
                            .tab(doc)
                            .is_some_and(|t| crate::codekeys::word_at(&t.text, caret).is_some())
                        {
                            self.ask_at(
                                doc,
                                caret,
                                "documentHighlight",
                                "textDocument/documentHighlight",
                                Value::Null,
                                |_| Ask::Highlights {
                                    doc: doc.clone(),
                                    idx: caret,
                                    change_all: false,
                                },
                            );
                        }
                    } else if stale {
                        ctx.request_repaint_after(HIGHLIGHT_DELAY);
                    }
                }
                _ => {
                    self.lsp.caret = Some((doc.clone(), caret, Instant::now()));
                    if self.lsp.hover.as_ref().is_some_and(|h| h.pinned) {
                        self.lsp.hover = None;
                    }
                }
            }
        }
        let still = self.lsp.hover.as_ref().is_some_and(|h| h.pinned)
            && ctx.input(|i| i.pointer.delta() == egui::Vec2::ZERO);
        if let Some(at) = out.hover.filter(|_| !still) {
            let word = self
                .tab(doc)
                .and_then(|t| crate::codekeys::word_at(&t.text, at))
                .map_or(at, |(s, _, _)| s);
            match &self.lsp.hover_at {
                Some((d, i, since)) if d == doc && *i == word => {
                    if !self.lsp.hover_sent && since.elapsed() > HOVER_DELAY {
                        self.show_hover(doc, word, false);
                    } else if !self.lsp.hover_sent {
                        ctx.request_repaint_after(HOVER_DELAY);
                    }
                }
                _ => {
                    self.lsp.hover_at = Some((doc.clone(), word, Instant::now()));
                    self.lsp.hover_sent = false;
                    self.lsp.hover = None;
                }
            }
        }
    }

    pub fn show_hover(&mut self, doc: &Doc, at: usize, pinned: bool) {
        let word = self
            .tab(doc)
            .and_then(|t| crate::codekeys::word_at(&t.text, at))
            .map_or(at, |(s, _, _)| s);
        self.lsp.hover_at = Some((doc.clone(), word, Instant::now()));
        self.lsp.hover_sent = true;
        self.lsp.hover = Some(super::Hover {
            doc: doc.clone(),
            idx: word,
            text: String::new(),
            pinned,
        });
        self.ask_at(
            doc,
            word,
            "hover",
            "textDocument/hover",
            Value::Null,
            |_| Ask::Hover {
                doc: doc.clone(),
                idx: word,
            },
        );
    }

    /// Keys for whatever floats over the editor. Call before the editor is drawn.
    pub fn code_popup_keys(&mut self, ctx: &egui::Context, doc: &Doc) {
        if self.lsp.picker.is_some() || self.lsp.rename.is_some() {
            return;
        }
        let id = editor_id(doc);
        // egui takes the focus away on Escape before anything is drawn. If something floats over the
        // editor, Escape closes that and the editor keeps the focus.
        let on = |d: Option<&Doc>| d == Some(doc);
        let floating = on(self.lsp.completion.as_ref().map(|c| &c.doc))
            || on(self.lsp.peek.as_ref().map(|p| &p.doc))
            || on(self.lsp.signature.as_ref().map(|s| &s.doc))
            || on(self.lsp.hover.as_ref().map(|h| &h.doc));
        if floating
            && ctx.memory(|m| m.focused().is_none_or(|f| f == id))
            && ctx.input_mut(|i| take(i, Modifiers::NONE, K::Escape))
        {
            if self.lsp.completion.take().is_none() && self.lsp.peek.take().is_none() {
                self.lsp.signature = None;
                self.lsp.hover = None;
            }
            ctx.memory_mut(|m| m.request_focus(id));
            return;
        }
        // Without anything to close, Escape leaves the caret alone too.
        if on(self.lsp.focused.as_ref())
            && ctx.memory(|m| m.focused().is_none())
            && ctx.input(|i| i.key_pressed(K::Escape))
        {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if !ctx.memory(|m| m.has_focus(id)) {
            return;
        }
        if let Some(comp) = self
            .lsp
            .completion
            .as_mut()
            .filter(|c| c.doc == *doc && !c.shown.is_empty())
        {
            let n = comp.shown.len();
            let (down, up, accept) = ctx.input_mut(|i| {
                (
                    take(i, Modifiers::NONE, K::ArrowDown),
                    take(i, Modifiers::NONE, K::ArrowUp),
                    take(i, Modifiers::NONE, K::Enter) | take(i, Modifiers::NONE, K::Tab),
                )
            });
            if down {
                comp.selected = (comp.selected + 1) % n;
            }
            if up {
                comp.selected = (comp.selected + n - 1) % n;
            }
            comp.scroll |= down || up;
            let at = comp.selected;
            if accept {
                self.accept_code(at);
            }
            return;
        }
        if let Some(p) = self.lsp.peek.as_mut().filter(|p| p.doc == *doc) {
            let n = p.locations.len();
            let (down, up, go) = ctx.input_mut(|i| {
                (
                    take(i, Modifiers::NONE, K::ArrowDown),
                    take(i, Modifiers::NONE, K::ArrowUp),
                    take(i, Modifiers::NONE, K::Enter),
                )
            });
            if down {
                p.selected = (p.selected + 1) % n;
            }
            if up {
                p.selected = (p.selected + n - 1) % n;
            }
            if go {
                let l = p.locations[p.selected].clone();
                self.goto_location(&l);
            }
        }
    }

    // ---- above the editor --------------------------------------------------------

    /// Servers of the file and its problems, right of the breadcrumb.
    pub fn code_status(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let mut open = false;
        let mut log = None;
        let counts = self
            .code_view(doc)
            .diags
            .iter()
            .flat_map(|d| d.iter())
            .fold((0, 0), |(e, w), d| match d.severity {
                1 => (e + 1, w),
                2 => (e, w + 1),
                _ => (e, w),
            });
        let states: Vec<(&'static str, &'static str, Option<String>)> = self
            .doc_clients(doc)
            .iter()
            .map(|c| (c.server.id, c.server.name, c.busy().map(String::from)))
            .collect();
        ui.spacing_mut().item_spacing.x = 10.0;
        if !states.is_empty() {
            for (n, icon, color, tip) in [
                (counts.1, icons::WARNING, c::warn(), "Warnings"),
                (counts.0, icons::ERROR, c::error(), "Errors"),
            ] {
                let color = if n > 0 { color } else { c::outline() };
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &icon.to_string(),
                    0.0,
                    egui::TextFormat {
                        font_id: icon_font(false, 14.0),
                        color,
                        valign: egui::Align::Center,
                        ..Default::default()
                    },
                );
                job.append(
                    &n.to_string(),
                    4.0,
                    egui::TextFormat {
                        font_id: FontId::new(12.0, FontFamily::Proportional),
                        color,
                        valign: egui::Align::Center,
                        ..Default::default()
                    },
                );
                open |= ui
                    .add(egui::Label::new(job).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(format!("{tip} (Ctrl+Shift+M)"))
                    .clicked();
            }
        }
        for (id, name, busy) in states.iter().rev() {
            let label = match busy {
                Some(b) => format!("{name}: {}", b.chars().take(40).collect::<String>()),
                None => name.to_string(),
            };
            let r = ui.add(
                egui::Label::new(RichText::new(label).size(12.0).color(if busy.is_some() {
                    c::primary()
                } else {
                    c::on_surface_variant()
                }))
                .sense(Sense::click()),
            );
            if r.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Language server. Click for its log")
                .clicked()
            {
                log = Some(*id);
            }
        }
        if open {
            self.lsp.panel = if matches!(self.lsp.panel, Some(Panel::Problems)) {
                None
            } else {
                Some(Panel::Problems)
            };
        }
        if let Some(id) = log {
            self.lsp.panel = Some(Panel::Log(id));
        }
    }

    /// Offers to start or install the servers of a file.
    pub fn code_banner(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let Doc::File { repo, path } = doc else {
            return;
        };
        let wanted: Vec<&'static Server> = servers::for_file(path)
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        if wanted.is_empty() {
            return;
        }
        let trusted = self.trusted_repo(repo);
        let missing: Vec<&'static Server> = wanted
            .iter()
            .copied()
            .filter(|s| {
                self.lsp.installing.contains(s.id)
                    || (!self.lsp.clients.keys().any(|k| k.0 == s.id) && servers::find(s).is_none())
            })
            .collect();
        let failed: Vec<(&'static Server, String)> = wanted
            .iter()
            .filter_map(|s| Some((*s, self.lsp.errors.get(s.id)?.clone())))
            .collect();
        let off = format!("{repo}:{}", wanted[0].id);
        if (trusted && missing.is_empty() && failed.is_empty()) || self.lsp.dismissed.contains(&off)
        {
            return;
        }
        let names = wanted
            .iter()
            .map(|s| s.name)
            .collect::<Vec<_>>()
            .join(" and ");
        let mut start = false;
        let mut dismiss = false;
        let mut retry = false;
        Frame::new().fill(c::container_high()).corner_radius(radius(14.0)).inner_margin(Margin::symmetric(14, 10)).outer_margin(Margin { left: 14, right: 14, top: 4, bottom: 4 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let busy: Vec<&str> = missing.iter().filter(|s| self.lsp.installing.contains(s.id)).map(|s| s.name).collect();
            if !busy.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0));
                    ui.label(format!("Installing {}…", busy.join(" and ")));
                });
                return;
            }
            let (title, body): (String, String) = if let Some((s, e)) = failed.first() {
                (format!("{} isn't running", s.name), format!("{e}. {}", s.hint))
            } else if !trusted {
                (format!("Use {names} in {repo}?"), "A language server reads the whole repository and may run code from it, such as build scripts. Only start it for code you trust.".into())
            } else {
                (format!("{} {} missing", missing.iter().map(|s| s.name).collect::<Vec<_>>().join(" and "), if missing.len() == 1 { "is" } else { "are" }), "Definitions, completion and problems come from the language server.".into())
            };
            ui.label(RichText::new(title).font(FontId::new(14.0, semibold())));
            ui.label(RichText::new(body).size(12.5).color(c::on_surface_variant()));
            let installable: Vec<&&Server> = missing.iter().filter(|s| !s.install.is_empty()).collect();
            for s in &installable {
                let steps: Vec<String> = s.install.iter().map(|step| step.join(" ")).collect();
                egui::CollapsingHeader::new(RichText::new(format!("What installing {} does", s.name)).size(12.5)).id_salt(s.id).show(ui, |ui| {
                    ui.label(RichText::new(format!("In {}:", servers::folder(s).display())).size(12.0).color(c::on_surface_variant()));
                    for step in &steps {
                        ui.label(RichText::new(step).monospace().size(11.5));
                    }
                });
                if let Some(tool) = servers::missing_tool(s) {
                    ui.label(RichText::new(format!("{tool} is not installed on this computer. {}", s.hint)).size(12.5).color(c::warn()));
                }
            }
            for s in missing.iter().filter(|s| s.install.is_empty()) {
                ui.label(RichText::new(format!("{}: {}", s.name, s.hint)).size(12.5).color(c::warn()));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !failed.is_empty() {
                    retry = widgets::button(ui, "Try again", Some(icons::REFRESH), Kind::Tonal).clicked();
                } else {
                    let label = if installable.is_empty() { "Start" } else { "Install and start" };
                    if !(trusted && installable.is_empty()) {
                        start = widgets::button(ui, label, Some(if installable.is_empty() { icons::PLAY_ARROW } else { icons::DOWNLOAD }), Kind::Filled).clicked();
                    }
                }
                dismiss = widgets::button(ui, "Not now", None, Kind::Text).clicked();
            });
        });
        if start {
            self.trust_repo(repo);
            for s in missing.into_iter().filter(|s| !s.install.is_empty()) {
                self.install_server(s);
            }
        }
        if retry {
            for (s, _) in failed {
                self.lsp.errors.remove(s.id);
            }
        }
        if dismiss {
            self.lsp.dismissed.insert(off);
        }
    }

    // ---- floating parts ------------------------------------------------------------

    fn visible(&self, doc: &Doc) -> Option<Geom> {
        self.groups
            .iter()
            .any(|g| g.current() == Some(doc))
            .then(|| self.lsp.geom.get(&doc.key()).cloned())
            .flatten()
    }

    pub fn code_overlays(&mut self, ctx: &egui::Context) {
        self.hover_card(ctx);
        self.signature_card(ctx);
        self.completion_card(ctx);
        self.peek_card(ctx);
        self.rename_card(ctx);
        self.picker_card(ctx);
        self.plan_card(ctx);
    }

    fn hover_card(&mut self, ctx: &egui::Context) {
        let id = egui::Id::unique("lsp-hover");
        let Some(h) = &self.lsp.hover else {
            ctx.data_mut(|d| d.remove::<Rect>(id));
            return;
        };
        if self.lsp.completion.is_some()
            || self.lsp.rename.is_some()
            || self.lsp.peek.is_some()
            || self.lsp.picker.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let (doc, idx, markdown, pinned) = (h.doc.clone(), h.idx, h.text.clone(), h.pinned);
        let (Some(geom), Some(tab)) = (self.visible(&doc), self.tab(&doc)) else {
            return;
        };
        let anchor = geom.char_rect(idx);
        let at = text::to_lsp(&tab.text, idx);
        let here: Vec<Diag> = self
            .code_view(&doc)
            .diags
            .iter()
            .flat_map(|d| d.iter())
            .filter(|d| {
                d.start.0 <= at.0
                    && at.0 <= d.end.0
                    && (d.start.0 < at.0 || d.start.1 <= at.1 + 1)
                    && (d.end.0 > at.0 || at.1 <= d.end.1)
            })
            .cloned()
            .collect();
        if here.is_empty() && markdown.is_empty() {
            return;
        }
        // Close once the pointer left both the word and the card.
        let shown: Option<Rect> = ctx.data(|d| d.get_temp(id));
        let bridge = shown.map(|r| r.expand(8.0).union(anchor.expand2(vec2(6.0, 2.0))));
        if let (Some(b), Some(p)) = (bridge, ctx.pointer_hover_pos())
            && !pinned
            && !b.contains(p)
            && !geom.line(at.0).is_some_and(|l| l.contains(p))
        {
            self.lsp.hover = None;
            ctx.data_mut(|d| d.remove::<Rect>(id));
            return;
        }
        let above = anchor.top() - ctx.content_rect().top() > 260.0;
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .constrain(true);
        let area = if above {
            area.pivot(Align2::LEFT_BOTTOM)
                .fixed_pos(anchor.left_top() - vec2(4.0, 4.0))
        } else {
            area.fixed_pos(anchor.left_bottom() + vec2(-4.0, 4.0))
        };
        let mut fix = false;
        let r = area.show(ctx, |ui| {
            card()
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_max_width(560.0);
                    egui::ScrollArea::vertical()
                        .max_height(230.0)
                        .min_scrolled_height(230.0)
                        .auto_shrink([true, true])
                        .show(ui, |ui| {
                            for d in &here {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&d.message).size(13.0));
                                    ui.label(
                                        RichText::new(&d.source)
                                            .size(11.5)
                                            .color(severity_color(d.severity)),
                                    );
                                });
                            }
                            if !here.is_empty()
                                && self.can(&doc, "codeAction")
                                && matches!(doc, Doc::File { .. })
                            {
                                fix = ui
                                    .link(RichText::new("Quick fix… (Ctrl+.)").size(12.5))
                                    .clicked();
                            }
                            if !here.is_empty() && !markdown.is_empty() {
                                ui.separator();
                            }
                            if !markdown.is_empty() {
                                documentation(ui, &mut self.markdown, &markdown);
                            }
                        });
                });
        });
        ctx.data_mut(|d| d.insert_temp(id, r.response.rect));
        if fix {
            self.run_code_command(Cmd::QuickFix, &doc, idx, None);
        }
    }

    fn signature_card(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.lsp.signature else { return };
        let (Some(geom), Some(caret)) = (
            self.visible(&s.doc),
            self.tab(&s.doc).and_then(|t| t.cursor),
        ) else {
            return;
        };
        let anchor = geom.char_rect(caret);
        if !geom.clip.contains(anchor.center()) {
            return;
        }
        let font = FontId::new(13.0, FontFamily::Monospace);
        let mut job = egui::text::LayoutJob::default();
        let label: Vec<char> = s.label.chars().collect();
        let (a, b) = s.active.map_or((label.len(), label.len()), |(a, b)| {
            (a.min(label.len()), b.clamp(a.min(label.len()), label.len()))
        });
        for (range, color, line) in [
            (0..a, c::on_surface_variant(), 0.0),
            (a..b, c::primary(), 1.5),
            (b..label.len(), c::on_surface_variant(), 0.0),
        ] {
            job.append(
                &label[range].iter().collect::<String>(),
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color,
                    underline: egui::Stroke::new(line, color),
                    ..Default::default()
                },
            );
        }
        job.wrap.max_width = 620.0;
        let above = anchor.top() - ctx.content_rect().top() > 90.0;
        let area = egui::Area::new(egui::Id::unique("lsp-signature"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .constrain(true);
        let area = if above {
            area.pivot(Align2::LEFT_BOTTOM)
                .fixed_pos(anchor.left_top() - vec2(12.0, 5.0))
        } else {
            area.fixed_pos(anchor.left_bottom() + vec2(-12.0, 30.0))
        };
        area.show(ctx, |ui| {
            card()
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.set_max_width(640.0);
                    ui.label(job);
                    let docs = s
                        .docs
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or_default();
                    if !docs.is_empty() {
                        ui.label(
                            RichText::new(docs)
                                .size(12.0)
                                .color(c::on_surface_variant()),
                        );
                    }
                    if s.count > 1 {
                        ui.label(
                            RichText::new(format!("{} variants", s.count))
                                .size(11.5)
                                .color(c::outline()),
                        );
                    }
                });
        });
    }

    fn completion_card(&mut self, ctx: &egui::Context) {
        self.resolve_selected();
        let Some(comp) = &mut self.lsp.completion else {
            return;
        };
        let doc = comp.doc.clone();
        let start = comp.start;
        let Some(geom) = self
            .groups
            .iter()
            .any(|g| g.current() == Some(&doc))
            .then(|| self.lsp.geom.get(&doc.key()).cloned())
            .flatten()
        else {
            return;
        };
        let anchor = geom.char_rect(start);
        let row = 26.0;
        // Whole rows only, as many as fit on the roomier side of the line.
        let (over, under) = (
            anchor.top() - ctx.content_rect().top(),
            ctx.content_rect().bottom() - anchor.bottom(),
        );
        let wanted = comp.shown.len().min(10) as f32;
        let below = under > wanted * row + 30.0 || under >= over;
        let height = wanted
            .min(((if below { under } else { over } - 30.0) / row).floor())
            .max(1.0)
            * row;
        let mut clicked = None;
        let scroll = std::mem::take(&mut comp.scroll);
        let area =
            egui::Area::new(egui::Id::unique("lsp-completion")).order(egui::Order::Foreground);
        let area = if below {
            area.fixed_pos(anchor.left_bottom() + vec2(-32.0, 4.0))
        } else {
            area.pivot(Align2::LEFT_BOTTOM)
                .fixed_pos(anchor.left_top() - vec2(32.0, 4.0))
        };
        let list = area.show(ctx, |ui| {
            card().inner_margin(Margin::same(4)).show(ui, |ui| {
                ui.set_width(430.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut area = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, true]);
                if scroll {
                    let top = comp.selected as f32 * row;
                    let now: f32 = ui
                        .data(|d| d.get_temp(egui::Id::unique("lsp-comp-top")))
                        .unwrap_or(0.0);
                    let target = if top < now {
                        top
                    } else if top + row > now + height {
                        top + row - height
                    } else {
                        now
                    };
                    area = area.vertical_scroll_offset(target.max(0.0));
                }
                let out = area.show_rows(ui, row, comp.shown.len(), |ui, range| {
                    for n in range {
                        let it = &comp.items[comp.shown[n]];
                        let (rect, r) =
                            ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                        if n == comp.selected {
                            ui.painter()
                                .rect_filled(rect, radius(8.0), c::secondary_container());
                        } else if r.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                radius(8.0),
                                c::on_surface().gamma_multiply(0.06),
                            );
                        }
                        let (icon, kind) = completion_kind(it.kind);
                        ui.painter().text(
                            pos2(rect.left() + 14.0, rect.center().y),
                            Align2::CENTER_CENTER,
                            icon,
                            icon_font(false, 15.0),
                            c::primary(),
                        );
                        let name = elide(
                            ui,
                            &it.label,
                            FontId::new(13.0, FontFamily::Monospace),
                            c::on_surface(),
                            rect.width() - 40.0,
                        );
                        let used = name.size().x;
                        ui.painter().galley(
                            pos2(rect.left() + 28.0, rect.center().y - name.size().y / 2.0),
                            name,
                            c::on_surface(),
                        );
                        let detail = if it.detail.is_empty() {
                            kind
                        } else {
                            it.detail.lines().next().unwrap_or_default()
                        };
                        let room = rect.width() - used - 52.0;
                        if room > 30.0 {
                            let d = elide(
                                ui,
                                detail,
                                FontId::new(11.5, FontFamily::Proportional),
                                c::outline(),
                                room,
                            );
                            ui.painter().galley(
                                pos2(
                                    rect.right() - 8.0 - d.size().x,
                                    rect.center().y - d.size().y / 2.0,
                                ),
                                d,
                                c::outline(),
                            );
                        }
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            clicked = Some(n);
                        }
                    }
                });
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::unique("lsp-comp-top"),
                        out.state.clamped_offset().y,
                    )
                });
            });
        });
        // Documentation of the selected suggestion, beside the list.
        let info = comp.shown.get(comp.selected).map(|i| {
            (
                comp.items[*i].detail.clone(),
                comp.items[*i].docs.clone().unwrap_or_default(),
            )
        });
        if let Some((detail, docs)) = info.filter(|(a, b)| a.len() > 40 || !b.trim().is_empty()) {
            let r = list.response.rect;
            let right = ctx.content_rect().right() - r.right() > 340.0;
            let area = egui::Area::new(egui::Id::unique("lsp-completion-docs"))
                .order(egui::Order::Foreground);
            let area = if right {
                area.fixed_pos(r.right_top() + vec2(6.0, 0.0))
            } else {
                area.pivot(Align2::RIGHT_TOP)
                    .fixed_pos(r.left_top() - vec2(6.0, 0.0))
            };
            area.show(ctx, |ui| {
                card()
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        egui::ScrollArea::vertical()
                            .max_height(230.0)
                            .min_scrolled_height(230.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if !detail.is_empty() {
                                    ui.label(
                                        RichText::new(detail)
                                            .monospace()
                                            .size(12.0)
                                            .color(c::on_surface_variant()),
                                    );
                                }
                                documentation(ui, &mut self.markdown, &docs);
                            });
                    });
            });
        }
        if let Some(n) = clicked {
            self.accept_code(n);
        }
    }

    /// Results under the line, with the code around them.
    fn peek_card(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.lsp.peek else { return };
        let (doc, line) = (p.doc.clone(), p.line);
        let Some(geom) = self.visible(&doc) else {
            self.lsp.peek = None;
            return;
        };
        let Some(row) = geom.line(line) else { return };
        let path = p.locations[p.selected].path.clone();
        if !p.texts.contains_key(&path) {
            let text = Arc::new(self.current_text(&path).unwrap_or_default());
            if let Some(p) = &mut self.lsp.peek {
                p.texts.insert(path, text);
            }
        }
        let Some(p) = &mut self.lsp.peek else { return };
        let width = (geom.clip.width() - 90.0).clamp(360.0, 1000.0);
        let height = 250.0;
        let y = if geom.clip.bottom() - row.bottom() > height + 40.0 {
            row.bottom() + 2.0
        } else {
            (row.top() - height - 44.0).max(geom.clip.top())
        };
        let mut go = None;
        let mut close = false;
        let current = p.locations[p.selected].clone();
        let lang = current
            .path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let code = p.texts.get(&current.path).cloned().unwrap_or_default();
        egui::Area::new(egui::Id::unique("lsp-peek"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(geom.clip.left() + 64.0, y))
            .show(ctx, |ui| {
                card()
                    .stroke(egui::Stroke::new(1.5, c::primary()))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&p.title).font(FontId::new(13.0, semibold())));
                            ui.label(
                                RichText::new(format!("{}:{}", current.label, current.start.0 + 1))
                                    .size(12.0)
                                    .color(c::on_surface_variant()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    close = widgets::icon_button_sm(
                                        ui,
                                        icons::CLOSE,
                                        "Close (Esc)",
                                        Kind::Standard,
                                    )
                                    .clicked();
                                    if widgets::icon_button_sm(
                                        ui,
                                        icons::OPEN_IN_NEW,
                                        "Open (Enter)",
                                        Kind::Standard,
                                    )
                                    .clicked()
                                    {
                                        go = Some(p.selected);
                                    }
                                },
                            );
                        });
                        ui.horizontal_top(|ui| {
                            let list_w = if p.locations.len() > 1 {
                                (width * 0.34).min(320.0)
                            } else {
                                0.0
                            };
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(
                                    width - list_w - if list_w > 0.0 { 8.0 } else { 0.0 },
                                    height,
                                ),
                                Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, radius(8.0), c::container_low());
                            let size = crate::settings::code_size() - 1.0;
                            let h = size * 1.55;
                            let first = current
                                .start
                                .0
                                .saturating_sub(((height / h) as usize / 2).saturating_sub(1));
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(rect.shrink(6.0))
                                    .id_salt((p.selected, "peek-code"))
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                                |ui| {
                                    let lines = crate::syntax::highlight(&code, &lang);
                                    egui::ScrollArea::both()
                                        .auto_shrink(false)
                                        .vertical_scroll_offset(first as f32 * h)
                                        .show_rows(ui, h, lines.len(), |ui, range| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            for n in range {
                                                let mut job = egui::text::LayoutJob::default();
                                                job.append(
                                                    &format!("{:>5}  ", n + 1),
                                                    0.0,
                                                    crate::syntax::mono(
                                                        size,
                                                        c::outline(),
                                                        false,
                                                        Color32::TRANSPARENT,
                                                    ),
                                                );
                                                let bg = if n == current.start.0 {
                                                    c::primary().gamma_multiply(0.18)
                                                } else {
                                                    Color32::TRANSPARENT
                                                };
                                                crate::syntax::append_line(
                                                    &mut job, &lines, n, size, bg,
                                                );
                                                job.wrap.max_width = f32::INFINITY;
                                                let g = ui.painter().layout_job(job);
                                                let (r, _) = ui.allocate_exact_size(
                                                    vec2(g.size().x, h),
                                                    Sense::hover(),
                                                );
                                                ui.painter().galley(r.min, g, c::on_surface());
                                            }
                                        });
                                },
                            );
                            if list_w > 0.0 {
                                ui.vertical(|ui| {
                                    ui.set_width(list_w);
                                    let picked = location_list(
                                        ui,
                                        &p.locations,
                                        Some(p.selected),
                                        height,
                                        "peek-list",
                                    );
                                    if let Some((n, double)) = picked {
                                        p.selected = n;
                                        if double {
                                            go = Some(n);
                                        }
                                    }
                                });
                            }
                        });
                    });
            });
        if let Some(n) = go {
            let l = self.lsp.peek.as_ref().map(|p| p.locations[n].clone());
            if let Some(l) = l {
                self.goto_location(&l);
            }
        } else if close {
            self.lsp.peek = None;
        }
    }

    fn rename_card(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.lsp.rename.take() else {
            return;
        };
        let Some(geom) = self.visible(&r.doc) else {
            return;
        };
        let anchor = geom.char_rect(r.start);
        let mut done = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("lsp-rename"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor.left_top() - vec2(9.0, 7.0))
            .show(ctx, |ui| {
                card()
                    .stroke(egui::Stroke::new(1.5, c::primary()))
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        let width =
                            (r.name.chars().count() as f32 * 9.0 + 30.0).clamp(160.0, 420.0);
                        let id = egui::Id::unique("lsp-rename-input");
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut r.name)
                                .id(id)
                                .font(FontId::new(
                                    crate::settings::code_size(),
                                    FontFamily::Monospace,
                                ))
                                .frame(Frame::new())
                                .desired_width(width),
                        );
                        if r.focus {
                            r.focus = false;
                            field.request_focus();
                            let mut state =
                                egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(r.name.chars().count()),
                                )));
                            state.store(ui.ctx(), id);
                        } else if field.lost_focus() {
                            done = ui.input(|i| i.key_pressed(K::Enter));
                            cancel = !done;
                        }
                        let hint = match &r.places {
                            Some(p) => format!(
                                "{} places in this file. Enter to change, Esc to cancel",
                                p.len()
                            ),
                            None => "Enter to rename everywhere, Esc to cancel".into(),
                        };
                        ui.label(
                            RichText::new(hint)
                                .size(11.5)
                                .color(c::on_surface_variant()),
                        );
                    });
            });
        if done || cancel {
            ctx.memory_mut(|m| m.request_focus(editor_id(&r.doc)));
        }
        if done {
            self.finish_rename(r);
        } else if !cancel {
            self.lsp.rename = Some(r);
        }
    }

    fn picker_card(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.lsp.picker.take() else {
            return;
        };
        let mut run: Option<Run> = None;
        let mut keep = true;
        let q = p.query.trim().to_lowercase();
        if p.live && p.asked != p.query {
            p.asked = p.query.clone();
            p.waiting = !p.asked.is_empty();
            if p.waiting {
                self.ask_symbols(&p.asked);
            } else {
                p.entries.clear();
            }
        }
        let shown: Vec<usize> = p
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                p.live
                    || q.split_whitespace()
                        .all(|w| e.label.to_lowercase().contains(w))
            })
            .map(|(i, _)| i)
            .collect();
        let frame = card()
            .corner_radius(radius(20.0))
            .inner_margin(Margin::same(14));
        let modal = egui::Modal::new(egui::Id::unique("lsp-picker"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(90))
            .show(ctx, |ui| {
                ui.set_width(560.0);
                let (down, up, enter) = ui.input_mut(|i| {
                    (
                        take(i, Modifiers::NONE, K::ArrowDown),
                        take(i, Modifiers::NONE, K::ArrowUp),
                        take(i, Modifiers::NONE, K::Enter),
                    )
                });
                let field = widgets::text_field(
                    ui,
                    &mut p.query,
                    p.title,
                    icons::SEARCH,
                    "lsp-picker-input",
                );
                field.request_focus();
                if field.changed() {
                    p.selected = 0;
                }
                let n = shown.len();
                if n > 0 {
                    p.selected = p.selected.min(n - 1);
                    if down {
                        p.selected = (p.selected + 1) % n;
                    }
                    if up {
                        p.selected = (p.selected + n - 1) % n;
                    }
                    if enter {
                        run = Some(p.entries[shown[p.selected]].run.clone());
                    }
                }
                ui.add_space(6.0);
                if n == 0 {
                    let note = if p.waiting {
                        "Asking the language server…"
                    } else if p.live && p.query.is_empty() {
                        "Type a name"
                    } else {
                        "Nothing here"
                    };
                    ui.label(RichText::new(note).color(c::on_surface_variant()));
                }
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .min_scrolled_height(380.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for (n, i) in shown.iter().enumerate() {
                            let e: &Entry = &p.entries[*i];
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 30.0),
                                Sense::click(),
                            );
                            let sel = n == p.selected;
                            if sel || r.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    radius(9.0),
                                    if sel {
                                        c::secondary_container()
                                    } else {
                                        c::on_surface().gamma_multiply(0.06)
                                    },
                                );
                            }
                            if sel && (down || up) {
                                ui.scroll_to_rect(rect, None);
                            }
                            ui.painter().text(
                                pos2(rect.left() + 16.0, rect.center().y),
                                Align2::CENTER_CENTER,
                                e.icon,
                                icon_font(false, 16.0),
                                c::primary(),
                            );
                            let d = elide(
                                ui,
                                &e.detail,
                                FontId::new(12.0, FontFamily::Proportional),
                                c::on_surface_variant(),
                                220.0,
                            );
                            let g = elide(
                                ui,
                                &e.label,
                                FontId::new(13.5, FontFamily::Proportional),
                                c::on_surface(),
                                rect.width() - d.size().x - 56.0,
                            );
                            ui.painter().galley(
                                pos2(rect.left() + 32.0, rect.center().y - g.size().y / 2.0),
                                g,
                                c::on_surface(),
                            );
                            ui.painter().galley(
                                pos2(
                                    rect.right() - 10.0 - d.size().x,
                                    rect.center().y - d.size().y / 2.0,
                                ),
                                d,
                                c::on_surface_variant(),
                            );
                            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                run = Some(e.run.clone());
                            }
                        }
                    });
            });
        if modal.should_close() {
            keep = false;
        }
        let doc = self.active_doc();
        if let Some(run) = run {
            if let Some(d) = &doc {
                ctx.memory_mut(|m| m.request_focus(editor_id(d)));
            }
            match run {
                Run::Go(l) => self.goto_location(&l),
                Run::Command(cmd) => {
                    if let Some(d) = doc {
                        let (at, sel) = self.caret(&d);
                        self.run_code_command(cmd, &d, at, sel);
                    }
                }
                Run::Action(key, action) => self.run_action(&key, &action),
            }
        } else if keep {
            self.lsp.picker = Some(p);
        } else if let Some(d) = doc {
            ctx.memory_mut(|m| m.request_focus(editor_id(&d)));
        }
    }

    /// Asks before files are changed that are not open.
    fn plan_card(&mut self, ctx: &egui::Context) {
        let Some(plan) = &self.lsp.plan else { return };
        let (mut yes, mut no) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("lsp-plan")).frame(card().corner_radius(radius(28.0)).inner_margin(Margin::same(24))).backdrop_color(c::SCRIM).show(ctx, |ui| {
            ui.set_width(460.0);
            widgets::dialog_title(ui, icons::EDIT, &plan.label);
            let n = plan.changes.len();
            widgets::supporting(ui, &format!("{} places in {n} file{} change. Files that aren't open are saved right away.", plan.places, if n == 1 { "" } else { "s" }));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(260.0).min_scrolled_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                for (doc, _, _) in &plan.changes {
                    if let Doc::File { path, .. } = doc {
                        ui.label(RichText::new(path).size(13.0));
                    }
                }
            });
            yes = ui.input(|i| i.key_pressed(K::Enter));
            widgets::dialog_actions(ui, |ui| {
                yes |= widgets::button(ui, "Change files", Some(icons::CHECK), Kind::Filled).clicked();
                no = widgets::button(ui, "Cancel", None, Kind::Text).clicked();
            });
        });
        if yes {
            if let Some(plan) = self.lsp.plan.take() {
                self.status = format!("{}: {} files changed", plan.label, plan.changes.len());
                self.perform_plan(plan);
            }
        } else if no || modal.should_close() {
            self.lsp.plan = None;
        }
    }

    // ---- below the editor ------------------------------------------------------------

    pub fn panel_height(&self, doc: &Doc) -> f32 {
        if self.lsp.panel.is_some() && self.active_doc().as_ref() == Some(doc) {
            PANEL_H
        } else {
            0.0
        }
    }

    pub fn code_panel(&mut self, ui: &mut egui::Ui, doc: &Doc) {
        let Some(panel) = self.lsp.panel.take() else {
            return;
        };
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, c::container());
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            egui::Stroke::new(1.0, c::outline_variant()),
        );
        let mut close = false;
        let mut go: Option<Location> = None;
        let mut flip = None;
        let mut expand = None;
        let mut copy = None;
        let problems: Vec<(PathBuf, Arc<Vec<Diag>>)> = if matches!(panel, Panel::Problems) {
            let here = self.doc_file(doc);
            let mut all: Vec<_> = self
                .lsp
                .diags
                .iter()
                .flat_map(|(p, m)| m.values().map(move |d| (p.clone(), d.clone())))
                .filter(|(_, d)| !d.is_empty())
                .collect();
            all.sort_by(|a, b| {
                (Some(&a.0) != here.as_ref(), &a.0).cmp(&(Some(&b.0) != here.as_ref(), &b.0))
            });
            all
        } else {
            vec![]
        };
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(rect.shrink2(vec2(14.0, 8.0))),
            |ui| {
                ui.horizontal(|ui| {
                    let title = match &panel {
                        Panel::Problems => "Problems".to_string(),
                        Panel::References { title, .. } => title.clone(),
                        Panel::Hierarchy { calls: true, .. } => "Call hierarchy".into(),
                        Panel::Hierarchy { .. } => "Type hierarchy".into(),
                        Panel::Log(id) => {
                            format!("Log of {}", servers::by_id(id).map_or(*id, |s| s.name))
                        }
                    };
                    ui.label(RichText::new(title).font(FontId::new(13.5, semibold())));
                    if let Panel::Hierarchy { calls, up, .. } = &panel {
                        let names = if *calls {
                            ["Callers", "Calls"]
                        } else {
                            ["Supertypes", "Subtypes"]
                        };
                        if widgets::chip_toggle(ui, names[0], *up).clicked() && !up {
                            flip = Some(true);
                        }
                        if widgets::chip_toggle(ui, names[1], !up).clicked() && *up {
                            flip = Some(false);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = widgets::icon_button_sm(ui, icons::CLOSE, "Close", Kind::Standard)
                            .clicked();
                    });
                });
                let height = ui.available_height();
                match &panel {
                    Panel::Problems => {
                        if problems.is_empty() {
                            ui.label(
                                RichText::new("No problems found.").color(c::on_surface_variant()),
                            );
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("problems")
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for (path, list) in &problems {
                                    let name = path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    let mut list: Vec<&Diag> =
                                        list.iter().filter(|d| d.severity <= 3).collect();
                                    list.sort_by_key(|d| (d.severity, d.start));
                                    for d in list {
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 24.0),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                radius(6.0),
                                                c::on_surface().gamma_multiply(0.06),
                                            );
                                        }
                                        ui.painter().text(
                                            pos2(r.left() + 10.0, r.center().y),
                                            Align2::CENTER_CENTER,
                                            if d.severity == 1 {
                                                icons::ERROR
                                            } else {
                                                icons::WARNING
                                            },
                                            icon_font(false, 14.0),
                                            severity_color(d.severity),
                                        );
                                        let place = elide(
                                            ui,
                                            &format!("{name}:{}  {}", d.start.0 + 1, d.source),
                                            FontId::new(11.5, FontFamily::Proportional),
                                            c::outline(),
                                            280.0,
                                        );
                                        let g = elide(
                                            ui,
                                            d.message.lines().next().unwrap_or_default(),
                                            FontId::new(13.0, FontFamily::Proportional),
                                            c::on_surface(),
                                            r.width() - place.size().x - 44.0,
                                        );
                                        ui.painter().galley(
                                            pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0),
                                            g,
                                            c::on_surface(),
                                        );
                                        ui.painter().galley(
                                            pos2(
                                                r.right() - 8.0 - place.size().x,
                                                r.center().y - place.size().y / 2.0,
                                            ),
                                            place,
                                            c::outline(),
                                        );
                                        if resp
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .on_hover_text(&d.message)
                                            .clicked()
                                        {
                                            go = Some(Location {
                                                path: path.clone(),
                                                start: d.start,
                                                end: d.end,
                                                preview: String::new(),
                                                label: String::new(),
                                            });
                                        }
                                    }
                                }
                            });
                    }
                    Panel::References { locations, .. } => {
                        if let Some((n, _)) =
                            location_list(ui, locations, None, height, "references")
                        {
                            go = Some(locations[n].clone());
                        }
                    }
                    Panel::Hierarchy { root, .. } => {
                        egui::ScrollArea::vertical()
                            .id_salt("hierarchy")
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                hierarchy(ui, root, &mut vec![], &mut go, &mut expand);
                            });
                    }
                    Panel::Log(id) => {
                        let mut log = self
                            .lsp
                            .clients
                            .iter()
                            .find(|(k, _)| k.0 == *id)
                            .map(|(_, c)| c.log())
                            .or_else(|| self.lsp.logs.get(id).cloned())
                            .unwrap_or_default();
                        if log.is_empty() {
                            log = "The server hasn't written anything yet.".into();
                        }
                        egui::ScrollArea::both()
                            .id_salt("server-log")
                            .auto_shrink(false)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(&log)
                                            .monospace()
                                            .size(11.5)
                                            .color(c::on_surface_variant()),
                                    )
                                    .extend()
                                    .selectable(true),
                                );
                                r.context_menu(|ui| {
                                    widgets::menu(ui, widgets::MENU);
                                    if widgets::menu_item(
                                        ui,
                                        icons::CONTENT_COPY,
                                        "Copy log",
                                        false,
                                    )
                                    .clicked()
                                    {
                                        copy = Some(log.clone());
                                        ui.close();
                                    }
                                });
                            });
                    }
                }
            },
        );
        if !close {
            self.lsp.panel = Some(panel);
        }
        if let Some(l) = go {
            self.goto_location(&l);
        }
        if let Some(up) = flip {
            self.flip_hierarchy(up);
        }
        if let Some(trail) = expand {
            self.expand_node(&trail);
        }
        if let Some(t) = copy {
            self.copy(t, "Log copied");
        }
    }
}

/// Places grouped by file. Returns the clicked one and whether it was a double click.
fn location_list(
    ui: &mut egui::Ui,
    list: &[Location],
    selected: Option<usize>,
    height: f32,
    salt: &str,
) -> Option<(usize, bool)> {
    enum Line {
        File(usize),
        Place(usize),
    }
    let mut lines = Vec::new();
    for (i, l) in list.iter().enumerate() {
        if i == 0 || list[i - 1].path != l.path {
            lines.push(Line::File(i));
        }
        lines.push(Line::Place(i));
    }
    let mut hit = None;
    let row = 23.0;
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(height)
        .auto_shrink(false)
        .show_rows(ui, row, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &lines[range] {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                match line {
                    Line::File(i) => {
                        let label = &list[*i].label;
                        let name = label.rsplit('/').next().unwrap_or(label);
                        let (glyph, tint) = crate::filetype::glyph(name);
                        ui.painter().text(
                            pos2(r.left() + 10.0, r.center().y),
                            Align2::CENTER_CENTER,
                            glyph,
                            crate::lucide::font(12.0),
                            tint,
                        );
                        let g = elide(
                            ui,
                            label,
                            FontId::new(12.5, semibold()),
                            c::on_surface(),
                            r.width() - 28.0,
                        );
                        ui.painter().galley(
                            pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0),
                            g,
                            c::on_surface(),
                        );
                    }
                    Line::Place(i) => {
                        let l = &list[*i];
                        if selected == Some(*i) {
                            ui.painter()
                                .rect_filled(r, radius(6.0), c::secondary_container());
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                r,
                                radius(6.0),
                                c::on_surface().gamma_multiply(0.06),
                            );
                        }
                        ui.painter().text(
                            pos2(r.left() + 48.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            l.start.0 + 1,
                            FontId::new(11.5, FontFamily::Monospace),
                            c::outline(),
                        );
                        let g = elide(
                            ui,
                            l.preview.trim(),
                            FontId::new(12.0, FontFamily::Monospace),
                            c::on_surface_variant(),
                            r.width() - 62.0,
                        );
                        ui.painter().galley(
                            pos2(r.left() + 56.0, r.center().y - g.size().y / 2.0),
                            g,
                            c::on_surface_variant(),
                        );
                        let double = resp.double_clicked();
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            hit = Some((*i, double));
                        }
                    }
                }
            }
        });
    hit
}

fn hierarchy(
    ui: &mut egui::Ui,
    nodes: &[Node],
    trail: &mut Vec<usize>,
    go: &mut Option<Location>,
    expand: &mut Option<Vec<usize>>,
) {
    for (i, n) in nodes.iter().enumerate() {
        trail.push(i);
        let indent = (trail.len() - 1) as f32 * 16.0;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, radius(6.0), c::on_surface().gamma_multiply(0.06));
        }
        let leaf = n.children.as_ref().is_some_and(Vec::is_empty);
        if !leaf {
            widgets::paint_icon(
                ui.painter(),
                pos2(r.left() + indent + 10.0, r.center().y),
                if n.open {
                    icons::EXPAND_MORE
                } else {
                    icons::CHEVRON_RIGHT
                },
                15.0,
                c::outline(),
                false,
            );
        }
        let name = elide(
            ui,
            &n.name,
            FontId::new(13.0, semibold()),
            c::on_surface(),
            320.0,
        );
        let x = r.left() + indent + 22.0;
        let w = name.size().x;
        ui.painter().galley(
            pos2(x, r.center().y - name.size().y / 2.0),
            name,
            c::on_surface(),
        );
        let file = n
            .location
            .path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let d = elide(
            ui,
            &format!("{}  {file}:{}", n.detail, n.location.start.0 + 1),
            FontId::new(12.0, FontFamily::Proportional),
            c::outline(),
            r.right() - x - w - 20.0,
        );
        ui.painter().galley(
            pos2(x + w + 10.0, r.center().y - d.size().y / 2.0),
            d,
            c::outline(),
        );
        if resp.clicked() {
            if !leaf && resp.interact_pointer_pos().is_some_and(|p| p.x < x) {
                *expand = Some(trail.clone());
            } else {
                *go = Some(n.location.clone());
            }
        }
        if n.open {
            match &n.children {
                Some(kids) => hierarchy(ui, kids, trail, go, expand),
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(indent + 38.0);
                        ui.add(egui::Spinner::new().size(12.0));
                    });
                }
            }
        }
        trail.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::fences;

    #[test]
    fn code_is_split_from_text() {
        let f = |l: Option<&str>, t: &str| (l.map(String::from), t.to_string());
        assert_eq!(
            fences("```python\ndef f()\n```\n---\nHilft."),
            [f(Some("python"), "def f()"), f(None, "---\nHilft.\n")]
        );
        assert_eq!(fences("nur Text"), [f(None, "nur Text\n")]);
        assert_eq!(fences("```rs\noffen"), [f(Some("rs"), "offen")]);
    }
}
