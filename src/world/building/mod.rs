//! Buildings in the files of other programs: structure blocks and data packs (`.nbt`), WorldEdit and
//! those that write as it does (`.schem`), Litematica (`.litematic`), MCEdit and all that came before
//! 1.13 (`.schematic`), and Bedrock's structure blocks (`.mcstructure`). `read` tells by itself which
//! it is, and brings what older versions wrote to what it is called today.

mod bedrock;
mod before;
mod java;
mod old;
mod settle;
#[cfg(test)]
mod tests;
mod write;

use super::datafix::{self, Kind};
use super::worldgen::feature::level::P;
use super::worldgen::structure::template::{BlockInfo, EntityInfo, Template};
use crate::data::block_entities;
use crate::data::blocks::registry;
use crate::data::generated::DATA_VERSION;
use crate::game::mob::decor;
use crate::nbt::{Compound, Tag};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;
pub use write::write;

/// What an item from before 1.13 is called today, by its name and its damage or kind (`dye`, 15), or one of a later
/// version whose name was changed.
pub fn old_item(name: &str, data: u16) -> Option<&'static str> {
    old::item_with_data(name, data as i64).or_else(|| old::item(name, 0).filter(|_| data == 0))
}

/// The name of today's Java for a block of an older Bedrock version (`planks`).
pub fn old_block_of_bedrock(name: &str) -> Option<&'static str> {
    old::bedrock(name, &[]).map(|state| old::split(state).0)
}

/// The state that is most like a block of Bedrock's (`{name, states}`), of today or of an older version.
pub fn state_of_bedrock(block: &Compound) -> Option<u16> {
    bedrock::state(block).ok()
}

/// What a `.mcstructure` file of Bedrock's holds; None: the file is something else.
pub fn root_of_bedrock(file: &[u8]) -> Option<Compound> {
    bedrock::root(file)
}

/// The template of the game that such a file is.
pub fn from_bedrock(root: &Compound) -> Result<Template, String> {
    bedrock::read(root).map(|b| b.template())
}

/// No block: what is there stays (a structure void).
pub const NONE: u16 = u16::MAX;
/// How many blocks a building may have, a file unpacked may be long.
pub const MOST: u64 = 1 << 24;
const LONGEST: u64 = 512 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// Java's own: structure blocks, `/place template`.
    Structure,
    /// Sponge's schematics, which WorldEdit writes.
    Schematic,
    Litematic,
    /// Bedrock's own.
    Bedrock,
}

#[derive(Default, Debug, Clone)]
pub struct Building {
    /// How far it goes along x, y and z.
    pub size: [u32; 3],
    /// The block states by x + z * width + y * width * depth.
    pub cells: Vec<u16>,
    /// What chests hold and the like, by the place of their block.
    pub data: BTreeMap<u32, Compound>,
    /// What lives in it, from its lowest corner.
    pub entities: Vec<([f64; 3], Compound)>,
    /// Where its lowest corner was from whoever copied it.
    pub offset: [i32; 3],
    pub name: String,
    pub author: String,
    /// Blocks this server does not have, and how many there were.
    pub unknown: BTreeMap<String, u32>,
}

/// A building of this size with nothing in it.
fn empty(size: [u32; 3]) -> Result<Building, String> {
    let n = size.iter().fold(1u64, |n, &s| n.saturating_mul(s as u64));
    if n > MOST {
        return Err(format!("{} x {} x {} blocks are too many: at most {MOST}", size[0], size[1], size[2]));
    }
    Ok(Building { size, cells: vec![NONE; n as usize], ..Default::default() })
}

/// A list or an array of numbers.
fn numbers(t: Option<&Tag>) -> Vec<f64> {
    match t {
        Some(Tag::IntArray(v)) => v.iter().map(|&n| n as f64).collect(),
        Some(Tag::List(_, l)) => l.iter().filter_map(Tag::as_f64).collect(),
        _ => Vec::new(),
    }
}

fn three(t: Option<&Tag>) -> Option<[f64; 3]> {
    numbers(t).try_into().ok()
}

fn whole(t: Option<&Tag>) -> Option<[i32; 3]> {
    three(t).map(|v| v.map(|n| n.floor() as i32))
}

impl Building {
    fn place(&self, at: [i32; 3]) -> Option<usize> {
        let [w, h, d] = self.size.map(|s| s as i64);
        let [x, y, z] = at.map(|v| v as i64);
        ((0..w).contains(&x) && (0..h).contains(&y) && (0..d).contains(&z)).then(|| (x + z * w + y * w * d) as usize)
    }

    fn position(&self, i: usize) -> [i32; 3] {
        let [w, _, d] = self.size.map(|s| s as usize);
        [(i % w) as i32, (i / (w * d)) as i32, (i / w % d) as i32]
    }

    /// Puts what a palette says into a cell; a block nobody knows is counted.
    fn put(&mut self, i: usize, block: &Result<u16, String>) {
        match block {
            Ok(s) => self.cells[i] = *s,
            Err(name) => *self.unknown.entry(name.clone()).or_default() += 1,
        }
    }

    /// Keeps what version `from` wrote of what is in a block, if today's block has such a thing.
    fn hold(&mut self, i: usize, mut c: Compound, from: i32) {
        for place in ["x", "y", "z", "Pos", "Id", "id", "keepPacked"] {
            c.remove(place);
        }
        if from < old::NAMES {
            before::tell(self, i, &mut c);
        }
        let state = self.cells[i];
        if state == NONE || c.0.is_empty() {
            return;
        }
        let b = registry().block_of(state);
        let Some(kind) = block_entities::of_block(b.name) else { return };
        c.0.insert(0, ("id".into(), Tag::String(crate::data::start_files::full(kind))));
        if from < HEADS && kind == "skull" {
            head(&mut c);
        }
        upgrade(Kind::BlockEntity, &mut c, from);
        self.data.insert(i as u32, c);
    }

    /// What is in a block, as this version writes it.
    pub fn set_data(&mut self, i: usize, c: Compound) {
        self.hold(i, c, DATA_VERSION);
    }

    /// Something that lives there, `at` from the lowest corner.
    fn add(&mut self, at: [f64; 3], mut c: Compound, from: i32) {
        if c.str("id").is_none() || !at.iter().all(|v| v.is_finite()) {
            return;
        }
        upgrade(Kind::Entity, &mut c, from);
        for own in ["UUID", "UUIDMost", "UUIDLeast", "Pos"] {
            c.remove(own);
        }
        self.entities.push((at, c));
    }

    /// As a template of the game.
    pub fn template(&self) -> Template {
        let at = |v: [i32; 3]| P::new(v[0], v[1], v[2]);
        let block = |(i, &state): (usize, &u16)| BlockInfo { pos: at(self.position(i)), state, nbt: self.data.get(&(i as u32)).cloned().map(Arc::new) };
        let blocks = self.cells.iter().enumerate().filter(|c| *c.1 != NONE).map(block).collect();
        Template::from_world(at(self.size.map(|s| s as i32)), blocks, self.living(), self.author.clone())
    }

    /// Its entities as a template has them.
    pub fn living(&self) -> Vec<EntityInfo> {
        self.entities.iter().map(|(pos, nbt)| EntityInfo { pos: *pos, block_pos: hangs_at(*pos, nbt), nbt: nbt.clone() }).collect()
    }

    /// The other way.
    pub fn from_template(t: &Template) -> Result<Building, String> {
        let mut b = empty([t.size.x, t.size.y, t.size.z].map(|v| v.max(0) as u32))?;
        let void = registry().block("structure_void").map(|b| b.base);
        for info in t.palettes.first().into_iter().flat_map(|p| p.iter()) {
            let Some(i) = b.place([info.pos.x, info.pos.y, info.pos.z]).filter(|_| Some(info.state) != void) else { continue };
            b.cells[i] = info.state;
            if let Some(nbt) = &info.nbt {
                b.hold(i, (**nbt).clone(), DATA_VERSION);
            }
        }
        t.entities.iter().for_each(|e| b.add(e.pos, e.nbt.clone(), DATA_VERSION));
        b.author = t.author.clone();
        Ok(b)
    }
}

/// The block a thing on a wall hangs in: a picture of an even size has its middle between two.
fn hangs_at(pos: [f64; 3], nbt: &Compound) -> P {
    let mut p = pos;
    if nbt.str("id").is_some_and(|i| i.trim_start_matches("minecraft:") == "painting") {
        let (w, h) = nbt.str("variant").and_then(decor::variant_id).map_or((1, 1), decor::painting_size);
        // By where it looks: south, west, north, east.
        let side = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][nbt.int("facing").unwrap_or(0).rem_euclid(4) as usize];
        let half = if w % 2 == 0 { 0.5 } else { 0.0 };
        p = [p[0] - side.0 * half, p[1] - if h % 2 == 0 { 0.5 } else { 0.0 }, p[2] - side.1 * half];
    }
    let [x, y, z] = p.map(|v| v.floor() as i32);
    P::new(x, y, z)
}

/// Whose head it is, as it is written since then (1.16).
const HEADS: i32 = 2514;

fn head(c: &mut Compound) {
    let Some(Tag::Compound(mut o)) = c.remove("Owner") else { return };
    if let Some(id) = o.str("Id").and_then(|s| uuid::Uuid::parse_str(s).ok()) {
        let n = id.as_u128();
        o.insert("Id", Tag::IntArray([96, 64, 32, 0].map(|s| (n >> s) as u32 as i32).to_vec()));
    }
    c.insert("SkullOwner", Tag::Compound(o));
}

/// Brings a record of version `from` to today's form. What came before 1.18 is close enough to it
/// once its names are.
fn upgrade(kind: Kind, c: &mut Compound, from: i32) {
    if from >= DATA_VERSION {
        return;
    }
    let mut v = Tag::Compound(std::mem::take(c));
    if from < datafix::OLDEST {
        if from < old::NAMES {
            datafix::walk::each(kind, &mut v, Kind::Item, &mut before::item);
        }
        datafix::walk::each(kind, &mut v, Kind::ItemName, &mut |t| {
            if let Tag::String(s) = t {
                if let Some(now) = old::item(s.trim_start_matches("minecraft:"), from) {
                    *s = format!("minecraft:{now}");
                }
            }
        });
    }
    datafix::upgrade_to(kind, &mut v, from.max(datafix::OLDEST), DATA_VERSION);
    if let Tag::Compound(new) = v {
        *c = new;
    }
}

/// The block state that version `from` wrote as `name` with these properties, or its name if there is
/// none. A structure void is no block.
fn block(name: &str, props: &[(&str, &str)], from: i32) -> Result<u16, String> {
    let (mut name, mut props) = (name.to_string(), props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>());
    let told = name.clone();
    if from < datafix::OLDEST {
        let known: Vec<(&str, &str)> = props.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        if let Some(state) = before::placeholder(&name, &known).filter(|_| from < old::NAMES) {
            return Ok(state);
        }
        if let Some(now) = old::block(&name, &known, from) {
            let (n, p) = old::split(now);
            (name, props) = (n.to_string(), p.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        }
    } else if from < DATA_VERSION {
        let mut c = Compound::new();
        c.insert("Name", Tag::String(crate::data::start_files::full(&name)));
        if !props.is_empty() {
            c.insert("Properties", Tag::Compound(Compound::of(props.into_iter().map(|(k, v)| (k, Tag::String(v))).collect())));
        }
        datafix::upgrade(Kind::State, &mut c, from);
        name = c.str("id").or_else(|| c.str("Name")).unwrap_or("air").to_string();
        let now = c.compound("properties").or_else(|| c.compound("Properties"));
        props = now.map_or(Vec::new(), |p| p.0.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect());
    }
    let name = name.strip_prefix("minecraft:").unwrap_or(&name);
    if name == "structure_void" {
        return Ok(NONE);
    }
    let get = |k: &str| props.iter().find(|p| p.0 == k).map(|p| p.1.as_str());
    registry().state(name, get).ok_or_else(|| crate::data::start_files::full(&told))
}

/// The same for `{Name, Properties}`.
fn listed(t: &Tag, from: i32) -> Result<u16, String> {
    let Some(c) = t.as_compound() else { return Err("?".into()) };
    let name = c.str("Name").or_else(|| c.str("id")).unwrap_or("?");
    let props = c.compound("Properties").or_else(|| c.compound("properties"));
    let mut props: Vec<(&str, &str)> = props.map_or(Vec::new(), |p| p.0.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).collect());
    props.sort_unstable();
    block(name.strip_prefix("minecraft:").unwrap_or(name), &props, from)
}

/// A file as it is without its packing.
fn unpacked(file: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut read = |r: &mut dyn Read| r.take(LONGEST + 1).read_to_end(&mut out).map_err(|e| format!("the file is broken: {e}"));
    match file {
        [0x1f, 0x8b, ..] => read(&mut flate2::read::MultiGzDecoder::new(file))?,
        [0x78, ..] => read(&mut flate2::read::ZlibDecoder::new(file))?,
        _ => return Ok(file.to_vec()),
    };
    if out.len() as u64 > LONGEST {
        return Err(format!("the file is too long: at most {} MB unpacked", LONGEST >> 20));
    }
    Ok(out)
}

/// A building from a file of any of the formats.
pub fn read(file: &[u8]) -> Result<(Building, &'static str), String> {
    let raw = unpacked(file)?;
    // Bedrock's numbers have their low byte first, so its files cannot be taken for Java's.
    if let Some(root) = bedrock::root(&raw) {
        return bedrock::read(&root).map(|b| (b, "mcstructure"));
    }
    let root = crate::nbt::read_root(&raw).map_err(|e| format!("this is no building: {e}"))?;
    let inner = root.compound("Schematic").unwrap_or(&root);
    if root.compound("Regions").is_some() {
        java::litematic(&root).map(|b| (b, "litematic"))
    } else if inner.get("Palette").is_some() || inner.get("BlockData").is_some() || inner.compound("Blocks").is_some() {
        java::sponge(inner).map(|b| (b, "schem"))
    } else if root.byte_array("Blocks").is_some() {
        before::schematic(&root).map(|b| (b, "schematic"))
    } else if root.list("blocks").is_some() || root.list("palette").is_some() || root.list("palettes").is_some() {
        java::structure(&root).map(|b| (b, "nbt"))
    } else {
        Err("this is no building of a kind that is known here".into())
    }
}
