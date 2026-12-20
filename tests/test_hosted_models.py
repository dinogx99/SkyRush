"""The companies' own services: what is sent so that thinking does not use up
the whole answer, and what is made of their replies. A MockTransport answers;
no key and no network."""

from __future__ import annotations

import asyncio
import json
from unittest.mock import patch

import httpx
import pytest

from skyrush.commands import NORM1000, coordinate_space
from skyrush.config import Config
from skyrush.providers import get_provider
from skyrush.providers import hosted
from skyrush.providers.base import Message, ProviderError
from skyrush.providers.deepseek import model_id
from skyrush.providers.hosted import HOUSES, Thoughts


def events(*rows, done=True) -> httpx.Response:
    body = "".join(f"data: {json.dumps(r)}\n\n" for r in rows) + ("data: [DONE]\n\n" if done else "")
    return httpx.Response(200, text=body, headers={"content-type": "text/event-stream"})


def chat(*pieces, end="stop") -> httpx.Response:
    rows = [{"choices": [{"delta": {"content": p}}]} for p in pieces]
    return events(*rows, {"choices": [{"delta": {}, "finish_reason": end}]})


REFUSED = httpx.Response(400, json={"error": {"message": "Unsupported parameter: reasoning effort"}})


def run(spec, replies, monkeypatch, effort=""):
    """(the text, the bodies that were sent, the provider)."""
    cfg = Config(reasoning_effort=effort)
    for names in cfg.key_envs.values():
        for name in names:
            monkeypatch.setenv(name, "test-key")
    seen = []

    def handle(request):
        seen.append((str(request.url), json.loads(request.content)))
        return replies.pop(0)

    client = httpx.AsyncClient(transport=httpx.MockTransport(handle))
    p = get_provider(spec, cfg)

    async def go():
        return "".join([t async for t in p.stream([Message("user", "go")], max_tokens=600)])

    with (
        patch("skyrush.providers._http.client", return_value=client),
        patch("skyrush.providers.openai_responses.httpx.AsyncClient", return_value=client),
    ):
        return asyncio.run(go()), seen, p


@pytest.mark.parametrize(
    "spec, host, field",
    [
        ("zai:glm-5.4", "api.z.ai", {"reasoning_effort": "low"}),
        ("zai:glm-4.6v", "api.z.ai", {"thinking": {"type": "disabled"}}),
        ("moonshot:kimi-k3", "api.moonshot.ai", {"reasoning_effort": "low"}),
        ("qwen-cloud:qwen4-max", "dashscope-intl.aliyuncs.com", {"enable_thinking": False}),
        ("minimax:MiniMax-M4", "api.minimax.io", {"reasoning_effort": "low"}),
        ("xai:grok-4.7", "api.grok.com", {"reasoning_effort": "low"}),
        ("mistral:mistral-small-2603", "api.mistral.ai", {"reasoning_effort": "none"}),
        ("mistral:mistral-large-4-0", "api.mistral.ai", {"reasoning_effort": "low"}),
    ],
)
def test_every_company_thinks_little_and_has_room_for_it(spec, host, field, monkeypatch):
    text, [(url, body)], p = run(spec, [chat("click", " #3")], monkeypatch)
    assert text == "click #3" and httpx.URL(url).host == host
    assert field.items() <= body.items()
    assert body["max_tokens"] >= 600 + 4_000 and "temperature" not in body
    assert coordinate_space(p) == NORM1000


def test_every_company_names_its_key_when_it_is_missing(monkeypatch):
    for vendor, house in HOUSES.items():
        for name in Config().key_envs[vendor]:
            monkeypatch.delenv(name, raising=False)
        with pytest.raises(ProviderError, match=house.key_env):
            hosted.create("m", Config(), vendor).headers()


def test_a_refused_thinking_field_is_left_out_from_then_on(monkeypatch):
    text, seen, p = run("xai:grok-4.7", [REFUSED, chat("ok")], monkeypatch)
    assert text == "ok" and p.plain
    assert "reasoning_effort" in seen[0][1] and "reasoning_effort" not in seen[1][1]


def test_thoughts_written_into_the_answer_are_left_out():
    def read(*pieces):
        t = Thoughts()
        return "".join(t.feed(p) for p in pieces) + t.rest()

    assert read("<thi", "nk>I look", " for it</th", "ink>\n\nclick", " #3") == "click #3"
    assert read("click ", "#3 <think>") == "click #3 <think>"
    assert read("<", "b>") == "<b>"
    assert read("<think>never ends") == ""


def test_an_answer_of_thoughts_alone_is_said_in_plain_words(monkeypatch):
    with pytest.raises(ProviderError, match="spent its whole answer on thinking"):
        run("moonshot:kimi-k3", [chat("<think>hm", end="length")], monkeypatch)


FULL = {"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}}


def test_openai_gets_an_effort_and_room(monkeypatch):
    done = {"type": "response.completed", "response": {}}
    word = {"type": "response.output_text.delta", "delta": "ok"}
    text, [(_, body)], _ = run("openai:gpt-6-luna", [events(word, done)], monkeypatch)
    assert text == "ok" and body["reasoning"] == {"effort": "low"}
    assert body["max_output_tokens"] >= 600 + 4_000
    _, [(_, body)], _ = run("openai:gpt-6-luna", [events(word, done)], monkeypatch, effort="high")
    assert body["reasoning"] == {"effort": "high"} and body["max_output_tokens"] > 16_000
    _, [(_, body)], _ = run("openai:gpt-4.1-mini", [events(word, done)], monkeypatch)
    assert "reasoning" not in body


def test_an_openai_answer_cut_at_the_limit_keeps_its_words(monkeypatch):
    """The user saw "response.incomplete: max_output_tokens" in place of the task."""
    word = {"type": "response.output_text.delta", "delta": "half"}
    text, _, p = run("openai:gpt-6-luna", [events(word, FULL)], monkeypatch)
    assert text == "half" and p.timing.truncated
    with pytest.raises(ProviderError, match="spent its whole answer on thinking"):
        run("openai:gpt-6-luna", [events(FULL)], monkeypatch)


def test_anthropic_gets_an_effort_and_room(monkeypatch):
    rows = [
        {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "ok"}},
        {"type": "message_stop"},
    ]
    for model in ("claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5-2"):
        text, [(_, body)], _ = run(f"anthropic:{model}", [events(*rows, done=False)], monkeypatch)
        assert text == "ok" and body["output_config"] == {"effort": "low"} and body["max_tokens"] > 4_000
    _, [(_, body)], _ = run("anthropic:claude-haiku-4-5", [events(*rows, done=False)], monkeypatch)
    assert "output_config" not in body and body["max_tokens"] == 600


def test_the_name_a_user_knows_becomes_the_id_deepseek_takes(monkeypatch):
    assert model_id("DeepSeek-V4.1-Flash-1214") == model_id("deepseek-v4-flash") == "deepseek-flash"
    assert model_id("deepseek-v4-pro") == "deepseek-v4-pro"
    _, [(_, body)], _ = run("deepseek:DeepSeek-V4.1-Flash-1214", [chat("ok")], monkeypatch)
    assert body["model"] == "deepseek-flash" and body["thinking"] == {"type": "disabled"}
    _, [(_, body)], _ = run("deepseek:deepseek-flash", [chat("ok")], monkeypatch, effort="high")
    assert body["thinking"] == {"type": "enabled"} and body["max_tokens"] > 16_000
