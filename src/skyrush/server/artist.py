"""A drawing on the screen that has no ready figure ("a tree next to a house",
"a man with a hat"): the model puts symbols and lines on a small canvas, and
each line is drawn in the middle of the screen as soon as it is written."""

from __future__ import annotations

import re
from typing import AsyncIterator

from .. import draw, figures
from ..types import Message

LINES = 34
SHARE = 0.56  # of the picture's height

_FIGURE = """figure X Y W H "SYMBOL"        a whole picture of one thing, by its emoji; X Y is its upper left corner"""
_PLACES = "You draw on a canvas that goes from 0 0 (top left) to 100 100 (bottom right)."
SIMPLE = f"""{_PLACES} Compose the drawing of one to eight emoji, large, each where and as big as it is in a real picture. Reply with such lines only:
{_FIGURE}"""
PROMPT = f"""{_PLACES} Reply with draw lines only, at most 30, nothing else. Use the whole canvas, begin with the largest shapes and end with the small details. Everything must touch or overlap as in a real picture. A thing that has an emoji is drawn best with figure; use the other lines for what has none.
{_FIGURE}
stroke X1 Y1 X2 Y2 X3 Y3 ...   a smooth line through 2 to 24 points; repeat the first point at the end to close it
circle X Y R
ellipse X Y W H                X Y is its upper left corner
box X Y W H
line X1 Y1 X2 Y2
Options at the end of a line: color=red (orange yellow green cyan blue purple pink brown gray white black, or #RRGGBB), fill (paint the inside of a closed shape), straight (a stroke with corners), width=3"""
SCENE = (
    "Draw: a cat under a tree next to a house",
    'figure 2 30 48 55 "🏠"\nfigure 48 5 50 75 "🌳"\nfigure 62 68 24 24 "🐈"',
)
KING = (
    "Draw: a happy king with a cup of coffee",
    'figure 20 30 60 60 "😀"\nfigure 25 2 50 36 "👑"\nfigure 72 62 28 28 "☕"',
)
EXAMPLE = (
    "Draw: a snowman",
    """circle 50 74 22 color=white fill
circle 50 40 15 color=white fill
box 38 12 24 12 color=black fill
line 30 25 70 25 color=black width=6
circle 45 37 2 color=black fill
circle 55 37 2 color=black fill
stroke 50 41 62 44 50 45 50 41 color=orange fill straight
stroke 43 47 47 50 53 50 57 47 color=black width=3
stroke 29 68 16 56 10 58 color=brown width=4
stroke 71 68 84 56 90 58 color=brown width=4""",
)
_LINE = re.compile(r"^\s*(stroke|circle|ellipse|box|line|figure)\s+(.+)$", re.I)
_OPTION = re.compile(r"^(?:color=(?:[a-z]+|#[0-9a-fA-F]{6})|fill|straight|width=\d{1,2})$")


def placed(text: str, width: int, height: int) -> list[str]:
    """The model's lines in the picture's pixels; what is no such line is left out."""
    side = height * SHARE
    left, top = (width - side) / 2, (height - side) / 2

    def at(v: float, start: float) -> int:
        return round(start + min(100.0, max(0.0, v)) / 100 * side)

    out = []
    for line in (text or "").splitlines():
        if (m := _LINE.match(line.strip("`- "))) is None:
            continue
        verb, words = m[1].lower(), m[2].replace(",", " ").split()
        name = ""
        if verb == "figure":
            said = " ".join(w for w in words if not re.fullmatch(r"-?\d+(?:\.\d+)?", w)).strip('"')
            # Joined symbols (a person and what they hold) are often the wrong one: the first part is right.
            name = figures.find(said.split("\u200d")[0]) or ""
            words = words[:4] if name else []
        n: list[float] = []
        while words and re.fullmatch(r"-?\d+(?:\.\d+)?", words[0]):
            n.append(float(words.pop(0)))
        options = [w for w in words if _OPTION.match(w)]
        if any(o.startswith("color=") and o[6] != "#" and o[6:] not in draw.COLORS for o in options):
            options = [o for o in options if not o.startswith("color=")]
        if verb == "stroke" and len(n) >= 4:
            n = n[: 2 * (len(n) // 2)][: 2 * draw.MAX_STROKE_POINTS]
            points = [at(v, top if i % 2 else left) for i, v in enumerate(n)]
        elif verb == "line" and len(n) == 4:
            points = [at(v, top if i % 2 else left) for i, v in enumerate(n)]
            if points[:2] == points[2:]:
                continue
        elif verb == "circle" and len(n) == 3 and n[2] > 0:
            points = [at(n[0], left), at(n[1], top), max(2, round(n[2] / 100 * side))]
        elif verb in ("ellipse", "box", "figure") and len(n) == 4 and n[2] > 0 and n[3] > 0:
            x, y = at(n[0], left), at(n[1], top)
            points = [x, y, max(2, at(n[0] + n[2], left) - x), max(2, at(n[1] + n[3], top) - y)]
        else:
            continue
        options = [o for o in options if o != "straight" or verb == "stroke"]
        options = [o for o in options if o != "fill" or verb != "line"]
        if name:
            options = [f'"{name}"']
        out.append(" ".join([verb, *map(str, points), *options]))
    return out[:LINES]


def _fills(line: str) -> tuple[list[float], str]:
    _, x, y, w, h, name = line.split(" ", 5)
    return [float(v) for v in (x, y, w, h)], name


def arranged(lines: list[str], width: int, height: int) -> list[str]:
    """A small model's scene: things it put on the very same place stand side
    by side, and the whole is as large as the canvas."""
    boxes: list[list[float]] = []
    names = []
    for line in lines:
        box, name = _fills(line)
        if any(abs(box[0] - b[0]) + abs(box[1] - b[1]) < 0.2 * b[2] and 0.7 < box[2] / b[2] < 1.4 for b in boxes):
            box = [box[0] + 0.75 * box[2], box[1] + 0.4 * box[3], 0.6 * box[2], 0.6 * box[3]]
        boxes.append(box)
        names.append(name)
    if not boxes:
        return []
    left, top = min(b[0] for b in boxes), min(b[1] for b in boxes)
    wide, tall = max(b[0] + b[2] for b in boxes) - left, max(b[1] + b[3] for b in boxes) - top
    by = min(SHARE * height / tall, 1.4 * SHARE * height / wide)
    x0, y0 = (width - wide * by) / 2, (height - tall * by) / 2
    return [
        f"figure {round(x0 + (b[0] - left) * by)} {round(y0 + (b[1] - top) * by)} "
        f"{max(2, round(b[2] * by))} {max(2, round(b[3] * by))} {name}"
        for b, name in zip(boxes, names)
    ]


async def drawing(provider, what: str, color: str, width: int, height: int) -> AsyncIterator[str]:
    """The lines of a drawing of `what`, each as soon as the model wrote it (a
    small model's few, together, when they are arranged)."""
    small = getattr(provider, "on_this_computer", False)
    if small:
        lines = [x async for x in _written(provider, what, color, width, height, True)]
        for line in arranged([x for x in lines if x.startswith("figure")], width, height):
            yield line
        return
    async for line in _written(provider, what, color, width, height, False):
        yield line


async def _written(provider, what: str, color: str, width: int, height: int, small: bool) -> AsyncIterator[str]:
    shown = [SCENE, KING] if small else [SCENE, EXAMPLE]
    messages = [Message("system", SIMPLE if small else PROMPT)]
    for ask, lines in shown:
        messages += [Message("user", ask), Message("assistant", lines)]
    messages.append(Message("user", f"Draw: {what}" + (f", mostly {color}" if color else "")))
    seen: set[str] = set()
    rest = ""
    stream = provider.stream(messages, max_tokens=300 if small else 1400)
    try:
        async for piece in stream:
            rest += piece
            *whole, rest = rest.split("\n")
            for line in placed("\n".join(whole), width, height):
                if line in seen or len(seen) >= (8 if small else LINES):
                    return  # a small model that goes round in circles
                seen.add(line)
                yield line
        for line in placed(rest, width, height):
            if line not in seen:
                yield line
    finally:
        if (close := getattr(stream, "aclose", None)) is not None:
            await close()
