//! Land that plugins put back as it was the first time (`plugin_renew.rs`). (Which dimensions there
//! are holds for the whole process, so each test has one of its own.)

use super::commands::start_packs::own_process;
use super::redstone_tests::{TestSim, sim_of};
use super::*;
use crate::plugin::{self as pl, AreaPlacing, BlockArea, BlockPos, ChunkPos as Chunk, Dimension, Host, TemplateMirror, TemplateTurn};
use crate::world::{GenOptions, World};
use std::collections::BTreeMap;

fn place(d: Dimension, x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: d, x, y, z }
}

/// Have the chunks between two blocks there.
fn hold(s: &mut Sim, a: BlockPos, b: BlockPos) {
    let chunks: Vec<Chunk> = (a.x >> 4..=b.x >> 4).flat_map(|x| (a.z >> 4..=b.z >> 4).map(move |z| Chunk { dimension: a.dimension, x, z })).collect();
    s.hold_chunks("dig", &chunks).unwrap();
    until(s, |s| s.plugins.awaited.is_empty());
}

fn until(s: &mut Sim, done: impl Fn(&Sim) -> bool) {
    let since = std::time::Instant::now();
    while !done(s) {
        assert!(since.elapsed().as_secs() < 120, "it does not come");
        s.run_tick();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Fill a box with one block, and nothing hears of it.
fn fill(s: &mut Sim, a: BlockPos, b: BlockPos, block: &str) {
    let [width, height, depth] = [b.x - a.x + 1, b.y - a.y + 1, b.z - a.z + 1].map(|n| n as u32);
    let area = BlockArea { width, height, depth, palette: vec![block.into()], blocks: vec![0; (width * height * depth) as usize], data: Vec::new() };
    s.set_blocks(a, &area, AreaPlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, updates: false }).unwrap();
}

/// What is different in two looks at the same place, and how often.
fn others<'a>(a: &'a BlockArea, b: &'a BlockArea) -> BTreeMap<(&'a str, &'a str), usize> {
    let mut all = BTreeMap::new();
    for (i, j) in a.blocks.iter().zip(&b.blocks) {
        let (i, j) = (a.palette[*i as usize].as_str(), b.palette[*j as usize].as_str());
        if i != j {
            *all.entry((i, j)).or_default() += 1;
        }
    }
    all
}

fn renew(s: &mut Sim, a: BlockPos, b: BlockPos, entities: bool) {
    s.renew_land("dig", a, b, entities).unwrap();
    until(s, |s| s.plugins.renewals.is_empty());
}

#[test]
fn land_comes_back_as_it_was() {
    let Some(dir) = own_process(module_path!(), "land_comes_back_as_it_was") else { return };
    let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
    let mut s: TestSim = sim_of(World::open_with(&dir, 1, 256, &opts).unwrap(), dir.join("none"));
    Host::run_command(&mut *s, "tick freeze");
    let d = Dimension::Overworld;
    let (low, high) = (place(d, 0, -64, 0), place(d, 47, 319, 47));
    hold(&mut s, low, high);
    let first = s.read_blocks(low, high).unwrap();
    assert!(first.palette.len() > 20, "{:?}", first.palette);
    // Not whole chunks, and not all of their height.
    let (a, b) = (place(d, 5, -60, 3), place(d, 40, 200, 37));
    fill(&mut s, a, b, "minecraft:air");
    fill(&mut s, place(d, 20, 100, 20), place(d, 22, 102, 22), "minecraft:gold_block");
    fill(&mut s, place(d, 41, 100, 20), place(d, 41, 102, 22), "minecraft:gold_block");
    assert!(others(&first, &s.read_blocks(low, high).unwrap()).values().sum::<usize>() > 100_000);
    assert_eq!(s.renew_land("dig", a, place(Dimension::Nether, 0, 0, 0), false), Err("the corners are in two dimensions".into()));
    assert_eq!(s.renew_land("dig", a, place(d, 0, 320, 0), false), Err("outside the world".into()));
    assert!(s.renew_land("dig", a, place(d, 600, 0, 600), false).unwrap_err().contains("too many"));
    renew(&mut s, a, b, false);
    let now = s.read_blocks(low, high).unwrap();
    let mut left = others(&first, &now);
    assert_eq!(left.remove(&("minecraft:air", "minecraft:gold_block")), Some(9), "what is outside of it stays");
    // Which of two chunks was the first to put its plants into the other is up to the threads. There is
    // a cave full of moss here, so that makes some hundred blocks, of more than 100,000.
    assert!(left.values().sum::<usize>() < 2_500, "{left:?}");
    assert_eq!(first.data.len(), now.data.len());
}

/// A village: its houses with what is in them, its people, and what a place in it says.
#[test]
fn a_village_comes_back_with_its_people() {
    let Some(dir) = own_process(module_path!(), "a_village_comes_back_with_its_people") else { return };
    let mut s = sim_of(World::open_with(&dir, 1, 256, &GenOptions { structures: true, ..GenOptions::flat() }).unwrap(), dir.join("none"));
    s.run_tick(); // (Only the chunks that are held have their people then, not those around them.)
    Host::run_command(&mut *s, "tick freeze");
    let d = Dimension::Overworld;
    let find = s.find_place(place(d, 8, 80, 8), pl::PlaceKind::Structure, "#minecraft:village").unwrap();
    let village = std::thread::spawn(find).join().unwrap().expect("a village");
    let [x, z] = [village.pos.x >> 4 << 4, village.pos.z >> 4 << 4];
    let (low, high) = (place(d, x - 32, -64, z - 32), place(d, x + 47, 40, z + 47));
    hold(&mut s, low, high);
    // What it says of itself: from the first block that is no ground.
    let first = s.read_blocks(low, high).unwrap();
    let path = first.palette.iter().position(|b| b == "minecraft:dirt_path").expect("a street") as u16;
    let i = first.blocks.iter().position(|&b| b == path).unwrap() as i32;
    let street = place(d, low.x + i % 80, low.y + i / 6400, low.z + i / 80 % 80);
    assert_eq!(s.get_block(street), "minecraft:dirt_path");
    let [there] = &s.structures_at(street)[..] else { panic!("one structure") };
    assert_eq!((there.id.as_str(), there.in_piece), (village.id.as_str(), true));
    assert!(there.low.x <= street.x && street.x <= there.high.x && there.low.y <= street.y, "{there:?}");
    assert!(s.structures_at(BlockPos { y: 200, ..street }).is_empty());
    // Everything is looted and gone, but its people live on.
    let people = |s: &mut Sim| Host::entities(&mut *s, d).iter().filter(|e| e.kind == "minecraft:villager").count();
    let lived = people(&mut s);
    assert!(lived > 0 && !first.data.is_empty(), "{lived} live there");
    fill(&mut s, low, high, "minecraft:air");
    assert!(s.read_blocks(low, high).unwrap().data.is_empty());
    renew(&mut s, low, high, false);
    let now = s.read_blocks(low, high).unwrap();
    // (But for flowers and grass: which of two chunks was the first to put some into the other is up to
    // the threads.)
    let plant = |b: &str| {
        let r = crate::data::blocks::registry();
        let flower = |b: u16| crate::data::items::tags().block("flowers").unwrap().contains(r.block_index(b));
        b == "minecraft:air" || b.ends_with("_grass") || r.block(b).is_some_and(|b| flower(b.default))
    };
    let mut left = others(&first, &now);
    left.retain(|(a, b), _| !plant(a) || !plant(b));
    assert_eq!(left, BTreeMap::new());
    assert_eq!(first.data, now.data, "and what is in the chests");
    assert_eq!(people(&mut s), lived);
    renew(&mut s, low, high, true);
    assert_eq!(people(&mut s), lived * 2, "as many as came with it");
    // Where nobody ever was there is nothing to do.
    s.renew_land("dig", place(d, 9000, 0, 9000), place(d, 9100, 0, 9100), true).unwrap();
    assert!(s.plugins.renewals[0].left.is_empty());
}
