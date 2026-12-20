"""What SkyRush does without clicking: checking the computer, drawing by name,
drawing freely, and looking something up on the web."""

import asyncio
import json
from types import SimpleNamespace

import pytest

from skyrush import draw, figures, health, lookup, quick
from skyrush.brain import desk
from skyrush.commands import Command, parse_line
from skyrush.config import Config
from skyrush.server import artist, job, mind

from test_mind import Model, no_files, reply, session  # noqa: F401 (no_files: a fixture for every test here)

GB = 1024**3


# ------------------------------------------------------------------- health


@pytest.mark.parametrize(
    "said, language",
    [
        ("how is my computer", "en"),
        ("is my computer healthy", "en"),
        ("why is my laptop so slow", "en"),
        ("did any apps crash", "en"),
        ("كيف حال جهازي", "ar"),
        ("هل الكمبيوتر بحالة جيدة", "ar"),
        ("turn off my computer", None),
        ("how is my computer connected", None),
        ("what is the best computer", None),
        ("how are you", None),
    ],
)
def test_a_question_about_the_computer_is_known_without_a_model(said, language):
    assert health.asked(said) == language
    steps = quick.plan(said)
    assert (steps[0].health if steps else None) in (language, "", None)
    assert bool(steps and steps[0].health) is (language is not None)


FACTS = {
    "disks": [{"name": "C:", "total": 500 * GB, "free": 4 * GB}, {"name": "D:", "total": 500 * GB, "free": 400 * GB}],
    "memory": {"total": 16 * GB, "free": 8 * GB, "percent": 50},
    "memory_of": [("chrome.exe", 3 * GB)],
    "cpu": 12,
    "busy": [("chrome.exe", 9)],
    "crashes": [("Game.exe", 3, "2026-01-01T10:00:00.000Z")],
    "battery": 80,
    "battery_holds": 92,
}


def test_the_summary_says_what_is_wrong_first():
    told = health.report(FACTS, "en").splitlines()
    assert told[0] == "# Your computer needs attention"
    assert told[1].startswith("✗ Disk C: has 4.0 GB free of 500 GB")
    assert told[2].startswith("⚠ Programs that closed suddenly in 7 days: Game ×3")
    assert any(line.startswith("✓ Memory is 50% used") and "chrome 3.0 GB" in line for line in told)
    assert health.report({}, "en") == "# Your computer is in great shape"
    assert health.report(FACTS, "ar").startswith("# جهازك يحتاج عناية")


# ------------------------------------------------------------------ figures


def one(line):
    return parse_line(line, width=1000, height=600)


@pytest.mark.parametrize(
    "said, line",
    [
        ("draw a like", 'figure "👍"'),
        ("Draw a thumbs up on the screen.", 'figure "👍"'),
        ("please draw a big red circle", 'figure "circle" color=red'),
        ("ارسم لايك على الشاشة", 'figure "👍"'),
        ("ارسم قلب أحمر", 'figure "heart" color=red'),
        ("draw a dragon", 'figure "🐉"'),
        ("clear the drawing", "clear"),
        ("امسح الرسم", "clear"),
    ],
)
def test_what_has_a_name_is_drawn_at_once(said, line):
    steps = quick.plan(said)
    assert [s.lines for s in steps] == [[line]]
    cmd = one(line)
    assert isinstance(cmd, Command) and cmd.verb in ("figure", "clear")
    assert quick.is_request(said), "heard by the open microphone too"


@pytest.mark.parametrize("said", ["draw a cat in paint", "draw an arrow to the button", "draw a man with a hat"])
def test_what_needs_thought_goes_to_the_model(said):
    assert figures.asked(said) is None


def test_a_figure_line_knows_symbols_names_and_places():
    assert one('figure "thumbs up"').raw == 'figure "👍"'
    placed = one('figure 10 20 300 200 "star" color=yellow keep')
    assert placed.raw == 'figure 10 20 300 200 "star" color=yellow keep'
    grid = draw.to_frame(parse_line('figure 100 100 500 500 "cat"', width=1000, height=1000), 2000, 1000)
    assert (grid.args["x"], grid.args["w"]) == (200, 1000)
    for bad in ('figure "my uncle Bob"', 'figure 1 2 "star"', "figure 1 2 3 4", 'figure 900 10 300 20 "star"'):
        assert not isinstance(one(bad), Command), bad


def test_a_shape_may_be_filled_and_a_stroke_may_keep_its_corners():
    line = "stroke 1 1 50 1 30 40 1 1 color=red straight fill"
    assert one(line).raw == line
    assert not isinstance(one("line 1 1 5 5 fill"), Command)


def test_the_models_drawing_is_placed_in_the_middle_of_the_screen():
    text = """Here is a hat:
circle 50 50 10 color=red fill
stroke 0 0, 100 100 color=nocolor width=3
box 90 90 30 30 fill
line 5 5 5 5
scribble 1 2 3"""
    lines = artist.placed(text, 1000, 500)
    assert lines == [
        "circle 500 250 28 color=red fill",
        "stroke 360 110 640 390 width=3",
        "box 612 362 28 28 fill",
    ]
    assert all(isinstance(parse_line(x, width=1000, height=500), Command) for x in lines)


# ------------------------------------------------------------------- lookup

SEARCH_PAGE = """
<div class="result results_links results_links_deep web-result result--ad"><a class="result__a" href="https://ad.example/">Buy</a></div>
<div class="result results_links results_links_deep web-result "><h2><a rel="nofollow" class="result__a"
 href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fjobs.example%2Flist&amp;rut=1">Jobs &amp; more</a></h2>
 <a class="result__snippet" href="x">Technician <b>jobs</b> in Berlin</a></div>"""


def test_results_come_without_advertisements():
    (page,) = lookup.results(SEARCH_PAGE)
    assert (page.title, page.url, page.about) == (
        "Jobs & more",
        "https://jobs.example/list",
        "Technician jobs in Berlin",
    )


def test_a_page_becomes_words_and_links():
    text, links = lookup.words_of(
        "<nav>Menu one two</nav><script>bad()</script><h1>Open jobs</h1><p>Two places</p>"
        '<a href="/job/7">Electronics technician, Berlin</a><a href="/x">no</a>',
        "https://jobs.example/list",
    )
    assert "Open jobs" in text and "Menu" not in text and "bad" not in text
    assert links == [("Electronics technician, Berlin", "https://jobs.example/job/7")]


def test_of_a_long_page_the_lines_about_it_are_kept():
    page = "\n".join(["Start"] + [f"nothing here {i}" for i in range(400)] + ["Laptop X costs 579 euro"])
    kept = lookup.best_parts(page, {"laptop", "costs"}, 600)
    assert kept.startswith("Start") and "579" in kept and len(kept) <= 700


@pytest.mark.parametrize(
    "url",
    ["http://127.0.0.1/", "http://localhost:8765/", "file:///c:/x", "http://192.168.1.1/", "http://[::1]/", "ftp://a"],
)
def test_this_computer_and_its_network_are_never_read(url):
    assert asyncio.run(lookup._public(url)) is False


def test_a_lookup_step_is_told_from_work_in_an_app():
    assert lookup.is_lookup("Search the web for electronics companies in Germany")
    assert lookup.is_lookup("Find a company that makes sensors")
    for step in ("Find the email from Omar", "Search for music on YouTube", "Open the file", "Find the Save button"):
        assert not lookup.is_lookup(step), step


def choice(answer="", best="", more="", name="", facts=(), others=()):
    d = {"think": "", "name": name, "answer": answer, "facts": facts, "others": others, "best": best, "more": more}
    return json.dumps(d)


def web(pages):
    asked = []

    async def get(queries):
        asked.append(queries)
        return pages.pop(0)

    return get, asked


def test_one_decision_after_one_search_and_a_second_search_only_when_nothing_fits():
    page = lookup.Page(
        "List", "https://a.example/", "", "Job A in Berlin", [("Job A in Berlin now", "https://a.example/1")]
    )
    get, asked = web([[page]])
    found = asyncio.run(lookup.find(Model(choice("Job A in Berlin", "P1.L1")), "", "a job", ["jobs"], get=get))
    assert (found.answer, found.url, found.read) == ("Job A in Berlin", "https://a.example/1", True)
    closed = lookup.Page("Closed", "https://b.example/", "Job B")
    get, asked = web([[page], [closed]])
    found = asyncio.run(
        lookup.find(Model(choice("", "", "better words"), choice("# Job B", "P1")), "", "a job", ["jobs"], get=get)
    )
    assert asked == [["jobs"], ["better words"]] and found.read is False
    get, _ = web([[]])
    assert asyncio.run(lookup.find(Model(), "", "a job", ["jobs"], get=get)) is None


def test_the_page_that_is_opened_is_the_one_of_the_answer():
    a = lookup.Page(
        "List", "https://a.example/", "", "Lamp Uno 20 euro", [("Lamp Uno by ACME", "https://a.example/uno")]
    )
    b = lookup.Page("Lamp Duo review", "https://b.example/duo", "Lamp Duo is fine")
    pages = [a, b]
    assert lookup.chosen("P1", "", pages) == ("https://a.example/", True)
    assert lookup.chosen("P1.L1", "Lamp Uno", pages) == ("https://a.example/uno", True)
    assert lookup.chosen("P2", "Lamp Uno", pages)[0] == "https://a.example/uno", "the mark was the wrong one"
    assert lookup.chosen("P1.L1", "Lamp Duo", pages) == ("https://b.example/duo", False)
    for made_up in ("https://evil.example/", "P9.L1", ""):
        assert lookup.chosen(made_up, "", pages)[0] == ""


def test_a_choice_is_written_with_its_name_facts_reason_and_others():
    c = lookup.read_choice(
        choice("It fits.", "P1", name="Lamp Uno", facts=["✓ 20 euro", ""], others=["Lamp Duo, 25 euro"])
    )
    assert lookup.worded(c) == "# Lamp Uno\n✓ 20 euro\nIt fits.\n- Lamp Duo, 25 euro"
    assert lookup.worded(lookup.read_choice(choice("It is 9°C."))) == "It is 9°C."


def test_a_drawing_is_drawn_while_it_is_written_and_ends_when_it_repeats():
    def lines(*pieces, small=True):
        class Writes:
            on_this_computer = small

            async def stream(self, messages, max_tokens=0):
                for p in pieces:
                    yield p

        async def all_of_it():
            return [x async for x in artist.drawing(Writes(), "a house", "", 1000, 500)]

        return asyncio.run(all_of_it())

    house, tree = 'figure 0 0 50 50 "🏠"', 'figure 50 0 50 100 "tree"'
    two = ['figure 360 110 140 140 "🏠"', 'figure 500 110 140 280 "🌳"']
    for small in (True, False):
        assert lines(house[:9], house[9:] + "\n" + tree, small=small) == two
        assert lines(f"{house}\n{tree}\n{house}\n{tree}\n", small=small) == two


def test_a_small_models_scene_is_large_and_nothing_hides_another():
    rabbit, carrot = artist.arranged(['figure 10 10 100 100 "🐇"', 'figure 10 10 100 100 "🥕"'], 1600, 900)
    (a, _), (b, _) = artist._fills(rabbit), artist._fills(carrot)
    assert b[0] > a[0] + 0.5 * a[2], "beside it"
    assert max(a[1] + a[3], b[1] + b[3]) - min(a[1], b[1]) >= 0.5 * 900 * artist.SHARE
    assert artist.arranged([], 1600, 900) == []
    assert artist.placed('figure 0 0 50 50 "👨\u200d🦽"', 1000, 500)[0].endswith('"👨"')


def test_when_a_list_was_chosen_the_best_thing_on_it_is_chosen_next():
    links = [(f"Technician {n} Berlin", f"https://jobs.example/{n}") for n in "ABCDEF"]
    page = lookup.Page("6 jobs in Berlin", "https://jobs.example/", "", "Technician A to F", links)
    get, asked = web([[page]])
    model = Model(
        choice("Many.", "P1", name="Technician jobs in Berlin"), choice("Near.", "P1.L2", name="Technician B Berlin")
    )
    found = asyncio.run(lookup.find(model, "", "a job", ["jobs"], get=get))
    assert (found.url, found.answer) == ("https://jobs.example/B", "# Technician B Berlin\nNear.") and len(asked) == 1


def test_finding_something_ends_with_the_best_page_open_and_one_answer(monkeypatch):
    async def find(provider, talk, want, queries, tell=None):
        assert queries == ["electronics technician jobs Berlin"]
        await tell(5)
        return lookup.Found("# Technician at ACME\n✓ Berlin", "https://acme.example/job")

    monkeypatch.setattr(lookup, "find", find)
    model = Model(
        reply(
            "find", "Looking.", "A job for an electronics technician in Berlin", ["electronics technician jobs Berlin"]
        )
    )
    s, _, sent = session(model, [])
    s.cfg = Config()
    s.talk.add("User", "find me an electronics technician job in Berlin", 1.0)
    ran = []
    b = s.brain(planning=True)

    async def raw(lines):
        ran.extend(lines)

    b.raw = raw
    result, _ = asyncio.run(job.run(s, SimpleNamespace(id="t"), b, "find me an electronics technician job in Berlin"))
    assert result.status == "done" and result.summary.startswith("# Technician at ACME")
    assert ran == ['open "https://acme.example/job"'], "one page, not tab after tab"
    assert "https://acme.example/job" in s.talk.said(10.0)
    assert ("computer.label.updated", {"label": "Working", "detail": "Comparing 5 pages"}) in sent


def test_after_a_few_pages_the_planner_is_told_to_decide():
    confirmed = [f'open "https://site{i}.example/" (ok)' for i in range(desk.MANY_PAGES)]
    confirmed.insert(0, 'open "https://www.google.com/search?q=x" (ok)')
    ask = dict(task="t", scene="", elements=[], truncated=False, before=None, feedback=[], hints=[], dry_run=False)
    assert "Open no other" in desk.context(confirmed=confirmed, **ask)
    assert "Open no other" not in desk.context(confirmed=confirmed[:3], **ask)


def test_the_mind_may_choose_to_find():
    t = mind.read(reply("find", "ok", "the weather in Paris", ["weather Paris"]))
    assert (t.act, t.steps) == ("find", ["weather Paris"])
