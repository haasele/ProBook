# Window

The window uses [egui](https://github.com/emilk/egui). It is described anew in every frame, and only `Gui` holds state of its own.

## Modules

| File | Purpose |
|---|---|
| `app.rs` | state, requests and answers, saving |
| `workspace.rs` | panes, tabs, editors, preview |
| `live.rs` | live preview: lays out text while it is edited |
| `table.rs` | tables in the live preview |
| `explorer.rs` | sidebar |
| `output.rs` | output of code that was run |
| `gitpage.rs`, `graph.rs` | source control |
| `terminal.rs` | built-in terminal |
| `settings.rs`, `theme.rs`, `fonts.rs` | appearance |
| `widgets.rs` | shared building blocks |

## Documents

An open document exists exactly once in `tabs`. The panes (`groups`) only decide where it is visible.

![[probook:crates/app/src/app.rs::Doc]]

Notes and Markdown files share editor and preview:

![[probook:crates/app/src/app.rs::Doc.is_markdown]]

> [!warning] Notes save themselves, files don't
> `Gui.tick` checks for `Doc::Note` on purpose, not for `is_markdown`. A `README.md` shouldn't change in passing.

## Live preview

The text in the editor always stays complete, because cursor positions count its characters. `live::layout` hides marks and reserves room, and `paint_blocks` draws cards, callouts, tables and pictures into it. While the cursor is in one of them, its source is visible.

![[probook:crates/app/src/table.rs::at]]

## Menus

Every menu starts with `widgets::menu`. Without it, the menu gets narrower or wider than its rows, and the highlight no longer fits.

![[probook:crates/app/src/widgets.rs::menu]]

## Colors

Colors are functions in `theme::c`, never fixed values. So a new theme applies everywhere at once. The callouts are an example:

![[probook:crates/app/src/live.rs::callout]]

The terminal interface has the same themes in `themes.py`. Both lists need the same order, because only the number is saved.

![[probook:crates/app/src/theme.rs::c.THEMES]]
