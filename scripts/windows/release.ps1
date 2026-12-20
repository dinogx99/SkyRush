<#
.SYNOPSIS
    Make the zip of a release: dist\SkyRush-VERSION-windows-x64.zip and its SHA-256.

.DESCRIPTION
    Builds SkyRush.exe and packs it with the brain's source and the setup
    script. Publishes nothing. The workflow release.yml runs the same.
#>
$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Version = [regex]::Match([IO.File]::ReadAllText("$Root\pyproject.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
& (Join-Path $PSScriptRoot "app.ps1")
$Name = "SkyRush-$Version-windows-x64"
$Stage = Join-Path $Root "dist\$Name"
if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Force "$Stage\scripts\windows" | Out-Null
foreach ($f in "SkyRush.exe", "Start SkyRush.cmd", "README.md", "LICENSE", "CHANGELOG.md", "pyproject.toml") { Copy-Item "$Root\$f" $Stage }
Copy-Item "$Root\scripts\windows\setup.ps1" "$Stage\scripts\windows"
New-Item -ItemType Directory -Force "$Stage\clients\windows\assets" | Out-Null
Copy-Item "$Root\clients\windows\assets\logo.png" "$Stage\clients\windows\assets"
& robocopy "$Root\src" "$Stage\src" /E /XD __pycache__ skyrush.egg-info /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "Copying the brain failed." }
$Zip = "$Stage.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path $Stage -DestinationPath $Zip
$Hash = -join ([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($Zip)) | ForEach-Object { $_.ToString('x2') })
[IO.File]::WriteAllText("$Zip.sha256", "$Hash  $Name.zip`n")
Write-Host "Ready: $Zip" -ForegroundColor Green
exit 0
