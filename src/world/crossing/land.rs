//! A chunk as Bedrock's worlds have it: its records in the database, its blocks, biomes and what is
//! written down of them.

use super::leveldb::{Cache, Db};
use crate::bedrock::le;
use crate::data::blocks::registry;
use crate::data::generated::{AIR, WATER};
use crate::nbt::Compound;
use crate::net::buf::Reader;
use crate::world::building::bedrock as told;
use crate::world::dim::Dim;
use crate::world::worldgen::feature::level::{has_prop, with_prop};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The kinds of records of a chunk.
pub mod tag {
    pub const DATA_3D: u8 = 43;
    pub const VERSION: u8 = 44;
    pub const DATA_2D: u8 = 45;
    pub const DATA_2D_LEGACY: u8 = 46;
    pub const BLOCKS: u8 = 47;
    pub const LEGACY_TERRAIN: u8 = 48;
    pub const BLOCK_ACTORS: u8 = 49;
    pub const ENTITIES: u8 = 50;
    pub const TICKS: u8 = 51;
    pub const FINALIZED: u8 = 54;
    pub const SPAWNERS: u8 = 57;
    pub const VERSION_BEFORE: u8 = 118;
}

/// A chunk of one of the three dimensions.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Spot {
    pub dim: Dim,
    pub x: i32,
    pub z: i32,
}

impl Spot {
    /// What all its keys begin with.
    pub fn prefix(self) -> Vec<u8> {
        let mut k = Vec::with_capacity(14);
        k.extend_from_slice(&self.x.to_le_bytes());
        k.extend_from_slice(&self.z.to_le_bytes());
        match self.dim {
            Dim::Overworld => {}
            d => k.extend_from_slice(&d.bedrock_id().to_le_bytes()),
        }
        k
    }

    pub fn key(self, tag: u8) -> Vec<u8> {
        let mut k = self.prefix();
        k.push(tag);
        k
    }

    pub fn section_key(self, y: i8) -> Vec<u8> {
        let mut k = self.key(tag::BLOCKS);
        k.push(y as u8);
        k
    }

    /// The entities of a chunk are listed under this one.
    pub fn digest(self) -> Vec<u8> {
        [b"digp".as_slice(), &self.prefix()].concat()
    }

    /// Which chunk a key is of, which kind of record, and the section of its blocks.
    pub fn of_key(k: &[u8]) -> Option<(Spot, u8, Option<i8>)> {
        // (`map_-12345678` is as long as some of them.)
        if k.starts_with(b"map_") && k[4..].iter().all(|b| b.is_ascii_digit() || *b == b'-') {
            return None;
        }
        let int = |at: usize| i32::from_le_bytes(k[at..at + 4].try_into().unwrap());
        let (dim, at) = match k.len() {
            9 | 10 => (Dim::Overworld, 8),
            13 | 14 => match int(8) {
                1 => (Dim::Nether, 12),
                2 => (Dim::End, 12),
                _ => return None,
            },
            _ => return None,
        };
        let kind = k[at];
        let y = k.get(at + 1).map(|y| *y as i8);
        if !(matches!(kind, 43..=65) || kind == tag::VERSION_BEFORE) || y.is_some() != (kind == tag::BLOCKS) {
            return None;
        }
        // (No world goes on for longer.)
        let far = |v: i32| v.unsigned_abs() > 1_875_100;
        let spot = Spot { dim, x: int(0), z: int(4) };
        (!far(spot.x) && !far(spot.z)).then_some((spot, kind, y))
    }
}

/// What one of Bedrock's block states is here.
#[derive(Clone, Debug)]
pub struct Block {
    pub state: u16,
    pub water: bool,
    /// A frame is a block there: where it looks, and whether it glows.
    pub frame: Option<(i8, bool)>,
    /// Its name, if nothing here is like it.
    pub unknown: Option<Arc<str>>,
}

/// Every block state that was met, by its bytes.
#[derive(Default)]
pub struct Blocks(RwLock<HashMap<Box<[u8]>, Arc<Block>>>);

impl Blocks {
    fn get(&self, bytes: &[u8]) -> Arc<Block> {
        if let Some(b) = self.0.read().get(bytes) {
            return b.clone();
        }
        let c = le::read_root(&mut Reader::new(bytes)).unwrap_or_default();
        let name = c.str("name").unwrap_or("?");
        let mut b = Block { state: AIR, water: matches!(name, "minecraft:water" | "minecraft:flowing_water"), frame: None, unknown: None };
        if matches!(name, "minecraft:frame" | "minecraft:glow_frame") {
            let looks = c.compound("states").and_then(|s| s.int("facing_direction")).unwrap_or(2);
            b.frame = Some((looks as i8, name == "minecraft:glow_frame"));
        } else {
            match told::state(&c) {
                Ok(s) => b.state = s,
                // (What nobody sees, or only while they edit a world.)
                Err(name) if matches!(name.as_str(), "minecraft:info_update" | "minecraft:info_update2" | "minecraft:client_request_placeholder_block") => {}
                Err(name) => b.unknown = Some(name.into()),
            }
        }
        let b = Arc::new(b);
        self.0.write().insert(bytes.into(), b.clone());
        b
    }
}

/// The state a block in water has, by the one it has out of it.
pub fn wet(s: u16) -> u16 {
    static ALL: OnceLock<Vec<u16>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let of = |s: u16| if has_prop(s, "waterlogged") { with_prop(s, "waterlogged", "true") } else if s == AIR { WATER } else { s };
        (0..registry().state_count() as u16).map(of).collect()
    });
    all[s as usize]
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(a)
}

fn int(b: &mut &[u8]) -> Option<i32> {
    Some(i32::from_le_bytes(take(b, 4)?.try_into().unwrap()))
}

/// The bytes of the compound that `b` begins with, and goes on behind.
fn compound<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    fn text(b: &mut &[u8]) -> Option<()> {
        let n = u16::from_le_bytes(take(b, 2)?.try_into().unwrap());
        take(b, n as usize).map(drop)
    }
    fn skip(b: &mut &[u8], kind: u8, deep: u32) -> Option<()> {
        let mut many = |b: &mut &[u8], of: usize| {
            let n = usize::try_from(int(b)?).ok()?;
            take(b, n.checked_mul(of)?).map(drop)
        };
        match kind {
            1 => take(b, 1).map(drop),
            2 => take(b, 2).map(drop),
            3 | 5 => take(b, 4).map(drop),
            4 | 6 => take(b, 8).map(drop),
            7 => many(b, 1),
            8 => text(b),
            9 if deep < 64 => {
                let of = take(b, 1)?[0];
                (0..int(b)?).try_for_each(|_| skip(b, of, deep + 1))
            }
            10 if deep < 64 => loop {
                let of = take(b, 1)?[0];
                if of == 0 {
                    return Some(());
                }
                text(b)?;
                skip(b, of, deep + 1)?;
            },
            11 => many(b, 4),
            12 => many(b, 8),
            _ => None,
        }
    }
    let whole = *b;
    if take(b, 1)?[0] != 10 {
        return None;
    }
    text(b)?;
    skip(b, 10, 0)?;
    Some(&whole[..whole.len() - b.len()])
}

/// Compounds one after the other.
pub fn compounds(mut b: &[u8]) -> Vec<Compound> {
    let mut out = Vec::new();
    while let Some(c) = compound(&mut b) {
        out.extend(le::read_root(&mut Reader::new(c)).ok());
    }
    out
}

/// The numbers of a layer in Java's order, and how long its palette is where that is not said.
fn numbers(b: &mut &[u8], out: &mut [u16; 4096]) -> Option<Option<usize>> {
    let bits = (take(b, 1)?[0] >> 1) as usize;
    if bits == 0 {
        out.fill(0);
        return Some(Some(1));
    }
    if !matches!(bits, 1..=6 | 8 | 16) {
        return None;
    }
    let (per, mask) = (32 / bits, (1u32 << bits) - 1);
    let words = take(b, 4096usize.div_ceil(per) * 4)?;
    let mut i = 0;
    for w in words.as_chunks::<4>().0 {
        let mut w = u32::from_le_bytes(*w);
        for _ in 0..per.min(4096 - i) {
            // There x counts most and y least.
            out[(i & 15) << 8 | (i >> 4 & 15) << 4 | i >> 8] = (w & mask) as u16;
            w >>= bits;
            i += 1;
        }
    }
    Some(None)
}

fn layer(b: &mut &[u8], blocks: &Blocks, out: &mut [u16; 4096]) -> Option<Vec<Arc<Block>>> {
    let n = match numbers(b, out)? {
        Some(n) => n,
        None => usize::try_from(int(b)?).ok().filter(|n| *n <= 4096)?,
    };
    (0..n).map(|_| Some(blocks.get(compound(b)?))).collect()
}

/// The blocks of a chunk, from the ground of its dimension up.
#[derive(Default)]
pub struct Cells {
    /// By (y << 8 | z << 4 | x), y from the lowest there is.
    pub states: Vec<u16>,
    /// Places of frames, where they look, and whether they glow.
    pub frames: Vec<(u32, i8, bool)>,
    pub unknown: HashMap<Arc<str>, u32>,
    /// How many of its sections could not be read, and how many are of before 2018.
    pub broken: u32,
    pub too_old: u32,
}

/// Which sections of a chunk there are: bit 32 is the one at the height of 0.
pub type Sections = u64;

pub fn sections_of(y: i8) -> Sections {
    if (-32..32).contains(&y) { 1 << (y + 32) } else { 0 }
}

pub fn cells(db: &Db, cache: &mut Cache, blocks: &Blocks, spot: Spot, there: Sections) -> Cells {
    let (low, height) = (spot.dim.min_y(), spot.dim.height());
    let mut out = Cells { states: vec![AIR; height as usize * 256], ..Default::default() };
    let mut idx = [0u16; 4096];
    for i in 0..height >> 4 {
        let y = (low >> 4) + i;
        if there & sections_of(y as i8) == 0 {
            continue;
        }
        let Ok(raw) = db.get(&spot.section_key(y as i8), cache) else {
            out.broken += 1;
            continue;
        };
        let Some(raw) = raw else { continue };
        let mut b = &raw[..];
        let mut read = || {
            let layers = match take(&mut b, 1)?[0] {
                1 => 1,
                8 => take(&mut b, 1)?[0],
                9 => {
                    let n = take(&mut b, 1)?[0];
                    take(&mut b, 1)?;
                    n
                }
                0 | 2..=7 => {
                    out.too_old += 1;
                    return Some(());
                }
                _ => return None,
            };
            let first = i as usize * 4096;
            let states: &mut [u16; 4096] = (&mut out.states[first..first + 4096]).try_into().unwrap();
            for l in 0..layers.min(2) {
                let kinds = layer(&mut b, blocks, &mut idx)?;
                // (A number that is not in the palette is damage.)
                if idx.iter().any(|n| *n as usize >= kinds.len()) {
                    return None;
                }
                if l == 1 {
                    if kinds.iter().any(|k| k.water) {
                        idx.iter().enumerate().filter(|(_, n)| kinds[**n as usize].water).for_each(|(i, _)| states[i] = wet(states[i]));
                    }
                    continue;
                }
                let plain: Vec<u16> = kinds.iter().map(|k| k.state).collect();
                states.iter_mut().zip(&idx).for_each(|(s, n)| *s = plain[*n as usize]);
                for (n, k) in kinds.iter().enumerate().filter(|(_, k)| k.frame.is_some() || k.unknown.is_some()) {
                    let at = idx.iter().enumerate().filter(|(_, i)| **i as usize == n).map(|(i, _)| (first + i) as u32);
                    if let Some((looks, glows)) = k.frame {
                        out.frames.extend(at.map(|i| (i, looks, glows)));
                    } else if let Some(name) = &k.unknown {
                        *out.unknown.entry(name.clone()).or_default() += at.count() as u32;
                    }
                }
            }
            Some(())
        };
        if read().is_none() {
            out.broken += 1;
        }
    }
    out
}

/// Java's biomes by Bedrock's numbers, those that only older worlds have among them.
fn biome(id: i32) -> Option<u8> {
    static ALL: OnceLock<HashMap<i32, u8>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let r = registry();
        let mut all = HashMap::new();
        for (ids, java) in [
            (&[10][..], "frozen_ocean"),
            (&[13], "snowy_plains"),
            (&[15], "mushroom_fields"),
            (&[17, 130], "desert"),
            (&[18], "forest"),
            (&[19, 133], "taiga"),
            (&[20], "windswept_hills"),
            (&[22, 149], "jungle"),
            (&[151], "sparse_jungle"),
            (&[28], "birch_forest"),
            (&[31, 158], "snowy_taiga"),
            (&[33], "old_growth_pine_taiga"),
            (&[39], "badlands"),
            (&[166], "wooded_badlands"),
            (&[167], "badlands"),
            (&[41], "warm_ocean"),
            (&[49], "bamboo_jungle"),
            (&[134], "swamp"),
            (&[156], "old_growth_birch_forest"),
            (&[157], "dark_forest"),
            (&[161], "old_growth_spruce_taiga"),
            (&[162], "windswept_gravelly_hills"),
            (&[164], "windswept_savanna"),
        ] {
            ids.iter().for_each(|id| drop(all.insert(*id, r.biome(java).unwrap_or(0))));
        }
        // (The End is one biome there and five here.)
        let first = r.biome("the_end").unwrap_or(0);
        for b in std::iter::once(first).chain(0..r.biomes.len() as u8) {
            all.entry(r.biomes[b as usize].1 as i32).or_insert(b);
        }
        // What is there today counts more than what was.
        r.biomes.iter().enumerate().filter(|b| b.1.1 as i32 != 9).for_each(|(b, of)| {
            if all.get(&(of.1 as i32)).is_none_or(|was| r.biomes[*was as usize].1 != of.1) {
                all.insert(of.1 as i32, b as u8);
            }
        });
        all
    });
    all.get(&id).copied()
}

/// The biomes of a section: those there are, and which of them every block has if there are more.
#[derive(Clone, Debug, PartialEq)]
pub struct Biomes(pub Vec<u16>, pub Option<Vec<u16>>);

pub fn usual_biome(dim: Dim) -> u8 {
    let name = match dim {
        Dim::Nether => "nether_wastes",
        Dim::End => "the_end",
        _ => "plains",
    };
    registry().biome(name).unwrap_or(0)
}

/// A few numbers for 4096 places, each number once.
pub fn palette(all: &[u16]) -> (Vec<u16>, Option<Vec<u16>>) {
    let mut kinds: Vec<u16> = Vec::new();
    let mut last = 0;
    let idx: Vec<u16> = all
        .iter()
        .map(|v| {
            if kinds.get(last) != Some(v) {
                last = kinds.iter().position(|k| k == v).unwrap_or_else(|| {
                    kinds.push(*v);
                    kinds.len() - 1
                });
            }
            last as u16
        })
        .collect();
    let many = kinds.len() > 1;
    (kinds, many.then_some(idx))
}

/// The biomes of every section, from the ground up. `news` gets the numbers nobody knows.
pub fn biomes(db: &Db, cache: &mut Cache, spot: Spot, mut news: impl FnMut(i32)) -> Vec<Biomes> {
    const HEIGHTS: usize = 512;
    let usual = usual_biome(spot.dim);
    let count = (spot.dim.height() >> 4) as usize;
    let mut of = |id: i32| {
        biome(id).unwrap_or_else(|| {
            news(id);
            usual
        }) as u16
    };
    let mut get = |tag: u8| db.get(&spot.key(tag), cache).ok().flatten();
    if let Some(raw) = get(tag::DATA_3D).filter(|r| r.len() > HEIGHTS) {
        let mut b = &raw[HEIGHTS..];
        let mut out: Vec<Biomes> = Vec::with_capacity(count);
        let mut idx = [0; 4096];
        while out.len() < count {
            let last = out.last().cloned().unwrap_or(Biomes(vec![usual as u16], None));
            if b.first() == Some(&0xff) {
                b = &b[1..];
                out.push(last);
                continue;
            }
            let mut read = || {
                let n = match numbers(&mut b, &mut idx)? {
                    Some(n) => n,
                    None => usize::try_from(int(&mut b)?).ok().filter(|n| *n <= 4096)?,
                };
                let kinds: Vec<u16> = (0..n).map(|_| Some(of(int(&mut b)?))).collect::<Option<_>>()?;
                let all: Vec<u16> = idx.iter().map(|i| kinds.get(*i as usize).copied()).collect::<Option<_>>()?;
                let (kinds, idx) = palette(&all);
                Some(Biomes(kinds, idx))
            };
            // (What is not there is as what is below it.)
            match read() {
                Some(s) => out.push(s),
                None => out.resize(count, last),
            }
        }
        return out;
    }
    let flat = get(tag::DATA_2D).or_else(|| get(tag::DATA_2D_LEGACY)).filter(|r| r.len() >= HEIGHTS + 256);
    let one = match flat {
        Some(raw) => {
            let ground: Vec<u16> = raw[HEIGHTS..HEIGHTS + 256].iter().map(|id| of(*id as i32)).collect();
            let (kinds, idx) = palette(&ground.repeat(16));
            Biomes(kinds, idx)
        }
        None => Biomes(vec![usual as u16], None),
    };
    vec![one; count]
}
