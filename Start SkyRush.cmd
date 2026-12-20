@echo off
rem Sets SkyRush up at the first start, then opens it.
cd /d "%~dp0"
if exist ".venv\Scripts\python.exe" goto open
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\setup.ps1 -ForUse
if errorlevel 1 (
  echo.
  echo The setup did not finish: see the message above.
  pause
  exit /b 1
)
echo.
echo To hear you, SkyRush needs speech models on this computer, from Hugging Face:
echo   639 MB for English and 24 more languages, and 1 GB for Arabic and the rest.
choice /c YN /m "Download the first one now"
if not errorlevel 2 .venv\Scripts\skyrush.exe speech-model install parakeet:v3
choice /c YN /m "Download the second one (Arabic and the rest) now"
if not errorlevel 2 .venv\Scripts\skyrush.exe speech-model install whisper:turbo
:open
start "" "SkyRush.exe"
