//! What the bar and the box under it show: a state machine fed with [`ToUi`]
//! events, without a window, a clock or a font.

use skyrush_client_core::draw::Draw;

use super::ToUi;
use super::words::{self, Lang};

/// How the agent's work stands. The microphone is apart from it: it goes on
/// listening whatever the agent does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Idle,
    Thinking,
    Acting,
    Asking,
    Consent,
    Done,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mic {
    On,
    /// The user closed it.
    Off,
    /// Open, but no sound comes from it.
    Silent,
}

/// The mark at the bar's left end, and the colour that goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The agent's pointer at home.
    Rest,
    /// Sound bars: the user talks.
    Sound,
    /// Dots: it reads, plans or works.
    Busy,
    Question,
    Bad,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// The confirmation's id; empty for the consent question.
    pub id: String,
    /// The box's time when an unanswered question counts as a no.
    pub until: f64,
}

/// The steps kept under the reply.
const STEPS: usize = 3;
/// The longest reply shown, in characters.
const MAX_TEXT: usize = 1400;
/// A sentence that turned out to hold nothing is forgotten after this (the
/// brain says nothing about a cough).
const READ_S: f64 = 4.0;
/// The longest overheard note the small bar opens for, in words.
const SHORT: usize = 7;
/// The longest text beside the pointer.
const TAG: usize = 34;
/// What was understood is shown this long when the work begins; then the bar
/// alone tells the steps, so the box does not cover the work.
const BEGIN_S: f64 = 2.6;
/// A question without buttons stays this long.
const ASKED_S: f64 = 60.0;
/// Something overheard is shown this long.
const NOTE_S: f64 = 3.0;

#[derive(Debug, Clone)]
pub struct View {
    pub lang: Lang,
    pub phase: Phase,
    /// What the user asked, as it was understood.
    pub request: String,
    /// What the agent writes.
    pub text: String,
    /// The last steps, the newest last.
    pub steps: Vec<String>,
    pub question: Option<Question>,
    pub mic: Mic,
    pub level: f32,
    /// The user is in the middle of a sentence.
    pub talking: bool,
    /// A step waits for the user's hands to leave the keyboard and mouse.
    pub waits: bool,
    reading: Option<f64>,
    note: Option<(String, f64)>,
    /// When the box goes away by itself.
    hide_at: Option<f64>,
    working: bool,
    /// Nothing works until the user tries again.
    broken: bool,
}

/// How long a text stays: time to read it, at least 5 s and at most a minute.
/// With nothing to read, only long enough to see that it is done.
fn reading_time(text: &str) -> f64 {
    match text.chars().count() {
        0 => 1.6,
        // A question waits for the user, who may have to think.
        _ if text.trim_end().ends_with(['?', '؟']) => ASKED_S,
        n => (4.0 + n as f64 * 0.07).clamp(5.0, 60.0),
    }
}

impl View {
    pub fn new(lang: Lang) -> View {
        View {
            lang,
            phase: Phase::Starting,
            request: String::new(),
            text: String::new(),
            steps: Vec::new(),
            question: None,
            mic: Mic::Off,
            level: 0.0,
            talking: false,
            waits: false,
            reading: None,
            note: None,
            hide_at: Some(0.0),
            working: false,
            broken: false,
        }
    }

    /// The word at the top of the box.
    pub fn status(&self) -> &'static str {
        let l = self.lang;
        match self.phase {
            Phase::Starting => l.starting(),
            Phase::Idle => l.ready(),
            Phase::Thinking => l.thinking(),
            Phase::Acting => l.acting(),
            Phase::Asking | Phase::Consent => l.asking(),
            Phase::Done => l.done(),
            Phase::Failed => l.problem(),
            Phase::Stopped => l.stopped(),
        }
    }

    /// The bar's one line. True: a hint, drawn fainter.
    pub fn bar(&self, now: f64) -> (String, bool) {
        let l = self.lang;
        let said = |t: &str| (t.to_string(), false);
        if self.broken {
            return said(l.try_again());
        }
        match self.phase {
            Phase::Starting => return (l.starting().into(), true),
            Phase::Asking | Phase::Consent => return said(l.asking()),
            _ => {}
        }
        if self.talking {
            return said(l.listening());
        }
        if self.working && self.waits {
            return said(l.your_hands());
        }
        if self.is_reading(now) {
            return said(l.reading());
        }
        if self.working {
            return match self.steps.last() {
                Some(step) => said(step),
                None => said(l.thinking()),
            };
        }
        if let Some((note, until)) = &self.note
            && now < *until
        {
            return (note.clone(), true);
        }
        let hint = match self.mic {
            Mic::On => l.say_it(),
            Mic::Off => l.mic_closed(),
            Mic::Silent => l.mic_silent(),
        };
        (hint.into(), true)
    }

    /// Nothing needs the user's eye: the bar shows no text and stays small.
    /// Speech shows in its mark alone, as a room may talk all day; only words
    /// short enough to have been a request are shown when they were none.
    pub fn calm(&self, now: f64) -> bool {
        let told = |(note, until): &(String, f64)| now < *until && note.split_whitespace().count() <= SHORT;
        !self.broken
            && !self.working
            && self.mic != Mic::Silent
            && !matches!(self.phase, Phase::Starting | Phase::Asking | Phase::Consent)
            && !self.note.as_ref().is_some_and(told)
    }

    /// What the agent does now, beside its pointer.
    pub fn tag(&self) -> Option<String> {
        self.working.then(|| match self.steps.last() {
            Some(step) if self.phase != Phase::Thinking => words::shorten(step, TAG),
            _ if self.phase == Phase::Asking => self.lang.asking().into(),
            _ => self.lang.thinking().into(),
        })
    }

    pub fn mark(&self, now: f64) -> Mark {
        match self.phase {
            Phase::Starting => Mark::Busy,
            Phase::Asking | Phase::Consent => Mark::Question,
            _ if self.talking => Mark::Sound,
            _ if self.working || self.is_reading(now) => Mark::Busy,
            Phase::Failed if self.visible(now) => Mark::Bad,
            _ => Mark::Rest,
        }
    }

    fn is_reading(&self, now: f64) -> bool {
        self.reading.is_some_and(|until| now < until)
    }

    /// The box under the bar is there.
    pub fn visible(&self, now: f64) -> bool {
        self.hide_at.is_none_or(|t| now < t)
    }

    /// Something moves by itself.
    pub fn animated(&self, now: f64) -> bool {
        matches!(self.mark(now), Mark::Sound | Mark::Busy)
    }

    /// A task is running.
    pub fn working(&self) -> bool {
        self.working
    }

    /// Yes and no buttons are shown.
    pub fn asks(&self) -> bool {
        self.question.is_some()
    }

    fn show(&mut self, phase: Phase, text: &str) {
        self.phase = phase;
        self.text = words::shorten_lines(text, MAX_TEXT);
        self.hide_at = None;
        self.reading = None;
    }

    fn end(&mut self, phase: Phase, text: &str, now: f64) {
        self.show(phase, text);
        self.working = false;
        self.question = None;
        self.hide_at = Some(now + reading_time(&self.text));
    }

    /// The user opened or closed the microphone.
    pub fn set_mic(&mut self, mic: Mic) {
        self.mic = mic;
        self.level = 0.0;
        if mic == Mic::Off {
            self.talking = false;
        }
    }

    /// A typed request went out.
    pub fn sent(&mut self, now: f64) {
        self.reading = Some(now + READ_S);
        self.note = None;
    }

    pub fn on(&mut self, e: &ToUi, now: f64) {
        match e {
            ToUi::Ready => {
                let hello = self.lang.hello();
                self.end(Phase::Idle, hello, now);
            }
            ToUi::Broken(why) => {
                self.show(Phase::Failed, why);
                self.working = false;
                self.question = None;
                self.broken = true;
            }
            ToUi::Starting => {
                self.show(Phase::Starting, "");
                self.request.clear();
                self.steps.clear();
                self.working = false;
                self.question = None;
                self.broken = false;
                self.hide_at = Some(0.0);
            }
            ToUi::Level(l) => self.level = l.clamp(0.0, 1.0),
            ToUi::Talking(true) => {
                self.talking = self.mic != Mic::Off;
                self.note = None;
            }
            ToUi::Talking(false) => {
                self.talking = false;
                self.reading = Some(now + READ_S);
            }
            ToUi::Mic(works) => {
                if self.mic != Mic::Off {
                    self.mic = if *works { Mic::On } else { Mic::Silent };
                    if !works && !self.working && !self.asks() {
                        let why = self.lang.mic_off();
                        self.end(Phase::Failed, why, now);
                    }
                }
            }
            ToUi::Overheard(text) => {
                self.reading = None;
                let heard = words::shorten(text, 60);
                self.note = Some((format!("{} {heard}", self.lang.heard()), now + NOTE_S));
            }
            ToUi::Mute => {
                self.reading = None;
                self.set_mic(Mic::Off);
            }
            ToUi::Task(title) => {
                if let Some(lang) = words::lang_of(title) {
                    self.lang = lang;
                }
                self.request = words::shorten(title, 160);
                self.steps.clear();
                self.working = true;
                self.show(Phase::Thinking, "");
                self.hide_at = Some(now + BEGIN_S);
            }
            ToUi::Thinking => {
                // Planning the next turn: keep what it last wrote on screen.
                if !matches!(self.phase, Phase::Asking | Phase::Consent) {
                    self.phase = Phase::Thinking;
                }
            }
            ToUi::Say(text) => {
                // A reply with no task running (a status answer after the
                // end, a saved rule) goes away once it was read.
                if self.working {
                    let phase = self.phase;
                    self.show(phase, text);
                    self.hide_at = Some(now + reading_time(&self.text));
                } else {
                    self.steps.clear();
                    self.request.clear();
                    self.end(Phase::Idle, text, now);
                }
            }
            ToUi::Step(step) => {
                if self.steps.last() != Some(step) {
                    self.steps.push(step.clone());
                }
                let extra = self.steps.len().saturating_sub(STEPS);
                self.steps.drain(..extra);
                if !matches!(self.phase, Phase::Asking | Phase::Consent) {
                    self.phase = Phase::Acting;
                }
            }
            ToUi::Glide { .. } | ToUi::Press => {}
            ToUi::Draw(Draw::Answer(text)) => self.on(&ToUi::Say(text.clone()), now),
            ToUi::Draw(_) => {}
            ToUi::Ask { id, text, seconds } => {
                self.show(Phase::Asking, text);
                self.question = Some(Question {
                    id: id.clone(),
                    until: now + seconds.max(1.0),
                });
            }
            ToUi::Consent { recipients } => {
                let text = words::consent(self.lang, recipients);
                self.show(Phase::Consent, &text);
                self.question = Some(Question {
                    id: String::new(),
                    until: f64::INFINITY,
                });
            }
            ToUi::AskGone => {
                if self.phase != Phase::Consent {
                    self.question = None;
                }
                if self.phase == Phase::Asking {
                    self.show(Phase::Thinking, "");
                    self.hide_at = Some(now);
                }
            }
            ToUi::Done { ok, text } => {
                // The task may have written its answer with `say` and then
                // ended with a bare word: the answer stays.
                let keep = text.trim().is_empty() || text.trim().eq_ignore_ascii_case("done");
                let text = if keep { self.text.clone() } else { text.clone() };
                self.end(if *ok { Phase::Done } else { Phase::Stopped }, &text, now);
            }
            ToUi::Problem(text) => self.end(Phase::Failed, text, now),
            ToUi::Stopped(why) => self.end(Phase::Stopped, words::why(self.lang, *why), now),
        }
    }

    /// The user answered (or the time was up): the question that was open.
    pub fn answered(&mut self) -> Option<Question> {
        let q = self.question.take()?;
        self.show(Phase::Thinking, "");
        Some(q)
    }
}

/// A rectangle in physical pixels: left, top, width, height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn holds(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// How long the pointer travels: longer for a longer way, slow enough for the
/// eye to follow and never so long that the agent feels slow.
pub fn travel_ms(distance: f64, scale: f64) -> u32 {
    let d = distance / scale.max(0.5);
    if d < 2.0 {
        return 0;
    }
    (150.0 + d * 0.24).clamp(170.0, 420.0) as u32
}

/// Progress along the way for a share of the time, both 0 to 1: it leaves
/// quickly and settles softly.
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// The place between two points: a hand moves in a light curve.
pub fn on_the_way(from: (f64, f64), to: (f64, f64), share: f64) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = dx.hypot(dy);
    if long < 1.0 || share >= 1.0 {
        return to;
    }
    let bend = (share * std::f64::consts::PI).sin() * (long * 0.11).min(70.0);
    (
        from.0 + dx * share + dy / long * bend,
        from.1 + dy * share - dx / long * bend,
    )
}

#[cfg(test)]
mod tests {
    use super::super::Why;
    use super::*;

    fn view() -> View {
        let mut v = View::new(Lang::En);
        assert!(!v.visible(0.0), "only the bar shows that it starts");
        v.on(&ToUi::Ready, 0.0);
        v.set_mic(Mic::On);
        v
    }

    #[test]
    fn it_greets_then_only_the_bar_stays() {
        let v = view();
        assert_eq!((v.phase, v.mark(1.0)), (Phase::Idle, Mark::Rest));
        assert!(v.visible(1.0) && !v.visible(60.0));
        assert_eq!(v.bar(60.0), (Lang::En.say_it().to_string(), true));
    }

    #[test]
    fn a_spoken_task_from_start_to_end() {
        let mut v = view();
        v.on(&ToUi::Talking(true), 1.0);
        v.on(&ToUi::Level(3.0), 1.0);
        assert_eq!((v.level, v.mark(1.0)), (1.0, Mark::Sound));
        v.on(&ToUi::Talking(false), 2.0);
        assert_eq!((v.bar(2.1).0.as_str(), v.mark(2.1)), (Lang::En.reading(), Mark::Busy));
        v.on(&ToUi::Task("open notepad".into()), 2.4);
        assert_eq!(v.phase, Phase::Thinking);
        for s in ["a", "b", "b", "c", "d"] {
            v.on(&ToUi::Step(s.into()), 3.0);
        }
        assert_eq!(v.steps, ["b", "c", "d"], "the last steps, no repeats");
        assert_eq!(v.bar(3.0), ("d".to_string(), false));
        assert!(v.visible(3.0) && !v.visible(8.0), "then only the bar tells the steps");
        assert!(!v.calm(8.0));
        assert_eq!(v.tag().as_deref(), Some("d"));
        let text = "Notepad is open".to_string();
        v.on(&ToUi::Done { ok: true, text }, 9.0);
        assert_eq!((v.phase, v.text.as_str()), (Phase::Done, "Notepad is open"));
        assert!(v.visible(13.0) && !v.visible(60.0));
    }

    #[test]
    fn an_instant_step_says_done_and_leaves() {
        let mut v = view();
        v.on(&ToUi::Task("open notepad".into()), 1.0);
        let text = String::new();
        v.on(&ToUi::Done { ok: true, text }, 1.3);
        assert!(v.visible(2.0) && !v.visible(4.0));
    }

    #[test]
    fn an_answer_written_before_a_bare_done_stays() {
        let mut v = view();
        v.on(&ToUi::Task("what is this".into()), 0.0);
        v.on(&ToUi::Say("A spreadsheet of sales.".into()), 1.0);
        let text = "done".to_string();
        v.on(&ToUi::Done { ok: true, text }, 2.0);
        assert_eq!(v.text, "A spreadsheet of sales.");
    }

    #[test]
    fn a_question_stays_until_it_was_answered() {
        let mut v = view();
        v.on(&ToUi::Task("find me a job".into()), 0.0);
        let text = "What kind of job?".to_string();
        v.on(&ToUi::Done { ok: true, text }, 2.0);
        assert!(v.visible(50.0) && !v.asks());
        v.on(&ToUi::Task("electronics".into()), 51.0);
        assert!(v.text.is_empty());
    }

    #[test]
    fn it_listens_while_it_works() {
        let mut v = view();
        v.on(&ToUi::Task("translate the page".into()), 0.0);
        v.on(&ToUi::Talking(true), 1.0);
        assert_eq!(v.bar(1.0).0, Lang::En.listening());
        v.on(&ToUi::Step("Clicking here".into()), 1.2);
        assert_eq!((v.mark(1.2), v.phase), (Mark::Sound, Phase::Acting));
        v.on(&ToUi::Talking(false), 2.0);
        v.on(&ToUi::Say("Next: open the mail".into()), 2.4);
        assert!(v.working() && v.visible(4.0) && !v.visible(60.0));
        assert_eq!(v.bar(2.5).0, "Clicking here");
        v.waits = true;
        assert_eq!(v.bar(2.5).0, Lang::En.your_hands());
    }

    #[test]
    fn talk_that_is_no_request_is_shown_for_a_moment_and_changes_nothing() {
        let mut v = view();
        v.on(&ToUi::Talking(true), 70.0);
        v.on(&ToUi::Talking(false), 71.0);
        v.on(&ToUi::Overheard("so I told him".into()), 71.3);
        assert!(!v.visible(71.3), "no box for it");
        assert!(v.bar(71.5).0.ends_with("so I told him"));
        assert!(
            !v.calm(71.5) && v.calm(80.0),
            "the bar opens for it, then is small again"
        );
        let long = "and then we all went to the station together yesterday".to_string();
        v.on(&ToUi::Overheard(long), 75.0);
        assert!(v.calm(75.5), "talk in the room does not open the bar");
        assert_eq!(v.bar(80.0).0, Lang::En.say_it());
        v.on(&ToUi::Talking(false), 90.0);
        assert_eq!(v.bar(99.0).0, Lang::En.say_it(), "a cough is forgotten");
    }

    #[test]
    fn the_microphone_closes_and_tells_when_it_gives_nothing() {
        let mut v = view();
        v.on(&ToUi::Mute, 70.0);
        assert_eq!(v.bar(70.0).0, Lang::En.mic_closed());
        v.on(&ToUi::Mic(false), 71.0);
        assert_eq!(v.mic, Mic::Off, "closed by the user, so nothing is wrong");
        v.set_mic(Mic::On);
        v.on(&ToUi::Mic(false), 80.0);
        assert_eq!(v.bar(80.0).0, Lang::En.mic_silent());
        assert!(v.visible(80.0));
        v.on(&ToUi::Mic(true), 82.0);
        assert_eq!(v.mic, Mic::On);
    }

    #[test]
    fn a_question_waits_for_an_answer_and_is_asked_once() {
        let mut v = view();
        v.on(&ToUi::Task("pay it".into()), 0.0);
        let (id, text) = ("c1".to_string(), "Pay 20 dollars?".to_string());
        let seconds = 60.0;
        v.on(&ToUi::Ask { id, text, seconds }, 10.0);
        assert!(v.asks());
        assert_eq!(v.question.as_ref().unwrap().until, 70.0);
        let mut spoken = v.clone();
        spoken.on(&ToUi::Talking(true), 10.5);
        assert!(spoken.asks(), "yes and no can be said too");
        spoken.on(&ToUi::AskGone, 11.0);
        assert!(!spoken.asks() && spoken.working());
        assert_eq!(v.answered().unwrap().id, "c1");
        assert_eq!(v.answered(), None);
        v.on(&ToUi::Stopped(Why::Escape), 11.0);
        assert!(!v.asks() && !v.working());
    }

    #[test]
    fn it_breaks_and_starts_again() {
        let mut v = view();
        v.on(&ToUi::Broken("no model".into()), 1.0);
        assert!(v.visible(1e9) && !v.calm(1e9));
        assert_eq!(v.bar(2.0).0, Lang::En.try_again());
        v.on(&ToUi::Starting, 3.0);
        assert!(!v.visible(3.0));
        assert_eq!(v.mark(3.0), Mark::Busy);
        v.on(&ToUi::Ready, 5.0);
        assert!(v.calm(5.0) && v.tag().is_none());
    }

    #[test]
    fn a_rectangle_holds_its_points() {
        let r = Rect {
            x: 100.0,
            y: 40.0,
            w: 1000.0,
            h: 700.0,
        };
        assert!(r.holds(100.0, 40.0) && !r.holds(1100.0, 41.0));
    }

    #[test]
    fn the_pointer_travels_fast_and_arrives() {
        assert_eq!(travel_ms(0.0, 1.0), 0);
        assert!((170..=420).contains(&travel_ms(40.0, 1.0)));
        assert_eq!(travel_ms(1e6, 1.25), 420);
        assert_eq!((ease(0.0), ease(1.0), ease(7.0)), (0.0, 1.0, 1.0));
        assert!(ease(0.5) > 0.5);
    }
}
