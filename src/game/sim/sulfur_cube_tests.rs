//! Sulfur cubes (mob/kinds/sulfur_cube.rs) on the flat test world (players stand at
//! y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::cube::size;
use crate::game::mob::kinds::sulfur_cube as sulfur;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{Mob, slot};

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    s.rules.set("spawn_mobs", 0);
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn item(name: &str, n: u8) -> ItemStack {
    ItemStack::new(crate::data::items::item_id(name).unwrap(), n)
}

fn dropped(t: &Sim, name: &str) -> u32 {
    let id = crate::data::items::item_id(name).unwrap();
    t.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.id == id { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

fn put(t: &mut Sim, [x, y, z]: [i32; 3], block: &str) {
    t.set_block(x, y, z, st(block, &[]), false);
}

fn cubes(t: &Sim) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty::SULFUR_CUBE && !m.dead && !m.removed).map(|m| m.id).collect()
}

fn inside(t: &Sim, id: i32) -> &'static str {
    t.mobs.list[&id].equipment[slot::BODY].info().name
}

fn at(t: &Sim, id: i32) -> &Mob {
    &t.mobs.list[&id]
}

/// A cube on the ground with a block inside.
fn full(t: &mut Sim, pos: [f64; 3], block: &str) -> i32 {
    let data = format!("{{Size:1,equipment:{{body:{{id:\"minecraft:{block}\",count:1}}}},OnGround:1b,Motion:[0.0d,-0.08d,0.0d]}}");
    let c = t.summon_nbt("sulfur_cube", pos, &nbt(&data)).unwrap();
    run(t, 2);
    c
}

/// A survival player with `held` in the hand.
fn player(t: &mut Sim, pos: [f64; 3], held: ItemStack) -> (i32, tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) {
    let (p, rx) = join(t, pos);
    let pl = t.players.get_mut(&p).unwrap();
    pl.gamemode = 0;
    pl.inv.selected = 0;
    pl.inv.set(0, held);
    (p, rx)
}

#[test]
fn every_archetype_loads_and_every_block_has_at_most_one() {
    let names = crate::data::java_registry("sulfur_cube_archetype");
    assert_eq!(names.len(), 13);
    let mut found = std::collections::BTreeSet::new();
    let mut plain = Vec::new();
    for (i, info) in crate::data::items::ITEMS.iter().enumerate() {
        let tags = names.iter().filter(|n| {
            let tag = format!("sulfur_cube_archetype/{}", n.trim_start_matches("minecraft:"));
            crate::data::items::tags().item(&tag).is_some_and(|t| t.contains(i as u16))
        });
        assert!(tags.count() <= 1, "{} is in one archetype at most", info.name);
        match sulfur::archetype(i as u16) {
            Some(a) => {
                found.insert(a.name);
                assert!(sulfur::swallowable(i as u16), "{} can be swallowed", info.name);
            }
            None if sulfur::swallowable(i as u16) => plain.push(info.name),
            None => {}
        }
    }
    assert_eq!(found.len(), 13, "{found:?}");
    assert!(plain.is_empty(), "blocks without an archetype: {plain:?}");
}

#[test]
fn adults_are_size_two_and_babies_grow_into_them() {
    let mut t = sim("sulfur-size");
    night(&mut t);
    let (p, _rp) = player(&mut t, [3.5, -60.0, 0.5], item("slime_ball", 3));
    let c = t.summon("sulfur_cube", [0.5, -60.0, 0.5]).unwrap();
    let m = at(&t, c);
    assert_eq!((size(m), m.is_baby(), m.max_health(), m.health), (2, false, 8.0, 8.0), "4 health a size");
    assert!((m.width() - 0.98).abs() < 1e-4 && (m.height() - 0.98).abs() < 1e-4);
    // A baby eats slime balls to grow faster, and grows to size 2.
    let b = t.summon_nbt("sulfur_cube", [0.5, -60.0, 4.5], &nbt("{Size:0,Age:-220}")).unwrap();
    assert_eq!((size(at(&t, b)), at(&t, b).is_baby(), at(&t, b).max_health()), (1, true, 4.0));
    t.interact_mob(p, b, 0);
    assert_eq!(t.players[&p].inv.slots[0].count, 2, "it ate one");
    assert_eq!(at(&t, b).baby_age, -200, "a tenth of the time left, in whole seconds");
    run(&mut t, 201);
    let m = at(&t, b);
    assert_eq!((size(m), m.is_baby(), m.health), (2, false, 8.0));
}

#[test]
fn it_swallows_a_block_from_the_hand_and_shears_take_it_out() {
    let mut t = sim("sulfur-swallow");
    night(&mut t);
    let (p, _rp) = player(&mut t, [2.5, -60.0, 0.5], item("oak_planks", 5));
    let c = t.summon_nbt("sulfur_cube", [0.5, -60.0, 0.5], &nbt("{Size:1}")).unwrap();
    run(&mut t, 1);
    assert!(at(&t, c).ai.goals.any_running(), "an empty cube does as it likes");
    t.interact_mob(p, c, 0);
    assert_eq!((t.players[&p].inv.slots[0].count, inside(&t, c)), (4, "oak_planks"));
    run(&mut t, 2);
    let m = at(&t, c);
    assert!(m.ai.goals.is_empty(), "with a block inside it has no will of its own");
    assert_eq!((m.attr(attr::KNOCKBACK_RESISTANCE), m.attr(attr::BOUNCINESS)), (-2.0, 0.8999999761581421), "wood bounces");
    assert!(m.b.requires_persistence(m));
    // The same block again does nothing; another kind pushes it out.
    t.interact_mob(p, c, 0);
    assert_eq!(t.players[&p].inv.slots[0].count, 4);
    t.players.get_mut(&p).unwrap().inv.set(0, item("iron_block", 1));
    t.interact_mob(p, c, 0);
    assert_eq!((inside(&t, c), dropped(&t, "oak_planks")), ("iron_block", 1));
    run(&mut t, 1);
    assert!((at(&t, c).attr(attr::KNOCKBACK_RESISTANCE) - 0.5).abs() < 1e-9, "iron instead of wood");
    // Shears.
    t.players.get_mut(&p).unwrap().inv.set(0, item("shears", 1));
    t.interact_mob(p, c, 0);
    assert_eq!((inside(&t, c), dropped(&t, "iron_block")), ("air", 1));
    assert_eq!(t.players[&p].inv.slots[0].damage(), 1, "worn by one");
    run(&mut t, 2);
    let m = at(&t, c);
    assert_eq!((m.attr(attr::KNOCKBACK_RESISTANCE), m.attr(attr::BOUNCINESS)), (0.0, 0.0));
    assert!(!m.ai.goals.is_empty(), "it hops about again");
}

/// `/item` puts into the body slot what the cube could swallow and what goes there on any mob; a
/// small one takes only blocks. A stand has no place for what is switched off.
#[test]
fn item_replace_goes_by_what_it_swallows() {
    let mut t = sim("cube_item");
    let c = full(&mut t, [0.5, -60.0, 0.5], "sponge");
    let mut put = |what: &str| {
        t.console_command(&format!("item replace entity @e[type=sulfur_cube] armor.body with {what}"), false);
        inside(&t, c)
    };
    assert_eq!((put("wet_sponge"), put("diamond"), put("white_harness"), put("air")), ("wet_sponge", "wet_sponge", "white_harness", "air"));
    t.mobs.list.get_mut(&c).unwrap().set_baby_age(-1000);
    let mut put = |what: &str| {
        t.console_command(&format!("item replace entity @e[type=sulfur_cube] armor.body with {what}"), false);
        inside(&t, c)
    };
    assert_eq!((put("sponge"), put("white_harness")), ("sponge", "sponge"));
    t.console_command("summon armor_stand 3 -60 3 {DisabledSlots:2}", false);
    for (slot, what, takes) in [("feet", "iron_boots", 0), ("legs", "iron_leggings", 1), ("body", "white_harness", 0)] {
        t.console_command(&format!("item replace entity @e[type=armor_stand] armor.{slot} with {what}"), false);
        let there = t.mobs.list.values().filter(|m| m.ty == ty::ARMOR_STAND).flat_map(|m| m.equipment.iter()).filter(|s| s.id == item(what, 1).id).count();
        assert_eq!(there, takes, "{slot}");
    }
}

#[test]
fn it_picks_blocks_off_the_ground_but_not_right_after_shearing() {
    let mut t = sim("sulfur-pickup");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [20.5, -60.0, 0.5], ItemStack::EMPTY);
    let c = t.summon_nbt("sulfur_cube", [0.5, -60.0, 0.5], &nbt("{Size:1,pickup_timer:60}")).unwrap();
    t.spawn_entity([4.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: item("white_wool", 3), pickup_delay: 0 });
    run(&mut t, 50);
    assert_eq!(inside(&t, c), "air", "it leaves blocks alone for a while");
    for _ in 0..600 {
        run(&mut t, 1);
        if inside(&t, c) != "air" {
            break;
        }
    }
    assert_eq!((inside(&t, c), dropped(&t, "white_wool")), ("white_wool", 2), "it hopped there and took one");
}

#[test]
fn a_full_cube_shrugs_blows_off_and_flies() {
    let mut t = sim("sulfur-hit");
    night(&mut t);
    let (p, _rp) = player(&mut t, [2.5, -60.0, 0.5], ItemStack::EMPTY);
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.yaw, pl.snap.pos.pitch) = (90.0, 30.0);
    let c = full(&mut t, [0.5, -60.0, 0.5], "coal_block");
    run(&mut t, 20);
    t.attack_mob(p, c);
    let m = at(&t, c);
    assert_eq!(m.health, 8.0, "no harm done");
    assert!(m.vel[0] < -0.1 && m.vel[2].abs() < 0.02 && m.vel[1] > 0.01, "away from the player, and up: {:?}", m.vel);
    // Things it is not immune to hurt it still.
    t.hurt_mob(c, 3.0, DamageKind::Magic, None);
    assert_eq!(at(&t, c).health, 5.0);
    // An empty one is hurt like anything else.
    let e = t.summon_nbt("sulfur_cube", [0.5, -60.0, 2.5], &nbt("{Size:1,NoAI:1b}")).unwrap();
    t.hurt_mob(e, 3.0, DamageKind::PlayerAttack, Some(p));
    assert_eq!(at(&t, e).health, 5.0);
}

#[test]
fn a_blow_off_the_middle_sends_it_to_the_other_side() {
    // Hit left of its middle (as the player sees it) it goes right.
    let mut ways = Vec::new();
    for yaw in [80.0, 100.0] {
        let mut t = sim("sulfur-spin");
        night(&mut t);
        let (p, _rp) = player(&mut t, [2.5, -60.0, 0.5], ItemStack::EMPTY);
        let pl = t.players.get_mut(&p).unwrap();
        (pl.snap.pos.yaw, pl.snap.pos.pitch) = (yaw, 30.0);
        let c = full(&mut t, [0.5, -60.0, 0.5], "coal_block");
        run(&mut t, 20);
        t.attack_mob(p, c);
        ways.push(at(&t, c).vel[2]);
    }
    // Yaw 80 looks a little south (+z) of west.
    assert!(ways[0] < -0.01 && ways[1] > 0.01, "{ways:?}");
}

#[test]
fn walking_into_it_pushes_it_and_hot_ones_burn() {
    let mut t = sim("sulfur-push");
    night(&mut t);
    let (p, _rp) = player(&mut t, [1.6, -60.0, 0.5], ItemStack::EMPTY);
    let c = full(&mut t, [0.5, -60.0, 0.5], "magma_block");
    let step = |t: &mut Sim| {
        let now = t.tick + 1;
        let pl = t.players.get_mut(&p).unwrap();
        pl.melee.known = [-0.2, 0.0, 0.0];
        pl.melee.known_tick = now;
    };
    step(&mut t);
    run(&mut t, 1);
    let m = at(&t, c);
    assert!(m.vel[0] < -0.1, "rolled away: {:?}", m.vel);
    assert!(t.players[&p].health < 20.0, "and hot");
    // A mob it rolls into burns too.
    let h = full(&mut t, [6.5, -60.0, 8.5], "magma_block");
    let z = t.summon_nbt("zombie", [6.9, -60.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 2);
    assert!(at(&t, z).health < 20.0 && at(&t, h).health == 8.0);
}

#[test]
fn a_cube_full_of_tnt_can_be_lit_and_blows_up() {
    let mut t = sim("sulfur-tnt");
    night(&mut t);
    let (p, mut rp) = player(&mut t, [2.5, -60.0, 0.5], item("flint_and_steel", 1));
    let c = full(&mut t, [0.5, -60.0, 0.5], "tnt");
    assert_eq!(t.interact_text(p, c), "action.interact.creeper", "the touch button");
    // Not while TNT is not allowed to explode.
    t.rules.set("tnt_explodes", 0);
    while rp.try_recv().is_ok() {}
    t.interact_mob(p, c, 0);
    assert!(!sulfur::primed(at(&t, c)));
    let told = std::iter::from_fn(|| rp.try_recv().ok()).any(|e| matches!(&*e, Event::Message { overlay: true, .. }));
    assert!(told, "the player is told why");
    t.rules.set("tnt_explodes", 1);
    t.interact_mob(p, c, 0);
    assert!(sulfur::primed(at(&t, c)));
    assert_eq!((t.players[&p].inv.slots[0].damage(), t.interact_text(p, c)), (1, ""));
    // Lit, it takes nothing and gives nothing, and cannot be hurt.
    t.players.get_mut(&p).unwrap().inv.set(0, item("shears", 1));
    t.interact_mob(p, c, 0);
    assert_eq!(inside(&t, c), "tnt");
    t.hurt_mob(c, 100.0, DamageKind::Magic, None);
    assert_eq!(at(&t, c).health, 8.0);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.console_command("effect give @e[type=sulfur_cube] oozing", false);
    run(&mut t, 119);
    assert!(cubes(&t).contains(&c), "not yet");
    assert_ne!(t.world.get_block(0, -61, 0), 0);
    run(&mut t, 1);
    assert!(cubes(&t).is_empty(), "gone, and no small ones");
    assert_eq!(t.world.get_block(0, -61, 0), 0, "with a hole in the ground");
    let slimes = t.mobs.list.values().filter(|m| m.ty == crate::game::mob::types_gen::id::SLIME).count();
    assert_eq!(slimes, 2, "its effects act as if it had been killed");
}

#[test]
fn redstone_fire_and_other_blasts_light_the_fuse() {
    let mut t = sim("sulfur-prime");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [20.5, -60.0, 0.5], ItemStack::EMPTY);
    let c = full(&mut t, [0.5, -60.0, 0.5], "tnt");
    run(&mut t, 5);
    assert!(!sulfur::primed(at(&t, c)));
    put(&mut t, [1, -60, 0], "redstone_block");
    run(&mut t, 1);
    assert!(sulfur::primed(at(&t, c)), "a powered block");
    // Fire takes the whole fuse, a blast a short one.
    let f = full(&mut t, [8.5, -60.0, 8.5], "tnt");
    t.hurt_mob(f, 1.0, DamageKind::InFire, None);
    assert_eq!(at(&t, f).data.snapshot().lifetime, 120);
    let b = full(&mut t, [-8.5, -60.0, 8.5], "tnt");
    t.hurt_mob(b, 1.0, DamageKind::Explosion, None);
    assert!((15..45).contains(&at(&t, b).data.snapshot().lifetime));
    // Other blocks do not care.
    let o = full(&mut t, [-8.5, -60.0, -8.5], "oak_planks");
    t.hurt_mob(o, 1.0, DamageKind::Explosion, None);
    assert!(!sulfur::primed(at(&t, o)) && at(&t, o).health == 8.0);
}

#[test]
fn some_blocks_float() {
    let mut t = sim("sulfur-float");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [20.5, -60.0, 0.5], ItemStack::EMPTY);
    for (x, z) in [(0, 0), (8, 0)] {
        for dx in -1..=1 {
            for dz in -1..=1 {
                for y in -60..=-56 {
                    let edge = dx != 0 || dz != 0;
                    put(&mut t, [x + dx, y, z + dz], if edge { "glass" } else { "water" });
                }
            }
        }
    }
    let wood = full(&mut t, [0.5, -59.5, 0.5], "oak_planks");
    let iron = full(&mut t, [8.5, -57.5, 0.5], "iron_block");
    run(&mut t, 300);
    assert!(at(&t, wood).pos[1] > -56.0, "wood comes up: {}", at(&t, wood).pos[1]);
    assert!(at(&t, iron).pos[1] < -59.9, "iron sinks: {}", at(&t, iron).pos[1]);
    assert_eq!(at(&t, iron).health, 8.0, "and does not drown");
}

#[test]
fn a_dead_adult_splits_into_two_babies_and_drops_its_block() {
    let mut t = sim("sulfur-split");
    night(&mut t);
    let (p, _rp) = player(&mut t, [6.5, -60.0, 0.5], ItemStack::EMPTY);
    let c = t.summon_nbt("sulfur_cube", [0.5, -60.0, 0.5], &nbt("{Size:1}")).unwrap();
    run(&mut t, 1);
    t.with_mob(c, |m, cx| sulfur::swallow(m, cx, &item("oak_planks", 9)));
    run(&mut t, 1);
    t.hurt_mob(c, 100.0, DamageKind::Magic, Some(p));
    run(&mut t, 21);
    let small = cubes(&t);
    assert_eq!(small.len(), 2);
    for id in small {
        let m = at(&t, id);
        assert_eq!((size(m), m.is_baby(), m.health), (1, true, 4.0));
        assert!(m.equipment[slot::BODY].is_empty());
    }
    assert_eq!(dropped(&t, "oak_planks"), 1);
}

#[test]
fn dispensers_feed_light_and_shear_it() {
    let mut t = sim("sulfur-dispenser");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [20.5, -60.0, 0.5], ItemStack::EMPTY);
    let c = t.summon_nbt("sulfur_cube", [0.5, -60.0, 0.5], &nbt("{Size:1,NoAI:1b}")).unwrap();
    run(&mut t, 1);
    let helmet = crate::game::mob::gear::dispenser_slot(at(&t, c), &item("iron_helmet", 1));
    assert_eq!(helmet, None, "it wears nothing, though it picks things up");
    let mut stack = item("tnt", 3);
    assert!(t.dispense_into_cube([0, -60, 0], &mut stack));
    assert_eq!((stack.count, inside(&t, c)), (2, "tnt"));
    assert!(!t.dispense_into_cube([0, -60, 0], &mut stack), "it has one");
    run(&mut t, 1);
    assert!(t.dispenser_shears([0, -60, 0], &crate::game::item::ItemStack::EMPTY));
    assert_eq!((inside(&t, c), dropped(&t, "tnt")), ("air", 1));
    run(&mut t, 1);
    assert!(!t.dispense_ignites_cube([0, -60, 0]), "nothing to light");
    assert!(t.dispense_into_cube([0, -60, 0], &mut stack));
    run(&mut t, 1);
    assert!(t.dispense_ignites_cube([0, -60, 0]));
    assert!(sulfur::primed(at(&t, c)));
    assert!(!t.dispenser_shears([0, -60, 0], &crate::game::item::ItemStack::EMPTY), "too late");
}

#[test]
fn what_is_inside_and_the_fuse_are_saved() {
    let mut t = sim("sulfur-save");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [20.5, -60.0, 0.5], ItemStack::EMPTY);
    let c = full(&mut t, [0.5, -60.0, 0.5], "tnt");
    t.with_mob(c, |m, cx| sulfur::prime(m, cx, false));
    run(&mut t, 20);
    let saved = crate::game::mob::save::save(at(&t, c));
    assert_eq!((saved.int("fuse"), saved.int("Size")), (Some(100), Some(1)));
    t.mobs.list.get_mut(&c).unwrap().removed = true;
    run(&mut t, 1);
    let n = t.summon_nbt("sulfur_cube", [8.5, -60.0, 8.5], &saved).unwrap();
    run(&mut t, 2);
    let m = at(&t, n);
    assert_eq!((inside(&t, n), m.data.snapshot().lifetime), ("tnt", 98));
    assert!(m.ai.goals.is_empty() && m.attr(attr::BOUNCINESS) == 0.5);
}

fn component<'a>(s: &'a ItemStack, name: &str) -> &'a crate::nbt::Compound {
    s.component(name).and_then(|t| t.as_compound()).unwrap()
}

#[test]
fn an_empty_bucket_catches_a_cube_with_its_block() {
    let mut t = sim("cube_bucket");
    night(&mut t);
    let (p, mut rx) = player(&mut t, [2.5, -60.0, 0.5], item("bucket", 1));
    let c = full(&mut t, [0.5, -60.0, 0.5], "tnt");
    t.mobs.list.get_mut(&c).unwrap().set_health(3.0);
    // A water bucket is not what catches it.
    t.players.get_mut(&p).unwrap().inv.set(0, item("water_bucket", 1));
    t.interact_mob(p, c, 0);
    run(&mut t, 1);
    assert_eq!(cubes(&t), [c]);
    t.players.get_mut(&p).unwrap().inv.set(0, item("bucket", 1));
    while rx.try_recv().is_ok() {}
    t.interact_mob(p, c, 0);
    run(&mut t, 1);
    assert!(cubes(&t).is_empty(), "caught");
    assert!(super::water_mob_tests::sounds(&mut rx).contains(&"item.bucket.fill_sulfur_cube"));
    let bucket = t.players[&p].inv.held().clone();
    assert_eq!(bucket.info().name, "sulfur_cube_bucket");
    assert_eq!(component(&bucket, "sulfur_cube_content").str("id"), Some("minecraft:tnt"));
    assert_eq!(component(&bucket, "bucket_entity_data").int("age"), Some(0));
    // Out again where the player looks: nothing is poured out with it.
    let pos = &mut t.players.get_mut(&p).unwrap().snap.pos;
    (pos.yaw, pos.pitch) = (-90.0, 35.0);
    t.use_item(p, 0);
    assert_eq!(t.players[&p].inv.held().info().name, "bucket");
    assert!(!super::water_mob_tests::sounds(&mut rx).contains(&"item.bucket.empty_sulfur_cube"), "the player's own game plays it");
    run(&mut t, 2);
    let out = cubes(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(t.bs([4, -60, 0]), st("air", &[]));
    assert!((at(&t, out[0]).pos[0] - 4.5).abs() < 0.2, "{:?}", at(&t, out[0]).pos);
    assert_eq!((inside(&t, out[0]), size(at(&t, out[0])), at(&t, out[0]).health), ("tnt", 2, 3.0));
    assert!(sulfur::can_explode(at(&t, out[0])), "the block works as before");
    assert!(at(&t, out[0]).data.bool(meta::SULFUR_CUBE_FROM_BUCKET));
    // Lit ones and babies stay where they are.
    t.players.get_mut(&p).unwrap().inv.set(0, item("flint_and_steel", 1));
    t.interact_mob(p, out[0], 0);
    assert!(sulfur::primed(at(&t, out[0])));
    let baby = t.summon_nbt("sulfur_cube", [0.5, -60.0, 3.5], &nbt("{Size:0,Age:-24000}")).unwrap();
    for id in [out[0], baby] {
        t.players.get_mut(&p).unwrap().inv.set(0, item("bucket", 1));
        t.interact_mob(p, id, 0);
        assert_eq!(t.players[&p].inv.held().info().name, "bucket");
    }
}

#[test]
fn a_dispenser_empties_a_cube_bucket_and_a_bucket_may_hold_a_baby() {
    let mut t = sim("cube_bucket_disp");
    night(&mut t);
    let _p = player(&mut t, [0.5, -60.0, 12.5], ItemStack::EMPTY);
    let mut b = item("sulfur_cube_bucket", 1);
    b.set_component("sulfur_cube_content", crate::nbt::Tag::String("minecraft:blue_ice".into()));
    t.pour_out_mob("sulfur_cube", &b, [0, -60, 0], None);
    run(&mut t, 1);
    let c = cubes(&t)[0];
    assert_eq!(inside(&t, c), "blue_ice");
    let mut b = item("sulfur_cube_bucket", 1);
    b.set_component("bucket_entity_data", crate::nbt::Tag::Compound(nbt("{age:-300,age_locked:1b}")));
    t.pour_out_mob("sulfur_cube", &b, [5, -60, 0], None);
    let baby = *cubes(&t).iter().max().unwrap();
    assert!(at(&t, baby).is_baby() && at(&t, baby).data.bool(meta::AGEABLE_MOB_AGE_LOCKED));
}

#[test]
fn blue_ice_inside_freezes_the_water_around() {
    let mut t = sim("cube_cold");
    night(&mut t);
    // Mobs only tick near a player.
    let _p = player(&mut t, [0.5, -60.0, 12.5], ItemStack::EMPTY);
    // A pond one deep under y -60, with a stone path along x.
    for x in -6..=10 {
        for z in -5..=5 {
            t.set_block(x, -61, z, if z == 0 { st("stone", &[]) } else { st("water", &[("level", "0")]) }, false);
        }
    }
    let frozen = |t: &Sim, x: i32, z: i32| crate::data::blocks::registry().block_of(t.bs([x, -61, z])).name == "frosted_ice";
    let plain = full(&mut t, [-3.5, -60.0, 0.5], "ice");
    run(&mut t, 3);
    assert!(!frozen(&t, -4, 1), "only blue ice is that cold");
    t.mobs.list.remove(&plain);
    let c = full(&mut t, [0.5, -60.0, 0.5], "blue_ice");
    run(&mut t, 3);
    assert!(frozen(&t, 0, 1) && frozen(&t, 0, 2) && frozen(&t, 1, -2));
    assert!(!frozen(&t, 0, 3) && !frozen(&t, 2, 3), "less than three blocks away");
    assert!(!frozen(&t, 5, 1));
    // It goes with the cube, and without griefing nothing freezes.
    t.mobs.list.get_mut(&c).unwrap().pos = [5.5, -60.0, 0.5];
    t.rules.set("mob_griefing", 0);
    run(&mut t, 1);
    assert!(!frozen(&t, 5, 1));
    t.rules.set("mob_griefing", 1);
    t.mobs.list.get_mut(&c).unwrap().pos = [6.5, -60.0, 0.5];
    run(&mut t, 1);
    assert!(frozen(&t, 6, 1));
}

/// Archetypes of a data pack: two for one block, effects on the ground the cube comes to, an
/// attribute as long as it stands on something, sounds spelled out, harm of a random size.
#[test]
fn a_packs_archetypes() {
    use super::commands::start_packs::{check, own_process, read};
    use serde_json::json;
    let Some(dir) = own_process(module_path!(), "a_packs_archetypes") else { return };
    let kind = |more: serde_json::Value| {
        let mut v = json!({
            "attribute_modifiers": [], "knockback_modifiers": {"horizontal_power": 1, "vertical_power": 1},
            "sound_settings": {"push_sound_impulse_threshold": 0.5, "push_sound_cooldown": 1}
        });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let modifier = |id: &str| json!([{"attribute": "scale", "id": id, "amount": 0.25, "operation": "add_value"}]);
    let on = |block: &str| json!({"type": "entity_properties", "entity": "this", "predicate": {"stepping_on": {"block": {"blocks": block}}}});
    let one = kind(json!({
        "items": "sponge", "attribute_modifiers": modifier("t:one"), "explosion": {"power": 2, "causes_fire": false, "fuse": 50},
        "location_based_effects": [
            {"effect": {"type": "replace_block", "offset": [0, -1, 0], "block_state": {"type": "simple", "state": "gold_block"}}, "requirements": on("grass_block")},
            {"effect": {"type": "attribute", "id": "t:gold", "attribute": "armor", "amount": 7, "operation": "add_value"}, "requirements": on("gold_block")}
        ]
    }));
    let two = kind(json!({
        "items": ["sponge", "wet_sponge"], "attribute_modifiers": modifier("t:two"), "buoyant": true,
        "contact_damage": {"damage_type": "cactus", "amount": {"type": "uniform", "min_inclusive": 2, "max_exclusive": 3}, "attribute_to_source": false},
        "sound_settings": {"hit_sound": {"sound_id": "t:hit"}, "push_sound_impulse_threshold": 0.5, "push_sound_cooldown": 1}
    }));
    let root = dir.join("datapacks/p");
    for (name, v) in [("one", one), ("two", two)] {
        let p = root.join(format!("data/t/sulfur_cube_archetype/{name}.json"));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, v.to_string()).unwrap();
    }
    std::fs::write(root.join("pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
    read(&dir, None).unwrap();
    check().unwrap();
    let names = crate::data::java_registry("sulfur_cube_archetype");
    assert!(names.contains(&"t:one"), "{names:?}");
    let of = |name: &str| sulfur::archetype(item(name, 1).id).map(|a| a.name);
    assert_eq!((of("sponge"), of("wet_sponge"), of("stone").is_some()), (Some("t:two"), Some("t:two"), true));
    let mut t = sim("packs_archetypes");
    night(&mut t);
    let (_p, _rp) = player(&mut t, [8.5, -60.0, 8.5], ItemStack::EMPTY);
    let c = full(&mut t, [0.5, -60.0, 0.5], "sponge");
    let scale = |t: &Sim, c: i32| at(t, c).attrs.get(attr::SCALE);
    let below = |t: &Sim, x: i32| crate::data::blocks::registry().block_of(t.world.get_block(x, -61, 0)).name;
    assert_eq!((scale(&t, c), below(&t, 0)), (1.5, "gold_block"), "both kinds' modifiers, and gold where it stands");
    let a = sulfur::archetype(at(&t, c).equipment[slot::BODY].id).unwrap();
    assert!(a.buoyant && sulfur::can_explode(at(&t, c)));
    // The second effect is asked when the first has laid its gold.
    assert_eq!(at(&t, c).attrs.get(attr::ARMOR), 7.0);
    // Another block of ground: gold there too.
    for x in [1.5, 0.5] {
        t.console_command(&format!("tp @e[type=sulfur_cube] {x} -60 0.5"), false);
        run(&mut t, 2);
    }
    assert_eq!((below(&t, 1), at(&t, c).attrs.get(attr::ARMOR)), ("gold_block", 7.0));
    // The other block is of the second kind alone, and what the first did ends.
    t.console_command("item replace entity @e[type=sulfur_cube] armor.body with wet_sponge", false);
    run(&mut t, 3);
    assert_eq!((scale(&t, c), at(&t, c).attrs.get(attr::ARMOR), sulfur::can_explode(at(&t, c))), (1.25, 0.0, false));
}
