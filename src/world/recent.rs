//! Blocks read a moment ago. Redstone asks for the same few blocks again and again between two
//! changes, and each look into a chunk takes its lock and gives it back, which costs far more
//! than the look itself. So the game keeps what it has read (`Read`) and asks the world only
//! which blocks have changed since (`Changes`): most of the time none, which is one plain read.

use parking_lot::Mutex;
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// How many changes a world remembers.
const LAST: usize = 1024;
/// After more changes than this it is quicker to forget all blocks than to look which are meant.
const FEW: u64 = 64;
/// How many blocks are kept: 16 by 16, 4 high (those further on take the place of others).
const KEPT: usize = 16 * 16 * 4;
/// No block is here: the world ends long before.
const NOWHERE: u64 = 1 << 63;

/// A block's place in one number.
#[inline]
fn key(x: i32, y: i32, z: i32) -> u64 {
    (x as u64 & 0x3ff_ffff) << 38 | (z as u64 & 0x3ff_ffff) << 12 | y as u64 & 0xfff
}

/// The block of a key.
fn block(key: u64) -> [i32; 3] {
    let part = |v: u64, bits: u32| ((v << (64 - bits)) as i64 >> (64 - bits)) as i32;
    [part(key >> 38, 26), part(key, 12), part(key >> 12, 26)]
}

/// Where a key's bit is among those of the watched blocks.
#[inline]
fn bit(key: u64) -> (usize, u64) {
    let h = key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 48;
    (h as usize >> 6, 1 << (h & 63))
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
    /// The same for those that are more than a signal that comes or goes (`kind::only_power`).
    built: AtomicU64,
    last_built: [AtomicU64; LAST],
    /// The watched blocks that changed since somebody asked (and some that share a bit with one).
    writing: Mutex<Vec<u64>>,
    /// There are some.
    seen_to_change: AtomicBool,
    /// A bit for each watched block.
    watched: OnceLock<Box<[AtomicU64; 1024]>>,
}

impl Default for Changes {
    fn default() -> Changes {
        Changes { count: AtomicU64::new(0), last: [const { AtomicU64::new(NOWHERE) }; LAST], built: AtomicU64::new(0), last_built: [const { AtomicU64::new(NOWHERE) }; LAST], writing: Mutex::new(Vec::new()), seen_to_change: AtomicBool::new(false), watched: OnceLock::new() }
    }
}

impl Changes {
    /// A block has changed (its chunk holds the new one already): `built` if it is more than power
    /// that has come or gone.
    pub fn add(&self, x: i32, y: i32, z: i32, built: bool) {
        let mut watched = self.writing.lock();
        let n = self.count.load(Ordering::Relaxed);
        let key = key(x, y, z);
        if built {
            let n = self.built.load(Ordering::Relaxed);
            self.last_built[n as usize % LAST].store(key, Ordering::Release);
            self.built.store(n + 1, Ordering::Release);
        }
        self.last[n as usize % LAST].store(key, Ordering::Release);
        self.count.store(n + 1, Ordering::Release);
        if self.is_watched(key) {
            watched.push(key);
            self.seen_to_change.store(true, Ordering::Release);
        }
    }

    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }

    /// The blocks that changed after the first `count` changes, if that many are remembered. (To
    /// be asked by the thread that changes blocks: others may see some of them written over.)
    pub fn since(&self, count: u64) -> Option<impl Iterator<Item = [i32; 3]>> {
        let now = self.count();
        (now - count < LAST as u64).then(|| (count..now).map(|n| block(self.last[n as usize % LAST].load(Ordering::Acquire))))
    }

    /// How many have been built.
    pub fn built(&self) -> u64 {
        self.built.load(Ordering::Acquire)
    }

    /// `since` for those.
    pub fn built_since(&self, count: u64) -> Option<impl Iterator<Item = [i32; 3]>> {
        let now = self.built();
        (now - count < LAST as u64).then(|| (count..now).map(|n| block(self.last_built[n as usize % LAST].load(Ordering::Acquire))))
    }

    fn is_watched(&self, key: u64) -> bool {
        let (at, bit) = bit(key);
        self.watched.get().is_some_and(|w| w[at].load(Ordering::Relaxed) & bit != 0)
    }

    /// `watched_changes` tells of this block from now on.
    pub fn watch(&self, [x, y, z]: [i32; 3]) {
        let (at, bit) = bit(key(x, y, z));
        let w = &self.watched.get_or_init(|| Box::new([const { AtomicU64::new(0) }; 1024]))[at];
        if w.load(Ordering::Relaxed) & bit == 0 {
            w.fetch_or(bit, Ordering::Relaxed);
        }
    }

    /// No block is watched any more.
    pub fn unwatch(&self) {
        if let Some(w) = self.watched.get() {
            w.iter().for_each(|w| w.store(0, Ordering::Relaxed));
        }
    }

    #[inline]
    pub fn watched_one_changed(&self) -> bool {
        self.seen_to_change.load(Ordering::Acquire)
    }

    /// The watched blocks that changed since the last call, and now and then another one.
    pub fn watched_changes(&self) -> Vec<[i32; 3]> {
        if !self.watched_one_changed() {
            return Vec::new();
        }
        let mut w = self.writing.lock();
        self.seen_to_change.store(false, Ordering::Relaxed);
        w.drain(..).map(block).collect()
    }

    /// Go on after so many (and so many built) as if there had been many just now.
    pub fn count_from(&self, (count, built): (u64, u64)) {
        let _one = self.writing.lock();
        self.built.store(built + LAST as u64, Ordering::Release);
        self.count.store(count + LAST as u64, Ordering::Release);
    }

    /// Many have: whatever was read before is read again.
    pub fn many(&self, blocks: impl Iterator<Item = [i32; 3]>) {
        let mut watched = self.writing.lock();
        let n = self.count.load(Ordering::Relaxed);
        self.built.fetch_add(LAST as u64, Ordering::Release);
        self.count.store(n + LAST as u64, Ordering::Release);
        if self.watched.get().is_none() {
            return;
        }
        let before = watched.len();
        watched.extend(blocks.map(|[x, y, z]| key(x, y, z)).filter(|&k| self.is_watched(k)));
        if watched.len() > before {
            self.seen_to_change.store(true, Ordering::Release);
        }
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

    /// The reader itself has just made this change (the last one there was): it need not look.
    #[inline]
    pub fn wrote(&self, changes: &Changes, x: i32, y: i32, z: i32, state: u16) {
        let count = changes.count.load(Ordering::Acquire);
        if self.seen.get().is_none_or(|s| s + 1 != count) {
            return;
        }
        self.seen.set(Some(count));
        let key = key(x, y, z);
        let at = place(key);
        self.keys[at].set(key);
        self.states[at].set(state);
    }

    #[inline(never)]
    fn catch_up(&self, changes: &Changes, count: u64) {
        let seen = self.seen.replace(Some(count));
        if let Some(seen) = seen
            && count.wrapping_sub(seen) < FEW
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
                0 => 2 * LAST,
                1 => FEW as usize,
                2 => FEW as usize - 1,
                _ => (step % 7 == 0) as usize,
            };
            for _ in 0..changes {
                let p = at();
                *blocks.entry(p).or_insert(0u16) += 1;
                world.add(p.0, p.1, p.2, true);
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
    fn whoever_watches_a_block_hears_of_it() {
        let world = Changes::default();
        world.add(1, 2, 3, true);
        world.watch([1, 2, 3]);
        assert!(world.watched_changes().is_empty());
        (0..100).for_each(|_| world.add(1, 2, 3, true));
        world.add(-500, 2, 3, true);
        assert_eq!(world.watched_changes(), vec![[1, 2, 3]; 100]);
        assert!(world.watched_changes().is_empty());
        world.unwatch();
        world.add(1, 2, 3, true);
        assert!(world.watched_changes().is_empty());
    }

    #[test]
    fn places_far_apart_are_told_apart() {
        let far = [-30_000_000, -1, 0, 1, 16, 29_999_999];
        assert!(far.iter().all(|&x| far.iter().all(|&z| [-64, -1, 0, 3, 319].iter().all(|&y| block(key(x, y, z)) == [x, y, z]))));
        let all: Vec<u64> = far.iter().flat_map(|&x| far.iter().flat_map(move |&z| [-64, -1, 0, 3, 319].map(|y| key(x, y, z)))).collect();
        assert!(!all.contains(&NOWHERE));
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
    }
}
