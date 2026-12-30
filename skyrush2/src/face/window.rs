//! The windows of the face, the tray and the keys that belong to it. All of
//! it runs on the first thread of the program.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_SPACE};
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use super::paint::*;
use super::panel::{Hit, Panel, WIDE};
use super::speech::Speech;
use super::{Look, Mood, Spring};
use crate::eye::windows::bring;
use crate::settings::{self, Settings};
use crate::vault::Secret;
use crate::world::Rect;

/// What the owner does with the face.
#[derive(Debug, Clone, PartialEq)]
pub enum Touch {
    Typed(String),
    Answer(bool),
    /// The first start: may it see, hear and act?
    Allow(bool),
    Microphone(bool),
    /// The program was started a second time, or its icon was pressed.
    Called,
    /// The X of the speech bubble.
    Read,
    Settings(Box<Settings>),
    /// A key for this company, or none any more.
    Key(String, Option<Secret>),
    /// Try the company and the key.
    Check,
    Quit,
}

const CLASS: PCWSTR = w!("SkyRush2");
const TRAY: u32 = WM_APP + 1;
const CALLED: u32 = WM_APP + 2;
const SETTINGS: u32 = WM_APP + 3;
const KEY: i32 = 1;

thread_local! {
    static CAME: RefCell<Vec<(isize, u32, usize, isize)>> = const { RefCell::new(Vec::new()) };
}

extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CHAR | WM_KILLFOCUS | TRAY | CALLED | SETTINGS => {
            CAME.with_borrow_mut(|c| c.push((h.0 as isize, m, a.0, b.0)));
            LRESULT(0)
        }
        // Closed only from the menu.
        WM_CLOSE => LRESULT(0),
        // SAFETY: what is not handled goes to Windows as it came.
        _ => unsafe { DefWindowProcW(h, m, a, b) },
    }
}

/// Opens the settings of the program that runs; for trials.
pub fn settings() {
    // SAFETY: as in `call`.
    let _ = unsafe { FindWindowW(CLASS, None).and_then(|h| PostMessageW(Some(h), SETTINGS, WPARAM(0), LPARAM(0))) };
}

/// Wakes the program that runs already. False: there is none.
pub fn call() -> bool {
    // SAFETY: a look for a window and a message without pointers.
    unsafe { FindWindowW(CLASS, None).is_ok_and(|h| PostMessageW(Some(h), CALLED, WPARAM(0), LPARAM(0)).is_ok()) }
}

fn window(ex: WINDOW_EX_STYLE) -> Result<HWND> {
    // SAFETY: the class was registered; no pointer is handed over.
    unsafe { CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex, CLASS, w!("SkyRush 2"), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: writes a point.
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// The free part of the screen the owner looks at, and its scale.
pub fn screen() -> (Rect, f32) {
    // SAFETY: plain questions; the structure tells its size.
    unsafe {
        let f = GetForegroundWindow();
        let m = if f.is_invalid() { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) } else { MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST) };
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let r = i.rcWork;
        (Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top), x as f32 / 96.0)
    }
}

/// All of that screen, with the bar of Windows.
pub fn whole() -> Rect {
    // SAFETY: as above.
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (x, y) = screen().0.middle();
        let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut i);
        let r = i.rcMonitor;
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}

fn clipboard() -> Option<String> {
    // SAFETY: the clipboard's memory is read while it is locked.
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(13).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g).cast::<u16>();
            let t = (!p.is_null()).then(|| PCWSTR(p).to_string().unwrap_or_default());
            let _ = GlobalUnlock(g);
            t
        });
        let _ = CloseClipboard();
        text
    }
}

fn tray(h: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: TRAY, hIcon: icon, ..Default::default() };
    for (to, from) in n.szTip.iter_mut().zip("SkyRush 2".encode_utf16()) {
        *to = from;
    }
    n
}

/// Makes it a layered window that lets the mouse through, or not.
fn through(h: HWND, yes: bool) {
    // SAFETY: changes one bit of the window's style.
    unsafe {
        let s = GetWindowLongW(h, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as i32;
        let want = if yes { s | bit } else { s & !bit };
        if s != want {
            SetWindowLongW(h, GWL_EXSTYLE, want);
        }
    }
}

fn show(h: HWND, yes: bool, was: &mut bool) {
    if *was != yes {
        *was = yes;
        // SAFETY: plain calls for a window of this thread.
        unsafe {
            let _ = ShowWindow(h, if yes { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if yes {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

/// Called with every picture that is drawn; for trials.
pub type Seen = Box<dyn Fn(&str, &Canvas)>;

pub struct Face {
    pub look: Arc<Mutex<Look>>,
    pub born: Instant,
    /// Ask for permission first.
    pub ask: bool,
    pub seen: Option<Seen>,
}

/// The window of the settings.
struct Desk {
    h: HWND,
    open: bool,
    shown: bool,
    canvas: Option<Canvas>,
    panel: Panel,
    s: Settings,
    at: (i32, i32),
    scale: f32,
}

impl Desk {
    fn opens(&mut self) {
        let (r, scale) = screen();
        if !self.open {
            self.s = settings::now();
            self.panel = Panel { microphones: crate::ear::mic::all(), ..Default::default() };
            self.panel.look(&self.s);
            self.scale = scale;
            let high = Panel::high(&self.panel.lines(&self.s, "", false));
            self.at = (r.x + (r.w - ((WIDE + 2.0 * GLOW) * scale) as i32) / 2, r.y + ((r.h as f32 - (high + 90.0) * scale) / 2.0).max(0.0) as i32);
            self.open = true;
        }
    }

    fn pressed(&mut self, look: &Look, x: f32, y: f32) -> Vec<Touch> {
        let lines = self.panel.lines(&self.s, &look.note, look.bad);
        match Panel::hit(&lines, x / self.scale - GLOW, y / self.scale - GLOW) {
            Some(Hit::Close) => {
                self.open = false;
                self.panel.done(&mut self.s)
            }
            Some(Hit::Move) => {
                let mut r = RECT::default();
                // SAFETY: Windows moves this window with the mouse until the
                // button is let go; then its place is read.
                unsafe {
                    let _ = ReleaseCapture();
                    SendMessageW(self.h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                    if GetWindowRect(self.h, &mut r).is_ok() {
                        self.at = (r.left, r.top);
                    }
                }
                Vec::new()
            }
            Some(h) => self.panel.press(h, &mut self.s),
            None => Vec::new(),
        }
    }

    fn letter(&mut self, c: u32) -> Vec<Touch> {
        match c {
            27 if self.panel.writes.is_none() => self.open = false,
            27 => (self.panel.writes, self.panel.typed) = (None, String::new()),
            13 => return self.panel.done(&mut self.s),
            _ if self.panel.writes.is_none() => {}
            8 => drop(self.panel.typed.pop()),
            22 => self.panel.typed.push_str(clipboard().unwrap_or_default().trim()),
            c => self.panel.typed.extend(char::from_u32(c).filter(|c| !c.is_control())),
        }
        Vec::new()
    }

    fn draw(&mut self, p: &Painter, look: &Look, t: f32, seen: &dyn Fn(&str, &Canvas)) -> Result<()> {
        if self.open {
            let lines = self.panel.lines(&self.s, &look.note, look.bad);
            let size = (((WIDE + 2.0 * GLOW) * self.scale) as i32, ((Panel::high(&lines) + 2.0 * GLOW) * self.scale).ceil() as i32);
            if self.canvas.as_ref().is_none_or(|c| (c.w, c.h) != size) {
                self.canvas = Some(Canvas::new(size.0, size.1)?);
            }
            let c = self.canvas.as_ref().unwrap();
            let (x, y) = cursor();
            let over = (self.at.0..self.at.0 + size.0).contains(&x).then(|| (y - self.at.1) as f32 / self.scale - GLOW);
            p.panel(c, self.scale, &lines, self.panel.writes, over, t)?;
            lay(self.h, c, self.at.0, self.at.1, 1.0);
            seen("settings", c);
        }
        let fresh = self.open && !self.shown;
        show(self.h, self.open, &mut self.shown);
        if fresh {
            bring(self.h.0 as isize);
        }
        Ok(())
    }
}

struct Bar {
    h: HWND,
    shown: bool,
    canvas: Option<Canvas>,
    alpha: Spring,
    wide: Spring,
    high: Spring,
    /// Left and top of the capsule itself, on the screen, and its scale.
    at: (f32, f32, f32),
    /// At the upper edge, because the hand works at the lower one.
    above: bool,
    y: Spring,
}

impl Face {
    fn now(&self) -> u64 {
        self.born.elapsed().as_millis() as u64
    }

    fn draws(&self, what: &str, c: &Canvas) {
        if let Some(s) = &self.seen {
            s(what, c);
        }
    }

    /// Draws and listens until `tell` gives false.
    pub fn run(self, mut tell: impl FnMut(Option<Touch>) -> bool) -> Result<()> {
        let p = Painter::new()?;
        // SAFETY: window calls on their own thread; every handle that is made
        // here is given back at the end.
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            RegisterClassW(&class);
            let mut bar = Bar { h: window(WS_EX_NOACTIVATE)?, shown: false, canvas: None, alpha: Spring::new(0.0), wide: Spring::new(ROUND), high: Spring::new(HIGH), at: (0.0, 0.0, 1.0), above: false, y: Spring::new(0.0) };
            let (light, frame) = (window(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?, window(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?);
            let (mut light_on, mut frame_on) = (false, false);
            let mut speech = Speech::new(window(WS_EX_NOACTIVATE)?, window(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?);
            let mut desk = Desk { h: window(WINDOW_EX_STYLE(0))?, open: false, shown: false, canvas: None, panel: Panel::default(), s: Settings::default(), at: (0, 0), scale: 1.0 };
            let paper = window(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
            let mut paper_on = false;
            let mut drawn: Option<(Canvas, Rect, usize)> = None;
            let mut glow: Option<Canvas> = None;
            let mut trail: Vec<(i32, i32)> = Vec::new();
            let mut square: Option<Canvas> = None;
            let mut card = if self.ask { Some((window(WINDOW_EX_STYLE(0))?, false)) } else { None };

            let small = p.icon(32)?;
            let mask = CreateBitmap(32, 32, 1, 1, None);
            let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: small.picture(), ..Default::default() })?;
            let n = tray(bar.h, icon);
            let _ = Shell_NotifyIconW(NIM_ADD, &n);
            let _ = RegisterHotKey(None, KEY, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE.0 as u32);

            let (mut microphone, mut typing, mut home) = (true, false, 0isize);
            let mut last = Instant::now();
            let mut goes = true;
            while goes {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        goes = false;
                    }
                    if m.message == WM_HOTKEY {
                        CAME.with_borrow_mut(|c| c.push((0, WM_HOTKEY, 0, 0)));
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                for (h, m, a, b) in CAME.take() {
                    let (px, py) = ((b & 0xffff) as i16 as f32, ((b >> 16) & 0xffff) as i16 as f32);
                    let touch = match m {
                        // The card: only its two buttons do something.
                        WM_LBUTTONUP if card.is_some_and(|c| c.0.0 as isize == h) => {
                            let s = screen().1;
                            let on = |i| {
                                let (l, t, r, b) = card_button(i);
                                (l..r).contains(&(px / s)) && (t..b).contains(&(py / s))
                            };
                            let answer = if on(0) { Some(true) } else if on(1) { Some(false) } else { None };
                            if answer.is_some()
                                && let Some((c, _)) = card.take()
                            {
                                let _ = DestroyWindow(c);
                            }
                            answer.map(Touch::Allow)
                        }
                        _ if card.is_some() && m != TRAY => None,
                        SETTINGS => {
                            desk.opens();
                            None
                        }
                        WM_LBUTTONDOWN | WM_CHAR if h == desk.h.0 as isize => {
                            let l = self.look.lock().unwrap().clone();
                            let all = if m == WM_CHAR { desk.letter(a as u32) } else { desk.pressed(&l, px, py) };
                            for t in all {
                                goes &= tell(Some(t));
                            }
                            None
                        }
                        WM_LBUTTONDOWN if h == speech.h.0 as isize => speech.closes(px, py).then_some(Touch::Read),
                        WM_LBUTTONDOWN if h == bar.h.0 as isize => {
                            let l = self.look.lock().unwrap().clone();
                            let (x, w) = (px / bar.at.2 - GLOW, bar.wide.at);
                            if l.mood == Mood::Asking && !typing {
                                let from = w - (BUTTON * 2.0 + 16.0) - 4.0;
                                if x > from { Some(Touch::Answer(x < from + BUTTON + 3.0)) } else { None }
                            } else {
                                CAME.with_borrow_mut(|c| c.push((0, WM_HOTKEY, 0, 0)));
                                None
                            }
                        }
                        // Ctrl+Shift+Space, or a press on the capsule: write.
                        WM_HOTKEY if !typing => {
                            typing = true;
                            home = GetForegroundWindow().0 as isize;
                            let mut l = self.look.lock().unwrap();
                            l.written.clear();
                            drop(l);
                            show(bar.h, true, &mut bar.shown);
                            through(bar.h, false);
                            bring(bar.h.0 as isize);
                            None
                        }
                        WM_CHAR if typing => {
                            let mut l = self.look.lock().unwrap();
                            match a as u32 {
                                8 => drop(l.written.pop()),
                                22 => l.written.push_str(&clipboard().unwrap_or_default().replace(['\r', '\n'], " ")),
                                13 | 27 => {
                                    typing = false;
                                    let t = std::mem::take(&mut l.written);
                                    drop(l);
                                    if home != 0 && home != bar.h.0 as isize {
                                        bring(home);
                                    }
                                    if a == 13 && !t.trim().is_empty() {
                                        goes &= tell(Some(Touch::Typed(t)));
                                    }
                                }
                                c => l.written.extend(char::from_u32(c).filter(|c| !c.is_control())),
                            }
                            None
                        }
                        WM_KILLFOCUS if typing && h == bar.h.0 as isize => {
                            typing = false;
                            None
                        }
                        CALLED => Some(Touch::Called),
                        TRAY if b as u32 == WM_LBUTTONUP => Some(Touch::Called),
                        TRAY if b as u32 == WM_RBUTTONUP => {
                            let menu = CreatePopupMenu()?;
                            AppendMenuW(menu, MF_STRING, 1, w!("Write to Sky\tCtrl+Shift+Space"))?;
                            AppendMenuW(menu, if microphone { MF_CHECKED } else { MF_UNCHECKED }, 2, w!("Listen"))?;
                            AppendMenuW(menu, MF_STRING, 4, w!("Settings…"))?;
                            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                            AppendMenuW(menu, MF_STRING, 3, w!("Quit"))?;
                            let (x, y) = cursor();
                            let _ = SetForegroundWindow(bar.h);
                            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, x, y, None, bar.h, None).0;
                            let _ = DestroyMenu(menu);
                            match picked {
                                1 => {
                                    CAME.with_borrow_mut(|c| c.push((0, WM_HOTKEY, 0, 0)));
                                    None
                                }
                                2 => {
                                    microphone = !microphone;
                                    Some(Touch::Microphone(microphone))
                                }
                                3 => Some(Touch::Quit),
                                4 if card.is_none() => {
                                    desk.opens();
                                    None
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if let Some(t) = touch {
                        goes &= tell(Some(t));
                    }
                }
                goes &= tell(None);

                let (dt, now) = (last.elapsed().as_secs_f32().min(0.05), self.now());
                last = Instant::now();
                let t = now as f32 / 1000.0;
                let mut l = self.look.lock().unwrap().clone();
                if typing {
                    l.mood = Mood::Typing;
                    l.shown = true;
                }
                if let Some((h, on)) = &mut card {
                    let (r, s) = screen();
                    let c = Canvas::new(((CARD.0 + 2.0 * GLOW) * s) as i32, ((CARD.1 + 2.0 * GLOW) * s) as i32)?;
                    p.card(&c, s, t)?;
                    lay(*h, &c, r.x + (r.w - c.w) / 2, r.y + (r.h - c.h) / 2, 1.0);
                    self.draws("card", &c);
                    show(*h, true, on);
                    l.shown = false;
                }
                self.bar(&p, &mut bar, &l, dt, t, now)?;

                let see = |w: &str, c: &Canvas| self.draws(w, c);
                if l.panel {
                    self.look.lock().unwrap().panel = false;
                    desk.opens();
                }
                desk.draw(&p, &l, t, &see)?;
                let (talks, points) = if l.bubble.is_some() || speech.shown { speech.draw(&p, l.bubble.as_ref(), now, cursor(), screen().0, &see)? } else { (false, false) };
                show(speech.line, points, &mut speech.lined);
                show(speech.h, talks, &mut speech.shown);

                // What Sky draws over the screen; drawn anew only when a line grew.
                if let Some(i) = l.ink.as_ref().filter(|i| !i.at.empty() && !i.bare()) {
                    let s = screen().1;
                    let edge = (12.0 * s) as i32;
                    let at = Rect::new(i.at.x - edge, i.at.y - edge, i.at.w + 2 * edge, i.at.h + 2 * edge);
                    let points = i.much();
                    if drawn.as_ref().is_none_or(|d| d.1 != at) {
                        drawn = Some((Canvas::new(at.w, at.h)?, at, 0));
                    }
                    let left = i.until.saturating_sub(now);
                    if let Some(d) = &mut drawn
                        && (d.2 != points || left < 700 || !paper_on)
                    {
                        if d.2 != points {
                            d.2 = points;
                            p.ink(&d.0, s, (at.x, at.y), i)?;
                        }
                        lay(paper, &d.0, at.x, at.y, (left as f32 / 600.0).min(1.0));
                        self.draws("ink", &d.0);
                    }
                    show(paper, true, &mut paper_on);
                } else {
                    show(paper, false, &mut paper_on);
                    drawn = None;
                }

                // The light of the pointer and the frame.
                if let Some((x, y)) = l.at.filter(|_| l.hand) {
                    let (r, s) = screen();
                    trail.insert(0, (x, y));
                    trail.truncate(16);
                    let size = (220.0 * s) as i32;
                    if glow.as_ref().is_none_or(|g| g.w != size) {
                        glow = Some(Canvas::new(size, size)?);
                    }
                    let g = glow.as_ref().unwrap();
                    let way: Vec<(f32, f32)> = trail.iter().map(|p| ((p.0 - x) as f32 / s, (p.1 - y) as f32 / s)).collect();
                    let press = l.press.map(|p| now.saturating_sub(p.2) as f32 / 1000.0);
                    p.pointer(g, s, &way, press, t)?;
                    lay(light, g, x - size / 2, y - size / 2, 1.0);
                    self.draws("pointer", g);
                    let mut framed = false;
                    if let Some(a) = l.aim.filter(|a| a.w < r.w * 2 / 3 && a.h < r.h * 2 / 3 && !a.empty()) {
                        let room = 28.0;
                        let (w, h) = (a.w + (room * 2.0 * s) as i32, a.h + (room * 2.0 * s) as i32);
                        if square.as_ref().is_none_or(|q| q.w != w || q.h != h) {
                            square = Some(Canvas::new(w, h)?);
                        }
                        let q = square.as_ref().unwrap();
                        p.frame(q, s, a.w as f32 / s, a.h as f32 / s, room, now.saturating_sub(l.aimed) as f32 / 1000.0, press)?;
                        lay(frame, q, a.x - (room * s) as i32, a.y - (room * s) as i32, 1.0);
                        self.draws("frame", q);
                        framed = true;
                    }
                    show(frame, framed, &mut frame_on);
                    show(light, true, &mut light_on);
                } else {
                    show(light, false, &mut light_on);
                    show(frame, false, &mut frame_on);
                    trail.clear();
                }

                // Quick only while something moves; hidden it hardly wakes.
                let quick = l.hand || talks || matches!(l.mood, Mood::Thinking) || (bar.wide.at - p.wants(&l).0).abs() > 0.5 || (0.02..0.98).contains(&bar.alpha.at);
                let wait = if !bar.shown && !talks && !paper_on && !desk.open && card.is_none() { 60 } else if quick { 15 } else { 32 };
                let wait = Duration::from_millis(wait).saturating_sub(last.elapsed()).as_millis().max(1) as u32;
                MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
            }
            let _ = UnregisterHotKey(None, KEY);
            let _ = Shell_NotifyIconW(NIM_DELETE, &n);
            let _ = DestroyIcon(icon);
            let _ = DeleteObject(mask.into());
            for h in [bar.h, paper, light, frame, speech.h, speech.line, desk.h] {
                let _ = DestroyWindow(h);
            }
        }
        Ok(())
    }

    fn bar(&self, p: &Painter, b: &mut Bar, l: &Look, dt: f32, t: f32, now: u64) -> Result<()> {
        let alpha = b.alpha.to(if l.shown { 1.0 } else { 0.0 }, dt * 0.8).clamp(0.0, 1.0);
        if !l.shown && alpha < 0.02 {
            b.above = false;
            show(b.h, false, &mut b.shown);
            return Ok(());
        }
        let (want_w, want_h) = p.wants(l);
        if !b.shown {
            // It opens out of the round sky.
            (b.wide, b.high, b.y) = (Spring::new(ROUND), Spring::new(HIGH), Spring::new(0.0));
        }
        let size = (b.wide.to(want_w, dt), b.high.to(want_h, dt).max(HIGH));
        let (r, s) = screen();
        // The hand needs the place: to the other edge.
        if let Some(a) = l.aim {
            let mine = Rect::new(r.x + r.w / 2 - (WIDEST * s / 2.0) as i32, if b.above { r.y } else { r.y + r.h - (120.0 * s) as i32 }, (WIDEST * s) as i32, (120.0 * s) as i32);
            if a.x < mine.x + mine.w && mine.x < a.x + a.w && a.y < mine.y + mine.h && mine.y < a.y + a.h && a.h < r.h / 2 {
                b.above = !b.above;
            }
        }
        let up = b.y.to(if b.above { 1.0 } else { 0.0 }, dt);
        let low = r.y as f32 + r.h as f32 - (size.1 + 18.0) * s;
        let high = r.y as f32 + 18.0 * s;
        let y = low + (high - low) * up + (1.0 - alpha) * 26.0 * s;
        let x = r.x as f32 + (r.w as f32 - size.0 * s) / 2.0;
        let (w, h) = (((WIDEST + 2.0 * GLOW) * s) as i32, ((size.1 + 2.0 * GLOW) * s).ceil() as i32);
        if b.canvas.as_ref().is_none_or(|c| c.w != w || c.h != h) {
            b.canvas = Some(Canvas::new(w, h)?);
        }
        let c = b.canvas.as_ref().unwrap();
        p.bar(c, s, l, size, t, now)?;
        lay(b.h, c, (x - GLOW * s) as i32, (y - GLOW * s) as i32, alpha);
        self.draws("bar", c);
        b.at = (x, y, s);
        // While the hand works nothing of ours stands in its way.
        through(b.h, matches!(l.mood, Mood::Thinking | Mood::Doing | Mood::Waiting));
        show(b.h, true, &mut b.shown);
        Ok(())
    }
}
