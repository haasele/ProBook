---
name: probook
description: Work with this project's ProBook notebook, Markdown notes in .probook/ that quote code live by reference. Use when a repository has a .probook folder and you are about to change code that notes may describe, when documenting code or decisions, when the user mentions ProBook, notes or citations like ![[repo:path::Symbol]], or after a refactoring to find notes that no longer match.
---

# ProBook

A ProBook notebook lives in `.probook/` inside the project. Notes are plain Markdown in `.probook/notes/`. They never contain copies of code; they cite it, and readers always see the current version:

    ![[shop:src/cart.py::Cart.total]]     a symbol
    ![[shop:src/cart.py#L3-L9]]           lines
    ![[shop:src/cart.py]]                 the whole file
    ![[shop:src/cart.py::Cart.total@v1.0]]  pinned to a tag or commit

A citation stands alone on its line. `shop` is the repository's name. `[[Other note]]` links to a note.

## When you change code

1. Before: `probook refs src/cart.py::Cart.total` lists the notes that cite it. Read them with `probook read NOTE`; they often explain why the code is the way it is.
2. After: `probook check` lists citations that are broken (renamed, moved, deleted), whose code changed, or that nobody reviewed yet. It compares only the cited lines: after changing a constant or helper, also read the notes of the code that uses it.
3. For each one, compare the prose with the new code. Correct the note if it is wrong, then run `probook review NOTE`. Do not mark a note as reviewed without comparing.

Skip this when `refs` finds nothing. Don't write notes nobody asked for.

## When you write notes

- Get citations from `probook cite PATH::Symbol`. It fails if the target doesn't exist and names similar symbols, so you never guess. `probook symbols PATH` lists what can be cited.
- Prefer symbols over line numbers: they survive edits above them.
- Explain what the code cannot say: reasons, constraints, how parts fit together. Leave the code itself to the citation.

## Commands

| | |
|---|---|
| `probook status` | notes and repositories |
| `probook search TEXT` | notes and code |
| `probook read NOTE` | the note and the code it cites |
| `probook refs TARGET` | notes that cite a file or symbol |
| `probook cite TARGET` | a checked citation |
| `probook check [NOTE]` | broken, changed and unreviewed citations; exit status 1 if there are any |
| `probook write NOTE < file` | a new note |
| `probook append NOTE TEXT`, `probook edit NOTE OLD NEW` | change a note |
| `probook rename NOTE NEW` | rename, links follow |

`--json` gives structured output. Targets are relative to the current folder. If the MCP server `probook` is connected, its tools do the same (`find_notes` is `refs`).

## The user may be in the same note

ProBook shows your changes at once and merges them with what the user types. So make small edits with `edit` or `append`. Replacing a whole note needs the `version` from `probook read NOTE --json`. If a command reports a conflict, tell the user which note holds the other version.

Leave `.probook/.notebook/` and lines like `# Cited in [[Note]]` in source files alone; ProBook manages them. Don't run code from notes unless the user asks.
