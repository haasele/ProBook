//! Autocomplete inside `![[…]]` (repository, file, symbol) and `[[…]]` (note) while writing a note.
use crate::app::{Doc, Gui, Request};
use crate::icons;
use crate::theme::{c, icon_font, radius, semibold};
use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Key, Modifiers, Pos2, Sense, pos2, vec2};
use serde_json::{Value, json};

pub struct Item {
    pub label: String,
    pub detail: String,
    pub insert: String,
    pub suffix: &'static str,
    pub icon: char,
}

pub struct Completion {
    pub doc: Doc,
    /// Char range `[start, cursor)` that the chosen item replaces.
    pub start: usize,
    pub cursor: usize,
    pub items: Vec<Item>,
    pub selected: usize,
    pub anchor: Pos2,
    /// Text right behind the cursor already closes the link.
    pub closed: bool,
    /// Keep the selected row in view after the arrow keys moved it.
    pub scroll: bool,
}

pub fn editor_id(doc: &Doc) -> Id {
    Id::unique(("editor-text", doc.key()))
}

fn rank(candidates: impl Iterator<Item = String>, query: &str, limit: usize) -> Vec<String> {
    let q = query.to_lowercase();
    let mut hits: Vec<(u8, String)> = candidates
        .filter_map(|c| {
            let l = c.to_lowercase();
            let name = l.rsplit('/').next().unwrap_or(&l).to_string();
            if q.is_empty() || name.starts_with(&q) {
                Some((0, c))
            } else if l.starts_with(&q) {
                Some((1, c))
            } else if l.contains(&q) {
                Some((2, c))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    hits.into_iter().map(|(_, c)| c).take(limit).collect()
}

impl Gui {
    /// Suggestions for the text before the cursor. `prefix` is the current line up to the cursor.
    pub fn update_completion(
        &mut self,
        doc: &Doc,
        prefix: &str,
        after: &str,
        cursor: usize,
        anchor: Pos2,
    ) {
        let Some(open) = prefix.rfind("[[") else {
            self.completion = None;
            return;
        };
        if prefix[open..].contains("]]") {
            self.completion = None;
            return;
        }
        let embed = prefix[..open].ends_with('!');
        let inner = &prefix[open + 2..];
        let chars = |s: &str| s.chars().count();
        let (start, items): (usize, Vec<Item>) = if embed {
            if let Some((head, q)) = inner.split_once("::") {
                let (repo, path) = head.split_once(':').unwrap_or((head, ""));
                let key = (repo.to_string(), path.to_string());
                let symbols = self.symbols.get(&key).cloned();
                let known = self.repos.iter().any(|r| {
                    r["name"].as_str() == Some(repo)
                        && r["files"]
                            .as_array()
                            .is_some_and(|f| f.iter().any(|v| v.as_str() == Some(path)))
                });
                if known
                    && symbols.is_none()
                    && !self.waiting(
                        |r| matches!(r, Request::Symbols(a, b) if *a == key.0 && *b == key.1),
                    )
                {
                    self.send(
                        Request::Symbols(key.0.clone(), key.1),
                        "file.read",
                        json!({"repo": repo, "path": path}),
                    );
                }
                let names: Vec<(String, String)> = symbols
                    .unwrap_or_default()
                    .iter()
                    .map(|s: &Value| {
                        (
                            s["name"].as_str().unwrap_or_default().to_string(),
                            format!("lines {}–{}", s["start"], s["end"]),
                        )
                    })
                    .collect();
                let ranked = rank(names.iter().map(|n| n.0.clone()), q, 200);
                let items = ranked
                    .into_iter()
                    .map(|n| Item {
                        detail: names
                            .iter()
                            .find(|x| x.0 == n)
                            .map(|x| x.1.clone())
                            .unwrap_or_default(),
                        label: n.clone(),
                        insert: n,
                        suffix: "]]",
                        icon: icons::DATA_OBJECT,
                    })
                    .collect();
                (chars(prefix) - chars(q), items)
            } else if let Some((repo, q)) = inner.split_once(':') {
                let files: Vec<String> = self
                    .repos
                    .iter()
                    .find(|r| r["name"].as_str() == Some(repo))
                    .and_then(|r| r["files"].as_array())
                    .map(|f| {
                        f.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let items = rank(files.into_iter(), q, 200)
                    .into_iter()
                    .map(|f| Item {
                        label: f.rsplit('/').next().unwrap_or(&f).to_string(),
                        detail: f.clone(),
                        insert: f,
                        suffix: "",
                        icon: icons::CODE,
                    })
                    .collect();
                (chars(prefix) - chars(q), items)
            } else {
                let names: Vec<String> = self
                    .repos
                    .iter()
                    .filter_map(|r| r["name"].as_str().map(String::from))
                    .collect();
                let items = rank(names.into_iter(), inner, 200)
                    .into_iter()
                    .map(|n| Item {
                        label: n.clone(),
                        detail: "repository".into(),
                        insert: format!("{n}:"),
                        suffix: "",
                        icon: icons::FOLDER,
                    })
                    .collect();
                (chars(prefix) - chars(inner), items)
            }
        } else {
            let items = rank(self.notes.iter().cloned(), inner, 200)
                .into_iter()
                .map(|n| Item {
                    label: n.rsplit('/').next().unwrap_or(&n).to_string(),
                    detail: n
                        .rsplit_once('/')
                        .map_or(String::new(), |(d, _)| d.to_string()),
                    insert: n,
                    suffix: "]]",
                    icon: icons::DESCRIPTION,
                })
                .collect();
            (chars(prefix) - chars(inner), items)
        };
        let start = cursor - chars(prefix) + start;
        if items.is_empty() || self.comp_dismissed.as_ref() == Some(&(doc.clone(), start)) {
            self.completion = None;
            return;
        }
        let selected = self
            .completion
            .as_ref()
            .filter(|c| c.start == start && c.doc == *doc)
            .map_or(0, |c| c.selected.min(items.len() - 1));
        self.completion = Some(Completion {
            doc: doc.clone(),
            start,
            cursor,
            items,
            selected,
            anchor,
            closed: after.starts_with("]]"),
            scroll: false,
        });
    }

    /// Arrow keys, Enter/Tab and Escape while suggestions are open. Call before drawing the editor.
    pub fn completion_keys(&mut self, ctx: &egui::Context, doc: &Doc) {
        let Some(comp) = self.completion.as_mut().filter(|c| c.doc == *doc) else {
            return;
        };
        if !ctx.memory(|m| m.has_focus(editor_id(doc))) {
            return;
        }
        let n = comp.items.len();
        let (down, up, accept, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter)
                    | i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        comp.scroll = down || up;
        if down {
            comp.selected = (comp.selected + 1) % n;
        }
        if up {
            comp.selected = (comp.selected + n - 1) % n;
        }
        if esc {
            let start = comp.start;
            self.completion = None;
            self.comp_dismissed = Some((doc.clone(), start));
        } else if accept {
            let i = comp.selected;
            self.accept_completion(ctx, i);
        }
    }

    pub fn accept_completion(&mut self, ctx: &egui::Context, index: usize) {
        let Some(comp) = self.completion.take() else {
            return;
        };
        if index >= comp.items.len() {
            return;
        }
        let id = editor_id(&comp.doc);
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        let live = state
            .cursor
            .char_range()
            .map_or(comp.cursor, |r| usize::from(r.primary.index));
        let comp = Completion {
            cursor: live.max(comp.start),
            ..comp
        };
        let item = &comp.items[index];
        let suffix = if item.suffix.is_empty() || comp.closed {
            ""
        } else {
            item.suffix
        };
        let insert = format!("{}{}", item.insert, suffix);
        let Some(tab) = self.tab_mut(&comp.doc) else {
            return;
        };
        let byte = |t: &str, n: usize| t.char_indices().nth(n).map_or(t.len(), |(b, _)| b);
        let (a, b) = (byte(&tab.text, comp.start), byte(&tab.text, comp.cursor));
        tab.text.replace_range(a..b, &insert);
        tab.edited = std::time::Instant::now();
        let mut at = comp.start + insert.chars().count();
        if comp.closed && !item.suffix.is_empty() {
            at += 2; // step over the existing "]]"
        }
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(at),
            )));
        state.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// The suggestion list next to the caret.
    pub fn completion_popup(&mut self, ctx: &egui::Context) {
        let Some(comp) = &self.completion else {
            self.comp_rect = None;
            return;
        };
        let mut clicked = None;
        let area = egui::Area::new(Id::unique("completion-popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(comp.anchor + vec2(0.0, 6.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(c::overlay())
                    .corner_radius(radius(16.0))
                    .inner_margin(egui::Margin::same(6))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 24,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(120),
                    })
                    .show(ui, |ui| {
                        ui.set_width(380.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        egui::ScrollArea::vertical()
                            .max_height(8.0 * 36.0)
                            .min_scrolled_height(8.0 * 36.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (i, item) in comp.items.iter().enumerate() {
                                    let (rect, r) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 34.0),
                                        Sense::click(),
                                    );
                                    let sel = i == comp.selected;
                                    if sel || r.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            radius(10.0),
                                            if sel {
                                                c::secondary_container()
                                            } else {
                                                c::on_surface().gamma_multiply(0.06)
                                            },
                                        );
                                    }
                                    ui.painter().text(
                                        pos2(rect.left() + 18.0, rect.center().y),
                                        Align2::CENTER_CENTER,
                                        item.icon,
                                        icon_font(false, 18.0),
                                        c::primary(),
                                    );
                                    // Detail on the right keeps its space; a long name is cut off before it.
                                    let detail = ui.painter().layout_no_wrap(
                                        item.detail.clone(),
                                        FontId::new(12.0, egui::FontFamily::Proportional),
                                        c::on_surface_variant(),
                                    );
                                    let detail_w = detail.size().x.min(120.0);
                                    let right = rect.right() - 10.0;
                                    let clip =
                                        ui.painter().with_clip_rect(egui::Rect::from_min_max(
                                            pos2(right - detail_w, rect.top()),
                                            pos2(right, rect.bottom()),
                                        ));
                                    clip.galley(
                                        pos2(
                                            right - detail.size().x.min(detail_w),
                                            rect.center().y - detail.size().y / 2.0,
                                        ),
                                        detail,
                                        c::on_surface_variant(),
                                    );
                                    let name = ui.painter().layout_no_wrap(
                                        item.label.clone(),
                                        FontId::new(14.0, semibold()),
                                        c::on_surface(),
                                    );
                                    let name_clip =
                                        ui.painter().with_clip_rect(egui::Rect::from_min_max(
                                            pos2(rect.left() + 38.0, rect.top()),
                                            pos2(right - detail_w - 12.0, rect.bottom()),
                                        ));
                                    name_clip.galley(
                                        pos2(
                                            rect.left() + 38.0,
                                            rect.center().y - name.size().y / 2.0,
                                        ),
                                        name,
                                        c::on_surface(),
                                    );
                                    if sel && comp.scroll {
                                        r.scroll_to_me(None);
                                    }
                                    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        clicked = Some(i);
                                    }
                                }
                            });
                    });
            });
        self.comp_rect = Some(area.response.rect);
        if let Some(i) = clicked {
            self.accept_completion(ctx, i);
        }
    }
}
