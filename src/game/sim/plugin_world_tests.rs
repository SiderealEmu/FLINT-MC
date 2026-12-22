//! Worlds plugins make and remove, and chunks they keep loaded (`plugin_worlds.rs`). Which
//! dimensions there are holds for the whole process, so each test has one of its own.

use super::commands::start_packs::own_process;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim_of, st};
use super::*;
use crate::plugin::{BlockPos, ChunkPos as Chunk, Dimension, FlatLayer, Host, NewWorld, WorldGround};
use crate::world::dim::Dim;
use crate::world::{GenOptions, World, dim};
use std::path::Path;

fn game(dir: &Path) -> TestSim {
    sim_of(World::open_with(dir, 1, 256, &GenOptions::flat()).unwrap(), dir.join("none"))
}

fn new(name: &str, ground: WorldGround) -> NewWorld {
    NewWorld { name: name.into(), ground, dimension_type: None, biome: None, seed: None, structures: false }
}

/// The game's own name for the dimension a plugin has.
fn known(d: Dimension) -> Dim {
    plugins::game_dim(d)
}

/// Tick until every chunk plugins wait for is there.
fn wait(s: &mut Sim) {
    let since = std::time::Instant::now();
    while !s.plugins.awaited.is_empty() {
        assert!(since.elapsed().as_secs() < 60, "the chunks do not come");
        s.run_tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn place(d: Dimension, x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: d, x, y, z }
}

#[test]
fn a_plugins_world_comes_and_goes() {
    let Some(dir) = own_process(module_path!(), "a_plugins_world_comes_and_goes") else { return };
    let mut s = game(&dir);
    let arena = new("arena", WorldGround::Empty);
    let d = s.create_world("pit", &arena).unwrap();
    assert_eq!((known(d).key(), known(d).type_id(), known(d).there()), ("pit:arena", "overworld", true));
    assert_eq!(s.create_world("pit", &arena).unwrap(), d, "the same one again");
    assert_eq!(s.dimensions().last().map(|i| (i.id.clone(), i.lowest, i.highest)), Some(("pit:arena".into(), -64, 319)));

    // Nobody is there: a plugin asks for the chunks, builds, and lets go of them.
    assert_eq!(s.fill_blocks(place(d, 0, 64, 0), place(d, 20, 64, 3), "stone").unwrap_err(), "that position is not loaded");
    let chunks = [Chunk { dimension: d, x: 0, z: 0 }, Chunk { dimension: d, x: 1, z: 0 }];
    s.hold_chunks("pit", &chunks).unwrap();
    assert!(s.awake_while_empty(), "also with nobody online");
    wait(&mut s);
    assert_eq!(s.fill_blocks(place(d, 20, 64, 3), place(d, 0, 64, 0), "stone"), Ok(84));
    assert_eq!(s.fill_blocks(place(d, 0, 64, 0), place(d, 20, 64, 3), "stone"), Ok(0), "nothing changes");
    assert!(s.fill_blocks(place(d, 0, 64, 0), place(d, 20, 64, 3), "nonsense").is_err());
    assert!(s.fill_blocks(place(d, 0, 0, 0), place(d, 31, 64, 15), "stone").unwrap_err().contains("too many"));
    assert!(s.fill_blocks(place(d, 0, 0, 0), place(d, 32, 0, 0), "stone").is_err(), "not loaded there");
    let w = s.worlds.get(known(d));
    assert_eq!([w.get_block(5, 64, 2), w.get_block(5, 63, 2), w.get_block(5, -64, 2)], [st("stone", &[]), 0, 0]);
    drop(w);
    assert!(s.level_ticks(known(d)));
    s.release_chunks("pit", &chunks);
    assert!(!s.level_ticks(known(d)));

    // A player goes in. The world goes with the tick, and they are at the world spawn.
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.teleport(p, crate::plugin::Location { dimension: d, x: 5.5, y: 65.0, z: 2.5, yaw: 0.0, pitch: 0.0 });
    assert_eq!(s.players.get(&p).unwrap().snap.dim, known(d));
    let gone = known(d);
    let left = s.players.get(&p).unwrap().to_nbt();
    assert_eq!(s.remove_world("other", d).unwrap_err(), "pit:arena is not a world of this plugin's");
    assert!(s.remove_world("pit", Dimension::Nether).is_err());
    s.remove_world("pit", d).unwrap();
    assert!(s.create_world("pit", &arena).unwrap_err().contains("is being removed"));
    assert!(s.hold_chunks("pit", &chunks).is_err());
    s.run_tick();
    let at = &s.players.get(&p).unwrap().snap;
    assert_eq!((at.dim, at.pos.x, at.pos.z), (Dim::Overworld, 0.5, 0.5));
    assert!(!gone.there() && Dim::from_key("pit:arena").is_none());
    assert!(!dir.join("dimensions/pit/arena").exists());
    assert!(Host::set_block(&mut *s, place(d, 5, 64, 2), "stone").is_err(), "the old number stands for nothing");
    assert!(s.remove_world("pit", d).is_err());

    // Its name is free, and there is nothing of the old one in the new one.
    let d = s.create_world("pit", &NewWorld { dimension_type: Some("the_end".into()), ..arena.clone() }).unwrap();
    assert_eq!((known(d).type_id(), known(d).max_y()), ("the_end", 256));
    s.hold_chunks("pit", &chunks.map(|c| Chunk { dimension: d, ..c })).unwrap();
    wait(&mut s);
    assert_eq!(s.worlds.get(known(d)).get_block(5, 64, 2), 0);
    // Whoever left the server in the old one is not in the new one.
    let back = |s: &mut Sim, saved: crate::nbt::Compound| {
        s.players.get_mut(&p).unwrap().snap.dim = Dim::Overworld;
        let p = s.players.get_mut(&p).unwrap();
        (p.load_nbt(saved).map(|at| at.x), p.snap.dim)
    };
    assert_eq!(back(&mut s, left), (None, Dim::Overworld));
    s.teleport(p, crate::plugin::Location { dimension: d, x: 7.5, y: 65.0, z: 2.5, yaw: 0.0, pitch: 0.0 });
    let left = s.players.get(&p).unwrap().to_nbt();
    assert_eq!(back(&mut s, left), (Some(7.5), known(d)));
}

#[test]
fn boss_bars_go_with_the_world() {
    use crate::game::command_out::{BossOp, CmdEvent};
    let Some(dir) = own_process(module_path!(), "boss_bars_go_with_the_world") else { return };
    let mut s = game(&dir);
    let d = s.create_world("pit", &new("arena", WorldGround::Empty)).unwrap();
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.teleport(p, crate::plugin::Location { dimension: d, x: 5.5, y: 65.0, z: 2.5, yaw: 0.0, pitch: 0.0 });
    let mut bars = |s: &mut Sim| {
        s.run_tick();
        let mut seen = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Cmd(c) = &*e
                && let CmdEvent::BossBar { uuid, op } = &**c
                && matches!(op, BossOp::Add { .. } | BossOp::Remove)
            {
                seen.push((*uuid, matches!(op, BossOp::Remove)));
            }
        }
        seen
    };
    (0..5).for_each(|_| drop(bars(&mut s)));
    s.console_command("execute in pit:arena run summon wither 5 66 8 {NoAI:1b}", false);
    let shown: Vec<_> = (0..5).flat_map(|_| bars(&mut s)).collect();
    assert!(matches!(shown[..], [(_, false)]), "{shown:?}");
    s.remove_world("pit", d).unwrap();
    assert_eq!(bars(&mut s), [(shown[0].0, true)]);
}

#[test]
fn worlds_of_every_kind_are_kept() {
    let Some(dir) = own_process(module_path!(), "worlds_of_every_kind_are_kept") else { return };
    let mut s = game(&dir);
    let layers = |l: &[(&str, u32)]| WorldGround::Flat(l.iter().map(|&(b, height)| FlatLayer { block: b.into(), height }).collect());
    let noise = r#"{"type": "minecraft:noise", "settings": "minecraft:overworld", "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:desert"}}"#;
    for (bad, says) in [
        (new("No", WorldGround::Empty), "is no name for a world"),
        (new("a", layers(&[("nonsense", 1)])), "nonsense"),
        (NewWorld { biome: Some("nowhere".into()), ..new("a", WorldGround::Empty) }, "nowhere"),
        (NewWorld { dimension_type: Some("nowhere".into()), ..new("a", WorldGround::Empty) }, "unknown dimension type"),
        (new("a", WorldGround::Generator("{".into())), "no JSON"),
        (new("a", WorldGround::Generator(r#"{"type": "x"}"#.into())), "unknown generator type"),
        (NewWorld { biome: Some("desert".into()), ..new("a", WorldGround::Generator(noise.into())) }, "says itself"),
    ] {
        let e = s.create_world("pit", &bad).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    assert!(Dim::from_key("pit:a").is_none() && !dir.join("data/flint/plugin_worlds.json").exists());

    let flat = s.create_world("pit", &new("plots", layers(&[("bedrock", 1), ("minecraft:dirt", 2), ("grass_block", 1)]))).unwrap();
    let sand = s.create_world("pit", &NewWorld { seed: Some(7), ..new("sand", WorldGround::Generator(noise.into())) }).unwrap();
    let again = s.create_world("pit", &NewWorld { seed: Some(8), ..new("again", WorldGround::Like(sand)) }).unwrap();
    let copy = s.create_world("pit", &NewWorld { biome: Some("snowy_plains".into()), ..new("copy", WorldGround::Like(sand)) }).unwrap();
    s.hold_chunks("pit", &[flat, sand, again, copy].map(|dimension| Chunk { dimension, x: 3, z: -2 })).unwrap();
    wait(&mut s);
    assert_eq!(
        [-64, -62, -61, -60].map(|y| s.get_block(place(flat, 50, y, -30))),
        ["minecraft:bedrock", "minecraft:dirt", "minecraft:grass_block[snowy=false]", "minecraft:air"]
    );
    assert_eq!(
        [flat, sand, again, copy].map(|d| s.biome(place(d, 50, 70, -30))),
        ["minecraft:plains", "minecraft:desert", "minecraft:desert", "minecraft:snowy_plains"]
    );
    assert_eq!([sand, again, copy].map(|d| s.worlds.get(known(d)).seed()), [7, 8, 7]);
    let ground = |s: &mut Sim, d| (0..16).map(|x| s.highest_block(d, 48 + x, -30)).collect::<Vec<_>>();
    let tops = [sand, again, copy].map(|d| ground(&mut s, d));
    assert!(tops[0] != tops[1] && tops[0][0].is_some(), "another seed, another land: {tops:?}");
    Host::set_block(&mut *s, place(flat, 50, -60, -30), "gold_block").unwrap();
    s.console_command("save-all", false);
    drop(s);

    // The server starts again: they are all there, as they were left.
    let all = ["plots", "sand", "again", "copy"].map(|n| Dim::from_key(&format!("pit:{n}")).unwrap());
    // Bedrock players who were on already know of no new dimension.
    assert!(all.iter().all(|d| d.bedrock_custom().is_none() && d.bedrock_id() < 3));
    all.into_iter().for_each(dim::take_away);
    assert!(Dim::from_key("pit:plots").is_none());
    let left = dir.join("dimensions/pit/.removed-7/region");
    std::fs::create_dir_all(&left).unwrap();
    let mut s = game(&dir);
    assert!(!left.exists(), "what was still to be deleted is");
    let d = s.create_world("pit", &new("plots", WorldGround::Empty)).unwrap();
    s.hold_chunks("pit", &[Chunk { dimension: d, x: 3, z: -2 }]).unwrap();
    wait(&mut s);
    assert_eq!([-60, -61].map(|y| s.get_block(place(d, 50, y, -30))), ["minecraft:gold_block", "minecraft:grass_block[snowy=false]"]);
    assert_eq!(s.worlds.get(Dim::from_key("pit:sand").unwrap()).seed(), 7);
}

#[test]
fn places_are_used_again() {
    let Some(dir) = own_process(module_path!(), "places_are_used_again") else { return };
    let mut s = game(&dir);
    let name = |i: usize| new(&format!("w{i}"), WorldGround::Empty);
    for round in 0..3 {
        for i in 0..dim::SPARE {
            s.create_world("pit", &name(i)).unwrap_or_else(|e| panic!("{round} {i}: {e}"));
        }
        assert_eq!(s.create_world("pit", &name(99)).unwrap_err(), "plugins have 64 worlds already");
        assert!(Dim::from_key("pit:w99").is_none());
        // What one had does not come back with the next.
        s.console_command("execute in pit:w5 run worldborder set 50", false);
        s.console_command("execute in pit:w5 run forceload add 0 0", false);
        let five = Dim::from_key("pit:w5").unwrap();
        assert!(s.cmd.borders.of(five).edges().max[0] == 25.0 && s.cmd.forced.any_in(five), "round {round}");
        for i in 0..dim::SPARE {
            let d = plugins::api_dim(Dim::from_key(&format!("pit:w{i}")).unwrap());
            s.remove_world("pit", d).unwrap();
        }
        s.run_tick();
        assert_eq!(Dim::all().count(), 3);
        // (Threads that were opening one let go of it in a moment.)
        std::thread::sleep(Duration::from_millis(200));
    }
    let d = s.create_world("pit", &name(5)).unwrap();
    assert!(!s.cmd.forced.any_in(known(d)) && s.cmd.borders.of(known(d)).edges().max[0] > 1e6);
}

/// A copy has what the other world had, and then each goes its own way.
#[test]
fn a_world_can_be_a_copy() {
    let Some(dir) = own_process(module_path!(), "a_world_can_be_a_copy") else { return };
    let mut s = game(&dir);
    let layers = vec![FlatLayer { block: "bedrock".into(), height: 1 }, FlatLayer { block: "dirt".into(), height: 3 }];
    let base = s.create_world("pit", &NewWorld { structures: true, ..new("base", WorldGround::Flat(layers)) }).unwrap();
    let copy_of = |d: Dimension, name: &str| new(name, WorldGround::Copy(d));
    for bad in [NewWorld { seed: Some(1), ..copy_of(base, "a") }, NewWorld { biome: Some("desert".into()), ..copy_of(base, "a") }] {
        assert!(s.create_world("pit", &bad).unwrap_err().contains("of its own"));
    }
    assert!(s.create_world("pit", &copy_of(Dimension::Other(200), "a")).is_err(), "nothing is there");

    // A chest with something in it, a pig with a name on a lead's end, a border.
    let chunk = |d: Dimension| [Chunk { dimension: d, x: 0, z: 0 }];
    s.hold_chunks("pit", &chunk(base)).unwrap();
    wait(&mut s);
    Host::set_block(&mut *s, place(base, 3, -60, 3), "minecraft:chest").unwrap();
    s.console_command("item replace block 3 -60 3 container.4 with diamond 7", false);
    s.console_command("execute in pit:base run item replace block 3 -60 3 container.4 with diamond 7", false);
    s.console_command("execute in pit:base run summon pig 5.5 -60 5.5 {Tags:[\"first\"],PersistenceRequired:1b,NoAI:1b}", false);
    s.console_command("execute in pit:base run worldborder set 60", false);
    let count = |s: &mut Sim, d: Dimension| {
        s.enter(known(d));
        let pigs: Vec<uuid::Uuid> = s.mobs.list.values().filter(|m| m.tags.iter().any(|t| t == "first")).map(|m| m.uuid).collect();
        s.enter(Dim::Overworld);
        pigs
    };
    let first = count(&mut s, base);
    assert_eq!(first.len(), 1);

    let made = s.create_world("pit", &copy_of(base, "round")).unwrap();
    s.hold_chunks("pit", &chunk(made)).unwrap();
    // What happens there from now on is not in the copy, and it cannot go before that is done.
    s.remove_world("pit", base).unwrap();
    wait(&mut s);
    for _ in 0..200 {
        s.run_tick();
        if !known(base).there() && !count(&mut s, made).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!known(base).there());
    assert_eq!(s.worlds.made_of(known(made)).map(|m| (m.structures, m.copying)), Some((true, false)));
    assert_eq!(s.get_block(place(made, 9, -61, 9)), "minecraft:dirt");
    assert!(s.get_block(place(made, 3, -60, 3)).starts_with("minecraft:chest"));
    let held = s.container(place(made, 3, -60, 3)).expect("a chest");
    assert_eq!(held[4].as_ref().map(|i| (i.id.as_str(), i.count)), Some(("minecraft:diamond", 7)));
    let second = count(&mut s, made);
    assert!(second.len() == 1 && second != first, "{first:?} {second:?}");
    assert_eq!(s.cmd.borders.of(known(made)).edges().max, [30.0; 2]);

    // The first one's pig stood in a chunk whose entities were still being read; this one's does not.
    let again = s.create_world("pit", &copy_of(made, "again")).unwrap();
    s.hold_chunks("pit", &chunk(again)).unwrap();
    for _ in 0..200 {
        s.run_tick();
        if !count(&mut s, again).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let third = count(&mut s, again);
    assert!(third.len() == 1 && third != second && count(&mut s, made) == second, "{second:?} {third:?}");

    // The overworld, which is open whatever happens, and one nobody was in since the start.
    drop(s);
    let read = |dir: &Path| crate::world::made::read(dir).unwrap().worlds;
    assert_eq!(read(&dir).keys().collect::<Vec<_>>(), ["pit:again", "pit:round"]);
    // A server that stopped in the middle of copying does not come up with half of it.
    let mut list = crate::world::made::read(&dir).unwrap();
    let half = crate::world::made::Made { copying: true, ..list.worlds["pit:round"].clone() };
    list.worlds.insert("pit:half".into(), half);
    crate::world::made::write(&dir, &list).unwrap();
    std::fs::create_dir_all(dir.join("dimensions/pit/half/region")).unwrap();
    crate::world::made::settle(&dir);
    assert_eq!(read(&dir).keys().collect::<Vec<_>>(), ["pit:again", "pit:round"]);
    assert!(!dir.join("dimensions/pit/half").exists());
}
