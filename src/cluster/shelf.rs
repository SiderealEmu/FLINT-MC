//! What a helper has saved, until it is whole.
//!
//! About once a second a helper hands over everything as it is between two ticks (`sim/moments.rs`). Until all of
//! that is here, and with it whatever was saved on the way, nothing of it goes to the world's disk: when a helper
//! is lost, its land, its players and all they carry go back to one and the same moment.

use super::owners::Tile;
use crate::replay::codec::Bytes;
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// What belongs to one moment.
#[derive(Default)]
pub struct Batch {
    /// By the folder, as in `RegionStore::write_raw`.
    pub chunks: BTreeMap<String, BTreeMap<(i32, i32), (u8, Bytes)>>,
    pub files: BTreeMap<String, Bytes>,
    /// Land that its helper has no use for any more.
    pub back: BTreeSet<Tile>,
}

#[derive(Default)]
struct Inner {
    now: Batch,
    /// What came after the moment that is being handed over.
    next: Option<Batch>,
    gone: bool,
}

#[derive(Default)]
pub struct Shelf {
    inner: Mutex<Inner>,
    /// Something has gone to the disk, or the helper is gone.
    less: Condvar,
}

impl Inner {
    fn of(&mut self, late: bool) -> &mut Batch {
        match &mut self.next {
            Some(n) if late => n,
            _ => &mut self.now,
        }
    }

    fn last(&mut self) -> &mut Batch {
        self.of(true)
    }

    fn newest<T>(&self, f: impl Fn(&Batch) -> Option<T>) -> Option<T> {
        self.next.as_ref().and_then(&f).or_else(|| f(&self.now))
    }
}

impl Shelf {
    /// A moment is about to come. What is `late` from now on is newer than that.
    pub fn begins(&self) {
        self.inner.lock().next.get_or_insert_default();
    }

    pub fn put_chunk(&self, late: bool, folder: String, at: (i32, i32), is: (u8, Bytes)) {
        self.inner.lock().of(late).chunks.entry(folder).or_default().insert(at, is);
    }

    pub fn put_file(&self, late: bool, path: String, is: Bytes) {
        self.inner.lock().of(late).files.insert(path, is);
    }

    /// This land is free as soon as what was saved of it is on the disk.
    pub fn back(&self, tiles: Vec<Tile>) {
        self.inner.lock().last().back.extend(tiles);
    }

    /// It is needed after all.
    pub fn wanted(&self, tiles: &[Tile]) {
        let mut i = self.inner.lock();
        for t in tiles {
            i.now.back.remove(t);
            i.next.iter_mut().for_each(|n| _ = n.back.remove(t));
        }
    }

    pub fn chunk(&self, folder: &str, at: (i32, i32)) -> Option<(u8, Bytes)> {
        self.inner.lock().newest(|b| b.chunks.get(folder)?.get(&at).cloned())
    }

    pub fn file(&self, path: &str) -> Option<Bytes> {
        self.inner.lock().newest(|b| b.files.get(path).cloned())
    }

    /// The moment is all here: `f` puts it on the disk. Nobody reads anything of it until that is done.
    pub fn whole(&self, f: impl FnOnce(Batch)) {
        let mut i = self.inner.lock();
        let next = i.next.take().unwrap_or_default();
        f(std::mem::replace(&mut i.now, next));
        self.less.notify_all();
    }

    /// The helper is gone, and what is not whole with it.
    pub fn lost(&self) {
        *self.inner.lock() = Inner { gone: true, ..Inner::default() };
        self.less.notify_all();
    }

    /// Waits until this file is not here any more. `ask` has the helper hurry. False: it took too long.
    pub fn without(&self, path: &str, until: Instant, ask: impl Fn()) -> bool {
        let mut i = self.inner.lock();
        while !i.gone && i.newest(|b| b.files.contains_key(path).then_some(())).is_some() {
            ask();
            if self.less.wait_until(&mut i, until).timed_out() {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_moments_get_to_the_disk() {
        let s = Shelf::default();
        let disk = Mutex::new(BTreeMap::new());
        let whole = || s.whole(|b| b.chunks.into_iter().for_each(|(f, all)| all.into_iter().for_each(|(at, is)| _ = disk.lock().insert((f.clone(), at), is.1.0))));
        let put = |late, at, n: u8| s.put_chunk(late, "region".into(), (at, 0), (2, Bytes(vec![n])));
        let has = |at| disk.lock().get(&("region".to_string(), (at, 0))).map(|v| v[0]);
        let seen = |at| s.chunk("region", (at, 0)).map(|c| c.1.0[0]);
        put(false, 1, 1);
        s.begins();
        // What comes after the moment stays here, also when it is heard of before what belongs to it.
        put(true, 2, 9);
        put(false, 2, 2);
        put(true, 1, 8);
        assert_eq!((seen(1), seen(2), has(1)), (Some(8), Some(9), None), "the helper itself finds the newest");
        whole();
        assert_eq!((has(1), has(2), seen(1), seen(2)), (Some(1), Some(2), Some(8), Some(9)));
        // Between two moments there is no difference.
        put(true, 3, 3);
        put(false, 4, 4);
        whole();
        assert_eq!((has(1), has(2), has(3), has(4), seen(3)), (Some(8), Some(9), Some(3), Some(4), None));
        // What was not whole is gone with its helper.
        s.begins();
        put(false, 1, 7);
        s.lost();
        assert_eq!((has(1), seen(1)), (Some(8), None));
    }

    #[test]
    fn land_is_free_once_it_is_on_the_disk() {
        let s = Shelf::default();
        let t = |x| Tile { dim: 0, x, z: 0 };
        let whole = || {
            let mut back = Vec::new();
            s.whole(|b| back.extend(b.back));
            back
        };
        s.back(vec![t(1)]);
        s.begins();
        s.back(vec![t(2), t(3)]);
        s.wanted(&[t(3)]);
        assert_eq!(whole(), [t(1)], "the other was given back after the moment");
        assert_eq!(whole(), [t(2)]);
    }

    #[test]
    fn who_needs_a_file_waits_for_it() {
        let s = std::sync::Arc::new(Shelf::default());
        let soon = || Instant::now() + std::time::Duration::from_secs(20);
        assert!(s.without("a", soon(), || panic!("it is not here")));
        s.put_file(false, "a".into(), Bytes(vec![1]));
        assert!(!s.without("a", Instant::now(), || {}), "nobody hurries");
        let asked = || {
            let s = s.clone();
            std::thread::spawn(move || s.whole(|b| assert_eq!(b.files.len(), 1)));
        };
        assert!(s.without("a", soon(), asked));
    }
}
