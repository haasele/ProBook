# Security

ProBook works locally: no account and no open network port.

| What | When it runs |
|---|---|
| Code from notes and citations | only after you confirm |
| Language servers | only once you trust the repository |
| Plugins | only once you install them |
| Git hooks | never when ProBook calls Git |
| Code through the MCP server | never |

> [!danger] Notebooks from others
> Don't open a notebook that someone sends you as a ZIP. The file `.git/config` in it can contain commands. Clone the repository instead.

## When ProBook goes online

- on the first start, for Python and the packages of the backend
- when it downloads language servers
- when you fetch, pull or push, add a repository or install a plugin from its address
- when code that you run does so or needs packages

## Deleting

Notes, folders and files go to the trash. If there is none, ProBook deletes nothing.
