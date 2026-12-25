//! What plugins read of the world that needs no turn of the game: whole chunks, what is saved, what
//! things are called. Their jobs ask from other threads (`plugin::jobs`), so nothing here may
//! touch the simulation.

use super::plugin_languages;
use super::plugins::{game_dim, state_string};
use crate::data::blocks::registry;
use crate::game::game_stack;
use crate::game::map;
use crate::plugin::{self as pl, jobs::Reads};
use crate::world::{ChunkPos, Worlds};
use std::collections::HashMap;

impl Reads for Worlds {
    fn read_chunk(&self, at: pl::ChunkPos) -> Option<pl::ChunkBlocks> {
        let chunk = self.saved(game_dim(at.dimension))?.peek_chunk(ChunkPos { x: at.x, z: at.z })?;
        Some(chunk_blocks(&chunk))
    }

    fn look_from_afar(&self, dimension: pl::Dimension, chunks: &[pl::ChunkPos], step: u32, stopped: &dyn Fn() -> bool) -> Result<Vec<pl::ChunkBlocks>, String> {
        let world = self.saved(game_dim(dimension)).ok_or("there is no such dimension")?;
        let at: Vec<ChunkPos> = chunks.iter().map(|c| ChunkPos { x: c.x, z: c.z }).collect();
        Ok(world.look_from_farther(&at, step.trailing_zeros(), stopped)?.iter().map(|c| chunk_blocks(c)).collect())
    }

    fn saved_regions(&self, dimension: pl::Dimension) -> Vec<(i32, i32)> {
        self.saved(game_dim(dimension)).map_or_else(Vec::new, |w| w.saved_regions())
    }

    fn saved_chunks(&self, dimension: pl::Dimension, region_x: i32, region_z: i32) -> Vec<pl::ChunkPos> {
        let Some(w) = self.saved(game_dim(dimension)) else { return Vec::new() };
        w.saved_chunks(region_x, region_z).into_iter().map(|p| pl::ChunkPos { dimension, x: p.x, z: p.z }).collect()
    }

    fn changed_chunks(&self, dimension: pl::Dimension, since: u64) -> pl::ChunkChanges {
        let (upto, list) = Worlds::changed_chunks(self, game_dim(dimension), since);
        pl::ChunkChanges { upto, chunks: list.into_iter().map(|p| pl::ChunkPos { dimension, x: p.x, z: p.z }).collect() }
    }

    fn name_of(&self, what: pl::Named, id: &str, language: &str) -> String {
        plugin_languages::name_of(what, id).to_legacy_in(language)
    }

    fn stack_name(&self, item: &pl::ItemStack, language: &str) -> String {
        game_stack(item).map_or_else(|_| item.id.clone(), |s| super::commands::select::item_name(&s).to_legacy_in(language))
    }
}

/// A chunk as plugins get it whole (`read-chunk`).
fn chunk_blocks(c: &crate::world::chunk::Chunk) -> pl::ChunkBlocks {
    use crate::world::chunk::{HM_WORLD_SURFACE, Inside};
    let first = c.dim.first_section();
    let end = c.highest_non_empty_section().map_or(first, |s| s + 1).max(first);
    let count = (end - first) * 4096;
    let mut states: Vec<u16> = Vec::new();
    let mut place: HashMap<u16, u16> = HashMap::new();
    let mut number = |s: u16| {
        *place.entry(s).or_insert_with(|| {
            states.push(s);
            (states.len() - 1) as u16
        })
    };
    let mut blocks: Vec<u16> = vec![0; count];
    let mut light: Vec<u8> = Vec::with_capacity(count);
    for (s, out) in (first..end).zip(blocks.as_chunks_mut::<4096>().0) {
        match c.sections[s].blocks.look() {
            Inside::One(v) => out.fill(number(v)),
            Inside::Many(palette, idx) => {
                // (A section may name states that are in none of its places any more.)
                let mut numbers = vec![u16::MAX; palette.len()];
                idx.unpack(out);
                for b in out {
                    let (state, n) = (palette[*b as usize], &mut numbers[*b as usize]);
                    if *n == u16::MAX {
                        *n = number(state);
                    }
                    *b = *n;
                }
            }
        }
        // Light sections start one below the world's.
        let (sky, glow) = (&c.sky[s + 1], &c.block_light[s + 1]);
        match (sky.uniform(), glow.uniform()) {
            (Some(sky), Some(glow)) => light.resize(light.len() + 4096, sky << 4 | glow),
            // (Two of a kind in each byte.)
            _ => {
                let from = light.len();
                light.resize(from + 4096, 0);
                let two = light[from..].as_chunks_mut::<2>().0.iter_mut();
                two.zip(sky.levels().iter().zip(&glow.levels())).for_each(|(two, (sky, glow))| *two = [sky << 4 | glow & 15, sky & 0xf0 | glow >> 4]);
            }
        }
    }
    let bottom = c.dim.min_y();
    let surface: Vec<i32> = (0..256).map(|i| (c.top(HM_WORLD_SURFACE, i & 15, i >> 4) - 1).max(bottom - 1)).collect();
    let mut seen: Vec<u8> = Vec::new();
    let surface_biomes = (0..256)
        .map(|i| {
            let b = c.biome(i & 15, surface[i as usize], i >> 4);
            seen.iter().position(|s| *s == b).unwrap_or_else(|| {
                seen.push(b);
                seen.len() - 1
            }) as u8
        })
        .collect();
    pl::ChunkBlocks {
        min_y: bottom,
        palette: states.iter().map(|s| state_string(*s)).collect(),
        map_colors: states.iter().map(|s| map::plain_rgb(*s)).collect(),
        blocks,
        light,
        surface,
        biomes: seen.iter().map(|b| crate::data::start_files::full(registry().biomes.get(*b as usize).map_or("plains", |b| b.0))).collect(),
        surface_biomes,
    }
}
