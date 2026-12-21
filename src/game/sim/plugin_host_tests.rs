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
