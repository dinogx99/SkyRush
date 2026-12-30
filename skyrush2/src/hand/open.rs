//! Opening by name: a tab or window that is there already, a program, a
//! folder, a website. What is open is never opened twice.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

use crate::mind::plan::Deed;
use crate::words::{fold, tokens};
use crate::world::{Mark, World};

#[derive(Debug, Clone, PartialEq)]
pub enum Door {
    /// A tab of the window in front.
    Tab(Mark),
    /// A window that is open.
    Window(isize),
    /// A tab in a browser window behind.
    TabIn(isize, Mark),
    /// Something for Windows to open, and its name.
    Start(String, String),
}

/// Starts what is not open yet. In tests nothing real is started.
pub trait Opener: Send {
    fn start(&mut self, what: &str) -> Result<(), String>;
    /// Bring an open window to the front.
    fn bring(&mut self, window: isize) -> bool;
    /// Installed programs: name and what starts it.
    fn programs(&mut self) -> &[(String, String)];
    fn window(&mut self, h: isize, deed: Deed) -> Result<(), String> {
        crate::eye::windows::deed(h, deed)
    }
    /// Did the window do it?
    fn gone(&self, h: isize, deed: Deed) -> bool {
        crate::eye::windows::gone(h, deed)
    }
}

const SITES: [(&str, &str); 34] = [
    ("youtube", "youtube.com"), ("يوتيوب", "youtube.com"), ("google", "google.com"), ("جوجل", "google.com"), ("غوغل", "google.com"),
    ("gmail", "mail.google.com"), ("جيميل", "mail.google.com"), ("linkedin", "linkedin.com"), ("لينكدإن", "linkedin.com"), ("لينكد ان", "linkedin.com"),
    ("facebook", "facebook.com"), ("فيسبوك", "facebook.com"), ("instagram", "instagram.com"), ("انستغرام", "instagram.com"),
    ("twitter", "x.com"), ("x", "x.com"), ("تويتر", "x.com"), ("reddit", "reddit.com"), ("github", "github.com"), ("wikipedia", "wikipedia.org"), ("ويكيبيديا", "ar.wikipedia.org"),
    ("amazon", "amazon.com"), ("امازون", "amazon.com"), ("netflix", "netflix.com"), ("claude", "claude.ai"), ("كلود", "claude.ai"), ("chatgpt", "chatgpt.com"),
    ("google maps", "maps.google.com"), ("google drive", "drive.google.com"), ("google docs", "docs.google.com"), ("whatsapp web", "web.whatsapp.com"), ("tiktok", "tiktok.com"), ("تيك توك", "tiktok.com"), ("figma", "figma.com"),
];

/// People's words for programs, and the names those have.
const CALLED: [(&str, &str); 24] = [
    ("chrome", "google chrome"), ("كروم", "google chrome"), ("جوجل كروم", "google chrome"), ("edge", "microsoft edge"), ("word", "word"), ("وورد", "word"), ("excel", "excel"), ("اكسل", "excel"),
    ("vscode", "visual studio code"), ("vs code", "visual studio code"), ("calculator", "calculator"), ("الحاسبة", "calculator"), ("الآلة الحاسبة", "calculator"),
    ("notepad", "notepad"), ("المفكرة", "notepad"), ("paint", "paint"), ("الرسام", "paint"), ("ديسكورد", "discord"), ("سلاك", "slack"), ("واتساب", "whatsapp"), ("تيليغرام", "telegram desktop"),
    ("explorer", "file explorer"), ("terminal", "terminal"), ("سبوتيفاي", "spotify"),
];

pub(super) const PLACES: [(&str, &str); 24] = [
    ("downloads", "Downloads"), ("download", "Downloads"), ("التنزيلات", "Downloads"), ("التحميلات", "Downloads"), ("documents", "Documents"), ("المستندات", "Documents"), ("الوثائق", "Documents"),
    ("desktop", "Desktop"), ("سطح المكتب", "Desktop"), ("pictures", "Pictures"), ("photos folder", "Pictures"), ("الصور", "Pictures"), ("music", "Music"), ("الموسيقى", "Music"), ("videos", "Videos"), ("الفيديوهات", "Videos"),
    ("this pc", "shell:MyComputerFolder"), ("my computer", "shell:MyComputerFolder"), ("الكمبيوتر", "shell:MyComputerFolder"), ("recycle bin", "shell:RecycleBinFolder"), ("سلة المحذوفات", "shell:RecycleBinFolder"),
    ("settings", "ms-settings:"), ("windows settings", "ms-settings:"), ("الإعدادات", "ms-settings:"),
];

/// Files that show something and do nothing by themselves.
const SHOWN: [&str; 27] = [
    "pdf", "txt", "md", "doc", "docx", "xls", "xlsx", "csv", "ppt", "pptx", "odt", "rtf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "mp3", "wav", "m4a", "mp4", "mkv", "mov", "avi", "epub",
];

/// "chrome browser", "تطبيق سلاك", "the downloads folder" without the kind.
pub(super) fn plain(said: &str) -> String {
    const KIND: [&str; 22] = ["the", "app", "application", "program", "browser", "folder", "website", "site", "page", "tab", "window", "my", "file", "تطبيق", "برنامج", "مجلد", "موقع", "صفحه", "متصفح", "ملف", "نافذه", "تبويب"];
    let mut t = tokens(&fold(said));
    // "The Long read tab on LinkedIn": what follows says only where it is.
    if let Some(i) = t.windows(2).position(|w| ["tab", "page", "window"].contains(&w[0].as_str()) && ["on", "in", "of", "from"].contains(&w[1].as_str()))
        && t[..i].iter().any(|w| !KIND.contains(&w.as_str()))
    {
        t.truncate(i);
    }
    let kept: Vec<String> = t.iter().filter(|w| !KIND.contains(&w.as_str())).cloned().collect();
    if kept.is_empty() { t.join(" ") } else { kept.join(" ") }
}

/// How well a title is what was said: 0 best. A title that merely has the
/// word somewhere in a long sentence is not it.
pub(super) fn fits(said: &str, title: &str) -> Option<u8> {
    let (s, t) = (fold(said), fold(title));
    if s.is_empty() || t.is_empty() {
        return None;
    }
    if s == t {
        return Some(0);
    }
    let (sw, tw) = (tokens(&s), tokens(&t));
    if tw.starts_with(&sw) || tw.ends_with(&sw) {
        return Some(1);
    }
    // A title that was cut, or has a count before it: "(3) Grow | LinkedIn".
    if sw.len() >= 2 && tw.windows(sw.len()).any(|w| w == sw) {
        return Some(2);
    }
    if tw.len() >= 2 && sw.windows(tw.len()).any(|w| w == tw) {
        return Some(3);
    }
    None
}

/// "Google dot com", "جوجل دوت كوم" as it is written.
fn spelled(said: &str) -> String {
    const DOT: [&str; 4] = ["dot", "دوت", "نقطة", "point"];
    const ENDS: [(&str, &str); 6] = [("كوم", "com"), ("كم", "com"), ("نت", "net"), ("اورج", "org"), ("أورج", "org"), ("ما", "ma")];
    let words: Vec<&str> = said.trim().trim_end_matches(['.', '!', '?']).split_whitespace().collect();
    let Some(at) = words.iter().rposition(|w| DOT.contains(&w.to_lowercase().as_str())).filter(|at| *at > 0 && at + 2 == words.len()) else { return said.into() };
    let end = ENDS.iter().find(|e| e.0 == words[at + 1]).map_or(words[at + 1].to_lowercase(), |e| e.1.into());
    let name = plain(&words[..at].join(" "));
    // A known site keeps its own address: "يوتيوب دوت كوم".
    match site(&name).filter(|s| s.ends_with(&end)) {
        Some(s) => s.into(),
        None => format!("{}.{end}", name.replace(' ', "")),
    }
}

/// The address of a site everybody knows by its name.
pub fn site(name: &str) -> Option<&'static str> {
    let name = plain(name);
    let name = name.strip_suffix(" com").unwrap_or(&name);
    SITES.iter().find(|(n, _)| fold(n) == name).map(|x| x.1)
}

/// Is the page in front one of this site? By its address, or by its title.
pub fn on(name: &str, w: &World) -> bool {
    let here = w.address();
    let host = here.split(['/', '?', '#']).next().unwrap_or("").trim_start_matches("www.").trim_start_matches("m.");
    let want = address(name).map(|a| a.trim_start_matches("https://").trim_start_matches("www.").split('/').next().unwrap_or("").to_string()).or_else(|| site(name).map(String::from));
    match want {
        Some(s) if !host.is_empty() => host == s || host.ends_with(&format!(".{s}")) || (s.starts_with("ar.") && host.ends_with(&s[3..])),
        _ => {
            let n = plain(name);
            // The name before the end of the address: "shop.example.com".
            let own = host.rsplit('.').nth(1).is_some_and(|h| h == n.replace(' ', ""));
            own || fits(&n, page(&w.window.title, &w.window.app)).is_some_and(|r| r <= 1)
        }
    }
}

/// The title of a page without the name of the browser behind it.
fn page<'a>(title: &'a str, app: &str) -> &'a str {
    title.strip_suffix(app).map_or(title, |t| t.trim_end_matches([' ', '-', '—', '\u{200e}']))
}

/// The program that is meant by a name, as it calls itself.
pub fn called(name: &str) -> String {
    let n = plain(name);
    CALLED.iter().find(|(c, _)| fold(c) == n).map_or(n, |c| fold(c.1))
}

/// An address that was written or said: "claude.ai", "https://…".
pub fn address(said: &str) -> Option<String> {
    let said = spelled(said);
    let s = said.trim().trim_end_matches(['.', '/']);
    if s.contains(char::is_whitespace) || s.contains('\\') {
        return None;
    }
    let bare = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://"));
    let host = bare.unwrap_or(s).split(['/', '?', '#', ':']).next()?;
    let (name, end) = host.rsplit_once('.')?;
    let local = host == "localhost" || host == "127.0.0.1";
    let good = |c: char| c.is_alphanumeric() || c == '-' || c == '.';
    let site = end.len() >= 2 && end.chars().all(|c| c.is_ascii_alphabetic()) && !SHOWN.contains(&end.to_lowercase().as_str()) && !["exe", "bat", "cmd", "msi", "lnk", "zip", "js", "ps1"].contains(&end);
    let ok = host.chars().all(good) && !name.is_empty() && (site || local);
    // Only web pages: no "file:", no program behind a made-up beginning.
    (ok && !s.contains("://") || ok && bare.is_some()).then(|| if bare.is_some() { s.to_string() } else { format!("https://{s}") })
}

/// The window or the page of a browser that is meant by a name.
#[derive(Debug, Clone, PartialEq)]
pub enum Which {
    Window(isize),
    Tab(isize, Mark),
}

/// "This one", "the window": the one in front.
fn this(name: &str) -> bool {
    let t = tokens(&fold(name));
    t.iter().all(|w| ["it", "this", "that", "the", "window", "one", "current", "app", "program", "page", "tab", "desktop", "هذه", "هذا", "هاد", "هادي", "النافذه", "البرنامج", "الصفحه", "نافذه"].contains(&w.as_str()))
}

pub fn which(name: &str, w: &World, tabs: &[(isize, Mark)]) -> Option<Which> {
    if this(name) {
        return Some(Which::Window(w.window.handle));
    }
    let short = plain(name);
    for rank in 0..=2 {
        let good = |t: &str| [name, short.as_str()].iter().any(|s| fits(s, t).is_some_and(|r| r <= rank));
        let app = |o: &&crate::world::Window| if site(name).is_some() { false } else { good(&o.app) || called(name) == fold(&o.app) };
        if let Some(o) = std::iter::once(&w.window).chain(&w.others).find(|o| good(page(&o.title, &o.app)) || app(o)) {
            return Some(Which::Window(o.handle));
        }
        if let Some(t) = w.things.iter().find(|t| t.role == crate::world::Role::Tab && good(&t.name)) {
            return Some(Which::Tab(w.window.handle, Mark::of(t, w)));
        }
        if let Some((h, m)) = tabs.iter().find(|(_, m)| good(&m.name)) {
            return Some(Which::Tab(*h, m.clone()));
        }
    }
    None
}

/// Is the program itself meant by this name, and not one page in it?
pub fn whole(name: &str, h: isize, w: &World) -> bool {
    let app = std::iter::once(&w.window).chain(&w.others).find(|o| o.handle == h).map(|o| o.app.clone()).unwrap_or_default();
    let t = tokens(&fold(name));
    // "Google" is a page; only "Google Chrome" is the program.
    let program = called(name) == fold(&app) || (site(name).is_none() && [name, plain(name).as_str()].iter().any(|s| fits(s, &app).is_some_and(|r| r <= 2)));
    program || t.iter().any(|x| ["window", "browser", "المتصفح", "النافذه", "نافذه"].contains(&x.as_str()))
}

/// Where a name leads. `tabs`: of the browser windows behind.
pub fn door(said: &str, w: &World, tabs: &[(isize, Mark)], opener: &mut dyn Opener, home: &Path) -> Option<Door> {
    if let Some(a) = address(said) {
        return Some(Door::Start(a, said.trim().into()));
    }
    let site_too = site(said).is_some();
    let name = plain(said);
    let own: Vec<Mark> = w.things.iter().filter(|t| t.role == crate::world::Role::Tab).map(|t| Mark::of(t, w)).collect();
    // What is open, best first: in front, then behind. The whole title counts
    // more than a part of it.
    for rank in 0..=2 {
        for s in [said, name.as_str()] {
            let good = |title: &str| fits(s, title).is_some_and(|r| r <= rank);
            if let Some(m) = own.iter().find(|m| good(&m.name)) {
                return Some(Door::Tab(m.clone()));
            }
            if let Some(o) = w.others.iter().find(|o| good(page(&o.title, &o.app)) || (rank == 0 && !site_too && good(&o.app))) {
                return Some(Door::Window(o.handle));
            }
            if let Some((h, m)) = tabs.iter().find(|(_, m)| good(&m.name)) {
                return Some(Door::TabIn(*h, m.clone()));
            }
        }
    }
    if Path::new(said.trim()).is_absolute() {
        let p = PathBuf::from(said.trim());
        return may_show(&p).then(|| Door::Start(p.display().to_string(), said.trim().into()));
    }
    if let Some((_, to)) = PLACES.iter().find(|(n, _)| fold(n) == name) {
        let to = if to.contains(':') { to.to_string() } else { place(home, to).display().to_string() };
        return Some(Door::Start(to, name));
    }
    let called = CALLED.iter().find(|(n, _)| fold(n) == name).map(|x| x.1).unwrap_or(&name);
    if let Some(o) = w.others.iter().find(|o| !site_too && fits(called, &o.app).is_some_and(|r| r <= 1)) {
        return Some(Door::Window(o.handle));
    }
    let site = SITES.iter().find(|(n, _)| fold(n) == name);
    let programs = opener.programs();
    let best = |most: u8| {
        let mut all: Vec<_> = programs.iter().filter_map(|p| Some((fits(called, &p.0).filter(|r| *r <= most)?, p.0.len(), p))).collect();
        all.sort_by_key(|x| (x.0, x.1));
        all.first().map(|x| x.2.clone())
    };
    if let Some((n, p)) = best(0) {
        return Some(Door::Start(p, n));
    }
    if let Some((n, to)) = site {
        return Some(Door::Start(format!("https://{to}"), n.to_string()));
    }
    if let Some((n, p)) = best(1) {
        return Some(Door::Start(p, n));
    }
    file(said, &name, home).map(|p| Door::Start(p.display().to_string(), p.file_name().unwrap_or_default().to_string_lossy().into_owned()))
}

pub(super) fn place(home: &Path, name: &str) -> PathBuf {
    let cloud = home.join("OneDrive").join(name);
    let own = home.join(name);
    if own.is_dir() || !cloud.is_dir() { own } else { cloud }
}

/// A folder, or a file that shows something. Never a program: a name on the
/// screen or in a download could be anybody's.
fn may_show(p: &Path) -> bool {
    p.is_dir() || (p.is_file() && p.extension().is_some_and(|e| SHOWN.contains(&e.to_string_lossy().to_lowercase().as_str())))
}

/// A file or folder with this name on the desktop, in the documents or
/// downloads: the newest one of those that fit best.
fn file(said: &str, name: &str, home: &Path) -> Option<PathBuf> {
    super::files::newest(said, home).filter(|p| may_show(p)).or_else(|| super::files::named(name, home, &may_show).into_iter().next())
}

/// Windows itself.
#[derive(Default)]
pub struct Shell {
    programs: Vec<(String, String)>,
}

impl Opener for Shell {
    fn bring(&mut self, window: isize) -> bool {
        crate::eye::windows::bring(window)
    }

    fn start(&mut self, what: &str) -> Result<(), String> {
        let what = HSTRING::from(what);
        // SAFETY: strings that end; the thread of the shell call has COM.
        let r = std::thread::spawn(move || unsafe {
            let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = ShellExecuteW(None, w!("open"), &what, None, None, SW_SHOWNORMAL).0 as usize;
            if begun {
                CoUninitialize();
            }
            r
        });
        match r.join() {
            Ok(n) if n > 32 => Ok(()),
            Ok(n) => Err(format!("Windows could not open it ({n})")),
            Err(_) => Err("Windows could not open it".into()),
        }
    }

    fn programs(&mut self) -> &[(String, String)] {
        if self.programs.is_empty() {
            self.programs = std::thread::spawn(|| installed().unwrap_or_default()).join().unwrap_or_default();
        }
        &self.programs
    }
}

/// Everything in the Start menu.
fn installed() -> windows::core::Result<Vec<(String, String)>> {
    // SAFETY: the shell's own list; every string it gives is copied and freed.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut one = [None];
            if all.Next(&mut one, None).is_err() {
                break;
            }
            let [Some(item)] = one else { break };
            let text = |kind| {
                item.GetDisplayName(kind).map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0.cast()));
                    s
                })
            };
            if let (Ok(name), Ok(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) {
                let f = fold(&name);
                if !f.contains("uninstall") && !f.starts_with("remove ") {
                    out.push((name, format!("shell:AppsFolder\\{id}")));
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Rect, Role, Thing, Window};

    struct Fake(Vec<(String, String)>);
    impl Opener for Fake {
        fn bring(&mut self, _: isize) -> bool {
            true
        }
        fn start(&mut self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn programs(&mut self) -> &[(String, String)] {
            &self.0
        }
    }

    #[test]
    fn a_window_is_found_by_its_page_or_its_program() {
        let win = |handle, title: &str, app: &str| Window { handle, title: title.into(), app: app.into(), ..Default::default() };
        let mut w = World { window: win(1, "ChatGPT - Google Chrome", "Google Chrome"), others: vec![win(2, "notes.txt - Notepad", "Notepad")], ..Default::default() };
        w.things = vec![Thing::new(Role::Tab, "Grow | LinkedIn", Rect::default())];
        assert_eq!(which("ChatGPT", &w, &[]), Some(Which::Window(1)));
        assert_eq!(which("this window", &w, &[]), Some(Which::Window(1)));
        assert_eq!(which("Notepad", &w, &[]), Some(Which::Window(2)));
        assert!(matches!(which("LinkedIn", &w, &[]), Some(Which::Tab(1, _))));
        assert_eq!(which("Spotify", &w, &[]), None);
        assert!(whole("Chrome", 1, &w) && !whole("ChatGPT", 1, &w));
        assert!(!whole("Google", 1, &w), "\"close Google\" closes a page, not the browser");
        assert_eq!(which("Google", &w, &[]), None);
    }

    fn go(said: &str) -> Option<Door> {
        let mut w = World::default();
        w.things = vec![Thing::new(Role::Tab, "Grow | LinkedIn", Rect::default()), Thing::new(Role::Tab, "Claude", Rect::default())];
        w.others = vec![Window { handle: 5, title: "notes.txt - Notepad".into(), app: "Notepad".into(), ..Default::default() }];
        let m = Mark { id: 3, role: Role::Tab, name: "Weather app - Claude".into(), at: Rect::default(), dialog: "".into(), window: 9 };
        let apps = ["Google Chrome", "Chromium", "Slack", "Word", "WordPad", "Calculator", "Discord"];
        let mut f = Fake(apps.iter().map(|n| (n.to_string(), format!("app:{n}"))).collect());
        door(said, &w, &[(9, m)], &mut f, Path::new("Z:/nobody"))
    }

    #[test]
    fn a_name_without_what_is_around_it() {
        assert_eq!(plain("the Long read tab on LinkedIn"), "long read");
        assert_eq!(plain("the page of Mina"), "of mina");
        assert_eq!(plain("Slack app"), "slack");
    }

    #[test]
    fn what_is_open_is_not_opened_again() {
        assert!(matches!(go("Grow | LinkedIn"), Some(Door::Tab(m)) if m.name == "Grow | LinkedIn"));
        assert!(matches!(go("Claude"), Some(Door::Tab(m)) if m.name == "Claude"));
        assert!(matches!(go("the LinkedIn tab"), Some(Door::Tab(_))));
        assert!(matches!(go("weather app"), Some(Door::TabIn(9, _))));
        assert_eq!(go("notepad"), Some(Door::Window(5)));
        assert_eq!(go("المفكرة"), Some(Door::Window(5)));
    }

    #[test]
    fn programs_sites_and_folders() {
        let start = |s: &str| match go(s) {
            Some(Door::Start(to, _)) => to,
            other => panic!("{s}: {other:?}"),
        };
        assert_eq!(start("chrome"), "app:Google Chrome");
        assert_eq!(start("Word"), "app:Word");
        assert_eq!(start("تطبيق سلاك"), "app:Slack");
        assert_eq!(start("youtube"), "https://youtube.com");
        assert_eq!(start("example.org/a?b=1"), "https://example.org/a?b=1");
        assert_eq!(start("Google dot com"), "https://google.com");
        assert_eq!(start("جوجل دوت كوم"), "https://google.com");
        assert_eq!(start("my shop dot ma"), "https://shop.ma");
        assert!(start("the Downloads folder").ends_with("Downloads"));
        assert_eq!(start("الإعدادات"), "ms-settings:");
        assert_eq!(go("something nobody has"), None);
    }

    #[test]
    fn the_site_of_the_page_in_front() {
        let mut w = World { window: Window { title: "Cats - YouTube - Google Chrome".into(), app: "Google Chrome".into(), ..Default::default() }, ..Default::default() };
        assert!(on("YouTube", &w) && !on("Google", &w) && !on("Facebook", &w));
        let mut bar = Thing::new(Role::Field, "Address and search bar", Rect::new(0, 0, 500, 20));
        (bar.frame, bar.value) = (true, "https://www.youtube.com/watch?v=1".into());
        w.things.push(bar);
        assert_eq!(w.address(), "www.youtube.com/watch?v=1");
        assert!(on("يوتيوب", &w) && on("youtube.com", &w) && !on("Google", &w));
        w.things[0].value = "how to cook".into();
        assert_eq!(w.address(), "");
    }

    #[test]
    fn nothing_that_could_run_is_opened_by_its_name() {
        for s in ["setup.exe", "file:///c:/a.exe", "javascript:alert(1)", "C:\\Windows\\System32\\cmd.exe", "a.bat"] {
            assert_eq!(go(s), None, "{s}");
        }
    }
}
