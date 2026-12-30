//! Ways that need no thought: what one order says is done at once, and it is
//! looked at whether it really happened. "Here it is" is said only of what
//! is there.

use std::time::{Duration, Instant};

use super::{Conductor, Cut, End, Heard, Out, Work};
use crate::eye::windows as win;
use crate::guard;
use crate::hand::files::{self, Deal};
use crate::hand::open::{self, Door};
use crate::hand::sound::{self, Level, Play};
use crate::hand::{Aim, Did, Miss};
use crate::mind::Page;
use crate::mind::draw::{self, Mark as Line};
use crate::mind::find;
use crate::mind::plan::Deed;
use crate::mind::sense::{DEEDS, Quick, Whose};
use crate::reflex;
use crate::settings::in_arabic;
use crate::words::{fold, has, speaks, tokens};
use crate::world::{Found, Mark, Rect, Role, World};

/// Words that mean the page in front, and the web as a whole.
const HERE: [&str; 9] = ["here", "this", "this page", "this site", "this website", "the page", "هنا", "هذه الصفحة", "هذا الموقع"];
const WEB: [&str; 11] = ["the web", "web", "internet", "the internet", "google", "online", "الويب", "الإنترنت", "النت", "جوجل", "غوغل"];

/// Where the words of a search stand in the address of a site.
const SEARCHES: [(&str, &str); 14] = [
    ("youtube.com", "https://www.youtube.com/results?search_query="),
    ("google.com", "https://www.google.com/search?q="),
    ("ar.wikipedia.org", "https://ar.wikipedia.org/w/index.php?search="),
    ("wikipedia.org", "https://en.wikipedia.org/w/index.php?search="),
    ("amazon.com", "https://www.amazon.com/s?k="),
    ("github.com", "https://github.com/search?q="),
    ("reddit.com", "https://www.reddit.com/search/?q="),
    ("linkedin.com", "https://www.linkedin.com/search/results/all/?keywords="),
    ("facebook.com", "https://www.facebook.com/search/top?q="),
    ("x.com", "https://x.com/search?q="),
    ("tiktok.com", "https://www.tiktok.com/search?q="),
    ("netflix.com", "https://www.netflix.com/search?q="),
    ("maps.google.com", "https://www.google.com/maps/search/"),
    ("bing.com", "https://www.bing.com/search?q="),
];

fn is(s: &str, list: &[&str]) -> bool {
    list.iter().any(|w| fold(w) == fold(s))
}

/// The words as they stand in an address.
fn coded(s: &str) -> String {
    s.trim().bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

pub fn browser(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "chromium.exe"].contains(&name.as_str())
}

fn tabs(w: &World) -> Vec<Mark> {
    w.things.iter().filter(|t| t.frame && t.role == Role::Tab).map(|t| Mark::of(t, w)).collect()
}

/// Something the eye found.
pub(super) struct Seen {
    pub at: Rect,
    /// It is one of the things of the list.
    pub mark: Option<Mark>,
}

/// How a step that takes no thought went.
pub(super) enum Way {
    /// Done, with a word for the owner.
    Done(String),
    End(End),
    /// It was not this simple: the mind has to find a way.
    Think(String),
}

impl Conductor {
    /// `again`: the same was asked and done a moment ago.
    pub(super) fn quick(&mut self, q: &Quick, work: &mut Work, again: bool) -> Way {
        (self.out)(Out::Doing(q.line()));
        let said = work.said();
        let ar = in_arabic(&said);
        if let Quick::Show(what) = q {
            return self.points(what, work);
        }
        if q.sounds() {
            return match self.sounds(q, &said) {
                Ok(d) => Way::Done(d),
                Err(Miss::Stopped) => Way::End(End::Stopped),
                Err(m) => Way::End(End::Failed(m.told())),
            };
        }
        let r = match q {
            Quick::Open(n) => self.come_to(n, &said),
            Quick::Scroll { down, slowly: true } => return Way::End(self.flow(*down)),
            Quick::Scroll { down, .. } => self.hand.scroll(*down),
            _ => self.direct(q, &said),
        };
        match r {
            Ok(did) if did.there && again => Way::Think(format!("{} was done a moment ago and is in front, but the owner asks once more: they want something else than what is on the screen now. Find out what from their words", q.line())),
            Ok(did) if did.there => Way::Done(match q {
                Quick::Home(n) => if ar { format!("أنت في الصفحة الرئيسية: {n}") } else { format!("This is the start page of {n}") },
                _ => {
                    let n = if let Quick::Open(n) = q { n.as_str() } else { "" };
                    if ar { format!("«{n}» أمامك الآن") } else { format!("{n} is in front of you already") }
                }
            }),
            // By its real name, so that it is known what "it" is afterwards.
            Ok(_) if let Quick::File(d, _, to) = q => Way::Done(Quick::File(*d, self.dealt.clone(), if *d == Deal::Rename { self.dealt.clone() } else { to.clone() }).done(&said)),
            Ok(did) if did.changed => Way::Done(q.done(&said)),
            Ok(_) => match q {
                Quick::Scroll { .. } => Way::Done(if ar { "هنا تنتهي الصفحة" } else { "The page ends here" }.into()),
                Quick::Back => Way::End(End::Failed(if ar { "لا توجد صفحة سابقة" } else { "There is no page before this one" }.into())),
                Quick::Do(i) if DEEDS[*i].name == "reopen tab" => Way::End(End::Failed(if ar { "لا توجد صفحة مغلقة لأعيدها" } else { "There is no closed page to bring back" }.into())),
                Quick::Do(_) => Way::Done(q.done(&said)),
                _ => Way::Think(format!("{} changed nothing on the screen", q.line())),
            },
            Err(Miss::Stopped) => Way::End(End::Stopped),
            // There is nothing to find a way to.
            Err(Miss::Failed(e)) if matches!(q, Quick::Window(..)) && e.starts_with("no open window") => {
                let n = if let Quick::Window(_, n) = q { n.as_str() } else { "" };
                Way::Done(if ar { format!("«{n}» ليس مفتوحًا") } else { format!("{n} is not open") })
            }
            Err(Miss::Refused(what, _)) if matches!(q, Quick::Window(Deed::Close, _) | Quick::Do(_)) => {
                // It sounded like closing, but no such word was written down.
                let ask = if ar { format!("هل أغلق «{what}»؟") } else { format!("Shall I close {what}?") };
                match self.ask(&ask) {
                    Err(e) => Way::End(e),
                    Ok(a) if reflex::yes(&a) => match self.direct(q, &format!("{said}\nclose")) {
                        Ok(_) => Way::Done(q.done(&said)),
                        Err(m) => Way::End(End::Failed(m.told())),
                    },
                    Ok(_) => Way::End(End::Done(if ar { "حسنًا، تركته" } else { "All right, I left it" }.into())),
                }
            }
            // Only what stands in front could be another way to it.
            Err(m) if let Quick::File(_, what, _) = q && !matches!(self.sight.fresh().named(what), Found::Here(_)) => Way::End(End::Failed(match m {
                Miss::Refused(..) if ar => format!("لم ألمس «{what}»"),
                Miss::Refused(..) => format!("I left {what} as it is"),
                _ if ar => format!("لم أجد «{what}» في مجلداتك أو لم يسمح ويندوز بذلك"),
                m => m.told(),
            })),
            Err(m) => Way::Think(format!("{}: {}", q.line(), m.told())),
        }
    }

    /// The same for the steps of a plan.
    pub(super) fn direct(&mut self, q: &Quick, said: &str) -> Result<Did, Miss> {
        match q {
            Quick::Open(n) => self.open(n, said),
            Quick::Home(n) => self.home_of(n, said),
            Quick::Search(w, p) => self.search(w, p, said),
            Quick::Window(d, n) => self.window(*d, n, said),
            Quick::Scroll { down, .. } => self.hand.scroll(*down),
            Quick::Back => {
                let w = self.sight.fresh();
                match w.things.iter().find(|t| t.frame && t.enabled && t.role == Role::Button && ["back", "رجوع", "للخلف", "الرجوع"].iter().any(|b| fold(b) == fold(&t.name))) {
                    Some(t) => self.hand.press(&Mark::of(t, &w), said, false),
                    None => self.hand.key("alt+left", said, false),
                }
            }
            Quick::Do(i) => self.small(*i, said),
            Quick::File(deal, a, b) => self.file(*deal, a, b, said),
            Quick::Volume(..) | Quick::Play(_) => self.sounds(q, said).map(|_| Did::new(true)),
            // These are answered before a plan is made.
            Quick::Show(_) | Quick::Again => Err(Miss::Failed("that is no step of a plan".into())),
        }
    }

    /// Sound and playing beside the work that runs: nobody waits for silence
    /// until a picture is painted.
    pub(crate) fn aside(&mut self) {
        while let Ok(o) = self.asides.try_recv() {
            for q in o.steps.iter().filter(|q| q.sounds()) {
                let (Ok(d) | Err(d)) = self.sounds(q, &o.said).map_err(|m| m.told());
                (self.out)(Out::Added(d.clone()));
                self.course.add(format!("\"{}\" (done beside the work: {d})", crate::course::quiet(&o.said)));
            }
        }
    }

    /// What is only heard. Gives the words for the owner.
    fn sounds(&mut self, q: &Quick, said: &str) -> Result<String, Miss> {
        match q {
            Quick::Volume(whose, level) => self.loud(*whose, *level, said),
            Quick::Play(p) => self.plays(*p, said),
            _ => Err(Miss::Failed("that is nothing to hear".into())),
        }
    }

    /// The sound of what is watched, or of the computer: never one for the
    /// other. The knob on the page first, else the one Windows has for the
    /// program; both to the very number.
    fn loud(&mut self, whose: Whose, level: Level, said: &str) -> Result<String, Miss> {
        let ar = in_arabic(said);
        let (w, heard) = (self.sight.fresh(), self.sound.heard());
        let front = w.window.exe.clone();
        let here = heard.iter().any(|h| h.eq_ignore_ascii_case(&front));
        // Some players hide it until the owner's own mouse lies on their
        // loudspeaker: then it is the knob of Windows.
        let knob = w.things.iter().find(|t| t.role == Role::Slider && t.enabled && ["volume", "sound", "صوت"].iter().any(|n| fold(&t.name).contains(n)));
        let tells = |what: &str, (n, mute): (u8, bool)| match (mute, ar) {
            (true, true) => format!("{what}: بلا صوت"),
            (true, false) => format!("{what}: mute"),
            (false, true) => format!("{what}: {n}٪"),
            (false, false) => format!("{what}: {n}%"),
        };
        if whose == Whose::Computer || (whose == Whose::Any && !here && knob.is_none()) {
            let what = if ar { "صوت الحاسوب" } else { "Sound of the computer" };
            return self.knob(None, level).map(|n| tells(what, n)).ok_or(Miss::Failed(if ar { "ويندوز لا يسمح لي بتغيير الصوت" } else { "Windows does not let me change the sound" }.into()));
        }
        let what = if ar { "صوت الفيديو" } else { "Sound of the video" };
        if let Some(k) = knob
            && let Some((now, a, b)) = scale(&k.state)
        {
            let (to, mute) = level.from(((now - a) / (b - a) * 100.0).round() as u8, false);
            let to = if mute { 0 } else { to };
            if self.hand.slide(&Mark::of(k, &w), a + (b - a) * to as f64 / 100.0).is_ok()
                && let Found::Here(t) = self.sight.fresh().find(&Mark::of(k, &w))
                && scale(&t.state).is_some_and(|(n, ..)| ((n - a) / (b - a) * 100.0 - to as f64).abs() <= 2.0)
            {
                return Ok(tells(what, (to, mute)));
            }
        }
        // The program in front, when it is heard or nothing else is.
        let of = if here || heard.is_empty() { Some(front.clone()) } else { heard.first().cloned() };
        let app = of.as_deref().filter(|o| !o.eq_ignore_ascii_case(&front)).map(sound::stem);
        match of.and_then(|o| self.knob(Some(&o), level)) {
            Some(n) => Ok(tells(&app.unwrap_or(what.into()), n)),
            None => Err(Miss::Failed(if ar { "لا أسمع شيئًا يعمل الآن" } else { "I hear nothing that plays now" }.into())),
        }
    }

    fn knob(&self, of: Option<&str>, level: Level) -> Option<(u8, bool)> {
        let (now, mute) = self.sound.level(of)?;
        let to = level.from(now, mute);
        self.sound.set(of, to.0, to.1).then_some(to)
    }

    /// Pause is not play: a film that rests is not started by "pause". The
    /// button on the page tells by its name what it would do.
    fn plays(&mut self, what: Play, said: &str) -> Result<String, Miss> {
        const PAUSE: &[&str] = &["pause", "إيقاف مؤقت", "إيقاف", "pausar", "mettre en pause"];
        const GO: &[&str] = &["play", "تشغيل", "resume", "lecture", "reproducir"];
        const NEXT: &[&str] = &["next", "next video", "التالي", "next track"];
        const PREVIOUS: &[&str] = &["previous", "previous video", "السابق", "previous track"];
        let ar = in_arabic(said);
        let t = |a: &str, e: &str| Ok(if ar { a } else { e }.to_string());
        // The button, what stands in its place when it is done, and whether
        // the film plays then.
        let (names, then, wants, done) = match what {
            Play::Pause => (PAUSE, GO, Some(false), t("أوقفته", "Paused")),
            Play::Go => (GO, PAUSE, Some(true), t("يعمل الآن", "It plays")),
            Play::Next => (NEXT, NEXT, None, t("التالي", "The next one")),
            Play::Previous => (PREVIOUS, PREVIOUS, None, t("السابق", "The one before")),
        };
        let of = self.sight.fresh().window.exe.clone();
        let state = self.sound.plays(&of);
        // Looked for anew each time: a player shows its buttons only when it
        // is touched, and calls them otherwise under a pointer. As long as
        // "Pause" stands there it plays, so a second press starts nothing;
        // "Next" is pressed once.
        for _ in 0..if wants.is_some() { 3 } else { 1 } {
            let Some(b) = self.player(names) else { break };
            let pressed = match self.hand.press(&b, said, false) {
                Ok(d) => d,
                Err(Miss::Stopped) => return Err(Miss::Stopped),
                Err(Miss::Covered(..) | Miss::Gone(_)) => continue,
                Err(_) => break,
            };
            let began = Instant::now();
            while began.elapsed() < Duration::from_millis(700) {
                let so = match wants {
                    None => pressed.changed,
                    Some(_) => (self.player(names).is_none() && self.player(then).is_some()) || (state.is_some() && self.sound.plays(&of) == wants),
                };
                if so {
                    return done;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        if self.sound.play(&of, what) {
            return done;
        }
        // It is so already, or there is nothing to say it to.
        let already = wants.is_some() && (state == wants || self.player(then).is_some());
        match what {
            Play::Pause if already => t("هو متوقف أصلًا", "It rests already"),
            Play::Go if already => t("هو يعمل أصلًا", "It plays already"),
            _ => Err(Miss::Failed(if ar { "لا أجد فيديو أو أغنية هنا" } else { "I find no video or song here" }.into())),
        }
    }

    /// The button of the player in front that is called so. Of several the
    /// one with a key, "Pause (k)", is the player's own; without one nobody
    /// knows which film is meant.
    fn player(&self, names: &[&str]) -> Option<Mark> {
        let w = self.sight.fresh();
        let all: Vec<_> = w.things.iter().filter(|t| t.role == Role::Button && t.enabled && !t.frame && names.iter().any(|n| bare(&t.name) == fold(n))).collect();
        let own: Vec<_> = if all.len() > 1 { all.into_iter().filter(|t| bare(&t.name) != fold(&t.name)).collect() } else { all };
        if let [one] = own[..] { Some(Mark::of(one, &w)) } else { None }
    }

    /// "Where is it?", "show me": a ring around the thing, an arrow, and a
    /// word. What was not found is not said to be shown.
    fn points(&mut self, what: &str, work: &mut Work) -> Way {
        (work.drawn, work.pointed) = (true, true);
        self.hand.still(Duration::from_millis(170), Duration::from_millis(1500));
        let seen = match self.sees(what) {
            Ok(s) => s,
            Err(_) => return Way::End(End::Stopped),
        };
        let Some(s) = seen else {
            return Way::End(End::Failed(not_seen(what, &work.said())));
        };
        (self.hand.show)(Aim::Wipe);
        // "Highlight it" is a marker over it, not a ring around it.
        let marker = speaks(&work.said(), &["highlight", "underline", "marker", "ظلل", "سطر"]);
        if (if marker { self.hand.light(s.at) } else { self.ring(&s.at, 0xF03A3A) }).is_err() {
            return Way::End(End::Stopped);
        }
        (self.hand.show)(Aim::Away);
        let t = Quick::Show(what.into()).done(&work.said());
        (self.out)(Out::Shows(t.clone(), vec![s.at]));
        Way::Done(t)
    }

    /// A ring of its own pen around this place.
    fn ring(&mut self, t: &Rect, colour: u32) -> Result<(), Miss> {
        let (dx, dy) = (t.w / 7 + 10, t.h / 5 + 9);
        let r = Rect::new(t.x - dx, t.y - dy, t.w + 2 * dx, t.h + 2 * dy).meet(&crate::face::window::whole());
        let r = if r.empty() { *t } else { r };
        (self.hand.show)(Aim::Sheet(r));
        self.hand.ink(&draw::pixels(&draw::plain(("oval", 1.0, 1.0))[0], &r), colour)
    }

    /// Finds a thing that somebody describes: by its very name, else with
    /// the eyes: where is it, and, close by, is it that? None: it is not on
    /// the screen.
    pub(super) fn sees(&mut self, what: &str) -> Result<Option<Seen>, Miss> {
        // The second look at what no list knows needs a word to look for.
        if what.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            return Ok(None);
        }
        let w = self.sight.fresh();
        if let Some(t) = w.called(what) {
            return Ok(Some(Seen { at: t.at, mark: t.role.acts().then(|| Mark::of(t, &w)) }));
        }
        let front = self.sight.pixels(false);
        let screen = crate::face::window::whole();
        // What the front window does not have, another one may have.
        let small = front.as_ref().is_none_or(|(at, _)| find::same(at, &screen) < 0.8);
        for (all, half) in [(false, false), (true, false), (false, true)] {
            if all && !small {
                continue;
            }
            let Some((at, px)) = (if all { self.sight.pixels(true) } else { front.clone() }) else { continue };
            // Small things are lost in the whole: then one half after the other.
            let parts = match half {
                false => vec![at],
                true if at.w > 1100 => vec![Rect::new(at.x, at.y, at.w * 11 / 20, at.h), Rect::new(at.x + at.w * 9 / 20, at.y, at.w * 11 / 20, at.h)],
                true => vec![Rect::new(at.x, at.y, at.w, at.h * 11 / 20), Rect::new(at.x, at.y + at.h * 9 / 20, at.w, at.h * 11 / 20)],
            };
            for part in parts {
                let part = part.meet(&at);
                let Some(r) = self.looks(find::place(what, self.shot(&px, &at, &part)?))?.and_then(|l| find::read(&l, &part)) else { continue };
                let near = find::close(&r, &at);
                // A place as big as all that was looked at is no place.
                if r.w * r.h > part.w * part.h * 17 / 20 || self.looks(find::there(what, self.shot(&px, &at, &near)?))?.as_deref() != Some("yes") {
                    continue;
                }
                // The thing of the list that stands there knows its borders better.
                let best = if all { None } else { w.things.iter().filter(|t| t.role != Role::Page && !t.at.empty()).map(|t| (find::same(&t.at, &r), t)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > 0.4).map(|b| b.1) };
                return Ok(Some(best.map_or(Seen { at: r, mark: None }, |t| Seen { at: t.at, mark: t.role.acts().then(|| Mark::of(t, &w)) })));
            }
        }
        Ok(None)
    }

    fn shot(&self, px: &[u8], at: &Rect, part: &Rect) -> Result<Vec<u8>, Miss> {
        use crate::eye::picture::{cut, within};
        let p = part.meet(at);
        within(&cut(px, at, &p), p.w as u32, p.h as u32, find::FINE).map_err(|e| Miss::Failed(e.to_string()))
    }

    /// One question about a picture, one line as the answer.
    fn looks(&self, page: Page) -> Result<Option<String>, Miss> {
        use std::sync::mpsc::RecvTimeoutError::Timeout;
        let (lines, thinker, cut) = self.thinks(page);
        let line = loop {
            match lines.recv_timeout(Duration::from_millis(40)) {
                Err(Timeout) if self.stopped() => break Err(Miss::Stopped),
                Err(Timeout) => {}
                Ok(Ok(l)) => break Ok(Some(l.trim().to_lowercase())),
                _ => break Ok(None),
            }
        };
        cut.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(lines);
        let _ = thinker.join();
        line
    }

    /// Presses what no list knows, where the eyes see it.
    pub(super) fn by_sight(&mut self, name: &str, work: &Work, sure: bool) -> Result<Did, Miss> {
        let Some(s) = self.sees(name)? else { return Err(Miss::Gone(name.into())) };
        if let Some(m) = s.mark {
            return self.hand.press(&m, &work.said(), sure);
        }
        let (w, (x, y)) = (self.sight.fresh(), s.at.middle());
        let r = w.window.at;
        if !r.holds(x, y) {
            return Err(Miss::Gone(name.into()));
        }
        self.hand.point((x - r.x) * 1000 / r.w, (y - r.y) * 1000 / r.h, name, &w, &work.said(), sure)
    }

    /// A file or folder of the owner. What goes to the bin is asked about by
    /// its whole name; everything else can be taken back and loses nothing.
    fn file(&mut self, deal: Deal, what: &str, to: &str, said: &str) -> Result<Did, Miss> {
        if !speaks(said, match deal {
            Deal::New => &["folder", "directory", "مجلد", "دوسي", "ملف"],
            Deal::Copy => &["copy", "duplicate", "backup", "put", "نسخ", "انسخ", "نسخة", "كوبي", "ضع", "حط"],
            Deal::Move => &["move", "put", "bring", "take", "send", "place", "store", "sort", "نقل", "انقل", "ضع", "حط", "دير", "حول"],
            Deal::Rename => &["rename", "name", "call", "سم", "سمي", "سميه", "اسم", "اسمه", "بدل"],
            Deal::Trash => &["delete", "remove", "trash", "bin", "throw", "clean", "get rid", "حذف", "مسح", "حيد", "سلة"],
        }) {
            return Err(Miss::Refused(what.into(), "it changes files"));
        }
        let p = files::plan(deal, what, to, &self.home).map_err(Miss::Failed)?;
        if deal == Deal::Trash {
            let name = p.what.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let dir = p.what.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().into_owned();
            let q = if in_arabic(said) { format!("هل أنقل «{name}» من {dir} إلى سلة المحذوفات؟") } else { format!("Shall I put \"{name}\" from {dir} into the recycle bin?") };
            match self.ask(&q) {
                Ok(a) if reflex::yes(&a) => {}
                Ok(_) => return Err(Miss::Refused(name, "the owner said no")),
                Err(_) => return Err(Miss::Stopped),
            }
        }
        files::done(&p, what).map_err(Miss::Failed)?;
        self.dealt = p.to.file_name().or(p.what.file_name()).unwrap_or_default().to_string_lossy().into_owned();
        // The owner sees where it is now.
        if matches!(deal, Deal::New | Deal::Copy | Deal::Move)
            && let Some(dir) = p.to.parent()
            && !self.home.starts_with("Z:/")
        {
            let _ = self.open(&dir.display().to_string(), said);
        }
        Ok(Did::new(true))
    }

    /// A picture of the whole screen, kept where Windows keeps them.
    fn snap(&mut self) -> Result<Did, Miss> {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let at = crate::face::window::whole();
        let px = crate::eye::picture::shown(at, &self.sight.fresh().window);
        let jpg = crate::eye::picture::small(&px, at.w as u32, at.h as u32, u32::MAX).map_err(|e| Miss::Failed(e.to_string()))?;
        // SAFETY: a plain question.
        let t = unsafe { GetLocalTime() };
        let dir = files::folder("pictures", &self.home).map_err(Miss::Failed)?.join("Screenshots");
        let name = format!("Sky {}-{:02}-{:02} {:02}{:02}{:02}.jpg", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(name), jpg)).map_err(|e| Miss::Failed(e.to_string()))?;
        Ok(Did::new(true))
    }

    /// Go to something. Who asks for the browser while a page of it is in
    /// front wants out of that page: a new one.
    fn come_to(&mut self, name: &str, said: &str) -> Result<Did, Miss> {
        let w = self.sight.fresh();
        if browser(&w.window.exe) && open::called(name) == fold(&w.window.app) && !w.address().is_empty() {
            return self.hand.key("ctrl+t", said, false).map(|_| Did::new(true));
        }
        self.open(name, said)
    }

    pub(super) fn open(&mut self, name: &str, said: &str) -> Result<Did, Miss> {
        let w = self.sight.fresh();
        let whole = open::which(name, &w, &[]) == Some(open::Which::Window(w.window.handle)) && open::whole(name, w.window.handle, &w);
        // An address with a page behind it is another page of the same site.
        if fold(&w.window.title) == fold(name) || whole || (!name.trim_end_matches('/').contains('/') && open::on(name, &w)) {
            return Ok(Did::already());
        }
        let tabs = self.sight.tabs();
        let Some(door) = open::door(name, &w, &tabs, self.opener.as_mut(), &self.home) else {
            // "Open the result": something on the screen has that name.
            return match w.named(name) {
                Found::Here(t) => self.hand.press(&Mark::of(t, &w), said, false),
                Found::Unclear(n) => Err(Miss::Unclear(name.into(), n)),
                Found::Gone => Err(Miss::Failed(format!("nothing called \"{name}\" was found on this computer: press what is on the screen, or search on \"the web\""))),
            };
        };
        match door {
            Door::Tab(m) if w.things.iter().any(|t| t.role == Role::Tab && t.id == m.id && t.state == "selected") => Ok(Did::already()),
            Door::Tab(m) => self.hand.press(&m, said, false),
            Door::Window(h) => {
                win::opens(Some(h));
                self.opener.bring(h);
                self.come(&w, 3)
            }
            Door::TabIn(h, m) => {
                win::opens(Some(h));
                self.opener.bring(h);
                self.come(&w, 3)?;
                self.hand.press(&m, said, false)
            }
            Door::Start(what, _) => self.start(&what, &w),
        }
    }

    fn start(&mut self, what: &str, w: &World) -> Result<Did, Miss> {
        win::opens(None);
        self.opener.start(what).map_err(Miss::Failed)?;
        self.come(w, 15)
    }

    /// The start page of a site: not only the site, whatever is open of it.
    fn home_of(&mut self, name: &str, said: &str) -> Result<Did, Miss> {
        let mut w = self.sight.fresh();
        let here = name.is_empty() || is(name, &HERE);
        if !here && !open::on(name, &w) {
            let was = w.clone();
            self.open(name, said)?;
            w = self.sight.fresh();
            // It was not open before: then it begins at its start page.
            if !open::on(name, &w) || !path(&w.address()) {
                return Ok(Did::new(w.differs(&was)));
            }
        }
        let address = w.address();
        if address.is_empty() {
            // A program: it has a button for that, or none.
            return match ["home", "home page", "start", "الرئيسية", "الصفحة الرئيسية"].iter().find_map(|n| if let Found::Here(t) = w.named(n) { Some(Mark::of(t, &w)) } else { None }) {
                Some(m) => self.hand.press(&m, said, false),
                None => Err(Miss::Failed("there is no start page here that I know".into())),
            };
        }
        if !path(&address) {
            return Ok(Did::already());
        }
        let host = address.split(['/', '?', '#']).next().unwrap_or("").to_string();
        self.lead(&format!("{host}/"), &w)?;
        if path(&self.sight.fresh().address()) { Err(Miss::Failed("the start page did not come".into())) } else { Ok(Did::new(true)) }
    }

    /// To an address, until another page is there. What stands in the
    /// browser's bar proves nothing: that was written by this hand.
    fn lead(&mut self, to: &str, w: &World) -> Result<Did, Miss> {
        let page = |w: &World| w.things.iter().filter(|t| !t.frame).map(|t| (t.role, t.name.clone())).collect::<Vec<_>>();
        let was = page(w);
        for wait in [3, 6] {
            self.hand.address(to)?;
            if self.come(w, wait)?.changed || page(&self.sight.fresh()) != was {
                return Ok(Did::new(true));
            }
        }
        Err(Miss::Failed(format!("the page {to} did not come")))
    }

    /// Words into the search field of a site or program, like a person does;
    /// where there is none, by its address.
    fn search(&mut self, words: &str, place: &str, said: &str) -> Result<Did, Miss> {
        let mut w = self.sight.fresh();
        let here = place.is_empty() || is(place, &HERE);
        let web = is(place, &WEB) && !open::on("google", &w);
        let to = |host: &str| SEARCHES.iter().find(|s| s.0 == host).map(|s| format!("{}{}", s.1, coded(words)));
        if web || (here && browser(&w.window.exe) && w.search().is_none() && button(&w).is_none()) {
            return self.start(&to("google.com").unwrap(), &w);
        }
        if !here && !open::on(place, &w) {
            // Not open anywhere: its results are its first page.
            if let Some(a) = open::site(place).and_then(to)
                && matches!(open::door(place, &w, &self.sight.tabs(), self.opener.as_mut(), &self.home), Some(Door::Start(..)) | None)
            {
                return self.start(&a, &w);
            }
            self.open(place, said)?;
        }
        // The page may still be on its way.
        let began = Instant::now();
        let mut pressed = false;
        let field = loop {
            if self.stopped() {
                return Err(Miss::Stopped);
            }
            w = self.sight.fresh();
            if let Some(t) = w.search() {
                break Some(Mark::of(t, &w));
            }
            if let Some(b) = button(&w).filter(|_| !pressed && began.elapsed() > Duration::from_millis(500)) {
                pressed = true;
                self.hand.press(&b, said, false)?;
                continue;
            }
            let longest = if here { 2500 } else { 9000 };
            if began.elapsed() > Duration::from_millis(longest) {
                break None;
            }
            self.sight.next(w.seq, Duration::from_millis(120));
        };
        let host = w.address().split(['/', '?', '#']).next().unwrap_or("").trim_start_matches("www.").trim_start_matches("m.").to_string();
        let known = to(&host).or_else(|| open::site(place).and_then(to));
        let wrote = match &field {
            Some(f) => self.hand.write(f, words, false),
            None => Err(Miss::Failed(format!("no search field is in {}", if here { "this window" } else { place }))),
        };
        match (wrote, known) {
            (Ok(_), _) => {
                let before = self.sight.fresh();
                self.hand.body.keys("enter").map_err(Miss::Failed)?;
                if !self.come(&before, 5)?.changed {
                    // Nothing went on by Enter: the button beside it does it.
                    let now = self.sight.fresh();
                    if !now.differs(&before) && let Some(b) = button(&now) {
                        return self.hand.press(&b, said, false);
                    }
                }
                Ok(Did::new(true))
            }
            (Err(Miss::Stopped), _) => Err(Miss::Stopped),
            (Err(_), Some(a)) => {
                self.hand.address(&a)?;
                self.come(&w, 8)
            }
            (Err(m), None) => Err(m),
        }
    }

    /// One of the small deeds: a button that is there, or its keys.
    fn small(&mut self, i: usize, said: &str) -> Result<Did, Miss> {
        let d = &DEEDS[i];
        match d.name {
            "screenshot" => return self.snap(),
            "clear drawing" => {
                (self.hand.show)(Aim::Wipe);
                return Ok(Did::new(true));
            }
            _ => {}
        }
        let w = self.sight.fresh();
        // Pages belong to the browser, also when something else is in front.
        if d.name.contains("tab") {
            if !browser(&w.window.exe) && let Some(b) = w.others.iter().find(|o| browser(&o.exe)) {
                win::opens(Some(b.handle));
                self.opener.bring(b.handle);
                self.come(&w, 3)?;
            }
            if d.name == "close other tabs" {
                return self.others(said);
            }
        }
        let on = |t: &&crate::world::Thing| t.role == Role::Button && t.enabled && d.buttons.iter().any(|b| fold(t.name.split('(').next().unwrap_or("")).trim() == fold(b));
        if let Some(t) = w.things.iter().find(on) {
            return self.hand.press(&Mark::of(t, &w), said, false);
        }

        let before = tabs(&w).len();
        // SAFETY: a plain question: a number that grows with every copy.
        let copies = || unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        let had = copies();
        let did = self.hand.key(d.keys, said, false)?;
        if d.name == "copy" {
            // The screen does not tell it, the clipboard does.
            let began = Instant::now();
            while copies() == had && began.elapsed() < Duration::from_millis(900) {
                std::thread::sleep(Duration::from_millis(20));
            }
            return if copies() != had { Ok(Did::new(true)) } else { Err(Miss::Failed("nothing was copied: nothing is marked, select \"words\" first".into())) };
        }
        if d.name == "reopen tab" {
            let began = Instant::now();
            while tabs(&self.sight.fresh()).len() <= before && began.elapsed() < Duration::from_secs(2) {}
            return Ok(Did::new(tabs(&self.sight.now()).len() > before));
        }
        if d.name.contains("tab") {
            self.hand.still(Duration::from_millis(150), Duration::from_millis(900));
        }
        Ok(did)
    }

    /// All pages of the window but the one in front are closed.
    fn others(&mut self, said: &str) -> Result<Did, Miss> {
        if !guard::closes(said) {
            return Err(Miss::Refused("the other pages".into(), "it closes something"));
        }
        let w = self.sight.fresh();
        let keep = w.things.iter().find(|t| t.frame && t.role == Role::Tab && t.state == "selected").map(|t| t.id).ok_or(Miss::Failed("I cannot tell which page is in front".into()))?;
        let mut closed = 0;
        while closed < 60 {
            let w = self.sight.fresh();
            let all = tabs(&w);
            let Some(next) = all.iter().find(|m| m.id != keep) else { break };
            self.hand.press(next, said, false)?;
            // Only when that page is really the one in front now.
            let chosen = self.sight.fresh().things.iter().any(|t| t.id == next.id && t.state == "selected");
            if !chosen {
                return Err(Miss::Failed(format!("\"{}\" did not come to the front", next.name)));
            }
            self.hand.key("ctrl+w", said, false)?;
            let began = Instant::now();
            while tabs(&self.sight.fresh()).len() >= all.len() {
                if began.elapsed() > Duration::from_secs(3) {
                    return Err(Miss::Failed(format!("\"{}\" is still open", next.name)));
                }
            }
            closed += 1;
        }
        Ok(if closed > 0 { Did::new(true) } else { Did::already() })
    }

    /// Minimize, maximize or close: told to the window itself, so nothing
    /// that lies over its buttons is in the way.
    pub(super) fn window(&mut self, deed: Deed, name: &str, said: &str) -> Result<Did, Miss> {
        if deed == Deed::Close && !guard::closes(said) {
            return Err(Miss::Refused(name.into(), "it closes something"));
        }
        let w = self.sight.fresh();
        let behind = self.sight.tabs();
        let (h, tab) = match open::which(name, &w, &behind) {
            Some(open::Which::Window(h)) => (h, None),
            Some(open::Which::Tab(h, m)) => (h, Some(m)),
            // Its title does not say it, its address does.
            None if open::on(name, &w) => (w.window.handle, None),
            None => return Err(Miss::Failed(format!("no open window is called \"{name}\""))),
        };
        // One page of a browser is closed, not all that is open in it.
        let pages = if h == w.window.handle { tabs(&w).len() } else { behind.iter().filter(|t| t.0 == h).count() };
        if deed == Deed::Close && (tab.is_some() || (pages > 1 && !open::whole(name, h, &w))) {
            if h != w.window.handle {
                win::opens(Some(h));
                self.opener.bring(h);
                self.come(&w, 3)?;
            }
            if let Some(m) = tab {
                self.hand.press(&m, said, false)?;
            }
            return self.hand.key("ctrl+w", said, false);
        }
        self.opener.window(h, deed).map_err(Miss::Failed)?;
        if matches!(deed, Deed::Left | Deed::Right) {
            // Side by side both are seen.
            self.opener.bring(h);
            win::opens(Some(h));
        }
        if matches!(deed, Deed::Maximize | Deed::Left | Deed::Right) {
            self.hand.still(Duration::from_millis(200), Duration::from_secs(2));
            return Ok(Did::new(true));
        }
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(4000) {
            if self.stopped() {
                return Err(Miss::Stopped);
            }
            let n = self.sight.fresh();
            if self.opener.gone(h, deed) {
                return Ok(Did::new(true));
            }
            if n.window.handle != h && !n.others.iter().any(|o| o.handle == h && !(o.away && deed == Deed::Minimize)) {
                return Ok(Did::new(true));
            }
        }
        Err(Miss::Failed(if deed == Deed::Close { "the window is still open, it may ask something first".into() } else { "the window did not go away".into() }))
    }

    /// Until another window or page is in front than in `w`.
    fn come(&self, w: &World, wait: u64) -> Result<Did, Miss> {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(wait) {
            if self.stopped() {
                return Err(Miss::Stopped);
            }
            let n = self.sight.fresh();
            if n.window.handle != w.window.handle || n.window.title != w.window.title {
                self.hand.still(Duration::from_millis(260), Duration::from_secs(3));
                return Ok(Did::new(true));
            }
        }
        Ok(Did::new(false))
    }

    /// The page moves slowly on and on, until a word stops it or it ends.
    fn flow(&mut self, down: bool) -> End {
        let w = self.sight.fresh();
        let at = w.window.page();
        if self.hand.over(at).is_err() {
            return End::Stopped;
        }
        let (mut speed, mut seq, began) = (9.0f32, w.seq, Instant::now());
        let mut moved = Instant::now();
        while began.elapsed() < Duration::from_secs(600) {
            if self.stopped() {
                return End::Stopped;
            }
            self.aside();
            while let Ok(h) = self.ears.try_recv() {
                match h {
                    Heard::Quit => return End::Quit,

                    Heard::Words(w) => {
                        (self.out)(Out::Added(w.clone()));
                        let f = fold(&w);
                        if has(&f, &["faster", "quicker", "اسرع", "بسرعة", "زرب"]) {
                            speed = (speed * 1.8).min(60.0);
                        } else if has(&f, &["slow", "slowly", "slower", "fast", "ببطء", "ابطا", "بشوية", "بشويه", "شوية"]) {
                            speed = (speed * 0.55).max(2.0);
                        }
                    }
                }
            }
            if let Err(e) = self.hand.roll(at, if down { -speed } else { speed }) {
                return End::Failed(e.told());
            }
            std::thread::sleep(Duration::from_millis(60));
            let now = self.sight.now();
            if now.seq != seq {
                (seq, moved) = (now.seq, Instant::now());
            }
            if moved.elapsed() > Duration::from_millis(2500) {
                return End::Done("The page ends here".into());
            }
        }
        End::Done("Done".into())
    }

    /// Draws on the sheet in front: the mind sees it and tells every line,
    /// and the hand draws while the next ones are still thought of.
    pub(super) fn draw(&mut self, what: &str, work: &mut Work) -> Result<(), Cut> {
        let w = self.hand.still(Duration::from_millis(170), Duration::from_millis(1200));
        const COLOURS: [&str; 16] = ["black", "red", "green", "blue", "yellow", "orange", "brown", "purple", "pink", "gray", "grey", "white", "أسود", "أحمر", "أخضر", "أزرق"];
        let pens: Vec<&str> = w.things.iter().filter(|t| t.role.acts() && t.enabled && COLOURS.iter().any(|c| fold(&t.name).split(' ').any(|x| x == fold(c)))).map(|t| t.name.as_str()).take(24).collect();
        // The sheet of a program for drawing; else the pen of its own, right
        // over the screen. No program is opened for it.
        let paints = pens.len() > 2 || has(&fold(&w.window.title), &["paint", "draw", "drawing", "sketch", "canvas", "whiteboard", "krita", "gimp", "excalidraw", "الرسام"]);
        let sheet = if paints { self.sight.ground().and_then(|g| g.sheet()) } else { None };
        let said = work.said();
        let own = draw::colour(what).or_else(|| draw::colour(&said));
        let free = crate::face::window::screen().0;
        let over = sheet.is_none();
        let on = match &sheet {
            Some(s) => draw::square(s),
            None => {
                // Around a thing: by its name, or where the eyes see it.
                if let Some(n) = draw::around(what).or_else(|| draw::around(&said)) {
                    let at = match w.named(n) {
                        Found::Here(t) => Some(t.at),
                        _ => self.sees(n).map_err(|_| Cut::End(End::Stopped))?.map(|s| s.at),
                    };
                    let Some(t) = at else {
                        return Err(Cut::End(End::Failed(not_seen(n, &said))));
                    };
                    let drawn = self.ring(&t, own.unwrap_or(0xF03A3A));
                    return self.drawn(what, 1, drawn.map_err(|_| Cut::End(End::Stopped)), work);
                }
                let side = free.w.min(free.h) * 64 / 100;
                Rect::new(free.x + (free.w - side) / 2, free.y + (free.h - side) * 2 / 5, side, side)
            }
        };
        if over {
            (self.hand.show)(Aim::Sheet(on));
        }
        let all: Vec<&str> = draw::COLOURS.iter().map(|c| c.1[0]).collect();
        let pens = if let (true, Some(c)) = (over, own) { draw::COLOURS.iter().filter(|x| x.0 == c).map(|x| x.1[0]).collect() } else if over { all } else { pens };
        if let (true, Some(t)) = (over, draw::words(what).or_else(|| draw::words(&said))) {
            let r = Rect::new(free.x + free.w / 6, free.y + free.h * 3 / 10, free.w * 2 / 3, free.h / 4);
            (self.hand.show)(Aim::Sheet(r));
            let r = self.hand.word(&t, r, own.unwrap_or(0x2F7BFF));
            return self.drawn(what, 1, r.map_err(|_| Cut::End(End::Stopped)), work);
        }
        if let (true, Some(s)) = (over, draw::simple(what)) {
            let r = draw::plain(s).iter().try_for_each(|l| self.hand.ink(&draw::pixels(l, &on), own.unwrap_or(0x2F7BFF)));
            return self.drawn(what, 1, r.map_err(|_| Cut::End(End::Stopped)), work);
        }
        if over && draw::schemes(&said) {
            return self.scheme(what, &free, own, work);
        }
        let words = if over { "\nWords can be written too, only when the drawing needs a name: PEN word \"THE WORDS\" X1 Y1 X2 Y2\nGive each part the pen that has its own colour: a green tree, a yellow sun; outlines blue" } else { "" };
        let page = Page { rules: draw::RULES.into(), text: format!("Pens: {}\nDraw: {what}\nThe owner said: {}{words}", if pens.is_empty() { "black".into() } else { pens.join(", ") }, work.said()), picture: None, grammar: draw::grammar(&pens, over), most: 700 };
        let (lines, thinker, cut) = self.thinks(page);
        let (mut now, mut parts, mut twice) = (String::new(), std::collections::HashSet::new(), 0);
        let mut n = 0;
        let end = loop {
            self.aside();
            if self.stopped() {
                break Err(Cut::End(End::Stopped));
            }
            match lines.recv() {
                Ok(Ok(l)) => match draw::read(&l) {
                    // A small mind that has lost its way says the same again.
                    Some(Line::Part { .. }) if !parts.insert(l.split_once('"').map_or("", |x| x.1).to_string()) => {
                        twice += 1;
                        if twice > 2 {
                            break Ok(());
                        }
                    }
                    Some(Line::Word { pen, words, at }) => {
                        let (a, b) = (draw::pixels(&at[..1], &on)[0], draw::pixels(&at[1..], &on)[0]);
                        let r = Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs().max(20), (a.1 - b.1).abs().max(20));
                        if self.hand.word(&words, r, draw::colour(&pen).unwrap_or(0x2F7BFF)).is_err() {
                            break Err(Cut::End(End::Stopped));
                        }
                    }
                    Some(Line::Part { pen, name, lines }) => {
                        (self.out)(Out::Doing(format!("draw: {name}")));
                        if over {
                            let c = draw::colour(&pen).unwrap_or(0x2F7BFF);
                            match lines.iter().try_for_each(|p| self.hand.ink(&draw::pixels(p, &on), c)) {
                                Ok(()) => n += 1,
                                Err(_) => break Err(Cut::End(End::Stopped)),
                            }
                            continue;
                        }
                        if pen != now && let Found::Here(t) = self.sight.now().named(&pen) {
                            let m = Mark::of(t, &self.sight.now());
                            let _ = self.hand.press(&m, &work.said(), false);
                        }
                        now = pen;
                        match lines.iter().try_for_each(|p| self.hand.draw(&draw::pixels(p, &on))) {
                            Ok(()) => n += 1,
                            Err(Miss::Stopped) => break Err(Cut::End(End::Stopped)),
                            Err(m) => break Err(Cut::Again(m.told())),
                        }
                    }
                    Some(Line::Done) => break Ok(()),
                    Some(Line::Place) | None => {}
                },
                Ok(Err(e)) if n == 0 => break Err(Cut::End(End::Failed(e))),
                _ => break Ok(()),
            }
        };
        cut.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(lines);
        let _ = thinker.join();
        self.drawn(what, n, end, work)
    }

    /// Boxes with words, one after another, and arrows between them.
    fn scheme(&mut self, what: &str, free: &Rect, own: Option<u32>, work: &mut Work) -> Result<(), Cut> {
        let page = Page { rules: draw::SCHEME.into(), text: format!("{what}\nThe owner said: {}", work.said()), picture: None, grammar: draw::BOXES.into(), most: 220 };
        let (lines, thinker, _) = self.thinks(page);
        let (mut all, mut round): (Vec<String>, bool) = (Vec::new(), false);
        while let Ok(Ok(l)) = lines.recv() {
            round |= l.trim() == "round";
            if let Some(t) = l.trim().strip_prefix("box ").map(|t| t.trim_matches('"').trim().to_string())
                && !all.contains(&t)
                && all.len() < 7
            {
                all.push(t);
            }
        }
        let _ = thinker.join();
        if all.len() < 2 {
            return self.drawn(what, 0, Ok(()), work);
        }
        let on = Rect::new(free.x + free.w / 12, free.y + free.h / 5, free.w * 10 / 12, free.h * if all.len() > 4 { 50 } else { 30 } / 100);
        (self.hand.show)(Aim::Sheet(on));
        let (boxes, arrows) = draw::stands(all.len(), &on, round);
        let mut put = || -> Result<(), Miss> {
            for (i, (t, b)) in all.iter().zip(&boxes).enumerate() {
                if self.stopped() {
                    return Err(Miss::Stopped);
                }
                let c = own.unwrap_or(draw::COLOURS[[0, 2, 4, 5, 1, 6, 7][i % 7]].0);
                (self.out)(Out::Doing(format!("draw: {t}")));
                self.hand.ink(&draw::pixels(&draw::plain(("box", 1.0, 1.0))[0], b), c)?;
                self.hand.word(t, Rect::new(b.x + b.w / 12, b.y + b.h / 4, b.w * 10 / 12, b.h / 2), c)?;
                if let Some([a, b]) = arrows.get(i) {
                    draw::arrow(*a, *b).iter().try_for_each(|l| self.hand.ink(l, 0x8C93A0))?;
                }
            }
            Ok(())
        };
        let r = put().map_err(|_| Cut::End(End::Stopped));
        self.drawn(what, all.len(), r, work)
    }

    /// The drawing is there: what is told of it, and whether more is to do.
    fn drawn(&mut self, what: &str, n: usize, end: Result<(), Cut>, work: &mut Work) -> Result<(), Cut> {
        end?;
        if n == 0 {
            return Err(Cut::Again("no line was drawn: is there an empty sheet in front?".into()));
        }
        work.told.done.push(format!("drew \"{what}\" with {n} parts, the drawing is finished"));
        (work.drawn, work.idle) = (true, false);
        // Nothing else was asked for: the owner sees it.
        let said = work.said();
        if work.left.is_none() && !reflex::more(&said) {
            return Err(Cut::End(End::Done(if in_arabic(&said) { "تفضل، هذه رسمتك" } else { "Here is your drawing" }.into())));
        }
        Ok(())
    }
}

fn not_seen(what: &str, said: &str) -> String {
    if in_arabic(said) { format!("نظرت إلى الشاشة كلها ولا أرى: {what}") } else { format!("I looked at the whole screen and do not see it: {what}") }
}

/// "Pause (k)" and "Pause keyboard shortcut k" are "pause".
fn bare(name: &str) -> String {
    fold(name.split('(').next().unwrap_or("").split(" keyboard").next().unwrap_or("")).trim().to_string()
}

/// "20, from 0 to 100": a slider's number and its two ends.
fn scale(state: &str) -> Option<(f64, f64, f64)> {
    let (now, ends) = state.split_once(", from ")?;
    let (a, b) = ends.split_once(" to ")?;
    let (now, a, b) = (now.parse().ok()?, a.parse().ok()?, b.parse::<f64>().ok()?);
    (b > a).then_some((now, a, b))
}

/// Is there more behind the name of the site than a language?
fn path(address: &str) -> bool {
    let rest = address.split_once(['/', '?', '#']).map_or("", |x| x.1).trim_matches('/');
    !(rest.is_empty() || (rest.len() <= 5 && tokens(&fold(rest)).iter().all(|t| t.len() == 2 && t.chars().all(|c| c.is_ascii_alphabetic()))))
}

/// The button that opens or starts a search.
fn button(w: &World) -> Option<Mark> {
    let named = |n: &str| ["search", "بحث", "البحث", "rechercher", "buscar", "suchen", "suche"].contains(&fold(n).as_str());
    w.things.iter().find(|t| t.enabled && !t.frame && t.role == Role::Button && named(&t.name)).map(|t| Mark::of(t, w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_tells_its_scale() {
        assert_eq!(scale("20, from 0 to 100"), Some((20.0, 0.0, 100.0)));
        assert_eq!((scale("20"), scale("1, from 5 to 5")), (None, None));
    }

    #[test]
    fn addresses() {
        assert_eq!(coded("حل a&b"), "%D8%AD%D9%84+a%26b");
        assert!(path("youtube.com/watch?v=1") && !path("youtube.com") && !path("youtube.com/") && !path("x.com/en/"));
        assert!(browser(r"C:\a\msedge.exe") && !browser("notepad.exe"));
    }
}
