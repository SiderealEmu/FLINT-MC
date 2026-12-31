//! Blocks that plugins follow (`follow-blocks`): a world notes where one of them came, went or
//! turned, until the game asks (src/game/sim/plugin_follow.rs). While nobody follows any, that is
//! one plain read for each change.

use super::chunk::Chunk;
use super::min_y;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// A set of block states.
#[derive(Clone, PartialEq, Eq)]
pub struct States(Box<[u64; 1024]>);

impl Default for States {
    fn default() -> States {
        States(Box::new([0; 1024]))
    }
}

impl States {
    #[inline]
    pub fn has(&self, state: u16) -> bool {
        self.0[state as usize >> 6] >> (state & 63) & 1 != 0
    }

    pub fn add(&mut self, state: u16) {
        self.0[state as usize >> 6] |= 1 << (state & 63);
    }

    pub fn add_all(&mut self, of: &States) {
        self.0.iter_mut().zip(of.0.iter()).for_each(|(a, b)| *a |= b);
    }

    /// Those that are not in the other set.
    pub fn without(&self, other: &States) -> States {
        States(Box::new(std::array::from_fn(|i| self.0[i] & !other.0[i])))
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }
}

/// The states that are followed, the same in all worlds of a server.
struct Kinds {
    any: AtomicBool,
    states: Box<[AtomicU64; 1024]>,
}

/// What a world has noted.
#[derive(Default)]
pub struct Noted {
    /// Places where a followed block came, went or turned (some of them more than once).
    pub places: Vec<[i32; 3]>,
    /// Chunks that came into play or left it.
    pub chunks: Vec<(i32, i32)>,
}

pub struct Follow {
    kinds: Arc<Kinds>,
    noted: Mutex<Notes>,
    some: AtomicBool,
}

/// The same while it is noted.
#[derive(Default)]
struct Notes {
    /// Each with the area it was changed by (`World::area`): they have their turns side by side.
    places: Vec<(u16, [i32; 3])>,
    chunks: Vec<(i32, i32)>,
}

impl Default for Follow {
    fn default() -> Follow {
        let kinds = Kinds { any: AtomicBool::new(false), states: Box::new([const { AtomicU64::new(0) }; 1024]) };
        Follow { kinds: Arc::new(kinds), noted: Default::default(), some: AtomicBool::new(false) }
    }
}

impl Follow {
    /// For another world of the same server.
    pub fn beside(&self) -> Follow {
        Follow { kinds: self.kinds.clone(), noted: Default::default(), some: AtomicBool::new(false) }
    }

    /// From now on these are followed, in every world of the server.
    pub fn follow(&self, states: &States) {
        self.kinds.states.iter().zip(states.0.iter()).for_each(|(a, &s)| a.store(s, Ordering::Relaxed));
        self.kinds.any.store(!states.is_empty(), Ordering::Release);
    }

    #[inline]
    pub fn any(&self) -> bool {
        self.kinds.any.load(Ordering::Relaxed)
    }

    #[inline]
    fn has(&self, state: u16) -> bool {
        self.kinds.states[state as usize >> 6].load(Ordering::Relaxed) >> (state & 63) & 1 != 0
    }

    /// A block has become another one, in the turn of an area (or of none: 0).
    #[inline]
    pub(super) fn changed(&self, area: impl FnOnce() -> usize, place: [i32; 3], prev: u16, state: u16) {
        if self.any() && (self.has(prev) || self.has(state)) {
            self.noted.lock().places.push((area() as u16, place));
            self.some.store(true, Ordering::Release);
        }
    }

    /// A chunk came into play or left it.
    pub fn chunk(&self, x: i32, z: i32) {
        self.noted.lock().chunks.push((x, z));
        self.some.store(true, Ordering::Release);
    }

    /// Something was noted since the last `take`.
    #[inline]
    pub fn some(&self) -> bool {
        self.some.load(Ordering::Acquire)
    }

    /// What was noted since the last time. It does not tell which areas had their turns on other
    /// cores: what each of them did is in its order, one area after the other.
    pub fn take(&self) -> Noted {
        let mut noted = self.noted.lock();
        self.some.store(false, Ordering::Release);
        let Notes { mut places, chunks } = std::mem::take(&mut *noted);
        drop(noted);
        places.sort_by_key(|p| p.0);
        Noted { places: places.into_iter().map(|p| p.1).collect(), chunks }
    }
}

/// Where in a chunk blocks of such states are, and which. Stops when there are more than `most`.
pub fn find(c: &Chunk, [cx, cz]: [i32; 2], states: &States, most: usize) -> Vec<([i32; 3], u16)> {
    let mut found = Vec::new();
    for (s, section) in c.sections.iter().enumerate() {
        if !section.blocks.may_have(|state| states.has(state)) {
            continue;
        }
        for i in 0..4096 {
            let state = section.blocks.get(i);
            if states.has(state) {
                let i = i as i32;
                found.push(([cx * 16 + (i & 15), min_y() + s as i32 * 16 + (i >> 8), cz * 16 + (i >> 4 & 15)], state));
            }
        }
        if found.len() > most {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_notes_only_what_is_followed() {
        let f = Follow::default();
        let beside = f.beside();
        f.changed(|| 0, [1, 2, 3], 7, 9);
        assert!(!f.some());
        let mut states = States::default();
        [9, 64, 65_000].into_iter().for_each(|s| states.add(s));
        f.follow(&states);
        f.changed(|| 0, [1, 2, 3], 7, 8);
        assert!(!f.some());
        f.changed(|| 0, [1, 2, 3], 7, 9);
        f.changed(|| 0, [1, 2, 4], 64, 0);
        beside.changed(|| 0, [5, 5, 5], 65_000, 0);
        assert_eq!(f.take().places, [[1, 2, 3], [1, 2, 4]]);
        assert!(!f.some() && beside.some());
        f.follow(&States::default());
        beside.changed(|| 0, [5, 5, 6], 65_000, 0);
        assert_eq!(beside.take().places, [[5, 5, 5]]);
        // Areas side by side: whoever was quicker, it comes out the same.
        f.follow(&states);
        for order in [[(2, 7), (1, 8), (2, 5), (0, 9), (1, 6)], [(0, 9), (1, 8), (1, 6), (2, 7), (2, 5)]] {
            order.into_iter().for_each(|(area, x)| f.changed(|| area, [x, 0, 0], 0, 9));
            assert_eq!(f.take().places.iter().map(|p| p[0]).collect::<Vec<_>>(), [9, 8, 6, 7, 5]);
        }
        let mut less = States::default();
        less.add(64);
        let left = states.without(&less);
        assert!(left.has(9) && left.has(65_000) && !left.has(64) && !left.is_empty());
    }
}
