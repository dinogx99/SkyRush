//! The face: a small piece of night sky at the edge of the screen. Its light
//! moves with the voice, flows when the mind thinks, and rests when the work
//! is done. The pointer carries a light of its own, and a frame closes around
//! a thing before it is pressed.

pub mod paint;
pub mod panel;
pub mod speech;
pub mod window;

use std::sync::Arc;

use crate::hand::Aim;
use crate::world::Rect;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mood {
    /// The mind and the ear are still being read in.
    #[default]
    Rising,
    Listening,
    Thinking,
    Doing,
    Waiting,
    Asking,
    Done,
    Failed,
    /// The owner writes instead of speaking.
    Typing,
}

/// A drawing over the screen, with a pen of Sky's own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ink {
    /// The part of the screen it fills.
    pub at: Rect,
    pub lines: Vec<(u32, Vec<(i32, i32)>)>,
    /// The last number: so many letters are there already.
    pub words: Vec<(u32, Rect, String, usize)>,
    /// Places a marker went over.
    pub lights: Vec<Rect>,
    pub until: u64,
}

impl Ink {
    pub fn bare(&self) -> bool {
        self.lines.is_empty() && self.words.is_empty() && self.lights.is_empty()
    }
    /// Grows with everything that is drawn.
    pub fn much(&self) -> usize {
        self.lines.iter().map(|l| l.1.len() + 1).sum::<usize>() + self.words.iter().map(|w| w.3 + 1).sum::<usize>() + self.lights.iter().map(|l| l.w as usize + 1).sum::<usize>()
    }
}

/// So long a drawing stays after its last line.
const DRIES: u64 = 40_000;

/// All that is drawn, set by the parts that work.
#[derive(Clone, Default)]
pub struct Look {
    pub shown: bool,
    pub mood: Mood,
    /// The upper, quiet line and the lower one.
    pub small: String,
    pub text: String,
    pub voice: f32,
    /// ms of the clock when the mood began.
    pub since: u64,
    pub aim: Option<Rect>,
    pub aimed: u64,
    pub press: Option<(i32, i32, u64)>,
    /// Where the program's own pointer is.
    pub at: Option<(i32, i32)>,
    /// The hand uses the pointer.
    pub hand: bool,
    pub written: String,
    /// Gone at this time, unless something happens before.
    pub until: Option<u64>,
    /// What Sky says to the owner in more than a few words.
    pub bubble: Option<Arc<speech::Bubble>>,
    /// What Sky drew over the screen.
    pub ink: Option<Arc<Ink>>,
    /// The settings are to be opened.
    pub panel: bool,
    /// What the settings say about the mind; and whether that is bad news.
    pub note: String,
    pub bad: bool,
}

impl Look {
    pub fn turn(&mut self, mood: Mood, now: u64) {
        if self.mood != mood {
            self.since = now;
        }
        self.mood = mood;
        self.until = None;
        self.shown = true;
    }

    pub fn aims(&mut self, a: Aim, now: u64) {
        match a {
            Aim::At(r) | Aim::Type(r) => {
                // The same thing a little further on: the frame stays closed.
                let near = self.aim.is_some_and(|o| (o.w - r.w).abs() < 4 && (o.h - r.h).abs() < 4 && (o.x - r.x).abs() < 200);
                if !near {
                    self.aimed = now;
                }
                self.aim = Some(r);
                self.hand = true;
            }
            Aim::Way(x, y) => {
                self.at = Some((x, y));
                self.hand = true;
            }
            Aim::Press(x, y) => self.press = Some((x, y, now)),
            Aim::Sheet(r) => {
                let i = Arc::make_mut(self.ink.get_or_insert_default());
                i.at = if i.bare() { r } else { i.at.with(&r) };
                i.until = now + DRIES;
            }
            Aim::Word(c, at, words, n) => {
                let i = Arc::make_mut(self.ink.get_or_insert_default());
                i.until = now + DRIES;
                match i.words.last_mut() {
                    Some(l) if n > 1 => l.3 = n,
                    _ => i.words.push((c, at, words, n)),
                }
            }
            Aim::Light(r, new) => {
                let i = Arc::make_mut(self.ink.get_or_insert_default());
                i.until = now + DRIES;
                match i.lights.last_mut() {
                    Some(l) if !new => *l = r,
                    _ => i.lights.push(r),
                }
            }
            Aim::Ink(colour, x, y, new) => {
                let i = Arc::make_mut(self.ink.get_or_insert_default());
                i.until = now + DRIES;
                match i.lines.last_mut() {
                    Some(l) if !new => l.1.push((x, y)),
                    _ => i.lines.push((colour, vec![(x, y)])),
                }
            }
            Aim::Wipe => self.ink = None,
            Aim::Away => {
                self.aim = None;
                self.hand = false;
            }
        }
    }
}

/// What it says when it is ready; one a day.
pub const HELLO: [&str; 7] = ["Clear skies. Say “Sky”.", "Up here if you need me.", "Horizon’s yours. Say “Sky”.", "Wind’s good. Where to?", "Looking up. Say “Sky”.", "Wings out. Say “Sky”.", "All blue. Your move."];

/// A value that runs after its goal like something with weight.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    pub fn new(at: f32) -> Spring {
        Spring { at, speed: 0.0 }
    }
    pub fn to(&mut self, goal: f32, dt: f32) -> f32 {
        // Close to critical damping: quick, and hardly over the goal.
        const K: f32 = 210.0;
        const C: f32 = 25.0;
        let steps = (dt / 0.004).ceil().max(1.0);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            self.speed += ((goal - self.at) * K - self.speed * C) * h;
            self.at += self.speed * h;
        }
        self.at
    }
}

/// 0 to 1 with a small swing over the end, for the frame that closes.
pub fn snap(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_and_does_not_shake() {
        let mut s = Spring::new(0.0);
        let mut most = 0f32;
        for _ in 0..60 {
            most = most.max(s.to(100.0, 0.016));
        }
        assert!((s.at - 100.0).abs() < 0.5 && most < 106.0, "{} {most}", s.at);
        assert!(snap(0.0).abs() < 0.01 && (snap(1.0) - 1.0).abs() < 0.001 && snap(0.7) > 1.0);
    }

    #[test]
    fn the_frame_closes_once_for_a_thing_that_moves() {
        let mut l = Look::default();
        l.aims(Aim::At(Rect::new(0, 0, 80, 30)), 100);
        l.aims(Aim::At(Rect::new(30, 0, 80, 30)), 300);
        assert_eq!(l.aimed, 100);
        l.aims(Aim::At(Rect::new(30, 0, 300, 30)), 400);
        assert_eq!(l.aimed, 400);
        l.aims(Aim::Away, 500);
        assert!(l.aim.is_none() && !l.hand);
    }
}
