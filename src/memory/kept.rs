//! Tools and buffers that are dear to make, kept for the next one who needs them.
//!
//! A compressor takes 300 KB, a path search a few hundred, the buffers for a chunk's light and
//! biomes as much again. A set for each thread is the usual way to have them at hand, and it
//! costs that many times the number of threads, for good: a thread that did one such thing in
//! its life holds on to everything for it, and nobody but itself can take it away while it
//! sleeps.
//!
//! Here they belong to the server. Who needs one takes it and puts it back, so there are only as
//! many as were ever in use at the same time. What was put back last is taken first. The others
//! sink to the bottom, where [`put_away`] finds those nobody has needed for a while.

use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Tools of one kind, those that nobody has in hand.
pub struct Kept<T: 'static> {
    /// With the round in which each was put back, so the oldest is the first.
    free: Mutex<Vec<(u32, T)>>,
    /// Whether [`put_away`] knows of it.
    known: AtomicBool,
}

/// How often [`put_away`] was called.
static ROUND: AtomicU32 = AtomicU32::new(0);

/// Which round it is, for those who note when something was last of use.
#[inline]
pub fn round() -> u32 {
    ROUND.load(Ordering::Relaxed)
}

/// From now on `k` is asked, too, whenever things are put away.
pub fn know(k: &'static (dyn PutAway + Sync)) {
    ALL.lock().push(k);
}

static ALL: Mutex<Vec<&'static (dyn PutAway + Sync)>> = Mutex::new(Vec::new());

/// What [`put_away`] goes through.
pub trait PutAway {
    fn put_away(&self, now: u32);
}

/// Drops what has not been in use since the call before the last.
pub fn put_away() {
    let now = ROUND.fetch_add(1, Ordering::Relaxed) + 1;
    // (Dropping a tool never comes back here, so the list may stay locked.)
    ALL.lock().iter().for_each(|k| k.put_away(now));
}

impl<T: Send> Kept<T> {
    pub const fn new() -> Kept<T> {
        Kept { free: Mutex::new(Vec::new()), known: AtomicBool::new(false) }
    }

    /// The one used last, if there is one.
    #[inline]
    pub fn take(&'static self) -> Option<T> {
        self.free.lock().pop().map(|(_, t)| t)
    }

    #[inline]
    pub fn put(&'static self, t: T) {
        self.free.lock().push((round(), t));
        if !self.known.load(Ordering::Relaxed) && !self.known.swap(true, Ordering::Relaxed) {
            know(self);
        }
    }

    /// Lends one out, a new one if there is none. (Nobody waits for another's.)
    #[inline]
    pub fn with<R>(&'static self, new: impl FnOnce() -> T, f: impl FnOnce(&mut T) -> R) -> R {
        let mut t = self.take().unwrap_or_else(new);
        let r = f(&mut t);
        self.put(t);
        r
    }
}

impl<T: Send> PutAway for Kept<T> {
    fn put_away(&self, now: u32) {
        let old: Vec<(u32, T)> = {
            let mut free = self.free.lock();
            let n = free.iter().take_while(|(put, _)| now.wrapping_sub(*put) >= 2).count();
            let old = free.drain(..n).collect();
            if free.is_empty() {
                *free = Vec::new();
            }
            old
        };
        drop(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One after the other they share one tool, side by side each has its own, and what is not
    /// used goes after two rounds.
    #[test]
    fn tools_are_shared_and_put_away() {
        // (Other tests may call `put_away` meanwhile, so the rounds are this one's own.)
        static K: Kept<Vec<u8>> = Kept::new();
        K.with(Vec::new, |a| {
            a.push(1);
            K.with(Vec::new, |b| b.push(2));
        });
        K.with(Vec::new, |a| assert_eq!(a, &[1], "the one put back last"));
        assert_eq!(K.free.lock().len(), 2);
        let now = K.free.lock()[0].0;
        K.put_away(now.wrapping_add(1));
        assert_eq!(K.free.lock().len(), 2);
        K.free.lock()[1].0 = now.wrapping_add(1);
        K.put_away(now.wrapping_add(2));
        assert_eq!(K.free.lock().iter().map(|(_, t)| t[0]).collect::<Vec<_>>(), [1]);
        K.put_away(now.wrapping_add(3));
        assert!(K.free.lock().is_empty());
        assert!(ALL.lock().iter().any(|k| std::ptr::addr_eq(*k, &K)));
    }
}
