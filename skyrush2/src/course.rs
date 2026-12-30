//! The course of things: everything that happens, in one row and in its
//! order, whoever did it: what the owner said, what Sky did and what came of
//! it, and what the owner's own hands did meanwhile. Every thought begins
//! with it. It lives in memory only and forgets by itself.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// So long something is remembered, and so many things.
const KEEPS: (Duration, usize) = (Duration::from_secs(900), 10);

#[derive(Debug, Default)]
pub struct Course(Mutex<VecDeque<(Instant, String)>>);

impl Course {
    pub fn add(&self, what: impl Into<String>) {
        let what = what.into();
        let mut all = self.0.lock().unwrap();
        // The same twice after each other tells nothing new.
        if all.back().is_some_and(|b| b.1 == what) {
            all.pop_back();
        }
        all.push_back((Instant::now(), what));
        while all.len() > KEEPS.1 {
            all.pop_front();
        }
    }

    /// Words of the owner.
    pub fn said(&self, w: &str) {
        self.add(format!("\"{}\"", quiet(w)));
    }

    /// Oldest first.
    pub fn lately(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().filter(|x| x.0.elapsed() < KEEPS.0).map(|x| x.1.clone()).collect()
    }
}

/// One line without quotes of its own.
pub fn quiet(s: &str) -> String {
    s.replace('"', "'").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_the_order_and_not_too_much() {
        let c = Course::default();
        (0..14).for_each(|i| c.said(&format!("word \"{i}\"")));
        c.said("word '13'");
        let l = c.lately();
        assert_eq!((l.len(), l[0].as_str(), l[9].as_str()), (10, "\"word '4'\"", "\"word '13'\""));
    }
}
