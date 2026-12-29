import json
import os
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
from pathlib import Path

import pytest

from probook import database
from probook.api import App
from probook.cite import Cite
from probook.git import Git
from probook.run import ANSI, Runner
from probook.symbols import symbols


@pytest.fixture(autouse=True)
def identity(monkeypatch, tmp_path):
    cfg = tmp_path / "gitconfig"
    cfg.write_text("[user]\nname=t\nemail=t@t\n")
    monkeypatch.setenv("GIT_CONFIG_GLOBAL", str(cfg))


def commit(git, src, message):
    (git.dir / "prices.py").write_text(src)
    git.commit_all(message)


def test_symbols():
    def names(path, src):
        return [s["name"] for s in symbols(path, src)]
    assert names("a.py", "class A:\n  @x\n  def f(self):\n    pass\n") == ["A", "A.f"]
    assert names("a.rs", "struct S;\nimpl S { fn f(&self) {} }\n") == ["S", "S.f"]
    assert names("a.ts", "export const f = () => 1;\nclass C { m() {} }\n") == ["f", "C", "C.m"]
    assert names("a.c", "static int *f(void) { return 0; }\n") == ["f"]
    assert names("a.go", "package p\nfunc F() {}\n") == ["F"]


def test_symbols_with_the_same_name():
    def spans(path, src):
        return {s["name"]: (s["start"], s["end"]) for s in symbols(path, src)}
    py = "class A:\n  @property\n  def t(self):\n    return 1\n\n  @t.setter\n  def t(self, v):\n    pass\n\n  @t.deleter\n  def t(self):\n    pass\n"
    assert spans("a.py", py) == {"A": (1, 12), "A.t": (2, 4), "A.t.setter": (6, 8), "A.t.deleter": (10, 12)}
    assert "def t(self, v)" in Cite.parse("![[r:a.py::A.t.setter]]").extract(py)["code"]
    assert "return 1" in Cite.parse("![[r:a.py::A.t]]").extract(py)["code"]
    assert list(spans("a.ts", "class A {\n  get t() { return 1 }\n  set t(v) {}\n}\n")) == ["A", "A.t", "A.t.setter"]
    # A setter alone keeps the plain name.
    assert list(spans("a.js", "class A {\n  set t(v) {}\n}\n")) == ["A", "A.t"]
    assert spans("a.py", "if x:\n  def f(): pass\nelse:\n  def f(): pass\n") == {"f": (2, 2), "f(2)": (4, 4)}
    assert spans("a.md", "# A\n## Use\n# B\n## Use\n") == {"A": (1, 2), "Use": (2, 2), "B": (3, 4), "Use(2)": (4, 4)}


def test_package_environment_stays_inside(tmp_path):
    env = {**os.environ, "PROBOOK_PACKAGE": "1", "UV_PROJECT_ENVIRONMENT": "x", "PYTHONPYCACHEPREFIX": str(tmp_path)}
    show = "import os, probook; print([k for k in ('PROBOOK_PACKAGE', 'UV_PROJECT_ENVIRONMENT', 'PYTHONPYCACHEPREFIX') if k in os.environ])"
    run = lambda e: subprocess.run([sys.executable, "-c", show], env=e, cwd=Path(__file__).parent.parent, capture_output=True, text=True).stdout.strip()  # noqa: E731
    assert run(env) == "[]"
    # Without a package the variable is the person's own.
    assert "UV_PROJECT_ENVIRONMENT" in run({k: v for k, v in env.items() if k != "PROBOOK_PACKAGE"})


def test_cite_syntax():
    for s in ["![[app:src/a.py::A.f@v1.0]]", "![[app:a.py::A.f(2)@v1.0]]", "![[app:a.rs#L2-L4]]", "![[app:README.md]]"]:
        assert str(Cite.parse(s)) == s
    assert Cite.parse("![[../x:a.py]]") is None


def test_full_flow(tmp_path):
    origin = tmp_path / "origin.git"
    Git(tmp_path).run("init", "-q", "--bare", "-b", "main", str(origin))
    Git(tmp_path).run("clone", "-q", str(origin), "dev")
    dev = Git(tmp_path / "dev")
    dev.run("switch", "-q", "-c", "main")
    commit(dev, "def discount(p):\n    return p * 0.9\n", "first rule")
    dev.run("tag", "v1")
    dev.run("push", "-q", "--tags", "origin", "main")

    app = App()
    app.call("open", {"path": str(tmp_path / "vault")})
    app.call("repo.add", {"url": str(origin), "name": "shop"})  # local folder as "GitHub"

    text = "# Discount\n\n![[shop:prices.py::discount]]\n"
    app.call("note.write", {"name": "Logic", "text": text})
    render = lambda: app.call("render", {"note": "Logic", "text": text})["segments"][1]
    assert render()["stale"] is False

    commit(dev, "# new\ndef discount(p):\n    return p * 0.8\n", "more discount")
    commit(dev, "# Comment\ndef discount(p):\n    return p * 0.8\n", "only a comment")
    dev.run("push", "-q", "origin", "main")
    assert "2 new commits" in app.call("repo.update", {})["message"]
    assert render()["stale"] is True
    history = app.call("cite.history", {"cite": "![[shop:prices.py::discount]]"})["versions"]
    assert [h["subject"] for h in history] == ["more discount", "first rule"]
    assert "+    return p * 0.8" in history[0]["diff"]

    app.call("bundle.create", {"name": "v1.0", "revs": {"shop": "v1"}})
    assert "p * 0.9" in (app.vault.root / "bundles/v1.0/Logic.md").read_text()
    with pytest.raises(Exception):
        app.call("bundle.create", {"name": "v1.0", "revs": {}})

    # A quick commit from the notebook lands in the application's repository, even on a detached HEAD.
    sub = Git(app.vault.repo_dir("shop"))
    sub.run("switch", "-q", "--detach")
    app.call("file.write", {"repo": "shop", "path": "prices.py", "text": "def discount(p):\n    return p\n"})
    assert "Synced" in app.call("repo.commit", {"name": "shop", "message": "discount gone"})["message"]
    assert Git(origin).log("prices.py")[0]["subject"] == "discount gone"

    for bad in [("note.write", {"name": "../x", "text": ""}), ("file.read", {"repo": "shop", "path": "../../.git/config"})]:
        with pytest.raises(Exception):
            app.call(*bad)


def test_runner(tmp_path):
    r = Runner()
    assert r.run("py", "x = 20", tmp_path)["ok"]
    assert r.run("py", "import os; os.system('echo sub'); print('a'); x + 1", tmp_path)["text"] == "sub\na\n21\n"
    assert not r.run("py", "input()", tmp_path)["ok"]
    failed = r.run("py", "1/0", tmp_path)["text"]
    assert "<string>" not in failed and "<block>" in failed and "ZeroDivisionError" in failed
    assert "Time limit" in r.run("py", "while True: pass", tmp_path, timeout=0.5)["text"]
    assert r.run("bash", "echo hi", tmp_path)["text"] == "hi\n"
    r.reset()


def test_citations_run_in_their_project(tmp_path):
    app, base = _repo(tmp_path)
    (base / "lib").mkdir()
    (base / "lib/helper.py").write_text("VALUE = 7\n")
    (base / "lib/a.py").write_text("import helper\n\nprint(helper.VALUE, __file__)\n1 / 0\nimport doesnotexist\n")
    code = app.call("render", {"note": "N", "text": "![[r1:lib/a.py#L3-L4]]"})["segments"][0]
    assert code["runnable"]
    out = app.call("run", {"lang": "python", "code": "import helper\n" + code["code"], "key": "k", "cite": code["cite"]})
    assert not out["ok"] and out["text"].startswith(f"7 {base / 'lib/a.py'}")
    out = app.call("run", {"lang": "python", "code": "1 / 0", "key": "k", "cite": "![[r1:lib/a.py#L4]]"})
    assert "line 4" in out["text"] and "<string>" not in out["text"]
    out = app.call("run", {"lang": "python", "code": "import doesnotexist", "key": "k", "cite": "![[r1:lib/a.py#L5]]"})
    assert "requirements.txt" in out["text"]
    with pytest.raises(Exception, match="invalid path"):
        app.call("run", {"lang": "python", "code": "1", "key": "k", "cite": "![[r1:../x.py]]"})
    assert not (base / "uv.lock").exists() and not (base / ".venv").exists()


@pytest.mark.parametrize(("lang", "exe", "code"), [
    ("php", "php", "echo require 'h.php';"), ("ts", "bun", "import {h} from './h'; const x: number = h; console.log(x)"),
    ("js", "bun", "console.log(require('./h').h)"), ("ruby", "ruby", "puts 7"), ("lua", "lua", "print(7)"), ("bash", "bash", "echo 7"),
])
def test_languages(tmp_path, lang, exe, code):
    if not shutil.which(exe):
        pytest.skip(f"{exe} is missing")
    (tmp_path / "h.php").write_text("<?php return 7;")
    (tmp_path / "h.ts").write_text("export const h: number = 7")
    r = Runner().run(lang, code, tmp_path)
    assert (r["ok"], ANSI.sub("", r["text"]).strip()) == (True, "7"), r


def test_stop_ends_everything(tmp_path):
    r = Runner()
    out = []
    t = threading.Thread(target=lambda: out.append(r.run("bash", "sleep 30 & sleep 30", tmp_path)))
    t.start()
    time.sleep(0.3)
    r.reset()
    t.join(3)
    assert out and out[0]["text"] == "Stopped"


def test_protocol(tmp_path):
    requests = [{"id": 1, "method": "open", "params": {"path": str(tmp_path / "v")}},
                {"id": 2, "method": "tree"}, {"id": 3, "method": "nix"}]
    p = subprocess.run([sys.executable, "-m", "probook"], text=True, capture_output=True,
                       input="".join(json.dumps(r) + "\n" for r in requests),
                       cwd=Path(__file__).parent.parent, timeout=60)
    replies = {r["id"]: r for r in map(json.loads, p.stdout.splitlines())}
    assert replies[2]["result"]["notes"] == ["Start"]
    assert "error" in replies[3]


def test_folders_and_renaming(tmp_path, monkeypatch):
    from probook.vault import Vault
    v = Vault(tmp_path / "v")
    v.make_folder("a/b")
    assert v.folders() == ["a", "a/b"]
    v.write_note("a/b/x", "# x")
    v.rename_note("a/b/x", "a/y")
    assert v.notes()[-1] == "a/y"
    v.rename_folder("a", "c")
    assert "c/y" in v.notes()
    monkeypatch.setattr("probook.vault.trash", lambda p: shutil.rmtree(p) if p.is_dir() else p.unlink())
    v.delete_note("c/y")
    v.delete_folder("c")
    assert v.folders() == []


def test_vault_in_a_repo(tmp_path):
    import subprocess
    from probook.vault import Vault

    repo = tmp_path / "my-repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", "-b", "main"], cwd=repo, check=True)
    (repo / "a.py").write_bytes(b"x = 1\n")
    v = Vault(repo)
    assert v.root == (repo / ".probook").resolve()
    assert v.host_name == "my-repo" and v.repos()[0] == "my-repo"
    assert v.read_file("my-repo", "a.py") == "x = 1\n"
    assert (repo / ".probook" / "notes" / "Start.md").exists()
    assert not (repo / ".probook" / ".git").exists()


def test_graph(tmp_path):
    import subprocess
    from probook import api

    app = api.App()
    app.call("open", {"path": str(tmp_path / "v")})
    app.call("note.write", {"name": "A", "text": "one\n"})
    app.call("vault.sync", {"message": "first"})
    app.call("note.write", {"name": "A", "text": "two\n"})
    app.call("vault.sync", {"message": "second"})
    commits = app.call("graph", {})["commits"]
    assert [c["subject"] for c in commits][:2] == ["second", "first"]
    files = app.call("commit.files", {"id": commits[0]["id"]})["files"]
    assert files and files[0]["status"] == "M"
    diff = app.call("commit.diff", {"id": commits[0]["id"], "path": files[0]["path"]})["diff"]
    assert "+two" in diff


def test_plugin_fetch_checks_the_address(tmp_path, monkeypatch):
    import pytest
    from probook import api

    monkeypatch.setenv("PROBOOK_PLUGINS", str(tmp_path / "p"))
    app = api.App()
    app.call("open", {"path": str(tmp_path / "v")})
    with pytest.raises(ValueError):
        app.call("plugin.fetch", {"url": "http://example.com/x.py"})
    with pytest.raises(ValueError):
        app.call("plugin.fetch", {"url": "https://example.com/readme.md"})


def test_managing_git(tmp_path):
    from probook.api import App
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    (app.vault.root / "notes" / "a.md").write_text("hello\n")
    st = app.call("git.status", {})
    assert any(f["path"].endswith("a.md") for f in st["files"])
    app.call("git.stage", {"paths": [f["path"] for f in st["files"]]})
    assert all(f["staged"] for f in app.call("git.status", {})["files"])
    app.call("git.commit", {"message": "x"})
    assert not app.call("git.status", {})["files"]
    import pytest
    with pytest.raises(Exception):
        app.call("git.stage", {"paths": ["../x"]})
    with pytest.raises(ValueError):
        app.call("git.switch", {"branch": "-x"})
    app.call("git.switch", {"branch": "feature", "create": True})
    assert app.call("git.status", {})["branch"] == "feature"


def test_blame_and_remote(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    (app.vault.root / "notes" / "b.md").write_text("one\ntwo\n")
    app.call("git.stage", {"paths": ["notes/b.md"]})
    app.call("git.commit", {"message": "first"})
    lines = app.call("git.blame", {"path": "notes/b.md"})["lines"]
    assert len(lines) == 2 and lines[0][0] == "t" and lines[0][2] == "first"
    (app.vault.root / "notes" / "b.md").write_text("one\ntwo\nthree\n")
    assert app.call("git.blame", {"path": "notes/b.md"})["lines"][2][0] == ""
    with pytest.raises(ValueError):
        app.call("git.remote_add", {"url": "--upload-pack=x"})
    app.call("git.remote_add", {"url": "https://example.org/x.git"})
    assert app.call("git.status", {})["remote"]


def test_copying(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    app.call("note.write", {"name": "a/x", "text": "hi"})
    assert app.call("note.copy", {"name": "a/x"})["name"] == "a/x copy"
    assert app.call("note.copy", {"name": "a/x"})["name"] == "a/x copy 2"
    assert app.call("folder.copy", {"name": "a"})["name"] == "a copy"
    assert "a copy/x" in app.vault.notes()
    with pytest.raises(Exception):
        app.call("folder.copy", {"name": "../x"})


def test_full_text_search(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    app.call("note.write", {"name": "folder/idea", "text": "First line\nARareWord is in here\n"})
    hits = app.call("search", {"query": "arareword"})["hits"]
    assert hits and hits[0]["path"] == "folder/idea" and hits[0]["line"] == 2
    assert app.call("search", {"query": "idea"})["hits"][0]["line"] == 0
    assert app.call("search", {"query": "x"})["hits"] == []


def test_binary_files_are_recognised(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    import subprocess
    base = app.vault.root / "repositories" / "r1"
    base.mkdir(parents=True)
    subprocess.run(["git", "init", "-q", str(base)], check=True)
    repo = "r1"
    (base / "a.bin").write_bytes(b"%PDF-1.4\n\xd3\x00\x01" * 10)
    (base / "b.txt").write_bytes(b"hello\n")
    assert app.call("file.read", {"repo": repo, "path": "a.bin"})["binary"] is True
    assert app.call("file.read", {"repo": repo, "path": "b.txt"})["text"] == "hello\n"


def _repo(tmp_path, name="r1"):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    base = app.vault.root / "repositories" / name
    base.mkdir(parents=True)
    subprocess.run(["git", "init", "-q", "-b", "main", str(base)], check=True)
    return app, base


def test_database(tmp_path):
    app, base = _repo(tmp_path)
    file = base / ("shop data#.db" if os.name == "nt" else "shop data?.db")
    db = sqlite3.connect(file)
    db.execute("PRAGMA journal_mode = WAL")
    db.executescript("""CREATE TABLE "my items" (id INTEGER PRIMARY KEY, name TEXT, "a ""b" BLOB);
        CREATE VIEW names AS SELECT name FROM "my items"; CREATE TABLE empty (x);
        CREATE VIEW endless AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) AS m FROM n;""")
    db.executemany('INSERT INTO "my items" VALUES (?, ?, ?)', [(i, "x" * 2000 if i == 1 else None, b"\0\1") for i in range(1, 251)])
    db.commit()
    read = lambda **k: app.call("database.read", {"repo": "r1", "path": file.name, **k})  # noqa: E731
    r = app.call("file.read", {"repo": "r1", "path": file.name})
    assert r["binary"] and r["database"]
    live = read(table="my items")  # still open elsewhere: what is only in the -wal file counts too
    assert live["total"] == 250
    db.close()
    before = {p.name: p.read_bytes() for p in base.iterdir() if p.is_file()}
    d = read()
    assert [(t["name"], t["view"]) for t in d["tables"]] == [("empty", False), ("my items", False), ("endless", True), ("names", True)]
    assert d["table"] == "empty" and d["rows"] == [] and d["total"] == 0
    d = read(table="my items")
    assert [c["name"] for c in d["columns"]] == ["id", "name", 'a "b'] and d["columns"][0]["key"]
    assert d["rows"][0] == ["1", "x" * database.CUT, "BLOB, 2 bytes"] and d["rows"][1][1] is None
    assert len(d["rows"]) == 200 and d["total"] == 250 and database.span(d) == "Rows 1–200 of 250"
    assert [r[0] for r in read(table="my items", offset=200)["rows"]] == [str(i) for i in range(201, 251)]
    with pytest.raises(ValueError, match="too long"):
        read(table="endless")
    assert {p.name: p.read_bytes() for p in base.iterdir() if p.is_file()} == before
    (base / "bad.db").write_bytes(database.HEADER + b"\1" * 200)
    with pytest.raises(sqlite3.DatabaseError):
        app.call("database.read", {"repo": "r1", "path": "bad.db"})
    with pytest.raises(Exception):
        app.call("database.read", {"repo": "r1", "path": "../../x.db"})


def test_create_rename_copy_files(tmp_path):
    app, base = _repo(tmp_path)
    app.call("file.create", {"repo": "r1", "path": "src/a.py"})
    (base / "src/a.py").write_text("x = 1\n")
    app.call("file.create", {"repo": "r1", "path": "empty", "folder": True})
    assert (base / "empty").is_dir()
    app.call("file.rename", {"repo": "r1", "path": "src/a.py", "new": "lib/new/b.py"})
    assert (base / "lib/new/b.py").read_text() == "x = 1\n" and not (base / "src/a.py").exists()
    assert app.call("file.copy", {"repo": "r1", "path": "lib/new/b.py", "folder": "lib/new"})["path"] == "lib/new/b copy.py"
    assert app.call("file.copy", {"repo": "r1", "path": "lib/new/b.py"})["path"] == "b.py"
    assert app.call("file.copy", {"repo": "r1", "path": "lib", "folder": "empty"})["path"] == "empty/lib"
    # Nothing is overwritten, nothing leaves the repository.
    for method, params in [
        ("file.create", {"path": "b.py"}),
        ("file.rename", {"path": "b.py", "new": "lib/new/b.py"}),
        ("file.rename", {"path": "lib", "new": "lib/in/itself"}),
        ("file.rename", {"path": "b.py", "new": "../out.py"}),
        ("file.rename", {"path": ".git/config", "new": "x"}),
        ("file.delete", {"path": "../v"}),
        ("file.copy", {"path": "lib", "folder": "lib/new"}),
    ]:
        with pytest.raises(Exception):
            app.call(method, {"repo": "r1", **params})
    (tmp_path / "outside").mkdir()
    (base / "link").symlink_to(tmp_path / "outside")
    with pytest.raises(Exception):
        app.call("file.create", {"repo": "r1", "path": "link/x"})
    app.call("file.rename", {"repo": "r1", "path": "link", "new": "link2"})  # the link itself
    assert (base / "link2").is_symlink() and (tmp_path / "outside").is_dir()


def test_tree_shows_what_is_on_disk(tmp_path):
    app, base = _repo(tmp_path)
    (base / ".gitignore").write_text("gone/\n")
    (base / "a.py").write_text("x")
    Git(base).commit_all("one")
    app.call("file.rename", {"repo": "r1", "path": "a.py", "new": "b.py"})
    app.call("file.create", {"repo": "r1", "path": "empty", "folder": True})
    app.call("file.create", {"repo": "r1", "path": "gone/x"})
    repo = next(r for r in app.call("tree", {})["repos"] if r["name"] == "r1")
    assert repo["files"] == [".gitignore", "b.py"] and repo["folders"] == ["empty"]


def test_links_follow_renames(tmp_path):
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    v = app.vault
    v.write_note("a/Old", "itself [[Old]]")
    v.write_note("b/Foreign", "")
    v.write_note("N", "[[a/Old]] [[old]] [[Old.md]] ![[Old]] [[Foreign]]\n```\n[[Old]]\n```")
    v.save_reviewed({"a/Old|![[r:x]]": "h"})
    app.call("note.rename", {"old": "a/Old", "new": "a/New"})
    assert v.read_note("N") == "[[a/New]] [[New]] [[New]] ![[Old]] [[Foreign]]\n```\n[[Old]]\n```"
    assert v.read_note("a/New") == "itself [[New]]" and v.reviewed() == {"a/New|![[r:x]]": "h"}
    app.call("folder.rename", {"old": "a", "new": "c/d"})
    assert v.read_note("N").startswith("[[c/d/New]] [[New]]")
    # Same name in another folder: the link becomes unique.
    app.call("note.rename", {"old": "c/d/New", "new": "c/d/Foreign"})
    assert v.read_note("N").startswith("[[c/d/Foreign]] [[c/d/Foreign]]")


@pytest.mark.skipif(not (os.environ.get("CI") and sys.platform in ("win32", "darwin")), reason="would fill the trash of this computer")
def test_trash_of_this_system(tmp_path):
    from probook.vault import trash

    file, folder = tmp_path / "it's $(a) note.md", tmp_path / "folder"
    file.write_text("x")
    folder.mkdir()
    (folder / "a.md").write_text("x")
    trash(file)
    trash(folder)
    assert not file.exists() and not folder.exists()


def test_windows_line_endings_are_no_conflict(tmp_path):
    app, _ = _repo(tmp_path)
    note = app.vault.root / "notes/A.md"
    note.write_bytes(b"one\r\ntwo\r\n")
    text = app.call("note.read", {"name": "A"})["text"]
    assert "conflict" not in app.call("note.write", {"name": "A", "text": text + "three\n", "base": text})
    assert app.vault.read_note("A") == "one\ntwo\nthree\n"


def test_deleting_goes_to_the_trash(tmp_path, monkeypatch):
    app, base = _repo(tmp_path)
    (base / "a.py").write_text("x")
    calls = []

    def fake(cmd, **kw):
        calls.append(cmd)
        return subprocess.CompletedProcess(cmd, 0, "", "")
    monkeypatch.setattr(subprocess, "run", fake)
    app.call("file.delete", {"repo": "r1", "path": "a.py"})
    from probook.vault import trash_command
    assert calls == [trash_command() + ([] if os.name == "nt" else [str(base / "a.py")])]
    assert trash_command("linux") == ["gio", "trash", "--"]

    def missing(cmd, **kw):
        raise FileNotFoundError("gio")
    monkeypatch.setattr(subprocess, "run", missing)
    with pytest.raises(Exception, match="nothing was deleted"):
        app.call("file.delete", {"repo": "r1", "path": "a.py"})
    assert (base / "a.py").exists()


def test_changes_history_comparison(tmp_path):
    app, base = _repo(tmp_path)
    git = Git(base)
    (base / "old.py").write_text("a = 1\nb = 2\nc = 3\nd = 4\n")
    git.commit_all("one")
    (base / "old.py").rename(base / "new.py")
    git.commit_all("renamed")
    (base / "new.py").write_text("a = 1\nb = 5\nc = 3\nd = 4\n")
    diff = app.call("file.changes", {"repo": "r1", "path": "new.py"})["diff"]
    assert "-b = 2" in diff and "+b = 5" in diff
    commits = app.call("file.history", {"repo": "r1", "path": "new.py"})["commits"]
    assert [(c["subject"], c["path"]) for c in commits] == [("renamed", "new.py"), ("one", "old.py")]
    (base / "x.py").write_text("new\n")
    assert app.call("file.changes", {"repo": "r1", "path": "x.py"})["diff"] == "+new\n"
    diff = app.call("file.compare", {"a_repo": "r1", "a_path": "x.py", "b_repo": "r1", "b_path": "new.py"})["diff"]
    assert "-new" in diff and "+a = 1" in diff


@pytest.mark.parametrize("remote, start", [
    ("https://user:secret@github.com/a/b.git", "https://github.com/a/b/blob/"),
    ("git@github.com:a/b.git", "https://github.com/a/b/blob/"),
    ("ssh://git@gitlab.com:22/a/b/c.git", "https://gitlab.com/a/b/c/-/blob/"),
])
def test_web_address(tmp_path, remote, start):
    app, base = _repo(tmp_path)
    (base / "ü 1.py").write_text("x")
    git = Git(base)
    git.commit_all("one")
    git.run("remote", "add", "origin", remote)
    url = app.call("file.remote_url", {"repo": "r1", "path": "ü 1.py"})["url"]
    assert url.startswith(start) and url.endswith("/%C3%BC%201.py") and "secret" not in url


def test_old_notebooks_move_to_the_new_folder(tmp_path):
    from probook.vault import Vault, find, locate
    old = tmp_path / ".probook/.zitatbuch"
    old.mkdir(parents=True)
    (old / "geprueft.json").write_text('{"A|x": "1"}')
    (old / "cited.json").write_text('{"r:a.py": []}')
    assert find(tmp_path) == tmp_path and locate(tmp_path)[0] == tmp_path / ".probook"
    v = Vault(tmp_path)
    new = tmp_path / ".probook/.notebook"
    assert v.reviewed() == {"A|x": "1"} and not old.exists()
    assert sorted(p.name for p in new.iterdir()) == ["cited.json", "reviewed.json"]
    assert Vault(tmp_path).reviewed() == {"A|x": "1"} and find(tmp_path) == tmp_path


def test_front_matter(tmp_path):
    from probook import doc
    text = "---\nname: x\nlist: ![[r:a.py]]\n---\n# Title\n\n![[r:b.py]]"
    front, title, cite = doc.parse(text)
    assert front == {"type": "code", "lang": "yaml", "code": "name: x\nlist: ![[r:a.py]]", "front": True}
    assert title["text"].startswith("# Title") and [n for n, _ in doc.cite_lines(text)] == [6]
    for plain in ("---\njust text\n---\nx", "---\nname: x", "a\n---\nb: c\n---"):
        assert all(s["type"] == "text" for s in doc.parse(plain))
    app = App()
    app.call("open", {"path": str(tmp_path / "v")})
    app.call("note.write", {"name": "A", "text": "---\nname: x\n---\n# A"})
    app.vault.git.commit_all("x")
    app.call("bundle.create", {"name": "b", "revs": {}})
    assert (app.vault.root / "bundles/b/A.md").read_text() == "---\nname: x\n---\n# A\n"
