//! The small files of a world (players, scores, maps...) are written whole, whenever the game
//! or a thread of its gets to it. While a backup copies those that have changed, which takes
//! moments, whoever wants to write one waits here, so all of them are of the same moment.

use parking_lot::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static SHUT: AtomicBool = AtomicBool::new(false);
static WAIT: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

/// The game is never held up for longer than this: a file that is written after all is a
/// little newer than the rest of the backup.
const AT_MOST: Duration = Duration::from_secs(1);

/// To be called before a file in the world's folder is written.
pub fn pass() {
    if !SHUT.load(Ordering::Acquire) {
        return;
    }
    let until = Instant::now() + AT_MOST;
    let mut g = WAIT.0.lock();
    while SHUT.load(Ordering::Acquire) && !WAIT.1.wait_until(&mut g, until).timed_out() {}
}

/// Nobody passes until this is dropped.
pub struct Shut(());

pub fn shut() -> Shut {
    SHUT.store(true, Ordering::Release);
    Shut(())
}

impl Drop for Shut {
    fn drop(&mut self) {
        SHUT.store(false, Ordering::Release);
        drop(WAIT.0.lock());
        WAIT.1.notify_all();
    }
}
