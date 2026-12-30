//! The windows of the screen: which one is in front, and what programs they
//! belong to.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PWSTR};

use crate::mind::plan::Deed;
use crate::world::{Rect, Window};

pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

pub fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    // SAFETY: a buffer of the length that is told.
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn title(h: HWND) -> String {
    let mut b = [0u16; 400];
    // SAFETY: as above; for a window of another process it reads no message.
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    // SAFETY: writes one number.
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

/// Where it is seen, without the shadow around it.
pub fn place(h: HWND) -> Rect {
    let mut r = RECT::default();
    // SAFETY: a RECT of its own size.
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_err() || r.right <= r.left {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Minimized, but open.
fn away(h: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: plain questions about a window.
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(h).as_bool() && IsIconic(h).as_bool() && cloaked == 0
    }
}

fn hidden(h: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: plain questions about a window.
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || cloaked != 0
    }
}

pub fn exe_of(p: u32) -> String {
    let mut b = [0u16; 520];
    let mut n = b.len() as u32;
    // SAFETY: the handle is closed, the length is that of the buffer.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p) else { return String::new() };
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}

/// The name a program gives itself: "Google Chrome" and "Chromium" both are
/// chrome.exe.
pub fn name_of(exe: &str) -> String {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap();
    let known = known.get_or_insert_default();
    if let Some(n) = known.get(exe) {
        return n.clone();
    }
    let short = exe.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches(".exe").to_string();
    let n = described(exe).filter(|d| !d.trim().is_empty()).unwrap_or(short);
    known.insert(exe.into(), n.clone());
    n
}

fn described(exe: &str) -> Option<String> {
    let path = HSTRING::from(exe);
    // SAFETY: the block is as large as Windows says; what VerQueryValueW
    // points to lies in it and is copied before it goes.
    unsafe {
        let n = GetFileVersionInfoSizeW(&path, None);
        if n == 0 {
            return None;
        }
        let mut block = vec![0u8; n as usize];
        GetFileVersionInfoW(&path, None, n, block.as_mut_ptr().cast()).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        let codes = if VerQueryValueW(block.as_ptr().cast(), windows::core::w!("\\VarFileInfo\\Translation"), &mut at, &mut len).as_bool() && len >= 4 {
            let p = at.cast::<u16>();
            (*p, *p.add(1))
        } else {
            (0x0409, 0x04b0)
        };
        let key = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", codes.0, codes.1));
        (VerQueryValueW(block.as_ptr().cast(), &key, &mut at, &mut len).as_bool() && len > 1)
            .then(|| String::from_utf16_lossy(std::slice::from_raw_parts(at.cast::<u16>(), len as usize - 1)))
    }
}

fn about(h: HWND) -> Window {
    let exe = exe_of(pid(h));
    Window { handle: h.0 as isize, title: title(h), app: name_of(&exe), exe, at: place(h), away: away(h) }
}

/// All windows of this desktop, the topmost first.
fn all() -> Vec<HWND> {
    extern "system" fn one(h: HWND, to: LPARAM) -> BOOL {
        // SAFETY: `to` is the vector below, for as long as the call lasts.
        unsafe { (*(to.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut v: Vec<HWND> = Vec::new();
    // SAFETY: the callback ends before `v` does.
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&raw mut v as isize)) };
    v
}

const SHELL: [&str; 6] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow"];

/// A window a person would count as one.
fn real(h: HWND) -> bool {
    // SAFETY: plain questions about a window.
    let (style, owner) = unsafe { (GetWindowLongW(h, GWL_EXSTYLE) as u32, GetWindow(h, GW_OWNER)) };
    let tool = style & WS_EX_TOOLWINDOW.0 != 0 && style & WS_EX_APPWINDOW.0 == 0;
    let r = place(h);
    !tool && (r.w > 60 && r.h > 40 || away(h)) && owner.map_or(true, |o| o.is_invalid()) && !title(h).is_empty() && !SHELL.contains(&class(h).as_str())
}

/// The window the work is in. The owner may go to another one meanwhile: the
/// work stays where it is.
#[derive(Default)]
struct Work {
    on: bool,
    mine: isize,
    /// The one in front at the last look: a change is judged once.
    fore: isize,
    /// The windows there were when the hand did something, and when that was.
    knew: Vec<isize>,
    acted: Option<Instant>,
    /// Until then whatever comes to the front was opened by us.
    opens: Option<Instant>,
}

static WORK: Mutex<Work> = Mutex::new(Work { on: false, mine: 0, fore: 0, knew: Vec::new(), acted: None, opens: None });

/// A work begins in the window the owner has in front, or it is over.
pub fn begin(on: bool) {
    *WORK.lock().unwrap() = Work { on, ..Default::default() };
}

/// The hand does something now: a window that is new after it, is ours.
pub fn acts() {
    let now = all().into_iter().filter(|h| !hidden(*h)).map(|h| h.0 as isize).collect();
    let mut w = WORK.lock().unwrap();
    (w.knew, w.acted) = (now, Some(Instant::now()));
}

/// Something is being opened: what comes to the front next is ours. `h`: it
/// is this window.
pub fn opens(h: Option<isize>) {
    let mut w = WORK.lock().unwrap();
    match h {
        Some(h) => w.mine = h,
        None => w.opens = Some(Instant::now() + Duration::from_secs(15)),
    }
}

/// The window the work is in, or else the one in front.
pub fn work() -> Option<isize> {
    let mine = WORK.lock().unwrap().mine;
    if mine != 0 && !hidden(hwnd(mine)) { Some(mine) } else { seen().map(|s| s.front.handle) }
}

/// Is it this window, a part of it, or a menu or dialog that hangs from it?
pub fn belongs(h: HWND, mine: HWND) -> bool {
    if h.is_invalid() {
        return false;
    }
    // SAFETY: plain questions about windows.
    let (root, owner) = unsafe { (GetAncestor(h, GA_ROOT), GetAncestor(h, GA_ROOTOWNER)) };
    root == mine || owner == mine || (pid(root) == pid(mine) && !real(root))
}

/// Which window is the work in, when `fore` is in front?
fn judge(w: &mut Work, fore: HWND) -> HWND {
    if !w.on {
        return fore;
    }
    let (f, mine) = (fore.0 as isize, hwnd(w.mine));
    let gone = w.mine == 0 || hidden(mine);
    let ours = || {
        let lately = |t: Option<Instant>, s| t.is_some_and(|t: Instant| t.elapsed() < Duration::from_secs(s));
        let hangs = belongs(fore, mine) && real(fore);
        hangs || w.opens.is_some_and(|t| t > Instant::now()) || (lately(w.acted, 5) && !w.knew.contains(&f))
    };
    if gone || (f != w.fore && f != w.mine && ours()) {
        w.mine = f;
        w.opens = None;
    }
    w.fore = f;
    hwnd(w.mine)
}

pub struct Seen {
    pub front: Window,
    /// Menus and lists that hang from it, over it.
    pub over: Vec<HWND>,
    pub others: Vec<Window>,
}

pub fn seen() -> Option<Seen> {
    // SAFETY: plain questions.
    let (me, fore) = unsafe { (GetCurrentProcessId(), GetForegroundWindow()) };
    let whole: Vec<HWND> = all().into_iter().filter(|h| pid(*h) != me).collect();
    let all: Vec<HWND> = whole.iter().copied().filter(|h| !hidden(*h)).collect();
    // The bar below and the ground behind are no window to work in.
    let ground = |h: HWND| ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class(h).as_str());
    let front = if !fore.is_invalid() && pid(fore) != me && !hidden(fore) && !ground(fore) {
        fore
    } else {
        // Our own bar has the keyboard, or it is a desktop of its own.
        *all.iter().find(|h| real(**h)).or_else(|| all.iter().find(|h| class(**h) == "Progman"))?
    };
    let front = judge(&mut WORK.lock().unwrap(), front);
    let owner = pid(front);
    let over = all.iter().take_while(|h| **h != front).copied().filter(|h| pid(*h) == owner && !place(*h).empty() && belongs(*h, front)).collect();
    let others = all.iter().filter(|h| **h != front && real(**h)).chain(whole.iter().filter(|h| away(**h) && real(**h))).take(20).map(|h| about(*h)).collect();
    Some(Seen { front: about(front), over, others })
}

/// Is it done? Asked of Windows itself: the last look may be older.
pub fn gone(h: isize, what: Deed) -> bool {
    let h = hwnd(h);
    // SAFETY: plain questions; a handle that is no window any more is one.
    unsafe {
        match what {
            Deed::Close => !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool(),
            Deed::Minimize => IsIconic(h).as_bool(),
            Deed::Maximize => IsZoomed(h).as_bool(),
            Deed::Left | Deed::Right => !IsZoomed(h).as_bool() && place(h) == half(h, what == Deed::Right),
        }
    }
}

/// Told to the window itself. It may still ask whether to save something.
pub fn deed(h: isize, what: Deed) -> Result<(), String> {
    if gone(h, what) {
        return Ok(());
    }
    let h = hwnd(h);
    // SAFETY: messages without pointers.
    unsafe {
        match what {
            Deed::Close => PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string()),
            Deed::Minimize => ShowWindowAsync(h, SW_MINIMIZE).ok().map_err(|e| e.to_string()),
            Deed::Maximize => ShowWindowAsync(h, SW_MAXIMIZE).ok().map_err(|e| e.to_string()),
            Deed::Left | Deed::Right => {
                if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                    std::thread::sleep(Duration::from_millis(120));
                }
                // The shadow around a window belongs to it, but not to its place.
                let (mut o, r, to) = (RECT::default(), place(h), half(h, what == Deed::Right));
                let _ = GetWindowRect(h, &mut o);

                let (l, t) = (r.x - o.left, r.y - o.top);
                let (wide, high) = (to.w + (o.right - o.left - r.w), to.h + (o.bottom - o.top - r.h));
                SetWindowPos(h, None, to.x - l, to.y - t, wide, high, SWP_NOZORDER | SWP_NOACTIVATE).map_err(|e| e.to_string())
            }
        }
    }
}

/// The left or right half of the screen a window is on.
fn half(h: HWND, right: bool) -> Rect {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: a plain question; the structure tells its size.
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i) };
    let (r, w) = (i.rcWork, (i.rcWork.right - i.rcWork.left) / 2);
    Rect::new(if right { r.right - w } else { r.left }, r.top, w, r.bottom - r.top)
}

/// Bring a window to the front. Windows allows it to the program that had the
/// last input; a tap on Alt makes that this one.
pub fn bring(h: isize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let h = hwnd(h);
    // SAFETY: plain calls; the key that goes down comes up again.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        for _ in 0..3 {
            if SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h {
                return true;
            }
            let alt = |up| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
            };
            SendInput(&[alt(false), alt(true)], size_of::<INPUT>() as i32);
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let _ = BringWindowToTop(h);
        GetForegroundWindow() == h
    }
}
