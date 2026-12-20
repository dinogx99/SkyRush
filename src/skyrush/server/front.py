"""The controls of the app in front, for a client that shares the whole computer.

Such a client pushes no element tables (those belong to one shared app), so the
planner saw only a small picture: it guessed at buttons it could not read. This
asks the client for the names (`ax.query`) when a turn is planned, and the
brain turns `press #N` and `type #N` into a click and keys at that place.
"""

from __future__ import annotations

import re
from dataclasses import replace
from difflib import SequenceMatcher

from .. import draw
from ..commands import Command, quote
from ..elements import ElementTable, parse_table

ADDRESS = re.compile(
    r"^(?:address and search bar|search or enter (?:web )?address|search with .{2,30} or enter address|address bar)\b",
    re.I,
)


class FrontElements:
    """Stands in for elements.ElementStore, with tables read on request."""

    def __init__(self, session) -> None:
        self.s = session
        self.latest: ElementTable | None = None
        self.count = 0

    def for_frame(self, width: int, height: int) -> ElementTable | None:
        t = self.latest
        return t if t is not None and t.fits(width, height) else None

    async def wait_for(self, seq: int, width: int, height: int, timeout: float = 0.3) -> ElementTable | None:
        self.latest = None  # never the names of an older screen
        found = await self.s.ax_query()
        if not found or not self.s.ax_frame:
            return None
        self.count += 1
        try:
            self.latest = parse_table(
                dict(table=f"front{self.count}", frame_seq=seq, frame=self.s.ax_frame, elements=found)
            )
        except ValueError:
            return None
        return self.for_frame(width, height)


def rewrites(old: str, new: str) -> bool:
    """`new` is the text of a field with a change in it, not more text for it.
    Only for a short field: the names carry 200 characters of a longer one."""
    return len(old) < 190 and SequenceMatcher(None, old.lower(), new.lower()).ratio() > 0.6


_PLACE = re.compile(r"\s*\(?@\s?\d{1,4},\s?\d{1,4}\)?")
_NUMBER = re.compile(
    r",?\s*\(?\b(?:marked\s+as|labell?ed(?:\s+as)?|listed\s+as|shown\s+as|element|control|number|at)\s+#\d{1,3}\b\)?,?|"
    r"\s*\(#\d{1,3}\)",
    re.I,
)


def for_people(text: str) -> str:
    """Without the numbers and places the model calls controls by: the user
    sees neither "#5" nor "@985,22"."""
    return " ".join(_NUMBER.sub("", _PLACE.sub("", text)).split()) or text


def drawn_by_place(cmd, width: int, height: int) -> str:
    """A drawing on `#N` as the same drawing at that control's place, as far
    as it is on the screen: the close button of a maximized window goes a few
    pixels past the edge, and the whole drawing was refused for it."""
    el, verb = cmd.args["element"], draw.base_verb(cmd.verb)
    args = {k: v for k, v in cmd.args.items() if k not in ("el", "element", "table")}
    x, y = min(max(0, el["x"]), width - 2), min(max(0, el["y"]), height - 2)
    w = max(1, min(el["x"] + el["w"], width - 1) - x)
    h = max(1, min(el["y"] + el["h"], height - 1) - y)
    if verb in ("box", "highlight", "circle", "ellipse"):
        verb = "ellipse" if verb == "circle" else verb
        args.update(x=x, y=y, w=w, h=h)
    elif verb == "arrow":
        up = y > 110  # from above, unless the control is near the top of the screen
        tip = (x + w // 2, y if up else y + h)
        args.update(
            x1=max(0, tip[0] - 70), y1=max(0, tip[1] - 90) if up else min(tip[1] + 90, height - 1), x2=tip[0], y2=tip[1]
        )
    else:
        args.update(x=x, y=y + h)
    return draw.format_line(Command(verb, args, "", cmd.index))


def by_place(cmd) -> list[str]:
    """The lines that do an element command with the pointer and keys. A
    one-line field that holds text is replaced, a larger one is added to
    unless the new text is the old one changed."""
    el = cmd.args["element"]
    typed = f"type {quote(cmd.args['text'])}" if cmd.verb == "el_type" else ""
    if cmd.verb == "el_type" and el.get("role") in ("button", "link", "checkbox", "listitem", "menuitem"):
        # `type #9 "7"` on a calculator's key 7: one of the two is meant.
        named = str(el.get("title") or "").strip().lower() == cmd.args["text"].strip().lower()
        if not named:
            return [typed]
        cmd = replace(cmd, verb="el_press")
    lines = [f"click {el['x'] + el['w'] // 2} {el['y'] + el['h'] // 2}"]
    if cmd.verb == "el_type" and el.get("value"):
        whole = el["h"] < 60 or rewrites(el["value"], cmd.args["text"])
        lines.append("press ctrl+a" if whole else "press ctrl+end")
    if cmd.verb != "el_type":
        return lines
    # What is typed into a browser's address bar goes nowhere without Return.
    return [*lines, typed, "press return"] if ADDRESS.search(str(el.get("title") or "")) else [*lines, typed]
