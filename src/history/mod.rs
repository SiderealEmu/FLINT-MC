//! Who changed what: a log of what players (and creepers, TNT, fire, endermen) do to the world,
//! and taking it back by player, by area and by time.
//!
//! It is off unless `[history]` in flint.toml turns it on; then nothing here runs and nothing is
//! written. The game itself only notes things down (`sim/history.rs`) and sends the notes to a
//! thread of their own, which keeps them in a file (`log`) and looks things up in it. What
//! redstone, water, growth and the like do is not noted.

pub mod log;
#[cfg(test)]
mod tests;

use crate::nbt::Compound;
use crate::world::dim::Dim;
use log::Log;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use uuid::Uuid;

/// `[history]` in flint.toml.
#[derive(Clone, Debug, serde::Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    /// What is older goes (0: nothing ever does).
    pub keep_days: u32,
    pub folder: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: false, keep_days: 30, folder: "history".into() }
    }
}

/// The log of the world in this folder.
pub fn file(s: &Settings, world: &Path) -> PathBuf {
    let name = std::path::absolute(world).ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
    s.folder.join(format!("{}.db", name.unwrap_or_else(|| "world".into())))
}

/// Who did it.
#[derive(Clone, PartialEq, Debug)]
pub enum Who {
    Player(Uuid, Arc<str>),
    /// Nobody in particular: "creeper", "fire".
    Thing(&'static str),
}

/// Something that happened.
#[derive(Debug)]
pub struct Note {
    pub who: Who,
    /// What they did it with, if not by hand: "tnt".
    pub with: &'static str,
    pub dim: Dim,
    pub pos: [i32; 3],
    pub what: What,
    /// The rollback it was part of (0: none).
    pub back: u32,
}

#[derive(Debug)]
pub enum What {
    /// A block, and what the old one held (its block entity).
    Block { old: u16, new: u16, held: Option<Compound> },
    /// A block that is still the same holds something else (a sign's text): what it was before.
    Held { state: u16, held: Compound },
    /// Things put into a block or taken out, by slot: before and after.
    Items { state: u16, slots: Vec<(u16, Compound, Compound)> },
    /// An animal or a painting that is gone now, or that has come (`Compound`: all of it).
    Entity { came: bool, uuid: Uuid, kind: String, data: Compound },
}

enum Job {
    Note(u64, Box<Note>),
    Ask(Box<dyn FnOnce(&mut Log) + Send>),
    Stop,
}

/// The game's end of it.
#[derive(Clone)]
pub struct Pen(mpsc::Sender<Job>);

impl Pen {
    pub fn note(&self, n: Note) {
        let _ = self.0.send(Job::Note(now(), Box::new(n)));
    }

    /// Look something up, once everything noted so far is in.
    pub fn ask(&self, f: impl FnOnce(&mut Log) + Send + 'static) {
        let _ = self.0.send(Job::Ask(Box::new(f)));
    }
}

/// Dropped, it waits until all is written.
pub struct Keeper {
    pen: Pen,
    ready: mpsc::Sender<Option<(u64, u64)>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Keeper {
    pub fn pen(&self) -> Pen {
        self.pen.clone()
    }

    /// The world is ours: what was noted since `open` is written now, and what comes. `back`: it
    /// was taken back to a backup (what tells that from an earlier time, and the moment the
    /// backup shows).
    pub fn begin(&self, back: Option<(u64, u64)>) {
        let _ = self.ready.send(back);
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        let _ = self.pen.0.send(Job::Stop);
        // (Never begun: another server still has the world.)
        self.ready = mpsc::channel().0;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    crate::backup::take::seconds()
}

/// Open the log. Nothing in it changes before `Keeper::begin`.
pub fn open(file: &Path, s: &Settings) -> io::Result<Keeper> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut log = Log::open(file).map_err(io::Error::other)?;
    let keep = s.keep_days as u64 * 86_400;
    let (tx, rx) = mpsc::channel();
    let (ready, begun) = mpsc::channel();
    let work = move || {
        let said = |e: rusqlite::Error| ::log::error!("The history of the world: {e}");
        let Ok(back) = begun.recv() else { return };
        if let Some((mark, at)) = back {
            log.world_went_back(mark, at, now()).unwrap_or_else(said);
        }
        let mut tidied = 0;
        loop {
            // What comes within a second is written together.
            let job = if log.pending() { rx.recv_timeout(Duration::from_secs(1)) } else { rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
            match job {
                Ok(Job::Note(at, n)) => log.note(at, &n).unwrap_or_else(said),
                Ok(Job::Ask(f)) => {
                    log.settle().unwrap_or_else(said);
                    f(&mut log);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(Job::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if log.due() {
                log.settle().unwrap_or_else(said);
                if keep > 0 && now() >= tidied + 3600 {
                    tidied = now();
                    log.forget_before(now().saturating_sub(keep)).unwrap_or_else(said);
                }
            }
        }
        log.settle().unwrap_or_else(said);
    };
    let thread = std::thread::Builder::new().name("history".into()).spawn(work)?;
    Ok(Keeper { pen: Pen(tx), ready, thread: Some(thread) })
}
