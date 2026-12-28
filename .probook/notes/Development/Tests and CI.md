# Tests and CI

| What | Command |
|---|---|
| Backend, CLI, MCP, TUI | `uv run --project backend pytest backend` |
| Rust | `cargo test` |
| Lints | `cargo clippy --all-targets` |
| Window with real servers | see below |
| These docs | `probook check` |

## Backend

The tests create real repositories in temporary folders and use Git, uv and Neovim without mocks. If Neovim is missing, its tests are skipped.

The terminal interface runs without a terminal and with simulated keys:

![[probook:backend/tests/test_tui.py::test_markdown_files]]

> [!tip] Test with the mouse too
> For a long time “Run” only reacted to the `R` key, because no test had clicked it. Whatever can be clicked gets a test with `pilot.click`.

## The window from end to end

These tests draw the real window without a screen and talk to the real backend and real language servers:

```text
XDG_CONFIG_HOME=$(mktemp -d) PROBOOK_E2E=1 cargo test -- --ignored --test-threads=1
```

They need basedpyright, Ruff, vtsls, gopls, rust-analyzer, clangd and ffmpeg. The separate `XDG_CONFIG_HOME` protects your settings.

## CI

![[probook:.github/workflows/ci.yml]]

The end-to-end tests and Clippy don't run there yet.
