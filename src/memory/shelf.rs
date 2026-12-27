//! One place for all blocks of middle size.
//!
//! An allocator like mimalloc has pages for each size, in each thread. For small blocks that is
//! right: a page holds hundreds. For blocks of some kilobytes (chunks that are packed away, their
//! network forms, buffers) a page holds five, there are two dozen sizes, and most pages were one
//! fifth full: under load a third of the server's memory was room between such blocks, and after
//! the players had left more than half.
//!
//! Here a block takes as many steps of 256 bytes as it needs, wherever as many lie free beside each
//! other, the lowest place first. All sizes and all threads share one row of steps, so what one
//! thread frees the next one fills. Pages of the system in which nothing is left go back to it
//! after a second or two ([`tidy`]); until then they are used again without asking it.
//!
//! What is taken is a bit for each step. Beside that there is a byte for each stretch of a
//! megabyte: how long its longest gap may be. The search runs along these bytes and looks at the
//! bits of a stretch only if there may be room. If there was none after all, the byte learns it.
//!
//! There are a few such rows. All threads use the first, so that what is kept lies close
//! together. One that finds it busy goes on to the next and stays there for a while: nobody waits.
//! What is given back while its row is busy is left on a pile for whoever comes next.
//!
//! Between blocks of all sizes some room is always left that is too small for the next one: a sixth
//! of all this memory. No allocator can help that, for it may not move what it gave out. The server
//! can: the land around players is most of what lies here, and stays for as long as they do. So
//! where much is left between the blocks of a stretch ([`is_sparse`]), whoever knows of a block there
//! that will stay copies it to a row of its own ([`take_close`]), where one is laid beside the other
//! and a stretch is only begun if it is empty. (Garbage collectors empty thinly filled regions in the
//! same way, and Redis the pages of its allocator.)

use super::lasting::{self, Ground};
use std::alloc::Layout;
use std::cell::Cell;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

const STEP: usize = 256;
/// The longest block, in steps.
const LONGEST: usize = 256;
/// Steps in a stretch, and words of bits. No block lies across two of them.
const STRETCH: usize = 4096;
const WORDS: usize = STRETCH / 64;
/// The sizes of the blocks that are kept here.
const SIZES: std::ops::RangeInclusive<usize> = 2048..=LONGEST * STEP;

const ROWS: usize = 8;
/// And so many more for what the start of the server makes, which lie in a file (see [`lasting`]).
const LASTING: usize = 2 * lasting::PARTS;
/// And the last one for what stays and was laid close together (`take_close`).
const CLOSE: usize = ROWS + LASTING;
/// How much address space is asked for, for all rows. Only what is written to takes memory. (A
/// system that counts it all the same says no, and mimalloc has everything.)
const ROOM: usize = (CLOSE + 1) * LENGTH;
const LENGTH: usize = 8 << 30;

/// Where the rows begin, one after the other: `UNKNOWN` before the first block, `NOWHERE` if
/// the system gives no room.
static START: AtomicUsize = AtomicUsize::new(UNKNOWN);
const UNKNOWN: usize = 0;
const NOWHERE: usize = 1;

static SHELVES: [Shelf; CLOSE + 1] = [const { Shelf { row: Mutex::new(Row::NONE), pile: AtomicPtr::new(std::ptr::null_mut()) } }; CLOSE + 1];

// (Apart from each other, so that threads at two of them do not get in each other's way.)
#[repr(align(128))]
struct Shelf {
    row: Mutex<Row>,
    /// Blocks that were given back while somebody had the row.
    pile: AtomicPtr<Back>,
}

thread_local! {
    /// The row this thread uses.
    static MINE: Cell<usize> = const { Cell::new(0) };
}

/// Now and then a thread goes back to the first row.
pub fn go_back() {
    MINE.set(0);
}

/// What stands in such a block.
struct Back {
    next: *mut Back,
    size: usize,
}

struct Row {
    start: usize,
    /// 0 before it is there.
    steps: usize,
    /// Steps in a page of the system: 16, or up to 256.
    per_page: usize,
    /// A bit for each step: taken.
    taken: Bits,
    /// A bit for each page: it takes memory. The other: it was empty when `tidy` came by.
    there: Bits,
    idle: Bits,
    /// A byte for each stretch: `LONGEST` less the length that no gap in it exceeds. (255 is a gap
    /// of one step or none.)
    tight: *mut u8,
    /// So many words of `taken` were ever used.
    used: usize,
    /// Behind the last block of `take_next`.
    next: usize,
    /// The part of the file it lies in, if it does.
    ground: Option<Ground>,
}

#[derive(Clone, Copy)]
struct Bits(*mut u64);

// SAFETY: the words are only touched by who holds the lock around `Row`.
unsafe impl Send for Row {}

impl Bits {
    fn word(&mut self, i: usize) -> &mut u64 {
        // SAFETY: `Row::open` made room for all words there are.
        unsafe { &mut *self.0.add(i) }
    }
    fn has(&mut self, i: usize) -> bool {
        *self.word(i / 64) >> (i % 64) & 1 != 0
    }
    /// Set or clear `n` bits from `i` on.
    fn fill(&mut self, i: usize, n: usize, on: bool) {
        let (mut i, end) = (i, i + n);
        while i < end {
            let k = (64 - i % 64).min(end - i);
            let mask = (u64::MAX >> (64 - k)) << (i % 64);
            let w = self.word(i / 64);
            *w = if on { *w | mask } else { *w & !mask };
            i += k;
        }
    }
}

/// Memory from the system, all zero, none of it there before it is written to.
pub(super) fn map(bytes: usize) -> Option<usize> {
    // SAFETY: a new mapping at a place the system picks.
    let p = unsafe {
        let how = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
        libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, how, -1, 0)
    };
    (p != libc::MAP_FAILED).then_some(p as usize)
}

/// Whether all is left to mimalloc: the way out should there ever be a fault in here. (Asked of the
/// system itself, for to ask in Rust takes memory.)
pub(super) fn turned_off() -> bool {
    // SAFETY: a name that ends in 0. What comes back is only compared.
    unsafe { !libc::getenv(c"FLINT_PLAIN_MEMORY".as_ptr()).is_null() }
}

/// The first of `n` set bits beside each other in a word (n from 1 to 64).
fn run_in(word: u64, n: usize) -> Option<usize> {
    // After each step a bit says that `have` bits from it on are set.
    let (mut w, mut have) = (word, 1);
    while have < n && w != 0 {
        let more = have.min(n - have);
        w &= w >> more;
        have += more;
    }
    (w != 0).then(|| w.trailing_zeros() as usize)
}

impl Row {
    const NONE: Row = Row {
        start: 0,
        steps: 0,
        per_page: 0,
        taken: Bits(std::ptr::null_mut()),
        there: Bits(std::ptr::null_mut()),
        idle: Bits(std::ptr::null_mut()),
        tight: std::ptr::null_mut(),
        used: 0,
        next: 0,
        ground: None,
    };

    /// A row of so many bytes from `start` on, on a system with pages of `page` bytes.
    fn new(start: usize, room: usize, page: usize) -> Option<Row> {
        if !page.is_power_of_two() || !(STEP..=LONGEST * STEP).contains(&page) {
            return None;
        }
        let (steps, per_page) = (room / STEP, page / STEP);
        let (a, b) = (steps / 64 * 8, steps.div_ceil(per_page * 64) * 8);
        let bits = map(a + b + b + steps / STRETCH)?;
        let at = |i: usize| Bits((bits + i) as *mut u64);
        Some(Row { start, steps, per_page, taken: at(0), there: at(a), idle: at(a + b), tight: (bits + a + b + b) as *mut u8, used: 0, next: 0, ground: None })
    }

    fn tight(&mut self) -> &mut [u8] {
        // SAFETY: as long as `open` made it.
        unsafe { std::slice::from_raw_parts_mut(self.tight, self.steps / STRETCH) }
    }

    /// The first `n` free steps beside each other.
    fn find(&mut self, n: usize) -> Option<usize> {
        let mut stretch = 0;
        loop {
            // (32 at once, which the compiler makes one comparison of.)
            let fits = |t: &u8| *t as usize <= LONGEST - n;
            let rest = &self.tight()[stretch..];
            let many = rest.chunks(32).position(|c| c.iter().fold(false, |any, t| any | fits(t)))? * 32;
            stretch += many + rest[many..].iter().position(fits)?;
            if let Some(at) = self.find_in(stretch, n) {
                return Some(at);
            }
            self.tight()[stretch] = (LONGEST + 1 - n).min(255) as u8;
            stretch += 1;
        }
    }

    fn find_in(&mut self, stretch: usize, n: usize) -> Option<usize> {
        // How many free steps lie right before the word.
        let mut before = 0;
        for i in stretch * WORDS..(stretch + 1) * WORDS {
            let free = !*self.taken.word(i);
            if before + free.trailing_ones() as usize >= n {
                return Some(i * 64 - before);
            }
            if n <= 64
                && let Some(at) = run_in(free, n)
            {
                return Some(i * 64 + at);
            }
            before = if free == u64::MAX { before + 64 } else { free.leading_ones() as usize };
        }
        None
    }

    /// Take `n` steps: where they are, and whether they are all zero.
    fn take(&mut self, n: usize) -> Option<(usize, bool)> {
        let at = self.find(n)?;
        let Some(g) = &mut self.ground else { return Some((at, self.mark(at, n))) };
        if !g.reach((at + n) * STEP) {
            return None;
        }
        self.mark(at, n);
        // (What went back to the system says there what the file says.)
        Some((at, false))
    }

    /// Take `n` steps right behind those taken last this way, or from the first stretch on that has nothing in it.
    fn take_next(&mut self, n: usize) -> Option<(usize, bool)> {
        if self.free_after(self.next) < n {
            let stretch = (0..self.steps / STRETCH).find(|&s| self.tight()[s] == 0 && (s * WORDS..(s + 1) * WORDS).all(|i| *self.taken.word(i) == 0))?;
            self.next = stretch * STRETCH;
        }
        let at = self.next;
        self.next += n;
        Some((at, self.mark(at, n)))
    }

    /// Whether a sixteenth of the memory that the stretch around a step takes is not used.
    fn is_sparse(&mut self, at: usize) -> bool {
        let first = at / STRETCH * STRETCH;
        let taken: u32 = (first / 64..(first + STRETCH) / 64).map(|i| self.taken.word(i).count_ones()).sum();
        let there = (first / self.per_page..(first + STRETCH) / self.per_page).filter(|&p| self.there.has(p)).count();
        there * self.per_page > taken as usize * 16 / 15
    }

    /// These steps are taken now. Whether they are all zero.
    fn mark(&mut self, at: usize, n: usize) -> bool {
        self.taken.fill(at, n, true);
        self.used = self.used.max((at + n).div_ceil(64));
        let mut zero = true;
        for page in at / self.per_page..(at + n).div_ceil(self.per_page) {
            zero &= !self.there.has(page);
            self.there.fill(page, 1, true);
            self.idle.fill(page, 1, false);
        }
        zero
    }

    fn give(&mut self, at: usize, n: usize) {
        self.taken.fill(at, n, false);
        // They make one gap with what is free on either side of them. (That may go on past the
        // stretch for pages that are given back, which is many stretches at once.)
        for stretch in at / STRETCH..(at + n).div_ceil(STRETCH) {
            let (first, end) = (at.max(stretch * STRETCH), (at + n).min((stretch + 1) * STRETCH));
            let gap = end - first + self.free_before(first) + self.free_after(end);
            let tight = &mut self.tight()[stretch];
            *tight = (*tight).min((LONGEST - gap.min(LONGEST)).min(255) as u8);
        }
    }

    /// How many free steps end at `at`, as far as the word before goes, within the stretch.
    fn free_before(&mut self, at: usize) -> usize {
        let mut n = 0;
        while n < LONGEST && (at - n) % STRETCH != 0 {
            let (i, bits) = ((at - n - 1) / 64, (at - n - 1) % 64 + 1);
            let more = (!*self.taken.word(i) << (64 - bits)).leading_ones() as usize;
            n += more;
            if more < bits {
                break;
            }
        }
        n
    }

    /// The same for those that begin there.
    fn free_after(&mut self, at: usize) -> usize {
        let mut n = 0;
        while n < LONGEST && (at + n) % STRETCH != 0 {
            let (i, bit) = ((at + n) / 64, (at + n) % 64);
            let more = (!*self.taken.word(i) >> bit).trailing_ones() as usize;
            n += more;
            if more < 64 - bit {
                break;
            }
        }
        n
    }

    /// Take `n` steps from `at` on too, right behind a block, if they are free.
    fn lengthen(&mut self, at: usize, n: usize) -> bool {
        if at % STRETCH == 0 || self.free_after(at) < n || self.ground.as_mut().is_some_and(|g| !g.reach((at + n) * STEP)) {
            return false;
        }
        self.mark(at, n);
        true
    }

    /// The pages `next_empty` said were given back, or not.
    fn went(&mut self, first: usize, n: usize, gone: bool) {
        if gone {
            self.there.fill(first, n, false);
        }
        self.idle.fill(first, n, false);
        self.give(first * self.per_page, n * self.per_page);
    }

    /// The next pages, from `page` on, that hold nothing and take memory: taken by the caller,
    /// as (first, how many). Those that were not empty the last time stay, unless `all`.
    fn next_empty(&mut self, page: &mut usize, all: bool) -> Option<(usize, usize)> {
        let end = (self.used * 64).div_ceil(self.per_page);
        while *page < end {
            let p = *page;
            if p % 64 == 0 && *self.there.word(p / 64) == 0 {
                *page += 64;
                continue;
            }
            // (Most words have no empty page: seen at once.)
            if self.per_page <= 64 && p * self.per_page % 64 == 0 && !self.has_empty(p * self.per_page / 64) {
                *page += 64 / self.per_page;
                continue;
            }
            *page += 1;
            if !self.empty(p) {
                continue;
            }
            if !all && !self.idle.has(p) {
                self.idle.fill(p, 1, true);
                continue;
            }
            let mut n = 1;
            while n < 256 && p + n < end && self.empty(p + n) && (all || self.idle.has(p + n)) {
                n += 1;
            }
            *page = p + n;
            self.taken.fill(p * self.per_page, n * self.per_page, true);
            return Some((p, n));
        }
        None
    }

    /// Whether a word of `taken` has a page with nothing in it.
    fn has_empty(&mut self, i: usize) -> bool {
        let (mut w, mut n) = (*self.taken.word(i), 1);
        while n < self.per_page {
            w |= w >> n;
            n *= 2;
        }
        // The first bit of each page.
        let firsts = if self.per_page == 64 { 1 } else { u64::MAX / ((1 << self.per_page) - 1) };
        w & firsts != firsts
    }

    fn empty(&mut self, page: usize) -> bool {
        let first = page * self.per_page;
        self.there.has(page)
            && if self.per_page < 64 {
                *self.taken.word(first / 64) >> (first % 64) & ((1 << self.per_page) - 1) == 0
            } else {
                (first / 64..(first + self.per_page) / 64).all(|i| *self.taken.word(i) == 0)
            }
    }
}

/// Whether a block like this belongs here.
#[inline]
pub fn fits(l: Layout) -> bool {
    SIZES.contains(&l.size()) && l.align() <= STEP
}

impl Shelf {
    /// The row, if nobody else has it, with what lay on the pile put back.
    fn try_row(&self) -> Option<MutexGuard<'_, Row>> {
        // (Nothing in here panics, and if it did the bits would still be what they are.)
        let mut row = match self.row.try_lock() {
            Ok(row) => row,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        if !self.pile.load(Ordering::Relaxed).is_null() {
            let mut next = self.pile.swap(std::ptr::null_mut(), Ordering::Acquire);
            while !next.is_null() {
                // SAFETY: whoever put it there had the block to itself, and left it to us.
                let (p, back) = (next as usize, unsafe { next.read() });
                let start = row.start;
                row.give((p - start) / STEP, back.size.div_ceil(STEP));
                next = back.next;
            }
        }
        Some(row)
    }

    /// The same, however long it takes.
    fn row(&self) -> MutexGuard<'_, Row> {
        loop {
            if let Some(row) = self.try_row() {
                return row;
            }
            drop(self.row.lock());
        }
    }
}

/// Where the rows begin. The first to ask makes them.
fn start() -> usize {
    let start = START.load(Ordering::Acquire);
    if start != UNKNOWN {
        return start;
    }
    let mut rows = SHELVES.each_ref().map(|s| s.row.lock().unwrap_or_else(|e| e.into_inner()));
    if START.load(Ordering::Acquire) == UNKNOWN {
        // SAFETY: a question with no conditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let start = (!turned_off()).then(|| map(ROOM)).flatten().filter(|&start| {
            rows.iter_mut().enumerate().all(|(i, row)| {
                let Some(new) = Row::new(start + i * LENGTH, LENGTH, page) else { return false };
                **row = new;
                // (The trays have the first part of the file.)
                row.ground = (ROWS..CLOSE).contains(&i).then(|| Ground::new(start + i * LENGTH, LENGTH, (i - ROWS + 1) * LENGTH));
                true
            })
        });
        START.store(start.unwrap_or(NOWHERE), Ordering::Release);
    }
    START.load(Ordering::Acquire)
}

/// Whether there is a shelf (and not all is left to mimalloc). The answer never changes.
#[inline]
pub fn is_there() -> bool {
    start() != NOWHERE
}

/// Room for so many bytes (one of `SIZES`), and whether all of it is zero. None: there is none.
pub fn take(size: usize) -> Option<(*mut u8, bool)> {
    if start() == NOWHERE {
        return None;
    }
    let take = |mut row: MutexGuard<'_, Row>| {
        let (at, zero) = row.take(size.div_ceil(STEP))?;
        Some(((row.start + at * STEP) as *mut u8, zero))
    };
    // (There are two rows for each part.)
    if let Some(part) = lasting::part().checked_sub(1)
        && let Some(block) = SHELVES[ROWS + part * 2..][..2].iter().find_map(|s| s.try_row().and_then(take))
    {
        return Some(block);
    }
    let mine = MINE.get();
    for i in (0..ROWS).map(|i| (mine + i) % ROWS) {
        if let Some(block) = SHELVES[i].try_row().and_then(take) {
            if i != mine {
                MINE.set(i);
            }
            return Some(block);
        }
    }
    // All are busy, or full.
    SHELVES[..ROWS].iter().find_map(|s| take(s.row()))
}

/// The same for something that is there already and will stay (see above).
pub fn take_close(size: usize) -> Option<*mut u8> {
    if start() == NOWHERE {
        return None;
    }
    let mut row = SHELVES[CLOSE].row();
    let (at, _) = row.take_next(size.div_ceil(STEP))?;
    Some((row.start + at * STEP) as *mut u8)
}

/// Whether much of the memory around a block is not used, so that it had better lie elsewhere. (No if
/// somebody is busy there.)
pub fn is_sparse(p: *mut u8) -> bool {
    row_of(p).and_then(Shelf::try_row).is_some_and(|mut row| {
        let at = (p as usize - row.start) / STEP;
        row.is_sparse(at)
    })
}

/// Which row a block is from, if any.
#[inline]
fn row_of(p: *mut u8) -> Option<&'static Shelf> {
    // (Whoever has a block from here has seen `START`.)
    let start = START.load(Ordering::Relaxed);
    if start <= NOWHERE {
        return None;
    }
    SHELVES.get((p as usize).wrapping_sub(start) / LENGTH)
}

/// Whether a block is one of `take`'s.
#[inline]
pub fn holds(p: *mut u8) -> bool {
    row_of(p).is_some()
}

/// The block at `p` of so many bytes is not needed any more.
///
/// # Safety
/// It came from `take` with as many, and nobody uses it.
pub unsafe fn give(p: *mut u8, size: usize) {
    let shelf = row_of(p).expect("a block of the shelf");
    if let Some(mut row) = shelf.try_row() {
        let at = (p as usize - row.start) / STEP;
        return row.give(at, size.div_ceil(STEP));
    }
    let back = p as *mut Back;
    let mut next = shelf.pile.load(Ordering::Relaxed);
    loop {
        // SAFETY: the block is large enough, lies on a whole step and is nobody's.
        unsafe { back.write(Back { next, size }) };
        match shelf.pile.compare_exchange_weak(next, back, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => return,
            Err(now) => next = now,
        }
    }
}

/// Make the block at `p` longer or shorter where it is. Whether that was possible.
///
/// # Safety
/// It came from `take` with `size` bytes. If this returns true it now has `new` (of `SIZES`).
pub unsafe fn resize(p: *mut u8, size: usize, new: usize) -> bool {
    let (n, m) = (size.div_ceil(STEP), new.div_ceil(STEP));
    if n == m {
        return true;
    }
    let Some(mut row) = row_of(p).and_then(Shelf::try_row) else { return false };
    let at = (p as usize - row.start) / STEP;
    if m < n {
        row.give(at + m, n - m);
        return true;
    }
    row.lengthen(at + n, m - n)
}

/// What lies in the file and was only made by the start stays there from now on.
pub fn settle() {
    for shelf in &SHELVES[ROWS..] {
        if let Some(g) = &mut shelf.row().ground {
            g.settle();
        }
    }
}

/// Give pages that hold nothing back to the system: those that were empty the last time already,
/// or `all` of them.
pub fn tidy(all: bool) {
    if START.load(Ordering::Acquire) <= NOWHERE {
        return;
    }
    for shelf in &SHELVES {
        let mut page = 0;
        let mut row = shelf.row();
        while let Some((first, n)) = row.next_empty(&mut page, all) {
            let (start, per_page) = (row.start, row.per_page);
            // Others go on meanwhile.
            drop(row);
            let size = per_page * STEP;
            // SAFETY: the pages are ours, and hold nothing: they are marked as taken.
            let gone = unsafe { libc::madvise((start + first * size) as *mut _, n * size, libc::MADV_DONTNEED) } == 0;
            row = shelf.row();
            row.went(first, n, gone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Against a row of plain marks: nothing is given out twice, the lowest gap is found, zero
    /// means zero, and only what is empty goes.
    #[test]
    fn the_row_is_what_it_says() {
        for (seed, room, page) in [(1, 1 << 20, 16), (2, 4 << 20, 16), (3, 10 << 20, 16), (4, 4 << 20, 64), (5, 20 << 20, 256)] {
            let mut rng = fastrand::Rng::with_seed(seed);
            let mut row = Row::new(0, room, page * STEP).unwrap();
            let (steps, per_page) = (room / STEP, row.per_page);
            let (mut marks, mut there) = (vec![false; steps], vec![false; steps / per_page]);
            let mut blocks: BTreeMap<usize, usize> = BTreeMap::new();
            let mut full = 0;
            for turn in 0..30_000 {
                // It fills up and empties by turns.
                if rng.u32(..100) < if turn / 5000 % 2 == 0 { 65 } else { 35 } {
                    let n = if rng.bool() { rng.usize(1..=LONGEST) } else { rng.usize(1..48) };
                    let gap = (0..steps).step_by(STRETCH).find_map(|first| {
                        let mut at = first;
                        marks[first..first + STRETCH].chunk_by(|a, b| a == b).find_map(|c| {
                            at += c.len();
                            (!c[0] && c.len() >= n).then_some(at - c.len())
                        })
                    });
                    let got = row.take(n);
                    assert_eq!(got.map(|g| g.0), gap, "turn {turn}");
                    let Some((at, zero)) = got else {
                        full += 1;
                        continue;
                    };
                    let pages = at / per_page..(at + n).div_ceil(per_page);
                    assert_eq!(zero, !there[pages.clone()].contains(&true));
                    there[pages].fill(true);
                    marks[at..at + n].fill(true);
                    blocks.insert(at, n);
                } else if let Some((&at, &n)) = blocks.range(rng.usize(..steps)..).next() {
                    blocks.remove(&at);
                    row.give(at, n);
                    marks[at..at + n].fill(false);
                }
                if turn % 500 == 0 {
                    let empty = |p: usize| !marks[p * per_page..][..per_page].contains(&true);
                    let (mut page, all) = (0, rng.bool());
                    let mut gone = 0;
                    while let Some((first, n)) = row.next_empty(&mut page, all) {
                        assert!((first..first + n).all(|p| empty(p) && there[p]));
                        assert!((first * per_page..(first + n) * per_page).all(|i| row.taken.has(i)));
                        row.went(first, n, true);
                        there[first..first + n].fill(false);
                        gone += n;
                    }
                    assert!(!all || (0..there.len()).all(|p| !there[p] || !empty(p)), "{gone}");
                }
            }
            assert!((0..steps).all(|i| row.taken.has(i) == marks[i]));
            assert!(seed != 1 || full > 0, "it never was full");
        }
    }

    /// What stays empty goes back to the system the second time, and is zero when it is taken again.
    #[test]
    fn empty_pages_go_the_second_time() {
        let mut row = Row::new(0, 1 << 20, 4096).unwrap();
        let k = row.per_page;
        assert_eq!(row.take(LONGEST), Some((0, true)));
        assert_eq!(row.take(1), Some((LONGEST, true)));
        row.give(0, LONGEST);
        assert_eq!(row.next_empty(&mut 0, false), None);
        // Used in between: it has to wait anew.
        assert_eq!(row.take(1), Some((0, false)));
        row.give(0, 1);
        let gone = row.next_empty(&mut 0, false);
        assert_eq!(gone, Some((1, LONGEST / k - 1)));
    }

    #[test]
    fn runs_of_bits() {
        let mut rng = fastrand::Rng::with_seed(4);
        for _ in 0..20_000 {
            let w = rng.u64(..) | rng.u64(..) | if rng.bool() { rng.u64(..) } else { u64::MAX << rng.u32(..64) };
            let n = rng.usize(1..=64);
            let plain = (0..=64 - n).find(|&i| (i..i + n).all(|b| w >> b & 1 != 0));
            assert_eq!(run_in(w, n), plain);
        }
    }

    /// What it costs beside mimalloc, with 1, 4 and 16 threads: `cargo test --release shelf_bench
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "bench"]
    fn shelf_bench() {
        fn round(threads: usize, live: usize, take: fn(usize) -> *mut u8, give: fn(*mut u8, usize)) -> f64 {
            const TURNS: usize = 300_000;
            let t = std::time::Instant::now();
            std::thread::scope(|s| {
                for me in 0..threads {
                    s.spawn(move || {
                        let mut rng = fastrand::Rng::with_seed(me as u64);
                        let size = |rng: &mut fastrand::Rng| rng.usize(SIZES).min(rng.usize(SIZES)).min(rng.usize(SIZES));
                        let mut kept: Vec<(*mut u8, usize)> = (0..live / threads).map(|_| size(&mut rng)).map(|n| (take(n), n)).collect();
                        for _ in 0..TURNS {
                            let n = size(&mut rng);
                            let i = rng.usize(..kept.len());
                            let (p, was) = std::mem::replace(&mut kept[i], (take(n), n));
                            give(p, was);
                        }
                        kept.into_iter().for_each(|(p, n)| give(p, n));
                    });
                }
            });
            t.elapsed().as_nanos() as f64 / (TURNS * threads) as f64
        }
        for threads in [1, 4, 16] {
            for live in [2_000, 60_000] {
                let a = round(threads, live, |n| take(n).unwrap().0, |p, n| unsafe { give(p, n) });
                use std::alloc::GlobalAlloc;
                let b = round(threads, live, |n| unsafe { mimalloc::MiMalloc.alloc(Layout::from_size_align(n, 8).unwrap()) }, |p, n| unsafe {
                    mimalloc::MiMalloc.dealloc(p, Layout::from_size_align(n, 8).unwrap())
                });
                println!("{threads} threads, {live} blocks: {a:.0} ns a block here, {b:.0} by mimalloc");
            }
        }
    }

    /// What will stay lies block behind block, and only where nothing else is, or has left again.
    #[test]
    fn what_stays_lies_close_together() {
        let mut rng = fastrand::Rng::with_seed(6);
        let mut row = Row::new(0, 8 << 20, 4096).unwrap();
        let mut blocks: BTreeMap<usize, usize> = BTreeMap::new();
        for turn in 0..20_000 {
            if blocks.len() < 300 && rng.u8(..10) < 6 {
                let n = rng.usize(8..60);
                let Some((at, _)) = row.take_next(n) else { continue };
                let before = blocks.range(..at + n).next_back().map(|(&b, &n)| b + n);
                assert!(before.is_none_or(|end| end <= at), "turn {turn}: nothing is given out twice");
                assert!(blocks.insert(at, n).is_none());
                assert!(at / STRETCH == (at + n - 1) / STRETCH);
            } else if let Some((&at, &n)) = blocks.range(rng.usize(..row.steps)..).next() {
                blocks.remove(&at);
                row.give(at, n);
            }
        }
        let taken: usize = (0..row.steps / 64).map(|i| row.taken.word(i).count_ones() as usize).sum();
        assert_eq!(taken, blocks.values().sum::<usize>());
        assert!((0..row.steps).all(|i| !row.taken.has(i) || blocks.range(..=i).next_back().is_some_and(|(at, n)| i < at + n)));
    }

    /// Where every other block has gone it is sparse, but not where they lie close.
    #[test]
    fn it_is_told_where_much_is_left_between() {
        let mut row = Row::new(0, 4 << 20, 4096).unwrap();
        let blocks: Vec<usize> = (0..200).map(|_| row.take_next(30).unwrap().0).collect();
        assert!(blocks[1..100].iter().zip(&blocks).all(|(b, a)| *b == a + 30));
        assert!(!row.is_sparse(blocks[0]) && !row.is_sparse(blocks[199]));
        blocks.iter().step_by(4).filter(|&&at| at < STRETCH).for_each(|&at| row.give(at, 30));
        assert!(row.is_sparse(blocks[1]) && !row.is_sparse(blocks[199]));
        // What goes where all is empty goes back to the system, and is begun anew.
        blocks.iter().enumerate().filter(|(i, at)| i % 4 != 0 && **at < STRETCH).for_each(|(_, &at)| row.give(at, 30));
        while let Some((first, n)) = row.next_empty(&mut 0, true) {
            row.went(first, n, true);
        }
        row.next = STRETCH * 2;
        assert_eq!(row.take_next(30), Some((0, true)));
    }
}
