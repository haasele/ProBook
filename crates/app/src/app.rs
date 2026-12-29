//! State and backend communication. Drawing lives in `views.rs`, `explorer.rs` and `workspace.rs`.
use crate::backend::Backend;
use crate::config::{self, Config};
use crate::intro::Onboarding;
use crate::theme;
use eframe::egui;
use egui_commonmark::CommonMarkCache;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const TITLE_DELAY: Duration = Duration::from_millis(1500);
const AUTOSAVE: Duration = Duration::from_millis(1200);
const LIVE: Duration = Duration::from_secs(3);
const FETCH: Duration = Duration::from_secs(300);

// Cited in [[Development/Window]]
#[derive(Clone, PartialEq, Debug)]
pub enum Doc {
    Note(String),
    File {
        repo: String,
        path: String,
    },
    /// File outside the repositories (a library a definition led to). Read-only.
    External(String),
    /// Empty tab with the "new note / go to file" page.
    NewTab(u32),
    Graph,
    Settings,
    Terminal,
}

impl Doc {
    pub fn title(&self) -> String {
        match self {
            Doc::Note(n) => n.rsplit('/').next().unwrap_or(n).to_string(),
            Doc::File { repo, path } => {
                format!("{repo}: {}", path.rsplit('/').next().unwrap_or(path))
            }
            Doc::External(p) => p.rsplit('/').next().unwrap_or(p).to_string(),
            Doc::NewTab(_) => "New tab".into(),
            Doc::Graph => "Source control".into(),
            Doc::Settings => "Settings".into(),
            Doc::Terminal => "Terminal".into(),
        }
    }

    pub fn key(&self) -> String {
        match self {
            Doc::Note(n) => format!("note:{n}"),
            Doc::File { repo, path } => format!("file:{repo}:{path}"),
            Doc::External(p) => format!("external:{p}"),
            Doc::NewTab(i) => format!("new:{i}"),
            Doc::Graph => "graph".into(),
            Doc::Settings => "settings".into(),
            Doc::Terminal => "terminal".into(),
        }
    }

    /// Notes and Markdown files of a repository have the reading, split and live views.
    // Cited in [[Development/Window]]
    pub fn is_markdown(&self) -> bool {
        match self {
            Doc::Note(_) => true,
            Doc::File { path, .. } => path.rsplit_once('.').is_some_and(|(_, e)| {
                e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
            }),
            _ => false,
        }
    }

    /// Name under which the backend renders it; a note's name can't contain ':'.
    pub fn render_name(&self) -> String {
        match self {
            Doc::Note(n) => n.clone(),
            Doc::File { repo, path } => format!("{repo}:{path}"),
            other => other.key(),
        }
    }

    /// Pages that are not documents (nothing to load or save).
    pub fn is_page(&self) -> bool {
        matches!(
            self,
            Doc::NewTab(_) | Doc::Graph | Doc::Settings | Doc::Terminal
        )
    }
}

/// Find bar of the code editor.
/// Code of a note that is about to run.
#[derive(Clone)]
pub struct RunJob {
    pub lang: String,
    pub code: String,
    pub key: String,
    /// The citation it comes from: it then runs in that project.
    pub cite: Option<String>,
}

#[derive(Clone)]
pub struct Find {
    pub doc: Doc,
    pub query: String,
    pub current: usize,
    pub goto: bool,
    pub focus: bool,
}

pub struct Tab {
    pub doc: Doc,
    pub text: String,
    pub saved: String,
    pub loaded: bool,
    pub edited: Instant,
    pub cursor: Option<usize>,
    pub symbols: Vec<Value>,
    /// Shared, so drawing doesn't copy the whole page every frame.
    pub preview: Rc<Vec<Value>>,
    pub rendered: Option<String>,
    /// The note's file name follows its first line.
    pub synced: bool,
}

impl Tab {
    pub fn dirty(&self) -> bool {
        self.loaded && self.text != self.saved
    }
}

pub enum Request {
    Tree,
    Load(Doc),
    Save(Doc, String),
    Render(String),
    Symbols(String, String),
    Plugin,
    Graph(Option<String>),
    GitStatus(Option<String>),
    GitDiff(String),
    GitDone,
    Blame(String),
    Search(String),
    RepoStatus(String),
    /// Create, move, copy or delete a repository file; (old, new) document when tabs must follow.
    FileOp(Option<(Doc, Doc)>),
    /// Document key.
    Database(String),
    FileDiff,
    FileHistory,
    FileCommit(String),
    RemoteUrl,
    CitePlan,
    CiteWrite(Value),
    CommitFiles(String),
    CommitDiff(String, String),
    History,
    /// A citation of this note was marked as reviewed.
    Reviewed(Doc),
    /// Key of the output it fills.
    Run(String),
    Action,
}

/// How a note is shown in a pane.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// Obsidian-style: formatted while you type, Markdown marks show on the current line.
    Live,
    Source,
    Split,
    Read,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Splash,
    Onboarding,
    Main,
}

/// What a finished folder picker was asked for.
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    OnboardingVault,
    SwitchVault,
    RepoFolder,
    PluginFile,
}

#[derive(Clone, Copy, PartialEq)]
pub enum NodeKind {
    Note,
    Folder,
}

pub enum Dialog {
    Switcher {
        query: String,
        selected: usize,
    },
    NewFolder {
        name: String,
    },
    Rename {
        kind: NodeKind,
        old: String,
        name: String,
    },
    Delete {
        kind: NodeKind,
        name: String,
    },
    AddRepo {
        url: String,
        name: String,
    },
    Bundle {
        name: String,
        revs: HashMap<String, String>,
    },
    History {
        cite: String,
        versions: Option<Vec<Value>>,
        selected: usize,
    },
    /// Pick a Lucide icon and color for a folder (`d:path`) or note (`n:path`).
    Icon {
        key: String,
        label: String,
        query: String,
        color: Option<[u8; 3]>,
    },
    Run(RunJob),
}

/// A column of tabs. Several groups sit side by side.
pub struct Group {
    pub docs: Vec<Doc>,
    pub active: usize,
    pub mode: Mode,
    /// Width share of its column (read from the column's first pane).
    pub weight: f32,
    /// Height share inside its column.
    pub vweight: f32,
    /// Sits below the previous pane in the same column instead of starting a new one.
    pub stacked: bool,
}

impl Group {
    pub fn new() -> Group {
        Group {
            docs: vec![],
            active: 0,
            mode: Mode::Live,
            weight: 1.0,
            vweight: 1.0,
            stacked: false,
        }
    }

    pub fn current(&self) -> Option<&Doc> {
        self.docs.get(self.active)
    }
}

/// Where a dragged tab would land.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Tab(usize, usize),
    Group(usize),
    Split(usize, bool),
    /// New pane above (false) or below (true) the pane.
    Stack(usize, bool),
}

pub struct DragTab {
    pub doc: Doc,
}

pub struct Gui {
    backend: Backend,
    pending: HashMap<u64, Request>,
    pub notes: Vec<String>,
    pub folders: Vec<String>,
    pub repos: Vec<Value>,
    pub vault_changes: u64,
    pub symbols: HashMap<(String, String), Vec<Value>>,
    /// Open documents (each once); `groups` decides where they are shown.
    pub tabs: Vec<Tab>,
    pub groups: Vec<Group>,
    pub focus: usize,
    pub drag: Option<DragTab>,
    pub completion: Option<crate::completion::Completion>,
    /// Open this file and put the caret on the line (repo file, 1-based line).
    pub jump: Option<(Doc, usize, usize)>,
    pub graph: crate::graph::GraphState,
    pub git: crate::gitpage::Status,
    /// "Cited in …" comments should be brought up to date after this moment.
    pub comments_due: Option<Instant>,
    /// Note to print as PDF as soon as it is loaded and rendered.
    pub pending_render: Option<Doc>,
    pub blame: std::collections::HashMap<String, std::sync::Arc<Vec<Value>>>,
    pub blame_asked: std::collections::HashSet<String>,
    pub term: crate::terminal::Terminals,
    pub plugin_url: String,
    pub plugin_confirm: Option<crate::settings::PluginSource>,
    pub comp_dismissed: Option<(Doc, usize)>,
    /// Where the suggestion list was drawn last frame (a click on it must not close it).
    pub comp_rect: Option<egui::Rect>,
    next_new: u32,
    pub dialog: Option<Dialog>,
    pub status: String,
    pub outputs: HashMap<String, (bool, String)>,
    pub trusted: HashSet<String>,
    pub auto_update: bool,
    pub markdown: CommonMarkCache,
    pub screen: Screen,
    pub opened: bool,
    pub backend_down: bool,
    ctx: egui::Context,
    pub onboarding: Onboarding,
    pub config: Config,
    pub vault: String,
    pub toast: String,
    /// Say "Saved" once the pending writes are confirmed.
    pub announce_save: bool,
    pub toast_at: f64,
    pub picking: bool,
    pub sidebar_open: bool,
    pub expanded: HashSet<String>,
    pub sort_desc: bool,
    pub spot: Option<crate::spotlight::Spot>,
    pub shift_down: bool,
    pub shift_at: Option<f64>,
    /// Explorer row being renamed inline, and the row being dragged.
    pub renaming: Option<(NodeKind, String)>,
    pub drag_node: Option<(NodeKind, String)>,
    /// Tabs that stay open when the others are closed (by document key).
    pub pinned: HashSet<String>,
    /// First line of each note, from the backend (display names in the explorer).
    pub titles: HashMap<String, String>,
    pub find: Option<Find>,
    pub media: crate::media::State,
    pub lsp: crate::lsp::State,
    pub files: crate::files::State,
    /// Files the backend reported as binary (document keys).
    pub binary_files: HashSet<String>,
    /// The binary files that are SQLite databases.
    pub databases: HashMap<String, crate::database::Database>,
    /// Git state of every repository file: repo → path → letter (M, A, D, R, U).
    pub repo_status: HashMap<String, HashMap<String, char>>,
    pub repo_branch: HashMap<String, String>,
    pub repo_status_stale: bool,
    picks: Receiver<(Pick, Option<PathBuf>)>,
    render_tx: Sender<String>,
    render_rx: Receiver<String>,
    pick_tx: Sender<(Pick, Option<PathBuf>)>,
    last_live: Instant,
    last_fetch: Option<Instant>,
    disk_checked: Instant,
    /// Time and size of open files when they were last compared with their tab.
    disk: HashMap<String, (std::time::SystemTime, u64)>,
}

fn string(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

impl Gui {
    pub fn new(ctx: &egui::Context, cli_vault: Option<String>, note: &str) -> anyhow::Result<Self> {
        let started = Backend::start(ctx.clone());
        Ok(Self::build(ctx, cli_vault, note, started))
    }

    fn build(
        ctx: &egui::Context,
        cli_vault: Option<String>,
        note: &str,
        started: anyhow::Result<Backend>,
    ) -> Self {
        theme::install(ctx);
        egui_extras::install_image_loaders(ctx);
        crate::fonts::start_scan(ctx.clone());
        let (mut config, config_error) = match Config::load() {
            Ok(config) => (config, None),
            Err(e) => (Config::default(), Some(format!("Error: {e:#}"))),
        };
        crate::settings::apply(ctx, &config.settings);
        let vault = cli_vault
            .clone()
            .or_else(|| config.vault.clone())
            .unwrap_or_else(config::default_vault);
        let (pick_tx, picks) = channel();
        let (render_tx, render_rx) = channel();
        let ready = config.onboarded || cli_vault.is_some();
        if ready && cli_vault.is_none() {
            config.remember(&vault);
        }
        let (backend, failure) = match started {
            Ok(b) => (b, None),
            Err(e) => (Backend::dead(), Some(format!("Error: {e:#}"))),
        };
        let mut gui = Gui {
            backend,
            pending: HashMap::new(),
            notes: vec![],
            folders: vec![],
            repos: vec![],
            vault_changes: 0,
            symbols: HashMap::new(),
            tabs: vec![],
            groups: vec![Group::new()],
            focus: 0,
            drag: None,
            completion: None,
            jump: None,
            graph: Default::default(),
            git: Default::default(),
            comments_due: None,
            pending_render: None,
            blame: Default::default(),
            blame_asked: Default::default(),
            term: Default::default(),
            plugin_url: String::new(),
            plugin_confirm: None,
            comp_dismissed: None,
            comp_rect: None,
            next_new: 0,
            dialog: None,
            status: "Starting backend…".into(),
            outputs: HashMap::new(),
            trusted: HashSet::new(),
            auto_update: true,
            markdown: CommonMarkCache::default(),
            screen: Screen::Splash,
            opened: false,
            backend_down: false,
            ctx: ctx.clone(),
            onboarding: Onboarding::new(vault.clone()),
            config,
            vault,
            toast: String::new(),
            announce_save: false,
            toast_at: f64::NEG_INFINITY,
            picking: false,
            sidebar_open: true,
            expanded: HashSet::new(),
            sort_desc: false,
            spot: None,
            shift_down: false,
            shift_at: None,
            renaming: None,
            drag_node: None,
            pinned: HashSet::new(),
            titles: HashMap::new(),
            find: None,
            media: Default::default(),
            lsp: Default::default(),
            files: Default::default(),
            binary_files: HashSet::new(),
            databases: HashMap::new(),
            repo_status: HashMap::new(),
            repo_branch: HashMap::new(),
            repo_status_stale: true,
            picks,
            pick_tx,
            render_tx,
            render_rx,
            last_live: Instant::now(),
            last_fetch: None,
            disk_checked: Instant::now(),
            disk: HashMap::new(),
        };
        if let Some(f) = failure.or(config_error) {
            gui.status = f;
        }
        if ready {
            gui.open_vault(note);
        }
        gui
    }

    /// Tell the backend which folder is the notebook and open its start note.
    pub fn open_vault(&mut self, note: &str) {
        self.opened = true;
        let vault = self.vault.clone();
        self.send(Request::Action, "open", json!({"path": vault}));
        self.refresh_tree();
        // `file:repo:path/to/file` opens a repository file instead of a note.
        match note.strip_prefix("page:") {
            Some("graph") => return self.open(Doc::Graph),
            Some("settings") => return self.open(Doc::Settings),
            Some("terminal") => return self.open(Doc::Terminal),
            Some("git") => return self.open(Doc::Graph),
            _ => {}
        }
        match note.strip_prefix("file:").and_then(|r| r.split_once(':')) {
            Some((repo, path)) => self.open(Doc::File {
                repo: repo.into(),
                path: path.into(),
            }),
            None => self.open(Doc::Note(note.to_string())),
        }
    }

    fn reset_workspace(&mut self) {
        self.tabs.clear();
        self.groups = vec![Group::new()];
        self.focus = 0;
    }

    /// Stores the settings; a failure shows in the status bar.
    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save() {
            self.status = format!("Error: {e:#}");
        }
    }

    /// Opens a file or folder in the program the system has for it.
    pub fn open_default(&mut self, target: &Path) {
        if let Err(e) = crate::files::open_default(target) {
            self.status = format!("Error: {e:#}");
        }
    }

    /// Switch to another notebook folder and remember it.
    pub fn switch_vault(&mut self, path: String) {
        self.save_all();
        self.reset_workspace();
        self.notes.clear();
        self.folders.clear();
        self.repos.clear();
        self.symbols.clear();
        self.graph = Default::default();
        self.stop_servers();
        self.lsp = Default::default();
        self.files = Default::default();
        self.vault = path.clone();
        self.config.remember(&path);
        self.config.vault = Some(path);
        self.save_config();
        self.open_vault("Start");
    }

    /// Start a fresh backend process after it stopped and reopen the notebook.
    pub fn restart_backend(&mut self) {
        match Backend::start(self.ctx.clone()) {
            Ok(backend) => {
                self.backend = backend;
                self.backend_down = false;
                self.pending.clear();
                self.reset_workspace();
                self.status = "Backend restarted".into();
                self.open_vault("Start");
            }
            Err(e) => self.status = format!("Error: {e}"),
        }
    }

    pub fn finish_onboarding(&mut self) {
        self.vault = self.onboarding.vault.clone();
        self.config.vault = Some(self.vault.clone());
        self.config.remember(&self.vault.clone());
        self.config.onboarded = true;
        self.save_config();
        self.screen = Screen::Main;
        self.open_vault("Start");
    }

    /// Native folder dialog on a worker thread so the UI keeps animating.
    pub fn pick_folder(&mut self, ctx: &egui::Context, purpose: Pick, start: &str) {
        if self.picking {
            return;
        }
        self.picking = true;
        let (tx, ctx, start) = (self.pick_tx.clone(), ctx.clone(), PathBuf::from(start));
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(match purpose {
                Pick::RepoFolder => "Choose a repository folder",
                _ => "Choose a notebook folder",
            });
            let dir = if start.is_dir() {
                Some(start.clone())
            } else {
                start.parent().filter(|p| p.is_dir()).map(PathBuf::from)
            };
            if let Some(d) = dir {
                dialog = dialog.set_directory(d);
            }
            if purpose == Pick::PluginFile {
                let file = rfd::FileDialog::new()
                    .set_title("Choose a plugin (.py)")
                    .add_filter("Python plugin", &["py"])
                    .pick_file();
                let _ = tx.send((purpose, file));
            } else {
                let _ = tx.send((purpose, dialog.pick_folder()));
            }
            ctx.request_repaint();
        });
    }

    fn picked(&mut self) {
        while let Ok((purpose, path)) = self.picks.try_recv() {
            self.picking = false;
            let Some(path) = path else { continue };
            let text = path.to_string_lossy().into_owned();
            match purpose {
                Pick::OnboardingVault => self.onboarding.vault = text,
                Pick::PluginFile => {
                    self.plugin_confirm = Some(crate::settings::PluginSource::File(path.clone()))
                }
                Pick::SwitchVault => self.switch_vault(text),
                Pick::RepoFolder => {
                    if let Some(Dialog::AddRepo { url, name }) = &mut self.dialog {
                        if name.is_empty() {
                            *name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                        }
                        *url = text;
                    }
                }
            }
        }
    }

    pub fn send(&mut self, request: Request, method: &str, params: Value) {
        let id = self.backend.send(method, params);
        self.pending.insert(id, request);
    }

    pub fn waiting(&self, f: impl Fn(&Request) -> bool) -> bool {
        self.pending.values().any(f)
    }

    pub fn refresh_tree(&mut self) {
        self.repo_status_stale = true;
        if !self.waiting(|r| matches!(r, Request::Tree)) {
            self.send(Request::Tree, "tree", json!({}));
        }
    }

    pub fn pick_plugin_file(&mut self, ctx: &egui::Context) {
        self.pick_folder(ctx, Pick::PluginFile, "");
    }

    /// Per-line blame of a document (asks the backend the first time and after every save).
    pub fn blame_info(&mut self, doc: &Doc) -> Option<std::sync::Arc<Vec<Value>>> {
        if !self.config.settings.blame {
            return None;
        }
        let key = doc.key();
        if !self.blame_asked.contains(&key) && !self.backend_down {
            let (repo, path) = match doc {
                Doc::Note(n) => (None, format!("notes/{n}.md")),
                Doc::File { repo, path } => (Some(repo.clone()), path.clone()),
                _ => return None,
            };
            self.blame_asked.insert(key.clone());
            self.send(
                Request::Blame(key.clone()),
                "git.blame",
                json!({"path": path, "repo": repo}),
            );
        }
        self.blame.get(&key).cloned()
    }

    /// Renders the note in the current theme (like Read mode) to a PDF and opens it.
    /// A headless Chromium/Chrome does the printing; without one the HTML is opened instead.
    pub fn render_page(&mut self, doc: &Doc) {
        let Some(tab) = self.tab(doc) else { return };
        let title = doc.title();
        let fonts = (
            self.config
                .settings
                .ui_font
                .as_ref()
                .map(|f| f.name.clone()),
            self.config
                .settings
                .code_font
                .as_ref()
                .map(|f| f.name.clone()),
        );
        let html = crate::export::page(
            &title,
            &tab.preview,
            &tab.text,
            fonts.0.as_deref(),
            fonts.1.as_deref(),
        );
        let dir = crate::platform::cache_dir().join("probook/render");
        let name: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let (html_path, pdf_path) = (
            dir.join(format!("{name}.html")),
            dir.join(format!("{name}.pdf")),
        );
        if let Err(e) =
            std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&html_path, html))
        {
            self.status = format!("Error: {e}");
            return;
        }
        self.status = "Rendering PDF…".into();
        let (tx, ctx) = (self.render_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (shown, message) =
                match crate::export::print_pdf(&html_path, &pdf_path, &dir.join("profile")) {
                    Ok(()) => (&pdf_path, format!("PDF saved to {}", pdf_path.display())),
                    Err(why) => (
                        &html_path,
                        format!("{why}. Opened the HTML instead: {}", html_path.display()),
                    ),
                };
            let message = match crate::files::open_default(shown) {
                Ok(()) => message,
                Err(e) => format!("Error: {e:#}. The page is in {}", shown.display()),
            };
            let _ = tx.send(message);
            ctx.request_repaint();
        });
    }

    /// Opens the bundle dialog (reached from a page's context menu).
    pub fn open_bundle(&mut self) {
        self.save_all();
        self.dialog = Some(Dialog::Bundle {
            name: String::new(),
            revs: HashMap::new(),
        });
    }

    pub fn goto_source(&mut self, repo: &str, path: &str, line: usize, end: usize) {
        let doc = Doc::File {
            repo: repo.into(),
            path: path.into(),
        };
        self.open(doc.clone());
        self.jump = Some((doc, line.max(1), end.max(line).max(1)));
    }

    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }

    pub fn copy(&mut self, text: String, message: &str) {
        self.ctx.copy_text(text);
        self.status = message.into();
    }

    /// File system path of a document (notes and repository files).
    pub fn doc_path(&self, doc: &Doc) -> Option<PathBuf> {
        let (root, host) = config::locate(&self.vault);
        match doc {
            Doc::Note(n) => Some(root.join("notes").join(format!("{n}.md"))),
            Doc::File { repo, path } => Some(match &host {
                Some(h) if *repo == config::host_name(h) => h.join(path),
                _ => root.join("repositories").join(repo).join(path),
            }),
            Doc::External(p) => Some(PathBuf::from(p)),
            Doc::NewTab(_) | Doc::Graph | Doc::Settings | Doc::Terminal => None,
        }
    }

    /// Path relative to the notebook (notes) or repository (files).
    pub fn doc_rel_path(doc: &Doc) -> Option<String> {
        match doc {
            Doc::Note(n) => Some(format!("{n}.md")),
            Doc::File { path, .. } | Doc::External(path) => Some(path.clone()),
            _ => None,
        }
    }

    /// Opens a document in a second ProBook window.
    pub fn open_in_new_window(&mut self, doc: &Doc) {
        self.save_all();
        let spec = match doc {
            Doc::Note(n) => n.clone(),
            Doc::File { repo, path } => format!("file:{repo}:{path}"),
            _ => return,
        };
        match crate::platform::window_program().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--wait")
                .arg(&self.vault)
                .arg(spec)
                .spawn()
        }) {
            Ok(_) => self.status = "Opened in a new window".into(),
            Err(e) => self.status = format!("Error: couldn't start a new window ({e})"),
        }
    }

    /// Follows a link relative to the file it stands in, as on GitHub.
    pub fn open_relative(&mut self, from: &Doc, link: &str) {
        let Doc::File { repo, path } = from else {
            return;
        };
        let link = link
            .split('#')
            .next()
            .unwrap_or_default()
            .replace("%20", " ");
        let mut parts: Vec<&str> = path.split('/').collect();
        parts.pop();
        for p in link.split('/') {
            match p {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                p => parts.push(p),
            }
        }
        let target = parts.join("/");
        let known = self.repos.iter().any(|r| {
            r["name"] == **repo
                && r["files"]
                    .as_array()
                    .is_some_and(|f| f.iter().any(|f| f == target.as_str()))
        });
        if known {
            self.open(Doc::File {
                repo: repo.clone(),
                path: target,
            });
        } else {
            self.status = format!("{target} does not exist");
        }
    }

    /// Selects a document in the explorer, unfolding its folders.
    pub fn reveal_doc(&mut self, doc: &Doc) {
        match doc {
            Doc::Note(n) => {
                self.expanded.remove(crate::explorer::NOTES_CLOSED);
                self.reveal(n);
            }
            Doc::File { repo, path } => {
                self.expanded.remove(crate::explorer::CODE_CLOSED);
                self.expanded.remove(&format!("closed:repo:{repo}"));
                let parts: Vec<&str> = path.split('/').collect();
                for i in 1..parts.len() {
                    self.expanded
                        .insert(format!("rf:{repo}:{}", parts[..i].join("/")));
                }
            }
            _ => {}
        }
    }

    // ---- documents and panes -------------------------------------------------

    pub fn tab(&self, doc: &Doc) -> Option<&Tab> {
        self.tabs.iter().find(|t| &t.doc == doc)
    }

    pub fn tab_mut(&mut self, doc: &Doc) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| &t.doc == doc)
    }

    pub fn active_doc(&self) -> Option<Doc> {
        self.groups
            .get(self.focus)
            .and_then(|g| g.current().cloned())
    }

    pub fn locate(&self, doc: &Doc) -> Option<(usize, usize)> {
        self.groups
            .iter()
            .enumerate()
            .find_map(|(g, grp)| grp.docs.iter().position(|d| d == doc).map(|i| (g, i)))
    }

    /// Opens in the focused pane; an empty "New tab" there is replaced.
    pub fn open(&mut self, doc: Doc) {
        self.open_with(doc, true);
    }

    /// `load = false` is for a note that was just created: there is nothing to read yet.
    pub fn open_with(&mut self, doc: Doc, load: bool) {
        // Images, PDFs and the like are shown from the file itself, never read as text.
        let load =
            load && !matches!(&doc, Doc::File { path, .. } if crate::media::of(path).is_some());
        if let Some((g, i)) = self.locate(&doc) {
            self.focus = g;
            self.groups[g].active = i;
            return;
        }
        match &doc {
            Doc::Note(_) if !load => {}
            Doc::Note(name) => self.send(
                Request::Load(doc.clone()),
                "note.read",
                json!({"name": name}),
            ),
            Doc::File { .. } if !load => {}
            Doc::File { repo, path } => self.send(
                Request::Load(doc.clone()),
                "file.read",
                json!({"repo": repo, "path": path}),
            ),
            Doc::External(_) | Doc::NewTab(_) | Doc::Graph | Doc::Settings | Doc::Terminal => {}
        }
        if let Doc::External(path) = &doc {
            // Libraries are read here: the backend only reads repositories.
            let text = crate::files::read_external(Path::new(path)).unwrap_or_else(|e| {
                self.status = format!("Error: {e:#}");
                String::new()
            });
            let mut tab = Tab {
                doc: doc.clone(),
                text: text.clone(),
                saved: text,
                loaded: true,
                edited: Instant::now(),
                cursor: None,
                symbols: vec![],
                preview: Rc::default(),
                rendered: None,
                synced: false,
            };
            tab.cursor = Some(0);
            self.tabs.push(tab);
        } else if !doc.is_page() {
            self.tabs.push(Tab {
                doc: doc.clone(),
                text: String::new(),
                saved: String::new(),
                loaded: !load,
                edited: Instant::now(),
                cursor: None,
                symbols: vec![],
                preview: Rc::default(),
                rendered: None,
                synced: !load && matches!(doc, Doc::Note(_)),
            });
            if let Doc::Note(name) = &doc {
                self.reveal(name);
            }
        }
        let focus = self.focus.min(self.groups.len() - 1);
        let group = &mut self.groups[focus];
        match group.docs.get(group.active) {
            Some(Doc::NewTab(_)) => group.docs[group.active] = doc,
            _ => {
                let at = (group.active + 1).min(group.docs.len());
                group.docs.insert(at, doc);
                group.active = at;
            }
        }
    }

    pub fn new_tab(&mut self) {
        self.next_new += 1;
        let focus = self.focus.min(self.groups.len() - 1);
        let group = &mut self.groups[focus];
        let at = (group.active + 1).min(group.docs.len());
        group.docs.insert(at, Doc::NewTab(self.next_new));
        group.active = at;
    }

    /// Expand every folder above a note so it is visible in the explorer.
    pub fn reveal(&mut self, note: &str) {
        let mut path = String::new();
        let parts: Vec<&str> = note.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(part);
            self.expanded.insert(path.clone());
        }
    }

    pub fn save(&mut self, i: usize) {
        let Some(tab) = self.tabs.get(i).filter(|t| t.dirty()) else {
            return;
        };
        // The backend merges with what others wrote to the file since `base`.
        let (doc, text, base) = (tab.doc.clone(), tab.text.clone(), tab.saved.clone());
        let request = Request::Save(doc.clone(), text.clone());
        match doc {
            Doc::Note(name) => self.send(
                request,
                "note.write",
                json!({"name": name, "text": text, "base": base}),
            ),
            Doc::File { repo, path } => self.send(
                request,
                "file.write",
                json!({"repo": repo, "path": path, "text": text, "base": base}),
            ),
            Doc::External(_) | Doc::NewTab(_) | Doc::Graph | Doc::Settings | Doc::Terminal => {}
        }
    }

    pub fn save_all(&mut self) {
        for i in 0..self.tabs.len() {
            self.save(i);
        }
    }

    /// Remove a document from its pane (saving first unless `discard`).
    pub fn close_doc(&mut self, doc: &Doc, discard: bool) {
        if !discard && let Some(i) = self.tabs.iter().position(|t| &t.doc == doc) {
            self.save(i);
        }
        self.tabs.retain(|t| &t.doc != doc);
        for g in &mut self.groups {
            if let Some(i) = g.docs.iter().position(|d| d == doc) {
                g.docs.remove(i);
                if g.active > i || g.active >= g.docs.len() {
                    g.active = g.active.saturating_sub(1);
                }
            }
        }
        self.cleanup_groups();
    }

    pub fn close_in(&mut self, group: usize, index: usize) {
        if let Some(doc) = self
            .groups
            .get(group)
            .and_then(|g| g.docs.get(index))
            .cloned()
        {
            self.close_doc(&doc, false);
        }
    }

    /// Drop empty panes (the last one stays) and keep the focus valid.
    fn cleanup_groups(&mut self) {
        let total = self.groups.len();
        let mut keep: Vec<Group> = Vec::new();
        let mut new_focus = None;
        let mut lost_leader = false;
        for (i, mut g) in std::mem::take(&mut self.groups).into_iter().enumerate() {
            if g.docs.is_empty() && total > 1 {
                lost_leader |= !g.stacked;
                continue;
            }
            // The first pane left in a column becomes its leader.
            if (lost_leader || keep.is_empty()) && g.stacked {
                g.stacked = false;
            }
            lost_leader = false;
            if i == self.focus {
                new_focus = Some(keep.len());
            }
            keep.push(g);
        }
        if keep.is_empty() {
            keep.push(Group::new());
        }
        self.focus = new_focus.unwrap_or(keep.len() - 1).min(keep.len() - 1);
        self.groups = keep;
    }

    /// Move a tab: reorder, into another pane, or into a new pane beside one.
    pub fn move_doc(&mut self, doc: &Doc, target: Target) {
        let Some((from, idx)) = self.locate(doc) else {
            return;
        };
        self.groups[from].docs.remove(idx);
        if self.groups[from].active >= self.groups[from].docs.len() {
            self.groups[from].active = self.groups[from].docs.len().saturating_sub(1);
        }
        match target {
            Target::Tab(g, mut at) => {
                if g == from && idx < at {
                    at -= 1;
                }
                let at = at.min(self.groups[g].docs.len());
                self.groups[g].docs.insert(at, doc.clone());
                self.groups[g].active = at;
            }
            Target::Group(g) => {
                self.groups[g].docs.push(doc.clone());
                self.groups[g].active = self.groups[g].docs.len() - 1;
            }
            Target::Split(g, right) => {
                let weight =
                    self.groups.iter().map(|g| g.weight).sum::<f32>() / self.groups.len() as f32;
                let mode = self.groups[g].mode;
                // A new column goes before or after the whole column of `g`.
                let start = (0..=g)
                    .rev()
                    .find(|i| !self.groups[*i].stacked)
                    .unwrap_or(0);
                let end = (g + 1..self.groups.len())
                    .find(|i| !self.groups[*i].stacked)
                    .unwrap_or(self.groups.len());
                let at = if right { end } else { start };
                self.groups.insert(
                    at,
                    Group {
                        docs: vec![doc.clone()],
                        active: 0,
                        mode,
                        weight,
                        vweight: 1.0,
                        stacked: false,
                    },
                );
            }
            Target::Stack(g, below) => {
                let mode = self.groups[g].mode;
                let weight = self.groups[g].weight;
                if below {
                    self.groups.insert(
                        g + 1,
                        Group {
                            docs: vec![doc.clone()],
                            active: 0,
                            mode,
                            weight,
                            vweight: 1.0,
                            stacked: true,
                        },
                    );
                } else {
                    // The new pane takes the place of `g` (and its column position); `g` moves below it.
                    let stacked = self.groups[g].stacked;
                    self.groups[g].stacked = true;
                    self.groups.insert(
                        g,
                        Group {
                            docs: vec![doc.clone()],
                            active: 0,
                            mode,
                            weight,
                            vweight: 1.0,
                            stacked,
                        },
                    );
                }
            }
        }
        // Remove panes left empty; find the pane that now holds the doc.
        let mut kept: Vec<Group> = Vec::new();
        let mut lost_leader = false;
        for mut g in std::mem::take(&mut self.groups) {
            if g.docs.is_empty() {
                lost_leader |= !g.stacked;
                continue;
            }
            if (lost_leader || kept.is_empty()) && g.stacked {
                g.stacked = false;
            }
            lost_leader = false;
            kept.push(g);
        }
        self.groups = kept;
        if self.groups.is_empty() {
            self.groups.push(Group::new());
        }
        self.focus = self.locate(doc).map_or(0, |(g, _)| g);
    }

    /// Inserts a citation after the cursor's line in the active note.
    pub fn insert_cite(&mut self, cite: &str) {
        let doc = self.active_doc();
        let Some(tab) = doc
            .and_then(|d| self.tab_mut(&d))
            .filter(|t| t.loaded && matches!(t.doc, Doc::Note(_)))
        else {
            self.status = "Open a note first to insert a citation".into();
            return;
        };
        let from = tab
            .cursor
            .and_then(|c| tab.text.char_indices().nth(c).map(|(i, _)| i))
            .unwrap_or(tab.text.len());
        let at = tab.text[from..]
            .find('\n')
            .map_or(tab.text.len(), |n| from + n);
        tab.text.insert_str(at, &format!("\n\n{cite}\n"));
        tab.edited = Instant::now();
    }

    pub fn update_repos(&mut self) {
        self.last_fetch = Some(Instant::now());
        self.send(Request::Action, "repo.update", json!({}));
    }

    // ---- notes and folders ----------------------------------------------------

    /// Obsidian style: creates "Untitled", "Untitled 1", … in `parent` and opens it right away.
    pub fn quick_note(&mut self, parent: &str) {
        let prefix = if parent.is_empty() {
            String::new()
        } else {
            format!("{parent}/")
        };
        let mut name = format!("{prefix}Untitled");
        let mut n = 0;
        while self.notes.contains(&name) {
            n += 1;
            name = format!("{prefix}Untitled {n}");
        }
        self.notes.push(name.clone());
        self.send(
            Request::Action,
            "note.write",
            json!({"name": name, "text": ""}),
        );
        if !parent.is_empty() {
            self.expanded.insert(parent.to_string());
        }
        self.open_with(Doc::Note(name.clone()), false);
        self.reveal(&name);
    }

    /// Opens a wiki link target: a full path, or just a note's name; unknown names create the note.
    pub fn open_link(&mut self, name: &str) {
        let name = name.trim_end_matches(".md");
        let found = self.notes.iter().find(|n| n.as_str() == name).or_else(|| {
            let lower = name.to_lowercase();
            self.notes.iter().find(|n| {
                n.rsplit('/')
                    .next()
                    .is_some_and(|l| l.to_lowercase() == lower)
            })
        });
        if let Some(n) = found.cloned() {
            self.open(Doc::Note(n));
            return;
        }
        self.notes.push(name.to_string());
        self.send(Request::Action, "note.write", json!({"name": name, "text": format!("# {}\n", name.rsplit('/').next().unwrap_or(name))}));
        self.open_with(Doc::Note(name.to_string()), false);
        if let Some(t) = self.tab_mut(&Doc::Note(name.to_string())) {
            t.synced = false;
        }
    }

    pub fn create_folder(&mut self, name: &str) {
        self.send(Request::Action, "folder.create", json!({"name": name}));
        if !self.folders.iter().any(|f| f == name) {
            self.folders.push(name.to_string());
        }
        self.reveal(&format!("{name}/x"));
        self.expanded.insert(name.to_string());
    }

    pub fn rename_node(&mut self, kind: NodeKind, old: &str, new: &str) {
        if old == new || new.is_empty() {
            return;
        }
        self.save_all();
        let remap = |n: &str| -> Option<String> {
            match kind {
                NodeKind::Note => (n == old).then(|| new.to_string()),
                NodeKind::Folder => n
                    .strip_prefix(&format!("{old}/"))
                    .map(|rest| format!("{new}/{rest}")),
            }
        };
        for g in &mut self.groups {
            for d in &mut g.docs {
                if let Doc::Note(n) = d
                    && let Some(m) = remap(n)
                {
                    *n = m;
                }
            }
        }
        for t in &mut self.tabs {
            if let Doc::Note(n) = &mut t.doc
                && let Some(m) = remap(n)
            {
                // A name the user picked stays; only moving to another folder keeps the title link.
                if n.rsplit('/').next() != m.rsplit('/').next() {
                    t.synced = false;
                }
                *n = m;
            }
        }
        let method = if kind == NodeKind::Note {
            "note.rename"
        } else {
            "folder.rename"
        };
        self.send(Request::Action, method, json!({"old": old, "new": new}));
        if kind == NodeKind::Folder && self.expanded.remove(old) {
            self.expanded.insert(new.to_string());
        }
        let vault = self.vault.clone();
        self.config.move_icons(
            &vault,
            if kind == NodeKind::Note { "n:" } else { "d:" },
            old,
            new,
        );
        if kind == NodeKind::Folder {
            self.config.move_icons(&vault, "n:", old, new);
        }
        self.save_config();
        // The folder's own note follows the folder's new name.
        if kind == NodeKind::Folder {
            let (old_leaf, new_leaf) = (
                old.rsplit('/').next().unwrap_or(old),
                new.rsplit('/').next().unwrap_or(new),
            );
            let inner = format!("{old}/{old_leaf}");
            if old_leaf != new_leaf && self.notes.contains(&inner) {
                self.rename_node(
                    NodeKind::Note,
                    &format!("{new}/{old_leaf}"),
                    &format!("{new}/{new_leaf}"),
                );
            }
        }
    }

    pub fn delete_node(&mut self, kind: NodeKind, name: &str) {
        let doomed: Vec<Doc> = self
            .tabs
            .iter()
            .filter(|t| match &t.doc {
                Doc::Note(n) => match kind {
                    NodeKind::Note => n == name,
                    NodeKind::Folder => n.starts_with(&format!("{name}/")),
                },
                _ => false,
            })
            .map(|t| t.doc.clone())
            .collect();
        for d in doomed {
            self.close_doc(&d, true);
        }
        let method = if kind == NodeKind::Note {
            "note.delete"
        } else {
            "folder.delete"
        };
        self.send(Request::Action, method, json!({"name": name}));
    }

    // ---- backend replies ------------------------------------------------------

    fn receive(&mut self) {
        while let Some(reply) = self.backend.try_recv() {
            let id = reply["id"].as_u64().unwrap_or(0);
            let request = self.pending.remove(&id);
            if let Some(error) = reply["error"].as_str() {
                if id == 0 && error == "Backend stopped" {
                    self.backend_down = true;
                    self.pending.clear();
                    self.outputs.retain(|_, o| o.1 != crate::output::RUNNING);
                }
                self.status = format!("Error: {error}");
                if let Some(Request::CiteWrite(plan)) = &request {
                    self.comments_failed(plan);
                }
                if let Some(Request::Load(doc)) = &request {
                    self.close_doc(doc, true);
                }
                if let Some(Request::Database(key)) = &request {
                    // A page that is already shown stays; the status bar names the error.
                    let shown = self.databases.entry(key.clone());
                    shown.and_modify(|d| {
                        if matches!(d, crate::database::Database::Loading) {
                            *d = crate::database::Database::Failed(error.to_string());
                        }
                    });
                }
                if matches!(request, Some(Request::Save(..))) {
                    self.announce_save = false;
                }
                if let Some(Request::Run(key)) = &request {
                    self.outputs.insert(key.clone(), (false, error.to_string()));
                }
                if let (Some(Request::History), Some(Dialog::History { versions, .. })) =
                    (&request, &mut self.dialog)
                {
                    versions.get_or_insert_default();
                }
                continue;
            }
            let result = &reply["result"];
            let list = |k: &str| result[k].as_array().cloned().unwrap_or_default();
            match request {
                Some(Request::Tree) => {
                    self.notes = list("notes")
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect();
                    self.titles = result["titles"]
                        .as_object()
                        .map(|o| {
                            o.iter()
                                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                                .collect()
                        })
                        .unwrap_or_default();
                    self.folders = list("folders")
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect();
                    self.repos = list("repos");
                    self.vault_changes = result["changes"].as_u64().unwrap_or(0);
                }
                Some(Request::Load(doc)) => {
                    if result["binary"].as_bool() == Some(true) {
                        self.binary_files.insert(doc.key());
                        if result["database"] == true {
                            self.databases
                                .insert(doc.key(), crate::database::Database::Loading);
                            self.load_database(&doc, None, 0);
                        }
                    }
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc == doc && !t.dirty()) {
                        tab.text = string(result, "text");
                        tab.saved = tab.text.clone();
                        tab.symbols = list("symbols");
                        tab.loaded = true;
                        tab.synced = match &doc {
                            Doc::Note(n) => {
                                let leaf = n.rsplit('/').next().unwrap_or(n);
                                let folder_note = n
                                    .rsplit_once('/')
                                    .is_some_and(|(p, _)| p.rsplit('/').next() == Some(leaf));
                                !folder_note
                                    && (tab.text.trim().is_empty()
                                        || crate::explorer::title_slug(&tab.text).as_deref()
                                            == Some(leaf))
                            }
                            _ => false,
                        };
                    }
                }
                Some(Request::CitePlan) => self.comments_planned(result),
                Some(Request::CiteWrite(plan)) => self.comments_written(&plan),
                Some(Request::Save(doc, text)) => {
                    self.comments_later();
                    self.blame_asked.remove(&doc.key());
                    let conflict = result["conflict"].as_str().map(String::from);
                    if let (Some(theirs), Doc::File { path, .. }) = (&conflict, &doc) {
                        // Nothing was written. Saving again starts from their version and replaces it.
                        self.announce_save = false;
                        self.status = format!(
                            "Error: {path} was changed on disk in the same lines. Save again to replace that version"
                        );
                        if let Some(tab) = self.tab_mut(&doc) {
                            tab.saved = theirs.clone();
                        }
                        continue;
                    }
                    if let Some(tab) = self.tab_mut(&doc) {
                        tab.saved = text;
                    }
                    if let Some(merged) = result["text"].as_str() {
                        // Typed on meanwhile: the next save merges again.
                        self.adopt(&doc, merged);
                    }
                    if let Some(other) = conflict {
                        self.status = format!(
                            "This note was changed elsewhere in the same lines. That version is in “{other}”"
                        );
                    }
                    self.lsp_saved(&doc);
                    if self.announce_save && !self.waiting(|r| matches!(r, Request::Save(..))) {
                        self.announce_save = false;
                        self.status = "Saved".into();
                    }
                    self.refresh_tree();
                }
                Some(Request::Render(text)) => {
                    let name = string(result, "note");
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.doc.is_markdown() && t.doc.render_name() == name)
                    {
                        tab.preview = Rc::new(list("segments"));
                        tab.rendered = Some(text);
                    }
                }
                Some(Request::Symbols(repo, path)) => {
                    self.symbols.insert((repo, path), list("symbols"));
                }
                Some(
                    r @ (Request::Graph(_) | Request::CommitFiles(_) | Request::CommitDiff(..)),
                ) => self.graph_reply(&r, result),
                Some(r @ (Request::GitStatus(_) | Request::GitDiff(_) | Request::GitDone)) => {
                    self.git_reply(&r, result)
                }
                Some(Request::Search(q)) => self.spot_reply(&q, result),
                Some(Request::FileOp(moved)) => {
                    self.comments_later();
                    match moved {
                        Some((a, b)) if a == b => self.open(b),
                        Some((a, b)) => self.file_moved(&a, &b),
                        None => {}
                    }
                    self.refresh_tree();
                }
                Some(r @ (Request::FileDiff | Request::FileHistory | Request::FileCommit(_))) => {
                    self.file_reply(&r, result)
                }
                Some(Request::RemoteUrl) => self.copy(string(result, "url"), "Remote URL copied"),
                Some(Request::RepoStatus(repo)) => {
                    let files = result["files"].as_array().cloned().unwrap_or_default();
                    let map = files
                        .iter()
                        .filter_map(|f| {
                            let path = f["path"].as_str()?.to_string();
                            let code = if f["untracked"].as_bool() == Some(true) {
                                "U"
                            } else {
                                f["unstaged"]
                                    .as_str()
                                    .filter(|s| !s.is_empty())
                                    .or_else(|| f["staged"].as_str())
                                    .unwrap_or("M")
                            };
                            Some((path, code.chars().next().unwrap_or('M')))
                        })
                        .collect();
                    self.repo_status.insert(repo.clone(), map);
                    if let Some(b) = result["branch"].as_str() {
                        self.repo_branch.insert(repo, b.to_string());
                    }
                }
                Some(Request::Blame(key)) => {
                    self.blame.insert(key, std::sync::Arc::new(list("lines")));
                }
                Some(Request::Plugin) => {
                    self.status = result["message"]
                        .as_str()
                        .unwrap_or("Plugin installed")
                        .to_string();
                    self.restart_backend();
                }
                Some(Request::Reviewed(doc)) => {
                    if let Some(tab) = self.tab_mut(&doc) {
                        tab.rendered = None;
                    }
                }
                Some(Request::Database(key)) => {
                    let page = crate::database::Page::parse(result);
                    self.databases
                        .insert(key, crate::database::Database::Ready(page));
                }
                Some(Request::History) => {
                    if let Some(Dialog::History { cite, versions, .. }) = &mut self.dialog
                        && result["cite"].as_str() == Some(cite)
                    {
                        *versions = Some(list("versions"));
                    }
                }
                Some(Request::Run(_)) => {
                    let ok = result["ok"].as_bool().unwrap_or(false);
                    self.outputs
                        .insert(string(result, "key"), (ok, string(result, "text")));
                }
                Some(Request::Action) | None => {
                    self.comments_later();
                    if let Some(m) = result["message"].as_str().filter(|m| !m.is_empty()) {
                        self.status = m.into();
                    } else if result["root"].is_string() {
                        self.status = format!("Opened {}", string(result, "root"));
                    }
                    self.symbols.clear();
                    self.refresh_tree();
                    self.reload_tabs();
                }
            }
        }
    }

    /// After Git actions: reload unchanged tabs, otherwise the old text would overwrite the new one.
    pub fn reload_tabs(&mut self) {
        let stale: Vec<Doc> = self
            .tabs
            .iter()
            .filter(|t| t.loaded && !t.dirty())
            .filter(|t| {
                !matches!(&t.doc, Doc::File { path, .. } if crate::media::of(path).is_some())
                    && !self.binary_files.contains(&t.doc.key())
            })
            .map(|t| t.doc.clone())
            .collect();
        for doc in stale {
            let request = Request::Load(doc.clone());
            match &doc {
                Doc::Note(name) => self.send(request, "note.read", json!({"name": name})),
                Doc::File { repo, path } => {
                    self.send(request, "file.read", json!({"repo": repo, "path": path}))
                }
                Doc::External(_) | Doc::NewTab(_) | Doc::Graph | Doc::Settings | Doc::Terminal => {}
            }
        }
    }

    /// Shows what another program wrote to an open document, unless it has unsaved changes.
    fn adopt(&mut self, doc: &Doc, text: &str) {
        let Some(old) = self
            .tab(doc)
            .filter(|t| t.loaded && !t.dirty() && t.text != text)
            .map(|t| t.text.clone())
        else {
            return;
        };
        self.edit_doc(doc, &crate::citecomments::line_edits(&old, text));
        if let Some(tab) = self.tab_mut(doc) {
            tab.text = text.to_string();
            tab.saved = text.to_string();
            // Whoever wrote the note expects it to keep its name.
            tab.synced = false;
        }
        self.blame_asked.remove(&doc.key());
        self.lsp_saved(doc);
        if let Doc::File { repo, path } = doc {
            self.symbols.remove(&(repo.clone(), path.clone()));
            self.send(
                Request::Load(doc.clone()),
                "file.read",
                json!({"repo": repo, "path": path}),
            );
        }
    }

    /// Agents, editors and Git change files too: open documents follow the disk.
    // Cited in [[Development/Concurrent writing]]
    fn watch_disk(&mut self) {
        if self.disk_checked.elapsed() < Duration::from_secs(1)
            || self.waiting(|r| {
                matches!(
                    r,
                    Request::Load(_)
                        | Request::Save(..)
                        | Request::Action
                        | Request::FileOp(_)
                        | Request::CiteWrite(_)
                )
            })
        {
            return;
        }
        self.disk_checked = Instant::now();
        let open: Vec<Doc> = self
            .tabs
            .iter()
            .filter(|t| t.loaded && !t.dirty() && matches!(t.doc, Doc::Note(_) | Doc::File { .. }))
            .map(|t| t.doc.clone())
            .collect();
        for doc in open {
            if self.binary_files.contains(&doc.key())
                || matches!(&doc, Doc::File { path, .. } if crate::media::of(path).is_some())
            {
                continue;
            }
            let Some(path) = self.doc_path(&doc) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let Ok(changed) = meta.modified() else {
                continue;
            };
            if meta.len() > 4_000_000
                || self.disk.insert(doc.key(), (changed, meta.len())) == Some((changed, meta.len()))
            {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                self.adopt(&doc, &text);
            }
        }
    }

    fn tick(&mut self) {
        self.watch_disk();
        // Notes save themselves, source files only on request.
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            let saving = self.waiting(|r| matches!(r, Request::Save(d, _) if *d == t.doc));
            if matches!(t.doc, Doc::Note(_))
                && t.dirty()
                && t.edited.elapsed() > AUTOSAVE
                && !saving
            {
                self.save(i);
            }
        }
        // A note's file name follows its first line while it was derived from it.
        let renames: Vec<(String, String)> = self
            .tabs
            .iter()
            .filter(|t| t.synced && t.loaded && !t.dirty() && t.edited.elapsed() > TITLE_DELAY)
            .filter_map(|t| {
                let Doc::Note(name) = &t.doc else { return None };
                let want = crate::explorer::title_slug(&t.saved)?;
                let (parent, leaf) = name
                    .rsplit_once('/')
                    .map_or(("", name.as_str()), |(p, l)| (p, l));
                let new = if parent.is_empty() {
                    want.clone()
                } else {
                    format!("{parent}/{want}")
                };
                let taken = self
                    .notes
                    .iter()
                    .any(|n| n.to_lowercase() == new.to_lowercase());
                (want != leaf && !taken && self.renaming.is_none()).then(|| (name.clone(), new))
            })
            .collect();
        for (old, new) in renames {
            self.rename_node(NodeKind::Note, &old, &new);
            if let Some(t) = self.tab_mut(&Doc::Note(new)) {
                t.synced = true;
            }
        }
        let live = self.last_live.elapsed() > LIVE;
        // Panes that show a rendered preview keep it current.
        let wanted: Vec<Doc> = self
            .groups
            .iter()
            .filter(|g| matches!(g.mode, Mode::Split | Mode::Read | Mode::Live))
            .filter_map(|g| g.current().cloned())
            .collect();
        let busy = self.waiting(|r| matches!(r, Request::Render(_)));
        if !busy {
            for doc in wanted {
                if let Some(Tab {
                    text,
                    loaded: true,
                    rendered,
                    ..
                }) = self.tab(&doc).filter(|t| t.doc.is_markdown())
                    && (live || rendered.as_ref() != Some(text))
                {
                    let text = text.clone();
                    // Only notes keep track of which cited code was reviewed.
                    self.send(Request::Render(text.clone()), "render", json!({"note": doc.render_name(), "text": text, "track": matches!(doc, Doc::Note(_))}));
                    break;
                }
            }
        }
        if live {
            self.last_live = Instant::now();
            self.refresh_tree();
        }
        if self.auto_update
            && !self.repos.is_empty()
            && self.last_fetch.is_none_or(|t| t.elapsed() > FETCH)
        {
            self.update_repos();
        }
    }
}

impl eframe::App for Gui {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        // The Glass theme needs a see-through window; every other theme paints a solid backdrop.
        if crate::theme::c::alpha() < 1.0 {
            [0.0; 4]
        } else {
            crate::theme::c::get().surface.to_normalized_gamma_f32()
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.step();
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_all();
    }
}

impl Gui {
    /// Everything that happens between two frames besides drawing.
    pub fn step(&mut self) {
        self.picked();
        if let Some(doc) = self.pending_render.clone()
            && self
                .tab(&doc)
                .is_some_and(|t| t.loaded && t.rendered.is_some())
        {
            self.pending_render = None;
            self.render_page(&doc);
        }
        while let Ok(m) = self.render_rx.try_recv() {
            self.status = m;
        }
        // Players end with their tab.
        if !self.media.players.is_empty() {
            let open: Vec<PathBuf> = self
                .groups
                .iter()
                .flat_map(|g| &g.docs)
                .filter_map(|d| self.doc_path(d))
                .collect();
            self.media.players.retain(|f, _| open.contains(f));
            self.media
                .players
                .values_mut()
                .for_each(crate::player::Player::tick);
        }
        self.receive();
        if self.screen == Screen::Main {
            self.tick();
            self.comments_tick();
            self.lsp_tick();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gui() -> Gui {
        let dead = Err(anyhow::anyhow!("no backend in tests"));
        Gui::build(
            &egui::Context::default(),
            Some("/tmp/probook-test".into()),
            "Start",
            dead,
        )
    }

    fn note(n: &str) -> Doc {
        Doc::Note(n.into())
    }

    #[test]
    fn tabs_split_move_and_close() {
        let mut g = gui();
        g.open(note("a"));
        g.open(note("b"));
        g.open(note("c"));
        assert_eq!(g.groups.len(), 1);
        // Drag "b" to the right edge: a second pane appears.
        g.move_doc(&note("b"), Target::Split(0, true));
        assert_eq!(g.groups.len(), 2);
        assert_eq!(g.groups[1].docs, vec![note("b")]);
        assert_eq!(g.focus, 1);
        // Reorder inside pane 0: move "c" before the first tab.
        g.move_doc(&note("c"), Target::Tab(0, 0));
        assert_eq!(g.groups[0].docs.first(), Some(&note("c")));
        // Move "b" into pane 0: pane 1 disappears.
        g.move_doc(&note("b"), Target::Group(0));
        assert_eq!(g.groups.len(), 1);
        assert_eq!(g.groups[0].docs.len(), 4);
        // Opening an open note focuses it instead of duplicating.
        g.open(note("a"));
        assert_eq!(g.tabs.iter().filter(|t| t.doc == note("a")).count(), 1);
        // A new tab is replaced by the next opened note.
        g.new_tab();
        let n = g.groups[0].docs.len();
        g.open(note("z"));
        assert_eq!(g.groups[0].docs.len(), n);
        assert!(g.locate(&Doc::NewTab(1)).is_none());
        // Closing the last tab of a pane removes the pane.
        g.move_doc(&note("z"), Target::Split(0, false));
        assert_eq!(g.groups.len(), 2);
        g.close_doc(&note("z"), true);
        assert_eq!(g.groups.len(), 1);
    }

    #[test]
    fn panes_can_be_stacked() {
        let mut g = gui();
        g.close_doc(&note("Start"), true);
        g.open(note("a"));
        g.open(note("b"));
        g.open(note("c"));
        g.move_doc(&note("b"), Target::Stack(0, true));
        assert_eq!(g.groups.len(), 2);
        assert!(g.groups[1].stacked && !g.groups[0].stacked);
        // A split to the right goes after the whole column, not between the stacked panes.
        g.move_doc(&note("c"), Target::Split(0, true));
        assert_eq!(g.groups.len(), 3);
        assert!(!g.groups[2].stacked && g.groups[2].docs == vec![note("c")]);
        // Removing the column leader promotes the pane below it.
        g.close_doc(&note("a"), true);
        assert_eq!(g.groups.len(), 2);
        assert!(!g.groups[0].stacked);
        assert_eq!(g.groups[0].docs, vec![note("b")]);
        // Above puts the new pane on top and pushes the old one down.
        g.move_doc(&note("c"), Target::Stack(0, false));
        assert_eq!(g.groups.len(), 2);
        assert_eq!(g.groups[0].docs, vec![note("c")]);
        assert!(!g.groups[0].stacked && g.groups[1].stacked);
    }

    #[test]
    fn rename_updates_open_tabs() {
        let mut g = gui();
        g.open(note("dir/x"));
        g.rename_node(NodeKind::Folder, "dir", "other");
        assert!(g.locate(&note("other/x")).is_some());
        g.rename_node(NodeKind::Note, "other/x", "y");
        assert!(g.locate(&note("y")).is_some());
        g.delete_node(NodeKind::Note, "y");
        assert!(g.locate(&note("y")).is_none());
    }
}
