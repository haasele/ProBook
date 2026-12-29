//! Live preview: styles Markdown (GitHub flavored) while it is being edited. Marks (`#`, `**`, `[[`…)
//! are hidden on every line except the one holding the cursor, like Obsidian's Live Preview.
use crate::syntax;
use crate::table::{self, Table};
use crate::theme::{c, semibold};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontFamily, FontId, Stroke};

fn body() -> f32 {
    crate::settings::text_size()
}
fn mono() -> f32 {
    crate::settings::code_size()
}
fn heading(level: usize) -> f32 {
    body() * [1.9, 1.55, 1.3, 1.15, 1.03, 1.0][level.clamp(1, 6) - 1]
}

#[derive(Clone, Copy, Default)]
struct Style {
    size: f32,
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    underline: bool,
    color: Option<Color32>,
    bg: Option<Color32>,
    hidden: bool,
    flat: bool,
    lh: Option<f32>,
}

fn format_for(s: Style) -> TextFormat {
    let size = if s.size > 0.0 { s.size } else { body() };
    let family = if s.code {
        FontFamily::Monospace
    } else if s.bold {
        semibold()
    } else {
        FontFamily::Proportional
    };
    let color = s.color.unwrap_or(c::on_surface());
    let mut f = TextFormat {
        font_id: FontId::new(
            if s.hidden {
                1.0
            } else if s.code {
                size.min(mono())
            } else {
                size
            },
            family,
        ),
        color: if s.hidden {
            Color32::TRANSPARENT
        } else {
            color
        },
        italics: s.italic,
        line_height: Some(s.lh.unwrap_or(if s.hidden {
            1.0
        } else {
            size * crate::settings::line_height()
        })),
        ..Default::default()
    };
    if s.code {
        f.background = c::container_highest();
        f.expand_bg = 1.5;
    }
    if s.flat {
        f.background = Color32::TRANSPARENT;
    }
    if let Some(bg) = s.bg {
        f.background = bg;
    }
    if s.strike {
        f.strikethrough = Stroke::new(1.2, color);
    }
    if s.underline {
        f.underline = Stroke::new(1.0, color);
    }
    f
}

struct Out<'a> {
    job: &'a mut LayoutJob,
    show_marks: bool,
}

impl Out<'_> {
    fn text(&mut self, t: &str, s: Style) {
        if !t.is_empty() {
            self.job.append(t, 0.0, format_for(s));
        }
    }

    /// Syntax marks: dim when editing the line, invisible otherwise.
    fn mark(&mut self, t: &str, s: Style) {
        let s = Style {
            hidden: !self.show_marks,
            code: false,
            bold: false,
            italic: false,
            strike: false,
            underline: false,
            color: Some(c::outline()),
            ..s
        };
        self.text(t, s);
    }
}

/// Inline spans of one line: bold, italic, strike, highlight, code, links and bare URLs.
fn inline(out: &mut Out, line: &str, base: Style) {
    let chars: Vec<char> = line.chars().collect();
    let find = |from: usize, pat: &str| -> Option<usize> {
        let p: Vec<char> = pat.chars().collect();
        (from..chars.len().saturating_sub(p.len() - 1)).find(|&i| chars[i..i + p.len()] == p[..])
    };
    let mut buf = String::new();
    let mut i = 0;
    macro_rules! flush {
        () => {
            if !buf.is_empty() {
                out.text(&std::mem::take(&mut buf), base);
            }
        };
    }
    while i < chars.len() {
        let starts = |p: &str| {
            let mut rest = chars[i..].iter();
            p.chars().all(|c| rest.next() == Some(&c))
        };
        let word_start = i == 0 || !chars[i - 1].is_alphanumeric();
        if starts("**")
            && let Some(j) = find(i + 2, "**")
            && j > i + 2
        {
            flush!();
            out.mark("**", base);
            out.text(
                &chars[i + 2..j].iter().collect::<String>(),
                Style { bold: true, ..base },
            );
            out.mark("**", base);
            i = j + 2;
        } else if starts("~~")
            && let Some(j) = find(i + 2, "~~")
            && j > i + 2
        {
            flush!();
            out.mark("~~", base);
            out.text(
                &chars[i + 2..j].iter().collect::<String>(),
                Style {
                    strike: true,
                    color: Some(c::on_surface_variant()),
                    ..base
                },
            );
            out.mark("~~", base);
            i = j + 2;
        } else if starts("==")
            && let Some(j) = find(i + 2, "==")
            && j > i + 2
        {
            flush!();
            out.mark("==", base);
            out.text(
                &chars[i + 2..j].iter().collect::<String>(),
                Style {
                    bg: Some(c::warn_container()),
                    color: Some(c::warn()),
                    ..base
                },
            );
            out.mark("==", base);
            i = j + 2;
        } else if chars[i] == '`'
            && let Some(j) = find(i + 1, "`")
            && j > i + 1
        {
            flush!();
            out.mark("`", base);
            out.text(
                &chars[i + 1..j].iter().collect::<String>(),
                Style { code: true, ..base },
            );
            out.mark("`", base);
            i = j + 1;
        } else if (chars[i] == '*' || (chars[i] == '_' && word_start))
            && chars
                .get(i + 1)
                .is_some_and(|n| !n.is_whitespace() && *n != chars[i])
            && let Some(j) = find(i + 1, &chars[i].to_string())
            && j > i + 1
            && !chars[j - 1].is_whitespace()
        {
            flush!();
            out.mark(&chars[i].to_string(), base);
            out.text(
                &chars[i + 1..j].iter().collect::<String>(),
                Style {
                    italic: true,
                    ..base
                },
            );
            out.mark(&chars[i].to_string(), base);
            i = j + 1;
        } else if starts("![[")
            && let Some(j) = find(i + 3, "]]")
        {
            flush!();
            out.mark("![[", base);
            out.text(
                &chars[i + 3..j].iter().collect::<String>(),
                Style {
                    color: Some(c::tertiary()),
                    bold: true,
                    ..base
                },
            );
            out.mark("]]", base);
            i = j + 2;
        } else if chars[i] == '\\' && chars.get(i + 1).is_some_and(char::is_ascii_punctuation) {
            flush!();
            out.mark("\\", base);
            buf.push(chars[i + 1]);
            i += 2;
        } else if starts("[[")
            && let Some(j) = find(i + 2, "]]")
        {
            flush!();
            out.mark("[[", base);
            out.text(
                &chars[i + 2..j].iter().collect::<String>(),
                Style {
                    color: Some(c::primary()),
                    ..base
                },
            );
            out.mark("]]", base);
            i = j + 2;
        } else if chars[i] == '['
            && let Some(j) = find(i + 1, "](")
            && let Some(k) = find(j + 2, ")")
        {
            flush!();
            out.mark("[", base);
            out.text(
                &chars[i + 1..j].iter().collect::<String>(),
                Style {
                    color: Some(c::primary()),
                    underline: true,
                    ..base
                },
            );
            out.mark(&chars[j..=k].iter().collect::<String>(), base);
            i = k + 1;
        } else if word_start && (starts("https://") || starts("http://")) {
            flush!();
            let end = chars[i..]
                .iter()
                .position(|c| c.is_whitespace() || *c == ')')
                .map_or(chars.len(), |p| i + p);
            out.text(
                &chars[i..end].iter().collect::<String>(),
                Style {
                    color: Some(c::primary()),
                    underline: true,
                    ..base
                },
            );
            i = end;
        } else {
            buf.push(chars[i]);
            i += 1;
        }
    }
    flush!();
}

/// Accent and background for an Obsidian/GitHub callout type.
// Cited in [[Development/Window]]
pub fn callout(kind: &str) -> (Color32, Color32) {
    let green = if c::is_dark() {
        Color32::from_rgb(0x9a, 0xe3, 0xb0)
    } else {
        Color32::from_rgb(0x1e, 0x7a, 0x3a)
    };
    let fg = match kind.to_lowercase().as_str() {
        "tip" | "hint" | "success" | "check" | "done" => green,
        "warning" | "caution" | "attention" => c::warn(),
        "danger" | "error" | "bug" | "failure" | "fail" | "missing" => c::error(),
        "question" | "help" | "faq" | "important" => c::tertiary(),
        "quote" | "cite" | "example" => return (c::on_surface_variant(), c::container_high()),
        _ => c::primary(),
    };
    (fg, c::tint(fg))
}

/// "note" → "Note", for any alphabet.
pub fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `> [!type] title` → ("type", "title").
fn callout_head(line: &str) -> Option<(String, String)> {
    let rest = line
        .trim_start()
        .strip_prefix('>')?
        .trim_start()
        .strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = rest[..end].trim_end_matches(['+', '-']).to_string();
    (!kind.is_empty() && kind.chars().all(|c| c.is_alphanumeric() || c == '-'))
        .then(|| (kind, rest[end + 1..].trim().to_string()))
}

/// The Markdown renderer only knows `> [!note]` alone on its line: a title moves to a line of its own.
pub fn plain_callouts(text: &str) -> String {
    let line = |l: &str| match callout_head(l) {
        Some((kind, title)) => {
            let lead = &l[..l.find("[!").unwrap_or(0)];
            let head = format!("{lead}[!{}]", kind.to_lowercase());
            if title.is_empty() {
                head
            } else {
                format!("{head}\n{lead}**{title}**\n{lead}")
            }
        }
        None => l.to_string(),
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// Regions that `workspace` paints behind (or over) the text: real blocks instead of per-glyph colours.
pub enum Block {
    Code {
        open: usize,
        close: usize,
        lang: String,
    },
    Callout {
        start: usize,
        end: usize,
        kind: String,
        title: bool,
    },
    /// A citation line that is shown as a card while the cursor is elsewhere.
    Cite { line: usize, index: usize },
    /// A picture on a line of its own, drawn while the cursor is elsewhere.
    Image { line: usize, uri: String },
    /// A table that is drawn as a grid while the cursor is elsewhere.
    Table(Table),
}

/// Text of a table cell. Marks stay in it (invisibly), so its characters are those of the source.
pub fn cell(text: &str, head: bool, width: f32) -> LayoutJob {
    let mut job = LayoutJob {
        wrap: eframe::egui::text::TextWrapping::wrap_at_width(width),
        ..Default::default()
    };
    inline(
        &mut Out {
            job: &mut job,
            show_marks: false,
        },
        text,
        Style {
            size: body(),
            bold: head,
            ..Default::default()
        },
    );
    job
}

pub fn line_height() -> f32 {
    body() * crate::settings::line_height()
}

/// A fenced code block: first fence line, last fence line (or end of text) and language.
struct Fence {
    open: usize,
    close: usize,
    lang: String,
    /// False while the closing fence is still missing (everything below belongs to the block).
    closed: bool,
}

fn fences(lines: &[&str]) -> Vec<Fence> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for (n, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            match open.take() {
                Some((o, lang)) => out.push(Fence {
                    open: o,
                    close: n,
                    lang,
                    closed: true,
                }),
                None => {
                    open = Some((
                        n,
                        t.trim_start_matches(['`', '~'])
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string(),
                    ))
                }
            }
        }
    }
    if let Some((o, lang)) = open {
        out.push(Fence {
            open: o,
            close: lines.len().saturating_sub(1),
            lang,
            closed: false,
        });
    }
    out
}

/// Finished code blocks: opening line, language and code.
pub fn code_blocks(text: &str) -> Vec<(usize, String, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    fences(&lines)
        .into_iter()
        .filter(|b| b.closed)
        .map(|b| {
            (
                b.open,
                b.lang,
                lines[(b.open + 1).min(b.close)..b.close].join("\n"),
            )
        })
        .collect()
}

/// Address of the picture, if the line holds nothing else.
fn picture(line: &str) -> Option<String> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let line = line.trim();
    if !line.starts_with("![") || line.starts_with("![[") || !line.ends_with(')') {
        return None;
    }
    let mut events = Parser::new(line).skip(1);
    let Some(Event::Start(Tag::Image { dest_url, .. })) = events.next() else {
        return None;
    };
    let mut rest = events.skip_while(|e| !matches!(e, Event::End(TagEnd::Image)));
    rest.next();
    (matches!(rest.next(), Some(Event::End(TagEnd::Paragraph))) && rest.next().is_none())
        .then(|| dest_url.to_string())
}

/// Last line of the YAML block at the top. Mirrors `front_matter()` in the backend.
fn front_matter(lines: &[&str]) -> Option<usize> {
    let key = lines.get(1)?.split_once(':')?.0.trim_end();
    if lines[0].trim_end() != "---"
        || key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return None;
    }
    (1..lines.len()).find(|n| matches!(lines[*n].trim_end(), "---" | "..."))
}

/// Height of a code block's header row (language, copy button).
pub const CODE_HEADER: f32 = 44.0;
/// Height of an empty last line after a closed block.
const CODE_FOOT: f32 = 18.0;

/// Builds the styled layout. `cursor_line` is the line whose marks stay visible,
/// `room(line)` the space for output below the code block that opens there, `rows` the heights of a table's rows,
/// `image` the full address and height of a picture, once it is loaded.
pub fn layout(
    text: &str,
    cursor_line: Option<usize>,
    wrap_width: f32,
    cites: &[f32],
    room: &dyn Fn(usize) -> f32,
    rows: &dyn Fn(&Table) -> Vec<f32>,
    image: &dyn Fn(&str) -> Option<(String, f32)>,
) -> (LayoutJob, Vec<Block>) {
    let mut job = LayoutJob {
        wrap: eframe::egui::text::TextWrapping::wrap_at_width(wrap_width),
        ..Default::default()
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let blocks = fences(&lines);
    let highlighted: Vec<_> = blocks
        .iter()
        .map(|b| {
            // Without a closing fence the last line is code too, otherwise typed text would vanish from the layout.
            let end = if b.closed {
                b.close
            } else {
                (b.close + 1).min(lines.len())
            };
            let code = lines[(b.open + 1).min(end)..end].join("\n");
            syntax::highlight(&code, &b.lang)
        })
        .collect();
    let mut callout_style: Option<(Color32, Color32)> = None;
    let mut out_blocks: Vec<Block> = blocks
        .iter()
        .map(|b| Block::Code {
            open: b.open,
            close: b.close,
            lang: b.lang.clone(),
        })
        .collect();
    let mut cite_index = 0;
    let mut grid: Option<(Table, Vec<f32>)> = None;
    let mut source_until = 0;
    let front = front_matter(&lines);
    for (n, raw) in lines.iter().enumerate() {
        let last = n + 1 == lines.len();
        let line = *raw;
        let trimmed = line.trim_start();
        let body = Style {
            size: body(),
            ..Default::default()
        };
        let mut newline_style = body;
        let in_block = blocks.iter().position(|b| n >= b.open && n <= b.close);
        if in_block.is_none() && n >= source_until && grid.as_ref().is_none_or(|(t, _)| n > t.end) {
            grid = None;
            if let Some(t) = table::at(&lines, n) {
                if cursor_line.is_some_and(|c| (t.start..=t.end).contains(&c)) {
                    source_until = t.end + 1;
                } else {
                    callout_style = None;
                    out_blocks.push(Block::Table(t.clone()));
                    let heights = rows(&t);
                    grid = Some((t, heights));
                }
            }
        }
        let mut out = Out {
            job: &mut job,
            show_marks: cursor_line == Some(n),
        };
        if front.is_some_and(|end| n <= end) {
            let edge = n == 0 || front == Some(n);
            newline_style = Style {
                code: true,
                flat: true,
                size: mono(),
                ..body
            };
            out.text(
                line,
                Style {
                    color: Some(if edge {
                        c::outline()
                    } else {
                        c::on_surface_variant()
                    }),
                    ..newline_style
                },
            );
        } else if let Some(bi) = in_block {
            let b = &blocks[bi];
            let editing = cursor_line.is_some_and(|c| c >= b.open && c <= b.close);
            let bg = Color32::TRANSPARENT;
            if n == b.open
                || (n == b.close && trimmed.starts_with("```") | trimmed.starts_with("~~~"))
            {
                // Fence lines: visible only while the cursor is inside the block.
                // The opening fence becomes the card's header row while the block is not being edited.
                let head = if n == b.open && !editing {
                    Some(CODE_HEADER)
                } else {
                    None
                };
                let st = Style {
                    flat: true,
                    code: !editing,
                    hidden: !editing,
                    color: Some(c::outline()),
                    size: mono(),
                    lh: head,
                    ..body
                };
                // Output goes below the closing fence. The room hangs on the fence itself: hung on the
                // line break, it would also stretch the line after it. The fence would sit in the middle of that
                // tall row, so the editor paints it at the top.
                let below = if n == b.close && n != b.open {
                    room(b.open)
                } else {
                    0.0
                };
                let own = if editing {
                    mono() * crate::settings::line_height()
                } else {
                    1.0
                };
                let st = if below > 0.0 {
                    Style {
                        lh: Some(own + below),
                        color: Some(Color32::TRANSPARENT),
                        ..st
                    }
                } else {
                    st
                };
                out.text(
                    line,
                    if editing {
                        Style {
                            code: true,
                            flat: true,
                            ..st
                        }
                    } else {
                        st
                    },
                );
                newline_style = Style {
                    hidden: !editing,
                    code: true,
                    flat: true,
                    size: mono(),
                    lh: head,
                    ..body
                };
                if n == b.close && n != b.open && !editing {
                    // Bottom padding of the card, and the caret's height on an empty last line.
                    newline_style = Style {
                        flat: true,
                        lh: Some(CODE_FOOT),
                        ..body
                    };
                }
            } else {
                syntax::append_line(out.job, &highlighted[bi], n - b.open - 1, mono(), bg);
                newline_style = Style {
                    code: true,
                    flat: true,
                    size: mono(),
                    ..body
                };
            }
        } else if let Some((t, heights)) = grid.as_ref().filter(|(t, _)| n <= t.end) {
            // The row's height comes from its hidden text; the line of dashes takes no room.
            let height = if n == t.start + 1 {
                1.0
            } else {
                heights[(n - t.start).saturating_sub(1)]
            };
            let st = Style {
                hidden: true,
                lh: Some(height),
                ..body
            };
            out.text(line, st);
            newline_style = st;
        } else if cursor_line != Some(n)
            && let Some((uri, height)) = picture(line).and_then(|src| image(&src))
        {
            callout_style = None;
            out_blocks.push(Block::Image { line: n, uri });
            out.text(
                line,
                Style {
                    hidden: true,
                    lh: Some(height),
                    ..body
                },
            );
        } else if trimmed.starts_with("![[")
            && trimmed.ends_with("]]")
            && !trimmed[3..].contains("[[")
        {
            let index = cite_index;
            cite_index += 1;
            callout_style = None;
            out_blocks.push(Block::Cite { line: n, index });
            match cites.get(index) {
                Some(h) if cursor_line != Some(n) => {
                    out.text(
                        line,
                        Style {
                            hidden: true,
                            lh: Some(*h),
                            ..body
                        },
                    );
                    // `newline_style` stays: an empty last line (and its caret) takes its height from it.
                }
                _ => inline(&mut out, line, body),
            }
        } else if trimmed.starts_with('>') {
            let indent = &line[..line.len() - trimmed.len()];
            out.text(indent, body);
            if let Some((kind, title)) = callout_head(line) {
                let (fg, bg) = callout(&kind);
                callout_style = Some((fg, bg));
                out_blocks.push(Block::Callout {
                    start: n,
                    end: n,
                    kind: kind.clone(),
                    title: !title.is_empty(),
                });
                out.mark(
                    &trimmed[..trimmed.find('[').unwrap_or(0)],
                    Style { flat: true, ..body },
                );
                // Every char of the line must stay in the layout (cursor indices depend on it).
                let from = trimmed.find('[').unwrap_or(0);
                let tag_end = trimmed[from..]
                    .find(']')
                    .map_or(trimmed.len(), |e| from + e + 1);
                let head = Style {
                    color: Some(fg),
                    bold: true,
                    flat: true,
                    ..body
                };
                if out.show_marks {
                    out.text(&trimmed[from..tag_end], head);
                } else if title.is_empty() {
                    // Painted over with the callout's name by the editor.
                    out.text(
                        &trimmed[from..tag_end],
                        Style {
                            color: Some(Color32::TRANSPARENT),
                            flat: true,
                            ..body
                        },
                    );
                } else {
                    out.mark(&trimmed[from..tag_end], Style { flat: true, ..body });
                }
                out.text(&trimmed[tag_end..], head);
                newline_style = Style { flat: true, ..body };
            } else if callout_style.is_some() {
                if let Some(Block::Callout { end, .. }) = out_blocks
                    .iter_mut()
                    .rev()
                    .find(|b| matches!(b, Block::Callout { .. }))
                {
                    *end = n;
                }
                let quoted = trimmed.strip_prefix('>').unwrap_or(trimmed);
                let after = quoted.strip_prefix(' ').unwrap_or(quoted);
                out.mark(
                    &trimmed[..trimmed.len() - after.len()],
                    Style { flat: true, ..body },
                );
                inline(
                    &mut out,
                    after,
                    Style {
                        flat: true,
                        color: Some(c::on_surface()),
                        ..body
                    },
                );
                newline_style = Style { flat: true, ..body };
            } else {
                let quoted = trimmed.strip_prefix('>').unwrap_or(trimmed);
                let after = quoted.strip_prefix(' ').unwrap_or(quoted);
                out.text(
                    &trimmed[..trimmed.len() - after.len()],
                    Style {
                        color: Some(c::primary()),
                        bold: true,
                        ..body
                    },
                );
                inline(
                    &mut out,
                    after,
                    Style {
                        italic: true,
                        color: Some(c::on_surface_variant()),
                        ..body
                    },
                );
            }
        } else {
            callout_style = None;
            if let Some(level) = heading_level(line) {
                let size = heading(level);
                let st = Style {
                    size,
                    bold: true,
                    ..body
                };
                out.mark(&line[..level + 1], st);
                inline(&mut out, &line[level + 1..], st);
                newline_style = st;
            } else if n < source_until || trimmed.starts_with('|') {
                let sep = trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
                let st = Style {
                    code: true,
                    size: mono(),
                    color: Some(if sep { c::outline() } else { c::on_surface() }),
                    ..body
                };
                out.text(line, st);
            } else if let Some(len) = list_marker_len(trimmed) {
                let indent = &line[..line.len() - trimmed.len()];
                out.text(indent, body);
                out.text(
                    &trimmed[..len],
                    Style {
                        color: Some(c::primary()),
                        bold: true,
                        ..body
                    },
                );
                let rest = &trimmed[len..];
                if let Some((done, after)) = task(rest) {
                    let box_text = &rest[..rest.len() - after.len()];
                    out.text(
                        box_text,
                        Style {
                            color: Some(if done { c::primary() } else { c::outline() }),
                            code: true,
                            ..body
                        },
                    );
                    let st = if done {
                        Style {
                            strike: true,
                            color: Some(c::on_surface_variant()),
                            ..body
                        }
                    } else {
                        body
                    };
                    inline(&mut out, after, st);
                } else {
                    inline(&mut out, rest, body);
                }
            } else if matches!(trimmed, "---" | "***" | "___") {
                out.text(
                    line,
                    Style {
                        color: Some(c::outline()),
                        ..body
                    },
                );
            } else if !line.is_empty() {
                inline(&mut out, line, body);
            }
        }
        if !last {
            // The line break carries the line's height and background.
            job.append("\n", 0.0, format_for(newline_style));
        }
    }
    (job, out_blocks)
}

/// `[ ] text` / `[x] text` → (done, text after the box).
fn task(rest: &str) -> Option<(bool, &str)> {
    let r = rest.strip_prefix("[ ] ").map(|a| (false, a)).or_else(|| {
        rest.strip_prefix("[x] ")
            .or_else(|| rest.strip_prefix("[X] "))
            .map(|a| (true, a))
    })?;
    Some(r)
}

fn heading_level(line: &str) -> Option<usize> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    (1..=6)
        .contains(&hashes)
        .then_some(hashes)
        .filter(|h| line[*h..].starts_with(' '))
}

fn list_marker_len(trimmed: &str) -> Option<usize> {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return Some(2);
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    (digits > 0 && trimmed[digits..].starts_with(". ")).then_some(digits + 2)
}

/// Index of the line containing char `cursor`.
pub fn line_of(text: &str, cursor: usize) -> usize {
    text.chars().take(cursor).filter(|c| *c == '\n').count()
}

#[cfg(test)]
mod tests {
    use super::{capitalized, front_matter, picture, plain_callouts};

    #[test]
    fn capitalizes_any_alphabet() {
        assert_eq!(capitalized("note"), "Note");
        assert_eq!(capitalized("übung"), "Übung");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn finds_pictures_and_front_matter() {
        assert_eq!(
            picture("![A *b*](../a.png \"Title\")").as_deref(),
            Some("../a.png")
        );
        for no in [
            "![a](b.png) text ![a](b.png)",
            "![[r:a.py]]",
            "text ![a](b.png)",
            "[a](b.png)",
        ] {
            assert_eq!(picture(no), None, "{no}");
        }
        assert_eq!(
            front_matter(&["---", "name: x", "a: b", "---", "text"]),
            Some(3)
        );
        assert_eq!(front_matter(&["---", "just text", "---"]), None);
        assert_eq!(front_matter(&["---", "name: x"]), None);
    }

    #[test]
    fn callout_titles_get_their_own_line() {
        assert_eq!(
            plain_callouts("> [!Warning] Hot\n> body"),
            "> [!warning]\n> **Hot**\n> \n> body"
        );
        assert_eq!(plain_callouts("> [!note]\ntext"), "> [!note]\ntext");
    }
}
