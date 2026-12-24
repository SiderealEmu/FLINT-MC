//! Far terrain ("surface chunks"): what a chunk looks like from above, made straight from
//! the seed for players who are too far away to ever touch it.
//!
//! A surface chunk has the real terrain shape (the same final density and the same
//! aquifers the terrain step uses, so heights and water match the real chunk block for
//! block wherever no carver opens the surface) and the real surface blocks (the material
//! rules run on the top of each column). Below that it is plain stone: no caves, carvers
//! or ore veins. It is never part of the world: nothing ticks in it and it is never saved; the
//! real chunk replaces it when a player comes near.
//!
//! Only for dimensions seen from above (the overworld). Of the others `world::far` makes the whole land.

use super::aquifer::{AIR, Aquifer, SOLID};
use super::biome;
use super::material::State;
use super::router;
use super::layers::Layers;
use super::sampler::Ctx;
use super::terrain::{Generator, Proto};
use super::volume::Volume;
use crate::data::blocks::registry;

/// The generation steps that show from above: lakes, local modifications (rocks, ice
/// spikes, icebergs), surface structures, vegetation and the top layer (snow and ice).
/// Raw generation too: vanilla has nothing in it here, and what a pack puts there is land.
/// Left out: underground structures, strongholds, ores, underground decoration and springs.
/// (Structures of packs and plugins are built whatever their step: `structure::Def::shows`.)
pub const FAR_STEPS: u32 = 1 | 1 << 1 | 1 << 2 | 1 << 4 | 1 << 9 | 1 << 10;

/// How far below a column's top the material rules still run (deeper is stone).
const RULE_DEPTH: i32 = 8;
/// Biomes are worked out this far below the lowest block the rules look at, and this far
/// above the highest ground (trees and what snows on them).
const BIOME_BELOW: i32 = 16;
const BIOME_ABOVE: i32 = 64;

/// See `Generator::surface_band`.
struct Band {
    vol: Volume,
    density: Vec<f32>,
    tops: [i32; 256],
}

impl Generator {
    /// The highest solid block of each column of a chunk (index x + z * 16), as an index
    /// from the bottom of the noise, or -1 for a column with no solid block.
    pub fn surface_tops(&self, ctx: &mut Ctx, cx: i32, cz: i32) -> [i32; 256] {
        let band = self.surface_band(ctx, cx, cz);
        ctx.release(band.density);
        band.tops
    }

    /// The final density of a chunk in a band of heights around its surface, and each
    /// column's highest block with a positive density.
    ///
    /// The band is widened until every column has air at the band's top and a solid block
    /// inside it, and it reaches up to the sea wherever it starts below it. Solid blocks
    /// floating above an all-air band top are not seen.
    fn surface_band(&self, ctx: &mut Ctx, cx: i32, cz: i32) -> Band {
        let s = &self.settings;
        let (floor, ceil) = (s.min_y, s.min_y + s.height);
        let mut tops = [-1i32; 256];
        if s.height < 16 {
            return Band { vol: Volume::blocks(16, 0, 16, cx << 4, floor, cz << 4), density: Vec::new(), tops };
        }
        // Where the surface roughly is: the router's preliminary surface level.
        let grid = Volume::stepped(5, 1, 5, cx << 4, 0, cz << 4, 4, 1, 4);
        let mut est = ctx.acquire(grid.size());
        self.rs.router[router::SURFACE_LEVEL].sample_volume(ctx, &mut est, &grid);
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for &v in est.iter() {
            let v = super::mth::floor(v as f64);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        ctx.release(est);
        // Bands start and end on multiples of 16 from the noise floor (whole noise cells).
        let down = |y: i32| floor + (y.clamp(floor, ceil) - floor).div_euclid(16) * 16;
        let mut lo = down(lo - 16).min(ceil - 16);
        let mut hi = (down(hi + 24) + 16).clamp(lo + 16, ceil);
        if lo < s.sea_level {
            hi = hi.max((down(s.sea_level - 1) + 16).min(ceil));
        }
        loop {
            let vol = Volume::blocks(16, hi - lo, 16, cx << 4, lo, cz << 4);
            let mut density = ctx.acquire(vol.size());
            self.rs.router[router::FINAL_DENSITY].sample_volume(ctx, &mut density, &vol);
            let (mut up, mut more) = (false, false);
            for x in 0..16 {
                for z in 0..16 {
                    let col = &density[vol.index(x, 0, z)..vol.index(x, 0, z) + vol.size_y as usize];
                    up |= col[col.len() - 1] > 0.0;
                    let top = col.iter().rposition(|&d| d > 0.0);
                    more |= top.is_none();
                    tops[(x + z * 16) as usize] = top.map_or(-1, |y| lo + y as i32 - floor);
                }
            }
            let (new_lo, new_hi) = (if more { (lo - 32).max(floor) } else { lo }, if up { (hi + 32).min(ceil) } else { hi });
            if (new_lo, new_hi) == (lo, hi) {
                return Band { vol, density, tops };
            }
            ctx.release(density);
            (lo, hi) = (new_lo, new_hi);
        }
    }

    /// A surface chunk: see the module notes. The result is primed like a terrain chunk
    /// (heightmaps, biome palette), so features can decorate it.
    pub fn generate_far(&self, cx: i32, cz: i32) -> Proto {
        self.generate_far_shaped(cx, cz, None)
    }

    /// `generate_far` with the ground shaped around the structures that reach the chunk
    /// (`generate_shaped`'s beardifier).
    pub fn generate_far_shaped(&self, cx: i32, cz: i32, beardifier: Option<&dyn super::sampler::FieldSampler>) -> Proto {
        let s = &self.settings;
        let mut p = Proto::new(cx, cz, self.min_y, self.height);
        if s.height <= 0 {
            p.biomes = self.block_biomes(cx, cz);
        }
        if s.height > 0 {
            let mut ctx = Ctx::cached();
            ctx.beardifier = beardifier;
            let band = self.surface_band(&mut ctx, cx, cz);
            let tops = band.tops;
            // The band as column indexes: lo..lo + size.
            let (lo, size) = (band.vol.min_y - s.min_y, band.vol.size_y);
            // Water as the real chunk has it: the sea, dry land below sea level and the
            // stone walls between waters of different levels all come from the aquifer.
            let mut aquifer = Aquifer::new(&self.rs, &mut ctx, &band.vol, self.picker);
            let air_from = aquifer.air_from();
            let mut max_ys = [-1i32; 256];
            for z in 0..16 {
                for x in 0..16 {
                    let (bx, bz) = (band.vol.block_x(x), band.vol.block_z(z));
                    let from = band.vol.index(x, 0, z);
                    // Above the highest block with a positive density everything is air
                    // or what the aquifer puts there, and that is air from `air_from` up.
                    let top = tops[(x + z * 16) as usize];
                    let mut max_y = top;
                    for y in ((top - lo + 1).max(0)..size.min(air_from - band.vol.min_y)).rev() {
                        if aquifer.compute(&mut ctx, bx, band.vol.block_y(y), bz, band.density[from + y as usize] as f64) != AIR {
                            max_y = lo + y;
                            break;
                        }
                    }
                    max_ys[(x + z * 16) as usize] = max_y;
                }
            }
            let non_air = |x: i32, z: i32| max_ys[(x + z * 16) as usize];
            self.fill_far_biomes(&mut p, *tops.iter().min().unwrap(), *max_ys.iter().max().unwrap());
            let vol = Volume::blocks(16, 1, 16, cx << 4, s.min_y, cz << 4);
            let mut st = State::without_veins(&self.rules, &self.rs, vol);
            let stone = crate::data::generated::STONE;
            let eroded = registry().biome("eroded_badlands");
            let frozen = registry().biome("frozen_ocean");
            let deep_frozen = registry().biome("deep_frozen_ocean");
            let mut column = vec![AIR; s.height as usize];
            let no_updates = vec![false; s.height as usize];
            // What a section deep in the ground is made of: what is in the middle of it. A player
            // who comes near is told of each block that is another one in the real chunk
            // (`reveal`), and with stone alone that would be all of them where deepslate is.
            let deep = {
                let (x, z) = (8, 8);
                let to = (tops[(x + z * 16) as usize] - RULE_DEPTH).max(0);
                column.fill(AIR);
                column[..to as usize].fill(SOLID);
                self.fill_column(&mut p, &mut st, &mut ctx, &mut aquifer, &column, &no_updates, to - 1, x, z, 0, 0, None, None, 0);
                // (The rules take its top for the ground's own.)
                (0..(to - RULE_DEPTH + 7) / 16).map(|si| p.get(x, s.min_y + si * 16 + 8, z)).collect::<Vec<u16>>()
            };
            for x in 0..16 {
                let bx = (cx << 4) + x;
                for z in 0..16 {
                    let bz = (cz << 4) + z;
                    let top = tops[(x + z * 16) as usize];
                    // Rules run for the top of the column and for every block a lower
                    // neighbour leaves showing on its side; the rest is stone.
                    let lowest_side = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|&(dx, dz)| tops[((x + dx).clamp(0, 15) + (z + dz).clamp(0, 15) * 16) as usize]).min().unwrap();
                    let bottom = (top.min(lowest_side) - RULE_DEPTH).max(0);
                    column.fill(AIR);
                    column[..bottom.max(lo) as usize].fill(SOLID);
                    let from = band.vol.index(x, 0, z);
                    for y in bottom.max(lo)..=non_air(x, z) {
                        column[y as usize] = aquifer.compute(&mut ctx, bx, s.min_y + y, bz, band.density[from + (y - lo) as usize] as f64);
                    }
                    let mut top_index = non_air(x, z);
                    if top_index < 0 {
                        continue;
                    }
                    let grad_x = non_air((x + 1).min(15), z) - non_air((x - 1).max(0), z);
                    let grad_z = non_air(x, (z + 1).min(15)) - non_air(x, (z - 1).max(0));
                    let initial_height = s.min_y + top_index + 1;
                    let surface_biome = p.biome(x, initial_height, z);
                    if Some(surface_biome) == eroded {
                        self.rules.ext.eroded_badlands(&mut column, &mut top_index, s.min_y, bx, bz);
                    }
                    for y in 0..bottom {
                        let i = p.idx(x, s.min_y + y, z);
                        p.blocks.set(i, deep.get(y as usize / 16).copied().unwrap_or(stone));
                    }
                    self.fill_column(&mut p, &mut st, &mut ctx, &mut aquifer, &column, &no_updates, top_index, x, z, grad_x, grad_z, None, None, bottom);
                    if Some(surface_biome) == frozen || Some(surface_biome) == deep_frozen {
                        let min_surface = st.min_surface_level(&mut ctx);
                        let (min_y, max_y) = (p.min_y, p.min_y + p.height - 1);
                        let cell = std::cell::RefCell::new(&mut p);
                        self.rules.ext.frozen_ocean(min_surface, surface_biome, bx, bz, initial_height, &mut |y| cell.borrow().get(x, y, z), &mut |y, b| {
                            if y >= min_y && y <= max_y {
                                let mut p = cell.borrow_mut();
                                let i = p.idx(x, y, z);
                                p.blocks.set(i, b);
                            }
                        });
                    }
                }
            }
            ctx.release(band.density);
        }
        p.prime();
        // The palette from the block biomes alone (each section's first noise biome is
        // among them or belongs to layers that were not worked out).
        let first = p.biomes[0];
        p.collect_palette(|_| first);
        p
    }

    /// Block biomes of a surface chunk: worked out from a little below the lowest block
    /// the rules look at (`min_top`, a column index) to above the tallest tree on the
    /// highest ground (`max_top`), which is a third of the chunk or less. Above that nothing
    /// shows, and the highest layer worked out stands in. Below it a section has the biome of
    /// its middle: a Bedrock player who comes near is told of the caves there block by block,
    /// but not of biomes.
    fn fill_far_biomes(&self, p: &mut Proto, min_top: i32, max_top: i32) {
        let (min_y, height) = (self.min_y, self.height);
        let y0 = (((min_top - RULE_DEPTH).max(0) - BIOME_BELOW) & !15).clamp(0, height - 16);
        let y1 = ((max_top + 1 + BIOME_ABOVE + 15) & !15).clamp(y0 + 16, height);
        let (cx, cz) = (p.cx, p.cz);
        let (q0, q1) = (((min_y + y0) >> 2) - 1, ((min_y + y1) >> 2) + 1);
        let (from, to) = ((y0 * 256) as usize, (y1 * 256) as usize);
        p.biomes = biome::with_block_buffer(height, |all| {
            biome::fill_block_biomes(cx, cz, min_y + y0, y1 - y0, self.seed, &|dx, dz| self.noise_biomes_within(cx + dx, cz + dz, q0, q1), &mut all[from..to]);
            let deep = self.source.column(&self.rs, [(cx << 4) + 8, min_y + 8, (cz << 4) + 8], 16, y0 / 16);
            for (section, biome) in all[..from].chunks_mut(4096).zip(deep) {
                section.fill(biome);
            }
            let (rest, above) = all.split_at_mut(to);
            for layer in above.chunks_mut(256) {
                layer.copy_from_slice(&rest[to - 256..]);
            }
            Layers::from_slice(all)
        });
    }

    /// The features that show from above, for the centre of a 3x3 of surface chunks (the
    /// `decorate` of far terrain). Trees and plants are the real kinds in the real numbers,
    /// and most stand where the real chunk has them. Not all: a tree that reads a block the
    /// surface chunk does not have (an ore blob or a cave just under the ground) can come
    /// out differently, and the trees placed after it in that chunk then move too.
    ///
    /// `structures`: the centre chunk's structure references, as for `decorate`. The
    /// structures of the steps that run are built: villages, outposts, temples, shipwrecks
    /// and the like, not mineshafts or strongholds; and all of packs' and plugins' own.
    pub fn decorate_far(&self, chunks: Vec<&mut Proto>, structures: Option<&[(usize, Vec<super::structure::Shared>)]>) {
        self.decorate_steps(chunks, structures, FAR_STEPS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::Source;

    /// The band search finds the same column tops as a scan of the whole chunk's density.
    #[test]
    fn tops_match_full_density() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let s = &g.settings;
        for (cx, cz) in [(6, -2), (0, 0), (-140, 30), (37, 112), (-5, 1774), (1000, -2000), (300, 300), (-70, -900)] {
            let vol = Volume::blocks(16, s.height, 16, cx << 4, s.min_y, cz << 4);
            let mut full = vec![0f32; vol.size()];
            g.rs.router[router::FINAL_DENSITY].sample_volume(&mut Ctx::cached(), &mut full, &vol);
            let tops = g.surface_tops(&mut Ctx::cached(), cx, cz);
            for x in 0..16 {
                for z in 0..16 {
                    let want = (0..s.height).rev().find(|&y| full[vol.index(x, y, z)] > 0.0).unwrap_or(-1);
                    assert_eq!(tops[(x + z * 16) as usize], want, "chunk {cx},{cz} column {x},{z}");
                }
            }
        }
    }

    /// Noise biomes worked out for some layers only are the full chunk's on those layers,
    /// also after being widened, and a surface chunk's block biomes are the real chunk's
    /// from below its lowest ground to above its highest.
    #[test]
    fn biomes_around_the_surface_are_the_real_ones() {
        let src = || Source::MultiNoise(biome::preset("overworld").unwrap());
        let g = Generator::new("overworld", src(), 12345, -64, 384).unwrap();
        let far = Generator::new("overworld", src(), 12345, -64, 384).unwrap();
        for (cx, cz) in [(6, -2), (0, 0), (211, 350), (-140, 30), (37, 112), (-640, 95), (1000, -2000), (300, 300)] {
            let full = g.noise_biomes(cx, cz);
            for (q0, q1) in [(4, 12), (0, 16), (-8, 20), (30, 34), (-16, 80)] {
                let part = far.noise_biomes_within(cx, cz, q0, q1);
                let (h0, h1) = part.layers();
                assert!(h0 <= q0.max(-16) && q1.min(80) <= h1, "chunk {cx},{cz}: layers {h0}..{h1} for {q0}..{q1}");
                for qy in h0..h1 {
                    for i in 0..16 {
                        assert_eq!(part.get(i & 3, qy, i >> 2), full.get(i & 3, qy, i >> 2), "chunk {cx},{cz} quart {},{qy},{}", i & 3, i >> 2);
                    }
                }
            }
        }
        let far = Generator::new("overworld", src(), 12345, -64, 384).unwrap();
        let mut same = 0;
        for (cx, cz) in [(6, -2), (211, 350), (-640, 95), (37, 112), (1000, -2000)] {
            let p = far.generate_far(cx, cz);
            let mut want = vec![0; p.biomes.len()];
            biome::fill_block_biomes(cx, cz, -64, 384, 12345, &|dx, dz| g.noise_biomes(cx + dx, cz + dz), &mut want);
            let tops = far.surface_tops(&mut Ctx::cached(), cx, cz);
            let (lo, hi) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
            for y in (lo - RULE_DEPTH - BIOME_BELOW).max(0)..(hi.max(63 + 64) + BIOME_ABOVE).min(384) {
                let at = (y * 256) as usize;
                assert!((at..at + 256).all(|i| p.biomes[i] == want[i]), "chunk {cx},{cz} layer {y}");
                same += 1;
            }
            // Further down each section has the biome of its middle.
            let full = g.noise_biomes(cx, cz);
            for y in (0..((lo - RULE_DEPTH).max(0) - BIOME_BELOW) & !15).step_by(16) {
                assert_eq!(p.biomes[(y * 256) as usize], full.get(2, (y - 64 + 8) >> 2, 2), "chunk {cx},{cz} section from layer {y}");
            }
        }
        assert!(same > 400, "only {same} layers compared");
    }

    /// From `Aquifer::air_from` up, the aquifer leaves every block without density as air.
    #[test]
    fn aquifer_air_bound_holds() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let mut checked = 0;
        for (cx, cz) in [(6, -2), (0, 0), (211, 350), (-140, 30), (37, 112), (-640, 95), (1000, -2000), (300, 300)] {
            let mut ctx = Ctx::cached();
            let band = g.surface_band(&mut ctx, cx, cz);
            let mut aquifer = Aquifer::new(&g.rs, &mut ctx, &band.vol, g.picker);
            let air_from = aquifer.air_from();
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..band.vol.size_y {
                        let (by, d) = (band.vol.block_y(y), band.density[band.vol.index(x, y, z)]);
                        if by >= air_from && d <= 0.0 {
                            assert_eq!(aquifer.compute(&mut ctx, band.vol.block_x(x), by, band.vol.block_z(z), d as f64), AIR, "chunk {cx},{cz} at {x},{by},{z}");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000, "only {checked} blocks checked");
    }
}
