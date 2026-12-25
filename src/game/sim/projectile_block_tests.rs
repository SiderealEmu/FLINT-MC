//! What projectiles do to the blocks they hit or pass through (vanilla `onProjectileHit` and
//! `entityInside`), on the flat test world (grass top at y = -61, so blocks sit at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

/// Projectile ticks, clearing what was removed.
fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

/// Projectile ticks with the block ticks (scheduled ticks first, as in vanilla).
pub(super) fn tick(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.run(1);
        fly(s, 1);
    }
}

/// A projectile flying straight (no gravity, no spread) from `from` along `dir`.
pub(super) fn launch(s: &mut Sim, t: u16, from: [f64; 3], dir: [f64; 3], speed: f32) -> i32 {
    let mut a = pj::new(t, from);
    a.no_gravity = true;
    pj::shoot(&mut a, dir, speed, 0.0);
    s.add_mob(a)
}

fn name_at(s: &Sim, p: [i32; 3]) -> &'static str {
    registry().block_of(s.world.get_block(p[0], p[1], p[2])).name
}

fn items(s: &Sim) -> Vec<(&'static str, u8)> {
    let mut v: Vec<_> = s
        .entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } => Some((crate::data::items::ITEMS[stack.id as usize].name, stack.count)),
            _ => None,
        })
        .collect();
    v.sort();
    v
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

#[test]
fn target_blocks_give_more_power_nearer_the_middle_for_longer_after_arrows() {
    let mut s = sim("pjb_target");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 6], "target");
    s.command_setblock([3, -60, 6], "target");
    // Dead centre: 15, for 20 ticks after an arrow.
    launch(&mut s, ty::ARROW, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 6);
    assert_eq!(s.prop([0, -60, 6], "power"), "15", "an arrow in the bullseye");
    tick(&mut s, 19);
    assert_eq!(s.prop([0, -60, 6], "power"), "15", "still on");
    tick(&mut s, 2);
    assert_eq!(s.prop([0, -60, 6], "power"), "0", "off after 20 ticks");
    // A quarter off centre: ceil(15 * 0.5) = 8, and a snowball only keeps it 8 ticks.
    launch(&mut s, ty::SNOWBALL, [3.25, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 6);
    assert_eq!(s.prop([3, -60, 6], "power"), "8", "off centre");
    tick(&mut s, 9);
    assert_eq!(s.prop([3, -60, 6], "power"), "0", "a snowball's 8 ticks");
}

#[test]
fn burning_arrows_prime_tnt_and_light_candles_and_campfires() {
    let mut s = sim("pjb_fire");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 6], "tnt");
    s.command_setblock([3, -60, 6], "tnt");
    s.command_setblock([6, -60, 6], "candle[lit=false]");
    s.command_setblock([9, -60, 6], "campfire[lit=false]");
    s.command_setblock([12, -60, 6], "candle[lit=false]");
    for x in [0.5, 6.5, 9.5] {
        let a = launch(&mut s, ty::ARROW, [x, -59.8, 0.5], [0.0, 0.0, 1.0], 1.0);
        s.mobs.list.get_mut(&a).unwrap().fire_ticks = 100;
    }
    // Cold arrows do nothing.
    launch(&mut s, ty::ARROW, [3.5, -59.8, 0.5], [0.0, 0.0, 1.0], 1.0);
    launch(&mut s, ty::ARROW, [12.5, -59.8, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 7);
    assert_eq!(name_at(&s, [0, -60, 6]), "air", "the TNT was primed");
    assert_eq!(s.entities.values().filter(|e| matches!(e.body, Body::Tnt(_))).count(), 1, "one primed TNT");
    assert_eq!(name_at(&s, [3, -60, 6]), "tnt", "a cold arrow leaves TNT alone");
    assert_eq!(s.prop([6, -60, 6], "lit"), "true", "the candle is lit");
    assert_eq!(s.prop([9, -60, 6], "lit"), "true", "the campfire is lit");
    assert_eq!(s.prop([12, -60, 6], "lit"), "false", "a cold arrow lights nothing");
    // The arrow that primed the TNT has nothing to stick in now and falls.
    fly(&mut s, 3);
    let falling = s.mobs.list.values().filter(|m| m.ty == ty::ARROW && (m.pos[0] - 0.5).abs() < 0.1).all(|m| !pj::proj(m).unwrap().in_ground);
    assert!(falling, "the arrow in the TNT drops");
}

#[test]
fn bells_ring_struck_on_the_side_and_amethyst_chimes() {
    let mut s = sim("pjb_bell");
    let (_id, mut rx) = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 6], "bell[attachment=floor,facing=north]");
    s.command_setblock([3, -60, 6], "bell[attachment=floor,facing=east]");
    s.command_setblock([6, -60, 6], "amethyst_block");
    drain(&mut rx);
    // Struck on its north face: a floor bell facing north rings.
    launch(&mut s, ty::ARROW, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    // A floor bell facing east only rings from the east or west.
    launch(&mut s, ty::ARROW, [3.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    launch(&mut s, ty::SNOWBALL, [6.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 7);
    s.run(1);
    let evs = drain(&mut rx);
    let rings: Vec<(i32, u8)> =
        evs.iter().filter_map(|e| if let Event::BlockAction { x, action: 1, param, .. } = **e { Some((x, param)) } else { None }).collect();
    assert_eq!(rings, vec![(0, 2)], "the north-facing bell swings from the north side");
    let sound = |name: &str| evs.iter().any(|e| matches!(**e, Event::Sound { java, .. } if java == name));
    assert!(sound("block.bell.use"), "the bell rang");
    assert!(sound("block.amethyst_block.chime"), "the amethyst chimed");
}

#[test]
fn tridents_break_dripstone_and_impact_projectiles_crack_pots_and_chorus_flowers() {
    let mut s = sim("pjb_break");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 6], "pointed_dripstone[vertical_direction=up,thickness=tip]");
    s.command_setblock([3, -60, 6], "pointed_dripstone[vertical_direction=up,thickness=tip]");
    s.command_setblock([6, -60, 6], "decorated_pot");
    let mut sherds = crate::nbt::Compound::new();
    let mut front = crate::nbt::Compound::new();
    front.insert("id", crate::nbt::Tag::String("minecraft:skull_pottery_sherd".into()));
    sherds.insert("front", crate::nbt::Tag::Compound(front));
    sherds.insert("back", crate::nbt::Tag::String("minecraft:brick".into()));
    let mut be = crate::nbt::Compound::new();
    be.insert("sherds", crate::nbt::Tag::Compound(sherds));
    let mut item = crate::nbt::Compound::new();
    item.insert("id", crate::nbt::Tag::String("minecraft:diamond".into()));
    item.insert("count", crate::nbt::Tag::Int(2));
    be.insert("item", crate::nbt::Tag::Compound(item));
    s.world.set_block_entity(6, -60, 6, "decorated_pot", be);
    s.command_setblock([9, -61, 6], "end_stone");
    s.command_setblock([9, -60, 6], "chorus_flower");
    s.command_setblock([12, -60, 6], "decorated_pot");
    // A fast trident shatters dripstone; a slow one doesn't.
    launch(&mut s, ty::TRIDENT, [0.5, -59.8, 0.5], [0.0, 0.0, 1.0], 2.5);
    launch(&mut s, ty::TRIDENT, [3.5, -59.8, 5.0], [0.0, 0.0, 1.0], 0.5);
    launch(&mut s, ty::SNOWBALL, [6.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    launch(&mut s, ty::ARROW, [9.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    // Ender pearls are not impact projectiles.
    launch(&mut s, ty::ENDER_PEARL, [12.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 8);
    assert_eq!(name_at(&s, [0, -60, 6]), "air", "the trident broke the dripstone");
    assert_eq!(name_at(&s, [3, -60, 6]), "pointed_dripstone", "too slow to break it");
    assert_eq!(name_at(&s, [6, -60, 6]), "air", "the pot broke");
    assert_eq!(name_at(&s, [9, -60, 6]), "air", "the chorus flower broke");
    assert_eq!(name_at(&s, [12, -60, 6]), "decorated_pot", "a pearl breaks nothing");
    let got = items(&s);
    assert!(got.contains(&("pointed_dripstone", 1)), "dripstone drop: {got:?}");
    assert!(got.contains(&("chorus_flower", 1)), "chorus flower drop: {got:?}");
    // A cracked pot drops its sherds (left, back, front, right) and spills what it held.
    assert!(got.contains(&("skull_pottery_sherd", 1)) && got.contains(&("brick", 1)), "sherds: {got:?}");
    assert!(got.contains(&("diamond", 2)), "the pot's diamonds: {got:?}");
    assert!(!got.iter().any(|g| g.0 == "decorated_pot"), "no whole pot: {got:?}");
}

#[test]
fn breaking_follows_the_game_rule_and_the_thrower() {
    let mut s = sim("pjb_rules");
    let (id, _rx) = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 6], "decorated_pot");
    s.command_setblock([3, -60, 6], "decorated_pot");
    s.rules.set("projectiles_can_break_blocks", 0);
    launch(&mut s, ty::SNOWBALL, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 7);
    assert_eq!(name_at(&s, [0, -60, 6]), "decorated_pot", "the rule keeps pots whole");
    s.rules.set("projectiles_can_break_blocks", 1);
    // An adventure mode player's snowball can't break it either.
    s.players.get_mut(&id).unwrap().gamemode = 2;
    let ball = launch(&mut s, ty::SNOWBALL, [3.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    let uuid = s.players[&id].snap.uuid;
    pj::set_owner(s.mobs.list.get_mut(&ball).unwrap(), Some((id, uuid, true)));
    fly(&mut s, 7);
    assert_eq!(name_at(&s, [3, -60, 6]), "decorated_pot", "adventure mode");
}

#[test]
fn big_dripleaves_tip_right_over_when_hit_and_come_back_up() {
    let mut s = sim("pjb_leaf");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -61, 6], "clay");
    s.command_setblock([0, -60, 6], "big_dripleaf[facing=north]");
    launch(&mut s, ty::SNOWBALL, [0.5, -59.1, 0.5], [0.0, 0.0, 1.0], 1.0);
    fly(&mut s, 7);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "full", "tipped over");
    tick(&mut s, 99);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "full", "for 100 ticks");
    tick(&mut s, 2);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "none", "back up");
    // Standing on it starts it tipping: unstable, partial, full.
    s.dripleaf_stood_on([0, -60, 6], -60.0 + 15.0 / 16.0, true);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "unstable");
    s.run(10);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "partial");
    s.run(10);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "full");
    // Power puts it back up at once.
    s.command_setblock([1, -60, 6], "redstone_block");
    let rb = kind::block(s.bs([1, -60, 6]));
    s.neighbor_changed([0, -60, 6], rb);
    assert_eq!(s.prop([0, -60, 6], "tilt"), "none", "powered");
}

#[test]
fn arrows_hold_wooden_buttons_and_plates_down_and_trip_tripwires() {
    let mut s = sim("pjb_press");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    for x in -1..=10 {
        for y in -60..=-58 {
            s.command_setblock([x, y, 7], "stone");
        }
    }
    s.command_setblock([0, -60, 6], "oak_button[face=wall,facing=north]");
    s.command_setblock([3, -60, 6], "stone_button[face=wall,facing=north]");
    s.command_setblock([6, -60, 3], "oak_pressure_plate");
    s.command_setblock([8, -60, 3], "stone_pressure_plate");
    s.command_setblock([10, -60, 3], "tripwire");
    let arrow = launch(&mut s, ty::ARROW, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    launch(&mut s, ty::ARROW, [3.5, -59.5, 0.5], [0.0, 0.0, 1.0], 1.0);
    launch(&mut s, ty::ARROW, [6.5, -57.5, 3.5], [0.0, -1.0, 0.0], 1.0);
    launch(&mut s, ty::ARROW, [8.5, -57.5, 3.5], [0.0, -1.0, 0.0], 1.0);
    // Through the string, low enough to touch it, and on into the wall.
    launch(&mut s, ty::ARROW, [10.5, -59.7, 0.5], [0.0, 0.0, 1.0], 1.0);
    tick(&mut s, 8);
    assert_eq!(s.prop([0, -60, 6], "powered"), "true", "an arrow presses a wooden button");
    assert_eq!(s.prop([3, -60, 6], "powered"), "false", "not a stone one");
    assert_eq!(s.prop([6, -60, 3], "powered"), "true", "an arrow on a wooden plate");
    assert_eq!(s.prop([8, -60, 3], "powered"), "false", "stone plates want mobs");
    assert_eq!(s.prop([10, -60, 3], "powered"), "true", "the arrow went through the string");
    // A stuck arrow keeps the button in long after its 30 ticks.
    tick(&mut s, 60);
    assert_eq!(s.prop([0, -60, 6], "powered"), "true", "held in");
    s.mobs.list.remove(&arrow);
    tick(&mut s, 31);
    assert_eq!(s.prop([0, -60, 6], "powered"), "false", "released once the arrow is gone");
}

#[test]
fn mobs_press_stone_plates_and_arrows_flying_over_strings_miss() {
    let mut s = sim("pjb_mobs");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 3], "stone_pressure_plate");
    s.command_setblock([4, -60, 3], "tripwire");
    s.summon("zombie", [0.5, -60.0, 3.5]).unwrap();
    // Over the string: half a block up is clear of it.
    launch(&mut s, ty::ARROW, [4.5, -59.3, 0.5], [0.0, 0.0, 1.0], 1.0);
    for _ in 0..6 {
        s.run(1);
        s.tick_mobs();
        fly(&mut s, 1);
    }
    assert_eq!(s.prop([0, -60, 3], "powered"), "true", "a zombie on a stone plate");
    assert_eq!(s.prop([4, -60, 3], "powered"), "false", "the arrow flew over the string");
}

#[test]
fn dispensers_shoot_arrows_thrown_items_potions_and_wind_charges() {
    use super::redstone_tests::st;
    let mut s = sim("pjb_dispense");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    let mut potion = stack("splash_potion", 1);
    let mut c = crate::nbt::Compound::new();
    c.insert("potion", crate::nbt::Tag::String("minecraft:healing".into()));
    potion.set_component("potion_contents", crate::nbt::Tag::Compound(c));
    let loads = [
        ("arrow", stack("arrow", 2)),
        ("snowball", stack("snowball", 3)),
        ("potion", potion),
        ("wind", stack("wind_charge", 1)),
        ("fire", stack("fire_charge", 1)),
    ];
    for (i, (_, load)) in loads.iter().enumerate() {
        let x = i as i32 * 3;
        s.put_container([x, -60, 0], st("dispenser", &[("facing", "south")]), "dispenser", 9, std::slice::from_ref(load));
        s.pulse([x, -60, -1]);
    }
    let of = |s: &Sim, t: u16| s.mobs.list.values().filter(|m| m.ty == t).map(|m| (m.pos, m.vel, pj::proj(m).unwrap().pickup)).collect::<Vec<_>>();
    let arrows = of(&s, ty::ARROW);
    assert_eq!(arrows.len(), 1, "one arrow per pulse");
    let (pos, vel, pickup) = arrows[0];
    // 0.7 out of the face and 0.1 up, at 1.1 with a spread of 6.
    assert!((pos[0] - 0.5).abs() < 1e-9 && (pos[1] - -59.4).abs() < 1e-9 && (pos[2] - 1.2).abs() < 1e-6, "from the face: {pos:?}");
    assert!(vel[2] > 0.9 && vel[0].abs() < 0.3 && vel[1].abs() < 0.3, "south: {vel:?}");
    assert_eq!(pickup, pj::Pickup::Allowed, "dispensed arrows can be picked up");
    assert_eq!(s.count_of([0, -60, 0], "arrow"), 1);
    assert_eq!(of(&s, ty::SNOWBALL).len(), 1, "a snowball");
    assert_eq!(s.count_of([3, -60, 0], "snowball"), 2);
    let pots = of(&s, ty::SPLASH_POTION);
    assert_eq!(pots.len(), 1, "a splash potion");
    assert!(pots[0].1[2] > 1.1, "potions go faster (1.375): {:?}", pots[0].1);
    let winds = of(&s, ty::WIND_CHARGE);
    assert_eq!(winds.len(), 1, "a wind charge");
    assert!((winds[0].0[2] - 1.5).abs() < 1e-6, "a block out of the middle (scale 1): {:?}", winds[0].0);
    assert_eq!(s.count_of([9, -60, 0], "wind_charge"), 0);
    // A fire charge leaves as a small fireball a block out of the middle, a block a tick.
    let fire = of(&s, ty::SMALL_FIREBALL);
    assert_eq!(fire.len(), 1, "a small fireball");
    let (pos, vel, _) = fire[0];
    assert!((pos[2] - 1.5).abs() < 1e-6 && (pos[0] - 12.5).abs() < 1e-9, "a block out of the middle: {pos:?}");
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    assert!((0.88..1.13).contains(&speed) && vel[2] > 0.88, "about 1 a tick, about south: {vel:?}");
    assert_eq!(s.count_of([12, -60, 0], "fire_charge"), 0);
    // They fly: the snowball breaks on the ground, the arrow lands and can be picked up.
    fly(&mut s, 40);
    assert!(of(&s, ty::SNOWBALL).is_empty(), "the snowball broke");
}

/// An arrow that rests in a block only counts its age (`arrow_waits`). Whatever the blocks around it
/// turn into meanwhile, that comes to the same as its whole turn, and it never rests when a whole
/// turn would do something.
#[test]
fn resting_arrows_miss_nothing() {
    let mut s = sim("arrows_rest");
    let (_, mut rx) = join(&mut s, [30.5, -60.0, 0.5]);
    let names = ["air", "air", "stone", "stone", "oak_slab", "oak_fence", "water", "lava", "fire", "cobweb", "powder_snow", "tall_grass", "stone_pressure_plate", "oak_trapdoor", "honey_block", "big_dripleaf", "campfire", "snow", "white_carpet", "nether_portal", "bubble_column", "sweet_berry_bush"];
    let mut rng = fastrand::Rng::with_seed(23);
    let (mut rested, mut fell, mut burnt, mut gone) = (0, 0, 0, 0);
    let all = |m: &mob::Mob| {
        // (Which of the blocks it touches it hangs on by is all the same.)
        let p = pj::Proj { held: None, ..pj::proj(m).unwrap().clone() };
        (format!("{:?}", mob::save::save(m)), format!("{p:?} {:?} {:?} {:?}", m.pos, m.vel, m.data), (m.age, m.old_yaw, m.old_pos, m.fall_distance, m.fire_ticks, m.frozen_ticks, m.removed, m.extinguish_cooldown))
    };
    for round in 0..250 {
        for n in 0..7 * 5 * 7 {
            let p = [n % 7 - 3, n / 49 - 60, n / 7 % 7 - 3];
            let name = if rng.u32(0..3) == 0 { names[rng.usize(0..names.len())] } else { "air" };
            s.world.set_block(p[0], p[1], p[2], registry().block(name).unwrap().default);
        }
        let mut a = pj::new([ty::ARROW, ty::SPECTRAL_ARROW][rng.usize(0..2)], [rng.f64() * 4.0 - 2.0, -54.0, rng.f64() * 4.0 - 2.0]);
        if rng.u32(0..3) == 0 {
            let mut tipped = stack("tipped_arrow", 1);
            tipped.set_component("potion_contents", crate::nbt::Tag::String("minecraft:swiftness".into()));
            pj::set_item(&mut a, tipped);
        }
        let old = rng.u32(0..3);
        pj::proj_mut(&mut a).unwrap().life = [0, 1150, 600][old as usize];
        pj::shoot(&mut a, [rng.f64() - 0.5, -1.0, rng.f64() - 0.5], 1.0 + rng.f32() * 2.0, 0.0);
        let id = s.add_mob(a);
        for t in 0..120 {
            s.tick += 1;
            if t == 40 && old == 2 {
                if let Some(p) = s.mobs.list.get_mut(&id).and_then(|m| pj::proj_mut(m)) {
                    p.in_ground_time = 570;
                }
            }
            let Some(m) = s.mobs.list.get(&id) else { break };
            if t > 20 && rng.u32(0..12) == 0 {
                let at = m.pos.map(|c| (c + (rng.f64() - 0.5) * 2.0).floor() as i32);
                s.world.set_block(at[0], at[1].max(-61), at[2], registry().block(names[rng.usize(0..names.len())]).unwrap().default);
            }
            let before = s.mobs.list.get(&id).unwrap().clone();
            drain(&mut rx);
            let quick = s.arrow_waits(id).then(|| all(s.mobs.list.get(&id).unwrap()));
            assert!(quick.is_none() || drain(&mut rx).is_empty());
            s.mobs.list.remove(&id);
            s.mobs.list.insert(id, before);
            let was = pj::proj(s.mobs.list.get(&id).unwrap()).unwrap().in_ground;
            s.whole_shot_turn(id, &mut Default::default());
            let m = s.mobs.list.get(&id).unwrap();
            if let Some(quick) = quick {
                assert_eq!(quick, all(m), "round {round}, tick {t}");
                assert!(drain(&mut rx).is_empty(), "round {round}, tick {t}: a whole turn told something");
                rested += 1;
            }
            fell += (was && !pj::proj(m).unwrap().in_ground) as u32;
            burnt += (was && m.fire_ticks > 0) as u32;
            if m.removed {
                gone += 1;
                s.mobs.list.remove(&id);
                break;
            }
        }
        s.mobs.list.remove(&id);
    }
    assert!(rested > 3_000 && fell > 30 && burnt > 30 && gone > 30, "{rested} rested, {fell} fell, {burnt} burnt, {gone} gone");
}
