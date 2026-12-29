//! Optional comments above cited code ("# Cited in [[Home/Prices]]"), kept up to date by the backend.
//! The backend only plans; nothing is written while an open tab differs from what the plan saw.
use crate::app::{Doc, Gui, Request};
use crate::lsp::text::Edit;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const MARK: &str = "Cited in [[";
/// Pause after typing, so half-written citations leave no traces.
const PAUSE: Duration = Duration::from_millis(2500);

/// The note link around a char of a citation comment: chars from, to, name.
pub fn link_at(text: &str, at: usize) -> Option<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let first = chars[..at.min(chars.len())]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let last = chars[at.min(chars.len())..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| at + i);
    let line: String = chars[first..last].iter().collect();
    let lead = line.trim_start();
    if !["#", "//", "--", "/*", "<!--"].iter().any(|m| {
        lead.strip_prefix(m)
            .is_some_and(|r| r.trim_start().starts_with(MARK))
    }) {
        return None;
    }
    let mut from = 0;
    while let Some(open) = line[from..].find("[[").map(|i| from + i + 2) {
        let close = open + line[open..].find("]]")?;
        let (s, e) = (
            first + line[..open].chars().count(),
            first + line[..close].chars().count(),
        );
        if (s..=e).contains(&at) {
            return Some((s, e, line[open..close].to_string()));
        }
        from = close + 2;
    }
    None
}

/// All note links in citation comments: chars from, to.
pub fn links(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (b, _) in text.match_indices(MARK) {
        let mut at = text[..b].chars().count() + MARK.chars().count();
        while let Some((s, e, _)) = link_at(text, at).filter(|l| l.1 >= at) {
            out.push((s, e));
            // "]], [[" lies between two links.
            at = e + 6;
        }
    }
    out
}

/// Whole-line edits from `old` to `new`, so the caret stays on its text.
pub fn line_edits(old: &str, new: &str) -> Vec<Edit> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    let mut out = Vec::new();
    let (mut j, mut pos) = (0, 0);
    let same = a.len() == b.len() && !old.contains(MARK) && !new.contains(MARK);
    for (i, line) in a.iter().enumerate() {
        let len = line.chars().count();
        while !same
            && b.get(j).is_some_and(|l| l != line && l.contains(MARK))
            && !line.contains(MARK)
        {
            out.push(Edit {
                start: pos,
                end: pos,
                text: format!("{}\n", b[j]),
            });
            j += 1;
        }
        if b.get(j) == Some(line) {
            j += 1;
        } else if same {
            out.push(Edit {
                start: pos,
                end: pos + len,
                text: b[i].to_string(),
            });
            j += 1;
        } else if line.contains(MARK) && i + 1 < a.len() {
            out.push(Edit {
                start: pos,
                end: pos + len + 1,
                text: String::new(),
            });
        } else {
            return vec![Edit {
                start: 0,
                end: old.chars().count(),
                text: new.to_string(),
            }];
        }
        pos += len + 1;
    }
    if j != b.len() {
        return vec![Edit {
            start: 0,
            end: old.chars().count(),
            text: new.to_string(),
        }];
    }
    out
}

/// Documents of a plan with their text before and after.
fn docs(plan: &Value) -> Vec<(Doc, &str, &str)> {
    let list = |k: &str| plan[k].as_array().map(Vec::as_slice).unwrap_or_default();
    let s = |v: &'_ Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let files = list("files").iter().map(|f| {
        (
            Doc::File {
                repo: s(f, "repo"),
                path: s(f, "path"),
            },
            f,
        )
    });
    let notes = list("notes").iter().map(|n| (Doc::Note(s(n, "name")), n));
    files
        .chain(notes)
        .map(|(d, v)| {
            (
                d,
                v["old"].as_str().unwrap_or_default(),
                v["new"].as_str().unwrap_or_default(),
            )
        })
        .collect()
}

impl Gui {
    pub fn cite_comments(&self) -> bool {
        self.config.cite_comments.contains(&self.vault)
    }

    pub fn toggle_cite_comments(&mut self) {
        let on = !self.cite_comments();
        if on {
            self.config.cite_comments.insert(self.vault.clone());
        } else {
            self.config.cite_comments.remove(&self.vault);
        }
        self.status = if on {
            "Cited code gets a comment with links to its notes"
        } else {
            "Comments above cited code are removed"
        }
        .into();
        self.save_config();
        self.comments_due = Some(Instant::now());
    }

    pub fn comments_later(&mut self) {
        if self.cite_comments() {
            self.comments_due = Some(Instant::now() + PAUSE);
        }
    }

    /// Notes are saved, nothing is on its way that could bring older text.
    fn comments_ready(&self) -> bool {
        self.tabs.iter().all(|t| {
            !matches!(t.doc, Doc::Note(_)) || (t.loaded && !t.dirty() && t.edited.elapsed() > PAUSE)
        }) && !self.waiting(|r| {
            matches!(
                r,
                Request::Save(..)
                    | Request::Load(_)
                    | Request::Action
                    | Request::FileOp(_)
                    | Request::CiteWrite(_)
            )
        })
    }

    pub fn comments_tick(&mut self) {
        if self.comments_due.is_none_or(|t| t > Instant::now())
            || self.backend_down
            || self.waiting(|r| matches!(r, Request::CitePlan))
            || !self.comments_ready()
        {
            return;
        }
        self.comments_due = None;
        let skip: Vec<Value> = self
            .tabs
            .iter()
            .filter(|t| t.dirty())
            .filter_map(|t| {
                if let Doc::File { repo, path } = &t.doc {
                    Some(json!([repo, path]))
                } else {
                    None
                }
            })
            .collect();
        self.send(
            Request::CitePlan,
            "cite.comments",
            json!({"on": self.cite_comments(), "skip": skip}),
        );
    }

    pub fn comments_planned(&mut self, plan: &Value) {
        if plan["dirty"].as_bool() != Some(true) {
            return;
        }
        let changes = docs(plan);
        let current = changes.iter().all(|(d, old, _)| {
            self.tab(d)
                .is_none_or(|t| t.loaded && t.text == *old && t.saved == *old)
        });
        if !current || self.comments_due.is_some() || !self.comments_ready() {
            // Something was edited meanwhile: plan again.
            self.comments_due = Some(Instant::now() + PAUSE);
            return;
        }
        for (doc, old, new) in &changes {
            self.edit_doc(doc, &line_edits(old, new));
            if let Some(t) = self.tab_mut(doc) {
                t.text = new.to_string();
                t.saved = new.to_string();
            }
        }
        let params =
            json!({"files": plan["files"], "notes": plan["notes"], "record": plan["record"]});
        self.send(
            Request::CiteWrite(plan.clone()),
            "cite.comments_write",
            params,
        );
    }

    pub fn comments_written(&mut self, plan: &Value) {
        for (doc, _, _) in docs(plan) {
            self.blame_asked.remove(&doc.key());
            self.lsp_saved(&doc);
        }
        self.symbols.clear();
        self.refresh_tree();
        self.reload_tabs();
    }

    /// The files changed on disk in between: show what is really there.
    pub fn comments_failed(&mut self, plan: &Value) {
        for (doc, old, new) in docs(plan) {
            if let Some(t) = self.tab_mut(&doc).filter(|t| t.saved == new) {
                if t.text == new {
                    t.text = old.to_string();
                }
                t.saved = old.to_string();
            }
        }
        self.reload_tabs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_in_comments_only() {
        let t = "x = 1\n  # Cited in [[Home/Ä b]], [[Zwei]]\ns = \"Cited in [[Nein]]\"\n";
        let at = |s: &str| t[..t.find(s).expect("in text")].chars().count();
        let (s, e, name) = link_at(t, at("b]]")).expect("link");
        assert_eq!(
            (name.as_str(), s, e),
            ("Home/Ä b", at("Home"), at("]], [["))
        );
        assert_eq!(
            link_at(t, at("wei]]")).map(|l| l.2).as_deref(),
            Some("Zwei")
        );
        assert!(link_at(t, at("Cited in [[Home")).is_none());
        assert!(link_at(t, at("Nein")).is_none());
        assert!(link_at("", 0).is_none());
        assert_eq!(
            links(t),
            [(at("Home"), at("]], [[")), (at("Zwei"), at("Zwei") + 4)]
        );
    }

    #[test]
    fn edits_keep_the_caret_on_its_line() {
        let check = |old: &str, new: &str, caret: &str| {
            let at = old[..old.find(caret).expect("caret")].chars().count();
            let (got, moved) =
                crate::lsp::text::apply(old, &line_edits(old, new), at).expect("no overlap");
            assert_eq!(got, new);
            assert!(
                new.chars()
                    .skip(moved)
                    .collect::<String>()
                    .starts_with(caret),
                "{moved}"
            );
        };
        let one = "a\n# Cited in [[N]]\nb\nc\n";
        check("a\nb\nc\n", one, "c");
        check(one, "a\nb\nc\n", "b");
        check(one, "# Cited in [[N]]\na\n# Cited in [[M]]\nb\nc\n", "c");
        check("![[r:a#L9-L9]]\nText\n", "![[r:a#L10-L10]]\nText\n", "Text");
    }
}
