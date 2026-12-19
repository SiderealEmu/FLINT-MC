//! Entity region files (vanilla `EntityStorage`): one chunk's entities per region entry,
//! `{DataVersion, Position: [I; x, z], Entities: [...]}`, read and written on a thread of
//! their own so the game tick never waits for the disk.

use crate::nbt::{self, Compound, Tag};
use crate::world::region::RegionStore;
use std::path::PathBuf;
use std::sync::mpsc;

/// Data version written with entity chunks (26.4.1).
pub const DATA_VERSION: i32 = 5141;

enum Job {
    Read(i32, i32),
    /// Replace a chunk's entities.
    Write(i32, i32, Vec<Compound>),
    /// Add entities to what a chunk already holds (entities that wandered into a chunk
    /// whose entities were never loaded).
    Append(i32, i32, Vec<Compound>),
    Flush(mpsc::Sender<()>),
}

/// A chunk's saved entities, read back.
pub struct Loaded {
    pub cx: i32,
    pub cz: i32,
    pub entities: Vec<Compound>,
}

pub struct Store {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Loaded>,
}

impl Store {
    pub fn open(dir: PathBuf) -> Store {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("entity-io".into())
            .spawn(move || {
                let mut regions = RegionStore::new(dir);
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Read(cx, cz) => {
                            let entities = read(&mut regions, cx, cz);
                            if tx.send(Loaded { cx, cz, entities }).is_err() {
                                break;
                            }
                        }
                        Job::Write(cx, cz, list) => write(&mut regions, cx, cz, list),
                        Job::Append(cx, cz, list) => {
                            let mut all = read(&mut regions, cx, cz);
                            all.extend(list);
                            write(&mut regions, cx, cz, all);
                        }
                        Job::Flush(reply) => {
                            if let Err(e) = regions.flush() {
                                log::error!("flushing entity region files failed: {e}");
                            }
                            let _ = reply.send(());
                        }
                    }
                }
            })
            .expect("entity io thread");
        Store { jobs, done }
    }

    pub fn read(&self, cx: i32, cz: i32) {
        let _ = self.jobs.send(Job::Read(cx, cz));
    }

    pub fn write(&self, cx: i32, cz: i32, list: Vec<Compound>) {
        let _ = self.jobs.send(Job::Write(cx, cz, list));
    }

    pub fn append(&self, cx: i32, cz: i32, list: Vec<Compound>) {
        let _ = self.jobs.send(Job::Append(cx, cz, list));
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
        let dir = std::env::temp_dir().join(format!("flint-entities-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::open(dir.clone());
        let mut a = Compound::new();
        a.insert("id", Tag::String("minecraft:pig".into()));
        s.write(3, -2, vec![a.clone()]);
        s.append(3, -2, vec![a.clone()]);
        s.read(3, -2);
        s.read(40, 40);
        s.flush();
        let got = s.take_loaded();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].cx, got[0].cz, got[0].entities.len()), (3, -2, 2));
        assert!(got[1].entities.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
