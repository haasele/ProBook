//! Splash animation and first-run onboarding.
use crate::icons;
use crate::theme::{c, ease_in_out, ease_out, ease_spring, icon_font, lerp, mix, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Ui, pos2, vec2};

pub const SPLASH_SECS: f64 = 2.3;
const PAGES: usize = 4;

pub struct Onboarding {
    pub page: usize,
    prev: usize,
    started: f64,
    pub vault: String,
}

pub enum Outcome {
    Running,
    PickFolder,
    Finish,
}

impl Onboarding {
    pub fn new(vault: String) -> Self {
        Onboarding {
            page: 0,
            prev: 0,
            started: -10.0,
            vault,
        }
    }

    fn go(&mut self, to: usize, now: f64) {
        self.prev = self.page;
        self.page = to.min(PAGES - 1);
        self.started = now;
    }
}

/// Returns `true` when the splash is over.
pub fn splash(ui: &mut Ui, t: f64) -> bool {
    let rect = ui.max_rect();
    let p = ui.painter();
    p.rect_filled(rect, 0.0, c::surface());
    let t = t as f32;
    let center = rect.center() - vec2(0.0, 24.0);

    // Mark: a cookie that springs in, spins up and settles.
    let grow = ease_spring((t / 0.9).min(1.0));
    let settle = ease_out(((t - 0.2) / 1.4).clamp(0.0, 1.0));
    let rot = lerp(-0.9, 0.0, settle);
    let amp = lerp(0.0, 0.075, ease_out((t / 0.8).min(1.0)));
    let exit = ease_in_out(((t - 1.85) / 0.45).clamp(0.0, 1.0));
    let size = 78.0 * grow * (1.0 + 0.25 * exit);
    let fade = 1.0 - exit;
    widgets::blob(
        p,
        center,
        size,
        8.0,
        amp,
        rot,
        c::primary_container().gamma_multiply(fade),
    );
    // Inner glow ring that pulses once.
    let pulse = ((t - 0.7) / 0.9).clamp(0.0, 1.0);
    if pulse > 0.0 && pulse < 1.0 {
        p.circle_stroke(
            center,
            size * (0.9 + 0.7 * pulse),
            egui::Stroke::new(2.0, c::primary().gamma_multiply((1.0 - pulse) * 0.5)),
        );
    }
    let icon_in = ease_spring(((t - 0.35) / 0.7).clamp(0.0, 1.0));
    p.text(
        center,
        Align2::CENTER_CENTER,
        icons::AUTO_STORIES,
        icon_font(true, (62.0 * icon_in).max(1.0)),
        c::on_primary_container().gamma_multiply(fade),
    );

    // Wordmark rises in letter by letter.
    let word = "ProBook";
    let font = FontId::new(36.0, semibold());
    let total: f32 = word
        .chars()
        .map(|ch| {
            p.layout_no_wrap(ch.to_string(), font.clone(), c::on_surface())
                .size()
                .x
        })
        .sum();
    let mut x = center.x - total / 2.0;
    for (i, ch) in word.chars().enumerate() {
        let a = ease_out(((t - 0.8 - i as f32 * 0.05) / 0.45).clamp(0.0, 1.0));
        let g = p.layout_no_wrap(
            ch.to_string(),
            font.clone(),
            c::on_surface().gamma_multiply(a * fade),
        );
        let w = g.size().x;
        p.galley(
            pos2(x, center.y + 110.0 + (1.0 - a) * 18.0 - g.size().y / 2.0),
            g,
            Color32::WHITE,
        );
        x += w;
    }
    let tag = ease_out(((t - 1.3) / 0.5).clamp(0.0, 1.0));
    p.text(
        pos2(center.x, center.y + 150.0),
        Align2::CENTER_CENTER,
        "Notes that quote your code",
        FontId::new(15.0, egui::FontFamily::Proportional),
        c::on_surface_variant().gamma_multiply(tag * fade),
    );
    ui.ctx().request_repaint();
    let skip = ui.input(|i| {
        i.pointer.any_click() || i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter)
    });
    t as f64 >= SPLASH_SECS || (skip && t > 0.4)
}

struct Page {
    title: &'static str,
    body: &'static str,
}

const COPY: [Page; PAGES] = [
    Page {
        title: "Notes that quote your code",
        body: "ProBook is a Markdown notebook. Write about your software and pull the real code into the page, always at its latest state.",
    },
    Page {
        title: "Cite a function, not a copy",
        body: "Pick a symbol in the sidebar or write ![[shop:prices.py::discount]]. Pin it to a tag or commit when a note must stay exact.",
    },
    Page {
        title: "See when code moves on",
        body: "A banner appears when a quoted function changes. Review its history, run code blocks, then sync everything through Git.",
    },
    Page {
        title: "Choose your notebook folder",
        body: "A notebook always belongs to a Git repository. Pick a project repository and the notebook lives in its .probook folder, shared through Git. Pick any other folder and ProBook keeps a local notebook there.",
    },
];

/// Draws the onboarding flow and reports what the user asked for.
pub fn onboarding(ui: &mut Ui, s: &mut Onboarding, now: f64, picking: bool) -> Outcome {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, c::surface());
    let mut outcome = Outcome::Running;

    // Page transition: slide + fade between prev and page.
    let p = ease_out(((now - s.started) / 0.55) as f32);
    let pos = lerp(s.prev as f32, s.page as f32, p);
    if p < 1.0 {
        ui.ctx().request_repaint();
    }
    let stage = Rect::from_min_max(
        rect.min + vec2(0.0, 24.0),
        pos2(rect.max.x, rect.max.y - 120.0),
    );
    let col_w = 560.0_f32.min(rect.width() - 48.0);
    for i in 0..PAGES {
        let d = i as f32 - pos;
        if d.abs() >= 1.0 {
            continue;
        }
        let alpha = 1.0 - d.abs();
        let top = stage.min.y + (stage.height() - 500.0).max(0.0) * 0.4;
        let col = Rect::from_min_size(
            pos2(stage.center().x - col_w / 2.0 + d * 140.0, top),
            vec2(col_w, 500.0_f32.min(stage.height())),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        child.set_opacity(alpha * alpha);
        if page(&mut child, i, s, now, picking) {
            outcome = Outcome::PickFolder;
        }
    }

    // Bottom bar: skip, page dots, next.
    let bar = Rect::from_min_max(
        pos2(rect.min.x + 32.0, rect.max.y - 96.0),
        pos2(rect.max.x - 32.0, rect.max.y - 32.0),
    );
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let last = s.page == PAGES - 1;
    bar_ui.allocate_ui(vec2(160.0, 48.0), |ui| {
        if !last && widgets::button(ui, "Skip", None, Kind::Text).clicked() {
            s.go(PAGES - 1, now);
        }
        if s.page > 0
            && last
            && widgets::button(ui, "Back", Some(icons::ARROW_BACK), Kind::Text).clicked()
        {
            s.go(s.page - 1, now);
        }
    });
    // Dots: the active one stretches into a pill.
    let dots_w = 28.0 + 8.0 * PAGES as f32 + 8.0 * (PAGES as f32 - 1.0) - 8.0;
    let dots = Rect::from_center_size(pos2(bar.center().x, bar.center().y), vec2(dots_w, 12.0));
    let mut x = dots.left();
    for i in 0..PAGES {
        let on = (1.0 - (i as f32 - pos).abs()).clamp(0.0, 1.0);
        let w = lerp(8.0, 28.0, on);
        let r = Rect::from_min_size(pos2(x, dots.center().y - 4.0), vec2(w, 8.0));
        ui.painter()
            .rect_filled(r, radius(4.0), mix(c::outline_variant(), c::primary(), on));
        x += w + 8.0;
    }
    let next_rect = Rect::from_min_max(pos2(bar.max.x - 220.0, bar.min.y), bar.max);
    let mut next_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(next_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let (label, icon) = if last {
        ("Open notebook", icons::CHECK)
    } else {
        ("Next", icons::ARROW_FORWARD)
    };
    if widgets::button(&mut next_ui, label, Some(icon), Kind::Filled).clicked() {
        if last {
            outcome = Outcome::Finish;
        } else {
            s.go(s.page + 1, now);
        }
    }
    let keys = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowRight),
            i.key_pressed(egui::Key::ArrowLeft),
        )
    });
    if keys.0 && !last {
        s.go(s.page + 1, now);
    }
    if keys.1 && s.page > 0 {
        s.go(s.page - 1, now);
    }
    outcome
}

/// Returns true when the folder picker was requested.
fn page(ui: &mut Ui, i: usize, s: &mut Onboarding, now: f64, picking: bool) -> bool {
    let copy = &COPY[i];
    let mut pick = false;
    ui.add_space(8.0);
    let (art, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
    illustration(ui, i, art, now, s.page == i);
    ui.add_space(20.0);
    ui.label(RichText::new(copy.title).font(FontId::new(30.0, semibold())));
    ui.add_space(10.0);
    ui.scope(|ui| {
        ui.set_max_width(480.0);
        ui.label(
            RichText::new(copy.body)
                .size(16.0)
                .color(c::on_surface_variant()),
        );
    });
    if i == PAGES - 1 {
        ui.add_space(22.0);
        widgets::card(c::container_high(), 20.0, 14).show(ui, |ui| {
            ui.set_width(440.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 20.0, c::secondary_container());
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    icons::FOLDER,
                    icon_font(true, 22.0),
                    c::on_secondary_container(),
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Notebook folder")
                            .size(12.5)
                            .color(c::on_surface_variant()),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&s.vault).font(FontId::new(14.0, semibold())),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!picking, |ui| {
                        if widgets::button(ui, "Choose…", Some(icons::FOLDER_OPEN), Kind::Tonal)
                            .clicked()
                        {
                            pick = true;
                        }
                    });
                });
            });
        });
    }
    pick
}

/// One illustration per page, drawn with the painter so it animates with the page.
fn illustration(ui: &Ui, i: usize, rect: Rect, now: f64, active: bool) {
    let p = ui.painter();
    let c0 = rect.center();
    let t = now as f32;
    let breathe = if active { (t * 0.9).sin() * 0.012 } else { 0.0 };
    match i {
        0 => {
            widgets::blob(
                p,
                c0,
                92.0,
                8.0,
                0.075 + breathe,
                t * 0.12,
                c::primary_container(),
            );
            widgets::blob(
                p,
                c0 + vec2(-118.0, 52.0),
                26.0,
                6.0,
                0.1,
                -t * 0.2,
                c::tertiary_container(),
            );
            widgets::blob(
                p,
                c0 + vec2(124.0, -58.0),
                18.0,
                5.0,
                0.12,
                t * 0.25,
                c::secondary_container(),
            );
            p.text(
                c0,
                Align2::CENTER_CENTER,
                icons::AUTO_STORIES,
                icon_font(true, 78.0),
                c::on_primary_container(),
            );
        }
        1 => mock_note(p, rect, now, true),
        2 => mock_note(p, rect, now, false),
        _ => {
            widgets::blob(
                p,
                c0,
                84.0,
                10.0,
                0.05 + breathe,
                -t * 0.1,
                c::secondary_container(),
            );
            p.text(
                c0,
                Align2::CENTER_CENTER,
                icons::FOLDER_OPEN,
                icon_font(true, 72.0),
                c::on_secondary_container(),
            );
        }
    }
}

/// A miniature note with a quoted code card; page 3 shows the "code changed" state.
fn mock_note(p: &egui::Painter, rect: Rect, now: f64, plain: bool) {
    let card = Rect::from_center_size(rect.center(), vec2(360.0, 190.0));
    p.rect_filled(card, radius(24.0), c::container_low());
    let line = |y: f32, w: f32, col: Color32| {
        p.rect_filled(
            Rect::from_min_size(card.min + vec2(24.0, y), vec2(w, 8.0)),
            radius(4.0),
            col,
        );
    };
    line(24.0, 150.0, c::on_surface().gamma_multiply(0.75));
    line(42.0, 250.0, c::outline_variant());
    let code = Rect::from_min_size(card.min + vec2(16.0, 66.0), vec2(328.0, 108.0));
    p.rect_filled(code, radius(16.0), c::container_highest());
    let head = if plain {
        "prices.py · discount"
    } else {
        "prices.py · discount  (changed)"
    };
    p.text(
        code.min + vec2(14.0, 16.0),
        Align2::LEFT_CENTER,
        head,
        FontId::new(12.5, semibold()),
        if plain { c::primary() } else { c::warn() },
    );
    let n = ((now as f32 * 2.4) as usize % 40).min(8);
    let rows: [(f32, f32, Color32); 4] = [
        (120.0, 0.0, c::tertiary()),
        (210.0, 16.0, c::on_surface_variant()),
        (170.0, 16.0, c::primary()),
        (90.0, 0.0, c::tertiary()),
    ];
    for (k, (w, ind, col)) in rows.iter().enumerate() {
        let shown = if plain {
            ((n as f32 * 0.7 + 3.0) as usize).min(8) >= k + 2 || n >= 8
        } else {
            true
        };
        let a = if shown { 1.0 } else { 0.0 };
        p.rect_filled(
            Rect::from_min_size(
                code.min + vec2(14.0 + ind, 34.0 + k as f32 * 15.0),
                vec2(*w, 7.0),
            ),
            radius(3.5),
            col.gamma_multiply(0.85 * a),
        );
    }
    if !plain {
        let tag = Rect::from_min_size(card.right_top() + vec2(-120.0, -14.0), vec2(104.0, 30.0));
        let pulse = 0.85 + 0.15 * (now as f32 * 3.0).sin();
        p.rect_filled(tag, radius(15.0), c::warn_container().gamma_multiply(pulse));
        p.text(
            tag.center() - vec2(8.0, 0.0),
            Align2::CENTER_CENTER,
            "Review",
            FontId::new(12.5, semibold()),
            c::warn(),
        );
        p.text(
            tag.right_center() - vec2(16.0, 0.0),
            Align2::CENTER_CENTER,
            icons::WARNING,
            icon_font(true, 15.0),
            c::warn(),
        );
    }
}
