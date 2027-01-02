//! Who is told what a game has, moment for moment: a helper tells its lead (`shelf`), and a lead the machine that
//! stands in for it (`twin`).

use crate::world::region::Raw;
use parking_lot::{Condvar, Mutex};
use std::time::Duration;

/// Where the last moment ends.
#[derive(Default)]
pub struct Cut(Mutex<Under>, Condvar);

#[derive(Default)]
struct Under {
    way: bool,
    late: bool,
}

impl Cut {
    /// False: another moment is still on its way.
    pub fn begins(&self) -> bool {
        let mut u = self.0.lock();
        !std::mem::replace(&mut u.way, true)
    }

    /// The game goes on: what it saves of players from now on is newer.
    pub fn goes_on(&self) {
        self.0.lock().late = true;
    }

    pub fn is_late(&self) -> bool {
        self.0.lock().late
    }

    pub fn is_over(&self) {
        *self.0.lock() = Under::default();
        self.1.notify_all();
    }

    /// Waits until no moment is on its way, for as long as `there` says that somebody hears it.
    pub fn rests(&self, there: impl Fn() -> bool) {
        let mut u = self.0.lock();
        while u.way && there() {
            self.1.wait_for(&mut u, Duration::from_millis(100));
        }
    }
}

/// Paths are those in the world's folder, with `/` between the names. `late`: it is newer than the moment that is
/// on its way.
pub trait Keeper: Send + Sync {
    fn cut(&self) -> &Cut;
    fn chunk(&self, folder: &str, at: (i32, i32), raw: &Raw, late: bool);
    fn file(&self, path: &str, bytes: &[u8], late: bool);
    /// From here on comes everything as it is at one moment.
    fn moment(&self);
    /// That was all of it.
    fn whole(&self);
}

/// Statistics and the like are written down a little later than the rest, and say nothing that is somewhere else as
/// well: there it does not matter. Who somebody is and what they carry does.
pub fn is_late(path: &str, cut: &Cut) -> bool {
    path.starts_with("players/data/") && cut.is_late()
}
