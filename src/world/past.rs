//! The land of older versions in a world, for the new chunks beside it (`worldgen::blend`).
//!
//! An old chunk is one whose data has `blending_data`: upgrading a chunk of an older version
//! puts it there, and it stays with the chunk (`isOldNoiseGeneration`).

use super::dim::Dim;
use super::old::Done;
use super::worldgen::biome::{BiomeId, NoiseBiomes};
use super::worldgen::blend::{AROUND, OldLand, Past, Rim};
use super::{Chunk, ChunkPos, World};
use crate::nbt::{self, Compound, NbtError, Tag};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Chunks with another generation than this version's have less than this for a `DataVersion`.
const NEW_LAND: i32 = 5122;

/// Rims and old chunks' biomes kept at a time.
const KEPT: usize = 4096;

/// What was found out about the chunks of a world.
#[derive(Default)]
pub(super) struct Known {
    /// The world began with this version's land (`ALL_NEW`).
    pub(super) all_new: bool,
    /// By region, for each chunk an `Age` as bits. (New chunks stay new.)
    regions: Mutex<HashMap<(i32, i32), Box<[u8; 1024]>>>,
    rims: Mutex<HashMap<ChunkPos, Arc<Rim>>>,
    biomes: Mutex<HashMap<ChunkPos, Arc<NoiseBiomes>>>,
}

/// The mark in level.dat of a world that began with this version's land: none of it is old.
/// (Mojang's server drops it, and may have been given chunks of any age.)
pub(crate) const ALL_NEW: &str = "flint:new_land";

impl Known {
    pub(super) fn new(all_new: bool) -> Known {
        Known { all_new, ..Known::default() }
    }

    fn at(p: ChunkPos) -> ((i32, i32), usize) {
        ((p.x >> 5, p.z >> 5), ((p.z & 31) * 32 + (p.x & 31)) as usize)
    }

    fn age(&self, p: ChunkPos) -> Option<Age> {
        let (region, i) = Self::at(p);
        let v = self.regions.lock().get(&region)?[i];
        (v & 1 != 0).then_some(Age { made: v & 2 != 0, old: v & 4 != 0, has_cells: v & 8 != 0, has_starts: v & 16 != 0 })
    }

    fn note(&self, p: ChunkPos, a: Age) {
        let (region, i) = Self::at(p);
        let v = 1 | (a.made as u8) << 1 | (a.old as u8) << 2 | (a.has_cells as u8) << 3 | (a.has_starts as u8) << 4;
        self.regions.lock().entry(region).or_insert_with(|| Box::new([0; 1024]))[i] = v;
    }

    /// A chunk may have been made since it was last looked at.
    fn look_again(&self, p: ChunkPos) {
        let (region, i) = Self::at(p);
        if let Some(r) = self.regions.lock().get_mut(&region) {
            r[i] = 0;
        }
    }

    pub(super) fn keep_biomes(&self, p: ChunkPos, b: Arc<NoiseBiomes>) {
        keep(&self.biomes, p, b);
    }

    /// The heights worked out for an old chunk are saved with it: what is built there later does
    /// not change them.
    pub(super) fn save_heights(&self, p: ChunkPos, c: &mut Compound) {
        let Some(Tag::Compound(blends)) = c.get_mut("blending_data") else { return };
        let Some(heights) = self.rims.lock().get(&p).map(|r| r.heights) else { return };
        if heights.iter().any(Option::is_some) {
            blends.insert("heights", Tag::List(5, heights.iter().map(|h| Tag::Float(h.unwrap_or(f32::MAX))).collect()));
        }
    }
}

fn keep<T>(map: &Mutex<HashMap<ChunkPos, Arc<T>>>, p: ChunkPos, v: Arc<T>) -> Arc<T> {
    let mut g = map.lock();
    if g.len() >= KEPT {
        g.clear();
    }
    g.entry(p).or_insert(v).clone()
}

/// An old chunk's blocks and biomes.
struct Land<'a> {
    chunk: &'a Chunk,
    /// Its biomes of 4x4x4 blocks, if it still has them.
    cells: Option<Arc<NoiseBiomes>>,
}

impl OldLand for Land<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.chunk.at(x, y, z)
    }

    fn biome(&self, x: i32, qy: i32, z: i32) -> BiomeId {
        match &self.cells {
            Some(c) => c.get(x >> 2, qy, z >> 2),
            // (`ChunkAccess.getNoiseBiome`: the block in the middle of the cell.)
            None => self.chunk.biome((x + 2) & 15, qy * 4 + 2, (z + 2) & 15) as BiomeId,
        }
    }
}

/// What was found out about a chunk.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Age {
    /// It is there, with at least its structures' starts.
    made: bool,
    old: bool,
    /// It is saved with its biomes of 4x4x4 blocks: half made, or upgraded.
    has_cells: bool,
    /// Structures start in it.
    has_starts: bool,
}

fn starts_in(structures: Option<&Compound>) -> Option<&Compound> {
    structures?.compound("starts").filter(|s| s.0.iter().any(|(_, s)| s.as_compound().is_some_and(|s| s.str("id") != Some("INVALID"))))
}

/// What of a saved chunk tells its age, read without the rest; None for one of another version,
/// which has to be upgraded first.
fn age(bytes: &[u8]) -> Option<Age> {
    let (mut version, mut age) = (0, Age { made: true, ..Age::default() });
    let _ = nbt::read_root_with(bytes, |r, name, t| {
        match (name, t) {
            (b"DataVersion", 3) => {
                if let Tag::Int(v) = r.payload(t)? {
                    version = v;
                }
                if version < NEW_LAND { Err(NbtError("enough read")) } else { Ok(()) }
            }
            (b"blending_data", 10) => {
                age.old = true;
                r.skip(t)
            }
            (b"structures", 10) => {
                age.has_starts = starts_in(r.payload(t)?.as_compound()).is_some();
                Ok(())
            }
            (b"status", 8) => {
                if let Tag::String(s) = r.payload(t)? {
                    let s = s.strip_prefix("minecraft:").unwrap_or(&s);
                    age.has_cells = matches!(s, "noise_biomes" | "terrain");
                    age.made = s != "empty";
                }
                Ok(())
            }
            _ => r.skip(t),
        }
    });
    (version >= NEW_LAND).then_some(age)
}

impl World {
    /// A chunk that is in memory or saved, brought up to date, with its biomes of 4x4x4 blocks
    /// if it has them (those of its blocks are not to be used then); None if there is nothing
    /// or not even its terrain.
    fn past_chunk(&self, pos: ChunkPos) -> Option<(Arc<Chunk>, Option<Arc<NoiseBiomes>>)> {
        if let Some(l) = self.loaded(pos) {
            return Some((l.chunk.glance(), None));
        }
        let (c, _) = self.saved_data(pos).filter(|d| d.1 != Done::Nothing)?;
        let ch = Chunk::from_nbt_in(&c, self.dim).ok()?;
        Some((Arc::new(ch), self.cells_of(&c).map(Arc::new)))
    }

    fn saved_data(&self, pos: ChunkPos) -> Option<(Compound, Done)> {
        let raw = self.store.lock().read_raw(pos.x, pos.z).ok()??;
        let mut c = nbt::read_root(&raw.unpack().ok()?).ok()?;
        let done = self.bring_up_to_date(&mut c);
        Some((c, done))
    }

    /// Let go of the structures' starts that are far from all chunks in memory and in the making.
    pub(super) fn forget_starts(&self) {
        let Some(p) = self.gen_pipeline() else { return };
        let Some(starts) = &p.structures else { return };
        // By squares of 16 chunks: a structure reaches 8 chunks far, and the chunks beside one that
        // is made are looked at as well.
        const REACH: i32 = 12;
        let mut near = HashSet::new();
        let mut mark = |p: ChunkPos| {
            for x in (p.x - REACH) >> 4..=(p.x + REACH) >> 4 {
                for z in (p.z - REACH) >> 4..=(p.z + REACH) >> 4 {
                    near.insert((x, z));
                }
            }
        };
        p.each_begun(&mut mark);
        for shard in &self.shards {
            shard.read().keys().for_each(|p| mark(*p));
        }
        starts.forget(
            |x, z| near.contains(&(x >> 4, z >> 4)),
            |x, z| {
                self.past.look_again(ChunkPos { x, z });
                Past::starts(self, x, z).is_some_and(|s| !s.0.is_empty())
            },
        );
    }

    pub(super) fn is_old(&self, pos: ChunkPos) -> bool {
        self.age(pos).old
    }

    fn age(&self, pos: ChunkPos) -> Age {
        if let Some(age) = self.past.age(pos) {
            return age;
        }
        let found = match self.loaded(pos) {
            Some(l) => {
                let c = l.chunk.glance();
                let extra = c.extra.see();
                let has_starts = starts_in(extra.compound("structures")).is_some();
                Age { made: true, old: extra.get("blending_data").is_some(), has_cells: false, has_starts }
            }
            None => {
                let raw = self.store.lock().read_raw(pos.x, pos.z).ok().flatten();
                raw.and_then(|r| r.unpack().ok()).map_or(Age::default(), |bytes| {
                    age(&bytes).unwrap_or_else(|| {
                        let Ok(mut c) = nbt::read_root(&bytes) else { return Age::default() };
                        self.bring_up_to_date(&mut c);
                        let status = c.str("status").map_or("full", |s| s.strip_prefix("minecraft:").unwrap_or(s));
                        Age {
                            made: status != "empty",
                            old: c.get("blending_data").is_some(),
                            // (Before its own were made it has plains everywhere.)
                            has_cells: !matches!(status, "empty" | "structure_starts" | "structure_references") && self.cells_of(&c).is_some(),
                            has_starts: starts_in(c.compound("structures")).is_some(),
                        }
                    })
                })
            }
        };
        self.past.note(pos, found);
        found
    }
}

impl World {
    /// The biomes a chunk was made with, if it is old or was left half made after them.
    pub(super) fn past_biomes(&self, pos: ChunkPos) -> Option<Arc<NoiseBiomes>> {
        let age = self.age(pos);
        if !age.old && !age.has_cells {
            return None;
        }
        if let Some(n) = self.past.biomes.lock().get(&pos) {
            return Some(n.clone());
        }
        if !age.old {
            // (Biomes that were made stay, also where nothing else was made yet.)
            return Some(keep(&self.past.biomes, pos, Arc::new(self.cells_of(&self.saved_data(pos)?.0)?)));
        }
        let (chunk, cells) = self.past_chunk(pos)?;
        let cells = cells.unwrap_or_else(|| {
            let (min_y, height) = (self.dim.min_y(), self.dim.height());
            let at = |i: i32| chunk.biome(((i & 3) * 4 + 2) & 15, min_y + (i >> 4) * 4 + 2, ((i >> 2 & 3) * 4 + 2) & 15) as BiomeId;
            Arc::new(NoiseBiomes::from_cells((0..height * 4).map(at).collect(), min_y >> 2))
        });
        Some(keep(&self.past.biomes, pos, cells))
    }
}

impl Past for World {
    fn all_new(&self) -> bool {
        self.past.all_new
    }

    fn starts(&self, cx: i32, cz: i32) -> Option<Compound> {
        let pos = ChunkPos { x: cx, z: cz };
        let age = self.age(pos);
        if !age.has_starts {
            return age.made.then(Compound::new);
        }
        if let Some(l) = self.loaded(pos) {
            return starts_in(l.chunk.glance().extra.see().compound("structures")).cloned();
        }
        starts_in(self.saved_data(pos)?.0.compound("structures")).cloned()
    }

    fn any_near(&self, cx: i32, cz: i32, range: i32) -> bool {
        if self.past.all_new || self.dim != Dim::Overworld {
            return false;
        }
        let around = || (-range..=range).flat_map(move |dz| (-range..=range).map(move |dx| ChunkPos { x: cx + dx, z: cz + dz }));
        // (What is known already may settle it.)
        around().any(|p| self.past.age(p).is_some_and(|a| a.old)) || around().any(|p| self.is_old(p))
    }

    fn rim(&self, cx: i32, cz: i32) -> Option<Arc<Rim>> {
        let pos = ChunkPos { x: cx, z: cz };
        if !self.is_old(pos) {
            return None;
        }
        if let Some(r) = self.past.rims.lock().get(&pos) {
            return Some(r.clone());
        }
        let (chunk, cells) = self.past_chunk(pos)?;
        let extra = chunk.extra.see();
        let blends = extra.compound("blending_data")?;
        let section = |k: &str| blends.int(k).unwrap_or(0) as i32;
        let heights = blends.list("heights").filter(|l| l.len() == Rim::COLUMNS).map(|l| {
            std::array::from_fn(|i| match l[i] {
                Tag::Double(h) if h < f32::MAX as f64 => Some(h as f32),
                Tag::Float(h) if h < f32::MAX => Some(h),
                _ => None,
            })
        });
        let old_around = AROUND.map(|(dx, dz)| self.is_old(ChunkPos { x: cx + dx, z: cz + dz }));
        let rim = Rim::read(&Land { chunk: &chunk, cells }, (section("min_section"), section("max_section")), heights, old_around);
        Some(keep(&self.past.rims, pos, Arc::new(rim)))
    }

    fn noise_biomes(&self, cx: i32, cz: i32) -> Option<Arc<NoiseBiomes>> {
        // (Half made chunks of this version have the biomes that are worked out again.)
        if self.past.all_new { None } else { self.past_biomes(ChunkPos { x: cx, z: cz }) }
    }
}

#[cfg(test)]
mod tests {
    use crate::world::{Chunk, ChunkPos, GenOptions, World};
    use crate::nbt::Tag;

    /// The rim of the made land is half made when a world closes: its chunks have parts of
    /// their neighbours' trees and ores in them. Opened again, it goes on as if it had never
    /// closed. So it does when nobody was near for a while and they were forgotten.
    #[test]
    fn half_made_chunks_go_on() {
        let run = |name: &str| -> Vec<Chunk> {
            let dir = std::env::temp_dir().join(format!("flint-half-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 1, far: None, generator_settings: None };
            let mut w = World::open_with(&dir, 1, 256, &opts).unwrap();
            let look = |w: &World, x: i32| w.read_chunk(ChunkPos { x, z: 100 }, |c| c.clone());
            look(&w, 100);
            // `/locate poi` may look at them, but a chunk that is whole is none of them.
            let begun = |x: i32| w.with_begun_chunk(ChunkPos { x, z: 100 }, |c| c.sections.iter().any(|s| s.blocks.get(0) != 0));
            assert_eq!([100, 101, 102, 103, 104].map(begun), [None, Some(true), None, None, None]);
            if name == "left" {
                let kept = || w.gen_pipeline().unwrap().stats().0;
                assert!(kept() > 0);
                // (The first time saves them.)
                for _ in 0..600 {
                    w.unload_idle(0);
                    if kept() == 0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                assert_eq!(kept(), 0, "half made chunks stay in memory");
            }
            if name == "closed" {
                // (As a server does it.)
                w.stop_generation();
                w.save_all();
                let has = |x: i32| w.store.lock().has(x, 100);
                // Those next to it have their features, those after that parts of them.
                assert!((100..104).all(has) && !has(104));
                assert!(w.load(ChunkPos { x: 101, z: 100 }).is_none(), "a half made chunk is no chunk yet");
                drop(w);
                w = World::open_with(&dir, 1, 256, &opts).unwrap();
            }
            let out = (100..105).map(|x| look(&w, x)).collect();
            w.stop_generation();
            drop(w);
            let _ = std::fs::remove_dir_all(&dir);
            out
        };
        let (want, closed, left) = (run("open"), run("closed"), run("left"));
        for (x, (a, b)) in want.iter().zip(&closed).enumerate().chain(want.iter().zip(&left).enumerate()) {
            let states = |c: &Chunk| c.sections.iter().map(|s| (0..4096).map(|i| s.blocks.get(i)).collect::<Vec<_>>()).collect::<Vec<_>>();
            assert!(states(a) == states(b), "blocks of chunk {x}");
            assert!(a.block_entities == b.block_entities, "block entities of chunk {x}");
            assert_eq!(a.heightmaps, b.heightmaps, "heights of chunk {x}");
            for k in ["PostProcessing", "structures", "entities"] {
                let sorted = |c: &Chunk| c.extra.see().get(k).map(|t| match t {
                    Tag::List(_, l) if l.is_empty() => String::new(),
                    Tag::List(_, l) if k == "PostProcessing" => l.iter().map(|s| { let mut v = if let Tag::List(_, v) = s { v.iter().map(|t| format!("{t:?}")).collect() } else { Vec::new() }; v.sort(); v }).map(|v| format!("{v:?}")).collect(),
                    t => format!("{t:?}"),
                });
                assert_eq!(sorted(a), sorted(b), "{k} of chunk {x}");
            }
        }
    }

    /// New land beside a chunk of an older version meets its heights and takes up its biome, and
    /// what that chunk was saved without does not begin there.
    #[test]
    fn new_land_beside_an_old_chunk() {
        let dir = std::env::temp_dir().join(format!("flint-seam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 1, far: None, generator_settings: None };
        let old = ChunkPos { x: 40, z: 40 };
        let (stone, desert) = (crate::world::ids::STONE, crate::data::blocks::registry().biome("desert").unwrap());
        {
            let w = World::open_with(&dir, 1, 256, &opts).unwrap();
            w.stop_generation();
            // A plateau of stone in the desert.
            let mut c = Chunk::empty_in(desert, w.dim);
            for y in 0..200 - crate::world::min_y() {
                for i in 0..256 {
                    c.set(i & 15, y, i >> 4, stone);
                }
            }
            let mut data = c.to_nbt(old.x, old.z);
            let mut blends = crate::nbt::Compound::new();
            blends.insert("min_section", Tag::Int(-4));
            blends.insert("max_section", Tag::Int(20));
            data.insert("blending_data", Tag::Compound(blends));
            let mut buf = Vec::new();
            crate::nbt::write_root(&data, &mut buf);
            w.store.lock().write(old.x, old.z, &buf).unwrap();
            w.store.lock().flush().unwrap();
            // It has been somewhere else since it began.
            let path = dir.join("level.dat");
            let mut level = crate::world::read_gzip_nbt(&path).unwrap();
            let Some(Tag::Compound(d)) = level.get_mut("Data") else { panic!() };
            assert!(d.remove(super::ALL_NEW).is_some(), "a new world is marked");
            crate::world::write_gzip_nbt(&path, &level).unwrap();
        }
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        assert!(w.is_old(old) && !w.is_old(ChunkPos { x: 41, z: 40 }));
        let top = |c: &Chunk, x: i32, z: i32| (0..320).rev().find(|&y| c.at(x, y, z) == stone).unwrap_or(0);
        let c = w.read_chunk(ChunkPos { x: 41, z: 40 }, |c| c.clone());
        let near: Vec<i32> = (0..16).map(|z| top(&c, 0, z)).collect();
        assert!(near.iter().all(|y| (180..=208).contains(y)), "{near:?}");
        assert_eq!(c.biome(1, 210, 8), desert);
        // The old chunk stays as it is, but for what grows over from its neighbours.
        assert!(w.read_chunk(old, |c| (0..256).all(|i| c.at(i & 15, 150, i >> 4) == stone)));
        assert!(super::Past::starts(&*w, old.x, old.z).unwrap().0.is_empty());
        assert!(super::Past::starts(&*w, 90, 90).is_none());
        // Far away the land is its own.
        assert!(super::super::worldgen::blend::Blender::of(&*w, 60, 40).is_none());
        w.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
