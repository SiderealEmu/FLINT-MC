//! A dimension held as it is at one moment, for a backup: what is saved of it stays readable as
//! it was (`RegionStore::freeze`), and of the chunks that have changed since they were saved,
//! the game keeps a second handle. Nothing is copied: a chunk somebody else still holds is
//! copied by whoever changes it next, as always.

use super::chunk::Chunk;
use super::region::{Raw, RegionStore};
use super::{ChunkPos, World, keep_buffer, pipeline, take_buffer};
use parking_lot::Mutex;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// A dimension as it was.
pub struct Held {
    world: Arc<World>,
    /// Of the chunks that were not saved then, how they were.
    pub chunks: Vec<HeldChunk>,
}

pub struct HeldChunk {
    pub pos: ChunkPos,
    chunk: Arc<Chunk>,
    inhabited: u64,
    /// Its scheduled ticks, in their saved form.
    ticks: Vec<u8>,
}

impl World {
    /// Hold this dimension as it is right now. To be called between two ticks, by whoever runs
    /// them.
    pub fn hold_still(self: &Arc<Self>) -> Held {
        self.light_up();
        // (A chunk another thread is about to save would be neither here nor on the disk.)
        let _one = self.saving.lock();
        let mut chunks = Vec::new();
        let now = self.game_time();
        for shard in &self.shards {
            let dirty: Vec<_> = shard.read().iter().filter(|(_, l)| l.dirty.load(Ordering::Acquire)).map(|(p, l)| (*p, l.clone())).collect();
            for (pos, l) in dirty {
                let chunk = l.chunk.glance();
                if chunk.extra.see().get(pipeline::MISSING).is_some() {
                    continue;
                }
                let mut saved = Vec::new();
                self.at(pos).ticks.lock().write_chunk(pos, &mut saved, now);
                chunks.push(HeldChunk { pos, chunk, inhabited: l.inhabited.load(Ordering::Relaxed), ticks: saved });
            }
        }
        self.store.lock().freeze();
        Held { world: self.clone(), chunks }
    }
}

impl Held {
    /// Where the dimension's region files are, and the store that has them.
    pub fn store(&self) -> (PathBuf, Arc<Mutex<RegionStore>>) {
        (self.world.dim.folder(&self.world.dir).join("region"), self.world.store.clone())
    }

    /// One of the chunks the way a region file has it.
    pub fn pack(&self, c: &HeldChunk) -> io::Result<Raw> {
        let mut buf = take_buffer();
        self.world.saved_form(c.pos, &c.chunk, c.inhabited, &mut buf, |buf| buf.extend_from_slice(&c.ticks));
        let raw = Raw::pack(&buf);
        keep_buffer(buf);
        raw
    }

    /// The half made chunks at the rim of the generated land, which the generator keeps: they
    /// are saved on the way.
    pub fn begun(&self) -> Vec<(ChunkPos, Raw)> {
        let _one = self.world.saving.lock();
        let all = Mutex::new(Vec::new());
        self.world.save_begun_too(false, &|pos, raw| all.lock().push((pos, raw.clone())));
        all.into_inner()
    }
}
