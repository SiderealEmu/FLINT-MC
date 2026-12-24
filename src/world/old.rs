//! Chunks from older versions, as they come from the region files.

use super::worldgen::biome::{self, NoiseBiomes};
use super::worldgen::layers::Values;
use super::{Chunk, ChunkPos, World, datafix};
use crate::data::generated::DATA_VERSION;
use crate::nbt::{self, Compound, Tag};
use std::sync::Arc;

/// The statuses of a chunk whose own trees, ores and buildings are in place.
const DECORATED: [&str; 4] = ["features", "initialize_light", "light", "spawn"];

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// How far a saved chunk had been made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Done {
    /// Not even its blocks: as good as absent.
    Nothing,
    /// Its terrain. Parts of its neighbours' features may be in it.
    Terrain,
    /// Its own features too; its neighbours' may be missing.
    Features,
    Full,
}

/// How far a chunk had been made that needs no upgrade, by a look at its bytes. None if they have to
/// be read to tell: it is from another version, or nobody made its land (`pipeline::MISSING`).
pub(super) fn how_far(bytes: &[u8]) -> Option<Done> {
    let (mut version, mut strange, mut status) = (0, false, String::new());
    nbt::read_root_with(bytes, |r, name, t| {
        match (name, t) {
            (b"DataVersion", 3) => version = r.payload(t)?.as_i64().unwrap_or(0),
            (b"status", 8) => status = r.payload(t)?.as_str().unwrap_or("").into(),
            _ => {
                strange |= name == b"retrogen" || name == super::pipeline::MISSING.as_bytes();
                r.skip(t)?;
            }
        }
        Ok(())
    })
    .ok()?;
    if version != DATA_VERSION as i64 || strange || status.is_empty() {
        return None;
    }
    Some(done(&status)).filter(|d| *d != Done::Nothing)
}

fn done(status: &str) -> Done {
    match short(status) {
        "full" => Done::Full,
        "terrain" => Done::Terrain,
        s if DECORATED.contains(&s) => Done::Features,
        _ => Done::Nothing,
    }
}

impl World {
    /// Upgrades a chunk to today's form, and tells how far it had been made.
    pub(super) fn bring_up_to_date(&self, c: &mut Compound) -> Done {
        datafix::folder::chunk(c, self.dim.key());
        // What an upgraded chunk had been before its biomes were to be worked out again
        // (`Retrogen`); that is done here at once.
        let again = c.remove("retrogen");
        let again = again.as_ref().and_then(Tag::as_compound);
        if let Some(target) = again.and_then(|r| r.get("target_status")).cloned() {
            c.insert("status", target);
        }
        // (Where its caves were cut is of no use any more.)
        c.remove("carving_mask");
        done(c.str("status").unwrap_or("full"))
    }

    /// Older versions noted a biome for every 4x4x4 blocks: those of the blocks are worked
    /// out from them as for new terrain (`ChunkStatusTasks.generateBiomes`).
    pub(super) fn biomes_of_blocks(&self, pos: ChunkPos, c: &Compound, ch: &mut Chunk) {
        // (A half made chunk of this version has both, and its blocks' are made.)
        if sections(c).any(|s| s.get("biomes").is_some()) {
            return;
        }
        let Some(own) = self.cells_of(c).map(Arc::new) else { return };
        self.past.keep_biomes(pos, own.clone());
        let near = |dx: i32, dz: i32| {
            if (dx, dz) == (0, 0) {
                return own.clone();
            }
            let at = ChunkPos { x: pos.x + dx, z: pos.z + dz };
            match self.generator() {
                Some(g) => g.noise_biomes(at.x, at.z),
                None => self.past_biomes(at).unwrap_or_else(|| own.clone()),
            }
        };
        let (min_y, height) = (self.dim.min_y(), self.dim.height());
        biome::with_block_buffer(height, |all| {
            biome::fill_block_biomes(pos.x, pos.z, min_y, height, self.seed, &near, all);
            for (i, of) in self.dim.section_range().zip(all.as_chunks().0) {
                ch.sections[i].biomes = super::pipeline::pack_section(Values::Each(of), |b| b as u16, super::chunk::BIOME_MIN_BITS);
            }
        });
    }

    /// The biomes of 4x4x4 blocks of a chunk that still has them.
    pub(super) fn cells_of(&self, c: &Compound) -> Option<NoiseBiomes> {
        sections(c).any(|s| s.get("noise_biomes").is_some()).then(|| self.saved_noise_biomes(c)).flatten()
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
