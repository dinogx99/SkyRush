//! The owner's own hands. When they write or press in the window the work is
//! in, the work steps back, waits until they rest, and looks again: nothing
//! is done on a picture of the screen from before. Which keys were pressed is
//! never looked at, only that there were some.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static LAST: AtomicU64 = AtomicU64::new(0);

/// So long the hands have to rest before the work goes on.
const REST: u64 = 800;

/// A moment, to ask later whether the owner came in after it.
pub fn now() -> u64 {
    static BORN: OnceLock<Instant> = OnceLock::new();
    BORN.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// The owner pressed something in the window of the work.
pub fn came() {
    LAST.store(now(), Ordering::SeqCst);
}

pub fn since(moment: u64) -> bool {
    LAST.load(Ordering::SeqCst) > moment
}

pub fn rests() -> bool {
    let l = LAST.load(Ordering::SeqCst);
    l == 0 || now().saturating_sub(l) > REST
}

/// Until the hands rest. False: `stop` came first, or they never do.
pub fn wait(stop: impl Fn() -> bool) -> bool {
    let began = Instant::now();
    while !rests() {
        if stop() || began.elapsed() > Duration::from_secs(120) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    true
}
