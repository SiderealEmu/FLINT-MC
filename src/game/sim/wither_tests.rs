//! Withers (mob/kinds/wither.rs, sim/mobs/withers.rs) and building them (sim/golems.rs) on
//! the flat test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, of_type};
use super::environment_tests::join;
use super::interact_tests::{block, drain, give, held, items_on_ground, level_events, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::shulker_tests::run;
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::wither;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::text::Text;

fn quiet(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t
}

/// A creative player further off, whom a wither leaves alone, so that the mobs tick.
fn watcher(t: &mut Sim) {
    let (p, _) = join(t, [30.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
}

/// The name of a block.
fn name(t: &Sim, p: [i32; 3]) -> String {
    let b = block(t, p);
    b.split('[').next().unwrap_or(&b).to_string()
}

fn at(t: &Sim, id: i32) -> &mob::Mob {
    &t.mobs.list[&id]
}

fn wither(t: &mut Sim, pos: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("wither", pos, &nbt(tag)).unwrap()
}

/// The soul sand of a wither standing at x = -1..=1, z = 0, with skulls on two of its arms.
fn body(t: &mut Sim, z: i32) {
    for [x, y] in [[0, -60], [-1, -59], [0, -59], [1, -59]] {
        t.set_and_update([x, y, z], st(if x == 1 { "soul_soil" } else { "soul_sand" }, &[]));
    }
    for x in [-1, 1] {
        t.set_and_update([x, -58, z], st("wither_skeleton_skull", &[]));
    }
}

fn bars(ev: &[Arc<Event>]) -> Vec<BossOp> {
    ev.iter()
        .filter_map(|e| match &**e {
            Event::Cmd(c) => match &**c {
                CmdEvent::BossBar { op, .. } => Some(op.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn skulls(t: &Sim) -> Vec<(bool, [f64; 3])> {
    t.mobs.list.values().filter(|p| p.ty == ty::WITHER_SKULL).map(|p| (p.data.bool(meta::WITHER_SKULL_DANGEROUS), p.pos)).collect()
}

fn hit(t: &mut Sim, id: i32, kind: DamageKind, amount: f32, by: Option<i32>) -> bool {
    t.hurt_mob(id, amount, kind, by)
}

#[test]
fn the_third_skull_on_a_soul_sand_t_makes_a_charging_wither() {
    let mut t = quiet("wither-build");
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 4.5]);
    survival(&mut t, p);
    body(&mut t, 0);
    assert!(of_type(&t, ty::WITHER).is_empty(), "two skulls are not enough");
    give(&mut t, p, "wither_skeleton_skull", 2);
    t.use_item_on(p, 0, 0, -59, 0, 1, [0.5, 1.0, 0.5], false);
    let w = of_type(&t, ty::WITHER);
    assert_eq!(w.len(), 1, "no wither");
    let m = at(&t, w[0]);
    // Where its foot was, facing along the pattern, a third of its health.
    assert_eq!(m.pos, [0.5, -59.45, 0.5]);
    assert_eq!((wither::invulnerable_ticks(m), m.health, wither::progress(m)), (220, 100.0, 0.0));
    assert_eq!(held(&t, p), ("wither_skeleton_skull", 1));
    for [x, y] in [[0, -60], [-1, -59], [0, -59], [1, -59], [-1, -58], [0, -58], [1, -58]] {
        assert_eq!(block(&t, [x, y, 0]), "air");
    }
    drain(&mut rx);
    run(&mut t, 219);
    let m = at(&t, w[0]);
    assert_eq!((wither::invulnerable_ticks(m), m.pos[0], m.pos[2]), (1, 0.5, 0.5), "it holds still");
    assert!(m.health >= 300.0, "it heals as it charges: {}", m.health);
    assert!(!hit(&mut t, w[0], DamageKind::PlayerAttack, 10.0, Some(p)), "nothing hurts it yet");
    run(&mut t, 1);
    let heard = drain(&mut rx).iter().any(|e| matches!(**e, Event::GlobalLevelEvent { java: 1023, .. }));
    assert!(heard, "everyone hears it");
    assert_eq!(block(&t, [0, -61, 0]), "air", "the blast dug a hole");
    assert_eq!(wither::invulnerable_ticks(at(&t, w[0])), 0);
}

#[test]
fn no_wither_on_peaceful_or_from_other_blocks() {
    let mut t = quiet("wither-no-build");
    let (p, _rx) = join(&mut t, [0.5, -60.0, 4.5]);
    survival(&mut t, p);
    give(&mut t, p, "wither_skeleton_skull", 5);
    t.s.difficulty = 0;
    body(&mut t, 0);
    t.use_item_on(p, 0, 0, -59, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(name(&t, [0, -58, 0]), "wither_skeleton_skull");
    t.s.difficulty = 2;
    // Something stands under an arm.
    body(&mut t, 2);
    t.set_and_update([1, -60, 2], st("stone", &[]));
    t.use_item_on(p, 0, 0, -59, 2, 1, [0.5, 1.0, 0.5], false);
    assert!(of_type(&t, ty::WITHER).is_empty());
}

#[test]
fn a_dispenser_puts_down_only_the_last_skull() {
    let mut t = quiet("wither-dispenser");
    body(&mut t, 0);
    // One above the middle, facing down, and one with nothing to finish.
    t.put_container([0, -57, 0], st("dispenser", &[("facing", "down")]), "dispenser", 9, &[super::redstone_tests::stack("wither_skeleton_skull", 2)]);
    t.pulse([1, -57, 0]);
    assert_eq!(of_type(&t, ty::WITHER).len(), 1, "no wither");
    assert_eq!(t.count_of([0, -57, 0], "wither_skeleton_skull"), 1);
    t.put_container([6, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[super::redstone_tests::stack("wither_skeleton_skull", 1)]);
    t.pulse([6, -59, 0]);
    assert_eq!((block(&t, [7, -60, 0]).as_str(), t.count_of([6, -60, 0], "wither_skeleton_skull")), ("air", 1));
}

#[test]
fn all_three_heads_shoot_at_the_living_and_leave_the_undead_alone() {
    let mut t = quiet("wither-heads");
    watcher(&mut t);
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{}");
    let z = t.summon_nbt("wither_skeleton", [0.5, -60.0, -5.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 60);
    let heads = |t: &Sim| [meta::WITHER_BOSS_TARGET_A, meta::WITHER_BOSS_TARGET_B, meta::WITHER_BOSS_TARGET_C].map(|h| at(t, w).data.int(h));
    assert_eq!((heads(&t), skulls(&t).len()), ([0; 3], 0), "the undead are friends");
    t.rules.set("mob_griefing", 0);
    let tough = "{NoAI:1b,Health:1000f,attributes:[{id:\"minecraft:max_health\",base:1000d}]}";
    let cow = t.summon_nbt("cow", [0.5, -60.0, 9.5], &nbt(tough)).unwrap();
    let mut from = std::collections::BTreeSet::new();
    let mut old = std::collections::BTreeSet::new();
    for _ in 0..120 {
        run(&mut t, 1);
        for p in t.mobs.list.values() {
            if p.ty == ty::WITHER_SKULL && old.insert(p.id) {
                from.insert(((p.pos[1] - at(&t, w).pos[1]) * 2.0).round() as i32);
            }
        }
    }
    assert_eq!(heads(&t), [cow; 3]);
    assert!(from.len() >= 2 && old.len() >= 4, "the middle head and the side ones shoot: {from:?}, {}", old.len());
    assert_eq!(at(&t, z).health, 20.0);
}

#[test]
fn projectiles_and_clouds_push_nobody() {
    let mut t = quiet("wither-push");
    watcher(&mut t);
    let c = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{}")).unwrap();
    for name in ["arrow", "small_fireball", "wither_skull", "area_effect_cloud"] {
        let e = t.summon_nbt(name, [0.8, -59.5, 0.5], &nbt("{NoGravity:1b}")).unwrap();
        assert!(!at(&t, e).b.pushable(at(&t, e)), "{name}");
    }
    assert!(at(&t, c).b.pushable(at(&t, c)));
}

#[test]
fn bored_side_heads_spit_blue_skulls_except_on_easy() {
    for (difficulty, blue) in [(1, false), (2, true)] {
        let mut t = quiet(&format!("wither-bored-{difficulty}"));
        t.s.difficulty = difficulty;
        t.rules.set("mob_griefing", 0);
        watcher(&mut t);
        wither(&mut t, [0.5, -60.0, 0.5], "{}");
        let mut seen = false;
        // Sixteen looks around, 10 to 19 ticks apart.
        for _ in 0..340 {
            run(&mut t, 1);
            seen |= skulls(&t).iter().any(|s| s.0);
        }
        assert_eq!(seen, blue, "difficulty {difficulty}");
    }
}

#[test]
fn at_half_health_arrows_bounce_off_and_it_never_minds_effects() {
    let mut t = quiet("wither-shield");
    let (p, _rx) = join(&mut t, [30.5, -60.0, 0.5]);
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b}");
    let arrow = |t: &mut TestSim| {
        let mut a = pj::new(ty::ARROW, [0.5, -58.5, 6.5]);
        pj::shoot(&mut a, [0.0, 0.0, -1.0], 2.0, 0.0);
        t.add_mob(a);
        let before = at(t, w).health;
        run(t, 12);
        before - at(t, w).health
    };
    assert!(arrow(&mut t) > 0.0, "a healthy wither feels arrows");
    t.mobs.list.get_mut(&w).unwrap().set_health(150.0);
    assert_eq!(arrow(&mut t), 0.0);
    assert!(hit(&mut t, w, DamageKind::PlayerAttack, 6.0, Some(p)), "a sword still works");
    run(&mut t, 20);
    assert!(!hit(&mut t, w, DamageKind::Drown, 6.0, None));
    let z = t.summon_nbt("skeleton", [8.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert!(!hit(&mut t, w, DamageKind::MobAttack, 6.0, Some(z)), "friends can't hurt it");
    assert!(!t.mob_add_effect(w, effect::Effect::new(effect::SLOWNESS, 200, 0), None));
    assert!(at(&t, w).effects.is_empty());
}

#[test]
fn a_blow_makes_it_break_the_blocks_around_it() {
    for griefing in [1, 0] {
        let mut t = quiet(&format!("wither-break-{griefing}"));
        t.rules.set("mob_griefing", griefing);
        let (p, mut rx) = join(&mut t, [20.5, -60.0, 0.5]);
        let w = wither(&mut t, [0.5, -60.0, 0.5], "{}");
        t.set_and_update([1, -59, 1], st("obsidian", &[]));
        t.set_and_update([-1, -59, 1], st("bedrock", &[]));
        // Two blocks away is out of its reach.
        t.set_and_update([2, -59, 1], st("stone", &[]));
        run(&mut t, 1);
        // Held in place, so that it breaks what is around here.
        assert!(hit(&mut t, w, DamageKind::PlayerAttack, 6.0, Some(p)));
        drain(&mut rx);
        for _ in 0..20 {
            let m = t.mobs.list.get_mut(&w).unwrap();
            (m.pos, m.vel) = ([0.5, -60.0, 0.5], [0.0; 3]);
            run(&mut t, 1);
        }
        let got = [[1, -59, 1], [-1, -59, 1], [2, -59, 1]].map(|p| block(&t, p));
        assert_eq!(got, [if griefing == 1 { "air" } else { "obsidian" }, "bedrock", "stone"].map(String::from));
        assert_eq!(level_events(&drain(&mut rx)).iter().any(|e| e.0 == 1022), griefing == 1);
    }
}

#[test]
fn it_drops_a_star_that_lasts_ten_minutes() {
    let mut t = quiet("wither-star");
    let (p, _rx) = join(&mut t, [20.5, -60.0, 0.5]);
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b,Health:1f}");
    assert!(hit(&mut t, w, DamageKind::PlayerAttack, 6.0, Some(p)));
    assert_eq!(items_on_ground(&t), vec![("nether_star", 1)]);
    let star = t.entities.values().find(|e| matches!(&e.body, Body::Item { .. })).unwrap();
    assert_eq!(star.age, -6000);
}

#[test]
fn what_it_kills_leaves_a_wither_rose() {
    let mut t = quiet("wither-rose");
    let (p, _rx) = join(&mut t, [20.5, -60.0, 0.5]);
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b}");
    let mut kill = |t: &mut Sim, x: f64| {
        let c = t.summon_nbt("cow", [x, -60.0, 6.5], &nbt("{NoAI:1b,Health:1f,DeathLootTable:\"minecraft:empty\"}")).unwrap();
        assert!(t.hurt_mob(c, 8.0, DamageKind::WitherSkull, Some(w)));
    };
    kill(&mut t, 2.5);
    assert_eq!(block(&t, [2, -60, 6]), "wither_rose");
    // No ground for it, or mobs leave the world alone: it lies there.
    t.set_and_update([4, -61, 6], st("stone", &[]));
    kill(&mut t, 4.5);
    assert_eq!((block(&t, [4, -60, 6]).as_str(), items_on_ground(&t)), ("air", vec![("wither_rose", 1)]));
    t.rules.set("mob_griefing", 0);
    kill(&mut t, 6.5);
    assert_eq!((block(&t, [6, -60, 6]).as_str(), items_on_ground(&t).iter().map(|i| i.1 as i32).sum::<i32>()), ("air", 2));
    // Players too.
    survival(&mut t, p);
    t.rules.set("mob_griefing", 1);
    t.hurt(p, 100.0, DamageKind::WitherSkull, Some(w), 0.0);
    assert_eq!(block(&t, [20, -60, 0]), "wither_rose");
}

#[test]
fn its_bar_is_shown_to_whoever_sees_it() {
    let mut t = quiet("wither-bar");
    let (_, mut near) = join(&mut t, [10.5, -60.0, 0.5]);
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b}");
    t.track_mobs();
    let ops = bars(&drain(&mut near));
    let [BossOp::Add { name, progress, color, style, flags }] = &ops[..] else { panic!("{ops:?}") };
    assert_eq!((name.0.as_compound().and_then(|c| c.str("translate")), *progress, *color, *style, *flags), (Some("entity.minecraft.wither"), 1.0, 5, 0, 1));
    t.mobs.list.get_mut(&w).unwrap().custom_name = Some(Arc::new(Text::plain("Bob").0));
    t.track_mobs();
    let ops = bars(&drain(&mut near));
    assert!(matches!(&ops[..], [BossOp::Name(n)] if n.to_plain() == "Bob"), "{ops:?}");
    // The team it joins shows once it is read again.
    for c in ["team add red", "team modify red prefix \"the \"", "team join red @e[type=wither]"] {
        t.console_command(c, false);
    }
    t.track_mobs();
    assert!(bars(&drain(&mut near)).is_empty());
    t.console_command("data merge entity @e[type=wither,limit=1] {Silent:1b}", false);
    t.track_mobs();
    let ops = bars(&drain(&mut near));
    assert!(matches!(&ops[..], [BossOp::Name(n)] if n.to_plain() == "the Bob"), "{ops:?}");
    // Someone who joins later sees it with the wither.
    let (_, mut late) = join(&mut t, [12.5, -60.0, 0.5]);
    t.track_mobs();
    assert!(matches!(&bars(&drain(&mut late))[..], [BossOp::Add { .. }]));
    assert!(bars(&drain(&mut near)).is_empty());
    t.mobs.list.remove(&w);
    t.track_mobs();
    assert!(matches!(&bars(&drain(&mut near))[..], [BossOp::Remove]));
    assert!(t.mobs.bars.is_empty());
}

#[test]
fn it_leaves_on_peaceful_only_and_remembers_its_charge() {
    let mut t = quiet("wither-save");
    let w = wither(&mut t, [0.5, -60.0, 0.5], "{Invul:77}");
    assert_eq!(wither::invulnerable_ticks(at(&t, w)), 77);
    let saved = mob::save::save(at(&t, w));
    assert_eq!(saved.int("Invul"), Some(77));
    // Far from everyone it stays where another monster would be gone.
    watcher(&mut t);
    t.mobs.list.get_mut(&w).unwrap().no_action_time = 5000;
    run(&mut t, 2);
    assert!(at(&t, w).no_action_time < 10);
    t.s.difficulty = 0;
    run(&mut t, 2);
    assert!(of_type(&t, ty::WITHER).is_empty(), "peaceful");
}
