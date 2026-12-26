//! Calls plugins make on the game (`plugin::Host` for `Sim`) that read or change the world
//! directly. On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::update::*;
use super::*;
use crate::game::mob::Action;
use crate::game::mob::projectile as pj;
use crate::game::mob::view::Region;
use crate::plugin::{self as pl, Host};

fn at(x: i32, y: i32, z: i32) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }
}

fn item(id: &str, count: u8) -> pl::ItemStack {
    pl::ItemStack { id: id.into(), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
}

/// A redstone block powers the blocks beside it with 15, a lever through a solid block
/// does too (strong power), and nothing powers an empty spot.
#[test]
fn redstone_power_is_what_a_block_there_would_get() {
    let mut s = sim("plugin_power");
    assert_eq!(s.redstone_power(at(0, -60, 0)), 0);
    s.set_block_flags([1, -60, 0], st("redstone_block", &[]), fl::ALL);
    assert_eq!(s.redstone_power(at(0, -60, 0)), 15);
    assert_eq!(s.redstone_power(at(0, -60, 5)), 0);
    s.set_block_flags([1, -60, 0], st("air", &[]), fl::ALL);
    assert_eq!(s.redstone_power(at(0, -60, 0)), 0);
    // Out of the world: nothing.
    assert_eq!(s.redstone_power(at(0, 10_000, 0)), 0);
}

/// Hardness as vanilla digs it: by block id or state, -1 for bedrock, none for nonsense.
#[test]
fn block_hardness_matches_vanilla() {
    let mut s = sim("plugin_hardness");
    assert_eq!(s.block_hardness("minecraft:stone"), Some(1.5));
    assert_eq!(s.block_hardness("obsidian"), Some(50.0));
    assert_eq!(s.block_hardness("minecraft:oak_log[axis=x]"), Some(2.0));
    assert_eq!(s.block_hardness("minecraft:bedrock"), Some(-1.0));
    assert_eq!(s.block_hardness("minecraft:no_such_block"), None);
}

/// A dropped item shows plugins its stack, and `set_item_entity` changes it in place or,
/// at count 0, takes it away; other entities refuse.
#[test]
fn item_entities_show_and_change_their_stack() {
    let mut s = sim("plugin_item_entity");
    let id = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("wheat", 3), pickup_delay: 10 });
    let seen = s.entity(id).unwrap().item.unwrap();
    assert_eq!((seen.id.as_str(), seen.count), ("minecraft:wheat", 3));

    s.set_item_entity(id, &item("minecraft:bread", 2)).unwrap();
    let Body::Item { stack: now, pickup_delay } = &s.entities[&id].body else { panic!() };
    assert_eq!((now.info().name, now.count, *pickup_delay), ("bread", 2, 10));
    assert_eq!(s.entity(id).unwrap().item.unwrap().count, 2);

    assert!(s.set_item_entity(id, &item("minecraft:no_such_item", 1)).is_err());
    s.set_item_entity(id, &item("minecraft:bread", 0)).unwrap();
    assert!(!s.entities.contains_key(&id));
    assert!(s.set_item_entity(id, &item("minecraft:bread", 1)).is_err());

    let orb = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
    assert!(s.entity(orb).unwrap().item.is_none());
    assert!(s.set_item_entity(orb, &item("minecraft:bread", 1)).is_err());
}

/// Plugins can ask why a mob is there, by vanilla's names; other entities have no reason.
#[test]
fn a_mob_knows_why_it_spawned() {
    let mut s = sim("plugin_spawn_reason");
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let zombie = Host::spawn_entity(&mut *s, "minecraft:zombie", at, None).unwrap();
    assert_eq!(s.spawn_reason(zombie), Some("command"));
    s.mobs.list.get_mut(&zombie).unwrap().spawn_reason = crate::game::mob::SpawnReason::Spawner;
    assert_eq!(s.spawn_reason(zombie), Some("spawner"));
    let orb = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
    assert_eq!((s.spawn_reason(orb), s.spawn_reason(-5)), (None, None));
}

/// The credit for a death: who hit last, for a few seconds and only while they are there.
#[test]
fn a_death_has_a_killer() {
    let mut s = sim("plugin_killer");
    let (one, _a) = join(&mut s, [0.5, -60.0, 0.5]);
    let (two, _b) = join(&mut s, [2.5, -60.0, 0.5]);
    let place = pl::Location { dimension: pl::Dimension::Overworld, x: 1.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let pig = Host::spawn_entity(&mut *s, "minecraft:pig", place, None).unwrap();
    assert_eq!((s.killer(one), s.killer(pig), s.killer(-5)), (None, None, None));
    let p = s.players.get_mut(&one).unwrap();
    (p.gamemode, p.attack_ticker) = (0, 100);
    s.attack_mob(one, pig);
    s.tick_mobs();
    assert_eq!(s.killer(pig), Some(one));
    // Between players, through the front door of the game.
    let p = s.players.get_mut(&two).unwrap();
    (p.gamemode, p.spawn_protection) = (0, 0);
    s.console_command(&format!("damage p{two} 1 minecraft:player_attack by p{one}"), false);
    assert_eq!((s.killer(two), s.killer(one)), (Some(one), None));
}

/// The reason is saved with the mob where plugins run, and stays the first one.
#[test]
fn why_a_mob_spawned_is_kept_with_it() {
    use crate::game::mob::{SpawnReason, save};
    let mut s = sim("plugin_spawn_reason_kept");
    let place = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let zombie = Host::spawn_entity(&mut *s, "minecraft:zombie", place, None).unwrap();
    s.mobs.list.get_mut(&zombie).unwrap().spawn_reason = SpawnReason::Spawner;
    // (No plugins run in this test: the saved form is vanilla's.)
    assert_eq!(s.mob_nbt(zombie).unwrap().str("flint:spawn_reason"), None);
    let saved = save::save_known(&s.mobs.list[&zombie], true);
    assert_eq!(saved.str("flint:spawn_reason"), Some("spawner"));
    s.mobs.list.get_mut(&zombie).unwrap().removed = true;
    let mut back = save::load(&saved, 9000).unwrap();
    back.uuid = uuid::Uuid::from_u128(77);
    assert_eq!((back.spawn_reason, back.first_reason()), (SpawnReason::Load, SpawnReason::Spawner));
    // Put away once more, it is still the first one that counts.
    assert_eq!(save::save_known(&back, true).str("flint:spawn_reason"), Some("spawner"));
    let id = s.add_mob(back);
    assert_eq!(s.spawn_reason(id), Some("spawner"));
    // One nobody kept a reason of says so, and leaves nothing behind.
    let mut plain = saved.clone();
    plain.remove("flint:spawn_reason");
    let plain = save::load(&plain, 9001).unwrap();
    assert_eq!(plain.first_reason().name(), "load");
    assert_eq!(save::save_known(&plain, true).str("flint:spawn_reason"), None);
    // Every reason is found by its name again.
    assert!(SpawnReason::ALL.into_iter().all(|r| SpawnReason::named(r.name()) == Some(r)));
}

/// A plugin has a player break blocks: at the end of the tick, with the tool's drops and wear,
/// seen by the player too, whose own game did not do it.
#[test]
fn players_break_what_plugins_ask_for() {
    let mut s = sim("plugin_break_as");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, crate::game::ItemStack::new(crate::data::items::item_id("stone_pickaxe").unwrap(), 1));
    for (x, b) in [(3, "coal_ore"), (4, "diamond_ore"), (5, "bedrock"), (6, "stone")] {
        s.set_block_flags([x, -60, 0], st(b, &[]), fl::ALL);
    }
    while rx.try_recv().is_ok() {}
    for x in [3, 4, 6] {
        Host::break_block_as(&mut *s, "gems", id, at(x, -60, 0)).unwrap();
    }
    let refused = |s: &mut Sim, who, x| Host::break_block_as(s, "gems", who, at(x, -60, 0)).unwrap_err();
    assert_eq!(refused(&mut s, id, 5), "the player cannot break that block");
    assert_eq!(refused(&mut s, id, 9), "there is no block there");
    assert_eq!(refused(&mut s, 5555, 3), "no such player");
    // Not before the tick is over, and not if something else is there by then.
    assert_eq!(s.world.get_block(3, -60, 0), st("coal_ore", &[]));
    s.set_block_flags([6, -60, 0], st("dirt", &[]), fl::ALL);
    s.plugin_tick();
    assert_eq!([3, 4, 5, 6].map(|x| s.world.get_block(x, -60, 0)), [st("air", &[]), st("air", &[]), st("bedrock", &[]), st("dirt", &[])]);
    // Coal, but no diamond: a stone pickaxe is not enough for that. Both wore it.
    let lying: Vec<String> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name.to_string()) } else { None }).collect();
    assert_eq!(lying, ["coal"]);
    assert_eq!(s.players[&id].inv.held().damage(), 2);
    let seen: Vec<i32> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::BlockBroken { by, .. } = &*e { Some(*by) } else { None }).collect();
    assert_eq!(seen, [0, 0], "their own game has not shown it");
    // Nothing is left for the next tick, nor done for someone who is gone.
    assert!(s.plugins.breaks.is_empty() && s.plugins.breaking_for.is_none());
    Host::break_block_as(&mut *s, "gems", id, at(6, -60, 0)).unwrap();
    s.players.remove(&id);
    s.plugin_tick();
    assert_eq!(s.world.get_block(6, -60, 0), st("dirt", &[]));
}

/// The boxes of a block, those one bumps into and those one aims at.
#[test]
fn plugins_can_ask_for_a_blocks_boxes() {
    let mut s = sim("plugin_block_boxes");
    let mut of = |b: &str, kind| s.block_boxes(b, kind).map(|l| l.into_iter().map(|b| [b.from.x, b.from.y, b.from.z, b.to.x, b.to.y, b.to.z]).collect::<Vec<_>>());
    let (solid, outline) = (pl::BlockBoxesKind::Solid, pl::BlockBoxesKind::Outline);
    assert_eq!(of("minecraft:stone", solid), Some(vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]));
    assert_eq!(of("minecraft:oak_fence", solid), Some(vec![[0.375, 0.0, 0.375, 0.625, 1.5, 0.625]]));
    assert_eq!(of("minecraft:oak_fence", outline), Some(vec![[0.375, 0.0, 0.375, 0.625, 1.0, 0.625]]));
    assert_eq!(of("minecraft:oak_slab[type=top]", solid), Some(vec![[0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]));
    assert_eq!(of("minecraft:oak_stairs[half=bottom]", solid).unwrap().len(), 2);
    assert_eq!(of("minecraft:torch", solid), Some(vec![]));
    assert_eq!(of("minecraft:torch", outline).unwrap().len(), 1);
    assert_eq!((of("minecraft:air", outline), of("minecraft:nothing", solid)), (Some(vec![]), None));
}

/// Plugins see and change what a mob holds and wears.
#[test]
fn mobs_wear_what_plugins_give_them() {
    let mut s = sim("plugin_equipment");
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let id = Host::spawn_entity(&mut *s, "minecraft:zombie", at, Some("{equipment:{}}")).unwrap();
    s.set_equipment(id, pl::EquipmentSlot::Head, Some(&item("minecraft:iron_helmet", 1)), Some(0.0)).unwrap();
    s.set_equipment(id, pl::EquipmentSlot::MainHand, Some(&item("minecraft:stick", 1)), None).unwrap();
    let worn: Vec<Option<String>> = s.equipment(id).into_iter().map(|i| i.map(|i| i.id)).collect();
    assert_eq!(worn, [Some("minecraft:stick".to_string()), None, None, None, None, Some("minecraft:iron_helmet".to_string())]);
    let chances = s.mobs.list[&id].drop_chances;
    assert_eq!((chances[5], chances[0]), (0.0, 0.085));
    s.set_equipment(id, pl::EquipmentSlot::Head, None, None).unwrap();
    assert!(s.equipment(id)[5].is_none());
    assert!(s.set_equipment(id, pl::EquipmentSlot::Head, Some(&item("minecraft:no_such_item", 1)), None).is_err());
    assert!(s.set_equipment(id, pl::EquipmentSlot::Head, None, Some(9.0)).is_err());
    let orb = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 3, count: 1 });
    assert!(s.set_equipment(orb, pl::EquipmentSlot::Head, None, None).is_err() && s.equipment(orb).is_empty());
}

/// A plugin model is an item display holding the carrier item, which names the model and
/// says how it stands and spins. A spinning one is sent ahead to where it will be a few
/// ticks on (Java clients glide there) and keeps turning; posing it again keeps its
/// spin; it spins on when its chunk comes back, and stops being turned once it is gone.
#[test]
fn models_stand_and_spin() {
    use crate::game::mob::data::Value;
    use crate::game::mob::decor::display;
    use crate::game::mob::types_gen::{id as ty, meta};
    use crate::plugin::models::{self, Look};
    let _content = crate::plugin::content::tests::with_test_blocks();
    let mut s = sim("plugin_models");
    let loc = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -59.5, z: 0.5, yaw: 30.0, pitch: 10.0 };
    assert!(s.spawn_model("flint_test:nope", loc, pl::ModelPose { x: 0.0, y: 0.0 }).is_err());
    let id = s.spawn_model("flint_test:wheel", loc, pl::ModelPose { x: 90.0, y: 450.0 }).unwrap();
    assert_eq!(s.model_of(id).as_deref(), Some("flint_test:wheel"));
    let quat = |s: &Sim, key: u8| match s.mobs.list[&id].data.get(key) {
        Value::Quat(q) => *q,
        v => panic!("{v:?}"),
    };
    let glide = |s: &Sim| s.mobs.list[&id].data.get(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION).as_int();
    let m = &s.mobs.list[&id];
    assert_eq!((m.ty, m.yaw, m.pitch, m.pos), (ty::ITEM_DISPLAY, 0.0, 0.0, [0.5, -59.5, 0.5]));
    let item = display::item(m);
    assert_eq!(item.component("item_model").and_then(|t| t.as_str()), Some("flint_test:model/wheel"));
    assert_eq!(Look::of(item), Some(Look { model: "flint_test:wheel".into(), pose: [90.0, 90.0], axis: 1, spin: 0.0 }));
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([90.0, 90.0], 1, 0.0));
    assert_eq!(quat(&s, meta::DISPLAY_RIGHT_ROTATION), models::RIGHT_ROTATION);
    // Other entities are not models.
    let pig = s.summon("pig", [3.5, -60.0, 3.5]).unwrap();
    assert!(s.model_of(pig).is_none() && s.pose_model(pig, pl::ModelPose { x: 0.0, y: 0.0 }).is_err());

    // The angle comes from the world's age, so the test ages it a tick each tick (the
    // server does that before plugins tick).
    let tick = |s: &mut Sim| {
        let t = s.worlds.overworld.game_time();
        s.worlds.overworld.set_game_time(t + 1);
        s.plugin_tick();
    };
    s.worlds.overworld.set_game_time(0);
    // Nine degrees a tick: each update reaches ten ticks (a quarter turn) ahead.
    s.spin_model(id, pl::ModelAxis::Y, 9.0).unwrap();
    assert_eq!(Look::of(display::item(&s.mobs.list[&id])).unwrap().spin, 9.0);
    tick(&mut s);
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([90.0, 90.0], 1, 99.0), 10));
    for _ in 0..9 {
        tick(&mut s);
    }
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([90.0, 90.0], 1, 99.0), "nothing new until it gets there");
    tick(&mut s);
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([90.0, 90.0], 1, 189.0));
    assert_eq!(s.plugins.spinning[&id].angle, 99.0);

    // A new pose: at once, from where the spin has got to, and the spin goes on from it.
    s.pose_model(id, pl::ModelPose { x: 0.0, y: -90.0 }).unwrap();
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([0.0, 270.0], 1, 99.0), 0));
    tick(&mut s);
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([0.0, 270.0], 1, 198.0), 10));

    // A second model set spinning later stands where the first one does: both follow the
    // world's clock, not the time since each began.
    let other = s.spawn_model("flint_test:wheel", loc, pl::ModelPose { x: 0.0, y: -90.0 }).unwrap();
    s.spin_model(other, pl::ModelAxis::Y, 9.0).unwrap();
    tick(&mut s);
    assert_eq!(s.plugins.spinning[&other].angle, s.plugins.spinning[&id].angle);
    s.mobs.list.get_mut(&other).unwrap().removed = true;
    tick(&mut s);

    // Its chunk comes back (the world was saved and loaded): it spins on.
    s.plugins.spinning.clear();
    s.plugin_chunks(vec![(0, 0, false)], Vec::new());
    assert!(s.plugins.spinning.contains_key(&id));
    // Stopped, it stands as it was put; gone, it is no longer turned.
    s.spin_model(id, pl::ModelAxis::Y, 0.0).unwrap();
    assert!(!s.plugins.spinning.contains_key(&id));
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([0.0, 270.0], 1, 0.0));
    s.spin_model(id, pl::ModelAxis::X, -30.0).unwrap();
    s.mobs.list.get_mut(&id).unwrap().removed = true;
    s.plugin_tick();
    assert!(s.plugins.spinning.is_empty());
}

/// A plugin seats a rider on a display of its own and moves it: the rider comes along, and
/// the held keys are there to steer by. Players and markers take no riders.
#[test]
fn riders_go_where_a_plugin_moves_their_seat() {
    use crate::game::mob::vehicle::boat::key;
    let mut s = sim("plugin_riding");
    let seat = s.summon("block_display", [0.5, -60.0, 0.5]).unwrap();
    let pig = s.summon("pig", [3.5, -60.0, 3.5]).unwrap();
    let marker = s.summon("marker", [5.5, -60.0, 5.5]).unwrap();
    assert!(s.mount(pig, 999_999).is_err() && s.mount(999_999, seat).is_err() && s.mount(pig, marker).is_err());
    assert!(!s.dismount(pig));
    s.mount(pig, seat).unwrap();
    s.mount(pig, seat).unwrap();
    assert_eq!((s.vehicle(pig), s.passengers(seat)), (Some(seat), vec![pig]));
    let to = pl::Location { dimension: pl::Dimension::Overworld, x: 10.5, y: -50.0, z: 0.5, yaw: 45.0, pitch: 0.0 };
    Host::teleport(&mut *s, seat, to);
    assert_eq!(s.mobs.list[&pig].pos, [10.5, -50.0, 0.5], "on the seat, wherever it was");
    assert!(s.dismount(pig));
    assert_eq!((s.vehicle(pig), s.passengers(seat).len()), (None, 0));

    assert!(s.held_keys(999_999).is_none());
    let (me, _rx) = super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&me).unwrap().ride_keys = key::UP | key::RIGHT | key::JUMP;
    let k = s.held_keys(me).unwrap();
    assert!(k.forward && k.right && k.jump && !k.backward && !k.left && !k.sprint);
    s.mount(me, seat).unwrap();
    assert_eq!(s.passengers(seat), vec![me]);
    s.tick_mobs();
    assert_eq!(s.vehicle(me), Some(seat));
    s.players.get_mut(&me).unwrap().env.sneaking = true;
    s.tick_mobs();
    assert_eq!((s.vehicle(me), s.passengers(seat).len()), (None, 0), "sneaking gets off");
}

/// A dimension nobody was in has nothing to read and stays shut; its first chunks count as
/// changes, although it opened after the question.
#[test]
fn chunks_of_a_dimension_that_opens_later() {
    let mut s = sim("plugin_chunks_later");
    let nether = pl::Dimension::Nether;
    assert_eq!(s.changed_chunks(nether, 0).upto, 0);
    assert!(s.saved_regions(nether).is_empty());
    assert!(s.read_chunk(pl::ChunkPos { dimension: nether, x: 0, z: 0 }).is_none());
    assert!(s.worlds.opened(crate::world::dim::Dim::Nether).is_none(), "asking does not open it");
    let w = s.worlds.get(crate::world::dim::Dim::Nether);
    w.set_block(3, 60, 3, st("stone", &[]));
    let news = s.changed_chunks(nether, 0);
    assert!(news.chunks.iter().any(|c| (c.x, c.z) == (0, 0)), "{:?}", news.chunks);
    assert!(s.read_chunk(pl::ChunkPos { dimension: nether, x: 0, z: 0 }).is_some());
}

/// A whole chunk says the same as asking block by block, with light, tops and biomes; and
/// the chunks that changed are listed from one call to the next.
#[test]
fn chunks_are_read_whole() {
    let mut s = sim("plugin_chunks");
    let here = pl::ChunkPos { dimension: pl::Dimension::Overworld, x: 0, z: 0 };
    let (from, first) = (0, s.changed_chunks(pl::Dimension::Overworld, 0));
    assert!(first.chunks.is_empty() && first.upto >= from);
    s.set_block_flags([3, -50, 7], st("glowstone", &[]), fl::ALL);
    s.set_block_flags([4, -60, 7], st("oak_stairs", &[("facing", "west")]), fl::ALL);
    super::decor_tests::step(&mut s, 5);
    let changed = s.changed_chunks(pl::Dimension::Overworld, first.upto);
    assert!(changed.chunks.iter().any(|c| (c.x, c.z) == (0, 0)), "{:?}", changed.chunks);
    assert!(s.changed_chunks(pl::Dimension::Overworld, changed.upto).chunks.is_empty());

    let c = s.read_chunk(here).unwrap();
    let place = |x: i32, y: i32, z: i32| (x + z * 16 + (y - c.min_y) * 256) as usize;
    assert_eq!((c.min_y, c.blocks.len() % 4096, c.blocks.len()), (-64, 0, c.light.len()));
    assert!(c.blocks.len() < 384 * 256, "the empty top is left out");
    for (x, y, z) in [(3, -50, 7), (4, -60, 7), (0, -61, 0), (0, -64, 0), (9, -55, 9)] {
        assert_eq!(c.palette[c.blocks[place(x, y, z)] as usize], s.get_block(at(x, y, z)), "{x} {y} {z}");
    }
    assert_eq!((c.surface[7 * 16 + 3], c.surface[7 * 16 + 4], c.surface[0]), (-50, -60, -61));
    assert_eq!(c.light[place(0, -60, 0)] >> 4, 15, "open sky");
    assert_eq!(c.light[place(3, -51, 7)] & 15, 14, "beside the glowstone");
    assert_eq!(c.light[place(0, -62, 0)], 0, "in the ground");
    assert_eq!(c.biomes[c.surface_biomes[0] as usize], "minecraft:plains");
    let color = |id: &str| c.map_colors[c.palette.iter().position(|p| p.starts_with(id)).unwrap()];
    assert_eq!((color("minecraft:air"), color("minecraft:grass_block")), (0, 0x7f_b238));

    // Far away, nothing was made and nothing gets made.
    assert!(s.read_chunk(pl::ChunkPos { x: 5000, ..here }).is_none());
    // Once saved, the world's files name the chunk.
    s.world.save_all();
    assert!(s.saved_regions(pl::Dimension::Overworld).contains(&(0, 0)));
    assert!(s.saved_chunks(pl::Dimension::Overworld, 0, 0).iter().any(|c| (c.x, c.z) == (0, 0)));
    assert!(s.saved_chunks(pl::Dimension::Overworld, 90, 0).is_empty());
}

/// A plugin's map shows what the plugin draws, and only that, to whoever carries it.
#[test]
fn plugins_draw_their_own_maps() {
    use super::environment_tests::join;
    use crate::game::map;
    let mut s = sim("plugin_maps");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mid = s.new_map("atlas").unwrap();
    assert!(s.draw_map("other", mid, 0, 0, 1, &[0xff00_0000]).is_err(), "not its map");
    assert!(s.draw_map("atlas", mid + 1, 0, 0, 1, &[0xff00_0000]).is_err());
    s.draw_map("atlas", mid, 126, 127, 2, &[0xffff_0000, 0x00ff_0000]).unwrap();
    let mark = |icon: &str| pl::MapMarker { icon: icon.into(), x: 64.0, y: 128.0, rotation: -90.0, label: Some("Home".into()) };
    assert!(s.set_map_markers("atlas", mid, &[mark("minecraft:nope")]).is_err());
    s.set_map_markers("atlas", mid, &[mark("minecraft:red_x")]).unwrap();
    let mut held = item("minecraft:filled_map", 1);
    held.components = Some(format!("{{\"minecraft:map_id\":{mid}}}"));
    s.set_slot(id, 0, Some(&held)).unwrap();
    while rx.try_recv().is_ok() {}
    for _ in 0..25 {
        s.tick += 1;
        s.tick_maps(id);
    }
    let m = s.maps.get(mid).unwrap();
    let drawn: Vec<usize> = (0..128 * 128).filter(|i| m.colors[*i] != 0).collect();
    assert_eq!(drawn, [127 * 128 + 126], "the game drew nothing on it");
    let red = map::rgb(m.colors[drawn[0]]).unwrap();
    assert!(red[0] > 200 && red[1] < 60 && red[2] < 60, "{red:?}");
    let u = m.full(mid);
    let decos = format!("{:?}", u.decorations);
    assert!(decos.contains("Home") && decos.contains("rot: 12") && decos.contains("y: 127"), "one marker, no carrier: {decos}");
    let sent = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::MapData(u) if u.id == mid)).count();
    assert!((1..=6).contains(&sent), "sent when it changed, not every tick: {sent}");
}

/// The example plugins `showcase` (halves what a cactus does, cod comes up cooked, bites
/// come twice as fast) and `warden` (iron golems take a quarter, pets nothing) in the game.
fn with_examples(s: &mut Sim, test: &str) -> bool {
    let Some(rt) = pl::runtime_tests::load(test, &["showcase", "warden"]) else { return false };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    true
}

/// The damage a plugin puts in place of a hit is what the player or mob takes, whichever
/// way the hit came.
#[test]
fn plugins_change_how_much_a_hit_hurts() {
    let mut s = sim("plugin_damage");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    if !with_examples(&mut s, "sim-damage") {
        return;
    }
    let p = s.players.get_mut(&id).unwrap();
    p.spawn_protection = 0;
    p.invulnerable = 0;
    assert!(s.hurt(id, 6.0, DamageKind::Cactus, None, 0.0));
    assert_eq!(s.players[&id].health, 17.0);
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    assert!(!s.hurt(id, 6.0, DamageKind::Fall, None, 6.0), "cancelled");
    assert!(s.hurt(id, 6.0, DamageKind::Generic, None, 0.0));
    assert_eq!(s.players[&id].health, 11.0);

    // A mob, hurt by a command or a plugin, by another mob and by a player.
    let golem = s.summon("iron_golem", [2.5, -60.0, 0.5]).unwrap();
    let health = |s: &Sim| s.mobs.list[&golem].health;
    let rest = |s: &mut Sim| s.mobs.list.get_mut(&golem).unwrap().invulnerable_time = 0;
    assert_eq!(health(&s), 100.0);
    assert!(s.hurt_mob(golem, 8.0, DamageKind::Generic, None));
    assert_eq!(health(&s), 98.0);
    rest(&mut s);
    let (env, world) = (s.mob_env(), s.world.clone());
    let hit = Action::Hurt { target: golem, amount: 8.0, damage: mob::Damage::of(DamageKind::Generic), knockback: None, event_only: false, on_hit: Default::default() };
    s.run_mob_actions(&env, &Region::new(&world), vec![hit]);
    assert_eq!(health(&s), 96.0);
    rest(&mut s);
    s.attack_mob(id, golem);
    let fist = 96.0 - health(&s);
    assert!(fist > 0.0 && fist <= 0.25, "a fist does 1 at most: {fist}");
}

/// Plugins hear when a bobber starts to wait and may shorten it, and what is on the hook
/// is what they leave there.
#[test]
fn plugins_change_bites_and_catches() {
    let mut s = sim("plugin_fishing");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    if !with_examples(&mut s, "sim-fishing") {
        return;
    }
    let at = [0.5, -60.0, 6.5];
    assert_eq!(s.plugin_fish_wait(id, at, 400), 200);
    assert_eq!(s.plugin_fish_wait(id, at, -50), -50, "nothing to wait for yet: it rolls again");
    assert_eq!(s.plugin_fish(id, at, stack("cod", 1)).map(|i| (i.info().name, i.count)), Some(("cooked_cod", 2)));
    assert!(s.plugin_fish(id, at, stack("pufferfish", 1)).is_none());
    assert_eq!(s.plugin_fish(id, at, stack("salmon", 1)).unwrap().info().name, "salmon");

    // With a real bobber: never more than half of vanilla's longest wait, and whatever
    // comes up, no raw cod and no orb without a catch.
    for x in -4..=4 {
        for z in 3..=16 {
            for y in -63..=-61 {
                s.command_setblock([x, y, z], "water");
            }
        }
    }
    s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    let mut cooked = 0;
    for _ in 0..40 {
        s.use_projectile_item(id, 0);
        let h = s.fishing_hook_of(id).unwrap();
        let mut waited = 0;
        for _ in 0..80 {
            s.tick += 1;
            s.tick_projectiles();
            waited = pj::hook(&s.mobs.list[&h]).unwrap().until_lured;
            if waited > 0 {
                break;
            }
        }
        assert!((1..=300).contains(&waited), "{waited}");
        pj::proj_mut(s.mobs.list.get_mut(&h).unwrap()).unwrap().hook.nibble = 10;
        s.use_projectile_item(id, 0);
        s.mobs.list.retain(|_, m| !m.removed);
        let caught: Vec<_> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name) } else { None }).collect();
        let orbs = s.entities.values().filter(|e| matches!(e.body, Body::Xp { .. })).count();
        assert_eq!(caught.len(), orbs);
        assert!(!caught.contains(&"cod") && !caught.contains(&"pufferfish"), "{caught:?}");
        cooked += caught.iter().filter(|c| **c == "cooked_cod").count();
        s.entities.clear();
        s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    }
    assert!(cooked > 0, "half of vanilla's catches are cod");
}

/// What a block is like, as vanilla has it, a plugin's own blocks included.
#[test]
fn block_info_tells_what_a_block_is_like() {
    let _content = crate::plugin::content::tests::with_test_blocks();
    let mut s = sim("plugin_block_info");
    let mut of = |b: &str| s.block_info(b);
    let stone = of("minecraft:stone").unwrap();
    assert_eq!((stone.hardness, stone.blast_resistance, stone.light), (1.5, 6.0, 0));
    assert!(matches!((stone.tool, stone.needs), (Some(pl::ToolKind::Pickaxe), pl::ToolLevel::Wood)));
    assert!(stone.solid && stone.full_cube && !stone.replaceable);
    let obsidian = of("obsidian").unwrap();
    assert!((obsidian.hardness, obsidian.blast_resistance) == (50.0, 1200.0) && matches!(obsidian.needs, pl::ToolLevel::Diamond));
    let gold = of("gold_ore").unwrap();
    assert!(matches!((gold.tool, gold.needs), (Some(pl::ToolKind::Pickaxe), pl::ToolLevel::Iron)));
    let dirt = of("dirt").unwrap();
    assert!(matches!((dirt.tool, dirt.needs), (Some(pl::ToolKind::Shovel), pl::ToolLevel::Hand)));
    let glass = of("glass").unwrap();
    assert!(glass.tool.is_none() && glass.full_cube);
    let slab = of("oak_slab[type=bottom]").unwrap();
    assert!(matches!(slab.tool, Some(pl::ToolKind::Axe)) && slab.solid && !slab.full_cube);
    let grass = of("short_grass").unwrap();
    assert!(!grass.solid && !grass.full_cube && grass.replaceable);
    assert!(of("water").unwrap().replaceable && of("air").unwrap().replaceable);
    assert_eq!((of("glowstone").unwrap().light, of("redstone_lamp[lit=true]").unwrap().light, of("redstone_lamp").unwrap().light), (15, 15, 0));
    let step = of("flint_test:step").unwrap();
    assert!(step.solid && !step.full_cube && !step.replaceable);
    assert!(of("minecraft:no_such_block").is_none());
}

/// Items go into and out of blocks the way hoppers move them: by the side for a furnace,
/// into every slot (and both halves) of a chest, and into a chest minecart.
#[test]
fn machines_put_items_in_and_take_them_out_like_hoppers() {
    use pl::Direction::{Down, East, North, Up};
    let mut s = sim("plugin_insert");
    let said = |i: Option<pl::ItemStack>| i.map(|i| (i.id, i.count));
    let mc = |id: &str, n: u8| Some((format!("minecraft:{id}"), n));
    let furnace = at(2, -60, 2);
    s.set_block_flags([2, -60, 2], st("furnace", &[]), fl::ALL);
    assert_eq!(said(s.insert_item(furnace, &item("iron_ore", 3), Some(Up)).unwrap()), None);
    assert_eq!(said(s.insert_item(furnace, &item("cobblestone", 3), Some(North)).unwrap()), mc("cobblestone", 3), "not a fuel");
    assert_eq!(said(s.insert_item(furnace, &item("coal", 60), Some(North)).unwrap()), None);
    assert_eq!(said(s.insert_item(furnace, &item("coal", 9), Some(East)).unwrap()), mc("coal", 5));
    let inside: Vec<_> = s.container(furnace).unwrap().into_iter().map(said).collect();
    assert_eq!(inside, [mc("iron_ore", 3), mc("coal", 64), None]);
    // From below only the results (and empty buckets) come out; without a side, anything.
    assert_eq!(said(s.extract_item(furnace, None, 64, Some(Down)).unwrap()), None);
    s.set_container_slot(furnace, 2, Some(&item("iron_ingot", 7))).unwrap();
    assert_eq!(said(s.extract_item(furnace, None, 5, Some(Down)).unwrap()), mc("iron_ingot", 5));
    assert_eq!(said(s.extract_item(furnace, Some("coal"), 200, None).unwrap()), mc("coal", 64));
    assert_eq!(said(s.extract_item(furnace, Some("minecraft:coal"), 1, None).unwrap()), None);

    // A chest: stacks that are there first, then empty slots; a count over a stack is
    // spread, and one call takes a stack at most.
    let chest = at(5, -60, 2);
    s.set_block_flags([5, -60, 2], st("chest", &[("facing", "north"), ("type", "single")]), fl::ALL);
    s.set_container_slot(chest, 4, Some(&item("cobblestone", 60))).unwrap();
    assert_eq!(said(s.insert_item(chest, &item("cobblestone", 200), Some(Up)).unwrap()), None);
    let held = |s: &mut Sim, p: pl::BlockPos| s.container(p).unwrap().into_iter().flatten().map(|i| i.count).collect::<Vec<_>>();
    assert_eq!(held(&mut s, chest).iter().map(|&n| n as u32).sum::<u32>(), 260);
    assert_eq!(said(s.extract_item(chest, Some("cobblestone"), 100, Some(Down)).unwrap()), mc("cobblestone", 64));
    assert_eq!(said(s.extract_item(chest, Some("stone"), 1, None).unwrap()), None);
    assert_eq!(said(s.extract_item(chest, None, 0, None).unwrap()), None);

    // Both halves of a double chest take items.
    let (left, right) = (at(8, -60, 2), at(9, -60, 2));
    s.set_block_flags([8, -60, 2], st("chest", &[("facing", "north"), ("type", "left")]), fl::ALL);
    s.set_block_flags([9, -60, 2], st("chest", &[("facing", "north"), ("type", "right")]), fl::ALL);
    for _ in 0..54 {
        assert_eq!(said(s.insert_item(left, &item("dirt", 64), None).unwrap()), None);
    }
    assert_eq!((held(&mut s, left).len(), held(&mut s, right).len()), (27, 27));
    assert_eq!(said(s.insert_item(right, &item("dirt", 1), None).unwrap()), mc("dirt", 1), "full");

    // A chest minecart takes them too; the ground does not, and nonsense is refused.
    s.summon("chest_minecart", [12.5, -60.0, 2.5]).unwrap();
    assert_eq!(said(s.insert_item(at(12, -60, 2), &item("apple", 2), Some(Up)).unwrap()), None);
    assert_eq!(said(s.extract_item(at(12, -60, 2), None, 9, Some(Down)).unwrap()), mc("apple", 2));
    assert!(s.insert_item(at(0, -61, 0), &item("apple", 2), None).is_err() && s.extract_item(at(0, -61, 0), None, 1, None).is_err());
    assert!(s.insert_item(chest, &item("no_such_item", 1), None).is_err());
}

/// A line meets the nearest block or entity, with the side of the block and how far it is;
/// it goes through whoever looks, and through water unless asked to stop there.
#[test]
fn a_ray_meets_the_first_thing_on_its_way() {
    let mut s = sim("plugin_ray");
    let from = |x: f64, y: f64, z: f64| pl::Location { dimension: pl::Dimension::Overworld, x, y, z, yaw: 0.0, pitch: 0.0 };
    let way = |x: f64, y: f64, z: f64| pl::Vec3 { x, y, z };
    let (blocks, all) = (pl::RayStops::BLOCKS, pl::RayStops::BLOCKS | pl::RayStops::ENTITIES);
    let told = |h: Option<pl::RayHit>| {
        h.map(|h| match h.target {
            pl::RayTarget::Block(b) => (format!("{} {} {} {} {:?}", b.block, b.pos.x, b.pos.y, b.pos.z, b.face), h.distance),
            pl::RayTarget::Entity(e) => (format!("{} {}", e.kind, e.id), h.distance),
        })
    };
    let hit = |name: &str, far: f64| Some((name.to_string(), far));
    s.set_block_flags([5, -59, 0], st("stone", &[]), fl::ALL);
    // The length of the direction does not matter; the distance does.
    for d in [0.01, 1.0, 70.0] {
        assert_eq!(told(s.raycast(from(0.5, -58.5, 0.5), way(d, 0.0, 0.0), 10.0, all, None)), hit("minecraft:stone 5 -59 0 Direction::West", 4.5));
    }
    assert_eq!(told(s.raycast(from(0.5, -58.5, 0.5), way(1.0, 0.0, 0.0), 4.4, all, None)), None);
    assert_eq!(told(s.raycast(from(9.0, -58.5, 0.5), way(-1.0, 0.0, 0.0), 10.0, all, None)), hit("minecraft:stone 5 -59 0 Direction::East", 3.0));
    assert_eq!(
        told(s.raycast(from(0.5, -58.0, 0.5), way(0.0, -1.0, 0.0), 10.0, all, None)),
        hit("minecraft:grass_block[snowy=false] 0 -61 0 Direction::Up", 2.0)
    );
    assert_eq!(told(s.raycast(from(0.5, -58.5, 0.5), way(0.0, 0.0, 0.0), 10.0, all, None)), None);
    let h = s.raycast(from(0.5, -58.5, 0.5), way(1.0, 0.0, 0.0), 10.0, blocks, None).unwrap();
    assert_eq!((h.x, h.y, h.z), (5.0, -58.5, 0.5));

    // Entities in front of a block are met first, those behind it not at all.
    let pig = s.summon("pig", [3.5, -59.0, 0.5]).unwrap();
    let ray = |s: &mut Sim, stops, ignore| told(s.raycast(from(0.5, -58.5, 0.5), way(1.0, 0.0, 0.0), 10.0, stops, ignore));
    let (name, far) = ray(&mut s, all, None).unwrap();
    assert_eq!(name, format!("minecraft:pig {pig}"));
    assert!((far - 2.55).abs() < 1.0e-6, "{far}");
    assert_eq!(ray(&mut s, all, Some(pig)), hit("minecraft:stone 5 -59 0 Direction::West", 4.5));
    assert_eq!(ray(&mut s, blocks, None), hit("minecraft:stone 5 -59 0 Direction::West", 4.5));
    assert_eq!(ray(&mut s, pl::RayStops::ENTITIES, Some(pig)), None);
    s.set_block_flags([2, -59, 0], st("stone", &[]), fl::ALL);
    assert_eq!(ray(&mut s, all, None), hit("minecraft:stone 2 -59 0 Direction::West", 1.5));
    s.set_block_flags([2, -59, 0], st("air", &[]), fl::ALL);
    // Items count as well.
    let lies = s.spawn_entity([2.5, -58.6, 0.5], [0.0; 3], Body::Item { stack: stack("wheat", 3), pickup_delay: 10 });
    let (name, far) = ray(&mut s, all, None).unwrap();
    assert_eq!(name, format!("minecraft:item {lies}"));
    assert!((far - 1.875).abs() < 1.0e-6, "{far}");
    s.entities.remove(&lies);

    // Water stops a line only when asked to; the outline of a slab is where it is seen.
    s.set_block_flags([8, -60, 8], st("water", &[]), fl::ALL);
    let down = |s: &mut Sim, x: f64, stops| told(s.raycast(from(x, -58.0, 8.5), way(0.0, -1.0, 0.0), 10.0, stops, None));
    assert_eq!(down(&mut s, 8.5, blocks), hit("minecraft:grass_block[snowy=false] 8 -61 8 Direction::Up", 2.0));
    let (name, far) = down(&mut s, 8.5, pl::RayStops::FLUIDS).unwrap();
    assert!(name == "minecraft:water[level=0] 8 -60 8 Direction::Up" && (1.0..1.2).contains(&far), "{name} {far}");
    s.set_block_flags([10, -60, 8], st("oak_slab", &[("type", "bottom")]), fl::ALL);
    let (name, far) = down(&mut s, 10.5, blocks).unwrap();
    assert!(name.starts_with("minecraft:oak_slab[") && name.ends_with("Direction::Up") && far == 1.5, "{name} {far}");
}

/// Eyes, fire and hunger of players and mobs.
#[test]
fn recipes_are_learned_and_forgotten() {
    let mut s = sim("plugin_recipe_book");
    let (id, mut rx) = super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
    let mut told = || {
        let mut n = (0, 0);
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::RecipesUnlocked(l) => n.0 += l.len(),
                Event::RecipesRemoved(l) => n.1 += l.len(),
                _ => {}
            }
        }
        n
    };
    told();
    assert!(!s.knows_recipe(id, "minecraft:stick"));
    assert_eq!((s.set_recipe(id, "minecraft:stick", true), s.set_recipe(id, "stick", true)), (Ok(true), Ok(false)));
    assert!(s.knows_recipe(id, "stick") && !s.knows_recipe(id + 999, "stick"));
    assert_eq!(told(), (1, 0));
    assert_eq!((s.set_recipe(id, "stick", false), s.set_recipe(id, "stick", false)), (Ok(true), Ok(false)));
    assert_eq!(told(), (0, 1));
    assert!(!s.knows_recipe(id, "stick"));
    for bad in ["minecraft:sticks", "", "firework_rocket"] {
        assert!(s.set_recipe(id, bad, true).is_err(), "{bad}");
    }
    assert!(s.set_recipe(id + 999, "stick", true).is_err());
}

#[test]
fn eyes_fire_and_exhaustion() {
    let mut s = sim("plugin_eyes");
    let (id, _rx) = super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
    let eyes = s.eye_location(id).unwrap();
    assert!((eyes.y - -58.38).abs() < 1.0e-6 && (eyes.x, eyes.z) == (0.5, 0.5), "{}", eyes.y);
    let pig = s.summon("pig", [3.5, -60.0, 3.5]).unwrap();
    assert!((-60.0..-59.0).contains(&s.eye_location(pig).unwrap().y));
    let lies = s.spawn_entity([2.5, -58.6, 0.5], [0.0; 3], Body::Item { stack: stack("wheat", 3), pickup_delay: 10 });
    assert!(s.eye_location(lies).is_none() && s.eye_location(99_999).is_none());

    for who in [id, pig, lies] {
        assert_eq!(s.fire_ticks(who), 0);
        assert!(s.set_on_fire(who, 100));
        assert_eq!(s.fire_ticks(who), 100, "{who}");
        // Fire that burns longer goes on; 0 puts it out.
        assert!(s.set_on_fire(who, 40));
        assert_eq!(s.fire_ticks(who), 100, "{who}");
        assert!(s.set_on_fire(who, 0));
        assert_eq!(s.fire_ticks(who), 0, "{who}");
    }
    assert!(!s.set_on_fire(99_999, 20) && s.fire_ticks(99_999) == 0);

    let had = s.players[&id].exhaustion;
    s.add_exhaustion(id, 1.5);
    assert_eq!(s.players[&id].exhaustion, had + 1.5);
}

/// The cracks a machine shows: a step at a time to those near, told again now and then,
/// and gone when the block changes, when the machine says so and when it stops talking.
#[test]
fn a_machine_shows_cracks_on_the_block_it_digs() {
    let mut s = sim("plugin_cracks");
    let (_, mut near) = super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut far) = super::environment_tests::join(&mut s, [90.5, -60.0, 0.5]);
    let heard = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::BreakProgress { by, x, y, z, stage, .. } = *e {
                assert!(by <= pl::MACHINE, "{by}");
                out.push(([x, y, z], stage, by));
            }
        }
        out
    };
    let (a, b) = (at(3, -60, 3), at(5, -60, 3));
    assert!(s.show_cracks(a, Some(0.1)).is_err(), "nothing there");
    for p in [[3, -60, 3], [5, -60, 3]] {
        s.set_block_flags(p, st("stone", &[]), fl::ALL);
    }
    heard(&mut near);
    let ticks = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.tick += 1;
            s.plugin_tick();
        }
    };
    s.show_cracks(a, Some(0.0)).unwrap();
    s.show_cracks(b, Some(0.55)).unwrap();
    let first = heard(&mut near);
    assert_eq!(first.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), [([3, -60, 3], 0), ([5, -60, 3], 5)]);
    assert_ne!(first[0].2, first[1].2, "each block has cracks of its own");
    // The same step says nothing new; the next one does.
    s.show_cracks(a, Some(0.09)).unwrap();
    assert!(heard(&mut near).is_empty());
    ticks(&mut s, 4);
    heard(&mut near);
    s.show_cracks(a, Some(0.31)).unwrap();
    assert_eq!(heard(&mut near), [([3, -60, 3], 3, first[0].2)]);
    s.show_cracks(a, Some(1.0)).unwrap();
    assert_eq!(heard(&mut near), [([3, -60, 3], 9, first[0].2)]);
    // The machine stops, or the block goes.
    s.show_cracks(a, None).unwrap();
    assert_eq!(heard(&mut near), [([3, -60, 3], -1, first[0].2)]);
    s.set_block_flags([5, -60, 3], st("dirt", &[]), fl::ALL);
    ticks(&mut s, 1);
    assert_eq!(heard(&mut near), [([5, -60, 3], -1, first[1].2)]);
    assert!(s.plugins.cracks.is_empty());
    // Nobody speaks of it any more: told again while it lasts, then gone after 20 seconds.
    s.show_cracks(b, Some(0.2)).unwrap();
    ticks(&mut s, 399);
    let kept = heard(&mut near);
    assert!(kept.len() >= 4 && kept.iter().all(|h| h.1 == 2), "{kept:?}");
    ticks(&mut s, 1);
    assert_eq!(heard(&mut near).iter().map(|h| h.1).collect::<Vec<_>>(), [-1]);
    assert!(s.plugins.cracks.is_empty() && heard(&mut far).is_empty());
}

/// What fluid is somewhere and which way it pushes, and taking and pouring it as a bucket
/// does.
#[test]
fn fluids_are_read_taken_and_poured() {
    use crate::data::generated::{AIR, WATER};
    let mut s = sim("plugin_fluids");
    assert_eq!(s.fluid(at(0, -60, 0)).map(|f| f.id), None);
    assert_eq!(s.place_fluid(at(0, -60, 0), "minecraft:water"), Ok(true));
    let f = s.fluid(at(0, -60, 0)).unwrap();
    assert_eq!((f.id.as_str(), f.source, f.falling), ("minecraft:water", true, false));
    assert!((f.height - 8.0 / 9.0).abs() < 1e-3, "{}", f.height);
    assert_eq!([f.flow.x, f.flow.y, f.flow.z], [0.0; 3], "a lone source pushes no way");
    // It flows away from the source, lower with every block.
    s.run(30);
    let (one, two) = (s.fluid(at(1, -60, 0)).unwrap(), s.fluid(at(2, -60, 0)).unwrap());
    assert!(!one.source && one.height > two.height, "{one:?} {two:?}");
    assert!((one.flow.x - 1.0).abs() < 1e-6 && one.flow.z.abs() < 1e-6, "{one:?}");
    // Only a source can be taken.
    assert_eq!((s.take_fluid(at(1, -60, 0)), s.take_fluid(at(0, -60, 0)).as_deref()), (None, Some("minecraft:water")));
    assert_eq!((s.bs([0, -60, 0]), s.take_fluid(at(0, -60, 0))), (AIR, None));
    s.run(80);

    // Off a ledge: what falls says so, and pushes down.
    s.set_block_flags([20, -58, 0], WATER, fl::ALL);
    s.run(20);
    let falling = s.fluid(at(20, -59, 0)).unwrap();
    assert!(falling.falling && !falling.source && falling.height == 1.0, "{falling:?}");
    assert_eq!(s.take_fluid(at(20, -58, 0)).as_deref(), Some("minecraft:water"));

    // Lava, by its short name too; into a block that can stand in water, and out of it.
    assert_eq!(s.place_fluid(at(-20, -60, 0), "lava"), Ok(true));
    assert_eq!(s.fluid(at(-20, -60, 0)).unwrap().id, "minecraft:lava");
    assert_eq!(s.take_fluid(at(-20, -60, 0)).as_deref(), Some("minecraft:lava"));
    let slab = |wet| st("oak_slab", &[("type", "bottom"), ("waterlogged", wet)]);
    s.set_block_flags([0, -60, 20], slab("false"), fl::ALL);
    assert_eq!(s.place_fluid(at(0, -60, 20), "minecraft:lava"), Ok(false), "a slab takes no lava");
    assert_eq!(s.place_fluid(at(0, -60, 20), "minecraft:water"), Ok(true));
    assert_eq!(s.bs([0, -60, 20]), slab("true"));
    assert!(s.fluid(at(0, -60, 20)).unwrap().source);
    assert_eq!(s.place_fluid(at(0, -60, 20), "minecraft:water"), Ok(false), "it is full");
    assert_eq!(s.take_fluid(at(0, -60, 20)).as_deref(), Some("minecraft:water"));
    assert_eq!(s.bs([0, -60, 20]), slab("false"));

    // No room, no such fluid, nothing there. Powder snow is no fluid.
    assert_eq!(s.place_fluid(at(0, -61, 0), "minecraft:water"), Ok(false));
    assert!(s.place_fluid(at(0, -60, 0), "minecraft:milk").unwrap_err().contains("minecraft:milk"));
    assert!(s.place_fluid(at(0, 10_000, 0), "minecraft:water").is_err());
    s.set_block_flags([0, -60, 0], st("powder_snow", &[]), fl::ALL);
    assert_eq!((s.fluid(at(0, -60, 0)).is_none(), s.take_fluid(at(0, -60, 0))), (true, None));
}

/// Blocks picked up, moved and put down again: the world loses them and gets them back, a
/// chest with its items and a torch still on its block; what was in the way stops them,
/// and water stays where it was.
#[test]
fn blocks_are_lifted_moved_and_put_down() {
    let mut s = sim("plugin_structures");
    s.plugins.want(pl::Ev::StructureArrive);
    let dim = pl::Dimension::Overworld;
    let at = |x: i32, y: i32, z: i32| pl::BlockPos { dimension: dim, x, y, z };
    let get = |s: &mut Sim, x: i32, y: i32, z: i32| s.get_block(at(x, y, z));
    for (y, z, b) in [
        (-55, 4, "minecraft:stone"),
        (-54, 4, "minecraft:chest[facing=north]"),
        (-55, 5, "minecraft:oak_stairs[facing=north,waterlogged=true]"),
        (-55, 6, "minecraft:stone"),
    ] {
        Host::set_block(&mut *s, at(4, y, z), b).unwrap();
    }
    Host::set_block(&mut *s, at(5, -55, 4), "minecraft:wall_torch[facing=east]").unwrap();
    s.set_container_slot(at(4, -54, 4), 3, Some(&item("minecraft:bread", 5))).unwrap();
    // Too few, too far, elsewhere.
    assert!(s.lift_structure(&[at(9, -50, 9)], at(9, -50, 9)).unwrap_err().contains("no blocks"));
    assert!(s.lift_structure(&[at(4, -55, 4)], at(900, -55, 4)).unwrap_err().contains("too far"));

    let taken = [at(4, -55, 4), at(4, -54, 4), at(4, -55, 5), at(5, -55, 4), at(4, -50, 4)];
    let id = s.lift_structure(&taken, at(4, -55, 4)).unwrap();
    assert_eq!([get(&mut s, 4, -55, 4), get(&mut s, 4, -54, 4), get(&mut s, 5, -55, 4)], ["minecraft:air"; 3]);
    assert_eq!(get(&mut s, 4, -55, 5), "minecraft:water[level=0]", "the water stays");
    assert_eq!(get(&mut s, 4, -55, 6), "minecraft:stone", "not asked for");
    assert!(s.entities.is_empty(), "nothing dropped");
    let now = s.structure(id).unwrap();
    assert_eq!((now.at.x, now.at.y, now.at.z, now.moving, now.blocks), (4.5, -54.5, 4.5, false, 4));
    assert_eq!((now.turn.x, now.turn.w), (0.0, 1.0));
    let blocks = s.structure_blocks(id);
    assert!(
        blocks.iter().any(|b| (b.x, b.y, b.z) == (0, 0, 1) && b.block.starts_with("minecraft:oak_stairs[") && b.block.contains("waterlogged=false")),
        "{blocks:?}"
    );
    assert_eq!(s.structures(), [id]);
    assert_eq!(s.mobs.moving[&id].len(), 4);
    assert!(s.alloc_id() > id + 4, "its blocks have the ids after its own");

    // A quarter turn (seen from above, anticlockwise) and up, in ten ticks.
    let quarter = pl::Turn { x: 0.0, y: 0.5f64.sqrt(), z: 0.0, w: 0.5f64.sqrt() };
    s.move_structure(id, pl::Vec3 { x: 4.5, y: -50.5, z: 4.5 }, quarter, 10).unwrap();
    for _ in 0..9 {
        s.structures_tick();
    }
    assert!(s.structure(id).unwrap().moving && s.plugins.arrived.is_empty());
    s.structures_tick();
    assert_eq!(s.plugins.arrived, [(Dim::Overworld, id)]);
    let now = s.structure(id).unwrap();
    assert!((now.at.y, now.moving) == (-50.5, false));
    // No room: it stays as it is.
    Host::set_block(&mut *s, at(4, -50, 4), "minecraft:dirt").unwrap();
    assert_eq!(Host::land_structure(&mut *s, id).unwrap_err(), "minecraft:dirt is in the way at 4 -50 4");
    assert_eq!(get(&mut s, 4, -51, 4), "minecraft:air");
    Host::set_block(&mut *s, at(4, -50, 4), "minecraft:short_grass").unwrap();
    Host::land_structure(&mut *s, id).unwrap();
    // What was south is east now, what was east is north.
    assert_eq!(get(&mut s, 4, -51, 4), "minecraft:stone");
    assert!(get(&mut s, 4, -50, 4).starts_with("minecraft:chest[facing=west"));
    assert!(get(&mut s, 5, -51, 4).starts_with("minecraft:oak_stairs[facing=west"));
    assert_eq!(get(&mut s, 4, -51, 3), "minecraft:wall_torch[facing=north]");
    let held = s.container(at(4, -50, 4)).unwrap();
    assert_eq!(held[3].as_ref().map(|i| (i.id.as_str(), i.count)), Some(("minecraft:bread", 5)));
    assert!(s.structure(id).is_none() && s.structures().is_empty() && Host::land_structure(&mut *s, id).is_err());
    // Nobody is told of one that is gone.
    s.plugin_tick();
    assert!(s.plugins.arrived.is_empty());
}

/// Structures made from nothing, driven on and on: they stop at the edge of the loaded
/// world, light follows them, and players are sent each block and lose them all again.
#[test]
fn structures_are_driven_and_shown() {
    use crate::game::mob::decor::moving::{self, Motion};
    let mut s = sim("plugin_structures_driven");
    let block = |x: i32, y: i32, z: i32, b: &str| pl::StructureBlock { x, y, z, block: b.into() };
    let loc = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -50.5, z: 0.5, yaw: 0.0, pitch: 0.0 };
    for (bad, why) in [
        (vec![], "1 to 2048"),
        (vec![block(0, 0, 0, "minecraft:nope")], "unknown block"),
        (vec![block(0, 0, 0, "minecraft:air")], "unknown block"),
        (vec![block(0, 0, 0, "minecraft:stone"), block(0, 0, 0, "minecraft:dirt")], "two blocks"),
        (vec![block(0, 600, 0, "minecraft:stone")], "too far"),
    ] {
        assert!(s.spawn_structure(&bad, loc).unwrap_err().contains(why), "{why}");
    }
    let id = s.spawn_structure(&[block(0, 0, 0, "minecraft:stone"), block(1, 0, 0, "minecraft:glass")], loc).unwrap();
    let zero = pl::Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    let along = pl::Vec3 { x: 2.0, y: 0.0, z: 0.0 };
    assert!(s.drive_structure(id, pl::StructureMotion { velocity: along, axis: zero, degrees: 3.0 }).unwrap_err().contains("no direction"));
    s.drive_structure(id, pl::StructureMotion { velocity: along, axis: zero, degrees: 0.0 }).unwrap();
    let mut last = 0.5;
    for _ in 0..400 {
        s.structures_tick();
        last = s.structure(id).unwrap().at.x;
    }
    let edge = crate::world::ChunkPos::of_block(last as i32 + 2, 0);
    assert!(last > 0.5 && last < 800.0 && !s.world.is_loaded(edge), "stopped at {last}");
    assert!(s.structure(id).unwrap().moving, "it goes on when the world does");
    // Full daylight up here: no block light, sky light 15.
    let mut shown = Vec::new();
    moving::show_parts(&s.mobs.list[&id], &mut shown);
    let light = |d: &crate::game::mob::data::Synced| d.get(crate::game::mob::types_gen::meta::DISPLAY_BRIGHTNESS_OVERRIDE).as_int();
    assert_eq!(shown.iter().map(|m| light(&m.data)).collect::<Vec<_>>(), [15 << 20; 2]);
    s.drive_structure(id, pl::StructureMotion { velocity: zero, axis: zero, degrees: 0.0 }).unwrap();
    assert_eq!(moving::of(&s.mobs.list[&id]).unwrap().motion, Motion::Still);
    // At once.
    s.move_structure(id, pl::Vec3 { x: 3.5, y: -50.5, z: 0.5 }, pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 2.0 }, 0).unwrap();
    let now = s.structure(id).unwrap();
    assert_eq!((now.at.x, now.turn.w, now.moving), (3.5, 1.0, false));
    assert!(s.move_structure(id, pl::Vec3 { x: 0.0, y: 5000.0, z: 0.0 }, now.turn, 5).unwrap_err().contains("outside"));

    // `/data merge` leaves it whole, and it is the same one after a save.
    s.merge_entity_data(id, "{Tags:[\"mine\"]}").unwrap();
    assert_eq!((s.structure(id).unwrap().blocks, s.mobs.list[&id].tags.len()), (2, 1));
    let saved = s.mob_nbt(id).unwrap();
    assert!(s.remove_entity(id) && s.structure(id).is_none());
    let back = s.summon_nbt("block_display", [3.5, -50.5, 0.5], &saved).unwrap();
    assert_eq!((s.structure(back).unwrap().blocks, s.structures()), (2, vec![back]));

    // Other entities are not structures.
    let pig = s.summon("pig", [3.5, -60.0, 3.5]).unwrap();
    assert!(s.structure(pig).is_none() && s.structure_blocks(pig).is_empty());
    assert!(s.drive_structure(pig, pl::StructureMotion { velocity: zero, axis: zero, degrees: 0.0 }).is_err());
    assert!(Host::land_structure(&mut *s, pig).is_err());
}

/// Blocks that hold something without being chests are read, filled and emptied too, each by
/// its own rules: food cooks, a disc plays, a shelf shows its books, a lectern its book.
#[test]
fn campfires_jukeboxes_shelves_and_lecterns_hold_items_too() {
    use pl::Direction::{Down, Up};
    let mut s = sim("plugin_holders");
    let said = |i: Option<pl::ItemStack>| i.map(|i| (i.id, i.count));
    let mc = |id: &str, n: u8| Some((format!("minecraft:{id}"), n));
    let held = |s: &mut Sim, p: pl::BlockPos| s.container(p).unwrap().into_iter().map(said).collect::<Vec<_>>();
    let on = |s: &Sim, x: i32, prop: &str| registry().prop(s.bs([x, -60, 2]), prop) == Some("true");

    // A campfire takes one food in each of its four places, from a hand and not a hopper.
    let fire = at(2, -60, 2);
    s.set_block_flags([2, -60, 2], st("campfire", &[("lit", "true")]), fl::ALL);
    assert_eq!(held(&mut s, fire), [None, None, None, None]);
    assert!(s.insert_item(fire, &item("beef", 1), Some(Up)).is_err());
    assert_eq!(said(s.insert_item(fire, &item("stone", 1), None).unwrap()), mc("stone", 1), "that does not cook");
    assert_eq!(said(s.insert_item(fire, &item("beef", 6), None).unwrap()), mc("beef", 2));
    assert_eq!(held(&mut s, fire), vec![mc("beef", 1); 4]);
    assert_eq!(said(s.extract_item(fire, Some("beef"), 2, None).unwrap()), mc("beef", 2));
    s.set_container_slot(fire, 0, Some(&item("potato", 1))).unwrap();
    assert!(s.set_container_slot(fire, 1, Some(&item("stone", 1))).is_err() && s.set_container_slot(fire, 1, Some(&item("beef", 2))).is_err());
    assert!(s.set_container_slot(fire, 4, None).is_err());
    assert_eq!(held(&mut s, fire), [mc("potato", 1), None, mc("beef", 1), mc("beef", 1)]);
    for _ in 0..600 {
        s.tick_campfire([2, -60, 2]);
    }
    assert_eq!(held(&mut s, fire), [None, None, None, None], "all of it is cooked");
    let mut cooked: Vec<_> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name) } else { None }).collect();
    cooked.sort_unstable();
    assert_eq!(cooked, ["baked_potato", "cooked_beef", "cooked_beef"]);

    // A jukebox: one disc, which plays; nothing else.
    let juke = at(5, -60, 2);
    s.set_block_flags([5, -60, 2], st("jukebox", &[]), fl::ALL);
    assert!(s.set_container_slot(juke, 0, Some(&item("stone", 1))).is_err());
    s.set_container_slot(juke, 0, Some(&item("music_disc_cat", 1))).unwrap();
    assert!(on(&s, 5, "has_record") && s.jukebox_signal([5, -60, 2]) == 15, "it plays");
    assert_eq!(said(s.insert_item(juke, &item("music_disc_13", 1), None).unwrap()), mc("music_disc_13", 1), "taken");
    assert_eq!(said(s.extract_item(juke, None, 1, None).unwrap()), mc("music_disc_cat", 1));
    assert!(!on(&s, 5, "has_record") && s.jukebox_signal([5, -60, 2]) == 0);

    // A chiseled bookshelf shows which places are filled.
    let books = at(8, -60, 2);
    s.set_block_flags([8, -60, 2], st("chiseled_bookshelf", &[]), fl::ALL);
    s.set_container_slot(books, 3, Some(&item("enchanted_book", 1))).unwrap();
    assert!(on(&s, 8, "slot_3_occupied") && !on(&s, 8, "slot_0_occupied"));
    assert!(s.set_container_slot(books, 0, Some(&item("stone", 1))).is_err());
    s.set_container_slot(books, 3, None).unwrap();
    assert!(!on(&s, 8, "slot_3_occupied"));

    // A lectern takes a book from a hand, and gives it back.
    let lectern = at(11, -60, 2);
    s.set_block_flags([11, -60, 2], st("lectern", &[]), fl::ALL);
    assert_eq!(said(s.insert_item(lectern, &item("book", 1), None).unwrap()), mc("book", 1), "nothing to read in it");
    assert_eq!(said(s.insert_item(lectern, &item("writable_book", 1), None).unwrap()), None);
    assert!(on(&s, 11, "has_book"));
    assert_eq!(held(&mut s, lectern), [mc("writable_book", 1)]);
    assert!(s.extract_item(lectern, None, 1, Some(Down)).is_err(), "no hopper reaches it");
    assert_eq!(said(s.extract_item(lectern, None, 1, None).unwrap()), mc("writable_book", 1));
    assert!(!on(&s, 11, "has_book"));

    // A decorated pot and a shelf hold stacks.
    s.set_block_flags([14, -60, 2], st("decorated_pot", &[]), fl::ALL);
    s.set_block_flags([17, -60, 2], st("oak_shelf", &[]), fl::ALL);
    s.set_container_slot(at(14, -60, 2), 0, Some(&item("stick", 20))).unwrap();
    s.set_container_slot(at(17, -60, 2), 1, Some(&item("stick", 20))).unwrap();
    assert_eq!(held(&mut s, at(14, -60, 2)), [mc("stick", 20)]);
    assert_eq!(held(&mut s, at(17, -60, 2)), [None, mc("stick", 20), None]);
    assert!(s.container(at(0, -61, 0)).is_none());
}

/// `add_velocity` leaves a player's own motion alone: Java's client is told what to add,
/// Bedrock's (which only takes a whole speed) how it last moved and that. Who is pushed is
/// not kicked for floating. Entities get it on top of what they have.
#[test]
fn pushes_come_on_top_of_what_moves_already() {
    let mut s = sim("plugin_push");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let push = pl::Vec3 { x: 0.25, y: 0.0, z: -0.5 };
    let told = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| match *e {
            Event::Impulse(v) => Some(("add", v)),
            Event::Velocity(v) => Some(("set", v)),
            _ => None,
        })
    };
    s.cmd.conns.entry(id).or_default().above_ground = 70;
    s.players.get_mut(&id).unwrap().melee.server_vel = [0.5, 0.0, 0.0];
    s.add_velocity(id, push);
    assert_eq!(told(&mut rx), Some(("add", [0.25, 0.0, -0.5])));
    assert_eq!(s.players[&id].melee.server_vel, [0.75, 0.0, -0.5], "a hit starts from it");
    assert_eq!(s.cmd.conns[&id].above_ground, 0);

    let now = s.tick;
    let p = s.players.get_mut(&id).unwrap();
    p.snap.edition = Edition::Bedrock;
    (p.melee.known, p.melee.known_tick) = ([0.125, 0.0, 0.5], now);
    s.add_velocity(id, push);
    assert_eq!(told(&mut rx), Some(("set", [0.375, 0.0, 0.0])));

    let it = s.spawn_entity([0.5, -50.0, 0.5], [0.5, 0.25, 0.0], Body::Item { stack: stack("wheat", 1), pickup_delay: 10 });
    s.add_velocity(it, push);
    assert_eq!(s.entities[&it].vel, [0.75, 0.25, -0.5]);
    s.add_velocity(999_999, push);
}

/// `on_ground` is what a player's client says, and what the server knows of the rest.
#[test]
fn plugins_see_who_stands_on_something() {
    let mut s = sim("plugin_ground");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    assert!(s.on_ground(id));
    s.players.get_mut(&id).unwrap().snap.pos.on_ground = false;
    s.players.get_mut(&id).unwrap().melee.grounded = false;
    assert!(!s.on_ground(id));
    let it = s.spawn_entity([4.5, -58.0, 4.5], [0.0; 3], Body::Item { stack: stack("wheat", 1), pickup_delay: 10 });
    assert!(!s.on_ground(it), "falling");
    for _ in 0..40 {
        s.run_tick();
    }
    assert!(s.on_ground(it), "landed");
    assert!(!s.on_ground(999_999));
}

/// Each plugin keeps data of its own on blocks and entities: it stays when the block changes
/// its state, goes where the block goes, and is gone with it.
#[test]
fn blocks_and_entities_keep_what_plugins_put_there() {
    use crate::data::blocks::{TEST_BIN, TEST_CRATE, TEST_SHAFT};
    use pl::DataHolder::{Block, Entity};
    let mut s = sim("plugin_data");
    let (shaft, bin, chest, sign, stone) = (at(2, -60, 2), at(4, -60, 2), at(6, -60, 2), at(8, -60, 2), at(10, -60, 2));
    for (p, b) in [(shaft, TEST_SHAFT), (bin, TEST_BIN), (chest, "minecraft:chest"), (sign, "minecraft:oak_sign"), (stone, TEST_CRATE)] {
        Host::set_block(&mut *s, p, b).unwrap();
    }
    s.set_container_slot(chest, 3, Some(&item("minecraft:bread", 5))).unwrap();
    for p in [shaft, bin, chest, sign] {
        assert_eq!(s.get_data("gems", Block(p), "speed"), None);
        s.set_data("gems", Block(p), "speed", Some("fast")).unwrap();
        s.set_data("gems", Block(p), "owner", Some("Alex")).unwrap();
        s.set_data("bank", Block(p), "speed", Some("7")).unwrap();
        assert_eq!(s.get_data("gems", Block(p), "speed").as_deref(), Some("fast"), "{p:?}");
        assert_eq!(s.get_data("bank", Block(p), "speed").as_deref(), Some("7"));
        assert_eq!((s.data_keys("gems", Block(p)), s.data_keys("atlas", Block(p))), (vec!["owner".into(), "speed".into()], vec![]));
    }
    assert_eq!(s.container(chest).unwrap()[3].as_ref().map(|i| i.count), Some(5), "what it holds stays");
    // Not on just any block, and not without end.
    assert_eq!(s.set_data("gems", Block(stone), "speed", Some("1")).unwrap_err(), format!("{TEST_CRATE} keeps no data"));
    assert!(s.set_data("gems", Block(at(900_000, 0, 0)), "speed", Some("1")).is_err());
    assert!(s.set_data("gems", Block(shaft), "", Some("1")).is_err() && s.set_data("gems", Block(shaft), &"k".repeat(257), Some("1")).is_err());
    assert!(s.set_data("gems", Block(shaft), "speed", Some(&"x".repeat(65_530))).unwrap_err().contains("64 KiB"));
    assert_eq!(s.get_data("gems", Block(shaft), "speed").as_deref(), Some("fast"), "it keeps what it had");

    // A state of its own is the same block, and a block that moves takes its data along.
    Host::set_block(&mut *s, shaft, &format!("{TEST_SHAFT}[axis=x]")).unwrap();
    assert_eq!(s.get_data("gems", Block(shaft), "speed").as_deref(), Some("fast"));
    let id = s.lift_structure(&[shaft, bin, chest], shaft).unwrap();
    assert_eq!(s.get_data("gems", Block(shaft), "speed"), None);
    s.move_structure(id, pl::Vec3 { x: 2.5, y: -54.5, z: 2.5 }, pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 1).unwrap();
    s.structures_tick();
    Host::land_structure(&mut *s, id).unwrap();
    for p in [at(2, -55, 2), at(4, -55, 2), at(6, -55, 2)] {
        assert_eq!(s.get_data("gems", Block(p), "owner").as_deref(), Some("Alex"), "{p:?}");
        assert_eq!(s.get_data("bank", Block(p), "speed").as_deref(), Some("7"));
    }

    // The last one taken away leaves nothing behind.
    s.set_data("bank", Block(sign), "speed", None).unwrap();
    s.set_data("gems", Block(sign), "speed", None).unwrap();
    assert!(s.world.block_entity(8, -60, 2).unwrap().compound("components").is_some());
    s.set_data("gems", Block(sign), "owner", None).unwrap();
    assert!(s.world.block_entity(8, -60, 2).unwrap().compound("components").is_none());
    // Another block there knows nothing of it.
    let moved = at(2, -55, 2);
    Host::set_block(&mut *s, moved, "minecraft:air").unwrap();
    Host::set_block(&mut *s, moved, TEST_SHAFT).unwrap();
    assert_eq!(s.data_keys("gems", Block(moved)), Vec::<String>::new());

    // A mob keeps it with its own data, a player does not.
    let (joe, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let pig = Host::spawn_entity(&mut *s, "minecraft:pig", pl::Location { dimension: pl::Dimension::Overworld, x: 3.5, y: -60.0, z: 5.5, yaw: 0.0, pitch: 0.0 }, Some("{data:{mine:1b}}")).unwrap();
    s.set_data("gems", Entity(pig), "name", Some("Ruby")).unwrap();
    assert_eq!(s.get_data("gems", Entity(pig), "name").as_deref(), Some("Ruby"));
    assert_eq!((s.get_data("bank", Entity(pig), "name"), s.data_keys("gems", Entity(pig))), (None, vec!["name".into()]));
    assert!(s.mobs.list[&pig].custom_data.as_ref().unwrap().get("mine").is_some());
    s.set_data("gems", Entity(pig), "name", None).unwrap();
    assert_eq!(s.mobs.list[&pig].custom_data.as_ref().unwrap().0.len(), 1);
    assert!(s.set_data("gems", Entity(joe), "name", Some("x")).unwrap_err().contains("storage-set"));
    assert!(s.set_data("gems", Entity(987_654), "name", Some("x")).is_err() && s.get_data("gems", Entity(987_654), "name").is_none());
}

/// `/plugins reload` makes the plugins ready on a thread of its own: the game and the
/// plugins there are go on until then.
#[test]
fn a_reload_does_not_hold_up_the_game() {
    let mut s = sim("plugin_reload");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let Some(mut settings) = pl::runtime_tests::settings_with("sim-reload", &["warden"]) else { return };
    // (Nothing is kept there: the code is made for this.)
    settings.code_folder = settings.folder.join("code");
    s.start_plugins(&settings);
    let warden = |s: &Sim| s.plugins.list().iter().any(|(name, _, runs)| name == "warden" && *runs);
    assert!(warden(&s), "{:?}", s.plugins.list());
    // (The file alone: Windows does not delete a folder that a running plugin has open.)
    std::fs::remove_file(settings.folder.join("warden.wasm")).unwrap();
    assert!(pl::runtime_tests::settings_with("sim-reload", &["hello"]).is_some());

    // Not everyone may; the console is told where to look, and that one at a time is enough.
    s.player_command(id, "plugins reload");
    assert!(s.plugins.reloading.is_none());
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    s.player_command(id, "plugins reload");
    assert!(s.plugins.reloading.is_some());
    let answer = s.console_command("plugins reload", false).join("\n");
    assert!(answer.contains("being reloaded already"), "{answer}");
    assert!(warden(&s), "the ones there are go on");
    let mut told = Vec::new();
    for _ in 0..6000 {
        s.plugin_tick();
        told.extend(std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| match &*e {
            Event::Message { text, .. } => Some(text.to_plain()),
            _ => None,
        }));
        if s.plugins.reloading.is_none() {
            break;
        }
        assert!(warden(&s));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(told.iter().any(|t| t.contains("Reloaded 1 plugin(s)")), "{told:?}");
    assert!(!warden(&s) && s.plugins.list().len() == 1, "{:?}", s.plugins.list());
    assert!(std::fs::read_dir(&settings.code_folder).unwrap().count() >= 1);
    let _ = std::fs::remove_dir_all(&settings.folder);
}

/// A plugin's own sound goes by its own slider and carries as far as it says, and it can be
/// stopped.
#[test]
fn plugins_play_their_own_sounds() {
    use crate::game::command_out::CmdEvent;
    use crate::plugin::{content, sounds};
    let mut s = sim("plugin_sound");
    let sound = pl::CustomSound {
        name: "horn".into(),
        files: vec![sounds::tests::ogg(1)],
        subtitle: None,
        range: Some(40),
        category: pl::SoundCategory::Record,
        long: false,
    };
    let declared = content::Declared { sounds: vec![("ship".into(), sound)], ..Default::default() };
    let registry = content::Registry::build(content::check(declared), 900).unwrap();
    assert!(registry.bedrock_pack().is_some(), "a sound alone makes a pack");
    let _content = content::tests::with_content(registry);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut heard = |s: &mut Sim, sound: &str, away: f64, volume: f32| {
        while rx.try_recv().is_ok() {}
        let at = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5 + away, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
        Host::play_sound(&mut *s, None, sound, at, volume, 1.0, None);
        std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| match &*e {
            Event::Cmd(c) => if let CmdEvent::Sound { id, category, .. } = &**c { Some((id.clone(), *category)) } else { None },
            _ => None,
        })
    };
    let horn = Some(("ship:horn".to_string(), 2));
    assert_eq!([heard(&mut s, "ship:horn", 39.0, 1.0), heard(&mut s, "ship:horn", 41.0, 1.0), heard(&mut s, "ship:horn", 79.0, 2.0)], [horn.clone(), None, horn]);
    assert_eq!([heard(&mut s, "block.bell.use", 15.0, 1.0), heard(&mut s, "block.bell.use", 17.0, 1.0)], [Some(("minecraft:block.bell.use".into(), 0)), None]);
    Host::stop_sound(&mut *s, id, Some("ship:horn"));
    let stop = rx.try_recv().unwrap();
    assert!(matches!(&*stop, Event::Cmd(c) if matches!(&**c, CmdEvent::StopSound { category: None, id: Some(i) } if i == "ship:horn")));
}

/// What a player is told after a command, also when the plugins have to be made ready first.
pub(super) fn asked(s: &mut Sim, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, id: i32, line: &str) -> Vec<String> {
    while rx.try_recv().is_ok() {}
    s.player_command(id, line);
    for _ in 0..6000 {
        if s.plugins.reloading.is_none() && s.plugins.fetching.is_none() {
            break;
        }
        s.plugin_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let said = |e: Arc<Event>| if let Event::Message { text, .. } = &*e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect()
}

/// Newer versions of plugins come from the network when the owner asks for them, and the one
/// before can be put back.
#[test]
fn owners_get_plugins_and_newer_versions_from_inside_the_game() {
    let mut s = sim("plugin_updates");
    let Some(settings) = pl::runtime_tests::settings_with("sim-updates", &["bank", "bakery"]) else { return };
    let folder = settings.folder.clone();
    let bakery = std::fs::read(folder.join("bakery.wasm")).unwrap();
    std::fs::remove_file(folder.join("bakery.wasm")).unwrap();
    // The same plugin, but it says that it is another version.
    let mut newer = std::fs::read(folder.join("bank.wasm")).unwrap();
    let at: Vec<usize> = newer.windows(5).enumerate().filter(|(_, w)| *w == b"0.1.0").map(|(i, _)| i).collect();
    at.iter().for_each(|i| newer[*i..*i + 5].copy_from_slice(b"0.2.0"));
    let sum = pl::updates::sum_of(&newer);
    let list = serde_json::json!({"version": "0.2.0", "file": "files/bank.wasm", "sha256": sum, "news": "Interest"}).to_string();
    let wrong = serde_json::json!({"version": "0.3.0", "file": "files/bank.wasm", "sha256": "00"}).to_string();
    let site = pl::updates::tests::site(vec![("/bank.json", list.into()), ("/wrong.json", wrong.into()), ("/files/bank.wasm", newer), ("/bakery.wasm", bakery)]);
    let script = |version: &str| format!("export default {{ version: '{version}', commands: {{ hi: ({{ reply }}) => reply('Hi') }} }}").into_bytes();
    let hat = b"import hat from './hat/hat.txt'\nexport default { commands: { hat: ({ reply }) => reply(hat) } }".to_vec();
    let scripts = pl::updates::tests::site(vec![("/hi-1.0.js", script("1.0")), ("/hi.js", script("1.1")), ("/hat.js", hat)]);
    s.start_plugins(&settings);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rx = &mut rx;
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    let version = |s: &Sim, name: &str| s.plugins.list().iter().find(|(n, _, runs)| n == name && *runs).map(|(_, v, _)| v.clone());

    // Nobody said yet where newer ones are.
    let told = asked(&mut s, rx, id, "plugins updates");
    assert!(told[1].starts_with("Nobody says where newer versions are of bank"), "{told:?}");
    std::fs::write(folder.join("sources.txt"), format!("# mine\nbank {site}/bank.json\n")).unwrap();
    assert_eq!(asked(&mut s, rx, id, "plugins bank").last().unwrap(), &format!("Newer versions: {site}/bank.json"));
    assert_eq!(asked(&mut s, rx, id, "plugins updates"), ["Asking for newer versions", "bank 0.2.0 is there, you have 0.1.0 (Interest): /plugins update bank"]);
    assert_eq!(version(&s, "bank").as_deref(), Some("0.1.0"), "a look changes nothing");
    let told = asked(&mut s, rx, id, "plugins update bank");
    assert_eq!(told, ["Getting bank", "bank goes from 0.1.0 to 0.2.0 (/plugins back bank undoes that)", "Restarted bank"]);
    assert_eq!(version(&s, "bank").as_deref(), Some("0.2.0"));
    assert_eq!(asked(&mut s, rx, id, "plugins update all"), ["Getting bank", "Nothing newer than bank 0.2.0"]);

    // What there is at an address, and what to type next.
    let told = asked(&mut s, rx, id, &format!("plugins find {site}/bank.json"));
    assert_eq!(told[..2], ["Looking for plugins", "bank 0.2.0 (you have 0.2.0): Interest"]);
    assert!(told[2].starts_with("New plugins are got from the server's console: plugins get "), "{told:?}");
    assert_eq!(asked(&mut s, rx, id, "plugins find github:nobody")[0], "github:nobody is no address: it is github:owner/name or modrinth:name, or starts with https://");

    // Back, and back again.
    assert_eq!(s.plugins_words(id, &["back".into(), "".into()]), ["bank"]);
    for v in ["0.1.0", "0.2.0", "0.1.0"] {
        assert_eq!(asked(&mut s, rx, id, "plugins back bank"), ["Restarted bank"]);
        assert_eq!(version(&s, "bank").as_deref(), Some(v));
    }
    assert_eq!(asked(&mut s, rx, id, "plugins back bakery"), ["no earlier version of bakery was kept"]);
    // Out of the folder, and in it again.
    assert_eq!(asked(&mut s, rx, id, "plugins remove bakery"), ["There is no plugin bakery"]);
    let told = asked(&mut s, rx, id, "plugins remove bank");
    assert_eq!((told[0].as_str(), version(&s, "bank")), ("bank is out of the plugins folder (/plugins back bank undoes that)", None), "{told:?}");
    asked(&mut s, rx, id, "plugins back bank");
    assert_eq!(version(&s, "bank").as_deref(), Some("0.1.0"));

    // A file that is not the one its author names is not used.
    std::fs::write(folder.join("sources.txt"), format!("bank {site}/wrong.json\n")).unwrap();
    let told = asked(&mut s, rx, id, "plugins update bank");
    assert!(told.len() == 2 && told[1].contains("another check sum"), "{told:?}");
    assert_eq!(version(&s, "bank").as_deref(), Some("0.1.0"));

    // New plugins are the console's to get, unless the owner says otherwise.
    let get = format!("plugins get {site}/bakery.wasm");
    assert!(asked(&mut s, rx, id, &get)[0].starts_with("New plugins are got from the server's console"));
    s.plugin_settings.downloads = pl::Downloads::Nobody;
    assert!(asked(&mut s, rx, id, "plugins updates")[0].starts_with("flint.toml says that nobody"));
    s.plugin_settings.downloads = pl::Downloads::Operators;
    assert_eq!(asked(&mut s, rx, id, "plugins get shop"), ["shop is no address: it is github:owner/name or modrinth:name, or starts with https://"]);
    let told = asked(&mut s, rx, id, &format!("{get} bank"));
    assert_eq!(told[1], "the file there is another plugin, bakery");
    let told = asked(&mut s, rx, id, &get);
    assert_eq!(told[1..], ["bakery 0.1.0 is installed", "Started bakery. 1 other went on"]);
    assert_eq!(version(&s, "bakery").as_deref(), Some("0.1.0"));
    assert!(std::fs::read_to_string(folder.join("sources.txt")).unwrap().contains(&format!("\nbakery {site}/bakery.wasm\n")));

    // Scripts too, and what one has beside it comes from its folder.
    if pl::scripts_run_here() {
        let told = asked(&mut s, rx, id, &format!("plugins get {scripts}/hi-1.0.js"));
        assert_eq!(told[1], "hi 1.0 is installed", "{told:?}");
        assert_eq!(asked(&mut s, rx, id, "hi"), ["Hi"]);
        let told = asked(&mut s, rx, id, &format!("plugins get {scripts}/hi.js"));
        assert_eq!(told[1], "hi goes from 1.0 to 1.1 (/plugins back hi undoes that)");
        assert_eq!(asked(&mut s, rx, id, "plugins back hi"), ["Restarted hi. 2 others went on"]);
        assert_eq!(version(&s, "hi").as_deref(), Some("1.0"));
        let get = format!("plugins get {scripts}/hat.js");
        let told = asked(&mut s, rx, id, &get);
        assert!(told[1].ends_with("there is no hat/hat.txt. Only the script itself comes from there: put its folder, hat, into the plugins folder first"), "{told:?}");
        std::fs::create_dir_all(folder.join("hat")).unwrap();
        std::fs::write(folder.join("hat/hat.txt"), "A hat").unwrap();
        asked(&mut s, rx, id, &get);
        assert_eq!(asked(&mut s, rx, id, "hat"), ["A hat"]);
    }
    // (Windows does not delete what is in use.)
    s.stop_plugins(&[]);
    s.plugins.replace(None);
    let _ = std::fs::remove_dir_all(&settings.folder);
}

/// An owner keeps the plugins in order from inside the game: what runs and why something
/// does not, what a changed folder would bring, and switching them on and off.
#[test]
fn owners_look_after_plugins_from_inside_the_game() {
    let mut s = sim("plugin_care");
    let Some(settings) = pl::runtime_tests::settings_with("sim-care", &["bakery", "bank", "showcase"]) else { return };
    s.start_plugins(&settings);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rx = &mut rx;
    let runs = |s: &Sim, name: &str| s.plugins.list().iter().any(|(n, _, runs)| n == name && *runs);

    // Everyone sees which there are, and no more.
    assert_eq!(asked(&mut s, rx, id, "plugins"), ["Plugins (3): bank 0.1.0, bakery 0.1.0, showcase 0.1.0"]);
    for line in ["plugins off bank", "plugins check", "plugins bank"] {
        assert_eq!(asked(&mut s, rx, id, line), ["Usage: /plugins"]);
    }
    assert!(runs(&s, "bank") && s.plugins_words(id, &["".into()]).is_empty());

    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    assert_eq!(asked(&mut s, rx, id, "plugins check"), ["Nothing would change: the plugins that run are the ones in the folder, and they go together"]);
    let about = asked(&mut s, rx, id, "plugins bakery");
    assert_eq!(about[0], "bakery 0.1.0 by SiderealEmu, from bakery.wasm");
    let nothing = "It cannot type commands, ban players, make operators or change settings";
    assert_eq!(about[2..], ["It runs", "Needs: economy (bank 0.1.0 is here)", "Commands: /bread", nothing]);
    let web = "It may use the network, as far as flint.toml lets it";
    assert_eq!(asked(&mut s, rx, id, "plugins bank")[2..], ["It runs", "Used by: bakery", "Commands: /bank", web, "Settings: start, webhook (/plugins settings bank)"]);
    s.tell_of_plugin_troubles(id);
    assert!(rx.try_recv().is_err(), "nothing to tell");

    // Off: the one that needs it says so, and whoever has the say is told when they join.
    let told = asked(&mut s, rx, id, "plugins off bank");
    assert_eq!(told[0], "Stopped bank and bakery (it uses bank). 1 other went on");
    assert!(!runs(&s, "bank") && !runs(&s, "bakery") && runs(&s, "showcase"));
    let why = "it needs economy, and bank is switched off. Switch it on with /plugins on bank";
    let list = asked(&mut s, rx, id, "plugins");
    let menu = "/plugins menu has all there is to do about them on buttons".to_string();
    assert_eq!(list, ["Plugins (3): showcase 0.1.0, bakery 0.1.0, bank 0.1.0".to_string(), format!("bakery does not run: {why}"), menu]);
    assert_eq!(asked(&mut s, rx, id, "plugins bakery")[2], format!("It does not run: {why}"));
    assert_eq!(asked(&mut s, rx, id, "plugins bank")[2], "It is switched off (/plugins on bank)");
    assert_eq!(asked(&mut s, rx, id, "plugins off bank"), ["bank is off already"]);
    assert_eq!(asked(&mut s, rx, id, "plugins on nothing"), ["There is no plugin nothing"]);
    assert_eq!(s.plugins_words(id, &["on".into(), "".into()]), ["bank"]);
    s.tell_of_plugin_troubles(id);
    let told = rx.try_recv().unwrap();
    assert!(matches!(&*told, Event::Message { text, .. } if text.to_plain() == "§eA plugin is not running as it should: /plugins says why"));

    assert_eq!(asked(&mut s, rx, id, "plugins check"), ["Nothing would change. /plugins says what is wrong with the ones there are"]);

    // Something is taken out of the folder: a look at what that does changes nothing yet.
    std::fs::rename(settings.folder.join("showcase.wasm"), settings.folder.join("showcase.txt")).unwrap();
    let told = asked(&mut s, rx, id, "plugins check");
    // (None would go on: the other two do not run.)
    assert_eq!(told, ["What /plugins reload would do:", "showcase 0.1.0 is gone: its file is not there any more or cannot be loaded"]);
    assert!(runs(&s, "showcase"));
    asked(&mut s, rx, id, "plugins on bank");
    assert!(runs(&s, "bank") && runs(&s, "bakery") && !runs(&s, "showcase"));
    let _ = std::fs::remove_dir_all(&settings.folder);
}

/// An owner sees what each plugin can do beyond the game itself, and forbids what it should not do.
#[test]
fn owners_say_what_plugins_may_do() {
    let mut s = sim("plugin_powers");
    let Some(settings) = pl::runtime_tests::settings_with("sim-powers", &["gems", "sheriff", "staff"]) else { return };
    s.start_plugins(&settings);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rx = &mut rx;
    // Not for everyone.
    assert_eq!(asked(&mut s, rx, id, "plugins forbid sheriff settings"), ["Usage: /plugins"]);
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    let about = |s: &mut Sim, rx: &mut interact_tests::Rx, plugin: &str| {
        let told = asked(s, rx, id, &format!("plugins {plugin}"));
        told.into_iter().filter(|t| t.starts_with("It may ") || t.starts_with("It cannot ") || t.starts_with("You do not let it ")).collect::<Vec<_>>()
    };
    assert_eq!(about(&mut s, rx, "gems"), ["It cannot type commands, ban players, make operators or change settings"]);
    assert_eq!(about(&mut s, rx, "sheriff"), ["It may kick and ban players and change the allow list; change server settings and game rules"]);
    assert_eq!(about(&mut s, rx, "staff"), ["It may type any command, as the console or as a player; look into and change what players have who are away"]);

    // What is forbidden does not happen, and the plugin hears why.
    let guests = "sheriff guests false";
    assert_eq!(asked(&mut s, rx, id, "plugins forbid sheriff settings"), ["sheriff may not change server settings and game rules"]);
    assert_eq!(asked(&mut s, rx, id, guests), ["the owner of this server does not let sheriff change server settings and game rules"]);
    assert_eq!(s.server_setting("use_allowlist").as_deref(), Some("false"));
    let told = about(&mut s, rx, "sheriff");
    assert_eq!(told, ["It may kick and ban players and change the allow list", "You do not let it change server settings and game rules"]);
    // It is kept, and another plugin is not meant by it.
    asked(&mut s, rx, id, "plugins reload");
    assert_eq!(about(&mut s, rx, "sheriff"), told);
    assert_eq!(asked(&mut s, rx, id, guests), ["the owner of this server does not let sheriff change server settings and game rules"]);
    assert_eq!(asked(&mut s, rx, id, "plugins allow sheriff settings"), ["sheriff may change server settings and game rules"]);
    asked(&mut s, rx, id, guests);
    assert_eq!(s.server_setting("use_allowlist").as_deref(), Some("true"));

    // To all of them, but for one: then `staff` switches nothing off for the player, and does later.
    let runs = |s: &Sim, name: &str| s.plugins.list().iter().any(|(n, _, runs)| n == name && *runs);
    assert_eq!(asked(&mut s, rx, id, "plugins forbid all everything")[0].split(';').next(), Some("No plugin may type any command, as the console or as a player"));
    asked(&mut s, rx, id, "lineup off gems");
    assert!(runs(&s, "gems"));
    assert_eq!(asked(&mut s, rx, id, "plugins allow staff commands"), ["staff may type any command, as the console or as a player"]);
    let kept = std::fs::read_to_string(settings.folder.join("forbidden.txt")).unwrap();
    assert!(kept.contains("\nforbid all commands\n") && kept.contains("\nforbid all network\n") && kept.ends_with("\nallow staff commands\n"), "{kept}");
    asked(&mut s, rx, id, "lineup off gems");
    assert!(!runs(&s, "gems") && runs(&s, "staff"));

    // Only people say so, no plugin.
    s.plugins.replace(None);
    let mut rt = pl::Runtime::load(&settings).unwrap();
    s.with_plugins(|_, _| ());
    rt.enable_all(&mut *s);
    s.plugins.replace(Some(Box::new(rt)));
    s.with_plugins(|_, h| h.run_command_as(id, "plugins allow all everything"));
    s.plugin_tick();
    assert_eq!(std::fs::read_to_string(settings.folder.join("forbidden.txt")).unwrap(), kept);

    assert_eq!(asked(&mut s, rx, id, "plugins forbid nobody bans"), ["There is no plugin nobody"]);
    let told = asked(&mut s, rx, id, "plugins forbid staff flying");
    assert!(told[0].starts_with("What may be forbidden: commands (type any command") && told[0].ends_with("everything"), "{told:?}");
    let words = s.plugins_words(id, &["forbid".into(), "".into()]);
    assert!(words.len() == 4 && ["gems", "sheriff", "staff", "all"].iter().all(|w| words.iter().any(|x| x == w)), "{words:?}");
    let words = s.plugins_words(id, &["allow".into(), "staff".into(), "".into()]);
    assert!(words.len() == 10 && words[0] == "commands" && words[9] == "everything", "{words:?}");
    asked(&mut s, rx, id, "plugins allow all everything");
    assert_eq!(about(&mut s, rx, "staff").len(), 1);
    let _ = std::fs::remove_dir_all(&settings.folder);
}

/// A plugin sees the whole folder, also what does not run, and switches plugins for a player
/// who may do that.
#[test]
fn a_plugin_looks_after_the_plugins_folder() {
    let mut s = sim("plugin_lineup");
    let Some(settings) = pl::runtime_tests::settings_with("sim-lineup", &["bakery", "bank", "staff"]) else { return };
    std::fs::write(settings.folder.join("junk.wasm"), "junk").unwrap();
    s.start_plugins(&settings);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rx = &mut rx;
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    let op = |s: &mut Sim, level| {
        s.cmd.admin.ops.clear();
        s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level, bypasses_limit: false });
    };
    op(&mut s, 2);
    let all = asked(&mut s, rx, id, "lineup").join("; ");
    assert!(all.contains("bank runs (1 commands)") && all.contains("bakery runs (1 commands)") && all.contains("junk.wasm is not used"), "{all}");

    // The player's own level counts, not the plugin's.
    assert_eq!(asked(&mut s, rx, id, "lineup off bank"), ["Usage: /plugins"]);
    op(&mut s, 4);
    let told = asked(&mut s, rx, id, "lineup off bank");
    assert!(told.iter().any(|t| t == "Stopped bank and bakery (it uses bank). 1 other went on"), "{told:?}");
    let all = asked(&mut s, rx, id, "lineup").join("; ");
    assert!(all.contains("bank is off") && all.contains("bakery does not run: it needs economy"), "{all}");
    asked(&mut s, rx, id, "lineup on bank");
    assert!(asked(&mut s, rx, id, "lineup").join("; ").contains("bakery runs (1 commands)"));
    let _ = std::fs::remove_dir_all(&settings.folder);
}

/// The example plugin's bow in the game: drawn, let go, worn and resting, and its arrow is
/// known by what the plugin keeps on it when it hits.
#[test]
fn a_plugins_bow_is_drawn_and_let_go() {
    use crate::plugin::content;
    let mut s = sim("plugin_bow");
    let Some(mut rt) = pl::runtime_tests::load("sim-bow", &["gems"]) else { return };
    let declared = content::Declared { items: rt.content().items, ..Default::default() };
    let _content = content::tests::with_content(content::Registry::build(content::check(declared), 900).unwrap());
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    Host::set_slot(&mut *s, id, 0, Some(&item("gems:ruby_bow", 1))).unwrap();
    s.players.get_mut(&id).unwrap().inv.selected = 0;
    let using = |s: &Sim| s.players[&id].using.is_some();
    let arrows = |s: &Sim| s.mobs.list.values().filter(|m| m.t.name == "arrow").map(|m| m.id).collect::<Vec<_>>();
    let bow = |s: &Sim| s.players[&id].inv.held().clone();

    // A tug of two ticks shoots nothing; clicks in the meantime do not start it over.
    s.use_item(id, 0);
    assert!(using(&s));
    s.tick += 2;
    s.use_item(id, 0);
    let now = s.item_in_use(id).unwrap();
    assert_eq!((now.item.id.as_str(), now.ticks, now.hand), ("gems:ruby_bow", 2, pl::Hand::MainHand));
    s.stop_using(id);
    assert!(!using(&s) && s.item_in_use(id).is_none() && arrows(&s).is_empty());
    assert_eq!((bow(&s).damage(), s.item_cooldown(id, "gems:ruby_bow")), (0, 0));

    // Turning to another slot ends it without a shot.
    s.use_item(id, 0);
    s.tick += 30;
    s.handle(ToGame::SelectSlot { id, slot: 1 });
    assert!(!using(&s) && arrows(&s).is_empty());
    s.handle(ToGame::SelectSlot { id, slot: 0 });

    // A full draw: a marked arrow, a worn bow, and a rest that clients are told of.
    while rx.try_recv().is_ok() {}
    s.use_item(id, 0);
    s.tick += 25;
    s.stop_using(id);
    let [arrow] = arrows(&s)[..] else { panic!("one arrow") };
    let m = &s.mobs.list[&arrow];
    let p = pj::proj(m).unwrap();
    let speed = m.vel.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((2.8..3.2).contains(&speed) && (p.base_damage * 3.0 - 9.0).abs() < 0.01 && p.crit, "{speed} {}", p.base_damage);
    assert_eq!((p.pickup, p.owner_id), (pj::Pickup::Disallowed, id));
    assert_eq!(s.get_data("gems", pl::DataHolder::Entity(arrow), "burst").as_deref(), Some("yes"));
    assert_eq!((bow(&s).damage(), s.item_cooldown(id, "gems:ruby_bow"), s.item_cooldown(id, "gems:wand")), (1, 20, 0));
    let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(told.iter().any(|e| matches!(&**e, Event::Cooldown { group, ticks: 20 } if group == "gems:ruby_bow")));
    assert!(!s.on_cooldown(id, &ItemStack::new(content::carrier().unwrap(), 1)), "the item it is made of does not rest");

    // It cannot be drawn while it rests, and can after.
    s.use_item(id, 0);
    assert!(!using(&s));
    s.tick += 20;
    s.use_item(id, 0);
    assert!(using(&s));
    s.tick += 1;
    s.stop_using(id);

    // The plugin knows the arrow by its mark when it hits.
    let m = s.mobs.list.remove(&arrow).unwrap();
    s.plugin_projectile_hit(&m, Some(id), Some([0, -61, 5]), None);
    let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(told.iter().any(|e| matches!(&**e, Event::Sound { java, .. } if java.contains("amethyst_block.break")) || format!("{e:?}").contains("amethyst_block.break")), "{told:?}");
    assert!(s.plugins.hitting.is_none());
}

/// What plugins shoot, wear down and keep from being used, and what they may not.
#[test]
fn plugins_shoot_wear_and_rest_items() {
    let mut s = sim("plugin_shoot");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let shot = |kind: &str, speed: f32| pl::Shot { kind: kind.into(), speed, spread: 0.0, direction: None, damage: None, critical: false, item: None, pickup: true };
    let east = Some(pl::Vec3 { x: 5.0, y: 0.0, z: 0.0 });

    let a = Host::shoot(&mut *s, id, &pl::Shot { direction: east, item: Some(item("minecraft:stick", 9)), ..shot("minecraft:arrow", 2.0) }).unwrap();
    let m = &s.mobs.list[&a];
    let p = pj::proj(m).unwrap();
    assert_eq!((m.vel, p.item.info().name, p.item.count, p.pickup, p.base_damage), ([2.0, 0.0, 0.0], "stick", 1, pj::Pickup::Allowed, 2.0));
    assert!((m.pos[1] - (-60.0 + 1.62 - 0.1)).abs() < 1.0e-6, "from the eyes: {:?}", m.pos);

    // A fireball keeps its speed; vanilla's own would settle at 1.9.
    let f = Host::shoot(&mut *s, id, &pl::Shot { direction: Some(pl::Vec3 { x: 0.0, y: 1.0, z: 0.0 }), ..shot("small_fireball", 0.5) }).unwrap();
    for _ in 0..20 {
        s.tick += 1;
        s.tick_projectiles();
    }
    let up = s.mobs.list[&f].vel[1];
    assert!((up - 0.5).abs() < 1.0e-6, "{up}");

    // A mob shoots too, and owns what it shot.
    let cow = s.summon("cow", [4.5, -60.0, 4.5]).unwrap();
    let e = Host::shoot(&mut *s, cow, &shot("minecraft:egg", 1.0)).unwrap();
    assert_eq!(pj::proj(&s.mobs.list[&e]).unwrap().owner_id, cow);

    for (bad, why) in [
        (shot("minecraft:pig", 1.0), "nothing to shoot"),
        (shot("minecraft:pigeon", 1.0), "unknown entity"),
        (shot("minecraft:arrow", 11.0), "speed"),
        (shot("minecraft:arrow", f32::NAN), "speed"),
        (pl::Shot { spread: -1.0, ..shot("minecraft:arrow", 1.0) }, "spread"),
        (pl::Shot { damage: Some(3.0), ..shot("minecraft:egg", 1.0) }, "only an arrow"),
        (pl::Shot { direction: Some(pl::Vec3 { x: 0.0, y: 0.0, z: 0.0 }), ..shot("minecraft:egg", 1.0) }, "direction"),
        (pl::Shot { item: Some(item("minecraft:nothing", 1)), ..shot("minecraft:egg", 1.0) }, "nothing"),
    ] {
        let err = Host::shoot(&mut *s, id, &bad).unwrap_err();
        assert!(err.contains(why), "{bad:?}: {err}");
    }
    assert!(Host::shoot(&mut *s, 987_654, &shot("minecraft:egg", 1.0)).is_err() && Host::shoot(&mut *s, f, &shot("minecraft:egg", 1.0)).is_err());

    // Wear: an item that wears, until it breaks; not in creative mode.
    let main = pl::Hand::MainHand;
    assert!(s.wear_item(id, main, 1).unwrap_err().contains("empty"));
    let hold = |s: &mut Sim, i: ItemStack| {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.selected = 0;
        p.inv.set(0, i);
    };
    hold(&mut s, stack("bread", 1));
    assert!(s.wear_item(id, main, 1).unwrap_err().contains("does not wear"));
    hold(&mut s, stack("golden_sword", 1));
    assert_eq!(s.wear_item(id, main, 10), Ok(false));
    assert_eq!(s.players[&id].inv.held().damage(), 10);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    assert_eq!(s.wear_item(id, main, 100), Ok(false));
    assert_eq!(s.players[&id].inv.held().damage(), 10);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    assert_eq!(s.wear_item(id, main, 100), Ok(true));
    assert!(s.players[&id].inv.held().is_empty());

    // Rest, for a vanilla item: bread that cannot be eaten yet.
    hold(&mut s, stack("bread", 1));
    s.players.get_mut(&id).unwrap().food = 5;
    s.set_item_cooldown(id, "minecraft:bread", 40).unwrap();
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_none());
    s.tick += 15;
    assert_eq!((s.item_cooldown(id, "minecraft:bread"), s.item_cooldown(id, "bread"), s.item_cooldown(id, "minecraft:bow")), (25, 25, 0));
    s.set_item_cooldown(id, "minecraft:bread", 0).unwrap();
    s.use_item(id, 0);
    assert_eq!(s.item_in_use(id).map(|u| u.item.id), Some("minecraft:bread".into()));
    assert!(s.set_item_cooldown(id, "minecraft:breat", 1).is_err() && s.set_item_cooldown(987_654, "minecraft:bread", 1).is_err());
}

/// Whoever stands near a place is found there, whatever it is and wherever it went. (`ids_near`
/// itself holds what it finds to a look at everything.)
#[test]
fn entities_near_a_place_are_found_without_a_look_at_all_others() {
    let mut s = sim("plugin_near");
    let (player, _rx) = join(&mut s, [3.0, -60.0, 3.0]);
    let mut rng = fastrand::Rng::with_seed(5);
    let spot = |rng: &mut fastrand::Rng| [rng.f64() * 200.0 - 100.0, rng.f64() * 60.0 - 60.0, rng.f64() * 200.0 - 100.0];
    let mut ids = Vec::new();
    for i in 0..400 {
        let kind = ["pig", "marker", "ghast", "item_display", "interaction", "armor_stand", "painting", "arrow", "ender_dragon", "oak_boat"][i % 10];
        ids.extend(s.summon_nbt(kind, spot(&mut rng), &Default::default()));
        ids.push(s.spawn_primed_tnt(spot(&mut rng), None, Some(400)));
    }
    let near = |s: &mut Sim, [x, y, z]: [f64; 3], radius: f64| {
        let at = pl::Location { dimension: pl::Dimension::Overworld, x, y, z, yaw: 0.0, pitch: 0.0 };
        s.entities_near(at, radius).iter().map(|e| e.id).collect::<Vec<_>>()
    };
    let mut found = 0;
    for round in 0..200 {
        let (id, mut to) = (ids[rng.usize(0..ids.len())], spot(&mut rng));
        if let Some(m) = s.mobs.list.get_mut(&id) {
            // (What hangs on a wall stays there.)
            if m.t.is_a(crate::game::mob::types_gen::base::BLOCKATTACHEDENTITY) { to = m.pos } else { m.pos = to }
            m.removed = round % 9 == 0;
        } else if let Some(e) = s.entities.get_mut(&id) {
            e.pos = to;
        }
        for radius in [0.0, 1.5, 16.0, 64.0, 512.0] {
            found += near(&mut s, spot(&mut rng), radius).len();
        }
        assert_eq!(near(&mut s, to, 0.01).contains(&id), !s.mobs.list.get(&id).is_some_and(|m| m.removed));
    }
    assert!(found > 1000, "{found}");
    assert!(near(&mut s, [3.0, -60.0, 3.0], 0.5).contains(&player));
}
