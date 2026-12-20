<#
.SYNOPSIS
    Run SkyRush's Python tests on Windows (the counterpart of `make test-python`).

.DESCRIPTION
    Runs pytest in .venv (create it first with scripts\windows\setup.ps1).
    Tests run offline: no network, no real mouse or keyboard input, no key.
    Any arguments are passed to pytest.

.EXAMPLE
    scripts\windows\test.ps1
.EXAMPLE
    scripts\windows\test.ps1 tests\test_instant.py -x
#>
$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$VenvPython = Join-Path $Root ".venv\Scripts\python.exe"
if (-not (Test-Path $VenvPython)) {
    throw "No .venv yet. Run scripts\windows\setup.ps1 first."
}
Set-Location $Root
& $VenvPython -m pytest -p no:cacheprovider @args
exit $LASTEXITCODE
