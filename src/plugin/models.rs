//! Models of a plugin's own (plugin API 0.16): shapes put into the world on their own, not
//! as blocks, that stand any way and spin (shafts, cogs, wheels, fans).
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
//!   boxes as geometry in three bones (turned round the vertical, round the east-west line,
//!   and spinning), moved by one shared animation from four entity properties the server
//!   sets (pose x and y, spin axis and speed). The client spins it by itself.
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
//! has drawn a model yet.

use super::CustomModel;
use super::zip::Zip;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::{Value as Json, json};

/// The keys in a model display's item `custom_data`.
pub const MODEL: &str = "flint:model";
pub const POSE_X: &str = "flint:pose_x";
pub const POSE_Y: &str = "flint:pose_y";
pub const AXIS: &str = "flint:axis";
pub const SPIN: &str = "flint:spin";

/// Limits on what a plugin may add.
pub const MAX_MODELS: usize = 256;
const MAX_ELEMENTS: usize = 256;
const MAX_KEYS: usize = 16;
const MAX_JSON: usize = 256 * 1024;
const MAX_TEXTURE_BYTES: usize = 256 * 1024;
const TEXTURE_SIDES: std::ops::RangeInclusive<u32> = 8..=64;
/// Fastest spin, degrees a tick (a little under a turn a tick).
pub const MAX_SPIN: f32 = 360.0;
/// Bedrock entity runtime ids for models start here (vanilla's go up to 257).
const FIRST_RID: i32 = 4096;

/// The Bedrock entity ids Mojang's server lists (`AvailableActorIdentifiers`).
const BEDROCK_ACTORS: &str = include_str!("../../assets/bedrock_actor_identifiers.txt");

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
    fn java(self) -> &'static str {
        FACES.iter().find(|(_, f)| *f == self).map_or("north", |(n, _)| n)
    }
    /// The face's name in Bedrock geometry (whose frame is mirrored north to south).
    fn bedrock(self) -> &'static str {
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
    fn default_uv(self, f: [f32; 3], t: [f32; 3]) -> [f32; 4] {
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
        let mut faces = Vec::new();
        if let Some(fs) = e.get("faces").and_then(Json::as_object) {
            for (name, face) in FACES {
                let Some(f) = fs.get(name) else { continue };
                let key = f.get("texture").and_then(Json::as_str).unwrap_or("");
                let key = key.strip_prefix('#').unwrap_or(key);
                let Some(k) = keys.iter().position(|x| x == key) else {
                    return Err(bad(&format!("has a {name} face with the picture \"{key}\", which the model was not given")));
                };
                let uv = match f.get("uv") {
                    None => face.default_uv(from, to),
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
        out.push(Element { from, to, rotation, faces });
    }
    Ok(out)
}

/// What is wrong with a model a plugin declared, if anything; else its boxes.
pub fn check(m: &CustomModel) -> Result<Vec<Element>, String> {
    if m.textures.is_empty() || m.textures.len() > MAX_KEYS {
        return Err(format!("it must have 1 to {MAX_KEYS} pictures"));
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
                return Err(format!("its picture \"{key}\" is {}x{}: it must be square, 8x8 to 64x64", img.w, img.h));
            }
            Ok(_) => {}
        }
        keys.push(key.clone());
    }
    parse(&m.model, &keys)
}

impl Model {
    pub fn new(id: String, m: &CustomModel, elements: Vec<Element>, k: usize) -> Model {
        Model {
            id,
            elements,
            keys: m.textures.iter().map(|(k, _)| k.clone()).collect(),
            textures: m.textures.iter().map(|(_, png)| png.clone()).collect(),
            rid: FIRST_RID + k as i32,
        }
    }

    fn parts(&self) -> (&str, &str) {
        self.id.split_once(':').unwrap_or(("flint", &self.id))
    }

    /// The `item_model` a Java display shows it with (`gems:model/cog`).
    pub fn java_item_model(&self) -> String {
        let (ns, name) = self.parts();
        format!("{ns}:model/{name}")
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

fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
}

/// A right-handed turn of `deg` degrees round axis 0 (x), 1 (y) or 2 (z).
fn turn(axis: usize, deg: f32) -> [f32; 4] {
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

/// How many ticks ahead a Java client is sent a spinning model's rotation: as far as it
/// may glide (a quarter turn at most, so it glides the right way), at most a second.
pub fn glide_ticks(spin: f32) -> u32 {
    if spin == 0.0 { 0 } else { ((90.0 / spin.abs()).floor() as u32).clamp(1, 20) }
}

// ---------- Java ----------

const AXES: [&str; 3] = ["x", "y", "z"];

/// The model's files in the Java resource pack: its item definition (what `item_model`
/// names), the block model and the pictures.
pub fn java_files(m: &Model, zip: &mut Zip) {
    let (ns, name) = m.parts();
    let at = format!("{ns}:model/{name}");
    zip.file(&format!("assets/{ns}/items/model/{name}.json"), &to_bytes(&json!({ "model": { "type": "minecraft:model", "model": at } })));
    // Under textures/block, which the client's block atlas takes pictures from.
    let pictures = format!("{ns}:block/model/{name}");
    let mut textures = serde_json::Map::new();
    for key in &m.keys {
        textures.insert(key.clone(), json!(format!("{pictures}/{key}")));
    }
    textures.insert("particle".into(), json!(format!("{pictures}/{}", m.keys[0])));
    let elements: Vec<Json> = m
        .elements
        .iter()
        .map(|e| {
            let mut faces = serde_json::Map::new();
            for (face, t) in &e.faces {
                let mut f = json!({ "texture": format!("#{}", m.keys[t.key]), "uv": t.uv });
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
        })
        .collect();
    zip.file(&format!("assets/{ns}/models/model/{name}.json"), &to_bytes(&json!({ "textures": textures, "elements": elements })));
    for (key, png) in m.keys.iter().zip(&m.textures) {
        zip.file(&format!("assets/{ns}/textures/block/model/{name}/{key}.png"), png);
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
fn atlas(m: &Model) -> (Vec<u8>, u32) {
    let images: Vec<Image> = m.textures.iter().filter_map(|png| Image::decode_png(png).ok()).collect();
    let side = images.iter().map(|i| i.w).max().unwrap_or(16);
    let mut sheet = Image::new(side, side * images.len().max(1) as u32);
    for (k, img) in images.iter().enumerate() {
        sheet.blit(img, [0, 0, img.w, img.h], [0, k as u32 * side, side, side], false);
    }
    (sheet.encode_png(), side)
}

/// One box as a Bedrock cube.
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
        let (mut at, mut size) = ([u1 * s, top + v1 * s], [(u2 - u1) * s, (v2 - v1) * s]);
        // Up and down faces lie the other way round in Bedrock's frame; a picture turned
        // by half a turn is drawn so too. Quarter turns are not drawn on Bedrock.
        let half = matches!(face, Face::Up | Face::Down) != (tex.rotation == 180);
        if half {
            at = [at[0] + size[0], at[1] + size[1]];
            size = [-size[0], -size[1]];
        }
        uv.insert(face.bedrock().into(), json!({ "uv": at, "uv_size": size }));
    }
    c["uv"] = Json::Object(uv);
    c
}

/// The animation every model shares: the pose bones turn by the pose properties, the spin
/// bone by its speed (degrees a tick, 20 ticks a second) over the time since the client
/// first drew it. See the module documentation for the signs.
fn animation() -> Json {
    let spin = |axis: u8, sign: &str| format!("q.property('{AXIS}') == {axis} ? {sign}q.anim_time * 20 * q.property('{SPIN}') : 0");
    json!({
        "format_version": "1.8.0",
        "animations": {
            "animation.flint.model": {
                "loop": true,
                "animation_length": 3600,
                "bones": {
                    "pose_y": { "rotation": [0, format!("q.property('{POSE_Y}')"), 0] },
                    "pose_x": { "rotation": [format!("-q.property('{POSE_X}')"), 0, 0] },
                    "spin": { "rotation": [spin(0, ""), spin(1, "-"), spin(2, "-")] },
                }
            }
        }
    })
}

/// The models' files in the Bedrock resource pack: for each its picture, geometry and
/// client entity, and the one animation they share.
pub fn bedrock_files(models: &[Model], files: &mut Vec<(String, Vec<u8>)>) {
    if models.is_empty() {
        return;
    }
    for m in models {
        let name = bedrock_name(m);
        let (png, side) = atlas(m);
        let geometry = format!("geometry.flint.{name}");
        let pivot = json!([0, 8, 0]);
        let cubes: Vec<Json> = m.elements.iter().map(|e| cube(e, side)).collect();
        let geo = json!({
            "format_version": "1.12.0",
            "minecraft:geometry": [{
                "description": {
                    "identifier": geometry,
                    "texture_width": side,
                    "texture_height": side * m.textures.len().max(1) as u32,
                    "visible_bounds_width": 4,
                    "visible_bounds_height": 4,
                    "visible_bounds_offset": [0, 0.5, 0],
                },
                "bones": [
                    { "name": "pose_y", "pivot": pivot },
                    { "name": "pose_x", "parent": "pose_y", "pivot": pivot },
                    { "name": "spin", "parent": "pose_x", "pivot": pivot, "cubes": cubes },
                ],
            }],
        });
        let entity = json!({
            "format_version": "1.10.0",
            "minecraft:client_entity": {
                "description": {
                    "identifier": m.id,
                    "materials": { "default": "entity_alphatest" },
                    "textures": { "default": format!("textures/entity/flint/{name}") },
                    "geometry": { "default": geometry },
                    "animations": { "turn": "animation.flint.model" },
                    "scripts": { "animate": ["turn"] },
                    "render_controllers": ["controller.render.default"],
                }
            }
        });
        files.push((format!("textures/entity/flint/{name}.png"), png));
        files.push((format!("models/entity/flint_{name}.geo.json"), to_bytes(&geo)));
        files.push((format!("entity/flint_{name}.entity.json"), to_bytes(&entity)));
    }
    files.push(("animations/flint_model.animation.json".into(), to_bytes(&animation())));
}

/// The entity properties of a model type, sorted by name as Mojang's server sends them;
/// a property's index is its place here.
const PROPERTIES: [&str; 4] = [AXIS, POSE_X, POSE_Y, SPIN];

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
    let mut axis = Compound::new();
    axis.insert("name", Tag::String(AXIS.into()));
    axis.insert("type", Tag::Int(0));
    axis.insert("min", Tag::Int(0));
    axis.insert("max", Tag::Int(2));
    let props = vec![Tag::Compound(axis), float(POSE_X, 0.0, 360.0), float(POSE_Y, 0.0, 360.0), float(SPIN, -MAX_SPIN, MAX_SPIN)];
    debug_assert!(PROPERTIES.windows(2).all(|w| w[0] < w[1]));
    let mut c = Compound::new();
    c.insert("properties", Tag::List(10, props));
    c.insert("type", Tag::String(m.id.clone()));
    c
}

/// A model actor's properties as AddActor and SetActorData carry them: the axis as the
/// one whole-number property, then the pose and spin.
pub fn write_properties(b: &mut Vec<u8>, look: &Look) {
    use crate::net::buf::Put;
    b.uvar(1);
    b.uvar(0);
    b.zz32(look.axis as i32);
    b.uvar(3);
    for (k, v) in [(1u32, wrap(look.pose[0])), (2, wrap(look.pose[1])), (3, look.spin.clamp(-MAX_SPIN, MAX_SPIN))] {
        b.uvar(k);
        b.f32_le(v);
    }
}

/// The body of AvailableActorIdentifiers: Mojang's list with the models added.
pub fn actor_identifiers(models: &[Model]) -> Compound {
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
    for m in models {
        list.push(entry(&m.id, m.rid, "", 0, 0));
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
    fn models_become_bedrock_geometry_with_a_mirrored_frame() {
        let e = parse(COG, &keys()).unwrap();
        let c = cube(&e[0], 32);
        assert_eq!(c["origin"], json!([-6.0, 7.0, -6.0]));
        assert_eq!(c["size"], json!([12.0, 2.0, 12.0]));
        // Java's north face is Bedrock's south one, from the second picture (32 px down,
        // twice the size); the up face's picture lies half a turn round.
        assert_eq!(c["uv"]["south"], json!({ "uv": [0.0, 32.0], "uv_size": [24.0, 4.0] }));
        assert_eq!(c["uv"]["up"], json!({ "uv": [28.0, 28.0], "uv_size": [-24.0, -24.0] }));
        let c = cube(&e[1], 32);
        assert_eq!((c["pivot"].clone(), c["rotation"].clone()), (json!([0.0, 8.0, 0.0]), json!([0.0, -22.5, 0.0])));
        // A Java east face turned half round is a Bedrock west face drawn half round.
        assert_eq!(c["uv"]["west"], json!({ "uv": [4.0, 64.0], "uv_size": [-4.0, -32.0] }));
    }
}
