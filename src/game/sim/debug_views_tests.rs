//! What an operator's client is told of the server's insides (debug_views.rs).

use super::brain_tests::calm;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::DamageKind;
use crate::net::buf::Reader;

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
                Event::DebugValue { id, what: 4, value } if *id == pig => goals.push(read(value)),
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
    (0..200).for_each(|_| t.run_tick());
    let mut ran = Vec::new();
    while let Ok(e) = rx.try_recv() {
        let Event::DebugValue { id, what: 2, value } = &*e else { continue };
        assert_eq!(*id, goat);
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
    ran.sort();
    ran.dedup();
    assert!(ran.iter().any(|t| t == "MoveToTargetSink"), "{ran:?}");
}
