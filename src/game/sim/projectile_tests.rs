//! Bows, arrows, tridents and thrown items on the flat test world (grass top at y = -61,
//! so players stand at y = -60).

use super::environment_tests::join;
use super::projectile::bow_power;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::track;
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

/// `CANCEL_USE_ITEM`, and stepping into another world: the bow is lowered, and nothing flies.
#[test]
fn a_bow_is_lowered_without_a_shot() {
    let mut s = sim("proj_lowered");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("bow", 1));
    give(&mut s, id, 1, stack("arrow", 2));
    s.use_item(id, 0);
    s.tick += 20;
    s.handle(ToGame::CancelUse { id });
    assert!(s.players[&id].using.is_none());
    assert!(flying(&s, ty::ARROW).is_empty());
    assert_eq!(count(&s, id, "arrow"), 2);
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
    assert!((at[1] - -60.0).abs() < 0.1 && at[2] > 10.0 && at[2] < 70.0, "on the grass some way south: {at:?}");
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

/// Vanilla shows a thrown thing the moment it is there, so its bits are seen even when it
/// hits something in the same tick.
#[test]
fn a_snowball_that_breaks_at_once_is_seen() {
    let mut s = sim("snowball_at_once");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("snowball", 16));
    let p = s.players.get_mut(&id).unwrap();
    p.snap.pos.pitch = 90.0;
    p.snap.pos.y = -60.9;
    drain(&mut rx);
    s.use_item(id, 0);
    s.tick += 1;
    s.tick_mobs();
    let told: Vec<_> = drain(&mut rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::MobsShown(l) => Some(("shown", l[0].id)),
            Event::MobsHidden(l) => Some(("hidden", l[0])),
            Event::MobUpdates(l) => l.iter().find_map(|u| match u {
                track::MobUpdate::Event { id, event: 3 } => Some(("bits", *id)),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    let ball = told[0].1;
    assert_eq!(told, [("shown", ball), ("bits", ball), ("hidden", ball)]);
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
    // An adult (a summoned zombie is a baby 5% of the time, too short for this aim).
    let adult = crate::command::snbt::parse_str("{IsBaby:0b}").ok().unwrap().as_compound().unwrap().clone();
    let zombie = s.summon_nbt("zombie", [0.5, -60.0, 8.5], &adult).unwrap();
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
    for held in 0..ticks {
        s.crossbow_tick(id, held.into());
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
    charge_crossbow(&mut s, id, 24);
    assert!(super::projectile::charged(&s.players[&id].inv.slots[0]).is_empty(), "not loaded after 24 ticks of drawing");
    assert_eq!(count(&s, id, "arrow"), 3);
    let heard = sound_names(&mut rx);
    assert!(heard.contains(&"item.crossbow.loading_start") && heard.contains(&"item.crossbow.loading_middle"), "{heard:?}");
    charge_crossbow(&mut s, id, 25);
    let loaded = super::projectile::charged(&s.players[&id].inv.slots[0]);
    assert_eq!(loaded.len(), 1, "loaded in 25 ticks (letting go is a tick of its own)");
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
    charge_crossbow(&mut s, id, 10);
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

fn potion(name: &str, potion: &str) -> ItemStack {
    let mut st = stack(name, 1);
    st.set_component("potion_contents", crate::nbt::Tag::String(format!("minecraft:{potion}").into()));
    st
}

/// Throw the held potion straight down (pitch 90) so it breaks at the thrower's feet.
fn throw_down(s: &mut Sim, id: i32) {
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 90.0;
    s.use_item(id, 0);
    fly(s, 10);
}

#[test]
fn splash_healing_heals_players_and_hurts_the_undead() {
    let mut s = sim("proj_splash_heal");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().health = 10.0;
    let zombie = s.summon("zombie", [2.5, -60.0, 0.5]).unwrap();
    give(&mut s, id, 0, potion("splash_potion", "healing"));
    drain(&mut rx);
    throw_down(&mut s, id);
    assert!(flying(&s, ty::SPLASH_POTION).is_empty(), "broke");
    let h = s.players[&id].health;
    assert!(h > 12.0, "healed by up to 4: {h}");
    let z = s.mobs.list[&zombie].health;
    assert!(z < 20.0, "the zombie 2 blocks away is hurt by healing: {z}");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(**e, Event::LevelEvent { java: 2007, .. })), "instant potion particles");
    assert!(evs.iter().any(|e| matches!(**e, Event::LevelEvent { java: 1054, .. })), "and its break sound");
}

#[test]
fn splash_poison_lasts_less_further_away() {
    let mut s = sim("proj_splash_poison");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let near = s.summon("cow", [0.5, -60.0, 1.5]).unwrap();
    let far = s.summon("cow", [3.5, -60.0, 0.5]).unwrap();
    give(&mut s, id, 0, potion("splash_potion", "poison"));
    throw_down(&mut s, id);
    let poison = |s: &Sim, m: i32| s.mobs.list[&m].effects.iter().find(|e| e.id == crate::game::effect::POISON).map(|e| e.duration);
    let (a, b) = (poison(&s, near), poison(&s, far));
    assert!(a.is_some() && b.is_some(), "both poisoned: {a:?} {b:?}");
    assert!(a.unwrap() > b.unwrap() && a.unwrap() <= 900, "the near cow longer, at most 45 s: {a:?} {b:?}");
    assert!(s.players[&id].effects.iter().any(|e| e.id == crate::game::effect::POISON), "the thrower too");
}

#[test]
fn splash_water_puts_out_fire_and_burning_players() {
    let mut s = sim("proj_splash_water");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().env.fire = 100;
    s.command_setblock([0, -60, 2], "fire");
    s.command_setblock([0, -61, 2], "netherrack");
    give(&mut s, id, 0, potion("splash_potion", "water"));
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 60.0;
    s.use_item(id, 0);
    fly(&mut s, 10);
    assert!(flying(&s, ty::SPLASH_POTION).is_empty(), "broke");
    assert!(s.players[&id].env.fire <= 0, "no longer burning: {}", s.players[&id].env.fire);
    let fires: Vec<_> = (-2..=2).flat_map(|z| (-1..=1).map(move |x| [x, -60, z])).filter(|&p| registry().block_of(s.bs(p)).name == "fire").collect();
    assert!(fires.is_empty(), "the fire is out: {fires:?}");
}

/// The area effect clouds: (id, radius, waiting).
fn clouds(s: &Sim) -> Vec<(i32, f32, bool)> {
    use crate::game::mob::cloud;
    s.mobs.list.values().filter(|m| m.ty == ty::AREA_EFFECT_CLOUD && !m.removed).map(|m| (m.id, cloud::radius(m), cloud::waiting(m))).collect()
}

#[test]
fn lingering_poison_leaves_a_shrinking_cloud() {
    let mut s = sim("proj_linger_poison");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let near = s.summon("cow", [1.5, -60.0, 0.5]).unwrap();
    let far = s.summon("cow", [5.5, -60.0, 0.5]).unwrap();
    give(&mut s, id, 0, potion("lingering_potion", "poison"));
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 90.0;
    s.use_item(id, 0);
    let mut ticks = 0;
    while clouds(&s).is_empty() && ticks < 20 {
        fly(&mut s, 1);
        ticks += 1;
    }
    let c = clouds(&s);
    assert_eq!(c.len(), 1, "one cloud: {c:?}");
    assert!(flying(&s, ty::LINGERING_POTION).is_empty(), "the bottle broke");
    let poison = |s: &Sim, m: i32| s.mobs.list[&m].effects.iter().find(|e| e.id == crate::game::effect::POISON).map(|e| e.duration);
    // The cloud waits 10 ticks before it does anything.
    fly(&mut s, 9);
    assert!(clouds(&s)[0].2, "still waiting");
    assert_eq!(poison(&s, near), None);
    fly(&mut s, 1);
    let c = clouds(&s);
    assert!(!c[0].2, "no longer waiting");
    // A quarter of poison's 45 s, for everyone within the radius.
    assert_eq!(poison(&s, near), Some(225));
    assert_eq!(poison(&s, far), None, "outside the radius");
    let p = s.players[&id].effects.iter().find(|e| e.id == crate::game::effect::POISON).map(|e| e.duration);
    assert_eq!(p, Some(225), "the thrower too");
    // Half a block less for each of the two, and 3/600 a tick.
    let r = c[0].1;
    assert!((r - (3.0 - 1.0 - 3.0 / 600.0)).abs() < 1e-4, "radius {r}");
    // They are affected again only after 20 ticks.
    fly(&mut s, 19);
    assert!((clouds(&s)[0].1 - (r - 19.0 * 3.0 / 600.0)).abs() < 1e-4, "no one affected meanwhile");
    fly(&mut s, 1);
    assert!(clouds(&s)[0].1 < r - 1.0, "both again: {:?}", clouds(&s));
    fly(&mut s, 60);
    assert!(clouds(&s).is_empty(), "gone below half a block");
}

#[test]
fn lingering_healing_hurts_a_zombie_at_half_strength() {
    let mut s = sim("proj_linger_heal");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().health = 10.0;
    let zombie = s.summon("zombie", [2.0, -60.0, 0.5]).unwrap();
    give(&mut s, id, 0, potion("lingering_potion", "healing"));
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 90.0;
    s.use_item(id, 0);
    fly(&mut s, 30);
    assert!(!clouds(&s).is_empty(), "a cloud");
    assert_eq!(s.players[&id].health, 12.0, "healed by 2");
    assert_eq!(s.mobs.list[&zombie].health, 17.0, "harmed by 3");
}

#[test]
fn lingering_water_leaves_no_cloud() {
    let mut s = sim("proj_linger_water");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, potion("lingering_potion", "water"));
    throw_down(&mut s, id);
    assert!(flying(&s, ty::LINGERING_POTION).is_empty(), "broke");
    assert!(clouds(&s).is_empty());
}

// ---------- wind charges ----------

fn at_block(s: &Sim, p: [i32; 3]) -> u16 {
    s.world.get_block(p[0], p[1], p[2])
}

fn prop<'a>(s: &Sim, p: [i32; 3], k: &str) -> Option<&'a str> {
    registry().prop(at_block(s, p), k)
}

#[test]
fn wind_charges_fly_straight_and_burst_on_walls() {
    let mut s = sim("proj_wind_fly");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for x in -2..=2 {
        for y in -60..=-57 {
            s.command_setblock([x, y, 6], "stone");
        }
    }
    give(&mut s, id, 0, stack("wind_charge", 2));
    drain(&mut rx);
    s.use_item(id, 0);
    let w = flying(&s, ty::WIND_CHARGE);
    assert_eq!(w.len(), 1, "a wind charge");
    assert_eq!(count(&s, id, "wind_charge"), 1, "one used");
    let (y0, v0) = (w[0].1[1], w[0].2);
    // Spread by an uncertainty of 1, as thrown items are.
    assert!((v0[2] - 1.5).abs() < 0.05 && v0[1].abs() < 0.05, "1.5 a tick straight ahead: {v0:?}");
    // A second throw within half a second is blocked.
    s.use_item(id, 0);
    assert_eq!(flying(&s, ty::WIND_CHARGE).len(), 1, "cooldown");
    fly(&mut s, 2);
    let w = flying(&s, ty::WIND_CHARGE);
    assert!((w[0].1[1] - (y0 + 2.0 * v0[1])).abs() < 1e-9, "no gravity");
    assert!(w[0].2 == v0, "no drag or speed-up: {:?}", w[0].2);
    drain(&mut rx);
    fly(&mut s, 4);
    assert!(flying(&s, ty::WIND_CHARGE).is_empty(), "burst on the wall");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(**e, Event::Explosion { blast: Blast::WindCharge, small: true, .. })), "a small wind burst");
    assert!(!evs.iter().any(|e| matches!(**e, Event::Hurt { .. })), "it hurts no one");
    for x in -2..=2 {
        assert_eq!(registry().block_of(at_block(&s, [x, -59, 6])).name, "stone", "the wall stands");
    }
}

#[test]
fn wind_bursts_swing_doors_flip_levers_and_press_buttons() {
    let mut s = sim("proj_wind_blocks");
    let (_id, _rx) = join(&mut s, [0.5, -60.0, 8.5]);
    s.command_setblock([3, -60, 0], "oak_door[half=lower,facing=north]");
    s.command_setblock([3, -59, 0], "oak_door[half=upper,facing=north]");
    s.command_setblock([4, -60, 1], "lever[face=floor,facing=north]");
    s.command_setblock([2, -60, 1], "oak_button[face=floor,facing=north]");
    s.command_setblock([7, -60, 0], "iron_door[half=lower,facing=north]");
    s.command_setblock([7, -59, 0], "iron_door[half=upper,facing=north]");
    s.command_setblock([7, -60, 2], "candle[lit=true]");
    // A burst just in front of the door, as a charge that hit it leaves.
    s.explode_as([3.5, -59.5, 1.1], 1.2, false, super::explosion::Interaction::Trigger, None, None, Blast::WindCharge);
    assert_eq!(prop(&s, [3, -60, 0], "open"), Some("true"), "the door opens");
    assert_eq!(prop(&s, [3, -59, 0], "open"), Some("true"), "both halves");
    assert_eq!(prop(&s, [4, -60, 1], "powered"), Some("true"), "the lever flips");
    assert_eq!(prop(&s, [2, -60, 1], "powered"), Some("true"), "the button is pressed");
    // Iron doors stay shut; candles go out.
    s.trigger_block([7, -60, 0]);
    assert_eq!(prop(&s, [7, -60, 0], "open"), Some("false"));
    s.trigger_block([7, -60, 2]);
    assert_eq!(prop(&s, [7, -60, 2], "lit"), Some("false"));
}

#[test]
fn a_wind_charge_jump_spares_the_fall_back_down() {
    let mut s = sim("proj_wind_jump");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    drain(&mut rx);
    // A charge thrown at the feet bursts a quarter block above the ground.
    s.explode_as([0.5, -59.75, 0.5], 1.2, false, super::explosion::Interaction::Trigger, None, None, Blast::WindCharge);
    let evs = drain(&mut rx);
    assert!(
        evs.iter().any(|e| matches!(**e, Event::Impulse(v) if v[1] > 0.5)),
        "pushed up: {:?}",
        evs.iter().filter(|e| matches!(***e, Event::Impulse(_))).collect::<Vec<_>>()
    );
    let hp = s.players[&id].health;
    let p0 = s.players[&id].snap.pos;
    // Up 10 blocks and back down onto the same ground.
    for k in 1..=10 {
        s.moved(id, Pos { y: -60.0 + k as f64, on_ground: false, ..p0 });
    }
    for k in (0..10).rev() {
        s.moved(id, Pos { y: -60.0 + k as f64, on_ground: k == 0, ..p0 });
    }
    assert_eq!(s.players[&id].health, hp, "no fall damage landing where the burst was");
    // A plain 10 block fall still hurts.
    for k in 1..=10 {
        s.moved(id, Pos { y: -60.0 + k as f64, on_ground: false, ..p0 });
    }
    for k in (0..10).rev() {
        s.moved(id, Pos { y: -60.0 + k as f64, on_ground: k == 0, ..p0 });
    }
    assert!(s.players[&id].health < hp, "but the next fall does");
}

#[test]
fn wind_charges_hit_mobs_for_one_and_save_their_acceleration() {
    let mut s = sim("proj_wind_mob");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let cow = s.summon("cow", [0.5, -60.0, 4.5]).unwrap();
    give(&mut s, id, 0, stack("wind_charge", 1));
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 20.0;
    s.use_item(id, 0);
    fly(&mut s, 6);
    assert!(flying(&s, ty::WIND_CHARGE).is_empty(), "burst on the cow");
    let c = &s.mobs.list[&cow];
    assert_eq!(c.health, 9.0, "1 damage");
    assert!(c.vel[2] > 0.1, "and pushed away: {:?}", c.vel);
    let mut m = pj::thrown_wind(ty::WIND_CHARGE, [0.0; 3]);
    let mut t = crate::nbt::Compound::new();
    crate::game::mob::kinds::Behavior::save(&pj::PROJECTILE, &m, &mut t);
    assert_eq!(t.float("acceleration_power"), Some(0.0));
    crate::game::mob::kinds::Behavior::load(&pj::PROJECTILE, &mut m, &crate::nbt::Compound::new());
    assert_eq!(pj::proj(&m).unwrap().acceleration, 0.1, "vanilla's default when the key is missing");
    let only_made = s.summon("wind_charge", [0.5, -50.0, 4.5]).unwrap();
    assert_eq!(pj::proj(&s.mobs.list[&only_made]).unwrap().acceleration, 0.1, "a command's flies ever faster");
}

#[test]
fn riptide_spins_the_thrower_into_what_they_fly_at() {
    let mut s = sim("proj_riptide");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.command_setblock([0, -60, 0], "water");
    s.command_setblock([0, -59, 0], "water");
    give(&mut s, id, 0, enchanted("trident", "riptide", 1));
    let cow = s.summon("cow", [0.5, -60.0, 6.5]).unwrap();
    s.use_item(id, 0);
    s.tick += 10;
    drain(&mut rx);
    s.stop_using(id);
    assert_eq!(count(&s, id, "trident"), 1, "kept: riptide throws the player, not the trident");
    assert!(flying(&s, ty::TRIDENT).is_empty());
    assert!(s.eng.spins.contains_key(&id), "spinning");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(**e, Event::SpinAttack { id: i, on: true } if i == id)), "everyone sees the spin");
    assert!(evs.iter().any(|e| matches!(**e, Event::SoundFrom { java: "item.trident.riptide_1", .. })));
    assert!(evs.iter().any(|e| matches!(**e, Event::Sound { java: "", bedrock: "item.trident.riptide_1", .. })));
    // The client flies itself; a tick later it is at the cow.
    s.player_server_motion(id);
    assert_eq!(s.mobs.list[&cow].health, 10.0, "nothing touched yet");
    {
        let p = s.players.get_mut(&id).unwrap();
        p.snap.pos.z = 6.2;
        p.attack_ticker = 100;
    }
    s.player_server_motion(id);
    assert_eq!(s.mobs.list[&cow].health, 2.0, "8 spin damage");
    assert!(!s.eng.spins.contains_key(&id), "the hit ends the spin");
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::SpinAttack { id: i, on: false } if i == id)));

    // Out of the water riptide does nothing; a spin that touches nothing ends after 20 ticks.
    s.players.get_mut(&id).unwrap().snap.pos.z = 3.5;
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    assert!(!s.eng.spins.contains_key(&id), "dry: no spin");
    s.players.get_mut(&id).unwrap().snap.pos.z = 0.5;
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    s.players.get_mut(&id).unwrap().snap.pos.y = -50.0;
    (0..19).for_each(|_| s.player_server_motion(id));
    assert!(s.eng.spins.contains_key(&id));
    s.player_server_motion(id);
    assert!(!s.eng.spins.contains_key(&id), "20 ticks");

    // What lies on the way is hit, before the client says where it got to.
    let p = s.players.get_mut(&id).unwrap();
    p.snap.pos.y = -60.0;
    p.melee.server_vel = [0.0; 3];
    p.attack_ticker = 100;
    let near = s.summon("cow", [0.5, -60.0, 1.8]).unwrap();
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    s.player_server_motion(id);
    assert_eq!(s.mobs.list[&near].health, 2.0, "a block ahead");
    assert!(s.players[&id].melee.server_vel[2] < 0.0, "thrown back a little");
}

/// `AbstractWindCharge.canHitEntity`: wind charges fly through each other and end crystals.
#[test]
fn wind_charges_leave_each_other_and_end_crystals_alone() {
    let mut s = sim("proj_wind_through");
    let (_id, _rx) = join(&mut s, [12.5, -60.0, 12.5]);
    let crystal = s.summon("end_crystal", [0.5, -60.0, 4.5]).unwrap();
    let charge = |s: &mut Sim, z: f64, vz: f64| {
        let mut m = pj::new(ty::WIND_CHARGE, [0.5, -59.5, z]);
        m.vel = [0.0, 0.0, vz];
        s.add_mob(m)
    };
    let a = charge(&mut s, 1.5, 0.5);
    let b = charge(&mut s, 6.5, -0.5);
    fly(&mut s, 8);
    assert!(s.mobs.list.contains_key(&crystal));
    assert!(s.mobs.list[&a].pos[2] > 5.0 && s.mobs.list[&b].pos[2] < 3.0);
}

/// `isPartOfSameEntityGraph`: a jockey's arrow does not hit what the jockey sits on.
#[test]
fn a_jockeys_arrow_spares_its_mount() {
    let mut s = sim("proj_jockey");
    let (_id, _rx) = join(&mut s, [12.5, -60.0, 12.5]);
    let spider = s.summon("spider", [0.5, -60.0, 0.5]).unwrap();
    let archer = s.summon("skeleton", [0.5, -60.0, 0.5]).unwrap();
    assert!(s.start_riding(archer, spider, true));
    let health = s.mobs.list[&spider].health;
    let mut m = pj::new(ty::ARROW, [0.5, -58.5, 0.5]);
    m.vel = [0.0, -1.0, 0.0];
    let uuid = s.mobs.list[&archer].uuid;
    pj::set_owner(&mut m, Some((archer, uuid, false)));
    let a = s.add_mob(m);
    fly(&mut s, 4);
    assert_eq!(s.mobs.list[&spider].health, health);
    assert!(pj::proj(&s.mobs.list[&a]).unwrap().in_ground, "it went through to the ground");
}

/// A block that comes to an arrow in the air holds it, and it shakes as after a hit.
#[test]
fn an_arrow_in_a_new_block_shakes() {
    let mut s = sim("proj_block_comes");
    let (_id, _rx) = join(&mut s, [12.5, -60.0, 12.5]);
    let mut m = pj::new(ty::ARROW, [2.5, -55.5, 2.5]);
    m.no_gravity = true;
    let a = s.add_mob(m);
    fly(&mut s, 2);
    s.set_block(2, -56, 2, registry().block("stone").unwrap().default, false);
    fly(&mut s, 1);
    let p = pj::proj(&s.mobs.list[&a]).unwrap();
    assert_eq!((p.in_ground, p.shake), (true, pj::SHAKE_TIME - 1));
}

/// A thrown trident's sound goes along with it, so it waits until the trident has been shown.
#[test]
fn the_sound_of_a_throw_follows_the_trident() {
    let mut s = sim("proj_trident_sound");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("trident", 1));
    s.use_item(id, 0);
    s.tick += 10;
    while rx.try_recv().is_ok() {}
    s.stop_using(id);
    let tr = flying(&s, ty::TRIDENT)[0].0;
    s.track_mobs();
    let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    let shown = told.iter().position(|e| matches!(&**e, Event::MobsShown(all) if all.iter().any(|m| m.id == tr))).expect("shown");
    let heard = told.iter().position(|e| matches!(&**e, Event::SoundFrom { id, java: "item.trident.throw", .. } if *id == tr)).expect("heard");
    assert!(shown < heard, "{shown} {heard}");
}

/// Nobody threw it (a dispenser did, or a command made the cloud): the death message names the thing.
#[test]
fn harm_that_nobody_threw_names_the_bottle_or_the_cloud() {
    let mut s = sim("proj_harm_named");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for (what, data) in [("splash_potion", "{Item:{id:splash_potion,components:{potion_contents:harming}}}"), ("area_effect_cloud", "{Radius:3f,Duration:100,potion_contents:harming}")] {
        let p = s.players.get_mut(&id).unwrap();
        (p.dead, p.health, p.invulnerable) = (false, 1.0, 0);
        while rx.try_recv().is_ok() {}
        s.console_command(&format!("summon {what} 0.5 -59 0.5 {data}"), false);
        fly(&mut s, 30);
        let died = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::YouDied { message, .. } = &*e { Some(format!("{message:?}")) } else { None }).expect("died");
        assert!(died.contains("\"death.attack.indirectMagic\"") && died.contains(&format!("entity.minecraft.{what}")), "{died}");
    }
}
