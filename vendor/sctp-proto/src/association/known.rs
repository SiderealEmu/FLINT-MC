//! What is remembered of the line to somebody after they have left, so that they need not
//! wait for it to be measured again when they come back (Careful Resume, RFC 9959).

use alloc::sync::Arc;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use core::time::Duration;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread_local;

/// What a line carried.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Bytes a second.
    pub speed: f64,
    /// The shortest time there and back.
    pub rtt: Duration,
}

/// A place for what is known of one line. Whoever starts an association inside
/// [`with_known`] uses it and keeps it up to date.
#[derive(Debug, Default)]
pub struct Known {
    line: Mutex<Option<Line>>,
    /// The shortest round trip of the last seconds in microseconds, plus one (0: none yet).
    now: AtomicU64,
}

impl Known {
    /// A line of which this is known.
    pub fn new(line: Option<Line>) -> Known {
        Known { line: Mutex::new(line), now: AtomicU64::new(0) }
    }

    /// What is known now.
    pub fn get(&self) -> Option<Line> {
        *self.lock()
    }

    /// How long the line takes there and back these days: the shortest of the last seconds.
    pub fn round_trip(&self) -> Option<Duration> {
        self.now.load(Relaxed).checked_sub(1).map(Duration::from_micros)
    }

    pub(crate) fn takes(&self, rtt: Duration) {
        self.now.store(rtt.as_micros() as u64 + 1, Relaxed);
    }

    /// Nothing is known any more.
    pub(crate) fn take(&self) -> Option<Line> {
        self.lock().take()
    }

    /// `whole`: the line was seen full, so this is its speed. Otherwise it carries at least this.
    pub(crate) fn set(&self, line: Line, whole: bool) {
        let mut now = self.lock();
        if whole || now.is_none_or(|n| n.speed < line.speed) {
            *now = Some(line);
        }
    }

    pub(crate) fn current() -> Option<Arc<Known>> {
        CURRENT.with(|c| c.borrow().clone())
    }

    fn lock(&self) -> MutexGuard<'_, Option<Line>> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Known>>> = const { RefCell::new(None) };
}

/// Associations that begin while `f` runs go along the line that `known` is about.
/// (`str0m` makes the association itself and has no word for this.)
pub fn with_known<R>(known: &Arc<Known>, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Arc<Known>>);
    impl Drop for Back {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(CURRENT.with(|c| c.borrow_mut().replace(known.clone())));
    f()
}
