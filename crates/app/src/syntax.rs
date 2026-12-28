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

/// Highlights `code` for a language name or file extension ("ts", "bash", "Dockerfile", …).
pub fn highlight(code: &str, lang: &str) -> Rc<Lines> {
    thread_local! {
        static CACHE: RefCell<HashMap<u64, Rc<Lines>>> = RefCell::new(HashMap::new());
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (code, lang, c::get().syntax).hash(&mut h);
    let key = h.finish();
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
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
            Ok(ranges) => ranges
                .into_iter()
                .map(|(style, text)| Span {
                    text: text.trim_end_matches(['\n', '\r']).to_string(),
                    color: Color32::from_rgb(style.foreground.r, style.foreground.g, style.foreground.b),
                    italic: style.font_style.contains(FontStyle::ITALIC),
                })
                .filter(|s| !s.text.is_empty())
                .collect(),
            Err(_) => vec![Span { text: line.trim_end_matches('\n').to_string(), color: c::on_surface(), italic: false }],
        };
        lines.push(spans);
    }
    if code.ends_with('\n') || code.is_empty() {
        lines.push(Vec::new());
    }
    let rc = Rc::new(lines);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 48 {
            c.clear();
        }
        c.insert(key, rc.clone());
    });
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
            job.append("\n", 0.0, mono(size, c::on_surface(), false, Color32::TRANSPARENT));
        }
    }
    job
}
