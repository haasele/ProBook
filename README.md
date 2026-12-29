# ProBook

A Markdown notebook that cites code from your repositories live.
Rust interface (egui, native) + Python backend, connected over stdin/stdout.

## Documentation

The full documentation is a ProBook notebook itself, in `.probook/`. It has two parts: **Guide** (using ProBook) and **Development** (structure, extending, decisions):

    probook .        # in the window
    probook cli      # in the terminal

Without ProBook these are plain Markdown files. Begin with [Start](.probook/notes/Start.md).

## Getting started

Download a package from [Releases](https://github.com/haasele/ProBook/releases): `.msi` or portable `.zip` for Windows, `.dmg` for macOS,
`.deb`, `.rpm` or `.AppImage` for Linux. You need git (with `user.name`/`user.email`). uv is included; it fetches Python and
packages on the first start (you need to be online once). The packages are not signed, so macOS and Windows warn at first.

From the source you need Rust, [uv](https://docs.astral.sh/uv/) and git:

    cargo install --path crates/app     # puts `probook` into ~/.cargo/bin
    cd MyProject && probook .

Keep the source folder afterwards: the backend runs from it with `uv run`, at the versions fixed in `backend/uv.lock`.
How packages and releases are made: [packaging/README.md](packaging/README.md).

Tests:

    uv run --project backend pytest backend

A package for plugins or your own code blocks:

    uv add --project backend pandas

## Command line

| Command | |
|---|---|
| `probook` | Window with the last notebook |
| `probook .` / `probook FOLDER [NOTE]` | Window for exactly this folder; a missing notebook is created. `--wait` keeps the terminal until the window is closed |
| `probook init [FOLDER]` (also `create`) | Creates `.probook/`, and a repository too if there is no Git |
| `probook cli [FOLDER]` | The same notebook as a terminal interface |
| `status`, `notes`, `read`, `search`, `symbols` | Read |
| `probook refs PATH::Symbol` | Notes that cite this place |
| `probook cite PATH::Symbol` | A checked citation with its code |
| `probook check` | Citations that are broken, changed or not reviewed yet; status 1 if there are any (also for CI) |
| `write`, `append`, `edit`, `rename`, `delete`, `review` | Change notes |

All commands find the notebook from the current folder upwards, `-n FOLDER` picks another one, `--json` prints JSON. A notebook in a subfolder of a repository cites the whole repository.

**Terminal interface:** tree of notes and code, tabs, the views Reading/Split/Source (Ctrl+E), search (Ctrl+P), source control (Ctrl+G), running code, comments, themes and a shell (F9). F1 shows all commands. SQLite files open as tables, read only, here and in the window. Only the window has: live preview, language servers, pictures/PDF/media, PDF export, bundles and managing plugins.

| Shortcut | |
|---|---|
| Alt+V / Alt+S | Tile to the right / below |
| Alt+arrows | To the tile in this direction, at the far left to the sidebar |
| Alt+Shift+arrows | Move the tab into the next tile, at the edge into a new one |
| Alt+Plus / Alt+Minus | Larger / smaller tile |
| Alt+H | Show and hide a cheat sheet with all shortcuts |
| Alt+Page up / down | Previous / next tab |
| Alt+E, P, W, G, B, T, Q | View, search, close, source control, sidebar, shell, quit |

With the mouse you can drag tabs into other tiles or to their edges, and move the lines between them.

- **Neovim** is the editor if it is installed and `$VISUAL`/`$EDITOR` names it or `~/.config/nvim` exists; change this in Settings. It loads your own configuration; without a color scheme of its own it gets colors, line numbers and status line from ProBook. `:w` saves through ProBook (simultaneous changes are merged), `:q` closes the tab. While Neovim has the focus, all Ctrl keys belong to it.
- **Headings** have real sizes and font styles in Ghostty and kitty (as pictures in text cells, in the window's interface font). In other terminals, and in tmux and zellij, they are bold.
- **Markdown files from the code** have the same views as notes, in the window too. They are only saved when you ask for it.

## AI agents

    probook agents            # skill and MCP server for this project (.claude/skills, .mcp.json)
    probook agents --user     # skill for all your projects
    probook mcp               # MCP server over stdin/stdout, for any other client

- Before a change, `refs` lists the notes about a place; afterwards `check` shows what no longer fits.
- Open documents follow the disk. If a person and an agent write at the same time, ProBook merges both; if they change the same lines, the other version goes into the note “… conflict”. Source files are then only replaced after you save once more.
- An agent only replaces whole notes with the version it has read. The MCP server deletes nothing and runs no code.

## Structure of a notebook

    notes/            Markdown notes
    repositories/     applications as Git submodules
    bundles/          frozen versions (tag bundle/<name>)
    .notebook/        what ProBook remembers: reviewed citations and its comments in the code

A notebook always belongs to a Git repository:

- You choose a folder with a Git repository: the notebook is in `<repo>/.probook` and travels with the repository (Sync only commits `.probook`). The repository itself can be cited right away.
- Any other folder: a local notebook with its own repository, by default `~/.local/share/probook/default`.

`.notebook/` used to be called `.zitatbuch/`. ProBook renames it when it opens an older notebook.

## Citations

    ![[shop:prices.py::Class.method]]       symbol, always the current version
    ![[shop:prices.py::discount@v1.0]]      fixed to a tag/commit
    ![[shop:prices.py#L3-L9]]               lines

Symbols: Python, Rust, JS/TS, Go, Java, C/C++, PHP. Other files: whole or by lines.

You can run citations and code blocks in the note: the play button on the card, a right-click on a citation, or Ctrl+Enter in the block. The output appears below.

- Languages: Python (`uv`), JavaScript/TypeScript (`bun`), PHP, shell, Ruby, Lua, Perl.
- **Citations** run in the project of their file: Python with `uv.lock`, `.venv`, `pyproject.toml` or `requirements.txt`, PHP with `vendor/autoload.php`, bun with the installed `node_modules`. ProBook neither creates a `uv.lock` there nor installs missing packages without asking.
- **Python blocks** share variables. With a `# /// script` header (PEP 723) a block runs on its own and with the packages named there.

## Notes

- Views: live preview, source, split, reading (Ctrl+E switches). GitHub Markdown with callouts (`> [!info]`), task lists, tables, pictures and code blocks. The live preview shows tables and pictures until the cursor is in their line.
- `![[` completes repositories, files and symbols, `[[` completes notes. In a code file, right-click → “Copy citation” puts the citation of the selection on the clipboard.
- Ctrl+click opens `[[Note]]`, citations (jumps to the file) and web links.
- Notes save themselves. The file name follows the first line, without spaces and special characters (“My new File” becomes `MynewFile.md`); the explorer shows the line itself. Names given by hand stay.
- When you rename or move a note, `[[links]]` in other notes follow.
- Deleting moves to the trash (`gio trash`).
- Right-click on a page: formatting, inserting, bundle, *Render page…* (PDF in the current theme through Chromium/Chrome, otherwise HTML; saved in `~/.cache/probook/render`).

| Action | Shortcut |
|---|---|
| Open a note or file | Ctrl+O, Ctrl+P |
| Search everywhere | Shift twice |
| New note, new tab, close tab | Ctrl+N, Ctrl+T, Ctrl+W |
| Save all | Ctrl+S |
| Rename note | F2 |

## Explorer, tabs, panes

- Folders have a note of their own (`Folder/Folder.md`): clicking the name opens it, the arrow only unfolds.
- Dragging moves notes and folders. The right-click menu offers renaming, copying, paths, icons (Lucide, ISC) and more. Drag the edge of the sidebar to make it wider.
- The sidebar shows notes and code below each other. Both parts fold, and the line between them divides the space.
- The repository tree shows language, Git status (M/U/A/D) and branch.
- Tabs can be dragged to other tab bars or to the edge of a pane (panes side by side and below each other), pinned and moved into windows of their own.

## Git and terminal

- *Source control*: notebook and repositories on one level, branches, fetch/pull/push, staging, commit (Ctrl+Enter), diff and history as a graph.
- Git blame after the current line, can be turned off in the settings.
- Terminal with several sessions and a shell of your choice.

## Appearance

Themes with matching code colors, a free accent color, any installed font for interface and code, zoom and line height. *Glass* is transparent; the blur depends on the compositor.

## Code editor and media

The code editor also has search (Ctrl+F), comment (Ctrl+/), duplicate line (Ctrl+D) and move line (Alt+↑/↓).

It speaks the Language Server Protocol. Definitions, types, references and renames come from the language server, not from a text search.

| Action | Shortcut |
|---|---|
| Definition / implementations | F12 or Ctrl+click / Ctrl+F12 |
| Declaration, type definition | context menu, command palette |
| Peek definition / references | Alt+F12 / Shift+F12 |
| All references (list at the bottom) | Shift+Alt+F12 |
| Call hierarchy | Shift+Alt+H |
| Rename in the project / all occurrences in the file | F2 / Ctrl+F2 |
| Format | Ctrl+Shift+I |
| Show type and docs | hover or Alt+Enter |
| Next problem / list | F8 / Ctrl+Shift+M |
| Command palette | Ctrl+Shift+P |

There is also completion with automatic imports, parameter help, quick fixes and refactorings. The context menu lists all commands with their shortcuts; what a server doesn't offer is greyed out there (only gopls and clangd have a type hierarchy, for example).

- **Trust:** a language server may run code from the repository (such as build scripts). So it only starts once you trust the repository in the banner above the code. To take that back: Settings → Language servers.
- **Installation:** servers in your `PATH` are used. ProBook downloads basedpyright, Ruff (Python) and vtsls (JavaScript, TypeScript) by itself on the first start; this needs `uv` (Python) and `bun` (JavaScript, TypeScript). It installs all others only when you click, shows the commands first and puts everything into `~/.local/share/probook/servers`. For some servers there is only a hint on how to install them.
- **Changes across several files** (rename, refactoring) are shown before writing if they affect files that aren't open, and they can be undone. ProBook refuses changes outside the repositories, and refactorings that create or delete files themselves.
- **File menu in the tree:** run, run tests, terminal, compare, changes, history, copy paths and remote URL, new file, rename (imports follow if the server can do that), delete to the trash (`gio trash`).
- **Files that aren't text:** pictures and SVG are shown, PDFs through `pdftoppm` (Poppler). Audio and video play in the tab, which needs `ffmpeg`, `ffprobe` and `ffplay`; otherwise the default program opens them.
- **End-to-end tests** with real servers: `XDG_CONFIG_HOME=$(mktemp -d) PROBOOK_E2E=1 cargo test -- --ignored --test-threads=1`. They need basedpyright, Ruff, vtsls, gopls, rust-analyzer, clangd and ffmpeg.

## Comments above cited code

Optional for each notebook (the button next to “Code” in the sidebar, or Settings → This notebook): the source code then says above every cited part which notes mention it, in the comment style of the language.

    # Cited in [[Home/Prices]], [[Discounts]]
    def discount(x): ...

- Ctrl+click on a link opens the note.
- The comments follow new, deleted and renamed notes. Turning this off removes them again. Comments that ProBook didn't write stay untouched.
- A new line moves the code below it: citations by line (`#L3-L9`) are adjusted in the notes. The comments don't count as code in the preview and for the “changed” hint.
- No comment is written for fixed citations (`@v1.0`), in JSON and unknown file types, where it would become part of a string, macro or JSX text, and for citations by line in languages without a syntax tree (such as shell, SQL, CSS). Files with unsaved changes wait until they are saved.
- The comments are normal changes in the application's repository and show up in Git there.

## Extending

Python files in `~/.config/probook/plugins/`:

    from probook.api import command

    @command("mine.command")
    def my_command(app):
        return {"message": "hello"}

For a button of its own, a new command also needs a line in the Rust client.
A new language for citations: one entry in `symbols.py` and `uv add --project backend tree-sitter-<language>`.

## Security

- No network port; no shell for Git calls; Git hooks are turned off.
- Code only runs after you confirm, but **without a sandbox** and with your permissions.
- Don't open other people's notebooks as a ZIP: their `.git/config` can contain commands.
- Our own Rust code has no `unsafe`; dependencies (graphics, tree-sitter in C) use it.

## Not included yet

Android, resolving conflicts in the app.
