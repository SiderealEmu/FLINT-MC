//! What others hear of a player who is hurt, and moves that cross a teleport.

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;

fn names(rx: &mut Rx) -> Vec<&'static str> {
    drain(rx).iter().filter_map(|e| if let Event::MobSound { java, source: 7, .. } = &**e { Some(*java) } else { None }).collect()
}

#[test]
fn others_hear_a_player_get_hurt_and_die() {
    let mut s = sim("player_hurt_sounds");
    let (id, mut own) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let (_, mut other) = join(&mut s, [4.5, -60.0, 0.5]);
    names(&mut other);
    for (kind, sound) in [
        (DamageKind::Cactus, "entity.player.hurt"),
        (DamageKind::Drown, "entity.player.hurt_drown"),
        (DamageKind::Lava, "entity.player.hurt_on_fire"),
        (DamageKind::Freeze, "entity.player.hurt_freeze"),
    ] {
        s.players.get_mut(&id).unwrap().invulnerable = 0;
        s.hurt(id, 1.0, kind, None, 0.0);
        assert_eq!(names(&mut other), [sound], "{kind:?}");
    }
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    s.hurt(id, 100.0, DamageKind::Cactus, None, 0.0);
    assert_eq!(names(&mut other), ["entity.player.death"]);
    assert!(names(&mut own).is_empty(), "its own client makes them");
}

#[test]
fn a_move_that_crossed_a_teleport_is_no_fall() {
    let mut s = sim("crossed_teleport");
    let (id, _own) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let at = |y: f64, on_ground: bool| Pos { x: 0.5, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground };
    s.teleport_ent(id, [0.5, -20.0, 0.5], None);
    s.handle(ToGame::Move { id, pos: at(-22.0, false), placed: 1, turns: false });
    // Sent to the ground while its next position is on the way.
    s.teleport_ent(id, [0.5, -60.0, 0.5], None);
    s.handle(ToGame::Move { id, pos: at(-24.0, false), placed: 1, turns: false });
    assert_eq!(s.players[&id].snap.pos.y, -60.0, "it stays where it was put");
    s.handle(ToGame::Move { id, pos: at(-60.0, true), placed: 2, turns: false });
    let p = &s.players[&id];
    assert!(p.health == 20.0 && !p.dead && p.snap.pos.on_ground, "unhurt");
    // A connection that never catches up is believed after two seconds.
    for _ in 0..41 {
        s.handle(ToGame::Move { id, pos: at(-59.0, false), placed: 1, turns: false });
    }
    assert_eq!(s.players[&id].snap.pos.y, -59.0);
}

/// `Player.giveExperienceLevels`: levels 5, 10, 15.. are heard by all, five seconds apart.
#[test]
fn every_fifth_level_is_heard() {
    let mut s = sim("level_up_sound");
    let (id, mut own) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut other) = join(&mut s, [4.5, -60.0, 0.5]);
    s.flush();
    names(&mut own);
    names(&mut other);
    let mut give = |s: &mut Sim, age: u32, n: i32| {
        let p = s.players.get_mut(&id).unwrap();
        p.age = age;
        p.give_levels(n);
        s.flush();
        assert_eq!(names(&mut own), names(&mut other), "the player hears it too");
        s.players[&id].level_up_age == age
    };
    assert!(!give(&mut s, 50, 5), "not in the first five seconds");
    assert!(!give(&mut s, 200, 4), "level 9");
    assert!(give(&mut s, 210, 1), "level 10");
    assert!(!give(&mut s, 250, 5), "too soon");
    assert!(give(&mut s, 400, 15), "level 30");
    assert!(!give(&mut s, 600, -10), "levels taken away");
    // Vanilla: the level that was begun stays, down to level 0 as well; below it all is gone.
    let p = s.players.get_mut(&id).unwrap();
    p.xp_progress = 0.5;
    p.give_levels(-20);
    assert_eq!((p.xp_level, p.xp_progress), (0, 0.5));
    p.give_levels(-1);
    assert_eq!((p.xp_level, p.xp_progress, p.xp_total), (0, 0.0, 0));
    p.give_levels(20);
    // Points that fill the bar count as well.
    let p = s.players.get_mut(&id).unwrap();
    p.age = 800;
    p.give_xp((20..25).map(Player::xp_needed).sum::<i32>() + 1);
    assert_eq!((p.xp_level, p.level_up), (25, Some(25.0 / 30.0 * 0.75)));
}

/// Lit furnaces and campfires crackle from the server for Bedrock players: at once and every
/// one to five seconds, and about every fifty ticks.
#[test]
fn fires_are_heard_on_bedrock() {
    let mut s = sim("fires_heard");
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.set_block_flags([3, -60, 0], st("smoker", &[]), fl::ALL);
    s.load_container([3, -60, 0]);
    s.refresh_tickers();
    let mut heard = |s: &mut Sim, ticks: usize| {
        let mut at: Vec<(usize, &'static str)> = Vec::new();
        for t in 0..ticks {
            s.tick_machines();
            at.extend(drain(&mut rx).iter().filter_map(|e| {
                let Event::LevelSound { name, pos, .. } = &**e else { return None };
                // Mojang's campfires are heard from their logs.
                assert_eq!(pos[1], if name.contains("campfire") { -59.8 } else { -59.5 }, "{name}");
                Some((t, *name))
            }));
        }
        at
    };
    assert!(heard(&mut s, 50).is_empty(), "nothing burns");
    let c = s.containers.get_mut(&[3, -60, 0]).unwrap();
    let Some(crate::game::machine::Machine::Furnace(f)) = &mut c.machine else { panic!() };
    (f.lit_remaining, f.lit_total) = (2001, 2001);
    let at = heard(&mut s, 2100);
    assert_eq!(at[0], (0, "block.smoker.smoke"));
    assert!(at.windows(2).all(|w| (20..=100).contains(&(w[1].0 - w[0].0))), "{at:?}");
    assert!((20..=100).contains(&at.len()) && at.last().unwrap().0 < 2001, "{at:?}");

    s.set_block_flags([3, -60, 0], st("campfire", &[]), fl::ALL);
    s.load_container([3, -60, 0]);
    s.refresh_tickers();
    let n = heard(&mut s, 10_000).iter().filter(|e| e.1 == "block.campfire.crackle").count();
    assert!((120..300).contains(&n), "{n}");
}
