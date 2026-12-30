//! The mind: a model on this computer that writes a whole plan at once.

pub mod company;
pub mod draw;
pub mod engine;
pub mod find;
pub mod http;
pub mod page;
pub mod plan;
pub mod sense;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the mind is given for one thought.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub rules: String,
    pub text: String,
    /// JPEG of the window, when the list alone does not tell enough.
    pub picture: Option<Vec<u8>>,
    pub grammar: String,
    /// Tokens it may write; 0: as many as a plan takes.
    pub most: u32,
}

/// Something that thinks. `line` gets every line as soon as it is written and
/// says whether to go on: the hand begins with the first step while the last
/// ones are still being thought.
pub trait Mind: Send + Sync {
    /// For the settings and the diary.
    fn name(&self) -> String {
        String::new()
    }
    /// False when it ended by itself.
    fn alive(&self) -> bool {
        true
    }
    /// Is there room for this page?
    fn fits(&self, page: &Page) -> bool;
    fn think(&self, page: &Page, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), String>;
    /// What was meant by these words? None: it could not be told.
    fn sense(&self, _heard: &str, _scene: &sense::Scene) -> Option<sense::Sense> {
        None
    }
}

/// The mind that is chosen now. Another one can take its place while the
/// program runs; whoever thinks waits until it is there.
#[derive(Default)]
pub struct Turn(Mutex<Option<Arc<dyn Mind>>>);

impl Turn {
    pub fn now(&self) -> Option<Arc<dyn Mind>> {
        self.0.lock().unwrap().clone()
    }
    pub fn set(&self, m: Option<Arc<dyn Mind>>) {
        let old = std::mem::replace(&mut *self.0.lock().unwrap(), m);
        drop(old);
    }
    fn there(&self, stop: &AtomicBool) -> Option<Arc<dyn Mind>> {
        let began = Instant::now();
        loop {
            let m = self.now();
            if m.is_some() || stop.load(Ordering::SeqCst) || began.elapsed() > Duration::from_secs(60) {
                return m;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

impl Mind for Turn {
    fn name(&self) -> String {
        self.now().map(|m| m.name()).unwrap_or_default()
    }
    fn alive(&self) -> bool {
        self.now().is_none_or(|m| m.alive())
    }
    fn fits(&self, page: &Page) -> bool {
        self.there(&AtomicBool::new(false)).is_none_or(|m| m.fits(page))
    }
    fn think(&self, page: &Page, stop: &AtomicBool, line: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        self.there(stop).ok_or("my mind is not there")?.think(page, stop, line)
    }
    fn sense(&self, heard: &str, scene: &sense::Scene) -> Option<sense::Sense> {
        self.now()?.sense(heard, scene)
    }
}
