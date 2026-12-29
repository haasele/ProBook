# Resolving citations

A line of text becomes code in three steps: take it apart, read the file, find the part.

## Taking it apart

![[probook:backend/probook/cite.py::Cite.parse]]

The exception for `@` is needed because folders such as `@types/` are not a revision.

## Reading

Without a revision, the file counts as it is on disk right now, even without a commit. With a revision, its content comes from Git.

![[probook:backend/probook/cite.py::Cite.resolve]]

## Finding the part

![[probook:backend/probook/cite.py::Cite.extract]]

- The hash is made after line endings are unified. So the same review state holds on Windows and Linux.
- Lines that ProBook inserted itself (`MARK`) don't count. Otherwise every new comment would report the citation as changed.

## Symbols

Symbols come from the tree-sitter syntax tree. `DEFINITIONS` names the kinds of nodes that count, and nested names are joined with dots.

![[probook:backend/probook/symbols.py::symbols]]

If a name occurs again, `_distinct` gives it an addition such as `.setter` or `(2)`, so that every symbol can be cited. The first one keeps the plain name, therefore older citations stay valid.

Rust attributes, Python decorators and `export` are part of the citation. For Markdown, TOML, JSON, YAML and CSS, `_fallback` has simple rules without a syntax tree.

## Changed or not

`reviewed.json` maps every pair of note and citation to the hash that was last reviewed. If today's hash differs, the citation has changed. Without an entry it is unreviewed.

![[probook:backend/probook/api.py::remember]]

`render` never writes. Otherwise opening a note would hide a change that happened before.

The hash covers only the cited lines. Following constants and calls would need a real type analysis for every language and would report many changes that don't matter to the text. So the guide says to cite such places as well.

The history uses the same `extract` for every commit and leaves out identical parts:

![[probook:backend/probook/cite.py::Cite.history]]
