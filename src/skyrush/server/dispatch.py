"""Per-run bridge from the streaming planner to an acknowledging client."""

import base64
import json
import math
import os
import re
import uuid
from contextlib import suppress
from dataclasses import replace
from io import BytesIO

from PIL import Image
from .. import draw
from ..act.quartz import DryRunBackend
from ..act.executor import Executor, ExecResult
from ..brain.loop import STOPPED_BEFORE_SEND, Brain
from ..clock import ActionTiming
from . import addresses, mind
from .front import by_place, drawn_by_place, for_people
from ..commands import (
    COORD_VERBS,
    ELEMENT_REF_VERBS,
    ELEMENT_VERBS,
    GUIDE_VERBS,
    MUTATING,
    Command,
    describe_command,
    element_describe,
    parse_line,
    quote,
)
from ..elements import _clean_text
from ..platforms import resolve_platform
from ..act.keys import normalize_key
from ..safety.gate import DEFENDER_REASON, MODIFIER_KEYS, SafetyGate, Verdict, _unside
from ..tasks.routines import Recording


# Money leaves the user's account: asked about even with full access.
PAYS = re.compile(
    r"\b(?:pay(?:ment|ing)?|buy(?:ing)?|purchase|check\s?out|place\s+(?:the\s+|your\s+|my\s+|an\s+)?order|order\s+now|"
    r"subscribe\s+(?:now|and\s+pay)|donate|transfer\s+(?:money|funds|\W?\d)|send\s+(?:money|\W?\d+\s*(?:dollars|euros|dinars|usd|eur))|"
    r"withdraw|invest|trade|bet)\b|ادفع|الدفع|شراء|اشتر|حو[ّ]?ل\s+(?:مال|مبلغ)",
    re.I,
)

SENDS = re.compile(r"^\s*(?:send|senden|envoyer|enviar|invia|\u0625\u0631\u0633\u0627\u0644)\b", re.I)
AGAIN = re.compile(r"\b(?:again|once more|second (?:email|mail|message)|another (?:email|mail|message))\b", re.I)
# The field a mail's text goes into.
MESSAGE_FIELD = re.compile(
    r"^\s*(?:your\s+)?(?:message|body|e-?mail\s+(?:text|body)|nachricht\w*|mitteilung)\b|\b(?:message\s+body|message\s+text)\b|"
    r"corps du message|\u0646\u0635 \u0627\u0644\u0631\u0633\u0627\u0644\u0629",
    re.I,
)


def target(cmd, frame):
    if cmd.verb in ELEMENT_REF_VERBS:
        el = cmd.args["element"]
        return dict(x=el["x"] + el["w"] // 2, y=el["y"] + el["h"] // 2, display=frame.meta.get("display", 0))
    if cmd.verb not in COORD_VERBS:
        return None
    a = cmd.args
    return dict(
        x=a.get("x", a.get("x1")),
        y=a.get("y", a.get("y1")),
        display=frame.meta.get("display", 0),
    )


CLIPBOARD_NOTICE = "I copied a picture to your clipboard. It replaced what you had copied before."

# Windows Drive types one character per SendInput call with a 15 ms pause
# (keys.rs TYPE_GAP_MS, a past report): 1,000 characters take about 15 s,
# inside the 30 s the brain waits for a command. A longer line is refused here
# before it gets a command id, and the model is told to split it.
WINDOWS_DRIVE_TYPE_CHARS = 1_000


def type_too_long(cmd: Command, mode: str, platform: str | None) -> str | None:
    """The refusal for a Windows Drive `type` line over
    WINDOWS_DRIVE_TYPE_CHARS characters, else None."""
    if cmd.verb != "type" or mode != "drive" or resolve_platform(platform) != "windows":
        return None
    n = len(cmd.args.get("text", ""))
    if n <= WINDOWS_DRIVE_TYPE_CHARS:
        return None
    return (
        f"type of {n} characters refused: Windows Drive types at most {WINDOWS_DRIVE_TYPE_CHARS} "
        f"characters in one type line. Nothing was typed. Split the text into type lines of at most "
        f"{WINDOWS_DRIVE_TYPE_CHARS} characters each."
    )


# A client that listens all the time gets long text in pieces: it hears "stop"
# between two of them (about 1.5 s of typing each).
TYPE_PIECE = 100


def type_lines(cmd: Command) -> list[str]:
    """The `type` lines that write the text of `cmd`, at most TYPE_PIECE
    characters each, cut after a space when one is near."""
    text = cmd.args["text"]
    if len(text) <= TYPE_PIECE:
        return [cmd.raw]
    lines = []
    while text:
        cut = len(text)
        if cut > TYPE_PIECE:
            cut = text.rfind(" ", TYPE_PIECE // 2, TYPE_PIECE) + 1 or TYPE_PIECE
        lines.append("type " + json.dumps(text[:cut], ensure_ascii=False))
        text = text[cut:]
    return lines


def crop_png(frame, a):
    """`copy X Y W H`: that region of `frame` as a base64 PNG with its size,
    clipped to the frame, or None when nothing of it is inside."""
    try:
        img = Image.open(BytesIO(frame.jpeg))
        box = (max(0, a["x"]), max(0, a["y"]), min(img.width, a["x"] + a["w"]), min(img.height, a["y"] + a["h"]))
        if box[2] - box[0] < 2 or box[3] - box[1] < 2:
            return None
        crop = img.crop(box).convert("RGB")
        buf = BytesIO()
        crop.save(buf, "PNG")
    except Exception:
        return None
    return dict(png=base64.b64encode(buf.getvalue()).decode("ascii"), width=crop.width, height=crop.height)


# Coordinate lines that post no input and read the turn's own frame (the
# brain crops inspect's zoom from it before the client runs the line): a
# screen that changed since cannot make them act on the wrong thing.
READS_ITS_FRAME = frozenset({"inspect"})


def stale(cmd, frame, latest, now):
    if cmd.verb in ELEMENT_REF_VERBS:
        return False  # the client re-reads the element itself before acting
    if cmd.verb in READS_ITS_FRAME:
        return False  # posts no input; its zoom comes from the turn's own frame
    point = target(cmd, frame)
    if not point or latest is frame or now - frame.t <= 1.5:
        return False
    if (frame.width, frame.height, frame.meta.get("display")) != (
        latest.width,
        latest.height,
        latest.meta.get("display"),
    ):
        return True
    if frame.jpeg == latest.jpeg:
        return False
    x, y = point["x"], point["y"]
    u, v = cmd.args.get("x2", x), cmd.args.get("y2", y)
    box = (min(x, u) - 8, min(y, v) - 8, max(x, u) + 9, max(y, v) + 9)

    def pixels(f):
        with Image.open(BytesIO(f.jpeg)) as im:
            return im.crop(box).tobytes()

    return pixels(frame) != pixels(latest)


def _reported_name(name: str) -> str:
    """A client's held-key name as the gate names it: mouse_left -> mouse,
    ctrl -> control, alt -> option, win -> cmd, rightctrl -> control. A name
    normalize_key does not know stays as sent, lowercased."""
    k = name.strip().lower()
    if k.startswith("mouse"):
        return "mouse"
    return _unside(normalize_key(k) or k)


class WireGate(SafetyGate):
    def __init__(self, session, decider):
        self.s = session
        cfg = session.cfg
        live = session.mode != "dry-run"
        super().__init__(
            decider,
            live=live,
            confirm=self.ask,
            threshold=cfg.risk_threshold,
            timeout_s=cfg.risk_timeout_s,
            # risk_check = "off" only applies to dry runs. In background and
            # drive mode, sends, deletes, purchases, payments and credentials
            # are always risk-checked, whatever the config file says; they ask
            # first unless the user turned confirmations off in the app.
            mode=cfg.risk_check if not live else "mutating",
            confirmations=getattr(session, "confirmations", True),
            platform=getattr(session, "platform", None),
            fast_path=cfg.risk_fast_path,
        )

        self.held = session.held
        self.line = session.typed_line

    def ordered_verdict(self, cmd, v):
        """With full access (the user's one yes in the app that started this
        brain) nothing asks any more, sending, deleting and closing included.
        What stays: the deny rules, paying or moving money (once per task),
        and turning off Windows' own protection."""
        s = self.s
        if not getattr(s, "full_access", False):
            return super().ordered_verdict(cmd, v)
        self.confirmations = True  # see every reason, then decide here
        v = super().ordered_verdict(cmd, v)
        if v.action != "confirm" or getattr(s, "ask_first", False) or self.still_asks(cmd, v):
            return v
        return Verdict("allow", v.reason + " (full access)", v.risk, v.decision_ms, v.backend)

    async def risk(self, cmd, frame, context, under="", targets=()):
        """No risk score is asked of a model for a step that runs whatever the
        score says. A task about money is scored as always."""
        if getattr(self.s, "full_access", False) and not self.about_money():
            return 0.0, 0.0, "full access"
        return await super().risk(cmd, frame, context, under, targets)

    def about_money(self) -> bool:
        s = self.s
        task = s.tasks.get(s.current) if s.current else None
        return task is not None and PAYS.search(task.title) is not None

    def still_asks(self, cmd, v) -> bool:
        s = self.s
        if v.reason.startswith((DEFENDER_REASON, "starts another SkyRush agent")):
            return True
        if cmd.verb not in ("click", "double", "press", "el_press", "release") or s.paying_ok == (s.current or 0):
            return False
        return self.about_money() or PAYS.search(f"{v.reason} {cmd.raw}") is not None

    def reported_held(self) -> set[str]:
        """Keys the client says are down (client.state `held`), named as the
        gate names them (mouse_left is the mouse). The Windows and Linux
        clients send ctrl, alt and win, the gate's rules say control, option
        and cmd, so each name goes through normalize_key and loses its side
        (rightctrl is control). A report the gate cannot read counts as every
        modifier held."""
        names = self.s.state.get("held") or []
        if not isinstance(names, list) or not all(isinstance(k, str) for k in names):
            return set(MODIFIER_KEYS)
        return {_reported_name(k) for k in names}

    # The gate's own held set holds only keys it approved; the client
    # reports what is really down. After a desync (a reconnect with cmd
    # still down, the set cleared on Paused or Listening) either can miss a
    # key, so a key either one holds counts: `press delete` under a reported
    # cmd asks like `press cmd+delete`.
    def held_keys(self, held=()):
        return super().held_keys(set(held) | self.reported_held())

    def mouse_held(self, held=()):
        return super().mouse_held(set(held) | self.reported_held())

    async def ask(self, cmd, verdict):
        s = self.s
        key = uuid.uuid4().hex
        await s.label("Waiting for you")
        # A floor on the target names what the line lands on: `press space
        # (button "Delete selected")`, `press #2 (button "OK" in dialog ...)`.
        target = (
            verdict.reason.removeprefix("target is ")
            if verdict.reason.startswith("target is ")
            else (verdict.reason if verdict.reason.startswith("the focused element") else "")
        )
        what = f"{cmd.raw} ({target})" if target else describe_command(cmd)
        s.confirming = key  # a spoken yes or no answers it (converse.py)
        approved = await s.request(
            key,
            "confirm.request",
            60,
            confirm_id=key,
            cmd_id=s.cmd_id,
            summary=what + (" (held: " + ", ".join(sorted(self.held)) + ")" if self.held else ""),
            countdown_s=60,
        )
        s.confirming = None
        if approved is True and getattr(s, "full_access", False):
            s.paying_ok = s.current or 0  # one yes covers the steps of this payment
        await s.label("Working")
        return approved is True

    async def finalize(self, cmd, v):
        v = self.ordered_verdict(cmd, v)
        s = self.s
        await s.emit(
            "computer.safety.finished",
            cmd_id=s.cmd_id,
            outcome="block" if v.action == "deny" else v.action,
            risk=v.risk,
            reason=v.reason,
        )
        return await super().finalize(cmd, v)


class DryRunOnly(ValueError):
    """A scripted (fake:) planner asked to act outside dry-run."""

    MESSAGE = (
        "The Demo model is scripted and runs in dry-run only. "
        "Switch to Dry-run, or pick a real model for Background or Drive."
    )

    def __init__(self, message: str = MESSAGE):
        super().__init__(message)


# How the apps name each keyed vendor (Settings > Models).
VENDOR_NAMES = {
    "openrouter": "OpenRouter",
    "openai": "OpenAI",
    "anthropic": "Anthropic",
    "gemini": "Gemini",
    "deepseek": "DeepSeek",
    "zai": "Z.ai",
    "moonshot": "Moonshot AI",
    "qwen-cloud": "Alibaba Cloud",
    "minimax": "MiniMax",
    "xai": "xAI",
    "mistral": "Mistral",
    "vercel": "Vercel AI Gateway",
    "typesafe": "Typesafe",
}


class MissingKey(ValueError):
    """The chosen model needs an API key that is not set (code `missing_key`).

    The message leads with "No key for <provider>." so it survives the Mac
    overlay's 40 characters."""

    def __init__(self, vendor: str, env: str, platform: str | None = None):
        """`platform`: the client's, from session.create (the Mac app sends none)."""
        self.vendor, self.env = vendor, env
        name = VENDOR_NAMES.get(vendor, vendor)
        if os.environ.get("SKYRUSH_APP_KEYS") is not None:
            # SkyRush.app started this brain (cli.APP_KEYS_ENV) and strips
            # inherited keys from it: a variable would never reach it.
            super().__init__(f"No key for {name}. Paste it in Settings > Models.")
        elif platform == "windows":
            # The Windows client has no settings screen. The brain keeps the
            # user's environment, and setx keeps the key for every later start.
            super().__init__(f"No key for {name}. Run setx {env} <your key> in a terminal, then start SkyRush again.")
        elif platform == "linux":
            super().__init__(f"No key for {name}. Run export {env}=<your key>, then start SkyRush from that terminal.")
        else:
            super().__init__(f"No key for {name}. Add it in Settings > Models, or export {env}=<your key>.")


SCRIPTED_VENDORS = {"fake"}


def scripted(spec: str | None) -> bool:
    """True for providers that replay a fixed script instead of looking at the screen."""
    return (spec or "").partition(":")[0].strip().lower() in SCRIPTED_VENDORS


class WireSink(Executor):
    def __init__(self, session, scripted=False):
        super().__init__(DryRunBackend(), session.clock)
        self.s = session
        # Set when a scripted planner drives this sink: its lines never leave dry-run.
        self.scripted = scripted
        self.clipboard_said = False
        # The brain's stop check (SessionBrain sets it): asked again after the
        # last await before a line is posted.
        self.stopping = lambda: False
        self.releasing = lambda: False

    async def execute(self, cmd, frame):
        s = self.s
        if self.scripted and not s.scripted_ok(s.mode):
            return ExecResult(cmd, error="dry_run_only")
        if s.mode == "guide" and cmd.verb not in GUIDE_VERBS:
            # The brain refuses these first; this holds even if a caller skips it.
            return ExecResult(cmd, error="guide_mode: Guide never acts")
        if cmd.verb == "say":
            await s.emit("say", text=cmd.args["text"])
        if cmd.verb == "task":
            await s.publish_tasks()
        if s.local:
            s.sent_cmd_id = s.cmd_id  # runs here, in the brain: not withdrawn
            res = await super().execute(cmd, frame)
            if cmd.verb == "scroll" and res.error is None:
                s.last_scroll = (s.clock.now(), cmd.args["dx"], cmd.args["dy"])
            return res
        s.validate_mode(s.mode)
        before = []  # lines that go out first: the click on a named field
        shown = cmd
        if cmd.verb in ELEMENT_VERBS and s.names_by_place():
            *before, last = by_place(cmd)
            place = parse_line((before or [last])[0], width=frame.width, height=frame.height)
            if stale(place, frame, s.ring.newest(), s.clock.now()):
                return ExecResult(cmd, error="stale_target")
            cmd = parse_line(last, width=frame.width, height=frame.height)
        elif cmd.verb in draw.ELEMENT_DRAW_VERBS and s.names_by_place():
            cmd = parse_line(drawn_by_place(cmd, frame.width, frame.height), width=frame.width, height=frame.height)
            if not isinstance(cmd, Command):
                return ExecResult(shown, error="bad_command: that control is partly outside the screen")
        if stale(cmd, frame, s.ring.newest(), s.clock.now()):
            return ExecResult(cmd, error="stale_target")
        if cmd.verb == "inspect":
            await s.emit("ink.draw", shape="rect", params=cmd.args, color="#4285ff", ttl_ms=1200)
        item = dict(
            cmd_id=s.cmd_id,
            line=cmd.raw,
            seq=frame.seq,
            frame_seq=frame.seq,
            mode=s.mode,
        )
        if point := target(cmd, frame):
            item["target"] = point
        if cmd.verb == "copy":
            # The picture is cut from the frame the model looked at, so it is
            # exactly what it asked for and nothing the client did not send.
            image = crop_png(frame, cmd.args)
            if image is None:
                return ExecResult(cmd, error="bad_command: nothing to copy in that region")
            item["image"] = image
        if cmd.verb in ELEMENT_REF_VERBS:
            if cmd.args.get("table") is None:
                return ExecResult(cmd, error="no element table")
            # The client resolves #N in this table and re-reads the element.
            item["element"] = dict(table=cmd.args["table"], n=cmd.args["el"])
            if cmd.args.get("ax_only"):
                # The line took the gate's fast path: no click or keys at the
                # element's centre if AX focus fails (ax_focus_failed).
                item["ax_only"] = True
        decided = s.clock.now()
        await s.label("Working")
        if self.stopping():
            # A stop or interrupt landed while the label went out: post nothing.
            return ExecResult(cmd, error=STOPPED_BEFORE_SEND)
        if cmd.verb != "release" and not self.releasing() and s.frame_hold(frame) is not None:
            # A hold can arrive during the gate, confirmation or label. Even
            # after recovery this line still belongs to its pre-hold frame.
            return ExecResult(cmd, error=s.held_message())
        if before or (cmd.verb == "type" and "voice.always" in s.capabilities):
            if cmd.verb != "type":  # text in the middle (an address, then Return) goes in pieces too
                before = [
                    piece
                    for line in before
                    for piece in (type_lines(parse_line(line)) if line.startswith("type ") else [line])
                ]
            *pieces, item["line"] = type_lines(cmd) if cmd.verb == "type" else [cmd.raw]
            for line in [*before, *pieces]:
                s.sent_cmd_id = s.cmd_id
                reply = await s.request(s.cmd_id, "computer.commands", 30, cmds=[{**item, "line": line}])
                if not reply or reply.get("ok") is not True:
                    return ExecResult(shown, error=(reply or {}).get("error") or "no acknowledgement")
                if self.stopping():
                    return ExecResult(cmd, error="interrupted: stopped while typing")
                s.serial += 1
                item["cmd_id"] = s.cmd_id = f"c_{s.serial:012d}"
        s.sent_cmd_id = s.cmd_id
        reply = await s.request(s.cmd_id, "computer.commands", 30, cmds=[item])
        if not reply or reply.get("ok") is not True:
            return ExecResult(cmd, error=(reply or {}).get("error") or "no acknowledgement")
        if cmd.verb in MUTATING:
            acked = s.clock.now()
            s.acted.append((acked, cmd.verb, cmd.raw))
            s.action_times.append(
                dict(
                    line=cmd.raw,
                    frame_t=frame.t,
                    decided_t=decided,
                    posted_t=client_to_session(reply.get("at"), s.ring.newest()),
                    acked_t=acked,
                )
            )
        if cmd.verb == "copy" and s.mode != "dry-run" and not self.clipboard_said:
            # The picture replaced whatever the user had copied: say so, once per task.
            self.clipboard_said = True
            await s.emit("say", text=CLIPBOARD_NOTICE)
        if cmd.verb == "scroll":  # "again" / "a little more" repeat it (instant.py)
            s.last_scroll = (s.clock.now(), cmd.args["dx"], cmd.args["dy"])
        at = reply.get("at")
        client_t = (
            float(at) if isinstance(at, (int, float)) and not isinstance(at, bool) and math.isfinite(at) else None
        )
        result = ExecResult(cmd, posted_t=s.clock.now(), posted_client_t=client_t)
        observed = reply.get("observed")
        if cmd.verb == "open" and isinstance(observed, dict) and observed.get("open") in OPEN_KINDS:
            result.opened_kind = observed["open"]
        if cmd.verb == "open" and s.mode == "drive" and isinstance(observed, dict):
            display = observed.get("opened_app")
            if isinstance(display, str) and display.isprintable() and len(display) <= 256:
                result.opened_app = display
        return result


# Client refusals the planner can work around. Nothing was posted for any of
# them, so another turn is safe. A safety denial, a failed post or anything
# unknown still stops the task, and so does every refusal in Drive mode, where
# the real pointer and keyboard are in play, but one: an app name nobody has.
# What a client's `observed.open` may say an `open` opened (docs/PROTOCOL.md).
OPEN_KINDS = frozenset({"app", "folder", "url", "draft"})

RECOVERY_HINTS = {
    "user_busy": "the user was typing or clicking the whole time, so nothing was posted. Do the same step again.",
    "no_target_app": 'no app is receiving input yet. Write open "App name" for the app you need, or click '
    "inside one of its windows first; system-wide shortcuts such as Spotlight do not work here.",
    "open_not_found": "no app or folder has that name on this computer. Use the exact app name, or do the job "
    "in an app that is already open.",
    "off_target_app": "this session is limited to one app, so another app or a folder cannot be opened. Do the "
    "task inside the shared app, or tell the user with say what you need them to share.",
    "element_disabled": "that element is disabled right now. Look at the screenshot for what must happen first.",
    "off_target_element": "that element is not in the app you are working in. Use the elements listed this turn.",
    "background_focus": "focusing that element would bring its app to the front, which Background mode never "
    "does. Click it by its position, or type into it with type #N; if it really needs focus, say so with say "
    "and ask the user to switch to Drive mode.",
}
MAX_RECOVERIES = 2  # refusals in a row before the task stops
FOCUS_REPORT_LAG_S = 1.2  # a client.state this long after a focus move reflects it


def _cmd_serial(cmd_id) -> int:
    """c_000000000012 -> 12; 0 for anything else (no command run yet)."""
    if isinstance(cmd_id, str) and cmd_id.startswith("c_") and cmd_id[2:].isdigit() and len(cmd_id) <= 24:
        return int(cmd_id[2:])
    return 0


def recoverable(error, mode, full_access=False):
    """The planner hint for a client refusal it may recover from, else None.
    With full access the user wants the task finished: every refusal but a
    stop is told to the planner, which tries another way."""
    if not isinstance(error, str):
        return None
    code = error.split(":")[0].strip()
    if full_access:
        if code == "interrupted" or "stopped by the user" in error or error == "no acknowledgement":
            return None
        return RECOVERY_HINTS.get(code) or f"{error[:160]}. Look at the screen again and do it another way."
    if mode not in ("background", "dry-run") and not (mode == "drive" and code == "open_not_found"):
        return None
    return RECOVERY_HINTS.get(code)


def client_to_session(at, frame):
    """A client-clock time on the session clock, offset by the newest frame
    (its client timestamp vs when it reached the brain; on loopback the
    upload time, a few ms, is the error). None without both."""
    client_ts = frame.meta.get("client_ts") if frame is not None else None
    if not isinstance(at, (int, float)) or not isinstance(client_ts, (int, float)):
        return None
    return at + (frame.t - client_ts)


class SessionBrain(Brain):
    recording: Recording | None = None
    _recoveries = 0
    stops_on_refused_line = False  # _dispatch below stops or recovers on each line

    def __init__(self, *args, **kwargs):
        self.job = ""  # the whole job this run is a step of (server/job.py)
        self.facts: list[str] = []  # what was read for it
        self.mailed: set[str] = set()  # who got a message in this job (shared by its steps)
        self._mail_to: set[str] = set()  # the draft that is open
        self.letter = ""  # a message written before this step (job.py)
        self.only_show = False  # the user wants to be shown, nothing is to be pressed (job.py)
        self.pages_tried: dict[str, int] = {}
        self.clicks_tried: dict = {}  # clicks of this task, by what was on the screen (_repeats)
        super().__init__(*args, **kwargs)
        if isinstance(self.executor, WireSink):
            self.executor.stopping = self._stopping
            self.executor.releasing = lambda: self._releasing

    def scene(self):
        front = getattr(self.executor.s, "ax_scene", None) or {}
        app, title = (_clean_text(front.get(k)) for k in ("app", "title"))
        return " - ".join(x for x in (title and title[:100], app and app.removesuffix(".exe")) if x)

    def open_windows(self):
        return list(getattr(self.executor.s, "ax_open", None) or [])

    async def _read_page(self, cmd, timing, assessment):
        """`read "what"`: the whole text of the page in front, also what is
        scrolled away, reduced to what the job needs."""
        if assessment:
            assessment.cancel()
        s = self.executor.s
        elements = await s.ax_query(text=True)
        page = s.page_text or "\n".join(str(e.get("title") or e.get("value") or "") for e in elements or [])
        found = await mind.extract(self.provider, self.job or self.task, cmd.args["text"], page) if page.strip() else ""
        self._turn_verbs.add("read")
        if found:
            self.facts.append(found)
            self.confirmed.append(f"{cmd.as_written} (ok, found: {found[:500]})")
        else:
            self.confirmed.append(f"{cmd.as_written} (not on this page)")
            self.feedback.append(
                "The page in front does not say that. Open another page or scroll, do not read it again."
            )
        timing.dispatched_t = self.clock.now()
        timing.extra["verdict"] = "allow"
        self._finish_timing(timing)

    def frontmost_app(self):
        """The client's last report (client.state); None in Private mode when
        another app is in front, or before the first report."""
        name = self.executor.s.state.get("frontmost_app")
        return name if isinstance(name, str) else None

    def notes_app(self):
        """The target app when the session has one (input goes only there),
        else the app the client reports in front."""
        return self.executor.s.target_app or self.frontmost_app()

    def clicks_keep_app(self):
        """Keys go to the target's process whatever a click hits: Background
        mode with a target app, or Private capture (Drive posts keys to the
        target's pid there). In Drive with Screen capture, or without a
        target, keys follow the app in front or the app last pointed at, and a
        click on a covered part of a window moves them."""
        s = self.executor.s
        return bool(s.target_app) and (s.mode == "background" or bool(s.private_capture))

    async def front_bundle(self):
        """The bundle id the client reports for the app input goes to
        (client.state `frontmost_bundle`: in Private mode the target's, only
        while it is in front). Trusted only from a report whose focus was read
        after the last command this session sent finished (`after_cmd` is that
        command): an older one may name Notes while a scroll since sent keys
        to Slack (a move or scroll does not mark focus as moved). No report
        that fresh: None, and Return asks."""
        s = self.executor.s
        bundle = s.state.get("frontmost_bundle")
        if not isinstance(bundle, str) or len(bundle) > 255 or self.client_focus() is None:
            return None
        focus = s.state.get("ax_focus")
        if not isinstance(focus, dict) or _cmd_serial(focus.get("after_cmd")) != s.serial:
            return None
        return bundle

    def _note_focus_moved(self):
        # Kept on the session, not this brain: each task (and each Insert)
        # gets a new brain, and the client's report may predate any of them.
        super()._note_focus_moved()
        s = self.executor.s
        s.focus_moved_t = self._focus_moved_t
        s.focus_moved_serial = s.serial

    def client_focus(self):
        """The focused element of the target app (the frontmost app without
        one) from the client's last client.state `ax_focus`: {role, title,
        context?}, where context is the title and text of the dialog around
        it. Untrusted app text, read only by the safety gate.

        None when the report may predate the last line that moved focus.
        `after_cmd` names the last command the client had run when it started
        reading focus; a focus-moving line with a later id makes the report
        stale however recently it arrived (a slow read reports old focus).
        A report without `after_cmd` counts only before any line moved focus.
        Also, a report counts only once it arrived FOCUS_REPORT_LAG_S after
        that line ran."""
        s = self.executor.s
        if getattr(s, "state_t", 0.0) < getattr(s, "focus_moved_t", 0.0) + FOCUS_REPORT_LAG_S:
            return None
        f = s.state.get("ax_focus")
        if not isinstance(f, dict):
            return None
        after = _cmd_serial(f.get("after_cmd"))
        if after < getattr(s, "focus_moved_serial", 0) or after > s.serial:
            # Older than the last focus move, or naming a command this
            # session never sent (c_999999999999): not a report to trust.
            return None
        role, title, context = (_clean_text(f.get(k)) for k in ("role", "title", "context"))
        if not role:
            return None
        el = {"role": role[:64]}
        if title:
            el["title"] = title
        if context:
            el["dialog"] = context
        return el

    async def _dispatch(self, cmd, timing, frame, assessment=None, plan=None):
        if cmd.verb == "point" or self.refuses(cmd):
            # Not sent to the client: the pointer lane returns lines, and each
            # one comes back through this method (cmd id, gate, client ack).
            # Guide mode refuses acting lines before they get a command id.
            return await Brain._dispatch(self, cmd, timing, frame, assessment, plan)
        s = self.executor.s
        if self.letter and cmd.verb in ("type", "el_type") and self._means_letter(cmd):
            cmd = self._with_letter(cmd)
            if assessment is not None:  # it judged the short form
                assessment.cancel()
                assessment = None
        if cmd.verb in ("say", "done") or cmd.verb in draw.ALL_DRAW_VERBS:
            if s.names_by_place() and (text := str(cmd.args.get("text") or "")) != (plain := for_people(text)):
                cmd = replace(cmd, args={**cmd.args, "text": plain})
                if cmd.verb in ("say", "done"):
                    cmd = replace(cmd, raw=f"{cmd.verb} {quote(plain)}")
        if cmd.verb == "read" and not self._stopping():
            return await self._read_page(cmd, timing, assessment)
        if (self.interrupted.is_set() or self.killswitch.stopped) and not self._releasing:
            self._not_run(cmd)
            if assessment:
                assessment.cancel()
            return
        if self.refuses_draw(cmd, timing, assessment):
            return  # over a limit or not drawable on this client: no command id, the run goes on
        if self.skips_past_stroke_limit(cmd, timing, assessment):
            return  # past this turn's mouse-drawing limit: no command id, the run goes on next turn
        if self.refuses_long_type(cmd, timing, assessment):
            return  # too long for Windows Drive: no command id, the model splits it next turn
        if self.refuses_doing(cmd, timing, assessment):
            return  # only to be shown: the model draws a frame around it
        if self.refuses_same_page(cmd, timing, assessment):
            return  # a page opened before in this run: the model goes another way
        if self.refuses_bad_text(cmd, timing, assessment):
            return  # it stands there already, or has a blank in it
        if self.refuses_invented_address(cmd, timing, assessment):
            return  # mail to an address nobody gave: the model looks for it or asks
        if not s.local:
            self.executor.held.keys = list(s.state.get("held", []))
        s.serial += 1
        s.cmd_id = f"c_{s.serial:012d}"
        # Where the line will act, so the overlay can fly there while the gate
        # decides (feedback only: nothing is posted before the gate allows it,
        # and a denied or stopped line never reaches the client).
        preview = target(cmd, frame) if cmd.verb in MUTATING and cmd.verb != "copy" and s.mode != "guide" else None
        cmd_id = s.cmd_id
        if preview:
            await s.emit("computer.safety.started", cmd_id=cmd_id, target=preview, frame_seq=frame.seq)
        else:
            await s.emit("computer.safety.started", cmd_id=cmd_id)
        try:
            await super()._dispatch(cmd, timing, frame, assessment, plan)
        finally:
            if preview and s.sent_cmd_id != cmd_id:
                # It showed where it would act but never went out (blocked,
                # declined, stale target, repeat guard, stopped): the client
                # takes the overlay back instead of leaving it on that target.
                with suppress(Exception):
                    await s.emit("computer.safety.finished", cmd_id=cmd_id, withdrawn=True)
        timing.extra["cmd_id"] = s.cmd_id
        if not timing.extra.get("error") and timing.extra.get("verdict") != "deny":
            self._keep_mail(cmd, frame)
        await self.report(timing)
        if timing.extra.get("repeat_skipped") or timing.extra.get("skipped"):
            # The repeat guard skipped it, or a stop landed while it was gated
            # and it was never sent: the stop or interrupt already in force
            # decides what happens next.
            return
        error = timing.extra.get("error")
        if error and (cmd.verb in draw.ALL_DRAW_VERBS or cmd.verb in READS_ITS_FRAME):
            # A drawing the client could not show (over a password field, too
            # many on screen, drawing paused), or an inspect the client failed:
            # the model gets the feedback line, nothing was acted on, the run
            # goes on. Interrupting here dropped the turn's `done`.
            return
        if error or timing.extra.get("verdict") == "deny":
            self._done_summary = None
            # A previous click may have succeeded. Its screen cannot verify the refused step.
            self._refused_turn = True
            self.interrupt("command rejected")
            if error == "stale_target":
                if not await s.ring.wait_for(lambda f: f.seq > frame.seq, 5):
                    self.killswitch.trigger("no fresh frame")
            elif (
                hint := recoverable(error, s.mode, getattr(s, "full_access", False))
            ) and self._recoveries < MAX_RECOVERIES:
                # The client refused the line and posted nothing: tell the
                # planner why and let it try another way on the next turn.
                self._recoveries += 1
                self.feedback.append(f"{cmd.raw} did not run ({error.split(':')[0]}): {hint}")
            else:
                self.killswitch.trigger("command failed or denied")
        elif cmd.verb == "note":
            await s.publish_tasks()
        elif cmd.verb in MUTATING:
            self._recoveries = 0
            if self.recording is not None and timing.extra.get("verdict") in ("allow", "confirm"):
                hit = None
                if cmd.verb in COORD_VERBS:
                    x, y = ("x1", "y1") if cmd.verb == "drag" else ("x", "y")
                    hit = self._hit(cmd.args[x], cmd.args[y])
                self.recording.acknowledge(cmd, hit)

    def _repeats(self, cmd):
        """Also True for a third click on the same thing while the front app
        shows the same controls: a small local model clicked a menu item it
        had already opened until the time ran out."""
        repeated = super()._repeats(cmd)
        if self.table is None or not self.executor.s.names_by_place():
            return repeated
        if cmd.verb not in ("click", "double", "el_press", "el_focus"):
            return repeated
        p = target(cmd, self.ring.newest())
        el = self._hit(p["x"], p["y"]) or p
        key = (cmd.verb in ("double",), el["x"], el["y"], tuple(self.table.lines()))
        self.clicks_tried[key] = n = self.clicks_tried.get(key, 0) + 1
        if n == 1:
            return repeated
        name = element_describe(el) if "role" in el else "that place"
        self.feedback.append(
            f"You already clicked {name} and it did its part: it is open or selected now. Clicking it again does "
            "nothing. Use a different element from the list for the next step, or write done if the task is complete."
        )
        return repeated or n > 2

    def _means_letter(self, cmd) -> bool:
        """The words that stand for it, a copy of its beginning (which a small
        model ended with "..." and sent), or whatever else would go into the
        field of the message: once it was the user's own request."""
        new, whole = (" ".join(x.split()).lower() for x in (cmd.args["text"], self.letter))
        if mind.READY.lower() in new or (len(new) >= 30 and new[:30] == whole[:30]):
            return True
        title = str(cmd.args["element"].get("title") or "") if cmd.verb == "el_type" else ""
        return bool(MESSAGE_FIELD.search(title))

    def _with_letter(self, cmd):
        where = f"#{cmd.args['el']} " if cmd.verb == "el_type" else ""
        return replace(cmd, args={**cmd.args, "text": self.letter}, raw=f"type {where}{quote(self.letter)}")

    def refuses_bad_text(self, cmd, timing, assessment) -> bool:
        """Text that is in the field already (a small model saw only the
        beginning of it and typed a whole letter five times), or that still
        has a blank like [Your Name]."""
        if not self.executor.s.names_by_place() or cmd.verb not in ("type", "el_type"):
            return False
        text = cmd.args["text"]
        if (blank := mind.BLANK.search(text)) and blank[0].lower() not in self.task.lower():
            self._refuse_softly(cmd, timing, assessment, f"{blank[0]} is a blank")
            self.feedback.append(f"Write the text without {blank[0]}: leave out what you do not know.")
            return True
        if cmd.verb != "el_type":
            return False
        has, new = (" ".join(str(x or "").split()) for x in (cmd.args["element"].get("value"), text))
        if len(has) < 3 or not (has == new or (len(has) >= 150 and new.startswith(has[:150]))):
            return False
        self._refuse_softly(cmd, timing, assessment, "that text is in the field already")
        self.feedback.append(f"Field #{cmd.args['el']} holds that text already, all of it. Do the step after it.")
        return True

    def refuses_doing(self, cmd, timing, assessment) -> bool:
        """Asked where the close button is, a small model closed the window."""
        if not self.only_show or cmd.verb not in MUTATING or cmd.verb in ("scroll", "open", "copy"):
            return False
        self._refuse_softly(cmd, timing, assessment, "the user asked to be shown, not to have it done")
        ref = f"#{cmd.args['el']}" if cmd.args.get("el") else "#N"
        self.feedback.append(
            "Nothing was pressed: the user wants to see where it is. Draw a frame around it with a few words, then say "
            f'where it is: box {ref} "here it is", then done.'
        )
        return True

    def refuses_same_page(self, cmd, timing, assessment) -> bool:
        """A small model went back and forth between two sites that did not
        load until its time ran out. Results of a search may be gone back to."""
        if not self.executor.s.names_by_place() or cmd.verb != "open" or "://" not in cmd.args["text"]:
            return False
        page = cmd.args["text"].strip().rstrip("/").lower()
        self.pages_tried[page] = n = self.pages_tried.get(page, 0) + 1
        if n <= (3 if "q=" in page else 1):
            return False
        self._refuse_softly(cmd, timing, assessment, "opened before in this task")
        self.feedback.append(
            f"You opened {page} before and it did not help, so it was not opened again. Use what is on the screen, or "
            'search: open "https://www.google.com/search?q=words+to+find", and open one of the results.'
        )
        return True

    def _refuse_softly(self, cmd, timing, assessment, why: str) -> None:
        """Not run and not a failure: the next turn goes another way."""
        self._not_run(cmd)
        if assessment is not None:
            assessment.cancel()
        timing.dispatched_t = self.clock.now()
        timing.extra.update(verdict="deny", soft=True)
        self.confirmed.append(f"{cmd.as_written} (not run: {why})")
        self.print(f"  REFUSED {cmd.raw}: {why}")
        self._finish_timing(timing)
        self._done_summary = None
        self._refused_turn = True
        self.interrupt("command rejected")

    def _keep_mail(self, cmd, frame) -> None:
        """Remember who a draft is for, and, once Send is pressed, that they
        have it: a model that lost its way wrote to the same company twice."""
        if to := addresses.recipients(cmd):
            self._mail_to = to if cmd.verb == "open" else self._mail_to | to
        elif self._mail_to and cmd.verb in ("el_press", "click"):
            el = cmd.args.get("element") or self._hit(cmd.args["x"], cmd.args["y"]) or {}
            if SENDS.search(str(el.get("title") or "")):
                self.mailed |= self._mail_to
                self._mail_to = set()

    def refuses_invented_address(self, cmd, timing, assessment) -> bool:
        s = self.executor.s
        if not s.names_by_place():
            return False
        words = [text for who, text in s.talk.lines if who == "User"] + [self.task, *self.facts, *self.hints]
        if (sent := sorted(addresses.recipients(cmd) & self.mailed)) and not AGAIN.search(" ".join(words[-3:])):
            self._refuse_softly(cmd, timing, assessment, f"a message went to {sent[0]} already")
            self.feedback.append(
                f"Your message to {sent[0]} went out already: that part is finished. Do what is left of the task, or "
                "write done. For another company without an address on its pages, say so in done."
            )
            return True
        address = s.addresses.invented(cmd, " ".join(words))
        if address is None:
            return False
        self._refuse_softly(cmd, timing, assessment, f"{address} stands on no page read so far")
        if self._recoveries < MAX_RECOVERIES:
            self._recoveries += 1
            self.feedback.append(
                f"{address} is a guess: it stands on no page you read and the user did not say it. Open the page with "
                "the contact address and read it there. If there is none, leave this one out and say so in done."
            )
        else:
            self.killswitch.trigger("no address was found to write to")
        return True

    def refuses_long_type(self, cmd, timing, assessment) -> bool:
        """A Windows Drive `type` line over WINDOWS_DRIVE_TYPE_CHARS is refused
        before it gets a command id or reaches the gate. The rest of the turn
        is skipped (a Return after it must not submit half a text) and the
        model is told to split the line; refused too often in a row, the task
        stops, as for a client refusal."""
        s = self.executor.s
        why = type_too_long(cmd, s.mode, s.platform)
        if why is None:
            return False
        self._not_run(cmd)
        if assessment is not None:
            assessment.cancel()
        timing.dispatched_t = self.clock.now()
        timing.extra["verdict"] = "deny"
        timing.extra["type_too_long"] = True
        self.confirmed.append(f"type ({len(cmd.args['text'])} characters) (refused: too long for Windows Drive)")
        self.print(f"  REFUSED type of {len(cmd.args['text'])} characters: over {WINDOWS_DRIVE_TYPE_CHARS}")
        self._log("type_too_long", chars=len(cmd.args["text"]))
        self._finish_timing(timing)
        self._done_summary = None
        self._refused_turn = True
        self.interrupt("command rejected")
        if self._recoveries < MAX_RECOVERIES:
            self._recoveries += 1
            self.feedback.append(why)
        else:
            self.killswitch.trigger("command failed or denied")
        return True

    async def report(self, timing):
        cmd_id = timing.extra.get("cmd_id")
        if cmd_id is None:
            # Refused in the brain before it got a command id (a system
            # shortcut in Background mode, guide mode, a drawing past its
            # limit): the client never ran it, so there is nothing to time.
            # Outside dry-run such a line still gets an app-response watcher,
            # and report_updates used to crash the task here.
            return
        c = timing.clocks()
        await self.executor.s.emit(
            "clock.report",
            cmd_id=cmd_id,
            obs=c["observation"],
            net=c["transport"],
            inf=c["inference"],
            line=c["line"],
            disp=c["dispatch"],
            app=c["app_response"],
            fb=c["feedback"],
        )

    async def report_updates(self):
        """Re-send clocks that gained app response or feedback since."""
        for t in self.timings:
            if t.app_response_t is not None and t.extra.get("reported") != (
                t.app_response_t,
                t.feedback_t,
            ):
                await self.report(t)
                t.extra["reported"] = (t.app_response_t, t.feedback_t)

    async def _turn(self, turn):
        result = await super()._turn(turn)
        await self.report_updates()
        return result

    async def run(self, task):
        result = await super().run(task)
        await self.report_updates()
        return result

    async def raw(self, lines):
        frame = self.ring.newest()
        if not frame or not lines:
            raise ValueError("need a frame and at least one command")
        # The table read for this frame, as a planner turn waits for it
        # (BrainLoop._turn): the client sends it just after the frame.
        table = await self.elements.wait_for(frame.seq, frame.width, frame.height) if self.elements else None
        commands = [parse_line(line, width=frame.width, height=frame.height, elements=table) for line in lines]
        if any(not isinstance(c, Command) or "\n" in line or "\r" in line for c, line in zip(commands, lines)):
            raise ValueError("invalid command batch")
        self.task = "Direct commands"
        # Keys an earlier act holds down turn these lines into chords, as in a turn.
        self._planned_held = set(self.gate.held)
        with self.acting():
            try:
                for i, cmd in enumerate(commands, 1):
                    if self.elements:
                        # The gate names what a pixel click lands on from this
                        # table (`_plan`, then the name and dialog floors). A
                        # direct command has no task words for the offline
                        # decider to score, so without it a click on Send ran
                        # as an ordinary click. Each line reads
                        # the table for the newest frame: an earlier line of
                        # the batch may have opened a dialog.
                        newest = self.ring.newest() or frame
                        self.table = await self.elements.wait_for(newest.seq, frame.width, frame.height)
                    t = self.clock.now()
                    await self._dispatch(cmd, ActionTiming(1, i, cmd.raw, frame.t, t, t, t, t), frame)
                    last = self.timings[-1].extra
                    if self.interrupted.is_set() or last["verdict"] == "deny" and not last.get("soft"):
                        break
            finally:
                # MCP act, Live act and Insert end here, and the caller then goes
                # back to Listening: never leave the mouse button down.
                await self._let_go_bounded("direct commands ended")
        return self.confirmed

    async def _release_after_stalled_move(self):
        """The move back stalled: send `release mouse` without waiting for
        its acknowledgement. The client runs lines in order, so the button
        goes up after the move, where it went down."""
        s = self.executor.s
        frame = self.ring.newest()
        if s.local or frame is None:
            return
        s.serial += 1
        s.cmd_id = f"c_{s.serial:012d}"
        item = dict(cmd_id=s.cmd_id, line="release mouse", seq=frame.seq, frame_seq=frame.seq, mode=s.mode)
        await s.emit("computer.commands", cmds=[item])
