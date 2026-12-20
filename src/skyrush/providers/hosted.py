"""Companies whose service speaks the OpenAI chat format, each with its own
key: Z.ai (GLM), Moonshot (Kimi), Alibaba (Qwen), MiniMax, xAI (Grok) and
Mistral. They differ in their address and in how thinking is turned down."""

from __future__ import annotations

from dataclasses import dataclass
from typing import AsyncIterator, Callable, Sequence

from ..commands import NORM1000
from . import effort
from .base import Frame, Message, ProviderError, ToolSpec
from .openai_compatible import OpenAICompatibleProvider


def _effort(_model: str, how: str) -> dict:
    return {"reasoning_effort": how}


def _glm(model: str, how: str) -> dict:
    # GLM 5.3 and newer always think and take an effort; those before only
    # know on and off.
    if model.startswith(("glm-5.3", "glm-5.4")):
        return {"reasoning_effort": how}
    return {"thinking": {"type": "disabled" if how == "low" else "enabled"}}


def _qwen(_model: str, how: str) -> dict:
    return {"enable_thinking": how != "low"}


def _minimax(_model: str, how: str) -> dict:
    # Its thoughts come apart from the answer, not inside it.
    return {"reasoning_effort": how, "reasoning_split": True}


def _mistral(model: str, how: str) -> dict:
    if model.startswith("mistral-small"):
        return {"reasoning_effort": "none" if how == "low" else "high"}
    return {"reasoning_effort": how}


@dataclass(frozen=True)
class House:
    name: str
    key_env: str
    thinking: Callable[[str, str], dict]


HOUSES = {
    "zai": House("Z.ai", "ZAI_API_KEY", _glm),
    "moonshot": House("Moonshot AI", "MOONSHOT_API_KEY", _effort),
    "qwen-cloud": House("Alibaba Cloud", "DASHSCOPE_API_KEY", _qwen),
    "minimax": House("MiniMax", "MINIMAX_API_KEY", _minimax),
    "xai": House("xAI", "XAI_API_KEY", _effort),
    "mistral": House("Mistral", "MISTRAL_API_KEY", _mistral),
}


class Thoughts:
    """Leaves out what a model thinks aloud in front of its answer, between
    <think> and </think>."""

    OPEN, SHUT = "<think>", "</think>"

    def __init__(self):
        self.held = ""
        self.state = "start"  # start | inside | answer

    def feed(self, text: str) -> str:
        if self.state == "answer":
            return text
        self.held += text
        if self.state == "start":
            seen = self.held.lstrip()
            if len(seen) < len(self.OPEN) and self.OPEN.startswith(seen):
                return ""
            if not seen.startswith(self.OPEN):
                return self._answer(self.held)
            self.state, self.held = "inside", seen[len(self.OPEN) :]
        before, shut, after = self.held.partition(self.SHUT)
        return self._answer(after.lstrip()) if shut else ""

    def _answer(self, text: str) -> str:
        self.state, self.held = "answer", ""
        return text

    def rest(self) -> str:
        return self.held if self.state == "start" else ""


class HostedProvider(OpenAICompatibleProvider):
    def __init__(self, vendor: str, model: str, api_key: str | None, base_url: str, how: str = "low"):
        super().__init__(model, api_key, base_url, vendor=vendor)
        self.house = HOUSES[vendor]
        self.how = how
        # They all point well on a 0-1000 grid; pixels they often miss.
        self.coordinate_space = NORM1000
        self.plain = False  # the service refused the thinking fields

    def headers(self) -> dict[str, str]:
        if not self._key:
            raise ProviderError(f"no {self.house.name} API key (set {self.house.key_env})")
        return super().headers()

    def payload(self, messages: list[Message], images: Sequence[Frame], max_tokens: int) -> dict:
        p = super().payload(messages, images, max_tokens + effort.room(self.how))
        # Models that think take no other temperature than their own.
        p.pop("temperature", None)
        if not self.plain:
            p |= self.house.thinking(self.model, self.how)
        return p

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        for _ in range(2):
            thoughts, said = Thoughts(), False
            try:
                async for piece in super().stream(messages, images=images, tools=tools, max_tokens=max_tokens):
                    if text := thoughts.feed(piece):
                        said = True
                        yield text
            except ProviderError as exc:
                # A 400 comes before any word of an answer.
                if self.plain or said or not effort.refused(exc):
                    raise
                self.plain = True
                continue
            if text := thoughts.rest():
                yield text
            elif not said and self.timing.truncated:
                raise ProviderError(effort.ONLY_THOUGHT)
            return


def create(model: str, config, vendor: str) -> HostedProvider:
    return HostedProvider(vendor, model, config.api_key(vendor), config.base_url(vendor), effort.level(config))
