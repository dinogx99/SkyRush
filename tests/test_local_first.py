"""Local first (src/skyrush/local_first.py): no named planner and no key -> Ollama here."""

from __future__ import annotations

import httpx

from skyrush import local_first
from skyrush.config import load_config


def _cfg(monkeypatch, **overrides):
    from pathlib import Path

    import skyrush.config as config_mod

    for name in ("OPENROUTER_API_KEY", "OPENAI_API_KEY", "SKYRUSH_PROVIDER", "SKYRUSH_STT", "SKYRUSH_DECIDER"):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("SKYRUSH_OLLAMA_BASE_URL", "http://127.0.0.1:11434/v1")
    # Ignore any config file on this machine.
    monkeypatch.setattr(config_mod, "CONFIG_PATHS", [Path("does-not-exist-skyrush.toml")])
    return load_config(None, overrides)


def _no_key(spec):
    return spec.startswith(("ollama:", "fake:", "local"))


def test_no_named_planner_and_no_key_picks_a_pulled_vision_model(monkeypatch):
    cfg = _cfg(monkeypatch)
    spec = local_first.choose(cfg, _no_key, lambda: ["llama3:8b", "qwen3-vl:4b-instruct"])
    assert spec == "ollama:qwen3-vl:4b-instruct"


def test_text_only_models_are_not_picked(monkeypatch):
    cfg = _cfg(monkeypatch)
    assert local_first.choose(cfg, _no_key, lambda: ["llama3:8b", "mistral:7b"]) is None


def test_a_named_planner_is_never_replaced(monkeypatch):
    cfg = _cfg(monkeypatch, provider="openrouter:anthropic/claude-haiku-5.5")
    called = []
    assert local_first.choose(cfg, _no_key, lambda: called.append(1) or ["qwen3-vl:4b-instruct"]) is None
    assert called == []  # the slow check never ran


def test_a_key_for_the_default_keeps_the_default(monkeypatch):
    cfg = _cfg(monkeypatch)
    called = []
    assert local_first.choose(cfg, lambda s: True, lambda: called.append(1) or ["qwen3-vl:4b-instruct"]) is None
    assert called == []


def test_use_keeps_the_safety_check_and_voice_on_this_computer(monkeypatch):
    cfg = _cfg(monkeypatch)
    notes = local_first.use(cfg, "ollama:qwen3-vl:4b-instruct")
    assert cfg.provider == "ollama:qwen3-vl:4b-instruct"
    assert cfg.decider == "local"
    assert not cfg.stt.startswith("openai")
    assert any("on this computer" in n for n in notes)


def test_ollama_models_reads_the_openai_style_list(monkeypatch):
    cfg = _cfg(monkeypatch)

    def handler(request):
        assert request.url.host == "127.0.0.1"
        return httpx.Response(200, json={"data": [{"id": "qwen3-vl:4b-instruct"}, {"id": "llama3:8b"}]})

    assert local_first.ollama_models(cfg, transport=httpx.MockTransport(handler)) == [
        "qwen3-vl:4b-instruct",
        "llama3:8b",
    ]


def test_ollama_models_is_empty_when_ollama_is_down_or_odd(monkeypatch):
    cfg = _cfg(monkeypatch)

    def down(request):
        raise httpx.ConnectError("refused")

    assert local_first.ollama_models(cfg, transport=httpx.MockTransport(down)) == []
    odd = httpx.MockTransport(lambda r: httpx.Response(200, json={"models": "?"}))
    assert local_first.ollama_models(cfg, transport=odd) == []


def test_a_remote_ollama_is_never_asked(monkeypatch):
    cfg = _cfg(monkeypatch)
    monkeypatch.setenv("SKYRUSH_OLLAMA_BASE_URL", "https://ollama.example.com/v1")
    seen = []
    transport = httpx.MockTransport(lambda r: seen.append(r) or httpx.Response(200, json={"data": []}))
    assert local_first.ollama_models(cfg, transport=transport) == []
    assert seen == []


def test_the_help_names_the_free_local_option_first():
    text = local_first.no_model_help("openrouter:anthropic/claude-haiku-5.5")
    assert text.index("ollama pull") < text.index("API_KEY")
    assert "fake:demo" in text
