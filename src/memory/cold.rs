//! What the server keeps and hardly looks at, on the disk in place of in memory.
//!
//! A resource pack is asked for when a player joins who has not got it yet, a data pack's file
//! when somebody types `/reload`, a structure's when one is built. Plugins bring hundreds of
//! megabytes of such things to some servers, and they lay in memory all day for it.
//!
//! [`Cold`] puts them into one file of the server's own, in its cache folder. The file has no
//! name (or is deleted by the system when the server ends, on Windows), so nothing is left of it
//! after a crash either. What is read of it comes from the system's own copy of the file's pages
//! as long as there is memory to spare for that, so it is seldom the disk that is waited for.
//!
//! Small things stay where they are. So does everything as long as there is no such file: before
//! [`lie_in`], and where the folder cannot be written to or the disk is full.

use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// What is smaller is not worth a place in the file.
const SMALL: usize = 512;

/// So much of the disk is left to others,
const SPARE: u64 = 1 << 30;
/// and how much is left is asked for whenever the file grows into another stretch of so many bytes.
const STRETCH: u64 = 1 << 20;

/// Bytes that are rarely asked for. A copy is the same ones.
#[derive(Clone)]
pub struct Cold(Arc<Lies>);

enum Lies {
    Here(Box<[u8]>),
    There(Place),
}

/// A stretch of the file, which is free again when this is dropped.
struct Place {
    store: &'static Store,
    at: u64,
    len: usize,
}

struct Store {
    file: File,
    /// Where it is.
    folder: PathBuf,
    room: Mutex<Room>,
}

/// Which parts of the file are in use.
#[derive(Default)]
struct Room {
    end: u64,
    /// What is free before the end: where, and how much. No two of them touch.
    free: BTreeMap<u64, u64>,
    /// The same: how much, and where.
    by_len: BTreeSet<(u64, u64)>,
}

impl Room {
    fn take(&mut self, len: u64) -> u64 {
        // The smallest that is large enough.
        let Some(&(n, at)) = self.by_len.range((len, 0)..).next() else {
            let at = self.end;
            self.end += len;
            return at;
        };
        self.fill(at, n);
        if n > len {
            self.clear(at + len, n - len);
        }
        at
    }

    fn clear(&mut self, at: u64, len: u64) {
        self.free.insert(at, len);
        self.by_len.insert((len, at));
    }

    fn fill(&mut self, at: u64, len: u64) {
        self.free.remove(&at);
        self.by_len.remove(&(len, at));
    }

    /// Whether the file can be shorter now.
    fn give(&mut self, mut at: u64, mut len: u64) -> bool {
        if let Some(&n) = self.free.get(&(at + len)) {
            self.fill(at + len, n);
            len += n;
        }
        if let Some((&before, &n)) = self.free.range(..at).next_back().filter(|(b, n)| **b + **n == at) {
            self.fill(before, n);
            (at, len) = (before, len + n);
        }
        let last = at + len == self.end;
        if last {
            self.end = at;
        } else {
            self.clear(at, len);
        }
        last
    }
}

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// From now on they lie in a file in this folder. (It is made when there is something to put
/// into it.)
pub fn lie_in(folder: &Path) {
    let _ = FOLDER.set(folder.to_path_buf());
}

fn store() -> Option<&'static Store> {
    static STORE: OnceLock<Option<Store>> = OnceLock::new();
    let folder = folder()?;
    let open = || Store::open(folder).inspect_err(|e| log::debug!("what is rarely needed stays in memory: no file for it in {}: {e}", folder.display())).ok();
    STORE.get_or_init(open).as_ref()
}

/// A new file in that folder, of which nothing is left when the server ends.
fn made_in(folder: &Path) -> io::Result<File> {
    std::fs::create_dir_all(folder)?;
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = folder.join(format!("rarely-used-{}-{n}.tmp", std::process::id()));
    let mut how = File::options();
    how.read(true).write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        how.custom_flags(DELETE_ON_CLOSE);
    }
    let file = how.open(&path)?;
    #[cfg(not(windows))]
    std::fs::remove_file(&path)?;
    Ok(file)
}

/// The folder for such files, once there is one.
fn folder() -> Option<&'static Path> {
    // (The tests use it as a server does.)
    #[cfg(test)]
    lie_in(&std::env::temp_dir().join("flint-cold"));
    FOLDER.get().map(PathBuf::as_path)
}

/// Another file of that kind.
#[cfg(target_os = "linux")]
pub(super) fn nameless() -> io::Result<File> {
    made_in(folder().ok_or(io::ErrorKind::NotFound)?)
}

impl Store {
    fn open(folder: &Path) -> io::Result<Store> {
        Ok(Store { file: made_in(folder)?, folder: folder.to_path_buf(), room: Mutex::default() })
    }

    /// Err: it does not fit on the disk, or whatever else is wrong with it.
    fn put(&'static self, bytes: &[u8]) -> io::Result<Place> {
        let len = bytes.len() as u64;
        let (at, grew) = {
            let mut room = self.room.lock();
            let was = room.end;
            (room.take(len), was.div_ceil(STRETCH) < room.end.div_ceil(STRETCH))
        };
        let place = Place { store: self, at, len: bytes.len() };
        // Worlds are saved on the same disk, as a rule: it is not for this file to fill it.
        if grew && !crate::world::disk::has(&self.folder, SPARE) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        write_at(&self.file, bytes, place.at)?;
        Ok(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut room = self.store.room.lock();
        if room.give(self.at, self.len as u64) {
            // (Under the lock, so nobody has written there meanwhile.)
            let _ = self.store.file.set_len(room.end);
        }
    }
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, at)
}

#[cfg(unix)]
fn read_at(file: &File, bytes: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, at)
}

#[cfg(windows)]
fn write_at(file: &File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(file, bytes, at)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        (bytes, at) = (&bytes[n..], at + n as u64);
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(file: &File, mut bytes: &mut [u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(file, bytes, at)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        (bytes, at) = (&mut bytes[n..], at + n as u64);
    }
    Ok(())
}

impl Cold {
    pub fn new(bytes: Vec<u8>) -> Cold {
        Cold::kept(bytes, store)
    }

    fn kept(bytes: Vec<u8>, store: impl FnOnce() -> Option<&'static Store>) -> Cold {
        let there = (bytes.len() >= SMALL).then(store).flatten().and_then(|s| {
            let put = s.put(&bytes);
            put.inspect_err(|e| log::debug!("{} bytes that are rarely needed stay in memory: {e}", bytes.len())).ok()
        });
        Cold(Arc::new(there.map_or_else(|| Lies::Here(bytes.into_boxed_slice()), Lies::There)))
    }

    /// Whether they take next to no memory: they are on the disk, or too few for it. (Others are still in
    /// memory if the disk had no room.)
    pub fn is_light(&self) -> bool {
        match &*self.0 {
            Lies::Here(b) => b.len() < SMALL,
            Lies::There(_) => true,
        }
    }

    pub fn len(&self) -> usize {
        match &*self.0 {
            Lies::Here(b) => b.len(),
            Lies::There(p) => p.len,
        }
    }

    pub fn read(&self) -> io::Result<Vec<u8>> {
        self.part(0, self.len())
    }

    /// The same for what the server cannot do without. A disk that does not answer now may a
    /// moment later; one that is gone has the world on it, too.
    pub fn surely(&self) -> Vec<u8> {
        for wait in [1, 10, 100, 1000] {
            match self.read() {
                Ok(b) => return b,
                Err(e) => log::error!("reading what lies in the cache folder failed: {e}"),
            }
            std::thread::sleep(std::time::Duration::from_millis(wait));
        }
        self.read().expect("the disk with the cache folder can be read")
    }

    /// Up to `len` bytes from `from` on, fewer at the end.
    pub fn part(&self, from: usize, len: usize) -> io::Result<Vec<u8>> {
        let from = from.min(self.len());
        let to = from.saturating_add(len).min(self.len());
        match &*self.0 {
            Lies::Here(b) => Ok(b[from..to].to_vec()),
            Lies::There(p) => {
                let mut out = vec![0; to - from];
                read_at(&p.store.file, &mut out, p.at + from as u64)?;
                Ok(out)
            }
        }
    }
}

impl From<Vec<u8>> for Cold {
    fn from(bytes: Vec<u8>) -> Cold {
        Cold::new(bytes)
    }
}

/// The same bytes. (What cannot be read is like nothing else.)
impl PartialEq for Cold {
    fn eq(&self, other: &Cold) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.len() == other.len() && matches!((self.read(), other.read()), (Ok(a), Ok(b)) if a == b)
    }
}

impl fmt::Debug for Cold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.read() {
            Ok(b) => write!(f, "{:?}", String::from_utf8_lossy(&b)),
            Err(e) => write!(f, "{} bytes ({e})", self.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_store() -> &'static Store {
        Box::leak(Box::new(Store::open(&std::env::temp_dir().join("flint-cold")).unwrap()))
    }

    /// Where it ends, how many free stretches there are, and how long the file is.
    fn room(s: &Store) -> (u64, usize, u64) {
        let room = s.room.lock();
        (room.end, room.free.len(), s.file.metadata().unwrap().len())
    }

    fn some(seed: usize, len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 + seed * 7 + i / 251) as u8).collect()
    }

    /// What goes in comes out, in one or in parts, and the room of what is gone is used again.
    #[test]
    fn it_gives_back_what_it_was_given() {
        let s = own_store();
        let small = Cold::kept(some(1, SMALL - 1), || Some(s));
        assert!(matches!(*small.0, Lies::Here(_)) && small.read().unwrap() == some(1, SMALL - 1));
        let mut all: Vec<(usize, usize, Cold)> = (0..200).map(|i| (i, SMALL + i * 37, Cold::kept(some(i, SMALL + i * 37), || Some(s)))).collect();
        let (full, ..) = room(s);
        assert_eq!(full, all.iter().map(|a| a.1 as u64).sum::<u64>());
        for round in 0..20 {
            all.retain(|(i, ..)| (i * 7 + round) % 3 > 0);
            for i in 0..200 {
                if !all.iter().any(|a| a.0 == i) {
                    all.push((i, SMALL + i * 37, Cold::kept(some(i, SMALL + i * 37), || Some(s))));
                }
            }
            for (i, len, c) in &all {
                assert!(matches!(*c.0, Lies::There(_)));
                assert_eq!(c.len(), *len);
                assert_eq!(c.read().unwrap(), some(*i, *len));
                assert_eq!(c.part(100, 50).unwrap(), some(*i, *len)[100..150]);
                assert_eq!(c.part(len - 5, 50).unwrap(), some(*i, *len)[len - 5..]);
                assert_eq!(c.part(len + 5, 50).unwrap(), [0u8; 0]);
            }
        }
        let (end, _, file) = room(s);
        assert!(end < full * 3 / 2 && file == end, "{end} of {full}");
        let (a, b) = (all[3].2.clone(), Cold::kept(some(all[3].0, all[3].1), || None));
        assert!(a == b && a != all[4].2);
        drop(all);
        assert_eq!(a.read().unwrap(), b.read().unwrap(), "a copy keeps it");
        drop(a);
        assert_eq!(room(s), (0, 0, 0));
    }

    #[test]
    fn many_threads_use_it() {
        let s = own_store();
        std::thread::scope(|scope| {
            for t in 0..8 {
                scope.spawn(move || {
                    let mut own: Vec<(usize, Cold)> = Vec::new();
                    for i in 0..2000 {
                        let seed = t * 10_000 + i;
                        own.push((seed, Cold::kept(some(seed, SMALL + seed % 4000), || Some(s))));
                        if own.len() > 20 {
                            let (seed, c) = own.swap_remove(i % 20);
                            assert!(c.read().unwrap() == some(seed, SMALL + seed % 4000));
                        }
                    }
                });
            }
        });
        assert_eq!(room(s), (0, 0, 0));
    }

    /// Without a file, or with one that takes nothing, all stays in memory.
    #[test]
    fn it_does_without_a_file() {
        let file = std::env::temp_dir().join(format!("flint-no-folder-{}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        assert!(Store::open(&file.join("below")).is_err());
        let _ = std::fs::remove_file(&file);
        assert_eq!(Cold::kept(some(2, 5000), || None).read().unwrap(), some(2, 5000));
        #[cfg(target_os = "linux")]
        {
            let full: &'static Store = Box::leak(Box::new(Store { file: File::options().read(true).write(true).open("/dev/full").unwrap(), folder: std::env::temp_dir(), room: Mutex::default() }));
            let c = Cold::kept(some(3, 5000), || Some(full));
            assert!(matches!(*c.0, Lies::Here(_)) && c.read().unwrap() == some(3, 5000));
            assert_eq!(full.room.lock().end, 0);
        }
    }
}
