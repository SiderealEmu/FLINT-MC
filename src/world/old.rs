//! Chunks from older versions, as they come from the region files.

use super::worldgen::biome::{self, NoiseBiomes};
use super::worldgen::layers::Values;
use super::{Chunk, ChunkPos, World, datafix};
use crate::nbt::{self, Compound, Tag};
use std::sync::Arc;

/// The statuses of a chunk whose own trees, ores and buildings are in place.
const DECORATED: [&str; 4] = ["features", "initialize_light", "light", "spawn"];

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

impl World {
    /// Upgrades a chunk to today's form. False when vanilla had only partly made it: then it
    /// is made anew, unless it is of older terrain and as good as whole.
    pub(super) fn bring_up_to_date(&self, c: &mut Compound) -> bool {
        datafix::folder::chunk(c, self.dim.key());
        // What an upgraded chunk had been before its biomes were to be worked out again
        // (`Retrogen`); that is done here at once.
        let again = c.remove("retrogen");
        let again = again.as_ref().and_then(Tag::as_compound);
        if let Some(target) = again.and_then(|r| r.get("target_status")).cloned() {
            c.insert("status", target);
        }
        let status = short(c.str("status").unwrap_or("full"));
        if status == "full" {
            return true;
        }
        if again.is_none() || !DECORATED.contains(&status) {
            return false;
        }
        c.insert("status", Tag::String("minecraft:full".into()));
        true
    }

    /// Older versions noted a biome for every 4x4x4 blocks: those of the blocks are worked
    /// out from them as for new terrain (`ChunkStatusTasks.generateBiomes`).
    pub(super) fn biomes_of_blocks(&self, pos: ChunkPos, c: &Compound, ch: &mut Chunk) {
        if !sections(c).any(|s| s.get("noise_biomes").is_some()) {
            return;
        }
        let Some(own) = self.saved_noise_biomes(c).map(Arc::new) else { return };
        self.old_biomes.lock().insert(pos, own.clone());
        let near = |dx: i32, dz: i32| {
            if (dx, dz) == (0, 0) {
                return own.clone();
            }
            let at = ChunkPos { x: pos.x + dx, z: pos.z + dz };
            if let Some(n) = self.old_biomes.lock().get(&at) {
                return n.clone();
            }
            let bytes = self.store.lock().read_raw(at.x, at.z).ok().flatten().and_then(|r| r.unpack().ok());
            let saved = bytes.and_then(|b| self.saved_noise_biomes(&nbt::read_root(&b).ok()?)).map(Arc::new);
            let n = saved.or_else(|| self.generator().map(|g| g.noise_biomes(at.x, at.z))).unwrap_or_else(|| own.clone());
            let mut known = self.old_biomes.lock();
            // (They are of use while the chunks next to them are read.)
            if known.len() >= 2048 {
                known.clear();
            }
            known.insert(at, n.clone());
            n
        };
        let (min_y, height) = (self.dim.min_y(), self.dim.height());
        biome::with_block_buffer(height, |all| {
            biome::fill_block_biomes(pos.x, pos.z, min_y, height, self.seed, &near, all);
            for (i, of) in self.dim.section_range().zip(all.as_chunks().0) {
                ch.sections[i].biomes = super::pipeline::pack_section(Values::Each(of), |b| b as u16, super::chunk::BIOME_MIN_BITS);
            }
        });
    }

    /// The biome of every 4x4x4 blocks in a saved chunk of whatever version.
    fn saved_noise_biomes(&self, c: &Compound) -> Option<NoiseBiomes> {
        let r = crate::data::blocks::registry();
        let plains = r.biome("plains").unwrap_or(0) as u8;
        let (min_y, height) = (self.dim.min_y(), self.dim.height());
        let mut all = vec![plains; height as usize * 4];
        let mut any = false;
        for s in sections(c) {
            let y = s.int("Y").unwrap_or(0) as i32 * 16 - min_y;
            let Some(b) = s.compound("noise_biomes").or_else(|| s.compound("biomes")) else { continue };
            if !(0..height).contains(&y) {
                continue;
            }
            let Some(cells) = super::chunk::biome_cells(b) else { continue };
            all[y as usize * 4..][..64].copy_from_slice(&cells);
            any = true;
        }
        any.then(|| NoiseBiomes::from_cells(all, min_y >> 2))
    }
}

fn sections(c: &Compound) -> impl Iterator<Item = &Compound> {
    c.list("sections").unwrap_or(&[]).iter().filter_map(Tag::as_compound)
}
