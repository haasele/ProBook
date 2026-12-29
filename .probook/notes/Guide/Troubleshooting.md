# Troubleshooting

> [!question] “uv could not be started”
> uv is missing or not in your `PATH`. The instructions are at [docs.astral.sh/uv](https://docs.astral.sh/uv/).

> [!question] A citation says “was not found”
> The place was renamed, moved or deleted. `probook cite FILE::Name` suggests similar symbols.

> [!question] The code changed, but nothing is marked
> Only the cited lines count. A constant or function that they use can change unnoticed. [[Citing code]] shows what helps.

> [!question] Nothing happens when I run code
> A cited function is only defined, not called. A single JavaScript method doesn't run outside its class at all. ProBook explains both in the output. More in [[Running code]].

> [!question] “isn't among the packages of this code”
> The code is missing a Python package. The message says where to add it.

> [!question] There is suddenly a note with “conflict” in its name
> Two sides changed the same line at the same time. Compare both notes, take over what is missing and delete the extra one.

> [!question] F12 and completion don't work
> Trust the repository in the banner above the code. *Settings → Language servers* shows whether a server is missing.

> [!question] Neovim looks different than usual
> ProBook loads your configuration. If its `init.lua` is missing, plugins such as LazyVim don't start either.

> [!question] Headings in the terminal are small
> Only Ghostty and kitty can show large headings, and not inside tmux or zellij.

## Not included yet

An Android version and resolving Git conflicts in the app.
