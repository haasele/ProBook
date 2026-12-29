//! Lucide icon pack (ISC license, see assets/lucide/LICENSE): names → glyphs of the bundled font.
use eframe::egui::{FontFamily, FontId};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const FONT_BYTES: &[u8] = include_bytes!("../assets/lucide/lucide.ttf");
const CODEPOINTS: &str = include_str!("../assets/lucide/codepoints.json");

/// All icons sorted by name.
pub fn all() -> &'static Vec<(String, char)> {
    static ALL: OnceLock<Vec<(String, char)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let map: HashMap<String, u32> = serde_json::from_str(CODEPOINTS).unwrap_or_default();
        let mut v: Vec<(String, char)> = map
            .into_iter()
            .filter_map(|(n, c)| Some((n, char::from_u32(c)?)))
            .collect();
        v.sort();
        v
    })
}

pub fn glyph(name: &str) -> Option<char> {
    all()
        .binary_search_by(|(n, _)| n.as_str().cmp(name))
        .ok()
        .map(|i| all()[i].1)
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("lucide".into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_resolve() {
        assert!(super::all().len() > 1000);
        assert!(super::glyph("folder").is_some());
        assert!(super::glyph("does-not-exist").is_none());
    }
}
