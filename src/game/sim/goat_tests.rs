//! Goats (mob/kinds/goat.rs, mob/brain/ram.rs) on the flat test world.

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::water_mob_tests::{calm, held, hold, nbt, of_type, run, sounds};
use super::*;
use crate::game::mob::brain::{Activity, Mem};
use crate::game::mob::data::pose;
use crate::game::mob::kinds::goat;
use crate::game::mob::types_gen::{id as ty, meta};

/// A goat's saved brain with these cooldowns.
fn cooldowns(ram: i32, jump: i32) -> String {
    format!(
        "OnGround:1b,PersistenceRequired:1b,Brain:{{memories:{{\"minecraft:ram_cooldown_ticks\":{{value:{ram}}},\"minecraft:long_jump_cooling_down\":{{value:{jump}}}}}}}"
    )
}

fn goat_at(t: &mut Sim, at: [f64; 3], more: &str) -> i32 {
    t.summon_nbt("goat", at, &nbt(&format!("{{{more}}}"))).unwrap()
}

fn lying(t: &Sim) -> Vec<ItemStack> {
    t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.clone()) } else { None }).collect()
}

#[test]
fn a_goat_rams_a_cow() {
    let mut t = sim("goat-ram");
    calm(&mut t);
    let (_p, mut rp) = join(&mut t, [0.5, -50.0, 8.5]);
    let cow = t.summon_nbt("cow", [6.5, -60.0, 0.5], &nbt("{OnGround:1b,PersistenceRequired:1b}")).unwrap();
    let g = goat_at(&mut t, [0.5, -60.0, 0.5], &cooldowns(5, 100000));
    let (mut hit, mut lowered) = (false, false);
    for _ in 0..4000 {
        // The cow stands and stares.
        if !hit {
            let c = t.mobs.list.get_mut(&cow).unwrap();
            c.pos = [6.5, -60.0, 0.5];
            c.vel = [0.0, -0.08, 0.0];
            // After a ram that missed it does not rest for long.
            let mind = &mut t.mobs.list.get_mut(&g).unwrap().ai.mind;
            if mind.int(Mem::RamCooldownTicks).is_some_and(|n| n > 40) {
                mind.set(Mem::RamCooldownTicks, crate::game::mob::brain::Val::Int(40));
            }
        }
        let before = t.mobs.list[&g].ai.mind.has(Mem::RamTarget);
        lowered |= t.mobs.list[&g].data.snapshot().charge != 0;
        run(&mut t, 1);
        if t.mobs.list[&cow].health < 10.0 {
            hit = true;
            assert!(before && lowered, "it lowered its head and charged");
            break;
        }
    }
    assert!(hit, "{:?}", t.mobs.list[&g].ai.mind.activity());
    let c = &t.mobs.list[&cow];
    assert_eq!(c.health, 8.0);
    let flung = (c.vel[0].powi(2) + c.vel[2].powi(2)).sqrt();
    assert!(flung > 0.7, "{flung}");
    assert!(c.last_hurt_by_mob.is_none(), "a ram angers nobody");
    let m = &t.mobs.list[&g];
    assert!((600..=6000).contains(&m.ai.mind.int(Mem::RamCooldownTicks).unwrap()));
    assert_eq!(m.ai.mind.activity(), Some(Activity::Idle));
    let heard = sounds(&mut rp);
    assert!(heard.contains(&"entity.goat.prepare_ram") && heard.contains(&"entity.goat.ram_impact"), "{heard:?}");
}

#[test]
fn a_goat_loses_its_horns_to_a_wall() {
    let mut t = sim("goat-horn");
    calm(&mut t);
    let (_p, mut rp) = join(&mut t, [0.5, -50.0, 8.5]);
    for z in -6..=6 {
        for y in -60..-57 {
            t.set_block(7, y, z, st("stone", &[]), false);
        }
    }
    // A lane of glass, which leaves only one way to take a run-up.
    for y in -60..-57 {
        for x in -2..=6 {
            t.set_block(x, y, -2, st("glass", &[]), false);
            t.set_block(x, y, 2, st("glass", &[]), false);
        }
        for z in -2..=2 {
            t.set_block(-3, y, z, st("glass", &[]), false);
        }
    }
    let g = goat_at(&mut t, [0.5, -60.0, 0.5], &cooldowns(5, 100000));
    let want = goat::horn(&t.mobs.list[&g]);
    let instrument = want.component("instrument").and_then(crate::nbt::Tag::as_str).unwrap_or("minecraft:ponder_goat_horn").to_string();
    assert!(["ponder", "sing", "seek", "feel"].iter().any(|h| instrument == format!("minecraft:{h}_goat_horn")), "{instrument}");
    for horns in [1, 0] {
        // A cow that jumps out of the way at the last moment.
        let cow = t.summon_nbt("cow", [6.5, -60.0, 0.5], &nbt("{OnGround:1b,PersistenceRequired:1b}")).unwrap();
        let mut dropped = Vec::new();
        for _ in 0..6000 {
            let away = t.mobs.list[&g].ai.mind.has(Mem::RamTarget);
            let c = t.mobs.list.get_mut(&cow).unwrap();
            c.pos = [6.5, if away { -50.0 } else { -60.0 }, 0.5];
            c.vel = [0.0, -0.08, 0.0];
            c.health = 10.0;
            run(&mut t, 1);
            dropped = lying(&t);
            if !dropped.is_empty() {
                break;
            }
            if t.mobs.list[&g].ai.mind.int(Mem::RamCooldownTicks).is_some_and(|n| n > 20) {
                // It ran past, or found no way there: once more.
                t.mobs.list.get_mut(&g).unwrap().ai.mind.set(Mem::RamCooldownTicks, mob::brain::Val::Int(5));
            }
        }
        assert_eq!(dropped.len(), 1, "{:?}", t.mobs.list[&g].pos);
        assert_eq!(dropped[0].component("instrument"), want.component("instrument"));
        let m = &t.mobs.list[&g];
        assert_eq!(m.data.bool(meta::GOAT_HAS_LEFT_HORN) as i32 + m.data.bool(meta::GOAT_HAS_RIGHT_HORN) as i32, horns);
        assert!(sounds(&mut rp).contains(&"entity.goat.horn_break"));
        t.entities.clear();
        t.mobs.list.get_mut(&cow).unwrap().removed = true;
        run(&mut t, 1);
    }
}

#[test]
fn goats_leap_and_land_softly() {
    let mut t = sim("goat-leap");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [0.5, -50.0, 8.5]);
    // A pen three blocks high whose walls are the only way out.
    for x in -3..=3 {
        for z in -3..=3 {
            if i32::max(i32::abs(x), i32::abs(z)) == 3 {
                for y in -60..-57 {
                    t.set_block(x, y, z, st("stone", &[]), false);
                }
            }
        }
    }
    let g = goat_at(&mut t, [0.5, -60.0, 0.5], &cooldowns(100000, 5));
    let out = |p: [f64; 3]| p[1] > -59.0 || p[0].abs().max((p[2] - 0.5).abs()) > 3.0;
    let mut leapt = false;
    for _ in 0..6000 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&g).unwrap();
        if m.pose() == pose::LONG_JUMPING {
            assert!((m.height() - 1.3 * 0.7).abs() < 1.0e-4);
            leapt = true;
        } else if leapt && m.on_ground {
            if out(m.pos) {
                break;
            }
            // It hit the wall and fell back (1 leap in some hundred): once more.
            leapt = false;
        } else if m.ai.mind.int(Mem::LongJumpCooldownTicks).is_some_and(|n| n > 20) {
            m.ai.mind.set(Mem::LongJumpCooldownTicks, mob::brain::Val::Int(5));
        }
    }
    let p = t.mobs.list[&g].pos;
    assert!(leapt && out(p), "on or over the wall: {p:?}");
    // Ten points less from a fall.
    t.with_mob(g, |m, cx| mob::motion::fall_with_mount(m, cx, 12.0, 1.0, DamageKind::Fall));
    assert_eq!(t.mobs.list[&g].health, 10.0);
}

#[test]
fn goats_give_milk_and_have_kids() {
    let mut t = sim("goat-milk");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 3.5]);
    let loud = goat_at(&mut t, [-1.5, -60.0, 0.5], &(cooldowns(100000, 100000) + ",IsScreamingGoat:1b"));
    let louder = goat_at(&mut t, [1.5, -60.0, 0.5], &(cooldowns(100000, 100000) + ",IsScreamingGoat:1b,HasLeftHorn:0b"));
    run(&mut t, 2);
    hold(&mut t, p, stack("bucket", 1));
    t.interact_mob(p, loud, 0);
    assert_eq!(held(&t, p).info().name, "milk_bucket");
    assert!(!sounds(&mut rp).contains(&"entity.goat.screaming.milk"), "the player's own client plays it");
    hold(&mut t, p, stack("wheat", 2));
    t.interact_mob(p, loud, 0);
    t.interact_mob(p, louder, 0);
    assert!(held(&t, p).is_empty());
    assert_eq!(sounds(&mut rp).iter().filter(|s| **s == "entity.goat.screaming.eat").count(), 4);
    let mut kid = None;
    for _ in 0..600 {
        run(&mut t, 1);
        kid = of_type(&t, ty::GOAT).into_iter().find(|&id| id != loud && id != louder);
        if kid.is_some() {
            break;
        }
    }
    let kid = &t.mobs.list[&kid.expect("a kid")];
    assert!(kid.is_baby() && goat::screams(kid));
    assert_eq!((kid.width() as f32, kid.height() as f32), (0.45, 0.65));
    assert_eq!(kid.attr(mob::types_gen::attr::ATTACK_DAMAGE), 1.0);
    assert!(kid.ai.mind.has(Mem::RamCooldownTicks));
    let c = crate::game::mob::save::save(&t.mobs.list[&louder]);
    t.mobs.list.get_mut(&louder).unwrap().removed = true;
    run(&mut t, 1);
    let back = t.summon_nbt("goat", [5.5, -60.0, 0.5], &c).unwrap();
    let m = &t.mobs.list[&back];
    assert!(goat::screams(m) && !m.data.bool(meta::GOAT_HAS_LEFT_HORN) && m.data.bool(meta::GOAT_HAS_RIGHT_HORN));
}
