# SkyRush 2 workspace

The [Windows setup guide](../README.md#build-on-windows) covers the application. The [engine walkthrough](../README.md#how-the-engine-works) follows a request from the microphone or keyboard to the foreground window. The Rust workspace is independent of the V1 Python package and client.

## Development fixtures

The [conductor tests](src/conductor/tests.rs) use an in-memory window, scripted model answers and a simulated pointer. Start with the [filtered test command](../README.md#tests-and-build-checks). The HTML files here are synthetic pages compiled into the trial utility.

The [trial](src/bin/trial.rs) and [hidden](src/bin/hidden.rs) binaries are manual developer tools. Some scenarios launch programs, send input, use the clipboard, take pictures, access sites or start models. A separate Windows desktop still shares resources with your session. Use a disposable Windows VM without personal data or accounts if you investigate them.

- The intent trial reads `pages/heard.txt`. Copy [the synthetic example](pages/heard.example.txt) to that path to define cases. Each expected action precedes ` = ` and the sample utterance.
- Voice scenarios read local fixtures such as `pages/voice/sky.wav` and `pages/voice/stop.wav`. The [tape reader](src/bin/trial.rs) expects 16 kHz mono, signed 16-bit little-endian PCM WAV. The scenario specifies each required name. Bring your own permitted recordings for the cases you run.
- The sample preferences are in [settings.example.json](settings.example.json). Install models separately. Keep diaries, screen captures, local paths, credentials and recordings out of commits.
