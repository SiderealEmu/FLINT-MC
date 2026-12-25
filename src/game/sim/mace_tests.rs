//! The mace's smash attack (mace.rs) on the flat test world (players stand at y = -60).

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, sounds, survival};
use super::redstone_tests::{TestSim, sim, stack};
use super::*;

/// An attacker in the air above a victim, a bystander two blocks to the side of it.
struct Smash {
    s: TestSim,
    a: i32,
    v: i32,
    b: i32,
    arx: Rx,
    brx: Rx,
}

fn smash(name: &str, enchant: &[(&str, i32)]) -> Smash {
    let mut s = sim(name);
    let (a, arx) = join(&mut s, [0.5, -58.5, 0.5]);
    let (v, _) = join(&mut s, [0.5, -60.0, 1.5]);
    let (b, brx) = join(&mut s, [2.5, -60.0, 1.5]);
    for id in [a, v, b] {
        survival(&mut s, id);
    }
    let mut mace = stack("mace", 1);
    let list: Vec<_> = enchant.iter().map(|(n, l)| (crate::game::enchant::by_key(n).unwrap().id, *l)).collect();
    if !list.is_empty() {
        crate::game::enchant::write(&mut mace, "enchantments", &list);
    }
    let p = s.players.get_mut(&a).unwrap();
    p.inv.set(0, mace);
    p.last_held = p.inv.held().id;
    p.dress();
    p.snap.pos.on_ground = false;
    p.melee.grounded = false;
    p.attack_ticker = 1000;
    let v_ = s.players.get_mut(&v).unwrap();
    (v_.health, v_.absorption) = (20.0, 1000.0);
    let mut t = Smash { s, a, v, b, arx, brx };
    drain(&mut t.arx);
    drain(&mut t.brx);
    t
}

impl Smash {
    /// The damage of a hit after falling this far.
    fn hit(&mut self, fall: f64) -> f32 {
        let p = self.s.players.get_mut(&self.a).unwrap();
        (p.fall_distance, p.attack_ticker) = (fall, 1000);
        let left = |t: &Smash| t.s.players[&t.v].health + t.s.players[&t.v].absorption;
        let before = left(self);
        self.s.players.get_mut(&self.v).unwrap().invulnerable = 0;
        self.s.attack_player(self.a, self.v);
        before - left(self)
    }
}

fn pushes(evs: &[Arc<Event>]) -> Vec<[f64; 3]> {
    evs.iter().filter_map(|e| if let Event::Velocity(v) = **e { Some(v) } else { None }).collect()
}

#[test]
fn the_smash_grows_with_the_fall() {
    let mut t = smash("mace_height", &[]);
    // 6 for the mace, the height's part, half more for the critical hit.
    for (fall, bonus) in [(1.0, 0.0), (2.0, 8.0), (3.0, 12.0), (5.0, 16.0), (8.0, 22.0), (20.0, 34.0)] {
        let dealt = t.hit(fall);
        assert!((dealt - (6.0 + bonus) * 1.5).abs() < 1e-3, "fell {fall}: {dealt}");
        // A smash uses the fall up; a plain hit leaves it.
        assert_eq!(t.s.players[&t.a].fall_distance, if fall > 1.5 { 0.0 } else { fall });
    }
    let mut t = smash("mace_density", &[("density", 5)]);
    assert!((t.hit(4.0) - (6.0 + 14.0 + 10.0) * 1.5).abs() < 1e-3);
}

#[test]
fn a_smash_stops_the_fall_and_pushes_who_stands_near() {
    let mut t = smash("mace_push", &[]);
    t.hit(4.0);
    let evs = drain(&mut t.arx);
    assert_eq!(pushes(&evs), [[0.0, 0.01, 0.0]]);
    assert!(sounds(&evs).contains(&"item.mace.smash_ground"));
    assert_eq!(t.s.players[&t.a].impulse_at.map(|p| p[1]), Some(-58.5));
    // Two blocks away: (3.5 - 2) x 0.7 sideways, 0.7 up.
    let v = pushes(&drain(&mut t.brx))[0];
    assert!((v[0] - 1.05).abs() < 1e-6 && (v[1] - 0.7).abs() < 1e-6 && v[2].abs() < 1e-6, "{v:?}");
    // From higher up it is heavier, and pushes twice as hard.
    t.s.players.get_mut(&t.b).unwrap().melee.server_vel = [0.0; 3];
    t.hit(6.0);
    assert!(sounds(&drain(&mut t.arx)).contains(&"item.mace.smash_ground_heavy"));
    let v = pushes(&drain(&mut t.brx))[0];
    assert!((v[0] - 2.1).abs() < 1e-6, "{v:?}");
    // The landing then throws up dust, and does not hurt.
    let p = t.s.players.get_mut(&t.a).unwrap();
    assert!(p.smash_landing);
    // All that is in the player's data, for who leaves in the air.
    let saved = p.to_nbt();
    let said = (saved.int("current_impulse_context_reset_grace_time"), saved.flag("spawn_extra_particles_on_fall"));
    assert_eq!((said, saved.list("current_explosion_impact_pos").map(|l| l[1].as_f64())), ((Some(p.impulse_grace as i64), true), Some(Some(-58.5))));
    let before = (p.impulse_at, p.impulse_grace);
    (p.impulse_at, p.impulse_grace, p.smash_landing) = (None, 0, false);
    p.load_nbt(saved);
    assert!(before.1 > 0 && (p.impulse_at, p.impulse_grace) == before && p.smash_landing);
    let mut to = p.snap.pos;
    (to.y, to.on_ground) = (-60.0, true);
    t.s.moved(t.a, to);
    assert!(!t.s.players[&t.a].smash_landing);
    assert_eq!(t.s.players[&t.a].health, 20.0);
}

#[test]
fn wind_burst_throws_the_attacker_up_again() {
    for (level, push) in [(1, 1.2f32), (2, 1.75), (3, 2.2)] {
        let mut t = smash(&format!("mace_burst{level}"), &[("wind_burst", level)]);
        t.hit(4.0);
        let up = drain(&mut t.arx).iter().find_map(|e| if let Event::Impulse(v) = **e { Some(v) } else { None }).expect("a push");
        assert!((up[1] - push as f64).abs() < 1e-3 && up[0].abs() < 1e-6, "{level}: {up:?}");
        assert_eq!(t.s.players[&t.v].health, 20.0, "the blast itself does no harm");
    }
    // Not without a smash.
    let mut t = smash("mace_noburst", &[("wind_burst", 3)]);
    t.hit(1.0);
    assert!(!drain(&mut t.arx).iter().any(|e| matches!(**e, Event::Impulse(_))));
}

#[test]
fn breach_goes_through_armour() {
    let deal = |name: &str, level: i32| {
        let mut t = smash(name, &[("breach", level)]);
        let v = t.v;
        let p = t.s.players.get_mut(&v).unwrap();
        for (slot, item) in [(inventory::HEAD, "diamond_helmet"), (inventory::CHEST, "diamond_chestplate"), (inventory::LEGS, "diamond_leggings"), (inventory::FEET, "diamond_boots")] {
            p.inv.set(slot, stack(item, 1));
        }
        p.dress();
        t.hit(1.0)
    };
    // 9 damage against 20 armour and 8 toughness: 17.75 / 25 is stopped, 15% less a level.
    for (level, stops) in [(1, 0.71 - 0.15), (4, 0.71 - 0.6)] {
        let dealt = deal(&format!("mace_breach{level}"), level);
        assert!((dealt - 9.0 * (1.0 - stops)).abs() < 1e-3, "breach {level}: {dealt}");
    }
    // Also in the hand of a mob, and whatever kind of harm it deals.
    let mut t = redstone_tests::sim("mace_breach_mob");
    let (_a, _arx) = join(&mut t, [0.5, -60.0, 0.5]);
    for kind in ["mob_attack", "arrow"] {
        for (held, left) in [("stone", 92.0), ("mace[enchantments={breach:4}]", 90.0)] {
            t.mobs.list.clear();
            for (tag, z) in [("by", 2), ("of", 4)] {
                t.console_command(&format!("summon husk 0.5 -60 {z}.5 {{Tags:[{tag}],NoAI:1b,Health:100f,attributes:[{{id:max_health,base:100}},{{id:armor,base:10}}]}}"), false);
            }
            t.console_command(&format!("item replace entity @e[tag=by] weapon.mainhand with {held}"), false);
            t.console_command(&format!("damage @e[tag=of,limit=1] 10 {kind} by @e[tag=by,limit=1]"), false);
            let of = t.mobs.list.values().find(|m| m.tags.iter().any(|t| t == "of")).unwrap();
            assert!((of.health - left).abs() < 0.9, "{kind} with {held}: {}", of.health);
        }
    }
}
