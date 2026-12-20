"""Mail goes only to an address that was really seen or said.

A model asked to write to a company it found no address for made one up
("jobs@company.com"), and the mail would have gone out. The addresses on the
pages the session read and in the user's words are kept; a recipient that is
none of them is refused and the planner is told to find it or to ask.
"""

from __future__ import annotations

import re
from urllib.parse import parse_qs, urlsplit

ADDRESS = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+")
MAX = 2_000


def found(text: str) -> set[str]:
    return {a.lower().rstrip(".") for a in ADDRESS.findall(text or "")}


def spoken(text: str) -> str:
    """ "omar at example dot com" as one word, the way it would be written."""
    low = re.sub(r"\s+(?:at|@)\s+", "@", (text or "").lower())
    low = re.sub(r"\s+(?:dot|point|\.)\s+", ".", low)
    return re.sub(r"\s+(?:dash|minus|-)\s+", "-", low)


def recipients(cmd) -> set[str]:
    """Who a line would write to: a mail draft it opens, or an address typed
    alone (into a recipient field or a form)."""
    text = str(getattr(cmd, "args", {}).get("text") or "").strip()
    if cmd.verb == "open":
        url = urlsplit(text)
        if "mail" not in (url.hostname or ""):
            return set()
        query = parse_qs(url.query)
        named = [v for k in ("to", "cc", "bcc") for v in query.get(k, [])]
        return found(" ".join(named))
    if cmd.verb in ("type", "el_type") and ADDRESS.sub("", text).strip(" ,;\n\t") == "":
        return found(text)
    return set()


class Known:
    """The addresses of one session."""

    def __init__(self) -> None:
        self.seen: dict[str, None] = {}

    def learn(self, text: str) -> None:
        for a in found(text):
            self.seen.pop(a, None)
            self.seen[a] = None
        while len(self.seen) > MAX:
            del self.seen[next(iter(self.seen))]

    def invented(self, cmd, words: str) -> str | None:
        """An address `cmd` would write to that nobody gave. `words`: what the
        user said and what is known about them."""
        said = spoken(words)
        return next((a for a in sorted(recipients(cmd)) if a not in self.seen and a not in said), None)
