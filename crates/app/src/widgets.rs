//! Material 3 Expressive building blocks: buttons that change shape when pressed,
//! sliding segmented control, pill navigation rows, text fields, chips and snackbar.
use crate::theme::{self, c, ease_out, icon_font, lerp, mix, radius, semibold, shape};
use eframe::egui::{
    self, Align2, Color32, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Primary action.
    Filled,
    /// Secondary action.
    Tonal,
    /// Medium emphasis.
    Outlined,
    /// Lowest emphasis, no container.
    Text,
    /// Icon button without container.
    Standard,
}

impl Kind {
    fn colors(self, selected: bool) -> (Color32, Color32) {
        match (self, selected) {
            (Kind::Filled, false) => (c::primary(), c::on_primary()),
            (Kind::Filled, true) => (c::primary_container(), c::on_primary_container()),
            (Kind::Tonal, false) => (c::secondary_container(), c::on_secondary_container()),
            (Kind::Tonal, true) => (c::primary(), c::on_primary()),
            (Kind::Standard, _) => (Color32::TRANSPARENT, c::on_surface_variant()),
            (Kind::Outlined, _) | (Kind::Text, false) => (Color32::TRANSPARENT, c::primary()),
            (Kind::Text, true) => (c::secondary_container(), c::on_secondary_container()),
        }
    }
}

/// Hover/pressed state layers (8% / 12%) plus a keyboard focus ring.
fn state_layer(painter: &Painter, rect: Rect, r: &Response, fg: Color32, corner: f32, hover: f32) {
    let alpha = hover * 0.08
        + if r.is_pointer_button_down_on() {
            0.06
        } else {
            0.0
        };
    if alpha > 0.0 {
        painter.rect_filled(rect, radius(corner), fg.gamma_multiply(alpha));
    }
    if r.has_focus() {
        painter.rect_stroke(
            rect.expand(3.0),
            radius(corner + 3.0),
            Stroke::new(2.0, c::primary()),
            StrokeKind::Middle,
        );
    }
}

fn press_anim(ui: &Ui, r: &Response) -> (f32, f32) {
    let hover =
        ui.ctx()
            .animate_bool_with_time(r.id.with("hover"), r.hovered() || r.has_focus(), 0.12);
    let press = ui.ctx().animate_bool_with_time_and_easing(
        r.id.with("press"),
        r.is_pointer_button_down_on(),
        0.16,
        ease_out,
    );
    (hover, press)
}

fn describe(r: &Response, label: &str, enabled: bool) {
    let label = label.to_string();
    r.widget_info(move || WidgetInfo::labeled(Role::Button, enabled, &label));
}

pub fn paint_icon(
    painter: &Painter,
    center: Pos2,
    icon: char,
    size: f32,
    color: Color32,
    filled: bool,
) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        icon_font(filled, size),
        color,
    );
}

pub fn icon_button(ui: &mut Ui, icon: char, tip: &str, kind: Kind) -> Response {
    icon_toggle(ui, icon, tip, kind, false, None)
}

/// 40 dp icon button. Idle it is a circle; pressed or selected it morphs to a rounded square.
pub fn icon_toggle(
    ui: &mut Ui,
    icon: char,
    tip: &str,
    kind: Kind,
    selected: bool,
    badge: Option<u64>,
) -> Response {
    icon_toggle_sized(ui, icon, tip, kind, selected, badge, 40.0)
}

/// Compact 32 dp icon button for toolbars.
pub fn icon_button_sm(ui: &mut Ui, icon: char, tip: &str, kind: Kind) -> Response {
    icon_toggle_sized(ui, icon, tip, kind, false, None, 32.0)
}

pub fn icon_toggle_sized(
    ui: &mut Ui,
    icon: char,
    tip: &str,
    kind: Kind,
    selected: bool,
    badge: Option<u64>,
    size: f32,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let r = r.on_hover_text(tip);
    describe(&r, tip, true);
    if ui.is_rect_visible(rect) {
        let sel = ui
            .ctx()
            .animate_bool_with_time(r.id.with("sel"), selected, 0.25);
        let (hover, press) = press_anim(ui, &r);
        let (bg, fg) = match kind {
            Kind::Filled | Kind::Tonal => {
                let (b0, f0) = kind.colors(false);
                let (b1, f1) = kind.colors(true);
                (mix(b0, b1, sel), mix(f0, f1, sel))
            }
            _ => (
                mix(Color32::TRANSPARENT, c::secondary_container(), sel),
                mix(c::on_surface_variant(), c::on_secondary_container(), sel),
            ),
        };
        let corner = lerp(
            lerp(size / 2.0, (size * 0.3).max(shape::SM as f32), sel),
            shape::SM as f32,
            press,
        );
        let painter = ui.painter();
        painter.rect_filled(rect, radius(corner), bg);
        state_layer(painter, rect, &r, fg, corner, hover);
        let scale = 1.0 - 0.08 * press;
        paint_icon(
            painter,
            rect.center(),
            icon,
            size * 0.6 * scale,
            fg,
            selected,
        );
        if let Some(n) = badge.filter(|n| *n > 0) {
            let text = if n > 99 {
                "99+".to_string()
            } else {
                n.to_string()
            };
            let galley = painter.layout_no_wrap(
                text,
                FontId::new(10.5, semibold()),
                c::on_error_container(),
            );
            let size = vec2((galley.size().x + 8.0).max(16.0), 16.0);
            let b = Rect::from_min_size(pos2(rect.right() - size.x + 2.0, rect.top() - 1.0), size);
            painter.rect_filled(b, radius(8.0), c::error_container());
            painter.galley(
                b.center() - galley.size() / 2.0,
                galley,
                c::on_error_container(),
            );
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pill button with optional leading icon.
pub fn button(ui: &mut Ui, label: &str, icon: Option<char>, kind: Kind) -> Response {
    pill(ui, label, icon, kind, 40.0, false)
}

fn pill(
    ui: &mut Ui,
    label: &str,
    icon: Option<char>,
    kind: Kind,
    height: f32,
    fab: bool,
) -> Response {
    let (bg, fg) = if fab {
        (c::primary_container(), c::on_primary_container())
    } else {
        kind.colors(false)
    };
    let font = FontId::new(if fab { 16.0 } else { 14.0 }, semibold());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let pad = if icon.is_some() { 16.0 } else { 24.0 };
    let icon_w = if icon.is_some() { 26.0 } else { 0.0 };
    let size = vec2(pad * 2.0 + icon_w + galley.size().x, height);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    describe(&r, label, true);
    if ui.is_rect_visible(rect) {
        let (hover, press) = press_anim(ui, &r);
        let rest = if fab { 18.0 } else { height / 2.0 };
        let corner = lerp(rest, if fab { 12.0 } else { shape::MD as f32 }, press);
        let painter = ui.painter();
        painter.rect_filled(rect, radius(corner), bg);
        if kind == Kind::Outlined && !fab {
            painter.rect_stroke(
                rect,
                radius(corner),
                Stroke::new(1.0, c::outline()),
                StrokeKind::Inside,
            );
        }
        state_layer(painter, rect, &r, fg, corner, hover);
        let mut x = rect.left() + pad;
        if let Some(i) = icon {
            paint_icon(
                painter,
                pos2(x + 9.0, rect.center().y),
                i,
                if fab { 24.0 } else { 18.0 },
                fg,
                false,
            );
            x += icon_w;
        }
        painter.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Navigation drawer item: full-width pill that fills when selected.
pub fn nav_row(
    ui: &mut Ui,
    icon: char,
    label: &str,
    selected: bool,
    trailing: Option<&str>,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    describe(&r, label, true);
    if ui.is_rect_visible(rect) {
        let sel = ui
            .ctx()
            .animate_bool_with_time(r.id.with("sel"), selected, 0.22);
        let (hover, press) = press_anim(ui, &r);
        let fg = mix(c::on_surface_variant(), c::on_secondary_container(), sel);
        let corner = lerp(22.0, 14.0, press);
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            radius(corner),
            mix(Color32::TRANSPARENT, c::secondary_container(), sel),
        );
        state_layer(painter, rect, &r, fg, corner, hover);
        paint_icon(
            painter,
            pos2(rect.left() + 28.0, rect.center().y),
            icon,
            22.0,
            fg,
            selected,
        );
        let font = FontId::new(
            14.5,
            if selected {
                semibold()
            } else {
                egui::FontFamily::Proportional
            },
        );
        let max = rect.width() - 56.0 - if trailing.is_some() { 40.0 } else { 16.0 };
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, fg);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max);
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
        if let Some(t) = trailing {
            painter.text(
                pos2(rect.right() - 16.0, rect.center().y),
                Align2::RIGHT_CENTER,
                t,
                FontId::new(12.5, semibold()),
                fg,
            );
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// "Line 3" or "Lines 3–9".
pub fn lines_label(start: u64, end: Option<u64>) -> String {
    match end {
        Some(end) if end != start => format!("Lines {start}–{end}"),
        _ => format!("Line {start}"),
    }
}

/// On/off switch for settings that apply at once.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(48.0, 28.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let state = *on;
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, state, label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(r.id.with("on"), *on, 0.16);
        let (hover, _) = press_anim(ui, &r);
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            radius(14.0),
            mix(c::container_highest(), c::primary(), t),
        );
        painter.rect_stroke(
            rect,
            radius(14.0),
            Stroke::new(1.5, mix(c::outline(), c::primary(), t)),
            StrokeKind::Inside,
        );
        let knob = mix(c::outline(), c::on_primary(), t);
        painter.circle_filled(
            pos2(
                lerp(rect.left() + 14.0, rect.right() - 14.0, t),
                rect.center().y,
            ),
            lerp(7.0, 10.0, t),
            knob,
        );
        state_layer(painter, rect, &r, c::on_surface(), 14.0, hover);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small static label pill, e.g. "Lines 3–9" or "pinned v1.0".
pub fn chip(ui: &mut Ui, icon: Option<char>, label: &str, bg: Color32, fg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(12.5, semibold()), fg);
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let (rect, r) =
        ui.allocate_exact_size(vec2(galley.size().x + 20.0 + lead, 26.0), Sense::hover());
    ui.painter().rect_filled(rect, radius(13.0), bg);
    let mut x = rect.left() + 10.0;
    if let Some(i) = icon {
        paint_icon(
            ui.painter(),
            pos2(x + 7.0, rect.center().y),
            i,
            15.0,
            fg,
            false,
        );
        x += lead;
    }
    ui.painter()
        .galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    r
}

/// Filled text field with a leading icon; the outline animates in on focus.
pub fn text_field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    icon: char,
    id_salt: &str,
) -> Response {
    let id = Id::unique(("field", id_salt));
    let focused = ui.memory(|m| m.has_focus(id));
    let f = ui.ctx().animate_bool_with_time(id.with("f"), focused, 0.15);
    let frame = egui::Frame::new()
        .fill(c::container_highest())
        .corner_radius(radius(lerp(28.0, 16.0, f)))
        .stroke(Stroke::new(
            1.0 + f,
            mix(Color32::TRANSPARENT, c::primary(), f),
        ))
        .inner_margin(egui::Margin::symmetric(16, 4));
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(24.0, 40.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    ir.center(),
                    icon,
                    22.0,
                    mix(c::on_surface_variant(), c::primary(), f),
                    false,
                );
                ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .margin(vec2(4.0, 0.0))
                        .min_size(vec2(0.0, 40.0))
                        .align(egui::Align2::LEFT_CENTER),
                )
            })
            .inner
        })
        .inner
}

/// Rounded surface container for content groups.
pub fn card(fill: Color32, corner: f32, margin: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(radius(corner))
        .inner_margin(egui::Margin::same(margin))
}

/// Star-shaped blob ("cookie") built as a triangle fan; used for splash and illustrations.
pub fn blob(
    painter: &Painter,
    center: Pos2,
    size: f32,
    lobes: f32,
    amplitude: f32,
    rotation: f32,
    color: Color32,
) {
    let steps = 96;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=steps {
        let a = i as f32 / steps as f32 * std::f32::consts::TAU;
        let r = size * (1.0 + amplitude * (lobes * a + rotation * lobes).cos());
        mesh.colored_vertex(center + vec2(a.cos(), a.sin()) * r, color);
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Snackbar that slides up from the bottom edge.
pub fn snackbar(ctx: &egui::Context, id: Id, text: &str, visible: bool) {
    let a = ctx.animate_bool_with_time_and_easing(id.with("a"), visible, 0.35, theme::ease_spring);
    if a <= 0.001 {
        return;
    }
    egui::Area::new(id)
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -20.0 + (1.0 - a) * 60.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(a.clamp(0.0, 1.0));
            egui::Frame::new()
                .fill(c::inverse_surface())
                .corner_radius(radius(14.0))
                .inner_margin(egui::Margin::symmetric(20, 14))
                .shadow(egui::Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: Color32::from_black_alpha(90),
                })
                .show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).color(c::inverse_on_surface()))
                            .truncate(),
                    );
                });
        });
}

/// Dialog title row: icon in a tonal circle, then the headline.
pub fn dialog_title(ui: &mut Ui, icon: char, title: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 22.0, c::primary_container());
        paint_icon(
            ui.painter(),
            rect.center(),
            icon,
            24.0,
            c::on_primary_container(),
            true,
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).font(FontId::new(22.0, semibold())));
    });
    ui.add_space(8.0);
}

/// Right-aligned dialog actions.
pub fn dialog_actions(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    // A fixed height: otherwise the row takes all the room an earlier, taller state of the dialog left.
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| add(ui),
    );
}

pub fn supporting(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(13.0)
            .color(c::on_surface_variant()),
    );
}

/// Centers a row of widgets horizontally (width measured on the previous frame).
pub fn center_row(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    let key = Id::unique(("center_row", id));
    let known = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    let avail = ui.available_width();
    let r = ui.horizontal(|ui| {
        ui.add_space(((avail - known) / 2.0).max(0.0));
        let start = ui.cursor().left();
        add(ui);
        ui.cursor().left() - start
    });
    ui.ctx().data_mut(|d| d.insert_temp(key, r.inner));
    ui.ctx().request_repaint();
}

/// Icon-only segmented control (tooltips carry the labels).
pub fn segmented_icons<T: Copy + PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    items: &[(T, char, &str)],
    salt: impl std::hash::Hash + std::fmt::Debug,
) {
    let id = ui.scope_id().with(("seg-icons", salt));
    let w = 40.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w * items.len() as f32, 36.0), Sense::hover());
    let index = items.iter().position(|(v, ..)| v == value).unwrap_or(0);
    let slide = ui.ctx().animate_value_with_time(id, index as f32, 0.25);
    ui.painter()
        .rect_filled(rect, radius(18.0), c::container_high());
    let pill = Rect::from_min_size(
        pos2(rect.left() + slide * w + 3.0, rect.top() + 3.0),
        vec2(w - 6.0, 30.0),
    );
    ui.painter()
        .rect_filled(pill, radius(15.0), c::secondary_container());
    for (i, (v, icon, tip)) in items.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, 36.0));
        let r = ui
            .interact(seg, id.with(i), Sense::click())
            .on_hover_text(*tip);
        describe(&r, tip, true);
        let on = (1.0 - (slide - i as f32).abs()).clamp(0.0, 1.0);
        let hover = ui
            .ctx()
            .animate_bool_with_time(id.with(("h", i)), r.hovered(), 0.12);
        let fg = mix(c::on_surface_variant(), c::on_secondary_container(), on);
        if hover > 0.0 && on < 1.0 {
            ui.painter().rect_filled(
                seg.shrink(3.0),
                radius(15.0),
                fg.gamma_multiply(0.08 * hover),
            );
        }
        paint_icon(ui.painter(), seg.center(), *icon, 20.0, fg, on > 0.5);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *value = *v;
        }
    }
}

/// Compact explorer row. `icon` is a Lucide glyph with its color.
pub fn tree_row_icon(
    ui: &mut Ui,
    depth: usize,
    chevron: Option<bool>,
    label: &str,
    selected: bool,
    strong: bool,
    icon: Option<(char, Color32)>,
) -> Response {
    let (rect, r) =
        ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click_and_drag());
    describe(&r, label, true);
    if ui.is_rect_visible(rect) {
        let sel = ui
            .ctx()
            .animate_bool_with_time(r.id.with("sel"), selected, 0.2);
        let hover = ui
            .ctx()
            .animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.1);
        let fg = mix(
            if strong {
                c::on_surface()
            } else {
                c::on_surface_variant()
            },
            c::on_secondary_container(),
            sel,
        );
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            radius(8.0),
            mix(Color32::TRANSPARENT, c::secondary_container(), sel),
        );
        if hover > 0.0 && sel < 1.0 {
            painter.rect_filled(
                rect,
                radius(8.0),
                c::on_surface().gamma_multiply(0.06 * hover),
            );
        }
        let x = rect.left() + 4.0 + depth as f32 * 14.0;
        if let Some(open) = chevron {
            paint_icon(
                painter,
                pos2(x + 8.0, rect.center().y),
                if open {
                    crate::icons::EXPAND_MORE
                } else {
                    crate::icons::CHEVRON_RIGHT
                },
                16.0,
                c::outline(),
                false,
            );
        }
        let mut text_x = x + 20.0;
        if let Some((glyph, color)) = icon {
            painter.text(
                pos2(text_x + 7.0, rect.center().y),
                Align2::CENTER_CENTER,
                glyph,
                crate::lucide::font(15.0),
                color,
            );
            text_x += 20.0;
        }
        let font = FontId::new(
            13.0,
            if strong || selected {
                semibold()
            } else {
                egui::FontFamily::Proportional
            },
        );
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, fg);
        job.wrap =
            egui::text::TextWrapping::truncate_at_width((rect.right() - text_x - 8.0).max(20.0));
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(text_x, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Extras of a file-system row: git state on the right and a tinted name.
#[derive(Default, Clone, Copy)]
pub struct RowGit {
    pub letter: Option<(char, Color32)>,
    pub name_color: Option<Color32>,
    /// A folder that contains changes.
    pub dot: Option<Color32>,
}

/// Small VS Code style row (24 dp): chevron, tinted icon, name, git letter or dot at the right edge.
#[allow(clippy::too_many_arguments)]
pub fn fs_row(
    ui: &mut Ui,
    depth: usize,
    chevron: Option<bool>,
    label: &str,
    selected: bool,
    icon: (char, Color32),
    git: RowGit,
) -> Response {
    let (rect, r) =
        ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
    describe(&r, label, true);
    if ui.is_rect_visible(rect) {
        let sel = ui
            .ctx()
            .animate_bool_with_time(r.id.with("sel"), selected, 0.15);
        let hover = ui
            .ctx()
            .animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.1);
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            radius(6.0),
            mix(Color32::TRANSPARENT, c::secondary_container(), sel),
        );
        if hover > 0.0 && sel < 1.0 {
            painter.rect_filled(
                rect,
                radius(6.0),
                c::on_surface().gamma_multiply(0.06 * hover),
            );
        }
        let x = rect.left() + 4.0 + depth as f32 * 12.0;
        if let Some(open) = chevron {
            paint_icon(
                painter,
                pos2(x + 7.0, rect.center().y),
                if open {
                    crate::icons::EXPAND_MORE
                } else {
                    crate::icons::CHEVRON_RIGHT
                },
                15.0,
                c::outline(),
                false,
            );
        }
        painter.text(
            pos2(x + 24.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon.0,
            crate::lucide::font(14.0),
            icon.1,
        );
        let fg = git
            .name_color
            .unwrap_or_else(|| mix(c::on_surface(), c::on_secondary_container(), sel));
        let right_pad = if git.letter.is_some() || git.dot.is_some() {
            26.0
        } else {
            8.0
        };
        let mut job = egui::text::LayoutJob::simple_singleline(
            label.to_string(),
            FontId::new(13.0, egui::FontFamily::Proportional),
            fg,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(
            (rect.right() - x - 40.0 - right_pad).max(20.0),
        );
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(x + 38.0, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
        if let Some((letter, color)) = git.letter {
            painter.text(
                pos2(rect.right() - 14.0, rect.center().y),
                Align2::CENTER_CENTER,
                letter,
                FontId::new(11.5, semibold()),
                color,
            );
        } else if let Some(color) = git.dot {
            painter.circle_filled(pos2(rect.right() - 14.0, rect.center().y), 3.0, color);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Item inside a context or popup menu.
pub fn menu_item(ui: &mut Ui, icon: char, label: &str, danger: bool) -> Response {
    menu_entry(ui, icon, label, "", danger, Ok(()))
}

/// Item of a choice, with a check mark on the current one.
pub fn menu_choice(ui: &mut Ui, icon: char, label: &str, current: bool) -> Response {
    menu_entry(
        ui,
        icon,
        label,
        if current { "✓" } else { "" },
        false,
        Ok(()),
    )
}

/// Menu row with its shortcut on the right. `state` is `Err(reason)` when it can't be used now.
pub fn menu_row(
    ui: &mut Ui,
    icon: char,
    label: &str,
    keys: &str,
    state: Result<(), &str>,
) -> Response {
    menu_entry(ui, icon, label, keys, false, state)
}

/// Width of every menu; the code menu is wider because its rows show shortcuts.
pub const MENU: f32 = 240.0;
pub const MENU_WIDE: f32 = 330.0;
/// Height of a menu row, and how much it lights up under the pointer.
pub const MENU_ROW: f32 = 30.0;
pub const MENU_HOVER: f32 = 0.10;

/// First call in every menu: rows fill this width, so they are all equally wide.
// Cited in [[Development/Window]]
pub fn menu(ui: &mut Ui, width: f32) {
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 2.0;
}

const MENU_FONT: f32 = 13.5;

fn menu_entry(
    ui: &mut Ui,
    icon: char,
    label: &str,
    keys: &str,
    danger: bool,
    state: Result<(), &str>,
) -> Response {
    let on = state.is_ok();
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), MENU_ROW),
        if on { Sense::click() } else { Sense::hover() },
    );
    describe(&r, label, on);
    let hover = ui
        .ctx()
        .animate_bool_with_time(r.id.with("hover"), on && r.hovered(), 0.1);
    let (fg, icon_fg) = match (on, danger) {
        (false, _) => (c::outline(), c::outline()),
        (_, true) => (c::error(), c::error()),
        _ => (c::on_surface(), c::on_surface_variant()),
    };
    let painter = ui.painter();
    if hover > 0.0 {
        painter.rect_filled(rect, radius(10.0), fg.gamma_multiply(MENU_HOVER * hover));
    }
    paint_icon(
        painter,
        pos2(rect.left() + 20.0, rect.center().y),
        icon,
        18.0,
        icon_fg,
        false,
    );
    let mut end = rect.right() - 12.0;
    if !keys.is_empty() {
        end = painter
            .text(
                pos2(rect.right() - 12.0, rect.center().y),
                Align2::RIGHT_CENTER,
                keys,
                FontId::new(12.0, egui::FontFamily::Proportional),
                c::outline(),
            )
            .left()
            - 10.0;
    }
    // Long names (paths, branches) end in "…" instead of running out of the menu.
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_string(),
        FontId::new(MENU_FONT, egui::FontFamily::Proportional),
        fg,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((end - rect.left() - 40.0).max(20.0));
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    match state {
        Ok(()) => r.on_hover_cursor(egui::CursorIcon::PointingHand),
        Err(why) => r.on_hover_text(why),
    }
}

/// Menu row that opens a submenu to its right.
pub fn submenu_item(ui: &mut Ui, icon: char, label: &str, content: impl FnOnce(&mut Ui)) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), MENU_ROW), Sense::click());
    describe(&r, label, true);
    let open = r.hovered()
        || egui::Popup::is_id_open(
            ui.ctx(),
            egui::containers::menu::SubMenu::id_from_widget_id(r.id),
        );
    let painter = ui.painter();
    if open {
        painter.rect_filled(
            rect,
            radius(10.0),
            c::on_surface().gamma_multiply(MENU_HOVER),
        );
    }
    paint_icon(
        painter,
        pos2(rect.left() + 20.0, rect.center().y),
        icon,
        18.0,
        c::on_surface_variant(),
        false,
    );
    painter.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(MENU_FONT, egui::FontFamily::Proportional),
        c::on_surface(),
    );
    paint_icon(
        painter,
        pos2(rect.right() - 18.0, rect.center().y),
        crate::icons::CHEVRON_RIGHT,
        20.0,
        c::on_surface_variant(),
        false,
    );
    egui::containers::menu::SubMenu::new().show(ui, &r, |ui| {
        menu(ui, MENU);
        content(ui);
    });
}

/// Wide outlined action with a shortcut hint, used on the new-tab page.
pub fn wide_action(ui: &mut Ui, icon: char, label: &str, hint: Option<&str>) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(250.0, 44.0), Sense::click());
    describe(&r, label, true);
    let (hover, press) = press_anim(ui, &r);
    let corner = lerp(22.0, shape::MD as f32, press);
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        radius(corner),
        Stroke::new(1.0, c::outline_variant()),
        StrokeKind::Inside,
    );
    state_layer(painter, rect, &r, c::on_surface(), corner, hover);
    paint_icon(
        painter,
        pos2(rect.left() + 28.0, rect.center().y),
        icon,
        20.0,
        c::on_surface_variant(),
        false,
    );
    painter.text(
        pos2(rect.left() + 52.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(14.5, egui::FontFamily::Proportional),
        c::on_surface(),
    );
    if let Some(h) = hint {
        let g = painter.layout_no_wrap(
            h.to_string(),
            FontId::new(12.0, semibold()),
            c::on_surface_variant(),
        );
        let b = Rect::from_center_size(
            pos2(
                rect.right() - 20.0 - g.size().x / 2.0 - 6.0,
                rect.center().y,
            ),
            vec2(g.size().x + 14.0, 24.0),
        );
        painter.rect_filled(b, radius(8.0), c::container_highest());
        painter.galley(b.center() - g.size() / 2.0, g, c::on_surface_variant());
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Selectable pill for small option sets (theme, accent …).
pub fn chip_toggle(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let (bg, fg) = if selected {
        (c::secondary_container(), c::on_secondary_container())
    } else {
        (Color32::TRANSPARENT, c::on_surface_variant())
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(13.0, semibold()), fg);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 26.0, 32.0), Sense::click());
    ui.painter().rect_filled(
        rect,
        radius(16.0),
        if r.hovered() && !selected {
            c::on_surface().gamma_multiply(0.07)
        } else {
            bg
        },
    );
    if !selected {
        ui.painter().rect_stroke(
            rect,
            radius(16.0),
            Stroke::new(1.0, c::outline_variant()),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
