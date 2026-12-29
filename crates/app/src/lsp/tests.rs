//! The whole app without a window: real backend, real language servers, simulated mouse and keyboard.
//! Needs `PROBOOK_E2E=1`, `XDG_CONFIG_HOME`/`XDG_DATA_HOME` pointing at a scratch folder and the
//! servers installed there: `cargo test -- --ignored --test-threads=1`.
use super::*;
use eframe::egui::{Event, Key as K, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use std::process::Command;

const PY: &str = "from preise import Kunde, rabatt\n\n\ndef summe(k: Kunde) -> float:\n    wert = k.betrag()\n    return rabatt(wert)\n\n\nprint(summe(Kunde(3)))\n";
const PREISE: &str = "class Kunde:\n    \"\"\"Ein Käufer.\"\"\"\n\n    def __init__(self, n: int) -> None:\n        self.n = n\n\n    def betrag(self) -> float:\n        return self.n * 2.0\n\n\nclass Lager:\n    def betrag(self) -> str:\n        return \"rabatt\"\n\n\ndef rabatt(x: float) -> float:\n    return x * 0.9\n";

struct Window {
    ctx: egui::Context,
    gui: Gui,
    time: f64,
    dir: PathBuf,
    /// Every text drawn in the last frame and where.
    drawn: Vec<(String, Pos2)>,
    /// The last text that went to the clipboard.
    copied: String,
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(ok, "git {args:?}");
}

impl Window {
    fn open(name: &str, files: &[(&str, &str)], first: &str) -> Window {
        assert!(
            std::env::var_os("PROBOOK_E2E").is_some()
                && std::env::var_os("XDG_CONFIG_HOME").is_some(),
            "run with a scratch XDG_CONFIG_HOME and PROBOOK_E2E=1"
        );
        let dir = std::env::temp_dir().join(format!("probook-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repositories/r1");
        for (f, text) in files {
            let p = repo.join(f);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            std::fs::write(p, text).expect("write");
        }
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "eins"]);
        let ctx = egui::Context::default();
        let gui = Gui::new(
            &ctx,
            Some(dir.to_string_lossy().into_owned()),
            &format!("file:r1:{first}"),
        )
        .expect("gui");
        let mut w = Window {
            ctx,
            gui,
            time: 0.0,
            dir,
            drawn: vec![],
            copied: String::new(),
        };
        w.gui.screen = crate::app::Screen::Main;
        w.until("the file is loaded", |w| {
            w.gui.repos.len() == 1
                && w.gui
                    .active_doc()
                    .and_then(|d| w.gui.tab(&d).map(|t| t.loaded))
                    == Some(true)
        });
        w
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360.0, 860.0))),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        };
        self.gui.step();
        let gui = &mut self.gui;
        let mut out = self.ctx.run_ui(input, |ui| gui.draw(ui));
        out.textures_delta.clear();
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                self.copied = t.clone();
            }
        }
        fn collect(s: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
            match s {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0))
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        self.drawn.clear();
        out.shapes
            .iter()
            .for_each(|s| collect(&s.shape, &mut self.drawn));
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            assert!(
                Instant::now() < end,
                "timed out waiting until {what}; status: {:?}, errors: {:?}, text: {}",
                self.gui.status,
                self.gui.lsp.errors,
                self.gui
                    .active_doc()
                    .and_then(|d| self.gui.tab(&d))
                    .map_or("", |t| t.text.as_str())
            );
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(15));
        }
        self.frame(vec![]);
    }

    fn pause(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn doc(&self) -> Doc {
        self.gui.active_doc().expect("a document")
    }

    fn text(&self) -> String {
        self.gui.tab(&self.doc()).expect("tab").text.clone()
    }

    /// Char index of the n-th occurrence.
    fn find(&self, what: &str, n: usize) -> usize {
        let t = self.text();
        let b = t
            .match_indices(what)
            .nth(n)
            .unwrap_or_else(|| panic!("{what} #{n} not in {t}"))
            .0;
        t[..b].chars().count()
    }

    fn at(&self, idx: usize) -> Pos2 {
        let r = self.gui.lsp.geom[&self.doc().key()].char_rect(idx);
        pos2(r.left() + 3.0, r.center().y)
    }

    fn click(&mut self, p: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.frame(vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(p),
        ]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button,
            pressed: true,
            modifiers,
        }]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button,
            pressed: false,
            modifiers,
        }]);
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    }

    /// Clicks on a button, menu entry or row by its text.
    fn press(&mut self, label: &str) {
        self.until(&format!("{label:?} is visible"), |w| {
            w.drawn.iter().any(|(t, _)| t == label)
        });
        let p = self
            .drawn
            .iter()
            .rev()
            .find(|(t, _)| t == label)
            .map(|(_, p)| *p)
            .expect("label");
        self.time += 2.0;
        self.click(p, PointerButton::Primary, Modifiers::NONE);
    }

    fn caret(&mut self, idx: usize) {
        // Leave any hover card first: it stays while the pointer is on it.
        self.frame(vec![Event::PointerMoved(pos2(700.0, 5.0))]);
        self.frame(vec![]);
        let p = self.at(idx);
        // Not a double click.
        self.time += 2.0;
        self.click(p, PointerButton::Primary, Modifiers::NONE);
    }

    fn key(&mut self, key: K, modifiers: Modifiers) {
        self.frame(vec![
            Event::ModifiersChanged(modifiers),
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
        ]);
        self.frame(vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
    }

    fn typing(&mut self, text: &str) {
        for ch in text.chars() {
            self.frame(vec![Event::Text(ch.to_string())]);
        }
    }

    fn selected(&self) -> String {
        let (_, sel) = self.gui.caret(&self.doc());
        let (a, b) = sel.unwrap_or_default();
        self.text().chars().skip(a).take(b - a).collect()
    }

    fn trust(&mut self, servers: usize) {
        self.gui.trust_repo("r1");
        self.until("the servers are ready", |w| {
            let d = w.doc();
            let c = w.gui.doc_clients(&d);
            c.len() == servers && c.iter().all(|c| c.ready)
        });
    }

    fn path(&self) -> String {
        match self.doc() {
            Doc::File { path, .. } | Doc::External(path) => path,
            d => panic!("{d:?}"),
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.gui.stop_servers();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
#[ignore = "needs language servers"]
fn nothing_starts_without_trust() {
    let mut w = Window::open(
        "trust",
        &[("main.py", PY), ("preise.py", PREISE)],
        "main.py",
    );
    w.pause(500);
    assert!(w.gui.lsp.clients.is_empty());
    w.key(K::F12, Modifiers::NONE);
    assert_eq!(
        w.gui.toast,
        "Press “Start” above the code to use basedpyright in r1"
    );
}

/// Downloads a server: run it alone, with `PROBOOK_INSTALL=1` and an empty `XDG_DATA_HOME`.
#[test]
#[ignore = "downloads a server"]
fn installs_from_the_banner() {
    if std::env::var_os("PROBOOK_INSTALL").is_none() {
        return;
    }
    let mut w = Window::open(
        "install",
        &[("main.py", PY), ("preise.py", PREISE)],
        "main.py",
    );
    // The standard servers install themselves; starting them stays a decision.
    w.pause(500);
    assert!(!w.gui.lsp.installing.is_empty());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(240);
    while !w.gui.lsp.installing.is_empty() && std::time::Instant::now() < end {
        w.pause(500);
    }
    assert!(w.gui.lsp.errors.is_empty(), "{:?}", w.gui.lsp.errors);
    assert!(
        servers::PREINSTALLED
            .iter()
            .all(|id| servers::by_id(id).is_some_and(|s| servers::find(s).is_some()))
    );
    assert!(w.gui.lsp.clients.is_empty());
    w.press("Start");
    let p = w.at(w.find("betrag", 0) + 1);
    w.pause(4000);
    w.click(p, PointerButton::Primary, Modifiers::COMMAND);
    w.until("the definition opened", |w| w.path() == "preise.py");
}

/// Like `installs_from_the_banner`, for every server that comes through bun.
#[test]
#[ignore = "downloads servers"]
fn bun_servers_install_and_answer() {
    if std::env::var_os("PROBOOK_INSTALL").is_none() {
        return;
    }
    let files = [
        (
            "a.php",
            "<?php\nfunction preis(int $x): int { return $x; }\necho preis(2);\n",
        ),
        ("b.sh", "preis() { echo 1; }\npreis\n"),
        ("c.json", "{\"a\": 1}\n"),
        ("d.css", ".a { color: red; }\n"),
        ("e.html", "<p>hallo</p>\n"),
        ("f.yaml", "a: 1\n"),
        ("Dockerfile", "FROM alpine\n"),
        ("g.ts", "function preis(x: number) { return x }\npreis(2)\n"),
        ("h.py", "def preis(x: int): return x\npreis(2)\n"),
    ];
    let mut w = Window::open("bun", &files, "a.php");
    w.gui.trust_repo("r1");
    for (file, _) in files {
        let (s, _) = servers::for_file(file)[0];
        if servers::find(s).is_none() {
            servers::install(s).unwrap_or_else(|e| panic!("{file}: {e}"));
        }
        w.gui.open(Doc::File {
            repo: "r1".into(),
            path: file.into(),
        });
        w.until(file, |w| {
            let d = w.doc();
            w.gui.doc_clients(&d).first().is_some_and(|c| c.ready)
        });
    }
    // A real answer, not only a handshake.
    for (file, line) in [("a.php", 1), ("b.sh", 0), ("g.ts", 0), ("h.py", 0)] {
        w.gui.open(Doc::File {
            repo: "r1".into(),
            path: file.into(),
        });
        w.pause(1500);
        w.caret(w.find("preis", 1) + 1);
        w.key(K::F12, Modifiers::NONE);
        w.until(file, |w| {
            crate::lsp::text::to_lsp(&w.text(), w.gui.caret(&w.doc()).0).0 == line
        });
    }
}

#[test]
#[ignore = "needs the backend"]
fn comments_above_cited_code() {
    let mut w = Window::open(
        "cited",
        &[("main.py", PY), ("preise.py", PREISE)],
        "preise.py",
    );
    let note = "Preise\n\n![[r1:preise.py::rabatt]]\n\n![[r1:preise.py#L7-L8]]\n";
    w.gui.send(
        crate::app::Request::Action,
        "note.write",
        json!({"name": "Heim/Preise", "text": note}),
    );
    w.pause(500);
    // Off by default.
    assert_eq!(w.text(), PREISE);
    w.caret(w.find("return x", 0));
    w.gui.toggle_cite_comments();
    w.until("the comments are there", |w| {
        w.text().matches("# Cited in [[Heim/Preise]]").count() == 2
    });
    let commented = PREISE
        .replace(
            "    def betrag(self) -> float",
            "    # Cited in [[Heim/Preise]]\n    def betrag(self) -> float",
        )
        .replace("def rabatt", "# Cited in [[Heim/Preise]]\ndef rabatt");
    assert_eq!(w.text(), commented);
    // The caret stayed on its text and the file is saved.
    assert_eq!(w.gui.caret(&w.doc()).0, w.find("return x", 0));
    let (file, on_disk) = (
        w.dir.join("repositories/r1/preise.py"),
        w.dir.join("notes/Heim/Preise.md"),
    );
    w.until("both files are written", |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t == commented)
            && std::fs::read_to_string(&on_disk).is_ok_and(|t| t.contains("#L8-L9"))
    });
    // Ctrl+click on the link opens the note.
    let p = w.at(w.find("Heim/Preise", 1) + 4);
    w.click(p, PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(w.doc(), Doc::Note("Heim/Preise".into()));
    w.until("the note is loaded", |w| {
        w.gui.tab(&w.doc()).is_some_and(|t| t.loaded)
    });
    // A new citation in the open note, with unsaved code meanwhile: the code is left alone.
    let code = Doc::File {
        repo: "r1".into(),
        path: "preise.py".into(),
    };
    if let Some(t) = w.gui.tab_mut(&code) {
        t.text.push_str("# neu\n");
    }
    let d = w.doc();
    if let Some(t) = w.gui.tab_mut(&d) {
        t.text.push_str("\n![[r1:preise.py::Lager]]\n");
        t.edited = Instant::now();
    }
    w.pause(6000);
    assert!(std::fs::read_to_string(&on_disk).is_ok_and(|t| t.contains("::Lager")));
    assert_eq!(std::fs::read_to_string(&file).expect("file"), commented);
    w.gui.save_all();
    w.until("the third comment is there", |w| {
        w.gui.tab(&code).is_some_and(|t| {
            t.text.contains("# Cited in [[Heim/Preise]]\nclass Lager")
                && t.text.ends_with("# neu\n")
                && !t.dirty()
        })
    });
    w.gui.toggle_cite_comments();
    w.until("the comments are gone", |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t == format!("{PREISE}# neu\n"))
    });
    assert!(std::fs::read_to_string(&on_disk).is_ok_and(|t| t.contains("#L7-L8")));
}

#[test]
#[ignore = "needs the backend"]
fn copies_code_from_a_card() {
    let mut w = Window::open("copy", &[("main.py", PY), ("preise.py", PREISE)], "main.py");
    let code = "def rabatt(x: float) -> float:\n    return x * 0.9";
    w.gui.send(
        crate::app::Request::Action,
        "note.write",
        json!({"name": "N", "text": "N\n\n![[r1:preise.py::rabatt]]\n\nEnde\n"}),
    );
    w.until("the note is listed", |w| {
        w.gui.notes.contains(&"N".to_string())
    });
    w.gui.open(Doc::Note("N".into()));
    let icon = crate::icons::CONTENT_COPY.to_string();
    for mode in [crate::app::Mode::Live, crate::app::Mode::Read] {
        let focus = w.gui.focus;
        w.gui.groups[focus].mode = mode;
        w.copied.clear();
        w.pause(500);
        w.press(&icon);
        assert_eq!(w.copied, code);
        w.copied.clear();
        let p = w
            .drawn
            .iter()
            .find(|(t, _)| t.contains("return x * 0.9"))
            .map(|(_, p)| *p)
            .expect("card");
        w.time += 2.0;
        w.click(p, PointerButton::Secondary, Modifiers::NONE);
        w.press("Copy code");
        assert_eq!(w.copied, code);
        w.click(p, PointerButton::Secondary, Modifiers::NONE);
        w.press("Copy citation");
        assert_eq!(w.copied, "![[r1:preise.py::rabatt]]");
    }
    // Notes and code are visible together; each part folds by its title.
    let shown = |w: &Window, row: &str| w.drawn.iter().any(|(t, p)| t == row && p.x < 340.0);
    assert!(shown(&w, "N") && shown(&w, "preise.py"));
    w.press("Notes");
    w.pause(200);
    assert!(!shown(&w, "N") && shown(&w, "preise.py"));
    w.press("Notes");
    w.pause(200);
    // Folding the code leaves its title and the notebook card where they are.
    let height = |w: &Window, row: &str| {
        w.drawn
            .iter()
            .find(|(t, p)| t == row && p.x < 340.0)
            .map(|(_, p)| p.y)
            .expect("row")
    };
    let before = (height(&w, "Code"), height(&w, "Notebook"));
    w.press("Code");
    w.pause(200);
    assert_eq!((height(&w, "Code"), height(&w, "Notebook")), before);
    assert!(shown(&w, "N") && !shown(&w, "preise.py"));
}

#[test]
#[ignore = "needs the backend"]
fn markdown_files_have_the_views_of_notes() {
    let readme =
        "# Lies mich\n\nSiehe [die Regeln](docs/regeln.md).\n\n![[r1:main.py::summe]]\n\nEnde\n";
    let mut w = Window::open(
        "md",
        &[
            ("main.py", PY),
            ("README.md", readme),
            ("docs/regeln.md", "# Regeln\n\n[zurück](../README.md)\n"),
        ],
        "README.md",
    );
    let has = |w: &Window, part: &str| w.drawn.iter().any(|(t, p)| p.x > 340.0 && t.contains(part));
    let mode = |w: &mut Window, m| {
        let focus = w.gui.focus;
        w.gui.groups[focus].mode = m;
    };
    // Live by default, like a note: the citation shows its code, and typing marks the file as changed.
    w.until("the citation is shown", |w| has(w, "wert = k.betrag()"));
    w.typing("Neu");
    assert!(w.text().contains("Neu") && w.gui.tab(&w.doc()).is_some_and(|t| t.dirty()));
    // Unlike notes, files are only saved on request.
    w.pause(2500);
    let file = w.dir.join("repositories/r1/README.md");
    assert_eq!(std::fs::read_to_string(&file).expect("file"), readme);
    w.key(K::S, Modifiers::COMMAND);
    w.until("the file is saved", |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t.contains("Neu"))
    });
    mode(&mut w, crate::app::Mode::Read);
    w.pause(600);
    assert!(has(&w, "Lies mich") && has(&w, "wert = k.betrag()") && !has(&w, "![["));
    // A relative link leads to the file next to it, and back.
    let doc = w.doc();
    w.gui.open_relative(&doc, "docs/regeln.md");
    w.until("the linked file is shown", |w| {
        has(w, "Regeln") && w.gui.tab(&w.doc()).is_some_and(|t| t.loaded)
    });
    let doc = w.doc();
    w.gui.open_relative(&doc, "../README.md");
    assert_eq!(
        w.doc(),
        Doc::File {
            repo: "r1".into(),
            path: "README.md".into()
        }
    );
    // A jump to a line needs the source.
    w.gui.goto_source("r1", "README.md", 3, 3);
    w.pause(300);
    assert!(w.gui.groups[w.gui.focus].mode == crate::app::Mode::Source && has(&w, "![["));
    assert!(
        !w.dir.join(".notebook/reviewed.json").exists()
            || !std::fs::read_to_string(w.dir.join(".notebook/reviewed.json"))
                .expect("read")
                .contains("README")
    );
}

#[test]
#[ignore = "needs the backend"]
fn pictures_are_drawn_in_the_live_view() {
    let readme = "---\ntitle: x\n---\n# Title\n\n![A dot](docs/dot.svg)\n\nEnd\n";
    let dot = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" height=\"150\"><rect width=\"200\" height=\"150\" fill=\"red\"/></svg>";
    let mut w = Window::open(
        "picture",
        &[("README.md", readme), ("docs/dot.svg", dot)],
        "README.md",
    );
    // The text of the note is one galley; its middle moves down by half of what the picture adds.
    let middle = |w: &Window| {
        w.drawn
            .iter()
            .find(|(t, _)| t.contains("![A dot]"))
            .map(|(_, p)| *p)
            .expect("text")
    };
    w.pause(1500);
    let tall = middle(&w);
    w.click(
        pos2(tall.x, tall.y),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    w.pause(100);
    assert!(
        tall.y - middle(&w).y > 55.0,
        "the click shows the source: {tall:?} {:?}",
        middle(&w)
    );
    for _ in 0..3 {
        w.key(K::ArrowDown, Modifiers::NONE);
    }
    w.pause(100);
    assert!(
        (tall.y - middle(&w).y).abs() < 1.0,
        "and the picture is back"
    );
}

#[test]
#[ignore = "needs the backend"]
fn live_view_says_when_code_changed() {
    let mut w = Window::open(
        "review",
        &[("tax.py", "RATE = 1\n\ndef tax(x):\n    return x\n")],
        "tax.py",
    );
    std::fs::create_dir_all(w.dir.join("notes")).expect("notes");
    std::fs::write(
        w.dir.join("notes/N.md"),
        "# N\n\n![[r1:tax.py::tax]]\n\nEnd\n",
    )
    .expect("note");
    w.gui.open(Doc::Note("N".into()));
    let shows = |w: &Window, part: &str| w.drawn.iter().any(|(t, _)| t.starts_with(part));
    let (new, changed) = ("Not reviewed yet", "This code changed");
    let focus = w.gui.focus;
    w.gui.groups[focus].mode = crate::app::Mode::Live;
    w.until("the note from outside asks for a review", |w| shows(w, new));
    w.press("Mark as reviewed");
    w.until("the hint is gone", |w| {
        !shows(w, new) && shows(w, "def tax")
    });
    std::fs::write(
        w.dir.join("repositories/r1/tax.py"),
        "RATE = 1\n\ndef tax(x):\n    return -x\n",
    )
    .expect("code");
    w.until("the change is announced", |w| shows(w, changed));
    // Under the title, above the code.
    let y = |w: &Window, part: &str| {
        w.drawn
            .iter()
            .find(|(t, _)| t.starts_with(part))
            .map(|(_, p)| p.y)
            .expect("text")
    };
    assert!(y(&w, "r1 · tax.py") < y(&w, changed) && y(&w, changed) < y(&w, "def tax"));
    w.press("Mark as reviewed");
    w.until("reviewed again", |w| {
        !shows(w, changed) && shows(w, "def tax")
    });
}

#[test]
#[ignore = "needs the backend and python3"]
fn databases_open_as_tables() {
    let mut w = Window::open("database", &[("a.py", PY)], "a.py");
    let make = "import sqlite3, sys\ndb = sqlite3.connect(sys.argv[1])\ndb.executescript('CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT); CREATE TABLE orders (nr TEXT);')\ndb.executemany('INSERT INTO items VALUES (?, ?)', [(i, f'item {i}') for i in range(1, 251)])\ndb.commit()";
    let file = w.dir.join("repositories/r1/shop.data");
    let made = Command::new("python3")
        .args(["-c", make])
        .arg(&file)
        .status();
    assert!(made.is_ok_and(|s| s.success()));
    let shows = |w: &Window, text: &str| w.drawn.iter().any(|(t, _)| t == text);
    w.gui.open(Doc::File {
        repo: "r1".into(),
        path: "shop.data".into(),
    });
    w.until("the first table", |w| {
        shows(w, "item 1") && shows(w, "Rows 1–200 of 250  ·  Read only")
    });
    w.press(&crate::icons::ARROW_FORWARD.to_string());
    w.until("the second page", |w| shows(w, "item 201"));
    w.press("orders");
    w.until("the other table", |w| {
        shows(w, "nr") && shows(w, "No rows  ·  Read only")
    });
    std::fs::write(
        w.dir.join("repositories/r1/bad.db"),
        b"SQLite format 3\0\x01\x01\x01",
    )
    .expect("write");
    w.gui.open(Doc::File {
        repo: "r1".into(),
        path: "bad.db".into(),
    });
    w.until("the reason", |w| {
        w.drawn
            .iter()
            .any(|(t, _)| t.starts_with("Couldn't read this database"))
    });
}

#[test]
#[ignore = "needs the backend"]
fn tables_are_drawn_in_the_live_view() {
    let readme = "# Title\n\n| Command | Effect |\n|---|--:|\n| `probook .` | see [the rules](docs/rules.md) |\n| [[Other]] | a \\| b |\n\nEnd\n";
    let mut w = Window::open("table", &[("README.md", readme)], "README.md");
    let find = |w: &Window, part: &str| w.drawn.iter().find(|(t, _)| t == part).map(|(_, p)| *p);
    w.frame(vec![]);
    let (command, effect) = (
        find(&w, "Command").expect("header"),
        find(&w, "Effect").expect("header"),
    );
    assert!((command.y - effect.y).abs() < 1.0 && effect.x > command.x + 40.0);
    // A click puts the caret into the word that was clicked, and the table becomes source.
    let p = find(&w, "`probook .`").expect("cell");
    assert!(p.y > command.y + 20.0);
    w.click(p, PointerButton::Primary, Modifiers::NONE);
    w.frame(vec![]);
    assert!(find(&w, "Command").is_none());
    w.typing("X");
    let line = w.text().lines().nth(4).expect("row").to_string();
    assert!(
        line.starts_with("| `prob") && line.contains('X') && line.find('X') < line.find(".` |"),
        "{line}"
    );
    // Elsewhere the caret leaves the grid alone, and Ctrl+click follows a link inside it.
    for _ in 0..8 {
        w.key(K::ArrowDown, Modifiers::NONE);
    }
    w.frame(vec![]);
    let p = find(&w, "[[Other]]").expect("the grid is back");
    w.click(p, PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(w.doc(), Doc::Note("Other".into()));
}

#[test]
#[ignore = "needs the backend"]
fn agents_and_the_window_share_a_note() {
    let mut w = Window::open("agent", &[("main.py", PY)], "main.py");
    let start = "Titel\n\neins\n\nzwei\n\ndrei\n";
    w.gui.send(
        crate::app::Request::Action,
        "note.write",
        json!({"name": "Plan", "text": start}),
    );
    w.until("the note is listed", |w| {
        w.gui.notes.contains(&"Plan".to_string())
    });
    let note = Doc::Note("Plan".into());
    w.gui.open(note.clone());
    w.until("the note is loaded", |w| {
        w.gui.tab(&note).is_some_and(|t| t.loaded)
    });
    w.pause(1500);
    let file = w.dir.join("notes/Plan.md");
    // Nothing unsaved: the other program's text appears.
    let theirs = start.replace("Titel", "Neuer Titel");
    std::fs::write(&file, &theirs).expect("write");
    w.until("the change is shown", |w| {
        w.gui.tab(&note).is_some_and(|t| t.text == theirs)
    });
    // Typed here and written there at once: both stay, and the note keeps its name.
    if let Some(t) = w.gui.tab_mut(&note) {
        t.text = theirs.replace("drei", "DREI");
        t.edited = Instant::now();
    }
    std::fs::write(&file, theirs.replace("eins", "EINS")).expect("write");
    let both = theirs.replace("eins", "EINS").replace("drei", "DREI");
    w.until("both changes are merged", |w| {
        w.gui.tab(&note).is_some_and(|t| t.text == both)
            && std::fs::read_to_string(&file).is_ok_and(|t| t == both)
    });
    // The same line: ours stays, theirs moves to its own note.
    if let Some(t) = w.gui.tab_mut(&note) {
        t.text = both.replace("zwei", "hier");
        t.edited = Instant::now();
    }
    std::fs::write(&file, both.replace("zwei", "dort")).expect("write");
    let other = w.dir.join("notes/Plan conflict.md");
    w.until("both versions are kept", |_| {
        std::fs::read_to_string(&other).is_ok_and(|t| t.contains("dort"))
            && std::fs::read_to_string(&file).is_ok_and(|t| t.contains("hier"))
    });
    w.pause(3000);
    assert_eq!(w.doc(), note);
}

#[test]
#[ignore = "needs the backend"]
fn sidebar_can_be_resized() {
    let mut w = Window::open("sidebar", &[("main.py", PY)], "main.py");
    w.pause(500);
    let edge = 60.0 + w.gui.config.settings.sidebar_width;
    let none = Modifiers::NONE;
    let button = |x: f32, pressed| Event::PointerButton {
        pos: pos2(x, 400.0),
        button: PointerButton::Primary,
        pressed,
        modifiers: none,
    };
    w.frame(vec![Event::PointerMoved(pos2(edge, 400.0))]);
    w.frame(vec![button(edge, true)]);
    w.frame(vec![Event::PointerMoved(pos2(edge + 60.0, 400.0))]);
    w.frame(vec![Event::PointerMoved(pos2(500.0, 400.0))]);
    w.frame(vec![button(500.0, false)]);
    assert_eq!(w.gui.config.settings.sidebar_width, 440.0);
    assert_eq!(
        crate::config::Config::load()
            .unwrap()
            .settings
            .sidebar_width,
        440.0
    );
    w.gui.config.settings.sidebar_width = 288.0;
    w.gui.config.save().unwrap();
}

#[test]
#[ignore = "needs language servers"]
fn python_navigation() {
    let mut w = Window::open("nav", &[("main.py", PY), ("preise.py", PREISE)], "main.py");
    w.trust(2);
    // Ctrl+click on the method: by type it is Kunde's, although Lager has one with the same name.
    let p = w.at(w.find("betrag", 0) + 1);
    w.click(p, PointerButton::Primary, Modifiers::COMMAND);
    w.until("the definition opened", |w| {
        w.path() == "preise.py"
            && w.gui.tab(&w.doc()).is_some_and(|t| t.loaded)
            && w.gui.lsp.jump.is_none()
    });
    assert_eq!(w.selected(), "betrag");
    assert_eq!(
        w.gui.caret(&w.doc()).1.map(|s| s.0),
        Some(w.find("betrag", 0))
    );
    // Back to where the jump began.
    w.key(K::ArrowLeft, Modifiers::ALT);
    w.until("the first file is back", |w| {
        w.path() == "main.py" && w.gui.lsp.jump.is_none()
    });
    // F12 on the definition itself lists the uses.
    let i = w.find("summe", 0);
    w.caret(i + 1);
    w.key(K::F12, Modifiers::NONE);
    w.until("the use is selected", |w| {
        w.gui.caret(&w.doc()).0 == w.find("summe", 1) + 5
    });
    // All references of the function, not of the string with the same text.
    w.caret(w.find("rabatt", 1) + 1);
    w.key(
        K::F12,
        Modifiers {
            shift: true,
            ..Modifiers::ALT
        },
    );
    w.until("the references are listed", |w| {
        matches!(w.gui.lsp.panel, Some(Panel::References { .. }))
    });
    let Some(Panel::References { locations, .. }) = &w.gui.lsp.panel else {
        panic!()
    };
    assert_eq!(
        locations
            .iter()
            .map(|l| (l.label.as_str(), l.start.0))
            .collect::<Vec<_>>(),
        [("main.py", 0), ("main.py", 5), ("preise.py", 15)]
    );
    // Peek stays in the file.
    w.caret(w.find("rabatt", 1) + 1);
    w.key(K::F12, Modifiers::ALT);
    w.until("the peek is open", |w| w.gui.lsp.peek.is_some());
    assert_eq!(w.path(), "main.py");
    w.key(K::Escape, Modifiers::NONE);
    assert!(w.gui.lsp.peek.is_none());
    // Into the standard library: a read-only file whose own symbols still work.
    w.caret(w.find("print", 0) + 1);
    w.key(K::F12, Modifiers::NONE);
    // `print` has several overloads: pick the first.
    w.until("the overloads are listed", |w| w.gui.lsp.peek.is_some());
    w.key(K::Enter, Modifiers::NONE);
    w.until("the library opened", |w| {
        matches!(w.doc(), Doc::External(_)) && w.gui.lsp.jump.is_none()
    });
    assert_eq!(w.selected(), "print");
    assert!(w.path().ends_with("builtins.pyi"), "{}", w.path());
    let before = w.text();
    w.typing("x");
    assert_eq!(w.text(), before);
    let d = w.doc();
    assert!(w.gui.can(&d, "definition"));
}

#[test]
#[ignore = "needs language servers"]
fn python_hover_and_problems() {
    let mut w = Window::open(
        "hover",
        &[
            ("main.py", &format!("{PY}import os\nsumme(\"x\")\n")),
            ("preise.py", PREISE),
        ],
        "main.py",
    );
    w.trust(2);
    w.until("both servers reported", |w| {
        let all = w.gui.code_view(&w.doc()).diags;
        let has = |s: &str| {
            all.iter()
                .flat_map(|d| d.iter())
                .any(|d| d.source.contains(s))
        };
        has("reportArgumentType") && has("F401")
    });
    let p = w.at(w.find("wert", 1) + 1);
    w.frame(vec![Event::PointerMoved(p)]);
    w.until("the type is shown", |w| {
        w.gui
            .lsp
            .hover
            .as_ref()
            .is_some_and(|h| h.text.contains("wert: float"))
    });
    // F8 goes to the first problem.
    w.caret(0);
    w.key(K::F8, Modifiers::NONE);
    w.until("the caret is on a problem", |w| w.gui.caret(&w.doc()).0 > 0);
    // Ruff's fix removes the unused import.
    w.caret(w.find("import os", 0) + 8);
    w.key(K::Period, Modifiers::COMMAND);
    w.until("fixes are listed", |w| {
        w.gui.lsp.picker.as_ref().is_some_and(|p| {
            p.entries
                .iter()
                .any(|e| e.label.contains("Remove unused import"))
        })
    });
    w.typing("remove unused");
    w.key(K::Enter, Modifiers::NONE);
    w.until("the import is gone", |w| !w.text().contains("import os"));
}

#[test]
#[ignore = "needs language servers"]
fn python_completion_and_parameters() {
    let mut w = Window::open(
        "complete",
        &[("main.py", PY), ("preise.py", PREISE)],
        "main.py",
    );
    w.trust(2);
    let end = w.find("wert", 0);
    w.caret(end);
    w.typing("k.");
    w.until("members are offered", |w| w.gui.lsp.completion.is_some());
    w.typing("bet");
    w.until("only betrag is left", |w| {
        w.gui
            .lsp
            .completion
            .as_ref()
            .is_some_and(|c| c.items[c.shown[0]].label == "betrag")
    });
    w.key(K::Tab, Modifiers::NONE);
    assert!(w.text().contains("    k.betragwert = "), "{}", w.text());
    w.typing("()");
    w.key(K::Enter, Modifiers::NONE);
    w.key(K::ArrowUp, Modifiers::NONE);
    w.key(K::End, Modifiers::NONE);
    // A name from another module brings its import along.
    w.key(K::Enter, Modifiers::NONE);
    w.typing("Lag");
    w.until("Lager is offered", |w| {
        w.gui
            .lsp
            .completion
            .as_ref()
            .is_some_and(|c| c.shown.iter().any(|i| c.items[*i].label == "Lager"))
    });
    let n = w
        .gui
        .lsp
        .completion
        .as_ref()
        .and_then(|c| c.shown.iter().position(|i| c.items[*i].label == "Lager"))
        .expect("Lager");
    w.gui.accept_code(n);
    w.until("the import was added", |w| {
        w.text().contains("Kunde, Lager, rabatt") || w.text().contains("Kunde, rabatt, Lager")
    });
    w.typing(" + rabatt(");
    w.until("parameters are shown", |w| {
        w.gui
            .lsp
            .signature
            .as_ref()
            .is_some_and(|s| s.label.contains("x: float"))
    });
}

#[test]
#[ignore = "needs language servers"]
fn python_rename_format_and_calls() {
    let mut w = Window::open(
        "rename",
        &[("main.py", PY), ("preise.py", PREISE)],
        "main.py",
    );
    w.trust(2);
    w.caret(w.find("rabatt", 1) + 1);
    w.key(K::F2, Modifiers::NONE);
    w.until("the box is open", |w| w.gui.lsp.rename.is_some());
    w.typing("nachlass");
    w.key(K::Enter, Modifiers::NONE);
    // preise.py is not open, so the change is shown first.
    w.until("the change is shown", |w| w.gui.lsp.plan.is_some());
    assert!(w.text().contains("return rabatt(wert)"));
    w.key(K::Enter, Modifiers::NONE);
    let file = w.dir.join("repositories/r1/preise.py");
    w.until("the other file is written", |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t.contains("def nachlass("))
    });
    assert!(
        w.text().contains("return nachlass(wert)") && w.text().contains("import Kunde, nachlass")
    );
    // The string "rabatt" is not the function.
    assert!(std::fs::read_to_string(&file).is_ok_and(|t| t.contains("return \"rabatt\"")));
    w.gui.undo_plan();
    w.until("it is undone", |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t == PREISE)
    });
    assert_eq!(w.text(), PY);
    // Only this file.
    w.caret(w.find("wert", 0) + 1);
    w.key(K::F2, Modifiers::COMMAND);
    w.until("the box is open", |w| w.gui.lsp.rename.is_some());
    w.typing("v");
    w.key(K::Enter, Modifiers::NONE);
    w.until("both places changed", |w| {
        w.text().contains("v = k.betrag()\n    return rabatt(v)")
    });
    // Ruff formats.
    w.caret(w.find("v = ", 0));
    w.typing("a=1;");
    w.key(
        K::I,
        Modifiers {
            shift: true,
            ..Modifiers::COMMAND
        },
    );
    w.until("it is formatted", |w| {
        w.text().contains("    a = 1\n    v = k.betrag()")
    });
    // Who calls rabatt?
    w.caret(w.find("rabatt", 1) + 1);
    w.key(
        K::H,
        Modifiers {
            shift: true,
            ..Modifiers::ALT
        },
    );
    w.until("callers are listed", |w| matches!(&w.gui.lsp.panel, Some(Panel::Hierarchy { root, .. }) if root[0].children.as_ref().is_some_and(|c| c.iter().any(|n| n.name == "summe"))));
}

#[test]
#[ignore = "needs language servers"]
fn menu_works_with_the_mouse() {
    let mut w = Window::open("menu", &[("main.py", PY), ("preise.py", PREISE)], "main.py");
    w.trust(2);
    // The caret is elsewhere: the menu acts on the place under the pointer.
    w.caret(0);
    let p = w.at(w.find("rabatt", 1) + 2);
    w.click(p, PointerButton::Secondary, Modifiers::NONE);
    w.pause(100);
    assert!(egui::Popup::is_any_open(&w.ctx));
    w.press("Go to definition");
    w.until("the definition opened", |w| {
        w.path() == "preise.py" && w.gui.lsp.jump.is_none()
    });
    assert_eq!(w.selected(), "rabatt");
}

#[test]
#[ignore = "needs language servers"]
fn typescript_go_rust_and_c() {
    let mut w = Window::open(
        "ts",
        &[
            (
                "a.ts",
                "import { f } from './b';\nconst x: number = f('q');\n",
            ),
            (
                "b.ts",
                "export interface Form { flaeche(): number }\nexport class Kreis implements Form { flaeche() { return 1; } }\nexport function f(s: string) { return s; }\n",
            ),
            ("package.json", "{}"),
        ],
        "a.ts",
    );
    w.trust(1);
    w.until("the type error is reported", |w| {
        w.gui
            .code_view(&w.doc())
            .diags
            .iter()
            .flat_map(|d| d.iter())
            .any(|d| d.message.contains("not assignable"))
    });
    w.caret(w.find("f(", 0));
    w.key(K::F12, Modifiers::NONE);
    w.until("the definition opened", |w| {
        w.path() == "b.ts"
            && w.gui.lsp.jump.is_none()
            && w.gui.tab(&w.doc()).is_some_and(|t| t.loaded)
    });
    w.caret(w.find("flaeche", 0) + 1);
    w.key(K::F12, Modifiers::COMMAND);
    w.until("the implementation is selected", |w| {
        w.gui.lsp.peek.is_some() || w.gui.caret(&w.doc()).0 > w.find("Kreis", 0)
    });
    // Moving the file updates the import in the other one.
    let b = w.doc();
    w.gui.rename_file(b, "lib/c.ts".into());
    w.until("the import follows", |w| {
        w.gui
            .tab(&Doc::File {
                repo: "r1".into(),
                path: "a.ts".into(),
            })
            .is_some_and(|t| t.text.contains("./lib/c"))
    });
    w.until("the tab follows", |w| w.path() == "lib/c.ts");
    drop(w);

    let mut w = Window::open(
        "go",
        &[
            ("go.mod", "module x\n\ngo 1.22\n"),
            (
                "m.go",
                "package main\n\ntype Tier interface{ Laut() string }\n\ntype Hund struct{}\n\nfunc (Hund) Laut() string { return \"wau\" }\n\nfunc main() { println(Hund{}.Laut()) }\n",
            ),
        ],
        "m.go",
    );
    w.trust(1);
    w.caret(w.find("Hund", 0) + 1);
    w.gui.run_code_command(
        commands::Cmd::TypeHierarchy,
        &w.doc(),
        w.find("Hund", 0) + 1,
        None,
    );
    w.until("the supertype is listed", |w| matches!(&w.gui.lsp.panel, Some(Panel::Hierarchy { calls: false, root, .. }) if root[0].children.as_ref().is_some_and(|c| c.iter().any(|n| n.name == "Tier"))));
    w.caret(w.find("Laut", 2) + 1);
    w.key(K::F12, Modifiers::NONE);
    w.until("the method is selected", |w| {
        w.gui.caret(&w.doc()).1.map(|s| s.0) == Some(w.find("Laut", 1))
    });
    drop(w);

    let mut w = Window::open(
        "rs",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"x\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            (
                "src/main.rs",
                "mod teil;\n\nfn main() {\n    let t = teil::Teil { n: 1 };\n    t.zeige();\n}\n",
            ),
            (
                "src/teil.rs",
                "pub struct Teil {\n    pub n: i32,\n}\n\nimpl Teil {\n    pub fn zeige(&self) {}\n}\n",
            ),
        ],
        "src/main.rs",
    );
    w.trust(1);
    // rust-analyzer answers only once the project is loaded.
    w.until("the method opened", |w| {
        if w.path() == "src/main.rs" && !w.gui.lsp.clients.values().any(|c| c.busy().is_some()) {
            let i = w.find("zeige", 0) + 1;
            w.gui
                .run_code_command(commands::Cmd::Definition, &w.doc(), i, None);
            w.pause(300);
        }
        w.path() == "src/teil.rs" && w.gui.lsp.jump.is_none()
    });
    assert_eq!(w.selected(), "zeige");
    drop(w);

    let mut w = Window::open(
        "c",
        &[(
            "a.c",
            "static int doppelt(int x) { return 2 * x; }\nint main(void) { return doppelt(\"a\"); }\n",
        )],
        "a.c",
    );
    w.trust(1);
    w.until("the problem is reported", |w| {
        !w.gui.code_view(&w.doc()).diags.iter().all(|d| d.is_empty())
    });
    w.caret(w.find("doppelt", 1) + 1);
    w.key(K::F12, Modifiers::NONE);
    w.until("the function is selected", |w| {
        w.gui.caret(&w.doc()).1.map(|s| s.0) == Some(w.find("doppelt", 0))
    });
}

#[test]
#[ignore = "needs the backend"]
fn files_from_the_tree_menu() {
    let mut w = Window::open(
        "files",
        &[
            ("main.py", "print('LAEUFT ' + str(6 * 7))\n"),
            ("b.py", "x = 1\n"),
        ],
        "main.py",
    );
    let repo = w.dir.join("repositories/r1");
    let menu = |w: &mut Window, row: &str, entry: &str| {
        w.pause(300);
        w.until("the row is visible", |w| {
            w.drawn.iter().any(|(t, _)| t == row)
        });
        // The tree is left of the tabs.
        let p = w
            .drawn
            .iter()
            .filter(|(t, p)| t == row && p.x < 340.0)
            .map(|(_, p)| *p)
            .next()
            .expect("row");
        w.time += 2.0;
        w.click(p, PointerButton::Secondary, Modifiers::NONE);
        w.press(entry);
    };
    menu(&mut w, "b.py", "Rename…");
    w.until("the dialog is open", |w| w.gui.files.dialog.is_some());
    w.pause(100);
    w.key(K::A, Modifiers::COMMAND);
    w.typing("neu.py");
    w.key(K::Enter, Modifiers::NONE);
    w.until("the file is renamed", |_| {
        repo.join("neu.py").is_file() && !repo.join("b.py").exists()
    });
    menu(&mut w, "neu.py", "Copy");
    menu(&mut w, "neu.py", "Paste");
    w.until("there is a copy", |_| repo.join("neu copy.py").is_file());
    menu(&mut w, "main.py", "Select for compare");
    menu(&mut w, "neu.py", "Compare with selected");
    w.until("the comparison is shown", |w| {
        w.drawn.iter().any(|(t, _)| t.starts_with("+x = 1"))
    });
    w.key(K::Escape, Modifiers::NONE);
    menu(&mut w, "main.py", "File history");
    w.until("the commit is shown", |w| {
        w.drawn.iter().any(|(t, _)| t == "eins")
            && w.drawn.iter().any(|(t, _)| t.starts_with("+print"))
    });
    w.key(K::Escape, Modifiers::NONE);
    menu(&mut w, "main.py", "Run file in terminal");
    w.until("the program ran", |w| {
        w.doc() == Doc::Terminal && w.drawn.iter().any(|(t, _)| t.contains("LAEUFT 42"))
    });
}
