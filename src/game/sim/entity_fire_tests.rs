//! Dropped items and orbs in fire, lava and cactus (sim/entity_fire.rs) on the flat test
//! world (grass top at y = -61, so things rest at y = -60).

use super::redstone_tests::{sim, stack};
use super::update::*;
use super::*;

fn put(s: &mut Sim, p: P, name: &str) {
    let state = registry().block(name).unwrap().default;
    s.set_block_flags(p, state, fl::CLIENTS);
}

fn drop_item(s: &mut Sim, pos: [f64; 3], name: &str) -> i32 {
    s.spawn_entity(pos, [0.0; 3], Body::Item { stack: stack(name, 1), pickup_delay: 0 })
}

/// Ticks until the entity is gone (at most `max`), or None if it is still there.
fn ticks_to_go(s: &mut Sim, id: i32, max: u32) -> Option<u32> {
    for t in 1..=max {
        s.tick_entities();
        if !s.entities.contains_key(&id) {
            return Some(t);
        }
    }
    None
}

#[test]
fn an_item_in_fire_burns_in_three_ticks() {
    let mut s = sim("efire_fire");
    put(&mut s, [0, -60, 0], "fire");
    let item = drop_item(&mut s, [0.5, -60.0, 0.5], "oak_planks");
    s.tick_entities();
    let e = &s.entities[&item];
    assert_eq!((e.health, e.fire), (4, 160), "set alight and hurt once on the first tick");
    assert_eq!(ticks_to_go(&mut s, item, 10), Some(2), "gone on the third tick, as on vanilla");
}

/// Vanilla sets the burning flag at the end of `baseTick`: an item set alight on its first
/// tick shows flames from the second, and stops when it is put out.
#[test]
fn a_burning_item_is_shown_in_flames_from_the_next_tick() {
    let mut s = sim("efire_flag");
    let (p, mut rx) = super::environment_tests::join(&mut s, [8.5, -60.0, 8.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let item = drop_item(&mut s, [0.5, -60.0, 0.5], "oak_planks");
    s.entities.get_mut(&item).unwrap().fire = 2;
    let mut flags = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        let mut seen = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::EntityFlags(e) = &*e {
                seen.push((e.id, e.on_fire));
            }
        }
        seen
    };
    flags(&mut rx);
    s.tick_entities();
    assert_eq!(flags(&mut rx), vec![(item, true)], "2 fire ticks left 1: alight");
    s.tick_entities();
    assert_eq!(flags(&mut rx), vec![(item, false)], "none left: out");
    s.tick_entities();
    assert_eq!(flags(&mut rx), vec![], "nothing more while it stays out");
    assert!(s.entities[&item].snapshot(item).on_fire == false);
}

#[test]
fn soul_fire_burns_faster() {
    let mut s = sim("efire_soul");
    put(&mut s, [0, -61, 0], "soul_sand");
    put(&mut s, [0, -60, 0], "soul_fire");
    let item = drop_item(&mut s, [0.5, -60.0, 0.5], "stick");
    // Tick 1: 5 - 2; tick 2: the fire's own point, then 2 more.
    assert_eq!(ticks_to_go(&mut s, item, 10), Some(2));
}

#[test]
fn an_item_in_lava_burns_in_two_ticks() {
    let mut s = sim("efire_lava");
    put(&mut s, [0, -60, 0], "lava");
    let item = drop_item(&mut s, [0.5, -60.0, 0.5], "cobblestone");
    s.tick_entities();
    let e = &s.entities[&item];
    assert_eq!((e.health, e.fire), (1, 300), "lava sets it alight for 15 seconds and takes 4");
    assert_eq!(ticks_to_go(&mut s, item, 10), Some(1), "the fire itself does not hurt while in lava");
}

#[test]
fn netherite_does_not_burn_and_floats_in_lava() {
    let mut s = sim("efire_netherite");
    put(&mut s, [0, -60, 0], "fire");
    for y in -60..=-58 {
        put(&mut s, [3, y, 0], "lava");
    }
    let in_fire = drop_item(&mut s, [0.5, -60.0, 0.5], "netherite_ingot");
    let in_lava = drop_item(&mut s, [3.5, -60.0, 0.5], "netherite_ingot");
    assert_eq!(ticks_to_go(&mut s, in_fire, 60), None);
    assert!(s.entities.contains_key(&in_lava));
    for id in [in_fire, in_lava] {
        let e = &s.entities[&id];
        assert_eq!((e.health, e.fire), (5, 0), "never hurt, never alight");
    }
    assert!(s.entities[&in_lava].pos[1] > -59.5, "rose in the lava ({})", s.entities[&in_lava].pos[1]);
}

#[test]
fn cactus_breaks_an_item_on_top_in_five_ticks() {
    let mut s = sim("efire_cactus");
    put(&mut s, [0, -61, 0], "sand");
    put(&mut s, [0, -60, 0], "cactus");
    let item = drop_item(&mut s, [0.5, -60.0 + 15.0 / 16.0, 0.5], "bread");
    assert_eq!(ticks_to_go(&mut s, item, 20), Some(5));
}

#[test]
fn an_orb_in_fire_burns_too() {
    let mut s = sim("efire_orb");
    put(&mut s, [0, -60, 0], "fire");
    let orb = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
    assert_eq!(ticks_to_go(&mut s, orb, 10), Some(3));
}

#[test]
fn water_puts_out_a_burning_item() {
    let mut s = sim("efire_water");
    put(&mut s, [0, -60, 0], "fire");
    put(&mut s, [1, -60, 0], "water");
    // Thrown out of the fire into the water next to it.
    let item = drop_item(&mut s, [0.5, -60.0, 0.5], "oak_planks");
    s.tick_entities();
    assert_eq!(s.entities[&item].fire, 160);
    let e = s.entities.get_mut(&item).unwrap();
    e.pos = [1.5, -60.0, 0.5];
    e.moves.clear();
    e.on_ground = false;
    s.tick_entities();
    let e = &s.entities[&item];
    assert_eq!(e.fire, 0, "the water put it out");
    assert_eq!(e.health, 3, "after the burning tick's point of damage");
}

#[test]
fn a_burning_bundle_spills() {
    let mut s = sim("efire_bundle");
    put(&mut s, [0, -60, 0], "fire");
    let mut bundle = stack("bundle", 1);
    let mut c = crate::game::menu::bundle::Contents::open(&bundle, None).unwrap();
    c.try_insert(&mut stack("netherite_ingot", 1));
    c.store(&mut bundle);
    let item = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: bundle, pickup_delay: 0 });
    assert_eq!(ticks_to_go(&mut s, item, 10), Some(3));
    let ingot = crate::data::items::item_id("netherite_ingot").unwrap();
    assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.id == ingot)), "what it held is left");
}

/// `Invulnerable` items and orbs are never hurt by fire (they still burn), an item with
/// `invulnerable_time` only once it has run out, and `HasVisualFire` shows flames on one
/// that does not burn; all three are kept in its data (vanilla `Entity.saveWithoutId`).
#[test]
fn invulnerable_items_and_visual_fire() {
    let mut s = sim("efire_invulnerable");
    put(&mut s, [0, -60, 0], "fire");
    put(&mut s, [2, -60, 0], "fire");
    let mut summon = |s: &mut Sim, x: f64, data: &str| {
        let before: Vec<i32> = s.entities.keys().copied().collect();
        s.console_command(&format!("summon item {x} -60 0.5 {{Item:{{id:\"minecraft:oak_planks\",count:1}},{data}}}"), false);
        *s.entities.keys().find(|k| !before.contains(k)).expect("summoned")
    };
    let kept = summon(&mut s, 0.5, "Invulnerable:1b");
    let timed = summon(&mut s, 2.5, "invulnerable_time:20");
    let shown = summon(&mut s, 4.5, "HasVisualFire:1b");
    let nbt = s.ent_nbt(timed).unwrap();
    assert_eq!(nbt.int("invulnerable_time"), Some(20));
    assert_eq!(s.ent_nbt(kept).unwrap().int("Invulnerable"), Some(1));
    assert_eq!(s.ent_nbt(shown).unwrap().int("HasVisualFire"), Some(1));
    assert_eq!(ticks_to_go(&mut s, timed, 19), None, "safe while the time lasts");
    assert_eq!(s.entities[&timed].health, 5);
    assert_eq!(s.ent_nbt(timed).unwrap().int("invulnerable_time"), Some(1));
    assert_eq!(ticks_to_go(&mut s, timed, 10), Some(3), "then gone in three ticks of fire");
    assert_eq!(s.entities[&kept].health, 5);
    assert_eq!(s.entities[&kept].fire, 160, "it burns all the same");
    assert!(s.entities[&kept].snapshot(kept).on_fire);
    assert!(s.entities[&shown].snapshot(shown).on_fire && s.entities[&shown].fire == 0);
}

/// `Cushion.thunderHit`: a cushion lightning breaks drops its item with 20 ticks of
/// `invulnerable_time`, so the same bolt, which strikes again on its later flashes, does not
/// burn it up.
#[test]
fn a_cushion_struck_by_lightning_drops_an_item_that_cannot_burn_at_first() {
    let mut s = sim("efire_cushion_bolt");
    let _p = super::environment_tests::join(&mut s, [8.5, -60.0, 8.5]);
    s.summon("cushion", [0.5, -60.0, 0.5]).unwrap();
    s.strike_lightning([0.5, -60.0, 0.5], None, false);
    let cushion_item = |s: &Sim| s.entities.iter().find(|(_, e)| matches!(&e.body, Body::Item { stack, .. } if stack.info().name.ends_with("cushion"))).map(|(&id, _)| id);
    let mut item = None;
    for _ in 0..12 {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
        item = item.or_else(|| cushion_item(&s));
        s.tick_entities();
    }
    let item = item.expect("the cushion dropped its item");
    let e = s.entities.get(&item).expect("and the bolt did not burn it up");
    assert_eq!(e.health, 5);
    assert!(e.invulnerable_time > 0 && e.invulnerable_time < 20);
}
