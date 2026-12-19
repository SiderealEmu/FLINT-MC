//! World storage.
//!
//! Memory model: every chunk that has never been modified is represented by one shared,
//! immutable "template" chunk (the generator output). Only chunks that players actually
//! changed get their own copy (copy-on-write). A freshly generated world therefore costs a
//! few kilobytes of RAM no matter how far players roam, and the template's network
//! encodings are built exactly once for the whole server lifetime.

pub mod chunk;
pub mod encode;

use crate::data::generated as ids;
use chunk::Chunk;
use encode::EncodedChunk;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;

pub const MIN_Y: i32 = -64;
pub const HEIGHT: i32 = 384;

const SHARDS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub fn of_block(x: i32, z: i32) -> Self {
        Self { x: x >> 4, z: z >> 4 }
    }
    #[inline]
    fn shard(self) -> usize {
        // Cheap integer hash spreading neighbours across shards.
        let h = (self.x as u32).wrapping_mul(0x9E37_79B1) ^ (self.z as u32).wrapping_mul(0x85EB_CA77);
        (h >> 26) as usize % SHARDS
    }
}

/// A modified chunk plus its lazily built network encodings.
pub struct LiveChunk {
    pub chunk: RwLock<Chunk>,
    encoded: RwLock<Option<Arc<EncodedChunk>>>,
}

pub struct World {
    template: Arc<EncodedChunk>,
    template_chunk: Chunk,
    shards: Vec<RwLock<HashMap<ChunkPos, Arc<LiveChunk>>>>,
    pub spawn: (f64, f64, f64),
    compression_level: u32,
}

impl World {
    pub fn new_flat(compression_level: u32) -> Self {
        let template_chunk = chunk::flat_template();
        let template = Arc::new(EncodedChunk::build(&template_chunk, compression_level));
        let top = template_chunk.top_y();
        Self {
            template,
            template_chunk,
            shards: (0..SHARDS).map(|_| RwLock::new(HashMap::new())).collect(),
            spawn: (0.5, (top + 1) as f64, 0.5),
            compression_level,
        }
    }

    /// Network encodings of the chunk at `pos` (shared, cheap to clone).
    pub fn encoded(&self, pos: ChunkPos) -> Arc<EncodedChunk> {
        let live = self.shards[pos.shard()].read().get(&pos).cloned();
        match live {
            None => self.template.clone(),
            Some(live) => {
                if let Some(e) = live.encoded.read().as_ref() {
                    return e.clone();
                }
                let mut slot = live.encoded.write();
                if let Some(e) = slot.as_ref() {
                    return e.clone();
                }
                let e = Arc::new(EncodedChunk::build(&live.chunk.read(), self.compression_level));
                *slot = Some(e.clone());
                e
            }
        }
    }

    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) {
            return ids::AIR;
        }
        let pos = ChunkPos::of_block(x, z);
        match self.shards[pos.shard()].read().get(&pos) {
            Some(live) => live.chunk.read().get(x & 15, y - MIN_Y, z & 15),
            None => self.template_chunk.get(x & 15, y - MIN_Y, z & 15),
        }
    }

    /// Set a block; returns the previous state, or None if out of range/unchanged.
    pub fn set_block(&self, x: i32, y: i32, z: i32, state: u16) -> Option<u16> {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) || state as usize >= ids::JAVA_STATE_COUNT {
            return None;
        }
        let pos = ChunkPos::of_block(x, z);
        let live = {
            let shard = &self.shards[pos.shard()];
            let existing = shard.read().get(&pos).cloned();
            match existing {
                Some(l) => l,
                None => shard
                    .write()
                    .entry(pos)
                    .or_insert_with(|| {
                        Arc::new(LiveChunk {
                            chunk: RwLock::new(self.template_chunk.clone()),
                            encoded: RwLock::new(None),
                        })
                    })
                    .clone(),
            }
        };
        let prev = {
            let mut c = live.chunk.write();
            let prev = c.get(x & 15, y - MIN_Y, z & 15);
            if prev == state {
                return None;
            }
            c.set(x & 15, y - MIN_Y, z & 15, state);
            prev
        };
        *live.encoded.write() = None;
        Some(prev)
    }

    pub fn modified_chunks(&self) -> usize {
        self.shards.iter().map(|s| s.read().len()).sum()
    }
}

