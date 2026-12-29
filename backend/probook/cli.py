"""Command line `probook …`. The Rust program only opens windows, everything else ends up here."""
import argparse
import json
import os
import shutil
import sys
from pathlib import Path

from . import agent, vault

HELP = """\
open a window
  probook                    the last notebook
  probook FOLDER [NOTE]      this folder; `probook .` for the current one
  probook --wait FOLDER      keep the terminal until the window closes

in the terminal
  probook cli [FOLDER]       the whole notebook as a terminal interface

commands (each has --help; add --json for machine-readable output)
  init     create a notebook in .probook/        check    find citations that broke or changed
  status   notebook, repositories and notes      review   accept changed code in a note
  notes    list the notes                        write    create a note (text from stdin)
  read     a note with the code it cites         append   add text to a note
  search   notes and code                        edit     replace text in a note
  refs     which notes cite a file or symbol     rename   rename a note, links follow
  cite     make a citation, checked              delete   move a note to the trash
  symbols  what can be cited in a file

for AI agents
  probook mcp                MCP server on stdin/stdout
  probook agents             add the skill and the MCP server to this project
"""


def cwd() -> Path:
    # Python starts in the backend folder; the Rust program passes on the folder of the call.
    return Path(os.environ.get("PROBOOK_CWD") or os.getcwd())


def parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("-n", "--notebook", metavar="FOLDER", default=argparse.SUPPRESS, help="use this notebook instead of the one around the current folder")
    common.add_argument("--json", action="store_true", default=argparse.SUPPRESS, help="print JSON")
    p = argparse.ArgumentParser(prog="probook", usage="probook [FOLDER [NOTE]] | probook COMMAND …", description=HELP, formatter_class=argparse.RawDescriptionHelpFormatter, parents=[common])
    p.add_argument("--version", action="version", version="probook 0.1.0")
    sub = p.add_subparsers(dest="command", metavar="COMMAND", help=argparse.SUPPRESS)

    def add(name, text, *args, aliases=()):
        s = sub.add_parser(name, description=text, parents=[common], aliases=list(aliases))
        for flags, options in args:
            s.add_argument(*flags, **options)

    def arg(*flags, **options):
        return flags, options

    note = arg("note", help="name of the note, or its last part if that is unique")
    target = "path, path::Symbol or path#L3-L9, relative to the current folder; REPO:path for a certain repository"
    text = arg("text", nargs="?", help="read from stdin when missing")
    add("init", "Create a notebook in FOLDER/.probook. A folder outside of Git becomes a repository.", arg("folder", nargs="?", default="."), aliases=("create",))
    add("status", "Show the notebook, its repositories and its notes.")
    add("notes", "List all notes with their titles.")
    add("read", "Print a note, followed by the current code of its citations.", note, arg("--raw", action="store_true", help="only the text of the note"))
    add("search", "Search names and contents of notes and code.", arg("query"), arg("--limit", type=int, default=40))
    add("symbols", "List the functions, classes and methods in a file.", arg("target", help=target))
    add("cite", "Print the citation for a piece of code, and the code. Fails if it does not exist.", arg("target", help=target))
    add("refs", "List the notes that cite a file or symbol. Useful before changing it.", arg("target", help=target))
    add("check", "List citations that are broken, whose code changed since the last review, or that were never reviewed. Only the cited lines count, not what they use. Exits with 1 if there are any.", arg("note", nargs="?"))
    add("review", "Record that a note still matches the code it cites.", note, arg("target", nargs="?", help="only this citation"))
    add("write", "Create a note.", arg("note"), text, arg("--version", dest="seen", metavar="VERSION", help="replace an existing note, if this is still its version"), arg("--force", action="store_true", help="replace an existing note in any case"))
    add("append", "Add text to the end of a note.", note, text)
    add("edit", "Replace text in a note. OLD has to occur exactly once.", note, arg("old"), arg("new"), arg("--all", dest="every", action="store_true", help="replace every occurrence"))
    add("rename", "Rename or move a note. Links to it follow.", note, arg("new"))
    add("delete", "Move a note to the trash.", note)
    add("cli", "Open the notebook as a terminal interface.", arg("folder", nargs="?"), arg("note", nargs="?"), aliases=("tui",))
    add("mcp", "Run the MCP server on stdin/stdout.")
    add("agents", "Add the ProBook skill and MCP server to this project, for Claude Code and compatible agents.",
        arg("--user", action="store_true", help="install the skill for all your projects instead"), arg("--force", action="store_true", help="replace a skill file that was edited"))
    add("help", "Show the overview.")
    return p


def skill_text() -> str:
    return (Path(__file__).parent / "skill" / "SKILL.md").read_text("utf-8")


# Cited in [[Development/Agent interfaces]]
def install_agents(folder: Path | None, force: bool) -> dict:
    """Creates the skill and the MCP entry. Checks everything first, then writes; other content stays."""
    from .vault import write_atomic
    base = folder or Path.home()
    skill = base / ".claude/skills/probook/SKILL.md"
    if skill.exists() and skill.read_text("utf-8") != skill_text() and not force:
        raise agent.AgentError(f"{skill} was edited or is from another version. --force replaces it")
    exe = "probook" if shutil.which("probook") else os.environ.get("PROBOOK_EXE", "probook")
    wrote = [str(skill)]
    if folder:
        file = folder / ".mcp.json"
        try:
            data = json.loads(file.read_text("utf-8")) if file.exists() else {}
            servers = data.setdefault("mcpServers", {})
            servers["probook"] = {"command": exe, "args": ["mcp"]}
        except (ValueError, AttributeError, TypeError) as e:
            raise agent.AgentError(f"{file} is not a valid MCP configuration ({e}); nothing was written") from None
        write_atomic(file, json.dumps(data, indent=2, ensure_ascii=False) + "\n")
        wrote.append(str(file))
    write_atomic(skill, skill_text())
    return {"wrote": wrote, "command": exe}


def text_of(args) -> str:
    if args.text is not None:
        return args.text
    if sys.stdin.isatty():
        raise agent.AgentError("no text. Pass it as an argument or through stdin")
    return sys.stdin.read()


def run(args) -> int:
    where = Path(cwd(), args.notebook).resolve() if "notebook" in args else cwd()
    as_json = "json" in args
    kind = args.command

    def out(d, text):
        print(json.dumps(d, ensure_ascii=False) if as_json else text)

    if kind in ("init", "create"):
        folder, new = agent.create(Path(cwd(), args.folder))
        root = folder if (folder / vault.STATE).is_dir() else folder / ".probook"
        out({"project": str(folder), "notebook": str(root), "created": new}, f"Created a notebook in {root}" if new else f"There already is a notebook in {root}")
        return 0
    if kind in ("cli", "tui"):
        from . import config
        if args.folder:
            folder, _ = agent.create(Path(cwd(), args.folder))
        else:
            folder = vault.find(where) or (None if "notebook" in args else config.last_notebook())
            if folder is None:
                raise agent.AgentError(f"no notebook in {where} or above it. `probook init` creates one")
        if not (sys.stdin.isatty() and sys.stdout.isatty()):
            raise agent.AgentError("the terminal interface needs a terminal. For scripts there are commands, see `probook --help`")
        from .tui import ProBook
        return ProBook(folder, args.note).run() or 0
    if kind == "mcp":
        from .mcp import serve
        serve(where)
        return 0
    if kind == "agents":
        folder = None
        if not args.user:
            folder = agent.Notebook(where).folder
        d = install_agents(folder, args.force)
        lines = [f"Wrote {w}" for w in d["wrote"]]
        if args.user:
            lines.append(f"Add the MCP server in Claude Code with: claude mcp add --scope user probook -- {d['command']} mcp")
        elif d["command"] != "probook":
            lines.append("`probook` is not in your PATH, so .mcp.json names this program by its full path. That only works on this computer")
        out(d, "\n".join(lines))
        return 0

    book = agent.Notebook(where, cwd())
    match kind:
        case "status" | "notes":
            d = book.status()
            d = {"notes": d["notes"]} if kind == "notes" else d
        case "read":
            d = book.read(args.note, not args.raw)
        case "search":
            d = book.search(args.query, args.limit)
        case "symbols" | "cite" | "refs":
            d = getattr(book, kind)(args.target)
        case "check":
            d = book.check(args.note)
        case "review":
            d = book.review(args.note, args.target)
        case "write":
            d = book.write(args.note, text_of(args), args.seen, args.force)
        case "append":
            d = book.append(args.note, text_of(args))
        case "edit":
            d = book.edit(args.note, args.old, args.new, args.every)
        case "rename":
            d = book.rename(args.note, args.new)
        case "delete":
            d = book.delete(args.note)
    if kind == "read" and args.raw and not as_json:
        sys.stdout.write(d["text"])
    else:
        out(d, agent.show(kind, d))
    return 1 if kind == "check" and d["problems"] else 0


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    p = parser()
    if argv and not argv[0].startswith("-") and argv[0] not in p._subparsers._group_actions[0].choices:
        print(f"probook: '{argv[0]}' is neither a folder nor a command. See `probook --help`", file=sys.stderr)
        return 2
    args = p.parse_args(argv)
    if args.command in (None, "help"):
        p.print_help()
        return 0
    try:
        code = run(args)
        sys.stdout.flush()
        return code
    except BrokenPipeError:
        os.dup2(os.open(os.devnull, os.O_WRONLY), 1)  # e.g. `probook notes | head -1`
        return 0
    except KeyboardInterrupt:
        return 130
    except Exception as e:
        if "json" in args:
            print(json.dumps({"error": str(e) or type(e).__name__}, ensure_ascii=False))
        print(f"probook: {e or type(e).__name__}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    # On Windows, files and pipes would otherwise get an old encoding without → or 日.
    for stream in (sys.stdin, sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8")
    sys.exit(main())
