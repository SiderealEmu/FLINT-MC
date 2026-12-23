//! Blocks read a moment ago. Redstone asks for the same few blocks again and again between two
//! changes, and each look into a chunk takes its lock and gives it back, which costs far more
//! than the look itself. So the game keeps what it has read (`Read`) and asks the world only
//! which blocks have changed since (`Changes`): most of the time none, which is one plain read.

use parking_lot::Mutex;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many changes a world remembers.
const LAST: usize = 64;
/// How many blocks are kept: 16 by 16, 4 high (those further on take the place of others).
const KEPT: usize = 16 * 16 * 4;
/// No block is here: the world ends long before.
const NOWHERE: u64 = 1 << 63;

/// A block's place in one number.
#[inline]
fn key(x: i32, y: i32, z: i32) -> u64 {
    (x as u64 & 0x3ff_ffff) << 38 | (z as u64 & 0x3ff_ffff) << 12 | y as u64 & 0xfff
}

#[inline]
fn place(key: u64) -> usize {
    ((key >> 38 & 15) | (key >> 12 & 15) << 4 | (key & 3) << 8) as usize
}

/// The blocks of a world that changed last.
pub struct Changes {
    /// How many there have been.
    count: AtomicU64,
    last: [AtomicU64; LAST],
    writing: Mutex<()>,
}

impl Default for Changes {
    fn default() -> Changes {
        Changes { count: AtomicU64::new(0), last: [const { AtomicU64::new(NOWHERE) }; LAST], writing: Mutex::new(()) }
    }
}

impl Changes {
    /// A block has changed (its chunk holds the new one already).
    pub fn add(&self, x: i32, y: i32, z: i32) {
        let _one = self.writing.lock();
        let n = self.count.load(Ordering::Relaxed);
        self.last[n as usize % LAST].store(key(x, y, z), Ordering::Release);
        self.count.store(n + 1, Ordering::Release);
    }

    /// Many have: whatever was read before is read again.
    pub fn many(&self) {
        let _one = self.writing.lock();
        let n = self.count.load(Ordering::Relaxed);
        self.count.store(n + LAST as u64, Ordering::Release);
    }
}

/// Blocks read since the last `forget`, for one thread and one world.
pub struct Read {
    /// How many changes of the world are taken into account. None: nothing is kept.
    seen: Cell<Option<u64>>,
    keys: Box<[Cell<u64>; KEPT]>,
    states: Box<[Cell<u16>; KEPT]>,
}

impl Default for Read {
    fn default() -> Read {
        Read { seen: Cell::new(None), keys: Box::new([const { Cell::new(NOWHERE) }; KEPT]), states: Box::new([const { Cell::new(0) }; KEPT]) }
    }
}

impl Read {
    pub fn forget(&self) {
        self.seen.set(None);
    }

    /// The block there, from here or else from `read`.
    #[inline]
    pub fn get(&self, changes: &Changes, x: i32, y: i32, z: i32, read: impl FnOnce() -> Option<u16>) -> Option<u16> {
        let count = changes.count.load(Ordering::Acquire);
        if self.seen.get() != Some(count) {
            self.catch_up(changes, count);
        }
        let key = key(x, y, z);
        let at = place(key);
        if self.keys[at].get() == key {
            return Some(self.states[at].get());
        }
        // (Should it change right after this, `count` says so the next time.)
        let state = read()?;
        self.keys[at].set(key);
        self.states[at].set(state);
        Some(state)
    }

    #[inline(never)]
    fn catch_up(&self, changes: &Changes, count: u64) {
        let seen = self.seen.replace(Some(count));
        if let Some(seen) = seen
            && count.wrapping_sub(seen) < LAST as u64
        {
            for n in seen..count {
                let key = changes.last[n as usize % LAST].load(Ordering::Acquire);
                let k = &self.keys[place(key)];
                if k.get() == key {
                    k.set(NOWHERE);
                }
            }
            // Unless the first of them was written over meanwhile, that was all.
            if changes.count.load(Ordering::Acquire) - seen < LAST as u64 {
                return;
            }
        }
        self.keys.iter().for_each(|k| k.set(NOWHERE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Reads and changes in any order: what is read is always what is there.
    #[test]
    fn a_kept_block_is_never_an_old_one() {
        let mut rng = fastrand::Rng::with_seed(7);
        let (world, read) = (Changes::default(), Read::default());
        let mut blocks = HashMap::new();
        let mut asked = 0;
        for step in 0..200_000 {
            let mut at = || (rng.i32(-20..20), rng.i32(-3..4), rng.i32(-20..20));
            let (x, y, z) = at();
            let changes = match step % 1000 {
                0 => 200,
                1 => 64,
                2 => 63,
                _ => (step % 7 == 0) as i32,
            };
            for _ in 0..changes {
                let p = at();
                *blocks.entry(p).or_insert(0u16) += 1;
                world.add(p.0, p.1, p.2);
            }
            if step % 5000 == 0 {
                read.forget();
            }
            let is = blocks.get(&(x, y, z)).copied().unwrap_or(0);
            let got = read.get(&world, x, y, z, || {
                asked += 1;
                Some(is)
            });
            assert_eq!(got, Some(is), "step {step}");
        }
        assert!(asked < 199_000, "nothing was kept: {asked}");
    }

    #[test]
    fn places_far_apart_are_told_apart() {
        let far = [-30_000_000, -1, 0, 1, 16, 29_999_999];
        let all: Vec<u64> = far.iter().flat_map(|&x| far.iter().flat_map(move |&z| [-64, -1, 0, 3, 319].map(|y| key(x, y, z)))).collect();
        assert!(!all.contains(&NOWHERE));
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
    }
}
