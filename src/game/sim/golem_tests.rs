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
    ev.iter().filter_map(|e| if let Event::MobSound { java, .. } | Event::SoundFrom { java, .. } = &**e { Some(*java) } else { None }).collect()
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

/// Players are told of a mob when it has just come, after its first tick: on Mojang's server it
/// is after nobody then, even one that has seen its prey at once.
#[test]
fn a_mob_that_has_just_come_tells_of_no_target() {
    let mut t = sim("golem-first-look");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let (_p, _rx) = join(&mut t, [0.5, GROUND, -8.5]);
    let z = t.summon_nbt("zombie", [4.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let mut at_once = 0;
    for _ in 0..60 {
        let g = golem(&mut t, [0.5, GROUND, 0.5], "");
        run(&mut t, 1);
        let m = &t.mobs.list[&g];
        at_once += (m.target == Some(z)) as u32;
        assert_eq!(m.data.snapshot().target, 0);
        let after = m.target;
        run(&mut t, 1);
        let m = &t.mobs.list[&g];
        if after.is_some() {
            assert_eq!(m.data.snapshot().target, z);
        }
        t.console_command("kill @e[type=iron_golem]", false);
    }
    assert!(at_once > 0, "none saw the zombie at once");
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

// ---------------------------------------------------------------------------------------
// Golems built from blocks (sim/golems.rs) and snow golems (mob/kinds/snow_golem.rs).

use super::interact_tests::block;
use super::redstone_tests::{st, stack};
use crate::game::mob::kinds::snow_golem;

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.removed).map(|m| m.id).collect()
}

fn broken(ev: &[Arc<Event>]) -> Vec<[i32; 3]> {
    ev.iter().filter_map(|e| if let Event::BlockBroken { x, y, z, .. } = &**e { Some([*x, *y, *z]) } else { None }).collect()
}

fn item_count(t: &Sim, name: &str) -> u32 {
    t.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.info().name == name { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

#[test]
fn a_pumpkin_placed_on_two_snow_blocks_makes_a_snow_golem() {
    let mut t = sim("golem-build-snow");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 3.5]);
    survival(&mut t, p);
    let snow = st("snow_block", &[]);
    t.set_and_update([0, -60, 0], snow);
    t.set_and_update([0, -59, 0], snow);
    events(&mut rx);
    give(&mut t, p, "carved_pumpkin", 2);
    t.use_item_on(p, 0, 0, -59, 0, 1, [0.5, 1.0, 0.5], false);
    let g = of_type(&t, ty::SNOW_GOLEM);
    assert_eq!(g.len(), 1, "no snow golem");
    let m = &t.mobs.list[&g[0]];
    // Where the bottom block was, a little up, facing south.
    assert_eq!((m.pos, m.yaw), ([0.5, -59.95, 0.5], 0.0));
    assert!(snow_golem::has_pumpkin(m));
    for y in -60..=-58 {
        assert_eq!(block(&t, [0, y, 0]), "air", "y {y}");
    }
    let mut gone = broken(&events(&mut rx));
    gone.sort();
    assert_eq!(gone, vec![[0, -60, 0], [0, -59, 0], [0, -58, 0]], "break particles for the three blocks");
    assert_eq!(held(&t, p), ("carved_pumpkin", 1), "the pumpkin was used up");
}

#[test]
fn an_iron_t_and_a_pumpkin_make_a_player_built_iron_golem() {
    let mut t = sim("golem-build-iron");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 4.5]);
    t.adv_join(p);
    let iron = st("iron_block", &[]);
    let body = [[0, -60, 0], [-1, -59, 0], [0, -59, 0], [1, -59, 0]];
    // Something in a corner beside the leg: no golem.
    for q in body {
        t.set_and_update(q, iron);
    }
    t.set_and_update([1, -60, 0], st("stone", &[]));
    t.set_and_update([0, -58, 0], st("jack_o_lantern", &[]));
    assert!(golems(&t).is_empty(), "a corner was not air");
    assert_eq!(block(&t, [0, -59, 0]), "iron_block");
    // With the corner clear, putting the head back on makes one.
    t.set_and_update([1, -60, 0], ids::AIR);
    t.set_and_update([0, -58, 0], ids::AIR);
    t.set_and_update([0, -58, 0], st("carved_pumpkin", &[("facing", "east")]));
    let g = golems(&t);
    assert_eq!(g.len(), 1, "no iron golem");
    let m = &t.mobs.list[&g[0]];
    assert_eq!(m.pos, [0.5, -59.95, 0.5]);
    assert!(iron_golem::player_created(m), "built by a player");
    // Hired Help: `summoned_entity` for the players within 5 blocks.
    t.flush();
    let hired = t.cmd.adv.tree.get("minecraft:adventure/summon_iron_golem").unwrap();
    assert!(t.cmd.adv.is_done(p, hired), "no Hired Help");
    for q in body.into_iter().chain([[0, -58, 0]]) {
        assert_eq!(block(&t, q), "air", "{q:?}");
    }
    // Turning the pumpkin round is no new pumpkin: nothing happens.
    t.set_and_update([5, -60, 5], iron);
    t.set_and_update([5, -59, 5], st("carved_pumpkin", &[]));
    t.set_and_update([5, -59, 5], st("carved_pumpkin", &[("facing", "west")]));
    assert_eq!(golems(&t).len(), 1);
}

#[test]
fn a_golem_can_be_built_lying_down() {
    let mut t = sim("golem-build-sideways");
    calm(&mut t);
    // Snow, snow, pumpkin from west to east along the ground: the pattern lies with its
    // up pointing east, so the golem stands where the westmost block was.
    let snow = st("snow_block", &[]);
    t.set_and_update([0, -60, 0], snow);
    t.set_and_update([1, -60, 0], snow);
    t.set_and_update([2, -60, 0], st("carved_pumpkin", &[]));
    let g = of_type(&t, ty::SNOW_GOLEM);
    assert_eq!(g.len(), 1, "no snow golem");
    assert_eq!((t.mobs.list[&g[0]].pos, t.mobs.list[&g[0]].yaw), ([0.5, -59.95, 0.5], 0.0));
}

#[test]
fn a_dispenser_puts_a_pumpkin_on_a_golem_body_only() {
    let mut t = sim("golem-build-dispenser");
    calm(&mut t);
    let snow = st("snow_block", &[]);
    t.set_and_update([0, -60, 0], snow);
    t.set_and_update([0, -59, 0], snow);
    // A dispenser above the column, facing down onto the empty head spot.
    t.put_container([0, -57, 0], st("dispenser", &[("facing", "down")]), "dispenser", 9, &[stack("carved_pumpkin", 2)]);
    t.pulse([1, -57, 0]);
    assert_eq!(of_type(&t, ty::SNOW_GOLEM).len(), 1, "no snow golem");
    assert_eq!(t.count_of([0, -57, 0], "carved_pumpkin"), 1);
    // Nothing below to finish: the pumpkin stays in (nobody to wear it either).
    t.put_container([4, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("carved_pumpkin", 1)]);
    t.pulse([4, -59, 0]);
    assert_eq!(block(&t, [5, -60, 0]), "air");
    assert_eq!(t.count_of([4, -60, 0], "carved_pumpkin"), 1);
}

#[test]
fn snow_golems_throw_snowballs_at_monsters_and_leave_snow() {
    let mut t = sim("snow-golem-fight");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let (_p, mut rx) = join(&mut t, [0.5, GROUND, -8.5]);
    let g = t.summon_nbt("snow_golem", [0.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let z = t.summon_nbt("zombie", [6.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    run(&mut t, 1);
    assert_eq!(block(&t, [0, -60, 0]), "snow[layers=1]", "a snow layer under its feet");
    events(&mut rx);
    // It may stroll off before it sees the zombie.
    assert!(run_until(&mut t, 4000, |t| !of_type(t, ty::SNOWBALL).is_empty()), "no snowball thrown");
    assert_eq!(t.mobs.list[&g].target, Some(z));
    assert!(sounds(&events(&mut rx)).contains(&"entity.snow_golem.shoot"));
}

#[test]
fn no_snow_trail_without_mob_griefing() {
    let mut t = sim("snow-golem-griefing");
    calm(&mut t);
    t.rules.set("mob_griefing", 0);
    let (_p, _rx) = join(&mut t, [0.5, GROUND, -8.5]);
    t.summon_nbt("snow_golem", [0.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    run(&mut t, 5);
    assert_eq!(block(&t, [0, -60, 0]), "air");
}

#[test]
fn shears_take_a_snow_golems_pumpkin() {
    let mut t = sim("snow-golem-shear");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    survival(&mut t, p);
    let g = t.summon_nbt("snow_golem", [0.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    give(&mut t, p, "shears", 1);
    events(&mut rx);
    t.interact_mob_at(p, g, 0, [0.0; 3]);
    run(&mut t, 1);
    assert!(!snow_golem::has_pumpkin(&t.mobs.list[&g]));
    assert_eq!(item_count(&t, "carved_pumpkin"), 1);
    assert_eq!(t.players[&p].inv.held().damage(), 1, "the shears wear");
    assert!(sounds(&events(&mut rx)).contains(&"entity.snow_golem.shear"));
    // Bare-headed now: shears do nothing more, and it saves that way.
    t.interact_mob_at(p, g, 0, [0.0; 3]);
    assert_eq!(t.players[&p].inv.held().damage(), 1);
    let saved = crate::game::mob::save::save(&t.mobs.list[&g]);
    assert_eq!(saved.get("Pumpkin").and_then(|v| v.as_i64()), Some(0));
}
