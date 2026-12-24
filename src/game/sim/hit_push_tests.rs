//! What the blows of mobs do to players: the push, the tilt of the view, the difficulty
//! (sim/player_motion.rs, `Sim::hurt`). The numbers are what a real vanilla 26.4.1 server
//! sends for the same blows.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::interact_tests::drain;
use super::redstone_tests::{TestSim, sim, stack};
use super::shulker_tests::run;
use super::*;

pub(super) type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn sent(rx: &mut Rx) -> (Vec<[f64; 3]>, Vec<f32>) {
    let (mut motions, mut tilts) = (Vec::new(), Vec::new());
    for e in drain(rx) {
        match *e {
            Event::Velocity(v) => motions.push(v.map(|c| (c * 1000.0).round() / 1000.0)),
            Event::HurtTilt { yaw } => tilts.push(yaw),
            _ => {}
        }
    }
    (motions, tilts)
}

/// A player on the ground at the origin, looking south, that has stood there for a while.
pub(super) fn standing(name: &str, edition: Edition) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().snap.edition = edition;
    ticks(&mut t, p, 5);
    drain(&mut rx);
    (t, p, rx)
}

pub(super) fn ticks(t: &mut TestSim, p: i32, n: u32) {
    for _ in 0..n {
        // In the order of `run_tick`: the mobs, then what they did to the player is told, then
        // the player's own turn.
        t.turns_due = true;
        run(t, 1);
        t.tell_of_players();
        t.turns_due = false;
        t.player_server_motion(p);
        t.players_meet_others();
    }
}

fn hurt(t: &mut TestSim, p: i32, kind: DamageKind, from: Option<[f64; 3]>) -> bool {
    t.eng.damage_from = from.map(|f| super::shield::DamageFrom::at(f, None));
    t.hurt(p, 1.0, kind, None, 0.0)
}

#[test]
fn a_blow_throws_a_player_back_on_both_editions() {
    for ed in [Edition::Java, Edition::Bedrock] {
        let (mut t, p, mut rx) = standing(&format!("motion_blow_{ed:?}"), ed);
        assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
        // The view tilts by where it came from: straight ahead. The motion is told once a tick.
        // (A hair less than 90: vanilla turns radians to degrees with floats.)
        assert_eq!(sent(&mut rx), (vec![], vec![f32::from_bits(0x42b3_ffff)]), "{ed:?}");
        t.tell_of_players();
        // Away from the south, 0.4 up less half of a standing player's 0.078 down.
        assert_eq!(sent(&mut rx), (vec![[0.0, 0.361, -0.4]], vec![]), "{ed:?}");
        // The next one inside half a second pushes nobody.
        assert!(!hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
        t.tell_of_players();
        assert_eq!(sent(&mut rx).0.len(), 0, "{ed:?}");
        // Half a second later nothing is left of the first push.
        ticks(&mut t, p, 20);
        t.players.get_mut(&p).unwrap().invulnerable = 0;
        assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([-2.5, -60.0, 0.5])));
        t.tell_of_players();
        assert_eq!(sent(&mut rx).0, [[0.4, 0.361, 0.0]], "{ed:?}: from the west");
    }
}

#[test]
fn knockback_resistance_holds_a_player_down() {
    let (mut t, p, mut rx) = standing("motion_resist", Edition::Java);
    let pl = t.players.get_mut(&p).unwrap();
    for (slot, item) in [
        (inventory::HEAD, "netherite_helmet"),
        (inventory::CHEST, "netherite_chestplate"),
        (inventory::LEGS, "netherite_leggings"),
        (inventory::FEET, "netherite_boots"),
    ] {
        pl.inv.set(slot, stack(item, 1));
    }
    pl.dress();
    assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
    t.tell_of_players();
    assert_eq!(sent(&mut rx).0, [[0.0, 0.201, -0.24]], "four pieces of netherite take 40%");
}

#[test]
fn zombies_knock_players_back() {
    let (mut t, p, mut rx) = standing("motion_zombie", Edition::Java);
    t.summon_nbt("zombie", [0.5, -60.0, 1.8], &nbt("{PersistenceRequired:1b}")).unwrap();
    for _ in 0..200 {
        ticks(&mut t, p, 1);
        if t.players[&p].health < 20.0 {
            break;
        }
    }
    let (motions, tilts) = sent(&mut rx);
    assert_eq!((motions.len(), tilts.len()), (1, 1));
    // The zombie also brushes against the player, which adds a little (vanilla: up to 0.48).
    // It may have come round a little by the time it hits.
    let v = motions[0];
    assert!(v[1] == 0.361 && (0.39..=0.5).contains(&f64::hypot(v[0], v[2])), "{v:?}");
}

/// `Player.hurtServer` with a damage type's `scaling`.
#[test]
fn mobs_and_blasts_hurt_by_the_difficulty() {
    let (mut t, p, _rx) = standing("motion_difficulty", Edition::Java);
    let zombie = t.summon_nbt("zombie", [0.5, -60.0, 9.5], &nbt("{NoAI:1b}")).unwrap();
    let mut lost = |amount: f32, kind, attacker, difficulty| {
        t.s.difficulty = difficulty;
        let pl = t.players.get_mut(&p).unwrap();
        (pl.health, pl.invulnerable) = (20.0, 0);
        t.hurt(p, amount, kind, attacker, 0.0);
        20.0 - t.players[&p].health
    };
    let by_difficulty = [0, 1, 2, 3];
    assert_eq!(by_difficulty.map(|d| lost(6.0, DamageKind::MobAttack, Some(zombie), d)), [0.0, 4.0, 6.0, 9.0]);
    assert_eq!(lost(1.0, DamageKind::MobAttack, Some(zombie), 1), 1.0, "easy never adds to it");
    // Whatever a mob had a hand in counts; the same without one is the same for all.
    assert_eq!(by_difficulty.map(|d| lost(6.0, DamageKind::Arrow, Some(zombie), d)), [0.0, 4.0, 6.0, 9.0]);
    assert_eq!(by_difficulty.map(|d| lost(6.0, DamageKind::Arrow, None, d)), [6.0; 4]);
    // Blasts go by it whoever set them off.
    assert_eq!(by_difficulty.map(|d| lost(6.0, DamageKind::Explosion, None, d)), [0.0, 4.0, 6.0, 9.0]);
}

/// Only snowballs are in `knocks_back_players_even_with_zero_damage`.
#[test]
fn snowballs_push_players_and_eggs_do_not() {
    use crate::game::mob::types_gen::id as ty;
    for (thrown, pushed) in [(ty::SNOWBALL, 1), (ty::EGG, 0), (ty::ENDER_PEARL, 0)] {
        let (mut t, p, mut rx) = standing(&format!("motion_thrown_{thrown}"), Edition::Java);
        super::projectile_block_tests::launch(&mut t, thrown, [0.5, -59.0, 4.5], [0.0, 0.0, -1.0], 1.0);
        ticks(&mut t, p, 10);
        let (motions, tilts) = sent(&mut rx);
        assert_eq!((motions.len(), tilts.len()), (pushed, pushed), "{thrown}");
        assert_eq!(t.players[&p].health, 20.0);
    }
}

/// `ServerPlayer.hurtServer`: who may not hurt somebody does not push them with snowballs either.
#[test]
fn snowballs_among_players_follow_the_pvp_rule() {
    let (mut t, p, mut rx) = standing("motion_thrown_pvp", Edition::Java);
    let (by, _other) = join(&mut t, [0.5, -60.0, 8.5]);
    let thrower = t.players[&by].snap.uuid.as_u128();
    let ints = [96, 64, 32, 0].map(|b| ((thrower >> b) as u32 as i32).to_string()).join(",");
    for (pvp, pushed) in [(false, 0), (true, 1)] {
        t.console_command(&format!("gamerule pvp {pvp}"), false);
        t.summon_nbt("snowball", [0.5, -59.0, 4.5], &nbt(&format!("{{Motion:[0d,0d,-1d],Owner:[I;{ints}]}}"))).unwrap();
        ticks(&mut t, p, 10);
        let (motions, tilts) = sent(&mut rx);
        assert_eq!((motions.len(), tilts.len()), (pushed, pushed), "pvp {pvp}");
    }
}

/// Mobs hit in the same tick by different players: each tells the others, but goes after its own.
#[test]
fn each_of_a_crowd_goes_after_who_hit_it() {
    let mut t = sim("hit-crowd");
    calm(&mut t);
    let players: Vec<_> = (0..4).map(|i| join(&mut t, [i as f64 * 6.0 + 0.5, -60.0, 0.5])).collect();
    let zombies: Vec<_> = (0..4).map(|i| t.summon("zombie", [i as f64 * 6.0 + 0.5, -60.0, 6.5]).unwrap()).collect();
    let idle = t.summon("zombie", [9.5, -60.0, 12.5]).unwrap();
    run(&mut t, 1);
    for (z, (p, _)) in zombies.iter().zip(&players) {
        t.hurt_mob(*z, 1.0, DamageKind::PlayerAttack, Some(*p));
    }
    run(&mut t, 3);
    for (z, (p, _)) in zombies.iter().zip(&players) {
        assert_eq!(t.mobs.list[z].target, Some(*p));
    }
    assert!(t.mobs.list[&idle].target.is_some(), "told by one of the others");
}
