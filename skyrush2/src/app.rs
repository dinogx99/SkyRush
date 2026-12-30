//! The whole program: the face on the first thread, the ear and the worker on
//! their own, and what each of them says to the others.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::conductor::{Conductor, End, Heard, Out};
use crate::course::{Course, quiet};
use crate::ear::hearing::Hearing;
use crate::ear::{self, Mode, Route, Sound, Source};
use crate::eye::{Eye, Sight};
use crate::face::window::{Face, Seen, Touch};
use crate::face::speech::{Bubble, reading};
use crate::face::{HELLO, Look, Mood};
use crate::hand::open::Opener;
use crate::hand::{Hand, body::Body, sound::Player};
use crate::mind::{Mind, Turn};
use crate::mind::company::Company;
use crate::mind::engine::Engine;
use crate::mind::page;
use crate::mind::plan::Step;
use crate::mind::sense::{Order, Orders, Quick, Scene, Sense};
use crate::settings::{self, Settings, firm_of, in_arabic};
use crate::words::{fold, tokens};
use crate::world::Rect;
use crate::{reflex, vault};

/// What a trial puts in the place of the real mouse and microphone.
pub struct Parts {
    pub body: Box<dyn Body>,
    pub opener: Box<dyn Opener>,
    pub sound: Box<dyn Player>,
    pub source: Box<dyn Fn() -> Box<dyn Source> + Send>,
    /// The owner's folder, and the program's own in it.
    pub home: PathBuf,
    pub data: PathBuf,
    /// Watch for the owner's Esc.
    pub esc: bool,
    pub seen: Option<Seen>,
    /// Hears of everything that happens; for trials.
    pub told: Option<Box<dyn Fn(&Out) + Send + Sync>>,
}

struct App {
    look: Arc<Mutex<Look>>,
    born: Instant,
    mode: AtomicU8,
    stop: Arc<AtomicBool>,
    talking: Arc<AtomicBool>,
    /// The microphone is not wanted.
    deaf: Arc<AtomicBool>,
    tasks: Mutex<Sender<Order>>,
    say: Mutex<Sender<Heard>>,
    asides: Mutex<Sender<Order>>,
    /// Whole sentences on their way to be understood.
    thoughts: Mutex<Sender<Said>>,
    /// When the voice that is heard now began.
    begun: Mutex<Instant>,
    /// The sentence before, and when it was written down.
    before: Mutex<Option<(String, Instant)>>,
    /// Until then it listens without being called again.
    listens: AtomicU64,
    /// The settings the present mind was made with.
    made: Mutex<Option<Settings>>,
    mind: Arc<Turn>,
    /// Only one mind is made at a time.
    rising: Mutex<()>,
    /// Counts the changes of the settings.
    changes: AtomicU64,
    /// The file of the settings.
    chosen: PathBuf,
    /// Somebody needs the mind that did not start.
    wanted: AtomicBool,
    /// The work that runs, and the orders that come after it.
    work: Mutex<Option<Order>>,
    next: Mutex<VecDeque<Order>>,
    /// The order that was carried out last, and when it was over.
    last: Mutex<Option<(Order, Instant)>>,
    /// The work was stopped for the order that comes next.
    instead: AtomicBool,
    /// What Sky asked and waits to hear.
    asked: Mutex<String>,
    course: Arc<Course>,
    /// The X of the speech bubble was pressed.
    read: Arc<AtomicBool>,
    /// A sentence that broke off, and when.
    half: Mutex<Option<(String, Instant)>>,
    diary: PathBuf,
    told: Option<Box<dyn Fn(&Out) + Send + Sync>>,
}

/// A sentence, and when it began and came; without times when it was written.
struct Said {
    words: String,
    times: Option<(Instant, Instant)>,
}

/// So little between two sentences: the second may be the end of the first.
const BREATH: Duration = Duration::from_millis(1300);

/// So long the rest of a sentence is waited for.
const REST: Duration = Duration::from_millis(2600);

/// So long "I'm listening" is to be read; then only the round sky stays.
const READS: u64 = 6000;

fn number(m: Mode) -> u8 {
    [Mode::Asleep, Mode::Awake, Mode::Working, Mode::Asking].iter().position(|x| *x == m).unwrap_or(0) as u8
}

impl App {
    fn now(&self) -> u64 {
        self.born.elapsed().as_millis() as u64
    }
    fn mode(&self) -> Mode {
        [Mode::Asleep, Mode::Awake, Mode::Working, Mode::Asking][self.mode.load(Ordering::SeqCst) as usize]
    }
    fn set(&self, m: Mode) {
        self.mode.store(number(m), Ordering::SeqCst);
    }
    fn working(&self) -> bool {
        matches!(self.mode(), Mode::Working | Mode::Asking)
    }

    /// Show these words; gone after `ms`, if that is told.
    fn say(&self, mood: Mood, small: Option<&str>, text: &str, ms: Option<u64>) {
        let now = self.now();
        let mut l = self.look.lock().unwrap();
        l.turn(mood, now);
        if let Some(s) = small {
            l.small = s.into();
        }
        l.text = text.into();
        l.until = ms.map(|m| now + m);
    }

    /// More than a few words: in the bubble, beside what they are about.
    fn speak(&self, text: &str, about: Vec<Rect>) {
        let (at, scale) = crate::face::window::screen();
        let front = crate::eye::windows::seen().map(|s| s.front).unwrap_or_default();
        let ground = crate::eye::picture::behind(at, &front);
        let (now, long) = (self.now(), reading(text));
        let mut l = self.look.lock().unwrap();
        l.bubble = Some(Arc::new(Bubble { text: text.into(), about, ground, scale, born: now, until: now + long }));
    }

    fn write_down(&self, line: &str) {
        if !settings::now().diary {
            return;
        }
        // SAFETY: a plain question.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.diary) {
            let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{} {line}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds / 100);
        }
    }

    /// From now on it listens for a while without being called.
    fn stays(&self) {
        let long = settings::now().stays.parse().unwrap_or(30) * 1000;
        self.listens.store(self.now() + long, Ordering::SeqCst);
        if self.mode() == Mode::Asleep {
            self.set(Mode::Awake);
        }
    }

    /// Called by its name, its icon or its key.
    fn awake(&self) {
        self.write_down("Called");
        self.stays();
        if !self.working() {
            self.say(Mood::Listening, Some(""), "I’m listening", Some(READS));
        }
    }

    /// An order. One that comes while another is carried out is done after
    /// it, or takes its place.
    fn begin(&self, o: Order, instead: bool) {
        let mut next = self.next.lock().unwrap();
        let line = o.line().replace('"', "");
        if !self.working() {
            self.say(Mood::Thinking, Some(&line), "Thinking", None);
            self.set(Mode::Working);
            let _ = self.tasks.lock().unwrap().send(o);
        } else if instead {
            self.say(Mood::Thinking, Some(&line), "Thinking", None);
            *next = [o].into();
            self.instead.store(true, Ordering::SeqCst);
            self.stop.store(true, Ordering::SeqCst);
        } else {
            self.look.lock().unwrap().small = format!("{}: {line}", if in_arabic(&o.said) { "ثم" } else { "Then" });
            next.push_back(o);
        }
    }

    /// A whole sentence: what it means is found out beside everything else.
    fn means(&self, words: String, times: Option<(Instant, Instant)>) {
        if !self.working() {
            self.say(Mood::Thinking, Some(&words), "Thinking", None);
        }
        let _ = self.thoughts.lock().unwrap().send(Said { words, times });
    }

    /// "Draw me a …" and, after a breath, "circle": one sentence that the ear
    /// cut in two. Understood as one it takes the place of its first half.
    fn joins(&self, said: &Said, mind: &dyn Mind) -> bool {
        let w = &said.words;
        let was = self.before.lock().unwrap().take();
        *self.before.lock().unwrap() = said.times.map(|t| (w.clone(), t.1));
        let (Some((first, came)), Some((begun, _))) = (was, said.times) else { return false };
        let alone = reflex::ends(w) || reflex::yes(w) || reflex::no(w) || reflex::read(w).is_some();
        if begun.saturating_duration_since(came) > BREATH || tokens(&fold(w)).len() > 3 || tokens(&fold(&first)).len() < 2 || alone {
            return false;
        }
        let whole = format!("{} {w}", first.trim_end_matches(['.', '?', '!', '؟', '…', ' ']));
        let Some(Sense::Do(orders)) = mind.sense(&whole, &Scene { work: String::new(), asked: String::new(), ..self.scene() }) else { return false };
        let o = Order::of(&whole, &orders);
        self.write_down(&format!("Heard {whole:?} as one: {orders:?}"));
        *self.before.lock().unwrap() = Some((whole, Instant::now()));
        let runs = self.work.lock().unwrap().clone().filter(|n| self.working() && n.said == first);
        if runs.as_ref().is_none_or(|n| !n.same(&o)) {
            self.next.lock().unwrap().retain(|n| n.said != first);
            self.begin(o, runs.is_some());
        }
        self.stays();
        true
    }

    /// Belongs to the work that runs, or answers its question.
    fn adds(&self, w: String) {
        if self.mode() == Mode::Asking {
            self.set(Mode::Working);
        }
        let _ = self.say.lock().unwrap().send(Heard::Words(w));
    }

    fn scene(&self) -> Scene {
        let seen = crate::eye::windows::seen();
        let working = self.working();
        Scene {
            front: seen.as_ref().map(|s| s.front.title.clone()).unwrap_or_default(),
            others: seen.map(|s| s.others.into_iter().map(|o| o.title).collect()).unwrap_or_default(),
            work: self.work.lock().unwrap().as_ref().filter(|_| working).map(Order::line).unwrap_or_default(),
            before: self.course.lately(),
            asked: if self.mode() == Mode::Asking { self.asked.lock().unwrap().clone() } else { String::new() },
        }
    }

    /// Nothing moves before it is clear what was meant.
    fn understand(&self, said: Said, mind: Option<Arc<dyn Mind>>) {
        let mode = self.mode();
        if mode != Mode::Asking && mind.as_ref().is_some_and(|m| self.joins(&said, &**m)) {
            return;
        }
        let w = said.words;
        if self.wipes(&w) {
            return;
        }
        if mode == Mode::Asking && (reflex::yes(&w) || reflex::no(&w)) {
            return self.adds(w);
        }
        let begun = said.times.map(|t| t.0);
        let last = self.last.lock().unwrap().clone().map(|l| l.0);
        if reflex::again(&w)
            && let Some(o) = last.clone()
        {
            self.write_down(&format!("Heard {w:?}: once more {:?}", o.line()));
            return self.takes(o, false, None);
        }
        // Short orders that mean one thing need no mind.
        if mode != Mode::Asking
            && let Some(steps) = reflex::read(&w)
        {
            let quick: Vec<Quick> = steps.iter().filter_map(|s| if let Step::Quick(q) = s { Some(q.clone()) } else { None }).collect();
            if quick.len() == steps.len() || steps.iter().all(|s| matches!(s, Step::Key(_))) {
                self.write_down(&format!("Heard {w:?}: at once"));
                let task = if quick.is_empty() { w.clone() } else { String::new() };
                return self.takes(Order { said: w, steps: quick, task }, false, begun);
            }
        }
        let began = Instant::now();
        let scene = self.scene();
        let mut s = mind.as_ref().and_then(|m| m.sense(&w, &scene));
        // It would stop, and nobody spoke of that: then it is a new order,
        // understood as if nothing ran.
        if s == Some(Sense::Stop) && !reflex::ends(&w) {
            s = mind.and_then(|m| m.sense(&w, &Scene { work: String::new(), asked: String::new(), ..scene }));
        }
        let s = s.unwrap_or(if self.working() { Sense::More(w.clone()) } else { Sense::Do(Orders { task: w.clone(), ..Default::default() }) });
        // What was not said to Sky is nobody's business: it is not kept.
        self.write_down(&if s == Sense::Nothing { "Heard something that was not for me".into() } else { format!("Heard {w:?}: {s:?} ({} ms)", began.elapsed().as_millis()) });
        if s != Sense::Nothing {
            self.stays();
        }
        // The order itself is remembered when it is over, with its end.
        match &s {
            Sense::Nothing => {
                // It may still be what the next sentence is about.
                if tokens(&fold(&w)).len() > 2 {
                    self.course.said(&w);
                }
                if self.mode() == Mode::Awake {
                    self.say(Mood::Listening, Some(&w), "I’m listening", Some(READS));
                }
            }
            Sense::Note => {
                self.course.said(&w);
                if !self.working() {
                    self.say(Mood::Listening, Some(&w), if in_arabic(&w) { "معك، أكمل" } else { "I’m with you, go on" }, Some(READS));
                }
            }
            Sense::Stop if self.working() => self.stop.store(true, Ordering::SeqCst),
            Sense::Stop => self.say(Mood::Listening, Some(""), "Nothing is running", Some(2500)),
            Sense::Talk(t) => {
                self.course.add(format!("\"{}\" (Sky said: {})", quiet(&w), quiet(t)));
                if !self.working() {
                    self.look.lock().unwrap().small = w;
                }
                self.show(Out::Talk(t.clone()));
            }
            Sense::More(_) if self.working() => self.adds(w),
            Sense::More(t) => self.begin(Order { said: w, task: t.clone(), steps: Vec::new() }, false),
            // "Draw me a [what?]": the order has a hole. Asked, not guessed.
            Sense::Do(orders) if orders.task.contains('[') && !w.contains('[') => {
                self.course.said(&w);
                if !self.working() {
                    self.say(Mood::Listening, Some(&w), if in_arabic(&w) { "ماذا بالضبط؟" } else { "What exactly?" }, Some(READS));
                }
            }
            Sense::Do(orders) => {
                let mut o = Order::of(&w, orders);
                if o.steps.contains(&Quick::Again) {
                    let Some(l) = last.clone() else { return self.asks_back(&w, "ماذا أعيد؟", "What shall I do again?") };
                    o = l;
                }
                // Nothing is named: the thing pointed at before is meant, or
                // nobody knows what.
                if o.steps.is_empty() && reflex::draws_nothing(&o.task) {
                    match last.filter(|l| matches!(l.steps.last(), Some(Quick::Show(_)))) {
                        Some(l) => o = l,
                        None => return self.asks_back(&w, "ماذا أرسم؟", "What shall I draw?"),
                    }
                }
                if o.steps.is_empty() && reflex::vague(&w, &o.task) {
                    let heard = w.trim_end_matches(['.', '!']);
                    return self.asks_back(&w, &format!("سمعت «{heard}». ماذا أفعل؟"), &format!("I heard “{heard}”. What shall I do?"));
                }
                self.takes(o, orders.instead || reflex::denies(&w), begun);
            }
        }
    }

    /// An order that says too little is asked about, never guessed; beside a
    /// work that runs it is not worth a question.
    fn asks_back(&self, heard: &str, arabic: &str, english: &str) {
        self.course.said(heard);
        if !self.working() {
            let t = if in_arabic(heard) { arabic } else { english };
            self.write_down(&format!("Asked back: {t}"));
            self.say(Mood::Listening, Some(""), t, Some(READS));
        }
    }

    /// An order that is understood: when it is done, beside what runs, after
    /// it or in its place. `begun`: when its sentence began.
    fn takes(&self, o: Order, instead: bool, begun: Option<Instant>) {
        // They were still saying it when the same was done already.
        if begun.is_some_and(|b| self.last.lock().unwrap().as_ref().is_some_and(|(l, end)| *end > b && l.same(&o))) {
            return self.write_down("That was done while it was said");
        }
        let now = self.work.lock().unwrap().clone().filter(|_| self.working());
        let Some(now) = now else { return self.begin(o, false) };
        let queued = self.next.lock().unwrap().iter().any(|n| n.same(&o));
        match (now.steps.last(), o.steps.as_slice()) {
            // "Slower": the page moves already.
            (Some(Quick::Scroll { down: a, slowly: true }), [Quick::Scroll { down: b, .. }]) if a == b && now.endless() => self.adds(o.said),
            // The same once more, because it took long.
            _ if now.same(&o) || (queued && !instead) => {}
            // Nobody waits for silence until a letter is written.
            (_, s) if !instead && o.task.is_empty() && s.iter().all(Quick::sounds) => {
                let _ = self.asides.lock().unwrap().send(o);
            }
            _ => self.begin(o, instead || now.endless() || self.mode() == Mode::Asking),
        }
    }

    /// Words from the microphone or from the text box.
    fn hear(self: &Arc<Self>, words: &str, written: bool) {
        let half = self.half.lock().unwrap().take().map(|h| h.0);
        let words = half.map_or(words.to_string(), |h| format!("{h} {words}"));
        let mode = if written && self.mode() == Mode::Asleep { Mode::Awake } else { self.mode() };
        let times = (!written).then(|| (*self.begun.lock().unwrap(), Instant::now()));
        if wants_settings(&words) {
            self.look.lock().unwrap().panel = true;
            return;
        }
        match ear::route(&words, mode) {
            Route::Ignore => {}
            Route::Wake => self.awake(),
            Route::Sleep => {
                self.write_down("Asleep, as it was told");
                self.set(Mode::Asleep);
                self.look.lock().unwrap().shown = false;
            }
            Route::Stop => self.stop.store(true, Ordering::SeqCst),
            // "I want you to…" while it works: the rest belongs to it.
            Route::Add(w) if mode == Mode::Working && !written && ear::unfinished(&w) => {
                let at = Instant::now();
                *self.half.lock().unwrap() = Some((w, at));
                self.later(at);
            }
            Route::Add(w) => self.means(w, times),
            Route::Task(w) if !written && ear::unfinished(&w) => {
                self.stays();
                self.say(Mood::Listening, Some(""), &format!("{w}…"), Some(READS));
                let at = Instant::now();
                *self.half.lock().unwrap() = Some((w, at));
                self.later(at);
            }
            Route::Task(w) => self.means(w, times),
        }
    }

    /// Nobody finished the sentence: then it is taken as it is.
    fn later(self: &Arc<Self>, at: Instant) {
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(REST);
            while me.talking.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let half = me.half.lock().unwrap().take_if(|h| h.1 == at);
            if let Some((w, _)) = half {
                me.means(w, None);
            }
        });
    }

    /// What the conductor tells, for the eyes of the owner.
    fn show(&self, o: Out) {
        if let Some(t) = &self.told {
            t(&o);
        }
        self.write_down(&format!("{o:?}"));
        let big = |s: &str| {
            let mut c = s.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        };
        // What Sky said is over when something is done again.
        if matches!(o, Out::Task(_) | Out::Doing(_) | Out::Asks(_) | Out::Stopped) {
            self.look.lock().unwrap().bubble = None;
        }
        let spoken = |t: &str| self.look.lock().unwrap().bubble.as_ref().is_some_and(|b| b.text == t);
        match o {
            Out::Shows(t, about) => {
                self.speak(&t, about);
                if self.working() {
                    self.say(Mood::Waiting, Some(""), "", None);
                }
            }
            Out::Task(t) => self.say(Mood::Thinking, Some(&t.replace('"', "")), "Thinking", None),
            Out::Talk(t) => {
                self.speak(&t, Vec::new());
                if !self.working() {
                    self.say(Mood::Done, Some(""), "", Some(reading(&t)));
                }
            }
            Out::Trouble(_) => {}
            Out::Thinking => {
                let mut l = self.look.lock().unwrap();
                l.turn(Mood::Thinking, self.born.elapsed().as_millis() as u64);
                l.text = "Thinking".into();
            }
            Out::Aim(a) => self.say(Mood::Thinking, None, &big(&a), None),
            Out::Doing(d) => self.say(Mood::Doing, None, &big(&d), None),
            Out::Waiting(w) => self.say(Mood::Waiting, None, &big(&w), None),
            Out::Added(w) => {
                let mut l = self.look.lock().unwrap();
                l.small = format!("+ {w}");
            }
            Out::Asks(q) => {
                *self.asked.lock().unwrap() = q.clone();
                self.set(Mode::Asking);
                self.say(Mood::Asking, None, &q, None);
            }
            // An answer stays as long as it takes to read it.
            Out::Done(d) if spoken(&d) || d.chars().count() > 70 => {
                if !spoken(&d) {
                    self.speak(&d, Vec::new());
                }
                self.say(Mood::Done, Some(""), "", Some(reading(&d)));
            }
            Out::Done(d) => self.say(Mood::Done, None, &d, Some(3500 + d.chars().count() as u64 * 70)),
            Out::Failed(d) => self.say(Mood::Failed, None, &d, Some(5000 + d.chars().count() as u64 * 70)),
            // Another order takes its place: that one is shown.
            Out::Stopped if self.instead.load(Ordering::SeqCst) => {}
            Out::Stopped => self.say(Mood::Listening, Some(""), "Stopped", Some(2500)),
        }
    }

    /// Looks whether it is time to go; called with every picture.
    fn tick(&self) {
        let now = self.now();
        let mut l = self.look.lock().unwrap();
        if self.talking.load(Ordering::SeqCst) {
            if let Some(u) = &mut l.until {
                *u = (*u).max(now + 1500);
            }
            if self.mode() == Mode::Awake {
                self.listens.fetch_max(now + 4000, Ordering::SeqCst);
            }
        }
        if l.ink.as_ref().is_some_and(|i| i.until <= now) {
            l.ink = None;
        }
        if l.bubble.as_ref().is_some_and(|b| b.until <= now) {
            l.bubble = None;
        }
        // The words are read: the round sky stays as long as it listens.
        let listens = self.listens.load(Ordering::SeqCst);
        if l.until.is_some_and(|u| u < now) && self.mode() == Mode::Awake && now < listens {
            l.turn(Mood::Listening, now);
            (l.small, l.text) = Default::default();
            l.until = Some(listens);
            return;
        }
        if l.until.is_some_and(|u| u < now) {
            l.shown = !settings::now().hides;
            l.until = None;
            if l.shown {
                l.turn(Mood::Listening, now);
                (l.small, l.text) = Default::default();
            }
            if self.mode() == Mode::Awake {
                self.set(Mode::Asleep);
                drop(l);
                self.write_down("Asleep until it is called");
            }
        }
    }

    /// "Clear the drawing": what Sky drew over the screen goes.
    fn wipes(&self, w: &str) -> bool {
        if self.working() || !reflex::wipes(w) || self.look.lock().unwrap().ink.take().is_none() {
            return false;
        }
        self.stays();
        self.show(Out::Done(if in_arabic(w) { "مسحتها" } else { "Wiped away" }.into()));
        true
    }
}

/// "Sky, open your settings": its own, not those of Windows.
fn wants_settings(said: &str) -> bool {
    let f = fold(said);
    let own = ["your settings", "sky settings", "skyrush settings", "settings of sky", "اعداداتك", "اعدادات سكاي", "اعدادات البرنامج ديالك"];
    tokens(&f).len() <= 7 && own.iter().any(|o| f.contains(&fold(o)))
}

fn hello() -> &'static str {
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400);
    HELLO[day as usize % HELLO.len()]
}

/// The ear: hears until the program ends.
fn hears(app: Arc<App>, source: Box<dyn Fn() -> Box<dyn Source> + Send>) {
    let h = match Hearing::start().and_then(|h| h.ready().map(|_| h)) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            app.write_down(&format!("no ear: {e}"));
            return app.say(Mood::Failed, Some("I cannot hear"), "Ctrl+Shift+Space to write to me", Some(9000));
        }
    };
    let mut told = false;
    loop {
        if app.deaf.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let (me, hear) = (app.clone(), h.clone());
        let lost = Arc::new(Mutex::new(None));
        let to = lost.clone();
        ear::listen(source(), Arc::new(move |p: &[i16]| hear.words(p)), app.deaf.clone(), app.talking.clone(), move |s| match s {
            Sound::Level(v) => {
                let mut l = me.look.lock().unwrap();
                l.voice = l.voice * 0.7 + v * 0.3;
            }
            Sound::Words(w) => me.hear(&w, false),
            Sound::Deaf(e) => *to.lock().unwrap() = Some(e),
            Sound::Begun => *me.begun.lock().unwrap() = Instant::now(),
            Sound::Nothing => {}
        });
        if let Some(e) = lost.lock().unwrap().take() {
            app.write_down(&format!("deaf: {e}"));
            if !std::mem::replace(&mut told, true) && !app.working() {
                app.say(Mood::Failed, Some("I find no microphone"), "Ctrl+Shift+Space to write to me", Some(7000));
            }
            std::thread::sleep(Duration::from_secs(10));
        } else {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// The mind the owner chose: a model on this computer, or a company's.
fn made(s: &Settings) -> Result<Arc<dyn Mind>, String> {
    if firm_of(&s.company).is_some() {
        // Nothing is asked of a company before the owner says something.
        return Ok(Arc::new(Company::chosen(s)?));
    }
    let e = Engine::start()?;
    e.ready()?;
    e.warm(page::RULES);
    let _ = e.sense("hello", &Scene::default());
    Ok(Arc::new(e))
}

fn mind(app: &App) -> bool {
    let _one = app.rising.lock().unwrap();
    if app.mind.now().is_some_and(|m| m.alive()) {
        return true;
    }
    app.mind.set(None);
    let wants = settings::now();
    let note = |t: &str, bad: bool| {
        let mut l = app.look.lock().unwrap();
        (l.note, l.bad) = (t.into(), bad);
    };
    note("My mind is on its way…", false);
    match made(&wants) {
        Ok(m) => {
            *app.made.lock().unwrap() = Some(wants);
            app.write_down(&format!("mind: {}", m.name()));
            note(&format!("I think with {}", m.name()), false);
            app.mind.set(Some(m));
            true
        }
        Err(e) => {
            app.write_down(&format!("no mind: {e}"));
            note(&e, true);
            app.say(Mood::Failed, Some("My mind did not start"), &e, Some(20_000));
            false
        }
    }
}

/// The owner changed something in the settings.
fn changed(app: &Arc<App>, s: Settings) {
    let was = settings::now();
    settings::set(s.clone());
    if let Err(e) = s.save(&app.chosen) {
        app.write_down(&format!("the settings are not kept: {e}"));
    }
    if s.hides != was.hides && !app.working() {
        app.say(Mood::Listening, Some(""), "", Some(1500));
    }
    if !s.thinks_like(&was) {
        other_mind(app);
    }
}

/// Another mind takes the place, when the work that runs is over and nothing
/// was changed again for a moment.
fn other_mind(app: &Arc<App>) {
    let (me, mine) = (app.clone(), app.changes.fetch_add(1, Ordering::SeqCst) + 1);
    std::thread::spawn(move || {
        let latest = || me.changes.load(Ordering::SeqCst) == mine;
        std::thread::sleep(Duration::from_millis(900));
        while me.working() && latest() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if latest() {
            // The old one gives its memory back first; if one is still on
            // its way it is waited for.
            drop(me.rising.lock().unwrap());
            // Chosen back and forth: the one that is there is the one wanted.
            let same = me.made.lock().unwrap().as_ref().is_some_and(|m| m.thinks_like(&settings::now()));
            if !same {
                me.mind.set(None);
            }
            mind(&me);
        }
    });
}

/// Tries the key, without an order and without cost.
fn checks(app: &Arc<App>) {
    let me = app.clone();
    std::thread::spawn(move || {
        let note = |t: String, bad: bool| {
            let mut l = me.look.lock().unwrap();
            (l.note, l.bad) = (t, bad);
        };
        note("Knocking…".into(), false);
        match Company::chosen(&settings::now()).and_then(|c| c.check()) {
            Ok(t) => note(t, false),
            Err(e) => note(e, true),
        }
    });
}

/// Understands one sentence after the other, also while the hand works.
fn understands(app: Arc<App>, thoughts: Receiver<Said>) {
    while let Ok(w) = thoughts.recv() {
        let began = Instant::now();
        let mind = loop {
            let m = app.mind.now();
            if m.is_some() || began.elapsed() > Duration::from_secs(60) {
                break m;
            }
            app.wanted.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(80));
        };
        if mind.is_none() {
            app.say(Mood::Failed, Some("My mind did not start"), "I could not understand that", Some(6000));
            continue;
        }
        app.understand(w, mind);
    }
}

struct Worker {
    sound: Box<dyn Player>,
    body: Box<dyn Body>,
    opener: Box<dyn Opener>,
    home: PathBuf,
    esc: bool,
}

/// Eye, mind and hand: one task after the other.
fn works(app: Arc<App>, w: Worker, (tasks, asides): (Receiver<Order>, Receiver<Order>), ears: Receiver<Heard>) {
    let eye = match Eye::open() {
        Ok(e) => Arc::new(e),
        Err(e) => return app.say(Mood::Failed, Some("I cannot see the screen"), &e, Some(20_000)),
    };
    while !mind(&app) {
        // The card may be full now and free later: a new request tries again,
        // or the owner chooses another mind.
        app.set(Mode::Asleep);
        app.wanted.store(false, Ordering::SeqCst);
        while !app.wanted.load(Ordering::SeqCst) && app.mind.now().is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    if !app.working() {
        app.say(Mood::Listening, Some(""), hello(), Some(4500));
    }
    let see: Arc<dyn Sight> = eye.clone();
    let shows = app.clone();
    let hand = Hand::new(w.body, see.clone(), app.stop.clone(), Box::new(move |a| {
        let now = shows.now();
        shows.look.lock().unwrap().aims(a, now);
    }));
    let outs = app.clone();
    let mut con = Conductor { dealt: String::new(), sight: see, mind: app.mind.clone(), hand, opener: w.opener, sound: w.sound, ears, asides, talking: app.talking.clone(), out: Box::new(move |o| outs.show(o)), home: w.home, read: app.read.clone(), course: app.course.clone(), last: None, was: None };
    let mut next: Option<Order> = None;
    loop {
        let Some(task) = next.take().or_else(|| tasks.recv().ok()) else { return };
        app.set(Mode::Working);
        *app.work.lock().unwrap() = Some(task.clone());
        if !app.mind.alive() {
            app.say(Mood::Rising, Some(&task.line()), "Waking my mind again", None);
            if !mind(&app) {
                app.set(Mode::Awake);
                continue;
            }
        }
        eye.wake(true);
        if w.esc {
            let me = app.clone();
            std::thread::spawn(move || crate::hand::real::watch(&me.stop, || me.working()));
        }
        let end = con.run(task.clone());
        eye.wake(false);
        *app.last.lock().unwrap() = Some((task, Instant::now()));
        next = {
            let mut n = app.next.lock().unwrap();
            // Stopped by the owner: what was to come after it too.
            if end == End::Stopped && !app.instead.swap(false, Ordering::SeqCst) {
                n.clear();
            }
            if n.is_empty() {
                app.set(Mode::Awake);
                app.stays();
            }
            n.pop_front()
        };
        // Said in the last moment, when the work was already over.
        con.aside();
        let late: Vec<Heard> = con.ears.try_iter().collect();
        if next.is_none() && matches!(end, End::Done(_) | End::Failed(_)) {
            late.into_iter().for_each(|h| if let Heard::Words(w) = h { app.means(w, None) });
        }
    }
}

/// Runs until the owner ends it.
pub fn run(parts: Parts) -> Result<(), String> {
    std::fs::create_dir_all(&parts.data).map_err(|e| format!("{}: {e}", parts.data.display()))?;
    let diary = parts.data.join("diary.txt");
    // Only the last part of the diary is kept.
    if std::fs::metadata(&diary).is_ok_and(|m| m.len() > 300_000)
        && let Ok(all) = std::fs::read(&diary)
    {
        let _ = std::fs::write(&diary, &all[all.len() - 100_000..]);
    }
    let allowed = parts.data.join("allowed");
    let chosen = parts.data.join("settings.json");
    settings::set(Settings::load(&chosen));
    let look: Arc<Mutex<Look>> = Default::default();
    let born = Instant::now();
    let ((tasks, to_do), (aside, asides), (say, ears), (thoughts, to_think)) = (channel(), channel(), channel(), channel());
    let app = Arc::new(App { look: look.clone(), born, mode: AtomicU8::new(number(Mode::Asleep)), stop: Default::default(), talking: Default::default(), deaf: Default::default(), tasks: Mutex::new(tasks), say: Mutex::new(say), asides: Mutex::new(aside), half: Mutex::new(None), diary, told: parts.told, thoughts: Mutex::new(thoughts), begun: Mutex::new(born), before: Default::default(), listens: Default::default(), made: Default::default(), mind: Default::default(), rising: Default::default(), changes: Default::default(), chosen, wanted: Default::default(), work: Default::default(), next: Default::default(), last: Default::default(), asked: Default::default(), instead: Default::default(), course: Default::default(), read: Default::default() });
    let me = app.clone();
    let (source, worker) = (parts.source, Worker { sound: parts.sound, body: parts.body, opener: parts.opener, home: parts.home, esc: parts.esc });
    let mut start = Some(move || {
        me.say(Mood::Rising, Some(""), "Rising…", None);
        let ear = me.clone();
        std::thread::spawn(move || hears(ear, source));
        let thinks = me.clone();
        std::thread::spawn(move || understands(thinks, to_think));
        std::thread::spawn(move || works(me, worker, (to_do, asides), ears));
    });
    // Nothing looks, listens or acts before the owner has allowed it once.
    let ask = !allowed.is_file();
    if !ask {
        start.take().unwrap()();
    }
    let me = app.clone();
    let face = Face { look, born, ask, seen: parts.seen };
    let r = face.run(move |t| {
        let Some(t) = t else {
            me.tick();
            return true;
        };
        match t {
            Touch::Allow(false) | Touch::Quit => return false,
            Touch::Allow(true) => {
                let _ = std::fs::write(&allowed, "The owner allowed SkyRush 2 to see the screen, to hear and to use mouse and keyboard.\n");
                if let Some(s) = start.take() {
                    s();
                }
            }
            Touch::Typed(w) => me.hear(&w, true),
            Touch::Answer(yes) => {
                me.set(Mode::Working);
                let _ = me.say.lock().unwrap().send(Heard::Words(if yes { "yes" } else { "no" }.into()));
            }
            Touch::Microphone(on) => {
                me.deaf.store(!on, Ordering::SeqCst);
                me.say(Mood::Listening, Some(""), if on { "I’m listening" } else { "Ears closed. Ctrl+Shift+Space to write." }, Some(3500));
            }
            Touch::Called => me.awake(),
            Touch::Settings(s) => changed(&me, *s),
            Touch::Key(firm, key) => {
                match key {
                    Some(k) => {
                        if let Err(e) = vault::keep(&firm, &k) {
                            let mut l = me.look.lock().unwrap();
                            (l.note, l.bad) = (format!("Windows did not keep the key: {e}"), true);
                        }
                    }
                    None => vault::forget(&firm),
                }
                if settings::now().company == firm {
                    other_mind(&me);
                }
            }
            Touch::Check => checks(&me),
            Touch::Read => {
                me.read.store(true, Ordering::SeqCst);
                me.look.lock().unwrap().bubble = None;
            }
        }
        true
    });
    app.stop.store(true, Ordering::SeqCst);
    // A key that is down comes up before the program is gone.
    std::thread::sleep(Duration::from_millis(250));
    r.map_err(|e| e.message())
}
