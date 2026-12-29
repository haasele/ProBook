//! Every command of the code editor: one table feeds the shortcuts, the context menu and the palette.
use super::ui::{ACTIONS, OUTLINE, PALETTE, SYMBOLS};
use super::{Ask, Entry, Key, Panel, Picker, Run, Show, What, text};
use crate::app::{Doc, Gui};
use crate::completion::editor_id;
use crate::icons;
use eframe::egui::{self, Key as K, Modifiers};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Definition,
    Declaration,
    TypeDefinition,
    Implementations,
    References,
    PeekDefinition,
    PeekDeclaration,
    PeekTypeDefinition,
    PeekImplementations,
    PeekReferences,
    FindReferences,
    FindImplementations,
    CallHierarchy,
    TypeHierarchy,
    Rename,
    ChangeAll,
    Format,
    FormatSelection,
    Refactor,
    SourceAction,
    QuickFix,
    Outline,
    Symbols,
    Hover,
    Suggest,
    ParameterHints,
    NextProblem,
    PreviousProblem,
    Problems,
    Back,
    Forward,
    RunFile,
    RunTests,
    OpenChanges,
    FileHistory,
    Blame,
    CiteComments,
    UndoRefactoring,
    Restart,
    Palette,
}

pub struct Spec {
    pub cmd: Cmd,
    pub label: &'static str,
    pub shortcut: Option<(Modifiers, K)>,
    /// Server feature it needs ("" = always available).
    pub feature: &'static str,
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};
const SHIFT_ALT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::ALT
};

const fn spec(
    cmd: Cmd,
    label: &'static str,
    shortcut: Option<(Modifiers, K)>,
    feature: &'static str,
) -> Spec {
    Spec {
        cmd,
        label,
        shortcut,
        feature,
    }
}

pub static COMMANDS: &[Spec] = &[
    spec(
        Cmd::Definition,
        "Go to definition",
        Some((NONE, K::F12)),
        "definition",
    ),
    spec(Cmd::Declaration, "Go to declaration", None, "declaration"),
    spec(
        Cmd::TypeDefinition,
        "Go to type definition",
        None,
        "typeDefinition",
    ),
    spec(
        Cmd::Implementations,
        "Go to implementations",
        Some((CTRL, K::F12)),
        "implementation",
    ),
    spec(
        Cmd::References,
        "Go to references",
        Some((SHIFT, K::F12)),
        "references",
    ),
    spec(
        Cmd::PeekDefinition,
        "Peek definition",
        Some((ALT, K::F12)),
        "definition",
    ),
    spec(
        Cmd::PeekDeclaration,
        "Peek declaration",
        None,
        "declaration",
    ),
    spec(
        Cmd::PeekTypeDefinition,
        "Peek type definition",
        None,
        "typeDefinition",
    ),
    spec(
        Cmd::PeekImplementations,
        "Peek implementations",
        None,
        "implementation",
    ),
    spec(Cmd::PeekReferences, "Peek references", None, "references"),
    spec(
        Cmd::FindReferences,
        "Find all references",
        Some((SHIFT_ALT, K::F12)),
        "references",
    ),
    spec(
        Cmd::FindImplementations,
        "Find all implementations",
        None,
        "implementation",
    ),
    spec(
        Cmd::CallHierarchy,
        "Show call hierarchy",
        Some((SHIFT_ALT, K::H)),
        "callHierarchy",
    ),
    spec(
        Cmd::TypeHierarchy,
        "Show type hierarchy",
        None,
        "typeHierarchy",
    ),
    spec(Cmd::Rename, "Rename symbol", Some((NONE, K::F2)), "rename"),
    spec(
        Cmd::ChangeAll,
        "Change all occurrences",
        Some((CTRL, K::F2)),
        "documentHighlight",
    ),
    spec(
        Cmd::Format,
        "Format document",
        Some((CTRL_SHIFT, K::I)),
        "documentFormatting",
    ),
    spec(
        Cmd::FormatSelection,
        "Format selection",
        None,
        "documentRangeFormatting",
    ),
    spec(
        Cmd::Refactor,
        "Refactor…",
        Some((CTRL_SHIFT, K::R)),
        "codeAction",
    ),
    spec(Cmd::SourceAction, "Source action…", None, "codeAction"),
    spec(
        Cmd::QuickFix,
        "Quick fix…",
        Some((CTRL, K::Period)),
        "codeAction",
    ),
    spec(
        Cmd::Outline,
        "Go to symbol in file…",
        Some((CTRL_SHIFT, K::O)),
        "documentSymbol",
    ),
    spec(
        Cmd::Symbols,
        "Go to symbol in project…",
        Some((CTRL_SHIFT, K::T)),
        "workspaceSymbol",
    ),
    spec(
        Cmd::Hover,
        "Show type and documentation",
        Some((ALT, K::Enter)),
        "hover",
    ),
    spec(
        Cmd::Suggest,
        "Show suggestions",
        Some((CTRL, K::Space)),
        "completion",
    ),
    spec(
        Cmd::ParameterHints,
        "Show parameter hints",
        Some((CTRL_SHIFT, K::Space)),
        "signatureHelp",
    ),
    spec(
        Cmd::NextProblem,
        "Go to next problem",
        Some((NONE, K::F8)),
        "",
    ),
    spec(
        Cmd::PreviousProblem,
        "Go to previous problem",
        Some((SHIFT, K::F8)),
        "",
    ),
    spec(Cmd::Problems, "Show problems", Some((CTRL_SHIFT, K::M)), ""),
    spec(Cmd::Back, "Go back", Some((ALT, K::ArrowLeft)), ""),
    spec(Cmd::Forward, "Go forward", Some((ALT, K::ArrowRight)), ""),
    spec(Cmd::RunFile, "Run file in terminal", None, ""),
    spec(Cmd::RunTests, "Run tests", None, ""),
    spec(Cmd::OpenChanges, "Open changes", None, ""),
    spec(Cmd::FileHistory, "File history", None, ""),
    spec(Cmd::Blame, "Toggle git blame", None, ""),
    spec(
        Cmd::CiteComments,
        "Toggle comments above cited code",
        None,
        "",
    ),
    spec(
        Cmd::UndoRefactoring,
        "Undo last refactoring across files",
        None,
        "",
    ),
    spec(Cmd::Restart, "Restart language servers", None, ""),
    spec(
        Cmd::Palette,
        "Command palette…",
        Some((CTRL_SHIFT, K::P)),
        "",
    ),
];

pub fn find(cmd: Cmd) -> Option<&'static Spec> {
    COMMANDS.iter().find(|s| s.cmd == cmd)
}

impl Cmd {
    pub fn icon(self) -> char {
        match self {
            Cmd::Definition | Cmd::PeekDefinition => icons::ARROW_FORWARD,
            Cmd::Declaration | Cmd::PeekDeclaration => icons::BOOKMARK,
            Cmd::TypeDefinition | Cmd::PeekTypeDefinition => icons::DATA_OBJECT,
            Cmd::Implementations | Cmd::PeekImplementations | Cmd::FindImplementations => {
                icons::DEPLOYED_CODE
            }
            Cmd::References | Cmd::PeekReferences => icons::LINK,
            Cmd::FindReferences | Cmd::Symbols => icons::SEARCH,
            Cmd::CallHierarchy | Cmd::TypeHierarchy => icons::ACCOUNT_TREE,
            Cmd::Rename => icons::DRIVE_FILE_RENAME_OUTLINE,
            Cmd::ChangeAll => icons::EDIT_NOTE,
            Cmd::Format | Cmd::FormatSelection => icons::FORMAT_PARAGRAPH,
            Cmd::Refactor => icons::TUNE,
            Cmd::SourceAction => icons::CODE_BLOCKS,
            Cmd::QuickFix => icons::BOLT,
            Cmd::Outline => icons::FORMAT_LIST_BULLETED,
            Cmd::Hover | Cmd::Suggest | Cmd::ParameterHints => icons::STICKY_NOTE_2,
            Cmd::NextProblem | Cmd::PreviousProblem | Cmd::Problems => icons::WARNING,
            Cmd::Back => icons::ARROW_BACK,
            Cmd::Forward => icons::ARROW_FORWARD,
            Cmd::RunFile => icons::PLAY_ARROW,
            Cmd::RunTests => icons::TASK_ALT,
            Cmd::OpenChanges => icons::VERTICAL_SPLIT,
            Cmd::FileHistory | Cmd::Blame => icons::HISTORY,
            Cmd::CiteComments => icons::ADD_COMMENT,
            Cmd::UndoRefactoring | Cmd::Restart => icons::REFRESH,
            Cmd::Palette => icons::KEYBOARD_COMMAND_KEY,
        }
    }
}

impl Spec {
    pub fn keys(&self) -> String {
        let Some((m, k)) = self.shortcut else {
            return String::new();
        };
        let mut s = String::new();
        for (on, name) in [(m.command, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(match k {
            K::ArrowLeft => "Left",
            K::ArrowRight => "Right",
            K::Period => ".",
            k => k.name(),
        });
        s
    }
}

/// Like `consume_key`, but Shift and Alt must match exactly (F12 is not Shift+F12).
pub fn take(i: &mut egui::InputState, modifiers: Modifiers, key: K) -> bool {
    let before = i.events.len();
    i.events.retain(|e| !matches!(e, egui::Event::Key { key: k, modifiers: m, pressed: true, .. } if *k == key && m.matches_exact(modifiers)));
    i.events.len() != before
}

impl Gui {
    /// Shortcuts of the code editor. Runs before the general ones, which ignore extra Shift keys.
    pub fn code_shortcuts(&mut self, ctx: &egui::Context) {
        let Some(doc) = self
            .active_doc()
            .filter(|d| matches!(d, Doc::File { .. } | Doc::External(_)))
        else {
            return;
        };
        if self.dialog.is_some()
            || self.spot.is_some()
            || self.lsp.picker.is_some()
            || self.lsp.plan.is_some()
            || self.tab(&doc).is_none()
        {
            return;
        }
        // Another text field (search, inline rename) keeps its own keys.
        let id = editor_id(&doc);
        if ctx.memory(|m| m.focused().is_some_and(|f| f != id)) && ctx.text_edit_focused() {
            return;
        }
        let hit = ctx.input_mut(|i| {
            COMMANDS
                .iter()
                .find(|s| s.shortcut.is_some_and(|(m, k)| take(i, m, k)))
        });
        if let Some(s) = hit {
            let (caret, sel) = self.caret(&doc);
            self.run_code_command(s.cmd, &doc, caret, sel);
        }
    }

    /// Caret and selection of a document as char positions.
    pub fn caret(&self, doc: &Doc) -> (usize, Option<super::Span>) {
        let range = egui::TextEdit::load_state(self.context(), editor_id(doc))
            .and_then(|s| s.cursor.char_range());
        match range {
            Some(r) => {
                let (p, q) = (usize::from(r.primary.index), usize::from(r.secondary.index));
                (p, (p != q).then_some((p.min(q), p.max(q))))
            }
            None => (self.tab(doc).and_then(|t| t.cursor).unwrap_or(0), None),
        }
    }

    pub fn run_code_command(&mut self, cmd: Cmd, doc: &Doc, at: usize, sel: Option<super::Span>) {
        use What::{Declaration, Definition, Implementation, References, TypeDefinition};
        let Some(spec) = find(cmd) else { return };
        if !spec.feature.is_empty() && !self.can(doc, spec.feature) {
            self.status = self.why_not(doc);
            return;
        }
        if matches!(doc, Doc::External(_))
            && matches!(
                cmd,
                Cmd::Rename
                    | Cmd::ChangeAll
                    | Cmd::Format
                    | Cmd::FormatSelection
                    | Cmd::Refactor
                    | Cmd::SourceAction
                    | Cmd::QuickFix
            )
        {
            self.status = "This file belongs to a library and is read-only".into();
            return;
        }
        self.lsp.hover = None;
        match cmd {
            Cmd::Definition => self.ask_locations(doc, at, Definition, Show::Go),
            Cmd::Declaration => self.ask_locations(doc, at, Declaration, Show::Go),
            Cmd::TypeDefinition => self.ask_locations(doc, at, TypeDefinition, Show::Go),
            Cmd::Implementations => self.ask_locations(doc, at, Implementation, Show::Go),
            Cmd::References => self.ask_locations(doc, at, References, Show::Go),
            Cmd::PeekDefinition => self.ask_locations(doc, at, Definition, Show::Peek),
            Cmd::PeekDeclaration => self.ask_locations(doc, at, Declaration, Show::Peek),
            Cmd::PeekTypeDefinition => self.ask_locations(doc, at, TypeDefinition, Show::Peek),
            Cmd::PeekImplementations => self.ask_locations(doc, at, Implementation, Show::Peek),
            Cmd::PeekReferences => self.ask_locations(doc, at, References, Show::Peek),
            Cmd::FindReferences => self.ask_locations(doc, at, References, Show::Panel),
            Cmd::FindImplementations => self.ask_locations(doc, at, Implementation, Show::Panel),
            Cmd::CallHierarchy => {
                self.ask_at(
                    doc,
                    at,
                    "callHierarchy",
                    "textDocument/prepareCallHierarchy",
                    Value::Null,
                    |k| Ask::Prepare {
                        calls: true,
                        key: k.clone(),
                    },
                );
            }
            Cmd::TypeHierarchy => {
                self.ask_at(
                    doc,
                    at,
                    "typeHierarchy",
                    "textDocument/prepareTypeHierarchy",
                    Value::Null,
                    |k| Ask::Prepare {
                        calls: false,
                        key: k.clone(),
                    },
                );
            }
            Cmd::Rename => self.start_rename(doc, at),
            Cmd::ChangeAll => {
                self.ask_at(
                    doc,
                    at,
                    "documentHighlight",
                    "textDocument/documentHighlight",
                    Value::Null,
                    |_| Ask::Highlights {
                        doc: doc.clone(),
                        idx: at,
                        change_all: true,
                    },
                );
            }
            Cmd::Format => self.format(doc, None),
            Cmd::FormatSelection => match sel {
                Some(s) => self.format(doc, Some(s)),
                None => self.status = "Select the code to format first".into(),
            },
            Cmd::Refactor => self.ask_actions(doc, sel.unwrap_or((at, at)), Some("refactor")),
            Cmd::SourceAction => self.ask_actions(doc, sel.unwrap_or((at, at)), Some("source")),
            Cmd::QuickFix => self.ask_actions(doc, sel.unwrap_or((at, at)), None),
            Cmd::Outline => {
                self.lsp.picker = Some(Picker {
                    title: OUTLINE,
                    query: String::new(),
                    selected: 0,
                    entries: vec![],
                    live: false,
                    asked: String::new(),
                    waiting: true,
                });
                self.ask_at(
                    doc,
                    at,
                    "documentSymbol",
                    "textDocument/documentSymbol",
                    Value::Null,
                    |_| Ask::Outline { doc: doc.clone() },
                );
            }
            Cmd::Symbols => {
                self.lsp.picker = Some(Picker {
                    title: SYMBOLS,
                    query: String::new(),
                    selected: 0,
                    entries: vec![],
                    live: true,
                    asked: String::new(),
                    waiting: false,
                });
            }
            Cmd::Hover => self.show_hover(doc, at, true),
            Cmd::Suggest => self.ask_completion(doc, at, None),
            Cmd::ParameterHints => self.ask_signature(doc, at),
            Cmd::NextProblem => self.step_problem(doc, at, true),
            Cmd::PreviousProblem => self.step_problem(doc, at, false),
            Cmd::Problems => {
                self.lsp.panel = if matches!(self.lsp.panel, Some(Panel::Problems)) {
                    None
                } else {
                    Some(Panel::Problems)
                }
            }
            Cmd::Back => self.go_back(false),
            Cmd::Forward => self.go_back(true),
            Cmd::RunFile => self.run_file(doc, false),
            Cmd::RunTests => self.run_file(doc, true),
            Cmd::OpenChanges => self.open_changes(doc),
            Cmd::FileHistory => self.open_timeline(doc),
            Cmd::Blame => {
                self.config.settings.blame = !self.config.settings.blame;
                self.save_config();
            }
            Cmd::CiteComments => self.toggle_cite_comments(),
            Cmd::UndoRefactoring => self.undo_plan(),
            Cmd::Restart => {
                self.stop_servers();
                self.status = "Language servers restarted".into();
            }
            Cmd::Palette => {
                let entries = COMMANDS
                    .iter()
                    .filter(|s| {
                        s.cmd != Cmd::Palette && (s.feature.is_empty() || self.can(doc, s.feature))
                    })
                    .map(|s| Entry {
                        label: s.label.to_string(),
                        detail: s.keys(),
                        icon: icons::CHEVRON_RIGHT,
                        run: Run::Command(s.cmd),
                    })
                    .collect();
                self.lsp.picker = Some(Picker {
                    title: PALETTE,
                    query: String::new(),
                    selected: 0,
                    entries,
                    live: false,
                    asked: String::new(),
                    waiting: false,
                });
            }
        }
    }

    fn start_rename(&mut self, doc: &Doc, at: usize) {
        let prepares = self
            .client_for(doc, "rename")
            .and_then(|k| self.lsp.clients.get(&k))
            .is_some_and(|c| c.caps["renameProvider"]["prepareProvider"].as_bool() == Some(true));
        if prepares {
            self.ask_at(
                doc,
                at,
                "rename",
                "textDocument/prepareRename",
                Value::Null,
                |_| Ask::PrepareRename {
                    doc: doc.clone(),
                    idx: at,
                    again: true,
                },
            );
        } else if let Some((start, _, name)) = self
            .tab(doc)
            .and_then(|t| crate::codekeys::word_at(&t.text, at))
        {
            self.lsp.rename = Some(super::Rename {
                doc: doc.clone(),
                start,
                old: name.clone(),
                name,
                focus: true,
                places: None,
            });
        }
    }

    /// Enter in the rename box.
    pub fn finish_rename(&mut self, r: super::Rename) {
        if r.name.trim().is_empty() || r.name == r.old {
            return;
        }
        if let Some(places) = r.places {
            let edits: Vec<text::Edit> = places
                .iter()
                .map(|(s, e)| text::Edit {
                    start: *s,
                    end: *e,
                    text: r.name.clone(),
                })
                .collect();
            self.status = format!("Changed {} places", edits.len());
            self.edit_doc(&r.doc, &edits);
            return;
        }
        let name = r.name.clone();
        self.ask_at(
            &r.doc,
            r.start,
            "rename",
            "textDocument/rename",
            json!({"newName": r.name}),
            |_| Ask::Rename { name },
        );
    }

    fn format(&mut self, doc: &Doc, sel: Option<super::Span>) {
        let (feature, method) = if sel.is_some() {
            ("documentRangeFormatting", "textDocument/rangeFormatting")
        } else {
            ("documentFormatting", "textDocument/formatting")
        };
        let Some(text) = self.tab(doc).map(|t| t.text.clone()) else {
            return;
        };
        let (width, spaces) = text::indentation(&text);
        let mut extra = json!({"options": {"tabSize": width, "insertSpaces": spaces, "trimTrailingWhitespace": true, "insertFinalNewline": true}});
        if let Some((a, b)) = sel {
            extra["range"] = json!({"start": text::pos(&text, a), "end": text::pos(&text, b)});
        }
        let ask = Ask::Format {
            doc: doc.clone(),
            text,
        };
        self.ask_at(doc, 0, feature, method, extra, |_| ask);
    }

    /// Asks every server of the file: linters and type checkers offer different fixes.
    fn ask_actions(&mut self, doc: &Doc, (a, b): (usize, usize), only: Option<&str>) {
        let keys: Vec<Key> = self
            .keys(doc)
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| {
                self.lsp
                    .clients
                    .get(k)
                    .is_some_and(|c| c.ready && super::offers(&c.caps, "codeAction"))
            })
            .collect();
        self.lsp_sync(true);
        let (Some(path), Some(text)) = (self.doc_file(doc), self.tab(doc).map(|t| t.text.clone()))
        else {
            return;
        };
        let range = json!({"start": text::pos(&text, a), "end": text::pos(&text, b)});
        let (from, to) = (text::to_lsp(&text, a), text::to_lsp(&text, b));
        self.lsp.picker = Some(Picker {
            title: ACTIONS,
            query: String::new(),
            selected: 0,
            entries: vec![],
            live: false,
            asked: String::new(),
            waiting: true,
        });
        for key in keys {
            let here: Vec<Value> = self
                .lsp
                .diags
                .get(&path)
                .and_then(|d| d.get(key.0))
                .into_iter()
                .flat_map(|d| d.iter())
                .filter(|d| d.start <= to && from <= d.end)
                .map(|d| d.raw.clone())
                .collect();
            let mut context = json!({"diagnostics": here, "triggerKind": 1});
            if let Some(o) = only {
                context["only"] = json!([o]);
            }
            let params = json!({"textDocument": {"uri": text::uri(&path)}, "range": range, "context": context});
            if let Some(c) = self.lsp.clients.get_mut(&key) {
                c.request(
                    "textDocument/codeAction",
                    params,
                    Ask::Actions { key: key.clone() },
                );
            }
        }
    }

    fn step_problem(&mut self, doc: &Doc, at: usize, next: bool) {
        let (Some(path), Some(tab)) = (self.doc_file(doc), self.tab(doc)) else {
            return;
        };
        let here = text::to_lsp(&tab.text, at);
        let mut all: Vec<(super::Span, String)> = self
            .lsp
            .diags
            .get(&path)
            .into_iter()
            .flat_map(|m| m.values())
            .flat_map(|d| d.iter())
            .filter(|d| d.severity <= 3)
            .map(|d| (d.start, d.message.clone()))
            .collect();
        all.sort_by_key(|d| d.0);
        let found = if next {
            all.iter().find(|d| d.0 > here).or(all.first())
        } else {
            all.iter().rev().find(|d| d.0 < here).or(all.last())
        };
        match found.cloned() {
            Some((s, message)) => {
                self.lsp.jump = Some((doc.clone(), s, s));
                self.status = message.lines().next().unwrap_or_default().to_string();
            }
            None => self.status = "No problems in this file".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_unique_and_exact() {
        let mut seen = Vec::new();
        for s in COMMANDS {
            if let Some(k) = s.shortcut {
                assert!(!seen.contains(&k), "{} is taken twice", s.keys());
                seen.push(k);
            }
        }
        let mut i = egui::InputState::default();
        let modifiers = Modifiers::SHIFT;
        i.events.push(egui::Event::Key {
            key: K::F12,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        assert!(!take(&mut i, NONE, K::F12));
        assert!(take(&mut i, SHIFT, K::F12));
        assert_eq!(
            find(Cmd::FindReferences).map(Spec::keys).as_deref(),
            Some("Shift+Alt+F12")
        );
    }
}
