"""Typing by voice, small answers without a model, and the agent's name (quick.py)."""

import pytest

from skyrush import quick


def lines(text):
    return [line for step in quick.plan(text) for line in step.lines]


@pytest.mark.parametrize(
    "said, typed",
    [
        ("say I will be late tonight.", "I will be late tonight"),
        ("Say: good morning!", "good morning!"),
        ("say I'm home and open the door", "I'm home and open the door"),
        ("say what is your name?", "what is your name?"),
        ("type thanks", "thanks"),
        ("type I love this please", "I love this please"),
        ("SkyRush, type hello", "hello"),
    ],
)
def test_words_are_typed_as_said(said, typed):
    assert quick.is_request(said)
    assert lines(said) == [f'type "{typed}"']


def test_say_and_send():
    first, then = quick.plan("say hello and send it")
    assert first.lines == ['type "hello"']
    assert then.name == "send" and then.lines == ["press return"]


@pytest.mark.parametrize("talk", ["say it again", "say hi to your mom", "say something", "say what?", "say when"])
def test_talk_in_the_room_types_nothing(talk):
    assert not quick.is_request(talk)
    assert lines(talk) == []


@pytest.mark.parametrize(
    "asked, told",
    [
        ("what's 47 times 12", "47 times 12 is 564."),
        ("what is 15 percent of 240", "15 percent of 240 is 36."),
        ("how much is 1,000 divided by 8", "1,000 divided by 8 is 125."),
        ("what is 5 divided by 0", "Nothing can be divided by zero."),
        ("what is on the screen", None),
    ],
)
def test_sums_need_no_model(asked, told):
    assert quick.answer(asked) == told


def test_time_and_date_are_told():
    assert quick.answer("what time is it?").startswith("It is ")
    assert quick.answer("what's the date today").startswith("Today is ")


@pytest.mark.parametrize("name", ["SkyRush", "sky rush", "Sky-rush", "hey sky rash", "skyrush"])
def test_the_agent_hears_its_name(name):
    assert quick.is_request(f"{name} do something nice")
    assert lines(f"{name} open notepad") == ['open "notepad"']
