//! Mobs that charge with spears (mob/goals/spear.rs, mob/brain/spear.rs, spear.rs). The
//! numbers are what a real vanilla 26.4.1 server does in the same setting.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::interact_tests::drain;
use super::redstone_tests::{TestSim, sim};
use super::shulker_tests::run;
use super::*;
use crate::game::mob::brain::Mem;
use crate::game::mob::goals::combat::within_melee_range;
use crate::game::mob::track::MobUpdate;

const VICTIM: &str = "{NoAI:1b,Silent:1b,attributes:[{id:\"max_health\",base:1000},{id:\"knockback_resistance\",base:1}],Health:1000f}";

fn armed(spear: &str) -> crate::nbt::Compound {
    nbt(&format!("{{PersistenceRequired:1b,IsImmuneToZombification:1b,equipment:{{mainhand:{{id:\"{spear}\",count:1}}}}}}"))
}

/// A field at night on normal difficulty, and someone who watches from above.
fn field(name: &str) -> (TestSim, super::interact_tests::Rx) {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t.set_clock(crate::game::time::OVERWORLD, 18000);
    let (p, rx) = join(&mut t, [0.5, -40.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 3;
    (t, rx)
}

struct Seen {
    /// (tick, damage, distance) of each hit.
    hits: Vec<(u32, f32, f64)>,
    /// (tick, spear lowered) at each change.
    lowered: Vec<(u32, bool)>,
    distance: Vec<f64>,
}

fn watch(t: &mut TestSim, mob: i32, victim: i32, ticks: u32) -> Seen {
    let mut seen = Seen { hits: Vec::new(), lowered: vec![(0, false)], distance: Vec::new() };
    for i in 0..ticks {
        let before = t.mobs.list[&victim].health;
        run(t, 1);
        let (m, v) = (&t.mobs.list[&mob], &t.mobs.list[&victim]);
        let d = m.dist_sqr(v.pos).sqrt();
        if v.health != before {
            seen.hits.push((i, before - v.health, d));
        }
        if m.is_using_item() != seen.lowered.last().unwrap().1 {
            seen.lowered.push((i, m.is_using_item()));
        }
        seen.distance.push(d);
    }
    seen
}

#[test]
fn zombies_charge_turn_and_come_again() {
    let (mut t, mut rx) = field("spear-zombie");
    let v = t.summon_nbt("villager", [0.5, -60.0, 0.5], &nbt(VICTIM)).unwrap();
    let z = t.summon_nbt("zombie", [0.5, -60.0, 14.5], &armed("iron_spear")).unwrap();
    drain(&mut rx);
    let seen = watch(&mut t, z, v, 600);
    // The spear comes down ten blocks off and stays down for 12 + 225 ticks (a tick more:
    // the goal runs every other one).
    let (down, up) = (seen.lowered[1].0, seen.lowered[2].0);
    assert!((9.6..=10.0).contains(&seen.distance[down as usize]), "lowered at {}", seen.distance[down as usize]);
    assert!((236..=239).contains(&(up - down)), "lowered for {}", up - down);
    assert!(seen.lowered.len() >= 4, "and again: {:?}", seen.lowered);
    // Three of its own and two for its speed: about 2.3 blocks a second.
    let first = seen.hits[0];
    assert!(first.1 == 5.0 && (2.5..3.0).contains(&first.2), "{first:?}");
    assert!(seen.hits.len() >= 3 && seen.hits.iter().all(|h| (3.0..=5.0).contains(&h.1)), "{:?}", seen.hits);
    assert!(seen.hits.windows(2).all(|w| w[1].0 - w[0].0 >= 10), "at most every half second: {:?}", seen.hits);
    // After a pass it draws back a few blocks before the next one.
    let after = &seen.distance[first.0 as usize..up as usize];
    assert!(after.iter().any(|d| *d > 5.0), "it turned off");
    let hits = drain(&mut rx)
        .iter()
        .filter_map(|e| if let Event::MobUpdates(u) = &**e { Some(u.iter()) } else { None })
        .flatten()
        .filter(|u| matches!(u, MobUpdate::Event { id, event: 2 } if *id == z))
        .count();
    assert!(hits >= seen.hits.len(), "each hit is shown: {hits}");
}

#[test]
fn piglins_charge_by_their_brain() {
    let (mut t, _rx) = field("spear-piglin");
    let v = t.summon_nbt("wither_skeleton", [0.5, -60.0, 0.5], &nbt(VICTIM)).unwrap();
    let p = t.summon_nbt("piglin", [0.5, -60.0, 8.5], &armed("golden_spear")).unwrap();
    let seen = watch(&mut t, p, v, 700);
    let (down, up) = (seen.lowered[1].0, seen.lowered[2].0);
    assert!((288..=291).contains(&(up - down)), "14 + 275 ticks: {}", up - down);
    assert!(seen.lowered.len() >= 4, "again after a retreat: {:?}", seen.lowered);
    assert!(seen.hits.len() >= 6 && seen.hits.iter().all(|h| (5.0..=8.0).contains(&h.1)), "{:?}", seen.hits);
    assert!(seen.hits.iter().any(|h| h.1 == 8.0), "five and three for 4.6 blocks a second: {:?}", seen.hits);
    // Without the spear it is done with that.
    t.mobs.list.get_mut(&p).unwrap().set_item(crate::game::mob::slot::MAINHAND, ItemStack::EMPTY);
    run(&mut t, 105);
    let m = &t.mobs.list[&p];
    assert!(!m.is_using_item() && !m.ai.mind.has(Mem::SpearEngageTime), "{:?}", m.ai.mind.get(Mem::SpearStatus));
}

#[test]
fn a_charge_throws_players_the_way_it_goes() {
    for edition in [Edition::Java, Edition::Bedrock] {
        let mut t = sim(&format!("spear-player-{edition:?}"));
        calm(&mut t);
        t.s.difficulty = 2;
        let (p, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
        t.players.get_mut(&p).unwrap().snap.edition = edition;
        let zombie = t.summon_nbt("zombie", [0.5, -60.0, 6.5], &armed("iron_spear")).unwrap();
        // It has seen the player already. Else it now and then strolls first and comes from the
        // side, too slow for the damage below or past the player.
        t.mobs.list.get_mut(&zombie).unwrap().target = Some(p);
        let mut motion = None;
        for _ in 0..120 {
            t.player_server_motion(p);
            run(&mut t, 1);
            t.tell_of_players();
            let evs = drain(&mut rx);
            if evs.iter().any(|e| matches!(**e, Event::Hurt { id, .. } if id == p)) {
                assert!(evs.iter().any(|e| matches!(**e, Event::Hurt { kind: DamageKind::Spear, .. })));
                motion = evs.iter().find_map(|e| if let Event::Velocity(v) = **e { Some(v) } else { None });
                break;
            }
        }
        // Mojang's Bedrock server: 0.4 up and 0.4 along the charge.
        let v = motion.expect("hit and thrown");
        assert!((v[1] - 0.3608).abs() < 0.001 && (v[0].hypot(v[2]) - 0.4).abs() < 0.01, "{edition:?}: {v:?}");
        // The way it charges is the way it faces.
        let yaw = (t.mobs.list[&zombie].yaw as f64).to_radians();
        let along = v[2] * yaw.cos() - v[0] * yaw.sin();
        assert!(along > 0.39, "{edition:?}: {v:?}, facing {yaw}");
        assert_eq!(t.players[&p].health, 15.0, "{edition:?}");
    }
}

/// Lowered a moment ago, a spear throws riders off.
#[test]
fn a_fresh_charge_unseats_riders() {
    let (mut t, _rx) = field("spear-dismount");
    let pig = t.summon_nbt("pig", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Passengers:[{id:\"villager\",NoAI:1b}]}")).unwrap();
    let rider = t.mobs.list[&pig].passengers[0];
    t.summon_nbt("zombie", [0.5, -60.0, 5.5], &armed("iron_spear")).unwrap();
    for _ in 0..2000 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&rider).unwrap();
        m.health = m.max_health();
        if m.vehicle.is_none() {
            return;
        }
    }
    panic!("still riding");
}

#[test]
fn a_spear_strikes_from_one_to_two_blocks() {
    let (mut t, _rx) = field("spear-reach");
    let v = t.summon_nbt("villager", [0.5, -60.0, 0.5], &nbt(VICTIM)).unwrap();
    let z = t.summon_nbt("drowned", [0.5, -60.0, 3.5], &armed("iron_spear")).unwrap();
    let scene = t.mob_scene();
    let victim = scene.get(v).unwrap().clone();
    let m = t.mobs.list.get_mut(&z).unwrap();
    // Both are 0.6 wide: the gap between them is what counts.
    let mut reaches = |gap: f64, item: &str| {
        m.set_item(crate::game::mob::slot::MAINHAND, if item.is_empty() { ItemStack::EMPTY } else { super::redstone_tests::stack(item, 1) });
        m.pos = [0.5, -60.0, 1.1 + gap];
        within_melee_range(m, &victim)
    };
    assert_eq!([0.5, 0.99, 1.01, 2.24, 2.26].map(|g| reaches(g, "iron_spear")), [false, false, true, true, false]);
    assert_eq!([0.5, 0.82, 0.84].map(|g| reaches(g, "")), [true, true, false]);
}
