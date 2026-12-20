"""Turn what the user did into command lines, and command lines into plain words.

Steps are stored on the 0-1000 grid of the screen (the grammar's norm1000
space, the one Qwen3-VL and Gemini point on), so a skill shown on one screen
size replays on another. Scroll amounts stay in pixels, as the grammar
defines them. Pure code: the Windows hooks (learn/teach_win.py) feed
`StepBuilder`; it runs and is tested on any OS.
"""

from __future__ import annotations

from dataclasses import dataclass, field

from ..commands import COORD_VERBS, GRID, Command, format_command, parse_line, quote
from .store import looks_secret

SECRET_STEP = "# the user typed a password or secret here; SkyRush never types it"
DOUBLE_CLICK_S = 0.5
DOUBLE_CLICK_PX = 6
MAX_TYPED = 400


def _grid(v: float, size: float) -> int:
    return max(0, min(GRID, round(v / size * GRID))) if size > 0 else 0


def to_grid(line: str, width: int, height: int) -> str | None:
    """A pixel line of a `width` x `height` frame, as a grid line. Lines
    without a place (type, press, wait) come back as they are; a line the
    grammar does not accept comes back as None."""
    cmd = parse_line(line, width=width, height=height)
    if not isinstance(cmd, Command):
        return None
    if cmd.verb not in COORD_VERBS:
        return cmd.raw
    a = dict(cmd.args)
    for kx, ky in (("x", "y"), ("x1", "y1"), ("x2", "y2")):
        if kx in a:
            a[kx], a[ky] = _grid(a[kx], width), _grid(a[ky], height)
    out = Command(cmd.verb, a, cmd.raw, cmd.index)
    return format_command(out)


def describe(line: str) -> str:
    """A grid line in words for the planner prompt: places as percentages
    of the screen, so it reads the same in any coordinate space."""
    if line.startswith("#"):
        return line.lstrip("# ")
    cmd = parse_line(line, width=GRID + 1, height=GRID + 1)
    if not isinstance(cmd, Command) or cmd.verb not in COORD_VERBS:
        return line

    def at(x, y):
        return f"{round(x / 10)}% across, {round(y / 10)}% down"

    a = cmd.args
    if cmd.verb == "drag":
        return f"drag from {at(a['x1'], a['y1'])} to {at(a['x2'], a['y2'])}"
    if cmd.verb == "scroll":
        way = "down" if a["dy"] > 0 else "up" if a["dy"] < 0 else "sideways"
        return f"scroll {way} at {at(a['x'], a['y'])}"
    if cmd.verb == "click":
        kind = "right-click" if a.get("button") == "right" else "click"
        return f"{kind} at {at(a['x'], a['y'])}"
    return f"{cmd.verb} at {at(a['x'], a['y'])}"


@dataclass
class Screen:
    """Where the recorded display sits in global pixels."""

    x: float
    y: float
    width: float
    height: float

    def grid(self, gx: float, gy: float) -> tuple[int, int] | None:
        lx, ly = gx - self.x, gy - self.y
        if not (0 <= lx < self.width and 0 <= ly < self.height):
            return None
        return _grid(lx, self.width), _grid(ly, self.height)


@dataclass
class StepBuilder:
    """Collects a demonstration as grid command lines."""

    screen: Screen
    steps: list[str] = field(default_factory=list)
    apps: list[str] = field(default_factory=list)
    _typed: list[str] = field(default_factory=list)
    _typed_secret: bool = False
    _last_click: tuple[float, float, float] | None = None  # time, global x, y
    _scroll: tuple[int, int, int] | None = None  # grid x, y, accumulated dy px
    skipped: int = 0  # events outside the recorded screen

    # -------------------------------------------------------------- typing
    def _flush_typing(self) -> None:
        if not self._typed:
            return
        text = "".join(self._typed)
        self._typed = []
        secret, self._typed_secret = self._typed_secret, False
        if secret or looks_secret(text):
            if not self.steps or self.steps[-1] != SECRET_STEP:
                self.steps.append(SECRET_STEP)
            return
        self.steps.append("type " + quote(text))

    def _flush_scroll(self) -> None:
        if self._scroll is None:
            return
        x, y, dy = self._scroll
        self._scroll = None
        if dy:
            self.steps.append(f"scroll {x} {y} 0 {dy}")

    def _flush(self) -> None:
        self._flush_typing()
        self._flush_scroll()

    def char(self, ch: str, secret: bool = False) -> None:
        """A printable character typed with no Ctrl, Alt or Windows key."""
        self._flush_scroll()
        if len(self._typed) >= MAX_TYPED:
            self._flush_typing()
        self._typed.append(ch)
        self._typed_secret = self._typed_secret or secret

    def backspace(self) -> None:
        if self._typed:
            self._typed.pop()
            return
        self.press("backspace")

    def press(self, combo: str) -> None:
        """A key or chord that is not plain text: enter, tab, ctrl+s, win."""
        self._flush()
        self.steps.append("press " + combo)

    # --------------------------------------------------------------- mouse
    def click(self, gx: float, gy: float, button: str = "left", t: float = 0.0) -> None:
        self._flush()
        point = self.screen.grid(gx, gy)
        if point is None:
            self.skipped += 1
            return
        x, y = point
        last = self._last_click
        if (
            button == "left"
            and last is not None
            and t - last[0] <= DOUBLE_CLICK_S
            and abs(gx - last[1]) <= DOUBLE_CLICK_PX
            and abs(gy - last[2]) <= DOUBLE_CLICK_PX
            and self.steps
            and self.steps[-1].startswith("click ")
        ):
            self.steps[-1] = f"double {x} {y}"
            self._last_click = None
            return
        self._last_click = (t, gx, gy) if button == "left" else None
        self.steps.append(f"click {x} {y}" + (" right" if button == "right" else ""))

    def drag(self, gx1: float, gy1: float, gx2: float, gy2: float) -> None:
        self._flush()
        a, b = self.screen.grid(gx1, gy1), self.screen.grid(gx2, gy2)
        if a is None or b is None:
            self.skipped += 1
            return
        self._last_click = None
        self.steps.append(f"drag {a[0]} {a[1]} {b[0]} {b[1]}")

    def wheel(self, gx: float, gy: float, delta: int) -> None:
        """One wheel event; `delta` as Windows reports it (120 = one notch away from the user)."""
        self._flush_typing()
        point = self.screen.grid(gx, gy)
        if point is None:
            self.skipped += 1
            return
        dy = -int(delta)  # one notch = 120 px, the grammar's notch (instant.NOTCH_PX)
        if self._scroll is not None and abs(self._scroll[0] - point[0]) <= 20 and abs(self._scroll[1] - point[1]) <= 20:
            self._scroll = (self._scroll[0], self._scroll[1], self._scroll[2] + dy)
        else:
            self._flush_scroll()
            self._scroll = (point[0], point[1], dy)

    def app(self, name: str | None) -> None:
        if name and name not in self.apps and len(self.apps) < 10:
            self.apps.append(name)

    def finish(self, stop_presses: int = 0) -> list[str]:
        """The steps, without the `press escape` lines of the Esc presses that stopped it."""
        self._flush()
        for _ in range(stop_presses):
            if self.steps and self.steps[-1] == "press escape":
                self.steps.pop()
        while self.steps and self.steps[-1] == SECRET_STEP and len(self.steps) == 1:
            self.steps.pop()
        return list(self.steps)
