//! Entity region files (vanilla `EntityStorage`): one chunk's entities per region entry,
//! `{DataVersion, Position: [I; x, z], Entities: [...]}`, read and written on a thread of
//! their own so the game tick never waits for the disk. The same thread reads and writes
//! the chunk's points of interest (`poi` beside `entities`, see `poi.rs`), read just before
//! its entities so mobs coming in find their claims.

use crate::nbt::{self, Compound, Tag};
use crate::world::region::RegionStore;
use std::path::PathBuf;
use std::sync::mpsc;

/// Data version written with entity chunks (26.4.1).
pub const DATA_VERSION: i32 = 5141;

enum Job {
    /// A chunk, and the number of the request.
    Read(i32, i32, u32),
    /// Replace a chunk's entities.
    Write(i32, i32, Vec<Compound>),
    /// Add entities to what a chunk already holds (entities that wandered into a chunk
    /// whose entities were never loaded).
    Append(i32, i32, Vec<Compound>),
    /// Replace a chunk's points of interest (a whole `poi` region entry).
    WritePoi(i32, i32, Compound),
    Flush(mpsc::Sender<()>),
    /// A slow disk: nothing more is done until the other end is dropped.
    #[cfg(test)]
    Stall(mpsc::Receiver<()>),
}

/// A chunk's saved entities, read back.
pub struct Loaded {
    /// The request it answers (what [`Store::read`] gave out).
    pub request: u32,
    pub cx: i32,
    pub cz: i32,
    pub entities: Vec<Compound>,
    /// Its `poi` region entry, if it has one.
    pub poi: Option<Compound>,
}

pub struct Store {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Loaded>,
    requests: std::cell::Cell<u32>,
}

impl Store {
    /// `dir` is the dimension's `entities` folder; points of interest go in `poi` beside it.
    pub fn open(dir: PathBuf) -> Store {
        let poi_dir = dir.with_file_name("poi");
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("entity-io".into())
            .spawn(move || {
                let mut regions = RegionStore::new(dir);
                let mut pois = RegionStore::new(poi_dir);
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Read(cx, cz, request) => {
                            let poi = read_poi(&mut pois, cx, cz);
                            let entities = read(&mut regions, cx, cz);
                            if tx.send(Loaded { request, cx, cz, entities, poi }).is_err() {
                                break;
                            }
                        }
                        Job::Write(cx, cz, list) => write(&mut regions, cx, cz, list),
                        Job::Append(cx, cz, list) => {
                            let mut all = read(&mut regions, cx, cz);
                            all.extend(list);
                            write(&mut regions, cx, cz, all);
                        }
                        Job::WritePoi(cx, cz, c) => {
                            let mut buf = Vec::with_capacity(256);
                            nbt::write_root(&c, &mut buf);
                            if let Err(e) = pois.write(cx, cz, &buf) {
                                log::error!("saving points of interest of chunk {cx} {cz} failed: {e}");
                            }
                        }
                        Job::Flush(reply) => {
                            if let Err(e) = regions.flush() {
                                log::error!("flushing entity region files failed: {e}");
                            }
                            if let Err(e) = pois.flush() {
                                log::error!("flushing point of interest region files failed: {e}");
                            }
                            let _ = reply.send(());
                        }
                        #[cfg(test)]
                        Job::Stall(until) => {
                            let _ = until.recv();
                        }
                    }
                }
            })
            .expect("entity io thread");
        Store { jobs, done, requests: std::cell::Cell::new(0) }
    }

    /// Ask for a chunk. The answer carries the number returned here: a chunk let go of and
    /// asked for again has two on their way, and only the last knows what was saved in
    /// between.
    pub fn read(&self, cx: i32, cz: i32) -> u32 {
        let request = self.requests.get().wrapping_add(1);
        self.requests.set(request);
        let _ = self.jobs.send(Job::Read(cx, cz, request));
        request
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

    /// Nothing is read or written until what this returns is dropped.
    #[cfg(test)]
    pub fn stall(&self) -> mpsc::Sender<()> {
        let (tx, rx) = mpsc::channel();
        let _ = self.jobs.send(Job::Stall(rx));
        tx
    }

    /// Chunks read since the last call.
    pub fn take_loaded(&self) -> Vec<Loaded> {
        self.done.try_iter().collect()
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
    let Ok(c) = nbt::read_root(&bytes) else {
        log::error!("entities of chunk {cx} {cz} are not valid NBT");
        return Vec::new();
    };
    c.list("Entities").map_or_else(Vec::new, |l| l.iter().filter_map(|t| t.as_compound().cloned()).collect())
}

fn read_poi(regions: &mut RegionStore, cx: i32, cz: i32) -> Option<Compound> {
    let bytes = match regions.read(cx, cz) {
        Ok(b) => b?,
        Err(e) => {
            log::error!("reading points of interest of chunk {cx} {cz} failed: {e}");
            return None;
        }
    };
    let c = nbt::read_root(&bytes).ok();
    if c.is_none() {
        log::error!("points of interest of chunk {cx} {cz} are not valid NBT");
    }
    c
}

fn write(regions: &mut RegionStore, cx: i32, cz: i32, list: Vec<Compound>) {
    let mut c = Compound::new();
    c.insert("DataVersion", Tag::Int(DATA_VERSION));
    c.insert("Position", Tag::IntArray(vec![cx, cz]));
    c.insert("Entities", Tag::List(10, list.into_iter().map(Tag::Compound).collect()));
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
        let got = s.take_loaded();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].cx, got[0].cz, got[0].entities.len()), (3, -2, 2));
        assert_eq!(got[0].poi.as_ref().and_then(|c| c.int("DataVersion")), Some(DATA_VERSION as i64));
        assert!(root.join("poi").join("r.0.-1.mca").exists());
        assert!(got[1].entities.is_empty() && got[1].poi.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
