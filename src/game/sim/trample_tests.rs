//! Feet on blocks: farmland and turtle eggs under mobs and players, scaffolding and powder
//! snow that carry some and not others (crate::game::collide), on the flat test world
//! (grass top at y = -61).

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::raid_tests::step;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::collide::{self, Snow, Who};
use crate::game::mob::motion;
use crate::game::mob::view::Region;

/// The block the mobs land on, and the middle of its top.
const AT: [i32; 3] = [8, -60, 8];

fn world(name: &str) -> (TestSim, i32) {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    let (p, _rx) = join(&mut t, [2.5, -60.0, 2.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    (t, p)
}

fn name_at(t: &Sim, p: [i32; 3]) -> &'static str {
    registry().block_of(t.bs(p)).name
}

/// Drop a mob two blocks onto `AT` until it has landed, and take it away again. It has no
/// goals: zombies above turtle eggs start to stamp on them in the air.
fn drop_on(t: &mut Sim, mob: &str) {
    let id = t.summon_nbt(mob, [8.5, AT[1] as f64 + 3.0, 8.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    t.mobs.list.get_mut(&id).unwrap().ai.goals = Default::default();
    for _ in 0..40 {
        step(t, 1);
        if t.mobs.list[&id].on_ground {
            break;
        }
    }
    assert!(t.mobs.list[&id].on_ground, "{mob} never landed");
    t.mobs.list.get_mut(&id).unwrap().removed = true;
    step(t, 1);
}

/// How many of `n` landings of a mob crush an egg.
fn eggs_lost(t: &mut Sim, mob: &str, n: usize) -> usize {
    let eggs = st("turtle_egg", &[("eggs", "4")]);
    (0..n)
        .filter(|_| {
            t.set_block_flags(AT, eggs, 2);
            drop_on(t, mob);
            t.bs(AT) != eggs
        })
        .count()
}

#[test]
fn mobs_crush_turtle_eggs_they_land_on() {
    let (mut t, _) = world("trample-eggs");
    // One in three landings, and one in a hundred ticks of standing there.
    let cows = eggs_lost(&mut t, "cow", 120);
    assert!((15..=70).contains(&cows), "{cows} of 120 cows broke an egg");
    let zombies = eggs_lost(&mut t, "zombie", 120);
    assert!(zombies < 12, "{zombies} of 120 zombies broke an egg by landing");
    let turtles = eggs_lost(&mut t, "turtle", 30);
    assert_eq!(turtles, 0, "turtles and bats never do");
    t.rules.set("mob_griefing", 0);
    assert_eq!(eggs_lost(&mut t, "cow", 40), 0, "not without mob griefing");
}

#[test]
fn landings_trample_farmland() {
    let (mut t, p) = world("trample-farmland");
    let farm = [8, -61, 8];
    let set = |t: &mut Sim| {
        t.set_block_flags(farm, st("farmland", &[("moisture", "7")]), 2);
        t.set_block_flags(AT, st("wheat", &[("age", "3")]), 2);
    };
    set(&mut t);
    let cow = t.summon_nbt("cow", [8.5, -58.0, 8.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    step(&mut t, 20);
    assert_eq!((name_at(&t, farm), name_at(&t, AT)), ("dirt", "air"), "a cow falls two blocks onto wheat");
    assert_eq!(t.mobs.list[&cow].pos[1], -60.0, "and stands on the dirt, not in it");
    t.mobs.list.get_mut(&cow).unwrap().removed = true;
    set(&mut t);
    for _ in 0..5 {
        drop_on(&mut t, "chicken");
    }
    assert_eq!(name_at(&t, farm), "farmland", "a chicken is too small");
    t.rules.set("mob_griefing", 0);
    drop_on(&mut t, "cow");
    assert_eq!(name_at(&t, farm), "farmland", "not without mob griefing");

    // Players trample whatever the rule says, in creative too.
    for (mode, flying, tramples) in [(0, false, true), (1, false, true), (1, true, false)] {
        set(&mut t);
        let pl = t.players.get_mut(&p).unwrap();
        (pl.gamemode, pl.flying) = (mode, flying);
        let at = |y: f64, on_ground: bool| Pos { x: 8.5, y, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground };
        t.moved(p, at(-58.0, false));
        t.players.get_mut(&p).unwrap().fall_distance = 0.0;
        // Who flies falls only as far as it comes in the last tick.
        for (y, on_ground) in [(-59.0, false), (-59.6, false), (-60.0625, true)] {
            t.moved(p, at(y, on_ground));
            t.player_environment(p);
        }
        assert_eq!(name_at(&t, farm) == "dirt", tramples, "game mode {mode}, flying {flying}");
        assert_eq!(t.players[&p].snap.pos.y, if tramples { -60.0 } else { -60.0625 });
        t.players.get_mut(&p).unwrap().snap.pos.y = -50.0;
    }
}

#[test]
fn burning_mobs_lower_the_water_in_a_cauldron() {
    let (mut t, _) = world("trample-cauldron");
    t.set_block_flags(AT, st("water_cauldron", &[("level", "3")]), 2);
    let id = t.summon_nbt("chicken", [8.5, -59.7, 8.5], &nbt("{PersistenceRequired:1b,Fire:100s}")).unwrap();
    step(&mut t, 5);
    assert_eq!(t.bs(AT), st("water_cauldron", &[("level", "2")]));
    assert!(t.mobs.list[&id].fire_ticks <= 0, "and it no longer burns");
    // A burning arrow that sticks in its side is in it as well, however low the water stands.
    let low = [8, -60, 12];
    t.set_block_flags(low, st("water_cauldron", &[("level", "1")]), 2);
    let arrow = t.summon_nbt("arrow", [8.5, -59.5, 9.9], &nbt("{Fire:200s,Motion:[0.0d,0.1d,1.0d]}")).unwrap();
    step(&mut t, 8);
    assert_eq!(t.bs(low), st("cauldron", &[]));
    assert!(t.mobs.list[&arrow].fire_ticks <= 0);
}

#[test]
fn scaffolding_carries_only_what_is_on_top() {
    let (mut t, _) = world("trample-scaffolding");
    let scaf = st("scaffolding", &[("distance", "0"), ("bottom", "false")]);
    t.set_block_flags(AT, scaf, 2);
    let cow = t.summon_nbt("cow", [8.5, -58.5, 8.5], &nbt("{NoAI:0b,PersistenceRequired:1b}")).unwrap();
    for _ in 0..20 {
        step(&mut t, 1);
        // It may want to stroll off.
        let m = t.mobs.list.get_mut(&cow).unwrap();
        (m.pos[0], m.pos[2]) = (8.5, 8.5);
    }
    assert_eq!(t.mobs.list[&cow].pos[1], -59.0, "a cow stands on scaffolding");

    // From the side or from below nothing is in the way.
    let mut m = t.mobs.list.remove(&cow).unwrap();
    let view = Region::new(&t.world);
    m.pos = [6.5, -60.0, 8.5];
    assert_eq!(motion::collide(&m, &view, [2.0, 0.0, 0.0]), [2.0, 0.0, 0.0], "it walks in");
    m.pos = [8.5, -60.0, 8.5];
    assert_eq!(motion::collide(&m, &view, [0.0, 2.0, 0.0]), [0.0, 2.0, 0.0], "and climbs out on top");
    m.pos = [8.5, -59.0, 8.5];
    assert_eq!(motion::collide(&m, &view, [0.0, -0.5, 0.0]), [0.0, 0.0, 0.0]);
    m.crouching = true;
    assert_eq!(motion::collide(&m, &view, [0.0, -0.5, 0.0]), [0.0, -0.5, 0.0], "sneaking goes down through it");
    drop(view);

    // A piece that hangs out over nothing has a floor inside.
    let hangs = st("scaffolding", &[("distance", "1"), ("bottom", "true")]);
    assert_eq!(collide::boxes(hangs, [0, -60, 0], &Who::thing(-59.5)), [[0.0, 0.0, 0.0, 1.0, 0.125, 1.0]]);
    assert!(collide::boxes(hangs, [0, -60, 0], &Who::thing(-60.5)).is_empty());
    assert!(collide::boxes(scaf, [0, -60, 0], &Who::thing(-59.5)).is_empty());

    // Items come to rest on it as well.
    t.spawn_entity([8.5, -58.5, 8.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 32767 });
    step(&mut t, 20);
    assert_eq!(t.entities.values().next().unwrap().pos[1], -59.0);
}

#[test]
fn powder_snow_carries_light_feet_and_falling_blocks() {
    let (mut t, _) = world("trample-snow");
    let snow = st("powder_snow", &[]);
    t.set_block_flags(AT, snow, 2);
    let rest = |t: &mut TestSim, mob: &str, data: &str| {
        let id = t.summon_nbt(mob, [8.5, -58.5, 8.5], &nbt(data)).unwrap();
        for _ in 0..30 {
            step(t, 1);
            let m = t.mobs.list.get_mut(&id).unwrap();
            (m.pos[0], m.pos[2]) = (8.5, 8.5);
        }
        t.mobs.list.remove(&id).unwrap().pos[1]
    };
    assert_eq!(rest(&mut t, "endermite", "{PersistenceRequired:1b}"), -59.0, "endermites walk on powder snow");
    assert_eq!(rest(&mut t, "husk", "{PersistenceRequired:1b,equipment:{feet:{id:\"leather_boots\",count:1}}}"), -59.0, "and so do leather boots");
    assert!(rest(&mut t, "husk", "{PersistenceRequired:1b}") < -59.0, "a husk sinks in");
    // Falling far lands on it for a moment; falling blocks stay.
    let far = Who { fallen: 3.0, ..Who::thing(-58.0) };
    assert_eq!(collide::boxes(snow, [0, -60, 0], &far), [[0.0, 0.0, 0.0, 1.0, 0.9, 1.0]]);
    assert_eq!(collide::boxes(snow, [0, -60, 0], &Who { snow: Snow::Rests, ..Who::thing(-58.0) }).len(), 1);
    assert!(collide::boxes(snow, [0, -60, 0], &Who::NONE).is_empty());
}

#[test]
fn scaffolding_goes_where_the_player_stands() {
    let (mut t, p) = world("trample-place");
    t.players.get_mut(&p).unwrap().inv.set(0, stack("scaffolding", 8));
    t.use_item_on(p, 0, 2, -61, 2, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(name_at(&t, [2, -60, 2]), "scaffolding");
    // Inside it the player still stands upright.
    step(&mut t, 2);
    t.stance_tick(p);
    assert_eq!(t.players[&p].stance.pose, crate::game::stance::pose::STANDING);
    // A solid block does not fit there.
    t.players.get_mut(&p).unwrap().snap.pos.x = 5.5;
    t.players.get_mut(&p).unwrap().inv.set(0, stack("stone", 8));
    t.use_item_on(p, 0, 5, -61, 2, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(name_at(&t, [5, -60, 2]), "air");
}

#[test]
fn ravagers_trample_crops() {
    let (mut t, _) = world("trample-crops");
    let left = |t: &mut TestSim, mob: &str, crop: &str, griefing: bool| {
        t.console_command(&format!("gamerule mob_griefing {griefing}"), false);
        t.set_block_flags([8, -61, 8], st("farmland", &[("moisture", "7")]), 2);
        t.set_block_flags(AT, st(crop, &[]), 2);
        let id = t.summon_nbt(mob, [8.5, -60.0, 8.5], &nbt("{PersistenceRequired:1b}")).unwrap();
        step(t, 3);
        t.mobs.list.remove(&id);
        name_at(t, AT) == crop
    };
    for crop in ["wheat", "carrots", "potatoes", "beetroots", "torchflower_crop"] {
        assert!(!left(&mut t, "ravager", crop, true), "{crop}");
        assert!(left(&mut t, "ravager", crop, false) && left(&mut t, "cow", crop, true), "{crop}");
    }
}
