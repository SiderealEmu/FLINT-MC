//! Memory of which most is hardly looked at, and nobody knows which: it can go to the disk
//! while it is in use.
//!
//! What a plugin needed once (to tell what it brings, to read its files) stays in its memory
//! for good, since WebAssembly has no way to give memory back. The system would put such pages
//! on the disk if it had to and had a place for them, but few servers have one. So a
//! [`Stretch`] has a file of its own, without a name. A part of the memory is written to it, and
//! the file is mapped where the memory was: it says the same as before, but nobody keeps it.
//! What is looked at comes back by itself, from the system's own copy of the file or the disk,
//! and what is written to is the server's own memory again, as it is with the code of a program.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;

/// Room for up to so much memory in one piece. The first part of it can be used, the rest is
/// only an address range nobody else gets.
pub struct Stretch {
    base: *mut u8,
    /// How much can be used.
    len: usize,
    /// How much can become usable.
    room: usize,
    /// The whole range, with what must never become usable at its end.
    whole: usize,
    /// Where something else than zeros was mapped at first, which a page nobody has touched
    /// still says.
    image: Range<usize>,
    /// The file, which has what the first `filed` bytes said when they were put away.
    file: Option<File>,
    filed: usize,
    /// It is no use here: what the system or the disk said.
    never: bool,
}

// SAFETY: it owns the memory as a `Vec` does, and whoever looks into it by `base` says so.
unsafe impl Send for Stretch {}

fn page() -> usize {
    static PAGE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *PAGE.get_or_init(|| unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize)
}

/// What the system says of a page: it is in memory, it was put into the system's own place for
/// such things, it is still as the file has it.
const HERE: u64 = 1 << 63;
const AWAY: u64 = 1 << 62;
const FILES: u64 = 1 << 61;

impl Stretch {
    /// `len` bytes of zeros that can grow to `room`, with `guard` bytes behind them that
    /// nobody can use.
    pub fn new(len: usize, room: usize, guard: usize) -> io::Result<Stretch> {
        let (len, room) = (len.next_multiple_of(page()), room.max(len).next_multiple_of(page()));
        let whole = room.checked_add(guard.next_multiple_of(page())).filter(|w| *w > 0).ok_or(io::ErrorKind::OutOfMemory)?;
        let how = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
        // SAFETY: a new range of addresses.
        let base = unsafe { libc::mmap(std::ptr::null_mut(), whole, libc::PROT_NONE, how, -1, 0) };
        if base == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let mut s = Stretch { base: base.cast(), len: 0, room, whole, image: 0..0, file: None, filed: 0, never: false };
        s.grow(len)?;
        Ok(s)
    }

    pub fn base(&self) -> *mut u8 {
        self.base
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn room(&self) -> usize {
        self.room
    }

    pub fn grow(&mut self, len: usize) -> io::Result<()> {
        let to = len.next_multiple_of(page());
        if to > self.room {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        if to > self.len {
            // SAFETY: a part of the range that is its own.
            if unsafe { libc::mprotect(self.base.add(self.len).cast(), to - self.len, libc::PROT_READ | libc::PROT_WRITE) } != 0 {
                return Err(io::Error::last_os_error());
            }
            self.len = to;
        }
        Ok(())
    }

    /// Something was mapped here in place of zeros, before anybody wrote there.
    pub fn has_image(&mut self, at: Range<usize>) {
        self.image = at;
    }

    /// What the system says of the pages of a part.
    fn pages(&self, of: Range<usize>) -> io::Result<Vec<u64>> {
        let maps = File::open("/proc/self/pagemap")?;
        let mut said = vec![0u8; of.len() / page() * 8];
        maps.read_exact_at(&mut said, ((self.base as usize + of.start) / page() * 8) as u64)?;
        Ok(said.chunks_exact(8).map(|e| u64::from_ne_bytes(e.try_into().unwrap())).collect())
    }

    /// How many bytes of it are the server's own memory now.
    pub fn own(&self) -> io::Result<usize> {
        Ok(self.pages(0..self.len)?.iter().filter(|e| *e & (HERE | FILES) == HERE).count() * page())
    }

    /// Puts away up to `most` bytes from `from` on. Returns where to go on (None: that was all).
    ///
    /// # Safety
    /// Nobody writes to the memory meanwhile.
    pub unsafe fn put_away(&mut self, from: usize, most: usize) -> Option<usize> {
        let from = from.next_multiple_of(page());
        if self.never || from >= self.len {
            return None;
        }
        // (A part is either in the file already or not at all.)
        let end = if from < self.filed { self.filed } else { self.len };
        let part = from..end.min(from + most.next_multiple_of(page()).max(page()));
        // SAFETY: as the caller says.
        let done = unsafe { if from < self.filed { self.again(part.clone()) } else { self.first(self.filed..part.end) } };
        if let Err(e) = done {
            log::debug!("memory that is rarely needed stays: {e}");
            self.never = true;
            return None;
        }
        (part.end < self.len).then_some(part.end)
    }

    /// The bytes of some pages.
    fn bytes(&self, of: Range<usize>) -> &[u8] {
        debug_assert!(of.end <= self.len);
        // SAFETY: usable memory of its own; nobody writes there meanwhile (`put_away`).
        unsafe { std::slice::from_raw_parts(self.base.add(of.start), of.len()) }
    }

    /// Of a part that was put away before: what was written to since then.
    unsafe fn again(&mut self, part: Range<usize>) -> io::Result<()> {
        let file = self.file.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let mut at = part.start;
        for run in self.pages(part)?.chunk_by(|a, b| a & (HERE | FILES) == b & (HERE | FILES)) {
            let pages = at..at + run.len() * page();
            at = pages.end;
            if run[0] & (HERE | FILES) != HERE {
                continue;
            }
            write(file, self.bytes(pages.clone()), pages.start)?;
            // SAFETY: the file says the same now, and that is what is seen here from now on.
            unsafe { libc::madvise(self.base.add(pages.start).cast(), pages.len(), libc::MADV_DONTNEED) };
        }
        Ok(())
    }

    /// Of a part that is no file's yet.
    unsafe fn first(&mut self, part: Range<usize>) -> io::Result<()> {
        if self.file.is_none() {
            let file = super::cold::nameless()?;
            // (Some file systems cannot do it. Better to know before the memory has to make way.)
            file.set_len(page() as u64)?;
            // SAFETY: a new mapping, which goes at once.
            unsafe {
                let p = libc::mmap(std::ptr::null_mut(), page(), libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE, file.as_raw_fd(), 0);
                if p == libc::MAP_FAILED {
                    return Err(io::Error::last_os_error());
                }
                libc::munmap(p, page());
            }
            self.file = Some(file);
        }
        let file = self.file.as_ref().unwrap();
        // (What nobody writes there is zeros.)
        file.set_len(part.end as u64)?;
        // Untouched pages are zeros as well, except where the image is.
        let says: Vec<bool> = (part.clone().step_by(page()).zip(self.pages(part.clone())?))
            .map(|(at, e)| (e & (HERE | AWAY) != 0 || self.image.contains(&at)) && self.bytes(at..at + page()).iter().any(|b| *b != 0))
            .collect();
        let mut at = part.start;
        for run in says.chunk_by(|a, b| a == b) {
            let pages = at..at + run.len() * page();
            at = pages.end;
            if run[0] {
                write(file, self.bytes(pages.clone()), pages.start)?;
            }
        }
        // SAFETY: the file says what this part of its own memory says, which nobody else looks at.
        let there = unsafe { self.base.add(part.start) };
        let (rights, how) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_FIXED);
        if unsafe { libc::mmap(there.cast(), part.len(), rights, how, file.as_raw_fd(), part.start as libc::off_t) } == libc::MAP_FAILED {
            let e = io::Error::last_os_error();
            // What was there may be gone, but the file has it.
            // SAFETY: as above.
            unsafe {
                if libc::mmap(there.cast(), part.len(), rights, how | libc::MAP_ANONYMOUS, -1, 0) == libc::MAP_FAILED {
                    panic!("no memory: {}", io::Error::last_os_error());
                }
                file.read_exact_at(std::slice::from_raw_parts_mut(there, part.len()), part.start as u64).expect("what was just written can be read");
            }
            return Err(e);
        }
        self.filed = part.end;
        Ok(())
    }
}

/// Writes to the file, and only when there is room on the disk for all of it: a page that finds
/// none later is lost.
fn write(file: &File, bytes: &[u8], at: usize) -> io::Result<()> {
    // SAFETY: it only sees to the room of a file that is ours.
    if unsafe { libc::fallocate(file.as_raw_fd(), 0, at as libc::off_t, bytes.len() as libc::off_t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    file.write_all_at(bytes, at as u64)
}

impl Drop for Stretch {
    fn drop(&mut self) {
        // SAFETY: its own range, which nobody uses any more.
        unsafe { libc::munmap(self.base.cast(), self.whole) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever is written, wherever, and whenever some of it is put away: it says what a `Vec`
    /// says that is told the same.
    #[test]
    fn nobody_notices() {
        const SIZE: usize = 300;
        let mut rng = 1u64;
        let mut next = |n: usize| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 33) as usize % n
        };
        for round in 0..6 {
            let mut s = Stretch::new(100 * page(), SIZE * page(), 16 * page()).unwrap();
            let mut like = vec![0u8; 100 * page()];
            if round % 2 == 1 {
                // An image, as a plugin's first data is.
                let first: Vec<u8> = (0..20 * page()).map(|i| (i / 7) as u8).collect();
                let f = super::super::cold::nameless().unwrap();
                f.write_all_at(&first, 0).unwrap();
                let at = unsafe { libc::mmap(s.base.add(10 * page()).cast(), first.len(), libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_FIXED, f.as_raw_fd(), 0) };
                assert_ne!(at, libc::MAP_FAILED);
                s.has_image(10 * page()..30 * page());
                like[10 * page()..30 * page()].copy_from_slice(&first);
            }
            let mut from = Some(0);
            for step in 0..4000 {
                match next(20) {
                    0 if s.len() < SIZE * page() => {
                        s.grow(s.len() + (1 + next(5)) * page().min(SIZE * page() - s.len())).ok();
                        like.resize(s.len(), 0);
                    }
                    1..4 => from = unsafe { s.put_away(from.unwrap_or(0), next(30) * page()) },
                    4 => {
                        // Zeros over what was something.
                        let at = next(s.len() / page() - 3) * page();
                        unsafe { std::slice::from_raw_parts_mut(s.base.add(at), 3 * page()) }.fill(0);
                        like[at..at + 3 * page()].fill(0);
                    }
                    5 => {
                        let at = next(s.len());
                        assert_eq!(s.bytes(at..at + 1)[0], like[at]);
                    }
                    _ => {
                        let at = next(s.len() - 64);
                        let some = unsafe { std::slice::from_raw_parts_mut(s.base.add(at), 64) };
                        some.fill(step as u8 | 1);
                        like[at..at + 64].fill(step as u8 | 1);
                    }
                }
                assert!(!s.never);
            }
            assert!(s.bytes(0..s.len()) == &like[..], "round {round}");
            let mut from = Some(0);
            while let Some(at) = from {
                from = unsafe { s.put_away(at, 50 * page()) };
            }
            assert_eq!((s.own().unwrap(), s.filed), (0, s.len()));
            assert!(s.bytes(0..s.len()) == &like[..], "round {round}");
        }
    }

    /// Where the file takes nothing, all stays as it is.
    #[test]
    fn a_full_disk_changes_nothing() {
        let mut s = Stretch::new(20 * page(), 20 * page(), 0).unwrap();
        unsafe { std::slice::from_raw_parts_mut(s.base, s.len) }.fill(7);
        s.file = Some(File::options().read(true).write(true).open("/dev/full").unwrap());
        assert_eq!(unsafe { s.put_away(0, 10 * page()) }, None);
        assert!(s.never && s.filed == 0 && s.bytes(0..s.len).iter().all(|b| *b == 7));
        assert!(s.grow(21 * page()).is_err());
    }
}
