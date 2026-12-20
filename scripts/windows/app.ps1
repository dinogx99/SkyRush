<#
.SYNOPSIS
    Build SkyRush.exe, the agent on your screen (clients\windows, Rust).

.DESCRIPTION
    Builds the optimized program and puts it in the repository folder, where
    it finds the brain in .venv (run scripts\windows\setup.ps1 first). Needs
    Rust (https://rustup.rs) with a working linker. Run it again after an
    update.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\windows\app.ps1 -Run
#>
[CmdletBinding()]
param([switch]$Run)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Exe = Join-Path $Root "SkyRush.exe"
$Cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $Cargo) {
    $Cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (-not (Test-Path $Cargo)) { throw "Rust is not installed. Get it from https://rustup.rs, then run this again." }
}
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "clients\target" }

# No paths of this computer in the program: the messages of a crash name source
# files, and the folder of the packages holds the user's name.
$Home1 = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$Flags = @($env:RUSTFLAGS -split " " | Where-Object { $_ })
$Flags += "--remap-path-prefix=$Home1=cargo", "--remap-path-prefix=$Root=src", "--remap-path-prefix=$Target=target", "--remap-path-prefix=$env:USERPROFILE=home"
$env:CARGO_ENCODED_RUSTFLAGS = $Flags -join [char]0x1f
& $Cargo build --release --locked --manifest-path (Join-Path $Root "clients\Cargo.toml") --target-dir $Target -p skyrush-windows --bin skyrush-overlay
if ($LASTEXITCODE -ne 0) { throw "The build failed (see the messages above)." }
$Built = Join-Path $Target "release\SkyRush-icon.exe"
Copy-Item (Join-Path $Target "release\skyrush-overlay.exe") $Built -Force
& (Join-Path $PSScriptRoot "icon.ps1") -Exe $Built
try {
    Copy-Item $Built $Exe -Force
} catch {
    throw "SkyRush.exe is running. Quit it from the icon by the clock, then run this again."
}
if (-not (Test-Path (Join-Path $Root ".venv\Scripts\python.exe"))) {
    Write-Warning "The brain is not set up yet: run scripts\windows\setup.ps1"
}
Write-Host "Ready: $Exe" -ForegroundColor Green
if ($Run) { Start-Process $Exe -WorkingDirectory $Root }
