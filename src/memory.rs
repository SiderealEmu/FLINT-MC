//! Freed memory that is not needed goes back to the system.
//!
//! mimalloc keeps memory in pages (64 KiB and up), and each belongs to the thread that made it.
//! What other threads free in a page only comes to light when its owner looks, which it does as
//! it goes on allocating. In a server that is the wrong moment: a chunk is made by a world
//! generation thread or a connection's worker, dropped much later by the housekeeping thread,
//! and by then its maker sleeps. After a busy hour most of the memory of an empty server was
//! of that kind.
//!
//! So a thread that is about to sleep gives up its pages ([`rest`]). A page nobody owns goes
//! back as soon as the last thing in it is freed, by whoever frees it, and one with room left
//! is taken over by the next thread that needs some. Awake again, the thread starts anew.
//!
//! What is large gets pages of its own ([`Alloc`]). mimalloc packs blocks of 84 to 512 KiB into
//! pages of 4 MiB, eight and more to each. World generation and chunk encoding work in buffers
//! of that size, and a single list that happened to land between them (recipes, a compressor)
//! kept 4 MiB in memory after they were gone. So they come straight from the system, and a few of them stay for a
//! moment for the next who needs one ([`spare`]).
//!
//! What is of middle size, from 2 to 64 KiB, does not come from mimalloc at all ([`shelf`]), nor
//! does what is small ([`trays`]). What they give out while the server starts lies in a file, for
//! most of it is never looked at again ([`lasting`]).
//!
//! All of it was measured on Linux. Elsewhere mimalloc has it its way, and also there with
//! `FLINT_PLAIN_MEMORY=1` in the environment.

#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
mod lasting;
#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
mod shelf;
#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
mod spare;
#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
mod trays;

mod cold;
mod kept;
mod mapped;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod stretch;
pub use cold::{Cold, lie_in};
pub use kept::{Kept, PutAway, know, put_away, round};
pub use mapped::let_go;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use stretch::Stretch;

#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
pub use lasting::{aside, begin, enough, hardly_needed, settle};

/// (Elsewhere what the start makes is memory as any other.)
#[cfg(not(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64")))]
mod everywhere {
    pub fn begin() {}
    pub fn enough() {}
    pub fn settle() {}
    pub fn aside<T>(work: impl FnOnce() -> T) -> T {
        work()
    }
    pub fn hardly_needed<T>(work: impl FnOnce() -> T) -> T {
        work()
    }
}
#[cfg(not(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64")))]
pub use everywhere::{aside, begin, enough, hardly_needed, settle};

#[cfg(feature = "mimalloc")]
use std::alloc::GlobalAlloc;
use std::alloc::Layout;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher, Hash};
use std::time::{Duration, Instant};

/// A thread that sleeps and wakes all the time (a connection's worker does thousands of times
/// a second) gives up its pages this often.
const EVERY: Duration = Duration::from_secs(1);

/// The calling thread is about to sleep: it keeps no memory but what is in use. Costs a look
/// at the clock when it did so a moment ago. Not for the main thread, which mimalloc treats
/// apart.
pub fn rest() {
    thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
    let now = Instant::now();
    if LAST.get().is_none_or(|t| now - t >= EVERY) {
        LAST.set(Some(now));
        give_up_pages();
        tidy(now);
    }
}

/// Once a second for the whole server: what lay empty since the last time goes back.
fn tidy(_now: Instant) {
    #[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
    {
        shelf::go_back();
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        // (Somebody else is at it.)
        let Ok(mut last) = LAST.try_lock() else { return };
        if last.is_none_or(|t| _now.saturating_duration_since(t) >= EVERY) {
            *last = Some(_now);
            shelf::tidy(false);
            trays::tidy(false);
            spare::tidy(false);
        }
    }
}

/// Large blocks that this thread takes in there may be ones it, or another one in here, had before ([`spare`]).
/// For work that needs some again and again and is done with them at once: used ones take all of their memory.
pub fn again<T>(work: impl FnOnce() -> T) -> T {
    with(true, work)
}

/// Within [`again`]: what is taken in there comes new from the system all the same. For what stays for
/// longer and may not be written to in full: the rest of it takes no memory then.
pub fn untouched<T>(work: impl FnOnce() -> T) -> T {
    with(false, work)
}

/// Room for something that is there already and will stay for long, to be copied to: beside what else is.
/// It goes back to the allocator as any other (`dealloc`).
///
/// # Safety
/// As for `GlobalAlloc::alloc`.
pub unsafe fn close_by(l: Layout) -> *mut u8 {
    #[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
    if shelf::fits(l)
        && let Some(p) = shelf::take_close(l.size())
    {
        return p;
    }
    // SAFETY: the caller sees to it.
    unsafe { std::alloc::alloc(l) }
}

/// Whether a block that will stay had better be copied to one of `close_by`, for a lot of the memory
/// around it is not used.
pub fn lies_loosely(p: *mut u8, l: Layout) -> bool {
    #[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
    return shelf::fits(l) && shelf::holds(p) && shelf::is_sparse(p);
    #[cfg(not(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64")))]
    {
        _ = (p, l);
        false
    }
}

fn with<T>(again: bool, work: impl FnOnce() -> T) -> T {
    let before = AGAIN.replace(again);
    let made = work();
    AGAIN.set(before);
    made
}

thread_local!(static AGAIN: Cell<bool> = const { Cell::new(false) });

/// A table that holds little of what it once held gives up the room, all but some to grow in.
/// To be called when something was taken out of one that gets large at times.
#[inline]
pub fn slim(t: &mut impl Slim) {
    let (len, room) = t.filled();
    if room > 512 && len < room / 8 {
        t.shrink(len * 2);
    }
}

/// What [`slim`] can do that for.
pub trait Slim {
    fn filled(&self) -> (usize, usize);
    fn shrink(&mut self, to: usize);
}

macro_rules! slim {
    ($([$($of:tt)*] $t:ty),*) => {$(impl<$($of)*> Slim for $t {
        #[inline]
        fn filled(&self) -> (usize, usize) {
            (self.len(), self.capacity())
        }
        #[cold]
        fn shrink(&mut self, to: usize) {
            self.shrink_to(to);
        }
    })*};
}
slim!([K: Eq + Hash, V, S: BuildHasher] HashMap<K, V, S>, [K: Eq + Hash, S: BuildHasher] HashSet<K, S>, [T] VecDeque<T>);

/// (Its room is always as large as it has to be.)
impl<K, V> Slim for BTreeMap<K, V> {
    fn filled(&self) -> (usize, usize) {
        (self.len(), 0)
    }
    fn shrink(&mut self, _: usize) {}
}

/// The same at once, for a thread at the end of a longer piece of work.
#[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
pub fn give_up_pages() {
    trays::rest();
    // SAFETY: the first is what happens at a thread's end: its pages are left to the other
    // threads. It leaves behind a pointer to what it freed, though, for mimalloc to clean up
    // once more when the thread does end, unless it is set up again before. So that is done here,
    // and not left to the next allocation, which may never come.
    unsafe {
        libmimalloc_sys::mi_thread_done();
        libmimalloc_sys::mi_thread_init();
    }
}

#[cfg(not(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64")))]
pub fn give_up_pages() {
    release();
}

/// Returns the calling thread's freed memory, and all that lies free between the threads, to
/// the system.
pub fn release() {
    #[cfg(feature = "mimalloc")]
    // SAFETY: mi_collect only touches the calling thread's heap and is safe to call at any time.
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
    #[cfg(all(feature = "mimalloc", target_os = "linux", target_pointer_width = "64"))]
    {
        trays::rest();
        shelf::tidy(true);
        trays::tidy(true);
        spare::tidy(true);
    }
}

/// mimalloc, but for large blocks (see above).
#[cfg(feature = "mimalloc")]
pub struct Alloc;

#[cfg(feature = "mimalloc")]
impl Alloc {
    /// Sizes that get pages of their own. (Above it mimalloc does so by itself.)
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    const LARGE: std::ops::RangeInclusive<usize> = 64 * 1024 + 1..=512 * 1024;

    /// Whether it comes straight from the system. That has to stay as it is: a block goes back to where it came from.
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    #[inline]
    fn is_large(l: Layout) -> bool {
        // (The smallest page there is.)
        Self::LARGE.contains(&l.size()) && l.align() <= 4096 && shelf::is_there()
    }
}

// SAFETY: every block goes back to where it came from: the shelf knows its own by their address,
// and mimalloc needs no more than that either.
#[cfg(feature = "mimalloc")]
unsafe impl GlobalAlloc for Alloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if trays::fits(l) {
            let p = trays::take(l);
            if !p.is_null() {
                return p;
            }
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if shelf::fits(l)
            && let Some((p, _)) = shelf::take(l.size())
        {
            return p;
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if Self::is_large(l) {
            return AGAIN.get().then(|| spare::take(l.size())).flatten().unwrap_or_else(|| spare::new(l.size()));
        }
        unsafe { mimalloc::MiMalloc.alloc(l) }
    }
    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if trays::fits(l) {
            let p = trays::take(l);
            if !p.is_null() {
                // SAFETY: the block is this long.
                unsafe { p.write_bytes(0, l.size()) };
                return p;
            }
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if shelf::fits(l)
            && let Some((p, zero)) = shelf::take(l.size())
        {
            if !zero {
                // SAFETY: the block is this long.
                unsafe { p.write_bytes(0, l.size()) };
            }
            return p;
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if Self::is_large(l) {
            let Some(p) = AGAIN.get().then(|| spare::take(l.size())).flatten() else { return spare::new(l.size()) };
            // SAFETY: the block is this long.
            unsafe { p.write_bytes(0, l.size()) };
            return p;
        }
        unsafe { mimalloc::MiMalloc.alloc_zeroed(l) }
    }
    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if trays::fits(l) && trays::holds(p) {
            // SAFETY: it was taken with this layout.
            return unsafe { trays::give(p, l) };
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if shelf::fits(l) && shelf::holds(p) {
            // SAFETY: it was taken with this size.
            return unsafe { shelf::give(p, l.size()) };
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if Self::is_large(l) {
            if !AGAIN.get() || !spare::give(p, l.size()) {
                // SAFETY: it was taken with this size.
                unsafe { spare::gone(p, l.size()) };
            }
            return;
        }
        unsafe { mimalloc::MiMalloc.dealloc(p, l) }
    }
    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller sees to it that the new size is a fine one for this alignment.
        let to = unsafe { Layout::from_size_align_unchecked(size, l.align()) };
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if trays::fits(l) && trays::fits(to) && trays::same(l, to) && trays::holds(p) {
            return p;
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        let (large, larger) = (Self::is_large(l), Self::is_large(to));
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        let (is, will) = (large || shelf::fits(l) || trays::fits(l), larger || shelf::fits(to) || trays::fits(to));
        #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
        let (is, will) = (false, false);
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if shelf::fits(l) && shelf::fits(to) && shelf::holds(p) && unsafe { shelf::resize(p, l.size(), size) } {
            return p;
        }
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if large && larger {
            if spare::whole(l.size()) == spare::whole(size) {
                return p;
            }
            // (Where such work goes on and on, one that lies ready costs less than to ask the system.)
            // SAFETY: it was taken with this size.
            if !AGAIN.get() && let Some(p) = unsafe { spare::resized(p, l.size(), size) } {
                return p;
            }
        }
        if !is && !will {
            return unsafe { mimalloc::MiMalloc.realloc(p, l, size) };
        }
        // SAFETY: as above.
        unsafe {
            let new = self.alloc(to);
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(p, new, size.min(l.size()));
                self.dealloc(p, l);
            }
            new
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    /// Threads that give up their pages again and again while they pass each other what they
    /// made: everything stays as it was written, whatever its size.
    #[test]
    fn nothing_is_lost_when_threads_rest() {
        let (txs, rxs): (Vec<_>, Vec<_>) = (0..4).map(|_| mpsc::channel::<(u64, Vec<u8>)>()).unzip();
        std::thread::scope(|s| {
            for (me, rx) in rxs.into_iter().enumerate() {
                let next = txs[(me + 1) % 4].clone();
                s.spawn(move || {
                    let mut rng = fastrand::Rng::with_seed(me as u64);
                    let fill = |seed: u64, v: &mut Vec<u8>, n: usize| {
                        let from = v.len();
                        v.extend((from..n).map(|i| (seed as usize * 31 + i) as u8));
                    };
                    let whole = |(seed, v): &(u64, Vec<u8>)| v.iter().enumerate().all(|(i, &b)| b == (*seed as usize * 31 + i) as u8);
                    let mut kept: Vec<(u64, Vec<u8>)> = Vec::new();
                    for turn in 0..400 {
                        for _ in 0..8 {
                            let n = 1 << rng.u32(3..21);
                            let mut v = Vec::with_capacity(rng.usize(1..n));
                            let seed = rng.u64(..1 << 40);
                            // Grown bit by bit, past the sizes that are treated apart.
                            fill(seed, &mut v, n / 3);
                            fill(seed, &mut v, n);
                            v.truncate(rng.usize(1..=n));
                            v.shrink_to_fit();
                            // (A neighbour that is through takes no more.)
                            let mine = if rng.bool() { Some((seed, v)) } else { next.send((seed, v)).err().map(|e| e.0) };
                            kept.extend(mine);
                        }
                        kept.extend(rx.try_iter());
                        while kept.len() > 40 {
                            assert!(whole(&kept.swap_remove(rng.usize(..kept.len()))));
                        }
                        if turn % 5 == me % 5 {
                            super::give_up_pages();
                        }
                    }
                    drop(next);
                    assert!(kept.iter().all(whole));
                });
            }
            drop(txs);
        });
    }

    /// Everything at once, on more threads than cores: blocks of all sizes and alignments that grow
    /// and shrink, blocks one thread takes and another frees, threads that end with blocks at
    /// hand and others that begin, rests and pages given back. What is written in a block stays,
    /// and one that is to be zero is. `FLINT_HAMMER=60` goes on for so many seconds.
    #[test]
    #[cfg(feature = "mimalloc")]
    fn hammered_from_many_threads() {
        use super::Alloc;
        use std::alloc::{GlobalAlloc, Layout};
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        struct Block(*mut u8, Layout, u64);
        unsafe impl Send for Block {}
        impl Block {
            fn new(rng: &mut fastrand::Rng) -> Block {
                // Mostly small ones, some of the middle, and a few beyond.
                let most = [64, 512, 2100, 2100, 70_000, 600_000][rng.usize(..6).min(rng.usize(..6))];
                let l = Layout::from_size_align(rng.usize(1..most), 1 << [rng.u32(..5), rng.u32(..13)][(rng.u32(..8) == 0) as usize]).unwrap();
                let zero = rng.u32(..4) == 0;
                let p = unsafe { if zero { Alloc.alloc_zeroed(l) } else { Alloc.alloc(l) } };
                assert!(!p.is_null() && p as usize % l.align() == 0, "{l:?}");
                assert!(!zero || unsafe { std::slice::from_raw_parts(p, l.size()) }.iter().all(|b| *b == 0), "{l:?}");
                let mut b = Block(p, l, rng.u64(..));
                b.fill(0);
                b
            }
            fn byte(&self, i: usize) -> u8 {
                (self.2 >> (i % 8 * 8)) as u8 ^ (i / 8) as u8
            }
            fn fill(&mut self, from: usize) {
                (from..self.1.size()).for_each(|i| unsafe { self.0.add(i).write(self.byte(i)) });
            }
            fn check(&self, n: usize) {
                assert!((0..n).all(|i| unsafe { self.0.add(i).read() } == self.byte(i)), "{:?}", self.1);
            }
            fn resize(&mut self, size: usize) {
                let was = self.1.size();
                self.0 = unsafe { Alloc.realloc(self.0, self.1, size) };
                assert!(!self.0.is_null() && self.0 as usize % self.1.align() == 0);
                self.1 = Layout::from_size_align(size, self.1.align()).unwrap();
                self.check(was.min(size));
                self.fill(was.min(size));
            }
        }
        impl Drop for Block {
            fn drop(&mut self) {
                self.check(self.1.size());
                unsafe { Alloc.dealloc(self.0, self.1) };
            }
        }
        let secs = std::env::var("FLINT_HAMMER").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let (until, table) = (Instant::now() + Duration::from_secs_f64(secs), Mutex::new(Vec::<Block>::new()));
        std::thread::scope(|s| {
            for lane in 0..12 {
                let table = &table;
                s.spawn(move || {
                    let mut lives = 0;
                    while lives == 0 || Instant::now() < until {
                        lives += 1;
                        // One after the other, each with a short life.
                        std::thread::scope(|s| {
                            s.spawn(|| {
                                let mut rng = fastrand::Rng::with_seed(lane * 1_000_000 + lives);
                                let mut mine: Vec<Block> = Vec::new();
                                for turn in 0..rng.usize(1..6000) {
                                    match rng.u32(..100) {
                                        0..45 => mine.push(Block::new(&mut rng)),
                                        45..80 if !mine.is_empty() => drop(mine.swap_remove(rng.usize(..mine.len()))),
                                        80..90 if !mine.is_empty() => {
                                            let i = rng.usize(..mine.len());
                                            let size = mine[i].1.size();
                                            mine[i].resize(rng.usize(1..size * 2 + 40));
                                        }
                                        90..95 => {
                                            let n = rng.usize(..=mine.len().min(40));
                                            let given = mine.split_off(mine.len() - n);
                                            table.lock().unwrap().extend(given);
                                        }
                                        95..98 => {
                                            let mut t = table.lock().unwrap();
                                            let n = rng.usize(..=t.len().min(60));
                                            let from = t.len() - n;
                                            mine.extend(t.drain(from..));
                                        }
                                        _ if turn % 7 == 0 => super::give_up_pages(),
                                        _ if turn % 7 == 2 => super::begin(),
                                        _ if turn % 7 == 3 => super::settle(),
                                        _ if turn % 7 == 4 => super::hardly_needed(|| mine.extend((0..40).map(|_| Block::new(&mut rng)))),
                                        _ if turn % 7 == 1 => super::release(),
                                        _ => {}
                                    }
                                }
                                // Half of what is left is for others to free.
                                mine.truncate(mine.len() / 2 + 1);
                                table.lock().unwrap().append(&mut mine);
                            });
                        });
                        let mut t = table.lock().unwrap();
                        let n = t.len().saturating_sub(3000);
                        let old: Vec<Block> = t.drain(..n).collect();
                        drop(t);
                        drop(old);
                    }
                });
            }
        });
    }

    /// Threads that end with nothing in between: mimalloc cleans up after them once, not twice.
    #[test]
    fn threads_end_after_they_rested() {
        for _ in 0..300 {
            std::thread::scope(|s| {
                for _ in 0..16 {
                    s.spawn(|| {
                        thread_local!(static LAST: End = const { End });
                        LAST.with(|_| ());
                        drop(std::hint::black_box(vec![1u8; 3000]));
                        super::give_up_pages();
                    });
                }
            });
        }
        /// Rests when the thread's own values are dropped, after which nothing asks for memory.
        struct End;
        impl Drop for End {
            fn drop(&mut self) {
                super::give_up_pages();
            }
        }
    }
}
