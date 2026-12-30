//! The eye: while something is to be done it never stops looking at the front
//! window. Everybody asks it for the world as it is now; nobody works with a
//! picture from before.

pub mod ground;
pub mod picture;
pub mod read;
pub mod windows;

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::world::{Mark, Rect, World};

/// What lies under a point of the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Under {
    /// The thing itself or a part of it.
    It,
    /// Something else, with this name.
    Other(String),
    /// Only the page as a whole: often what lies there has no name.
    Page,
    /// A window of somebody else lies over ours at this place.
    Behind,
    /// Windows does not tell.
    Unknown,
}

/// What a thing can be asked for by its name, without a pointer.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Press,
    Write(String),
    /// A slider to this number.
    Slide(f64),
    /// The menu of the right button.
    Menu,
    /// Down or up by a page; the thing only tells the window.
    Roll(bool),
}

/// What the conductor and the hand need of an eye.
pub trait Sight: Send + Sync {
    fn now(&self) -> Arc<World>;
    /// A look that began after this call.
    fn fresh(&self) -> Arc<World>;
    /// The next world that is newer than `seq`, or None after `wait`.
    fn next(&self, seq: u64, wait: Duration) -> Option<Arc<World>>;
    fn under(&self, x: i32, y: i32, what: &Mark) -> Under;
    /// Does what is typed now go into this? None: Windows does not tell.
    fn writes(&self, into: &Mark) -> Option<bool>;
    /// Ask the thing itself. False: it cannot do that.
    fn act(&self, _what: &Mark, _act: &Act) -> bool {
        false
    }
    /// Marks this passage of a text in the window. Gives where it begins and
    /// ends; None: it is not there.
    fn select(&self, _window: isize, _words: &str) -> Option<Rect> {
        None
    }
    /// The tabs of browser windows that are not in front.
    fn tabs(&self) -> Vec<(isize, Mark)>;
    /// JPEG of the front window.
    fn picture(&self) -> Option<Vec<u8>>;
    /// Every pixel of the front window, or of the whole screen, and where
    /// that is.
    fn pixels(&self, _all: bool) -> Option<(Rect, Vec<u8>)> {
        None
    }
    /// Where the front window is empty, and how light it is there.
    fn ground(&self) -> Option<ground::Ground>;
}

#[derive(Default)]
struct State {
    world: Arc<World>,
    /// Looks that were begun and that were finished.
    looks: u64,
    awake: bool,
    end: bool,
}

struct Shared {
    state: Mutex<State>,
    bell: Condvar,
    born: Instant,
}

pub struct Eye {
    shared: Arc<Shared>,
    hits: Mutex<Option<read::Reader>>,
}

/// Between two looks while it works.
const REST: Duration = Duration::from_millis(14);
/// The longest wait for a look: a window that hangs gives none.
const LONGEST: Duration = Duration::from_millis(4000);

impl Eye {
    pub fn open() -> Result<Eye, String> {
        let shared = Arc::new(Shared { state: Mutex::default(), bell: Condvar::new(), born: Instant::now() });
        let s = shared.clone();
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("eye".into())
            .spawn(move || {
                let mut reader = match read::Reader::new() {
                    Ok(r) => r,
                    Err(e) => return drop(tell.send(Err(e))),
                };
                let _ = tell.send(Ok(()));
                watch(&s, &mut reader);
            })
            .map_err(|e| e.to_string())?;
        told.recv().map_err(|e| e.to_string())??;
        Ok(Eye { shared, hits: Mutex::new(None) })
    }

    /// A question beside the constant look.
    fn ask<T>(&self, what: impl FnOnce(&read::Reader) -> T) -> Option<T> {
        let mut r = self.hits.lock().unwrap();
        if r.is_none() {
            *r = read::Reader::new().ok();
        }
        r.as_ref().map(what)
    }

    /// Asleep it does not look at anything.
    pub fn wake(&self, awake: bool) {
        self.shared.state.lock().unwrap().awake = awake;
        self.shared.bell.notify_all();
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().end = true;
        self.shared.bell.notify_all();
    }
}

fn watch(s: &Shared, reader: &mut read::Reader) {
    loop {
        {
            let mut st = s.state.lock().unwrap();
            while !st.awake && !st.end {
                st = s.bell.wait(st).unwrap();
            }
            if st.end {
                return;
            }
        }
        let old = s.state.lock().unwrap().world.clone();
        let new = reader.look();
        let mut st = s.state.lock().unwrap();
        st.looks += 1;
        if let Some(mut w) = new {
            let moved = w.things.iter().map(|t| t.at).ne(old.things.iter().map(|t| t.at));
            if moved || w.differs(&old) {
                w.seq = old.seq + 1;
                w.changed = if w.differs(&old) { s.born.elapsed().as_millis() as u64 } else { old.changed };
                st.world = Arc::new(w);
            }
        }
        drop(st);
        s.bell.notify_all();
        std::thread::sleep(REST);
    }
}

impl Sight for Eye {
    fn now(&self) -> Arc<World> {
        self.shared.state.lock().unwrap().world.clone()
    }

    fn fresh(&self) -> Arc<World> {
        let st = self.shared.state.lock().unwrap();
        // The look that runs now may have begun before the call: one more.
        let want = st.looks + 2;
        self.shared.bell.wait_timeout_while(st, LONGEST, |s| s.looks < want && s.awake && !s.end).unwrap().0.world.clone()
    }

    fn next(&self, seq: u64, wait: Duration) -> Option<Arc<World>> {
        let st = self.shared.state.lock().unwrap();
        let (st, _) = self.shared.bell.wait_timeout_while(st, wait, |s| s.world.seq <= seq && !s.end).unwrap();
        (st.world.seq > seq).then(|| st.world.clone())
    }

    fn under(&self, x: i32, y: i32, what: &Mark) -> Under {
        self.ask(|r| r.under(x, y, what)).unwrap_or(Under::Unknown)
    }

    fn writes(&self, into: &Mark) -> Option<bool> {
        self.ask(|r| r.writes(into)).flatten()
    }

    fn act(&self, what: &Mark, act: &Act) -> bool {
        self.ask(|r| r.act(what, act)).unwrap_or(false)
    }

    fn select(&self, window: isize, words: &str) -> Option<Rect> {
        self.ask(|r| r.select(window, words)).flatten()
    }

    fn tabs(&self) -> Vec<(isize, Mark)> {
        let others = self.now().others.clone();
        self.ask(|r| others.iter().flat_map(|w| r.tabs(w.handle)).collect()).unwrap_or_default()
    }

    fn picture(&self) -> Option<Vec<u8>> {
        picture::window(&self.now().window)
    }

    fn pixels(&self, all: bool) -> Option<(Rect, Vec<u8>)> {
        let front = self.now().window.clone();
        if !all {
            return picture::pixels(&front);
        }
        let at = crate::face::window::whole();
        Some((at, picture::shown(at, &front)))
    }

    fn ground(&self) -> Option<ground::Ground> {
        let (at, px) = picture::pixels(&self.now().window)?;
        Some(ground::Ground::new(at, &px))
    }
}
