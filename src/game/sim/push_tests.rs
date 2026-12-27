//! Shoves between players and mobs that touch (`push_entities`, `Sim::players_push`), what teams
//! have to say about them and about blows, and who hears a mob. The numbers are what mobs without
//! AI get on a real vanilla 26.4.1 server (tools/parity/push_sweep.py).

use super::brain_tests::nbt;
use super::hit_push_tests::{Rx, standing, ticks};
use super::interact_tests::{drain, sounds, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::game::stance::pose;

/// A mob without AI at `x`, `z` from the player's feet.
fn still(t: &mut TestSim, kind: &str, x: f64, z: f64, y: f64, extra: &str) -> i32 {
    t.summon_nbt(kind, [0.5 + x, -60.0 + y, 0.5 + z], &nbt(&format!("{{NoAI:1b,OnGround:1b{extra}}}"))).unwrap()
}

fn cow_and_pig(t: &mut TestSim) -> Vec<i32> {
    vec![still(t, "cow", 0.5, 0.1, 0.0, ""), still(t, "pig", 0.3, 0.4, 0.0, "")]
}

/// What each of the mobs gets in a tick, on average of two: a player may be shoved out of reach
/// and slide back in turn.
fn shoves(t: &mut TestSim, p: i32, mobs: &[i32]) -> Vec<[f64; 2]> {
    let speeds = |t: &TestSim| mobs.iter().map(|m| t.mobs.list[m].vel).collect::<Vec<_>>();
    ticks(t, p, 12);
    let a = speeds(t);
    ticks(t, p, 2);
    a.iter().zip(speeds(t)).map(|(a, b)| [(b[0] - a[0]) / 2.0, (b[2] - a[2]) / 2.0]).collect()
}

#[track_caller]
fn assert_shoves(t: &mut TestSim, p: i32, mobs: &[i32], want: &[[f64; 2]]) {
    let got = shoves(t, p, mobs);
    let near = got.iter().flatten().zip(want.iter().flatten()).all(|(a, b)| (a - b).abs() < 3e-5);
    assert!(near && got.len() == want.len(), "{got:?}, vanilla: {want:?}");
}

pub(super) fn team(t: &mut TestSim, name: &str, rule: &str) {
    t.console_command(&format!("team add {name}"), false);
    t.console_command(&format!("team modify {name} collisionRule {rule}"), false);
}

pub(super) fn join_team(t: &mut TestSim, name: &str, mob: i32) {
    let u = t.mobs.list[&mob].uuid;
    t.console_command(&format!("team join {name} {u}"), false);
}

#[test]
fn a_player_and_mobs_shove_each_other_as_on_vanilla() {
    type Case = (&'static str, &'static [(&'static str, f64, f64, f64, &'static str)], &'static [[f64; 2]]);
    let cases: [Case; 9] = [
        ("cow", &[("cow", 0.5, 0.1, 0.0, "")], &[[0.07621, 0.01524]]),
        ("overhead", &[("cow", 0.4, 0.1, 1.6, "")], &[[0.06875, 0.01719]]),
        ("pair", &[("cow", 0.5, 0.1, 0.0, ""), ("pig", 0.3, 0.4, 0.0, "")], &[[0.09344, -0.03952], [0.02358, 0.12472]]),
        // Nothing moves a shulker, but it does shove others.
        ("shulker", &[("shulker", 0.7, 0.0, 0.0, ""), ("cow", 0.5, 0.1, 0.0, "")], &[[0.0, 0.0], [0.04086, 0.02231]]),
        // Bats neither shove nor are shoved.
        ("bat", &[("bat", 0.3, 0.1, 0.0, ""), ("cow", 0.5, 0.1, 0.0, "")], &[[0.0, 0.0], [0.07621, 0.01524]]),
        // Parrots leave players alone and vexes fly through everyone: only the player shoves.
        ("parrot", &[("parrot", 0.3, 0.1, 0.0, "")], &[[0.03027, 0.01009]]),
        ("vex", &[("vex", 0.3, 0.1, 0.0, "")], &[[0.03027, 0.01009]]),
        ("fox", &[("fox", 0.3, 0.1, 0.0, ",Sleeping:1b")], &[[0.02739, 0.00913]]),
        ("slime", &[("slime", 1.0, 0.4, 0.0, ",Size:3")], &[[0.1, 0.04]]),
    ];
    for (name, mobs, want) in cases {
        let (mut t, p, _rx) = standing(&format!("push_{name}"), Edition::Java);
        let mobs: Vec<i32> = mobs.iter().map(|m| still(&mut t, m.0, m.1, m.2, m.3, m.4)).collect();
        assert_shoves(&mut t, p, &mobs, want);
    }
}

#[test]
fn mobs_shove_each_other_and_a_mount_stays_put() {
    let (mut t, p, _rx) = standing("push_mobs", Edition::Java);
    t.players.get_mut(&p).unwrap().snap.pos.z = 9.5;
    let two = [still(&mut t, "fox", 0.3, 0.1, 0.0, ",Sleeping:1b"), still(&mut t, "cow", 0.5, 0.1, 0.0, "")];
    // A sleeper is only moved by its own push.
    assert_shoves(&mut t, p, &two, &[[-0.02236, 0.0], [0.02236, 0.0]]);

    let (mut t, p, _rx) = standing("push_mount", Edition::Java);
    let horse = still(&mut t, "horse", 0.6, 0.0, 0.0, ",Passengers:[{id:\"minecraft:pig\",NoAI:1b}]");
    let cow = still(&mut t, "cow", 0.6, 0.4, 0.0, "");
    assert_shoves(&mut t, p, &[horse, cow], &[[0.0, 0.0], [0.03873, 0.05744]]);
}

#[test]
fn nobody_on_a_ladder_is_shoved() {
    let ladder = |t: &mut TestSim, x: i32| {
        t.set_block(x, -60, 1, st("stone", &[]), true);
        t.set_block(x, -60, 0, st("ladder", &[("facing", "north")]), true);
    };
    let (mut t, p, _rx) = standing("push_ladder", Edition::Java);
    ladder(&mut t, 0);
    let cow = still(&mut t, "cow", 0.4, 0.1, 0.0, "");
    assert_shoves(&mut t, p, &[cow], &[[0.0, 0.0]]);

    // It still shoves others in its own tick.
    let (mut t, p, _rx) = standing("push_ladder_cow", Edition::Java);
    ladder(&mut t, 1);
    let (cow, pig) = (still(&mut t, "cow", 0.6, 0.1, 0.0, ""), still(&mut t, "pig", 0.3, 0.1, 0.0, ""));
    assert_shoves(&mut t, p, &[cow, pig], &[[0.0, 0.0], [0.03624, 0.02005]]);
}

#[test]
fn a_player_is_as_big_as_its_pose_and_its_scale() {
    let (mut t, p, _rx) = standing("push_pose", Edition::Java);
    let size = |t: &mut TestSim, pose, scale| {
        let pl = t.players.get_mut(&p).unwrap();
        pl.stance.pose = pose;
        t.console_command(&format!("attribute p1000 minecraft:scale base set {scale}"), false);
        // (The size follows at the end of the player's tick.)
        t.players.get_mut(&p).unwrap().fit_health();
        let pl = &t.players[&p];
        [pl.width(), pl.height(), pl.eye_height()].map(|v| (v * 1000.0).round() / 1000.0)
    };
    assert_eq!(size(&mut t, pose::STANDING, 1.0), [0.6, 1.8, 1.62]);
    assert_eq!(size(&mut t, pose::CROUCHING, 1.0), [0.6, 1.5, 1.27]);
    assert_eq!(size(&mut t, pose::SWIMMING, 1.0), [0.6, 0.6, 0.4]);
    assert_eq!(size(&mut t, pose::STANDING, 2.0), [1.2, 3.6, 3.24]);
    assert_eq!(size(&mut t, pose::SLEEPING, 2.0), [0.2, 0.2, 0.2]);
    // A cow over a head that ducks touches nobody.
    size(&mut t, pose::CROUCHING, 1.0);
    let cow = still(&mut t, "cow", 0.4, 0.1, 1.6, "");
    assert_shoves(&mut t, p, &[cow], &[[0.0, 0.0]]);
}

#[test]
fn teams_say_who_shoves_whom() {
    // Rule of the player's team, is the cow in it, what the two get.
    for (rule, cow_too, want) in [
        ("never", false, [[0.03651, -0.05477], [-0.03651, 0.05477]]),
        ("pushOwnTeam", true, [[0.03651, -0.05477], [0.01505, 0.12352]]),
        ("pushOtherTeams", true, [[0.07621, 0.01524], [0.0, 0.0]]),
    ] {
        let (mut t, p, _rx) = standing(&format!("push_team_{rule}"), Edition::Java);
        team(&mut t, "red", rule);
        t.console_command("team join red p1000", false);
        let mobs = cow_and_pig(&mut t);
        if cow_too {
            join_team(&mut t, "red", mobs[0]);
        }
        assert_shoves(&mut t, p, &mobs, &want);
    }
    let (mut t, p, _rx) = standing("push_two_teams", Edition::Java);
    team(&mut t, "red", "pushOtherTeams");
    team(&mut t, "blue", "pushOwnTeam");
    let mobs = cow_and_pig(&mut t);
    join_team(&mut t, "red", mobs[0]);
    join_team(&mut t, "blue", mobs[1]);
    assert_shoves(&mut t, p, &mobs, &[[0.0, 0.0], [0.05156, 0.06875]]);
}

#[test]
fn a_tame_animal_is_in_its_owners_team() {
    let (mut t, p, _rx) = standing("push_pet", Edition::Java);
    team(&mut t, "red", "pushOwnTeam");
    let owner = t.players[&p].snap.uuid;
    let (a, b) = owner.as_u64_pair();
    let ints = [(a >> 32) as i32, a as i32, (b >> 32) as i32, b as i32].map(|i| i.to_string()).join(",");
    let wolf = still(&mut t, "wolf", 0.3, 0.1, 0.0, &format!(",Owner:[I;{ints}]"));
    assert!(shoves(&mut t, p, &[wolf])[0][0] > 0.01, "no teams yet");
    t.console_command("team join red p1000", false);
    ticks(&mut t, p, 1);
    assert_shoves(&mut t, p, &[wolf], &[[0.0, 0.0]]);
    t.console_command("team leave p1000", false);
    ticks(&mut t, p, 1);
    assert!(shoves(&mut t, p, &[wolf])[0][0] > 0.01, "the player left the team");
}

#[test]
fn no_harm_among_friends_or_without_pvp() {
    let (mut t, p, _rx) = standing("friends", Edition::Java);
    let (q, _rx2) = super::environment_tests::join(&mut t, [3.5, -60.0, 0.5]);
    // Whatever it comes from: a blow, an arrow, a blast; also one's own.
    let harms = |t: &mut TestSim, from: i32| {
        [DamageKind::PlayerAttack, DamageKind::Arrow, DamageKind::PlayerExplosion].map(|kind| {
            let pl = t.players.get_mut(&p).unwrap();
            (pl.invulnerable, pl.health) = (0, 20.0);
            t.hurt(p, 1.0, kind, Some(from), 0.0)
        })
    };
    assert_eq!((harms(&mut t, q), harms(&mut t, p)), ([true; 3], [true; 3]));
    t.console_command("team add red", false);
    t.console_command("team join red @a", false);
    assert_eq!((harms(&mut t, q), harms(&mut t, p)), ([true; 3], [true; 3]), "friendly fire is on at first");
    t.console_command("team modify red friendlyFire false", false);
    assert_eq!((harms(&mut t, q), harms(&mut t, p)), ([false; 3], [false; 3]));
    let zombie = still(&mut t, "zombie", 0.0, 4.0, 0.0, "");
    assert_eq!(harms(&mut t, zombie), [true; 3], "mobs do as they like");
    t.console_command("team leave p1001", false);
    assert_eq!(harms(&mut t, q), [true; 3]);
    t.s.pvp = false;
    assert_eq!((harms(&mut t, q), harms(&mut t, p)), ([false; 3], [false; 3]));
    assert_eq!(harms(&mut t, zombie), [true; 3]);
}

#[test]
fn a_mob_leaves_the_players_of_its_team_alone() {
    let (mut t, p, _rx) = standing("team_mate", Edition::Java);
    survival(&mut t, p);
    t.console_command("team add red", false);
    t.console_command("team join red p1000", false);
    let z = t.summon_nbt("zombie", [0.5, -60.0, 6.5], &nbt("{OnGround:1b,equipment:{head:{id:\"stone\"}}}")).unwrap();
    join_team(&mut t, "red", z);
    ticks(&mut t, p, 200);
    assert_eq!((t.mobs.list[&z].target, t.players[&p].health), (None, 20.0));
    t.console_command("team leave p1000", false);
    for _ in 0..400 {
        ticks(&mut t, p, 1);
        if t.mobs.list[&z].target.is_some() {
            return;
        }
    }
    panic!("no longer its friend, but it does not care");
}

/// How often a player heard it.
fn heard(rx: &mut Rx, name: &str) -> usize {
    let ev = drain(rx);
    let mobs = ev.iter().filter(|e| matches!(&***e, Event::MobSound { java, .. } if *java == name)).count();
    mobs + sounds(&ev).iter().filter(|s| **s == name).count()
}

#[test]
fn java_players_hear_what_is_near_or_loud() {
    let (mut t, p, mut rx) = standing("earshot", Edition::Java);
    let mut hears = |t: &mut TestSim, at: f64, volume: f32| {
        let pos = [0.5, -60.0, 0.5 + at];
        t.broadcast(Event::Sound { java: "block.bell.use", bedrock: "", pos, volume, pitch: 1.0 });
        heard(&mut rx, "block.bell.use") > 0
    };
    assert_eq!([15.9, 16.1].map(|d| hears(&mut t, d, 1.0)), [true, false]);
    // A quiet one still goes 16 blocks, a loud one further.
    assert_eq!([15.9, 16.1].map(|d| hears(&mut t, d, 0.2)), [true, false]);
    assert_eq!([31.9, 32.1].map(|d| hears(&mut t, d, 2.0)), [true, false]);
    // Bedrock clients know by themselves how far each sound goes.
    t.players.get_mut(&p).unwrap().snap.edition = Edition::Bedrock;
    assert!(hears(&mut t, 40.0, 1.0));
}

#[test]
fn a_piglin_is_angry_once_and_then_busy() {
    let (mut t, p, mut rx) = standing("piglin_quiet", Edition::Java);
    survival(&mut t, p);
    let nbt = nbt("{OnGround:1b,IsImmuneToZombification:1b,equipment:{mainhand:{id:\"golden_sword\"}}}");
    let m = t.summon_nbt("piglin", [0.5, -60.0, 3.5], &nbt).unwrap();
    let mut angry = 0;
    for _ in 0..1200 {
        ticks(&mut t, p, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        angry += heard(&mut rx, "entity.piglin.angry");
    }
    assert_eq!(t.mobs.list[&m].ty, ty::PIGLIN);
    assert_eq!(angry, 1);
}

#[test]
fn animals_and_golems_speak_up_less_often_than_monsters() {
    let (mut t, ..) = standing("chatty", Edition::Java);
    for (kind, ticks) in [
        ("zombie", 80),
        ("cow", 120),
        ("armadillo", 120),
        ("wolf", 120),
        ("frog", 120),
        ("strider", 120),
        ("hoglin", 120),
        ("shulker", 120),
        ("snow_golem", 120),
        ("salmon", 120),
        ("squid", 120),
        ("guardian", 160),
        ("turtle", 200),
        ("camel", 400),
        ("zombie_horse", 400),
        ("ocelot", 900),
    ] {
        let m = still(&mut t, kind, 5.0, 0.0, 0.0, "");
        let m = t.mobs.list.remove(&m).unwrap();
        assert_eq!(m.b.ambient_sound_interval(&m), ticks, "{kind}");
    }
}

#[test]
fn some_mobs_have_the_voice_of_another() {
    use crate::game::mob::types_gen::SOUNDS;
    assert_eq!(SOUNDS[ty::CAVE_SPIDER as usize], SOUNDS[ty::SPIDER as usize]);
    assert_eq!(SOUNDS[ty::PUFFERFISH as usize][1..3], ["entity.puffer_fish.hurt", "entity.puffer_fish.death"]);
}

/// `max_entity_cramming`: a player hemmed in by too many is hurt as well, not only mobs.
#[test]
fn too_many_in_one_place_hurt_a_player() {
    let (mut t, p, _rx) = standing("push_cramming", Edition::Java);
    survival(&mut t, p);
    t.players.get_mut(&p).unwrap().spawn_protection = 0;
    cow_and_pig(&mut t);
    ticks(&mut t, p, 40);
    assert_eq!(t.players[&p].health, 20.0);
    t.console_command("gamerule max_entity_cramming 2", false);
    // (Once in four ticks, by chance; and the others are hurt and pushed away meanwhile.)
    for _ in 0..400 {
        t.players.get_mut(&p).unwrap().snap.pos = crate::game::Pos { x: 0.5, y: -60.0, z: 0.5, ..t.players[&p].snap.pos };
        for m in t.mobs.list.values_mut() {
            m.pos = [0.5, -60.0, 0.5];
            m.health = 10.0;
        }
        ticks(&mut t, p, 1);
        if t.players[&p].health < 20.0 {
            break;
        }
    }
    assert_eq!(t.players[&p].health, 14.0);
}

/// Players take their turns in the order in which they joined: what several could take goes to
/// the first of them.
#[test]
fn the_first_to_join_takes_what_all_can_reach() {
    let mut t = sim("first_takes");
    let ids: Vec<i32> = (0..12).map(|_| environment_tests::join(&mut t, [0.5, -60.0, 0.5])).map(|p| p.0).collect();
    for round in 0..4 {
        t.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
        t.players.values_mut().for_each(|p| p.xp_delay = 0);
        t.pickups(None);
        let score = |id: &i32| t.players[id].score;
        assert_eq!(ids.iter().map(score).collect::<Vec<_>>()[..3], [3 * (round + 1), 0, 0]);
    }
}
