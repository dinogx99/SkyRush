# SkyRush 2 · Windows voice assistant

<img src="assets/readme/v2/hero.svg" width="100%" alt="SkyRush 2 for Windows, with the aurora logo and the assistant’s own pointer">

SkyRush 2 is a **Windows desktop automation agent written in Rust**. Ask a question about the window in front of you, point out a button or describe a task. SkyRush reads Windows UI Automation controls, can inspect a window image and checks what changed as it works. Give it instructions by voice or type them with **Ctrl+Shift+Space**.

<p align="center"><a href="#build-on-windows">Build</a> · <a href="#choose-a-model">Models</a> · <a href="#first-run">First run</a> · <a href="#example-commands">Commands</a> · <a href="#how-the-engine-works">Engine</a> · <a href="#permissions-and-privacy">Privacy</a> · <a href="#troubleshooting">Help</a></p>

> [!IMPORTANT]
> **V2 is available from [source](skyrush2).** The existing [Windows release](https://github.com/dinogx99/SkyRush/releases/tag/v1.0.0) and `Start SkyRush.cmd` belong to V1. V2 can send real clicks and keystrokes. **Press Esc during a task to stop it.** A remote model can receive screen content. Start with a non-sensitive window.

<img src="assets/readme/v2/form.gif" width="100%" alt="Simulated form test. SkyRush types Omar, presses Next, finds Finish and verifies the result.">

In this [Rust test](skyrush2/src/conductor/tests.rs), the form changes while SkyRush fills it in. Pressing **Next** replaces it with **Finish**. SkyRush finds the new button, presses it and requests another look before accepting “All set”. The animation illustrates a scripted test with a simulated window and model. [View the static SVG](assets/readme/v2/form.svg).

## What changed from V1

| Area | SkyRush 2 |
| --- | --- |
| Runtime | One Rust application replaces the [V1 Rust client](clients/windows) and [Python service](src/skyrush). Local inference still uses external `llama-server` processes. |
| Interaction | Type with **Ctrl+Shift+Space**, wake by saying **Sky** or **سكاي**, and interrupt an active task with one **Esc**. V1 used Ctrl+Alt+K and double Esc. |
| Screen control | A background reader updates a structured view of the working window. A separate pointer can target that window while another is in front, where the application supports it. |
| Speech and reasoning | Local speech uses Cohere Transcribe Nano. Local reasoning reads Qwen3-VL files from Ollama’s model store. You can also configure a provider or your own server. |
| Preferences | V2 uses its own `.skyrush2` folder. Configure it separately and quit V1 before launching V2. |

For the older build, see the [V1 setup and command guide](https://github.com/dinogx99/SkyRush/blob/c15b0f6c5e351b840654e9f0c0f6737b0d8dfdaa/README.md). Its setup scripts, Python environment and benchmark results apply to that version.

## Build on Windows

Use Windows 11 x64, Git, a current stable [Rust toolchain](https://rustup.rs/) with Cargo and a 64-bit MinGW-w64 toolchain on your `PATH`. The [Rust workspace](skyrush2/Cargo.toml) uses edition 2024. The GNU build below uses GCC, and [build.rs](skyrush2/build.rs) uses `windres` to embed the app icon and version resources.

Run in PowerShell. The first build needs access to the Rust toolchain and crate registry unless they are already cached.

```powershell
git clone https://github.com/dinogx99/SkyRush.git
cd SkyRush\skyrush2
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
rustup override set stable-x86_64-pc-windows-gnu
Get-Command x86_64-w64-mingw32-gcc, windres
cargo build --locked --release --bin SkyRush2
```

This builds `.\target\release\SkyRush2.exe` with Cargo’s default target directory. Stay in `skyrush2` for the rest of the commands. **Choose one reasoning backend before trying a task.** Speech is optional. The [worker](skyrush2/src/app.rs) waits for the backend to initialize even when a particular shortcut can skip planning.

## Choose a model

### <img src="assets/readme/v2/chip.svg" width="24" alt="GPU"> Local Qwen3-VL

Use **This computer** for local reasoning. You need a compatible NVIDIA driver with NVML, enough free GPU memory, a CUDA-capable Windows build of [llama.cpp](https://github.com/ggml-org/llama.cpp/releases) and [Ollama](https://ollama.com/download/windows) to fetch the model.

1. Extract the matching `llama-server.exe` and its companion DLLs together into `skyrush2\models\engine`. Keep the distribution’s directory structure. Use a build with multimodal support and the [launch options used here](skyrush2/src/mind/engine.rs).
2. Pull one of the supported instruction models. The smaller option is a good first check.

```powershell
ollama pull qwen3-vl:4b-instruct
Test-Path .\models\engine\llama-server.exe
```

3. Expect `True`. For the larger model, use `ollama pull qwen3-vl:8b-instruct`. Leave **Model → The best that fits** selected to let the engine choose among installed files.

| Model | Minimum free memory checked | Context options in tokens |
| --- | ---: | --- |
| 4B | 4,400 MiB | 6,144 or 8,192 |
| 8B | 7,100 MiB | 6,144 to 10,240 |

The [selector](skyrush2/src/mind/engine.rs) uses these thresholds. Actual memory use depends on the runtime and other applications. SkyRush reads the manifest and size-checks both the model and vision projector blobs under `%USERPROFILE%\.ollama\models` or `OLLAMA_MODELS`. SkyRush starts its own loopback server. It does not call Ollama’s chat API.

<details>
<summary>Use a different engine or model directory</summary>

Set these only if the directories differ from the defaults. Replace the examples with your own locations in the same PowerShell session you use to start SkyRush.

```powershell
$env:SKYRUSH_ENGINE = Join-Path $HOME 'tools\llama\llama-server.exe'
$env:OLLAMA_MODELS = Join-Path $HOME 'models\ollama'
```

The engine override points to a file. The model override points to a directory containing `manifests` and `blobs`. Without a valid engine override the program looks for `models\engine\llama-server.exe` beside the executable and up its parent directories. Run from a trusted location.

</details>

### <img src="assets/readme/v2/server.svg" width="24" alt="Server"> Hosted provider or your own server

For typed requests, this route can work without the local GPU setup or speech files. After granting access, right-click the tray icon beside the clock and choose **Settings → My mind → A company**.

- **Hosted** — choose a company, select a model available to your account and enter the key in **Key**. **Check** contacts the endpoint. See the [provider list](skyrush2/src/settings.rs) for presets. Model names, access and costs depend on the provider.
- **My own server** — set **Address** to an OpenAI-compatible base URL such as `http://127.0.0.1:1234/v1` and enter the served model name. Supply a key if required. The [HTTP client](skyrush2/src/mind/company.rs) allows plain HTTP only for `127.0.0.1` and `localhost`.

Use a model that accepts images for visual questions. A successful model listing does not establish that streaming, images or structured instructions work. Review [what the endpoint can receive](#permissions-and-privacy).

### <img src="assets/readme/v2/voice.svg" width="24" alt="Waveform"> Optional local speech recognition

Voice input uses a separate CPU instance of `llama-server`, including when reasoning is hosted. Install the engine as above and obtain the matching Q8 pair from [Cohere Transcribe 2.0 Nano GGUF](https://huggingface.co/ggml-org/cohere-transcribe-2.0-nano-GGUF/tree/main). Review the upstream terms before downloading.

Create the speech folder next to **the executable**.

```powershell
$voice = '.\target\release\models\cohere-transcribe-2.0-nano-q8'
New-Item -ItemType Directory -Force -Path $voice
```

Rename the two downloads as shown below. The [speech loader](skyrush2/src/ear/hearing.rs) checks for both files in the same folder.

- `cohere-transcribe-2.0-nano-Q8_0.gguf` → `model.gguf`
- `mmproj-cohere-transcribe-2.0-nano-Q8_0.gguf` → `mmproj.gguf`

The loader also checks `%USERPROFILE%\.skyrush-app\models\cohere-transcribe-2.0-nano-q8`. Allow microphone access for desktop apps in Windows, then choose **Microphone** and **You speak** in Settings. The default is English and Arabic. Recognition language, response language and command coverage are separate.

## First run

1. Quit the original SkyRush from its tray menu. Close sensitive windows. Open a scratch document with a short line like “Meeting at ten”.
2. Start the V2 executable from PowerShell.

```powershell
.\target\release\SkyRush2.exe
```

3. Read the access prompt. **Not now** exits. **Allow** starts the workers and remembers your choice. If you chose a provider, configure it now in the tray settings. Without speech files you can still type.
4. Bring the scratch document to the front. Press **Ctrl+Shift+Space**, type **What is on the screen?** and press **Enter**. Check the reply against the document. If the selected model is remote, this question can send an image.
5. To try an action, ask **Open Calculator**. To interrupt active work, press **Esc** or say **Stop** when voice is available. Stopping cannot undo a completed action.

<p align="center"><img src="assets/readme/v2/write.png" width="400" alt="SkyRush 2 typing capsule containing the question What is on the screen?"></p>

The capsule and settings panel on this page come from the [V2 Direct2D renderer](skyrush2/src/face/paint.rs), drawn off-screen with example input and default preferences.

### Settings and keyboard controls

<p align="center"><img src="assets/readme/v2/settings.png" width="610" alt="SkyRush 2 settings showing local reasoning, English and Arabic speech, the Windows microphone, a 30-second wake period and the diary enabled"></p>

- **Write to Sky** opens the same field as clicking the capsule or pressing **Ctrl+Shift+Space**. Enter submits and Esc cancels typing.
- **Listen** in the tray menu toggles microphone listening. **Quit** exits. Hiding the capsule or saying “Go to sleep” leaves wake detection available when listening is enabled.
- **After “Sky” I listen for** sets the follow-up period to 10, 30, 60 or 300 seconds. The default is 30 seconds. While awake, speak without repeating the name.
- **I answer in** selects the reply language. **As I speak** follows your input. **Hide when there is nothing to do** controls the idle capsule.

<details>
<summary>Start with the diary disabled and the capsule visible</summary>

With SkyRush closed, run this from `skyrush2`. It copies the [example preferences](skyrush2/settings.example.json) only if the file is absent. For an existing installation change those two switches in Settings.

```powershell
$dir = Join-Path $HOME '.skyrush2'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$file = Join-Path $dir 'settings.json'
if (!(Test-Path $file)) { Copy-Item .\settings.example.json $file }
```

The empty `company` selects local reasoning. The empty `local` selects automatic sizing. The sample contains no key and grants no permissions. See [settings.rs](skyrush2/src/settings.rs) for defaults.

</details>

## Example commands

| Say or type | What to look for |
| --- | --- |
| “Sky, open Chrome” | Switch to an existing matching window or start the browser. |
| “Scroll down” | Scroll the working window. Try “Do it again” to repeat. |
| “What colour is the logo?” | Ask the selected model about the visible image. |
| “Show me where the logo is” | Look for a pointer or highlight near the detected target. |
| “Draw a house” | Try the drawing overlay outside a drawing app. “Clear the drawing” removes it. |
| “Pause the video” | Pause a compatible media session. |
| “سكاي، افتح المتصفح” | Wake SkyRush and ask to open the browser in Arabic. |
| “توقف” | Request a stop during an active task. |

A follow-up like “and make it blue” can modify a running task. A separate request can replace it. If SkyRush asks for confirmation, inspect the target and use **Yes** or **No**. For file tasks, try creating a folder in an empty test directory first. The [file handler](skyrush2/src/hand/files.rs) supports creating folders, copying, moving, renaming and recycling files.

Results depend on accessible control labels, window focus, model behavior and the language used. The [command tests](skyrush2/src/reflex.rs) and [speech routing tests](skyrush2/src/ear/mod.rs) show which phrases the rules recognize.

## How the engine works

<img src="assets/readme/v2/engine.svg" width="100%" alt="SkyRush routes speech or typed input, uses window context, checks proposed actions and observes the result before continuing or replanning.">

[app.rs](skyrush2/src/app.rs) coordinates input, interpretation and execution on separate threads. A window reader keeps a shared view of controls while a task is active. The [conductor](skyrush2/src/conductor.rs) combines the latest view, model output and any new instructions. Here is what happens to a request.

### 1. Detect speech and decide who it is for

The [voice detector](skyrush2/src/ear/voice.rs) processes 16 kHz audio in 30 ms frames. It estimates the room level and requires three consecutive loud frames above both the adaptive floor plus 12 dB and a fixed −45 dB cutoff. It retains a short lead-in so the first consonant survives. Short commands use a shorter silence threshold.

[Speech routing](skyrush2/src/ear/mod.rs) can start transcription at a pause. The CPU speech model converts audio to text. Only then does the router check the wake name, a stop request or an answer to a pending question. Typed input bypasses audio processing. While working, an unfinished phrase can be held for the next breath.

### 2. Choose a shortcut, a new task or a follow-up

[Reflex rules](skyrush2/src/reflex.rs) recognize short requests. Some media or keyboard actions go directly to execution. For ambiguous input, [sense.rs](skyrush2/src/mind/sense.rs) combines the foreground title, other windows, ongoing work, recent context and any outstanding question. The result can be a new order, more instructions, a reply, a note for later, a stop or no action.

The local backend uses two slots of **one Qwen3-VL model**. Slot 1 interprets incoming sentences while slot 0 streams plans. [Recent context](skyrush2/src/course.rs) helps resolve words like “that”. A hosted backend instead uses the configured [provider adapter](skyrush2/src/mind/company.rs).

### 3. Build a plan from the current screen

[UI Automation](skyrush2/src/eye/read.rs) supplies controls, roles, labels, bounds and state. The [world model](skyrush2/src/world.rs) tracks targets across changes. The [prompt builder](skyrush2/src/mind/page.rs) turns the window into a compact numbered list and selects tools relevant to the request. If space is tight, the conductor tries smaller lists.

A question, visual wording, fewer than three actionable non-frame controls or an explicit retry can trigger a [window image](skyrush2/src/eye/picture.rs). For a target without a useful label, [visual grounding](skyrush2/src/mind/find.rs) proposes a region and asks for a closer check.

The [plan parser and grammar](skyrush2/src/mind/plan.rs) describe actions such as `type`, `press` and `done`. By default the local server receives a grammar limiting numeric targets to the supplied marks. Hosted adapters put the grammar in the prompt. A syntactically valid step can still select the wrong control.

### 4. Check the target, act and look again

The conductor can begin acting on complete lines while the rest of the plan streams. It holds consequential steps when speech is still in progress. For a press, the [hand](skyrush2/src/hand/mod.rs) looks up the target again, checks what lies under the intended point and applies the relevant [guard rules](skyrush2/src/guard.rs).

| Guard decision | Example |
| --- | --- |
| `Go` | The recognized action fits the request, or no blocking rule matches. |
| `Ask` | A label such as “Pay now”, “Delete permanently” or “Don’t save” triggers confirmation. |
| `No` | A close-tab action was never requested, or the key combination is blocked. |

The [window-directed pointer](skyrush2/src/hand/own.rs) can post messages to a window. Some controls need UI Automation or [real input](skyrush2/src/hand/real.rs). A changed dialog, missing target or lack of visible progress can lead to another observation or a revised plan. The reasoning loop allows up to 18 iterations. The checks can catch a premature `done`, but a visible change alone cannot prove a task succeeded.

<details>
<summary>Follow the animated form example in the source</summary>

The test `a_plan_is_carried_out_at_once_and_looked_at_once` starts with a field called **To** and a **Next** button. Its scripted model emits these action lines after an initial thought.

```text
type 1 "Omar"
press 2
press "Finish"
done "so it says"
```

The simulated window renames **Next** to **Finish** and then **Finished**. The test asserts the field value, the order of the three interactions and the second model request for verification. The final scripted answer is “All set”. Read the [test fixture](skyrush2/src/conductor/tests.rs) alongside [the execution loop](skyrush2/src/conductor.rs). These lines belong to the internal protocol. Type natural language into the capsule.

</details>

## Permissions and privacy

**The first-run card describes local use.** Selecting a company or remote server changes where data goes. Review the endpoint before using real documents. Even a local model can operate networked applications.

- **Access** — V2 stores the first grant in `%USERPROFILE%\.skyrush2\allowed`. Quit the app and remove that file to restore the prompt. Sleep still permits local speech processing for wake detection. Disable **Listen** or quit to stop listening.
- **Local inference** — audio goes to a local transcription process. Local reasoning uses a separate server on `127.0.0.1`. The [engine launcher](skyrush2/src/mind/engine.rs) supplies process-specific keys and uses Windows job objects to manage the children.
- **External inference** — speech transcripts, typed requests, recent context, titles, control text and window images can go to the chosen endpoint. Provider terms and fees apply. [Windows Credential Manager](skyrush2/src/vault.rs) holds API keys.
- **Local records** — `settings.json` stores preferences. The text diary `diary.txt` is **on by default** and can contain requests, steps and errors. Disable **Keep a diary on this computer** and remove old entries separately. A requested screenshot can write a JPEG to `Pictures\Screenshots`.
- **Limits** — password handling depends on what Windows reports. Treat visible content as potentially exposed in images. The guard uses labels and phrases. It can miss consequences, and a requested send or close can proceed without another prompt. Stay present and verify the result.

See [SECURITY.md](SECURITY.md) for private reporting and access controls.

## Tests and build checks

From `skyrush2`, after dependencies have been fetched, use this subset for a check without desktop automation, microphone capture or live model calls. It uses simulated controls, scripted answers and a loopback HTTP fixture.

```powershell
cargo test --locked --offline --lib -- `
  --skip vault:: --skip hand::files:: --skip the_real_sound `
  --skip from_this_computer_to_a_company_and_back
cargo build --locked --offline --release --bins
```

The filters skip tests that use Windows credentials, modify files or query real audio devices. The second command compiles the app and both trial utilities without starting them. The [Windows CI job](.github/workflows/ci.yml) also checks the V2 workspace. Manual trials can control a desktop or contact a site. See [fixture requirements](skyrush2/PLAN.md) first.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The linker fails or the app has no icon | Check GCC and `windres` on `PATH`. If MinGW splits a path at a space, use a toolchain directory without spaces. |
| “The first SkyRush is still running” | Quit `SkyRush.exe` from the notification area, then launch `SkyRush2.exe`. |
| “My mind did not start” | Check the engine file and DLLs, both model layers and free GPU memory. For hosted use, open Settings and check the company, key and exact model name. |
| “No NVIDIA card was found” | The built-in local path requires NVML. Use a supported driver or configure a separate server or provider. |
| “I cannot hear” | Check both renamed speech files, the CPU server and microphone permission. Restart after installing speech files. Use Ctrl+Shift+Space in the meantime. |
| The capsule disappears | Click the tray icon, use the hotkey or disable idle hiding. Check **Listen** before trying the wake name. |
| A control is missed | Bring the window forward, wait for it to settle and name the exact label. Custom-drawn or elevated windows may resist input. Stop if the pointer targets the wrong control. |

## Contributing and license

For a reproducible bug, [open an issue](https://github.com/dinogx99/SkyRush/issues) with a small synthetic example and your toolchain. Leave out real diary entries, keys and private screens. See [Contributing](CONTRIBUTING.md) for the two workspaces.

SkyRush builds on the work of [Freefall](https://github.com/walidboulanouar/freefall). The [MIT license](LICENSE) credits Freefall and SkyRush contributors. External runtimes and model weights have their own terms.

<p align="center"><img src="assets/readme/v2/sky.svg" width="58" alt="SkyRush 2 aurora icon"></p>
