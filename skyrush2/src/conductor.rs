//! Joins eye, ear, mind and hand. The hand begins with the first line of a
//! plan while the mind still writes the last one; what the owner says in the
//! meantime is part of the task from that moment on; and the mind is asked
//! again only when something was not as it thought.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::course::{Course, quiet};
use crate::eye::{Sight, windows as win};
use crate::guard::{self, Verdict};
use crate::hand::open::{self, Opener};
use crate::hand::body::Tap;
use crate::hand::sound::Player;
use crate::hand::{Aim, Did, Hand, Miss, owner};
use crate::mind::{Mind, Page};
use crate::mind::page::{self, Told};
use crate::mind::plan::{self, Step, Target};
use crate::mind::sense::{Order, Quick};
use crate::reflex;
use crate::settings::in_arabic;
use crate::words::{fold, has, tokens};
use crate::world::{Found, Mark, Rect, Role, World, alike};

/// What reaches the conductor from the ear and from the text box.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    Words(String),

    Quit,
}

/// What the owner sees and hears of the work.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Task(String),
    Thinking,
    /// The aim of the plan, in a few words.
    Aim(String),
    Doing(String),
    Waiting(String),
    /// Something was not as the plan thought; only for the diary.
    Trouble(String),
    /// Something the owner added was understood.
    Added(String),
    Asks(String),
    /// A word to the owner beside the work.
    Talk(String),
    /// Words about things on the screen, and where these are.
    Shows(String, Vec<Rect>),
    Done(String),
    Failed(String),
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Done(String),
    Failed(String),
    Stopped,
    Quit,
}

/// Why a plan ended before its last line.
enum Cut {
    /// A dialog stands before the rest of many; the plan goes on after it.
    Dialog(String),
    /// Think again, with this trouble or none.
    Again(String),
    End(End),
}

pub struct Conductor {
    /// The file that was dealt with last, by its real name.
    pub dealt: String,
    pub sight: Arc<dyn Sight>,
    pub mind: Arc<dyn Mind>,
    pub hand: Hand,
    pub opener: Box<dyn Opener>,
    pub sound: Box<dyn Player>,
    pub ears: Receiver<Heard>,
    /// Orders that are done beside the work that runs: louder, pause.
    pub asides: Receiver<Order>,
    /// Set by the ear while somebody speaks.
    pub talking: Arc<AtomicBool>,
    pub out: Box<dyn Fn(Out) + Send>,
    pub home: PathBuf,
    /// The owner has read what Sky says and closed it.
    pub read: Arc<AtomicBool>,
    pub course: Arc<Course>,
    /// What was asked last, and when it was over.
    pub last: Option<(String, Instant)>,
    /// The order that was carried out last.
    pub was: Option<(Order, Instant)>,
}

/// Thoughts for one task before it is given up.
const THOUGHTS: usize = 18;
/// Things of one kind pressed by one step.
const EACH: usize = 40;
/// So long something that is still being written is waited for.
const WRITES: Duration = Duration::from_secs(300);

/// Many of one kind, not all pressed yet.
#[derive(Default)]
struct Left {
    first: Mark,
    pressed: Vec<Mark>,
    names: Vec<String>,
    /// The dialog that stood there from the beginning.
    dialog: Option<String>,
    /// How a dialog was answered before.
    answers: HashMap<String, String>,
    /// The steps of the plan that come after all of them.
    rest: VecDeque<Step>,
}

impl Left {
    fn told(&self, work: &mut Work) {
        if !self.names.is_empty() {
            work.told.done.push(format!("pressed all {} of this kind on the screen, that part is finished: {}", self.names.len(), self.names.join(", ")));
        }
    }
}

struct Work {
    told: Told,
    /// When the screen was looked at that the plan belongs to.
    looked: u64,
    /// How often a step was done in the same window after the same step.
    often: HashMap<String, u32>,
    prev: String,
    /// Texts that were written and sent, and with what.
    sent: HashSet<String>,
    /// Texts that were nearly written over before anything took them.
    over: HashSet<String>,
    /// Presses the mind wrote over and over: right behind itself such a one
    /// is not done again. Two pairs of shoes were in the basket.
    once: HashSet<String>,
    /// Every step that was done and did something.
    did: HashSet<String>,
    /// A whole plan brought nothing new.
    stuck: bool,
    /// What the last plan wanted to do a second time.
    twice: Vec<String>,
    /// The last press did nothing that can be seen.
    idle: bool,
    /// The field that was written in last.
    field: Option<Mark>,
    /// Look at the picture too.
    picture: bool,
    warned: bool,
    /// Dialogs that were there at the beginning, or that were spoken of.
    dialogs: Vec<String>,
    left: Option<Left>,
    /// Names that were pressed in this task.
    pressed: Vec<String>,
    /// Kinds of which all were pressed: "press each" of the next one is the same again.
    kinds: Vec<String>,
    /// How many things were pressed as a kind.
    count: usize,
    /// Something was drawn: that is looked at by the owner, not by a list.
    drawn: bool,
    /// The answer was given by pointing at a thing.
    pointed: bool,
}

const THERE: &str = " (it is in front already)";

/// Is this pressed several times in a row by its nature: "Next", "+", "7"?
fn goes_further(name: &str) -> bool {
    name.trim().chars().count() <= 2 || has(&fold(name), &["next", "previous", "more", "plus", "minus", "increase", "decrease", "up", "down", "forward", "back", "zoom", "undo", "redo", "older", "newer", "skip", "volume", "التالي", "السابق", "المزيد", "زيادة", "تقليل", "رجوع"])
}

impl Work {
    fn said(&self) -> String {
        self.told.said()
    }

    /// What the mind wrote twice, and all that was done behind it: named only
    /// in part, the rest was done once more.
    fn finished_part(&self) -> String {
        let done = &self.told.done;
        let from = done.iter().position(|d| self.twice.iter().any(|t| d.starts_with(t))).unwrap_or(done.len());
        let mut all: Vec<&String> = Vec::new();
        for d in done[from..].iter().rev().take(8).rev().chain(&self.twice) {
            if !all.iter().any(|a| a.starts_with(d.as_str())) {
                all.push(d);
            }
        }
        all.into_iter().map(String::as_str).collect::<Vec<_>>().join("; ")
    }
}

impl Conductor {
    fn stopped(&self) -> bool {
        self.hand.stop.load(Ordering::SeqCst)
    }

    /// What was said since the last look. A stop ends it; anything else
    /// belongs to the task.
    fn listen(&mut self, work: &mut Work) -> Result<bool, End> {
        if self.stopped() {
            return Err(End::Stopped);
        }
        self.aside();
        let mut more = false;
        while let Ok(h) = self.ears.try_recv() {
            match h {
                Heard::Quit => return Err(End::Quit),

                Heard::Words(w) if reflex::stop(&w) => return Err(End::Stopped),
                Heard::Words(w) if w.trim().is_empty() || reflex::yes(&w) => {}
                Heard::Words(w) => {
                    (self.out)(Out::Added(w.clone()));
                    work.told.added.push(w);
                    // Whatever seemed finished is not finished any more.
                    (work.told.check, work.stuck) = (false, false);
                    work.told.added_at = work.told.done.len();
                    more = true;
                }
            }
        }
        Ok(more)
    }

    pub fn run(&mut self, order: impl Into<Order>) -> End {
        let order = order.into();
        self.hand.stop.store(false, Ordering::SeqCst);
        win::begin(true);
        (self.out)(Out::Task(order.line()));
        let follows = self.last.take().filter(|(_, t)| t.elapsed() < Duration::from_secs(25) && goes_on(&order.said)).map(|l| l.0).unwrap_or_default();
        let mut work = Work {
            told: Told { task: order.task.clone(), heard: order.said.clone(), follows, before: self.course.lately(), ..Default::default() },
            looked: owner::now(),
            often: HashMap::new(),
            prev: String::new(),
            sent: HashSet::new(),
            over: HashSet::new(),
            once: HashSet::new(),
            did: HashSet::new(),
            stuck: false,
            twice: Vec::new(),
            idle: false,
            field: None,
            picture: false,
            warned: false,
            dialogs: self.sight.now().dialog().map(String::from).into_iter().collect(),
            left: None,
            kinds: Vec::new(),
            count: 0,
            drawn: false,
            pointed: false,
            pressed: Vec::new(),
        };
        let again = self.was.take().is_some_and(|(o, t)| t.elapsed() < Duration::from_secs(45) && o.same(&order));
        let at_once = if order.steps.is_empty() { self.reflexes(&order.task, &mut work) } else { self.steps(&order, &mut work, again) };
        if at_once.is_none() && order.steps.is_empty() {
            self.sets_out(&order.task, &mut work);
        }
        // Nothing but a drawing is drawn at once.
        let at_once = at_once.or_else(|| {
            let what = &order.task;
            if !order.steps.is_empty() || !reflex::draws(what) {
                return None;
            }
            (self.out)(Out::Doing(plan::told(&Step::Draw(what.clone()))));
            match self.draw(what, &mut work) {
                Err(Cut::End(e)) => Some(e),
                Err(Cut::Again(why) | Cut::Dialog(why)) => {
                    work.told.trouble = why;
                    None
                }
                Ok(()) => None,
            }
        });
        let at_once = at_once.or_else(|| self.counts(&mut work));
        let end = match at_once.unwrap_or_else(|| self.think(&mut work)) {
            End::Done(d) => End::Done(Self::clean(&d)),
            e => e,
        };
        if matches!(end, End::Done(_)) {
            self.was = Some((order.clone(), Instant::now()));
        }
        (self.hand.show)(Aim::Away);
        win::begin(false);
        let ended = match &end {
            End::Done(d) => {
                if work.told.asks() && !work.pointed {
                    let about = self.about(d);
                    (self.out)(Out::Shows(d.clone(), about));
                }
                (self.out)(Out::Done(d.clone()));
                format!("done: {d}")
            }
            End::Failed(e) => {
                (self.out)(Out::Failed(e.clone()));
                format!("not done: {e}")
            }
            End::Stopped | End::Quit => {
                (self.out)(Out::Stopped);
                "stopped by the owner".into()
            }
        };
        self.last = Some((work.said(), Instant::now()));
        let was = std::iter::once(order.line()).chain(work.told.added.iter().cloned()).collect::<Vec<_>>().join(", ");
        // Where it was: "that page", "the shop from before".
        let at = self.sight.now();
        let place = if at.address().is_empty() { at.window.title.clone() } else { at.address().split(['?', '#']).next().unwrap_or("").to_string() };
        let short = |s: &str, n: usize| quiet(s).chars().take(n).collect::<String>();
        self.course.add(format!("\"{}\" ({}; in front then: {})", short(&was, 160), short(&ended, 220), short(&place, 60)));
        end
    }

    /// The things on the screen that these words name, the clearest first.
    fn about(&self, words: &str) -> Vec<Rect> {
        let (f, w) = (fold(words), self.sight.fresh());
        let mut all: Vec<(usize, Rect)> = Vec::new();
        for t in w.things.iter().filter(|t| !t.at.empty() && t.role != Role::Tab) {
            let n = fold(&t.name);
            let long = n.chars().count();
            if (3..=70).contains(&long) && has(&f, &[&n]) && !all.iter().any(|a| a.1 == t.at) {
                all.push((long, t.at));
            }
        }
        all.sort_by_key(|a| std::cmp::Reverse(a.0));
        all.into_iter().take(3).map(|a| a.1).collect()
    }

    /// Words for the owner, without the numbers and kinds of the mind's list.
    fn clean(words: &str) -> String {
        words.split(' ').filter(|w| !(w.starts_with('#') && w[1..].trim_end_matches(['.', ',', ':']).parse::<u32>().is_ok())).collect::<Vec<_>>().join(" ")
    }

    /// Points at a thing and speaks of it, for as long as one needs to read.
    fn shows(&mut self, t: &Target, words: &str, work: &mut Work) -> Result<(), Cut> {
        let about = match t {
            Target::Seen(m) => vec![m.at],
            Target::Named(n) => match self.sees(n) {
                Ok(s) => s.into_iter().map(|s| s.at).collect(),
                Err(_) => return Err(Cut::End(End::Stopped)),
            },
        };
        // The words are worth something without the arrow too; the mind is
        // told that there was none.
        let seen = if about.is_empty() { " (but it was not found on the screen, nothing was pointed at)" } else { "" };
        (self.hand.show)(Aim::Away);
        self.read.store(false, Ordering::SeqCst);
        (self.out)(Out::Shows(words.into(), about));
        let (began, long) = (Instant::now(), Duration::from_millis(crate::face::speech::reading(words) * 4 / 5));
        while began.elapsed() < long && !self.read.load(Ordering::SeqCst) {
            match self.listen(work) {
                Err(e) => return Err(Cut::End(e)),
                Ok(true) => {
                    work.told.done.push(format!("said about \"{}\": {words}{seen}", t.name()));
                    return Err(Cut::Again(String::new()));
                }
                Ok(false) => std::thread::sleep(Duration::from_millis(40)),
            }
        }
        work.told.done.push(format!("said about \"{}\": {words}{seen}", t.name()));
        (work.drawn, work.idle) = (true, false);
        Ok(())
    }

    /// The law of the engine: no step on a picture from before the owner's
    /// own hands were there. They go first; then it is looked at again.
    fn owner(&self, work: &mut Work) -> Option<Cut> {
        if !owner::since(work.looked) {
            return None;
        }
        (self.out)(Out::Waiting(if in_arabic(&work.said()) { "تفضل، أنا بعدك" } else { "After you" }.into()));
        if !owner::wait(|| self.stopped()) {
            return Some(Cut::End(End::Stopped));
        }
        work.told.done.push("(here the owner did something with their own hands in this window)".into());
        Some(Cut::Again("the owner did something themselves in this window meanwhile: see what is different now, keep it, and do only what is still missing".into()))
    }

    /// What was understood as steps is done one after another. None: the
    /// rest is for the mind.
    fn steps(&mut self, order: &Order, work: &mut Work, again: bool) -> Option<End> {
        let mut word = String::new();
        for (i, q) in order.steps.iter().enumerate() {
            // To hear and to point the hand is not needed: nobody waits.
            if !(q.sounds() || matches!(q, Quick::Show(_)) || owner::wait(|| self.stopped())) {
                return Some(End::Stopped);
            }
            match self.quick(q, work, again && order.steps.len() == 1) {
                ways::Way::Done(d) => {
                    work.told.done.push(q.line());
                    word = d;
                }
                ways::Way::End(e) => return Some(e),
                ways::Way::Think(why) => {
                    (self.out)(Out::Trouble(why.clone()));
                    let rest = Order { steps: order.steps[i..].to_vec(), ..order.clone() };
                    (work.told.task, work.told.trouble) = (rest.line(), why);
                    work.told.begun = work.told.done.len();
                    return None;
                }
            }
            // More was said meanwhile: it belongs to what comes after.
            if let Err(e) = self.listen(work) {
                return Some(e);
            }
        }
        work.told.begun = work.told.done.len();
        (order.task.is_empty() && work.told.added.is_empty()).then_some(End::Done(word))
    }

    /// Short orders at once. None: the mind has to think about it.
    fn reflexes(&mut self, task: &str, work: &mut Work) -> Option<End> {
        let steps = reflex::read(task)?;
        let ok = if in_arabic(task) { "تم" } else { "Done" };
        for s in steps {
            if let Step::Press(Target::Named(n)) = &s
                && !matches!(self.sight.fresh().named(n), Found::Here(_))
            {
                return None;
            }
            (self.out)(Out::Doing(plan::told(&s)));
            match self.step(&s, work, &self.sight.now()) {
                Ok(()) => {}
                Err(Cut::End(e)) => return Some(e),
                Err(Cut::Again(why) | Cut::Dialog(why)) => {
                    work.told.trouble = why;
                    return None;
                }
            }
        }
        // More was said meanwhile: then it was only the beginning.
        match self.listen(work) {
            Err(e) => Some(e),
            Ok(true) => None,
            Ok(false) => Some(End::Done(ok.into())),
        }
    }

    /// The first way of a longer order, when it leads to a page or window
    /// that is open: gone without a thought. Only what is open; all else is
    /// for the mind.
    fn sets_out(&mut self, task: &str, work: &mut Work) {
        let Some(name) = reflex::begins(task) else { return };
        let w = self.sight.fresh();
        let there = match open::which(&name, &w, &self.sight.tabs()) {
            Some(open::Which::Window(h)) => h != w.window.handle,
            Some(open::Which::Tab(..)) => true,
            None => false,
        };
        if !there || !work.told.done.is_empty() || !owner::wait(|| self.stopped()) {
            return;
        }
        let step = Step::Open(name);
        (self.out)(Out::Doing(plan::told(&step)));
        if self.step(&step, work, &w).is_ok() {
            work.prev = plan::told(&step);
            work.did.insert(work.prev.clone());
            work.told.begun = work.told.done.len();
        }
    }

    fn think(&mut self, work: &mut Work) -> End {
        for _ in 0..THOUGHTS {
            match self.once(work) {
                Cut::End(e) => return e,
                Cut::Again(why) | Cut::Dialog(why) => {
                    if !why.is_empty() {
                        (self.out)(Out::Trouble(why.clone()));
                    }
                    work.told.trouble = why;
                }
            }
        }
        End::Failed(sorry(work, &work.told.trouble))
    }

    /// "The third video": the engine counts, a small mind cannot. When that
    /// is all, it is opened at once; else the mind is told which one it is.
    fn counts(&mut self, work: &mut Work) -> Option<End> {
        let task = work.told.task.clone();
        let n = reflex::nth(&task).filter(|_| !work.told.asks())?;
        let w = self.hand.still(Duration::from_millis(170), Duration::from_millis(1500));
        let m = w.shelf(n.button, n.side).get(n.at - 1).map(|t| Mark::of(t, &w))?;
        if !reflex::opens(&task) || n.button || !work.told.added.is_empty() {
            work.told.meant = m.name;
            return None;
        }
        let step = Step::Press(Target::Seen(m.clone()));
        (self.out)(Out::Doing(plan::told(&step)));
        match self.step(&step, work, &w) {
            Err(Cut::End(e)) => Some(e),
            Err(Cut::Again(why) | Cut::Dialog(why)) => {
                work.told.trouble = why;
                None
            }
            // Pressed and nothing came of it: the mind looks at it.
            Ok(()) if work.idle => None,
            Ok(()) => {
                self.opened(&m.name, &w.window.title);
                Some(End::Done(is_open(&m.name, &work.said())))
            }
        }
    }

    /// One thought and what is done of it.
    fn once(&mut self, work: &mut Work) -> Cut {
        if let Err(e) = self.listen(work) {
            return Cut::End(e);
        }
        (self.out)(Out::Thinking);
        if !owner::wait(|| self.stopped()) {
            return Cut::End(End::Stopped);
        }
        work.looked = owner::now();
        let world = self.hand.still(Duration::from_millis(170), Duration::from_millis(1200));
        if work.told.meant.is_empty() && !work.told.asks() && page::weighs(&work.said()) {
            work.told.meant = self.weighs(&world, work);
        }
        let few = world.things.iter().filter(|t| t.role.acts() && !t.frame).count() < 3;
        let asks = has(&fold(&work.said()), &["picture", "image", "photo", "color", "colour", "look like", "draw", "صورة", "لون", "ارسم", "شكل"]);
        // Who is asked what is seen has to see.
        let picture = (work.picture || few || asks || work.told.asks()).then(|| self.sight.picture()).flatten();
        let pictured = picture.is_some();
        work.picture = false;
        let mut made = None;
        for most in [260, 190, 130, 90, 60, 40] {
            let (p, m) = page::write(&world, &work.told, most, picture.clone());
            let fits = self.mind.fits(&p);
            made = Some((p, m));
            if fits {
                break;
            }
        }
        let (page, marks) = made.unwrap();
        let (lines, thinker, cut) = self.thinks(page);
        work.twice.clear();
        let mut end = self.carry_out(work, &world, &marks, &lines);
        // It began again from the front: it is told where it stands.
        if let Cut::Again(w) = &mut end
            && w.is_empty()
            && !work.twice.is_empty()
        {
            *w = format!("the plan began again from the front. This part of the task is finished and nothing of it is written again: {}. Leave it out and write only the steps for the part of the task that comes after it; when nothing comes after it, done", work.finished_part());
        }
        cut.store(true, Ordering::SeqCst);
        drop(lines);
        let _ = thinker.join();
        // The picture was asked for by a step that needs it.
        if !pictured && matches!(&end, Cut::Again(w) if w.is_empty()) && work.told.done.is_empty() {
            work.picture = true;
        }
        end
    }

    /// "The cheapest red one": a plan is written too quickly for that. First
    /// it is a question of its own, with all values side by side.
    fn weighs(&self, world: &Arc<World>, work: &Work) -> String {
        let ask = Told { task: format!("Which one on this list is meant by \"{}\"? Go through all that fit with the value that counts, compare the values, and give in done only the name of the right one.", quiet(&work.told.task)), ..Default::default() };
        let (page, _) = page::write(world, &ask, 120, None);
        let (lines, thinker, cut) = self.thinks(page);
        let mut found = String::new();
        while let Ok(Ok(l)) = lines.recv() {
            if let Some(d) = l.strip_prefix("done ") {
                found = Self::clean(d.trim().trim_matches('"'));
            }
            if self.stopped() {
                cut.store(true, Ordering::SeqCst);
            }
        }
        drop(lines);
        let _ = thinker.join();
        if found.is_empty() { "unknown".into() } else { found }
    }

    /// The mind writes beside the hand: its lines come one by one.
    fn thinks(&self, page: Page) -> (Receiver<Result<String, String>>, std::thread::JoinHandle<()>, Arc<AtomicBool>) {
        let cut = Arc::new(AtomicBool::new(false));
        let (to, lines) = channel::<Result<String, String>>();
        let (mind, stop) = (self.mind.clone(), cut.clone());
        let thinker = std::thread::spawn(move || {
            let r = mind.think(&page, &stop, &mut |l| to.send(Ok(l.to_string())).is_ok());
            if let Err(e) = r {
                let _ = to.send(Err(e));
            }
        });
        (lines, thinker, cut)
    }

    fn carry_out(&mut self, work: &mut Work, seen: &Arc<World>, marks: &[Mark], lines: &Receiver<Result<String, String>>) -> Cut {
        let mut steps = 0;
        let was = work.told.done.len();
        let (mut skipped, mut written) = (0, Vec::new());
        // What is left of an earlier plan takes the place of this one.
        let mut queue: Option<VecDeque<Step>> = None;
        // A plan that says again what is done, line for line: how far it is.
        // With the first new step that is over: "Add" is then another "Add".
        let (mut at, mut on) = (work.told.begun, false);
        // What the thought named: a wrong number behind it is seen by that.
        let mut thought = String::new();
        loop {
            let line = loop {
                if let Some(q) = queue.as_mut() {
                    match q.pop_front() {
                        Some(s) => break Err(s),
                        None if skipped > 0 => return Self::nothing_new(work),
                        None => return Cut::Again(String::new()),
                    }
                }
                match self.listen(work) {
                    Err(e) => return Cut::End(e),
                    Ok(true) => return Cut::Again(String::new()),
                    Ok(false) => {}
                }
                match lines.recv_timeout(Duration::from_millis(30)) {
                    Ok(l) => break Ok(l),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        if skipped > 0 && skipped == steps - 1 {
                            return Self::nothing_new(work);
                        }
                        // It wrote no last line.
                        return Cut::Again(if steps == 0 { "write at least one step".into() } else { String::new() });
                    }
                }
            };
            let step = match line {
                Err(kept) => kept,
                Ok(Err(_)) if self.stopped() => return Cut::End(End::Stopped),
                Ok(Err(e)) => return Cut::End(End::Failed(e)),
                Ok(Ok(l)) => match plan::read(&l, marks) {
                    Ok(s) => s,
                    Err(e) => return Cut::Again(e),
                },
            };
            steps += 1;
            // All were asked for, and it begins to count them one by one:
            // that is the whole kind, and what a dialog asks is answered on
            // the way. One by one some were forgotten.
            let step = match step {
                Step::Press(Target::Seen(m)) if page::all(&work.said()) && guard::weighty(&m.name) && self.sight.now().kin(&m).len() > 1 => Step::Each(m),
                s => s,
            };
            // "Open" the list of a choice, a menu or a mail: that is a press
            // on what stands here, not a program.
            let step = match step {
                Step::Open(n) => match marks.iter().filter(|m| m.role != Role::Tab && fold(&m.name) == fold(&n)).collect::<Vec<_>>()[..] {
                    [m] => Step::Press(Target::Seen(m.clone())),
                    _ => Step::Open(n),
                },
                s => s,
            };
            let step = match step {
                Step::Press(Target::Seen(m)) if steps <= 2 => Step::Press(Target::Seen(plan::named_in(&thought, marks).filter(|o| fold(&o.name) != fold(&m.name) && !has(&fold(&thought), &[&m.name])).unwrap_or(m))),
                s => s,
            };
            match &step {
                // It read the example in its rules and not the screen.
                Step::Think(t) | Step::Done(t) if work.told.asks() && page::example(t, &self.sight.now()) => {
                    return Cut::Again("that was the example in your rules, not this screen: read the names from the list below".into());
                }
                Step::Think(t) => {
                    // How a question is thought through is nothing to read.
                    if !work.told.asks() {
                        (self.out)(Out::Aim(t.clone()));
                    }
                    thought = t.clone();
                    continue;
                }
                Step::Look => {
                    work.picture |= steps <= 2;
                    if work.told.asks() {
                        work.told.away = true;
                        return Cut::Again("the answer is not on the screen: go where it is".into());
                    }
                    return Cut::Again(String::new());
                }
                Step::Done(d) => {
                    match self.resume(None, work) {
                        Err(cut) => return cut,
                        Ok(Some(rest)) => {
                            queue = Some(rest);
                            continue;
                        }
                        Ok(None) => {}
                    }
                    if let Some(why) = self.doubt(work) {
                        return Cut::Again(why);
                    }
                    // Several steps were planned without seeing what comes of
                    // them, or the plan said again what was done: one look at
                    // the end, before "done" is said.
                    // So too when something came up that the plan could not know.
                    let came = if work.told.done.len() > was { self.hand.still(Duration::from_millis(170), Duration::from_millis(500)).news(seen) } else { Vec::new() };
                    // It is for the owner to sign in: nothing was done, and
                    // that is said, whatever the mind believes.
                    if work.told.done.len() == was + 1 && came.len() < 12 && !work.told.asks() && came.iter().any(|n| guard::wants_sign_in(n)) && !guard::wants_sign_in(&work.said()) {
                        return Cut::End(End::Failed(if in_arabic(&work.said()) { "الموقع يطلب منك تسجيل الدخول أولًا" } else { "You have to sign in first, the site asks for it" }.into()));
                    }
                    if !work.told.check && !work.told.asks() && !work.drawn && work.count == 0 && (work.told.done.len() >= was + 2 || skipped > 0 || !came.is_empty()) {
                        work.told.check = true;
                        work.told.came = came;
                        return Cut::Again(String::new());
                    }
                    return Cut::End(End::Done(d.clone()));
                }
                Step::Ask(q) => match self.ask(q) {
                    Err(e) => return Cut::End(e),
                    Ok(a) => {
                        work.told.done.push(format!("asked \"{q}\""));
                        work.told.added.push(a);
                        return Cut::Again(String::new());
                    }
                },
                _ => {}
            }
            // To point at something nothing is touched: their hands may move.
            if !matches!(step, Step::Show(..) | Step::Light(_))
                && let Some(cut) = self.owner(work)
            {
                return cut;
            }
            if matches!(step, Step::Wait(_) | Step::Ready)
                && let Some(why) = self.unsent(work)
            {
                return Cut::Again(why);
            }
            // What belongs to a kind that is done, and is not there any more,
            // was only written twice. A plan of nothing else is a plan that
            // is finished; one that repeats itself is worth nothing further.
            let name = match &step {
                Step::Each(m) | Step::Press(Target::Seen(m)) => Some((m.name.clone(), matches!(self.sight.now().find(m), Found::Here(_)))),
                Step::Press(Target::Named(n)) => Some((n.clone(), matches!(self.sight.now().named(n), Found::Here(_)))),
                _ => None,
            };
            // What was opened a moment ago is open: that is not done twice.
            let open = match &step {
                Step::Open(n) | Step::Press(Target::Named(n)) => Some(n),
                Step::Press(Target::Seen(m)) => Some(&m.name),
                _ => None,
            };
            let open = open.is_some_and(|n| work.told.done.last().is_some_and(|d| *d == plan::told(&Step::Open(n.clone()))));
            // The same of one thing that was pressed and went: "Invite Sam".
            if open || name.is_some_and(|(n, here)| !here && (work.kinds.iter().any(|k| alike(k, &n)) || (guard::weighty(&n) && work.pressed.iter().any(|p| fold(p) == fold(&n))))) {
                if open {
                    work.twice.push(plan::told(&step));
                }
                skipped += 1;
                if skipped > 12 {
                    return Self::nothing_new(work);
                }
                continue;
            }
            // It is only looked at whether all was done: nothing that counts
            // is done a second time.
            if work.told.check && matches!(&step, Step::Press(t) if guard::weighty(t.name()) && work.pressed.iter().any(|p| fold(p) == fold(t.name()))) {
                return Cut::End(End::Done(finished(work)));
            }
            // Written and sent before in this task: that is not done twice,
            // however often a plan says it.
            let now = plan::told(&step);
            let world = self.sight.now();
            let again = has(&fold(&work.said()), &["again", "twice", "times", "repeat", "مرة أخرى", "مرتين", "مرات", "كرر", "عاود"]);
            // It was searched for, or this one was opened: the page is there.
            let before = work.told.done.contains(&now);
            let there = match &step {
                Step::Quick(Quick::Search(..)) => before,
                // The tab in front.
                Step::Press(Target::Seen(m)) if m.role == Role::Tab => matches!(world.find(m), Found::Here(t) if t.frame && t.state == "selected") && !work.told.done.is_empty(),
                Step::Press(t) => before && t.name().chars().count() > 8 && fold(&world.window.title).contains(&fold(&t.name().chars().take(40).collect::<String>())),
                _ => false,
            };
            if there && !again {
                work.twice.push(now.clone());
                work.prev = now;
                skipped += 1;
                continue;
            }
            let sent = match &step {
                // It stands there already.
                Step::Type(t, w) if matches!(match t { Target::Seen(m) => world.find(m), Target::Named(n) => world.named(n) }, Found::Here(f) if !w.is_empty() && f.value.trim() == w.trim()) => {
                    work.twice.push(now.clone());
                    work.prev = now;
                    skipped += 1;
                    continue;
                }
                Step::Type(..) => work.sent.contains(&now),
                // Of several radios the last one pressed holds: only the one
                // that is on needs no press.
                Step::Press(Target::Seen(m)) if m.role == Role::Radio => matches!(world.find(m), Found::Here(t) if t.state == "on"),
                // A second press on a checkbox would take the mark away.
                Step::Press(Target::Seen(m)) if m.role == Role::Check => work.did.contains(&now),
                Step::Press(_) => work.sent.contains(&format!("{} > {now}", work.prev)) || (work.prev == now && work.once.contains(&now)),
                // One drawing was ordered, or this one was drawn already.
                Step::Draw(_) => work.drawn && (work.did.contains(&now) || !reflex::more(&work.said())),
                _ => false,
            };
            // When it is only looked whether all was done, nothing of it is
            // done once more.
            let sent = sent || (skipped > 0 && !on && !matches!(step, Step::Scroll(_) | Step::Ready | Step::Wait(_)) && {
                let i = work.told.done.iter().skip(at).position(|d| d.starts_with(&now));
                at += i.map_or(0, |i| i + 1);
                i.is_some()
            });
            let sent = sent || (work.told.check && !matches!(step, Step::Scroll(_) | Step::Ready | Step::Wait(_)) && work.did.contains(&now));
            if sent && !again {
                work.twice.push(now.clone());
                work.prev = now;
                skipped += 1;
                continue;
            }
            // It would write over what it wrote a moment ago and what nothing
            // took yet: "milk" was lost under "eggs", and still called added.
            if let Step::Type(t, new) = &step
                && let Some(f) = &work.field
                && let Found::Here(there) = world.find(f)
                && matches!(match t { Target::Seen(m) => world.find(m), Target::Named(n) => world.named(n) }, Found::Here(o) if o.id == there.id)
                && work.prev == plan::told(&Step::Type(Target::Seen(f.clone()), there.value.trim().into()))
                && !(new.contains(there.value.trim()) || there.value.contains(new.trim()))
                && work.over.insert(work.prev.clone())
            {
                work.did.remove(&work.prev);
                return Cut::Again(format!("\"{}\" stands in \"{}\" and was not taken yet: writing \"{}\" there now would wipe it out. If both are wanted, press the button that takes the first one, then write the next one, then press it again, one after another", there.value.trim(), there.name, new.trim()));
            }
            // "Add" behind "eggs" is another step than "Add" behind "milk":
            // only the same after the same is a repetition.
            let line = plan::told(&step);
            let pair = format!("{} > {line}", work.prev);
            if !matches!(step, Step::Key(_) | Step::Scroll(_) | Step::Quick(_)) && (work.prev == line && written.contains(&line) || written.contains(&pair)) {
                // The mind lost its way in one line. It is told that the line
                // was done, or it begins with it once more.
                let once = work.prev == line && !work.idle && matches!(&step, Step::Press(t) if !goes_further(t.name()));
                if once {
                    work.once.insert(line.clone());
                }
                return Cut::Again(if once { format!("{line} was done once and it worked; it is not pressed again. Go on behind it, or done") } else { String::new() });
            }
            written.extend([line.clone(), pair.clone()]);
            work.prev = line;
            // Going round in circles is not work.
            let key = format!("{pair}|{}", self.sight.now().window.title);
            let n = work.often.entry(key).or_insert(0);
            *n += 1;
            if *n > if matches!(step, Step::Scroll(_) | Step::Ready) { 8 } else { 4 } {
                return Cut::End(End::Failed(sorry(work, "I came back to the same step again and again")));
            }
            // What failed is not done again as it was: another way, or an
            // honest end.
            if !matches!(step, Step::Scroll(_) | Step::Ready) && work.told.trouble.starts_with(&plan::told(&step)) {
                if *n > 2 {
                    let why = work.told.trouble.clone();
                    return Cut::End(End::Failed(sorry(work, &why)));
                }
                if *n > 1 && !work.told.trouble.contains("another way") {
                    return Cut::Again(format!("{}. The same again is useless: take another way", work.told.trouble));
                }
            }
            if *n > 2 && work.idle {
                return Cut::Again(format!("{} was tried twice and changed nothing: find another way", plan::told(&step)));
            }
            on |= !matches!(step, Step::Ready | Step::Wait(_));
            (self.out)(Out::Doing(plan::told(&step)));
            let pressed = match &step {
                Step::Press(Target::Seen(m)) => Some(m.clone()),
                Step::Press(Target::Named(n)) => match self.sight.now().named(n) {
                    Found::Here(t) => Some(Mark::of(t, &self.sight.now())),
                    _ => None,
                },
                _ => None,
            };
            let new = matches!(step, Step::Open(_) | Step::Ready | Step::Draw(_) | Step::Quick(Quick::Home(_) | Quick::Search(..)));
            let r = self.step(&step, work, seen).and_then(|_| self.resume(pressed.as_ref(), work));
            if r.is_ok() && !work.idle {
                work.did.insert(work.prev.clone());
            }
            // It led nowhere new: that is said, or it is planned once more.
            if r.is_ok() && matches!(step, Step::Open(_)) && work.told.done.last().is_some_and(|d| d.ends_with(THERE)) {
                return Cut::Again(format!("{} was not needed, it is in front already and its things are on the list: do the next part of the task with them, or done", plan::told(&step)));
            }
            // The press took the text out of its field: it is sent.
            if r.is_ok() && !work.idle && matches!(step, Step::Press(_)) && pair.starts_with("type in ")
                && let Some(f) = &work.field
                && matches!(self.sight.fresh().find(f), Found::Here(t) if t.value.trim().is_empty())
            {
                work.sent.extend([pair.split(" > ").next().unwrap_or("").to_string(), pair.clone()]);
            }
            // "Connect with everybody": when all of them are pressed there is
            // nothing left to think about.
            if r.is_ok() && work.left.is_none() && work.count > 0 && page::all(&work.said()) && !reflex::more(&work.said()) {
                return Cut::End(End::Done(finished(work)));
            }
            // "Open the third one": its page is there. On that page "the
            // third one" would be another one: nothing is thought about.
            if r.is_ok()
                && !work.idle
                && let Some(m) = &pressed
                && work.told.added.is_empty()
                && reflex::opens(&work.told.task)
                && self.opened(&m.name, &seen.window.title)
            {
                return Cut::End(End::Done(is_open(&m.name, &work.said())));
            }
            match r {
                Ok(None) => {}
                Ok(Some(rest)) => {
                    queue = Some(rest);
                    continue;
                }
                Err(Cut::Dialog(why)) => {
                    // The mind has written on meanwhile: that is kept.
                    let mut rest = queue.take().unwrap_or_default();
                    let mut seen = HashSet::new();
                    let began = Instant::now();
                    while rest.is_empty() || began.elapsed() < Duration::from_secs(4) {
                        match lines.recv_timeout(Duration::from_millis(400)) {
                            Ok(Ok(l)) if seen.insert(l.clone()) => rest.extend(plan::read(&l, marks)),
                            _ => break,
                        }
                    }
                    if let Some(l) = work.left.as_mut()
                        && l.rest.is_empty()
                    {
                        l.rest = rest;
                    }
                    return Cut::Again(why);
                }
                Err(cut) => return cut,
            }
            if new {
                return Cut::Again(String::new());
            }
        }
    }

    /// Does the window come to bear the name of what was pressed? A page
    /// needs a moment for that.
    fn opened(&self, name: &str, before: &str) -> bool {
        let name = fold(&name.chars().take(30).collect::<String>());
        let began = Instant::now();
        while name.chars().count() > 3 && !fold(before).contains(&name) && began.elapsed() < Duration::from_millis(1500) && !self.stopped() {
            if fold(&self.sight.fresh().window.title).contains(&name) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    }

    /// The whole plan was of things that are done. That is the end only when
    /// the mind says it twice: something may still be missing behind it.
    fn nothing_new(work: &mut Work) -> Cut {
        if work.count > 0 || work.told.check || std::mem::replace(&mut work.stuck, true) {
            return Cut::End(End::Done(finished(work)));
        }
        Cut::Again(String::new())
    }

    /// A text that was typed for somebody and still stands in its field.
    fn unsent(&self, work: &Work) -> Option<String> {
        let w = self.sight.fresh();
        let Found::Here(field) = w.find(work.field.as_ref()?) else { return None };
        if field.value.trim().is_empty() || has(&fold(&work.said()), &["dont send", "do not send", "without sending", "draft", "لا ترسل", "بدون ارسال", "مسودة"]) {
            return None;
        }
        let send = w.things.iter().find(|t| {
            let n = fold(&t.name);
            t.enabled && t.role == Role::Button && (n == "send" || n.starts_with("send message") || n.starts_with("ارسال") || n == "submit")
        })?;
        (guard::may(&send.name, &work.said(), &w.window.title) == Verdict::Go).then(|| format!("the text in \"{}\" is not sent yet: press \"{}\" first, then go on", field.name, send.name))
    }

    /// "Done" is believed only when something was done and did something.
    fn doubt(&mut self, work: &mut Work) -> Option<String> {
        // What was pressed asks something back: then it did not happen yet.
        if !work.told.asks()
            && let Some(d) = self.sight.fresh().dialog().filter(|d| !work.dialogs.iter().any(|x| x == d))
        {
            work.dialogs.push(d.into());
            return Some(format!("a dialog came up: \"{d}\". Answer it first, with the button that goes on without anything extra; the task is not done before"));
        }
        if work.warned {
            return None;
        }
        if work.told.done.is_empty() && !work.told.asks() {
            work.warned = true;
            return Some("nothing was done yet: do it".into());
        }
        if self.sight.fresh().busy() && has(&fold(&work.said()), &["wait", "until", "finish", "finished", "finishes", "ready", "انتظر", "حتى", "ينتهي", "يكمل", "تنتهي", "يسالي"]) {
            return Some("it is still being written: wait ready, then do the rest of the task".into());
        }
        if let Some(why) = self.unsent(work) {
            work.warned = true;
            return Some(why);
        }
        if work.idle {
            work.warned = true;
            work.picture = true;
            return Some("the last step changed nothing on the screen: is it really done?".into());
        }
        None
    }

    fn ask(&mut self, q: &str) -> Result<String, End> {
        (self.out)(Out::Asks(q.into()));
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(120) {
            if self.stopped() {
                return Err(End::Stopped);
            }
            self.aside();
            match self.ears.recv_timeout(Duration::from_millis(60)) {
                Ok(Heard::Quit) => return Err(End::Quit),

                Ok(Heard::Words(w)) if reflex::stop(&w) => return Err(End::Stopped),
                Ok(Heard::Words(w)) if !w.trim().is_empty() => return Ok(w),
                Err(RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        Err(End::Failed(if in_arabic(q) { "لم أسمع جوابًا، فتوقفت هنا.".into() } else { "I heard no answer, so I stopped here.".into() }))
    }

    /// Ask the owner about something grave. Only a clear yes is one.
    fn sure(&mut self, what: &str, why: &str, work: &Work) -> Result<bool, End> {
        let q = if in_arabic(&work.said()) { format!("هل أضغط «{what}»؟ هذا لا يُسترجع أو يصل إلى غيرك. قل نعم أو لا.") } else { format!("Shall I press \"{what}\"? Careful: {why}. Say yes or no.") };
        Ok(reflex::yes(&self.ask(&q)?))
    }

    /// Before something that counts, the sentence that is being spoken is
    /// heard to its end: "send it… no, wait, first change the date".
    fn hush(&mut self, name: &str, work: &mut Work) -> Result<(), Cut> {
        if !guard::weighty(name) {
            return Ok(());
        }
        let began = Instant::now();
        while self.talking.load(Ordering::SeqCst) && began.elapsed() < Duration::from_secs(12) {
            if self.stopped() {
                return Err(Cut::End(End::Stopped));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        match self.listen(work) {
            Err(e) => Err(Cut::End(e)),
            Ok(true) => Err(Cut::Again(String::new())),
            Ok(false) => Ok(()),
        }
    }

    fn step(&mut self, step: &Step, work: &mut Work, seen: &World) -> Result<(), Cut> {
        match step {
            Step::Press(t) => self.hush(t.name(), work)?,
            Step::Key(k) if k.ends_with("enter") => self.hush("Send", work)?,
            _ => {}
        }
        let mut sure = false;
        loop {
            let r = match step {
                Step::Press(t) => self.target(t, work).and_then(|m| {
                    self.meant(&m, work)?;
                    let did = self.hand.press(&m, &work.said(), sure)?;
                    work.pressed.push(m.name);
                    Ok(did)
                }),
                Step::Each(m) => return self.each(m, work),
                Step::Type(t, w) | Step::Add(t, w) => self.target(t, work).and_then(|m| {
                    // An address nobody spoke of and that stands nowhere is
                    // made up: it leads away from the task.
                    let bar = self.sight.now().bar().is_some_and(|b| b.id == m.id);
                    if bar && w.contains('/') && !fold(&work.said()).contains(&fold(w)) && !self.sight.now().shows(w) {
                        return Err(Miss::Failed("this address was made up, neither the owner nor the screen named it: use what is on the list, open \"NAME\" or search".into()));
                    }
                    work.field = Some(m.clone());
                    self.hand.write(&m, w, matches!(step, Step::Add(..)))
                }),
                Step::Key(k) => self.key(k, work, sure),
                Step::Open(n) => self.open(n, &work.said()),
                Step::Quick(q) => self.direct(q, &work.said()),
                Step::Draw(w) => return self.draw(w, work),
                Step::Show(t, w) => return self.shows(t, w, work),
                Step::Menu(t) => self.target(t, work).and_then(|m| self.hand.tap(&m, Tap::Right, &work.said(), sure)),
                Step::Twice(t) => self.target(t, work).and_then(|m| {
                    self.meant(&m, work)?;
                    self.hand.tap(&m, Tap::Twice, &work.said(), sure)
                }),
                Step::Drag(a, b) => self.target(a, work).and_then(|a| {
                    let b = self.target(b, work)?;
                    let did = self.hand.carry(&a, &b, &work.said(), sure, false)?;
                    if did.changed {
                        return Ok(did);
                    }
                    // The mouse of the owner is theirs: only after a yes.
                    let q = if in_arabic(&work.said()) { "هذا لا يتحرك إلا بالفأرة الحقيقية. هل أستعير فأرتك لثانية؟" } else { "This only moves with the real mouse. May I borrow yours for a second?" };
                    match self.ask(q) {
                        Ok(w) if reflex::yes(&w) => self.hand.carry(&a, &b, &work.said(), sure, true),
                        Ok(_) => Err(Miss::Failed("nothing moved, and the owner keeps the mouse: take a way without dragging".into())),
                        Err(_) => Err(Miss::Stopped),
                    }
                }),
                Step::Slide(t, n) => self.target(t, work).and_then(|m| self.hand.slide(&m, *n)),
                Step::Select(w) => self.hand.select(w),
                Step::Light(t) => self.target(t, work).and_then(|m| {
                    let r = Rect::new(m.at.x - 6, m.at.y - 4, m.at.w + 12, m.at.h + 8);
                    (self.hand.show)(Aim::Sheet(r));
                    self.hand.light(r).map(|_| Did::new(true))
                }),
                Step::Window(d, n) => self.window(*d, n, &work.said()),
                Step::Scroll(d) => self.hand.scroll(*d).map(|did| {
                    if !did.changed {
                        work.told.done.push("the page does not scroll further".into());
                    }
                    Did::new(true)
                }),
                Step::Wait(t) => return self.wait(Some(t), work),
                Step::Ready => return self.wait(None, work),
                Step::Point(x, y, n) => self.hand.point(*x, *y, n, seen, &work.said(), sure),
                Step::Think(_) | Step::Look | Step::Ask(_) | Step::Done(_) => return Ok(()),
            };
            // No list knows it: then it is looked for with the eyes.
            let r = match (r, step) {
                (Err(Miss::Gone(n)), Step::Press(Target::Named(_))) if !guard::weighty(&n) => self.by_sight(&n, work, sure),
                (r, _) => r,
            };
            return match r {
                Ok(did) => {
                    work.idle = !did.changed && !did.there;
                    let note = if did.changed {
                        match step {
                            // The list does not show these.
                            Step::Quick(q) if q.line() == "copy" => " (it is in the clipboard now)",
                            Step::Select(_) => " (it is marked now)",
                            Step::Light(_) => " (the marker is seen over it)",
                            _ => "",
                        }
                    } else if did.there { THERE } else { " (nothing changed on the screen)" };
                    work.told.done.push(plan::told(step) + note);
                    work.told.trouble.clear();
                    Ok(())
                }
                Err(Miss::Stopped) => Err(Cut::End(End::Stopped)),
                Err(Miss::NeedsYes(what, why)) if !sure => match self.sure(&what, why, work) {
                    Err(e) => Err(Cut::End(e)),
                    Ok(true) => {
                        sure = true;
                        continue;
                    }
                    Ok(false) => Err(Cut::End(End::Done(if in_arabic(&work.said()) { format!("حسنًا، لم أضغط «{what}».") } else { format!("All right, I did not press \"{what}\".") }))),
                },
                Err(m) => {
                    work.picture |= matches!(m, Miss::Failed(_) | Miss::Covered(..));
                            Err(Cut::Again(format!("{}: {}", plan::told(step), m.told())))
                }
            };
        }
    }

    /// Whoever was not spoken of gets no invitation, no message and no
    /// farewell, however the plan came to it.
    fn meant(&self, m: &Mark, work: &Work) -> Result<(), Miss> {
        let said = work.said();
        if !guard::weighty(&m.name) || page::many(&said) {
            return Ok(());
        }
        let mut kin: Vec<String> = self.sight.now().kin(m).into_iter().map(|k| k.name).collect();
        kin.extend(work.pressed.iter().filter(|p| alike(p, &m.name)).cloned());
        guard::meant(&m.name, &kin, &said).map_err(|why| Miss::Refused(m.name.clone(), why))
    }

    /// The thing a step means; one that is to appear gets its time.
    fn target(&mut self, t: &Target, work: &mut Work) -> Result<Mark, Miss> {
        let name = match t {
            Target::Seen(m) => return Ok(m.clone()),
            Target::Named(n) => n,
        };
        let began = Instant::now();
        let mut w = self.sight.fresh();
        loop {
            if self.stopped() {
                return Err(Miss::Stopped);
            }
            match w.named(name) {
                Found::Here(t) => return Ok(Mark::of(t, &w)),
                Found::Unclear(n) if began.elapsed() > Duration::from_millis(400) => return Err(Miss::Unclear(name.clone(), n)),
                _ => {}
            }
            let patience = if w.busy() { WRITES } else { Duration::from_millis(3500) };
            if began.elapsed() > patience {
                work.picture = true;
                return Err(Miss::Gone(name.clone()));
            }
            if let Some(n) = self.sight.next(w.seq, Duration::from_millis(100)) {
                w = n;
            }
        }
    }

    /// Enter in a message field sends it: the same rule as for "Send".
    fn key(&mut self, k: &str, work: &mut Work, sure: bool) -> Result<Did, Miss> {
        let said = work.said();
        let people = work.field.as_ref().is_some_and(|f| has(&fold(&f.name), &["message", "reply", "comment", "chat", "رسالة", "تعليق", "رد", "دردشة"]));
        if people && matches!(k, "enter" | "ctrl+enter") {
            match guard::may("Send", &said, &self.sight.now().window.title) {
                Verdict::No(why) => return Err(Miss::Refused("Send".into(), why)),
                Verdict::Ask(why) if !sure => return Err(Miss::NeedsYes("Send".into(), why)),
                _ => {}
            }
        }
        self.hand.key(k, &said, sure)
    }

    /// All things of one kind, one after another, without a thought between.
    /// When a dialog comes up the mind says once how to answer it; what is
    /// left is kept here and goes on by itself.
    fn each(&mut self, first: &Mark, work: &mut Work) -> Result<(), Cut> {
        let rest = work.left.as_mut().map(|l| std::mem::take(&mut l.rest));
        let mut left = work.left.take().filter(|l| alike(&l.first.name, &first.name)).unwrap_or_else(|| Left { first: first.clone(), dialog: self.sight.fresh().dialog().map(String::from), ..Default::default() });
        let before = left.names.len();
        left.rest = rest.unwrap_or_default();
        while left.pressed.len() < EACH {
            match self.listen(work) {
                Err(e) => return Err(Cut::End(e)),
                Ok(true) => {
                    left.told(work);
                    return Err(Cut::Again(String::new()));
                }
                Ok(false) => {}
            }
            let w = self.sight.fresh();
            if let Some(d) = w.dialog().filter(|d| Some(*d) != left.dialog.as_deref()) {
                let answer = left.answers.get(d).cloned();
                if let Some(Found::Here(t)) = answer.as_ref().map(|a| w.named(a)) {
                    let m = Mark::of(t, &w);
                    (self.out)(Out::Doing(format!("press \"{}\"", m.name)));
                    if self.hand.press(&m, &work.said(), false).is_ok_and(|did| did.changed) {
                        continue;
                    }
                }
                let why = format!("a dialog came up: \"{d}\". Deal only with this dialog, with the button that goes on without anything extra: the others of the same kind are pressed by themselves afterwards");
                work.left = Some(left);
                return Err(Cut::Dialog(why));
            }
            // Names that are all alike ("Connect") are told apart by their id.
            let next = w.kin(first).into_iter().find(|k| !left.pressed.iter().any(|p| if p.id != 0 { p.id == k.id } else { p.at == k.at && p.name == k.name }));
            let Some(next) = next else { break };
            if let Err(cut) = self.hush(&next.name, work) {
                left.told(work);
                return Err(cut);
            }
            (self.out)(Out::Doing(format!("press \"{}\"", next.name)));
            match self.hand.press(&next, &work.said(), false) {
                Ok(_) => left.names.push(format!("\"{}\"", next.name)),
                Err(Miss::Stopped) => return Err(Cut::End(End::Stopped)),
                Err(Miss::Gone(_)) => {}
                Err(m) => {
                    left.told(work);
                            return Err(Cut::Again(m.told()));
                }
            }
            left.pressed.push(next);
        }
        work.idle = left.names.is_empty();
        work.kinds.push(first.name.clone());
        work.count += left.names.len();
        left.told(work);
        if left.names.is_empty() && before == 0 { Err(Cut::Again(format!("nothing like \"{}\" is there any more", first.name))) } else { Ok(()) }
    }

    /// The dialog in the middle of many is answered: go on with the others.
    /// Gives the steps that come after them.
    fn resume(&mut self, answer: Option<&Mark>, work: &mut Work) -> Result<Option<VecDeque<Step>>, Cut> {
        let Some(left) = work.left.as_mut() else { return Ok(None) };
        if let Some(m) = answer.filter(|m| !m.dialog.is_empty()) {
            left.answers.insert(m.dialog.clone(), m.name.clone());
        }
        let first = left.first.clone();
        if self.sight.fresh().dialog().map(String::from) != left.dialog {
            return Ok(None);
        }
        let rest = left.rest.clone();
        self.each(&first, work)?;
        Ok(Some(rest))
    }

    /// Until a text is there, or until nothing is being loaded or written.
    fn wait(&mut self, text: Option<&String>, work: &mut Work) -> Result<(), Cut> {
        (self.out)(Out::Waiting(text.cloned().unwrap_or_default()));
        let began = Instant::now();
        let mut w = self.sight.fresh();
        let mut last = Instant::now();
        loop {
            match self.listen(work) {
                Err(e) => return Err(Cut::End(e)),
                Ok(true) => return Err(Cut::Again(String::new())),
                Ok(false) => {}
            }
            let busy = w.busy();
            let there = match text {
                Some(t) => w.shows(t),
                // It begins a moment after the press.
                None => !busy && began.elapsed() > Duration::from_millis(700) && last.elapsed() > Duration::from_millis(600),
            };
            if there {
                work.told.done.push(text.map_or("waited until it was ready".into(), |t| format!("waited: \"{t}\" is there")));
                return Ok(());
            }
            let quiet = last.elapsed();
            if let Some(t) = text.filter(|_| !busy && quiet > Duration::from_secs(7)) {
                return Err(Cut::Again(format!("\"{t}\" did not come, and nothing is moving any more")));
            }
            if began.elapsed() > if busy { WRITES } else { Duration::from_secs(20) } {
                if text.is_none() {
                    return Ok(()); // a page that never stands still
                }
                return Err(Cut::Again("it takes very long: look again".into()));
            }
            if let Some(n) = self.sight.next(w.seq, Duration::from_millis(70)) {
                if n.differs(&w) {
                    last = Instant::now();
                }
                w = n;
            }
        }
    }
}

/// "And also with Theo", "وثيو أيضا": goes on with what was asked before.
fn goes_on(task: &str) -> bool {
    let t = tokens(&fold(task));
    let (Some(first), Some(last)) = (t.first(), t.last()) else { return false };
    ["and", "also", "plus", "then", "same", "ايضا", "كذلك", "ثم", "كمان", "نفس", "و"].contains(&first.as_str())
        || (first.starts_with('و') && first.chars().count() > 3)
        || ["too", "also", "well", "ايضا", "كذلك", "كمان"].contains(&last.as_str())
}

fn is_open(name: &str, said: &str) -> String {
    let n: String = name.chars().take(70).collect();
    if in_arabic(said) { format!("فتحت: {n}") } else { format!("Opened: {n}") }
}

/// When the mind wrote no word for the end.
fn finished(work: &Work) -> String {
    match (in_arabic(&work.said()), work.count) {
        (true, 0) => "تم".into(),
        (false, 0) => "Done".into(),
        (true, n) => format!("تم، كلهم: {n}"),
        (false, n) => format!("Done, all {n}"),
    }
}

/// An honest end: what was done, and what stood in the way.
fn sorry(work: &Work, why: &str) -> String {
    let n = work.told.done.len();
    if in_arabic(&work.said()) {
        format!("لم أكملها. نفذت {n} خطوات ثم توقفت: {why}")
    } else {
        format!("I did not finish it. {n} steps are done, then: {why}")
    }
}

mod ways;

#[cfg(test)]
mod tests;
