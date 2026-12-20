<p align="center"><img src="clients/windows/assets/logo.png" alt="SkyRush" width="180"></p>

<h1 align="center">SkyRush</h1>

**Say it, and it is done.** SkyRush is a voice agent that works on your Windows 11 screen: it looks, clicks, types, draws and looks things up for you. It is free and open source, and runs on your own computer with open models. No account and no key: your screen and your voice stay on the machine unless you choose a hosted model yourself.

## Start

**From a release:** download the zip, unpack it where it may stay, and double-click `Start SkyRush.cmd`. The first start sets up the Python part (a few minutes, from PyPI; needs Python 3.12 or 3.13, or [uv](https://docs.astral.sh/uv/)). It then asks whether to download the speech models (639 MB, and 1 GB more for Arabic). Then choose in the settings who thinks: a company with your key, or this computer with [Ollama](https://ollama.com).

**From the source:** needs Windows 11, Python 3.12 or 3.13 (or [uv](https://docs.astral.sh/uv/)), [Rust](https://rustup.rs) to build the program, and for the local model [Ollama](https://ollama.com) and an NVIDIA card with 8 GB. With a hosted model no card is needed. In PowerShell, in this folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1      # the brain, in .venv
ollama pull qwen3-vl:8b-instruct                                       # the local model that reads the screen (6 GB)
.venv\Scripts\skyrush.exe speech-model install parakeet:v3            # speech to text: English and 24 more, quick
.venv\Scripts\skyrush.exe speech-model install whisper:turbo          # speech to text: Arabic and the rest
powershell -ExecutionPolicy Bypass -File scripts\windows\app.ps1 -Run  # builds and starts SkyRush.exe
```

It hears you a few seconds after the start. The local model needs 10 to 20 s more to get onto the card; until then simple orders work and it says that it is still waking up.

## What it does

- **Just speak.** No key to hold: it hears one sentence after another, also while it works. "Stop", the square button or **Esc twice** end everything.
- **It asks first when it has to.** "I want to search for a job" gets a question back ("Which kind of job?"), not a search page. What is clear it does at once. It remembers the conversation.
- **It finds things on the web without clicking through them.** "Find a laptop for university, about 600": it searches, reads several pages at the same time, chooses the best one, opens that page and tells you in a few lines what it is, what it costs and why. One answer in 5 to 12 s with the local model, not tab after tab. Sites that let no program read them (many job sites) are opened in your browser instead and read there.
- **"How is my computer?"** It looks at the disks, memory, processor, battery, graphics card, programs that crashed, sudden shutdowns, protection and updates, and writes a short summary with ✓, ⚠ and ✗. Two seconds, no model, nothing sent.
- **It draws on the screen**, over everything, not in Paint: "draw a like", "draw a red circle", "draw a tree next to a house", "show me where the close button is", "circle the cheapest one". The lines grow while you watch. "Clear the drawing" takes them away.
- **It writes to you in large letters** in an empty place near its work, dark on light or light on dark, whichever can be read.
- **Its own pointer** moves over the screen to where it works and stays there, with what it does beside it. You can keep using your mouse and keyboard: it waits until your hands rest, borrows them for a moment and puts your pointer back.
- **Long jobs get a plan.** It keeps what it found for the later steps, tries another way when a step fails (twice at most), and tells you what came of it and what did not.
- **Mail with care.** It writes only to an address it read on a page or heard from you, once, with no blanks like "[Your Name]" and no attachment nobody spoke of. To see each mail first, turn on "Ask me before sending" in the settings.
- **It knows what is open.** "Open Chrome" brings the Chrome you have to the front; "make Chrome bigger" sizes that window instead of opening another.
- **It asks for full access once**, then does what you ask: search, click, type, send, delete, install, open and close. It still asks before paying and before turning off Windows protection.
- **The bar** is small until something happens, then shows the step that runs. Drag it anywhere. Click it to close or open the microphone. Rest the pointer on it for the settings.
- **Writing.** "Say I will be late" or "type good morning" puts those words where the cursor is. With the microphone closed, click the bar to type a request. Ctrl+Alt+K opens the field at any time.
- **At once, with no model:** "open Chrome", "search YouTube for music", "close this window", "new tab", "scratch that", "copy", "paste", "volume 30 percent", "take a screenshot", "click Save", "what time is it", "what is 15 percent of 240", and several in a row: "open Notepad and type hello".
- Talk that is no request is ignored. It hears everything near the microphone, so close it in a meeting.
- "Always save before closing" or "that was wrong, use Notepad" is remembered for next time.

## Settings

Rest the pointer on the bar and click the gear, or right-click the bar.

| Setting | What it does |
|---|---|
| This computer | The default: an open model on your own card. Your screen and voice are sent nowhere. |
| OpenAI, Google, Anthropic, DeepSeek, GLM, Qwen, Kimi, MiniMax, Grok, Mistral, OpenRouter | Optional. Paste your key, then choose a model (the first one is the quick one) or write another name. While a task runs your screen and requests go to that company, and you pay them; SkyRush asks you once before the first time. |
| Think longer | The hosted model thinks more before each step: more careful, slower, dearer. |
| It also turns my voice into text | Only with companies that offer it. Off: your voice stays here. |
| Listen as soon as it starts | Off: the microphone stays closed until you click it. |
| Ask me before sending, deleting or closing | Keeps a yes or no for those steps. |
| Start with Windows | Starts when you sign in. |
| I speak | Automatic finds the language itself. Choosing English or Arabic is a little surer. |

Keys are kept by Windows (Credential Manager), never in a file of this program. The bar, the pointer and the box are left out of screenshots and screen sharing. `SkyRush.exe --practice` shows every step without clicking or typing.

**What goes out with the local model:** only what a browser would send too, when you ask for something on the web: the search words (to DuckDuckGo) and requests for public pages, without cookies. `web_lookup = false` in the config turns this off; everything then happens in your browser.

## How well it works

`tests\bench\desk\desk.py` gives the model a make-believe Windows desktop (mail, files, settings, shop, notes, calculator) and checks what it did. Measured on an RTX 5060 Laptop GPU with 8 GB and `qwen3-vl:8b-instruct`: 22 of 22 tasks done right in each of two runs, before the orders for drawing were added to the instructions, 8.5 and 9.5 s a task in the middle. The longest is a whole conversation ("I want to search for a job", "electronics, in Germany", "when you find a suitable company, send them an email") and takes 40 to 55 s; in earlier runs of the same evening it failed now and then, so expect that of long jobs. `tests\bench\desk\talk.py` checks conversations alone, whether it asks, acts, looks up, answers or stays quiet: 40 of 40 right, 1.8 s in the middle. Real programs are harder than a make-believe desktop, so expect some misses; a hosted model plans better. The hosted companies were tested against stand-ins for their services, not with paid accounts.

The speed comes from running the engine inside Ollama directly with the whole model on the card (`src/skyrush/engine.py`): about 2 s a step, where the usual way took up to 28 s on a laptop with an RTX 5060. With less than 7 GB of free graphics memory a smaller model is used, and without an NVIDIA card Ollama serves it, more slowly. A game that keeps the card busy slows the local model down.

## Inside

| Folder | What it is |
|---|---|
| `clients/windows` | The program on the screen, in Rust: bar, pointer, drawing, settings, microphone, mouse and keyboard |
| `clients/core`, `clients/protocol` | What a client needs to talk to the brain; the protocol is in `protocol/` |
| `src/skyrush` | The brain, in Python: speech to text, understanding, planning, the safety gate, web lookup |
| `clients/brain` | Parts of the brain in Rust |
| `tests`, `tests/bench` | Offline tests, and the measurements with a real model |

The program starts the brain itself and talks to it over a WebSocket on this computer only. `.venv\Scripts\skyrush.exe --help` lists what the brain can do from a terminal; `skyrush doctor` checks the setup and `skyrush mcp` lets other programs use it.

## Help out

Bug reports and changes are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md), and [SECURITY.md](SECURITY.md) for weaknesses.

## License

MIT, see [LICENSE](LICENSE).
