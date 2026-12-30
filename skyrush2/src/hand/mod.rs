//! The hand, with a pointer of its own: the owner's mouse stays theirs. It
//! never presses a place, it presses a thing: looked up again in
//! the newest world, followed while the pointer is on its way, and asked of
//! Windows once more in the moment before the button goes down.

pub mod body;
pub mod files;
pub mod keys;
pub mod open;
pub mod own;
pub mod owner;
pub mod real;
pub mod sound;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::eye::{Act, Sight, Under, windows as win};
use crate::guard::{self, Verdict};
use crate::words::fold;
use crate::world::{Found, Mark, Rect, Role, World};
use body::{Body, Tap};

/// Why a step was not done. Each is told to the mind in its own words.
#[derive(Debug, Clone, PartialEq)]
pub enum Miss {
    Gone(String),
    Unclear(String, usize),
    Off(String),
    Covered(String, String),
    Refused(String, &'static str),
    /// To be done only after the user's yes.
    NeedsYes(String, &'static str),
    NotWritten(String, String),
    /// The owner wrote into the same field; what it holds now.
    Owner(String, String),
    Stopped,
    Failed(String),
}

impl Miss {
    pub fn told(&self) -> String {
        match self {
            Miss::Gone(n) => format!("\"{n}\" is not on the screen any more"),
            Miss::Unclear(n, k) => format!("there are {k} things called \"{n}\": use the number"),
            Miss::Off(n) => format!("\"{n}\" cannot be pressed now"),
            Miss::Covered(n, o) if o.is_empty() => format!("something lies over \"{n}\""),
            Miss::Covered(n, o) => format!("\"{o}\" lies over \"{n}\""),
            Miss::Refused(n, why) => format!("\"{n}\" was not pressed: {why}, and the owner did not ask for that"),
            Miss::NeedsYes(n, why) => format!("\"{n}\" needs the owner's yes: {why}"),
            Miss::NotWritten(n, v) if v.is_empty() => format!("the text did not get into \"{n}\""),
            Miss::NotWritten(n, v) => format!("\"{n}\" holds something else now: \"{}\"", v.chars().take(80).collect::<String>()),
            Miss::Owner(n, v) => format!("the owner wrote into \"{n}\" with their own hands meanwhile. Keep their words and add only what is still missing. It holds now: \"{}\"", v.chars().take(300).collect::<String>()),
            Miss::Stopped => "the owner stopped it".into(),
            Miss::Failed(e) => e.clone(),
        }
    }
}

/// What the face draws of the hand.
#[derive(Debug, Clone, PartialEq)]
pub enum Aim {
    /// The thing that will be pressed.
    At(Rect),
    /// The pointer is here now.
    Way(i32, i32),
    Press(i32, i32),
    Type(Rect),
    /// Something is drawn over the screen, in this place.
    Sheet(Rect),
    /// The pen of Sky is here; its colour, and whether a new line begins.
    Ink(u32, i32, i32, bool),
    /// Words written over the screen: colour, place, the words, and how many
    /// letters of them are there already.
    Word(u32, Rect, String, usize),
    /// A marker drawn over this; new or grown.
    Light(Rect, bool),
    /// All that was drawn over the screen goes.
    Wipe,
    Away,
}

/// What came of a step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Did {
    /// Something on the screen is different now.
    pub changed: bool,
    /// It was so already: nothing had to be done.
    pub there: bool,
}

impl Did {
    pub fn new(changed: bool) -> Did {
        Did { changed, there: false }
    }
    pub fn already() -> Did {
        Did { changed: false, there: true }
    }
}

pub struct Hand {
    pub body: Box<dyn Body>,
    pub sight: Arc<dyn Sight>,
    /// Set from any thread: everything ends at once.
    pub stop: Arc<AtomicBool>,
    pub show: Box<dyn Fn(Aim) + Send>,
    /// The last window that told what lies under a point.
    tells: isize,
}

/// So long an answer to a press is waited for.
const ANSWER: Duration = Duration::from_millis(1100);
/// So long a button that is grey may take until it can be pressed.
const GREY: Duration = Duration::from_millis(3000);

/// Where a thing may be pressed, best first: the middle, then beside it.
fn spots(r: &Rect) -> [(i32, i32); 5] {
    let (mx, my) = r.middle();
    let (qw, qh) = (r.w / 4, r.h / 4);
    [(mx, my), (r.x + qw, my), (r.x + r.w - qw - 1, my), (mx, r.y + qh), (mx, r.y + r.h - qh - 1)]
}

impl Hand {
    pub fn new(body: Box<dyn Body>, sight: Arc<dyn Sight>, stop: Arc<AtomicBool>, show: Box<dyn Fn(Aim) + Send>) -> Hand {
        Hand { body, sight, stop, show, tells: 0 }
    }

    fn halted(&self) -> Result<(), Miss> {
        if self.stop.load(Ordering::SeqCst) { Err(Miss::Stopped) } else { Ok(()) }
    }

    /// The thing as it is now; one that is grey gets a moment.
    fn find(&self, m: &Mark) -> Result<(Arc<World>, Mark), Miss> {
        let began = Instant::now();
        let mut w = self.sight.fresh();
        loop {
            self.halted()?;
            let miss = match w.find(m) {
                Found::Here(t) if t.enabled => {
                    let now = Mark::of(t, &w);
                    return Ok((w, now));
                }
                Found::Here(_) => Miss::Off(m.name.clone()),
                Found::Unclear(n) => Miss::Unclear(m.name.clone(), n),
                Found::Gone => Miss::Gone(m.name.clone()),
            };
            // What is redrawn is away for a blink only.
            let patience = if matches!(miss, Miss::Off(_)) { GREY } else { Duration::from_millis(350) };
            if began.elapsed() > patience {
                return Err(miss);
            }
            if let Some(n) = self.sight.next(w.seq, Duration::from_millis(80)) {
                w = n;
            }
        }
    }

    /// The owner's hands go first.
    fn yields(&self) -> Result<(), Miss> {
        if owner::rests() {
            return Ok(());
        }
        (self.show)(Aim::Away);
        if owner::wait(|| self.stop.load(Ordering::SeqCst)) { Ok(()) } else { Err(Miss::Stopped) }
    }

    /// The pointer on the thing, as it is after the owner's last touch.
    fn reach(&mut self, m: &Mark) -> Result<(Arc<World>, Mark, (i32, i32)), Miss> {
        loop {
            self.yields()?;
            let moment = owner::now();
            let r = self.goes(m);
            if !owner::since(moment) {
                return r;
            }
        }
    }

    /// Bring the pointer on the thing and make sure that it is the thing.
    fn goes(&mut self, m: &Mark) -> Result<(Arc<World>, Mark, (i32, i32)), Miss> {
        let mut over = String::new();
        for turn in 0..4 {
            let (_, now) = self.find(m)?;
            (self.show)(Aim::At(now.at));
            let spot = spots(&now.at)[if over.is_empty() { 0 } else { turn.min(4) }];
            let sight = self.sight.clone();
            let mut last = now.at;
            // While the pointer is on its way the thing may move: it follows.
            let show = &self.show;
            let mut follow = |at: (i32, i32)| {
                show(Aim::Way(at.0, at.1));
                match sight.now().find(&now) {
                    Found::Here(t) if t.at != last => {
                        let d = (t.at.middle().0 - last.middle().0, t.at.middle().1 - last.middle().1);
                        last = t.at;
                        Some(d)
                    }
                    _ => None,
                }
            };
            let at = self.body.glide(spot, &mut follow, &self.stop).map_err(miss)?;
            self.halted()?;
            let (w, there) = self.find(m)?;
            // It runs: a press would come too late. Things stop after a moment.
            if there.at != last {
                self.stands(m)?;
                continue;
            }
            if !there.at.holds(at.0, at.1) {
                continue;
            }
            let mut under = self.sight.under(at.0, at.1, &there);
            for _ in 0..6 {
                if under != Under::Page {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20)); // a page tells it at the second time
                under = self.sight.under(at.0, at.1, &there);
            }
            match under {
                // What is written later in the window lies on top.
                Under::Page | Under::Behind => {
                    let top = w.things.iter().rposition(|t| t.id == there.id).unwrap_or(0) + 1;
                    match w.things[top..].iter().find(|t| t.at.holds(at.0, at.1) && !t.frame) {
                        Some(t) => over = if t.name.is_empty() { "something".into() } else { t.name.clone() },
                        // This window named the thing itself before: so something
                        // without a name lies here.
                        None if under == Under::Page && self.tells == w.window.handle => over = "something".into(),
                        None => return Ok((w, there, at)),
                    }
                }
                Under::It => {
                    self.tells = w.window.handle;
                    return Ok((w, there, at));
                }
                Under::Unknown => return Ok((w, there, at)),
                // It got another number meanwhile, or a picture of the same
                // name lies in it: what is there is what was meant.
                Under::Other(o) if !o.is_empty() && fold(&o) == fold(&there.name.chars().take(60).collect::<String>()) => return Ok((w, there, at)),
                Under::Other(o) => over = if o.is_empty() { "something".into() } else { o },
            }
        }
        (self.show)(Aim::Away);
        if over.is_empty() { Err(Miss::Failed(format!("\"{}\" does not stand still", m.name))) } else { Err(Miss::Covered(m.name.clone(), over)) }
    }

    /// Until the thing has stood in one place for a moment.
    fn stands(&self, m: &Mark) -> Result<(), Miss> {
        let (began, mut since) = (Instant::now(), Instant::now());
        let mut last = Rect::default();
        while since.elapsed() < Duration::from_millis(180) && began.elapsed() < Duration::from_secs(4) {
            self.halted()?;
            if let Found::Here(t) = self.sight.fresh().find(m)
                && t.at != last
            {
                (last, since) = (t.at, Instant::now());
                (self.show)(Aim::At(last));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Ok(())
    }

    /// Did the screen answer?
    fn answer(&self, before: &World, wait: Duration) -> Did {
        let began = Instant::now();
        let mut seq = before.seq;
        while let Some(left) = wait.checked_sub(began.elapsed()) {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            match self.sight.next(seq, left.min(Duration::from_millis(100))) {
                Some(w) if w.differs(before) => return Did::new(true),
                Some(w) => seq = w.seq,
                None => {}
            }
        }
        Did::new(false)
    }

    fn allowed(&self, m: &Mark, said: &str, sure: bool) -> Result<(), Miss> {
        let title = self.sight.now().window.title.clone();
        // A tab only comes to the front, whatever the page in it is called.
        match if m.role == Role::Tab { Verdict::Go } else { guard::may(&m.name, said, &title) } {
            Verdict::No(why) => Err(Miss::Refused(m.name.clone(), why)),
            Verdict::Ask(why) if !sure => Err(Miss::NeedsYes(m.name.clone(), why)),
            _ => Ok(()),
        }
    }

    /// The other button of the mouse, or two presses at once.
    pub fn tap(&mut self, m: &Mark, how: Tap, said: &str, sure: bool) -> Result<Did, Miss> {
        // The right button only opens a menu.
        if how == Tap::Twice {
            self.allowed(m, said, sure)?;
        }
        let (before, _, at) = self.reach(m)?;
        (self.show)(Aim::Press(at.0, at.1));
        win::acts();
        // Where no message is heard it goes by the name of the thing; the
        // mouse of the owner is not touched.
        if self.body.hears(at) {
            self.body.tap(at, how).map_err(Miss::Failed)?;
        } else if !self.sight.act(m, if how == Tap::Right { &Act::Menu } else { &Act::Press }) {
            return Err(Miss::Failed(format!("\"{}\" does not take that: press it, then use a key (enter opens, shift+f10 is its menu)", m.name)));
        }
        Ok(self.answer(&before, ANSWER))
    }

    /// Take a thing and let it go on another one. `borrow`: with the mouse of
    /// the owner, who said yes to it.
    pub fn carry(&mut self, m: &Mark, to: &Mark, said: &str, sure: bool, borrow: bool) -> Result<Did, Miss> {
        self.allowed(m, said, sure)?;
        self.allowed(to, said, sure)?;
        self.find(to)?;
        let (before, _, at) = self.reach(m)?;
        let (_, there) = self.find(to)?;
        if there.at.holds(at.0, at.1) && there.at.w <= m.at.w {
            return Err(Miss::Failed(format!("\"{}\" lies on \"{}\" already", m.name, to.name)));
        }
        (self.show)(Aim::Press(at.0, at.1));
        (self.show)(Aim::At(there.at));
        win::acts();
        let (show, stop) = (&self.show, &self.stop);
        let (to, mut way) = (there.at.middle(), |p: (i32, i32)| show(Aim::Way(p.0, p.1)));
        if borrow {
            self.body.borrow(at, to, &mut way, stop).map_err(miss)?;
        } else if self.body.hears(at) {
            self.body.drag(&[at, to], &mut way, stop).map_err(miss)?;
        } else {
            return Ok(Did::new(false));
        }
        Ok(self.answer(&before, ANSWER))
    }

    /// A slider to this number of its own scale.
    pub fn slide(&mut self, m: &Mark, to: f64) -> Result<Did, Miss> {
        let (before, _, _) = self.reach(m)?;
        win::acts();
        if !self.sight.act(m, &Act::Slide(to)) {
            return Err(Miss::Failed(format!("\"{}\" does not take a number: press it and use the arrow keys", m.name)));
        }
        // What a slider answers is its own number.
        let state = |w: &World| if let Found::Here(t) = w.find(m) { t.state.clone() } else { String::new() };
        let (was, began) = (state(&before), Instant::now());
        while state(&self.sight.fresh()) == was {
            if began.elapsed() > Duration::from_millis(400) {
                return Ok(Did::new(false));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(Did::new(true))
    }

    /// Mark a passage of the text in front, as with the mouse.
    pub fn select(&mut self, words: &str) -> Result<Did, Miss> {
        self.halted()?;
        self.yields()?;
        let w = self.sight.fresh();
        let Some(at) = self.sight.select(w.window.handle, words) else {
            return Err(Miss::Failed(format!("the passage \"{}\" is not in a text here", words.chars().take(60).collect::<String>())));
        };
        if !at.empty() {
            (self.show)(Aim::At(at));
            self.over((at.x + at.w, at.y + at.h / 2))?;
        }
        Ok(Did::new(true))
    }

    /// Words over the screen, letter by letter.
    pub fn word(&mut self, words: &str, at: Rect, colour: u32) -> Result<(), Miss> {
        let n = words.chars().count().max(1);
        for i in 1..=n {
            self.halted()?;
            (self.show)(Aim::Way(at.x + at.w * i as i32 / n as i32, at.y + at.h));
            (self.show)(Aim::Word(colour, at, words.into(), i));
            std::thread::sleep(Duration::from_millis(26));
        }
        Ok(())
    }

    /// A marker drawn over a thing.
    pub fn light(&mut self, at: Rect) -> Result<(), Miss> {
        for i in 1..=16 {
            self.halted()?;
            let r = Rect::new(at.x, at.y, at.w * i / 16, at.h);
            (self.show)(Aim::Way(r.x + r.w, at.y + at.h / 2));
            (self.show)(Aim::Light(r, i == 1));
            std::thread::sleep(Duration::from_millis(18));
        }
        Ok(())
    }

    /// `said`: all the user's words of this task. `sure`: they said yes to this press.
    pub fn press(&mut self, m: &Mark, said: &str, sure: bool) -> Result<Did, Miss> {
        self.allowed(m, said, sure)?;
        let (before, there, at) = self.reach(m)?;
        self.click(at, Some(&there))?;
        let did = self.answer(&before, ANSWER);
        // Programs tell late where a running thing is: nothing happened and
        // it is not where the press went, so the press met nothing. Once more
        // when it stands; never for what counts.
        if !did.changed && !guard::weighty(&m.name) && matches!(self.sight.fresh().find(m), Found::Here(t) if !t.at.holds(at.0, at.1)) {
            self.stands(m)?;
            let (before, there, at) = self.reach(m)?;
            self.click(at, Some(&there))?;
            return Ok(self.answer(&before, ANSWER));
        }
        Ok(did)
    }

    /// The press itself. What does not listen to a pointer is asked by name.
    fn click(&mut self, at: (i32, i32), what: Option<&Mark>) -> Result<(), Miss> {
        (self.show)(Aim::Press(at.0, at.1));
        win::acts();
        if !self.body.takes(at) && what.is_some_and(|m| self.sight.act(m, &Act::Press)) {
            return Ok(());
        }
        self.body.click(at).map_err(Miss::Failed)
    }

    /// Bring the pointer to a place, only to be seen there.
    pub fn over(&mut self, at: (i32, i32)) -> Result<(), Miss> {
        (self.show)(Aim::Way(at.0, at.1));
        let show = &self.show;
        self.body.glide(at, &mut |p| { show(Aim::Way(p.0, p.1)); None }, &self.stop).map(|_| ()).map_err(miss)
    }

    /// A little of the page, as many pixels as told.
    pub fn roll(&mut self, at: (i32, i32), by: f32) -> Result<(), Miss> {
        self.body.wheel(at, by.round() as i32).map_err(Miss::Failed)
    }

    /// A place in the picture, for things without a list. There is nothing to
    /// look up: only that the window is still the one the mind saw.
    pub fn point(&mut self, x: i32, y: i32, name: &str, seen: &World, said: &str, sure: bool) -> Result<Did, Miss> {
        let now = self.sight.fresh();
        if now.window.handle != seen.window.handle || now.window.at != seen.window.at {
            return Err(Miss::Failed("the window is another one or stands elsewhere now".into()));
        }
        match guard::may(name, said, &now.window.title) {
            Verdict::No(why) => return Err(Miss::Refused(name.into(), why)),
            Verdict::Ask(why) if !sure => return Err(Miss::NeedsYes(name.into(), why)),
            _ => {}
        }
        let r = now.window.at;
        let at = (r.x + r.w * x / 1000, r.y + r.h * y / 1000);
        (self.show)(Aim::At(Rect::new(at.0 - 18, at.1 - 18, 36, 36)));
        self.over(at)?;
        self.halted()?;
        self.click(at, None)?;
        Ok(self.answer(&now, ANSWER))
    }

    /// Write into a field; `add`: behind what stands there.
    pub fn write(&mut self, m: &Mark, text: &str, add: bool) -> Result<Did, Miss> {
        let (before, field, at) = self.reach(m)?;
        if before.things.iter().any(|t| t.id == field.id && t.secret) {
            return Err(Miss::Refused(m.name.clone(), "it is a password field"));
        }
        (self.show)(Aim::Type(field.at));
        // A click on an open choice would close it again.
        let open = |w: &World| field.role == Role::Choice && matches!(w.find(&field), Found::Here(t) if t.state.contains("open"));
        if !open(&before) {
            self.click(at, None)?;
        }
        let began = Instant::now();
        loop {
            self.halted()?;
            match self.sight.writes(&field) {
                Some(true) => break,
                None if began.elapsed() > Duration::from_millis(250) => break,
                Some(false) if began.elapsed() > Duration::from_millis(900) => {
                    return Err(Miss::Failed(format!("\"{}\" does not take the keyboard", m.name)));
                }
                _ => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        let old = before.things.iter().find(|t| t.id == field.id).map(|t| t.value.clone()).unwrap_or_default();
        if add {
            self.body.keys("ctrl+end").map_err(Miss::Failed)?;
        } else if !old.is_empty() || field.role == Role::Choice {
            self.body.keys("ctrl+a").map_err(Miss::Failed)?;
        }
        self.pen(&field, text, if add { &old } else { "" })?;
        // It is written when it can be read there.
        let want = fold(text);
        let mut began = Instant::now();
        let mut w = self.sight.now();
        let (mut asked, mut taken, mut again) = (false, false, false);
        loop {
            self.halted()?;
            let value = match w.find(&field) {
                Found::Here(t) => t.value.clone(),
                _ => return Ok(Did::new(w.differs(&before))), // it was sent off or replaced
            };
            let has = fold(&value);
            // What is long is not read to its end.
            let head: String = want.chars().take(600).collect();
            if has == want || (add && has.ends_with(&want)) || (want.len() > 600 && has.starts_with(&head)) {
                return Ok(Did::new(true));
            }
            // In an open choice the entry is only marked until Enter takes it.
            if !taken && began.elapsed() > Duration::from_millis(300) && open(&w) {
                taken = true;
                self.body.keys("enter").map_err(Miss::Failed)?;
                began = Instant::now();
                continue;
            }
            // The letters came while the choice was still closing.
            if field.role == Role::Choice && !again && value == old && began.elapsed() > Duration::from_millis(700) && self.sight.writes(&field) == Some(true) {
                (again, taken) = (true, false);
                self.body.text(text, &self.stop).map_err(miss)?;
                began = Instant::now();
                continue;
            }
            if began.elapsed() > Duration::from_millis(1500) {
                if value == old && w.differs(&before) && value.is_empty() {
                    return Ok(Did::new(true)); // a program that does not tell what is written
                }
                // The keys did not get there, and nothing was written: the
                // field itself is asked to hold the text.
                if !asked && value == old {
                    asked = true;
                    let whole = if add && !old.is_empty() { format!("{old}{text}") } else { text.to_string() };
                    if self.sight.act(&field, &Act::Write(whole)) {
                        began = Instant::now();
                        continue;
                    }
                }
                return Err(Miss::NotWritten(m.name.clone(), value));
            }
            if let Some(n) = self.sight.next(w.seq, Duration::from_millis(80)) {
                w = n;
            }
        }
    }

    /// Writes, and goes on at the right letter when the owner's hands came
    /// between. What they wrote themselves is theirs: then the mind decides.
    fn pen(&mut self, field: &Mark, text: &str, old: &str) -> Result<(), Miss> {
        let mut rest = text;
        for _ in 0..6 {
            match self.body.text(rest, &self.stop) {
                Err(e) if e == body::YIELDS => {}
                r => return r.map_err(miss),
            }
            self.yields()?;
            let w = self.sight.fresh();
            let Found::Here(t) = w.find(field) else { return Err(Miss::Gone(field.name.clone())) };
            let has = t.value.replace("\r\n", "\n").replace('\r', "\n");
            let mine = has.strip_prefix(&old.replace("\r\n", "\n")).unwrap_or(&has);
            let Some(left) = text.strip_prefix(mine).or_else(|| text.strip_prefix(mine.trim_end_matches('\n'))) else {
                return Err(Miss::Owner(field.name.clone(), has));
            };
            rest = left;
            // They may have put the cursor somewhere else.
            let (_, _, at) = self.reach(field)?;
            self.click(at, None)?;
            self.body.keys("ctrl+end").map_err(Miss::Failed)?;
        }
        Err(Miss::Owner(field.name.clone(), String::new()))
    }

    pub fn key(&mut self, chord: &str, said: &str, sure: bool) -> Result<Did, Miss> {
        self.halted()?;
        self.yields()?;
        match guard::key(chord, said) {
            Verdict::No(why) => return Err(Miss::Refused(chord.into(), why)),
            Verdict::Ask(why) if !sure => return Err(Miss::NeedsYes(chord.into(), why)),
            _ => {}
        }
        let before = self.sight.fresh();
        win::acts();
        self.body.keys(chord).map_err(Miss::Failed)?;
        Ok(self.answer(&before, Duration::from_millis(700)))
    }

    /// Lead the page in front to an address, in the browser's own bar.
    pub fn address(&mut self, to: &str) -> Result<Did, Miss> {
        self.halted()?;
        let before = self.sight.fresh();
        if let Some(bar) = before.bar() {
            (self.show)(Aim::Type(bar.at));
            self.over(bar.at.middle())?;
        }
        win::acts();
        self.body.keys("ctrl+l").map_err(Miss::Failed)?;
        std::thread::sleep(Duration::from_millis(60));
        self.body.text(to, &self.stop).map_err(miss)?;
        // The browser writes on by itself what it guesses: that goes away.
        self.body.keys("delete").map_err(Miss::Failed)?;
        self.body.keys("enter").map_err(Miss::Failed)?;
        Ok(self.answer(&before, Duration::from_millis(2500)))
    }

    /// One line drawn with the button held down, through all these places.
    pub fn draw(&mut self, line: &[(i32, i32)]) -> Result<(), Miss> {
        self.halted()?;
        self.yields()?;
        let Some(first) = line.first() else { return Ok(()) };
        self.over(*first)?;
        win::acts();
        let (show, stop) = (&self.show, &self.stop);
        self.body.drag(line, &mut |p| show(Aim::Way(p.0, p.1)), stop).map_err(miss)
    }

    /// One line drawn over the screen with a pen of its own: nothing under
    /// it is touched.
    pub fn ink(&mut self, line: &[(i32, i32)], colour: u32) -> Result<(), Miss> {
        const STEP: f32 = 22.0;
        let mut first = true;
        for two in line.windows(2) {
            let (a, b) = (two[0], two[1]);
            let n = ((((b.0 - a.0) as f32).hypot((b.1 - a.1) as f32) / STEP).ceil() as i32).max(1);
            for i in if first { 0 } else { 1 }..=n {
                self.halted()?;
                let p = (a.0 + (b.0 - a.0) * i / n, a.1 + (b.1 - a.1) * i / n);
                (self.show)(Aim::Way(p.0, p.1));
                (self.show)(Aim::Ink(colour, p.0, p.1, std::mem::take(&mut first)));
                std::thread::sleep(Duration::from_millis(7));
            }
        }
        Ok(())
    }

    pub fn scroll(&mut self, down: bool) -> Result<Did, Miss> {
        self.halted()?;
        let before = self.sight.fresh();
        let (r, at) = (before.window.at, before.window.page());
        self.over(at)?;
        if self.body.takes(at) || !self.sight.act(&Mark { window: before.window.handle, ..Default::default() }, &Act::Roll(down)) {
            self.body.wheel(at, if down { -1 } else { 1 } * (r.h * 7 / 10)).map_err(Miss::Failed)?;
        }
        let did = self.answer(&before, Duration::from_millis(700));
        if did.changed {
            self.still(Duration::from_millis(160), Duration::from_millis(900));
        }
        Ok(did)
    }

    /// Until nothing has moved for `quiet`.
    pub fn still(&self, quiet: Duration, longest: Duration) -> Arc<World> {
        let began = Instant::now();
        let mut w = self.sight.fresh();
        while began.elapsed() < longest && !self.stop.load(Ordering::SeqCst) {
            match self.sight.next(w.seq, quiet) {
                Some(n) => w = n,
                None => break,
            }
        }
        w
    }
}

fn miss(e: String) -> Miss {
    if e == body::STOPPED { Miss::Stopped } else { Miss::Failed(e) }
}
