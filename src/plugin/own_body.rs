//! Players see their own body when they look down (`content.own-body` in the plugin API).
//!
//! - **Bedrock**: through their own eyes the game draws a player's hand and nothing else. The model
//!   it does that with hangs on the camera: the eyes are always at `EYES` and look along +z,
//!   wherever the player looks. So the pack adds a body of its own to that model, without head and
//!   arms, and turns it round the eyes by as much as the player looks down, which leaves it upright
//!   under them. The game draws no armour there either: the server tells each client what its
//!   player wears, in variables of the player (`Seen`).
//! - **Java**: the companion mod draws the player's own body (`flint:own_body`), with the same
//!   distances. Without it the game stays as it is.
//!
//! The file of the player's looks is Mojang's (`vanilla::bedrock::sample`), with what is needed here
//! added to it. The size and place of the body follow from the numbers of the game's own files.

use super::content::Item;
use super::item_uses::Kind;
use super::{ArmourLook, ArmourPiece};
use crate::game::ItemStack;
use crate::net::buf::Put;
use crate::skin::flatten::JavaSkin;
use serde_json::{Value, json};
use std::fmt::Write;

pub const CHANNEL: &str = "flint:own_body";
const VERSION: i32 = 1;

/// Where the eyes are in the model, in its pixels: 1.62 blocks up, at the size players have.
pub const EYES: f64 = 27.41;
/// How far behind the eyes the body stands: 0.3 blocks, as the companion mod has it. Right under
/// them one would look into the neck.
const BEHIND: f64 = 5.0;
/// How far the eyes come down as one sneaks (0.35 blocks), and what the body does then: the
/// neck comes down, the back leans forward and the legs stand further behind, as on Java.
const LOWER: f64 = 6.0;
const STOOP: f64 = 3.2;
const LEAN: f64 = 28.6;
const LEGS_BACK: f64 = 4.0;

/// The animation that places the body, and one that does nothing: `AnimateEntity` plays it for the
/// expression that comes with it, which sets the variables.
const POSE: &str = "animation.flint.own_body.pose";
const SETTER: &str = "animation.flint.own_body.set";
/// What a client plays to be told of its player's body (the animation, and a controller).
pub const TELL: (&str, &str) = (SETTER, "flint.own_body");

/// The version of the game the file of players' looks says it is for. Without one, any pack that
/// has the file (even Mojang's own, unchanged) makes players with a character creator's skin look
/// like Steve from outside and on the paper doll (Mojang's MCPE-74493, closed as intended). With
/// this one, as pack makers there found, they keep their skins and capes.
const LOOKS_FOR: &str = "1.8.0";

/// Where the pack has it.
pub const LOOKS_FILE: &str = "entity/player.entity.json";

/// Vanilla's armour, by its pictures' names, in the order of `ArmourLook`'s use here.
const MATERIALS: [(&str, &str); 7] = [
    ("leather", "leather"),
    ("chainmail", "chain"),
    ("copper", "copper"),
    ("iron", "iron"),
    ("golden", "gold"),
    ("diamond", "diamond"),
    ("netherite", "netherite"),
];
/// The colour of leather nobody has dyed.
const LEATHER: u32 = 0xA06540;
/// The pieces one sees on oneself, and their variables' names.
const PIECES: [&str; 3] = ["chest", "legs", "feet"];

/// The custom payload that tells the companion mod whether its player sees their body.
pub fn payload(shown: bool) -> Vec<u8> {
    let mut b = Vec::new();
    b.str(CHANNEL);
    b.var(VERSION);
    b.bool(shown);
    b
}

/// Mojang's file of what players look like on Bedrock, to add the body to, and what helmets look like
/// from inside (`plugin::helmet_view`). (Blocks as long as it
/// takes to fetch it, the first time.)
pub fn looks_of_players() -> Option<Value> {
    match crate::vanilla::bedrock::sample("resource_pack/entity/player.entity.json") {
        Ok(mut v) if v["minecraft:client_entity"]["description"]["render_controllers"].is_array() => {
            v["minecraft:client_entity"]["description"]["min_engine_version"] = json!(LOOKS_FOR);
            Some(v)
        }
        Ok(_) => {
            log::warn!("Bedrock players do not see their own body or helmet: Mojang's file of how players look is another one than expected");
            None
        }
        Err(e) => {
            log::warn!("Bedrock players do not see their own body or helmet until the next start: {e}");
            None
        }
    }
}

fn look_at(look: ArmourLook) -> usize {
    match look {
        ArmourLook::Leather => 0,
        ArmourLook::Chainmail => 1,
        ArmourLook::Copper => 2,
        ArmourLook::Iron => 3,
        ArmourLook::Gold => 4,
        ArmourLook::Diamond => 5,
        ArmourLook::Netherite => 6,
    }
}

/// The plugins' armour in their order: the pictures behind vanilla's.
fn plugins_armour(items: &[Item]) -> impl Iterator<Item = (&Item, ArmourPiece, ArmourLook)> {
    items.iter().filter_map(|it| match it.uses.as_ref()?.kind {
        Kind::Armour(piece, look) => Some((it, piece, look)),
        _ => None,
    })
}

/// All pictures armour can have on the body: vanilla's upper ones, those for the legs, plugins'.
fn armour_pictures(items: &[Item], worn: impl Fn(&Item) -> bool) -> Vec<String> {
    let of = |layer: u8| MATERIALS.iter().map(move |(_, name)| format!("textures/models/armor/{name}_{layer}"));
    let own = plugins_armour(items).map(|(it, piece, look)| {
        if worn(it) {
            format!("textures/models/armor/{}", it.icon)
        } else {
            let layer = if piece == ArmourPiece::Leggings { 2 } else { 1 };
            format!("textures/models/armor/{}_{layer}", MATERIALS[look_at(look)].1)
        }
    });
    of(1).chain(of(2)).chain(own).collect()
}

/// The place of what is worn among `armour_pictures`, and its colour if it has one.
fn picture_of(s: &ItemStack, items: &[Item], own: Option<&Item>) -> Option<(usize, u32)> {
    if s.is_empty() {
        return None;
    }
    if let Some(own) = own {
        if own.uses.as_ref().is_some_and(|u| u.only_wings) {
            return None;
        }
        let at = plugins_armour(items).position(|(it, ..)| it.id == own.id)?;
        return Some((2 * MATERIALS.len() + at, 0xFF_FFFF));
    }
    let (material, piece) = crate::data::items::ITEMS.get(s.id as usize)?.name.rsplit_once('_')?;
    let at = MATERIALS.iter().position(|(m, _)| *m == material)?;
    let layer = match piece {
        "chestplate" | "boots" => 0,
        "leggings" => 1,
        _ => return None,
    };
    let dyed = match s.component("dyed_color") {
        Some(crate::nbt::Tag::Int(rgb)) => *rgb as u32,
        _ => LEATHER,
    };
    Some((layer * MATERIALS.len() + at, if at == 0 { dyed } else { 0xFF_FFFF }))
}

/// The colours a body is drawn in when its skin is not laid out as skins are: a character
/// creator's has a layout of its own, which the pack cannot know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plain {
    shirt: [u8; 3],
    trousers: [u8; 3],
    shoes: [u8; 3],
}

/// Steve's clothes, for a skin that cannot be read.
impl Default for Plain {
    fn default() -> Plain {
        Plain { shirt: [0, 168, 168], trousers: [70, 58, 165], shoes: [107, 107, 107] }
    }
}

impl Plain {
    /// From the skin as Java players see it.
    pub fn of(skin: &JavaSkin) -> Plain {
        let mean = |under: [u32; 2], over: [u32; 2], w: u32, h: u32| {
            let mut sum = [0u32; 3];
            for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                let at = |p: [u32; 2]| skin.image.get(p[0] + x, p[1] + y);
                let top = at(over);
                let c = if top[3] > 127 { top } else { at(under) };
                (0..3).for_each(|i| sum[i] += c[i] as u32);
            }
            sum.map(|s| (s / (w * h)) as u8)
        };
        // (The fronts of the body and of the right leg.)
        Plain { shirt: mean([20, 20], [20, 36], 8, 12), trousers: mean([4, 20], [4, 36], 4, 9), shoes: mean([4, 29], [4, 45], 4, 3) }
    }
}

/// What a Bedrock client is told of its own player's body.
pub struct Seen<'a> {
    pub shown: bool,
    /// None: it wears the skin as it is.
    pub plain: Option<Plain>,
    /// Chest, legs and feet.
    pub armour: [&'a ItemStack; 3],
}

impl Seen<'_> {
    /// The player's variables and what they are.
    pub fn variables(&self) -> Vec<(String, String)> {
        let mut out = vec![("v.flint_own".to_string(), (self.shown as u8).to_string())];
        if !self.shown {
            return out;
        }
        let colour = |out: &mut Vec<(String, String)>, name: &str, c: [u8; 3]| {
            for (part, v) in ["r", "g", "b"].iter().zip(c) {
                out.push((format!("v.flint_own_{name}_{part}"), format!("{:.3}", v as f32 / 255.0)));
            }
        };
        out.push(("v.flint_own_plain".into(), (self.plain.is_some() as u8).to_string()));
        if let Some(p) = self.plain {
            for (name, c) in [("shirt", p.shirt), ("trousers", p.trousers), ("shoes", p.shoes)] {
                colour(&mut out, name, c);
            }
        }
        let content = super::content::get();
        for (name, s) in PIECES.iter().zip(self.armour) {
            let worn = picture_of(s, content.map_or(&[], |c| &c.items), content.and_then(|c| c.of(s)));
            out.push((format!("v.flint_own_{name}"), worn.map_or(0, |(at, _)| at + 1).to_string()));
            if let Some((_, rgb)) = worn {
                let [_, r, g, b] = rgb.to_be_bytes();
                colour(&mut out, name, [r, g, b]);
            }
        }
        out
    }
}

/// The expression that sets variables of a player for good, the `nth` a client gets for these.
///
/// A client goes on with every expression it was ever told, on every frame, and one it has already
/// it does not take again. So with bare assignments the last *new* one wins: a player who puts on
/// one helmet, another and then the first again keeps the second (seen by a player on Bedrock).
/// Here each is numbered, the highest number wins whatever order they are gone through in, and the
/// others end.
pub fn latest(nth_is: &str, nth: u32, set: &[(String, String)]) -> String {
    let mut out = format!("{nth_is}=math.max({nth_is}??0,{nth});");
    for (name, value) in set {
        let _ = write!(out, "{name}={nth_is}=={nth}?{value}:({name}??0);");
    }
    let _ = write!(out, "return {nth_is}>{nth};");
    out
}

fn file(v: Value) -> Vec<u8> {
    v.to_string().into_bytes()
}

/// A model with the bones the animation moves, and `parts` on them: the name, the bone it is on,
/// and its boxes.
fn geometry(name: &str, size: [u32; 2], parts: &[(&str, &str, Vec<Value>)]) -> Value {
    let turned = json!([0, 180, 0]);
    let mut bones = vec![
        json!({ "name": "flint_own_eyes", "pivot": [0, EYES, 0] }),
        // (The game's players look along -z, their own eyes along +z.)
        json!({ "name": "flint_own_turned", "parent": "flint_own_eyes", "pivot": [0, 0, -BEHIND / 2.0], "rotation": turned }),
        json!({ "name": "flint_own_torso", "parent": "flint_own_turned", "pivot": [0, 24, 0] }),
        json!({ "name": "flint_own_right", "parent": "flint_own_turned", "pivot": [-1.9, 12, 0] }),
        json!({ "name": "flint_own_left", "parent": "flint_own_turned", "pivot": [1.9, 12, 0] }),
    ];
    let pivot = |on: &str| bones.iter().find(|b| b["name"] == on).map(|b| b["pivot"].clone());
    let parts: Vec<Value> = parts.iter().map(|(name, on, cubes)| json!({ "name": name, "parent": on, "pivot": pivot(on), "cubes": cubes })).collect();
    bones.extend(parts);
    json!({
        "format_version": "1.12.0",
        "minecraft:geometry": [{
            "description": {
                "identifier": name, "texture_width": size[0], "texture_height": size[1],
                "visible_bounds_width": 6, "visible_bounds_height": 6, "visible_bounds_offset": [0, 1, 0]
            },
            "bones": bones
        }]
    })
}

const TORSO: ([f64; 3], [f64; 3]) = ([-4.0, 12.0, -2.0], [8.0, 12.0, 4.0]);
const RIGHT: ([f64; 3], [f64; 3]) = ([-3.9, 0.0, -2.0], [4.0, 12.0, 4.0]);
const LEFT: ([f64; 3], [f64; 3]) = ([-0.1, 0.0, -2.0], [4.0, 12.0, 4.0]);

fn cube((origin, size): ([f64; 3], [f64; 3]), uv: [u32; 2], inflate: f64, mirror: bool) -> Value {
    json!({ "origin": origin, "size": size, "uv": uv, "inflate": inflate, "mirror": mirror })
}

/// The part of a leg between two heights.
fn between((origin, size): ([f64; 3], [f64; 3]), from: f64, to: f64) -> ([f64; 3], [f64; 3]) {
    ([origin[0], from, origin[2]], [size[0], to - from, size[2]])
}

/// What Bedrock's pack needs for it. `looks` is `looks_of_players`, `worn` whether a plugin's armour
/// has a picture of its own. The caller puts `looks` into the pack.
pub fn bedrock_files(looks: &mut Value, items: &[Item], worn: impl Fn(&Item) -> bool, files: &mut Vec<(String, Vec<u8>)>) {
    let skin = [
        ("flint_own_skin", "flint_own_torso", vec![cube(TORSO, [16, 16], 0.0, false), cube(TORSO, [16, 32], 0.25, false)]),
        ("flint_own_skin_right", "flint_own_right", vec![cube(RIGHT, [0, 16], 0.0, false), cube(RIGHT, [0, 32], 0.25, false)]),
        ("flint_own_skin_left", "flint_own_left", vec![cube(LEFT, [16, 48], 0.0, false), cube(LEFT, [0, 48], 0.25, false)]),
    ];
    let leg = |leg, from, to| vec![cube(between(leg, from, to), [0, 0], 0.0, false)];
    let plain = [
        ("flint_own_shirt", "flint_own_torso", vec![cube(TORSO, [0, 0], 0.0, false)]),
        ("flint_own_trousers_right", "flint_own_right", leg(RIGHT, 3.0, 12.0)),
        ("flint_own_trousers_left", "flint_own_left", leg(LEFT, 3.0, 12.0)),
        ("flint_own_shoes_right", "flint_own_right", leg(RIGHT, 0.0, 3.0)),
        ("flint_own_shoes_left", "flint_own_left", leg(LEFT, 0.0, 3.0)),
    ];
    let armour = [
        ("flint_own_chest", "flint_own_torso", vec![cube(TORSO, [16, 16], 1.01, false)]),
        ("flint_own_legs", "flint_own_torso", vec![cube(TORSO, [16, 16], 0.5, false)]),
        ("flint_own_legs_right", "flint_own_right", vec![cube(RIGHT, [0, 16], 0.49, false)]),
        ("flint_own_legs_left", "flint_own_left", vec![cube(LEFT, [0, 16], 0.49, true)]),
        ("flint_own_feet_right", "flint_own_right", vec![cube(RIGHT, [0, 16], 1.0, false)]),
        ("flint_own_feet_left", "flint_own_left", vec![cube(LEFT, [0, 16], 1.0, true)]),
    ];
    files.push(("models/entity/flint_own_body.geo.json".into(), file(geometry("geometry.flint.own_body", [64, 64], &skin))));
    files.push(("models/entity/flint_own_plain.geo.json".into(), file(geometry("geometry.flint.own_plain", [64, 64], &plain))));
    files.push(("models/entity/flint_own_armor.geo.json".into(), file(geometry("geometry.flint.own_armor", [64, 32], &armour))));
    let mut white = crate::skin::image::Image::new(16, 16);
    white.rgba.fill(255);
    files.push(("textures/entity/flint_own_plain.png".into(), white.encode_png()));

    // The legs swing as they do from outside, or lie forward when one sits.
    let swing = |way: &str, out: &str| json!([format!("q.is_riding ? -81 : v.tcos0 * {way}"), format!("q.is_riding ? {out} : 0"), 0]);
    let back = json!([0, 0, format!("v.flint_own_low * {LEGS_BACK:?}")]);
    files.push((
        "animations/flint_own_body.animation.json".into(),
        file(json!({
            "format_version": "1.8.0",
            "animations": {
                SETTER: { "loop": false, "animation_length": 0.05 },
                POSE: { "loop": true, "bones": {
                    "flint_own_eyes": { "rotation": ["v.player_x_rotation", 0, 0] },
                    "flint_own_turned": { "position": [0, format!("v.flint_own_low * {LOWER:?}"), 0] },
                    "flint_own_torso": { "rotation": [format!("v.flint_own_low * {LEAN:?}"), 0, 0], "position": [0, format!("v.flint_own_low * -{STOOP:?}"), 0] },
                    "flint_own_right": { "rotation": swing("1.4", "18"), "position": back.clone() },
                    "flint_own_left": { "rotation": swing("-1.4", "-18"), "position": back }
                } }
            }
        })),
    ));

    let pictures = armour_pictures(items, worn);
    let names: Vec<String> = (0..pictures.len()).map(|i| format!("Texture.flint_own_{i}")).collect();
    let rgb = |name: &str| json!({ "r": format!("v.flint_own_{name}_r"), "g": format!("v.flint_own_{name}_g"), "b": format!("v.flint_own_{name}_b"), "a": 1.0 });
    let only = |parts: &[&str]| std::iter::once(json!({ "*": false })).chain(parts.iter().map(|p| json!({ *p: true }))).collect::<Vec<_>>();
    let mut drawn = serde_json::Map::new();
    drawn.insert(
        "controller.render.flint_own.skin".into(),
        json!({ "geometry": "Geometry.flint_own_body", "materials": [{ "*": "Material.default" }], "textures": ["Texture.default"] }),
    );
    for (name, parts) in [
        ("shirt", &["flint_own_shirt"][..]),
        ("trousers", &["flint_own_trousers_right", "flint_own_trousers_left"]),
        ("shoes", &["flint_own_shoes_right", "flint_own_shoes_left"]),
    ] {
        let how = json!({
            "geometry": "Geometry.flint_own_plain", "materials": [{ "*": "Material.default" }], "textures": ["Texture.flint_own_plain"],
            "part_visibility": only(parts), "overlay_color": rgb(name)
        });
        drawn.insert(format!("controller.render.flint_own.{name}"), how);
    }
    for (name, parts) in [
        ("chest", &["flint_own_chest"][..]),
        ("legs", &["flint_own_legs", "flint_own_legs_right", "flint_own_legs_left"]),
        ("feet", &["flint_own_feet_right", "flint_own_feet_left"]),
    ] {
        let leather = format!("v.flint_own_{name} == 1 || v.flint_own_{name} == {}", MATERIALS.len() + 1);
        let how = json!({
            "arrays": { "textures": { "Array.flint_own": names } },
            "geometry": "Geometry.flint_own_armor",
            "materials": [{ "*": format!("({leather}) ? Material.flint_own_leather : Material.flint_own_armor") }],
            "textures": [format!("Array.flint_own[v.flint_own_{name} - 1]")],
            "part_visibility": only(parts), "color": rgb(name)
        });
        drawn.insert(format!("controller.render.flint_own.{name}"), how);
    }
    files.push(("render_controllers/flint_own_body.render_controllers.json".into(), file(json!({ "format_version": "1.8.0", "render_controllers": drawn }))));

    let d = &mut looks["minecraft:client_entity"]["description"];
    for (key, name) in [("flint_own_leather", "armor_leather"), ("flint_own_armor", "armor")] {
        d["materials"][key] = json!(name);
    }
    d["textures"]["flint_own_plain"] = json!("textures/entity/flint_own_plain");
    for (i, path) in pictures.iter().enumerate() {
        d["textures"][format!("flint_own_{i}")] = json!(path);
    }
    for part in ["body", "plain", "armor"] {
        d["geometry"][format!("flint_own_{part}")] = json!(format!("geometry.flint.own_{part}"));
    }
    d["animations"]["flint_own_pose"] = json!(POSE);
    // Only where one sees through one's own eyes and stands on one's own feet, or sits.
    let not = ["q.is_spectator", "q.is_invisible", "q.is_swimming", "q.is_gliding", "q.is_crawling", "q.is_sleeping", "(v.is_paperdoll ?? 0)", "(v.damage_nearby_mobs ?? 0)"];
    let seen = format!("v.flint_own_seen = (v.flint_own ?? 0) && (v.is_first_person ?? 0) && q.is_alive && !{};", not.join(" && !"));
    let low = "v.flint_own_low = math.lerp(v.flint_own_low ?? 0, q.is_sneaking && !q.is_riding ? 1 : 0, math.clamp(q.delta_time * 12, 0, 1));";
    let add = |list: &mut Value, more: Value| match list {
        Value::Array(list) => list.push(more),
        other => *other = json!([more]),
    };
    add(&mut d["scripts"]["pre_animation"], json!(seen));
    add(&mut d["scripts"]["pre_animation"], json!(low));
    add(&mut d["scripts"]["animate"], json!({ "flint_own_pose": "v.flint_own_seen" }));
    let mut when = |name: &str, more: &str| add(&mut d["render_controllers"], json!({ format!("controller.render.flint_own.{name}"): format!("v.flint_own_seen && {more}") }));
    when("skin", "!v.flint_own_plain");
    for name in ["shirt", "trousers", "shoes"] {
        when(name, "v.flint_own_plain");
    }
    for name in PIECES {
        when(name, &format!("v.flint_own_{name} > 0"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::image::Image;

    fn looks() -> Value {
        json!({ "minecraft:client_entity": { "description": {
            "min_engine_version": LOOKS_FOR,
            "materials": { "default": "entity_alphatest" }, "textures": { "default": "textures/entity/steve" },
            "geometry": { "default": "geometry.humanoid.custom" }, "animations": { "root": "controller.animation.player.root" },
            "scripts": { "pre_animation": ["v.tcos0 = 1;"], "animate": ["root"] },
            "render_controllers": [{ "controller.render.player.first_person": "variable.is_first_person" }]
        } } })
    }

    fn files() -> std::collections::HashMap<String, Value> {
        let mut files = Vec::new();
        let mut looks = looks();
        bedrock_files(&mut looks, &[], |_| false, &mut files);
        files.push((LOOKS_FILE.into(), file(looks)));
        files.into_iter().filter(|(path, _)| path.ends_with(".json")).map(|(path, data)| (path, serde_json::from_slice(&data).unwrap())).collect()
    }

    /// Where a point of one of the leg's or the torso's bones is from the eyes, in pixels to the
    /// right, up and ahead of the screen's middle, as the player looks down by `pitch`.
    fn on_screen(bone: &str, point: [f64; 3], pitch: f64, low: f64) -> [f64; 3] {
        let files = files();
        let bones = files["models/entity/flint_own_body.geo.json"]["minecraft:geometry"][0]["bones"].clone();
        let pose = files["animations/flint_own_body.animation.json"]["animations"][POSE]["bones"].clone();
        // (All there is in them: a number, a variable, or a variable times a number.)
        let value = |v: &Value| match v.as_str() {
            None => v.as_f64().unwrap_or(0.0),
            Some("v.player_x_rotation") => pitch,
            Some(s) => s.strip_prefix("v.flint_own_low * ").map_or(0.0, |n| low * n.parse::<f64>().unwrap()),
        };
        let three = |v: &Value| [0, 1, 2].map(|i| value(&v[i]));
        let (mut p, mut at) = (point, bone.to_string());
        while let Some(b) = bones.as_array().unwrap().iter().find(|b| b["name"] == *at) {
            let (pivot, still) = (three(&b["pivot"]), three(&b["rotation"]));
            let (turn, place) = (three(&pose[&at]["rotation"]), three(&pose[&at]["position"]));
            let mut q = [0, 1, 2].map(|i| p[i] - pivot[i]);
            // Up is ahead for somebody who looks along -z and is turned by +x.
            let (s, c) = (-(turn[0] + still[0])).to_radians().sin_cos();
            q = [q[0], c * q[1] - s * q[2], s * q[1] + c * q[2]];
            let (s, c) = still[1].to_radians().sin_cos();
            q = [c * q[0] + s * q[2], q[1], c * q[2] - s * q[0]];
            p = [0, 1, 2].map(|i| q[i] + pivot[i] + place[i]);
            at = b["parent"].as_str().unwrap_or("").to_string();
        }
        [p[0], p[1] - EYES, p[2]]
    }

    fn near(a: [f64; 3], b: [f64; 3]) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.01), "{a:?} is not {b:?}");
    }

    #[test]
    fn the_body_stands_under_the_eyes() {
        // Looking ahead: the feet are straight down, a little behind, the right one to the right.
        near(on_screen("flint_own_right", [-1.9, 0.0, 0.0], 0.0, 0.0), [1.9, -EYES, -BEHIND]);
        near(on_screen("flint_own_left", [1.9, 0.0, 0.0], 0.0, 0.0), [-1.9, -EYES, -BEHIND]);
        // Toes point where the player looks.
        assert!(on_screen("flint_own_right", [-1.9, 0.0, -2.0], 0.0, 0.0)[2] > -BEHIND);
        // Straight down: the feet are ahead, and the body behind the eyes is low on the screen.
        near(on_screen("flint_own_right", [-1.9, 0.0, 0.0], 90.0, 0.0), [1.9, -BEHIND, EYES]);
        // Up: it is out of sight, behind.
        assert!(on_screen("flint_own_torso", [0.0, 20.0, 0.0], -90.0, 0.0)[2] < 0.0);
        // Sneaking: the eyes are nearer to the feet, which stand further back, and the neck comes down
        // by less than the eyes.
        near(on_screen("flint_own_right", [-1.9, 0.0, 0.0], 0.0, 1.0), [1.9, LOWER - EYES, -BEHIND - LEGS_BACK]);
        near(on_screen("flint_own_torso", [0.0, 24.0, 0.0], 0.0, 1.0), [0.0, 24.0 - EYES + LOWER - STOOP, -BEHIND]);
        let hips = on_screen("flint_own_torso", [0.0, 12.0, 0.0], 0.0, 1.0);
        assert!(hips[2] < -BEHIND - 5.0, "one leans forward: {hips:?}");
    }

    #[test]
    fn the_players_file_keeps_what_it_has() {
        let files = files();
        let d = &files["entity/player.entity.json"]["minecraft:client_entity"]["description"];
        assert_eq!(d["textures"]["default"], "textures/entity/steve");
        assert_eq!(d["min_engine_version"], "1.8.0", "character creator skins turn into Steve without it");
        assert_eq!(d["scripts"]["animate"], json!(["root", { "flint_own_pose": "v.flint_own_seen" }]));
        assert_eq!(d["render_controllers"][0], json!({ "controller.render.player.first_person": "variable.is_first_person" }));
        // Every controller named there is in the pack, with what it draws with.
        let drawn = files["render_controllers/flint_own_body.render_controllers.json"]["render_controllers"].as_object().unwrap();
        let named: Vec<&String> = d["render_controllers"].as_array().unwrap()[1..].iter().flat_map(|c| c.as_object().unwrap().keys()).collect();
        assert_eq!(named.len(), 7);
        assert!(named.iter().all(|n| drawn.contains_key(*n)));
        for c in drawn.values() {
            let key = |v: &Value, kind: &str| v.as_str().unwrap().strip_prefix(kind).unwrap().to_string();
            assert!(d["geometry"].get(key(&c["geometry"], "Geometry.")).is_some());
            for t in c["arrays"]["textures"]["Array.flint_own"].as_array().into_iter().flatten() {
                assert!(d["textures"].get(key(t, "Texture.")).is_some());
            }
        }
    }

    #[test]
    fn the_newest_word_wins() {
        let set = |v: &str| vec![("v.a".to_string(), v.to_string())];
        assert_eq!(latest("v.n", 3, &set("4")), "v.n=math.max(v.n??0,3);v.a=v.n==3?4:(v.a??0);return v.n>3;");
        // A client that goes through all it was ever told, in any order, until they end.
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
            let told = [(1, 4), (2, 2), (3, 4), (4, 0)];
            let (mut n, mut a, mut left) = (0, 0, order.to_vec());
            for _frame in 0..2 {
                left.retain(|&i| {
                    let (nth, value) = told[i];
                    n = n.max(nth);
                    a = if n == nth { value } else { a };
                    n <= nth
                });
            }
            assert_eq!((a, left), (0, vec![3]));
        }
    }

    #[test]
    fn a_client_is_told_what_its_player_wears() {
        let worn = |name: &str| {
            let id = crate::data::items::ITEMS.iter().position(|i| i.name == name).unwrap();
            ItemStack::new(id as u16, 1)
        };
        let (iron, leather, none) = (worn("iron_chestplate"), worn("leather_leggings"), ItemStack::EMPTY);
        let elytra = worn("elytra");
        let of = |shown, plain, armour| Seen { shown, plain, armour }.variables().iter().map(|(n, v)| format!("{n}={v};")).collect::<String>();
        assert_eq!(of(false, None, [&iron, &leather, &none]), "v.flint_own=0;");
        let said = of(true, None, [&iron, &leather, &none]);
        assert!(said.starts_with("v.flint_own=1;v.flint_own_plain=0;v.flint_own_chest=4;v.flint_own_chest_r=1.000;"), "{said}");
        assert!(said.contains("v.flint_own_legs=8;v.flint_own_legs_r=0.627;") && said.ends_with("v.flint_own_feet=0;"), "{said}");
        assert!(of(true, None, [&elytra, &none, &none]).contains("v.flint_own_chest=0;"));
        let pictures = armour_pictures(&[], |_| false);
        assert_eq!((pictures[3].as_str(), pictures[7].as_str()), ("textures/models/armor/iron_1", "textures/models/armor/leather_2"));

        let mut image = Image::new(64, 64);
        for (x, y) in (0..32).flat_map(|y| (0..64).map(move |x| (x, y))) {
            image.set(x, y, if x < 16 && y >= 29 { [10, 20, 30, 255] } else { [200, 100, 0, 255] });
        }
        let plain = Plain::of(&JavaSkin { image, slim: false });
        assert_eq!(plain, Plain { shirt: [200, 100, 0], trousers: [200, 100, 0], shoes: [10, 20, 30] });
        assert!(of(true, Some(plain), [&none, &none, &none]).contains("v.flint_own_plain=1;v.flint_own_shirt_r=0.784;"));
    }

    #[test]
    fn the_mod_is_told() {
        let mut b = Vec::new();
        b.str("flint:own_body");
        b.extend([1, 0]);
        assert_eq!(payload(false), b);
    }
}
