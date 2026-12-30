//! Chunks as Bedrock's worlds have them.

use super::{Job, Told, beings};
use crate::bedrock::{le, saved_block_actor};
use crate::data::blocks::registry;
use crate::data::{bedrock_states, biome_looks, generated::{AIR, WATER}};
use crate::nbt::{Compound, Tag};
use crate::world::chunk::{Chunk, be_key};
use crate::world::crossing::land::{Spot, tag};
use crate::world::datafix::{Kind, folder};
use crate::world::dim::Dim;
use crate::world::encode::bedrock_water_layer;
use crate::world::region::RegionStore;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, OnceLock};

/// What a chunk of today's Bedrock says of its form.
const CHUNK_VERSION: u8 = 42;
/// Bedrock's Nether is no higher.
const NETHER_HEIGHT: i32 = 128;

pub type Records = Vec<(Vec<u8>, Vec<u8>)>;

pub fn bytes(c: &Compound) -> Vec<u8> {
    let mut out = Vec::new();
    le::write_root(c, &mut out);
    out
}

/// Every block state as Bedrock writes it; None for one it does not have.
fn written(state: u16) -> Option<&'static Arc<[u8]>> {
    static ALL: OnceLock<Vec<OnceLock<Option<Arc<[u8]>>>>> = OnceLock::new();
    let all = ALL.get_or_init(|| (0..registry().state_count()).map(|_| OnceLock::new()).collect());
    all[state as usize].get_or_init(|| Some(bytes(&bedrock_states::named(state)?).into())).as_ref()
}

/// 4096 numbers in as few bits as there may be, in Bedrock's order (x counts most, y least).
fn pack(idx: &[u16], kinds: usize, out: &mut Vec<u8>) {
    let bits = [1, 2, 3, 4, 5, 6, 8, 16].into_iter().find(|b| kinds <= 1 << b).unwrap_or(16);
    out.push((bits << 1) as u8);
    let per = 32 / bits;
    let (mut word, mut n) = (0u32, 0);
    for i in 0..4096 {
        let from = (i & 15) << 8 | (i >> 4 & 15) << 4 | i >> 8;
        word |= (idx[from] as u32) << (n * bits);
        n += 1;
        if n == per {
            out.extend(word.to_le_bytes());
            (word, n) = (0, 0);
        }
    }
    if n > 0 {
        out.extend(word.to_le_bytes());
    }
}

/// A layer of blocks: which stand where, and what each of them is.
struct Layer {
    idx: Vec<u16>,
    kinds: Vec<Arc<[u8]>>,
}

impl Layer {
    fn new() -> Layer {
        Layer { idx: vec![0; 4096], kinds: vec![written(AIR).expect("there is air").clone()] }
    }

    fn kind(&mut self, bytes: &Arc<[u8]>) -> u16 {
        let at = self.kinds.iter().position(|k| k == bytes).unwrap_or_else(|| {
            self.kinds.push(bytes.clone());
            self.kinds.len() - 1
        });
        at as u16
    }

    /// (What nothing is made of any more is left out: a layer of one kind has no air in it.)
    fn write(&self, out: &mut Vec<u8>) {
        let mut now = vec![u16::MAX; self.kinds.len()];
        let mut kinds: Vec<&Arc<[u8]>> = Vec::new();
        let idx: Vec<u16> = self
            .idx
            .iter()
            .map(|&i| {
                if now[i as usize] == u16::MAX {
                    now[i as usize] = kinds.len() as u16;
                    kinds.push(&self.kinds[i as usize]);
                }
                now[i as usize]
            })
            .collect();
        pack(&idx, kinds.len(), out);
        out.extend((kinds.len() as i32).to_le_bytes());
        kinds.iter().for_each(|k| out.extend_from_slice(k));
    }
}

/// The blocks whose block says more on Bedrock than its name and states.
fn tells(state: u16) -> bool {
    static ALL: OnceLock<Vec<bool>> = OnceLock::new();
    ALL.get_or_init(|| (0..registry().state_count()).map(|s| saved_block_actor(s as u16, None, [0; 3]).is_some()).collect())[state as usize]
}

/// Reads a record of a chunk and brings it to today's form.
fn read(store: &mut RegionStore, x: i32, z: i32) -> io::Result<Option<Compound>> {
    let Some(raw) = store.read(x, z)? else { return Ok(None) };
    crate::nbt::read_root(&raw).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.0))
}

impl Job {
    /// One region of a dimension.
    pub fn region(&self, dim: Dim, (rx, rz): (i32, i32)) -> io::Result<()> {
        let mut land = RegionStore::new(dim.folder(&self.from).join("region"));
        let mut lives = RegionStore::new(dim.folder(&self.from).join("entities"));
        let mut news = Told::default();
        for (x, z) in land.chunks(rx, rz) {
            let spot = Spot { dim, x, z };
            let broken = |e: &dyn std::fmt::Display| log::warn!("chunk {x} {z} in {} is damaged: {e}", dim.key());
            let mut c = match read(&mut land, x, z) {
                Ok(Some(c)) => c,
                Ok(None) => continue,
                Err(e) => {
                    broken(&e);
                    news.broken += 1;
                    continue;
                }
            };
            folder::chunk(&mut c, dim.key());
            // What is only begun is made there.
            if c.str("status").or_else(|| c.str("Status")).map(|s| s.trim_start_matches("minecraft:")) != Some("full") {
                news.unfinished += 1;
                continue;
            }
            let chunk = match Chunk::from_nbt_in(&c, dim) {
                Ok(c) => c,
                Err(e) => {
                    broken(&e);
                    news.broken += 1;
                    continue;
                }
            };
            let mut there: Vec<Compound> = match read(&mut lives, x, z) {
                Ok(Some(mut c)) => {
                    folder::record(Kind::EntityChunk, &mut c);
                    match c.remove("Entities") {
                        Some(Tag::List(_, l)) => l.into_iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }).collect(),
                        _ => Vec::new(),
                    }
                }
                Ok(None) => Vec::new(),
                Err(e) => {
                    broken(&e);
                    news.broken += 1;
                    Vec::new()
                }
            };
            let frames = beings::take_frames(&mut there);
            let mut out = self.chunk(spot, &chunk, &c, &frames, &mut news);
            beings::write(self, spot, &there, &mut out, &mut news);
            self.db.put_all(out)?;
            news.chunks += 1;
            self.tell();
        }
        self.news.lock().add(news);
        Ok(())
    }

    fn chunk(&self, spot: Spot, c: &Chunk, saved: &Compound, frames: &[Compound], news: &mut Told) -> Records {
        let dim = spot.dim;
        let (low, height) = (dim.min_y(), if dim == Dim::Nether { NETHER_HEIGHT } else { dim.height() });
        let first = ((low - crate::world::min_y()) >> 4) as usize;
        let count = (height >> 4) as usize;
        let mut out = Records::new();
        let mut actors = Vec::new();
        let mut heights = [0i16; 256];
        // The frames by where they are.
        let mut hung: HashMap<[i32; 3], &Compound> = HashMap::new();
        for f in frames {
            if let Some(at) = f.ints::<3>("block_pos").or_else(|| Some(f.numbers::<3>("Pos")?.map(|v| v.floor() as i32))) {
                if hung.insert(at, f).is_some() {
                    news.lost_frames += 1;
                }
            }
        }
        let mut sections = Vec::new();
        for n in 0..(dim.height() >> 4) as usize {
            let s = &c.sections[first + n];
            let (kinds, idx) = s.blocks.compact();
            let bottom = low + n as i32 * 16;
            if n >= count {
                // Above the Nether's roof.
                let nothing = |s: u16| registry().block_of(s).name.ends_with("air");
                news.too_high += idx.as_ref().map_or(if nothing(kinds[0]) { 0 } else { 4096 }, |i| i.iter().filter(|i| !nothing(kinds[**i as usize])).count() as u64);
                continue;
            }
            let (mut blocks, mut water) = (Layer::new(), Layer::new());
            // What each kind is there, whether it stands in water, whether it tells more.
            let there: Vec<(u16, bool, bool, bool)> = kinds
                .iter()
                .map(|&s| {
                    let name = registry().block_of(s).name;
                    let is = written(s).or_else(|| {
                        *news.unknown.entry(name.to_string()).or_default() += 1;
                        written(AIR)
                    });
                    (blocks.kind(is.expect("there is air")), bedrock_water_layer(s), tells(s), s == AIR)
                })
                .collect();
            let wet = water.kind(written(WATER).expect("there is water"));
            let one = vec![0; 4096];
            let idx = idx.as_ref().unwrap_or(&one);
            let mut full = false;
            for (i, &k) in idx.iter().enumerate() {
                let (is, in_water, tells, air) = there[k as usize];
                blocks.idx[i] = is;
                if air {
                    continue;
                }
                full = true;
                let at = [spot.x * 16 + (i as i32 & 15), bottom + (i as i32 >> 8), spot.z * 16 + (i as i32 >> 4 & 15)];
                if in_water {
                    water.idx[i] = wet;
                }
                heights[i & 255] = (at[1] - low + 1) as i16;
                let state = kinds[k as usize];
                let own = c.block_entities.get(&be_key(at[0] & 15, at[1], at[2] & 15));
                if tells || own.is_some() {
                    if let Some(a) = saved_block_actor(state, own, at) {
                        actors.extend(bytes(&a));
                    }
                }
                if registry().block_of(state).name == "nether_portal" {
                    news.portals.push((dim, at, registry().prop(state, "axis") == Some("x")));
                }
            }
            // Frames are blocks there.
            for (at, f) in hung.iter().filter(|(at, _)| (bottom..bottom + 16).contains(&at[1]) && at[0] >> 4 == spot.x && at[2] >> 4 == spot.z) {
                let i = ((at[1] - bottom) << 8 | (at[2] & 15) << 4 | at[0] & 15) as usize;
                let state = kinds[idx[i] as usize];
                let is_water = registry().block_of(state).name == "water";
                if state != AIR && !is_water {
                    news.lost_frames += 1;
                    continue;
                }
                let (block, actor) = crate::world::building::bedrock::frame_there(f, *at);
                let kind = blocks.kind(&bytes(&block).into());
                blocks.idx[i] = kind;
                if is_water {
                    water.idx[i] = wet;
                }
                actors.extend(bytes(&actor));
                full = true;
            }
            let second = water.idx.iter().any(|i| *i != 0);
            let y = (bottom >> 4) as i8;
            let mut b = vec![9, 1 + second as u8, y as u8];
            blocks.write(&mut b);
            if second {
                water.write(&mut b);
            }
            sections.push((y, b, full));
        }
        // (Up to the highest with anything in it.)
        let top = sections.iter().rposition(|s| s.2).map_or(1, |n| n + 1);
        out.extend(sections.into_iter().take(top).map(|(y, b, _)| (spot.section_key(y), b)));
        out.push((spot.key(tag::DATA_3D), self.biomes(c, first, count, &heights)));
        if !actors.is_empty() {
            out.push((spot.key(tag::BLOCK_ACTORS), actors));
        }
        let ticks = ticks(saved, |x, y, z| c.at(x & 15, y, z & 15), self.now);
        if let Some(t) = ticks {
            out.push((spot.key(tag::TICKS), bytes(&t)));
        }
        out.push((spot.key(tag::VERSION), vec![CHUNK_VERSION]));
        out.push((spot.key(tag::FINALIZED), 2i32.to_le_bytes().to_vec()));
        if let Some(s) = saved.compound("structures").and_then(|s| s.compound("starts")) {
            news.places.extend(places(dim, s));
        }
        out
    }

    /// How high the land is and which biomes there are.
    fn biomes(&self, c: &Chunk, first: usize, count: usize, heights: &[i16; 256]) -> Vec<u8> {
        let mut out: Vec<u8> = heights.iter().flat_map(|h| h.to_le_bytes()).collect();
        let mut last = None;
        for n in 0..count {
            let (kinds, idx) = c.sections[first + n].biomes.compact();
            let now = (kinds.iter().map(|b| i32::from(biome_looks::bedrock_number(*b)).max(-1)).map(|n| if n < 0 { 1 } else { n }).collect::<Vec<i32>>(), idx);
            if last.as_ref() == Some(&now) {
                out.push(0xff);
                continue;
            }
            match &now {
                (kinds, Some(idx)) if kinds.len() > 1 => {
                    pack(idx, kinds.len(), &mut out);
                    out.extend((kinds.len() as i32).to_le_bytes());
                    kinds.iter().for_each(|k| out.extend(k.to_le_bytes()));
                }
                (kinds, _) => {
                    out.push(1);
                    out.extend(kinds[0].to_le_bytes());
                }
            }
            last = Some(now);
        }
        out
    }
}

/// What is still to happen to blocks and fluids.
fn ticks(c: &Compound, at: impl Fn(i32, i32, i32) -> u16, now: i64) -> Option<Compound> {
    let one = |t: &Tag| {
        let t = t.as_compound()?;
        let [x, y, z] = [t.int("x")? as i32, t.int("y")? as i32, t.int("z")? as i32];
        let mut c = Compound::new();
        c.insert("blockState", Tag::Compound(bedrock_states::named(at(x, y, z))?));
        c.insert("time", Tag::Long(now + t.int("t").unwrap_or(1).max(1)));
        for (k, v) in [("x", x), ("y", y), ("z", z)] {
            c.insert(k, Tag::Int(v));
        }
        Some(Tag::Compound(c))
    };
    let all: Vec<Tag> = ["block_ticks", "fluid_ticks"].iter().flat_map(|k| c.list(k).unwrap_or(&[])).filter_map(one).collect();
    if all.is_empty() {
        return None;
    }
    let mut c = Compound::new();
    c.insert("currentTick", Tag::Int(now as i32));
    c.insert("tickList", Tag::List(10, all));
    Some(c)
}

/// Where a structure's own mobs come forth: a chunk, the corners of the place in it, and Bedrock's number for its kind.
pub type Place = (Spot, [i32; 6], u8);

fn places(dim: Dim, starts: &Compound) -> Vec<Place> {
    let mut out = Vec::new();
    for (id, s) in &starts.0 {
        let kind = match id.trim_start_matches("minecraft:") {
            "fortress" => 1,
            "swamp_hut" => 2,
            "monument" => 3,
            "pillager_outpost" => 5,
            _ => continue,
        };
        let pieces: Vec<[i32; 6]> = s.as_compound().and_then(|s| s.list("Children")).unwrap_or(&[]).iter().filter_map(|p| p.as_compound()?.ints::<6>("BB")).collect();
        // A fortress has them in each of its pieces, the others all over.
        let whole = pieces.iter().copied().reduce(|a, b| std::array::from_fn(|i| if i < 3 { a[i].min(b[i]) } else { a[i].max(b[i]) }));
        let boxes = if kind == 1 { pieces } else { whole.into_iter().collect() };
        for b in boxes.iter().filter(|b| b[3] - b[0] < 512 && b[5] - b[2] < 512) {
            for x in b[0] >> 4..=b[3] >> 4 {
                for z in b[2] >> 4..=b[5] >> 4 {
                    let part = [b[0].max(x * 16), b[1], b[2].max(z * 16), b[3].min(x * 16 + 15), b[4], b[5].min(z * 16 + 15)];
                    out.push((Spot { dim, x, z }, part, kind));
                }
            }
        }
    }
    out
}
