"""Command line, MCP server and writing at the same time."""
import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from probook import agent
from probook.cli import main
from probook.vault import Vault, find, locate

BACKEND = Path(__file__).parent.parent


@pytest.fixture
def project(tmp_path, monkeypatch):
    p = tmp_path / "shop"
    (p / "src").mkdir(parents=True)
    (p / "src/cart.py").write_text("class Cart:\n    def total(self):\n        return 1\n\n\ndef tax(x):\n    return x\n")
    monkeypatch.setenv("PROBOOK_CWD", str(p))
    monkeypatch.setenv("HOME", str(tmp_path / "home"))
    monkeypatch.setenv("USERPROFILE", str(tmp_path / "home"))
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "config"))
    assert main(["init"]) == 0
    return p


def ask(capsys, *args, code=0):
    capsys.readouterr()
    assert main([*args, "--json"]) == code
    return json.loads(capsys.readouterr().out)


def test_init(project, capsys, tmp_path, monkeypatch):
    assert (project / ".git").is_dir() and sorted(p.name for p in project.iterdir()) == [".git", ".probook", "src"]
    assert ask(capsys, "create")["created"] is False
    # Subfolder of a repository: a notebook of its own that cites the whole repository.
    assert ask(capsys, "init", "src")["created"] is True
    assert not (project / "src/.git").exists()
    assert locate(project / "src") == (project / "src/.probook", project)
    assert find(project / "src/.probook/notes") == project / "src"
    files = agent.Notebook(project).app.call("tree", {})["repos"][0]["files"]
    assert files == ["src/cart.py"]
    # Reading creates nothing anywhere.
    empty = tmp_path / "empty"
    empty.mkdir()
    monkeypatch.setenv("PROBOOK_CWD", str(empty))
    assert "probook init" in ask(capsys, "status", code=1)["error"] and not list(empty.iterdir())
    (tmp_path / "home").mkdir()
    assert "too big" in ask(capsys, "init", str(tmp_path / "home"), code=1)["error"]
    assert main(["nonsense"]) == 2


def test_pipes_are_utf8(project):
    env = {**os.environ, "PYTHONIOENCODING": "cp1252"}
    run = lambda *args, **kw: subprocess.run([sys.executable, "-m", "probook.cli", *args], env=env, cwd=BACKEND, capture_output=True, check=True, **kw).stdout  # noqa: E731
    run("write", "Arrow", input="a → 日".encode())
    assert "a → 日" in run("read", "Arrow").decode()


def test_citing_and_checking(project, capsys, monkeypatch):
    monkeypatch.setenv("PROBOOK_CWD", str(project / "src"))
    d = ask(capsys, "cite", "cart.py::Cart.total")
    assert d["cite"] == "![[shop:src/cart.py::Cart.total]]" and d["start"] == 2 and "return 1" in d["code"]
    assert "Similar: Cart.total" in ask(capsys, "cite", "cart.py::total", code=1)["error"]
    assert ask(capsys, "cite", "shop:src/cart.py#L6")["code"] == "def tax(x):"
    ask(capsys, "write", "Design/Cart", f"# Cart\n\n{d['cite']}\n")
    assert [n["note"] for n in ask(capsys, "refs", "cart.py::Cart")["notes"]] == ["Design/Cart"]
    assert ask(capsys, "refs", "cart.py::tax")["notes"] == []
    assert ask(capsys, "check")["problems"] == []
    code = project / "src/cart.py"
    code.write_text(code.read_text().replace("return 1", "return 2"))
    assert ask(capsys, "check", code=1)["problems"][0]["status"] == "changed"
    ask(capsys, "review", "cart")
    assert ask(capsys, "check")["problems"] == []
    code.write_text(code.read_text().replace("total", "amount"))
    assert ask(capsys, "check", code=1)["problems"][0]["status"] == "broken"
    assert ask(capsys, "append", "Cart", "![[shop:gone.py]]")["problems"][-1]["cite"] == "![[shop:gone.py]]"


def test_notes_from_elsewhere_are_not_reviewed(project, capsys):
    code, notes = project / "src/cart.py", project / ".probook/notes"
    cite = "![[shop:src/cart.py::tax]]"
    (notes / "Tax.md").write_text(f"# Tax\n\n{cite}\n", encoding="utf-8")
    code.write_text(code.read_text().replace("return x", "return -x"))
    [p] = ask(capsys, "check", code=1)["problems"]
    assert p["status"] == "unreviewed"
    # Looking at it or editing around it is no review.
    app = agent.Notebook(project).app
    seg = lambda: next(s for s in app.call("render", {"note": "Tax", "text": (notes / "Tax.md").read_text()})["segments"] if s["type"] == "cite")  # noqa: E731
    assert seg()["unreviewed"] and not seg()["stale"]
    ask(capsys, "append", "Tax", "More text")
    assert ask(capsys, "check", code=1)["problems"][0]["status"] == "unreviewed"
    ask(capsys, "review", "Tax")
    assert ask(capsys, "check")["problems"] == [] and not seg()["unreviewed"]
    # A citation that is just being typed is not on disk yet and gets no hint.
    typed = app.call("render", {"note": "Tax", "text": "![[shop:src/cart.py::Cart]]"})["segments"][0]
    assert not typed["unreviewed"] and not typed["stale"]
    # Copies take the state along.
    copy = app.call("note.copy", {"name": "Tax"})["name"]
    assert ask(capsys, "check", copy)["problems"] == []
    code.write_text(code.read_text().replace("return -x", "return 0"))
    assert {(p["note"], p["status"]) for p in ask(capsys, "check", code=1)["problems"]} == {("Tax", "changed"), (copy, "changed")}


def test_writing_overwrites_nothing(project, capsys):
    v1 = ask(capsys, "write", "A", "one\ntwo\nthree\nfour\nfive\n")["version"]
    assert "already exists" in ask(capsys, "write", "A", "new", code=1)["error"]
    v2 = ask(capsys, "edit", "A", "two", "TWO")["version"]
    assert "changed since" in ask(capsys, "write", "A", "new", "--version", v1, code=1)["error"]
    assert "2 times" in ask(capsys, "edit", "A", "o", "x", code=1)["error"]
    v = Vault(project)
    base = "one\ntwo\nthree\nfour\nfive\n"
    # The window only knows `base`; the agent's change survives anyway.
    assert v.save_note("A", base.replace("five", "FIVE"), base)["text"] == "one\nTWO\nthree\nfour\nFIVE\n"
    done = v.save_note("A", base.replace("two", "2"), base)
    assert done == {"conflict": "A conflict"} and "TWO" in v.read_note("A conflict") and "\n2\n" in v.read_note("A")
    # A source file stays untouched on a conflict.
    text = v.read_file("shop", "src/cart.py")
    (project / "src/cart.py").write_text(text.replace("return x", "return 9"))
    assert "return 9" in v.save_file("shop", "src/cart.py", text.replace("return x", "return 8"), text)["conflict"]
    assert "return 9" in v.read_file("shop", "src/cart.py")
    ask(capsys, "write", "A", "new", "--version", agent.version(v.read_note("A")))
    assert v.read_note("A") == "new\n" and v2


def test_agents(project, capsys, monkeypatch):
    (project / ".mcp.json").write_text('{"mcpServers": {"other": {"command": "x"}}}')
    ask(capsys, "agents")
    servers = json.loads((project / ".mcp.json").read_text())["mcpServers"]
    assert set(servers) == {"other", "probook"} and servers["probook"]["args"] == ["mcp"]
    skill = project / ".claude/skills/probook/SKILL.md"
    assert skill.read_text().startswith("---\nname: probook\n")
    skill.write_text("mine")
    assert "--force" in ask(capsys, "agents", code=1)["error"] and skill.read_text() == "mine"
    (project / ".mcp.json").write_text("broken")
    assert "nothing was written" in ask(capsys, "agents", "--force", code=1)["error"] and skill.read_text() == "mine"


def test_mcp(project):
    def msg(i, method, **params):
        return {"jsonrpc": "2.0", "id": i, "method": method, "params": params}

    def use(i, tool, **args):
        return msg(i, "tools/call", name=tool, arguments=args)
    lines = [msg(1, "initialize", protocolVersion="2025-06-18"), {"jsonrpc": "2.0", "method": "notifications/initialized"}, msg(2, "tools/list"),
             use(3, "cite", target="src/cart.py::tax"), use(4, "write_note", note="Tax", text="# Tax\n\n![[shop:src/cart.py::tax]]"),
             use(5, "find_notes", target="src/cart.py::tax"), use(6, "read_note", note="Tax"), use(7, "edit_note", note="Tax", old="is missing", new=""),
             use(8, "read_note", note=5), use(9, "nope"), msg(10, "resources/list")]
    p = subprocess.run([sys.executable, "-m", "probook.cli", "mcp"], cwd=BACKEND, text=True, capture_output=True, timeout=30,
                       input="\n".join(map(json.dumps, lines)) + "\nkein json\n", env={**os.environ, "PROBOOK_CWD": str(project)})
    replies = {r["id"]: r for r in map(json.loads, p.stdout.splitlines())}
    text = {i: r["result"]["content"][0]["text"] for i, r in replies.items() if i and "content" in r.get("result", {})}
    assert replies[1]["result"]["protocolVersion"] == "2025-06-18" and len(replies[2]["result"]["tools"]) == 12
    assert "![[shop:src/cart.py::tax]]" in text[3] and "Tax:3" in text[5] and "return x" in text[6]
    assert replies[7]["result"]["isError"] and replies[8]["result"]["isError"]
    assert replies[9]["error"]["code"] == -32602 and replies[10]["error"]["code"] == -32601 and replies[None]["error"]["code"] == -32700
