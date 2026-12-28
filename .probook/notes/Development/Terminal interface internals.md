# Terminal interface internals

`tui.py` is built on [Textual](https://textual.textualize.io) and calls the backend directly in the same process, without the detour through JSON.

## Tiles

`tiles.py` keeps a tree of `Split` and `Pane`. But all documents are direct children of `Tiles`, and only the layout gives them their places.

![[probook:backend/probook/tiles.py::TileLayout.arrange]]

So moving a tab rebuilds no widget, and a running Neovim simply moves along.

## Neovim

`nvim.py` starts `nvim --embed` and speaks its RPC interface. Neovim draws a grid of cells, ProBook shows it.

- `SETUP` reports changed lines. So ProBook knows the text without asking.
- `:w` triggers `BufWriteCmd`. ProBook then does the writing, including the merge.
- `LOOK` sets colors and line numbers, but only without a color scheme of your own.

Changes from outside only replace the lines concerned, so that cursor and undo survive:

![[probook:backend/probook/nvim.py::NvimView.adopt]]

> [!warning] `probook_quiet`
> Without this switch, Neovim reports the inserted lines back, and they count twice. This has duplicated text before.

A cell can't draw the thin bar of insert mode. For that, ProBook shows the real cursor of the terminal:

![[probook:backend/probook/nvim.py::NvimView.caret]]

## Large headings

`headings.py` draws headings as pictures and puts them into normal text cells through placeholders of the kitty graphics protocol. So they scroll like text.

![[probook:backend/probook/headings.py::cell_pixels]]

## Keys

When Neovim has the focus, it gets everything except `Alt` and `F1`:

![[probook:backend/probook/tui.py::ProBook._check_bindings]]

So new shortcuts always need a variant with `Alt` too, and an entry in `KEYS`, the list behind `Alt+H`.
