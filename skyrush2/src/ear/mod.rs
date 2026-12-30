//! The ear: hears all the time while it is awake, also while the hand works.
//! What it hears is written down on this computer and never kept.

pub mod hearing;
pub mod mic;
pub mod voice;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use crate::reflex;
use crate::words::{fold, tokens};
use voice::{Turn, Voice};

/// What the ear tells.
#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    /// 0 to 1, about 30 times a second.
    Level(f32),
    Begun,
    Words(String),
    /// It was only a noise.
    Nothing,
    /// No microphone, or it was taken away.
    Deaf(String),
}

/// What SkyRush is doing when words are heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Hidden: only its name wakes it.
    Asleep,
    /// In front and with nothing to do: what is said is for it.
    Awake,
    Working,
    /// It asked something.
    Asking,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Ignore,
    /// Called by its name and nothing more.
    Wake,
    Task(String),
    /// Belongs to the task that runs, or answers its question.
    Add(String),
    Stop,
    Sleep,
}

/// "Sky", as it is written down by ears that heard it in many voices.
const NAME: [&str; 11] = ["sky", "skye", "skyrush", "skai", "scai", "skies", "سكاي", "اسكاي", "سكاى", "سكايرش", "سكي"];
const GREET: [&str; 12] = ["hey", "hi", "hello", "ok", "okay", "yo", "dear", "يا", "مرحبا", "اهلا", "هاي", "الو"];
const SLEEP: [&str; 14] = ["go to sleep", "sleep", "hide", "go away", "bye", "goodbye", "bye bye", "thats all", "اختف", "اختفي", "نم", "سير تنعس", "وداعا", "الى اللقاء"];

/// The words after its name, when it was called: "Hey Sky, open Chrome".
pub fn called(said: &str) -> Option<String> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let mut at = 0;
    while at < words.len().min(3) && GREET.contains(&fold(words[at]).as_str()) {
        at += 1;
    }
    let is = |w: &str| NAME.iter().any(|n| fold(n) == fold(w));
    if !words.get(at).is_some_and(|w| is(w)) {
        // "Open Chrome, Sky"
        let last = words.last()?;
        return (words.len() > 1 && words.len() <= 14 && is(last)).then(|| words[..words.len() - 1].join(" ").trim_end_matches([',', '،']).to_string());
    }
    while words.get(at).is_some_and(|w| is(w)) {
        at += 1;
    }
    let rest = words[at..].join(" ");
    Some(rest.trim_start_matches([',', '،', '.', '!', ' ']).to_string())
}

pub fn route(said: &str, mode: Mode) -> Route {
    let said = said.trim();
    if tokens(&fold(said)).is_empty() {
        return Route::Ignore;
    }
    let name = called(said);
    let words = name.clone().unwrap_or_else(|| said.to_string());
    if mode == Mode::Asleep && name.is_none() {
        return Route::Ignore;
    }
    if words.trim().is_empty() {
        return Route::Wake;
    }
    let is = |l: &[&str]| l.iter().any(|w| fold(w) == fold(&words));
    match mode {
        Mode::Working | Mode::Asking if reflex::stop(&words) => Route::Stop,
        Mode::Working if is(&["ok", "okay", "good", "yes", "great", "nice", "thanks", "thank you", "hmm", "mm", "تمام", "شكرا", "جيد", "نعم", "ممتاز", "طيب", "واخا"]) => Route::Ignore,
        Mode::Working | Mode::Asking => Route::Add(words),
        _ if is(&SLEEP) || reflex::stop(&words) => Route::Sleep,
        _ => Route::Task(words),
    }
}

/// A sentence that breaks off: "I want you to", "افتح لي". More is coming.
pub fn unfinished(said: &str) -> bool {
    const OPEN: [&str; 44] = [
        "and", "or", "the", "a", "an", "to", "with", "for", "of", "in", "on", "then", "but", "my", "that", "which", "from", "i", "want", "you", "please", "can", "open", "go", "write", "press",
        "و", "او", "ان", "في", "على", "الى", "من", "مع", "عن", "ثم", "لكن", "اريد", "منك", "افتح", "اكتب", "اضغط", "لي", "التي",
    ];
    // No question ends with these, whatever the ear made of the voice.
    const NEVER: [&str; 12] = ["a", "an", "the", "my", "and", "your", "و", "او", "ان", "الى", "ثم", "لكن"];
    let t = tokens(&fold(said));
    if t.last().is_some_and(|w| NEVER.iter().any(|o| fold(o) == *w)) {
        return true;
    }
    said.trim_end().ends_with(['…', '-']) || t.last().is_some_and(|w| OPEN.iter().any(|o| fold(o) == *w)) && !said.trim_end().ends_with(['?', '؟'])
}

/// Where sound comes from: the microphone, or a recording in a test.
pub trait Source: Send {
    /// The next 30 ms, or None when there is no more.
    fn next(&mut self) -> Result<Option<Vec<i16>>, String>;
}

/// Listen until the source ends or `off` is set. `talking` is set from the
/// first sound of a voice until its words are written down.
pub fn listen(mut from: Box<dyn Source>, hear: Arc<dyn Fn(&[i16]) -> Result<String, String> + Send + Sync>, off: Arc<AtomicBool>, talking: Arc<AtomicBool>, tell: impl Fn(Sound) + Send + Sync + 'static) {
    let tell = Arc::new(tell);
    let (give, turns) = channel::<Piece>();
    let (say, open) = (tell.clone(), talking.clone());
    let writer = std::thread::spawn(move || write_down(turns, hear, &open, &*say));
    let mut voice = Voice::default();
    while !off.load(Ordering::SeqCst) {
        let step = match from.next() {
            Ok(Some(s)) => s,
            Ok(None) => break,
            Err(e) => {
                tell(Sound::Deaf(e));
                break;
            }
        };
        tell(Sound::Level(voice::level(&step)));
        match voice.push(&step) {
            Some(Turn::Begun) => {
                talking.store(true, Ordering::SeqCst);
                tell(Sound::Begun);
            }
            Some(Turn::Over(all)) => drop(give.send(Piece::Whole(all))),
            Some(Turn::Noise) => {
                talking.store(false, Ordering::SeqCst);
                tell(Sound::Nothing);
            }
            None => {
                if let Some(p) = voice.pause() {
                    let _ = give.send(Piece::Soon(p.to_vec()));
                }
            }
        }
    }
    if let Some(Turn::Over(all)) = voice.end() {
        let _ = give.send(Piece::Whole(all));
    }
    drop(give);
    let _ = writer.join();
    talking.store(false, Ordering::SeqCst);
}

/// What is to be written down.
enum Piece {
    /// Perhaps the end of a sentence.
    Soon(Vec<i16>),
    Whole(Vec<i16>),
}

fn write_down(turns: Receiver<Piece>, hear: Arc<dyn Fn(&[i16]) -> Result<String, String> + Send + Sync>, talking: &AtomicBool, tell: &dyn Fn(Sound)) {
    let mut soon: Option<(usize, Result<String, String>)> = None;
    let mut wait: Option<Piece> = None;
    while let Some(first) = wait.take().or_else(|| turns.recv().ok()) {
        let mut pcm = match first {
            Piece::Whole(p) => p,
            Piece::Soon(p) => {
                // Something newer is there already: this one is old.
                wait = turns.try_recv().ok();
                if wait.is_none() {
                    soon = Some((p.len(), hear(&p)));
                }
                continue;
            }
        };
        if let Some((n, words)) = soon.take()
            && pcm.len() >= n
            && pcm.len() - n <= voice::AFTER
        {
            talking.store(false, Ordering::SeqCst);
            tell(match words {
                Ok(t) if t.trim().is_empty() => Sound::Nothing,
                Ok(t) => Sound::Words(t),
                Err(e) => Sound::Deaf(e),
            });
            continue;
        }
        // Two that came while the last was written down are one.
        while let Ok(more) = turns.try_recv() {
            let Piece::Whole(more) = more else { continue };
            if pcm.len() + more.len() > voice::RATE * 25 {
                let _ = hear(&pcm).map(|t| tell(Sound::Words(t)));
                pcm = more;
                continue;
            }
            pcm.extend(more);
        }
        let words = hear(&pcm);
        talking.store(false, Ordering::SeqCst);
        tell(match words {
            Ok(t) if t.trim().is_empty() => Sound::Nothing,
            Ok(t) => Sound::Words(t),
            Err(e) => Sound::Deaf(e),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asleep_only_its_name_wakes_it() {
        assert_eq!(route("open the window please", Mode::Asleep), Route::Ignore);
        assert_eq!(route("the sky is blue today", Mode::Asleep), Route::Ignore);
        assert_eq!(route("Sky.", Mode::Asleep), Route::Wake);
        assert_eq!(route("Hey Sky, open Chrome", Mode::Asleep), Route::Task("open Chrome".into()));
        assert_eq!(route("سكاي، افتح المتصفح", Mode::Asleep), Route::Task("افتح المتصفح".into()));
        assert_eq!(route("open Chrome, Sky", Mode::Asleep), Route::Task("open Chrome".into()));
    }

    #[test]
    fn while_it_works_words_belong_to_the_work() {
        assert_eq!(route("and make it blue", Mode::Working), Route::Add("and make it blue".into()));
        assert_eq!(route("توقف", Mode::Working), Route::Stop);
        assert_eq!(route("Sky, stop!", Mode::Working), Route::Stop);
        assert_eq!(route("okay", Mode::Working), Route::Ignore);
        assert_eq!(route("yes", Mode::Asking), Route::Add("yes".into()));
        assert_eq!(route("that's all", Mode::Awake), Route::Sleep);
        assert_eq!(route("write a letter", Mode::Awake), Route::Task("write a letter".into()));
    }

    #[test]
    fn a_sentence_that_breaks_off_is_waited_for() {
        assert!(unfinished("I want you to") && unfinished("أريد منك أن") && unfinished("open the"));
        assert!(unfinished("Can you please draw me a?"));
        assert!(!unfinished("open Chrome") && !unfinished("افتح المتصفح") && !unfinished("who am I?"));
    }

    struct Tape(Vec<i16>, usize);
    impl Source for Tape {
        fn next(&mut self) -> Result<Option<Vec<i16>>, String> {
            let at = self.1;
            self.1 += voice::STEP;
            Ok(self.0.get(at..self.1).map(|s| s.to_vec()))
        }
    }

    #[test]
    fn a_voice_between_silence_is_written_down_once() {
        let tone = |ms: usize, loud: f32| (0..ms * 16).map(move |i| ((i as f32 * 0.17).sin() * loud) as i16);
        let pcm: Vec<i16> = tone(600, 20.0).chain(tone(900, 9000.0)).chain(tone(900, 20.0)).collect();
        let got = Arc::new(std::sync::Mutex::new(Vec::new()));
        let to = got.clone();
        let hear = Arc::new(|p: &[i16]| Ok(format!("{} ms", p.len() / 16 / 100 * 100)));
        listen(Box::new(Tape(pcm, 0)), hear, Default::default(), Default::default(), move |s| {
            if !matches!(s, Sound::Level(_)) {
                to.lock().unwrap().push(s);
            }
        });
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0], Sound::Begun);
        assert!(matches!(&got[1], Sound::Words(w) if ["1300 ms", "1400 ms", "1500 ms", "1600 ms", "1700 ms", "1800 ms"].contains(&w.as_str())), "{got:?}");
    }
}
