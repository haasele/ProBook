"""A vault is a Git repository of its own; applications are submodules in it."""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

from .cite import REPO_NAME, check_path
from .doc import WIKI, text_lines
from .git import Git

WELCOME = """# Start

1. Add a repository: the link icon next to **Code** in the sidebar.
2. Unfold a file and click a function: its citation lands in the open note.
3. Notes save themselves. `Ctrl+O` opens notes and files, pressing Shift twice searches everywhere.

Citations look like this: `![[repo:path/file.py::function]]`. With `@v1.0` at the end they stay at that version.

```python
sum(range(10))
```
"""


class VaultError(Exception):
    pass


# Marks a notebook and holds what ProBook remembers about it.
STATE = ".notebook"
OLD_STATE = ".zitatbuch"  # its name up to version 0.1


def is_notebook(folder: Path) -> bool:
    return any((folder / name).is_dir() for name in (STATE, OLD_STATE))


# Cited in [[Development/Notebook and files]]
def _move_old_state(root: Path) -> None:
    """Notebooks from before the renaming keep their reviewed citations and comments."""
    old, state = root / OLD_STATE, root / STATE
    if old.is_dir() and not old.is_symlink() and not state.exists():
        old.rename(state)
    if (state / "geprueft.json").exists() and not (state / "reviewed.json").exists():
        (state / "geprueft.json").rename(state / "reviewed.json")


# Cited in [[Development/Notebook and files]]
def write_atomic(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=".tmp-")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        os.replace(tmp, path)
    finally:
        Path(tmp).unlink(missing_ok=True)


# Cited in [[Development/Concurrent writing]]
@contextmanager
def file_lock(root: Path):
    """Window, terminal and agents write as separate processes; only one at a time reads and replaces."""
    try:
        import fcntl
    except ImportError:  # Windows: only the atomic replacing is left there
        yield
        return
    name = f"probook-{os.getuid()}-{hashlib.sha256(str(root).encode()).hexdigest()[:16]}.lock"
    fd = os.open(Path(tempfile.gettempdir()) / name, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


# Cited in [[Development/Concurrent writing]]
def merge(mine: str, base: str, theirs: str) -> str | None:
    """Three-way merge with Git; None if both changed the same lines."""
    with tempfile.TemporaryDirectory(prefix="probook-") as d:
        files = []
        for name, text in (("mine", mine), ("base", base), ("theirs", theirs)):
            files.append(Path(d, name))
            files[-1].write_bytes(text.encode())
        p = subprocess.run(["git", "merge-file", "-p", *map(str, files)], capture_output=True, timeout=60)
    return p.stdout.decode() if p.returncode == 0 else None


# The path comes in a variable: as a part of the script, quotes in a name could run something.
RECYCLE = """
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName Microsoft.VisualBasic
$kind = if (Test-Path -LiteralPath $env:PROBOOK_TRASH -PathType Container) { 'DeleteDirectory' } else { 'DeleteFile' }
[Microsoft.VisualBasic.FileIO.FileSystem]::$kind($env:PROBOOK_TRASH, 'OnlyErrorDialogs', 'SendToRecycleBin')
"""


def trash_command(system: str = sys.platform) -> list[str]:
    if system == "win32":
        return ["powershell", "-NoProfile", "-NonInteractive", "-Command", RECYCLE]
    # macOS has `trash` since version 14.
    return ["/usr/bin/trash"] if system == "darwin" else ["gio", "trash", "--"]


# Cited in [[Development/Decisions]]
def trash(path: Path) -> None:
    """Into the trash, never deleted for good."""
    try:
        command = trash_command() + ([] if sys.platform == "win32" else [str(path)])
        p = subprocess.run(command, env={**os.environ, "PROBOOK_TRASH": str(path)}, capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise VaultError(f"no trash available ({e}); nothing was deleted") from e
    if p.returncode:
        raise VaultError(f"couldn't move it to the trash: {p.stderr.strip()}")


# Cited in [[Development/Notebook and files]]
def locate(path) -> tuple[Path, Path | None]:
    """A vault always belongs to a repository.

    - Folder with .notebook: is a (local) vault itself.
    - Git repository or folder with .probook: the vault is inside it in .probook and travels with
      the repository the folder belongs to (even if it is a subfolder of it).
    - Otherwise: a new local vault with a repository of its own.
    Returns (vault folder, host repository or None).
    """
    path = Path(path).expanduser()
    if path.name == ".probook":
        path = path.parent
    if is_notebook(path):
        return path, None
    if (path / ".git").exists() or (path / ".probook").is_dir():
        return path / ".probook", enclosing_repo(path)
    return path, None


def enclosing_repo(path: Path) -> Path | None:
    path = path.absolute()
    return next((p for p in (path, *path.parents) if (p / ".git").exists()), None)


def find(start) -> Path | None:
    """The nearest folder with a notebook, from `start` upwards. Creates nothing."""
    start = Path(start).expanduser().absolute()
    for p in (start, *start.parents):
        if is_notebook(p) or is_notebook(p / ".probook"):
            return p.parent if p.name == ".probook" else p
    return None


class Vault:
    def __init__(self, root):
        root, host = locate(root)
        self.root = root
        self.root.mkdir(parents=True, exist_ok=True)
        self.root = self.root.resolve()
        self.host = host.resolve() if host else None
        self.host_name = re.sub(r"[^A-Za-z0-9._-]", "_", self.host.name).lstrip(".-") or "repo" if self.host else None
        self.git = Git(self.root)
        if not self.host and not (self.root / ".git").exists():
            self.git.run("init", "--quiet", "-b", "main")
        _move_old_state(self.root)
        for name in ("notes", "repositories", STATE):
            if (self.root / name).is_symlink():
                raise VaultError(f"{name} must not be a symlink")
            (self.root / name).mkdir(exist_ok=True)
        if not self.notes():
            self.write_note("Start", WELCOME)

    def repos(self) -> list[str]:
        names = sorted(p.name for p in (self.root / "repositories").iterdir()
                       if p.is_dir() and not p.is_symlink() and REPO_NAME.fullmatch(p.name))
        if self.host_name:  # its own repository can always be cited
            names = [self.host_name, *[n for n in names if n != self.host_name]]
        return names

    def repo_dir(self, name: str) -> Path:
        if self.host and name == self.host_name:
            return self.host
        path = self.root / "repositories" / name
        if not REPO_NAME.fullmatch(name) or path.is_symlink() or not (path / ".git").exists():
            raise VaultError(f"repository '{name}' is missing or not initialised")
        return path

    def add_repo(self, url: str, name: str) -> None:
        if not REPO_NAME.fullmatch(name):
            raise VaultError("Name: only letters, digits, . _ -")
        self.git.add_submodule(url.strip(), f"repositories/{name}")

    def _file(self, repo: str, path: str) -> Path:
        base = self.repo_dir(repo)
        file = (base / check_path(path)).resolve()
        # Symlinks must not lead out of the repository.
        if not file.is_relative_to(base.resolve()):
            raise VaultError("the path leads out of the repository")
        return file

    def is_binary(self, repo: str, path: str) -> bool:
        """Not text: contains NUL bytes or can't be read as UTF-8 (only the beginning is checked)."""
        with self._file(repo, path).open("rb") as f:
            head = f.read(8192)
        if b"\0" in head:
            return True
        try:
            head.decode("utf-8")
        except UnicodeDecodeError as e:
            return e.start < len(head) - 4  # a character cut off at the end doesn't count
        return False

    def read_file(self, repo: str, path: str) -> str:
        file = self._file(repo, path)
        if file.stat().st_size > 4_000_000:
            raise VaultError("the file is too large")
        # Read bytes: line endings survive writing back.
        return file.read_bytes().decode("utf-8")

    def write_file(self, repo: str, path: str, text: str) -> None:
        file = self._file(repo, path)
        mode = file.stat().st_mode
        write_atomic(file, text)
        file.chmod(mode)

    def _note(self, name: str) -> Path:
        parts = name.split("/")
        if any(not p or p.startswith(".") or set(p) & set('\\:\0') for p in parts):
            raise VaultError(f"invalid note name: {name!r}")
        path = self.root / "notes"
        for part in [*parts[:-1], parts[-1] + ".md"]:
            path = path / part
            if path.is_symlink():
                raise VaultError("symlinks are not allowed in notes")
        return path

    def notes(self) -> list[str]:
        base = self.root / "notes"
        out = []
        for directory, dirs, files in os.walk(base):  # doesn't follow symlinks
            dirs[:] = [d for d in dirs if not d.startswith(".")]
            for f in files:
                p = Path(directory, f)
                if f.endswith(".md") and not f.startswith(".") and not p.is_symlink():
                    out.append(p.relative_to(base).as_posix()[:-3])
        return sorted(out)

    def _dir(self, name: str) -> Path:
        parts = name.split("/")
        if any(not p or p.startswith(".") or set(p) & set('\\:\0') for p in parts):
            raise VaultError(f"invalid folder name: {name!r}")
        path = self.root / "notes"
        for part in parts:
            path = path / part
            if path.is_symlink():
                raise VaultError("symlinks are not allowed in notes")
        return path

    def folders(self) -> list[str]:
        base = self.root / "notes"
        out = []
        for directory, dirs, _ in os.walk(base):
            dirs[:] = [d for d in dirs if not d.startswith(".") and not Path(directory, d).is_symlink()]
            for d in dirs:
                out.append(Path(directory, d).relative_to(base).as_posix())
        return sorted(out)

    def make_folder(self, name: str) -> None:
        path = self._dir(name)
        path.mkdir(parents=True, exist_ok=True)
        keep = path / ".gitkeep"  # Git doesn't keep empty folders
        if not keep.exists():
            keep.write_text("", encoding="utf-8")

    def rename_note(self, old: str, new: str) -> None:
        src, dst = self._note(old), self._note(new)
        if dst.exists():
            raise VaultError(f"{new} already exists")
        before = self.notes()
        dst.parent.mkdir(parents=True, exist_ok=True)
        src.rename(dst)
        self._relink(before, {old: new})

    def _relink(self, before: list[str], moved: dict[str, str]) -> None:
        """Wiki links and reviewed citations follow renamed notes. `before`: all names before."""
        leaf = lambda name: name.rsplit("/", 1)[-1]  # noqa: E731
        first = {}  # this is how the app resolves a link without a folder
        for name in before:
            first.setdefault(leaf(name).lower(), name)
        after = [leaf(moved.get(n, n)).lower() for n in before]

        def target(m):
            raw = m[1]
            link = raw.removesuffix(".md")
            if link in moved:
                return f"[[{moved[link]}]]"
            old = first.get(link.lower()) if link not in before else None
            if old not in moved or leaf(moved[old]) == leaf(old):
                return m[0]
            new = moved[old]
            return f"[[{leaf(new) if after.count(leaf(new).lower()) == 1 else new}]]"

        for name in self.notes():
            text = self.read_note(name)
            lines = text.split("\n")
            for n, line in text_lines(text):
                lines[n] = WIKI.sub(target, line)
            if (new := "\n".join(lines)) != text:
                self.write_note(name, new)
        reviewed = self.reviewed()
        fresh = {}
        for key, value in reviewed.items():
            name, sep, cite = key.partition("|")
            fresh[moved.get(name, name) + sep + cite] = value
        if fresh != reviewed:
            self.save_reviewed(fresh)

    def delete_note(self, name: str) -> None:
        trash(self._note(name))

    def rename_folder(self, old: str, new: str) -> None:
        src, dst = self._dir(old), self._dir(new)
        if dst.exists():
            raise VaultError(f"{new} already exists")
        before = self.notes()
        dst.parent.mkdir(parents=True, exist_ok=True)
        src.rename(dst)
        self._relink(before, {n: new + n[len(old):] for n in before if n.startswith(old + "/")})

    def delete_folder(self, name: str) -> None:
        path = self._dir(name)
        if path.is_dir():
            trash(path)

    def copy_note(self, name: str) -> str:
        existing = set(self.notes())
        new, n = f"{name} copy", 1
        while new in existing:
            n += 1
            new = f"{name} copy {n}"
        self.write_note(new, self.read_note(name))
        self._copy_reviewed({name: new})
        return new

    def _copy_reviewed(self, copies: dict[str, str]) -> None:
        """A copy is as reviewed as its original."""
        reviewed = self.reviewed()
        fresh = {copies[name] + sep + cite: value for key, value in reviewed.items()
                 for name, sep, cite in [key.partition("|")] if name in copies}
        if fresh:
            self.save_reviewed({**reviewed, **fresh})

    def copy_folder(self, name: str) -> str:
        src = self._dir(name)
        new, n = f"{name} copy", 1
        while self._dir(new).exists():
            n += 1
            new = f"{name} copy {n}"
        shutil.copytree(src, self._dir(new), symlinks=False, ignore=shutil.ignore_patterns(".*"))
        (self._dir(new) / ".gitkeep").write_text("", encoding="utf-8")
        self._copy_reviewed({n: new + n[len(name):] for n in self.notes() if n.startswith(name + "/")})
        return new

    def first_line(self, name: str) -> str:
        """First line that isn't empty (the name shown in the explorer); reads only the beginning."""
        try:
            with self._note(name).open(encoding="utf-8", errors="replace") as f:
                for line in f.read(2048).splitlines():
                    if line.strip():
                        return line.strip()[:120]
        except OSError:
            pass
        return ""

    def read_note(self, name: str) -> str:
        return self._note(name).read_text(encoding="utf-8")

    def write_note(self, name: str, text: str) -> None:
        write_atomic(self._note(name), text)

    # Cited in [[Development/Concurrent writing]]
    def save_note(self, name: str, text: str, base: str | None = None) -> dict:
        """Like write_note, but what changed on disk since `base` never gets lost.

        Result: {"text": …} after a merge, {"conflict": note} if both changed the same
        lines (the other version is then in that note).
        """
        with file_lock(self.root):
            path = self._note(name)
            # As the window and the terminal got it: Windows editors end lines with \r\n.
            disk = self.read_note(name) if path.exists() else None
            if base is None or disk is None or disk in (base, text):
                self.write_note(name, text)
                return {}
            if (merged := merge(text, base, disk)) is not None:
                self.write_note(name, merged)
                return {"text": merged}
            taken = {n.lower() for n in self.notes()}
            other = next(n for i in range(1, 10_000) if (n := f"{name} conflict" + (f" {i}" if i > 1 else "")).lower() not in taken)
            self.write_note(other, disk)
            self.write_note(name, text)
            return {"conflict": other}

    def save_file(self, repo: str, path: str, text: str, base: str | None = None) -> dict:
        """Like save_note, but on a conflict the file stays as it is: {"conflict": version on disk}."""
        with file_lock(self.root):
            disk = self.read_file(repo, path) if base is not None else None
            if disk is None or disk in (base, text):
                self.write_file(repo, path, text)
                return {}
            if (merged := merge(text, base, disk)) is not None:
                self.write_file(repo, path, merged)
                return {"text": merged}
            return {"conflict": disk}

    def reviewed(self) -> dict:
        """Last reviewed version of each citation: key -> hash."""
        try:
            return json.loads((self.root / STATE / "reviewed.json").read_text("utf-8"))
        except (OSError, ValueError):
            return {}

    def save_reviewed(self, data: dict) -> None:
        write_atomic(self.root / STATE / "reviewed.json", json.dumps(data, indent=1, sort_keys=True))
