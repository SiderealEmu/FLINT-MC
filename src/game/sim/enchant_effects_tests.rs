//! Thorns, Frost Walker, Soul Speed (enchant_effects.rs) and cracking ice (ice.rs).

use super::environment_tests::join;
use super::interact_tests::{Rx, block, drain, give, level_events, sounds, survival};
use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::*;
use super::*;
use crate::game::attribute as attr;
use crate::game::mob::types_gen::id as ty;

fn name(state: u16) -> &'static str {
    registry().block_of(state).name
}

fn enchanted(item: &str, name: &str, level: i32) -> item::ItemStack {
    let mut s = stack(item, 1);
    crate::game::enchant::write(&mut s, "enchantments", &[(crate::game::enchant::by_key(name).unwrap().id, level)]);
    s
}

fn wear(s: &mut Sim, id: i32, slot: usize, item: item::ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(slot, item);
    p.dress();
}

fn walk(s: &mut Sim, id: i32, to: [f64; 3], on_ground: bool) {
    let p = s.players.get_mut(&id).unwrap();
    p.melee.known = [to[0] - p.snap.pos.x, 0.0, to[2] - p.snap.pos.z];
    (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z, p.snap.pos.on_ground) = (to[0], to[1], to[2], on_ground);
    p.melee.grounded = on_ground;
    s.players.get_mut(&id).unwrap().melee.known_tick = s.tick;
    s.boots_tick(id);
}

fn fill(s: &mut Sim, y: i32, r: i32, state: u16) {
    for x in -r..=r {
        for z in -r..=r {
            s.set_block_flags([x, y, z], state, fl::CLIENTS);
        }
    }
}

fn two(name: &str) -> (TestSim, i32, i32, Rx, Rx) {
    let mut s = sim(name);
    let (a, arx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (v, vrx) = join(&mut s, [0.5, -60.0, 2.5]);
    survival(&mut s, a);
    survival(&mut s, v);
    (s, a, v, arx, vrx)
}

#[test]
fn thorns_strike_back_at_whoever_hits() {
    let (mut s, a, v, mut arx, _vrx) = two("thorns");
    // Level 7 always strikes (0.15 a level).
    wear(&mut s, v, inventory::CHEST, enchanted("iron_chestplate", "thorns", 7));
    drain(&mut arx);
    assert!(s.hurt(v, 2.0, DamageKind::PlayerAttack, Some(a), 0.0));
    let lost = 20.0 - s.players[&a].health;
    assert!((1.0..=5.0).contains(&lost), "{lost}");
    assert!(drain(&mut arx).iter().any(|e| matches!(**e, Event::LevelSound { name: "thorns", .. })));
    // Two points for striking, one for the blow itself.
    assert_eq!(s.players[&v].inv.slots[inventory::CHEST].damage(), 3);
    // Falling, or a blow that does nothing, strikes nobody.
    let health = s.players[&a].health;
    s.players.get_mut(&a).unwrap().invulnerable = 0;
    assert!(!s.hurt(v, 1.0, DamageKind::PlayerAttack, Some(a), 0.0));
    s.players.get_mut(&v).unwrap().invulnerable = 0;
    s.hurt(v, 1.0, DamageKind::Magic, Some(a), 0.0);
    assert_eq!(s.players[&a].health, health);
    // Two who both wear them do not go on for ever.
    wear(&mut s, a, inventory::CHEST, enchanted("iron_chestplate", "thorns", 7));
    for id in [a, v] {
        let p = s.players.get_mut(&id).unwrap();
        (p.invulnerable, p.health) = (0, 20.0);
    }
    s.hurt(v, 1.0, DamageKind::PlayerAttack, Some(a), 0.0);
    assert!(s.players[&v].health > 18.9);
}

#[test]
fn thorns_on_mobs_and_against_mobs() {
    let (mut s, a, _, _arx, _vrx) = two("thorns_mobs");
    let z = s.spawn_mob(ty::ZOMBIE, [0.5, -60.0, 1.5], mob::SpawnReason::Command, None);
    let m = s.mobs.list.get_mut(&z).unwrap();
    m.equipment = Default::default();
    m.equipment[mob::slot::CHEST] = enchanted("iron_chestplate", "thorns", 7);
    assert!(s.hurt_mob(z, 1.0, DamageKind::PlayerAttack, Some(a)));
    assert!(s.players[&a].health < 20.0);
    assert!(s.mobs.list[&z].equipment[mob::slot::CHEST].damage() >= 2);
    let cow = s.spawn_mob(ty::COW, [0.5, -60.0, 1.5], mob::SpawnReason::Command, None);
    wear(&mut s, a, inventory::FEET, enchanted("iron_boots", "thorns", 7));
    s.players.get_mut(&a).unwrap().invulnerable = 0;
    let before = s.mobs.list[&cow].health;
    s.hurt(a, 1.0, DamageKind::MobAttack, Some(cow), 0.0);
    assert!(s.mobs.list[&cow].health < before);
}

#[test]
fn bane_of_arthropods_slows_spiders() {
    let (mut s, a, _, _arx, _vrx) = two("bane");
    let hit = |s: &mut Sim, kind| {
        let m = s.spawn_mob(kind, [0.5, -60.0, 2.0], mob::SpawnReason::Command, None);
        s.players.get_mut(&a).unwrap().attack_ticker = 1000;
        s.attack(a, m);
        s.mobs.list[&m].effects.iter().find(|e| e.id == crate::game::effect::SLOWNESS).map(|e| (e.amplifier, e.duration))
    };
    wear(&mut s, a, 0, enchanted("wooden_sword", "bane_of_arthropods", 5));
    let (amplifier, duration) = hit(&mut s, ty::SPIDER).expect("slowed");
    assert!(amplifier == 3 && (30..=70).contains(&duration), "{amplifier} {duration}");
    assert_eq!(hit(&mut s, ty::COW), None);
}

#[test]
fn frost_walkers_freeze_still_water() {
    let (mut s, a, _, _arx, _vrx) = two("frost_walker");
    fill(&mut s, -50, 8, st("water", &[("level", "0")]));
    fill(&mut s, -51, 8, st("stone", &[]));
    s.set_block_flags([1, -50, 0], st("stone", &[]), fl::CLIENTS);
    s.set_block_flags([0, -50, 3], st("water", &[("level", "3")]), fl::CLIENTS);
    s.set_block_flags([0, -49, 2], st("stone", &[]), fl::CLIENTS);
    let ice = |s: &Sim| (-8..=8).flat_map(|x| (-8..=8).map(move |z| [x, -50, z])).filter(|&p| name(s.bs(p)) == "frosted_ice").count();
    walk(&mut s, a, [0.5, -49.0, 0.5], true);
    assert_eq!(ice(&s), 0, "no boots");
    wear(&mut s, a, inventory::FEET, enchanted("iron_boots", "frost_walker", 2));
    walk(&mut s, a, [0.5, -49.0, 0.5], false);
    assert_eq!(ice(&s), 0, "in the air");
    walk(&mut s, a, [1.5, -49.0, 0.5], true);
    // Radius 4: 45 blocks nearer than that, without the stone, the flowing and the covered.
    assert_eq!(ice(&s), 42);
    assert_eq!((block(&s, [0, -50, 2]), block(&s, [1, -50, 3])), ("water[level=0]".into(), "frosted_ice[age=0]".into()));
    assert!(s.has_block_tick([1, -50, 3], kind::block(s.bs([1, -50, 3]))));
}

#[test]
fn frosted_ice_melts_and_takes_its_neighbours_along() {
    let mut s = sim("frosted_ice");
    fill(&mut s, -50, 2, st("frosted_ice", &[("age", "0")]));
    fill(&mut s, -51, 2, st("stone", &[]));
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    s.run(59);
    assert_eq!(block(&s, [0, -50, 0]), "frosted_ice[age=0]");
    s.run(1500);
    for p in [[0, -50, 0], [2, -50, 2]] {
        assert_eq!(name(s.bs(p)), "water");
    }
    // One left alone goes when the last beside it goes.
    fill(&mut s, -50, 3, st("stone", &[]));
    for x in 0..2 {
        s.set_block_flags([x, -50, 0], st("frosted_ice", &[("age", "0")]), fl::CLIENTS);
    }
    s.set_block_flags([0, -50, 0], st("stone", &[]), fl::ALL);
    s.run(1);
    assert_eq!(name(s.bs([1, -50, 0])), "water");
}

#[test]
fn brittle_ice_cracks_under_a_weight() {
    let (mut s, a, _, mut arx, _vrx) = two("brittle_ice");
    fill(&mut s, -50, 1, st("brittle_ice", &[("age", "0")]));
    drain(&mut arx);
    let p = [0, -50, 0];
    s.brittle_ice_step(p, a);
    let evs = drain(&mut arx);
    assert!(sounds(&evs).contains(&"block.brittle_ice.crack"));
    assert_eq!(level_events(&evs), [(2014, st("brittle_ice", &[("age", "0")]) as i32)]);
    s.brittle_ice_step(p, a);
    assert_eq!(block(&s, p), "brittle_ice[age=1]", "a pause between two cracks");
    for _ in 0..3 {
        s.run(24);
        s.brittle_ice_step(p, a);
    }
    // Gone, and those beside it have a crack.
    assert_eq!(name(s.bs(p)), "air");
    assert_eq!((block(&s, [1, -50, 0]), block(&s, [1, -50, 1])), ("brittle_ice[age=1]".into(), "brittle_ice[age=0]".into()));
}

#[test]
fn soul_speed_runs_on_soul_blocks_only() {
    let (mut s, a, _, mut arx, _vrx) = two("soul_speed");
    fill(&mut s, -50, 3, st("soul_soil", &[]));
    s.set_block_flags([3, -50, 0], st("stone", &[]), fl::CLIENTS);
    let speed = |s: &Sim| s.players[&a].attrs.iter().find(|x| x.id == attr::MOVEMENT_SPEED).unwrap().value();
    let plain = speed(&s);
    walk(&mut s, a, [0.5, -49.0, 0.5], true);
    assert_eq!(speed(&s), plain, "no boots");
    wear(&mut s, a, inventory::FEET, enchanted("iron_boots", "soul_speed", 3));
    walk(&mut s, a, [1.5, -49.0, 0.5], true);
    assert!((speed(&s) - plain - 0.0615).abs() < 1e-6);
    walk(&mut s, a, [2.5, -48.0, 0.5], false);
    assert!(speed(&s) > plain, "a jump keeps it");
    walk(&mut s, a, [3.5, -49.0, 0.5], true);
    assert_eq!(speed(&s), plain, "stone ends it");
    // Souls rise every fifth tick.
    drain(&mut arx);
    for i in 0..400 {
        s.players.get_mut(&a).unwrap().age += 1;
        walk(&mut s, a, [0.5 + (i % 2) as f64 * 0.1, -49.0, 0.5], true);
    }
    let evs = drain(&mut arx);
    assert_eq!(evs.iter().filter(|e| matches!(***e, Event::Cmd(_))).count(), 80);
    assert!((10..50).contains(&sounds(&evs).iter().filter(|n| **n == "particle.soul_escape").count()));
    // Taking the boots off ends it.
    wear(&mut s, a, inventory::FEET, item::ItemStack::EMPTY);
    walk(&mut s, a, [0.5, -49.0, 0.5], true);
    assert_eq!(speed(&s), plain);
}

#[test]
fn mobs_wear_the_boots_too() {
    let mut s = sim("mob_boots");
    fill(&mut s, -50, 4, st("soul_sand", &[]));
    // With data, so that it is no baby that comes riding a chicken.
    let z = s.summon_nbt("zombie", [0.5, -49.0, 0.5], &crate::nbt::Compound::of(vec![("IsBaby".into(), crate::nbt::Tag::Byte(0))])).unwrap();
    let speed = |s: &Sim| s.mobs.list[&z].attrs.get(attr::MOVEMENT_SPEED);
    let plain = speed(&s);
    let m = s.mobs.list.get_mut(&z).unwrap();
    m.equipment[mob::slot::FEET] = enchanted("iron_boots", "soul_speed", 1);
    m.on_ground = true;
    s.mob_boots(z);
    assert!(speed(&s) > plain);
    mob::combat::refresh_equipment(s.mobs.list.get_mut(&z).unwrap());
    assert!(speed(&s) > plain, "a scratch on the boots");
    fill(&mut s, -50, 4, st("water", &[("level", "0")]));
    let m = s.mobs.list.get_mut(&z).unwrap();
    m.equipment[mob::slot::FEET] = enchanted("iron_boots", "frost_walker", 1);
    m.pos[0] = 1.5;
    s.mob_boots(z);
    assert_eq!(name(s.bs([1, -50, 0])), "frosted_ice");
}

#[test]
fn blocks_do_not_go_inside_mobs_and_vehicles() {
    let (mut s, a, _, _arx, _vrx) = two("obstructed");
    give(&mut s, a, "stone", 10);
    for (kind, blocks) in [(ty::COW, true), (ty::OAK_BOAT, true), (ty::END_CRYSTAL, true), (ty::ITEM_FRAME, false)] {
        let m = s.spawn_mob(kind, [2.5, -60.0, 0.5], mob::SpawnReason::Command, None);
        assert_eq!(s.obstructed([2, -60, 0], st("stone", &[])), blocks, "{kind}");
        assert!(!s.obstructed([2, -60, 0], st("torch", &[])), "nothing to bump into");
        s.mobs.list.remove(&m);
    }
    assert!(s.obstructed([0, -60, 0], st("stone", &[])), "a player");
}
