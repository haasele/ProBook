"""Comments in the source code: above every cited part they say which notes mention it.

    # Cited in [[Home/Prices]], [[Discounts]]
    def discount(): ...

Plan first (only reading), then write. `.notebook/cited.json` remembers which comments come from
here: only those are changed or removed later, never similar lines written by hand.
"""
import ast
import json
import re
from dataclasses import replace
from pathlib import PurePosixPath

from .cite import Cite
from .doc import cite_lines
from .symbols import GRAMMARS, language, parse, symbols
from .vault import STATE, Vault, VaultError, write_atomic

STYLES = {
    ("#", ""): "py pyi pyw sh bash zsh fish rb toml yaml yml ex exs ps1 r pl dockerfile makefile",
    ("//", ""): "rs js jsx mjs cjs ts mts cts tsx go java c h cpp cc cxx hpp hh cs kt kts swift dart zig scala jsonc php phtml",
    ("--", ""): "sql lua hs",
    ("/*", " */"): "css scss less",
    ("<!--", " -->"): "html htm xml md markdown vue svelte",
}
STYLE = {ext: style for style, names in STYLES.items() for ext in names.split()}
# Lines that have to stay at the top: shebang, <?php, encoding, XML header, doctype, @charset, Dockerfile directives.
HEAD = re.compile(r"#!|<\?php\b(?!.*\?>)|#.*coding[:=]|<\?xml|<!doctype|@charset|#\s*(syntax|escape|check)=", re.I)
# Instructions to tools apply to the line right below them; nothing may come in between.
DIRECTIVE = re.compile(r"\s*(#|//|/\*|--|<!--).*(next-line|nextline|ignore|nolint|noqa|expect-error|fmt:|go:)", re.I)
RECORD = f"{STATE}/cited.json"


def style_of(path: str):
    return STYLE.get((language(path) if PurePosixPath(path).suffix else PurePosixPath(path).name).lower())


def _record(vault: Vault) -> dict:
    try:
        data = json.loads((vault.root / RECORD).read_text("utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


# Cited in [[Development/Code comments]]
def _harmless(path: str, before: list[str], after: list[str], row: int) -> bool:
    """Is the new line really a comment and not part of a string, macro or JSX text?"""
    if row and before[row - 1].rstrip().endswith("\\"):
        return False
    ext = language(path).lower()
    old, new = "\n".join(before), "\n".join(after)
    if ext in ("py", "pyi", "pyw"):
        try:
            return ast.dump(ast.parse(old)) == ast.dump(ast.parse(new))
        except (SyntaxError, ValueError, RecursionError):
            pass  # unfinished code: the syntax tree below copes with errors
    if ext == "toml":
        import tomllib
        try:
            return tomllib.loads(old) == tomllib.loads(new)
        except tomllib.TOMLDecodeError:
            return False
    if ext not in GRAMMARS:
        return True
    column = len(after[row]) - len(after[row].lstrip())
    column = len(after[row][:column].encode())
    end = len(after[row].rstrip().encode())
    node = parse(ext, new).descendant_for_point_range((row, column), (row, end))
    return "comment" in node.type and node.start_point == (row, column)


def _line_ok(path: str) -> bool:
    """For single lines it has to be verifiable that a comment is allowed there."""
    return language(path).lower() in {*GRAMMARS, "pyi", "pyw", "toml"}


def _file(path: str, source: str, entries: list[dict], cites: list[tuple[str, Cite]], on: bool):
    """New text, new entries and moved line citations {old citation: new citation}."""
    lines = source.split("\n")
    cr = "\r" if lines[0].endswith("\r") else ""
    # Find our own comments again, even if the code has moved in the meantime.
    ours = {e["text"] for e in entries}
    found = [(n, line.strip()) for n, line in enumerate(lines, 1) if line.strip() in ours]
    moved = {}
    for text in ours:
        places = [n for n, t in found if t == text]
        known = sorted((e for e in entries if e["text"] == text), key=lambda e: e["line"])
        if len(places) == len(known):
            for n, e in zip(places, known):
                moved.update({s: s + n - e["line"] for s in e["starts"]})
    gone = [n for n, _ in found]
    base = [line for n, line in enumerate(lines, 1) if n not in set(gone)]
    total = len(base) - (base[-1] == "")

    style = style_of(path)
    names = {s["name"]: s["start"] for s in reversed(symbols(path, "\n".join(base)))}
    ranges, tops = {}, {}
    for note, cite in cites:
        if cite.lines:
            a, b = cite.lines
            shift = moved.get(a, a) - a
            a, b = a + shift, b + shift
            a, b = a - sum(g < a for g in gone), b - sum(g <= b for g in gone)
            if not 1 <= a <= min(b, max(total, 1)):
                continue
            ranges[cite] = (a, b)
            if not _line_ok(path):
                continue
            start = a
        elif cite.symbol:
            if not (start := names.get(cite.symbol)):
                continue
        elif base[0].strip() == "---" and language(path).lower() in ("md", "markdown"):
            continue  # front matter has to be at the very top
        else:
            start = 1
            while start <= min(2, total) and HEAD.match(base[start - 1]):
                start += 1
        if on and style and start <= total and not re.search(r"[\x00-\x1f\[\]]|\*/|-->|\?>", note):
            top = start
            while top > 1 and DIRECTIVE.match(base[top - 2]) and not HEAD.match(base[top - 2]):
                top -= 1
            notes, starts = tops.setdefault(top, (set(), set()))
            notes.add(note)
            starts.add(start)

    placed = {}
    for top, (notes, starts) in tops.items():
        text = f"{style[0]} Cited in {', '.join(f'[[{n}]]' for n in sorted(notes))}{style[1]}"
        line = base[top - 1]
        row = line[:len(line) - len(line.lstrip())].rstrip("\r") + text + cr
        if _harmless(path, base, [*base[:top - 1], row, *base[top - 1:]], top - 1):
            placed[top] = (row, text, starts)

    def new(n: int) -> int:
        return n + sum(top <= n for top in placed)

    out = []
    for n, line in enumerate(base, 1):
        if n in placed:
            out.append(placed[n][0])
        out.append(line)
    record = [{"line": new(top) - 1, "text": text, "starts": sorted(new(s) for s in starts)}
              for top, (_, text, starts) in sorted(placed.items())]
    renamed = {}
    for cite, (a, b) in ranges.items():
        if (new(a), new(b)) != cite.lines:
            renamed[cite] = replace(cite, lines=(new(a), new(b)))
    return "\n".join(out), record, renamed


def plan(vault: Vault, on: bool, skip: list) -> dict:
    """What would change. `skip`: files [repo, path] with unsaved changes."""
    record = _record(vault)
    notes = {name: vault.read_note(name) for name in vault.notes()}
    cited: dict[tuple[str, str], list] = {}
    for name, text in notes.items():
        for _, cite in cite_lines(text):
            if not cite.rev:
                cited.setdefault((cite.repo, cite.path), []).append((name, cite))
    files, renamed, fresh = [], {}, {}
    skipped = {tuple(s) for s in skip}
    for key in sorted({*cited, *(tuple(k.split(":", 1)) for k in record)}):
        repo, path = key
        entries = record.get(f"{repo}:{path}", [])
        try:
            if key in skipped or (repo == vault.host_name and path.startswith(".probook/")):
                raise VaultError("not now")
            source = vault.read_file(repo, path)
        except FileNotFoundError:
            continue
        except Exception:  # repository missing right now, binary file: touch nothing, forget nothing
            if entries:
                fresh[f"{repo}:{path}"] = entries
            continue
        text, new_entries, moved = _file(path, source, entries, cited.get(key, []), on)
        if new_entries:
            fresh[f"{repo}:{path}"] = new_entries
        renamed.update(moved)
        if text != source:
            files.append({"repo": repo, "path": path, "old": source, "new": text})
    changed = []
    for name, text in notes.items():
        lines, cites = text.split("\n"), []
        for n, cite in cite_lines(text):
            if cite in renamed:
                lines[n] = lines[n].replace(lines[n].strip(), str(renamed[cite]))
                cites.append([str(cite), str(renamed[cite])])
        if cites:
            changed.append({"name": name, "old": text, "new": "\n".join(lines), "cites": cites})
    return {"files": files, "notes": changed, "record": fresh, "dirty": bool(files or changed or fresh != record)}


# Cited in [[Development/Code comments]]
def write(vault: Vault, files: list, notes: list, record: dict) -> None:
    """Writes a plan, but only if nobody has changed anything since."""
    for f in files:
        if vault.read_file(f["repo"], f["path"]) != f["old"]:
            raise VaultError(f"{f['path']} changed on disk, citation comments were not updated")
    for n in notes:
        if vault.read_note(n["name"]) != n["old"]:
            raise VaultError(f"{n['name']} changed on disk, citation comments were not updated")
    for f in files:
        vault.write_file(f["repo"], f["path"], f["new"])
    reviewed = vault.reviewed()
    after = dict(reviewed)
    pairs = [(f"{n['name']}|{a}", f"{n['name']}|{b}") for n in notes for a, b in n["cites"]]
    for a, _ in pairs:
        after.pop(a, None)
    after.update({b: reviewed[a] for a, b in pairs if a in reviewed})
    for n in notes:
        vault.write_note(n["name"], n["new"])
    if after != reviewed:
        vault.save_reviewed(after)
    write_atomic(vault.root / RECORD, json.dumps(record, indent=1, sort_keys=True, ensure_ascii=False))
