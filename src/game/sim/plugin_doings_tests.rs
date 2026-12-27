//! The events of `plugin_doings.rs` as the example plugin `herald` tells of them, and what it
//! forbids.

use super::plugin_news_tests::{console, heralded, told};
use super::*;
use crate::game::effect::{self, Effect};

fn wear(s: &mut Sim, id: i32, slot: usize, item: &str) {
    let stack = if item.is_empty() { ItemStack::EMPTY } else { ItemStack::new(items::item_id(item).unwrap(), 1) };
    s.players.get_mut(&id).unwrap().inv.set(slot, stack);
}

/// Put a player in the air, or back on the ground.
fn stand(s: &mut Sim, id: i32, y: f64, on_ground: bool) {
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.y, p.snap.pos.on_ground, p.melee.grounded) = (y, on_ground, on_ground);
}

#[test]
fn plugins_hear_how_players_move() {
    let Some((mut s, id, mut rx)) = heralded("doings-move") else { return };
    let at = s.players[&id].snap.pos;
    s.movement_stats(id, at, Pos { y: at.y + 0.42, on_ground: false, ..at }, true);
    s.handle(ToGame::Sprint { id, on: true });
    s.handle(ToGame::Sprint { id, on: true });
    s.handle(ToGame::Sprint { id, on: false });
    assert_eq!(told(&mut s, &mut rx), ["p1000 jumps", "p1000 starts running", "p1000 stops running"]);

    // Flying: only who may, and only if the plugin lets them.
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.handle(ToGame::Flying { id, on: true });
    assert!(told(&mut s, &mut rx).is_empty() && !s.players[&id].flying);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.handle(ToGame::Flying { id, on: true });
    s.handle(ToGame::Flying { id, on: true });
    s.handle(ToGame::Flying { id, on: false });
    assert_eq!(told(&mut s, &mut rx), ["p1000 takes off", "p1000 stops flying"]);
    console(&mut s, "herald forbid flying");
    while rx.try_recv().is_ok() {}
    s.handle(ToGame::Flying { id, on: true });
    assert!(!s.players[&id].flying);
    let seen: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(seen.iter().any(|e| matches!(&**e, Event::Flight(f) if !f.flying)), "their client is told");

    // Gliding.
    wear(&mut s, id, inventory::CHEST, "elytra");
    stand(&mut s, id, -40.0, false);
    s.plugin_tick();
    while rx.try_recv().is_ok() {}
    s.player_glide(id, true);
    assert!(s.players[&id].fall_flying);
    stand(&mut s, id, -60.0, true);
    s.player_fall_flying(id);
    assert_eq!(told(&mut s, &mut rx), ["p1000 glides", "p1000 stops gliding"]);
    console(&mut s, "herald forbid gliding");
    stand(&mut s, id, -40.0, false);
    s.player_glide(id, true);
    assert!(!s.players[&id].fall_flying);
    assert_eq!(told(&mut s, &mut rx), ["p1000 glides, but that is forbidden"]);
}

#[test]
fn plugins_hear_what_players_wear_and_wear_out() {
    let Some((mut s, id, mut rx)) = heralded("doings-wear") else { return };
    wear(&mut s, id, inventory::HEAD, "iron_helmet");
    wear(&mut s, id, inventory::OFFHAND, "torch");
    let held = s.players[&id].inv.selected;
    wear(&mut s, id, held, "stone");
    s.run_tick();
    assert_eq!(told(&mut s, &mut rx), ["p1000 has torch in the off hand, not nothing", "p1000 has iron helmet on the head, not nothing"]);
    // A knock in it, and fewer torches: the same things as before.
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 0;
    damage_item(p, inventory::HEAD, 1);
    p.inv.set(inventory::OFFHAND, ItemStack::new(items::item_id("torch").unwrap(), 5));
    s.run_tick();
    assert!(told(&mut s, &mut rx).is_empty());
    wear(&mut s, id, inventory::HEAD, "golden_helmet");
    s.run_tick();
    assert_eq!(told(&mut s, &mut rx), ["p1000 has golden helmet on the head, not iron helmet"]);
    let p = s.players.get_mut(&id).unwrap();
    damage_item(p, inventory::HEAD, 1000);
    s.run_tick();
    assert_eq!(told(&mut s, &mut rx), ["the golden helmet of p1000 breaks", "p1000 has nothing on the head, not golden helmet"]);
}

#[test]
fn plugins_hear_of_effects_and_health() {
    let Some((mut s, id, mut rx)) = heralded("doings-effects") else { return };
    s.players.get_mut(&id).unwrap().gamemode = 0;
    let has = |s: &Sim, which: u8| s.players[&id].effects.iter().any(|e| e.id == which);
    s.add_effect(id, Effect::new(effect::SPEED, 3, 1));
    // Longer, but not stronger: no news.
    s.add_effect(id, Effect::new(effect::SPEED, 5, 0));
    s.add_effect(id, Effect::new(effect::SPEED, 5, 2));
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets speed 2", "p1000 gets speed 3"]);
    s.remove_effect(id, effect::SPEED);
    s.add_effect(id, Effect::new(effect::SPEED, 1, 0));
    for _ in 0..3 {
        s.tick_effects(id);
    }
    // (What is asked is heard before what is only told at the end of the tick.)
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets speed 1", "p1000 has no speed any more", "p1000 has no speed any more"]);
    console(&mut s, "herald forbid effects");
    assert!(!s.add_effect(id, Effect::new(effect::POISON, 100, 0)) && !has(&s, effect::POISON));
    s.s.natural_regeneration = true;
    console(&mut s, "herald allow effects");
    told(&mut s, &mut rx);

    // Healing, by a potion and by a full stomach.
    let health = |s: &mut Sim, to: f32| s.players.get_mut(&id).unwrap().health = to;
    health(&mut s, 20.0);
    s.apply_now_or_add(id, Effect::new(effect::INSTANT_HEALTH, 1, 0));
    assert!(told(&mut s, &mut rx).is_empty(), "nothing to heal");
    health(&mut s, 10.0);
    s.apply_now_or_add(id, Effect::new(effect::INSTANT_HEALTH, 1, 0));
    assert_eq!((told(&mut s, &mut rx), s.players[&id].health), (vec!["p1000 gets 4 back (healing)".to_string()], 14.0));
    s.players.get_mut(&id).unwrap().effects.push(Effect::new(effect::REGENERATION, 100, 0));
    for _ in 0..100 {
        s.tick_effects(id);
    }
    assert_eq!(s.players[&id].health, 16.0);
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets 1 back (regeneration)", "p1000 gets 1 back (regeneration)", "p1000 has no regeneration any more"]);
    let eat = |s: &mut Sim, rx: &mut _| {
        let p = s.players.get_mut(&id).unwrap();
        (p.health, p.food, p.saturation, p.exhaustion, p.food_timer) = (10.0, 20, 6.0, 0.0, 9);
        s.player_food_tick(id);
        (told(s, rx).len(), s.players[&id].health, s.players[&id].exhaustion)
    };
    assert_eq!(eat(&mut s, &mut rx), (1, 11.0, 6.0));
    console(&mut s, "herald forbid healing");
    assert_eq!(eat(&mut s, &mut rx), (1, 10.0, 0.0), "no health, and it does not tire");
}

#[test]
fn plugins_hear_of_orbs_and_shots() {
    let Some((mut s, id, mut rx)) = heralded("doings-orbs") else { return };
    let orb = |s: &mut Sim| {
        s.players.get_mut(&id).unwrap().xp_delay = 0;
        let at = s.players[&id].snap.pos;
        s.spawn_entity([at.x, at.y, at.z], [0.0; 3], Body::Xp { value: 5, count: 1 });
        s.pickups(None);
    };
    orb(&mut s);
    assert_eq!((told(&mut s, &mut rx), s.players[&id].xp_total), (vec!["p1000 learns 5".to_string()], 5));
    console(&mut s, "herald forbid experience");
    orb(&mut s);
    assert_eq!((told(&mut s, &mut rx).len(), s.players[&id].xp_total, s.entities.len()), (1, 5, 0));

    let shots = |s: &Sim| s.mobs.list.values().filter(|m| !m.removed).count();
    let throw = |s: &mut Sim| {
        let slot = s.players[&id].inv.selected;
        wear(s, id, slot, "snowball");
        s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    };
    throw(&mut s);
    assert_eq!((told(&mut s, &mut rx), shots(&s)), (vec!["p1000 shoots a snowball".to_string()], 1));
    console(&mut s, "herald forbid shooting");
    throw(&mut s);
    assert_eq!((told(&mut s, &mut rx), shots(&s)), (vec!["p1000 shoots a snowball, but that is forbidden".to_string()], 1));
}

/// A plugin lets shots fly on through whoever is in their way, and keeps blocks from minding
/// them.
#[test]
fn plugins_say_what_shots_hit() {
    use super::growing_tests::summon;
    use super::projectile_block_tests::launch;
    use crate::game::mob::types_gen::id as ty;
    let Some((mut s, _, mut rx)) = heralded("doings-hits") else { return };
    s.command_setblock([20, -60, 8], "target");
    let pigs = [summon(&mut s, "pig", [20.5, -60.0, 3.5], ""), summon(&mut s, "pig", [20.5, -60.0, 5.5], "")];
    let health = |s: &Sim| pigs.map(|p| s.mobs.list[&p].health);
    let mut shoot = |s: &mut Sim, kind: u16| {
        let shot = launch(s, kind, [20.5, -59.5, 0.5], [0.0, 0.0, 1.0], 4.0);
        for _ in 0..6 {
            s.tick += 1;
            s.tick_projectiles();
        }
        (told(s, &mut rx), s.mobs.list.get(&shot).is_some_and(|m| !m.removed), s.prop([20, -60, 8], "power"))
    };
    // The herald does not listen to that as long as nobody forbids it.
    let hears = |s: &Sim| s.plugins.wants(crate::plugin::Ev::ProjectileHit);
    assert!(!hears(&s));
    console(&mut s, "herald forbid hitting");
    assert!(hears(&s));
    let passes = |what: &str| ["a pig", "a pig", "the block at 20 -60 8"].map(|hit| format!("{what} hits {hit}, but that is forbidden")).to_vec();
    // An arrow sticks in the block, a snowball breaks at it.
    assert_eq!(shoot(&mut s, ty::ARROW), (passes("an arrow"), true, "0"));
    assert_eq!(shoot(&mut s, ty::SNOWBALL), (passes("a snowball"), false, "0"));
    assert_eq!(health(&s), [10.0; 2]);
    console(&mut s, "herald allow hitting");
    assert!(!hears(&s) && s.plugins.wants(crate::plugin::Ev::Heal));
    assert_eq!(shoot(&mut s, ty::ARROW), (vec![], false, "0"));
    assert!(health(&s)[0] < 10.0 && health(&s)[1] == 10.0, "{:?}", health(&s));
    for p in pigs {
        s.mobs.list.get_mut(&p).unwrap().removed = true;
    }
    assert_eq!(shoot(&mut s, ty::ARROW), (vec![], true, "15"));
}
