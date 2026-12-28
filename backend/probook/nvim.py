"""Neovim as the editor in a tile, through its RPC interface (`nvim --embed`) instead of a terminal emulator.

Neovim loads the person's configuration. But ProBook does the saving: `:w` reports here, so that
simultaneous changes by other programs are merged instead of overwritten.
"""
import asyncio
import difflib
import os
import shutil
from pathlib import Path

import msgpack
from rich.segment import Segment
from rich.style import Style
from textual import events
from textual.geometry import Offset
from textual.message import Message
from textual.strip import Strip
from textual.widget import Widget

SETUP = """
local chan, path, line, look, colors = ...
local function setup()
  local buf = vim.fn.bufadd(path)
  vim.fn.bufload(buf)
  if vim.api.nvim_get_current_buf() ~= buf then vim.api.nvim_set_current_buf(buf) end
  vim.g.probook_buf = buf
  local function send(first, last, lines) vim.rpcnotify(chan, 'pb_lines', first, last, lines) end
  local function all() return vim.api.nvim_buf_get_lines(buf, 0, -1, false) end
  vim.api.nvim_buf_attach(buf, false, {
    on_lines = function(_, _, _, first, last, new) if not vim.g.probook_quiet then send(first, last, vim.api.nvim_buf_get_lines(buf, first, new, false)) end end,
    on_reload = function() send(0, -1, all()) end,
  })
  local group = vim.api.nvim_create_augroup('probook', {})
  vim.api.nvim_create_autocmd('BufWriteCmd', { group = group, buffer = buf, nested = true, callback = function(a)
    local target = vim.fn.fnamemodify(a.match, ':p')
    if target ~= path then  -- :w other-name
      if vim.fn.filereadable(target) == 1 and vim.v.cmdbang == 0 then
        vim.notify('File exists (add ! to override)', vim.log.levels.ERROR)
      else
        vim.fn.writefile(all(), target)
      end
      return
    end
    vim.api.nvim_exec_autocmds('BufWritePre', { buffer = buf, modeline = false })
    vim.rpcnotify(chan, 'pb_save')
    vim.bo[buf].modified = false
    vim.api.nvim_exec_autocmds('BufWritePost', { buffer = buf, modeline = false })
  end })
  -- ProBook itself brings in what others write to the file.
  vim.api.nvim_create_autocmd('FileChangedShell', { group = group, buffer = buf, callback = function() vim.v.fcs_choice = '' end })
  vim.api.nvim_create_autocmd({ 'CursorMoved', 'CursorMovedI' }, { group = group, buffer = buf, callback = function()
    vim.rpcnotify(chan, 'pb_cursor', vim.api.nvim_win_get_cursor(0)[1] - 1)
  end })
  if line > 0 then
    pcall(vim.api.nvim_win_set_cursor, 0, { line, 0 })
    vim.cmd('normal! zz')
  end
  if look then loadstring(look)(colors) end
  vim.rpcnotify(chan, 'pb_ready', all(), vim.bo[buf].fileformat, vim.bo[buf].eol)
end
if vim.v.vim_did_enter == 1 then setup() else vim.api.nvim_create_autocmd('VimEnter', { once = true, nested = true, callback = function() vim.schedule(setup) end }) end
"""
# The look of ProBook, as long as no color scheme of the person's own is loaded. Options they set stay.
LOOK = """
local c = ...
if vim.g.colors_name and vim.g.colors_name ~= 'probook' then return false end
vim.g.colors_name = nil  -- otherwise 'background' loads the color scheme again
vim.o.background = c.dark and 'dark' or 'light'
local groups = {
  Normal = { fg = c.text }, NormalNC = { fg = c.text }, NonText = { fg = c.high }, EndOfBuffer = { fg = c.high }, Whitespace = { fg = c.high },
  SignColumn = {}, FoldColumn = { fg = c.muted }, Folded = { fg = c.muted, bg = c.card }, LineNr = { fg = c.muted }, CursorLine = { bg = c.side },
  CursorLineNr = { fg = c.primary, bg = c.side, bold = true }, CursorLineSign = { bg = c.side }, ColorColumn = { bg = c.side }, WinSeparator = { fg = c.high },
  Visual = { bg = c.selected }, Search = { bg = c.selected, fg = c.text }, CurSearch = { bg = c.primary, fg = c.bg }, IncSearch = { bg = c.primary, fg = c.bg },
  MatchParen = { fg = c.primary, bold = true, underline = true }, Directory = { fg = c.primary }, Title = { fg = c.primary, bold = true },
  StatusLine = { fg = c.text, bg = c.card }, StatusLineNC = { fg = c.muted, bg = c.side }, ProBookMode = { fg = c.bg, bg = c.primary, bold = true }, ProBookDim = { fg = c.muted, bg = c.card },
  TabLine = { fg = c.muted, bg = c.side }, TabLineSel = { fg = c.text, bg = c.selected, bold = true }, TabLineFill = { bg = c.side },
  NormalFloat = { fg = c.text, bg = c.card }, FloatBorder = { fg = c.muted, bg = c.card }, FloatTitle = { fg = c.primary, bg = c.card, bold = true },
  Pmenu = { fg = c.text, bg = c.card }, PmenuSel = { fg = c.text, bg = c.selected }, PmenuSbar = { bg = c.card }, PmenuThumb = { bg = c.high },
  ModeMsg = { fg = c.muted }, MoreMsg = { fg = c.primary }, Question = { fg = c.primary }, ErrorMsg = { fg = c.error }, WarningMsg = { fg = c.warn },
  DiagnosticError = { fg = c.error }, DiagnosticWarn = { fg = c.warn }, DiagnosticInfo = { fg = c.primary }, DiagnosticHint = { fg = c.muted }, DiagnosticOk = { fg = c.green },
  Added = { fg = c.green }, Changed = { fg = c.warn }, Removed = { fg = c.error },
  Comment = { fg = c.comment, italic = true }, String = { fg = c.string }, Number = { fg = c.number }, Constant = { fg = c.number }, Keyword = { fg = c.keyword }, Statement = { fg = c.keyword },
  Type = { fg = c.type }, Function = { fg = c.func }, Identifier = { fg = c.text }, Operator = { fg = c.operator }, PreProc = { fg = c.keyword }, Special = { fg = c.operator },
  Delimiter = { fg = c.text }, Todo = { fg = c.warn, bold = true }, Underlined = { fg = c.primary, underline = true }, Error = { fg = c.error },
  ['@variable'] = { fg = c.text }, ['@markup.link'] = { fg = c.primary }, ['@markup.link.label'] = { fg = c.primary }, ['@markup.link.url'] = { fg = c.muted, underline = true },
  ['@markup.raw'] = { fg = c.string }, ['@markup.raw.block'] = {}, ['@markup.quote'] = { fg = c.muted }, ['@markup.list'] = { fg = c.primary }, ['@markup.strong'] = { bold = true },
  ['@markup.italic'] = { italic = true }, ['@markup.heading'] = { fg = c.primary, bold = true }, ['@punctuation.special.markdown'] = { fg = c.muted },
  markdownHeadingDelimiter = { fg = c.muted }, markdownUrl = { fg = c.muted, underline = true }, markdownCode = { fg = c.string },
}
for name, value in pairs(groups) do vim.api.nvim_set_hl(0, name, value) end
vim.g.colors_name = 'probook'
if _G.ProBookStatus then return true end
local modes = { n = 'NORMAL', i = 'INSERT', v = 'VISUAL', V = 'V-LINE', ['\\22'] = 'V-BLOCK', R = 'REPLACE', c = 'COMMAND', s = 'SELECT', S = 'SELECT', t = 'TERMINAL' }
function _G.ProBookStatus()
  local mode = tonumber(vim.g.actual_curwin) == vim.api.nvim_get_current_win() and '%#ProBookMode# ' .. (modes[vim.fn.mode()] or 'NORMAL') .. ' %*' or ''
  return mode .. ' %t%( %m%r%)%=%#ProBookDim#%{&filetype}  %l:%c  %P '
end
local function default(name, value)
  if not vim.api.nvim_get_option_info2(name, {}).was_set then vim.o[name] = value end
end
if not vim.api.nvim_get_option_info2('statusline', {}).was_set then
  default('showmode', false)
  vim.o.statusline = '%{%v:lua.ProBookStatus()%}'
end
default('number', true)
default('cursorline', true)
default('signcolumn', 'yes')
default('linebreak', true)
default('breakindent', true)
default('scrolloff', 4)
default('fillchars', 'eob: ')
return true
"""
NAMES = {"escape": "Esc", "enter": "CR", "backspace": "BS", "tab": "Tab", "delete": "Del", "insert": "Insert", "up": "Up", "down": "Down", "left": "Left",
         "right": "Right", "home": "Home", "end": "End", "pageup": "PageUp", "pagedown": "PageDown", "space": "Space", "@": "Space",
         **{f"f{n}": f"F{n}" for n in range(1, 25)}}
MODIFIERS = {"ctrl": "C", "alt": "M", "shift": "S", "super": "D", "meta": "M"}
EOLS = {"unix": "\n", "dos": "\r\n", "mac": "\r"}


def palette(theme) -> dict:
    """Colors of the theme; those for code come from Pygments, as on the citation cards."""
    from pygments import token as t
    from pygments.styles import get_style_by_name
    style, v = get_style_by_name("monokai" if theme.dark else "friendly"), theme.variables
    code = {name: f"#{style.style_for_token(kind)['color'] or theme.foreground[1:]}" for name, kind in {
        "comment": t.Comment, "string": t.String, "number": t.Number, "keyword": t.Keyword, "type": t.Name.Class, "func": t.Name.Function, "operator": t.Operator}.items()}
    return {**code, "dark": theme.dark, "bg": theme.background, "side": theme.surface, "card": theme.panel, "high": v["high"], "text": theme.foreground, "muted": v["muted"],
            "primary": theme.primary, "selected": v["chosen"], "error": theme.error, "warn": theme.warning, "green": theme.success}


def available() -> bool:
    return shutil.which("nvim") is not None


def keycode(key: str, character: str | None) -> str | None:
    """Textual's key name in Neovim's notation: ctrl+w → <C-w>."""
    *mods, name = key.split("+")
    if character and character.isprintable() and not {"ctrl", "alt", "super", "meta"} & set(mods):
        return "<lt>" if character == "<" else character
    if name in NAMES:
        name = NAMES[name]
    elif len(name) > 1:  # e.g. ctrl+left_square_bracket
        from textual.keys import _character_to_key
        name = next((c for n in range(33, 127) if _character_to_key(c := chr(n)) == name), None)
        if name is None:
            return None
        name = "lt" if name == "<" else name
    prefix = "".join(MODIFIERS[m] + "-" for m in mods if m in MODIFIERS)
    return f"<{prefix}{name}>" if prefix or len(name) > 1 else name


class NvimView(Widget, can_focus=True):
    """Draws Neovim's grid and mirrors the text of the buffer without having to ask for it first."""

    class Edited(Message):
        pass

    class Write(Message):
        pass

    class Ended(Message):
        def __init__(self, ready: bool):
            super().__init__()
            self.ready = ready

    def __init__(self, path: Path, text: str, cwd: Path):
        super().__init__()
        self.path, self.cwd = path, cwd
        self.source = text  # holds until Neovim is running
        self.lines: list[str] | None = None
        self.eol, self.last = "\n", True
        self.read_only = False
        self.row = 0
        self.line = 0
        self.process = None
        self.reader = None
        self.calls: dict[int, asyncio.Future] = {}
        self.count = 0
        self.grid: list[list[tuple[str, int]]] = []
        self.styles_by_id: dict[int, Style] = {}
        self.defaults = (None, None)
        self.cursor = (0, 0)
        self.shapes: list[dict] = []
        self.shape, self.blinks = "block", False
        self.attributes: dict[int, dict] = {}

    # ---- The same interface as the built-in editor

    @property
    def text(self) -> str:
        if self.lines is None:
            return self.source
        text = self.eol.join(self.lines)
        return text + self.eol if self.last and text else text

    @property
    def cursor_row(self) -> int:
        return self.row

    def goto(self, line: int):
        self.line = line
        if self.lines is not None:
            self.notify_nvim("nvim_exec_lua", "pcall(vim.api.nvim_win_set_cursor, 0, {..., 0}); vim.cmd('normal! zz')", [line])

    # Cited in [[Development/Terminal interface internals]]
    def adopt(self, text: str):
        """Replaces only the changed lines: cursor, marks and undo survive.

        The mirror shows the new text at once. Neovim doesn't report these changes one by one (they would
        count twice), it sends the whole text afterwards; that also evens out simultaneous typing.
        """
        if self.lines is None:
            self.source = text
            return
        new = text.split(self.eol)
        self.last = new[-1] == "" and len(new) > 1
        if self.last:
            new.pop()
        ops = difflib.SequenceMatcher(None, self.lines, new, False).get_opcodes()
        edits = [[a, b, new[c:d]] for tag, a, b, c, d in reversed(ops) if tag != "equal"]
        self.lines = new
        self.notify_nvim("nvim_exec_lua", """
            local b = vim.g.probook_buf
            vim.g.probook_quiet = true
            for _, e in ipairs(...) do pcall(vim.api.nvim_buf_set_lines, b, e[1], e[2], false, e[3]) end
            vim.g.probook_quiet = false
            vim.bo[b].modified = false
            vim.rpcnotify(vim.api.nvim_list_uis()[1].chan, 'pb_lines', 0, -1, vim.api.nvim_buf_get_lines(b, 0, -1, false))""", [edits])

    def insert_after(self, row: int, block: str):
        self.notify_nvim("nvim_exec_lua", "local r, l = ...; vim.api.nvim_buf_set_lines(vim.g.probook_buf, r + 1, r + 1, false, l)", [row, ["", block, ""]])

    def saved(self):
        self.notify_nvim("nvim_exec_lua", "vim.bo[vim.g.probook_buf].modified = false", [])

    def selection_rows(self) -> tuple[int, int]:
        return self.row, self.row

    async def unsaved_elsewhere(self) -> list[str]:
        """Other files that are open in this Neovim and not saved."""
        if self.process is None or self.lines is None:
            return []
        try:
            return await asyncio.wait_for(self.request("nvim_exec_lua", """
                local out = {}
                for _, b in ipairs(vim.fn.getbufinfo({bufmodified = 1})) do
                  if b.bufnr ~= vim.g.probook_buf and vim.bo[b.bufnr].buftype == '' then table.insert(out, b.name ~= '' and b.name or '[No Name]') end
                end
                return out""", []), 1.5) or []
        except (asyncio.TimeoutError, RuntimeError):
            return []

    # ---- Process and protocol

    async def on_resize(self, event: events.Resize):
        w, h = self.size
        if w < 2 or h < 2:
            return
        if self.process is None:
            await self.start(w, h)
        else:
            self.notify_nvim("nvim_ui_try_resize", w, h)

    async def start(self, w: int, h: int):
        env = {k: v for k, v in os.environ.items() if k not in ("NVIM", "VIRTUAL_ENV", "PYTHONPATH")}
        try:
            # -n: no swap file, whose question would block the start.
            self.process = await asyncio.create_subprocess_exec("nvim", "--embed", "-n", "--", str(self.path), cwd=self.cwd, env=env, stdin=asyncio.subprocess.PIPE,
                                                                stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
        except OSError:
            self.post_message(self.Ended(False))
            return
        self.reader = asyncio.create_task(self.read())
        self.notify_nvim("nvim_ui_attach", w, h, {"rgb": True, "ext_linegrid": True, "ext_termcolors": True})
        self.notify_nvim("nvim_exec_lua", "local chan = vim.api.nvim_list_uis()[1].chan; return loadstring((select(1, ...)))(chan, select(2, ...))", [SETUP, str(self.path), self.line, LOOK, palette(self.app.current_theme)])

    def send(self, message: list):
        if self.process and self.process.returncode is None and not self.process.stdin.is_closing():
            self.process.stdin.write(msgpack.packb(message, unicode_errors="surrogateescape"))

    def notify_nvim(self, method: str, *args):
        self.send([2, method, list(args)])

    async def request(self, method: str, *args):
        self.count += 1
        future = self.calls[self.count] = asyncio.get_running_loop().create_future()
        self.send([0, self.count, method, list(args)])
        return await future

    async def read(self):
        # Neovim sends lines as bytes; invalid UTF-8 must not end the connection.
        unpacker = msgpack.Unpacker(raw=False, unicode_errors="surrogateescape", ext_hook=lambda code, data: None, strict_map_key=False)
        while data := await self.process.stdout.read(65536):
            unpacker.feed(data)
            for m in unpacker:
                if m[0] == 1:
                    future = self.calls.pop(m[1], None)
                    if future and not future.done():
                        future.set_exception(RuntimeError(str(m[2]))) if m[2] else future.set_result(m[3])
                elif m[0] == 2:
                    self.handle(m[1], m[2])
                elif m[0] == 0:
                    self.send([1, m[1], "not supported", None])
        for future in self.calls.values():
            if not future.done():
                future.set_exception(RuntimeError("Neovim ended"))
        await self.process.wait()
        self.post_message(self.Ended(self.lines is not None))

    def handle(self, method: str, args: list):
        if method == "redraw":
            for name, *calls in args:
                if draw := getattr(self, f"ui_{name}", None):
                    for call in calls:
                        draw(*call)
        elif method == "pb_lines" and self.lines is not None:
            first, last, new = args
            if self.lines[first:last if last >= 0 else None] != new:
                self.lines[first:last if last >= 0 else None] = new
                self.post_message(self.Edited())
        elif method == "pb_save":
            self.post_message(self.Write())
        elif method == "pb_cursor":
            self.row = args[0]
        elif method == "pb_ready":
            self.lines, self.eol, self.last = args[0], EOLS.get(args[1], "\n"), args[2]
            if self.line:  # may have arrived during the start
                self.row = min(self.line, len(self.lines)) - 1
                self.goto(self.line)
            self.post_message(self.Edited())

    async def stop(self):
        if self.process and self.process.returncode is None:
            self.notify_nvim("nvim_command", "qa!")
            try:
                await asyncio.wait_for(self.process.wait(), 1.5)
            except asyncio.TimeoutError:
                self.process.kill()
                await self.process.wait()
        if self.reader:
            self.reader.cancel()

    async def on_unmount(self):
        await self.stop()

    # ---- Grid (:help ui-linegrid)

    def ui_grid_resize(self, _, w, h):
        old = self.grid
        self.grid = [[old[y][x] if y < len(old) and x < len(old[y]) else (" ", 0) for x in range(w)] for y in range(h)]

    def ui_grid_clear(self, _):
        self.grid = [[(" ", 0)] * len(row) for row in self.grid]

    def ui_grid_line(self, _, row, col, cells, *_wrap):
        line, style = self.grid[row], 0
        for text, *more in cells:
            if more:
                style = more[0]
            for _ in range(more[1] if len(more) > 1 else 1):
                line[col] = (text, style)
                col += 1

    def ui_grid_scroll(self, _, top, bottom, left, right, rows, _cols):
        span = range(top, bottom - rows) if rows > 0 else range(bottom - 1, top - rows - 1, -1)
        for y in span:
            self.grid[y][left:right] = self.grid[y + rows][left:right]

    def ui_grid_cursor_goto(self, _, row, col):
        self.cursor = (row, col)

    def ui_mode_info_set(self, _, shapes):
        self.shapes = shapes

    def ui_mode_change(self, _, index):
        mode = self.shapes[index] if index < len(self.shapes) else {}
        self.shape, self.blinks = mode.get("cursor_shape", "block"), bool(mode.get("blinkon"))

    def ui_default_colors_set(self, fg, bg, *_):
        self.defaults = tuple(f"#{c:06x}" if c >= 0 else None for c in (fg, bg))
        self.styles_by_id = {}

    def ui_hl_attr_define(self, number, attr, *_):
        self.attributes[number] = attr
        self.styles_by_id.pop(number, None)

    def ui_flush(self):
        self.refresh()

    def recolor(self):
        """After a change of theme."""
        self.styles_by_id = {}
        if self.lines is not None:
            self.notify_nvim("nvim_exec_lua", LOOK, [palette(self.app.current_theme)])
        self.refresh()

    def style(self, number: int) -> Style:
        if number not in self.styles_by_id:
            # What Neovim leaves open (transparent background) shows the ProBook theme.
            theme = self.app.current_theme
            defaults = (self.defaults[0] or theme.foreground, self.defaults[1] or theme.background)
            a = self.attributes.get(number, {})
            fg, bg = (f"#{a[k]:06x}" if a.get(k, -1) >= 0 else default for k, default in zip(("foreground", "background"), defaults))
            if a.get("reverse"):
                fg, bg = bg, fg
            self.styles_by_id[number] = Style(color=fg, bgcolor=bg, bold=a.get("bold"), italic=a.get("italic"), strike=a.get("strikethrough"),
                                              underline=any(a.get(k) for k in ("underline", "undercurl", "underdouble", "underdotted", "underdashed")) or None)
        return self.styles_by_id[number]

    def render_line(self, y: int) -> Strip:
        if y >= len(self.grid):
            return Strip.blank(self.size.width)
        out, run, last = [], [], None
        for x, (text, number) in enumerate(self.grid[y]):
            style = self.style(number)
            if self.has_focus and self.shape == "block" and (y, x) == self.cursor:
                style += Style(reverse=True)
            if style != last and run:
                out.append(Segment("".join(run), last))
                run = []
            last = style
            run.append(text)
        if run:
            out.append(Segment("".join(run), last))
        return Strip(out).adjust_cell_length(self.size.width, self.style(0))

    # Cited in [[Development/Terminal interface internals]]
    def caret(self) -> tuple[Offset, int] | None:
        """Position and shape (DECSCUSR) for the terminal's cursor. A cell can't draw a bar or an underline."""
        row, col = self.cursor
        if self.shape == "block" or not self.region.size or row >= self.size.height or col >= self.size.width:
            return None
        return self.content_region.offset + (col, row), (6 if self.shape == "vertical" else 4) - self.blinks

    def on_focus(self):
        self.notify_nvim("nvim_ui_set_focus", True)

    def on_blur(self):
        self.notify_nvim("nvim_ui_set_focus", False)

    # ---- Input

    async def _on_key(self, event: events.Key):
        event.stop()
        event.prevent_default()
        if code := keycode(event.key, event.character):
            self.notify_nvim("nvim_input", code)

    def on_paste(self, event: events.Paste):
        event.stop()
        self.notify_nvim("nvim_paste", event.text, True, -1)

    def mouse(self, event, button: str, action: str):
        event.stop()
        mods = "".join(m for m, on in (("C", event.ctrl), ("S", event.shift), ("A", event.meta)) if on)
        self.notify_nvim("nvim_input_mouse", button, action, mods, 0, max(0, event.y), max(0, event.x))

    BUTTONS = {1: "left", 2: "middle", 3: "right"}

    def on_mouse_down(self, event: events.MouseDown):
        self.capture_mouse()
        self.mouse(event, self.BUTTONS.get(event.button, "left"), "press")

    def on_mouse_up(self, event: events.MouseUp):
        self.capture_mouse(False)
        self.mouse(event, self.BUTTONS.get(event.button, "left"), "release")

    def on_mouse_move(self, event: events.MouseMove):
        if event.button:
            self.mouse(event, self.BUTTONS.get(event.button, "left"), "drag")

    def on_mouse_scroll_down(self, event: events.MouseScrollDown):
        self.mouse(event, "wheel", "down")

    def on_mouse_scroll_up(self, event: events.MouseScrollUp):
        self.mouse(event, "wheel", "up")
