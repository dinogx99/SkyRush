//! Every text the overlay writes itself, in Arabic and English, and the
//! agent's steps in words. What the agent says (`say`, `done`) comes from the
//! brain, in the language of the request.

use std::sync::OnceLock;

use skyrush_client_core::draw::Draw;
use skyrush_client_core::lines::{Button, Line};

use super::Why;
use super::names::{self, Arrange};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ar,
    En,
}

/// Other programs may hold a key, so the window tells which one it got.
static TALK_KEY: OnceLock<String> = OnceLock::new();

/// The talk keys by name, shown wherever a text says `{talk}`.
pub fn set_talk_key(name: &str) {
    let _ = TALK_KEY.set(name.to_string());
}

pub fn with_talk_key(text: &str) -> String {
    text.replace("{talk}", TALK_KEY.get().map_or("Ctrl+Alt+F", |k| k))
}

/// The longest typed text shown in a step.
const TYPED_CHARS: usize = 60;

/// Arabic when the text holds an Arabic letter; None when it holds no letter.
pub fn lang_of(text: &str) -> Option<Lang> {
    if text.chars().any(is_arabic) {
        Some(Lang::Ar)
    } else if text.chars().any(char::is_alphabetic) {
        Some(Lang::En)
    } else {
        None
    }
}

fn is_arabic(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// The text reads from right to left: its first letter decides.
pub fn is_rtl(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| is_arabic(c) || matches!(c, '\u{0590}'..='\u{05FF}'))
}

macro_rules! words {
    ($($name:ident: $ar:expr, $en:expr;)*) => {
        impl Lang {
            $(pub fn $name(self) -> &'static str {
                match self { Lang::Ar => $ar, Lang::En => $en }
            })*
        }
    };
}

words! {
    starting: "أستعد…", "Getting ready…";
    ready: "جاهز", "Ready";
    listening: "أسمعك…", "Listening…";
    reading: "أفهم ما قلته…", "One moment…";
    thinking: "أفكر…", "Thinking…";
    acting: "أعمل…", "Working…";
    asking: "أحتاج موافقتك", "I need your OK";
    done: "تم", "Done";
    not_done: "لم يكتمل", "Not finished";
    stopped: "توقفت", "Stopped";
    problem: "حدثت مشكلة", "Something went wrong";
    yes: "نعم", "Yes";
    no: "لا", "No";
    allow: "أوافق", "Allow";
    refuse: "ليس الآن", "Not now";
    hello: "أنا أسمعك. قل ما تريد مباشرة: «Open Chrome» أو «Search YouTube for music» أو «Close this window». قل «stop» لأتوقف، واضغط الميكروفون في الشريط لإغلاقه.", "I'm listening. Just say it: “Open Chrome”, “Search YouTube for music”, “Close this window”. Say “stop” to stop me. Click the microphone in the bar to close it.";
    mic_off: "لا يصلني أي صوت من الميكروفون. ربما هو مكتوم (زر الكتم في السماعة)، أو غير مسموح به في إعدادات ويندوز: الخصوصية، ثم الميكروفون.", "No sound at all comes from the microphone. It may be muted (the button on the headset), or not allowed in Windows Settings, Privacy, Microphone.";
    say_it: "قل لي ماذا أفعل", "Tell me what to do";
    heard: "سمعت:", "Heard:";
    your_hands: "أنتظر حتى تنتهي يداك…", "Waiting for your hands…";
    mic_closed: "الميكروفون مغلق", "Microphone off";
    mic_silent: "لا صوت من الميكروفون", "No sound from the microphone";
    by_escape: "توقف كل شيء لأنك ضغطت Esc مرتين.", "Everything stopped: you pressed Esc twice.";
    by_request: "توقفت كما طلبت.", "I stopped, as you asked.";
    type_here: "اكتب طلبك ثم Enter", "Type a request, then Enter";
    menu_talk: "افتح أو أغلق الميكروفون  ({talk})", "Microphone on or off  ({talk})";
    menu_type: "اكتب  (Ctrl+Alt+K)", "Type  (Ctrl+Alt+K)";
    menu_stop: "أوقف المهمة", "Stop the task";
    menu_quit: "إغلاق SkyRush", "Quit SkyRush";
    menu_settings: "الإعدادات", "Settings";
    settings: "إعدادات SkyRush", "SkyRush settings";
    who_thinks: "من يفهم الشاشة ويخطط الخطوات", "Who reads the screen and plans the steps";
    this_computer: "هذا الجهاز", "This computer";
    local_note: "مجاني. شاشتك وصوتك يبقيان على هذا الجهاز، وعند البحث في الإنترنت تخرج كلمات البحث فقط.", "Free. Your screen and voice stay on this computer; when something is looked up on the web, only the search words go out.";
    hosted_note: "تُرسل الشاشة وطلباتك إلى {name} أثناء تنفيذ المهام، وتدفع لهم مقابل الاستخدام.", "While a task runs, your screen and your requests are sent to {name}, and you pay them for the use.";
    voice_here: "صوتك يبقى على هذا الجهاز.", "Your voice stays on this computer.";
    voice_there: "وصوتك يُرسل إليهم أيضًا.", "Your voice is sent to them too.";
    speech_there: "يحوّل صوتي إلى نص أيضًا (يُرسل الصوت إليهم)", "It also turns my voice into text (the sound is sent to them)";
    think_long: "التفكير أطول (أدق وأبطأ)", "Think longer (more careful, slower)";
    models_hint: "النموذج: اختر أو اكتب اسمًا آخر", "Model: choose one, or write another name";
    quick_one: "السريع", "quick";
    automatic: "تلقائي", "Automatic";
    api_key: "المفتاح", "API key";
    get_key: "احصل على مفتاح", "Get a key";
    paste_key: "الصقه هنا", "paste it here";
    key_saved: "محفوظ في ويندوز", "saved in Windows";
    key_first: "الصق المفتاح أولاً.", "Paste a key first.";
    use_this: "استخدم هذا", "Use this";
    in_use: "تم الحفظ، وسيعمل خلال ثوانٍ.", "Saved. It is ready in a few seconds.";
    mic_at_start: "الاستماع فور تشغيل البرنامج", "Listen as soon as it starts";
    ask_before: "اسألني قبل الإرسال أو الحذف أو الإغلاق", "Ask me before sending, deleting or closing";
    start_up: "التشغيل مع ويندوز", "Start with Windows";
    i_speak: "أتحدث", "I speak";
    bar_back: "أعد الشريط إلى أعلى الوسط", "Put the bar back at the top";
    try_again: "اضغط هنا لأحاول مرة أخرى", "Click to try again";
    no_consent: "لن أرى الشاشة ولن أتحكم بشيء حتى توافق. شغّلني مرة أخرى عندما تريد.", "I will not see the screen or control anything until you allow it. Start me again when you want.";
    looking: "أنظر عن قرب", "Looking closer";
    waiting: "أنتظر", "Waiting";
    moving: "أحرك المؤشر", "Moving the pointer";
    dragging: "أسحب", "Dragging";
    scroll_down: "أنزل في الصفحة", "Scrolling down";
    scroll_up: "أصعد في الصفحة", "Scrolling up";
    scroll_side: "أمرر جانبيًا", "Scrolling sideways";
    clicking: "أضغط هنا", "Clicking here";
    right_clicking: "أضغط بالزر الأيمن", "Right-clicking";
    double_clicking: "أضغط مرتين", "Double-clicking";
    letting_go: "أترك الزر", "Letting go";
    this_window: "هذه النافذة", "this window";
    holding: "أمسك الزر", "Holding";
}

pub fn why(lang: Lang, why: Why) -> &'static str {
    match why {
        Why::Escape => lang.by_escape(),
        Why::Asked => lang.by_request(),
    }
}

/// The one question before the first run: everything the agent may do, who
/// sees the screen, and what it still asks about. `recipients`: hosted
/// services that would receive the screen; empty when everything stays here.
pub fn consent(lang: Lang, recipients: &[String]) -> String {
    let who = recipients.join(if lang == Lang::Ar { "، " } else { ", " });
    let stays = match (lang, recipients.is_empty()) {
        (Lang::Ar, true) => "كل شيء يبقى على هذا الجهاز.".into(),
        (Lang::Ar, false) => format!("تُرسل الشاشة وطلباتك إلى: {who}."),
        (Lang::En, true) => "Everything stays on this computer.".into(),
        (Lang::En, false) => format!("The screen and your requests go to: {who}."),
    };
    match lang {
        Lang::Ar => format!(
            "هل تعطيني التحكم الكامل بهذا الحاسوب؟\n\nسأرى الشاشة، وأضغط وأكتب وأرسل وأحذف وأثبّت وأفتح وأغلق ما تطلبه دون أن أسألك كل مرة. أسمع ما دام الميكروفون في الشريط مفتوحًا، وأنظر إلى الشاشة أثناء تنفيذ طلبك فقط. {stays}\n\nأسألك فقط قبل دفع المال وقبل إيقاف حماية ويندوز. قل «stop» أو اضغط Esc مرتين لأتوقف. لن أسأل هذا مرة أخرى."
        ),
        Lang::En => format!(
            "May I have full control of this computer?\n\nI will see the screen, and click, type, send, delete, install, open and close what you ask for, without asking each time. I hear you while the microphone in the bar is on, and look at the screen only while I work on a request. {stays}\n\nI still ask before paying money and before turning off Windows protection. Say “stop” or press Esc twice to stop me. I ask this only once."
        ),
    }
}

/// A step in words, or None for a line that shows nothing new (the agent's
/// own `say` and `done` are shown as its reply).
pub fn step(lang: Lang, line: &Line) -> Option<String> {
    let with = |ar: &str, en: &str, what: &str| {
        Some(match lang {
            Lang::Ar => format!("{ar} {what}"),
            Lang::En => format!("{en} {what}"),
        })
    };
    Some(
        match line {
            Line::Move { .. } => lang.moving(),
            Line::Click { count, .. } if *count > 1 => lang.double_clicking(),
            Line::Click {
                button: Button::Right, ..
            } => lang.right_clicking(),
            Line::Click { .. } | Line::PressElement { .. } | Line::FocusElement { .. } => lang.clicking(),
            Line::Double { .. } => lang.double_clicking(),
            Line::Drag { .. } => lang.dragging(),
            Line::Scroll { dx, dy, .. } if dx.abs() > dy.abs() => lang.scroll_side(),
            Line::Scroll { dy, .. } if *dy < 0 => lang.scroll_up(),
            Line::Scroll { .. } => lang.scroll_down(),
            Line::Type { text } | Line::TypeElement { text, .. } => {
                return with("أكتب:", "Typing:", &shorten(text, TYPED_CHARS));
            }
            Line::Press { keys } => return with("أضغط", "Pressing", &keys_shown(keys)),
            Line::Draw(Draw::Mark(m)) if !m.text.is_empty() => {
                return with("أشير:", "Showing:", &shorten(&m.text, TYPED_CHARS));
            }
            Line::Draw(_) => return None,
            Line::Open { target } if names::volume(target).is_some() => {
                let percent = names::volume(target).unwrap_or_default();
                return with("الصوت:", "Sound:", &format!("{percent}%"));
            }
            Line::Open { target } => {
                let (ar, en, what) = match names::arrange(target) {
                    None => ("أفتح", "Opening", Some(target.clone())),
                    Some((Arrange::Close, of)) => ("أغلق", "Closing", of),
                    Some((Arrange::Minimize, of)) => ("أصغّر", "Minimizing", of),
                    Some((Arrange::Maximize, of)) => ("أكبّر", "Maximizing", of),
                    Some((Arrange::Restore, of)) => ("أستعيد", "Restoring", of),
                };
                let what = what.unwrap_or_else(|| lang.this_window().into());
                return with(ar, en, &shorten(&what, TYPED_CHARS));
            }
            Line::Hold { .. } => lang.holding(),
            Line::Release { .. } => lang.letting_go(),
            Line::Wait { .. } => lang.waiting(),
            Line::NoInput { verb } if verb == "inspect" => lang.looking(),
            Line::NoInput { .. } => return None,
        }
        .to_string(),
    )
}

/// `control+s` as the keyboard says it: `Ctrl+S`.
fn keys_shown(keys: &[String]) -> String {
    let name = |k: &String| match k.as_str() {
        "control" | "ctrl" => "Ctrl".into(),
        "return" | "enter" => "Enter".into(),
        "cmd" | "win" | "super" => "Win".into(),
        "escape" | "esc" => "Esc".into(),
        "option" | "alt" => "Alt".into(),
        k => {
            let mut c = k.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        }
    };
    let shown: Vec<String> = keys.iter().map(name).collect();
    shown.join("+")
}

/// What a line of a summary is, by the sign it begins with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Title,
    Good,
    Watch,
    Bad,
    Plain,
}

/// A line of a written answer and how it is shown: `# ` a title, `✓` good,
/// `⚠` to watch, `✗` bad. The stars of markdown go.
pub fn sort_of(line: &str) -> (Sort, String) {
    let line = line.trim().replace("**", "").replace('`', "");
    let (sort, text) = match line.chars().next() {
        Some('#') => (Sort::Title, line.trim_start_matches('#').trim().to_string()),
        Some('✓' | '✔' | '✅') => (Sort::Good, line),
        Some('⚠' | '❗') => (Sort::Watch, line),
        Some('✗' | '✘' | '❌') => (Sort::Bad, line),
        Some('-' | '*') if line.chars().nth(1) == Some(' ') => {
            (Sort::Plain, format!("•{}", line.trim_start_matches(['-', '*'])))
        }
        _ => (Sort::Plain, line),
    };
    (sort, text)
}

/// One line of at most `max` characters.
pub fn shorten(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// At most `max` characters, keeping its lines (a list, steps).
pub fn shorten_lines(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// A brain error in the user's words; unknown ones keep the brain's message.
pub fn problem(lang: Lang, code: &str, message: &str) -> String {
    match (lang, code) {
        (_, "audio_busy") => lang.reading().into(),
        (Lang::Ar, "timeout") => "استغرقت المهمة وقتًا أطول من المسموح، فتوقفت.".into(),
        (Lang::Ar, "max_turns") => "وصلت إلى أقصى عدد من الخطوات قبل أن تكتمل المهمة. قل لي: أكمل.".into(),
        (Lang::Ar, "missing_key") => "النموذج المختار يحتاج مفتاحًا. افتح الإعدادات من الشريط والصقه هناك.".into(),
        (Lang::En, "missing_key") => {
            "The chosen model needs a key. Open Settings in the bar and paste it there.".into()
        }
        _ => message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyrush_client_core::lines::parse;

    fn said(lang: Lang, line: &str) -> Option<String> {
        step(lang, &parse(line).unwrap())
    }

    #[test]
    fn the_language_follows_the_letters() {
        assert_eq!(lang_of("افتح Notepad"), Some(Lang::Ar));
        assert_eq!(lang_of("open it"), Some(Lang::En));
        assert_eq!(lang_of("123 !"), None);
        assert!(is_rtl("«افتح» Notepad") && !is_rtl("Notepad مفتوح") && !is_rtl("42"));
    }

    #[test]
    fn steps_are_told_in_the_users_language() {
        assert_eq!(said(Lang::Ar, r#"open "Notepad""#).unwrap(), "أفتح Notepad");
        assert_eq!(said(Lang::Ar, "press control+s").unwrap(), "أضغط Ctrl+S");
        assert_eq!(said(Lang::En, r#"open "close window""#).unwrap(), "Closing this window");
        assert_eq!(
            said(Lang::En, r#"open "minimize window Word""#).unwrap(),
            "Minimizing Word"
        );
        assert_eq!(said(Lang::En, "press return").unwrap(), "Pressing Enter");
        assert_eq!(said(Lang::En, "click 1 2").unwrap(), "Clicking here");
        assert_eq!(said(Lang::En, "double 1 2").unwrap(), "Double-clicking");
        assert_eq!(said(Lang::En, "scroll 1 2 0 -300").unwrap(), "Scrolling up");
        assert_eq!(said(Lang::En, r#"say "hi""#), None, "its words are the reply itself");
        let long = format!(r#"type "{}""#, "word ".repeat(40));
        assert!(said(Lang::En, &long).unwrap().chars().count() < 80);
    }

    #[test]
    fn the_consent_names_who_sees_the_screen() {
        assert!(consent(Lang::Ar, &[]).contains("يبقى على هذا الجهاز"));
        let hosted = consent(Lang::En, &["OpenRouter".into()]);
        assert!(hosted.contains("OpenRouter") && !hosted.contains("stays on this computer"));
        assert!(hosted.contains("Esc twice") && hosted.contains("paying money"));
        for may in ["see", "click", "type", "send", "delete", "install", "open", "close"] {
            assert!(hosted.contains(may), "{may}");
        }
    }
}
