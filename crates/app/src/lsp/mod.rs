//! Language servers for the code editor: starting them, keeping documents in sync, asking questions
//! and applying their answers. Drawing lives in `ui.rs`, the command list in `commands.rs`.
pub mod commands;
mod complete;
mod edit;
mod rpc;
pub mod servers;
pub mod text;
mod ui;

use crate::app::{Doc, Gui};
use eframe::egui;
use rpc::{Conn, Incoming};
use serde_json::{Value, json};
use servers::Server;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

pub use complete::Completion;
pub use edit::Plan;
pub use ui::{EditorOut, Geom, menu, paint};

const SYNC_PAUSE: Duration = Duration::from_millis(200);
const WATCH: Duration = Duration::from_secs(3);
const MAX_RESULTS: usize = 2000;
/// Larger files are shown without language support.
const MAX_TEXT: usize = 4_000_000;

/// Two chars (start, end) or a line and its column.
pub type Span = (usize, usize);

/// Server id and project folder.
pub type Key = (&'static str, PathBuf);

struct OpenDoc {
    version: i64,
    text: String,
}

pub struct Client {
    pub server: &'static Server,
    pub root: PathBuf,
    conn: Conn,
    caps: Value,
    ready: bool,
    next: u64,
    pending: HashMap<u64, Ask>,
    open: HashMap<String, OpenDoc>,
    progress: HashMap<String, String>,
    settings: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub path: PathBuf,
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub preview: String,
    /// Path as shown in lists.
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
    References,
}

impl What {
    fn method(self) -> &'static str {
        match self {
            What::Definition => "definition",
            What::Declaration => "declaration",
            What::TypeDefinition => "typeDefinition",
            What::Implementation => "implementation",
            What::References => "references",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            What::Definition => "definition",
            What::Declaration => "declaration",
            What::TypeDefinition => "type definition",
            What::Implementation => "implementation",
            What::References => "reference",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Show {
    /// Jump to a single result, otherwise let the user pick.
    Go,
    Peek,
    Panel,
}

/// What an answer is for.
enum Ask {
    Init,
    Locations {
        doc: Doc,
        idx: usize,
        what: What,
        show: Show,
        name: String,
    },
    Hover {
        doc: Doc,
        idx: usize,
    },
    Completion {
        doc: Doc,
        idx: usize,
    },
    Resolve {
        doc: Doc,
        item: usize,
        serial: u64,
    },
    ResolveInsert {
        doc: Doc,
        text: String,
    },
    Signature {
        doc: Doc,
    },
    PrepareRename {
        doc: Doc,
        idx: usize,
        again: bool,
    },
    Rename {
        name: String,
    },
    Format {
        doc: Doc,
        text: String,
    },
    Actions {
        key: Key,
    },
    ResolveAction {
        key: Key,
    },
    Outline {
        doc: Doc,
    },
    Symbols {
        query: String,
    },
    Prepare {
        calls: bool,
        key: Key,
    },
    Children {
        trail: Vec<usize>,
        serial: u64,
    },
    Highlights {
        doc: Doc,
        idx: usize,
        change_all: bool,
    },
    WillRename {
        from: Doc,
        to: Doc,
    },
    Ignored,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub start: (usize, usize),
    pub end: (usize, usize),
    /// 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
    pub message: String,
    pub source: String,
    pub raw: Value,
}

pub struct Hover {
    pub doc: Doc,
    pub idx: usize,
    pub text: String,
    /// Opened with the keyboard: the pointer may be anywhere.
    pub pinned: bool,
}

pub struct Signature {
    pub doc: Doc,
    pub label: String,
    /// Active parameter as a char range of the label.
    pub active: Option<(usize, usize)>,
    pub docs: String,
    pub count: usize,
    pub line: usize,
}

pub struct Rename {
    pub doc: Doc,
    pub start: usize,
    pub name: String,
    pub old: String,
    pub focus: bool,
    /// Only these places in this file ("change all occurrences") instead of asking the server.
    pub places: Option<Vec<(usize, usize)>>,
}

pub struct Peek {
    pub doc: Doc,
    pub line: usize,
    pub title: String,
    pub locations: Vec<Location>,
    pub selected: usize,
    pub texts: HashMap<PathBuf, Arc<String>>,
}

#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub detail: String,
    pub location: Location,
    raw: Value,
    pub children: Option<Vec<Node>>,
    pub open: bool,
}

pub enum Panel {
    Problems,
    References {
        title: String,
        locations: Vec<Location>,
    },
    /// Call hierarchy (`calls`) or type hierarchy; `up` = callers / supertypes.
    Hierarchy {
        calls: bool,
        up: bool,
        key: Key,
        root: Vec<Node>,
        serial: u64,
    },
    Log(&'static str),
}

pub struct Entry {
    pub label: String,
    pub detail: String,
    pub icon: char,
    pub run: Run,
}

#[derive(Clone)]
pub enum Run {
    Go(Location),
    Command(commands::Cmd),
    Action(Key, Value),
}

pub struct Picker {
    pub title: &'static str,
    pub query: String,
    pub selected: usize,
    pub entries: Vec<Entry>,
    /// Ask the servers again when the query changes (workspace symbols).
    pub live: bool,
    pub asked: String,
    pub waiting: bool,
}

type Snapshot = HashMap<PathBuf, SystemTime>;

enum Done {
    Installed(&'static str, Result<(), String>),
    Snapshot(String, Snapshot),
}

pub struct State {
    pub clients: HashMap<Key, Client>,
    pub installing: HashSet<&'static str>,
    pub errors: HashMap<&'static str, String>,
    pub logs: HashMap<&'static str, String>,
    pub dismissed: HashSet<String>,
    pub diags: HashMap<PathBuf, HashMap<&'static str, Arc<Vec<Diag>>>>,
    pub geom: HashMap<String, Geom>,
    pub hover: Option<Hover>,
    hover_at: Option<(Doc, usize, Instant)>,
    hover_sent: bool,
    /// The standard servers were looked for.
    preinstalled: bool,
    /// Editor that had the keyboard in the last frame.
    focused: Option<Doc>,
    pub completion: Option<Completion>,
    pub signature: Option<Signature>,
    pub highlights: Option<(Doc, String, Vec<Span>)>,
    caret: Option<(Doc, usize, Instant)>,
    pub rename: Option<Rename>,
    pub peek: Option<Peek>,
    pub panel: Option<Panel>,
    pub picker: Option<Picker>,
    pub plan: Option<Plan>,
    pub undo: Vec<(Doc, String, String)>,
    /// Place to show as soon as the document is loaded: start and end (line, column).
    pub jump: Option<(Doc, Span, Span)>,
    pub back: Vec<(Doc, usize)>,
    pub forward: Vec<(Doc, usize)>,
    /// Which servers led to a file outside the repositories (they also answer questions about it).
    owners: HashMap<String, Vec<Key>>,
    snapshots: HashMap<String, Snapshot>,
    watched: Instant,
    watching: usize,
    serial: u64,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State {
            clients: HashMap::new(),
            installing: HashSet::new(),
            errors: HashMap::new(),
            logs: HashMap::new(),
            dismissed: HashSet::new(),
            diags: HashMap::new(),
            geom: HashMap::new(),
            hover: None,
            hover_at: None,
            hover_sent: false,
            preinstalled: false,
            focused: None,
            completion: None,
            signature: None,
            highlights: None,
            caret: None,
            rename: None,
            peek: None,
            panel: None,
            picker: None,
            plan: None,
            undo: vec![],
            jump: None,
            back: vec![],
            forward: vec![],
            owners: HashMap::new(),
            snapshots: HashMap::new(),
            watched: Instant::now(),
            watching: 0,
            serial: 0,
            tx,
            rx,
        }
    }
}

/// `definition` → `definitionProvider`; true if the server offers it.
fn offers(caps: &Value, feature: &str) -> bool {
    match &caps[format!("{feature}Provider")] {
        Value::Null => false,
        Value::Bool(b) => *b,
        _ => true,
    }
}

fn client_capabilities() -> Value {
    let link = json!({"linkSupport": true});
    json!({
        "general": {"positionEncodings": ["utf-16"]},
        "window": {"workDoneProgress": true, "showMessage": {}},
        "workspace": {
            "applyEdit": true, "configuration": true, "workspaceFolders": true,
            "workspaceEdit": {"documentChanges": true, "failureHandling": "abort"},
            "didChangeConfiguration": {}, "didChangeWatchedFiles": {"dynamicRegistration": true},
            "symbol": {}, "executeCommand": {}, "fileOperations": {"willRename": true, "didRename": true},
        },
        "textDocument": {
            "synchronization": {"didSave": true},
            "publishDiagnostics": {"relatedInformation": true, "versionSupport": true},
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "definition": link, "declaration": link, "typeDefinition": link, "implementation": link, "references": {},
            "documentHighlight": {}, "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true, "documentationFormat": ["markdown", "plaintext"], "insertReplaceSupport": true,
                    "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]},
                },
            },
            "signatureHelp": {"signatureInformation": {"documentationFormat": ["markdown", "plaintext"], "parameterInformation": {"labelOffsetSupport": true}, "activeParameterSupport": true}},
            "rename": {"prepareSupport": true},
            "formatting": {}, "rangeFormatting": {},
            "codeAction": {
                "codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["", "quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"]}},
                "dataSupport": true, "resolveSupport": {"properties": ["edit", "command"]}, "disabledSupport": true, "isPreferredSupport": true,
            },
            "callHierarchy": {}, "typeHierarchy": {},
        },
    })
}

impl Client {
    fn start(ctx: &egui::Context, server: &'static Server, root: &Path) -> Result<Client, String> {
        let program = servers::find(server).ok_or("not installed")?;
        let (program, mut args) = servers::command(program);
        args.extend(server.args.iter().map(|a| a.to_string()));
        if server.id == "jdtls" {
            // Eclipse keeps an index per project; it must not end up inside the repository.
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            root.hash(&mut h);
            args.extend([
                "-data".into(),
                servers::folder(server)
                    .join(format!("data-{:016x}", h.finish()))
                    .to_string_lossy()
                    .into_owned(),
            ]);
        }
        let conn = Conn::spawn(ctx, &program, &args, root).map_err(|e| e.to_string())?;
        let mut c = Client {
            server,
            root: root.to_path_buf(),
            conn,
            caps: Value::Null,
            ready: false,
            next: 0,
            pending: HashMap::new(),
            open: HashMap::new(),
            progress: HashMap::new(),
            settings: servers::settings(server, root),
        };
        let uri = text::uri(root);
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        c.request(
            "initialize",
            json!({
                "processId": std::process::id(), "clientInfo": {"name": "ProBook"}, "rootUri": uri, "rootPath": root.to_string_lossy(),
                "workspaceFolders": [{"uri": uri, "name": name}], "capabilities": client_capabilities(),
                "initializationOptions": servers::init_options(server),
            }),
            Ask::Init,
        );
        Ok(c)
    }

    fn request(&mut self, method: &str, params: Value, ask: Ask) {
        self.next += 1;
        self.pending.insert(self.next, ask);
        self.conn
            .send(json!({"id": self.next, "method": method, "params": params}));
    }

    fn notify(&self, method: &str, params: Value) {
        self.conn.send(json!({"method": method, "params": params}));
    }

    /// What the server is busy with, if it says so.
    pub fn busy(&self) -> Option<&str> {
        if !self.ready {
            Some("Starting")
        } else {
            self.progress.values().next().map(String::as_str)
        }
    }

    /// Current text of a document reaches the server before anything is asked about it.
    fn sync(&mut self, uri: &str, language: &str, current: &str) {
        if !self.ready {
            return;
        }
        match self.open.get_mut(uri) {
            Some(d) if d.text == current => {}
            Some(d) => {
                d.version += 1;
                d.text = current.to_string();
                let v = d.version;
                self.notify("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": v}, "contentChanges": [{"text": current}]}));
            }
            None => {
                self.open.insert(
                    uri.to_string(),
                    OpenDoc {
                        version: 1,
                        text: current.to_string(),
                    },
                );
                self.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": language, "version": 1, "text": current}}));
            }
        }
    }

    pub fn log(&self) -> String {
        self.conn
            .log
            .lock()
            .map(|l| l.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    fn commands(&self) -> Vec<&str> {
        self.caps["executeCommandProvider"]["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }
}

/// Text of hover contents and documentation, whatever shape the server uses.
fn markup(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(markup)
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(o) => {
            let value = v["value"].as_str().unwrap_or_default();
            match o.get("language").and_then(Value::as_str) {
                Some(lang) => format!("```{lang}\n{value}\n```"),
                None => value.to_string(),
            }
        }
        _ => String::new(),
    }
}

fn location(v: &Value) -> Option<Location> {
    let (uri, range) = if v["targetUri"].is_string() {
        (&v["targetUri"], &v["targetSelectionRange"])
    } else {
        (&v["uri"], &v["range"])
    };
    Some(Location {
        path: text::path(uri.as_str()?)?,
        start: text::point(&range["start"]),
        end: text::point(&range["end"]),
        preview: String::new(),
        label: String::new(),
    })
}

fn locations(v: &Value) -> Vec<Location> {
    let mut out: Vec<Location> = match v {
        Value::Array(a) => a.iter().filter_map(location).take(MAX_RESULTS).collect(),
        Value::Object(_) => location(v).into_iter().collect(),
        _ => vec![],
    };
    out.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
    out.dedup();
    out
}

fn node(item: &Value) -> Option<Node> {
    Some(Node {
        name: item["name"].as_str()?.to_string(),
        detail: item["detail"].as_str().unwrap_or_default().to_string(),
        location: Location {
            path: text::path(item["uri"].as_str()?)?,
            start: text::point(&item["selectionRange"]["start"]),
            end: text::point(&item["selectionRange"]["end"]),
            preview: String::new(),
            label: String::new(),
        },
        raw: item.clone(),
        children: None,
        open: false,
    })
}

fn node_at<'a>(nodes: &'a mut [Node], trail: &[usize]) -> Option<&'a mut Node> {
    let (first, rest) = trail.split_first()?;
    let n = nodes.get_mut(*first)?;
    if rest.is_empty() {
        Some(n)
    } else {
        node_at(n.children.as_mut()?, rest)
    }
}

impl Gui {
    // ---- which servers ---------------------------------------------------------

    /// Repository, its folder and the file of a document that can have language support.
    fn code_file(&self, doc: &Doc) -> Option<(String, PathBuf, PathBuf)> {
        let Doc::File { repo, path } = doc else {
            return None;
        };
        let root = self.repo_root(repo)?;
        let file = root.join(path);
        Some((repo.clone(), root, file))
    }

    pub fn repo_root(&self, repo: &str) -> Option<PathBuf> {
        let probe = self.doc_path(&Doc::File {
            repo: repo.into(),
            path: "x".into(),
        })?;
        probe.parent()?.canonicalize().ok()
    }

    pub fn trusted_repo(&self, repo: &str) -> bool {
        self.repo_root(repo)
            .is_some_and(|r| self.config.trusted.contains(&*r.to_string_lossy()))
    }

    fn keys(&self, doc: &Doc) -> Vec<(Key, &'static str)> {
        if let Doc::External(path) = doc {
            let langs = servers::for_file(path);
            let lang = |id: &str| langs.iter().find(|(s, _)| s.id == id).map(|(_, l)| *l);
            return self
                .lsp
                .owners
                .get(path)
                .into_iter()
                .flatten()
                .filter_map(|k| Some((k.clone(), lang(k.0)?)))
                .collect();
        }
        let Some((_, root, file)) = self.code_file(doc) else {
            return vec![];
        };
        servers::for_file(&file.to_string_lossy())
            .into_iter()
            .map(|(s, lang)| ((s.id, servers::root(s, &root, &file)), lang))
            .collect()
    }

    /// Clients of a document that are up, main server first.
    pub fn doc_clients(&self, doc: &Doc) -> Vec<&Client> {
        self.keys(doc)
            .iter()
            .filter_map(|(k, _)| self.lsp.clients.get(k))
            .collect()
    }

    pub fn can(&self, doc: &Doc, feature: &str) -> bool {
        self.doc_clients(doc)
            .iter()
            .any(|c| c.ready && offers(&c.caps, feature))
    }

    fn client_for(&self, doc: &Doc, feature: &str) -> Option<Key> {
        self.keys(doc).into_iter().map(|(k, _)| k).find(|k| {
            self.lsp
                .clients
                .get(k)
                .is_some_and(|c| c.ready && offers(&c.caps, feature))
        })
    }

    /// Lets language servers run on a repository. They read it and may run its build scripts.
    pub fn trust_repo(&mut self, repo: &str) {
        if let Some(r) = self.repo_root(repo) {
            self.config.trusted.insert(r.to_string_lossy().into_owned());
            self.save_config();
        }
    }

    pub fn install_server(&mut self, server: &'static Server) {
        if !self.lsp.installing.insert(server.id) {
            return;
        }
        self.lsp.errors.remove(server.id);
        let (tx, ctx) = (self.lsp.tx.clone(), self.context().clone());
        std::thread::spawn(move || {
            let _ = tx.send(Done::Installed(server.id, servers::install(server)));
            ctx.request_repaint();
        });
    }

    pub fn stop_servers(&mut self) {
        self.lsp.clients.clear();
        self.lsp.diags.clear();
        self.lsp.errors.clear();
    }

    // ---- every frame -----------------------------------------------------------

    /// Fetches the standard servers once per start if they are missing. They still only run in trusted repositories.
    fn preinstall(&mut self) {
        if std::mem::replace(&mut self.lsp.preinstalled, true) {
            return;
        }
        for s in servers::PREINSTALLED
            .iter()
            .filter_map(|id| servers::by_id(id))
        {
            if servers::find(s).is_none() && servers::missing_tool(s).is_none() {
                self.install_server(s);
            }
        }
    }

    pub fn lsp_tick(&mut self) {
        self.preinstall();
        self.lsp_done();
        self.lsp_start();
        self.lsp_receive();
        self.lsp_sync(false);
        self.lsp_watch();
    }

    fn lsp_done(&mut self) {
        while let Ok(done) = self.lsp.rx.try_recv() {
            match done {
                Done::Installed(id, result) => {
                    self.lsp.installing.remove(id);
                    match result {
                        Ok(()) => {
                            self.status =
                                format!("{} installed", servers::by_id(id).map_or(id, |s| s.name))
                        }
                        Err(e) => {
                            self.lsp.errors.insert(id, e);
                        }
                    }
                }
                Done::Snapshot(repo, now) => {
                    self.lsp.watching = self.lsp.watching.saturating_sub(1);
                    if let Some(old) = self.lsp.snapshots.insert(repo, now.clone()) {
                        let mut changes: Vec<(PathBuf, u8)> = now
                            .iter()
                            .filter_map(|(p, t)| match old.get(p) {
                                None => Some((p.clone(), 1)),
                                Some(o) if o != t => Some((p.clone(), 2)),
                                _ => None,
                            })
                            .collect();
                        changes.extend(
                            old.keys()
                                .filter(|p| !now.contains_key(*p))
                                .map(|p| (p.clone(), 3)),
                        );
                        self.files_changed(&changes);
                    }
                }
            }
        }
    }

    /// Tells servers about files that changed on disk: 1 created, 2 changed, 3 deleted.
    fn files_changed(&mut self, changes: &[(PathBuf, u8)]) {
        for c in self.lsp.clients.values().filter(|c| c.ready) {
            let list: Vec<Value> = changes
                .iter()
                .filter(|(p, _)| p.starts_with(&c.root))
                .map(|(p, t)| json!({"uri": text::uri(p), "type": t}))
                .collect();
            if !list.is_empty() {
                c.notify("workspace/didChangeWatchedFiles", json!({"changes": list}));
            }
        }
        for (p, _) in changes.iter().filter(|(_, t)| *t == 3) {
            self.lsp.diags.remove(p);
        }
    }

    /// Compares modification times of the repository files on a thread.
    fn lsp_watch(&mut self) {
        if self.lsp.clients.is_empty()
            || self.lsp.watching > 0
            || self.lsp.watched.elapsed() < WATCH
        {
            return;
        }
        self.lsp.watched = Instant::now();
        let used: Vec<(String, PathBuf, Vec<String>)> = self
            .repos
            .iter()
            .filter_map(|r| {
                let name = r["name"].as_str()?.to_string();
                let root = self.repo_root(&name)?;
                self.lsp
                    .clients
                    .keys()
                    .any(|(_, p)| p.starts_with(&root))
                    .then(|| {
                        (
                            name,
                            root,
                            r["files"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|f| f.as_str().map(String::from))
                                .collect(),
                        )
                    })
            })
            .collect();
        for (name, root, files) in used {
            self.lsp.watching += 1;
            let tx = self.lsp.tx.clone();
            std::thread::spawn(move || {
                let snap = files
                    .iter()
                    .filter_map(|f| {
                        root.join(f)
                            .symlink_metadata()
                            .and_then(|m| m.modified())
                            .ok()
                            .map(|t| (root.join(f), t))
                    })
                    .collect();
                let _ = tx.send(Done::Snapshot(name, snap));
            });
        }
    }

    // Cited in [[Development/Language servers]]
    fn lsp_start(&mut self) {
        let shown: Vec<Doc> = self
            .groups
            .iter()
            .filter_map(|g| g.current().cloned())
            .filter(|d| matches!(d, Doc::File { .. }))
            .collect();
        for doc in shown {
            let Some((repo, _, _)) = self.code_file(&doc) else {
                continue;
            };
            if !self.trusted_repo(&repo)
                || self
                    .tab(&doc)
                    .is_none_or(|t| !t.loaded || t.text.len() > MAX_TEXT)
            {
                continue;
            }
            for (key, _) in self.keys(&doc) {
                if self.lsp.clients.contains_key(&key)
                    || self.lsp.errors.contains_key(key.0)
                    || self.lsp.installing.contains(key.0)
                {
                    continue;
                }
                let Some(server) = servers::by_id(key.0).filter(|s| servers::find(s).is_some())
                else {
                    continue;
                };
                match Client::start(self.context(), server, &key.1) {
                    Ok(c) => {
                        self.lsp.clients.insert(key, c);
                    }
                    Err(e) => {
                        self.lsp.errors.insert(key.0, e);
                    }
                }
            }
        }
    }

    /// Sends new text of open files; `now` skips the pause that bundles keystrokes.
    fn lsp_sync(&mut self, now: bool) {
        if self.lsp.clients.is_empty() {
            return;
        }
        let mut open: HashSet<String> = HashSet::new();
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            if !matches!(t.doc, Doc::File { .. } | Doc::External(_))
                || !t.loaded
                || t.text.len() > MAX_TEXT
            {
                continue;
            }
            let Some(uri) = self.doc_file(&t.doc).map(|p| text::uri(&p)) else {
                continue;
            };
            let due = now || t.edited.elapsed() > SYNC_PAUSE;
            for (key, lang) in self.keys(&self.tabs[i].doc) {
                if let Some(c) = self.lsp.clients.get_mut(&key)
                    && (due || !c.open.contains_key(&uri))
                {
                    c.sync(&uri, lang, &self.tabs[i].text);
                }
            }
            open.insert(uri);
        }
        for c in self.lsp.clients.values_mut() {
            let gone: Vec<String> = c
                .open
                .keys()
                .filter(|u| !open.contains(*u))
                .cloned()
                .collect();
            for uri in gone {
                c.open.remove(&uri);
                c.notify(
                    "textDocument/didClose",
                    json!({"textDocument": {"uri": uri}}),
                );
            }
        }
    }

    pub fn lsp_saved(&mut self, doc: &Doc) {
        let Some(path) = self.doc_file(doc) else {
            return;
        };
        let uri = text::uri(&path);
        self.lsp_sync(true);
        for c in self
            .doc_clients(doc)
            .into_iter()
            .filter(|c| c.open.contains_key(&uri))
        {
            c.notify(
                "textDocument/didSave",
                json!({"textDocument": {"uri": uri}}),
            );
        }
        self.files_changed(&[(path, 2)]);
    }

    /// Real path of a document, as the servers see it.
    pub fn doc_file(&self, doc: &Doc) -> Option<PathBuf> {
        match doc {
            Doc::External(p) => Some(PathBuf::from(p)),
            _ => self.code_file(doc).map(|(_, _, f)| f),
        }
    }

    /// Document for a path: a repository file, or a read-only one from outside.
    pub fn doc_for(&self, path: &Path) -> Doc {
        // The innermost repository wins (mounted ones may live inside the host repository).
        let best = self
            .repos
            .iter()
            .filter_map(|r| r["name"].as_str())
            .filter_map(|name| {
                let root = self.repo_root(name)?;
                let rel = path
                    .strip_prefix(&root)
                    .ok()?
                    .to_string_lossy()
                    .into_owned();
                Some((
                    root.components().count(),
                    Doc::File {
                        repo: name.into(),
                        path: rel,
                    },
                    r_has(&self.repos, name, path, &root),
                ))
            })
            .max_by_key(|(n, _, _)| *n);
        match best {
            Some((_, doc, true)) => doc,
            // Ignored folders (virtual environments, node_modules) are libraries, not part of the project.
            _ => Doc::External(path.to_string_lossy().into_owned()),
        }
    }

    // ---- answers ---------------------------------------------------------------

    fn lsp_receive(&mut self) {
        let keys: Vec<Key> = self.lsp.clients.keys().cloned().collect();
        for key in keys {
            while let Some(c) = self.lsp.clients.get_mut(&key) {
                let Ok(m) = c.conn.incoming.try_recv() else {
                    break;
                };
                match m {
                    Incoming::Closed => {
                        let log = c.log();
                        let last = log
                            .lines()
                            .rev()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("no message")
                            .trim()
                            .to_string();
                        self.lsp.logs.insert(key.0, log);
                        self.lsp.errors.insert(key.0, format!("stopped: {last}"));
                        self.lsp.clients.remove(&key);
                        for d in self.lsp.diags.values_mut() {
                            d.remove(key.0);
                        }
                    }
                    Incoming::Message(m) if m["method"].is_string() => {
                        self.lsp_server_message(&key, &m)
                    }
                    Incoming::Message(m) => {
                        let Some(ask) = m["id"].as_u64().and_then(|id| c.pending.remove(&id))
                        else {
                            continue;
                        };
                        let error = m["error"]["message"].as_str().map(String::from);
                        self.lsp_answer(&key, ask, &m["result"], error);
                    }
                }
            }
        }
    }

    fn lsp_server_message(&mut self, key: &Key, m: &Value) {
        let method = m["method"].as_str().unwrap_or_default();
        let p = &m["params"];
        let mut reply = Value::Null;
        match method {
            "textDocument/publishDiagnostics" => {
                let Some(path) = p["uri"].as_str().and_then(text::path) else {
                    return;
                };
                let list: Vec<Diag> = p["diagnostics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|d| Diag {
                        start: text::point(&d["range"]["start"]),
                        end: text::point(&d["range"]["end"]),
                        severity: d["severity"].as_u64().unwrap_or(1) as u8,
                        message: d["message"].as_str().unwrap_or_default().to_string(),
                        source: match (
                            d["source"].as_str(),
                            d["code"]
                                .as_str()
                                .map(String::from)
                                .or_else(|| d["code"].as_i64().map(|c| c.to_string())),
                        ) {
                            (Some(s), Some(c)) => format!("{s} {c}"),
                            (Some(s), None) => s.to_string(),
                            (None, c) => c.unwrap_or_default(),
                        },
                        raw: d.clone(),
                    })
                    .collect();
                self.lsp
                    .diags
                    .entry(path)
                    .or_default()
                    .insert(key.0, Arc::new(list));
            }
            "workspace/applyEdit" => {
                let result = self.apply_workspace_edit(
                    &p["edit"],
                    p["label"].as_str().unwrap_or("Change"),
                    false,
                );
                reply = match result {
                    Ok(_) => json!({"applied": true}),
                    Err(e) => {
                        self.status = format!("Error: {e}");
                        json!({"applied": false, "failureReason": e})
                    }
                };
            }
            "$/progress" => {
                let token = p["token"].to_string();
                let Some(c) = self.lsp.clients.get_mut(key) else {
                    return;
                };
                let v = &p["value"];
                if v["kind"] == "end" {
                    c.progress.remove(&token);
                } else {
                    let title = v["title"]
                        .as_str()
                        .map(String::from)
                        .or_else(|| {
                            c.progress
                                .get(&token)
                                .map(|t| t.split(" · ").next().unwrap_or(t).to_string())
                        })
                        .unwrap_or_default();
                    let more = v["percentage"]
                        .as_u64()
                        .map(|n| format!("{n} %"))
                        .or_else(|| v["message"].as_str().map(String::from));
                    c.progress.insert(
                        token,
                        more.map_or(title.clone(), |m| format!("{title} · {m}")),
                    );
                }
            }
            "window/logMessage" => {
                if let Some(c) = self.lsp.clients.get(key) {
                    c.conn
                        .note(p["message"].as_str().unwrap_or_default().to_string());
                }
            }
            "window/showMessage" if p["type"].as_u64().unwrap_or(3) <= 2 => {
                let name = servers::by_id(key.0).map_or(key.0, |s| s.name);
                self.status = format!("{name}: {}", p["message"].as_str().unwrap_or_default());
            }
            "workspace/configuration" => {
                if let Some(c) = self.lsp.clients.get(key) {
                    reply = p["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|i| {
                            servers::section(&c.settings, i["section"].as_str().unwrap_or_default())
                        })
                        .collect();
                }
            }
            "workspace/workspaceFolders" => {
                reply = json!([{"uri": text::uri(&key.1), "name": key.1.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()}]);
            }
            "client/registerCapability" => {
                if let Some(c) = self.lsp.clients.get_mut(key) {
                    for r in p["registrations"].as_array().into_iter().flatten() {
                        let feature = match r["method"].as_str().unwrap_or_default() {
                            "textDocument/formatting" => "documentFormatting".to_string(),
                            "textDocument/rangeFormatting" => "documentRangeFormatting".to_string(),
                            m => match m.strip_prefix("textDocument/") {
                                Some(f) if !f.starts_with("did") => f.to_string(),
                                _ => continue,
                            },
                        };
                        if c.caps.is_object() {
                            c.caps[format!("{feature}Provider")] =
                                if r["registerOptions"].is_object() {
                                    r["registerOptions"].clone()
                                } else {
                                    json!(true)
                                };
                        }
                    }
                }
            }
            _ => {}
        }
        // Everything with an id is a request and waits for an answer.
        if !m["id"].is_null()
            && let Some(c) = self.lsp.clients.get(key)
        {
            let known = matches!(
                method,
                "workspace/applyEdit"
                    | "workspace/configuration"
                    | "workspace/workspaceFolders"
                    | "client/registerCapability"
                    | "client/unregisterCapability"
                    | "window/workDoneProgress/create"
                    | "window/showMessageRequest"
            ) || method.ends_with("/refresh");
            c.conn.send(if known {
                json!({"id": m["id"], "result": reply})
            } else {
                json!({"id": m["id"], "error": {"code": -32601, "message": "not supported"}})
            });
        }
    }

    fn lsp_answer(&mut self, key: &Key, ask: Ask, result: &Value, error: Option<String>) {
        // Errors of background questions stay quiet; the ones the user asked for are shown.
        if let Some(e) = &error {
            match &ask {
                Ask::Init => {
                    self.lsp.errors.insert(key.0, e.clone());
                    self.lsp.clients.remove(key);
                    return;
                }
                Ask::Hover { .. }
                | Ask::Completion { .. }
                | Ask::Resolve { .. }
                | Ask::ResolveInsert { .. }
                | Ask::Signature { .. }
                | Ask::Highlights {
                    change_all: false, ..
                }
                | Ask::Ignored => return,
                Ask::WillRename { .. } => {}
                _ => {
                    self.status = format!("Error: {e}");
                    if let Some(p) = &mut self.lsp.picker {
                        p.waiting = false;
                    }
                    return;
                }
            }
        }
        match ask {
            Ask::Init => {
                if let Some(c) = self.lsp.clients.get_mut(key) {
                    c.caps = result["capabilities"].clone();
                    c.ready = true;
                    c.notify("initialized", json!({}));
                    c.notify(
                        "workspace/didChangeConfiguration",
                        json!({"settings": c.settings}),
                    );
                }
                self.lsp_sync(true);
            }
            Ask::Locations {
                doc,
                idx,
                what,
                show,
                name,
            } => self.show_locations(key, doc, idx, what, show, name, locations(result)),
            Ask::Hover { doc, idx } => {
                let text = markup(&result["contents"]);
                if self
                    .lsp
                    .hover_at
                    .as_ref()
                    .is_some_and(|(d, i, _)| *d == doc && *i == idx)
                {
                    let pinned = self.lsp.hover.as_ref().is_some_and(|h| h.pinned);
                    self.lsp.hover = Some(Hover {
                        doc,
                        idx,
                        text: text.trim().to_string(),
                        pinned,
                    });
                }
            }
            Ask::Completion { doc, idx } => self.completion_answer(key, doc, idx, result),
            Ask::Resolve { doc, item, serial } => {
                if let Some(comp) = self
                    .lsp
                    .completion
                    .as_mut()
                    .filter(|c| c.doc == doc && c.serial == serial)
                {
                    comp.resolved(item, result);
                }
            }
            Ask::ResolveInsert { doc, text } => {
                // Imports of an accepted suggestion; positions refer to the text before it was inserted,
                // but they sit above it. Only apply them while that part is unchanged.
                self.late_edits(&doc, &text, &result["additionalTextEdits"]);
            }
            Ask::Signature { doc } => self.signature_answer(doc, result),
            // A server that has only just opened the file may not know its symbols yet: ask once more.
            Ask::PrepareRename {
                doc,
                idx,
                again: true,
            } if result.is_null() => {
                self.ask_at(
                    &doc,
                    idx,
                    "rename",
                    "textDocument/prepareRename",
                    Value::Null,
                    |_| Ask::PrepareRename {
                        doc: doc.clone(),
                        idx,
                        again: false,
                    },
                );
            }
            Ask::PrepareRename { doc, idx, .. } => {
                let Some(tab) = self.tab(&doc) else { return };
                let range = if result["range"].is_object() {
                    &result["range"]
                } else {
                    result
                };
                let (start, end) = if range["start"].is_object() {
                    text::range(&tab.text, range)
                } else if let (Some(true), Some((s, e, _))) = (
                    result["defaultBehavior"].as_bool(),
                    crate::codekeys::word_at(&tab.text, idx),
                ) {
                    (s, e)
                } else {
                    self.status = "This can't be renamed".into();
                    return;
                };
                let old: String = tab.text.chars().skip(start).take(end - start).collect();
                let name = result["placeholder"]
                    .as_str()
                    .map_or(old.clone(), String::from);
                self.lsp.rename = Some(Rename {
                    doc,
                    start,
                    name,
                    old,
                    focus: true,
                    places: None,
                });
            }
            Ask::Rename { name } => {
                match self.apply_workspace_edit(result, &format!("Rename to {name}"), true) {
                    Ok(0) => self.status = "Nothing to rename".into(),
                    Ok(n) if self.lsp.plan.is_none() => {
                        self.status = format!("Renamed {n} places to {name}")
                    }
                    Ok(_) => {}
                    Err(e) => self.status = format!("Error: {e}"),
                }
            }
            Ask::Format { doc, text } => {
                let Some(tab) = self.tab(&doc) else { return };
                if tab.text != text {
                    self.status =
                        "The file changed while it was being formatted. Try again.".into();
                    return;
                }
                let edits = text::edits(&text, result);
                self.status = if edits.iter().all(|e| {
                    text.chars()
                        .skip(e.start)
                        .take(e.end - e.start)
                        .eq(e.text.chars())
                }) {
                    "Already formatted".into()
                } else {
                    "Formatted".into()
                };
                self.edit_doc(&doc, &edits);
            }
            Ask::Actions { key } => {
                let Some(p) = self.lsp.picker.as_mut().filter(|p| p.title == ui::ACTIONS) else {
                    return;
                };
                p.waiting = false;
                for a in result
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| a["disabled"].is_null())
                {
                    let kind = a["kind"]
                        .as_str()
                        .unwrap_or_default()
                        .split('.')
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    p.entries.push(Entry {
                        label: a["title"].as_str().unwrap_or_default().to_string(),
                        detail: kind.clone(),
                        icon: if kind == "quickfix" {
                            crate::icons::BOLT
                        } else {
                            crate::icons::EDIT
                        },
                        run: Run::Action(key.clone(), a.clone()),
                    });
                }
            }
            Ask::ResolveAction { key } => self.perform_action(&key, result),
            Ask::Outline { doc } => self.outline_answer(&doc, result),
            Ask::Symbols { query } => self.symbols_answer(&query, result),
            Ask::Prepare { calls, key } => {
                let root: Vec<Node> = result
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(node)
                    .collect();
                if root.is_empty() {
                    self.status = if calls {
                        "No function here".into()
                    } else {
                        "No type here".into()
                    };
                    return;
                }
                self.lsp.serial += 1;
                self.lsp.panel = Some(Panel::Hierarchy {
                    calls,
                    up: true,
                    key,
                    root,
                    serial: self.lsp.serial,
                });
                self.expand_node(&[0]);
            }
            Ask::Children { trail, serial } => {
                let Some(Panel::Hierarchy {
                    calls,
                    up,
                    root,
                    serial: s,
                    ..
                }) = &mut self.lsp.panel
                else {
                    return;
                };
                if *s != serial {
                    return;
                }
                let (calls, up) = (*calls, *up);
                let children = result
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| match (calls, up) {
                        (false, _) => node(v),
                        (true, true) => {
                            // A caller leads to the first place where it calls.
                            let mut n = node(&v["from"])?;
                            if let Some(r) = v["fromRanges"].as_array().and_then(|a| a.first()) {
                                n.location.start = text::point(&r["start"]);
                                n.location.end = text::point(&r["end"]);
                            }
                            Some(n)
                        }
                        (true, false) => node(&v["to"]),
                    })
                    .collect();
                if let Some(n) = node_at(root, &trail) {
                    n.children = Some(children);
                }
            }
            Ask::Highlights {
                doc,
                idx,
                change_all,
            } => {
                let Some(tab) = self.tab(&doc) else { return };
                let places: Vec<(usize, usize)> = result
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|h| text::range(&tab.text, &h["range"]))
                    .collect();
                if !change_all {
                    self.lsp.highlights = Some((doc, tab.text.clone(), places));
                    return;
                }
                let Some((s, e)) = places
                    .iter()
                    .find(|(s, e)| (*s..=*e).contains(&idx))
                    .copied()
                else {
                    self.status = "No symbol here".into();
                    return;
                };
                let old: String = tab.text.chars().skip(s).take(e - s).collect();
                self.lsp.rename = Some(Rename {
                    doc,
                    start: s,
                    name: old.clone(),
                    old,
                    focus: true,
                    places: Some(places),
                });
            }
            Ask::WillRename { from, to } => {
                if error.is_none()
                    && !result.is_null()
                    && let Err(e) = self.apply_workspace_edit(result, "Update imports", false)
                {
                    self.status = format!("Error: imports were not updated ({e})");
                }
                self.move_file(from, to);
            }
            Ask::Ignored => {}
        }
    }

    // ---- places ----------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn show_locations(
        &mut self,
        key: &Key,
        doc: Doc,
        idx: usize,
        what: What,
        show: Show,
        name: String,
        mut found: Vec<Location>,
    ) {
        let mut paths: Vec<&PathBuf> = found.iter().map(|l| &l.path).collect();
        paths.dedup();
        for path in paths {
            if !matches!(self.doc_for(path), Doc::External(_)) {
                continue;
            }
            let owners = self
                .lsp
                .owners
                .entry(path.to_string_lossy().into_owned())
                .or_default();
            if !owners.contains(key) {
                owners.push(key.clone());
            }
        }
        if found.is_empty() {
            self.status = format!("No {} found for {name}", what.noun());
            return;
        }
        let (here, line) = (
            self.doc_file(&doc),
            self.tab(&doc).map_or(0, |t| text::to_lsp(&t.text, idx).0),
        );
        // On the definition itself, F12 shows where it is used (as VS Code does).
        if what == What::Definition
            && show == Show::Go
            && found.len() == 1
            && Some(&found[0].path) == here.as_ref()
        {
            let on = self.tab(&doc).is_some_and(|t| {
                let p = text::to_lsp(&t.text, idx);
                found[0].start <= p && p <= found[0].end
            });
            if on && self.can(&doc, "references") {
                self.ask_locations(&doc, idx, What::References, Show::Go);
                return;
            }
        }
        // "Go to" never offers the place the caret is already on.
        if show == Show::Go && found.len() > 1 {
            let p = self
                .tab(&doc)
                .map_or((0, 0), |t| text::to_lsp(&t.text, idx));
            found.retain(|l| Some(&l.path) != here.as_ref() || p < l.start || l.end < p);
        }
        if show == Show::Go && found.len() == 1 {
            let l = found.remove(0);
            self.goto_location(&l);
            return;
        }
        self.fill_previews(&mut found);
        let n = found.len();
        let title = format!(
            "{n} {}{} of {name}",
            what.noun(),
            if n == 1 { "" } else { "s" }
        );
        if show == Show::Panel {
            self.lsp.panel = Some(Panel::References {
                title,
                locations: found,
            });
        } else {
            self.lsp.peek = Some(Peek {
                doc,
                line,
                title,
                locations: found,
                selected: 0,
                texts: HashMap::new(),
            });
        }
    }

    /// Text of a file: the open tab, otherwise the disk.
    pub fn current_text(&self, path: &Path) -> Option<String> {
        if let Some(t) = self
            .tabs
            .iter()
            .find(|t| t.loaded && self.doc_file(&t.doc).as_deref() == Some(path))
        {
            return Some(t.text.clone());
        }
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() < MAX_TEXT as u64)?;
        std::fs::read_to_string(path).ok()
    }

    fn fill_previews(&self, list: &mut [Location]) {
        let mut last: Option<(PathBuf, String, Vec<String>)> = None;
        for l in list {
            if last.as_ref().is_none_or(|(p, _, _)| *p != l.path) {
                let label = match self.doc_for(&l.path) {
                    Doc::File { path, .. } => path,
                    _ => l.path.to_string_lossy().into_owned(),
                };
                last = Some((
                    l.path.clone(),
                    label,
                    self.current_text(&l.path)
                        .unwrap_or_default()
                        .lines()
                        .map(String::from)
                        .collect(),
                ));
            }
            if let Some((_, label, lines)) = &last {
                l.preview = lines.get(l.start.0).cloned().unwrap_or_default();
                l.label = label.clone();
            }
        }
    }

    fn remember_place(&mut self) {
        if let Some(doc) = self.active_doc()
            && let Some(at) = self.tab(&doc).and_then(|t| t.cursor)
        {
            self.lsp.back.push((doc, at));
            if self.lsp.back.len() > 100 {
                self.lsp.back.remove(0);
            }
            self.lsp.forward.clear();
        }
    }

    pub fn goto_location(&mut self, l: &Location) {
        self.remember_place();
        let doc = self.doc_for(&l.path);
        self.open(doc.clone());
        self.lsp.peek = None;
        self.lsp.jump = Some((doc, l.start, l.end));
    }

    /// Back (or forward) to where the last jump started.
    pub fn go_back(&mut self, forward: bool) {
        let Some((doc, at)) = (if forward {
            self.lsp.forward.pop()
        } else {
            self.lsp.back.pop()
        }) else {
            return;
        };
        if let Some(now) = self.active_doc()
            && let Some(c) = self.tab(&now).and_then(|t| t.cursor)
        {
            if forward {
                self.lsp.back.push((now, c))
            } else {
                self.lsp.forward.push((now, c))
            }
        }
        self.open(doc.clone());
        let p = self.tab(&doc).map_or((0, 0), |t| text::to_lsp(&t.text, at));
        self.lsp.jump = Some((doc, p, p));
    }

    // ---- questions -------------------------------------------------------------

    /// Sends a question about a place in a document. False if no server can answer it.
    fn ask_at(
        &mut self,
        doc: &Doc,
        idx: usize,
        feature: &str,
        method: &str,
        extra: Value,
        ask: impl FnOnce(&Key) -> Ask,
    ) -> bool {
        let Some(key) = self.client_for(doc, feature) else {
            return false;
        };
        self.lsp_sync(true);
        let (Some(path), Some(tab)) = (self.doc_file(doc), self.tab(doc)) else {
            return false;
        };
        let mut params = json!({"textDocument": {"uri": text::uri(&path)}, "position": text::pos(&tab.text, idx)});
        for (k, v) in extra.as_object().into_iter().flatten() {
            params[k] = v.clone();
        }
        let ask = ask(&key);
        if let Some(c) = self.lsp.clients.get_mut(&key) {
            c.request(method, params, ask);
        }
        true
    }

    pub fn ask_locations(&mut self, doc: &Doc, idx: usize, what: What, show: Show) {
        let name = self
            .tab(doc)
            .and_then(|t| crate::codekeys::word_at(&t.text, idx))
            .map_or("this place".into(), |(_, _, w)| w);
        let extra = if what == What::References {
            json!({"context": {"includeDeclaration": true}})
        } else {
            Value::Null
        };
        let ask = Ask::Locations {
            doc: doc.clone(),
            idx,
            what,
            show,
            name,
        };
        if !self.ask_at(
            doc,
            idx,
            what.method(),
            &format!("textDocument/{}", what.method()),
            extra,
            |_| ask,
        ) {
            self.status = self.why_not(doc);
            self.lsp.dismissed.clear();
        }
    }

    /// Why a feature is not available for a document.
    pub fn why_not(&self, doc: &Doc) -> String {
        let clients = self.doc_clients(doc);
        if let Some(c) = clients.iter().find(|c| !c.ready) {
            return format!("{} is still starting", c.server.name);
        }
        match clients.first() {
            Some(c) => format!("{} doesn't offer this", c.server.name),
            None => self.why_no_server(doc),
        }
    }

    /// Why nothing runs for this file, and what to do about it.
    fn why_no_server(&self, doc: &Doc) -> String {
        let Doc::File { repo, path } = doc else {
            return "No language server is running for this file".into();
        };
        let wanted = servers::for_file(path);
        let Some((s, _)) = wanted.first() else {
            return "ProBook knows no language server for this kind of file".into();
        };
        if self.lsp.installing.contains(s.id) {
            format!("{} is still being installed", s.name)
        } else if self.lsp.errors.contains_key(s.id) {
            format!("{} isn't running, see the message above the code", s.name)
        } else if servers::find(s).is_none() {
            format!("{} isn't installed yet, see above the code", s.name)
        } else if !self.trusted_repo(repo) {
            format!("Press “Start” above the code to use {} in {repo}", s.name)
        } else {
            format!("{} is starting", s.name)
        }
    }

    pub fn expand_node(&mut self, trail: &[usize]) {
        let Some(Panel::Hierarchy {
            calls,
            up,
            key,
            root,
            serial,
        }) = &mut self.lsp.panel
        else {
            return;
        };
        let Some(n) = node_at(root, trail) else {
            return;
        };
        n.open = !n.open;
        if !n.open || n.children.is_some() {
            return;
        }
        let method = match (*calls, *up) {
            (true, true) => "callHierarchy/incomingCalls",
            (true, false) => "callHierarchy/outgoingCalls",
            (false, true) => "typeHierarchy/supertypes",
            (false, false) => "typeHierarchy/subtypes",
        };
        let (item, ask) = (
            n.raw.clone(),
            Ask::Children {
                trail: trail.to_vec(),
                serial: *serial,
            },
        );
        if let Some(c) = self.lsp.clients.get_mut(key) {
            c.request(method, json!({"item": item}), ask);
        }
    }

    pub fn flip_hierarchy(&mut self, new_up: bool) {
        self.lsp.serial += 1;
        let next = self.lsp.serial;
        if let Some(Panel::Hierarchy {
            up, root, serial, ..
        }) = &mut self.lsp.panel
        {
            *up = new_up;
            *serial = next;
            for n in root.iter_mut() {
                n.children = None;
                n.open = false;
            }
            self.expand_node(&[0]);
        }
    }

    // ---- symbol lists ----------------------------------------------------------

    fn outline_answer(&mut self, doc: &Doc, result: &Value) {
        let Some(path) = self.doc_file(doc) else {
            return;
        };
        fn walk(v: &Value, depth: usize, path: &Path, out: &mut Vec<Entry>) {
            for s in v.as_array().into_iter().flatten() {
                let r = if s["selectionRange"].is_object() {
                    &s["selectionRange"]
                } else {
                    &s["location"]["range"]
                };
                let kind = s["kind"].as_u64().unwrap_or(0);
                out.push(Entry {
                    label: format!(
                        "{}{}",
                        "    ".repeat(depth),
                        s["name"].as_str().unwrap_or_default()
                    ),
                    detail: ui::symbol_kind(kind).to_string(),
                    icon: ui::symbol_icon(kind),
                    run: Run::Go(Location {
                        path: path.to_path_buf(),
                        start: text::point(&r["start"]),
                        end: text::point(&r["end"]),
                        preview: String::new(),
                        label: String::new(),
                    }),
                });
                walk(&s["children"], depth + 1, path, out);
            }
        }
        if let Some(p) = self.lsp.picker.as_mut().filter(|p| p.title == ui::OUTLINE) {
            p.waiting = false;
            walk(result, 0, &path, &mut p.entries);
        }
    }

    pub fn ask_symbols(&mut self, query: &str) {
        let Some(doc) = self.active_doc() else { return };
        let Some(key) = self.client_for(&doc, "workspaceSymbol") else {
            return;
        };
        if let Some(c) = self.lsp.clients.get_mut(&key) {
            c.request(
                "workspace/symbol",
                json!({"query": query}),
                Ask::Symbols {
                    query: query.to_string(),
                },
            );
        }
    }

    fn symbols_answer(&mut self, query: &str, result: &Value) {
        let entries: Vec<Entry> = result
            .as_array()
            .into_iter()
            .flatten()
            .take(300)
            .filter_map(|s| {
                let l = location(&s["location"])?;
                let place = match self.doc_for(&l.path) {
                    Doc::File { path, .. } => path,
                    _ => l
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                };
                let kind = s["kind"].as_u64().unwrap_or(0);
                Some(Entry {
                    label: s["name"].as_str()?.to_string(),
                    detail: place,
                    icon: ui::symbol_icon(kind),
                    run: Run::Go(l),
                })
            })
            .collect();
        if let Some(p) = self
            .lsp
            .picker
            .as_mut()
            .filter(|p| p.live && p.asked == query)
        {
            p.waiting = false;
            p.selected = 0;
            p.entries = entries;
        }
    }
}

/// Is the path one of the files the repository lists (tracked or new, not ignored)?
fn r_has(repos: &[Value], name: &str, path: &Path, root: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let rel = rel.to_string_lossy();
    repos
        .iter()
        .find(|r| r["name"].as_str() == Some(name))
        .and_then(|r| r["files"].as_array())
        .is_some_and(|f| f.iter().any(|v| v.as_str() == Some(&*rel)))
}

#[cfg(test)]
mod tests;
