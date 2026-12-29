//! Editing helpers of the code editor: comment toggle, duplicate and move lines, auto-closing pairs.
use eframe::egui::{
    self, Event, Id, Key, Modifiers,
    text::{CCursor, CCursorRange},
};

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Line comment marker for a file extension, if the language has one.
pub fn comment_prefix(lang: &str) -> Option<&'static str> {
    match lang.to_lowercase().as_str() {
        "py" | "sh" | "bash" | "zsh" | "fish" | "rb" | "toml" | "yaml" | "yml" | "ini" | "conf"
        | "cfg" | "ex" | "exs" | "ps1" | "dockerfile" | "makefile" | "r" | "pl" => Some("#"),
        "sql" | "lua" | "hs" | "elm" => Some("--"),
        "html" | "htm" | "xml" | "md" | "markdown" | "css" | "json" | "txt" => None,
        _ => Some("//"),
    }
}

/// Byte range of the lines touched by the chars `a..b`.
fn line_span(text: &str, a: usize, b: usize) -> (usize, usize) {
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    // A selection that ends right after a line break does not touch the next line.
    let bb_eff = if bb > ba && text[..bb].ends_with('\n') {
        bb - 1
    } else {
        bb
    };
    let first = text[..ba].rfind('\n').map_or(0, |p| p + 1);
    let last = text[bb_eff..].find('\n').map_or(text.len(), |p| bb_eff + p);
    (first, last)
}

pub fn toggle_comment(text: &mut String, a: usize, b: usize, marker: &str) -> (usize, usize) {
    let (first, last) = line_span(text, a, b);
    let block = text[first..last].to_string();
    let lines: Vec<&str> = block.split('\n').collect();
    let active: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let remove = !active.is_empty() && active.iter().all(|l| l.trim_start().starts_with(marker));
    let indent = active
        .iter()
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut out: Vec<String> = Vec::new();
    let (mut d_first, mut d_total) = (0i64, 0i64);
    for (n, line) in lines.iter().enumerate() {
        let new = if line.trim().is_empty() {
            line.to_string()
        } else if remove {
            let at = line.len() - line.trim_start().len();
            let rest = &line[at + marker.len()..];
            format!("{}{}", &line[..at], rest.strip_prefix(' ').unwrap_or(rest))
        } else {
            format!("{}{marker} {}", &line[..indent], &line[indent..])
        };
        let d = new.chars().count() as i64 - line.chars().count() as i64;
        if n == 0 {
            d_first = d;
        }
        d_total += d;
        out.push(new);
    }
    text.replace_range(first..last, &out.join("\n"));
    let shift = |i: usize, d: i64| (i as i64 + d).max(0) as usize;
    (shift(a, d_first), shift(b, d_total))
}

pub fn duplicate_lines(text: &mut String, a: usize, b: usize) -> (usize, usize) {
    let (first, last) = line_span(text, a, b);
    let block = text[first..last].to_string();
    text.insert_str(last, &format!("\n{block}"));
    let len = block.chars().count() + 1;
    (a + len, b + len)
}

pub fn move_lines(text: &mut String, a: usize, b: usize, up: bool) -> Option<(usize, usize)> {
    let (first, last) = line_span(text, a, b);
    let block = text[first..last].to_string();
    if up {
        if first == 0 {
            return None;
        }
        let prev_start = text[..first - 1].rfind('\n').map_or(0, |p| p + 1);
        let prev = text[prev_start..first - 1].to_string();
        text.replace_range(prev_start..last, &format!("{block}\n{prev}"));
        let d = prev.chars().count() + 1;
        Some((a - d, b - d))
    } else {
        if last >= text.len() {
            return None;
        }
        let next_end = text[last + 1..]
            .find('\n')
            .map_or(text.len(), |p| last + 1 + p);
        let next = text[last + 1..next_end].to_string();
        text.replace_range(first..next_end, &format!("{next}\n{block}"));
        let d = next.chars().count() + 1;
        Some((a + d, b + d))
    }
}

/// Auto-closing brackets and quotes. Returns the new selection when the typed character was handled.
pub fn pair(text: &mut String, a: usize, b: usize, ch: char) -> Option<(usize, usize)> {
    let close = match ch {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' | '\'' | '`' => ch,
        ')' | ']' | '}' => {
            // Typing the closer in front of the same closer just steps over it.
            return (a == b && text[byte_at(text, a)..].starts_with(ch)).then_some((a + 1, a + 1));
        }
        _ => return None,
    };
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    if a != b {
        let selected = text[ba..bb].to_string();
        text.replace_range(ba..bb, &format!("{ch}{selected}{close}"));
        return Some((a + 1, b + 1));
    }
    let quote = matches!(ch, '"' | '\'' | '`');
    if quote {
        if text[ba..].starts_with(ch) {
            return Some((a + 1, a + 1));
        }
        // No pair inside a word (don't, it's) or right after another quote.
        if text[..ba]
            .chars()
            .last()
            .is_some_and(|p| p.is_alphanumeric() || p == ch)
        {
            return None;
        }
    }
    // Only close when the next character cannot be part of an expression.
    if text[ba..]
        .chars()
        .next()
        .is_some_and(|n| n.is_alphanumeric())
    {
        return None;
    }
    text.insert_str(ba, &format!("{ch}{close}"));
    Some((a + 1, a + 1))
}

/// The identifier around a char position: (start, end, text). Letters, digits, `_` and `$`.
pub fn word_at(text: &str, idx: usize) -> Option<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let is = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut i = idx.min(chars.len());
    if i == chars.len() || !is(chars[i]) {
        i = i.checked_sub(1).filter(|j| is(chars[*j]))?;
    }
    let (mut s, mut e) = (i, i + 1);
    while s > 0 && is(chars[s - 1]) {
        s -= 1;
    }
    while e < chars.len() && is(chars[e]) {
        e += 1;
    }
    Some((s, e, chars[s..e].iter().collect()))
}

/// Applies the shortcuts and typed pairs to the focused editor. True if the text changed.
pub fn handle(ctx: &egui::Context, id: Id, text: &mut String, lang: &str) -> bool {
    if !ctx.memory(|m| m.has_focus(id)) {
        return false;
    }
    let Some(mut state) = egui::TextEdit::load_state(ctx, id) else {
        return false;
    };
    let Some(range) = state.cursor.char_range() else {
        return false;
    };
    let (mut a, mut b) = (
        usize::from(range.primary.index),
        usize::from(range.secondary.index),
    );
    let reversed = a > b;
    if reversed {
        std::mem::swap(&mut a, &mut b);
    }
    let mut changed = false;
    let (comment, dup, up, down) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Slash)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Slash),
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D)
                || i.consume_key(Modifiers::COMMAND, Key::D),
            i.consume_key(Modifiers::ALT, Key::ArrowUp),
            i.consume_key(Modifiers::ALT, Key::ArrowDown),
        )
    });
    if comment && let Some(marker) = comment_prefix(lang) {
        (a, b) = toggle_comment(text, a, b, marker);
        changed = true;
    }
    if dup {
        (a, b) = duplicate_lines(text, a, b);
        changed = true;
    }
    if (up || down)
        && let Some(r) = move_lines(text, a, b, up)
    {
        (a, b) = r;
        changed = true;
    }
    // Typed brackets and quotes.
    let typed: Vec<(usize, char)> = ctx.input(|i| {
        i.events
            .iter()
            .enumerate()
            .filter_map(|(n, e)| match e {
                Event::Text(s) => Some((n, s.chars().next().filter(|_| s.chars().count() == 1)?)),
                _ => None,
            })
            .take(1)
            .collect()
    });
    let mut consumed: Vec<usize> = Vec::new();
    // Only the first typed character of a frame: later ones depend on where the caret ends up.
    for (n, ch) in typed.into_iter().take(1) {
        if let Some(r) = pair(text, a, b, ch) {
            (a, b) = r;
            consumed.push(n);
            changed = true;
        }
    }
    if !consumed.is_empty() {
        ctx.input_mut(|i| {
            let mut n = 0;
            i.events.retain(|_| {
                n += 1;
                !consumed.contains(&(n - 1))
            });
        });
    }
    if changed {
        let (p, s) = if reversed { (b, a) } else { (a, b) };
        state.cursor.set_char_range(Some(CCursorRange {
            primary: CCursor::new(p),
            secondary: CCursor::new(s),
            h_pos: None,
        }));
        state.store(ctx, id);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_toggle_both_ways() {
        let mut t = "a = 1\n    b = 2".to_string();
        let (a, b) = toggle_comment(&mut t, 0, 14, "#");
        assert_eq!(t, "# a = 1\n#     b = 2");
        assert_eq!((a, b), (2, 18));
        let mut t = "# x\n# y".to_string();
        toggle_comment(&mut t, 0, 7, "#");
        assert_eq!(t, "x\ny");
    }

    #[test]
    fn duplicate_and_move() {
        let mut t = "one\ntwo\nthree".to_string();
        let (a, _) = duplicate_lines(&mut t, 4, 4);
        assert_eq!(t, "one\ntwo\ntwo\nthree");
        assert_eq!(a, 8);
        let mut t = "one\ntwo\nthree".to_string();
        assert_eq!(move_lines(&mut t, 4, 4, true), Some((0, 0)));
        assert_eq!(t, "two\none\nthree");
        assert_eq!(move_lines(&mut t, 4, 4, false), Some((10, 10)));
        assert_eq!(t, "two\nthree\none");
        assert!(move_lines(&mut t, 0, 0, true).is_none());
    }

    #[test]
    fn words() {
        assert_eq!(word_at("x = rabatt(2)", 6), Some((4, 10, "rabatt".into())));
        assert_eq!(word_at("x = rabatt(2)", 10), Some((4, 10, "rabatt".into())));
        assert_eq!(word_at("a  b", 1), Some((0, 1, "a".into())));
        assert_eq!(word_at("   ", 1), None);
    }

    #[test]
    fn pairs() {
        let mut t = "f".to_string();
        assert_eq!(pair(&mut t, 1, 1, '('), Some((2, 2)));
        assert_eq!(t, "f()");
        assert_eq!(pair(&mut t, 2, 2, ')'), Some((3, 3)));
        assert_eq!(t, "f()");
        let mut t = "don".to_string();
        assert_eq!(pair(&mut t, 3, 3, '\''), None);
        let mut t = "x".to_string();
        assert_eq!(pair(&mut t, 0, 1, '"'), Some((1, 2)));
        assert_eq!(t, "\"x\"");
    }
}
