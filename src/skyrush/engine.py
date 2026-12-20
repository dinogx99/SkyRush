"""The local model's engine, started by this brain with settings that fit the card.

Ollama decides at every load where the parts of a model go. On Windows laptops
it often cannot read the free graphics memory in time, uses an old number, and
puts the part that reads pictures on the processor: one step of a task then
took 28 s instead of 2 (measured on an 8 GB RTX 5060 Laptop GPU). The engine
Ollama ships, `llama-server`, takes the decision as arguments. So when Ollama
is installed and the card has room, the brain starts that program itself, with
the model files Ollama downloaded, on a port and with a key of its own. It
ends with the brain. Anything missing: None, and Ollama serves as before.
"""

from __future__ import annotations

import asyncio
import json
import os
import re
import secrets
import shutil
import socket
import subprocess
import sys
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

from .config import Config

KEY_ENV = "SKYRUSH_ENGINE_KEY"
LOAD_S = 120.0
_LAYERS = {"application/vnd.ollama.image.model": "model", "application/vnd.ollama.image.projector": "pictures"}
# Megabytes of free graphics memory each setup needs, best first; measured
# with everything on the card: the 8B takes 6,950 MB with 6,144 tokens.
SETUPS = (
    ("qwen3-vl:8b-instruct", 7400, 8192),
    ("qwen3-vl:8b-instruct", 7000, 6144),
    ("qwen3-vl:4b-instruct", 5000, 8192),
)


def _nvml_free() -> int | None:
    """Free memory in MB from NVIDIA's own library: at once, where starting
    nvidia-smi takes 1 to 3 s."""
    if sys.platform != "win32":
        return None
    import ctypes

    class Memory(ctypes.Structure):
        _fields_ = [("total", ctypes.c_uint64), ("free", ctypes.c_uint64), ("used", ctypes.c_uint64)]

    try:
        lib = ctypes.WinDLL(str(Path(os.environ["SystemRoot"]) / "System32" / "nvml.dll"))
        if lib.nvmlInit_v2() != 0:
            return None
        try:
            card, memory = ctypes.c_void_p(), Memory()
            if lib.nvmlDeviceGetHandleByIndex_v2(0, ctypes.byref(card)) != 0:
                return None
            if lib.nvmlDeviceGetMemoryInfo(card, ctypes.byref(memory)) != 0:
                return None
            return memory.free // (1024 * 1024)
        finally:
            lib.nvmlShutdown()
    except (OSError, AttributeError, KeyError):
        return None


def free_memory() -> int:
    """Free memory of the first NVIDIA card in MB, 0 when there is none."""
    if (free := _nvml_free()) is not None:
        return free
    exe = shutil.which("nvidia-smi")
    if exe is None:
        return 0
    try:
        out = subprocess.run(
            [exe, "--query-gpu=memory.free", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=6,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        ).stdout
        return int(out.split()[0])
    except (OSError, ValueError, IndexError, subprocess.SubprocessError):
        return 0


_free: list[int] = []
_look: threading.Thread | None = None


def look() -> None:
    """Ask for the card's free memory in the background: a laptop's card
    sleeps, and wakes up in 1 to 3 s."""
    global _look
    _look = threading.Thread(target=lambda: _free.append(free_memory()), name="card", daemon=True)
    _look.start()


def seen_memory(wait=time.sleep) -> int:
    """The free memory `look` saw. When it is short for the best setup, once
    more a moment later: the brain before this one (the settings changed) may
    just be giving it back."""
    if _look is not None:
        _look.join(10)
    free = _free[-1] if _free else free_memory()
    for _ in range(2):
        if not free or free >= SETUPS[0][1]:
            break
        wait(1.0)
        free = max(free, free_memory())
    return free


def program() -> Path | None:
    """The llama-server inside the user's own Ollama."""
    places = [Path(p).resolve().parent for p in [shutil.which("ollama")] if p]
    if base := os.environ.get("LOCALAPPDATA"):
        places.append(Path(base) / "Programs" / "Ollama")
    for p in places:
        if (exe := p / "lib" / "ollama" / "llama-server.exe").is_file():
            return exe
    return None


def cuda(lib: Path) -> Path | None:
    found = sorted(lib.glob("cuda_v*/ggml-cuda.dll"), key=lambda p: int(re.sub(r"\D", "", p.parent.name) or 0))
    return found[-1] if found else None


def files(name: str, home: Path | None = None) -> dict[str, Path] | None:
    """The model files Ollama downloaded for `name`: {"model", "pictures"}."""
    home = home or Path(os.environ.get("OLLAMA_MODELS") or Path.home() / ".ollama" / "models")
    model, _, tag = name.partition(":")
    if not re.fullmatch(r"[\w.-]+", model) or not re.fullmatch(r"[\w.-]+", tag or "latest"):
        return None
    try:
        manifest = home / "manifests" / "registry.ollama.ai" / "library" / model / (tag or "latest")
        layers = json.loads(manifest.read_text(encoding="utf-8"))["layers"]
        out = {}
        for layer in layers:
            kind, digest = _LAYERS.get(layer["mediaType"]), str(layer["digest"])
            if kind and re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
                path = home / "blobs" / digest.replace(":", "-")
                if path.stat().st_size == layer["size"]:
                    out[kind] = path
    except (OSError, ValueError, KeyError, TypeError):
        return None
    return out if len(out) == 2 else None


def pick(free: int, wanted: str = "", find=files) -> tuple[str, int, dict] | None:
    """The best downloaded model that fits whole: (name, tokens, files)."""
    for name, needs, room in SETUPS:
        if free >= needs and (not wanted or name == wanted) and (found := find(name)):
            return name, room, found
    return None


def end_with_us(handle: int):
    """Windows ends the process with this handle when this one ends, however
    that happens. None: it could not be arranged."""
    if sys.platform != "win32":
        return None
    import ctypes
    from ctypes import wintypes as w

    class Basic(ctypes.Structure):
        _fields_ = [
            ("a", ctypes.c_int64),
            ("b", ctypes.c_int64),
            ("LimitFlags", w.DWORD),
            ("c", ctypes.c_size_t),
            ("d", ctypes.c_size_t),
            ("e", w.DWORD),
            ("f", ctypes.c_size_t),
            ("g", w.DWORD),
            ("h", w.DWORD),
        ]

    class Extended(ctypes.Structure):
        _fields_ = [("Basic", Basic), ("io", ctypes.c_uint64 * 6), ("m", ctypes.c_size_t * 4)]

    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateJobObjectW.restype = w.HANDLE
    k.CreateJobObjectW.argtypes = [ctypes.c_void_p, w.LPCWSTR]
    k.SetInformationJobObject.argtypes = [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD]
    k.AssignProcessToJobObject.argtypes = [w.HANDLE, w.HANDLE]
    job = k.CreateJobObjectW(None, None)
    info = Extended()
    info.Basic.LimitFlags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if not (
        job
        and k.SetInformationJobObject(job, 9, ctypes.byref(info), ctypes.sizeof(info))
        and k.AssignProcessToJobObject(job, int(handle))
    ):
        return None
    return job  # open for as long as this process lives


@dataclass
class Engine:
    name: str
    port: int
    line: list[str] = field(default_factory=list)
    folder: Path | None = None
    env: dict[str, str] = field(default_factory=dict, repr=False)
    process: subprocess.Popen | None = None
    started: float = field(default_factory=time.monotonic)
    job: object = None
    up: bool = False
    warmed: bool = False
    failed: bool = False

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.port}/v1"

    def begin(self) -> None:
        """Start the program, on a thread. The speech model loads beside it, in
        a process of its own: an answer needs both, and one after the other
        the first one came after 33 s instead of 21 (both read from disk)."""
        threading.Thread(target=self.launch, name="engine-start", daemon=True).start()

    def launch(self) -> None:
        quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        if self.failed:
            return  # stopped before it began
        try:
            process = subprocess.Popen(self.line, cwd=self.folder, env=self.env, creationflags=flags, **quiet)
        except OSError:
            self.failed = True
            return
        self.job = end_with_us(process._handle) if sys.platform == "win32" else None
        if self.job is None or self.failed:
            process.kill()  # it must never stay behind with the card's memory
            self.failed = True
            return
        self.started = time.monotonic()
        self.process = process

    async def ready(self) -> bool:
        """True once the model is loaded; False when the engine is gone or too slow."""
        import httpx

        if self.up and self.process and self.process.poll() is None:
            return True
        self.up = False
        async with httpx.AsyncClient(timeout=2, trust_env=False) as c:
            while not self.failed and time.monotonic() - self.started < LOAD_S:
                if self.process is not None:
                    if self.process.poll() is not None:
                        return False
                    try:
                        if (await c.get(f"http://127.0.0.1:{self.port}/health")).status_code == 200:
                            self.up = True
                            return True
                    except httpx.HTTPError:
                        pass
                await asyncio.sleep(0.15)
        return False

    def stop(self) -> None:
        self.failed = True
        if self.process and self.process.poll() is None:
            self.process.kill()


current: Engine | None = None


def command(exe: Path, found: dict, port: int, room: int) -> list[str]:
    return [
        str(exe),
        *("--model", str(found["model"]), "--mmproj", str(found["pictures"])),
        *("--host", "127.0.0.1", "--port", str(port), "--no-webui", "--offline"),
        # Everything on the card, one task at a time, compact memory of the conversation.
        *("-ngl", "99", "-c", str(room), "-np", "1", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"),
        *("-b", "1024", "-ub", "1024", "--load-mode", "dio", "--no-jinja", "--chat-template", "chatml"),
    ]


def start(cfg: Config, wanted: str = "") -> Engine | None:
    """The engine for the best model that fits, with `ollama:` pointed at it.
    `Engine.begin` starts it."""
    global current
    if sys.platform != "win32" or os.environ.get("SKYRUSH_OLLAMA_BASE_URL"):
        return None  # the user named a server of their own
    exe = program()
    dll = cuda(exe.parent) if exe else None
    if exe is None or dll is None:
        return None
    choice = pick(seen_memory(), wanted)
    if choice is None:
        return None
    name, room, found = choice
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    key = secrets.token_hex(24)
    env = {k: v for k, v in os.environ.items() if not k.endswith(("_API_KEY", "_TOKEN"))}
    env |= {"LLAMA_API_KEY": key, "GGML_BACKEND_PATH": str(dll)}
    env["PATH"] = os.pathsep.join([str(dll.parent), str(exe.parent), env.get("PATH", "")])
    os.environ[KEY_ENV] = key
    cfg.key_envs["ollama"] = [KEY_ENV]
    cfg.base_urls["ollama"] = f"http://127.0.0.1:{port}/v1"
    current = Engine(name, port, command(exe, found, port, room), exe.parent, env)
    return current


def give_up(cfg: Config) -> None:
    """Back to Ollama itself: the engine did not come up, or ended."""
    global current
    from .config import DEFAULT_BASE_URLS
    from .local_first import ollama_models, start_ollama, with_room

    if current is None:
        return
    current.stop()
    name, current = current.name, None
    cfg.key_envs.pop("ollama", None)
    cfg.base_urls["ollama"] = DEFAULT_BASE_URLS["ollama"]
    start_ollama(cfg)
    cfg.provider = "ollama:" + with_room(cfg, name, ollama_models(cfg))


async def warm() -> None:
    """Read the instructions once, so the first task starts at once. Nothing
    about the screen or the user is in them."""
    import httpx

    from .brain import desk

    if current is None or current.warmed or not await current.ready():
        return
    current.warmed = True
    messages = [dict(role=m.role, content=m.content) for m in desk.messages("norm1000", "", "Task: wait", small=True)]
    with_key = {"authorization": f"Bearer {os.environ.get(KEY_ENV, '')}"}
    try:
        async with httpx.AsyncClient(timeout=60, trust_env=False) as c:
            body = dict(model=current.name, messages=messages, max_tokens=1, cache_prompt=True)
            await c.post(f"{current.url}/chat/completions", json=body, headers=with_key)
    except httpx.HTTPError:
        pass
