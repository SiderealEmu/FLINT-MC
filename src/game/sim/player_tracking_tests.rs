//! Which players are shown to whom (player_tracking.rs).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::riding_tests::mob_at;
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// The bodies that came (+) and went (-) since the last time.
fn told(rx: &mut Rx) -> Vec<i32> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::PlayerShown(p, _) => v.push(p.id),
            Event::PlayersHidden(l) => v.extend(l.iter().map(|id| -id)),
            _ => {}
        }
    }
    v
}

fn put(t: &mut TestSim, id: i32, x: f64, z: f64) {
    let p = t.players.get_mut(&id).unwrap();
    (p.snap.pos.x, p.snap.pos.z) = (x, z);
    t.track_players();
}

#[test]
fn players_come_and_go_with_distance() {
    let mut t = sim("track-players");
    t.s.view_distance = 10;
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![b], vec![a]));
    // As far as the view goes, as the crow flies: 10 chunks.
    put(&mut t, b, 160.5, 0.5);
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![], vec![]));
    put(&mut t, b, 160.6, 0.5);
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![-b], vec![-a]));
    put(&mut t, b, 114.5, 114.5);
    assert_eq!(told(&mut ra), Vec::<i32>::new(), "too far on the diagonal");
    put(&mut t, b, 113.5, 113.5);
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![b], vec![a]));
    // Each sees as far as their own view goes.
    t.players.get_mut(&a).unwrap().chunk_radius = 4;
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![-b], vec![]));
    // Someone who logs off is gone for good.
    t.players.remove(&a);
    t.track_players();
    assert!(t.players[&b].sees.is_empty());
}

#[test]
fn spectators_are_for_spectators() {
    let mut t = sim("track-spectators");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.track_players();
    told(&mut ra);
    told(&mut rb);
    t.console_command(&format!("gamemode spectator p{b}"), false);
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![-b], vec![]), "a spectator sees, and is not seen");
    t.console_command(&format!("gamemode spectator p{a}"), false);
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![b], vec![]));
    // Looking through a cow's eyes, there is nobody to see.
    let cow = mob_at(&mut t, "cow", [4.5, -60.0, 0.5]);
    t.set_camera(b, Some(cow));
    t.track_players();
    assert_eq!(told(&mut ra), vec![-b]);
    t.set_camera(b, None);
    t.console_command(&format!("gamemode survival p{b}"), false);
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![b], vec![-a]));
}

#[test]
fn a_body_comes_with_what_it_is_doing() {
    let mut t = sim("track-doing");
    t.s.view_distance = 20;
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut t, [340.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [340.5, -60.0, 0.5]);
    assert!(t.start_riding(b, pig, true));
    t.players.get_mut(&b).unwrap().using = Some(Using { hand: 1, start: 0, item: 1 });
    t.track_mobs();
    while ra.try_recv().is_ok() {}
    // Seen from 300 blocks away, and so is the pig, which is not without its rider.
    put(&mut t, a, 40.5, 0.5);
    t.track_mobs();
    assert!(t.players[&a].sees == [b] && t.mobs.seen[&a].contains(&pig));
    let mut evs = Vec::new();
    while let Ok(e) = ra.try_recv() {
        evs.push(e);
    }
    let at = |f: &dyn Fn(&Event) -> bool| evs.iter().position(|e| f(e)).expect("told");
    let shown = at(&|e| matches!(e, Event::PlayerShown(p, _) if p.id == b));
    assert!(shown < at(&|e| matches!(e, Event::Using { id, hand: Some(1) } if *id == b)));
    assert!(shown < at(&|e| matches!(e, Event::MobUpdates(l) if matches!(&l[..], [mob::track::MobUpdate::Passengers { id, list, .. }] if *id == pig && list[..] == [b]))));
    assert!(shown < at(&|e| matches!(e, Event::MobsShown(l) if l[0].id == pig && l[0].passengers == [b])));
    t.stop_riding(b);
    t.track_mobs();
    assert!(!t.mobs.seen[&a].contains(&pig));
}

#[test]
fn the_dead_leave_the_world_after_a_second() {
    let mut t = sim("track-dead");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    let cow = mob_at(&mut t, "cow", [4.5, -60.0, 0.5]);
    t.track_players();
    t.track_mobs();
    let p = t.players.get_mut(&b).unwrap();
    (p.dead, p.death_ticks) = (true, 18);
    told(&mut ra);
    told(&mut rb);
    t.tick_player(b);
    t.track_players();
    assert_eq!((told(&mut ra), told(&mut rb)), (Vec::<i32>::new(), Vec::<i32>::new()));
    t.tick_player(b);
    assert!(rb.try_recv().is_ok_and(|e| matches!(*e, Event::Poof { .. })));
    assert!(rb.try_recv().is_ok_and(|e| matches!(&*e, Event::PlayersHidden(l) if l[..] == [a])), "behind the death screen there is nobody");
    assert!(rb.try_recv().is_ok_and(|e| matches!(&*e, Event::MobsHidden(l) if l[..] == [cow])));
    t.track_players();
    t.track_mobs();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![-b], vec![]));
    assert!(!t.mobs.seen.contains_key(&b));
    t.respawn(b);
    t.track_mobs();
    assert_eq!((told(&mut ra), told(&mut rb)), (vec![b], vec![a]));
    assert!(t.mobs.seen[&b].contains(&cow));
}

/// Around a body that is gone nobody watches the blocks and nobody stands on anybody's locator bar;
/// what its player does goes unanswered, and what it earns shows after the rebirth.
#[test]
fn the_world_stands_still_behind_the_death_screen() {
    let mut t = sim("track-dead-world");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 40.5]);
    for id in [a, b] {
        let p = t.players.get_mut(&id).unwrap();
        (p.age, p.view) = (1, 10);
    }
    t.rules.set("locator_bar", 1);
    // What the player hears of a block, how often it is answered, and the news of its locator bar.
    let news = |rx: &mut Rx| {
        let (mut blocks, mut answers, mut bar) = (0, 0, Vec::new());
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::BlockChanged { .. } | Event::BlocksChanged(_) => blocks += 1,
                Event::BlockAck(_) => answers += 1,
                Event::Cmd(c) => {
                    if let command_out::CmdEvent::Waypoints { batch, picks } = &**c {
                        bar.extend(picks.iter().map(|&i| batch.msgs[i as usize].op));
                    }
                }
                _ => {}
            }
        }
        (blocks, answers, bar)
    };
    let stone = kind::default_state("stone");
    let turn = |t: &mut TestSim, y: i32| {
        t.set_block(1, y, 1, stone, true);
        t.ack(b, 1);
        t.flush();
        t.tick_waypoints();
    };
    turn(&mut t, -59);
    let _ = (news(&mut ra), news(&mut rb));
    let p = t.players.get_mut(&b).unwrap();
    (p.dead, p.death_ticks) = (true, 10);
    turn(&mut t, -58);
    let (blocks, answers, _) = news(&mut rb);
    assert_eq!((blocks, answers), (1, 0), "the body still lies there");
    t.players.get_mut(&b).unwrap().death_ticks = 20;
    turn(&mut t, -57);
    assert_eq!(news(&mut rb), (0, 0, vec![1]));
    let (blocks, _, bar) = news(&mut ra);
    assert_eq!((blocks, bar), (2, vec![1]));
    let age = t.players[&b].age;
    t.player_in_level(b);
    assert_eq!(t.players[&b].age, age, "it ages no more");
    t.respawn(b);
    t.players.get_mut(&b).unwrap().age = 1;
    let _ = (news(&mut ra), news(&mut rb));
    turn(&mut t, -56);
    assert_eq!(news(&mut rb), (1, 1, vec![0]));
    assert_eq!(news(&mut ra).2, [0]);
}

/// How long a tick's look takes with a thousand players who all move
/// (`cargo test --release -- --ignored a_thousand_players --nocapture`).
#[test]
#[ignore]
fn a_thousand_players() {
    for spread in [100.0, 2000.0] {
        let mut t = sim("track-thousand");
        let (mut ids, mut rxs) = (Vec::new(), Vec::new());
        for _ in 0..1000 {
            let (id, rx) = join(&mut t, [fastrand::f64() * spread, -60.0, fastrand::f64() * spread]);
            ids.push(id);
            rxs.push(rx);
        }
        t.track_players();
        let from = std::time::Instant::now();
        for _ in 0..100 {
            for id in &ids {
                let p = t.players.get_mut(id).unwrap();
                p.snap.pos.x += fastrand::f64() * 0.4 - 0.2;
            }
            t.track_players();
        }
        println!("spread over {spread} blocks: {:?} a tick", from.elapsed() / 100);
    }
}
