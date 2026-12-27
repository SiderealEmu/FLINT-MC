//! Statistics, advancements, borders, biomes, light, loot and searches as plugins use them
//! (`plugin_records.rs`), and the example plugin `scout`.

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::command_out::{BorderOp, CmdEvent};
use crate::game::stats::custom;
use crate::plugin::{self as pl, Host};
use crate::world::border::Edges;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.adv_join(id);
    drain(&mut rx);
    (s, id, rx)
}

fn at(x: i32, y: i32, z: i32) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }
}

/// The borders a player's client was told of: size, target, and the edges of one of its own.
fn borders(rx: &mut Rx) -> Vec<(f64, f64, Option<Edges>)> {
    let of = |e: &Arc<Event>| match &**e {
        Event::Cmd(c) => match &**c {
            CmdEvent::Border(BorderOp::Init { old, new, own, .. }) => Some((*old, *new, *own)),
            CmdEvent::Border(BorderOp::Own(e)) => Some((e.max[0] - e.min[0], 0.0, Some(*e))),
            _ => None,
        },
        _ => None,
    };
    drain(rx).iter().filter_map(of).collect()
}

fn border(size: f64) -> pl::Border {
    pl::Border { center_x: 0.5, center_z: 0.5, size, moves: None, warning_blocks: 5, warning_ticks: 300, safe_blocks: 0.0, damage_per_block: 1.0 }
}

#[test]
fn statistics_can_be_read_and_set() {
    let (mut s, id, _rx) = world("records-stats");
    s.console_command("scoreboard objectives add dug minecraft.mined:minecraft.stone", false);
    assert_eq!(s.statistic(id, "mined", "minecraft:stone"), Ok(0));
    s.set_statistic(id, "mined", "stone", 7).unwrap();
    s.award_stat(id, crate::game::stats::Stat::parse("mined", "stone").unwrap(), 1);
    assert_eq!(s.statistic(id, "minecraft:mined", "minecraft:stone"), Ok(8));
    assert!(s.statistics(id).contains(&("mined".into(), "minecraft:stone".into(), 8)));
    // The scores that follow it do so here too.
    let name = s.players[&id].snap.name.clone();
    assert_eq!(s.score(&name, "dug"), Some(8));
    s.set_statistic(id, "mined", "stone", 3).unwrap();
    assert_eq!((s.statistic(id, "mined", "stone"), s.score(&name, "dug")), (Ok(3), Some(3)));
    s.award_custom(id, custom::JUMP, 2);
    assert_eq!(s.statistic(id, "custom", "jump"), Ok(2));
    // One of `custom` by its name alone, and all of a kind together.
    s.set_statistic(id, "mined", "dirt", 4).unwrap();
    assert_eq!([s.statistic(id, "jump", ""), s.statistic(id, "mined", ""), s.statistic(id, "minecraft:crafted", "")], [Ok(2), Ok(7), Ok(0)]);
    s.set_statistic(id, "jump", "", 5).unwrap();
    assert_eq!(s.statistic(id, "custom", "minecraft:jump"), Ok(5));
    assert!(s.set_statistic(id, "mined", "", 5).unwrap_err().contains("which one"));
    assert!(s.statistic(id, "mined", "cheese").is_err() && s.statistic(id, "eaten", "stone").is_err());
    assert!(s.set_statistic(id, "custom", "jump", -1).is_err() && s.statistic(999, "custom", "jump").is_err());
}

#[test]
fn advancements_can_be_given_and_taken() {
    let (mut s, id, _rx) = world("records-adv");
    let all = s.advancements();
    let find = |id: &str| all.iter().find(|a| a.id == id).unwrap_or_else(|| panic!("no {id}"));
    let stone = find("minecraft:story/mine_stone");
    assert_eq!((stone.title.as_str(), stone.parent.as_deref(), stone.hidden), ("Stone Age", Some("minecraft:story/root"), false));
    assert!(all.iter().all(|a| !a.id.contains("recipes/")), "those that teach recipes are left out");
    // Step by step: the last one completes it.
    let two = "minecraft:adventure/two_birds_one_arrow";
    assert!(!s.advancement(id, two).unwrap().done);
    let ride = "minecraft:husbandry/tactical_fishing";
    let steps = find(ride).criteria.clone();
    assert!(steps.len() > 1);
    assert_eq!(s.set_advancement(id, ride, Some(&steps[0]), true), Ok(true));
    assert_eq!(s.set_advancement(id, ride, Some(&steps[0]), true), Ok(false));
    let p = s.advancement(id, ride).unwrap();
    // (Any one of the fish is enough for this one.)
    assert!(p.done && p.has == steps[..1] && p.lacks == steps[1..]);
    assert_eq!(s.set_advancement(id, ride, None, true), Ok(false), "they have it");
    assert_eq!(s.set_advancement(id, ride.trim_start_matches("minecraft:"), None, true), Ok(false), "by its short name");
    assert_eq!(s.set_advancement(id, ride, None, false), Ok(true));
    let p = s.advancement(id, ride).unwrap();
    assert!(!p.done && p.has.is_empty());
    assert_eq!(s.set_advancement(id, ride, None, false), Ok(false));
    assert!(s.set_advancement(id, ride, Some("swim"), true).unwrap_err().contains("no step swim"));
    assert!(s.advancement(id, "minecraft:story/nothing").is_err() && s.advancement(999, ride).is_err());
}

#[test]
fn players_come_back_where_a_plugin_says() {
    let (mut s, id, _rx) = world("records-respawn");
    assert!(s.respawn_point(id).is_none());
    let there = pl::Location { dimension: pl::Dimension::Overworld, x: 20.7, y: -60.0, z: -3.2, yaw: 90.0, pitch: 10.0 };
    s.set_respawn_point(id, Some(there)).unwrap();
    let back = s.respawn_point(id).unwrap();
    assert_eq!((back.x, back.y, back.z, back.yaw, back.pitch), (20.5, -60.0, -3.5, 90.0, 10.0));
    assert!(matches!(s.find_respawn(id, false), bed::Respawn::At(..)), "with no bed there");
    assert!(s.set_respawn_point(id, Some(pl::Location { y: 5000.0, ..there })).is_err());
    s.set_respawn_point(id, None).unwrap();
    assert!(s.respawn_point(id).is_none());
    s.set_spawn_location(there).unwrap();
    assert_eq!(s.world.spawn_point().pos, [20, -60, -4]);
    let spawn = s.spawn_location();
    assert_eq!((spawn.x, spawn.z, spawn.yaw), (20.5, -3.5, 90.0));
}

#[test]
fn a_border_may_be_for_one_player_only() {
    let (mut s, id, mut rx) = world("records-border");
    let (other, mut rx2) = join(&mut s, [3.5, -60.0, 0.5]);
    survival(&mut s, other);
    drain(&mut rx2);
    // For everybody.
    s.set_border(pl::Dimension::Overworld, &pl::Border { moves: Some(pl::BorderMove { to: 60.0, ticks: 40 }), ..border(100.0) }).unwrap();
    assert_eq!((borders(&mut rx), borders(&mut rx2)), (vec![(100.0, 60.0, None)], vec![(100.0, 60.0, None)]));
    (0..42).for_each(|_| s.tick_borders());
    let b = Host::border(&*s, pl::Dimension::Overworld).unwrap();
    assert_eq!((b.size, b.moves.is_none(), b.damage_per_block), (60.0, true, 1.0));
    assert_eq!(s.world.border(), Edges { min: [-29.5; 2], max: [30.5; 2] });
    // For one of them: only they hear of it, are stopped and harmed by it, and build no further.
    assert!(s.player_border(id).is_none());
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.set_player_border(id, Some(&pl::Border { moves: Some(pl::BorderMove { to: 10.0, ticks: 10 }), ..border(20.0) })).unwrap();
    let near = Edges { min: [-9.5; 2], max: [10.5; 2] };
    assert_eq!((borders(&mut rx), borders(&mut rx2)), (vec![(20.0, 10.0, Some(near))], vec![]));
    (0..12).for_each(|_| s.tick_borders());
    let told = borders(&mut rx);
    assert!(told.len() == 10 && told[9].2 == Some(Edges { min: [-4.5; 2], max: [5.5; 2] }), "{told:?}");
    assert_eq!(s.player_border(id).map(|b| b.size), Some(10.0));
    assert!(s.may_interact(other, [8, -60, 0]) && !s.may_interact(id, [8, -60, 0]) && s.may_interact(id, [4, -60, 0]));
    let to = Pos { x: 9.0, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true };
    s.players.get_mut(&id).unwrap().snap.pos.x = 4.0;
    assert!((s.border_stop(id, to).x - 5.7).abs() < 1e-6 && s.border_stop(other, to).x == 9.0);
    for p in [id, other] {
        s.players.get_mut(&p).unwrap().snap.pos.x = 12.5;
    }
    s.run_tick();
    assert!(s.players[&id].health < 20.0 && s.players[&other].health == 20.0);
    // The dimension's may change meanwhile: they have theirs.
    drain(&mut rx);
    drain(&mut rx2);
    s.console_command("worldborder set 80.0", false);
    assert!(borders(&mut rx).is_empty());
    s.set_player_border(id, None).unwrap();
    assert_eq!(borders(&mut rx), [(80.0, 80.0, None)]);
    assert!(s.may_interact(id, [8, -60, 0]));
    // It is gone with the player, too.
    s.set_player_border(id, Some(&border(20.0))).unwrap();
    // (Files are written on other threads.)
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    s.handle(ToGame::Leave { id });
    assert!(s.cmd.borders.own(id, Dim::Overworld).is_none());
}

#[test]
fn the_land_can_be_asked_and_changed() {
    let (mut s, id, mut rx) = world("records-land");
    assert_eq!(s.set_biome(at(1, -60, 1), at(-2, -59, 0), "minecraft:cherry_grove"), Ok(16));
    assert_eq!((s.biome(at(0, -60, 1)), s.biome(at(3, -60, 1))), ("minecraft:cherry_grove".into(), "minecraft:plains".into()));
    let told = |rx: &mut Rx| drain(rx).iter().filter(|e| matches!(&***e, Event::Cmd(c) if matches!(**c, CmdEvent::ChunkBiomes(_)))).count();
    assert_eq!(told(&mut rx), 1);
    assert_eq!((s.set_biome(at(1, -60, 1), at(1, -60, 1), "cherry_grove"), told(&mut rx)), (Ok(0), 0));
    assert!(s.set_biome(at(0, -60, 0), at(0, -60, 0), "minecraft:cheese").is_err());
    assert!(s.set_biome(at(-90, -60, -90), at(90, 60, 90), "plains").is_err(), "too much at once");

    s.set_block(5, -60, 5, st("torch", &[]), true);
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    s.run_tick();
    let l = s.light(at(6, -60, 5)).unwrap();
    assert_eq!((l.block, l.sky, l.now), (13, 15, 13));
    let l = s.light(at(40, -60, 5)).unwrap();
    assert_eq!((l.block, l.sky, l.now), (0, 15, 4), "at night");
    assert!(s.light(at(100_000, -60, 5)).is_none() && s.light(at(0, 9000, 5)).is_none());

    let place = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let got = s.plug_roll_loot("minecraft:chests/simple_dungeon", place, Some(id), 0.0).unwrap();
    assert!(!got.is_empty() && got.iter().all(|i| i.count > 0));
    assert!(
        s.plug_roll_loot("minecraft:chests/cheese", place, None, 0.0).is_err()
            && s.plug_roll_loot("minecraft:chests/simple_dungeon", place, Some(999), 0.0).is_err()
    );

    // A superflat world: one biome, wherever one looks.
    let find = |s: &mut Sim, kind, what: &str| s.find_place(at(7, -60, 9), kind, what).map(|find| std::thread::spawn(find).join().unwrap());
    let found = find(&mut s, pl::PlaceKind::Biome, "minecraft:plains").unwrap().unwrap();
    assert_eq!((found.id.as_str(), found.pos.x, found.pos.y, found.pos.z), ("minecraft:plains", 7, -60, 9));
    assert!(find(&mut s, pl::PlaceKind::Biome, "minecraft:desert").unwrap().is_none());
    assert!(find(&mut s, pl::PlaceKind::Structure, "minecraft:cheese").is_err() && find(&mut s, pl::PlaceKind::Biome, "#minecraft:cheese").is_err());
}

/// What the scout says, without colours.
fn said(rx: &mut Rx) -> Vec<String> {
    let of = |e: &Arc<Event>| if let Event::Message { text, .. } = &**e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
    drain(rx).iter().filter_map(of).collect()
}

#[test]
fn the_scout_finds_places_and_keeps_the_record() {
    let (mut s, id, mut rx) = world("records-scout");
    let Some(rt) = pl::runtime_tests::load("records-scout", &["scout"]) else { return };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let command = |s: &mut Sim, line: &str| s.handle(ToGame::Command { id, line: line.into(), signed: None });
    command(&mut s, "find biome #minecraft:is_overworld");
    assert_eq!(said(&mut rx), ["Looking for #minecraft:is_overworld..."]);
    let mut answer = Vec::new();
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        s.run_tick();
        answer = said(&mut rx);
        if !answer.is_empty() {
            break;
        }
    }
    assert_eq!(answer, ["minecraft:plains is 0 blocks to the east, at 0 0"]);
    command(&mut s, "find structure minecraft:cheese");
    assert_eq!(said(&mut rx), ["there is no structure minecraft:cheese"]);
    s.console_command("advancement grant @a only minecraft:story/root", false);
    s.set_statistic(id, "mined", "stone", 12).unwrap();
    drain(&mut rx);
    command(&mut s, "record");
    let record = said(&mut rx);
    assert_eq!(record[0], "12 blocks mined, 0 mobs killed, 0 blocks walked");
    assert!(record[1].starts_with("1 of ") && record[1].ends_with(" advancements; next: Stone Age"), "{record:?}");
    command(&mut s, "ring 30 10");
    assert_eq!(s.player_border(id).and_then(|b| b.moves).map(|m| (m.to, m.ticks)), Some((4.0, 200)));
    // The plugins stop: so does the ring.
    s.stop_plugins(&[]);
    assert!(s.player_border(id).is_none());
}
