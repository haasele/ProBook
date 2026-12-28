# Protocol

Window and backend exchange JSON, one message per line, over stdin and stdout. There is no network port.

```json
{"id": 7, "method": "note.read", "params": {"name": "Start"}}
{"id": 7, "result": {"name": "Start", "text": "# ProBook …"}}
{"id": 8, "error": "no notebook is open"}
```

## Order

Commands that read run in parallel, commands that write run one after another. So a `git.commit` after a `note.write` always sees the saved text.

![[probook:backend/probook/__main__.py::main]]

Two commands skip the queue: `open`, because nothing else works without a notebook, and `run.reset`, because stopping must never wait.

The line with `os.dup2` protects the protocol: a `print()` in a plugin goes to stderr instead of between the JSON lines.

## Registering commands

![[probook:backend/probook/api.py::command]]

> [!warning] `locked=False` only for commands that read
> These commands run at the same time as all others. If they write, data gets lost.

All existing commands, straight from the code:

```python
import sys
sys.path.insert(0, "../backend")
from probook.api import COMMANDS, UNLOCKED
for name in sorted(COMMANDS):
    print(f"{name:24}", "in parallel" if name in UNLOCKED else "one by one")
```

## On the Rust side

`Gui.send` remembers for every `id` what it was about (`Request`). `Gui.receive` matches the answer to it.

![[probook:crates/app/src/backend.rs::Backend.send]]

On closing, the window waits three seconds at most. A long `git push` then finishes on its own.
