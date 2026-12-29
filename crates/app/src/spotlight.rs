//! Double Shift: global search over notes and repository files, on a blurred copy of the window.
use crate::app::{Doc, Gui, Request};
use crate::icons;
use crate::theme::{c, ease_in_out, icon_font, radius, semibold};
use crate::widgets;
use eframe::egui::{self, Color32, FontId, Key, Modifiers, Sense, pos2, vec2};
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const FADE: f64 = 0.28;
const DEBOUNCE: Duration = Duration::from_millis(180);
const DOUBLE: f64 = 0.4;

pub struct Hit {
    pub repo: Option<String>,
    pub path: String,
    pub line: usize,
    pub text: String,
}

pub struct Spot {
    query: String,
    asked: String,
    typed_at: Instant,
    pub hits: Vec<Hit>,
    pub busy: bool,
    selected: usize,
    opened: f64,
    closing: Option<f64>,
    blur_rx: Receiver<egui::ColorImage>,
    blur: Option<egui::TextureHandle>,
    blur_at: f64,
}

/// Averages the screenshot down to a small image and smooths it: stretched back up it looks blurred.
fn blur(img: &egui::ColorImage) -> egui::ColorImage {
    let f = 6;
    let (w, h) = ((img.width() / f).max(1), (img.height() / f).max(1));
    let src = img.pixels();
    let mut px = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 3];
            let mut n = 0.0;
            for dy in 0..f {
                for dx in 0..f {
                    let (sx, sy) = (
                        (x * f + dx).min(img.width() - 1),
                        (y * f + dy).min(img.height() - 1),
                    );
                    let p = src[sy * img.width() + sx];
                    sum[0] += f32::from(p.r());
                    sum[1] += f32::from(p.g());
                    sum[2] += f32::from(p.b());
                    n += 1.0;
                }
            }
            px[y * w + x] = [sum[0] / n, sum[1] / n, sum[2] / n];
        }
    }
    for _ in 0..2 {
        for horizontal in [true, false] {
            let copy = px.clone();
            for y in 0..w * h / w {
                for x in 0..w {
                    let mut sum = [0.0f32; 3];
                    let mut n = 0.0;
                    for d in -3i32..=3 {
                        let (sx, sy) = if horizontal {
                            (x as i32 + d, y as i32)
                        } else {
                            (x as i32, y as i32 + d)
                        };
                        if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                            let p = copy[sy as usize * w + sx as usize];
                            sum[0] += p[0];
                            sum[1] += p[1];
                            sum[2] += p[2];
                            n += 1.0;
                        }
                    }
                    px[y * w + x] = [sum[0] / n, sum[1] / n, sum[2] / n];
                }
            }
        }
    }
    egui::ColorImage::new(
        [w, h],
        px.iter()
            .map(|p| Color32::from_rgb(p[0] as u8, p[1] as u8, p[2] as u8))
            .collect(),
    )
}

impl Gui {
    /// Call once per frame: opens the search on a quick double press of Shift.
    pub fn watch_shift(&mut self, ctx: &egui::Context) {
        let (now, shift, typed) = ctx.input(|i| {
            let typed = i.events.iter().any(|e| match e {
                egui::Event::Text(_) => true,
                // The Shift key itself is a key event on real keyboards.
                egui::Event::Key {
                    key, pressed: true, ..
                } => !matches!(
                    key,
                    Key::ShiftLeft
                        | Key::ShiftRight
                        | Key::AltLeft
                        | Key::AltRight
                        | Key::ControlLeft
                        | Key::ControlRight
                ),
                _ => false,
            });
            (
                i.time,
                i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt,
                typed,
            )
        });
        if typed {
            self.shift_at = None;
        }
        if shift && !self.shift_down {
            match self.shift_at {
                Some(t) if now - t < DOUBLE && self.spot.is_none() && self.dialog.is_none() => {
                    self.shift_at = None;
                    self.open_spotlight(ctx);
                }
                _ => self.shift_at = Some(now),
            }
        }
        self.shift_down = shift;
    }

    pub fn open_spotlight(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            let _ = tx.send(blur(&image));
            repaint.request_repaint();
        });
        let now = ctx.input(|i| i.time);
        self.spot = Some(Spot {
            query: String::new(),
            asked: String::new(),
            typed_at: Instant::now(),
            hits: Vec::new(),
            busy: false,
            selected: 0,
            opened: now,
            closing: None,
            blur_rx: rx,
            blur: None,
            blur_at: 0.0,
        });
    }

    pub fn spot_reply(&mut self, query: &str, result: &Value) {
        let Some(spot) = &mut self.spot else { return };
        if spot.query.trim() != query {
            return;
        }
        spot.busy = false;
        spot.selected = 0;
        spot.hits = result["hits"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|h| Hit {
                        repo: h["repo"].as_str().map(String::from),
                        path: h["path"].as_str().unwrap_or_default().to_string(),
                        line: h["line"].as_u64().unwrap_or(0) as usize,
                        text: h["text"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    fn open_hit(&mut self, hit: &Hit) {
        match &hit.repo {
            Some(repo) => self.goto_source(repo, &hit.path, hit.line.max(1), hit.line.max(1)),
            None => self.open(Doc::Note(hit.path.clone())),
        }
    }

    pub fn spotlight(&mut self, ctx: &egui::Context) {
        let Some(mut spot) = self.spot.take() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if spot.blur.is_none()
            && let Ok(img) = spot.blur_rx.try_recv()
        {
            spot.blur = Some(ctx.load_texture("spotlight-blur", img, egui::TextureOptions::LINEAR));
            spot.blur_at = now;
        }
        let shown = match spot.closing {
            Some(t) => 1.0 - ((now - t) / FADE).clamp(0.0, 1.0),
            None => ((now - spot.opened) / FADE).clamp(0.0, 1.0),
        };
        if spot.closing.is_some() && shown <= 0.0 {
            return;
        }
        let a = ease_in_out(shown as f32);
        if shown < 1.0 || spot.blur.is_none() && now - spot.opened < 1.0 {
            ctx.request_repaint();
        }
        // Search follows typing after a short pause.
        let q = spot.query.trim().to_string();
        if q != spot.asked && spot.typed_at.elapsed() > DEBOUNCE {
            spot.asked = q.clone();
            if q.chars().count() >= 2 {
                spot.busy = true;
                self.send(Request::Search(q.clone()), "search", json!({"query": q}));
            } else {
                spot.hits.clear();
                spot.busy = false;
            }
        } else if q != spot.asked {
            ctx.request_repaint_after(DEBOUNCE);
        }

        let mut open: Option<usize> = None;
        let mut close = spot.closing.is_some();
        if spot.closing.is_none() {
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    close = true;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) && !spot.hits.is_empty() {
                    spot.selected = (spot.selected + 1) % spot.hits.len();
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) && !spot.hits.is_empty() {
                    spot.selected = (spot.selected + spot.hits.len() - 1) % spot.hits.len();
                }
                if i.consume_key(Modifiers::NONE, Key::Enter) && spot.selected < spot.hits.len() {
                    open = Some(spot.selected);
                }
            });
        }

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("spotlight"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let backdrop = ui.allocate_rect(screen, Sense::click());
                let painter = ui.painter();
                if let Some(tex) = &spot.blur {
                    painter.image(
                        tex.id(),
                        screen,
                        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE.gamma_multiply(a),
                    );
                }
                painter.rect_filled(screen, 0.0, Color32::from_black_alpha((70.0 * a) as u8));
                let width = (screen.width() - 48.0).clamp(320.0, 680.0);
                let top = screen.top() + (screen.height() * 0.13).min(140.0) + (1.0 - a) * 14.0;
                let rect = egui::Rect::from_min_size(
                    pos2(screen.center().x - width / 2.0, top),
                    vec2(width, 10.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.set_opacity(a);
                    let frame = egui::Frame::new()
                        .fill(c::overlay())
                        .corner_radius(radius(24.0))
                        .stroke(egui::Stroke::new(1.0, c::outline_variant()))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 10],
                            blur: 40,
                            spread: 0,
                            color: Color32::from_black_alpha(110),
                        })
                        .inner_margin(egui::Margin::same(14));
                    let card = frame.show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        let field = widgets::text_field(
                            ui,
                            &mut spot.query,
                            "Search notes and code",
                            icons::SEARCH,
                            "spotlight-input",
                        );
                        if spot.closing.is_none() {
                            field.request_focus();
                        }
                        if field.changed() {
                            spot.typed_at = Instant::now();
                        }
                        ui.add_space(8.0);
                        if spot.hits.is_empty() {
                            let msg = if spot.query.trim().chars().count() < 2 {
                                "Type to search every note and every file of your repositories."
                            } else if spot.busy || spot.query.trim() != spot.asked {
                                "Searching…"
                            } else {
                                "Nothing found."
                            };
                            ui.add_space(4.0);
                            widgets::supporting(ui, msg);
                            ui.add_space(4.0);
                            return;
                        }
                        egui::ScrollArea::vertical()
                            .max_height((screen.height() * 0.6).min(460.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (i, hit) in spot.hits.iter().enumerate() {
                                    let name_only = hit.line == 0;
                                    let h = if name_only { 34.0 } else { 50.0 };
                                    let (r, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), h),
                                        Sense::click(),
                                    );
                                    let selected = i == spot.selected;
                                    if selected {
                                        ui.painter().rect_filled(
                                            r,
                                            radius(12.0),
                                            c::secondary_container(),
                                        );
                                        ui.scroll_to_rect(r, None);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            r,
                                            radius(12.0),
                                            c::on_surface().gamma_multiply(0.07),
                                        );
                                    }
                                    let fg = if selected {
                                        c::on_secondary_container()
                                    } else {
                                        c::on_surface()
                                    };
                                    let muted = if selected {
                                        c::on_secondary_container().gamma_multiply(0.8)
                                    } else {
                                        c::on_surface_variant()
                                    };
                                    let icon = if hit.repo.is_some() {
                                        icons::DATA_OBJECT
                                    } else {
                                        icons::DESCRIPTION
                                    };
                                    let y = if name_only {
                                        r.center().y
                                    } else {
                                        r.top() + 17.0
                                    };
                                    ui.painter().text(
                                        pos2(r.left() + 20.0, y),
                                        egui::Align2::CENTER_CENTER,
                                        icon,
                                        icon_font(false, 18.0),
                                        muted,
                                    );
                                    let title = match &hit.repo {
                                        Some(repo) if hit.line > 0 => {
                                            format!("{repo}:{}:{}", hit.path, hit.line)
                                        }
                                        Some(repo) => format!("{repo}:{}", hit.path),
                                        None if hit.line > 0 => {
                                            format!("{}:{}", hit.path, hit.line)
                                        }
                                        None => hit.path.clone(),
                                    };
                                    let mut job = egui::text::LayoutJob::simple_singleline(
                                        title,
                                        FontId::new(13.5, semibold()),
                                        fg,
                                    );
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(
                                        r.width() - 52.0,
                                    );
                                    let g = ui.painter().layout_job(job);
                                    ui.painter().galley(
                                        pos2(r.left() + 38.0, y - g.size().y / 2.0),
                                        g,
                                        fg,
                                    );
                                    if !name_only {
                                        let mut job = egui::text::LayoutJob::simple_singleline(
                                            hit.text.clone(),
                                            FontId::new(12.5, egui::FontFamily::Proportional),
                                            muted,
                                        );
                                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                                            r.width() - 52.0,
                                        );
                                        let g = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            pos2(r.left() + 38.0, r.top() + 29.0),
                                            g,
                                            muted,
                                        );
                                    }
                                    if resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        open = Some(i);
                                    }
                                }
                            });
                    });
                    // Clicks inside the card must not count as clicks on the backdrop.
                    if backdrop.clicked()
                        && ui
                            .input(|i| i.pointer.interact_pos())
                            .is_some_and(|p| !card.response.rect.contains(p))
                    {
                        close = true;
                    }
                });
            });
        if let Some(i) = open
            && let Some(hit) = spot.hits.get(i)
        {
            let hit = Hit {
                repo: hit.repo.clone(),
                path: hit.path.clone(),
                line: hit.line,
                text: String::new(),
            };
            self.open_hit(&hit);
            close = true;
        }
        if close && spot.closing.is_none() {
            spot.closing = Some(now);
        }
        self.spot = Some(spot);
    }
}
