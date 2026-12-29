//! Icons and colors for source files, by name and extension (Lucide glyphs, tinted per language).
use eframe::egui::Color32;

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// (Lucide icon name, color) for a file name.
pub fn of(name: &str) -> (&'static str, Color32) {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "license" | "licence" | "copying" => return ("scale", rgb(0xa8, 0xb0, 0xc0)),
        "dockerfile" | "containerfile" => return ("container", rgb(0x3b, 0x9a, 0xe0)),
        "makefile" | "justfile" => return ("cog", rgb(0xe0, 0x8a, 0x3c)),
        ".gitignore" | ".gitattributes" | ".gitmodules" => {
            return ("git-branch", rgb(0xe8, 0x5d, 0x4a));
        }
        "readme" | "readme.md" => return ("book-open", rgb(0x5a, 0xa9, 0xe6)),
        "cargo.lock" | "uv.lock" | "package-lock.json" | "poetry.lock" | "yarn.lock" => {
            return ("lock", rgb(0xa8, 0xb0, 0xc0));
        }
        _ => {}
    }
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        "py" | "pyi" | "pyw" => ("file-code", rgb(0x4b, 0x8b, 0xbe)),
        "rs" => ("cog", rgb(0xe0, 0x7a, 0x4a)),
        "js" | "mjs" | "cjs" | "jsx" => ("file-code", rgb(0xe8, 0xc9, 0x2f)),
        "ts" | "tsx" => ("file-code", rgb(0x3b, 0x82, 0xd6)),
        "go" => ("file-code", rgb(0x3a, 0xb8, 0xd0)),
        "java" | "kt" | "kts" | "scala" => ("coffee", rgb(0xe0, 0x6a, 0x3a)),
        "c" | "h" | "cpp" | "cc" | "hpp" | "cs" => ("file-code", rgb(0x6a, 0x8f, 0xe0)),
        "rb" => ("gem", rgb(0xd8, 0x4a, 0x4a)),
        "php" => ("file-code", rgb(0x8a, 0x7a, 0xc8)),
        "swift" | "lua" | "zig" | "dart" | "ex" | "exs" | "hs" => {
            ("file-code", rgb(0xe0, 0x8a, 0x4a))
        }
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" => ("terminal", rgb(0x6a, 0xc8, 0x7a)),
        "json" | "jsonc" | "json5" => ("braces", rgb(0xe8, 0xc9, 0x6a)),
        "toml" | "ini" | "cfg" | "conf" | "env" => ("settings", rgb(0xa8, 0xb0, 0xc0)),
        "yaml" | "yml" => ("file-sliders", rgb(0xd8, 0x6a, 0x6a)),
        "md" | "markdown" | "mdx" => ("file-text", rgb(0x5a, 0xa9, 0xe6)),
        "txt" | "rst" | "log" => ("file-text", rgb(0xa8, 0xb0, 0xc0)),
        "html" | "htm" | "xml" | "vue" | "svelte" => ("code-xml", rgb(0xe0, 0x7a, 0x4a)),
        "css" | "scss" | "sass" | "less" => ("palette", rgb(0x5a, 0x8a, 0xe0)),
        "sql" | "db" | "sqlite" => ("database", rgb(0xa8, 0x8a, 0xe0)),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "svg" => {
            ("image", rgb(0x5a, 0xc8, 0xa8))
        }
        "pdf" => ("file-text", rgb(0xd8, 0x5a, 0x5a)),
        "zip" | "gz" | "tar" | "xz" | "7z" => ("archive", rgb(0xc8, 0xa8, 0x5a)),
        "lock" => ("lock", rgb(0xa8, 0xb0, 0xc0)),
        "ttf" | "otf" | "woff" | "woff2" => ("type", rgb(0xa8, 0xb0, 0xc0)),
        _ => ("file", rgb(0xa8, 0xb0, 0xc0)),
    }
}

/// The glyph to paint (falls back to a plain file).
pub fn glyph(name: &str) -> (char, Color32) {
    let (icon, color) = of(name);
    (
        crate::lucide::glyph(icon)
            .or_else(|| crate::lucide::glyph("file"))
            .unwrap_or('?'),
        color,
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_exists() {
        for name in [
            "a.py",
            "a.rs",
            "a.js",
            "a.ts",
            "a.go",
            "a.java",
            "a.c",
            "a.rb",
            "a.php",
            "a.swift",
            "a.sh",
            "a.json",
            "a.toml",
            "a.yml",
            "a.md",
            "a.txt",
            "a.html",
            "a.css",
            "a.sql",
            "a.png",
            "a.pdf",
            "a.zip",
            "a.lock",
            "a.ttf",
            "a.xyz",
            "LICENSE",
            "Dockerfile",
            "Makefile",
            ".gitignore",
            "README",
            "Cargo.lock",
        ] {
            let (icon, _) = super::of(name);
            assert!(crate::lucide::glyph(icon).is_some(), "{name} → {icon}");
        }
    }
}
