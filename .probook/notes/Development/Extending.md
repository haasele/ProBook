# Extending

## A backend command

One function with `@command` in `api.py` is enough:

![[probook:backend/probook/api.py::note_copy]]

`message` appears in the window as a short notice. A button for it also needs a call to `Gui.send` in Rust.

- [ ] The command writes nothing? Then use `locked=False`.
- [ ] Only resolve paths with `vault._file` or `_entry`, never put them together yourself.
- [ ] Write texts with `write_atomic` or `save_note`.

## A plugin

The same without changing the project: a Python file in `~/.config/probook/plugins/`.

```text
from probook.api import command

@command("mine.count", locked=False)
def count(app):
    return {"message": f"{len(app.vault.notes())} notes"}
```

![[probook:backend/probook/api.py::load_plugins]]

A faulty plugin is reported and skipped.

## A language for citations

1. `uv add --project backend tree-sitter-<language>`
2. One line in `GRAMMARS`, in the file `symbols.py`:

![[probook:backend/probook/symbols.py#L12-L29]]

3. If definitions have other names in the syntax tree than so far, extend `DEFINITIONS`.
4. Check with `probook symbols FILE`.

## A language to run

An entry in `RUNNABLE` in `run.py`. If the program reads code from stdin (`program -`), that is all.

## A theme

A palette in `theme.rs`, the name at the end of `THEMES`, and the same line in `themes.py`. Always add at the end: only the number is saved.

## A CLI command

1. A method in `Notebook`, its output in `agent.show`
2. `add(...)` and a case in `cli.py`
3. The name in `COMMANDS` in `cli.rs`; a test compares both lists
4. For agents, also a `tool(...)` in `mcp.py`

## A language server

See [[Language servers]].
