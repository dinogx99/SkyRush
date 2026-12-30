//! The program's own pointer. The owner's mouse stays where it is: a press, a
//! text and a scroll are told to the window the work is in, also when the
//! owner has another one in front meanwhile. A wrong place is a wrong press
//! here too, because the window decides itself what lies there.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::body::{Body, STOPPED, Tap, YIELDS, along, way};
use super::{keys, owner, real};
use crate::eye::windows as win;

pub struct Own {
    at: (i32, i32),
}

impl Default for Own {
    /// It comes out of the capsule at the lower edge.
    fn default() -> Own {
        // SAFETY: plain questions.
        Own { at: unsafe { (GetSystemMetrics(SM_CXSCREEN) / 2, GetSystemMetrics(SM_CYSCREEN) - 90) } }
    }
}

/// Windows whose insides do not listen to messages: Windows' newer programs,
/// menus, and lists of the Explorer. They are asked through their names.
const DEAF: [&str; 12] = ["Windows.UI", "Microsoft.UI", "ApplicationFrame", "WinUIDesktop", "HwndWrapper[", "DirectUIHWND", "NetUIHWND", "#32768", "Xaml", "Shell_", "TaskList", "InputSite"];

fn deaf(h: HWND) -> bool {
    let c = win::class(h);
    DEAF.iter().any(|d| c.starts_with(d) || c.contains(".UI.Xaml"))
}

fn post(h: HWND, msg: u32, w: usize, l: isize) -> Result<(), String> {
    // SAFETY: only numbers are given over.
    unsafe { PostMessageW(Some(h), msg, WPARAM(w), LPARAM(l)) }.map_err(|e| {
        if e.code().0 as u32 == 0x8007_0005 { "Windows does not allow it: that program runs as administrator".into() } else { e.to_string() }
    })
}

fn place(x: i32, y: i32) -> isize {
    ((y as u16 as u32) << 16 | x as u16 as u32) as isize
}

fn front() -> Result<HWND, String> {
    win::work().map(win::hwnd).ok_or("there is no window".into())
}

/// The part of the window that lies at this place, and the place in it.
fn window(at: (i32, i32)) -> Result<(HWND, isize), String> {
    let mine = front()?;
    let p = POINT { x: at.0, y: at.1 };
    // SAFETY: plain questions about windows.
    unsafe {
        let mut h = WindowFromPoint(p);
        if h.is_invalid() || !win::belongs(h, mine) {
            // Another window lies over it: go down inside ours.
            h = mine;
            for _ in 0..12 {
                let mut c = p;
                let _ = ScreenToClient(h, &mut c);
                let n = ChildWindowFromPointEx(h, c, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT);
                if n.is_invalid() || n == h {
                    break;
                }
                h = n;
            }
        }
        let mut c = p;
        let _ = ScreenToClient(h, &mut c);
        Ok((h, place(c.x, c.y)))
    }
}

/// The part of the window that has the keyboard, and its thread.
fn focus() -> Result<(HWND, u32), String> {
    let mine = front()?;
    // SAFETY: plain questions; the structure tells its own size.
    unsafe {
        let thread = GetWindowThreadProcessId(mine, None);
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(thread, &mut g);
        let h = g.hwndFocus;
        Ok((if h.is_invalid() || !win::belongs(h, mine) { mine } else { h }, thread))
    }
}

/// Is ours the window that gets the real keys?
fn in_front(mine: HWND) -> bool {
    // SAFETY: a plain question.
    win::belongs(unsafe { GetForegroundWindow() }, mine)
}

/// The real keyboard, for what listens to nothing else: only when it goes to
/// the right window.
fn really(mine: HWND, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !in_front(mine) && !win::bring(mine.0 as isize) {
        return Err("that window has to be in front for this, and Windows did not let it come".into());
    }
    f()
}

impl Body for Own {
    fn glide(&mut self, to: (i32, i32), follow: &mut dyn FnMut((i32, i32)) -> Option<(i32, i32)>, stop: &AtomicBool) -> Result<(i32, i32), String> {
        let mut off = (0, 0);
        for (x, y) in way(self.at, to) {
            if stop.load(Ordering::SeqCst) {
                return Err(STOPPED.into());
            }
            self.at = (x.round() as i32 + off.0, y.round() as i32 + off.1);
            if let Some(d) = follow(self.at) {
                off = (off.0 + d.0, off.1 + d.1);
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        self.at = (to.0 + off.0, to.1 + off.1);
        let (h, l) = window(self.at)?;
        post(h, WM_MOUSEMOVE, 0, l)?;
        Ok(self.at)
    }

    fn takes(&self, at: (i32, i32)) -> bool {
        let Ok((h, _)) = window(at) else { return true };
        if deaf(h) {
            return false;
        }
        // The window's own buttons belong to Windows, not to the program.
        let mut hit = 0usize;
        // SAFETY: a question with a time limit; the answer is one number.
        unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), LPARAM(place(at.0, at.1)), SMTO_ABORTIFHUNG, 120, Some(&mut hit)) };
        ![HTMINBUTTON, HTMAXBUTTON, HTCLOSE, HTSYSMENU, HTMENU, HTHELP].contains(&(hit as u32))
    }

    fn click(&mut self, at: (i32, i32)) -> Result<(), String> {
        let (h, l) = window(at)?;
        if deaf(h) {
            // Nothing else reached it: the real mouse for a blink, and back.
            return really(front()?, || real::tap(at));
        }
        post(h, WM_LBUTTONDOWN, 1, l)?;
        std::thread::sleep(Duration::from_millis(18));
        post(h, WM_LBUTTONUP, 0, l)
    }

    fn tap(&mut self, at: (i32, i32), how: Tap) -> Result<(), String> {
        let (h, l) = window(at)?;
        let all: &[(u32, usize)] = match how {
            Tap::Right => &[(WM_RBUTTONDOWN, 2), (WM_RBUTTONUP, 0)],
            Tap::Twice => &[(WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0), (WM_LBUTTONDBLCLK, 1), (WM_LBUTTONUP, 0)],
        };
        for (m, w) in all {
            post(h, *m, *w, l)?;
            std::thread::sleep(Duration::from_millis(18));
        }
        Ok(())
    }

    fn hears(&self, at: (i32, i32)) -> bool {
        window(at).is_ok_and(|w| !deaf(w.0))
    }

    /// What Windows itself carries from one place to another only follows the
    /// real mouse: borrowed for a moment and put back.
    fn borrow(&mut self, from: (i32, i32), to: (i32, i32), show: &mut dyn FnMut((i32, i32)), stop: &AtomicBool) -> Result<(), String> {
        let places: Vec<(i32, i32)> = std::iter::once(from).chain(way(from, to).into_iter().map(|p| (p.0.round() as i32, p.1.round() as i32))).collect();
        self.at = to;
        really(front()?, || real::carry(&places, show, stop))
    }

    fn drag(&mut self, line: &[(i32, i32)], show: &mut dyn FnMut((i32, i32)), stop: &AtomicBool) -> Result<(), String> {
        let places = along(line);
        let Some(first) = places.first().copied() else { return Ok(()) };
        let (h, l) = window(first)?;
        if deaf(h) {
            return really(front()?, || real::drag(&places, show, stop));
        }
        post(h, WM_MOUSEMOVE, 0, l)?;
        post(h, WM_LBUTTONDOWN, 1, l)?;
        let mut r = Ok(());
        let mut last = l;
        for p in &places[1..] {
            if stop.load(Ordering::SeqCst) {
                r = Err(STOPPED.into());
                break;
            }
            let mut c = POINT { x: p.0, y: p.1 };
            // SAFETY: a plain question about a window.
            let _ = unsafe { ScreenToClient(h, &mut c) };
            last = place(c.x, c.y);
            post(h, WM_MOUSEMOVE, 1, last)?;
            (self.at, _) = (*p, show(*p));
            std::thread::sleep(Duration::from_millis(6));
        }
        // Whatever happens, the button comes up again.
        post(h, WM_LBUTTONUP, 0, last)?;
        std::thread::sleep(Duration::from_millis(15));
        r
    }

    fn keys(&mut self, chord: &str) -> Result<(), String> {
        let (held, key) = keys::chord(chord)?;
        // Windows' own keys: they belong to no window.
        if held.contains(&VK_LWIN.0) || key == VK_LWIN.0 || key == VK_SNAPSHOT.0 || (0xAD..=0xB3).contains(&key) || (held.contains(&VK_MENU.0) && key == VK_TAB.0) {
            return real::keys(chord);
        }
        let (h, thread) = focus()?;
        if deaf(h) || deaf(front()?) {
            return really(front()?, || real::keys(chord));
        }
        // SAFETY: the state of the keys is shared with the window's thread
        // only for these messages and given back as it was. A window that
        // hangs is not joined.
        unsafe {
            if IsHungAppWindow(h).as_bool() {
                return Err("the program does not answer".into());
            }
            let me = GetCurrentThreadId();
            let shared = AttachThreadInput(me, thread, true).as_bool();
            let mut old = [0u8; 256];
            let _ = GetKeyboardState(&mut old);
            let mut new = old;
            for k in &held {
                new[*k as usize] = 0x80;
            }
            let _ = SetKeyboardState(&new);
            let scan = MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC) as isize;
            let mut l = 1 | scan << 16 | (keys::extended(key) as isize) << 24;
            let alt = held.contains(&VK_MENU.0);
            if alt {
                l |= 1 << 29;
            }
            let r = post(h, if alt { WM_SYSKEYDOWN } else { WM_KEYDOWN }, key as usize, l);
            std::thread::sleep(Duration::from_millis(60));
            let _ = post(h, if alt { WM_SYSKEYUP } else { WM_KEYUP }, key as usize, l | 0xC000_0000);
            std::thread::sleep(Duration::from_millis(30));
            let _ = SetKeyboardState(&old);
            if shared {
                let _ = AttachThreadInput(me, thread, false);
            }
            r
        }
    }

    fn text(&mut self, text: &str, stop: &AtomicBool) -> Result<(), String> {
        let (h, _) = focus()?;
        if deaf(h) || deaf(front()?) {
            return really(front()?, || real::text(text, stop));
        }
        // A person sees it being written; a long text does not take minutes.
        let at_once = (text.chars().count() / 220).clamp(1, 40);
        let moment = owner::now();
        for (i, u) in text.encode_utf16().enumerate() {
            if stop.load(Ordering::SeqCst) {
                return Err(STOPPED.into());
            }
            // Not in the middle of a letter that has two parts.
            if owner::since(moment) && !(0xDC00..0xE000).contains(&u) {
                return Err(YIELDS.into());
            }
            match u {
                // Enter alone would send it off.
                10 => self.keys("shift+enter")?,
                13 => {}
                u => post(h, WM_CHAR, u as usize, 1)?,
            }
            if i % at_once == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }

    fn wheel(&mut self, at: (i32, i32), by: i32) -> Result<(), String> {
        let (h, _) = window(at)?;
        // One notch moves a page by about 100 pixels.
        let n = (by.abs() / 100).clamp(1, 12);
        let one = if by.abs() < 100 { by * 120 / 100 } else { 120 * by.signum() };
        for i in 0..n {
            post(h, WM_MOUSEWHEEL, (one as i16 as u16 as usize) << 16, place(at.0, at.1))?;
            if i + 1 < n {
                std::thread::sleep(Duration::from_millis(16));
            }
        }
        Ok(())
    }
}
