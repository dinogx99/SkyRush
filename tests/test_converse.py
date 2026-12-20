"""Talking to the agent while it works (server/converse.py, capability `converse`)."""

import asyncio
import json
from types import SimpleNamespace

import pytest

from brain_host import as_brain_host
from skyrush import local_first
from skyrush.brain.prompt import system_prompt
from skyrush.config import Config
from skyrush.learn import Knowledge
from skyrush.server import converse, dispatch
from skyrush.server.session import Session


def test_status_questions_are_whole_utterances_in_several_languages():
    for text in ("ما الذي يحدث؟", "ماذا تفعل الآن", "واش كدير؟", "What's happening?", "que fais-tu ?"):
        assert converse.is_status_question(text), text
    for text in ("افتح المفكرة", "what's happening in the news", "اكتب ماذا تفعل"):
        assert not converse.is_status_question(text), text


def test_rules_and_corrections_need_a_clear_start():
    assert converse.rule_in("تذكر أن تستخدم كروم دائما") == "تستخدم كروم دائما"
    assert converse.rule_in("Remember that I use Firefox") == "I use Firefox"
    assert converse.rule_in("احفظ الملف") is None, "save the file is a task"
    assert converse.correction_in("هذا خطأ، اضغط على زر الحفظ") == "اضغط على زر الحفظ"
    assert converse.correction_in("wrong") == ""
    assert converse.correction_in("wrongly named file, fix it") is None


def test_steps_are_told_without_the_typed_text():
    assert converse.describe_step('type "my secret plan"', "ar") == "كتبت نصًا"
    assert converse.describe_step('open "Notepad"', "ar") == "فتحت Notepad"
    assert converse.describe_step("press ctrl+s", "en") == "pressed ctrl+s"
    assert converse.describe_step('say "x"', "en") is None


def session(tmp_path, owner=True, capabilities=("converse",)):
    sent = []

    async def send(raw):
        sent.append(json.loads(raw))

    cfg = Config(provider="fake", decider="fake", stt="fake", data_dir=str(tmp_path))
    s = Session(cfg, ws=SimpleNamespace(send=send))
    s.owner = owner
    s.capabilities = set(capabilities)
    return s, sent


def said(sent):
    return [m["data"]["text"] for m in sent if m["type"] == "say"]


def test_a_status_question_is_answered_and_the_task_goes_on(tmp_path):
    async def run():
        s, sent = session(tmp_path)
        t = s.tasks.add("اكتب رسالة إلى سارة", activate=True)
        s.current = t.id
        s.job = asyncio.create_task(asyncio.sleep(60))
        step = lambda line, **extra: SimpleNamespace(command=line, extra=extra)  # noqa: E731
        s.planning = SimpleNamespace(
            timings=[step('open "Notepad"'), step("click 1 2", error="x"), step('type "private words"')]
        )
        await converse.user_says(s, "ما الذي يحدث؟")
        assert not s.job.done(), "the task was not stopped"
        s.job.cancel()
        (reply,) = said(sent)
        assert "اكتب رسالة إلى سارة" in reply and "فتحت Notepad" in reply
        assert "private words" not in reply and "ضغطت على الشاشة" not in reply

    asyncio.run(run())


@pytest.mark.parametrize(("word", "answer"), [("نعم", True), ("yes.", True), ("لا", False), ("No!", False)])
def test_a_spoken_yes_or_no_answers_the_open_confirmation(tmp_path, word, answer):
    async def run():
        s, _ = session(tmp_path)
        s.job = asyncio.create_task(asyncio.sleep(60))
        s.confirming = "c1"
        s.pending["c1"] = asyncio.get_running_loop().create_future()
        await converse.user_says(s, word)
        assert s.pending["c1"].result() is answer and not s.job.done()
        s.job.cancel()

    asyncio.run(run())


def test_a_new_request_mid_task_stops_it_and_says_what_it_interrupted(tmp_path):
    async def run():
        s, _ = session(tmp_path)
        t = s.tasks.add("open the report in Edge", activate=True)
        s.current = t.id
        s.job = asyncio.create_task(asyncio.sleep(60))
        seen = {}

        async def start(text, user=False, note=None):
            seen.update(text=text, user=user, note=note, busy=s.turn_busy())

        s.start = start
        await converse.user_says(s, "no, use Chrome")
        assert seen["text"] == "no, use Chrome" and seen["user"] and not seen["busy"]
        assert "open the report in Edge" in seen["note"]
        assert t.id in s.stopped

    asyncio.run(run())


@pytest.mark.parametrize("owner", [True, False])
def test_only_the_app_that_started_the_brain_teaches_it(tmp_path, owner):
    async def run():
        s, sent = session(tmp_path, owner=owner)
        started = []

        async def start(text, user=False, note=None):
            started.append(text)

        s.start = start
        await converse.user_says(s, "تذكر أن تستخدم كروم")
        rules = Knowledge.in_data_dir(tmp_path).rules()
        if owner:
            assert rules == ["تستخدم كروم"] and not started and "حفظتها" in said(sent)[0]
        else:
            assert rules == [] and started == ["تذكر أن تستخدم كروم"]

    asyncio.run(run())


def test_a_correction_becomes_a_lesson_of_the_last_run(tmp_path):
    async def run():
        s, sent = session(tmp_path)
        k = Knowledge.in_data_dir(tmp_path)
        k.remember_run("save the file", "saved", "done", ["press ctrl+s"])
        await converse.user_says(s, "that was wrong, use the Save button")
        (lesson,) = k.lessons()
        assert lesson["correction"] == "use the Save button" and not lesson["good"]
        assert said(sent)

    asyncio.run(run())


def test_prepare_sets_the_language_and_brings_what_was_learned(tmp_path):
    s, _ = session(tmp_path)
    Knowledge.in_data_dir(tmp_path).add_rule("use Chrome")
    brain = SimpleNamespace(cfg=SimpleNamespace(language=""), hints=[], private_hints=[])
    converse.prepare(s, brain, "افتح الموقع", "interrupted")
    assert brain.cfg.language == "ar"
    assert brain.hints == brain.private_hints and brain.hints[0] == "interrupted"
    assert any("use Chrome" in h for h in brain.hints)


def test_windows_clients_that_open_apps_are_told_how():
    plain = system_prompt(platform="windows", app_client=True)
    opens = system_prompt(platform="windows", app_client=True, opens=True)
    assert 'open "Notepad"' not in plain
    assert 'open "Notepad"' in opens and "Press win to open Start" not in opens and "cmd+v" not in opens
    assert system_prompt(platform="linux", app_client=True, opens=True) == system_prompt(platform="linux")


def as_it_is(_cfg, name, _pulled):
    return name


def test_serve_local_first_picks_the_fast_speech_model_for_the_users_language(monkeypatch):
    from skyrush.audio import local_speech

    ready = {"parakeet:v3", "whisper:turbo", "auto:local"}
    monkeypatch.setattr(local_speech, "problem", lambda spec: None if spec in ready else "missing")
    cfg = Config()
    local_first.for_serve(cfg, lambda _: False, lambda: ["qwen3-vl:8b-instruct"], as_it_is)
    assert cfg.provider == "ollama:qwen3-vl:8b-instruct" and cfg.stt == "auto:local", (
        "the quick model, and the careful one"
    )
    arabic = Config(stt_language="ar")
    local_first.for_serve(arabic, lambda _: False, lambda: ["qwen3-vl:8b-instruct"], as_it_is)
    assert arabic.stt == "auto:local"
    named = Config(stt="off")
    named.named = {"provider", "stt"}
    local_first.for_serve(named, lambda _: False, lambda: ["qwen3-vl:8b-instruct"], as_it_is)
    assert named.stt == "off" and named.provider == Config().provider


# ------------------------------------------------------- an open microphone (voice.always)
def listening(tmp_path, monkeypatch, owner=True, results=None, elements=()):
    """A session with an open microphone whose client carries out every line."""
    from io import BytesIO

    from PIL import Image

    from skyrush.server.session import HEADER

    as_brain_host(monkeypatch, "windows")
    s, sent = session(tmp_path, owner, ("converse", "voice.always", "windows.control", "full.access", "ax.query"))
    s.platform, s.mode, s.modes = "windows", "drive", {"dry-run", "drive"}
    s.full_access = owner
    s.consent = True
    ran = []
    plain = s.ws.send

    async def send(raw):
        await plain(raw)
        m = json.loads(raw)
        d = m["data"]
        if m["type"] == "computer.commands":
            ran.extend(c["line"] for c in d["cmds"])
            out = [
                dict(cmd_id=c["cmd_id"], ok=c["line"] not in (results or {}), at=1.0, observed={"via": "test"})
                | ({"error": results[c["line"]]} if c["line"] in (results or {}) else {})
                for c in d["cmds"]
            ]
            reply("computer.command.results", results=out)
        elif m["type"] == "ax.query":
            reply("ax.result", query_id=d["query_id"], app="Test", elements=list(elements), frame=[128, 96])

    def reply(kind, **data):
        asyncio.get_running_loop().create_task(s.receive(json.dumps({"type": kind, "id": "c", "data": data})))

    s.ws.send = send
    jpeg = BytesIO()
    Image.new("RGB", (128, 96), "white").save(jpeg, "JPEG")
    s.frame = lambda seq=1: s.media(HEADER.pack(1, 0.5, seq) + jpeg.getvalue())
    s.frame()
    return s, sent, ran


async def settled(s):
    async with asyncio.timeout(10):
        while (s.runner is not None and not s.runner.done()) or s.turn_busy():
            await asyncio.sleep(0.01)


def test_requests_said_in_a_row_run_one_after_the_other(tmp_path, monkeypatch):
    async def run():
        s, sent, ran = listening(tmp_path, monkeypatch)
        await converse.overheard(s, "Open Notepad and type hello.")
        await converse.overheard(s, "Then the revenue went up, you know")
        await converse.overheard(s, "Close Notepad.")
        await settled(s)
        assert ran == ['open "Notepad"', 'type "hello"', 'open "close window Notepad"']
        assert [m["data"]["code"] for m in sent if m["type"] == "error"] == ["not_request"]
        assert not [m for m in sent if m["type"] == "confirm.request"], "full access does not ask"

    asyncio.run(run())


def test_the_model_plans_only_what_is_left(tmp_path, monkeypatch):
    async def run():
        s, _, ran = listening(tmp_path, monkeypatch, results={'open "Zzz"': "open_not_found"})
        planned = []

        async def start(text, user=False, note=None, plan=False, key=None):
            planned.append((text, note, plan, key is not None))
            s.job = asyncio.create_task(asyncio.sleep(0))

        s.start = start
        await converse.overheard(s, "open settings and turn on dark mode")
        await settled(s)
        await converse.overheard(s, "open Zzz")
        await settled(s)
        asyncio.get_running_loop().call_later(0.05, s.frame, 2)
        await converse.overheard(s, "click on the blue button")
        await settled(s)
        assert ran == ['open "settings"', 'open "Zzz"']
        assert [p[0] for p in planned] == ["turn on dark mode", "open Zzz", "click on the blue button"]
        assert 'open "settings"' in planned[0][1] and "open_not_found" in planned[1][1]
        assert all(p[2] for p in planned) and [p[3] for p in planned] == [False, True, True]

    asyncio.run(run())


def test_a_named_button_is_clicked_at_once(tmp_path, monkeypatch):
    async def run():
        button = dict(role="button", title="Delete report", x=20, y=40, w=40, h=20)
        s, sent, ran = listening(tmp_path, monkeypatch, elements=[button])
        asyncio.get_running_loop().call_later(0.05, s.frame, 2)
        await converse.overheard(s, "click on delete report")
        await settled(s)
        assert ran == ["click 40 50"], sent
        assert not [m for m in sent if m["type"] == "confirm.request"]

    asyncio.run(run())


def test_stop_clears_what_waits_and_half_a_sentence_is_joined(tmp_path, monkeypatch):
    async def run():
        s, sent, ran = listening(tmp_path, monkeypatch)
        s.job = asyncio.create_task(asyncio.sleep(60))
        await converse.overheard(s, "open notepad")
        await converse.overheard(s, "open paint")
        assert len(s.waiting) == 2 and [t for t in said(sent) if t.startswith("Next")]
        await s.listen(b"", transcript="Cancel that.")
        await settled(s)
        assert not s.waiting and ran == []
        await converse.overheard(s, "Open...")
        assert ran == [] and s.half_said[0]
        await converse.overheard(s, "Notepad.")
        await settled(s)
        assert ran == ['open "Notepad"']
        await converse.overheard(s, "Stop listening.")
        assert sent[-1]["data"]["code"] == "stop_listening"

    asyncio.run(run())


@pytest.mark.parametrize(
    ("owner", "line", "asks"),
    [
        (True, "press alt+f4", False),
        (True, "press shift+del", False),
        (False, "press alt+f4", True),
        (True, 'type "Set-MpPreference -DisableRealtimeMonitoring $true"', True),
    ],
)
def test_full_access_is_the_owners_and_keeps_the_worst_behind_a_yes(tmp_path, monkeypatch, owner, line, asks):
    from skyrush.commands import parse_line
    from skyrush.server.dispatch import WireGate

    async def run():
        s, _, _ = listening(tmp_path, monkeypatch, owner=owner)
        gate = WireGate(s, None)
        cmd = parse_line(line)
        v = gate.ordered_verdict(cmd, gate.rule_check(cmd))
        assert (v.action != "allow") is asks, v

    asyncio.run(run())


def test_ask_first_keeps_the_questions_with_full_access(tmp_path, monkeypatch):
    from skyrush.commands import parse_line
    from skyrush.server.dispatch import WireGate

    async def run():
        s, _, _ = listening(tmp_path, monkeypatch)
        gate = WireGate(s, None)
        cmd = parse_line("press alt+f4")
        assert gate.ordered_verdict(cmd, gate.rule_check(cmd)).action == "allow"
        s.ask_first = True
        assert gate.ordered_verdict(cmd, gate.rule_check(cmd)).action == "confirm"

    asyncio.run(run())


def test_paying_asks_once_with_full_access(tmp_path, monkeypatch):
    from skyrush.commands import parse_line
    from skyrush.safety.gate import Verdict
    from skyrush.server.dispatch import WireGate

    async def run():
        s, _, _ = listening(tmp_path, monkeypatch)
        s.current = s.tasks.add("buy the blue shoes", activate=True).id
        gate = WireGate(s, None)
        cmd, why = parse_line("click 10 10"), Verdict("confirm", "risk 0.9 >= 0.6")
        assert gate.ordered_verdict(cmd, why).action == "confirm"
        s.paying_ok = s.current
        assert gate.ordered_verdict(cmd, why).action == "allow"

    asyncio.run(run())


def test_long_text_goes_out_in_pieces_that_join_to_the_same_text():
    text = 'He said "go on" \\ then left.\n' * 12 + "x" * 250
    cmd = dispatch.parse_line("type " + json.dumps(text, ensure_ascii=False), width=100, height=100)
    lines = dispatch.type_lines(cmd)
    pieces = [dispatch.parse_line(line, width=100, height=100).args["text"] for line in lines]
    assert "".join(pieces) == text and max(map(len, pieces)) <= dispatch.TYPE_PIECE and len(pieces) > 5
    short = dispatch.parse_line('type "hi"', width=100, height=100)
    assert dispatch.type_lines(short) == ['type "hi"']


def test_the_local_model_gets_room_for_two_pictures():
    cfg, made = Config(), []

    def post(url, body):
        made.append((url, body))
        return True

    name = "qwen3-vl:8b-instruct"
    assert local_first.with_room(cfg, name, [name], post) == name + "-skyrush"
    ((url, body),) = made
    assert url.endswith(":11434/api/create") and body["from"] == name and body["parameters"] == {"num_ctx": 8192}
    assert local_first.with_room(cfg, name, [name, name + "-skyrush"], post) == name + "-skyrush" and len(made) == 1
    assert local_first.with_room(cfg, "llava:7b", ["llava:7b"], post) == "llava:7b" and len(made) == 1
    assert local_first.with_room(cfg, name, [name], lambda *a: False) == name
    from skyrush.commands import NORM1000, model_space

    assert model_space(name + "-skyrush") == NORM1000


def test_a_question_is_told_apart_from_a_request():
    for text in ("Which app is on my screen right now?", "what does this error say", "Do I have new mail?"):
        assert converse.asks(text), text
    for text in ("Open notepad", "Can you open Chrome?", "Do the dishes list again", "whatever, close it"):
        assert not converse.asks(text), text


def test_words_that_answer_our_question_are_for_us(tmp_path, monkeypatch):
    async def run():
        s, sent, _ = listening(tmp_path, monkeypatch)
        taken = []
        s.enqueue = lambda text, answer=False: taken.append((text, answer)) or asyncio.sleep(0)
        await converse.overheard(s, "In electronics, as a technician.")
        assert not taken and sent[-1]["data"]["code"] == "not_request"
        s.talk.add("You asked", "Which kind of job?", s.clock.now())
        await converse.overheard(s, "In electronics, as a technician.")
        assert taken == [("In electronics, as a technician.", True)]

    asyncio.run(run())


def test_a_planner_is_kept_from_guessed_addresses_and_from_going_in_circles(tmp_path, monkeypatch):
    class Scripted:
        on_this_computer, name = True, "scripted"
        turns = [
            'open "https://jobs.example/"',
            'open "https://jobs.example/"',
            'type "boss@made-up.example"',
            'type "jobs@volta.example"',
            'done "ok"',
        ]
        asked = []

        async def stream(self, messages, **kw):
            self.asked.append(str(messages[-1].content))
            yield (self.turns.pop(0) if self.turns else 'done "ok"') + "\n"

    async def run():
        link = dict(n=1, role="link", title="Apply: jobs@volta.example", x=20, y=40, w=40, h=20)
        s, _, _ = listening(tmp_path, monkeypatch, elements=[link])
        b = s.brain(planning=True)
        b.provider = Scripted()
        s.planning = b
        ticks = 1

        async def film():
            nonlocal ticks
            while True:
                await asyncio.sleep(0.03)
                ticks += 1
                s.frame(ticks)

        filming = asyncio.create_task(film())
        await asyncio.wait_for(b.run("apply at the company"), 20)
        filming.cancel()
        page, again, guess, read = b.confirmed  # this session only shows what it would do
        assert "not run" not in page and "not run: opened before" in again
        assert "not run: boss@made-up.example" in guess and "not run" not in read and "jobs@volta" in read
        told = " ".join(Scripted.asked)
        assert "You opened https://jobs.example before" in told
        assert "boss@made-up.example is a guess" in told

    asyncio.run(run())


def test_a_prepared_text_is_typed_whole_once_and_without_blanks(tmp_path, monkeypatch):
    letter = "Dear team,\n\n" + "I would like to work with you. " * 8 + "\n\nKind regards"

    class Scripted:
        on_this_computer, name = True, "scripted"
        turns = [
            'type #1 "Dear team, I would like to work with you. I would..."',
            'type #1 "write to the company"',
            'type #2 "Kind regards [Your Name]"',
            'done "ok"',
        ]
        asked = []

        async def stream(self, messages, **kw):
            self.asked.append(str(messages[-1].content))
            yield (self.turns.pop(0) if self.turns else 'done "ok"') + "\n"

    async def run():
        body = dict(n=1, role="textfield", title="Message", value="", x=20, y=10, w=60, h=30)
        note = dict(n=2, role="textfield", title="Note", value="", x=20, y=60, w=60, h=20)
        s, _, ran = listening(tmp_path, monkeypatch, elements=[body, note])
        b = s.brain(planning=True)
        b.provider, b.letter, b.executor.scripted = Scripted(), letter, False
        s.planning = b
        ticks = 1

        async def film():
            nonlocal ticks
            while True:
                await asyncio.sleep(0.03)
                ticks += 1
                if any(x.startswith("type ") for x in ran):
                    body["value"] = letter[:200]  # the client sends so much of a long text
                s.frame(ticks)

        filming = asyncio.create_task(film())
        await asyncio.wait_for(b.run("write to the company"), 20)
        filming.cancel()
        typed = "".join(json.loads(x.removeprefix("type ")) for x in ran if x.startswith("type "))
        assert typed == letter, ran
        _, again, blank, _ = b.confirmed
        assert "in the field already" in again and "[Your Name] is a blank" in blank
        assert "holds that text already" in " ".join(Scripted.asked)

    asyncio.run(run())


def test_nobody_gets_the_same_mail_twice(tmp_path, monkeypatch):
    class Scripted:
        on_this_computer, name = True, "scripted"
        turns = ['type #1 "jobs@volta.example"', "press #2", 'type #1 "jobs@volta.example"', 'done "ok"']
        asked = []

        async def stream(self, messages, **kw):
            self.asked.append(str(messages[-1].content))
            yield (self.turns.pop(0) if self.turns else 'done "ok"') + "\n"

    async def run():
        to = dict(n=1, role="textfield", title="To", value="", x=20, y=10, w=60, h=20)
        send = dict(n=2, role="button", title="Send", x=20, y=60, w=60, h=20)
        s, _, ran = listening(tmp_path, monkeypatch, elements=[to, send])
        s.addresses.learn("jobs@volta.example")
        b = s.brain(planning=True)
        b.provider, b.executor.scripted = Scripted(), False
        s.planning = b
        ticks = 1

        async def film():
            nonlocal ticks
            while True:
                await asyncio.sleep(0.03)
                ticks += 1
                s.frame(ticks)

        filming = asyncio.create_task(film())
        await asyncio.wait_for(b.run("write to the company"), 20)
        filming.cancel()
        assert ran.count('type "jobs@volta.example"') == 1 and b.mailed == {"jobs@volta.example"}, (ran, b.confirmed)
        assert "went out already" in " ".join(Scripted.asked)

    asyncio.run(run())


def test_asked_to_be_shown_nothing_is_pressed(tmp_path, monkeypatch):
    class Scripted:
        on_this_computer, name = True, "scripted"
        turns = ["press #1", "click 20 10", "press alt+f4", 'done "top right"']
        asked = []

        async def stream(self, messages, **kw):
            self.asked.append(str(messages[-1].content))
            yield (self.turns.pop(0) if self.turns else 'done "ok"') + "\n"

    async def run():
        close = dict(n=1, role="button", title="Close", x=20, y=10, w=60, h=20)
        s, _, ran = listening(tmp_path, monkeypatch, elements=[close])
        b = s.brain(planning=True)
        b.provider, b.executor.scripted, b.only_show = Scripted(), False, True
        s.planning = b
        ticks = 1

        async def film():
            nonlocal ticks
            while True:
                await asyncio.sleep(0.03)
                ticks += 1
                s.frame(ticks)

        filming = asyncio.create_task(film())
        await asyncio.wait_for(b.run("show me where the close button is"), 20)
        filming.cancel()
        assert not [x for x in ran if x.startswith(("press", "click"))], ran
        assert "Nothing was pressed" in " ".join(Scripted.asked)

    asyncio.run(run())
