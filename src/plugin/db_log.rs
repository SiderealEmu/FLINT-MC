//! What plugins write in their databases goes to a log beside the file first, and from there
//! into the file (a "checkpoint"). That flushes both to the disk, which takes seconds where the
//! disk is slow or busy, so a thread does it: the game goes on, and may write meanwhile.
//!
//! What the game still waits for is one flush of a few bytes when the log starts from its
//! beginning again, once in so many megabytes.

use parking_lot::{Condvar, Mutex};
use rusqlite::hooks::Wal;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A log of so many pages (4 KB each) goes into the file.
const FULL: i32 = 1000;
/// The disk does not keep up with this one: the game does it after all, before the log takes
/// all the room there is.
const TOO_LONG: i32 = 32 * FULL;
/// What was written meanwhile follows at once, so often. A log starts from its beginning only
/// when all of it is in the file.
const TRIES: u32 = 4;

#[derive(Default)]
struct Asked {
    files: BTreeSet<PathBuf>,
    /// One is being worked on.
    busy: bool,
    thread: bool,
}

static ASKED: Mutex<Asked> = Mutex::new(Asked { files: BTreeSet::new(), busy: false, thread: false });
static CHANGED: Condvar = Condvar::new();

/// To be told of each commit in the database `file`: how long its log is.
pub fn watch(file: PathBuf) -> impl FnMut(&mut Wal, i32) -> rusqlite::Result<()> + Send + 'static {
    let (mut last, mut next) = (0, FULL);
    move |log, pages| {
        if pages < last {
            next = FULL;
        }
        last = pages;
        let full = pages >= next;
        if full {
            next = pages + FULL;
        }
        if pages >= TOO_LONG || full && !ask(&file) {
            // (When the thread is at it, that is no mistake of the plugin's statement.)
            let _ = log.checkpoint();
        }
        Ok(())
    }
}

/// Have the thread see to this database soon. False: there is no thread.
pub fn ask(file: &Path) -> bool {
    let mut a = ASKED.lock();
    if !a.thread {
        a.thread = std::thread::Builder::new().name("databases".into()).spawn(work).is_ok();
    }
    if a.thread {
        a.files.insert(file.to_path_buf());
        CHANGED.notify_all();
    }
    a.thread
}

/// Wait until the thread has done all it was asked for.
pub fn settle() {
    let mut a = ASKED.lock();
    while a.thread && (a.busy || !a.files.is_empty()) {
        CHANGED.wait(&mut a);
    }
}

fn work() {
    loop {
        let next = {
            let mut a = ASKED.lock();
            let file = a.files.pop_first();
            a.busy = file.is_some();
            CHANGED.notify_all();
            file
        };
        if let Some(file) = next {
            whole_file(&file);
            continue;
        }
        crate::memory::rest();
        let mut a = ASKED.lock();
        while a.files.is_empty() {
            CHANGED.wait(&mut a);
        }
    }
}

/// Put what is in the log into the file. Where nobody else has it open, the log goes.
pub fn whole_file(file: &Path) {
    if let Err(e) = put_in(file) {
        // (It is asked for again when more is written, and what is in the log is not lost.)
        log::debug!("the database {}: {e}", file.display());
    }
}

fn put_in(file: &Path) -> rusqlite::Result<()> {
    // (Its folder may be gone with the plugin: none is made anew.)
    let conn = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    for _ in 0..TRIES {
        // Whether another one is at it, how many pages the log has, and how many are in the file.
        let (busy, all, done) =
            conn.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| Ok((r.get::<_, i32>(0)?, r.get::<_, i32>(1)?, r.get::<_, i32>(2)?)))?;
        if busy != 0 || done >= all {
            break;
        }
    }
    Ok(())
}
