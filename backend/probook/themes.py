"""The window's themes (crates/app/src/theme.rs) for the terminal, same order and colors."""
from textual.theme import Theme

# name, dark, surface, sidebar, card, highlighted, text, muted, accent, selection, third color, error, warning
_ROWS = [
    ("Dark", True, "141318", "1d1b20", "211f26", "36343b", "e6e0e9", "938f99", "cfbcff", "4a4458", "efb8c8", "ffb4ab", "ffb95e"),
    ("Midnight", True, "0e1116", "151a21", "1a2029", "2e3643", "e6e0e9", "8b929e", "a8c8ff", "2f3b4d", "efb8c8", "ffb4ab", "ffb95e"),
    ("Black", True, "000000", "0b0b0d", "111114", "26262b", "e6e0e9", "938f99", "cfbcff", "4a4458", "efb8c8", "ffb4ab", "ffb95e"),
    ("Nord", True, "2e3440", "323947", "3b4252", "4c566a", "eceff4", "8e98ab", "88c0d0", "56617a", "b48ead", "e08a92", "ebcb8b"),
    ("Light", False, "fef7ff", "f7f2fa", "f3edf7", "e6e0e9", "1d1b20", "79747e", "6750a4", "e8def8", "7d5260", "b3261e", "8a5100"),
    ("Paper", False, "fbf7ef", "f5f0e6", "efe9dc", "e0d8c7", "2b2722", "8a8173", "2f6b5a", "dfe5d2", "8a4b6a", "b3261e", "8a5100"),
    ("Solarized Light", False, "fdf6e3", "f7f0dc", "eee8d5", "ddd6bf", "073642", "93a1a1", "1f6fb0", "e4e0c8", "5a5fb0", "b9302d", "946a00"),
    ("Rosé", True, "1a1517", "221b1f", "2a2127", "40343c", "f0dfe5", "a08c96", "ffb1c8", "5a3f4a", "f5b78e", "ffb4ab", "ffb95e"),
    ("Glass", True, "0b0d14", "10131c", "151925", "272d3d", "e6e0e9", "8d90a0", "b4c5ff", "2f3750", "efb8c8", "ffb4ab", "ffb95e"),
]
NAMES = [r[0] for r in _ROWS]


def theme(index: int, accent=None) -> Theme:
    row = _ROWS[index if 0 <= index < len(_ROWS) else 0]
    name, dark = row[:2]
    bg, side, card, high, text, muted, primary, selected, third, error, warn = (f"#{c}" for c in row[2:])
    if isinstance(accent, list) and len(accent) == 3 and all(isinstance(c, int) and 0 <= c < 256 for c in accent):
        primary = "#%02x%02x%02x" % tuple(accent)
    return Theme(
        name=f"probook-{index}", dark=dark, primary=primary, secondary=third, accent=primary, foreground=text, background=bg,
        surface=side, panel=card, success="#7fd1a0" if dark else "#1f7a45", warning=warn, error=error,
        variables={"scrollbar": high, "scrollbar-hover": muted, "scrollbar-active": primary, "scrollbar-background": bg, "scrollbar-background-hover": bg,
                   "scrollbar-background-active": bg, "scrollbar-corner-color": bg, "muted": muted, "chosen": selected, "high": high, "border": high, "border-blurred": high, "footer-background": side, "footer-key-foreground": primary,
                   "block-cursor-background": selected, "block-cursor-foreground": text, "block-cursor-blurred-background": selected,
                   "block-cursor-blurred-foreground": text, "input-selection-background": f"{primary} 35%"})
