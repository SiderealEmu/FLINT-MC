//! Where game events come from: what players, mobs and blocks do is heard by a sculk sensor
//! on the flat test world (grass top at y = -61), which shows the event's frequency.

use super::environment_tests::join;
use super::explosion::Interaction;
use super::gameevent::GameCtx;
use super::redstone_tests::{TestSim, sim, stack};
use super::update::*;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

const SENSOR: P = [0, -60, 0];

fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_level();
        s.refresh_tickers();
        s.tick_listeners();
        s.flush();
    }
}

/// A sensor at the origin and a player five blocks east of it.
fn world(name: &str) -> (TestSim, i32) {
    let mut s = sim(name);
    let (id, _rx) = join(&mut s, [5.5, -60.0, 0.5]);
    s.command_setblock(SENSOR, "sculk_sensor");
    step(&mut s, 1);
    assert!(s.eng.listeners.blocks.contains_key(&SENSOR));
    (s, id)
}

/// The frequency the sensor picked up within `ticks` ticks (0: it heard nothing), after
/// which it is left to calm down again.
fn heard(s: &mut Sim, ticks: u32) -> i32 {
    let mut f = 0;
    for _ in 0..ticks {
        step(s, 1);
        if s.prop(SENSOR, "sculk_sensor_phase") == "active" {
            f = s.eng.listeners.blocks[&SENSOR].last_frequency;
            break;
        }
    }
    step(s, 45);
    assert_eq!(s.prop(SENSOR, "sculk_sensor_phase"), "inactive");
    f
}

fn walk(s: &mut Sim, id: i32, from: [f64; 3], to: [f64; 3], steps: u32, on_ground: bool) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let at = [0, 1, 2].map(|a| from[a] + (to[a] - from[a]) * t);
        s.moved(id, Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground });
    }
}

#[test]
fn walking_is_heard_but_not_sneaking_or_flying() {
    let (mut s, id) = world("ge_walk");
    // Two blocks of walking: steps come every 1 / 0.6 blocks.
    walk(&mut s, id, [5.5, -60.0, 0.5], [3.5, -60.0, 0.5], 10, true);
    assert_eq!(heard(&mut s, 8), GameEvent::Step.frequency() as i32);
    assert!(s.players[&id].emit.move_dist > 1.0);
    // Sneaking along the ground makes no sound at all.
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    walk(&mut s, id, [3.5, -60.0, 0.5], [6.5, -60.0, 0.5], 15, true);
    assert_eq!(heard(&mut s, 8), 0);
    s.players.get_mut(&id).unwrap().env.sneaking = false;
    // Steps on wool are muffled (the carpet's state rides along with the event).
    for x in 2..8 {
        s.command_setblock([x, -61, 0], "white_wool");
    }
    walk(&mut s, id, [6.5, -60.0, 0.5], [3.5, -60.0, 0.5], 15, true);
    assert_eq!(heard(&mut s, 8), 0);
    // A flying creative player neither.
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 1;
    p.flying = true;
    walk(&mut s, id, [3.5, -58.0, 0.5], [6.5, -58.0, 0.5], 15, false);
    assert_eq!(heard(&mut s, 8), 0);
}

#[test]
fn landing_and_splashing_are_heard() {
    let (mut s, id) = world("ge_land");
    // A jump: up half a block, back down onto the grass.
    walk(&mut s, id, [5.5, -60.0, 0.5], [5.5, -59.0, 0.5], 4, false);
    walk(&mut s, id, [5.5, -59.0, 0.5], [5.5, -60.0, 0.5], 4, false);
    s.moved(id, Pos { x: 5.5, y: -60.0, z: 0.5, yaw: 1.0, pitch: 0.0, on_ground: true });
    assert_eq!(heard(&mut s, 8), GameEvent::HitGround.frequency() as i32);
    assert_eq!(s.players[&id].fall_distance, 0.0);
    // Dropping into water is a splash, and no landing after it.
    s.command_setblock([4, -61, 0], "water");
    walk(&mut s, id, [4.5, -59.0, 0.5], [4.5, -60.9, 0.5], 4, false);
    s.players.get_mut(&id).unwrap().age = 100;
    s.player_environment(id);
    assert_eq!(heard(&mut s, 8), GameEvent::Splash.frequency() as i32);
    assert!(s.players[&id].env.in_water);
}

#[test]
fn breaking_and_placing_blocks_is_heard() {
    let (mut s, id) = world("ge_blocks");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.command_setblock([3, -60, 0], "stone");
    s.destroy_block(id, 3, -60, 0);
    assert_eq!(s.bs([3, -60, 0]), 0);
    assert_eq!(heard(&mut s, 8), GameEvent::BlockDestroy.frequency() as i32);
    // Placing one: a click on top of the grass.
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("stone", 1));
    s.use_item_on(id, 0, 3, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(registry().block_of(s.bs([3, -60, 0])).name, "stone");
    assert_eq!(heard(&mut s, 8), GameEvent::BlockPlace.frequency() as i32);
    // Wool is quiet both ways (`dampens_vibrations`).
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("white_wool", 1));
    s.use_item_on(id, 0, 3, -60, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(registry().block_of(s.bs([3, -59, 0])).name, "white_wool");
    assert_eq!(heard(&mut s, 8), 0);
    // A block broken by the world (`destroyBlock`).
    s.destroy_block_world([3, -60, 0], false, 512);
    assert_eq!(heard(&mut s, 8), GameEvent::BlockDestroy.frequency() as i32);
}

#[test]
fn levers_doors_chests_and_note_blocks_are_heard() {
    let (mut s, id) = world("ge_redstone");
    let p = [3, -60, 0];
    // A shelf that a command gives something else than it has.
    for (command, freq) in [
        ("setblock 3 -60 0 oak_shelf{Items:[{Slot:1b,id:stick,count:3}]}", GameEvent::BlockActivate.frequency()),
        ("setblock 3 -60 0 oak_shelf", 0),
        ("data merge block 3 -60 0 {align_items_to_bottom:1b}", GameEvent::BlockActivate.frequency()),
    ] {
        s.console_command(command, false);
        assert_eq!(heard(&mut s, 8), freq as i32, "{command}");
    }
    s.command_setblock(p, "lever[face=floor]");
    let st = s.bs(p);
    s.lever_pull(st, p);
    assert_eq!(heard(&mut s, 8), GameEvent::BlockActivate.frequency() as i32);
    let st = s.bs(p);
    s.lever_pull(st, p);
    assert_eq!(heard(&mut s, 8), GameEvent::BlockDeactivate.frequency() as i32);
    // A trapdoor clicked open and shut, and one that redstone opens.
    s.command_setblock(p, "oak_trapdoor");
    s.use_item_on(id, 0, p[0], p[1], p[2], 1, [0.5, 0.2, 0.5], false);
    assert_eq!(s.prop(p, "open"), "true");
    assert_eq!(heard(&mut s, 8), GameEvent::BlockOpen.frequency() as i32);
    s.use_item_on(id, 0, p[0], p[1], p[2], 1, [0.5, 0.2, 0.5], false);
    assert_eq!(heard(&mut s, 8), GameEvent::BlockClose.frequency() as i32);
    s.command_setblock([3, -60, 1], "redstone_block");
    assert_eq!(s.prop(p, "open"), "true");
    assert_eq!(heard(&mut s, 8), GameEvent::BlockOpen.frequency() as i32);
    s.command_setblock([3, -60, 1], "air");
    assert_eq!(heard(&mut s, 8), GameEvent::BlockClose.frequency() as i32);
    s.command_setblock(p, "note_block");
    let st = s.bs(p);
    s.note_attack(st, p);
    assert_eq!(heard(&mut s, 8), GameEvent::NoteBlockPlay.frequency() as i32);
    s.command_setblock(p, "chest");
    s.lid(p, 1, Some(id));
    assert_eq!(heard(&mut s, 8), GameEvent::ContainerOpen.frequency() as i32);
    // A second viewer is not heard; the last one leaving is.
    s.lid(p, 1, Some(id));
    s.lid(p, -1, Some(id));
    assert_eq!(heard(&mut s, 8), 0);
    s.lid(p, -1, Some(id));
    assert_eq!(heard(&mut s, 8), GameEvent::ContainerClose.frequency() as i32);
}

#[test]
fn explosions_tnt_and_damage_are_heard() {
    let (mut s, id) = world("ge_boom");
    s.explode([4.5, -59.5, 0.5], 0.5, false, Interaction::None, None, None);
    assert_eq!(heard(&mut s, 8), GameEvent::Explode.frequency() as i32);
    assert!(s.prime_tnt([3, -60, 0], Some(id)));
    assert_eq!(heard(&mut s, 8), GameEvent::PrimeFuse.frequency() as i32);
    // Hurting the player.
    s.entities.clear();
    assert!(s.hurt(id, 1.0, DamageKind::Generic, None, 0.0));
    assert_eq!(heard(&mut s, 8), GameEvent::EntityDamage.frequency() as i32);
}

#[test]
fn using_items_armour_and_gliding_are_heard() {
    let (mut s, id) = world("ge_items");
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 3), 0, "nothing changed");
    // Putting a helmet on, then taking it off.
    s.players.get_mut(&id).unwrap().inv.set(inventory::HEAD, stack("iron_helmet", 1));
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 8), GameEvent::Equip.frequency() as i32);
    s.players.get_mut(&id).unwrap().inv.set(inventory::HEAD, ItemStack::EMPTY);
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 8), GameEvent::Unequip.frequency() as i32);
    // An item in use that is let go.
    let bow = stack("bow", 1).id;
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("bow", 1));
    s.players.get_mut(&id).unwrap().using = Some(Using { hand: 0, start: 0, item: bow });
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 8), 0, "starting to use an item is no vibration");
    s.players.get_mut(&id).unwrap().using = None;
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 8), GameEvent::ItemInteractFinish.frequency() as i32);
    // One that a command replaces, and one that is used up.
    for (replaced, freq) in [(true, GameEvent::ItemInteractFinish.frequency() as i32), (false, 0)] {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.set(sel, stack("bow", 1));
        p.using = Some(Using { hand: 0, start: 1, item: bow });
        s.player_event_tick(id);
        if replaced {
            assert!(s.set_entity_slot(id, sel as i32, stack("stick", 1)));
        } else {
            s.players.get_mut(&id).unwrap().inv.set(sel, ItemStack::EMPTY);
        }
        s.players.get_mut(&id).unwrap().using = None;
        s.player_event_tick(id);
        assert_eq!(heard(&mut s, 8), freq, "{replaced}");
    }
    // Eating.
    let sel = s.players[&id].inv.selected;
    let apple = stack("apple", 1);
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(sel, apple.clone());
    p.using = Some(Using { hand: 0, start: 0, item: apple.id });
    s.finish_using(id, false);
    assert_eq!(heard(&mut s, 8), GameEvent::Eat.frequency() as i32);
    // Ten ticks of gliding.
    let p = s.players.get_mut(&id).unwrap();
    p.emit.using = None;
    p.fall_flying = true;
    p.fall_fly_ticks = 10;
    s.player_event_tick(id);
    assert_eq!(heard(&mut s, 8), GameEvent::ElytraGlide.frequency() as i32);
}

#[test]
fn projectiles_are_heard_when_shot_and_when_they_land() {
    let (mut s, id) = world("ge_arrow");
    s.command_setblock([4, -60, 3], "stone");
    // An arrow of the player's, flying south into the stone.
    let mut a = pj::new(ty::ARROW, [4.5, -59.5, 0.5]);
    a.no_gravity = true;
    pj::shoot(&mut a, [0.0, 0.0, 1.0], 1.0, 0.0);
    let uuid = s.players[&id].snap.uuid;
    let pr = pj::proj_mut(&mut a).unwrap();
    pr.owner = Some(uuid);
    pr.owner_id = id;
    pr.owner_player = true;
    let arrow = s.add_mob(a);
    s.tick += 1;
    s.tick_projectiles();
    assert_eq!(heard(&mut s, 8), GameEvent::ProjectileShoot.frequency() as i32);
    for _ in 0..4 {
        s.tick += 1;
        s.tick_projectiles();
    }
    assert!(pj::proj(&s.mobs.list[&arrow]).unwrap().in_ground);
    // The vibration remembers the arrow and who shot it.
    step(&mut s, 1);
    let v = s.eng.listeners.blocks[&SENSOR].data.current.clone().expect("a vibration on its way");
    assert_eq!(v.event, GameEvent::ProjectileLand);
    assert_eq!(v.projectile_owner.map(|o| o.uuid), Some(uuid));
    assert_eq!(heard(&mut s, 8), GameEvent::ProjectileLand.frequency() as i32);
}

#[test]
fn mobs_are_heard_when_hurt() {
    let (mut s, _id) = world("ge_mob");
    let cow = s.summon("cow", [3.5, -60.0, 0.5]).unwrap();
    step(&mut s, 30);
    let _ = heard(&mut s, 1);
    s.hurt_mob(cow, 1.0, DamageKind::Generic, None);
    assert_eq!(heard(&mut s, 8), GameEvent::EntityDamage.frequency() as i32);
    // No listeners, no work: events go nowhere once the sensor is gone.
    s.command_setblock(SENSOR, "air");
    step(&mut s, 1);
    assert!(s.eng.listeners.is_empty());
    s.game_event(GameEvent::Explode, [1.5, -60.0, 0.5], GameCtx::NONE);
}

/// The game events that `what` brings about, in order.
fn told(s: &mut TestSim, what: impl FnOnce(&mut TestSim)) -> Vec<&'static str> {
    s.eng.listeners.told = Some(Vec::new());
    what(s);
    s.eng.listeners.told.take().unwrap()
}

/// `ItemStack.causeUseVibration` and `onEquipItem`: what is used up, worn out or taken by a
/// command makes no sound as it goes.
#[test]
fn only_what_is_left_is_heard() {
    let (mut s, id) = world("ge_left");
    let sel = s.players[&id].inv.selected;
    let give = |s: &mut TestSim, slot: usize, stack: ItemStack| s.players.get_mut(&id).unwrap().inv.set(slot, stack);
    s.player_event_tick(id);
    // The last apple eaten is silent at its end, one of two is not.
    for (n, end) in [(1, vec!["eat"]), (2, vec!["eat", "item_interact_finish"])] {
        let apple = stack("apple", n);
        give(&mut s, sel, apple.clone());
        let start = s.tick;
        s.players.get_mut(&id).unwrap().using = Some(Using { hand: 0, start, item: apple.id });
        assert_eq!(told(&mut s, |s| s.player_event_tick(id)), ["item_interact_start"]);
        let out = told(&mut s, |s| {
            s.finish_using(id, false);
            s.player_event_tick(id);
        });
        assert_eq!(out, end, "{n} apples");
        assert_eq!(s.players[&id].inv.slots[sel].count, n - 1);
    }
    // Spears are never heard.
    let spear = stack("iron_spear", 1);
    assert!(!spear.vibrates() && stack("bow", 1).vibrates() && !ItemStack::EMPTY.vibrates());
    give(&mut s, sel, spear.clone());
    s.players.get_mut(&id).unwrap().using = Some(Using { hand: 0, start: 1, item: spear.id });
    let out = told(&mut s, |s| {
        s.player_event_tick(id);
        s.players.get_mut(&id).unwrap().using = None;
        s.player_event_tick(id);
    });
    assert!(out.is_empty(), "{out:?}");
    // A rod is thrown and reeled in.
    give(&mut s, sel, stack("fishing_rod", 1));
    let out = told(&mut s, |s| {
        s.use_fishing_rod(id, 0);
        s.use_fishing_rod(id, 0);
    });
    assert_eq!(out, ["item_interact_start", "item_interact_finish"]);

    // Armour: put on, taken off, something that is no armour, then gone by wear and by /clear.
    let mut wear = |stack: ItemStack| {
        give(&mut s, inventory::HEAD, stack);
        told(&mut s, |s| s.player_event_tick(id))
    };
    assert_eq!(wear(stack("iron_helmet", 1)), ["equip"]);
    assert_eq!(wear(ItemStack::EMPTY), ["unequip"]);
    assert_eq!(wear(stack("stone", 1)), ["unequip"]);
    let mut old = stack("iron_helmet", 1);
    old.set_damage(old.max_damage() - 1);
    assert_eq!(wear(old), ["equip"]);
    let out = told(&mut s, |s| {
        damage_item(s.players.get_mut(&id).unwrap(), inventory::HEAD, 5);
        s.player_event_tick(id);
    });
    assert!(s.players[&id].inv.slots[inventory::HEAD].is_empty() && out.is_empty(), "{out:?}");
    give(&mut s, inventory::HEAD, stack("iron_helmet", 1));
    s.player_event_tick(id);
    let out = told(&mut s, |s| {
        s.console_command("clear @a", false);
        s.player_event_tick(id);
    });
    assert!(s.players[&id].inv.slots[inventory::HEAD].is_empty() && out.is_empty(), "{out:?}");
}

/// `Entity.kill` is heard of things that never lived.
#[test]
fn killed_things_are_heard() {
    let (mut s, _) = world("ge_kill");
    s.console_command("summon item 3.5 -60 0.5 {Item:{id:stone,count:1}}", false);
    assert_eq!(s.entities.len(), 1);
    s.summon("minecart", [3.5, -60.0, 2.5]).unwrap();
    let out = told(&mut s, |s| {
        assert_eq!(s.console_command("kill @e[type=item]", false), ["Killed Stone"]);
        assert_eq!(s.console_command("kill @e[type=minecart]", false), ["Killed Minecart"]);
    });
    assert_eq!(out, ["entity_die", "entity_die"]);
}
