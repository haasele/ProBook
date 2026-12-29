//! Positions and edits. The editor counts chars, the protocol counts lines and UTF-16 units.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Char index → (line, UTF-16 column).
// Cited in [[Development/Language servers]]
pub fn to_lsp(text: &str, idx: usize) -> (usize, usize) {
    let (mut line, mut col) = (0, 0);
    for ch in text.chars().take(idx) {
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf16();
        }
    }
    (line, col)
}

pub fn pos(text: &str, idx: usize) -> Value {
    let (line, character) = to_lsp(text, idx);
    json!({"line": line, "character": character})
}

/// (line, UTF-16 column) → char index; columns past the end of a line stop at its end.
pub fn from_lsp(text: &str, line: usize, col: usize) -> usize {
    let (mut l, mut c) = (0, 0);
    let mut n = 0;
    for ch in text.chars() {
        if l == line && (c >= col || ch == '\n') {
            return n;
        }
        if ch == '\n' {
            l += 1;
            c = 0;
        } else if l == line {
            c += ch.len_utf16();
        }
        n += 1;
    }
    n
}

pub fn point(v: &Value) -> (usize, usize) {
    (
        v["line"].as_u64().unwrap_or(0) as usize,
        v["character"].as_u64().unwrap_or(0) as usize,
    )
}

/// Start and end char index of a protocol range.
pub fn range(text: &str, v: &Value) -> (usize, usize) {
    let (a, b) = (point(&v["start"]), point(&v["end"]));
    let s = from_lsp(text, a.0, a.1);
    (s, from_lsp(text, b.0, b.1).max(s))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Protocol text edits as char ranges of `text` (also reads insert/replace edits).
pub fn edits(text: &str, list: &Value) -> Vec<Edit> {
    list.as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            let r = if e["range"].is_object() {
                &e["range"]
            } else {
                &e["replace"]
            };
            let (start, end) = range(text, r);
            Edit {
                start,
                end,
                text: e["newText"]
                    .as_str()
                    .unwrap_or_default()
                    .replace("\r\n", "\n"),
            }
        })
        .collect()
}

/// Applies edits (all relative to the original text) and moves `caret` along. `None` if they overlap.
pub fn apply(text: &str, edits: &[Edit], caret: usize) -> Option<(String, usize)> {
    let mut order: Vec<&Edit> = edits.iter().collect();
    // Stable: several insertions at one place keep the order in which the server listed them.
    order.sort_by_key(|e| (e.start, e.end));
    if order.windows(2).any(|w| w[1].start < w[0].end) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut at, mut written) = (0, 0);
    let mut moved = None;
    for e in order {
        let (start, end) = (e.start.min(chars.len()), e.end.min(chars.len()));
        if moved.is_none() && caret < start {
            moved = Some(written + caret - at);
        }
        out.extend(&chars[at..start]);
        written += start - at;
        let n = e.text.chars().count();
        if moved.is_none() && caret < end {
            moved = Some(written + (caret - start).min(n));
        }
        out.push_str(&e.text);
        written += n;
        at = end;
    }
    let tail = moved.unwrap_or_else(|| written + caret.min(chars.len()) - at);
    out.extend(&chars[at..]);
    Some((out, tail))
}

/// Expands snippet syntax (`$1`, `${1:name}`, `${1|a,b|}`, `$0`). Returns the text and the first
/// stop as a char range, where the caret goes.
pub fn snippet(src: &str) -> (String, Option<(usize, usize)>) {
    fn walk(
        it: &mut std::iter::Peekable<std::str::Chars>,
        out: &mut Vec<char>,
        stops: &mut Vec<(u32, usize, usize)>,
        nested: bool,
    ) {
        while let Some(ch) = it.next() {
            match ch {
                '\\' => {
                    if let Some(n) = it.next() {
                        if !matches!(n, '$' | '}' | '\\' | ',' | '|') {
                            out.push('\\');
                        }
                        out.push(n);
                    }
                }
                '}' if nested => return,
                '$' => {
                    let mut num = String::new();
                    if it.peek() == Some(&'{') {
                        it.next();
                        while let Some(d) = it.peek().filter(|c| c.is_alphanumeric() || **c == '_')
                        {
                            num.push(*d);
                            it.next();
                        }
                        let start = out.len();
                        match it.next() {
                            Some(':') => walk(it, out, stops, true),
                            Some('|') => {
                                // Choice: take the first one.
                                let mut first = true;
                                for c in it.by_ref() {
                                    match c {
                                        '|' => break,
                                        ',' => first = false,
                                        c if first => out.push(c),
                                        _ => {}
                                    }
                                }
                                it.next();
                            }
                            Some('/') => {
                                // Transformations are not supported: drop them.
                                let mut depth = 1;
                                for c in it.by_ref() {
                                    match c {
                                        '{' => depth += 1,
                                        '}' => depth -= 1,
                                        _ => {}
                                    }
                                    if depth == 0 {
                                        break;
                                    }
                                }
                            }
                            _ => {}
                        }
                        if let Ok(n) = num.parse() {
                            stops.push((n, start, out.len()));
                        }
                    } else {
                        while let Some(d) = it.peek().filter(|c| c.is_ascii_digit()) {
                            num.push(*d);
                            it.next();
                        }
                        match num.parse() {
                            Ok(n) => stops.push((n, out.len(), out.len())),
                            Err(_) => out.push('$'),
                        }
                    }
                }
                c => out.push(c),
            }
        }
    }
    let (mut out, mut stops) = (Vec::new(), Vec::new());
    walk(&mut src.chars().peekable(), &mut out, &mut stops, false);
    // `$0` is the last stop, not the first.
    let first = stops
        .iter()
        .min_by_key(|(n, s, _)| (if *n == 0 { u32::MAX } else { *n }, *s))
        .map(|(_, a, b)| (*a, *b));
    (out.into_iter().collect(), first)
}

pub fn uri(path: &Path) -> String {
    let mut s = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                s.push(b as char)
            }
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

/// Only `file:` addresses have a path.
pub fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'%'
            && let (Some(a), Some(b)) = (
                rest.get(i + 1).copied().and_then(hex),
                rest.get(i + 2).copied().and_then(hex),
            )
        {
            out.push(a * 16 + b);
            i += 3;
        } else {
            out.push(rest[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

/// Indentation used by a file: (width, spaces).
pub fn indentation(text: &str) -> (usize, bool) {
    let mut widths = [0usize; 9];
    let mut tabs = 0;
    let mut last = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()).take(2000) {
        if line.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = line.len() - line.trim_start_matches(' ').len();
        if n > last && n - last <= 8 {
            widths[n - last] += 1;
        }
        last = n;
    }
    let (best, count) = (2..=8)
        .map(|w| (w, widths[w]))
        .max_by_key(|(w, c)| (*c, usize::MAX - w))
        .unwrap_or((4, 0));
    if tabs > count {
        (4, false)
    } else if count == 0 {
        (4, true)
    } else {
        (best, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16() {
        let t = "aü😀b\nzweite\n";
        assert_eq!(to_lsp(t, 3), (0, 4)); // the emoji takes two units
        assert_eq!(from_lsp(t, 0, 4), 3);
        assert_eq!(to_lsp(t, 7), (1, 2));
        assert_eq!(from_lsp(t, 1, 2), 7);
        assert_eq!(from_lsp(t, 0, 99), 4); // clamps to the line end
        assert_eq!(from_lsp(t, 9, 0), t.chars().count());
    }

    #[test]
    fn edits_apply_together_and_move_the_caret() {
        let e = |start, end, text: &str| Edit {
            start,
            end,
            text: text.into(),
        };
        // Two edits relative to the same original text, given in any order.
        assert_eq!(
            apply("foo(foo)", &[e(4, 7, "x"), e(0, 3, "langer")], 8),
            Some(("langer(x)".into(), 9))
        );
        assert_eq!(
            apply("abc", &[e(0, 0, "import x\n")], 1),
            Some(("import x\nabc".into(), 10))
        );
        assert_eq!(apply("abc", &[e(3, 3, "!")], 1), Some(("abc!".into(), 1)));
        assert_eq!(apply("abcdef", &[e(3, 6, "")], 1), Some(("abc".into(), 1)));
        assert_eq!(apply("abcdef", &[e(0, 3, ""), e(2, 4, "")], 0), None);
        assert_eq!(
            apply("ab", &[e(1, 1, "1"), e(1, 1, "2")], 0),
            Some(("a12b".into(), 0))
        );
    }

    #[test]
    fn snippets_expand() {
        assert_eq!(
            snippet("add(${1:a}, ${2:b})$0"),
            ("add(a, b)".into(), Some((4, 5)))
        );
        assert_eq!(
            snippet("for ${1:x in ${2:y}} {\n\t$0\n}"),
            ("for x in y {\n\t\n}".into(), Some((4, 10)))
        );
        assert_eq!(
            snippet("a\\$b ${1|eins,zwei|}"),
            ("a$b eins".into(), Some((4, 8)))
        );
        assert_eq!(snippet("plain"), ("plain".into(), None));
        assert_eq!(snippet("f($0)"), ("f()".into(), Some((2, 2))));
    }

    #[test]
    fn uris_round_trip() {
        let p = Path::new("/tmp/my dir/ü#1.py");
        assert_eq!(uri(p), "file:///tmp/my%20dir/%C3%BC%231.py");
        assert_eq!(path(&uri(p)).as_deref(), Some(p));
        assert_eq!(path("jdt://contents/x"), None);
    }

    #[test]
    fn indentation_is_detected() {
        assert_eq!(indentation("a:\n  b\n  c:\n    d\n"), (2, true));
        assert_eq!(indentation("{\n\tx\n\ty\n}"), (4, false));
        assert_eq!(indentation("a\nb"), (4, true));
    }
}
