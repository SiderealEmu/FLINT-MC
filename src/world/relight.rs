//! What of a chunk's light changed when, for those who had it before.
//!
//! Java's game works out light by itself where blocks change, but not what comes in from a chunk it did not have
//! yet. So who is sent chunk after chunk while the world goes on around them (water and lava that begin to run in
//! new land, mostly) is told the light of some of them a second time. That is one section or two of the 26 a chunk
//! has light for, and a client keeps what it has for all that are not named.

use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Sections of a chunk's light, one bit each (sky light, block light), by their index in `Chunk::sky`. The last
/// bit stands for all further ones too.
pub type Sections = [u64; 2];

pub const NONE: Sections = [0; 2];
pub const ALL: Sections = [!0; 2];

/// Whether section `li` is among them.
#[inline]
pub fn has(of: Sections, sky: bool, li: usize) -> bool {
    of[!sky as usize] >> li.min(63) & 1 != 0
}

#[inline]
pub fn add(to: &mut Sections, sky: bool, li: usize) {
    to[!sky as usize] |= 1 << li.min(63);
}

fn join(a: Sections, b: Sections) -> Sections {
    [a[0] | b[0], a[1] | b[1]]
}

/// So many changes are told apart: before that, only what changed until then.
const APART: usize = 4;

/// The changes of a chunk's light, by the numbers of the world's changes (`World::edits`).
#[derive(Default)]
pub struct Relit {
    /// The number with which the chunk came: nothing is known from before.
    came: u64,
    /// The later ones, from the first.
    list: Mutex<Vec<(u64, Sections)>>,
    /// The number of the last of them, or 0.
    last: AtomicU64,
}

impl Relit {
    pub fn from(came: u64) -> Relit {
        Relit { came, ..Relit::default() }
    }

    /// These changed, with that number.
    pub fn note(&self, edit: u64, what: Sections) {
        let mut l = self.list.lock();
        if l.len() == APART {
            // (Who knows the light from between the two hears of a few too many.)
            l[1].1 = join(l[0].1, l[1].1);
            l.remove(0);
        }
        l.push((edit, what));
        self.last.store(edit, Ordering::Release);
    }

    /// The number of the last change so far; 0 if there was none since the chunk came.
    pub fn last(&self) -> u64 {
        self.last.load(Ordering::Acquire)
    }

    /// What may be another light now than it was after that change.
    pub fn since(&self, edit: u64) -> Sections {
        if self.came > edit {
            return ALL;
        }
        self.list.lock().iter().filter(|l| l.0 > edit).fold(NONE, |a, l| join(a, l.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever asks hears of all that changed since, and of little else.
    #[test]
    fn nothing_that_changed_is_left_out() {
        let mut rng = fastrand::Rng::with_seed(20);
        let (mut asked, mut too_many) = (0, 0);
        for _ in 0..300 {
            let came = rng.u64(..5);
            let r = Relit::from(came);
            let mut all: Vec<(u64, Sections)> = Vec::new();
            for edit in came + 1..came + 40 {
                if rng.u8(..4) == 0 {
                    let mut what = NONE;
                    (0..rng.usize(1..4)).for_each(|_| add(&mut what, rng.bool(), rng.usize(..80)));
                    r.note(edit, what);
                    all.push((edit, what));
                }
                let known = rng.u64(..edit + 1);
                let said = r.since(known);
                if known < came {
                    assert_eq!(said, ALL);
                    continue;
                }
                let is = all.iter().filter(|a| a.0 > known).fold(NONE, |a, b| join(a, b.1));
                assert_eq!(join(said, is), said, "all there is since {known}: {all:?}");
                assert!(is != NONE || said == NONE, "nothing changed since {known}: {all:?}");
                asked += 1;
                too_many += (said != is) as u32;
            }
        }
        assert!(too_many * 2 < asked, "{too_many} of {asked}");
        let mut of = NONE;
        add(&mut of, false, 200);
        assert!(has(of, false, 63) && has(of, false, 100) && !has(of, true, 100) && !has(of, false, 62));
    }
}
