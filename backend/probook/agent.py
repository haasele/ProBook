"""What command line and MCP server have in common: precise access to a notebook, without a window.

Reading changes nothing. Writing merges changes that happen in the window at the same time.
"""
import difflib
import hashlib
from dataclasses import replace
from pathlib import Path

from . import doc
from .api import App
from .cite import Cite, CiteError
from .git import Git
from .symbols import symbols
from .vault import Vault, VaultError, enclosing_repo, find, is_notebook, trash


class AgentError(Exception):
    pass


def version(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()[:12]


def create(folder: Path) -> tuple[Path, bool]:
    """Creates a notebook in `<folder>/.probook`. Returns (folder, new?)."""
    folder = folder.expanduser().resolve()
    if not folder.is_dir():
        raise AgentError(f"{folder} is not a folder")
    if folder.name == ".probook":
        folder = folder.parent
    if is_notebook(folder) or is_notebook(folder / ".probook"):
        return folder, False
    if folder in (Path.home().resolve(), Path(folder.anchor)):
        raise AgentError(f"{folder} is too big for a notebook. Choose a project folder")
    if enclosing_repo(folder) is None:
        Git(folder).run("init", "--quiet", "-b", "main")
    (folder / ".probook").mkdir(exist_ok=True)
    Vault(folder)
    return folder, True


class Notebook:
    def __init__(self, start: Path, cwd: Path | None = None):
        folder = find(start)
        if folder is None:
            raise AgentError(f"no notebook in {start} or above it. `probook init` creates one")
        self.folder = folder
        self.cwd = cwd or Path(start)
        self.app = App()
        self.app.call("open", {"path": str(folder)})
        self.vault = self.app.vault

    # ---- Resolving names

    def note(self, name: str) -> str:
        """The exact name, otherwise its last part regardless of case, if that is unique."""
        name = name.strip().removeprefix("[[").removesuffix("]]").removesuffix(".md").strip("/")
        notes = self.vault.notes()
        if name in notes:
            return name
        low = name.lower()
        hits = [n for n in notes if n.lower() == low] or [n for n in notes if n.rsplit("/", 1)[-1].lower() == low]
        if len(hits) == 1:
            return hits[0]
        if hits:
            raise AgentError(f"'{name}' could be any of: {', '.join(hits)}")
        near = difflib.get_close_matches(name, notes, 3, 0.5)
        raise AgentError(f"there is no note '{name}'" + (f". Similar: {', '.join(near)}" if near else ""))

    def target(self, spec: str) -> Cite:
        """`path`, `path::Symbol`, `path#L3-L9`, optionally with `repo:` in front and `@rev` at the end."""
        spec = spec.strip()
        repos = self.vault.repos()
        if not spec.startswith("![["):
            first = spec.split(":", 1)[0]
            spec = f"![[{spec}]]" if first in repos and not spec.startswith(f"{first}::") else f"![[_:{spec}]]"
        cite = Cite.parse(spec)
        if cite is None:
            raise AgentError(f"not a citation target: {spec}. Use path, path::Symbol or path#L3-L9")
        if cite.repo != "_" or "_" in repos:
            return cite
        file = Path(self.cwd, cite.path).resolve()
        bases = sorted(((self.vault.repo_dir(r).resolve(), r) for r in repos if self._ready(r)), key=lambda b: -len(b[0].parts))
        for base, repo in bases:
            if file.is_relative_to(base) and (file.exists() or cite.rev):
                return replace(cite, repo=repo, path=file.relative_to(base).as_posix())
        hits = [r for b, r in bases if (b / cite.path).is_file()]
        if len(hits) == 1:
            return replace(cite, repo=hits[0])
        if hits:
            raise AgentError(f"{cite.path} exists in several repositories: {', '.join(f'{r}:{cite.path}' for r in hits)}")
        raise AgentError(f"{cite.path} was not found in the notebook's repositories ({', '.join(repos) or 'none yet'})")

    def _ready(self, repo: str) -> bool:
        try:
            return bool(self.vault.repo_dir(repo))
        except VaultError:
            return False

    def _resolve(self, cite: Cite) -> dict:
        try:
            return cite.resolve(self.vault)
        except FileNotFoundError:
            raise AgentError(f"{cite.path} does not exist in {cite.repo}") from None
        except CiteError as e:
            if cite.symbol and not cite.rev:
                names = [s["name"] for s in self.symbols(f"{cite.repo}:{cite.path}")["symbols"]]
                leaf = cite.symbol.rsplit(".", 1)[-1].lower()
                near = [n for n in names if n.rsplit(".", 1)[-1].lower() == leaf] or difflib.get_close_matches(cite.symbol, names, 5, 0.4)
                raise AgentError(f"{e}. " + (f"Similar: {', '.join(near)}" if near else f"Symbols: {', '.join(names[:20]) or 'none'}")) from None
            raise AgentError(str(e)) from None

    # ---- Reading

    def status(self) -> dict:
        tree = self.app.call("tree", {})
        repos = []
        for r in tree["repos"]:
            path = self.vault.repo_dir(r["name"])
            repos.append({"name": r["name"], "path": str(path), "branch": Git(path).branch(), "files": len(r["files"]), "changes": r["changes"]})
        return {"notebook": str(self.vault.root), "project": str(self.folder), "repositories": repos,
                "notes": [{"name": n, "title": tree["titles"].get(n, "").lstrip("# ")} for n in tree["notes"]]}

    def read(self, name: str, code: bool = True) -> dict:
        name = self.note(name)
        text = self.vault.read_note(name)
        out = {"name": name, "path": str(self.vault._note(name)), "version": version(text), "text": text, "citations": []}
        for n, cite in doc.cite_lines(text):
            out["citations"].append(self._state(name, n, cite, self.vault.reviewed(), code))
        return out

    def _state(self, name: str, n: int, cite: Cite, reviewed: dict, code: bool) -> dict:
        entry = {"cite": str(cite), "note": name, "note_line": n + 1}
        try:
            found = self._resolve(cite)
        except Exception as e:
            return {**entry, "status": "broken", "problem": str(e)}
        known = reviewed.get(f"{name}|{cite}")
        entry |= {"status": "unreviewed" if known is None else "ok" if known == found["hash"] else "changed", "file": str(self.vault.repo_dir(cite.repo) / cite.path),
                  "start": found["start"], "end": found["end"]}
        return {**entry, "lang": found["lang"], "code": found["code"]} if code else entry

    def search(self, query: str, limit: int = 40) -> dict:
        return self.app.call("search", {"query": query, "limit": limit})

    def symbols(self, spec: str) -> dict:
        cite = self.target(spec)
        return {"file": f"{cite.repo}:{cite.path}", "symbols": symbols(cite.path, self.vault.read_file(cite.repo, cite.path))}

    def cite(self, spec: str) -> dict:
        cite = self.target(spec)
        found = self._resolve(cite)
        return {"cite": str(cite), "file": str(self.vault.repo_dir(cite.repo) / cite.path), "start": found["start"],
                "end": found["end"], "lang": found["lang"], "code": found["code"]}

    # Cited in [[Development/Agent interfaces]]
    def refs(self, spec: str) -> dict:
        """Notes that cite a file or a symbol in it."""
        want = self.target(spec)
        span = None
        if want.symbol or want.lines:
            found = self._resolve(want)
            span = (found["start"], found["end"])
        out = []
        for name in self.vault.notes():
            for n, cite in doc.cite_lines(self.vault.read_note(name)):
                if (cite.repo, cite.path) != (want.repo, want.path):
                    continue
                entry = {"note": name, "note_line": n + 1, "cite": str(cite), "title": self.vault.first_line(name).lstrip("# ")}
                if span and not cite.rev and (cite.symbol or cite.lines):
                    try:
                        found = self._resolve(cite)
                    except AgentError:
                        found = {"start": 0, "end": 10**9}  # broken: better to show it than to hide it
                    if found["end"] < span[0] or found["start"] > span[1]:
                        continue
                out.append(entry)
        return {"target": str(want), "notes": out}

    def check(self, name: str | None = None) -> dict:
        reviewed = self.vault.reviewed()
        total, problems = 0, []
        for note in [self.note(name)] if name else self.vault.notes():
            for n, cite in doc.cite_lines(self.vault.read_note(note)):
                total += 1
                state = self._state(note, n, cite, reviewed, False)
                if state["status"] != "ok":
                    problems.append(state)
        return {"citations": total, "problems": problems}

    # ---- Writing

    # Cited in [[Development/Concurrent writing]]
    def write(self, name: str, text: str, seen: str | None = None, force: bool = False) -> dict:
        """A new note, or replace an existing one completely: only with the `version` that was read."""
        name = name.strip().removesuffix(".md").strip("/")
        disk = None
        if name in self.vault.notes():
            disk = self.vault.read_note(name)
            if not force and seen is None:
                raise AgentError(f"'{name}' already exists. Use edit or append, or pass the version you read ({version(disk)} is current)")
            if not force and seen != version(disk):
                raise AgentError(f"'{name}' was changed since you read it. Read it again, then edit")
        return self._save(name, text, disk)

    def edit(self, name: str, old: str, new: str, every: bool = False) -> dict:
        name = self.note(name)
        disk = self.vault.read_note(name)
        count = disk.count(old) if old else 0
        if not count:
            raise AgentError(f"the text to replace is not in '{name}'")
        if count > 1 and not every:
            raise AgentError(f"the text to replace occurs {count} times in '{name}'. Include more of its surroundings, or replace all")
        return self._save(name, disk.replace(old, new), disk)

    def append(self, name: str, text: str) -> dict:
        name = self.note(name)
        disk = self.vault.read_note(name)
        body = disk.rstrip("\n")
        return self._save(name, (body + "\n\n" if body else "") + text.strip("\n") + "\n", disk)

    def _save(self, name: str, text: str, base: str | None) -> dict:
        if not text.endswith("\n"):
            text += "\n"
        done = self.app.call("note.write", {"name": name, "text": text, "base": base})
        text = self.vault.read_note(name)
        problems = [c for c in self.read(name, False)["citations"] if c["status"] == "broken"]
        return {"name": name, "path": str(self.vault._note(name)), "version": version(text), "problems": problems,
                **({"conflict": done["conflict"]} if "conflict" in done else {})}

    def rename(self, old: str, new: str) -> dict:
        old, new = self.note(old), new.strip().removesuffix(".md").strip("/")
        self.vault.rename_note(old, new)
        return {"name": new, "path": str(self.vault._note(new))}

    def delete(self, name: str) -> dict:
        name = self.note(name)
        trash(self.vault._note(name))
        return {"name": name}

    def review(self, name: str, spec: str | None = None) -> dict:
        """The note fits the current code: the “changed” hint disappears."""
        name = self.note(name)
        want = str(self.target(spec)) if spec else None
        done = []
        for _, cite in doc.cite_lines(self.vault.read_note(name)):
            if want in (None, str(cite)):
                self.app.call("cite.reviewed", {"note": name, "cite": str(cite), "hash": self._resolve(cite)["hash"]})
                done.append(str(cite))
        if not done:
            raise AgentError(f"'{name}' has no such citation")
        return {"name": name, "reviewed": done}


# ---- Plain text for people and models

def fence(lang: str, code: str) -> str:
    marks = "`" * max(3, max((len(r) for r in code.replace("\n", " ").split(" ") if r and set(r) == {"`"}), default=0) + 1)
    return f"{marks}{lang}\n{code}\n{marks}"


def _problem(p: dict) -> str:
    where = f"{p['note']}:{p['note_line']}  {p['cite']}"
    why = {"changed": "the code differs from the last review",
           "unreviewed": "the note was written outside of ProBook, so changes since then are unknown. Compare it with the code, then run `probook review`"}
    return f"{where}\n  {p['status']}: " + (p["problem"] if p["status"] == "broken" else f"{why[p['status']]} ({p['file']}:{p['start']}-{p['end']})")


def show(kind: str, d: dict) -> str:
    if kind == "status":
        repos = [f"  {r['name']}  {r['path']}  ({r['branch'] or 'detached'}, {r['files']} files, {r['changes']} changed)" for r in d["repositories"]]
        return "\n".join([f"Notebook {d['notebook']}", "Repositories", *(repos or ["  none"]), f"Notes ({len(d['notes'])})", *(f"  {show_note(n)}" for n in d["notes"])])
    if kind == "notes":
        return "\n".join(show_note(n) for n in d["notes"])
    if kind == "read":
        parts = [d["text"].rstrip("\n")]
        for c in d["citations"]:
            if c["status"] == "broken":
                parts.append(f"{c['cite']}\nbroken: {c['problem']}")
            elif "code" in c:
                note = {"changed": "  (changed since the last review)", "unreviewed": "  (never reviewed)"}.get(c["status"], "")
                parts.append(f"{c['cite']}\n{c['file']}:{c['start']}-{c['end']}{note}\n{fence(c['lang'], c['code'])}")
        return "\n\n".join(parts)
    if kind == "search":
        rows = [f"{h['repo'] + ':' if h['repo'] else 'note '}{h['path']}" + (f":{h['line']}  {h['text']}" if h["line"] else "") for h in d["hits"]]
        return "\n".join(rows) or "Nothing found"
    if kind == "symbols":
        return "\n".join(f"{s['name']}  {s['start']}-{s['end']}" for s in d["symbols"]) or "No symbols"
    if kind == "cite":
        return f"{d['cite']}\n{d['file']}:{d['start']}-{d['end']}\n{fence(d['lang'], d['code'])}"
    if kind == "refs":
        return "\n".join(f"{n['note']}:{n['note_line']}  {n['title']}  {n['cite']}" for n in d["notes"]) or "No note cites this"
    if kind == "check":
        return "\n".join([*map(_problem, d["problems"]), f"{d['citations']} citations, {len(d['problems'])} need attention"])
    if kind == "review":
        return f"Reviewed {len(d['reviewed'])} citations in {d['name']}"
    if kind == "delete":
        return f"Moved {d['name']} to the trash"
    if kind == "rename":
        return f"Renamed to {d['name']}"
    out = [f"Saved {d['name']} (version {d['version']})", *map(_problem, d["problems"])]
    if "conflict" in d:
        out.append(f"Someone changed the same lines meanwhile. Their version is in the note '{d['conflict']}'")
    return "\n".join(out)


def show_note(n: dict) -> str:
    return n["name"] + (f"  {n['title']}" if n["title"] and n["title"] != n["name"] else "")
