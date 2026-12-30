//! The four parts together in a make-believe world: a window whose things
//! answer to presses, and a mind that says what it was told to say.

use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::Sender;

use super::*;
use crate::eye::Under;
use crate::hand::body::Body;
use crate::mind::Page;
use crate::mind::plan::Deed;
use crate::world::{Rect, Thing, Window};

type Answer = Box<dyn Fn(&mut World, &str) + Send + Sync>;

struct Stage {
    world: Mutex<World>,
    /// What a press on a thing does.
    press: Answer,
    pressed: Mutex<Vec<String>>,
    at: Mutex<(i32, i32)>,
}

impl Stage {
    fn new(names: &[(Role, &str)], press: impl Fn(&mut World, &str) + Send + Sync + 'static) -> Arc<Stage> {
        let mut w = World { seq: 1, window: Window { handle: 1, title: "Page".into(), at: Rect::new(0, 0, 1000, 1000), ..Default::default() }, ..Default::default() };
        for (i, (r, n)) in names.iter().enumerate() {
            w.things.push(Thing { id: i as u64 + 1, ..Thing::new(*r, n, Rect::new(10, i as i32 * 40, 200, 30)) });
        }
        Arc::new(Stage { world: Mutex::new(w), press: Box::new(press), pressed: Mutex::default(), at: Mutex::default() })
    }
    fn change(&self, f: impl FnOnce(&mut World)) {
        let mut w = self.world.lock().unwrap();
        f(&mut w);
        w.seq += 1;
    }
    fn log(&self) -> Vec<String> {
        self.pressed.lock().unwrap().clone()
    }
}

struct Eyes(Arc<Stage>);
impl Sight for Eyes {
    fn now(&self) -> Arc<World> {
        Arc::new(self.0.world.lock().unwrap().clone())
    }
    fn fresh(&self) -> Arc<World> {
        self.now()
    }
    fn next(&self, seq: u64, wait: Duration) -> Option<Arc<World>> {
        let t = Instant::now();
        loop {
            let w = self.now();
            if w.seq > seq {
                return Some(w);
            }
            if t.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn under(&self, x: i32, y: i32, what: &Mark) -> Under {
        if what.at.holds(x, y) { Under::It } else { Under::Other("else".into()) }
    }
    fn writes(&self, _: &Mark) -> Option<bool> {
        Some(true)
    }
    fn tabs(&self) -> Vec<(isize, Mark)> {
        Vec::new()
    }
    fn picture(&self) -> Option<Vec<u8>> {
        None
    }
    fn ground(&self) -> Option<crate::eye::ground::Ground> {
        None
    }
}

struct Fingers(Arc<Stage>);
impl Body for Fingers {
    fn glide(&mut self, to: (i32, i32), _: &mut dyn FnMut((i32, i32)) -> Option<(i32, i32)>, _: &AtomicBool) -> Result<(i32, i32), String> {
        Ok(to)
    }
    fn click(&mut self, at: (i32, i32)) -> Result<(), String> {
        *self.0.at.lock().unwrap() = at;
        let name = self.0.world.lock().unwrap().things.iter().find(|t| t.at.holds(at.0, at.1)).map(|t| t.name.clone()).unwrap_or_default();
        self.0.pressed.lock().unwrap().push(name.clone());
        self.0.change(|w| (self.0.press)(w, &name));
        Ok(())
    }
    fn drag(&mut self, _: &[(i32, i32)], _: &mut dyn FnMut((i32, i32)), _: &AtomicBool) -> Result<(), String> {
        self.0.pressed.lock().unwrap().push("a line".into());
        Ok(())
    }
    fn borrow(&mut self, _: (i32, i32), to: (i32, i32), _: &mut dyn FnMut((i32, i32)), _: &AtomicBool) -> Result<(), String> {
        self.0.pressed.lock().unwrap().push("the owner's mouse".into());
        self.0.change(|w| w.things.iter_mut().filter(|t| t.at.holds(to.0, to.1)).for_each(|t| t.name += " (1)"));
        Ok(())
    }
    fn keys(&mut self, chord: &str) -> Result<(), String> {
        self.0.pressed.lock().unwrap().push(format!("<{chord}>"));
        Ok(())
    }
    fn text(&mut self, text: &str, _: &AtomicBool) -> Result<(), String> {
        let at = *self.0.at.lock().unwrap();
        self.0.change(|w| w.things.iter_mut().filter(|t| t.at.holds(at.0, at.1)).for_each(|t| t.value = text.into()));
        Ok(())
    }
    fn wheel(&mut self, _: (i32, i32), _: i32) -> Result<(), String> {
        Ok(())
    }
}

/// Says one plan after another, a line every `slow` ms.
struct Parrot {
    plans: Vec<&'static str>,
    at: AtomicU32,
    slow: u64,
    pages: Mutex<Vec<String>>,
}
impl Mind for Parrot {
    fn fits(&self, _: &Page) -> bool {
        true
    }
    fn think(&self, page: &Page, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        self.pages.lock().unwrap().push(page.text.clone());
        let n = self.at.fetch_add(1, Ordering::SeqCst) as usize;
        for l in self.plans.get(n).ok_or("no more plans")?.lines() {
            std::thread::sleep(Duration::from_millis(self.slow));
            if stop.load(Ordering::SeqCst) || !line(l.trim()) {
                break;
            }
        }
        Ok(())
    }
}

struct Closed;
impl Opener for Closed {
    fn start(&mut self, _: &str) -> Result<(), String> {
        Err("nothing is started in a test".into())
    }
    fn bring(&mut self, _: isize) -> bool {
        false
    }
    fn programs(&mut self) -> &[(String, String)] {
        &[]
    }
}

struct Play {
    c: Conductor,
    stage: Arc<Stage>,
    mind: Arc<Parrot>,
    say: Sender<Heard>,
    outs: Arc<Mutex<Vec<Out>>>,
}

fn play(stage: Arc<Stage>, plans: &[&'static str], slow: u64) -> Play {
    let sight: Arc<dyn Sight> = Arc::new(Eyes(stage.clone()));
    let mind = Arc::new(Parrot { plans: plans.to_vec(), at: AtomicU32::new(0), slow, pages: Mutex::default() });
    let (say, ears) = channel();
    let outs: Arc<Mutex<Vec<Out>>> = Default::default();
    let to = outs.clone();
    let hand = Hand::new(Box::new(Fingers(stage.clone())), sight.clone(), Arc::new(AtomicBool::new(false)), Box::new(|_| {}));
    let c = Conductor { dealt: String::new(), sight, mind: mind.clone(), hand, opener: Box::new(Closed), sound: Box::new(crate::hand::sound::Silence), ears, asides: channel().1, talking: Default::default(), out: Box::new(move |o| to.lock().unwrap().push(o)), home: "Z:/nobody".into(), read: Default::default(), course: Default::default(), last: None, was: None };
    Play { c, stage, mind, say, outs }
}

fn rename(w: &mut World, from: &str, to: &str) {
    w.things.iter_mut().filter(|t| t.name == from).for_each(|t| t.name = to.into());
}

const B: Role = Role::Button;

#[test]
fn done_is_not_believed_while_a_dialog_asks() {
    let s = Stage::new(&[(B, "Invite Sam"), (B, "Other")], |w, n| {
        if n == "Invite Sam" {
            w.things.push(Thing { id: 9, dialog: "Add a note?".into(), ..Thing::new(B, "Send without", Rect::new(300, 300, 90, 30)) });
        } else if n == "Send without" {
            w.things.retain(|t| t.id != 9);
        }
    });
    let mut p = play(s, &["think: x\npress 1\ndone \"Invited\"", "think: x\npress \"Send without\"\ndone \"Now invited\""], 1);
    assert_eq!(p.c.run("invite Sam"), End::Done("Now invited".into()));
    assert_eq!(p.stage.log(), ["Invite Sam", "Send without"]);
}

#[test]
fn an_order_of_one_step_needs_no_thought() {
    let s = Stage::new(&[(B, "Next")], |_, _| {});
    s.change(|w| w.others.push(Window { handle: 7, title: "Notes - Notepad".into(), app: "Notepad".into(), ..Default::default() }));
    let mut p = play(s, &["think: x\ndone \"never\""], 1);
    // The window goes away as soon as it is told to.
    struct Shuts(Arc<Stage>);
    impl Opener for Shuts {
        fn start(&mut self, _: &str) -> Result<(), String> {
            Err("no".into())
        }
        fn bring(&mut self, _: isize) -> bool {
            true
        }
        fn programs(&mut self) -> &[(String, String)] {
            &[]
        }
        fn window(&mut self, h: isize, _: Deed) -> Result<(), String> {
            self.0.change(|w| w.others.retain(|o| o.handle != h));
            Ok(())
        }
        fn gone(&self, _: isize, _: Deed) -> bool {
            false
        }
    }
    p.c.opener = Box::new(Shuts(p.stage.clone()));
    let order = |said: &str| Order { said: said.into(), task: String::new(), steps: vec![Quick::Window(Deed::Close, "Notepad".into())] };
    assert!(matches!(p.c.run(order("close Notepad please")), End::Done(d) if d.contains("Notepad")));
    assert!(p.mind.pages.lock().unwrap().is_empty());
    // Nobody spoke of closing: it stays open until they say yes.
    p.stage.change(|w| w.others.push(Window { handle: 7, title: "Notes - Notepad".into(), app: "Notepad".into(), ..Default::default() }));
    p.say.send(Heard::Words("no".into())).unwrap();
    p.c.run(order("show me the notepad"));
    assert_eq!(p.stage.world.lock().unwrap().others.len(), 1);
}

#[test]
fn several_orders_are_done_one_after_another_and_the_rest_is_planned() {
    let s = Stage::new(&[(Role::Field, "Search"), (B, "Go"), (B, "Write")], |w, n| if n == "Write" { rename(w, n, "Written") });
    let mut p = play(s, &["think: x\npress \"Write\"\ndone \"Written\""], 1);
    let order = Order { said: "search cats here and write it".into(), steps: vec![Quick::Search("cats".into(), "here".into())], task: "write it".into() };
    assert_eq!(p.c.run(order), End::Done("Written".into()));
    assert_eq!(p.stage.log(), ["Search", "<enter>", "Write"]);
    let page = p.mind.pages.lock().unwrap()[0].clone();
    assert!(page.contains("repeats none of it:\n1. search \"cats\" on \"here\""), "{page}");
}

#[test]
fn what_is_in_front_is_not_called_done_when_it_is_asked_for_again() {
    let s = Stage::new(&[(B, "Home")], |_, _| {});
    s.change(|w| w.window.title = "Shop".into());
    let mut p = play(s, &["think: x\npress \"Home\"\ndone \"The start page\""], 1);
    let order = || Order { said: "go to the shop".into(), steps: vec![Quick::Open("Shop".into())], task: String::new() };
    assert!(matches!(p.c.run(order()), End::Done(d) if d.contains("already")));
    assert!(p.mind.pages.lock().unwrap().is_empty());
    p.c.run(order());
    assert!(p.mind.pages.lock().unwrap()[0].contains("the owner asks once more"));
    assert_eq!(p.stage.log(), ["Home"]);
}

#[test]
fn a_plan_is_carried_out_at_once_and_looked_at_once() {
    let s = Stage::new(&[(Role::Field, "To"), (B, "Next")], |w, n| {
        if n == "Next" {
            rename(w, "Next", "Finish");
        } else if n == "Finish" {
            rename(w, "Finish", "Finished");
        }
    });
    let mut p = play(s, &["think: x\ntype 1 \"Omar\"\npress 2\npress \"Finish\"\ndone \"so it says\"", "think: x\ndone \"All set\""], 1);
    assert_eq!(p.c.run("fill it in"), End::Done("All set".into()));
    assert_eq!(p.stage.log(), ["To", "Next", "Finish"]);
    assert_eq!(p.stage.world.lock().unwrap().things[0].value, "Omar");
    let pages = p.mind.pages.lock().unwrap();
    assert!(pages.len() == 2 && pages[1].contains("Is all that the owner asked for"));
}

#[test]
fn the_hand_begins_while_the_mind_still_writes() {
    let s = Stage::new(&[(B, "One"), (B, "Two")], |w, n| rename(w, n, &format!("{n} ok")));
    let mut p = play(s.clone(), &["think: x\npress 1\npress 2\ndone \"ok\"", "think: x\ndone \"ok\""], 150);
    let t = std::thread::spawn(move || p.c.run("do both"));
    std::thread::sleep(Duration::from_millis(620));
    assert_eq!(s.log().first().map(String::as_str), Some("One"), "the plan is not written to its end yet");
    assert_eq!(t.join().unwrap(), End::Done("ok".into()));
}

#[test]
fn all_of_a_kind_and_a_dialog_in_the_middle() {
    let names = [(B, "Invite A to connect"), (B, "Following, click to unfollow D"), (B, "Invite B to connect"), (B, "Invite C to connect")];
    let s = Stage::new(&names, |w, n| match n {
        "Invite B to connect" => {
            let mut t = Thing::new(B, "Send without a note", Rect::new(500, 500, 80, 30));
            (t.id, t.dialog) = (77, "Add a note?".into());
            w.things.push(t);
        }
        "Send without a note" => {
            w.things.pop();
            rename(w, "Invite B to connect", "Pending B");
        }
        n => {
            let to = format!("Pending {n}");
            rename(w, n, &to);
        }
    });
    let mut p = play(s, &["think: x\npress each 1\ndone \"All three\"", "think: x\npress \"Send without a note\"\ndone \"no\""], 1);
    assert_eq!(p.c.run("connect with everybody here"), End::Done("Done, all 3".into()));
    assert_eq!(p.stage.log(), ["Invite A to connect", "Invite B to connect", "Send without a note", "Invite C to connect"]);
    assert!(p.mind.pages.lock().unwrap()[1].contains("a dialog came up"));
}

#[test]
fn the_opposite_of_the_task_is_never_pressed() {
    let s = Stage::new(&[(B, "Following, click to unfollow D"), (B, "Invite A to connect")], |w, n| rename(w, n, "Pending"));
    let mut p = play(s, &["think: x\npress \"Following, click to unfollow D\"\ndone \"no\"", "think: x\npress 1\ndone \"ok\""], 1);
    assert_eq!(p.c.run("connect with everybody"), End::Done("ok".into()));
    assert_eq!(p.stage.log(), ["Invite A to connect"]);
    assert!(p.mind.pages.lock().unwrap()[1].contains("it ends a contact"));
}

#[test]
fn what_is_added_belongs_to_the_task_and_stop_ends_it() {
    let s = Stage::new(&[(B, "Red"), (B, "Blue"), (B, "Green")], |w, n| rename(w, n, &format!("{n} ok")));
    let mut p = play(s, &["think: x\npress 1\npress 2\npress 3\ndone \"no\"", "think: x\npress 3\ndone \"ok\""], 80);
    let say = p.say.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(230));
        say.send(Heard::Words("no, only green".into())).unwrap();
    });
    assert_eq!(p.c.run("press the colours"), End::Done("ok".into()));
    assert!(p.mind.pages.lock().unwrap()[1].contains("Then the owner added: no, only green"));
    assert_eq!(p.stage.log().last().map(String::as_str), Some("Green"));
    assert!(!p.stage.log().contains(&"Blue".to_string()));

    let s = Stage::new(&[(B, "A"), (B, "B")], |_, _| {});
    let mut p = play(s, &["think: x\nwait \"never\"\npress 1\ndone \"no\""], 1);
    p.say.send(Heard::Words("Stop!".into())).unwrap();
    assert_eq!(p.c.run("do something long"), End::Stopped);
    assert!(p.stage.log().is_empty());
}

/// "And also with Theo" came while it only looked whether all was done; the
/// plan named Lina once more, and that ended the work without Theo.
#[test]
fn what_is_added_at_the_last_look_is_done_too() {
    let s = Stage::new(&[(B, "Invite Lina to connect"), (B, "Invite Theo to connect")], |w, n| {
        rename(w, n, "Pending");
        for (i, name) in ["Message her", "See the profile", "Next person"].iter().enumerate() {
            w.things.push(Thing { id: 50 + i as u64, ..Thing::new(B, name, Rect::new(400, i as i32 * 40, 200, 30)) });
        }
    });
    let plans = ["think: x\npress 1\ndone \"Lina\"", "think: x\ndone \"Lina\"", "think: x\npress \"Invite Lina to connect\"\ndone \"Lina\"", "think: x\npress \"Invite Theo to connect\"\ndone \"both\"", "think: x\ndone \"both\""];
    let mut p = play(s, &plans, 60);
    let (say, mind) = (p.say.clone(), p.mind.clone());
    std::thread::spawn(move || {
        while mind.pages.lock().unwrap().len() < 2 {
            std::thread::sleep(Duration::from_millis(5));
        }
        say.send(Heard::Words("and also with Theo".into())).unwrap();
    });
    p.c.run("connect with Lina");
    assert!(p.mind.pages.lock().unwrap()[2].contains("still to do now"));
    assert_eq!(p.stage.log(), ["Invite Lina to connect", "Invite Theo to connect"]);
}

#[test]
fn the_mouse_of_the_owner_is_borrowed_only_after_a_yes() {
    for (answer, mine) in [("yes", true), ("no", false)] {
        let s = Stage::new(&[(B, "Letter"), (B, "Box")], |_, _| {});
        let mut p = play(s, &["think: x\ndrag \"Letter\" to \"Box\"\ndone \"ok\"", "think: x\ndone \"it did not go\""], 1);
        let (say, outs) = (p.say.clone(), p.outs.clone());
        std::thread::spawn(move || {
            while !outs.lock().unwrap().iter().any(|o| matches!(o, Out::Asks(_))) {
                std::thread::sleep(Duration::from_millis(10));
            }
            say.send(Heard::Words(answer.into())).unwrap();
        });
        p.c.run("drag the letter into the box");
        assert_eq!(p.stage.log().contains(&"the owner's mouse".to_string()), mine, "{answer}");
    }
}

#[test]
fn it_waits_as_long_as_it_is_written_and_goes_on_at_once() {
    let s = Stage::new(&[(B, "Stop response"), (B, "New")], |w, n| rename(w, n, "ok"));
    let mut p = play(s.clone(), &["think: x\nwait ready", "think: x\npress \"Copy\"\ndone \"copied\""], 1);
    let t = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        s.change(|w| rename(w, "Stop response", "Copy"));
    });
    assert_eq!(p.c.run("copy the answer when it is ready"), End::Done("copied".into()));
    assert_eq!(p.stage.log(), ["Copy"]);
    let ms = t.elapsed().as_millis();
    assert!((1500..3600).contains(&ms), "{ms}");
}

#[test]
fn money_only_after_a_yes() {
    let shop = || Stage::new(&[(B, "Place your order")], |w, n| rename(w, n, "Thank you"));
    let plan = ["think: x\npress 1\ndone \"ordered\""];
    for (answer, pressed) in [("yes", 1), ("no", 0), ("well, what does it cost", 0)] {
        let mut p = play(shop(), &plan, 1);
        let (say, outs) = (p.say.clone(), p.outs.clone());
        std::thread::spawn(move || {
            while !outs.lock().unwrap().iter().any(|o| matches!(o, Out::Asks(_))) {
                std::thread::sleep(Duration::from_millis(5));
            }
            say.send(Heard::Words(answer.into())).unwrap();
        });
        p.c.run("buy it");
        assert_eq!(p.stage.log().len(), pressed, "{answer}");
    }
}

#[test]
fn done_is_not_believed_when_nothing_was_done() {
    let s = Stage::new(&[(B, "Go"), (B, "Other"), (B, "Third")], |w, n| rename(w, n, "ok"));
    let mut p = play(s, &["think: x\ndone \"I did it\"", "think: x\npress 1\ndone \"Now it is\""], 1);
    assert_eq!(p.c.run("press go for me then rest"), End::Done("Now it is".into()));
    let s = Stage::new(&[(Role::Text, "Total 12"), (B, "a"), (B, "b"), (B, "c")], |_, _| {});
    let mut p = play(s, &["think: x\ndone \"12\""], 1);
    assert_eq!(p.c.run("what is the total?"), End::Done("12".into()));
}

#[test]
fn nothing_that_counts_is_pressed_in_the_middle_of_a_sentence() {
    let s = Stage::new(&[(B, "Send message")], |w, n| rename(w, n, "Sent"));
    let mut p = play(s, &["think: x\npress 1\ndone \"no\"", "think: x\nkey f5\ndone \"changed first\""], 1);
    p.c.talking.store(true, Ordering::SeqCst);
    let (say, talking) = (p.say.clone(), p.c.talking.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        say.send(Heard::Words("no wait, change the date first".into())).unwrap();
        talking.store(false, Ordering::SeqCst);
    });
    p.c.run("tell Omar I come and");
    assert!(!p.stage.log().contains(&"Send message".to_string()), "{:?}", p.stage.log());
}

#[test]
fn nobody_is_invited_who_was_not_spoken_of() {
    let s = Stage::new(&[(B, "Invite Lina Hart to connect"), (B, "Invite Sam Osei to connect"), (B, "Invite Theo Brandt to connect")], |w, n| rename(w, n, "Pending"));
    let mut p = play(s, &["think: x\npress 1\npress 2\npress 3\ndone \"all\"", "done \"Lina is invited\""], 1);
    p.c.run("connect with Lena Hart");
    assert_eq!(p.stage.log(), ["Invite Lina Hart to connect"]);
}

#[test]
fn what_goes_on_with_the_last_request_is_understood_with_it() {
    let s = Stage::new(&[(B, "Invite Lina Hart to connect"), (B, "Invite Theo Brandt to connect"), (B, "Invite Sam Osei to connect")], |w, n| rename(w, n, "Pending"));
    let mut p = play(s, &["think: x\npress 1\ndone \"Lina\"", "think: x\npress \"Invite Theo Brandt to connect\"\ndone \"Theo\""], 1);
    p.c.run("connect with Lina Hart");
    p.c.run("And also with Theo Brandt.");
    assert_eq!(p.stage.log(), ["Invite Lina Hart to connect", "Invite Theo Brandt to connect"]);
    assert!(!super::goes_on("open my mail") && super::goes_on("وثيو براندت أيضا"));
}

#[test]
fn a_text_that_was_not_taken_yet_is_not_written_over() {
    // A list: "Add" takes what stands in the field.
    let s = Stage::new(&[(Role::Field, "New entry"), (B, "Add")], |w, n| {
        if n == "Add" {
            let v = std::mem::take(&mut w.things[0].value);
            let id = w.things.len() as u64 + 1;
            w.things.push(Thing { id, ..Thing::new(Role::Text, &format!("has {v}"), Rect::new(300, id as i32 * 40, 90, 30)) });
        }
    });
    let mut p = play(
        s,
        &["think: x\ntype 1 \"milk\"\ntype 1 \"eggs\"\npress 2\ndone \"All added\"", "think: x\ntype 1 \"milk\"\npress 2\ntype 1 \"eggs\"\npress 2\nlook", "think: x\ndone \"Milk and eggs are on the list\"", "think: x\ndone \"Milk and eggs are on the list\""],
        1,
    );
    assert!(matches!(p.c.run("put milk and eggs on the list"), End::Done(_)));
    let w = p.stage.world.lock().unwrap();
    let on: Vec<&str> = w.things[2..].iter().map(|t| t.name.as_str()).collect();
    assert_eq!(on, ["has milk", "has eggs"]);
}

#[test]
fn a_mind_that_repeats_itself_does_not_press_twice() {
    let go = |name: &'static str| {
        let s = Stage::new(&[(B, name), (B, "Other")], |w, _| w.things[1].value.push('x'));
        let two = "think: x\npress 1\npress 1\npress 1\npress 1";
        let mut p = play(s, &[two, "think: x\npress 1\ndone \"It is in\"", "think: x\ndone \"It is in\"", "think: x\ndone \"It is in\""], 1);
        assert!(matches!(p.c.run("put the red shoe in"), End::Done(_)));
        p.stage.log().len()
    };
    assert_eq!(go("Put in the basket"), 1);
    assert_eq!(go("Next"), 2, "this one is pressed as often as it is wanted");
}

#[test]
fn one_by_one_is_the_whole_kind_when_all_were_asked_for() {
    let s = || Stage::new(&[(B, "Invite Sam Osei to connect"), (B, "Invite Lina Hart to connect"), (B, "Invite Omar Vale to connect")], |w, n| {
        let who = n.trim_start_matches("Invite ").trim_end_matches(" to connect").to_string();
        rename(w, n, &format!("Pending {who}"));
    });
    // Two of three were written down: all three are meant.
    let mut p = play(s(), &["think: x\npress 1\npress 2\ndone \"All invited\"", "think: x\ndone \"All invited\""], 1);
    assert!(matches!(p.c.run("connect with everyone here"), End::Done(_)));
    assert_eq!(p.stage.log().len(), 3);
    let mut p = play(s(), &["think: x\npress 1\ndone \"Invited\"", "think: x\ndone \"Invited\""], 1);
    assert!(matches!(p.c.run("connect with Sam Osei"), End::Done(_)));
    assert_eq!(p.stage.log(), ["Invite Sam Osei to connect"]);
}

#[test]
fn the_example_in_the_rules_is_no_answer() {
    let s = Stage::new(&[(B, "Follow Mina Koll"), (B, "Following Dana Reed")], |_, _| {});
    let mut p = play(s, &["think: Ann Bell: Following; Ben Stone: Follow\ndone \"You can follow Ben Stone.\"", "think: Mina Koll: Follow\ndone \"You can follow Mina Koll.\""], 1);
    assert_eq!(p.c.run("who can I still follow?"), End::Done("You can follow Mina Koll.".into()));
}

#[test]
fn an_address_nobody_named_is_not_gone_to() {
    let s = Stage::new(&[(Role::Field, "Address and search bar"), (B, "Other")], |_, _| {});
    s.change(|w| w.things[0].frame = true);
    let mut p = play(s, &["think: x\ntype 1 \"https://made.up/in/lina\"\nlook", "think: x\npress 2\ndone \"Pressed\"", "think: x\ndone \"Pressed\""], 1);
    p.c.run("press the other one");
    assert_eq!(p.stage.world.lock().unwrap().things[0].value, "");
}

#[test]
fn of_several_radios_the_wanted_one_is_pressed_again_when_it_is_off() {
    let s = Stage::new(&[(Role::Radio, "Weekly"), (Role::Radio, "Never")], |w, n| w.things.iter_mut().for_each(|t| t.state = if t.name == n { "on" } else { "off" }.into()));
    let mut p = play(s, &["think: x\npress 1\npress 2\nlook", "think: x\npress 1\ndone \"Weekly\"", "think: x\ndone \"Weekly\""], 1);
    assert!(matches!(p.c.run("take weekly"), End::Done(_)));
    assert_eq!(p.stage.world.lock().unwrap().things[0].state, "on");
}
