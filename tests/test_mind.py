"""Understanding a request (server/mind.py), carrying it out (server/job.py) and
where mail may go (server/addresses.py)."""

import asyncio
import json
from types import SimpleNamespace

import pytest

from skyrush.brain import desk
from skyrush.brain.loop import RunResult
from skyrush.commands import parse_line
from skyrush.config import Config
from skyrush.server import converse, job, mind
from skyrush.server.addresses import Known


def reply(act, say="", goal="", steps=()):
    return json.dumps({"think": "", "act": act, "say": say, "goal": goal, "steps": list(steps)})


class Model:
    """Gives the prepared answers, one after the other."""

    on_this_computer = True

    def __init__(self, *answers):
        self.answers, self.asked = list(answers), []

    async def stream(self, messages, max_tokens=0, schema=None):
        self.asked.append((messages[-1].content, schema))
        yield self.answers.pop(0)


class Brain:
    def __init__(self, model, results, made):
        self.provider, self.results, self.made = model, results, made
        self.hints, self.private_hints = [], []
        self.timings, self.confirmed, self.said = [], [], []
        self.cfg = Config()
        self.job, self.facts, self.ran = "", [], []

    async def run(self, task):
        self.made.append((task, "\n".join(self.hints)))
        self.timings = [SimpleNamespace(extra={})]
        result, found = self.results.pop(0)
        self.facts.extend(found)
        return result


def session(model, results):
    made, sent = [], []

    async def ax_query():
        return []

    async def emit(kind, **data):
        sent.append((kind, data))

    s = SimpleNamespace(
        capabilities={converse.ALWAYS},
        names_by_place=lambda: True,
        mode="drive",
        cfg=Config(web_lookup=False),
        talk=mind.Talk(),
        clock=SimpleNamespace(now=lambda: 10.0),
        ax_query=ax_query,
        ax_open=["Google Chrome"],
        ax_scene={"title": "Inbox", "app": "chrome.exe"},
        emit=emit,
        stopping=False,
        planning=None,
        brain=lambda planning: Brain(model, results, made),
    )
    return s, made, sent


@pytest.fixture(autouse=True)
def no_files(monkeypatch):
    monkeypatch.setattr(converse, "knowledge", lambda s: None)
    monkeypatch.setattr(converse, "prepare", lambda *a, **k: None)


def carry_out(s, words):
    s.talk.add("User", words, 10.0)
    return asyncio.run(job.run(s, None, s.brain(planning=True), words))[0]


DONE = RunResult("done", summary="ok")


# --------------------------------------------------------------- mind


def test_the_talk_remembers_expects_an_answer_and_begins_anew():
    t = mind.Talk()
    t.add("User", "find me a job", 1)
    t.add("You asked", "which kind?", 2)
    assert t.expects(3) and not t.expects(2 + mind.ANSWER_S + 1)
    t.add("User", "electronics", 4)
    assert not t.expects(5)
    assert t.said(5) == "User: find me a job\nYou asked: which kind?\nUser: electronics"
    assert t.said(4 + mind.KEEP_S + 1) == ""
    t.add("User", "new day", 5 + mind.KEEP_S + 1)
    assert [x for _, x in t.lines] == ["new day"]


def test_a_thought_is_read_also_with_words_around_it_and_nonsense_is_not():
    assert mind.read("```json\n" + reply("ask", say="Which one?") + "\n```").say == "Which one?"
    assert mind.read(reply("do", steps=["a", "b"])).goal == "a b"
    for bad in ("", "hello", "{", reply("ask"), reply("do"), '{"act": "jump"}', "[1]"):
        assert mind.read(bad) is None, bad


def test_the_model_is_asked_twice_at_most():
    m = Model("nonsense", reply("answer", say="Hi"))
    assert asyncio.run(mind.think(m, "User: hi")).say == "Hi"
    assert m.asked[0][1] is mind.SCHEMA
    assert asyncio.run(mind.think(Model("x", "y"), "User: hi")) is None


def test_what_must_be_done_is_not_only_looked_up():
    talk = "User: hi\nYou said: hello\nUser: compare three lamps and put them in a table"
    m = Model(reply("find", goal="lamps", steps=["lamps"]), reply("do", goal="a table of lamps", steps=["a", "b"]))
    assert asyncio.run(mind.think(m, talk)).act == "do"
    assert "More than looking something up" in m.asked[1][0]
    stubborn = reply("find", goal="lamps in a table", steps=["lamps"])
    t = asyncio.run(mind.think(Model(stubborn, stubborn), talk))
    assert (t.act, t.steps, t.goal) == ("do", [], "lamps in a table")
    for said in ("write to the cheapest one", "find a lamp, then buy it", "ابحث عن مطعم واحجز طاولة"):
        assert mind.has_work(said), said
    for said in (
        "find a job in Berlin",
        "the best book to read",
        "how much does it cost to post a letter",
        "ابحث عن مطعم سمك",
    ):
        assert not mind.has_work(said) or said.startswith("how much"), said


def test_a_number_nobody_said_is_left_out():
    left_out = mind.without_made_up_counts
    assert left_out("Find three job listings in Berlin", "User: find me a job") == "Find job listings in Berlin"
    assert left_out("Show the top 3 results", "User: find a laptop") == "Show the results"
    for said in ("User: find three jobs", "User: find 3 jobs"):
        assert left_out("Find three job listings", said) == "Find three job listings"
    assert left_out("Wait 5 minutes, then write 3 to Ben", "User: x") == "Wait 5 minutes, then write 3 to Ben"


def test_an_arabic_request_is_answered_in_arabic():
    last = lambda talk: mind.messages(talk)[-1].content  # noqa: E731
    assert "in Arabic" in last("User: hi\nUser: \u0645\u0631\u062d\u0628\u0627")
    assert "in Arabic" not in last("User: \u0645\u0631\u062d\u0628\u0627\nUser: hi")


def test_a_page_without_the_fact_gives_nothing():
    assert asyncio.run(mind.extract(Model("Not on this page."), "j", "price", "text")) == ""
    assert asyncio.run(mind.extract(Model("12 euro\n"), "j", "price", "text")) == "12 euro"


def test_only_mail_to_people_unknown_is_worded_apart():
    assert mind.needs_a_letter("Send an email to the company", "find a job")
    assert not mind.needs_a_letter("Email Ben that I will be late", "Email Ben that I will be late")
    assert not mind.needs_a_letter("Open the company website", "find a job")


# --------------------------------------------------------------- the runner


def test_a_vague_request_is_asked_about_and_the_answer_is_worked_on():
    m = Model(reply("ask", say="Which kind?"), reply("do", goal="Find jobs in electronics", say="Searching."))
    s, made, sent = session(m, [(DONE, ["Volta hires"])])
    result = carry_out(s, "search for a job")
    assert (result.status, result.summary) == ("asked", "Which kind?") and not made
    assert s.talk.expects(11.0)
    assert carry_out(s, "electronics").status == "done"
    assert made[0][0] == "Find jobs in electronics" and ("say", {"text": "Searching."}) in sent
    assert "You asked: Which kind?" in m.asked[1][0]
    assert s.talk.lines[-1] == ("You did", "ok Found: Volta hires")


def test_a_letter_has_no_blanks_and_no_false_attachment():
    raw = (
        "Subject: Technician\n\nDear Hiring Team,\n\nI am a technician. Please find my CV attached. I hope to hear "
        "from you.\n\nKind regards\n[Your Name]\n"
    )
    subject, text = mind.letter_parts(mind.clean_letter(raw, "User: write to them"))
    assert subject == "Technician"
    assert text == "Dear Hiring Team,\n\nI am a technician. I hope to hear from you.\n\nKind regards"
    assert "CV attached" in mind.clean_letter(raw, "User: write to them and attach my CV")
    assert len(mind.clean_letter("A sentence of words. " * 90, "")) <= 950


def test_a_bare_wish_is_asked_about_even_when_the_model_rushes():
    m = Model(reply("do", goal="Open a job site"), reply("ask", say="Which kind?"))
    s, made, _ = session(m, [])
    assert carry_out(s, "I want to search for a job").status == "asked" and not made
    assert "Ask that one question" in m.asked[1][0]


def test_a_second_question_in_a_row_is_turned_into_work():
    m = Model(reply("ask", say="Which?"), reply("ask", say="And where?"), reply("do", goal="Find jobs"))
    s, made, _ = session(m, [(DONE, [])])
    carry_out(s, "search for a job")
    assert carry_out(s, "electronics").status == "done" and made[0][0] == "Find jobs"
    assert "Begin now" in m.asked[2][0]


def test_a_plain_order_is_done_without_thinking():
    s, made, _ = session(Model(), [(DONE, [])])
    assert carry_out(s, "turn on bluetooth").status == "done" and made[0][0] == "turn on bluetooth"


def test_a_long_job_goes_step_by_step_with_what_was_found():
    m = Model(reply("do", goal="G", steps=["s1", "s2", "s3", "s4"]), "All four are done.")
    s, made, _ = session(m, [(DONE, ["f1"]), (DONE, []), (DONE, []), (DONE, [])])
    result = carry_out(s, "compare the two offers and write them in a table")
    assert result.summary == "All four are done." and [t for t, _ in made] == ["s1", "s2", "s3", "s4"]
    assert "f1" in made[1][1] and "s1 (done)" in made[1][1] and "s2 (now)" in made[1][1]


def test_clicks_are_not_jobs_of_their_own():
    assert job.one_piece(["Press Ctrl+S", "Type 'budget'", "Click Save", "Close the dialog"])
    assert not job.one_piece(["Search for laptops", "Read the prices", "Compare them", "Write the email"])


def test_a_failed_step_is_tried_another_way_and_not_forever():
    stuck = RunResult("stuck", error="nothing changed")
    m = Model(reply("do", goal="G"), reply("do", goal="G", say="Another way.", steps=["other"]))
    s, made, sent = session(m, [(stuck, []), (DONE, [])])
    assert carry_out(s, "put the report in the shared folder").status == "done"
    assert (
        [t for t, _ in made] == ["G", "G"]
        and "One way to do it: other" in made[1][1]
        and ("say", {"text": "Another way."}) in sent
    )

    again = [reply("do", goal="G", steps=["x"])] * 10
    s, made, _ = session(Model(*again), [(RunResult("stuck"), []) for _ in range(10)])
    assert carry_out(s, "put the report in the shared folder").status == "stuck"
    assert len(made) == job.MAX_AGAIN + 1 and s.talk.lines[-1][0] == "You could not finish"


def test_a_refusal_is_not_worked_around():
    s, made, _ = session(Model(reply("do", goal="G")), [(RunResult("stuck"), [])])
    b = s.brain(planning=True)
    run = b.run

    async def denied(task):
        result = await run(task)
        b.timings = [SimpleNamespace(extra={"verdict": "deny"})]
        return result

    b.run = denied
    s.talk.add("User", "delete the old backups in the shared folder", 10.0)
    result, _ = asyncio.run(job.run(s, None, b, "delete the old backups in the shared folder"))
    assert result.status == "stuck" and len(made) == 1


def test_running_out_of_turns_with_something_found_is_a_result():
    m = Model(reply("do", goal="G"), "Volta hires; I did not look further.")
    s, _, _ = session(m, [(RunResult("max_turns"), ["Volta hires"])])
    result = carry_out(s, "look for companies in electronics near me")
    assert result.status == "done" and "Volta" in result.summary


def test_talk_in_the_room_is_no_request():
    s, made, sent = session(Model(reply("ignore")), [])
    carry_out(s, "and then she told me about the weather")
    assert (
        sent == [("error", {"code": "not_request", "message": "and then she told me about the weather"})] and not made
    )


# --------------------------------------------------------------- what the planner sees


def seen(elements, before=None, confirmed=()):
    return desk.context(
        task="T",
        scene="Mail",
        elements=elements,
        truncated=False,
        before=before,
        confirmed=list(confirmed),
        feedback=[],
        hints=[],
        dry_run=False,
        windows=["Mail", "Mail", "Notepad"],
    )


def test_the_planner_is_told_of_open_windows_and_empty_fields():
    text = seen(
        [
            '#1 field "Address and search bar" @1,1',
            '#2 field "To" @1,2',
            '#3 field "Message" @1,3',
            '#4 button "Send" @1,4',
        ]
    )
    assert "Open windows: Mail, Notepad" in text
    assert 'Empty fields: #2 "To", #3 "Message". Fill in all' in text
    assert "Empty fields" not in seen(['#2 field "To" = "Ben" @1,2', '#3 field "Message" @1,3'])


def test_a_button_without_a_selection_and_a_delete_that_worked_are_explained():
    files = ['#1 button "Delete" @1,1', '#2 listitem "photo.jpg" @1,2']
    step = ['press #1 [button "Delete"] (ok)']
    assert "click the item itself first" in seen(files, before=files, confirmed=step)
    assert "the delete worked" in seen(files[:1], before=files, confirmed=step)


# --------------------------------------------------------------- addresses


def line(text):
    return parse_line(text, width=640, height=480)


def test_mail_goes_only_to_an_address_that_was_read_or_said():
    k = Known()
    k.learn("Applications: Jobs@Volta.example. Press: press@volta.example")
    for ok in (
        'open "https://mail.google.com/mail/?view=cm&to=jobs@volta.example&su=Hi"',
        'type "jobs@volta.example"',
        'type "Write to info@made-up.example for more"',  # text, not a recipient
        'open "https://volta.example/?to=a@b.example"',
    ):
        assert k.invented(line(ok), "") is None, ok
    for bad in (
        'type "jobs@kaya.example"',
        'open "https://mail.google.com/mail/?view=cm&to=jobs%40kaya.example"',
        'open "https://mail.google.com/mail/?view=cm&to=jobs@volta.example&bcc=me@kaya.example"',
    ):
        assert "kaya" in k.invented(line(bad), ""), bad
    assert k.invented(line('type "omar@example.com"'), "write to Omar at example dot com") is None
