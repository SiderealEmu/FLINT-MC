//! High in the air, chunks are sent to Java players with one biome where several meet.
//!
//! Where two biomes meet, the border is frayed block by block from the bottom of the world to its
//! top, and frayed borders do not pack: they are a quarter of what chunks weigh, and half of that is
//! in the air above the land. Java's game looks at biomes in two places only:
//!
//! - Around the eyes of its player: the sky, fog, rain, music, sparks in the air (up to 32 blocks
//!   away) and what F3 says.
//! - Where a block takes its colour from them (grass, leaves, water), and up to 7 blocks beside it,
//!   at the same height.
//!
//! So the sections more than `ROOM` above the highest one with blocks in it go out with one biome
//! each. Before anything of that can be noticed, a client is told what is there (`chunks_biomes`,
//! as `/fillbiome` does): when its player comes near ([`HighAir::around`]), and when it is to have
//! blocks up there or beside it ([`HighAir::beside`], [`HighAir::meet`]). That packet names all of a
//! chunk's sections, so what is still far above goes out with one biome in there too, until the client
//! has to be told of the same chunk again: then it hears of all.
//!
//! The game itself knows nothing of this: only what is sent is another. (What moves through the air
//! and has a colour of the land, as a falling block of grass, takes that of the chunk's one biome
//! there, for those who see it from afar.)

use super::chunk::{Blocks, Chunk, Inside};
use super::{ChunkPos, World, min_y};
use rustc_hash::FxHashMap;
use std::sync::atomic::Ordering;

/// How many sections above the highest with blocks in it are left as they are: who walks about on the
/// land is not near anything that is not.
const ROOM: usize = 4;
/// From how far below a player's eyes are near it, in blocks: 32 are looked at, and it takes a moment
/// until they hear of it.
const BELOW: i32 = 40;
/// The same for the sides, in chunks: at least 32 blocks.
const BESIDE: i32 = 3;
/// How far beside a block its colour comes from (the most a player can set).
const BLEND: i32 = 7;
/// And how far above it, for older versions: their biomes are cubes, and they fray the borders themselves.
const ABOVE: i32 = 8;
/// A client that is told of the biomes in a chunk hears of so much more than it needs just then, in blocks: who walks
/// up a mountain is not to be told twice.
const AHEAD: i32 = 40;

/// In place of a height: nothing is left out.
pub const NOWHERE: i32 = i32::MAX;

/// The first section of a chunk that goes out with one biome in place of several, if any does.
fn first(c: &Chunk) -> Option<usize> {
    let from = c.highest_non_empty_section().map_or(0, |s| s + 1 + ROOM);
    let end = c.dim.section_range().end.min(c.sections.len());
    (from..end).find(|&s| matches!(c.sections[s].biomes.look(), Inside::Many(..))).map(|_| from)
}

/// A chunk with one biome in place of several in each section high in the air, and from which height
/// on. `out`: the chunk as it goes out so far, if that is not as it is.
pub fn leave_out(c: &Chunk, out: Option<Chunk>) -> (Option<Chunk>, i32) {
    let Some(from) = first(c) else { return (out, NOWHERE) };
    let mut out = out.unwrap_or_else(|| c.clone());
    for s in from..c.sections.len() {
        if let Inside::Many(..) = c.sections[s].biomes.look() {
            out.sections[s].biomes = one(&c.sections[s].biomes);
        }
    }
    (Some(out), min_y() + from as i32 * 16)
}

/// A chunk's biomes as `chunks_biomes` carries them, with one biome in place of several from this height on,
/// and from which height on some are left out now ([`NOWHERE`]: none are).
pub fn biomes_up_to(c: &Chunk, from: i32) -> (Vec<u8>, i32) {
    let range = c.dim.section_range();
    let of = |s: &usize| (min_y() + *s as i32 * 16) >= from && matches!(c.sections[*s].biomes.look(), Inside::Many(..));
    let first = range.clone().find(of);
    let mut out = Vec::with_capacity(512);
    for s in range {
        if of(&s) {
            super::encode::write_java_biomes(&mut out, &one(&c.sections[s].biomes));
        } else {
            super::encode::write_java_biomes(&mut out, &c.sections[s].biomes);
        }
    }
    (out, first.map_or(NOWHERE, |_| from))
}

/// One biome in place of several. (Any of them will do: the one in the middle is likely to be that of the
/// sections beside it.)
fn one(biomes: &Blocks) -> Blocks {
    Blocks::one(biomes.get(8 << 8 | 8 << 4 | 8))
}

impl World {
    /// What a Java client is told of the biomes in a chunk it has ([`biomes_up_to`]).
    pub fn biomes_told(&self, pos: ChunkPos, from: i32) -> Option<(Vec<u8>, i32)> {
        self.glance(pos).map(|c| biomes_up_to(&c, from))
    }

    /// Send one biome in place of several high in the air from now on, or no more.
    pub fn plain_high_air(&self, on: bool) {
        self.plain_air.store(on, Ordering::Relaxed);
    }

    pub fn has_plain_air(&self) -> bool {
        self.plain_air.load(Ordering::Relaxed)
    }

    /// The height a chunk's blocks end at. None: it is not at hand.
    fn top(&self, pos: ChunkPos) -> Option<i32> {
        self.glance(pos).map(|c| min_y() + c.highest_non_empty_section().map_or(0, |s| s as i32 + 1) * 16)
    }
}

/// What a client was told of the biomes high in the air.
pub struct HighAir {
    /// The chunks it has in which they are not all there.
    plain: FxHashMap<ChunkPos, Plain>,
    /// None of them begins lower than this.
    lowest: i32,
    /// Where its player's eyes were at the last look around: the chunk, and eighths of a block's height.
    at: Option<[i32; 3]>,
    /// The same, also when some of what is around them is new.
    eyes: [i32; 3],
}

#[derive(Clone, Copy)]
struct Plain {
    /// From which height on.
    from: i32,
    /// It was told of some since it got the chunk.
    told: bool,
}

/// A chunk in which a client is to be told of the biomes, up to which height ([`NOWHERE`]: all).
pub type Tell = (ChunkPos, i32);

impl Default for HighAir {
    fn default() -> Self {
        Self { plain: FxHashMap::default(), lowest: NOWHERE, at: None, eyes: [0; 3] }
    }
}

impl HighAir {
    /// The client gets this chunk, with one biome in place of several from height `from` on.
    pub fn sent(&mut self, pos: ChunkPos, from: i32) {
        if from == NOWHERE {
            self.plain.remove(&pos);
            return;
        }
        self.plain.insert(pos, Plain { from, told: false });
        self.lowest = self.lowest.min(from);
        if self.at.is_some_and(|a| (a[0] - pos.x).abs() <= BESIDE && (a[2] - pos.z).abs() <= BESIDE) {
            self.at = None;
        }
    }

    /// The client has the chunk no more.
    pub fn gone(&mut self, pos: ChunkPos) {
        self.plain.remove(&pos);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The client has got the chunk at `pos`, and has those beside it that `has` says: in which of them
    /// it needs all biomes, as the other one has blocks that high.
    pub fn meet(&mut self, world: &World, pos: ChunkPos, has: impl Fn(&ChunkPos) -> bool) -> Vec<Tell> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let beside = |p: ChunkPos| around(p, 1).filter(move |n| *n != p);
        // (Up to there it needs to know them because of a chunk.)
        let needs = |n: ChunkPos| world.top(n).map_or(NOWHERE, |t| t + ABOVE);
        let mut out = Vec::new();
        if let Some(&Plain { from, .. }) = self.plain.get(&pos)
            && beside(pos).any(|n| has(&n) && needs(n) > from)
        {
            out.push(pos);
        }
        if beside(pos).any(|n| self.plain.contains_key(&n)) {
            let need = needs(pos);
            out.extend(beside(pos).filter(|n| self.plain.get(n).is_some_and(|p| need > p.from)));
        }
        // (One beside it that is not at hand may be as high as can be.)
        let all = |p: ChunkPos| if beside(p).any(|n| has(&n) && world.top(n).is_none()) { NOWHERE } else { 0 };
        let out = out.into_iter().map(|p| (p, all(p))).collect();
        self.told(world, out)
    }

    /// In which chunks it needs all biomes now that its player's eyes are here.
    pub fn around(&mut self, world: &World, eyes: [f64; 3]) -> Vec<Tell> {
        let [x, y, z] = eyes.map(|v| v.floor() as i32);
        let at = [x >> 4, y >> 3, z >> 4];
        self.eyes = at;
        // (It is the one question who walks on the land is ever asked.)
        if y + BELOW < self.lowest || self.plain.is_empty() {
            return Vec::new();
        }
        if self.at.replace(at) == Some(at) {
            return Vec::new();
        }
        // (As if they were at the top of those eight blocks.)
        let need = (y | 7) + BELOW + 1;
        let near = around(ChunkPos { x: at[0], z: at[2] }, BESIDE).filter(|p| self.plain.get(p).is_some_and(|p| need > p.from)).map(|p| (p, need)).collect();
        self.told(world, near)
    }

    /// In which chunks it needs all biomes before it is told of blocks at these places.
    pub fn beside(&mut self, world: &World, places: impl IntoIterator<Item = [i32; 3]>) -> Vec<Tell> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<Tell> = Vec::new();
        for [x, y, z] in places.into_iter().filter(|p| p[1] + ABOVE >= self.lowest) {
            let (lo, hi) = (ChunkPos::of_block(x - BLEND, z - BLEND), ChunkPos::of_block(x + BLEND, z + BLEND));
            for p in (lo.z..=hi.z).flat_map(|z| (lo.x..=hi.x).map(move |x| ChunkPos { x, z })) {
                let need = y + ABOVE + 1;
                if self.plain.get(&p).is_some_and(|p| need > p.from) {
                    match out.iter_mut().find(|t| t.0 == p) {
                        Some(t) => t.1 = t.1.max(need),
                        None => out.push((p, need)),
                    }
                }
            }
        }
        self.told(world, out)
    }

    /// It is told of these, up to the heights it needs at least: how far, then.
    fn told(&mut self, world: &World, mut list: Vec<Tell>) -> Vec<Tell> {
        let [ex, ey, ez] = self.eyes;
        for (p, to) in &mut list {
            let Some(was) = self.plain.get_mut(p) else { continue };
            // (What it needs for another reason, or will as soon as it has the chunks around: once is enough.)
            let tops = around(*p, 1).filter(|n| n != p).filter_map(|n| world.top(n)).map(|t| t + ABOVE);
            let near = (ex - p.x).abs() <= BESIDE + 1 && (ez - p.z).abs() <= BESIDE + 1;
            *to = tops.chain(near.then_some(ey * 8 + 8 + BELOW)).fold(*to, i32::max);
            // (To whole sections. Who comes higher yet goes on climbing, or builds a tower.)
            *to = if was.told || *to > NOWHERE - AHEAD - 16 { NOWHERE } else { (*to + AHEAD + 15) & !15 };
            if *to == NOWHERE {
                self.plain.remove(p);
            } else {
                *was = Plain { from: *to, told: true };
            }
        }
        if !list.is_empty() {
            self.lowest = self.plain.values().map(|p| p.from).min().unwrap_or(NOWHERE);
        }
        list
    }

    /// All there was to tell of in this chunk was told ([`biomes_up_to`]).
    pub fn all_told(&mut self, pos: ChunkPos) {
        self.plain.remove(&pos);
    }
}

/// The chunks at most so far away.
fn around(p: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos { x: p.x + dx, z: p.z + dz }))
}

#[cfg(test)]
mod tests {
    use super::super::GenOptions;
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// What a client knows of the biomes, and where it looks at them.
    #[derive(Default)]
    struct Client {
        chunks: HashMap<ChunkPos, Chunk>,
        blocks: HashSet<[i32; 3]>,
        air: HighAir,
        told: usize,
        of: HashSet<ChunkPos>,
        /// Sections of which it was not told all then.
        short: usize,
    }

    impl Client {
        fn hears(&mut self, w: &World, list: Vec<Tell>) {
            for (p, to) in list {
                let mut c = Chunk::clone(&w.glance(p).unwrap());
                let (said, from) = biomes_up_to(&c, to);
                for s in 0..c.sections.len() {
                    if min_y() + s as i32 * 16 >= to && matches!(c.sections[s].biomes.look(), Inside::Many(..)) {
                        c.sections[s].biomes = one(&c.sections[s].biomes);
                        self.short += 1;
                    }
                }
                assert!(said == super::super::encode::java_biomes(&c) && (from == NOWHERE || from == to));
                if from == NOWHERE {
                    self.air.all_told(p);
                }
                self.chunks.insert(p, c);
                self.told += 1;
                self.of.insert(p);
            }
        }

        fn gets(&mut self, w: &World, p: ChunkPos) {
            let real = w.glance(p).unwrap();
            let (out, from) = leave_out(&real, None);
            self.chunks.insert(p, out.unwrap_or_else(|| Chunk::clone(&real)));
            self.air.sent(p, from);
            let has: HashSet<ChunkPos> = self.chunks.keys().copied().collect();
            let list = self.air.meet(w, p, |n| has.contains(n));
            self.hears(w, list);
        }

        fn sees(&self, w: &World, [x, y, z]: [i32; 3], what: &str) {
            let p = ChunkPos::of_block(x, z);
            if (min_y()..min_y() + 384).contains(&y)
                && let Some(c) = self.chunks.get(&p)
            {
                let biome = |c: &Chunk| c.sections[((y - min_y()) >> 4) as usize].biomes.get((((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize);
                assert_eq!(biome(c), biome(&w.glance(p).unwrap()), "{what}: {x} {y} {z}");
            }
        }

        /// All it looks at is as it is.
        fn looks(&self, w: &World, eyes: [i32; 3], rng: &mut fastrand::Rng, what: &str) {
            for _ in 0..3000 {
                self.sees(w, eyes.map(|v| v + rng.i32(-32..=32)), what);
            }
            for &[x, y, z] in self.blocks.iter().filter(|b| self.chunks.contains_key(&ChunkPos::of_block(b[0], b[2]))) {
                for i in 0..225 {
                    self.sees(w, [x - 7 + i % 15, y + i % 9, z - 7 + i / 15], what);
                }
            }
        }
    }

    /// Biomes meet everywhere in a world where somebody flies about while blocks are placed high in the air and
    /// chunks come and go. Wherever the game looks at biomes they are as they are.
    #[test]
    fn nobody_notices_what_is_left_out() {
        let dir = std::env::temp_dir().join(format!("flint-high-air-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: false, level_type: "flat".into(), seed: "7".into(), threads: 2, far: None, generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let mut rng = fastrand::Rng::with_seed(18);
        const R: i32 = 7;
        let all: Vec<ChunkPos> = around(ChunkPos { x: 0, z: 0 }, R).collect();
        for &p in &all {
            w.java_chunk(p);
            w.fill_biomes(p, |x, y, z, _| (x * 7 + z * 3 + y * 5 + x * y % 5 & 63 < 24) as u8 + 1);
        }
        let set = |w: &World, b: [i32; 3]| _ = w.set_block(b[0], b[1], b[2], crate::data::generated::STONE);
        // (One chunk is higher than those around it from the start.)
        let mut high: HashSet<[i32; 3]> = [[15, 100, 3], [40, 20, 40]].into();
        high.iter().for_each(|&b| set(&w, b));
        let mut c = Client { blocks: high.clone(), ..Client::default() };
        let mut eyes = [0, 60, 0];
        for step in 0..400 {
            let what = format!("step {step}");
            for _ in 0..rng.usize(0..12) {
                let p = all[rng.usize(..all.len())];
                match rng.u8(..10) {
                    0..7 if !c.chunks.contains_key(&p) => c.gets(&w, p),
                    9 => {
                        c.chunks.remove(&p);
                        c.air.gone(p);
                    }
                    _ => {}
                }
            }
            if rng.u8(..12) == 0 {
                let b = [rng.i32(-100..100), rng.i32(-50..300), rng.i32(-100..100)];
                set(&w, b);
                let list = c.air.beside(&w, [b]);
                c.hears(&w, list);
                high.insert(b);
                c.blocks.insert(b);
            }
            // (Up only at times: most of what is to be found out is about who stays low.)
            let to = [0, if step % 100 > 80 { 250 } else { -30 }, 0];
            eyes = std::array::from_fn(|a| (eyes[a] + rng.i32(-6..=6) + (to[a] - eyes[a]).signum() * 3).clamp(-70, 300));
            let list = c.air.around(&w, eyes.map(|v| v as f64 + 0.5));
            c.hears(&w, list);
            c.looks(&w, eyes, &mut rng, &what);
        }
        assert!(c.told > 20 && c.short > 20, "told of {} chunks, but not of {} sections in them", c.told, c.short);
        // Something was left out at all.
        let (out, from) = leave_out(&w.glance(all[0]).unwrap(), None);
        assert!(out.is_some_and(|c| encode_len(&c) < encode_len(&w.glance(all[0]).unwrap())) && from < 300);
        // Who has all chunks and stays on the ground is told of nothing but what is high.
        let mut c = Client::default();
        all.iter().for_each(|&p| c.gets(&w, p));
        let (before, times) = (c.of.clone(), c.told);
        for x in -90..90 {
            assert_eq!(c.air.around(&w, [x as f64, -58.4, 3.5]), []);
        }
        let (needs, left): (Vec<ChunkPos>, Vec<ChunkPos>) = all.iter().copied().partition(|&p| {
            let from = leave_out(&w.glance(p).unwrap(), None).1;
            around(p, 1).any(|n| all.contains(&n) && w.top(n).unwrap() + ABOVE > from)
        });
        assert_eq!(before, needs.iter().copied().collect());
        assert!(times <= 2 * needs.len(), "the second time it is told of all");
        assert!(!left.is_empty());
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn encode_len(c: &Chunk) -> usize {
        super::super::encode::java_tail(c).len()
    }
}
