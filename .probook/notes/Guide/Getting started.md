# Getting started

## Install

You need Rust, [uv](https://docs.astral.sh/uv/) and Git with `user.name` and `user.email` set. For JavaScript and TypeScript you also need [bun](https://bun.sh).

```text
cargo install --path crates/app
```

This puts `probook` into `~/.cargo/bin`. uv fetches Python and all packages on the first start, so you need to be online once.

> [!warning] Keep the source folder
> The backend runs from the folder you installed from. If you move or delete it, ProBook no longer starts.

## Your first notebook

```text
cd MyProject
probook .
```

ProBook creates the folder `.probook/` and opens the window. You can cite your project right away.

| You start in | What happens |
|---|---|
| a folder with a Git repository | The notebook lives in `.probook/` and travels with the repository |
| a folder without Git | The folder also becomes a Git repository |
| a subfolder of a repository | The notebook lives in the subfolder and cites the whole repository |

To create it without opening a window: `probook init`.

## In five minutes

- [ ] Unfold a file under **Code** on the left
- [ ] Click a function: its citation lands in the open note
- [ ] Write below it *why* the code is the way it is
- [ ] Go through the views with `Ctrl+E`
- [ ] Press `Shift` twice and search everywhere

You don't have to save, notes save themselves. Continue with [[Writing notes]].
