"""ProBook in the terminal: the same notes, citations, Git and search as in the window, the same backend."""
import asyncio
import difflib
import hashlib
import json
import os
import posixpath
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path, PurePosixPath

from rich.style import Style
from rich.syntax import Syntax
from rich.text import Span, Text
from textual import on, work
from textual.app import App, ComposeResult, SystemCommand
from textual.binding import Binding
from textual.containers import Horizontal, Vertical, VerticalScroll
from textual.screen import ModalScreen
from textual.message import Message
from textual.widgets import Button, DataTable, Footer, Input, Label, Markdown, OptionList, Select, Static, Switch, TextArea, Tree
from textual.widgets.option_list import Option

from . import api, config, database, nvim, themes
from .cite import Cite
from .headings import Page, Painter, cell_pixels
from .symbols import GRAMMARS, language
from .tiles import SIDES, Pane, TabBar, Tiles

LEXERS = {"py": "python", "pyi": "python", "rs": "rust", "mjs": "js", "cjs": "js", "h": "c", "cc": "cpp", "hpp": "cpp", "yml": "yaml", "md": "markdown", "phtml": "php", "txt": "text"}
EDITOR = {"py": "python", "pyi": "python", "rs": "rust", "js": "javascript", "jsx": "javascript", "mjs": "javascript", "cjs": "javascript", "md": "markdown", "yml": "yaml", "sh": "bash", "htm": "html", "svg": "xml"}
CALLOUT = re.compile(r"^(\s*(?:>\s*)+)\[!(\w+)\][+-]?[ \t]*(.*)$", re.M)
SLUG_DROP = set('\\/:*?"<>|#[]^`~')


def slug(text: str) -> str:
    """File name from the first line, as in the window (explorer.rs, title_slug)."""
    line = next((s for l in text.splitlines() if (s := l.strip())), "")
    return "".join(c for c in line.lstrip("#> ") if not c.isspace() and c.isprintable() and c not in SLUG_DROP)[:60].lstrip(".")


def callouts(text: str) -> str:
    """> [!info] Title → a bold title line in the quote."""
    return CALLOUT.sub(lambda m: f"{m[1].rstrip()} **{m[3].strip() or m[2].capitalize()}**  ", text)


def is_markdown(path: str) -> bool:
    return language(path).lower() in ("md", "markdown")


def highlight(code: str, lang: str, dark: bool, start: int | None = None) -> Text:
    from pygments.lexers import get_lexer_by_name
    lang = LEXERS.get(lang.lower(), lang.lower()) or "text"
    try:
        # PHP snippets rarely start with <?php.
        lexer = get_lexer_by_name(lang, **({"startinline": True} if lang == "php" else {}))
    except Exception:
        lexer = get_lexer_by_name("text")
    text = Syntax("", lexer, theme="monokai" if dark else "friendly").highlight(code)
    text.rstrip()
    # Only the text colors: the background comes from the theme.
    text.style = ""
    plain = lambda s: Style(color=s.color, bold=s.bold, italic=s.italic) if isinstance(s, Style) else s  # noqa: E731
    text.spans = [Span(s.start, s.end, plain(s.style)) for s in text.spans]
    if start is None:
        return text
    lines = text.split("\n", allow_blank=True)
    width = len(str(start + len(lines) - 1))
    return Text("\n").join(Text.assemble((f"{n:>{width}}  ", "dim"), line) for n, line in enumerate(lines, start))


KEYS = {
    "Tabs": [("Alt+PgUp / PgDn", "previous / next tab"), ("Alt+W", "close tab or empty tile"), ("Alt+Shift+Arrows", "move tab to the next tile"), ("Drag a tab", "to a tile or its edge")],
    "Tiles": [("Alt+V", "new tile on the right"), ("Alt+S", "new tile below"), ("Alt+Arrows", "go to a tile or the sidebar"), ("Alt+Plus / Minus", "larger / smaller"),
              ("Drag a line", "resize")],
    "Everywhere": [("Alt+P", "search notes and code"), ("Alt+E", "view: read, split, source"), ("Alt+B", "sidebar"), ("Alt+G", "source control"), ("Alt+T", "terminal"),
                   ("F1", "all commands"), ("Alt+Q", "quit")],
    "Outside Neovim": [("Ctrl+N", "new note"), ("Ctrl+S", "save"), ("F2", "rename"), ("F6", "cite selected lines"), ("Ctrl+R", "stop running code")],
    "On a citation": [("R", "run"), ("Enter", "go to code"), ("C / Y", "copy code / citation"), ("H", "history"), ("M", "mark reviewed")],
}


class CheatSheet(VerticalScroll, can_focus=False):
    """Lies above the content and takes no focus, so that the keys can be tried right away."""

    def compose(self) -> ComposeResult:
        for title, keys in KEYS.items():
            yield Label(title, classes="section")
            for key, what in keys:
                with Horizontal():
                    yield Static(key, classes="key", markup=False)
                    yield Static(what, markup=False)
        yield Static("Alt+H hides this", classes="hint")


class Prompt(ModalScreen[str | None]):
    BINDINGS = [("escape", "dismiss(None)", "Cancel")]

    def __init__(self, title: str, value: str = "", hint: str = ""):
        super().__init__()
        self.heading, self.value, self.hint = title, value, hint

    def compose(self) -> ComposeResult:
        with Vertical(classes="dialog"):
            yield Label(self.heading, classes="heading", markup=False)
            yield Input(self.value, placeholder=self.hint)

    @on(Input.Submitted)
    def done(self, event: Input.Submitted):
        self.dismiss(event.value.strip() or None)


class Confirm(ModalScreen[str | None]):
    """A question with buttons; the result is the label of the chosen one."""
    BINDINGS = [("escape", "dismiss(None)", "Cancel"), ("left", "app.focus_previous"), ("right", "app.focus_next")]

    def __init__(self, title: str, body: str, *choices: str, lang: str | None = None):
        super().__init__()
        self.heading, self.body, self.choices, self.lang = title, body, choices, lang

    def compose(self) -> ComposeResult:
        with Vertical(classes="dialog"):
            yield Label(self.heading, classes="heading", markup=False)
            with VerticalScroll(classes="body", can_focus=False):
                yield Static(highlight(self.body, self.lang, self.app.current_theme.dark) if self.lang else Text(self.body))
            with Horizontal(classes="buttons"):
                for c in self.choices:
                    yield Button(c, name=c, variant="primary" if c == self.choices[0] else "default")
                yield Button("Cancel")

    @on(Button.Pressed)
    def chosen(self, event: Button.Pressed):
        self.dismiss(event.button.name)


class Search(ModalScreen[dict | None]):
    """Searches notes and code, like pressing Shift twice in the window."""
    BINDINGS = [("escape", "dismiss(None)", "Close"), Binding("down", "move(1)", show=False, priority=True), Binding("up", "move(-1)", show=False, priority=True)]

    def compose(self) -> ComposeResult:
        with Vertical(classes="dialog wide"):
            yield Input(placeholder="Search notes and code")
            yield OptionList()

    def on_mount(self):
        self.hits = []
        self.query_one(OptionList).can_focus = False
        self.show([{"kind": "note", "repo": None, "path": n, "line": 0, "text": ""} for n in self.app.tree_data.get("notes", [])])

    def show(self, hits: list[dict]):
        self.hits = hits
        ol = self.query_one(OptionList)
        ol.clear_options()
        for h in hits:
            row = Text.assemble(("note  " if h["kind"] == "note" else "code  ", "dim"), (h["path"], "bold"), (f":{h['line']}" if h["line"] else "", "dim"), f"  {h['text']}", no_wrap=True, overflow="ellipsis")
            ol.add_option(Option(row))
        ol.highlighted = 0 if hits else None

    @on(Input.Changed)
    @work(exclusive=True)
    async def look(self, event: Input.Changed):
        if len(event.value.strip()) < 2:
            return
        await asyncio.sleep(0.12)
        self.show((await self.app.ask("search", query=event.value))["hits"])

    def action_move(self, by: int):
        ol = self.query_one(OptionList)
        ol.action_cursor_down() if by > 0 else ol.action_cursor_up()

    @on(Input.Submitted)
    @on(OptionList.OptionSelected)
    def choose(self):
        i = self.query_one(OptionList).highlighted
        self.dismiss(self.hits[i] if i is not None and i < len(self.hits) else None)


class History(ModalScreen[None]):
    BINDINGS = [("escape", "dismiss(None)", "Close")]

    def __init__(self, cite: str, versions: list[dict]):
        super().__init__()
        self.cite, self.versions = cite, versions

    def compose(self) -> ComposeResult:
        with Vertical(classes="dialog wide"):
            yield Label(f"History of {self.cite}", classes="heading", markup=False)
            yield OptionList(*[Option(Text("  ".join(str(v.get(k, "")) for k in ("date", "author", "subject")))) for v in self.versions])
            with VerticalScroll():
                yield Static(id="diff")

    @on(OptionList.OptionHighlighted)
    def pick(self, event: OptionList.OptionHighlighted):
        self.query_one("#diff", Static).update(highlight(self.versions[event.option_index]["diff"], "diff", self.app.current_theme.dark))


class Actions(Static):
    """A line with click targets. Textual looks for their actions only here, so it passes them on to the card."""

    async def run_card(self, action: str):
        card = self.parent
        card.focus(scroll_visible=False)
        await card.run_action(action)

    async def action_card(self, action: str):
        await self.run_card(action)


class Card(Vertical, can_focus=True):
    """A citation or code block in the reading view."""
    BINDINGS = [("enter", "source", "Go to code"), ("r", "run", "Run"), ("c", "copy", "Copy code"), ("y", "copy_cite", "Copy citation"),
                ("h", "history", "History"), ("m", "reviewed", "Mark reviewed")]

    def __init__(self, seg: dict, note: str):
        super().__init__()
        self.seg, self.note = seg, note
        self.cite = seg.get("cite")
        self.key = hashlib.sha256(f"{note}|{self.cite}|{seg.get('lang')}|{seg.get('code')}".encode()).hexdigest()

    def compose(self) -> ComposeResult:
        s = self.seg
        broken = s.get("error")
        head = Text(s["title"] if self.cite else s["lang"] or "text", "bold")
        if s.get("start"):
            head.append(f"  Lines {s['start']}–{s['end']}" if s["end"] != s["start"] else f"  Line {s['start']}", "dim")
        yield Static(head, classes="head")
        if s.get("stale"):
            yield Static("The code changed since you last reviewed this note. Press m when the note still fits.", classes="stale")
        elif s.get("unreviewed"):
            yield Static("Not reviewed yet: this note was written outside of ProBook. Press m when it fits the code.", classes="stale")
        yield Static(Text(broken) if broken else highlight(s["code"], s["lang"], self.app.current_theme.dark, s.get("start")), classes="error" if broken else "code")
        if not broken:
            acts = [("run", "Run")] * bool(s.get("runnable")) + [("source", "Go to code")] * bool(self.cite) + [("copy", "Copy code")]
            acts += [("copy_cite", "Copy citation"), ("history", "History")] * bool(self.cite)
            yield Actions("   ".join(f"[@click=card('{a}')]{label}[/]" for a, label in acts), classes="acts")
        yield Static(id="output")

    def on_mount(self):
        if self.key in self.app.outputs:
            self.show_output()
        else:
            self.query_one("#output").display = False

    def show_output(self):
        out = self.app.outputs.get(self.key)
        w = self.query_one("#output", Static)
        w.display = out is not None
        if out:
            w.update(Text.from_ansi(out[1].rstrip("\n") or "No output"))
            w.set_class(not out[0], "failed")
            # The output is below the code and so often below the visible part.
            self.call_after_refresh(w.scroll_visible)

    def check_action(self, action: str, parameters) -> bool:
        need = {"source": self.cite, "history": self.cite, "copy_cite": self.cite, "run": self.seg.get("runnable"), "reviewed": self.seg.get("stale") or self.seg.get("unreviewed"), "copy": "code" in self.seg}
        return bool(need.get(action, True))

    def action_copy(self):
        self.app.copy(self.seg["code"], "Code copied")

    def action_copy_cite(self):
        self.app.copy(self.cite, "Citation copied")

    async def action_source(self):
        c = Cite.parse(self.cite)
        await self.app.open_doc(("file", c.repo, c.path), self.seg.get("start") if not c.rev else None)

    @work
    async def action_history(self):
        r = await self.app.ask("cite.history", cite=self.cite)
        self.app.push_screen(History(self.cite, r["versions"]))

    @work
    async def action_reviewed(self):
        await self.app.ask("cite.reviewed", note=self.note, cite=self.cite, hash=self.seg["hash"])
        self.seg["stale"] = self.seg["unreviewed"] = False
        await self.recompose()
        self.show_output()

    @work
    async def action_run(self):
        code, lang = self.seg["code"], self.seg["lang"]
        if self.key not in self.app.trusted:
            if await self.app.push_screen_wait(Confirm("Run this code?", code, "Run", lang=lang or "text")) != "Run":
                return
            self.app.trusted.add(self.key)
        self.app.outputs[self.key] = (True, "Running…  (Ctrl+R stops it)")
        self.show_output()
        try:
            r = await self.app.ask("run", lang=lang, code=code, key=self.key, cite=self.cite)
            self.app.outputs[self.key] = (r["ok"], r["text"])
        except Exception as e:
            self.app.outputs[self.key] = (False, str(e))
        # The view may have been rebuilt by now.
        for card in self.app.query(Card):
            if card.key == self.key and card.is_mounted:
                card.show_output()


class TextEditor(TextArea):
    """The built-in editor, with the same interface as NvimView."""

    def __init__(self, text: str, lang: str | None, **options):
        super().__init__(text, theme="css", tab_behavior="indent", soft_wrap=True, **options)
        self.indent_width = 4
        self.load_language(lang)
        # Mixed line endings would silently be unified when saving.
        self.read_only = self.text != text

    def load_language(self, ext: str | None):
        if not ext:
            return
        name = EDITOR.get(ext, ext)
        try:
            if name not in self.available_languages and ext in GRAMMARS:
                import importlib
                from tree_sitter import Language
                module, func = GRAMMARS[ext]
                m = importlib.import_module(module)
                query = getattr(m, "HIGHLIGHTS_QUERY", "")
                if ext in ("ts", "tsx"):  # only adds to the rules of JavaScript
                    query = importlib.import_module("tree_sitter_javascript").HIGHLIGHTS_QUERY + query
                self.register_language(name, Language(getattr(m, func)()), query)
            if name in self.available_languages:
                self.language = name
        except Exception:
            self.language = None  # without colors, then

    @property
    def cursor_row(self) -> int:
        return self.cursor_location[0]

    def goto(self, line: int):
        self.cursor_location = (min(line, self.document.line_count) - 1, 0)
        self.scroll_cursor_visible(center=True)

    def adopt(self, text: str):
        old, (row, col), scroll = self.text.split("\n"), self.cursor_location, self.scroll_offset
        self.load_text(text)
        self.read_only = self.text != text
        new, shift = self.text.split("\n"), 0
        for tag, a, b, c, d in difflib.SequenceMatcher(None, old, new, False).get_opcodes():
            if a <= row < b:
                shift = c - a if tag == "equal" else min(c, len(new) - 1) - row
        row = max(0, min(row + shift, len(new) - 1))
        self.cursor_location = (row, min(col, len(new[row])))
        self.scroll_to(scroll.x, scroll.y + shift, animate=False)

    def insert_after(self, row: int, block: str):
        self.insert(f"\n\n{block}\n", (row, len(self.document.get_line(row))))

    def saved(self):
        pass

    def selection_rows(self) -> tuple[int, int]:
        (a, _), (b, col) = sorted((self.selection.start, self.selection.end))
        return a, b if col or a == b else b - 1

    async def unsaved_elsewhere(self) -> list[str]:
        return []


class Document(Vertical):
    """An open note or file. `base` is the version on disk that the text started from."""

    class Finished(Message):
        """Neovim was closed with :q."""

        def __init__(self, doc: tuple, ready: bool):
            super().__init__()
            self.doc, self.ready = doc, ready

    def __init__(self, doc: tuple, text: str):
        super().__init__()
        self.doc, self.base = doc, text
        self.saving = asyncio.Lock()
        self.stamp = None
        self.edited = 0.0

    def make_editor(self, lang: str | None, **options):
        if self.app.editor_name == "nvim":
            self.editor = nvim.NvimView(self.path, self.base, self.app.folder)
        else:
            self.editor = TextEditor(self.base, lang, **options)
        self.clean = self.editor.text
        return self.editor

    @property
    def dirty(self) -> bool:
        return self.is_mounted and self.editor.text != self.clean

    @property
    def path(self) -> Path:
        v = self.app.book.vault
        return v._note(self.doc[1]) if self.doc[0] == "note" else v.repo_dir(self.doc[1]) / self.doc[2]

    @on(TextArea.Changed)
    @on(nvim.NvimView.Edited)
    def changed(self):
        self.edited = time.monotonic()
        self.app.retitle(self)

    @on(nvim.NvimView.Write)
    @work
    async def written(self, event):
        event.stop()
        await self.save()
        self.app.comments_later()

    @on(nvim.NvimView.Ended)
    async def ended(self, event):
        event.stop()
        async with self.saving:  # a :wq is saved first
            pass
        self.post_message(self.Finished(self.doc, event.ready))

    async def save(self) -> bool:
        async with self.saving:
            if not self.dirty:
                return True
            text = self.editor.text
            where = {"name": self.doc[1]} if self.doc[0] == "note" else {"repo": self.doc[1], "path": self.doc[2]}
            r = await self.app.ask(f"{self.doc[0]}.write", text=text, base=self.base, **where)
            if "conflict" in r and self.doc[0] == "file":
                self.base = r["conflict"]
                self.app.notify("The file was changed on disk in the same lines. Save again to replace that version", severity="error", timeout=10)
                return False
            self.base = self.clean = text
            if self.editor.text == text:
                self.editor.saved()
            if "text" in r:
                self.adopt(r["text"])
            if "conflict" in r:
                self.app.notify(f"This note was changed elsewhere in the same lines. That version is in “{r['conflict']}”", severity="warning", timeout=12)
            self.app.retitle(self)
            return True

    def adopt(self, text: str):
        """Show someone else's change as long as nothing is unsaved here; the cursor stays with its line."""
        if self.dirty or text == self.base:
            return
        self.editor.adopt(text)
        self.base, self.clean = text, self.editor.text
        self.changed()

    async def follow_disk(self):
        try:
            st = await asyncio.to_thread(self.path.stat)
            stamp = (st.st_mtime_ns, st.st_size)
            if stamp == self.stamp or self.dirty or self.saving.locked() or st.st_size > 4_000_000:
                return
            text = (await asyncio.to_thread(self.path.read_bytes)).decode("utf-8")
        except (OSError, ValueError):
            return
        if not self.saving.locked():
            self.stamp = stamp
            self.adopt(text)

    def goto(self, line: int | None):
        if line:
            self.editor.goto(line)

    def action_cite(self):
        """Citation of the selected lines to the clipboard; without a selection, of the line at the cursor."""
        if self.doc[0] == "file":
            a, b = self.editor.selection_rows()
            self.app.copy(str(Cite(self.doc[1], self.doc[2], lines=(a + 1, b + 1))), "Citation copied")


class Note(Document):
    """A note or a Markdown file from a repository, with the views Reading, Split and Source."""
    BINDINGS = [Binding("f6", "cite", "Cite selection")]
    MODES = ("read", "split", "source")

    def __init__(self, doc, text):
        super().__init__(doc, text)
        self.mode = "read"
        self.shown = None
        self.name_in_notes = doc[1] if doc[0] == "note" else f"{doc[1]}:{doc[2]}"

    def check_action(self, action: str, parameters) -> bool:
        return action != "cite" or self.doc[0] == "file"

    def compose(self) -> ComposeResult:
        with Horizontal():
            yield self.make_editor("md")
            yield VerticalScroll(id="page")

    def on_mount(self):
        self.set_mode("source" if not self.base.strip() else self.app.mode, focus=False)

    @property
    def target(self):
        """What gets the focus when the tab comes to the front."""
        return self.query_one("#page") if self.mode == "read" else self.editor

    def set_mode(self, mode: str, focus: bool = True):
        self.mode = self.app.mode = mode
        self.editor.display = mode != "read"
        self.query_one("#page").display = mode != "source"
        self.render_page()
        if focus:
            self.target.focus()

    @on(TextArea.Changed)
    @on(nvim.NvimView.Edited)
    def typed(self):
        self.render_page()

    @work(exclusive=True, group="render")
    async def render_page(self, force: bool = False):
        if self.mode == "source":
            return
        await asyncio.sleep(0.25 if self.mode == "split" else 0)
        text = self.editor.text
        segs = (await self.app.ask("render", note=self.name_in_notes, text=text, track=self.doc[0] == "note"))["segments"]
        state = json.dumps(segs)
        if state == self.shown and not force:
            return
        self.shown = state
        page, at = self.query_one("#page", VerticalScroll), self.query_one("#page").scroll_offset.y
        with self.app.batch_update():
            await page.remove_children()
            await page.mount_all([Page(callouts(s["text"]), open_links=False) if s["type"] == "text" else Card(s, self.name_in_notes) for s in segs]
                                 or [Static("This note is empty. Ctrl+E switches to the text.", classes="empty")])
        page.scroll_to(y=at, animate=False)

    @on(Markdown.LinkClicked)
    async def link(self, event: Markdown.LinkClicked):
        event.stop()
        if event.href.startswith("zb:"):
            await self.app.open_link(event.href[3:].replace("%20", " "))
        elif re.match(r"https?://", event.href):
            self.app.open_url(event.href)
        elif self.doc[0] == "file" and not re.match(r"\w+:|#", event.href):  # relative to the file, as on GitHub
            path = posixpath.normpath(posixpath.join(posixpath.dirname(self.doc[2]), event.href.split("#")[0].replace("%20", " ")))
            if any(path in r["files"] for r in self.app.tree_data["repos"] if r["name"] == self.doc[1]):
                await self.app.open_doc(("file", self.doc[1], path))
            else:
                self.app.notify(f"{path} does not exist", severity="warning", markup=False)


class File(Document):
    BINDINGS = [Binding("f6", "cite", "Cite selection")]

    def compose(self) -> ComposeResult:
        yield self.make_editor(language(self.doc[2]).lower(), show_line_numbers=True)

    @property
    def target(self):
        return self.editor


class Database(Vertical):
    """The tables of a SQLite file, page by page."""
    BINDINGS = [("n", "page(1)", "Next rows"), ("p", "page(-1)", "Previous rows"), ("r", "page(0)", "Read again")]

    def __init__(self, doc: tuple):
        super().__init__()
        self.doc, self.data = doc, {}

    @property
    def target(self):
        return self.query_one(DataTable)

    def compose(self) -> ComposeResult:
        yield Select([], id="tables", prompt="No tables")
        yield DataTable(cursor_type="cell", zebra_stripes=True)
        yield Static(id="rows", classes="hint")

    def on_mount(self):
        self.load(None, 0)

    @work(exclusive=True, group="database")
    async def load(self, table: str | None, offset: int):
        try:
            self.data = d = await self.app.ask("database.read", repo=self.doc[1], path=self.doc[2], table=table, offset=offset)
        except Exception as e:
            self.query_one("#rows", Static).update(Text(f"Couldn't read this database: {e}"))
            return
        choice = self.query_one("#tables", Select)
        with choice.prevent(Select.Changed):
            choice.set_options([(t["name"] + ("  (view)" if t["view"] else ""), t["name"]) for t in d["tables"]])
            if d["table"]:
                choice.value = d["table"]
        grid = self.query_one(DataTable)
        grid.clear(columns=True)
        grid.add_columns(*(Text(c["name"], "bold") for c in d["columns"]))
        for row in d["rows"]:
            grid.add_row(*(Text("NULL", "dim italic") if v is None else Text(v.replace("\n", "⏎")[:60]) for v in row))
        self.query_one("#rows", Static).update(database.span(d) + "  Read only")

    @on(Select.Changed, "#tables")
    def pick(self, event: Select.Changed):
        if event.value != self.data.get("table"):
            self.load(event.value, 0)

    def action_page(self, step: int):
        d = self.data
        offset = d.get("offset", 0) + step * d.get("page", 0)
        if offset >= 0 and (step < 1 or len(d.get("rows", [])) == d.get("page")):
            self.load(d.get("table"), offset)


class GitPage(Vertical):
    """Source control: changes, commit, sync and history."""
    BINDINGS = [("space", "stage", "Stage/unstage"), ("a", "stage_all", "Stage all")]

    @property
    def target(self):
        return self.query_one("#changes")

    def compose(self) -> ComposeResult:
        with Horizontal(id="git"):
            with Vertical(id="git-left"):
                yield Select([("Notebook", "")] + [(r["name"], r["name"]) for r in self.app.tree_data["repos"]], allow_blank=False, id="repo")
                yield Static(id="branch")
                yield OptionList(id="changes")
                yield Input(placeholder="Commit message", id="message")
                with Horizontal(classes="buttons"):
                    for name in ("Commit", "Pull", "Push", "Fetch"):
                        yield Button(name, name=name.lower(), compact=True)
                yield Label("History", classes="section")
                yield OptionList(id="log")
            with VerticalScroll(id="git-diff"):
                yield Static("Choose a change or commit to see its diff.", id="diff")

    def on_mount(self):
        repos = self.app.tree_data["repos"]
        host = next((r["name"] for r in repos if r["name"] == self.app.book.vault.host_name), None)
        self.files, self.commits, self.loaded = [], [], None
        if host:
            self.query_one("#repo", Select).value = host
        self.refresh_git()

    @property
    def repo(self) -> str | None:
        return self.query_one("#repo", Select).value or None

    @on(Select.Changed, "#repo")
    @work(exclusive=True, group="git")
    async def refresh_git(self):
        repo = self.repo
        st, log = await asyncio.gather(self.app.ask("git.status", repo=repo), self.app.ask("graph", repo=repo, limit=200))
        state = json.dumps([repo, st, log])
        if state == self.loaded:
            return
        self.loaded = state
        self.files, self.commits = st["files"], log["commits"]
        self.query_one("#branch", Static).update(Text(f"{st['branch'] or 'detached'}  ↑{st['ahead']} ↓{st['behind']}" + ("" if st["remote"] else "  no remote")))
        ol = self.query_one("#changes", OptionList)
        at = ol.highlighted
        ol.clear_options()
        for f in self.files:
            letter = "U" if f["untracked"] else f["unstaged"] or f["staged"]
            ol.add_option(Option(Text.assemble(("● " if f["staged"] else "○ ", "bold"), (letter + " ", self.app.git_style(letter)), f["path"], no_wrap=True, overflow="ellipsis")))
        ol.highlighted = min(at or 0, len(self.files) - 1) if self.files else None
        log_list = self.query_one("#log", OptionList)
        log_list.clear_options()
        for c in self.commits:
            refs = f"({', '.join(c['refs'])}) " if c["refs"] else ""
            log_list.add_option(Option(Text.assemble(("◆ " if len(c["parents"]) > 1 else "• ", "bold"), (refs, "italic"), c["subject"], (f"  {c['author']}, {c['date']}", "dim"), no_wrap=True, overflow="ellipsis")))

    @on(OptionList.OptionHighlighted, "#changes")
    @work(exclusive=True, group="diff")
    async def show_change(self, event: OptionList.OptionHighlighted):
        f = self.files[event.option_index]
        r = await self.app.ask("git.diff", path=f["path"], repo=self.repo, staged=bool(f["staged"]) and not f["unstaged"])
        self.show_diff(r["diff"])

    @on(OptionList.OptionSelected, "#log")
    @work(exclusive=True, group="diff")
    async def show_commit(self, event: OptionList.OptionSelected):
        c = self.commits[event.option_index]
        files = (await self.app.ask("commit.files", id=c["id"], repo=self.repo))["files"]
        parts = [(await self.app.ask("commit.diff", id=c["id"], path=f["path"], repo=self.repo))["diff"] for f in files[:30]]
        more = f"\n… and {len(files) - 30} more files" if len(files) > 30 else ""
        self.show_diff(f"{c['subject']}\n{c['author']}, {c['date']}\n\n" + "\n".join(parts) + more)

    def show_diff(self, text: str):
        self.query_one("#diff", Static).update(highlight(text[:200_000] or "No text changes", "diff", self.app.current_theme.dark))

    @on(OptionList.OptionSelected, "#changes")
    def toggle(self):
        self.action_stage()

    @work
    async def action_stage(self):
        i = self.query_one("#changes", OptionList).highlighted
        if i is not None and self.files:
            f = self.files[i]
            await self.app.ask("git.stage", paths=[f["path"]], repo=self.repo, stage=bool(f["unstaged"] or f["untracked"] or not f["staged"]))
            self.refresh_git()

    @work
    async def action_stage_all(self):
        if paths := [f["path"] for f in self.files if f["unstaged"] or f["untracked"]]:
            await self.app.ask("git.stage", paths=paths, repo=self.repo)
            self.refresh_git()

    @on(Input.Submitted, "#message")
    def enter(self):
        self.act("commit")

    @on(Button.Pressed)
    def press(self, event: Button.Pressed):
        self.act(event.button.name)

    @work(group="git-act")
    async def act(self, what: str):
        await self.app.save_notes()
        message = self.query_one("#message", Input)
        if what == "commit":
            r = await self.app.ask("git.commit", message=message.value, repo=self.repo)
            message.value = ""
        else:
            r = await self.app.ask("git.remote", action=what, repo=self.repo)
        self.app.notify(r["message"])
        self.refresh_git()


class Settings(VerticalScroll):
    @property
    def target(self):
        return self.query_one("#comments")

    def compose(self) -> ComposeResult:
        yield Label("This notebook", classes="section")
        yield Static(Text(str(self.app.folder)))
        with Horizontal(classes="row"):
            yield Switch(self.app.cite_comments, id="comments")
            yield Static("Comments above cited code\nAdds “Cited in \\[\\[note]]” above the code that your notes quote. Switching it off removes the comments")
        yield Label("Editor", classes="section")
        yield Select([("Neovim, with your own configuration", "nvim"), ("Built-in", "builtin")] if nvim.available() else [("Built-in (install nvim to use it here)", "builtin")],
                     value=self.app.editor_name, allow_blank=False, id="editor")
        yield Static("Applies to notes and files you open from now on. In Neovim, :w saves and :q closes the tab.", classes="hint")
        yield Label("Appearance", classes="section")
        yield Select([(n, i) for i, n in enumerate(themes.NAMES)], value=self.app.theme_index, allow_blank=False, id="theme")
        yield Static("Shared with the window. Headings use its interface font, if your terminal can show pictures in text.", classes="hint")

    @on(Switch.Changed, "#comments")
    def comments(self, event: Switch.Changed):
        if event.value != self.app.cite_comments:
            self.app.toggle_comments()

    @on(Select.Changed, "#editor")
    def pick_editor(self, event: Select.Changed):
        if event.value != self.app.editor_name:
            self.app.editor_name = event.value
            config.update(lambda d: d.update(editor=event.value), config.cli_path())

    @on(Select.Changed, "#theme")
    def pick(self, event: Select.Changed):
        if event.value != self.app.theme_index:
            self.app.set_theme_index(event.value)


class SideTree(Tree):
    BINDINGS = [("y", "copy_cite", "Copy citation"), ("n", "new", "New note"), ("delete", "delete", "Delete note")]
    auto_expand = False
    show_root = False
    guide_depth = 2

    def check_action(self, action: str, parameters) -> bool | None:
        data = self.cursor_node.data if self.cursor_node else None
        if action == "copy_cite":
            return bool(data) and data[0] in ("file", "symbol")
        if action == "new":
            return self.id == "notes"
        if action == "delete":
            return bool(data) and data[0] == "note"
        return True

    def action_copy_cite(self):
        d = self.cursor_node.data
        self.app.copy(str(Cite(d[1], d[2], d[3] if d[0] == "symbol" else None)), "Citation copied")

    def action_new(self):
        d = self.cursor_node.data if self.cursor_node else None
        folder = d[1] if d and d[0] == "folder" else d[1].rpartition("/")[0] if d else ""
        self.app.new_note(folder)

    def action_delete(self):
        self.app.delete_note(self.cursor_node.data[1])

    def watch_cursor_line(self, old: int, new: int):
        super().watch_cursor_line(old, new)
        self.refresh_bindings()

    def fill(self, build):
        """Rebuild; unfolded entries and the cursor stay."""
        opened, at = set(), self.cursor_node.data if self.cursor_node else None

        def walk(node):
            for n in node.children:
                if n.is_expanded:
                    opened.add(n.data)
                walk(n)
        walk(self.root)
        first = not self.root.children
        self.clear()
        self.root.expand()
        build(self.root, opened, first)
        if at:
            def find(node):
                for n in node.children:
                    if n.data == at:
                        return n
                    if hit := find(n):
                        return hit
            # The lines are only final after the next refresh.
            self.call_after_refresh(lambda: (n := find(self.root)) and self.move_cursor(n))


class ProBook(App):
    TITLE = "ProBook"
    ENABLE_COMMAND_PALETTE = True
    COMMAND_PALETTE_BINDING = "f1"
    CSS = """
    Screen { background: $background; layers: default top; }
    CheatSheet { layer: top; dock: right; display: none; width: 50; max-width: 90%; height: auto; max-height: 100%; margin: 1 1 2 0; padding: 0 2 1 2; background: $panel; }
    CheatSheet Horizontal { height: 1; }
    CheatSheet .key { width: 19; text-style: bold; }
    CheatSheet Horizontal Static { height: 1; }
    CheatSheet .hint { margin-top: 1; }
    #side { width: 24; max-width: 33%; background: $surface; }
    #side Tree { background: $surface; padding: 0 1; scrollbar-size-vertical: 1; }
    #notes { height: auto; max-height: 50%; }
    #code { height: 1fr; }
    .title { height: 1; margin-top: 1; padding: 0 1; text-style: bold; color: $foreground; }
    .title:hover { background: $high; }
    #book { height: 2; padding: 0 1; color: $muted; }
    * { scrollbar-size-vertical: 1; }
    Tiles { width: 1fr; height: 1fr; background: $background; }
    TabBar { background: $surface; }
    Hint { color: $muted; content-align: center middle; }
    Hint:focus { color: $foreground; }
    #marker { background: $primary 40%; }
    Document, Document > Horizontal { height: 1fr; }
    NvimView { width: 1fr; height: 1fr; }
    TextArea { border: none; padding: 0 1; background: $background; width: 1fr; height: 1fr; }
    TextArea:focus { border: none; }
    #page { padding: 1 2; width: 1fr; }
    Markdown { background: transparent; margin: 0; padding: 0; }
    MarkdownHeader { content-align: left top; background: transparent; margin: 1 0; color: $primary; text-style: bold; }
    Card { height: auto; background: $panel; margin: 0 0 1 0; padding: 0 1; border-left: outer $high; }
    Card:focus { border-left: outer $primary; }
    Card Static { height: auto; }
    Card .code { margin: 1 0; }
    Card .acts { color: $muted; link-color: $primary; link-style: none; }
    Card .error, .failed { color: $error; }
    Card .stale { color: $warning; }
    Card #output { margin-top: 1; padding: 0 1; background: $background; }
    .empty, .hint { color: $muted; }
    #git-left { width: 46; padding: 0 1; }
    #git-diff { padding: 0 1; }
    #changes { height: 1fr; }
    #log { height: 1fr; }
    OptionList { border: none; background: transparent; }
    OptionList:focus { border: none; }
    .section { text-style: bold; color: $primary; margin-top: 1; }
    .buttons { height: auto; margin-top: 1; }
    .buttons Button { margin-right: 1; min-width: 9; width: auto; }
    Settings { padding: 1 2; }
    Database DataTable { height: 1fr; }
    Database #rows { height: 1; padding: 0 1; }
    .row { height: auto; margin-top: 1; }
    .row Static { width: 1fr; margin-left: 1; }
    Select { width: 40; }
    #repo { width: 1fr; }
    ModalScreen { align: center middle; background: $background 60%; }
    .dialog { width: 76; max-width: 95%; height: auto; max-height: 80%; background: $panel; padding: 1 2; }
    .dialog.wide { width: 110; height: 80%; }
    .dialog .heading { text-style: bold; margin-bottom: 1; }
    .dialog .body { height: auto; max-height: 20; }
    .dialog.wide OptionList { height: 1fr; margin-top: 1; }
    """
    BINDINGS = [
        Binding("alt+h", "keys", "Keys", priority=True),
        Binding("ctrl+p", "search", "Search", priority=True), Binding("ctrl+o", "search", show=False, priority=True),
        Binding("ctrl+n", "new_note", "New note", priority=True), Binding("ctrl+e", "mode", "View", priority=True),
        Binding("ctrl+s", "save", "Save", show=False, priority=True), Binding("ctrl+w", "close", "Close tab", priority=True),
        Binding("f2", "rename", "Rename", show=False), Binding("ctrl+g", "git", "Source control", priority=True),
        Binding("ctrl+b", "sidebar", "Sidebar", show=False, priority=True), Binding("f9", "terminal", "Terminal"),
        Binding("ctrl+r", "stop", "Stop code", show=False), Binding("ctrl+q", "quit", "Quit", priority=True),
        Binding("ctrl+pagedown", "tab(1)", show=False, priority=True), Binding("ctrl+pageup", "tab(-1)", show=False, priority=True),
        # Everything also works with Alt while Neovim gets the Ctrl keys.
        *[Binding(f"alt+{k}", a, show=False, priority=True) for k, a in {
            "p": "search", "e": "mode", "w": "close", "g": "git", "b": "sidebar", "q": "quit", "t": "terminal", "v": "split('right')", "s": "split('down')",
            "pagedown": "tab(1)", "pageup": "tab(-1)", "plus": "grow(0.05)", "equals_sign": "grow(0.05)", "minus": "grow(-0.05)"}.items()],
        *[Binding(f"alt+{side}", f"go('{side}')", show=False, priority=True) for side in SIDES],
        *[Binding(f"alt+shift+{side}", f"move('{side}')", show=False, priority=True) for side in SIDES],
    ]

    def __init__(self, folder: Path, note: str | None = None):
        super().__init__()
        self.folder, self.first = Path(folder), note
        self.book = api.App()
        self.tree_data = {"notes": [], "titles": {}, "folders": [], "repos": []}
        self.status, self.symbols = {}, {}
        self.outputs, self.trusted = {}, set()
        self.mode, self.count, self.last_note = "read", 0, None
        self.seen_tree = None
        self.comments_due = None
        self.settings = config.load()
        s = self.settings.get("settings")
        s = s if isinstance(s, dict) else {}
        self.theme_index = s.get("theme") if s.get("theme") in range(len(themes.NAMES)) else 0
        self.accent = s.get("accent")
        choice = config.load(config.cli_path()).get("editor")
        uses_nvim = "vi" in Path(os.environ.get("VISUAL") or os.environ.get("EDITOR") or "").name or (Path(os.environ.get("XDG_CONFIG_HOME") or "~/.config").expanduser() / "nvim").is_dir()
        self.editor_name = "nvim" if nvim.available() and (choice == "nvim" or choice is None and uses_nvim) else "builtin"
        font = s.get("ui_font")
        self.font_path = font.get("path") if isinstance(font, dict) else None
        self.painter = None
        for i in range(len(themes.NAMES)):
            self.register_theme(themes.theme(i, self.accent))
        self.theme = f"probook-{self.theme_index}"

    # ---- Structure

    def compose(self) -> ComposeResult:
        with Horizontal():
            with Vertical(id="side"):
                yield Static("Notes", classes="title", id="notes-title")
                yield SideTree("notes", id="notes")
                yield Static("Code", classes="title", id="code-title")
                yield SideTree("code", id="code")
                yield Static(id="book")
            yield Tiles()
        yield CheatSheet()
        yield Footer()

    async def on_mount(self):
        cell = None if self.is_headless else cell_pixels()
        if cell:
            self.painter = Painter(cell, lambda data: self._driver and self._driver.write(data), self.font_path)
        await self.ask("open", path=str(self.folder))
        for tree in self.query(SideTree):
            self.watch(tree, "virtual_size", self.fit_side, init=False)
        await self.load_tree()
        notes = self.tree_data["notes"]
        want = next((n for n in notes if self.first and n.lower() == self.first.lower()), None) or ("Start" if "Start" in notes else notes[0] if notes else None)
        if self.first and not any(n.lower() == self.first.lower() for n in notes):
            self.notify(f"There is no note “{self.first}”", severity="warning")
        if want:
            await self.open_doc(("note", want))
        self.set_interval(1.0, self.tick)
        self.set_interval(4.0, self.tick_tree)

    async def ask(self, method: str, **params):
        return await asyncio.to_thread(self.book.call, method, params)

    def _handle_exception(self, error: Exception) -> None:
        # Errors of the backend (Git, missing files) are messages, not a crash.
        cause = error
        while cause is not None and not isinstance(cause, (ValueError, OSError)) and type(cause).__module__.partition(".")[0] != "probook":
            cause = getattr(cause, "error", None) or cause.__cause__
        if cause is None:
            super()._handle_exception(error)
        else:
            self.notify(str(cause) or type(cause).__name__, severity="error", timeout=8, markup=False)

    def git_style(self, letter: str) -> str:
        v = self.current_theme
        return {"U": v.success, "A": v.success, "D": v.error}.get(letter, v.warning)

    # ---- Sidebar

    async def load_tree(self):
        data = await self.ask("tree")
        status = {}
        for r in data["repos"]:
            files = (await self.ask("git.status", repo=r["name"]))["files"]
            status[r["name"]] = {f["path"]: "U" if f["untracked"] else f["unstaged"] or f["staged"] for f in files}
        state = json.dumps([data, status])
        if state == self.seen_tree:
            return
        self.seen_tree, self.tree_data, self.status = state, data, status
        self.query_one("#notes", SideTree).fill(self.build_notes)
        self.query_one("#code", SideTree).fill(self.build_code)
        self.query_one("#book", Static).update(Text(f"{self.folder.name}\n{data['changes']} uncommitted changes"))
        self.fit_side()

    def fit_side(self):
        """As wide as the longest visible entry; the styles stop it at a third of the terminal."""
        if not self.seen_tree:
            return
        need = max(len(f"{self.tree_data['changes']} uncommitted changes"), *(t.virtual_size.width + t.styles.scrollbar_size_vertical for t in self.query(SideTree)))
        self.query_one("#side").styles.width = need + 2

    def label(self, note: str) -> str:
        title, leaf = self.tree_data["titles"].get(note, ""), note.rsplit("/", 1)[-1]
        return title.lstrip("#> ") if title and slug(title) == leaf else leaf

    def build_notes(self, root, opened, first):
        nodes = {"": root}
        for f in sorted(self.tree_data["folders"], key=lambda f: f.lower().split("/")):
            parent = nodes.get(f.rpartition("/")[0], root)
            nodes[f] = parent.add(Text(f.rsplit("/", 1)[-1]), ("folder", f), expand=("folder", f) in opened)
        for n in sorted(self.tree_data["notes"], key=lambda n: self.label(n).lower()):
            folder, _, leaf = n.rpartition("/")
            if folder.rsplit("/", 1)[-1] != leaf or not folder:  # a folder's own note is opened by the folder
                nodes.get(folder, root).add_leaf(Text(self.label(n)), ("note", n))

    def build_code(self, root, opened, first):
        for r in self.tree_data["repos"]:
            repo = r["name"]
            top = root.add(Text(repo, "bold"), ("repo", repo), expand=first or ("repo", repo) in opened)
            nodes = {"": top}
            folders = {str(p) for f in r["files"] for p in PurePosixPath(f).parents if str(p) != "."} | set(r["folders"])
            for f in sorted(folders, key=lambda f: f.lower().split("/")):
                nodes[f] = nodes.get(f.rpartition("/")[0], top).add(Text(f.rsplit("/", 1)[-1]), ("dir", repo, f), expand=("dir", repo, f) in opened)
            for f in sorted(r["files"], key=str.lower):
                letter = self.status[repo].get(f)
                label = Text(f.rsplit("/", 1)[-1], self.git_style(letter) if letter else "")
                if letter:
                    label.append(f" {letter}")
                data, parent = ("file", repo, f), nodes.get(f.rpartition("/")[0], top)
                if language(f) in GRAMMARS:
                    node = parent.add(label, data, expand=data in opened)
                    self.add_symbols(node)
                else:
                    parent.add_leaf(label, data)

    def add_symbols(self, node):
        _, repo, path = node.data
        for s in self.symbols.get((repo, path), []):
            node.add_leaf(Text(s["name"], "italic"), ("symbol", repo, path, s["name"]))

    @on(Tree.NodeExpanded, "#code")
    async def expanded(self, event: Tree.NodeExpanded):
        d = event.node.data
        if d and d[0] == "file":
            r = await self.ask("file.read", repo=d[1], path=d[2])
            self.symbols[d[1], d[2]] = r["symbols"]
            event.node.remove_children()
            self.add_symbols(event.node)

    @on(Tree.NodeSelected)
    async def selected(self, event: Tree.NodeSelected):
        d = event.node.data
        if not d:
            return
        if d[0] in ("folder", "dir", "repo"):
            event.node.toggle()
            if d[0] == "folder" and (own := f"{d[1]}/{d[1].rsplit('/', 1)[-1]}") in self.tree_data["notes"] and event.node.is_expanded:
                await self.open_doc(("note", own))
        elif d[0] == "symbol":
            await self.insert_cite(str(Cite(d[1], d[2], d[3])))
        else:
            await self.open_doc(d)

    @on(Tree.NodeHighlighted)
    def moved(self):
        self.refresh_bindings()

    def on_click(self, event):
        part = {"notes-title": "#notes", "code-title": "#code"}.get(getattr(event.widget, "id", None))
        if part:
            tree = self.query_one(part)
            tree.display = not tree.display

    async def insert_cite(self, cite: str):
        """After the cursor's line in the note used last, as in the window."""
        note = self.tiles.bodies.get(self.last_note)
        if note is None:
            return self.copy(cite, "Open a note first to insert it. The citation was copied")
        row = note.editor.cursor_row if note.mode != "read" else max(0, len(note.editor.text.rstrip("\n").split("\n")) - 1)
        if isinstance(note.editor, nvim.NvimView) and note.editor.lines is None:
            # In the reading view Neovim isn't running yet.
            note.editor.source = note.editor.source.rstrip("\n") + f"\n\n{cite}\n"
            note.changed()
        else:
            note.editor.insert_after(row, cite)
        self.show_doc(self.last_note, focus=False)
        note.render_page()
        self.notify(f"Inserted {cite}", markup=False)

    # ---- Tabs

    @property
    def tiles(self) -> Tiles:
        return self.query_one(Tiles)

    @property
    def pane(self) -> Pane:
        """The tile used last."""
        panes = self.tiles.panes()
        if getattr(self, "last_pane", None) not in panes:
            self.last_pane = panes[0]
        return self.last_pane

    @property
    def current(self) -> Document | None:
        body = self.tiles.bodies.get(self.pane.active)
        return body if isinstance(body, Document) else None

    def documents(self) -> list[Document]:
        return [d for d in self.query(Document) if d.is_mounted and hasattr(d, "editor")]

    def title_of(self, doc: tuple) -> str:
        return {"note": lambda: self.label(doc[1]), "file": lambda: doc[2].rsplit("/", 1)[-1], "git": lambda: "Source control", "settings": lambda: "Settings"}[doc[0]]()

    def tab_title(self, doc: tuple) -> str:
        d = self.tiles.bodies.get(doc)
        return ("● " if doc[0] == "file" and isinstance(d, Document) and hasattr(d, "editor") and d.dirty else "") + self.title_of(doc)

    def retitle(self, d: Document):
        if pane := self.tiles.pane_of(d.doc):
            pane.bar.refresh()

    async def open_doc(self, doc: tuple, line: int | None = None):
        tiles = self.tiles
        if doc not in tiles.bodies:
            if doc[0] == "note":
                body = Note(doc, (await self.ask("note.read", name=doc[1]))["text"])
            elif doc[0] == "file":
                r = await self.ask("file.read", repo=doc[1], path=doc[2])
                if r.get("binary") and not r.get("database"):
                    opener = shutil.which("explorer" if os.name == "nt" else "open" if sys.platform == "darwin" else "xdg-open")
                    if not opener:
                        return self.notify("This file is not text and can't be shown in the terminal", severity="warning")
                    subprocess.Popen([opener, str(self.book.vault._file(doc[1], doc[2]))], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
                    return self.notify("Opened in the default program")
                body = Database(doc) if r.get("database") else (Note if is_markdown(doc[2]) else File)(doc, r["text"])
            else:
                body = GitPage() if doc[0] == "git" else Settings()
            if doc in tiles.bodies:  # opened in the meantime
                return
            tiles.bodies[doc] = body
            pane = self.pane
            pane.docs.insert(pane.docs.index(pane.active) + 1 if pane.active in pane.docs else len(pane.docs), doc)
            body.display = False
            await tiles.mount(body, before=tiles.marker)
        self.show_doc(doc)
        if line:
            d = tiles.bodies[doc]
            if isinstance(d, Note) and d.mode == "read":  # lines only exist in the source view
                d.set_mode("source")
            self.call_after_refresh(d.goto, line)

    def show_doc(self, doc: tuple, focus: bool = True):
        """Bring a tab to the front, in the tile it is in."""
        pane, body = self.tiles.pane_of(doc), self.tiles.bodies[doc]
        self.last_pane = pane
        pane.active = doc
        self.tiles.sync()
        if doc[0] == "note":
            self.last_note = doc
        if isinstance(body, GitPage) and body.is_mounted:
            body.refresh_git()
        if focus:
            def settle():
                # By then another tile or something in this document may have been chosen.
                inside = self.focused is not None and body in self.focused.ancestors_with_self and self.focused.display
                if self.pane.active == doc and body.is_mounted and not inside:
                    body.target.focus()
            self.call_after_refresh(settle)

    def focus_pane(self, pane: Pane):
        self.last_pane = pane
        if pane.active:
            self.show_doc(pane.active)
        else:
            self.tiles.sync()
            self.call_after_refresh(lambda: self.pane is pane and pane.active is None and pane.hint.focus())

    def on_descendant_focus(self, event):
        # The message can arrive late; what counts is where the focus is now.
        if self.focused is not None and not isinstance(self.screen, ModalScreen):
            chain = self.focused.ancestors_with_self
            for pane in self.tiles.panes():
                if (self.tiles.bodies.get(pane.active) or pane.hint) in chain and pane is not self.pane:
                    self.last_pane = pane
                    if pane.active and pane.active[0] == "note":
                        self.last_note = pane.active
                    self.tiles.sync()

    @on(TabBar.Picked)
    def picked(self, event: TabBar.Picked):
        self.show_doc(event.doc)
        if event.close:
            self.action_close()

    @on(TabBar.Dropped)
    async def dropped(self, event: TabBar.Dropped):
        await self.move_doc(event.doc, event.pane, event.side)

    async def move_doc(self, doc: tuple, pane: Pane, side: str | None):
        old = self.tiles.pane_of(doc)
        if side is None and old is pane or old is pane and len(pane.docs) == 1:
            return self.show_doc(doc)
        if side:
            pane = await self.tiles.split(pane, side)
        at = old.docs.index(doc)
        old.docs.remove(doc)
        pane.docs.append(doc)
        if old.active == doc:
            old.active = old.docs[min(at, len(old.docs) - 1)] if old.docs else None
        pane.active = doc
        if not old.docs:
            await self.tiles.remove_pane(old)
        self.show_doc(doc)

    async def action_split(self, side: str):
        if self.pane.active is None:
            return self.notify("This tile is still empty. Open something in it first")
        self.focus_pane(await self.tiles.split(self.pane, side))

    def action_go(self, side: str):
        """To the tile in this direction; the sidebar is at the far left."""
        in_side = self.focused is not None and self.query_one("#side") in self.focused.ancestors
        if in_side:
            trees = [t for t in self.query(SideTree) if t.display]
            if side == "right":
                self.focus_pane(self.pane)
            elif side in ("up", "down") and trees:
                trees[0 if side == "up" else -1].focus()
        elif pane := self.tiles.neighbour(self.pane, side):
            self.focus_pane(pane)
        elif side == "left" and self.query_one("#side").display:
            next((t for t in self.query(SideTree) if t.display), self.query_one("#notes")).focus()

    async def action_move(self, side: str):
        if self.pane.active is None:
            return
        pane = self.tiles.neighbour(self.pane, side)
        if pane:
            await self.move_doc(self.pane.active, pane, None)
        elif len(self.pane.docs) > 1:
            await self.move_doc(self.pane.active, self.pane, side)
        else:
            self.notify("Only one tab here. Alt+V or Alt+S opens another tile")

    def action_grow(self, by: float):
        self.tiles.grow(self.pane, by)

    caret_form = 0

    def _display(self, screen, renderable):
        """After every frame the terminal's cursor is at `cursor_position`; in Neovim's insert mode it becomes visible there."""
        caret = self.focused.caret() if isinstance(self.focused, nvim.NvimView) else None
        sheet = self.screen_stack[0].query(CheatSheet)
        if caret and sheet and sheet.first().display and sheet.first().region.contains_point(caret[0]):
            caret = None  # otherwise it would shine through
        if caret:
            self.cursor_position = caret[0]
        super()._display(screen, renderable)
        self.show_caret(caret[1] if caret else 0)

    def show_caret(self, form: int):
        if form != self.caret_form and self._driver and not self.is_headless:
            self.caret_form = form
            self._driver.write(f"\x1b[{form} q\x1b[?25{'h' if form else 'l'}")

    # Cited in [[Development/Terminal interface internals]]
    async def _check_bindings(self, key: str, priority: bool = False) -> bool:
        # In Neovim, Ctrl keys belong to Neovim; Alt and F1 stay with ProBook.
        if priority and isinstance(self.focused, nvim.NvimView) and not (key == "f1" or key.startswith("alt+")):
            return False
        return await super()._check_bindings(key, priority)

    @on(Document.Finished)
    async def finished(self, event: Document.Finished):
        if event.doc in self.tiles.bodies:
            if not event.ready:
                self.notify("Neovim could not be started. Settings has the built-in editor", severity="error", timeout=10)
            await self.drop(event.doc)

    async def open_link(self, name: str):
        notes = self.tree_data["notes"]
        name = name.removesuffix(".md")
        hit = name if name in notes else next((n for n in notes if n.rsplit("/", 1)[-1].lower() == name.lower()), None)
        if hit:
            await self.open_doc(("note", hit))
        else:
            self.notify(f"There is no note “{name}”", severity="warning", markup=False)

    async def drop(self, doc: tuple):
        """Close a tab without saving. The last tile stays, other empty ones disappear."""
        body, pane = self.tiles.bodies.pop(doc, None), self.tiles.pane_of(doc)
        if body is None:
            return
        at = pane.docs.index(doc)
        pane.docs.remove(doc)
        if pane.active == doc:
            pane.active = pane.docs[min(at, len(pane.docs) - 1)] if pane.docs else None
        had_focus = self.focused is None or body in self.focused.ancestors_with_self
        await body.remove()
        if self.last_note == doc:
            self.last_note = next((d for d in reversed(self.tiles.bodies) if d[0] == "note"), None)
        if not pane.docs and len(self.tiles.panes()) > 1:
            pane, old = next(self.tiles.neighbour(pane, s) for s in SIDES if self.tiles.neighbour(pane, s)), pane
            await self.tiles.remove_pane(old)
        self.tiles.sync()
        if had_focus:
            self.focus_pane(pane)

    @work
    async def action_close(self):
        pane = self.pane
        doc = pane.active
        if doc is None:
            if len(self.tiles.panes()) > 1:
                near = next(self.tiles.neighbour(pane, s) for s in SIDES if self.tiles.neighbour(pane, s))
                await self.tiles.remove_pane(pane)
                self.focus_pane(near)
            return
        d = self.current
        if d:
            if others := await d.editor.unsaved_elsewhere():
                return self.notify("Neovim has other unsaved files here: " + ", ".join(others), severity="warning", timeout=10, markup=False)
            if d.dirty and doc[0] == "file":
                answer = await self.push_screen_wait(Confirm("Save your changes?", doc[2], "Save", "Discard"))
                if answer is None or (answer == "Save" and not await d.save()):
                    return
            elif d.dirty and not await d.save():
                return
        await self.drop(doc)

    def action_tab(self, by: int):
        docs = self.pane.docs
        if self.pane.active in docs:
            self.show_doc(docs[(docs.index(self.pane.active) + by) % len(docs)])

    # ---- Actions

    def copy(self, text: str, message: str):
        """Through the terminal (OSC 52) and, where there is one, the system's program."""
        self.copy_to_clipboard(text)
        for cmd, env in ((["wl-copy"], "WAYLAND_DISPLAY"), (["xclip", "-selection", "clipboard"], "DISPLAY"), (["pbcopy"], "HOME")):
            if os.environ.get(env) and shutil.which(cmd[0]):
                try:
                    subprocess.run(cmd, input=text.encode(), timeout=2, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                except (OSError, subprocess.TimeoutExpired):
                    pass
                break
        self.notify(message, markup=False)

    @work
    async def action_search(self):
        if isinstance(self.screen, ModalScreen):
            return
        hit = await self.push_screen_wait(Search())
        if hit:
            doc = ("note", hit["path"]) if hit["kind"] == "note" else ("file", hit["repo"], hit["path"])
            await self.open_doc(doc, hit["line"] or None)

    def action_new_note(self):
        self.new_note("")

    @work
    async def new_note(self, folder: str):
        title = await self.push_screen_wait(Prompt(f"New note in {folder}" if folder else "New note", hint="Title"))
        if not title:
            return
        leaf = slug(title)
        if not leaf:
            return self.notify("The title needs at least one letter or digit", severity="warning")
        name = f"{folder}/{leaf}" if folder else leaf
        if name.lower() in (n.lower() for n in self.book.vault.notes()):
            return self.notify(f"{name} already exists", severity="warning", markup=False)
        await self.ask("note.write", name=name, text=f"# {title}\n\n")
        await self.load_tree()
        await self.open_doc(("note", name))
        note = self.tiles.bodies["note", name]
        note.set_mode("source")
        note.goto(3)

    @work
    async def action_rename(self):
        d = self.current
        if not isinstance(d, Note):
            return self.notify("Open a note to rename it", severity="warning")
        new = await self.push_screen_wait(Prompt("Rename note. Folders are separated by /", d.doc[1]))
        if new and new != d.doc[1]:
            await self.save_notes()
            await self.ask("note.rename", old=d.doc[1], new=new)
            await self.drop(d.doc)
            await self.load_tree()
            await self.open_doc(("note", new))

    @work
    async def delete_note(self, name: str):
        if await self.push_screen_wait(Confirm("Delete this note?", f"{name} goes to the trash.", "Delete")) == "Delete":
            await self.ask("note.delete", name=name)
            await self.drop(("note", name))
            await self.load_tree()

    def action_mode(self):
        d = self.current
        if isinstance(d, Note):
            d.set_mode(Note.MODES[(Note.MODES.index(d.mode) + 1) % 3])

    def action_keys(self):
        sheet = self.screen_stack[0].query_one(CheatSheet)
        sheet.display = not sheet.display

    def action_sidebar(self):
        side = self.query_one("#side")
        side.display = not side.display

    async def action_git(self):
        await self.open_doc(("git",))

    async def action_settings(self):
        await self.open_doc(("settings",))

    async def save_notes(self):
        for d in self.documents():
            if d.doc[0] == "note":
                await d.save()

    @work
    async def action_save(self):
        ok = [await d.save() for d in self.documents()]
        if all(ok):
            self.notify("Saved")
        self.comments_later()

    async def action_stop(self):
        await self.ask("run.reset")
        self.notify("Stopped")

    @work
    async def action_terminal(self):
        await self.save_notes()
        try:
            self.show_caret(0)  # the shell gets the cursor shape it is used to
            with self.suspend():
                subprocess.run([os.environ.get("SHELL") or "sh"], cwd=self.folder)
        except Exception as e:
            self.notify(f"The shell could not be started: {e}", severity="error", markup=False)
        self.refresh()

    @work
    async def action_quit(self):
        await self.save_notes()
        files = [d for d in self.documents() if d.dirty]
        if files:
            answer = await self.push_screen_wait(Confirm("Save before leaving?", "\n".join("/".join(d.doc[1:]) for d in files), "Save", "Discard"))
            if answer is None or (answer == "Save" and not all([await d.save() for d in files])):
                return
        for d in self.documents():
            if others := await d.editor.unsaved_elsewhere():
                return self.notify("Neovim still has unsaved files: " + ", ".join(others), severity="warning", timeout=10, markup=False)
        await asyncio.gather(*(d.editor.stop() for d in self.documents() if isinstance(d.editor, nvim.NvimView)))
        await self.ask("run.reset")
        self.set_focus(None)
        self.show_caret(0)
        if self.painter:
            self.painter.close()
        self.exit()

    @work
    async def add_repository(self):
        url = await self.push_screen_wait(Prompt("Add repository", hint="URL or folder"))
        if url:
            name = await self.push_screen_wait(Prompt("Name in citations", re.sub(r"[^A-Za-z0-9._-]", "_", url.rstrip("/").rsplit("/", 1)[-1].removesuffix(".git"))))
            if name:
                self.notify("Adding the repository…")
                await self.ask("repo.add", url=url, name=name)
                await self.load_tree()

    @work
    async def update_repositories(self):
        r = await self.ask("repo.update")
        self.notify(r.get("message") or "Up to date", markup=False)
        await self.load_tree()

    def get_system_commands(self, screen):
        yield SystemCommand("Search", "Notes and code", self.action_search)
        yield SystemCommand("New note", "Create a note", self.action_new_note)
        yield SystemCommand("Source control", "Changes, commit, pull, push, history", self.action_git)
        yield SystemCommand("Add repository", "Link a Git repository to quote from", self.add_repository)
        yield SystemCommand("Update repositories", "Fetch the linked repositories", self.update_repositories)
        yield SystemCommand("Comments above cited code", "Turn them off" if self.cite_comments else "Turn them on", self.toggle_comments)
        yield SystemCommand("Split right", "New tile beside this one (Alt+V)", lambda: self.run_action("split('right')"))
        yield SystemCommand("Split down", "New tile below this one (Alt+S)", lambda: self.run_action("split('down')"))
        for side in SIDES:
            yield SystemCommand(f"Move tab {side}", f"Into the next tile, or a new one (Alt+Shift+{side.capitalize()})", lambda side=side: self.run_action(f"move('{side}')"))
        yield SystemCommand("Close tab", "Or the empty tile (Alt+W)", self.action_close)
        yield SystemCommand("Keyboard shortcuts", "Show or hide the cheat sheet (Alt+H)", self.action_keys)
        yield SystemCommand("Terminal", "A shell in the project; exit returns here", self.action_terminal)
        yield SystemCommand("Settings", "Theme and notebook options", self.action_settings)
        yield SystemCommand("Quit", "Save notes and leave", self.action_quit)

    # ---- Settings, shared with the window

    def set_theme_index(self, index: int):
        self.theme_index = index
        self.theme = f"probook-{index}"

        def change(data):
            s = data.get("settings")
            data["settings"] = {**(s if isinstance(s, dict) else {}), "theme": index}
        config.update(change)
        for view in self.query(nvim.NvimView):
            view.recolor()
        for n in self.query(Note):
            n.render_page(force=True)

    @property
    def cite_comments(self) -> bool:
        on_for = config.load().get("cite_comments")
        return isinstance(on_for, list) and str(self.folder) in on_for

    def toggle_comments(self):
        on_now = not self.cite_comments

        def change(data):
            rest = [v for v in data.get("cite_comments") or [] if v != str(self.folder)]
            data["cite_comments"] = rest + [str(self.folder)] * on_now
        config.update(change)
        self.notify("Cited code gets a comment with links to its notes" if on_now else "Comments above cited code are removed")
        self.comments_due = time.monotonic()

    def comments_later(self):
        if self.cite_comments:
            self.comments_due = time.monotonic() + 2.5

    async def sync_comments(self):
        docs = self.documents()
        if self.comments_due is None or time.monotonic() < self.comments_due or any(d.dirty for d in docs if d.doc[0] == "note"):
            return
        self.comments_due = None
        plan = await self.ask("cite.comments", on=self.cite_comments, skip=[list(d.doc[1:]) for d in docs if d.doc[0] == "file" and d.dirty])
        if plan["dirty"]:
            await self.ask("cite.comments_write", files=plan["files"], notes=plan["notes"], record=plan["record"])

    # ---- Ticking

    @work(exclusive=True, group="tick")
    async def tick(self):
        for d in self.documents():
            if d.doc[0] == "note" and d.dirty and time.monotonic() - d.edited > 0.8:
                await d.save()
                self.comments_later()
            await d.follow_disk()
        await self.sync_comments()

    @work(exclusive=True, group="tree")
    async def tick_tree(self):
        await self.load_tree()
        for n in self.query(Note):
            if n.is_mounted and n.mode != "source":
                n.render_page()  # the cited code may have changed
        for g in self.query(GitPage):
            g.refresh_git()
