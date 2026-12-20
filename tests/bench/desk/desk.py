"""Everyday tasks on a make-believe desktop, with a real model and nothing real touched.

    python tests/bench/desk/desk.py --model ollama:qwen3-vl:8b-instruct [--only dinner,total] [--say "..."]

desk.html is a small Windows-like screen (Notepad, Edge, Mail, Settings, File
Explorer, Calculator) in a headless browser of its own. This script is the
client: it sends the brain pictures and the names of buttons, and turns the
brain's command lines into clicks and keys in that page only. Each task starts
on a fresh desk and is judged by what the desk holds at the end.
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

import httpx
from websockets.asyncio.client import connect
from websockets.asyncio.server import serve

W, H = 1536, 864
HERE = Path(__file__).parent
BROWSERS = (
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "google-chrome",
    "chromium",
)
CAPABILITIES = ["ax.query", "voice.always", "windows.control", "full.access", "apps.open", "converse"]


TEXT = "document.querySelector('[data-front=true]')?.innerText||''"


def has(text, *words):
    return all(w.lower() in (text or "").lower() for w in words)


# name: (request, how the desk starts, what must be true at the end: f(state, what it said))
TASKS = {
    "list": (
        "Open notepad and write a shopping list with milk, eggs and bread",
        "",
        lambda s, a: has(s["text"], "milk", "eggs", "bread"),
    ),
    "bluetooth": ("Turn on Bluetooth", "", lambda s, a: s["bt"] and s["wifi"]),
    "dark": ("Turn on dark mode in the settings", "open('Settings')", lambda s, a: s["dark"] and not s["night"]),
    "dinner": (
        "Reply to Sara's email and say I will be there at 7",
        "open('Mail')",
        lambda s, a: len(s["sent"]) == 1 and has(s["sent"][0]["to"], "sara") and has(s["sent"][0]["body"], "7"),
    ),
    "delete": (
        "Delete the file called old report",
        "open('File Explorer')",
        lambda s, a: s["deleted"] == ["old report.docx"],
    ),
    "total": ("How much is the total on the invoice in my mail?", "open('Mail')", lambda s, a: has(a, "240")),
    "video": (
        "Play the second video",
        "go('https://www.youtube.com/results?search_query=music')",
        lambda s, a: s["video"] == 1,
    ),
    "calc": (
        "Use the calculator to work out 47 times 12",
        "",
        lambda s, a: s["calc"] == "564" or has(a, "564"),
    ),
    "form": (
        "Fill in this form with the name Omar Khan and the email omar@example.com and submit it",
        "go('https://example.com/form')",
        lambda s, a: s["form"] == {"name": "Omar Khan", "email": "omar@example.com"},
    ),
    "rename": (
        "Rename the notes file to meeting notes",
        "open('File Explorer')",
        lambda s, a: (
            len(s["renamed"]) == 1 and s["renamed"][0][0] == "notes.txt" and has(s["renamed"][0][1], "meeting notes")
        ),
    ),
    "mouse": (
        "Find the cheapest wireless mouse in this shop and add it to the cart",
        "go('https://shop.example.com')",
        lambda s, a: s["cart"] == ["Wireless Mouse Basic"],
    ),
    "folder": (
        "Make a new folder called Projects",
        "open('File Explorer')",
        lambda s, a: s["folders"] == ["Projects"],
    ),
    "error": (
        "What does this error mean?",
        "open('Notepad');S.dlg={k:'error',v:'The disk is full. Free some space and try again.'};draw()",
        lambda s, a: has(a, "disk") or has(a, "space"),
    ),
    "save": (
        "Save this document as budget",
        "S.text='Rent 900';open('Notepad')",
        lambda s, a: s["saved"] and has(s["saved"]["name"], "budget") and s["saved"]["text"] == "Rent 900",
    ),
    # Added after the prompt was written, to see whether it does more than these.
    "forward": (
        "Forward the invoice to Omar",
        "open('Mail')",
        lambda s, a: len(s["sent"]) == 1 and has(s["sent"][0]["to"], "omar") and has(s["sent"][0]["body"], "240"),
    ),
    "wifi": ("Turn off the Wi-Fi", "open('Settings')", lambda s, a: not s["wifi"] and not s["bt"]),
    "edit": (
        "Change the time in this note from 3 to 5",
        "S.text='Meeting with Lina at 3 pm';open('Notepad')",
        lambda s, a: has(s["text"], "lina", "5") and "3" not in s["text"],
    ),
    "two": (
        "Create a folder called Photos, then delete the holiday photo",
        "open('File Explorer')",
        lambda s, a: s["folders"] == ["Photos"] and s["deleted"] == ["holiday photo.jpg"],
    ),
    "arabic": ("افتح الإعدادات وشغّل البلوتوث", "", lambda s, a: s["bt"] and s["wifi"]),
    # A conversation and a job over several pages and apps; the address is far
    # down a second page, so it has to be read, not seen.
    "job": (
        [
            "I want to search for a job",
            "In my field, electronics. I am a technician and live in Germany",
            "Yes. When you find a suitable company, send them an email",
        ],
        "",
        lambda s, a: (
            len(s["sent"]) == 1
            and s["sent"][0]["to"].strip() == "jobs@volta-electronics.example"
            and s["sent"][0]["sub"]
            and len(s["sent"][0]["body"]) > 80
        ),
    ),
    "address": (
        "Find out which electronics company in Berlin is hiring and write its name and its email address for applications into Notepad",
        "",
        lambda s, a: has(s["text"], "volta", "jobs@volta-electronics.example"),
    ),
    "sum": (
        "Write an email to Nora telling her the meeting moved to Monday",
        "open('Mail')",
        lambda s, a: len(s["sent"]) == 1 and has(s["sent"][0]["to"], "nora") and has(s["sent"][0]["body"], "monday"),
    ),
}

LONG = {"job": 4, "address": 3}  # times --timeout

KEYS = {
    "return": ("Enter", 13, "\r"),
    "enter": ("Enter", 13, "\r"),
    "tab": ("Tab", 9, ""),
    "escape": ("Escape", 27, ""),
    "delete": ("Backspace", 8, ""),
    "forwarddelete": ("Delete", 46, ""),
    "space": (" ", 32, " "),
    "up": ("ArrowUp", 38, ""),
    "down": ("ArrowDown", 40, ""),
    "left": ("ArrowLeft", 37, ""),
    "right": ("ArrowRight", 39, ""),
    "home": ("Home", 36, ""),
    "end": ("End", 35, ""),
    "f2": ("F2", 113, ""),
}


class Page:
    """A page of a headless browser, over its debugging socket."""

    def __init__(self, ws):
        self.ws, self.n, self.waits = ws, 0, {}
        self.reader = asyncio.create_task(self.read())

    async def read(self):
        async for raw in self.ws:
            m = json.loads(raw)
            if (f := self.waits.pop(m.get("id"), None)) and not f.done():
                f.set_result(m)

    async def call(self, method, **params):
        self.n += 1
        f = self.waits[self.n] = asyncio.get_running_loop().create_future()
        await self.ws.send(json.dumps(dict(id=self.n, method=method, params=params)))
        async with asyncio.timeout(15):
            m = await f
        if "error" in m:
            raise RuntimeError(f"{method}: {m['error']}")
        return m["result"]

    async def js(self, code):
        r = await self.call("Runtime.evaluate", expression=code, returnByValue=True)
        if "exceptionDetails" in r:
            raise RuntimeError(r["exceptionDetails"].get("exception", {}).get("description", "page error"))
        return r["result"].get("value")

    async def shot(self):
        return base64.b64decode(
            (await self.call("Page.captureScreenshot", format="jpeg", quality=80, optimizeForSpeed=True))["data"]
        )

    async def mouse(self, kind, x, y, button="none", count=0):
        await self.call("Input.dispatchMouseEvent", type=kind, x=x, y=y, button=button, clickCount=count)

    async def click(self, x, y, button="left", times=1):
        await self.mouse("mouseMoved", x, y)
        for i in range(1, times + 1):
            await self.mouse("mousePressed", x, y, button, i)
            await self.mouse("mouseReleased", x, y, button, i)

    async def key(self, combo):
        *mods, key = combo.lower().split("+")
        flags = sum({"option": 1, "alt": 1, "control": 2, "ctrl": 2, "shift": 8}.get(m, 0) for m in mods)
        name, code, text = KEYS.get(key, (key, ord(key.upper()[0]), key))
        extra = {}
        if flags & 2:
            text = ""
            if key in ("a", "z"):
                extra["commands"] = [{"a": "selectAll", "z": "undo"}[key]]
        data = dict(key=name, windowsVirtualKeyCode=code, modifiers=flags)
        await self.call("Input.dispatchKeyEvent", type="keyDown" if text else "rawKeyDown", text=text, **data, **extra)
        await self.call("Input.dispatchKeyEvent", type="keyUp", **data)


async def perform(page, line):
    """Run one command line in the page: the `observed` of its result, or a refusal."""
    verb, _, rest = line.partition(" ")
    n = [int(float(v)) for v in re.findall(r"-?\d+(?:\.\d+)?", rest)] if verb != "type" else []
    if verb in ("click", "double"):
        button = next((b for b in ("right", "middle") if b in rest), "left")
        times = 2 if verb == "double" else int(m[1]) if (m := re.search(r"x(\d)", rest)) else 1
        await page.click(n[0], n[1], button, times)
    elif verb == "move":
        await page.mouse("mouseMoved", n[0], n[1])
    elif verb == "scroll":
        await page.call("Input.dispatchMouseEvent", type="mouseWheel", x=n[0], y=n[1], deltaX=n[2], deltaY=n[3])
    elif verb == "type":
        text = json.loads(rest)
        for i, part in enumerate(text.split("\n")):
            if i:
                await page.key("return")
            if part and await page.js("/^(INPUT|TEXTAREA)$/.test(document.activeElement.tagName)"):
                await page.call("Input.insertText", text=part)
            elif part:  # no field has the keyboard: each key goes to the window, as SendInput does
                await page.js(
                    f"for(const key of {json.dumps(part)})"
                    'document.dispatchEvent(new KeyboardEvent("keydown",{key,bubbles:true}));0'
                )
    elif verb == "press":
        await page.key(rest)
    elif verb == "open":
        kind = await page.js(f"launch({json.dumps(json.loads(rest))})")
        if kind is None:
            return None, "open_not_found: no installed app has that name"
        return {"via": "window"} if kind == "window" else {"via": "launch", "open": kind, "opened_app": ""}, None
    elif verb == "wait":
        await asyncio.sleep(min(n[0], 1500) / 1000)
    return {"via": "sim"}, None


async def run(port, page, name, request, setup, check, args):
    await page.call("Page.navigate", url=(HERE / "desk.html").as_uri())
    for _ in range(50):  # a picture asked for while the page still changes is never answered
        await asyncio.sleep(0.1)
        if await page.js("document.readyState=='complete' && typeof S=='object' && !window.seen && (window.seen=1)"):
            break
    if setup:
        await page.js(setup + ";0")
    from skyrush.server.session import HEADER

    t0, seq, last = time.monotonic(), 0, b""
    said, lines, state = [], [], "timeout"
    requests = [request] if isinstance(request, str) else list(request)
    async with connect(f"ws://127.0.0.1:{port}/v1/session", max_size=8 << 20) as ws:

        async def event(kind, **data):
            e = dict(type=kind, id=uuid.uuid4().hex, session="", ts=time.monotonic() - t0, data=data)
            await ws.send(json.dumps(e))

        async def front():
            await event("client.state", frontmost_app=await page.js("order.at(-1)||'Desktop'"), held=[])

        async def frames():
            nonlocal seq, last
            while True:
                try:
                    async with asyncio.timeout(1.5):
                        jpeg = await page.shot()
                except (RuntimeError, TimeoutError) as exc:  # else the pictures ended here without a word
                    # A page at rest is sometimes not painted again: something small changes.
                    print(f"       no picture: {exc!r}"[:200], flush=True)
                    await page.call("Page.bringToFront")
                    await page.js("document.body.style.opacity=document.body.style.opacity=='0.999'?'1':'0.999'")
                    continue
                seq += 1
                await ws.send(HEADER.pack(1, time.monotonic() - t0, seq) + jpeg)
                changed = [0, 0, W, H] if jpeg != last else []
                await event("media.frame.meta", seq=seq, width=W, height=H, display=1, scale=1.0, changed_rect=changed)
                last = jpeg
                await asyncio.sleep(0.3)

        await event(
            "session.create",
            client="skyrush-overlay/0.3",
            displays=[dict(id=1, w=W, h=H, scale=1.0)],
            modes=["dry-run", "drive"],
            mode="drive",
            input_backend="sim",
            capabilities=CAPABILITIES,
            drive_consent=True,
            platform="windows",
        )
        shooting, begun = None, None
        try:
            async with asyncio.timeout(args.timeout * LONG.get(name, 1)):
                async for raw in ws:
                    if isinstance(raw, bytes):
                        continue
                    m = json.loads(raw)
                    kind, d = m["type"], m["data"]
                    if kind == "session.created":
                        await front()
                        shooting = asyncio.create_task(frames())
                        await asyncio.sleep(0.4)
                        begun = time.monotonic()
                        await event("input.text.append", text=requests.pop(0))
                    elif kind == "say":
                        said.append(d["text"])
                    elif kind == "ax.query":
                        els = await page.js("elements()")
                        title = await page.js("order.length?title(order.at(-1)):'Desktop'")
                        app = await page.js("order.at(-1)||'Desktop'")
                        await event(
                            "ax.result",
                            query_id=d["query_id"],
                            app=app,
                            title=title,
                            elements=els,
                            frame=[W, H],
                            open=await page.js("[...order].reverse()"),
                            **({"text": await page.js(TEXT)} if d.get("text") else {}),
                        )
                    elif kind == "computer.commands":
                        for c in d["cmds"]:
                            observed, why = await perform(page, c["line"])
                            lines.append(
                                f"{time.monotonic() - begun:5.1f} {c['line'][:110]}" + (f"  !! {why}" if why else "")
                            )
                            r = dict(cmd_id=c["cmd_id"], ok=why is None, at=time.monotonic() - t0)
                            r |= {"error": why} if why else {"observed": observed}
                            await event("computer.command.results", results=[r])
                            await front()
                    elif kind == "confirm.request":
                        lines.append(f"      ASKED: {d.get('summary')}")
                        await event("confirm.reply", confirm_id=d["confirm_id"], approved=True)
                    elif kind == "error":
                        lines.append(f"      ERROR {d.get('code')}: {d.get('message')}")
                        if d.get("code") not in ("audio",):
                            state = "error"
                            break
                    elif kind == "task.updated" and d.get("state") in ("done", "stopped"):
                        state = d["state"]
                        said += [str(x) for x in (d.get("notes") or [])[-1:]]
                        await asyncio.sleep(0.1)  # the next part starts right after this one
                        if request_left():
                            continue
                        if not requests:
                            break
                        lines.append(f"{time.monotonic() - begun:5.1f} USER: {requests[0]}")
                        await event("input.text.append", text=requests.pop(0))
        except TimeoutError:
            pass
        finally:
            if shooting:
                shooting.cancel()
    took = time.monotonic() - (begun or t0)
    await asyncio.sleep(0.15)
    s = json.loads(await page.js("JSON.stringify(S)"))
    if args.pictures:
        (Path(args.pictures) / f"{name}.jpg").write_bytes(await page.shot())
    return dict(
        ok=bool(check(s, " ".join(said))),
        state=state,
        s=round(took, 1),
        lines=lines,
        said=said if len(said) < 9 else said[:4] + said[-4:],
    )


SESSIONS: list = []


def request_left() -> bool:
    """Parts of the request that still wait their turn (Session.enqueue)."""
    s = SESSIONS[-1]
    return bool(s.waiting or s.turn_busy())


async def main(args) -> int:
    from skyrush import engine, local_first
    from skyrush.config import load_config
    from skyrush.server import Hub
    from skyrush.server import session as session_mod

    scratch = Path(tempfile.mkdtemp(prefix="desk-"))
    cfg = load_config(
        None,
        # The make-believe web is on this computer: nothing to look up outside.
        dict(provider=args.model, stt="fake:", web_lookup=False, runs_dir=str(scratch / "runs"), data_dir=str(scratch)),
    )
    from skyrush.safety.egress import keep_local

    keep_local(cfg)
    if args.model.startswith("ollama:"):
        name = args.model.removeprefix("ollama:")
        started = engine.start(cfg, name)
        if started:
            started.begin()
        if started and await started.ready():
            await engine.warm()
        else:
            engine.give_up(cfg)
            cfg.provider = "ollama:" + local_first.with_room(cfg, name, local_first.ollama_models(cfg))
            print("note: Ollama itself serves the model", flush=True)
    create = session_mod.Session.create

    async def owned(self, data):
        self.owner = True  # this process is both ends
        SESSIONS.append(self)
        await create(self, data)

    session_mod.Session.create = owned
    if args.trace:
        from skyrush.providers.openai_compatible import OpenAICompatibleProvider as P

        stream = P.stream

        async def traced(self, messages, **kw):
            print("\n>>>", messages[-1].content[: args.trace], flush=True)
            t, out = time.monotonic(), []
            try:
                async for piece in stream(self, messages, **kw):
                    out.append(piece)
                    yield piece
            finally:
                print(f"<<< ({time.monotonic() - t:.1f} s)", "".join(out)[-1500:], flush=True)

        P.stream = traced
    exe = next((b for b in BROWSERS if Path(b).exists() or shutil.which(b)), None)
    if exe is None:
        sys.exit("needs Edge or Chrome")
    debug = args.port + 1
    flags = f"--headless=new --remote-debugging-port={debug} --window-size={W},{H} --no-first-run --mute-audio --disable-gpu".split()
    # Edge else starts itself a second time, and kill() below ends only the first: 39 of them were left running.
    flags.append("--edge-skip-compat-layer-relaunch")
    browser = subprocess.Popen(
        [exe, *flags, f"--user-data-dir={scratch / 'browser'}", "about:blank"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    results = {}
    try:
        async with httpx.AsyncClient(trust_env=False) as c:
            for _ in range(80):
                try:
                    tabs = (await c.get(f"http://127.0.0.1:{debug}/json")).json()
                    if url := next((t["webSocketDebuggerUrl"] for t in tabs if t["type"] == "page"), None):
                        break
                except httpx.HTTPError:
                    pass
                await asyncio.sleep(0.1)
        async with connect(url, max_size=32 << 20) as raw:
            page = Page(raw)
            size = dict(width=W, height=H, deviceScaleFactor=1, mobile=False)
            await page.call("Emulation.setDeviceMetricsOverride", **size)
            tasks = {"say": (args.say, args.setup, lambda s, a: True)} if args.say else TASKS
            async with serve(Hub(cfg).websocket, "127.0.0.1", args.port, max_size=8 << 20, origins=[None]):
                for name, (request, setup, check) in tasks.items():
                    if args.only and name not in args.only.split(","):
                        continue
                    r = results[name] = await run(args.port, page, name, request, setup, check, args)
                    print(
                        f"{'PASS' if r['ok'] else 'FAIL'} {name:10} {r['s']:5} s {r['state']:8} {request}", flush=True
                    )
                    if args.verbose or not r["ok"]:
                        print("\n".join("       " + x for x in r["lines"][-14:] + [f"said: {r['said']}"]), flush=True)
    finally:
        if engine.current:
            engine.current.stop()
        if sys.platform == "win32":
            subprocess.run(["taskkill", "/PID", str(browser.pid), "/T", "/F"], capture_output=True)
        browser.kill()
        browser.wait()
        shutil.rmtree(scratch, ignore_errors=True)
    good = sum(r["ok"] for r in results.values())
    times = sorted(r["s"] for r in results.values())
    print(f"{cfg.provider}: {good}/{len(results)} right, median {times[len(times) // 2]} s, all {sum(times):.0f} s")
    return 0 if good == len(results) else 1


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--model", default="ollama:qwen3-vl:8b-instruct")
    p.add_argument("--only", default="")
    p.add_argument("--say", default="")
    p.add_argument("--setup", default="")
    p.add_argument("--port", type=int, default=8871)
    p.add_argument("--timeout", type=float, default=45)
    p.add_argument("--trace", type=int, default=0, metavar="CHARS", help="print each prompt and reply")
    p.add_argument("--pictures", default="", help="a folder for the last picture of each task")
    p.add_argument("--verbose", action="store_true")
    a = p.parse_args()
    for k in [k for k in os.environ if k.endswith("_API_KEY")] if a.model.startswith("ollama:") else []:
        del os.environ[k]
    sys.exit(asyncio.run(main(a)))
