//! Renders a page to a self-contained HTML file in the colors of the current theme.
use crate::live;
use crate::syntax;
use crate::theme::c;
use eframe::egui::Color32;
use pulldown_cmark::{Options, Parser, html};
use serde_json::Value;
use std::fmt::Write;

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() / 3 * 4 + 4);
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn markdown(md: &str) -> String {
    let mut out = String::new();
    html::push_html(
        &mut out,
        Parser::new_ext(
            md,
            Options::ENABLE_TABLES
                | Options::ENABLE_STRIKETHROUGH
                | Options::ENABLE_TASKLISTS
                | Options::ENABLE_FOOTNOTES,
        ),
    );
    out
}

/// Syntax-colored code, colors taken from the theme's highlighter.
fn code_html(code: &str, lang: &str) -> String {
    let lines = syntax::highlight(code, lang);
    let mut out = String::new();
    for (n, spans) in lines.iter().enumerate() {
        if n > 0 {
            out.push('\n');
        }
        for s in spans {
            let _ = write!(
                out,
                "<span style=\"color:{}{}\">{}</span>",
                hex(s.color),
                if s.italic { ";font-style:italic" } else { "" },
                escape(&s.text)
            );
        }
    }
    out
}

/// `> [!kind] title` blocks become callout boxes; everything else goes through the Markdown parser.
fn text_html(md: &str) -> String {
    let mut out = String::new();
    let mut plain = String::new();
    let mut fence = false;
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
        }
        if !fence
            && let Some(head) = t
                .strip_prefix('>')
                .map(str::trim_start)
                .and_then(|h| h.strip_prefix("[!"))
            && let Some((kind, title)) = head.split_once(']')
        {
            out.push_str(&markdown(&std::mem::take(&mut plain)));
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                body.push(
                    lines[i]
                        .trim_start()
                        .trim_start_matches('>')
                        .strip_prefix(' ')
                        .unwrap_or_else(|| lines[i].trim_start().trim_start_matches('>')),
                );
                i += 1;
            }
            let kind = kind.to_lowercase();
            let (fg, bg) = live::callout(&kind);
            let title = title.trim();
            let title = if title.is_empty() {
                kind.chars()
                    .next()
                    .map(|f| f.to_uppercase().collect::<String>() + &kind[f.len_utf8()..])
                    .unwrap_or_default()
            } else {
                title.to_string()
            };
            let _ = write!(
                out,
                "<div class=\"callout\" style=\"border-left-color:{};background:{}\"><div class=\"callout-title\" style=\"color:{}\">{}</div>{}</div>",
                hex(fg),
                hex(bg),
                hex(fg),
                escape(&title),
                markdown(&body.join("\n"))
            );
            continue;
        }
        plain.push_str(line);
        plain.push('\n');
        i += 1;
    }
    out.push_str(&markdown(&plain));
    out
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

/// The whole document. `segments` are the backend's rendered pieces (text, citations, code).
pub fn page(
    title: &str,
    segments: &[Value],
    fallback: &str,
    ui_font: Option<&str>,
    code_font: Option<&str>,
) -> String {
    let mut body = String::new();
    if segments.is_empty() {
        body.push_str(&text_html(fallback));
    }
    for seg in segments {
        match str_of(seg, "type") {
            "text" => body.push_str(&text_html(str_of(seg, "text"))),
            "cite" => {
                let _ = write!(
                    body,
                    "<figure class=\"cite\"><figcaption>{}",
                    escape(str_of(seg, "title"))
                );
                if let Some(start) = seg["start"].as_u64() {
                    let _ = write!(
                        body,
                        "<span class=\"lines\">{}</span>",
                        crate::widgets::lines_label(start, seg["end"].as_u64())
                    );
                }
                body.push_str("</figcaption>");
                if let Some(e) = seg["error"].as_str() {
                    let _ = write!(body, "<p class=\"error\">{}</p>", escape(e));
                } else {
                    let _ = write!(
                        body,
                        "<pre><code>{}</code></pre>",
                        code_html(str_of(seg, "code"), str_of(seg, "lang"))
                    );
                }
                body.push_str("</figure>");
            }
            _ => {
                let (lang, code) = (str_of(seg, "lang"), str_of(seg, "code"));
                let _ = write!(
                    body,
                    "<figure class=\"code\"><figcaption>{}</figcaption><pre><code>{}</code></pre></figure>",
                    escape(if lang.is_empty() { "text" } else { lang }),
                    code_html(code, lang)
                );
            }
        }
    }
    let p = c::get();
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title><style>
:root{{color-scheme:{scheme}}}
@font-face{{font-family:Inter;font-weight:400;src:url(data:font/ttf;base64,{inter}) format('truetype')}}
@font-face{{font-family:Inter;font-weight:600 800;src:url(data:font/ttf;base64,{inter_bold}) format('truetype')}}
@page{{size:A4;margin:0}}
*{{-webkit-print-color-adjust:exact;print-color-adjust:exact}}
html{{background:{surface}}}
body{{margin:0;background:{surface};color:{text};font:{size}px/{lh} {ui}Inter,sans-serif}}
main{{max-width:{width}px;margin:0 auto;padding:0 40px}}
table.sheet{{width:100%;border-collapse:collapse;border:0}} table.sheet>*>tr>td{{border:0;padding:0;background:none}}
.gap{{height:16mm}}
figure,.callout,pre,main table:not(.sheet){{break-inside:avoid}} h1,h2,h3,h4{{break-after:avoid}}
h1,h2,h3,h4{{line-height:1.25;margin:1.6em 0 .5em}} h1{{font-size:2em;margin-top:0}}
a{{color:{primary}}} hr{{border:0;border-top:1px solid {outline_variant}}}
code{{font-family:{mono}'DejaVu Sans Mono',ui-monospace,monospace;font-size:{code}px}}
:not(pre)>code{{background:{high};padding:.1em .35em;border-radius:6px}}
pre{{background:{high};border-radius:14px;padding:14px 18px;overflow:auto;margin:0}}
figure{{margin:1.2em 0;background:{container};border-radius:20px;padding:12px}}
figcaption{{display:flex;justify-content:space-between;gap:12px;font-weight:600;font-size:.9em;padding:2px 8px 10px;color:{variant}}}
.lines{{background:{secondary};color:{on_secondary};border-radius:999px;padding:0 10px;font-weight:500}}
.error{{color:{error}}}
blockquote{{margin:1em 0;padding:.1em 1em;border-left:4px solid {outline};color:{variant}}}
.callout{{margin:1em 0;border-left:4px solid;border-radius:6px 14px 14px 6px;padding:10px 16px}}
.callout-title{{font-weight:700;margin-bottom:2px}} .callout p{{margin:.3em 0}}
main table:not(.sheet){{border-collapse:collapse;margin:1em 0}} main th,main td{{border:1px solid {outline_variant};padding:6px 12px}} main th{{background:{container}}}
img{{max-width:100%}} li input{{margin-right:.5em}}
</style></head><body><table class=\"sheet\"><thead><tr><td><div class=\"gap\"></div></td></tr></thead><tbody><tr><td><main>{body}</main></td></tr></tbody><tfoot><tr><td><div class=\"gap\"></div></td></tr></tfoot></table></body></html>",
        ui = ui_font.map_or(String::new(), |f| format!("\"{}\",", f.replace('"', ""))),
        mono = code_font.map_or(String::new(), |f| format!("\"{}\",", f.replace('"', ""))),
        inter = base64(include_bytes!("../assets/inter-regular.ttf")),
        inter_bold = base64(include_bytes!("../assets/inter-semibold.ttf")),
        title = escape(title),
        scheme = if p.dark { "dark" } else { "light" },
        surface = hex(p.surface),
        text = hex(p.on_surface),
        size = crate::settings::text_size(),
        lh = crate::settings::line_height(),
        width = crate::settings::read_width(),
        primary = hex(p.primary),
        outline_variant = hex(p.outline_variant),
        outline = hex(p.outline),
        code = crate::settings::code_size(),
        high = hex(p.high),
        container = hex(p.container),
        variant = hex(p.on_surface_variant),
        secondary = hex(p.secondary_container),
        on_secondary = hex(p.on_secondary_container),
        error = hex(p.error),
    )
}

fn find_browser() -> Option<std::path::PathBuf> {
    let known = [
        "chromium",
        "google-chrome-stable",
        "google-chrome",
        "chrome",
    ];
    // On macOS and Windows browsers are not in PATH.
    let mut places: Vec<std::path::PathBuf> = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    ]
    .map(Into::into)
    .into();
    for folder in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(folder) = std::env::var_os(folder).map(std::path::PathBuf::from) {
            places.push(folder.join("Google/Chrome/Application/chrome.exe"));
            places.push(folder.join("Microsoft/Edge/Application/msedge.exe"));
        }
    }
    known
        .into_iter()
        .find_map(crate::platform::in_path)
        .or_else(|| places.into_iter().find(|p| p.is_file()))
}

/// Prints `html` to `pdf` with a headless Chromium-based browser.
pub fn print_pdf(
    html: &std::path::Path,
    pdf: &std::path::Path,
    profile: &std::path::Path,
) -> Result<(), String> {
    use std::process::Stdio;
    let browser = find_browser().ok_or("No Chromium or Chrome found to print the PDF")?;
    let _ = std::fs::remove_file(pdf);
    let mut child = crate::platform::command(&browser)
        .arg("--headless=new")
        .arg("--disable-gpu")
        .arg("--no-pdf-header-footer")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--print-to-pdf={}", pdf.display()))
        .arg(format!("file://{}", html.display()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", browser.display()))?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed().as_secs() > 60 => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Printing took too long".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
    if pdf.is_file() {
        Ok(())
    } else {
        Err("The browser did not produce a PDF".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn callouts_and_escaping() {
        let html = text_html("> [!warning] Careful\n> second line\n\n<b>x</b> & more");
        assert!(html.contains("callout-title"));
        assert!(html.contains("Careful"));
        assert!(html.contains("second line"));
        assert!(!html.contains("[!warning]"));
        assert!(code_html("a < b", "text").contains("&lt;"));
    }

    #[test]
    fn prints_a_pdf_when_a_browser_exists() {
        let keep = std::env::var_os("PROBOOK_PDF_DIR").map(std::path::PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("probook-pdf-{}", std::process::id()))
        });
        std::fs::create_dir_all(&dir).unwrap();
        let (html, pdf) = (dir.join("a.html"), dir.join("a.pdf"));
        std::fs::write(
            &html,
            page(
                "Test",
                &[],
                "# Hi\n\n> [!tip] Nice\n> text\n\n```rust\nfn main() {}\n```\n",
                None,
                None,
            ),
        )
        .unwrap();
        match print_pdf(&html, &pdf, &dir.join("profile")) {
            Ok(()) => assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF")),
            Err(e) => eprintln!("skipped: {e}"),
        }
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
