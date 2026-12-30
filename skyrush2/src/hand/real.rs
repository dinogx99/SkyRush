//! The computer's own mouse and keyboard: only for what listens to nothing
//! else, and for the owner's Esc.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::body::{STOPPED, YIELDS};
use super::{keys as names, owner};
use crate::eye::windows as win;

/// Marks what this program sends, so that it never takes it for the user's.
pub const OURS: usize = 0x5359_3230;

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: writes a point.
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn send(what: &[INPUT]) -> Result<(), String> {
    if what.iter().any(|i| i.r#type == INPUT_MOUSE) {
        TAP.store(owner::now(), Ordering::SeqCst);
    }
    // SAFETY: whole records of the size that is told.
    let n = unsafe { SendInput(what, size_of::<INPUT>() as i32) } as usize;
    if n == what.len() {
        return Ok(());
    }
    // Windows takes no input for a program that runs as administrator.
    Err("Windows did not take the input: the window may belong to a program that runs as administrator".into())
}

fn mouse(flags: MOUSE_EVENT_FLAGS, at: (i32, i32), data: i32) -> INPUT {
    // SAFETY: plain questions about the screens.
    let (x, y, w, h) = unsafe {
        (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
    };
    // The middle of the pixel, so that rounding never gives the one beside it.
    let share = |v: i32, from: i32, size: i32| (((v - from) as i64 * 65536 + 32768) / size.max(1) as i64) as i32;
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: share(at.0, x, w), dy: share(at.1, y, h), mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: OURS },
        },
    }
}

fn stroke(vk: u16, unit: u16, up: bool) -> INPUT {
    let mut f = KEYBD_EVENT_FLAGS(0);
    if up {
        f |= KEYEVENTF_KEYUP;
    }
    if vk == 0 {
        f |= KEYEVENTF_UNICODE;
    } else if names::extended(vk) {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    // SAFETY: a look into a table.
    let scan = if vk == 0 { unit } else { unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 } };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: f, time: 0, dwExtraInfo: OURS } } }
}

fn down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: a plain question.
    (unsafe { GetAsyncKeyState(vk.0 as i32) } as u16) & 0x8000 != 0
}

/// Until the owner holds no button and no key.
fn free() -> Result<(), String> {
    let began = Instant::now();
    while [VK_LBUTTON, VK_RBUTTON, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].into_iter().any(down) {
        if began.elapsed() > Duration::from_secs(5) {
            return Err("the owner is using the mouse".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

fn go(to: (i32, i32), what: MOUSE_EVENT_FLAGS) -> INPUT {
    mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | what, to, 0)
}

/// One press with the real mouse, which is back where it was before the owner
/// notices. Never while they hold a button.
pub fn tap(at: (i32, i32)) -> Result<(), String> {
    free()?;
    let home = cursor();
    let r = send(&[go(at, Default::default()), go(at, MOUSEEVENTF_LEFTDOWN)]);
    std::thread::sleep(Duration::from_millis(12));
    send(&[go(at, MOUSEEVENTF_LEFTUP), go(home, Default::default())]).and(r)
}

/// Something taken at the first place and let go at the last: slower at both
/// ends, as whatever is carried needs a moment to notice it.
pub fn carry(places: &[(i32, i32)], show: &mut dyn FnMut((i32, i32)), stop: &AtomicBool) -> Result<(), String> {
    let (Some(first), Some(end)) = (places.first(), places.last()) else { return Ok(()) };
    free()?;
    let home = cursor();
    let rest = |ms| std::thread::sleep(Duration::from_millis(ms));
    // Does the mouse follow at all?
    if send(&[go(*first, Default::default())]).is_err() || { rest(15); let c = cursor(); (c.0 - first.0).abs() + (c.1 - first.1).abs() > 4 } {
        return Err("there is no mouse here".into());
    }
    let mut r = send(&[go(*first, MOUSEEVENTF_LEFTDOWN)]);
    rest(90);
    let mut last = *first;
    for p in places {
        if stop.load(Ordering::SeqCst) || r.is_err() {
            break;
        }
        (last, r) = (*p, send(&[go(*p, Default::default())]));
        show(*p);
        rest(9);
    }
    let stopped = stop.load(Ordering::SeqCst);
    if stopped {
        // Esc gives back what is carried.
        let _ = keys("esc");
        last = *first;
    } else {
        for d in [1, 0] {
            let _ = send(&[go((end.0 + d, end.1), Default::default())]);
            rest(70);
        }
    }
    r = send(&[go(last, MOUSEEVENTF_LEFTUP)]).and(r);
    rest(40);
    let _ = send(&[go(home, Default::default())]);
    if stopped { Err(STOPPED.into()) } else { r }
}

/// A line drawn with the real mouse, for what listens to nothing else.
pub fn drag(places: &[(i32, i32)], show: &mut dyn FnMut((i32, i32)), stop: &AtomicBool) -> Result<(), String> {
    let home = cursor();
    let Some(first) = places.first() else { return Ok(()) };
    let mut r = send(&[go(*first, Default::default()), go(*first, MOUSEEVENTF_LEFTDOWN)]);
    let mut last = *first;
    for p in places {
        if stop.load(Ordering::SeqCst) || r.is_err() {
            break;
        }
        (last, r) = (*p, send(&[go(*p, Default::default())]));
        show(*p);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Whatever happens, the button comes up again.
    send(&[go(last, MOUSEEVENTF_LEFTUP), go(home, Default::default())]).and(r)?;
    if stop.load(Ordering::SeqCst) { Err(STOPPED.into()) } else { Ok(()) }
}

pub fn keys(chord: &str) -> Result<(), String> {
    let (held, key) = names::chord(chord)?;
    for k in &held {
        send(&[stroke(*k, 0, false)])?;
    }
    let pressed = send(&[stroke(key, 0, false)]);
    std::thread::sleep(Duration::from_millis(25));
    // Whatever happens, no key stays down.
    let mut up = vec![stroke(key, 0, true)];
    up.extend(held.iter().rev().map(|k| stroke(*k, 0, true)));
    send(&up).and(pressed)
}

pub fn text(text: &str, stop: &AtomicBool) -> Result<(), String> {
    let moment = owner::now();
    // SAFETY: a plain question.
    let front = || unsafe { GetForegroundWindow() }.0;
    let mine = front();
    let at_once = (text.chars().count() / 220).clamp(1, 40);
    let units: Vec<char> = text.chars().collect();
    for some in units.chunks(at_once) {
        if stop.load(Ordering::SeqCst) {
            return Err(STOPPED.into());
        }
        if owner::since(moment) {
            return Err(YIELDS.into());
        }
        if front() != mine {
            return Err("another window came to the front while it was writing".into());
        }
        for c in some {
            match c {
                // Enter alone would send it off.
                '\n' => self::keys("shift+enter")?,
                '\r' => {}
                '\t' => self::keys("tab")?,
                c => {
                    let mut b = [0u16; 2];
                    let all: Vec<INPUT> = c.encode_utf16(&mut b).iter().flat_map(|u| [stroke(0, *u, false), stroke(0, *u, true)]).collect();
                    send(&all)?;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(7));
    }
    Ok(())
}

static ESC: AtomicBool = AtomicBool::new(false);
/// Any key of the owner; which one is not kept.
static KEY: AtomicBool = AtomicBool::new(false);
/// When our own hand used the real mouse last.
static TAP: AtomicU64 = AtomicU64::new(0);

/// Do the owner's keys and presses go to the window the work is in?
fn in_work(at_mouse: bool) -> bool {
    let Some(mine) = win::work().map(win::hwnd) else { return false };
    // SAFETY: plain questions.
    unsafe { win::belongs(GetForegroundWindow(), mine) && (!at_mouse || { let (x, y) = cursor(); win::belongs(WindowFromPoint(POINT { x, y }), mine) }) }
}

extern "system" fn key_came(code: i32, a: WPARAM, b: LPARAM) -> LRESULT {
    if code >= 0 && a.0 as u32 == WM_KEYDOWN {
        // SAFETY: Windows hands over a whole record.
        let k = unsafe { &*(b.0 as *const KBDLLHOOKSTRUCT) };
        // Only Esc is looked at, and only when a person pressed it.
        if k.vkCode == VK_ESCAPE.0 as u32 && k.dwExtraInfo != OURS && !k.flags.contains(LLKHF_INJECTED) {
            ESC.store(true, Ordering::SeqCst);
        }
        // Shift, Ctrl, Alt and Windows alone write nothing.
        if k.dwExtraInfo != OURS && !k.flags.contains(LLKHF_INJECTED) && !matches!(k.vkCode, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            KEY.store(true, Ordering::SeqCst);
        }
    }
    // SAFETY: every key goes on as it came.
    unsafe { CallNextHookEx(None, code, a, b) }
}

/// While `works` says so, the owner's Esc sets `stop`, and their keys and
/// presses in the window of the work are told to `owner`. All of them reach
/// the window in front as they came.
pub fn watch(stop: &AtomicBool, works: impl Fn() -> bool) {
    ESC.store(false, Ordering::SeqCst);
    // SAFETY: the hook lives on this thread, which takes its messages.
    unsafe {
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_came), None, 0) else { return };
        let mut m = MSG::default();
        while works() {
            MsgWaitForMultipleObjects(None, false, 60, QS_ALLINPUT);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {}
            if ESC.swap(false, Ordering::SeqCst) {
                stop.store(true, Ordering::SeqCst);
            }
            if KEY.swap(false, Ordering::SeqCst) && in_work(false) {
                owner::came();
            }
            let pressed = GetAsyncKeyState(VK_LBUTTON.0 as i32) != 0;
            if pressed && owner::now() > TAP.load(Ordering::SeqCst) + 400 && in_work(true) {
                owner::came();
            }
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}
