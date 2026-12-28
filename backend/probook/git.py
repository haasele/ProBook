"""Hardened wrapper around the git program. Never through a shell."""
import os
import subprocess
from pathlib import Path


class GitError(Exception):
    pass


def check_rev(rev: str) -> str:
    if not rev or rev.startswith("-") or ":" in rev or any(c.isspace() for c in rev):
        raise GitError(f"invalid revision: {rev!r}")
    return rev


class Git:
    def __init__(self, directory):
        self.dir = Path(directory)

    # Cited in [[Development/Decisions]]
    def run(self, *args: str, extra: tuple = ()) -> str:
        cmd = [
            "git",
            # Hooks and fsmonitor would start other people's code.
            "-c", f"core.hooksPath={os.devnull}",
            "-c", "core.fsmonitor=false",
            "-c", "protocol.ext.allow=never",
            *extra, *args,
        ]
        env = {**os.environ, "GIT_TERMINAL_PROMPT": "0"}
        try:
            p = subprocess.run(cmd, cwd=self.dir, env=env, capture_output=True,
                               stdin=subprocess.DEVNULL, timeout=300)
        except (OSError, subprocess.TimeoutExpired) as e:
            raise GitError(f"git: {e}") from e
        if p.returncode:
            raise GitError(f"git {args[0]}: {p.stderr.decode(errors='replace').strip()}")
        return p.stdout.decode(errors="replace")

    def rev_parse(self, rev: str) -> str:
        return self.run("rev-parse", "--verify", check_rev(rev) + "^{commit}").strip()

    def show(self, rev: str, path: str) -> str:
        return self.run("show", "--no-textconv", f"{check_rev(rev)}:{path}")

    def log(self, path: str, limit: int = 300) -> list[dict]:
        out = self.run("log", f"-n{limit}", "--date=short", "--format=%H%x09%ad%x09%s", "--", path)
        return [dict(zip(("id", "date", "subject"), line.split("\t", 2))) for line in out.splitlines()]

    def tags(self) -> list[str]:
        return self.run("tag", "--sort=-creatordate").split()

    def files(self) -> list[str]:
        """Existing files: tracked and new ones, without ignored ones and without the notebook itself (.probook)."""
        known = self.run("ls-files", "-z").split("\0") + self.run("ls-files", "-z", "--others", "--exclude-standard").split("\0")
        return sorted({f for f in known if f and ".probook" not in f.split("/") and os.path.lexists(self.dir / f)})

    def new_folders(self) -> list[str]:
        """New folders, also empty ones (Git doesn't know those)."""
        out = self.run("ls-files", "-z", "--others", "--exclude-standard", "--directory").split("\0")
        return [f.rstrip("/") for f in out if f.endswith("/") and f != "./" and ".probook" not in f.split("/")]

    def changes(self) -> list[str]:
        # "." limits this to the current folder (the vault may be in the .probook of someone's repository).
        return self.run("status", "--porcelain", "--untracked-files=all", "--", ".").splitlines()

    def has_remote(self) -> bool:
        return bool(self.run("remote").strip())

    def branch(self) -> str | None:
        try:
            return self.run("symbolic-ref", "-q", "--short", "HEAD").strip()
        except GitError:
            return None

    def attach_branch(self) -> str:
        """After cloning, submodules are on a 'detached HEAD'."""
        if branch := self.branch():
            return branch
        name = self.run("symbolic-ref", "--short", "refs/remotes/origin/HEAD").strip().removeprefix("origin/")
        head = self.rev_parse("HEAD")
        self.run("switch", "--quiet", name)
        try:
            self.run("merge", "--ff-only", "--quiet", head)
        except GitError:
            self.run("switch", "--quiet", "--detach", head)
            raise
        return name

    def commit_all(self, message: str) -> bool:
        self.run("add", "-A", "--", ".")
        if not self.run("diff", "--cached", "--name-only", "--", ".").strip():
            return False
        self.run("commit", "-q", "-m", message, "--only", "--", ".")
        return True

    def update_ff(self) -> int:
        """Fetches new commits and only fast-forwards. Never overwrites local work."""
        if not self.has_remote():
            return 0
        self.run("fetch", "--quiet", "--tags", "origin")
        n = int(self.run("rev-list", "--count", "HEAD..origin/HEAD"))
        if n:
            if self.changes():
                raise GitError(f"{n} new commits, but there are local changes")
            self.run("merge", "--ff-only", "--quiet", "origin/HEAD")
        return n

    def sync(self, message: str) -> str:
        """Commit, rebase, push. On a conflict the rebase is aborted."""
        if self.has_remote():
            self.attach_branch()
        committed = self.commit_all(message)
        if not self.has_remote():
            return "Committed locally (no remote)" if committed else "Nothing to do"
        self.run("fetch", "--quiet", "origin")
        branch = self.branch()
        upstream = f"refs/remotes/origin/{branch}"
        try:
            self.run("rev-parse", "--verify", "-q", upstream)
        except GitError:
            pass  # new branch
        else:
            try:
                self.run("rebase", "--quiet", "--autostash", upstream)
            except GitError as e:
                self.run("rebase", "--abort")
                raise GitError(f"Conflict with the remote, please resolve it by hand: {e}") from e
        self.run("push", "--quiet", "-u", "origin", branch)
        return "Synced"

    def add_submodule(self, url: str, rel: str) -> None:
        if url.startswith("-"):
            raise GitError("invalid URL")
        # Local paths only if the person names exactly this folder.
        extra = ("-c", "protocol.file.allow=always") if Path(url).is_dir() else ()
        self.run("submodule", "add", "--quiet", "--", url, rel, extra=extra)
