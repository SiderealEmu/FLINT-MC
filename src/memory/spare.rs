//! Large blocks that were given back lie ready for the next who needs one.
//!
//! A block of more than 64 KiB has pages of its own ([`super::Alloc`]): new from the system each
//! time, given back when it is freed. That is right for memory, and dear when it goes on and on: the system
//! clears every page anew, one fault after the other, and each time some are taken away all cores have to hear
//! of it. Threads that make land take four or five such blocks for each chunk, and spent a sixth of
//! their time on that.
//!
//! So a few of each size stay for a moment, for threads that are at such work ([`super::again`]). They go
//! in and out from the front of a short row, so that no more than are in use lie there, and what nobody took
//! from one [`tidy`] to the next, a second or two, goes back to the system.

use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

/// Sizes are whole numbers of this, from two to eight.
const STEP: usize = 64 * 1024;
const SIZES: usize = 7;
/// As many of a size as there may be.
const EACH: usize = 2;

struct Place {
    block: AtomicPtr<u8>,
    /// It lay there when `tidy` came by.
    old: AtomicBool,
}

static ROWS: [[Place; EACH]; SIZES] = [const { [const { Place { block: AtomicPtr::new(std::ptr::null_mut()), old: AtomicBool::new(false) } }; EACH] }; SIZES];

/// How large a block really is that is asked for with such a size.
#[inline]
pub fn whole(size: usize) -> usize {
    size.next_multiple_of(STEP)
}

fn row(size: usize) -> &'static [Place; EACH] {
    &ROWS[size.div_ceil(STEP) - 2]
}

/// A block of so many bytes, with whatever was in it.
pub fn take(size: usize) -> Option<*mut u8> {
    row(size).iter().filter(|p| !p.block.load(Ordering::Relaxed).is_null()).find_map(|p| {
        let block = p.block.swap(std::ptr::null_mut(), Ordering::Acquire);
        (!block.is_null()).then_some(block)
    })
}

/// Nobody needs the block at `p` any more. False: there is no room for it.
pub fn give(p: *mut u8, size: usize) -> bool {
    row(size).iter().any(|place| {
        let free = place.block.load(Ordering::Relaxed).is_null();
        // (A block that is marked wrongly for once goes a little early or late.)
        free && {
            place.old.store(false, Ordering::Relaxed);
            place.block.compare_exchange(std::ptr::null_mut(), p, Ordering::Release, Ordering::Relaxed).is_ok()
        }
    })
}

/// Calls for those that nobody took since the last time, or for `all` of them: they are no longer here.
pub fn tidy(all: bool, free: impl Fn(*mut u8)) {
    for place in ROWS.iter().flatten() {
        if place.block.load(Ordering::Relaxed).is_null() || !(all || place.old.swap(true, Ordering::Relaxed)) {
            continue;
        }
        let block = place.block.swap(std::ptr::null_mut(), Ordering::Acquire);
        if !block.is_null() {
            free(block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Alloc;
    use std::alloc::{GlobalAlloc, Layout};

    /// Threads that take, fill, lengthen and give back large blocks while others tidy up: nobody
    /// else writes into a block, and what has to be zero is.
    #[test]
    fn blocks_have_one_owner() {
        std::thread::scope(|s| {
            for me in 1..=6u8 {
                s.spawn(move || super::super::again(|| {
                    let mut rng = fastrand::Rng::with_seed(me as u64);
                    let mut kept: Vec<(*mut u8, usize, u8)> = Vec::new();
                    let of = |n: usize| Layout::from_size_align(n, 8).unwrap();
                    let size = |rng: &mut fastrand::Rng| rng.usize(60 * 1024..530 * 1024);
                    // (Some bytes of each page, and the last.)
                    let places = |n: usize| (0..n).step_by(1021).chain([n - 1]);
                    for turn in 0..3000 {
                        let n = size(&mut rng);
                        let zero = rng.bool();
                        // SAFETY: each block is used with its own size and given back once.
                        unsafe {
                            let p = if zero { Alloc.alloc_zeroed(of(n)) } else { Alloc.alloc(of(n)) };
                            assert!(!p.is_null() && (!zero || places(n).all(|i| *p.add(i) == 0)), "zero means zero");
                            let mark = me.wrapping_mul(31).wrapping_add(turn as u8) | 1;
                            places(n).for_each(|i| *p.add(i) = mark);
                            kept.push((p, n, mark));
                            if rng.bool() {
                                let (p, n, mark) = kept.swap_remove(rng.usize(..kept.len()));
                                let new = size(&mut rng);
                                let q = Alloc.realloc(p, of(n), new);
                                assert!((0..n.min(new)).step_by(1021).all(|i| *q.add(i) == mark), "what was in it moves along");
                                places(new).for_each(|i| *q.add(i) = mark);
                                kept.push((q, new, mark));
                            }
                            while kept.len() > 6 {
                                let (p, n, mark) = kept.swap_remove(rng.usize(..kept.len()));
                                assert!(places(n).all(|i| *p.add(i) == mark), "nobody else wrote there");
                                Alloc.dealloc(p, of(n));
                            }
                        }
                        if turn % 97 == 0 {
                            super::super::spares(rng.bool());
                        }
                    }
                    kept.into_iter().for_each(|(p, n, _)| unsafe { Alloc.dealloc(p, of(n)) });
                }));
            }
        });
    }
}
