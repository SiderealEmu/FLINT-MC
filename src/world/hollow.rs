//! What of a saved chunk can be seen by someone far away.
//!
//! Most of a chunk's packet is caves, ores and stone that nobody sees from a hundred blocks
//! off. `hollow` puts plain stone in the place of every block that cannot be seen from
//! outside: a real chunk is then sent to far players about as small as a surface chunk
//! (`worldgen::far`), and their games have as little to draw. All that daylight reaches stays,
//! and what is right behind it: walls, roofs, rooms with windows, the mouths of caves.

use super::chunk::{Blocks, Chunk, Inside, Light};
use crate::data::blocks::{flag, registry};
use crate::data::generated::STONE;

/// A bit for each block of a layer, by z and then x.
pub(super) type Layer = [u16; 16];

/// How far below the lowest place in the chunk that sees daylight the blocks at its sides
/// stay. What is beside them is in the next chunk, and may be open.
const SIDES_BELOW: usize = 16;

/// Whether light can pass a block, and whether there is water or lava in it.
pub(super) fn clear(state: u16) -> (bool, bool) {
    let i = registry().info(state);
    (!i.has(flag::SOLID_RENDER), i.has(flag::HAS_FLUID))
}

/// Put stone (deep down, deepslate) where nobody outside can see. The chunk is only good to be
/// looked at after this.
pub fn hollow(c: &mut Chunk) {
    // What the game does with a chunk is of no use here, and can be larger than its blocks.
    c.extra = Default::default();
    c.missing = None;
    let Some(seen) = seen(c, true) else { return };
    let deepslate = registry().block("deepslate").map_or(STONE, |b| b.default);
    for (si, keep) in seen.chunks_exact(16).enumerate() {
        if keep.iter().flatten().all(|&r| r == !0) {
            continue;
        }
        let s = &mut c.sections[si];
        let (palette, idx) = s.blocks.compact();
        let of = |state: u16| {
            let at = palette.iter().position(|&v| v == state)? as u16;
            Some(idx.as_ref().map_or(4096, |v| v.iter().filter(|&&i| i == at).count()))
        };
        let ground = if of(deepslate) > of(STONE) { deepslate } else { STONE };
        if keep.iter().flatten().all(|&r| r == 0) {
            s.blocks = Blocks::one(ground);
            // (The borders of biomes are ragged and take more room than all that is seen. The one
            // in the middle does for the fog and the sounds of who comes and digs down.)
            s.biomes = Blocks::one(s.biomes.get(8 << 8 | 8 << 4 | 8));
            for l in [&mut c.sky[si + 1], &mut c.block_light[si + 1]] {
                *l = Light::one(0);
            }
        } else {
            for (dy, layer) in keep.iter().enumerate() {
                for (z, row) in layer.iter().enumerate() {
                    let mut hidden = !row;
                    while hidden != 0 {
                        let x = hidden.trailing_zeros() as usize;
                        hidden &= hidden - 1;
                        s.blocks.set(dy << 8 | z << 4 | x, ground, super::chunk::BLOCK_MIN_BITS);
                    }
                }
            }
            let (palette, idx) = s.blocks.compact();
            s.blocks = Blocks::from_compact(palette, idx, super::chunk::BLOCK_MIN_BITS);
        }
        s.recount();
    }
    c.block_entities.retain(|&key, _| {
        let (y, z, x) = ((key >> 8) as usize, (key >> 4 & 15) as usize, key & 15);
        seen.get(y).is_some_and(|l| l[z] >> x & 1 != 0)
    });
}

/// Whether somebody outside can see into a block: daylight is in it, or it is water deep down with nothing but
/// water above it until there is daylight. (Most water without any is in caves.)
pub(super) fn open(c: &Chunk, si: usize, i: usize) -> bool {
    let lit = |si: usize, i: usize| c.sky[si + 1].get(i) > 0;
    let (see_through, fluid) = clear(c.sections[si].blocks.get(i));
    if !see_through || lit(si, i) || !fluid {
        return see_through && lit(si, i);
    }
    let above = (si * 16 + (i >> 8) + 1..c.sections.len() * 16).map(|y| (y >> 4, (y & 15) << 8 | i & 255));
    for (si, i) in above {
        if !clear(c.sections[si].blocks.get(i)).0 {
            return false;
        }
        if lit(si, i) {
            return true;
        }
    }
    false
}

/// What someone outside can see of a chunk: all that daylight reaches, and what is right behind
/// it. `sides`: with all that may be seen from the chunks beside it. None: that cannot be said, as it
/// has no daylight.
pub(super) fn seen(c: &Chunk, sides: bool) -> Option<Vec<Layer>> {
    if !c.dim.has_skylight() {
        return None;
    }
    let n = c.sections.len();
    // Which blocks daylight is in, and which hold water or lava.
    let mut open: Vec<Layer> = vec![[0; 16]; n * 16];
    let mut wet: Vec<Layer> = vec![[0; 16]; n * 16];
    for (si, s) in c.sections.iter().enumerate() {
        let sky = &c.sky[si + 1];
        if let (Inside::One(v), Some(l)) = (s.blocks.look(), sky.uniform()) {
            let (clear, fluid) = clear(v);
            open[si * 16..][..16].fill([if clear && l > 0 { !0 } else { 0 }; 16]);
            wet[si * 16..][..16].fill([if clear && fluid { !0 } else { 0 }; 16]);
            continue;
        }
        let (palette, idx) = s.blocks.compact();
        let kinds: Vec<(bool, bool)> = palette.iter().map(|&v| clear(v)).collect();
        for i in 0..4096 {
            let (clear, fluid) = kinds[idx.as_ref().map_or(0, |v| v[i]) as usize];
            if clear {
                let (y, z, bit) = (si * 16 + (i >> 8), i >> 4 & 15, 1u16 << (i & 15));
                if sky.get(i) > 0 {
                    open[y][z] |= bit;
                } else if fluid {
                    wet[y][z] |= bit;
                }
            }
        }
    }
    let lowest = open.iter().position(|l| l.iter().any(|&r| r != 0))?;
    let sides_from = lowest.saturating_sub(SIDES_BELOW);
    // The sea is deeper than daylight reaches, and clear: down to its floor it counts as lit.
    for y in (0..n * 16 - 1).rev() {
        for z in 0..16 {
            open[y][z] |= wet[y][z] & open[y + 1][z];
        }
    }
    let none = [0; 16];
    let around = |y: usize| {
        let l = &open[y];
        let (below, above) = (if y > 0 { &open[y - 1] } else { &none }, open.get(y + 1).unwrap_or(&none));
        std::array::from_fn(|z| {
            let beside = if z > 0 { l[z - 1] } else { 0 } | if z < 15 { l[z + 1] } else { 0 };
            let side = if !sides || y < sides_from {
                0
            } else if z == 0 || z == 15 {
                !0
            } else {
                0x8001
            };
            l[z] | l[z] << 1 | l[z] >> 1 | beside | below[z] | above[z] | side
        })
    };
    Some((0..n * 16).map(around).collect())
}

#[cfg(test)]
mod tests {
    use super::super::light;
    use super::*;
    use crate::data::blocks::registry;

    fn state(name: &str) -> u16 {
        registry().block(name).expect("a block").default
    }

    /// A chunk of stone up to layer 63, lit.
    fn ground() -> Chunk {
        let mut c = Chunk::empty(0);
        for y in 0..64 {
            for i in 0..256 {
                c.set(i & 15, y, i >> 4, if y == 63 { state("grass_block") } else { state("diorite") });
            }
        }
        c
    }

    fn done(mut c: Chunk) -> (Chunk, Chunk) {
        c.recompute_heightmaps();
        light::relight_chunk_standalone(&mut c);
        let before = c.clone();
        hollow(&mut c);
        (before, c)
    }

    /// The ground, a house with a window and a tower at the edge of the chunk are all there;
    /// what is in the ground and in the closed room is not.
    #[test]
    fn what_is_seen_stays() {
        let mut c = ground();
        let (brick, glass, gold) = (state("bricks"), state("glass"), state("gold_block"));
        // Two rooms of 5 x 5 x 5, the second one with a window.
        for (x0, window) in [(2, false), (9, true)] {
            for i in 0..125 {
                let (x, y, z) = (i % 5, i / 25, i / 5 % 5);
                let wall = [x, y, z].iter().any(|v| *v == 0 || *v == 4);
                if wall {
                    c.set(x0 + x, 64 + y, 4 + z, brick);
                }
            }
            c.set(x0 + 2, 65, 6, gold);
            if window {
                c.set(x0 + 2, 66, 4, glass);
            }
        }
        // A tower right at the side, a cave and an ore deep down.
        for y in 64..120 {
            c.set(15, y, 0, brick);
        }
        for x in 4..9 {
            c.set(x, 20, 7, 0);
        }
        c.set(5, 19, 7, gold);
        let (before, after) = done(c);
        for y in 0..200 {
            for i in 0..256 {
                let (x, z) = (i & 15, i >> 4);
                let (was, is) = (before.get(x, y, z), after.get(x, y, z));
                assert!(was == is || is == STONE, "{x} {y} {z}: {was} became {is}");
                if y >= 63 && was != is {
                    let (closed, under_the_gold) = ((3..=5).contains(&x) && (5..=7).contains(&z) && y <= 67, (x, y, z) == (11, 64, 6));
                    assert!(closed || under_the_gold || y == 63, "{x} {y} {z} is gone");
                }
            }
        }
        assert_eq!(after.get(2, 66, 6), brick, "the closed house's wall");
        assert_eq!(after.get(4, 65, 6), STONE, "what is in the closed house");
        assert_eq!(after.get(11, 65, 6), gold, "what is behind the window");
        assert_eq!((after.get(5, 19, 7), after.get(5, 20, 7)), (STONE, STONE), "the cave");
        assert_eq!(after.heightmaps, before.heightmaps);
    }

    /// The sea floor stays, however dark it is down there, and water in a cave does not.
    #[test]
    fn the_sea_stays() {
        let mut c = Chunk::empty(0);
        for i in 0..256 {
            for y in 0..100 {
                c.set(i & 15, y, i >> 4, state(if y < 40 { "gravel" } else { "water" }));
            }
        }
        c.set(8, 20, 8, state("water"));
        let (before, after) = done(c);
        for y in 39..100 {
            assert_eq!(after.get(8, y, 8), before.get(8, y, 8), "layer {y}");
        }
        assert_eq!(after.get(8, 20, 8), STONE);
    }
}
