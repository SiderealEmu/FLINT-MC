//! Skeletons (mob/kinds/skeleton.rs, goals/monster.rs).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::goals::combat::MeleeAttack;
use crate::game::mob::goals::monster::{RangedBowAttack, bow_power};
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::{id as ty, meta};

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    // No natural spawns: a creeper wandering in could blow the test's mobs up.
    s.rules.set("spawn_mobs", 0);
}

/// Mob ticks with the projectile ticks after them, game time moving on (goals read it).
fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn arrows_of(s: &Sim, owner: i32) -> Vec<i32> {
    s.mobs.list.values().filter(|m| m.ty == ty::ARROW && pj::proj(m).is_some_and(|p| p.owner_id == owner)).map(|m| m.id).collect()
}

#[test]
fn bow_power_ramps_up_over_a_second() {
    assert_eq!(bow_power(0), 0.0);
    assert!((bow_power(10) - 0.41666666).abs() < 1e-6);
    assert_eq!(bow_power(20), 1.0);
    assert_eq!(bow_power(40), 1.0);
}

#[test]
fn skeletons_draw_and_shoot_at_players() {
    let mut t = sim("skeleton-shoot");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let sk = t.summon("skeleton", [0.5, -60.0, 0.5]).unwrap();
    let m = &t.mobs.list[&sk];
    assert_eq!(m.equipment[mob::slot::MAINHAND].info().name, "bow", "spawns with a bow");
    assert!(m.ai.goals.get::<RangedBowAttack>().is_some() && m.ai.goals.get::<MeleeAttack>().is_none());
    let (mut drew, mut aggressive, mut shots, mut hit) = (false, false, Vec::new(), false);
    // About one arrow in three hits from here, so 400 ticks (seven arrows) were not always
    // enough: it shoots until one lands and one was seen in the air (an arrow loosed next to
    // the player lands within its first tick).
    for _ in 0..6000 {
        run(&mut t, 1);
        let m = &t.mobs.list[&sk];
        drew |= m.is_using_item() && m.data.flag(meta::LIVING_ENTITY_LIVING_ENTITY_FLAGS, 1);
        aggressive |= m.aggressive();
        for a in arrows_of(&t, sk) {
            if !shots.contains(&a) {
                shots.push(a);
            }
        }
        let player = t.players.get_mut(&p).unwrap();
        hit |= player.health < 20.0;
        player.health = 20.0;
        if hit && !shots.is_empty() {
            break;
        }
    }
    assert!(drew && aggressive, "drew the bow (using item) while aggressive");
    assert!(!shots.is_empty(), "loosed arrows");
    assert!(hit, "an arrow hit");
}

#[test]
fn skeletons_without_a_bow_fight_in_melee_until_they_get_one() {
    let mut t = sim("skeleton-melee");
    night(&mut t);
    // Mobs tick (and stay loaded) only near players; a creative one is no target.
    let (p, _rp) = join(&mut t, [6.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    // Any NBT skips finalizeSpawn, so no bow.
    let sk = t.summon_nbt("skeleton", [0.5, -60.0, 0.5], &nbt(r#"{equipment:{head:{id:"minecraft:iron_helmet",count:1}}}"#)).unwrap();
    run(&mut t, 1);
    let m = &t.mobs.list[&sk];
    assert!(m.ai.goals.get::<MeleeAttack>().is_some() && m.ai.goals.get::<RangedBowAttack>().is_none());
    // onEquipItem reassesses the weapon goal.
    let bow = ItemStack::new(crate::data::items::item_id("bow").unwrap(), 1);
    t.mobs.list.get_mut(&sk).unwrap().set_item(mob::slot::MAINHAND, bow);
    run(&mut t, 1);
    let m = &t.mobs.list[&sk];
    assert!(m.ai.goals.get::<RangedBowAttack>().is_some() && m.ai.goals.get::<MeleeAttack>().is_none());
    assert!(m.data.snapshot().ranged, "Bedrock hears it holds its bow");
    // Normal difficulty: 40 ticks between shots (hard: 20).
    assert_eq!(m.ai.goals.get::<RangedBowAttack>().unwrap().interval, 40);
}

#[test]
fn strays_bogged_and_parched_tip_their_arrows() {
    for (name, effect) in [("stray", "minecraft:slowness"), ("bogged", "minecraft:poison"), ("parched", "minecraft:weakness")] {
        let mut t = sim(&format!("skeleton-tipped-{name}"));
        night(&mut t);
        let _p = join(&mut t, [10.5, -60.0, 0.5]);
        let sk = t.summon(name, [0.5, -60.0, 0.5]).unwrap();
        let mut found = None;
        // It circles round the player, and one in some hundreds came so close that its first arrows
        // landed within the tick they were loosed in: it shoots until one is seen in the air.
        for _ in 0..4000 {
            run(&mut t, 1);
            if let Some(a) = arrows_of(&t, sk).first() {
                found = Some(pj::proj(&t.mobs.list[a]).unwrap().item.clone());
                break;
            }
        }
        let item = found.unwrap_or_else(|| panic!("the {name} shot"));
        let effects = crate::game::effect::potion_effects(item.component("potion_contents"), 1.0);
        let want = crate::game::effect::by_name(effect).unwrap();
        assert!(effects.iter().any(|e| e.id == want), "{name}: {effects:?}");
    }
}

#[test]
fn skeletons_in_powder_snow_become_strays() {
    let mut t = sim("skeleton-stray");
    night(&mut t);
    let (p, mut rp) = join(&mut t, [6.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = nbt(r#"{equipment:{mainhand:{id:"minecraft:bow",count:1},head:{id:"minecraft:iron_helmet",count:1}}}"#);
    let sk = t.summon_nbt("skeleton", [0.5, -60.0, 0.5], &c).unwrap();
    // A powder snow pit it can't walk out of.
    for y in [-60, -59] {
        t.set_block(0, y, 0, st("powder_snow", &[]), false);
        for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            t.set_block(x, y, z, st("stone", &[]), false);
        }
    }
    run(&mut t, 145);
    assert!(t.mobs.list[&sk].data.bool(meta::SKELETON_STRAY_CONVERSION), "shaking after 140 ticks");
    assert_eq!(t.mobs.list[&sk].frozen_ticks, 0, "skeletons don't freeze");
    run(&mut t, 310);
    assert!(!t.mobs.list.contains_key(&sk), "the skeleton is gone");
    let stray = t.mobs.list.values().find(|m| m.ty == ty::STRAY).expect("a stray took its place");
    assert_eq!(stray.equipment[mob::slot::HEAD].info().name, "iron_helmet", "kept its gear");
    // Bedrock's sound is one of what it was, not of what it becomes.
    let heard = std::iter::from_fn(|| rp.try_recv().ok()).find_map(|e| if let Event::MobSound { bedrock: "convert_to_stray", entity, .. } = *e { Some(entity.to_string()) } else { None });
    assert_eq!(heard.as_deref(), Some("minecraft:skeleton"));
    // One that comes back with its land has not felt the snow yet, and begins anew.
    let late = t.summon_nbt("skeleton", [0.5, -60.0, 0.5], &nbt("{StrayConversionTime:10}")).unwrap();
    assert!(t.mobs.list[&late].data.bool(meta::SKELETON_STRAY_CONVERSION));
    run(&mut t, 20);
    assert!(!t.mobs.list[&late].data.bool(meta::SKELETON_STRAY_CONVERSION), "no longer shaking");
}

#[test]
fn bogged_can_be_sheared_once() {
    let mut t = sim("skeleton-bogged");
    night(&mut t);
    let (p, _rp) = join(&mut t, [1.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let shears = ItemStack::new(crate::data::items::item_id("shears").unwrap(), 1);
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, shears);
    let b = t.summon("bogged", [0.5, -60.0, 0.5]).unwrap();
    let before = t.entities.len();
    t.interact_mob(p, b, 0);
    assert!(t.mobs.list[&b].data.bool(meta::BOGGED_SHEARED));
    let dropped = t.entities.len() - before;
    assert!(dropped >= 1, "mushrooms dropped");
    t.interact_mob(p, b, 0);
    assert_eq!(t.entities.len() - before, dropped, "nothing more to shear");
    // Saved and loaded.
    let c = t.mob_nbt(b).unwrap();
    assert_eq!(c.int("sheared"), Some(1));
}

#[test]
fn wither_skeletons_carry_stone_swords_that_wither() {
    let mut t = sim("skeleton-wither");
    night(&mut t);
    let (p, _rp) = join(&mut t, [2.5, -60.0, 0.5]);
    let w = t.summon("wither_skeleton", [0.5, -60.0, 0.5]).unwrap();
    let m = &t.mobs.list[&w];
    assert_eq!(m.equipment[mob::slot::MAINHAND].info().name, "stone_sword");
    assert!(
        m.equipment[mob::slot::HEAD].is_empty()
            || m.equipment[mob::slot::HEAD].info().name.contains("pumpkin")
            || m.equipment[mob::slot::HEAD].info().name.contains("lantern")
    );
    assert!(m.ai.goals.get::<MeleeAttack>().is_some());
    let mut withered = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if t.players[&p].effects.iter().any(|e| e.id == crate::game::effect::WITHER) {
            withered = true;
            break;
        }
    }
    assert!(withered, "a hit withers: health {}", t.players[&p].health);
}
