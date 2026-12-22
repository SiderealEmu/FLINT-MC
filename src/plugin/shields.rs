//! Shields of plugins' own (`shield-spec`): what they stop, and how they are drawn.
//!
//! On the server one blocks as vanilla's does (`game::sim::shield`), by the numbers here. To a
//! Java client it is an item with `blocks_attacks`, which it raises by itself; a Bedrock client
//! raises nothing but vanilla's shield, so there it is up while the player sneaks, as vanilla's
//! is, and only the server knows.
//!
//! The picture is laid out as the game's own shield picture. Vanilla's shield has a model of its
//! own in the game's code (a plate and a handle): on Java the pack has the same two boxes as an
//! item model, which lies in the hand as vanilla's model files say (`item/shield` and
//! `item/shield_blocking`, its parents). On Bedrock an attachable draws the game's shield
//! geometry, moved by the game's shield animations, with the picture.

use super::{ShieldSpec, content};
use crate::data::items::{self, ItemInfo};
use crate::nbt::{Compound, Tag};

/// The longest it may take to stop anything, and be out of use, in ticks (a minute).
const MAX_TICKS: u16 = 1200;

/// What a shield does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shield {
    /// Ticks from raising it until it blocks.
    pub delay: u16,
    /// How wide it covers, in degrees.
    pub arc: u16,
    /// The share of the damage it takes.
    pub stops: f32,
    /// Ticks an axe puts it out of use.
    pub disabled: u16,
}

impl Shield {
    pub fn of(s: &ShieldSpec) -> Shield {
        Shield { delay: s.delay, arc: s.arc, stops: s.stops, disabled: s.disabled }
    }

    /// How far to each side of where the player looks it covers, in degrees
    /// (`horizontal_blocking_angle`).
    pub fn half(&self) -> f32 {
        self.arc as f32 / 2.0
    }

    /// `disable_cooldown_scale`: vanilla's axes put a shield out of use for 5 seconds.
    pub fn disable_scale(&self) -> f32 {
        self.disabled as f32 / 100.0
    }

    /// The components a Java client raises it by, (name, value): vanilla's shield's with these
    /// numbers.
    pub fn java(&self) -> [(&'static str, Tag); 2] {
        let vanilla = |name: &str| match crate::game::item_defaults::get(vanilla(), name).as_deref() {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        let mut covers = Compound::new();
        covers.insert("horizontal_blocking_angle", Tag::Float(self.half()));
        covers.insert("base", Tag::Float(0.0));
        covers.insert("factor", Tag::Float(self.stops));
        let mut blocks = vanilla("blocks_attacks");
        blocks.insert("block_delay_seconds", Tag::Float(self.delay as f32 / 20.0));
        blocks.insert("disable_cooldown_scale", Tag::Float(self.disable_scale()));
        blocks.insert("damage_reductions", Tag::List(10, vec![Tag::Compound(covers)]));
        [("blocks_attacks", Tag::Compound(blocks)), ("equippable", Tag::Compound(vanilla("equippable")))]
    }
}

/// Vanilla's shield.
fn vanilla() -> u16 {
    items::item_id("shield").unwrap_or(0)
}

/// What a plugin's item is as a shield, if it is one.
pub fn of(s: &crate::game::ItemStack) -> Option<Shield> {
    match content::get()?.of(s)?.uses.as_ref()?.kind {
        super::item_uses::Kind::Shield(s) => Some(s),
        _ => None,
    }
}

/// What is wrong with one, if anything.
pub fn problem(s: &ShieldSpec) -> Option<String> {
    if s.durability == Some(0) {
        return Some("its durability must be 1 to 65535".into());
    }
    if s.delay > MAX_TICKS || s.disabled > MAX_TICKS {
        return Some(format!("it can take at most {MAX_TICKS} ticks to block, and be out of use for as many"));
    }
    if !(1..=360).contains(&s.arc) {
        return Some("it must cover 1 to 360 degrees".into());
    }
    if !s.stops.is_finite() || !(0.0..=1.0).contains(&s.stops) {
        return Some("the share of the damage it stops must be 0.0 to 1.0".into());
    }
    if s.texture.len() > content::MAX_TEXTURE_BYTES {
        return Some(format!("its picture on the arm is larger than {} KiB", content::MAX_TEXTURE_BYTES / 1024));
    }
    match content::png_size(&s.texture) {
        None => Some("its picture on the arm is not a PNG file".into()),
        Some((w, h)) if w != h || !matches!(w, 64 | 128 | 256 | 512) => {
            Some(format!("its picture on the arm is {w}x{h}: it must be 64x64 (or two, four or eight times that)"))
        }
        Some(_) => None,
    }
}

/// What the server knows of the item, from vanilla's shield.
pub fn info(info: &mut ItemInfo, s: &ShieldSpec) {
    let from = items::item(vanilla());
    info.max_damage = s.durability.unwrap_or(from.max_damage);
    info.repairable = from.repairable;
    info.equip_slot = from.equip_slot;
    info.blocks_attacks = true;
}

/// The two boxes of the game's shield: from, to (as an item model has them), and where its
/// picture starts, on one of 64 by 64.
const BOXES: [([i32; 3], [i32; 3], [i32; 2]); 2] = [([-6, -11, 1], [6, 11, 2], [0, 0]), ([-1, -3, -5], [1, 3, 1], [26, 0])];

/// Where the raised shield is in its holder's own view. To the game's code what blocks and is
/// not vanilla's shield is a sword that parries, which it tilts across the view: these places
/// (and the turn in `java_models`) are `item/shield_blocking`'s with that tilt taken back.
const RAISED: [(&str, [f32; 3]); 2] = [("firstperson_righthand", [9.478, 15.793, 1.667]), ("firstperson_lefthand", [13.062, -2.934, 7.954])];

/// Its item definition: a flat picture where things lie flat (as a trident has), the shield in a
/// hand, raised while it is used.
pub fn java_item(ns: &str, name: &str) -> serde_json::Value {
    let model = |m: String| serde_json::json!({ "type": "minecraft:model", "model": m });
    serde_json::json!({
        "type": "minecraft:select",
        "property": "minecraft:display_context",
        "cases": [{ "when": ["gui", "ground", "fixed", "on_shelf"], "model": model(format!("{ns}:item/{name}")) }],
        "fallback": {
            "type": "minecraft:condition",
            "property": "minecraft:using_item",
            "on_false": model(format!("{ns}:item/shield/{name}")),
            "on_true": model(format!("{ns}:item/shield/{name}_up")),
        },
    })
}

/// Its models in a hand, lowered and raised: (file name, model). `texture` is its picture.
pub fn java_models(name: &str, texture: &str) -> [(String, serde_json::Value); 2] {
    let elements: Vec<serde_json::Value> = BOXES
        .iter()
        .map(|&(from, to, [u, v])| {
            let [w, h, d] = [0, 1, 2].map(|i| to[i] - from[i]);
            // How the game unfolds a box on a picture: the sides in one row under top and
            // bottom. (Its model stands on its head and looks the other way, an item model not.)
            let faces = [
                ("up", [d, 0, d + w, d]),
                ("down", [d + w, d, d + w + w, 0]),
                ("west", [0, d, d, d + h]),
                ("south", [d, d, d + w, d + h]),
                ("east", [d + w, d, d + w + d, d + h]),
                ("north", [d + w + d, d, 2 * (d + w), d + h]),
            ];
            let faces: serde_json::Map<String, serde_json::Value> = faces
                .iter()
                .map(|(side, [a, b, c, e])| {
                    let uv = [u + a, v + b, u + c, v + e].map(|n| n as f32 / 4.0);
                    (side.to_string(), serde_json::json!({ "uv": uv, "texture": "#shield" }))
                })
                .collect();
            serde_json::json!({ "from": from, "to": to, "faces": faces })
        })
        .collect();
    [("", "shield"), ("_up", "shield_blocking")].map(|(end, parent)| {
        let mut model = serde_json::json!({
            "parent": format!("minecraft:item/{parent}"),
            "textures": { "shield": texture, "particle": texture },
            "elements": elements,
        });
        if end == "_up" {
            model["display"] = RAISED
                .iter()
                .map(|(hand, at)| {
                    (hand.to_string(), serde_json::json!({ "rotation": [-50.489, 71.067, 123.38], "translation": at, "scale": [1.25, 1.25, 1.25] }))
                })
                .collect::<serde_json::Map<_, _>>()
                .into();
        }
        (format!("{name}{end}"), model)
    })
}

/// The Bedrock attachable that draws it on the arm. The game's own animations for its shield
/// want to know where to hold it (these numbers), and whether it is up in this hand.
pub fn bedrock_attachable(id: &str, texture: &str) -> serde_json::Value {
    let in_hand = |hand: &str| format!("query.is_item_name_any('slot.weapon.{hand}', '{id}')");
    let place = |hand: &str, at: [f32; 6]| {
        let names = ["pos_x", "pos_y", "pos_z", "rot_x", "rot_y", "rot_z"];
        names.iter().zip(at).map(|(n, v)| format!("variable.{hand}_first_person_{n} = {v:.1};")).collect::<Vec<_>>()
    };
    let mut start = place("main_hand", [5.3, 26.0, 0.4, 91.0, 65.0, -43.0]);
    start.extend(place("off_hand", [-13.5, -5.8, 5.1, 1.0, 176.0, -2.5]));
    start.push("variable.off_hand_first_person_with_bow_pos_z = -25.0;".into());
    let mut animations = serde_json::Map::new();
    animations.insert("wield".into(), "controller.animation.shield.wield".into());
    for (name, file) in [
        ("wield_main_hand_first_person", "wield_main_hand_first_person"),
        ("wield_off_hand_first_person", "wield_off_hand_first_person"),
        ("wield_first_person_block", "wield_first_person_blocking"),
        ("wield_main_hand_first_person_block", "wield_main_hand_first_person_blocking"),
        ("wield_off_hand_first_person_block", "wield_off_hand_first_person_blocking"),
        ("wield_third_person", "wield_third_person"),
    ] {
        animations.insert(name.into(), format!("animation.shield.{file}").into());
    }
    serde_json::json!({
        "format_version": "1.10.0",
        "minecraft:attachable": {
            "description": {
                "identifier": id,
                "materials": { "default": "entity_alphatest", "enchanted": "entity_alphatest_glint" },
                "textures": { "default": texture, "enchanted": "textures/misc/enchanted_item_glint" },
                "geometry": { "default": "geometry.shield" },
                "animations": animations,
                "scripts": {
                    "initialize": start,
                    "pre_animation": [
                        format!("variable.is_blocking_main_hand = query.blocking && !{} && {};", in_hand("offhand"), in_hand("mainhand")),
                        format!("variable.is_blocking_off_hand = query.blocking && {};", in_hand("offhand")),
                        "variable.is_using_bow = (query.get_equipped_item_name == 'bow') && (query.main_hand_item_use_duration > 0.0f);",
                    ],
                    "animate": ["wield"],
                },
                "render_controllers": ["controller.render.item_default"],
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::content::tests::png;

    fn spec() -> ShieldSpec {
        ShieldSpec { texture: png(64, [200, 30, 60, 255]), durability: None, delay: 5, arc: 180, stops: 1.0, disabled: 100 }
    }

    /// One with vanilla's numbers is told to clients as vanilla's shield is.
    #[test]
    fn a_shield_is_told_as_vanillas_is() {
        let wire = |name: &str, t: &Tag| {
            let mut b = Vec::new();
            assert!(crate::game::item::encode_component(name, t, &mut b), "{name}: {t:?}");
            b
        };
        for (name, own) in Shield::of(&spec()).java() {
            assert_eq!(wire(name, &own), wire(name, &crate::game::item_defaults::get(vanilla(), name).unwrap()), "{name}");
        }
        let small = Shield::of(&ShieldSpec { delay: 10, arc: 90, stops: 0.5, disabled: 0, ..spec() });
        assert_eq!((small.half(), small.disable_scale()), (45.0, 0.0));
    }

    #[test]
    fn shields_are_checked() {
        assert_eq!(problem(&spec()), None);
        for (bad, what) in [
            (ShieldSpec { durability: Some(0), ..spec() }, "durability"),
            (ShieldSpec { delay: 1201, ..spec() }, "ticks"),
            (ShieldSpec { disabled: 1201, ..spec() }, "ticks"),
            (ShieldSpec { arc: 0, ..spec() }, "degrees"),
            (ShieldSpec { arc: 361, ..spec() }, "degrees"),
            (ShieldSpec { stops: 1.1, ..spec() }, "share"),
            (ShieldSpec { stops: f32::NAN, ..spec() }, "share"),
            (ShieldSpec { texture: png(16, [0; 4]), ..spec() }, "16x16"),
            (ShieldSpec { texture: b"no".to_vec(), ..spec() }, "PNG"),
        ] {
            assert!(problem(&bad).is_some_and(|w| w.contains(what)), "{what}");
        }
    }

    /// Every side of both boxes has its own part of the picture, as large as the side is.
    #[test]
    fn the_model_unfolds_on_the_picture() {
        let [(low, model), (up, raised)] = java_models("ruby", "gems:item/shield/ruby");
        assert_eq!(
            (low.as_str(), up.as_str(), &model["parent"], &raised["parent"]),
            ("ruby", "ruby_up", &"minecraft:item/shield".into(), &"minecraft:item/shield_blocking".into())
        );
        assert_eq!(model["elements"], raised["elements"]);
        assert!(model.get("display").is_none());
        let mut used = std::collections::HashSet::new();
        for e in model["elements"].as_array().unwrap() {
            let at = |k: &str, i: usize| e[k][i].as_i64().unwrap() as i32;
            let [w, h, d] = [0, 1, 2].map(|i| at("to", i) - at("from", i));
            for (side, size) in [("up", (w, d)), ("down", (w, d)), ("north", (w, h)), ("south", (w, h)), ("east", (d, h)), ("west", (d, h))] {
                let uv: Vec<i32> = e["faces"][side]["uv"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 4.0) as i32).collect();
                assert_eq!(((uv[2] - uv[0]).abs(), (uv[3] - uv[1]).abs()), size, "{side}");
                for x in uv[0].min(uv[2])..uv[0].max(uv[2]) {
                    for y in uv[1].min(uv[3])..uv[1].max(uv[3]) {
                        assert!(used.insert((x, y)), "{side} shares ({x}, {y})");
                    }
                }
            }
        }
        // Plate and handle, as much as the game's own picture holds.
        assert_eq!(used.len(), 2 * (12 * 22 + 12 + 22) + 2 * (2 * 6 + 2 * 6 + 6 * 6));
    }

    /// Raised, it is in its holder's view where vanilla's is: level with it but for 5 degrees, its
    /// face ahead, after the game tilted it as a parrying sword (`ItemUseAnimation.BLOCK`).
    #[test]
    fn a_raised_shield_is_held_up_and_not_tilted() {
        type M = [[f64; 3]; 3];
        let turn = |axis: usize, degrees: f64| -> M {
            let (s, c) = degrees.to_radians().sin_cos();
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let mut m = [[0.0; 3]; 3];
            m[axis][axis] = 1.0;
            (m[a][a], m[a][b], m[b][a], m[b][b]) = (c, -s, s, c);
            m
        };
        let mul = |x: M, y: M| -> M { std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| x[i][k] * y[k][j]).sum())) };
        let [_, (_, raised)] = java_models("ruby", "gems:item/shield/ruby");
        for (hand, side) in [("firstperson_righthand", 1.0), ("firstperson_lefthand", -1.0)] {
            let of = |k: &str, i: usize| raised["display"][hand][k][i].as_f64().unwrap();
            let sword = mul(mul(turn(0, -102.25), turn(1, side * 13.365)), turn(2, side * 78.05));
            let own = mul(mul(turn(0, of("rotation", 0)), turn(1, side * of("rotation", 1))), turn(2, side * of("rotation", 2)));
            let held = mul(sword, own);
            let wanted = mul(turn(1, 180.0), turn(2, side * -5.0));
            for (a, b) in held.iter().flatten().zip(wanted.iter().flatten()) {
                assert!((a - b).abs() < 1.0e-4, "{hand}: {held:?}");
            }
            let at = [side * of("translation", 0), of("translation", 1), of("translation", 2)];
            let place: [f64; 3] = std::array::from_fn(|i| [-0.14142136 * side, 0.08, 0.14142136][i] * 16.0 + (0..3).map(|k| sword[i][k] * at[k]).sum::<f64>());
            assert!(place[0] < 0.0 && (3.0..5.1).contains(&place[1]) && (place[2] + 11.0).abs() < 0.01, "{hand}: {place:?}");
        }
    }
}
