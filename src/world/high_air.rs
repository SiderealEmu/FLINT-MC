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
//! blocks up there or beside it ([`HighAir::beside`], [`HighAir::meet`]).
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
            // (Any of them will do: the one in the middle is likely to be that of the sections beside it.)
            out.sections[s].biomes = Blocks::one(c.sections[s].biomes.get(8 << 8 | 8 << 4 | 8));
        }
    }
    (Some(out), min_y() + from as i32 * 16)
}

impl World {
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
    /// The chunks it has in which they are not all there, and from which height on.
    plain: FxHashMap<ChunkPos, i32>,
    /// None of them begins lower than this.
    lowest: i32,
    /// Where its player's eyes were at the last look around: the chunk, and eighths of a block's height.
    at: Option<[i32; 3]>,
}

impl Default for HighAir {
    fn default() -> Self {
        Self { plain: FxHashMap::default(), lowest: NOWHERE, at: None }
    }
}

impl HighAir {
    /// The client gets this chunk, with one biome in place of several from height `from` on.
    pub fn sent(&mut self, pos: ChunkPos, from: i32) {
        if from == NOWHERE {
            self.plain.remove(&pos);
            return;
        }
        self.plain.insert(pos, from);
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
    pub fn meet(&mut self, world: &World, pos: ChunkPos, has: impl Fn(&ChunkPos) -> bool) -> Vec<ChunkPos> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let beside = |p: ChunkPos| around(p, 1).filter(move |n| *n != p);
        let mut out = Vec::new();
        if let Some(&from) = self.plain.get(&pos)
            && beside(pos).any(|n| has(&n) && world.top(n).is_none_or(|t| t + ABOVE > from))
        {
            out.push(pos);
        }
        if beside(pos).any(|n| self.plain.contains_key(&n)) {
            let top = world.top(pos).map_or(NOWHERE, |t| t + ABOVE);
            out.extend(beside(pos).filter(|n| self.plain.get(n).is_some_and(|&from| top > from)));
        }
        self.told(out)
    }

    /// In which chunks it needs all biomes now that its player's eyes are here.
    pub fn around(&mut self, eyes: [f64; 3]) -> Vec<ChunkPos> {
        let [x, y, z] = eyes.map(|v| v.floor() as i32);
        // (It is the one question who walks on the land is ever asked.)
        if y + BELOW < self.lowest || self.plain.is_empty() {
            return Vec::new();
        }
        let at = [x >> 4, y >> 3, z >> 4];
        if self.at.replace(at) == Some(at) {
            return Vec::new();
        }
        // (As if they were at the top of those eight blocks.)
        let near = around(ChunkPos { x: at[0], z: at[2] }, BESIDE).filter(|p| self.plain.get(p).is_some_and(|&from| (y | 7) + BELOW >= from)).collect();
        self.told(near)
    }

    /// In which chunks it needs all biomes before it is told of blocks at these places.
    pub fn beside(&mut self, places: impl IntoIterator<Item = [i32; 3]>) -> Vec<ChunkPos> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for [x, y, z] in places.into_iter().filter(|p| p[1] + ABOVE >= self.lowest) {
            let (lo, hi) = (ChunkPos::of_block(x - BLEND, z - BLEND), ChunkPos::of_block(x + BLEND, z + BLEND));
            for p in (lo.z..=hi.z).flat_map(|z| (lo.x..=hi.x).map(move |x| ChunkPos { x, z })) {
                if self.plain.get(&p).is_some_and(|&from| y + ABOVE >= from) && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        self.told(out)
    }

    /// It is told of all in these.
    fn told(&mut self, list: Vec<ChunkPos>) -> Vec<ChunkPos> {
        for p in &list {
            self.plain.remove(p);
        }
        if self.plain.is_empty() {
            self.lowest = NOWHERE;
        }
        list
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
    }

    impl Client {
        fn hears(&mut self, w: &World, list: Vec<ChunkPos>) {
            for p in list {
                self.chunks.insert(p, Chunk::clone(&w.glance(p).unwrap()));
                self.told += 1;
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
                let list = c.air.beside([b]);
                c.hears(&w, list);
                high.insert(b);
                c.blocks.insert(b);
            }
            // (Up only at times: most of what is to be found out is about who stays low.)
            let to = [0, if step % 100 > 80 { 250 } else { -30 }, 0];
            eyes = std::array::from_fn(|a| (eyes[a] + rng.i32(-6..=6) + (to[a] - eyes[a]).signum() * 3).clamp(-70, 300));
            let list = c.air.around(eyes.map(|v| v as f64 + 0.5));
            c.hears(&w, list);
            c.looks(&w, eyes, &mut rng, &what);
        }
        assert!(c.told > 20, "told of {} chunks", c.told);
        // Something was left out at all.
        let (out, from) = leave_out(&w.glance(all[0]).unwrap(), None);
        assert!(out.is_some_and(|c| encode_len(&c) < encode_len(&w.glance(all[0]).unwrap())) && from < 300);
        // Who has all chunks and stays on the ground is told of nothing but what is high.
        let mut c = Client::default();
        all.iter().for_each(|&p| c.gets(&w, p));
        let before = c.told;
        for x in -90..90 {
            assert_eq!(c.air.around([x as f64, -58.4, 3.5]), []);
        }
        let (needs, left): (Vec<ChunkPos>, Vec<ChunkPos>) = all.iter().copied().partition(|&p| {
            let from = leave_out(&w.glance(p).unwrap(), None).1;
            around(p, 1).any(|n| all.contains(&n) && w.top(n).unwrap() + ABOVE > from)
        });
        assert_eq!(before, needs.len());
        assert!(!left.is_empty());
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn encode_len(c: &Chunk) -> usize {
        super::super::encode::java_tail(c).len()
    }
}
