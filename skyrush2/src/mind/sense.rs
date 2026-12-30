//! What was meant? Before anything moves, every sentence is understood: one
//! order or several after each other, more about the work that runs, a remark
//! that will matter in a moment, a word to Sky, or nothing for it. What was
//! said and done before is part of it: "find a video about that" means what
//! was spoken of. Orders of one step are named here and need no plan.

use serde_json::json;

use super::plan::Deed;
use crate::hand::files::Deal;
use crate::hand::sound::{Level, Play};
use crate::settings::{in_arabic, tongue};
use crate::words::fold;

/// What Sky knows when it hears something.
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub front: String,
    pub others: Vec<String>,
    /// The work that runs now, or empty.
    pub work: String,
    /// What was said and done lately, oldest first.
    pub before: Vec<String>,
    /// Sky asked this and waits for the answer.
    pub asked: String,
}

/// Small deeds that have a name and keys: name, keys, buttons that do the
/// same when they are on the screen, and what the owner reads.
pub struct Deeds {
    pub name: &'static str,
    pub keys: &'static str,
    pub buttons: &'static [&'static str],
    done: (&'static str, &'static str),
}

const fn deed(name: &'static str, keys: &'static str, buttons: &'static [&'static str], done: (&'static str, &'static str)) -> Deeds {
    Deeds { name, keys, buttons, done }
}

pub const DEEDS: [Deeds; 22] = [
    deed("screenshot", "", &[], ("The picture of the screen lies in Pictures › Screenshots", "صورة الشاشة محفوظة في الصور › Screenshots")),
    deed("forward", "alt+right", &["forward", "إلى الأمام"], ("One page forward", "صفحة إلى الأمام")),
    deed("refresh", "f5", &[], ("Loaded again", "أعدت تحميل الصفحة")),
    deed("new tab", "ctrl+t", &[], ("A new page is open", "فتحت صفحة جديدة")),
    deed("reopen tab", "ctrl+shift+t", &[], ("The closed page is back", "أعدت فتح الصفحة المغلقة")),
    deed("tab to the right", "ctrl+tab", &[], ("The next page", "الصفحة التالية")),
    deed("tab to the left", "ctrl+shift+tab", &[], ("The page beside it", "الصفحة السابقة في الشريط")),
    deed("first tab", "ctrl+1", &[], ("The first page", "الصفحة الأولى")),
    deed("last tab", "ctrl+9", &[], ("The last page", "الصفحة الأخيرة")),
    deed("close tab", "ctrl+w", &[], ("The page is closed", "أغلقت الصفحة")),
    deed("close other tabs", "", &[], ("Only this page is left", "أبقيت هذه الصفحة فقط")),
    deed("show desktop", "win+d", &[], ("The desktop", "سطح المكتب")),
    deed("full screen", "f11", &["full screen", "enter full screen", "ملء الشاشة"], ("Full screen", "ملء الشاشة")),
    deed("clear drawing", "", &[], ("Wiped away", "مسحتها")),
    deed("undo", "ctrl+z", &[], ("Taken back", "تراجعت")),
    deed("redo", "ctrl+y", &[], ("Done again", "أعدتها")),
    deed("copy", "ctrl+c", &[], ("Copied", "نسخت")),
    deed("paste", "ctrl+v", &[], ("Pasted", "ألصقت")),
    deed("select all", "ctrl+a", &[], ("All is selected", "حددت الكل")),
    deed("save", "ctrl+s", &[], ("Saved", "حفظت")),
    deed("zoom in", "ctrl+plus", &[], ("Larger", "كبّرت")),
    deed("zoom out", "ctrl+minus", &[], ("Smaller", "صغّرت")),
];

/// Whose sound is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    /// Nobody said it: what is heard in front, else the computer.
    Any,
    /// The film, the song, the program.
    Video,
    Computer,
}

/// An order that is one step.
#[derive(Debug, Clone, PartialEq)]
pub enum Quick {
    /// Point at this one thing that is seen now.
    Show(String),
    Volume(Whose, Level),
    Play(Play),
    /// The last order once more.
    Again,
    Open(String),
    /// The start page of a site; empty: of the one in front.
    Home(String),
    /// Words, and where: a site, "here" or "the web".
    Search(String, String),
    Window(Deed, String),
    /// Down or up; slowly: on and on, until it is stopped.
    Scroll { down: bool, slowly: bool },
    Back,
    /// One of `DEEDS`.
    Do(usize),
    /// A file or folder, and where to or how it is called then.
    File(Deal, String, String),
}

/// The lines about sound and playing, for the grammars.
pub const SOUNDS: &str = r#""volume " ("video "|"computer ")? ([0-9]{1,3}|"up"|"down"|"mute"|"unmute") | "pause" | "play" (" next"|" previous")?"#;
/// The lines about files, for the grammars.
pub const FILES: &str = r#"("new folder " str " in " | ("copy file "|"move file "|"rename file ") str " to ") str | "trash file " str"#;

/// One or several orders in one sentence.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    /// They take the place of the work that runs; else they come after it.
    pub instead: bool,
    pub steps: Vec<Quick>,
    /// What has to be looked at and planned, after the steps; or empty.
    pub task: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sense {
    /// Not for Sky: a sound, a curse, talk with somebody else, a video.
    Nothing,
    /// No order yet, but it tells what the next one is about.
    Note,
    Stop,
    /// A word to Sky, and its answer.
    Talk(String),
    Do(Orders),
    /// More about the work that runs, or the answer to a question.
    More(String),
}

pub const RULES: &str = r#"You are the understanding of Sky, a program that controls a Windows computer by voice for its owner. An ear writes down what it hears, often wrong: a word may only sound like the right one, and it also hears other people, videos and the owner talking to themselves. Say what the owner means now. "Lately" is what was said and done before, oldest first: "it", "that", "the problem", "the second one" mean something from there or in front.

Orders, one a line, in the order they are to be done:
open "NAME" — go to one program, website, folder, file, address or open window
home "SITE" — the start page (main page, home page) of a website, also when another page of it is open
search "WORDS" on "PLACE" — PLACE is a website or program, "here" for the page in front, or "the web". WORDS are what a person would type: short, the whole subject from what was said lately, never "it" or "that"
minimize "NAME", maximize "NAME", close "NAME" — a window or a page
scroll down, scroll up — once; scroll down slowly, scroll up slowly — on and on, until told to stop
back — the page that was here before
show "WHAT" — points at one thing on the screen: for "where is", "show me", "mark it", "circle it". WHAT says fully what it is, in the owner's language: "the logo of the shop". When they now only say "show it" or "draw something so that I see it", WHAT is the thing spoken of before. A question what colour, how much, who or which is no "show" but a task
pause, play, play next, play previous — the video or song
volume video 20, volume computer 20 — exactly this loud, in percent; or up, down, mute, unmute in the place of the number. video: the sound of a video, a song, a program. computer: only when they name the computer. Neither named: volume 20, volume down
repeat — the last order once more, exactly the same: "do it again"
do forward, refresh, new tab, reopen tab (the page closed last), tab to the right (the next one), tab to the left, first tab, last tab, close tab, close other tabs, show desktop, full screen, undo, redo, copy, paste, select all, save, zoom in, zoom out, clear drawing (what Sky drew goes away), screenshot (a picture of the screen, only when they want to keep one)
left half "NAME", right half "NAME" — a window on that half of the screen; two of them stand side by side
new folder "NAME" in "PLACE", copy file "FILE" to "PLACE", move file "FILE" to "PLACE", rename file "FILE" to "NEW NAME", trash file "FILE" — files and folders on the computer; "latest download" is a FILE too, "desktop" and "downloads" a PLACE
task "…" — anything else that is to be done, pressed, written, drawn or looked up on the screen: one clear order in the owner's language with all names and details; "I" stays "I". A question about what is on the screen is a task too and stays that question. Never add what was not said. Only as the last line

Or one of these alone:
note — no order yet, but the owner tells what they are busy with, what they want or what is wrong: it will be needed soon
talk "…" — a greeting, a thank you, a question about Sky itself, a complaint about Sky: a short, warm answer in the owner's language
nothing — not meant for Sky: a mumble, a curse, talk with others, half a sentence without sense
more "…" — only while Sky works or waits for an answer: a detail or a correction of that same work
stop — the work that runs shall end

While Sky works, a different order is not "more": write that order; it is done afterwards. Write instead before it when the owner drops the work that runs. When the owner says the same again, Sky did not do what was meant: say more exactly what is wanted. A thing they name that is in another window than the front one: open that window first. If you do not know what is wanted, never guess: note, nothing, or talk with a short question when it was clearly said to Sky. One word without sense is no order."#;

/// Examples as a conversation of its own: a small model learns a form from
/// these better than from rules.
const SHOWN: [(&str, &str); 71] = [
    ("Front: Vidora\nHeard: look for tea recipes and open the first one", "search \"tea recipes\" on \"Vidora\"\ntask \"Open the first result\""),
    ("Front: Baking bread - Vidora\nHeard: open the third video on the left side", "task \"Open the third video on the left side\""),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: I am so tired, my back", "nothing"),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: what the hell, man", "nothing"),
    ("Front: News\nHeard: show me the desktop", "do show desktop"),
    ("Front: Cart - Shop\nHeard: what colour is the bag on this picture?", "task \"What colour is the bag on this picture?\""),
    ("Front: Baking bread - Vidora\nHeard: okay, can you show me, uh, where is the logo of Vidora?", "show \"the logo of Vidora\""),
    ("Front: Baking bread - Vidora\nLately: \"show me the red button\" (done: Here it is: the red button)\nHeard: I don't see it, draw something so that I see it", "show \"the red button\""),
    ("Front: Baking bread - Vidora\nHeard: can you make this, uh, this drawing disappear?", "do clear drawing"),
    ("Front: Calculator\nWindows: Baking bread - Vidora\nHeard: where is the search on Vidora?", "open \"Vidora\"\nshow \"the search field of Vidora\""),
    ("Front: Baking bread - Vidora\nHeard: can you make the video, uh, twenty percent?", "volume video 20"),
    ("Front: Baking bread - Vidora\nHeard: the sound of the laptop to 60", "volume computer 60"),
    ("Front: Baking bread - Vidora\nSky works on: open the second video\nHeard: no no, pause the video", "instead\npause"),
    ("Front: Mail\nLately: \"show me the send button\" (done: Here it is: the send button)\nHeard: can you do that again?", "repeat"),
    ("Front: Mail\nHeard: Bottle.", "talk \"I heard “Bottle”. What shall I do?\""),
    ("Front: News\nHeard: وريني فين كاينة خانة البحث", "show \"خانة البحث\""),
    ("Front: Baking bread - Vidora\nHeard: كمل الفيديو", "play"),
    ("Front: Mail\nHeard: put the last thing I downloaded into the Taxes folder", "move file \"latest download\" to \"Taxes\""),
    ("Front: Mail\nWindows: Word, Chess\nHeard: I want Word on the left and chess on the right", "left half \"Word\"\nright half \"Chess\""),
    ("Front: News\nHeard: دير ليا مجلد جديد فالبيرو سميه السفر", "new folder \"السفر\" in \"desktop\""),
    ("Front: News\nHeard: اكتب كلمة مرحبا على الشاشة", "task \"اكتب كلمة مرحبا على الشاشة\""),
    ("Front: Mail\nHeard: draw circle and screen", "task \"Draw a circle on the screen\""),
    ("Front: News\nHeard: can you drone me a house here?", "task \"Draw a house here\""),
    ("Front: News\nHeard: go to the calendar tab and add a meeting at five", "open \"Calendar\"\ntask \"Add a meeting at five in the calendar\""),
    ("Front: Inbox - Mail\nHeard: Hawar you?", "talk \"Doing great, and ready. What shall we do?\""),
    ("Front: Mail\nWindows: Spotify, Budget.xlsx - Excel\nHeard: okay, uh, go to the Excel, go.", "open \"Excel\""),
    ("Front: Spotify\nWindows: Mail\nHeard: Can you make this Spotify window small, hide it?", "minimize \"Spotify\""),
    ("Front: Mail\nHeard: Hmm.", "nothing"),
    ("Front: Mail\nLately: \"play some jazz\" (done: a jazz video plays)\nHeard: صافي، خلاص.", "nothing"),
    ("Front: Maps\nHeard: قلب على مطعم فمراكش", "search \"مطعم في مراكش\" on \"here\""),
    ("Front: News\nHeard: What's the bad salad?", "nothing"),
    ("Front: Facebook\nHeard: I want the main page of this Facebook, uh, home", "home \"Facebook\""),
    ("Front: Mina's photos | Facebook\nLately: \"go to Facebook\" (done: Facebook is in front)\nHeard: go to Facebook, the first page", "home \"Facebook\""),
    ("Front: Mail\nHeard: my bike makes a strange noise", "note"),
    ("Front: Mail\nLately: \"my bike makes a strange noise\"; \"it comes from the chain\"\nHeard: can you find a video that shows how to repair that?", "search \"how to fix a noisy bike chain\" on \"YouTube\""),
    ("Front: Mail\nHeard: عندي مشكل فالطابعة ديالي", "note"),
    ("Front: YouTube\nLately: \"عندي مشكل فالطابعة ديالي\"; \"ما كتشدش الويفي\"\nHeard: بغيت شي فيديو يحل ليا هاد المشكل", "search \"حل مشكلة الطابعة لا تتصل بالواي فاي\" on \"YouTube\""),
    ("Front: Facebook\nSky works on: scroll down slowly\nHeard: okay enough, stop the scrolling", "stop"),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: and tell him I come at five", "more \"tell him I come at five\""),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: and then open Wikipedia", "open \"Wikipedia\""),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: no, forget that, open the calendar", "instead\nopen \"Calendar\""),
    ("Front: Mail\nSky works on: write an email to Karim\nHeard: did you see the match yesterday, crazy", "nothing"),

    ("Front: Shop\nHeard: how many things are in the, in the basket?", "task \"How many things are in the basket?\""),
    ("Front: Mail\nHeard: سير لليوتوب وقلب على موسيقى هادئة", "open \"YouTube\"\nsearch \"موسيقى هادئة\" on \"YouTube\""),
    ("Front: Photos\nHeard: tell me, who in here did I not call yet, who can I still call?", "task \"Who in here did I not call yet, who can I still call?\""),
    ("Front: Music\nSky works on: play the blue album\nHeard: and loud", "more \"loud\""),
    ("Front: jazz - YouTube\nLately: \"play some jazz\" (done: a jazz video plays)\nHeard: no no, the second one", "task \"Play the second jazz video in the results\""),
    ("Front: Mail\nSky asked: Shall I send it to Karim?\nHeard: yeah do that", "more \"yes\""),
    ("Front: Shop\nSky asked: Shall I press \"Pay now\"?\nHeard: yes yes yes, go", "more \"yes\""),
    ("Front: red shoes - Shop\nLately: \"search red shoes\" (done: Here is what I found: red shoes)\nHeard: yeah that, the last one, the last one", "task \"Open the last red shoes in the results\""),

    ("Front: Mail\nLately: \"my car has a problem\"\nHeard: in the brakes", "note"),
    ("Front: Music\nHeard: نقص شوية، راه مجهد", "volume down"),
    ("Front: Recipes - Kitchen\nHeard: look here for something with rice", "search \"rice\" on \"here\""),
    ("Front: News\nHeard: رجع للور", "back"),
    ("Front: News\nWindows: letter.docx - Word\nHeard: take me back to the Word file", "open \"Word\""),
    ("Front: News\nHeard: لاباس عليك؟", "talk \"لاباس الحمد لله! آش نديرو؟\""),
    ("Front: Facebook\nHeard: scroll down but slowly please", "scroll down slowly"),
    ("Front: Mail\nHeard: شكرا بزاف", "talk \"العفو! أنا هنا.\""),
    ("Front: Chess\nHeard: you never understand me, you are bad", "talk \"I'm sorry. Tell me once more what you want, and I do it.\""),
    ("Front: Chess\nHeard: and then she said to him that", "nothing"),
    ("Front: Notes\nHeard: open a new note and write buy milk and eggs", "task \"Open a new note and write: buy milk and eggs\""),
    ("Front: Mail\nHeard: open the text editor and write me a small poem about rain", "open \"Notepad\"\ntask \"Write a small poem about rain in Notepad\""),
    ("Front: Mail\nWindows: Notes\nHeard: سد هاد النافذة", "close \"Mail\""),
    ("Front: Shop - Google Chrome\nLately: \"close Spotify\" (done: Spotify is closed)\nHeard: close it", "close \"Spotify\""),
    ("Front: Shop - Google Chrome\nLately: \"close this page\" (done: The page is closed)\nHeard: bring back the page that you closed", "do reopen tab"),
    ("Front: Shop - Google Chrome\nHeard: سد الصفحات لخرين وخلي غير هادي", "do close other tabs"),
    ("Front: Shop - Google Chrome\nHeard: go to Netflix dot com", "open \"netflix.com\""),
    ("Front: News\nHeard: close this page and go back to the first one", "do close tab\ndo first tab"),
    ("Front: News\nHeard: search for cheap flights to Madrid", "search \"cheap flights to Madrid\" on \"the web\""),
    ("Front: Shop\nHeard: click on the logo up there, the logo of the shop", "task \"Click on the logo of the shop\""),
    ("Front: Paint\nHeard: ارسم ليا شي شجرة هنا", "task \"ارسم شجرة هنا\""),
];

fn cut(s: &str, most: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace('"', "'").chars().take(most).collect()
}

/// What Sky knows, and what it heard, as the model reads it.
fn told(heard: &str, s: &Scene) -> String {
    let mut t = format!("Front: {}", if s.front.is_empty() { "the desktop".into() } else { cut(&s.front, 80) });
    if !s.others.is_empty() {
        t += &format!("\nWindows: {}", s.others.iter().take(8).map(|o| cut(o, 50)).collect::<Vec<_>>().join(", "));
    }
    if !s.before.is_empty() {
        t += &format!("\nLately: {}", s.before.iter().map(|b| b.chars().take(170).collect::<String>()).collect::<Vec<_>>().join("; "));
    }
    if !s.work.is_empty() {
        t += &format!("\nSky works on: {}", cut(&s.work, 200));
    }
    if !s.asked.is_empty() {
        t += &format!("\nSky asked: {}", cut(&s.asked, 160));
    }
    t + &format!("\nHeard: {}", cut(heard, 700))
}

/// The whole conversation for the engine. `slim`: with half of the examples.
pub fn messages(heard: &str, s: &Scene, slim: bool) -> serde_json::Value {
    let mut all = vec![json!({ "role": "system", "content": RULES })];
    for (q, a) in SHOWN.into_iter().step_by(if slim { 2 } else { 1 }) {
        all.push(json!({ "role": "user", "content": q }));
        all.push(json!({ "role": "assistant", "content": a }));
    }
    let mut now = told(heard, s);
    if let Some(l) = tongue() {
        now = format!("(If you talk: in {l}.)\n{now}");
    }
    all.push(json!({ "role": "user", "content": now }));
    all.into()
}

/// Only these lines can be written; "more", "stop" and "instead" only while
/// there is something to add to.
pub fn grammar(s: &Scene) -> String {
    let (busy, instead) = if s.work.is_empty() && s.asked.is_empty() { ("", "") } else { (" | \"more \" str | \"stop\"", "\"instead\\n\"? ") };
    // To a question nobody answers with one of the small deeds.
    let small = if s.asked.is_empty() { " | \"do \" deed" } else { "" };
    let deeds: Vec<String> = DEEDS.iter().map(|d| format!("\"{}\"", d.name)).collect();
    format!(
        "root ::= {instead}orders | \"talk \" str | \"note\" | \"nothing\"{busy}\n\
         orders ::= task | one (\"\\n\" one){{0,3}} (\"\\n\" task)?\n\
         task ::= \"task \" str\n\
         one ::= (\"open \"|\"home \"|\"minimize \"|\"maximize \"|\"close \"|\"left half \"|\"right half \") str | {FILES} | {SOUNDS} | \"show \" str | \"repeat\" | \"search \" str \" on \" str | \"scroll \" (\"down\"|\"up\") \" slowly\"? | \"back\"{small}\n\
         deed ::= {}\n\
         str ::= \"\\\"\" [^\"\\n]+ \"\\\"\"\n",
        deeds.join("|")
    )
}

pub fn order(line: &str) -> Option<Quick> {
    for (begin, deal, mid) in [("new folder ", Deal::New, "\" in \""), ("copy file ", Deal::Copy, "\" to \""), ("move file ", Deal::Move, "\" to \""), ("rename file ", Deal::Rename, "\" to \""), ("trash file ", Deal::Trash, "\n")] {
        if let Some(rest) = line.trim().strip_prefix(begin) {
            let (a, b) = rest.trim().split_once(mid).unwrap_or((rest, ""));
            let bare = |s: &str| s.trim().trim_matches('"').trim().to_string();
            let (a, b) = (bare(a), bare(b));
            return (!a.is_empty() && (!b.is_empty() || matches!(deal, Deal::New | Deal::Trash))).then_some(Quick::File(deal, a, b));
        }
    }
    let line = line.replacen("left half ", "left-half ", 1).replacen("right half ", "right-half ", 1);
    let (verb, rest) = line.split_once(' ').unwrap_or((&line, ""));
    let rest = rest.trim();
    let text = rest.trim_matches('"').trim().to_string();
    if let Some((p, _)) = Play::ALL.iter().find(|p| p.1 == line.trim()) {
        return Some(Quick::Play(*p));
    }
    if text.is_empty() && !["back", "repeat"].contains(&verb) {
        return None;
    }
    Some(match verb {
        "back" => Quick::Back,
        "repeat" => Quick::Again,
        "show" => Quick::Show(text),
        "volume" => match rest.split_once(' ') {
            Some(("video", l)) => Quick::Volume(Whose::Video, Level::read(l)?),
            Some(("computer", l)) => Quick::Volume(Whose::Computer, Level::read(l)?),
            _ => Quick::Volume(Whose::Any, Level::read(rest)?),
        },
        "scroll" => Quick::Scroll { down: !rest.starts_with("up"), slowly: rest.ends_with("slowly") },
        "open" => Quick::Open(text),
        "home" => Quick::Home(text),
        "search" => {
            let (what, place) = rest.rsplit_once("\" on \"").unwrap_or((rest, "here"));
            let what = what.trim_matches('"').trim();
            (!what.is_empty()).then(|| Quick::Search(what.into(), place.trim_matches('"').trim().into()))?
        }
        "minimize" => Quick::Window(Deed::Minimize, text),
        "maximize" => Quick::Window(Deed::Maximize, text),
        "close" => Quick::Window(Deed::Close, text),
        "left-half" => Quick::Window(Deed::Left, text),
        "right-half" => Quick::Window(Deed::Right, text),
        "do" => Quick::Do(DEEDS.iter().position(|d| d.name == text)?),
        _ => return None,
    })
}

pub fn read(said: &str) -> Option<Sense> {
    let mut o = Orders::default();
    for line in said.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        let text = rest.trim().trim_matches('"').trim().to_string();
        match verb {
            "nothing" => return Some(Sense::Nothing),
            "note" => return Some(Sense::Note),
            "stop" => return Some(Sense::Stop),
            "more" if !text.is_empty() => return Some(Sense::More(text)),
            "talk" if !text.is_empty() => return Some(Sense::Talk(text)),
            "instead" => o.instead = true,
            "task" if !text.is_empty() => {
                o.task = text;
                break;
            }
            // The same step twice is one that was only written twice.
            _ => match order(line)? {
                q if o.steps.last() == Some(&q) => {}
                q => o.steps.push(q),
            },
        }
    }
    (!o.steps.is_empty() || !o.task.is_empty()).then_some(Sense::Do(o))
}

impl Quick {
    /// One of the small deeds, by its name.
    pub fn named(name: &str) -> Option<Quick> {
        DEEDS.iter().position(|d| d.name == name).map(Quick::Do)
    }

    /// Only for the ears: it can be done beside any other work.
    pub fn sounds(&self) -> bool {
        matches!(self, Quick::Volume(..) | Quick::Play(_))
    }

    /// The same line again, for the understanding of what comes next.
    pub fn line(&self) -> String {
        match self {
            Quick::Show(w) => format!("show \"{w}\""),
            Quick::Volume(w, l) => format!("volume {}{}", match w { Whose::Any => "", Whose::Video => "video ", Whose::Computer => "computer " }, l.word()),
            Quick::Play(p) => p.word().into(),
            Quick::Again => "repeat".into(),
            Quick::Open(n) => format!("open \"{n}\""),
            Quick::Home(n) => format!("home \"{n}\""),
            Quick::Search(w, p) => format!("search \"{w}\" on \"{p}\""),
            Quick::Window(d, n) => format!("{} \"{n}\"", d.word()),
            Quick::Scroll { down, slowly } => format!("scroll {}{}", if *down { "down" } else { "up" }, if *slowly { " slowly" } else { "" }),
            Quick::Back => "back".into(),
            Quick::Do(i) => DEEDS[*i].name.into(),
            Quick::File(Deal::New, a, b) => format!("new folder \"{a}\" in \"{b}\""),
            Quick::File(Deal::Trash, a, _) => format!("trash file \"{a}\""),
            Quick::File(d, a, b) => format!("{} file \"{a}\" to \"{b}\"", match d { Deal::Copy => "copy", Deal::Move => "move", _ => "rename" }),
        }
    }

    /// What the owner reads when it is done.
    pub fn done(&self, said: &str) -> String {
        let ar = in_arabic(said);
        let t = |a: String, e: String| if ar { a } else { e };
        match self {
            Quick::Open(n) => t(format!("هذا {n}"), format!("Here is {n}")),
            Quick::Home(n) => t(format!("الصفحة الرئيسية: {n}"), format!("The start page of {n}")),
            Quick::Search(w, _) => t(format!("هذه نتائج «{w}»"), format!("Here is what I found: {w}")),
            Quick::Window(Deed::Minimize, n) => t(format!("صغّرت {n}"), format!("{n} is out of the way")),
            Quick::Window(Deed::Maximize, n) => t(format!("كبّرت {n}"), format!("{n} fills the screen")),
            Quick::Window(Deed::Close, n) => t(format!("أغلقت {n}"), format!("{n} is closed")),
            Quick::Window(Deed::Left, n) => t(format!("{n} على اليسار"), format!("{n} is on the left")),
            Quick::Window(Deed::Right, n) => t(format!("{n} على اليمين"), format!("{n} is on the right")),
            Quick::File(Deal::New, a, _) => t(format!("المجلد «{a}» جاهز"), format!("The folder {a} is there")),
            Quick::File(Deal::Copy, a, b) => t(format!("نسخت {a} إلى {b}"), format!("{a} is copied to {b}")),
            Quick::File(Deal::Move, a, b) => t(format!("نقلت {a} إلى {b}"), format!("{a} is in {b} now")),
            Quick::File(Deal::Rename, _, b) => t(format!("اسمه الآن {b}"), format!("It is called {b} now")),
            Quick::File(Deal::Trash, a, _) => t(format!("{a} في سلة المحذوفات"), format!("{a} is in the recycle bin")),
            Quick::Do(i) => if ar { DEEDS[*i].done.1 } else { DEEDS[*i].done.0 }.into(),
            Quick::Show(w) => t(format!("ها هو: {w}"), format!("Here it is: {w}")),
            Quick::Scroll { .. } | Quick::Back | Quick::Volume(..) | Quick::Play(_) | Quick::Again => t("تم".into(), "Done".into()),
        }
    }
}

/// What the owner wants: their own words, what is meant by them, and the
/// steps that need no plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    /// Only these words give permission for anything.
    pub said: String,
    pub steps: Vec<Quick>,
    /// What is left for the mind, after the steps; or empty.
    pub task: String,
}

impl Order {
    pub fn of(said: &str, o: &Orders) -> Order {
        // "What colour is it?" is answered in words; only "where" is shown.
        if let [Quick::Show(_)] = o.steps[..]
            && crate::reflex::asks_what(said)
        {
            return Order { said: said.into(), steps: Vec::new(), task: said.into() };
        }
        // "The second video on the right side" is no half of the screen.
        let mut o = o.clone();
        if crate::reflex::nth(said).is_some_and(|n| n.side.is_some()) && o.steps.iter().any(|q| matches!(q, Quick::Window(..))) {
            o.steps.retain(|q| !matches!(q, Quick::Window(..)));
            if o.task.is_empty() && o.steps.is_empty() {
                o.task = said.into();
            }
        }
        // "Open the first one": that is something on the page, no program.
        if let Some(i) = o.steps.iter().position(|q| matches!(q, Quick::Open(n) if crate::reflex::counted(n))) {
            let rest: Vec<String> = o.steps[i..].iter().map(Quick::line).chain((!o.task.is_empty()).then(|| o.task.clone())).collect();
            return Order { said: said.into(), steps: o.steps[..i].to_vec(), task: rest.join(", then ") };
        }
        Order { said: said.into(), steps: o.steps.clone(), task: o.task.clone() }
    }
    pub fn line(&self) -> String {
        self.steps.iter().map(Quick::line).chain((!self.task.is_empty()).then(|| self.task.clone())).collect::<Vec<_>>().join(", ")
    }
    /// It goes on until somebody stops it.
    pub fn endless(&self) -> bool {
        matches!(self.steps.last(), Some(Quick::Scroll { slowly: true, .. })) && self.task.is_empty()
    }
    /// The same thing is wanted.
    pub fn same(&self, o: &Order) -> bool {
        fold(&self.line()) == fold(&o.line())
    }
}

impl From<&str> for Order {
    fn from(s: &str) -> Order {
        Order { said: s.into(), task: s.into(), steps: Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_example_is_a_line_that_can_be_read() {
        for (_, a) in SHOWN {
            assert!(read(a).is_some(), "{a}");
        }
        let steps = |s: &str| match read(s) {
            Some(Sense::Do(o)) => o,
            other => panic!("{other:?}"),
        };
        assert_eq!(steps("scroll up slowly").steps, [Quick::Scroll { down: false, slowly: true }]);
        assert_eq!(steps("search \"a on b\" on \"YouTube\"").steps, [Quick::Search("a on b".into(), "YouTube".into())]);
        let two = steps("instead\ndo close tab\ndo first tab\ntask \"write it\"");
        assert!(two.instead && two.steps.len() == 2 && two.task == "write it");
        assert_eq!(steps("open \"A\"\nopen \"A\"").steps.len(), 1);
        assert_eq!(steps("volume video 5").steps, [Quick::Volume(Whose::Video, Level::To(5))]);
        assert_eq!(steps("volume down").steps, [Quick::Volume(Whose::Any, Level::Down)]);
        assert_eq!(steps("open \"A\"\nplay next").steps[1], Quick::Play(Play::Next));
        for l in ["pause", "play", "repeat", "show \"the logo\"", "volume computer 30", "volume mute"] {
            assert_eq!(order(l).unwrap().line(), l);
        }
        let o = Order::of("x", &steps("search \"tea\" on \"here\"\nopen \"the first video\""));
        assert_eq!((o.steps.len(), o.task.as_str()), (1, "open \"the first video\""));
        assert_eq!(read("open \"\""), None);
        assert!(!grammar(&Scene::default()).contains("more") && grammar(&Scene { work: "x".into(), ..Default::default() }).contains("more"));
        assert!(DEEDS.iter().all(|d| RULES.contains(d.name)));
    }
}
