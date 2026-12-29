# <img src="assets/readme/icon.svg" width="36" alt="SkyRush icon"> SkyRush

Control a Windows 11 desktop by voice in English or Arabic. Familiar commands run through built-in rules. Screen-guided tasks can use a local model or a provider you choose.

<img src="assets/readme/hero.svg" width="100%" alt="A voice command opens Notepad and types hello on Windows 11.">

<p align="center">
  <a href="https://github.com/dinogx99/SkyRush/releases/download/v1.0.0/SkyRush-1.0.0-windows-x64.zip"><img alt="Download SkyRush 1.0.0 for Windows x64" src="https://img.shields.io/badge/Download_Windows_x64-v1.0.0-087e70?style=for-the-badge"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/License-MIT-314364?style=for-the-badge"></a>
</p>
<p align="center"><a href="#install">Install</a> · <a href="#first-commands">First commands</a> · <a href="#how-it-works">How it works</a> · <a href="#privacy-and-control">Privacy</a> · <a href="#build-from-source">Build</a> · <a href="#troubleshooting">Help</a></p>

> [!IMPORTANT]
> SkyRush can read your screen and operate your mouse and keyboard. **Press Esc twice**, click the square stop button or say **“Stop”** to interrupt a task. For a first test, use a blank document and enable **Ask me before sending, deleting or closing** in Settings.

## Try a first request

| Say | What happens |
| --- | --- |
| “Open Notepad and type hello” | SkyRush opens the app and writes the word |
| “Circle the cheapest one” | The assistant needs to see the options before drawing |
| “Clear the drawing” | The overlay disappears |

## Install

1. On **Windows 11 x64**, install [uv](https://docs.astral.sh/uv/) or Python **3.12** with the Windows `py` launcher. With uv, setup can fetch the required Python version. If you only have Python 3.13, see [Troubleshooting](#troubleshooting).
2. **[Download the Windows ZIP](https://github.com/dinogx99/SkyRush/releases/download/v1.0.0/SkyRush-1.0.0-windows-x64.zip)** from [Releases](https://github.com/dinogx99/SkyRush/releases/tag/v1.0.0). Choose **Extract All** into a writable folder you intend to keep. The GitHub source archives omit the compiled app.
3. Double-click **`Start SkyRush.cmd`** inside the extracted folder. The first launch needs internet access to install Python packages into `.venv` and offers two speech downloads from Hugging Face. You can skip both for typed requests.
4. Right-click the floating bar to open Settings. Pick your language under **I speak**, then choose how to handle tasks that need a model.

| For local speech | Download | Install later from PowerShell |
|---|---:|---|
| English and 24 other languages | ~639 MB | `.\.venv\Scripts\skyrush.exe speech-model install parakeet:v3` |
| Arabic and broader multilingual coverage | ~1 GB | `.\.venv\Scripts\skyrush.exe speech-model install whisper:turbo` |

**للاستخدام بالعربية**، اختر النموذج الثاني `whisper:turbo` ثم اختر العربية من إعدادات اللغة. جرّب قول «ارسم قلب». لإيقاف المهمة اضغط على مفتاح Esc مرتين.

### Choose a model

| Mode | Setup | What to expect |
|---|---|---|
| Built-in commands | Type with **Ctrl+Alt+K** or install local speech | Open apps, adjust volume and run familiar commands without a language model. |
| This computer | Install [Ollama](https://ollama.com) and run `ollama pull qwen3-vl:8b-instruct` (~6 GB) | Local screen reasoning without an API key. An NVIDIA GPU with 8 GB VRAM is recommended. The first request may take longer while the model loads. |
| Hosted | Choose a provider and model in Settings, then enter your key | No dedicated GPU required. Choose a vision-capable model for screen tasks. Provider fees and data policies apply. |

<details>
<summary>Verify the download with SHA-256</summary>

Download the [checksum file](https://github.com/dinogx99/SkyRush/releases/download/v1.0.0/SkyRush-1.0.0-windows-x64.zip.sha256) alongside the ZIP. Run this in their folder before extracting.

```powershell
$zip = "SkyRush-1.0.0-windows-x64.zip"
$expected = (Get-Content "$zip.sha256" -Raw).Split(" ")[0]
(Get-FileHash $zip -Algorithm SHA256).Hash -eq $expected
```

Expect `True`. If it returns `False`, discard the download. The executable is unsigned, so Windows may show a warning. The checksum compares your download with the published file.

</details>

## First commands

| Try saying or typing | What happens |
|---|---|
| “Open Notepad and type hello” | Two ordered steps open the editor and type into it. |
| “What is 15 percent of 240?” | The built-in calculator returns 36. |
| “How is my computer?” | A local report summarizes storage, memory, battery, crashes, protection and updates. |
| “Draw a red circle” | A temporary stroke appears over the desktop. |
| “Show me where the close button is” | The model uses the current screen to point out the target. |
| “Find a laptop for university under €600” | Web lookup compares public pages and can open the chosen result. Verify the price on the seller’s page. |
| “I want to search for a job” | SkyRush can ask for the role or location. Answer in the next turn to narrow the search. |

**Using the bar.** Drag it to reposition it. Click to toggle the microphone. Hover for the gear or right-click for settings. Turn off **Listen as soon as it starts** before a meeting. The agent tries to ignore conversation, but nearby speech can still trigger it. Its own pointer shows where it is working. When you use your mouse or keyboard, it waits for a pause.

**Preview actions.** After setup, quit the running instance and start `.\SkyRush.exe --practice` from PowerShell in the app folder. This shows steps without clicking or typing. Practice mode still allows observation of the screen.

![Animated diagram of the request Draw a red heart on the screen, its parsed figure command and the resulting stroke](clients/windows/assets/command-trace.gif)

*Illustrated command trace, using the [actual heart curve](clients/windows/src/overlay/figures.rs). The drawing sits above your apps. Say “Clear the drawing” to remove it.*

## Privacy and control

Granting desktop access gives the agent broad control. The [safety gate](src/skyrush/safety/gate.py) combines explicit rules, target labels and a risk assessment. A low score cannot clear a hard denial. Payments and disabling Windows protection require confirmation. Enable extra prompts for sending, deleting and closing. Review recipients and content before allowing an email to go out.

| Feature | What leaves the computer |
|---|---|
| Local speech and local reasoning | Audio and screen processing stay on the computer. Initial package and model downloads need network access. |
| Web lookup | Search terms go to DuckDuckGo. Public pages receive requests without browser cookies. Set `web_lookup = false` to disable direct lookup. Actions in your browser still use its normal network connection. |
| Hosted reasoning | Requests and screen content may go to the selected provider during a task. SkyRush asks before first use. |
| Hosted transcription | Audio goes to a supported provider when **It also turns my voice into text** is enabled. |

API keys are stored in Windows Credential Manager. Password masking depends on Windows identifying the field. Close sensitive windows before screen-based tasks. See the [security policy](SECURITY.md) for limitations and private reporting.

<details>
<summary>Hosted providers and settings</summary>

The picker includes OpenAI, Google, Anthropic, DeepSeek, GLM, Qwen, Kimi, MiniMax, Grok, Mistral and OpenRouter. Model capabilities vary. **Think longer** can increase latency and cost. **Start with Windows** launches the bar when you sign in.

</details>

## How it works

The Rust client owns the Windows interface, microphone, screen capture and input. It starts a Python process that interprets requests. They communicate over an authenticated WebSocket on the same computer.

```mermaid
flowchart TD
    A[Microphone] --> B[Detect speech and transcribe]
    B --> C{Interpret request}
    T[Typed request] --> C
    C -->|Known phrase| D[Built-in commands]
    C -->|Needs context| E[Planner]
    E -->|Needs details| F[Ask a question]
    F -->|Reply| C
    E -->|Research| G[Read public pages in parallel]
    G --> E
    D --> H{Safety gate}
    E -->|Proposed action| H
    H -->|Allow| I[Windows client]
    H -->|Confirm| J{User agrees?}
    J -->|Yes| I
    J -->|No| K[Skip action]
    H -->|Deny| K
    I -->|Updated screen if needed| E
    E --> L[Answer or finish]
```

### One sentence, two commands

The [quick planner](src/skyrush/quick.py) splits compound requests into steps. Here is the command sequence for “Open Notepad and type hello”.

```text
open "notepad"
type "hello"
```

Each step goes through the safety gate. For “Open Chrome and book a flight”, the same rules can handle the first part and pass the unresolved part to the planner. The planner can then ask for missing details such as dates and destination.

### Algorithms behind the bar

- **Finding the end of speech.** The [voice activity detector](src/skyrush/audio/vad.py) tracks energy against an adaptive background level. It waits through brief pauses. A steady sound well below the speech peak, such as a fan, can also end the utterance. [Local transcription](src/skyrush/audio/local_speech.py) runs on the CPU with ONNX Runtime.
- **Planning from the screen.** The [planner loop](src/skyrush/brain/loop.py) combines the newest frame with previous actions. As the model streams a reply, a [line parser](src/skyrush/commands.py) queues complete commands. A single dispatcher checks and executes them in order. After the screen responds, the next turn uses a fresh observation.
- **Choosing a web result.** [Web lookup](src/skyrush/lookup.py) reads up to five candidate pages concurrently. The read phase has a 3.5-second budget and can finish early after 1.2 seconds if three pages have text. Those limits cover page reading only. The model compares excerpts and selects a result. If a site blocks automated reading, SkyRush can open it in your browser.
- **Drawing a shape.** The [name matcher](src/skyrush/figures.py) turns the example above into `figure "heart" color=red`. The [Rust renderer](clients/windows/src/overlay/figures.rs) samples the curve at 81 points and reveals the stroke by distance traveled. For freehand paths it can interpolate between points with a Catmull–Rom spline.

### A screen-guided turn

```mermaid
sequenceDiagram
    actor U as User
    participant W as Windows overlay
    participant P as Python planner
    participant M as Vision model
    participant S as Safety gate
    U->>W: Circle the cheapest one
    W->>P: Request and current screen
    P->>M: Screen and task context
    M-->>P: Proposed drawing command
    P->>S: Check parsed command
    alt Allowed
        S-->>W: Approved action via dispatcher
        W-->>U: Draw over the selected price
    else Needs confirmation
        S-->>U: Ask before proceeding
    else Denied
        S-->>P: Reject action
    end
```

## Build from source

Install Git, [Rust](https://rustup.rs/) with a working Windows linker, and uv or Python 3.12. In PowerShell run the following.

```powershell
git clone https://github.com/dinogx99/SkyRush.git
cd SkyRush
powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1
powershell -ExecutionPolicy Bypass -File scripts\windows\app.ps1 -Run
```

Use the [speech and model instructions](#install) above for voice input and visual tasks. Rebuild after changing Rust code.

| Where to look | Responsibility |
|---|---|
| [Windows client](clients/windows) | Floating bar, pointer, overlays, audio and Windows input |
| [Client core](clients/core) · [Protocol](protocol) · [Rust bindings](clients/protocol) | Shared client behavior and message formats |
| [Python agent](src/skyrush) · [Rust components](clients/brain) | Speech, commands, planning, providers and safety checks |
| [Windows scripts](scripts/windows) | Setup, build, tests and packaging |
| [Tests](tests) · [Benchmarks](tests/bench) | Offline checks and model evaluations |

```powershell
.\.venv\Scripts\skyrush.exe --help
.\.venv\Scripts\skyrush.exe doctor
.\.venv\Scripts\skyrush.exe run --dry-run --text "scroll down"
powershell -ExecutionPolicy Bypass -File scripts\windows\test.ps1
cargo test --locked --manifest-path clients\Cargo.toml
```

### What the benchmarks measure

The project recorded these results with `qwen3-vl:8b-instruct` on an RTX 5060 Laptop GPU with 8 GB VRAM.

| Test | Recorded outcome | Median time |
|---|---|---|
| [Simulated desktop](tests/bench/desk/desk.py) | 22/22 tasks in each of two runs | 8.5 s and 9.5 s per task |
| [Conversation routing](tests/bench/desk/talk.py) | 40/40 decisions | 1.8 s per decision |

The desktop runs predate the drawing instructions. The longest conversation took 40–55 seconds and sometimes failed in earlier runs. Real applications vary. Hosted integrations were tested with simulated services. These figures are historical measurements, not a guarantee for your hardware or the current release.

## Troubleshooting

| Symptom | Try this |
|---|---|
| Setup cannot find Python | Install uv, or run `powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1 -ForUse -Python 3.13` if you have Python 3.13. Install your speech model manually afterward. |
| Setup stopped halfway | Run `powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1 -ForUse` again in the extracted folder. The launcher skips setup when a virtual environment already exists. |
| Arabic speech is missing | Install `whisper:turbo`, choose Arabic under **I speak** and check Windows microphone permissions. |
| Local reasoning is slow | Let the model load, close GPU-heavy apps or try `ollama pull qwen3-vl:4b-instruct`. Check the [local engine](src/skyrush/engine.py) for model selection. |
| The bar opens but tasks fail | Run `.\.venv\Scripts\skyrush.exe doctor` from the app folder. Check the selected provider and use practice mode to inspect steps. |

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md) for the test and review process, [open an issue](https://github.com/dinogx99/SkyRush/issues) for bugs or read the [changelog](CHANGELOG.md) for release notes.

SkyRush builds on [Freefall](https://github.com/walidboulanouar/freefall). Distributed under the [MIT License](LICENSE) with credit to the Freefall and SkyRush contributors.

<img src="clients/windows/assets/logo.png" width="72" alt="SkyRush logo">
