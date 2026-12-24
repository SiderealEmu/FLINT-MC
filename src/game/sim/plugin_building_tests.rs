//! Buildings that plugins copy, write as files, read again and put down (`plugin_buildings.rs`).

use super::plugins::state_string;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::{
    AreaPlacing, BlockPos, Building, BuildingEntity, BuildingFormat, Dimension, Host, TemplateMirror, TemplatePlacing, TemplateTurn, buildings,
};

fn at(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: Dimension::Overworld, x, y, z }
}

const QUIET: AreaPlacing = AreaPlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, updates: false };

/// A corner of a house: a wall with a frame on it, a chest with bread, stairs, somebody.
fn house(name: &str) -> (TestSim, Building) {
    let mut s = sim(name);
    for line in [
        "fill 20 -60 20 23 -60 22 oak_planks",
        "fill 20 -59 20 20 -58 22 bricks",
        "setblock 22 -59 21 chest[facing=south]{Items:[{Slot:4b,id:\"minecraft:bread\",count:3}]}",
        "setblock 23 -59 20 oak_stairs[facing=west,half=top]",
        "setblock 23 -59 22 lime_bed[facing=north,part=foot]",
        "setblock 23 -59 21 lime_bed[facing=north,part=head]",
        "setblock 21 -59 20 oak_sign[rotation=4]{front_text:{messages:[\"Hello\",\"\",\"\",\"\"]}}",
        "setblock 21 -59 22 player_head[rotation=5]",
        "summon item_frame 21 -59 21 {Facing:5b,Item:{id:\"minecraft:clock\",count:1},ItemRotation:3b}",
        "summon armor_stand 22.25 -59 22.5 {NoGravity:1b,CustomName:\"Bob\"}",
    ] {
        let out = s.console_command(line, false);
        assert!(!out.iter().any(|l| l.contains("Unknown") || l.contains("Expected")), "{line}: {out:?}");
    }
    let b = s.copy_building(at(23, -58, 22), at(20, -60, 20), true).unwrap();
    assert_eq!((b.area.width, b.area.height, b.area.depth, b.entities.len()), (4, 3, 3, 2));
    (s, b)
}

/// What stands in a box of the world with what is in it, and what lives there: its kind and place.
fn there(s: &mut TestSim, from: [i32; 3], size: [i32; 3]) -> (Vec<String>, Vec<(i32, [i32; 3])>) {
    let mut blocks = Vec::new();
    for y in 0..size[1] {
        for z in 0..size[2] {
            for x in 0..size[0] {
                let p = [from[0] + x, from[1] + y, from[2] + z];
                let data = s.block_data(at(p[0], p[1], p[2])).map_or(String::new(), |d| {
                    let Ok(crate::nbt::Tag::Compound(mut c)) = crate::command::snbt::parse_str(&d) else { panic!("bad data: {d}") };
                    // (A template rolls what a chest's loot will be.)
                    ["x", "y", "z", "LootTableSeed"].iter().for_each(|k| drop(c.remove(k)));
                    crate::command::snbt::to_snbt(&crate::nbt::Tag::Compound(c))
                });
                blocks.push(format!("{} {data}", state_string(s.world.get_block(p[0], p[1], p[2]))));
            }
        }
    }
    // (In 32nds of a block, since frames lie at the very edge.)
    let near = |m: &&Box<mob::Mob>| (0..3).all(|i| (from[i] as f64..(from[i] + size[i]) as f64).contains(&m.pos[i]));
    let mut living: Vec<(i32, [i32; 3])> =
        s.mobs.list.values().filter(near).map(|m| (m.ty as i32, std::array::from_fn(|i| ((m.pos[i] - from[i] as f64) * 32.0).round() as i32))).collect();
    living.sort_unstable();
    (blocks, living)
}

#[test]
fn a_building_goes_through_every_file_and_back_into_the_world() {
    let (mut s, b) = house("building_files");
    let (blocks, living) = there(&mut s, [20, -60, 20], [4, 3, 3]);
    assert_eq!(living.iter().map(|l| l.0).collect::<std::collections::BTreeSet<_>>(), [ty::ITEM_FRAME as i32, ty::ARMOR_STAND as i32].into());
    for (i, format) in [BuildingFormat::Structure, BuildingFormat::Schematic, BuildingFormat::Litematic, BuildingFormat::Bedrock].into_iter().enumerate() {
        let read = buildings::read(&buildings::write(&b, format).unwrap()).unwrap();
        assert!(read.unknown.is_empty());
        let to = [20 - 8 * (i as i32 + 1), -60, 20];
        assert_eq!(s.place_building(at(to[0], to[1], to[2]), &read, QUIET), Ok(12 + 6 + 6), "{format:?}");
        let (now, lives) = there(&mut s, to, [4, 3, 3]);
        let other: Vec<_> = now.iter().zip(&blocks).filter(|(a, b)| a != b).collect();
        assert!(other.is_empty(), "{format:?}: {other:?}");
        assert_eq!(lives, living, "{format:?}");
        let bread = s.block_data(at(to[0] + 2, to[1] + 1, to[2] + 1)).unwrap();
        assert!(bread.contains("minecraft:bread") && bread.contains("Slot:4b"), "{format:?}: {bread}");
        let frame = s.mobs.list.values().find(|m| m.ty == ty::ITEM_FRAME && m.pos[0] < (to[0] + 4) as f64).map(|m| m.id).unwrap();
        let frame = s.ent_nbt(frame).unwrap();
        assert_eq!(
            (frame.compound("Item").unwrap().str("id"), frame.int("ItemRotation"), frame.int("Facing")),
            (Some("minecraft:clock"), Some(3), Some(5)),
            "{format:?}"
        );
    }
}

/// Turned and mirrored it lies in the box it was put into, as the game's own templates do.
#[test]
fn buildings_turn_with_what_lives_in_them() {
    let (mut s, b) = house("building_turns");
    s.save_building("shop", "house", &b).unwrap();
    assert_eq!(buildings::of_template("shop:house").unwrap().area.blocks.len(), b.area.blocks.len());
    let mut nth = 0;
    for turn in [TemplateTurn::None, TemplateTurn::Right, TemplateTurn::Around, TemplateTurn::Left] {
        for mirror in [TemplateMirror::None, TemplateMirror::LeftRight, TemplateMirror::FrontBack] {
            let (x, z) = (-30 + nth % 6 * 7, -30 + nth / 6 * 16);
            nth += 1;
            let size = if matches!(turn, TemplateTurn::Right | TemplateTurn::Left) { [3, 3, 4] } else { [4, 3, 3] };
            s.place_building(at(x, -60, z), &b, AreaPlacing { turn, mirror, updates: false }).unwrap();
            // A template lies round its corner: to the other side when it is turned away.
            let away = |back: bool, long: i32| if back { long - 1 } else { 0 };
            let (dx, dz) = match turn {
                TemplateTurn::None => (matches!(mirror, TemplateMirror::FrontBack), matches!(mirror, TemplateMirror::LeftRight)),
                TemplateTurn::Right => (!matches!(mirror, TemplateMirror::LeftRight), matches!(mirror, TemplateMirror::FrontBack)),
                TemplateTurn::Around => (!matches!(mirror, TemplateMirror::FrontBack), !matches!(mirror, TemplateMirror::LeftRight)),
                TemplateTurn::Left => (matches!(mirror, TemplateMirror::LeftRight), !matches!(mirror, TemplateMirror::FrontBack)),
            };
            let corner = at(x + away(dx, size[0]), -60, z + 8 + away(dz, size[2]));
            s.place_template("shop:house", corner, TemplatePlacing { turn, mirror, integrity: 1.0, entities: true }).unwrap();
            let (mine, games) = (there(&mut s, [x, -60, z], size), there(&mut s, [x, -60, z + 8], size));
            assert_eq!(mine.1.len(), 2, "{turn:?} {mirror:?}");
            assert_eq!(mine, games, "{turn:?} {mirror:?}");
        }
    }
}

#[test]
fn what_is_no_building_is_refused() {
    let (mut s, b) = house("building_refused");
    assert!(buildings::read(b"PK\x03\x04 a zip").is_err());
    let not = |change: &dyn Fn(&mut Building)| {
        let mut b = b.clone();
        change(&mut b);
        b
    };
    let bad = [
        not(&|b| b.area.width = 5),
        not(&|b| b.area.palette[0] = "minecraft:cheese".into()),
        not(&|b| b.area.blocks[0] = 99),
        not(&|b| b.area.data.push((0, "{".into()))),
        not(&|b| b.area.data.push((99, "{}".into()))),
        not(&|b| b.entities.push(BuildingEntity { x: 0.0, y: 0.0, z: 0.0, data: "{Age:1}".into() })),
        not(&|b| b.entities.push(BuildingEntity { x: f64::NAN, y: 0.0, z: 0.0, data: "{id:\"cow\"}".into() })),
    ];
    let before = there(&mut s, [0, -60, 0], [4, 3, 3]);
    for (i, b) in bad.iter().enumerate() {
        assert!(buildings::write(b, BuildingFormat::Schematic).is_err(), "{i}");
        assert!(s.place_building(at(0, -60, 0), b, QUIET).is_err(), "{i}");
        assert!(s.save_building("shop", "bad", b).is_err(), "{i}");
    }
    assert_eq!(there(&mut s, [0, -60, 0], [4, 3, 3]), before);
    assert!(s.place_building(at(100_000, -60, 0), &b, QUIET).is_err());
    assert!(s.save_building("shop", "../b", &b).is_err() && buildings::of_template("shop:none").is_err());
    assert!(s.copy_building(at(0, -60, 0), at(100_000, -60, 0), true).is_err());
    assert_eq!(s.copy_building(at(20, -60, 20), at(23, -58, 22), false).unwrap().entities.len(), 0);
}
