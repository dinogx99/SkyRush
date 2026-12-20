//! The session behind the overlay, on a thread of its own: it starts the
//! brain, asks for the user's consent once, sends the user's requests, shows
//! the screen to the brain only while a task runs, and turns what the brain
//! does into events for the window.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use skyrush_client_core::backend::Watch;
use skyrush_client_core::fakes;
use skyrush_client_core::lines::Line;
use skyrush_client_core::privacy::TargetBinding;
use skyrush_client_core::protocol::{BrainEvent, Mode, TaskUpdated};
use skyrush_client_core::safety::ConfirmPolicy;
use skyrush_client_core::session::{Client, ClientConfig};
use skyrush_client_core::transport::WsTransport;
use skyrush_client_core::{disclosure, transport};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::{Ui, apps};
use crate::brain::{self, Ensured};
use crate::overlay::words::{self, Lang};
use crate::overlay::{ToUi, ToWorker, Why, allowed, settings, view};
use crate::win::{self, hands, input, monitor, probe, vault};

const NAME: &str = concat!(
    "skyrush/",
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR")
);
const CONNECT: Duration = Duration::from_secs(10);
/// A new picture of the screen this often while a task runs.
const FRAME_EVERY: Duration = Duration::from_millis(450);
/// And this soon after a step ran, once the app had time to draw.
const FRAME_AFTER: Duration = Duration::from_millis(140);
/// With no task for this long, the screen capture is closed.
const REST_AFTER: Duration = Duration::from_secs(8);

pub struct Options {
    /// Plan and show every step, post nothing.
    pub practice: bool,
    pub addr: std::net::SocketAddr,
}

type Session = Client<WsTransport>;

/// What the agent does, shown as it happens: its pointer travels to the
/// target before the click, and the user's own pointer goes back to where
/// they had it right after (`hands`).
struct Stage {
    ui: Ui,
    lang: Arc<AtomicBool>,
    scale: f64,
    /// Where the drawn pointer is (shared with the window, which moves it too).
    tip: Arc<(AtomicU32, AtomicU32)>,
    holding: bool,
    practice: bool,
    /// The bar lets the click that runs now through to what is under it.
    through: bool,
}

impl Stage {
    fn glide(&mut self, (x, y): (f64, f64)) {
        let from = (
            f32::from_bits(self.tip.0.load(Ordering::SeqCst)) as f64,
            f32::from_bits(self.tip.1.load(Ordering::SeqCst)) as f64,
        );
        let ms = view::travel_ms((x - from.0).hypot(y - from.1), self.scale);
        self.ui.send(ToUi::Glide { x, y, ms });
        std::thread::sleep(Duration::from_millis(ms as u64));
    }

    /// Keys have no place of their own: the pointer goes to where they land,
    /// and the step does not wait for it.
    fn point_at_the_text(&self) {
        let Some((x, y)) = hands::caret() else { return };
        let from = (
            f32::from_bits(self.tip.0.load(Ordering::SeqCst)) as f64,
            f32::from_bits(self.tip.1.load(Ordering::SeqCst)) as f64,
        );
        let ms = view::travel_ms((x - from.0).hypot(y - from.1), self.scale);
        self.ui.send(ToUi::Glide { x, y, ms });
    }
}

impl Watch for Stage {
    fn before(&mut self, line: &Line, points: &[(f64, f64)]) {
        if matches!(line, Line::Wait { .. }) {
            return;
        }
        if let Some(step) = words::step(lang(&self.lang), line) {
            self.ui.send(ToUi::Step(step));
        }
        if let Some(first) = points.first() {
            self.glide(*first);
        } else if matches!(line, Line::Type { .. } | Line::Press { .. } | Line::Open { .. }) {
            if !self.practice && !matches!(line, Line::Open { .. }) {
                hands::regain();
            }
            self.point_at_the_text();
        }
        if matches!(line, Line::Click { .. } | Line::Double { .. } | Line::Drag { .. }) {
            self.ui.send(ToUi::Press);
        }
        if !self.practice && points.iter().any(|p| self.ui.bar_covers(*p)) {
            self.through = true;
            self.ui.let_clicks_through(true);
        }
    }

    fn after(&mut self, line: &Line, _ok: bool) {
        match line {
            Line::Hold { key } if key.starts_with("mouse") => self.holding = true,
            Line::Release { .. } => self.holding = false,
            _ => {}
        }
        if let Line::Drag { .. } = line {
            // The window follows to where the drag ended.
            let mut p = POINT::default();
            // SAFETY: a valid out pointer.
            if !self.practice && unsafe { GetCursorPos(&mut p) }.is_ok() {
                self.glide((p.x as f64, p.y as f64));
            }
        }
        // A bare `move` is there to hover: the pointer stays until the next step.
        let pointer_is_needed = self.holding || matches!(line, Line::Move { .. } | Line::Hold { .. });
        let used = line.point().is_some() || matches!(line, Line::Release { .. });
        if used && !pointer_is_needed && !self.practice {
            std::thread::sleep(Duration::from_millis(35)); // the app has read the click
            hands::give_back();
        }
        if std::mem::take(&mut self.through) {
            self.ui.let_clicks_through(false);
        }
    }
}

pub fn lang(flag: &AtomicBool) -> Lang {
    if flag.load(Ordering::SeqCst) {
        Lang::Ar
    } else {
        Lang::En
    }
}

fn start_brain(opts: &Options) -> Result<Ensured, String> {
    let exe = std::env::current_exe().unwrap_or_default();
    let python = brain::checkout_python(&exe)
        .or_else(|| brain::bundled_python(&exe))
        .ok_or("cannot find SkyRush's brain next to this program. Run scripts\\windows\\setup.ps1 in the SkyRush folder, and keep SkyRush.exe in that folder.")?;
    let chosen = settings::load(&settings::path());
    let (set, remove) = chosen.brain_env(vault::key(&chosen.provider));
    brain::start_own(&python, opts.addr, brain::START_WAIT, &|cmd| {
        for name in &remove {
            cmd.env_remove(name);
        }
        cmd.envs(set.iter().map(|(k, v)| (k, v)));
    })
}

/// Who receives the screen, asked from the brain in a session that shares
/// nothing.
fn recipients(brain: &Ensured) -> Result<Vec<String>, String> {
    let mut cfg = ClientConfig::new(NAME);
    cfg.owner_token = brain.owner_token.clone();
    let t = WsTransport::connect(&brain.url, CONNECT)?;
    let created = Client::new(cfg, t, fakes::backends(None).0).start(CONNECT)?;
    Ok(disclosure::recipients(&created, &disclosure::env_base_url))
}

fn connect(
    brain: &Ensured,
    opts: &Options,
    ui: &Ui,
    flag: &Arc<AtomicBool>,
    monitor: &Rc<monitor::Monitor>,
    full_access: bool,
) -> Result<Session, String> {
    let mut cfg = ClientConfig::new(NAME);
    cfg.platform = Some("windows".into());
    cfg.mode = if opts.practice { Mode::DryRun } else { Mode::Drive };
    cfg.drive_consent = !opts.practice;
    cfg.confirm = ConfirmPolicy::Ask;
    cfg.converse = true;
    // The user works beside the agent: what they do does not stop it.
    cfg.moves_take_over = false;
    cfg.user_takes_over = false;
    cfg.always_listens = true;
    cfg.full_access = full_access;
    cfg.ask_first = settings::load(&settings::path()).ask_first;
    cfg.owner_token = brain.owner_token.clone();
    let mut backends = win::backends(None, false)?;
    backends.capture = Box::new(win::capture::WinCapture::new(None)?.without_border());
    backends.input = Box::new(input::WinInput::sharing());
    let t = WsTransport::connect(&brain.url, CONNECT)?;
    let mut c = Client::new(cfg, t, backends);
    c.set_opener(Box::new(apps::open));
    c.set_front(Box::new(front_app));
    c.set_open_list(Box::new(apps::open_list));
    let pen = ui.clone();
    c.set_artist(Box::new(move |d| pen.send(ToUi::Draw(d))));
    c.set_watch(Box::new(Stage {
        ui: ui.clone(),
        lang: flag.clone(),
        scale: ui.scale,
        tip: ui.tip.clone(),
        holding: false,
        practice: opts.practice,
        through: false,
    }));
    let m = monitor.clone();
    m.drain(); // what the user did before this session is not about it
    c.set_user_monitor(Box::new(move || m.drain()));
    c.start(CONNECT)?;
    Ok(c)
}

/// The app in front and its window's title, whose buttons and fields the
/// agent may name.
fn front_app() -> Option<(TargetBinding, String, String)> {
    let front = hands::work()?;
    let (pid, _) = probe::owner_of(front);
    let start_time = probe::start_time(pid)?;
    let name = probe::image_path(pid)?.rsplit('\\').next()?.to_string();
    let title = probe::title(front.0 as isize);
    Some((TargetBinding { pid, start_time }, name, title))
}

/// How the current task stands, from the events so far.
#[derive(Default)]
struct Progress {
    task: Option<serde_json::Value>,
    running: bool,
    /// The window already says how the running task ended.
    told: bool,
    ask: Option<String>,
}

/// A task's last note says how it ended; a bare status word says nothing.
fn summary(t: &TaskUpdated) -> String {
    let last = t.notes.last().map(|n| n.trim()).unwrap_or_default();
    if matches!(last, "done" | "asked" | "stopped") || last.starts_with("instant: ") {
        String::new()
    } else {
        last.to_string()
    }
}

impl Progress {
    fn on(&mut self, e: BrainEvent, ui: &Ui, flag: &AtomicBool) {
        let lang = lang(flag);
        match e {
            BrainEvent::Say(s) => ui.send(ToUi::Say(s.text)),
            BrainEvent::Label(l) => match l.label.as_str() {
                // Which part of a longer job begins: "2/4 Read the prices".
                "Working" if self.running && l.detail.is_some() => {
                    ui.send(ToUi::Step(l.detail.unwrap_or_default()));
                }
                "Thinking" | "Working" if self.running => ui.send(ToUi::Thinking),
                "Paused" if !self.told => {
                    self.told = self.running;
                    ui.send(ToUi::Stopped(Why::Asked));
                }
                _ => {}
            },
            BrainEvent::TaskUpdated(t) => {
                let current = self.task.as_ref() == Some(&t.task_id);
                match t.state.as_str() {
                    "active" if !current => {
                        if let Some(l) = words::lang_of(&t.title) {
                            flag.store(l == Lang::Ar, Ordering::SeqCst);
                        }
                        self.task = Some(t.task_id);
                        self.running = true;
                        self.told = false;
                        hands::start_here();
                        ui.send(ToUi::Task(t.title));
                    }
                    "done" | "stopped" if current && self.running => {
                        self.running = false;
                        hands::give_back(); // after a hover
                        if !std::mem::take(&mut self.told) {
                            ui.send(ToUi::Done {
                                ok: t.state == "done",
                                text: summary(&t),
                            });
                        }
                    }
                    _ => {}
                }
            }
            BrainEvent::Error(e) if e.code == "not_request" => ui.send(ToUi::Overheard(e.message)),
            BrainEvent::Error(e) if e.code == "stop_listening" => ui.send(ToUi::Mute),
            BrainEvent::Error(e) if e.code == "bad_event" => {
                if !self.running {
                    ui.send(ToUi::Problem(e.message));
                }
            }
            BrainEvent::Error(e) => {
                let text = words::problem(lang, &e.code, &e.message);
                // Speech that could not be read during a task does not end it.
                if self.running && e.code.starts_with("audio") {
                    ui.send(ToUi::Say(text));
                } else {
                    self.told = self.running;
                    ui.send(ToUi::Problem(text));
                }
            }
            _ => {}
        }
    }

    fn confirmations(&mut self, c: &Session, ui: &Ui) {
        let now = c.pending_confirm();
        if now.map(|r| &r.confirm_id) == self.ask.as_ref() {
            return;
        }
        match now {
            Some(r) => ui.send(ToUi::Ask {
                id: r.confirm_id.clone(),
                text: r.summary.clone(),
                // The brain's own limit counts from when it asked.
                seconds: r.countdown_s - 2.0,
            }),
            None => ui.send(ToUi::AskGone),
        }
        self.ask = now.map(|r| r.confirm_id.clone());
    }
}

enum End {
    Quit,
    /// The brain must start again: the settings changed.
    Restart,
    /// The session is over (Esc twice, or the connection broke); a new one
    /// starts with the next request.
    Again,
}

fn converse(c: &mut Session, rx: &Receiver<ToWorker>, ui: &Ui, flag: &AtomicBool) -> Result<End, String> {
    let mut p = Progress::default();
    let mut last_frame: Option<Instant> = None;
    let mut idle_since = Some(Instant::now());
    let mut ran = c.results.len();
    let mut ran_at: Option<Instant> = None;
    loop {
        // Speech comes in pieces while it is spoken: all that is there goes out.
        loop {
            match rx.try_recv() {
                Ok(ToWorker::Speech(pcm)) => c.send_audio(&pcm)?,
                Ok(ToWorker::SpeechEnd) => {
                    super::log(|| "speech ends".into());
                    c.end_speech()?;
                }
                Ok(ToWorker::Text(text)) => c.send_text(&text)?,
                Ok(ToWorker::Answer { id, yes }) => c.answer_confirm(&id, yes)?,
                Ok(ToWorker::Stop) => {
                    if p.running {
                        p.told = true;
                        ui.send(ToUi::Stopped(Why::Asked));
                    }
                    c.stop_task()?;
                }
                Ok(ToWorker::Consent(_)) => {}
                Ok(ToWorker::Restart) => return Ok(End::Restart),
                Ok(ToWorker::Quit) | Err(TryRecvError::Disconnected) => return Ok(End::Quit),
                Err(TryRecvError::Empty) => break,
            }
        }
        c.poll_user()?;
        let event = c.pump(Duration::from_millis(10))?;
        if c.stopped() {
            ui.send(ToUi::Stopped(Why::Escape));
            return Ok(End::Again);
        }
        if let Some(e) = event {
            super::log(|| format!("brain: {e:?}"));
            p.on(e, ui, flag);
        }
        for line in c.log.drain(..) {
            super::log(|| format!("session: {line}"));
        }
        p.confirmations(c, ui);
        if c.results.len() != ran {
            for r in &c.results[ran..] {
                super::log(|| format!("result: {r:?}"));
            }
            ran = c.results.len();
            ran_at = Some(Instant::now());
        }
        let settled = ran_at.is_some_and(|t| t.elapsed() >= FRAME_AFTER);
        if p.running {
            idle_since = None;
            if settled || last_frame.is_none_or(|t| t.elapsed() >= FRAME_EVERY) {
                c.capture_once()?;
                last_frame = Some(Instant::now());
                if settled {
                    ran_at = None;
                }
            }
        } else if last_frame.is_some() && idle_since.get_or_insert_with(Instant::now).elapsed() > REST_AFTER {
            c.rest();
            super::log(|| "screen capture closed".into());
            last_frame = None;
        }
    }
}

/// Wait for the user's answer to the consent question. None: the window
/// closes, or other settings make the question another one.
fn ask(recipients: Vec<String>, rx: &Receiver<ToWorker>, ui: &Ui) -> Result<bool, End> {
    ui.send(ToUi::Consent { recipients });
    loop {
        match rx.recv() {
            Ok(ToWorker::Consent(yes)) => return Ok(yes),
            Ok(ToWorker::Restart) => return Err(End::Restart),
            Ok(ToWorker::Quit) | Err(_) => return Err(End::Quit),
            Ok(_) => {} // nothing is heard or done before the yes
        }
    }
}

pub fn run(rx: Receiver<ToWorker>, ui: Ui, flag: Arc<AtomicBool>, opts: Options) -> Result<(), String> {
    win::init()?;
    let monitor = Rc::new(monitor::Monitor::start()?);
    monitor::allow_talk_keys();
    transport::loopback_addr(&skyrush_client_core::owner::url(opts.addr))?;
    apps::prepare();
    loop {
        let end = serve(&rx, &ui, &flag, &opts, &monitor).unwrap_or_else(|e| {
            ui.send(ToUi::Broken(e));
            // Nothing works until the user tries again or changes a setting.
            loop {
                match rx.recv() {
                    Ok(ToWorker::Restart) => return End::Restart,
                    Ok(ToWorker::Quit) | Err(_) => return End::Quit,
                    Ok(_) => {}
                }
            }
        });
        if matches!(end, End::Quit) {
            return Ok(());
        }
        // What was said to the old brain is not for the new one.
        while let Ok(m) = rx.try_recv() {
            if m == ToWorker::Quit {
                return Ok(());
            }
        }
        ui.send(ToUi::Starting);
    }
}

/// One brain, from its start to its end.
fn serve(
    rx: &Receiver<ToWorker>,
    ui: &Ui,
    flag: &Arc<AtomicBool>,
    opts: &Options,
    monitor: &Rc<monitor::Monitor>,
) -> Result<End, String> {
    let mut brain = start_brain(opts)?;
    if let Some(b) = &brain.started {
        for note in b.notes() {
            super::log(|| format!("brain {note}"));
        }
    }
    let file: Option<PathBuf> = allowed::path();
    let mut agreed = allowed::load(&file);
    let who = recipients(&brain)?;
    let must_ask = if opts.practice {
        agreed.must_ask_to_look(&who)
    } else {
        agreed.must_ask(&who)
    };
    if must_ask {
        match ask(who.clone(), rx, ui) {
            Ok(true) => {}
            Ok(false) => return Err(lang(flag).no_consent().into()),
            Err(end) => return Ok(end),
        }
        agreed.add(&who);
        allowed::save(&file, &agreed);
    }
    // Practice plans what full access would do, and posts nothing.
    let full = agreed.full || opts.practice;
    let mut first = true;
    loop {
        let mut session = match connect(&brain, opts, ui, flag, monitor, full) {
            Ok(s) => s,
            Err(e) => {
                // The brain may have gone: say why, and start a new one.
                let why = brain.started.as_mut().and_then(|b| b.exited());
                super::log(|| format!("connect: {e} {why:?}"));
                if why.is_none() {
                    return Err(e);
                }
                drop(brain);
                brain = start_brain(opts)?;
                connect(&brain, opts, ui, flag, monitor, full)?
            }
        };
        if std::mem::take(&mut first) {
            ui.send(ToUi::Ready);
        }
        match converse(&mut session, rx, ui, flag) {
            Ok(End::Again) => {}
            Ok(end) => return Ok(end),
            Err(e) => {
                super::log(|| format!("session ended: {e}"));
                ui.send(ToUi::Problem(words::shorten(&e, 300)));
                drop(session);
                // Not in a tight loop when the brain keeps refusing.
                match rx.recv_timeout(Duration::from_millis(800)) {
                    Ok(ToWorker::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(End::Quit),
                    Ok(ToWorker::Restart) => return Ok(End::Restart),
                    _ => {}
                }
            }
        }
    }
}
