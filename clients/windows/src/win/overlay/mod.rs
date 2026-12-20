//! The overlay's windows and its message loop (main thread): the bar at the
//! top of the screen, the words it writes large on the screen, what it draws
//! there, the box for its questions, its pointer and the bar's text field. The
//! session runs on one thread (`worker`), the microphone on another (`mic`), and both send [`ToUi`] events here. What to show is decided in
//! `overlay::view`.

mod apps;
mod draw;
mod marks;
mod mic;
mod panel;
mod worker;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteObject, FW_NORMAL, HBRUSH, HDC,
    SetBkColor, SetTextColor,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_F, VK_J, VK_K, VK_RETURN, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use skyrush_client_core::draw::{Draw, Shape};

use self::draw::{ACCENT, BAD, Canvas, FAINT, GOOD, HEARING, INK, ON_ACCENT, PAPER, Painter, Rgba, Text, WARN};
use self::panel::{Change, Panel};
use crate::keys::EXTRA_INFO;
use crate::overlay::place;
use crate::overlay::settings::{self, Settings};
use crate::overlay::sketch::Sketch;
use crate::overlay::view::{self, Mark, Mic, Phase, Rect, View};
use crate::overlay::words::{self, Lang, Sort, is_rtl};
use crate::overlay::{ToUi, ToWorker, figures};
use crate::win::{self, hands};

/// A practice run touches nothing, so it may stand beside the real one: it is
/// a program of its own to Windows.
static PRACTICE: AtomicBool = AtomicBool::new(false);

fn class() -> PCWSTR {
    if PRACTICE.load(Ordering::Relaxed) {
        w!("SkyRushPractice")
    } else {
        w!("SkyRushOverlay")
    }
}
const WM_WAKE: u32 = WM_APP;
const WM_TRAY: u32 = WM_APP + 1;
const WM_SUMMON: u32 = WM_APP + 2;
const HOTKEY_TALK: i32 = 1;
const HOTKEY_TYPE: i32 = 2;
const ITEM_TALK: usize = 11;
const ITEM_TYPE: usize = 12;
const ITEM_STOP: usize = 13;
const ITEM_QUIT: usize = 14;
const ITEM_SETTINGS: usize = 15;
/// Marks a window of ours that takes the keyboard when clicked, unlike the bar.
pub(super) const TAKES_FOCUS: isize = 1;
/// The colours behind the text fields: `PAPER` and the panel's `FIELD`.
const EDIT_PAPER: [u32; 2] = [0x0029_100B, 0x0040_2117];
/// The pointer's canvas (its rings, and what it does now on either side) and
/// the tip inside it, before scaling.
const AGENT: (f32, f32) = (560.0, 130.0);
const TIP: (f32, f32) = (280.0, 52.0);
/// The agent's pointer is larger than the system's, so both are told apart.
const POINTER: f32 = 1.35;
/// The bar, before scaling: its height, its width when nothing goes on, and
/// the least and most it opens to for its line of text.
const BAR_H: f32 = 32.0;
const BAR_SMALL: f32 = 66.0;
const BAR_OPEN: (f32, f32) = (190.0, 400.0);
/// The room around it for its shadow, and how far below the screen's edge it
/// sits until the user drags it elsewhere.
const BAR_MARGIN: f32 = 8.0;
const BAR_DOWN: f64 = 4.0;
/// Where its line of text begins.
const BAR_TEXT: f32 = 36.0;
/// The round buttons at its right end.
const BUTTON: f32 = 26.0;
/// The bar opens when the user's pointer rests on it this long, so a quick
/// click on the small bar still meets the microphone.
const HOVER: f64 = 0.35;
/// The agent's pointer stays where it worked. After this long without work it
/// is fainter, and it steps aside for the user's pointer.
const LINGER: f64 = 6.0;
const RESTING: f64 = 0.6;
/// While it thinks it drifts this far around its place, so that it is seen.
const DRIFT: (f64, f64) = (15.0, 9.0);
/// A click on the box counts only this long after the question appeared, so
/// a click meant for something else does not answer it.
const ASK_GUARD: f64 = 0.35;

static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();

/// A line for `--log FILE` (off by default: it can hold what is on screen).
pub(super) fn log(line: impl FnOnce() -> String) {
    use std::io::Write;
    if let Some(Some(file)) = LOG.get()
        && let Ok(mut f) = file.lock()
    {
        static START: OnceLock<Instant> = OnceLock::new();
        let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
        let _ = writeln!(f, "{t:8.2} {}", line());
    }
}

/// Sends events to the window and wakes its message loop.
#[derive(Clone)]
pub(super) struct Ui {
    tx: Sender<ToUi>,
    thread: u32,
    pub scale: f64,
    /// Where the agent's pointer is now, as f32 bits.
    pub tip: Arc<(AtomicU32, AtomicU32)>,
    /// The bar's window.
    bar: isize,
}

impl Ui {
    pub fn send(&self, e: ToUi) {
        if !matches!(e, ToUi::Level(_)) {
            log(|| format!("ui: {e:?}"));
        }
        let _ = self.tx.send(e);
        // SAFETY: a message to our own thread; it fails harmlessly at exit.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_WAKE, WPARAM(0), LPARAM(0));
        }
    }

    /// The bar lies over this point.
    pub fn bar_covers(&self, (x, y): (f64, f64)) -> bool {
        let mut r = RECT::default();
        // SAFETY: a valid out pointer; our own window.
        let ok = unsafe { GetWindowRect(win::probe::hwnd(self.bar), &mut r) }.is_ok();
        ok && (r.left as f64..r.right as f64).contains(&x) && (r.top as f64..r.bottom as f64).contains(&y)
    }

    /// The agent does not see the bar (it is not in its pictures), so its
    /// clicks go to what is under it.
    pub fn let_clicks_through(&self, on: bool) {
        click_through(win::probe::hwnd(self.bar), on);
    }
}

fn click_through(h: HWND, on: bool) {
    // SAFETY: the extended style of our own window.
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let through = WS_EX_TRANSPARENT.0 as isize;
        SetWindowLongPtrW(h, GWL_EXSTYLE, if on { ex | through } else { ex & !through });
    }
}

/// What the window procedure saw; handled in the loop, outside of it.
enum Seen {
    Click {
        on: isize,
        x: i32,
        y: i32,
        agent: bool,
    },
    /// The button went up after a click on the bar, or was lost.
    Up,
    /// The user's pointer moves over the bar (true) or left it.
    Over(bool),
    /// The text field lost the keyboard.
    FieldLeft,
    Talk,
    /// The program was started again: it should listen.
    Summon,
    Type,
    Menu,
    Settings,
    Quit,
}

thread_local! {
    static SEEN: RefCell<VecDeque<Seen>> = const { RefCell::new(VecDeque::new()) };
    /// Behind a text field: on the bar, and in the settings.
    static EDIT_BRUSH: RefCell<[HBRUSH; 2]> = const { RefCell::new([HBRUSH(std::ptr::null_mut()); 2]) };
}

fn seen(s: Seen) {
    SEEN.with(|q| q.borrow_mut().push_back(s));
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => seen(if wp.0 as i32 == HOTKEY_TALK {
            Seen::Talk
        } else {
            Seen::Type
        }),
        WM_SUMMON => seen(Seen::Summon),
        WM_TRAY => match lp.0 as u32 {
            WM_LBUTTONUP => seen(Seen::Settings),
            WM_RBUTTONUP | WM_CONTEXTMENU => seen(Seen::Menu),
            _ => {}
        },
        WM_LBUTTONDOWN => {
            // SAFETY: the extra info of the message being handled. The
            // agent's own clicks carry its tag and never answer a question.
            let agent = unsafe { GetMessageExtraInfo() }.0 as usize == EXTRA_INFO;
            seen(Seen::Click {
                on: h.0 as isize,
                x: (lp.0 & 0xFFFF) as i16 as i32,
                y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32,
                agent,
            });
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => seen(Seen::Up),
        WM_MOUSEMOVE => {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            // SAFETY: a sized, initialized struct for our own window.
            let _ = unsafe { TrackMouseEvent(&mut leave) };
            seen(Seen::Over(true));
        }
        0x02A3 => seen(Seen::Over(false)), // WM_MOUSELEAVE
        WM_RBUTTONUP => seen(Seen::Menu),
        WM_ACTIVATE if wp.0 & 0xFFFF == WA_INACTIVE as usize => seen(Seen::FieldLeft),
        WM_MOUSEACTIVATE => {
            // SAFETY: a plain read of our own window.
            let takes = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) } == TAKES_FOCUS;
            return LRESULT(if takes { MA_ACTIVATE } else { MA_NOACTIVATE } as isize);
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wp.0 as *mut _);
            // SAFETY: the DC is valid while the message is handled.
            let which = unsafe {
                let which = (GetWindowLongPtrW(h, GWLP_USERDATA) == TAKES_FOCUS) as usize;
                SetTextColor(dc, COLORREF(0x00FA_F8F8));
                SetBkColor(dc, COLORREF(EDIT_PAPER[which]));
                which
            };
            return LRESULT(EDIT_BRUSH.with(|b| b.borrow()[which].0 as isize));
        }
        WM_CLOSE | WM_ENDSESSION => seen(Seen::Quit),
        _ => {
            // SAFETY: the default handling of a message for our own window.
            return unsafe { DefWindowProcW(h, msg, wp, lp) };
        }
    }
    LRESULT(0)
}

struct Args {
    practice: bool,
    /// Let screenshots see the overlay (for checking how it looks).
    in_screenshots: bool,
    wavs: Vec<PathBuf>,
    gap: f64,
    texts: Vec<String>,
    port: u16,
    log: Option<PathBuf>,
}

pub const USAGE: &str = "SkyRush [--practice] [--text REQUEST] [--port N] [--log FILE]\n\
    \x20 --practice        show every step, click and type nothing\n\
    \x20 --text REQUEST    start with this request (repeatable: they run one after another)\n\
    \x20 --port N          where the brain listens on this computer (default 8765)\n\
    \x20 --log FILE        write what happens to FILE (it can hold what is on screen)\n\
    \x20 --wav FILE        hear this recording instead of the microphone (repeatable)\n\
    \x20 --gap SECONDS     the silence between two recordings (default 2)\n\
    \x20 --in-screenshots  let screenshots see the pointer and the box";

fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        practice: false,
        in_screenshots: false,
        wavs: Vec::new(),
        gap: 2.0,
        texts: Vec::new(),
        port: 8765,
        log: None,
    };
    let mut args = args;
    while let Some(name) = args.next() {
        let mut value = || args.next().ok_or(format!("{name} needs a value\n{USAGE}"));
        match name.as_str() {
            "--practice" => a.practice = true,
            "--in-screenshots" => a.in_screenshots = true,
            "--wav" => a.wavs.push(value()?.into()),
            "--text" => a.texts.push(value()?),
            "--gap" => a.gap = value()?.parse().map_err(|_| "bad --gap")?,
            "--port" => a.port = value()?.parse().map_err(|_| "bad --port")?,
            "--log" => a.log = Some(value()?.into()),
            _ => return Err(format!("unknown option {name}\n{USAGE}")),
        }
    }
    Ok(a)
}

fn message(text: &str) {
    // SAFETY: a plain message box.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("SkyRush"), MB_OK | MB_ICONINFORMATION);
    }
}

pub fn main() -> i32 {
    let args = match parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            message(&e);
            return 2;
        }
    };
    PRACTICE.store(args.practice, Ordering::Relaxed);
    // SAFETY: a named mutex held until the process ends; posting to a window
    // of the same program.
    unsafe {
        let name = if args.practice {
            w!("Local\\SkyRushPractice")
        } else {
            w!("Local\\SkyRushOverlay")
        };
        let _ = CreateMutexW(None, true, name);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Already here: starting it again means "listen".
            if let Ok(h) = FindWindowW(class(), w!("SkyRush agent")) {
                let _ = PostMessageW(Some(h), WM_SUMMON, WPARAM(0), LPARAM(0));
            }
            return 0;
        }
    }
    let file = args.log.as_ref().and_then(|p| std::fs::File::create(p).ok());
    let _ = LOG.set(file.map(Mutex::new));
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            log(|| e.clone());
            message(&e);
            1
        }
    }
}

struct Anim {
    from: (f64, f64),
    to: (f64, f64),
    start: f64,
    ms: f64,
}

struct Grab {
    cursor: (i32, i32),
    mid: (f64, f64),
    at: (f64, f64),
    moved: bool,
}

struct Window {
    painter: Painter,
    scale: f32,
    work: Rect,
    start: Instant,
    ui: Ui,
    tx: Sender<ToWorker>,
    view: View,
    /// The bar, always there, and what it showed last.
    bar: HWND,
    bar_canvas: Canvas,
    bar_at: Rect,
    /// Its middle and top on the screen, where the user put it.
    bar_mid: (f64, f64),
    /// Its width now and the one it goes to, before scaling.
    bar_w: f32,
    bar_to: f32,
    bar_shown: Option<(String, Mark, Mic, bool, bool, i32)>,
    /// Since when the user's pointer is on it.
    hover: Option<f64>,
    /// The button is down on it: where the cursor and the bar were, where on
    /// the bar the click was, and whether it moved since.
    grab: Option<Grab>,
    panel: Panel,
    settings: Settings,
    settings_file: Option<PathBuf>,
    topmost_at: f64,
    /// The agent's pointer, and the canvas it is drawn on.
    agent: HWND,
    agent_canvas: Canvas,
    tip: (f64, f64),
    travel: Option<Anim>,
    /// How much of the pointer shows, and how much it should.
    agent_alpha: f64,
    agent_want: f64,
    /// Where, how clearly and with which text it was drawn last, at rest.
    agent_shown: Option<(i32, i32, i32)>,
    /// When it last had something to do, and when it came to its place.
    worked_at: f64,
    settled_at: f64,
    pressed: f64,
    /// When the current request was taken up.
    task_at: f64,
    /// The box.
    card: HWND,
    card_canvas: Option<Canvas>,
    alpha: f64,
    /// Where the words stand and for which words the place was chosen.
    card_at: Option<((f64, f64), String)>,
    /// The box must be laid out again.
    stale: bool,
    /// What lies behind the words is bright: they stand on black then, else on white.
    bright: bool,
    /// What the agent drew, and the window over the whole screen it is in.
    sketch: Sketch,
    sheet: HWND,
    sheet_canvas: Option<Canvas>,
    asked_at: f64,
    /// The yes and no buttons inside the box.
    buttons: Option<(Rect, Rect)>,
    clickable: bool,
    /// The keyboard box and its field.
    keyboard: HWND,
    field: HWND,
    typing: bool,
    /// Closes the open microphone.
    mic_off: Option<Arc<AtomicBool>>,
    wavs: Vec<PathBuf>,
    gap: f64,
    texts: Vec<String>,
    ready: bool,
    broken: bool,
}

fn make(ex: WINDOW_EX_STYLE, title: PCWSTR, w: i32, h: i32) -> Result<HWND, String> {
    // SAFETY: a window of our own registered class.
    unsafe {
        let module = GetModuleHandleW(None).map_err(draw::err("module"))?;
        CreateWindowExW(
            ex,
            class(),
            title,
            WS_POPUP,
            0,
            0,
            w,
            h,
            None,
            None,
            Some(module.into()),
            None,
        )
    }
    .map_err(draw::err("window"))
}

fn work_area() -> Rect {
    let mut r = RECT::default();
    // SAFETY: a valid out pointer for this query.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_err() || r.right <= r.left {
        // SAFETY: plain reads.
        (r.right, r.bottom) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    }
    Rect {
        x: r.left as f64,
        y: r.top as f64,
        w: (r.right - r.left) as f64,
        h: (r.bottom - r.top) as f64,
    }
}

fn run(args: Args) -> Result<(), String> {
    win::init()?;
    // SAFETY: plain reads; the class outlives every window of this process.
    let scale = unsafe {
        let module = GetModuleHandleW(None).map_err(draw::err("module"))?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: class(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err("overlay: cannot register the window class".into());
        }
        EDIT_BRUSH.with(|b| *b.borrow_mut() = EDIT_PAPER.map(|c| CreateSolidBrush(COLORREF(c))));
        GetDpiForSystem() as f32 / 96.0
    };
    let overlay = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let agent = make(overlay, w!("SkyRush agent"), 1, 1)?;
    let card = make(overlay, w!("SkyRush box"), 1, 1)?;
    let sheet = make(overlay, w!("SkyRush drawing"), 1, 1)?;
    let bar = make(overlay & !WS_EX_TRANSPARENT, w!("SkyRush bar"), 1, 1)?;
    if !args.in_screenshots {
        // What the agent draws is not part of the screen it works on.
        // SAFETY: our own windows. It fails only on old Windows versions.
        unsafe {
            for h in [agent, card, bar, sheet] {
                let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
            }
        }
    }
    let painter = Painter::new(scale)?;
    let work = work_area();
    let settings_file = settings::path();
    let chosen = settings::load(&settings_file);
    let bar_mid = bar_middle(work, scale, chosen.bar);
    let bar_at = bar_place(work, scale, bar_mid, BAR_SMALL);
    // Where it waits for its first task: in sight, beside the middle.
    let tip = (work.x + work.w * 0.62, work.y + work.h * 0.42);
    let panel = Panel::new(scale, args.in_screenshots)?;
    let (ui_tx, ui_rx) = channel();
    let (tx, rx) = channel();
    let ui = Ui {
        tx: ui_tx,
        // SAFETY: a plain read.
        thread: unsafe { GetCurrentThreadId() },
        scale: scale as f64,
        tip: Arc::new((
            AtomicU32::new((tip.0 as f32).to_bits()),
            AtomicU32::new((tip.1 as f32).to_bits()),
        )),
        bar: bar.0 as isize,
    };
    // English first; a request in Arabic turns the bar and the box Arabic.
    let lang = if chosen.arabic { Lang::Ar } else { Lang::En };
    let flag = Arc::new(AtomicBool::new(lang == Lang::Ar));
    let mut w = Window {
        agent_canvas: Canvas::new((AGENT.0 * scale).ceil() as i32, (AGENT.1 * scale).ceil() as i32)?,
        bar,
        bar_canvas: bar_canvas(scale)?,
        bar_at,
        bar_mid,
        bar_w: BAR_SMALL,
        bar_to: BAR_SMALL,
        bar_shown: None,
        hover: None,
        grab: None,
        panel,
        settings: chosen,
        settings_file,
        topmost_at: 0.0,
        painter,
        scale,
        work,
        start: Instant::now(),
        ui: ui.clone(),
        tx,
        view: View::new(lang),
        agent,
        tip,
        travel: None,
        agent_alpha: 0.0,
        agent_want: 0.0,
        agent_shown: None,
        worked_at: 0.0,
        settled_at: 0.0,
        pressed: -1.0,
        task_at: 0.0,
        card,
        card_canvas: None,
        alpha: 0.0,
        card_at: None,
        stale: true,
        bright: true,
        sketch: Sketch::default(),
        sheet,
        sheet_canvas: None,
        asked_at: 0.0,
        buttons: None,
        clickable: false,
        keyboard: HWND::default(),
        field: HWND::default(),
        typing: false,
        mic_off: None,
        wavs: args.wavs,
        gap: args.gap,
        texts: args.texts,
        ready: false,
        broken: false,
    };
    w.make_keyboard(args.in_screenshots)?;
    let tray = w.add_tray()?;
    // The first of these keys that no other program holds (the Claude app, for
    // one, takes Ctrl+Alt+Space). The box and the menu name the one in use.
    // SAFETY: hotkeys of our own window, released when it goes.
    let talk = unsafe {
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let _ = RegisterHotKey(Some(agent), HOTKEY_TYPE, mods, VK_K.0 as u32);
        [(VK_F, "Ctrl+Alt+F"), (VK_SPACE, "Ctrl+Alt+Space"), (VK_J, "Ctrl+Alt+J")]
            .into_iter()
            .find(|(vk, _)| RegisterHotKey(Some(agent), HOTKEY_TALK, mods, vk.0 as u32).is_ok())
    };
    words::set_talk_key(talk.map_or("", |(_, name)| name));
    log(|| format!("talk key: {talk:?}"));
    // SAFETY: our own windows, shown without taking the focus.
    unsafe {
        let _ = ShowWindow(sheet, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(agent, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(card, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(bar, SW_SHOWNOACTIVATE);
    }
    let options = worker::Options {
        practice: args.practice,
        addr: ([127, 0, 0, 1], args.port).into(),
    };
    let worker_ui = ui.clone();
    let worker = std::thread::Builder::new()
        .name("skyrush-session".into())
        .spawn(move || {
            let ui = worker_ui.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                worker::run(rx, worker_ui, flag, options)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(e)) => ui.send(ToUi::Broken(e)),
                Err(_) => ui.send(ToUi::Broken("internal error in the session".into())),
            }
        })
        .map_err(|e| format!("overlay: {e}"))?;
    let mut started = false;
    let mut msg = MSG::default();
    'main: loop {
        // SAFETY: the usual message loop of this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                if msg.message == WM_KEYDOWN && w.key_down(msg.hwnd, msg.wParam.0 as u16) {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Some(s) = SEEN.with(|q| q.borrow_mut().pop_front()) {
            if !w.seen(s) {
                break 'main;
            }
        }
        while let Ok(e) = ui_rx.try_recv() {
            w.event(e);
            if w.ready && !std::mem::replace(&mut started, true) {
                w.begin();
            }
        }
        w.tick()?;
        let wait = w.next_tick();
        // SAFETY: waits for input or a posted message.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    let _ = w.tx.send(ToWorker::Quit);
    w.close_mic();
    // SAFETY: the icon added above.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray);
        let _ = ShowWindow(sheet, SW_HIDE);
        let _ = ShowWindow(agent, SW_HIDE);
        let _ = ShowWindow(card, SW_HIDE);
        let _ = ShowWindow(bar, SW_HIDE);
    }
    // The session lets go of every key and stops its brain as it ends.
    let until = Instant::now() + Duration::from_secs(6);
    while !worker.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn bar_canvas(scale: f32) -> Result<Canvas, String> {
    let side = |v: f32| ((v + 2.0 * BAR_MARGIN) * scale).ceil() as i32;
    Canvas::new(side(BAR_OPEN.1), side(BAR_H))
}

/// The bar's middle and top: where the user put it, else the top's middle.
fn bar_middle(work: Rect, scale: f32, put: Option<(f64, f64)>) -> (f64, f64) {
    match put {
        Some((x, y)) => (work.x + x.clamp(0.0, 1.0) * work.w, work.y + y.clamp(0.0, 1.0) * work.h),
        None => (work.x + work.w / 2.0, work.y + BAR_DOWN * scale as f64),
    }
}

/// The bar's visible part on the screen, all of it inside.
fn bar_place(work: Rect, scale: f32, mid: (f64, f64), wide: f32) -> Rect {
    let (w, h) = ((wide * scale) as f64, (BAR_H * scale) as f64);
    let edge = 2.0 * scale as f64;
    let within = |v: f64, low: f64, high: f64| v.max(low).min(high.max(low)).round();
    Rect {
        x: within(mid.0 - w / 2.0, work.x + edge, work.x + work.w - w - edge),
        y: within(mid.1, work.y, work.y + work.h - h - edge),
        w,
        h,
    }
}

/// A text field of Windows in a small window of its own: (window, field).
fn make_field(scale: f32, w: i32, h: i32, style: i32) -> Result<(HWND, HWND), String> {
    let window = make(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("SkyRush field"), w, h)?;
    // SAFETY: a child control of our own window, with a font that lives as
    // long as the process.
    let field = unsafe {
        let module = GetModuleHandleW(None).map_err(draw::err("module"))?;
        let field = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | style) as u32),
            0,
            0,
            w,
            h,
            Some(window),
            None,
            Some(module.into()),
            None,
        )
        .map_err(draw::err("text field"))?;
        let font = CreateFontW(
            -(14.5 * scale) as i32,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            Default::default(),
            Default::default(),
            Default::default(),
            DEFAULT_PITCH.0 as u32,
            w!("Segoe UI"),
        );
        SendMessageW(field, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        SendMessageW(field, 0x00C5, Some(WPARAM(2000)), None); // EM_LIMITTEXT
        field
    };
    Ok((window, field))
}

impl Window {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    // ------------------------------------------------------------- events
    /// False: quit.
    fn seen(&mut self, s: Seen) -> bool {
        match s {
            Seen::Talk => self.toggle_mic(),
            Seen::Summon => self.open_mic(),
            Seen::Type => self.open_keyboard(),
            Seen::FieldLeft => self.close_keyboard(),
            Seen::Click { on, x, y, agent } => self.click(on, x as f64, y as f64, agent),
            Seen::Up => self.let_go(),
            Seen::Over(true) if self.grab.is_some() => self.drag(),
            Seen::Over(true) => {
                let now = self.now();
                self.hover.get_or_insert(now);
            }
            Seen::Over(false) => self.hover = None,
            Seen::Settings => self.open_settings(),
            Seen::Menu => return self.menu(),
            Seen::Quit => return false,
        }
        true
    }

    fn event(&mut self, e: ToUi) {
        let now = self.now();
        match &e {
            ToUi::Glide { x, y, ms } => {
                self.travel = Some(Anim {
                    from: self.drifted(now),
                    to: (*x, *y),
                    start: now,
                    ms: *ms as f64,
                });
                // The work goes on elsewhere: older drawings are in the way.
                self.sketch.clear_before(self.task_at);
            }
            ToUi::Press => {
                self.pressed = now;
                self.sketch.clear_before(self.task_at);
            }
            ToUi::Draw(d) => self.sketch_on(d, now),
            ToUi::Task(_) => {
                self.task_at = now;
                // It comes to where the user is.
                if let Some(to) = hands::caret() {
                    self.fly(to);
                }
            }
            ToUi::Stopped(_) => self.sketch.clear(),
            ToUi::Ready => self.ready = true,
            ToUi::Broken(_) => {
                self.broken = true;
                self.close_mic();
            }
            ToUi::Starting => {
                self.broken = false;
                self.sketch.clear();
            }
            ToUi::Mute => self.close_mic(),
            ToUi::Ask { .. } | ToUi::Consent { .. } => self.asked_at = now,
            _ => {}
        }
        self.view.on(&e, now);
        if !matches!(
            e,
            ToUi::Level(_) | ToUi::Talking(_) | ToUi::Overheard(_) | ToUi::Glide { .. } | ToUi::Press | ToUi::Draw(_)
        ) {
            self.stale = true;
        }
    }

    /// A drawing gets its lines, and a place when it came without one.
    fn sketch_on(&mut self, d: &Draw, now: f64) {
        let mut d = d.clone();
        let mut lines = Vec::new();
        if let Draw::Mark(m) = &mut d {
            if let Shape::Figure { w, .. } = m.shape
                && w <= 0.0
            {
                let area = self.room(0.42);
                m.shape = Shape::Figure {
                    x: area.x,
                    y: area.y,
                    w: area.w,
                    h: area.h,
                };
            }
            lines = match &m.shape {
                Shape::Figure { x, y, w, h } if figures::plain(&m.text).is_none() => {
                    let place = Rect {
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                    };
                    self.painter.symbol_lines(&m.text, place)
                }
                shape => figures::strokes(shape, &m.text, m.straight, self.scale as f64),
            };
            if let Shape::Words { at } | Shape::Step { at, .. } = m.shape {
                self.fly(at);
            }
        }
        self.sketch.on(&d, lines, now);
    }

    /// A free square for a picture, `share` of the screen's height.
    fn room(&self, share: f64) -> Rect {
        let (w, side) = (self.work, self.work.h * share);
        let middle = (w.x + w.w / 2.0, w.y + w.h / 2.0);
        let mut avoid = self.sketch.covers();
        avoid.push(self.bar_at);
        let at = draw::look(w).map_or((middle.0 - side / 2.0, middle.1 - side / 2.0), |l| {
            place::fit(&l, w, (side, side), middle, &avoid).0
        });
        Rect {
            x: at.0,
            y: at.1,
            w: side,
            h: side,
        }
    }

    /// The brain is there: take what the command line gave, and listen.
    fn begin(&mut self) {
        for text in std::mem::take(&mut self.texts) {
            let _ = self.tx.send(ToWorker::Text(text));
        }
        if self.settings.mic_at_start {
            self.open_mic();
        }
    }

    fn toggle_mic(&mut self) {
        if self.mic_off.is_some() {
            self.close_mic();
        } else {
            self.open_mic();
        }
    }

    fn close_mic(&mut self) {
        if let Some(off) = self.mic_off.take() {
            off.store(true, Ordering::SeqCst);
        }
        self.view.set_mic(Mic::Off);
    }

    /// Listen until the user closes it: sentence after sentence, also while
    /// the agent works.
    fn open_mic(&mut self) {
        if !self.ready || self.broken || self.mic_off.is_some() {
            return;
        }
        let off = Arc::new(AtomicBool::new(false));
        self.mic_off = Some(off.clone());
        self.view.set_mic(Mic::On);
        let (ui, tx, gap) = (self.ui.clone(), self.tx.clone(), self.gap);
        let wavs = std::mem::take(&mut self.wavs);
        std::thread::spawn(move || {
            let (mut talking, mut loud) = (false, false);
            let tell = |h: mic::Heard| match h {
                mic::Heard::Level(l) => {
                    // A quiet room is told once, not twenty times a second.
                    let now = l > 0.12;
                    if std::mem::replace(&mut loud, now) || now {
                        ui.send(ToUi::Level(if now { l } else { 0.0 }));
                    }
                }
                mic::Heard::Speech(pcm) => {
                    if !std::mem::replace(&mut talking, true) {
                        ui.send(ToUi::Talking(true));
                    }
                    let _ = tx.send(ToWorker::Speech(pcm));
                }
                mic::Heard::End => {
                    talking = false;
                    ui.send(ToUi::Talking(false));
                    let _ = tx.send(ToWorker::SpeechEnd);
                }
                mic::Heard::Usable => ui.send(ToUi::Mic(true)),
                mic::Heard::Unusable => ui.send(ToUi::Mic(false)),
            };
            if wavs.is_empty() {
                mic::listen(&off, tell);
            } else if let Err(e) = mic::replay(&wavs, gap, &off, tell) {
                log(|| e);
            }
        });
    }

    fn stop(&mut self) {
        win::monitor::halt(); // a step that runs now ends here, not after it
        let _ = self.tx.send(ToWorker::Stop);
    }

    /// The bar's round buttons, on the screen: the microphone, and left of it
    /// the stop button while something runs, else the settings.
    fn round_button(&self, i: usize) -> (f64, f64) {
        let s = self.scale as f64;
        let in_from = 4.0 + BUTTON as f64 / 2.0 + i as f64 * (BUTTON as f64 + 3.0);
        (
            self.bar_at.x + self.bar_at.w - in_from * s,
            self.bar_at.y + self.bar_at.h / 2.0,
        )
    }

    /// The bar shows its text and buttons, not only the microphone.
    fn opened(&self) -> bool {
        self.bar_w > BAR_SMALL + 40.0
    }

    fn click(&mut self, on: isize, x: f64, y: f64, agent: bool) {
        if agent {
            return;
        }
        if on == self.panel.hwnd.0 as isize {
            let change = self.panel.click(x, y, &mut self.settings, self.view.lang);
            return self.changed(change);
        }
        if on == self.bar.0 as isize {
            let mut p = POINT::default();
            // SAFETY: a valid out pointer; the capture is given back in `let_go`.
            unsafe {
                let _ = GetCursorPos(&mut p);
                SetCapture(self.bar);
            }
            self.grab = Some(Grab {
                cursor: (p.x, p.y),
                mid: (self.bar_at.x + self.bar_at.w / 2.0, self.bar_at.y),
                at: (p.x as f64, p.y as f64),
                moved: false,
            });
            return;
        }
        let Some((yes, no)) = self.buttons else { return };
        if on != self.card.0 as isize || self.now() - self.asked_at < ASK_GUARD {
            return;
        }
        if yes.holds(x, y) || no.holds(x, y) {
            self.answer(yes.holds(x, y));
        }
    }

    /// The bar follows the user's pointer while they hold it.
    fn drag(&mut self) {
        let mut p = POINT::default();
        // SAFETY: a valid out pointer.
        let _ = unsafe { GetCursorPos(&mut p) };
        let Some(g) = &mut self.grab else { return };
        let (dx, dy) = ((p.x - g.cursor.0) as f64, (p.y - g.cursor.1) as f64);
        if !g.moved && dx.hypot(dy) < 5.0 * self.scale as f64 {
            return;
        }
        g.moved = true;
        self.bar_mid = (g.mid.0 + dx, g.mid.1 + dy);
        self.bar_shown = None;
        self.stale = true;
        self.close_keyboard();
    }

    fn let_go(&mut self) {
        let Some(g) = self.grab.take() else { return };
        // SAFETY: the capture taken in `click`.
        let _ = unsafe { ReleaseCapture() };
        if !g.moved {
            return self.bar_click(g.at);
        }
        // Near the top's middle it goes back to its own place.
        let (w, s) = (self.work, self.scale as f64);
        let own = bar_middle(w, self.scale, None);
        let near = (self.bar_mid.0 - own.0).abs() < 24.0 * s && self.bar_mid.1 - own.1 < 14.0 * s;
        self.settings.bar = (!near).then(|| {
            let share = |v: f64| v.clamp(0.0, 1.0);
            (share((self.bar_mid.0 - w.x) / w.w), share((self.bar_mid.1 - w.y) / w.h))
        });
        self.place_bar_again();
        self.keep_settings();
    }

    fn place_bar_again(&mut self) {
        self.bar_mid = bar_middle(self.work, self.scale, self.settings.bar);
        self.bar_shown = None;
        self.stale = true;
    }

    fn bar_click(&mut self, (x, y): (f64, f64)) {
        if self.broken {
            let _ = self.tx.send(ToWorker::Restart);
            return;
        }
        if !self.opened() {
            return self.toggle_mic();
        }
        let near = BUTTON as f64 * self.scale as f64 * 0.6;
        let hits = |(cx, cy): (f64, f64)| (x - cx).hypot(y - cy) <= near;
        if hits(self.round_button(0)) {
            self.toggle_mic();
        } else if hits(self.round_button(1)) {
            if self.view.working() {
                self.stop();
            } else {
                self.open_settings();
            }
        } else if self.mic_off.is_none() {
            // With the microphone on, the user talks: no field opens.
            self.open_keyboard();
        }
    }

    // ---------------------------------------------------------- settings
    fn open_settings(&mut self) {
        if self.panel.open {
            return self.panel.close();
        }
        self.close_keyboard();
        let (s, b, w) = (self.scale as f64, self.bar_at, self.work);
        let tall = Panel::TALL * s;
        let under = b.y + b.h + 8.0 * s;
        let top = under.min(w.y + w.h - tall).max(w.y + 4.0 * s);
        let half = (Panel::WIDE / 2.0 + 15.0) * s;
        let mid = (b.x + b.w / 2.0).max(w.x + half).min(w.x + w.w - half);
        let shown = self
            .panel
            .show(&self.painter, self.scale, &self.settings, self.view.lang, (mid, top));
        if let Err(e) = shown {
            log(|| e);
        }
    }

    fn keep_settings(&self) {
        if let Err(e) = settings::save(&self.settings_file, &self.settings) {
            log(|| format!("settings: {e}"));
        }
    }

    /// A click in the settings window did this.
    fn changed(&mut self, change: Change) {
        match change {
            Change::None => {}
            Change::Closed => return,
            Change::Keep => self.keep_settings(),
            Change::Restart => {
                self.keep_settings();
                self.view.lang = if self.settings.arabic { Lang::Ar } else { Lang::En };
                let _ = self.tx.send(ToWorker::Restart);
            }
            Change::ResetBar => {
                self.settings.bar = None;
                self.keep_settings();
                self.place_bar_again();
            }
            // SAFETY: opens one of our own fixed addresses in the browser.
            Change::Open(page) => unsafe {
                ShellExecuteW(None, w!("open"), &HSTRING::from(page), None, None, SW_SHOWNORMAL);
            },
        }
        let drawn = self
            .panel
            .draw(&self.painter, self.scale, &self.settings, self.view.lang);
        if let Err(e) = drawn {
            log(|| e);
        }
    }

    /// A key in one of our text fields. True: it is used up.
    fn key_down(&mut self, on: HWND, vk: u16) -> bool {
        if on == self.field {
            return self.field_key(vk);
        }
        if on == self.panel.hwnd && vk == VK_ESCAPE.0 {
            self.panel.close();
            return true;
        }
        match self.panel.field_key(on, vk, &mut self.settings, self.view.lang) {
            Some(change) => {
                self.changed(change);
                true
            }
            None => false,
        }
    }

    fn answer(&mut self, yes: bool) {
        let consent = self.view.phase == Phase::Consent;
        let Some(q) = self.view.answered() else { return };
        self.stale = true;
        let _ = self.tx.send(if consent {
            self.view.phase = Phase::Starting;
            ToWorker::Consent(yes)
        } else {
            ToWorker::Answer { id: q.id, yes }
        });
    }

    // ------------------------------------------------ the bar's text field
    /// Where the field lies: over the bar's line of text.
    fn field_place(&self) -> Rect {
        let s = self.scale as f64;
        let h = 20.0 * s;
        let bar = bar_place(self.work, self.scale, self.bar_mid, BAR_OPEN.1);
        let x = bar.x + BAR_TEXT as f64 * s;
        Rect {
            x,
            y: bar.y + (bar.h - h) / 2.0,
            w: bar.x + bar.w - (2.0 * BUTTON as f64 + 14.0) * s - x,
            h,
        }
    }

    fn make_keyboard(&mut self, in_screenshots: bool) -> Result<(), String> {
        let at = self.field_place();
        (self.keyboard, self.field) = make_field(self.scale, at.w as i32, at.h as i32, 0)?;
        if !in_screenshots {
            // SAFETY: our own window.
            let _ = unsafe { SetWindowDisplayAffinity(self.keyboard, WDA_EXCLUDEFROMCAPTURE) };
        }
        Ok(())
    }

    /// The user writes while the agent works: a step that types waits as long
    /// as this field has the keyboard (`hands`).
    fn open_keyboard(&mut self) {
        if !self.ready || self.broken || self.view.phase == Phase::Consent {
            return;
        }
        let at = self.field_place();
        let rtl = self.view.lang == Lang::Ar;
        let hint = HSTRING::from(self.view.lang.type_here());
        // SAFETY: our own windows; the hint lives for the call.
        unsafe {
            let ex = GetWindowLongPtrW(self.field, GWL_EXSTYLE);
            let rtl_styles = (WS_EX_RTLREADING | WS_EX_RIGHT).0 as isize;
            let ex = if rtl { ex | rtl_styles } else { ex & !rtl_styles };
            SetWindowLongPtrW(self.field, GWL_EXSTYLE, ex);
            SendMessageW(
                self.field,
                0x1501,
                Some(WPARAM(1)),
                Some(LPARAM(hint.as_ptr() as isize)),
            ); // EM_SETCUEBANNER
            let _ = SetWindowPos(
                self.keyboard,
                Some(HWND_TOPMOST),
                at.x as i32,
                at.y as i32,
                at.w as i32,
                at.h as i32,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.keyboard);
            let _ = SetFocus(Some(self.field));
        }
        self.typing = true;
    }

    /// Put the field away; what was typed stays in it for the next time.
    fn close_keyboard(&mut self) {
        if std::mem::take(&mut self.typing) {
            // SAFETY: hiding our own window gives the keyboard back.
            unsafe {
                let _ = ShowWindow(self.keyboard, SW_HIDE);
            }
        }
    }

    /// Enter sends, Esc closes. True: the key is used up.
    fn field_key(&mut self, vk: u16) -> bool {
        if vk != VK_RETURN.0 && vk != VK_ESCAPE.0 {
            return false;
        }
        let mut buf = [0u16; 2048];
        // SAFETY: a valid buffer, our own field.
        let n = unsafe {
            let n = GetWindowTextW(self.field, &mut buf) as usize;
            let _ = SetWindowTextW(self.field, w!(""));
            n
        };
        self.close_keyboard();
        let text = String::from_utf16_lossy(&buf[..n]);
        if vk == VK_RETURN.0 && !text.trim().is_empty() {
            self.view.sent(self.now());
            let _ = self.tx.send(ToWorker::Text(text.trim().to_string()));
        }
        true
    }

    // -------------------------------------------------------------- tray
    fn add_tray(&self) -> Result<NOTIFYICONDATAW, String> {
        // SAFETY: the bitmaps are copied into the icon and then freed.
        let icon = unsafe {
            let size = GetSystemMetrics(SM_CXSMICON).max(16);
            let canvas = Canvas::new(size, size)?;
            let side = size as f32;
            Painter::new(1.0)?.paint(&canvas, |p| p.logo(side / 2.0, side / 2.0, side, 1.0))?;
            let mask = CreateBitmap(size, size, 1, 1, None);
            let info = ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: canvas.bitmap(),
                ..Default::default()
            };
            let icon = CreateIconIndirect(&info).map_err(draw::err("icon"));
            let _ = DeleteObject(mask.into());
            icon?
        };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.agent,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("SkyRush\0".encode_utf16()) {
            *to = from;
        }
        // SAFETY: a sized, initialized struct.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
        Ok(data)
    }

    /// False: quit.
    fn menu(&mut self) -> bool {
        let l = self.view.lang;
        // SAFETY: a menu of our own, destroyed after it closed. The menu
        // closes on a click outside only when its window is in front.
        let chosen = unsafe {
            let Ok(menu) = CreatePopupMenu() else { return true };
            let working = if self.view.working() {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let listens = self.mic_off.is_some();
            for (flags, id, text) in [
                (MF_STRING, ITEM_TALK, words::with_talk_key(l.menu_talk())),
                (MF_STRING, ITEM_TYPE, l.menu_type().into()),
                (working, ITEM_STOP, l.menu_stop().into()),
                (MF_STRING, ITEM_SETTINGS, l.menu_settings().into()),
                (MF_STRING, ITEM_QUIT, l.menu_quit().into()),
            ] {
                if id == ITEM_TYPE && listens {
                    continue; // the user talks: typing is for a closed microphone
                }
                let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
            }
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetForegroundWindow(self.agent);
            let layout = if l == Lang::Ar { TPM_LAYOUTRTL } else { TPM_LEFTALIGN };
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | layout,
                p.x,
                p.y,
                None,
                self.agent,
                None,
            );
            let _ = DestroyMenu(menu);
            id.0 as usize
        };
        match chosen {
            ITEM_TALK => self.toggle_mic(),
            ITEM_TYPE => self.open_keyboard(),
            ITEM_STOP => self.stop(),
            ITEM_SETTINGS => self.open_settings(),
            ITEM_QUIT => return false,
            _ => {}
        }
        true
    }

    // ----------------------------------------------------------- drawing
    fn next_tick(&self) -> u32 {
        let now = self.now();
        let moving = self.travel.is_some()
            || now - self.pressed < 0.5
            || (self.alpha > 0.0 && self.alpha < 1.0)
            || (self.agent_alpha - self.agent_want).abs() > 0.01
            || (self.bar_w - self.bar_to).abs() > 0.1
            || self.grab.is_some()
            || self.sketch.moving(now)
            || self.stale;
        if moving || self.view.animated(now) {
            15
        } else if self.alpha > 0.0 || !self.sketch.is_empty() || self.hover.is_some() || !self.view.calm(now) {
            60 // a question's time, or the moment to open or go away
        } else {
            200 // the user's pointer may come to the agent's
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        let now = self.now();
        if let Some(q) = &self.view.question
            && now >= q.until
        {
            self.answer(false); // no answer is a no
        }
        self.view.waits = hands::waiting();
        if now - self.topmost_at > 1.0 {
            self.topmost_at = now;
            self.keep_in_place();
        }
        if self.view.working() || self.travel.is_some() {
            self.worked_at = now;
        } else if now - self.worked_at > 1.5 {
            self.step_aside();
        }
        if let Some(a) = &self.travel {
            let t = if a.ms <= 0.0 {
                1.0
            } else {
                (now - a.start) * 1000.0 / a.ms
            };
            let e = view::ease(t);
            self.tip = view::on_the_way(a.from, a.to, e);
            self.settled_at = now;
            if t >= 1.0 {
                self.travel = None;
            }
        }
        // It draws with its own hand.
        if let Some(pen) = self.sketch.pen(now) {
            (self.tip, self.travel) = (pen, None);
            (self.worked_at, self.settled_at) = (now, now);
        }
        self.ui.tip.0.store((self.tip.0 as f32).to_bits(), Ordering::SeqCst);
        self.ui.tip.1.store((self.tip.1 as f32).to_bits(), Ordering::SeqCst);
        self.draw_bar(now)?;
        self.draw_agent(now)?;
        self.draw_sheet(now)?;
        self.draw_card(now)
    }

    /// What the agent drew, over the whole screen. The window is empty and
    /// its memory is given back when nothing is drawn.
    fn draw_sheet(&mut self, now: f64) -> Result<(), String> {
        let Some(marks) = self.sketch.paint(now) else {
            return Ok(());
        };
        if marks.is_empty() {
            if let Some(c) = self.sheet_canvas.take() {
                c.show(self.sheet, -32000, -32000, 0.0)?;
            }
            return Ok(());
        }
        let work = self.work;
        let (w, h) = (work.w as i32, work.h as i32);
        if self.sheet_canvas.as_ref().is_none_or(|c| (c.w, c.h) != (w, h)) {
            self.sheet_canvas = Some(Canvas::new(w, h)?);
        }
        let canvas = self.sheet_canvas.as_ref().unwrap();
        let s = self.scale;
        self.painter.paint(canvas, |p| marks::paint(p, s, work, &marks))?;
        canvas.show(self.sheet, work.x as i32, work.y as i32, 1.0)
    }

    fn fly(&mut self, to: (f64, f64)) {
        let now = self.now();
        let from = self.drifted(now);
        let way = (to.0 - from.0).hypot(to.1 - from.1);
        self.travel = Some(Anim {
            from,
            to,
            start: now,
            ms: 1.6 * view::travel_ms(way, self.scale as f64) as f64,
        });
    }

    /// Where the pointer is seen: while it works and waits for the next step
    /// it moves a little around its place.
    fn drifted(&self, now: f64) -> (f64, f64) {
        if !self.view.working() || self.travel.is_some() {
            return self.tip;
        }
        let much = ((now - self.settled_at - 0.2) / 0.8).clamp(0.0, 1.0) * self.scale as f64;
        let t = now - self.settled_at;
        (
            self.tip.0 + (t * 1.9).sin() * DRIFT.0 * much,
            self.tip.1 + (t * 2.7).sin() * DRIFT.1 * much,
        )
    }

    /// The user's pointer came to the agent's while that rests: it goes
    /// towards the middle of the screen, out of the way.
    fn step_aside(&mut self) {
        let mut p = POINT::default();
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        let s = self.scale as f64;
        let (dx, dy) = (self.tip.0 + 14.0 * s - p.x as f64, self.tip.1 + 16.0 * s - p.y as f64);
        if dx.hypot(dy) > 44.0 * s {
            return;
        }
        let w = self.work;
        let side = |v: f64, low: f64, long: f64| if v > low + long / 2.0 { -1.0 } else { 1.0 };
        self.fly((
            self.tip.0 + side(self.tip.0, w.x, w.w) * 190.0 * s,
            self.tip.1 + side(self.tip.1, w.y, w.h) * 90.0 * s,
        ));
    }

    /// Nothing covers the bar for long, and it follows the screen's size.
    fn keep_in_place(&mut self) {
        let work = work_area();
        if work != self.work {
            self.work = work;
            self.tip = (
                self.tip.0.min(work.x + work.w - 40.0).max(work.x),
                self.tip.1.min(work.y + work.h - 40.0).max(work.y),
            );
            self.card_at = None;
            self.place_bar_again();
        }
        let typing = self.typing.then_some(self.keyboard);
        let panel = self.panel.open.then(|| self.panel.windows()).into_iter().flatten();
        for h in [self.sheet, self.card, self.bar]
            .into_iter()
            .chain(panel)
            .chain([self.agent])
            .chain(typing)
        {
            let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            // SAFETY: the order of our own windows; they keep their place and
            // take no focus.
            let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, same) };
        }
    }

    fn tone(&self) -> Rgba {
        match self.view.phase {
            Phase::Done => GOOD,
            Phase::Failed => BAD,
            _ => ACCENT,
        }
    }

    fn draw_bar(&mut self, now: f64) -> Result<(), String> {
        let s = self.scale;
        let (text, hint) = self.view.bar(now);
        let (mark, mic, working) = (self.view.mark(now), self.view.mic, self.view.working());
        let open = !self.view.calm(now)
            || self.typing
            || self.grab.is_none() && self.hover.is_some_and(|since| now - since > HOVER);
        let ends = BAR_TEXT + 2.0 * BUTTON + 14.0;
        let line = if open {
            let line = self
                .painter
                .line_of(&text, 13.5 * s, 400, (BAR_OPEN.1 - ends) * s, is_rtl(&text))?;
            self.bar_to = if self.typing {
                BAR_OPEN.1
            } else {
                (line.w / s + ends + 4.0).clamp(BAR_OPEN.0, BAR_OPEN.1)
            };
            Some(line)
        } else {
            self.bar_to = BAR_SMALL;
            None
        };
        let way = self.bar_to - self.bar_w;
        self.bar_w = if way.abs() < 1.5 {
            self.bar_to
        } else {
            self.bar_w + way * 0.34
        };
        let key = (text, mark, mic, working, open, (self.bar_w * 10.0) as i32);
        let moves = self.view.animated(now) || (mic == Mic::On && self.view.level > 0.0);
        if !moves && self.bar_shown.as_ref() == Some(&key) {
            return Ok(());
        }
        self.bar_at = bar_place(self.work, s, self.bar_mid, self.bar_w);
        // The canvas holds the widest bar; this one lies in its middle.
        let m = BAR_MARGIN * s;
        let (w, h) = (self.bar_w * s, BAR_H * s);
        let from = m + ((BAR_OPEN.1 * s - w) / 2.0).floor();
        let corner = (self.bar_at.x - from as f64, self.bar_at.y - m as f64);
        let on_canvas = |(x, y): (f64, f64)| ((x - corner.0) as f32, (y - corner.1) as f32);
        let (mic_at, other_at) = (on_canvas(self.round_button(0)), on_canvas(self.round_button(1)));
        let buttons = self.opened();
        let level = self.view.level;
        let edge = match mark {
            Mark::Sound => HEARING,
            Mark::Question | Mark::Busy => ACCENT,
            Mark::Bad => BAD,
            Mark::Rest => INK,
        };
        let typing = self.typing;
        let room = w - ends * s + 4.0 * s;
        self.painter.paint(&self.bar_canvas, |p| {
            for i in 1..=4 {
                let grow = i as f32 * 1.6 * s;
                let shade = (0.0, 0.0, 0.0, 0.06);
                let y = m - grow + 1.5 * s;
                p.panel(from - grow, y, w + 2.0 * grow, h + 2.0 * grow, h / 2.0 + grow, shade);
            }
            p.panel(from, m, w, h, h / 2.0, PAPER);
            let strength = if mark == Mark::Rest { 0.16 } else { 0.6 };
            let rim = (edge.0, edge.1, edge.2, strength);
            p.outline(from + 0.5 * s, m + 0.5 * s, w - s, h - s, h / 2.0, s, rim);
            let (cx, cy) = (from + 18.5 * s, m + h / 2.0);
            match mark {
                Mark::Sound => {
                    for i in 0..4 {
                        let wave = ((now as f32 * 10.0 + i as f32 * 1.3).sin() * 0.5 + 0.5) * level;
                        let tall = (4.0 + 14.0 * wave) * s;
                        let x = cx + (i as f32 * 4.6 - 8.4) * s;
                        p.panel(x, cy - tall / 2.0, 2.8 * s, tall, 1.4 * s, HEARING);
                    }
                }
                Mark::Busy => {
                    for i in 0..3 {
                        let a = now as f32 * 5.0 + i as f32 * std::f32::consts::TAU / 3.0;
                        p.dot(cx + a.cos() * 6.0 * s, cy + a.sin() * 6.0 * s, 2.3 * s, ACCENT);
                    }
                }
                mark => {
                    if mark != Mark::Rest {
                        let c = if mark == Mark::Bad { BAD } else { ACCENT };
                        p.dot(cx, cy, 12.5 * s, (c.0, c.1, c.2, 0.28));
                    }
                    p.logo(cx, cy, 21.0 * s, 1.0);
                }
            }
            if let Some(line) = &line
                && !typing
                && line.w <= room + s
            {
                p.write(
                    line,
                    from + BAR_TEXT * s,
                    cy - line.h / 2.0,
                    room,
                    if hint { FAINT } else { INK },
                );
            }
            let round = BUTTON * s / 2.0;
            if buttons {
                p.dot(
                    other_at.0,
                    other_at.1,
                    round,
                    (1.0, 1.0, 1.0, if working { 0.12 } else { 0.07 }),
                );
                if working {
                    let a = 4.4 * s;
                    p.panel(other_at.0 - a, other_at.1 - a, 2.0 * a, 2.0 * a, 2.0 * s, INK);
                } else {
                    p.gear(other_at.0, other_at.1, 0.95 * s, FAINT);
                }
            }
            let c = match mic {
                Mic::On => HEARING,
                Mic::Silent => BAD,
                Mic::Off => FAINT,
            };
            let glow = if mic == Mic::On { 0.18 + 0.35 * level } else { 0.10 };
            p.dot(mic_at.0, mic_at.1, round, (c.0, c.1, c.2, glow));
            p.microphone(mic_at.0, mic_at.1, 0.9 * s, mic != Mic::Off, c);
        })?;
        self.bar_shown = Some(key);
        self.bar_canvas
            .show(self.bar, corner.0.round() as i32, corner.1.round() as i32, 1.0)
    }

    fn draw_agent(&mut self, now: f64) -> Result<(), String> {
        let rests = now - self.worked_at > LINGER;
        let want = match (self.ready && !self.broken, rests) {
            (false, _) => 0.0,
            (true, true) => RESTING,
            (true, false) => 1.0,
        };
        self.agent_want = want;
        let was = self.agent_alpha;
        self.agent_alpha = (was + (want - was).clamp(-0.2, 0.34)).clamp(0.0, 1.0);
        if self.agent_alpha <= 0.0 {
            return if was > 0.0 {
                self.agent_canvas.show(self.agent, -32000, -32000, 0.0)
            } else {
                Ok(())
            };
        }
        let s = self.scale;
        let tip = (TIP.0 * s, TIP.1 * s);
        // The middle of the wedge: the glow lies around it.
        let (cx, cy) = (tip.0 + 11.0 * s, tip.1 + 14.0 * s);
        let tone = self.tone();
        let pressed = now - self.pressed;
        // What it does, beside it.
        let tag = match &self.view.tag() {
            Some(t) => Some(self.painter.text(t, 14.0 * s, 600, 230.0 * s, false)?),
            None => None,
        };
        let works = self.view.working();
        let seen_at = self.drifted(now);
        let (x, y) = (seen_at.0 - tip.0 as f64, seen_at.1 - tip.1 as f64);
        let (x, y) = (x.round() as i32, y.round() as i32);
        let key = (x, y, (self.agent_alpha * 255.0) as i32);
        if !works && pressed > 0.7 && self.agent_shown == Some(key) && self.view.phase == Phase::Idle {
            return Ok(());
        }
        self.agent_shown = Some(key);
        let right = self.tip.0 + 250.0 * s as f64 <= self.work.x + self.work.w;
        self.painter.paint(&self.agent_canvas, |p| {
            if works {
                let breath = (now as f32 * 4.0).sin() * 0.5 + 0.5;
                for (r, a) in [(32.0 + 5.0 * breath, 0.10), (24.0 + 3.0 * breath, 0.16)] {
                    p.dot(cx, cy, r * s, (tone.0, tone.1, tone.2, a));
                }
            }
            for late in [0.0, 0.12] {
                let t = ((pressed - late) / 0.5) as f32;
                if (0.0..1.0).contains(&t) {
                    let c = (ACCENT.0, ACCENT.1, ACCENT.2, 1.0 - t);
                    p.ring(tip.0, tip.1, (7.0 + 36.0 * t) * s, 3.0 * s, c);
                }
            }
            p.pointer_sized(tip.0, tip.1, POINTER, tone);
            if let Some(t) = &tag {
                let (w, h) = (t.w + 20.0 * s, 27.0 * s);
                let x = if right { tip.0 + 34.0 * s } else { tip.0 - 14.0 * s - w };
                let y = tip.1 + 26.0 * s;
                p.panel(x - s, y, w + 2.0 * s, h + 2.5 * s, h / 2.0 + s, (0.0, 0.0, 0.0, 0.28));
                p.panel(x, y, w, h, h / 2.0, tone);
                p.write(t, x + 10.0 * s, y + (h - t.h) / 2.0, t.w + 1.0, ON_ACCENT);
            }
        })?;
        self.agent_canvas.show(self.agent, x, y, self.agent_alpha)
    }

    fn draw_card(&mut self, now: f64) -> Result<(), String> {
        let want = if self.view.visible(now) { 1.0 } else { 0.0 };
        let was = self.alpha;
        self.alpha += (want - self.alpha).clamp(-0.12, 0.16);
        if self.alpha <= 0.0 {
            if was > 0.0
                && let Some(c) = &self.card_canvas
            {
                c.show(self.card, -32000, -32000, 0.0)?;
            }
            return Ok(());
        }
        // The level and the dots move; everything else is drawn once.
        if self.stale || self.card_canvas.is_none() || self.view.working() {
            self.lay_out(now)?;
        }
        let Some(canvas) = &self.card_canvas else { return Ok(()) };
        let s = self.scale as f64;
        let size = (canvas.w as f64, canvas.h as f64);
        // Under the bar, or over it when the user put the bar low; the box's
        // own margin for the shadow is part of the gap.
        let (bar, work) = (self.bar_at, self.work);
        let under = bar.y + bar.h - 3.0 * s;
        let y = if under + size.1 <= work.y + work.h {
            under
        } else {
            (bar.y - size.1 + 3.0 * s).max(work.y)
        };
        let middle = bar.x + bar.w / 2.0;
        let mut x = (middle - size.0 / 2.0).min(work.x + work.w - size.0).max(work.x);
        let mut y = y;
        if !self.view.asks() {
            let bright = self.bright;
            (x, y) = self.words_place(size);
            if bright != self.bright {
                self.lay_out(now)?; // in the other colours, as large as before
            }
        }
        self.stale = false;
        let Some(canvas) = &self.card_canvas else { return Ok(()) };
        canvas.show(self.card, x as i32, y as i32, self.alpha)?;
        self.set_clickable(self.view.asks())
    }

    /// Where its words stand: an empty part of the screen near where it
    /// works. They stay there until they change, or the work comes to them.
    fn words_place(&mut self, size: (f64, f64)) -> (f64, f64) {
        let key = format!("{}x{}\n{}\n{}", size.0, size.1, self.view.request, self.view.text);
        let tip = self.tip;
        if let Some((at, of)) = &self.card_at {
            let here = Rect {
                x: at.0,
                y: at.1,
                w: size.0,
                h: size.1,
            };
            if *of == key && !(self.view.working() && here.holds(tip.0, tip.1)) {
                return *at;
            }
        }
        let (s, w, b) = (self.scale as f64, self.work, self.bar_at);
        let around = |x: f64, y: f64, wide: f64, high: f64| Rect {
            x: x - 30.0 * s,
            y: y - 30.0 * s,
            w: wide * s,
            h: high * s,
        };
        let mut avoid = self.sketch.covers();
        avoid.push(around(b.x, b.y, b.w / s + 60.0, b.h / s + 60.0));
        avoid.push(around(tip.0, tip.1, 290.0, 110.0));
        let mut p = POINT::default();
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut p) }.is_ok() {
            avoid.push(around(p.x as f64, p.y as f64, 70.0, 70.0));
        }
        // A long answer is read in the middle; a short one belongs to its place.
        let near = if self.view.text.chars().count() > 200 {
            (w.x + w.w / 2.0, w.y + w.h * 0.46)
        } else {
            tip
        };
        let (at, bright) = match draw::look(w) {
            Some(look) => place::fit(&look, w, size, near, &avoid),
            None => ((w.x + (w.w - size.0) / 2.0, w.y + w.h * 0.95 - size.1), true),
        };
        self.bright = bright;
        self.card_at = Some((at, key));
        at
    }

    /// Clicks reach the box only while it asks something; otherwise they go
    /// to the window behind it, the agent's clicks too.
    fn set_clickable(&mut self, on: bool) -> Result<(), String> {
        if on == self.clickable {
            return Ok(());
        }
        self.clickable = on;
        click_through(self.card, !on);
        Ok(())
    }

    /// Measure and draw the box.
    fn lay_out(&mut self, now: f64) -> Result<(), String> {
        let s = self.scale;
        let v = &self.view;
        let rtl = v.lang == Lang::Ar;
        let asks = v.asks();
        let widest = if asks {
            360.0 * s
        } else {
            let wide = if v.text.chars().count() > 160 { 760.0 } else { 640.0 };
            (wide * s).min(self.work.w as f32 * 0.72)
        };
        let (pad, margin) = (if asks { 15.0 * s } else { 22.0 * s }, 10.0 * s);
        // Its words: white on black over a bright screen, black on white over
        // a dark one.
        let on_white = !asks && !self.bright;
        let (paper, ink, faint) = if on_white {
            (
                (0.97, 0.985, 1.0, 0.97),
                (0.02, 0.03, 0.17, 1.0),
                (0.33, 0.37, 0.50, 1.0),
            )
        } else {
            (PAPER, INK, FAINT)
        };
        let p = &self.painter;
        struct Row {
            text: Text,
            color: Rgba,
            gap: f32,
            step: bool,
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut row = |text: &str, size: f32, weight: i32, color: Rgba, gap: f32, step: bool| -> Result<(), String> {
            let width = if step { widest - 14.0 * s } else { widest };
            // A text in the other direction still starts at the box's own side.
            let text = p.text(text, size * s, weight, width, rtl)?;
            rows.push(Row {
                text,
                color,
                gap: gap * s,
                step,
            });
            Ok(())
        };
        let tone = self.tone();
        let tone = if on_white {
            (tone.0 * 0.78, tone.1 * 0.62, tone.2 * 0.6, 1.0)
        } else {
            tone
        };
        if asks || v.text.is_empty() || v.phase == Phase::Failed {
            row(v.status(), if asks { 12.5 } else { 15.0 }, 600, tone, 0.0, false)?;
        }
        if !v.request.is_empty() && v.phase != Phase::Consent {
            let quoted = if is_rtl(&v.request) {
                format!("«{}»", v.request)
            } else {
                format!("“{}”", v.request)
            };
            // Until it answers, the user's words are what there is to read.
            let size = match (asks, v.text.is_empty()) {
                (true, _) => 12.5,
                (_, true) => 22.0,
                _ => 15.0,
            };
            let color = if !asks && v.text.is_empty() { ink } else { faint };
            row(&quoted, size, 400, color, if asks { 5.0 } else { 3.0 }, false)?;
        }
        if !v.text.is_empty() {
            let size = match v.text.chars().count() {
                _ if asks => 15.0,
                0..=160 => 27.0,
                161..=420 => 21.0,
                _ => 18.0,
            };
            if asks || !v.text.contains('\n') {
                row(&v.text, size, if asks { 400 } else { 600 }, ink, 6.0, false)?;
            } else {
                // A summary: a title, and lines marked good, to watch, or bad.
                let dim = |c: Rgba| {
                    if on_white {
                        (c.0 * 0.35, c.1 * 0.52, c.2 * 0.45, 1.0)
                    } else {
                        c
                    }
                };
                for line in v.text.lines().filter(|l| !l.trim().is_empty()) {
                    let (sort, line) = words::sort_of(line);
                    let (size, weight, color, gap) = match sort {
                        Sort::Title => (size * 1.32, 700, ink, 8.0),
                        Sort::Good => (size, 600, dim(GOOD), 7.0),
                        Sort::Watch => (size, 600, if on_white { (0.62, 0.38, 0.0, 1.0) } else { WARN }, 7.0),
                        Sort::Bad => (size, 600, if on_white { (0.78, 0.10, 0.16, 1.0) } else { BAD }, 7.0),
                        Sort::Plain => (size, 500, ink, 7.0),
                    };
                    row(&line, size, weight, color, gap, false)?;
                }
            }
        }
        let last = v.steps.len().saturating_sub(1);
        for (i, step) in v.steps.iter().enumerate().filter(|_| asks) {
            let newest = i == last && v.working();
            row(
                step,
                13.0,
                400,
                if newest { INK } else { FAINT },
                if i == 0 { 8.0 } else { 3.0 },
                true,
            )?;
        }
        let labels = if v.phase == Phase::Consent {
            (v.lang.allow(), v.lang.refuse())
        } else {
            (v.lang.yes(), v.lang.no())
        };
        let yes = p.text(labels.0, 14.0 * s, 600, 120.0 * s, rtl)?;
        let no = p.text(labels.1, 14.0 * s, 600, 120.0 * s, rtl)?;
        // The activity mark (dots or sound bars) sits beside the status.
        let mark = if v.working() && (asks || v.text.is_empty()) {
            34.0 * s
        } else {
            0.0
        };
        let content = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                r.text.w
                    + if i == 0 {
                        mark
                    } else if r.step {
                        14.0 * s
                    } else {
                        0.0
                    }
            })
            .fold(if asks { 230.0 * s } else { 96.0 * s }, f32::max)
            .min(widest)
            .ceil();
        let button_h = 34.0 * s;
        let mut h: f32 = rows.iter().map(|r| r.gap + r.text.h).sum();
        if asks {
            h += 13.0 * s + button_h;
        }
        let (bw, bh) = (content + 2.0 * pad, h + 2.0 * pad * 0.82);
        let (cw, ch) = ((bw + 2.0 * margin).ceil() as i32, (bh + 2.0 * margin).ceil() as i32);
        if self.card_canvas.as_ref().is_none_or(|c| (c.w, c.h) != (cw, ch)) {
            self.card_canvas = Some(Canvas::new(cw, ch)?);
        }
        let canvas = self.card_canvas.as_ref().unwrap();
        let mut buttons = None;
        p.paint(canvas, |p| {
            for i in 1..=5 {
                let grow = i as f32 * 1.7 * s;
                p.panel(
                    margin - grow,
                    margin - grow + 2.0 * s,
                    bw + 2.0 * grow,
                    bh + 2.0 * grow,
                    15.0 * s + grow,
                    (0.0, 0.0, 0.0, 0.055),
                );
            }
            p.panel(margin, margin, bw, bh, 15.0 * s, paper);
            let edge = (tone.0, tone.1, tone.2, if asks { 0.75 } else { 0.5 });
            p.outline(margin + 0.5 * s, margin + 0.5 * s, bw - s, bh - s, 14.5 * s, s, edge);
            let left = margin + pad;
            let mut y = margin + pad * 0.82;
            for (i, r) in rows.iter().enumerate() {
                y += r.gap;
                if i == 0 && mark > 0.0 {
                    let x = if rtl { left } else { left + content - 24.0 * s };
                    self.draw_mark(p, x, y + r.text.h / 2.0, now, tone);
                }
                if r.step {
                    let x = if rtl { left + content - 4.0 * s } else { left + 4.0 * s };
                    p.dot(x, y + r.text.h / 2.0, 2.2 * s, r.color);
                    let x = if rtl { left } else { left + 14.0 * s };
                    p.write(&r.text, x, y, content - 14.0 * s, r.color);
                } else {
                    p.write(&r.text, left, y, content, r.color);
                }
                y += r.text.h;
            }
            if asks {
                y += 13.0 * s;
                let w = (content - 10.0 * s) / 2.0;
                // Yes comes first in the reading direction.
                let (a, b) = (left, left + w + 10.0 * s);
                let (yes_x, no_x) = if rtl { (b, a) } else { (a, b) };
                p.panel(yes_x, y, w, button_h, 9.0 * s, ACCENT);
                p.panel(no_x, y, w, button_h, 9.0 * s, (1.0, 1.0, 1.0, 0.13));
                for (t, x, c) in [(&yes, yes_x, ON_ACCENT), (&no, no_x, INK)] {
                    p.write(t, x + (w - t.w) / 2.0, y + (button_h - t.h) / 2.0, t.w + 1.0, c);
                }
                let area = |x: f32| Rect {
                    x: x as f64,
                    y: y as f64,
                    w: w as f64,
                    h: button_h as f64,
                };
                buttons = Some((area(yes_x), area(no_x)));
            }
        })?;
        self.buttons = buttons;
        Ok(())
    }

    fn draw_mark(&self, p: &Painter, x: f32, y: f32, now: f64, tone: Rgba) {
        let s = self.scale;
        for i in 0..3 {
            let a = ((now as f32 * 5.0 - i as f32 * 0.7).sin() * 0.5 + 0.5) * 0.75 + 0.25;
            p.dot(x + (4.0 + i as f32 * 8.0) * s, y, 2.4 * s, (tone.0, tone.1, tone.2, a));
        }
    }
}
