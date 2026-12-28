# Architecture

Two programs: a Rust program draws the window. A Python backend knows about notes, citations, Git and running code.

```text
   Window (Rust, egui)                  Terminal, script, agent
          |                                       |
   backend.rs                             cli.rs hands over to cli.py
          |                                       |
          |                          tui.py    agent.py    mcp.py
          |  JSON lines                  \        |        /
          v                               \       v       /
   __main__.py  ------------------------>  api.py (commands)
                                                  |
                     vault.py   cite.py   git.py   run.py   comments.py
                                                  |
                                       .probook/ and repositories
```

Everything that changes notes in the end goes through the same functions in `vault.py`. That is why window, terminal and agent can work at the same time.

## Who decides what starts

The Rust program only opens windows. Every other call goes to Python unchanged:

![[probook:crates/app/src/cli.rs::backend]]

On Unix, `exec` replaces the process. Signals, terminal and exit status arrive without ProBook having to pass them on.

## What is where

| Folder | Contents |
|---|---|
| `crates/app/src` | window |
| `crates/app/src/lsp` | [[Language servers]] |
| `backend/probook` | backend, CLI, TUI and MCP |
| `backend/probook/skill` | the skill for agents |
| `backend/tests` | tests of the backend |
| `examples` | examples that the guide cites |

> [!info] An older name
> Up to version 0.1, the folder `.notebook` in a notebook was called `.zitatbuch`, German for “book of quotations”. ProBook renames it when it opens such a notebook, see [[Notebook and files]].
