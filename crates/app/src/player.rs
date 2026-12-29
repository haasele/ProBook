//! Plays audio and video inside a tab: ffmpeg decodes the pictures into a texture, ffplay the sound.
use crate::icons;
use crate::theme::{c, icon_font, radius};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, RichText, Sense, vec2};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel, sync_channel};
use std::time::Instant;

const FPS: f64 = 30.0;
const MAX_WIDTH: u32 = 1280;

pub struct Info {
    pub duration: f64,
    /// Decoded picture size; `None` without a video track.
    pub size: Option<(u32, u32)>,
    pub sound: bool,
}

/// A child process that ends with its owner.
struct Owned(Child);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Pictures {
    _process: Owned,
    frames: Receiver<Vec<u8>>,
    /// Position of the next frame that is read.
    next: f64,
    ended: bool,
}

pub struct Player {
    file: PathBuf,
    probe: Option<Receiver<Result<Info, String>>>,
    pub info: Option<Result<Info, String>>,
    /// Position while paused, or where playing began.
    base: f64,
    since: Option<Instant>,
    pictures: Option<Pictures>,
    sound: Option<Owned>,
    texture: Option<egui::TextureHandle>,
    pub volume: f32,
    seeking: Option<f64>,
    seen: Instant,
}

/// ffmpeg must not follow addresses inside playlists, only read the file.
fn input(cmd: &mut Command, file: &Path) {
    let mut name = std::ffi::OsString::from("file:");
    name.push(file);
    cmd.args(["-protocol_whitelist", "file"])
        .arg("-i")
        .arg(name);
}

fn probe(file: &Path) -> Result<Info, String> {
    let mut cmd = crate::platform::command("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration:stream=codec_type,width,height:stream_disposition=attached_pic",
        "-of",
        "json",
    ]);
    input(&mut cmd, file);
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("ffmpeg is needed to play this file ({e})"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .lines()
            .next()
            .unwrap_or("this file can't be played")
            .to_string());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    // Cover pictures of songs are not videos.
    let video = streams.iter().find(|s| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_u64() != Some(1)
    });
    let size = video
        .and_then(|s| Some((s["width"].as_u64()? as u32, s["height"].as_u64()? as u32)))
        .filter(|(w, h)| *w > 0 && *h > 0)
        .map(|(w, h)| fit(w, h));
    let sound = streams.iter().any(|s| s["codec_type"] == "audio");
    if size.is_none() && !sound {
        return Err("this file has neither sound nor pictures".into());
    }
    Ok(Info {
        duration: v["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0),
        size,
        sound,
    })
}

/// Even picture size, at most `MAX_WIDTH` wide.
fn fit(w: u32, h: u32) -> (u32, u32) {
    let k = f64::from(MAX_WIDTH.min(w)) / f64::from(w);
    let even = |x: u32| ((f64::from(x) * k / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl Player {
    pub fn new(ctx: &egui::Context, file: &Path) -> Player {
        let (tx, rx) = channel();
        let (ctx, path) = (ctx.clone(), file.to_path_buf());
        std::thread::spawn(move || {
            let _ = tx.send(probe(&path));
            ctx.request_repaint();
        });
        Player {
            file: file.to_path_buf(),
            probe: Some(rx),
            info: None,
            base: 0.0,
            since: None,
            pictures: None,
            sound: None,
            texture: None,
            volume: 0.8,
            seeking: None,
            seen: Instant::now(),
        }
    }

    fn duration(&self) -> f64 {
        self.info
            .as_ref()
            .and_then(|i| i.as_ref().ok())
            .map_or(0.0, |i| i.duration)
    }

    pub fn position(&self) -> f64 {
        let p = self.base + self.since.map_or(0.0, |s| s.elapsed().as_secs_f64());
        if self.duration() > 0.0 {
            p.min(self.duration())
        } else {
            p
        }
    }

    pub fn playing(&self) -> bool {
        self.since.is_some()
    }

    fn decode(&mut self, ctx: &egui::Context, from: f64) {
        self.pictures = None;
        let Some(Ok(Info {
            size: Some((w, h)), ..
        })) = &self.info
        else {
            return;
        };
        let bytes = *w as usize * *h as usize * 3;
        let mut cmd = crate::platform::command("ffmpeg");
        cmd.args([
            "-nostdin",
            "-loglevel",
            "error",
            "-ss",
            &format!("{from:.3}"),
        ]);
        input(&mut cmd, &self.file);
        cmd.args([
            "-an",
            "-sn",
            "-vf",
            &format!("fps={FPS},scale={w}:{h}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ]);
        let Ok(mut child) = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let Some(mut out) = child.stdout.take() else {
            return;
        };
        // A short queue: ffmpeg waits until the pictures are shown.
        let (tx, frames) = sync_channel(4);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            loop {
                let mut frame = vec![0; bytes];
                if out.read_exact(&mut frame).is_err() || tx.send(frame).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        self.pictures = Some(Pictures {
            _process: Owned(child),
            frames,
            next: from,
            ended: false,
        });
    }

    pub fn play(&mut self, ctx: &egui::Context) {
        let Some(Ok(info)) = &self.info else { return };
        if info.duration > 0.0 && self.base >= info.duration - 0.05 {
            self.base = 0.0;
        }
        let from = self.base;
        if info.sound {
            let mut cmd = crate::platform::command("ffplay");
            cmd.args([
                "-nodisp",
                "-autoexit",
                "-vn",
                "-loglevel",
                "quiet",
                "-ss",
                &format!("{from:.3}"),
                "-volume",
                &((self.volume * 100.0) as u32).to_string(),
            ]);
            input(&mut cmd, &self.file);
            self.sound = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
                .map(Owned);
        }
        self.decode(ctx, from);
        self.since = Some(Instant::now());
    }

    pub fn pause(&mut self) {
        self.base = self.position();
        self.since = None;
        self.sound = None;
        self.pictures = None;
    }

    pub fn seek(&mut self, ctx: &egui::Context, to: f64) {
        let playing = self.playing();
        self.pause();
        self.base = to.clamp(0.0, self.duration().max(0.0));
        if playing {
            self.play(ctx);
        } else {
            self.decode(ctx, self.base);
        }
    }

    /// Call every frame; nothing plays on in a hidden tab.
    pub fn tick(&mut self) {
        if self.playing() && self.seen.elapsed().as_secs_f64() > 1.0 {
            self.pause();
        }
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        self.seen = Instant::now();
        if let Some(info) = self.probe.as_ref().and_then(|p| p.try_recv().ok()) {
            self.probe = None;
            self.info = Some(info);
            self.decode(ctx, 0.0);
        }
        let now = self.position();
        let playing = self.playing();
        let size = match &self.info {
            Some(Ok(i)) => i.size,
            _ => None,
        };
        let mut show = None;
        if let (Some(p), Some(_)) = (&mut self.pictures, size) {
            // Paused: only the first picture of the position is needed.
            while !p.ended && (p.next <= now || show.is_none() && !playing) {
                match p.frames.try_recv() {
                    Ok(f) => {
                        show = Some(f);
                        p.next += 1.0 / FPS;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => p.ended = true,
                }
                if !playing {
                    break;
                }
            }
        }
        if let (Some(rgb), Some((w, h))) = (show, size) {
            let image = egui::ColorImage::from_rgb([w as usize, h as usize], &rgb);
            match &mut self.texture {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture =
                        Some(ctx.load_texture("video", image, egui::TextureOptions::LINEAR))
                }
            }
            if !playing {
                self.pictures = None;
            }
        }
        if playing {
            if self.duration() > 0.0 && now >= self.duration() {
                self.pause();
                self.base = self.duration();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(if size.is_some() {
                16
            } else {
                100
            }));
        }
    }

    /// Picture (or a note for sound), then the controls. Returns the error if it can't be played.
    pub fn show(&mut self, ui: &mut egui::Ui, name: &str) -> Option<String> {
        let ctx = ui.ctx().clone();
        self.update(&ctx);
        match &self.info {
            None => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.spinner());
                return None;
            }
            Some(Err(e)) => return Some(e.clone()),
            Some(Ok(_)) => {}
        }
        let area = ui.available_rect_before_wrap().shrink2(vec2(20.0, 8.0));
        let controls = 56.0;
        let stage = egui::Rect::from_min_max(area.min, area.max - vec2(0.0, controls));
        let mut toggle = false;
        if let Some(t) = &self.texture {
            let s = t.resolution_vec2();
            let k = (stage.width() / s.x).min(stage.height() / s.y).min(2.0);
            let rect = egui::Rect::from_center_size(stage.center(), s * k);
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
            egui::Image::new((t.id(), s))
                .corner_radius(radius(10.0))
                .paint_at(ui, rect);
            toggle = ui
                .interact(rect, ui.scope_id().with("stage"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked();
        } else {
            let center = stage.center();
            ui.painter()
                .circle_filled(center, 58.0, c::secondary_container());
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                crate::lucide::glyph("music").unwrap_or(' '),
                crate::lucide::font(46.0),
                c::on_secondary_container(),
            );
            ui.painter().text(
                center + vec2(0.0, 84.0),
                Align2::CENTER_CENTER,
                name,
                FontId::new(16.0, crate::theme::semibold()),
                c::on_surface(),
            );
        }
        let bar = egui::Rect::from_min_max(area.max - vec2(area.width(), controls - 8.0), area.max);
        let mut seek = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                ui.painter().circle_filled(r.center(), 20.0, c::primary());
                if self.playing() {
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        crate::lucide::glyph("pause").unwrap_or('‖'),
                        crate::lucide::font(18.0),
                        c::on_primary(),
                    );
                } else {
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        icons::PLAY_ARROW,
                        icon_font(true, 24.0),
                        c::on_primary(),
                    );
                }
                toggle |= resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(if self.playing() {
                        "Pause (Space)"
                    } else {
                        "Play (Space)"
                    })
                    .clicked();
                ui.add_space(8.0);
                let mut at = self.seeking.unwrap_or_else(|| self.position());
                ui.label(RichText::new(clock(at)).monospace().size(12.5));
                ui.spacing_mut().slider_width = (ui.available_width() - 210.0).max(60.0);
                let s = ui.add(
                    egui::Slider::new(&mut at, 0.0..=self.duration().max(0.1)).show_value(false),
                );
                if s.dragged() {
                    self.seeking = Some(at);
                } else if s.drag_stopped() || s.changed() {
                    self.seeking = None;
                    seek = Some(at);
                }
                ui.label(
                    RichText::new(clock(self.duration()))
                        .monospace()
                        .size(12.5)
                        .color(c::on_surface_variant()),
                );
                ui.spacing_mut().slider_width = 80.0;
                let v = ui
                    .add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false))
                    .on_hover_text("Volume");
                // ffplay takes the volume only at its start.
                if v.drag_stopped() && self.playing() {
                    seek = Some(self.position());
                }
            },
        );
        if ui.ctx().memory(|m| m.focused().is_none()) {
            toggle |= ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space));
        }
        if let Some(t) = seek {
            self.seek(&ctx, t);
        } else if toggle {
            if self.playing() {
                self.pause()
            } else {
                self.play(&ctx)
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_times() {
        assert_eq!(fit(1920, 1080), (1280, 720));
        assert_eq!(fit(321, 241), (322, 242)); // even numbers
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    #[test]
    #[ignore = "needs ffmpeg"]
    fn plays_pauses_and_seeks() {
        let dir = std::env::temp_dir().join(format!("probook-player-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("a b.mp4");
        let made = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=red:s=320x240:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=320x240:d=2",
                "-filter_complex",
                "[0][1]concat=n=2",
            ])
            .arg(&file)
            .status();
        assert!(made.is_ok_and(|s| s.success()));
        let ctx = egui::Context::default();
        let mut p = Player::new(&ctx, &file);
        let wait = |p: &mut Player, what: &dyn Fn(&Player) -> bool| {
            let end = Instant::now() + std::time::Duration::from_secs(10);
            while !what(p) {
                assert!(Instant::now() < end);
                p.update(&ctx);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(&mut p, &|p| p.texture.is_some());
        assert!((p.duration() - 3.0).abs() < 0.2);
        assert!(!p.playing() && p.position() == 0.0);
        p.play(&ctx);
        wait(&mut p, &|p| p.position() > 0.5);
        p.pause();
        let at = p.position();
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert_eq!(p.position(), at);
        p.seek(&ctx, 2.8);
        assert!(!p.playing());
        p.play(&ctx);
        wait(&mut p, &|p| !p.playing()); // stops at the end
        assert!((p.position() - p.duration()).abs() < 0.01);
        assert!(probe(&dir.join("missing.mp4")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
