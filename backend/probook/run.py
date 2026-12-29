"""Running code blocks. Runs with the person's permissions, this is NOT a sandbox."""
import json
import os
import queue
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
import threading
import tomllib
from dataclasses import dataclass
from pathlib import Path

KERNEL = r'''
import ast, json, os, sys, tempfile, traceback
proto_in = os.fdopen(os.dup(0), "r", encoding="utf-8")
proto_out = os.fdopen(os.dup(1), "w", encoding="utf-8")
os.dup2(os.open(os.devnull, os.O_RDONLY), 0)
sys.path[:0] = sys.argv[1:]
env = {"__name__": "__main__"}
for line in proto_in:
    code = json.loads(line)
    with tempfile.TemporaryFile() as cap:
        os.dup2(cap.fileno(), 1)
        os.dup2(cap.fileno(), 2)
        sys.stdout = sys.stderr = open(cap.fileno(), "w", encoding="utf-8", closefd=False, buffering=1)
        ok = True
        try:
            tree = ast.parse(code)
            last = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
            exec(compile(tree, "<block>", "exec"), env)
            if last is not None:
                value = eval(compile(ast.Expression(last.value), "<block>", "eval"), env)
                if value is not None:
                    print(repr(value))
        except BaseException as e:
            ok = False
            tb = e.__traceback__
            while tb and tb.tb_frame.f_code.co_filename != "<block>":
                tb = tb.tb_next
            traceback.print_exception(e.with_traceback(tb))
        sys.stdout.flush()
        cap.seek(0)
        text = cap.read(100000).decode("utf-8", "replace").replace("\r\n", "\n")
    proto_out.write(json.dumps({"ok": ok, "text": text}) + "\n")
    proto_out.flush()
'''

RUNNABLE = {
    "py": "py", "python": "py", "python3": "py",
    "sh": "bash", "bash": "bash", "shell": "bash", "zsh": "zsh", "fish": "fish",
    "js": "js", "javascript": "js", "mjs": "js", "cjs": "js", "jsx": "js",
    "ts": "ts", "typescript": "ts", "tsx": "ts", "mts": "ts",
    "php": "php", "rb": "ruby", "ruby": "ruby", "lua": "lua", "perl": "perl", "pl": "perl",
}
TIMEOUT = 60
PROJECT_TIMEOUT = 300  # uv downloads packages the first time
LIMIT = 100_000
SCRIPT = re.compile(r"^# /// script\s*$.*?^# ///\s*$", re.M | re.S)  # PEP 723
# Colors even without a terminal; ProBook shows them. Width in characters for tables and frames.
COLOR = {"FORCE_COLOR": "1", "CLICOLOR_FORCE": "1", "TERM": "xterm-256color", "COLORTERM": "truecolor", "COLUMNS": "96", "PAGER": "cat"}
ANSI = re.compile(r"\x1b\[[0-9;?]*[a-zA-Z]")

# Runs a snippet as if it were in its file: the right __file__, the right line numbers.
LAUNCH = """import sys
path, line, *paths = sys.argv[1:]
code = compile("\\n" * (int(line) - 1) + sys.stdin.read(), path, "exec")
sys.argv, sys.path[:0] = [path], paths
try:
    exec(code, {"__name__": "__main__", "__file__": path})
except Exception as e:
    import traceback
    sys.stdout.flush()
    traceback.print_exception(e.with_traceback(e.__traceback__.tb_next))
    sys.exit(1)
"""


@dataclass
class Place:
    """Where a citation comes from: repository, file and first line."""
    root: Path
    file: Path
    line: int = 1
    source: str = ""  # the whole file, for its "# /// script" header


def _environment() -> dict:
    """Without the backend's environment, with the usual places for uv and bun."""
    env = dict(os.environ)
    env.pop("NO_COLOR", None)
    path = env.get("PATH", "").split(os.pathsep)
    if venv := env.pop("VIRTUAL_ENV", None):
        path = [p for p in path if Path(p).parent != Path(venv)]
    home = Path.home()
    env["PATH"] = os.pathsep.join([*path, str(home / ".local/bin"), str(home / ".bun/bin")])
    env["PYTHONIOENCODING"] = "utf-8"
    return {**env, **COLOR}


def _upwards(place: Place):
    folder = place.file.parent
    while True:
        yield folder
        if folder == place.root or place.root not in folder.parents:
            return
        folder = folder.parent


# Cited in [[Development/Execution]]
def _uv(place: Place | None, code: str, tmp: Path) -> tuple[list[str], str]:
    """Python with the project's packages, without creating files such as uv.lock there; plus a hint for missing ones."""
    head = SCRIPT.search(code) or SCRIPT.search(place.source if place else "")
    if head:
        script = tmp / "script.py"
        script.write_text(head[0] + "\n", encoding="utf-8")
        return ["uv", "run", "-q", "--no-project", "--with-requirements", str(script), "python"], "Add it to the dependencies in the script header."
    for folder in _upwards(place) if place else ():
        project = folder / "pyproject.toml"
        if (folder / "uv.lock").is_file():
            return ["uv", "run", "-q", "--frozen", "--project", str(folder), "python"], f"Add it with uv add in {folder}."
        for python in (folder / ".venv/bin/python", folder / ".venv/Scripts/python.exe"):
            if python.is_file():
                return [str(python)], f"Install it into {folder / '.venv'}."
        try:
            declared = "project" in tomllib.loads(project.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            declared = False
        if declared:
            return ["uv", "run", "-q", "--no-project", "--with-requirements", str(project), "python"], f"Add it to {project}."
        if (needs := folder / "requirements.txt").is_file():
            return ["uv", "run", "-q", "--no-project", "--with-requirements", str(needs), "python"], f"Add it to {needs}."
    return ["uv", "run", "-q", "--no-project", "python"], "List it in a requirements.txt next to the file."


# Cited in [[Development/Execution]]
def _kill(proc) -> None:
    """Also everything the command itself has started."""
    try:
        if os.name == "posix":
            os.killpg(proc.pid, signal.SIGKILL)
        else:
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    except OSError:
        pass


class Runner:
    """Python blocks share one long-lived process; everything else runs on its own."""

    def __init__(self):
        self._proc = None
        self._lines = None
        self._lock = threading.Lock()
        self._single = set()
        self._stopped = set()

    def reset(self):
        """Without the lock: has to be able to stop a block that hangs."""
        for proc in list(self._single):
            self._stopped.add(proc)
            _kill(proc)
        proc, self._proc = self._proc, None
        if proc:
            proc.kill()
            proc.wait()

    def _start(self, cwd, paths):
        proc = subprocess.Popen([sys.executable, "-u", "-B", "-c", KERNEL, *map(str, paths)], cwd=cwd,
                                env={k: v for k, v in os.environ.items() if k != "NO_COLOR"} | COLOR,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, encoding="utf-8")
        lines = queue.Queue()

        def read():
            for line in proc.stdout:
                lines.put(line)
            lines.put(None)

        threading.Thread(target=read, daemon=True).start()
        self._proc, self._lines = proc, lines

    # Cited in [[Development/Execution]]
    def run(self, lang: str, code: str, cwd, paths=(), timeout=None, place: Place | None = None) -> dict:
        """With `place` the snippet runs in the project of its file, otherwise in the notebook."""
        kind = RUNNABLE.get(lang.lower())
        if kind is None:
            return {"ok": False, "text": f"'{lang}' can't be run"}
        if kind != "py" or place or SCRIPT.search(code):
            return self._once(kind, code, place.file.parent if place else cwd, timeout, place)
        timeout = timeout or TIMEOUT
        with self._lock:
            if self._proc is None or self._proc.poll() is not None:
                self._start(cwd, paths)
            lines = self._lines
            try:
                self._proc.stdin.write(json.dumps(code) + "\n")
                self._proc.stdin.flush()
                line = lines.get(timeout=timeout)
            except queue.Empty:
                self.reset()
                return {"ok": False, "text": "Time limit reached, Python was restarted"}
            except (OSError, AttributeError):
                line = None
            if line is None:
                self.reset()
                return {"ok": False, "text": "Python was stopped"}
            return json.loads(line)

    def _once(self, kind, code, cwd, timeout, place) -> dict:
        env = _environment()
        hint = ""
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp, tempfile.TemporaryFile() as cap:
            if kind == "py":
                command, hint = _uv(place, code, Path(tmp))
                paths = [str(p) for f in _upwards(place) for p in (f, f / "src")] if place else []
                command += ["-u", "-B", "-c", LAUNCH, str(place.file) if place else "<block>", str(place.line if place else 1), *paths]
                code = textwrap.dedent(code)
            elif kind in ("js", "ts"):
                # --no-install: otherwise bun downloads every imported package without asking.
                command = ["bun", "run", "--no-install", "-"]
                if not shutil.which("bun", path=env["PATH"]):
                    if kind == "ts":
                        return {"ok": False, "text": "bun is not installed (https://bun.sh)"}
                    command = ["node", "-"]
            elif kind == "php":
                command = ["php"]
                autoload = next((f / "vendor/autoload.php" for f in _upwards(place) if (f / "vendor/autoload.php").is_file()), None) if place else None
                if autoload:
                    command += ["-d", f"auto_prepend_file={autoload}"]
                if "<?" not in code:
                    code = "<?php\n" + code
            elif kind in ("bash", "zsh", "fish"):
                command, code = [kind, "-c", code], ""
            else:
                command = [kind, "-"]
            exe = shutil.which(command[0], path=env["PATH"])
            if not exe:
                return {"ok": False, "text": f"{command[0]} is not installed"}
            source = Path(tmp) / "stdin"
            source.write_text(code, encoding="utf-8")
            limit = timeout or (PROJECT_TIMEOUT if kind == "py" else TIMEOUT)
            with source.open("rb") as stdin:
                try:
                    proc = subprocess.Popen([exe, *command[1:]], cwd=cwd, env=env, stdin=stdin, stdout=cap,
                                            stderr=cap, start_new_session=True)
                except OSError as e:
                    return {"ok": False, "text": f"{command[0]} didn't start: {e}"}
                self._single.add(proc)
                try:
                    status = proc.wait(limit)
                except subprocess.TimeoutExpired:
                    status = None
                finally:
                    _kill(proc)  # background processes of the snippet too
                    proc.wait()
                    self._single.discard(proc)
                    stopped = proc in self._stopped
                    self._stopped.discard(proc)
            cap.seek(0)
            text = cap.read(LIMIT).decode(errors="replace").replace("\r\n", "\n")
        if status is None:
            text += f"\nTime limit reached ({limit:g} s)"
        elif stopped or status == -9:
            text += "\nStopped"
        elif status and (missing := re.search(r"ModuleNotFoundError: No module named '([\w.]+)'", ANSI.sub("", text))):
            text += f"\n'{missing[1].split('.')[0]}' isn't among the packages of this code. {hint}"
        return {"ok": status == 0, "text": text.lstrip("\n")}
