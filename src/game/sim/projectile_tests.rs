//! Bows, arrows, tridents and thrown items on the flat test world (grass top at y = -61,
//! so players stand at y = -60).

use super::environment_tests::join;
use super::projectile::bow_power;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::{id as ty, meta};

/// Projectiles of one type: (id, pos, vel, in_ground).
fn flying(s: &Sim, t: u16) -> Vec<(i32, [f64; 3], [f64; 3], bool)> {
    let mut v: Vec<_> = s.mobs.list.values().filter(|m| m.ty == t && !m.removed).map(|m| (m.id, m.pos, m.vel, pj::proj(m).unwrap().in_ground)).collect();
    v.sort_by_key(|e| e.0);
    v
}

/// Projectile ticks (the projectile part of `tick_mobs`), clearing what was removed.
fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn count(s: &Sim, id: i32, name: &str) -> u32 {
    let item = crate::data::items::item_id(name).unwrap();
    s.players[&id].inv.slots.iter().filter(|x| x.id == item && !x.is_empty()).map(|x| x.count as u32).sum()
}

fn give(s: &mut Sim, id: i32, slot: usize, st: ItemStack) {
    s.players.get_mut(&id).unwrap().inv.set(slot, st);
}

fn enchanted(name: &str, ench: &str, level: i32) -> ItemStack {
    let mut st = stack(name, 1);
    let e = crate::game::enchant::by_key(ench).unwrap();
    crate::game::enchant::write(&mut st, "enchantments", &[(e.id, level)]);
    assert_eq!(st.enchantment(ench), level as u8);
    st
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// Draw the bow in the main hand for `ticks` and let go.
fn shoot_bow(s: &mut Sim, id: i32, ticks: u64) {
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some(), "drawing");
    s.tick += ticks;
    s.stop_using(id);
}

#[test]
fn bow_power_follows_the_draw_time() {
    assert_eq!(bow_power(0), 0.0);
    assert!((bow_power(10) - (0.25 + 1.0) / 3.0).abs() < 1e-6);
    assert_eq!(bow_power(20), 1.0);
    assert_eq!(bow_power(100), 1.0);
}

#[test]
fn a_full_draw_shoots_a_crit_arrow_that_sticks_in_a_wall() {
    let mut s = sim("proj_bow_wall");
    for y in -60..=-57 {
        for x in -3..=3 {
            s.command_setblock([x, y, 12], "stone");
        }
    }
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("bow", 1));
    give(&mut s, id, 1, stack("arrow", 5));
    shoot_bow(&mut s, id, 20);
    assert_eq!(count(&s, id, "arrow"), 4, "one arrow used");
    let a = flying(&s, ty::ARROW);
    assert_eq!(a.len(), 1);
    let (aid, pos, vel, _) = a[0];
    assert!((pos[1] - (-60.0 + 1.62 - 0.1)).abs() < 1e-4, "from the eyes, a little lower: {pos:?}");
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    assert!(vel[2] > 2.9 && (speed - 3.0).abs() < 0.1, "south at 3 blocks a tick: {vel:?}");
    let m = &s.mobs.list[&aid];
    assert!(pj::proj(m).unwrap().crit && m.data.byte(meta::ABSTRACT_ARROW_ID_FLAGS) & 1 != 0, "a full draw is a crit");
    assert_eq!(pj::proj(m).unwrap().pickup, pj::Pickup::Allowed);
    assert_eq!(m.data.int(meta::ARROW_ID_EFFECT_COLOR), -1, "no potion colour");
    fly(&mut s, 10);
    let a = flying(&s, ty::ARROW);
    assert_eq!(a.len(), 1);
    let (_, pos, vel, in_ground) = a[0];
    assert!(in_ground, "stuck after 10 ticks: {pos:?}");
    assert!(pos[2] < 12.0 && pos[2] > 11.9, "in the wall's face: {pos:?}");
    assert_eq!(vel, [0.0; 3]);
    assert!(s.mobs.list[&aid].data.bool(meta::ABSTRACT_ARROW_IN_GROUND));
    // A short draw does nothing.
    s.use_item(id, 0);
    s.tick += 2;
    s.stop_using(id);
    assert_eq!(count(&s, id, "arrow"), 4, "under 0.1 power shoots nothing");
}

#[test]
fn a_stuck_arrow_is_picked_up_after_it_stops_shaking() {
    let mut s = sim("proj_pickup");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("bow", 1));
    give(&mut s, id, 1, stack("arrow", 1));
    {
        let p = s.players.get_mut(&id).unwrap();
        p.snap.pos.pitch = -5.0;
    }
    shoot_bow(&mut s, id, 20);
    assert_eq!(count(&s, id, "arrow"), 0);
    // Up and down onto the grass some way south.
    let mut landed = None;
    for _ in 0..200 {
        fly(&mut s, 1);
        if let Some(a) = flying(&s, ty::ARROW).first().filter(|a| a.3) {
            landed = Some(a.1);
            break;
        }
    }
    let at = landed.expect("the arrow lands");
    assert!((at[1] - -60.0).abs() < 0.1 && at[2] > 10.0 && at[2] < 47.0, "on the grass some way south: {at:?}");
    let p = s.players.get_mut(&id).unwrap();
    p.snap.pos.x = at[0];
    p.snap.pos.y = -60.0;
    p.snap.pos.z = at[2] - 1.0;
    fly(&mut s, 1);
    assert_eq!(count(&s, id, "arrow"), 0, "still shaking");
    fly(&mut s, 7);
    assert_eq!(count(&s, id, "arrow"), 1, "picked up again");
    assert!(flying(&s, ty::ARROW).is_empty());
}

#[test]
fn infinity_keeps_arrows_and_its_arrow_is_creative_only() {
    let mut s = sim("proj_infinity");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, enchanted("bow", "infinity", 1));
    give(&mut s, id, 1, stack("arrow", 1));
    shoot_bow(&mut s, id, 20);
    assert_eq!(count(&s, id, "arrow"), 1, "Infinity uses no plain arrows");
    let a = flying(&s, ty::ARROW);
    assert_eq!(pj::proj(&s.mobs.list[&a[0].0]).unwrap().pickup, pj::Pickup::CreativeOnly);
}

#[test]
fn arrows_hurt_mobs_and_stick_in_them() {
    let mut s = sim("proj_hit_mob");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("bow", 1));
    give(&mut s, id, 1, stack("arrow", 4));
    let cow = s.summon("cow", [0.5, -61.0 + 1.0, 6.5]).unwrap();
    let before = s.mobs.list[&cow].health;
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 12.0;
    shoot_bow(&mut s, id, 20);
    fly(&mut s, 5);
    let m = &s.mobs.list[&cow];
    assert!(m.health <= before - 6.0, "at least ceil(3 x 2) damage: {} -> {}", before, m.health);
    assert_eq!(m.data.int(meta::LIVING_ENTITY_ARROW_COUNT), 1, "an arrow stuck in it");
    assert!(flying(&s, ty::ARROW).is_empty(), "the arrow is gone");
}

#[test]
fn players_shot_by_players_get_hurt_and_the_shooter_hears_it() {
    let mut s = sim("proj_hit_player");
    let (a, mut rxa) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rxb) = join(&mut s, [0.5, -60.0, 8.5]);
    give(&mut s, a, 0, stack("bow", 1));
    give(&mut s, a, 1, stack("arrow", 4));
    // Aim at the target's chest.
    s.players.get_mut(&a).unwrap().snap.pos.pitch = 3.0;
    shoot_bow(&mut s, a, 20);
    drain(&mut rxa);
    fly(&mut s, 5);
    let h = s.players[&b].health;
    assert!(h <= 14.0, "full-power arrow does at least 6: {h}");
    assert!(drain(&mut rxa).iter().any(|e| matches!(**e, Event::GameEvent { event: 6, .. })), "the ding");
}

#[test]
fn snowballs_fly_with_their_own_gravity_and_break_on_the_ground() {
    let mut s = sim("proj_snowball");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("snowball", 16));
    s.use_item(id, 0);
    assert_eq!(count(&s, id, "snowball"), 15);
    let b = flying(&s, ty::SNOWBALL);
    assert_eq!(b.len(), 1);
    let v0 = b[0].2;
    assert!((v0[2] - 1.5).abs() < 0.05, "1.5 blocks a tick: {v0:?}");
    fly(&mut s, 1);
    let v1 = flying(&s, ty::SNOWBALL)[0].2;
    // ThrowableProjectile: drag 0.99 and gravity 0.03 before the move.
    assert!((v1[1] - (v0[1] * 0.99 - 0.03)).abs() < 1e-3, "{v0:?} -> {v1:?}");
    let m = &s.mobs.list[&b[0].0];
    match m.data.get(meta::THROWABLE_ITEM_PROJECTILE_ITEM_STACK) {
        crate::game::mob::data::Value::Item(st) => assert_eq!(st.info().name, "snowball"),
        v => panic!("item data {v:?}"),
    }
    fly(&mut s, 60);
    assert!(flying(&s, ty::SNOWBALL).is_empty(), "broke on the ground");
}

#[test]
fn ender_pearls_take_the_thrower_along_for_five_damage() {
    let mut s = sim("proj_pearl");
    for y in -60..=-55 {
        for x in -3..=3 {
            s.command_setblock([x, y, 10], "stone");
        }
    }
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("ender_pearl", 2));
    s.use_item(id, 0);
    assert_eq!(count(&s, id, "ender_pearl"), 1);
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::Cooldown { ticks: 20, .. })), "a second of cooldown");
    s.use_item(id, 0);
    assert_eq!(count(&s, id, "ender_pearl"), 1, "nothing thrown while cooling down");
    fly(&mut s, 20);
    assert!(flying(&s, ty::ENDER_PEARL).is_empty(), "the pearl broke on the wall");
    let p = &s.players[&id];
    assert!(p.snap.pos.z > 7.0 && p.snap.pos.z < 10.0, "teleported to the wall: {:?}", p.snap.pos);
    assert_eq!(p.health, 15.0, "5 damage");
}

#[test]
fn a_thrown_trident_hurts_for_eight_and_comes_back_with_loyalty() {
    let mut s = sim("proj_trident");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, enchanted("trident", "loyalty", 3));
    let cow = s.summon("cow", [0.5, -60.0, 5.5]).unwrap();
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 5.0;
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    assert_eq!(count(&s, id, "trident"), 0, "thrown");
    let tr = flying(&s, ty::TRIDENT);
    assert_eq!(tr.len(), 1);
    assert_eq!(s.mobs.list[&tr[0].0].data.byte(meta::THROWN_TRIDENT_ID_LOYALTY), 3);
    fly(&mut s, 4);
    assert!(s.mobs.list[&cow].health <= 2.0, "8 damage to a 10 health cow: {}", s.mobs.list[&cow].health);
    assert!(pj::proj(&s.mobs.list[&tr[0].0]).unwrap().dealt_damage);
    // Loyalty brings it home.
    let mut back = false;
    for _ in 0..200 {
        fly(&mut s, 1);
        if count(&s, id, "trident") == 1 {
            back = true;
            break;
        }
    }
    assert!(back, "returned to the thrower");
    assert!(flying(&s, ty::TRIDENT).is_empty());
}

#[test]
fn mobs_can_shoot_arrows_through_the_api() {
    let mut s = sim("proj_mob_api");
    // Entities only tick near players.
    let _p = join(&mut s, [8.5, -60.0, 0.5]);
    let sk = s.summon("skeleton", [0.5, -60.0, 0.5]).unwrap();
    let zombie = s.summon("zombie", [0.5, -60.0, 8.5]).unwrap();
    let shooter = pj::Shooter::of_mob(&s.mobs.list[&sk]);
    let target = s.mobs.list[&zombie].pos;
    let mut a = pj::mob_arrow(&shooter, &stack("arrow", 1), 1.0, None, crate::game::mob::Difficulty::Normal);
    // As a skeleton aims: a third of the way up the target, lobbed by a fifth of the distance.
    let dir = pj::aim_at(a.pos, [target[0], target[1] + 1.95 / 3.0, target[2]], 0.2);
    pj::shoot(&mut a, dir, 1.6, 0.0);
    let aid = s.add_mob(a);
    let m = &s.mobs.list[&aid];
    assert_eq!(pj::proj(m).unwrap().pickup, pj::Pickup::Disallowed, "mob arrows can't be picked up");
    let before = s.mobs.list[&zombie].health;
    fly(&mut s, 10);
    assert!(s.mobs.list[&zombie].health < before, "hit the zombie");
}

#[test]
fn tipped_arrows_carry_the_potion_colour_bedrock_knows() {
    let mut st = stack("tipped_arrow", 1);
    let mut c = crate::nbt::Compound::new();
    c.insert("potion", crate::nbt::Tag::String("minecraft:poison".into()));
    st.set_component("potion_contents", crate::nbt::Tag::Compound(c));
    let mut a = pj::new(ty::ARROW, [0.5, -60.0, 0.5]);
    pj::set_item(&mut a, st);
    // Geyser's colour for poison, which Bedrock shows as tipped arrow 26.
    assert_eq!(a.data.int(meta::ARROW_ID_EFFECT_COLOR) & 0xFF_FFFF, 8889187);
}

/// Hold the use button on a crossbow for `ticks` player ticks (`onUseTick` each tick).
fn charge_crossbow(s: &mut Sim, id: i32, ticks: u32) {
    s.use_item(id, 0);
    for _ in 0..ticks {
        s.crossbow_tick(id);
        s.tick += 1;
    }
    s.stop_using(id);
}

fn sound_names(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<&'static str> {
    drain(rx)
        .iter()
        .filter_map(|e| match **e {
            Event::Sound { java, .. } => Some(java),
            _ => None,
        })
        .collect()
}

#[test]
fn multishot_spreads_ten_degrees_each_way() {
    assert_eq!(pj::spread_angles(1, 0.0), vec![0.0]);
    assert_eq!(pj::spread_angles(3, 10.0), vec![0.0, -10.0, 10.0]);
    let d = pj::crossbow_direction(0.0, 0.0, 0.0);
    assert!((d[2] - 1.0).abs() < 1e-6 && d[0].abs() < 1e-6, "straight ahead: {d:?}");
    let l = pj::crossbow_direction(0.0, 0.0, 10.0);
    let r = pj::crossbow_direction(0.0, 0.0, -10.0);
    assert!((l[0].atan2(l[2]).to_degrees().abs() - 10.0).abs() < 0.01 && (l[0] + r[0]).abs() < 1e-6, "{l:?} {r:?}");
}

#[test]
fn a_crossbow_loads_in_25_ticks_and_fires_a_crit_arrow() {
    let mut s = sim("proj_crossbow");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("crossbow", 1));
    give(&mut s, id, 1, stack("arrow", 3));
    drain(&mut rx);
    charge_crossbow(&mut s, id, 25);
    assert!(super::projectile::charged(&s.players[&id].inv.slots[0]).is_empty(), "not loaded after 24 ticks of drawing");
    assert_eq!(count(&s, id, "arrow"), 3);
    let heard = sound_names(&mut rx);
    assert!(heard.contains(&"item.crossbow.loading_start") && heard.contains(&"item.crossbow.loading_middle"), "{heard:?}");
    charge_crossbow(&mut s, id, 26);
    let loaded = super::projectile::charged(&s.players[&id].inv.slots[0]);
    assert_eq!(loaded.len(), 1, "loaded on the 25th tick");
    assert_eq!(count(&s, id, "arrow"), 2, "one arrow went in");
    assert!(sound_names(&mut rx).contains(&"item.crossbow.loading_end"));
    // Using it again fires.
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_none(), "a loaded crossbow fires instead of drawing");
    assert!(super::projectile::charged(&s.players[&id].inv.slots[0]).is_empty(), "empty again");
    let a = flying(&s, ty::ARROW);
    assert_eq!(a.len(), 1);
    let speed = (a[0].2[0].powi(2) + a[0].2[1].powi(2) + a[0].2[2].powi(2)).sqrt();
    assert!((speed - 3.15).abs() < 0.1, "3.15 blocks a tick: {speed}");
    let m = &s.mobs.list[&a[0].0];
    assert!(pj::proj(m).unwrap().crit, "a player's crossbow arrows are crits");
    assert_eq!(pj::proj(m).unwrap().sound, "item.crossbow.hit");
    assert!(sound_names(&mut rx).contains(&"item.crossbow.shoot"));
    assert_eq!(s.players[&id].inv.slots[0].damage(), 1, "a point of durability");
}

#[test]
fn multishot_loads_three_for_one_arrow_and_quick_charge_is_faster() {
    let mut s = sim("proj_multishot");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut cb = enchanted("crossbow", "multishot", 1);
    let qc = crate::game::enchant::by_key("quick_charge").unwrap().id;
    let ms = crate::game::enchant::by_key("multishot").unwrap().id;
    crate::game::enchant::write(&mut cb, "enchantments", &[(ms, 1), (qc, 3)]);
    give(&mut s, id, 0, cb);
    give(&mut s, id, 1, stack("arrow", 3));
    charge_crossbow(&mut s, id, 11);
    let loaded = super::projectile::charged(&s.players[&id].inv.slots[0]);
    assert_eq!(loaded.len(), 3, "Quick Charge III loads in 10 ticks, Multishot three arrows");
    assert_eq!(count(&s, id, "arrow"), 2, "for one arrow");
    assert_eq!(loaded.iter().filter(|x| x.component("intangible_projectile").is_some()).count(), 2, "the copies can't be picked up");
    s.use_item(id, 0);
    let a = flying(&s, ty::ARROW);
    assert_eq!(a.len(), 3, "three arrows");
    let mut yaws: Vec<f64> = a.iter().map(|x| x.2[0].atan2(x.2[2]).to_degrees()).collect();
    yaws.sort_by(|x, y| x.partial_cmp(y).unwrap());
    assert!(yaws[0] < -8.0 && yaws[1].abs() < 2.0 && yaws[2] > 8.0, "spread 10 degrees each way: {yaws:?}");
    let pickups: Vec<_> = a.iter().map(|x| pj::proj(&s.mobs.list[&x.0]).unwrap().pickup).collect();
    assert_eq!(pickups.iter().filter(|&&p| p == pj::Pickup::CreativeOnly).count(), 2, "{pickups:?}");
    assert_eq!(s.players[&id].inv.slots[0].damage(), 3, "a point of durability an arrow");
}
