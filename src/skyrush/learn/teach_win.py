"""Record a demonstration on Windows (`skyrush teach NAME`).

Low-level keyboard and mouse hooks (WH_KEYBOARD_LL, WH_MOUSE_LL) on their own
thread, listen-only like act/interrupt_win.py: every event is passed on with
CallNextHookEx, nothing is blocked or changed. Input that a program injected
(SkyRush's own, or any other automation) is ignored, so only what the user
did is recorded. The hook callbacks only copy what they need into a queue;
the steps are built on the caller's thread (learn/steps.StepBuilder).

Privacy: recording runs only while `skyrush teach` is in front of the user,
who started it, and stops at Esc twice or the time limit. Text typed into a
password box (a classic Edit control with ES_PASSWORD) or text that looks like
a secret (redact.py) is never recorded: the step becomes a marker that says a
secret was typed there. The user sees every step and decides whether to save
it. Window titles are not recorded, only program names (notepad.exe).
"""

from __future__ import annotations

import ctypes
import os
import queue
import threading
import time
from ctypes import wintypes

from ..act.interrupt_win import (
    HOOKPROC,
    KBDLLHOOKSTRUCT,
    MSLLHOOKSTRUCT,
    WH_KEYBOARD_LL,
    WH_MOUSE_LL,
    WM_KEYDOWN,
    WM_SYSKEYDOWN,
    _api,
)
from .steps import StepBuilder

WM_QUIT = 0x0012
WM_LBUTTONDOWN, WM_LBUTTONUP = 0x0201, 0x0202
WM_RBUTTONDOWN = 0x0204
WM_MOUSEWHEEL = 0x020A
LLKHF_INJECTED = 0x10
LLMHF_INJECTED = 0x01
ES_PASSWORD = 0x0020
GWL_STYLE = -16
DRAG_PX = 10
STOP_WINDOW_S = 1.0

MODIFIER_VKS = {
    0x10: "shift", 0xA0: "shift", 0xA1: "shift",
    0x11: "ctrl", 0xA2: "ctrl", 0xA3: "ctrl",
    0x12: "alt", 0xA4: "alt", 0xA5: "alt",
    0x5B: "win", 0x5C: "win",
}  # fmt: skip
SPECIAL_VKS = {
    0x09: "tab", 0x0D: "enter", 0x1B: "escape", 0x21: "pgup", 0x22: "pgdn", 0x23: "end", 0x24: "home",
    0x25: "left", 0x26: "up", 0x27: "right", 0x28: "down", 0x2E: "del",
    **{0x70 + i: f"f{i + 1}" for i in range(12)},
}  # fmt: skip
VK_BACK, VK_SPACE, VK_ESCAPE = 0x08, 0x20, 0x1B


class GUITHREADINFO(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("flags", wintypes.DWORD),
        ("hwndActive", wintypes.HWND),
        ("hwndFocus", wintypes.HWND),
        ("hwndCapture", wintypes.HWND),
        ("hwndMenuOwner", wintypes.HWND),
        ("hwndMoveSize", wintypes.HWND),
        ("hwndCaret", wintypes.HWND),
        ("rcCaret", wintypes.RECT),
    ]


def _user32():
    u = ctypes.WinDLL("user32", use_last_error=True)
    u.GetForegroundWindow.restype = wintypes.HWND
    u.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    u.GetWindowThreadProcessId.restype = wintypes.DWORD
    u.GetGUIThreadInfo.argtypes = [wintypes.DWORD, ctypes.POINTER(GUITHREADINFO)]
    u.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    u.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
    u.GetWindowLongW.restype = ctypes.c_long
    u.GetKeyboardLayout.argtypes = [wintypes.DWORD]
    u.GetKeyboardLayout.restype = wintypes.HANDLE
    u.ToUnicodeEx.argtypes = [
        wintypes.UINT, wintypes.UINT, ctypes.POINTER(ctypes.c_ubyte), wintypes.LPWSTR, ctypes.c_int,
        wintypes.UINT, wintypes.HANDLE,
    ]  # fmt: skip
    u.ToUnicodeEx.restype = ctypes.c_int
    u.GetKeyState.argtypes = [ctypes.c_int]
    u.GetKeyState.restype = ctypes.c_short
    u.WindowFromPoint.argtypes = [wintypes.POINT]
    u.WindowFromPoint.restype = wintypes.HWND
    u.GetAncestor.argtypes = [wintypes.HWND, wintypes.UINT]
    u.GetAncestor.restype = wintypes.HWND
    return u


def _focus_is_password(u) -> bool:
    """True when the keyboard focus is a classic password box. Apps that draw
    their own fields (browsers) are covered by the secret check on the text."""
    try:
        fg = u.GetForegroundWindow()
        tid = u.GetWindowThreadProcessId(fg, None)
        info = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
        if not tid or not u.GetGUIThreadInfo(tid, ctypes.byref(info)) or not info.hwndFocus:
            return False
        return bool(u.GetWindowLongW(info.hwndFocus, GWL_STYLE) & ES_PASSWORD)
    except Exception:
        return False


def _char(u, vk: int, scan: int, shift: bool, altgr: bool) -> str:
    """The character `vk` types on the foreground window's keyboard layout,
    without changing the keyboard state (flag 4, Windows 10 1607 and later,
    so dead keys still work for the user)."""
    state = (ctypes.c_ubyte * 256)()
    if shift:
        state[0x10] = 0x80
    if altgr:
        state[0x11] = state[0x12] = 0x80
    if u.GetKeyState(0x14) & 1:  # Caps Lock on
        state[0x14] = 0x01
    tid = u.GetWindowThreadProcessId(u.GetForegroundWindow(), None)
    buf = ctypes.create_unicode_buffer(8)
    n = u.ToUnicodeEx(vk, scan, state, buf, 8, 0x4, u.GetKeyboardLayout(tid))
    return buf.value[:n] if n > 0 else ""


def program_at(u, x: int, y: int) -> str | None:
    """The executable name of the window at a point (no title: titles name files)."""
    try:
        hwnd = u.GetAncestor(u.WindowFromPoint(wintypes.POINT(x, y)), 2)  # GA_ROOT
        pid = wintypes.DWORD()
        u.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        k32.OpenProcess.restype = wintypes.HANDLE
        k32.QueryFullProcessImageNameW.argtypes = [
            wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)
        ]  # fmt: skip
        k32.QueryFullProcessImageNameW.restype = wintypes.BOOL
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        h = k32.OpenProcess(0x1000, False, pid.value)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return None
        try:
            buf = ctypes.create_unicode_buffer(1024)
            size = wintypes.DWORD(1024)
            if not k32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(size)):
                return None
            return os.path.basename(buf.value).lower() or None
        finally:
            k32.CloseHandle(h)
    except Exception:
        return None


class Recorder:
    """Hooks on a thread of their own; `run` builds the steps until Esc twice."""

    def __init__(self, builder: StepBuilder, on_step=None, clock=time.monotonic):
        self.builder = builder
        self.on_step = on_step
        self.clock = clock
        self.events: queue.Queue = queue.Queue()
        self.error: str | None = None
        self._ready = threading.Event()
        self._thread_id: int | None = None
        self._thread: threading.Thread | None = None

    # ------------------------------------------------------------ hook thread
    def _hooks(self) -> None:
        user32, kernel32 = _api()
        u = _user32()
        msg = wintypes.MSG()
        user32.PeekMessageW(ctypes.byref(msg), None, 0, 0, 0)
        mods: set[str] = set()

        def keyboard(n, wparam, lparam):
            if n >= 0:
                try:
                    info = KBDLLHOOKSTRUCT.from_address(int(lparam))
                    if not info.flags & LLKHF_INJECTED:
                        vk, w = int(info.vkCode), int(wparam)
                        down = w in (WM_KEYDOWN, WM_SYSKEYDOWN)
                        if vk in MODIFIER_VKS:
                            (mods.add if down else mods.discard)(MODIFIER_VKS[vk])
                        elif down:
                            altgr = "ctrl" in mods and "alt" in mods
                            ch = _char(u, vk, int(info.scanCode), "shift" in mods, altgr)
                            secret = _focus_is_password(u)
                            self.events.put(("key", vk, frozenset(mods), ch, secret, self.clock()))
                except Exception:
                    pass
            return user32.CallNextHookEx(None, n, wparam, lparam)

        def mouse(n, wparam, lparam):
            if n >= 0:
                try:
                    info = MSLLHOOKSTRUCT.from_address(int(lparam))
                    w = int(wparam)
                    if not info.flags & LLMHF_INJECTED and w in (
                        WM_LBUTTONDOWN,
                        WM_LBUTTONUP,
                        WM_RBUTTONDOWN,
                        WM_MOUSEWHEEL,
                    ):
                        delta = ctypes.c_short(info.mouseData >> 16).value
                        self.events.put(("mouse", w, info.pt.x, info.pt.y, delta, self.clock()))
                except Exception:
                    pass
            return user32.CallNextHookEx(None, n, wparam, lparam)

        kb, ms = HOOKPROC(keyboard), HOOKPROC(mouse)
        hmod = kernel32.GetModuleHandleW(None)
        hk = user32.SetWindowsHookExW(WH_KEYBOARD_LL, kb, hmod, 0)
        hm = user32.SetWindowsHookExW(WH_MOUSE_LL, ms, hmod, 0) if hk else None
        if not hk or not hm:
            if hk:
                user32.UnhookWindowsHookEx(hk)
            self.error = f"could not install the input hooks (Windows error {ctypes.get_last_error()})"
            self._ready.set()
            return
        self._thread_id = int(kernel32.GetCurrentThreadId())
        self._ready.set()
        try:
            while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
                pass
        finally:
            user32.UnhookWindowsHookEx(hk)
            user32.UnhookWindowsHookEx(hm)

    def _stop_hooks(self) -> None:
        if self._thread_id:
            user32, _ = _api()
            user32.PostThreadMessageW(self._thread_id, WM_QUIT, 0, 0)
        if self._thread:
            self._thread.join(timeout=2)

    # --------------------------------------------------------- caller thread
    def run(self, seconds: float = 300.0) -> tuple[list[str], str]:
        """Record until Esc twice or `seconds`; returns (steps, why it stopped)."""
        self._thread = threading.Thread(target=self._hooks, name="skyrush-teach", daemon=True)
        self._thread.start()
        self._ready.wait(5)
        if self.error:
            raise RuntimeError(self.error)
        u = _user32()
        b = self.builder
        deadline = self.clock() + seconds
        escapes: list[float] = []
        down_at: tuple[int, int] | None = None
        why = "time limit reached"
        try:
            while self.clock() < deadline:
                try:
                    ev = self.events.get(timeout=0.1)
                except queue.Empty:
                    continue
                before = len(b.steps)
                if ev[0] == "key":
                    _, vk, mods, ch, secret, t = ev
                    if vk == VK_ESCAPE and not mods:
                        escapes = [e for e in escapes if t - e <= STOP_WINDOW_S] + [t]
                        if len(escapes) >= 2:
                            why = "Esc twice"
                            break
                    combo = [m for m in ("ctrl", "alt", "shift", "win") if m in mods]
                    altgr = "ctrl" in mods and "alt" in mods
                    if vk == VK_BACK and not (set(combo) - {"shift"}):
                        b.backspace()
                    elif ch and ch.isprintable() and (not (set(combo) - {"shift"}) or altgr):
                        b.char(ch, secret=secret)
                    elif vk in SPECIAL_VKS or vk == VK_SPACE:
                        name = SPECIAL_VKS.get(vk, "space")
                        b.press("+".join(combo + [name]))
                    elif combo and (key := _base_key(u, vk)):
                        b.press("+".join(combo + [key]))
                else:
                    _, w, x, y, delta, t = ev
                    if w == WM_LBUTTONDOWN:
                        down_at = (x, y)
                        b.app(program_at(u, x, y))
                    elif w == WM_LBUTTONUP and down_at is not None:
                        x0, y0 = down_at
                        down_at = None
                        if abs(x - x0) > DRAG_PX or abs(y - y0) > DRAG_PX:
                            b.drag(x0, y0, x, y)
                        else:
                            b.click(x0, y0, "left", t)
                    elif w == WM_RBUTTONDOWN:
                        b.app(program_at(u, x, y))
                        b.click(x, y, "right", t)
                    elif w == WM_MOUSEWHEEL:
                        b.wheel(x, y, delta)
                if self.on_step and len(b.steps) > before:
                    for step in b.steps[before:]:
                        self.on_step(step)
        finally:
            self._stop_hooks()
        return b.finish(stop_presses=1), why


def _base_key(u, vk: int) -> str | None:
    """The key's own name for a chord: ctrl+s, ctrl+1, ctrl+- (no modifiers applied)."""
    if 0x41 <= vk <= 0x5A:
        return chr(vk).lower()
    if 0x30 <= vk <= 0x39:
        return chr(vk)
    ch = _char(u, vk, 0, False, False)
    return ch if len(ch) == 1 and ch.isprintable() and not ch.isspace() else None
