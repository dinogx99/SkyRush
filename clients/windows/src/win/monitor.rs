//! The user-input monitor: WH_KEYBOARD_LL and WH_MOUSE_LL on a thread of its
//! own with a message loop. Every event is passed on (CallNextHookEx); a copy
//! goes to the session through a channel, via [`crate::hooks`]. Esc twice
//! stops everything; other user input while the agent works takes over.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use skyrush_client_core::safety::UserEvent;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_QUIT,
};

use crate::hooks::{self, Pumped};

static SINK: OnceLock<Mutex<Option<Sender<UserEvent>>>> = OnceLock::new();
/// Set when GetMessageW fails on the hook thread (the hooks are gone).
static LOST: AtomicBool = AtomicBool::new(false);
static CLOCK: OnceLock<Instant> = OnceLock::new();

fn now() -> f64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Key or button presses and scrolls by the user (not the agent's own
/// tagged input), counted on the hook thread. Drive mode reads it between
/// typed characters to stop a long line at once (`keys::TypingWatch`); the
/// events still go to the session, which decides Esc twice or a takeover.
static USER_INPUT: AtomicU64 = AtomicU64::new(0);

/// The user-input count; `u64::MAX` once the hooks are lost (Esc twice can
/// no longer be seen, so typing stops).
pub fn user_input_count() -> u64 {
    if LOST.load(Ordering::SeqCst) {
        return u64::MAX;
    }
    USER_INPUT.load(Ordering::SeqCst)
}

/// The user's key and button presses outside of this program's own windows,
/// and when the last one was (ms on `now`'s clock): the overlay acts between
/// them (`hands`).
static PRESSES: AtomicU64 = AtomicU64::new(0);
static PRESSED_AT: AtomicU64 = AtomicU64::new(0);
/// Esc twice or the stop button: a step that is running ends (`hands::wait`).
static HALTS: AtomicU64 = AtomicU64::new(0);
static LAST_ESC: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    (now() * 1000.0) as u64
}

pub fn presses() -> u64 {
    PRESSES.load(Ordering::SeqCst)
}

/// How long ago the user last pressed a key or a button, or scrolled.
pub fn quiet_ms() -> u64 {
    match PRESSED_AT.load(Ordering::SeqCst) {
        0 => u64::MAX,
        t => now_ms().saturating_sub(t),
    }
}

/// Changes when the user stops everything; `u64::MAX` when the hooks are
/// lost and Esc twice can no longer be seen.
pub fn halts() -> u64 {
    if LOST.load(Ordering::SeqCst) {
        return u64::MAX;
    }
    HALTS.load(Ordering::SeqCst)
}

pub fn halt() {
    HALTS.fetch_add(1, Ordering::SeqCst);
}

/// What a press means for the step that runs now.
fn pressed(e: &UserEvent) {
    use skyrush_client_core::safety::UserEventKind::KeyDown;
    if e.kind == (KeyDown { escape: true }) {
        let t = now_ms().max(1);
        let before = LAST_ESC.swap(t, Ordering::SeqCst);
        if before != 0 && t - before <= 1_000 {
            halt();
        }
    }
    // SAFETY: plain reads: the window the press goes to.
    let to = unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, WindowFromPoint};
        if matches!(e.kind, KeyDown { .. }) {
            GetForegroundWindow()
        } else {
            let mut p = Default::default();
            let _ = GetCursorPos(&mut p);
            WindowFromPoint(p)
        }
    };
    if super::probe::pid_of(to) != std::process::id() {
        PRESSES.fetch_add(1, Ordering::SeqCst);
        PRESSED_AT.store(now_ms().max(1), Ordering::SeqCst);
    }
}

/// The overlay runs: its talk keys do not take over (`hooks::is_talk_key`).
static TALK_KEYS: AtomicBool = AtomicBool::new(false);

pub fn allow_talk_keys() {
    TALK_KEYS.store(true, Ordering::SeqCst);
}

fn is_talk_key(vk: u32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
    // SAFETY: plain reads of the key state.
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    TALK_KEYS.load(Ordering::SeqCst) && hooks::is_talk_key(vk, down(VK_CONTROL.0), down(VK_MENU.0))
}

fn forward(e: Option<UserEvent>) {
    if let Some(e) = &e
        && hooks::counts_as_user_input(e)
    {
        USER_INPUT.fetch_add(1, Ordering::SeqCst);
        pressed(e);
    }
    if let (Some(e), Some(sink)) = (e, SINK.get())
        && let Ok(guard) = sink.lock()
        && let Some(tx) = guard.as_ref()
    {
        let _ = tx.send(e);
    }
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if !is_talk_key(k.vkCode) {
            forward(hooks::keyboard(wparam.0 as u32, k.vkCode, k.dwExtraInfo, now()));
        }
    }
    // SAFETY: always pass the event on; the monitor never swallows input.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        forward(hooks::mouse(wparam.0 as u32, m.dwExtraInfo, now()));
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub struct Monitor {
    rx: Receiver<UserEvent>,
    thread: u32,
}

impl Monitor {
    /// Install both hooks. One monitor per process.
    pub fn start() -> Result<Monitor, String> {
        let (tx, rx) = channel();
        let sink = SINK.get_or_init(|| Mutex::new(None));
        *sink.lock().map_err(|_| "monitor: poisoned")? = Some(tx);
        now();
        let (ready_tx, ready_rx) = channel::<Result<u32, String>>();
        std::thread::Builder::new()
            .name("skyrush-input-monitor".into())
            .spawn(move || {
                // SAFETY: hooks are installed and removed on this thread, which
                // runs the message loop they need.
                unsafe {
                    let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                    let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
                    let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
                    let (kb, ms) = match (kb, ms) {
                        (Ok(kb), Ok(ms)) => (kb, ms),
                        (kb, ms) => {
                            if let Ok(h) = kb {
                                let _ = UnhookWindowsHookEx(h);
                            }
                            if let Ok(h) = ms {
                                let _ = UnhookWindowsHookEx(h);
                            }
                            let _ = ready_tx.send(Err("monitor: cannot install the low-level hooks".into()));
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(GetCurrentThreadId()));
                    let mut msg = MSG::default();
                    loop {
                        match hooks::pumped(GetMessageW(&mut msg, None, 0, 0).0) {
                            Pumped::Message => {
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                            Pumped::Quit => break,
                            Pumped::Failed => {
                                // Never spin on -1: end the loop and stop the session.
                                LOST.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                    }
                    let _ = UnhookWindowsHookEx(kb);
                    let _ = UnhookWindowsHookEx(ms);
                }
            })
            .map_err(|e| format!("monitor: {e}"))?;
        let thread = ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "monitor: hook thread did not start")??;
        Ok(Monitor { rx, thread })
    }

    /// Everything the user did since the last call. If the hook thread died,
    /// Esc twice can no longer be seen: report it as pressed (fail-safe).
    pub fn drain(&self) -> Vec<UserEvent> {
        let mut events: Vec<UserEvent> = self.rx.try_iter().collect();
        if LOST.swap(false, Ordering::SeqCst) {
            events.extend(hooks::hooks_lost(now()));
        }
        events
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some(sink) = SINK.get()
            && let Ok(mut g) = sink.lock()
        {
            *g = None;
        }
        // SAFETY: ends the hook thread's message loop; it unhooks itself.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
