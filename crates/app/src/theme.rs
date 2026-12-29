//! Material 3 (Expressive) tokens: color roles, shape, type and motion.
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

/// Color roles. Every role is a function because the palette is a theme chosen at runtime.
pub mod c {
    use super::Color32;
    use std::cell::Cell;

    pub const SCRIM: Color32 = Color32::from_black_alpha(150);

    #[derive(Clone, Copy)]
    pub struct Palette {
        pub dark: bool,
        pub syntax: &'static str,
        pub surface: Color32,
        pub low: Color32,
        pub container: Color32,
        pub high: Color32,
        pub highest: Color32,
        pub on_surface: Color32,
        pub on_surface_variant: Color32,
        pub outline: Color32,
        pub outline_variant: Color32,
        pub primary: Color32,
        pub on_primary: Color32,
        pub primary_container: Color32,
        pub on_primary_container: Color32,
        pub secondary_container: Color32,
        pub on_secondary_container: Color32,
        pub tertiary: Color32,
        pub error: Color32,
        pub error_container: Color32,
        pub on_error_container: Color32,
        pub warn: Color32,
        pub warn_container: Color32,
    }

    const fn rgb(v: u32) -> Color32 {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Name, palette. A theme is a complete template; the accent can still be overridden.
    // Cited in [[Development/Window]]
    pub const THEMES: [&str; 9] = [
        "Dark",
        "Midnight",
        "Black",
        "Nord",
        "Light",
        "Paper",
        "Solarized Light",
        "Rosé",
        "Glass",
    ];
    /// Quick picks next to the free color picker.
    pub const SWATCHES: [[u8; 3]; 7] = [
        [0x8b, 0x6d, 0xf0],
        [0x3b, 0x82, 0xf6],
        [0x22, 0xa8, 0x5a],
        [0xe0, 0x4f, 0x86],
        [0xf0, 0x9a, 0x1a],
        [0x14, 0xb8, 0xa6],
        [0xe5, 0x48, 0x3c],
    ];

    const DARK: Palette = Palette {
        dark: true,
        syntax: "CatppuccinMocha",
        surface: rgb(0x141318),
        low: rgb(0x1d1b20),
        container: rgb(0x211f26),
        high: rgb(0x2b2930),
        highest: rgb(0x36343b),
        on_surface: rgb(0xe6e0e9),
        on_surface_variant: rgb(0xcac4d0),
        outline: rgb(0x938f99),
        outline_variant: rgb(0x49454f),
        primary: rgb(0xcfbcff),
        on_primary: rgb(0x381e72),
        primary_container: rgb(0x4f378a),
        on_primary_container: rgb(0xeaddff),
        secondary_container: rgb(0x4a4458),
        on_secondary_container: rgb(0xe8def8),
        tertiary: rgb(0xefb8c8),
        error: rgb(0xffb4ab),
        error_container: rgb(0x93000a),
        on_error_container: rgb(0xffdad6),
        warn: rgb(0xffb95e),
        warn_container: rgb(0x4a3310),
    };

    pub fn preset(index: u8) -> Palette {
        match index {
            1 => Palette {
                surface: rgb(0x0e1116),
                low: rgb(0x151a21),
                container: rgb(0x1a2029),
                high: rgb(0x232a35),
                highest: rgb(0x2e3643),
                primary: rgb(0xa8c8ff),
                on_primary: rgb(0x00315f),
                primary_container: rgb(0x1c4a7d),
                on_primary_container: rgb(0xd3e3fd),
                secondary_container: rgb(0x2f3b4d),
                on_secondary_container: rgb(0xd8e3f8),
                on_surface_variant: rgb(0xc3c9d4),
                outline: rgb(0x8b929e),
                outline_variant: rgb(0x3a424e),
                ..DARK
            },
            2 => Palette {
                surface: rgb(0x000000),
                low: rgb(0x0b0b0d),
                container: rgb(0x111114),
                high: rgb(0x1a1a1e),
                highest: rgb(0x26262b),
                ..DARK
            },
            3 => Palette {
                syntax: "Nord",
                surface: rgb(0x2e3440),
                low: rgb(0x323947),
                container: rgb(0x3b4252),
                high: rgb(0x434c5e),
                highest: rgb(0x4c566a),
                on_surface: rgb(0xeceff4),
                on_surface_variant: rgb(0xd8dee9),
                outline: rgb(0x8e98ab),
                outline_variant: rgb(0x5b657a),
                primary: rgb(0x88c0d0),
                on_primary: rgb(0x1f3a44),
                primary_container: rgb(0x3b6b7a),
                on_primary_container: rgb(0xd8f1f7),
                secondary_container: rgb(0x56617a),
                on_secondary_container: rgb(0xe5e9f0),
                tertiary: rgb(0xb48ead),
                error: rgb(0xe08a92),
                error_container: rgb(0x5c2d33),
                on_error_container: rgb(0xffd6da),
                warn: rgb(0xebcb8b),
                warn_container: rgb(0x4a3f22),
                ..DARK
            },
            4 => Palette {
                dark: false,
                syntax: "CatppuccinLatte",
                surface: rgb(0xfef7ff),
                low: rgb(0xf7f2fa),
                container: rgb(0xf3edf7),
                high: rgb(0xece6f0),
                highest: rgb(0xe6e0e9),
                on_surface: rgb(0x1d1b20),
                on_surface_variant: rgb(0x49454f),
                outline: rgb(0x79747e),
                outline_variant: rgb(0xcac4d0),
                primary: rgb(0x6750a4),
                on_primary: rgb(0xffffff),
                primary_container: rgb(0xeaddff),
                on_primary_container: rgb(0x21005d),
                secondary_container: rgb(0xe8def8),
                on_secondary_container: rgb(0x1d192b),
                tertiary: rgb(0x7d5260),
                error: rgb(0xb3261e),
                error_container: rgb(0xf9dedc),
                on_error_container: rgb(0x410e0b),
                warn: rgb(0x8a5100),
                warn_container: rgb(0xffddb3),
            },
            5 => Palette {
                dark: false,
                syntax: "OneHalfLight",
                surface: rgb(0xfbf7ef),
                low: rgb(0xf5f0e6),
                container: rgb(0xefe9dc),
                high: rgb(0xe8e1d2),
                highest: rgb(0xe0d8c7),
                on_surface: rgb(0x2b2722),
                on_surface_variant: rgb(0x5b544a),
                outline: rgb(0x8a8173),
                outline_variant: rgb(0xd4cbb9),
                primary: rgb(0x2f6b5a),
                on_primary: rgb(0xffffff),
                primary_container: rgb(0xcfe9dd),
                on_primary_container: rgb(0x0b2a21),
                secondary_container: rgb(0xdfe5d2),
                on_secondary_container: rgb(0x1f2a18),
                tertiary: rgb(0x8a4b6a),
                error: rgb(0xb3261e),
                error_container: rgb(0xf9dedc),
                on_error_container: rgb(0x410e0b),
                warn: rgb(0x8a5100),
                warn_container: rgb(0xf6e1b8),
            },
            6 => Palette {
                dark: false,
                syntax: "SolarizedLight",
                surface: rgb(0xfdf6e3),
                low: rgb(0xf7f0dc),
                container: rgb(0xeee8d5),
                high: rgb(0xe6dfc9),
                highest: rgb(0xddd6bf),
                on_surface: rgb(0x073642),
                on_surface_variant: rgb(0x586e75),
                outline: rgb(0x93a1a1),
                outline_variant: rgb(0xd3cbb0),
                primary: rgb(0x1f6fb0),
                on_primary: rgb(0xffffff),
                primary_container: rgb(0xcfe3f5),
                on_primary_container: rgb(0x0a2a45),
                secondary_container: rgb(0xe4e0c8),
                on_secondary_container: rgb(0x073642),
                tertiary: rgb(0x5a5fb0),
                error: rgb(0xb9302d),
                error_container: rgb(0xf6d9d3),
                on_error_container: rgb(0x4a0f0c),
                warn: rgb(0x946a00),
                warn_container: rgb(0xf3e3b5),
            },
            7 => Palette {
                dark: true,
                syntax: "CatppuccinMocha",
                surface: rgb(0x1a1517),
                low: rgb(0x221b1f),
                container: rgb(0x2a2127),
                high: rgb(0x342a31),
                highest: rgb(0x40343c),
                on_surface: rgb(0xf0dfe5),
                on_surface_variant: rgb(0xd7c1cb),
                outline: rgb(0xa08c96),
                outline_variant: rgb(0x524249),
                primary: rgb(0xffb1c8),
                on_primary: rgb(0x5e1133),
                primary_container: rgb(0x7b2949),
                on_primary_container: rgb(0xffd9e2),
                secondary_container: rgb(0x5a3f4a),
                on_secondary_container: rgb(0xffd9e4),
                tertiary: rgb(0xf5b78e),
                ..DARK
            },
            // Same colors as Midnight; the backgrounds become see-through (see `alpha`).
            8 => Palette {
                surface: rgb(0x0b0d14),
                low: rgb(0x10131c),
                container: rgb(0x151925),
                high: rgb(0x1d2230),
                highest: rgb(0x272d3d),
                primary: rgb(0xb4c5ff),
                on_primary: rgb(0x13254f),
                primary_container: rgb(0x2b3d6f),
                on_primary_container: rgb(0xdbe1ff),
                secondary_container: rgb(0x2f3750),
                on_secondary_container: rgb(0xdde1fa),
                on_surface_variant: rgb(0xc6c9d6),
                outline: rgb(0x8d90a0),
                outline_variant: rgb(0x3c4152),
                ..DARK
            },
            _ => DARK,
        }
    }

    /// How opaque the large backgrounds are (the Glass theme lets the desktop shine through).
    pub fn alpha_of(theme: u8) -> f32 {
        if theme == 8 { 0.55 } else { 1.0 }
    }

    fn hsl(color: Color32) -> (f32, f32, f32) {
        let [r, g, b, _] = color.to_array();
        let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        if (max - min).abs() < 1e-6 {
            return (0.0, 0.0, l);
        }
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s, l)
    }

    fn from_hsl(h: f32, s: f32, l: f32) -> Color32 {
        let k = |n: f32| (n + h / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        let f = |n: f32| l - a * (k(n) - 3.0).min(9.0 - k(n)).clamp(-1.0, 1.0);
        Color32::from_rgb(
            (f(0.0) * 255.0).round() as u8,
            (f(8.0) * 255.0).round() as u8,
            (f(4.0) * 255.0).round() as u8,
        )
    }

    /// Builds the whole palette around one chosen accent color: the accent roles come from its hue
    /// at fixed tones, and every neutral (backgrounds, text, outlines) takes on a hint of that hue.
    fn with_accent(mut p: Palette, accent: [u8; 3]) -> Palette {
        let (h, s, _) = hsl(Color32::from_rgb(accent[0], accent[1], accent[2]));
        let s = s.clamp(0.35, 0.9);
        let tone = |sat: f32, l: f32| from_hsl(h, sat, l);
        if p.dark {
            p.primary = tone(s.max(0.6), 0.80);
            p.on_primary = tone(s, 0.20);
            p.primary_container = tone(s, 0.30);
            p.on_primary_container = tone(s.max(0.7), 0.90);
            p.secondary_container = tone(0.22, 0.29);
            p.on_secondary_container = tone(0.4, 0.90);
        } else {
            p.primary = tone(s, 0.38);
            p.on_primary = Color32::WHITE;
            p.primary_container = tone(s.max(0.6), 0.90);
            p.on_primary_container = tone(s, 0.12);
            p.secondary_container = tone(0.3, 0.88);
            p.on_secondary_container = tone(0.4, 0.12);
        }
        let shift = |c: Color32| {
            let (_, sat, l) = hsl(c);
            // Pure black/white/grey stay neutral enough; coloured neutrals follow the accent hue.
            from_hsl(
                h,
                if sat < 0.02 {
                    0.0
                } else {
                    sat.clamp(0.05, 0.3)
                },
                l,
            )
        };
        for c in [
            &mut p.surface,
            &mut p.low,
            &mut p.container,
            &mut p.high,
            &mut p.highest,
            &mut p.on_surface,
            &mut p.on_surface_variant,
            &mut p.outline,
            &mut p.outline_variant,
        ] {
            *c = shift(*c);
        }
        p
    }

    thread_local! {
        static ALPHA: Cell<f32> = const { Cell::new(1.0) };
        static CURRENT: Cell<Palette> = const { Cell::new(DARK) };
    }

    /// The palette of a theme template, optionally rebuilt around an own accent color.
    pub fn palette(theme: u8, accent: Option<[u8; 3]>) -> Palette {
        let p = preset(theme);
        accent.map_or(p, |a| with_accent(p, a))
    }

    pub fn set(theme: u8, accent: Option<[u8; 3]>) {
        CURRENT.with(|c| c.set(palette(theme, accent)));
        ALPHA.with(|a| a.set(alpha_of(theme)));
    }

    pub fn get() -> Palette {
        CURRENT.with(Cell::get)
    }

    pub fn is_dark() -> bool {
        get().dark
    }

    /// A soft background for coloured blocks (callouts, diffs): the colour blended into the surface.
    pub fn alpha() -> f32 {
        ALPHA.with(Cell::get)
    }

    pub fn tint(color: Color32) -> Color32 {
        let p = get();
        super::mix(p.surface, color, if p.dark { 0.2 } else { 0.16 })
    }

    pub fn surface() -> Color32 {
        get().surface.gamma_multiply(alpha())
    }
    pub fn container_low() -> Color32 {
        get().low.gamma_multiply(alpha())
    }
    pub fn container() -> Color32 {
        get().container.gamma_multiply(alpha())
    }
    pub fn container_high() -> Color32 {
        get().high.gamma_multiply(alpha())
    }
    /// Everything that floats above the page (dialogs, menus, popups): never see-through, or the text below mixes in.
    pub fn overlay() -> Color32 {
        get().high
    }
    pub fn container_highest() -> Color32 {
        get().highest.gamma_multiply(alpha())
    }
    pub fn on_surface() -> Color32 {
        get().on_surface
    }
    pub fn on_surface_variant() -> Color32 {
        get().on_surface_variant
    }
    pub fn outline() -> Color32 {
        get().outline
    }
    pub fn outline_variant() -> Color32 {
        get().outline_variant
    }
    pub fn primary() -> Color32 {
        get().primary
    }
    pub fn on_primary() -> Color32 {
        get().on_primary
    }
    pub fn primary_container() -> Color32 {
        get().primary_container
    }
    pub fn on_primary_container() -> Color32 {
        get().on_primary_container
    }
    pub fn secondary_container() -> Color32 {
        get().secondary_container
    }
    pub fn on_secondary_container() -> Color32 {
        get().on_secondary_container
    }
    pub fn tertiary() -> Color32 {
        get().tertiary
    }
    pub fn tertiary_container() -> Color32 {
        tint(get().tertiary)
    }
    pub fn inverse_surface() -> Color32 {
        get().on_surface
    }
    pub fn inverse_on_surface() -> Color32 {
        get().surface
    }
    pub fn error() -> Color32 {
        get().error
    }
    pub fn error_container() -> Color32 {
        get().error_container
    }
    pub fn on_error_container() -> Color32 {
        get().on_error_container
    }
    pub fn warn() -> Color32 {
        get().warn
    }
    pub fn warn_container() -> Color32 {
        get().warn_container
    }
}

/// Shape scale.
pub mod shape {
    pub const SM: u8 = 8;
    pub const MD: u8 = 12;
    pub const XL: u8 = 28;
}

pub fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn icon_font(filled: bool, size: f32) -> FontId {
    FontId::new(
        size,
        FontFamily::Name(if filled { "icons-fill" } else { "icons" }.into()),
    )
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Motion: emphasized-decelerate style curves.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Spring-like overshoot, the "expressive" entrance.
pub fn ease_spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.9_f32, 2.9_f32);
    (1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)).max(0.0)
}

pub fn install(ctx: &egui::Context) {
    set_fonts(ctx, None, None);
    restyle(ctx);
}

/// Builds the font set: built-in Inter/icons plus optional system fonts in front.
pub fn set_fonts(
    ctx: &egui::Context,
    ui: Option<&crate::fonts::FontPick>,
    code: Option<&crate::fonts::FontPick>,
) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../assets/inter-regular.ttf"));
    add(
        "inter-semibold",
        include_bytes!("../assets/inter-semibold.ttf"),
    );
    add("icons", include_bytes!("../assets/icons.ttf"));
    add("icons-fill", include_bytes!("../assets/icons-fill.ttf"));
    add("lucide", crate::lucide::FONT_BYTES);
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    let mut semibold_chain: Vec<String> = vec!["inter-semibold".into(), "inter".into()];
    let load = |pick: &crate::fonts::FontPick| -> Option<(Vec<u8>, u32)> {
        Some((std::fs::read(&pick.path).ok()?, pick.index))
    };
    if let Some((bytes, index)) = ui.and_then(load) {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert("user-ui".into(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "user-ui".into());
        semibold_chain.insert(0, "user-ui".into());
        if let Some((path, idx)) = ui.and_then(|p| p.bold.clone())
            && let Ok(bytes) = std::fs::read(path)
        {
            let mut data = FontData::from_owned(bytes);
            data.index = idx;
            fonts
                .font_data
                .insert("user-ui-bold".into(), Arc::new(data));
            semibold_chain.insert(0, "user-ui-bold".into());
        }
    }
    if let Some((bytes, index)) = code.and_then(load) {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert("user-code".into(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "user-code".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_chain);
    fonts
        .families
        .insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    fonts.families.insert(
        FontFamily::Name("icons-fill".into()),
        vec!["icons-fill".into()],
    );
    fonts
        .families
        .insert(FontFamily::Name("lucide".into()), vec!["lucide".into()]);
    ctx.set_fonts(fonts);
}

/// For rendered Markdown: bold text, links and quotes get their own colors, checkboxes an outline.
pub fn reading(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = None;
    v.widgets.noninteractive.fg_stroke.color = c::on_surface().lerp_to_gamma(c::surface(), 0.2);
    v.widgets.active.fg_stroke.color = c::on_surface();
    v.weak_text_color = Some(c::on_surface_variant());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c::outline());
    v.widgets.noninteractive.corner_radius = radius(4.0);
    // The table frame replaces row stripes, which would stick out of it.
    v.faint_bg_color = Color32::TRANSPARENT;
}

/// Applies the current theme and accent to egui's style (call again after they change).
pub fn restyle(ctx: &egui::Context) {
    ctx.set_theme(if c::is_dark() {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, semibold())),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, semibold())),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.5, FontFamily::Monospace),
            ),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(16.0, 8.0);
        s.spacing.interact_size.y = 40.0;
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 8.0;
        s.interaction.selectable_labels = false;

        let v = &mut s.visuals;
        v.dark_mode = c::is_dark();
        v.panel_fill = c::surface();
        v.window_fill = c::overlay();
        v.extreme_bg_color = c::container_highest();
        v.faint_bg_color = c::container();
        v.window_corner_radius = radius(shape::XL as f32);
        v.menu_corner_radius = radius(16.0);
        v.popup_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        v.window_stroke = Stroke::NONE;
        v.hyperlink_color = c::primary();
        v.warn_fg_color = c::warn();
        v.error_fg_color = c::error();
        v.selection.bg_fill = c::primary_container();
        v.selection.stroke = Stroke::new(1.0, c::on_primary_container());
        v.text_cursor.stroke = Stroke::new(2.0, c::primary());
        v.override_text_color = Some(c::on_surface());

        let w = &mut v.widgets;
        for (state, fill, fg) in [
            (
                &mut w.noninteractive,
                c::container(),
                c::on_surface_variant(),
            ),
            (&mut w.inactive, c::container_highest(), c::on_surface()),
            (&mut w.hovered, c::container_highest(), c::on_surface()),
            (&mut w.active, c::secondary_container(), c::on_surface()),
            (&mut w.open, c::container_highest(), c::on_surface()),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, fg);
            state.corner_radius = radius(shape::MD as f32);
            state.expansion = 0.0;
        }
    });
}
