//! Integrated terminal: several shell sessions on pseudo terminals, drawn with egui.
use crate::app::Gui;
use crate::icons;
use crate::theme::{c, radius, semibold};
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Color32, Event, EventFilter, FontFamily, FontId, Key, Modifiers, RichText, Sense, pos2,
    vec2,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SCROLLBACK: usize = 5000;

pub struct Session {
    pub title: String,
    parser: Arc<Mutex<vt100::Parser>>,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    alive: Arc<AtomicBool>,
    size: (u16, u16),
    /// Selection as (row, col) of both ends, in screen coordinates.
    selection: Option<((u16, u16), (u16, u16))>,
    scroll_carry: f32,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n.max(1)).unwrap_or(NonZeroU16::MIN)
}

impl Session {
    fn spawn(ctx: &egui::Context, shell: &str, dir: &Path) -> anyhow::Result<Session> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(dir);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let parser = Arc::new(Mutex::new(vt100::Parser::new(nz(24), nz(80), SCROLLBACK)));
        let alive = Arc::new(AtomicBool::new(true));
        let (p, a, ctx) = (parser.clone(), alive.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut parser) = p.lock() {
                    parser.process(&buf[..n]);
                }
                ctx.request_repaint();
            }
            a.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
        let title = Path::new(shell)
            .file_name()
            .map_or_else(|| shell.to_string(), |n| n.to_string_lossy().into_owned());
        Ok(Session {
            title,
            parser,
            writer,
            master: pair.master,
            child,
            alive,
            size: (24, 80),
            selection: None,
            scroll_carry: 0.0,
        })
    }

    fn send(&mut self, bytes: &[u8]) {
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    fn resize(&mut self, rows: u16, cols: u16) {
        if (rows, cols) != self.size && rows > 0 && cols > 0 {
            self.size = (rows, cols);
            let _ = self.master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
            if let Ok(mut p) = self.parser.lock() {
                p.set_size(nz(rows), nz(cols));
            }
        }
    }
}

#[derive(Default)]
pub struct Terminals {
    pub sessions: Vec<Session>,
    pub active: usize,
    pub error: Option<String>,
    started: bool,
}

/// Login shells installed on this computer: `$SHELL` first, then /etc/shells.
pub fn installed_shells() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        if !s.is_empty() && Path::new(s).is_file() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    };
    if cfg!(windows) {
        for shell in ["pwsh", "powershell", "cmd"] {
            if let Some(p) = crate::platform::in_path(shell) {
                add(&p.to_string_lossy());
            }
        }
        return out;
    }
    if let Ok(s) = std::env::var("SHELL") {
        add(&s);
    }
    if let Ok(list) = std::fs::read_to_string("/etc/shells") {
        for line in list.lines().map(str::trim).filter(|l| l.starts_with('/')) {
            add(line);
        }
    }
    out
}

pub fn ansi(i: u8, dark: bool) -> Color32 {
    const DARK: [(u8, u8, u8); 16] = [
        (0x1d, 0x1f, 0x21),
        (0xf2, 0x8b, 0x82),
        (0x81, 0xc9, 0x95),
        (0xfd, 0xd6, 0x63),
        (0x8a, 0xb4, 0xf8),
        (0xc5, 0x8a, 0xf9),
        (0x78, 0xd9, 0xec),
        (0xdc, 0xdc, 0xdc),
        (0x5f, 0x63, 0x68),
        (0xff, 0xa8, 0xa0),
        (0xa8, 0xe0, 0xb5),
        (0xff, 0xe3, 0x8d),
        (0xaa, 0xc9, 0xff),
        (0xd9, 0xaf, 0xff),
        (0xa0, 0xe8, 0xf5),
        (0xff, 0xff, 0xff),
    ];
    const LIGHT: [(u8, u8, u8); 16] = [
        (0x20, 0x21, 0x24),
        (0xb3, 0x26, 0x1e),
        (0x1e, 0x7a, 0x3a),
        (0x9a, 0x67, 0x00),
        (0x1a, 0x5f, 0xb4),
        (0x7b, 0x3f, 0xb3),
        (0x0b, 0x7d, 0x8c),
        (0x80, 0x84, 0x88),
        (0x5f, 0x63, 0x68),
        (0xd9, 0x3a, 0x30),
        (0x2a, 0x9a, 0x4f),
        (0xb5, 0x7d, 0x00),
        (0x2b, 0x7a, 0xe0),
        (0x93, 0x58, 0xd4),
        (0x14, 0x9a, 0xac),
        (0xa0, 0xa4, 0xa8),
    ];
    match i {
        0..=15 => {
            let (r, g, b) = if dark {
                DARK[i as usize]
            } else {
                LIGHT[i as usize]
            };
            Color32::from_rgb(r, g, b)
        }
        16..=231 => {
            let n = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Color32::from_rgb(v, v, v)
        }
    }
}

fn color(col: vt100::Color, default: Color32, dark: bool) -> Color32 {
    match col {
        vt100::Color::Default => default,
        vt100::Color::Idx(i) => ansi(i, dark),
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

/// Bytes a key press sends to the shell.
fn key_bytes(key: Key, m: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let csi = |final_byte: char| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{final_byte}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if modifier > 1 {
            format!("\x1b[{n};{modifier}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    Some(match key {
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => vec![0x7f],
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::Escape => vec![0x1b],
        Key::ArrowUp => csi('A'),
        Key::ArrowDown => csi('B'),
        Key::ArrowRight => csi('C'),
        Key::ArrowLeft => csi('D'),
        Key::Home => csi('H'),
        Key::End => csi('F'),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Delete => tilde(3),
        Key::Insert => tilde(2),
        Key::F1 => b"\x1bOP".to_vec(),
        Key::F2 => b"\x1bOQ".to_vec(),
        Key::F3 => b"\x1bOR".to_vec(),
        Key::F4 => b"\x1bOS".to_vec(),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        Key::Space if m.ctrl => vec![0],
        k if m.ctrl && !m.shift => {
            let name = k.name();
            let b = name.as_bytes();
            if b.len() == 1 && b[0].is_ascii_uppercase() {
                vec![b[0] - b'A' + 1]
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

impl Gui {
    fn new_session(&mut self, ctx: &egui::Context, shell: &str) {
        let dir = std::path::PathBuf::from(&self.vault);
        let dir = if dir.is_dir() {
            dir
        } else {
            crate::platform::home()
        };
        match Session::spawn(ctx, shell, &dir) {
            Ok(s) => {
                self.term.sessions.push(s);
                self.term.active = self.term.sessions.len() - 1;
                self.term.error = None;
            }
            Err(e) => self.term.error = Some(format!("Could not start {shell}: {e}")),
        }
    }

    /// Opens a new session in a folder and types a command into it.
    pub fn run_in_terminal(&mut self, dir: &Path, command: Option<&str>) {
        let ctx = self.context().clone();
        let shell = installed_shells()
            .into_iter()
            .next()
            .unwrap_or_else(|| "/bin/sh".into());
        self.term.started = true;
        match Session::spawn(&ctx, &shell, dir) {
            Ok(mut s) => {
                if let Some(name) = dir.file_name() {
                    s.title = format!("{} in {}", s.title, name.to_string_lossy());
                }
                if let Some(c) = command {
                    s.send(format!("{c}\r").as_bytes());
                }
                self.term.sessions.push(s);
                self.term.active = self.term.sessions.len() - 1;
                self.term.error = None;
            }
            Err(e) => self.term.error = Some(format!("Could not start {shell}: {e}")),
        }
        self.open(crate::app::Doc::Terminal);
    }

    pub fn terminal_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.term.started {
            self.term.started = true;
            let shell = installed_shells()
                .into_iter()
                .next()
                .unwrap_or_else(|| "/bin/sh".into());
            self.new_session(&ctx, &shell);
        }
        let mut close: Option<usize> = None;
        let mut spawn: Option<String> = None;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, s) in self.term.sessions.iter().enumerate() {
                let alive = s.alive.load(Ordering::Relaxed);
                let label = format!("{} {}", i + 1, s.title);
                if widgets::chip_toggle(
                    ui,
                    &if alive {
                        label
                    } else {
                        format!("{label} (exited)")
                    },
                    i == self.term.active,
                )
                .clicked()
                {
                    self.term.active = i;
                }
            }
            let plus = widgets::icon_button_sm(
                ui,
                icons::ADD,
                "New session (choose a shell)",
                Kind::Tonal,
            );
            egui::Popup::menu(&plus).show(|ui| {
                widgets::menu(ui, widgets::MENU);
                for shell in installed_shells() {
                    let name = Path::new(&shell)
                        .file_name()
                        .map_or(shell.clone(), |n| n.to_string_lossy().into_owned());
                    if widgets::menu_item(
                        ui,
                        icons::TERMINAL,
                        &format!("{name}  ·  {shell}"),
                        false,
                    )
                    .clicked()
                    {
                        spawn = Some(shell);
                        ui.close();
                    }
                }
            });
            if !self.term.sessions.is_empty()
                && widgets::icon_button_sm(ui, icons::CLOSE, "Close this session", Kind::Standard)
                    .clicked()
            {
                close = Some(self.term.active);
            }
        });
        ui.add_space(8.0);
        if let Some(e) = &self.term.error {
            ui.label(RichText::new(e).color(c::error()));
        }
        if let Some(i) = close {
            self.term.sessions.remove(i);
            self.term.active = self
                .term
                .active
                .min(self.term.sessions.len().saturating_sub(1));
        }
        if let Some(shell) = spawn {
            self.new_session(&ctx, &shell);
        }
        let area = ui.available_rect_before_wrap().shrink2(vec2(14.0, 0.0));
        let area = egui::Rect::from_min_max(area.min, area.max - vec2(0.0, 14.0));
        let Some(session) = self.term.sessions.get_mut(self.term.active) else {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No session. Press + to start a shell.")
                        .color(c::on_surface_variant()),
                )
            });
            return;
        };
        draw_session(ui, area, session);
    }
}

fn draw_session(ui: &mut egui::Ui, outer: egui::Rect, s: &mut Session) {
    let dark = c::is_dark();
    let (default_fg, default_bg) = (c::on_surface(), c::surface());
    ui.painter().rect_filled(outer, radius(16.0), default_bg);
    let rect = outer.shrink(10.0);
    let font = FontId::new(
        crate::settings::code_size().max(11.0),
        FontFamily::Monospace,
    );
    let probe = ui
        .painter()
        .layout_no_wrap("M".into(), font.clone(), default_fg);
    let (cw, ch) = (probe.size().x, (probe.size().y * 1.12).ceil());
    let cols = (rect.width() / cw).floor().max(1.0) as u16;
    let rows = (rect.height() / ch).floor().max(1.0) as u16;
    s.resize(rows, cols);

    let id = ui.scope_id().with("terminal-input");
    let resp = ui.interact(outer, id, Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    if !ui.memory(|m| m.focused().is_some()) {
        resp.request_focus();
    }
    let focused = resp.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    let cell_at = |p: egui::Pos2| {
        (
            (((p.y - rect.top()) / ch).floor().max(0.0) as u16).min(rows - 1),
            (((p.x - rect.left()) / cw).floor().max(0.0) as u16).min(cols - 1),
        )
    };

    // Selection with the mouse.
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            let a = cell_at(p);
            s.selection = Some((a, a));
        } else if resp.dragged() {
            if let Some((a, _)) = s.selection {
                s.selection = Some((a, cell_at(p)));
            }
        } else if resp.clicked() {
            s.selection = None;
        }
    }
    let selected_text = |s: &Session| -> Option<String> {
        let (a, b) = s.selection?;
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let p = s.parser.lock().ok()?;
        let text = p.screen().contents_between(a.0, a.1, b.0, b.1 + 1);
        (!text.trim().is_empty()).then_some(text)
    };

    // Keyboard input.
    if focused && s.alive.load(Ordering::Relaxed) {
        let (app_cursor, paste_mode) = s
            .parser
            .lock()
            .map(|p| {
                (
                    p.screen().application_cursor(),
                    p.screen().bracketed_paste(),
                )
            })
            .unwrap_or_default();
        let events = ui.input(|i| i.events.clone());
        let mut out: Vec<u8> = Vec::new();
        for e in events {
            match e {
                Event::Text(t) => {
                    out.extend(t.as_bytes());
                }
                Event::Paste(t) => {
                    if paste_mode {
                        out.extend(b"\x1b[200~");
                        out.extend(t.replace("\r\n", "\n").as_bytes());
                        out.extend(b"\x1b[201~");
                    } else {
                        out.extend(t.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
                    }
                }
                Event::Copy => {
                    if let Some(text) = selected_text(s) {
                        ui.ctx().copy_text(text);
                    } else {
                        out.push(3);
                    }
                }
                Event::Cut => out.push(24),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    // Ctrl+C/V/X arrive as Copy/Paste/Cut above.
                    if let Some(b) = key_bytes(key, modifiers, app_cursor) {
                        if modifiers.alt {
                            out.push(0x1b);
                        }
                        out.extend(b);
                    }
                }
                _ => {}
            }
        }
        if !out.is_empty() {
            s.selection = None;
            if let Ok(mut p) = s.parser.lock() {
                p.screen_mut().set_scrollback(0);
            }
            s.send(&out);
        }
    }

    // Scrolling through the history.
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        s.scroll_carry += dy / ch;
        let whole = s.scroll_carry.trunc() as i64;
        if whole != 0 {
            s.scroll_carry -= whole as f32;
            if let Ok(mut p) = s.parser.lock() {
                let now = p.screen().scrollback() as i64;
                p.screen_mut().set_scrollback((now + whole).max(0) as usize);
            }
        }
    }

    // Paint.
    let painter = ui.painter().with_clip_rect(outer);
    if let Ok(p) = s.parser.lock() {
        let screen = p.screen();
        let sel = s
            .selection
            .map(|(a, b)| if a <= b { (a, b) } else { (b, a) });
        for row in 0..rows {
            let y = rect.top() + row as f32 * ch;
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = f32::INFINITY;
            let mut col = 0;
            while col < cols {
                let Some(cell) = screen.cell(row, col) else {
                    break;
                };
                let (mut fg, mut bg) = (
                    color(cell.fgcolor(), default_fg, dark),
                    color(cell.bgcolor(), Color32::TRANSPARENT, dark),
                );
                if cell.inverse() {
                    let back = if bg == Color32::TRANSPARENT {
                        default_bg
                    } else {
                        bg
                    };
                    bg = fg;
                    fg = back;
                }
                if cell.dim() {
                    fg = fg.gamma_multiply(0.65);
                }
                let in_sel = sel.is_some_and(|(a, b)| (row, col) >= a && (row, col) <= b);
                let x = rect.left() + col as f32 * cw;
                let width = if cell.is_wide() { 2.0 * cw } else { cw };
                if in_sel {
                    painter.rect_filled(
                        egui::Rect::from_min_size(pos2(x, y), vec2(width, ch)),
                        0.0,
                        c::primary().gamma_multiply(0.35),
                    );
                } else if bg != Color32::TRANSPARENT {
                    painter.rect_filled(
                        egui::Rect::from_min_size(pos2(x, y), vec2(width, ch)),
                        0.0,
                        bg,
                    );
                }
                if !cell.is_wide_continuation() {
                    let text = if cell.has_contents() {
                        cell.contents()
                    } else {
                        " "
                    };
                    let family = FontFamily::Monospace;
                    if cell.bold() {
                        fg = fg.gamma_multiply(1.0);
                    }
                    let fmt = egui::TextFormat {
                        font_id: FontId::new(font.size, family),
                        color: fg,
                        italics: cell.italic(),
                        underline: if cell.underline() {
                            egui::Stroke::new(1.0, fg)
                        } else {
                            egui::Stroke::NONE
                        },
                        ..Default::default()
                    };
                    job.append(text, 0.0, fmt);
                }
                col += if cell.is_wide() { 2 } else { 1 };
            }
            let galley = painter.layout_job(job);
            painter.galley(
                pos2(rect.left(), y + (ch - galley.size().y) / 2.0),
                galley,
                default_fg,
            );
        }
        if focused && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (cr, cc) = screen.cursor_position();
            let r = egui::Rect::from_min_size(
                pos2(rect.left() + cc as f32 * cw, rect.top() + cr as f32 * ch),
                vec2(cw, ch),
            );
            painter.rect_filled(r, 1.0, c::primary().gamma_multiply(0.85));
            if let Some(cell) = screen.cell(cr, cc).filter(|c| c.has_contents()) {
                painter.text(
                    r.left_center(),
                    egui::Align2::LEFT_CENTER,
                    cell.contents(),
                    font,
                    c::on_primary(),
                );
            }
        }
        if screen.scrollback() > 0 {
            painter.text(
                outer.right_top() + vec2(-16.0, 14.0),
                egui::Align2::RIGHT_TOP,
                format!("↑ {} lines back", screen.scrollback()),
                FontId::new(12.0, semibold()),
                c::on_surface_variant(),
            );
        }
    }
    if !s.alive.load(Ordering::Relaxed) {
        painter.text(
            outer.center_bottom() - vec2(0.0, 18.0),
            egui::Align2::CENTER_BOTTOM,
            "The shell has ended. Close this session or start another one.",
            FontId::new(13.0, FontFamily::Proportional),
            c::on_surface_variant(),
        );
    }
}
