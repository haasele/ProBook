# Code editor

You open and edit code files right in ProBook. Definitions, types and renames come from the language server, not from a text search.

> [!info] Trust comes first
> A language server may run code from the repository, such as build scripts. So it only starts once you trust the repository in the banner above the code.

## Jump and look up

| Action | Shortcut |
|---|---|
| Definition | `F12` or `Ctrl+click` |
| Implementations | `Ctrl+F12` |
| Peek definition | `Alt+F12` |
| Peek references | `Shift+F12` |
| All references as a list | `Shift+Alt+F12` |
| Call hierarchy | `Shift+Alt+H` |
| Type and docs | hover, or `Alt+Enter` |
| Next problem | `F8` |

## Change

| Action | Shortcut |
|---|---|
| Rename in the whole project | `F2` |
| All occurrences in the file | `Ctrl+F2` |
| Format | `Ctrl+Shift+I` |
| Comment | `Ctrl+/` |
| Duplicate line | `Ctrl+D` |
| Move line | `Alt+↑` and `Alt+↓` |
| Command palette | `Ctrl+Shift+P` |

There is also completion with automatic imports, parameter help and quick fixes. If a change affects files that aren't open, ProBook shows them first.

## Which languages?

- **From the start:** Python (basedpyright and Ruff), JavaScript and TypeScript (vtsls)
- **Installed with a click:** Rust, Go, Java, C#, PHP, shell, JSON, CSS, HTML, YAML, Dockerfile and Lua
- **Install them yourself:** C and C++, Ruby, Kotlin, Swift, Dart and Zig

ProBook also uses servers that are already in your `PATH`. You can see their state in *Settings → Language servers*.

## SQLite databases

A SQLite file opens as a table, whatever its extension. Choose a table or view at the top; the arrows go to the next 200 rows. In the terminal interface `N` and `P` do that. ProBook only reads: it changes neither the file nor its folder. You cannot run your own queries. **Read again** fetches new data, for example while your app is running.

## Pictures, PDF and media

Pictures and SVG open in a tab. PDF needs Poppler, audio and video need FFmpeg. If one of them is missing, the default program opens the file.
