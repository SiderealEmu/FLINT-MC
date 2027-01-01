//! Far land goes to Java players with the borders of biomes only where something has a colour of them.
//!
//! Where two biomes meet, the border is frayed block by block, and that is a quarter of what a surface chunk
//! weighs (`high_air` has more on it). Java's game looks at biomes around the eyes of its player, who
//! is nowhere near a far chunk (its real one takes its place first), and where a block takes its colour from
//! them: grass, leaves, water, and up to 7 blocks beside it at the same height. So the layers of a far
//! chunk in which nothing of that kind can be seen take the biomes of the nearest layer that has some,
//! and a section without any has one biome.
//!
//! A layer counts for `ROOM` more above and below it: older versions have biomes in cubes and fray the
//! borders themselves, and the grass of the chunk next to this one is hardly ever at just the same height.
//!
//! Not for Bedrock: there a far chunk stays when its player comes near, and only blocks are told anew.

use super::chunk::{BIOME_MIN_BITS, Blocks, Chunk, Inside};
use crate::data::blocks::{flag, registry};
use std::sync::OnceLock;

/// How many layers above and below something with a colour of the biome keep theirs.
const ROOM: u32 = 4;

/// The blocks that Java's game gives a colour of the biome (its `BlockColors`), but for water.
const COLOURED: &[&str] = &[
    "grass_block", "short_grass", "tall_grass", "fern", "large_fern", "potted_fern", "bush", "pink_petals", "wildflowers", "oak_leaves",
    "jungle_leaves", "acacia_leaves", "dark_oak_leaves", "mangrove_leaves", "vine", "leaf_litter", "water_cauldron", "sugar_cane",
];

const TINTED: u8 = 1;
/// Water is in it: seen where it meets anything `OPEN`.
const WET: u8 = 2;
/// Neither water nor something nobody sees through.
const OPEN: u8 = 4;

/// What each state is of these.
fn kinds() -> &'static [u8] {
    static TABLE: OnceLock<Box<[u8]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let r = registry();
        let lava = r.block("lava").expect("lava");
        let mut t: Box<[u8]> = (0..r.state_count() as u16)
            .map(|s| match r.info(s) {
                i if i.has(flag::HAS_FLUID) && !(lava.base..lava.base + lava.state_count()).contains(&s) => WET,
                i if i.has(flag::SOLID_RENDER) => 0,
                _ => OPEN,
            })
            .collect();
        for name in COLOURED {
            let b = r.block(name).unwrap_or_else(|| panic!("no block {name}"));
            t[b.base as usize..][..b.state_count() as usize].iter_mut().for_each(|k| *k |= TINTED);
        }
        t
    })
}

/// A bit for each block of a section, by layer and z.
type Rows = [u16; 256];

/// Which blocks of a section are of this kind.
fn which(b: &Blocks, kind: u8) -> Option<Rows> {
    let (kinds, shown) = (kinds(), crate::data::java_blocks::shown_table());
    let mut rows = [0; 256];
    let is = |state: u16| kinds.get(shown.map_or(state, |t| t[state as usize]) as usize).is_some_and(|k| k & kind != 0);
    match b.which_beside(is, [0, 0], &mut rows) {
        Some(false) => None,
        Some(true) => Some([!0; 256]),
        None => Some(rows),
    }
}

/// The layers of a section with something in sight that has a colour of the biome, a bit each.
fn coloured(c: &Chunk, section: usize) -> u16 {
    let Some(s) = c.sections.get(section) else { return 0 };
    let layers = |rows: &Rows| rows.as_chunks::<16>().0.iter().enumerate().fold(0, |all, (y, l)| all | (l.iter().any(|&r| r != 0) as u16) << y);
    let mut seen = which(&s.blocks, TINTED).map_or(0, |r| layers(&r));
    if let Some(mut wet) = which(&s.blocks, WET) {
        let none = [0; 256];
        let open = which(&s.blocks, OPEN).unwrap_or(none);
        let below = section.checked_sub(1).and_then(|s| which(&c.sections[s].blocks, OPEN)).unwrap_or(none);
        let above = c.sections.get(section + 1).map_or(Some([!0; 256]), |s| which(&s.blocks, OPEN)).unwrap_or(none);
        for (i, w) in wet.iter_mut().enumerate() {
            let under = if i < 16 { below[240 + i] } else { open[i - 16] };
            let over = if i >= 240 { above[i - 240] } else { open[i + 16] };
            let north = if i & 15 == 0 { 0 } else { open[i - 1] };
            let south = if i & 15 == 15 { 0 } else { open[i + 1] };
            *w &= under | over | north | south | open[i] << 1 | open[i] >> 1;
        }
        seen |= layers(&wet);
    }
    seen
}

/// A section's biomes with only these layers as they are.
fn only(biomes: &Blocks, keep: u16) -> Blocks {
    if keep == 0 {
        return super::high_air::one(biomes);
    }
    let mut all = [0; 4096];
    let (palette, one) = biomes.compact_into(&mut all);
    if one {
        return Blocks::one(palette[0]);
    }
    for y in (0..16).filter(|y| keep >> y & 1 == 0) {
        let nearest = (0..16usize).filter(|k| keep >> k & 1 != 0).min_by_key(|k| k.abs_diff(y)).expect("a layer that stays");
        all.copy_within(nearest << 8..(nearest + 1) << 8, y << 8);
    }
    let (palette, idx) = Blocks::from_compact(palette, Some(all.to_vec()), BIOME_MIN_BITS).compact();
    Blocks::from_compact(palette, idx, BIOME_MIN_BITS)
}

/// A far chunk as it goes out to Java. `out`: as it goes out so far, if that is not as it is.
pub fn leave_out(c: &Chunk, mut out: Option<Chunk>) -> Option<Chunk> {
    let mut last = None;
    for s in c.dim.section_range().filter(|&s| s < c.sections.len()) {
        if !matches!(out.as_ref().unwrap_or(c).sections[s].biomes.look(), Inside::Many(..)) {
            continue;
        }
        // (Those of the section below are at hand if it was looked at.)
        let [below, here] = match last {
            Some((at, seen)) if at + 1 == s => seen,
            _ => [s.checked_sub(1).map_or(0, |s| coloured(c, s)), coloured(c, s)],
        };
        let above = coloured(c, s + 1);
        last = Some((s, [here, above]));
        let mut keep = below as u64 | (here as u64) << 16 | (above as u64) << 32;
        (0..ROOM).for_each(|_| keep |= keep << 1 | keep >> 1);
        let keep = (keep >> 16) as u16;
        if keep != !0 {
            let out = out.get_or_insert_with(|| c.clone());
            out.sections[s].biomes = only(&out.sections[s].biomes, keep);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::chunk::BLOCK_MIN_BITS;
    use super::*;
    use crate::data::blocks::registry;

    /// Hills, caves, lakes and trees at random in a chunk where biomes meet everywhere: all that is in sight and has a
    /// colour of the biome finds the same ones around it, and the packets are smaller.
    #[test]
    fn what_has_a_colour_keeps_it() {
        let state = |n: &str| registry().block(n).unwrap().default;
        let [air, stone, glass, water, lava, kelp] = ["air", "stone", "glass", "water", "lava", "kelp"].map(state);
        let coloured: Vec<u16> = COLOURED.iter().map(|n| state(n)).collect();
        let mut rng = fastrand::Rng::with_seed(24);
        let (mut left, mut looked) = (0, 0);
        for round in 0..60 {
            let mut c = Chunk::empty(0);
            let top = c.sections.len() as i32 * 16;
            let at = |x: i32, y: i32, z: i32| (((y & 15) << 8) | (z << 4) | x) as usize;
            let (ground, sea) = (rng.i32(20..top - 60), rng.i32(20..top - 60));
            for i in 0..256 {
                let (x, z) = (i & 15, i >> 4);
                let height = ground + (x * rng.i32(0..3) + z) / 2;
                for y in 0..height.max(sea) {
                    let v = if y < height { stone } else { water };
                    c.sections[y as usize >> 4].blocks.set(at(x, y, z), v, BLOCK_MIN_BITS);
                }
                if rng.u8(..4) == 0 {
                    c.sections[height as usize >> 4].blocks.set(at(x, height, z), coloured[rng.usize(..coloured.len())], BLOCK_MIN_BITS);
                }
            }
            for _ in 0..rng.usize(..12) {
                let (x, y, z) = (rng.i32(0..16), rng.i32(0..top), rng.i32(0..16));
                let v = [air, glass, water, lava, kelp, coloured[rng.usize(..coloured.len())]][rng.usize(..6)];
                c.sections[y as usize >> 4].blocks.set(at(x, y, z), v, BLOCK_MIN_BITS);
            }
            for s in c.sections.iter_mut() {
                (0..4096).for_each(|i| _ = s.biomes.set(i, (rng.u8(..3) == 0) as u16 + (round % 3 == 0 && rng.u8(..9) == 0) as u16, BIOME_MIN_BITS));
                s.recount();
            }
            let block = |x: i32, y: i32, z: i32| if (0..top).contains(&y) { c.sections[y as usize >> 4].blocks.get(at(x, y, z)) } else if y < 0 { stone } else { air };
            let within = |v: i32| (0..16).contains(&v);
            let out = leave_out(&c, None).unwrap_or_else(|| c.clone());
            for y in 0..top {
                let seen = (0..256).any(|i| {
                    let (x, z) = (i & 15, i >> 4);
                    let v = block(x, y, z);
                    let open = |[dx, dy, dz]: [i32; 3]| within(x + dx) && within(z + dz) && [air, glass, lava].iter().chain(&coloured).any(|&o| o == block(x + dx, y + dy, z + dz) && o != state("grass_block"));
                    v != air && coloured.contains(&v) || (v == water || v == kelp) && [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]].into_iter().any(open)
                });
                if seen {
                    looked += 1;
                    for y in (y - ROOM as i32).max(0)..=(y + ROOM as i32).min(top - 1) {
                        let of = |c: &Chunk| (0..256).map(|i| c.sections[y as usize >> 4].biomes.get(at(i & 15, y, i >> 4))).collect::<Vec<_>>();
                        assert_eq!(of(&out), of(&c), "round {round}, layer {y}");
                    }
                }
            }
            left += c.sections.iter().zip(out.sections.iter()).filter(|(a, b)| a.biomes.compact() != b.biomes.compact()).count();
            // (The blocks are the same ones.)
            assert!(c.sections.iter().zip(out.sections.iter()).all(|(a, b)| a.blocks.compact() == b.blocks.compact()));
            let len = |c: &Chunk| crate::world::encode::JavaChunk::build(c, 4, true, 0).spliced.deflated.len();
            assert!(len(&out) < len(&c), "round {round}");
        }
        assert!(left > 600 && looked > 300, "{left} {looked}");
    }
}
