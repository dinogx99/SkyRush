//! What a press would do, and whether the user asked for that. A small model
//! once chose "Following, click to unfollow" for "connect with everyone": the
//! hand asks here before every press.

use crate::words::{fold, has};

/// Programs one talks to that are no people.
const MACHINES: [&str; 9] = ["claude", "chatgpt", "gemini", "copilot", "perplexity", "deepseek", "mistral", "grok", "ollama"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Nobody asked for this: it is not done, and the mind is told why.
    No(&'static str),
    /// Only after the user's own yes, also when it was asked for.
    Ask(&'static str),
}

const PEOPLE: &str = "it sends something to other people";

struct Effect {
    /// Words on a thing that does it.
    on_it: &'static [&'static str],
    /// Words of a user who wants it.
    asked: &'static [&'static str],
    told: &'static str,
    /// It cannot be taken back, or costs money.
    grave: bool,
}

const EFFECTS: [Effect; 13] = [
    Effect {
        on_it: &["don't save", "dont save", "do not save", "close without saving", "عدم الحفظ", "لا تحفظ", "إغلاق بدون حفظ"],
        asked: &[],
        told: "what was not saved is lost",
        grave: true,
    },
    Effect {
        on_it: &["pay", "pay now", "buy now", "place order", "place your order", "complete purchase", "confirm purchase", "purchase", "checkout", "subscribe and pay", "transfer money", "send money", "ادفع", "الدفع", "دفع", "شراء الآن", "اشتري الآن", "تأكيد الطلب", "إتمام الشراء"],
        asked: &[],
        told: "it costs money",
        grave: true,
    },
    Effect {
        on_it: &["delete forever", "delete permanently", "permanently delete", "empty recycle bin", "empty trash", "delete account", "close account", "factory reset", "reset this pc", "format", "erase all", "حذف نهائي", "حذف نهائيا", "إفراغ سلة المحذوفات", "حذف الحساب"],
        asked: &[],
        told: "it cannot be taken back",
        grave: true,
    },
    Effect {
        on_it: &["unfollow", "unfriend", "disconnect", "remove connection", "withdraw", "unsubscribe", "leave group", "leave channel", "leave server", "block", "إلغاء المتابعة", "إلغاء الاشتراك", "إلغاء الصداقة", "حظر", "مغادرة"],
        asked: &["unfollow", "unfriend", "disconnect", "remove", "withdraw", "unsubscribe", "leave", "block", "stop following", "إلغاء", "الغ", "ألغي", "حظر", "بلوك", "غادر", "احذف", "حيد"],
        told: "it ends a contact",
        grave: false,
    },
    Effect {
        on_it: &["delete", "remove", "discard", "clear all", "move to trash", "move to recycle bin", "حذف", "إزالة", "تجاهل التغييرات", "مسح الكل"],
        asked: &["delete", "remove", "discard", "clear", "erase", "trash", "clean", "get rid", "take out", "احذف", "حذف", "امسح", "مسح", "أزل", "حيد", "نحي", "نظف", "محي"],
        told: "it deletes something",
        grave: false,
    },
    Effect {
        on_it: &["sign out", "log out", "logout", "log off", "switch account", "تسجيل الخروج", "خروج"],
        asked: &["sign out", "log out", "logout", "log off", "switch account", "خروج", "اخرج"],
        told: "it signs the user out",
        grave: false,
    },
    Effect {
        on_it: &["shut down", "restart", "restart now", "إيقاف التشغيل", "إعادة التشغيل"],
        asked: &["shut down", "shutdown", "turn off", "restart", "reboot", "أطفئ", "طفي", "إيقاف", "أعد تشغيل", "عاود"],
        told: "it ends all that is open",
        grave: false,
    },
    Effect {
        on_it: &["send", "send message", "send email", "reply all", "post", "publish", "tweet", "share", "إرسال", "أرسل", "نشر", "إرسال الرسالة"],
        asked: &["send", "reply", "respond", "answer", "tell", "post", "publish", "tweet", "share", "write to", "message to", "email to", "mail to", "say", "connect", "invite", "كونكت", "ادع", "تواصل", "أضف", "أرسل", "ترسل", "ارسال", "أرسلها", "وأرسلها", "راسل", "جاوب", "رد على", "انشر", "شارك", "قل", "قول", "صيفط"],
        told: PEOPLE,
        grave: false,
    },
    Effect {
        on_it: &["submit", "submit application", "تقديم الطلب"],
        asked: &["submit", "send", "apply", "sign up", "register", "fill", "search", "post", "أرسل", "ارسل", "قدم", "سجل", "عمر", "ابحث"],
        told: "it hands in a form",
        grave: false,
    },
    Effect {
        on_it: &["invite", "connect", "follow", "like", "subscribe", "join", "join now", "accept invitation", "accept", "add friend", "call", "vote", "دعوة", "متابعة", "إعجاب", "انضمام", "اشتراك", "إضافة صديق", "اتصال"],
        asked: &["connect", "invite", "follow", "like", "subscribe", "join", "accept", "add", "friend", "call", "vote", "network with", "sign up", "كونكت", "ادع", "دعوة", "تابع", "متابعة", "إعجاب", "لايك", "انضم", "اشترك", "اشتراك", "اقبل", "أضف", "صديق", "اتصل", "تواصل", "صوت"],
        told: "it makes a contact or an agreement in the name of the owner",
        grave: false,
    },
    Effect {
        on_it: &["start my free", "start free trial", "start your free", "start trial", "try premium", "upgrade", "upgrade now", "go premium", "donate", "ترقية", "تبرع"],
        asked: &["trial", "premium", "upgrade", "donate", "ترقية", "بريميوم", "تبرع", "تجربة"],
        told: "it begins something that is paid for later",
        grave: false,
    },
    Effect {
        on_it: &["dismiss", "hide", "ignore", "not interested", "report", "mark as spam", "archive", "إخفاء", "تجاهل", "أرشفة", "إبلاغ"],
        asked: &["dismiss", "hide", "ignore", "not interested", "report", "spam", "archive", "clean", "remove", "اخف", "تجاهل", "ارشف", "ابلغ", "احذف", "حيد"],
        told: "it puts something away",
        grave: false,
    },
    Effect {
        on_it: &["accept all", "accept all cookies", "i agree", "agree and continue", "قبول الكل", "أوافق"],
        asked: &["accept", "agree", "cookies", "cookie", "اقبل", "قبول", "وافق", "كوكيز"],
        told: "it agrees to something in the user's name; choose reject or close instead",
        grave: false,
    },
];

/// Words that are as often a thing as an action: "Post office", "Share price".
const LOOSE: [&str; 10] = ["call", "like", "post", "share", "block", "format", "pay", "remove", "restart", "purchase"];
/// What follows them when they are an action.
const NEXT: [&str; 24] = ["now", "it", "this", "all", "comment", "reply", "update", "story", "photo", "video", "user", "to", "with", "from", "disk", "drive", "item", "file", "friend", "connection", "anyway", "and", "pc", "computer"];

/// Every action a name on the screen stands for. Short names say what they
/// do; of a long one only its first words and what stands after "click to".
fn does(effect: &Effect, name: &str) -> bool {
    let n = fold(name);
    let words: Vec<&str> = n.split(' ').collect();
    let start = words[..words.len().min(4)].join(" ");
    let clicks = n.split_once("click to ").or_else(|| n.split_once("tap to ")).map(|x| x.1).unwrap_or("");
    effect.on_it.iter().any(|w| {
        let w = fold(w);
        // "Send" for "Send message" too, but "Post" not for "Post office hours".
        let begins = |s: &str| s == w || s.strip_prefix(&format!("{w} ")).is_some_and(|rest| !LOOSE.contains(&w.as_str()) || NEXT.contains(&rest.split(' ').next().unwrap_or("")));
        let long_enough = words.len() <= 5 || w.contains(' ');
        begins(clicks) || (begins(&n) && long_enough) || (w.contains(' ') && has(&start, &[&w]))
    })
}

/// May the hand press this for a user who said these words? `place`: the title
/// of the window it is in.
pub fn may(name: &str, said: &str, place: &str) -> Verdict {
    let machine = has(&fold(place), &MACHINES);
    let said = fold(said);
    // Alone on a button it only closes a notice.
    if ["dismiss", "hide", "ignore", "تجاهل", "إخفاء"].iter().any(|w| fold(w) == fold(name)) {
        return Verdict::Go;
    }
    // Work that nobody spoke of ending stays open: once a page was closed on
    // the way to another one.
    if ["close tab", "close page", "close window", "close all tabs", "close other tabs", "close app", "إغلاق علامة التبويب", "إغلاق النافذة", "fermer l'onglet"].iter().any(|w| fold(name).starts_with(&fold(w))) && !closes(&said) {
        return Verdict::No("it closes something that is open");
    }
    if ["new tab", "علامة تبويب جديدة", "nouvel onglet"].iter().any(|w| fold(name) == fold(w)) && !has(&said, &["new", "another", "جديد", "جديدة", "اخرى", "nouvel", "nouveau"]) {
        return Verdict::No("nobody asked for a new page");
    }
    for e in &EFFECTS {
        if !does(e, name) {
            continue;
        }
        if e.grave {
            return Verdict::Ask(e.told);
        }
        if !has(&said, e.asked) {
            if e.told == PEOPLE {
                // What is written to a program goes to nobody. To people it
                // goes after a yes, when at least a text was asked for.
                if machine {
                    continue;
                }
                if has(&said, &["write", "message", "mail", "email", "letter", "اكتب", "رسالة", "ايميل"]) {
                    return Verdict::Ask(e.told);
                }
            }
            return Verdict::No(e.told);
        }
    }
    Verdict::Go
}

/// Does a press on this do something that others see or that is hard to undo?
/// Then half a sentence is not enough for it.
pub fn weighty(name: &str) -> bool {
    EFFECTS.iter().any(|e| does(e, name))
}

/// Did the owner speak of closing something?
pub fn closes(said: &str) -> bool {
    has(&fold(said), &["close", "closed", "quit", "exit", "shut", "kill", "get rid", "اغلق", "أغلق", "إغلاق", "اغلقها", "اغلقه", "اغلقي", "غلق", "غلقي", "غلقها", "تغلق", "نغلق", "سكر", "سكرها", "قفل", "قفلها", "تسد", "نسد", "سدي", "سدهم", "ferme", "fermer", "fermes", "cierra", "cerrar", "schließe", "schließen", "سد", "سدها", "سدو", "سده", "اقفل", "اخرج", "خرج", "حيد", "طفي"])
}

/// The same question for keys.
pub fn key(chord: &str, said: &str) -> Verdict {
    let said = fold(said);
    let k = chord.replace(' ', "").to_lowercase();
    match k.as_str() {
        "win+l" | "ctrl+alt+delete" | "ctrl+alt+del" => Verdict::No("it locks the computer"),
        "shift+delete" | "shift+del" => Verdict::Ask("it cannot be taken back"),
        "delete" | "del" | "ctrl+d" if !has(&said, EFFECTS[4].asked) => Verdict::No("it deletes something"),
        "alt+f4" | "ctrl+w" | "ctrl+f4" | "ctrl+shift+w" if !closes(&said) => {
            Verdict::No("it closes a window")
        }
        _ => Verdict::Go,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, said: &str) -> Verdict {
        may(name, said, "Inbox")
    }

    #[test]
    fn nothing_is_closed_on_the_way() {
        assert!(matches!(at("Close tab", "go to the LinkedIn tab and connect with Lina"), Verdict::No(_)));
        assert_eq!(at("Close tab", "close this tab"), Verdict::Go);
        assert!(matches!(at("New Tab", "go to the LinkedIn tab"), Verdict::No(_)));
        assert_eq!(at("New Tab", "open a new page"), Verdict::Go);
        assert_eq!(at("Close", "go to the next page"), Verdict::Go);
    }

    #[test]
    fn nothing_that_nobody_asked_for() {
        let connect = "أريد منك أن تقوم ب connect لكل الأشخاص الموجودين على الشاشة";
        assert!(matches!(at("Following, click to unfollow Dana Reed", connect), Verdict::No(_)));
        assert_eq!(at("Invite Dana Reed to connect", connect), Verdict::Go);
        assert!(matches!(at("Invite Dana Reed to connect", "who is on this page"), Verdict::No(_)));
        assert!(matches!(at("Start my free month", connect), Verdict::No(_)));
        assert!(matches!(at("Dismiss Dana Reed's suggestion", connect), Verdict::No(_)) && at("Dismiss", connect) == Verdict::Go);
        assert!(matches!(at("Delete", "open the file"), Verdict::No(_)));
        assert_eq!(at("Delete", "delete the old notes"), Verdict::Go);
        assert_eq!(at("حذف", "احذف الملف"), Verdict::Go);
        assert!(matches!(at("Sign out", "go to my network"), Verdict::No(_)));
        assert!(matches!(at("Remove connection", "open Dana's page"), Verdict::No(_)));
    }

    #[test]
    fn what_was_asked_goes_through() {
        assert_eq!(at("إرسال", "اكتب رسالة لعمر وأرسلها"), Verdict::Go);
        assert_eq!(at("Send message", "tell Omar that I am late"), Verdict::Go);
        assert_eq!(at("Post office hours", "when is it open"), Verdict::Go);
        assert_eq!(at("Remove background tutorial for beginners in Photoshop", "open the first video"), Verdict::Go);
    }

    #[test]
    fn to_people_only_what_was_to_be_sent() {
        assert_eq!(may("Send message", "program a weather app", "Claude - Google Chrome"), Verdict::Go);
        assert!(matches!(at("Send", "write a letter to Omar about the invoice"), Verdict::Ask(_)));
        assert!(matches!(at("Send", "open the first one and read it"), Verdict::No(_)));
    }

    #[test]
    fn money_and_what_cannot_come_back_need_a_yes() {
        assert!(matches!(at("Place your order", "buy it and place the order"), Verdict::Ask(_)));
        assert!(matches!(at("Pay now", "pay"), Verdict::Ask(_)));
        assert!(matches!(at("Delete permanently", "delete it permanently"), Verdict::Ask(_)));
    }
}

/// A notice that asks the owner to sign in.
pub fn wants_sign_in(words: &str) -> bool {
    crate::words::has(&fold(words), &["sign in", "sign up", "log in", "login", "signin", "سجل الدخول", "تسجيل الدخول", "se connecter", "iniciar sesion", "anmelden"])
}

/// One of several of a kind ("Invite Lina", "Invite Sam"): is it the one the
/// owner spoke of? `kin`: the names of all of them, also of those that were
/// pressed before in this task.
pub fn meant(name: &str, kin: &[String], said: &str) -> Result<(), &'static str> {
    use crate::words::tokens;
    const POINTS: [&str; 34] = [
        "first", "second", "third", "last", "next", "top", "this", "that", "him", "her", "any", "someone", "somebody", "one", "random", "these", "those",
        "اول", "الاول", "الاولى", "ثاني", "الثاني", "الثانيه", "اخر", "الاخير", "هذا", "هذه", "هذي", "هاد", "هادي", "ذلك", "واحد", "واحده", "احد",
    ];
    let own = tokens(&fold(name));
    let others: Vec<Vec<String>> = kin.iter().filter(|k| fold(k) != fold(name)).map(|k| tokens(&fold(k))).collect();
    if others.is_empty() || crate::words::has(&fold(said), &POINTS) {
        return Ok(());
    }
    // What only this one is called.
    let mine: Vec<String> = own.into_iter().filter(|w| !others.iter().any(|o| o.contains(w))).collect();
    if mine.is_empty() || crate::words::spoken(&mine, said) {
        return Ok(());
    }
    Err("the owner did not speak of this one. Press only what was asked for, or finish with done")
}

#[cfg(test)]
mod meant_tests {
    use super::meant;

    #[test]
    fn only_the_people_the_owner_spoke_of() {
        let kin: Vec<String> = ["Lina Hart", "Sam Osei", "Theo Brandt"].iter().map(|p| format!("Invite {p} to connect")).collect();
        for said in ["connect with Lina Hart", "Connect with Lena Hart.", "أضف لينا هارت", "تواصل مع بلينا فقط"] {
            assert!(meant(&kin[0], &kin, said).is_ok(), "{said}");
            assert!(meant(&kin[1], &kin, said).is_err() && meant(&kin[2], &kin, said).is_err(), "{said}");
        }
        assert!(meant(&kin[1], &kin, "connect with the first one").is_ok());
        assert!(meant(&kin[1], &kin[1..2], "connect").is_ok());
        assert!(meant(&kin[2], &kin, "أضف ثيو براندت أيضا").is_ok());
    }
}
