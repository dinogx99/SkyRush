"""Names of the front app's controls, for a client that shares the whole computer."""

import asyncio
from types import SimpleNamespace

from skyrush.commands import parse_line
from skyrush.server.front import FrontElements, by_place

FIELD = dict(n=1, role="textfield", title="To", value="old", x=100, y=50, w=200, h=30)


def session(elements, frame=(640, 480)):
    async def ax_query():
        return elements

    return SimpleNamespace(ax_query=ax_query, ax_frame=list(frame))


def table(elements, **kw):
    return asyncio.run(FrontElements(session(elements, **kw)).wait_for(3, 640, 480))


def test_table_is_read_for_the_turn():
    assert table([FIELD]).lines() == ['#1 textfield "To" = "old" @200,65']


def test_no_table_when_nothing_fits():
    assert table([]) is None
    assert table([FIELD], frame=(1280, 720)) is None  # another picture size
    assert table([{"n": 1}]) is None  # not an element


def test_commands_become_click_and_keys():
    t = table([FIELD, FIELD | dict(n=2, h=300), FIELD | dict(n=3, value=None)])
    lines = lambda text: by_place(parse_line(text, width=640, height=480, elements=t))  # noqa: E731
    assert lines("press #1") == ["click 200 65"]
    assert lines('type #1 "a"') == ["click 200 65", "press ctrl+a", 'type "a"']
    assert lines('type #2 "a"') == ["click 200 200", "press ctrl+end", 'type "a"']
    assert lines('type #2 "older"') == ["click 200 200", "press ctrl+a", 'type "older"']  # the same text, changed
    assert lines('type #3 "a"') == ["click 200 65", 'type "a"']


def test_typing_on_a_key_presses_it_and_an_address_is_sent():
    key = FIELD | dict(role="button", title="7", value=None)
    bar = FIELD | dict(n=2, title="Address and search bar", value=None)
    t = table([key, bar])
    lines = lambda text: by_place(parse_line(text, width=640, height=480, elements=t))  # noqa: E731
    assert lines('type #1 "7"') == ["click 200 65"]
    assert lines('type #1 "12"') == ['type "12"']
    assert lines('type #2 "bbc.com"') == ["click 200 65", 'type "bbc.com"', "press return"]


def test_a_drawing_on_a_control_past_the_edge_stays_on_the_screen():
    from skyrush.commands import Command, parse_line
    from skyrush.server.front import drawn_by_place

    for el in (
        dict(x=1869, y=-8, w=59, h=40),  # the close button of a maximized window
        dict(x=-8, y=500, w=30, h=30),
        dict(x=1900, y=1060, w=60, h=60),
    ):
        for verb in ("el_box", "el_arrow", "el_label"):
            line = drawn_by_place(Command(verb, dict(el=1, element=el, table="t", text="here"), "", 0), 1920, 1080)
            assert isinstance(parse_line(line, width=1920, height=1080), Command), (line, el)


def test_the_user_sees_no_numbers_of_controls():
    from skyrush.server.front import for_people

    for said, shown in (
        ("Close button @985,22 \u2014 closes the window", "Close button \u2014 closes the window"),
        (
            "It is at the top right, marked as #5, and closes the window.",
            "It is at the top right and closes the window.",
        ),
        ("The Send button (#12) is below", "The Send button is below"),
        ("Invoice #5 is paid, write to omar@example.com", "Invoice #5 is paid, write to omar@example.com"),
    ):
        assert for_people(said) == shown
