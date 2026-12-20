//! Sharing one mouse and one keyboard with the user. Windows has a single
//! pointer and a single window that takes the keys, so the agent borrows them
//! for the moment a step takes: it waits until the user's hands rest, brings
//! the window it works in to the front if the user went elsewhere, and puts
//! the pointer back where the user had it, moved by as much as they moved it
//! meanwhile. Nothing the user does stops the task, except Esc twice and the
//! stop button, which also end a step in the middle.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use skyrush_client_core::plan::PlannedEvent;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, SendInput, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

use super::{input, monitor, probe};
use crate::keys::{EXTRA_INFO, MODIFIER_VKS};

/// The user's last key press is this long ago before the agent types, and
/// their last click before it clicks.
const KEYS_REST_MS: u64 = 550;
const CLICK_REST_MS: u64 = 220;
/// How long a step waits for the user (the brain waits 30 s for a step).
const WAIT: Duration = Duration::from_secs(20);
/// After this the user is told what the agent waits for.
const TELL: Duration = Duration::from_millis(1_200);

/// The window the agent works in, 0: the one in front.
static WORK: AtomicIsize = AtomicIsize::new(0);
/// The user's presses when the agent last acted.
static PRESSES: AtomicU64 = AtomicU64::new(0);
/// The agent waits for the user's hands now (the bar says so).
static WAITING: AtomicBool = AtomicBool::new(false);
static BORROWED: Mutex<Option<Borrowed>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Borrowed {
    /// Where the user had the pointer.
    from: (i32, i32),
    /// Where the agent left it.
    to: (i32, i32),
}

/// Where the user's pointer belongs: where it was, moved as they moved it.
pub fn returned(from: (i32, i32), to: (i32, i32), now: (i32, i32)) -> (i32, i32) {
    (from.0 + now.0 - to.0, from.1 + now.1 - to.1)
}

fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

pub fn front() -> HWND {
    // SAFETY: a plain read.
    unsafe { GetForegroundWindow() }
}

/// Where the next key lands: the text cursor of the window in front, else
/// (a program that draws its own) the middle of that window.
pub fn caret() -> Option<(f64, f64)> {
    let h = front();
    if h.is_invalid() || ours(h) {
        return None;
    }
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: sized, valid out values; plain reads of another window.
    unsafe {
        let thread = GetWindowThreadProcessId(h, None);
        let r = info.rcCaret;
        if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndCaret.is_invalid() && info.rcCaret != r {
            let mut p = POINT {
                x: info.rcCaret.right,
                y: info.rcCaret.bottom,
            };
            if ClientToScreen(info.hwndCaret, &mut p).as_bool() {
                return Some((p.x as f64, p.y as f64));
            }
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        Some(((r.left + r.right) as f64 / 2.0, (r.top + r.bottom) as f64 / 2.0))
    }
}

/// The window the user works in, in front or not (`winlist::work_window`).
pub fn work() -> Option<HWND> {
    let front = front().0 as isize;
    crate::winlist::work_window(front, std::process::id(), &probe::raw_windows()).map(probe::hwnd)
}

/// Keys go to the window in front: when that is none the user sees, theirs
/// gets the front first.
pub fn regain() {
    if let Some(h) = work().filter(|h| *h != front()) {
        bring_front(h);
    }
}

/// One of this program's own windows (the bar's text field).
pub fn ours(h: HWND) -> bool {
    !h.is_invalid() && probe::pid_of(h) == std::process::id()
}

fn down(vk: u16) -> bool {
    // SAFETY: a plain read of the key state.
    let state = unsafe { GetAsyncKeyState(vk as i32) };
    state < 0
}

pub fn waiting() -> bool {
    WAITING.load(Ordering::SeqCst)
}

/// The user's hands are in the way of `keys` (typing) or of a click.
fn in_the_way(keys: bool, agent_holds: &[u16]) -> bool {
    let rest = if keys { KEYS_REST_MS } else { CLICK_REST_MS };
    [VK_LBUTTON.0, VK_RBUTTON.0, VK_MBUTTON.0].into_iter().any(down)
        || MODIFIER_VKS.iter().any(|vk| !agent_holds.contains(vk) && down(*vk))
        || monitor::quiet_ms() < rest
        || (keys && ours(front()))
}

/// Wait until the user's hands rest. Err: they stopped it, or they were busy
/// for too long; nothing was posted then.
pub fn wait(keys: bool, agent_holds: &[u16], halts: u64) -> Result<(), String> {
    let start = Instant::now();
    let result = loop {
        if monitor::halts() != halts {
            break Err("interrupted: stopped by the user".into());
        }
        if !in_the_way(keys, agent_holds) {
            break Ok(());
        }
        if start.elapsed() > WAIT {
            break Err("user_busy: the user was typing or clicking the whole time".into());
        }
        if start.elapsed() > TELL {
            WAITING.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(12));
    };
    WAITING.store(false, Ordering::SeqCst);
    result
}

/// A request starts in the window in front now.
pub fn start_here() {
    let h = front();
    WORK.store(if ours(h) { 0 } else { h.0 as isize }, Ordering::SeqCst);
    PRESSES.store(monitor::presses(), Ordering::SeqCst);
}

/// The agent acted: a window that came to the front by it is where it works.
pub fn acted() {
    let h = front();
    if !ours(h) {
        WORK.store(h.0 as isize, Ordering::SeqCst);
    }
    PRESSES.store(monitor::presses(), Ordering::SeqCst);
}

/// Bring the agent's window back when the user went to another one. A window
/// that came to the front by itself (a dialog, a page that opened) is where
/// the work goes on. True: the window changed and needs a moment to draw.
pub fn take_place() -> bool {
    let work = WORK.load(Ordering::SeqCst);
    let now = front();
    if work == 0 || now.0 as isize == work {
        return false;
    }
    let h = probe::hwnd(work);
    // SAFETY: plain queries; a stale handle answers no.
    let there = unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() };
    if !there || (monitor::presses() == PRESSES.load(Ordering::SeqCst) && !ours(now)) {
        if !ours(now) {
            WORK.store(now.0 as isize, Ordering::SeqCst);
        }
        return false;
    }
    bring_front(h)
}

/// Windows gives the front only to a program with the latest input, so an
/// empty pointer event of our own goes out first.
pub fn bring_front(h: HWND) -> bool {
    // SAFETY: requests on a window handle; one initialized INPUT record.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let nothing = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwExtraInfo: EXTRA_INFO,
                    ..Default::default()
                },
            },
        };
        SendInput(&[nothing], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(h);
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        if front() == h {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Take the pointer for `events`, if they move it.
pub fn borrow(events: &[PlannedEvent]) {
    let Some(to) = events.iter().rev().find_map(|e| match e {
        PlannedEvent::MouseMove { x, y } => Some((x.floor() as i32, y.floor() as i32)),
        _ => None,
    }) else {
        return;
    };
    let (Some(now), Ok(mut b)) = (cursor(), BORROWED.lock()) else {
        return;
    };
    let from = b.map_or(now, |b| returned(b.from, b.to, now));
    *b = Some(Borrowed { from, to });
}

/// Give the pointer back.
pub fn give_back() {
    let Some(b) = BORROWED.lock().ok().and_then(|mut b| b.take()) else {
        return;
    };
    if let Some(now) = cursor() {
        let (x, y) = returned(b.from, b.to, now);
        input::put_pointer(x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::returned;

    #[test]
    fn the_pointer_goes_back_with_what_the_user_moved_meanwhile() {
        assert_eq!(returned((100, 100), (800, 400), (800, 400)), (100, 100));
        assert_eq!(returned((100, 100), (800, 400), (812, 395)), (112, 95));
    }
}
