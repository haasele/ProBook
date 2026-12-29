"""All commands the client can call. To add one: a function with @command."""
import difflib
import importlib.util
import os
import re
import shutil
import sys
import threading
import time
import urllib.request
from pathlib import Path, PurePosixPath
from urllib.parse import quote, urlparse

from . import bundle, comments, database, doc
from .cite import Cite, check_path
from .git import Git
from .run import RUNNABLE, Place, Runner
from .symbols import symbols
from .vault import Vault, trash, write_atomic

COMMANDS = {}
UNLOCKED = set()


# Cited in [[Development/Protocol]]
def command(name, locked=True):
    """locked=False only for commands that change nothing or have to act at once."""
    def register(fn):
        COMMANDS[name] = fn
        if not locked:
            UNLOCKED.add(name)
        return fn
    return register


class App:
    def __init__(self):
        self.vault: Vault | None = None
        self.runner = Runner()
        self.write_lock = threading.RLock()

    def call(self, method: str, params: dict):
        fn = COMMANDS.get(method)
        if fn is None:
            raise ValueError(f"unknown command: {method}")
        if method != "open" and self.vault is None:
            raise ValueError("no notebook is open")
        if method in UNLOCKED:
            return fn(self, **params)
        with self.write_lock:
            return fn(self, **params)


def plugin_dir() -> Path:
    return Path(os.environ.get("PROBOOK_PLUGINS", "~/.config/probook/plugins")).expanduser()


# Cited in [[Development/Extending]]
def load_plugins(directory: Path | None = None):
    """Only from the user's folder, never from the vault: plugins are code."""
    directory = directory or plugin_dir()
    for file in sorted(directory.glob("*.py")) if directory.is_dir() else []:
        try:
            spec = importlib.util.spec_from_file_location(f"zb_plugin_{file.stem}", file)
            spec.loader.exec_module(importlib.util.module_from_spec(spec))
        except Exception as e:
            print(f"Plugin {file.name}: {e}", file=sys.stderr)


@command("open")
def open_vault(app, path):
    app.runner.reset()
    app.vault = Vault(path)
    return {"root": str(app.vault.root), "host": str(app.vault.host) if app.vault.host else None}


@command("tree", locked=False)
def tree(app):
    v = app.vault
    repos = []
    for name in v.repos():
        g = Git(v.repo_dir(name))
        repos.append({"name": name, "files": g.files(), "folders": g.new_folders(), "changes": len(g.changes()), "tags": g.tags()})
    notes = v.notes()
    return {"notes": notes, "titles": {n: v.first_line(n) for n in notes}, "folders": v.folders(), "repos": repos,
            "changes": len(v.git.changes())}


@command("note.read", locked=False)
def note_read(app, name):
    return {"name": name, "text": app.vault.read_note(name)}


def cites_on_disk(app, name) -> set[str] | None:
    """None if there is no such note."""
    try:
        return {str(c) for _, c in doc.cite_lines(app.vault.read_note(name))}
    except FileNotFoundError:
        return None


def remember(app, name, text):
    """Whoever adds a citation here sees its code: that version counts as reviewed.
    Citations that are already on disk without a reviewed version were written elsewhere and stay open."""
    known = cites_on_disk(app, name)
    old = app.vault.reviewed()
    new = dict(old)
    for _, cite in doc.cite_lines(text):
        key = f"{name}|{cite}"
        if known is None or (str(cite) not in known and key not in old):
            try:
                new[key] = cite.resolve(app.vault)["hash"]
            except Exception:
                new.pop(key, None)  # broken: nothing to review yet
    if new != old:
        app.vault.save_reviewed(new)


@command("note.write")
def note_write(app, name, text, base=None):
    """`base`: the version the text started from (see Vault.save_note)."""
    remember(app, name, text)
    return {"name": name, **app.vault.save_note(name, text, base)}


@command("note.rename")
def note_rename(app, old, new):
    app.vault.rename_note(old, new)
    return {"message": f"Renamed to {new}"}


@command("note.delete")
def note_delete(app, name):
    app.vault.delete_note(name)
    return {"message": f"Deleted {name}"}


# Cited in [[Development/Extending]]
@command("note.copy")
def note_copy(app, name):
    new = app.vault.copy_note(name)
    return {"message": f"Copied to {new}", "name": new}


@command("folder.copy")
def folder_copy(app, name):
    new = app.vault.copy_folder(name)
    return {"message": f"Copied to {new}", "name": new}


@command("folder.create")
def folder_create(app, name):
    app.vault.make_folder(name)
    return {"message": f"Created folder {name}"}


@command("folder.rename")
def folder_rename(app, old, new):
    app.vault.rename_folder(old, new)
    return {"message": f"Renamed to {new}"}


@command("folder.delete")
def folder_delete(app, name):
    app.vault.delete_folder(name)
    return {"message": f"Deleted folder {name}"}


@command("file.read", locked=False)
def file_read(app, repo, path):
    if app.vault.is_binary(repo, path):
        return {"binary": True, "database": database.is_database(app.vault._file(repo, path)), "text": "", "symbols": []}
    text = app.vault.read_file(repo, path)
    return {"text": text, "symbols": symbols(path, text)}


@command("database.read", locked=False)
def database_read(app, repo, path, table=None, offset=0):
    return database.read(app.vault._file(repo, path), table, offset)


@command("file.write")
def file_write(app, repo, path, text, base=None):
    return app.vault.save_file(repo, path, text, base)


@command("render", locked=False)
def render(app, note, text, track=True):
    """Preview: resolves citations and marks changed ones. track=False for Markdown files in the code.

    stale: the code differs from the reviewed version. unreviewed: there is no reviewed version, the
    note was written outside of ProBook. Showing a citation never counts as a review.
    """
    # In this order: note.write stores the hashes before the note.
    known = cites_on_disk(app, note) if track else None
    reviewed = app.vault.reviewed() if track else {}
    out = []
    for seg in doc.parse(text):
        if seg["type"] == "text":
            seg["text"] = doc.wiki_links(doc.html_images(seg["text"]))
        elif seg["type"] == "code":
            seg["runnable"] = seg["lang"].lower() in RUNNABLE
        else:
            cite = seg["cite"]
            seg["cite"] = str(cite)
            seg["title"] = f"{cite.repo} · {cite.path}" + (f" · {cite.symbol}" if cite.symbol else "")
            try:
                seg.update(cite.resolve(app.vault))
                seg["runnable"] = seg["lang"] in RUNNABLE
                key = f"{note}|{cite}"
                seg["stale"] = reviewed.get(key, seg["hash"]) != seg["hash"]
                seg["unreviewed"] = key not in reviewed and str(cite) in (known or ())
                seg["pinned"] = cite.rev
            except Exception as e:
                seg["error"] = str(e)
        out.append(seg)
    return {"note": note, "segments": out}


@command("cite.reviewed")
def cite_reviewed(app, note, cite, hash):
    data = app.vault.reviewed()
    data[f"{note}|{cite}"] = hash
    app.vault.save_reviewed(data)
    return {}


@command("cite.history", locked=False)
def cite_history(app, cite):
    parsed = Cite.parse(cite)
    if not parsed:
        raise ValueError("not a valid citation")
    return {"cite": cite, "versions": parsed.history(app.vault)}


@command("cite.comments", locked=False)
def cite_comments(app, on, skip=()):
    """Plan for the comments above cited code; changes nothing."""
    return comments.plan(app.vault, on, skip)


@command("cite.comments_write")
def cite_comments_write(app, files, notes, record):
    comments.write(app.vault, files, notes, record)
    return {}


@command("repo.add")
def repo_add(app, url, name):
    app.vault.add_repo(url, name)
    return {"message": f"{name} added"}


@command("repo.update")
def repo_update(app):
    messages = []
    for name in app.vault.repos():
        try:
            if n := Git(app.vault.repo_dir(name)).update_ff():
                messages.append(f"{name}: {n} new commits")
        except Exception as e:
            messages.append(f"{name}: {e}")
    return {"message": "; ".join(messages)}


@command("repo.commit")
def repo_commit(app, name, message):
    """Quick commit straight into the application's repository (with a push if there is a remote)."""
    result = Git(app.vault.repo_dir(name)).sync(message)
    return {"message": f"{name}: {result}"}


@command("vault.sync")
def vault_sync(app, message):
    return {"message": "Notizbuch: " + app.vault.git.sync(message)}


@command("bundle.create")
def bundle_create(app, name, revs):
    return {"message": f"Created bundle {bundle.create(app.vault, name, revs)}"}


METHOD = re.compile(r"\s*(?:(?:async|static|get|set|public|private|protected|override)\s+)*[*#]?(?!function\b|if\b|for\b|while\b|switch\b)[\w$]+\s*\([^\n]*\)[^\n;=]*\{")


# Cited in [[Development/Execution]]
def _explain(cite, code, done):
    """A snippet is often not a program; then say why nothing or only an error comes out."""
    if not done["ok"] and cite.path.endswith((".js", ".mjs", ".cjs", ".jsx", ".ts", ".tsx")) and METHOD.match(code):
        return f"{cite.symbol or 'This citation'} is a method. On its own, outside its class, it is not valid code:\n\n{done['text']}"
    if done["ok"] and not done["text"].strip():
        return f"Finished without output. The code defines {cite.symbol}, but nothing calls it." if cite.symbol else "Finished without output."
    return done["text"]


@command("run", locked=False)
def run(app, lang, code, key, cite=None):
    """Runs exactly `code` (that is what the person confirmed); `cite` only decides in which project."""
    if cite:
        c = Cite.parse(cite)
        if not c:
            raise ValueError(f"not a valid citation: {cite!r}")
        check_path(c.path)
        root = app.vault.repo_dir(c.repo)
        file = root / c.path
        folder = file.parent.resolve()
        if folder != root.resolve() and root.resolve() not in folder.parents:
            raise ValueError("the path leads out of the repository")
        found = c.resolve(app.vault)
        place = Place(root, file, found["start"] if found["code"] == code else 1, app.vault.read_file(c.repo, c.path) if file.is_file() else "")
        if not file.parent.is_dir():  # fixed citation whose folder no longer exists
            place.file = root / file.name
        done = app.runner.run(lang, code, root, place=place)
        return {"key": key, **done, "text": _explain(c, code, done)}
    paths = []
    for name in app.vault.repos():
        repo = app.vault.repo_dir(name)
        paths += [repo, repo / "src"]
    return {"key": key, **app.runner.run(lang, code, app.vault.root, paths)}


@command("run.reset", locked=False)
def run_reset(app):
    app.runner.reset()
    return {"message": "Stopped"}


def _git_for(app, repo):
    """repo=None: the notebook itself."""
    return app.vault.git if not repo else Git(app.vault.repo_dir(repo))


@command("graph", locked=False)
def graph(app, repo=None, limit=300):
    """Commits of all branches in topological order, with parents and refs for the graph."""
    g = _git_for(app, repo)
    limit = max(1, min(int(limit), 2000))
    try:
        out = g.run("log", "--all", "--topo-order", f"-n{limit}", "--date=short",
                    "--format=%H%x1f%P%x1f%D%x1f%an%x1f%ad%x1f%s")
    except Exception:  # no commit yet
        return {"commits": []}
    commits = []
    for line in out.splitlines():
        h, parents, refs, author, date, subject = (line.split("\x1f") + [""] * 6)[:6]
        commits.append({"id": h, "parents": parents.split(), "refs": [r.strip() for r in refs.split(",") if r.strip()],
                        "author": author, "date": date, "subject": subject})
    return {"commits": commits}


def _commit_id(g, rev):
    return g.rev_parse(rev)


@command("commit.files", locked=False)
def commit_files(app, id, repo=None):
    g = _git_for(app, repo)
    out = g.run("show", "--no-textconv", "--first-parent", "-m", "--name-status", "--format=", "-z", _commit_id(g, id))
    parts = out.split("\0")
    files, i = [], 0
    while i < len(parts) and parts[i]:
        status = parts[i]
        n = 2 if status[0] in "RC" else 1
        names = parts[i + 1:i + 1 + n]
        files.append({"status": status[0], "path": names[-1], "from": names[0] if n == 2 else None})
        i += 1 + n
    return {"files": files}


@command("commit.diff", locked=False)
def commit_diff(app, id, path, repo=None):
    g = _git_for(app, repo)
    text = g.run("show", "--no-textconv", "--first-parent", "-m", "--format=", "--unified=4",
                 _commit_id(g, id), "--", check_path(path))
    if len(text) > 400_000:
        text = text[:400_000] + "\n… (shortened)"
    return {"diff": text}


def _top(g):
    return Path(g.run("rev-parse", "--show-toplevel").strip()).resolve()


def _inside(g, rel):
    """Absolute path of a file (paths from git status are relative to the repository root); must be inside the working tree."""
    p = (_top(g) / check_path(rel.rstrip("/"))).resolve()
    if not p.is_relative_to(g.dir.resolve()):
        raise ValueError(f"outside the notebook: {rel}")
    return p


def _branch_name(name):
    if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_./-]{0,100}", name) or ".." in name or name.endswith((".lock", "/")):
        raise ValueError(f"invalid branch name: {name!r}")
    return name


@command("git.status", locked=False)
def git_status(app, repo=None):
    g = _git_for(app, repo)
    out = g.run("status", "--porcelain=v1", "-z", "-uall", "--", ".")
    parts = out.split("\0")
    files, i = [], 0
    while i < len(parts) and parts[i]:
        entry = parts[i]
        x, y, path = entry[0], entry[1], entry[3:]
        if x in "RC":
            i += 1  # the old name follows as an entry of its own
        files.append({"path": path, "staged": x if x not in " ?" else "", "unstaged": y if y not in " ?" else "", "untracked": x == "?"})
        i += 1
    branch = g.branch()
    ahead = behind = 0
    upstream = None
    if branch:
        try:
            upstream = g.run("rev-parse", "--abbrev-ref", f"{branch}@{{upstream}}").strip()
            ahead, behind = (int(n) for n in g.run("rev-list", "--left-right", "--count", f"HEAD...{upstream}").split())
        except Exception:
            pass
    try:
        branches = [b for b in g.run("for-each-ref", "--format=%(refname:short)", "refs/heads").split() if b]
    except Exception:
        branches = []
    return {"branch": branch, "upstream": upstream, "ahead": ahead, "behind": behind, "remote": g.has_remote(),
            "files": files, "branches": branches}


@command("git.stage")
def git_stage(app, paths, repo=None, stage=True):
    g = _git_for(app, repo)
    files = [str(_inside(g, p)) for p in paths]
    if stage:
        g.run("add", "--", *files)
    else:
        g.run("reset", "-q", "--", *files)
    return {"message": ""}


@command("git.commit")
def git_commit(app, message, repo=None):
    g = _git_for(app, repo)
    if not message.strip():
        raise ValueError("The commit message is empty")
    if not g.run("diff", "--cached", "--name-only", "--", ".").strip():
        raise ValueError("Nothing is staged")
    g.run("commit", "-q", "-m", message, "--", ".")
    return {"message": "Committed"}


@command("git.remote")
def git_remote(app, action, repo=None):
    """fetch, pull (only fast-forward or rebase with autostash) or push."""
    g = _git_for(app, repo)
    if not g.has_remote():
        raise ValueError("No remote is set up")
    if action == "fetch":
        g.run("fetch", "--quiet", "--tags", "origin")
        return {"message": "Fetched"}
    if action == "pull":
        g.run("fetch", "--quiet", "origin")
        try:
            g.run("pull", "--quiet", "--rebase", "--autostash")
        except Exception as e:
            try:
                g.run("rebase", "--abort")
            except Exception:
                pass
            raise ValueError(f"Conflict, please resolve it by hand: {e}") from e
        return {"message": "Pulled"}
    if action == "push":
        g.run("push", "--quiet", "-u", "origin", g.attach_branch())
        return {"message": "Pushed"}
    raise ValueError(f"unknown action: {action!r}")


@command("git.switch")
def git_switch(app, branch, repo=None, create=False):
    g = _git_for(app, repo)
    name = _branch_name(branch)
    if create:
        g.run("switch", "--quiet", "-c", name)
    else:
        g.run("switch", "--quiet", name)
    return {"message": f"Switched to {name}"}


@command("git.diff", locked=False)
def git_diff(app, path, repo=None, staged=False):
    g = _git_for(app, repo)
    f = str(_inside(g, path))
    args = ["diff", "--no-textconv", "--unified=4"] + (["--cached"] if staged else [])
    text = g.run(*args, "--", f)
    if not text and not staged:  # new file that Git doesn't know yet
        try:
            text = "".join("+" + line for line in Path(f).read_text(errors="replace").splitlines(True)[:2000])
        except OSError:
            pass
    return {"diff": text[:400_000]}


@command("git.remote_add")
def git_remote_add(app, url, repo=None, name="origin"):
    g = _git_for(app, repo)
    url = url.strip()
    if g.has_remote():
        raise ValueError("There already is a remote")
    local = Path(url).expanduser()
    ok = url.startswith(("https://", "ssh://", "git@")) or (local.is_absolute() and local.is_dir())
    if not ok or url.startswith("-") or any(c.isspace() for c in url):
        raise ValueError("Only https://, ssh://, git@host:path or a local folder are allowed")
    g.run("remote", "add", _branch_name(name), url)
    return {"message": f"Remote {name} eingerichtet"}


@command("git.blame", locked=False)
def git_blame(app, path, repo=None):
    """For each line: author, time and commit title (shown in the editor)."""
    g = _git_for(app, repo)
    try:
        out = g.run("blame", "--line-porcelain", "--", check_path(path))
    except Exception:  # not versioned
        return {"lines": []}
    lines, cur = [], {}
    for line in out.splitlines():
        if line.startswith("\t"):
            lines.append([cur.get("author", ""), int(cur.get("author-time", 0)), cur.get("summary", ""), cur.get("sha", "")[:7]])
            cur = {}
        elif " " in line:
            key, _, value = line.partition(" ")
            if len(key) == 40 and not cur:
                cur["sha"] = key
            else:
                cur[key] = value
        if len(lines) >= 20000:
            break
    for row in lines:
        if row[0] == "Not Committed Yet":
            row[0] = ""
    return {"lines": lines}


SEARCH_SKIP = {".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".pdf", ".zip", ".gz", ".woff", ".woff2", ".ttf", ".otf", ".lock", ".svg"}


@command("search", locked=False)
def search(app, query, limit=80):
    """Full text search over notes and all repository files (matches: name first, then contents)."""
    q = query.strip().lower()
    limit = max(1, min(int(limit), 300))
    if len(q) < 2:
        return {"query": query, "hits": []}
    v = app.vault
    deadline = time.monotonic() + 3.0
    names, content = [], []

    def scan(kind, repo, path, text):
        found = 0
        for n, line in enumerate(text.splitlines(), 1):
            if q in line.lower():
                content.append({"kind": kind, "repo": repo, "path": path, "line": n, "text": line.strip()[:200]})
                found += 1
                if found >= 3 or len(content) >= limit:
                    return

    for name in v.notes():
        if q in name.lower():
            names.append({"kind": "note", "repo": None, "path": name, "line": 0, "text": ""})
    for name in v.notes():
        if len(content) >= limit or time.monotonic() > deadline:
            break
        try:
            scan("note", None, name, v.read_note(name)[:1_000_000])
        except Exception:
            pass
    for repo in v.repos():
        try:
            files = Git(v.repo_dir(repo)).files()
        except Exception:
            continue
        for path in files:
            if len(content) >= limit or time.monotonic() > deadline:
                break
            if q in path.lower():
                names.append({"kind": "file", "repo": repo, "path": path, "line": 0, "text": ""})
            if PurePosixPath(path).suffix.lower() in SEARCH_SKIP:
                continue
            try:
                text = v.read_file(repo, path)
            except Exception:
                continue
            if len(text) < 1_000_000 and "\0" not in text[:4000]:
                scan("file", repo, path, text)
    return {"query": query, "hits": (names[:20] + content)[:limit]}


def _entry(app, repo, path):
    """Path of an entry in the repository, without following a symlink at its end (rename, delete)."""
    base = app.vault.repo_dir(repo).resolve()
    parent = (base / check_path(path)).parent.resolve()
    if not parent.is_relative_to(base):
        raise ValueError(f"outside the repository: {path}")
    return parent / PurePosixPath(path).name


@command("file.create")
def file_create(app, repo, path, folder=False):
    target = _entry(app, repo, path)
    if os.path.lexists(target):
        raise ValueError(f"{path} already exists")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.mkdir() if folder else target.touch(exist_ok=False)
    return {}


@command("file.rename")
def file_rename(app, repo, path, new):
    """Rename or move; never overwrites anything."""
    source, target = _entry(app, repo, path), _entry(app, repo, new)
    if not os.path.lexists(source):
        raise ValueError(f"{path} doesn't exist")
    if os.path.lexists(target):
        raise ValueError(f"{new} already exists")
    if target.is_relative_to(source):
        raise ValueError("a folder can't be moved into itself")
    target.parent.mkdir(parents=True, exist_ok=True)
    source.rename(target)
    return {}


@command("file.copy")
def file_copy(app, repo, path, folder=""):
    """Copy into a folder of the repository, with a free name if needed (a.py → a copy.py)."""
    source = _entry(app, repo, path)
    name = PurePosixPath(path)
    prefix = f"{folder}/" if folder else ""
    candidates = [name.name, f"{name.stem} copy{name.suffix}", *(f"{name.stem} copy {i}{name.suffix}" for i in range(2, 1000))]
    for candidate in candidates:
        target = _entry(app, repo, prefix + candidate)
        if not os.path.lexists(target):
            break
    else:
        raise ValueError("no free name for the copy")
    if source.is_dir() and not source.is_symlink():
        if target.is_relative_to(source):
            raise ValueError("a folder can't be copied into itself")
        shutil.copytree(source, target, symlinks=True)
    else:
        shutil.copy2(source, target, follow_symlinks=False)
    return {"path": prefix + candidate}


@command("file.delete")
def file_delete(app, repo, path):
    """Into the trash, never deleted for good."""
    target = _entry(app, repo, path)
    if not os.path.lexists(target):
        raise ValueError(f"{path} doesn't exist")
    trash(target)
    return {}


@command("file.changes", locked=False)
def file_changes(app, repo, path):
    """Difference between the last commit and the file now (staged or not)."""
    g = _git_for(app, repo)
    f = str(_entry(app, repo, path))
    try:
        text = g.run("diff", "--no-textconv", "--no-ext-diff", "--unified=4", "HEAD", "--", f)
    except Exception:  # no commit yet
        text = ""
    if not text and not g.run("ls-files", "--", f).strip():  # new file
        text = "".join("+" + line for line in Path(f).read_text(errors="replace").splitlines(True)[:5000])
    return {"diff": text[:400_000]}


@command("file.history", locked=False)
def file_history(app, repo, path, limit=200):
    """Commits that changed this file, also across renames."""
    g = _git_for(app, repo)
    f = str(_entry(app, repo, path))
    try:
        out = g.run("log", "--follow", f"-n{max(1, min(int(limit), 1000))}", "--date=short", "--name-only",
                    "--format=%x1e%H%x1f%an%x1f%ad%x1f%s", "-z", "--", f)
    except Exception:
        return {"commits": []}
    commits = []
    for block in out.split("\x1e")[1:]:
        head, _, names = block.partition("\0")
        h, author, date, subject = (head.split("\x1f") + [""] * 4)[:4]
        name = next((n.strip("\n") for n in names.split("\0") if n.strip("\n")), path)
        commits.append({"id": h, "author": author, "date": date, "subject": subject.strip(), "path": name})
    return {"commits": commits}


@command("file.compare", locked=False)
def file_compare(app, a_repo, a_path, b_repo, b_path):
    a, b = (app.vault.read_file(r, p) for r, p in ((a_repo, a_path), (b_repo, b_path)))
    if max(len(a), len(b)) > 2_000_000:
        raise ValueError("these files are too large to compare")
    lines = difflib.unified_diff(a.splitlines(), b.splitlines(), a_path, b_path, n=4, lineterm="")
    return {"diff": "\n".join(lines)}


@command("file.remote_url", locked=False)
def file_remote_url(app, repo, path):
    """Web address of the file at the current commit; credentials in the remote URL are left out."""
    g = _git_for(app, repo)
    _entry(app, repo, path)
    try:
        url = g.run("remote", "get-url", "origin").strip()
    except Exception as e:
        raise ValueError("this repository has no remote called origin") from e
    m = re.fullmatch(r"(?:https?://|ssh://)(?:[^@/]*@)?([^/:]+)(?::\d+)?/(.+?)(?:\.git)?/?", url) or \
        re.fullmatch(r"(?:[^@/]+@)?([^/:]+):(?!/)(.+?)(?:\.git)?/?", url)
    if not m:
        raise ValueError("the remote is not a web server")
    host, project = m.groups()
    kind = "/-/blob/" if "gitlab" in host else "/src/" if "bitbucket" in host else "/src/commit/" if host in ("codeberg.org", "gitea.com") else "/blob/"
    return {"url": f"https://{host}/{project}{kind}{g.rev_parse('HEAD')}/{quote(path)}"}


PLUGIN_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,60}\.py")


@command("plugin.fetch", locked=False)
def plugin_fetch(app, url):
    """Downloads a single .py file over https into the plugin folder. The person has confirmed this."""
    parsed = urlparse(url.strip())
    if parsed.scheme != "https" or not parsed.hostname:
        raise ValueError("Only https addresses are supported")
    path = parsed.path
    if parsed.hostname == "github.com" and "/blob/" in path:  # web view -> raw file
        owner_repo, _, rest = path.partition("/blob/")
        parsed = parsed._replace(netloc="raw.githubusercontent.com")
        path = f"{owner_repo}/{rest}"
        parsed = parsed._replace(path=path)
    name = PurePosixPath(path).name
    if not PLUGIN_NAME.fullmatch(name):
        raise ValueError("The address has to point to a .py file")
    request = urllib.request.Request(parsed.geturl(), headers={"User-Agent": "probook"})
    with urllib.request.urlopen(request, timeout=20) as response:
        data = response.read(300_001)
    if len(data) > 300_000:
        raise ValueError("The file is too large (300 KB at most)")
    text = data.decode("utf-8")
    compile(text, name, "exec")  # only checks the syntax, runs nothing
    target = plugin_dir()
    target.mkdir(parents=True, exist_ok=True)
    write_atomic(target / name, text)
    return {"message": f"Plugin {name} installiert", "name": name}
