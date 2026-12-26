//! Structure templates: vanilla's `StructureTemplate` (loading, transforms, `placeInWorld`),
//! `StructurePlaceSettings`, the structure processors and `TemplateStructurePiece`.
//! Templates come from the world's `generated/` folder, the enabled data packs, then vanilla's
//! own structure/*.nbt files, read from Mojang's server jar at first start
//! (`crate::vanilla::structures`).

use super::bb::BoundingBox;
use super::piece::{Mirror, PieceBase, Rotation, mirror_state, rotate_state};
use crate::data::blocks::registry;
use crate::memory::Cold;
use crate::nbt::{Compound, Tag};
use crate::world::datafix;
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::feature::addon::BEDROCKS;
use crate::world::worldgen::feature::predicate::{BlockSet, RuleTest};
use crate::world::worldgen::feature::shape::{Voxels, update_shape, update_shape_at_edge};
use crate::world::worldgen::providers::{IntP, Whole};
use crate::world::worldgen::rand::{Random, pos_seed};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Clone, Debug, PartialEq)]
pub struct BlockInfo {
    pub pos: P,
    pub state: u16,
    pub nbt: Option<Arc<Compound>>,
}

/// The blocks of a template with one of its palettes, in vanilla's order. World generation
/// holds hundreds of templates, with thousands of blocks each, so a block takes 8 bytes here
/// and not the 24 of a `BlockInfo`.
#[derive(Debug, Default, PartialEq)]
pub struct Palette {
    rows: Rows,
    /// The few with a block entity: which row, and what is in it.
    nbt: Box<[(u32, Arc<Compound>)]>,
}

#[derive(Debug, PartialEq)]
enum Rows {
    Near(Box<[([i16; 3], u16)]>),
    /// A data pack's template can have blocks anywhere.
    Far(Box<[(P, u16)]>),
}

impl Default for Rows {
    fn default() -> Rows {
        Rows::Near(Box::default())
    }
}

impl From<Vec<BlockInfo>> for Palette {
    fn from(blocks: Vec<BlockInfo>) -> Palette {
        let near = |p: P| Some([i16::try_from(p.x).ok()?, i16::try_from(p.y).ok()?, i16::try_from(p.z).ok()?]);
        let rows = match blocks.iter().map(|b| Some((near(b.pos)?, b.state))).collect() {
            Some(rows) => Rows::Near(rows),
            None => Rows::Far(blocks.iter().map(|b| (b.pos, b.state)).collect()),
        };
        Palette { rows, nbt: blocks.into_iter().enumerate().filter_map(|(i, b)| Some((i as u32, b.nbt?))).collect() }
    }
}

impl Palette {
    pub fn len(&self) -> usize {
        match &self.rows {
            Rows::Near(r) => r.len(),
            Rows::Far(r) => r.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Position and state of a block.
    #[inline]
    fn row(&self, i: usize) -> (P, u16) {
        match &self.rows {
            Rows::Near(r) => {
                let ([x, y, z], state) = r[i];
                (P::new(x as i32, y as i32, z as i32), state)
            }
            Rows::Far(r) => r[i],
        }
    }
    pub fn get(&self, i: usize) -> Option<BlockInfo> {
        (i < self.len()).then(|| {
            let (pos, state) = self.row(i);
            let nbt = self.nbt.binary_search_by_key(&(i as u32), |n| n.0).ok().map(|n| self.nbt[n].1.clone());
            BlockInfo { pos, state, nbt }
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = BlockInfo> + '_ {
        let mut nbt = self.nbt.iter().peekable();
        (0..self.len()).map(move |i| {
            let (pos, state) = self.row(i);
            BlockInfo { pos, state, nbt: nbt.next_if(|n| n.0 == i as u32).map(|n| n.1.clone()) }
        })
    }
}

#[derive(Clone, Debug)]
pub struct EntityInfo {
    pub pos: [f64; 3],
    pub block_pos: P,
    pub nbt: Compound,
}

/// `StructureTemplate`: palettes hold the blocks in vanilla's order (full blocks, then other
/// blocks, then blocks with block entities, each sorted by y, x, z).
#[derive(Debug, Default)]
pub struct Template {
    pub size: P,
    pub palettes: Vec<Palette>,
    pub entities: Vec<EntityInfo>,
    /// Who saved it with a structure block; "?" for a template read from a file (vanilla
    /// keeps the author in memory only).
    pub author: String,
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// Where templates come from besides the vanilla jar: the world's `generated/` folder and the
/// enabled data packs (`data/<ns>/structure/<path>.nbt`), set at every /reload.
#[derive(Default)]
struct Sources {
    generated: Option<std::path::PathBuf>,
    packs: HashMap<String, Cold>,
    /// The vanilla data pack is switched off, and its templates with it.
    vanilla_off: bool,
    /// Those of vanilla's that a data pack takes away.
    gone: HashSet<&'static str>,
}

#[cfg(not(test))]
fn sources() -> &'static RwLock<Sources> {
    static S: OnceLock<RwLock<Sources>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Tests run side by side, each test world reloading its own packs: there every thread
/// keeps its own sources and cache, so one world's reload never changes another's
/// templates (other threads see vanilla's).
#[cfg(test)]
fn sources() -> &'static RwLock<Sources> {
    thread_local!(static S: &'static RwLock<Sources> = Box::leak(Box::default()));
    S.with(|s| *s)
}

/// What is known of a template that was asked for.
enum Known {
    /// There is none.
    Missing,
    Here {
        template: Arc<Template>,
        /// It can be read again at any time: it came from the data packs or the vanilla jar,
        /// neither of which changes without the whole repository being cleared.
        shipped: bool,
        /// Someone asked for it since `tidy` last looked.
        used: AtomicBool,
    },
    /// A shipped one that nobody asked for in a while.
    Away,
}

impl Known {
    fn new(found: Option<(Arc<Template>, bool)>) -> Known {
        found.map_or(Known::Missing, |(template, shipped)| Known::Here { template, shipped, used: AtomicBool::new(true) })
    }
}

/// `StructureTemplateManager.structureRepository` (full ids).
type Repository = RwLock<HashMap<String, Known>>;

#[cfg(not(test))]
fn cache() -> &'static Repository {
    static CACHE: OnceLock<Repository> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

#[cfg(test)]
fn cache() -> &'static Repository {
    thread_local!(static CACHE: &'static Repository = Box::leak(Box::default()));
    CACHE.with(|c| *c)
}

/// Lets go of the shipped templates nobody asked for since the last call. Vanilla keeps every
/// one it ever read; a village alone reads hundreds, and most are only looked at to see what
/// would fit.
pub fn tidy() {
    for k in cache().write().unwrap().values_mut() {
        if let Known::Here { template, shipped: true, used } = k {
            if !std::mem::take(used.get_mut()) && Arc::strong_count(template) == 1 {
                *k = Known::Away;
            }
        }
    }
}

fn full_id(name: &str) -> String {
    if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") }
}

/// The templates of the data packs.
pub struct PackTemplates {
    /// By "ns:path".
    pub files: HashMap<String, Cold>,
    /// The vanilla pack is off.
    pub vanilla_off: bool,
    /// Those of vanilla's that a pack takes away.
    pub gone: HashSet<&'static str>,
}

/// `onResourceManagerReload`: new data pack templates (None: they are still the same), cache cleared.
pub fn set_sources(generated: std::path::PathBuf, packs: Option<PackTemplates>) {
    let mut s = sources().write().unwrap();
    s.generated = Some(generated);
    if let Some(p) = packs {
        (s.packs, s.vanilla_off, s.gone) = (p.files, p.vanilla_off, p.gone);
    }
    drop(s);
    cache().write().unwrap().clear();
}

/// `TemplatePathFactory.createAndValidatePathToStructure`: `<dir>/<ns>/structure/<path>.nbt`,
/// refusing paths that are not portable (`FileUtil`: names that Windows keeps to itself, or
/// that end with a dot). What is looked at is the file's name, so `..` makes `...nbt`.
pub fn generated_path(id: &str) -> Option<std::path::PathBuf> {
    let dir = sources().read().unwrap().generated.clone()?;
    let id = full_id(id);
    let (ns, path) = id.split_once(':')?;
    if matches!(ns, "" | "." | "..") || !ns.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.')) {
        return None;
    }
    let file = format!("{path}.nbt");
    if !file.split('/').all(portable) {
        return None;
    }
    Some(file.split('/').fold(dir.join(ns).join("structure"), |d, p| d.join(p)))
}

/// `FileUtil.decomposePath` and `isPathPartPortable` for one part of a path.
fn portable(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("");
    let numbered = |s: &str| s.len() == 4 && matches!(s.as_bytes()[3], b'1'..=b'9') && matches!(&s[..3], "com" | "lpt");
    let reserved = matches!(stem, "com" | "con" | "prn" | "aux" | "nul") || numbered(stem);
    !part.is_empty() && !part.ends_with('.') && !reserved && part.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.'))
}

/// Every template id: saved ones, data pack ones, then vanilla's (`listTemplates`).
pub fn ids() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let s = sources().read().unwrap();
    if let Some(dir) = &s.generated {
        if let Ok(nss) = std::fs::read_dir(dir) {
            for ns in nss.flatten() {
                let ns_name = ns.file_name().to_string_lossy().into_owned();
                let base = ns.path().join("structure");
                let mut stack = vec![base.clone()];
                while let Some(d) = stack.pop() {
                    let Ok(rd) = std::fs::read_dir(&d) else { continue };
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if let Some(rel) = p.strip_prefix(&base).ok().and_then(|r| r.to_str()).and_then(|r| r.strip_suffix(".nbt")) {
                            let id = format!("{ns_name}:{}", rel.replace('\\', "/"));
                            if seen.insert(id.clone()) {
                                out.push(id);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut packs: Vec<&String> = s.packs.keys().collect();
    packs.sort();
    for id in packs {
        if seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    for n in crate::vanilla::structures().names().filter(|n| !s.vanilla_off && !s.gone.contains(n)) {
        let id = format!("minecraft:{n}");
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    out
}

/// `StructureTemplateManager.getOrEmpty`.
pub fn get(name: &str) -> Arc<Template> {
    static EMPTY: OnceLock<Arc<Template>> = OnceLock::new();
    find(name).unwrap_or_else(|| EMPTY.get_or_init(Default::default).clone())
}

/// `StructureTemplateManager.get`: the world's saved templates first, then data packs, then
/// the vanilla jar.
pub fn find(name: &str) -> Option<Arc<Template>> {
    let key = full_id(name);
    let away = match cache().read().unwrap().get(&key) {
        Some(Known::Missing) => return None,
        Some(Known::Here { template, used, .. }) => {
            used.store(true, Ordering::Relaxed);
            return Some(template.clone());
        }
        Some(Known::Away) => true,
        None => false,
    };
    let found = if away { load_shipped(&key).map(|t| (t, true)) } else { load(&key) };
    let found = Known::new(found.map(|(t, shipped)| (Arc::new(t), shipped)));
    let mut all = cache().write().unwrap();
    let known = all.entry(key).or_insert(Known::Away);
    if matches!(known, Known::Away) {
        *known = found;
    }
    // (Someone else may have been quicker: then theirs is the one.)
    match known {
        Known::Here { template, .. } => Some(template.clone()),
        _ => None,
    }
}

/// `StructureTemplateManager.store`: keep a template made in game under `id`.
pub fn store(id: &str, t: Template) -> Arc<Template> {
    let t = Arc::new(t);
    cache().write().unwrap().insert(full_id(id), Known::new(Some((t.clone(), false))));
    t
}

/// `StructureTemplateManager.remove`.
pub fn forget(id: &str) {
    cache().write().unwrap().remove(&full_id(id));
}

/// `StructureTemplateManager.save`: write a stored template to `generated/<ns>/structure/`.
pub fn save(id: &str) -> bool {
    if !cache().read().unwrap().contains_key(&full_id(id)) {
        return false;
    }
    let Some(t) = find(id) else { return false };
    let Some(path) = generated_path(id) else { return false };
    let Some(parent) = path.parent() else { return false };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    crate::world::write_gzip_nbt(&path, &t.save()).is_ok()
}

fn ints(t: Option<&[Tag]>) -> P {
    let v: Vec<i32> = t.unwrap_or(&[]).iter().map(|x| x.as_i64().unwrap_or(0) as i32).collect();
    P::new(v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0))
}

/// `NbtUtils.readBlockState` (26.x "id" + "properties"; unknown blocks read as air).
pub fn read_state(c: &Compound) -> u16 {
    let r = registry();
    let name = strip(c.str("id").or_else(|| c.str("Name")).unwrap_or("air"));
    let props = c.compound("properties").or_else(|| c.compound("Properties"));
    r.state(name, |k| props.and_then(|p| p.str(k))).unwrap_or(blocks().s_air)
}

/// `NbtUtils.writeBlockState`: "id" and, for blocks with properties, all of them.
pub fn write_state(state: u16) -> Compound {
    let r = registry();
    let b = r.block_of(state);
    let mut c = Compound::new();
    c.insert("id", Tag::String(b.id().into_owned()));
    if !b.props.is_empty() {
        let mut p = Compound::new();
        for (k, v) in r.props(state) {
            p.insert(k, Tag::String(v.to_string()));
        }
        c.insert("properties", Tag::Compound(p));
    }
    c
}

/// Reads a template: the world's own, else a shipped one (told by the flag).
fn load(id: &str) -> Option<(Template, bool)> {
    match generated_path(id).and_then(|path| std::fs::read(path).ok()) {
        Some(b) => Some((parse(&b)?, false)),
        None => Some((load_shipped(id)?, true)),
    }
}

/// Reads a template of the data packs or the vanilla jar.
fn load_shipped(id: &str) -> Option<Template> {
    let s = sources().read().unwrap();
    if let Some(b) = s.packs.get(id).cloned() {
        drop(s);
        return parse(&b.read().inspect_err(|e| log::error!("cannot read back the structure {id}: {e}")).ok()?);
    }
    let own = id.strip_prefix("minecraft:")?;
    if s.vanilla_off || s.gone.contains(own) {
        return None;
    }
    drop(s);
    parse(&crate::vanilla::structures().get(own)?)
}

fn parse(bytes: &[u8]) -> Option<Template> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read as _;
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut raw).ok()?;
        read(&raw).ok()
    } else if let Some(root) = crate::world::building::root_of_bedrock(bytes) {
        // (One of an add-on's.)
        crate::world::building::from_bedrock(&root).inspect_err(|e| log::warn!("a structure of an add-on: {e}")).ok()
    } else {
        read(bytes).ok()
    }
}

/// A block of a template as it is saved: where, which entry of the palette, its block entity.
struct Saved {
    pos: P,
    state: i64,
    nbt: Option<Arc<Compound>>,
}

/// What `Template::from_nbt` makes of the bytes. The blocks (thousands of small compounds,
/// all of the file but a few hundred bytes) are not made into tags first.
fn read(raw: &[u8]) -> Result<Template, crate::nbt::NbtError> {
    let mut rest = Compound::new();
    let mut blocks = Vec::new();
    crate::nbt::read_root_with(raw, |r, name, t| {
        if (name, t) != (b"blocks", 9) {
            let v = r.payload(t)?;
            rest.insert(String::from_utf8_lossy(name), v);
            return Ok(());
        }
        r.elements(|r, t| {
            if t != 10 {
                return r.payload(t).map(drop);
            }
            let mut b = Saved { pos: P::new(0, 0, 0), state: 0, nbt: None };
            r.fields(|r, name, t| {
                match (name, t) {
                    (b"pos", 9) => {
                        let (mut p, mut n) = ([0; 3], 0);
                        r.elements(|r, t| {
                            let v = r.payload(t)?.as_i64().unwrap_or(0) as i32;
                            if let Some(to) = p.get_mut(n) {
                                *to = v;
                            }
                            n += 1;
                            Ok(())
                        })?;
                        b.pos = P::new(p[0], p[1], p[2]);
                    }
                    (b"state", _) => b.state = r.payload(t)?.as_i64().unwrap_or(0),
                    (b"nbt", _) => {
                        if let Tag::Compound(c) = r.payload(t)? {
                            b.nbt = Some(Arc::new(c));
                        }
                    }
                    _ => drop(r.payload(t)?),
                }
                Ok(())
            })?;
            blocks.push(b);
            Ok(())
        })
    })?;
    if datafix::version(&rest) < crate::data::generated::DATA_VERSION {
        let mut all = crate::nbt::read_root(raw)?;
        datafix::folder::record(datafix::Kind::Structure, &mut all);
        return Ok(Template::from_nbt(&all));
    }
    Ok(Template::of(&rest, &blocks))
}

impl Template {
    /// `StructureTemplate.load`.
    pub fn from_nbt(tag: &Compound) -> Template {
        let saved = |b: &Compound| Saved { pos: ints(b.list("pos")), state: b.int("state").unwrap_or(0), nbt: b.compound("nbt").map(|c| Arc::new(c.clone())) };
        let blocks: Vec<Saved> = tag.list("blocks").unwrap_or(&[]).iter().filter_map(|b| b.as_compound()).map(saved).collect();
        Self::of(tag, &blocks)
    }

    /// `tag`: all but the blocks.
    fn of(tag: &Compound, blocks: &[Saved]) -> Template {
        let size = ints(tag.list("size"));
        let mut palettes = Vec::new();
        if let Some(list) = tag.list("palettes") {
            for p in list {
                palettes.push(load_palette(p.as_list().unwrap_or(&[]), blocks));
            }
        } else {
            palettes.push(load_palette(tag.list("palette").unwrap_or(&[]), blocks));
        }
        let mut entities = Vec::new();
        for e in tag.list("entities").unwrap_or(&[]) {
            let Some(e) = e.as_compound() else { continue };
            let pos: Vec<f64> = e.list("pos").unwrap_or(&[]).iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
            let pos = [pos.first().copied().unwrap_or(0.0), pos.get(1).copied().unwrap_or(0.0), pos.get(2).copied().unwrap_or(0.0)];
            if let Some(nbt) = e.compound("nbt") {
                entities.push(EntityInfo { pos, block_pos: ints(e.list("blockPos")), nbt: nbt.clone() });
            }
        }
        Template { size, palettes, entities, author: "?".into() }
    }

    /// `StructureTemplate.createFromWorld` once the blocks and entities are read: one
    /// palette in vanilla's order (full blocks, other blocks, blocks with block entities,
    /// each sorted by y, x, z).
    pub fn from_world(size: P, blocks: Vec<BlockInfo>, entities: Vec<EntityInfo>, author: String) -> Template {
        let (mut full, mut with_nbt, mut other) = (Vec::new(), Vec::new(), Vec::new());
        for info in blocks {
            if info.nbt.is_some() {
                with_nbt.push(info);
            } else if !crate::data::behavior::dynamic_shape(block_of(info.state)) && crate::data::behavior::full_block_shape(info.state) {
                full.push(info);
            } else {
                other.push(info);
            }
        }
        let key = |b: &BlockInfo| (b.pos.y, b.pos.x, b.pos.z);
        full.sort_by_key(key);
        other.sort_by_key(key);
        with_nbt.sort_by_key(key);
        full.extend(other);
        full.extend(with_nbt);
        Template { size, palettes: vec![full.into()], entities, author }
    }

    /// `getSize(rotation)`.
    /// `StructureTemplate.save`.
    pub fn save(&self) -> Compound {
        let ints = |p: P| Tag::List(3, vec![Tag::Int(p.x), Tag::Int(p.y), Tag::Int(p.z)]);
        let mut tag = Compound::new();
        if self.palettes.is_empty() {
            tag.insert("blocks", Tag::List(0, Vec::new()));
            tag.insert("palette", Tag::List(0, Vec::new()));
        } else {
            // `SimplePalette`: ids in first-use order; other palettes map their state to the
            // main palette's id at the same index.
            let mut maps: Vec<(Vec<u16>, HashMap<u16, i32>)> = vec![Default::default(); self.palettes.len()];
            let mut list = Vec::new();
            for (i, b) in self.palettes[0].iter().enumerate() {
                let id = {
                    let (states, ids) = &mut maps[0];
                    *ids.entry(b.state).or_insert_with(|| {
                        states.push(b.state);
                        states.len() as i32 - 1
                    })
                };
                let mut c = Compound::new();
                c.insert("pos", ints(b.pos));
                c.insert("state", Tag::Int(id));
                if let Some(n) = &b.nbt {
                    c.insert("nbt", Tag::Compound((**n).clone()));
                }
                list.push(Tag::Compound(c));
                for (p, (states, ids)) in maps.iter_mut().enumerate().skip(1) {
                    if let Some(other) = self.palettes[p].get(i) {
                        // `addMapping`: the state takes the main id.
                        if (id as usize) >= states.len() {
                            states.resize(id as usize + 1, blocks().s_air);
                        }
                        states[id as usize] = other.state;
                        ids.insert(other.state, id);
                    }
                }
            }
            tag.insert("blocks", Tag::List(if list.is_empty() { 0 } else { 10 }, list));
            let palette = |states: &[u16]| Tag::List(if states.is_empty() { 0 } else { 10 }, states.iter().map(|&s| Tag::Compound(write_state(s))).collect());
            if maps.len() == 1 {
                tag.insert("palette", palette(&maps[0].0));
            } else {
                tag.insert("palettes", Tag::List(9, maps.iter().map(|(s, _)| palette(s)).collect()));
            }
        }
        let mut ents = Vec::new();
        for e in &self.entities {
            let mut c = Compound::new();
            c.insert("pos", Tag::List(6, e.pos.iter().map(|&v| Tag::Double(v)).collect()));
            c.insert("blockPos", ints(e.block_pos));
            c.insert("nbt", Tag::Compound(e.nbt.clone()));
            ents.push(Tag::Compound(c));
        }
        tag.insert("entities", Tag::List(if ents.is_empty() { 0 } else { 10 }, ents));
        tag.insert("size", ints(self.size));
        tag.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        tag
    }

    pub fn size_rotated(&self, r: Rotation) -> P {
        match r {
            Rotation::Cw90 | Rotation::Ccw90 => P::new(self.size.z, self.size.y, self.size.x),
            _ => self.size,
        }
    }

    /// `getBoundingBox(position, rotation, pivot, mirror)`.
    pub fn bounding_box(&self, pos: P, r: Rotation, pivot: P, m: Mirror) -> BoundingBox {
        let a = transform(P::new(0, 0, 0), m, r, pivot);
        let b = transform(P::new(self.size.x - 1, self.size.y - 1, self.size.z - 1), m, r, pivot);
        BoundingBox::from_corners(a, b).moved(pos.x, pos.y, pos.z)
    }

    pub fn bounding_box_for(&self, s: &Settings, pos: P) -> BoundingBox {
        self.bounding_box(pos, s.rotation, s.pivot, s.mirror)
    }

    /// `getZeroPositionWithTransform`.
    pub fn zero_position_with_transform(&self, zero: P, m: Mirror, r: Rotation) -> P {
        zero_position_with_transform(zero, m, r, self.size.x, self.size.z)
    }

    /// `StructurePlaceSettings.getRandomPalette`.
    fn random_palette(&self, s: &Settings, pos: P, r: &mut Random) -> usize {
        let n = self.palettes.len() as i32;
        s.with_random(r, pos, |r| r.next_int_bound(n)) as usize
    }

    /// `filterBlocks(position, settings, block)`: the blocks of one kind in the chosen palette,
    /// at world positions inside the settings' box, rotated.
    pub fn filter_blocks(&self, pos: P, s: &Settings, block: u16, r: &mut Random) -> Vec<BlockInfo> {
        if self.palettes.is_empty() {
            return Vec::new();
        }
        let pal = self.random_palette(s, pos, r);
        let mut out = Vec::new();
        for b in self.palettes[pal].iter() {
            if block_of(b.state) != block {
                continue;
            }
            let p = transform(b.pos, s.mirror, s.rotation, s.pivot).add(pos);
            if s.bb.is_none_or(|bb| bb.is_inside(p)) {
                out.push(BlockInfo { pos: p, state: rotate_state(b.state, s.rotation), nbt: b.nbt });
            }
        }
        out
    }

    /// `placeInWorld`.
    pub fn place_in_world(&self, l: &mut Region, pos: P, reference: P, s: &Settings, r: &mut Random, flags: u32) -> bool {
        if self.palettes.is_empty() {
            return false;
        }
        let pal = self.random_palette(s, pos, r);
        let list = &self.palettes[pal];
        if (list.is_empty() && (s.ignore_entities || self.entities.is_empty())) || self.size.x < 1 || self.size.y < 1 || self.size.z < 1 {
            return false;
        }
        let processed = process_block_infos(l, pos, reference, s, list, r);
        let blocks = processed.into_iter().filter(|info| s.bb.is_none_or(|bb| bb.is_inside(info.pos))).map(|mut info| {
            info.state = rotate_state(mirror_state(info.state, s.mirror), s.rotation);
            info
        });
        let how = Laying { waterlogging: s.waterlogging, known_shape: s.known_shape, flags };
        let mut told = l.log.is_some().then(Vec::new);
        l.quietly(|l| lay(l, blocks, how, Some(r), told.as_mut()));
        if let Some(blocks) = told {
            l.note(|| Deed::Lay(blocks, how));
        }
        if !s.ignore_entities {
            self.place_entities(l, pos, s);
        }
        true
    }

    fn place_entities(&self, l: &mut Region, pos: P, s: &Settings) {
        for e in &self.entities {
            let bp = transform(e.block_pos, s.mirror, s.rotation, s.pivot).add(pos);
            if !s.bb.is_none_or(|bb| bb.is_inside(bp)) || e.nbt.get("id").is_none() {
                continue;
            }
            let mut tag = e.nbt.clone();
            let rel = transform_vec(e.pos, s.mirror, s.rotation, s.pivot);
            let v = [rel[0] + pos.x as f64, rel[1] + pos.y as f64, rel[2] + pos.z as f64];
            tag.insert("Pos", Tag::List(6, v.iter().map(|d| Tag::Double(*d)).collect()));
            tag.remove("UUID");
            // (`EntityType.create` reads the entity alone; who rode it stays behind.)
            tag.remove("Passengers");
            if tag.get("block_pos").is_some() {
                tag.insert("block_pos", Tag::IntArray(vec![bp.x, bp.y, bp.z]));
            }
            if !hang(&mut tag, v, s) {
                let rot: Vec<f32> = tag.list("Rotation").unwrap_or(&[]).iter().map(|t| t.as_f64().unwrap_or(0.0) as f32).collect();
                let (y, pitch) = (turned(rot.first().copied().unwrap_or(0.0), s), rot.get(1).copied().unwrap_or(0.0));
                tag.insert("Rotation", Tag::List(5, vec![Tag::Float(y), Tag::Float(pitch)]));
            }
            if s.finalize_entities {
                tag.insert(super::FINALIZE, Tag::Byte(1));
            }
            l.add_entity(tag);
        }
    }
}

/// The yaw of an entity of a template once it is placed. (`Entity.rotate` and `mirror` bring the saved one
/// into -180 to 180, but what is taken off again is the saved one: 194 becomes -526, the same way only
/// further round. A file's full turns are gone before that: `Entity.load` ends in `setRot`.)
fn turned(yaw: f32, s: &Settings) -> f32 {
    let yaw = if yaw.is_finite() { yaw % 360.0 } else { 0.0 };
    let a = wrap_degrees(yaw);
    let rotated = a + [0.0, 90.0, 180.0, 270.0][s.rotation as usize];
    let mirrored = match s.mirror {
        Mirror::FrontBack => -a,
        Mirror::LeftRight => 180.0 - a,
        Mirror::None => a,
    };
    rotated + (mirrored - yaw)
}

/// An item frame or a painting of a template whose middle came to `middle` once it was laid. It looks the new
/// way (`HangingEntity.rotate` and `mirror`) from the block that holds the spot (`snapTo`), so a painting of
/// an even size may hang a block beside where its template has it. False: it is something else.
fn hang(tag: &mut Compound, middle: [f64; 3], s: &Settings) -> bool {
    use crate::game::mob::decor;
    let painting = match tag.str("id").map(|id| id.strip_prefix("minecraft:").unwrap_or(id)) {
        Some("painting") => true,
        Some("item_frame" | "glow_item_frame") => false,
        _ => return false,
    };
    let d = Dir::ALL[decor::saved_direction(tag, painting) as usize];
    let yaw = |d: Dir| if d.is_horizontal() { (decor::dir_2d(d as u8) * 90) as f32 } else { 0.0 };
    // (What `rotate` answers has the turn in it twice, and the other way round.)
    let rotate = |d: Dir, r: Rotation| {
        let d = r.rotate(d);
        (d, wrap_degrees(yaw(d)) + [0.0, 270.0, 180.0, 90.0][r as usize])
    };
    let (d, rotated) = rotate(d, s.rotation);
    let (d, mirrored) = rotate(d, if s.mirror.mirror(d) == d { Rotation::None } else { Rotation::Cw180 });
    let block = middle.map(|v| v.floor() as i32);
    let shape = if painting { decor::painting_box(block, d as u8, tag.str("variant").and_then(decor::variant_id).unwrap_or(0)) } else { decor::frame_box(block, d as u8, false) };
    tag.insert("Pos", Tag::List(6, (0..3).map(|i| Tag::Double(shape.min[i] + 0.5 * (shape.max[i] - shape.min[i]))).collect()));
    tag.insert("block_pos", Tag::IntArray(block.to_vec()));
    if painting {
        tag.insert("facing", Tag::Byte(decor::dir_2d(d as u8) as i8));
        return true;
    }
    tag.insert("Facing", Tag::Byte(d as i8));
    let pitch = [90.0, -90.0].get(d as usize).copied().unwrap_or(0.0);
    tag.insert("Rotation", Tag::List(5, vec![Tag::Float(rotated + (mirrored - yaw(d))), Tag::Float(pitch)]));
    true
}

fn wrap_degrees(a: f32) -> f32 {
    let mut w = a % 360.0;
    if w >= 180.0 {
        w -= 360.0;
    }
    if w < -180.0 {
        w += 360.0;
    }
    w
}

fn load_palette(palette: &[Tag], list: &[Saved]) -> Palette {
    let of = |state: u16| (state, !crate::data::behavior::dynamic_shape(block_of(state)) && crate::data::behavior::full_block_shape(state));
    let states: Vec<(u16, bool)> = palette.iter().map(|p| of(p.as_compound().map_or(blocks().s_air, read_state))).collect();
    let air = of(blocks().s_air);
    let (mut full, mut entities, mut other) = (Vec::new(), Vec::new(), Vec::new());
    for b in list {
        let (state, is_full) = states.get(b.state as usize).copied().unwrap_or(air);
        let info = BlockInfo { pos: b.pos, state, nbt: b.nbt.clone() };
        if info.nbt.is_some() {
            entities.push(info);
        } else if is_full {
            full.push(info);
        } else {
            other.push(info);
        }
    }
    let key = |b: &BlockInfo| (b.pos.y, b.pos.x, b.pos.z);
    full.sort_by_key(key);
    other.sort_by_key(key);
    entities.sort_by_key(key);
    full.append(&mut other);
    full.append(&mut entities);
    full.into()
}

/// How the blocks of a template are laid.
#[derive(Clone, Copy)]
pub struct Laying {
    pub waterlogging: bool,
    pub known_shape: bool,
    pub flags: u32,
}

/// What a template is laid on: land that is being made, or a live world.
pub trait Ground {
    fn block(&self, p: P) -> u16;
    fn fluid_at(&self, p: P) -> Fluid;
    /// `setBlock`.
    fn put(&mut self, p: P, state: u16, flags: u32) -> bool;
    fn keeps_data(&self, p: P) -> bool;
    fn put_data(&mut self, p: P, data: Compound);
    /// `LiquidBlockContainer.placeLiquid` with a source of water. Campfires and candles go out.
    fn flood(&mut self, p: P, state: u16);
    /// `StructureTemplate.updateShapeAtEdge`.
    fn edge(&mut self, shape: &Voxels, flags: u32);
    /// A block takes the shape its neighbours give it, and they hear of it.
    fn settle(&mut self, p: P, flags: u32);
    /// `BlockEntity.setChanged`.
    fn data_changed(&mut self, p: P);
}

/// The blocks of `StructureTemplate.placeInWorld`, turned and processed. Containers draw the seeds of their loot
/// from `r`; without one they have theirs. `told` gets the blocks as they were laid.
pub fn lay<G: Ground>(g: &mut G, blocks: impl Iterator<Item = BlockInfo>, how: Laying, mut r: Option<&mut Random>, mut told: Option<&mut Vec<BlockInfo>>) {
    let barrier = default_state("barrier");
    let mut to_fill: Vec<P> = Vec::new();
    let mut locked: HashSet<P> = HashSet::new();
    let mut placed: Vec<(P, bool)> = Vec::with_capacity(blocks.size_hint().0);
    let (mut min, mut max) = (P::new(i32::MAX, i32::MAX, i32::MAX), P::new(i32::MIN, i32::MIN, i32::MIN));
    for mut info in blocks {
        let (p, state) = (info.pos, info.state);
        let prev = how.waterlogging.then(|| g.fluid_at(p));
        if info.nbt.is_some() {
            g.put(p, barrier, 820);
        }
        let there = g.put(p, state, how.flags);
        if there && let Some(nbt) = &mut info.nbt && g.keeps_data(p) && let Some(ty) = crate::data::block_entities::of_block(block_name(state)) {
            let mut data = (**nbt).clone();
            if let Some(r) = &mut r {
                if randomizable(ty) {
                    data.insert("LootTableSeed", Tag::Long(r.next_long()));
                }
                data.insert("id", Tag::String(format!("minecraft:{ty}")));
                if told.is_some() {
                    *nbt = Arc::new(data.clone());
                }
            }
            g.put_data(p, data);
        }
        let with_data = info.nbt.is_some();
        if let Some(told) = &mut told {
            told.push(info);
        }
        if !there {
            continue;
        }
        min = P::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
        max = P::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        placed.push((p, with_data));
        if let Some(prev) = prev {
            let f = facts().fluid(state);
            if f.source && !f.is_empty() {
                locked.insert(p);
            } else if crate::data::behavior::liquid_container(block_of(state)) {
                if prev.is_water() && prev.source {
                    g.flood(p, state);
                }
                if !prev.source {
                    to_fill.push(p);
                }
            }
        }
    }
    let mut filled = true;
    while filled && !to_fill.is_empty() {
        filled = false;
        to_fill.retain(|&p| {
            let mut to_place = g.fluid_at(p);
            for d in [Dir::Up, Dir::North, Dir::East, Dir::South, Dir::West] {
                if to_place.source {
                    break;
                }
                let np = p.rel(d);
                let nf = g.fluid_at(np);
                if nf.source && !locked.contains(&np) {
                    to_place = nf;
                }
            }
            let st = g.block(p);
            if !to_place.source || !crate::data::behavior::liquid_container(block_of(st)) {
                return true;
            }
            if to_place.is_water() {
                g.flood(p, st);
            }
            filled = true;
            false
        });
    }
    if placed.is_empty() {
        return;
    }
    if !how.known_shape {
        let mut vox = Voxels::new(min, max);
        for (p, _) in &placed {
            vox.fill_at(*p);
        }
        g.edge(&vox, how.flags);
    }
    for (p, with_data) in placed {
        if !how.known_shape {
            g.settle(p, how.flags);
        }
        if with_data && g.keeps_data(p) {
            g.data_changed(p);
        }
    }
}

impl Ground for Region<'_> {
    fn block(&self, p: P) -> u16 {
        self.get(p)
    }
    fn fluid_at(&self, p: P) -> Fluid {
        self.fluid(p)
    }
    fn put(&mut self, p: P, state: u16, flags: u32) -> bool {
        self.set(p, state, flags)
    }
    fn keeps_data(&self, p: P) -> bool {
        self.has_block_entity_at(p)
    }
    fn put_data(&mut self, p: P, data: Compound) {
        self.set_block_entity(p, data);
    }
    fn flood(&mut self, p: P, state: u16) {
        if !takes_water(state) {
            return;
        }
        let mut wet = with_prop(state, "waterlogged", "true");
        if prop_bool(state, "lit") && !crate::data::blocks::registry().is_custom(state) {
            wet = with_prop(wet, "lit", "false");
        }
        self.set(p, wet, 3);
        self.schedule_fluid_tick(p, blocks().s_water, 5);
    }
    fn edge(&mut self, shape: &Voxels, flags: u32) {
        update_shape_at_edge(self, shape, flags);
    }
    fn settle(&mut self, p: P, flags: u32) {
        let st = self.get(p);
        let ns = update_from_neighbour_shapes(self, st, p);
        if ns != st {
            self.set(p, ns, (flags & !1) | 16);
        }
    }
    fn data_changed(&mut self, _: P) {}
}

/// `SimpleWaterloggedBlock.canPlaceLiquid` (the other liquid containers take nothing, nor do double slabs).
fn takes_water(state: u16) -> bool {
    prop_value(state, "type") != Some("double") && has_prop(state, "waterlogged") && !prop_bool(state, "waterlogged")
}

/// Block entity types that are `RandomizableContainer`s (they get a loot seed when placed).
fn randomizable(ty: &str) -> bool {
    matches!(ty, "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" | "hopper" | "shulker_box" | "decorated_pot" | "crafter")
}

/// `Block.updateFromNeighbourShapes`.
pub fn update_from_neighbour_shapes(l: &mut Region, state: u16, p: P) -> u16 {
    let mut s = state;
    for d in [Dir::West, Dir::East, Dir::North, Dir::South, Dir::Down, Dir::Up] {
        let np = p.rel(d);
        let ns = l.get(np);
        s = update_shape(l, s, p, d, ns);
    }
    s
}

/// `StructureTemplate.transform` (block positions).
pub fn transform(p: P, m: Mirror, r: Rotation, pivot: P) -> P {
    let (mut x, y, mut z) = (p.x, p.y, p.z);
    match m {
        Mirror::LeftRight => z = -z,
        Mirror::FrontBack => x = -x,
        Mirror::None => {}
    }
    let (px, pz) = (pivot.x, pivot.z);
    match r {
        Rotation::Ccw90 => P::new(px - pz + z, y, px + pz - x),
        Rotation::Cw90 => P::new(px + pz - z, y, pz - px + x),
        Rotation::Cw180 => P::new(px + px - x, y, pz + pz - z),
        Rotation::None => P::new(x, y, z),
    }
}

/// `StructureTemplate.transform` (entity positions).
pub fn transform_vec(v: [f64; 3], m: Mirror, r: Rotation, pivot: P) -> [f64; 3] {
    let (mut x, y, mut z) = (v[0], v[1], v[2]);
    match m {
        Mirror::LeftRight => z = 1.0 - z,
        Mirror::FrontBack => x = 1.0 - x,
        Mirror::None => {}
    }
    let (px, pz) = (pivot.x as f64, pivot.z as f64);
    match r {
        Rotation::Ccw90 => [px - pz + z, y, px + pz + 1.0 - x],
        Rotation::Cw90 => [px + pz + 1.0 - z, y, pz - px + x],
        Rotation::Cw180 => [px + px + 1.0 - x, y, pz + pz + 1.0 - z],
        Rotation::None => [x, y, z],
    }
}

/// `StructureTemplate.calculateRelativePosition`.
pub fn relative_position(s: &Settings, p: P) -> P {
    transform(p, s.mirror, s.rotation, s.pivot)
}

/// `getZeroPositionWithTransform(zeroPos, mirror, rotation, sizeX, sizeZ)`.
pub fn zero_position_with_transform(zero: P, m: Mirror, r: Rotation, size_x: i32, size_z: i32) -> P {
    let (sx, sz) = (size_x - 1, size_z - 1);
    let mx = if m == Mirror::FrontBack { sx } else { 0 };
    let mz = if m == Mirror::LeftRight { sz } else { 0 };
    match r {
        Rotation::Ccw90 => zero.offset(mz, 0, sx - mx),
        Rotation::Cw90 => zero.offset(sz - mz, 0, mx),
        Rotation::Cw180 => zero.offset(sx - mx, 0, sz - mz),
        Rotation::None => zero.offset(mx, 0, mz),
    }
}

// ---------------------------------------------------------------- settings

/// `StructurePlaceSettings`.
#[derive(Clone)]
pub struct Settings {
    pub mirror: Mirror,
    pub rotation: Rotation,
    pub pivot: P,
    pub ignore_entities: bool,
    pub bb: Option<BoundingBox>,
    /// `LiquidSettings.APPLY_WATERLOGGING`.
    pub waterlogging: bool,
    /// `setRandom(random)` with the random later passed to `placeInWorld` (fossils, template
    /// features); otherwise each use makes a random from the position.
    pub shared_random: bool,
    pub processors: Vec<Arc<Processor>>,
    pub known_shape: bool,
    pub finalize_entities: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mirror: Mirror::None,
            rotation: Rotation::None,
            pivot: P::new(0, 0, 0),
            ignore_entities: false,
            bb: None,
            waterlogging: true,
            shared_random: false,
            processors: Vec::new(),
            known_shape: false,
            finalize_entities: false,
        }
    }
}

impl Settings {
    pub fn rotated(r: Rotation) -> Self {
        Settings { rotation: r, ..Default::default() }
    }

    /// `getRandom(pos)`.
    pub fn with_random<T>(&self, shared: &mut Random, p: P, f: impl FnOnce(&mut Random) -> T) -> T {
        if self.shared_random {
            f(shared)
        } else {
            let mut r = Random::legacy(pos_seed(p.x, p.y, p.z));
            f(&mut r)
        }
    }
}

/// `processBlockInfos`.
pub fn process_block_infos(l: &Region, pos: P, reference: P, s: &Settings, list: &Palette, r: &mut Random) -> Vec<BlockInfo> {
    // Where the processed ones were in the template.
    let mut original: Vec<P> = Vec::new();
    let mut processed: Vec<BlockInfo> = Vec::new();
    let only_in_chunk = !s.processors.iter().any(|p| p.evaluates_entire_piece());
    for b in list.iter() {
        let p = relative_position(s, b.pos).add(pos);
        if only_in_chunk && !s.bb.is_none_or(|bb| bb.is_inside(p)) {
            continue;
        }
        let from = b.pos;
        let mut info = Some(BlockInfo { pos: p, ..b });
        for proc in &s.processors {
            let Some(i) = info else { break };
            info = proc.process_block(l, pos, reference, from, i, s, r);
        }
        if let Some(i) = info {
            processed.push(i);
            original.push(from);
        }
    }
    for proc in &s.processors {
        proc.finalize(l, pos, reference, &original, &mut processed, s, r);
    }
    processed
}

// ---------------------------------------------------------------- processors

pub enum PosTest {
    Always,
    Linear { min_chance: f32, max_chance: f32, min_dist: i32, max_dist: i32 },
    AxisLinear { min_chance: f32, max_chance: f32, min_dist: i32, max_dist: i32, axis: u8 },
}

fn clamped_lerp_inverse(dist: i32, min_dist: i32, max_dist: i32, min_chance: f32, max_chance: f32) -> f32 {
    // Mth.clampedLerp(Mth.inverseLerp(dist, minDist, maxDist), minChance, maxChance)
    let t = (dist as f32 - min_dist as f32) / (max_dist as f32 - min_dist as f32);
    if t < 0.0 {
        min_chance
    } else if t > 1.0 {
        max_chance
    } else {
        min_chance + t * (max_chance - min_chance)
    }
}

impl Modifier {
    /// None: it cannot be read, and the rule leaves the block's data alone.
    fn read(m: &Value) -> Option<Modifier> {
        Some(match strip(m.get("type")?.as_str()?) {
            "passthrough" => Modifier::Passthrough,
            "clear" => Modifier::Clear,
            "append_loot" => Modifier::AppendLoot(m.get("loot_table")?.as_str().filter(|id| crate::game::codec::is_id(id))?.to_string()),
            "append_static" => match crate::game::component_format::smallest(&json_to_nbt(m.get("data")?)) {
                Tag::Compound(c) => Modifier::AppendStatic(c),
                _ => return None,
            },
            _ => return None,
        })
    }
}

impl PosTest {
    /// (One that cannot be read holds everywhere: `lenientOptionalFieldOf`. One that can be, but has
    /// no distances in it, is an exception in vanilla, which costs the file.)
    fn parse(v: Option<&Value>) -> Result<PosTest, String> {
        let test = v.and_then(Self::read).unwrap_or(PosTest::Always);
        match test {
            PosTest::Linear { min_dist, max_dist, .. } | PosTest::AxisLinear { min_dist, max_dist, .. } if min_dist >= max_dist => {
                Err(format!("Invalid range: [{min_dist},{max_dist}]"))
            }
            _ => Ok(test),
        }
    }

    fn read(v: &Value) -> Option<PosTest> {
        let at = |k: &str| v.get(k).filter(|v| !v.is_null());
        let f = |k: &str| at(k).map_or(Some(0.0), Value::as_f64).map(|v| v as f32);
        let i = |k: &str| at(k).map_or(Some(0), Whole::whole).map(|v| v as i32);
        Some(match strip(v.get("predicate_type").and_then(|t| t.as_str()).unwrap_or("")) {
            "always_true" => PosTest::Always,
            "linear_pos" => {
                PosTest::Linear { min_chance: f("min_chance")?, max_chance: f("max_chance")?, min_dist: i("min_dist")?, max_dist: i("max_dist")? }
            }
            "axis_aligned_linear_pos" => PosTest::AxisLinear {
                min_chance: f("min_chance")?,
                max_chance: f("max_chance")?,
                min_dist: i("min_dist")?,
                max_dist: i("max_dist")?,
                axis: match at("axis").map_or(Some("y"), Value::as_str)? {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => return None,
                },
            },
            _ => return None,
        })
    }

    fn test(&self, world: P, reference: P, r: &mut Random) -> bool {
        match *self {
            PosTest::Always => true,
            PosTest::Linear { min_chance, max_chance, min_dist, max_dist } => {
                let dist = world.manhattan(reference);
                r.next_float() <= clamped_lerp_inverse(dist, min_dist, max_dist, min_chance, max_chance)
            }
            PosTest::AxisLinear { min_chance, max_chance, min_dist, max_dist, axis } => {
                let d = [(world.x - reference.x).abs(), (world.y - reference.y).abs(), (world.z - reference.z).abs()];
                let dist = d[axis as usize];
                r.next_float() <= clamped_lerp_inverse(dist, min_dist, max_dist, min_chance, max_chance)
            }
        }
    }
}

/// `RuleBlockEntityModifier`.
pub enum Modifier {
    Passthrough,
    Clear,
    AppendStatic(Compound),
    AppendLoot(String),
}

impl Modifier {
    fn apply(&self, r: &mut Random, existing: Option<Arc<Compound>>) -> Option<Arc<Compound>> {
        match self {
            Modifier::Passthrough => existing,
            Modifier::Clear => Some(Arc::new(Compound::new())),
            Modifier::AppendStatic(t) => Some(Arc::new(match existing {
                None => t.clone(),
                Some(e) => {
                    let mut c = (*e).clone();
                    merge(&mut c, t);
                    c
                }
            })),
            Modifier::AppendLoot(loot) => {
                let mut c = existing.map(|e| (*e).clone()).unwrap_or_default();
                c.insert("LootTable", Tag::String(loot.clone()));
                c.insert("LootTableSeed", Tag::Long(r.next_long()));
                Some(Arc::new(c))
            }
        }
    }
}

/// `CompoundTag.merge`.
fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in &from.0 {
        match (v, into.get_mut(k)) {
            (Tag::Compound(src), Some(Tag::Compound(dst))) => merge(dst, src),
            _ => into.insert(k.clone(), v.clone()),
        }
    }
}

pub struct Rule {
    input: RuleTest,
    location: RuleTest,
    position: PosTest,
    output: u16,
    modifier: Modifier,
}

impl Rule {
    fn parse(r: &Value) -> Result<Rule, String> {
        Ok(Rule {
            input: RuleTest::parse(r.get("input_predicate").ok_or("input_predicate")?)?,
            location: RuleTest::parse(r.get("location_predicate").ok_or("location_predicate")?)?,
            position: PosTest::parse(r.get("position_predicate"))?,
            output: state_of(r.get("output_state").ok_or("output_state")?)?,
            modifier: r.get("block_entity_modifier").and_then(Modifier::read).unwrap_or(Modifier::Passthrough),
        })
    }
}

/// What comes of the entries of a list. One of a Bedrock add-on that names a block nobody knows is left out: whether there is one is
/// only known here.
fn known<T>(list: &Value, what: &str, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    for v in list.as_array().ok_or(what)? {
        match parse(v) {
            Ok(one) => out.push(one),
            Err(e) if v.to_string().contains(BEDROCKS) => log::warn!("a processor of an add-on leaves something out: {e}"),
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// The block that a jigsaw block becomes once everything is in its place; None: there is no such block.
fn final_state(nbt: &Compound) -> Option<u16> {
    let text = nbt.str("final_state").unwrap_or("minecraft:air");
    let state = super::piece::known_state(text);
    if state.is_none() {
        log::error!("Failed to parse jigsaw replacement state '{text}'");
    }
    state
}

/// Structure processors (`StructureProcessor` implementations).
pub enum Processor {
    Rule(Vec<Rule>),
    BlockRot(Option<BlockSet>, f32),
    BlockAge(f32),
    Gravity(Hm, i32),
    JigsawReplacement,
    Protected(BlockSet),
    Capped(Box<Processor>, IntP),
    LavaSubmerged,
    BlackstoneReplace,
    BlockIgnore(Vec<u16>),
    Nop,
}

/// JSON (or SNBT-like JSON objects) to NBT, as `JsonOps` reads a `CompoundTag`.
pub(crate) fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i32::try_from(i).is_ok() { Tag::Int(i as i32) } else { Tag::Long(i) }
            } else {
                Tag::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => {
            let items: Vec<Tag> = a.iter().map(json_to_nbt).collect();
            let id = items.first().map_or(0, |t| t.id());
            Tag::List(id, items)
        }
        Value::Object(o) => {
            let mut c = Compound::new();
            for (k, v) in o {
                c.insert(k.clone(), json_to_nbt(v));
            }
            Tag::Compound(c)
        }
        Value::Null => Tag::Byte(0),
    }
}

fn state_of(v: &Value) -> Result<u16, String> {
    crate::world::worldgen::feature::predicate::parse_state(v)
}

impl Processor {
    pub fn parse(v: &Value) -> Result<Processor, String> {
        let ty = strip(v.get("processor_type").and_then(|t| t.as_str()).unwrap_or(""));
        Ok(match ty {
            "rule" => Processor::Rule(known(v.get("rules").ok_or("rules")?, "rules", Rule::parse)?),
            "block_rot" => Processor::BlockRot(
                v.get("rottable_blocks").map(BlockSet::parse).transpose()?,
                v.get("integrity").and_then(|x| x.as_f64()).ok_or("integrity")? as f32,
            ),
            "block_age" => Processor::BlockAge(v.get("mossiness").and_then(|x| x.as_f64()).ok_or("mossiness")? as f32),
            "gravity" => Processor::Gravity(
                Hm::from_name(v.get("heightmap").and_then(|x| x.as_str()).unwrap_or("WORLD_SURFACE_WG")).ok_or("heightmap")?,
                v.get("offset").and_then(Whole::whole).unwrap_or(0) as i32,
            ),
            "jigsaw_replacement" => Processor::JigsawReplacement,
            "protected_blocks" => Processor::Protected(BlockSet::parse(v.get("value").ok_or("value")?)?),
            "capped" => Processor::Capped(Box::new(Processor::parse(v.get("delegate").ok_or("delegate")?)?), IntP::parse(v.get("limit").ok_or("limit")?)?),
            "lava_submerged_block" => Processor::LavaSubmerged,
            "blackstone_replace" => Processor::BlackstoneReplace,
            "block_ignore" => Processor::BlockIgnore(known(v.get("blocks").ok_or("blocks")?, "blocks", |b| state_of(b).map(block_of))?),
            "nop" => Processor::Nop,
            t => return Err(format!("unknown processor {t}")),
        })
    }

    /// `BlockIgnoreProcessor` with blocks by name.
    pub fn ignore(names: &[&str]) -> Processor {
        Processor::BlockIgnore(names.iter().map(|n| block_index(n)).collect())
    }

    fn evaluates_entire_piece(&self) -> bool {
        matches!(self, Processor::Capped(..))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_block(&self, l: &Region, _target: P, reference: P, rel: P, info: BlockInfo, s: &Settings, r: &mut Random) -> Option<BlockInfo> {
        match self {
            Processor::Rule(rules) => {
                let mut rr = Random::legacy(pos_seed(info.pos.x, info.pos.y, info.pos.z));
                for rule in rules {
                    if rule.input.test(info.state, info.pos, &mut rr)
                        && (matches!(rule.location, RuleTest::Always) || rule.location.test(l.get(info.pos), info.pos, &mut rr))
                        && rule.position.test(info.pos, reference, &mut rr)
                    {
                        let _ = rel;
                        let nbt = rule.modifier.apply(&mut rr, info.nbt.clone());
                        return Some(BlockInfo { pos: info.pos, state: rule.output, nbt });
                    }
                }
                Some(info)
            }
            Processor::BlockRot(set, integrity) => {
                let rot = set.as_ref().is_none_or(|b| b.contains(info.state));
                if !rot {
                    return Some(info);
                }
                let keep = s.with_random(r, info.pos, |r| r.next_float() <= *integrity);
                keep.then_some(info)
            }
            Processor::BlockAge(mossiness) => {
                let m = *mossiness;
                let new = s.with_random(r, info.pos, |r| block_age(info.state, m, r));
                Some(match new {
                    Some(st) => BlockInfo { state: st, ..info },
                    None => info,
                })
            }
            Processor::Gravity(hm, offset) => {
                let h = l.height_at(*hm, info.pos.x, info.pos.z) + offset;
                Some(BlockInfo { pos: P::new(info.pos.x, h + rel.y, info.pos.z), ..info })
            }
            Processor::JigsawReplacement => {
                if block_of(info.state) != block_index("jigsaw") {
                    return Some(info);
                }
                let Some(nbt) = &info.nbt else { return Some(info) };
                let st = final_state(nbt)?;
                if block_of(st) == block_index("structure_void") { None } else { Some(BlockInfo { pos: info.pos, state: st, nbt: None }) }
            }
            Processor::Protected(set) => (!set.contains(l.get(info.pos))).then_some(info),
            Processor::Capped(..) => Some(info),
            Processor::LavaSubmerged => {
                let was_lava = block_of(l.get(info.pos)) == blocks().lava;
                if was_lava && !crate::data::behavior::full_block_shape(info.state) { Some(BlockInfo { state: blocks().s_lava, ..info }) } else { Some(info) }
            }
            Processor::BlackstoneReplace => Some(match blackstone(info.state) {
                Some(st) => BlockInfo { state: st, ..info },
                None => info,
            }),
            Processor::BlockIgnore(list) => (!list.contains(&block_of(info.state))).then_some(info),
            Processor::Nop => Some(info),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize(&self, l: &Region, pos: P, reference: P, original: &[P], processed: &mut [BlockInfo], s: &Settings, r: &mut Random) {
        let Processor::Capped(delegate, limit) = self else { return };
        if limit.max_inclusive() == 0 || processed.is_empty() || original.len() != processed.len() {
            return;
        }
        let mut rr = Random::legacy(l.seed).fork_positional().at(pos.x, pos.y, pos.z);
        let max = limit.sample(&mut rr).min(processed.len() as i32);
        if max < 1 {
            return;
        }
        let mut indices: Vec<usize> = (0..processed.len()).collect();
        shuffle(&mut indices, &mut rr);
        let mut replaced = 0;
        for i in indices {
            if replaced >= max {
                break;
            }
            let cur = processed[i].clone();
            if let Some(altered) = delegate.process_block(l, pos, reference, original[i], cur.clone(), s, r) {
                if altered != cur {
                    replaced += 1;
                    processed[i] = altered;
                }
            }
        }
    }
}

/// `BlockAgeProcessor.processBlock` replacement, if any.
fn block_age(s: u16, mossiness: f32, r: &mut Random) -> Option<u16> {
    let name = block_name(s);
    let pick = |r: &mut Random, non_mossy: [u16; 2], mossy: [u16; 2]| -> u16 {
        if r.next_float() < mossiness { mossy[r.next_int_bound(2) as usize] } else { non_mossy[r.next_int_bound(2) as usize] }
    };
    let random_stairs = |r: &mut Random, block: &str| -> u16 {
        let d = Dir::random_horizontal(r);
        let half = if r.next_int_bound(2) == 0 { "top" } else { "bottom" };
        with_prop(with_prop(default_state(block), "facing", d.name()), "half", half)
    };
    if matches!(name, "stone_bricks" | "stone" | "chiseled_stone_bricks") {
        if r.next_float() >= 0.5 {
            return None;
        }
        let non_mossy = [default_state("cracked_stone_bricks"), random_stairs(r, "stone_brick_stairs")];
        let mossy = [default_state("mossy_stone_bricks"), random_stairs(r, "mossy_stone_brick_stairs")];
        return Some(pick(r, non_mossy, mossy));
    }
    if in_tag(s, tag("stairs")) {
        if r.next_float() >= 0.5 {
            return None;
        }
        let non_mossy = [default_state("stone_slab"), default_state("stone_brick_slab")];
        let mossy = [with_properties_of(default_state("mossy_stone_brick_stairs"), s), default_state("mossy_stone_brick_slab")];
        return Some(pick(r, non_mossy, mossy));
    }
    if in_tag(s, tag("slabs")) {
        return (r.next_float() < mossiness).then(|| with_properties_of(default_state("mossy_stone_brick_slab"), s));
    }
    if in_tag(s, tag("walls")) {
        return (r.next_float() < mossiness).then(|| with_properties_of(default_state("mossy_stone_brick_wall"), s));
    }
    if name == "obsidian" {
        return (r.next_float() < 0.15).then(|| default_state("crying_obsidian"));
    }
    None
}

/// `BlockState.withPropertiesOf`: copies the properties both blocks have.
pub fn with_properties_of(target: u16, from: u16) -> u16 {
    let r = registry();
    let mut s = target;
    for (k, v) in r.props(from) {
        if has_prop(s, k) {
            s = with_prop(s, k, v);
        }
    }
    s
}

fn blackstone(s: u16) -> Option<u16> {
    let to = match block_name(s) {
        "cobblestone" | "mossy_cobblestone" => "blackstone",
        "stone" => "polished_blackstone",
        "stone_bricks" | "mossy_stone_bricks" => "polished_blackstone_bricks",
        "cobblestone_stairs" | "mossy_cobblestone_stairs" => "blackstone_stairs",
        "stone_stairs" => "polished_blackstone_stairs",
        "stone_brick_stairs" | "mossy_stone_brick_stairs" => "polished_blackstone_brick_stairs",
        "cobblestone_slab" | "mossy_cobblestone_slab" => "blackstone_slab",
        "smooth_stone_slab" | "stone_slab" => "polished_blackstone_slab",
        "stone_brick_slab" | "mossy_stone_brick_slab" => "polished_blackstone_brick_slab",
        "stone_brick_wall" | "mossy_stone_brick_wall" => "polished_blackstone_brick_wall",
        "cobblestone_wall" | "mossy_cobblestone_wall" => "blackstone_wall",
        "chiseled_stone_bricks" => "chiseled_polished_blackstone",
        "cracked_stone_bricks" => "cracked_polished_blackstone_bricks",
        "iron_bars" => "iron_chain",
        _ => return None,
    };
    let mut n = default_state(to);
    for k in ["facing", "half", "type"] {
        if has_prop(s, k) && has_prop(n, k) {
            n = with_prop(n, k, prop_value(s, k).unwrap());
        }
    }
    Some(n)
}

/// A processor list: a `worldgen/processor_list` id, or an inline list.
pub fn processor_list(v: &Value) -> Result<Vec<Arc<Processor>>, String> {
    static CACHE: OnceLock<RwLock<HashMap<String, Vec<Arc<Processor>>>>> = OnceLock::new();
    match v {
        Value::String(id) => {
            let cache = CACHE.get_or_init(Default::default);
            if let Some(l) = cache.read().unwrap().get(id.as_str()) {
                return Ok(l.clone());
            }
            let j =
                crate::data::items::datapack_json(&format!("worldgen/processor_list/{}", strip(id))).ok_or_else(|| format!("unknown processor list {id}"))?;
            let l = processor_list(&j)?;
            cache.write().unwrap().insert(id.clone(), l.clone());
            Ok(l)
        }
        Value::Object(o) => match o.get("processors") {
            Some(p) => processor_list(p),
            None => Ok(vec![Arc::new(Processor::parse(v)?)]),
        },
        Value::Array(a) => a.iter().map(|p| Processor::parse(p).map(Arc::new)).collect(),
        _ => Err("bad processor list".into()),
    }
}

// ---------------------------------------------------------------- pieces

/// `TemplateStructurePiece`.
pub struct TemplatePiece {
    pub b: PieceBase,
    pub name: String,
    pub template: Arc<Template>,
    pub settings: Settings,
    pub pos: P,
}

impl TemplatePiece {
    pub fn new(ty: &'static str, gen_depth: i32, location: &str, name: String, settings: Settings, pos: P) -> Self {
        let template = get(location);
        let bb = template.bounding_box_for(&settings, pos);
        let mut b = PieceBase::new(ty, gen_depth, bb);
        b.set_orientation(Some(Dir::North));
        TemplatePiece { b, name, template, settings, pos }
    }

    pub fn save(&self, t: &mut Compound) {
        t.insert("TPX", Tag::Int(self.pos.x));
        t.insert("TPY", Tag::Int(self.pos.y));
        t.insert("TPZ", Tag::Int(self.pos.z));
        t.insert("Template", Tag::String(self.name.clone()));
    }

    /// A saved piece's name (`Template`) and place.
    pub fn read(c: &Compound) -> Option<(&str, P)> {
        let at = |k: &str| c.int(k).unwrap_or(0) as i32;
        Some((c.str("Template")?, P::new(at("TPX"), at("TPY"), at("TPZ"))))
    }

    /// `postProcess`; `marker` is `handleDataMarker`.
    pub fn place(
        &mut self,
        w: &mut Region,
        r: &mut Random,
        cbb: &BoundingBox,
        ref_pos: P,
        mut marker: impl FnMut(&str, P, &mut Region, &mut Random, &BoundingBox),
    ) {
        self.settings.bb = Some(*cbb);
        self.b.bb = self.template.bounding_box_for(&self.settings, self.pos);
        if !self.template.place_in_world(w, self.pos, ref_pos, &self.settings, r, 2) {
            return;
        }
        for m in self.template.filter_blocks(self.pos, &self.settings, block_index("structure_block"), r) {
            let Some(nbt) = &m.nbt else { continue };
            if nbt.str("mode").is_some_and(|s| s.eq_ignore_ascii_case("data")) {
                marker(nbt.str("metadata").unwrap_or(""), m.pos, w, r, cbb);
            }
        }
        for j in self.template.filter_blocks(self.pos, &self.settings, block_index("jigsaw"), r) {
            let Some(nbt) = &j.nbt else { continue };
            w.set(j.pos, final_state(nbt).unwrap_or(blocks().s_air), 3);
        }
    }

    pub fn move_by(&mut self, dx: i32, dy: i32, dz: i32) {
        self.b.bb.move_by(dx, dy, dz);
        self.pos = self.pos.offset(dx, dy, dz);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reading a file's blocks straight from its bytes gives what its tags give.
    #[test]
    fn templates_read_from_bytes_are_those_read_from_tags() {
        let mut n = 0;
        for id in ids().iter().filter_map(|id| id.strip_prefix("minecraft:")) {
            let Some(raw) = crate::vanilla::structures().get(id) else { continue };
            let raw = if raw.starts_with(&[0x1f, 0x8b]) {
                use std::io::Read as _;
                let mut out = Vec::new();
                flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out).unwrap();
                out
            } else {
                raw.to_vec()
            };
            let (a, b) = (read(&raw).unwrap(), Template::from_nbt(&crate::nbt::read_root(&raw).unwrap()));
            assert_eq!(a.palettes, b.palettes, "{id}");
            assert_eq!((format!("{:?} {:?}", a.size, a.entities), a.author), (format!("{:?} {:?}", b.size, b.entities), b.author), "{id}");
            n += 1;
        }
        assert!(n > 1000, "{n}");
        // Cut short, it is no template (and no panic).
        let raw = crate::vanilla::structures().get("igloo/top").unwrap();
        assert!((0..raw.len()).step_by(7).all(|n| parse(&raw[..n]).is_none()));
    }

    /// Vanilla's answers to `/place template` for things that look these ways.
    #[test]
    fn entities_of_templates_are_turned_as_vanillas() {
        let as_saved = |yaw: f32| turned(yaw, &Settings::default());
        assert_eq!([194.0, 540.0, -200.0, 10.0, 270.0, -90.0].map(as_saved), [-526.0, -540.0, 520.0, 10.0, -450.0, -90.0]);
        let half = Settings { rotation: Rotation::Cw180, mirror: Mirror::FrontBack, ..Default::default() };
        assert_eq!([10.0, 194.0].map(|yaw| turned(yaw, &half)), [170.0, -14.0]);
    }

    #[test]
    fn templates_load_in_vanilla_order() {
        let t = get("minecraft:igloo/top");
        assert_eq!((t.size.x, t.size.y, t.size.z), (7, 5, 8));
        assert_eq!(t.palettes.len(), 1);
        let pal: Vec<BlockInfo> = t.palettes[0].iter().collect();
        // full blocks first, then the rest, then block entities; each by y, x, z
        let first_other = pal.iter().position(|b| !crate::data::behavior::full_block_shape(b.state) || b.nbt.is_some()).unwrap();
        assert!(pal[..first_other].windows(2).all(|w| (w[0].pos.y, w[0].pos.x, w[0].pos.z) <= (w[1].pos.y, w[1].pos.x, w[1].pos.z)));
        assert!(pal.last().unwrap().nbt.is_some());
        let mut n = 0;
        for name in ids() {
            let t = get(&name);
            assert!(!t.palettes.is_empty(), "{name}");
            n += 1;
        }
        assert!(n > 1000);
    }

    #[test]
    fn save_reads_back() {
        for id in ["minecraft:igloo/top", "minecraft:end_city/ship", "minecraft:shipwreck/rightsideup_full"] {
            let t = get(id);
            let back = Template::from_nbt(&t.save());
            assert_eq!(back.size, t.size, "{id}");
            assert_eq!(back.palettes, t.palettes, "{id}");
            assert_eq!(back.entities.len(), t.entities.len(), "{id}");
        }
    }

    #[test]
    fn tidy_drops_what_can_be_read_again() {
        let (id, own) = ("minecraft:igloo/top", "test:tidy_own");
        let before = Template::from_nbt(&get(id).save());
        store(own, Template::from_nbt(&before.save()));
        let here = |id: &str| matches!(cache().read().unwrap()[id], Known::Here { .. });
        tidy();
        assert!(here(id), "asked for since the last look");
        let held = get("minecraft:igloo/bottom");
        tidy();
        assert!(!here(id) && here(own), "unused: the shipped one goes, the world's own stays");
        tidy();
        assert!(here("minecraft:igloo/bottom"), "someone still has it");
        drop(held);
        tidy();
        assert!(!here("minecraft:igloo/bottom"));
        let again = get(id);
        assert_eq!((again.size, &again.palettes, again.entities.len()), (before.size, &before.palettes, before.entities.len()));
        assert!(Arc::ptr_eq(&again, &get(id)));
        assert!(find("minecraft:no/such").is_none());
        tidy();
        assert!(find("minecraft:no/such").is_none());
    }

    #[test]
    fn names_of_files() {
        for (path, fine) in [("a/b.c.nbt", true), ("...nbt", true), ("a/.nbt", true), ("..", false), ("a//b.nbt", false), ("../a.nbt", false), ("a./b.nbt", false), ("con.nbt", false), ("com1.nbt", false), ("com0.nbt", true), ("constant.nbt", true), ("A.nbt", false)] {
            assert_eq!(path.split('/').all(portable), fine, "{path}");
        }
    }

    #[test]
    fn processor_lists_parse() {
        for p in crate::data::items::datapack_list("worldgen/processor_list/") {
            let id = p.strip_prefix("worldgen/processor_list/").unwrap();
            processor_list(&Value::String(format!("minecraft:{id}"))).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        // A block as older versions wrote it is no block (a pack with one does not load).
        let rule = |to: Value| {
            let always = |k: &str| serde_json::json!({k: "minecraft:always_true"});
            processor_list(&serde_json::json!({"processors": [{"processor_type": "minecraft:rule", "rules": [{"input_predicate": always("predicate_type"), "location_predicate": always("predicate_type"), "output_state": to}]}]})).err()
        };
        assert_eq!(rule(serde_json::json!("minecraft:oak_slab")), None);
        assert_eq!(rule(serde_json::json!({"id": "minecraft:oak_slab", "properties": {"type": "top"}})), None);
        assert!(rule(serde_json::json!({"Name": "minecraft:oak_slab"})).unwrap().starts_with("No key id"));
    }

    /// What cannot be read of where a rule holds is passed over; a range with nothing in it is not.
    #[test]
    fn a_rule_by_distance_needs_one() {
        let rule = |position: Value| {
            let always = serde_json::json!({"predicate_type": "minecraft:always_true"});
            let rule = serde_json::json!({"input_predicate": always, "location_predicate": always, "output_state": "minecraft:stone", "position_predicate": position});
            processor_list(&serde_json::json!([{"processor_type": "minecraft:rule", "rules": [rule]}])).map(|l| match &*l[0] {
                Processor::Rule(r) => !matches!(r[0].position, PosTest::Always),
                _ => panic!("another processor"),
            })
        };
        for kind in ["linear_pos", "minecraft:axis_aligned_linear_pos"] {
            assert_eq!(rule(serde_json::json!({"predicate_type": kind, "max_chance": 0.05, "max_dist": 100})), Ok(true));
            assert_eq!(rule(serde_json::json!({"predicate_type": kind, "max_dist": null})), Err("Invalid range: [0,0]".into()));
            assert_eq!(rule(serde_json::json!({"predicate_type": kind, "min_dist": 7, "max_dist": 4294967299i64})), Err("Invalid range: [7,3]".into()));
            assert_eq!(rule(serde_json::json!({"predicate_type": kind, "min_chance": "no", "max_dist": 0})), Ok(false));
        }
        assert_eq!(rule(serde_json::json!({"predicate_type": "axis_aligned_linear_pos", "axis": "w"})), Ok(false));
        assert_eq!(rule(serde_json::json!({"max_dist": 0})), Ok(false));
    }

    /// Those of a Bedrock add-on name blocks as Bedrock does. A rule about one that is not there is left out alone.
    #[test]
    fn processors_with_blocks_by_bedrocks_names() {
        let bedrocks = |name: &str, states: Value| serde_json::json!({"flint:bedrock": name, "states": states});
        let rule = |test: Value, to: Value| serde_json::json!({"input_predicate": test, "location_predicate": {"predicate_type": "minecraft:always_true"}, "output_state": to});
        let block = |name: &str| serde_json::json!({"predicate_type": "minecraft:block_match", "block": bedrocks(name, serde_json::json!({}))});
        let state = |name: &str, states: Value| serde_json::json!({"predicate_type": "minecraft:blockstate_match", "block_state": bedrocks(name, states)});
        let list = processor_list(&serde_json::json!({"processors": [{"processor_type": "minecraft:rule", "rules": [
            rule(block("minecraft:grass_path"), bedrocks("minecraft:oak_log", serde_json::json!({"pillar_axis": "x"}))),
            rule(block("minecraft:no_such_block"), bedrocks("minecraft:stone", serde_json::json!({}))),
            rule(state("minecraft:oak_stairs", serde_json::json!({"weirdo_direction": 0, "upside_down_bit": true})), bedrocks("minecraft:stone", serde_json::json!({}))),
        ]}, {"processor_type": "minecraft:block_ignore", "blocks": [bedrocks("minecraft:water", serde_json::json!({})), bedrocks("minecraft:gone", serde_json::json!({}))]}]}));
        let list = list.unwrap();
        let (Processor::Rule(rules), Processor::BlockIgnore(ignored)) = (&*list[0], &*list[1]) else { panic!("other processors") };
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].output, super::super::piece::parse_state("oak_log[axis=x]"));
        let mut r = Random::legacy(1);
        let mut takes = |rule: usize, text: &str| rules[rule].input.test(super::super::piece::parse_state(text), P::new(0, 0, 0), &mut r);
        assert!(takes(0, "dirt_path") && !takes(0, "dirt"));
        // (What Bedrock does not know of a block does not matter.)
        assert!(takes(1, "oak_stairs[facing=east,half=top]") && takes(1, "oak_stairs[facing=east,half=top,waterlogged=true]") && !takes(1, "oak_stairs[facing=west,half=top]"));
        assert_eq!(ignored[..], [block_index("water")]);
    }

    /// A jigsaw block of somebody else's that names no block leaves none, and does not end the server.
    #[test]
    fn what_a_jigsaw_block_becomes() {
        let of = |text: &str| {
            let mut c = Compound::new();
            c.insert("final_state", Tag::String(text.into()));
            final_state(&c)
        };
        assert_eq!(final_state(&Compound::new()), Some(blocks().s_air));
        assert_eq!(of("minecraft:oak_stairs[facing=east, half=top]"), Some(super::super::piece::parse_state("oak_stairs[facing=east,half=top]")));
        assert_eq!([of("minecraft:nothing"), of("oak_stairs[facing=up]"), of("stone[lit=true]"), of("oak_stairs[facing"), of("")], [None; 5]);
    }
}
