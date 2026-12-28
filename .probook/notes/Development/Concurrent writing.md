# Concurrent writing

Window, terminal and agents are separate processes and may change the same note. Nobody should lose text.

## The rule

Whoever saves sends two texts: the new one and the version it started from (`base`). If there is something else on disk by now, Git merges all three.

![[probook:backend/probook/vault.py::merge]]

![[probook:backend/probook/vault.py::Vault.save_note]]

| Situation | Result |
|---|---|
| nothing changed on disk | just write |
| different lines changed | merged text, the window takes it over |
| the same lines changed | your own text stays, the other one is in “… conflict” |

For source files (`Vault.save_file`) the last case is different: the file stays untouched, and you are asked. Otherwise a second file with almost the same name would become part of the build.

## The lock

Nobody may get in between reading and replacing:

![[probook:backend/probook/vault.py::file_lock]]

The lock file is in the temporary folder, not in the notebook, so it never ends up in Git.

> [!warning] Windows
> `fcntl` doesn't exist there, so there is no lock either. Replacing files atomically still works.

## Open tabs follow the disk

Once a second, the window compares time and size of the open files. Only tabs without unsaved changes take over the new text:

![[probook:crates/app/src/app.rs::Gui.watch_disk]]

`Gui.adopt` applies the new text line by line, so the cursor stays in its line. The terminal interface does the same with `Document.follow_disk`.

## Agents

An agent only replaces whole notes with the `version` it has read. This keeps an old version in its context from overwriting new paragraphs.

![[probook:backend/probook/agent.py::Notebook.write]]
