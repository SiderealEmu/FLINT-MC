//! One place for all small blocks.
//!
//! An allocator like mimalloc has pages of 64 KiB for each size, in each thread. That is fast, and
//! as long as things come and go it costs little. But a game's small things are of all ages: next
//! to the packets and lists of this very tick lie a mob's memories, the loot tables read when the
//! first zombie died, the biomes of a chunk somebody may come back to. One such block is enough to
//! keep its 64 KiB, and with 30 players in the world half of all memory in such pages was room
//! between blocks.
//!
//! Here a page (a tray) is as small as the system's own, 4 KiB, holds blocks of one size, and
//! belongs to no thread. A tray with nothing on it goes back to the system within two seconds
//! ([`tidy`]) or serves another size. New blocks come from the fullest trays, so that the
//! emptiest have a chance to run out.
//!
//! No thread takes a block from a tray by itself. It gets a handful at a time and keeps those it
//! frees, whoever made them, until it has two hands full ([`Hand`]). So most of the time a block
//! costs a few instructions and no lock, and a thread about to sleep empties its hands ([`rest`]).
//!
//! What is free is written down beside the trays, not on them, so nothing has to be read again
//! that nobody uses.

use super::lasting::{self, Ground};
use super::shelf::{map, turned_off};
use std::alloc::Layout;
use std::cell::{Cell, UnsafeCell};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

const TRAY: usize = 4096;
/// How much address space is asked for. Only what is written to takes memory. (A system that counts
/// it all the same says no, and mimalloc has everything.)
const ROOM: usize = 16 << 30;
const TRAYS: usize = ROOM / TRAY;
/// The first half of them is for all there is. The others are for what the start of the server makes,
/// and lie in a file, in as many parts as [`lasting::part`] says.
const LASTING: usize = TRAYS / 2;
const PARTS: usize = lasting::PARTS + 1;
const PART: usize = (TRAYS - LASTING) / lasting::PARTS;

/// The sizes there are: as many blocks as fit on a tray, in steps of 16 bytes.
const SIZES: [u16; KINDS] = [8, 16, 24, 32, 48, 64, 80, 96, 112, 128, 144, 160, 192, 224, 256, 304, 336, 368, 400, 448, 512, 576, 672, 816, 1024, 1360, 2048];
const KINDS: usize = 27;
/// The largest block that belongs here. (From 2 KiB on there is the shelf.)
const LARGEST: usize = 2047;

/// Which kind a size is, by its steps of 8 bytes.
static KIND: [u8; LARGEST / 8 + 2] = {
    let (mut of, mut i, mut k) = ([0; LARGEST / 8 + 2], 0, 0);
    while i < of.len() {
        while i * 8 > SIZES[k] as usize {
            k += 1;
        }
        of[i] = k as u8;
        i += 1;
    }
    of
};

/// How many blocks a hand holds.
const fn handful(kind: usize) -> usize {
    let n = TRAY / SIZES[kind] as usize;
    if n > 32 { 32 } else { n }
}

/// Where the trays begin: `UNKNOWN` before the first block, `NOWHERE` if the system gives no room.
static START: AtomicUsize = AtomicUsize::new(UNKNOWN);
const UNKNOWN: usize = 0;
const NOWHERE: usize = 1;
/// Where what is written down about them begins.
static NOTES: AtomicUsize = AtomicUsize::new(0);

/// A free block, with the next of its row in it.
type Block = *mut Next;
struct Next(Block);

/// What a thread has of one kind at hand.
struct Hand {
    now: Block,
    /// How many more `now` takes.
    room: u32,
    /// And another handful, or none, so that a thread that takes one and gives one back does
    /// not run for each.
    more: Block,
}

thread_local! {
    static HANDS: UnsafeCell<[Hand; KINDS]> = const {
        let mut all = [const { Hand { now: null_mut(), room: 0, more: null_mut() } }; KINDS];
        let mut k = 0;
        while k < KINDS {
            all[k].room = handful(k) as u32;
            k += 1;
        }
        UnsafeCell::new(all)
    };
    /// Whether somebody will empty this thread's hands at its end.
    static WATCHED: Cell<Watched> = const { Cell::new(Watched::Not) };
    static END: End = const { End };
}

#[derive(Clone, Copy, PartialEq)]
enum Watched {
    Not,
    Yes,
    /// The end has been: from now on the hands stay empty.
    Over,
}

struct End;

impl Drop for End {
    fn drop(&mut self) {
        rest();
        WATCHED.set(Watched::Over);
        // One block more fills them, and goes on to its tray.
        HANDS.with(|h| {
            // SAFETY: `take` and `give` do not call each other while they hold such a reference.
            unsafe { &mut *h.get() }.iter_mut().for_each(|h| h.room = 1);
        });
    }
}

/// What is known about a tray.
struct Tray {
    /// A bit for each block that lies on it.
    free: [u64; 8],
    /// Those beside it in its list, plus one. (0: none.)
    next: u32,
    prev: u32,
    /// How many blocks lie on it.
    left: u16,
    kind: u8,
    /// Which list it is in: `NO_LIST`, or how empty it is.
    list: u8,
}

const LISTS: usize = 4;
const NO_LIST: u8 = 0;

/// The trays of one kind that have a block to give, as lists: the fullest trays first. (By
/// their number plus one.) Each part of the trays has lists of its own.
struct Kind([[u32; LISTS + 1]; PARTS]);

// (Apart from each other, so that threads at two of them do not get in each other's way.)
#[repr(align(128))]
struct Locked<T>(Mutex<T>);

static OF_KIND: [Locked<Kind>; KINDS] = [const { Locked(Mutex::new(Kind([[0; LISTS + 1]; PARTS]))) }; KINDS];
static EMPTY: [Locked<Empty>; PARTS] = {
    let (mut all, mut i) = ([const { Locked(Mutex::new(Empty { first: 0, used: 0, end: LASTING / 64, ground: None })) }; PARTS], 1);
    while i < PARTS {
        let first = (LASTING + (i - 1) * PART) / 64;
        all[i] = Locked(Mutex::new(Empty { first, used: first, end: first + PART / 64, ground: None }));
        i += 1;
    }
    all
};

/// The trays that are nobody's. (Their bits are among the notes.)
struct Empty {
    /// No word of `TAKEN` before this one has a tray to give.
    first: usize,
    /// No word from this one on was ever used.
    used: usize,
    /// Where they end.
    end: usize,
    /// The part of the file they lie in, if they do.
    ground: Option<Ground>,
}

/// Which part a tray belongs to.
fn part(t: usize) -> usize {
    if t < LASTING { 0 } else { (t - LASTING) / PART + 1 }
}

/// The rows of bits, a bit for each tray: it is somebody's; it takes memory; it was nobody's when
/// `tidy` came by.
const TAKEN: usize = 0;
const THERE: usize = 1;
const IDLE: usize = 2;
const WORDS: usize = TRAYS / 64;

fn lock<T>(l: &'static Locked<T>) -> MutexGuard<'static, T> {
    // (Nothing in here panics.)
    l.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A word of the bits.
///
/// # Safety
/// Only for who holds `EMPTY`, and no two at once.
unsafe fn word(row: usize, i: usize) -> &'static mut u64 {
    unsafe { &mut *((NOTES.load(Ordering::Relaxed) + TRAYS * size_of::<Tray>()) as *mut u64).add(row * WORDS + i) }
}

/// What is known about tray `t`.
///
/// # Safety
/// Only for who holds the lock of its kind, or got it from `Empty::take` just now, and no two of
/// the same tray at once.
unsafe fn tray(t: usize) -> &'static mut Tray {
    unsafe { &mut *(NOTES.load(Ordering::Relaxed) as *mut Tray).add(t) }
}

impl Empty {
    /// A tray, the first there is.
    fn take(&mut self) -> Option<usize> {
        for i in self.first..self.end {
            // SAFETY: we have the lock, here and below.
            let taken = unsafe { word(TAKEN, i) };
            if *taken != u64::MAX {
                if self.ground.as_mut().is_some_and(|g| !g.reach(((i * 64 - LASTING) % PART + 64) * TRAY)) {
                    return None;
                }
                let b = taken.trailing_ones() as usize;
                *taken |= 1 << b;
                unsafe { *word(THERE, i) |= 1 << b };
                unsafe { *word(IDLE, i) &= !(1 << b) };
                self.first = i;
                self.used = self.used.max(i + 1);
                return Some(i * 64 + b);
            }
        }
        self.first = self.end;
        None
    }

    fn give(&mut self, t: usize) {
        // SAFETY: we have the lock.
        unsafe { *word(TAKEN, t / 64) &= !(1 << (t % 64)) };
        self.first = self.first.min(t / 64);
    }
}

impl Kind {
    fn unlink(&mut self, t: usize) {
        // SAFETY: trays of this kind, one after the other, here and below.
        let (list, next, prev) = unsafe { (tray(t).list, tray(t).next, tray(t).prev) };
        if list == NO_LIST {
            return;
        }
        match prev {
            0 => self.0[part(t)][list as usize] = next,
            p => unsafe { tray(p as usize - 1).next = next },
        }
        if next != 0 {
            unsafe { tray(next as usize - 1).prev = prev };
        }
        unsafe { tray(t).list = NO_LIST };
    }

    /// Puts a tray into the list where it belongs by now.
    fn sort(&mut self, t: usize, of: usize) {
        // SAFETY: as above.
        let (left, was) = unsafe { (tray(t).left as usize, tray(t).list) };
        let list = if left == 0 { NO_LIST } else { 1 + ((left - 1) * LISTS / of) as u8 };
        if list == was {
            return;
        }
        self.unlink(t);
        if list == NO_LIST {
            return;
        }
        let head = std::mem::replace(&mut self.0[part(t)][list as usize], t as u32 + 1);
        if head != 0 {
            unsafe { tray(head as usize - 1).prev = t as u32 + 1 };
        }
        let me = unsafe { tray(t) };
        (me.next, me.prev, me.list) = (head, 0, list);
    }

    /// Up to `want` blocks as a row, and how many.
    fn take(&mut self, kind: usize, want: usize) -> (Block, usize) {
        let (size, of) = (SIZES[kind] as usize, TRAY / SIZES[kind] as usize);
        let start = START.load(Ordering::Relaxed);
        let (mut row, mut n) = (null_mut(), 0);
        let mut from = lasting::part();
        while n < want {
            let t = match self.0[from][1..].iter().find(|&&t| t != 0) {
                Some(&t) => t as usize - 1,
                // (Not for the rest of a handful.)
                None if n > 0 => break,
                None => {
                    let Some(t) = lock(&EMPTY[from]).take() else {
                        if from == 0 {
                            break;
                        }
                        // (The file has no room for more.)
                        from = 0;
                        continue;
                    };
                    // SAFETY: it is ours alone.
                    let new = unsafe { tray(t) };
                    let free = std::array::from_fn(|i| match of.saturating_sub(i * 64) {
                        0 => 0,
                        n if n >= 64 => u64::MAX,
                        n => (1 << n) - 1,
                    });
                    *new = Tray { free, next: 0, prev: 0, left: of as u16, kind: kind as u8, list: NO_LIST };
                    self.sort(t, of);
                    t
                }
            };
            // SAFETY: it is of this kind.
            let on = unsafe { tray(t) };
            debug_assert_eq!(on.kind as usize, kind);
            for (i, free) in on.free.iter_mut().enumerate() {
                while *free != 0 && n < want {
                    let b = i * 64 + free.trailing_zeros() as usize;
                    *free &= *free - 1;
                    let p = (start + t * TRAY + b * size) as Block;
                    // SAFETY: a free block, which nobody else knows of.
                    unsafe { p.write(Next(row)) };
                    (row, n, on.left) = (p, n + 1, on.left - 1);
                }
            }
            self.sort(t, of);
        }
        (row, n)
    }

    /// A row of blocks goes back onto its trays.
    ///
    /// # Safety
    /// They are of this kind and nobody uses them.
    unsafe fn give(&mut self, kind: usize, mut row: Block) {
        let (size, of) = (SIZES[kind] as usize, TRAY / SIZES[kind] as usize);
        // (So that a block's number is found without a division. It is exact for multiples.)
        let by = (1usize << 20).div_ceil(size);
        let start = START.load(Ordering::Relaxed);
        while !row.is_null() {
            let at = row as usize - start;
            row = unsafe { (*row).0 };
            let (t, b) = (at / TRAY, (at % TRAY * by) >> 20);
            // SAFETY: a tray of this kind, for there is a block of it.
            let to = unsafe { tray(t) };
            debug_assert!(to.kind as usize == kind && b * size == at % TRAY && to.free[b / 64] >> (b % 64) & 1 == 0, "a block came back twice");
            to.free[b / 64] |= 1 << (b % 64);
            to.left += 1;
            if to.left as usize == of {
                self.unlink(t);
                lock(&EMPTY[part(t)]).give(t);
            } else {
                self.sort(t, of);
            }
        }
    }
}

/// Where the trays begin. The first to ask makes room for them.
fn start() -> usize {
    let start = START.load(Ordering::Acquire);
    if start != UNKNOWN {
        return start;
    }
    let _one = lock(&EMPTY[0]);
    if START.load(Ordering::Acquire) == UNKNOWN {
        // SAFETY: a question with no conditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        // (With larger pages a tray would not go back by itself.)
        let room = if page == TRAY && !turned_off() { map(ROOM) } else { None };
        let notes = map(TRAYS * size_of::<Tray>() + 3 * WORDS * 8);
        NOTES.store(notes.unwrap_or(0), Ordering::Release);
        for (i, of) in EMPTY[1..].iter().enumerate() {
            lock(of).ground = room.map(|r| Ground::new(r + (LASTING + i * PART) * TRAY, PART * TRAY, i * PART * TRAY));
        }
        START.store(room.filter(|_| notes.is_some()).unwrap_or(NOWHERE), Ordering::Release);
    }
    START.load(Ordering::Acquire)
}

/// Whether a block like this belongs here.
#[inline]
pub fn fits(l: Layout) -> bool {
    l.size() <= LARGEST && l.align() <= 16
}

/// The kind of a block that [`fits`].
#[inline]
fn kind_of(l: Layout) -> usize {
    // (All sizes but 8 and 24 are multiples of 16, and those are not multiples of a larger
    // alignment.)
    KIND[l.pad_to_align().size().div_ceil(8)] as usize
}

/// Whether blocks of these two layouts are the same.
#[inline]
pub fn same(a: Layout, b: Layout) -> bool {
    kind_of(a) == kind_of(b)
}

/// A block that [`fits`], or null: there is none.
#[inline]
pub fn take(l: Layout) -> *mut u8 {
    let kind = kind_of(l);
    HANDS.with(|h| {
        // SAFETY: nobody else has a reference to this thread's hands (`fetch` makes its own later).
        let hand = unsafe { &mut (*h.get())[kind] };
        let p = hand.now;
        if p.is_null() {
            return fetch(kind);
        }
        // SAFETY: a free block has the next in it.
        hand.now = unsafe { (*p).0 };
        hand.room += 1;
        p.cast()
    })
}

/// Whether a block is one of `take`'s.
#[inline]
pub fn holds(p: *mut u8) -> bool {
    // (Whoever has a block from here has seen `START`. The two that mean something else are so
    // small that nothing lies less than `ROOM` behind them.)
    (p as usize).wrapping_sub(START.load(Ordering::Relaxed)) < ROOM
}

/// The block at `p` is not needed any more.
///
/// # Safety
/// It came from `take` with this layout, and nobody uses it.
#[inline]
pub unsafe fn give(p: *mut u8, l: Layout) {
    let kind = kind_of(l);
    HANDS.with(|h| {
        // SAFETY: as in `take`. The block is large enough for a pointer, and aligned.
        let hand = unsafe { &mut (*h.get())[kind] };
        let p: Block = p.cast();
        unsafe { p.write(Next(hand.now)) };
        hand.now = p;
        hand.room -= 1;
        if hand.room == 0 {
            put_back(kind);
        }
    })
}

/// The first of a new handful.
#[cold]
#[inline(never)]
fn fetch(kind: usize) -> *mut u8 {
    if start() == NOWHERE {
        return null_mut();
    }
    let over = !watched();
    HANDS.with(|h| {
        let h = h.get();
        // SAFETY: as in `take`, and there are no calls while there is a reference.
        let more = std::mem::replace(unsafe { &mut (*h)[kind].more }, null_mut());
        let (row, n) = if over {
            lock(&OF_KIND[kind]).take(kind, 1)
        } else if !more.is_null() {
            (more, handful(kind))
        } else {
            lock(&OF_KIND[kind]).take(kind, handful(kind))
        };
        if n > 0 {
            let hand = unsafe { &mut (*h)[kind] };
            hand.now = unsafe { (*row).0 };
            hand.room -= n as u32 - 1;
        }
        row.cast()
    })
}

/// A hand is full.
#[cold]
#[inline(never)]
fn put_back(kind: usize) {
    let over = !watched();
    HANDS.with(|h| {
        // SAFETY: as in `take`.
        let hand = unsafe { &mut (*h.get())[kind] };
        let now = std::mem::replace(&mut hand.now, null_mut());
        let old = if over {
            hand.room = 1;
            now
        } else {
            hand.room = handful(kind) as u32;
            std::mem::replace(&mut hand.more, now)
        };
        if !old.is_null() {
            // SAFETY: they were given to us.
            unsafe { lock(&OF_KIND[kind]).give(kind, old) };
        }
    })
}

/// Sees to it that the thread's hands are emptied when it ends. False: it has ended already.
fn watched() -> bool {
    if WATCHED.get() == Watched::Not {
        // (First, for this may need memory itself.)
        WATCHED.set(Watched::Yes);
        if END.try_with(|_| ()).is_err() {
            WATCHED.set(Watched::Over);
        }
    }
    WATCHED.get() != Watched::Over
}

/// The calling thread keeps no block at hand.
pub fn rest() {
    if WATCHED.get() != Watched::Yes {
        return;
    }
    for kind in 0..KINDS {
        let (now, more) = HANDS.with(|h| {
            // SAFETY: as in `take`.
            let hand = unsafe { &mut (*h.get())[kind] };
            hand.room = handful(kind) as u32;
            (std::mem::replace(&mut hand.now, null_mut()), std::mem::replace(&mut hand.more, null_mut()))
        });
        if !now.is_null() || !more.is_null() {
            let mut of = lock(&OF_KIND[kind]);
            // SAFETY: they were given to us.
            unsafe {
                of.give(kind, now);
                of.give(kind, more);
            }
        }
    }
}

/// Gives trays back to the system that are nobody's and take memory: those that were so the last
/// time already, or `all`.
pub fn tidy(all: bool) {
    let start = START.load(Ordering::Acquire);
    if start <= NOWHERE {
        return;
    }
    (0..PARTS).for_each(|part| tidy_part(start, part, all));
}

/// What lies in the file and was only made by the start stays there from now on.
pub fn settle() {
    EMPTY.iter().filter_map(|of| lock(of).ground.as_mut().map(Ground::settle)).for_each(drop);
}

fn tidy_part(start: usize, part: usize, all: bool) {
    let (of, mut i) = (&EMPTY[part], if part == 0 { 0 } else { (LASTING + (part - 1) * PART) / 64 });
    loop {
        // Those that go are somebody's (ours) meanwhile, and nobody has to wait.
        let mut go = 0;
        {
            let e = lock(of);
            while i < e.used && go == 0 {
                // SAFETY: we have the lock.
                let (taken, idle) = unsafe { (word(TAKEN, i), word(IDLE, i)) };
                let empty = !*taken & unsafe { *word(THERE, i) };
                go = if all { empty } else { empty & *idle };
                *idle = empty & !go;
                *taken |= go;
                i += 1;
            }
        }
        if go == 0 {
            return;
        }
        let (at, mut left) = ((i - 1) * 64, go);
        while left != 0 {
            let first = left.trailing_zeros() as usize;
            let n = (left >> first).trailing_ones() as usize;
            // SAFETY: trays with nothing on them, which are ours.
            unsafe { libc::madvise((start + (at + first) * TRAY) as *mut _, n * TRAY, libc::MADV_DONTNEED) };
            left &= !((u64::MAX >> (64 - n)) << first);
        }
        let mut e = lock(of);
        // SAFETY: we have the lock.
        unsafe {
            *word(TAKEN, i - 1) &= !go;
            *word(THERE, i - 1) &= !go;
        }
        e.first = e.first.min(i - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn a_kind_is_large_enough_and_no_larger_than_needed() {
        for align in [1, 2, 4, 8, 16] {
            for size in 1..=LARGEST {
                let l = layout(size, align);
                let k = kind_of(l);
                assert!(fits(l) && SIZES[k] as usize >= size && SIZES[k] as usize % align.max(8) == 0, "{l:?}");
                assert!(k == 0 || (SIZES[k - 1] as usize) < l.pad_to_align().size(), "{l:?}");
            }
        }
        assert!(!fits(layout(LARGEST + 1, 8)) && !fits(layout(64, 32)));
        for (k, &n) in SIZES.iter().enumerate() {
            let by = (1usize << 20).div_ceil(n as usize);
            assert!((0..TRAY / n as usize).all(|b| (b * n as usize * by) >> 20 == b));
            // A step of 16 more, and one fewer would fit.
            assert!(k < 6 || TRAY / (n as usize + 16) < TRAY / n as usize, "{n}");
        }
    }

    /// Threads take and give back blocks of all sizes, their own and each other's: no two share
    /// a byte, all are aligned, and they are the same ones again and again.
    #[test]
    fn blocks_are_apart() {
        let pass: Mutex<Vec<(usize, Layout, u8)>> = Mutex::new(Vec::new());
        let whole = |&(p, l, mark): &(usize, Layout, u8)| unsafe { std::slice::from_raw_parts(p as *const u8, l.size()) }.iter().all(|b| *b == mark);
        std::thread::scope(|s| {
            for me in 0..4 {
                let (pass, whole) = (&pass, &whole);
                s.spawn(move || {
                    let mut rng = fastrand::Rng::with_seed(me);
                    let mut mine = Vec::new();
                    for turn in 0..60_000 {
                        // It grows and shrinks by turns.
                        if rng.u32(..100) < if turn / 10_000 % 2 == 0 { 60 } else { 40 } {
                            let l = layout(1 + rng.usize(..LARGEST) / rng.usize(1..64), 1 << rng.u32(..5));
                            let p = take(l);
                            assert!(!p.is_null() && holds(p) && p as usize % l.align() == 0);
                            let mark = rng.u8(..);
                            unsafe { p.write_bytes(mark, l.size()) };
                            mine.push((p as usize, l, mark));
                        } else if !mine.is_empty() {
                            let b = mine.swap_remove(rng.usize(..mine.len()));
                            assert!(whole(&b));
                            if rng.u32(..4) == 0 {
                                pass.lock().unwrap().push(b);
                            } else {
                                unsafe { give(b.0 as *mut u8, b.1) };
                            }
                        }
                        if turn % 100 == 0 {
                            mine.append(&mut pass.lock().unwrap());
                        }
                        if turn % 3000 == 0 {
                            rest();
                            tidy(rng.bool());
                        }
                    }
                    for b in mine {
                        assert!(whole(&b));
                        unsafe { give(b.0 as *mut u8, b.1) };
                    }
                });
            }
        });
        for b in pass.into_inner().unwrap() {
            assert!(whole(&b));
            unsafe { give(b.0 as *mut u8, b.1) };
        }
    }

    /// What it costs beside mimalloc, with 1, 4 and 16 threads: `cargo test --release tray_bench
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "bench"]
    fn tray_bench() {
        use std::alloc::GlobalAlloc;
        type Take = fn(Layout) -> *mut u8;
        type Give = fn(*mut u8, Layout);
        fn round(threads: usize, live: usize, across: bool, take: Take, give: Give) -> f64 {
            const TURNS: usize = 2_000_000;
            let sizes: Vec<Layout> = (0..4096).map(|_| layout(8 + fastrand::usize(..LARGEST - 8) / fastrand::usize(1..64), 8)).collect();
            let shared: Vec<Mutex<Vec<(usize, Layout)>>> = (0..threads).map(|_| Mutex::default()).collect();
            let t = std::time::Instant::now();
            std::thread::scope(|s| {
                for me in 0..threads {
                    let (sizes, shared) = (&sizes, &shared);
                    s.spawn(move || {
                        let mut rng = fastrand::Rng::with_seed(me as u64);
                        let new = |i: usize| {
                            let l = sizes[i % 4096];
                            let p = take(l);
                            unsafe { p.write(1) };
                            (p as usize, l)
                        };
                        let mut kept: Vec<(usize, Layout)> = (0..live / threads).map(new).collect();
                        for i in 0..TURNS {
                            let at = rng.usize(..kept.len());
                            let (p, was) = std::mem::replace(&mut kept[at], new(i));
                            give(p as *mut u8, was);
                            // What one made the next one frees.
                            if across && i % 8192 == 0 {
                                std::mem::swap(&mut *shared[(me + i / 8192) % shared.len()].lock().unwrap(), &mut kept);
                                if kept.is_empty() {
                                    kept = (0..live / threads).map(new).collect();
                                }
                            }
                        }
                        kept.into_iter().for_each(|(p, n)| give(p as *mut u8, n));
                    });
                }
            });
            t.elapsed().as_nanos() as f64 / (TURNS * threads) as f64
        }
        for threads in [1, 4, 16] {
            for live in [2_000, 200_000] {
                for across in [false, true] {
                    let a = round(threads, live, across, take, |p, n| unsafe { give(p, n) });
                    let b = round(threads, live, across, |n| unsafe { mimalloc::MiMalloc.alloc(n) }, |p, n| unsafe { mimalloc::MiMalloc.dealloc(p, n) });
                    println!("{threads} threads, {live} blocks, across threads {across}: {a:.1} ns a block here, {b:.1} by mimalloc");
                }
            }
        }
    }
}
