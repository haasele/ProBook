//! Syntax highlighting for every language bat knows (TypeScript, TOML, Dockerfile, …), shared by
//! the file editor, fenced code in notes and the code cards in the preview.
use crate::theme::c;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontFamily, FontId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

#[derive(Clone)]
pub struct Span {
    pub text: String,
    pub color: Color32,
    pub italic: bool,
}

pub type Lines = Vec<Vec<Span>>;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

fn theme_for(name: &str) -> &'static Theme {
    use two_face::theme::EmbeddedThemeName as T;
    static SET: OnceLock<two_face::theme::EmbeddedLazyThemeSet> = OnceLock::new();
    let set = SET.get_or_init(two_face::theme::extra);
    set.get(match name {
        "Nord" => T::Nord,
        "CatppuccinLatte" => T::CatppuccinLatte,
        "OneHalfLight" => T::OneHalfLight,
        "SolarizedLight" => T::SolarizedLight,
        _ => T::CatppuccinMocha,
    })
}

/// Highlighted code in two generations: what a whole generation did not use is dropped.
/// Everything on screen stays, however many blocks a page has.
#[derive(Default)]
struct Cache {
    fresh: HashMap<u64, (Rc<Lines>, usize)>,
    old: HashMap<u64, (Rc<Lines>, usize)>,
    /// Bytes of code in `fresh`.
    size: usize,
}

impl Cache {
    /// Bytes of code per generation. While typing, every version of a file is an entry.
    const LIMIT: usize = 1_000_000;

    fn get(&mut self, key: u64) -> Option<Rc<Lines>> {
        if let Some((lines, _)) = self.fresh.get(&key) {
            return Some(Rc::clone(lines));
        }
        let (lines, size) = self.old.remove(&key)?;
        self.insert(key, Rc::clone(&lines), size);
        Some(lines)
    }

    fn insert(&mut self, key: u64, lines: Rc<Lines>, size: usize) {
        if self.size + size > Self::LIMIT && !self.fresh.is_empty() {
            self.old = std::mem::take(&mut self.fresh);
            self.size = 0;
        }
        self.size += size;
        self.fresh.insert(key, (lines, size));
    }
}

/// One line's spans without its line break. Neighbours that look the same become one span: the
/// layout walks through all of them in every frame.
fn merged(ranges: &[(syntect::highlighting::Style, &str)]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for (style, text) in ranges {
        let text = text.trim_end_matches(['\n', '\r']);
        if text.is_empty() {
            continue;
        }
        let color = Color32::from_rgb(style.foreground.r, style.foreground.g, style.foreground.b);
        let italic = style.font_style.contains(FontStyle::ITALIC);
        match spans.last_mut() {
            // Blanks have no colour of their own.
            Some(last)
                if (last.color, last.italic) == (color, italic) || text.trim().is_empty() =>
            {
                last.text.push_str(text);
            }
            _ => spans.push(Span {
                text: text.to_string(),
                color,
                italic,
            }),
        }
    }
    spans
}

/// Highlights `code` for a language name or file extension ("ts", "bash", "Dockerfile", …).
pub fn highlight(code: &str, lang: &str) -> Rc<Lines> {
    thread_local! {
        static CACHE: RefCell<Cache> = RefCell::default();
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (code, lang, c::get().syntax).hash(&mut h);
    let key = h.finish();
    if let Some(hit) = CACHE.with(|c| c.borrow_mut().get(key)) {
        return hit;
    }
    let (syntaxes, theme) = (syntaxes(), theme_for(c::get().syntax));
    let syntax = syntaxes
        .find_syntax_by_token(lang)
        .or_else(|| syntaxes.find_syntax_by_extension(lang))
        .unwrap_or_else(|| syntaxes.find_syntax_plain_text());
    let mut hl = HighlightLines::new(syntax, theme);
    if lang.eq_ignore_ascii_case("php") && !code.contains("<?") {
        // Snippets usually lack the opening tag; without it everything counts as HTML.
        let _ = hl.highlight_line("<?php\n", syntaxes);
    }
    let mut lines: Lines = Vec::new();
    for line in LinesWithEndings::from(code) {
        let spans = match hl.highlight_line(line, syntaxes) {
            Ok(ranges) => merged(&ranges),
            Err(_) => vec![Span {
                text: line.trim_end_matches('\n').to_string(),
                color: c::on_surface(),
                italic: false,
            }],
        };
        lines.push(spans);
    }
    if code.ends_with('\n') || code.is_empty() {
        lines.push(Vec::new());
    }
    let rc = Rc::new(lines);
    CACHE.with(|c| c.borrow_mut().insert(key, rc.clone(), code.len()));
    rc
}

pub fn mono(size: f32, color: Color32, italic: bool, background: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::new(size, FontFamily::Monospace),
        color,
        italics: italic,
        background,
        line_height: Some(size * 1.55),
        ..Default::default()
    }
}

/// Appends highlighted line `n` (without line break) to `job`.
pub fn append_line(job: &mut LayoutJob, lines: &Lines, n: usize, size: f32, background: Color32) {
    if let Some(spans) = lines.get(n) {
        if spans.is_empty() {
            job.append("", 0.0, mono(size, c::on_surface(), false, background));
        }
        for s in spans {
            job.append(&s.text, 0.0, mono(size, s.color, s.italic, background));
        }
    }
}

/// Whole text as a code layout (used by the file editor and the preview cards).
pub fn code_job(code: &str, lang: &str, size: f32, wrap_width: f32) -> LayoutJob {
    let lines = highlight(code, lang);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let count = code.split('\n').count();
    for n in 0..count {
        append_line(&mut job, &lines, n, size, Color32::TRANSPARENT);
        if n + 1 < count {
            // The break belongs to the text before it; a section of its own would only cost time.
            job.text.push('\n');
            let end = job.text.len();
            if let Some(last) = job.sections.last_mut() {
                last.byte_range.end = end.into();
            }
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_block_of_a_long_page() {
        let code = |i: usize| format!("def f{i}(x):\n    return x\n");
        let first: Vec<_> = (0..200).map(|i| highlight(&code(i), "py")).collect();
        for (i, lines) in first.iter().enumerate() {
            assert!(Rc::ptr_eq(lines, &highlight(&code(i), "py")), "block {i}");
        }
    }

    #[test]
    fn cache_drops_what_is_no_longer_used() {
        let mut cache = Cache::default();
        for key in 0..50 {
            cache.insert(key, Rc::default(), Cache::LIMIT / 4);
            assert!(cache.get(0).is_some(), "still in use at {key}");
        }
        assert!(cache.get(10).is_none());
        assert!(cache.fresh.len() + cache.old.len() <= 8);
    }

    #[test]
    fn layout_has_the_whole_text_and_few_sections() {
        let code = "fn a() {\n\n    let x = 1;\r\n}\n";
        let job = code_job(code, "rs", 14.0, f32::INFINITY);
        assert_eq!(job.text, code.replace('\r', ""));
        let mut end = 0;
        for s in &job.sections {
            assert_eq!(usize::from(s.byte_range.start), end);
            end = s.byte_range.end.into();
        }
        assert_eq!(end, job.text.len());
        for line in highlight(code, "rs").iter() {
            assert!(
                line.windows(2)
                    .all(|w| (w[0].color, w[0].italic) != (w[1].color, w[1].italic))
            );
        }
    }
}
