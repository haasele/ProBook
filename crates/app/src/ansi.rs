//! Colors and styles (ANSI escape codes) in the output of programs.
use crate::theme::c;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontId, Stroke};
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Paint {
    #[default]
    Default,
    Index(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Look {
    fg: Paint,
    bg: Paint,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    inverse: bool,
}

impl Look {
    /// Applies the numbers of one `ESC[…m`.
    fn apply(&mut self, codes: &str) {
        let mut n = codes
            .split([';', ':'])
            .map(|p| p.parse::<u16>().unwrap_or(0));
        while let Some(code) = n.next() {
            match code {
                0 => *self = Look::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 => self.underline = true,
                7 => self.inverse = true,
                9 => self.strike = true,
                22 => (self.bold, self.dim) = (false, false),
                23 => self.italic = false,
                24 => self.underline = false,
                27 => self.inverse = false,
                29 => self.strike = false,
                30..=37 => self.fg = Paint::Index((code - 30) as u8),
                39 => self.fg = Paint::Default,
                40..=47 => self.bg = Paint::Index((code - 40) as u8),
                49 => self.bg = Paint::Default,
                90..=97 => self.fg = Paint::Index((code - 82) as u8),
                100..=107 => self.bg = Paint::Index((code - 92) as u8),
                38 | 48 => {
                    let mut byte = || n.next().unwrap_or(0).min(255) as u8;
                    let paint = match byte() {
                        5 => Paint::Index(byte()),
                        2 => Paint::Rgb(byte(), byte(), byte()),
                        _ => continue,
                    };
                    if code == 38 {
                        self.fg = paint
                    } else {
                        self.bg = paint
                    }
                }
                _ => {}
            }
        }
    }

    fn format(&self, font: &FontId, line: f32) -> TextFormat {
        let dark = c::is_dark();
        let color = |p: Paint, default: Color32| match p {
            Paint::Default => default,
            Paint::Index(i) => crate::terminal::ansi(i, dark),
            Paint::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        };
        // There is no bold code font: bold means the brighter shade, like in many terminals.
        let fg = match self.fg {
            Paint::Index(i @ 0..=7) if self.bold && dark => Paint::Index(i + 8),
            p => p,
        };
        let mut fg = color(
            fg,
            if self.bold {
                c::on_surface()
            } else {
                c::on_surface().gamma_multiply(0.85)
            },
        );
        let mut bg = color(self.bg, Color32::TRANSPARENT);
        if self.inverse {
            (fg, bg) = (
                if self.bg == Paint::Default {
                    c::overlay()
                } else {
                    bg
                },
                fg,
            );
        }
        if self.dim {
            fg = fg.gamma_multiply(0.65);
        }
        let stroke = |on: bool| Stroke::new(if on { 1.0 } else { 0.0 }, fg);
        TextFormat {
            font_id: font.clone(),
            color: fg,
            background: bg,
            italics: self.italic,
            underline: stroke(self.underline),
            strikethrough: stroke(self.strike),
            line_height: Some(line),
            ..Default::default()
        }
    }
}

/// Splits text into runs of one look. Other escape codes (cursor, titles, links) are dropped.
fn runs(text: &str) -> Vec<(String, Look)> {
    let mut out: Vec<(String, Look)> = Vec::new();
    let mut look = Look::default();
    let mut put = |ch: char, look: Look| match out.last_mut() {
        Some((s, l)) if *l == look => s.push(ch),
        _ => out.push((ch.to_string(), look)),
    };
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '\x1b' => match it.next() {
                Some('[') => {
                    let mut codes = String::new();
                    let end = loop {
                        match it.next() {
                            Some(c @ '@'..='~') => break Some(c),
                            Some(c) => codes.push(c),
                            None => break None,
                        }
                    };
                    if end == Some('m') {
                        look.apply(&codes);
                    }
                }
                // Title or link: up to BEL or ESC \.
                Some(']') => {
                    while let Some(c) = it.next() {
                        if c == '\x07' || (c == '\x1b' && it.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' | '\t' => put(ch, look),
            c if c.is_control() => {}
            c => put(c, look),
        }
    }
    out
}

/// What is left on each line after carriage returns (progress bars redraw their line).
fn settle(text: &str) -> String {
    let line = |l: &str| {
        l.trim_end_matches('\r')
            .rsplit('\r')
            .next()
            .unwrap_or_default()
            .to_string()
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// Text ready to draw. Remembers recent results, since an open note asks for them every frame.
pub fn job(text: &str, size: f32, line: f32) -> Arc<LayoutJob> {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static CACHE: RefCell<std::collections::HashMap<u64, Arc<LayoutJob>>> = RefCell::default();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (
        text,
        size.to_bits(),
        c::on_surface().to_array(),
        c::is_dark(),
    )
        .hash(&mut h);
    let key = h.finish();
    if let Some(hit) = CACHE.with_borrow(|m| m.get(&key).cloned()) {
        return hit;
    }
    let font = FontId::monospace(size);
    let mut job = LayoutJob::default();
    for (s, look) in runs(&settle(text)) {
        job.append(&s, 0.0, look.format(&font, line));
    }
    let job = Arc::new(job);
    CACHE.with_borrow_mut(|m| {
        if m.len() > 60 {
            m.clear();
        }
        m.insert(key, job.clone());
    });
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colors_and_drops_the_rest() {
        let r = runs(
            "a\x1b[1;32mb\x1b[0m\x1b[38;5;200mc\x1b[38;2;1;2;3md\x1b[39m\x1b]8;;http://x\x1b\\e\x1b]8;;\x1b\\\x1b[2K",
        );
        let text: String = r.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(text, "abcde");
        assert_eq!((r[1].1.fg, r[1].1.bold), (Paint::Index(2), true));
        assert_eq!(
            (r[2].1.fg, r[3].1.fg, r[4].1),
            (Paint::Index(200), Paint::Rgb(1, 2, 3), Look::default())
        );
        assert_eq!(runs("x\x1b[3").len(), 1); // cut off in the middle
    }

    #[test]
    fn progress_bars_keep_their_last_state() {
        assert_eq!(settle("10%\r50%\r100%\r\nok"), "100%\nok");
    }
}
