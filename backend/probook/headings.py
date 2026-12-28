"""Headings in real font sizes and weights.

A terminal cell has only one font size. But Ghostty and kitty can put pictures into text cells
(Unicode placeholders of the kitty graphics protocol), so they scroll and overlap like normal text.
Other terminals get bold text.
"""
import base64
import io
import itertools
import math
import os
import struct
import subprocess
from functools import lru_cache
from pathlib import Path

from rich.segment import Segment
from rich.style import Style
from textual.strip import Strip
from textual.widgets import Markdown
from textual.widgets import _markdown as md

CELL = "\U0010EEEE"
# Row and column numbers as combining characters, in the order of the protocol (rowcolumn-diacritics.txt).
MARKS = [chr(c) for c in (
    0x305, 0x30D, 0x30E, 0x310, 0x312, 0x33D, 0x33E, 0x33F, 0x346, 0x34A, 0x34B, 0x34C, 0x350, 0x351, 0x352, 0x357, 0x35B, 0x363, 0x364, 0x365, 0x366, 0x367, 0x368, 0x369,
    0x36A, 0x36B, 0x36C, 0x36D, 0x36E, 0x36F, 0x483, 0x484, 0x485, 0x486, 0x487, 0x592, 0x593, 0x594, 0x595, 0x597, 0x598, 0x599, 0x59C, 0x59D, 0x59E, 0x59F, 0x5A0, 0x5A1,
    0x5A8, 0x5A9, 0x5AB, 0x5AC, 0x5AF, 0x5C4, 0x610, 0x611, 0x612, 0x613, 0x614, 0x615, 0x616, 0x617, 0x657, 0x658, 0x659, 0x65A, 0x65B, 0x65D, 0x65E, 0x6D6, 0x6D7, 0x6D8,
    0x6D9, 0x6DA, 0x6DB, 0x6DC, 0x6DF, 0x6E0, 0x6E1, 0x6E2, 0x6E4, 0x6E7, 0x6E8, 0x6EB, 0x6EC, 0x730, 0x732, 0x733, 0x735, 0x736, 0x73A, 0x73D, 0x73F, 0x740, 0x741, 0x743,
    0x745, 0x747, 0x749, 0x74A, 0x7EB, 0x7EC, 0x7ED, 0x7EE, 0x7EF, 0x7F0, 0x7F1, 0x7F3)]
# level: font height in cells, font style (fontconfig)
WEIGHTS = {"semibold": 600, "bold": 700, "extrabold": 800}
SIZES = {1: (1.62, "extrabold"), 2: (1.28, "bold"), 3: (1.02, "semibold"), 4: (0.82, "bold")}


# Cited in [[Development/Terminal interface internals]]
def cell_pixels() -> tuple[int, int] | None:
    """Size of a cell, if this terminal can put pictures into text cells. tmux and zellij don't pass them through."""
    env = os.environ
    known = env.get("TERM") in ("xterm-ghostty", "xterm-kitty") or env.get("TERM_PROGRAM") == "ghostty" or "KITTY_WINDOW_ID" in env
    if not known or "TMUX" in env or "ZELLIJ" in env:
        return None
    try:
        import fcntl
        import termios
        rows, cols, x, y = struct.unpack("HHHH", fcntl.ioctl(1, termios.TIOCGWINSZ, b"\0" * 8))
    except (ImportError, OSError):
        return None
    return (x // cols, y // rows) if cols and rows and x >= cols and y >= rows else None


@lru_cache
def font_file(weight: str, chosen: str | None) -> tuple[str, int]:
    if chosen and Path(chosen).is_file():
        return chosen, 0
    try:
        out = subprocess.run(["fc-match", "-f", "%{family}|%{file}|%{index}", f"Inter:{weight}"], capture_output=True, text=True, timeout=3).stdout
        family, file, index = out.split("|")
        # Variable fonts keep the style in the upper bits of the index; Pillow doesn't understand those.
        if "Inter" in family.split(",") and int(index) < 0x10000:
            return file, int(index)
    except (OSError, ValueError, subprocess.TimeoutExpired):
        pass
    return str(Path(__file__).parent / "assets" / "inter-semibold.ttf"), 0


class Painter:
    """Draws headings and sends every picture to the terminal exactly once."""

    def __init__(self, cell: tuple[int, int], write, chosen: str | None = None):
        self.cell, self.write, self.chosen = cell, write, chosen
        self.ids = itertools.count((os.getpid() * 4099) % 0xE00000 + 0x10000)
        self.sent: dict[tuple, tuple[int, int, int] | None] = {}

    def picture(self, text: str, level: int, cols: int, color: str) -> tuple[int, int, int] | None:
        """(picture number, columns, rows), or None if the font lacks a character."""
        key = (text, level, min(cols, len(MARKS)), color)
        if key not in self.sent:
            self.sent[key] = self.paint(*key)
        return self.sent[key]

    def paint(self, text: str, level: int, cols: int, color: str):
        from PIL import Image, ImageDraw, ImageFont
        w, h = self.cell
        size, weight = SIZES[level]
        file, index = font_file(weight, self.chosen)
        font = ImageFont.truetype(file, max(8, round(size * h)), index)
        try:  # variable font: choose the style through its axis
            axes = font.get_variation_axes()
            font.set_variation_by_axes([min(max(WEIGHTS[weight], a["minimum"]), a["maximum"]) if a.get("name") in (b"Weight", "Weight") else a["default"] for a in axes])
        except (OSError, NotImplementedError):
            pass
        missing = bytes(font.getmask("\uffff"))
        if any(bytes(font.getmask(c)) == missing for c in set(text) if not c.isspace()):
            return None
        lines = [""]
        for word in text.split():
            longer = f"{lines[-1]} {word}".strip()
            if lines[-1] and font.getlength(longer) > cols * w:
                lines.append(word)
            else:
                lines[-1] = longer
        wide = max(font.getlength(line) for line in lines)
        if wide > cols * w:
            return None
        ascent, descent = font.getmetrics()
        step = ascent + descent if len(lines) == 1 else round((ascent + descent) * 0.98)
        rows = max(1, math.ceil((step * len(lines) - descent * 0.4) / h))
        cols = min(cols, math.ceil(wide / w) + 1)
        image = Image.new("RGBA", (cols * w, rows * h))
        draw = ImageDraw.Draw(image)
        for i, line in enumerate(lines):
            draw.text((0, rows * h - step * (len(lines) - i) + descent * 0.2), line, fill=color, font=font)
        data = io.BytesIO()
        image.save(data, "PNG")
        number = next(self.ids)
        body = base64.b64encode(data.getvalue()).decode()
        parts = [body[i:i + 4096] for i in range(0, len(body), 4096)]
        for i, part in enumerate(parts):
            head = f"a=T,U=1,q=2,f=100,i={number},c={cols},r={rows}," if i == 0 else "q=2,"
            self.write(f"\x1b_G{head}m={int(i < len(parts) - 1)};{part}\x1b\\")
        return number, cols, rows

    def close(self):
        for p in self.sent.values():
            if p:
                self.write(f"\x1b_Ga=d,d=I,q=2,i={p[0]}\x1b\\")


class Heading(md.MarkdownHeader):
    @property
    def picture(self):
        painter = getattr(self.app, "painter", None)
        width = self.size.width or self.container_size.width
        if painter is None or self.LEVEL not in SIZES or width < 4:
            return None
        return painter.picture(self._content.plain, self.LEVEL, width, self.app.current_theme.primary)

    def get_content_height(self, container, viewport, width: int) -> int:
        painter = getattr(self.app, "painter", None)
        if painter and self.LEVEL in SIZES and width >= 4 and (p := painter.picture(self._content.plain, self.LEVEL, width, self.app.current_theme.primary)):
            return p[2]
        return super().get_content_height(container, viewport, width)

    def render_line(self, y: int) -> Strip:
        p = self.picture
        if p is None:
            return super().render_line(y)
        number, cols, rows = p
        back = self.rich_style.bgcolor
        if y >= rows:
            return Strip.blank(self.size.width, Style(bgcolor=back))
        color = f"#{number:06x}"  # the text color carries the picture number
        cells = [Segment("".join(CELL + MARKS[y] + MARKS[x] for x in range(cols)), Style(color=color, bgcolor=back))]
        return Strip(cells, cols).adjust_cell_length(self.size.width, Style(bgcolor=back))


HEADINGS = {f"h{n}": type(f"Heading{n}", (Heading,), {"LEVEL": n, "__module__": __name__}) for n in range(1, 7)}


class Page(Markdown):
    BLOCKS = {**Markdown.BLOCKS, **HEADINGS}
