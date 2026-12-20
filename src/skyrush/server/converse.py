"""Talking to the agent while it works, for clients with the `converse` capability.

The Windows overlay shows the agent's replies in a box on the screen, so the
user can speak to it at any time. Before a request becomes a task, it may be:

  a status question   "ما الذي يحدث؟", "what are you doing?": answered at once
                      from what the running task did, no model involved, and
                      the task goes on
  something to learn  "تذكر ...", "remember ...": a standing rule; "هذا خطأ ...",
                      "that was wrong ...": a correction of the last task;
                      "أحسنت", "good job": the last task was right
  anything else       while a task runs, it stops and the new request starts,
                      told what it interrupted, so "no, use Chrome" works.
                      For a client that always listens (`voice.always`) only
                      such a correction stops it; another request waits its
                      turn (Session.enqueue)

With `voice.always` the microphone stays open, so speech that is not a request
(a meeting, a video, people in the room) changes nothing (quick.is_request),
and half a sentence waits for its other half.

Whole utterances or clear prefixes only: "remember the milk" typed into a
list by a task is not affected, and everything unclear stays a task. Learning
is written only for the app that started the brain (session.owner), to the
user's own file on this computer (learn/store.py).
"""

from __future__ import annotations

import re

from .. import quick
from ..audio.utterance import _norm
from ..learn import Knowledge, LearnError

CAPABILITY = "converse"
# The microphone is open all the time; requests queue up instead of replacing each other.
ALWAYS = "voice.always"
# Half a sentence is kept this long for its other half.
JOIN_S = 4.0
# A request for the model waits this long: people pause in the middle of a
# long one, and what they say next belongs to it. Known requests never wait.
MORE_S = 0.7
MAX_REPLY = 600
# This long after the last word of a conversation, the next one may go on with it.
TALKING_S = 40.0

_STATUS = {
    _norm(s)
    for s in (
        # Arabic: standard, Gulf, Levantine, Egyptian, Moroccan
        "ما الذي يحدث",
        "ما الذي يحدث الآن",
        "ماذا يحدث",
        "ماذا يحدث الآن",
        "ماذا تفعل",
        "ماذا تفعل الآن",
        "ما الذي تفعله",
        "ما الذي تفعله الآن",
        "أين وصلت",
        "إلى أين وصلت",
        "ما الوضع",
        "هل انتهيت",
        "هل أنت تعمل",
        "وش تسوي",
        "وش صار",
        "وين وصلت",
        "شو عم تعمل",
        "شو عم بصير",
        "شو صار",
        "بتعمل إيه",
        "إيه اللي بيحصل",
        "وصلت لفين",
        "شنو كدير",
        "واش كدير",
        "أش كدير",
        "شنو كيوقع",
        "فين وصلتي",
        "واش ساليتي",
        # English
        "what's happening",
        "what is happening",
        "what's happening now",
        "what's going on",
        "what is going on",
        "what are you doing",
        "what are you doing now",
        "status",
        "how is it going",
        "how far are you",
        "are you done",
        "are you finished",
        # French
        "que fais-tu",
        "tu fais quoi",
        "qu'est-ce que tu fais",
        "qu'est-ce qui se passe",
        "où en es-tu",
        "t'en es où",
        "tu as fini",
    )
}

_RULE = re.compile(
    "^(?:تذك\u0651?ر(?:ي)?(?:\\s+أن(?:ه|ك)?)?|احفظ\\s+(?:هذه\\s+)?القاعدة|من\\s+الآن\\s+فصاعد(?:ا|ًا|اً)"
    r"|remember(?:\s+that)?|from\s+now\s+on|new\s+rule"
    r"|souviens[- ]toi(?:\s+que)?|à\s+partir\s+de\s+maintenant)\s*[:،,]?\s+(?P<rest>.+)$",
    re.I | re.S,
)
_WRONG = re.compile(
    r"^(?:(?:هذا\s+|كان\s+هذا\s+)?خط[أا]|ليس\s+(?:هكذا|كذلك)|that(?:'s|\s+is|\s+was)\s+wrong|wrong"
    r"|c'est\s+faux|c'était\s+faux)(?:\s*[:،,.!]\s*|\s+|$)(?P<rest>.*)$",
    re.I | re.S,
)
_RIGHT = {
    _norm(s)
    for s in (
        "أحسنت",
        "صحيح",
        "ممتاز",
        "هذا صحيح",
        "عمل جيد",
        "good job",
        "well done",
        "that was right",
        "that's right",
        "perfect",
        "bien joué",
        "c'est parfait",
        "parfait",
    )
}

# Whole answers to an open confirmation. Anything else is a new request, and
# the confirmation is dropped with the task it belongs to (a no).
_YES = {_norm(s) for s in ("نعم", "أجل", "أوافق", "موافق", "إيه", "واخا", "yes", "yes please", "i agree", "oui")}
_NO = {_norm(s) for s in ("لا", "لا شكرا", "لا تفعل", "no", "no thanks", "don't", "do not", "non")}

_ARABIC = re.compile(r"[\u0600-\u06ff\u0750-\u077f]")

# What each command does, for the status answer. Only the verb is shown for
# typing: the typed text can be private and is already on the screen.
_STEPS = {
    "ar": {
        "click": "ضغطت على الشاشة",
        "double": "ضغطت مرتين",
        "drag": "سحبت عنصرًا",
        "scroll": "مررت الصفحة",
        "type": "كتبت نصًا",
        "press": "ضغطت {rest}",
        "open": "فتحت {rest}",
        "move": "حركت الفأرة",
        "wait": "انتظرت",
        "inspect": "نظرت عن قرب",
    },
    "en": {
        "click": "clicked",
        "double": "double-clicked",
        "drag": "dragged something",
        "scroll": "scrolled",
        "type": "typed text",
        "press": "pressed {rest}",
        "open": "opened {rest}",
        "move": "moved the pointer",
        "wait": "waited",
        "inspect": "looked closer",
    },
}
_WORDS = {
    "ar": {
        "working": "أعمل على: {task}.",
        "steps": "آخر ما فعلته: {steps}.",
        "thinking": "أنظر إلى الشاشة وأفكر في الخطوة الأولى.",
        "idle": "لا أعمل على شيء الآن.",
        "last_done": "آخر مهمة اكتملت: {task}.",
        "last_stopped": "آخر مهمة توقفت قبل أن تكتمل: {task}.",
        "saved": "حفظتها: {rule}",
        "corrected": "فهمت. سأفعلها بهذه الطريقة في المرة القادمة.",
        "noted_wrong": "فهمت أنها كانت خطأ. قل لي ما الصحيح وسأتذكره.",
        "right": "سعيد بذلك. سأتذكر أن هذه الطريقة صحيحة.",
        "not_saved": "لم أحفظها: {why}",
    },
    "en": {
        "working": "Working on: {task}.",
        "steps": "Last steps: {steps}.",
        "thinking": "Looking at the screen and planning the first step.",
        "idle": "I am not working on anything now.",
        "last_done": "The last task is done: {task}.",
        "last_stopped": "The last task stopped before it was done: {task}.",
        "saved": "Saved: {rule}",
        "corrected": "Understood. I will do it that way next time.",
        "noted_wrong": "Understood, that was wrong. Tell me what is right and I will remember it.",
        "right": "Good. I will remember that this way is right.",
        "not_saved": "Not saved: {why}",
    },
}


def language_of(text: str) -> str:
    """ "ar" when the text is written in Arabic, else "" (not known)."""
    return "ar" if _ARABIC.search(text or "") else ""


def is_status_question(text: str) -> bool:
    return _norm(text) in _STATUS


def rule_in(text: str) -> str | None:
    m = _RULE.match(text.strip())
    return m["rest"].strip() if m else None


def correction_in(text: str) -> str | None:
    """What the user said after "that was wrong", "" for the bare words, None otherwise."""
    m = _WRONG.match(text.strip())
    return m["rest"].strip() if m else None


def describe_step(line: str, lang: str) -> str | None:
    verb, _, rest = line.strip().partition(" ")
    words = _STEPS["ar" if lang == "ar" else "en"].get(verb.lower())
    return words.format(rest=rest.strip().strip('"')[:40]) if words else None


def status_text(session, lang: str) -> str:
    w = _WORDS["ar" if lang == "ar" else "en"]
    task = session.tasks.get(session.current) if session.current else None
    if task is None:
        done = session.tasks.list()
        if not done:
            return w["idle"]
        last = done[-1]
        key = "last_stopped" if last.id in session.stopped else "last_done"
        return f"{w['idle']} {w[key].format(task=last.title[:160])}"
    steps = []
    if session.planning is not None:
        for t in session.planning.timings:
            extra = t.extra or {}
            if extra.get("verdict") == "deny" or extra.get("error"):
                continue
            if (said := describe_step(t.command, lang)) and said not in steps[-1:]:
                steps.append(said)
    now = w["steps"].format(steps=("، " if lang == "ar" else ", ").join(steps[-3:])) if steps else w["thinking"]
    return f"{w['working'].format(task=task.title[:160])} {now}"[:MAX_REPLY]


def knowledge(session) -> Knowledge | None:
    """The user's learning file: only for the app that started this brain."""
    cfg = session.cfg
    if not (session.owner and getattr(cfg, "learning", False) and getattr(cfg, "data_dir", "")):
        return None
    return Knowledge.in_data_dir(cfg.data_dir)


def learn_from(session, text: str, lang: str) -> str | None:
    """Save a rule or feedback the user said; the reply, or None when `text` is neither."""
    w = _WORDS["ar" if lang == "ar" else "en"]
    rule, fix, right = rule_in(text), correction_in(text), _norm(text) in _RIGHT
    if rule is None and fix is None and not right:
        return None
    k = knowledge(session)
    if k is None:
        return None
    if rule is None and not k.last():
        return None  # nothing finished yet to give feedback on: let it be a request
    try:
        if rule is not None:
            return w["saved"].format(rule=k.add_rule(rule))
        k.feedback(right, fix or "")
    except (LearnError, OSError) as exc:
        return w["not_saved"].format(why=exc)
    return w["right"] if right else w["corrected"] if fix else w["noted_wrong"]


async def overheard(session, text: str) -> None:
    """Speech from a microphone that is always open: was it for the agent?"""
    held, at = session.half_said
    session.half_said = ("", 0.0)
    if held and session.clock.now() - session.talk_s - at <= JOIN_S:
        text = held.rstrip(" .,!?…-") + " " + text
    if quick.is_mute(text):
        await session.emit("error", code="stop_listening", message="The microphone is off.")
        return
    if quick.unfinished(text):
        session.half_said = (text, session.clock.now())
        return
    answers = bool(session.confirming) and _norm(text) in _YES | _NO
    changes = session.turn_busy() and quick.redirects(text)
    known = is_status_question(text) or rule_in(text) is not None
    now = session.clock.now()
    replies = session.talk.expects(now)
    # In a conversation people do not start every sentence like a command:
    # the model hears those too, and says when one was not for it.
    # Not during a job: talk in the room would wait in line behind it.
    idle = not session.turn_busy() and not session.waiting
    talking = idle and bool(session.talk.lines) and now - session.talk.at <= TALKING_S and len(text.split()) >= 3
    if not (answers or changes or known or replies or talking or quick.is_request(text)):
        await session.emit("error", code="not_request", message=text[:200])
        return
    if not (answers or known) and not quick.plan(text) and await session.says_more(MORE_S):
        session.half_said = (text, session.clock.now())
        return
    await user_says(session, text)


async def user_says(session, text: str) -> None:
    """One request from the user, typed or spoken (the module docstring)."""
    lang = language_of(text)
    busy = session.turn_busy()
    if session.confirming and (answer := _norm(text)) in _YES | _NO:
        session.resolve(session.confirming, answer in _YES)
        return
    if is_status_question(text) and (busy or session.tasks.list()):
        await session.emit("say", text=status_text(session, lang))
        return
    if (reply := learn_from(session, text, lang)) is not None:
        await session.emit("say", text=reply[:MAX_REPLY])
        return
    note = None
    if ALWAYS in session.capabilities and not (busy and quick.redirects(text)):
        await session.enqueue(text, answer=session.talk.expects(session.clock.now()))
        return
    if busy:
        note = interrupted_hint(session)
        await session.stop()
    await session.start(text, user=True, note=note)


def interrupted_hint(session) -> str | None:
    task = session.tasks.get(session.current) if session.current else None
    if task is None:
        return None
    did = []
    if session.planning is not None:
        did = [t.command[:120] for t in session.planning.timings if not (t.extra or {}).get("error")][-6:]
    return (
        f"The user interrupted an unfinished task, {task.title[:300]!r}, with this request"
        + (f" (already done there: {'; '.join(did)})" if did else "")
        + ". If the request corrects or adds to that task, finish that task the corrected way. "
        "If it is a different task, do only the new one."
    )


def prepare(session, brain, text: str, note: str | None = None) -> None:
    """Before planning: the user's language, what it interrupted, what was learned."""
    if not brain.cfg.language:
        brain.cfg.language = language_of(text)
    if asks(text):
        brain.hints.append(ANSWER_DESK if brain.cfg.desk else ANSWER)
    if note:
        brain.hints.append(note)
        brain.private_hints.append(note)
    if (k := knowledge(session)) is not None:
        from ..cli_learn import apply_hint

        apply_hint(brain, k, text, lambda _: None)


def finished(session, brain, task, status: str, outcome: str) -> None:
    """After a task: keep it as the last run, so feedback and save-last have something to refer to."""
    if (k := knowledge(session)) is None:
        return
    from ..cli_learn import executed_steps

    frame = session.ring.newest()
    steps = executed_steps(brain.timings, getattr(frame, "width", None), getattr(frame, "height", None))
    k.remember_run(task.title, outcome, status, steps)


# A small local model met "which app is on my screen?" by opening the app.
_QUESTION = re.compile(
    r"(?:what|which|who|whose|when|where|why|how|is|are|was|were|does|did|do (?:i|we|you|they))\b", re.I
)
ANSWER = (
    "The user asks a question. If the picture shows the answer, reply with one line only: "
    'done "<the answer in a full sentence>". Open, click and type nothing for it. '
    "Only when the answer is not on the screen, do what finds it."
)

ANSWER_DESK = (
    "The user asks a question. Once the picture shows the answer, write it with done in a full sentence, and open, "
    "click and type nothing more. Only when the answer is not on the screen, do what finds it."
)


def asks(text: str) -> bool:
    """`text` is a question, not a request put as one ("can you open ...?")."""
    return bool(_QUESTION.match(text.strip()))


async def warm_ollama(provider: str, cfg) -> None:
    """Load the local model while the user is still speaking. Ollama unloads
    it after a few idle minutes, and a cold 8B took 15 s here. Loopback only;
    nothing about the screen or the request is sent. Never raises."""
    vendor, _, model = provider.partition(":")
    if vendor != "ollama" or not model:
        return
    from .. import engine

    if engine.current is not None:
        await engine.warm()
        return
    import httpx

    from ..local_first import is_loopback

    try:
        url = cfg.base_url("ollama")
        if not url or not is_loopback(url):
            return
        base = url.rstrip("/").removesuffix("/v1")
        async with httpx.AsyncClient(timeout=120, trust_env=False) as c:
            await c.post(f"{base}/api/generate", json={"model": model, "keep_alive": "30m"})
    except Exception:
        return
