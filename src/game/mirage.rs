//! Blocks one player is shown in place of the real ones (plugins' `show-blocks`). The game keeps
//! which they are and hears the clicks on them (`sim/plugin_mirages.rs`); the player's connection
//! keeps those of the dimension they are in, and puts them wherever it would send the real block.

use crate::world::ChunkPos;
use std::collections::{BTreeMap, HashMap};

/// The blocks a client is shown in the dimension it is in, by chunk.
#[derive(Default)]
pub struct Mirages {
    chunks: HashMap<ChunkPos, BTreeMap<[i32; 3], u16>>,
}

impl Mirages {
    /// What stands for the block at `pos`, if anything does.
    pub fn at(&self, pos: [i32; 3]) -> Option<u16> {
        if self.chunks.is_empty() {
            return None;
        }
        self.chunks.get(&ChunkPos::of_block(pos[0], pos[2]))?.get(&pos).copied()
    }

    /// What to show for the block at `pos`, which really is `state`.
    pub fn shown(&self, pos: [i32; 3], state: u16) -> u16 {
        self.at(pos).unwrap_or(state)
    }

    pub fn set(&mut self, pos: [i32; 3], state: Option<u16>) {
        let chunk = ChunkPos::of_block(pos[0], pos[2]);
        match state {
            Some(state) => {
                self.chunks.entry(chunk).or_default().insert(pos, state);
            }
            None => {
                if let Some(c) = self.chunks.get_mut(&chunk) {
                    c.remove(&pos);
                    if c.is_empty() {
                        self.chunks.remove(&chunk);
                    }
                }
            }
        }
    }

    /// Those in one chunk, which the client just got as it really is.
    pub fn of_chunk(&self, chunk: ChunkPos) -> Vec<([i32; 3], u16)> {
        self.chunks.get(&chunk).map(|c| c.iter().map(|(&p, &s)| (p, s)).collect()).unwrap_or_default()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
    }
}
