//! The game written down so exactly that it can be played again: the same world after every tick.
//!
//! The game is one thread that does one thing after another (`sim::run`): it handles a message, or
//! ticks. Each of these is a *turn*. What a turn comes to depends on the world as it was, on the
//! game's dice, and on what comes from outside: what players' clients say, land that was read or
//! made by other threads, mobs read from the disk, and the time. All of that is taken in at known
//! places, and written down there. Whoever plays it again hands the game the same at the same
//! places. Nothing else of what goes on beside the game (connections, the generator, saving) may
//! change the world while a journal is kept:
//!
//! - Chunks that are made or read elsewhere wait in a hall (`world::gate`). The game lets them in
//!   as its next turn begins. What it reads itself in the middle of a turn is written down as well;
//!   a chunk that was not there when it was asked for stays away for the rest of that turn.
//! - Chunks only go between two turns, too.
//! - The same holds for what entity files have (`mob::store`).
//! - The time is read once a turn (`instant`, `wall`).
//! - New UUIDs come from the dice.
//!
//! This is the first step of running one world on several machines: a second machine that has the
//! journal can go on where the first one stopped. Without a journal all this costs next to nothing.
//!
//! Not covered yet: plugins (their chance, their web requests), and backups made meanwhile.

mod book;

pub use book::{Entry, Head, Land, Log, Saved, What};

use crate::game::crew;
use crate::world::dim::Dim;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How many games in this process have a journal.
static KEPT: AtomicUsize = AtomicUsize::new(0);
/// Which ones, by the family of their threads.
static GAMES: RwLock<Vec<(u64, Arc<Journal>)>> = RwLock::new(Vec::new());

/// The journal of the game that this thread works for. None for all other threads, and without one.
#[inline]
pub fn here() -> Option<Arc<Journal>> {
    if KEPT.load(Ordering::Relaxed) == 0 { None } else { look_here() }
}

#[cold]
fn look_here() -> Option<Arc<Journal>> {
    let family = crew::family();
    GAMES.read().iter().find(|g| g.0 == family).map(|g| g.1.clone())
}

/// What the time is for the game: of this turn, if that is written down.
pub fn instant() -> Instant {
    here().map_or_else(Instant::now, |j| j.begun + Duration::from_nanos(j.now.load(Ordering::Relaxed)))
}

/// The time on the wall in this turn, if that is written down.
pub fn wall() -> Option<Duration> {
    here().map(|j| Duration::from_millis(j.wall.load(Ordering::Relaxed).max(0) as u64))
}

/// How long it is since 1970, for the game.
pub fn date() -> Duration {
    wall().unwrap_or_else(crate::wall::of_the_system)
}

/// Something the game does whose outcome depends on what goes on outside: whether somebody still
/// waits for an answer, say. Only for the game's own thread. It is done when the game is played
/// again, too, but then comes to what it did at first.
pub fn outside(does: impl FnOnce() -> bool) -> bool {
    let did = does();
    match here() {
        Some(j) if j.writes() => {
            j.put(&Entry::<()>::Outside(did.into()));
            did
        }
        Some(j) => j.given.lock().outside.pop_front().and_then(|v| v.as_bool()).unwrap_or(did),
        None => did,
    }
}

/// Something the game finds out from others (what the disk has, say), which may be something else
/// when it is played again: it is only looked up the first time. For the game's own thread.
pub fn told<T: serde::Serialize + serde::de::DeserializeOwned>(looks: impl FnOnce() -> T) -> T {
    match here() {
        Some(j) if j.writes() => {
            let t = looks();
            j.put(&Entry::<()>::Outside(serde_json::to_value(&t).unwrap_or_default()));
            t
        }
        Some(j) => {
            let v = j.given.lock().outside.pop_front();
            v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_else(looks)
        }
        None => looks(),
    }
}

/// What other threads ask of the game with a switch (`Control`), a bit each.
pub mod flag {
    pub const ABOUT_TO_SAVE: u8 = 1;
    pub const LOW_DISK: u8 = 2;
}

/// Where a journal goes: a piece of it after another. An empty one is the last: it returns once all of
/// them are kept.
pub type Sink = Box<dyn FnMut(Vec<u8>) + Send>;

/// Into a new file, written by a thread of its own. Nothing is written over: where there is a file of
/// that name already, the next free number goes into the name.
pub fn into_file(wanted: &Path) -> std::io::Result<(Sink, PathBuf)> {
    use std::io::Write;
    let (stem, end) = (wanted.file_stem().unwrap_or_default().to_string_lossy(), wanted.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy())));
    let mut names = std::iter::once(wanted.to_path_buf()).chain((2..).map(|n| wanted.with_file_name(format!("{stem}-{n}{end}"))));
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    // (Players' addresses and what they say are in it.)
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let (file, path) = loop {
        let path = names.next().expect("there is always another number");
        match new.open(&path) {
            Ok(f) => break (f, path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let name = path.display().to_string();
    let writes = std::thread::Builder::new().name("journal".into()).spawn(move || {
        let mut file = std::io::BufWriter::with_capacity(1 << 18, file);
        let mut put = || -> std::io::Result<()> {
            loop {
                let piece = match rx.try_recv() {
                    Ok(p) => p,
                    // (Nothing else to do: what there is goes to the disk.)
                    Err(_) => {
                        file.flush()?;
                        let Ok(p) = rx.recv() else { return Ok(()) };
                        p
                    }
                };
                file.write_all(&piece)?;
            }
        };
        if let Err(e) = put() {
            log::error!("{name}: the journal ends here, it cannot be written any more: {e}");
        }
    })?;
    let mut open = Some((tx, writes));
    let sink = move |piece: Vec<u8>| {
        if !piece.is_empty() {
            // (An error: the thread has said why.)
            open.as_ref().map(|(tx, _)| tx.send(piece));
        } else if let Some((tx, writes)) = open.take() {
            drop(tx);
            let _ = writes.join();
        }
    };
    Ok((Box::new(sink), path))
}

pub struct Journal {
    /// The world's folder.
    pub dir: PathBuf,
    /// When it began, and where the turn is since then (ns).
    begun: Instant,
    now: AtomicU64,
    wall: AtomicI64,
    /// The turn's number.
    turn: AtomicU64,
    /// A turn has begun and is not over.
    turns: AtomicBool,
    /// Nothing more is written.
    closed: AtomicBool,
    /// Switches that are set and nobody has looked at yet.
    flags: AtomicU8,
    /// None: it is played again.
    book: Option<Mutex<book::Book>>,
    /// What comes from outside in this turn, when it is played again.
    given: Mutex<Given>,
}

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the journal of {}", self.dir.display())
    }
}

/// What the log has for the turn that is being played again.
#[derive(Default)]
pub struct Given {
    /// Chunks the game got itself, and whether they had not been there when it asked before.
    pub found: HashMap<(Dim, i32, i32), (Land, bool)>,
    pub mobs: HashMap<(String, u32), Vec<Saved>>,
    /// What `outside` and `told` came to, one after another.
    pub outside: std::collections::VecDeque<serde_json::Value>,
}

impl Journal {
    fn new(dir: &Path, book: Option<book::Book>) -> Arc<Journal> {
        Arc::new(Journal {
            dir: dir.into(),
            begun: Instant::now(),
            now: AtomicU64::new(0),
            wall: AtomicI64::new(0),
            turn: AtomicU64::new(0),
            turns: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            flags: AtomicU8::new(0),
            book: book.map(Mutex::new),
            given: Default::default(),
        })
    }

    /// One that is written from now on.
    pub fn keep(dir: &Path, sink: Sink) -> Arc<Journal> {
        Journal::new(dir, Some(book::Book::new(sink)))
    }

    /// One that is played again, in the world folder `dir`.
    pub fn again(dir: &Path) -> Arc<Journal> {
        Journal::new(dir, None)
    }

    /// Whether it is written, not played again.
    #[inline]
    pub fn writes(&self) -> bool {
        self.book.is_some()
    }

    /// This thread and those that help it are the game whose journal this is, until what this
    /// returns is dropped.
    pub fn of_this_thread(self: &Arc<Self>) -> Ours {
        let family = crew::family();
        GAMES.write().push((family, self.clone()));
        KEPT.fetch_add(1, Ordering::Relaxed);
        Ours(family)
    }

    pub fn put<M: serde::Serialize>(&self, e: &Entry<M>) {
        if let Some(b) = &self.book
            && !self.closed.load(Ordering::Relaxed)
        {
            b.lock().put(e);
        }
    }

    /// It ends here: what comes after cannot be played again.
    pub fn close(&self, why: &str) {
        if let Some(b) = &self.book
            && !self.closed.swap(true, Ordering::Relaxed)
        {
            log::info!("The journal of the game ends here: {why}");
            b.lock().finish();
        }
    }

    pub fn turn(&self) -> u64 {
        self.turn.load(Ordering::Relaxed)
    }

    /// A turn begins. `flags`: the switches set since the last one.
    pub fn begin(&self, flags: u8, what: What) {
        let (now, wall) = (self.begun.elapsed().as_nanos() as u64, crate::wall::of_the_system().as_millis() as i64);
        self.set(now, wall, flags);
        self.put(&Entry::<()>::Turn { now, wall, flags, what });
    }

    /// The same of one that is played again, with what the log has for it.
    pub fn begin_again(&self, now: u64, wall: i64, flags: u8, given: Given) {
        *self.given.lock() = given;
        self.set(now, wall, flags);
    }

    fn set(&self, now: u64, wall: i64, flags: u8) {
        self.turn.fetch_add(1, Ordering::Relaxed);
        self.turns.store(true, Ordering::Relaxed);
        self.now.store(now, Ordering::Relaxed);
        self.wall.store(wall, Ordering::Relaxed);
        self.flags.fetch_or(flags, Ordering::Relaxed);
    }

    /// The turn is over: what was written goes on its way.
    pub fn end(&self, check: Option<(u64, u64)>) {
        self.turns.store(false, Ordering::Relaxed);
        if let Some(b) = &self.book {
            self.put(&Entry::<()>::End { check });
            if !self.closed.load(Ordering::Relaxed) {
                b.lock().send();
            }
        }
    }

    /// Whether the game is in the middle of a turn (or is no longer written down).
    pub fn in_turn(&self) -> bool {
        self.turns.load(Ordering::Relaxed) || self.closed.load(Ordering::Relaxed)
    }

    /// Chunks the log has for this turn that the game did not ask for when it was played again: what it
    /// looks up ahead differs with the number of cores. They were there from this turn on.
    pub fn not_asked_for(&self) -> Vec<((Dim, i32, i32), Land)> {
        let mut all: Vec<_> = self.given.lock().found.drain().map(|(at, (land, _))| (at, land)).collect();
        all.sort_by_key(|((d, x, z), _)| (d.index(), *x, *z));
        all
    }

    /// Whether a switch was set, which it is not any more then.
    pub fn take_flag(&self, flag: u8) -> bool {
        self.flags.fetch_and(!flag, Ordering::Relaxed) & flag != 0
    }

    /// The land the log has for a chunk the game asks for in the middle of a turn. `forced`: it
    /// waits for it, whatever it takes. `made`: also if it is none that was saved.
    pub fn found(&self, d: Dim, x: i32, z: i32, forced: bool, made: bool) -> Option<Land> {
        let mut g = self.given.lock();
        let (land, late) = g.found.get(&(d, x, z))?;
        if *late && !forced || !made && matches!(land, Land::Template) {
            return None;
        }
        g.found.remove(&(d, x, z)).map(|l| l.0)
    }

    /// What the entity files had for the game the `n`th time it looked in this turn.
    pub fn mobs(&self, of: &str, n: u32) -> Vec<Saved> {
        self.given.lock().mobs.remove(&(of.to_string(), n)).unwrap_or_default()
    }

    /// How a folder of the world is called in the journal.
    pub fn name_of(&self, dir: &Path) -> String {
        dir.strip_prefix(&self.dir).unwrap_or(dir).to_string_lossy().replace('\\', "/")
    }
}

/// See [`Journal::of_this_thread`].
pub struct Ours(u64);

impl Drop for Ours {
    fn drop(&mut self) {
        let mut all = GAMES.write();
        if let Some(i) = all.iter().position(|g| g.0 == self.0) {
            all.remove(i);
            KEPT.fetch_sub(1, Ordering::Relaxed);
        }
    }
}
