"""Spoken replies for `skyrush run --speak`: offline, with the voices the OS already has.

Windows: one long-lived Windows PowerShell process using System.Speech (SAPI),
the voices in Settings > Time & language > Speech. Text reaches it only on
stdin, one line per reply, never on a command line, so a reply cannot become
a command. Nothing is sent over the network and no key is used.
macOS: the built-in `say` command, text on stdin as well.
Elsewhere, or when the voice cannot start, replies stay on screen only.

`stop()` silences it at once (Esc twice, the end of the run).
"""

from __future__ import annotations

import shutil
import subprocess
import sys
import threading

MAX_CHARS = 600  # one reply; longer text is cut, the screen keeps all of it

# Reads one reply per line from stdin and speaks it with the default voice.
# Text is UTF-8 so accents and other scripts arrive intact.
_SAPI_LOOP = (
    "$ErrorActionPreference='Stop';"
    "[Console]::InputEncoding=[Text.UTF8Encoding]::new($false);"
    "Add-Type -AssemblyName System.Speech;"
    "$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;"
    "$s.Rate=1;"
    "while(($l=[Console]::In.ReadLine()) -ne $null){ if($l.Trim()){ $s.Speak($l) } }"
)


def clean(text: str) -> str:
    """One line of plain text: no control characters, capped."""
    text = "".join(ch if ch.isprintable() else " " for ch in str(text))
    return " ".join(text.split())[:MAX_CHARS]


class Speaker:
    def __init__(self, popen=subprocess.Popen):
        self._popen = popen
        self._proc = None
        self._lock = threading.Lock()
        self.error: str | None = None

    def _command(self) -> list[str] | None:
        """The Windows speech process (macOS runs one `say` per reply instead)."""
        if sys.platform != "win32":
            return None
        ps = shutil.which("powershell") or shutil.which("powershell.exe")
        if not ps:
            return None
        return [ps, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", _SAPI_LOOP]

    def available(self) -> bool:
        if sys.platform == "darwin":
            return shutil.which("say") is not None
        return self._command() is not None

    def say(self, text: str) -> None:
        """Speak `text` after anything already queued. Never raises."""
        line = clean(text)
        if not line:
            return
        try:
            with self._lock:
                if sys.platform == "darwin":
                    self._proc = self._popen(["say"], stdin=subprocess.PIPE)
                    self._proc.communicate(line.encode("utf-8"), timeout=60)
                    return
                if self._proc is None or self._proc.poll() is not None:
                    cmd = self._command()
                    if cmd is None:
                        self.error = "no speech engine on this computer"
                        return
                    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
                    self._proc = self._popen(
                        cmd,
                        stdin=subprocess.PIPE,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        creationflags=flags,
                    )
                self._proc.stdin.write(line.encode("utf-8") + b"\n")
                self._proc.stdin.flush()
        except Exception as exc:  # a voice is a nicety: never stop the run for it
            self.error = str(exc) or type(exc).__name__

    def stop(self) -> None:
        """Silence at once and end the speech process."""
        proc, self._proc = self._proc, None
        if proc is None:
            return
        try:
            proc.kill()
        except Exception:
            pass

    def finish(self, timeout: float = 30.0) -> None:
        """Let queued replies finish (end of a run), then end the process."""
        proc, self._proc = self._proc, None
        if proc is None:
            return
        try:
            if proc.stdin:
                proc.stdin.close()
            proc.wait(timeout=timeout)
        except Exception:
            try:
                proc.kill()
            except Exception:
                pass
