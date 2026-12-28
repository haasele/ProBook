# Agent interfaces

CLI and MCP server are thin shells around the same class: `Notebook` in `agent.py`. Both find, check and write notes with the same code.

```text
probook refs ...   ->  cli.py  \
                                 Notebook.refs
find_notes(...)    ->  mcp.py  /
```

## Tools

This list asks the server itself:

```python
import sys
sys.path.insert(0, "../backend")
from probook.mcp import TOOLS
for tool, command in TOOLS:
    kind = "reads" if tool["annotations"]["readOnlyHint"] else "writes"
    print(f"{tool['name']:16} {kind:7} like: probook {command}")
```

## Asking first who is affected

![[probook:backend/probook/agent.py::Notebook.refs]]

A broken citation always counts as a match: better to show one too many than to hide something.

## Errors are answers

The server sends errors as a normal result with `isError`. So the model reads the reason and tries another way. That is why the messages also name similar names and the next step.

![[probook:backend/probook/mcp.py::answer]]

## Setting up

![[probook:backend/probook/cli.py::install_agents]]

Other entries in `.mcp.json` stay. Only `--force` replaces a skill that was changed by hand.

> [!info] Path in `.mcp.json`
> If `probook` isn't in the `PATH`, the full path is written there. It only works on this computer and shouldn't go into the repository like that.

## Left out on purpose

The MCP server can't delete anything and can't run code. Both remain a person's decision.
