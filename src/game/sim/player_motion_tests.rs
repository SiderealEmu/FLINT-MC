//! What a hurt does to a player's motion (sim/player_motion.rs). The numbers are what a real
//! vanilla 26.4.1 server sends for the same blows.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::interact_tests::drain;
use super::redstone_tests::{TestSim, sim, stack};
use super::shulker_tests::run;
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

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
fn standing(name: &str, edition: Edition) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().snap.edition = edition;
    ticks(&mut t, p, 5);
    drain(&mut rx);
    (t, p, rx)
}

fn ticks(t: &mut TestSim, p: i32, n: u32) {
    for _ in 0..n {
        t.player_motion_tick(p);
        run(t, 1);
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
        assert_eq!(sent(&mut rx), (vec![], vec![90.0]), "{ed:?}");
        t.player_motion_tick(p);
        // Away from the south, 0.4 up less half of a standing player's 0.078 down.
        assert_eq!(sent(&mut rx), (vec![[0.0, 0.361, -0.4]], vec![]), "{ed:?}");
        // The next one inside half a second pushes nobody.
        assert!(!hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
        t.player_motion_tick(p);
        assert_eq!(sent(&mut rx).0.len(), 0, "{ed:?}");
        // Half a second later nothing is left of the first push.
        ticks(&mut t, p, 20);
        t.players.get_mut(&p).unwrap().invulnerable = 0;
        assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([-2.5, -60.0, 0.5])));
        t.player_motion_tick(p);
        assert_eq!(sent(&mut rx).0, [[0.4, 0.361, 0.0]], "{ed:?}: from the west");
    }
}

#[test]
fn a_hurt_without_direction_stops_java_players_only() {
    let (mut t, p, mut rx) = standing("motion_plain", Edition::Java);
    assert!(hurt(&mut t, p, DamageKind::Generic, None));
    t.player_motion_tick(p);
    assert_eq!(sent(&mut rx), (vec![[0.0, -0.078, 0.0]], vec![]), "the motion of someone who stands");
    // Drowning leaves the motion alone.
    t.players.get_mut(&p).unwrap().invulnerable = 0;
    assert!(hurt(&mut t, p, DamageKind::Drown, None));
    t.player_motion_tick(p);
    assert_eq!(sent(&mut rx).0.len(), 0);
    let (mut t, p, mut rx) = standing("motion_plain_b", Edition::Bedrock);
    assert!(hurt(&mut t, p, DamageKind::Generic, None));
    t.player_motion_tick(p);
    assert_eq!(sent(&mut rx).0.len(), 0, "Mojang's Bedrock server sends no motion without a push");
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
    pl.refresh_attrs();
    assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
    t.player_motion_tick(p);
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

#[test]
fn a_push_is_not_a_jump() {
    let (mut t, p, mut rx) = standing("motion_lift", Edition::Java);
    assert!(hurt(&mut t, p, DamageKind::MobAttack, Some([0.5, -60.0, 3.5])));
    ticks(&mut t, p, 1);
    drain(&mut rx);
    // The player's game takes off with the push.
    let at = |y: f64, z: f64, on_ground: bool| Pos { x: 0.5, y, z, yaw: 0.0, pitch: 0.0, on_ground };
    t.moved(p, at(-59.64, 0.1, false));
    let v = t.players[&p].melee.server_vel;
    assert!((v[1] - (0.3608 - 0.08) * 0.98).abs() < 1.0e-3, "gravity, and no 0.42 of a jump: {v:?}");
    // A jump of its own is one.
    ticks(&mut t, p, 30);
    t.moved(p, at(-60.0, 0.0, true));
    ticks(&mut t, p, 2);
    t.moved(p, at(-59.58, 0.0, false));
    assert_eq!(t.players[&p].melee.server_vel[1], 0.42_f32 as f64);
}

#[test]
fn falling_and_riding_players() {
    let (mut t, p, _rx) = standing("motion_fall", Edition::Java);
    t.players.get_mut(&p).unwrap().snap.pos.on_ground = false;
    ticks(&mut t, p, 200);
    let v = t.players[&p].melee.server_vel;
    assert!((v[1] + 3.92).abs() < 0.1, "a long fall ends at 3.92 blocks a tick: {v:?}");
    t.players.get_mut(&p).unwrap().melee.server_vel = [1.0, 0.0, 0.0];
    ticks(&mut t, p, 1);
    assert!((t.players[&p].melee.server_vel[0] - 0.91).abs() < 1.0e-6, "drag in the air");
    let pl = t.players.get_mut(&p).unwrap();
    pl.snap.pos.on_ground = true;
    pl.melee.server_vel = [1.0, 0.0, 0.0];
    ticks(&mut t, p, 1);
    assert!((t.players[&p].melee.server_vel[0] - 0.546).abs() < 1.0e-6, "friction on the ground");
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
