"""Every MCP tool answers a bad argument with an error, and names what to fix.

A caller of `skyrush_act` or `skyrush_point` is another agent, not a person
reading a traceback: it gets one tool result and has to act on it. So a bad
argument comes back as `isError`, with a sentence that says which argument is
wrong, and never as a stack.
"""

from __future__ import annotations

import asyncio

import pytest
from mcp.shared.memory import create_connected_server_and_client_session

from skyrush.mcp import build
from test_server import client

BAD_CALLS = [
    ("skyrush_run_task", {"text": ""}),
    ("skyrush_run_task", {"text": "x", "provider": "bogus:y"}),
    ("skyrush_act", {"lines": []}),
    ("skyrush_act", {"lines": ["bogus"]}),
    ("skyrush_task_status", {"id": 999}),
    ("skyrush_point", {"instruction": ""}),
    ("skyrush_decide", {"questions": [{"name": "q"}]}),
    ("skyrush_set_mode", {"mode": "drive"}),
]


def error_text(result) -> str:
    return " ".join(part.text for part in result.content if getattr(part, "text", None))


@pytest.mark.parametrize(("name", "args"), BAD_CALLS)
def test_a_bad_call_is_a_tool_error_with_a_sentence(name, args):
    async def run():
        async with client() as (ws, s), create_connected_server_and_client_session(build(s)) as c:
            result = await c.call_tool(name, args)
            assert result.isError, f"{name} accepted {args}"
            text = error_text(result)
            assert text.strip(), f"{name} said nothing"
            assert "Traceback" not in text and 'File "' not in text, text
            return text

    text = asyncio.run(run())
    assert text


def test_point_says_the_instruction_is_missing():
    """`point ""` used to reach the command parser and come back as
    "invalid command batch", which names neither the tool nor the argument."""

    async def run():
        async with client() as (ws, s), create_connected_server_and_client_session(build(s)) as c:
            return error_text(await c.call_tool("skyrush_point", {"instruction": ""}))

    text = asyncio.run(run())
    assert "instruction" in text and "invalid command batch" not in text
