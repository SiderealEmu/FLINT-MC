//! Spears (spear.rs) on the flat test world (players stand at y = -60).

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, sounds, survival};
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;

/// A player with a spear at z 0.5 looking south, a victim some blocks away.
struct Duel {
    s: TestSim,
    a: i32,
    v: i32,
    arx: Rx,
    vrx: Rx,
}

fn duel(name: &str, item: &str, enchant: &[(&str, i32)], gap: f64) -> Duel {
    let mut s = sim(name);
    let (a, arx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (v, vrx) = join(&mut s, [0.5, -60.0, 0.5 + gap]);
    for id in [a, v] {
        survival(&mut s, id);
    }
    let mut spear = stack(item, 1);
    let list: Vec<_> = enchant.iter().map(|(n, l)| (crate::game::enchant::by_key(n).unwrap().id, *l)).collect();
    if !list.is_empty() {
        crate::game::enchant::write(&mut spear, "enchantments", &list);
    }
    let p = s.players.get_mut(&a).unwrap();
    p.inv.set(0, spear);
    p.last_held = (p.inv.selected, p.inv.held().id);
    p.dress();
    p.attack_ticker = 1000;
    (p.snap.pos.yaw, p.snap.pos.pitch) = (0.0, 0.0);
    let mut d = Duel { s, a, v, arx, vrx };
    drain(&mut d.arx);
    drain(&mut d.vrx);
    d
}

fn pushes(evs: &[Arc<Event>]) -> Vec<[f64; 3]> {
    evs.iter().filter_map(|e| if let Event::Velocity(v) = **e { Some(v) } else { None }).collect()
}

fn bedrock(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::PlayerSound { name, .. } => Some(*name),
            Event::LevelSound { name, .. } if name.starts_with("item.") => Some(*name),
            _ => None,
        })
        .collect()
}

impl Duel {
    fn health(&self, id: i32) -> f32 {
        self.s.players[&id].health
    }

    fn jab(&mut self) {
        let a = self.a;
        self.s.handle(ToGame::Stab { id: a });
    }

    /// Lower the spear and run at the victim: `speed` blocks a tick for `ticks` ticks,
    /// `wait` ticks after lowering it.
    fn charge(&mut self, speed: f64, wait: u64, ticks: u32) {
        let a = self.a;
        self.s.use_item(a, 0);
        let start = self.s.tick;
        self.s.tick = start + wait;
        for _ in 0..ticks {
            self.s.tick += 1;
            let tick = self.s.tick;
            let p = self.s.players.get_mut(&a).unwrap();
            p.snap.pos.z += speed;
            p.melee.known = [0.0, 0.0, speed];
            p.melee.known_tick = tick;
            self.s.spear_charge_tick(a, tick - start);
        }
    }
}

#[test]
fn a_jab_hits_everything_in_line_from_two_blocks_away() {
    for (gap, dealt) in [(1.5, 0.0), (2.5, 3.0), (4.7, 3.0), (5.2, 0.0)] {
        let mut d = duel(&format!("spear_reach_{gap}"), "iron_spear", &[], gap);
        d.jab();
        assert_eq!(20.0 - d.health(d.v), dealt, "{gap} blocks away");
        // Someone there hears the hit and the jab; the one who jabs only the hit.
        let (a, v) = (drain(&mut d.arx), drain(&mut d.vrx));
        let hit = dealt > 0.0;
        assert_eq!(sounds(&a).contains(&"item.spear.hit"), hit);
        assert!(!sounds(&a).contains(&"item.spear.attack") && sounds(&v).contains(&"item.spear.attack"));
        assert_eq!(bedrock(&v), [if hit { "item.iron_spear.attack_hit" } else { "item.iron_spear.attack_miss" }]);
        assert_eq!(bedrock(&a).is_empty(), hit);
    }
    // Two in a row, both hit; behind a wall neither.
    let mut d = duel("spear_two", "iron_spear", &[], 2.4);
    let (b, _) = join(&mut d.s, [0.5, -60.0, 4.4]);
    survival(&mut d.s, b);
    d.jab();
    assert_eq!((d.health(d.v), d.health(b)), (17.0, 17.0));
    // Not recharged yet: nothing at all.
    d.s.players.get_mut(&d.v).unwrap().invulnerable = 0;
    d.jab();
    assert_eq!(d.health(d.v), 17.0);
    d.s.world.set_block(0, -59, 2, st("stone", &[]));
    d.s.players.get_mut(&d.a).unwrap().attack_ticker = 1000;
    d.jab();
    assert_eq!(d.health(d.v), 17.0);
}

#[test]
fn a_java_attack_with_a_spear_is_nothing_and_a_bedrock_one_joins_the_jab() {
    let mut d = duel("spear_attack", "iron_spear", &[], 2.5);
    let (a, v) = (d.a, d.v);
    d.s.handle(ToGame::Attack { id: a, target: v });
    assert_eq!(d.health(v), 20.0);
    let p = d.s.players.get_mut(&a).unwrap();
    p.snap.edition = Edition::Bedrock;
    // The swing at nothing, the attack and the jab of one click: one hit, one sound.
    d.s.handle(ToGame::Swing { id: a, reset: true });
    d.s.handle(ToGame::Attack { id: a, target: v });
    d.s.handle(ToGame::Stab { id: a });
    assert_eq!(d.health(v), 17.0);
    let evs = drain(&mut d.vrx);
    assert_eq!((bedrock(&evs), pushes(&evs).len()), (vec!["item.iron_spear.attack_hit"], 1));
}

#[test]
fn a_charge_hits_harder_the_faster_it_meets() {
    // Sprinting (5.6 blocks a second): 1 + floor(5.6 x 0.95), and a push.
    let mut d = duel("spear_charge", "iron_spear", &[], 6.0);
    d.charge(0.28, 12, 8);
    assert_eq!(d.health(d.v), 14.0);
    let evs = drain(&mut d.vrx);
    assert_eq!(pushes(&evs).len(), 1);
    assert!(evs.iter().any(|e| matches!(**e, Event::KineticHit { .. })));
    assert!(bedrock(&evs).contains(&"item.iron_spear.use") && sounds(&evs).contains(&"item.spear.use"));
    // Touched again only half a second later.
    d.s.players.get_mut(&d.v).unwrap().invulnerable = 0;
    d.s.players.get_mut(&d.v).unwrap().snap.pos.z += 2.0;
    d.charge(0.0, 12, 3);
    assert_eq!(d.health(d.v), 14.0);
    // Walking is too slow, and before the spear is lowered it does nothing.
    let mut d = duel("spear_walk", "iron_spear", &[], 6.0);
    d.charge(0.215, 12, 10);
    assert_eq!(d.health(d.v), 20.0);
    let mut d = duel("spear_early", "iron_spear", &[], 3.0);
    d.charge(0.28, 0, 3);
    assert_eq!(d.health(d.v), 20.0);
    // Too late for damage (225 ticks) and the push (135).
    let mut d = duel("spear_late", "iron_spear", &[], 6.0);
    d.charge(0.28, 240, 8);
    assert_eq!((d.health(d.v), pushes(&drain(&mut d.vrx)).len()), (20.0, 0));
}

#[test]
fn lunge_leaps_for_hunger_and_wear() {
    let mut d = duel("spear_lunge", "iron_spear", &[("lunge", 3)], 20.0);
    d.jab();
    let evs = drain(&mut d.arx);
    let v = pushes(&evs)[0];
    assert!((v[2] - 1.374).abs() < 1e-6 && v[0].abs() < 1e-6 && v[1] == 0.0, "{v:?}");
    assert!(sounds(&evs).contains(&"item.spear.lunge_3") && bedrock(&evs).contains(&"item.enchant.lunge3"));
    let p = d.s.players.get_mut(&d.a).unwrap();
    assert_eq!((p.exhaustion, p.inv.held().damage()), (12.0, 1));
    // Too hungry.
    (p.food, p.attack_ticker) = (6, 1000);
    d.jab();
    assert!(pushes(&drain(&mut d.arx)).is_empty());
}

#[test]
fn a_fast_charge_throws_riders_off() {
    let mut d = duel("spear_dismount", "netherite_spear", &[], 5.0);
    let v = d.v;
    let boat = d.s.spawn_mob(mob::types_gen::id::OAK_BOAT, [0.5, -60.0, 5.5], mob::SpawnReason::Command, None);
    d.s.start_riding(v, boat, true);
    assert_eq!(d.s.vehicle_of(v), Some(boat));
    // A rider sits below the eyes.
    d.s.players.get_mut(&d.a).unwrap().snap.pos.pitch = 6.0;
    d.charge(0.5, 8, 4);
    assert_eq!(d.s.vehicle_of(v), None);
}
