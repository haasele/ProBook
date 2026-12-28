"""Settings that the window keeps in config.json: theme, recent notebooks, comments."""
import json
import os
from pathlib import Path

from .vault import write_atomic


def path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or os.environ.get("APPDATA") or "~/.config"
    return Path(base).expanduser() / "probook" / "config.json"


def cli_path() -> Path:
    """What only concerns the terminal interface; the window always rewrites config.json completely."""
    return path().with_name("cli.json")


def load(file: Path | None = None) -> dict:
    try:
        data = json.loads((file or path()).read_text("utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def update(change, file: Path | None = None) -> None:
    """`change` edits the freshly read state; everything else stays as the window wrote it."""
    data = load(file)
    change(data)
    write_atomic(file or path(), json.dumps(data, ensure_ascii=False))


def last_notebook() -> Path | None:
    vault = load().get("vault")
    return Path(vault) if isinstance(vault, str) and Path(vault).is_dir() else None
