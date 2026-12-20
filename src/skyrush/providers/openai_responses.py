"""Stream text commands from the OpenAI Responses SSE endpoint."""

import base64
import json
import os
import re
from dataclasses import asdict

import httpx

from . import effort
from ._http import _safe_error_text
from .base import Frame, Message, ProviderError, StreamTiming, parse_retry_after


# Models from before thinking; they refuse the field.
_PLAIN = re.compile(r"^(?:gpt-[34]|chatgpt-4|gpt-oss)", re.I)


def image_part(frame: Frame):
    data = base64.b64encode(frame.jpeg).decode("ascii")
    return {"type": "input_image", "image_url": "data:image/jpeg;base64," + data}


def inputs(messages, images):
    items = [{"role": m.role, "content": m.content} for m in messages]
    if images:
        if not items or items[-1]["role"] != "user":
            items.append({"role": "user", "content": ""})
        text = items[-1]["content"]
        parts = [{"type": "input_text", "text": text}] if text else []
        items[-1]["content"] = parts + [image_part(f) for f in images]
    return items


class OpenAIResponses:
    supports_images = True
    supports_audio_in = False

    def __init__(self, model="gpt-6-luna", *, api_key=None, base_url="https://api.openai.com/v1", how="low"):
        self.model = model
        self.name = f"openai:{model}"
        self.api_key = api_key
        self.base_url = base_url.rstrip("/")
        # How hard it thinks (providers/effort.py); None: not sent.
        self.how = None if _PLAIN.match(model) else how

    async def stream(self, messages: list[Message], *, images=(), tools=(), max_tokens=800):
        try:
            async for text in self._stream(messages, images, tools, max_tokens):
                yield text
            return
        except ProviderError as exc:
            # A 400 comes before any text, so nothing was yielded yet.
            if self.how is None or not effort.refused(exc):
                raise
        self.how = None
        async for text in self._stream(messages, images, tools, max_tokens):
            yield text

    async def _stream(self, messages, images, tools, max_tokens):
        self.timing = StreamTiming()
        body = {
            "model": self.model,
            "input": inputs(messages, images),
            "stream": True,
            "store": False,
            # What the model thinks counts against this limit too.
            "max_output_tokens": max_tokens + effort.room(self.how or "low"),
        }
        if self.how:
            body["reasoning"] = {"effort": self.how}
        if tools:
            body["tools"] = [{"type": "function", **asdict(t)} for t in tools]
        key = self.api_key or os.environ.get("OPENAI_API_KEY")
        if not key:
            raise ProviderError("no OpenAI API key (set OPENAI_API_KEY)")
        async with httpx.AsyncClient(timeout=60) as client:
            async with client.stream(
                "POST",
                f"{self.base_url}/responses",
                headers={"Authorization": f"Bearer {key}"},
                json=body,
            ) as response:
                self.timing.mark_headers()
                host = httpx.URL(self.base_url).host
                if not response.is_success:
                    # The body says why (invalid_api_key, model_not_found,
                    # rate_limit_exceeded); keys are scrubbed from it.
                    reason = _safe_error_text(await response.aread(), limit=200)
                    raise ProviderError(
                        f"HTTP {response.status_code} from {host}" + (f": {reason}" if reason else ""),
                        status=response.status_code,
                        retry_after=parse_retry_after(response.headers.get("retry-after")),
                    )
                saw_event = False
                async for line in response.aiter_lines():
                    if not line.startswith("data:"):
                        continue
                    data = line[5:].strip()
                    if data == "[DONE]":
                        self.timing.mark_done()
                        return
                    try:
                        event = json.loads(data)
                    except json.JSONDecodeError:
                        raise ProviderError(f"{host} sent a reply that is not valid JSON") from None
                    saw_event = True
                    kind = event.get("type") if isinstance(event, dict) else None
                    if kind == "response.output_text.delta":
                        self.timing.mark_token()
                        yield event["delta"]
                    elif kind == "response.completed":
                        self.timing.mark_done()
                        usage = event["response"].get("usage") or {}
                        self.timing.input_tokens = usage.get("input_tokens")
                        self.timing.output_tokens = usage.get("output_tokens")
                        return
                    elif kind == "response.incomplete" and _full(event):
                        self.timing.mark_done()
                        if self.timing.first_token_at is None:
                            raise ProviderError(effort.ONLY_THOUGHT)
                        self.timing.truncated = True  # what it wrote is kept
                        return
                    elif kind in (
                        "error",
                        "response.failed",
                        "response.incomplete",
                        "response.refusal.done",
                    ):
                        raise ProviderError(f"OpenAI Responses: {kind}" + _event_reason(event))
                if not saw_event:
                    kind = response.headers.get("content-type", "").split(";")[0] or "no content type"
                    raise ProviderError(f"{host} sent no stream events (reply type {kind})")
                raise ProviderError("Responses stream ended prematurely")


def _full(event: dict) -> bool:
    """The reply ended at the output limit."""
    response = event.get("response")
    details = response.get("incomplete_details") if isinstance(response, dict) else None
    return isinstance(details, dict) and details.get("reason") == "max_output_tokens"


def _event_reason(event: dict) -> str:
    """ ": <code>: <message>" of an error event, scrubbed, or ""."""
    err = event.get("error")
    if not isinstance(err, dict):
        response = event.get("response")
        err = response.get("error") or response.get("incomplete_details") if isinstance(response, dict) else None
    if not isinstance(err, dict):
        return ""
    text = _safe_error_text(json.dumps({"error": err}).encode(), limit=200)
    return f": {text}" if text else ""


def create(model, config):
    return OpenAIResponses(
        model,
        api_key=config.api_key("openai"),
        base_url=config.base_url("openai") or "https://api.openai.com/v1",
        how=effort.level(config),
    )
