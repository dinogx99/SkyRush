"""Local first: with no planner named and no key for the default, use a model on this computer.

`skyrush run` starts on the default hosted planner (Config.provider). With
no key for it, every task used to fail at the first turn. When the user did
not name a planner (config file, SKYRUSH_PROVIDER or --provider) and the
default's key is missing, Ollama on this computer is asked for its pulled
models, and the first vision model (first_model.vision_model) becomes the
planner. Nothing leaves the computer for that choice: only a loopback
Ollama counts, and `keep_local` then keeps the safety check and speech on
this computer too. A hosted company is never picked on the user's behalf.
"""

from __future__ import annotations

import ipaddress
from typing import Callable
from urllib.parse import urlparse

from . import first_model
from .config import Config

PULL_HINT = f"ollama pull {first_model.LOCAL_DEFAULT}"
# Pulled models tried first, best first. Measured on an RTX 5060 Laptop GPU
# (8 GB): the 8B planned "open notepad and type hello world" with waits and a
# real summary at about 2 s a turn once loaded (15 s cold); the 4B wrote bare
# steps and `done "summary"` at about 1 s a turn (75 s cold).
PREFERRED = ("qwen3-vl:8b-instruct", first_model.LOCAL_DEFAULT)


def pick_vision(pulled: list[str]) -> str | None:
    names = [n.strip() for n in pulled if n and n.strip()]
    for name in PREFERRED:
        if name in names:
            return name
    return first_model.vision_model(names)


def is_loopback(url: str) -> bool:
    host = (urlparse(url).hostname or "").strip().lower()
    if host in {"localhost", "::1"} or host.endswith(".localhost"):
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def ollama_models(cfg: Config, timeout: float = 1.0, transport=None) -> list[str]:
    """Model names Ollama on this computer lists, or [] when it is not
    running, answers oddly, or its configured address is not loopback."""
    import httpx

    try:
        url = cfg.base_url("ollama")
    except ValueError:
        return []
    if not url or not is_loopback(url):
        return []
    try:
        # Loopback skips HTTP(S)_PROXY: a proxy cannot reach this computer's localhost.
        with httpx.Client(timeout=timeout, trust_env=False, transport=transport) as c:
            r = c.get(f"{url}/models")
        data = r.json().get("data") if r.status_code == 200 else None
    except Exception:
        return []
    if not isinstance(data, list):
        return []
    return [str(row.get("id")) for row in data if isinstance(row, dict) and row.get("id")]


def choose(cfg: Config, has_key: Callable[[str], bool], models: Callable[[], list[str]]) -> str | None:
    """The local planner spec to use instead of cfg.provider, or None to keep it.
    `models` (the slow check) is called only when the choice depends on it."""
    if "provider" in cfg.named or has_key(cfg.provider):
        return None
    vision = pick_vision(models())
    return f"ollama:{vision}" if vision else None


def use(cfg: Config, spec: str) -> list[str]:
    """Switch cfg to the local planner `spec`; return notes in plain words."""
    from .safety.egress import keep_local

    cfg.provider = spec
    notes = [f"no planner named and no key for the default, so SkyRush uses {spec} on this computer"]
    cfg.kept_local = keep_local(cfg)
    if cfg.stt == "off" and "stt" not in cfg.named:
        # A speech model already downloaded here keeps push to talk on, offline.
        try:
            from .audio import local_speech

            if (model := local_speech.downloaded()) and local_speech.problem(model) is None:
                cfg.stt = model
                cfg.kept_local = [n for n in cfg.kept_local if "push to talk" not in n]
                notes.append(f"speech-to-text uses {model} on this computer")
        except Exception:
            pass
    return notes + cfg.kept_local


# Ollama gives a model 4,096 tokens on an 8 GB card, and a turn with a second
# picture (`inspect`) needs more: the task then failed. Its OpenAI-style API
# cannot ask for more per request, so a second name for the same files carries
# the setting. 8,192 costs about 0.25 s a turn there.
ROOM = 8192
ROOMY = "-skyrush"


def with_room(cfg: Config, name: str, pulled: list[str], post=None) -> str:
    """The name of `name` with room for ROOM tokens, made once in Ollama on
    this computer (no download, no copy of the files); `name` itself for
    another model, or when Ollama refuses."""
    if name not in PREFERRED:
        return name
    roomy = name + ROOMY
    if roomy in pulled:
        return roomy
    if post is None:
        import httpx

        def post(url, body):
            with httpx.Client(timeout=20, trust_env=False) as c:
                return c.post(url, json=body).status_code == 200

    try:
        url = cfg.base_url("ollama")
        if not url or not is_loopback(url):
            return name
        base = url.rstrip("/").removesuffix("/v1")
        body = {"model": roomy, "from": name, "parameters": {"num_ctx": ROOM}, "stream": False}
        return roomy if post(f"{base}/api/create", body) else name
    except Exception:
        return name


def start_ollama(cfg: Config, wait: float = 12.0) -> bool:
    """Start the installed Ollama when it is not answering; True once it does.
    Only the user's own program on this computer, and only for a loopback address."""
    import shutil
    import subprocess
    import sys
    import time

    import httpx

    try:
        url = cfg.base_url("ollama")
    except ValueError:
        return False
    if not url or not is_loopback(url):
        return False

    def answers() -> bool:
        try:
            with httpx.Client(timeout=1.0, trust_env=False) as c:
                return c.get(f"{url}/models").status_code == 200
        except Exception:
            return False

    if answers():
        return True
    exe = shutil.which("ollama")
    if exe is None:
        return False
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) if sys.platform == "win32" else 0
    quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    try:
        subprocess.Popen([exe, "serve"], creationflags=flags, **quiet)
    except OSError:
        return False
    deadline = time.monotonic() + wait
    while time.monotonic() < deadline:
        if answers():
            return True
        time.sleep(0.3)
    return False


# Speech models, best first. Measured on the same laptop with a 2.2 s sentence:
# Parakeet 0.15 s, Whisper turbo 1.5 s with its short window. Parakeet knows 25
# European languages, and garbles quick or accented words; with both on the
# disk each does what it does best (audio/local_speech.py AUTO).
FAST = ("auto:local", "parakeet:v3", "whisper:small")
MULTILINGUAL = ("auto:local", "whisper:small", "parakeet:v3")
EUROPEAN = frozenset("bg cs da de el en es et fi fr hr hu it lt lv mt nl pl pt ro ru sk sl sv uk".split())


def speech_order(language: str) -> tuple[str, ...]:
    return FAST if not language or language in EUROPEAN else MULTILINGUAL


def speech_model(cfg: Config) -> str | None:
    """The fastest downloaded speech model for the user's language."""
    from .audio import local_speech

    return next((m for m in speech_order(cfg.stt_language) if local_speech.problem(m) is None), None)


def for_serve(
    cfg: Config,
    has_key: Callable[[str], bool],
    models: Callable[[], list[str]] | None = None,
    room: Callable[[Config, str, list[str]], str] = with_room,
    engine: Callable[[Config], object] | None = None,
) -> list[str]:
    """`skyrush serve --local-first`: the local planner (choose) and, unless
    the user named a speech model, the fastest downloaded one for their
    language (English when none is set)."""
    notes: list[str] = []
    if models is None:

        def models() -> list[str]:
            start_ollama(cfg)
            return ollama_models(cfg)

    pulled: list[str] = []

    def listed() -> list[str]:
        pulled.extend(models())
        return pulled

    started = engine(cfg) if engine and "provider" not in cfg.named and not has_key(cfg.provider) else None
    if started is not None:
        notes += use(cfg, f"ollama:{started.name}")
    elif spec := choose(cfg, has_key, listed):
        notes += use(cfg, "ollama:" + room(cfg, spec.removeprefix("ollama:"), pulled))
    if "stt" not in cfg.named:
        if model := speech_model(cfg):
            cfg.stt = model
            cfg.kept_local = [n for n in cfg.kept_local if "push to talk" not in n]
            notes = [n for n in notes if "push to talk" not in n and "speech-to-text" not in n]
            notes.append(f"speech-to-text uses {model} on this computer")
    return notes


def no_model_help(provider: str, key_env: str = "an API key") -> str:
    """What to do when there is no model at all, in plain words."""
    return (
        f"no model available: {provider} needs {key_env}, which is not set, and no vision model was found "
        "in Ollama on this computer.\n"
        "  Free and private (recommended): install Ollama from https://ollama.com, then run\n"
        f"      {PULL_HINT}\n"
        "  Or set a key for a hosted model, e.g. $env:OPENROUTER_API_KEY in PowerShell.\n"
        "  Or try the offline demo: skyrush run --provider fake:demo --text hi\n"
        "  Instant commands need no model at all: scroll down, press ctrl+t, open notepad, type hello"
    )
