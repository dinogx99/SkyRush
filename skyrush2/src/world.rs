//! What the eye sees: the things in the front window, each with an identity
//! that stays the same while the window changes. Pure, so that every rule
//! about finding a thing again is tested without a screen.

use crate::words::{fold, tokens};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    /// This much larger on every side.
    pub fn grown(&self, by: i32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2 * by, self.h + 2 * by)
    }
    pub fn touches(&self, o: &Rect) -> bool {
        !self.meet(o).empty()
    }
    pub fn middle(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    /// The smallest that holds both.
    pub fn with(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, (self.x + self.w).max(o.x + o.w) - x, (self.y + self.h).max(o.y + o.h) - y)
    }
    pub fn empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn meet(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = ((self.x + self.w).min(o.x + o.w), (self.y + self.h).min(o.y + o.h));
        Rect::new(x, y, (r - x).max(0), (b - y).max(0))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Role {
    #[default]
    Button,
    Link,
    Field,
    Tab,
    Menu,
    Row,
    Check,
    Radio,
    Choice,
    Slider,
    Text,
    Picture,
    Page,
}

impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Button => "button",
            Role::Link => "link",
            Role::Field => "field",
            Role::Tab => "tab",
            Role::Menu => "menu",
            Role::Row => "row",
            Role::Check => "checkbox",
            Role::Radio => "radio",
            Role::Choice => "choice",
            Role::Slider => "slider",
            Role::Text => "text",
            Role::Picture => "picture",
            Role::Page => "page",
        }
    }
    /// Something one presses or writes in.
    pub fn acts(self) -> bool {
        !matches!(self, Role::Text | Role::Picture | Role::Page)
    }
}

/// One thing on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    /// Windows' own id of it: the same as long as it exists. 0: none.
    pub id: u64,
    pub role: Role,
    pub name: String,
    /// What stands in a field.
    pub value: String,
    /// "on", "off", "selected", "open", "closed", a slider's number.
    pub state: String,
    pub enabled: bool,
    pub secret: bool,
    /// On the screen, in pixels; only the part that is seen.
    pub at: Rect,
    /// It stands in this dialog.
    pub dialog: String,
    /// It belongs to the browser or the program, not to the page in it.
    pub frame: bool,
}

impl Thing {
    pub fn new(role: Role, name: &str, at: Rect) -> Thing {
        Thing {
            id: 0,
            role,
            name: name.into(),
            value: String::new(),
            state: String::new(),
            enabled: true,
            secret: false,
            at,
            dialog: String::new(),
            frame: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Window {
    pub handle: isize,
    pub title: String,
    /// The program's own name: "Google Chrome", not "chrome.exe".
    pub app: String,
    pub exe: String,
    pub at: Rect,
    /// Minimized: open, but nothing of it is seen.
    pub away: bool,
}

impl Window {
    /// A place over its page, not over a list at its side.
    pub fn page(&self) -> (i32, i32) {
        (self.at.x + self.at.w / 2, self.at.y + self.at.h * 6 / 10)
    }
}

/// The front window as it is now. `seq` grows with every change.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub seq: u64,
    pub window: Window,
    pub things: Vec<Thing>,
    /// The other windows that are open, the last used first.
    pub others: Vec<Window>,
    /// Part of the page above and below what is seen, in percent.
    pub above: u8,
    pub below: u8,
    /// When it last changed, in ms of the program's clock.
    pub changed: u64,
}

/// A thing as the mind meant it: enough to find it again, or to know that it
/// is gone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mark {
    pub id: u64,
    pub role: Role,
    pub name: String,
    pub at: Rect,
    pub dialog: String,
    pub window: isize,
}

impl Mark {
    pub fn of(t: &Thing, w: &World) -> Mark {
        Mark { id: t.id, role: t.role, name: t.name.clone(), at: t.at, dialog: t.dialog.clone(), window: w.window.handle }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Found<'a> {
    Here(&'a Thing),
    /// Several look the same and nothing tells which was meant.
    Unclear(usize),
    Gone,
}

fn far(a: &Rect, b: &Rect) -> i64 {
    let ((ax, ay), (bx, by)) = (a.middle(), b.middle());
    let (dx, dy) = ((ax - bx) as i64, (ay - by) as i64);
    dx * dx + dy * dy
}

/// A picture and the title under it lead to the same page: links with one
/// long name. "Open" or "More" twice are not that.
pub fn twins(all: &[&Thing]) -> bool {
    all.iter().all(|t| t.role == Role::Link && t.name.chars().count() > 12 && t.name == all[0].name)
}

impl World {
    /// The same thing in the window as it is now. Its id alone is not enough:
    /// a list that moves gives the id of one row to the next one, so the name
    /// has to be right too, except for a field and for a thing that is set
    /// (a "Play" button is "Pause" after the press, and then it is not the
    /// thing that was meant).
    pub fn find(&self, m: &Mark) -> Found<'_> {
        if m.window != 0 && m.window != self.window.handle {
            return Found::Gone;
        }
        let same = |t: &&Thing| t.role == m.role && (t.role == Role::Field || fold(&t.name) == fold(&m.name));
        if m.id != 0 && let Some(t) = self.things.iter().find(|t| t.id == m.id).filter(same) {
            return Found::Here(t);
        }
        let mut all: Vec<&Thing> = self.things.iter().filter(|t| same(t) && t.dialog == m.dialog).collect();
        if m.role == Role::Field && !m.name.is_empty() {
            all.retain(|t| fold(&t.name) == fold(&m.name));
        }
        match all.len() {
            0 => Found::Gone,
            1 => Found::Here(all[0]),
            n => {
                // Twenty "Add to basket": the page was redrawn and the ids are
                // new. Only one that stands where it stood is the one.
                all.sort_by_key(|t| far(&t.at, &m.at));
                let (near, next) = (far(&all[0].at, &m.at), far(&all[1].at, &m.at));
                let reach = (m.at.h.max(16) as i64).pow(2);
                if (near <= reach && next > near * 4) || twins(&all) { Found::Here(all[0]) } else { Found::Unclear(n) }
            }
        }
    }

    /// The one thing that has exactly this name, a text too. None: nothing
    /// is called so, or several are.
    pub fn called(&self, said: &str) -> Option<&Thing> {
        let (want, kind) = (fold(&strip_kind(said)), kind_in(said));
        let mut all: Vec<&Thing> = self.things.iter().filter(|t| !want.is_empty() && !t.at.empty() && fold(&t.name) == want).collect();
        if let Some(k) = kind.filter(|k| all.iter().any(|t| t.role == *k)) {
            all.retain(|t| t.role == k);
        }
        // A link and the text in it, one upon the other, are one thing.
        let first = all.first()?;
        all.iter().all(|t| t.at.holds(first.at.middle().0, first.at.middle().1)).then_some(first)
    }

    /// The thing a step calls by its name: "Send", "the Send button".
    pub fn named(&self, said: &str) -> Found<'_> {
        let want = fold(&strip_kind(said));
        if want.is_empty() {
            return Found::Gone;
        }
        let words = tokens(&want);
        let mut best: Vec<(u8, &Thing)> = Vec::new();
        for t in self.things.iter().filter(|t| t.role.acts() && t.enabled) {
            let name = fold(&t.name);
            let rank = if name == want {
                0
            } else if tokens(&name).starts_with(&words) {
                1
            } else if words.iter().all(|w| tokens(&name).contains(w)) {
                2
            } else {
                continue;
            };
            best.push((rank, t));
        }
        let Some(top) = best.iter().map(|b| b.0).min() else { return Found::Gone };
        best.retain(|b| b.0 == top);
        // A dialog stands before all the rest of the window.
        if best.iter().any(|b| !b.1.dialog.is_empty()) {
            best.retain(|b| !b.1.dialog.is_empty());
        }
        if let Some(kind) = kind_in(said)
            && best.iter().any(|b| b.1.role == kind)
        {
            best.retain(|b| b.1.role == kind);
        }
        // A row and the checkbox in it with the same name: what is in the row
        // is what does something.
        let within = |row: &Thing| best.iter().any(|(_, o)| o.role != Role::Row && row.at.holds(o.at.middle().0, o.at.middle().1));
        let rows: Vec<u64> = best.iter().filter(|b| b.1.role == Role::Row && within(b.1)).map(|b| b.1.id).collect();
        best.retain(|b| !rows.contains(&b.1.id));
        // A link and the button in it, one upon the other, are one thing.
        let first = best[0].1;
        if best.iter().all(|b| b.1.at.holds(first.at.middle().0, first.at.middle().1)) {
            return Found::Here(best.last().unwrap().1);
        }
        if best.len() == 1 || twins(&best.iter().map(|b| b.1).collect::<Vec<_>>()) { Found::Here(first) } else { Found::Unclear(best.len()) }
    }

    /// The browser's bar with the address of the page.
    pub fn bar(&self) -> Option<&Thing> {
        let bars = self.things.iter().filter(|t| t.frame && t.role == Role::Field);
        bars.min_by_key(|t| (!["address", "العنوان", "العناوين", "عنوان", "adresse"].iter().any(|w| fold(&t.name).contains(&fold(w))), -t.at.w))
    }

    /// The address of the page in front, without "https://"; empty when it
    /// is no page or the bar is being written in.
    pub fn address(&self) -> String {
        let v = self.bar().map(|t| t.value.trim()).unwrap_or("");
        let v = v.strip_prefix("https://").or_else(|| v.strip_prefix("http://")).unwrap_or(v);
        let host = v.split(['/', '?', '#']).next().unwrap_or("");
        if v.contains(' ') || !(host.contains('.') || host.starts_with("localhost")) { String::new() } else { v.into() }
    }

    /// The field where one searches in this page or program: the uppermost.
    pub fn search(&self) -> Option<&Thing> {
        const WORDS: [&str; 12] = ["search", "find", "بحث", "البحث", "ابحث", "recherche", "rechercher", "buscar", "suche", "suchen", "cerca", "ara"];
        let named = |t: &&Thing| crate::words::has(&fold(&t.name), &WORDS);
        self.things.iter().filter(|t| t.enabled && !t.secret && !t.frame && matches!(t.role, Role::Field | Role::Choice)).filter(named).min_by_key(|t| t.at.y)
    }

    /// This thing and all of its kind: "Invite A to connect", "Invite B to connect".
    pub fn kin(&self, m: &Mark) -> Vec<Mark> {
        (self.things.iter())
            .filter(|t| t.role == m.role && t.enabled && alike(&t.name, &m.name))
            .map(|t| Mark::of(t, self))
            .collect()
    }

    /// The things that stand in a row or under each other like the cards of a
    /// shelf, in the order of the page: videos, results, products. They are
    /// known by one size, or by one edge and even gaps; the shelf that fills
    /// most is meant. Empty when it is not sure: then the mind looks itself.
    /// `side`: only the left (false) or the right (true) half.
    pub fn shelf(&self, button: bool, side: Option<bool>) -> Vec<&Thing> {
        let half = self.window.at.x + self.window.at.w / 2;
        let all: Vec<&Thing> = (self.things.iter())
            .filter(|t| !t.frame && t.enabled && !t.at.empty() && t.name.chars().count() > 3 && if button { t.role == Role::Button } else { matches!(t.role, Role::Link | Role::Row) })
            .filter(|t| side.is_none_or(|right| (t.at.middle().0 > half) == right))
            .collect();
        let near = |a: i32, b: i32| (a - b).abs() <= 6;
        let line = |t: &Thing| t.at.w >= 3 * t.at.h;
        let mut best: (i64, Vec<&Thing>) = Default::default();
        for a in &all {
            for by_edge in [false, true] {
                let mut l: Vec<&Thing> = Vec::new();
                for t in &all {
                    let like = near(t.at.h, a.at.h) && if by_edge { near(t.at.x, a.at.x) && line(t) } else { near(t.at.w, a.at.w) };
                    // A picture and its title count once.
                    if like && t.role == a.role && !l.iter().any(|o| o.name == t.name) {
                        l.push(t);
                    }
                }
                // "Home", "More", "Settings" are a menu.
                let words = l.iter().filter(|t| t.name.contains(' ')).count();
                if l.len() < 3 || words * 2 < l.len() || (by_edge && !even(&l, &all)) {
                    continue;
                }
                let size = l.iter().map(|t| t.at.w as i64 * t.at.h as i64).sum();
                if size > best.0 {
                    best = (size, l);
                }
            }
        }
        best.1
    }

    /// Is this text anywhere in the window?
    pub fn shows(&self, text: &str) -> bool {
        let want = fold(text);
        !want.is_empty()
            && (fold(&self.window.title).contains(&want)
                || self.things.iter().any(|t| fold(&t.name).contains(&want) || fold(&t.value).contains(&want)))
    }

    pub fn dialog(&self) -> Option<&str> {
        self.things.iter().map(|t| t.dialog.as_str()).find(|d| !d.is_empty())
    }

    /// Something still works on it: a page that loads, an answer that is written.
    pub fn busy(&self) -> bool {
        self.things.iter().any(|t| {
            let n = fold(&t.name);
            let short = n.chars().count() <= 40;
            short
                && (["loading", "please wait", "just a moment", "جار التحميل", "جاري التحميل"].iter().any(|w| n.starts_with(w))
                    || (t.role == Role::Button
                        && ["stop response", "stop generating", "stop streaming", "stop loading", "stop answering", "إيقاف الاستجابة"]
                            .iter()
                            .any(|w| n.starts_with(&fold(w)))))
        })
    }

    /// Something came up in the window that was not there before: a question,
    /// a menu, a notice. Not when it is another page altogether. By the names
    /// and not by their number: while a notice came a player hid its buttons.
    pub fn news(&self, old: &World) -> Vec<String> {
        if self.window.handle != old.window.handle || self.window.title != old.window.title {
            return Vec::new();
        }
        let mut known: std::collections::HashSet<&str> = old.things.iter().map(|t| t.name.as_str()).collect();
        let new: Vec<String> = self.things.iter().filter(|t| !t.name.is_empty() && known.insert(&t.name)).map(|t| t.name.chars().take(90).collect()).collect();
        if new.len() >= 2 { new } else { Vec::new() }
    }

    /// Whether a press did anything that can be seen.
    pub fn differs(&self, old: &World) -> bool {
        self.window.handle != old.window.handle
            || self.window.title != old.window.title
            || self.above != old.above
            || self.things.len() != old.things.len()
            || self.things.iter().zip(&old.things).any(|(a, b)| {
                (a.role, &a.name, &a.value, &a.state, a.enabled) != (b.role, &b.name, &b.value, &b.state, b.enabled)
            })
    }
}

/// Lines under each other with the same gap, and no other line of that edge
/// among them: a title of two lines between them would not be counted.
fn even(l: &[&Thing], all: &[&Thing]) -> bool {
    let gaps: Vec<i32> = l.windows(2).map(|p| p[1].at.y - p[0].at.y).collect();
    let (Some(&small), Some(&big)) = (gaps.iter().min(), gaps.iter().max()) else { return false };
    let (from, to) = (l[0].at.y - big, l[l.len() - 1].at.y + big);
    let other = |t: &&&Thing| (t.at.x - l[0].at.x).abs() <= 6 && t.at.w >= 3 * t.at.h && t.at.y >= from && t.at.y <= to && !l.iter().any(|o| o.name == t.name);
    small > 0 && big * 4 <= small * 5 && all.iter().filter(other).count() == 0
}

/// Two names of one kind: the same, or the same beginning and end around a
/// name ("Invite Omar Vale to connect", "Invite Lina Hart to connect").
pub fn alike(a: &str, b: &str) -> bool {
    let (fa, fb) = (fold(a), fold(b));
    if fa == fb {
        return !fa.is_empty();
    }
    let (a, b) = (tokens(&fa), tokens(&fb));
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - head;
    let tail = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    // "Follow Dana" and "Following Dana" share an end only: not one kind.
    let own = (a.len() - head - tail).max(b.len() - head - tail);
    head >= 1 && own <= 6 && (head + tail >= 2 || (a.len() <= 4 && b.len() <= 4))
}

const KINDS: [(&str, Role); 12] = [
    ("button", Role::Button),
    ("link", Role::Link),
    ("field", Role::Field),
    ("box", Role::Field),
    ("tab", Role::Tab),
    ("menu", Role::Menu),
    ("checkbox", Role::Check),
    ("option", Role::Radio),
    ("زر", Role::Button),
    ("الزر", Role::Button),
    ("رابط", Role::Link),
    ("خانة", Role::Field),
];

fn kind_in(said: &str) -> Option<Role> {
    let t = tokens(&fold(said));
    KINDS.iter().find(|(w, _)| t.first().is_some_and(|x| x == w) || t.last().is_some_and(|x| x == w)).map(|k| k.1)
}

/// "the Send button" -> "send".
fn strip_kind(said: &str) -> String {
    let mut t = tokens(&fold(said));
    if t.len() > 1 && t[0] == "the" {
        t.remove(0);
    }
    if t.len() > 1 && KINDS.iter().any(|(w, _)| *w == t[t.len() - 1]) {
        t.pop();
    } else if t.len() > 1 && KINDS.iter().any(|(w, _)| *w == t[0]) {
        t.remove(0);
    }
    t.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(id: u64, role: Role, name: &str, y: i32) -> Thing {
        Thing { id, ..Thing::new(role, name, Rect::new(10, y, 100, 30)) }
    }
    fn world(things: Vec<Thing>) -> World {
        World { window: Window { handle: 7, ..Default::default() }, things, ..Default::default() }
    }

    #[test]
    fn the_checkbox_in_a_row_is_meant_and_not_the_row() {
        let mut w = World::default();
        for (i, (r, n, at)) in [(Role::Row, "eggs", Rect::new(0, 0, 400, 30)), (Role::Check, "eggs", Rect::new(5, 5, 20, 20)), (Role::Row, "milk", Rect::new(0, 40, 400, 30)), (Role::Row, "milk", Rect::new(0, 80, 400, 30))].into_iter().enumerate() {
            w.things.push(Thing { id: i as u64 + 1, ..Thing::new(r, n, at) });
        }
        assert!(matches!(w.named("eggs"), Found::Here(t) if t.id == 2));
        assert_eq!(w.named("milk"), Found::Unclear(2), "two rows stay two");
    }

    #[test]
    fn a_thing_that_moved_is_found_where_it_is_now() {
        let old = world(vec![thing(5, Role::Button, "Save", 100)]);
        let m = Mark::of(&old.things[0], &old);
        let new = world(vec![thing(9, Role::Link, "Ad", 100), thing(5, Role::Button, "Save", 400)]);
        assert!(matches!(new.find(&m), Found::Here(t) if t.at.y == 400));
    }

    #[test]
    fn an_id_that_now_belongs_to_another_row_is_not_it() {
        let old = world(vec![thing(5, Role::Button, "Follow Dana", 100)]);
        let m = Mark::of(&old.things[0], &old);
        let new = world(vec![thing(5, Role::Button, "Following, click to unfollow Dana", 100)]);
        assert_eq!(new.find(&m), Found::Gone);
        assert_eq!(World { window: Window { handle: 8, ..Default::default() }, ..old.clone() }.find(&m), Found::Gone);
    }

    #[test]
    fn of_many_that_look_the_same_only_the_one_in_its_place_is_it() {
        let old = world((0..5).map(|i| thing(i + 1, Role::Button, "Add to basket", i as i32 * 100)).collect());
        let m = Mark::of(&old.things[2], &old);
        let redrawn = world((0..5).map(|i| thing(i + 50, Role::Button, "Add to basket", i as i32 * 100 + 3)).collect());
        assert!(matches!(redrawn.find(&m), Found::Here(t) if t.id == 52));
        let scrolled = world((0..5).map(|i| thing(i + 50, Role::Button, "Add to basket", i as i32 * 100 + 50)).collect());
        assert_eq!(scrolled.find(&m), Found::Unclear(5));
    }

    #[test]
    fn all_of_one_kind_and_no_other() {
        let w = world(vec![
            thing(1, Role::Button, "Invite Omar Vale to connect", 0),
            thing(2, Role::Button, "Following, click to unfollow Dana Reed", 40),
            thing(3, Role::Button, "Invite Lina Hart Mendes to connect", 80),
            thing(4, Role::Button, "Dismiss Sam's suggestion", 120),
            thing(5, Role::Link, "Invite Sam to connect", 160),
        ]);
        let ids: Vec<u64> = w.kin(&Mark::of(&w.things[0], &w)).iter().map(|m| m.id).collect();
        assert_eq!(ids, [1, 3]);
        assert!(alike("Connect", "Connect") && !alike("Follow Dana", "Following Dana"));
        assert!(!alike("Open settings", "Close settings"));
    }

    #[test]
    fn a_notice_is_seen_though_other_things_went() {
        let page = |names: &[&str]| World { things: names.iter().map(|n| Thing::new(Role::Button, n, Rect::new(0, 0, 90, 20))).collect(), ..Default::default() };
        let old = page(&["Like", "Pause", "Mute", "Settings", "Full screen"]);
        assert!(page(&["Like", "Like this video?", "Sign in to make your opinion count."]).news(&old).len() == 2);
        assert!(page(&["Like", "Pause", "Muted"]).news(&old).is_empty());
    }

    #[test]
    fn the_third_video_is_the_third_card() {
        let mut w = World::default();
        w.window.at = Rect::new(0, 0, 1000, 800);
        w.things.push(Thing::new(Role::Link, "Start page", Rect::new(0, 0, 90, 20)));
        for (i, n) in ["Tea", "Bread and butter", "Garden in spring", "Old songs"].iter().enumerate() {
            let y = 100 + i as i32 * 120;
            w.things.push(Thing::new(Role::Link, n, Rect::new(700, y, 160, 90)));
            w.things.push(Thing::new(Role::Link, n, Rect::new(870, y, 100 + i as i32 * 9, 20)));
        }
        let names = |l: Vec<&Thing>| l.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(w.shelf(false, Some(true))), ["Bread and butter", "Garden in spring", "Old songs"]);
        assert!(w.shelf(false, Some(false)).is_empty() && w.shelf(true, None).is_empty());
        // Results of which one has a title of two lines, and a menu: not sure.
        let mut w = World::default();
        w.window.at = Rect::new(0, 0, 1600, 1000);
        for (n, x, y, wide, high) in [("Home", 54, 210, 60, 50), ("Shorts", 54, 262, 60, 50), ("Subscriptions", 54, 315, 60, 50), ("Turn music into notes with this tool", 804, 287, 667, 60), ("How to play piano", 804, 659, 589, 34), ("Go to channel", 804, 729, 40, 34), ("Piano for beginners", 804, 1031, 500, 34), ("Easy songs", 804, 1403, 400, 34)] {
            w.things.push(Thing::new(Role::Link, n, Rect::new(x, y, wide, high)));
        }
        assert!(w.shelf(false, None).is_empty(), "{:?}", names(w.shelf(false, None)));
    }

    #[test]
    fn a_picture_and_its_title_are_one_link() {
        let l = |id, name: &str, y| Thing { id, ..Thing::new(Role::Link, name, Rect::new(0, y, 90, 20)) };
        let mut w = World::default();
        w.things = vec![l(1, "Piano for beginners", 0), l(2, "Piano for beginners", 100), l(3, "Open", 200), l(4, "Open", 300)];
        assert!(matches!(w.named("piano for beginners"), Found::Here(t) if t.id == 1));
        assert!(matches!(w.named("open"), Found::Unclear(2)));
    }

    #[test]
    fn a_name_that_is_said_finds_the_thing() {
        let mut send = thing(3, Role::Button, "Send", 200);
        send.dialog = "New message".into();
        let w = world(vec![
            thing(1, Role::Button, "Send", 0),
            thing(2, Role::Link, "Send feedback", 50),
            send,
            thing(4, Role::Text, "Network", 90),
        ]);
        assert!(matches!(w.named("the Send button"), Found::Here(t) if t.id == 3), "the dialog is in front");
        assert!(matches!(w.named("feedback"), Found::Here(t) if t.id == 2));
        assert_eq!(w.named("Network"), Found::Gone, "a text is nothing to press");
    }

    #[test]
    fn it_sees_that_something_is_still_being_done() {
        assert!(world(vec![thing(1, Role::Button, "Stop response", 0)]).busy());
        assert!(world(vec![thing(1, Role::Text, "Loading…", 0)]).busy());
        assert!(!world(vec![thing(1, Role::Button, "Stop", 0), thing(2, Role::Text, "Bus stop response times are measured in this long text", 0)]).busy());
    }
}
