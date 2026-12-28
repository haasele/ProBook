# Language servers

The code in `crates/app/src/lsp` speaks the Language Server Protocol.

| File | Purpose |
|---|---|
| `rpc.rs` | start the process, read and write messages |
| `servers.rs` | which servers exist and how to install them |
| `mod.rs` | state, requests, answers |
| `complete.rs` | completion and parameter help |
| `edit.rs` | changes across several files |
| `text.rs` | convert positions, snippets, URIs |
| `ui.rs` | everything you see of it |

## Starting

A server only starts for visible files in a repository that the person trusts:

![[probook:crates/app/src/lsp/mod.rs::Gui.lsp_start]]

## Positions

The protocol counts columns in UTF-16, egui in characters. An emoji counts two there and one here. That is why all conversions are in `text.rs`:

![[probook:crates/app/src/lsp/text.rs::to_lsp]]

## A new server

One entry in `SERVERS` is enough.

![[probook:crates/app/src/lsp/servers.rs::Server]]

- `markers` are files that identify the project, such as `Cargo.toml`. The nearest folder with one becomes the root.
- `install` holds commands that ProBook shows beforehand. It fetches packages from the npm registry with bun and without their install scripts.
- Only these are installed without asking:

![[probook:crates/app/src/lsp/servers.rs::PREINSTALLED]]

> [!danger] Security boundary
> ProBook refuses changes outside the repositories, and refactorings that create or delete files themselves. This check in `edit.rs` must not be bypassed.
