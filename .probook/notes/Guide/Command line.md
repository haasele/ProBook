# Command line

All commands find the notebook from the current folder upwards. `-n FOLDER` picks another one, `--json` prints JSON, and `--help` explains every command.

## Open

| Command | Effect |
|---|---|
| `probook` | window with the last notebook |
| `probook .` | window for the current folder |
| `probook FOLDER NOTE` | go straight to this note |
| `probook --wait .` | the terminal waits until the window is closed |
| `probook cli` | [[Terminal interface]] |
| `probook init` | only create it, also as `create` |

## Ask

| Command | Answer |
|---|---|
| `probook status` | notes and repositories |
| `probook notes` | only the notes |
| `probook read NOTE` | the note and the code behind its citations |
| `probook search TEXT` | matches in notes and code |
| `probook symbols FILE` | what you can cite there |
| `probook cite FILE::Symbol` | a checked citation with its code |
| `probook refs FILE::Symbol` | notes that cite this place |
| `probook check` | broken, changed and unreviewed citations |

## Write

| Command | Effect |
|---|---|
| `probook write NOTE < file.md` | new note |
| `probook append NOTE TEXT` | add to the end |
| `probook edit NOTE OLD NEW` | replace one passage |
| `probook rename NOTE NEW` | rename, links follow |
| `probook review NOTE` | mark citations as reviewed |
| `probook delete NOTE` | move to the trash |

## Find outdated docs in CI

`probook check` exits with status 1 as soon as a citation is broken, its code has changed or nobody has reviewed it. Commit `.probook/.notebook/reviewed.json` together with your notes, because it holds the reviewed versions. Changes behind a citation go unnoticed, see [[Citing code]]. If ProBook is installed there, one step in the pipeline is enough:

```yaml
- run: probook check
```

> [!example] Try it on this project
> `probook refs examples/cart.py::shipping` lists the notes that explain shipping. One of them is [[Start]].
