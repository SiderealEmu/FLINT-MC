//! Entity region files (vanilla `EntityStorage`): one chunk's entities per region entry,
//! `{DataVersion, Position: [I; x, z], Entities: [...]}`, read and written on a thread of
//! their own so the game tick never waits for the disk. The same thread reads and writes
//! the chunk's points of interest (`poi` beside `entities`, see `poi.rs`), read just before
//! its entities so mobs coming in find their claims.

use crate::journal::{self, Entry, Journal, Saved};
use crate::nbt::{self, Compound, Tag};
use crate::world::{datafix, region::RegionStore};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;

/// Data version written with entity chunks (26.4.1).
pub const DATA_VERSION: i32 = 5141;

/// So long after the last job what was written goes to the disk.
const FLUSH_AFTER: std::time::Duration = std::time::Duration::from_millis(250);

enum Job {
    Read(i32, i32),
    /// Replace a chunk's entities.
    Write(i32, i32, Vec<Compound>),
    /// Add entities to what a chunk already holds (entities that wandered into a chunk
    /// whose entities were never loaded).
    Append(i32, i32, Vec<Compound>),
    /// Replace a chunk's points of interest (a whole `poi` region entry).
    WritePoi(i32, i32, Compound),
    /// The `poi` region entries of these chunks, of those that have one.
    ReadPois(Vec<(i32, i32)>, mpsc::Sender<Vec<((i32, i32), Compound)>>),
    Flush(mpsc::Sender<()>),
    /// Copy all there is into another dimension's folder, and what else stands in these chunks.
    Copy(PathBuf, Vec<((i32, i32), Vec<Compound>)>, mpsc::Sender<std::io::Result<()>>),
    /// What is there now stays readable for a backup (`RegionStore::freeze`). The sender is only
    /// dropped.
    Freeze(#[allow(dead_code)] mpsc::Sender<()>),
    /// What is written after this is newer than the moment (`RegionStore::is_late`).
    Late(#[allow(dead_code)] mpsc::Sender<()>),
    /// A slow disk: nothing more is done until the other end is dropped.
    #[cfg(test)]
    Stall(mpsc::Receiver<()>),
}

/// A chunk's saved entities, read back.
pub struct Loaded {
    pub cx: i32,
    pub cz: i32,
    pub entities: Vec<Compound>,
    /// Its `poi` region entry, if it has one.
    pub poi: Option<Compound>,
}

/// The way back.
struct Came {
    done: mpsc::Receiver<Loaded>,
    /// How many reads of a chunk have not been answered yet (looked up only).
    asked: HashMap<(i32, i32), u32>,
    /// What came for another area of the level (`sim/areas.rs`) than the one that looked.
    waits: Vec<Loaded>,
    /// The turn in which it was looked at last, and how often in that one (`crate::journal`).
    looked: (u64, u32),
}

impl Came {
    /// What was read since the last time.
    fn arrived(&mut self) -> Vec<Loaded> {
        let Came { done, asked, .. } = self;
        let mut last = |l: &Loaded| {
            let Some(n) = asked.get_mut(&(l.cx, l.cz)) else { return true };
            *n -= 1;
            let last = *n == 0;
            if last {
                asked.remove(&(l.cx, l.cz));
            }
            last
        };
        done.try_iter().filter(|l| last(l)).collect()
    }
}

pub struct Store {
    dir: PathBuf,
    jobs: mpsc::Sender<Job>,
    came: Mutex<Came>,
    thread: std::thread::JoinHandle<()>,
}

impl Store {
    /// `dir` is the dimension's `entities` folder; points of interest go in `poi` beside it.
    pub fn open(dir: PathBuf) -> Store {
        let folder = dir.clone();
        let files = (RegionStore::shared(&dir), RegionStore::shared(&dir.with_file_name("poi")));
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("entity-io".into())
            .spawn(move || {
                let (regions, pois) = files;
                let mut next = None;
                // What is written is there to stay after a `flush`: one for all that comes together.
                let get = || match rx.recv_timeout(FLUSH_AFTER) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        for (files, what) in [(&regions, "entity"), (&pois, "point of interest")] {
                            let mut files = files.lock();
                            if files.waits()
                                && let Err(e) = files.flush()
                            {
                                log::error!("flushing {what} region files failed: {e}");
                            }
                        }
                        rx.recv().ok()
                    }
                    job => job.ok(),
                };
                while let Some(job) = next.take().or_else(get) {
                    match job {
                        Job::Read(cx, cz) => {
                            let poi = read_poi(&mut pois.lock(), cx, cz);
                            let entities = read(&mut regions.lock(), cx, cz);
                            if tx.send(Loaded { cx, cz, entities, poi }).is_err() {
                                break;
                            }
                        }
                        Job::Write(cx, cz, list) => write(&mut regions.lock(), cx, cz, list),
                        Job::Append(cx, cz, mut list) => {
                            // What else is waiting to go into this chunk goes in with it: each time
                            // all that is there is read and written again.
                            while let Ok(job) = rx.try_recv() {
                                match job {
                                    Job::Append(x, z, more) if (x, z) == (cx, cz) => list.extend(more),
                                    other => {
                                        next = Some(other);
                                        break;
                                    }
                                }
                            }
                            append(&mut regions.lock(), cx, cz, list)
                        }
                        Job::WritePoi(cx, cz, c) => {
                            let mut buf = Vec::with_capacity(256);
                            nbt::write_root(&c, &mut buf);
                            if let Err(e) = pois.lock().write(cx, cz, &buf) {
                                log::error!("saving points of interest of chunk {cx} {cz} failed: {e}");
                            }
                        }
                        Job::ReadPois(of, reply) => {
                            let _ = reply.send(of.into_iter().filter_map(|c| Some((c, read_poi(&mut pois.lock(), c.0, c.1)?))).collect());
                        }
                        Job::Flush(reply) => {
                            if let Err(e) = regions.lock().flush() {
                                log::error!("flushing entity region files failed: {e}");
                            }
                            if let Err(e) = pois.lock().flush() {
                                log::error!("flushing point of interest region files failed: {e}");
                            }
                            let _ = reply.send(());
                        }
                        Job::Copy(to, more, reply) => {
                            let all = |s: &mut RegionStore, to: PathBuf| s.regions().into_iter().try_for_each(|r| s.copy(r, &to));
                            let copied = all(&mut regions.lock(), to.join("entities")).and_then(|()| all(&mut pois.lock(), to.join("poi")));
                            let mut there = RegionStore::new(to.join("entities"));
                            for ((cx, cz), list) in more {
                                append(&mut there, cx, cz, list);
                            }
                            let _ = reply.send(copied.and_then(|()| there.flush()));
                        }
                        Job::Freeze(_) => {
                            regions.lock().freeze();
                            pois.lock().freeze();
                        }
                        Job::Late(_) => {
                            regions.lock().is_late(true);
                            pois.lock().is_late(true);
                        }
                        #[cfg(test)]
                        Job::Stall(until) => {
                            let _ = until.recv();
                        }
                    }
                }
            })
            .expect("entity io thread");
        Store { dir: folder, jobs, came: Mutex::new(Came { done, asked: HashMap::new(), waits: Vec::new(), looked: (0, 0) }), thread }
    }

    pub fn read(&self, cx: i32, cz: i32) {
        *self.came.lock().asked.entry((cx, cz)).or_default() += 1;
        if journal::here().is_some_and(|j| !j.writes()) {
            return;
        }
        let _ = self.jobs.send(Job::Read(cx, cz));
    }

    pub fn write(&self, cx: i32, cz: i32, list: Vec<Compound>) {
        let _ = self.jobs.send(Job::Write(cx, cz, list));
    }

    pub fn append(&self, cx: i32, cz: i32, list: Vec<Compound>) {
        let _ = self.jobs.send(Job::Append(cx, cz, list));
    }

    pub fn write_poi(&self, cx: i32, cz: i32, c: Compound) {
        let _ = self.jobs.send(Job::WritePoi(cx, cz, c));
    }

    /// What reads the saved points of interest of chunks, of those that have any, on any thread. It waits
    /// for the disk (vanilla's `SectionStorage.getOrLoad` does so too).
    pub fn poi_reader(&self) -> impl Fn(Vec<(i32, i32)>) -> Vec<((i32, i32), Compound)> + Send + use<> {
        let jobs = self.jobs.clone();
        move |of| {
            let (tx, rx) = mpsc::channel();
            let _ = jobs.send(Job::ReadPois(of, tx));
            rx.recv().unwrap_or_default()
        }
    }

    /// Wait for the chunks that were asked for, if any: `take_loaded` has them all then.
    pub fn wait_read(&self) {
        let waits = !self.came.lock().asked.is_empty();
        if waits {
            self.poi_reader()(Vec::new());
            if let Some(j) = journal::here() {
                self.look(&j, &mut self.came.lock());
            }
        }
    }

    /// Copy everything written so far into the folder `to` of another dimension, with these
    /// entities besides, and say so when it is there.
    pub fn copy(&self, to: PathBuf, more: Vec<((i32, i32), Vec<Compound>)>, done: mpsc::Sender<std::io::Result<()>>) {
        let _ = self.jobs.send(Job::Copy(to, more, done));
    }

    /// Freeze both stores once what was asked before is done, then let go of `done`.
    pub fn freeze(&self, done: mpsc::Sender<()>) {
        let _ = self.jobs.send(Job::Freeze(done));
    }

    /// What is written from now on is newer than the moment another machine is told of.
    pub fn is_late(&self, done: mpsc::Sender<()>) {
        let _ = self.jobs.send(Job::Late(done));
    }

    /// Nothing is read or written until what this returns is dropped.
    #[cfg(test)]
    pub fn stall(&self) -> mpsc::Sender<()> {
        let (tx, rx) = mpsc::channel();
        let _ = self.jobs.send(Job::Stall(rx));
        tx
    }

    /// While the game is written down: what was read comes in the first time that somebody asks in a
    /// turn, and after `wait_read`.
    fn look(&self, j: &Journal, came: &mut Came) {
        let turn = j.turn();
        came.looked = if came.looked.0 == turn { (turn, came.looked.1 + 1) } else { (turn, 0) };
        let (name, n) = (j.name_of(&self.dir), came.looked.1);
        if !j.writes() {
            for s in j.mobs(&name, n) {
                came.asked.remove(&s.at);
                came.waits.push(Loaded { cx: s.at.0, cz: s.at.1, entities: s.entities, poi: s.poi });
            }
            return;
        }
        let new: Vec<Loaded> = came.arrived();
        if !new.is_empty() {
            let saved = |l: &Loaded| Saved { at: (l.cx, l.cz), entities: l.entities.clone(), poi: l.poi.clone() };
            j.put(&Entry::<()>::Mobs { of: name, n, all: new.iter().map(saved).collect() });
            came.waits.extend(new);
        }
    }

    /// Chunks read since the last call. A chunk that was asked for again before its answer
    /// came is only given as the last read found it: something may have been saved in it
    /// between the two, which the first one knows nothing of. Only those that are `mine`: the
    /// others wait for whoever asks for them.
    pub fn take_loaded(&self, mine: impl Fn((i32, i32)) -> bool) -> Vec<Loaded> {
        let mut came = self.came.lock();
        match journal::here() {
            Some(j) if came.looked.0 != j.turn() => self.look(&j, &mut came),
            Some(_) => {}
            None => {
                let new = came.arrived();
                came.waits.extend(new);
            }
        }
        came.waits.extract_if(.., |l| mine((l.cx, l.cz))).collect()
    }

    /// The dimension goes: finish what is queued and let go of the files. Nothing is written
    /// after this.
    pub fn close(self) {
        drop(self.jobs);
        if self.thread.join().is_err() {
            log::error!("the thread that keeps entities had stopped");
        }
    }

    /// Have everything queued so far on the disk soon.
    pub fn flush_soon(&self) {
        let _ = self.jobs.send(Job::Flush(mpsc::channel().0));
    }

    /// Wait until everything queued so far is on disk.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        if self.jobs.send(Job::Flush(tx)).is_ok() {
            let _ = rx.recv();
        }
    }
}

fn read(regions: &mut RegionStore, cx: i32, cz: i32) -> Vec<Compound> {
    let bytes = match regions.read(cx, cz) {
        Ok(Some(b)) => b,
        Ok(None) => return Vec::new(),
        Err(e) => {
            log::error!("reading entities of chunk {cx} {cz} failed: {e}");
            return Vec::new();
        }
    };
    let all = entities(&bytes);
    if all.is_empty() && nbt::read_root(&bytes).is_err() {
        log::error!("entities of chunk {cx} {cz} are not valid NBT");
    }
    all
}

/// The entities in a chunk's region entry.
pub fn entities(bytes: &[u8]) -> Vec<Compound> {
    let Ok(mut c) = nbt::read_root(bytes) else { return Vec::new() };
    datafix::folder::record(datafix::Kind::EntityChunk, &mut c);
    c.list("Entities").map_or_else(Vec::new, |l| l.iter().filter_map(|t| t.as_compound().cloned()).collect())
}

/// A chunk's region entry with these entities.
pub fn chunk(cx: i32, cz: i32, list: Vec<Compound>) -> Compound {
    let mut c = Compound::new();
    c.insert("DataVersion", Tag::Int(DATA_VERSION));
    c.insert("Position", Tag::IntArray(vec![cx, cz]));
    c.insert("Entities", Tag::List(10, list.into_iter().map(Tag::Compound).collect()));
    c
}

fn read_poi(regions: &mut RegionStore, cx: i32, cz: i32) -> Option<Compound> {
    let bytes = match regions.read(cx, cz) {
        Ok(b) => b?,
        Err(e) => {
            log::error!("reading points of interest of chunk {cx} {cz} failed: {e}");
            return None;
        }
    };
    let mut c = nbt::read_root(&bytes).ok();
    match &mut c {
        Some(c) => datafix::folder::record(datafix::Kind::PoiChunk, c),
        None => log::error!("points of interest of chunk {cx} {cz} are not valid NBT"),
    }
    c
}

fn append(regions: &mut RegionStore, cx: i32, cz: i32, list: Vec<Compound>) {
    let mut all = read(regions, cx, cz);
    all.extend(list);
    write(regions, cx, cz, all);
}

fn write(regions: &mut RegionStore, cx: i32, cz: i32, list: Vec<Compound>) {
    let c = chunk(cx, cz, list);
    let mut buf = Vec::with_capacity(1024);
    nbt::write_root(&c, &mut buf);
    if let Err(e) = regions.write(cx, cz, &buf) {
        log::error!("saving entities of chunk {cx} {cz} failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_append() {
        let root = std::env::temp_dir().join(format!("flint-entities-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("entities");
        let s = Store::open(dir.clone());
        let mut a = Compound::new();
        a.insert("id", Tag::String("minecraft:pig".into()));
        s.write(3, -2, vec![a.clone()]);
        s.append(3, -2, vec![a.clone()]);
        let mut poi = Compound::new();
        poi.insert("DataVersion", Tag::Int(DATA_VERSION));
        s.write_poi(3, -2, poi);
        s.read(3, -2);
        s.read(40, 40);
        s.flush();
        let got = s.take_loaded(|_| true);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].cx, got[0].cz, got[0].entities.len()), (3, -2, 2));
        assert_eq!(got[0].poi.as_ref().and_then(|c| c.int("DataVersion")), Some(DATA_VERSION as i64));
        assert!(root.join("poi").join("r.0.-1.mca").exists());
        assert!(got[1].entities.is_empty() && got[1].poi.is_none());
        // Asked for, let go of with a mob that had come in meanwhile, and asked for again
        // before the first answer was looked at: only the second one counts.
        s.read(5, 5);
        s.append(5, 5, vec![a.clone()]);
        s.read(5, 5);
        s.flush();
        let got = s.take_loaded(|_| true);
        assert_eq!(got.iter().map(|l| (l.cx, l.cz, l.entities.len())).collect::<Vec<_>>(), [(5, 5, 1)]);
        s.read(5, 5);
        s.flush();
        assert_eq!(s.take_loaded(|_| true).len(), 1, "and the next read is answered as ever");
        // Closed, it has written all it was given, and the files can be moved.
        (0..300).for_each(|x| s.write(x, 7, vec![a.clone()]));
        s.close();
        let moved = root.join("moved");
        std::fs::rename(&dir, &moved).unwrap();
        let s = Store::open(moved);
        s.read(299, 7);
        s.flush();
        assert_eq!(s.take_loaded(|_| true)[0].entities.len(), 1);
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Many that wander into chunks nobody has loaded, on a slow disk: all of them are kept, in
    /// the order they came, and so is what was asked for in between.
    #[test]
    fn a_crowd_goes_in_together() {
        let root = std::env::temp_dir().join(format!("flint-entities-crowd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let s = Store::open(root.join("entities"));
        let one = |n: i32| {
            let mut c = Compound::new();
            c.insert("n", Tag::Int(n));
            c
        };
        let numbers = |l: &Loaded| l.entities.iter().map(|c| c.int("n").unwrap()).collect::<Vec<_>>();
        let wait = s.stall();
        (0..50).for_each(|n| s.append(1, 1, vec![one(n)]));
        s.read(1, 1);
        (50..55).for_each(|n| s.append(1 + n % 2, 1, vec![one(n), one(-n)]));
        s.write(2, 1, vec![one(7)]);
        s.append(2, 1, vec![one(8)]);
        s.append(2, 1, vec![one(9)]);
        drop(wait);
        s.flush();
        let first = s.take_loaded(|_| true);
        assert_eq!(first.iter().map(numbers).collect::<Vec<_>>(), [(0..50).collect::<Vec<i64>>()]);
        s.read(1, 1);
        s.read(2, 1);
        s.flush();
        let after: Vec<_> = s.take_loaded(|_| true).iter().map(numbers).collect();
        assert_eq!(after, [(0..50).chain([50, -50, 52, -52, 54, -54]).collect::<Vec<i64>>(), vec![7, 8, 9]]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
