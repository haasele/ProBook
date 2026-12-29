"""MCP server over stdin/stdout (JSON-RPC, one message per line). Never runs code from notes."""
import json
import os
import sys
from pathlib import Path

from . import agent

VERSIONS = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
INSTRUCTIONS = """\
ProBook is this project's notebook: Markdown notes that quote code live by reference, e.g. ![[repo:path/file.py::Class.method]].
Before changing code, call find_notes to see what is documented about it. After changing it, call check_citations and update notes that no longer match.
Never paste code into a note; make a citation with cite. Change existing notes with edit_note or append_note: the user may have them open."""

TARGET = {"type": "string", "description": "path, path::Symbol (e.g. src/shop.py::Cart.total) or path#L3-L9, relative to the project; prefix REPO: to pick a repository"}
NOTE = {"type": "string", "description": "Note name, e.g. Design/Pricing, or its last part if unique"}
TEXT = {"type": "string", "description": "Markdown. A citation stands alone on its line"}


def tool(name, kind, description, properties=None, required=(), read=True, **hints):
    schema = {"type": "object", "properties": properties or {}, "required": list(required), "additionalProperties": False}
    return {"name": name, "description": description, "inputSchema": schema,
            "annotations": {"readOnlyHint": read, "openWorldHint": False, **({} if read else {"destructiveHint": False}), **hints}}, kind


TOOLS = [
    tool("overview", "status", "List the notebook's notes and repositories."),
    tool("read_note", "read", "Read a note together with the current code behind its citations. Returns the version needed by write_note.",
         {"note": NOTE, "with_code": {"type": "boolean", "description": "Include the cited code (default true)"}}, ["note"]),
    tool("search", "search", "Search names and contents of notes and code (plain text, case-insensitive).",
         {"query": {"type": "string"}, "limit": {"type": "integer", "minimum": 1, "maximum": 300}}, ["query"]),
    tool("find_notes", "refs", "Find notes that cite a file or symbol. Use this before changing code, to learn what is documented about it.", {"target": TARGET}, ["target"]),
    tool("list_symbols", "symbols", "List the functions, classes and methods of a file that can be cited.", {"target": TARGET}, ["target"]),
    tool("cite", "cite", "Make a citation for a piece of code and check that it resolves. Put the returned ![[…]] on its own line in a note.", {"target": TARGET}, ["target"]),
    tool("check_citations", "check", "List citations that are broken, whose code changed since the last review, or that were never reviewed. Only the cited lines count, not constants or functions they use. Use this after changing code.", {"note": {**NOTE, "description": "Only this note"}}),
    tool("write_note", "write", "Create a note. Replacing an existing one needs the version from read_note; prefer edit_note.",
         {"note": {"type": "string", "description": "Name, folders separated by /"}, "text": TEXT, "version": {"type": "string"}}, ["note", "text"], False),
    tool("edit_note", "edit", "Replace text in a note. old has to occur exactly once unless replace_all is set. Merges with edits the user makes at the same time.",
         {"note": NOTE, "old": {"type": "string"}, "new": {"type": "string"}, "replace_all": {"type": "boolean"}}, ["note", "old", "new"], False),
    tool("append_note", "append", "Add text to the end of a note.", {"note": NOTE, "text": TEXT}, ["note", "text"], False),
    tool("rename_note", "rename", "Rename or move a note. Links to it follow.", {"note": NOTE, "new": {"type": "string"}}, ["note", "new"], False),
    tool("mark_reviewed", "review", "Record that a note still matches the code it cites, after you compared them.",
         {"note": NOTE, "target": {**TARGET, "description": "Only this citation"}}, ["note"], False, idempotentHint=True),
]
KINDS = {t["name"]: (kind, t["inputSchema"]) for t, kind in TOOLS}
TYPES = {"string": str, "boolean": bool, "integer": int}


def call(start: Path, name: str, a: dict) -> str:
    kind, schema = KINDS[name]
    for key, value in a.items():
        want = schema["properties"].get(key)
        if want is None:
            raise agent.AgentError(f"unknown argument: {key}")
        if not isinstance(value, TYPES[want["type"]]):
            raise agent.AgentError(f"{key} has to be a {want['type']}")
    if missing := [k for k in schema["required"] if k not in a]:
        raise agent.AgentError(f"missing: {', '.join(missing)}")
    book = agent.Notebook(start)  # fresh every time: the notebook may have been created by now
    book.cwd = book.folder
    match kind:
        case "status":
            d = book.status()
        case "read":
            d = book.read(a["note"], a.get("with_code", True))
            return f"{d['name']}  version {d['version']}\n{d['path']}\n\n{agent.show('read', d)}"
        case "search":
            d = book.search(a["query"], a.get("limit", 40))
        case "refs" | "symbols" | "cite":
            d = getattr(book, kind)(a["target"])
        case "check":
            d = book.check(a.get("note"))
        case "write":
            d = book.write(a["note"], a["text"], a.get("version"))
        case "edit":
            d = book.edit(a["note"], a["old"], a["new"], a.get("replace_all", False))
        case "append":
            d = book.append(a["note"], a["text"])
        case "rename":
            d = book.rename(a["note"], a["new"])
        case "review":
            d = book.review(a["note"], a.get("target"))
    return agent.show(kind, d)


# Cited in [[Development/Agent interfaces]]
def answer(start: Path, method: str, params: dict) -> dict | None:
    if method == "initialize":
        asked = params.get("protocolVersion")
        return {"protocolVersion": asked if asked in VERSIONS else VERSIONS[0], "capabilities": {"tools": {}},
                "serverInfo": {"name": "probook", "version": "0.1.0"}, "instructions": INSTRUCTIONS}
    if method == "ping":
        return {}
    if method == "tools/list":
        return {"tools": [t for t, _ in TOOLS]}
    if method == "tools/call" and params.get("name") in KINDS:
        try:
            return {"content": [{"type": "text", "text": call(start, params["name"], params.get("arguments") or {})}]}
        except Exception as e:  # the model should read the reason and try another way
            return {"content": [{"type": "text", "text": f"{e or type(e).__name__}"}], "isError": True}
    return None


def serve(start: Path) -> None:
    out = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
    os.dup2(2, 1)  # nothing else may write into the protocol
    sys.stdin.reconfigure(encoding="utf-8")

    def reply(message):
        out.write(json.dumps({"jsonrpc": "2.0", **message}, ensure_ascii=False) + "\n")
        out.flush()

    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            m = json.loads(line)
        except ValueError:
            reply({"id": None, "error": {"code": -32700, "message": "Parse error"}})
            continue
        if not isinstance(m, dict) or not isinstance(m.get("method"), str):
            if isinstance(m, dict) and ("result" in m or "error" in m):
                continue
            reply({"id": None, "error": {"code": -32600, "message": "Invalid Request"}})
            continue
        if "id" not in m:
            continue  # notification
        params = m.get("params")
        result = answer(start, m["method"], params if isinstance(params, dict) else {})
        if result is not None:
            reply({"id": m["id"], "result": result})
        elif m["method"] == "tools/call":
            reply({"id": m["id"], "error": {"code": -32602, "message": "Unknown tool"}})
        else:
            reply({"id": m["id"], "error": {"code": -32601, "message": "Method not found"}})
