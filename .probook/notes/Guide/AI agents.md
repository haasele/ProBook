# AI agents

Agents such as Claude Code can read and maintain your notebook. Before a change they find what is written about the code, and afterwards what is no longer true.

## Set up

```text
probook agents
```

creates two things in the project:

- a **skill** in `.claude/skills/probook/` that tells the agent how to work with the notebook
- an entry for the **MCP server** in `.mcp.json`

With `--user`, the skill is installed for you instead of the project and applies everywhere. Any other MCP client starts the server with `probook mcp`.

## What the agent should do

1. **Before** a change, look up which notes cite the place.
2. **Afterwards**, check which citations are broken or changed.
3. Compare the text, correct it, and only then mark it as reviewed.

## What it can't do

> [!info] Limits of the MCP server
> It deletes no notes and runs no code. It only replaces a whole note if it has read the current version.

## Writing at the same time

You can have the same note open. The agent's changes appear right away, and your texts are merged. If you both change the same line, your text stays and the other version goes into a note with “conflict” in its name.

This documentation was made that way: the notes came into the notebook through the [[Command line]] and the MCP server, following the rules of the skill.
