"""How hard a hosted model thinks before it answers.

Most new models think first, and what they think counts against the request's
output limit. A turn of 600 tokens was used up by thinking alone, and the reply
ended as "incomplete" before its first word. So every request names an effort
and gets room for the thinking on top of the turn's own words. Unused room
costs nothing.

`reasoning_effort` in the config: "" or "low" is quick (the default), "medium"
and "high" think longer.
"""

from __future__ import annotations

import re

from .base import ProviderError

ROOM = {"none": 0, "low": 4_096, "medium": 8_192, "high": 16_384}


def level(config) -> str:
    """low, medium or high, from the config."""
    asked = str(getattr(config, "reasoning_effort", "") or "").strip().lower()
    if asked in ("high", "xhigh", "max"):
        return "high"
    return "medium" if asked == "medium" else "low"


def room(effort: str | None) -> int:
    return ROOM.get(effort or "none", ROOM["high"])


def refused(exc: ProviderError) -> bool:
    """The service does not take one of the thinking fields for this model."""
    text = str(exc)
    return text.startswith("HTTP 400 from ") and bool(
        re.search(r"reasoning|effort|thinking|unsupported|unknown|unrecognized|extra (?:inputs|fields)", text, re.I)
    )


# The service gave no word of an answer, only thinking, until the limit.
ONLY_THOUGHT = (
    "The model spent its whole answer on thinking and wrote nothing. Try again, or choose quick thinking or "
    "another model in the settings."
)
