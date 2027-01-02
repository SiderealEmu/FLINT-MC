//! Dropped items and orbs moving (sim/item_motion.rs) on the flat test world (grass top at
//! y = -61, so things rest at y = -60). The exact numbers come from vanilla 26.4.1
//! (tools/parity/entities/item_motion.txt compares whole runs).

use super::bed::Live;
use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::update::*;
use super::*;

fn put(s: &mut Sim, p: P, state: u16) {
    s.set_block_flags(p, state, fl::CLIENTS);
}

fn block(name: &str) -> u16 {
    registry().block(name).unwrap().default
}

fn drop_stick(s: &mut Sim, pos: [f64; 3], vel: [f64; 3], count: u8, pickup_delay: i16) -> i32 {
    s.spawn_entity(pos, vel, Body::Item { stack: stack("stick", count), pickup_delay })
}

fn orb(s: &mut Sim, pos: [f64; 3]) -> i32 {
    s.spawn_entity(pos, [0.0; 3], Body::Xp { value: 3, count: 1 })
}

/// Soul sand slows an item sliding over it: the speed factor 0.4 on the first move, then
/// the air's 0.98 (vanilla m4: 0.1568).
#[test]
fn soul_sand_slows_a_sliding_item() {
    let mut s = sim("imotion_soul");
    for x in 0..8 {
        put(&mut s, [x, -61, 0], block("soul_sand"));
    }
    let item = drop_stick(&mut s, [0.5, -60.0, 0.5], [0.4, 0.0, 0.0], 1, 32767);
    s.tick_entities();
    assert_eq!(s.entities[&item].vel[0], 0.15680000538825994);
}

/// A water current carries an item along: vanilla m1's first tick, 0.0276 a tick to the
/// east along a channel that flows east.
#[test]
fn a_water_current_carries_an_item() {
    let mut s = sim("imotion_current");
    put(&mut s, [0, -60, 0], block("water"));
    for x in 1..8 {
        put(&mut s, [x, -60, 0], st("water", &[("level", &x.to_string())]));
    }
    for x in -1..9 {
        put(&mut s, [x, -60, -1], block("stone"));
        put(&mut s, [x, -60, 1], block("stone"));
    }
    put(&mut s, [-1, -60, 0], block("stone"));
    let item = drop_stick(&mut s, [1.5, -60.0, 0.5], [0.0; 3], 1, 32767);
    s.tick_entities();
    let e = &s.entities[&item];
    assert_eq!(e.vel, [0.02758280039520264, 4.900000328104948E-4, 0.0]);
    assert!((e.pos[0] - 1.51386).abs() < 1e-9 && e.pos[1] == -59.99949999997625, "{:?}", e.pos);
}

/// Bubble columns: soul sand pushes up, magma pulls down (vanilla m2 and m3).
#[test]
fn bubble_columns_lift_and_drag_items() {
    let mut s = sim("imotion_bubbles");
    for (x, below, drag) in [(0, "soul_sand", "false"), (4, "magma_block", "true")] {
        put(&mut s, [x, -61, 0], block(below));
        for y in -60..=-56 {
            put(&mut s, [x, y, 0], st("bubble_column", &[("drag", drag)]));
        }
    }
    let up = drop_stick(&mut s, [0.5, -60.0, 0.5], [0.0; 3], 1, 32767);
    let down = drop_stick(&mut s, [4.5, -57.0, 0.5], [0.0; 3], 1, 32767);
    s.tick_entities();
    assert_eq!(s.entities[&up].vel[1], 0.05929000117721967);
    assert_eq!(s.entities[&down].vel[1], -0.028910000539394094);
}

/// An item falling onto a slime block bounces back up; on plain ground it does not.
#[test]
fn slime_blocks_bounce_items() {
    let mut s = sim("imotion_slime");
    put(&mut s, [0, -61, 0], block("slime_block"));
    let bouncy = drop_stick(&mut s, [0.5, -55.0, 0.5], [0.0; 3], 1, 32767);
    let flat = drop_stick(&mut s, [4.5, -55.0, 0.5], [0.0; 3], 1, 32767);
    let (mut up, mut flat_up) = (false, false);
    for _ in 0..40 {
        s.tick_entities();
        up |= s.entities[&bouncy].vel[1] > 0.1;
        flat_up |= s.entities[&flat].vel[1] > 0.1;
    }
    assert!(up, "bounced off the slime block");
    assert!(!flat_up, "grass does not bounce");
}

/// A cobweb holds a falling item: it moves a twentieth of the way down and loses its speed.
#[test]
fn a_cobweb_holds_an_item() {
    let mut s = sim("imotion_cobweb");
    put(&mut s, [0, -60, 0], block("cobweb"));
    put(&mut s, [0, -59, 0], block("cobweb"));
    let item = drop_stick(&mut s, [0.5, -58.5, 0.5], [0.0, -0.2, 0.0], 1, 32767);
    s.tick_entities();
    s.tick_entities();
    let e = &s.entities[&item];
    assert!(e.pos[1] > -58.8, "hardly sank: {}", e.pos[1]);
    assert!(e.vel[1].abs() < 0.05, "stopped: {}", e.vel[1]);
}

/// What lies in powder snow counts its frost, and keeps it afterwards (`TicksFrozen`); fire takes it away.
#[test]
fn powder_snow_leaves_frost_on_an_item() {
    let mut s = sim("imotion_frost");
    put(&mut s, [0, -60, 0], block("powder_snow"));
    let item = drop_stick(&mut s, [0.5, -59.9, 0.5], [0.0; 3], 1, 32767);
    let frost = |s: &Sim| s.entities[&item].more.as_ref().map_or(0, |m| m.frozen);
    (0..3).for_each(|_| s.tick_entities());
    assert_eq!(frost(&s), 3);
    put(&mut s, [0, -60, 0], 0);
    (0..3).for_each(|_| s.tick_entities());
    assert_eq!(frost(&s), 3);
    put(&mut s, [0, -60, 0], block("fire"));
    s.tick_entities();
    assert_eq!(frost(&s), 0);
}

/// Two stacks lying still join on the item's 40th tick, the smaller into the bigger; a
/// stack that can never be picked up (pickup delay 32767) never merges.
#[test]
fn resting_stacks_merge_on_the_fortieth_tick() {
    let mut s = sim("imotion_merge");
    let small = drop_stick(&mut s, [0.3, -60.0, 0.5], [0.0; 3], 1, 10);
    let big = drop_stick(&mut s, [0.9, -60.0, 0.5], [0.0; 3], 2, 10);
    let kept = drop_stick(&mut s, [4.3, -60.0, 0.5], [0.0; 3], 1, 32767);
    let kept2 = drop_stick(&mut s, [4.9, -60.0, 0.5], [0.0; 3], 2, 32767);
    for _ in 0..39 {
        s.tick_entities();
    }
    assert!(s.entities.contains_key(&small) && s.entities.contains_key(&big), "not yet");
    s.tick_entities();
    assert!(!s.entities.contains_key(&small), "the smaller stack went into the bigger");
    match &s.entities[&big].body {
        Body::Item { stack, .. } => assert_eq!(stack.count, 3),
        _ => unreachable!(),
    }
    assert!(s.entities.contains_key(&kept) && s.entities.contains_key(&kept2));
}

/// Orbs only fold together when their ids are a multiple of 40 apart, on ticks 1, 21...
#[test]
fn orbs_merge_only_forty_ids_apart() {
    let mut s = sim("imotion_orbs");
    let a = orb(&mut s, [0.5, -60.0, 0.5]);
    let b = orb(&mut s, [0.5, -60.0, 0.5]);
    while s.next_id < a + 40 {
        s.alloc_id();
    }
    let c = orb(&mut s, [0.5, -60.0, 0.5]);
    assert_eq!(c - a, 40);
    let (_, mut heard) = join(&mut s, [4.5, -60.0, 4.5]);
    while heard.try_recv().is_ok() {}
    s.tick_entities();
    while let Ok(e) = heard.try_recv() {
        assert!(!matches!(&*e, Event::EntityChanged { .. }), "nobody is told of a count that no client shows");
    }
    assert!(!s.entities.contains_key(&c), "40 ids apart: merged into the first");
    assert!(s.entities.contains_key(&b), "1 id apart: left alone");
    match s.entities[&a].body {
        Body::Xp { count, .. } => assert_eq!(count, 2),
        _ => unreachable!(),
    }
}

/// An item falling down the side of a honey block slides at vanilla's honey speed from
/// its fifth tick (vanilla m15).
#[test]
fn honey_slows_an_item_sliding_down_its_side() {
    let mut s = sim("imotion_honey");
    for y in -60..=-57 {
        put(&mut s, [0, y, 0], block("honey_block"));
    }
    let item = drop_stick(&mut s, [1.07, -57.0, 0.5], [0.0; 3], 1, 32767);
    let mut fall = Vec::new();
    for _ in 0..6 {
        s.tick_entities();
        fall.push(s.entities[&item].vel[1]);
    }
    assert_eq!(fall, [-0.03920000076293945, -0.0776160022583008, -0.115263684456482, -0.15215841372877212, -0.12485200485992436, -0.12485200485992436]);
}

/// Boats are solid to items and orbs (vanilla getEntityCollisions: canBeCollidedWith): an
/// item dropped on a boat rests on its top, 0.5625 above the ground. An orb lands there too
/// and bounces as vanilla m23 does, then, resting against the boat, counts as stuck in it
/// and hops out at a random speed (as on vanilla), so only its lowest point is checked.
#[test]
fn items_and_orbs_land_on_a_boat() {
    let mut s = sim("imotion_boat");
    // A player far enough away that the orb does not follow (8 blocks) keeps the boats loaded.
    let _watcher = super::environment_tests::join(&mut s, [4.5, -60.0, 20.5]);
    let boat = s.summon("oak_boat", [0.5, -60.0, 0.5]).unwrap();
    let under = s.summon("oak_boat", [8.5, -60.0, 0.5]).unwrap();
    s.tick_mobs();
    let item = drop_stick(&mut s, [0.5, -57.0, 0.5], [0.0; 3], 1, 32767);
    let xp = orb(&mut s, [8.5, -57.0, 0.5]);
    let mut lowest = f64::MAX;
    for tick in 1..=40 {
        s.tick_mobs();
        s.tick_entities();
        let y = s.entities[&xp].pos[1];
        lowest = lowest.min(y);
        if tick == 14 {
            // Vanilla m23's first bounce (ticks 43 and 44 there).
            assert_eq!(s.entities[&xp].vel[1], 0.13581485287159256);
        }
    }
    assert_eq!(s.mobs.list[&boat].pos[1], -60.0);
    assert_eq!(s.entities[&item].pos[1], -59.4375);
    assert!(s.entities[&item].on_ground);
    assert_eq!(s.mobs.list[&under].pos[1], -60.0);
    assert_eq!(lowest, -59.4375);
}

/// All there is to tell about an item, but for what it remembers of its last turn.
fn all_of(e: &Entity) -> String {
    let body = match &e.body {
        Body::Item { stack, pickup_delay } => (stack.count, *pickup_delay),
        _ => (0, 0),
    };
    let motion = (e.pos, e.vel.map(f64::to_bits), e.on_ground, e.support, e.no_blocks, e.stuck, e.fall, e.no_physics);
    let burns = (e.fire, e.on_fire, e.health, e.extinguish_cooldown, e.invulnerable_time, e.wet.is_dry());
    format!("{motion:?} {burns:?} {body:?} {} {} {:?} {:?} {:?}", e.age, e.ticks, e.told, e.moves, e.portal.inside)
}

/// An item that lies still only counts on (`item_rests`). Whatever happens around it, that comes to
/// the same as its whole turn, and it never rests when a whole turn would do something.
#[test]
fn resting_items_miss_nothing() {
    resting_ones_miss_nothing("items_rest", false);
}

/// The same for orbs, which players draw to them.
#[test]
fn resting_orbs_miss_nothing() {
    resting_ones_miss_nothing("orbs_rest", true);
}

fn resting_ones_miss_nothing(name: &str, orbs: bool) {
    let mut s = sim(name);
    let (player, mut rx) = join(&mut s, [30.5, -60.0, 0.5]);
    let names = [
        "air", "air", "stone", "stone", "oak_slab", "oak_fence", "water", "lava", "fire", "cobweb", "powder_snow", "tall_grass", "stone_pressure_plate", "oak_trapdoor", "honey_block", "big_dripleaf", "campfire", "snow",
        "white_carpet", "nether_portal", "bubble_column", "sweet_berry_bush", "soul_sand", "ice", "blue_ice", "slime_block", "red_bed", "hopper", "cactus", "redstone_ore", "sculk_sensor", "farmland", "dirt_path", "tripwire",
        "scaffolding", "mud", "light_weighted_pressure_plate", "cobblestone_wall", "shelf_mushroom",
    ];
    let blocks: Vec<u16> = names.iter().map(|n| block(n)).collect();
    let mut rng = fastrand::Rng::with_seed(29);
    let (mut rested, mut turns, mut woken, mut gone) = (0, 0, 0, 0);
    for round in 0..1000 {
        // (Mostly quiet ground, and now and then a heap of anything.)
        let odds = [40, 12, 3][rng.usize(0..3)];
        for n in 0..7 * 5 * 7 {
            let p = [n % 7 - 3, n / 49 - 60, n / 7 % 7 - 3];
            let state = if rng.u32(0..odds) == 0 { blocks[rng.usize(0..blocks.len())] } else { 0 };
            s.world.set_block(p[0], p[1], p[2], state);
        }
        s.tick += 1;
        let at = [rng.f64() * 4.0 - 2.0, -56.0 - rng.f64(), rng.f64() * 4.0 - 2.0];
        let delay = [0, 10, 100, 32767][rng.usize(0..4)];
        let id = if orbs { orb(&mut s, at) } else { drop_stick(&mut s, at, [0.0; 3], 1 + rng.u8(0..64), delay) };
        if let Some(e) = s.entities.get_mut(&id) {
            e.vel = [rng.f64() * 0.4 - 0.2, 0.0, rng.f64() * 0.4 - 0.2];
            e.age = [0, 5800, entity_save::UNLIMITED_AGE][rng.usize(0..3)];
        }
        let mut was = false;
        for t in 0..300 {
            s.tick += 1;
            if orbs && t % 20 == 0 {
                // (Now and then somebody stands about as far away as it feels them.)
                let near = rng.u32(0..10) == 0;
                if let Some(p) = s.players.get_mut(&player) {
                    p.snap.pos.x = if near { 7.0 + rng.f64() * 3.0 } else { 30.5 };
                }
            }
            let Some(e) = s.entities.get_mut(&id) else {
                gone += 1;
                break;
            };
            if t > 60 && rng.u32(0..50) == 0 {
                match rng.u32(0..14) {
                    0 => e.vel[rng.usize(0..3)] += rng.f64() * 0.4 - 0.2,
                    1 => e.vel[rng.usize(0..3)] = [1.0e-6, -1.0e-4, 0.0, 0.03][rng.usize(0..4)],
                    2 => e.pos[rng.usize(0..3)] += rng.f64() * 0.2 - 0.1,
                    3 => e.fire = 25,
                    4 => e.no_gravity ^= true,
                    5 => e.visual_fire ^= true,
                    6 => e.invulnerable_time = 5,
                    7 => e.portal.cooldown = 5,
                    _ => {
                        let at = e.pos.map(|c| (c + (rng.f64() - 0.5) * 2.0).floor() as i32);
                        s.world.set_block(at[0], at[1].max(-61), at[2], blocks[rng.usize(0..blocks.len())]);
                    }
                }
            }
            drain(&mut rx);
            let before = s.entities[&id].clone();
            let mut pass = s.light_pass(true);
            fastrand::seed(round * 1000 + t);
            let quick = s.item_rests(id, &pass).then(|| (all_of(&s.entities[&id]), fastrand::u64(..)));
            assert!(quick.is_none() || drain(&mut rx).is_empty());
            s.entities.remove(&id);
            s.entities.insert(id, before);
            fastrand::seed(round * 1000 + t);
            s.tick_light(id, &mut pass);
            turns += 1;
            woken += (was && quick.is_none() && t % if orbs { 20 } else { 40 } != 0) as u32;
            was = quick.is_some();
            if let Some(quick) = quick {
                let whole = s.entities.get(&id).map(all_of).unwrap_or_default();
                assert_eq!(quick, (whole, fastrand::u64(..)), "round {round}, tick {t}");
                assert!(drain(&mut rx).is_empty(), "round {round}, tick {t}: a whole turn told something");
                rested += 1;
            }
        }
        s.entities.clear();
        // (Fires and the like that it set off are over.)
        s.world.set_block(0, -61, 0, block("grass_block"));
    }
    assert!(rested > 30_000 && woken > if orbs { 300 } else { 1_000 } && gone > 20, "{rested} of {turns} rested, {woken} woken, {gone} gone");
}

/// Most of what goes through air and water has a short way round (`Entity::plain_effects`). Whatever is
/// there, its turn comes to the same as by the long one, which everything takes while somebody is shown
/// what things go through.
#[test]
fn the_short_way_misses_nothing() {
    let mut s = sim("items_short_way");
    let (_, mut rx) = join(&mut s, [30.5, -60.0, 0.5]);
    let wet = |level: &str| st("water", &[("level", level)]);
    let mut blocks: Vec<u16> = ["1", "3", "5", "7", "8", "9"].into_iter().map(wet).collect();
    blocks.extend([block("water"); 6]);
    let plain = ["air", "air", "air", "stone", "glass", "tall_grass", "kelp", "seagrass", "torch", "soul_sand", "ice", "farmland", "rail"];
    blocks.extend(plain.map(block));
    blocks.push(st("oak_slab", &[("waterlogged", "true")]));
    let rare = ["lava", "fire", "cobweb", "bubble_column", "honey_block", "slime_block", "frogspawn", "sweet_berry_bush", "stone_pressure_plate", "tripwire", "detector_rail", "powder_snow", "redstone_ore", "ladder", "cactus"];
    let rare = rare.map(block);
    let mut rng = fastrand::Rng::with_seed(43);
    let (mut short, mut swam, mut turns) = (0, 0, 0);
    for round in 0..1500u64 {
        let odd = rng.u32(0..3) == 0;
        for n in 0..5 * 4 * 5 {
            let p = [n % 5 - 2, n / 25 - 60, n / 5 % 5 - 2];
            let state = if odd && rng.u32(0..12) == 0 { rare[rng.usize(0..rare.len())] } else { blocks[rng.usize(0..blocks.len())] };
            s.world.set_block(p[0], p[1], p[2], state);
        }
        let at = [rng.f64() * 4.0 - 2.0, -60.0 + rng.f64() * 4.0, rng.f64() * 4.0 - 2.0];
        let id = match round % 4 {
            0 => orb(&mut s, at),
            1 => s.spawn_primed_tnt(at, None, Some(200)),
            _ => drop_stick(&mut s, at, [0.0; 3], 1, 32767),
        };
        if let Some(e) = s.entities.get_mut(&id) {
            // (Some are fast, and some burn.)
            let most = [0.1, 0.5, 2.5][rng.usize(0..3)];
            e.vel = std::array::from_fn(|_| (rng.f64() - 0.5) * most);
            e.fall = [0.0, 0.0, 1.5][rng.usize(0..3)];
            e.fire = [0, 0, 0, 30][rng.usize(0..4)];
        }
        for t in 0..40 {
            s.tick += 1;
            let Some(before) = s.entities.get(&id).cloned() else { break };
            let mut turn = |s: &mut Sim, long: bool| {
                s.debug.show_passes(long);
                drain(&mut rx);
                fastrand::seed(round * 1000 + t);
                let mut pass = s.light_pass(true);
                s.tick_light(id, &mut pass);
                s.debug.show_passes(false);
                let told: Vec<String> = drain(&mut rx).iter().map(|e| format!("{e:?}")).collect();
                let now = s.entities.get(&id).map(|e| (all_of(e), e.felt_nothing, e.wet.in_water(), e.rest.is_some()));
                (now, told, fastrand::u64(..))
            };
            let changes = s.world.block_changes();
            let long = turn(&mut s, true);
            if s.world.block_changes() != changes {
                // (What it has changed can't be changed twice.)
                continue;
            }
            s.entities.remove(&id);
            s.entities.insert(id, before);
            let quick = turn(&mut s, false);
            assert_eq!(quick, long, "round {round}, tick {t}");
            turns += 1;
            let (world, near) = (s.world.clone(), Near::default());
            if let Some(e) = s.entities.get_mut(&id) {
                swam += e.wet.in_water() as u32;
                // (It goes on as it was.)
                short += e.clone().plain_effects(&Live(&world, &near)).is_some() as u32;
            }
        }
        s.entities.clear();
    }
    assert!(turns > 30_000 && short > turns / 3 && swam > turns / 5, "{short} short ways of {turns}, {swam} in water");
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}
