//! Changes that servers ask for: in open documents, in other files, and moving files.
use super::{Ask, Key, text};
use crate::app::{Doc, Gui, Request};
use crate::completion::editor_id;
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

/// A change that also touches files which are not open: shown before it happens.
pub struct Plan {
    pub label: String,
    pub places: usize,
    /// Document, old text, new text.
    pub changes: Vec<(Doc, String, String)>,
}

impl Gui {
    /// Applies edits to an open document and keeps the caret on its text.
    pub fn edit_doc(&mut self, doc: &Doc, edits: &[text::Edit]) {
        let ctx = self.context().clone();
        let id = editor_id(doc);
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        let Some(tab) = self.tab_mut(doc) else { return };
        let caret = state
            .cursor
            .char_range()
            .map_or(tab.cursor.unwrap_or(0), |r| usize::from(r.primary.index));
        let Some((new, at)) = text::apply(&tab.text, edits, caret) else {
            self.status = "Error: the server sent overlapping changes".into();
            return;
        };
        if new == tab.text {
            return;
        }
        tab.text = new;
        tab.cursor = Some(at);
        tab.edited = Instant::now();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(at))));
        state.store(&ctx, id);
        ctx.request_repaint();
    }

    /// Edits computed for `before`, applied after more was typed: only if everything up to them is unchanged.
    pub(super) fn late_edits(&mut self, doc: &Doc, before: &str, list: &Value) {
        let edits = text::edits(before, list);
        let Some(tab) = self.tab(doc) else { return };
        let same = before
            .chars()
            .zip(tab.text.chars())
            .take_while(|(a, b)| a == b)
            .count();
        if !edits.is_empty() && edits.iter().all(|e| e.end <= same) {
            self.edit_doc(doc, &edits);
        }
    }

    /// Applies a workspace edit completely or not at all. Returns how many places it changes.
    /// With `ask`, changes in files that are not open wait for a confirmation (`lsp.plan`).
    pub(super) fn apply_workspace_edit(
        &mut self,
        edit: &Value,
        label: &str,
        ask: bool,
    ) -> Result<usize, String> {
        let mut files: Vec<(PathBuf, Vec<&Value>)> = Vec::new();
        if let Some(list) = edit["documentChanges"].as_array() {
            for c in list {
                if c["kind"].is_string() {
                    return Err(
                        "this change would create, rename or delete files, which isn't supported"
                            .into(),
                    );
                }
                let path = c["textDocument"]["uri"]
                    .as_str()
                    .and_then(text::path)
                    .ok_or("the change is outside the file system")?;
                files.push((path, vec![&c["edits"]]));
            }
        } else {
            for (uri, edits) in edit["changes"].as_object().into_iter().flatten() {
                files.push((
                    text::path(uri).ok_or("the change is outside the file system")?,
                    vec![edits],
                ));
            }
        }
        // The same file may be listed more than once.
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                a.1.append(&mut b.1);
            }
            same
        });
        let mut places = 0;
        let mut changes = Vec::new();
        let mut closed = false;
        for (path, lists) in files {
            let doc = self.doc_for(&path);
            if !matches!(doc, Doc::File { .. }) {
                return Err(format!("{} is outside your repositories", path.display()));
            }
            let old = self
                .current_text(&path)
                .ok_or_else(|| format!("{} can't be read", path.display()))?;
            let edits: Vec<text::Edit> = lists
                .into_iter()
                .flat_map(|l| text::edits(&old, l))
                .collect();
            let (new, _) =
                text::apply(&old, &edits, 0).ok_or("the server sent overlapping changes")?;
            places += edits.len();
            if new != old {
                closed |= self.tab(&doc).is_none_or(|t| !t.loaded);
                changes.push((doc, old, new));
            }
        }
        let plan = Plan {
            label: label.to_string(),
            places,
            changes,
        };
        if ask && closed {
            self.lsp.plan = Some(plan);
        } else {
            self.perform_plan(plan);
        }
        Ok(places)
    }

    pub fn perform_plan(&mut self, plan: Plan) {
        for (doc, old, _) in &plan.changes {
            if self
                .doc_file(doc)
                .and_then(|p| self.current_text(&p))
                .as_ref()
                != Some(old)
            {
                self.status = format!(
                    "Error: {} changed in the meantime. Nothing was changed.",
                    doc.title()
                );
                return;
            }
        }
        for (doc, _, new) in &plan.changes {
            self.put_text(doc, new);
        }
        self.lsp.undo = plan.changes;
    }

    /// New text for a file: into the open tab, or straight to disk.
    fn put_text(&mut self, doc: &Doc, new: &str) {
        if let Some(old) = self.tab(doc).filter(|t| t.loaded).map(|t| t.text.clone()) {
            // One edit for the differing middle keeps the caret where it was.
            let head = old
                .chars()
                .zip(new.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let (n_old, n_new) = (old.chars().count(), new.chars().count());
            let tail = old
                .chars()
                .rev()
                .zip(new.chars().rev())
                .take(n_old.min(n_new) - head)
                .take_while(|(a, b)| a == b)
                .count();
            let text = new.chars().skip(head).take(n_new - tail - head).collect();
            self.edit_doc(
                doc,
                &[text::Edit {
                    start: head,
                    end: n_old - tail,
                    text,
                }],
            );
        } else if let Doc::File { repo, path } = doc {
            self.send(
                Request::FileOp(None),
                "file.write",
                json!({"repo": repo, "path": path, "text": new}),
            );
        }
    }

    /// Takes back the last change that went through several files.
    pub fn undo_plan(&mut self) {
        let changes = std::mem::take(&mut self.lsp.undo);
        if changes.is_empty() {
            self.status = "Nothing to undo".into();
            return;
        }
        let mut skipped = 0;
        for (doc, old, new) in &changes {
            if self
                .doc_file(doc)
                .and_then(|p| self.current_text(&p))
                .as_ref()
                == Some(new)
            {
                self.put_text(doc, old);
            } else {
                skipped += 1;
            }
        }
        self.status = if skipped == 0 {
            format!("Undone in {} files", changes.len())
        } else {
            format!("{skipped} files changed since and were left alone")
        };
    }

    /// Runs a chosen code action; asks for its details first if the server left them out.
    pub(super) fn run_action(&mut self, key: &Key, action: &Value) {
        let Some(c) = self.lsp.clients.get_mut(key) else {
            return;
        };
        let lazy = action["edit"].is_null()
            && action["command"].is_null()
            && c.caps["codeActionProvider"]["resolveProvider"].as_bool() == Some(true);
        if lazy {
            c.request(
                "codeAction/resolve",
                action.clone(),
                Ask::ResolveAction { key: key.clone() },
            );
        } else {
            self.perform_action(key, action);
        }
    }

    pub(super) fn perform_action(&mut self, key: &Key, action: &Value) {
        let title = action["title"].as_str().unwrap_or("Change").to_string();
        if action["edit"].is_object() {
            match self.apply_workspace_edit(&action["edit"], &title, true) {
                Ok(_) => self.status = title,
                Err(e) => {
                    self.status = format!("Error: {e}");
                    return;
                }
            }
        }
        // `command` is a command object, or its name when the action itself is a plain command.
        let (name, args) = match &action["command"] {
            Value::String(n) => (n.clone(), action["arguments"].clone()),
            Value::Object(_) => (
                action["command"]["command"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                action["command"]["arguments"].clone(),
            ),
            _ => return,
        };
        let Some(c) = self.lsp.clients.get_mut(key) else {
            return;
        };
        if c.commands().contains(&name.as_str()) {
            c.request(
                "workspace/executeCommand",
                json!({"command": name, "arguments": args}),
                Ask::Ignored,
            );
        }
    }

    // ---- files -----------------------------------------------------------------

    /// Renames or moves a repository file. Servers that know how update the imports first.
    pub fn rename_file(&mut self, from: Doc, new_path: String) {
        let Doc::File { repo, path } = &from else {
            return;
        };
        let new_path = new_path.trim().trim_matches('/').to_string();
        if new_path.is_empty() || new_path == *path {
            return;
        }
        let to = Doc::File {
            repo: repo.clone(),
            path: new_path,
        };
        let (Some(a), Some(b)) = (self.doc_file(&from), self.doc_file(&to)) else {
            return;
        };
        let key = self.keys(&from).into_iter().map(|(k, _)| k).find(|k| {
            self.lsp.clients.get(k).is_some_and(|c| {
                c.ready && c.caps["workspace"]["fileOperations"]["willRename"].is_object()
            })
        });
        match key {
            Some(key) => {
                self.lsp_sync(true);
                if let Some(c) = self.lsp.clients.get_mut(&key) {
                    c.request(
                        "workspace/willRenameFiles",
                        json!({"files": [{"oldUri": text::uri(&a), "newUri": text::uri(&b)}]}),
                        Ask::WillRename { from, to },
                    );
                }
            }
            None => self.move_file(from, to),
        }
    }

    pub(super) fn move_file(&mut self, from: Doc, to: Doc) {
        let (Doc::File { repo, path }, Doc::File { path: new, .. }) = (&from, &to) else {
            return;
        };
        // The renamed file keeps its unsaved text: save first, the backend works in order.
        for doc in self.docs_below(repo, path) {
            if let Some(i) = self.tabs.iter().position(|t| t.doc == doc) {
                self.save(i);
            }
        }
        let params = json!({"repo": repo, "path": path, "new": new});
        self.send(
            Request::FileOp(Some((from.clone(), to.clone()))),
            "file.rename",
            params,
        );
    }

    /// After the backend moved a file: tabs follow, servers are told.
    pub fn file_moved(&mut self, from: &Doc, to: &Doc) {
        let (a, b) = (self.doc_file(from), self.doc_file(to));
        let (Doc::File { repo, path }, Doc::File { path: new, .. }) = (from, to) else {
            return;
        };
        // A moved folder takes its open files along.
        for old in self.docs_below(repo, path) {
            let Doc::File { path: p, .. } = &old else {
                continue;
            };
            let doc = Doc::File {
                repo: repo.clone(),
                path: format!("{new}{}", &p[path.len()..]),
            };
            for t in self.tabs.iter_mut().filter(|t| t.doc == old) {
                t.doc = doc.clone();
            }
            for d in self
                .groups
                .iter_mut()
                .flat_map(|g| &mut g.docs)
                .filter(|d| **d == old)
            {
                *d = doc.clone();
            }
        }
        if let (Some(a), Some(b)) = (a, b) {
            // Some servers (TypeScript) update imports only after the move, with `workspace/applyEdit`.
            self.lsp_sync(true);
            for c in self.lsp.clients.values().filter(|c| {
                c.ready
                    && a.starts_with(&c.root)
                    && c.caps["workspace"]["fileOperations"]["didRename"].is_object()
            }) {
                c.notify(
                    "workspace/didRenameFiles",
                    json!({"files": [{"oldUri": text::uri(&a), "newUri": text::uri(&b)}]}),
                );
            }
            self.files_changed(&[(a, 3), (b, 1)]);
        }
    }
}
