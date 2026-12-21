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
    let (env, scene, world) = (s.mob_env(), s.mob_scene(), s.world.clone());
    let hit = Action::Hurt { target: golem, amount: 8.0, damage: mob::Damage::of(DamageKind::Generic), knockback: None, event_only: false, on_hit: Default::default() };
    s.run_mob_actions(&env, &scene, &Region::new(&world), vec![hit]);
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
