"""Conversations with a real model: does it ask when it must, do when it can, and remember?

python tests/bench/desk/talk.py [--model ollama:qwen3-vl:8b-instruct] [--only job,bigger] [--verbose]
"""

from __future__ import annotations

import argparse
import asyncio
import sys
import time


def has(text, *words):
    return all(any(w in (text or "").lower() for w in word.split("|")) for word in words)


# name: (front, open windows, [(what the user says, acts that are right, words the goal must hold)])
# "find" only looks something up on the web: wrong where something is to be done with it.
TALKS = {
    "job": (
        "Desktop",
        [],
        [
            ("I want to search for a job", "ask", ()),
            ("electronics", "do find ask", ("electronic",)),
            ("in Germany, I am a technician", "do find", ("electronic", "german")),
            ("when you find a good company send them an email", "do ask", ("email|apply|application|contact",)),
        ],
    ),
    "job2": (
        "Google Chrome",
        ["Google Chrome"],
        [
            ("find me a job", "ask", ()),
            ("something in my field, electronics, remote", "do find", ("electronic", "remote")),
        ],
    ),
    "bigger": (
        "Google Chrome",
        ["Google Chrome", "File Explorer"],
        [
            ("make Google Chrome bigger", "do", ("chrome",)),
            ("no, smaller", "do", ("chrome",)),
        ],
    ),
    "it": (
        "YouTube - Google Chrome",
        ["Google Chrome"],
        [
            ("play some relaxing music", "do", ("relax",)),
            ("make it louder", "do", ("volume|loud",)),
        ],
    ),
    "flight": (
        "Desktop",
        [],
        [
            ("book me a flight", "ask", ()),
            ("to Istanbul next Friday from Casablanca", "do find", ("istanbul", "casablanca")),
        ],
    ),
    "gift": ("Desktop", [], [("help me find a gift", "ask", ())]),
    "restaurant": ("Desktop", [], [("find a good Italian restaurant in Rabat", "do find", ("italian", "rabat"))]),
    "facebook": ("Google Chrome", ["Google Chrome"], [("open facebook", "do", ("facebook",))]),
    "bluetooth": ("Desktop", [], [("turn on bluetooth", "do", ("bluetooth",))]),
    "capital": ("Desktop", [], [("what is the capital of Australia", "answer", ())]),
    "translate": ("Desktop", [], [("how do you say good morning in German", "answer", ())]),
    "weather": ("Desktop", [], [("what is the weather in Paris today", "do find", ("weather", "paris"))]),
    "invoice": (
        "Inbox - Mail",
        ["Mail"],
        [
            ("forward the invoice to Omar", "do", ("invoice", "omar")),
            ("and tell him it is due on Friday", "do", ("omar", "friday")),
        ],
    ),
    "note": ("Desktop", ["Notepad"], [("write a short poem about the sea in notepad", "do", ("poem", "sea"))]),
    "change": (
        "Google Chrome",
        ["Google Chrome"],
        [
            ("search for hotels in Madrid under 100", "do find", ("madrid", "100")),
            ("actually Barcelona", "do find", ("barcelona", "hotel")),
        ],
    ),
    "send": (
        "Desktop",
        [],
        [
            ("find the cheapest usb microphone and email the link to Sara", "do", ("microphone", "sara")),
            ("what does it cost in France", "find do", ("microphone", "france")),
        ],
    ),
    "room": ("Desktop", [], [("so I told Mark we would be there at eight and he said fine", "ignore", ())]),
    "arabic": (
        "Desktop",
        [],
        [
            ("أريد أن أبحث عن عمل", "ask", ()),
            ("في مجال الإلكترونيات في الرباط", "do find", ("إلكترون|الكترون|electron",)),
        ],
    ),
    # Written after the prompt was finished and never used to change it.
    "new_hotel": (
        "Desktop",
        [],
        [
            ("I need a hotel", "ask", ()),
            ("Marrakesh, two nights, not more than 80 a night", "do find", ("marrakesh|marrakech", "80")),
        ],
    ),
    "new_open": (
        "Notepad",
        ["Notepad", "Google Chrome"],
        [
            ("make the window full screen", "do", ("notepad|window",)),
            ("and bring Chrome to the front", "do", ("chrome",)),
        ],
    ),
    "new_supplier": (
        "Google Chrome",
        ["Google Chrome"],
        [
            ("compare three suppliers of LED lamps in Morocco and put them in a table", "do ask", ()),
            ("write to the cheapest one and ask for a catalogue", "do", ("catalogue|catalog",)),
        ],
    ),
    "new_fix": ("Desktop", [], [("why is my laptop so slow", "answer do ask", ())]),
    "new_room": ("Word", ["Word"], [("she said the kids were tired and they left early", "ignore", ())]),
    "new_arabic": (
        "Google Chrome",
        ["Google Chrome"],
        [("كبّر نافذة كروم", "do", ("كروم|chrome",)), ("ابحث عن مطعم سمك في أكادير", "do find", ("سمك|fish|seafood",))],
    ),
    "plan": ("Desktop", [], [("make a plan for my week, I have an exam on Thursday", "do answer ask", ())]),
}


async def main(a) -> int:
    from skyrush import engine
    from skyrush.config import load_config
    from skyrush.providers import get_provider
    from skyrush.safety.egress import keep_local
    from skyrush.server import mind

    cfg = load_config(None, dict(provider=a.model, stt="fake:"))
    keep_local(cfg)
    if a.model.startswith("ollama:") and (e := engine.start(cfg, a.model.removeprefix("ollama:"))):
        e.begin()
        if not await e.ready():
            engine.give_up(cfg)
    provider, good, total, times = get_provider(cfg.provider, cfg), 0, 0, []
    try:
        for name, (front, windows, turns) in TALKS.items():
            if a.only and name not in a.only.split(","):
                continue
            talk, clock = mind.Talk(), 0.0
            for said, acts, words in turns:
                clock += 10
                talk.add("User", said, clock)
                t0 = time.monotonic()
                t = await mind.think(provider, talk.said(clock), front=front, windows=windows)
                times.append(time.monotonic() - t0)
                whole = f"{t.goal} {' '.join(t.steps)}" if t else ""
                act = t.act if t else ""
                works = act in ("do", "find")
                ok = act in acts.split() and (not works or has(whole, *words))
                good, total = good + ok, total + 1
                print(
                    f"{'PASS' if ok else 'FAIL'} {name:10} {times[-1]:4.1f} s {t.act if t else None:6} {said}",
                    flush=True,
                )
                if t and (a.verbose or not ok):
                    print(
                        f"       think: {t.think}\n       say: {t.say}\n       goal: {t.goal}\n       steps: {t.steps}"
                    )
                if t is None:
                    break
                talk.add(
                    "You did" if works else "You asked" if act == "ask" else "You said",
                    t.goal if works else t.say,
                    clock,
                )
    finally:
        if engine.current:
            engine.current.stop()
    times.sort()
    print(f"{cfg.provider}: {good}/{total} right, median {times[len(times) // 2]:.1f} s, longest {times[-1]:.1f} s")
    return 0 if good == total else 1


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--model", default="ollama:qwen3-vl:8b-instruct")
    p.add_argument("--only", default="")
    p.add_argument("--verbose", action="store_true")
    sys.exit(asyncio.run(main(p.parse_args())))
