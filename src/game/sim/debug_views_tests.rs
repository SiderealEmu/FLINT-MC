//! What an operator's client is told of the server's insides (debug_views.rs).

use super::brain_tests::calm;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::DamageKind;
use crate::java::packets::JavaPut;
use crate::net::buf::{Put, Reader};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const TICK_TIME: u16 = 1;
const GOALS: u16 = 1 << 4;

/// The goals in a value: priority, whether it runs, name.
fn read(value: &[u8]) -> Vec<(i32, bool, String)> {
    let mut r = Reader::new(value);
    let n = r.var().unwrap();
    let goals = (0..n).map(|_| (r.var().unwrap(), r.bool().unwrap(), r.str(255).unwrap().to_string())).collect();
    assert_eq!(r.remaining(), 0);
    goals
}

#[test]
fn operators_are_told_what_mobs_are_up_to() {
    let mut t = sim("debug_goals");
    calm(&mut t);
    let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let pig = t.summon("pig", [3.5, -60.0, 3.5]).unwrap();
    let mut news = |t: &mut TestSim, ticks: u32| {
        while rx.try_recv().is_ok() {}
        for _ in 0..ticks {
            t.run_tick();
        }
        let (mut samples, mut goals) = (0, Vec::new());
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::DebugSample(s) => {
                    assert!(s[0] >= s[1] + s[2] && s[3] == s[0] - s[1] - s[2], "{s:?}");
                    samples += 1;
                }
                Event::DebugValue { of, what: 4, value: Some(value) } if *of == DebugOf::Entity(pig) => goals.push(read(value)),
                _ => {}
            }
        }
        (samples, goals)
    };
    t.handle(ToGame::DebugSubscriptions { id, asked: TICK_TIME | GOALS });
    assert_eq!(news(&mut t, 5), (0, vec![]), "nobody but operators");
    let name = t.players.get(&id).unwrap().snap.name.to_string();
    t.console_command(&format!("op {name}"), false);
    let (_, goals) = news(&mut t, 1);
    assert_eq!(goals.len(), 1);
    assert!(goals[0].contains(&(1, false, "PanicGoal".to_string())), "{goals:?}");
    // A sample a tick; its goals only when one starts or ends.
    let (samples, goals) = news(&mut t, 10);
    assert_eq!(samples, 10);
    assert!(goals.len() < 10 && goals.windows(2).all(|w| w[0] != w[1]));
    t.hurt_mob(pig, 1.0, DamageKind::PlayerAttack, Some(id));
    // (A pig does not find a place to run to at every try.)
    let (_, goals) = news(&mut t, 30);
    assert!(goals.iter().any(|g| g.contains(&(1, true, "PanicGoal".to_string()))), "{goals:?}");
    t.handle(ToGame::DebugSubscriptions { id, asked: 0 });
    assert_eq!(news(&mut t, 5), (0, vec![]));
}

#[test]
fn operators_are_told_what_is_in_a_brain() {
    let mut t = sim("debug_brains");
    calm(&mut t);
    let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let goat = t.summon("goat", [3.5, -60.0, 3.5]).unwrap();
    let name = t.players.get(&id).unwrap().snap.name.to_string();
    t.console_command(&format!("op {name}"), false);
    t.handle(ToGame::DebugSubscriptions { id, asked: 1 << 2 });
    while rx.try_recv().is_ok() {}
    let mut ran: Vec<String> = Vec::new();
    // Until the goat goes somewhere: it may well stand about for ten seconds first.
    for _ in 0..4000 {
        t.run_tick();
        while let Ok(e) = rx.try_recv() {
            let Event::DebugValue { of, what: 2, value: Some(value) } = &*e else { continue };
            assert_eq!(*of, DebugOf::Entity(goat));
            let mut r = Reader::new(value);
            assert_eq!((r.str(255).unwrap(), r.str(255).unwrap(), r.i32_be().unwrap()), ("goat", "", 0));
            assert_eq!((r.f32_be().unwrap(), r.f32_be().unwrap()), (10.0, 10.0));
            assert_eq!((r.str(255).unwrap(), r.bool().unwrap(), r.i32_be().unwrap()), ("", false, -1));
            let mut list = || (0..r.var().unwrap()).map(|_| r.str(1024).unwrap().to_string()).collect::<Vec<_>>();
            let (activities, tasks, memories, gossips) = (list(), list(), list(), list());
            assert_eq!(activities, ["core", "idle"]);
            assert!(memories.contains(&"attack_target: -".to_string()) || memories.contains(&"ram_target: -".to_string()), "{memories:?}");
            assert!(memories.is_sorted() && gossips.is_empty());
            ran.extend(tasks);
            assert_eq!((r.var().unwrap(), r.var().unwrap(), r.remaining()), (0, 0, 0));
        }
        if ran.iter().any(|t| t == "MoveToTargetSink") {
            break;
        }
    }
    ran.sort();
    ran.dedup();
    assert!(ran.iter().any(|t| t == "MoveToTargetSink"), "{ran:?}");
}

/// Reads a way as a client does: nodes of the way and what was looked at, open and closed.
fn read_path(value: &[u8]) -> (bool, i32, [Vec<[i32; 3]>; 4]) {
    let mut r = Reader::new(value);
    let (reached, next, _target) = (r.bool().unwrap(), r.i32_be().unwrap(), r.i64_be().unwrap());
    let nodes = [(); 4].map(|_| {
        let n = r.var().unwrap();
        (0..n)
            .map(|_| {
                let at = [(); 3].map(|_| r.i32_be().unwrap());
                let (_walked, malus) = (r.f32_be().unwrap(), r.f32_be().unwrap());
                let (_closed, ty, _f) = (r.bool().unwrap(), r.var().unwrap(), r.f32_be().unwrap());
                assert!((malus, ty) == (0.0, 2) || (malus, ty) == (0.0, 0), "walkable, or a target: {malus} {ty}");
                at
            })
            .collect()
    });
    assert_eq!((r.f32_be().unwrap(), r.var().unwrap() > 90, r.remaining()), (0.9 / 2.0, true, 0));
    (reached, next, nodes)
}

#[test]
fn operators_are_told_the_ways_of_mobs() {
    let mut t = sim("debug_paths");
    calm(&mut t);
    let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let name = t.players.get(&id).unwrap().snap.name.to_string();
    t.console_command(&format!("op {name}"), false);
    let pig = t.summon("pig", [6.5, -60.0, 0.5]).unwrap();
    t.console_command(&format!("item replace entity {name} weapon.mainhand with carrot"), false);
    t.handle(ToGame::DebugSubscriptions { id, asked: 1 << 5 });
    while rx.try_recv().is_ok() {}
    let mut ways = Vec::new();
    for _ in 0..200 {
        t.run_tick();
        while let Ok(e) = rx.try_recv() {
            let Event::DebugValue { of, what: 5, value } = &*e else { continue };
            assert_eq!(*of, DebugOf::Entity(pig));
            ways.push(value.as_deref().map(read_path));
        }
    }
    let (reached, next, [way, open, closed, targets]) = ways[0].as_ref().expect("a way first");
    assert_eq!((*reached, *next, way[0], targets[0]), (true, 1, [6, -60, 0], [0, -60, 0]));
    // (Pigs who follow food come within a block.)
    assert!(way.len() == 6 && open.len() > 5 && way[..5].iter().all(|n| closed.contains(n)), "{way:?} {open:?} {closed:?}");
    assert!(ways.last().unwrap().is_none(), "it stands beside the player");
}

/// An operator at the origin whose client is sent the chunks around it and asks for `asked`.
fn watcher(t: &mut TestSim, asked: u16) -> (i32, Rx) {
    calm(t);
    let (id, mut rx) = join(t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&id).unwrap().view = 4;
    let name = t.players.get(&id).unwrap().snap.name.to_string();
    t.console_command(&format!("op {name}"), false);
    t.handle(ToGame::DebugSubscriptions { id, asked });
    (0..2).for_each(|_| t.run_tick());
    while rx.try_recv().is_ok() {}
    (id, rx)
}

/// The values told since the last look.
fn values(rx: &mut Rx) -> Vec<(u8, DebugOf, Option<Vec<u8>>)> {
    let mut all = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::DebugValue { of, what, value } = &*e {
            all.push((*what, *of, value.as_ref().map(|v| v.to_vec())));
        }
    }
    all
}

#[test]
fn operators_are_told_what_blocks_and_chunks_are_about() {
    let mut t = sim("debug_places");
    let (_, mut rx) = watcher(&mut t, 1 << 7 | 1 << 8 | 1 << 11 | 1 << 12 | 1 << 13);
    super::villager_tests::wait_for_poi(&mut t);
    values(&mut rx);
    let (hive, ears) = (DebugOf::Block([3, -60, 3]), DebugOf::Block([20, -60, 3]));
    let bee = "{entity_data:{id:\"bee\"},min_ticks_in_hive:600,ticks_in_hive:0}";
    t.console_command("setblock 3 -61 3 campfire", false);
    t.console_command(&format!("setblock 3 -60 3 beehive[honey_level=5]{{bees:[{bee},{bee}]}}"), false);
    t.console_command("setblock 20 -60 3 calibrated_sculk_sensor", false);
    // Out of its sight.
    t.console_command("setblock 200 -60 3 composter", false);
    (0..2).for_each(|_| t.run_tick());
    let mut b = Vec::new();
    b.var(registry().network_id(registry().block_index(registry().block("beehive").unwrap().default)) as i32);
    b.extend([2, 5, 1]);
    let mut place = Vec::new();
    place.block_pos(3, -60, 3);
    place.extend([crate::game::mob::poi::Kind::Beehive as u8, 0]);
    let mut told = values(&mut rx);
    told.sort_by_key(|v| v.0);
    assert_eq!(told, [(7, hive, Some(b)), (8, hive, Some(place)), (13, ears, Some(vec![16]))]);
    // Once; and that they are gone.
    t.run_tick();
    assert_eq!(values(&mut rx), []);
    t.console_command("fill 3 -60 3 20 -60 3 air", false);
    (0..2).for_each(|_| t.run_tick());
    let mut told = values(&mut rx);
    told.sort_by_key(|v| v.0);
    assert_eq!(told, [(7, hive, None), (8, hive, None), (13, ears, None)]);
}

#[test]
fn operators_are_told_of_structures() {
    let extra = brain_tests::nbt(
        r#"{structures:{starts:{"minecraft:buried_treasure":{id:"minecraft:buried_treasure",Children:[{BB:[I;9,40,9,9,41,9]}]},
        "minecraft:pillager_outpost":{id:"minecraft:pillager_outpost",Children:[{BB:[I;0,64,0,15,90,15]},{BB:[I;16,60,0,31,63,15]}]}}}}"#,
    );
    let told = super::debug_views::structures_of(&extra);
    let mut b = Vec::new();
    let mut put = |numbers: &[i32], corners: [[i32; 3]; 2]| {
        numbers.iter().for_each(|&n| b.var(n));
        corners.iter().for_each(|c| b.block_pos(c[0], c[1], c[2]));
    };
    let chest = [[9, 40, 9], [9, 41, 9]];
    put(&[2], chest);
    put(&[1], chest);
    // (1 and 0: the first piece, and not. The ground is made to fit an outpost, 12 blocks around.)
    put(&[1], [[-12, 48, -12], [43, 102, 27]]);
    put(&[2], [[0, 64, 0], [15, 90, 15]]);
    put(&[1], [[16, 60, 0], [31, 63, 15]]);
    b.push(0);
    assert_eq!(told[..], b[..]);
    assert!(super::debug_views::structures_of(&brain_tests::nbt("{}")).is_empty());
}

#[test]
fn ways_of_updates_have_vanillas_numbers() {
    use super::update::{NORTH, UP, WEST};
    use super::wire_experiment::Orientation;
    let all: std::collections::BTreeSet<u8> = (0..2000).map(|_| Orientation::random().index()).collect();
    assert!(all.into_iter().eq(0..48));
    assert_eq!(Orientation::new(UP, NORTH, false).index(), 10);
    assert_eq!(Orientation::new(WEST, UP, true).index(), 37);
}

#[test]
fn operators_are_told_what_happens_to_blocks() {
    let mut t = sim("debug_events");
    let (id, mut rx) = watcher(&mut t, 1 << 6 | 1 << 14 | 1 << 15);
    let mut news = |t: &mut TestSim, line: &str| {
        t.console_command(line, false);
        t.run_tick();
        let (mut updates, mut events, mut passed) = (Vec::new(), Vec::new(), Vec::new());
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::DebugEvent { what: 14, value } => updates.push(value.to_vec()),
                Event::DebugEvent { what: 15, value } => events.push(value.to_vec()),
                Event::DebugValue { of: DebugOf::Block(p), what: 6, value } => passed.push((*p, value.as_ref().unwrap()[0])),
                _ => {}
            }
        }
        (updates, events, passed)
    };
    // The six around a new block, in the order they are updated; nobody listens yet.
    let (updates, events, passed) = news(&mut t, "setblock 5 -58 5 stone");
    let at = |x: i32, y: i32, z: i32| {
        let mut b = Vec::new();
        b.block_pos(x, y, z);
        b
    };
    assert!(updates.ends_with(&[at(4, -58, 5), at(6, -58, 5), at(5, -59, 5), at(5, -57, 5), at(5, -58, 4), at(5, -58, 6)]), "{updates:?}");
    assert_eq!(events.len(), 0);
    // The player stands in air...
    assert_eq!(passed, [([0, -60, 0], 2), ([0, -59, 0], 2)]);
    // ...then in water up to its feet, and what it hears is told as well.
    news(&mut t, "setblock 1 -60 3 sculk_sensor");
    let (_, _, passed) = news(&mut t, "setblock 0 -60 0 water");
    assert_eq!(passed, [([0, -60, 0], 1), ([0, -59, 0], 2)]);
    t.game_event(crate::game::gameevent::GameEvent::Eat, [2.5, -60.0, 0.5], GameCtx::by(id));
    let (_, events, _) = news(&mut t, "time query gametime");
    let mut eat = vec![crate::game::gameevent::GameEvent::Eat as u8];
    [2.5, -60.0, 0.5].iter().for_each(|&c| eat.f64_be(c));
    assert!(events.contains(&eat), "{events:?}");
}
