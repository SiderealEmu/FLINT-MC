//! Models of a plugin's own (plugin API 0.16): shapes put into the world on their own, not
//! as blocks, that stand any way and spin (shafts, cogs, wheels, fans), and shapes the
//! plugin's blocks are drawn with (0.18; `block_geometry` and `plugin::content`).
//!
//! A plugin gives a model as a Java block model's JSON (what Blockbench exports): boxes with
//! a picture on each face. Flint shows it to each edition with nothing installed:
//!
//! - **Java**: an item display (a vanilla entity) holding a carrier item whose `item_model`
//!   is the model, which the resource pack holds. How it stands and its spin are the
//!   display's left rotation. A spin is sent ahead as a rotation the client glides to
//!   (display interpolation), so a spinning model costs one packet every few ticks to a
//!   second, not one a tick.
//! - **Bedrock**: an entity type of its own (`gems:cog`), drawn by the resource pack: the
//!   boxes as geometry in four bones (put off its place, turned round the vertical, round the
//!   east-west line, and spinning), moved by one shared animation from entity properties the
//!   server sets (`Told`). The client spins it by itself, and glides it to where the display's
//!   translation puts it.
//!
//! In the server a model is an item display whose item says which model it is and how it
//! stands and spins (`custom_data`), so it is saved with the world like any display.
//!
//! Directions. The client draws an item display's item turned half round the vertical
//! (`DisplayRenderer.ItemDisplayRenderer`, 26.4.1); the display's right rotation turns it
//! back, so the model stands as made with north to the north. Bedrock geometry is written
//! with x as the world's x and z mirrored (a pig's head, at geometry z -14, leads it south
//! when it looks south), and its face names belong to the mirrored frame (a Java north face
//! is a Bedrock "south" face, east is "west"). A bone turned by (x, y, z) degrees turns in
//! the world by x round east, -y round up and -z round south, right-handed. Those come
//! from Mojang's sample geometry and Blockbench's Bedrock export; no real Bedrock client
//! has drawn a model yet. A *block's* geometry is the same turned half round the vertical:
//! x mirrored, z as the world's, and faces called what Java calls them.

use super::CustomModel;
use super::moving;
use super::zip::Zip;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::{Value as Json, json};
use std::fmt::Write;

/// The keys in a model display's item `custom_data`.
pub const MODEL: &str = "flint:model";
pub const POSE_X: &str = "flint:pose_x";
pub const POSE_Y: &str = "flint:pose_y";
pub const AXIS: &str = "flint:axis";
pub const SPIN: &str = "flint:spin";
/// The Bedrock property that tells a client where a model's spin stands when it first draws
/// it (`write_properties`).
pub const PHASE: &str = "flint:phase";

/// The Bedrock properties of a model whose display has a `translation`: where it is, how long
/// it glides there, and which such move this is, so that a client knows a new one.
pub const MOVE: [&str; 3] = ["flint:move_x", "flint:move_y", "flint:move_z"];
pub const GLIDE: &str = "flint:glide";
pub const NTH: &str = "flint:nth";
/// Which of its family's models it is.
pub const SKIN: &str = "flint:skin";
/// Moves are told apart by a number up to this, then it starts at 1 again. (0: it never moved.)
pub const MOST_MOVES: i32 = 100;
/// The number of the first move of a model that was shown at its display's place, which has 0 (one
/// shown elsewhere has 1).
const FIRST_MOVE: i32 = 2;
/// How many blocks round its place Bedrock looks for a model that says nothing else (`reach`). Where
/// none of that is in view, Bedrock leaves the model out, also if it is drawn somewhere else.
const REACH: u32 = 2;
/// How far a model can stand from its display's place, in sixteenths of its own size.
const FARTHEST: f32 = 4096.0;
/// Models in one family.
const FAMILY: usize = 64;

/// Limits on what a plugin may add.
pub const MAX_MODELS: usize = 512;
const MAX_ELEMENTS: usize = 256;
const MAX_KEYS: usize = 16;
const MAX_JSON: usize = 256 * 1024;
const MAX_TEXTURE_BYTES: usize = 512 * 1024;
const TEXTURE_SIDES: std::ops::RangeInclusive<u32> = 8..=256;
/// Fastest spin, degrees a tick (a little under a turn a tick).
pub const MAX_SPIN: f32 = 360.0;
/// Bedrock entity runtime ids for models start here (vanilla's go up to 257).
pub const FIRST_RID: i32 = 4096;

/// The Bedrock entity ids Mojang's server lists (`AvailableActorIdentifiers`).
const BEDROCK_ACTORS: &str = include_str!("../assets/bedrock_actor_identifiers.txt");

/// A face of a box, by its Java name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

const FACES: [(&str, Face); 6] =
    [("down", Face::Down), ("up", Face::Up), ("north", Face::North), ("south", Face::South), ("west", Face::West), ("east", Face::East)];

impl Face {
    pub fn named(name: &str) -> Option<Face> {
        FACES.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
    }
    pub fn java(self) -> &'static str {
        FACES.iter().find(|(_, f)| *f == self).map_or("north", |(n, _)| n)
    }
    /// The face's name in Bedrock geometry (whose frame is mirrored north to south).
    pub fn bedrock(self) -> &'static str {
        match self {
            Face::Down => "down",
            Face::Up => "up",
            Face::North => "south",
            Face::South => "north",
            Face::West => "east",
            Face::East => "west",
        }
    }
    /// Java's picture when a face gives no `uv` (`BlockElement.uvsByFace`).
    pub fn default_uv(self, f: [f32; 3], t: [f32; 3]) -> [f32; 4] {
        match self {
            Face::Down => [f[0], 16.0 - t[2], t[0], 16.0 - f[2]],
            Face::Up => [f[0], f[2], t[0], t[2]],
            Face::North => [16.0 - t[0], 16.0 - t[1], 16.0 - f[0], 16.0 - f[1]],
            Face::South => [f[0], 16.0 - t[1], t[0], 16.0 - f[1]],
            Face::West => [f[2], 16.0 - t[1], t[2], 16.0 - f[1]],
            Face::East => [16.0 - t[2], 16.0 - t[1], 16.0 - f[2], 16.0 - f[1]],
        }
    }
}

/// One face of a box: the picture (by key) and the part of it, in sixteenths.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceTex {
    pub key: usize,
    pub uv: [f32; 4],
    /// Quarter turns of the picture (0, 90, 180 or 270).
    pub rotation: u16,
}

/// One box of a model, in sixteenths of a block (0 to 16 is one block).
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub from: [f32; 3],
    pub to: [f32; 3],
    /// Axis (0 x, 1 y, 2 z), degrees and the point it turns round.
    pub rotation: Option<(usize, f32, [f32; 3])>,
    pub faces: Vec<(Face, FaceTex)>,
}

/// A plugin model, checked.
pub struct Model {
    /// `gems:cog`.
    pub id: String,
    pub elements: Vec<Element>,
    /// The picture keys the faces name, and their PNG files.
    pub keys: Vec<String>,
    pub textures: Vec<Vec<u8>>,
    /// Its Bedrock entity runtime id.
    pub rid: i32,
    /// The entity type Bedrock draws it with, which is one for a whole family (`families`),
    /// and which of the family it is.
    pub actor: String,
    pub skin: usize,
    /// How many blocks round its place Bedrock looks for it.
    pub reach: u32,
}

impl Model {
    /// The corners of its elements, in sixteenths.
    pub fn corners(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.elements.iter().flat_map(|e| {
            (0..8).map(move |n| {
                let p: [f32; 3] = std::array::from_fn(|i| if n >> i & 1 == 0 { e.from[i] } else { e.to[i] });
                let Some((axis, deg, round)) = e.rotation else { return p };
                let t = super::shapes::turned(turn(axis, deg), std::array::from_fn(|i| p[i] - round[i]));
                std::array::from_fn(|i| t[i] + round[i])
            })
        })
    }
}

/// How many blocks a model's JSON says it reaches from its place (`"flint:reach"`).
fn reach(model: &str) -> u32 {
    let v: Json = serde_json::from_str(model).unwrap_or_default();
    v.get("flint:reach").and_then(Json::as_f64).map_or(REACH, |r| r.ceil().clamp(REACH as f64, 4096.0) as u32)
}

fn floats<const N: usize>(v: Option<&Json>) -> Option<[f32; N]> {
    let a = v?.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64()? as f32;
        if !o.is_finite() {
            return None;
        }
    }
    Some(out)
}

/// Read the boxes of a Java block model. `keys` are the picture keys the plugin gave.
pub fn parse(model: &str, keys: &[String]) -> Result<Vec<Element>, String> {
    if model.len() > MAX_JSON {
        return Err(format!("its model is larger than {} KiB", MAX_JSON / 1024));
    }
    let v: Json = serde_json::from_str(model).map_err(|e| format!("its model is not JSON: {e}"))?;
    let list = v.get("elements").and_then(Json::as_array).ok_or("its model has no \"elements\"")?;
    if list.is_empty() || list.len() > MAX_ELEMENTS {
        return Err(format!("its model must have 1 to {MAX_ELEMENTS} elements"));
    }
    let inside = |p: [f32; 3]| p.iter().all(|c| (-16.0..=32.0).contains(c));
    let mut out = Vec::with_capacity(list.len());
    for (n, e) in list.iter().enumerate() {
        let bad = |why: &str| format!("element {n} of its model {why}");
        let (Some(from), Some(to)) = (floats::<3>(e.get("from")), floats::<3>(e.get("to"))) else {
            return Err(bad("needs \"from\" and \"to\", three numbers each"));
        };
        if !inside(from) || !inside(to) || (0..3).any(|i| from[i] > to[i]) {
            return Err(bad("must lie within -16 to 32, \"from\" no greater than \"to\""));
        }
        let rotation = match e.get("rotation") {
            None | Some(Json::Null) => None,
            Some(r) => {
                let axis = match r.get("axis").and_then(Json::as_str) {
                    Some("x") => 0,
                    Some("y") => 1,
                    Some("z") => 2,
                    _ => return Err(bad("turns round an axis that is not x, y or z")),
                };
                let angle = r.get("angle").and_then(Json::as_f64).unwrap_or(0.0) as f32;
                let origin = floats::<3>(r.get("origin")).unwrap_or([8.0; 3]);
                if !(-45.0..=45.0).contains(&angle) || !inside(origin) {
                    return Err(bad("turns more than 45 degrees, or round a point outside -16 to 32"));
                }
                (angle != 0.0).then_some((axis, angle, origin))
            }
        };
        let (mut faces, mut plain) = (Vec::new(), Vec::new());
        if let Some(fs) = e.get("faces").and_then(Json::as_object) {
            for (name, face) in FACES {
                let Some(f) = fs.get(name) else { continue };
                let key = f.get("texture").and_then(Json::as_str).unwrap_or("");
                let key = key.strip_prefix('#').unwrap_or(key);
                let Some(k) = keys.iter().position(|x| x == key) else {
                    return Err(bad(&format!("has a {name} face with the picture \"{key}\", which the model was not given")));
                };
                let uv = match f.get("uv") {
                    None => {
                        plain.push(face);
                        face.default_uv(from, to)
                    }
                    Some(u) => match floats::<4>(Some(u)) {
                        Some(uv) if uv.iter().all(|c| (0.0..=16.0).contains(c)) => uv,
                        _ => return Err(bad(&format!("has a {name} face whose \"uv\" is not four numbers from 0 to 16"))),
                    },
                };
                let rotation = match f.get("rotation").and_then(Json::as_i64).unwrap_or(0) {
                    r @ (0 | 90 | 180 | 270) => r as u16,
                    _ => return Err(bad(&format!("has a {name} face turned by something other than 0, 90, 180 or 270"))),
                };
                faces.push((face, FaceTex { key: k, uv, rotation }));
            }
        }
        out.extend(super::whole::tiled(Element { from, to, rotation, faces }, &plain));
    }
    Ok(out)
}

/// What is wrong with a model a plugin declared, if anything; else its boxes.
pub fn check(m: &CustomModel) -> Result<Vec<Element>, String> {
    if m.textures.is_empty() || m.textures.len() > MAX_KEYS {
        return Err(format!("it must have 1 to {MAX_KEYS} pictures"));
    }
    if let Some(problem) = moving::problem(m.moves.as_ref()) {
        return Err(problem);
    }
    let mut keys: Vec<String> = Vec::new();
    for (key, png) in &m.textures {
        if key.is_empty() || key.len() > 32 || !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Err(format!("its picture key \"{key}\" must be 1 to 32 lowercase letters, digits and _"));
        }
        if keys.contains(key) {
            return Err(format!("it has two pictures named \"{key}\""));
        }
        if png.len() > MAX_TEXTURE_BYTES {
            return Err(format!("its picture \"{key}\" is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
        }
        match Image::decode_png(png) {
            Err(_) => return Err(format!("its picture \"{key}\" is not a PNG file that can be read")),
            Ok(img) if img.w != img.h || !TEXTURE_SIDES.contains(&img.w) => {
                return Err(format!("its picture \"{key}\" is {}x{}: it must be square, 8x8 to 256x256", img.w, img.h));
            }
            Ok(_) => {}
        }
        keys.push(key.clone());
    }
    parse(&m.model, &keys)
}

/// How far a block's drawing may reach on Bedrock, in sixteenths of a block: this wide each
/// way, and no farther from the middle of the block's underside.
const BLOCK_REACH: f32 = 30.0;

/// Why a block cannot be drawn with these boxes, if it cannot: Bedrock leaves out block
/// geometry that is too large or not in the block's own cube.
pub fn block_problem(elements: &[Element]) -> Option<String> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for e in elements {
        for corner in 0..8 {
            let mut p: [f32; 3] = std::array::from_fn(|i| if corner >> i & 1 == 0 { e.from[i] } else { e.to[i] });
            if let Some((axis, angle, o)) = e.rotation {
                let (sin, cos) = angle.to_radians().sin_cos();
                let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
                let (x, y) = (p[a] - o[a], p[b] - o[b]);
                (p[a], p[b]) = (o[a] + x * cos - y * sin, o[b] + x * sin + y * cos);
            }
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
            }
        }
    }
    reach_problem(lo, hi)
}

/// The same for what reaches from the one corner to the other.
pub fn reach_problem(lo: [f32; 3], hi: [f32; 3]) -> Option<String> {
    // A hair of room for what turning a box rounds.
    let room = BLOCK_REACH + 0.01;
    let middle = [8.0, 0.0, 8.0];
    if (0..3).any(|i| hi[i] - lo[i] > room || lo[i] < middle[i] - room || hi[i] > middle[i] + room) {
        Some(format!("it is larger than {BLOCK_REACH} sixteenths of a block one way, or reaches farther than that from the middle of the block's underside"))
    } else if (0..3).any(|i| hi[i] < 1.0 || lo[i] > 15.0) {
        Some("it lies outside the block's own cube".into())
    } else {
        None
    }
}

/// Whether these boxes leave no part of the ground bare that a block stands on.
pub fn covers_ground(elements: &[Element]) -> bool {
    let on = |e: &&Element| e.rotation.is_none() && e.from[1] <= 0.0;
    let feet: Vec<&Element> = elements.iter().filter(on).collect();
    let middles = || (0..16).map(|i| i as f32 + 0.5);
    middles().all(|x| middles().all(|z| feet.iter().any(|e| (e.from[0]..e.to[0]).contains(&x) && (e.from[2]..e.to[2]).contains(&z))))
}

/// The picture keys of `box_elements`: a block's own pictures.
pub const BOX_KEYS: [&str; 6] = ["top", "bottom", "front", "back", "left", "right"];

/// The box a block smaller than a cube is drawn as when it has no model: its own pictures
/// on the faces they have on a cube, of each the part over the face.
pub fn box_elements(from: [f32; 3], to: [f32; 3]) -> Vec<Element> {
    let faces = FACES
        .iter()
        .map(|&(_, face)| {
            let key = match face {
                Face::Up => 0,
                Face::Down => 1,
                Face::North => 2,
                Face::South => 3,
                Face::East => 4,
                Face::West => 5,
            };
            (face, FaceTex { key, uv: face.default_uv(from, to), rotation: 0 })
        })
        .collect();
    vec![Element { from, to, rotation: None, faces }]
}

impl Model {
    pub fn new(id: String, m: &CustomModel, elements: Vec<Element>, k: usize) -> Model {
        Model {
            actor: id.clone(),
            skin: 0,
            id,
            elements,
            keys: m.textures.iter().map(|(k, _)| k.clone()).collect(),
            textures: m.textures.iter().map(|(_, png)| png.clone()).collect(),
            rid: FIRST_RID + k as i32,
            reach: reach(&m.model),
        }
    }

    /// Whether it has an entity type of its own, being the only or the first one of its family.
    pub fn leads(&self) -> bool {
        self.actor == self.id
    }

    fn parts(&self) -> (&str, &str) {
        self.id.split_once(':').unwrap_or(("flint", &self.id))
    }

    /// The `item_model` a Java display shows it with (`gems:model/cog`).
    pub fn java_item_model(&self) -> String {
        let (ns, name) = self.parts();
        format!("{ns}:model/{name}")
    }

    /// What a Java model of it says its pictures are, by their keys, and that of the bits that fly when
    /// it breaks. (They are under textures/block, which the client's block atlas takes pictures from.)
    pub fn java_textures(&self) -> Json {
        let (ns, name) = self.parts();
        let picture = |key: &String| json!(format!("{ns}:block/model/{name}/{key}"));
        let mut textures: serde_json::Map<_, _> = self.keys.iter().map(|key| (key.clone(), picture(key))).collect();
        textures.entry("particle").or_insert_with(|| picture(&self.keys[0]));
        textures.into()
    }

    /// The stack a display holds to show this model, standing and spinning as given.
    pub fn stack(&self, carrier: u16, look: &Look) -> ItemStack {
        let mut s = ItemStack::new(carrier, 1);
        s.set_component("item_model", Tag::String(self.java_item_model()));
        let mut data = Compound::new();
        data.insert(MODEL, Tag::String(self.id.clone()));
        data.insert(POSE_X, Tag::Float(look.pose[0]));
        data.insert(POSE_Y, Tag::Float(look.pose[1]));
        data.insert(AXIS, Tag::Int(look.axis as i32));
        data.insert(SPIN, Tag::Float(look.spin));
        s.set_component("custom_data", Tag::Compound(data));
        s
    }
}

/// The item of a model display as Java clients need it, if that is another: `custom_data` tells the
/// server how the model stands and spins, and a display's item never comes back from a client.
pub fn without_notes(item: &ItemStack) -> Option<ItemStack> {
    item.component("custom_data")?.as_compound()?.str(MODEL)?;
    let mut plain = item.clone();
    plain.remove_component("custom_data");
    Some(plain)
}

/// Puts the models whose names differ only in the number they end in (`sea:wave0`, `sea:wave1`)
/// into families: Bedrock draws a family with one entity type, so that a display can go from
/// one of them to another without its actor being taken away. `models` are in the order of
/// their ids.
pub fn families(models: &mut [Model]) {
    let mut first: std::collections::HashMap<String, (String, usize)> = std::collections::HashMap::new();
    for m in models {
        let stem = m.id.trim_end_matches(|c: char| c.is_ascii_digit());
        // (One whose pictures move has a list of them where a family has one of its members.)
        if stem.len() == m.id.len() || m.textures.iter().any(|png| moving::of(png).is_some()) {
            continue;
        }
        let (leader, count) = first.entry(stem.to_string()).or_insert_with(|| (m.id.clone(), 0));
        if *count == FAMILY {
            (*leader, *count) = (m.id.clone(), 0);
        }
        (m.actor, m.skin) = (leader.clone(), *count);
        *count += 1;
    }
}

/// How a model display stands and spins, as its item says.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub model: String,
    /// Degrees round east-west, then round the vertical, in 0..360.
    pub pose: [f32; 2],
    /// 0 x, 1 y, 2 z.
    pub axis: u8,
    /// Degrees a tick.
    pub spin: f32,
}

impl Look {
    /// What a display's item says, if it shows a plugin model.
    pub fn of(item: &ItemStack) -> Option<Look> {
        let data = item.component("custom_data")?.as_compound()?;
        let model = data.str(MODEL)?.to_string();
        let f = |k: &str| data.float(k).unwrap_or(0.0) as f32;
        Some(Look { model, pose: [f(POSE_X), f(POSE_Y)], axis: data.int(AXIS).unwrap_or(1).clamp(0, 2) as u8, spin: f(SPIN) })
    }
}

/// An angle in 0..360.
pub fn wrap(deg: f32) -> f32 {
    let d = deg.rem_euclid(360.0);
    if d.is_finite() && d < 360.0 { d } else { 0.0 }
}

/// Where a display with these rotations and this scale draws a point.
pub fn moved(p: [f32; 3], left: [f32; 4], scale: [f32; 3], right: [f32; 4]) -> [f32; 3] {
    let turn = |q: [f32; 4], [x, y, z]: [f32; 3]| {
        let [x, y, z, _] = qmul(qmul(q, [x, y, z, 0.0]), [-q[0], -q[1], -q[2], q[3]]);
        [x, y, z]
    };
    let p = turn(right, p);
    turn(left, [0, 1, 2].map(|i| p[i] * scale[i]))
}

/// The turn `b`, then the turn `a`.
pub fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
}

/// A right-handed turn of `deg` degrees round axis 0 (x), 1 (y) or 2 (z).
pub fn turn(axis: usize, deg: f32) -> [f32; 4] {
    let half = deg.to_radians() / 2.0;
    let mut q = [0.0, 0.0, 0.0, half.cos()];
    q[axis] = half.sin();
    q
}

/// A Java display's left rotation for a model standing as `pose` and spun `angle` degrees
/// round its own `axis`: as a block state turns its model (x first: 90 turns north down;
/// then y: 90 turns north east), after the spin (right-handed round the axis).
pub fn left_rotation(pose: [f32; 2], axis: u8, angle: f32) -> [f32; 4] {
    qmul(qmul(turn(1, -pose[1]), turn(0, -pose[0])), turn(axis.min(2) as usize, angle))
}

/// A display's right rotation: half a turn round the vertical, undoing the one the Java
/// client gives every item display.
pub const RIGHT_ROTATION: [f32; 4] = [0.0, 1.0, 0.0, 0.0];

/// Where a model spinning `spin` degrees a tick stands at tick `tick` of a clock: the same
/// for every model with that spin, so neighbours line up whenever each began. (Counted
/// within an hour, Bedrock's animation length, so the angle stays exact as a float; a spin
/// of whole RPM goes round a whole number of times in an hour.)
pub fn clock_angle(spin: f32, tick: u64) -> f32 {
    // (+ 0.0: never -0.0.)
    wrap(((spin as f64 * (tick % CLOCK_LOOP) as f64) % 360.0) as f32) + 0.0
}

/// An hour of ticks.
const CLOCK_LOOP: u64 = 72_000;

/// The server's clock for Bedrock spins, in ticks of real time: Bedrock clients spin models
/// by real time too (`q.anim_time`).
pub fn wall_ticks() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64 / 50)
}

/// How many ticks ahead a Java client is sent a spinning model's rotation: as far as it
/// may glide (a quarter turn at most, so it glides the right way), at most a second.
pub fn glide_ticks(spin: f32) -> u32 {
    if spin == 0.0 { 0 } else { ((90.0 / spin.abs()).floor() as u32).clamp(1, 20) }
}

// ---------- Java ----------

const AXES: [&str; 3] = ["x", "y", "z"];

/// Boxes as a Java model's `elements`.
pub fn java_elements(elements: &[Element], keys: &[impl AsRef<str>]) -> Json {
    let one = |e: &Element| {
        let mut faces = serde_json::Map::new();
        for (face, t) in &e.faces {
            let mut f = json!({ "texture": format!("#{}", keys[t.key].as_ref()), "uv": t.uv });
            if t.rotation != 0 {
                f["rotation"] = json!(t.rotation);
            }
            faces.insert(face.java().into(), f);
        }
        let mut out = json!({ "from": e.from, "to": e.to, "faces": faces });
        if let Some((axis, angle, origin)) = e.rotation {
            out["rotation"] = json!({ "origin": origin, "axis": AXES[axis], "angle": angle });
        }
        out
    };
    // (A game that meets a box without any side draws none of the model.)
    elements.iter().filter(|e| !e.faces.is_empty()).map(one).collect()
}

/// The elements of a whole block that gives light, for a model below vanilla's `block/cube`. A block of the game itself
/// is drawn at least as bright as the light it gives; the block that carries this one gives none, so its model says it.
pub fn java_glowing_cube(light: u8) -> Json {
    let faces: serde_json::Map<_, _> =
        FACES.iter().map(|(_, face)| (face.java().into(), json!({ "texture": format!("#{}", face.java()), "cullface": face.java() }))).collect();
    json!([{ "from": [0, 0, 0], "to": [16, 16, 16], "light_emission": light, "faces": faces }])
}

/// The model's files in the Java resource pack: its item definition (what `item_model`
/// names), the block model and the pictures.
pub fn java_files(m: &Model, zip: &mut Zip) {
    let (ns, name) = m.parts();
    let at = format!("{ns}:model/{name}");
    zip.file(&format!("assets/{ns}/items/model/{name}.json"), &to_bytes(&json!({ "model": { "type": "minecraft:model", "model": at } })));
    // (`block/block` holds how a block's item lies in the hand and in a slot.)
    let model = json!({ "parent": "minecraft:block/block", "textures": m.java_textures(), "elements": java_elements(&m.elements, &m.keys) });
    zip.file(&format!("assets/{ns}/models/model/{name}.json"), &to_bytes(&model));
    for (key, png) in m.keys.iter().zip(&m.textures) {
        super::moving::java(zip, &format!("assets/{ns}/textures/block/model/{name}/{key}.png"), png);
    }
}

// ---------- Bedrock ----------

/// The Bedrock entity id of a model (its own id) and the file names its parts go by.
fn bedrock_name(m: &Model) -> String {
    let (ns, name) = m.parts();
    format!("{ns}_{name}")
}

/// The pictures of a model in one: each scaled to the largest one's size, one under the
/// other. Returns the PNG and the size of one picture.
fn atlas(m: &Model) -> (Image, u32) {
    let images: Vec<Image> = m.textures.iter().filter_map(|png| Image::decode_png(png).ok()).collect();
    let side = images.iter().map(|i| i.w).max().unwrap_or(16);
    (in_one(images.iter(), side, images.len()), side)
}

fn in_one<'a>(images: impl Iterator<Item = &'a Image>, side: u32, count: usize) -> Image {
    let mut sheet = Image::new(side, side * count.max(1) as u32);
    for (k, img) in images.enumerate() {
        sheet.blit(img, [0, 0, img.w, img.h], [0, k as u32 * side, side, side], false);
    }
    sheet
}

/// What an entity with a model whose pictures move is drawn with: Bedrock moves the pictures of blocks only, so there
/// is one `atlas` for each step, which come one after the other.
struct Steps {
    sheets: Vec<Vec<u8>>,
    /// Which of them each step shows.
    order: Vec<usize>,
    ticks: u16,
}

/// More pixels than this in all the pictures of one model are too many for a phone; it stands still then.
const MAX_MOVING: u64 = 4 << 20;

fn steps(m: &Model) -> Option<Steps> {
    let ticks = m.textures.iter().find_map(|png| moving::of(png))?.ticks;
    let of = |png: &Vec<u8>| match moving::of(png) {
        Some(moving) => (moving.pictures(), moving.steps()),
        None => (Image::decode_png(png).into_iter().collect(), vec![0]),
    };
    let all: Vec<(Vec<Image>, Vec<u32>)> = m.textures.iter().map(of).collect();
    let side = all.iter().filter_map(|(pictures, _)| Some(pictures.first()?.w)).max()?;
    let (mut seen, mut order) = (Vec::new(), Vec::new());
    for i in 0..all.iter().map(|(_, steps)| steps.len()).max()? {
        let now: Vec<&Image> = all.iter().map(|(pictures, steps)| pictures.get(steps[i % steps.len()] as usize)).collect::<Option<_>>()?;
        order.push(seen.iter().position(|s| *s == now).unwrap_or(seen.len()));
        if order[i] == seen.len() {
            seen.push(now);
        }
    }
    if side as u64 * side as u64 * (all.len() * seen.len()) as u64 > MAX_MOVING {
        return None;
    }
    let sheets = seen.into_iter().map(|now| in_one(now.iter().copied(), side, now.len()).encode_png()).collect();
    Some(Steps { sheets, order, ticks })
}

/// Where a face's picture starts on Bedrock, and how far it goes. On a block (`flipped`) up
/// and down faces lie the other way round than in Java, on an entity they lie the same way; a
/// picture turned by half a turn is drawn from its other corner.
pub fn lay(at: [f32; 2], size: [f32; 2], flipped: bool, rotation: u16) -> ([f32; 2], [f32; 2]) {
    if flipped != (rotation == 180) { ([at[0] + size[0], at[1] + size[1]], [-size[0], -size[1]]) } else { (at, size) }
}

/// A face's place in its picture as Bedrock has it, and with a quarter turn as Java says it (which takes a newer format of the
/// file: `format_of`).
pub fn face_of((at, size): ([f32; 2], [f32; 2]), rotation: u16) -> Json {
    let mut out = json!({ "uv": at, "uv_size": size });
    if quarter(rotation) {
        out["uv_rotation"] = json!(rotation);
    }
    out
}

fn quarter(rotation: u16) -> bool {
    matches!(rotation, 90 | 270)
}

/// The format of a file with the shape of these boxes.
fn format_of<'a>(mut elements: impl Iterator<Item = &'a Element>) -> &'static str {
    if elements.any(|e| e.faces.iter().any(|(_, tex)| quarter(tex.rotation))) { "1.21.0" } else { "1.12.0" }
}

/// One box as a Bedrock cube of an entity.
fn cube(e: &Element, side: u32) -> Json {
    let s = side as f32 / 16.0;
    let [f, t] = [e.from, e.to];
    let mut c = json!({
        "origin": [f[0] - 8.0, f[1], 8.0 - t[2]],
        "size": [t[0] - f[0], t[1] - f[1], t[2] - f[2]],
    });
    if let Some((axis, angle, o)) = e.rotation {
        let mut r = [0.0f32; 3];
        r[axis] = if axis == 0 { angle } else { -angle };
        c["pivot"] = json!([o[0] - 8.0, o[1], 8.0 - o[2]]);
        c["rotation"] = json!(r);
    }
    let mut uv = serde_json::Map::new();
    for (face, tex) in &e.faces {
        let [u1, v1, u2, v2] = tex.uv;
        let top = (tex.key as u32 * side) as f32;
        let place = lay([u1 * s, top + v1 * s], [(u2 - u1) * s, (v2 - v1) * s], false, tex.rotation);
        uv.insert(face.bedrock().into(), face_of(place, tex.rotation));
    }
    c["uv"] = Json::Object(uv);
    c
}

/// Boxes as the geometry of a block (see the module documentation for its frame), under
/// `identifier`. Faces are drawn with the material instance `material` names for a picture,
/// or, when it names none, with the one the block has for the side they are on.
pub fn block_geometry(identifier: &str, elements: &[Element], material: impl Fn(usize) -> Option<String>) -> Json {
    bones_geometry(identifier, &[("block", elements)], material)
}

/// The same of a block in parts that can each be seen or not, by their names.
pub fn bones_geometry(identifier: &str, bones: &[(&str, &[Element])], material: impl Fn(usize) -> Option<String>) -> Json {
    let cube = |e: &Element| {
        let [f, t] = [e.from, e.to];
        let mut c = json!({
            "origin": [8.0 - t[0], f[1], f[2] - 8.0],
            "size": [t[0] - f[0], t[1] - f[1], t[2] - f[2]],
        });
        if let Some((axis, angle, o)) = e.rotation {
            let mut r = [0.0f32; 3];
            r[axis] = if axis == 2 { angle } else { -angle };
            c["pivot"] = json!([8.0 - o[0], o[1], o[2] - 8.0]);
            c["rotation"] = json!(r);
        }
        let mut uv = serde_json::Map::new();
        for (face, tex) in &e.faces {
            let flipped = matches!(face, Face::Up | Face::Down);
            let place = lay([tex.uv[0], tex.uv[1]], [tex.uv[2] - tex.uv[0], tex.uv[3] - tex.uv[1]], flipped, tex.rotation);
            let mut out = face_of(place, tex.rotation);
            if let Some(m) = material(tex.key) {
                out["material_instance"] = json!(m);
            }
            uv.insert(face.java().into(), out);
        }
        c["uv"] = Json::Object(uv);
        c
    };
    let bone = |(name, elements): &(&str, &[Element])| json!({ "name": name, "pivot": [0, 0, 0], "cubes": elements.iter().map(cube).collect::<Vec<Json>>() });
    json!({
        "format_version": format_of(bones.iter().flat_map(|(_, elements)| elements.iter())),
        "minecraft:geometry": [{
            "description": {
                "identifier": identifier,
                "texture_width": 16,
                "texture_height": 16,
                "visible_bounds_width": 4,
                "visible_bounds_height": 4,
                "visible_bounds_offset": [0, 0.5, 0],
            },
            "bones": bones.iter().map(bone).collect::<Vec<Json>>(),
        }],
    })
}

/// The animation every model shares: the pose bones turn by the pose properties, the spin
/// bone by its speed (degrees a tick, 20 ticks a second) over the time since the client
/// first drew it, from where the server said it stood then (the phase), so that every model
/// follows one clock. Around them all is the bone that goes where the display's translation
/// says (`glide`). See the module documentation for the signs.
fn animation() -> Json {
    let spin = |axis: u8, sign: &str| format!("q.property('{AXIS}') == {axis} ? {sign}(q.property('{PHASE}') + q.anim_time * 20 * q.property('{SPIN}')) : 0");
    json!({
        "format_version": "1.8.0",
        "animations": {
            "animation.flint.model": {
                "loop": true,
                "animation_length": 3600,
                "bones": {
                    "move": { "position": ["v.at_x", "v.at_y", "v.at_z"] },
                    "pose_y": { "rotation": [0, format!("q.property('{POSE_Y}')"), 0] },
                    "pose_x": { "rotation": [format!("-q.property('{POSE_X}')"), 0, 0] },
                    "spin": { "rotation": [spin(0, ""), spin(1, "-"), spin(2, "-")] },
                }
            }
        }
    })
}

/// What a client works out before it draws a model: the way from where the model is to where
/// the server last sent it, as long as the server said it takes (Java's display interpolation).
/// The first place it hears of is where the model is, unless that is the first move of a model
/// that came at its display's place. Returns what it does once and on every
/// frame; the latter is skipped for models that never moved, which are nearly all.
fn glide() -> (String, String) {
    let once = ["x", "y", "z"].map(|a| format!("v.at_{a}=0;v.from_{a}=0;")).concat() + "v.nth=0;v.since=0;v.way=1;";
    let mut each = format!("v.new=v.nth!=q.property('{NTH}');");
    for (a, to) in ["x", "y", "z"].iter().zip(MOVE) {
        let _ = write!(each, "v.from_{a}=v.new?(v.nth==0&&q.property('{NTH}')!={FIRST_MOVE}?q.property('{to}'):v.at_{a}):v.from_{a};");
    }
    let _ = write!(each, "v.since=v.new?q.life_time:v.since;v.nth=q.property('{NTH}');");
    let _ = write!(each, "v.way=q.property('{GLIDE}')>0?math.clamp((q.life_time-v.since)/q.property('{GLIDE}'),0,1):1;");
    for (a, to) in ["x", "y", "z"].iter().zip(MOVE) {
        let _ = write!(each, "v.at_{a}=math.lerp(v.from_{a},q.property('{to}'),v.way);");
    }
    (once, format!("q.property('{NTH}')>0?{{{each}}};"))
}

/// A model's boxes as geometry, in the bones the animation moves.
fn geometry(id: &str, width: u32, height: u32, cubes: &[Json], reach: u32) -> Json {
    let pivot = json!([0, 8, 0]);
    json!({
        "description": {
            "identifier": id,
            "texture_width": width,
            "texture_height": height,
            "visible_bounds_width": 2 * reach,
            "visible_bounds_height": 2 * reach,
            "visible_bounds_offset": [0, 0.5, 0],
        },
        "bones": [
            { "name": "move", "pivot": pivot },
            { "name": "pose_y", "parent": "move", "pivot": pivot },
            { "name": "pose_x", "parent": "pose_y", "pivot": pivot },
            { "name": "spin", "parent": "pose_x", "pivot": pivot, "cubes": cubes },
        ],
    })
}

/// The models' files in the Bedrock resource pack: for each its picture, geometry and
/// client entity, and the one animation they share.
pub fn bedrock_files(models: &[Model], files: &mut Vec<(String, Vec<u8>)>) {
    if models.is_empty() {
        return;
    }
    let names: std::collections::HashSet<String> = models.iter().filter(|m| m.leads()).map(bedrock_name).collect();
    for (k, m) in models.iter().enumerate().filter(|(_, m)| m.leads()) {
        let name = bedrock_name(m);
        // Pictures, geometries and materials that several of a family have are there once.
        let (mut sheets, mut geometries, mut geos) = (Vec::new(), Vec::new(), Vec::new());
        let mut skins: [Vec<String>; 3] = Default::default();
        let mut all: [serde_json::Map<String, Json>; 3] = Default::default();
        let place = |n: usize| if n == 0 { "default".to_string() } else { format!("skin{n}") };
        // (Not what another model's files are called: beside `lamp` there may be a `lamp_2`.)
        let suffix = |n: usize| {
            let mut after = if n == 0 { String::new() } else { format!("_{n}") };
            while n > 0 && names.contains(&format!("{name}{after}")) {
                after.insert(0, '_');
            }
            after
        };
        let family: Vec<&Model> = models[k..].iter().filter(|o| o.actor == m.id).collect();
        for m in &family {
            let (sheet, side) = atlas(m);
            // (As for blocks with such pictures: the other material leaves a pixel out or draws it solid.)
            let translucent = (0..sheet.h).any(|y| (0..sheet.w).any(|x| (26..=229).contains(&sheet.get(x, y)[3])));
            let png = sheet.encode_png();
            let n = sheets.iter().position(|s| *s == png).unwrap_or_else(|| {
                all[0].insert(place(sheets.len()), json!(format!("textures/entity/flint/{name}{}", suffix(sheets.len()))));
                sheets.push(png);
                sheets.len() - 1
            });
            skins[0].push(format!("Texture.{}", place(n)));
            let shape = (side, side * m.textures.len().max(1) as u32, m.elements.iter().map(|e| cube(e, side)).collect::<Vec<Json>>(), m.reach);
            let n = geometries.iter().position(|g| *g == shape).unwrap_or_else(|| {
                let id = format!("geometry.flint.{name}{}", suffix(geometries.len()));
                geos.push(geometry(&id, shape.0, shape.1, &shape.2, shape.3));
                all[1].insert(place(geometries.len()), json!(id));
                geometries.push(shape);
                geometries.len() - 1
            });
            skins[1].push(format!("Geometry.{}", place(n)));
            // (A family of one has its material under the name every controller knows.)
            let (key, material) = match translucent {
                true if family.len() > 1 => ("blended", "entity_alphablend"),
                true => ("default", "entity_alphablend"),
                false => ("default", "entity_alphatest"),
            };
            all[2].insert(key.into(), json!(material));
            skins[2].push(format!("Material.{key}"));
        }
        let [mut textures, shapes, materials] = all;
        let (once, each) = glide();
        let mut controller = "controller.render.default".to_string();
        if family.len() > 1 {
            controller = format!("controller.render.flint.{name}");
            let of = |array: &str| format!("Array.{array}[q.property('{SKIN}')]");
            let [pictures, forms, looks] = &skins;
            let json = json!({
                "format_version": "1.8.0",
                "render_controllers": {
                    controller.as_str(): {
                        "arrays": {
                            "textures": { "Array.pictures": pictures },
                            "geometries": { "Array.shapes": forms },
                            "materials": { "Array.looks": looks },
                        },
                        "geometry": of("shapes"),
                        "materials": [{ "*": of("looks") }],
                        "textures": [of("pictures")],
                    }
                }
            });
            files.push((format!("render_controllers/flint_{name}.json"), to_bytes(&json)));
        } else if let Some(steps) = steps(m) {
            controller = format!("controller.render.flint.{name}");
            let pictures: Vec<String> = steps.order.iter().map(|n| format!("Texture.{}", place(*n))).collect();
            let now = format!("Array.steps[math.mod(math.floor(q.life_time * 20 / {}), {})]", steps.ticks, pictures.len());
            let json = json!({
                "format_version": "1.8.0",
                "render_controllers": {
                    controller.as_str(): {
                        "arrays": { "textures": { "Array.steps": pictures } },
                        "geometry": "Geometry.default",
                        "materials": [{ "*": "Material.default" }],
                        "textures": [now],
                    }
                }
            });
            files.push((format!("render_controllers/flint_{name}.json"), to_bytes(&json)));
            textures = (0..steps.sheets.len()).map(|n| (place(n), json!(format!("textures/entity/flint/{name}{}", suffix(n))))).collect();
            sheets = steps.sheets;
        }
        let entity = json!({
            "format_version": "1.10.0",
            "minecraft:client_entity": {
                "description": {
                    "identifier": m.id,
                    "materials": materials,
                    "textures": textures,
                    "geometry": shapes,
                    "animations": { "turn": "animation.flint.model" },
                    "scripts": { "initialize": [once], "pre_animation": [each], "animate": ["turn"] },
                    "render_controllers": [controller],
                }
            }
        });
        for (n, png) in sheets.into_iter().enumerate() {
            files.push((format!("textures/entity/flint/{name}{}.png", suffix(n)), png));
        }
        let geo = json!({ "format_version": format_of(family.iter().flat_map(|m| m.elements.iter())), "minecraft:geometry": geos });
        files.push((format!("models/entity/flint_{name}.geo.json"), to_bytes(&geo)));
        files.push((format!("entity/flint_{name}.entity.json"), to_bytes(&entity)));
    }
    files.push(("animations/flint_model.animation.json".into(), to_bytes(&animation())));
}

/// The entity properties of a model type, sorted by name as Mojang's server sends them;
/// a property's index is its place here.
const PROPERTIES: [&str; 11] = [AXIS, GLIDE, MOVE[0], MOVE[1], MOVE[2], NTH, PHASE, POSE_X, POSE_Y, SKIN, SPIN];

/// The body of SyncActorProperty for one model: its properties' definitions.
pub fn property_definitions(m: &Model) -> Compound {
    let float = |name: &str, min: f32, max: f32| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("type", Tag::Int(1));
        c.insert("min", Tag::Float(min));
        c.insert("max", Tag::Float(max));
        Tag::Compound(c)
    };
    let whole = |name: &str, max: i32| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("type", Tag::Int(0));
        c.insert("min", Tag::Int(0));
        c.insert("max", Tag::Int(max));
        Tag::Compound(c)
    };
    let to = |k: usize| float(MOVE[k], -FARTHEST, FARTHEST);
    let props = vec![
        whole(AXIS, 2),
        float(GLIDE, 0.0, 3600.0),
        to(0),
        to(1),
        to(2),
        whole(NTH, MOST_MOVES),
        float(PHASE, 0.0, 360.0),
        float(POSE_X, 0.0, 360.0),
        float(POSE_Y, 0.0, 360.0),
        whole(SKIN, FAMILY as i32 - 1),
        float(SPIN, -MAX_SPIN, MAX_SPIN),
    ];
    debug_assert!(PROPERTIES.windows(2).all(|w| w[0] < w[1]));
    let mut c = Compound::new();
    c.insert("properties", Tag::List(10, props));
    c.insert("type", Tag::String(m.id.clone()));
    c
}

/// What a client is told of a model beside its place: its properties.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    /// The axis, the number of the last move and the skin.
    whole: [i32; 3],
    /// The glide, the move, the phase, the pose and the spin.
    parts: [f32; 8],
}

/// The places of `Told`'s numbers in `PROPERTIES`.
const WHOLE: [u32; 3] = [0, 5, 9];
const PARTS: [u32; 8] = [1, 2, 3, 4, 6, 7, 8, 10];

impl Told {
    /// A model that stands `at` (in sixteenths of its own size, as the world has its axes) from
    /// its display's place, turned `yaw` degrees more than its pose. `seen` is when (`wall_ticks`)
    /// this client first drew the model: its animation counts from then, so the phase is where
    /// the clock stood at that moment, and the model stands as the clock says now.
    pub fn new(skin: usize, look: &Look, yaw: f32, at: [f32; 3], seen: u64) -> Told {
        let spin = look.spin.clamp(-MAX_SPIN, MAX_SPIN);
        let [x, y, z] = at.map(|v| v.clamp(-FARTHEST, FARTHEST) + 0.0);
        let moved = at != [0.0; 3];
        Told {
            whole: [look.axis as i32, moved as i32, skin as i32],
            parts: [0.0, x, y, 0.0 - z, clock_angle(spin, seen), wrap(look.pose[0]), wrap(look.pose[1] + yaw), spin],
        }
    }

    /// The same model after it was `last`, if it takes `time` seconds from one place to the other.
    pub fn after(mut self, last: &Told, time: f32) -> Told {
        self.whole[1] = last.whole[1];
        self.parts[0] = last.parts[0];
        if self.parts[1..4] != last.parts[1..4] {
            // (`FIRST_MOVE` is for that one alone: a client that has not drawn the model yet would
            // have it set out from its display's place.)
            self.whole[1] = match last.whole[1] {
                0 => FIRST_MOVE,
                1 => FIRST_MOVE + 1,
                n => n % MOST_MOVES + 1,
            };
            self.parts[0] = time.clamp(0.0, 3600.0);
        }
        self
    }

    /// The properties as AddActor and SetActorData carry them: the whole numbers, then the
    /// others, of each only those that are not as they were `last`.
    pub fn write(&self, b: &mut Vec<u8>, last: Option<&Told>) {
        use crate::net::buf::Put;
        let whole = |i: &usize| last.is_none_or(|l| l.whole[*i] != self.whole[*i]);
        b.uvar((0..WHOLE.len()).filter(whole).count() as u32);
        for i in (0..WHOLE.len()).filter(whole) {
            b.uvar(WHOLE[i]);
            b.zz32(self.whole[i]);
        }
        let part = |i: &usize| last.is_none_or(|l| l.parts[*i] != self.parts[*i]);
        b.uvar((0..PARTS.len()).filter(part).count() as u32);
        for i in (0..PARTS.len()).filter(part) {
            b.uvar(PARTS[i]);
            b.f32_le(self.parts[i]);
        }
    }
}

/// The body of AvailableActorIdentifiers: Mojang's list with Flint's own types that the client
/// has, and the models, the shapes of mobs and the paintings added.
pub fn actor_identifiers<'a>(own: &[(&str, i32)], models: &[Model], shapes: impl Iterator<Item = &'a super::shapes::Shape>, paintings: &[super::arts::Painting]) -> Compound {
    let entry = |id: &str, rid: i32, bid: &str, egg: u8, summonable: u8| {
        let mut c = Compound::new();
        c.insert("bid", Tag::String(bid.into()));
        c.insert("hasspawnegg", Tag::Byte(egg as i8));
        c.insert("id", Tag::String(id.into()));
        c.insert("rid", Tag::Int(rid));
        c.insert("summonable", Tag::Byte(summonable as i8));
        Tag::Compound(c)
    };
    let mut list = Vec::new();
    for line in BEDROCK_ACTORS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        if let [id, rid, bid, egg, summonable] = w[..] {
            let bid = if bid == "-" { "" } else { bid };
            list.push(entry(id, rid.parse().unwrap_or(0), bid, egg.parse().unwrap_or(0), summonable.parse().unwrap_or(0)));
        }
    }
    for (id, rid) in own.iter().copied() {
        list.push(entry(id, rid, "", 0, 0));
    }
    for m in models.iter().filter(|m| m.leads()) {
        list.push(entry(&m.id, m.rid, "", 0, 0));
    }
    for s in shapes {
        list.push(entry(&s.actor, s.rid, "", 0, 0));
    }
    for p in paintings {
        list.push(entry(&p.actor, p.rid, "", 0, 0));
    }
    let mut c = Compound::new();
    c.insert("idlist", Tag::List(10, list));
    c
}

fn to_bytes(v: &Json) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COG: &str = r##"{
        "credit": "Made with Blockbench",
        "textures": { "0": "gems:block/whatever" },
        "elements": [
            { "from": [2, 7, 2], "to": [14, 9, 14], "faces": { "north": { "uv": [0, 0, 12, 2], "texture": "#teeth" }, "up": { "texture": "#face" } } },
            { "from": [7, 0, 7], "to": [9, 16, 9], "rotation": { "angle": 22.5, "axis": "y", "origin": [8, 8, 8] },
              "faces": { "east": { "uv": [0, 0, 2, 16], "texture": "#teeth", "rotation": 180 } } }
        ]
    }"##;

    fn keys() -> Vec<String> {
        vec!["face".into(), "teeth".into()]
    }

    #[test]
    fn a_slabs_foot_covers_the_ground() {
        let part = |from, to| Element { from, to, rotation: None, faces: Vec::new() };
        assert!(covers_ground(&[part([0.0; 3], [16.0, 0.1, 16.0]), part([5.0, 0.0, 5.0], [11.0, 8.0, 11.0])]));
        assert!(covers_ground(&[part([-2.0, -1.0, 0.0], [8.0, 2.0, 16.0]), part([8.0, 0.0, 0.0], [16.0, 5.0, 16.0])]));
        assert!(!covers_ground(&[part([1.0, 0.0, 1.0], [15.0, 2.0, 15.0]), part([0.0, 2.0, 0.0], [16.0, 8.0, 16.0])]));
        let turned = Element { rotation: Some((1, 45.0, [8.0; 3])), ..part([0.0; 3], [16.0, 1.0, 16.0]) };
        assert!(!covers_ground(&[turned]));
        let pedestal = parse(include_str!("../../plugin-sdk/examples/gems/assets/pedestal.json"), &["stone".into(), "ruby".into()]);
        assert!(covers_ground(&pedestal.unwrap()));
    }

    #[test]
    fn a_java_block_model_is_read_and_checked() {
        let e = parse(COG, &keys()).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].from, e[0].to), ([2.0, 7.0, 2.0], [14.0, 9.0, 14.0]));
        // A face without uv gets Java's own: the part of the picture over the box.
        assert_eq!(
            e[0].faces,
            vec![
                (Face::Up, FaceTex { key: 0, uv: [2.0, 2.0, 14.0, 14.0], rotation: 0 }),
                (Face::North, FaceTex { key: 1, uv: [0.0, 0.0, 12.0, 2.0], rotation: 0 }),
            ]
        );
        assert_eq!(e[1].rotation, Some((1, 22.5, [8.0; 3])));
        let bad = |json: &str| parse(json, &keys()).unwrap_err();
        assert!(bad("{}").contains("no \"elements\""));
        assert!(bad(r#"{"elements": [{"from": [0,0,0], "to": [40,1,1]}]}"#).contains("within -16 to 32"));
        assert!(bad(r##"{"elements": [{"from": [0,0,0], "to": [1,1,1], "faces": {"up": {"texture": "#nope"}}}]}"##).contains("\"nope\""));
        assert!(bad(r#"{"elements": [{"from": [0,0,0], "to": [1,1,1], "rotation": {"axis": "y", "angle": 60}}]}"#).contains("45 degrees"));
    }

    #[test]
    fn poses_turn_like_block_states() {
        let apply = |q: [f32; 4], v: [f32; 3]| {
            let p = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
            [p[0].round(), p[1].round(), p[2].round()]
        };
        let north = [0.0, 0.0, -1.0];
        // y 90 turns north east, x 90 turns north down, as in a block state.
        assert_eq!(apply(left_rotation([0.0, 90.0], 1, 0.0), north), [1.0, 0.0, 0.0]);
        assert_eq!(apply(left_rotation([90.0, 0.0], 1, 0.0), north), [0.0, -1.0, 0.0]);
        // A log lying along x: its top (y) points east-west.
        assert_eq!(apply(left_rotation([90.0, 90.0], 1, 0.0), [0.0, 1.0, 0.0]).map(f32::abs), [1.0, 0.0, 0.0]);
        // A spin of 90 round y, seen from the top, is anticlockwise: east goes north.
        assert_eq!(apply(left_rotation([0.0, 0.0], 1, 90.0), [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        assert_eq!(glide_ticks(0.0), 0);
        assert_eq!((glide_ticks(1.0), glide_ticks(9.0), glide_ticks(-45.0), glide_ticks(200.0)), (20, 10, 2, 1));
    }

    #[test]
    fn a_block_drawn_with_a_model_has_geometry_the_world_way_round() {
        let e = parse(COG, &keys()).unwrap();
        let geo = block_geometry("geometry.x", &e, |k| Some(keys()[k].clone()));
        let geo = &geo["minecraft:geometry"][0];
        assert_eq!(geo["description"]["identifier"], "geometry.x");
        let cubes = &geo["bones"][0]["cubes"];
        assert_eq!((cubes[0]["origin"].clone(), cubes[0]["size"].clone()), (json!([-6.0, 7.0, -6.0]), json!([12.0, 2.0, 12.0])));
        assert_eq!(cubes[0]["uv"]["north"], json!({ "uv": [0.0, 0.0], "uv_size": [12.0, 2.0], "material_instance": "teeth" }));
        assert_eq!(cubes[0]["uv"]["up"], json!({ "uv": [14.0, 14.0], "uv_size": [-12.0, -12.0], "material_instance": "face" }));
        assert_eq!((cubes[1]["pivot"].clone(), cubes[1]["rotation"].clone()), (json!([0.0, 8.0, 0.0]), json!([0.0, -22.5, 0.0])));
        // What is in the west of the block on Java is at a positive x, and north stays north.
        let corner = Element { from: [0.0, 0.0, 0.0], to: [2.0, 3.0, 4.0], rotation: Some((2, 45.0, [1.0, 2.0, 3.0])), faces: Vec::new() };
        let c = &block_geometry("geometry.x", &[corner], |_| None)["minecraft:geometry"][0]["bones"][0]["cubes"][0];
        assert_eq!(
            (c["origin"].clone(), c["pivot"].clone(), c["rotation"].clone()),
            (json!([6.0, 0.0, -8.0]), json!([7.0, 2.0, -5.0]), json!([0.0, 0.0, 45.0]))
        );
        // A box with a block's own pictures: the faces go by the side they are on.
        let slab = box_elements([0.0; 3], [16.0, 8.0, 16.0]);
        let c = &block_geometry("geometry.x", &slab, |_| None)["minecraft:geometry"][0]["bones"][0]["cubes"][0];
        assert_eq!(c["uv"]["east"], json!({ "uv": [0.0, 8.0], "uv_size": [16.0, 8.0] }));
        assert_eq!(java_elements(&slab, &BOX_KEYS)[0]["faces"]["north"], json!({ "texture": "#front", "uv": [0.0, 8.0, 16.0, 16.0] }));
        // One box without a side would keep Java's game from drawing the others.
        let bare = Element { from: [0.0; 3], to: [1.0; 3], rotation: None, faces: Vec::new() };
        assert_eq!(java_elements(&[vec![bare], slab.clone()].concat(), &BOX_KEYS), java_elements(&slab, &BOX_KEYS));
    }

    #[test]
    fn a_block_cannot_be_drawn_larger_than_bedrock_allows() {
        let one = |from, to, rotation| block_problem(&[Element { from, to, rotation, faces: Vec::new() }]);
        assert_eq!(block_problem(&parse(COG, &keys()).unwrap()), None);
        assert_eq!(one([-7.0; 3], [23.0; 3], None), None, "30 each way");
        assert!(one([-8.0; 3], [23.0; 3], None).unwrap().contains("larger than 30"));
        assert!(one([-7.0, 0.0, -7.0], [23.0, 16.0, 23.0], Some((1, 45.0, [8.0; 3]))).unwrap().contains("larger than 30"), "turned it is wider");
        assert!(one([0.0, 14.0, 0.0], [16.0, 32.0, 16.0], None).unwrap().contains("farther"));
        assert!(one([17.0, 0.0, 0.0], [20.0, 16.0, 16.0], None).unwrap().contains("outside"));
        // A box turned back into the cube counts where it ends up.
        assert_eq!(one([15.5, 0.0, 0.0], [16.0, 8.0, 16.0], Some((2, 45.0, [16.0, 0.0, 8.0]))), None);
    }

    #[test]
    fn models_become_bedrock_geometry_with_a_mirrored_frame() {
        let e = parse(COG, &keys()).unwrap();
        let c = cube(&e[0], 32);
        assert_eq!(c["origin"], json!([-6.0, 7.0, -6.0]));
        assert_eq!(c["size"], json!([12.0, 2.0, 12.0]));
        // Java's north face is Bedrock's south one, from the second picture (32 px down,
        // twice the size); the up face's picture lies half a turn round.
        assert_eq!(c["uv"]["south"], json!({ "uv": [0.0, 32.0], "uv_size": [24.0, 4.0] }));
        assert_eq!(c["uv"]["up"], json!({ "uv": [4.0, 4.0], "uv_size": [24.0, 24.0] }));
        let c = cube(&e[1], 32);
        assert_eq!((c["pivot"].clone(), c["rotation"].clone()), (json!([0.0, 8.0, 0.0]), json!([0.0, -22.5, 0.0])));
        // A Java east face turned half round is a Bedrock west face drawn half round.
        assert_eq!(c["uv"]["west"], json!({ "uv": [4.0, 64.0], "uv_size": [-4.0, -32.0] }));
        // A quarter turn is said in the file, which is of a newer format then.
        assert_eq!(block_geometry("geometry.a", &e, |_| None)["format_version"], "1.12.0");
        let e = parse(&COG.replace("180", "90"), &keys()).unwrap();
        assert_eq!(cube(&e[1], 32)["uv"]["west"], json!({ "uv": [0.0, 32.0], "uv_size": [4.0, 32.0], "uv_rotation": 90 }));
        let g = block_geometry("geometry.a", &e, |_| None);
        assert_eq!(g["format_version"], "1.21.0");
        assert_eq!(g["minecraft:geometry"][0]["bones"][0]["cubes"][1]["uv"]["east"], json!({ "uv": [0.0, 0.0], "uv_size": [2.0, 16.0], "uv_rotation": 90 }));
    }

    #[test]
    fn half_clear_pictures_are_blended_on_bedrock() {
        let material = |alpha: u8| {
            let picture = Image::from_rgba(1, 1, &[60, 110, 220, alpha]).unwrap().encode_png();
            let m = Model { id: "sea:tile".into(), elements: parse(COG, &keys()).unwrap(), keys: keys(), textures: vec![picture.clone(), picture], rid: 0, actor: "sea:tile".into(), skin: 0, reach: REACH };
            let mut files = Vec::new();
            bedrock_files(&[m], &mut files);
            let entity = files.iter().find(|f| f.0.starts_with("entity/")).unwrap();
            let entity: Json = serde_json::from_slice(&entity.1).unwrap();
            entity["minecraft:client_entity"]["description"]["materials"]["default"].as_str().unwrap().to_string()
        };
        assert_eq!([0, 215, 255].map(material), ["entity_alphatest", "entity_alphablend", "entity_alphatest"]);
    }

    #[test]
    fn bedrock_looks_for_a_model_as_far_as_it_says_it_reaches() {
        let bounds = |more: &str| {
            let json = COG.replacen('{', &format!("{{{more}"), 1);
            let picture = Image::from_rgba(1, 1, &[1, 2, 3, 255]).unwrap().encode_png();
            let m = CustomModel { name: "cloud".into(), model: json.clone(), textures: keys().into_iter().map(|k| (k, picture.clone())).collect(), moves: None };
            let mut files = Vec::new();
            bedrock_files(&[Model::new("sky:cloud".into(), &m, parse(&json, &keys()).unwrap(), 0)], &mut files);
            let geo: Json = serde_json::from_slice(&files.iter().find(|f| f.0.starts_with("models/")).unwrap().1).unwrap();
            let d = &geo["minecraft:geometry"][0]["description"];
            [&d["visible_bounds_width"], &d["visible_bounds_height"]].map(|v| v.as_u64().unwrap())
        };
        assert_eq!(["", r#""flint:reach": 700,"#, r#""flint:reach": 0.5,"#, r#""flint:reach": "far","#].map(bounds), [[4; 2], [1400; 2], [4; 2], [4; 2]]);
    }

    /// Models whose names differ in the number at their end share one entity type.
    #[test]
    fn a_family_of_models_is_one_entity_type_on_bedrock() {
        let picture = |red: u8, alpha: u8| Image::from_rgba(1, 1, &[red, 110, 220, alpha]).unwrap().encode_png();
        let one = |id: &str, red: u8, alpha: u8, boxes: usize| {
            let elements = parse(COG, &keys()).unwrap()[..boxes].to_vec();
            Model { id: id.into(), elements, keys: keys(), textures: vec![picture(red, alpha); 2], rid: 0, actor: id.into(), skin: 0, reach: REACH }
        };
        let mut all = vec![one("sea:rock", 1, 255, 1), one("sea:wave0", 1, 255, 1), one("sea:wave1", 2, 200, 1), one("sea:wave2", 1, 255, 2)];
        families(&mut all);
        let of: Vec<(&str, usize, bool)> = all.iter().map(|m| (m.actor.as_str(), m.skin, m.leads())).collect();
        assert_eq!(of, [("sea:rock", 0, true), ("sea:wave0", 0, true), ("sea:wave0", 1, false), ("sea:wave0", 2, false)]);
        let mut files = Vec::new();
        bedrock_files(&all, &mut files);
        let read = |name: &str| -> Json { serde_json::from_slice(&files.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("{name}")).1).unwrap() };
        assert_eq!(files.iter().filter(|f| f.0.starts_with("entity/")).count(), 2);
        // What two of them have alike is there once.
        let entity = &read("entity/flint_sea_wave0.entity.json")["minecraft:client_entity"]["description"];
        assert_eq!(entity["textures"], json!({ "default": "textures/entity/flint/sea_wave0", "skin1": "textures/entity/flint/sea_wave0_1" }));
        assert_eq!(entity["geometry"], json!({ "default": "geometry.flint.sea_wave0", "skin1": "geometry.flint.sea_wave0_1" }));
        assert_eq!(read("models/entity/flint_sea_wave0.geo.json")["minecraft:geometry"].as_array().unwrap().len(), 2);
        let controller = &read("render_controllers/flint_sea_wave0.json")["render_controllers"]["controller.render.flint.sea_wave0"];
        assert_eq!(controller["arrays"]["textures"]["Array.pictures"], json!(["Texture.default", "Texture.skin1", "Texture.default"]));
        assert_eq!(controller["arrays"]["geometries"]["Array.shapes"], json!(["Geometry.default", "Geometry.default", "Geometry.skin1"]));
        // One beside them that has the name their second picture would have.
        let mut all = vec![one("sea:wave", 1, 255, 1), one("sea:wave1", 2, 255, 2), one("sea:wave_1", 3, 255, 1)];
        (all[1].actor, all[1].skin) = (all[0].id.clone(), 1);
        let mut files = Vec::new();
        bedrock_files(&all, &mut files);
        let pictures: Vec<&str> = files.iter().filter_map(|f| f.0.strip_prefix("textures/entity/flint/")).collect();
        assert_eq!(pictures, ["sea_wave.png", "sea_wave__1.png", "sea_wave_1.png"]);
        assert_eq!(controller["arrays"]["materials"]["Array.looks"], json!(["Material.default", "Material.blended", "Material.default"]));
        assert_eq!(read("entity/flint_sea_rock.entity.json")["minecraft:client_entity"]["description"]["render_controllers"], json!(["controller.render.default"]));
    }
}
