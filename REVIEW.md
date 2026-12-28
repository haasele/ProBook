# Review, 2026-12-27

Severity: **high** = loses data or a feature doesn't work, **mid** = misleading or clearly wrong, **low** = polish or upkeep.

## Code quality

| # | Severity | Problem | Where | Status |
|---|---|---|---|---|
| C1 | high | Renaming a note leaves `[[links]]` to it broken; clicking one creates an empty note. The title-based rename does this on its own while typing. | `vault.py` `rename_note`, `rename_folder` | fixed |
| C2 | high | Deleting a note or folder is permanent, while repository files go to the trash. The dialog promises "Git history keeps earlier versions", which is false for anything not committed. | `vault.py`, `views.rs` | fixed |
| C3 | high | Python auto-import suggestions hang: basedpyright doesn't fully work on bun. | `lsp/servers.rs` | fixed |
| C4 | mid | Closing the window waits without limit for the backend, e.g. during a slow `git push`. | `backend.rs` `Drop` | fixed |
| C5 | mid | The interface is English, but backend messages, the welcome note and bundle texts are German. | `backend/` | fixed |
| C6 | mid | Renaming a note forgets which citations were marked as reviewed. | `vault.py` | fixed |
| C7 | mid | Any backend error is taken as the answer of an open citation history, which then shows "No versions found". | `app.rs` `receive` | fixed |
| C8 | low | `code_editor` (353 lines) and `dialogs` (306) do several unrelated jobs. | `workspace.rs`, `views.rs` | fixed |
| C9 | low | The code-fence rule is written twice; standard modules are imported inside functions; needless clones. | `doc.py`, `api.py`, several | fixed |
| C10 | low | README describes removed things ("Open in Zed") and lists finished features as missing. | `README.md` | fixed |

## UI and UX

| # | Severity | Problem | Where | Status |
|---|---|---|---|---|
| U1 | high | Reading view: bold text and links look like plain text (a global text colour overrides both). | `theme.rs`, `preview` | partly: links fixed, bold is only darker |
| U2 | high | Reading view: callouts with a title appear as raw `[!warning] Title`; live preview shows them correctly. | `preview` | fixed |
| U3 | mid | A message that is repeated isn't shown again, e.g. the second "Saved". | `toast_layer` | fixed |
| U4 | mid | "Saved" appears before anything is written, and also when writing fails. | `shortcuts` | fixed |
| U5 | mid | "Go to file" only finds notes and is called "Open note" in two other places. | `dialogs` | fixed |
| U6 | mid | The caret below a citation card is as tall as the card. | `live.rs` | fixed |
| U7 | mid | Reading view: an empty checkbox is invisible in light themes. | `preview` | fixed |
| U8 | mid | The Git badge counts a new folder as one change, the Git page counts its files (3 and 7 for the same state). | `git.py` `changes` | fixed |
| U9 | low | Settings uses tiny checkboxes; everything else is Material 3. | `settings.rs` | fixed |
| U10 | low | Language servers are listed with centred names and don't line up with the rest. | `settings.rs` | fixed |
| U11 | low | The Settings button doesn't show that it is active; Git and Terminal do. | `explorer.rs` | fixed |
| U12 | low | One-line citations say "Lines 16–16". | three places | fixed |
| U13 | low | "Commit 0" is disabled without saying why. | `gitpage.rs` | fixed |
| U14 | low | A new note is a blank page without a hint. | `workspace.rs` | fixed |
| U15 | low | The find bar's text sits above the line of its buttons. | `workspace.rs` | fixed |
| U17 | low | The theme picker says "Light / Light". | `settings.rs` | fixed |
| U16 | low | The page is titled "Source control", its tab and button "Git". | `app.rs`, `explorer.rs` | fixed |

## Left as it is

- `git_left` (265 lines), `settings_page` (219), `group_ui`, `preview` and the note editor are still long. They each do one thing in sequence; splitting them brings little.
- `code_editor` is shorter (find bar and citation menu are separate), but still the longest function.
- Bold in the reading view is darker than normal text but not heavier: the Markdown library can't use a second font weight. Live preview shows real bold.
- Closing a tab or the window saves changed code files without asking. That is a decision about behaviour, not a bug.
- Text typed in the few milliseconds while a rename is running can bring an old link back into that one note.
- After more than 3 seconds of waiting, the window closes and the backend finishes its running command alone.
- Language servers for Java, C#, Lua, Ruby, Kotlin, Swift, Dart and Zig were never tested here.
