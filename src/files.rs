//! Small files (players, scores, the time of day, lists of operators...), written so that a
//! server that is killed, or a machine that loses its power, leaves the old file or the new one,
//! and never half of either: the new one is made beside the old, and takes its place once it is
//! on the disk.
//!
//! Waiting for the disk takes many milliseconds on some, so the running game does not do it:
//! `write` leaves the file to a thread, and `read` knows what still waits. `settle` waits until
//! nothing does. What takes long to put together or to pack (all scores, a data pack's storages)
//! is made by that thread as well: `write_made`.

use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What is added to a file's name while it is being written.
pub const PASSING: &str = ".part";
/// What is added to the name of the file that was there before, while the new one may not be on
/// the disk yet. Not every file system waits for that by itself: when the power fails then, some
/// leave the new one empty, and `read` takes this one.
pub const BEFORE: &str = ".before";

/// `path` with something added to its name.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut p = path.as_os_str().to_os_string();
    p.push(end);
    PathBuf::from(p)
}

/// Whether nothing of a file has reached the disk. (Some file systems leave zeros. No small file
/// begins with one.)
fn blank(bytes: &[u8]) -> bool {
    bytes.first().is_none_or(|b| *b == 0)
}

/// What a file is to hold.
#[derive(Clone)]
enum What {
    Bytes(Arc<Vec<u8>>),
    /// Made when it is needed.
    Made(Arc<dyn Fn() -> Vec<u8> + Send + Sync>),
}

impl What {
    fn bytes(&self) -> Arc<Vec<u8>> {
        match self {
            What::Bytes(b) => b.clone(),
            What::Made(make) => Arc::new(make()),
        }
    }

    fn same(&self, other: &What) -> bool {
        match (self, other) {
            (What::Bytes(a), What::Bytes(b)) => Arc::ptr_eq(a, b),
            (What::Made(a), What::Made(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Default)]
struct Waiting {
    /// What is to be written, by the file's path.
    files: BTreeMap<PathBuf, What>,
    /// The one that is taking the place of another right now.
    under_way: Option<(PathBuf, What)>,
    /// What could not be written (the disk is full), for another try with the next one.
    failed: BTreeMap<PathBuf, What>,
    /// Whose trouble the log knows of.
    told: BTreeSet<PathBuf>,
    /// In their place already, but maybe not on the disk.
    loose: BTreeSet<PathBuf>,
    thread: bool,
}

impl Waiting {
    fn forget(&mut self, path: &Path) {
        self.files.remove(path);
        self.failed.remove(path);
    }

    fn try_again(&mut self) {
        let failed = std::mem::take(&mut self.failed);
        failed.into_iter().for_each(|(p, b)| _ = self.files.entry(p).or_insert(b));
    }
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting { files: BTreeMap::new(), under_way: None, failed: BTreeMap::new(), told: BTreeSet::new(), loose: BTreeSet::new(), thread: false });
static MORE: Condvar = Condvar::new();
/// Held by whoever writes a file. (Taken before `WAITING`, never after.)
static WRITING: Mutex<()> = Mutex::new(());
/// Whether `write` leaves files to the thread.
static LATER: AtomicBool = AtomicBool::new(false);

/// How many are in a `Hurry`.
static HURRY: AtomicUsize = AtomicUsize::new(0);

/// While one of these is there, `replace` and its like wait for no disk either (the game
/// stands still for players): the thread sees to it afterwards.
pub struct Hurry(());

pub fn hurry() -> Hurry {
    HURRY.fetch_add(1, Ordering::AcqRel);
    Hurry(())
}

impl Drop for Hurry {
    fn drop(&mut self) {
        HURRY.fetch_sub(1, Ordering::AcqRel);
    }
}

/// From now on `write` waits for no disk.
pub fn write_later() {
    LATER.store(true, Ordering::Release);
}

/// `bytes` in a file, in place of what was there. `sync`: on the disk, too.
pub fn put(path: &Path, bytes: &[u8], sync: bool) -> io::Result<()> {
    put_keeping(path, bytes, sync, None)
}

fn put_keeping(path: &Path, bytes: &[u8], sync: bool, old: Option<&Path>) -> io::Result<()> {
    if let Some((d, there)) = crate::cluster::depot::of_file(path) {
        return d.put_file(&there, bytes);
    }
    if let Some((t, there)) = crate::cluster::depot::twin_of_file(path) {
        t.put(there, bytes);
    }
    put_here(path, bytes, sync, old)
}

/// The same, and the machine that stands in for this one hears of it in some other way.
pub fn put_here(path: &Path, bytes: &[u8], sync: bool, old: Option<&Path>) -> io::Result<()> {
    // (The file a link leads to, not the link.)
    let real = if path.is_symlink() { std::fs::canonicalize(path)? } else { path.to_path_buf() };
    let (tmp, before) = (beside(&real, PASSING), beside(&real, BEFORE));
    let made = std::fs::File::create(&tmp).and_then(|mut f| {
        if let Ok(old) = std::fs::metadata(&real) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let _ = std::os::unix::fs::fchown(&f, Some(old.uid()), Some(old.gid()));
            }
            let _ = f.set_permissions(old.permissions());
        }
        f.write_all(bytes)?;
        if sync { f.sync_all() } else { Ok(()) }
    });
    if made.is_ok() && !sync {
        // (One that is there already is on the disk for sure, the file itself may not be.)
        let _ = std::fs::hard_link(&real, &before);
    }
    if let (Ok(()), Some(old)) = (&made, old) {
        let _ = std::fs::rename(&real, old);
    }
    if let Err(e) = made.and_then(|()| std::fs::rename(&tmp, &real)) {
        let _ = std::fs::remove_file(&tmp);
        // (A file by itself in a container can be written, but not replaced.)
        return if e.kind() == io::ErrorKind::ResourceBusy { std::fs::write(&real, bytes) } else { Err(e) };
    }
    if sync {
        sync_folder(&real);
        let _ = std::fs::remove_file(before);
    }
    Ok(())
}

/// That a file has another name now is on the disk as well.
#[cfg(unix)]
fn sync_folder(of: &Path) {
    if let Some(dir) = of.parent() {
        let _ = std::fs::File::open(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }).and_then(|d| d.sync_all());
    }
}

/// (Windows writes names down by itself.)
#[cfg(not(unix))]
fn sync_folder(_: &Path) {}

/// `put` right now, whatever waits for this file.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    crate::backup::gate::pass();
    let _one = WRITING.lock();
    WAITING.lock().forget(path);
    now(path, bytes, None)
}

/// The same, and what was there goes on as the file `old`. (For a moment there may be that one
/// only.)
pub fn replace_keeping(path: &Path, bytes: Vec<u8>, old: &Path) -> io::Result<()> {
    crate::backup::gate::pass();
    let _one = WRITING.lock();
    // (Whoever reads it meanwhile gets the new one, also in the moment when there is none.)
    let bytes = Arc::new(bytes);
    WAITING.lock().under_way = Some((path.to_path_buf(), What::Bytes(bytes.clone())));
    let done = now(path, &bytes, Some(old));
    WAITING.lock().under_way = None;
    done
}

fn now(path: &Path, bytes: &[u8], old: Option<&Path>) -> io::Result<()> {
    // (Tests make thousands of worlds, and nobody pulls their plug.)
    let sync = cfg!(not(test)) && HURRY.load(Ordering::Acquire) == 0;
    put_keeping(path, bytes, sync, old)?;
    if !sync && crate::cluster::depot::of_file(path).is_none() {
        firm_up(path);
    }
    Ok(())
}

/// A file that others write is to be on the disk soon.
pub fn firm_up(path: &Path) {
    let mut w = WAITING.lock();
    w.loose.insert(path.to_path_buf());
    start(&mut w);
    MORE.notify_all();
}

/// Have the thread run. False: it does not.
fn start(w: &mut Waiting) -> bool {
    if !w.thread && LATER.load(Ordering::Acquire) {
        w.thread = std::thread::Builder::new().name("files".into()).spawn(work).is_ok();
    }
    w.thread
}

/// Put `bytes` in a file, soon: in a running server a thread does it, and tells of what goes
/// wrong. Its folder has to be there.
pub fn write(path: &Path, bytes: Vec<u8>) -> io::Result<()> {
    write_what(path, What::Bytes(Arc::new(bytes)))
}

/// `write` what is still to be made, for example from a copy of what there is now: the thread
/// does that, too.
pub fn write_made(path: &Path, make: impl Fn() -> Vec<u8> + Send + Sync + 'static) -> io::Result<()> {
    write_what(path, What::Made(Arc::new(make)))
}

fn write_what(path: &Path, what: What) -> io::Result<()> {
    if !LATER.load(Ordering::Acquire) {
        return replace(path, &what.bytes());
    }
    let mut w = WAITING.lock();
    w.forget(path);
    w.try_again();
    w.files.insert(path.to_path_buf(), what);
    if !start(&mut w) {
        drop(w);
        settle(true);
        return Ok(());
    }
    MORE.notify_all();
    Ok(())
}

/// What is in a file, or will be.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let waits = {
        let w = WAITING.lock();
        let under_way = || w.under_way.as_ref().filter(|(p, _)| p == path).map(|(_, b)| b);
        w.files.get(path).or_else(|| w.failed.get(path)).or_else(under_way).cloned()
    };
    if let Some(what) = waits {
        return Ok(Arc::unwrap_or_clone(what.bytes()));
    }
    if let Some((d, there)) = crate::cluster::depot::of_file(path) {
        return d.file(&there);
    }
    crate::cluster::depot::settled(path);
    match std::fs::read(path) {
        Ok(b) if blank(&b) => match std::fs::read(beside(path, BEFORE)) {
            Ok(before) => {
                log::warn!("{} did not reach the disk before the power failed: the one before it is used", path.display());
                Ok(before)
            }
            Err(_) => Ok(b),
        },
        // (Another one may have begun to take its place since: then it is there afterwards.)
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let _one = WRITING.lock();
            std::fs::read(path)
        }
        r => r,
    }
}

/// `read`, as text.
pub fn read_text(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Write one of the files that wait. False: none does.
fn next(sync: bool) -> bool {
    let _one = WRITING.lock();
    let Some((path, what)) = WAITING.lock().files.first_key_value().map(|(p, b)| (p.clone(), b.clone())) else { return false };
    let bytes = what.bytes();
    let done = put(&path, &bytes, sync);
    let mut w = WAITING.lock();
    // (Unless there is a newer one by now. `read` found it here until it was in its place.)
    let last = w.files.get(&path).is_some_and(|b| b.same(&what));
    if last {
        w.files.remove(&path);
    }
    if done.is_ok() && w.told.remove(&path) {
        log::info!("{} is saved after all", path.display());
    }
    match done {
        Ok(()) if sync || crate::cluster::depot::of_file(&path).is_some() => {}
        Ok(()) => {
            w.loose.insert(path);
            MORE.notify_all();
        }
        // (A world that a plugin removed takes its folders along.)
        Err(_) if path.parent().is_some_and(|d| !d.exists()) => {}
        Err(e) => {
            if w.told.insert(path.clone()) {
                log::error!("could not save {}: {e} (Flint keeps trying)", path.display());
            }
            if last {
                w.failed.insert(path, What::Bytes(bytes));
            }
        }
    }
    true
}

/// Return once all files are in their places. Without `sync` they may reach the disk a little
/// later.
pub fn settle(sync: bool) {
    WAITING.lock().try_again();
    while next(sync) {}
    if sync {
        while firm() {}
    }
}

/// Have one of the `loose` files on the disk. False: none is left.
fn firm() -> bool {
    let _one = WRITING.lock();
    let Some(path) = WAITING.lock().loose.pop_first() else { return false };
    let there = std::fs::File::options().write(true).open(&path).and_then(|f| f.sync_all());
    sync_folder(&path);
    if there.is_ok() {
        let _ = std::fs::remove_file(beside(&path, BEFORE));
    }
    true
}

fn work() {
    loop {
        crate::backup::gate::pass();
        if next(true) || firm() {
            continue;
        }
        let mut w = WAITING.lock();
        if w.files.is_empty() && w.loose.is_empty() {
            crate::memory::rest();
            MORE.wait(&mut w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("flint-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.json");
        write(&file, b"one".to_vec()).unwrap();
        replace(&file, b"two").unwrap();
        assert_eq!(read_text(&file).unwrap(), "two");
        // What waits is read as if it were there, and comes to its place.
        for what in [What::Bytes(Arc::new(b"tree".to_vec())), What::Made(Arc::new(|| b"three".to_vec()))] {
            let bytes = what.bytes().to_vec();
            WAITING.lock().files.insert(file.clone(), what);
            assert_eq!((read(&file).unwrap(), std::fs::read(&file).unwrap()), (bytes, b"two".to_vec()));
        }
        settle(false);
        settle(true);
        assert_eq!(std::fs::read(&file).unwrap(), b"three");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        // The power fails before a new one is on the disk.
        put(&file, b"later", false).unwrap();
        put(&file, b"later still", false).unwrap();
        assert_eq!(read(&file).unwrap(), b"later still");
        for left in [&b""[..], &[0; 11]] {
            std::fs::write(&file, left).unwrap();
            assert_eq!(read(&file).unwrap(), b"three");
        }
        put(&file, b"three", true).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        assert!(replace(&dir.join("no folder/a"), b"x").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink(&file, dir.join("link")).unwrap();
            replace(&dir.join("link"), b"four").unwrap();
            assert!(dir.join("link").is_symlink());
            assert_eq!(std::fs::read(&file).unwrap(), b"four");
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
