//! Code completion and parameter hints.
use super::{Ask, Key, Signature, markup, text};
use crate::app::{Doc, Gui};
use crate::completion::editor_id;
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
};
use serde_json::{Value, json};
use std::time::Instant;

pub struct Item {
    pub label: String,
    pub detail: String,
    pub kind: u64,
    filter: String,
    sort: String,
    raw: Value,
    pub docs: Option<String>,
    resolving: bool,
}

pub struct Completion {
    pub doc: Doc,
    key: Key,
    /// First char of the word being completed.
    pub start: usize,
    /// Caret when the server was asked; ranges in the answer end there.
    asked_at: usize,
    pub items: Vec<Item>,
    /// Matching items, best first.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub scroll: bool,
    incomplete: bool,
    pub serial: u64,
}

/// Lower is better; `None` if the letters don't occur in order.
fn score(candidate: &str, typed: &str) -> Option<u32> {
    if typed.is_empty() {
        return Some(0);
    }
    if candidate.starts_with(typed) {
        return Some(0);
    }
    let (c, t) = (candidate.to_lowercase(), typed.to_lowercase());
    if c.starts_with(&t) {
        return Some(1);
    }
    let mut chars = candidate.char_indices().peekable();
    let mut total = 10;
    let mut last: Option<usize> = None;
    let mut before = ' ';
    for want in t.chars() {
        loop {
            let (i, ch) = chars.next()?;
            let boundary =
                !before.is_alphanumeric() || (ch.is_uppercase() && before.is_lowercase());
            before = ch;
            if ch.to_lowercase().next() == Some(want) {
                total += match last {
                    Some(l) if l + 1 == i => 0,
                    _ if boundary => 1,
                    _ => 5,
                };
                last = Some(i);
                break;
            }
        }
    }
    Some(total)
}

impl Completion {
    pub fn filter(&mut self, typed: &str) {
        let mut hits: Vec<(u32, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| score(&it.filter, typed).map(|s| (s, i)))
            .collect();
        hits.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| self.items[a.1].sort.cmp(&self.items[b.1].sort))
        });
        self.shown = hits.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
        self.scroll = true;
    }

    pub(super) fn resolved(&mut self, item: usize, result: &Value) {
        if let Some(it) = self.items.get_mut(item) {
            it.docs = Some(markup(&result["documentation"]));
            if let Some(d) = result["detail"].as_str() {
                it.detail = d.to_string();
            }
            it.raw = result.clone();
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// UTF-16 offset → char offset (labels may contain line breaks).
fn units_to_chars(text: &str, units: usize) -> usize {
    let mut n = 0;
    text.chars()
        .take_while(|c| {
            let go = n < units;
            n += c.len_utf16();
            go
        })
        .count()
}

fn word_start(text: &str, caret: usize) -> usize {
    let head: Vec<char> = text.chars().take(caret).collect();
    caret - head.iter().rev().take_while(|c| is_word(**c)).count()
}

impl Gui {
    pub fn ask_completion(&mut self, doc: &Doc, caret: usize, trigger: Option<char>) {
        let context = match trigger {
            Some(c) => json!({"context": {"triggerKind": 2, "triggerCharacter": c.to_string()}}),
            None => json!({"context": {"triggerKind": 1}}),
        };
        self.ask_at(
            doc,
            caret,
            "completion",
            "textDocument/completion",
            context,
            |_| Ask::Completion {
                doc: doc.clone(),
                idx: caret,
            },
        );
    }

    /// After every change of the text: open, narrow or close suggestions and parameter hints.
    pub fn code_typed(&mut self, doc: &Doc, caret: usize, all: &str) {
        let typed = all.chars().last();
        let Some(tab) = self.tab(doc) else { return };
        let start = word_start(&tab.text, caret);
        let word: String = tab.text.chars().skip(start).take(caret - start).collect();
        let trigger = |me: &Gui, feature: &str, list: &str| -> bool {
            // Fast typing delivers several characters at once. For suggestions only the last one counts.
            let relevant: String = if feature == "completion" {
                typed.into_iter().collect()
            } else {
                all.to_string()
            };
            !relevant.is_empty()
                && me
                    .client_for(doc, feature)
                    .and_then(|k| me.lsp.clients.get(&k))
                    .is_some_and(|c| {
                        c.caps[format!("{feature}Provider")][list]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .any(|t| relevant.contains(t))
                    })
        };
        let mut open = self
            .lsp
            .completion
            .as_ref()
            .is_some_and(|c| c.doc == *doc && c.start == start);
        if !open {
            self.lsp.completion = None;
        }
        if open && let Some(c) = &mut self.lsp.completion {
            c.filter(&word);
            if c.incomplete || (c.shown.is_empty() && typed.is_some()) {
                open = false;
            }
        }
        if !open {
            if trigger(self, "completion", "triggerCharacters") {
                self.ask_completion(doc, caret, typed);
            } else if typed.is_some_and(is_word) && !word.starts_with(|c: char| c.is_ascii_digit())
            {
                self.ask_completion(doc, caret, None);
            } else if self
                .lsp
                .completion
                .as_ref()
                .is_some_and(|c| c.shown.is_empty())
            {
                self.lsp.completion = None;
            }
        }
        if trigger(self, "signatureHelp", "triggerCharacters")
            || trigger(self, "signatureHelp", "retriggerCharacters")
            || self.lsp.signature.as_ref().is_some_and(|s| s.doc == *doc)
        {
            self.ask_signature(doc, caret);
        }
    }

    pub fn ask_signature(&mut self, doc: &Doc, caret: usize) {
        self.ask_at(
            doc,
            caret,
            "signatureHelp",
            "textDocument/signatureHelp",
            Value::Null,
            |_| Ask::Signature { doc: doc.clone() },
        );
    }

    pub(super) fn completion_answer(&mut self, key: &Key, doc: Doc, idx: usize, result: &Value) {
        let list = if result.is_array() {
            result
        } else {
            &result["items"]
        };
        let defaults = &result["itemDefaults"];
        let Some(tab) = self.tab(&doc) else { return };
        let Some(caret) = tab.cursor else { return };
        let start = word_start(&tab.text, idx);
        // The caret left the word while the server was thinking.
        if caret < idx
            || word_start(&tab.text, caret) != start
            || !self.context().memory(|m| m.has_focus(editor_id(&doc)))
        {
            return;
        }
        let word: String = tab.text.chars().skip(start).take(caret - start).collect();
        let items: Vec<Item> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let label = v["label"].as_str()?.to_string();
                let mut raw = v.clone();
                for k in ["data", "insertTextFormat"] {
                    if raw[k].is_null() && !defaults[k].is_null() {
                        raw[k] = defaults[k].clone();
                    }
                }
                let docs = markup(&v["documentation"]);
                Some(Item {
                    detail: v["detail"]
                        .as_str()
                        .or_else(|| v["labelDetails"]["description"].as_str())
                        .unwrap_or_default()
                        .to_string(),
                    kind: v["kind"].as_u64().unwrap_or(1),
                    filter: v["filterText"]
                        .as_str()
                        .unwrap_or(&label)
                        .trim_start_matches(['.', ' ', '•'])
                        .to_string(),
                    sort: v["sortText"].as_str().unwrap_or(&label).to_string(),
                    docs: (!docs.is_empty()).then_some(docs),
                    resolving: false,
                    label,
                    raw,
                })
            })
            .collect();
        self.lsp.serial += 1;
        let mut c = Completion {
            doc,
            key: key.clone(),
            start,
            asked_at: idx,
            items,
            shown: vec![],
            selected: 0,
            scroll: true,
            incomplete: result["isIncomplete"].as_bool().unwrap_or(false),
            serial: self.lsp.serial,
        };
        c.filter(&word);
        // Nothing left to suggest: the word is already complete.
        let done = c.shown.is_empty() || (c.shown.len() == 1 && c.items[c.shown[0]].label == word);
        self.lsp.completion = (!done).then_some(c);
    }

    /// Fetches the documentation of the selected suggestion.
    pub fn resolve_selected(&mut self) {
        let Some(comp) = &mut self.lsp.completion else {
            return;
        };
        let Some(&i) = comp.shown.get(comp.selected) else {
            return;
        };
        let Some(client) = self.lsp.clients.get_mut(&comp.key) else {
            return;
        };
        let it = &mut comp.items[i];
        if it.docs.is_some()
            || it.resolving
            || client.caps["completionProvider"]["resolveProvider"].as_bool() != Some(true)
        {
            return;
        }
        it.resolving = true;
        client.request(
            "completionItem/resolve",
            it.raw.clone(),
            Ask::Resolve {
                doc: comp.doc.clone(),
                item: i,
                serial: comp.serial,
            },
        );
    }

    /// Inserts the selected suggestion.
    pub fn accept_code(&mut self, selected: usize) {
        let ctx = self.context().clone();
        let Some(comp) = self.lsp.completion.take() else {
            return;
        };
        let Some(item) = comp.shown.get(selected).and_then(|i| comp.items.get(*i)) else {
            return;
        };
        let id = editor_id(&comp.doc);
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        let Some(tab) = self.tab(&comp.doc) else {
            return;
        };
        let before = tab.text.clone();
        let caret = state
            .cursor
            .char_range()
            .map_or(comp.asked_at, |r| usize::from(r.primary.index));
        let main = &item.raw["textEdit"];
        let (mut start, mut end) = (comp.start, caret);
        let mut insert = item.raw["insertText"]
            .as_str()
            .unwrap_or(&item.label)
            .to_string();
        if main.is_object() {
            // `insert` ranges leave the rest of the word alone; ranges grow with what was typed since.
            let r = if main["insert"].is_object() {
                &main["insert"]
            } else {
                &main["range"]
            };
            let (s, e) = text::range(&before, r);
            start = s.min(caret);
            end = if e >= comp.asked_at {
                e + (caret - comp.asked_at.min(caret))
            } else {
                e
            };
            insert = main["newText"].as_str().unwrap_or(&insert).to_string();
        }
        let mut stop = None;
        if item.raw["insertTextFormat"].as_u64() == Some(2) {
            let (t, s) = text::snippet(&insert);
            insert = t;
            stop = s;
        }
        // Following lines keep the indentation of the current one.
        let line: String = {
            let chars: Vec<char> = before.chars().take(start).collect();
            chars
                .iter()
                .rev()
                .take_while(|c| **c != '\n')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect()
        };
        let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        if insert.contains('\n') && !indent.is_empty() {
            let shift = |p: usize, t: &str| {
                p + t.chars().take(p).filter(|c| *c == '\n').count() * indent.chars().count()
            };
            stop = stop.map(|(a, b)| (shift(a, &insert), shift(b, &insert)));
            insert = insert.replace('\n', &format!("\n{indent}"));
        }
        let extra = text::edits(&before, &item.raw["additionalTextEdits"]);
        let len = insert.chars().count();
        let main_edit = text::Edit {
            start,
            end: end.max(start),
            text: insert,
        };
        // Imports above move the insertion down.
        let moved: i64 = extra
            .iter()
            .filter(|e| e.end <= start)
            .map(|e| e.text.chars().count() as i64 - (e.end - e.start) as i64)
            .sum();
        let mut all = extra.clone();
        all.push(main_edit);
        let Some((new, _)) = text::apply(&before, &all, 0) else {
            return;
        };
        let base = (start as i64 + moved).max(0) as usize;
        let (a, b) = stop.map_or((base + len, base + len), |(a, b)| (base + a, base + b));
        let doc = comp.doc.clone();
        if let Some(tab) = self.tab_mut(&doc) {
            tab.text = new;
            tab.cursor = Some(b);
            tab.edited = Instant::now();
        }
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
        state.store(&ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        // Imports that the server only computes on demand.
        if extra.is_empty()
            && item.docs.is_none()
            && let Some(c) = self.lsp.clients.get_mut(&comp.key)
            && c.caps["completionProvider"]["resolveProvider"].as_bool() == Some(true)
        {
            c.request(
                "completionItem/resolve",
                item.raw.clone(),
                Ask::ResolveInsert {
                    doc: doc.clone(),
                    text: before,
                },
            );
        }
        // A call was inserted: show its parameters right away.
        let opened = self
            .tab(&doc)
            .is_some_and(|t| b > 0 && t.text.chars().nth(b - 1) == Some('('));
        if opened {
            self.ask_signature(&doc, b);
        }
    }

    pub(super) fn signature_answer(&mut self, doc: Doc, result: &Value) {
        let list = result["signatures"].as_array().cloned().unwrap_or_default();
        let n = result["activeSignature"].as_u64().unwrap_or(0) as usize;
        let (Some(s), Some(tab)) = (list.get(n).or(list.first()), self.tab(&doc)) else {
            self.lsp.signature = None;
            return;
        };
        let label = s["label"].as_str().unwrap_or_default().to_string();
        let active = s["activeParameter"]
            .as_u64()
            .or(result["activeParameter"].as_u64())
            .unwrap_or(0) as usize;
        let param = &s["parameters"][active];
        let range = match &param["label"] {
            Value::Array(a) => {
                let at = |i: usize| {
                    units_to_chars(
                        &label,
                        a.get(i).and_then(Value::as_u64).unwrap_or(0) as usize,
                    )
                };
                Some((at(0), at(1)))
            }
            Value::String(p) if !p.is_empty() => label.find(p.as_str()).map(|b| {
                (
                    label[..b].chars().count(),
                    label[..b].chars().count() + p.chars().count(),
                )
            }),
            _ => None,
        };
        let line = text::to_lsp(&tab.text, tab.cursor.unwrap_or(0)).0;
        let docs = markup(&param["documentation"]);
        self.lsp.signature = Some(Signature {
            doc,
            active: range,
            docs,
            count: list.len(),
            line,
            label,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_rank_prefix_then_word_starts() {
        assert_eq!(score("print", "pri"), Some(0));
        assert_eq!(score("Print", "pri"), Some(1));
        assert!(score("get_user_name", "gun") < score("begun_x", "gun").map(|s| s + 100));
        assert!(score("getUserName", "gun") < score("grunion", "gun"));
        assert_eq!(score("abc", "xyz"), None);
        assert_eq!(word_start("a.foo_b", 7), 2);
        assert_eq!(word_start("a.", 2), 2);
    }
}
