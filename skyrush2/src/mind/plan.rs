//! The plan: one step a line. The grammar lets the model write nothing but a
//! step, and no number that is not on the screen.

use super::sense::{self, DEEDS, Quick};
use crate::words::{fold, tokens};
use crate::world::{Mark, alike};
#[cfg(test)]
use crate::world::World;

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A thing that was on the screen when the plan was made.
    Seen(Mark),
    /// One that is to appear after an earlier step.
    Named(String),
}

impl Target {
    pub fn name(&self) -> &str {
        match self {
            Target::Seen(m) => &m.name,
            Target::Named(n) => n,
        }
    }
}

/// What is done with a whole window. It is told to the window itself: its
/// buttons are not looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    Minimize,
    Maximize,
    Close,
    /// The left or right half of the screen, to have two side by side.
    Left,
    Right,
}

impl Deed {
    pub fn word(self) -> &'static str {
        match self {
            Deed::Minimize => "minimize",
            Deed::Maximize => "maximize",
            Deed::Close => "close",
            Deed::Left => "left half",
            Deed::Right => "right half",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Think(String),
    Press(Target),
    /// This one and all others of its kind.
    Each(Mark),
    /// The field holds exactly this afterwards.
    Type(Target, String),
    /// Written behind what stands there.
    Add(Target, String),
    Key(String),
    Open(String),
    Window(Deed, String),
    /// One of the orders that are a step: home, search, do.
    Quick(Quick),
    /// Says something about a thing and points at it.
    Show(Target, String),
    /// Something to be drawn on the sheet in front.
    Draw(String),
    /// The other button of the mouse: its menu.
    Menu(Target),
    /// Two presses at once.
    Twice(Target),
    /// Taken here and let go there.
    Drag(Target, Target),
    Slide(Target, f64),
    /// This passage of a text is marked, to copy it or change it.
    Select(String),
    /// A marker drawn over a thing.
    Light(Target),
    Scroll(bool),
    /// Until this text is there.
    Wait(String),
    /// Until nothing on the screen is still being loaded or written.
    Ready,
    /// A place in the picture (0 to 1000), for what has no number.
    Point(i32, i32, String),
    Look,
    Ask(String),
    Done(String),
}

/// Can this thing be called by its name? A small mind copies a name without
/// a fault and takes the number of the line above: numbers are only for what
/// has no name of its own, or is one of many alike.
pub fn plain(list: &[Mark], i: usize) -> bool {
    use crate::world::Role::*;
    let (m, name) = (&list[i], fold(&list[i].name));
    let kinds = |m: &Mark| matches!(m.role, Button | Link | Row | Check);
    !name.is_empty()
        && m.name.chars().count() <= 60
        && !m.name.contains(['"', '\\', '\n'])
        && list.iter().enumerate().all(|(k, o)| k == i || (fold(&o.name) != name && !(o.role == m.role && kinds(m) && alike(&o.name, &m.name))))
}

/// `list[n - 1]` is the thing with number n.
pub fn read(line: &str, list: &[Mark]) -> Result<Step, String> {
    let line = line.trim();
    if let Some(t) = line.strip_prefix("think:") {
        return Ok(Step::Think(t.trim().into()));
    }
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let seen = |s: &str| -> Result<Mark, String> {
        // Behind the number may stand the rest of its line in the list.
        let n: usize = s.trim_start_matches('#').split(' ').next().unwrap_or("").parse().map_err(|_| format!("not a number: {s}"))?;
        list.get(n.wrapping_sub(1)).cloned().ok_or(format!("there is no #{n}"))
    };
    let target = |s: &str| {
        if !s.starts_with('"') {
            return seen(s).map(Target::Seen);
        }
        // Sometimes the whole line of the list is written as the name:
        // "#6 button 'Add the lamp'".
        let mut name = text(s);
        if name.starts_with(">#") {
            name.remove(0);
        }
        if name.starts_with('#')
            && let Ok(m) = seen(name.split(' ').next().unwrap_or("")).or_else(|e| if name.contains('\'') { Ok(Mark::default()) } else { Err(e) })
        {
            match name.split_once(" '").map(|x| x.1.trim_end_matches('\'').to_string()) {
                Some(own) if fold(&own) != fold(&m.name) => name = own,
                _ => return Ok(Target::Seen(m)),
            }
        }
        // "Connect" on "Omar Vale"
        name = name.replace("\" on \"", " ").replace("\" on ", " ").replace('"', "");
        let same: Vec<&Mark> = list.iter().filter(|m| fold(&m.name) == fold(&name)).collect();
        if same.is_empty()
            && let Some(m) = meant(&name, list)
        {
            return Ok(Target::Seen(m.clone()));
        }
        Ok(if let [m] = same[..] { Target::Seen(m.clone()) } else { Target::Named(name) })
    };
    let write = |s: &str| -> Result<(Target, String), String> {
        let (to, words) = if let Some(name) = s.strip_prefix('"') { name.find("\" ").map(|i| (&s[..i + 2], &s[i + 3..])) } else { s.split_once(' ') }.ok_or("nothing to write")?;
        Ok((target(to)?, text(words)))
    };
    Ok(match verb {
        // A thing of the list is opened by a press on it.
        "open" if text(rest).starts_with('#') => Step::Press(target(rest)?),
        "press" => match rest.strip_prefix("each ") {
            Some(n) => Step::Each(seen(n)?),
            None => Step::Press(target(rest)?),
        },
        "type" => write(rest).map(|(t, w)| Step::Type(t, w))?,
        "add" => write(rest).map(|(t, w)| Step::Add(t, w))?,

        "show" => write(rest).map(|(t, w)| Step::Show(t, w))?,
        "key" => Step::Key(rest.to_lowercase()),
        "open" => Step::Open(text(rest)),
        "minimize" => Step::Window(Deed::Minimize, text(rest)),
        "maximize" => Step::Window(Deed::Maximize, text(rest)),
        "close" => Step::Window(Deed::Close, text(rest)),
        "rightclick" => Step::Menu(target(rest)?),
        "doubleclick" => Step::Twice(target(rest)?),
        "drag" => {
            let (a, b) = rest.split_once("\" to ").map(|x| (format!("{}\"", x.0), x.1)).or_else(|| rest.split_once(" to ").map(|x| (x.0.into(), x.1))).ok_or("drag what to where?")?;
            Step::Drag(target(&a)?, target(b.trim())?)
        }
        "slide" => {
            let (a, n) = rest.rsplit_once(" to ").ok_or("to which number?")?;
            Step::Slide(target(a.trim())?, n.trim().trim_matches(['"', '%']).parse().map_err(|_| format!("not a number: {n}"))?)
        }
        "select" => Step::Select(text(rest)),
        "mark" => Step::Light(target(rest)?),
        "home" | "search" | "do" | "left" | "right" | "new" | "copy" | "move" | "rename" | "trash" | "volume" | "pause" | "play" => Step::Quick(sense::order(line).ok_or(format!("not a step: {line}"))?),
        "draw" => Step::Draw(text(rest)),
        "scroll" => Step::Scroll(rest != "up"),
        "wait" if rest == "ready" => Step::Ready,
        "wait" => Step::Wait(text(rest)),
        "point" => {
            let mut p = rest.splitn(3, ' ');
            let mut n = || p.next().and_then(|v| v.parse::<i32>().ok()).filter(|v| (0..=1000).contains(v));
            let (x, y) = (n().ok_or("no place")?, n().ok_or("no place")?);
            Step::Point(x, y, text(p.next().unwrap_or("")))
        }
        "look" => Step::Look,
        "ask" => Step::Ask(text(rest)),
        "done" => Step::Done(text(rest)),
        _ => return Err(format!("not a step: {line}")),
    })
}

/// A name that was not written quite as it stands there: "Connect Omar Vale"
/// for "Invite Omar Vale to connect". Only when all its words are in one
/// name and in no other.
fn meant<'a>(name: &str, list: &'a [Mark]) -> Option<&'a Mark> {
    let want: Vec<String> = tokens(&fold(name)).into_iter().filter(|w| !["the", "on", "button", "link", "field", "tab"].contains(&w.as_str())).collect();
    let mut all = list.iter().filter(|m| {
        let has = tokens(&fold(&m.name));
        want.iter().all(|w| has.contains(w))
    });
    let one = all.next().filter(|_| want.len() > 1)?;
    all.next().is_none().then_some(one)
}

/// What stands between the quotes, with \n as a new line.
/// The one thing of the list that a thought names in quotes.
pub fn named_in(thought: &str, list: &[Mark]) -> Option<Mark> {
    let mut found: Vec<&Mark> = Vec::new();
    for name in thought.split(['"', '“', '”']).skip(1).step_by(2).map(fold).filter(|n| n.chars().count() > 5) {
        found.extend(list.iter().filter(|m| fold(&m.name) == name));
    }
    if let [m] = found[..] { Some(m.clone()) } else { None }
}

fn text(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').unwrap_or(s);
    let s = s.strip_suffix('"').unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut c = s.chars();
    while let Some(x) = c.next() {
        match (x, if x == '\\' { c.clone().next() } else { None }) {
            (_, Some(n @ ('n' | 't' | '"' | '\\'))) => {
                c.next();
                out.push(match n {
                    'n' => '\n',
                    't' => '\t',
                    n => n,
                });
            }
            _ => out.push(x),
        }
    }
    out
}

/// What a plan may look like.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    /// The mind sees a picture: it may name a place in it.
    pub picture: bool,
    /// Nothing was done yet and something is to be done: "done" can only be
    /// written behind a step. Being told so was not enough: the model said
    /// "all are connected" without a single press.
    pub act: bool,
    /// It is a question. It is answered, and on the way to the answer only
    /// what leads somewhere is pressed: a small model once invited everybody
    /// on the page when it was asked who they were.
    pub question: bool,

    /// The answer was not on the screen: it may go and look for it.
    pub away: bool,
    /// The owner spoke of all or of several: only then "press each".
    pub many: bool,
    /// Something is to be shown or explained: only then it points at things.
    pub shows: bool,
    /// The owner spoke of files or folders.
    pub files: bool,
    /// They spoke of sound, or of a film or a song.
    pub sounds: bool,
    /// The rarer tools, each only when the task speaks of it, and the first
    /// also when the plain way did not lead on. With all of them at hand the
    /// small model took the right button for a list and "select" for a box.
    pub taps: bool,
    pub drags: bool,
    pub selects: bool,
    pub lights: bool,
    pub halves: bool,
    /// Of all without exception: what is one of many alike is pressed as a
    /// kind, not one by one. One by one some were forgotten and others made up.
    pub all: bool,
}

/// GBNF for llama-server: only steps, only numbers that exist. Behind "open"
/// and "wait ready" there is a screen nobody has seen yet: a plan ends there.
pub fn grammar(list: &[Mark], shape: Shape) -> String {
    use crate::world::Role::*;
    let some = |f: &dyn Fn(&Mark) -> bool| {
        let n: Vec<String> = list.iter().enumerate().filter(|(_, m)| f(m)).map(|(i, _)| format!("\"{}\"", i + 1)).collect();
        n.join("|")
    };
    // A number where one stands on the page, the name where there is none.
    let either = |f: &dyn Fn(&Mark) -> bool| {
        let n: Vec<String> = list.iter().enumerate().filter(|(_, m)| f(m)).map(|(i, m)| if plain(list, i) { format!("\"\\\"{}\\\"\"", m.name.split_whitespace().collect::<Vec<_>>().join(" ")) } else { format!("\"{}\"", i + 1) }).collect();
        n.join("|")
    };
    let numbered: Vec<bool> = (0..list.len()).map(|i| !plain(list, i)).collect();
    let nums = |f: &dyn Fn(&Mark) -> bool| list.iter().enumerate().filter(|(i, m)| numbered[*i] && f(m)).map(|(i, _)| format!("\"{}\"", i + 1)).collect::<Vec<_>>().join("|");
    let (all, fields, ways) = (either(&|_| true), either(&|m| matches!(m.role, Field | Choice)), either(&|m| matches!(m.role, Link | Menu)));
    // A quote inside a text is written \".
    let str = "str ::= \"\\\"\" ([^\"\\\\\\n] | \"\\\\\" [nt\"\\\\])+ \"\\\"\"\n";
    // An answer is thought through; a way is only named.

    let think = format!("root ::= \"think: \" [^\\n]{{{},{}}} \"\\n\"", if shape.question { 12 } else { 1 }, if shape.question { 420 } else { 70 });
    if shape.question {
        if !shape.away {
            let show = if all.is_empty() { String::new() } else { format!("(\"show \" ({all}) \" \" str \"\\n\"){{0,5}} ") };
            return format!("{think} ({show}\"done \" str | \"look\")\n{str}");
        }
        let press = if ways.is_empty() { String::new() } else { " | \"press \" way \"\\nwait ready\"".into() };
        let way = if ways.is_empty() { String::new() } else { format!("way ::= {ways}\n") };
        return format!("{think} (\"done \" str | \"scroll down\\nlook\" | \"open \" str{press})\n{way}{str}");
    }
    let mut does = vec!["\"key \" [a-z0-9+]+", "(\"minimize \"|\"maximize \"|\"close \") str", "\"scroll \" (\"down\"|\"up\")"];
    does.push("\"press \" str");
    // One number for every kind of which there are several.
    let kinds = some(&|m| {
        let mut same = list.iter().filter(|o| o.role == m.role && alike(&o.name, &m.name));
        matches!(m.role, Button | Link | Row | Check) && same.next().is_some_and(|f| f.id == m.id && f.at == m.at) && same.next().is_some()
    });
    let kin = |m: &Mark| matches!(m.role, Button | Link | Row | Check) && list.iter().filter(|o| o.role == m.role && alike(&o.name, &m.name)).count() > 1;
    let num = if shape.all { nums(&|m| !kin(m)) } else { nums(&|_| true) };
    if !all.is_empty() {
        does[2] = if num.is_empty() { "\"press \" str" } else { "\"press \" (num|str)" };
    }
    let mut points = String::new();
    if shape.shows {
        points = if num.is_empty() { "\"show \" str \" \" str" } else { "\"show \" (num|str) \" \" str" }.to_string();
    }
    does.extend((!points.is_empty()).then_some(points.as_str()));
    let tools = {
        let t = if num.is_empty() { "str" } else { "(num|str)" };
        let mut all: Vec<String> = Vec::new();
        all.extend(list.iter().any(|m| m.role == Slider).then(|| format!("\"slide \" {t} \" to \" [0-9]{{1,5}}")));
        all.extend(shape.taps.then(|| format!("(\"rightclick \"|\"doubleclick \") {t}")));
        all.extend(shape.drags.then(|| format!("\"drag \" {t} \" to \" {t}")));
        all.extend(shape.selects.then(|| "\"select \" str".into()));
        all.extend(shape.halves.then(|| "(\"left half \"|\"right half \") str".into()));
        all.extend(shape.lights.then(|| format!("\"mark \" {t}")));
        all.join(" | ")
    };
    does.extend((!tools.is_empty()).then_some(tools.as_str()));
    if shape.files {
        does.push(sense::FILES);
    }
    if shape.sounds {
        does.push(sense::SOUNDS);
    }
    if !fields.is_empty() {
        does.push("(\"type \"|\"add \") field \" \" str");
    }
    if shape.picture {
        does.push("\"point \" xy \" \" xy \" \" str");
    }
    // All of one kind once in a plan: it was written ten times over before.
    let each = if shape.many && !kinds.is_empty() { "\"press each \" kind \"\\n\" (step \"\\n\")* last" } else { "" };
    let (or, may) = if each.is_empty() { (String::new(), "last".into()) } else { (format!(" | {each}"), format!("(last | {each})")) };
    // A plan that only looks again is no plan.
    let body = if shape.act {
        format!("(go | \"ask \" str | does \"\\n\" (step \"\\n\")* {may}{or})")
    } else {
        format!("(\"done \" str | go | \"wait ready\" | \"ask \" str | step \"\\n\" (step \"\\n\")* {may}{or})")
    };
    let deeds: Vec<String> = DEEDS.iter().map(|d| format!("\"{}\"", d.name)).collect();
    does.push("\"do \" deed");
    let mut g = format!("{think} {body}\nlast ::= \"look\" | \"wait ready\" | go | \"ask \" str | \"done \" str\ngo ::= (\"open \"|\"home \"|\"draw \") str | \"search \" str \" on \" str\ndeed ::= {}\nstep ::= does | \"wait \" str\ndoes ::= {}\n{str}", deeds.join("|"), does.join(" | "));
    if !num.is_empty() {
        g += &format!("num ::= {num}\n");
    }
    if shape.many && !kinds.is_empty() {
        g += &format!("kind ::= {kinds}\n");
    }
    if !fields.is_empty() {
        g += &format!("field ::= {fields}\n");
    }
    if shape.picture {
        g += "xy ::= [0-9] [0-9]? [0-9]?\n";
    }
    g
}

/// A step in words for the user and for the next thought.
pub fn told(step: &Step) -> String {
    let short = |s: &str| {
        let s = s.replace('\n', " ");
        if s.chars().count() > 60 { s.chars().take(57).collect::<String>() + "…" } else { s }
    };
    match step {
        Step::Think(t) | Step::Ask(t) | Step::Done(t) => short(t),
        Step::Press(t) => format!("press \"{}\"", short(t.name())),
        Step::Each(m) => format!("press each \"{}\"", short(&m.name)),
        Step::Type(t, w) => format!("type in \"{}\": {}", short(t.name()), short(w)),
        Step::Add(t, w) => format!("add in \"{}\": {}", short(t.name()), short(w)),
        Step::Key(k) => format!("key {k}"),
        Step::Window(d, n) => format!("{} \"{}\"", d.word(), short(n)),
        Step::Open(n) => format!("open \"{}\"", short(n)),
        Step::Quick(q) => short(&q.line()),
        Step::Draw(w) => format!("draw \"{}\"", short(w)),
        Step::Menu(t) => format!("rightclick \"{}\"", short(t.name())),
        Step::Twice(t) => format!("doubleclick \"{}\"", short(t.name())),
        Step::Drag(a, b) => format!("drag \"{}\" to \"{}\"", short(a.name()), short(b.name())),
        Step::Slide(t, n) => format!("slide \"{}\" to {n}", short(t.name())),
        Step::Select(w) => format!("select \"{}\"", short(w)),
        Step::Light(t) => format!("mark \"{}\"", short(t.name())),
        Step::Show(t, _) => format!("show \"{}\"", short(t.name())),
        Step::Scroll(down) => format!("scroll {}", if *down { "down" } else { "up" }),
        Step::Wait(t) => format!("wait for \"{}\"", short(t)),
        Step::Ready => "wait until it is ready".into(),
        Step::Point(_, _, w) => format!("press \"{}\"", short(w)),
        Step::Look => "look".into(),
    }
}

#[cfg(test)]
fn marks(w: &World) -> Vec<Mark> {
    w.things.iter().filter(|t| t.role.acts() && !t.secret).map(|t| Mark::of(t, w)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Rect, Role, Thing};

    fn list() -> Vec<Mark> {
        let mut w = World::default();
        w.things = vec![
            Thing::new(Role::Text, "Hello", Rect::default()),
            Thing::new(Role::Button, "Send", Rect::default()),
            Thing::new(Role::Field, "Message", Rect::default()),
        ];
        marks(&w)
    }

    #[test]
    fn a_name_that_is_almost_right_is_the_one_thing_it_can_be() {
        let m = |n: &str| Mark { role: Role::Button, name: n.into(), ..Default::default() };
        let l = vec![m("Invite Omar Vale to connect"), m("Invite Lina Hart to connect"), m("Omar Vale")];
        for s in ["press \"Connect\" on \"Omar Vale\"", "press \"Connect\" on Omar Vale", "press \"connect Omar Vale\""] {
            assert_eq!(read(s, &l), Ok(Step::Press(Target::Seen(l[0].clone()))), "{s}");
        }
        // One word, or two that it could be: nothing is guessed.
        for s in ["press \"connect\"", "press \"invite connect\""] {
            assert!(matches!(read(s, &l), Ok(Step::Press(Target::Named(_)))), "{s}");
        }
    }

    #[test]
    fn a_thought_names_one_thing() {
        let m = |n: &str| Mark { role: Role::Button, name: n.into(), ..Default::default() };
        let l = [m("Vidora"), m("like this video along with 1,204 other people")];
        assert_eq!(named_in("Like button is under \"like this video along with 1,204 other people\"", &l).unwrap().name, l[1].name);
        assert!(named_in("open the first one", &l).is_none() && named_in("\"Vidora\" and \"like this video along with 1,204 other people\"", &l).is_none());
    }

    #[test]
    fn a_line_is_a_step() {
        let l = list();
        assert_eq!(read("press 1", &l), Ok(Step::Press(Target::Seen(l[0].clone()))));
        assert_eq!(read("press each 1", &l), Ok(Step::Each(l[0].clone())));
        assert_eq!(read("press \"Post now\"", &l), Ok(Step::Press(Target::Named("Post now".into()))));
        assert_eq!(read(r#"type 2 "Hi \"Omar\",\nsee you""#, &l), Ok(Step::Type(Target::Seen(l[1].clone()), "Hi \"Omar\",\nsee you".into())));
        assert_eq!(read("wait ready", &l), Ok(Step::Ready));
        assert_eq!(read(r#"type 2 "print(\"a\\n\")\n\tx""#, &l), Ok(Step::Type(Target::Seen(l[1].clone()), "print(\"a\\n\")\n\tx".into())));
        assert_eq!(read("search \"red shoes\" on \"here\"", &l), Ok(Step::Quick(Quick::Search("red shoes".into(), "here".into()))));
        assert_eq!(read("point 500 20 \"the red square\"", &l), Ok(Step::Point(500, 20, "the red square".into())));
        assert_eq!(read(r#"type "Message" "Hi there""#, &l), Ok(Step::Type(Target::Seen(l[1].clone()), "Hi there".into())));
        for s in ["press \"#1\"", "press #1 button \"Send\"", "press \"#2 button 'Send'\"", "press \"#9 button 'Send'\""] {
            assert_eq!(read(s, &l), Ok(Step::Press(Target::Seen(l[0].clone()))), "{s}");
        }
        assert_eq!(read("press \"send\"", &l), Ok(Step::Press(Target::Seen(l[0].clone()))));
        assert!(read("press 3", &l).is_err() && read("press 0", &l).is_err() && read("dance", &l).is_err());
        assert_eq!(read(&format!("open \"#1 button '{}'\"", l[0].name), &l), read("press 1", &l));
        assert_eq!(read("think: open it", &l), Ok(Step::Think("open it".into())));
    }

    #[test]
    fn the_grammar_knows_only_what_is_there() {
        let g = grammar(&list(), Shape::default());
        assert!(!g.contains("num") && g.contains("field ::= \"\\\"Message\\\"\"\n") && !g.contains("point"));
        let twice = [list(), list()].concat();
        assert!(grammar(&twice, Shape::default()).contains("num ::= \"1\"|\"2\"|\"3\"|\"4\"\n") && !plain(&twice, 0) && plain(&twice[..2], 0));
        assert!(!grammar(&[], Shape { picture: true, act: true, ..Default::default() }).contains("num"));
        // A question presses no button, writes nothing and presses no key.
        let q = grammar(&list(), Shape { question: true, ..Default::default() });
        assert!(!q.contains("press") && !q.contains("type") && !q.contains("key") && q.contains("done"));
        let r = |y| Rect::new(0, y, 9, 9);
        let three: Vec<Mark> = ["Invite A to connect", "Home", "Invite B to connect"].iter().enumerate().map(|(i, n)| Mark { name: n.to_string(), at: r(i as i32 * 20), ..Default::default() }).collect();
        let rare = ["\"rightclick", "\"drag", "\"select \"", "\"mark \"", "half"];
        let none = grammar(&list(), Shape::default());
        assert!(rare.iter().all(|r| !none.contains(r)), "{none}");
        let all = grammar(&list(), Shape { taps: true, drags: true, selects: true, lights: true, halves: true, ..Default::default() });
        assert!(rare.iter().all(|r| all.contains(r)), "{all}");
        let many = Shape { many: true, ..Default::default() };
        assert!(grammar(&three, many.clone()).contains("kind ::= \"1\"\n") && !grammar(&three[..2], many).contains("each") && !g.contains("each"));
    }
}
