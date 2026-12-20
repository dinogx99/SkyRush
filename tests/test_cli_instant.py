"""Instant commands in `skyrush run` (src/skyrush/cli_instant.py)."""

from __future__ import annotations

import asyncio

import pytest

from skyrush import cli_instant
from skyrush.providers.base import ProviderError
from skyrush.types import DisplayGeometry


class _Frame:
    def __init__(self, width=1280, height=800):
        self.width, self.height = width, height


def _collect(planner, images):
    async def go():
        return "".join([piece async for piece in planner.stream([], images=images)])

    return asyncio.run(go())


def test_scroll_down_becomes_lines_then_done():
    intent = cli_instant.match("scroll down", platform="windows")
    planner = cli_instant.InstantPlanner(intent, "scroll down")
    text = _collect(planner, [_Frame()])
    lines = text.splitlines()
    assert lines[0].startswith("scroll 640 400 0 ")  # no pointer: the frame centre
    assert lines[-1] == 'done "instant command: scroll down"'


def test_a_second_turn_never_acts_again():
    intent = cli_instant.match("press ctrl+t", platform="windows")
    planner = cli_instant.InstantPlanner(intent, "press ctrl+t")
    _collect(planner, [_Frame()])
    assert _collect(planner, [_Frame()]) == 'done "instant command: press ctrl+t"\n'


def test_click_without_a_pointer_on_screen_is_an_error_not_a_guess():
    intent = cli_instant.match("click", platform="windows")
    planner = cli_instant.InstantPlanner(intent, "click", pointer=lambda f: None)
    with pytest.raises(ProviderError, match="did not run"):
        _collect(planner, [_Frame()])


def test_click_lands_at_the_pointer():
    display = DisplayGeometry(display_id=1, x=0, y=0, width_pt=1920, height_pt=1200, scale=1.0)
    point = cli_instant.pointer_for(display, lambda: (960.0, 600.0))
    planner = cli_instant.InstantPlanner(cli_instant.match("click", platform="windows"), "click", pointer=point)
    assert _collect(planner, [_Frame()]).splitlines()[0] == "click 640 400"


def test_pointer_on_another_display_is_unknown():
    display = DisplayGeometry(display_id=1, x=0, y=0, width_pt=1920, height_pt=1200, scale=1.0)
    assert cli_instant.pointer_for(display, lambda: (2500.0, 10.0))(_Frame()) is None


@pytest.mark.parametrize("text", ["search for cats in the browser", "open notepad and type hello", "again"])
def test_tasks_and_repeats_go_to_the_model(text):
    assert cli_instant.match(text, platform="windows") is None
