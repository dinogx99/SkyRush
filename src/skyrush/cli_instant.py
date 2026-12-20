"""Instant commands for `skyrush run`: "scroll down", "press ctrl+t", "open notepad".

The app's brain server runs these without a model (server/session.py). The
command line had no such path, so on Windows, where the command line is the
whole interface, "scroll down" went to the hosted planner and failed without
a key. Here the matched command becomes a planner stand-in that writes the
lines `instant.plan` makes for the newest frame, then `done`. The brain runs
those lines exactly like a model's: the same safety gate, confirmations,
dry-run and Esc twice. No model, network or key is used.
"""

from __future__ import annotations

from typing import AsyncIterator, Sequence

from . import instant
from .commands import PIXELS, quote
from .providers.base import Frame, Message, ProviderError, StreamTiming, ToolSpec


class InstantPlanner:
    """Planner stand-in for one matched instant command."""

    supports_images = True
    supports_audio_in = False
    coordinate_space = PIXELS

    def __init__(self, intent: instant.Intent, request: str, pointer=None):
        """`pointer`: a callable giving the pointer as (x, y) pixels of a
        frame (or None), so scrolls and clicks land where the user points."""
        self.intent = intent
        self.request = request
        self.pointer = pointer
        self.name = f"instant:{intent.kind}"
        self.model = "instant"
        self.sent = False
        self.timing = StreamTiming()

    def lines(self, frame: Frame | None) -> list[str]:
        if frame is None:
            raise instant.InstantError("no screen frame yet")
        point = self.pointer(frame) if self.pointer else None
        return instant.plan(self.intent, frame.width, frame.height, point)

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        self.timing = StreamTiming()
        self.timing.mark_headers()
        summary = quote(f"instant command: {self.request.strip()[:80]}")
        if self.sent:
            # A second turn (the brain wanted to check): never act twice.
            text = f"done {summary}\n"
        else:
            self.sent = True
            try:
                text = "\n".join(self.lines(images[-1] if images else None)) + f"\ndone {summary}\n"
            except instant.InstantError as exc:
                # Nothing ran: the run ends with this error, as a model error would.
                raise ProviderError(f"instant command did not run: {exc}") from None
        self.timing.mark_token()
        yield text
        self.timing.mark_done()


def pointer_for(display, cursor):
    """A pointer callable for InstantPlanner: the cursor in the pixels of a
    whole-display frame of `display`, or None when it is on another display."""

    def point(frame: Frame) -> tuple[int, int] | None:
        try:
            gx, gy = cursor()
        except Exception:
            return None
        lx, ly = gx - display.x, gy - display.y
        if not (0 <= lx < display.width_pt and 0 <= ly < display.height_pt):
            return None
        return int(lx * frame.width / display.width_pt), int(ly * frame.height / display.height_pt)

    return point


def match(text: str, platform: str | None = None) -> instant.Intent | None:
    """The instant command a `skyrush run --text` request asks for, or None.
    "again" and "a little more" need an earlier scroll in the same session,
    which a one-shot run never has, so they go to the model."""
    intent = instant.match(text, platform=platform)
    if intent is None or intent.kind == "repeat":
        return None
    return intent
