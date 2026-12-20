//! Which installed app an `open "Name"` means. Only what Windows lists as an
//! app (the Start menu's own list), a few user folders and web addresses can
//! be opened: never a path, a script or a command line.

/// What the user or the model calls an app, and the name Windows lists.
/// Short names and the Arabic names of what comes with Windows.
const ALIASES: &[(&str, &str)] = &[
    ("chrome", "google chrome"),
    ("كروم", "google chrome"),
    ("جوجل كروم", "google chrome"),
    ("edge", "microsoft edge"),
    ("ايدج", "microsoft edge"),
    ("فايرفوكس", "firefox"),
    ("vscode", "visual studio code"),
    ("vs code", "visual studio code"),
    ("calc", "calculator"),
    ("explorer", "file explorer"),
    ("files", "file explorer"),
    ("windows settings", "settings"),
    ("cmd", "command prompt"),
    ("terminal", "windows terminal"),
    ("google", "google chrome"),
    ("browser", "google chrome"),
    ("the browser", "google chrome"),
    ("teams", "microsoft teams"),
    ("store", "microsoft store"),
    ("the store", "microsoft store"),
    ("my computer", "file explorer"),
    ("this pc", "file explorer"),
    ("المفكرة", "notepad"),
    ("مفكرة", "notepad"),
    ("الملاحظات", "notepad"),
    ("النوت", "notepad"),
    ("notes", "notepad"),
    ("note", "notepad"),
    ("الحاسبة", "calculator"),
    ("الآلة الحاسبة", "calculator"),
    ("الإعدادات", "settings"),
    ("الاعدادات", "settings"),
    ("الرسام", "paint"),
    ("مستكشف الملفات", "file explorer"),
    ("الملفات", "file explorer"),
    ("الصور", "photos"),
    ("التقويم", "calendar"),
    ("البريد", "outlook"),
    ("وورد", "word"),
    ("اكسل", "excel"),
    ("إكسل", "excel"),
    ("بوربوينت", "powerpoint"),
    ("واتساب", "whatsapp"),
    ("تيليجرام", "telegram"),
    ("سبوتيفاي", "spotify"),
];

/// The user's own folders, as `shell:` names that Explorer opens.
const FOLDERS: &[(&str, &str)] = &[
    ("downloads", "shell:Downloads"),
    ("documents", "shell:Personal"),
    ("my documents", "shell:Personal"),
    ("desktop", "shell:Desktop"),
    ("pictures", "shell:My Pictures"),
    ("music", "shell:My Music"),
    ("videos", "shell:My Video"),
    ("recycle bin", "shell:RecycleBinFolder"),
    ("التنزيلات", "shell:Downloads"),
    ("المستندات", "shell:Personal"),
    ("سطح المكتب", "shell:Desktop"),
    ("سلة المحذوفات", "shell:RecycleBinFolder"),
];

fn plain(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    name.split(|c: char| c.is_whitespace() || c == '_')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn folder(name: &str) -> Option<&'static str> {
    let name = plain(name);
    let name = name.strip_suffix(" folder").unwrap_or(&name);
    FOLDERS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// A web page or a mail draft. `kind` is `observed.open`.
pub fn link(name: &str) -> Option<&'static str> {
    let low = name.trim().to_ascii_lowercase();
    let clean = !low
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>'));
    if !clean {
        None
    } else if low.len() > 8 && (low.starts_with("https://") || low.starts_with("http://")) {
        Some("url")
    } else if low.len() > 7 && low.starts_with("mailto:") {
        Some("draft")
    } else {
        None
    }
}

/// What `open "close window NAME"` asks of an open window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    Close,
    Minimize,
    Maximize,
    Restore,
}

/// The window words of the capability `windows.control`: what to do, and the
/// app's name as it was said (None: the window in front).
pub fn arrange(name: &str) -> Option<(Arrange, Option<String>)> {
    let name = name.trim();
    let mut words = name.splitn(3, ' ');
    let what = match words.next()?.to_ascii_lowercase().as_str() {
        "close" => Arrange::Close,
        "minimize" => Arrange::Minimize,
        "maximize" => Arrange::Maximize,
        "restore" => Arrange::Restore,
        _ => return None,
    };
    if !words.next()?.eq_ignore_ascii_case("window") {
        return None;
    }
    let of = words.next().map(str::trim).filter(|n| !n.is_empty());
    Some((what, of.map(String::from)))
}

/// `open "volume 30"`: the sound's level in percent.
pub fn volume(name: &str) -> Option<u32> {
    let low = name.trim().to_ascii_lowercase();
    let n = low.strip_prefix("volume ")?.trim().trim_end_matches('%').trim();
    n.parse().ok().filter(|n| *n <= 100)
}

/// `open "new window Chrome"`: another window of an app that may be open.
pub fn another(name: &str) -> Option<&str> {
    let name = name.trim();
    let head = name.get(..11)?;
    head.eq_ignore_ascii_case("new window ").then(|| name[11..].trim())
}

/// Programs whose file name is not what people call them.
const PROGRAMS: &[(&str, &str)] = &[
    ("chrome", "google chrome"),
    ("msedge", "microsoft edge"),
    ("winword", "word"),
    ("powerpnt", "powerpoint"),
    ("code", "visual studio code"),
    ("olk", "outlook"),
    ("ms-teams", "microsoft teams"),
    ("windowsterminal", "windows terminal"),
    ("explorer", "file explorer"),
];
const BROWSERS: [&str; 7] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"];

pub fn is_browser(exe: &str) -> bool {
    BROWSERS.contains(&plain(exe).as_str())
}

/// The browser in a list of windows, topmost first: where a link belongs.
pub fn browser(windows: &[Open]) -> Option<usize> {
    windows.iter().position(|w| is_browser(&w.exe))
}

/// The index of the window that belongs to the app `name`, by the program's
/// own name only: a page about Word is not Word.
pub fn window_of(name: &str, windows: &[Open]) -> Option<usize> {
    let asked = plain(name);
    if matches!(
        asked.as_str(),
        "browser" | "the browser" | "my browser" | "web browser" | "internet"
    ) {
        return browser(windows);
    }
    let asked = ALIASES
        .iter()
        .find(|(a, _)| *a == asked)
        .map_or(asked.as_str(), |(_, n)| n);
    let score = |w: &Open| {
        let exe = plain(&w.exe);
        let called = PROGRAMS
            .iter()
            .find(|(e, _)| *e == exe)
            .map_or(exe.as_str(), |(_, n)| n);
        // Store apps all run in one host, which says nothing about them.
        let by_title = || rank(asked, &plain(app_of(&w.title))).filter(|r| *r == 0 && !is_browser(&exe));
        rank(asked, called).or_else(by_title)
    };
    (windows.iter().enumerate())
        .filter_map(|(i, w)| Some((score(w)?, i)))
        .min()
        .map(|(_, i)| i)
}

/// How an open window is named to the brain.
pub fn shown(w: &Open) -> String {
    let exe = plain(&w.exe);
    let called = PROGRAMS
        .iter()
        .find(|(e, _)| *e == exe)
        .map_or(w.exe.trim_end_matches(".exe"), |(_, n)| n);
    let title: String = w.title.chars().filter(|c| !c.is_control()).take(70).collect();
    if called.eq_ignore_ascii_case("applicationframehost") || w.title.to_lowercase().contains(&called.to_lowercase()) {
        title
    } else {
        format!("{title} - {called}")
    }
}

/// An open window: its program's file name without `.exe`, and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub exe: String,
    pub title: String,
}

/// The app's part of a title: `Report - Word` is Word's.
fn app_of(title: &str) -> &str {
    [" - ", " \u{2013} ", " \u{2014} "]
        .iter()
        .filter_map(|dash| title.rsplit_once(dash))
        .map(|(_, app)| app)
        .min_by_key(|app| app.len())
        .unwrap_or(title)
}

/// The index in `windows` (topmost first) that `name` means, if any: an app
/// by its own name, else the title of what is open in it.
pub fn best_window(name: &str, windows: &[Open]) -> Option<usize> {
    let asked = plain(name);
    if asked.chars().count() < 2 {
        return None;
    }
    let alias = ALIASES.iter().find(|(a, _)| *a == asked).map(|(_, n)| n.to_string());
    let score = |asked: &str, w: &Open| {
        let app = rank(asked, &plain(app_of(&w.title)));
        let exe = rank(asked, &plain(&w.exe)).map(|r| r + 1);
        let title = plain(&w.title);
        let within = asked.chars().count() >= 4
            && asked
                .split(' ')
                .all(|a| title.split(|c: char| !c.is_alphanumeric()).any(|t| t == a));
        app.into_iter().chain(exe).chain(within.then_some(90)).min()
    };
    [alias, Some(asked)].into_iter().flatten().find_map(|asked| {
        (windows.iter().enumerate())
            .filter_map(|(i, w)| Some((score(&asked, w)?, i)))
            .min()
            .map(|(_, i)| i)
    })
}

/// How well `app` answers to `asked`; None: not at all. Smaller is better.
fn rank(asked: &str, app: &str) -> Option<u32> {
    if app.starts_with("uninstall") || app.contains(" uninstall") {
        return None; // a listed uninstaller is never what "open X" means
    }
    if app == asked {
        return Some(0);
    }
    let asked_words: Vec<&str> = asked.split(' ').collect();
    let words: Vec<&str> = app
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let longer = words.len().abs_diff(asked_words.len()) as u32;
    if asked.chars().count() < 3 {
        return None; // one or two letters name nothing
    }
    if app.starts_with(asked) && asked_words.iter().all(|a| words.contains(a)) {
        return Some(10 + longer);
    }
    if asked_words.iter().all(|a| words.contains(a)) {
        return Some(30 + longer);
    }
    if asked.len() >= 4 && app.replace(' ', "").starts_with(&asked.replace(' ', "")) {
        return Some(50 + longer);
    }
    None
}

/// The index in `apps` (display names) that `name` means, if any.
pub fn best(name: &str, apps: &[String]) -> Option<usize> {
    let asked = plain(name);
    if asked.is_empty() {
        return None;
    }
    if let Some(i) = apps.iter().position(|app| rank(&asked, &plain(app)) == Some(0)) {
        return Some(i);
    }
    // What people call it comes before a partly matching name: "notes" is
    // Notepad, not "Git Release Notes".
    let alias = ALIASES.iter().find(|(a, _)| *a == asked).map(|(_, n)| n.to_string());
    [alias, Some(asked)].into_iter().flatten().find_map(|asked| {
        apps.iter()
            .enumerate()
            .filter_map(|(i, app)| Some((rank(&asked, &plain(app))?, app.chars().count(), i)))
            .min()
            .map(|(_, _, i)| i)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<String> {
        [
            "Uninstall Notepad++",
            "Notepad++",
            "Notepad",
            "Google Chrome",
            "Visual Studio Code",
            "Visual Studio 2026",
            "File Explorer",
            "Microsoft Edge",
            "Word",
            "WordPad",
            "Settings",
            "Git Release Notes",
        ]
        .map(String::from)
        .to_vec()
    }

    fn opened(name: &str) -> Option<String> {
        let apps = apps();
        best(name, &apps).map(|i| apps[i].clone())
    }

    #[test]
    fn names_people_say_find_the_app() {
        for (said, app) in [
            ("notepad", "Notepad"),
            ("Notepad.exe", "Notepad"),
            ("المفكرة", "Notepad"),
            ("chrome", "Google Chrome"),
            ("Chrome", "Google Chrome"),
            ("كروم", "Google Chrome"),
            ("Notes", "Notepad"),
            ("VS Code", "Visual Studio Code"),
            ("edge", "Microsoft Edge"),
            ("word", "Word"),
            ("file explorer", "File Explorer"),
            ("الإعدادات", "Settings"),
            ("visual studio", "Visual Studio Code"),
        ] {
            assert_eq!(opened(said).as_deref(), Some(app), "{said}");
        }
    }

    #[test]
    fn it_never_guesses_or_opens_an_uninstaller() {
        assert_eq!(opened("photoshop"), None);
        assert_eq!(opened("no"), None);
        assert_eq!(opened(""), None);
        assert_eq!(opened("uninstall notepad++"), None);
        assert_eq!(opened(r"C:\Windows\System32\cmd.exe"), None, "a path is not a name");
    }

    #[test]
    fn open_windows_are_found_by_app_then_by_title() {
        let open = |exe: &str, title: &str| Open {
            exe: exe.into(),
            title: title.into(),
        };
        let windows = [
            open("chrome", "How to use Word - Google Chrome"),
            open("WINWORD", "Report - Word"),
            open("Notepad", "notes.txt - Notepad"),
            open("Code", "main.rs - skyrush - Visual Studio Code"),
            open("ApplicationFrameHost", "Settings"),
            open("explorer", "Downloads - File Explorer"),
        ];
        for (said, i) in [
            ("chrome", 0),
            ("the browser", 0),
            ("word", 1),
            ("notepad", 2),
            ("VS Code", 3),
            ("settings", 4),
            ("explorer", 5),
            ("downloads", 5),
            ("report", 1),
        ] {
            assert_eq!(best_window(said, &windows), Some(i), "{said}");
        }
        assert_eq!(best_window("excel", &windows), None);
        assert_eq!(best_window("a", &windows), None);
    }

    #[test]
    fn an_open_app_is_found_and_a_page_about_it_is_not() {
        let open = |exe: &str, title: &str| Open {
            exe: exe.into(),
            title: title.into(),
        };
        let windows = [
            open("chrome.exe", "How to use Word - Google Chrome"),
            open("chrome.exe", "Inbox - Gmail - Google Chrome - Person 1"),
            open("ApplicationFrameHost.exe", "Settings"),
            open("Notepad.exe", "notes - Notepad"),
        ];
        assert_eq!(window_of("Google Chrome", &windows), Some(0));
        assert_eq!(window_of("chrome", &windows[1..]), Some(0));
        assert_eq!(window_of("browser", &windows), Some(0));
        assert_eq!(window_of("Settings", &windows), Some(2));
        assert_eq!(window_of("Notepad", &windows), Some(3));
        assert_eq!(window_of("Word", &windows), None);
        assert_eq!(window_of("Notepad++", &windows), None);
        assert_eq!(shown(&windows[0]), "How to use Word - Google Chrome");
        assert_eq!(shown(&open("olk.exe", "Mail")), "Mail - outlook");
    }

    #[test]
    fn sound_and_new_windows_are_words_of_their_own() {
        assert_eq!(volume("volume 30"), Some(30));
        assert_eq!(volume("Volume 5%"), Some(5));
        assert_eq!(volume("volume 130"), None);
        assert_eq!(volume("volume mixer"), None);
        assert_eq!(another("new window Google Chrome"), Some("Google Chrome"));
        assert_eq!(another("Notepad"), None);
        assert_eq!(another("المفكرة المفكرة"), None);
    }

    #[test]
    fn window_words_are_not_app_names() {
        assert_eq!(arrange("close window"), Some((Arrange::Close, None)));
        let word = Some("Microsoft Word".to_string());
        assert_eq!(
            arrange("Minimize window Microsoft Word"),
            Some((Arrange::Minimize, word))
        );
        assert_eq!(arrange("close notepad"), None);
        assert_eq!(arrange("Window Close Tool"), None);
    }

    #[test]
    fn links_and_folders_are_the_only_other_targets() {
        assert_eq!(link("https://example.com/a?b=c"), Some("url"));
        assert_eq!(link("mailto:a@example.com"), Some("draft"));
        for bad in [
            "file:///c:/x.bat",
            "ms-settings:privacy",
            "javascript:1",
            "https://",
            "https://a b",
            "example",
        ] {
            assert_eq!(link(bad), None, "{bad}");
        }
        assert_eq!(folder("Downloads folder"), Some("shell:Downloads"));
        assert_eq!(folder("التنزيلات"), Some("shell:Downloads"));
        assert_eq!(folder("system32"), None);
    }
}
