"""Citations: ![[repo:path/file.py::Class.method@v1.2]] or ...#L3-L9"""
import difflib
import hashlib
import re
from dataclasses import dataclass
from pathlib import PurePosixPath

from .git import Git, GitError
from .symbols import language, symbols

REPO_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9._-]*")
CITE = re.compile(r"!\[\[(?P<repo>[A-Za-z0-9_][A-Za-z0-9._-]*):(?P<rest>[^\]]+)\]\]")

# Line written by comments.py; it is never part of the cited code.
MARK = re.compile(r"\s*(#|//|--|/\*|<!--) Cited in \[\[[^\[\]]+\]\](, \[\[[^\[\]]+\]\])*( \*/| -->)?\s*")


class CiteError(Exception):
    pass


def check_path(path: str) -> str:
    parts = path.split("/")
    if "\\" in path or ":" in path or any(p in ("", ".", "..") or p.lower() == ".git" for p in parts):
        raise CiteError(f"invalid path: {path!r}")
    return path


@dataclass(frozen=True)
class Cite:
    repo: str
    path: str
    symbol: str | None = None
    lines: tuple[int, int] | None = None
    rev: str | None = None

    # Cited in [[Development/Resolving citations]]
    @classmethod
    def parse(cls, line: str) -> "Cite | None":
        m = CITE.fullmatch(line.strip())
        if not m:
            return None
        rest, rev, symbol, lines = m["rest"], None, None, None
        head, at, tail = rest.rpartition("@")
        # '@' in folder names (such as '@types/') is not a revision.
        if at and "::" not in tail and "#" not in tail and not PurePosixPath(tail).suffix in (".js", ".ts"):
            rest, rev = head, tail
        if "::" in rest:
            rest, symbol = rest.split("::", 1)
        elif r := re.fullmatch(r"(.*)#L(\d+)(?:-L(\d+))?", rest):
            rest, lines = r[1], (int(r[2]), int(r[3] or r[2]))
        return cls(m["repo"], rest, symbol, lines, rev)

    def __str__(self) -> str:
        s = f"![[{self.repo}:{self.path}"
        if self.symbol:
            s += f"::{self.symbol}"
        if self.lines:
            s += f"#L{self.lines[0]}-L{self.lines[1]}"
        return s + (f"@{self.rev}" if self.rev else "") + "]]"

    # Cited in [[Development/Resolving citations]]
    def extract(self, source: str) -> dict:
        # Same hash on Windows, macOS and Linux.
        lines = source.replace("\r\n", "\n").split("\n")
        if lines and lines[-1] == "":
            lines.pop()
        total = max(len(lines), 1)
        start, end = 1, total
        if self.lines:
            start, end = self.lines
            if not 1 <= start <= min(end, total):
                raise CiteError(f"lines {start}-{end} don't exist")
            end = min(end, total)
        elif self.symbol:
            for s in symbols(self.path, source):
                if s["name"] == self.symbol:
                    start, end = s["start"], s["end"]
                    break
            else:
                raise CiteError(f"'{self.symbol}' was not found in {self.path}")
        code = "\n".join(line for line in lines[start - 1:end] if not MARK.fullmatch(line))
        return {"code": code, "lang": language(self.path), "start": start, "end": end,
                "hash": hashlib.sha256(code.encode()).hexdigest()}

    # Cited in [[Development/Resolving citations]]
    def resolve(self, vault, rev_override: str | None = None) -> dict:
        """Without a revision the working tree is read, otherwise the version in Git."""
        check_path(self.path)
        repo = vault.repo_dir(self.repo)
        if rev := self.rev or rev_override:
            return self.extract(Git(repo).show(rev, self.path))
        return self.extract(vault.read_file(self.repo, self.path))

    # Cited in [[Development/Resolving citations]]
    def history(self, vault) -> list[dict]:
        """Only commits that change the cited part (newest first)."""
        check_path(self.path)
        repo = Git(vault.repo_dir(self.repo))
        out, previous = [], None
        for commit in reversed(repo.log(self.path)):
            try:
                code = self.extract(repo.show(commit["id"], self.path))["code"]
            except (CiteError, GitError):
                continue
            if code != previous:
                diff = "\n".join(difflib.unified_diff(
                    (previous or "").split("\n") if previous is not None else [],
                    code.split("\n"), "before", "after", lineterm=""))
                out.append({**commit, "code": code, "diff": diff})
                previous = code
        return out[::-1]
