# Notebook and files

## Structure

```text
.probook/
  notes/            Markdown, folders allowed
  repositories/     more repositories as Git submodules
  bundles/          frozen versions
  .notebook/        reviewed.json: last reviewed version of each citation
                    cited.json: comments that ProBook wrote into the code
```

`.notebook` is also what marks a notebook. It belongs in the repository so that everyone sees the same review state.

Older notebooks have `.zitatbuch` instead. `Vault` renames it when it opens them:

![[probook:backend/probook/vault.py::_move_old_state]]

> [!warning] Close old versions first
> A window from before the renaming doesn't know the new folder. If it stays open, it writes its comments into the code a second time.

## Where is the notebook?

![[probook:backend/probook/vault.py::locate]]

> [!warning] This exists twice
> `config.rs` has the same rule in Rust, because the window needs to know paths before the backend answers. If you change one, change both.

![[probook:crates/app/src/config.rs::locate]]

## Never half a file

Every text is first written next to the file and then renamed. A crash leaves either the old or the new version.

![[probook:backend/probook/vault.py::write_atomic]]

## Renaming

Afterwards, `Vault._relink` updates links in all notes and takes the review state of the citations along. It resolves links without a folder the way the window does: the first note with that name wins.

## Outside the notebook

| Path | Contents |
|---|---|
| `~/.config/probook/config.json` | settings, shared by window and terminal |
| `~/.config/probook/cli.json` | terminal only, such as the editor |
| `~/.config/probook/plugins` | plugins |
| `~/.local/share/probook/servers` | language servers |
| `~/.cache/probook/render` | generated PDFs |

`cli.json` is separate because the window always rewrites `config.json` completely, and unknown entries would be lost.
