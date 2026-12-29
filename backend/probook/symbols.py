"""Finds functions and classes through the syntax tree, without markers in the code."""
import importlib
import re
from functools import lru_cache
from itertools import chain, count
from pathlib import PurePosixPath

from tree_sitter import Language, Parser

# extension -> (module, function). A new language = one line.
# Cited in [[Development/Extending]]
GRAMMARS = {
    "py": ("tree_sitter_python", "language"),
    "rs": ("tree_sitter_rust", "language"),
    "js": ("tree_sitter_javascript", "language"),
    "jsx": ("tree_sitter_javascript", "language"),
    "mjs": ("tree_sitter_javascript", "language"),
    "ts": ("tree_sitter_typescript", "language_typescript"),
    "tsx": ("tree_sitter_typescript", "language_tsx"),
    "go": ("tree_sitter_go", "language"),
    "java": ("tree_sitter_java", "language"),
    "c": ("tree_sitter_c", "language"),
    "h": ("tree_sitter_c", "language"),
    "cpp": ("tree_sitter_cpp", "language"),
    "cc": ("tree_sitter_cpp", "language"),
    "hpp": ("tree_sitter_cpp", "language"),
    "php": ("tree_sitter_php", "language_php"),
    "phtml": ("tree_sitter_php", "language_php"),
}

DEFINITIONS = {
    "function_definition", "class_definition", "function_item", "struct_item", "enum_item",
    "trait_item", "trait_declaration", "mod_item", "const_item", "function_declaration", "class_declaration",
    "method_definition", "method_declaration", "interface_declaration", "enum_declaration",
    "type_alias_declaration", "type_spec", "namespace_definition",
}


def language(path: str) -> str:
    return PurePosixPath(path).suffix.lstrip(".") or "txt"


@lru_cache
def _parser(ext: str) -> Parser:
    module, func = GRAMMARS[ext]
    return Parser(Language(getattr(importlib.import_module(module), func)()))


def parse(ext: str, source: str):
    return _parser(ext).parse(source.encode()).root_node


def _name(node) -> tuple[str | None, bool]:
    """(name, a symbol itself?)"""
    kind = node.type
    if kind == "function_definition" and node.child_by_field_name("declarator"):  # C/C++
        while inner := node.child_by_field_name("declarator"):
            node = inner
        return node.text.decode(errors="replace"), True
    field, emit = "name", True
    if kind == "impl_item":
        field, emit = "type", False
    elif kind == "variable_declarator":
        value = node.child_by_field_name("value")
        if not value or value.type not in ("arrow_function", "function_expression"):
            return None, False
    elif kind in ("struct_specifier", "class_specifier"):
        if not node.child_by_field_name("body"):
            return None, False
    elif kind not in DEFINITIONS or (kind == "namespace_definition" and not node.child_by_field_name("body")):
        return None, False  # `namespace A;` in PHP encloses nothing
    found = node.child_by_field_name(field)
    return (found.text.decode(errors="replace") if found else None), emit


def _blocks(lines: list[str], starts: list[tuple[int, str, int]]) -> list[dict]:
    """starts = (0-based line, name, level). A section ends before the next one of the same or a higher level."""
    out = []
    for n, (line, name, level) in enumerate(starts):
        end = len(lines)
        for nxt_line, _, nxt_level in starts[n + 1:]:
            if nxt_level <= level:
                end = nxt_line
                break
        while end > line + 1 and (not lines[end - 1].strip() or lines[end - 1] in ("}", "]", "},")):
            end -= 1
        out.append({"name": name, "start": line + 1, "end": end})
    return out


def _css(source: str) -> list[dict]:
    """Rules (selector { … }); @media/@supports and so on are walked through, nested content stays part of the rule."""
    text = re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m[0]), source, flags=re.S)
    out, stack, head_start, line = [], [], 0, 0
    for i, ch in enumerate(text):
        if ch == "\n":
            line += 1
        elif ch == "{":
            head = text[head_start:i]
            lead = len(head) - len(head.lstrip())
            first = line - head.count("\n") + head[:lead].count("\n")
            name = " ".join(head.split()).rstrip(",")
            container = name.startswith("@") and name.split(" ")[0] in ("@media", "@supports", "@layer", "@container", "@document")
            stack.append((name, first, container))
            head_start = i + 1
        elif ch == "}":
            if stack:
                name, first, container = stack.pop()
                if not container and not any(not c for _, _, c in stack) and name:
                    out.append({"name": name, "start": first + 1, "end": line + 1})
            head_start = i + 1
        elif ch == ";":
            head_start = i + 1
    return sorted(out, key=lambda o: o["start"])


def _fallback(ext: str, source: str) -> list[dict]:
    lines = source.split("\n")
    starts: list[tuple[int, str, int]] = []
    if ext in ("css", "scss", "less"):
        return _css(source)
    if ext in ("md", "markdown"):
        fenced = False
        for n, line in enumerate(lines):
            if line.lstrip().startswith(("```", "~~~")):
                fenced = not fenced
            elif not fenced and (m := re.match(r"(#{1,6})\s+(.+?)\s*#*$", line)):
                starts.append((n, m[2], len(m[1])))
    elif ext == "toml":
        for n, line in enumerate(lines):
            if m := re.match(r"\s*\[\[?([^\]]+)\]\]?\s*$", line):
                starts.append((n, m[1].strip(), 1))
    elif ext in ("json", "jsonc", "yaml", "yml"):
        indent = None
        for n, line in enumerate(lines):
            m = re.match(r'(\s*)"?([A-Za-z0-9_.$@/-][^":]*)"?\s*:', line)
            if m and (indent is None or len(m[1]) == indent) and len(m[1]) <= 2:
                indent = len(m[1])
                starts.append((n, m[2], 1))
    return _blocks(lines, starts)


def _accessor(node) -> str:
    """"setter", "getter", "deleter" or "": `@total.setter` in Python, `set total(v)` in JavaScript."""
    if node.type == "method_definition":
        return next((f"{c.type}ter" for c in node.children if c.type in ("get", "set")), "")
    if node.parent and node.parent.type == "decorated_definition":
        for d in node.parent.children:
            if d.type == "decorator" and (m := re.fullmatch(r"@\w+\.(getter|setter|deleter)", d.text.decode(errors="replace").strip())):
                return m[1]
    return ""


def _distinct(found: list[dict]) -> list[dict]:
    """Every name can be cited: the first one keeps it, then `total.setter`, otherwise `total(2)`."""
    taken = {s["name"] for s in found}
    seen = set()
    for s in found:
        name, role = s["name"], s.pop("role", "")
        if name in seen:
            options = [f"{name}.{role}"] if role else []
            s["name"] = next(o for o in chain(options, (f"{name}({n})" for n in count(2))) if o not in taken)
            taken.add(s["name"])
        seen.add(name)
    return found


# Cited in [[Development/Resolving citations]]
def symbols(path: str, source: str) -> list[dict]:
    """Qualified names with 1-based, inclusive lines."""
    ext = language(path).lower()
    if ext not in GRAMMARS:
        return _distinct(_fallback(ext, source))
    out = []
    stack = [(parse(ext, source), "")]
    while stack:  # iterative: deep trees don't blow the stack
        node, prefix = stack.pop()
        name, emit = _name(node)
        if name:
            prefix = f"{prefix}.{name}" if prefix else name
            if emit:
                first = node
                if node.parent and node.parent.type in ("decorated_definition", "export_statement"):
                    first = node.parent
                while first.prev_named_sibling and first.prev_named_sibling.type == "attribute_item":
                    first = first.prev_named_sibling
                out.append({"name": prefix, "start": first.start_point[0] + 1, "end": node.end_point[0] + 1, "role": _accessor(node)})
        stack.extend((c, prefix) for c in reversed(node.named_children))
    return _distinct(out)
