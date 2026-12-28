"""Tiles as in tmux: tabs side by side and below each other, with keyboard and mouse.

All documents are direct children of `Tiles`; only the layout gives them their places. So moving one
never rebuilds a widget, and a running Neovim simply moves along.
"""
from rich.segment import Segment
from rich.style import Style
from rich.text import Text
from textual import events
from textual.geometry import NULL_OFFSET, NULL_SPACING, Region, Size
from textual.layout import Layout, WidgetPlacement
from textual.message import Message
from textual.strip import Strip
from textual.widget import Widget
from textual.widgets import Static

SIDES = {"left": (True, True), "right": (True, False), "up": (False, True), "down": (False, False)}  # side by side?, before?
MIN = (12, 4)


class Pane:
    def __init__(self):
        self.docs: list[tuple] = []
        self.active: tuple | None = None
        self.bar = TabBar(self)
        self.hint = Hint("Choose a note or file on the left, or search with Ctrl+P.")


class Split:
    def __init__(self, across: bool, kids: list):
        self.across, self.kids, self.weights = across, kids, [1.0] * len(kids)


class Hint(Static, can_focus=True):
    pass


class TabBar(Widget):
    """A row with the tabs of a tile."""

    class Picked(Message):
        def __init__(self, doc: tuple, close: bool):
            super().__init__()
            self.doc, self.close = doc, close

    class Dropped(Message):
        def __init__(self, doc: tuple, pane: Pane, side: str | None):
            super().__init__()
            self.doc, self.pane, self.side = doc, pane, side

    def __init__(self, pane: Pane):
        super().__init__()
        self.pane = pane
        self.spots: list[tuple[int, int, tuple]] = []
        self.held = None
        self.dragging = False

    def render(self) -> Text:
        theme, focused = self.app.current_theme, self.app.pane is self.pane
        names = {d: self.app.tab_title(d) for d in self.pane.docs}
        room, first = self.size.width - 2, 0
        if self.pane.active in self.pane.docs:  # the active tab stays visible
            upto = self.pane.docs.index(self.pane.active)
            while first < upto and sum(len(names[d]) + 5 for d in self.pane.docs[first:upto + 1]) > room:
                first += 1
        out, x, self.spots = Text(no_wrap=True), 0, []
        if first:
            out.append("‹ ", theme.primary)
            x = 2
        for d in self.pane.docs[first:]:
            label = f" {names[d]} × "
            active = d == self.pane.active
            style = f"bold {theme.background} on {theme.primary}" if active and focused else f"bold {theme.foreground} on {theme.variables['chosen']}" if active else theme.variables["muted"]
            out.append(label, style).append(" ")
            width = Text(label).cell_len
            self.spots.append((x, x + width, d))
            x += width + 1
        return out

    def spot(self, x: int):
        return next((s for s in self.spots if s[0] <= x < s[1]), None)

    def on_mouse_down(self, event: events.MouseDown):
        if spot := self.spot(event.x):
            self.held, self.dragging = spot, False
            self.capture_mouse()

    def on_mouse_move(self, event: events.MouseMove):
        if self.held and (self.dragging or event.y != 0 or not self.held[0] - 2 <= event.x < self.held[1] + 2):
            self.dragging = True
            self.parent.aim(event.screen_x, event.screen_y)

    def on_mouse_up(self, event: events.MouseUp):
        self.capture_mouse(False)
        held, self.held = self.held, None
        if held and self.dragging:
            target = self.parent.aim(event.screen_x, event.screen_y)
            self.parent.aim(-1, -1)
            if target:
                self.post_message(self.Dropped(held[2], *target))
        elif held:
            self.post_message(self.Picked(held[2], event.button == 2 or held[1] - 3 <= event.x < held[1] - 1))


class TileLayout(Layout):
    name = "tiles"

    # Cited in [[Development/Terminal interface internals]]
    def arrange(self, parent, children, size, greedy=True):
        parent.pre_layout(self)
        regions, _ = parent.regions(size)
        out = []
        for child in children:
            region = parent.target if child is parent.marker else parent.place(child, regions)
            if region:
                out.append(WidgetPlacement(region, NULL_OFFSET, NULL_SPACING, child, 10 if child is parent.marker else 0))
        return out

    def get_content_width(self, widget, container, viewport):
        return container.width

    def get_content_height(self, widget, container, viewport, width):
        return container.height


class Tiles(Widget):
    def __init__(self):
        super().__init__()
        self.root: Pane | Split = Pane()
        self.bodies: dict[tuple, Widget] = {}
        self.marker = Static(id="marker")
        self.marker.display = False
        self.target: Region | None = None
        self.held = None
        self.tiling = TileLayout()

    @property
    def layout(self) -> Layout:
        return self.tiling

    def compose(self):
        yield self.root.bar
        yield self.root.hint
        yield self.marker

    # ---- Tree

    def panes(self, node=None) -> list[Pane]:
        node = node or self.root
        return [node] if isinstance(node, Pane) else [p for k in node.kids for p in self.panes(k)]

    def pane_of(self, doc: tuple) -> Pane | None:
        return next((p for p in self.panes() if doc in p.docs), None)

    def parent_of(self, child, node=None) -> Split | None:
        node = node or self.root
        if isinstance(node, Pane):
            return None
        return node if child in node.kids else next((s for k in node.kids if (s := self.parent_of(child, k))), None)

    async def split(self, pane: Pane, side: str) -> Pane:
        across, before = SIDES[side]
        new, parent = Pane(), self.parent_of(pane)
        if parent is None or parent.across != across:
            inner = Split(across, [pane])
            if parent is None:
                self.root = inner
            else:
                parent.kids[parent.kids.index(pane)] = inner
            parent = inner
        at = parent.kids.index(pane)
        # The new tile takes half of the old one and nothing from the others.
        parent.weights[at] /= 2
        parent.kids.insert(at + (not before), new)
        parent.weights.insert(at, parent.weights[at])
        await self.mount(new.bar, new.hint)
        self.sync()
        return new

    async def remove_pane(self, pane: Pane):
        parent = self.parent_of(pane)
        if parent is None:
            return
        at = parent.kids.index(pane)
        parent.weights[at - 1 if at else 1] += parent.weights[at]
        del parent.kids[at], parent.weights[at]
        if len(parent.kids) == 1:
            only, above = parent.kids[0], self.parent_of(parent)
            if above is None:
                self.root = only
            else:
                i = above.kids.index(parent)
                if isinstance(only, Split) and only.across == above.across:  # same direction: flatten
                    share = above.weights[i] / sum(only.weights)
                    above.kids[i:i + 1], above.weights[i:i + 1] = only.kids, [w * share for w in only.weights]
                else:
                    above.kids[i] = only
        await pane.bar.remove()
        await pane.hint.remove()
        self.sync()

    # ---- Places

    def regions(self, size: Size):
        """({tile: place}, [(split, number, gap, place of the split)])"""
        found, gaps = {}, []

        def walk(node, r: Region):
            if isinstance(node, Pane):
                found[node] = r
                return
            room = (r.width if node.across else r.height) - len(node.kids) + 1
            at, total, used = r.x if node.across else r.y, sum(node.weights), 0.0
            for i, (kid, w) in enumerate(zip(node.kids, node.weights)):
                length = max(0, round((used + w) / total * room) - round(used / total * room))
                used += w
                walk(kid, Region(at, r.y, length, r.height) if node.across else Region(r.x, at, r.width, length))
                at += length
                if i < len(node.kids) - 1:
                    gaps.append((node, i, Region(at, r.y, 1, r.height) if node.across else Region(r.x, at, r.width, 1), r))
                    at += 1
        walk(self.root, Region(0, 0, size.width, size.height))
        return found, gaps

    def place(self, child: Widget, regions: dict) -> Region | None:
        for pane, r in regions.items():
            if child is pane.bar:
                return Region(r.x, r.y, r.width, min(1, r.height))
            if child is pane.hint or (pane.active and child is self.bodies.get(pane.active)):
                return Region(r.x, r.y + 1, r.width, max(0, r.height - 1))
        return None

    def sync(self):
        for pane in self.panes():
            pane.hint.display = pane.active is None
            for d in pane.docs:
                if body := self.bodies.get(d):
                    body.display = d == pane.active
            pane.bar.refresh()
        self.rearrange()

    def rearrange(self):
        self._clear_arrangement_cache()  # the tree has changed, Textual doesn't know about that
        self.refresh(layout=True)

    def neighbour(self, pane: Pane, side: str) -> Pane | None:
        regions, _ = self.regions(self.size)
        r = regions[pane]
        across, before = SIDES[side]

        def gap(o: Region):
            if across:
                return (r.x - o.right if before else o.x - r.right), min(r.bottom, o.bottom) - max(r.y, o.y)
            return (r.y - o.bottom if before else o.y - r.bottom), min(r.right, o.right) - max(r.x, o.x)
        near = [(d, -shared, i, p) for i, (p, o) in enumerate(regions.items()) if p is not pane and (g := gap(o)) and (d := g[0]) >= 0 and (shared := g[1]) > 0]
        return min(near)[3] if near else None

    def grow(self, pane: Pane, by: float):
        parent = self.parent_of(pane)
        if parent is None:
            return
        at = parent.kids.index(pane)
        self.shift(parent, at if at < len(parent.kids) - 1 else at - 1, by if at < len(parent.kids) - 1 else -by)

    def shift(self, node: Split, i: int, by: float):
        """Moves the border after number i by `by` (share of the split); both sides stay usable."""
        both, total = node.weights[i] + node.weights[i + 1], sum(node.weights)
        least = min(both / 2, 0.08 * total)
        node.weights[i] = min(max(node.weights[i] + by * total, least), both - least)
        node.weights[i + 1] = both - node.weights[i]
        self.rearrange()

    # ---- Mouse

    def aim(self, x: int, y: int) -> tuple[Pane, str | None] | None:
        """Shows where a dragged tab lands: at the edge as a new tile, otherwise inside the tile."""
        x, y = x - self.region.x, y - self.region.y
        regions, _ = self.regions(self.size)
        pane, r = next(((p, r) for p, r in regions.items() if r.contains(x, y)), (None, None))
        self.marker.display = pane is not None
        if pane is None:
            return None
        u, v = (x - r.x) / max(1, r.width), (y - r.y) / max(1, r.height)
        near, side = min((u, "left"), (1 - u, "right"), (v, "up"), (1 - v, "down"))
        half_w, half_h = r.width // 2, r.height // 2
        if near > 0.25 or y == r.y or (half_w if SIDES[side][0] else half_h) < MIN[not SIDES[side][0]]:
            side = None
        self.target = {None: r, "left": Region(r.x, r.y, half_w, r.height), "right": Region(r.right - half_w, r.y, half_w, r.height),
                       "up": Region(r.x, r.y, r.width, half_h), "down": Region(r.x, r.bottom - half_h, r.width, half_h)}[side]
        self.rearrange()
        return pane, side

    def on_mouse_down(self, event: events.MouseDown):
        if event.widget is self or event.widget is None:
            self.held = next((g for g in self.regions(self.size)[1] if g[2].contains(event.x, event.y)), None)
            if self.held:
                self.capture_mouse()

    def on_mouse_move(self, event: events.MouseMove):
        if self.held:
            node, i, _, r = self.held
            gap = next(g for g in self.regions(self.size)[1] if g[0] is node and g[1] == i)[2]
            by = (event.x - gap.x) / max(1, r.width) if node.across else (event.y - gap.y) / max(1, r.height)
            if by:
                self.shift(node, i, by)

    def on_mouse_up(self):
        if self.held:
            self.held = None
            self.capture_mouse(False)

    def render_line(self, y: int) -> Strip:
        """One cell stays free between the tiles; this line shines through there."""
        cells = [" "] * self.size.width
        for node, _, gap, _ in self.regions(self.size)[1]:
            if gap.y <= y < gap.bottom:
                for x in range(gap.x, min(gap.right, len(cells))):
                    cells[x] = "│" if node.across else "─"
        return Strip([Segment("".join(cells), self.rich_style + Style(color=self.app.current_theme.variables["high"]))], len(cells))
