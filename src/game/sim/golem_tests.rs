//! Iron golems (mob/kinds/iron_golem.rs) and villagers calling them up
//! (sim/villagers.rs `spawn_golem_if_needed`) on the flat test world (players stand at
//! y = -60 on grass).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::interact_tests::{give, held, survival};
use super::redstone_tests::sim;
use super::villager_tests::pen;
use super::*;
use crate::game::mob::brain::{Mem, Val};
use crate::game::mob::kinds::iron_golem;
use crate::game::mob::types_gen::id as ty;
use crate::game::time::OVERWORLD;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The Java mob sounds among some events.
fn sounds(ev: &[Arc<Event>]) -> Vec<&'static str> {
    ev.iter().filter_map(|e| if let Event::MobSound { java, .. } = &**e { Some(*java) } else { None }).collect()
}

fn golem(t: &mut Sim, at: [f64; 3], extra: &str) -> i32 {
    t.summon_nbt("iron_golem", at, &nbt(&format!("{{PersistenceRequired:1b{extra}}}"))).unwrap()
}

/// Run until the test holds (at most `ticks`).
fn run_until(t: &mut Sim, ticks: u32, mut test: impl FnMut(&Sim) -> bool) -> bool {
    for _ in 0..ticks {
        run(t, 1);
        if test(t) {
            return true;
        }
    }
    false
}

fn golems(t: &Sim) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty::IRON_GOLEM && !m.removed).map(|m| m.id).collect()
}

/// A villager that slept in its bed just now (so it wants a golem), standing still.
fn rested_villager(t: &mut Sim, at: [f64; 3]) -> i32 {
    let v = t.summon_nbt("villager", at, &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let now = t.world.game_time() as i64;
    t.mobs.list.get_mut(&v).unwrap().ai.mind.set(Mem::LastSlept, Val::Long(now));
    v
}

#[test]
fn an_iron_golem_goes_for_a_zombie_and_throws_it_up() {
    let mut t = sim("golem-fight");
    calm(&mut t);
    // Night, or the zombie burns in the sun and its health tells nothing.
    t.set_clock(OVERWORLD, 18000);
    let (_p, mut rx) = join(&mut t, [0.5, GROUND, -8.5]);
    let g = golem(&mut t, [0.5, GROUND, 0.5], "");
    let z = t.summon_nbt("zombie", [4.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    events(&mut rx);
    // The monster target goal looks every few ticks; the golem walks over and swings.
    assert!(run_until(&mut t, 200, |t| t.mobs.list.get(&z).is_none_or(|m| m.health < 20.0)), "the golem never hit the zombie");
    let left = t.mobs.list.get(&z).map_or(0.0, |m| m.health);
    // Half its 15 attack damage plus 0 to 14 more: 7.5 to 21.5, a little less through the
    // zombie's armour (a zombie has 20).
    assert!(left <= 12.7, "only {} damage", 20.0 - left);
    if let Some(m) = t.mobs.list.get(&z) {
        assert!(m.vel[1] > 0.2, "not thrown up: {:?}", m.vel);
    }
    assert_eq!(t.mobs.list[&g].target, Some(z));
    assert!(sounds(&events(&mut rx)).contains(&"entity.iron_golem.attack"));
}

#[test]
fn an_iron_golem_cracks_and_is_mended_with_iron() {
    let mut t = sim("golem-mend");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 0.5]);
    survival(&mut t, p);
    let g = golem(&mut t, [2.5, GROUND, 0.5], ",NoAI:1b");
    // At full health iron does nothing.
    give(&mut t, p, "iron_ingot", 3);
    t.interact_mob(p, g, 0);
    assert_eq!(held(&t, p), ("iron_ingot", 3));
    // A punch that takes it below three quarters cracks it, with its own sound (even a
    // weak punch does 0.2).
    t.mobs.list.get_mut(&g).unwrap().health = 75.1;
    events(&mut rx);
    run(&mut t, 75);
    t.handle(ToGame::Attack { id: p, target: g });
    run(&mut t, 1);
    assert!(t.mobs.list[&g].health < 75.0, "health {}", t.mobs.list[&g].health);
    assert!(sounds(&events(&mut rx)).contains(&"entity.iron_golem.damage"));
    // An ingot mends 25.
    t.mobs.list.get_mut(&g).unwrap().health = 50.0;
    t.interact_mob(p, g, 0);
    assert_eq!(t.mobs.list[&g].health, 75.0);
    assert_eq!(held(&t, p), ("iron_ingot", 2));
    assert!(sounds(&events(&mut rx)).contains(&"entity.iron_golem.repair"));
}

#[test]
fn golems_go_for_players_the_villagers_hate_unless_a_player_built_them() {
    let mut t = sim("golem-defend");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 4.5]);
    survival(&mut t, p);
    let u = t.players[&p].snap.uuid;
    let b = u.as_u128();
    let parts = [(b >> 96) as u32 as i32, (b >> 64) as u32 as i32, (b >> 32) as u32 as i32, b as u32 as i32];
    // 25 major negative gossip weighs -125.
    let gossip = format!("Gossips:[{{Target:[I;{},{},{},{}],Type:\"major_negative\",Value:25}}]", parts[0], parts[1], parts[2], parts[3]);
    t.summon_nbt("villager", [3.5, GROUND, 2.5], &nbt(&format!("{{PersistenceRequired:1b,NoAI:1b,{gossip}}}"))).unwrap();
    let built = golem(&mut t, [-3.5, GROUND, 0.5], ",PlayerCreated:1b");
    let wild = golem(&mut t, [0.5, GROUND, -2.5], "");
    assert!(run_until(&mut t, 100, |t| t.mobs.list[&wild].target == Some(p)), "the village's golem never went for the player");
    assert_ne!(t.mobs.list[&built].target, Some(p), "a golem a player built went for a player");
    // The flag is saved.
    let mut c = crate::nbt::Compound::new();
    let m = &t.mobs.list[&built];
    m.b.save(m, &mut c);
    assert_eq!(c.int("PlayerCreated"), Some(1));
    assert!(iron_golem::player_created(m));
}

#[test]
fn five_rested_villagers_call_a_golem_once() {
    let mut t = sim("golem-call");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [0.5, GROUND, -12.5]);
    let vs: Vec<i32> = (0..4).map(|i| rested_villager(&mut t, [i as f64 * 2.0 + 0.5, GROUND, 0.5])).collect();
    // Four want one, but gossip needs five.
    t.spawn_golem_if_needed(vs[0], 5);
    assert!(golems(&t).is_empty());
    let fifth = rested_villager(&mut t, [0.5, GROUND, 2.5]);
    // One that has not slept for a day wants none, and does not count.
    let tired = t.summon_nbt("villager", [2.5, GROUND, 2.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    t.spawn_golem_if_needed(tired, 5);
    assert!(golems(&t).is_empty());
    t.spawn_golem_if_needed(fifth, 5);
    let g = golems(&t);
    assert_eq!(g.len(), 1, "no golem came");
    let m = &t.mobs.list[&g[0]];
    assert!(m.pos[0] >= -8.0 && m.pos[0] <= 15.0 && m.pos[2] >= -8.0 && m.pos[2] <= 11.0, "{:?}", m.pos);
    assert_eq!(m.pos[1], GROUND);
    assert!(!iron_golem::player_created(m));
    // Every villager there saw it; none calls another for 30 seconds.
    for v in vs.iter().chain([&fifth, &tired]) {
        assert!(t.mobs.list[v].ai.mind.has(Mem::GolemDetectedRecently));
    }
    t.spawn_golem_if_needed(fifth, 5);
    assert_eq!(golems(&t).len(), 1);
}

#[test]
fn panicking_villagers_call_a_golem() {
    let mut t = sim("golem-panic");
    calm(&mut t);
    pen(&mut t, [-6, -6], [6, 6]);
    let (_p, _rx) = join(&mut t, [0.5, GROUND, -12.5]);
    let now = t.world.game_time() as i64;
    for at in [[-3.5, -3.5], [3.5, -3.5], [0.5, 4.5]] {
        let v = t.summon_nbt("villager", [at[0], GROUND, at[1]], &nbt("{PersistenceRequired:1b}")).unwrap();
        t.mobs.list.get_mut(&v).unwrap().ai.mind.set(Mem::LastSlept, Val::Long(now));
    }
    // A zombie that cannot move frightens them; while they panic they call every five
    // seconds of game time. It stands in the middle of the pen, so they can never get the
    // 8 blocks away that would calm them.
    t.summon_nbt("zombie", [0.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    assert!(run_until(&mut t, 300, |t| !golems(t).is_empty()), "no golem came");
}
