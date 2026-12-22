//! What Bedrock clients know about cameras and controller aim assist: the presets Mojang's
//! server tells every player (1.26.71). Nothing here moves a camera; an instruction can only
//! name a preset the client was told of.

use super::packets::BedrockPut;
use crate::net::buf::Put;

/// A camera preset, as far as Mojang's differ.
#[derive(Default)]
struct Preset {
    name: &'static str,
    /// A camera that stands free starts at the origin, looking south.
    free: bool,
    /// One that keeps its distance from the player: no offsets, and the distance if it says.
    boom: bool,
    radius: Option<f32>,
}

const fn preset(name: &'static str) -> Preset {
    Preset { name, free: false, boom: false, radius: None }
}

const PRESETS: [Preset; 6] = [
    preset("minecraft:first_person"),
    Preset { boom: true, ..preset("minecraft:fixed_boom") },
    Preset { boom: true, radius: Some(10.0), ..preset("minecraft:follow_orbit") },
    Preset { free: true, ..preset("minecraft:free") },
    preset("minecraft:third_person"),
    preset("minecraft:third_person_front"),
];

/// The body of CameraPresets.
pub fn presets(b: &mut Vec<u8>) {
    b.uvar(PRESETS.len() as u32);
    for p in PRESETS {
        b.str(p.name);
        b.str(""); // parent
        for _ in 0..5 {
            // Where it stands (x, y, z) and looks (pitch, yaw).
            b.bool(p.free);
            if p.free {
                b.f32_le(0.0);
            }
        }
        // Rotation speed, snap to target, the limits of its turning, keep targeting, tracking
        // radius.
        b.bytes(&[0; 6]);
        b.bool(p.boom);
        if p.boom {
            b.bytes(&[0; 8]); // view offset
        }
        b.bool(p.boom);
        if p.boom {
            b.vec3(0.0, 0.0, 0.0); // entity offset
        }
        b.bool(p.radius.is_some());
        if let Some(r) = p.radius {
            b.f32_le(r);
        }
        // Yaw limits, where the player listens from, player effects, aim assist, controls.
        b.bytes(&[0; 6]);
        b.bool(true); // takes over the rotation it starts from
        b.bool(false); // no rotation of its own to start from
    }
}

/// What aim assist goes for with a kind of thing in the hand: blocks it prefers (all with the
/// same priority), and the priority of everything else.
struct Category {
    name: &'static str,
    blocks: &'static [&'static str],
    others: Option<i32>,
}

const PREFERRED: i32 = 60;
const CATEGORIES: [Category; 3] = [
    Category { name: "minecraft:bucket", blocks: &["cauldron", "lava", "water"], others: Some(30) },
    Category {
        name: "minecraft:empty_hand",
        blocks: &["oak_log", "birch_log", "spruce_log", "jungle_log", "acacia_log", "dark_oak_log", "mangrove_log", "cherry_log"],
        others: Some(30),
    },
    Category { name: "minecraft:default", blocks: &["lever", "oak_button", "birch_button", "spruce_button", "dark_oak_button"], others: None },
];

/// What aims at water and lava too.
const LIQUIDS: [&str; 19] = [
    "bucket",
    "oak_boat",
    "birch_boat",
    "spruce_boat",
    "jungle_boat",
    "acacia_boat",
    "dark_oak_boat",
    "mangrove_boat",
    "cherry_boat",
    "bamboo_raft",
    "oak_chest_boat",
    "birch_chest_boat",
    "spruce_chest_boat",
    "jungle_chest_boat",
    "acacia_chest_boat",
    "dark_oak_chest_boat",
    "mangrove_chest_boat",
    "cherry_chest_boat",
    "bamboo_chest_raft",
];

/// The body of CameraAimAssistPresets.
pub fn aim_assist(b: &mut Vec<u8>) {
    let list = |b: &mut Vec<u8>, l: &[&str]| {
        b.uvar(l.len() as u32);
        l.iter().for_each(|n| b.str(&format!("minecraft:{n}")));
    };
    b.uvar(CATEGORIES.len() as u32);
    for c in CATEGORIES {
        b.str(c.name);
        b.uvar(0); // entities
        b.uvar(c.blocks.len() as u32);
        for n in c.blocks {
            b.str(&format!("minecraft:{n}"));
            b.i32_le(PREFERRED);
        }
        b.uvar(0); // block tags
        b.uvar(0); // entity families
        for _ in 0..2 {
            // Other entities, other blocks.
            b.bool(c.others.is_some());
            if let Some(p) = c.others {
                b.i32_le(p);
            }
        }
    }
    b.uvar(1);
    b.str("minecraft:aim_assist_default");
    list(b, &["bedrock"]); // never these blocks
    list(b, &["arrow"]); // nor these entities
    b.uvar(0); // nor blocks with a tag
    b.uvar(0); // nor families
    list(b, &LIQUIDS);
    b.uvar(1);
    b.str("minecraft:bucket"); // the item
    b.str("minecraft:bucket"); // its category
    b.bool(true);
    b.str("minecraft:default");
    b.bool(true);
    b.str("minecraft:empty_hand");
    b.u8(1); // these are to be added
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As long as Mojang's own packets (which tools/bedrock_diff compares field by field).
    #[test]
    fn as_long_as_mojangs() {
        let (mut p, mut a) = (Vec::new(), Vec::new());
        presets(&mut p);
        aim_assist(&mut a);
        assert_eq!((p.len(), a.len()), (337, 1096));
    }
}
