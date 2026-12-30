//! The settings: which lines there are, what stands in them and what a press
//! on them does. How they look is in `paint/panel.rs`.

use crate::settings::{FIRMS, HEARS, LOCALS, OWN, SPEAKS, STAYS, Settings, firm_of};
use crate::vault::{self, Secret};

use super::window::Touch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Thinks,
    Local,
    Company,
    Address,
    Model,
    Key,
    Hears,
    Speaks,
    Microphone,
    Stays,
    Hides,
    Diary,
    /// Only to be read.
    Note,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// One of several, with an arrow at each end.
    Pick(String),
    /// Two words side by side; the second is chosen.
    Two(&'static str, &'static str, bool),
    Switch(bool),
    /// A field; with a word on a button behind it.
    Write { text: String, hint: String, button: &'static str },
    /// Small words over the whole width; a warning or not.
    Note(String, bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub row: Row,
    pub label: &'static str,
    pub kind: Kind,
}

pub const WIDE: f32 = 560.0;
pub const HEAD: f32 = 76.0;
/// Where the right half begins, and where it ends.
pub const MID: f32 = 210.0;
pub const END: f32 = WIDE - 28.0;
pub const PUSH: f32 = 78.0;

impl Line {
    pub fn high(&self) -> f32 {
        match &self.kind {
            Kind::Note(t, _) if t.chars().count() > 84 => 42.0,
            Kind::Note(..) => 26.0,
            _ => 44.0,
        }
    }
}

/// What a press at a place means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Close,
    /// The head: the window is moved with it.
    Move,
    Back(Row),
    On(Row),
    Push(Row),
}

#[derive(Default)]
pub struct Panel {
    /// The field that is written in, and what stands in it.
    pub writes: Option<Row>,
    pub typed: String,
    /// Is there a key for the company that is chosen?
    pub key: bool,
    pub microphones: Vec<(String, String)>,
}

/// The next one in a list, or the one before.
fn next<T: PartialEq>(all: &[T], now: &T, back: bool) -> usize {
    let i = all.iter().position(|x| x == now);
    match (i, back) {
        (None, _) => 0,
        (Some(i), false) => (i + 1) % all.len(),
        (Some(i), true) => (i + all.len() - 1) % all.len(),
    }
}

fn name(all: &[(&str, &str)], id: &str) -> String {
    all.iter().find(|a| a.0 == id).unwrap_or(&all[0]).1.into()
}

impl Panel {
    /// Looks up what may have changed since the last time.
    pub fn look(&mut self, s: &Settings) {
        self.key = !s.company.is_empty() && vault::get(&s.company).is_some();
    }

    pub fn lines(&self, s: &Settings, note: &str, failed: bool) -> Vec<Line> {
        let line = |row, label, kind| Line { row, label, kind };
        let mut all = vec![line(Row::Thinks, "My mind", Kind::Two("This computer", "A company", !s.company.is_empty()))];
        let writes = |row: Row, text: String, hint: &str, button| {
            let here = self.writes == Some(row);
            Kind::Write { text: if here { self.typed.clone() } else { text }, hint: hint.into(), button }
        };
        if let Some(f) = firm_of(&s.company) {
            all.push(line(Row::Company, "Company", Kind::Pick(f.name.into())));
            if f.id == OWN {
                all.push(line(Row::Address, "Address", writes(Row::Address, s.base(f), "http://127.0.0.1:1234/v1", "")));
            }
            all.push(line(Row::Model, "Model", if self.writes == Some(Row::Model) { writes(Row::Model, String::new(), "name of the model", "") } else { Kind::Pick(s.model(f)) }));
            let on = self.writes == Some(Row::Key);
            let dots = if self.key { "••••••••••••".into() } else { String::new() };
            let mut key = writes(Row::Key, dots, if f.id == OWN { "only if it wants one" } else { "paste your key here" }, if on && self.key && self.typed.is_empty() { "Remove" } else { "Check" });
            if let Kind::Write { text, .. } = &mut key
                && on
            {
                *text = "•".repeat(self.typed.chars().count().min(40));
            }
            all.push(line(Row::Key, "Key", key));
            let own = f.id == OWN;
            all.push(line(Row::Note, "", Kind::Note(if own { "What I hear and what is on your screen goes to this server.".into() } else { format!("With each order your words and what is on the screen go to {}, on your bill. The key stays in the safe of Windows.", f.name) }, !own)));
        } else {
            all.push(line(Row::Local, "Model", Kind::Pick(name(&LOCALS, &s.local))));
        }
        if !note.is_empty() {
            all.push(line(Row::Note, "", Kind::Note(note.into(), failed)));
        }
        all.push(line(Row::Hears, "You speak", Kind::Pick(name(&HEARS, &s.hears))));
        all.push(line(Row::Speaks, "I answer in", Kind::Pick(name(&SPEAKS, &s.speaks))));
        all.push(line(Row::Microphone, "Microphone", Kind::Pick(if s.microphone.0.is_empty() { "The one Windows uses".into() } else { s.microphone.1.clone() })));
        all.push(line(Row::Stays, "After “Sky” I listen for", Kind::Pick(name(&STAYS, &s.stays))));
        all.push(line(Row::Hides, "Hide when there is nothing to do", Kind::Switch(s.hides)));
        all.push(line(Row::Diary, "Keep a diary on this computer", Kind::Switch(s.diary)));
        all
    }

    pub fn high(lines: &[Line]) -> f32 {
        HEAD + lines.iter().map(Line::high).sum::<f32>() + 18.0
    }

    pub fn hit(lines: &[Line], x: f32, y: f32) -> Option<Hit> {
        if !(0.0..WIDE).contains(&x) || y < 0.0 {
            return None;
        }
        if y < HEAD - 8.0 {
            return Some(if x > WIDE - 60.0 { Hit::Close } else { Hit::Move });
        }
        let mut top = HEAD;
        for l in lines {
            if (top..top + l.high()).contains(&y) {
                return match &l.kind {
                    Kind::Note(..) => None,
                    Kind::Switch(_) => Some(Hit::On(l.row)),
                    _ if !(MID..END).contains(&x) => None,
                    Kind::Pick(_) if x < MID + 40.0 => Some(Hit::Back(l.row)),
                    // The name of the model can be written too.
                    Kind::Pick(_) if l.row == Row::Model && x < END - 40.0 => Some(Hit::Push(l.row)),
                    Kind::Two(..) if x < (MID + END) / 2.0 => Some(Hit::Back(l.row)),
                    Kind::Write { button, .. } if !button.is_empty() && x > END - PUSH => Some(Hit::Push(l.row)),
                    _ => Some(Hit::On(l.row)),
                };
            }
            top += l.high();
        }
        None
    }

    /// The field is left: what was written counts.
    pub fn done(&mut self, s: &mut Settings) -> Vec<Touch> {
        let t = std::mem::take(&mut self.typed);
        let t = t.trim().to_string();
        let mut out = Vec::new();
        match self.writes.take() {
            Some(Row::Key) if !t.is_empty() => {
                self.key = true;
                out.push(Touch::Key(s.company.clone(), Some(Secret(t))));
            }
            Some(Row::Model) if !t.is_empty() => {
                s.models.insert(s.company.clone(), t);
                out.push(Touch::Settings(Box::new(s.clone())));
            }
            Some(Row::Address) if !t.is_empty() => {
                s.address = t.trim_end_matches('/').into();
                out.push(Touch::Settings(Box::new(s.clone())));
            }
            _ => {}
        }
        out
    }

    /// A press on a line; `s` is changed with it.
    pub fn press(&mut self, h: Hit, s: &mut Settings) -> Vec<Touch> {
        // "Remove" stands there only while the empty key field is written in.
        if h == Hit::Push(Row::Key) && self.writes == Some(Row::Key) && self.key && self.typed.is_empty() {
            (self.writes, self.key) = (None, false);
            return vec![Touch::Key(s.company.clone(), None)];
        }
        if h == Hit::On(self.writes.unwrap_or(Row::Note)) {
            return Vec::new();
        }
        let mut out = self.done(s);
        let was = s.clone();
        let (row, back) = match h {
            Hit::Back(r) => (r, true),
            Hit::On(r) | Hit::Push(r) => (r, false),
            Hit::Close | Hit::Move => return out,
        };
        let pick = |all: &[(&str, &str)], now: &str| all[next(&all.iter().map(|a| a.0).collect::<Vec<_>>(), &now, back)].0.to_string();
        match row {
            Row::Thinks if back => s.company.clear(),
            Row::Thinks => s.company = s.last.clone(),
            Row::Local => s.local = pick(&LOCALS, &s.local),
            Row::Company => {
                s.company = FIRMS[next(&FIRMS.iter().map(|f| f.id).collect::<Vec<_>>(), &s.company.as_str(), back)].id.into();
                s.last = s.company.clone();
            }
            Row::Model if h == Hit::Push(Row::Model) => self.writes = Some(Row::Model),
            Row::Model => {
                if let Some(f) = firm_of(&s.company) {
                    let m = s.model(f);
                    s.models.insert(f.id.into(), f.models[next(f.models, &m.as_str(), back)].into());
                }
            }
            Row::Key if h == Hit::Push(Row::Key) => out.push(Touch::Check),
            Row::Key => self.writes = Some(Row::Key),
            Row::Address => {
                self.writes = Some(Row::Address);
                self.typed = s.address.clone();
            }
            Row::Hears => s.hears = pick(&HEARS, &s.hears),
            Row::Speaks => s.speaks = pick(&SPEAKS, &s.speaks),
            Row::Microphone => {
                let all: Vec<(String, String)> = std::iter::once(Default::default()).chain(self.microphones.iter().cloned()).collect();
                s.microphone = all[next(&all, &s.microphone, back)].clone();
            }
            Row::Stays => s.stays = pick(&STAYS, &s.stays),
            Row::Hides => s.hides = !s.hides,
            Row::Diary => s.diary = !s.diary,
            Row::Note => {}
        }
        if *s != was {
            if s.company != was.company {
                self.look(s);
            }
            out.push(Touch::Settings(Box::new(s.clone())));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn middle(lines: &[Line], row: Row) -> f32 {
        let i = lines.iter().position(|l| l.row == row).unwrap();
        HEAD + lines[..i].iter().map(Line::high).sum::<f32>() + lines[i].high() / 2.0
    }

    #[test]
    fn every_line_answers_where_it_stands() {
        let (p, s) = (Panel::default(), Settings { company: "openai".into(), ..Default::default() });
        let l = p.lines(&s, "", false);
        assert_eq!(Panel::hit(&l, 540.0, 30.0), Some(Hit::Close));
        assert_eq!(Panel::hit(&l, MID + 10.0, middle(&l, Row::Company)), Some(Hit::Back(Row::Company)));
        assert_eq!(Panel::hit(&l, END - 10.0, middle(&l, Row::Company)), Some(Hit::On(Row::Company)));
        assert_eq!(Panel::hit(&l, 350.0, middle(&l, Row::Model)), Some(Hit::Push(Row::Model)));
        assert_eq!(Panel::hit(&l, END - 10.0, middle(&l, Row::Key)), Some(Hit::Push(Row::Key)));
        assert_eq!(Panel::hit(&l, 40.0, middle(&l, Row::Diary)), Some(Hit::On(Row::Diary)));
        assert_eq!(Panel::hit(&l, 40.0, Panel::high(&l) + 5.0), None);
    }

    #[test]
    fn from_this_computer_to_a_company_and_back() {
        let (mut p, mut s) = (Panel::default(), Settings { last: "own".into(), ..Default::default() });
        assert_eq!(p.press(Hit::On(Row::Thinks), &mut s).len(), 1);
        assert_eq!(s.company, "own");
        assert!(p.press(Hit::On(Row::Address), &mut s).is_empty());
        p.typed = "http://127.0.0.1:9/v1/".into();
        // Another line is pressed: what was written counts.
        assert_eq!(p.press(Hit::Push(Row::Model), &mut s).len(), 1);
        assert_eq!(s.address, "http://127.0.0.1:9/v1");
        p.typed = "a-model".into();
        p.done(&mut s);
        assert_eq!(s.models["own"], "a-model");
        p.press(Hit::Back(Row::Thinks), &mut s);
        assert!(s.company.is_empty() && s.last == "own");
        // The same choice again changes nothing.
        assert!(p.press(Hit::Back(Row::Thinks), &mut s).is_empty());
    }

    #[test]
    fn a_key_is_given_on_and_shown_only_as_dots() {
        let (mut p, mut s) = (Panel::default(), Settings { company: "own".into(), ..Default::default() });
        p.press(Hit::On(Row::Key), &mut s);
        p.typed = "abc".into();
        assert!(!format!("{:?}", p.lines(&s, "", false)).contains("abc"));
        let out = p.press(Hit::Push(Row::Key), &mut s);
        assert_eq!(out, [Touch::Key("own".into(), Some(Secret("abc".into()))), Touch::Check]);
        p.press(Hit::On(Row::Key), &mut s);
        assert_eq!(p.press(Hit::Push(Row::Key), &mut s), [Touch::Key("own".into(), None)]);
    }
}
