"""The engine that runs the local model with fixed settings (engine.py)."""

import asyncio
import json
import sys
import types

import pytest

from skyrush import engine, local_first
from skyrush.config import Config


def ollama_home(tmp_path, name="8b-instruct", short=0):
    blobs = tmp_path / "blobs"
    blobs.mkdir(exist_ok=True)
    layers = []
    for i, kind in enumerate(("model", "projector", "license")):
        digest = f"{i + 1:064x}"
        (blobs / f"sha256-{digest}").write_bytes(b"x" * (10 + i))
        size = 10 + i + (short if kind == "model" else 0)
        layers.append({"mediaType": f"application/vnd.ollama.image.{kind}", "digest": f"sha256:{digest}", "size": size})
    manifest = tmp_path / "manifests" / "registry.ollama.ai" / "library" / "qwen3-vl" / name
    manifest.parent.mkdir(parents=True, exist_ok=True)
    manifest.write_text(json.dumps({"layers": layers}), encoding="utf-8")
    return tmp_path


def test_the_files_ollama_downloaded_are_found(tmp_path):
    found = engine.files("qwen3-vl:8b-instruct", ollama_home(tmp_path))
    assert set(found) == {"model", "pictures"}
    assert found["model"].stat().st_size == 10


def test_a_half_download_or_an_odd_name_is_no_model(tmp_path):
    home = ollama_home(tmp_path, short=5)
    assert engine.files("qwen3-vl:8b-instruct", home) is None
    assert engine.files("qwen3-vl:4b-instruct", home) is None
    assert engine.files("../../secret:x", home) is None


@pytest.mark.parametrize(
    "free, name, room",
    [(7900, "8b", 8192), (7100, "8b", 6144), (5200, "4b", 8192), (3000, None, 0)],
)
def test_the_best_model_that_fits_the_card(free, name, room):
    choice = engine.pick(free, find=lambda n: {"model": n})
    if name is None:
        assert choice is None
    else:
        assert name in choice[0] and choice[1] == room


def test_memory_that_is_just_given_back_is_seen(monkeypatch):
    seen = iter([1500, 7900])
    monkeypatch.setattr(engine, "_look", None)
    monkeypatch.setattr(engine, "free_memory", lambda: next(seen))
    assert engine.seen_memory(wait=lambda s: None) == 7900
    monkeypatch.setattr(engine, "free_memory", lambda: 0)
    assert engine.seen_memory(wait=lambda s: pytest.fail("no card, nothing to wait for")) == 0


def test_only_this_computer_reaches_it(tmp_path):
    line = engine.command(tmp_path / "llama-server.exe", {"model": "m", "pictures": "p"}, 1234, 8192)
    assert line[line.index("--host") + 1] == "127.0.0.1"
    assert "--offline" in line


def test_the_users_own_server_is_left_alone(monkeypatch):
    monkeypatch.setenv("SKYRUSH_OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
    assert engine.start(Config()) is None


def test_serve_uses_the_engine_unless_a_planner_is_named():
    cfg = Config(stt="off")
    started = lambda c: types.SimpleNamespace(name="qwen3-vl:8b-instruct")  # noqa: E731
    local_first.for_serve(cfg, lambda s: False, models=lambda: [], engine=started)
    assert cfg.provider == "ollama:qwen3-vl:8b-instruct"

    def never(c):
        raise AssertionError("a named planner needs no local engine")

    cfg = Config(stt="off", named=frozenset({"provider"}))
    local_first.for_serve(cfg, lambda s: True, models=lambda: [], engine=never)
    assert cfg.provider == Config().provider


@pytest.mark.skipif(sys.platform != "win32", reason="the engine is for Windows")
def test_an_engine_that_ends_is_not_waited_for():
    e = engine.Engine("m", 1, [sys.executable, "-c", "pass"])
    e.begin()
    assert asyncio.run(asyncio.wait_for(e.ready(), 10)) is False
    assert e.process.wait(5) == 0


@pytest.mark.skipif(sys.platform != "win32", reason="the engine is for Windows")
def test_it_can_be_called_off_before_it_starts():
    e = engine.Engine("m", 1, [sys.executable, "-c", "pass"])
    e.stop()
    e.begin()
    assert asyncio.run(asyncio.wait_for(e.ready(), 5)) is False
    assert e.process is None


def test_giving_up_goes_back_to_ollama(monkeypatch):
    cfg = Config()
    cfg.base_urls["ollama"] = "http://127.0.0.1:9/v1"
    stopped = []
    monkeypatch.setattr(
        engine, "current", types.SimpleNamespace(name="qwen3-vl:8b-instruct", stop=lambda: stopped.append(1))
    )
    monkeypatch.setattr(local_first, "start_ollama", lambda c: True)
    monkeypatch.setattr(local_first, "ollama_models", lambda c: ["qwen3-vl:8b-instruct-skyrush"])
    engine.give_up(cfg)
    assert stopped and engine.current is None
    assert cfg.provider == "ollama:qwen3-vl:8b-instruct-skyrush"
    assert "11434" in cfg.base_urls["ollama"]
