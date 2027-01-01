//! Blocks of the game's own that a Java resource pack gives a look of their own (`blockstates/note_block.json`,
//! `models/block/`), for players on Bedrock. Their game draws each of its blocks in one way, and knows nothing of much that
//! only Java tells apart: which note a note block plays, say. So each look that a pack has is a block of Flint's own there, with
//! the pack's boxes and pictures. The world knows nothing of it: a note block stays one, and only the number that Bedrock's
//! games are told for that state is another (`data::java_to_bedrock`).
//!
//! What the game does by itself with a block goes by its name there: it opens chests, climbs ladders, slides on ice. Blocks of
//! that kind keep the game's own look (`needs_its_name`).

use super::content::{self, FULL_CUBE, HOLES};
use super::item_looks::shape::{Boxes, Files, Part};
use super::models::{self, Face, FaceTex};
use super::moving::Tiles;
use super::pack_files::{Extra, joined};
use super::{item_looks, sounds};
use crate::data::blocks::{Registry, flag, registry};
use crate::data::sounds::{BlockSounds, block_sounds};
use crate::skin::image::Image;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// Bedrock's players are told of so many looks at most: each is a block that their game has to keep.
const MOST: usize = 4096;
/// So many looks at most are in one block: a property has no more values there.
const MOST_IN_ONE: usize = 16;
/// What the blocks are called, each with its number behind it.
const NAME: &str = "flint:block_look_";
/// The picture of what is not to be seen, among the others.
const NOTHING: &str = "flint:nothing";

/// How a block is drawn on Bedrock.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub geometry: String,
    /// Which of its faces a neighbour hides, by the name of that file in the pack. Empty: none.
    pub culling: String,
    /// Whether some of it goes beside the same block, whichever look that has: then all looks of a block are one there.
    pub joins: bool,
    /// Its pictures by the name that its boxes have for them (`*`: all others): which one of the block atlas, and by what of the
    /// place it stands at it is coloured.
    pub pictures: Vec<(String, String, &'static str)>,
    pub render: &'static str,
    /// Darker in its corners where blocks meet.
    pub corners: bool,
    /// The picture of the bits that fly when it breaks.
    pub bits: (String, &'static str),
}

/// The looks that the packs have, as blocks.
#[derive(Default, PartialEq)]
pub struct Looks {
    /// What each is called, and what StartGame says of it.
    pub blocks: Vec<(String, Vec<u8>)>,
    /// `data::java_to_bedrock` with them in it.
    pub ids: Vec<u32>,
}

impl Looks {
    /// Whether the packs have a look for this state that Bedrock's players are told of.
    pub fn has(&self, state: u16) -> bool {
        self.ids.get(state as usize) != crate::data::bedrock_blocks().get(state as usize)
    }
}

/// Whether Bedrock's players are told of a state as of a block with a look of a pack.
pub fn has(state: u16) -> bool {
    content::get().and_then(|c| c.block_looks.as_ref()).is_some_and(|l| l.has(state))
}

/// Whether a file of a resource pack says how the game's own blocks look, by its path below `assets/`.
pub fn is_told_of(path: &str) -> bool {
    (path.starts_with("minecraft/blockstates/") || path.starts_with("minecraft/models/block/")) && path.ends_with(".json")
}

/// The looks that the packs have, if any. Their files go to those of Bedrock's pack. `first`: the number of the first block.
pub fn make(packs: &mut Extra, first: i32) -> Option<Looks> {
    if !packs.java.keys().filter_map(|path| path.strip_prefix("assets/")).any(is_told_of) {
        return None;
    }
    let games = match crate::vanilla::client::blocks() {
        Ok(all) => all.into_iter().collect(),
        Err(e) => {
            log::warn!("plugins: Bedrock players see the game's own blocks as the game has them, whatever the resource packs say: {e}");
            return None;
        }
    };
    let (looks, notes) = find(&packs.java, &item_looks::games(), &games, first, &mut packs.bedrock);
    for why in notes.iter().take(5) {
        log::warn!("plugins: a look that a resource pack has for blocks is not for Bedrock players: {why}");
    }
    if notes.len() > 5 {
        log::warn!("plugins: and {} more like these", notes.len() - 5);
    }
    if !looks.blocks.is_empty() {
        log::info!("plugins: Bedrock players see {} look(s) that resource packs have for blocks", looks.blocks.len());
    }
    (!looks.blocks.is_empty()).then_some(looks)
}

/// A model in one of the ways that `blockstates/` lets it stand.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Stands {
    model: String,
    /// How it is turned round each axis, in degrees.
    turned: [i32; 3],
    /// Its pictures do not turn along.
    locked: bool,
    /// How often it is taken, where there are several.
    weight: i64,
}

impl Stands {
    fn read(v: &Json) -> Option<Stands> {
        let turn = |axis: &str| (v[axis].as_i64().unwrap_or(0).rem_euclid(360) / 90 * 90) as i32;
        Some(Stands {
            model: item_looks::shape::full(v["model"].as_str()?),
            turned: ["x", "y", "z"].map(turn),
            locked: v["uvlock"].as_bool().unwrap_or(false),
            weight: v["weight"].as_i64().unwrap_or(1),
        })
    }

    fn stands_like(&self, o: &Stands) -> bool {
        self.turned == o.turned && (self.locked == o.locked || self.turned == [0; 3])
    }
}

/// What `blockstates/` says of a state: what it is made from, and for each part one or several to choose from.
fn parts(says: &Json, prop: &dyn Fn(&str) -> Option<&'static str>) -> Option<Vec<Vec<Stands>>> {
    let some = |v: &Json| match v {
        Json::Array(all) => all.iter().filter_map(Stands::read).collect::<Vec<_>>(),
        one => Stands::read(one).into_iter().collect(),
    };
    if let Some(all) = says["variants"].as_object() {
        let fits = |key: &str| {
            key.split(',').filter(|part| !part.is_empty()).all(|part| part.split_once('=').is_some_and(|(name, value)| prop(name.trim()) == Some(value.trim())))
        };
        return all.iter().find(|(key, _)| fits(key)).map(|(_, v)| vec![some(v)]);
    }
    let all = says["multipart"].as_array()?;
    Some(all.iter().filter(|part| part.get("when").is_none_or(|when| holds(when, prop, 0))).map(|part| some(&part["apply"])).collect())
}

/// Whether a condition of a `multipart` holds.
fn holds(when: &Json, prop: &dyn Fn(&str) -> Option<&'static str>, deep: usize) -> bool {
    let Some(when) = when.as_object().filter(|_| deep < 8) else { return false };
    let each = |v: &Json, any: bool| {
        let mut all = v.as_array().into_iter().flatten().map(|v| holds(v, prop, deep + 1));
        if any { all.any(|v| v) } else { all.all(|v| v) }
    };
    when.iter().all(|(name, value)| match name.as_str() {
        "OR" => each(value, true),
        "AND" => each(value, false),
        _ => {
            let value = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            let (value, not) = value.strip_prefix('!').map_or((value.as_str(), false), |v| (v, true));
            prop(name).is_some_and(|have| value.split('|').any(|v| v == have) != not)
        }
    })
}

/// Models by their names, each read once.
struct Models<'a> {
    files: Files<'a>,
    read: HashMap<String, Result<Rc<Boxes>, String>>,
}

impl Models<'_> {
    fn get(&mut self, id: &str) -> Result<Rc<Boxes>, String> {
        if let Some(have) = self.read.get(id) {
            return have.clone();
        }
        let read = Boxes::read(id, &self.files).map(Rc::new);
        self.read.insert(id.to_string(), read.clone());
        read
    }
}

/// The looks in these files that the game's own blocks do not have. `games`: its models and pictures; `blocks`: what it says
/// of its own blocks. Also why some cannot be told of.
fn find(
    packs: &BTreeMap<String, Vec<u8>>,
    games: &(dyn Fn(&str) -> Option<Vec<u8>> + Sync),
    blocks: &HashMap<String, String>,
    first: i32,
    into: &mut BTreeMap<String, Vec<u8>>,
) -> (Looks, BTreeSet<String>) {
    let nothing = BTreeMap::new();
    let mut theirs = Models { files: Files::of(packs, games), read: HashMap::new() };
    let mut its = Models { files: Files::of(&nothing, games), read: HashMap::new() };
    let mut atlas = Atlas::default();
    let mut drawn: HashMap<(Vec<Stands>, Vec<Colour>, bool), Option<Drawn>> = HashMap::new();
    let mut looks = Looks { blocks: Vec::new(), ids: crate::data::bedrock_blocks().to_vec() };
    let mut known: HashMap<(Vec<u8>, &'static str), Option<String>> = HashMap::new();
    let mut heard: BTreeMap<String, &'static BlockSounds> = BTreeMap::new();
    let mut named = Map::new();
    let (mut notes, mut stay, mut too_many) = (BTreeSet::new(), BTreeSet::new(), 0);
    let r = registry();
    for block in &r.blocks[..r.vanilla_blocks] {
        let read = |text: &[u8]| serde_json::from_slice::<Json>(text).ok();
        let Some(own) = blocks.get(block.name).and_then(|text| read(text.as_bytes())) else { continue };
        let new = packs.get(&format!("assets/minecraft/blockstates/{}.json", block.name)).and_then(|bytes| read(bytes));
        // The looks that it has, and which one each of its states has.
        let (mut has, mut shown): (Vec<(crate::nbt::Compound, bool)>, Vec<(u16, usize)>) = (Vec::new(), Vec::new());
        for state in block.base..block.base + block.state_count() {
            if r.info(state).has(flag::AIR) {
                continue;
            }
            let prop = |name: &str| r.prop(state, name);
            let Some(own) = parts(&own, &prop) else { continue };
            // (A state that a pack says nothing of has the look that the packs below it say.)
            let new = new.as_ref().and_then(|new| parts(new, &prop)).unwrap_or_else(|| own.clone());
            // Of several to choose from by place Bedrock's players see the one that is most often taken.
            let new: Vec<Stands> = new.iter().filter_map(|some| some.iter().rev().max_by_key(|s| s.weight).cloned()).collect();
            let own: Vec<Vec<Stands>> = own.into_iter().filter(|some| !some.is_empty()).collect();
            let mut is_own = |new: &Stands, own: &Vec<Stands>| {
                let boxes = theirs.get(&new.model);
                own.iter().any(|own| {
                    let same = match (&boxes, its.get(&own.model)) {
                        (Ok(a), Ok(b)) => a.is_like(&b),
                        (Err(_), Err(_)) => new.model == own.model,
                        _ => false,
                    };
                    same && new.stands_like(own)
                })
            };
            if new.len() == own.len() && new.iter().zip(&own).all(|(new, own)| is_own(new, own)) {
                continue;
            }
            if needs_its_name(r, state) {
                stay.insert(block.name);
                continue;
            }
            let colours: Vec<Colour> = (0..3).map(|index| colour(block.name, &prop, index)).collect();
            let n = drawn.len();
            let look = drawn.entry((new, colours, hides_its_kind(r, state))).or_insert_with_key(|(new, colours, alike)| {
                let made = whole(new, &mut theirs).and_then(|boxes| atlas.draws(&boxes, colours, &theirs.files, n, *alike));
                made.map_err(|why| notes.extend((!why.is_empty()).then(|| format!("{}: {why}", block.name)))).ok()
            });
            let Some(look) = look else { continue };
            // (What is the same but for its number is the same look.)
            let says = crate::bedrock::block_look(state, look);
            let n = has.iter().position(|(have, _)| *have == says).unwrap_or_else(|| {
                has.push((says, look.joins));
                has.len() - 1
            });
            shown.push((state, n));
        }
        // One block for each look, or one for all of them if some of it goes beside the same block: a pane that ends is the same
        // as one that goes on.
        let one = (2..=MOST_IN_ONE).contains(&has.len()) && has.iter().any(|(_, joins)| *joins);
        let one = one.then(|| crate::bedrock::block_looks_in_one(&has.iter().map(|(says, _)| says).collect::<Vec<_>>())).flatten();
        for (state, n) in shown {
            let sound = block_sounds(state).filter(|_| !r.info(state).has(flag::LIQUID));
            let sounds_like = sound.map_or("", |s| s.name);
            let define = |number: i32| {
                let mut out = Vec::new();
                crate::nbt::write_bedrock_network(&crate::bedrock::block_numbered(one.as_ref().unwrap_or(&has[n].0), number), &mut out);
                out
            };
            let name = known.entry((define(0), sounds_like)).or_insert_with(|| {
                let n = looks.blocks.len();
                if n >= MOST {
                    return None;
                }
                let name = format!("{NAME}{n}");
                if let Some(sound) = sound {
                    let group = format!("flint_look.{sounds_like}");
                    named.insert(name.clone(), json!({ "sound": group }));
                    heard.insert(group, sound);
                }
                looks.blocks.push((name.clone(), define(first + n as i32)));
                Some(name)
            });
            match name {
                Some(name) if one.is_some() => looks.ids[state as usize] = crate::data::bedrock_state_hash(name, &[(crate::bedrock::LOOK, &n.to_string())]),
                Some(name) => looks.ids[state as usize] = crate::data::bedrock_block_hash(name),
                None => too_many += 1,
            }
        }
    }
    if !stay.is_empty() {
        let names = stay.iter().take(8).copied().collect::<Vec<_>>().join(", ");
        let more = if stay.len() > 8 { format!(" and {} more", stay.len() - 8) } else { String::new() };
        notes.insert(format!("their game has to know these blocks by their names, and draws them as its own: {names}{more}"));
    }
    if too_many > 0 {
        notes.insert(format!("there are more than {MOST}; {too_many} states of blocks are left out"));
    }
    if looks.blocks.is_empty() {
        return (looks, notes);
    }
    let Atlas { tiles, mut files, .. } = atlas;
    tiles.write(&mut files);
    named.insert("format_version".into(), json!([1, 1, 0]));
    files.push(("blocks.json".into(), Json::from(named).to_string().into_bytes()));
    let heard = heard.iter().map(|(group, sound)| (group.as_str(), (*sound).clone()));
    if let Some(heard) = sounds::bedrock_blocks(heard, &[]) {
        files.push(("sounds.json".into(), heard.to_string().into_bytes()));
    }
    for (path, bytes) in files {
        let both = into.get(&path).and_then(|have| joined(&path, have, &bytes));
        into.insert(path, both.unwrap_or(bytes));
    }
    (looks, notes)
}

/// Whether Bedrock's game has to know a block by its name, since it does something with it by itself: it opens a screen, lets
/// one climb or slide, or draws what is in it.
fn needs_its_name(r: &Registry, state: u16) -> bool {
    const THOSE: [&str; 41] = [
        "crafting_table", "cartography_table", "smithing_table", "loom", "stonecutter", "grindstone", "anvil", "chipped_anvil", "damaged_anvil",
        "piston", "sticky_piston", "piston_head", "moving_piston",
        "nether_portal", "end_portal", "end_gateway", "fire", "soul_fire", "bubble_column",
        "slime_block", "honey_block", "cobweb", "soul_sand", "powder_snow", "sweet_berry_bush",
        "ice", "packed_ice", "blue_ice", "frosted_ice", "brittle_ice",
        "ladder", "vine", "twisting_vines", "twisting_vines_plant", "weeping_vines", "weeping_vines_plant", "cave_vines", "cave_vines_plant", "scaffolding",
        "barrier", "structure_void",
    ];
    let (info, name) = (r.info(state), r.block_of(state).name);
    info.has(flag::BLOCK_ENTITY | flag::LIQUID | flag::SHAPE_BY_ENTITY | flag::SHAPE_BY_PLACE) || THOSE.contains(&name) || name == "light" || name.ends_with("_bed")
}

/// What a picture with a `tintindex` is taken times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Colour {
    None,
    /// By the place it stands at, as Bedrock calls that.
    Place(&'static str),
    Is([u8; 3]),
}

/// The colour that the game gives a block's pictures with this `tintindex` (`BlockColors`).
fn colour(block: &str, prop: &dyn Fn(&str) -> Option<&'static str>, index: i64) -> Colour {
    let number = |name: &str| prop(name).and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
    match (block, index) {
        ("pink_petals" | "wildflowers", 1) => Colour::Place("grass"),
        (_, 1..) => Colour::None,
        ("large_fern" | "tall_grass" | "fern" | "short_grass" | "potted_fern" | "bush" | "grass_block" | "sugar_cane", _) => Colour::Place("grass"),
        ("spruce_leaves", _) => Colour::Place("evergreen_foliage"),
        ("birch_leaves", _) => Colour::Place("birch_foliage"),
        ("oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" | "vine", _) => Colour::Place("default_foliage"),
        ("leaf_litter", _) => Colour::Place("dry_foliage"),
        ("water_cauldron", _) => Colour::Place("water"),
        ("attached_melon_stem" | "attached_pumpkin_stem", _) => Colour::Is([0xe0, 0xc7, 0x1c]),
        ("melon_stem" | "pumpkin_stem", _) => {
            let age = number("age").min(7);
            Colour::Is([age * 32, 255 - age * 8, age * 4])
        }
        ("lily_pad", _) => Colour::Is([0x20, 0x80, 0x30]),
        ("redstone_wire", _) => {
            let f = number("power").min(15) as f32 / 15.0;
            let red = f * 0.6 + if f > 0.0 { 0.4 } else { 0.3 };
            Colour::Is([red, f * f * 0.7 - 0.5, f * f * 0.6 - 0.7].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8))
        }
        _ => Colour::None,
    }
}

/// All that a state is made from, in one, each part standing as it is said.
fn whole(all: &[Stands], models: &mut Models) -> Result<Boxes, String> {
    let mut out = Boxes { corners: true, ..Boxes::default() };
    for one in all {
        let boxes = models.get(&one.model)?;
        out.corners &= boxes.corners;
        out.bits = out.bits.or_else(|| boxes.bits.clone());
        let keys: Vec<usize> = boxes
            .pictures
            .iter()
            .map(|picture| {
                out.pictures.iter().position(|p| p == picture).unwrap_or_else(|| {
                    out.pictures.push(picture.clone());
                    out.pictures.len() - 1
                })
            })
            .collect();
        let turn = quarters(one.turned);
        for part in &boxes.parts {
            let mut part = turned(part, &turn, one.locked);
            part.faces.iter_mut().for_each(|(_, tex)| tex.key = keys[tex.key]);
            out.parts.push(part);
        }
    }
    Ok(out)
}

type Turn = [[f32; 3]; 3];

/// A model turned as `blockstates/` says it: round x first, then y, then z, each with the clock.
fn quarters([x, y, z]: [i32; 3]) -> Turn {
    let of = |deg: i32| match deg.rem_euclid(360) {
        90 => (-1.0, 0.0),
        180 => (0.0, -1.0),
        270 => (1.0, 0.0),
        _ => (0.0f32, 1.0f32),
    };
    let ((sx, cx), (sy, cy), (sz, cz)) = (of(x), of(y), of(z));
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    times(&z, &times(&y, &x))
}

fn times(a: &Turn, b: &Turn) -> Turn {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn apply(m: &Turn, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
}

/// A box's own turn as one matrix: round x, then y, then z.
fn by_all([x, y, z]: [f32; 3]) -> Turn {
    let ((sx, cx), (sy, cy), (sz, cz)) = (x.to_radians().sin_cos(), y.to_radians().sin_cos(), z.to_radians().sin_cos());
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    times(&z, &times(&y, &x))
}

/// Which way a face looks, and which way its picture goes to the right and down, as Java lays it.
fn lies(face: Face) -> [[f32; 3]; 3] {
    match face {
        Face::Down => [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        Face::Up => [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        Face::North => [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
        Face::South => [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
        Face::West => [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        Face::East => [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]],
    }
}

const FACES: [Face; 6] = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East];

/// A box turned round the middle of its block by quarters. `locked`: its pictures stay as they lie in the world.
fn turned(part: &Part, turn: &Turn, locked: bool) -> Part {
    let at = |p: [f32; 3]| apply(turn, p.map(|v| v - 8.0)).map(|v| v + 8.0);
    let (a, b) = (at(part.from), at(part.to));
    let faces = part.faces.iter().map(|(face, tex)| {
        let [out, right, _] = lies(*face).map(|way| apply(turn, way));
        let same = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.5);
        let now = FACES.into_iter().find(|f| same(lies(*f)[0], out)).unwrap_or(*face);
        let [_, r, d] = lies(now);
        // How far the picture came round on the face where it is now.
        let by = [(0, r), (90, d), (180, r.map(|v| -v)), (270, d.map(|v| -v))].into_iter().find(|(_, way)| same(*way, right)).map_or(0, |(by, _)| by);
        let [u1, v1, u2, v2] = tex.uv;
        let tex = match (locked, by) {
            (false, _) => FaceTex { rotation: (tex.rotation + by) % 360, ..tex.clone() },
            (true, 90) => FaceTex { uv: [16.0 - v2, u1, 16.0 - v1, u2], ..tex.clone() },
            (true, 180) => FaceTex { uv: [16.0 - u2, 16.0 - v2, 16.0 - u1, 16.0 - v1], ..tex.clone() },
            (true, 270) => FaceTex { uv: [v1, 16.0 - u2, v2, 16.0 - u1], ..tex.clone() },
            _ => tex.clone(),
        };
        (now, tex)
    });
    Part {
        from: std::array::from_fn(|i| a[i].min(b[i])),
        to: std::array::from_fn(|i| a[i].max(b[i])),
        turned: part.turned.map(|(angles, origin)| {
            // The same turn, seen from where the block has been turned to.
            let back: Turn = std::array::from_fn(|i| std::array::from_fn(|j| turn[j][i]));
            let m = times(turn, &times(&by_all(angles), &back));
            let y = (-m[2][0]).clamp(-1.0, 1.0).asin();
            let (x, z) = match m[2][0].abs() > 0.99999 {
                true => (0.0, (-m[0][1]).atan2(m[1][1])),
                false => (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0])),
            };
            ([x, y, z].map(f32::to_degrees), at(origin))
        }),
        faces: faces.collect(),
        hidden: part.hidden.iter().map(|side| side.map(|side| looks_to(side, turn))).collect(),
        beside: part.beside.map(|side| looks_to(side, turn)),
    }
}

/// Which way a side looks when its block has been turned.
fn looks_to(side: Face, turn: &Turn) -> Face {
    let out = apply(turn, lies(side)[0]);
    FACES.into_iter().find(|f| (0..3).all(|i| (lies(*f)[0][i] - out[i]).abs() < 0.5)).unwrap_or(side)
}

/// How far these boxes reach.
fn reach(parts: &[Part]) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in parts {
        let turn = p.turned.map(|(angles, origin)| (by_all(angles), origin));
        for corner in 0..8 {
            let mut at: [f32; 3] = std::array::from_fn(|i| if corner >> i & 1 == 0 { p.from[i] } else { p.to[i] });
            if let Some((m, o)) = &turn {
                let from_there = apply(m, std::array::from_fn(|i| at[i] - o[i]));
                at = std::array::from_fn(|i| from_there[i] + o[i]);
            }
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(at[i]), hi[i].max(at[i]));
            }
        }
    }
    (lo, hi)
}

/// As it is written to a file, with nothing behind that nobody can see.
fn round(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0 + 0.0
}

/// What the one bone of all shapes is called.
const BONE: &str = "block";

/// The boxes as the geometry of a block (`models::block_geometry` has the frame), each picture under its number.
fn geometry(name: &str, parts: &[Part]) -> Json {
    let quarter = |tex: &FaceTex| matches!(tex.rotation, 90 | 270);
    let cube = |p: &Part| {
        let at = |a: [f32; 3]| [8.0 - a[0], a[1], a[2] - 8.0].map(round);
        let mut c = json!({
            "origin": at([p.to[0], p.from[1], p.from[2]]),
            "size": ([0, 1, 2].map(|i| round(p.to[i] - p.from[i]))),
        });
        if let Some(([x, y, z], origin)) = p.turned {
            c["pivot"] = json!(at(origin));
            c["rotation"] = json!([-x, -y, z].map(round));
        }
        let mut uv = Map::new();
        for (face, tex) in &p.faces {
            let [u1, v1, u2, v2] = tex.uv;
            let place = models::lay([u1, v1], [u2 - u1, v2 - v1], matches!(face, Face::Up | Face::Down), tex.rotation);
            let mut one = models::face_of(place, tex.rotation);
            one["material_instance"] = json!(instance(tex.key));
            uv.insert(face.java().into(), one);
        }
        c["uv"] = Json::Object(uv);
        c
    };
    json!({
        "format_version": if parts.iter().any(|p| p.faces.iter().any(|(_, tex)| quarter(tex))) { "1.21.0" } else { "1.12.0" },
        "minecraft:geometry": [{
            "description": {
                "identifier": format!("geometry.{name}"),
                "texture_width": 16,
                "texture_height": 16,
                "visible_bounds_width": 4,
                "visible_bounds_height": 4,
                "visible_bounds_offset": [0, 0.5, 0],
            },
            "bones": [{ "name": BONE, "pivot": [0, 0, 0], "cubes": parts.iter().map(cube).collect::<Vec<Json>>() }],
        }],
    })
}

fn instance(key: usize) -> String {
    format!("p{key}")
}

/// The pictures of all looks.
#[derive(Default)]
struct Atlas {
    tiles: Tiles,
    /// By their names and colours: what the atlas calls them, whether one can see through somewhere, and whether through some
    /// of it by half.
    known: HashMap<(String, Option<[u8; 3]>), Option<(String, [bool; 2])>>,
    /// The shapes, by what is in their files.
    shapes: HashMap<String, String>,
    /// What says which of their faces are hidden, in the same way.
    culled: HashMap<String, String>,
    /// The files of all these.
    files: Vec<(String, Vec<u8>)>,
}

impl Atlas {
    fn tile(&mut self, id: &str, colour: Option<[u8; 3]>, files: &Files) -> Result<(String, [bool; 2]), String> {
        let Atlas { tiles, known, files: out, .. } = self;
        let n = known.len();
        let have = known.entry((id.to_string(), colour)).or_insert_with(|| {
            let png = if id == NOTHING { Image::new(16, 16).encode_png() } else { files.tile(id, colour)? };
            let seen = Image::decode_png(&super::moving::still(&png)).ok()?;
            let clear = [seen.rgba.chunks_exact(4).any(|px| px[3] < 230), seen.rgba.chunks_exact(4).any(|px| (26..230).contains(&px[3]))];
            let name = format!("flint_block_look_{n}");
            tiles.add(name.clone(), format!("textures/blocks/flint_looks/{n}"), &png, out);
            Some((name, clear))
        });
        have.clone().ok_or_else(|| format!("there is no picture \"{id}\""))
    }

    /// The name of what says which faces of these boxes are hidden.
    fn culling(&mut self, parts: &[Part], alike: bool, n: usize) -> String {
        let Some(says) = culling("", parts, alike) else { return String::new() };
        let name = self.culled.entry(says.to_string()).or_insert_with(|| {
            let name = format!("flint:block_look_{n}");
            let says = culling(&name, parts, alike).unwrap_or_default().to_string();
            self.files.push((format!("block_culling/flint_block_look_{n}.json"), says.into_bytes()));
            name
        });
        name.clone()
    }

    /// How these boxes are drawn; the `n`th look. `alike`: beside another of the same kind its faces are hidden.
    fn draws(&mut self, boxes: &Boxes, colours: &[Colour], files: &Files, n: usize, alike: bool) -> Result<Drawn, String> {
        let taken = |index: Option<i64>| match index.map(|i| colours.get(i as usize).copied().unwrap_or(Colour::None)) {
            Some(Colour::Place(by)) => (None, by),
            Some(Colour::Is(colour)) => (Some(colour), "none"),
            _ => (None, "none"),
        };
        let used = |key: usize| boxes.parts.iter().any(|p| p.faces.iter().any(|(_, tex)| tex.key == key));
        let mut pictures = Vec::new();
        let mut clear = [false; 2];
        for (key, (id, index)) in boxes.pictures.iter().enumerate().filter(|(key, _)| used(*key)) {
            let (colour, by) = taken(*index);
            let (tile, holes) = self.tile(id, colour, files)?;
            clear = [clear[0] | holes[0], clear[1] | holes[1]];
            pictures.push((key, tile, by));
        }
        // (Packs hide blocks with models without anything.)
        let Some((_, first, by)) = pictures.first().cloned() else {
            let (tile, _) = self.tile(NOTHING, None, files)?;
            let bits = boxes.bits.as_ref().and_then(|id| self.tile(id, None, files).ok()).map_or_else(|| tile.clone(), |t| t.0);
            return Ok(Drawn { geometry: FULL_CUBE.into(), pictures: vec![("*".into(), tile, "none")], culling: String::new(), joins: false, render: HOLES, corners: false, bits: (bits, "none") });
        };
        let render = match clear {
            [_, true] => "blend",
            [true, _] => HOLES,
            _ => "opaque",
        };
        let bits = boxes.bits.as_ref().and_then(|id| {
            let index = boxes.pictures.iter().filter(|p| p.0 == *id).map(|p| p.1).next().flatten();
            let (colour, by) = taken(index);
            Some((self.tile(id, colour, files).ok()?.0, by))
        });
        let bits = bits.unwrap_or_else(|| (first.clone(), by));
        let mut told = vec![("*".to_string(), first.clone(), by)];
        let picture = |key: usize| pictures.iter().find(|p| p.0 == key).map(|(_, tile, by)| (tile.clone(), *by));
        if let Some(faces) = plain_cube(&boxes.parts) {
            told.extend(faces.into_iter().filter_map(|(face, key)| picture(key).map(|(tile, by)| (face.java().to_string(), tile, by))));
            return Ok(Drawn { geometry: FULL_CUBE.into(), culling: String::new(), joins: false, pictures: told, render, corners: boxes.corners, bits });
        }
        let (lo, hi) = reach(&boxes.parts);
        // (A plate or a leaf on a wall that is thinner than a pixel stands that much off it: Bedrock's game takes no shape of
        // which not one pixel lies in the block.)
        let by: [f32; 3] = std::array::from_fn(|i| if hi[i] < 1.0 { 1.0 - hi[i] } else { (15.0 - lo[i]).min(0.0) }).map(|by| if by.abs() <= 1.5 { by } else { 0.0 });
        let moved = |at: [f32; 3]| std::array::from_fn(|i| at[i] + by[i]);
        if let Some(why) = models::reach_problem(moved(lo), moved(hi)) {
            return Err(why);
        }
        let parts: Vec<Part> = boxes.parts.iter().map(|p| Part { from: moved(p.from), to: moved(p.to), turned: p.turned.map(|(turn, at)| (turn, moved(at))), faces: p.faces.clone(), hidden: p.hidden.clone(), beside: p.beside }).collect();
        told.extend(pictures.iter().map(|(key, tile, by)| (instance(*key), tile.clone(), *by)));
        let shape = geometry("", &parts).to_string();
        let name = self.shapes.entry(shape).or_insert_with(|| {
            let name = format!("flint_block_look_{n}");
            self.files.push((format!("models/blocks/{name}.geo.json"), geometry(&name, &parts).to_string().into_bytes()));
            name
        });
        let geometry = format!("geometry.{name}");
        let culling = self.culling(&parts, alike, n);
        let joins = !culling.is_empty() && (alike || parts.iter().any(|p| p.beside.is_some()));
        Ok(Drawn { geometry, culling, joins, pictures: told, render, corners: boxes.corners, bits })
    }
}

/// Which faces of these boxes a neighbour hides, as Bedrock's packs say it: a block that is full and that one cannot see
/// through, as on Java, and one of the same kind if `alike`. An edge goes beside the same block only. None: no face says so.
fn culling(name: &str, parts: &[Part], alike: bool) -> Option<Json> {
    let mut rules = Vec::new();
    for (cube, part) in parts.iter().enumerate() {
        for ((face, _), side) in part.faces.iter().zip(&part.hidden) {
            let rule = |side: Face| json!({ "direction": side.java(), "geometry_part": { "bone": BONE, "cube": cube, "face": face.java() } });
            if let Some(side) = side {
                let mut rule = rule(*side);
                if alike {
                    rule["condition"] = json!("same_block");
                }
                rules.push(rule);
            }
            if let Some(side) = part.beside {
                let mut rule = rule(side);
                rule["condition"] = json!("same_block");
                rule["cull_against_full_and_opaque"] = json!(false);
                rules.push(rule);
            }
        }
    }
    let says = json!({ "description": { "identifier": name }, "rules": rules });
    (!rules.is_empty()).then(|| json!({ "format_version": "1.21.80", "minecraft:block_culling_rules": says }))
}

/// Whether a face of a block is hidden beside another of the same kind: that is so for full blocks that one cannot see
/// through, and Java's game does it for glass, grates, ice, slime and honey (`HalfTransparentBlock`), for powder snow, and for
/// panes and bars (`IronBarsBlock`) where they go on.
fn hides_its_kind(r: &Registry, state: u16) -> bool {
    let (info, name) = (r.info(state), r.block_of(state).name);
    let whole = info.has(flag::SOLID_RENDER) && info.has(flag::CAN_OCCLUDE);
    whole
        || matches!(name, "glass" | "tinted_glass" | "ice" | "frosted_ice" | "slime_block" | "honey_block" | "powder_snow")
        || name.ends_with("_stained_glass")
        || name.ends_with("copper_grate")
        || name.ends_with("glass_pane")
        || name == "iron_bars"
        || name.ends_with("copper_bars")
}

/// The picture on each side of what is one full cube with whole pictures that are not turned: the game has a shape for that.
fn plain_cube(parts: &[Part]) -> Option<Vec<(Face, usize)>> {
    let [Part { from: [0.0, 0.0, 0.0], to: [16.0, 16.0, 16.0], turned: None, faces, .. }] = parts else { return None };
    let whole = |tex: &FaceTex| tex.uv == [0.0, 0.0, 16.0, 16.0] && tex.rotation == 0;
    (faces.len() == 6 && faces.iter().all(|(_, tex)| whole(tex))).then(|| faces.iter().map(|(face, tex)| (*face, tex.key)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::{Compound, Tag};
    use crate::plugin::item_looks::shape::Shape;

    fn png(colour: [u8; 4]) -> Vec<u8> {
        content::tests::png(16, colour)
    }

    /// A game with a few blocks, each a cube with a picture of its name.
    fn blocks() -> HashMap<String, String> {
        let cube = |name: &str| (name.to_string(), format!(r#"{{"variants":{{"":{{"model":"minecraft:block/{name}"}}}}}}"#));
        let mut all: HashMap<String, String> = ["note_block", "stone", "chest", "tripwire", "grass_block"].map(cube).into();
        let stairs = r#"{"variants":{"facing=east,half=bottom,shape=straight":{"model":"block/stairs"},"facing=south,half=bottom,shape=straight":{"model":"block/stairs","y":90,"uvlock":true}}}"#;
        all.insert("oak_stairs".into(), stairs.into());
        all
    }

    fn games(id: &str) -> Option<Vec<u8>> {
        let stairs = r##"{"textures":{"all":"block/stone","particle":"#all"},"elements":[{"from":[0,0,0],"to":[16,8,16],"faces":{"up":{"texture":"#all"}}}]}"##;
        match id {
            "block/stairs.json" => Some(stairs.into()),
            "block/note_block" | "block/stone" | "block/grass_block" | "block/tripwire" => Some(png([90, 90, 90, 255])),
            _ => None,
        }
    }

    fn found(files: &[(&str, &str)], pictures: &[(&str, Vec<u8>)]) -> (Looks, BTreeSet<String>, BTreeMap<String, Vec<u8>>) {
        let texts = files.iter().map(|(path, text)| (format!("assets/{path}"), text.as_bytes().to_vec()));
        let packs = texts.chain(pictures.iter().map(|(path, png)| (format!("assets/{path}"), png.clone()))).collect();
        let mut into = BTreeMap::new();
        let (looks, notes) = find(&packs, &games, &blocks(), 10_000, &mut into);
        (looks, notes, into)
    }

    fn state(name: &str, props: &[(&str, &str)]) -> u16 {
        let r = registry();
        props.iter().fold(r.block(name).unwrap().default, |s, (k, v)| r.with_prop(s, k, v))
    }

    fn says(looks: &Looks, state: u16) -> Compound {
        let id = looks.ids[state as usize];
        let is = |name: &str| crate::data::bedrock_block_hash(name) == id || (0..MOST_IN_ONE).any(|n| crate::data::bedrock_state_hash(name, &[(crate::bedrock::LOOK, &n.to_string())]) == id);
        let (name, bytes) = looks.blocks.iter().find(|(name, _)| is(name)).expect("it has a look");
        assert!(name.starts_with(NAME));
        let mut r = crate::net::buf::Reader::new(bytes);
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
        let Tag::Compound(all) = read(&mut r, 10) else { panic!() };
        assert_eq!(r.remaining(), 0);
        all
    }

    /// What StartGame has, as Bedrock's game reads it.
    fn read(r: &mut crate::net::buf::Reader, tag: u8) -> Tag {
        match tag {
            1 => Tag::Byte(r.u8().unwrap() as i8),
            3 => Tag::Int(r.zz32().unwrap()),
            5 => Tag::Float(r.f32_le().unwrap()),
            8 => Tag::String(r.str(32767).unwrap().to_string()),
            9 => {
                let (of, n) = (r.u8().unwrap(), r.zz32().unwrap());
                Tag::List(of, (0..n).map(|_| read(r, of)).collect())
            }
            _ => {
                let mut c = Compound::new();
                loop {
                    let tag = r.u8().unwrap();
                    if tag == 0 {
                        return Tag::Compound(c);
                    }
                    let name = r.str(32767).unwrap().to_string();
                    c.insert(name, read(r, tag));
                }
            }
        }
    }

    fn component<'a>(c: &'a Compound, name: &str) -> &'a Compound {
        c.compound("components").and_then(|all| all.compound(&format!("minecraft:{name}"))).unwrap_or_else(|| panic!("{name}"))
    }

    fn file(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Json {
        serde_json::from_slice(files.get(path).unwrap_or_else(|| panic!("{path} of {:?}", files.keys()))).unwrap()
    }

    #[test]
    fn a_note_block_has_the_looks_a_pack_gives_it() {
        let note = r#"{"variants":{
            "instrument=harp,note=1,powered=false":{"model":"gems:block/ruby"},
            "instrument=harp,note=2,powered=false":{"model":"gems:block/lamp","y":90},
            "instrument=harp,note=2,powered=true":{"model":"gems:block/lamp","y":90},
            "instrument=harp,note=3,powered=false":{"model":"gems:block/lost"},
            "instrument=harp,note=4,powered=false":{"model":"block/note_block"}}}"#;
        let ruby = r#"{"parent":"block/cube_all","textures":{"all":"gems:block/ruby"}}"#;
        let lamp = r##"{"textures":{"lamp":"gems:block/lamp","glass":"gems:block/glass","particle":"#lamp"},"elements":[
            {"from":[4,0,2],"to":[12,8,14],"faces":{"north":{"texture":"#lamp"},"up":{"texture":"#glass","uv":[0,0,8,8]}}}]}"##;
        let files = [("minecraft/blockstates/note_block.json", note), ("gems/models/block/ruby.json", ruby), ("gems/models/block/lamp.json", lamp)];
        let mut holes = Image::new(16, 16);
        holes.set(3, 3, [200, 200, 255, 255]);
        let pictures = [
            ("gems/textures/block/ruby.png", png([200, 20, 40, 255])),
            ("gems/textures/block/lamp.png", png([220, 200, 40, 255])),
            ("gems/textures/block/glass.png", holes.encode_png()),
        ];
        let (looks, notes, into) = found(&files, &pictures);
        let of = |note: &str, powered: &str| state("note_block", &[("instrument", "harp"), ("note", note), ("powered", powered)]);
        assert_eq!(looks.blocks.len(), 2, "both states of the lamp are one block");
        assert!(notes.len() == 1 && notes.first().unwrap().contains("gems:block/lost"), "{notes:?}");
        // Those of which it says nothing, or only what the game has, stay what they are.
        assert!(looks.has(of("1", "false")) && !looks.has(of("1", "true")) && !looks.has(of("3", "false")) && !looks.has(of("4", "false")));
        assert_eq!(looks.ids[of("2", "false") as usize], looks.ids[of("2", "true") as usize]);
        assert_eq!(looks.ids.iter().zip(crate::data::bedrock_blocks()).filter(|(a, b)| a != b).count(), 3);

        let ruby = says(&looks, of("1", "false"));
        assert_eq!(component(&ruby, "geometry").str("identifier"), Some(FULL_CUBE));
        assert_eq!(component(&ruby, "destructible_by_mining").get("value"), Some(&Tag::Float(0.8)), "as hard as a note block");
        let picture = |c: &Compound, face: &str| {
            let all = component(c, "material_instances").compound("materials").unwrap();
            let one = all.compound(face).unwrap_or_else(|| panic!("{face}"));
            (one.str("texture").unwrap().to_string(), one.str("render_method").unwrap().to_string())
        };
        let tiles = file(&into, "textures/terrain_texture.json");
        let (tile, how) = picture(&ruby, "*");
        assert_eq!(how, "opaque");
        let path = tiles["texture_data"][&tile]["textures"].as_str().unwrap();
        assert_eq!(Image::decode_png(&into[&format!("{path}.png")]).unwrap().get(2, 2), [200, 20, 40, 255]);
        assert!(ruby.get("blockTags").is_some_and(|t| format!("{t:?}").contains("is_axe_item_destructible")));

        let lamp = says(&looks, of("2", "false"));
        let shape = component(&lamp, "geometry").str("identifier").unwrap().strip_prefix("geometry.").unwrap();
        let shape = file(&into, &format!("models/blocks/{shape}.geo.json"));
        let cube = &shape["minecraft:geometry"][0]["bones"][0]["cubes"][0];
        // From the one corner at 4, 2 to the other at 12, 14, a quarter round with the clock: 2, 4 to 14, 12.
        assert_eq!((&cube["origin"], &cube["size"]), (&json!([-6.0, 0.0, -4.0]), &json!([12.0, 8.0, 8.0])));
        let up = &cube["uv"]["up"];
        assert_eq!(up["uv_rotation"], 90);
        assert!(cube["uv"]["east"].is_object() && cube["uv"]["north"].is_null());
        assert_eq!(picture(&lamp, up["material_instance"].as_str().unwrap()).1, HOLES);
        assert_eq!(picture(&lamp, "*").1, HOLES, "all pictures of a block are drawn in one way");
        // Its sounds are those of the block it is.
        let name = &looks.blocks[0].0;
        let group = file(&into, "blocks.json")[name]["sound"].as_str().unwrap().to_string();
        assert!(file(&into, "sounds.json")["block_sounds"][&group]["events"]["break"]["sound"].is_string());
    }

    #[test]
    fn what_is_as_the_game_has_it_needs_no_look() {
        let own = blocks();
        let files: Vec<(String, &str)> = own.iter().map(|(name, text)| (format!("minecraft/blockstates/{name}.json"), text.as_str())).collect();
        let mut files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (path.as_str(), *text)).collect();
        // The same said in other words, and one of several looks that is the game's.
        let stone = r##"{"textures":{"all":"minecraft:block/stone","particle":"#all"},"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{
            "east":{"texture":"#all"},"up":{"texture":"#all","uv":[0,0,16,16]},"down":{"texture":"#all"},"north":{"texture":"#all"},"south":{"texture":"#all"},"west":{"texture":"#all"}}}]}"##;
        files.push(("minecraft/models/block/stone.json", stone));
        let (looks, notes, into) = found(&files, &[]);
        assert!(looks.blocks.is_empty() && notes.is_empty() && into.is_empty(), "{notes:?} {:?}", into.keys());
        // Nor does a plant that was pointed at the picture that bends in the wind: the game's own does so there.
        let bends = stone.replace("minecraft:block/stone", "flint:block/plant/stone");
        *files.last_mut().unwrap() = ("minecraft/models/block/stone.json", &bends);
        assert!(found(&files, &[("flint/textures/block/plant/stone.png", png([90, 90, 90, 255]))]).0.blocks.is_empty());
        let turned = r#"{"variants":{"":[{"model":"gems:block/other"},{"model":"block/stone","weight":3},{"model":"block/stone","y":90}]}}"#;
        assert!(found(&[("minecraft/blockstates/stone.json", turned)], &[]).0.blocks.is_empty());
    }

    #[test]
    fn a_model_of_the_games_that_is_another_changes_all_blocks_with_it() {
        let low = r##"{"textures":{"all":"block/stone"},"elements":[{"from":[0,0,0],"to":[16,6,16],"faces":{"up":{"texture":"#all"}}}]}"##;
        let (looks, _, _) = found(&[("minecraft/models/block/stairs.json", low)], &[]);
        let of = |facing: &str, wet: &str| state("oak_stairs", &[("facing", facing), ("half", "bottom"), ("shape", "straight"), ("waterlogged", wet)]);
        assert!(looks.has(of("east", "false")) && looks.has(of("south", "true")) && !looks.has(of("north", "false")));
        let stairs = says(&looks, of("east", "false"));
        // One walks on it as on the game's, and water stands in it.
        assert!(component(&stairs, "liquid_detection").get("detectionRules").is_some());
        let Some(Tag::List(_, boxes)) = component(&stairs, "collision_box").get("boxes") else { panic!("no boxes") };
        assert!(boxes.len() > 1);
        assert_eq!(looks.ids[of("east", "false") as usize], looks.ids[of("east", "true") as usize]);
    }

    #[test]
    fn blocks_that_the_game_knows_by_name_stay() {
        let gem = r#"{"variants":{"":{"model":"gems:block/gem"}}}"#;
        let model = r#"{"parent":"block/cube_all","textures":{"all":"block/stone"}}"#;
        let (looks, notes, _) = found(&[("minecraft/blockstates/chest.json", gem), ("gems/models/block/gem.json", model)], &[]);
        assert!(looks.blocks.is_empty());
        assert!(notes.first().unwrap().contains("chest"), "{notes:?}");
    }

    #[test]
    fn a_block_can_be_hidden_and_coloured_by_its_place() {
        let none = r#"{"variants":{"":{"model":"gems:block/none"}}}"#;
        let grass = r##"{"textures":{"a":"block/stone","b":"block/grass_block"},"elements":[{"from":[0,0,0],"to":[16,15,16],"faces":{
            "up":{"texture":"#a","tintindex":0},"down":{"texture":"#b"}}}]}"##;
        let files = [("minecraft/blockstates/tripwire.json", none), ("gems/models/block/none.json", r#"{"elements":[]}"#), ("minecraft/models/block/grass_block.json", grass)];
        let (looks, notes, _) = found(&files, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let hidden = says(&looks, state("tripwire", &[]));
        assert_eq!(component(&hidden, "geometry").str("identifier"), Some(FULL_CUBE));
        assert_eq!(component(&hidden, "material_instances").compound("materials").unwrap().compound("*").unwrap().str("render_method"), Some(HOLES));
        let grass = says(&looks, state("grass_block", &[]));
        let all = component(&grass, "material_instances").compound("materials").unwrap();
        let by = |name: &str| all.compound(name).unwrap().str("tint_method").unwrap().to_string();
        assert_eq!([by("p1"), by("p0")].iter().filter(|by| *by == "grass").count(), 1);
    }

    /// An edge of a face that a neighbour hides (`cullface`) is hidden on Bedrock too, turned along with its block.
    #[test]
    fn what_a_neighbour_hides_is_hidden_on_bedrock() {
        let edge = r##"{"textures":{"a":"block/stone"},"elements":[
            {"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#a"},"north":{"texture":"#a","cullface":"north"}}},
            {"from":[15,0,0],"to":[16,16,0],"faces":{"north":{"texture":"#a","cullface":"east"}}}]}"##;
        let turned = r#"{"variants":{"facing=east,half=bottom,shape=straight":{"model":"block/stone","y":90}}}"#;
        let (looks, notes, into) = found(&[("minecraft/models/block/stone.json", edge), ("minecraft/blockstates/oak_stairs.json", turned)], &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let rules = |state: u16| {
            let says = says(&looks, state);
            let name = component(&says, "geometry").str("culling").unwrap().to_string();
            let mut all = into.iter().filter(|(path, _)| path.starts_with("block_culling/")).map(|(_, bytes)| serde_json::from_slice::<Json>(bytes).unwrap()["minecraft:block_culling_rules"].clone());
            all.find(|r| r["description"]["identifier"] == name).unwrap_or_else(|| panic!("{name}"))["rules"].clone()
        };
        let rule = |side: &str, cube: usize, face: &str| json!({ "direction": side, "geometry_part": { "bone": "block", "cube": cube, "face": face } });
        let alike = |mut rule: Json| {
            rule["condition"] = json!("same_block");
            rule
        };
        assert_eq!(rules(state("stone", &[])), json!([alike(rule("north", 0, "north")), alike(rule("east", 1, "north"))]));
        let kinds = ["glass", "red_stained_glass", "ice", "honey_block", "powder_snow", "waxed_copper_grate", "oak_leaves", "glass_pane", "oak_fence"];
        assert_eq!(kinds.map(|name| hides_its_kind(registry(), state(name, &[]))), [true, true, true, true, true, true, false, true, false]);
        // Stairs are not full: only what is behind them hides a face, not others like them.
        let stairs = state("oak_stairs", &[("facing", "east"), ("half", "bottom"), ("shape", "straight")]);
        assert_eq!(rules(stairs), json!([rule("east", 0, "east"), rule("south", 1, "east")]));
    }

    /// Panes that are not made from the same parts are one block, so that what goes beside the same block goes between them.
    #[test]
    fn all_looks_of_a_pane_are_one_block() {
        let part = |x: [u8; 2], more: &str| format!(r##"{{"textures":{{"a":"block/stone"}},"elements":[{{"from":[{},0,7],"to":[{},16,9],"faces":{{"north":{{"texture":"#a"}},"up":{{"texture":"#a","cullface":"up"}}}}}}]{more}}}"##, x[0], x[1]);
        let edge = r##","flint:edges":[{"beside":"up","from":[0,15,7],"to":[7,16,7],"faces":{"north":{"texture":"#a"}}}]"##;
        let pane = r#"{"multipart":[{"apply":{"model":"t:block/post"}},{"when":{"west":"true"},"apply":{"model":"t:block/arm"}}]}"#;
        let (post, arm) = (part([7, 9], ""), part([0, 7], edge));
        let mut own = blocks();
        own.insert("glass_pane".into(), r#"{"variants":{"":{"model":"block/stone"}}}"#.into());
        let files = [("minecraft/blockstates/glass_pane.json", pane), ("t/models/block/post.json", &post), ("t/models/block/arm.json", &arm)];
        let packs = files.iter().map(|(path, text)| (format!("assets/{path}"), text.as_bytes().to_vec())).collect();
        let (looks, notes) = find(&packs, &games, &own, 10_000, &mut BTreeMap::new());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(looks.blocks.len(), 1);
        let of = |sides: &[(&str, &str)]| looks.ids[state("glass_pane", sides) as usize];
        // (The boxes one walks against are those of the game, and are another for each way.)
        let ids: BTreeSet<u32> = (0..16).map(|i| of(&["north", "east", "south", "west"].map(|side| (side, if "nesw".find(&side[..1]).is_some_and(|at| i >> at & 1 == 1) { "true" } else { "false" })))).collect();
        assert_eq!(ids.len(), 16);
        assert_eq!(of(&[("west", "true"), ("waterlogged", "true")]), of(&[("west", "true")]));
        let all = says(&looks, state("glass_pane", &[("west", "true")]));
        let Some(Tag::List(_, properties)) = all.get("properties") else { panic!("no property") };
        let Some(Tag::List(_, values)) = properties[0].as_compound().unwrap().get("enum") else { panic!("no values") };
        assert_eq!(values.len(), 16);
        let Some(Tag::List(_, ways)) = all.get("permutations") else { panic!("no ways") };
        assert_eq!(ways.len(), 15, "the first look is that of the block itself");
        let shapes: BTreeSet<&str> = ways.iter().filter_map(|w| w.as_compound()?.compound("components")?.compound("minecraft:geometry")?.str("identifier")).collect();
        assert_eq!(shapes.len(), 1, "that with an arm: {shapes:?}");
        assert!(ways.iter().all(|w| w.as_compound().unwrap().compound("components").unwrap().get("minecraft:destructible_by_mining").is_none()), "what is the same is said once");
    }

    /// An edge that a plain Java game reads over is there for Bedrock, and goes with what is before its face or beside it.
    #[test]
    fn edges_go_beside_the_same_block() {
        let model = r##"{"textures":{"a":"block/stone"},"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"north":{"texture":"#a","cullface":"north"}}}],
            "flint:edges":[{"beside":"east","from":[15,0,0],"to":[16,16,0],"faces":{"north":{"texture":"#a","cullface":"north"}}}, {"from":[0,0,0],"to":[1,1,1]}]}"##;
        let (_, notes, into) = found(&[("minecraft/models/block/stone.json", model)], &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let says = into.iter().find(|(path, _)| path.starts_with("block_culling/")).map(|(_, bytes)| serde_json::from_slice::<Json>(bytes).unwrap()).unwrap();
        let rules = says["minecraft:block_culling_rules"]["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 3, "the one without a side is left out");
        assert_eq!((&rules[1]["direction"], &rules[1]["geometry_part"]["cube"]), (&json!("north"), &json!(1)));
        assert_eq!((&rules[2]["direction"], &rules[2]["cull_against_full_and_opaque"], &rules[2]["geometry_part"]["face"]), (&json!("east"), &json!(false), &json!("north")));
    }

    /// Bedrock's game takes no shape of which not one pixel lies in the block.
    #[test]
    fn what_is_thinner_than_a_pixel_stands_off_the_wall() {
        let leaf = r##"{"textures":{"a":"block/stone"},"elements":[{"from":[0,0,15.9],"to":[16,0.25,15.9],"faces":{"up":{"texture":"#a"},"north":{"texture":"#a"}}}]}"##;
        let (looks, notes, into) = found(&[("minecraft/models/block/stone.json", leaf)], &[]);
        assert!(notes.is_empty(), "{notes:?}");
        let says = says(&looks, state("stone", &[]));
        let shape = component(&says, "geometry").str("identifier").unwrap().strip_prefix("geometry.").unwrap();
        let cube = &file(&into, &format!("models/blocks/{shape}.geo.json"))["minecraft:geometry"][0]["bones"][0]["cubes"][0];
        assert_eq!((&cube["origin"], &cube["size"]), (&json!([-8.0, 0.75, 7.0]), &json!([16.0, 0.25, 0.0])));
    }

    #[test]
    fn conditions_of_parts_are_read() {
        let prop = |name: &str| match name {
            "north" => Some("side"),
            "east" => Some("none"),
            _ => None,
        };
        let is = |when: &str| holds(&serde_json::from_str(when).unwrap(), &prop, 0);
        assert!(is(r#"{"north":"side|up"}"#) && is(r#"{"east":"!side"}"#) && is(r#"{"OR":[{"north":"up"},{"north":"side","east":"none"}]}"#));
        assert!(!is(r#"{"north":"up"}"#) && !is(r#"{"AND":[{"north":"side"},{"east":"side"}]}"#) && !is(r#"{"west":"side"}"#));
    }

    /// A model turned by hand is seen as the same one is that is looked at from the other side.
    #[test]
    fn turned_models_look_as_java_turns_them() {
        let elements = json!([
            { "from": [0, 0, 2], "to": [16, 5, 9], "faces": {
                "up": { "texture": "#a", "uv": [1, 2, 9, 7], "rotation": 90 }, "down": { "texture": "#b" }, "north": { "texture": "#a" },
                "south": { "texture": "#b", "rotation": 270 }, "west": { "texture": "#b" }, "east": { "texture": "#a", "uv": [16, 0, 0, 16] } } },
            { "from": [2, 5, 4], "to": [7, 13, 7], "rotation": { "origin": [4, 6, 5], "axis": "y", "angle": 22.5 }, "faces": {
                "up": { "texture": "#b", "rotation": 180 }, "north": { "texture": "#b" }, "south": { "texture": "#a" }, "west": { "texture": "#a" }, "east": { "texture": "#b" } } },
        ]);
        let paint = |seed: u8| {
            let mut i = Image::new(16, 16);
            (0..16).for_each(|x| (0..16).for_each(|y| i.set(x, y, [(x * 16) as u8, (y * 16) as u8, seed, 255])));
            i.encode_png()
        };
        let mut packs = BTreeMap::from([("assets/t/textures/a.png".to_string(), paint(40)), ("assets/t/textures/b.png".to_string(), paint(200))]);
        let mut model = |name: &str, elements: &Json, view: [i32; 3]| {
            let model = json!({ "textures": { "a": "t:a", "b": "t:b" }, "elements": elements, "display": { "gui": { "rotation": view, "scale": [0.6, 0.6, 0.6] } } });
            packs.insert(format!("assets/t/models/{name}.json"), model.to_string().into_bytes());
            let files = Files::of(&packs, &|_| None);
            let shape = Shape::read(&format!("t:{name}"), &Vec::new(), &files).unwrap();
            (Image::decode_png(&shape.icon()).unwrap(), Boxes::read(&format!("t:{name}"), &files).unwrap())
        };
        let again = |boxes: &Boxes| -> Json {
            let one = |p: &Part| {
                let faces: Map<String, Json> = p.faces.iter().map(|(f, t)| (f.java().to_string(), json!({ "texture": boxes.pictures[t.key].0, "uv": t.uv, "rotation": t.rotation }))).collect();
                let mut e = json!({ "from": p.from, "to": p.to, "faces": faces });
                if let Some(([x, y, z], origin)) = p.turned {
                    e["rotation"] = json!({ "origin": origin, "x": x, "y": y, "z": z });
                }
                e
            };
            boxes.parts.iter().map(one).collect()
        };
        let mut looked = 0;
        for quarter in [90, 180, 270] {
            let views = [0, 1, 2, 3].map(|n| ([0, quarter, 0], [30, 45 + n * 90, 0], [30, 45 + n * 90 - quarter, 0]));
            let across = [20, 110, 200, 290].map(|a| ([quarter, 0, 0], [a, 0, 0], [a - quarter, 0, 0]));
            let round = [20, 110, 200, 290].map(|a| ([0, 0, quarter], [a, 30, 0], [a, 30, -quarter]));
            for (by, view, from_there) in views.into_iter().chain(across).chain(round) {
                let (want, boxes) = model("one", &elements, from_there);
                let now = Boxes { parts: boxes.parts.iter().map(|p| turned(p, &quarters(by), false)).collect(), ..boxes };
                let (have, _) = model("two", &again(&now), view);
                let off = |a: &Image, b: &Image| a.rgba.iter().zip(&b.rgba).filter(|(a, b)| a.abs_diff(**b) > 24).count();
                assert!(off(&want, &have) < want.rgba.len() / 50, "{by:?} from {view:?}: {} of {}", off(&want, &have), want.rgba.len());
                looked += want.rgba.chunks_exact(4).filter(|px| px[3] > 0).count();
            }
        }
        assert!(looked > 10_000, "there was something to see");
    }

    #[test]
    fn locked_pictures_lie_as_they_would_on_a_box_that_stands_there() {
        let (from, to) = ([1.0, 2.0, 3.0], [10.0, 7.0, 15.0]);
        let faces = FACES.iter().map(|f| (*f, FaceTex { key: 0, uv: f.default_uv(from, to), rotation: 0 })).collect();
        let part = Part { from, to, turned: None, faces, hidden: Vec::new(), beside: None };
        for x in [0, 90, 180, 270] {
            for y in [0, 90, 180, 270] {
                let now = turned(&part, &quarters([x, y, 0]), true);
                for (face, tex) in &now.faces {
                    assert_eq!((tex.uv, tex.rotation), (face.default_uv(now.from, now.to), 0), "{face:?} at {x} {y}");
                }
            }
        }
    }
    /// With the game's own jar (`FLINT_CLIENT_JAR`): what a pack has word by word as the game does needs no look, and of
    /// all that it draws in another way nothing is left out without a reason.
    #[test]
    #[ignore = "needs the client's jar"]
    fn all_blocks_of_the_game() {
        let (blocks, models) = (crate::vanilla::client::blocks().unwrap(), crate::vanilla::client::models().unwrap());
        let games = item_looks::games();
        let pack = |change: &dyn Fn(&str) -> String| -> BTreeMap<String, Vec<u8>> {
            let states = blocks.iter().map(|(name, text)| (format!("assets/minecraft/blockstates/{name}.json"), text.clone().into_bytes()));
            let models = models.iter().filter(|(name, _)| name.starts_with("block/")).map(|(name, text)| (format!("assets/minecraft/models/{name}.json"), change(text).into_bytes()));
            states.chain(models).collect()
        };
        let its: HashMap<String, String> = blocks.iter().cloned().collect();
        let mut into = BTreeMap::new();
        let (looks, notes) = find(&pack(&str::to_string), &games, &its, 10_000, &mut into);
        let r = registry();
        let other: BTreeSet<&str> = (0..r.vanilla_states as u16).filter(|&s| looks.has(s)).map(|s| r.block_of(s).name).collect();
        eprintln!("other looks: {other:?}");
        assert!(looks.blocks.is_empty() && notes.is_empty() && into.is_empty(), "{} {notes:?}", looks.blocks.len());
        let began = std::time::Instant::now();
        let brighter = pack(&|text| {
            let mut model: Json = serde_json::from_str(text).unwrap();
            model["ambientocclusion"] = json!(false);
            model.to_string()
        });
        let (looks, notes) = find(&brighter, &games, &its, 10_000, &mut into);
        let same: BTreeSet<&str> = (0..r.vanilla_states as u16).filter(|&s| !looks.has(s) && !r.info(s).has(flag::AIR) && !needs_its_name(r, s)).map(|s| r.block_of(s).name).collect();
        let size: usize = into.values().map(Vec::len).sum();
        eprintln!("{} looks, {} files of {size} bytes, {} bytes of StartGame, {:?}", looks.blocks.len(), into.len(), looks.blocks.iter().map(|b| b.0.len() + b.1.len()).sum::<usize>(), began.elapsed());
        eprintln!("without one: {same:?}\n{notes:?}");
    }
}
