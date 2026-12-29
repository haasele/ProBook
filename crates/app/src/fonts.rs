//! System fonts: scan once in the background, pick families on the settings page.
use std::path::PathBuf;
use std::sync::OnceLock;

/// A chosen font, stored in the config so no scan is needed at startup.
#[derive(Clone, PartialEq, Debug)]
pub struct FontPick {
    pub name: String,
    pub path: PathBuf,
    pub index: u32,
    pub bold: Option<(PathBuf, u32)>,
}

#[derive(Clone)]
pub struct Family {
    pub pick: FontPick,
    pub mono: bool,
}

static LIST: OnceLock<Vec<Family>> = OnceLock::new();

/// Starts the scan on a worker thread (a few hundred ms with many fonts installed).
pub fn start_scan(ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let _ = LIST.set(scan());
        ctx.request_repaint();
    });
}

pub fn list() -> Option<&'static Vec<Family>> {
    LIST.get()
}

fn scan() -> Vec<Family> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let file = |src: &fontdb::Source| match src {
        fontdb::Source::File(p) => Some(p.clone()),
        fontdb::Source::SharedFile(p, _) => Some(p.clone()),
        fontdb::Source::Binary(_) => None,
    };
    let mut by_name: std::collections::BTreeMap<String, Family> = std::collections::BTreeMap::new();
    for face in db.faces() {
        let Some(name) = face.families.first().map(|f| f.0.clone()) else {
            continue;
        };
        let Some(path) = file(&face.source) else {
            continue;
        };
        if face.style != fontdb::Style::Normal || name.starts_with('.') {
            continue;
        }
        let entry = by_name.entry(name.clone()).or_insert_with(|| Family {
            pick: FontPick {
                name,
                path: path.clone(),
                index: face.index,
                bold: None,
            },
            mono: face.monospaced,
        });
        // Prefer the regular weight as the base face and a real bold as its bold.
        let w = face.weight.0;
        if w == 400 {
            entry.pick.path = path;
            entry.pick.index = face.index;
        } else if (600..=800).contains(&w) && entry.pick.bold.is_none() {
            entry.pick.bold = Some((path, face.index));
        }
    }
    by_name.into_values().collect()
}
