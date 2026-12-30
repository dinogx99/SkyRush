//! What needs no thought: short orders that mean one thing only. Everything
//! else, and every doubt, goes to the mind.

use crate::hand::sound::{Level, Play};
use crate::mind::plan::{Step, Target};
use crate::mind::sense::{Quick, Whose};
use crate::words::{fold, has, speaks, tokens};

const STOP: [&str; 26] = [
    "stop", "stop it", "stop that", "stop now", "stop stop", "cancel", "cancel that", "cancel it", "never mind", "nevermind", "enough", "abort", "halt", "wait stop", "no stop", "sky stop",
    "توقف", "توقفي", "قف", "اوقف", "وقف", "حبس", "كفى", "الغ", "الغاء", "صافي",
];
const YES: [&str; 26] = [
    "yes", "yeah", "yep", "yes please", "sure", "ok", "okay", "go", "go ahead", "do it", "yes do it", "of course", "confirm", "نعم", "نعم افعل", "اجل", "ايه", "اه", "ايوه", "واخا", "وخا", "موافق", "تمام", "اكيد", "افعل", "ديرها",
];
const NO: [&str; 14] = ["no", "nope", "no thanks", "no thank you", "dont", "dont do it", "not now", "لا", "لا شكرا", "لا تفعل", "ليس الان", "مش الان", "بلاش", "لا لا"];

fn is(said: &str, list: &[&str]) -> bool {
    let s = fold(said);
    list.iter().any(|w| fold(w) == s)
}

/// "Stop", also when it is said twice or to Sky by name.
pub fn stop(said: &str) -> bool {
    if is(said, &STOP) {
        return true;
    }
    let t = tokens(&fold(said));
    // "Stop scrolling", "stop playing this now".
    if t.first().is_some_and(|w| w == "stop") && t.len() <= 5 && t.get(1).is_some_and(|w| w.ends_with("ing") && w.len() > 4) && t[2..].iter().all(|w| ["please", "now", "it", "this", "that", "sky"].contains(&w.as_str())) {
        return true;
    }
    let rest: Vec<&String> = t.iter().filter(|w| !["sky", "سكاي", "please", "now", "الان", "من", "فضلك", "no", "لا"].contains(&w.as_str())).collect();
    !rest.is_empty() && rest.len() <= 3 && rest.iter().all(|w| STOP.iter().any(|s| fold(s) == **w))
}

/// Is there a word of ending in it at all? "Go to YouTube" while something
/// runs is not "stop".
pub fn ends(said: &str) -> bool {
    stop(said) || has(&fold(said), &["stop", "enough", "halt", "cancel", "wait", "pause", "quit", "leave it", "forget", "never mind", "no", "dont", "finish", "finished", "end", "hold", "okay okay", "كفى", "كفاية", "توقف", "وقف", "اوقف", "حبس", "صافي", "بركة", "بركا", "خلاص", "الغ", "الغي", "لا", "انس", "arrête", "arrete", "assez", "para", "basta"])
}

pub fn yes(said: &str) -> bool {
    const FIRST: [&str; 13] = ["yes", "yeah", "yep", "sure", "ok", "okay", "go", "نعم", "اجل", "ايه", "اه", "واخا", "وخا"];
    const MORE: [&str; 22] = ["please", "on", "ahead", "do", "it", "that", "press", "send", "of", "course", "now", "sky", "سكاي", "افعل", "اضغط", "ديرها", "سير", "صيفطها", "ارسلها", "الان", "من", "فضلك"];
    let t = tokens(&fold(said));
    let one = |w: &String, l: &[&str]| l.iter().any(|x| fold(x) == *w);
    is(said, &YES) || (t.len() <= 6 && t.first().is_some_and(|w| one(w, &FIRST)) && t.iter().all(|w| one(w, &FIRST) || one(w, &MORE)))
}
pub fn no(said: &str) -> bool {
    is(said, &NO) || stop(said)
}

/// A question is answered, not carried out. "Can you open it?" is no question.
pub fn question(said: &str) -> bool {
    const ASKS: [&str; 42] = [
        "what", "whats", "who", "how", "which", "when", "where", "why", "is", "are", "does", "read", "tell me", "explain", "summarize", "describe", "count", "do you", "can you see", "do i", "did",
        "ما", "ماذا", "من", "كم", "هل", "اين", "متى", "لماذا", "كيف", "اقرا", "اشرح", "لخص", "صف", "شنو", "اش", "شكون", "فين", "وين", "علاش", "كيفاش", "اخبرني",
    ];
    const POLITE: [&str; 17] = ["sky", "please", "can you", "could you", "would you", "will you", "i want you to", "سكاي", "هل يمكنك", "هل يمكنك ان", "هل تستطيع", "هل تستطيع ان", "ممكن", "ممكن ان", "من فضلك", "واش تقدر", "عافاك"];
    let f = fold(said);
    let starts = |s: &str, w: &str| s == w || s.strip_prefix(w).is_some_and(|r| r.starts_with(' '));
    let (mut rest, mut polite) = (f.as_str(), false);
    while let Some(p) = POLITE.iter().map(|p| fold(p)).filter(|p| starts(rest, p) && !starts(rest, "can you see")).max_by_key(String::len) {
        rest = rest[p.len()..].trim_start();
        polite |= p != "sky" && p != "سكاي";
    }
    ASKS.iter().any(|a| starts(rest, a)) || (!polite && said.contains(['?', '؟']))
}

/// What comes after one of these beginnings.
fn after<'a>(said: &'a str, starts: &[&str]) -> Option<&'a str> {
    let words: Vec<&str> = said.split_whitespace().collect();
    for s in starts {
        let n = s.split(' ').count();
        if words.len() > n && fold(&words[..n].join(" ")) == fold(s) {
            // The rest as it was said, with its own signs.
            let skip: usize = words[n].as_ptr() as usize - said.as_ptr() as usize;
            return Some(said[skip..].trim().trim_end_matches(['.', '!', '،', ',']));
        }
    }
    None
}

/// "Do it again": the last order itself, whatever it was.
pub fn again(said: &str) -> bool {
    const KEYS: [&str; 9] = ["again", "repeat", "اخري", "عاود", "عاودها", "كرر", "كررها", "اعد", "اعدها"];
    const BESIDE: [&str; 33] = ["can", "تفعل", "could", "would", "you", "please", "do", "did", "it", "that", "this", "once", "more", "one", "time", "just", "now", "sky", "okay", "ok", "yes", "yeah", "the", "same", "هل", "يمكنك", "ان", "افعل", "ذلك", "مره", "هذا", "من", "فضلك"];
    let t = tokens(&fold(said));
    t.len() <= 9 && t.iter().any(|w| KEYS.contains(&w.as_str())) && t.iter().all(|w| KEYS.contains(&w.as_str()) || BESIDE.contains(&w.as_str()))
}

/// A question that is answered in words, and not by pointing at a thing.
pub fn asks_what(said: &str) -> bool {
    const WHERE: [&str; 22] = ["where", "show", "point", "circle", "ring", "mark", "highlight", "find", "draw", "which one", "اين", "وين", "فين", "اريني", "ارني", "وريني", "بين", "اشر", "ارسم", "دائره", "ظلل", "ou est"];
    question(said) && !speaks(said, &WHERE)
}

/// "No, no, …": what runs is not what was meant, and what follows is.
pub fn denies(said: &str) -> bool {
    tokens(&fold(said)).first().is_some_and(|w| ["no", "nope", "nah", "wrong", "not", "stop", "لا", "ماشي", "غلط", "non"].contains(&w.as_str()))
}

/// "Draw something so that I see it": nothing is named that could be drawn.
pub fn draws_nothing(said: &str) -> bool {
    const EMPTY: [&str; 40] = [
        "please", "can", "could", "you", "sky", "now", "just", "draw", "sketch", "paint", "something", "anything", "a", "drawing", "picture", "it", "for", "me", "to", "see", "show", "so", "that", "i", "on", "the", "screen", "here", "like", "and", "ارسم", "شيئا", "شي", "حاجه", "لي", "ليا", "حتي", "اري", "اراه", "نشوف",
    ];
    let t = tokens(&fold(said));
    t.iter().any(|w| ["draw", "sketch", "paint", "ارسم"].contains(&w.as_str())) && t.iter().all(|w| EMPTY.contains(&w.as_str()))
}

/// A word or two that say nothing of what is to be done: "Bottle."
pub fn vague(said: &str, task: &str) -> bool {
    tokens(&fold(said)).len() <= 2 && fold(said) == fold(task) && !question(said) && read(said).is_none()
}

/// Is what Sky drew over the screen to go away?
pub fn wipes(said: &str) -> bool {
    let f = fold(said);
    tokens(&f).len() <= 7 && has(&f, &["clear", "erase", "wipe", "remove", "take away", "delete", "clean", "امسح", "امسحها", "امسحه", "مسح", "احذف", "حيد", "حيدها", "حيدو", "ازل", "أزل"])
        && has(&f, &["it", "that", "this", "drawing", "drawings", "screen", "circle", "picture", "all", "everything", "الرسم", "الرسمة", "رسمة", "الشاشة", "الدائرة", "هاد", "هادي", "هذا", "هذه", "كلشي"]) || ["امسحها", "امسحه", "حيدها", "حيدو"].iter().any(|w| fold(w) == f)
}

/// An order that is nothing but a drawing, in no program that was named: it
/// is drawn at once.
pub fn draws(task: &str) -> bool {
    if crate::mind::draw::words(task).is_some() {
        return true;
    }
    let f = fold(task);
    let t = tokens(&f);
    let begins = t.iter().find(|w| !["please", "can", "could", "you", "sky", "now", "من", "فضلك", "ممكن"].contains(&w.as_str()));
    let named = has(&f, &["paint", "canvas", "sheet", "document", "word", "excel", "figma", "excalidraw", "whiteboard", "photoshop", "notepad", "page", "tab", "الرسام", "بينت", "الورقة", "الصفحة", "برنامج"]);
    begins.is_some_and(|w| ["draw", "sketch", "ارسم", "رسم", "dessine", "dibuja", "zeichne"].contains(&w.as_str())) && !named && (crate::mind::draw::simple(task).is_some() || !more(task))
}

/// Where a longer order begins: "Go to the LinkedIn tab and connect with
/// Lina" begins at the LinkedIn tab.
pub fn begins(task: &str) -> Option<String> {
    let rest = after(task, &["go to", "go back to", "switch to", "open", "bring up", "اذهب الى", "اذهب إلى", "ارجع الى", "ارجع إلى", "انتقل الى", "انتقل إلى", "سير ل", "سير الى", "افتح", "حل"])?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let end = words.iter().position(|w| ["and", "then", "ثم", "و"].contains(&fold(w).as_str()) || w.ends_with([',', '،', '.']) || (w.starts_with('و') && w.chars().count() > 4))?;
    let end = if words[end].ends_with([',', '،', '.']) { end + 1 } else { end };
    let name = words[..end].join(" ").trim_end_matches([',', '،', '.']).to_string();
    (!name.is_empty() && end <= 7 && end < words.len() && !counted(&name)).then_some(name)
}

/// "The third video": one of several that are counted on the screen.
pub fn counted(name: &str) -> bool {
    const WHICH: [&str; 20] = ["first", "second", "third", "fourth", "fifth", "last", "next", "top", "1st", "2nd", "3rd", "الاول", "الاولي", "الثاني", "الثانيه", "الثالث", "الثالثه", "الاخير", "الاخيره", "التالي"];
    tokens(&fold(name)).iter().any(|t| WHICH.contains(&t.as_str()))
}

/// Which one of the things on the screen, counted from the first: "the third
/// video on the right". The last one is only known where all are seen.
pub struct Nth {
    pub at: usize,
    pub button: bool,
    pub side: Option<bool>,
}

pub fn nth(said: &str) -> Option<Nth> {
    const WHICH: [(&str, usize); 18] = [("first", 1), ("second", 2), ("third", 3), ("fourth", 4), ("fifth", 5), ("1st", 1), ("2nd", 2), ("3rd", 3), ("الاول", 1), ("الاولي", 1), ("الثاني", 2), ("الثانيه", 2), ("الثالث", 3), ("الثالثه", 3), ("الرابع", 4), ("الرابعه", 4), ("الخامس", 5), ("الخامسه", 5)];
    // What stands in a menu, a text or a tab is counted by the mind.
    if speaks(said, &["tab", "word", "line", "sentence", "paragraph", "column", "letter", "comment", "field", "page", "تبويب", "كلمة", "سطر", "جملة", "فقرة", "تعليق"]) && !speaks(said, &["video", "result", "link", "song", "فيديو", "نتيجة", "رابط"]) {
        return None;
    }
    let mut all: Vec<usize> = tokens(&fold(said)).iter().filter_map(|t| WHICH.iter().find(|w| w.0 == t).map(|w| w.1)).collect();
    all.dedup();
    let [at] = all[..] else { return None };
    // "The first ten numbers", "the first of May": nothing on the screen.
    if !opens(said) && !speaks(said, &["one", "video", "videos", "film", "result", "link", "song", "clip", "product", "item", "post", "article", "photo", "picture", "فيديو", "نتيجة", "رابط", "اغنية", "منتج", "منشور", "مقال", "صورة"]) {
        return None;
    }
    let side = if speaks(said, &["right", "اليمين", "يمين"]) { Some(true) } else if speaks(said, &["left", "اليسار", "يسار"]) { Some(false) } else { None };
    Some(Nth { at, button: speaks(said, &["button", "زر"]), side })
}

/// "Open the third video", and nothing behind it.
pub fn opens(task: &str) -> bool {
    let task = task.trim();
    after(task, &["open", "play", "watch", "go to", "press", "click", "click on", "افتح", "حل", "شغل", "ادخل الى", "اضغط على"]).is_some() && !more(task) && !task.contains([',', '،'])
}

/// Two orders in one: that is a plan, and plans are the mind's.
pub fn more(said: &str) -> bool {
    let f = fold(said);
    // Words that begin with this letter by themselves: a face, a rose, a boy.
    const OWN: [&str; 16] = ["وجه", "وجوه", "ورق", "ورد", "ولد", "وحد", "واحد", "وسط", "وثيق", "وقت", "وطن", "وحش", "ويب", "ويكي", "واتس", "وورد"];
    has(&f, &["and", "then", "after", "ثم", "وبعد", "بعد", "وبعدين", "for me and"]) || tokens(&f).iter().skip(1).any(|w| w.starts_with('و') && w.chars().count() > 3 && !OWN.iter().any(|o| w.starts_with(o)))
}

pub fn read(said: &str) -> Option<Vec<Step>> {
    // "Sky, please open Chrome" -> "open Chrome"
    let mut s = said.trim();
    while let Some(r) = after(s, &["sky", "hey sky", "please", "can you", "could you", "سكاي", "من فضلك", "ممكن", "عافاك", "يا سكاي", "hey", "okay", "ok"]) {
        s = r.trim_start_matches([',', '،', ' ']);
    }
    let s = s.trim_end_matches([' ', '.', '!', '؟', '?']);
    let f = fold(s);
    let key = |k: &str| Some(vec![Step::Key(k.into())]);
    let any = |l: &[&str]| l.iter().any(|w| fold(w) == f);
    if any(&["scroll down", "scroll", "go down", "down", "انزل", "انزل للاسفل", "للاسفل", "هبط", "مرر للاسفل"]) {
        return Some(vec![Step::Scroll(true)]);
    }
    if any(&["scroll up", "go up", "up", "اصعد", "اطلع", "للاعلى", "طلع", "مرر للاعلى"]) {
        return Some(vec![Step::Scroll(false)]);
    }
    let sounds: [(&[&str], Quick); 7] = [
        (&["volume up", "louder", "turn it up", "ارفع الصوت", "زيد الصوت", "علي الصوت"], Quick::Volume(Whose::Any, Level::Up)),
        (&["volume down", "quieter", "turn it down", "اخفض الصوت", "نقص الصوت", "وطي الصوت"], Quick::Volume(Whose::Any, Level::Down)),
        (&["mute", "اكتم الصوت", "كتم الصوت"], Quick::Volume(Whose::Any, Level::Mute)),
        (&["unmute"], Quick::Volume(Whose::Any, Level::Unmute)),
        (&["pause", "pause it", "pause the video", "pause the music", "pause this video", "stop the video", "stop the music", "اوقف الفيديو", "وقف الفيديو", "حبس الفيديو", "اوقف الموسيقى"], Quick::Play(Play::Pause)),
        (&["play", "play it", "play the video", "resume", "resume the video", "continue the video", "شغل", "شغل الفيديو", "كمل الفيديو"], Quick::Play(Play::Go)),
        (&["next video", "play the next video", "الفيديو التالي"], Quick::Play(Play::Next)),
    ];
    if let Some((_, q)) = sounds.iter().find(|(w, _)| any(w)) {
        return Some(vec![Step::Quick(q.clone())]);
    }
    let table: [(&[&str], &str); 11] = [
        (&["go back", "back", "ارجع", "رجع", "ارجع للخلف", "عد للخلف"], "alt+left"),
        (&["go forward", "forward", "للامام"], "alt+right"),
        (&["refresh", "reload", "refresh the page", "حدث الصفحة", "تحديث"], "f5"),
        (&["new tab", "open a new tab", "open new tab", "تبويب جديد", "افتح تبويب جديد"], "ctrl+t"),
        (&["close tab", "close the tab", "close this tab", "اغلق التبويب", "سد التبويب"], "ctrl+w"),
        (&["show desktop", "show the desktop", "minimize everything", "minimize all", "اظهر سطح المكتب"], "win+d"),
        (&["undo", "undo that", "تراجع"], "ctrl+z"),
        (&["copy", "copy it", "copy that", "انسخ"], "ctrl+c"),
        (&["paste", "paste it", "الصق"], "ctrl+v"),
        (&["select all", "حدد الكل"], "ctrl+a"),
        (&["save", "save it", "احفظ", "حفظ"], "ctrl+s"),
    ];
    if let Some((_, k)) = table.iter().find(|(w, _)| any(w)) {
        return key(k);
    }
    if any(&["press enter", "enter", "اضغط انتر"]) {
        return key("enter");
    }
    if more(s) {
        return None;
    }
    if let Some(name) = after(s, &["open", "launch", "start", "go to", "switch to", "افتح", "افتح لي", "شغل", "حل", "حل ليا", "اذهب الى", "روح ل", "سير ل"]) {
        return (tokens(&fold(name)).len() <= 6 && !counted(name)).then(|| vec![Step::Open(name.into())]);
    }
    if let Some(name) = after(s, &["press on", "click on", "press", "click", "tap", "اضغط على", "انقر على", "اضغط", "كليك على", "ورك على"]) {
        return (tokens(&fold(name)).len() <= 8).then(|| vec![Step::Press(Target::Named(name.into()))]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_is_not_a_second_order() {
        assert!(!ends("Okay, go to YouTube.") && ends("okay that is enough") && ends("بركة من هاد الشي"));
        assert!(!more("ارسم وجها يضحك باللون الأحمر") && more("ارسم وجها واحفظه") && more("draw a face and save it"));
    }

    #[test]
    fn again_is_the_last_order_and_nothing_is_made_of_an_empty_word() {
        assert!(again("Can you do it again?") && again("هل يمكنك أن تفعل ذلك مرة أخرى؟") && !again("search again for the red shoes"));
        assert!(asks_what("What colour is the logo?") && asks_what("شنو مكتوب على الزر؟") && !asks_what("where is the logo?") && !asks_what("Can you show me the logo?") && !asks_what("وريني الشعار") && !asks_what("mark the button"));
        assert!(nth("open the second video on the right side").is_some_and(|n| n.at == 2 && n.side == Some(true)) && nth("the first one, the first one").is_some_and(|n| n.at == 1) && nth("the first or the second").is_none() && nth("the second word").is_none() && nth("write a program that prints the first ten numbers").is_none() && nth("like the second video").is_some() && nth("افتح الفيديو الثالث").is_some_and(|n| n.at == 3));
        assert!(opens("Open the third video on this page") && opens("open \"the first piano lesson\"") && opens("افتح الفيديو الثالث") && !opens("open the first one and like it") && !opens("Write a letter"));
        assert!(denies("No, no, pause the video.") && denies("لا، ماشي هادي") && !denies("now open it"));
        assert!(draws_nothing("Draw something to see it") && !draws_nothing("draw a house so that I see it") && !draws_nothing("something"));
        assert!(vague("Puzzle.", "Puzzle") && !vague("Play.", "play") && !vague("Puzzle.", "open the puzzle") && !vague("what now", "what now"));
        assert_eq!(read("Pause the video."), Some(vec![Step::Quick(Quick::Play(Play::Pause))]));
        assert_eq!(read("Play"), Some(vec![Step::Quick(Quick::Play(Play::Go))]));
    }

    #[test]
    fn stop_is_heard_and_a_sentence_with_stop_is_not_it() {
        for s in ["Stop scrolling!", "stop playing this now", "Stop!", "sky, stop", "stop stop stop", "توقف", "لا توقف", "حبس", "Cancel that."] {
            assert!(stop(s), "{s}");
        }
        for s in ["stop the video", "find a bus stop", "press stop", "", "no", "لا"] {
            assert!(!stop(s), "{s}");
        }
        assert!(yes("Yes.") && yes("نعم") && no("no") && !yes("yes but change the date first"));
        assert!(yes("yeah, do that") && yes("yes yes, go on") && !yes("send it to Omar") && !yes("ok but not now"));
    }

    #[test]
    fn a_longer_order_begins_somewhere() {
        for (s, n) in [("Go to the LinkedIn tab and connect with Lina Hart only", "the LinkedIn tab"), ("open Mail, then write to Omar", "Mail"), ("اذهب إلى صفحة LinkedIn واكتب رسالة", "صفحة LinkedIn")] {
            assert_eq!(begins(s).as_deref(), Some(n), "{s}");
        }
        for s in ["go to the LinkedIn tab", "write to Omar and send it", "connect with Lina"] {
            assert_eq!(begins(s), None, "{s}");
        }
    }

    #[test]
    fn short_orders() {
        assert_eq!(read("Sky, open Chrome."), Some(vec![Step::Open("Chrome".into())]));
        assert_eq!(read("افتح تطبيق سلاك"), Some(vec![Step::Open("تطبيق سلاك".into())]));
        assert_eq!(read("open Grow | LinkedIn"), Some(vec![Step::Open("Grow | LinkedIn".into())]));
        assert_eq!(read("click on Send"), Some(vec![Step::Press(Target::Named("Send".into()))]));
        assert_eq!(read("ارجع"), Some(vec![Step::Key("alt+left".into())]));
        assert_eq!(read("scroll down"), Some(vec![Step::Scroll(true)]));
    }

    #[test]
    fn what_is_more_than_one_thing_is_for_the_mind() {
        for s in ["open youtube and play a song", "افتح يوتيوب وابحث عن أغنية", "write a letter to Omar", "connect with everybody on the screen", "open the file I saved yesterday in the folder of my old project"] {
            assert_eq!(read(s), None, "{s}");
        }
        assert!(question("what is on the screen") && question("شنو هادشي") && !question("open what I saved"));
        assert!(!question("Can you connect with Lina?") && !question("هل يمكنك أن تفتح الملف؟") && question("Sky, can you tell me what it costs?") && question("من هم الأشخاص هنا؟"));
    }
}
