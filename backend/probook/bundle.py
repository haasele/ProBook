"""A bundle freezes all notes and their citations at certain versions."""
import json
import re

from . import doc
from .cite import REPO_NAME
from .git import Git
from .vault import VaultError, write_atomic


def _fence(code: str) -> str:
    return "`" * max(3, max(map(len, re.findall("`+", code)), default=0) + 1)


def create(vault, name: str, revs: dict) -> str:
    """revs: a tag/commit for each repository (such as the app's version); otherwise HEAD."""
    if not REPO_NAME.fullmatch(name):
        raise VaultError("Bundle name: only letters, digits, . _ -")
    bundles = vault.root / "bundles"
    target = bundles / name
    if bundles.is_symlink() or target.exists():
        raise VaultError(f"Bundle '{name}' already exists")

    pins = {}  # resolve once: all citations see the same commit
    for repo in vault.repos():
        rev = revs.get(repo) or "HEAD"
        pins[repo] = {"rev": rev, "commit": Git(vault.repo_dir(repo)).rev_parse(rev)}

    files = {}  # build everything first: a broken citation leaves no half bundle behind
    for note in vault.notes():
        out = []
        for seg in doc.parse(vault.read_note(note)):
            if seg["type"] == "text":
                out.append(seg["text"])
                continue
            if seg.get("front"):
                out.append(f"---\n{seg['code']}\n---")
                continue
            if seg["type"] == "code":
                f = _fence(seg["code"])
                out.append(f"{f}{seg['lang']}\n{seg['code']}\n{f}")
                continue
            cite = seg["cite"]
            if cite.repo not in pins:
                raise VaultError(f"{note}: repository '{cite.repo}' is missing")
            try:
                snip = cite.resolve(vault, pins[cite.repo]["commit"])
                commit = (Git(vault.repo_dir(cite.repo)).rev_parse(cite.rev)
                          if cite.rev else pins[cite.repo]["commit"])
            except Exception as e:
                raise VaultError(f"{note}: {cite}: {e}") from e
            f = _fence(snip["code"])
            out.append(f"*{cite.repo}:{cite.path}, lines {snip['start']}-{snip['end']}, "
                       f"commit {commit[:10]}*\n\n{f}{snip['lang']}\n{snip['code']}\n{f}")
        files[note] = "\n".join(out) + "\n"

    for note, text in files.items():
        write_atomic(target / f"{note}.md", text)
    write_atomic(target / "manifest.json", json.dumps({"name": name, "repositories": pins}, indent=2))
    rel = f"bundles/{name}"
    vault.git.run("add", "--", rel)
    vault.git.run("commit", "-q", "-m", f"Bundle {name}", "--", rel)
    vault.git.run("tag", "--", f"bundle/{name}")
    return rel
