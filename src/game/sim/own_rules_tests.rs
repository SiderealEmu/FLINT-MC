//! Dimensions with game rules, a difficulty, a time and a weather of their own (`own_rules.rs`).

use super::commands::start_packs::own_process;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, sim_of, stack};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::nbt::Tag;
use crate::plugin::{Difficulty, Dimension, Host, Location, NewWorld, Weather, WorldGround};
use crate::world::dim::{self, Dim};
use crate::world::{GenOptions, World};
use std::path::Path;

type Told = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const NETHER: Option<Dimension> = Some(Dimension::Nether);

fn at(dimension: Dimension) -> Location {
    Location { dimension, x: 0.5, y: 70.0, z: 0.5, yaw: 0.0, pitch: 0.0 }
}

/// What a client was told of rules and of how hard the game is, since it was asked last.
fn heard(told: &mut Told) -> Vec<(String, i32)> {
    let mut all = Vec::new();
    while let Ok(e) = told.try_recv() {
        if let Event::Cmd(c) = &*e {
            match &**c {
                CmdEvent::GameRule { rule, value } => all.push((rule.to_string(), *value)),
                CmdEvent::Difficulty { difficulty, .. } => all.push(("difficulty".into(), *difficulty as i32)),
                _ => {}
            }
        }
    }
    all
}

fn said(name: &str, value: i32) -> Vec<(String, i32)> {
    vec![(name.into(), value)]
}

#[test]
fn a_dimension_has_rules_of_its_own() {
    let mut s = sim("own_rules");
    let (a, mut above) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut below) = join(&mut s, [0.5, -60.0, 0.5]);
    s.teleport(b, at(Dimension::Nether)).unwrap();
    (heard(&mut above), heard(&mut below));
    let everywhere = [None, Some(Dimension::Overworld), NETHER, Some(Dimension::TheEnd)];
    let rule = |s: &TestSim, name: &str| everywhere.map(|d| Host::game_rule(&**s, name, d).unwrap());

    // (Also by the name it had in older versions of the game.)
    s.set_game_rule("keepInventory", Some("true"), NETHER).unwrap();
    assert_eq!(rule(&s, "keep_inventory"), ["false", "false", "true", "false"]);
    assert_eq!((heard(&mut above), heard(&mut below)), (vec![], said("keep_inventory", 1)));
    for id in [a, b] {
        s.players.get_mut(&id).unwrap().inv.slots[0] = stack("diamond", 3);
        assert_eq!(s.damage(id, 1000.0, None, None), Ok(true));
        assert!(s.players[&id].dead, "{id}");
    }
    let kept = [a, b].map(|id| s.players[&id].inv.slots[0].count);
    assert_eq!(kept, [0, 3]);

    // What the server has goes for everybody else, and for who comes from there.
    let was = heard(&mut above).len() + heard(&mut below).len();
    assert_eq!(was, 0);
    s.set_game_rule("pvp", Some("false"), NETHER).unwrap();
    s.set_game_rule("keep_inventory", Some("true"), None).unwrap();
    assert_eq!((heard(&mut above), heard(&mut below)), (said("keep_inventory", 1), said("pvp", 0)));
    assert_eq!(rule(&s, "keep_inventory"), ["true"; 4]);
    s.set_game_rule("keep_inventory", Some("false"), None).unwrap();
    assert_eq!(rule(&s, "keep_inventory"), ["false", "false", "true", "false"]);
    s.enter(Dim::Nether);
    assert!(s.rules.bool("keep_inventory") && !s.rules.bool("pvp"));
    s.enter(Dim::Overworld);
    assert!(!s.rules.bool("keep_inventory") && s.rules.bool("pvp"));
    let (c, mut third) = join(&mut s, [0.5, -60.0, 0.5]);
    heard(&mut third);
    s.teleport(c, at(Dimension::Nether)).unwrap();
    assert_eq!(heard(&mut third), [("keep_inventory".into(), 1), ("pvp".into(), 0)]);
    s.teleport(c, at(Dimension::Overworld)).unwrap();
    assert_eq!(heard(&mut third), [("keep_inventory".into(), 0), ("pvp".into(), 1)]);

    // `/gamerule` is about the server, also for who is in there.
    s.console_command("execute in the_nether run gamerule pvp false", false);
    s.console_command("execute in the_nether run gamerule pvp true", false);
    assert_eq!(rule(&s, "pvp"), ["true", "true", "false", "true"]);

    // And as the server has it again.
    for name in ["pvp", "keep_inventory"] {
        s.set_game_rule(name, None, NETHER).unwrap();
    }
    assert!(!s.rules.split());
    assert_eq!((rule(&s, "pvp"), rule(&s, "keep_inventory")), (["true"; 4].map(String::from), ["false"; 4].map(String::from)));

    for (name, value, says) in [
        ("keep_inventry", "true", "keep_inventory"),
        ("keep_inventory", "1", "true or false"),
        ("random_tick_speed", "many", "a whole number"),
        ("random_tick_speed", "-1", "from 0"),
        ("send_command_feedback", "false", "the server as a whole"),
    ] {
        let e = s.set_game_rule(name, Some(value), NETHER).unwrap_err();
        assert!(e.contains(says), "{name}: {e}");
    }
    assert_eq!(s.set_game_rule("pvp", None, Some(Dimension::Other(77))).unwrap_err(), crate::plugin::fails::NO_WORLD);
}

#[test]
fn a_dimension_is_as_hard_as_it_is_told_to_be() {
    let mut s = sim("own_difficulty");
    s.set_difficulty_of_all(2);
    let (_a, mut above) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut below) = join(&mut s, [0.5, -60.0, 0.5]);
    s.teleport(b, at(Dimension::Nether)).unwrap();
    (heard(&mut above), heard(&mut below));
    s.set_difficulty(Some(Difficulty::Peaceful), NETHER).unwrap();
    assert_eq!((heard(&mut above), heard(&mut below)), (vec![], said("difficulty", 0)));
    let hard = |s: &mut TestSim| [Dim::Overworld, Dim::Nether, Dim::End].map(|d| (s.enter(d), s.s.difficulty).1);
    assert_eq!(hard(&mut s), [2, 0, 2]);
    // The server's: not there.
    s.console_command("difficulty hard", false);
    assert_eq!((heard(&mut above), heard(&mut below)), (said("difficulty", 3), vec![]));
    assert_eq!(hard(&mut s), [3, 0, 3]);
    assert_eq!([None, NETHER].map(|d| s.difficulty(d)), [Difficulty::Hard, Difficulty::Peaceful]);
    s.teleport(b, at(Dimension::Overworld)).unwrap();
    assert_eq!(heard(&mut below), said("difficulty", 3));
    s.teleport(b, at(Dimension::Nether)).unwrap();
    assert_eq!(heard(&mut below), said("difficulty", 0));
    s.set_difficulty(None, NETHER).unwrap();
    assert_eq!(heard(&mut below), said("difficulty", 3));
    assert_eq!(hard(&mut s), [3; 3]);
    s.set_difficulty_of_all(1);
    assert_eq!(hard(&mut s), [1; 3]);
    assert!(s.set_difficulty(None, None).is_err());
}

fn game(dir: &Path) -> TestSim {
    let mut s = sim_of(World::open_with(dir, 1, 256, &GenOptions::flat()).unwrap(), dir.join("none"));
    s.run_tick();
    s
}

fn arena(s: &mut Sim) -> Dimension {
    let new = NewWorld { name: "arena".into(), ground: WorldGround::Empty, dimension_type: None, biome: None, seed: None, structures: false, structure_sets: Vec::new() };
    s.create_world("pit", &new).unwrap()
}

/// Whole ticks of the game, in which its clocks go on.
fn ticks(s: &mut TestSim, n: u32) {
    (0..n).for_each(|_| s.run_tick());
}

/// A world of a plugin's where it is noon for good and rains for a while: the clock and the sky of
/// the others go on, all of it is there again after a restart, and goes with the world.
#[test]
fn a_world_has_its_own_noon_and_rain() {
    let Some(dir) = own_process(module_path!(), "a_world_has_its_own_noon_and_rain") else { return };
    // (A dimension of a data pack that is not there today keeps what it had.)
    let file = dir.join("data/flint/own_rules.dat");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let list = |entries: Vec<(&str, Tag)>| {
        let mut c = crate::nbt::Compound::new();
        entries.into_iter().for_each(|(k, v)| _ = c.insert(k, v));
        c
    };
    let moon = Tag::Compound(list(vec![("rules", Tag::Compound(list(vec![("minecraft:pvp", Tag::Byte(0))])))]));
    crate::world::write_gzip_nbt(&file, &list(vec![("dimensions", Tag::Compound(list(vec![("mypack:moon", moon)])))])).unwrap();

    let mut s = game(&dir);
    let d = arena(&mut s);
    let world = crate::game::sim::plugins::game_dim(d);
    let there = Some(d);
    s.set_time_of_day(Some(1000), None).unwrap();
    Host::set_weather(&mut *s, Some(Weather::Clear), None, None).unwrap();
    let (p, mut told) = join(&mut s, [0.5, -60.0, 0.5]);
    s.teleport(p, at(d)).unwrap();
    ticks(&mut s, 3);
    assert_eq!((s.time_of_day(None), s.time_of_day(there)), (1003, 1003));

    s.set_time_of_day(Some(6000), there).unwrap();
    ticks(&mut s, 5);
    assert_eq!((s.time_of_day(None), s.time_of_day(there)), (1008, 6005));
    assert_eq!((Host::day(&*s, None), Host::day(&*s, there)), (0, 0));
    s.set_time_of_day(Some(500), there).unwrap();
    assert_eq!((Host::day(&*s, None), Host::day(&*s, there)), (0, 1), "each clock counts its own days");
    s.set_time_of_day(Some(6005), there).unwrap();
    s.set_game_rule("advance_time", Some("false"), there).unwrap();
    ticks(&mut s, 5);
    assert_eq!((s.time_of_day(None), s.time_of_day(there)), (1013, 6005));
    while told.try_recv().is_ok() {}
    s.set_time_of_day(Some(6000), there).unwrap();
    let mut clocks = Vec::new();
    while let Ok(e) = told.try_recv() {
        if let Event::Time(t) = &*e {
            clocks.extend(t.clocks.iter().filter(|(i, _)| *i == 0).map(|(_, c)| (c.total % 24000, c.rate)));
        }
    }
    assert_eq!(clocks, [(6000, 0.0)], "their client has it stand still");

    Host::set_weather(&mut *s, Some(Weather::Thunder), Some(200), there).unwrap();
    let skies = |s: &TestSim| (Host::weather(&**s, None), Host::weather(&**s, there), s.weather_at(at(Dimension::Overworld)).rain > 0.0);
    assert_eq!(skies(&s), (Weather::Clear, Weather::Thunder, false));
    ticks(&mut s, 150);
    assert_eq!((s.weather_at(at(d)).rain, s.weather_at(at(d)).thunder), (1.0, 1.0));
    assert!((s.enter(world), s.is_raining()).1 && !(s.enter(Dim::Overworld), s.is_raining()).1);
    assert!(Host::set_weather(&mut *s, Some(Weather::Rain), None, NETHER).unwrap_err().contains("no weather"));
    s.set_difficulty(Some(Difficulty::Easy), there).unwrap();
    s.set_game_rule("max_entity_cramming", Some("5"), there).unwrap();
    s.save_time();
    drop(s);
    dim::take_away(world);

    let mut s = game(&dir);
    let d = arena(&mut s);
    let there = Some(d);
    let rules = |s: &TestSim, d| ["advance_time", "max_entity_cramming", "pvp"].map(|r| Host::game_rule(&**s, r, d).unwrap());
    assert_eq!(rules(&s, there), ["false", "5", "true"]);
    assert_eq!(rules(&s, None), ["true", "24", "true"]);
    assert_eq!((s.time_of_day(there), s.difficulty(there), Host::weather(&*s, there)), (6000, Difficulty::Easy, Weather::Thunder));
    // It was to thunder for 200 ticks.
    ticks(&mut s, 60);
    assert_eq!(skies_of(&s, there), (Weather::Clear, Weather::Clear));
    s.set_time_of_day(None, there).unwrap();
    s.set_game_rule("advance_time", None, there).unwrap();
    assert_eq!(s.time_of_day(None), s.time_of_day(there));

    let world = crate::game::sim::plugins::game_dim(d);
    s.remove_world("pit", d).unwrap();
    s.run_tick();
    assert!(!world.there() && !s.rules.split() && s.time.own.is_empty());
    assert!(s.set_time_of_day(Some(1), there).is_err());
    s.save_time();
    let saved = crate::world::read_gzip_nbt(&file).unwrap();
    let Some(Tag::Compound(all)) = saved.get("dimensions") else { panic!("{saved:?}") };
    assert_eq!(all.0.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(), ["mypack:moon"]);
    // Another of that name has none of it.
    let d = arena(&mut s);
    assert_ne!(Some(d), there, "its number is another, for good");
    assert_eq!((rules(&s, Some(d))[1].as_str(), s.difficulty(Some(d))), ("24", s.difficulty(None)));
}

fn skies_of(s: &TestSim, d: Option<Dimension>) -> (Weather, Weather) {
    (Host::weather(&**s, None), Host::weather(&**s, d))
}
