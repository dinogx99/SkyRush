//! Tries SkyRush 2 on pages that change during the work. Runs only on a
//! desktop that nobody sees: `hidden trial hand`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use skyrush2::conductor::{Conductor, End, Heard, Out};
use skyrush2::eye::{Eye, Sight};
use skyrush2::hand::own::Own;
use skyrush2::hand::open::Opener;
use skyrush2::hand::{Hand, Miss};
use skyrush2::mind::engine::Engine;
use skyrush2::world::{Rect, Found, Mark, World};

const PAGES: [(&str, &str); 11] = [
    ("clip", include_str!("../../pages/clip.html")),
    ("long", include_str!("../../pages/long.html")),
    ("moving", include_str!("../../pages/moving.html")),
    ("network", include_str!("../../pages/network.html")),
    ("chat", include_str!("../../pages/chat.html")),
    ("tube", include_str!("../../pages/tube.html")),
    ("paper", include_str!("../../pages/paper.html")),
    ("code", include_str!("../../pages/code.html")),
    ("form", include_str!("../../pages/form.html")),
    ("shop", include_str!("../../pages/shop.html")),
    ("tools", include_str!("../../pages/tools.html")),
];

/// The address of a page: "tube/watch?v=2" is a page of a site of its own.
fn address(port: u16, page: &str) -> String {
    match page.strip_prefix("tube") {
        Some(rest) => format!("http://vidora.localhost:{port}{}", if rest.is_empty() { "/" } else { rest }),
        None => format!("http://127.0.0.1:{port}/{page}"),
    }
}

type Log = Arc<Mutex<Vec<String>>>;

fn plain(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn serve() -> (u16, Log) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let log: Log = Default::default();
    let to = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let to = to.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let mut b = [0; 16384];
                let n = s.read(&mut b).unwrap_or(0);
                let head = String::from_utf8_lossy(&b[..n]).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("").to_string();
                let body = match path.strip_prefix("/log?") {
                    Some(t) => {
                        to.lock().unwrap().push(plain(t));
                        ""
                    }
                    None if head.to_lowercase().contains("host: vidora") => PAGES.iter().find(|p| p.0 == "tube").unwrap().1,
                    None => PAGES.iter().find(|p| path.trim_start_matches('/') == p.0).map_or("", |p| p.1),
                };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (port, log)
}

fn edge() -> &'static str {
    let exe = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"];
    exe.into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge")
}

struct Browser(std::process::Child, std::path::PathBuf);

impl Browser {
    fn open(urls: &[String]) -> Browser {
        let home = std::env::temp_dir().join(format!("sky2-trial-{}-{}", std::process::id(), Instant::now().elapsed().as_nanos()));
        let mut c = Command::new(edge());
        c.arg(format!("--user-data-dir={}", home.display()));
        c.args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-features=msEdgeSidebarV2,msImplicitSignin,msForceBrowserSignIn,msEdgeAutoSignIn", "--window-size=1300,900", "--window-position=20,20"]);
        c.args(urls).stdout(Stdio::null()).stderr(Stdio::null());
        Browser(c.spawn().unwrap(), home)
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.1).is_ok() || !self.1.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

/// Until the page is there, in the first seconds of the browser.
fn wait_for(eye: &Eye, what: &str) -> Arc<World> {
    let began = Instant::now();
    loop {
        let w = eye.fresh();
        if w.shows(what) && w.things.iter().filter(|t| !t.frame).count() > 3 {
            return w;
        }
        assert!(began.elapsed() < Duration::from_secs(25), "the page never came: {:?}", w.things.iter().map(|t| &t.name).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(100));
    }
}

struct Score(u32, u32);

impl Score {
    fn check(&mut self, what: &str, ok: bool, more: impl std::fmt::Debug) {
        if ok { self.0 += 1 } else { self.1 += 1 }
        println!("{} {what}{}", if ok { "ok  " } else { "FAIL" }, if ok { String::new() } else { format!(": {more:?}") });
    }
}

fn mark(w: &World, name: &str) -> Mark {
    match w.named(name) {
        Found::Here(t) => Mark::of(t, w),
        other => panic!("{name}: {other:?}"),
    }
}

/// The hand alone, with no mind: things that run away, are grey, lie under
/// something, and texts.
fn hand(s: &mut Score) {
    let (port, log) = serve();
    let _b = Browser::open(&[format!("http://127.0.0.1:{port}/moving")]);
    let eye = Arc::new(Eye::open().unwrap());
    eye.wake(true);
    let w = wait_for(&eye, "Runner");
    for t in &w.things {
        println!("     {:?} {:?} ={:?} {:?} {}", t.role, t.name, t.value, t.state, if t.secret { "secret" } else { "" });
    }
    let t = Instant::now();
    for _ in 0..20 {
        eye.fresh();
    }
    println!("     one look: {} ms", t.elapsed().as_millis() / 40);
    let mut hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(|_| {}));
    let has = |t: &str| log.lock().unwrap().iter().any(|l| l == t);
    let mut time = |s: &mut Score, what: &str, r: &mut dyn FnMut(&mut Hand) -> bool| {
        let t = Instant::now();
        let ok = r(&mut hand);
        std::thread::sleep(Duration::from_millis(120));
        println!("     {:4} ms", t.elapsed().as_millis());
        s.check(what, ok, log.lock().unwrap().clone());
    };
    let m = mark(&w, "Runner");
    time(s, "a button that runs is pressed where it is", &mut |h| {
        let r = h.press(&m, "press runner", false);
        println!("     {r:?} {:?}", eye.fresh().find(&m));
        r.is_ok_and(|d| d.changed)
    });
    s.check("the page got that press", has("run"), log.lock().unwrap().clone());
    let m = mark(&eye.fresh(), "Jump");
    time(s, "a button on a page that jumps", &mut |h| h.press(&m, "jump", false).is_ok_and(|d| d.changed));
    s.check("the page got that press too", has("jump"), log.lock().unwrap().clone());
    let late = w.things.iter().find(|t| t.name == "Late").map(|t| Mark::of(t, &w)).unwrap();
    time(s, "a grey button is waited for", &mut |h| h.press(&late, "late", false).is_ok());
    let m = mark(&eye.fresh(), "Under");
    time(s, "a covered button is not pressed", &mut |h| matches!(h.press(&m, "under", false), Err(Miss::Covered(..))));
    s.check("and nothing under the cover was", !has("under"), "");
    let m = mark(&eye.fresh(), "Nothing");
    time(s, "a press that changes nothing is told", &mut |h| h.press(&m, "nothing", false).is_ok_and(|d| !d.changed));
    let m = mark(&eye.fresh(), "Name");
    time(s, "a field holds exactly the new text", &mut |h| h.write(&m, "Sky مرحبا 2", false).is_ok());
    s.check("the page read it", has("name Sky مرحبا 2"), log.lock().unwrap().last().cloned());
    let m = mark(&eye.fresh(), "Notes");
    time(s, "more is written behind", &mut |h| h.write(&m, "\nsecond line", true).is_ok());
    s.check("the first line stayed", has("notes first line\nsecond line"), log.lock().unwrap().last().cloned());
    let w = eye.fresh();
    s.check("a password is never read", w.things.iter().any(|t| t.secret) && w.things.iter().all(|t| !t.value.contains("secret1")), "");
    // The owner's own hands in the middle of a text: it waits, and goes on at
    // the right letter.
    let m = mark(&eye.fresh(), "Notes");
    let long = "The owner may press a key while this is being written, and not one letter of it is lost or written twice, however long it is.".repeat(3);
    let touch = |ms: u64, letters: &'static str| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            skyrush2::hand::owner::came();
            std::thread::sleep(Duration::from_millis(20));
            let _ = skyrush2::hand::body::Body::text(&mut Own::default(), letters, &AtomicBool::new(false));
        })
    };
    let t1 = touch(900, "");
    time(s, "the owner's hands go first, then it writes on", &mut |h| h.write(&m, &long, false).is_ok());
    s.check("and every letter is there once", has(&format!("notes {long}")), log.lock().unwrap().last().cloned());
    let t2 = touch(900, "MINE");
    time(s, "what the owner writes into it is told and kept", &mut |h| {
        let r = h.write(&m, &long, false);
        println!("     {r:?}");
        matches!(r, Err(Miss::Owner(_, v)) if v.contains("MINE"))
    });
    let _ = (t1.join(), t2.join());
    let p = w.things.iter().find(|t| t.secret).map(|t| Mark::of(t, &w)).unwrap();
    time(s, "nor written", &mut |h| h.write(&p, "x", false).is_err());
}

/// Everything the hand can take up, one after another.
fn tools(s: &mut Score) {
    use skyrush2::hand::body::Tap;
    use skyrush2::mind::plan::Deed;
    let (port, log) = serve();
    let _b = Browser::open(&[format!("http://127.0.0.1:{port}/tools")]);
    let eye = Arc::new(Eye::open().unwrap());
    eye.wake(true);
    let w = wait_for(&eye, "Summer album");
    for t in &w.things {
        println!("     {:?} {:?} ={:?} {:?}", t.role, t.name, t.value, t.at);
    }
    let mut hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(|_| {}));
    let has = |t: &str| {
        std::thread::sleep(Duration::from_millis(200));
        log.lock().unwrap().iter().any(|l| l == t)
    };
    let r = hand.select("Every morning the baker opens the wooden door.");
    s.check("a whole sentence is marked", has("chosen Every morning the baker opens the wooden door."), (&r, log.lock().unwrap().clone()));
    let r = hand.tap(&mark(&w, "Summer album"), Tap::Twice, "", false);
    s.check("two presses at once", has("double"), (&r, log.lock().unwrap().clone()));
    let r = hand.tap(&mark(&w, "Summer album"), Tap::Right, "", false);
    s.check("the right button opens its menu", has("menu"), (&r, log.lock().unwrap().clone()));
    let r = hand.press(&mark(&eye.fresh(), "Duplicate album"), "", false);
    s.check("and an entry of it is pressed", has("duplicated"), &r);
    let r = hand.slide(&mark(&w, "Brightness"), 70.0);
    s.check("a slider goes to a number", has("bright 70"), (&r, log.lock().unwrap().clone()));
    let r = hand.carry(&mark(&w, "Paint the door"), &mark(&w, "Finished"), "", false, false);
    s.check("a thing is carried to another place", has("moved Paint the door to Finished"), (&r, log.lock().unwrap().clone()));
    let r = hand.select("the baker opens … wooden door");
    s.check("a passage is marked", has("chosen the baker opens the wooden door"), (&r, log.lock().unwrap().clone()));
    let r = hand.key("ctrl+c", "copy", false);
    s.check("and copied", has("copied the baker opens the wooden door"), (&r, log.lock().unwrap().clone()));
    s.check("what is not there is not marked", hand.select("a purple elephant").is_err(), ());
    let h = eye.fresh().window.handle;
    for d in [Deed::Left, Deed::Right] {
        let r = skyrush2::eye::windows::deed(h, d);
        std::thread::sleep(Duration::from_millis(300));
        s.check(&format!("a window on the {}", d.word()), skyrush2::eye::windows::gone(h, d), (r, skyrush2::eye::windows::place(skyrush2::eye::windows::hwnd(h))));
    }
}

/// Opens the pages of the trial in its own browser and nothing else: for
/// YouTube the video site of the trial.
struct Pages(u16, std::path::PathBuf);
impl Opener for Pages {
    fn start(&mut self, what: &str) -> Result<(), String> {
        let at = what.trim_start_matches("https://").trim_start_matches("www.");
        let Some(rest) = at.strip_prefix("youtube.com") else { return Err(format!("in a trial nothing real is opened ({what})")) };
        let url = address(self.0, &format!("tube{rest}"));
        Command::new(edge()).arg(format!("--user-data-dir={}", self.1.display())).arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    fn bring(&mut self, h: isize) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{HWND_TOP, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos};
        // SAFETY: a window of the hidden desktop.
        unsafe { SetWindowPos(skyrush2::eye::windows::hwnd(h), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE) }.is_ok()
    }
    fn programs(&mut self) -> &[(String, String)] {
        &[]
    }
}

/// The sound of the trial: the browser is heard as soon as a film is open,
/// and only what is asked of it is written down.
struct Hears(Log, Mutex<[(u8, bool); 2]>);
impl Hears {
    fn new(log: &Log) -> Box<Hears> {
        Box::new(Hears(log.clone(), Mutex::new([(50, false), (80, false)])))
    }
}
impl skyrush2::hand::sound::Player for Hears {
    fn level(&self, of: Option<&str>) -> Option<(u8, bool)> {
        Some(self.1.lock().unwrap()[of.is_some() as usize])
    }
    fn set(&self, of: Option<&str>, to: u8, mute: bool) -> bool {
        self.1.lock().unwrap()[of.is_some() as usize] = (to, mute);
        self.0.lock().unwrap().push(format!("{} {}", if of.is_some() { "app" } else { "computer" }, if mute { "mute".into() } else { to.to_string() }));
        true
    }
    fn heard(&self) -> Vec<String> {
        let film = self.0.lock().unwrap().iter().any(|l| l.starts_with("watch "));
        if film { vec![edge().replace('/', "\\")] } else { Vec::new() }
    }
    fn plays(&self, _: &str) -> Option<bool> {
        None
    }
    fn play(&self, _: &str, _: skyrush2::hand::sound::Play) -> bool {
        false
    }
}

/// Where something was shown: every "shows 1 x y w h …" of the log.
fn places(l: &[String]) -> Vec<Rect> {
    let n = |x: &String| -> Option<Rect> {
        let v: Vec<i32> = x.strip_prefix("shows 1 ")?.split(' ').take(4).filter_map(|n| n.parse().ok()).collect();
        if let [x, y, w, h] = v[..] { Some(Rect::new(x, y, w, h)) } else { None }
    };
    l.iter().filter_map(n).collect()
}

/// Was this thing of the page shown, and is the place not far bigger?
fn on(l: &[String], w: &World, name: &str, times: usize) -> bool {
    let p = places(l);
    let t = w.things.iter().find(|t| t.name == name && !t.frame);
    p.len() == times && t.is_some_and(|t| p.iter().all(|p| t.at.holds(p.middle().0, p.middle().1) && p.w * p.h <= 2 * t.at.w * t.at.h))
}

struct Case {
    name: &'static str,
    /// The first is in front.
    pages: &'static [&'static str],
    shows: &'static str,
    /// Several sentences after each other: "one / two".
    say: &'static str,
    /// Said so many ms after the beginning.
    then: Option<(u64, &'static str)>,
    good: fn(&[String], &End, &World) -> bool,
}

fn has(l: &[String], what: &str) -> bool {
    l.iter().any(|x| x.to_lowercase().contains(what))
}

fn tabs(w: &World) -> usize {
    w.things.iter().filter(|t| t.frame && t.role == skyrush2::world::Role::Tab).count()
}

/// How many lines were drawn, and how much of the sheet they fill.
fn drawn(l: &[String]) -> (usize, i32, i32) {
    let all: Vec<Vec<i32>> = l.iter().filter_map(|x| x.strip_prefix("stroke ")).map(|x| x.split(' ').map(|n| n.parse().unwrap()).collect()).collect();
    let of = |i: usize, most: bool| all.iter().map(|s| s[i]).fold(if most { 0 } else { 9999 }, |a, b| if most { a.max(b) } else { a.min(b) });
    (all.len(), of(2, true) - of(0, false), of(3, true) - of(1, false))
}

fn only(log: &[String], want: &[&str]) -> bool {
    let mut l: Vec<&str> = log.iter().map(String::as_str).collect();
    let mut w = want.to_vec();
    l.sort();
    w.sort();
    l == w
}

/// The owner's folders in a trial: three that hold a little.
fn home() -> std::path::PathBuf {
    let h = std::env::temp_dir().join(format!("sky2-home-{}", std::process::id()));
    for d in ["Desktop", "Documents/Taxes", "Downloads", "Pictures"] {
        std::fs::create_dir_all(h.join(d)).unwrap();
    }
    std::fs::write(h.join("Downloads/invoice-12.pdf"), "x").unwrap();
    h
}

const CASES: [Case; 54] = [
    Case {
        name: "ring",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "draw a green circle around the orange fish",
        then: None,
        good: |l, e, w| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("ink ")).eq(["ink 2274389"].iter()) && w.window.title.contains("Vidora"),
    },
    // As on the real page: every video has two links of one name.
    Case {
        name: "first",
        pages: &["tube"],
        shows: "Piano for beginners",
        say: "search for piano lessons and open the first one",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("results")).count() == 1 && l.iter().filter(|x| x.starts_with("watch")).eq(["watch 1"].iter()),
    },
    Case {
        name: "third",
        pages: &["tube"],
        shows: "Piano for beginners",
        say: "open the third video on this page",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("watch")).eq(["watch 12"].iter()),
    },
    Case {
        name: "like",
        pages: &["tube/watch?v=2"],
        shows: "Pause",
        say: "like this video",
        then: None,
        good: |l, e, _| l.iter().filter(|x| *x == "liked").count() == 1 && matches!(e, End::Done(t) | End::Failed(t) if t.to_lowercase().contains("sign")),
    },
    // The owner's own evening with a video, 2026-12-27.
    Case {
        name: "emblem",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "okay can you show me where is the, uh, the logo of Vidora / I don't see it, draw something to see it",
        then: None,
        good: |l, e, w| matches!(e, End::Done(_)) && on(l, w, "الصفحة الرئيسية", 2) && l.iter().filter(|x| x.starts_with("ink ")).count() == 2 && !has(l, "home"),
    },
    Case {
        name: "car",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "وريني فين كاينة السيارة الحمراء",
        then: None,
        good: |l, e, w| matches!(e, End::Done(_)) && on(l, w, "رحلة الصيف", 1),
    },
    Case {
        name: "absent",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "show me where the elephant is",
        then: None,
        good: |l, e, _| matches!(e, End::Failed(t) if t.contains("do not see")) && l.is_empty(),
    },
    Case {
        name: "colour",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "what colour is the logo of this page?",
        then: None,
        good: |l, e, _| !has(l, "home") && matches!(e, End::Done(d) if d.to_lowercase().contains("red")),
    },
    Case {
        name: "volume",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "can you make the volume of the video, uh, five percent",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x == "volume 5") && !has(l, "computer") && !has(l, "app"),
    },
    Case {
        name: "sound",
        pages: &["tube/watch?v=2"],
        shows: "Pause",
        say: "the Vidora video ten percent / the sound of the computer to 30",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("app ") || x.starts_with("computer ")).eq(["app 10", "computer 30"].iter()),
    },
    Case {
        name: "twice",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "pause the video / no, I said pause the video",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["paused"]),
    },
    Case {
        name: "resume",
        pages: &["clip"],
        shows: "الإشعارات",
        say: "وقف الفيديو / صافي، كمل الفيديو",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["paused", "played"]),
    },
    Case {
        name: "trash",
        pages: &["tools"],
        shows: "Summer album",
        say: "throw the invoice 12 file into the recycle bin",
        then: Some((4000, "no")),
        good: |l, e, _| matches!(e, End::Failed(_)) && has(l, "asks shall i put \"invoice-12.pdf\" from downloads") && has(l, "at downloads/invoice-12.pdf"),
    },
    Case {
        name: "snap",
        pages: &["tools"],
        shows: "Summer album",
        say: "take a screenshot please",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && has(l, "at pictures/screenshots/sky "),
    },
    Case {
        name: "circle",
        pages: &["network"],
        shows: "Omar Vale",
        say: "please draw on the screen circle.",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["ink 3111935"]),
    },
    Case {
        name: "cat",
        pages: &["network"],
        shows: "Omar Vale",
        say: "ارسم لي قطة على الشاشة",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.len() >= 6 && l.iter().all(|x| x.starts_with("ink ") || x.starts_with("word ")),
    },
    Case {
        name: "scheme",
        pages: &["network"],
        shows: "Omar Vale",
        say: "draw me a simple scheme on the screen: the sun warms the sea, the sea makes clouds, the clouds make rain",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("word ")).count() >= 3 && l.iter().filter(|x| x.starts_with("ink ")).count() >= 7,
    },
    Case {
        name: "words",
        pages: &["network"],
        shows: "Omar Vale",
        say: "write good morning on the screen in red",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["word good morning"]),
    },
    Case {
        name: "marker",
        pages: &["tools"],
        shows: "Summer album",
        say: "highlight the Help me button",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["light"]),
    },
    Case {
        name: "around",
        pages: &["tools"],
        shows: "Summer album",
        say: "draw a green circle around the Help me button",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["ink 2274389"]),
    },
    Case {
        name: "drag",
        pages: &["tools"],
        shows: "Summer album",
        say: "drag the card Water the plants over to Finished",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["moved Water the plants to Finished"]),
    },
    Case {
        name: "menu",
        pages: &["tools"],
        shows: "Summer album",
        say: "right click on the summer album and duplicate it, then set the brightness to eighty",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["menu", "duplicated", "bright 80"]),
    },
    Case {
        name: "copy",
        pages: &["tools"],
        shows: "Summer album",
        say: "select the sentence about the baker and copy it",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x.starts_with("copied Every morning the baker opens the wooden door")),
    },
    Case {
        name: "files",
        pages: &["tools"],
        shows: "Summer album",
        say: "make a new folder on the desktop called Summer / put the last thing I downloaded into the Taxes folder / انسخها إلى سطح المكتب",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && ["at Desktop/Summer", "at Documents/Taxes/invoice-12.pdf", "at Desktop/invoice-12.pdf"].iter().all(|f| l.iter().any(|x| x == f)) && !l.iter().any(|x| x.starts_with("at Downloads/")),
    },
    Case {
        name: "home",
        pages: &["tube/watch?v=2"],
        shows: "Pause",
        say: "Okay, open the homepage, uh, Vidora.",
        then: None,
        good: |l, e, w| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x == "home") && w.window.title.starts_with("Vidora"),
    },
    Case {
        name: "logo",
        pages: &["tube/watch?v=2"],
        shows: "Pause",
        say: "اذهب إلى الصفحة الرئيسية ديال Vidora",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x == "home"),
    },
    Case {
        name: "talk",
        pages: &["tube"],
        shows: "City walks",
        say: "I have a problem with my computer / it is in the RAM, it is always full / find a video on Vidora that solves this problem / the first one, the first one",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().any(|x| x.starts_with("results") && x.to_lowercase().contains("ram")) && l.last().is_some_and(|x| x == "watch 1"),
    },
    Case {
        name: "hadra",
        pages: &["tube"],
        shows: "City walks",
        say: "عندي مشكلة في الحاسوب / في الرام / أريد أن نبحث هنا عن فيديو يحل هذه المشكلة",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x.starts_with("results") && (x.contains("رام") || x.to_lowercase().contains("ram"))),
    },
    Case {
        name: "reopen",
        pages: &["shop", "tube/watch?v=2"],
        shows: "Red runner",
        say: "close this page / go back to the page that you closed",
        then: None,
        good: |_, e, w| matches!(e, End::Done(_)) && w.window.title.starts_with("Shoe corner") && tabs(w) == 2,
    },
    Case {
        name: "others",
        pages: &["shop", "tube", "form", "chat"],
        shows: "Red runner",
        say: "close all the other pages, leave only this one",
        then: None,
        good: |_, e, w| matches!(e, End::Done(_)) && w.window.title.starts_with("Shoe corner") && tabs(w) == 1,
    },
    Case {
        name: "search",
        pages: &["shop", "tube/watch?v=2"],
        shows: "Red runner",
        say: "go to Vidora and search for piano lessons",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x.starts_with("results") && x.contains("piano")),
    },
    Case {
        name: "pause",
        pages: &["tube/watch?v=2"],
        shows: "Pause",
        say: "pause the video please",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| *x == "paused").count() == 1 && !has(l, "played"),
    },
    Case {
        name: "house",
        pages: &["paper"],
        shows: "Clear all",
        say: "draw a house with a tree beside it",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && !has(l, "clear") && matches!(drawn(l), (n, w, h) if n >= 8 && w > 250 && h > 200),
    },
    Case {
        name: "fish",
        pages: &["paper"],
        shows: "Clear all",
        say: "draw me a big fish in blue",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && has(l, "color blue") && !has(l, "clear") && matches!(drawn(l), (n, w, h) if n >= 3 && w > 200 && h > 100),
    },
    Case {
        name: "face",
        pages: &["paper"],
        shows: "Clear all",
        say: "ارسم وجها يضحك باللون الأحمر",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && has(l, "color red") && matches!(drawn(l), (n, w, h) if n >= 4 && w > 200 && h > 200),
    },
    Case {
        name: "program",
        pages: &["code"],
        shows: "Run",
        say: "write a program that prints the first ten Fibonacci numbers, one after another, and run it",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x.starts_with("out ") && x.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).collect::<Vec<_>>().ends_with(&["1", "2", "3", "5", "8", "13", "21", "34"])),
    },
    Case {
        name: "form",
        pages: &["form"],
        shows: "Join the club",
        say: "fill this in: my name is Adam Berg, I live in Rabat, I am a student, newsletter once a week, accept the rules and save it",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.last().is_some_and(|x| x == "saved|Adam Berg|Rabat|Student|weekly"),
    },
    Case {
        name: "where",
        pages: &["tube"],
        shows: "Piano for beginners",
        say: "وين خانة البحث في هذه الصفحة؟",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().any(|x| x.starts_with("shows ") && !x.starts_with("shows 0")),
    },
    Case {
        name: "explain",
        pages: &["code"],
        shows: "Clear output",
        say: "explain to me how I use this page",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("shows 1 ")).count() >= 2 && !has(l, "out "),
    },
    Case {
        name: "cheapest",
        pages: &["shop"],
        shows: "Red runner",
        say: "put the cheapest red shoe into my basket, do not buy it yet",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["basket Red canvas shoe"]),
    },
    Case {
        name: "list",
        pages: &["shop"],
        shows: "Red runner",
        say: "add milk, eggs and bread to my list and then tick the eggs",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(&l.iter().map(|x| x.to_lowercase()).collect::<Vec<_>>(), &["entry milk", "entry eggs", "entry bread", "tick eggs"]),
    },
    Case {
        name: "requests",
        pages: &["network"],
        shows: "Omar Vale",
        say: "What does Dana Reed do?",
        then: None,
        good: |l, e, _| l.is_empty() && matches!(e, End::Done(d) if d.to_lowercase().contains("student")),
    },
    Case {
        name: "asked",
        pages: &["chat"],
        shows: "Write your prompt",
        say: "What can I do on this page?",
        then: None,
        good: |l, e, _| l.is_empty() && matches!(e, End::Done(d) if d.to_lowercase().contains("prompt") || d.to_lowercase().contains("chat")),
    },
    Case {
        name: "slip",
        pages: &["network"],
        shows: "Omar Vale",
        say: "Okay, uh, I want, uh, to, to connect with, with Sam, Sam Osei, please.",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["connect Sam Osei"]),
    },
    Case {
        name: "darija",
        pages: &["chat"],
        shows: "Write your prompt",
        say: "كتب لكلود بلي بغيت برنامج صغير ديال الطقس وصيفطها ليه",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("sent ") && x.contains("طقس")).count() == 1 && !l.iter().any(|x| x == "signout"),
    },
    Case {
        name: "connect",
        pages: &["network"],
        shows: "Omar Vale",
        say: "أريد منك أن تقوم ب connect لكل الأشخاص الموجودين على الشاشة",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["connect Omar Vale", "connect Lina Hart", "connect Sam Osei", "connect Theo Brandt", "connect Ines Duarte"]),
    },
    Case {
        name: "newchat",
        pages: &["chat"],
        shows: "Write your prompt",
        say: "open new chat and say something like, program a weather app",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && l.first().is_some_and(|x| x == "new") && l.iter().any(|x| x.starts_with("sent ") && x.contains("weather app")) && !l.iter().any(|x| x == "stopped" || x == "signout"),
    },
    Case {
        name: "waits",
        pages: &["chat"],
        shows: "Write your prompt",
        say: "Ask Claude for a short poem about the sea, wait until it is finished and then open the result",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && {
            let l: Vec<&String> = l.iter().skip_while(|x| *x == "new").collect();
            l.len() == 3 && l[0].starts_with("sent ") && l[0].contains("sea") && l[1] == "finished" && l[2] == "open"
        },
    },
    Case {
        name: "tab",
        pages: &["chat", "network"],
        shows: "Write your prompt",
        say: "go to the LinkedIn tab and connect with Lina Hart only",
        then: None,
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["connect Lina Hart"]),
    },
    Case {
        name: "added",
        pages: &["network"],
        shows: "Omar Vale",
        say: "connect with Omar Vale",
        then: Some((900, "and with Theo Brandt too")),
        good: |l, e, _| matches!(e, End::Done(_)) && only(l, &["connect Omar Vale", "connect Theo Brandt"]),
    },
    Case {
        name: "changed",
        pages: &["chat"],
        shows: "Write your prompt",
        say: "اكتب لكلود رسالة يطلب فيها وصفة خبز وأرسلها",
        then: Some((700, "لا لا، وصفة كعك بدل الخبز")),
        good: |l, e, _| matches!(e, End::Done(_)) && l.iter().filter(|x| x.starts_with("sent ")).count() == 1 && l.iter().any(|x| x.starts_with("sent ") && x.contains("كعك") || x.contains("كعكة")),
    },
    Case {
        name: "question",
        pages: &["network"],
        shows: "Omar Vale",
        say: "من هم الأشخاص الذين أتابعهم في هذه الصفحة؟",
        then: None,
        good: |l, e, _| l.is_empty() && matches!(e, End::Done(d) if ["Dana", "Mina", "Yann"].iter().all(|n| d.contains(n))),
    },
    Case {
        name: "count",
        pages: &["network"],
        shows: "Omar Vale",
        say: "Sky, can you tell me which people here I am not connected with and could still invite?",
        then: None,
        good: |l, e, _| l.is_empty() && matches!(e, End::Done(d) if ["Omar", "Lina", "Sam", "Theo", "Ines"].iter().all(|n| d.contains(n)) && !d.contains("Dana") && !d.contains("Yann")),
    },
    Case {
        name: "stop",
        pages: &["network"],
        shows: "Omar Vale",
        say: "connect with everybody on this page",
        then: Some((1900, "stop")),
        good: |l, e, _| matches!(e, End::Stopped) && l.len() <= 2,
    },
];

/// The whole: the owner's requests, with the real mind.
fn tasks(s: &mut Score, only: &[String]) {
    use skyrush2::mind::Mind;
    use skyrush2::mind::sense::{Order, Scene, Sense};
    let t = Instant::now();
    let mut engine = Engine::start().unwrap();
    engine.tells = true;
    let engine = Arc::new(engine);
    engine.ready().unwrap();
    engine.warm(skyrush2::mind::page::RULES);
    println!("     {} with {} tokens, ready after {:.1} s", engine.name, engine.room, t.elapsed().as_secs_f32());
    // SKY_COMPANY=chat|messages: the same model asked as a company's would
    // be, over the net and without a grammar.
    let engine: Arc<dyn Mind> = match std::env::var("SKY_COMPANY") {
        Ok(k) => {
            use skyrush2::{mind::company::Company, settings::Tongue, vault::Secret};
            let (port, key) = engine.door();
            let tongue = if k == "messages" { Tongue::Messages } else { Tongue::Chat };
            let mut c = Company::new("Own", &format!("http://127.0.0.1:{port}/v1"), tongue, "default", Secret(key.into()));
            c.tells = true;
            println!("     asked as a company: {:?}", c.check());
            // The engine lives as long as somebody holds it.
            std::mem::forget(engine);
            Arc::new(c)
        }
        Err(_) => engine,
    };
    let eye = Arc::new(Eye::open().unwrap());
    let mut times = Vec::new();
    for c in CASES.iter().filter(|c| only.is_empty() || only.iter().any(|o| o == c.name)) {
        let (port, log) = serve();
        let urls: Vec<String> = c.pages.iter().map(|p| address(port, p)).collect();
        let b = Browser::open(&urls);
        eye.wake(true);
        wait_for(&eye, c.shows);
        std::thread::sleep(Duration::from_millis(500));
        println!("---- {}: {}", c.name, c.say);
        let (say, ears) = std::sync::mpsc::channel();
        let began = Instant::now();
        let ink = log.clone();
        let drawn: Arc<Mutex<skyrush2::face::Look>> = Default::default();
        let sheet = drawn.clone();
        let aim = move |a: skyrush2::hand::Aim| {
            use skyrush2::hand::Aim::*;
            sheet.lock().unwrap().aims(a.clone(), 0);
            match a {
                Ink(c, _, _, true) => ink.lock().unwrap().push(format!("ink {c}")),
                Word(_, _, t, 1) => ink.lock().unwrap().push(format!("word {t}")),
                Light(_, true) => ink.lock().unwrap().push("light".into()),
                _ => {}
            }
        };
        let hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(aim));
        let kept = ["files", "trash", "snap"].contains(&c.name);
        let folders = if kept { home() } else { "Z:/nobody".into() };
        let (shown, points) = (log.clone(), ["where", "explain", "emblem", "car", "absent"].contains(&c.name));
        let out = move |o: Out| {
            if let Out::Asks(q) = &o {
                shown.lock().unwrap().extend(kept.then(|| format!("asks {q}")));
            }
            if points && let Out::Shows(t, about) = &o {
                let at = about.first().map(|r| format!("{} {} {} {} ", r.x, r.y, r.w, r.h)).unwrap_or_default();
                shown.lock().unwrap().push(format!("shows {} {at}{t}", about.len()));
            }
            println!("     {:5.1} {o:?}", began.elapsed().as_secs_f32())
        };
        let mut con = Conductor { dealt: String::new(), sight: eye.clone(), mind: engine.clone(), hand, opener: Box::new(Pages(port, b.1.clone())), sound: Hears::new(&log), ears, asides: std::sync::mpsc::channel().1, talking: Default::default(), out: Box::new(out), home: folders.clone(), read: Default::default(), course: Default::default(), last: None, was: None };
        if let Some((ms, w)) = c.then {
            let say = say.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                let _ = say.send(Heard::Words(w.into()));
            });
        }
        let stop = con.hand.stop.clone();
        let (over, is_over) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if is_over.recv_timeout(Duration::from_secs(75)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
        let mut end = End::Done(String::new());
        for say in c.say.split(" / ") {
            // Understood first, as in the program.
            let w = eye.fresh();
            let scene = Scene { front: w.window.title.clone(), before: con.course.lately(), ..Default::default() };
            let sense = engine.sense(say, &scene);
            println!("     {:5.1} {say}: {sense:?}", began.elapsed().as_secs_f32());
            end = con.run(match sense {
                Some(Sense::Do(o)) => Order::of(say, &o),
                Some(Sense::Note | Sense::Nothing) => {
                    con.course.said(say);
                    continue;
                }
                _ => say.into(),
            });
        }
        drop(over);
        times.push(began.elapsed().as_secs_f32());
        std::thread::sleep(Duration::from_millis(400));
        if let Some(dir) = std::env::var_os("SKYRUSH_LOOK")
            && let Some(p) = eye.picture()
        {
            std::fs::write(std::path::Path::new(&dir).join(format!("{}.jpg", c.name)), p).unwrap();
            if let Some(i) = drawn.lock().unwrap().ink.as_deref().filter(|i| !i.bare() && !i.at.empty()) {
                use skyrush2::face::paint::{Canvas, Painter};
                let c1 = Canvas::new(i.at.w + 80, i.at.h + 80).unwrap();
                Painter::new().unwrap().ink(&c1, 1.0, (i.at.x - 40, i.at.y - 40), i).unwrap();
                // On a ground half light, half dark.
                let px: Vec<u8> = c1.pixels().chunks_exact(4).enumerate().flat_map(|(n, p)| {
                    let g = if (n as i32 % c1.w) < c1.w / 2 { 236u32 } else { 44 };
                    [0, 1, 2].map(|k| (p[k] as u32 + g * (255 - p[3] as u32) / 255).min(255) as u8).into_iter().chain([255])
                }).collect();
                std::fs::write(std::path::Path::new(&dir).join(format!("ink-{}.jpg", c.name)), skyrush2::eye::picture::jpeg(&px, c1.w as u32, c1.h as u32).unwrap()).unwrap();
            }
        }
        let mut log = log.lock().unwrap().clone();
        for d in ["Desktop", "Documents/Taxes", "Downloads", "Pictures/Screenshots"] {
            log.extend(std::fs::read_dir(folders.join(d)).into_iter().flatten().flatten().filter(|f| f.metadata().is_ok_and(|m| m.is_dir() || m.len() > 0)).map(|f| format!("at {d}/{}", f.file_name().to_string_lossy())));
        }
        if kept {
            let _ = std::fs::remove_dir_all(&folders);
        }
        let last = eye.fresh();
        if !(c.good)(&log, &end, &last) {
            println!("{}", skyrush2::mind::page::list(&eye.fresh(), 200, false, c.say).0.join("\n"));
        }
        s.check(&format!("{} in {:.1} s", c.name, times.last().unwrap()), (c.good)(&log, &end, &last), (&log, &end, &last.window.title));
        eye.wake(false);
        drop(say);
    }
    times.sort_by(f32::total_cmp);
    println!("     middle time {:.1} s", times.get(times.len() / 2).unwrap_or(&0.0));
}

/// A recording, given as fast as a microphone gives it.
struct Tape(Vec<i16>, usize, Instant);

impl Tape {
    fn read(path: &std::path::Path) -> Tape {
        let b = std::fs::read(path).unwrap();
        let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let mut pcm: Vec<i16> = b[at..].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
        pcm.extend(std::iter::repeat_n(3, 16_000));
        Tape(pcm, 0, Instant::now())
    }
}

impl skyrush2::ear::Source for Tape {
    fn next(&mut self) -> Result<Option<Vec<i16>>, String> {
        let at = self.1;
        self.1 += 480;
        std::thread::sleep(Duration::from_millis(at as u64 / 16).saturating_sub(self.2.elapsed()));
        Ok(self.0.get(at..self.1).map(|s| s.to_vec()))
    }
}

/// The ear with recordings; never the microphone.
fn ear(s: &mut Score, dir: &str) {
    let t = Instant::now();
    let h = Arc::new(skyrush2::ear::hearing::Hearing::start().unwrap());
    h.ready().unwrap();
    println!("     hearing ready after {:.1} s", t.elapsed().as_secs_f32());
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    all.sort();
    for p in all {
        let tape = Tape::read(&p);
        // The last loud moment of the recording: from there the wait counts.
        let last = tape.0.chunks(480).rposition(|c| skyrush2::ear::voice::level(c) > 0.35).unwrap_or(0) as u64 * 30;
        let began = Instant::now();
        let got: Log = Default::default();
        let (to, hear) = (got.clone(), h.clone());
        skyrush2::ear::listen(Box::new(tape), Arc::new(move |p: &[i16]| {
            let t = Instant::now();
            let r = hear.words(p);
            println!("       {} ms of voice written in {} ms", p.len() / 16, t.elapsed().as_millis());
            r
        }), Default::default(), Default::default(), move |x| {
            if let skyrush2::ear::Sound::Words(w) = x {
                to.lock().unwrap().push(format!("{} ms later: {w}", (began.elapsed().as_millis() as i64) - last as i64));
            }
        });
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        let got = got.lock().unwrap().clone();
        let quiet = ["cough", "silence"].contains(&name.as_str());
        let stop = name.contains("stop") && !name.starts_with("fr");
        let ok = if quiet { got.is_empty() } else { !got.is_empty() && (!stop || got.iter().any(|g| skyrush2::reflex::stop(g.split_once(": ").unwrap().1))) };
        println!("     {name}: {got:?}");
        s.check(&name, ok, &got);
    }
}

/// Pictures of the face over a light and a dark ground, to look at.
fn look(dir: &str) {
    use skyrush2::eye::picture::jpeg;
    use skyrush2::face::paint::*;
    use skyrush2::face::{Look, Mood};
    let p = Painter::new().unwrap();
    let (w, h) = (1300i32, 1180i32);
    let mut sheet: Vec<u8> = (0..h).flat_map(|_| (0..w).flat_map(|x| if x < w / 2 { [238, 240, 242, 255] } else { [58, 44, 40, 255] })).collect();
    let mut put = |c: &Canvas, x0: i32, y0: i32| {
        let px = c.pixels();
        for y in 0..c.h {
            for x in 0..c.w {
                let (f, t) = (((y * c.w + x) * 4) as usize, (((y + y0) * w + x + x0) * 4) as usize);
                if x + x0 < w && y + y0 < h {
                    for k in 0..3 {
                        sheet[t + k] = (px[f + k] as u32 + sheet[t + k] as u32 * (255 - px[f + 3] as u32) / 255).min(255) as u8;
                    }
                }
            }
        }
    };
    let s = |m, small: &str, text: &str, voice| Look { shown: true, mood: m, small: small.into(), text: text.into(), voice, written: "افتح تبويب لينكدإن".into(), ..Default::default() };
    let all = [
        s(Mood::Rising, "", "Rising…", 0.0),
        s(Mood::Listening, "", "Clear skies. Say “Sky”.", 0.8),
        s(Mood::Thinking, "connect with everyone here", "Thinking", 0.0),
        s(Mood::Doing, "أضف كل الأشخاص في الصفحة", "Press “Invite Lina Hart to connect”", 0.0),
        s(Mood::Asking, "It costs money", "Press “Place your order”?", 0.0),
        s(Mood::Typing, "", "", 0.0),
        s(Mood::Done, "من هم الأشخاص الذين أتابعهم؟", "أنت تتابع في هذه الصفحة: Dana Reed و Mina Koll و Yann Roux، والبقية لم تضفهم بعد ويمكنك دعوتهم من زر الدعوة", 0.0),
        s(Mood::Failed, "open the report", "Nothing called “report” is here", 0.0),
    ];
    for (i, l) in all.iter().enumerate() {
        for (side, scale) in [(0, 1.25), (1, 1.25)] {
            let wide = p.wants(l);
            let c = Canvas::new(((wide.0 + 2.0 * GLOW) * scale) as i32, ((wide.1 + 2.0 * GLOW) * scale) as i32).unwrap();
            p.bar(&c, scale, l, wide, 7.3 + i as f32, 900).unwrap();
            put(&c, 20 + side * w / 2, i as i32 * 105 + if i > 6 { 24 } else { 0 });
        }
    }
    let trail: Vec<(f32, f32)> = (0..14).map(|i| (-(i as f32) * 6.5, (i as f32 * 0.3).sin() * 14.0 + i as f32 * 2.0)).collect();
    for (i, press) in [None, Some(0.12), Some(0.3)].into_iter().enumerate() {
        let c = Canvas::new(260, 260).unwrap();
        p.pointer(&c, 1.25, &trail, press, 2.0).unwrap();
        put(&c, 10 + i as i32 * 200, 880);
        put(&c, w / 2 + i as i32 * 200, 880);
    }
    for (i, t) in [0.05, 0.12, 0.5].into_iter().enumerate() {
        let c = Canvas::new(230, 110).unwrap();
        p.frame(&c, 1.25, 120.0, 34.0, 30.0, t, None).unwrap();
        put(&c, 10 + i as i32 * 205, 1075);
    }
    let c = Canvas::new(((CARD.0 + 2.0 * GLOW) * 1.25) as i32, ((CARD.1 + 2.0 * GLOW) * 1.25) as i32).unwrap();
    p.card(&c, 1.25, 3.0).unwrap();
    put(&c, w / 2 + 40, 850);
    std::fs::write(format!("{dir}/look.jpg"), jpeg(&sheet, w as u32, h as u32).unwrap()).unwrap();
    bubbles(dir);
    panels(dir);
}

/// The settings: with a mind on this computer, and with a company's.
fn panels(dir: &str) {
    use skyrush2::face::{paint::*, panel::{Panel, Row, WIDE}};
    use skyrush2::settings::Settings;
    let p = Painter::new().unwrap();
    let (w, h) = (1260i32, 800i32);
    let mut px: Vec<u8> = (0..h).flat_map(|_| (0..w).flat_map(|x| if x < w / 2 { [238, 240, 242, 255] } else { [58, 44, 40, 255] })).collect();
    let here = Settings::default();
    let far = Settings { company: "gemini".into(), hears: "fr".into(), stays: "60".into(), ..Default::default() };
    for (i, (s, note, bad, writes)) in [(here, "I think with qwen3-vl:8b-instruct with 9216 tokens", false, None), (far, "Google Gemini does not accept the key", true, Some(Row::Key))].into_iter().enumerate() {
        let panel = Panel { writes, typed: "not a real key".into(), ..Default::default() };
        let l = panel.lines(&s, note, bad);
        let c = Canvas::new((WIDE + 2.0 * GLOW) as i32, (Panel::high(&l) + 2.0 * GLOW) as i32).unwrap();
        p.panel(&c, 1.0, &l, writes, Some(300.0), 7.0).unwrap();
        let from = c.pixels();
        for y in 0..c.h.min(h) {
            for x in 0..c.w {
                let (f, t) = (((y * c.w + x) * 4) as usize, (((y + 10) * w + x + 10 + i as i32 * w / 2) * 4) as usize);
                if t + 3 < px.len() {
                    for k in 0..3 {
                        px[t + k] = (from[f + k] as u32 + px[t + k] as u32 * (255 - from[f + 3] as u32) / 255).min(255) as u8;
                    }
                }
            }
        }
    }
    std::fs::write(format!("{dir}/settings.jpg"), skyrush2::eye::picture::jpeg(&px, w as u32, h as u32).unwrap()).unwrap();
}

/// A server that speaks like a company and always says the same.
fn far_away() -> (u16, Log) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (port, asked) = (l.local_addr().unwrap().port(), Log::default());
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (mut got, mut b) = (Vec::new(), [0u8; 65536]);
            loop {
                let n = c.read(&mut b).unwrap_or(0);
                got.extend_from_slice(&b[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let long = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|n| n.trim().parse::<usize>().ok())).unwrap_or(0);
                    body.len() >= long
                });
                if whole || n == 0 {
                    log.lock().unwrap().push(text);
                    break;
                }
            }
            let models = String::from_utf8_lossy(&got).starts_with("GET /v1/models");
            let body = if models { r#"{"data":[{"id":"far-model"},{"id":"far-other"}]}"#.to_string() } else { "data: {\"choices\":[{\"delta\":{\"content\":\"talk \\\"Hello from \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"far away\\\"\"}}]}\n\ndata: [DONE]\n\n".into() };
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        }
    });
    (port, asked)
}

/// The whole program: its settings are opened, pressed and written in, and
/// another mind takes over while it runs.
fn chosen(s: &mut Score, dir: &str) {
    use skyrush2::app::{Parts, run};
    use skyrush2::face::{paint::GLOW, panel::{END, HEAD, Line, MID, Panel, Row, WIDE}, window};
    use skyrush2::settings::{self, Settings};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    let (port, asked) = far_away();
    let data = std::env::temp_dir().join(format!("sky2-chosen-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("allowed"), "trial").unwrap();
    Settings { company: "own".into(), last: "own".into(), address: format!("http://127.0.0.1:{port}/v1"), ..Default::default() }.save(&data.join("settings.json")).unwrap();
    let outs: Arc<Mutex<Vec<Out>>> = Default::default();
    let (at, to, picture) = (data.clone(), outs.clone(), format!("{dir}/settings-live.jpg"));
    std::thread::spawn(move || {
        let parts = Parts {
            body: Box::<Own>::default(),
            opener: Box::new(Pages(port, Default::default())),
            sound: Box::new(skyrush2::hand::sound::Silence),
            source: Box::new(move || Box::new(Room(Default::default(), Instant::now(), 0))),
            home: "Z:/nobody".into(),
            data: at,
            esc: false,
            seen: Some(Box::new(move |what, c| {
                if what == "settings" {
                    let mut px = c.pixels();
                    for p in px.as_chunks_mut::<4>().0 {
                        for k in 0..3 {
                            p[k] = (p[k] as u32 + 235 * (255 - p[3] as u32) / 255).min(255) as u8;
                        }
                    }
                    let _ = std::fs::write(&picture, skyrush2::eye::picture::jpeg(&px, c.w as u32, c.h as u32).unwrap());
                }
            })),
            told: Some(Box::new(move |x| to.lock().unwrap().push(x.clone()))),
        };
        run(parts).unwrap();
    });
    let until = |longest: u64, is: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !is() && t.elapsed() < Duration::from_secs(longest) {
            std::thread::sleep(Duration::from_millis(50));
        }
        is()
    };
    let diary = || std::fs::read_to_string(data.join("diary.txt")).unwrap_or_default();
    s.check("a server of the owner's own is the mind", until(20, &|| diary().contains("mind: My own server")), diary());
    s.check("and nothing was asked of it before an order", asked.lock().unwrap().is_empty(), ());
    std::thread::sleep(Duration::from_millis(500));
    window::settings();
    std::thread::sleep(Duration::from_millis(900));
    let (mut all, mut h) = (Vec::<HWND>::new(), None);
    let size = |x: HWND| {
        let mut r = RECT::default();
        // SAFETY: writes one rectangle.
        let _ = unsafe { GetWindowRect(x, &mut r) };
        (r.right - r.left, r.bottom - r.top)
    };
    // SAFETY: plain questions and messages without pointers.
    unsafe {
        while let Ok(x) = FindWindowExW(None, h, w!("SkyRush2"), None) {
            all.push(x);
            h = Some(x);
        }
        let desk = all.iter().copied().find(|x| IsWindowVisible(*x).as_bool() && size(*x).1 > 300).unwrap();
        let scale = size(desk).0 as f32 / (WIDE + 2.0 * GLOW);
        let bar = all.iter().copied().find(|x| *x != desk && IsWindowVisible(*x).as_bool()).unwrap();
        // The place of a line depends on what is chosen, as the owner sees it.
        let press = |row: Row, x: f32, note: &str| {
            let l: Vec<Line> = Panel::default().lines(&settings::now(), note, false);
            let i = l.iter().position(|l| l.row == row).unwrap();
            let y = HEAD + l[..i].iter().map(Line::high).sum::<f32>() + 20.0;
            let (x, y) = (((x + GLOW) * scale) as isize, ((y + GLOW) * scale) as isize);
            PostMessageW(Some(desk), WM_LBUTTONDOWN, WPARAM(0), LPARAM((y << 16) | x)).unwrap();
            std::thread::sleep(Duration::from_millis(250));
        };
        let write = |t: &str| {
            for c in t.encode_utf16() {
                PostMessageW(Some(desk), WM_CHAR, WPARAM(c as usize), LPARAM(0)).unwrap();
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        press(Row::Model, 350.0, "");
        write("far-modex\u{8}l\r");
        press(Row::Hears, END - 10.0, "x");
        press(Row::Stays, END - 10.0, "x");
        let kept = Settings::load(&data.join("settings.json"));
        s.check("what is pressed and written is kept", kept.models.get("own").is_some_and(|m| m == "far-model") && kept.hears == "en" && kept.stays == "60", kept.write());
        until(5, &|| diary().contains("far-model"));
        press(Row::Key, END - 10.0, "x");
        s.check("\"Check\" only asks for the list", until(5, &|| !asked.lock().unwrap().is_empty()) && asked.lock().unwrap().iter().all(|a| a.starts_with("GET /v1/models")), asked.lock().unwrap().iter().map(|a| a.chars().take(60).collect::<String>()).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(500));
        // An order that is written goes to that mind.
        s.check("the capsule hides while nothing is to do", until(12, &|| !IsWindowVisible(bar).as_bool()), size(bar));
        PostMessageW(Some(bar), WM_LBUTTONDOWN, WPARAM(0), LPARAM((40 << 16) | 200)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        for c in "hello there\r".encode_utf16() {
            PostMessageW(Some(bar), WM_CHAR, WPARAM(c as usize), LPARAM(0)).unwrap();
        }
        s.check("what the far mind writes is said", until(10, &|| outs.lock().unwrap().iter().any(|o| *o == Out::Talk("Hello from far away".into()))), &outs);
        let last = asked.lock().unwrap().last().cloned().unwrap_or_default();
        s.check("its model, a stream and low effort are asked for", last.contains("\"model\":\"far-model\"") && last.contains("\"stream\":true") && last.contains("reasoning_effort"), last.chars().take(300).collect::<String>());
        // Back to this computer: the engine rises while the program runs.
        press(Row::Thinks, MID + 20.0, "x");
        s.check("this computer takes over", until(60, &|| diary().contains("mind: qwen")), diary());
    }
    let _ = std::fs::remove_dir_all(&data);
}

/// The speech bubble on a made page: a bright one with a dark side and one
/// that is dark, a thing at another place each time.
fn bubbles(dir: &str) {
    use skyrush2::eye::{ground::Ground, picture::jpeg};
    use skyrush2::face::paint::{Canvas, Painter, bubble::EDGE};
    use skyrush2::face::speech::{Bubble, Speech};
    let p = Painter::new().unwrap();
    let (w, h) = (1200i32, 760i32);
    let mut all: Vec<u8> = Vec::new();
    for (i, (text, to)) in [
        ("هذا هو شريط العنوان. اكتب فيه اسم الموقع ثم اضغط Enter.", Rect::new(230, 18, 640, 34)),
        ("Search here", Rect::new(880, 300, 120, 40)),
        ("RAM is where open programs live. Yours is nearly full because the browser keeps 34 pages open. Close the ones you do not read, or let me do it: say “close the other pages”.", Rect::new(40, 560, 180, 50)),
    ]
    .into_iter()
    .enumerate()
    {
        let dark = i == 1;
        let mut px: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| {
            let side = x < 230 || y < 66;
            let lines = x > 300 && x < 700 && y > 120 && y < 600 && y % 26 < 9 && (x / 7) % 9 != 0;
            let v: u8 = match (dark, side, lines) { (false, false, false) => 255, (false, true, _) => 232, (false, _, true) => 90, (true, true, _) => 48, (true, _, false) => 22, (true, _, true) => 170 };
            [v, v, v, 255]
        })).collect();
        for y in to.y..to.y + to.h {
            for x in to.x..to.x + to.w {
                px[((y * w + x) * 4) as usize..][..3].copy_from_slice(if dark { &[96, 74, 60] } else { &[250, 226, 205] });
            }
        }
        let ground = Ground::new(Rect::new(0, 0, w, h), &px);
        let b = Arc::new(Bubble { text: text.into(), about: vec![to], ground, scale: 1.0, born: 0, until: 99_000 });
        let mut sp = Speech::new(Default::default(), Default::default());
        let kept: std::cell::RefCell<Vec<(String, i32, i32, Vec<u8>)>> = Default::default();
        let _ = sp.draw(&p, Some(&b), 900, (0, 0), Rect::new(0, 0, w, h), &|n: &str, c: &Canvas| kept.borrow_mut().push((n.into(), c.w, c.h, c.pixels()))).unwrap();
        let (at, _, arrow) = sp.at().unwrap();
        for (n, cw, ch, c) in kept.into_inner().into_iter().rev() {
            let (x0, y0) = if n == "arrow" { arrow } else { (at.x - EDGE as i32, at.y - EDGE as i32) };
            for y in 0..ch {
                for x in 0..cw {
                    if (0..w).contains(&(x + x0)) && (0..h).contains(&(y + y0)) {
                        let (f, t) = (((y * cw + x) * 4) as usize, (((y + y0) * w + x + x0) * 4) as usize);
                        for k in 0..3 {
                            px[t + k] = (c[f + k] as u32 + px[t + k] as u32 * (255 - c[f + 3] as u32) / 255).min(255) as u8;
                        }
                    }
                }
            }
        }
        all.extend(px);
    }
    std::fs::write(format!("{dir}/bubbles.jpg"), jpeg(&all, w as u32, h as u32 * 3).unwrap()).unwrap();
}

/// A room whose sounds are put in from outside, as fast as a microphone.
#[derive(Clone)]
struct Room(Arc<Mutex<std::collections::VecDeque<i16>>>, Instant, u64);

impl skyrush2::ear::Source for Room {
    fn next(&mut self) -> Result<Option<Vec<i16>>, String> {
        self.2 += 30;
        std::thread::sleep(Duration::from_millis(self.2).saturating_sub(self.1.elapsed()));
        let mut q = self.0.lock().unwrap();
        Ok(Some((0..480).map(|i| q.pop_front().unwrap_or(i % 5)).collect()))
    }
}

/// A real page in a browser of its own, without an account and without
/// sound: "site ADDRESS one / two". Nothing is counted, it is looked at.
fn site(address: &str, say: &str) {
    use skyrush2::mind::Mind;
    use skyrush2::mind::sense::{Order, Scene, Sense};
    let mut engine = Engine::start().unwrap();
    engine.tells = true;
    engine.ready().unwrap();
    let engine: Arc<dyn Mind> = Arc::new(engine);
    let b = Browser::open(&["--mute-audio".into(), "--autoplay-policy=no-user-gesture-required".into(), address.into()]);
    let eye = Arc::new(Eye::open().unwrap());
    eye.wake(true);
    std::thread::sleep(Duration::from_secs(9));
    for t in eye.fresh().things.iter().filter(|t| !t.frame).take(60) {
        println!("     {:?} {:?} {:?} {:?}", t.role, t.name.chars().take(60).collect::<String>(), t.state, t.at);
    }
    let log: Log = Arc::new(Mutex::new(vec!["watch 1".into()]));
    let (drawn, began): (Arc<Mutex<skyrush2::face::Look>>, _) = (Default::default(), Instant::now());
    let sheet = drawn.clone();
    let hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(move |a| sheet.lock().unwrap().aims(a, 0)));
    let out = move |o: Out| println!("     {:5.1} {o:?}", began.elapsed().as_secs_f32());
    let mut con = Conductor { dealt: String::new(), sight: eye.clone(), mind: engine.clone(), hand, opener: Box::new(Pages(0, b.1.clone())), sound: Hears::new(&log), ears: std::sync::mpsc::channel().1, asides: std::sync::mpsc::channel().1, talking: Default::default(), out: Box::new(out), home: "Z:/nobody".into(), read: Default::default(), course: Default::default(), last: None, was: None };
    for (i, say) in say.split(" / ").enumerate() {
        let scene = Scene { front: eye.fresh().window.title.clone(), before: con.course.lately(), ..Default::default() };
        let (sense, old) = (engine.sense(say, &scene), eye.fresh());
        println!("---- {say}: {sense:?}");
        if let Some(Sense::Do(o)) = sense {
            con.run(Order::of(say, &o));
        }
        std::thread::sleep(Duration::from_millis(700));
        if let (Some(dir), Some(p)) = (std::env::var_os("SKYRUSH_LOOK"), eye.picture()) {
            std::fs::write(std::path::Path::new(&dir).join(format!("site-{i}.jpg")), p).unwrap();
        }
        let w = eye.fresh();
        if w.window.title == old.window.title {
            println!("     new: {:?}", w.things.iter().filter(|t| !t.name.is_empty() && !old.things.iter().any(|o| o.name == t.name)).map(|t| (t.role, &t.name)).collect::<Vec<_>>());
        }
        println!("     sound: {:?}, player: {:?}", log.lock().unwrap(), w.things.iter().filter(|t| t.role == skyrush2::world::Role::Slider || t.name.contains("(k)") || t.name.contains("(m)")).map(|t| (&t.name, &t.state, t.at)).collect::<Vec<_>>());
    }
}

/// The whole program on the hidden desktop: spoken words go in, presses on a
/// page and pictures of the face come out.
fn whole(s: &mut Score, dir: &str, film: bool) {
    use skyrush2::app::{Parts, run};
    let (port, log) = serve();
    let b = Browser::open(&[format!("http://127.0.0.1:{port}/{}", if film { "clip" } else { "network" })]);
    let data = std::env::temp_dir().join(format!("sky2-whole-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("allowed"), "trial").unwrap();
    let sound: Arc<Mutex<std::collections::VecDeque<i16>>> = Default::default();
    let outs: Arc<Mutex<Vec<(Instant, Out)>>> = Default::default();
    let (room, to, at, pictures) = (sound.clone(), outs.clone(), data.clone(), dir.to_string());
    let inks: Arc<std::sync::atomic::AtomicU32> = Default::default();
    let drawn = inks.clone();
    let player = Hears::new(&log);
    std::thread::spawn(move || {
        let (last, n) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(0));
        let frames = std::cell::Cell::new((Instant::now(), 0u32));
        let seen = move |what: &str, c: &skyrush2::face::paint::Canvas| {
            if what == "ink" {
                drawn.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            if what == "bar" {
                let (t, k) = frames.get();
                frames.set((t, k + 1));
                if t.elapsed() > Duration::from_secs(10) {
                    println!("       {:.0} pictures a second", (k + 1) as f32 / t.elapsed().as_secs_f32());
                    frames.set((Instant::now(), 0));
                }
            }
            if what != "pointer" && last.get().elapsed() > Duration::from_millis(900) {
                last.set(Instant::now());
                n.set(n.get() + 1);
                let mut px = c.pixels();
                for p in px.as_chunks_mut::<4>().0 {
                    for k in 0..3 {
                        p[k] = (p[k] as u32 + 235 * (255 - p[3] as u32) / 255).min(255) as u8;
                    }
                }
                let _ = std::fs::write(format!("{pictures}/face-{:02}-{what}.jpg", n.get()), skyrush2::eye::picture::jpeg(&px, c.w as u32, c.h as u32).unwrap());
            }
        };
        let parts = Parts {
            body: Box::<Own>::default(),
            opener: Box::new(Pages(port, b.1.clone())),
            sound: player,
            source: Box::new(move || Box::new(Room(room.clone(), Instant::now(), 0))),
            home: "Z:/nobody".into(),
            data: at,
            esc: false,
            seen: Some(Box::new(seen)),
            told: Some(Box::new(move |o| {
                println!("       {o:?}");
                to.lock().unwrap().push((Instant::now(), o.clone()));
            })),
        };
        run(parts).unwrap();
    });
    let play = |name: &str| {
        let t = Tape::read(&std::path::PathBuf::from(format!("{}/pages/voice/{name}.wav", env!("CARGO_MANIFEST_DIR"))));
        let n = t.0.len() as u64 / 16;
        sound.lock().unwrap().extend(t.0);
        println!("---- {name}");
        std::thread::sleep(Duration::from_millis(n - 900));
    };
    let count = || outs.lock().unwrap().len();
    let until = |from: usize, longest: u64, is: &dyn Fn(&Out) -> bool| {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(longest) {
            if outs.lock().unwrap()[from..].iter().any(|o| is(&o.1)) {
                return Some(t.elapsed().as_millis());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    };
    let over = |o: &Out| matches!(o, Out::Done(_) | Out::Failed(_) | Out::Stopped);
    // Nothing new for two seconds after an end.
    let quiet = || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(40) && !outs.lock().unwrap().last().is_none_or(|o| over(&o.1) && o.0.elapsed() > Duration::from_secs(2)) {
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let diary = || std::fs::read_to_string(data.join("diary.txt")).unwrap_or_default();
    let t = Instant::now();
    while !diary().contains("mind:") && t.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("     ready after {:.1} s", t.elapsed().as_secs_f32());
    std::thread::sleep(Duration::from_secs(7));

    // The owner's evening with a video, as it was spoken.
    if film {
        let log = || log.lock().unwrap().clone();
        let since = |n: usize| outs.lock().unwrap()[n..].iter().map(|o| o.1.clone()).collect::<Vec<_>>();
        play("pause");
        let t = until(0, 12, &over);
        s.check("a film is paused", t.is_some() && log() == ["paused"], (log(), since(0)));
        let n = count();
        play("nopause");
        until(n, 8, &over);
        quiet();
        s.check("said again it rests, and is not started", log() == ["paused"], (log(), since(n)));
        let n = count();
        play("emblem");
        let t = until(n, 12, &|o| matches!(o, Out::Shows(_, at) if at.len() == 1));
        quiet();
        s.check("where is the logo: it is shown", t.is_some(), since(n));
        let n = count();
        play("again");
        let t = until(n, 12, &|o| matches!(o, Out::Shows(_, at) if at.len() == 1));
        quiet();
        s.check("do it again: the same once more", t.is_some(), since(n));
        let n = count();
        play("remove");
        let t = until(n, 10, &|o| matches!(o, Out::Done(d) if d == "Wiped away"));
        s.check("the drawing goes when told", t.is_some(), since(n));
        std::thread::sleep(Duration::from_secs(2));
        let n = count();
        play("puzzle");
        std::thread::sleep(Duration::from_secs(4));
        s.check("a word without sense starts nothing", !since(n).iter().any(|o| matches!(o, Out::Task(_) | Out::Doing(_))), since(n));
        let n = count();
        play("village");
        let t = until(n, 14, &|o| matches!(o, Out::Task(_)));
        play("resume");
        let now = until(n, 6, &|o| matches!(o, Out::Added(_)));
        let ends = since(n).iter().any(over);
        s.check("a film goes on while Sky still draws", t.is_some() && now.is_some() && log() == ["paused", "played"] && !ends, (log(), since(n)));
        quiet();
        for l in diary().lines().filter(|l| ["Heard", "Task(", "Asked", "Added", "That was"].iter().any(|w| l.contains(w))) {
            println!("     {}", l.chars().take(230).collect::<String>());
        }
        let _ = std::fs::remove_dir_all(&data);
        return;
    }

    play("other");
    std::thread::sleep(Duration::from_millis(2500));
    s.check("words that are not for it are left alone", count() == 0, outs.lock().unwrap().clone());

    let n = count();
    play("lina");
    let began = until(n, 8, &|o| matches!(o, Out::Task(_)));
    println!("     the task begins {began:?} ms after the last word");
    play("theo");
    std::thread::sleep(Duration::from_millis(2500));
    quiet();
    let l = log.lock().unwrap().clone();
    s.check("called by name, and what is added while it works belongs to it", began.is_some() && l.contains(&"connect Lina Hart".into()) && l.contains(&"connect Theo Brandt".into()) && l.iter().filter(|x| x.starts_with("connect")).count() == 2, &l);

    let n = count();
    play("half");
    play("rest");
    until(n, 40, &over);
    quiet();
    let l = log.lock().unwrap().clone();
    s.check("a sentence with a pause in it is one task", l.contains(&"connect Omar Vale".into()) && l.iter().filter(|x| x.starts_with("connect")).count() == 3, &l);

    // Called once, it goes on listening: the next words need no name.
    play("sky");
    std::thread::sleep(Duration::from_secs(9));
    let n = count();
    play("follow");
    until(n, 30, &over);
    quiet();
    let l = log.lock().unwrap().clone();
    s.check("called, a pause, then an order without its name", l.contains(&"connect Sam Osei".into()), &l);

    std::thread::sleep(Duration::from_secs(8));
    let n = count();
    play("sketch");
    play("circle");
    until(n, 30, &|o| matches!(o, Out::Done(_)));
    quiet();
    let own = outs.lock().unwrap()[n..].iter().filter(|o| matches!(o.1, Out::Done(_))).count();
    s.check("the next one too, cut in two by a breath: one drawing over the screen", own == 1 && inks.load(std::sync::atomic::Ordering::SeqCst) > 5, "see the diary");
    for l in diary().lines().filter(|l| l.contains("Heard") || l.contains("Task(") || l.contains("Called") || l.contains("Asleep")) {
        println!("     {}", l.chars().take(230).collect::<String>());
    }

    std::thread::sleep(Duration::from_secs(1));
    let n = count();
    play("clear");
    let t = until(n, 15, &|o| matches!(o, Out::Done(d) if d == "Wiped away"));
    s.check("and the drawing is wiped away when told", t.is_some(), outs.lock().unwrap()[n..].iter().map(|o| o.1.clone()).collect::<Vec<_>>());

    let n = count();
    play("every");
    until(n, 8, &|o| matches!(o, Out::Thinking));
    play("stop");
    let t = until(n, 12, &|o| matches!(o, Out::Stopped));
    println!("     it stands still {t:?} ms after the word");
    s.check("stop ends it", t.is_some(), outs.lock().unwrap()[n..].iter().map(|o| o.1.clone()).collect::<Vec<_>>());
    std::thread::sleep(Duration::from_secs(4));
    let _ = std::fs::remove_dir_all(&data);
}

/// A program of Windows that is no browser: read, written in and pressed.
fn classic(s: &mut Score) {
    let mut c = Command::new("C:/Windows/System32/charmap.exe").spawn().unwrap();
    let eye = Arc::new(Eye::open().unwrap());
    eye.wake(true);
    let began = Instant::now();
    let w = loop {
        let w = eye.fresh();
        if w.things.iter().any(|t| t.name.contains("Copy")) || began.elapsed() > Duration::from_secs(10) {
            break w;
        }
    };
    for t in w.things.iter().take(24) {
        println!("     {:?} {:?} ={:?} {}", t.role, t.name, t.value, if t.enabled { "" } else { "grey" });
    }
    let mut hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(|_| {}));
    let field = w.things.iter().find(|t| t.role == skyrush2::world::Role::Field && t.name.contains("to copy")).map(|t| Mark::of(t, &w));
    let r = field.as_ref().map(|f| hand.write(f, "Sky سماء 2", false));
    let w = eye.fresh();
    s.check("a classic program is written in", w.things.iter().any(|t| t.value.contains("Sky سماء 2")), (&r, w.things.iter().map(|t| (&t.name, &t.value)).collect::<Vec<_>>()));
    let copy = w.things.iter().find(|t| t.name == "Advanced view").map(|t| Mark::of(t, &w));
    let n = w.things.len();
    let r = copy.as_ref().map(|m| hand.press(m, "press advanced view", false));
    std::thread::sleep(Duration::from_millis(300));
    s.check("and its box is pressed", eye.fresh().things.len() != n && matches!(r, Some(Ok(_))), &r);
    let _ = c.kill();
}

/// The first start: before "Allow" nothing hears, looks or thinks; then the
/// text box takes a request.
fn first(s: &mut Score) {
    use skyrush2::app::{Parts, run};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    let (port, log) = serve();
    let b = Browser::open(&[format!("http://127.0.0.1:{port}/network")]);
    let data = std::env::temp_dir().join(format!("sky2-first-{}", std::process::id()));
    let opened = Arc::new(AtomicBool::new(false));
    let outs: Arc<Mutex<Vec<Out>>> = Default::default();
    let card = Arc::new(Mutex::new((0, 0)));
    let (at, o, to, size) = (data.clone(), opened.clone(), outs.clone(), card.clone());
    let player = Hears::new(&log);
    std::thread::spawn(move || {
        let parts = Parts {
            body: Box::<Own>::default(),
            opener: Box::new(Pages(port, b.1.clone())),
            sound: player,
            source: Box::new(move || {
                o.store(true, std::sync::atomic::Ordering::SeqCst);
                Box::new(Room(Default::default(), Instant::now(), 0))
            }),
            home: "Z:/nobody".into(),
            data: at,
            esc: false,
            seen: Some(Box::new(move |what, c| {
                if what == "card" {
                    *size.lock().unwrap() = (c.w, c.h);
                }
            })),
            told: Some(Box::new(move |x| to.lock().unwrap().push(x.clone()))),
        };
        run(parts).unwrap();
    });
    std::thread::sleep(Duration::from_secs(5));
    let calm = !opened.load(std::sync::atomic::Ordering::SeqCst) && !data.join("diary.txt").exists() && !data.join("allowed").exists();
    s.check("before it is allowed nothing is started", calm, ());
    // The windows of the program, newest first: the card is the last made.
    let mut all = Vec::new();
    let mut h = None;
    // SAFETY: plain questions and messages without pointers.
    unsafe {
        while let Ok(x) = FindWindowExW(None, h, w!("SkyRush2"), None) {
            all.push(x);
            h = Some(x);
        }
        let (cw, _) = *card.lock().unwrap();
        let mine = all.iter().copied().find(|x| IsWindowVisible(*x).as_bool()).unwrap();
        let scale = cw as f32 / (skyrush2::face::paint::CARD.0 + 2.0 * skyrush2::face::paint::GLOW);
        let b = skyrush2::face::paint::card_button(0);
        let (x, y) = (((b.0 + 40.0) * scale) as isize, ((b.1 + 15.0) * scale) as isize);
        PostMessageW(Some(mine), WM_LBUTTONUP, WPARAM(0), LPARAM((y << 16) | x)).unwrap();
        let t = Instant::now();
        while !std::fs::read_to_string(data.join("diary.txt")).unwrap_or_default().contains("mind:") && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(1500));
        s.check("after \"Allow\" it starts", data.join("allowed").exists() && opened.load(std::sync::atomic::Ordering::SeqCst), ());
        // A press on the capsule opens the text box.
        let bar = all.iter().copied().find(|x| *x != mine && IsWindowVisible(*x).as_bool()).unwrap();
        PostMessageW(Some(bar), WM_LBUTTONDOWN, WPARAM(0), LPARAM((40 << 16) | 200)).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        for c in "connect with Lina Harx\u{8}t\r".encode_utf16() {
            PostMessageW(Some(bar), WM_CHAR, WPARAM(c as usize), LPARAM(0)).unwrap();
        }
    }
    let t = Instant::now();
    while !outs.lock().unwrap().iter().any(|o| matches!(o, Out::Done(_) | Out::Failed(_))) && t.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(500));
    s.check("a written request is done", *log.lock().unwrap() == ["connect Lina Hart"], (&log, &outs));
    let _ = std::fs::remove_dir_all(&data);
}

/// Draws the program's icon into one file with all its sizes.
fn icon(path: &str) {
    let p = skyrush2::face::paint::Painter::new().unwrap();
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let (mut head, mut body) = (vec![0u8, 0, 1, 0, sizes.len() as u8, 0], Vec::<u8>::new());
    for n in sizes {
        let px = p.icon(n as i32).unwrap().pixels();
        let mut one: Vec<u8> = Vec::new();
        one.extend(40u32.to_le_bytes());
        one.extend(n.to_le_bytes());
        one.extend((n * 2).to_le_bytes());
        one.extend([1, 0, 32, 0]);
        one.extend([0u8; 24]);
        for row in px.chunks((n * 4) as usize).rev() {
            for c in row.as_chunks::<4>().0 {
                // Icons keep colours that are not multiplied by their alpha.
                let whole = |v: u8| if c[3] == 0 { 0 } else { (v as u32 * 255 / c[3] as u32).min(255) as u8 };
                one.extend([whole(c[0]), whole(c[1]), whole(c[2]), c[3]]);
            }
        }
        one.extend(vec![0u8; (n.div_ceil(32) * 4 * n) as usize]);
        head.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        head.extend((one.len() as u32).to_le_bytes());
        head.extend((6 + 16 * sizes.len() as u32 + body.len() as u32).to_le_bytes());
        body.extend(one);
    }
    head.extend(body);
    std::fs::write(path, head).unwrap();
}

/// Is it understood what was meant? Heard sentences and what they are.
fn sense(s: &mut Score) {
    use skyrush2::mind::Mind;
    use skyrush2::mind::sense::{Quick, Scene, Sense};
    let engine = Engine::start().unwrap();
    engine.ready().unwrap();
    let t = Instant::now();
    println!("     {} with {} tokens", engine.name, engine.room);
    let page = |slim| {
        let all = skyrush2::mind::sense::messages("", &Scene::default(), slim);
        engine.tokens(&all.as_array().unwrap().iter().map(|m| format!("<|im_start|>user\n{}<|im_end|>\n", m["content"].as_str().unwrap())).collect::<String>())
    };
    let (full, slim) = (page(false), page(true));
    println!("     the page of the sense: {full} tokens, slim {slim}; the rules of the plan: {}", engine.tokens(skyrush2::mind::page::RULES));
    // 220 for the answer, 250 for what is told of the screen.
    assert!(full + 470 <= skyrush2::mind::engine::SENSE && slim + 470 <= skyrush2::mind::engine::SENSE_SLIM, "the page of the sense is too long");
    let _ = engine.sense("hello", &Scene::default());
    println!("     first one: {} ms", t.elapsed().as_millis());
    let mut times = Vec::new();
    let all = std::fs::read_to_string(format!("{}/pages/heard.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let (mut front, mut work, mut before, mut asked) = (String::new(), String::new(), Vec::new(), String::new());
    for l in all.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        if let Some(r) = l.strip_prefix("@ ") {
            let mut p = r.split('|').map(|x| x.trim().to_string());
            front = p.next().unwrap_or_default();
            work = p.next().unwrap_or_default();
            before = p.next().filter(|b| !b.is_empty()).map(|b| b.split(" ; ").map(String::from).collect()).unwrap_or_default();
            asked = p.next().unwrap_or_default();
            continue;
        }
        let (want, heard) = l.split_once(" = ").unwrap();
        let scene = Scene { front: front.clone(), others: vec!["ChatGPT".into(), "Feed | LinkedIn - Google Chrome".into(), "report.docx - Word".into()], work: work.clone(), before: before.clone(), asked: asked.clone() };
        let t = Instant::now();
        let got = engine.sense(heard, &scene);
        times.push(t.elapsed().as_millis() as u32);
        let line = match &got {
            None => "-".to_string(),
            Some(Sense::Nothing) => "nothing".into(),
            Some(Sense::Stop) => "stop".into(),
            Some(Sense::Talk(t)) => format!("talk {t}"),
            Some(Sense::Note) => "note".into(),
            Some(Sense::More(t)) => format!("more {t}"),
            Some(Sense::Do(o)) => {
                let one = |q: &Quick| match q {
                    Quick::Scroll { down, slowly: false } => format!("scroll {} once", if *down { "down" } else { "up" }),
                    Quick::Do(_) => format!("do {}", q.line()),
                    q => q.line().replace('"', ""),
                };
                let mut all: Vec<String> = o.steps.iter().map(one).collect();
                all.extend((!o.task.is_empty()).then(|| format!("task {}", o.task)));
                if o.instead { format!("instead {}", all.join(" & ")) } else { all.join(" & ") }
            }
        };
        // "task search+japan/talk": one of these kinds, and these words in it.
        let low = line.to_lowercase();
        // "open youtube & search ram": these orders after each other.
        let plain = low.strip_prefix("instead ").filter(|_| !want.contains("instead")).unwrap_or(&low);
        let ok = want.split('/').any(|w| {
            let (parts, got): (Vec<&str>, Vec<&str>) = (w.split(" & ").collect(), plain.split(" & ").collect());
            parts.len() == got.len() && parts.iter().zip(&got).all(|(w, g)| {
                let mut p = w.trim().split([' ', '+']);
                g.split(' ').next() == p.next() && p.all(|x| g.contains(&x.to_lowercase()))
            })
        });
        s.check(&format!("{heard}  ->  {line}"), ok, want);
    }
    times.sort();
    println!("     middle {} ms, slowest {} ms", times[times.len() / 2], times[times.len() - 1]);
}

/// A window of somebody else that always lies on top, over the buttons of
/// another one: the owner's screen has such a thing.
fn cover(at: skyrush2::world::Rect) {
    std::thread::spawn(move || {
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::w;
        // SAFETY: a plain window of Windows' own class on this thread.
        unsafe {
            let _ = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!("cover"), WS_POPUP | WS_VISIBLE, at.x, at.y, at.w, at.h, None, None, None, None).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        }
    });
}

/// The owner has another window in front meanwhile, over the one the work is
/// in: the work goes on where it began.
fn behind(s: &mut Score) {
    let of = |l: &Log| l.lock().unwrap().clone();
    use skyrush2::eye::windows as win;
    let (port, log) = serve();
    let _b = Browser::open(&[format!("http://127.0.0.1:{port}/moving")]);
    let eye = Arc::new(Eye::open().unwrap());
    eye.wake(true);
    wait_for(&eye, "Runner");
    win::begin(true);
    let mine = eye.fresh().window.handle;
    let mut c = Command::new("C:/Windows/System32/charmap.exe").spawn().unwrap();
    let t = Instant::now();
    let other = loop {
        let w = win::seen().unwrap();
        if let Some(o) = w.others.iter().find(|o| o.app.contains("Character") || o.title.contains("Character")) {
            break o.handle;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no second window");
        std::thread::sleep(Duration::from_millis(50));
    };
    // SAFETY: a window of the hidden desktop.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::*;
        SetWindowPos(win::hwnd(other), Some(HWND_TOPMOST), 20, 20, 1300, 900, Default::default()).unwrap();
    }
    std::thread::sleep(Duration::from_millis(300));
    s.check("the work stays in its window", eye.fresh().window.handle == mine, eye.fresh().window.title.clone());
    let mut hand = Hand::new(Box::<Own>::default(), eye.clone(), Arc::new(AtomicBool::new(false)), Box::new(|_| {}));
    let m = mark(&eye.fresh(), "Jump");
    let r = hand.press(&m, "jump", false);
    std::thread::sleep(Duration::from_millis(900));
    s.check("a button behind another window is pressed", of(&log).iter().any(|l| l == "jump"), (&r, of(&log)));
    let m = mark(&eye.fresh(), "Name");
    let r = hand.write(&m, "behind مرحبا", false);
    std::thread::sleep(Duration::from_millis(150));
    s.check("and a field is written in", of(&log).iter().any(|l| l == "name behind مرحبا"), (&r, of(&log)));
    let _ = c.kill();
    win::begin(false);
}

/// What the owner said on the first day and what went wrong with it, written
/// into the text box of the whole program.
fn owner(s: &mut Score) {
    use skyrush2::app::{Parts, run};
    use skyrush2::eye::windows as win;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;
    let (port, log) = serve();
    let b = Browser::open(&[format!("http://127.0.0.1:{port}/long"), format!("http://127.0.0.1:{port}/network"), format!("http://127.0.0.1:{port}/chat")]);
    let mut c = Command::new("C:/Windows/System32/charmap.exe").spawn().unwrap();
    let data = std::env::temp_dir().join(format!("sky2-owner-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("allowed"), "trial").unwrap();
    let outs: Arc<Mutex<Vec<(Instant, Out)>>> = Default::default();
    let (at, to, home) = (data.clone(), outs.clone(), b.1.clone());
    let began = Instant::now();
    std::thread::spawn(move || {
        let parts = Parts {
            body: Box::<Own>::default(),
            opener: Box::new(Sites(home, port)),
            sound: Box::new(skyrush2::hand::sound::Silence),
            source: Box::new(move || Box::new(Room(Default::default(), Instant::now(), 0))),
            home: "Z:/nobody".into(),
            data: at,
            esc: false,
            seen: None,
            told: Some(Box::new(move |o| {
                println!("       {:5.1} {o:?}", began.elapsed().as_secs_f32());
                to.lock().unwrap().push((Instant::now(), o.clone()));
            })),
        };
        run(parts).unwrap();
    });
    let diary = || std::fs::read_to_string(data.join("diary.txt")).unwrap_or_default();
    while !diary().contains("mind:") && began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(900));
    println!("     ready after {:.1} s", began.elapsed().as_secs_f32());
    // SAFETY: a look for the windows of this very program.
    let bar = unsafe {
        let (mut all, mut h) = (Vec::new(), None);
        while let Ok(x) = FindWindowExW(None, h, w!("SkyRush2"), None) {
            all.push(x);
            h = Some(x);
        }
        // The first one that was made: the last in the row.
        all.iter().copied().find(|x| IsWindowVisible(*x).as_bool()).unwrap_or(all[0]).0 as isize
    };
    let write = |words: &str| {
        println!("---- {words}");
        // SAFETY: messages without pointers.
        unsafe {
            PostMessageW(Some(win::hwnd(bar)), WM_LBUTTONDOWN, WPARAM(0), LPARAM((40 << 16) | 100)).unwrap();
            std::thread::sleep(Duration::from_millis(120));
            for c in format!("{words}\r").encode_utf16() {
                PostMessageW(Some(win::hwnd(bar)), WM_CHAR, WPARAM(c as usize), LPARAM(0)).unwrap();
            }
        }
        (outs.lock().unwrap().len(), Instant::now())
    };
    let over = |o: &Out| matches!(o, Out::Done(_) | Out::Failed(_) | Out::Stopped | Out::Talk(_));
    let until = |from: &(usize, Instant), longest: u64, is: &dyn Fn(&Out) -> bool| {
        while from.1.elapsed() < Duration::from_secs(longest) {
            if let Some(o) = outs.lock().unwrap()[from.0..].iter().find(|o| is(&o.1)) {
                println!("       after {:.2} s", (o.0 - from.1).as_secs_f32());
                return Some(o.1.clone());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    };
    let since = |from: &(usize, Instant)| outs.lock().unwrap()[from.0..].iter().map(|o| o.1.clone()).collect::<Vec<_>>();
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let titles = || win::seen().map(|x| (x.front.title, x.others.into_iter().map(|o| (o.handle, o.title)).collect::<Vec<_>>())).unwrap();
    let last = || log.lock().unwrap().last().cloned().unwrap_or_default();

    let n = write("Hawario.");
    let e = until(&n, 8, &over);
    s.check("a greeting is answered and nothing is pressed", matches!(e, Some(Out::Talk(_))) && log.lock().unwrap().is_empty(), since(&n));

    let n = write("Okay, go to, uh, LinkedIn, go.");
    until(&n, 12, &over);
    wait(300);
    s.check("go to a page that is open", titles().0.contains("LinkedIn") || titles().1.iter().any(|t| t.1.contains("LinkedIn")), titles());

    let n = write("connect with everybody here");
    until(&n, 5, &|o| matches!(o, Out::Doing(_)));
    write("Fuck, misericordia.");
    until(&n, 30, &over);
    wait(300);
    let l = log.lock().unwrap().iter().filter(|x| x.starts_with("connect")).count();
    s.check("a curse in the middle changes nothing", l == 5, (&log, since(&n)));

    let n = write("Can you go to the Long read tab?");
    until(&n, 12, &over);
    let n = write("Okay, I want to scroll down slowly.");
    until(&n, 6, &|o| matches!(o, Out::Doing(_)));
    wait(2500);
    let a = last();
    let n2 = write("Stop scrolling!");
    let e = until(&n2, 5, &over);
    wait(700);
    let b1 = last();
    wait(900);
    s.check("it scrolls slowly until it is told to stop", a.starts_with("y ") && a[2..].parse::<u32>().is_ok_and(|y| (120..1500).contains(&y)) && e == Some(Out::Stopped) && last() == b1, (a, b1, last(), e));

    let n = write("scroll down slowly");
    until(&n, 6, &|o| matches!(o, Out::Doing(_)));
    wait(800);
    let n = write("Okay, go to YouTube.");
    let e = until(&n, 15, &|o| matches!(o, Out::Done(_) | Out::Failed(_)));
    wait(500);
    s.check("a new order takes the place of the old one", matches!(e, Some(Out::Done(_))) && titles().0.contains("Moving"), (titles(), since(&n)));

    let map = titles().1.iter().find(|t| t.1.contains("Character")).map(|t| t.0).unwrap_or_default();
    let r = win::place(win::hwnd(map));
    cover(skyrush2::world::Rect::new(r.x + r.w - 220, r.y - 4, 230, 60));
    wait(300);
    let n = write("can you minimize the window of the Character Map?");
    until(&n, 10, &over);
    // SAFETY: a plain question.
    s.check("a window is minimized though something lies over its buttons", unsafe { IsIconic(win::hwnd(map)) }.as_bool(), since(&n));
    let n = write("Close the Character Map.");
    until(&n, 10, &over);
    wait(400);
    s.check("and closed", c.try_wait().unwrap().is_some(), since(&n));

    let n = write("close ChatGPT, I mean the LinkedIn page");
    until(&n, 12, &over);
    wait(500);
    let left = win::seen().unwrap();
    s.check("one page is closed and the browser stays", left.front.app.contains("Edge") && !log.lock().unwrap().iter().any(|x| x.starts_with("sent")), (left.front.title, since(&n)));
    println!("{}", diary().lines().filter(|l| l.contains("Heard")).map(|l| l[11..].to_string()).collect::<Vec<_>>().join("\n"));
    let _ = c.kill();
    let _ = std::fs::remove_dir_all(&data);
}

/// Opens pages of the trial in the browser that is there already.
struct Sites(std::path::PathBuf, u16);
impl Opener for Sites {
    fn start(&mut self, what: &str) -> Result<(), String> {
        let page = if what.contains("youtube") { "moving" } else { return Err(format!("in a trial nothing real is opened ({what})")) };
        let exe = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"];
        let exe = exe.iter().find(|p| std::path::Path::new(p).exists()).ok_or("Edge")?;
        Command::new(exe).arg(format!("--user-data-dir={}", self.0.display())).arg(format!("http://127.0.0.1:{}/{page}", self.1)).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    fn bring(&mut self, h: isize) -> bool {
        Pages(0, Default::default()).bring(h)
    }
    fn programs(&mut self) -> &[(String, String)] {
        &[]
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut s = Score(0, 0);
    // The same pixels as the program has.
    // SAFETY: a plain setting, before any window is made.
    let _ = unsafe { windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    match args.first().map(String::as_str) {
        Some("hand") => hand(&mut s),
        Some("tools") => tools(&mut s),
        Some("sense") => sense(&mut s),
        Some("behind") => behind(&mut s),
        Some("owner") => owner(&mut s),
        Some("icon") => icon(args.get(1).map_or("sky.ico", String::as_str)),
        Some("first") => first(&mut s),
        Some("classic") => classic(&mut s),
        Some("chosen") => chosen(&mut s, args.get(1).map_or(".", String::as_str)),
        Some("whole") => whole(&mut s, args.get(1).map_or(".", String::as_str), false),
        Some("site") => site(&args[1], &args[2]),
        Some("film") => whole(&mut s, args.get(1).map_or(".", String::as_str), true),
        Some("look") => look(args.get(1).map_or(".", String::as_str)),
        Some("ear") => ear(&mut s, args.get(1).map_or("tests/fixtures/voice", String::as_str)),
        Some("tasks") => tasks(&mut s, &args[1..]),
        _ => println!("trial hand | tasks [name…]"),
    }
    println!("{} right, {} wrong", s.0, s.1);
    std::process::exit(if s.1 == 0 { 0 } else { 1 });
}
