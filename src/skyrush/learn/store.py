"""The learning store: what the user taught SkyRush, in one private JSON file.

~/.skyrush/learning.json (the data folder) holds:

  rules    standing instructions in the user's words ("never close a document
           without saving", "use Firefox for browsing")
  lessons  feedback on finished tasks: the request, what happened, whether it
           was right, and what to do differently
  skills   demonstrations: the steps the user showed (`skyrush teach`) or a
           run they marked as right and saved (`skyrush learn save-last`)
  last     the last finished run, so feedback can be given after it ends

Everything stays on this computer. It reaches a model only inside the planner
prompt of a task, fenced and labelled as untrusted data (learn/recall.py), and
never changes the safety rules: confirmations, modes and Esc twice do not read
this file. Every text is capped, one line, printable, and refused when it
looks like a secret (redact.py), so a password typed into a correction or a
demonstration is never stored. Writes take a lock and replace the file
atomically, like the per-app notes.
"""

from __future__ import annotations

import json
import os
import re
import tempfile
import time
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path

from ..redact import redact, scrub_long_tokens

try:
    import fcntl
except ImportError:  # Windows
    fcntl = None
try:
    import msvcrt
except ImportError:  # macOS and Linux
    msvcrt = None

FILE_NAME = "learning.json"
VERSION = 1
MAX_RULES = 50
MAX_LESSONS = 200
MAX_SKILLS = 50
MAX_STEPS = 60
MAX_TEXT = 300
MAX_STEP = 400
MAX_NAME = 60
LOCK_WAIT_S = 10.0
SHARING_RETRY_S = (0.001, 0.004, 0.016, 0.032, 0.064)


class LearnError(ValueError):
    """Text the store refuses, or a file it cannot read; the message is for the user."""


def clean_text(text: str, limit: int = MAX_TEXT, what: str = "text") -> str:
    """One printable line, capped; refused when empty or when it looks like a secret."""
    if not isinstance(text, str):
        raise LearnError(f"{what} must be text")
    line = " ".join(text.split())
    if not line:
        raise LearnError(f"{what} is empty")
    if not line.isprintable():
        raise LearnError(f"{what} must be plain printable text")
    if len(line) > limit:
        raise LearnError(f"{what} is at most {limit} characters")
    if looks_secret(line):
        raise LearnError(f"{what} looks like it holds a secret (a key, token or password); not saved")
    return line


def looks_secret(text: str) -> bool:
    """A known key or token format, a credential in a URL, or a long random-looking run."""
    return redact(text) != text or scrub_long_tokens(text) != text


def skill_key(name: str) -> str:
    return " ".join(str(name).split()).casefold()


_NAME = re.compile(r"^[\w .,'&+()-]+$")


def clean_name(name: str) -> str:
    line = clean_text(name, MAX_NAME, "skill name")
    if not _NAME.match(line):
        raise LearnError("a skill name uses letters, digits, spaces and . , ' & + ( ) - only")
    return line


@dataclass
class Skill:
    name: str
    request: str  # what the user would ask for ("send the weekly report")
    steps: list[str]  # command lines, coordinates on the 0-1000 grid of the screen
    apps: list[str] = field(default_factory=list)  # program names seen while it was shown
    source: str = "taught"  # taught | saved (a run the user marked right)
    at: float = 0.0

    def to_json(self) -> dict:
        return {
            "name": self.name,
            "request": self.request,
            "steps": self.steps,
            "apps": self.apps,
            "source": self.source,
            "at": self.at,
        }

    @classmethod
    def from_json(cls, row: dict) -> Skill:
        steps = row.get("steps")
        if not isinstance(steps, list) or not steps or len(steps) > MAX_STEPS:
            raise LearnError("a skill needs 1 to %d steps" % MAX_STEPS)
        apps = row.get("apps") if isinstance(row.get("apps"), list) else []
        return cls(
            name=clean_name(row.get("name", "")),
            request=clean_text(row.get("request", ""), MAX_TEXT, "skill request"),
            steps=[clean_text(s, MAX_STEP, "step") for s in steps],
            apps=[clean_text(a, 80, "app name") for a in apps[:10] if isinstance(a, str) and a.strip()],
            source=row.get("source") if row.get("source") in ("taught", "saved") else "taught",
            at=float(row.get("at") or 0.0),
        )


def _empty() -> dict:
    return {"version": VERSION, "rules": [], "lessons": [], "skills": [], "last": None}


def _lock_windows(fd: int) -> None:
    deadline = time.monotonic() + LOCK_WAIT_S
    while True:
        os.lseek(fd, 0, os.SEEK_SET)
        try:
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
            return
        except OSError:
            if time.monotonic() >= deadline:
                raise LearnError("another program kept the learning file locked; try again") from None
            time.sleep(0.01)


def _while_shared(op):
    """Retry when Windows says another program has the file open (winerror 5 or 32)."""
    for delay in SHARING_RETRY_S:
        try:
            return op()
        except PermissionError as exc:
            if getattr(exc, "winerror", None) not in (5, 32):
                raise
            time.sleep(delay)
    return op()


class Knowledge:
    def __init__(self, path: str | Path, clock=time.time):
        self.path = Path(path).expanduser()
        self.clock = clock

    @classmethod
    def in_data_dir(cls, data_dir: str | Path) -> Knowledge:
        return cls(Path(data_dir).expanduser() / FILE_NAME)

    # ------------------------------------------------------------------ read
    def _read(self) -> dict:
        try:
            raw = json.loads(self.path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return _empty()
        except (OSError, ValueError) as exc:
            raise LearnError(f"cannot read {self.path}: {exc}") from exc
        if not isinstance(raw, dict) or raw.get("version") != VERSION:
            raise LearnError(f"cannot read {self.path}: not a version {VERSION} learning file")
        data = _empty()
        # The file can be edited by hand: keep only what passes the checks.
        for row in raw.get("rules") or []:
            try:
                data["rules"].append({"text": clean_text(row["text"], what="rule"), "at": float(row.get("at", 0))})
            except (LearnError, KeyError, TypeError, ValueError):
                continue
        for row in raw.get("lessons") or []:
            try:
                data["lessons"].append(
                    {
                        "task": clean_text(row["task"], what="task"),
                        "outcome": clean_text(row.get("outcome") or "-", what="outcome"),
                        "good": bool(row.get("good")),
                        "correction": clean_text(row["correction"], what="correction") if row.get("correction") else "",
                        "at": float(row.get("at", 0)),
                    }
                )
            except (LearnError, KeyError, TypeError, ValueError):
                continue
        for row in raw.get("skills") or []:
            try:
                data["skills"].append(Skill.from_json(row).to_json())
            except (LearnError, TypeError, ValueError, AttributeError):
                continue
        last = raw.get("last")
        if isinstance(last, dict):
            try:
                data["last"] = {
                    "task": clean_text(last["task"], what="task"),
                    "outcome": clean_text(last.get("outcome") or "-", what="outcome"),
                    "status": str(last.get("status", ""))[:20],
                    "steps": [clean_text(s, MAX_STEP, "step") for s in (last.get("steps") or [])[:MAX_STEPS]],
                    "at": float(last.get("at", 0)),
                }
            except (LearnError, KeyError, TypeError, ValueError):
                data["last"] = None
        data["rules"] = data["rules"][-MAX_RULES:]
        data["lessons"] = data["lessons"][-MAX_LESSONS:]
        data["skills"] = data["skills"][-MAX_SKILLS:]
        return data

    def load(self) -> dict:
        """Everything stored. A broken file reads as empty: learning is a help,
        never a reason for a task to fail."""
        try:
            return self._read()
        except LearnError:
            return _empty()

    def rules(self) -> list[str]:
        return [r["text"] for r in self.load()["rules"]]

    def lessons(self) -> list[dict]:
        return self.load()["lessons"]

    def skills(self) -> list[Skill]:
        return [Skill.from_json(s) for s in self.load()["skills"]]

    def skill(self, name: str) -> Skill | None:
        key = skill_key(name)
        return next((s for s in self.skills() if skill_key(s.name) == key), None)

    def last(self) -> dict | None:
        return self.load()["last"]

    # ----------------------------------------------------------------- write
    @contextmanager
    def _locked(self):
        self.path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        fd = os.open(self.path.with_name(self.path.name + ".lock"), os.O_CREAT | os.O_RDWR, 0o600)
        try:
            if fcntl is not None:
                fcntl.flock(fd, fcntl.LOCK_EX)
                yield
            elif msvcrt is not None:
                _lock_windows(fd)
                try:
                    yield
                finally:
                    os.lseek(fd, 0, os.SEEK_SET)
                    msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
            else:
                yield
        finally:
            os.close(fd)

    def _write(self, data: dict) -> None:
        fd, tmp = tempfile.mkstemp(dir=self.path.parent, prefix=self.path.name + ".", suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:  # mkstemp makes it owner-only
                json.dump(data, fh, ensure_ascii=False, indent=2)
            _while_shared(lambda: os.replace(tmp, self.path))
        except BaseException:
            Path(tmp).unlink(missing_ok=True)
            raise

    def _change(self, fn):
        with self._locked():
            data = self._read()
            result = fn(data)
            self._write(data)
        return result

    def add_rule(self, text: str) -> str:
        line = clean_text(text, what="rule")

        def change(data):
            if any(r["text"].casefold() == line.casefold() for r in data["rules"]):
                raise LearnError("that rule is already saved")
            if len(data["rules"]) >= MAX_RULES:
                raise LearnError(f"at most {MAX_RULES} rules; remove one first (skyrush learn forget N)")
            data["rules"].append({"text": line, "at": self.clock()})
            return line

        return self._change(change)

    def remove_rule(self, number: int) -> str:
        """Remove rule `number` (1-based, as `skyrush learn rules` lists them)."""

        def change(data):
            if not 1 <= number <= len(data["rules"]):
                raise LearnError(f"no rule {number}; there are {len(data['rules'])}")
            return data["rules"].pop(number - 1)["text"]

        return self._change(change)

    def remember_run(self, task: str, outcome: str, status: str, steps: list[str]) -> None:
        """Keep the run that just ended, for feedback and `save-last`. Never raises."""
        from .steps import SECRET_STEP

        kept = []
        for s in steps[:MAX_STEPS]:
            if not s or not s.strip():
                continue
            try:
                kept.append(clean_text(s, MAX_STEP, "step"))
            except LearnError:
                # A typed secret (or an over-long line) is never stored.
                if not kept or kept[-1] != SECRET_STEP:
                    kept.append(SECRET_STEP)
        try:
            entry = {
                "task": clean_text(task, what="task"),
                "outcome": clean_text(outcome or status or "-", what="outcome"),
                "status": str(status)[:20],
                "steps": kept,
                "at": self.clock(),
            }
        except LearnError:
            return  # a task that looks like a secret is not kept

        def change(data):
            data["last"] = entry

        try:
            self._change(change)
        except (LearnError, OSError):
            pass

    def feedback(self, good: bool, correction: str = "") -> dict:
        """A lesson about the last run: right or wrong, and what to do instead."""
        fix = clean_text(correction, what="correction") if correction and correction.strip() else ""

        def change(data):
            last = data.get("last")
            if not last:
                raise LearnError("no finished task to give feedback on yet")
            lesson = {
                "task": last["task"],
                "outcome": last["outcome"],
                "good": bool(good),
                "correction": fix,
                "at": self.clock(),
            }
            data["lessons"] = (data["lessons"] + [lesson])[-MAX_LESSONS:]
            return lesson

        return self._change(change)

    def add_skill(self, skill: Skill, replace: bool = False) -> Skill:
        checked = Skill.from_json({**skill.to_json(), "at": skill.at or self.clock()})

        def change(data):
            others = [s for s in data["skills"] if skill_key(s["name"]) != skill_key(checked.name)]
            if len(others) != len(data["skills"]) and not replace:
                raise LearnError(f"a skill named {checked.name!r} exists; remove it first or pick another name")
            if len(others) >= MAX_SKILLS:
                raise LearnError(f"at most {MAX_SKILLS} skills; remove one first")
            data["skills"] = others + [checked.to_json()]
            return checked

        return self._change(change)

    def remove_skill(self, name: str) -> bool:
        key = skill_key(name)

        def change(data):
            before = len(data["skills"])
            data["skills"] = [s for s in data["skills"] if skill_key(s["name"]) != key]
            return len(data["skills"]) != before

        return self._change(change)

    def clear(self) -> None:
        """Forget everything learned."""
        with self._locked():
            try:
                _while_shared(self.path.unlink)
            except FileNotFoundError:
                pass
