//! What the start of the server makes lies in a file, and takes memory only where it is used.
//!
//! A server reads a lot once: recipes, commands, advancements, what plugins add and what their
//! runtime notes down about each of them. All of it has to be there, but an hour later nearly
//! nobody has looked at most of it. With 28 plugins and nobody online it was 97 MB, of which 9
//! were looked at within a minute. The system would put the rest on the disk if it had a place
//! for it and were short of memory; few servers have such a place.
//!
//! So while the server starts ([`begin`] to [`settle`]) the shelf and the trays give out memory
//! that is a mapped file: a file without a name in the server's cache folder. What is written there
//! is in the file already, for everybody who looks. Then the same file is mapped at the same place
//! once more, as a copy of one's own that is only made of the pages somebody writes to. No byte
//! moves, so it makes no difference what other threads do in that moment: what they wrote before is
//! in the file, and what they write after goes to their copy. From then on a page nobody looks at
//! is no memory of the server's, one that is read is the system's copy of the file, which it
//! can drop whenever it needs the room, and one that is written to is memory as any other.
//!
//! Java keeps its classes that way (class data sharing), but makes that file beforehand.
//!
//! Players who come in before that end it early for what is made from then on ([`enough`]).
//!
//! A page of a file for which the disk has no room is a fault that ends the server. So the room is
//! asked for before it is used, and where the disk is nearly full, or is one that makes no such
//! promise, all stays in memory.

use std::cell::Cell;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

/// So much is added to a part of the file at a time.
const STEP: usize = 4 << 20;
/// The most that goes there, all in all.
const MOST: usize = 512 << 20;
/// How large the mappings are it ends up in, and how many there may be. (A process can have 65,530.)
const GRAIN: usize = 16 << 10;
const MOST_CUTS: usize = 16 << 10;
static CUTS: AtomicUsize = AtomicUsize::new(0);
/// The disk has to have so much room beside that.
const TO_SPARE: u64 = 1 << 30;

/// `STARTING` alone: what is made now goes there. Those who want something else add a `PAUSE`
/// meanwhile.
static STATE: AtomicUsize = AtomicUsize::new(0);
const STARTING: usize = 1;
const PAUSE: usize = 2;
/// Nothing more goes there, although the start is not over (`enough`).
const ENOUGH: usize = 1 << (usize::BITS - 1);
/// The file, open for as long as the server runs.
static FILE: AtomicI32 = AtomicI32::new(-1);
/// How many bytes of it have room on the disk.
static ROOM: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static HARDLY: Cell<bool> = const { Cell::new(false) };
}

/// How many parts of the file blocks are sorted into.
pub(super) const PARTS: usize = 2;

/// Which part of the file new blocks are to lie in, counted from 1. 0: they are not to lie there.
#[inline]
pub(super) fn part() -> usize {
    if on() { 1 + HARDLY.get() as usize } else { 0 }
}

#[inline]
fn on() -> bool {
    STATE.load(Ordering::Relaxed) == STARTING
}

/// What `work` makes on this thread is something hardly anybody will look at. It lies apart from the
/// rest, for of a file the system maps sixteen pages when one is looked at.
pub fn hardly_needed<T>(work: impl FnOnce() -> T) -> T {
    struct Was(bool);
    impl Drop for Was {
        fn drop(&mut self) {
            super::trays::rest();
            HARDLY.set(self.0);
        }
    }
    // (What a thread has at hand is of the other kind, before as after.)
    super::trays::rest();
    let _was = Was(HARDLY.replace(true));
    work()
}

/// The start of the server begins. (Before there is a folder, or where the file cannot be, nothing
/// changes.)
pub fn begin() {
    if FILE.load(Ordering::Acquire) < 0 {
        match open() {
            Ok(file) => FILE.store(file.into_raw_fd(), Ordering::Release),
            Err(e) => return log::debug!("what the start makes stays in memory: {e}"),
        }
    }
    STATE.fetch_or(STARTING, Ordering::AcqRel);
}

/// Somebody comes in while the server still starts. What is made for them is not something nobody
/// will look at: hundreds of megabytes of land would be written to the disk, only to be changed or
/// thrown away soon.
pub fn enough() {
    let _ = STATE.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |s| (s & STARTING != 0).then_some(s | ENOUGH));
}

/// The start is over.
pub fn settle() {
    if STATE.fetch_and(!(STARTING | ENOUGH), Ordering::AcqRel) & STARTING != 0 {
        super::trays::settle();
        super::shelf::settle();
    }
}

/// What `work` makes, much of which is soon thrown away, stays out of the file. (And so does what
/// other threads make in the meantime.)
pub fn aside<T>(work: impl FnOnce() -> T) -> T {
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            STATE.fetch_sub(PAUSE, Ordering::AcqRel);
        }
    }
    STATE.fetch_add(PAUSE, Ordering::AcqRel);
    let _over = Over;
    work()
}

fn open() -> io::Result<File> {
    let file = super::cold::nameless()?;
    let fd = file.as_raw_fd();
    let no = |why: &'static str| Err(io::Error::other(why));
    // SAFETY: questions about a file of ours, and all zeros are fine for their answers.
    unsafe {
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_FSIZE, &mut limit) != 0 || limit.rlim_cur != libc::RLIM_INFINITY {
            return no("the size of files is limited");
        }
        let mut fs: libc::statfs = std::mem::zeroed();
        if libc::fstatfs(fd, &mut fs) != 0 {
            return Err(io::Error::last_os_error());
        }
        // Those that keep room once it is promised: ext4, XFS, Btrfs, F2FS, and a container's layers.
        if ![0xef53, 0x5846_5342, 0x9123_683e, 0xf2f5_2010, 0x794c_7630].contains(&(fs.f_type as u32)) {
            return no("the cache folder's file system promises no room");
        }
        if fs.f_bavail as u64 * (fs.f_bsize as u64) < MOST as u64 + TO_SPARE {
            return no("the disk is nearly full");
        }
        // Btrfs writes a changed page to a new place, for which there may be no room, unless told
        // before anything is in the file. (Others do not know the word.)
        const GET: libc::c_ulong = 0x8008_6601;
        const SET: libc::c_ulong = 0x4008_6602;
        const IN_PLACE: libc::c_int = 0x0080_0000;
        let mut flags: libc::c_int = 0;
        if fs.f_type as u32 == 0x9123_683e && (libc::ioctl(fd, GET as _, &mut flags) != 0 || libc::ioctl(fd, SET as _, &(flags | IN_PLACE)) != 0) {
            return no("the file cannot be written in place");
        }
    }
    Ok(file)
}

/// A range of addresses that has a part of the file for itself, as long as it is, and is mapped to it
/// from its beginning on as far as it is used. Its owner has a lock around it.
pub(super) struct Ground {
    start: usize,
    len: usize,
    /// Where its part of the file begins.
    at: usize,
    /// So much of it is mapped, and so much of that settled.
    mapped: usize,
    settled: usize,
}

impl Ground {
    pub fn new(start: usize, len: usize, at: usize) -> Ground {
        Ground { start, len, at, mapped: 0, settled: 0 }
    }

    /// Whether its first `to` bytes can be used. (Called by the allocator: nothing in here takes
    /// memory from it.)
    #[inline]
    pub fn reach(&mut self, to: usize) -> bool {
        to <= self.mapped || self.more(to)
    }

    #[cold]
    fn more(&mut self, to: usize) -> bool {
        let more = to.next_multiple_of(STEP) - self.mapped;
        if !on() || self.mapped + more > self.len {
            return false;
        }
        if ROOM.fetch_add(more, Ordering::Relaxed) + more > MOST {
            ROOM.fetch_sub(more, Ordering::Relaxed);
            return false;
        }
        let file = FILE.load(Ordering::Acquire);
        // SAFETY: room in a file of ours, and a mapping in place of addresses that are ours and that
        // nobody has used.
        let done = unsafe { libc::fallocate(file, 0, (self.at + self.mapped) as _, more as _) == 0 && self.map(self.mapped, more, libc::MAP_SHARED) };
        if done {
            self.mapped += more;
        }
        done
    }

    /// # Safety
    /// What the file says there is what the memory says, or nobody uses it.
    unsafe fn map(&self, from: usize, len: usize, how: libc::c_int) -> bool {
        let (to, file) = (self.start + from, FILE.load(Ordering::Acquire));
        unsafe { libc::mmap(to as *mut _, len, libc::PROT_READ | libc::PROT_WRITE, how | libc::MAP_FIXED, file, (self.at + from) as _) != libc::MAP_FAILED }
    }

    /// All that is written from now on is written to a copy of one's own.
    pub fn settle(&mut self) {
        let more = self.mapped - self.settled;
        // SAFETY: it is mapped from there, and whoever writes meanwhile does so before or after: the
        // system changes the mapping in one go. (Should it say no, all stays as it is, and the file goes
        // on to be written to.)
        if more > 0 && unsafe { self.map(self.settled, more, libc::MAP_PRIVATE | libc::MAP_NORESERVE) } {
            self.cut(self.settled, more);
            self.settled = self.mapped;
        }
    }

    /// When a page of a file is looked at, the system maps those around it as well, sixteen in all,
    /// if it has them. That is right for a program's code. Here one page in twenty is in use, and
    /// they lie anywhere, so most would be back within a minute. It does not go beyond the mapping,
    /// though: so there are many small ones. (They have to differ in something, or they are taken
    /// for one: every other is left out should the system ever write down the server's memory.)
    fn cut(&self, from: usize, len: usize) {
        let pieces = len / GRAIN;
        if CUTS.fetch_add(pieces, Ordering::Relaxed) + pieces > MOST_CUTS {
            CUTS.fetch_sub(pieces, Ordering::Relaxed);
            return;
        }
        for i in (0..pieces).step_by(2) {
            // SAFETY: it changes nothing about what is there. (If it is not to be, that is fine.)
            unsafe { libc::madvise((self.start + from + i * GRAIN) as *mut _, GRAIN, libc::MADV_DONTDUMP) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    /// Threads write all the while the mapping changes, over and over: nothing is lost. (The other
    /// tests of the server run beside it, with what they make in the file. `FLINT_LASTING=200` goes on
    /// for so many seconds, until the file is as long as it gets.)
    #[test]
    fn nobody_notices() {
        const WORDS: usize = 64 * 512;
        let secs = std::env::var("FLINT_LASTING").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        let (from, mut round) = (std::time::Instant::now(), 0);
        while round < 30 || from.elapsed().as_secs() < secs {
            round += 1;
            begin();
            if FILE.load(Ordering::Relaxed) < 0 {
                return eprintln!("the folder for temporary files promises no room: nothing to test");
            }
            if secs > 0 {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            // (From the shelf, by pieces.)
            let words: Vec<Vec<AtomicU64>> = (0..64).map(|_| (0..WORDS / 64).map(|_| AtomicU64::new(7)).collect()).collect();
            let over = AtomicBool::new(false);
            std::thread::scope(|s| {
                let writers: Vec<_> = (0..4)
                    .map(|me| {
                        let (words, over) = (&words, &over);
                        s.spawn(move || {
                            let mut n = 0u64;
                            while !over.load(Ordering::Relaxed) {
                                n += 1;
                                for i in (me..WORDS).step_by(4 * 37) {
                                    let w = &words[i / (WORDS / 64)][i % (WORDS / 64)];
                                    let was = w.swap(n, Ordering::Relaxed);
                                    assert!(was == n - 1 || n == 1 && was == 7, "round {round}: {was} before {n}");
                                }
                            }
                            n
                        })
                    })
                    .collect();
                std::thread::sleep(std::time::Duration::from_millis(3));
                settle();
                std::thread::sleep(std::time::Duration::from_millis(3));
                over.store(true, Ordering::Relaxed);
                for (me, w) in writers.into_iter().enumerate() {
                    // (One that never came to it left all as it was.)
                    let n = Some(w.join().unwrap()).filter(|n| *n > 0).unwrap_or(7);
                    for i in (me..WORDS).step_by(4 * 37) {
                        assert_eq!(words[i / (WORDS / 64)][i % (WORDS / 64)].load(Ordering::Relaxed), n, "round {round}, word {i}");
                    }
                }
            });
        }
        assert!(ROOM.load(Ordering::Relaxed) > 0);
    }
}
