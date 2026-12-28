//! Small per-user settings file: which notebook folder to open and whether the intro was seen.
use serde_json::{json, Value};
use std::path::PathBuf;

/// Look and feel, edited on the settings page.
#[derive(Clone, PartialEq)]
pub struct Settings {
    pub theme: u8,
    /// `None` keeps the theme template's own accent.
    pub accent: Option<[u8; 3]>,
    pub ui_scale: f32,
    pub text_size: f32,
    pub code_size: f32,
    pub line_height: f32,
    pub read_width: f32,
    pub sidebar_width: f32,
    /// Share of the sidebar for the notes; the code tree gets the rest.
    pub sidebar_split: f32,
    /// Show who last changed the caret's line.
    pub blame: bool,
    pub ui_font: Option<crate::fonts::FontPick>,
    pub code_font: Option<crate::fonts::FontPick>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: 0, accent: None, ui_scale: 1.0, text_size: 16.0, code_size: 14.0, line_height: 1.6, read_width: 820.0, sidebar_width: 288.0, sidebar_split: 0.5, blame: true, ui_font: None, code_font: None }
    }
}

#[derive(Default, Clone)]
pub struct Config {
    pub onboarded: bool,
    pub vault: Option<String>,
    /// Every notebook that was opened once, newest first; the quick switcher lists these.
    pub vaults: Vec<String>,
    pub settings: Settings,
    /// Repository folders whose language servers may run (they can execute code from it).
    pub trusted: std::collections::BTreeSet<String>,
    /// Notebooks that write "Cited in …" comments above the code they cite.
    pub cite_comments: std::collections::BTreeSet<String>,
    /// Chosen icons per notebook: key `d:<folder>` or `n:<note>` → Lucide name and optional color.
    pub icons: std::collections::BTreeMap<String, std::collections::BTreeMap<String, IconPick>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconPick {
    pub name: String,
    pub color: Option<[u8; 3]>,
}

impl Config {
    pub fn icon(&self, vault: &str, key: &str) -> Option<&IconPick> {
        self.icons.get(vault)?.get(key)
    }

    pub fn set_icon(&mut self, vault: &str, key: &str, pick: Option<IconPick>) {
        let entry = self.icons.entry(vault.to_string()).or_default();
        match pick {
            Some(p) => {
                entry.insert(key.to_string(), p);
            }
            None => {
                entry.remove(key);
            }
        }
    }

    /// Icons follow a renamed or moved folder or note.
    pub fn move_icons(&mut self, vault: &str, prefix: &str, from: &str, to: &str) {
        let Some(map) = self.icons.get_mut(vault) else { return };
        let moved: Vec<(String, IconPick)> = map
            .iter()
            .filter(|(k, _)| k.strip_prefix(prefix).is_some_and(|r| r == from || r.starts_with(&format!("{from}/"))))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in moved {
            map.remove(&k);
            let rest = &k[prefix.len() + from.len()..];
            map.insert(format!("{prefix}{to}{rest}"), v);
        }
    }
}

impl Config {
    /// Remembers a notebook folder at the top of the list.
    pub fn remember(&mut self, path: &str) {
        self.vaults.retain(|v| v != path);
        self.vaults.insert(0, path.to_string());
        self.vaults.truncate(30);
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("probook").join("config.json"))
}

impl Config {
    pub fn load() -> Config {
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return Config::default() };
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let d = Settings::default();
        let s = &v["settings"];
        let f = |k: &str, d: f32, lo: f32, hi: f32| s[k].as_f64().map_or(d, |x| (x as f32).clamp(lo, hi));
        Config {
            onboarded: v["onboarded"].as_bool().unwrap_or(false),
            vault: v["vault"].as_str().map(String::from),
            vaults: v["vaults"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            trusted: v["trusted"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            cite_comments: v["cite_comments"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            icons: v["icons"].as_object().map(|o| o.iter().map(|(vault, m)| (vault.clone(), m.as_object().map(|m| m.iter().filter_map(|(k, e)| Some((k.clone(), IconPick { name: e["name"].as_str()?.to_string(), color: e["color"].as_array().and_then(|a| Some([a.first()?.as_u64()? as u8, a.get(1)?.as_u64()? as u8, a.get(2)?.as_u64()? as u8])) }))).collect()).unwrap_or_default())).collect()).unwrap_or_default(),
            settings: Settings {
                theme: s["theme"].as_u64().unwrap_or(0).min(8) as u8,
                accent: s["accent"].as_array().and_then(|a| Some([a.first()?.as_u64()? as u8, a.get(1)?.as_u64()? as u8, a.get(2)?.as_u64()? as u8])),
                ui_scale: f("ui_scale", d.ui_scale, 0.7, 1.6),
                text_size: f("text_size", d.text_size, 12.0, 26.0),
                code_size: f("code_size", d.code_size, 10.0, 24.0),
                line_height: f("line_height", d.line_height, 1.1, 2.2),
                read_width: f("read_width", d.read_width, 500.0, 1400.0),
                sidebar_width: f("sidebar_width", d.sidebar_width, 220.0, 700.0),
                sidebar_split: f("sidebar_split", d.sidebar_split, 0.15, 0.85),
                blame: s["blame"].as_bool().unwrap_or(d.blame),
                ui_font: pick_from(&s["ui_font"]),
                code_font: pick_from(&s["code_font"]),
            },
        }
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, json!({
            "onboarded": self.onboarded,
            "vault": self.vault,
            "vaults": self.vaults,
            "trusted": self.trusted,
            "cite_comments": self.cite_comments,
            "icons": self.icons.iter().map(|(v, m)| (v.clone(), m.iter().map(|(k, p)| (k.clone(), json!({"name": p.name, "color": p.color.map(|c| c.to_vec())}))).collect::<serde_json::Map<String, Value>>().into())).collect::<serde_json::Map<String, Value>>(),
            "settings": {
                "theme": self.settings.theme, "accent": self.settings.accent.map(|a| a.to_vec()), "ui_scale": self.settings.ui_scale,
                "text_size": self.settings.text_size, "code_size": self.settings.code_size,
                "line_height": self.settings.line_height, "read_width": self.settings.read_width, "sidebar_width": self.settings.sidebar_width, "sidebar_split": self.settings.sidebar_split, "blame": self.settings.blame,
                "ui_font": pick_to(&self.settings.ui_font), "code_font": pick_to(&self.settings.code_font),
            },
        }).to_string());
    }
}

/// Local notebooks live in the user's data folder (`~/.local/share/probook/default` on Linux).
pub fn default_vault() -> String {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("probook").join("default").to_string_lossy().into_owned()
}

/// Like `is_notebook()` in the backend, which also moves a folder with the old name.
pub fn is_notebook(folder: &std::path::Path) -> bool {
    [".notebook", ".zitatbuch"].iter().any(|name| folder.join(name).is_dir())
}

/// Where a notebook really lives. A notebook always belongs to a repository: a Git repository
/// that is picked keeps its notebook in `<repo>/.probook`, as does a folder prepared with `probook init`; anything else is a local notebook.
/// Mirrors `locate()` in the backend. Returns (notebook folder, host repository).
// Cited in [[Development/Notebook and files]]
pub fn locate(path: &str) -> (PathBuf, Option<PathBuf>) {
    let mut p = PathBuf::from(path);
    if p.file_name().is_some_and(|n| n == ".probook") {
        p.pop();
    }
    if is_notebook(&p) {
        (p, None)
    } else if p.join(".git").exists() || p.join(".probook").is_dir() {
        // The folder may lie inside a bigger repository, which is then the one to quote from.
        (p.join(".probook"), p.ancestors().find(|a| a.join(".git").exists()).map(PathBuf::from))
    } else {
        (p, None)
    }
}

/// The name the backend gives the host repository in citations.
pub fn host_name(host: &std::path::Path) -> String {
    let raw = host.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let clean: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let clean = clean.trim_start_matches(['.', '-']).to_string();
    if clean.is_empty() { "repo".into() } else { clean }
}

fn pick_from(v: &Value) -> Option<crate::fonts::FontPick> {
    Some(crate::fonts::FontPick {
        name: v["name"].as_str()?.to_string(),
        path: PathBuf::from(v["path"].as_str()?),
        index: v["index"].as_u64().unwrap_or(0) as u32,
        bold: v["bold_path"].as_str().map(|p| (PathBuf::from(p), v["bold_index"].as_u64().unwrap_or(0) as u32)),
    })
}

fn pick_to(p: &Option<crate::fonts::FontPick>) -> Value {
    match p {
        None => Value::Null,
        Some(p) => json!({
            "name": p.name, "path": p.path.to_string_lossy(), "index": p.index,
            "bold_path": p.bold.as_ref().map(|b| b.0.to_string_lossy().into_owned()), "bold_index": p.bold.as_ref().map(|b| b.1),
        }),
    }
}
