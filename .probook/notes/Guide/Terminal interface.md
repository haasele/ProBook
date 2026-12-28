# Terminal interface

```text
probook cli
```

opens the whole notebook in a terminal: tree, tabs, tiles, preview, search, Git and running code.

![Terminal interface in full screen: a note with cited code, Neovim with a source file, and the README](../../images/terminal.png)

> [!tip] One shortcut is enough
> `Alt+H` shows and hides a list of all shortcuts. You can keep working while it is open.

The sidebar is as wide as its longest visible entry, up to a third of the terminal. `Alt+B` hides it.

## Tiles

| Shortcut | Effect |
|---|---|
| `Alt+V` and `Alt+S` | new tile to the right, below |
| `Alt+arrows` | go to the tile in that direction, at the far left to the sidebar |
| `Alt+Shift+arrows` | move the tab there |
| `Alt+Plus` and `Alt+Minus` | larger, smaller |
| `Alt+Page up` and `Alt+Page down` | previous, next tab |
| `Alt+W` | close the tab or an empty tile |

With the mouse you can drag tabs into other tiles or to their edges, and move the lines between them.

## Neovim

If Neovim is installed and set up, you edit text with it, otherwise with the built-in editor. You can change this in *Settings*.

- Your own configuration is loaded. Without a color scheme of its own, Neovim takes on the ProBook theme.
- `:w` saves, `:q` closes the tab.
- While Neovim has the focus, it gets all shortcuts with `Ctrl`. ProBook then listens to `Alt` and `F1`.

## Large headings

In Ghostty and kitty, headings have real sizes. In other terminals, and in tmux and zellij, they are bold.

## Only in the window

Live preview, language servers, pictures and PDF, PDF export, bundles and managing plugins.
