//! Viewers for files that are not text: images, SVG, PDF (rendered with pdftoppm), audio and video.
use crate::app::{Doc, Gui};
use crate::theme::{c, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{self, FontId, RichText, Sense, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Media {
    Image,
    Svg,
    Pdf,
    Video,
    Audio,
}

/// What kind of media a file name stands for.
pub fn of(path: &str) -> Option<Media> {
    let ext = path.rsplit_once('.')?.1.to_lowercase();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" => Media::Image,
        "svg" => Media::Svg,
        "pdf" => Media::Pdf,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ogv" => Media::Video,
        "mp3" | "wav" | "ogg" | "flac" | "m4a" | "opus" | "aac" => Media::Audio,
        _ => return None,
    })
}

pub enum Pdf {
    Rendering,
    Ready(Vec<PathBuf>),
    Failed(String),
}

pub struct State {
    pdfs: HashMap<PathBuf, Pdf>,
    pub players: HashMap<PathBuf, crate::player::Player>,
    tx: Sender<(PathBuf, Result<Vec<PathBuf>, String>)>,
    rx: Receiver<(PathBuf, Result<Vec<PathBuf>, String>)>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State {
            pdfs: HashMap::new(),
            players: HashMap::new(),
            tx,
            rx,
        }
    }
}

fn cache_dir(file: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(file).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    let base = crate::platform::cache_dir();
    Some(
        base.join("probook")
            .join("pdf")
            .join(format!("{:016x}", h.finish())),
    )
}

/// Renders the first pages with poppler's `pdftoppm` (PNG files in the cache folder).
fn render_pdf(
    file: PathBuf,
    tx: Sender<(PathBuf, Result<Vec<PathBuf>, String>)>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let result = (|| -> Result<Vec<PathBuf>, String> {
            let dir = cache_dir(&file).ok_or("no cache folder")?;
            let list = |dir: &Path| -> Vec<PathBuf> {
                let mut pages: Vec<PathBuf> = std::fs::read_dir(dir)
                    .map(|d| {
                        d.filter_map(Result::ok)
                            .map(|e| e.path())
                            .filter(|p| p.extension().is_some_and(|e| e == "png"))
                            .collect()
                    })
                    .unwrap_or_default();
                pages.sort();
                pages
            };
            let cached = list(&dir);
            if !cached.is_empty() {
                return Ok(cached);
            }
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let out = crate::platform::command("pdftoppm")
                .args(["-png", "-r", "110", "-l", "60"])
                .arg(&file)
                .arg(dir.join("p"))
                .output()
                .map_err(|e| {
                    format!("pdftoppm is not available ({e}). Install poppler to preview PDFs.")
                })?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            Ok(list(&dir))
        })();
        let _ = tx.send((file, result));
        ctx.request_repaint();
    });
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} kB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

impl Gui {
    pub fn media_view(&mut self, ui: &mut egui::Ui, doc: &Doc, repo: &str, path: &str) {
        crate::workspace::breadcrumb(ui, repo, path);
        ui.add_space(4.0);
        let Some(file) = self.doc_path(doc) else {
            return;
        };
        if self.database_view(ui, doc) {
            return;
        }
        let kind = of(path);
        let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        while let Ok((f, r)) = self.media.rx.try_recv() {
            self.media.pdfs.insert(
                f,
                match r {
                    Ok(pages) => Pdf::Ready(pages),
                    Err(e) => Pdf::Failed(e),
                },
            );
        }
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        match kind {
            Some(Media::Image | Media::Svg) => {
                egui::ScrollArea::both()
                    .id_salt(("media", doc.key()))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let width = ui.available_width() - 40.0;
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            let image =
                                egui::Image::new(format!("file://{}", file.to_string_lossy()))
                                    .max_size(vec2(width.max(100.0), 100_000.0))
                                    .corner_radius(radius(8.0));
                            let resp = ui.add(image);
                            let r = resp.rect.size();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!(
                                    "{name}  ·  {:.0} × {:.0}  ·  {}",
                                    r.x,
                                    r.y,
                                    human(size)
                                ))
                                .size(12.0)
                                .color(c::on_surface_variant()),
                            );
                        });
                    });
            }
            Some(Media::Pdf) => match self.media.pdfs.get(&file) {
                None => {
                    self.media.pdfs.insert(file.clone(), Pdf::Rendering);
                    render_pdf(file.clone(), self.media.tx.clone(), ui.ctx().clone());
                }
                Some(Pdf::Rendering) => {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| ui.spinner());
                }
                Some(Pdf::Failed(e)) => {
                    let e = e.clone();
                    self.info_card(
                        ui,
                        "file-text",
                        &name,
                        &format!("Couldn't preview this PDF: {e}"),
                        &file,
                        size,
                    );
                }
                Some(Pdf::Ready(pages)) => {
                    let pages = pages.clone();
                    egui::ScrollArea::vertical()
                        .id_salt(("pdf", doc.key()))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.add_space(8.0);
                            let width = (ui.available_width() - 40.0).clamp(200.0, 900.0);
                            ui.vertical_centered(|ui| {
                                for page in &pages {
                                    ui.add(
                                        egui::Image::new(format!(
                                            "file://{}",
                                            page.to_string_lossy()
                                        ))
                                        .max_width(width)
                                        .corner_radius(radius(6.0)),
                                    );
                                    ui.add_space(10.0);
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "{} pages shown  ·  {}",
                                        pages.len(),
                                        human(size)
                                    ))
                                    .size(12.0)
                                    .color(c::on_surface_variant()),
                                );
                            });
                        });
                }
            },
            Some(Media::Video | Media::Audio) => {
                let ctx = ui.ctx().clone();
                let error = self
                    .media
                    .players
                    .entry(file.clone())
                    .or_insert_with(|| crate::player::Player::new(&ctx, &file))
                    .show(ui, &name);
                if let Some(e) = error {
                    self.info_card(
                        ui,
                        if kind == Some(Media::Video) {
                            "film"
                        } else {
                            "music"
                        },
                        &name,
                        &format!("Couldn't play this file here: {e}"),
                        &file,
                        size,
                    );
                }
            }
            None => self.info_card(
                ui,
                "file",
                &name,
                &match self.databases.get(&doc.key()) {
                    Some(crate::database::Database::Failed(e)) => {
                        format!("Couldn't read this database: {e}")
                    }
                    _ => "This file isn't text, so it can't be edited here.".into(),
                },
                &file,
                size,
            ),
        }
    }

    fn info_card(
        &mut self,
        ui: &mut egui::Ui,
        icon: &str,
        name: &str,
        note: &str,
        file: &Path,
        size: u64,
    ) {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, radius(26.0), c::secondary_container());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                crate::lucide::glyph(icon).unwrap_or(' '),
                crate::lucide::font(36.0),
                c::on_secondary_container(),
            );
            ui.add_space(14.0);
            ui.label(RichText::new(name).font(FontId::new(18.0, semibold())));
            ui.label(
                RichText::new(human(size))
                    .size(12.5)
                    .color(c::on_surface_variant()),
            );
            ui.add_space(6.0);
            widgets::supporting(ui, note);
            ui.add_space(14.0);
            if widgets::button(
                ui,
                "Open in default app",
                Some(crate::icons::OPEN_IN_BROWSER),
                Kind::Filled,
            )
            .clicked()
            {
                self.open_default(file);
            }
        });
    }
}

/// A picture inside a note, at most `width` wide, and its size; `None` until it is loaded.
pub fn in_note(ui: &egui::Ui, uri: &str, width: f32) -> Option<(egui::Image<'static>, egui::Vec2)> {
    let image = egui::Image::new(uri.to_string())
        .fit_to_original_size(1.0)
        .max_width(width)
        .corner_radius(radius(8.0));
    let size = image.load_and_calc_size(ui, vec2(width, f32::INFINITY))?;
    Some((image, size))
}

#[cfg(test)]
mod tests {
    use super::{Media, of};

    #[test]
    fn kinds_by_extension() {
        assert_eq!(of("a/b.PNG"), Some(Media::Image));
        assert_eq!(of("x.svg"), Some(Media::Svg));
        assert_eq!(of("Demo.pdf"), Some(Media::Pdf));
        assert_eq!(of("c.mp4"), Some(Media::Video));
        assert_eq!(of("c.flac"), Some(Media::Audio));
        assert_eq!(of("main.rs"), None);
        assert_eq!(of("noext"), None);
    }
}
