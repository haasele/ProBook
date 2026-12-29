//! Text edits behind the note context menu (format, paragraph, insert). Pure functions on char ranges.

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Toggle a mark around the selection (`**`, `*`, `~~`, `==`, `` ` ``, `[[`…).
    Wrap(&'static str, &'static str),
    ExternalLink,
    /// Toggle a prefix on every selected line (`- `, `> `, `- [ ] `).
    Prefix(&'static str),
    Numbered,
    Heading(usize),
    /// Insert a block of text; the caret ends `caret` chars after its start.
    Insert(&'static str, usize),
    ClearFormat,
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Applies `edit` to the selection `a..b` (char indices) and returns the new selection.
pub fn apply(text: &mut String, a: usize, b: usize, edit: &Edit) -> (usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    match edit {
        Edit::Wrap(l, r) => {
            let (lb, rb) = (l.len(), r.len());
            let wrapped = ba >= lb && text[..ba].ends_with(l) && text[bb..].starts_with(r);
            if wrapped {
                text.replace_range(bb..bb + rb, "");
                text.replace_range(ba - lb..ba, "");
                (a - chars(l), b - chars(l))
            } else {
                text.insert_str(bb, r);
                text.insert_str(ba, l);
                (a + chars(l), b + chars(l))
            }
        }
        Edit::ExternalLink => {
            let sel = text[ba..bb].to_string();
            let url = "url";
            text.replace_range(ba..bb, &format!("[{sel}]({url})"));
            let start = a + chars(&sel) + 3;
            if sel.is_empty() {
                (a + 1, a + 1)
            } else {
                (start, start + chars(url))
            }
        }
        Edit::Prefix(p) => lines(text, a, b, |ls| {
            let all = ls
                .iter()
                .filter(|l| !l.trim().is_empty())
                .all(|l| l.trim_start().starts_with(p));
            ls.iter()
                .map(|l| {
                    if l.trim().is_empty() {
                        l.to_string()
                    } else if all {
                        let indent = &l[..l.len() - l.trim_start().len()];
                        format!("{indent}{}", &l.trim_start()[p.len()..])
                    } else {
                        format!("{p}{l}")
                    }
                })
                .collect()
        }),
        Edit::Numbered => lines(text, a, b, |ls| {
            let numbered = |l: &str| {
                l.split_once(". ")
                    .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            };
            let all = ls
                .iter()
                .filter(|l| !l.trim().is_empty())
                .all(|l| numbered(l));
            let mut n = 0;
            ls.iter()
                .map(|l| {
                    if l.trim().is_empty() {
                        l.to_string()
                    } else if all {
                        l.split_once(". ")
                            .map(|(_, r)| r.to_string())
                            .unwrap_or_default()
                    } else {
                        n += 1;
                        format!("{n}. {l}")
                    }
                })
                .collect()
        }),
        Edit::Heading(level) => lines(text, a, b, |ls| {
            let mark = format!("{} ", "#".repeat(*level));
            ls.iter()
                .map(|l| {
                    let rest = l.trim_start_matches('#');
                    let had = l.len() - rest.len();
                    let body = if had > 0 && rest.starts_with(' ') {
                        &rest[1..]
                    } else {
                        l.as_str()
                    };
                    if had == *level && rest.starts_with(' ') {
                        body.to_string()
                    } else {
                        format!("{mark}{body}")
                    }
                })
                .collect()
        }),
        Edit::Insert(s, caret) => {
            // Blocks start on their own line.
            let at_line_start = ba == 0 || text[..ba].ends_with('\n');
            let lead = if at_line_start { "" } else { "\n" };
            text.replace_range(ba..bb, &format!("{lead}{s}"));
            let pos = a + chars(lead) + caret;
            (pos, pos)
        }
        Edit::ClearFormat => {
            let sel = if a == b {
                text.clone()
            } else {
                text[ba..bb].to_string()
            };
            let mut out = sel;
            for m in ["**", "__", "~~", "==", "`", "*"] {
                out = out.replace(m, "");
            }
            if a == b {
                *text = out;
                (a.min(chars(text)), a.min(chars(text)))
            } else {
                text.replace_range(ba..bb, &out);
                (a, a + chars(&out))
            }
        }
    }
}

/// Rewrites the lines touched by `a..b`; the selection then covers the result.
fn lines(
    text: &mut String,
    a: usize,
    b: usize,
    f: impl FnOnce(&[String]) -> Vec<String>,
) -> (usize, usize) {
    let ba = byte_at(text, a);
    let bb = byte_at(text, b);
    let start = text[..ba].rfind('\n').map_or(0, |p| p + 1);
    let end = text[bb..].find('\n').map_or(text.len(), |p| bb + p);
    let old: Vec<String> = text[start..end].split('\n').map(String::from).collect();
    let new = f(&old).join("\n");
    text.replace_range(start..end, &new);
    let from = chars(&text[..start]);
    if a == b {
        (from + chars(&new), from + chars(&new))
    } else {
        (from, from + chars(&new))
    }
}

pub const TABLE: &str = "| Column | Column |\n| --- | --- |\n|  |  |\n";
pub const CODE: &str = "```\n\n```\n";
pub const CALLOUT: &str = "> [!note] Title\n> \n";

/// A link under a character position: `[[note]]`, `![[repo:file]]` or `[text](https://…)`.
#[derive(Debug, PartialEq)]
pub enum LinkAt {
    /// Inner text of a wiki link without alias or heading, e.g. `Home/Intro` or `repo:src/a.rs::fn`.
    Wiki(String),
    Url(String),
}

pub fn link_at(text: &str, char_idx: usize) -> Option<LinkAt> {
    let byte = text
        .char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b);
    let start = text[..byte].rfind('\n').map_or(0, |p| p + 1);
    let end = text[byte..].find('\n').map_or(text.len(), |p| byte + p);
    let line = &text[start..end];
    let at = byte - start;
    let mut from = 0;
    while let Some(open) = line[from..].find("[[").map(|p| p + from) {
        let Some(close) = line[open + 2..].find("]]").map(|p| p + open + 2) else {
            break;
        };
        if at >= open && at <= close + 2 {
            let inner = &line[open + 2..close];
            let inner = inner.split('|').next().unwrap_or(inner);
            let inner = if inner.contains(':') && inner.contains('/') {
                inner
            } else {
                inner.split('#').next().unwrap_or(inner)
            };
            return (!inner.trim().is_empty()).then(|| LinkAt::Wiki(inner.trim().to_string()));
        }
        from = close + 2;
    }
    let mut from = 0;
    while let Some(mid) = line[from..].find("](").map(|p| p + from) {
        let Some(close) = line[mid + 2..].find(')').map(|p| p + mid + 2) else {
            break;
        };
        let open = line[..mid].rfind('[');
        if let Some(open) = open
            && at >= open
            && at <= close + 1
        {
            let url = &line[mid + 2..close];
            return (url.starts_with("http://") || url.starts_with("https://"))
                .then(|| LinkAt::Url(url.to_string()));
        }
        from = close + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_toggles() {
        let mut t = "a word b".to_string();
        let sel = apply(&mut t, 2, 6, &Edit::Wrap("**", "**"));
        assert_eq!(t, "a **word** b");
        assert_eq!(sel, (4, 8));
        apply(&mut t, sel.0, sel.1, &Edit::Wrap("**", "**"));
        assert_eq!(t, "a word b");
    }

    #[test]
    fn empty_selection_puts_caret_between_marks() {
        let mut t = "ab".to_string();
        assert_eq!(apply(&mut t, 1, 1, &Edit::Wrap("[[", "]]")), (3, 3));
        assert_eq!(t, "a[[]]b");
    }

    #[test]
    fn prefixes_and_headings() {
        let mut t = "one\ntwo".to_string();
        apply(&mut t, 0, 7, &Edit::Prefix("- "));
        assert_eq!(t, "- one\n- two");
        apply(&mut t, 0, 11, &Edit::Prefix("- "));
        assert_eq!(t, "one\ntwo");
        apply(&mut t, 0, 3, &Edit::Heading(2));
        assert_eq!(t, "## one\ntwo");
        apply(&mut t, 0, 3, &Edit::Heading(3));
        assert_eq!(t, "### one\ntwo");
        apply(&mut t, 0, 3, &Edit::Heading(3));
        assert_eq!(t, "one\ntwo");
        apply(&mut t, 0, 7, &Edit::Numbered);
        assert_eq!(t, "1. one\n2. two");
    }

    #[test]
    fn blocks_start_on_their_own_line() {
        let mut t = "text".to_string();
        let (c, _) = apply(&mut t, 4, 4, &Edit::Insert(CODE, 4));
        assert_eq!(t, "text\n```\n\n```\n");
        assert_eq!(c, 9);
    }

    #[test]
    fn clearing_removes_marks() {
        let mut t = "**a** ~~b~~ `c`".to_string();
        let n = chars(&t);
        apply(&mut t, 0, n, &Edit::ClearFormat);
        assert_eq!(t, "a b c");
    }

    #[test]
    fn finds_links() {
        use super::{LinkAt, link_at};
        let t = "see [[Home/Intro|intro]] and [x](https://a.b/c)\n![[repo:src/a.rs::main]]";
        assert_eq!(link_at(t, 8), Some(LinkAt::Wiki("Home/Intro".into())));
        assert_eq!(link_at(t, 36), Some(LinkAt::Url("https://a.b/c".into())));
        assert_eq!(
            link_at(t, 55),
            Some(LinkAt::Wiki("repo:src/a.rs::main".into()))
        );
        assert_eq!(link_at(t, 1), None);
    }
}
