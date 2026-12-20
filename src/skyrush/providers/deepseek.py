"""DeepSeek Chat Completions (OpenAI format), streamed.

`deepseek:deepseek-flash` always names the newest Flash model, which reads
images. `deepseek-v4-pro` is text only, so it cannot plan from the screen."""

from __future__ import annotations

import re
from typing import Sequence

from ..commands import NORM1000
from . import effort
from .base import Frame, Message, ProviderError
from .openai_compatible import OpenAICompatibleProvider


# The name people know the model by -> the id the service takes.
_FLASH = re.compile(r"^deepseek[-_ ]?v?4(?:\.\d+)?[-_ ]flash(?:[-_ ]?\d+)?$", re.I)


def model_id(name: str) -> str:
    """`DeepSeek-V4.1-Flash-1214` is the version behind `deepseek-flash`."""
    name = name.strip()
    return "deepseek-flash" if _FLASH.match(name) else name.lower()


class DeepSeekProvider(OpenAICompatibleProvider):
    vendor = "deepseek"

    def __init__(self, model: str, api_key: str | None, base_url: str, how: str = "low"):
        super().__init__(model_id(model), api_key, base_url)
        self.how = how
        # The pro model reads text only: it works from the list of what is on
        # the screen, without the picture.
        self.supports_images = "pro" not in self.model
        # Asked for pixels, deepseek-flash often misses vertically; on the
        # 0-1000 grid it lands on the target.
        self.coordinate_space = NORM1000

    def headers(self) -> dict[str, str]:
        if not self._key:
            raise ProviderError("no DeepSeek API key (set DEEPSEEK_API_KEY)")
        return super().headers()

    def payload(self, messages: list[Message], images: Sequence[Frame], max_tokens: int) -> dict:
        if not self.supports_images:
            images = ()
        if self.how != "low":
            p = super().payload(messages, images, max_tokens + effort.room(self.how))
            p.pop("temperature", None)
            return p | {"thinking": {"type": "enabled"}, "reasoning_effort": "high" if self.how == "high" else "low"}
        p = super().payload(messages, images, max_tokens)
        # Thinking is on by default at high effort. It would delay the first
        # command and can use up max_tokens before any command is written.
        p["thinking"] = {"type": "disabled"}
        return p


def create(model: str, config) -> DeepSeekProvider:
    return DeepSeekProvider(model, config.api_key("deepseek"), config.base_url("deepseek"), effort.level(config))
