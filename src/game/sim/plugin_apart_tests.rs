//! Plugins' blocks that Java's game has no state left for, which an entity shows its players
//! (`java::conn::apart`). On the flat test world (grass top at y = -61).

use super::redstone_tests::{TestSim, sim, st};
use super::update::fl;
use super::*;
use crate::data::blocks::registry;
use crate::data::java_blocks::{apart_table, is_apart, is_known_by_look, shown, shown_moving};
use crate::game::mirage::Mirages;
use crate::game::mob::decor::moving;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::java::conn::apart::{Look, drawn_in};
use crate::net::buf::Reader;
use crate::plugin::{self as pl, Host, content};

/// The block with a turn: 0 to the north, then south, west, east.
fn state(name: &str, way: u16) -> u16 {
    registry().block(name).unwrap().base + way
}

fn drawn(s: &TestSim, mirages: &Mirages) -> Vec<([i32; 3], u16, [i32; 3])> {
    drawn_in(&s.world, mirages, ChunkPos { x: 0, z: 0 }, apart_table().unwrap()).into_iter().map(|(pos, Look { state, from })| (pos, state, from)).collect()
}

fn read_floats<const N: usize>(r: &mut Reader) -> [f32; N] {
    std::array::from_fn(|_| r.f32_be().unwrap())
}

#[test]
fn blocks_past_the_last_state_are_shown_by_entities() {
    let Some(_) = commands::start_packs::own_process(module_path!(), "blocks_past_the_last_state_are_shown_by_entities") else { return };
    content::tests::install_too_many();
    let (machine, window) = (state("m:machine", 0), state("m:window", 3));
    // The blocks with one look each have found a state, those with four have not, and are all sent
    // as the same one.
    assert!((0..1322).all(|i| !is_apart(state(&format!("m:s{i:04}"), 0))));
    assert!(is_apart(machine) && is_apart(window) && !is_known_by_look(machine) && is_known_by_look(state("m:s0000", 0)));
    assert_eq!((shown(machine), shown(machine + 1)), (shown(machine + 2), shown(machine + 3)));
    assert_eq!((registry().block_of(shown(machine)).name, shown_moving(machine)), ("note_block", st("stone", &[])));
    assert!(registry().block_of(shown(window)).name.ends_with("_leaves"));

    let mut s = sim("apart");
    let here = [5, -59, 5];
    let mut mirages = Mirages::default();
    assert_eq!(drawn(&s, &mirages), []);
    s.set_block_flags(here, machine, fl::ALL);
    // Its entity stands above it, where there is light, or beside it; one that others shut in has none.
    assert_eq!(drawn(&s, &mirages), [(here, machine, [0, 1, 0])]);
    let stone = st("stone", &[]);
    s.set_block_flags([5, -58, 5], stone, fl::ALL);
    assert_eq!(drawn(&s, &mirages), [(here, machine, [0, 0, -1])]);
    for p in [[5, -59, 4], [5, -59, 6], [4, -59, 5], [6, -59, 5]] {
        s.set_block_flags(p, stone, fl::ALL);
    }
    assert_eq!(drawn(&s, &mirages), [(here, machine, [0, -1, 0])]);
    s.set_block_flags([5, -60, 5], machine + 1, fl::ALL);
    assert_eq!(drawn(&s, &mirages), [([5, -60, 5], machine + 1, [0, 0, -1])], "one of them shuts in another");
    // Light reaches the one that is see-through where it is.
    s.set_block_flags([9, -59, 9], window, fl::ALL);
    assert_eq!(drawn(&s, &mirages)[1..], [([9, -59, 9], window, [0; 3])]);
    // What a plugin shows a player in place of the blocks counts, not the blocks.
    mirages.set([9, -59, 9], Some(stone));
    mirages.set([5, -58, 5], Some(0));
    mirages.set([12, -59, 5], Some(machine));
    assert_eq!(drawn(&s, &mirages), [([5, -60, 5], machine + 1, [0, 0, -1]), (here, machine, [0, 1, 0]), ([12, -59, 5], machine, [0, 1, 0])]);

    // What such an entity holds is in the pack.
    let all = content::get().unwrap();
    let (stack, turned) = all.look_apart(state("m:machine", 3)).unwrap();
    assert_eq!((stack.component("item_model").and_then(|t| t.as_str()), turned), (Some("m:look/machine"), (0, 90)));
    assert_eq!(all.looks.iter().filter(|look| !look.ends_with(|c: char| c.is_ascii_digit())).collect::<Vec<_>>(), ["m:look/machine", "m:look/window"]);
    let pack = crate::plugin::zip::read(&all.java.zip);
    let file = |name: &str| pack.iter().find(|(n, _)| n == name).map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap_or_else(|| panic!("no {name}"));
    assert!(file("assets/m/items/look/machine.json").contains("m:block/machine"));
    // Older clients know it by a number, of an item that has a tint if the look does.
    let then = |look: &str| {
        let (number, dyed) = all.look_number(look).unwrap();
        let item = if dyed { crate::plugin::earlier_pack::DYED } else { crate::data::items::ITEMS[stack.id as usize].name };
        let numbers: serde_json::Value = serde_json::from_str(&file(&format!("assets/minecraft/models/item/{item}.json"))).unwrap();
        numbers["overrides"].as_array().unwrap().iter().find(|o| o["predicate"]["custom_model_data"] == number).unwrap()["model"].clone()
    };
    assert_eq!((then("m:look/window"), then("flint:cracks/9")), ("m:block/window".into(), "flint:block/cracks/9".into()));
    // So are the cracks in it, which have the tint of its picture where the client knows of that.
    let cracks = all.cracks_apart(state("m:machine", 3), 4, true);
    let looks = |stack: &ItemStack| stack.component("item_model").and_then(|t| t.as_str()).map(str::to_string);
    assert_eq!(looks(&cracks).as_deref(), Some("flint:cracks/4"));
    assert!(cracks.component("custom_model_data").is_some() && all.cracks_apart(state("m:machine", 3), 4, false).component("custom_model_data").is_none());
    assert!(file("assets/flint/items/cracks/4.json").contains("flint:block/cracks/4"));
    assert!(file("assets/flint/models/block/cracks/4.json").contains("minecraft:block/destroy_stage_4"));
    let carrier = file("assets/minecraft/blockstates/note_block.json");
    assert_eq!(carrier.matches("flint:block/hollow").count(), 1);

    // Those of other shapes are held in all their ways: a door by its half and the way it is turned.
    let one = |name: &str, props: &[(&str, &str)]| {
        let s = props.iter().fold(registry().block(name).unwrap().default, |s, (k, v)| registry().with_prop(s, k, v));
        assert!(is_apart(s) && registry().block_of(shown(s)).name != "note_block", "{name}");
        let (stack, turned) = all.look_apart(s).unwrap();
        let look = stack.component("item_model").and_then(|t| t.as_str()).unwrap().to_string();
        let flags = stack.component("custom_model_data").and_then(|t| t.as_compound()).and_then(|c| c.get("flags").cloned());
        file(&format!("assets/m/items/{}.json", look.strip_prefix("m:").unwrap()));
        (look, turned, flags.map(|f| if let crate::nbt::Tag::ByteArray(b) = f { b } else { Vec::new() }).unwrap_or_default())
    };
    let door = [("half", "upper"), ("facing", "east"), ("hinge", "left"), ("open", "false")];
    assert_eq!(one("m:door12", &door), ("m:look/door_top_left/door12".into(), (0, 0), vec![]));
    assert_eq!(one("m:slab31", &[]), ("m:look/slab31".into(), (0, 0), vec![]));
    assert_eq!(one("m:chain05", &[("axis", "x")]), ("m:look/chain/chain05".into(), (90, 90), vec![]));
    // Stairs, walls and panes are held in pieces, which lie as they do in the world.
    let stairs = [("facing", "north"), ("half", "bottom"), ("shape", "straight")];
    assert_eq!(one("m:stairs05", &stairs), ("m:look/stairs05".into(), (0, 0), vec![1, 0, 1, 1, 0, 0, 0, 0, 0, 0]));
    assert_eq!(one("m:stairs05", &[("facing", "east"), ("half", "top")]).2, [0, 1, 0, 0, 0, 0, 0, 1, 0, 1]);
    assert_eq!(one("m:wall17", &[("up", "true"), ("east", "tall")]), ("m:look/wall17".into(), (0, 0), vec![1, 0, 0, 0, 1, 0, 0, 0, 0]));
    assert_eq!(one("m:pane05", &[("south", "true")]), ("m:look/pane_post/pane05".into(), (0, 0), vec![1, 0, 1, 0, 1, 1, 0, 0, 1]));
    // The bits that fly when one breaks are its item's where the client would take others, as it
    // does for all that is put together from parts.
    let bits = |name: &str| crate::game::particle::of_block(registry().block(name).unwrap().default).crumbs_of();
    use crate::game::particle::Of;
    assert!(!is_apart(registry().block("m:wall00").unwrap().default));
    assert!(["m:wall00", "m:pane00", "m:machine", "m:wall17"].iter().all(|n| matches!(bits(n), Some(Of::Item(_)))));
    assert!(["m:s0000", "m:door00", "minecraft:stone"].iter().all(|n| matches!(bits(n), Some(Of::Block(_)))));
    // The entity of such a block stands where the block does, and there is another one when it goes
    // on to something else.
    let wall = registry().block("m:wall17").unwrap().default;
    s.set_block_flags([1, -59, 12], wall, fl::ALL);
    let of_wall = |s: &TestSim| drawn(s, &Mirages::default()).into_iter().find(|(p, ..)| *p == [1, -59, 12]).unwrap();
    assert_eq!(of_wall(&s), ([1, -59, 12], wall, [0; 3]));
    s.set_block_flags([2, -59, 12], stone, fl::ALL);
    assert_eq!(registry().prop(of_wall(&s).1, "east"), Some("low"));

    // A block display of one is an item display to Java, that draws it at the same place.
    let like = "{block_state:\"m:machine\",transformation:{translation:[1f,2f,3f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}";
    let id = s.summon_nbt("block_display", [0.5, -50.0, 0.5], &super::plugins::parse_snbt(like).unwrap()).unwrap();
    let m = &s.mobs.list[&id];
    assert!(m.data.snapshot().apart);
    let mut b = Vec::new();
    assert!(crate::java::mobs::entity_data(&mut b, id, &m.data.snapshot(), 1 << meta::DISPLAY_TRANSLATION));
    let mut r = Reader::new(&b);
    assert_eq!((r.var().unwrap(), r.u8().unwrap(), r.var().unwrap()), (id, meta::DISPLAY_TRANSLATION, 39));
    assert_eq!(read_floats::<3>(&mut r), [2.0, 3.0, 4.0], "the middle of a block twice as large");
    assert_eq!((r.u8().unwrap(), r.var().unwrap()), (meta::DISPLAY_RIGHT_ROTATION, 40));
    assert_eq!(read_floats::<4>(&mut r).map(|v| v.abs()), [0.0, 1.0, 0.0, 0.0]);
    assert_eq!((r.u8().unwrap(), r.remaining()), (0xff, 0));

    // So is a part of a moving structure, and a new one where its block becomes another.
    let parts = [("m:machine", 0), ("minecraft:stone", 1)].map(|(b, x)| pl::StructureBlock { x, y: 0, z: 0, block: b.into() });
    let id = s.spawn_structure(&parts, pl::Location { dimension: pl::Dimension::Overworld, x: 3.5, y: -50.0, z: 3.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    let kinds = |s: &TestSim| {
        let mut out = Vec::new();
        moving::show_parts(&s.mobs.list[&id], &mut out);
        out.iter().map(|m| (m.ty, m.data.apart)).collect::<Vec<_>>()
    };
    assert_eq!(kinds(&s), [(ty::BLOCK_DISPLAY, true), (ty::BLOCK_DISPLAY, false)]);
}
