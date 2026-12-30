# Contributing to SkyRush 2

Work in [skyrush2](skyrush2). Start with the [Windows build](README.md#build-on-windows) and run the [isolated library checks](README.md#tests-and-build-checks). Prefer a small failing example using the simulated window and scripted responses in [conductor tests](skyrush2/src/conductor/tests.rs). Include the Windows version, toolchain and test result in your pull request.

For changes to target selection or input, cover an unexpected window change and a refused action. For configuration changes, check the default and a missing value. Keep real screens, utterances, diaries, keys, compiled programs and model files out of patches. See [manual test limitations](skyrush2/PLAN.md) and the [security policy](SECURITY.md).

## Legacy SkyRush 1

The instructions below apply only to the original Python and Rust client.
Thanks for helping. SkyRush sees a screen and acts on it, so changes are read with care.

## Set up

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1      # the brain in .venv, with the test tools
powershell -ExecutionPolicy Bypass -File scripts\windows\app.ps1 -Run   # builds SkyRush.exe and starts it
```

## Before a pull request

```powershell
scripts\windows\test.ps1                                                              # Python tests: offline, no real mouse or keyboard
uvx ruff check src tests; uvx ruff format --check src tests
cargo fmt --check --manifest-path clients\Cargo.toml
cargo clippy --locked --manifest-path clients\Cargo.toml --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path clients\Cargo.toml
```

- A fix comes with a test that fails without it.
- Tests never use the network, a key, or the real mouse and keyboard.
- Never weaken the safety gate (`src/skyrush/safety`) to make something work.
- Changed what the model is told? Run `tests\bench\desk\desk.py` and `talk.py` with a local model and write both results in the pull request. The `new_*` conversations are there to check, not to tune on.
- `SkyRush.exe --practice` shows every step without clicking or typing.
