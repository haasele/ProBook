"""Splits a note into text, citations and code blocks."""
import re

from .cite import Cite

FENCE = re.compile(r"\s*(`{3,}|~{3,})\s*(\S*)")
WIKI = re.compile(r"(?<!!)\[\[([^\[\]()\n]+)\]\]")
CODE_OR_WIKI = re.compile(rf"(`+)(?:(?!\1).)*\1|{WIKI.pattern}")


KEY = re.compile(r"[\w-]+\s*:")


def front_matter(lines: list[str]) -> int:
    """How many lines at the top are YAML between two `---`."""
    if lines[0].rstrip() != "---" or len(lines) < 3 or not KEY.match(lines[1]):
        return 0
    return next((n for n, line in enumerate(lines[1:], 2) if line.rstrip() in ("---", "...")), 0)


def parse(source: str) -> list[dict]:
    out, text = [], []
    lines = source.split("\n")
    if top := front_matter(lines):
        out.append({"type": "code", "lang": "yaml", "code": "\n".join(lines[1:top - 1]), "front": True})
    lines = iter(lines[top:])

    def flush():
        if "".join(text).strip():
            out.append({"type": "text", "text": "\n".join(text)})
        text.clear()

    for line in lines:
        if fence := FENCE.match(line):
            flush()
            marker, code = fence[1], []
            for inner in lines:
                s = inner.strip()
                if len(s) >= len(marker) and set(s) == {marker[0]}:
                    break
                code.append(inner)
            out.append({"type": "code", "lang": fence[2], "code": "\n".join(code)})
        elif cite := Cite.parse(line):
            flush()
            out.append({"type": "cite", "cite": cite})
        else:
            text.append(line)
    flush()
    return out


def text_lines(source: str):
    """(line number from 0, line) without front matter and code blocks."""
    marker = None
    lines = source.split("\n")
    top = front_matter(lines)
    for n, line in enumerate(lines[top:], top):
        s = line.strip()
        if marker:
            if len(s) >= len(marker) and set(s) == {marker[0]}:
                marker = None
        elif fence := FENCE.match(line):
            marker = fence[1]
        else:
            yield n, line


def cite_lines(source: str):
    """(line number from 0, citation) as in `parse`."""
    return ((n, cite) for n, line in text_lines(source) if (cite := Cite.parse(line)))


IMG = re.compile(r"(`+)(?:(?!\1).)*\1|<img\b[^<>]*>", re.I)


def html_images(text: str) -> str:
    """<img src alt>, the way GitHub inserts it, as a Markdown picture."""
    def image(m):
        if m[1]:
            return m[0]
        attr = {k.lower(): a or b for k, a, b in re.findall(r"""(\w+)\s*=\s*(?:"([^"]*)"|'([^']*)')""", m[0])}
        src = attr.get("src", "").replace(" ", "%20").replace(")", "%29")
        return f"![{attr.get('alt', '').replace(']', '')}]({src})" if src else m[0]
    return IMG.sub(image, text)


def wiki_links(text: str) -> str:
    """[[Note]] becomes a link with the scheme zb:, except in `code`."""
    return CODE_OR_WIKI.sub(lambda m: f"[{m[2]}](zb:{m[2].replace(' ', '%20')})" if m[2] else m[0], text)
