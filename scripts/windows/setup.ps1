<#
.SYNOPSIS
    Set up SkyRush's brain on Windows: the `skyrush` command in .venv.

.DESCRIPTION
    Creates .venv in the repository with Python 3.12 or 3.13 and installs
    SkyRush with its exact pinned dependencies, plus:
      - dev        pytest and coverage (for scripts\windows\test.ps1)
      - voice      the microphone (sounddevice)
      - local-stt  on-device speech-to-text, about 121 MB (skip: -NoLocalSpeech)

    Python 3.12 or 3.13 is used because on-device speech has no wheels for
    newer versions yet. With uv installed (https://docs.astral.sh/uv/) the
    right Python is downloaded if missing; without uv, the py launcher must
    find 3.12 or 3.13 (python.org installer).

    Nothing is downloaded but Python packages from PyPI. No model, key or
    account is needed. Run it again at any time: it updates .venv in place.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1
.EXAMPLE
    scripts\windows\setup.ps1 -NoLocalSpeech
#>
[CmdletBinding()]
param(
    [switch]$NoLocalSpeech,
    # Only what using it needs, without the test tools.
    [switch]$ForUse,
    [ValidateSet("3.12", "3.13")][string]$Python = "3.12"
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Venv = Join-Path $Root ".venv"
$VenvPython = Join-Path $Venv "Scripts\python.exe"

function Write-Step($Text) { Write-Host "==> $Text" -ForegroundColor Cyan }

function Test-VenvVersion {
    if (-not (Test-Path $VenvPython)) { return $false }
    $v = & $VenvPython -c "import sys; print('%d.%d' % sys.version_info[:2])" 2>$null
    return ($v -eq "3.12" -or $v -eq "3.13")
}

Set-Location $Root
$Extras = if ($ForUse) { "voice" } else { "dev,voice" }
if (-not $NoLocalSpeech) { $Extras += ",local-stt" }
$Uv = Get-Command uv -ErrorAction SilentlyContinue

if (-not (Test-VenvVersion)) {
    if (Test-Path $Venv) {
        Write-Step "Replacing .venv (it is not Python 3.12 or 3.13)"
        Remove-Item -Recurse -Force $Venv
    }
    Write-Step "Creating .venv with Python $Python"
    if ($Uv) {
        & uv venv --python $Python $Venv
    } else {
        $Py = Get-Command py -ErrorAction SilentlyContinue
        if (-not $Py) {
            throw "Python $Python not found. Install uv (https://docs.astral.sh/uv/) or Python $Python from python.org, then run this again."
        }
        & py "-$Python" -m venv $Venv
    }
    if ($LASTEXITCODE -ne 0) { throw "Could not create .venv with Python $Python." }
} else {
    Write-Step "Using the existing .venv"
}

Write-Step "Installing SkyRush with extras [$Extras] (exact pinned versions)"
if ($Uv) {
    & uv pip install --python $VenvPython -e ".[$Extras]"
} else {
    & $VenvPython -m pip install --disable-pip-version-check -e ".[$Extras]"
}
if ($LASTEXITCODE -ne 0) { throw "Install failed (see the messages above)." }

Write-Step "Checking the install"
& $VenvPython -c "import skyrush, sys; print('skyrush', skyrush.__version__, 'on Python', sys.version.split()[0])"
if ($LASTEXITCODE -ne 0) { throw "SkyRush did not import after the install." }

$SkyRush = Join-Path $Venv "Scripts\skyrush.exe"
Write-Host ""
Write-Host "SkyRush is ready." -ForegroundColor Green
Write-Host "  Check your setup:        $SkyRush doctor"
Write-Host "  Try with no model:       $SkyRush run --dry-run --text `"scroll down`""
Write-Host "  Free local model:        install Ollama (https://ollama.com), then: ollama pull qwen3-vl:4b-instruct"
if (-not $NoLocalSpeech) {
    Write-Host "  Offline voice:           $SkyRush speech-model install whisper:turbo"
}
Write-Host "  SkyRush on your screen: scripts\windows\app.ps1 (needs Rust), then SkyRush.exe"
Write-Host "  Run the tests:           scripts\windows\test.ps1"
Write-Host "Or activate .venv to use plain 'skyrush':  .venv\Scripts\Activate.ps1"
