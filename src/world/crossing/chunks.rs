//! The land of a Bedrock world, region by region: its blocks, what is in them, and what lives there.

use super::land::{self, Blocks, Cells, Sections, Spot, tag};
use super::leveldb::{Cache, Db};
use super::News;
use crate::data::blocks::registry;
use crate::data::generated::{AIR, DATA_VERSION};
use crate::data::block_entities;
use crate::game::mob::types;
use crate::nbt::{Compound, Tag};
use crate::world::building::{self, bedrock as told, settle};
use crate::world::chunk::{BIOME_MIN_BITS, BLOCK_MIN_BITS, Blocks as Stored, Chunk, be_key};
use crate::world::dim::Dim;
use crate::world::region::RegionStore;
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// All that is known when the land is taken over.
pub struct Job {
    pub db: Db,
    pub all: HashMap<Spot, Sections>,
    /// The new world.
    pub to: PathBuf,
    /// Who has which number there.
    pub players: HashMap<i64, Uuid>,
    /// The maps' numbers here, by `map_number`.
    pub maps: HashMap<i32, i32>,
    /// The land is made from a seed: what comes later is fitted to what is there.
    pub grows: bool,
    pub news: Mutex<News>,
    pub blocks: Blocks,
    pub done: AtomicU64,
    pub said: Mutex<std::time::Instant>,
}

/// A number of a thing of Bedrock's as the name a thing has here.
pub fn uuid_of(id: i64) -> Uuid {
    Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("bedrock-entity:{id}").as_bytes())
}

pub fn ints(u: Uuid) -> Tag {
    let n = u.as_u128();
    Tag::IntArray([96, 64, 32, 0].map(|s| (n >> s) as u32 as i32).to_vec())
}

/// Gives maps the numbers they have in the new world, wherever a stack lies in `t`.
pub fn renumber(t: &mut Compound, maps: &HashMap<i32, i32>) {
    fn tag(t: &mut Tag, maps: &HashMap<i32, i32>) {
        match t {
            Tag::Compound(c) => renumber(c, maps),
            Tag::List(9 | 10, l) => l.iter_mut().for_each(|t| tag(t, maps)),
            _ => {}
        }
    }
    let mut gone = false;
    for (k, v) in &mut t.0 {
        match v {
            Tag::Int(n) if k == "minecraft:map_id" => match maps.get(n) {
                Some(new) => *n = *new,
                None => gone = true,
            },
            v => tag(v, maps),
        }
    }
    if gone {
        t.remove("minecraft:map_id");
    }
}

impl Job {
    /// Takes over all there is.
    pub fn run(&self) -> io::Result<()> {
        use rayon::prelude::*;
        let mut regions: BTreeMap<(Dim, i32, i32), Vec<Spot>> = BTreeMap::new();
        for s in self.all.keys() {
            regions.entry((s.dim, s.x >> 5, s.z >> 5)).or_default().push(*s);
        }
        for dim in [Dim::Overworld, Dim::Nether, Dim::End] {
            for part in ["region", "entities"] {
                std::fs::create_dir_all(dim.folder(&self.to).join(part))?;
            }
        }
        regions.into_iter().collect::<Vec<_>>().into_par_iter().try_for_each(|((dim, ..), mut spots)| {
            spots.sort_unstable();
            self.region(dim, &spots)
        })
    }

    fn cells(&self, cache: &mut Cache, spot: Spot) -> Option<Arc<Cells>> {
        let there = self.all.get(&spot)?;
        Some(Arc::new(land::cells(&self.db, cache, &self.blocks, spot, *there)))
    }

    /// How high somebody stands on the land there.
    pub fn ground(&self, x: i32, z: i32) -> Option<i32> {
        let dim = Dim::Overworld;
        let cells = self.cells(&mut Cache::default(), Spot { dim, x: x >> 4, z: z >> 4 })?;
        let column = |y: i32| cells.states[(y << 8 | (z & 15) << 4 | x & 15) as usize];
        (0..dim.height()).rev().find(|y| crate::world::chunk::motion_blocking(column(*y))).map(|y| y + dim.min_y() + 1)
    }

    fn region(&self, dim: Dim, spots: &[Spot]) -> io::Result<()> {
        let mut cache = Cache::default();
        let mut land = RegionStore::new(dim.folder(&self.to).join("region"));
        let mut lives = RegionStore::new(dim.folder(&self.to).join("entities"));
        let mut near: HashMap<(i32, i32), Option<Arc<Cells>>> = HashMap::new();
        let mut news = News::default();
        let (mut out, mut first) = (Vec::new(), i32::MIN);
        for &spot in spots {
            if first != spot.x {
                first = spot.x;
                near.retain(|at, _| at.0 >= first - 1);
            }
            let around: [Option<Arc<Cells>>; 9] = std::array::from_fn(|n| {
                let at = Spot { dim, x: spot.x + n as i32 % 3 - 1, z: spot.z + n as i32 / 3 - 1 };
                near.entry((at.x, at.z)).or_insert_with(|| self.cells(&mut cache, at)).clone()
            });
            let (chunk, frames) = self.chunk(&mut cache, spot, &around, &mut news);
            let mut c = chunk.frame_nbt(spot.x, spot.z);
            // (Its light is worked out when somebody comes.)
            c.remove("flint:light");
            out.clear();
            chunk.write_nbt(&c, &mut out, |_| {});
            land.write(spot.x, spot.z, &out)?;
            news.chunks += 1;
            let there = self.living(&mut cache, spot, frames, &mut news);
            if !there.is_empty() {
                news.entities += there.len() as u64;
                let mut c = Compound::new();
                c.insert("DataVersion", Tag::Int(DATA_VERSION));
                c.insert("Position", Tag::IntArray(vec![spot.x, spot.z]));
                c.insert("Entities", Tag::List(10, there.into_iter().map(Tag::Compound).collect()));
                out.clear();
                crate::nbt::write_root(&c, &mut out);
                lives.write(spot.x, spot.z, &out)?;
            }
            self.tell();
        }
        land.flush()?;
        lives.flush()?;
        self.news.lock().add(news);
        Ok(())
    }

    /// Says now and then how far it is.
    fn tell(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(mut last) = self.said.try_lock().filter(|l| l.elapsed().as_secs() >= 5) {
            *last = std::time::Instant::now();
            log::info!("{} of {} chunks are done ({} %)", done, self.all.len(), done * 100 / self.all.len() as u64);
        }
    }

    /// A chunk, and the frames that hang in it: they are blocks there and things here.
    fn chunk(&self, cache: &mut Cache, spot: Spot, around: &[Option<Arc<Cells>>; 9], news: &mut News) -> (Chunk, Vec<Compound>) {
        let dim = spot.dim;
        let (low, height) = (dim.min_y(), dim.height());
        let mut b = building::empty([16, height as u32, 16]).expect("a chunk is no large building");
        let own = around[4].as_ref();
        if let Some(own) = own {
            b.cells.copy_from_slice(&own.states);
            own.unknown.iter().for_each(|(name, n)| *news.unknown.entry(name.to_string()).or_default() += *n as u64);
            news.broken += own.broken as u64;
            news.too_old += own.too_old as u64;
        }
        let place = |x: i32, y: i32, z: i32| {
            let y = y - low;
            (x >> 4 == spot.x && z >> 4 == spot.z && (0..height).contains(&y)).then(|| (y << 8 | (z & 15) << 4 | x & 15) as usize)
        };
        let mut framed: HashMap<usize, Compound> = HashMap::new();
        let raw = |cache: &mut Cache, tag: u8| self.db.get(&spot.key(tag), cache).ok().flatten().unwrap_or_default();
        for a in land::compounds(&raw(cache, tag::BLOCK_ACTORS)) {
            let at = |k: &str| a.int(k).unwrap_or(i32::MIN as i64) as i32;
            let Some(cell) = place(at("x"), at("y"), at("z")) else { continue };
            if matches!(a.str("id"), Some("ItemFrame" | "GlowItemFrame")) {
                framed.insert(cell, a);
            } else {
                told::tell(&mut b, cell, &a);
            }
        }
        for &(cell, facing, glows) in own.iter().flat_map(|o| &o.frames) {
            let cell = cell as usize;
            told::frame(&mut b, [cell & 15, cell >> 8, cell >> 4 & 15], facing, glows, framed.get(&cell));
        }
        settle::chunk(&mut b, std::array::from_fn(|n| around[n].as_ref().map(|c| &c.states[..])));

        let mut c = Chunk::empty_in(land::usual_biome(dim), dim);
        let biomes = land::biomes(&self.db, cache, spot, |id| *news.biomes.entry(id).or_default() += 1);
        let first = (low - crate::world::min_y()) >> 4;
        for (n, (cells, biomes)) in b.cells.chunks_exact(4096).zip(biomes).enumerate() {
            let s = &mut c.sections[first as usize + n];
            let (kinds, idx) = land::palette(cells);
            s.blocks = Stored::from_compact(kinds, idx, BLOCK_MIN_BITS);
            s.biomes = Stored::from_compact(biomes.0, biomes.1, BIOME_MIN_BITS);
            s.recount();
        }
        c.recompute_heightmaps();
        // What has more to tell than its block has to have an entry, though there was none.
        let holds = holding();
        for (i, s) in b.cells.iter().enumerate() {
            let Some(kind) = holds[*s as usize] else { continue };
            let mut own = b.data.remove(&(i as u32)).unwrap_or_default();
            let at = [spot.x * 16 + (i as i32 & 15), low + (i as i32 >> 8), spot.z * 16 + (i as i32 >> 4 & 15)];
            own.insert("id", Tag::String(format!("minecraft:{kind}")));
            ["x", "y", "z"].into_iter().zip(at).for_each(|(k, v)| drop(own.insert(k, Tag::Int(v))));
            renumber(&mut own, &self.maps);
            c.block_entities.insert(be_key(at[0] & 15, at[1], at[2] & 15), own);
        }
        let extra = c.extra.open();
        extra.insert("status", Tag::String("minecraft:full".into()));
        if dim == Dim::Overworld && self.grows {
            let mut blends = Compound::new();
            blends.insert("min_section", Tag::Int(low >> 4));
            blends.insert("max_section", Tag::Int((low + height) >> 4));
            extra.insert("blending_data", Tag::Compound(blends));
        }
        let [blocks, fluids] = ticks(&raw(cache, tag::TICKS), |x, y, z| place(x, y, z).map(|i| b.cells[i]));
        extra.insert("block_ticks", blocks);
        extra.insert("fluid_ticks", fluids);
        if let Some(s) = structures(&raw(cache, tag::SPAWNERS), spot) {
            extra.insert("structures", s);
        }
        let origin = [spot.x * 16, low, spot.z * 16];
        let frames = b.entities.iter().map(|(at, e)| {
            let mut e = e.clone();
            if let Some(Tag::IntArray(p)) = e.get_mut("block_pos") {
                p.iter_mut().zip(origin).for_each(|(v, o)| *v += o);
                let p = (p[0], p[1], p[2]);
                e.insert("UUID", ints(Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("bedrock-frame:{dim:?}:{p:?}:{:?}", e.int("Facing")).as_bytes())));
            }
            e.insert("Pos", Tag::List(6, (0..3).map(|i| Tag::Double(at[i] + origin[i] as f64)).collect()));
            renumber(&mut e, &self.maps);
            e
        });
        let frames = frames.collect();
        (c, frames)
    }

    /// What lives in a chunk, as Java saves it, together with its frames.
    fn living(&self, cache: &mut Cache, spot: Spot, frames: Vec<Compound>, news: &mut News) -> Vec<Compound> {
        let mut all = Vec::new();
        if let Ok(Some(ids)) = self.db.get(&spot.digest(), cache) {
            for id in ids.chunks_exact(8) {
                if let Ok(Some(raw)) = self.db.get(&[b"actorprefix", id].concat(), cache) {
                    all.extend(land::compounds(&raw));
                }
            }
        }
        if let Ok(Some(raw)) = self.db.get(&spot.key(tag::ENTITIES), cache) {
            all.extend(land::compounds(&raw));
        }
        let id_of = |e: &Compound| e.long("UniqueID");
        let places: HashMap<i64, usize> = all.iter().enumerate().filter_map(|(i, e)| Some((id_of(e)?, i))).collect();
        let mut new: Vec<Option<Compound>> = all.iter().map(|e| self.one(e, &all, &places, news)).collect();
        // Who rides on what: Java keeps the riders inside of it.
        let mut riders: Vec<Vec<usize>> = vec![Vec::new(); all.len()];
        let mut rides = vec![false; all.len()];
        for (i, e) in all.iter().enumerate() {
            for l in e.list("LinksTag").unwrap_or(&[]).iter().filter_map(Tag::as_compound) {
                if let Some(&j) = l.long("entityID").and_then(|id| places.get(&id)).filter(|j| **j != i && !rides[**j]) {
                    // (Nobody rides on one who rides on them.)
                    if !reaches(&riders, j, i) {
                        riders[i].push(j);
                        rides[j] = true;
                    }
                }
            }
        }
        fn seat(i: usize, new: &mut [Option<Compound>], riders: &[Vec<usize>], out: &mut Vec<Compound>) -> Option<Compound> {
            let up: Vec<Compound> = riders[i].iter().filter_map(|&j| seat(j, new, riders, out)).collect();
            match new[i].take() {
                Some(mut e) => {
                    if !up.is_empty() {
                        e.insert("Passengers", Tag::List(10, up.into_iter().map(Tag::Compound).collect()));
                    }
                    Some(e)
                }
                // What carried them did not come along: they stand on their own.
                None => {
                    out.extend(up);
                    None
                }
            }
        }
        let mut out = frames;
        for i in (0..all.len()).filter(|i| !rides[*i]) {
            let e = seat(i, &mut new, &riders, &mut out);
            out.extend(e);
        }
        out
    }

    /// One of them; None if Java has no such thing.
    fn one(&self, e: &Compound, all: &[Compound], places: &HashMap<i64, usize>, news: &mut News) -> Option<Compound> {
        let kind = e.str("identifier").unwrap_or("?");
        let Some(mut c) = told::living(e) else {
            // (What lasts a moment, and the knot of a lead, which is made anew.)
            let passing = ["leash_knot", "player", "area_effect_cloud", "lightning_bolt", "fishing_hook", "evocation_fang", "item", "eye_of_ender_signal"];
            if !passing.contains(&kind.trim_start_matches("minecraft:")) {
                *news.left.entry(kind.to_string()).or_default() += 1;
            }
            return None;
        };
        let ty = types::by_name(c.str("id")?)?;
        let pos = e.list("Pos").filter(|p| p.len() == 3)?;
        let mut at: [f64; 3] = std::array::from_fn(|i| pos[i].as_f64().unwrap_or(f64::NAN));
        if !at.iter().all(|v| v.is_finite() && v.abs() < 3e7) {
            return None;
        }
        at[1] -= crate::bedrock::mob_y_offset(ty);
        let turned = crate::bedrock::mob_yaw_offset(ty);
        if turned != 0.0
            && let Some(Tag::List(_, r)) = c.get_mut("Rotation")
            && let Some(Tag::Float(yaw)) = r.first_mut()
        {
            *yaw -= turned;
        }
        c.insert("Pos", Tag::List(6, at.map(Tag::Double).to_vec()));
        if let Some(m) = e.list("Motion").filter(|m| m.len() == 3) {
            c.insert("Motion", Tag::List(6, m.iter().map(|v| Tag::Double(v.as_f64().unwrap_or(0.0))).collect()));
        }
        c.insert("OnGround", Tag::Byte(e.flag("OnGround") as i8));
        if let Some(fire) = e.int("Fire").filter(|f| *f > 0) {
            c.insert("Fire", Tag::Short(fire.min(32767) as i16));
        }
        if let Some(l @ Tag::List(8, t)) = e.get("Tags")
            && !t.is_empty()
        {
            c.insert("Tags", l.clone());
        }
        if c.str("id") == Some("minecraft:painting") {
            let p = building::hangs_at(at, &c);
            c.insert("block_pos", Tag::IntArray(vec![p.x, p.y, p.z]));
        }
        if let Some(id) = e.long("UniqueID") {
            c.insert("UUID", ints(uuid_of(id)));
        }
        let known = |key: &str| e.long(key).filter(|id| !matches!(id, 0 | -1));
        if let Some(owner) = known("OwnerNew").or_else(|| known("OwnerID")) {
            c.insert("Owner", ints(self.players.get(&owner).copied().unwrap_or_else(|| uuid_of(owner))));
        }
        if let Some(holder) = known("LeasherID") {
            let knot = places.get(&holder).map(|i| &all[*i]);
            if let Some(k) = knot.filter(|k| k.str("identifier") == Some("minecraft:leash_knot")) {
                let p = k.list("Pos").unwrap_or(&[]).iter().filter_map(Tag::as_f64).map(|v| v.floor() as i32).collect::<Vec<_>>();
                if p.len() == 3 {
                    c.insert("leash", Tag::IntArray(p));
                }
            } else {
                let mut l = Compound::new();
                l.insert("UUID", ints(self.players.get(&holder).copied().unwrap_or_else(|| uuid_of(holder))));
                c.insert("leash", Tag::Compound(l));
            }
        }
        renumber(&mut c, &self.maps);
        Some(c)
    }
}

/// Whether `b` rides on `a`, or on who does.
fn reaches(riders: &[Vec<usize>], a: usize, b: usize) -> bool {
    a == b || riders[a].iter().any(|&j| reaches(riders, j, b))
}

/// The kind of block entity each block state has.
fn holding() -> &'static [Option<&'static str>] {
    static ALL: OnceLock<Vec<Option<&'static str>>> = OnceLock::new();
    ALL.get_or_init(|| (0..registry().state_count()).map(|s| block_entities::of_block(registry().block_of(s as u16).name)).collect())
}

/// What is still to happen to a block or a fluid.
fn ticks(raw: &[u8], cell: impl Fn(i32, i32, i32) -> Option<u16>) -> [Tag; 2] {
    let (mut blocks, mut fluids) = (Vec::new(), Vec::new());
    for all in land::compounds(raw) {
        let now = all.long("currentTick").unwrap_or(0);
        for t in all.list("tickList").unwrap_or(&[]).iter().filter_map(Tag::as_compound) {
            let at = |k: &str| t.int(k).unwrap_or(i32::MIN as i64) as i32;
            let [x, y, z] = [at("x"), at("y"), at("z")];
            let Some(s) = cell(x, y, z).filter(|s| *s != AIR) else { continue };
            let name = registry().block_of(s).name;
            let mut c = Compound::new();
            c.insert("i", Tag::String(format!("minecraft:{name}")));
            let to = if matches!(name, "water" | "lava") { &mut fluids } else { &mut blocks };
            let left = (t.long("time").unwrap_or(now) - now).clamp(1, 1200) as i32;
            for (k, v) in [("p", 0), ("t", left), ("x", x), ("y", y), ("z", z)] {
                c.insert(k, Tag::Int(v));
            }
            to.push(Tag::Compound(c));
        }
    }
    [blocks, fluids].map(|l| Tag::List(10, l))
}

/// Where fortresses, huts, monuments and outposts bring their mobs forth: Bedrock keeps the places alone,
/// and here they are what is left of the structure.
fn structures(raw: &[u8], spot: Spot) -> Option<Tag> {
    let n = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?) as usize;
    let mut boxes: BTreeMap<&str, Vec<[i32; 6]>> = BTreeMap::new();
    for one in raw[4..].chunks_exact(25).take(n) {
        let id = match one[24] {
            1 => "minecraft:fortress",
            2 => "minecraft:swamp_hut",
            3 => "minecraft:monument",
            5 => "minecraft:pillager_outpost",
            _ => continue,
        };
        boxes.entry(id).or_default().push(std::array::from_fn(|i| i32::from_le_bytes(one[i * 4..i * 4 + 4].try_into().unwrap())));
    }
    if boxes.is_empty() {
        return None;
    }
    let (mut starts, mut refs) = (Compound::new(), Compound::new());
    for (id, boxes) in boxes {
        let piece = |b: &[i32; 6]| {
            let mut c = Compound::new();
            c.insert("id", Tag::String(piece_of(id).into()));
            c.insert("BB", Tag::IntArray(b.to_vec()));
            c.insert("O", Tag::Int(-1));
            c.insert("GD", Tag::Int(0));
            Tag::Compound(c)
        };
        let mut s = Compound::new();
        s.insert("id", Tag::String(id.into()));
        s.insert("ChunkX", Tag::Int(spot.x));
        s.insert("ChunkZ", Tag::Int(spot.z));
        s.insert("references", Tag::Int(0));
        s.insert("Children", Tag::List(10, boxes.iter().map(piece).collect()));
        starts.insert(id, Tag::Compound(s));
        refs.insert(id, Tag::LongArray(vec![spot.x as u32 as i64 | (spot.z as i64) << 32]));
    }
    let mut all = Compound::new();
    all.insert("starts", Tag::Compound(starts));
    all.insert("References", Tag::Compound(refs));
    Some(Tag::Compound(all))
}

/// A piece of such a structure that is nothing but its box.
fn piece_of(id: &str) -> &'static str {
    match id {
        "minecraft:fortress" => "minecraft:nebcr",
        "minecraft:swamp_hut" => "minecraft:tesh",
        "minecraft:monument" => "minecraft:omb",
        _ => "minecraft:jigsaw",
    }
}
