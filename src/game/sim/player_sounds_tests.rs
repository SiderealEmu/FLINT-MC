//! What others hear of a player who is hurt, and moves that cross a teleport.

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::redstone_tests::sim;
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
    s.handle(ToGame::Move { id, pos: at(-22.0, false), placed: 1 });
    // Sent to the ground while its next position is on the way.
    s.teleport_ent(id, [0.5, -60.0, 0.5], None);
    s.handle(ToGame::Move { id, pos: at(-24.0, false), placed: 1 });
    assert_eq!(s.players[&id].snap.pos.y, -60.0, "it stays where it was put");
    s.handle(ToGame::Move { id, pos: at(-60.0, true), placed: 2 });
    let p = &s.players[&id];
    assert!(p.health == 20.0 && !p.dead && p.snap.pos.on_ground, "unhurt");
    // A connection that never catches up is believed after two seconds.
    for _ in 0..41 {
        s.handle(ToGame::Move { id, pos: at(-59.0, false), placed: 1 });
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
    // Points that fill the bar count as well.
    let p = s.players.get_mut(&id).unwrap();
    p.age = 800;
    p.give_xp((20..25).map(Player::xp_needed).sum::<i32>() + 1);
    assert_eq!((p.xp_level, p.level_up), (25, Some(25.0 / 30.0 * 0.75)));
}
