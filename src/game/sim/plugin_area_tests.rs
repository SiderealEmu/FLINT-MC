//! Many blocks at once (`plugin_areas.rs`): what `set-blocks` does to the world is what the same
//! blocks one after the other do.

use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::{AreaPlacing, BlockArea, BlockPos, Dimension, Host, TemplateMirror, TemplateTurn};
use crate::world::chunk::HM_WORLD_SURFACE;

fn at(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: Dimension::Overworld, x, y, z }
}

const QUIET: AreaPlacing = AreaPlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, updates: false };

fn area(size: [u32; 3], palette: &[&str], block: impl Fn(u32, u32, u32) -> u16) -> BlockArea {
    let [width, height, depth] = size;
    let mut blocks = Vec::new();
    for y in 0..height {
        for z in 0..depth {
            blocks.extend((0..width).map(|x| block(x, y, z)));
        }
    }
    BlockArea { width, height, depth, palette: palette.iter().map(|p| p.to_string()).collect(), blocks, data: Vec::new() }
}

fn chunk(s: &TestSim, x: i32, z: i32) -> crate::world::chunk::Chunk {
    s.world.light_up();
    s.world.with_loaded_chunk(ChunkPos { x, z }, |c| c.clone()).unwrap()
}

/// Everything about two worlds' chunks is the same.
fn same(a: &TestSim, b: &TestSim, why: &str) {
    for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1)] {
        let (p, q) = (chunk(a, x, z), chunk(b, x, z));
        for (i, (s, t)) in p.sections.iter().zip(q.sections.iter()).enumerate() {
            assert!((0..4096).all(|k| s.blocks.get(k) == t.blocks.get(k)), "{why}: blocks of {x} {z}, section {i}");
            assert_eq!((s.non_air, s.fluids, s.ticking), (t.non_air, t.fluids, t.ticking), "{why}: counts of {x} {z}, section {i}");
        }
        assert_eq!(p.heightmaps, q.heightmaps, "{why}: heights of {x} {z}");
        for (l, (s, t)) in p.sky.iter().chain(p.block_light.iter()).zip(q.sky.iter().chain(q.block_light.iter())).enumerate() {
            assert_eq!(s.levels(), t.levels(), "{why}: light of {x} {z}, layer {l}");
        }
        assert_eq!(p.block_entities.keys().collect::<Vec<_>>(), q.block_entities.keys().collect::<Vec<_>>(), "{why}: block entities of {x} {z}");
    }
}

#[test]
fn many_blocks_are_as_good_as_one_after_the_other() {
    let names = [
        "",
        "air",
        "stone",
        "glowstone",
        "water",
        "oak_leaves",
        "chest[facing=west]",
        "oak_stairs[facing=east]",
        "lava",
        "bell",
        "torch",
        "andesite",
        "glass",
        "farmland",
    ];
    let blocks: Vec<Option<u16>> = names.iter().map(|n| (!n.is_empty()).then(|| plugins::block_input(n).unwrap().state)).collect();
    let (mut a, mut b) = (sim("area_a"), sim("area_b"));
    let mut rng = fastrand::Rng::with_seed(4);
    for round in 0..12 {
        // Rounds of everything, of a few blocks, of nothing but one.
        let kinds: Vec<u16> = match round % 3 {
            0 => (0..names.len() as u16).collect(),
            1 => (0..3).map(|_| rng.u16(0..names.len() as u16)).collect(),
            _ => vec![1 + rng.u16(0..3)],
        };
        let size = [rng.u32(1..36), rng.u32(1..40), rng.u32(1..30)];
        let from = [rng.i32(-9..4), rng.i32(-64..-30), rng.i32(-9..4)];
        let mut picks: Vec<u16> = Vec::new();
        picks.resize_with((size[0] * size[1] * size[2]) as usize, || kinds[rng.usize(0..kinds.len())]);
        let what = area(size, &names, |x, y, z| picks[(x + z * size[0] + y * size[0] * size[2]) as usize]);
        let n = a.set_blocks(at(from[0], from[1], from[2]), &what, QUIET).unwrap();
        let mut changed = 0;
        for (i, k) in picks.iter().enumerate() {
            let (i, w, d) = (i as i32, size[0] as i32, size[2] as i32);
            let p = [from[0] + i % w, from[1] + i / (w * d), from[2] + i / w % d];
            let Some(state) = blocks[*k as usize] else { continue };
            changed += b.place_input(&crate::command::args::BlockInput { state, props: Vec::new(), nbt: None }, p, true) as u32;
        }
        b.send_block_changes();
        assert_eq!(n, changed, "round {round}");
        same(&a, &b, &format!("round {round}, {size:?} at {from:?} of {kinds:?}"));
    }
    // Cave air stays air of its own beside other blocks, not where there is nothing.
    a.set_blocks(at(0, 100, 0), &area([2, 1, 1], &["stone", "cave_air"], |x, _, _| x as u16), QUIET).unwrap();
    assert_eq!(a.get_block(at(1, 100, 0)), "minecraft:cave_air");
    assert_eq!(a.set_blocks(at(0, 200, 0), &area([2, 1, 1], &["cave_air"], |_, _, _| 0), QUIET), Ok(0));
    a.set_blocks(at(0, 100, 0), &area([2, 1, 1], &["air"], |_, _, _| 0), QUIET).unwrap();
    // What was read is what is there, and going back is going back.
    let (from, to) = (at(-9, -64, -9), at(30, 20, 30));
    let before = a.read_blocks(from, to).unwrap();
    assert_eq!((before.width, before.height, before.depth), (40, 85, 40));
    let name = |s: &mut TestSim, x: u32, y: u32, z: u32| s.get_block(at(x as i32 - 9, y as i32 - 64, z as i32 - 9));
    for i in 0..500u32 {
        let (x, y, z) = (i * 7 % 40, i * 13 % 85, i * 11 % 40);
        let told = &before.palette[before.blocks[(x + z * 40 + y * 1600) as usize] as usize];
        assert_eq!(*told, name(&mut a, x, y, z), "{x} {y} {z}");
    }
    let gone = a.set_blocks(from, &area([40, 85, 40], &["air"], |_, _, _| 0), QUIET).unwrap();
    assert!(gone > 1000 && a.read_blocks(from, to).unwrap().palette == ["minecraft:air"]);
    assert_eq!(chunk(&a, 0, 0).top(HM_WORLD_SURFACE, 3, 3), -64);
    a.set_blocks(from, &before, QUIET).unwrap();
    same(&a, &b, "as before");
}

#[test]
fn areas_keep_what_chests_hold_and_turn() {
    let mut s = sim("area_turn");
    Host::set_block(&mut *s, at(2, -60, 2), "chest[facing=north]{Items:[{Slot:3b,id:\"minecraft:apple\",count:5}]}").unwrap();
    Host::set_block(&mut *s, at(3, -60, 2), "oak_stairs[facing=east]").unwrap();
    Host::set_block(&mut *s, at(2, -60, 4), "stone").unwrap();
    let a = s.read_blocks(at(3, -60, 2), at(2, -60, 4)).unwrap();
    assert_eq!((a.width, a.height, a.depth, a.data.len()), (2, 1, 3, 1));
    assert!(a.data[0].0 == 0 && a.data[0].1.contains("apple"), "{:?}", a.data);

    // A quarter to the right: what lay to the south lies to the west.
    let how = AreaPlacing { turn: TemplateTurn::Right, ..QUIET };
    assert_eq!(s.set_blocks(at(10, -50, 10), &a, how), Ok(3));
    assert!(s.get_block(at(12, -50, 10)).starts_with("minecraft:chest[facing=east"), "{}", s.get_block(at(12, -50, 10)));
    assert!(s.get_block(at(12, -50, 11)).starts_with("minecraft:oak_stairs[facing=south"));
    assert_eq!(s.get_block(at(10, -50, 10)), "minecraft:stone");
    assert!(s.block_data(at(12, -50, 10)).unwrap().contains("apple"));
    // Round and round it comes to lie as it was, and so with two mirrors.
    let b = s.read_blocks(at(10, -50, 10), at(12, -50, 11)).unwrap();
    s.set_blocks(at(20, -50, 0), &b, AreaPlacing { turn: TemplateTurn::Left, ..QUIET }).unwrap();
    assert_eq!(s.read_blocks(at(20, -50, 0), at(21, -50, 2)).unwrap().blocks, a.blocks);
    for mirror in [TemplateMirror::LeftRight, TemplateMirror::FrontBack] {
        let how = AreaPlacing { mirror, ..QUIET };
        s.set_blocks(at(0, -40, 0), &a, how).unwrap();
        let m = s.read_blocks(at(0, -40, 0), at(1, -40, 2)).unwrap();
        assert_ne!(m.blocks, a.blocks);
        s.set_blocks(at(0, -30, 0), &m, how).unwrap();
        let back = s.read_blocks(at(0, -30, 0), at(1, -30, 2)).unwrap();
        assert_eq!((back.palette, back.blocks), (a.palette.clone(), a.blocks.clone()));
    }
    assert_eq!(
        s.turned_block("oak_stairs[facing=east]", TemplateTurn::Right, TemplateMirror::None).unwrap().split(',').next(),
        Some("minecraft:oak_stairs[facing=south")
    );

    // Every turn and mirror puts each block where a template's go.
    use crate::world::worldgen::feature::level::P;
    use crate::world::worldgen::structure::template::transform;
    let odd = area([2, 1, 3], &["stone", "dirt", "sand", "gravel", "glass", "clay"], |x, _, z| (x + z * 2) as u16);
    for turn in [TemplateTurn::None, TemplateTurn::Right, TemplateTurn::Around, TemplateTurn::Left] {
        for mirror in [TemplateMirror::None, TemplateMirror::LeftRight, TemplateMirror::FrontBack] {
            s.set_blocks(at(0, -20, 0), &area([3, 1, 3], &["air"], |_, _, _| 0), QUIET).unwrap();
            s.set_blocks(at(0, -20, 0), &odd, AreaPlacing { turn, mirror, updates: false }).unwrap();
            let to = |x: i32, z: i32| transform(P::new(x, 0, z), plugin_templates::mirrored(mirror), plugin_templates::turned(turn), P::new(0, 0, 0));
            let all: Vec<_> = (0..6).map(|i| to(i % 2, i / 2)).collect();
            let (x0, z0) = (all.iter().map(|p| p.x).min().unwrap(), all.iter().map(|p| p.z).min().unwrap());
            for (i, p) in all.iter().enumerate() {
                assert_eq!(s.get_block(at(p.x - x0, -20, p.z - z0)), format!("minecraft:{}", odd.palette[i]), "{turn:?} {mirror:?}");
            }
        }
    }
}

#[test]
fn areas_with_updates_flow_and_fall_and_quiet_ones_do_not() {
    let mut s = sim("area_updates");
    let sand = area([20, 1, 20], &["sand"], |_, _, _| 0);
    s.set_blocks(at(0, -55, 0), &sand, QUIET).unwrap();
    s.run(5);
    assert_eq!(s.read_blocks(at(0, -55, 0), at(19, -55, 19)).unwrap().palette, ["minecraft:sand"], "it hangs");
    s.set_blocks(at(0, -50, 0), &sand, AreaPlacing { updates: true, ..QUIET }).unwrap();
    s.run(5);
    assert_eq!(s.read_blocks(at(0, -50, 0), at(19, -50, 19)).unwrap().palette, ["minecraft:air"], "it falls");
    s.set_blocks(at(4, -40, 4), &area([3, 1, 1], &["oak_fence"], |_, _, _| 0), AreaPlacing { updates: true, ..QUIET }).unwrap();
    assert!(s.get_block(at(5, -40, 4)).contains("east=true") && s.get_block(at(5, -40, 4)).contains("west=true"));
}

#[test]
fn bad_areas_change_nothing() {
    let mut s = sim("area_bad");
    let good = area([2, 2, 2], &["stone"], |_, _, _| 0);
    let bad = |s: &mut TestSim, at: BlockPos, a: BlockArea| s.set_blocks(at, &a, QUIET).unwrap_err();
    assert!(bad(&mut s, at(0, -50, 0), BlockArea { width: 3, ..good.clone() }).contains("are not 3 x 2 x 2"));
    assert!(bad(&mut s, at(0, -50, 0), BlockArea { palette: vec!["stoen".into()], ..good.clone() }).contains("unknown block"));
    assert!(bad(&mut s, at(0, -50, 0), BlockArea { blocks: vec![0, 0, 0, 0, 0, 0, 0, 1], ..good.clone() }).contains("no block 1"));
    assert!(bad(&mut s, at(0, -50, 0), BlockArea { data: vec![(8, "{}".into())], ..good.clone() }).contains("no place 8"));
    assert!(bad(&mut s, at(0, -50, 0), BlockArea { data: vec![(1, "{".into())], ..good.clone() }).contains("bad data"));
    assert!(bad(&mut s, at(0, 319, 0), good.clone()).contains("outside the world"));
    assert!(bad(&mut s, at(100_000, -50, 0), good.clone()).contains("not loaded"));
    assert!(bad(&mut s, at(i32::MAX, -50, 0), good.clone()).contains("outside the world"));
    let huge = BlockArea { width: u32::MAX, height: u32::MAX, depth: u32::MAX, ..good.clone() };
    assert!(bad(&mut s, at(0, -50, 0), huge).contains("too many"));
    assert_eq!(s.read_blocks(at(0, -50, 0), at(3, -47, 3)).unwrap().palette, ["minecraft:air"]);
    assert_eq!(s.set_blocks(at(0, -50, 0), &BlockArea { width: 0, height: 0, depth: 0, blocks: vec![], ..good }, QUIET), Ok(0));
    assert!(s.read_blocks(at(0, -64, 0), at(200, 300, 200)).unwrap_err().contains("too many"));
}

/// Whoever has a chunk in which very much changed is sent it again; else the blocks.
#[test]
fn clients_get_blocks_or_the_whole_chunk() {
    let mut s = sim("area_clients");
    let (_, mut rx) = environment_tests::join(&mut s, [8.5, -60.0, 8.5]);
    while rx.try_recv().is_ok() {}
    let heard = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        let (mut again, mut blocks) = (Vec::new(), 0);
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::ChunksAgain(l) => again.extend(l.iter().map(|p| (p.x, p.z))),
                Event::BlocksChanged(c) => blocks += c.blocks.len(),
                Event::ManyBlocks(m) => blocks += m.sections.iter().map(|c| c.blocks.len()).sum::<usize>(),
                Event::BlockChanged { .. } => blocks += 1,
                _ => {}
            }
        }
        (again, blocks)
    };
    let stone = |w, h, d| area([w, h, d], &["stone"], |_, _, _| 0);
    s.set_blocks(at(0, -50, 0), &stone(8, 8, 8), QUIET).unwrap();
    assert_eq!(heard(&mut rx), (vec![], 512));
    s.set_blocks(at(0, -30, 0), &stone(20, 8, 16), QUIET).unwrap();
    assert_eq!(heard(&mut rx), (vec![(0, 0)], 4 * 8 * 16), "few blocks lie in the second chunk");
}

/// Machines sleep until a block beside them changes: they hear of these too.
#[test]
fn who_watches_a_block_hears_of_it() {
    let mut s = sim("area_watch");
    let changes = |s: &TestSim| s.world.watched_changes().into_iter().filter(|p| p[1] == -50).collect::<Vec<_>>();
    s.world.watch_block([5, -50, 5]);
    s.world.watch_block([17, -50, 5]);
    changes(&s);
    Host::set_blocks(&mut *s, at(0, -52, 0), &area([12, 4, 12], &["stone"], |_, _, _| 0), QUIET).unwrap();
    assert!(changes(&s).contains(&[5, -50, 5]));
    Host::set_blocks(&mut *s, at(0, -52, 0), &area([12, 4, 12], &["stone"], |_, _, _| 0), QUIET).unwrap();
    assert_eq!(changes(&s), Vec::<[i32; 3]>::new(), "nothing changed");
}
