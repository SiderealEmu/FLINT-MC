//! Calls plugins make on the game (`plugin::Host` for `Sim`) that read or change the world
//! directly. On the flat test world (grass top at y = -61).

use super::redstone_tests::{sim, st, stack};
use super::update::*;
use super::*;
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

    // Nine degrees a tick: each update reaches ten ticks (a quarter turn) ahead.
    s.spin_model(id, pl::ModelAxis::Y, 9.0).unwrap();
    assert_eq!(Look::of(display::item(&s.mobs.list[&id])).unwrap().spin, 9.0);
    s.plugin_tick();
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([90.0, 90.0], 1, 99.0), 10));
    for _ in 0..9 {
        s.plugin_tick();
    }
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([90.0, 90.0], 1, 99.0), "nothing new until it gets there");
    s.plugin_tick();
    assert_eq!(quat(&s, meta::DISPLAY_LEFT_ROTATION), models::left_rotation([90.0, 90.0], 1, 189.0));
    assert_eq!(s.plugins.spinning[&id].angle, 99.0);

    // A new pose: at once, from where the spin has got to, and the spin goes on from it.
    s.pose_model(id, pl::ModelPose { x: 0.0, y: -90.0 }).unwrap();
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([0.0, 270.0], 1, 99.0), 0));
    s.plugin_tick();
    assert_eq!((quat(&s, meta::DISPLAY_LEFT_ROTATION), glide(&s)), (models::left_rotation([0.0, 270.0], 1, 198.0), 10));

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
