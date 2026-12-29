"""Terminal interface without a terminal, with the real backend and simulated keys."""
import asyncio
import json
import os
import sqlite3
import subprocess
from pathlib import Path

import pytest
from textual.widgets import DataTable, Select, TextArea

from probook import agent, config, nvim
from probook.doc import Cite
from probook.headings import Painter
from probook.tui import Card, CheatSheet, Confirm, Database, GitPage, Note, ProBook, slug


@pytest.fixture
def project(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "config"))
    for k in ("EDITOR", "VISUAL"):
        monkeypatch.setenv(k, "nano")
    for k in ("WAYLAND_DISPLAY", "DISPLAY"):  # the person's clipboard stays untouched
        monkeypatch.delenv(k, raising=False)
    for k in ("GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"):
        monkeypatch.setenv(k, "t@t")
    p = tmp_path / "shop"
    p.mkdir()
    (p / "cart.py").write_text("def total(x):\n    return x\n")
    subprocess.run(["git", "init", "-q", "-b", "main"], cwd=p, check=True)
    agent.create(p)
    agent.Notebook(p).write("Cart", "# Cart\n\n![[shop:cart.py::total]]\n\n```python\nprint(6 * 7)\n```\n")
    return p


async def until(pilot, what):
    for _ in range(200):
        if what():
            return
        await pilot.pause(0.05)
    raise AssertionError(f"timed out; focus {pilot.app.focused}, panes {[(p.docs, p.hint.display) for p in pilot.app.tiles.panes()]}")


def test_slug():
    assert slug("\n# My new File\nx") == "MynewFile"


def test_note_citation_running(project):
    async def go():
        app = ProBook(project, "cart")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: len(app.query(Card)) == 2)
            cite, block = app.query(Card)
            cite.focus()
            await pilot.press("c")
            assert app.clipboard == "def total(x):\n    return x"
            await pilot.press("y")
            assert app.clipboard == "![[shop:cart.py::total]]"
            block.query_one(".acts").scroll_visible(animate=False)
            await pilot.pause(0.2)
            await pilot.click(block.query_one(".acts"), offset=(1, 0))  # “Run” with the mouse
            await until(pilot, lambda: isinstance(app.screen, Confirm))
            assert not app.outputs  # nothing runs before consent
            await pilot.press("enter")
            await until(pilot, lambda: [o[1].strip() for o in app.outputs.values()] == ["42"])
            # Enter goes to the code; save a change
            cite.focus()
            await pilot.press("enter")
            await until(pilot, lambda: app.current and app.current.doc == ("file", "shop", "cart.py"))
            await until(pilot, lambda: app.current.editor.has_focus)
            await pilot.press("#", "ctrl+s")
            await until(pilot, lambda: (project / "cart.py").read_text().startswith("#def total"))
    asyncio.run(go())


def test_at_the_same_time_as_an_agent(project):
    file = project / ".probook/notes/Cart.md"

    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: len(app.query(Card)) == 2)
            await pilot.press("ctrl+e", "ctrl+e")
            note = app.current
            assert note.mode == "source"
            # The agent writes while someone types here: both survive.
            note.editor.cursor_location = (0, 6)
            await pilot.press("!")
            agent.Notebook(project).append("Cart", "From the agent")
            await until(pilot, lambda: "From the agent" in note.editor.text and "# Cart!" in note.editor.text)
            assert "# Cart!" in file.read_text() and "From the agent" in file.read_text()
            # Without a change here, the agent's appears by itself and the cursor stays on its line.
            row = note.editor.text.split("\n").index("```python")
            note.editor.cursor_location = (row, 2)
            agent.Notebook(project).edit("Cart", "# Cart!", "# Cart!\n\nTop")
            await until(pilot, lambda: "Top" in note.editor.text)
            assert note.editor.document.get_line(note.editor.cursor_location[0]) == "```python"
    asyncio.run(go())


def test_git_settings_new_note(project):
    async def go():
        app = ProBook(project)
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: app.current is not None)
            await pilot.press("ctrl+n")
            await pilot.pause()
            await pilot.press(*"Plan B", "enter")
            await until(pilot, lambda: (project / ".probook/notes/PlanB.md").exists())
            await until(pilot, lambda: app.current.doc == ("note", "PlanB"))
            await pilot.press("ctrl+g")
            await until(pilot, lambda: app.query(GitPage) and app.query_one(GitPage).files)
            page = app.query_one(GitPage)
            assert app.pane.active == ("git",) and page.display
            assert "cart.py" in [f["path"] for f in page.files]
            page.action_stage_all()
            await until(pilot, lambda: all(f["staged"] for f in page.files))
            page.query_one("#message").value = "one"
            page.act("commit")
            await until(pilot, lambda: page.commits and page.commits[0]["subject"] == "one")
            config.path().parent.mkdir(parents=True, exist_ok=True)
            config.path().write_text(json.dumps({"onboarded": True, "settings": {"theme": 1, "blame": False}}))
            app.set_theme_index(4)
            app.toggle_comments()
            saved = json.loads(config.path().read_text())
            assert saved["onboarded"] and saved["settings"] == {"theme": 4, "blame": False} and saved["cite_comments"] == [str(project)]
            await until(pilot, lambda: (project / "cart.py").read_text().startswith("# Cited in [[Cart]]\n"))
            while app.tiles.bodies:
                n = len(app.tiles.bodies)
                await pilot.press("ctrl+w")
                await until(pilot, lambda: len(app.tiles.bodies) < n)
            assert app.pane.hint.display and not app.query(TextArea)
    asyncio.run(go())


def test_tiles(project):
    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(150, 45)) as pilot:
            await until(pilot, lambda: app.current is not None)
            cart, start, code = ("note", "Cart"), ("note", "Start"), ("file", "shop", "cart.py")
            await pilot.press("alt+v")
            await until(pilot, lambda: len(app.tiles.panes()) == 2 and app.pane.hint.has_focus)
            await app.open_doc(code)
            await pilot.press("alt+s")
            await until(pilot, lambda: len(app.tiles.panes()) == 3)
            await app.open_doc(start)
            await pilot.pause(0.3)
            r = {d: app.tiles.bodies[d].region for d in (cart, code, start)}
            assert r[cart].right < r[code].x and r[code].bottom < r[start].y and r[code].x == r[start].x and r[cart].height == 43
            # The focus moves by direction, the size changes, the tab moves together with its widget.
            await pilot.press("alt+up")
            await until(pilot, lambda: app.pane.active == code)
            await pilot.press("alt+left")
            await until(pilot, lambda: app.pane.active == cart)
            await pilot.press("alt+plus", "alt+plus")
            await pilot.pause(0.2)
            assert app.tiles.bodies[cart].region.width > r[cart].width
            body = app.tiles.bodies[cart]
            await pilot.press("alt+shift+right")
            await until(pilot, lambda: len(app.tiles.panes()) == 2)
            assert app.tiles.bodies[cart] is body and app.tiles.pane_of(cart) is app.tiles.pane_of(code)
            # With the mouse: drag a tab to the left edge of the lower tile.
            low = app.tiles.pane_of(start)
            bar = app.tiles.pane_of(cart).bar
            x = next(a for a, b, d in bar.spots if d == cart) + 2
            target = low.bar.region
            await pilot.mouse_down(bar, offset=(x, 0))
            await pilot.hover(app.tiles.bodies[start], offset=(3, 8))
            await pilot.pause(0.1)
            assert app.tiles.marker.display
            await pilot.mouse_up(app.tiles.bodies[start], offset=(3, 8))
            await until(pilot, lambda: len(app.tiles.panes()) == 3)
            await pilot.pause(0.2)
            assert body.region.x == target.x and app.tiles.bodies[start].region.x > body.region.right and not app.tiles.marker.display
            # Closing the last tab closes the tile.
            await pilot.press("alt+w")
            await until(pilot, lambda: len(app.tiles.panes()) == 2 and cart not in app.tiles.bodies)
    asyncio.run(go())


def test_sidebar_fits_its_entries(project):
    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(150, 45)) as pilot:
            await until(pilot, lambda: app.current is not None)
            side = app.query_one("#side")
            await until(pilot, lambda: side.size.width == len("9 uncommitted changes") + 2)
            name = "A rather long name for a note"
            agent.Notebook(project).write(name, "x")
            await until(pilot, lambda: len(name) < side.size.width <= len(name) + 6)
            agent.Notebook(project).write("long " * 20 + "name", "x")
            await until(pilot, lambda: 45 <= side.size.width <= 50)
            await pilot.resize_terminal(90, 45)
            await until(pilot, lambda: side.size.width <= 30)
    asyncio.run(go())


# Cited in [[Development/Tests and CI]]
def test_notes_from_elsewhere_ask_for_a_review(project):
    (project / ".probook/notes/Other.md").write_text("# Other\n\n![[shop:cart.py::total]]\n", encoding="utf-8")

    async def go():
        app = ProBook(project, "Other")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: len(app.query(Card)) == 1 and app.query(".stale"))
            app.query_one(Card).focus()
            await pilot.press("m")
            await until(pilot, lambda: not app.query(".stale"))
            assert agent.Notebook(project).check("Other")["problems"] == []
    asyncio.run(go())


def test_database(project):
    with sqlite3.connect(project / "shop.db") as db:
        db.executescript("CREATE TABLE items (id INTEGER, name TEXT); CREATE TABLE orders (id INTEGER);")
        db.executemany("INSERT INTO items VALUES (?, ?)", [(i, None if i == 1 else f"item {i}") for i in range(250)])
    db.close()

    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: app.query(Card))
            await app.open_doc(("file", "shop", "shop.db"))
            grid = app.query_one(Database).query_one(DataTable)
            await until(pilot, lambda: grid.row_count == 200)
            assert str(grid.get_row_at(1)[1]) == "NULL"
            await until(pilot, lambda: grid.has_focus)
            await pilot.press("n")
            await until(pilot, lambda: grid.row_count == 50)
            await pilot.press("n")  # there is no third page
            await pilot.press("p")
            await until(pilot, lambda: grid.row_count == 200)
            app.query_one("#tables", Select).value = "orders"
            await until(pilot, lambda: grid.row_count == 0 and len(grid.columns) == 1)
    asyncio.run(go())


def test_markdown_files(project):
    (project / "docs").mkdir()
    (project / "docs/a.md").write_text("# A\n\n<img width=\"3\" alt=\"Picture\" src=\"x.png\" />\n\n> [!Danger] Careful\n> Text\n\n![[shop:cart.py::total]]\n")

    async def go():
        app = ProBook(project)
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: app.current is not None)
            await app.open_doc(("file", "shop", "docs/a.md"))
            await until(pilot, lambda: isinstance(app.current, Note) and len(app.current.query(Card)) == 1)
            assert app.current.mode == "read"
            shown = json.loads(app.current.shown)
            assert "![Picture](x.png)" in shown[0]["text"]
            await pilot.press("ctrl+e")
            assert app.current.mode == "split" and app.current.editor.display
            # Only notes keep track of which code was reviewed.
            assert not any("a.md" in k for k in app.book.vault.reviewed())
    asyncio.run(go())


@pytest.mark.skipif(not nvim.available(), reason="nvim is missing")
def test_neovim(project, tmp_path, monkeypatch):
    for k in ("XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
        monkeypatch.setenv(k, str(tmp_path / k))
    monkeypatch.setenv("VISUAL", "/usr/bin/nvim")
    file, note_file = project / "cart.py", project / ".probook/notes/Cart.md"

    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: len(app.query(Card)) == 2)
            note = app.current
            assert note.editor.process is None  # reading starts no Neovim
            await pilot.press("ctrl+e")
            await until(pilot, lambda: note.editor.lines and note.editor.has_focus)
            assert note.editor.text == note.base and not note.dirty
            await pilot.press("o", *"Hello <b>", "escape")
            await until(pilot, lambda: note_file.read_text().startswith("# Cart\nHello <b>\n"))  # saves by itself
            await until(pilot, lambda: "Hello" in note.shown)  # and the preview next to it follows
            # An agent writes into the same note; the cursor stays where it is.
            agent.Notebook(project).append("Cart", "From the agent")
            await until(pilot, lambda: "From the agent" in note.editor.text and not note.dirty)
            await pilot.pause(0.3)
            assert note.editor.text == note_file.read_text()
            await pilot.press(*"yyp")
            await until(pilot, lambda: note.editor.text.startswith("# Cart\nHello <b>\nHello <b>\n"))
            # File: :w saves through ProBook and merges, Ctrl+W belongs to Neovim.
            await app.open_doc(("file", "shop", "cart.py"), 2)
            code = app.current
            await until(pilot, lambda: code.editor.lines and code.editor.has_focus and code.editor.row == 1)
            assert code.editor.caret() is None  # the cell draws a block itself
            await pilot.press("A")
            await until(pilot, lambda: code.editor.caret() is not None)
            row, col = code.editor.cursor
            assert code.editor.caret() == (code.editor.region.offset + (col, row), 6)
            await pilot.press(*" + 1", "escape")
            await until(pilot, lambda: code.dirty)
            await pilot.press("ctrl+w", "s")
            # The cheat sheet leaves Neovim the focus; switching tabs works from there too.
            sheet = app.query_one(CheatSheet)
            await pilot.press("alt+h")
            await until(pilot, lambda: sheet.display and sheet.region.right <= 140 and sheet.region.height > 20)
            assert code.editor.has_focus
            await pilot.press("alt+pageup")
            await until(pilot, lambda: app.current is note)
            await pilot.press("alt+pagedown", "alt+h")
            await until(pilot, lambda: code.editor.has_focus and not sheet.display)
            file.write_text("import os\n\n\n" + file.read_text())
            await pilot.press(*":w", "enter")
            await until(pilot, lambda: file.read_text() == "import os\n\n\ndef total(x):\n    return x + 1\n" and code.editor.text == file.read_text())
            # Moving to another tile keeps the process.
            pid = code.editor.process.pid
            await pilot.press("alt+shift+right")
            await until(pilot, lambda: len(app.tiles.panes()) == 2)
            assert code.editor.process.pid == pid and code.editor.process.returncode is None
            await until(pilot, lambda: code.editor.has_focus)
            await pilot.press(*"Go# End", "escape", *":wqa", "enter")
            await until(pilot, lambda: ("file", "shop", "cart.py") not in app.tiles.bodies and len(app.tiles.panes()) == 1)
            assert file.read_text().endswith("# End\n")
            await pilot.press("alt+q")
            await until(pilot, lambda: note.editor.process.returncode is not None)
    asyncio.run(go())


@pytest.mark.parametrize("key, char, code", [("a", "a", "a"), ("less_than_sign", "<", "<lt>"), ("ctrl+w", None, "<C-w>"), ("escape", "\x1b", "<Esc>"), ("shift+tab", None, "<S-Tab>"),
                                             ("ctrl+left_square_bracket", None, "<C-[>"), ("alt+j", None, "<M-j>"), ("f5", None, "<F5>"), ("ä", "ä", "ä"), ("ctrl+@", "\x00", "<C-Space>")])
def test_keys(key, char, code):
    assert nvim.keycode(key, char) == code


def test_headings_as_pictures():
    sent = []
    p = Painter((10, 21), sent.append)
    number, cols, rows = p.picture("A heading", 1, 80, "#cfbcff")
    assert rows == 2 and 10 < cols < 40 and sent[0].startswith(f"\x1b_Ga=T,U=1,q=2,f=100,i={number},c={cols},r=2,") and sent[-1].endswith("\x1b\\")
    n = len(sent)
    assert p.picture("A heading", 1, 80, "#cfbcff")[0] == number and len(sent) == n  # sent only once
    assert p.picture("A heading", 3, 80, "#cfbcff")[1] < cols
    assert p.picture("A very long heading that has to wrap", 1, 30, "#cfbcff")[2] > 2


def test_output_explains_snippets():
    from probook.api import _explain
    js, py = Cite("r", "main.js", "loadSettings"), Cite("r", "a.py", "f")
    failed = {"ok": False, "text": "error: Expected \";\""}
    assert "is a method" in _explain(js, "\tasync loadSettings() {\n\t}", failed)
    assert _explain(js, "function loadSettings() {\n}", failed) == failed["text"]
    assert "nothing calls it" in _explain(py, "def f(): pass", {"ok": True, "text": ""})
    assert _explain(py, "print(1)", {"ok": True, "text": "1\n"}) == "1\n"


def test_callouts():
    from probook.tui import callouts
    assert callouts("> [!Danger]\n> Text") == "> **Danger**  \n> Text"
    assert callouts("> [!note]- My title\n> x") == "> **My title**  \n> x"


@pytest.mark.skipif(not nvim.available(), reason="nvim is missing")
@pytest.mark.parametrize("init", ["", "vim.o.number = false; vim.cmd.colorscheme('habamax')"])
def test_neovim_look(project, tmp_path, monkeypatch, init):
    for k in ("XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
        monkeypatch.setenv(k, str(tmp_path / k))
    folder = Path(os.environ["XDG_CONFIG_HOME"]) / "nvim"
    folder.mkdir(parents=True)
    (folder / "init.lua").write_text(init)

    async def go():
        app = ProBook(project, "Cart")
        async with app.run_test(size=(140, 45)) as pilot:
            await until(pilot, lambda: app.current is not None)
            await app.open_doc(("file", "shop", "cart.py"))
            view = app.current.editor
            await until(pilot, lambda: view.lines)
            state = lambda: view.request("nvim_exec_lua", "return {vim.g.colors_name, vim.o.number, vim.api.nvim_get_hl(0, {name = 'Title'}).fg or 0}", [])  # noqa: E731
            name, number, title = await state()
            if init:  # the person's own comes first
                assert (name, number) == ("habamax", False)
                return
            assert (name, number) == ("probook", True) and f"#{title:06x}" == app.current_theme.primary
            assert view.style(0).bgcolor.name == app.current_theme.background
            app.set_theme_index(4)
            await pilot.pause(0.3)
            name, _, title = await state()
            assert name == "probook" and f"#{title:06x}" == app.current_theme.primary and view.style(0).bgcolor.name == "#fef7ff"
    asyncio.run(go())


def test_no_wiki_links_in_code():
    from probook.doc import wiki_links
    assert wiki_links("`[[A]]` and [[B c]], ``x`[[D]]``") == "`[[A]]` and [B c](zb:B%20c), ``x`[[D]]``"
