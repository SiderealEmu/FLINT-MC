//! Chunks that were saved without their light: vanilla drops the light of worlds of older versions, and
//! `--eraseCache` does so on purpose. Read alone, such a chunk only knows the light within itself. It gets what
//! comes from the chunks around it from those that are saved, as vanilla's does (whose chunks wait for their
//! neighbours' blocks before they are lit).

use super::chunk::Chunk;
use super::light::{LightView, relight_borders};
use super::region::Raw;
use super::{ChunkPos, World, old};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;

/// Of chunks read for their neighbours' light, so many are kept: the next ones need the same, and mostly they are
/// loaded soon themselves.
const KEPT: usize = 256;
/// Seconds after the last of them was asked for.
const FOR: u32 = 10;

/// When something was last asked for, and those that are kept.
#[derive(Default)]
pub struct Beside(Mutex<(u32, VecDeque<Kept>)>);

struct Kept {
    pos: ChunkPos,
    /// What was in the file then. (That may have changed when the chunk itself is loaded.)
    raw: Raw,
    /// It is through with its making.
    whole: bool,
    chunk: Arc<Chunk>,
}

struct Nine<'a> {
    low: ChunkPos,
    middle: &'a mut Chunk,
    around: [Option<Arc<Chunk>>; 9],
    /// Where the light goes that those around get: they have it, or get it when they are loaded.
    nowhere: Chunk,
}

impl LightView for Nine<'_> {
    fn chunk(&self, slot: usize) -> Option<&Chunk> {
        if slot == 4 { Some(self.middle) } else { self.around[slot].as_deref() }
    }
    fn chunk_mut(&mut self, slot: usize) -> &mut Chunk {
        if slot == 4 { self.middle } else { &mut self.nowhere }
    }
    fn origin(&self) -> (i32, i32) {
        (self.low.x * 16, self.low.z * 16)
    }
    fn dim(&self) -> super::dim::Dim {
        self.middle.dim
    }
    fn column_top(&self, x: i32, z: i32) -> i32 {
        self.slot(x, z).and_then(|s| self.chunk(s)).map_or(i32::MAX, |c| c.column_top(x, z))
    }
}

impl World {
    /// Lets the light of the chunks around into one that was just read, and had none.
    pub(super) fn light_from_around(&self, pos: ChunkPos, chunk: &mut Chunk) {
        let low = ChunkPos { x: pos.x - 1, z: pos.z - 1 };
        let around = std::array::from_fn(|i| if i == 4 { None } else { self.beside(ChunkPos { x: low.x + i as i32 % 3, z: low.z + i as i32 / 3 }) });
        relight_borders(&mut Nine { low, around, nowhere: Chunk::empty_in(0, self.dim), middle: chunk });
        for l in chunk.sky.iter_mut().chain(chunk.block_light.iter_mut()) {
            l.normalize();
        }
    }

    /// A chunk with at least the light within itself, if there is one with all its blocks.
    fn beside(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        if let Some(l) = self.look_in(pos) {
            return Some(l.chunk.glance());
        }
        let now = self.look_at_clock();
        {
            let mut kept = self.beside.0.lock();
            kept.0 = now;
            if let Some(k) = kept.1.iter().find(|k| k.pos == pos) {
                return Some(k.chunk.clone());
            }
        }
        let Some(raw) = self.load_raw(pos) else {
            return self.pipeline.is_none().then(|| self.template.clone());
        };
        let (chunk, done, _) = self.read_raw(pos, raw.clone(), false)?;
        if !matches!(done, old::Done::Full | old::Done::Features) {
            return None;
        }
        let chunk = Arc::new(chunk);
        let mut kept = self.beside.0.lock();
        if kept.1.len() == KEPT {
            kept.1.pop_front();
        }
        kept.1.push_back(Kept { pos, raw, whole: done == old::Done::Full, chunk: chunk.clone() });
        Some(chunk)
    }

    /// The chunk that is to be loaded, if it was read for a neighbour a moment ago.
    pub(super) fn read_beside(&self, pos: ChunkPos, raw: &Raw) -> Option<Chunk> {
        let kept = self.beside.0.lock();
        let c = kept.1.iter().find(|k| k.pos == pos && k.whole && k.raw == *raw)?.chunk.clone();
        drop(kept);
        Some(Arc::unwrap_or_clone(c))
    }

    /// Now and then: what has not been asked for lately goes.
    pub(super) fn forget_those_beside(&self) {
        let mut kept = self.beside.0.lock();
        if !kept.1.is_empty() && self.look_at_clock().saturating_sub(kept.0) > FOR {
            kept.1 = VecDeque::new();
        }
    }
}
