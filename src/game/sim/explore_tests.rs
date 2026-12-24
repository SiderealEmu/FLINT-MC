//! Explorer and treasure maps (explore.rs). The expected targets and map pixels come from a
//! vanilla 26.4.1 server on the same seed (12345), given the same requests in the same order
//! with `/loot spawn` from its console (whose position, the loot's origin, is the world
//! spawn 96 145 -32); its saved map files' colours are compared by CRC-32.

/// Where vanilla's console stands in a new seed 12345 world.
const SPAWN: [f64; 3] = [96.0, 145.0, -32.0];

use crate::world::worldgen::structure::named as structures_of;
use super::*;
use crate::game::loot::{self, ExploreMap};
use crate::world::GenOptions;
use crate::world::worldgen::structure;
use serde_json::json;

fn open(dir: &std::path::Path) -> Sim {
    let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
    let world = World::open_with(dir, 1, 256, &opts).unwrap();
    Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default())
}

fn fresh_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("flint-explore-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn def(id: &str) -> usize {
    structure::registry().def(id).unwrap()
}

/// A map's target (x, z), or None when nothing was found.
fn target(t: &mut Sim, destination: &str, origin: [f64; 3], zoom: u8, radius: i32, skip: bool) -> Option<(i32, i32)> {
    t.explore_map(&ExploreMap { destination: &json!(destination), zoom, radius, skip_known: skip, origin }).map(|(_, at)| (at[0], at[2]))
}

/// The map's centre, scale, colour CRC-32 and painted pixel count.
fn picture(t: &mut Sim, id: i32) -> ([i32; 2], u8, u32, usize) {
    let data = t.maps.get(id).unwrap();
    let mut crc = flate2::Crc::new();
    crc.update(&data.colors);
    (data.center, data.scale, crc.sum(), data.colors.iter().filter(|&&c| c != 0).count())
}

#[test]
fn destinations_expand_their_tags() {
    assert_eq!(structures_of(&json!("#minecraft:on_treasure_maps")), vec![def("buried_treasure")]);
    assert_eq!(structures_of(&json!("#minecraft:on_woodland_mansion_maps")), vec![def("mansion")]);
    assert_eq!(structures_of(&json!("minecraft:monument")), vec![def("monument")]);
    assert!(structures_of(&json!("#minecraft:no_such_tag")).is_empty());
}

#[test]
fn treasure_maps_lead_where_vanilla_maps_do_and_claim_their_treasure() {
    let dir = fresh_dir("treasure");
    let mut t = open(&dir);
    let o = SPAWN;
    // The shipwreck map chest: a buried treasure map (zoom 1) centred on the treasure's map
    // square, with a red X on it, and a biome preview drawn as vanilla draws it.
    let rolled = {
        let sim = std::cell::RefCell::new(&mut t);
        let explore = |req: &ExploreMap| sim.borrow_mut().explore_map(req);
        let ctx = loot::Ctx { origin: Some(o), explore: Some(&explore), ..Default::default() };
        loot::roll("chests/shipwreck_map", &ctx)
    };
    let map_item = crate::data::items::item_id("buried_treasure_map").unwrap();
    let m = rolled.iter().find(|s| s.id == map_item).expect("a treasure map");
    let id = m.component("map_id").and_then(|t| t.as_i64()).expect("a map id") as i32;
    let deco = m.component("map_decorations").and_then(|t| t.as_compound()).and_then(|c| c.compound("+")).expect("the target decoration");
    assert_eq!(deco.str("type"), Some("minecraft:red_x"));
    assert_eq!((deco.float("x"), deco.float("z"), deco.float("rotation")), (Some(761.0), Some(409.0), Some(180.0)));
    assert_eq!(picture(&mut t, id), ([832, 320], 1, 993554946, 4281), "vanilla's pixels");

    // Shipwreck maps don't skip known treasure, so they don't claim it either. Maps that
    // skip claim what they find: the next one leads further, or nowhere within the radius.
    let start = ChunkPos { x: 47, z: 25 };
    let bt = def("buried_treasure");
    assert_eq!(t.world.start_references(start, bt), Some(0));
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 50, true), Some((761, 409)));
    assert_eq!(t.world.start_references(start, bt), Some(1));
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 50, true), None);
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 100, true), Some((1049, 857)));
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 100, true), Some((1113, 537)));
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 50, false), Some((761, 409)));

    // The claims outlive a restart (the chunks are not generated: the world saves them).
    t.world.save_all();
    t.world.stop_generation();
    drop(t);
    let mut t = open(&dir);
    assert_eq!(t.world.start_references(start, bt), Some(1));
    assert_eq!(target(&mut t, "#minecraft:on_treasure_maps", o, 1, 100, true), Some((745, 1033)));
    // Once the chunk generates, its saved start carries the count; reaching other chunks
    // adds nothing (vanilla counts maps only).
    t.world.get_block(761, 0, 409);
    t.world.get_block(761 + 16, 0, 409);
    assert_eq!(t.world.start_references(start, bt), Some(1));
    let saved = t.world.read_chunk(start, |c| {
        c.extra.see().compound("structures").and_then(|s| s.compound("starts")).and_then(|s| s.compound("minecraft:buried_treasure")).cloned()
    });
    assert_eq!(saved.and_then(|s| s.int("references")), Some(1));
    t.world.stop_generation();
    drop(t);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explorer_maps_skip_the_structure_they_are_found_in() {
    let dir = fresh_dir("camp");
    let mut t = open(&dir);
    // A plains village map (zoom 2).
    let (id, at) =
        t.explore_map(&ExploreMap { destination: &json!("#minecraft:on_plains_village_maps"), zoom: 2, radius: 100, skip_known: true, origin: SPAWN }).unwrap();
    assert_eq!((at[0], at[2]), (-144, -832));
    assert_eq!(picture(&mut t, id), ([-320, -832], 2, 1259865092, 2824), "vanilla's pixels");
    // A camp chest's map: the camp it stands in is claimed first, so the map leads to the
    // next camp; a map that doesn't skip leads to this one.
    let camp = def("abandoned_camp_swamp");
    let (g, store) = (t.world.generator().unwrap(), t.world.structure_store().unwrap());
    let start = store.start_of(g, -11, 130, camp).expect("the camp nearest 0 0 starts in chunk -11 130");
    let bb = {
        let s = start.lock().unwrap();
        s.pieces[0].bb().clone()
    };
    let inside = [(bb.min_x + bb.max_x) as f64 / 2.0, (bb.min_y + bb.max_y) as f64 / 2.0, (bb.min_z + bb.max_z) as f64 / 2.0];
    let dest = "#minecraft:on_abandoned_camp_swamp";
    assert_eq!(target(&mut t, dest, inside, 2, 100, true), Some((64, 2496)));
    let (id, at) = t.explore_map(&ExploreMap { destination: &json!(dest), zoom: 2, radius: 100, skip_known: false, origin: inside }).unwrap();
    assert_eq!((at[0], at[2]), (-176, 2080));
    assert_eq!(picture(&mut t, id), ([-320, 2240], 2, 2691962626, 4711), "vanilla's pixels");
    t.world.stop_generation();
    drop(t);
    let _ = std::fs::remove_dir_all(&dir);
}
