//! Shapes and movements of a plugin's own mobs (plugin API 0.49): boxes on bones that turn,
//! as Blockbench exports a "Bedrock Entity" (geometry, animations and one picture).
//!
//! Flint shows such a mob to each edition with nothing installed:
//!
//! - **Bedrock**: an entity type of its own (`gems:mob_ruby_beetle`), drawn by the resource
//!   pack with the plugin's own geometry and animations. The client plays them itself; the
//!   server says which by two entity properties (`write_properties`).
//! - **Java**: the mob it is made like, unseen, with an item display riding it for every bone
//!   that has boxes. The resource pack holds an item model for each, and the server works
//!   out how the bones stand and sends it ahead, for the client to glide there
//!   (`game::mob::body`).
//!
//! Directions. The files' frame is left-handed: x to the mob's left, y up, and z to its
//! back, in sixteenths of a block. A mob that looks south (yaw 0) has a point (x, y, z) of
//! the file at (x, y, -z) in the world, and a bone turned by (x, y, z) degrees is turned by
//! Rz(-z) Ry(-y) Rx(x) there, right-handed. A box's faces are called after the files' frame:
//! its "north" face is the mob's front, which looks south, and its "east" face is on the
//! mob's right. Pictures lie on up and down faces as Java's do. All this is worked out from
//! Blockbench's exporter and from how the game's own player skins are laid out.

use super::MobShape;
use super::content::{JavaFiles, split};
use super::cues::{self, Cue};
use super::formula::{Facts, Formula, STEP};
use super::models::Face;
use super::worn::{self, Limb};
use crate::skin::image::Image;
use serde_json::{Value as Json, json};
use std::fmt::Write;
use std::sync::Arc;

/// The number of the first shape's Bedrock type, after those of the models.
pub const FIRST_RID: i32 = super::models::FIRST_RID + super::models::MAX_MODELS as i32;
const MAX_JSON: usize = 1024 * 1024;
pub(super) const MAX_BONES: usize = 64;
const MAX_BOXES: usize = 512;
const MAX_ANIMATIONS: usize = 64;
/// Moments an animation says something about, all bones together.
const MAX_KEYS: usize = 8192;
/// The longest an animation is, in seconds.
const MAX_LENGTH: f32 = 600.0;
const MAX_TEXTURE_BYTES: usize = 1024 * 1024;
const TEXTURE_SIDES: std::ops::RangeInclusive<u32> = 16..=512;
/// How far from the mob's feet its boxes may reach, in sixteenths of a block.
const REACH: f32 = 512.0;
/// How far from its middle an item model may reach.
const MODEL_REACH: f32 = 23.9;

/// The movements the server plays by itself, by name.
pub const IDLE: &str = "idle";
pub const WALK: &str = "walk";
pub const ATTACK: &str = "attack";
pub const HURT: &str = "hurt";
pub const DEATH: &str = "death";

/// One box of a bone, in the file's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Cube {
    pub(super) origin: [f32; 3],
    pub(super) size: [f32; 3],
    pub(super) inflate: f32,
    /// Degrees and the point it turns round.
    pub(super) turn: Option<([f32; 3], [f32; 3])>,
    /// By its Java name in the world, with what it shows of the picture in the file's own
    /// pixels (left, top, right, bottom as Java has them) and quarter turns.
    pub(super) faces: Vec<(Face, [f32; 4], u16)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    /// An earlier bone.
    pub parent: Option<u16>,
    pub(super) pivot: [f32; 3],
    /// Degrees.
    turn: [f32; 3],
    pub(super) cubes: Vec<Cube>,
    /// How much larger than its item model it is shown on Java, whose models are small.
    grow: f32,
}

/// What becomes of an animation at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It is over.
    Over,
    /// It stays the way it ended.
    Stays,
    /// It begins again.
    Again,
}

/// A number of an animation.
#[derive(Clone, Debug, PartialEq)]
pub enum Number {
    Is(f32),
    Formula(Arc<Formula>),
}

impl Number {
    fn of(&self, facts: &Facts) -> f32 {
        match self {
            Number::Is(n) => *n,
            Number::Formula(f) => f.of(facts),
        }
    }
}

fn all_of(v: &[Number; 3], facts: &Facts) -> [f32; 3] {
    v.each_ref().map(|n| n.of(facts))
}

/// What one channel (turn, place or size) of a bone is at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Seconds.
    pub at: f32,
    /// As it is come to, and as it is left.
    pub before: [Number; 3],
    pub after: [Number; 3],
    /// Curved (Catmull-Rom) to and from its neighbours.
    pub smooth: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channels {
    pub turn: Vec<Key>,
    pub place: Vec<Key>,
    pub size: Vec<Key>,
}

impl Channels {
    fn each(&self) -> impl Iterator<Item = &Vec<Key>> {
        [&self.turn, &self.place, &self.size].into_iter()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// The last word of the file's name for it: `walk` of `animation.beetle.walk`.
    pub name: String,
    /// Seconds.
    pub length: f32,
    pub end: End,
    /// It is all formulas and the file does not say how long it takes: it goes on, and its time with it.
    pub endless: bool,
    /// How its time goes by, if not as time does: what that is after a look at it (`anim_time_update`).
    pub clock: Option<Formula>,
    /// Some formula asks for more than the time.
    pub asks: bool,
    /// By the bones' places in the list they were read with.
    pub bones: Vec<(u16, Channels)>,
    /// What it gives off, in turn.
    pub cues: Vec<Cue>,
}

/// The shape of a mob, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The mob's id, `gems:ruby_beetle`.
    pub id: String,
    /// What Bedrock clients know it by, `gems:mob_ruby_beetle`, and that type's number.
    pub actor: String,
    pub rid: i32,
    /// Parents before children.
    pub bones: Vec<Bone>,
    /// The bones that have boxes, or that armour is drawn on: those Java clients have an entity for.
    pub drawn: Vec<u16>,
    /// The bones what it holds is in, and whether that is its left hand.
    pub hands: Vec<(u16, bool)>,
    /// The bones that armour is drawn on, if it is on any.
    pub limbs: Vec<(u16, Limb)>,
    /// The bone that turns to where the mob looks.
    pub head: Option<u16>,
    /// By name.
    pub animations: Vec<Animation>,
    texture: Vec<u8>,
    /// How large the picture is to the file.
    uv_size: [f32; 2],
    /// Something shows through it.
    translucent: bool,
    /// The bones as the file has them, for Bedrock's pack.
    raw: Vec<Json>,
    /// Some face shows its picture turned, which takes a newer format of the file.
    turned_uv: bool,
    /// How it stands while it walks and stands about.
    pub(super) kept: super::poses::Kept,
}

impl Shape {
    /// Once it is in the packs, its picture and its file are.
    pub fn packed(&mut self) {
        (self.texture, self.raw) = (Vec::new(), Vec::new());
    }
}

// ---------- reading ----------

fn number(v: &Json) -> Result<f32, String> {
    let n = match v {
        Json::Number(n) => n.as_f64(),
        Json::String(s) => Some(s.trim().parse::<f64>().map_err(|_| format!("has the formula \"{s}\": only numbers can be read"))?),
        _ => None,
    };
    n.map(|n| n as f32).filter(|n| n.is_finite()).ok_or_else(|| "has something else where a number should be".into())
}

/// A number, or the formula of one.
fn worked_out(v: &Json) -> Result<Number, String> {
    let Json::String(text) = v else { return number(v).map(Number::Is) };
    if let Ok(n) = number(v) {
        return Ok(Number::Is(n));
    }
    let f = Formula::read(text).map_err(|why| {
        let short: String = text.chars().take(60).collect();
        format!("has the formula \"{short}{}\", which {why}", if short.len() < text.len() { "..." } else { "" })
    })?;
    Ok(if f.asks()[0] { Number::Formula(Arc::new(f)) } else { Number::Is(f.of(&Facts::default())) })
}

fn three(v: &Json) -> Result<[Number; 3], String> {
    match v {
        Json::Array(a) if a.len() == 3 => Ok([worked_out(&a[0])?, worked_out(&a[1])?, worked_out(&a[2])?]),
        Json::Array(a) if a.len() == 1 => three(&a[0]),
        Json::Number(_) | Json::String(_) => worked_out(v).map(|n| [n.clone(), n.clone(), n]),
        _ => Err("needs three numbers".into()),
    }
}

fn vec3(v: &Json) -> Result<[f32; 3], String> {
    match v {
        Json::Array(a) if a.len() == 3 => Ok([number(&a[0])?, number(&a[1])?, number(&a[2])?]),
        Json::Number(_) | Json::String(_) => number(v).map(|n| [n; 3]),
        _ => Err("needs three numbers".into()),
    }
}

fn some<T>(v: Option<&Json>, read: impl Fn(&Json) -> Result<T, String>) -> Result<Option<T>, String> {
    v.filter(|v| !v.is_null()).map(read).transpose()
}

fn pair(v: &Json) -> Result<[f32; 2], String> {
    match v {
        Json::Array(a) if a.len() == 2 => Ok([number(&a[0])?, number(&a[1])?]),
        _ => Err("needs two numbers".into()),
    }
}

/// The faces of a box whose picture is laid out as a player's skin is, from `at` on.
pub(super) fn box_faces(at: [f32; 2], size: [f32; 3], mirror: bool) -> [(Face, [f32; 4]); 6] {
    // (Blockbench and the game count whole pixels only.)
    let [w, h, d] = size.map(|v| (v + 1e-4).floor());
    let [u, v] = at;
    let mut faces = [
        (Face::Up, [u + d, v, u + d + w, v + d]),
        (Face::Down, [u + d + w, v + d, u + d + 2.0 * w, v]),
        (Face::South, [u + d, v + d, u + d + w, v + d + h]),
        (Face::West, [u, v + d, u + d, v + d + h]),
        (Face::East, [u + d + w, v + d, u + 2.0 * d + w, v + d + h]),
        (Face::North, [u + 2.0 * d + w, v + d, u + 2.0 * d + 2.0 * w, v + d + h]),
    ];
    if mirror {
        (faces[3].1, faces[4].1) = (faces[4].1, faces[3].1);
        for (_, uv) in &mut faces {
            uv.swap(0, 2);
        }
    }
    faces
}

/// The faces by their names in the file, and what they are in the world.
const FACES: [(&str, Face); 6] =
    [("north", Face::South), ("south", Face::North), ("east", Face::West), ("west", Face::East), ("up", Face::Up), ("down", Face::Down)];

fn cube(v: &Json, bone_mirror: bool, bone_inflate: f32) -> Result<Cube, String> {
    let origin = some(v.get("origin"), vec3)?.unwrap_or([0.0; 3]);
    let size = some(v.get("size"), vec3)?.unwrap_or([0.0; 3]);
    let inflate = some(v.get("inflate"), number)?.unwrap_or(bone_inflate);
    let mirror = v.get("mirror").and_then(Json::as_bool).unwrap_or(bone_mirror);
    if size.iter().any(|s| *s < 0.0) {
        return Err("has a size below nothing".into());
    }
    if (0..3).any(|i| (origin[i] - inflate).abs() > REACH || (origin[i] + size[i] + inflate).abs() > REACH || size[i] + 2.0 * inflate < 0.0) {
        return Err(format!("reaches farther than {} blocks", REACH / 16.0));
    }
    let middle = [0, 1, 2].map(|i| origin[i] + size[i] / 2.0);
    let turn = some(v.get("rotation"), vec3)?.filter(|r| *r != [0.0; 3]);
    let turn = match turn {
        Some(r) => Some((r, some(v.get("pivot"), vec3)?.unwrap_or(middle))),
        None => None,
    };
    let mut faces = Vec::new();
    match v.get("uv") {
        Some(Json::Object(by_face)) => {
            for (name, face) in FACES {
                let Some(f) = by_face.get(name).filter(|f| !f.is_null()) else { continue };
                let [w, h, d] = size;
                let usual = match face {
                    Face::Up | Face::Down => [w, d],
                    Face::North | Face::South => [w, h],
                    Face::East | Face::West => [d, h],
                };
                let at = some(f.get("uv"), pair)?.unwrap_or([0.0; 2]);
                let by = some(f.get("uv_size"), pair)?.unwrap_or(usual);
                let turned = some(f.get("uv_rotation"), number)?.unwrap_or(0.0);
                let turned = match turned.rem_euclid(360.0) {
                    r if [0.0, 90.0, 180.0, 270.0].contains(&r) => r as u16,
                    _ => return Err("has a picture turned by something other than quarter turns".into()),
                };
                faces.push((face, [at[0], at[1], at[0] + by[0], at[1] + by[1]], turned));
            }
        }
        Some(at @ Json::Array(_)) => faces.extend(box_faces(pair(at)?, size, mirror).map(|(f, uv)| (f, uv, 0))),
        _ => return Err("has no \"uv\"".into()),
    }
    // A flat box has no more than two faces to see.
    let full = size.map(|s| s + 2.0 * inflate > 1e-4);
    faces.retain(|(f, ..)| match f {
        Face::Up | Face::Down => full[0] && full[2],
        Face::North | Face::South => full[0] && full[1],
        Face::East | Face::West => full[1] && full[2],
    });
    Ok(Cube { origin, size, inflate, turn, faces })
}

/// What a file for Bedrock's pack keeps of an object of the plugin's.
fn kept(v: &Json, keys: &[&str]) -> Json {
    let mut out = serde_json::Map::new();
    for k in keys {
        if let Some(x) = v.get(k).filter(|x| !x.is_null()) {
            out.insert((*k).into(), x.clone());
        }
    }
    Json::Object(out)
}

/// A point on a bone that has a name, for what movements give off there.
type Locator = (String, (u16, [f32; 3]));

/// The bones of a geometry file, the way the file has them, how large its picture is, and its locators.
fn geometry(text: &str) -> Result<(Vec<Bone>, Vec<Json>, [f32; 2], Vec<Locator>), String> {
    if text.len() > MAX_JSON {
        return Err(format!("its geometry is larger than {} KiB", MAX_JSON / 1024));
    }
    let v: Json = serde_json::from_str(text).map_err(|e| format!("its geometry is not JSON: {e}"))?;
    let g = v
        .get("minecraft:geometry")
        .and_then(|g| g.get(0))
        .ok_or("its geometry has no \"minecraft:geometry\": it must be what Blockbench exports for a Bedrock Entity (format 1.12.0 or newer)")?;
    let about = |k: &str| match g.get("description").and_then(|d| d.get(k)) {
        Some(n) => number(n).map_err(|why| format!("its geometry's {k} {why}")),
        None => Err(format!("its geometry has no {k}")),
    };
    let uv_size = [about("texture_width")?, about("texture_height")?];
    if uv_size.iter().any(|s| !(1.0..=8192.0).contains(s)) {
        return Err("its geometry's picture has a size that cannot be".into());
    }
    let list = g.get("bones").and_then(Json::as_array).ok_or("its geometry has no bones")?;
    if list.is_empty() || list.len() > MAX_BONES {
        return Err(format!("its geometry has {} bones: it must have 1 to {MAX_BONES}", list.len()));
    }
    let name_of = |b: &Json, k: &str| b.get(k).and_then(Json::as_str).filter(|n| !n.is_empty()).map(str::to_string);
    let mut names: Vec<String> = Vec::new();
    for b in list {
        let name = name_of(b, "name").ok_or("its geometry has a bone with no name")?;
        // The game does not tell large and small letters apart here.
        if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            return Err(format!("its geometry has two bones named \"{name}\""));
        }
        names.push(name);
    }
    let place = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
    let parent_of = |i: usize| match name_of(&list[i], "parent") {
        None => Ok(None),
        Some(p) => place(&p).map(Some).ok_or_else(|| format!("its bone \"{}\" has the parent \"{p}\", which is not there", names[i])),
    };
    // Parents before children, whatever order the file has.
    let mut order: Vec<usize> = Vec::new();
    while order.len() < list.len() {
        let before = order.len();
        for i in 0..list.len() {
            if !order.contains(&i) && parent_of(i)?.is_none_or(|p| order.contains(&p)) {
                order.push(i);
            }
        }
        if order.len() == before {
            return Err("its bones are each other's parents".into());
        }
    }
    let mut bones = Vec::new();
    let mut raw = Vec::new();
    let mut locators = Vec::new();
    let mut boxes = 0;
    for &i in &order {
        let b = &list[i];
        let bad = |why: String| format!("its bone \"{}\" {why}", names[i]);
        for other in ["poly_mesh", "texture_meshes"] {
            if b.get(other).is_some() {
                return Err(bad(format!("has a {other}: only boxes can be shown")));
            }
        }
        let mirror = b.get("mirror").and_then(Json::as_bool).unwrap_or(false);
        let inflate = some(b.get("inflate"), number).map_err(bad)?.unwrap_or(0.0);
        let pivot = some(b.get("pivot"), vec3).map_err(bad)?.unwrap_or([0.0; 3]);
        let turn = some(b.get("rotation"), vec3).map_err(bad)?.unwrap_or([0.0; 3]);
        if pivot.iter().any(|p| p.abs() > REACH) {
            return Err(bad(format!("turns round a point farther off than {} blocks", REACH / 16.0)));
        }
        let mut cubes = Vec::new();
        let none = Vec::new();
        let own = b.get("cubes").and_then(Json::as_array).unwrap_or(&none);
        for c in own {
            cubes.push(cube(c, mirror, inflate).map_err(|why| bad(format!("has a box that {why}")))?);
        }
        boxes += cubes.len();
        for (name, l) in b.get("locators").and_then(Json::as_object).into_iter().flatten() {
            if let Ok(at) = vec3(l.get("offset").unwrap_or(l)) {
                locators.push((name.clone(), (bones.len() as u16, at)));
            }
        }
        let mut file = kept(b, &["name", "parent", "pivot", "rotation", "mirror", "inflate"]);
        if parent_of(i)?.is_none() {
            file["parent"] = json!(ROOT);
        }
        if !own.is_empty() {
            file["cubes"] = own.iter().map(|c| kept(c, &["origin", "size", "pivot", "rotation", "inflate", "mirror", "uv"])).collect();
        }
        raw.push(file);
        let parent = parent_of(i)?.and_then(|p| order.iter().position(|o| *o == p)).map(|p| p as u16);
        let mut bone = Bone { name: names[i].clone(), parent, pivot, turn, cubes, grow: 1.0 };
        bone.grow = (bone.reach() / MODEL_REACH).max(1.0);
        bones.push(bone);
    }
    if boxes == 0 || boxes > MAX_BOXES {
        return Err(format!("its geometry has {boxes} boxes: it must have 1 to {MAX_BOXES}"));
    }
    // (What a file gives off at a bone comes from the point it turns round.)
    locators.extend((0..).zip(&bones).map(|(i, b)| (b.name.clone(), (i, b.pivot))));
    Ok((bones, raw, uv_size, locators))
}

/// The bone Flint puts under all others in Bedrock's geometry.
const ROOT: &str = "flint_root";

fn key(at: f32, v: &Json) -> Result<Key, String> {
    if let Json::Object(o) = v {
        let side = |k: &str| some(o.get(k), three);
        let (before, after) = (side("pre")?, side("post")?);
        let after = after.or_else(|| before.clone()).ok_or("has a moment with neither \"pre\" nor \"post\"")?;
        let smooth = o.get("lerp_mode").and_then(Json::as_str) == Some("catmullrom");
        return Ok(Key { at, before: before.unwrap_or_else(|| after.clone()), after, smooth });
    }
    let to = three(v)?;
    Ok(Key { at, before: to.clone(), after: to, smooth: false })
}

/// A moment of an animation, as its file has it.
pub(super) fn seconds(at: &str) -> Result<f32, String> {
    at.trim().parse().ok().filter(|t: &f32| t.is_finite() && *t >= 0.0).ok_or_else(|| format!("has the moment \"{at}\""))
}

fn channel(v: Option<&Json>) -> Result<Vec<Key>, String> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let mut keys = match v {
        Json::Object(o) if !o.contains_key("post") && !o.contains_key("pre") => {
            let mut keys = Vec::new();
            for (at, v) in o {
                keys.push(key(seconds(at)?, v)?);
            }
            keys
        }
        _ => vec![key(0.0, v)?],
    };
    keys.sort_by(|a, b| a.at.total_cmp(&b.at));
    Ok(keys)
}

/// The animations of a file for a body with `bones`.
pub(super) fn animations(text: &str, bones: &[&str]) -> Result<Vec<Animation>, String> {
    if text.len() > MAX_JSON {
        return Err(format!("its animations are larger than {} KiB", MAX_JSON / 1024));
    }
    let v: Json = serde_json::from_str(text).map_err(|e| format!("its animations are not JSON: {e}"))?;
    let list = v.get("animations").and_then(Json::as_object).ok_or("its animations have no \"animations\"")?;
    if list.len() > MAX_ANIMATIONS {
        return Err(format!("it has more than {MAX_ANIMATIONS} animations"));
    }
    let mut out: Vec<Animation> = Vec::new();
    for (full, a) in list {
        let name = full.rsplit('.').next().unwrap_or(full).to_string();
        let bad = |why: String| format!("its animation \"{name}\" {why}");
        if name.is_empty() || out.iter().any(|o| o.name == name) {
            return Err(format!("it has two animations named \"{name}\" (what counts is the part after the last dot)"));
        }
        let end = match a.get("loop") {
            Some(Json::Bool(true)) => End::Again,
            Some(Json::String(s)) if s == "hold_on_last_frame" => End::Stays,
            Some(Json::String(s)) if s == "true" => End::Again,
            _ => End::Over,
        };
        let mut moved = Vec::new();
        let (mut last, mut keys) = (0.0f32, 0);
        for (bone, c) in a.get("bones").and_then(Json::as_object).into_iter().flatten() {
            let i = bones.iter().position(|b| b.eq_ignore_ascii_case(bone)).ok_or_else(|| bad(format!("moves the bone \"{bone}\", which is not there")))?;
            let read = |k: &str| channel(c.get(k)).map_err(|why| bad(format!("{why} (the {k} of the bone \"{bone}\")")));
            let c = Channels { turn: read("rotation")?, place: read("position")?, size: read("scale")? };
            for k in c.each() {
                keys += k.len();
                last = last.max(k.last().map_or(0.0, |k| k.at));
            }
            moved.push((i as u16, c));
        }
        moved.sort_by_key(|m| m.0);
        let cues = cues::read(a).map_err(bad)?;
        last = last.max(cues.last().map_or(0.0, |c| c.at));
        let said = some(a.get("animation_length"), number).map_err(bad)?;
        let length = said.unwrap_or(last);
        if !(0.0..=MAX_LENGTH).contains(&length) || last > MAX_LENGTH {
            return Err(bad(format!("must take no more than {MAX_LENGTH} seconds")));
        }
        if keys > MAX_KEYS {
            return Err(bad(format!("has more than {MAX_KEYS} moments")));
        }
        let clock = match a.get("anim_time_update") {
            Some(Json::String(text)) => {
                let f = Formula::read(text).map_err(|why| bad(format!("has a time (anim_time_update) that {why}")))?;
                // (What it is when nothing is said.)
                Some(f).filter(|f| *f != Formula::read("query.anim_time + query.delta_time").expect("it is one"))
            }
            _ => None,
        };
        let all = moved.iter().flat_map(|(_, c)| c.each().flatten()).flat_map(|k| k.before.iter().chain(&k.after));
        let formulas = all.filter_map(|n| if let Number::Formula(f) = n { Some(&**f) } else { None });
        let asks: Vec<_> = formulas.chain(&clock).map(Formula::asks).collect();
        let endless = said.is_none() && last == 0.0 && !asks.is_empty();
        let end = if endless { End::Again } else { end };
        let asks = asks.iter().any(|a| a[1]) || cues.iter().any(Cue::asks);
        out.push(Animation { name, length, end, endless, clock, asks, bones: moved, cues });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Read a mob's shape. `rid` is the number of its Bedrock type.
pub fn read(id: &str, s: &MobShape, rid: i32) -> Result<Shape, String> {
    if s.texture.len() > MAX_TEXTURE_BYTES {
        return Err(format!("its picture is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
    }
    let picture = Image::decode_png(&s.texture).map_err(|_| "its picture is not a PNG file that can be read")?;
    if [picture.w, picture.h].iter().any(|s| !TEXTURE_SIDES.contains(s)) {
        let (least, most) = (TEXTURE_SIDES.start(), TEXTURE_SIDES.end());
        return Err(format!("its picture is {}x{}: each side must be {least} to {most}", picture.w, picture.h));
    }
    let translucent = (0..picture.h).any(|y| (0..picture.w).any(|x| (26..=229).contains(&picture.get(x, y)[3])));
    let (mut bones, raw, uv_size, locators) = geometry(&s.geometry)?;
    let mut animations = match &s.animations {
        Some(text) if !text.trim().is_empty() => animations(text, &bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>())?,
        _ => Vec::new(),
    };
    for a in &mut animations {
        for c in &mut a.cues {
            let Some(on) = &c.on else { continue };
            let there = locators.iter().find(|l| l.0.eq_ignore_ascii_case(on));
            c.spot = Some(
                there
                    .ok_or_else(|| {
                        format!("its animation \"{}\" gives something off at \"{on}\", and its geometry has no locator or bone of that name", a.name)
                    })?
                    .1,
            );
        }
    }
    // Whoever dies does not get up again.
    animations.iter_mut().filter(|a| a.name == DEATH).for_each(|a| a.end = End::Stays);
    let head = match &s.head {
        None => None,
        Some(name) => {
            Some(bones.iter().position(|b| b.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("its geometry has no bone \"{name}\" to be its head"))?
                as u16)
        }
    };
    let (ns, name) = split(id);
    let limbs: Vec<_> = (0..).zip(&bones).filter(|_| s.armour).filter_map(|(i, b)| Some((i, Limb::named(&b.name)?))).collect();
    for (i, _) in &limbs {
        let b = &mut bones[*i as usize];
        b.grow = ((b.reach() + worn::FARTHEST) / MODEL_REACH).max(1.0);
    }
    let hand = |name: &str, left: bool| bones.iter().position(|b| b.name.eq_ignore_ascii_case(name)).map(|i| (i as u16, left));
    Ok(Shape {
        hands: hand("rightItem", false).into_iter().chain(hand("leftItem", true)).collect(),
        id: id.into(),
        actor: format!("{ns}:mob_{name}"),
        rid,
        drawn: (0..).zip(&bones).filter(|(i, b)| b.is_seen() || limbs.iter().any(|l| l.0 == *i)).map(|(i, _)| i).collect(),
        limbs,
        turned_uv: bones.iter().flat_map(|b| &b.cubes).flat_map(|c| &c.faces).any(|f| f.2 != 0),
        bones,
        head,
        animations,
        // Written anew: the same picture for every reader.
        texture: picture.encode_png(),
        uv_size,
        translucent,
        raw,
        kept: Default::default(),
    })
}

// ---------- how it stands ----------

/// How a bone stands in a mob that looks south: where the point it turns round is
/// (sixteenths of a block from the mob's feet), its turn and its size along its own axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub size: [f32; 3],
}

/// How far the eyes of a sleeper are below the middle of its pillow, in blocks (`LivingEntityRenderer.render`).
pub const EYES_BELOW: f32 = 0.1;
/// How far Bedrock's sleepers are moved towards their feet, in sixteenths of a block of the file: about half of a
/// person, so that the box one clicks at is where they lie.
pub const MIDDLE: f32 = 13.0;

/// The way from the pillow of a bed that faces this way (vanilla's numbers: north 2, south 3, west 4, east 5)
/// to its foot, and the yaw that looks there.
pub fn away_from_pillow(facing: u8) -> Option<(f64, f64, f32)> {
    Some(match facing {
        2 => (0.0, 1.0, 0.0),
        3 => (0.0, -1.0, 180.0),
        4 => (1.0, 0.0, 270.0),
        5 => (-1.0, 0.0, 90.0),
        _ => return None,
    })
}

/// How far from the middle of its pillow Bedrock has a sleeper, whose eyes are `eyes` blocks above its feet when it
/// stands and which is so much larger than its file: its animation lays it down from there.
pub fn middle(eyes: f32, size: f32) -> f32 {
    eyes - EYES_BELOW - MIDDLE / 16.0 * size
}

/// Whoever stood like this lies on its back, its feet so many sixteenths of a block ahead of where they were.
pub fn lay_down(all: &mut [Placed], feet: f32) {
    let back = round(0, -90.0);
    for p in all {
        let at = turned(back, p.at);
        (p.at, p.turn) = ([at[0], at[1], at[2] + feet], qmul(back, p.turn));
    }
}

impl Placed {
    /// What the first bones are on.
    pub(super) const FEET: Placed = Placed { at: [0.0; 3], turn: [0.0, 0.0, 0.0, 1.0], size: [1.0; 3] };
}

/// What movements do to a bone: how far they turn it (degrees), where they put it and how large they make it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Move([f32; 3], [f32; 3], [f32; 3]);

/// Nothing.
pub(super) const NO_MOVE: Move = Move([0.0; 3], [0.0; 3], [1.0; 3]);

impl Move {
    /// The same of a head that also looks somewhere.
    pub(super) fn looking(mut self, look: [f32; 2]) -> Move {
        (self.0[0], self.0[1]) = (self.0[0] + look[0], self.0[1] + look[1]);
        self
    }
}

/// What a mob is doing: which animations it plays and for how many seconds, what their formulas
/// can ask for (with where its head looks), and how far a dying one has fallen over (degrees).
#[derive(Clone, Copy, Debug)]
pub struct Doing<'a> {
    pub plays: &'a [(u16, f32)],
    pub facts: Facts,
    pub fallen: f32,
}

pub fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]
}

/// A right-handed turn of `deg` degrees round axis 0 (x), 1 (y) or 2 (z).
fn round(axis: usize, deg: f32) -> [f32; 4] {
    let (sin, cos) = (deg.to_radians() / 2.0).sin_cos();
    let mut q = [0.0, 0.0, 0.0, cos];
    q[axis] = sin;
    q
}

pub fn turned(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let t = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
    [t[0], t[1], t[2]]
}

/// A turn of the file's in the world.
fn world_turn(deg: [f32; 3]) -> [f32; 4] {
    qmul(qmul(round(2, -deg[2]), round(1, -deg[1])), round(0, deg[0]))
}

fn world_point(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[1], -p[2]]
}

/// A channel at `facts.anim_time` of its animation; None when the animation leaves it alone.
fn sample(keys: &[Key], facts: &Facts) -> Option<[f32; 3]> {
    let t = facts.anim_time;
    let next = keys.partition_point(|k| k.at <= t);
    if next == 0 {
        return keys.first().map(|k| all_of(&k.before, facts));
    }
    let a = &keys[next - 1];
    let p1 = all_of(&a.after, facts);
    let Some(b) = keys.get(next) else { return Some(p1) };
    let p2 = all_of(&b.before, facts);
    let f = (t - a.at) / (b.at - a.at);
    if !a.smooth && !b.smooth {
        return Some([0, 1, 2].map(|i| p1[i] + (p2[i] - p1[i]) * f));
    }
    // As Blockbench draws it: the ends are their own neighbours.
    let p0 = if next >= 2 { all_of(&keys[next - 2].after, facts) } else { p1 };
    let p3 = keys.get(next + 1).map_or(p2, |k| all_of(&k.before, facts));
    Some([0, 1, 2].map(|i| {
        let (v0, v1) = ((p2[i] - p0[i]) * 0.5, (p3[i] - p1[i]) * 0.5);
        (2.0 * p1[i] - 2.0 * p2[i] + v0 + v1) * f * f * f + (-3.0 * p1[i] + 3.0 * p2[i] - 2.0 * v0 - v1) * f * f + v0 * f + p1[i]
    }))
}

impl Animation {
    /// The time in it `t` seconds after it began, or None when it is over.
    fn moment(&self, t: f32) -> Option<f32> {
        if self.endless {
            return Some(t);
        }
        match self.end {
            End::Over => (t <= self.length).then_some(t),
            End::Stays => Some(t.min(self.length)),
            End::Again if self.length > 0.0 => Some(t % self.length),
            End::Again => Some(0.0),
        }
    }

    /// Whether anything about it changes with time.
    pub fn moves(&self) -> bool {
        let formula = |k: &Key| k.before.iter().chain(&k.after).any(|n| matches!(n, Number::Formula(_)));
        self.bones.iter().any(|(_, c)| c.each().any(|k| k.len() > 1 || k.iter().any(formula)))
    }

    /// Whether it goes by more than how long it has played.
    pub(super) fn asks_more(&self) -> bool {
        let ages = |n: &Number| matches!(n, Number::Formula(f) if f.asks_age());
        self.asks || self.clock.is_some() || self.bones.iter().flat_map(|(_, c)| c.each()).flatten().any(|k| k.before.iter().chain(&k.after).any(ages))
    }

    /// What its time is a tick after it was `t`.
    pub fn next(&self, t: f32, facts: &Facts) -> f32 {
        self.clock.as_ref().map_or(t + STEP, |f| f.of(&Facts { anim_time: t, ..*facts }))
    }
}

impl Key {
    /// Both, of an animation that has no formulas.
    pub fn plain(&self) -> [[f32; 3]; 2] {
        [&self.before, &self.after].map(|v| all_of(v, &Facts::default()))
    }
}

impl Animation {
    /// The same without formulas: what they come to at each tick is written down.
    pub fn plain(mut self) -> Result<Animation, String> {
        if self.asks || self.clock.is_some() {
            return Err("asks for more than the time (query.anim_time), which nobody would answer".into());
        }
        if self.endless {
            return Err("is all formulas: say how long it takes (animation_length)".into());
        }
        let ticks = (self.length / STEP).ceil() as u32;
        for keys in self.bones.iter_mut().flat_map(|(_, c)| [&mut c.turn, &mut c.place, &mut c.size]) {
            if !keys.iter().flat_map(|k| k.before.iter().chain(&k.after)).any(|n| matches!(n, Number::Formula(_))) {
                continue;
            }
            let mut times: Vec<f32> = (0..=ticks).map(|t| (t as f32 * STEP).min(self.length)).chain(keys.iter().map(|k| k.at)).collect();
            times.sort_by(f32::total_cmp);
            times.dedup();
            let at = |t: f32| {
                let facts = Facts { anim_time: t, life_time: t, ..Default::default() };
                let own = keys.iter().find(|k| k.at == t).map(|k| [&k.before, &k.after].map(|v| all_of(v, &facts)));
                let [before, after] = own.unwrap_or([sample(keys, &facts).unwrap_or_default(); 2]).map(|v| v.map(Number::Is));
                Key { at: t, before, after, smooth: false }
            };
            *keys = times.into_iter().map(at).collect();
        }
        Ok(self)
    }
}

/// How every bone stands. What several animations say of a bone adds up, as it does on
/// Bedrock. (A bone larger one way than another makes the bones on it larger along their
/// own axes: exact as long as they are not turned.)
pub(super) fn stand<'a>(
    bones: &[Bone],
    head: Option<u16>,
    plays: impl Iterator<Item = (&'a Animation, f32)>,
    facts: &Facts,
    fallen: f32,
    out: &mut Vec<Placed>,
) {
    out.clear();
    let mut moves = [NO_MOVE; MAX_BONES];
    moved(plays, facts, &mut moves);
    if let Some(h) = head {
        moves[h as usize] = moves[h as usize].looking(facts.look);
    }
    // A dying one falls onto its side, round its feet.
    let feet = Placed { turn: round(2, -fallen), ..Placed::FEET };
    for (i, b) in bones.iter().enumerate() {
        let (on, from) = match b.parent {
            Some(p) => (out[p as usize], bones[p as usize].pivot),
            None => (feet, [0.0; 3]),
        };
        out.push(put(b, from, &on, &moves[i]));
    }
}

/// What all of these do to the bones together.
pub(super) fn moved<'a>(plays: impl Iterator<Item = (&'a Animation, f32)>, facts: &Facts, moves: &mut [Move; MAX_BONES]) {
    for (a, t) in plays {
        let Some(anim_time) = a.moment(t) else { continue };
        let facts = Facts { anim_time, ..*facts };
        for (bone, c) in &a.bones {
            let m = &mut moves[*bone as usize];
            if let Some(v) = sample(&c.turn, &facts) {
                m.0 = [0, 1, 2].map(|i| m.0[i] + v[i]);
            }
            if let Some(v) = sample(&c.place, &facts) {
                m.1 = [0, 1, 2].map(|i| m.1[i] + v[i]);
            }
            if let Some(v) = sample(&c.size, &facts) {
                m.2 = [0, 1, 2].map(|i| m.2[i] * v[i]);
            }
        }
    }
}

/// How a bone stands on one that stands like `on` and turns round `from`.
fn put(b: &Bone, from: [f32; 3], on: &Placed, &Move(turn, place, size): &Move) -> Placed {
    let away = world_point([0, 1, 2].map(|i| b.pivot[i] - from[i] + place[i]));
    let away = turned(on.turn, [0, 1, 2].map(|i| away[i] * on.size[i]));
    Placed {
        at: [0, 1, 2].map(|i| on.at[i] + away[i]),
        turn: qmul(on.turn, world_turn([0, 1, 2].map(|i| b.turn[i] + turn[i]))),
        size: [0, 1, 2].map(|i| on.size[i] * size[i]),
    }
}

/// How the display of what is held stands, whose bone stands like this. Bedrock's bodies have the bone at
/// (-6, 15, 1), and Java's game holds things at (-6, 12, -2) of the same body, turned by a quarter so that
/// they point ahead (`ItemInHandLayer`).
fn in_hand(bone: &Placed) -> Placed {
    let there = turned(bone.turn, [0.0, -3.0 * bone.size[1], 3.0 * bone.size[2]]);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    Placed { at: [0, 1, 2].map(|i| bone.at[i] + there[i]), turn: qmul(bone.turn, [half, 0.0, 0.0, half]), size: bone.size }
}

/// Where a point of a bone is once they all stand like this, in sixteenths of a block from the feet of one who
/// looks south.
pub(super) fn point(bones: &[Bone], stand: &[Placed], (bone, at): (u16, [f32; 3])) -> [f32; 3] {
    let (on, pivot) = (&stand[bone as usize], bones[bone as usize].pivot);
    let away = world_point([0, 1, 2].map(|i| at[i] - pivot[i]));
    let away = turned(on.turn, [0, 1, 2].map(|i| away[i] * on.size[i]));
    [0, 1, 2].map(|i| on.at[i] + away[i])
}

impl Shape {
    pub fn animation(&self, name: &str) -> Option<u16> {
        self.animations.binary_search_by(|a| a.name.as_str().cmp(name)).ok().map(|i| i as u16)
    }

    /// How every bone stands.
    pub fn stand(&self, doing: &Doing, out: &mut Vec<Placed>) {
        let plays = doing.plays.iter().filter_map(|&(a, t)| Some((self.animations.get(a as usize)?, t)));
        stand(&self.bones, self.head, plays, &doing.facts, doing.fallen, out);
    }

    /// Where a point of its body is once its bones stand like this (`point`).
    pub fn point(&self, stand: &[Placed], spot: (u16, [f32; 3])) -> [f32; 3] {
        point(&self.bones, stand, spot)
    }

    /// What is wrong with what its movements give off (`Cue::wrong`).
    pub fn wrong_cues(&self, theirs: impl Fn(&str, bool) -> bool) -> Vec<String> {
        self.animations.iter().flat_map(|a| a.wrong_cues(split(&self.id).0, &theirs)).collect()
    }

    /// How many entities Java clients have for it: one for each bone with boxes, then one for each hand.
    pub fn parts(&self) -> usize {
        self.drawn.len() + self.hands.len()
    }

    /// The bone of the `k`th of them.
    pub fn bone_of(&self, k: usize) -> u16 {
        self.drawn.get(k).copied().unwrap_or_else(|| self.hands[k - self.drawn.len()].0)
    }

    /// How that one stands whose bone stands like this.
    pub fn display(&self, k: usize, bone: &Placed) -> Placed {
        match self.drawn.get(k) {
            Some(&b) => Placed { size: bone.size.map(|v| v * self.grow(b)), ..*bone },
            None => in_hand(bone),
        }
    }

    /// How a bone stands on the one it is on.
    pub(super) fn put(&self, bone: u16, on: &Placed, m: &Move) -> Placed {
        let b = &self.bones[bone as usize];
        put(b, b.parent.map_or([0.0; 3], |p| self.bones[p as usize].pivot), on, m)
    }

    /// The farthest a box of a bone is from the point it turns round, along any axis.
    pub fn reach(&self, bone: u16) -> f32 {
        self.bones[bone as usize].reach()
    }

    /// The limb that a bone is, if armour is drawn on it.
    pub fn limb(&self, bone: u16) -> Option<Limb> {
        self.limbs.iter().find(|l| l.0 == bone).map(|l| l.1)
    }

    /// How much larger than its item model a bone is shown on Java.
    pub fn grow(&self, bone: u16) -> f32 {
        self.bones[bone as usize].grow
    }

    /// The `item_model` of a bone's display (`gems:mob/ruby_beetle/3`).
    pub fn java_item_model(&self, bone: u16) -> String {
        let (ns, name) = split(&self.id);
        format!("{ns}:mob/{name}/{bone}")
    }
}

impl Bone {
    /// One without boxes.
    pub(super) fn bare(name: &str, parent: Option<u16>, pivot: [f32; 3]) -> Bone {
        Bone { name: name.into(), parent, pivot, turn: [0.0; 3], cubes: Vec::new(), grow: 1.0 }
    }

    /// Whether it has boxes that show something.
    fn is_seen(&self) -> bool {
        self.cubes.iter().any(|c| !c.faces.is_empty())
    }

    /// The farthest a box of it is from the point it turns round, along any axis.
    fn reach(&self) -> f32 {
        let mut far = 0.0f32;
        for c in &self.cubes {
            for i in 0..3 {
                far = far.max((c.origin[i] - c.inflate - self.pivot[i]).abs()).max((c.origin[i] + c.size[i] + c.inflate - self.pivot[i]).abs());
            }
        }
        far
    }
}

// ---------- Java ----------

fn to_bytes(v: &Json) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_default()
}

/// Boxes of a bone as a Java model's `elements`, the point it turns round in the middle. `uv_size`: how
/// large the picture, `texture`, is to them.
pub fn elements(cubes: &[Cube], b: &Bone, uv_size: [f32; 2], texture: &str, tint: Option<u8>) -> Vec<Json> {
    let point = |p: [f32; 3]| {
        let p = world_point([0, 1, 2].map(|i| p[i] - b.pivot[i]));
        p.map(|v| v / b.grow + 8.0)
    };
    let one = |c: &Cube| {
        let (low, high) = ([0, 1, 2].map(|i| c.origin[i] - c.inflate), [0, 1, 2].map(|i| c.origin[i] + c.size[i] + c.inflate));
        let (p, q) = (point(low), point(high));
        let mut faces = serde_json::Map::new();
        for (face, uv, turned) in &c.faces {
            let uv = [0, 1, 2, 3].map(|i| (uv[i] * 16.0 / uv_size[i % 2]).clamp(0.0, 16.0));
            let mut f = json!({ "texture": texture, "uv": uv });
            if let Some(tint) = tint {
                f["tintindex"] = json!(tint);
            }
            if *turned != 0 {
                f["rotation"] = json!(turned);
            }
            faces.insert(face.java().into(), f);
        }
        let mut out = json!({ "from": [p[0], p[1], q[2]], "to": [q[0], q[1], p[2]], "faces": faces });
        if let Some((r, round)) = c.turn {
            out["rotation"] = json!({ "origin": point(round), "x": r[0], "y": -r[1], "z": -r[2] });
        }
        out
    };
    cubes.iter().filter(|c| !c.faces.is_empty()).map(one).collect()
}

impl Shape {
    /// Its part of the Java pack: its picture, and an item model for each bone with boxes. `looks`: the
    /// armour there is.
    pub fn java_files(&self, looks: &worn::Looks, out: &mut impl JavaFiles) {
        let (ns, name) = split(&self.id);
        // Under textures/item, whose atlas keeps pictures as they are, as mobs' own are kept.
        let picture = format!("{ns}:item/mob/{name}");
        out.file(&format!("assets/{ns}/textures/item/mob/{name}.png"), &self.texture);
        for &k in &self.drawn {
            let at = self.java_item_model(k);
            // Dyed red while it is hurt.
            let tints = json!([{ "type": "minecraft:custom_model_data", "index": 0, "default": 0xffffff }]);
            let bone = &self.bones[k as usize];
            let mut shown = json!({ "type": "minecraft:model", "model": at, "tints": tints });
            if let Some(limb) = self.limb(k) {
                let (mut all, models) = looks.java_models(&at, limb, bone);
                if bone.is_seen() {
                    all.insert(0, shown);
                }
                shown = json!({ "type": "minecraft:composite", "models": all });
                for (id, model) in models {
                    let (ns, path) = split(&id);
                    out.file(&format!("assets/{ns}/models/{path}.json"), &to_bytes(&model));
                }
            }
            out.file(&format!("assets/{ns}/items/mob/{name}/{k}.json"), &to_bytes(&json!({ "model": shown })));
            let elements = elements(&bone.cubes, bone, self.uv_size, "#0", Some(0));
            out.file(
                &format!("assets/{ns}/models/mob/{name}/{k}.json"),
                &to_bytes(&json!({ "textures": { "0": picture, "particle": picture }, "elements": elements })),
            );
        }
    }
}

// ---------- Bedrock ----------

/// The entity properties of a mob with a shape, sorted by name as Mojang's server sends
/// them: which movement the server has it play (0 none, else see `playing`), and whether it
/// walks.
const PLAYS: &str = "flint:plays";
const WALKS: &str = "flint:walks";
const MOST_PLAYS: i32 = 2 * MAX_ANIMATIONS as i32;

/// The number of an animation as a property: two for each, taken in turn, so that one that
/// is played again starts again.
pub fn playing(animation: u16, odd: bool) -> i32 {
    1 + 2 * animation as i32 + odd as i32
}

/// The body of SyncActorProperty for one shape: its properties' definitions.
pub fn property_definitions(s: &Shape) -> crate::nbt::Compound {
    use crate::nbt::{Compound, Tag};
    let number = |name: &str, most: i32| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("type", Tag::Int(0));
        c.insert("min", Tag::Int(0));
        c.insert("max", Tag::Int(most));
        Tag::Compound(c)
    };
    let mut c = Compound::new();
    c.insert("properties", Tag::List(10, vec![number(PLAYS, MOST_PLAYS), number(WALKS, 1)]));
    c.insert("type", Tag::String(s.actor.clone()));
    c
}

/// The properties as AddActor and SetActorData carry them.
pub fn write_properties(b: &mut Vec<u8>, plays: i32, walks: bool) {
    use crate::net::buf::Put;
    b.uvar(2);
    b.uvar(0);
    b.zz32(plays);
    b.uvar(1);
    b.zz32(walks as i32);
    b.uvar(0);
}

/// One channel as Bedrock's file has it, the moments in order.
fn write_channel(out: &mut String, name: &str, keys: &[Key], first: &mut bool) {
    if keys.is_empty() {
        return;
    }
    let one = |n: &Number| match n {
        Number::Is(n) => json!(n),
        Number::Formula(f) => json!(f.to_string()),
    };
    let list = |v: &[Number; 3]| Json::Array(v.iter().map(one).collect()).to_string();
    let _ = write!(out, "{}\"{name}\":{{", if std::mem::take(first) { "" } else { "," });
    for (i, k) in keys.iter().enumerate() {
        let comma = if i == 0 { "" } else { "," };
        let _ = write!(out, "{comma}\"{:?}\":", k.at);
        let _ = match (k.smooth, k.before == k.after) {
            (false, true) => write!(out, "{}", list(&k.after)),
            (false, false) => write!(out, "{{\"pre\":{},\"post\":{}}}", list(&k.before), list(&k.after)),
            (true, true) => write!(out, "{{\"post\":{},\"lerp_mode\":\"catmullrom\"}}", list(&k.after)),
            (true, false) => write!(out, "{{\"pre\":{},\"post\":{},\"lerp_mode\":\"catmullrom\"}}", list(&k.before), list(&k.after)),
        };
    }
    out.push('}');
}

impl Shape {
    /// What the property says of one that sleeps: the number after those of its animations. (One with as many of
    /// them as there may be has none left, and stands on its bed. The property itself stays as games that are
    /// connected know it: they go on with it over a live update.)
    pub fn sleeps(&self) -> Option<i32> {
        Some(playing(self.animations.len() as u16, false)).filter(|n| *n <= MOST_PLAYS)
    }

    /// The name its files and their parts go by.
    fn file_name(&self) -> String {
        let (ns, name) = split(&self.id);
        format!("mob_{ns}_{name}")
    }

    /// The animations' file. (Written by hand: the moments must stay in order.)
    fn bedrock_animations(&self) -> Vec<u8> {
        let file = self.file_name();
        let mut out = String::from("{\"format_version\":\"1.8.0\",\"animations\":{");
        // The client turns a mob that dies onto its side; one with a death of its own is
        // turned back as fast (the way creators do it: bedrock-wiki, "Custom Death Animations").
        let upright = "Math.min(Math.sqrt(Math.max(0, q.anim_time * 20 - 0.5) / 20 * 1.6), 1) * -90";
        let _ = write!(
            out,
            "\"animation.flint.{file}.upright\":{{\"loop\":\"hold_on_last_frame\",\"animation_length\":1.5,\"bones\":{{\"{ROOT}\":{{\"rotation\":[0,0,\"{upright}\"]}}}}}}"
        );
        let _ = write!(
            out,
            ",\"animation.flint.{file}.lies\":{{\"loop\":true,\"bones\":{{\"{ROOT}\":{{\"rotation\":[-90,0,0],\"position\":[0,0,-{MIDDLE:?}]}}}}}}"
        );
        if let Some(h) = self.head {
            let bone = json!(self.bones[h as usize].name);
            let _ = write!(
                out,
                ",\"animation.flint.{file}.look\":{{\"loop\":true,\"bones\":{{{bone}:{{\"rotation\":[\"q.target_x_rotation\",\"q.target_y_rotation\",0]}}}}}}"
            );
        }
        for (i, a) in self.animations.iter().enumerate() {
            let end = match a.end {
                End::Over => "false",
                End::Stays => "\"hold_on_last_frame\"",
                End::Again => "true",
            };
            let _ = write!(out, ",\"animation.flint.{file}.{i}\":{{\"loop\":{end},");
            if !a.endless {
                let _ = write!(out, "\"animation_length\":{:?},", a.length.max(0.05));
            }
            if let Some(clock) = &a.clock {
                let _ = write!(out, "\"anim_time_update\":\"{clock}\",");
            }
            out.push_str("\"bones\":{");
            for (n, (bone, c)) in a.bones.iter().enumerate() {
                let _ = write!(out, "{}{}:{{", if n == 0 { "" } else { "," }, json!(self.bones[*bone as usize].name));
                let mut first = true;
                write_channel(&mut out, "position", &c.place, &mut first);
                write_channel(&mut out, "rotation", &c.turn, &mut first);
                write_channel(&mut out, "scale", &c.size, &mut first);
                out.push('}');
            }
            out.push_str("}}");
        }
        out.push_str("}}");
        out.into_bytes()
    }

    /// Its part of the Bedrock pack.
    pub fn bedrock_files(&self, files: &mut Vec<(String, Vec<u8>)>) {
        let file = self.file_name();
        let geometry = format!("geometry.flint.{file}");
        let (mut wide, mut low, mut high) = (0.0f32, 0.0f32, 0.0f32);
        for c in self.bones.iter().flat_map(|b| &b.cubes) {
            for i in [0, 2] {
                wide = wide.max((c.origin[i] - c.inflate).abs()).max((c.origin[i] + c.size[i] + c.inflate).abs());
            }
            low = low.min(c.origin[1]);
            high = high.max(c.origin[1] + c.size[1]);
        }
        // Room to move in: the client leaves out what it thinks is out of sight.
        let (width, height) = ((wide / 4.0).ceil() + 2.0, ((high - low) / 8.0).ceil() + 2.0);
        let mut bones = vec![json!({ "name": ROOT, "pivot": [0, 0, 0] })];
        bones.extend(self.raw.iter().cloned());
        let geo = json!({
            "format_version": if self.turned_uv { "1.21.0" } else { "1.12.0" },
            "minecraft:geometry": [{
                "description": {
                    "identifier": geometry,
                    "texture_width": self.uv_size[0],
                    "texture_height": self.uv_size[1],
                    "visible_bounds_width": width,
                    "visible_bounds_height": height,
                    "visible_bounds_offset": [0, (low + high) / 32.0, 0],
                },
                "bones": bones,
            }],
        });
        let name = |a: &str| format!("animation.flint.{file}.{a}");
        let mut animations = serde_json::Map::new();
        let mut always = Vec::new();
        if self.head.is_some() {
            animations.insert("look".into(), json!(name("look")));
            always.push("look");
        }
        for i in 0..self.animations.len() {
            animations.insert(format!("a{i}"), json!(name(&i.to_string())));
        }
        animations.insert("upright".into(), json!(name("upright")));
        // Standing or walking.
        let mut controllers = serde_json::Map::new();
        let (idle, walk) = (self.animation(IDLE), self.animation(WALK));
        let playing_now = |a: Option<u16>| a.map(|a| vec![format!("a{a}")]).unwrap_or_default();
        if idle.is_some() || walk.is_some() {
            controllers.insert(
                format!("controller.animation.flint.{file}.go"),
                json!({
                    "initial_state": "stands",
                    "states": {
                        "stands": { "animations": playing_now(idle), "transitions": [{ "walks": format!("q.property('{WALKS}') == 1") }], "blend_transition": 0.15 },
                        "walks": { "animations": playing_now(walk), "transitions": [{ "stands": format!("q.property('{WALKS}') == 0") }], "blend_transition": 0.15 },
                    }
                }),
            );
            animations.insert("go".into(), json!(format!("controller.animation.flint.{file}.go")));
            always.push("go");
        }
        // What the server has it play, and how it sleeps.
        {
            let mut states = serde_json::Map::new();
            let mut ways = Vec::new();
            if let Some(n) = self.sleeps() {
                ways.push(json!({ "lies": format!("q.property('{PLAYS}') == {n}") }));
                states.insert(
                    "lies".into(),
                    json!({ "animations": ["lies"], "transitions": [{ "none": format!("q.property('{PLAYS}') != {n}") }], "blend_transition": 0.1 }),
                );
                animations.insert("lies".into(), json!(name("lies")));
            }
            for i in 0..self.animations.len() as u16 {
                for odd in [false, true] {
                    let n = playing(i, odd);
                    let state = format!("p{n}");
                    ways.push(json!({ state.clone(): format!("q.property('{PLAYS}') == {n}") }));
                    let mut plays = vec![format!("a{i}")];
                    if self.animations[i as usize].name == DEATH {
                        plays.push("upright".into());
                    }
                    states.insert(
                        state,
                        json!({ "animations": plays, "transitions": [{ "none": format!("q.property('{PLAYS}') != {n}") }], "blend_transition": 0.1 }),
                    );
                }
            }
            states.insert("none".into(), json!({ "transitions": ways }));
            controllers.insert(format!("controller.animation.flint.{file}.plays"), json!({ "initial_state": "none", "states": states }));
            animations.insert("plays".into(), json!(format!("controller.animation.flint.{file}.plays")));
            always.push("plays");
        }
        let entity = json!({
            "format_version": "1.10.0",
            "minecraft:client_entity": {
                "description": {
                    "identifier": self.actor,
                    "materials": { "default": if self.translucent { "entity_alphablend" } else { "entity_alphatest" } },
                    "textures": { "default": format!("textures/entity/flint/{file}") },
                    "geometry": { "default": geometry },
                    "animations": animations,
                    "scripts": { "animate": always },
                    "render_controllers": ["controller.render.default"],
                    // (What it holds is drawn in the bones `rightItem` and `leftItem`, and its armour on
                    // the bones that are named as a person's.)
                    "enable_attachables": !self.hands.is_empty() || !self.limbs.is_empty(),
                }
            }
        });
        files.push((format!("textures/entity/flint/{file}.png"), self.texture.clone()));
        files.push((format!("models/entity/flint_{file}.geo.json"), to_bytes(&geo)));
        files.push((format!("entity/flint_{file}.entity.json"), to_bytes(&entity)));
        files.push((format!("animations/flint_{file}.animation.json"), self.bedrock_animations()));
        if !controllers.is_empty() {
            let all = json!({ "format_version": "1.10.0", "animation_controllers": controllers });
            files.push((format!("animation_controllers/flint_{file}.animation_controllers.json"), to_bytes(&all)));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::content::tests::png;
    use super::*;
    use std::collections::BTreeMap;

    const BEETLE: &str = include_str!("../../plugin-sdk/examples/gems/assets/ruby_beetle.geo.json");
    const MOVES: &str = include_str!("../../plugin-sdk/examples/gems/assets/ruby_beetle.animation.json");
    const PICTURE: &[u8] = include_bytes!("../../plugin-sdk/examples/gems/assets/ruby_beetle.png");

    /// The beetle of the example plugin.
    pub fn beetle() -> MobShape {
        MobShape { geometry: BEETLE.into(), texture: PICTURE.to_vec(), animations: Some(MOVES.into()), head: Some("head".into()), armour: false }
    }

    /// A thing of one leg that swings as it walks, an arm that goes up when it burns, and two hands.
    pub fn strider() -> MobShape {
        let bones = json!([
            { "name": "body", "pivot": [0, 12, 0], "cubes": [{ "origin": [-4, 12, -2], "size": [8, 12, 4], "uv": [0, 0] }] },
            { "name": "leg", "parent": "body", "pivot": [0, 12, 0], "cubes": [{ "origin": [-2, 0, -2], "size": [4, 12, 4], "uv": [0, 16] }] },
            { "name": "rightArm", "parent": "body", "pivot": [-5, 22, 0], "cubes": [{ "origin": [-8, 12, -2], "size": [4, 12, 4], "uv": [0, 32] }] },
            { "name": "rightItem", "parent": "rightArm", "pivot": [-6, 15, 1] },
            { "name": "leftItem", "parent": "body", "pivot": [6, 15, 1] },
        ]);
        let swing = "math.cos(query.modified_distance_moved * 38.17) * 80 * query.modified_move_speed";
        let moves = json!({
            "a.walk": { "loop": true, "bones": { "leg": { "rotation": [swing, 0, 0] }, "rightArm": { "rotation": [format!("-({swing})"), 0, 0] } } },
            "a.idle": { "loop": true, "bones": { "rightArm": { "rotation": ["query.is_on_fire ? -90 : 0", 0, 0] } } },
        });
        shape_of(bones, Some(moves))
    }

    /// Somebody of a person's limbs who wears armour. The left arm has no box.
    pub fn knight() -> MobShape {
        let bones = json!([
            { "name": "body", "pivot": [0, 24, 0], "cubes": [{ "origin": [-4, 12, -2], "size": [8, 12, 4], "uv": [0, 0] }] },
            { "name": "head", "parent": "body", "pivot": [0, 24, 0], "cubes": [{ "origin": [-4, 24, -4], "size": [8, 8, 8], "uv": [0, 16] }] },
            { "name": "rightArm", "parent": "body", "pivot": [-5, 22, 0], "cubes": [{ "origin": [-8, 12, -2], "size": [4, 12, 4], "uv": [0, 32] }] },
            { "name": "leftArm", "parent": "body", "pivot": [5, 22, 0] },
            { "name": "rightleg", "pivot": [-2, 12, 0], "cubes": [{ "origin": [-4, 0, -2], "size": [4, 12, 4], "uv": [0, 32] }] },
            { "name": "tail", "parent": "body", "pivot": [0, 12, 2], "cubes": [{ "origin": [-1, 11, 2], "size": [2, 2, 6], "uv": [0, 48] }] },
        ]);
        MobShape { armour: true, ..shape_of(bones, None) }
    }

    /// A shape of bones given as JSON, with animations.
    pub fn made(bones: Json, animations: Option<Json>) -> Result<Shape, String> {
        read("zoo:crab", &shape_of(bones, animations), 5000)
    }

    fn shape_of(bones: Json, animations: Option<Json>) -> MobShape {
        let geometry = json!({ "format_version": "1.12.0", "minecraft:geometry": [{
            "description": { "identifier": "geometry.x", "texture_width": 64, "texture_height": 64 }, "bones": bones,
        }] });
        let animations = animations.map(|a| json!({ "format_version": "1.8.0", "animations": a }).to_string());
        MobShape { geometry: geometry.to_string(), texture: png(64, [200, 90, 40, 255]), animations, head: None, armour: false }
    }

    fn arm() -> Json {
        json!([
            { "name": "arm", "parent": "body", "pivot": [4, 10, 0], "cubes": [{ "origin": [4, 9, -1], "size": [6, 2, 2], "uv": [0, 0] }] },
            { "name": "body", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 4, -4], "size": [8, 8, 8], "uv": [0, 16] }] },
            { "name": "empty", "pivot": [0, 0, 0] },
        ])
    }

    /// How far something turned like this looks up (its angle).
    pub fn ahead(turn: [f32; 4]) -> f32 {
        turned(turn, [0.0, 0.0, 1.0])[1].clamp(-1.0, 1.0).asin()
    }

    fn stood(s: &Shape, plays: &[(u16, f32)], look: [f32; 2]) -> Vec<Placed> {
        let mut out = Vec::new();
        s.stand(&Doing { plays, facts: Facts { look, ..Default::default() }, fallen: 0.0 }, &mut out);
        out
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3)
    }

    #[test]
    fn a_blockbench_shape_is_read() {
        let s = read("gems:ruby_beetle", &beetle(), 5000).unwrap();
        assert_eq!((s.actor.as_str(), s.bones.len(), s.drawn.len(), s.parts()), ("gems:mob_ruby_beetle", 14, 13, 14));
        assert_eq!(s.hands, [(13, false)]);
        assert_eq!(s.head.map(|h| s.bones[h as usize].name.as_str()), Some("head"));
        let names: Vec<&str> = s.animations.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["attack", "death", "flutter", "hurt", "idle", "walk"]);
        let end = |n: &str| s.animations[s.animation(n).unwrap() as usize].end;
        // Whoever dies stays down, whatever the file says.
        assert_eq!([end("walk"), end("attack"), end("death")], [End::Again, End::Over, End::Stays]);
        assert!(!s.translucent && !s.turned_uv);

        // Parents come first whatever the file's order; a bone without boxes is not drawn.
        let s = made(arm(), None).unwrap();
        assert_eq!(s.bones.iter().map(|b| (b.name.as_str(), b.parent)).collect::<Vec<_>>(), [("body", None), ("empty", None), ("arm", Some(0))]);
        assert_eq!((s.drawn, s.hands), (vec![0, 2], Vec::new()));
    }

    #[test]
    fn what_cannot_be_shown_is_told() {
        let why = |bones: Json, animations: Option<Json>| made(bones, animations).unwrap_err();
        let bone = |extra: Json| {
            let mut b = json!({ "name": "a", "pivot": [0, 0, 0], "cubes": [{ "origin": [0, 0, 0], "size": [1, 1, 1], "uv": [0, 0] }] });
            b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            json!([b])
        };
        assert!(why(json!([]), None).contains("0 bones"));
        assert!(why(bone(json!({ "parent": "b" })), None).contains("the parent \"b\""));
        assert!(why(bone(json!({ "parent": "a" })), None).contains("each other's parents"));
        assert!(why(bone(json!({ "poly_mesh": {} })), None).contains("only boxes"));
        assert!(why(bone(json!({ "cubes": [{ "origin": [0, 0, 900], "size": [1, 1, 1], "uv": [0, 0] }] })), None).contains("farther than 32 blocks"));
        assert!(why(bone(json!({ "cubes": [{ "origin": [0, 0, 0], "size": [1, 1, 1] }] })), None).contains("no \"uv\""));
        let formula = json!({ "animation.a.walk": { "bones": { "a": { "rotation": ["math.sin(variable.x)", 0, 0] } } } });
        assert!(why(arm(), Some(json!({ "x.walk": { "bones": { "leg": {} } } }))).contains("the bone \"leg\""));
        let told = why(bone(json!({})), Some(formula));
        assert!(told.contains("animation \"walk\" has the formula \"math.sin(variable.x)\", which has \"variable.x\": there are no variables"), "{told}");
        let twice = json!({ "a.walk": {}, "b.walk": {} });
        assert!(why(arm(), Some(twice)).contains("two animations named \"walk\""));

        let wrong = |s: MobShape| read("zoo:crab", &s, 0).unwrap_err();
        assert!(wrong(MobShape { head: Some("tail".into()), ..beetle() }).contains("no bone \"tail\""));
        assert!(wrong(MobShape { texture: png(8, [1, 2, 3, 255]), ..beetle() }).contains("8x8"));
        assert!(wrong(MobShape { geometry: "{}".into(), ..beetle() }).contains("Blockbench"));
    }

    /// Where bones are and point in the world, for a mob that looks south: its left is east.
    #[test]
    fn bones_stand_as_the_file_says() {
        let bones = json!([
            { "name": "body", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 4, -4], "size": [8, 8, 8], "uv": [0, 16] }] },
            { "name": "arm", "parent": "body", "pivot": [4, 10, -2], "cubes": [{ "origin": [4, 9, -3], "size": [6, 2, 2], "uv": [0, 0] }] },
        ]);
        let moves = json!({
            "a.down": { "loop": true, "animation_length": 1.0, "bones": { "arm": { "rotation": [0, 0, 90] } } },
            "a.lift": { "animation_length": 1.0, "bones": { "body": { "position": { "0.0": [0, 0, 0], "1.0": [1, 8, 4] }, "scale": { "0.0": 1, "1.0": [2, 2, 2] } } } },
            "a.turn": { "animation_length": 1.0, "bones": { "body": { "rotation": { "0.0": [0, 0, 0], "0.5": { "pre": [0, 90, 0], "post": [0, 0, 0] } } } } },
        });
        let s = made(bones, Some(moves)).unwrap();
        let play = |n: &str, t: f32| stood(&s, &[(s.animation(n).unwrap(), t)], [0.0; 2]);
        let rest = stood(&s, &[], [0.0; 2]);
        assert!(near(rest[0].at, [0.0, 4.0, 0.0]) && near(rest[1].at, [4.0, 10.0, 2.0]));
        // The left arm points to the left, and down when it is turned so.
        assert!(near(turned(rest[1].turn, [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]));
        assert!(near(turned(play("down", 0.3)[1].turn, [1.0, 0.0, 0.0]), [0.0, -1.0, 0.0]));
        // Half way up; the arm goes with the body, and is as much larger.
        let up = play("lift", 0.5);
        assert!(near(up[0].at, [0.5, 8.0, -2.0]) && near(up[0].size, [1.5; 3]));
        assert!(near(up[1].at, [0.5 + 4.0 * 1.5, 8.0 + 6.0 * 1.5, -2.0 + 2.0 * 1.5]) && near(up[1].size, [1.5; 3]));
        // Over: as it stood. A moment with two values is come to with the first and left with
        // the second.
        assert!(near(play("lift", 1.1)[0].at, rest[0].at));
        assert!(near(turned(play("turn", 0.4999)[0].turn, [0.0, 0.0, 1.0]), [-1.0, 0.0, 0.0]));
        assert!(near(turned(play("turn", 0.5)[0].turn, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
        // Two at once add up.
        let both = stood(&s, &[(s.animation("down").unwrap(), 0.0), (s.animation("lift").unwrap(), 1.0)], [0.0; 2]);
        assert!(near(both[0].at, [1.0, 12.0, -4.0]) && near(turned(both[1].turn, [1.0, 0.0, 0.0]), [0.0, -1.0, 0.0]));
    }

    /// The head looks where the mob does: up is a pitch below nothing, and a head yaw above
    /// the body's is to its right.
    #[test]
    fn the_head_looks_and_the_dead_fall_over() {
        let s = read("gems:ruby_beetle", &beetle(), 0).unwrap();
        let ahead = |look: [f32; 2]| turned(stood(&s, &[], look)[s.head.unwrap() as usize].turn, [0.0, 0.0, 1.0]);
        assert!(near(ahead([0.0, 0.0]), [0.0, 0.0, 1.0]));
        assert!(ahead([-90.0, 0.0])[1] > 0.99 && ahead([90.0, 0.0])[1] < -0.99);
        assert!(ahead([0.0, 90.0])[0] < -0.99, "{:?}", ahead([0.0, 90.0]));
        let mut out = Vec::new();
        s.stand(&Doing { plays: &[], facts: Facts::default(), fallen: 90.0 }, &mut out);
        assert!(out[0].at[1].abs() < 1e-3 && out[0].at[0].abs() > 5.0, "{:?}", out[0]);
    }

    #[test]
    fn curves_pass_through_their_moments() {
        let k = |at: f32, v: f32, smooth: bool| Key { at, before: [v; 3].map(Number::Is), after: [v; 3].map(Number::Is), smooth };
        let keys = [k(0.0, 0.0, true), k(1.0, 10.0, true), k(2.0, 0.0, false)];
        let at = |t: f32| sample(&keys, &Facts { anim_time: t, ..Default::default() }).unwrap()[0];
        assert!([at(0.0), at(1.0), at(2.0), at(9.0)] == [0.0, 10.0, 0.0, 0.0]);
        // Blockbench's curve, whose ends are their own neighbours.
        assert!((at(0.5) - 5.625).abs() < 1e-3 && (at(1.5) - 5.625).abs() < 1e-3, "{} {}", at(0.5), at(1.5));
        assert_eq!(sample(&[], &Facts::default()), None);
    }

    /// Movements written as formulas, as those of the game's own mobs are.
    #[test]
    fn formulas_move_bones() {
        let moves = json!({
            "a.nod": { "loop": true, "animation_length": 2.0, "bones": { "arm": { "rotation": ["math.sin(q.anim_time * 90) * 40", "10", 0], "position": "q.anim_time" } } },
            "a.step": { "loop": true, "bones": { "arm": { "rotation": ["math.cos(query.modified_distance_moved * 38.17) * 80 * query.modified_move_speed", 0, 0] } } },
            "a.mixed": { "animation_length": 1.0, "bones": { "arm": { "rotation": { "0.0": [0, 0, 0], "1.0": ["q.anim_time * 30", 0, 0] } } } },
            "a.run": { "loop": true, "anim_time_update": "query.modified_distance_moved", "bones": { "arm": { "rotation": ["q.anim_time * 10", 0, 0] } } },
        });
        let s = made(arm(), Some(moves)).unwrap();
        let of = |n: &str| &s.animations[s.animation(n).unwrap() as usize];
        let turn = |n: &str, t: f32, facts: Facts| {
            let mut out = Vec::new();
            s.stand(&Doing { plays: &[(s.animation(n).unwrap(), t)], facts, fallen: 0.0 }, &mut out);
            out[2]
        };
        let ahead = |p: Placed| ahead(p.turn).to_degrees();
        // (A bone turned by x degrees looks down by them.)
        let nod = turn("nod", 1.0, Facts::default());
        assert!((ahead(nod) + 40.0).abs() < 0.01 && near(nod.at, [5.0, 11.0, -1.0]), "{nod:?}");
        // One that is said to take two seconds begins anew after them; one of which nothing is said goes on.
        assert!((ahead(turn("nod", 3.0, Facts::default())) + 40.0).abs() < 0.01);
        assert!((of("nod").endless, of("step").endless, of("mixed").endless) == (false, true, false));
        let walks = Facts { distance: 0.0, stride: 0.5, ..Default::default() };
        assert!((ahead(turn("step", 9.0, walks)) + 40.0).abs() < 0.01);
        assert!((ahead(turn("mixed", 0.5, Facts::default())) + 7.5).abs() < 0.01);
        assert_eq!(["nod", "step", "mixed", "run"].map(|n| (of(n).moves(), of(n).asks)), [(true, false), (true, true), (true, false), (true, true)]);
        assert_eq!((of("run").next(7.0, &Facts { distance: 4.0, ..walks }), of("nod").next(7.0, &walks)), (4.0, 7.05));

        // Bedrock works them out by itself, with the same length, or none.
        let text = String::from_utf8(s.bedrock_animations()).unwrap();
        let file: Json = serde_json::from_str(&text).unwrap();
        let told = |n: &str| file["animations"][format!("animation.flint.mob_zoo_crab.{}", s.animation(n).unwrap())].clone();
        assert_eq!(told("nod")["bones"]["arm"]["rotation"]["0.0"], json!(["(math.sin((query.anim_time * 90)) * 40)", 10.0, 0.0]));
        assert_eq!((told("nod")["animation_length"].clone(), told("step")["animation_length"].clone()), (json!(2.0), Json::Null));
        assert_eq!((told("run")["anim_time_update"].clone(), told("run")["loop"].clone()), (json!("query.modified_distance_moved"), json!(true)));

        // For players' bodies they are written down as numbers.
        let plain = of("nod").clone().plain().unwrap();
        let (keys, half) = (&plain.bones[0].1.turn, 20);
        assert!(keys.len() == 41 && (keys[half].plain()[1][0] - 40.0).abs() < 1e-3 && keys[half].plain()[0][1] == 10.0, "{:?}", keys[half]);
        assert!(of("step").clone().plain().unwrap_err().contains("more than the time"));
        let mixed = of("mixed").clone().plain().unwrap();
        assert!((mixed.bones[0].1.turn[10].plain()[0][0] - 7.5).abs() < 1e-3);
    }

    pub struct Files(pub BTreeMap<String, Vec<u8>>);
    impl JavaFiles for Files {
        fn file(&mut self, path: &str, data: &[u8]) {
            self.0.insert(path.into(), data.to_vec());
        }
    }

    #[test]
    fn java_has_an_item_model_for_every_bone_with_boxes() {
        let s = read("gems:ruby_beetle", &beetle(), 0).unwrap();
        let mut files = Files(BTreeMap::new());
        s.java_files(&worn::Looks::of_the_game(), &mut files);
        let json = |p: &str| -> Json { serde_json::from_slice(&files.0[p]).unwrap() };
        assert_eq!(files.0.len(), 1 + 2 * 13);
        assert!(files.0.contains_key("assets/gems/textures/item/mob/ruby_beetle.png"));
        let head = s.head.unwrap();
        let item = json(&format!("assets/gems/items/mob/ruby_beetle/{head}.json"));
        assert_eq!(item["model"]["model"], format!("gems:mob/ruby_beetle/{head}"));
        assert_eq!(item["model"]["tints"][0]["type"], "minecraft:custom_model_data");
        let model = json(&format!("assets/gems/models/mob/ruby_beetle/{head}.json"));
        let e = &model["elements"][0];
        // Ten wide, six high, from the neck on to where the mob looks: the south in the world.
        assert_eq!((e["from"].clone(), e["to"].clone()), (json!([3.0, 5.0, 8.0]), json!([13.0, 11.0, 14.0])));
        // The eyes are on its front, on the part of the picture (128x64) at 66, 6.
        assert_eq!(e["faces"]["south"]["uv"], json!([8.25, 1.5, 9.5, 3.0]));
        assert_eq!(e["faces"]["south"]["tintindex"], 0);

        // One that is larger than an item model may be is drawn small and shown larger.
        let long = made(json!([{ "name": "a", "pivot": [0, 0, 0], "cubes": [{ "origin": [-60, 0, -2], "size": [120, 4, 4], "uv": [0, 0] }] }]), None).unwrap();
        assert!((long.grow(0) - 60.0 / 23.9).abs() < 1e-4);
        let mut files = Files(BTreeMap::new());
        long.java_files(&worn::Looks::of_the_game(), &mut files);
        let model: Json = serde_json::from_slice(&files.0["assets/zoo/models/mob/crab/0.json"]).unwrap();
        let from = model["elements"][0]["from"][0].as_f64().unwrap();
        assert!((-16.0..-15.8).contains(&from), "{from}");
    }

    #[test]
    fn bedrock_has_a_type_that_moves_by_itself() {
        let s = read("gems:ruby_beetle", &beetle(), 0).unwrap();
        let mut files = Vec::new();
        s.bedrock_files(&mut files);
        let files: BTreeMap<String, Vec<u8>> = files.into_iter().collect();
        let json = |p: &str| -> Json { serde_json::from_slice(&files[p]).unwrap() };
        let e = json("entity/flint_mob_gems_ruby_beetle.entity.json")["minecraft:client_entity"]["description"].clone();
        assert_eq!((e["identifier"].clone(), e["scripts"]["animate"].clone()), (json!("gems:mob_ruby_beetle"), json!(["look", "go", "plays"])));
        // It draws what it holds, as this one has a bone for it.
        assert_eq!(e["enable_attachables"], true);
        let geo = json("models/entity/flint_mob_gems_ruby_beetle.geo.json")["minecraft:geometry"][0].clone();
        assert_eq!((geo["description"]["identifier"].clone(), geo["bones"][0]["name"].clone()), (e["geometry"]["default"].clone(), json!(ROOT)));
        assert_eq!((geo["bones"][1]["name"].clone(), geo["bones"][1]["parent"].clone()), (json!("body"), json!(ROOT)));
        // Every animation the entity names is in the file.
        let text = String::from_utf8(files["animations/flint_mob_gems_ruby_beetle.animation.json"].clone()).unwrap();
        let moves: Json = serde_json::from_str(&text).unwrap();
        let c = json("animation_controllers/flint_mob_gems_ruby_beetle.animation_controllers.json")["animation_controllers"].clone();
        for (_, id) in e["animations"].as_object().unwrap() {
            let id = id.as_str().unwrap();
            assert!(moves["animations"].get(id).is_some() || c.get(id).is_some(), "{id}");
        }
        // The moments are in their order (the file is read as it is written).
        let wing = &text[text.find("\"wing_left\"").unwrap()..];
        let at = |t: &str| wing.find(&format!("\"{t}\":")).unwrap();
        assert!(at("0.0") < at("0.3") && at("0.3") < at("1.8") && at("1.8") < at("2.4"));
        // What the server says it plays leads to that animation, twice each.
        let plays = &c["controller.animation.flint.mob_gems_ruby_beetle.plays"]["states"];
        let n = s.animation("death").unwrap();
        for odd in [false, true] {
            let state = &plays[format!("p{}", playing(n, odd))];
            assert_eq!(state["animations"], json!([format!("a{n}"), "upright"]));
        }
        assert_eq!(plays["none"]["transitions"].as_array().unwrap().len(), 13);
        // One that sleeps is laid down by an animation no plugin has to bring. The property holds what says so.
        let sleeps = s.sleeps().unwrap();
        assert_eq!(plays["none"]["transitions"][0]["lies"], format!("q.property('{PLAYS}') == {sleeps}"));
        assert_eq!(plays["lies"]["animations"], json!(["lies"]));
        assert_eq!(moves["animations"][e["animations"]["lies"].as_str().unwrap()]["bones"][ROOT]["rotation"], json!([-90, 0, 0]));
        assert!((0..s.animations.len() as u16).all(|a| playing(a, true) < sleeps) && sleeps <= MOST_PLAYS);
        let most = Shape { animations: vec![s.animations[0].clone(); MAX_ANIMATIONS], ..s.clone() };
        assert_eq!(most.sleeps(), None);
        let mut b = Vec::new();
        write_properties(&mut b, playing(n, true), true);
        assert_eq!(b, [2, 0, 8, 1, 2, 0]);
    }
}
