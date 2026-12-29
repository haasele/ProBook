//! Settings page (appearance, editor, plugins) and the globals the editors read.
use crate::app::{Gui, Request};
use crate::config::Settings;
use crate::fonts::{self, FontPick};
use crate::icons;
use crate::theme::{self, c, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, FontId, RichText};
use std::sync::atomic::{AtomicU32, Ordering};

static TEXT: AtomicU32 = AtomicU32::new(0);
static CODE: AtomicU32 = AtomicU32::new(0);
static LINE: AtomicU32 = AtomicU32::new(0);
static WIDTH: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static FONTS: std::cell::RefCell<Option<(Option<FontPick>, Option<FontPick>)>> = const { std::cell::RefCell::new(None) };
}

fn load(a: &AtomicU32, default: f32) -> f32 {
    let bits = a.load(Ordering::Relaxed);
    if bits == 0 {
        default
    } else {
        f32::from_bits(bits)
    }
}

pub fn text_size() -> f32 {
    load(&TEXT, 16.0)
}
pub fn code_size() -> f32 {
    load(&CODE, 14.0)
}
pub fn line_height() -> f32 {
    load(&LINE, 1.6)
}
pub fn read_width() -> f32 {
    load(&WIDTH, 820.0)
}

/// Pushes the settings into the globals, the palette and egui.
pub fn apply(ctx: &egui::Context, s: &Settings) {
    TEXT.store(s.text_size.to_bits(), Ordering::Relaxed);
    CODE.store(s.code_size.to_bits(), Ordering::Relaxed);
    LINE.store(s.line_height.to_bits(), Ordering::Relaxed);
    WIDTH.store(s.read_width.to_bits(), Ordering::Relaxed);
    c::set(s.theme, s.accent);
    let applied = (s.ui_font.clone(), s.code_font.clone());
    FONTS.with(|f| {
        if *f.borrow() != Some(applied.clone()) {
            theme::set_fonts(ctx, applied.0.as_ref(), applied.1.as_ref());
            *f.borrow_mut() = Some(applied);
        }
    });
    theme::restyle(ctx);
    ctx.set_zoom_factor(s.ui_scale);
}

pub fn plugin_dir() -> std::path::PathBuf {
    std::env::var_os("PROBOOK_PLUGINS")
        .map(Into::into)
        .unwrap_or_else(|| crate::platform::home().join(".config/probook/plugins"))
}

/// Where a plugin comes from, waiting for the person's confirmation.
#[derive(Clone)]
pub enum PluginSource {
    File(std::path::PathBuf),
    Url(String),
}

const PLUGIN_TEMPLATE: &str = r#""""My plugin: adds a command to the backend."""
from probook.api import command


@command("hello", locked=False)
def hello(app, name="world"):
    return {"message": f"Hello {name}!"}
"""#;

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(20.0);
    ui.label(
        RichText::new(title)
            .font(FontId::new(17.0, semibold()))
            .color(c::primary()),
    );
    ui.add_space(4.0);
}

fn row(ui: &mut egui::Ui, label: &str, hint: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            // Long hints wrap instead of running into the control.
            ui.set_max_width((ui.available_width() - 290.0).max(200.0));
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(label).font(FontId::new(14.5, semibold())));
            ui.label(
                RichText::new(hint)
                    .size(12.5)
                    .color(c::on_surface_variant()),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
    ui.add_space(6.0);
}

/// A miniature of the app drawn from a palette: rail, sidebar rows, a page with heading, text and code.
fn paint_skeleton(
    painter: &egui::Painter,
    rect: egui::Rect,
    p: &c::Palette,
    selected: bool,
    hovered: bool,
) {
    use egui::{Rect, vec2};
    let r = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(
            rect.min + vec2(x * rect.width(), y * rect.height()),
            vec2(w * rect.width(), h * rect.height()),
        )
    };
    painter.rect_filled(rect, theme::radius(12.0), p.surface);
    // Rail with a logo dot and two icons.
    painter.rect_filled(r(0.0, 0.0, 0.13, 1.0), theme::radius(12.0), p.low);
    painter.circle_filled(
        r(0.0, 0.0, 0.13, 0.2).center() + vec2(0.0, 2.0),
        rect.width() * 0.028,
        p.primary_container,
    );
    for k in 0..2 {
        painter.circle_filled(
            r(0.0, 0.3 + k as f32 * 0.14, 0.13, 0.1).center(),
            rect.width() * 0.016,
            p.outline,
        );
    }
    // Sidebar rows; the second one is selected.
    for (k, w) in [0.7, 0.55, 0.62, 0.45].iter().enumerate() {
        let row = r(0.16, 0.16 + k as f32 * 0.13, 0.22, 0.09);
        if k == 1 {
            painter.rect_filled(
                row.expand2(vec2(2.0, 1.5)),
                theme::radius(4.0),
                p.secondary_container,
            );
        }
        painter.rect_filled(
            Rect::from_min_size(
                row.min + vec2(2.0, row.height() * 0.28),
                vec2(row.width() * w, row.height() * 0.44),
            ),
            theme::radius(3.0),
            if k == 1 {
                p.on_secondary_container
            } else {
                p.outline_variant
            },
        );
    }
    // Tab chip and page card.
    painter.rect_filled(
        r(0.42, 0.06, 0.2, 0.09),
        theme::radius(5.0),
        p.primary_container,
    );
    let card = r(0.4, 0.2, 0.56, 0.72);
    painter.rect_filled(card, theme::radius(7.0), p.container);
    let c = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(
            card.min + vec2(x * card.width(), y * card.height()),
            vec2(w * card.width(), h * card.height()),
        )
    };
    painter.rect_filled(c(0.08, 0.1, 0.45, 0.1), theme::radius(3.0), p.on_surface);
    for (k, w) in [0.84, 0.7, 0.78].iter().enumerate() {
        painter.rect_filled(
            c(0.08, 0.28 + k as f32 * 0.12, *w, 0.06),
            theme::radius(2.5),
            p.on_surface_variant.gamma_multiply(0.55),
        );
    }
    let code = c(0.08, 0.66, 0.84, 0.26);
    painter.rect_filled(code, theme::radius(4.0), p.high);
    for (k, (w, col)) in [(0.3, p.primary), (0.22, p.tertiary), (0.18, p.warn)]
        .iter()
        .enumerate()
    {
        painter.rect_filled(
            Rect::from_min_size(
                code.min
                    + vec2(
                        code.width() * (0.06 + 0.34 * k as f32 * 0.9),
                        code.height() * 0.38,
                    ),
                vec2(code.width() * w, code.height() * 0.24),
            ),
            theme::radius(2.5),
            *col,
        );
    }
    painter.rect_filled(r(0.82, 0.8, 0.11, 0.09), theme::radius(5.0), p.primary);
    let (color, width) = if selected {
        (p.primary, 2.5)
    } else if hovered {
        (p.outline, 1.5)
    } else {
        (p.outline_variant, 1.0)
    };
    painter.rect_stroke(
        rect,
        theme::radius(12.0),
        egui::Stroke::new(width, color),
        egui::StrokeKind::Inside,
    );
}

/// Current theme as a small preview; opens a grid of all templates.
fn theme_picker(ui: &mut egui::Ui, theme_index: &mut u8, accent: Option<[u8; 3]>) {
    let current = c::palette(*theme_index, accent);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(230.0, 64.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        rect,
        theme::radius(16.0),
        if resp.hovered() {
            c::container_highest()
        } else {
            c::container_high()
        },
    );
    paint_skeleton(
        ui.painter(),
        egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(72.0, 48.0)),
        &current,
        false,
        false,
    );
    ui.painter().text(
        rect.left_center() + egui::vec2(92.0, -8.0),
        egui::Align2::LEFT_CENTER,
        c::THEMES[*theme_index as usize],
        FontId::new(14.5, semibold()),
        c::on_surface(),
    );
    ui.painter().text(
        rect.left_center() + egui::vec2(92.0, 11.0),
        egui::Align2::LEFT_CENTER,
        if current.dark {
            "Dark template"
        } else {
            "Light template"
        },
        FontId::new(12.0, egui::FontFamily::Proportional),
        c::on_surface_variant(),
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(16.0, 0.0),
        egui::Align2::CENTER_CENTER,
        icons::EXPAND_MORE,
        theme::icon_font(false, 20.0),
        c::on_surface_variant(),
    );
    egui::Popup::menu(&resp)
        .align(egui::RectAlign::BOTTOM_END)
        .show(|ui| {
            ui.set_min_width(4.0 * 176.0);
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            egui::Grid::new("theme-grid")
                .spacing(egui::vec2(10.0, 12.0))
                .show(ui, |ui| {
                    for (i, name) in c::THEMES.iter().enumerate() {
                        let p = c::palette(i as u8, accent);
                        let size = egui::vec2(166.0, 110.0);
                        let (cell, r) = ui.allocate_exact_size(
                            egui::vec2(size.x, size.y + 24.0),
                            egui::Sense::click(),
                        );
                        let art = egui::Rect::from_min_size(cell.min, size);
                        paint_skeleton(
                            ui.painter(),
                            art,
                            &p,
                            *theme_index as usize == i,
                            r.hovered(),
                        );
                        ui.painter().text(
                            egui::pos2(cell.center().x, cell.bottom() - 8.0),
                            egui::Align2::CENTER_CENTER,
                            *name,
                            FontId::new(13.0, semibold()),
                            c::on_surface(),
                        );
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            *theme_index = i as u8;
                            ui.close();
                        }
                        if i % 4 == 3 {
                            ui.end_row();
                        }
                    }
                });
        });
}

/// Swatches, a free color picker and "theme default".
fn accent_row(ui: &mut egui::Ui, accent: &mut Option<[u8; 3]>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        if widgets::chip_toggle(ui, "Theme default", accent.is_none()).clicked() {
            *accent = None;
        }
        for rgb in c::SWATCHES {
            let (rect, r) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
            let col = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            ui.painter().circle_filled(rect.center(), 12.0, col);
            if *accent == Some(rgb) {
                ui.painter().circle_stroke(
                    rect.center(),
                    15.0,
                    egui::Stroke::new(2.0, c::on_surface()),
                );
            } else if r.hovered() {
                ui.painter().circle_stroke(
                    rect.center(),
                    14.0,
                    egui::Stroke::new(1.5, c::outline()),
                );
            }
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *accent = Some(rgb);
            }
        }
        let mut custom = accent.unwrap_or([0x8b, 0x6d, 0xf0]);
        ui.label(
            RichText::new("Custom")
                .size(12.5)
                .color(c::on_surface_variant()),
        );
        if egui::color_picker::color_edit_button_srgb(ui, &mut custom).changed() {
            *accent = Some(custom);
        }
    });
}

/// Button with a searchable list of system fonts. Returns `Some(choice)` when the person picked.
fn font_picker(
    ui: &mut egui::Ui,
    id: &str,
    current: &Option<FontPick>,
    default_name: &str,
    mono_first: bool,
) -> Option<Option<FontPick>> {
    let label = current
        .as_ref()
        .map_or(default_name.to_string(), |p| p.name.clone());
    let button = widgets::button(ui, &label, Some(icons::TEXT_FIELDS), Kind::Tonal);
    let mut picked = None;
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            widgets::menu(ui, 320.0);
            let key = egui::Id::unique(("font-filter", id));
            let all_key = egui::Id::unique(("font-all", id));
            let mut filter: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
            let mut all: bool = ui.data(|d| d.get_temp(all_key)).unwrap_or(!mono_first);
            widgets::text_field(
                ui,
                &mut filter,
                "Search fonts",
                icons::SEARCH,
                "font-search",
            );
            if mono_first {
                ui.checkbox(&mut all, "Show proportional fonts too");
            }
            ui.data_mut(|d| {
                d.insert_temp(key, filter.clone());
                d.insert_temp(all_key, all);
            });
            let Some(families) = fonts::list() else {
                ui.label(RichText::new("Scanning system fonts…").color(c::on_surface_variant()));
                return;
            };
            let q = filter.to_lowercase();
            let shown: Vec<&fonts::Family> = families
                .iter()
                .filter(|f| {
                    (all || f.mono || !mono_first) && f.pick.name.to_lowercase().contains(&q)
                })
                .collect();
            if widgets::menu_item(ui, icons::HISTORY, default_name, false).clicked() {
                picked = Some(None);
                ui.close();
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .auto_shrink([false, true])
                .show_rows(ui, widgets::MENU_ROW, shown.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for i in range {
                        let f = shown[i];
                        let here = current.as_ref().is_some_and(|p| p.name == f.pick.name);
                        let (rect, r) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), widgets::MENU_ROW),
                            egui::Sense::click(),
                        );
                        if r.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                theme::radius(10.0),
                                c::on_surface().gamma_multiply(widgets::MENU_HOVER),
                            );
                        }
                        let col = if here { c::primary() } else { c::on_surface() };
                        ui.painter().text(
                            rect.left_center() + egui::vec2(12.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &f.pick.name,
                            FontId::new(13.5, egui::FontFamily::Proportional),
                            col,
                        );
                        if f.mono {
                            ui.painter().text(
                                rect.right_center() - egui::vec2(12.0, 0.0),
                                egui::Align2::RIGHT_CENTER,
                                "mono",
                                FontId::new(11.0, egui::FontFamily::Proportional),
                                c::outline(),
                            );
                        }
                        if r.clicked() {
                            picked = Some(Some(f.pick.clone()));
                            ui.close();
                        }
                    }
                });
        });
    picked
}

impl Gui {
    pub fn settings_page(&mut self, ui: &mut egui::Ui) {
        let mut s = self.config.settings.clone();
        let mut install: Option<PluginSource> = None;
        let mut remove: Option<String> = None;
        let mut create = false;
        let mut browse = false;
        let mut get = None;
        let mut distrust: Option<String> = None;
        let commented = self.cite_comments();
        let mut comments = commented;
        egui::ScrollArea::vertical().id_salt("settings-scroll").auto_shrink(false).show(ui, |ui| {
            let width = ui.available_width().min(720.0);
            ui.set_max_width(width);
            ui.spacing_mut().slider_width = 220.0;
            ui.add_space(24.0);
            ui.label(RichText::new("Settings").font(FontId::new(26.0, semibold())));

            section(ui, "This notebook");
            row(ui, "Location", &self.vault, |_| {});
            row(ui, "Comments above cited code", "Adds “Cited in [[note]]” above the code that your notes quote, with a link back. Switching it off removes the comments", |ui| {
                widgets::switch(ui, &mut comments, "Comments above cited code");
            });

            section(ui, "Appearance");
            row(ui, "Theme", "A complete template: backgrounds, accent and code colors", |ui| {
                theme_picker(ui, &mut s.theme, s.accent);
            });
            ui.label(RichText::new("Accent color").font(FontId::new(14.5, semibold())));
            ui.label(RichText::new("Pick any color; the whole interface follows it").size(12.5).color(c::on_surface_variant()));
            ui.add_space(4.0);
            accent_row(ui, &mut s.accent);
            ui.add_space(10.0);
            row(ui, "Interface zoom", "Scales every control and label", |ui| {
                ui.add(egui::Slider::new(&mut s.ui_scale, 0.7..=1.6).fixed_decimals(2));
            });

            section(ui, "Typography");
            row(ui, "Interface font", "Menus, labels and notes. Any font installed on this computer", |ui| {
                if let Some(p) = font_picker(ui, "ui", &s.ui_font, "Inter (default)", false) {
                    s.ui_font = p;
                }
            });
            row(ui, "Code font", "Code files, code blocks and citations", |ui| {
                if let Some(p) = font_picker(ui, "code", &s.code_font, "System monospace (default)", true) {
                    s.code_font = p;
                }
            });
            row(ui, "Text size", "Notes while writing (live preview and source)", |ui| {
                ui.add(egui::Slider::new(&mut s.text_size, 12.0..=26.0).suffix(" px").fixed_decimals(0));
            });
            row(ui, "Code size", "Code files, code blocks and citations", |ui| {
                ui.add(egui::Slider::new(&mut s.code_size, 10.0..=24.0).suffix(" px").fixed_decimals(0));
            });
            row(ui, "Line spacing", "Height of a text line relative to its size", |ui| {
                ui.add(egui::Slider::new(&mut s.line_height, 1.1..=2.2).fixed_decimals(2));
            });
            row(ui, "Show git blame", "Who last changed the line at the caret, in notes and code files", |ui| {
                widgets::switch(ui, &mut s.blame, "Show git blame");
            });
            row(ui, "Reading width", "Maximum width of a page in reading view", |ui| {
                ui.add(egui::Slider::new(&mut s.read_width, 500.0..=1400.0).suffix(" px").fixed_decimals(0));
            });

            ui.add_space(8.0);
            widgets::card(c::container(), 18.0, 16).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Preview").size(12.5).color(c::on_surface_variant()));
                ui.add_space(4.0);
                ui.label(RichText::new("The quick brown fox jumps over the lazy dog").size(s.text_size));
                ui.label(RichText::new("let answer: number = 42; // code").monospace().size(s.code_size).color(c::primary()));
            });

            ui.add_space(8.0);
            if widgets::button(ui, "Reset appearance to defaults", Some(icons::HISTORY), Kind::Text).clicked() {
                s = Settings::default();
            }

            section(ui, "Plugins");
            let dir = plugin_dir();
            let mut files: Vec<String> = std::fs::read_dir(&dir)
                .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".py")).collect())
                .unwrap_or_default();
            files.sort();
            ui.label(RichText::new("Plugins are Python files that add backend commands. They run with your user rights and only load from your user folder, never from a notebook.").size(13.0).color(c::on_surface_variant()));
            ui.add_space(8.0);
            if files.is_empty() {
                ui.label(RichText::new("No plugins installed yet.").color(c::on_surface_variant()));
            }
            for f in &files {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::EXTENSION.to_string()).font(theme::icon_font(false, 18.0)).color(c::primary()));
                    ui.label(f);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button_sm(ui, icons::DELETE, "Remove this plugin", Kind::Standard).clicked() {
                            remove = Some(f.clone());
                        }
                    });
                });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, "Install from file…", Some(icons::UPLOAD), Kind::Tonal).clicked() {
                    browse = true;
                }
                if widgets::button(ui, "New from template", Some(icons::NOTE_ADD), Kind::Text).clicked() {
                    create = true;
                }
                if widgets::button(ui, "Open folder", Some(icons::FOLDER_OPEN), Kind::Text).clicked() {
                    match std::fs::create_dir_all(&dir) {
                        Ok(()) => self.open_default(&dir),
                        Err(e) => self.status = format!("Error: {} could not be created: {e}", dir.display()),
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 140.0).max(160.0);
                ui.allocate_ui(egui::vec2(w, 40.0), |ui| {
                    widgets::text_field(ui, &mut self.plugin_url, "https://…/plugin.py", icons::LINK, "plugin-url");
                });
                let ready = self.plugin_url.trim().starts_with("https://");
                ui.add_enabled_ui(ready, |ui| {
                    if widgets::button(ui, "Install", Some(icons::DOWNLOAD), Kind::Tonal).clicked() {
                        self.plugin_confirm = Some(PluginSource::Url(self.plugin_url.trim().to_string()));
                    }
                });
            });
            if let Some(source) = self.plugin_confirm.clone() {
                ui.add_space(8.0);
                widgets::card(c::warn_container(), 18.0, 14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let what = match &source {
                        PluginSource::File(p) => p.to_string_lossy().into_owned(),
                        PluginSource::Url(u) => u.clone(),
                    };
                    ui.label(RichText::new("Install this plugin?").font(FontId::new(15.0, semibold())).color(c::warn()));
                    ui.label(RichText::new(what).size(12.5));
                    ui.label(RichText::new("Its code runs with your user rights every time the backend starts. Only install plugins you trust.").size(12.5).color(c::on_surface_variant()));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, "Install", Some(icons::CHECK), Kind::Filled).clicked() {
                            install = Some(source.clone());
                        }
                        if widgets::button(ui, "Cancel", None, Kind::Text).clicked() {
                            self.plugin_confirm = None;
                        }
                    });
                });
            }
            ui.add_space(4.0);
            ui.label(RichText::new(dir.to_string_lossy()).size(12.0).color(c::outline()));

            section(ui, "Language servers");
            ui.label(RichText::new("They provide definitions, types, completion, renaming and problems in code files. ProBook starts one when you open a file in a repository you trust.").size(13.0).color(c::on_surface_variant()));
            ui.add_space(8.0);
            for server in crate::lsp::servers::SERVERS {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(170.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_size(egui::vec2(170.0, 26.0));
                        ui.label(RichText::new(server.languages).size(13.5));
                    });
                    let running = self.lsp.clients.keys().any(|k| k.0 == server.id);
                    let found = crate::lsp::servers::find(server);
                    let state = match &found {
                        _ if self.lsp.installing.contains(server.id) => "installing…".to_string(),
                        _ if running => "running".into(),
                        Some(p) if p.starts_with(crate::lsp::servers::data_dir()) => "installed by ProBook".into(),
                        Some(p) => p.to_string_lossy().into_owned(),
                        None if server.install.is_empty() => server.hint.to_string(),
                        None => "not installed".into(),
                    };
                    let color = if running { c::primary() } else { c::on_surface_variant() };
                    ui.label(RichText::new(format!("{}: {state}", server.name)).size(12.5).color(color));
                    if found.is_none() && !server.install.is_empty() && !self.lsp.installing.contains(server.id) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let steps: Vec<String> = server.install.iter().map(|s| s.join(" ")).collect();
                            if widgets::icon_button_sm(ui, icons::DOWNLOAD, &format!("Install. Runs in {}:\n{}", crate::lsp::servers::folder(server).display(), steps.join("\n")), Kind::Standard).clicked() {
                                get = Some(server);
                            }
                        });
                    }
                });
                if let Some(e) = self.lsp.errors.get(server.id) {
                    ui.label(RichText::new(e).size(12.0).color(c::error()));
                }
            }
            if !self.config.trusted.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Trusted repositories").font(FontId::new(14.5, semibold())));
                for repo in &self.config.trusted {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(repo).size(12.5));
                        if widgets::icon_button_sm(ui, icons::CLOSE, "Stop trusting this repository", Kind::Standard).clicked() {
                            distrust = Some(repo.clone());
                        }
                    });
                }
            }

            ui.add_space(40.0);
        });

        if s != self.config.settings {
            self.config.settings = s;
            apply(ui.ctx(), &self.config.settings);
            self.save_config();
        }
        if comments != commented {
            self.toggle_cite_comments();
        }
        if let Some(server) = get {
            self.install_server(server);
        }
        if let Some(repo) = distrust {
            self.config.trusted.remove(&repo);
            self.save_config();
            self.stop_servers();
        }
        if browse && !self.picking {
            let ctx = ui.ctx().clone();
            self.pick_plugin_file(&ctx);
        }
        if create {
            self.create_plugin_template();
        }
        if let Some(name) = remove {
            match std::fs::remove_file(plugin_dir().join(&name)) {
                Ok(()) => {
                    self.status = format!("Plugin {name} removed, restarting the backend");
                    self.restart_backend();
                }
                Err(e) => self.status = format!("Error: {name} could not be removed: {e}"),
            }
        }
        if let Some(source) = install {
            self.plugin_confirm = None;
            self.install_plugin(source);
        }
    }

    fn create_plugin_template(&mut self) {
        let dir = plugin_dir();
        let mut n = 0;
        let path = loop {
            let name = if n == 0 {
                "my_plugin.py".to_string()
            } else {
                format!("my_plugin_{n}.py")
            };
            if !dir.join(&name).exists() {
                break dir.join(name);
            }
            n += 1;
        };
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, PLUGIN_TEMPLATE)) {
            Ok(()) => {
                self.status = format!("Created {}", path.display());
                self.open_default(&path);
            }
            Err(e) => self.status = format!("Error: {e}"),
        }
    }

    fn install_plugin(&mut self, source: PluginSource) {
        match source {
            PluginSource::File(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let valid = name.ends_with(".py")
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
                if !valid {
                    self.status = "Error: a plugin must be a .py file with a plain name".into();
                    return;
                }
                let dir = plugin_dir();
                let result = std::fs::create_dir_all(&dir)
                    .and_then(|()| std::fs::copy(&path, dir.join(&name)));
                match result {
                    Ok(_) => {
                        self.status = format!("Plugin {name} installed, restarting the backend");
                        self.restart_backend();
                    }
                    Err(e) => self.status = format!("Error: {e}"),
                }
            }
            PluginSource::Url(url) => {
                self.plugin_url.clear();
                self.status = "Downloading plugin…".into();
                self.send(
                    Request::Plugin,
                    "plugin.fetch",
                    serde_json::json!({"url": url}),
                );
            }
        }
    }
}
