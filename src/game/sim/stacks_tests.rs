//! Riding with items, orbs, falling blocks and lit TNT (sim/stacks.rs), and their falls. The
//! numbers are vanilla 26.4.1's: tools/parity/entities/passengers.txt and loose_falls.txt
//! compare whole runs.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::*;
use super::*;

/// A flat world with somebody in it, or nothing moves.
fn level(name: &str) -> TestSim {
    let mut s = sim(name);
    join(&mut s, [12.5, -60.0, 12.5]);
    s
}

fn put(s: &mut Sim, p: P, state: u16) {
    s.set_block_flags(p, state, fl::CLIENTS);
}

fn block(name: &str) -> u16 {
    registry().block(name).unwrap().default
}

fn summon(s: &mut Sim, kind: &str, at: [f64; 3], data: &str) -> i32 {
    let c = crate::command::snbt::parse_str(data).ok().unwrap();
    s.summon_nbt(kind, at, c.as_compound().unwrap()).unwrap()
}

fn stick(s: &mut Sim, at: [f64; 3]) -> i32 {
    s.spawn_entity(at, [0.0; 3], Body::Item { stack: stack("stick", 1), pickup_delay: 32767 })
}

fn tnt(s: &mut Sim, at: [f64; 3], vel: [f64; 3]) -> i32 {
    let id = s.spawn_primed_tnt(at, None, Some(400));
    s.entities.get_mut(&id).unwrap().vel = vel;
    id
}

/// One tick of everything that moves, and what clients are told of it.
fn tick(s: &mut Sim) {
    s.tick += 1;
    s.tick_entities();
    s.tick_mobs();
    s.tell_stacks();
}

fn at(s: &Sim, id: i32) -> [f64; 3] {
    s.entities.get(&id).map(|e| e.pos).or_else(|| s.mobs.list.get(&id).map(|m| m.pos)).unwrap()
}

const PIG: &str = r#"Passengers:[{id:"minecraft:pig",NoAI:1b}]"#;

/// Falling blocks on each other from one `/summon` land as a pile.
#[test]
fn a_stack_of_falling_blocks_lands_as_a_pile() {
    let mut s = level("stacks-pile");
    let data = r#"{BlockState:"minecraft:stone",Time:1,Passengers:[{id:"minecraft:falling_block",BlockState:"minecraft:gold_block",Time:1,
        Passengers:[{id:"minecraft:falling_block",BlockState:"minecraft:iron_block",Time:1}]}]}"#;
    let low = summon(&mut s, "falling_block", [0.5, -56.0, 0.5], data);
    let mid = s.passengers_of(low)[0];
    let top = s.passengers_of(mid)[0];
    assert_eq!((s.root_vehicle(top), s.entities.len()), (low, 3));
    tick(&mut s);
    // On top of each other's boxes, 0.98 high.
    let (l, m, t) = (at(&s, low), at(&s, mid), at(&s, top));
    let high = 0.98_f32 as f64;
    assert_eq!((m[1], t[1]), (l[1] + high, m[1] + high));
    for _ in 0..40 {
        tick(&mut s);
    }
    assert!(s.entities.is_empty() && s.mobs.stacked.is_empty());
    for (y, name) in [(-60, "stone"), (-59, "gold_block"), (-58, "iron_block")] {
        assert_eq!(s.bs([0, y, 0]), block(name), "{name}");
    }
}

/// A rider ticks after its mount wherever its id stands, keeps its place on it, and stays
/// where it was once the mount is gone.
#[test]
fn an_item_rides_a_stand_and_stays_when_it_goes() {
    let mut s = level("stacks-stand");
    let item = stick(&mut s, [3.5, -60.0, 0.5]);
    let stand = s.summon("armor_stand", [0.5, -60.0, 0.5]).unwrap();
    assert!(s.start_riding(item, stand, true));
    assert!(!s.start_riding(stand, item, true), "no loops");
    tick(&mut s);
    let seat = at(&s, item);
    assert_eq!([seat[0], seat[2]], [0.5, 0.5]);
    assert!(seat[1] > -58.1, "{seat:?}");
    s.mobs.list.get_mut(&stand).unwrap().removed = true;
    s.track_mobs();
    assert_eq!((s.vehicle_of(item), at(&s, item)), (None, seat));
    for _ in 0..5 {
        tick(&mut s);
    }
    let there = at(&s, item);
    assert!(there[1] < seat[1] && there[1] > seat[1] - 0.8, "it falls from there: {there:?}");
}

/// What sits on an item that is picked up, or despawns, is let go.
#[test]
fn riders_of_an_item_that_goes_are_let_go() {
    let mut s = level("stacks-gone");
    let item = stick(&mut s, [0.5, -60.0, 0.5]);
    let pig = s.summon("pig", [0.5, -60.0, 0.5]).unwrap();
    assert!(s.start_riding(pig, item, true));
    assert_eq!(s.riders(item), [pig]);
    s.entities.get_mut(&item).unwrap().age = 5999;
    tick(&mut s);
    assert!(!s.entities.contains_key(&item));
    assert_eq!(s.vehicle_of(pig), None);
    assert!(s.mobs.stacked.is_empty());
}

/// Clients hear who sits on what: Java by the list, Bedrock by where the seats are.
#[test]
fn clients_are_told_of_stacks() {
    let mut s = sim("stacks-told");
    let (_a, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let low = stick(&mut s, [0.5, -60.0, 0.5]);
    let high = stick(&mut s, [2.5, -60.0, 0.5]);
    while rx.try_recv().is_ok() {}
    assert!(s.start_riding(high, low, true));
    tick(&mut s);
    let (mut lists, mut seats) = (Vec::new(), Vec::new());
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Riders { vehicle, riders } => lists.push((*vehicle, riders.clone())),
            Event::SeatsMoved(l) => seats.extend(l.iter().copied()),
            _ => {}
        }
    }
    assert_eq!(lists, [(low, vec![high])]);
    assert_eq!(seats, [(high, at(&s, high))]);
    // Once more for whoever sees them later, and an empty list when it gets off.
    assert_eq!(s.stack_events(high).len(), 1);
    s.stop_riding(high);
    tick(&mut s);
    let mut lists = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Riders { vehicle, riders } = &*e {
            lists.push((*vehicle, riders.clone()));
        }
    }
    assert_eq!(lists, [(low, vec![])]);
    assert!(s.mobs.stacked.is_empty());
}

/// Stacks are saved as one, `Passengers` inside each other, and come back so.
#[test]
fn stacks_are_saved_as_one() {
    let mut s = level("stacks-saved");
    let data = r#"{Item:{id:"minecraft:stone",count:1},PickupDelay:32767,Passengers:[{id:"minecraft:pig",NoAI:1b,Passengers:[{id:"minecraft:tnt",fuse:70}]}]}"#;
    let item = summon(&mut s, "item", [0.5, -60.0, 0.5], data);
    let pig = s.passengers_of(item)[0];
    let lit = s.passengers_of(pig)[0];
    assert!(s.saves_as_root(item) && !s.saves_as_root(lit));
    let c = s.simple_nbt(item).unwrap();
    let on = |c: &crate::nbt::Compound| c.list("Passengers").unwrap()[0].as_compound().unwrap().clone();
    assert_eq!(on(&c).str("id"), Some("minecraft:pig"));
    assert_eq!(on(&on(&c)).str("id"), Some("minecraft:tnt"));
    s.remove_with_passengers(item);
    assert!(s.entities.is_empty());
    s.track_mobs();
    let back = s.load_with_passengers(&c).unwrap();
    let pig = s.passengers_of(back)[0];
    let lit = s.passengers_of(pig)[0];
    assert_eq!(s.mobs.list[&pig].t.name, "pig");
    assert!(matches!(&s.entities[&lit].body, Body::Tnt(t) if t.fuse == 70));
}

/// How far they fell is counted, and whoever sits on them feels the landing: 12 blocks with a
/// pig on an item do 9 points of harm, 14 onto hay 2, onto slime none.
#[test]
fn a_fall_is_felt_by_who_sits_on_top() {
    for (name, under, from, harm) in [("ground", "air", -48.0, 9.0), ("hay", "hay_block", -46.0, 2.0), ("slime", "slime_block", -46.0, 0.0)] {
        let mut s = level(&format!("stacks-fall-{name}"));
        put(&mut s, [0, -60, 0], block(under));
        let item = summon(&mut s, "item", [0.5, from, 0.5], &format!(r#"{{Item:{{id:"minecraft:stick",count:1}},PickupDelay:32767,{PIG}}}"#));
        let pig = s.passengers_of(item)[0];
        for _ in 0..12 {
            tick(&mut s);
        }
        let fell = s.entities[&item].fall;
        assert!((fell - (from - at(&s, item)[1])).abs() < 1e-9 && fell > 2.0, "{name}: {fell}");
        for _ in 0..40 {
            tick(&mut s);
        }
        assert_eq!(s.mobs.list[&pig].health, 10.0 - harm, "{name}");
        assert_eq!(s.vehicle_of(pig), Some(item));
    }
}

/// An anvil keeps its harm to itself, also when it is the rider, and water it fell through
/// takes the harm away for good.
#[test]
fn anvils_that_ride_and_anvils_out_of_water() {
    let hurts = r#"BlockState:"minecraft:anvil",Time:1,HurtEntities:1b,FallHurtAmount:2.0f,FallHurtMax:40"#;
    for wet in [false, true] {
        let mut s = level(&format!("stacks-anvil-{wet}"));
        let pig = s.summon("pig", [0.5, -60.0, 0.5]).unwrap();
        s.mobs.list.get_mut(&pig).unwrap().no_ai = true;
        if wet {
            for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                put(&mut s, [x, -55, z], block("glass"));
            }
            put(&mut s, [0, -55, 0], block("water"));
            summon(&mut s, "falling_block", [0.5, -52.0, 0.5], &format!("{{{hurts}}}"));
        } else {
            let ride = format!(r#"{{Item:{{id:"minecraft:stick",count:1}},PickupDelay:32767,Passengers:[{{id:"minecraft:falling_block",{hurts}}}]}}"#);
            summon(&mut s, "item", [0.5, -54.0, 0.5], &ride);
        }
        for _ in 0..30 {
            s.tick += 1;
            s.tick_entities();
        }
        assert_eq!(s.mobs.list.get(&pig).is_some_and(|m| m.health == 10.0), wet);
    }
}

/// Lit TNT and falling blocks go by the same rules as items: TNT drifts with a current and
/// lands on a boat, and what slime gives it back it loses at once; sand slides down honey.
#[test]
fn tnt_and_sand_feel_the_blocks_around_them() {
    let mut s = level("stacks-blocks");
    // A channel that flows east.
    put(&mut s, [0, -60, 0], block("water"));
    for x in 1..8 {
        put(&mut s, [x, -60, 0], st("water", &[("level", &x.to_string())]));
    }
    let drifts = tnt(&mut s, [2.5, -60.0, 0.5], [0.0; 3]);
    put(&mut s, [0, -60, 4], block("slime_block"));
    let bounces = tnt(&mut s, [0.5, -56.0, 4.5], [0.0; 3]);
    for y in -60..-50 {
        put(&mut s, [0, y, 8], block("honey_block"));
    }
    let slides = summon(&mut s, "falling_block", [0.5, -51.0, 9.5], r#"{BlockState:"minecraft:sand",Time:1,Motion:[0.0,0.0,-0.2]}"#);
    let boat = s.summon("oak_boat", [4.5, -60.0, 8.5]).unwrap();
    let lands = tnt(&mut s, [4.5, -57.0, 8.5], [0.0; 3]);
    for _ in 0..30 {
        s.tick += 1;
        s.tick_entities();
    }
    assert!(at(&s, drifts)[0] > 2.6, "{:?}", at(&s, drifts));
    let b = &s.entities[&bounces];
    assert!(b.pos[1] >= -59.0 && b.pos[1] < -58.6 && b.vel[1] < 0.0, "{:?} {:?}", b.pos, b.vel);
    let v = s.entities[&slides].vel[1];
    assert!((-0.14..-0.1).contains(&v) && s.entities[&slides].fall < 0.2, "{v}");
    let top = s.mobs.list[&boat].bb().max[1];
    assert_eq!((at(&s, lands)[1], s.entities[&lands].on_ground), (top, true));
}

/// Sculk hears a dropped item land, but not a block of wool.
#[test]
fn sculk_hears_items_land() {
    for (what, heard) in [("stick", true), ("white_wool", false)] {
        let mut s = level(&format!("stacks-heard-{what}"));
        let sensor = [0, -60, 0];
        s.command_setblock(sensor, "sculk_sensor");
        s.spawn_entity([3.5, -57.0, 0.5], [0.0; 3], Body::Item { stack: stack(what, 1), pickup_delay: 32767 });
        let mut active = false;
        for _ in 0..40 {
            s.tick_level();
            s.refresh_tickers();
            s.tick_entities();
            s.tick_listeners();
            s.flush();
            active |= s.prop(sensor, "sculk_sensor_phase") == "active";
        }
        assert_eq!(active, heard, "{what}");
    }
}

/// What fell more than 2.5 blocks lands on powder snow before it sinks into it.
#[test]
fn long_falls_land_on_powder_snow() {
    for (from, lands) in [(-54.0, true), (-57.5, false)] {
        let mut s = level(&format!("stacks-snow-{lands}"));
        for y in [-60, -59] {
            put(&mut s, [0, y, 0], block("powder_snow"));
        }
        let item = stick(&mut s, [0.5, from, 0.5]);
        let mut stood = false;
        for _ in 0..40 {
            s.tick += 1;
            s.tick_entities();
            stood |= s.entities[&item].on_ground && at(&s, item)[1] > -59.0;
        }
        assert_eq!(stood, lands, "from {from}");
        assert!(at(&s, item)[1] < -58.2, "it sinks in: {:?}", at(&s, item));
    }
}

/// A new orb that would be inside a block starts beside it, if that is no more than a quarter
/// of a block away.
#[test]
fn new_orbs_start_outside_of_blocks() {
    let mut s = level("stacks-orbs");
    put(&mut s, [1, -60, 0], block("stone"));
    let mut orb = |from: [f64; 3], dir: [f64; 3]| {
        s.award_xp_towards(from, dir, 1);
        let id = *s.entities.keys().next().unwrap();
        let e = s.entities.remove(&id).unwrap();
        assert!(matches!(e.body, Body::Xp { value: 1, .. }));
        e.pos
    };
    assert_eq!(orb([0.5, -59.5, 0.5], [0.0; 3]), [0.5, -59.5, 0.5]);
    assert_eq!(orb([0.875, -60.0, 0.5], [0.0; 3]), [0.75, -60.0, 0.5], "beside the block");
    assert_eq!(orb([0.5, -60.125, 0.5], [0.0; 3]), [0.5, -60.0, 0.5], "on the ground");
    assert_eq!(orb([0.5, -60.0, 0.5], [3.0, 0.0, 0.0]), [0.75, -60.0, 0.5], "a quarter of a block along");
    assert_eq!(orb([0.625, -60.0, 0.5], [3.0, 0.0, 0.0]), [0.75, -60.0, 0.5], "and back out of the block");
    assert_eq!(orb([1.5, -61.0, 0.5], [0.0; 3]), [1.5, -61.0, 0.5], "nowhere to go");
}
