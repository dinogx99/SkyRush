"""Requests that need no model, and telling them from talk (src/skyrush/quick.py)."""

import pytest

from skyrush import quick
from skyrush.commands import Command, parse_line


def shape(text):
    """The lines, "click:NAME", the instant kind or "model:REST" of every step."""
    out = []
    for s in quick.plan(text):
        for line in s.lines:
            assert isinstance(parse_line(line), Command), line
        out.append(
            f"model:{s.title}"
            if s.rest
            else f"click:{s.name}"
            if s.name
            else s.intent.kind
            if s.intent
            else "; ".join(s.lines)
        )
    return out


@pytest.mark.parametrize(
    ("text", "steps"),
    [
        ("Open Notepad.", ['open "Notepad"']),
        ("Okay, can you open YouTube for me, please?", ['open "https://www.youtube.com"']),
        ("open whatsapp", ['open "whatsapp"']),  # the app; its site only when it is not installed
        ("go to github.com", ['open "https://github.com"']),
        ("open notepad and type hello world", ['open "notepad"', 'type "hello world"']),
        ("search for the weather in Rome", ['open "https://www.google.com/search?q=the+weather+in+Rome"']),
        ("Search for cats on YouTube.", ['open "https://www.youtube.com/results?search_query=cats"']),
        ("search for salt and pepper", ['open "https://www.google.com/search?q=salt+and+pepper"']),
        ("type salt and pepper", ['type "salt and pepper"']),
        ("type hello and then press enter", ['type "hello"', "press return"]),
        ("close notepad", ['open "close window notepad"']),
        ("Close it.", ['open "close window"']),
        ("close this tab", ["press control+w"]),
        ("new tab", ["press control+t"]),
        ("delete everything", ["press control+a; press forwarddelete"]),
        ("turn the volume up", ["press volumeup"]),
        ("click on the save button", ["click:save"]),
        ("send it", ["click:send"]),
        ("scroll down", ["scroll"]),
        ("open the settings and turn on dark mode", ['open "settings"', "model:turn on dark mode"]),
        (
            "open chrome and search for flights to Paris and tell me the cheapest one",
            [
                'open "chrome"',
                'open "https://www.google.com/search?q=flights+to+Paris"',
                "model:tell me the cheapest one",
            ],
        ),
    ],
)
def test_common_requests_run_without_a_model(text, steps):
    assert shape(text) == steps


@pytest.mark.parametrize(
    "text",
    [
        "write an email to Sara about the meeting",
        "reply to the last message",
        "book a flight to Paris and open the calendar",  # the first part needs the model: keep the order
        "search the page",
        "delete the report and empty the trash",
        "",
    ],
)
def test_the_rest_goes_to_the_model_whole(text):
    assert quick.plan(text) == []


def test_playing_and_installing_begin_at_the_right_page():
    assert shape("play lofi music on youtube") == [
        'open "https://www.youtube.com/results?search_query=lofi+music"',
        "model:play the first video about lofi music",
    ]
    assert shape("install VLC")[0] == 'open "https://apps.microsoft.com/search?query=VLC"'


@pytest.mark.parametrize(
    "text",
    [
        "Yeah, I think we should go with the second option.",
        "So the revenue went up last quarter",
        "call me when you get home",
        "Right, so next week we have the meeting",
        "thank you",
        "like I said before",
        "What are you doing tonight?",
        "the open source model is better",
    ],
)
def test_talk_in_the_room_is_not_a_request(text):
    assert not quick.is_request(text)


@pytest.mark.parametrize(
    "text",
    [
        "install VLC media player",
        "Can you reply to Sara's message?",
        "what is on my screen",
        "skyrush what time is it",
        "close it",
        "summarize this page",
        "افتح المفكرة",
    ],
)
def test_requests_are_heard(text):
    assert quick.is_request(text)


def test_stop_mute_and_changes():
    for text in ("stop", "Cancel it.", "no, stop", "okay stop everything", "cancel the task", "stop stop"):
        assert quick.is_stop(text), text
    for text in ("stop the video", "cancel my subscription", "stop by the store", "quit notepad"):
        assert not quick.is_stop(text), text
    assert quick.is_mute("stop listening") and not quick.is_mute("stop")
    assert quick.redirects("no, use Chrome") and quick.redirects("use Edge instead")
    assert not quick.redirects("open Edge")


def test_half_a_sentence_waits():
    assert quick.unfinished("Open") and quick.unfinished("open notepad and") and quick.unfinished("search for...")
    assert not quick.unfinished("open notepad") and not quick.unfinished("select all")


def el(title, role="button", x=10, y=10, **more):
    return dict(title=title, role=role, x=x, y=y, w=40, h=20, **more)


def test_a_name_on_the_screen_is_found_only_when_it_is_clear_which():
    els = [el("File"), el("Save"), el("Save as", x=80), el("Save", role="text", x=200)]
    assert quick.find(els, "save") == {**els[1], "_name": "save"}
    assert quick.find([el("Delete report"), el("Delete folder", x=90)], "delete") is None
    assert quick.find([el("Send", enabled=False)], "send") is None
    assert quick.find(els, "print") is None


def test_sizes_and_volume_act_on_what_is_open():
    for text in ("make the Chrome window bigger", "maximize the chrome window", "make chrome full screen"):
        (step,) = shape(text)
        assert step.lower().startswith('open "maximize window') and "chrome" in step.lower(), text
    assert shape("set the volume to 30 percent") == ['open "volume 30"']


@pytest.mark.parametrize("text", ["search for a job", "find me a flight", "I want to search for a job"])
def test_what_depends_on_the_user_is_talked_over_first(text):
    assert not any(step.startswith("open") for step in shape(text))
    assert not quick.is_plain(text)


def test_plain_orders_and_questions_about_the_screen():
    assert quick.is_plain("turn on bluetooth") and quick.is_plain("close the settings window")
    assert quick.is_plain("save this document as budget") and not quick.is_plain("delete this")
    assert not quick.is_plain("reply to it") and not quick.is_plain("compare two laptops for me")
    assert quick.is_about_the_screen("what does this error mean")
    assert not quick.is_about_the_screen("what is the capital of France")


def test_a_bare_wish():
    for text in (
        "I want to search for a job",
        "find me a new laptop please",
        "book a flight",
        "help me find a gift",
        "\u0627\u0628\u062d\u062b \u0639\u0646 \u0648\u0638\u064a\u0641\u0629",
    ):
        assert quick.is_bare_wish(text), text
    for text in (
        "find a job in electronics in Berlin",
        "open the job folder",
        "book a flight to Rome",
        "find the laptop file",
    ):
        assert not quick.is_bare_wish(text), text


def test_only_to_be_shown():
    for text in (
        "Show me with a drawing where the close button of this window is",
        "show me where to turn on dark mode",
        "where do I click to save this?",
        "where is the settings icon",
        "point to the search field",
        "draw an arrow to the send button",
        "\u0623\u0631\u0646\u064a \u0623\u064a\u0646 \u0632\u0631 \u0627\u0644\u0625\u063a\u0644\u0627\u0642",
        "\u0623\u064a\u0646 \u0623\u0636\u063a\u0637",
    ):
        assert quick.only_shows(text), text
    for text in (
        "show me where the close button is and click it",
        "show me my downloads",
        "show me the weather",
        "close the window",
        "draw a circle in Paint",
        "where is Omar's invoice?",
        "find out where the meeting is and write it down",
        "highlight the title",
        "\u0623\u0631\u0646\u064a \u0623\u064a\u0646 \u0627\u0644\u0632\u0631 \u0648\u0627\u0636\u063a\u0637 \u0639\u0644\u064a\u0647",
    ):
        assert not quick.only_shows(text), text
