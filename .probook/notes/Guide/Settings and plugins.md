# Settings and plugins

## Appearance

- **Themes** color the interface and the code together. *Glass* is transparent, the blur behind it comes from your window manager.
- Your own **accent color** applies on top of any theme.
- Choose the **fonts** for interface and code from all installed ones.
- Zoom, text size, line height and reading width are separate settings.

These are the themes. Run the block, it asks the program itself:

```python
import sys
sys.path.insert(0, "../backend")
from probook.themes import NAMES
print("\n".join(NAMES))
```

Theme and accent color also apply in the [[Terminal interface]].

## For each notebook

In *This notebook* you turn on the comments above cited code, see [[Citing code]].

## Plugins

Plugins are Python files that add backend commands. In *Settings → Plugins* you install them from a file or a web address, or start from a template.

> [!danger] Plugins are programs
> They run with your permissions on every start. Only install what you know. A plugin is never loaded from a notebook.

[[Extending]] explains how to write one.
