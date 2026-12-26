//! Slimes and magma cubes (mob/kinds/cube.rs) on the flat test world (players stand at
//! y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::cube::size;
use crate::game::mob::types_gen::{attr, id as ty};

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

fn cubes(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.dead).map(|m| m.id).collect()
}

fn items(t: &Sim, name: &str) -> u32 {
    let id = crate::data::items::item_id(name).unwrap();
    t.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.id == id { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

#[test]
fn size_sets_health_speed_damage_box_and_experience() {
    let mut t = sim("cube-size");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let s = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt("{Size:3}")).unwrap();
    let m = &t.mobs.list[&s];
    assert_eq!(size(m), 4);
    assert_eq!((m.max_health(), m.health), (16.0, 16.0), "size² health, full without saved health");
    assert!((m.attr(attr::MOVEMENT_SPEED) - 0.6).abs() < 1e-6, "0.2 + 0.1 × size");
    assert_eq!(m.attr(attr::ATTACK_DAMAGE), 4.0);
    assert!((m.width() - 0.52 * 4.0).abs() < 1e-4 && (m.eye()[1] - m.pos[1] - 0.325 * 4.0).abs() < 1e-4, "the box grows with size");
    assert_eq!(m.xp_reward, 4);
    let g = t.summon_nbt("magma_cube", [0.5, -60.0, 4.5], &nbt("{Size:1,Health:3f}")).unwrap();
    let m = &t.mobs.list[&g];
    assert_eq!((size(m), m.health), (2, 3.0), "saved health kept (the size comes first)");
    assert_eq!(m.attr(attr::ARMOR), 6.0, "magma cubes: 3 armour per size");
    // A command summon without data picks a size of 1, 2 or 4.
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..40 {
        let id = t.summon("slime", [0.5, -60.0, 10.5 + i as f64]).unwrap();
        seen.insert(size(&t.mobs.list[&id]));
    }
    assert!(seen.iter().all(|s| [1, 2, 4].contains(s)) && seen.len() >= 2, "spawn sizes {seen:?}");
}

#[test]
fn slimes_hop_about() {
    let mut t = sim("cube-hop");
    night(&mut t);
    let (p, _rp) = join(&mut t, [20.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let s = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt("{Size:1}")).unwrap();
    let (mut top, mut hops, mut was) = (-60.0f64, 0, true);
    // The way it has come, hop by hop: it turns at random, so where it ends up may be
    // right where it started.
    let (mut moved, mut last) = (0.0, [0.5, 0.5]);
    for _ in 0..200 {
        run(&mut t, 1);
        let m = &t.mobs.list[&s];
        top = top.max(m.pos[1]);
        if was && !m.on_ground {
            hops += 1;
        }
        was = m.on_ground;
        moved += ((m.pos[0] - last[0]).powi(2) + (m.pos[2] - last[1]).powi(2)).sqrt();
        last = [m.pos[0], m.pos[2]];
    }
    let m = &t.mobs.list[&s];
    assert!(hops >= 3, "it hops every 10 to 29 ticks: {hops} hops");
    assert!(top > -59.5, "off the ground: top {top}");
    assert!(moved > 1.0, "and gets somewhere: {moved}");
    assert_eq!(m.pitch, 0.0, "cubes never look up or down");
}

#[test]
fn magma_cubes_hop_higher_and_less_often() {
    let mut t = sim("cube-magma-hop");
    night(&mut t);
    let (p, _rp) = join(&mut t, [20.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let g = t.summon_nbt("magma_cube", [0.5, -60.0, 0.5], &nbt("{Size:3}")).unwrap();
    let s = t.summon_nbt("slime", [0.5, -60.0, 8.5], &nbt("{Size:3}")).unwrap();
    let (mut gv, mut sv) = (0.0f64, 0.0f64);
    for _ in 0..400 {
        run(&mut t, 1);
        gv = gv.max(t.mobs.list[&g].vel[1]);
        sv = sv.max(t.mobs.list[&s].vel[1]);
    }
    // Seen after the tick's move: (jump - gravity) × drag.
    let after = |jump: f64| (jump - 0.08) * 0.98;
    assert!((gv - after(0.82)).abs() < 0.01, "magma: 0.42 + 0.1 × size: {gv}");
    assert!((sv - after(0.42)).abs() < 0.01, "slime: plain jump: {sv}");
}

#[test]
fn big_slimes_hurt_players_they_touch_tiny_ones_do_not() {
    let mut t = sim("cube-touch");
    night(&mut t);
    t.s.difficulty = 2; // normal: mob damage as is
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    // A tiny slime right on the player: harmless.
    let tiny = t.summon_nbt("slime", [0.5, -60.0, 1.2], &nbt("{Size:0}")).unwrap();
    for _ in 0..40 {
        run(&mut t, 1);
        if let Some(m) = t.mobs.list.get_mut(&tiny) {
            m.pos = [0.5, -60.0, 1.2];
        }
    }
    assert_eq!(t.players[&p].health, 20.0, "tiny slimes do no harm");
    t.mobs.list.get_mut(&tiny).unwrap().removed = true;
    // A size-2 slime: 2 damage a touch.
    let s = t.summon_nbt("slime", [0.5, -60.0, 1.4], &nbt("{Size:1}")).unwrap();
    let mut hurt = false;
    for _ in 0..40 {
        run(&mut t, 1);
        if let Some(m) = t.mobs.list.get_mut(&s) {
            m.pos = [0.5, -60.0, 1.4];
        }
        if t.players[&p].health < 20.0 {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "a size-2 slime hurts on touch");
    assert_eq!(t.players[&p].health, 18.0, "its size in damage");
    t.mobs.list.get_mut(&s).unwrap().removed = true;
    run(&mut t, 1);
    // A tiny magma cube still burns: 1 + 2.
    let pl = t.players.get_mut(&p).unwrap();
    pl.health = 20.0;
    pl.invulnerable = 0;
    let g = t.summon_nbt("magma_cube", [0.5, -60.0, 1.2], &nbt("{Size:0}")).unwrap();
    let mut hurt = false;
    for _ in 0..40 {
        run(&mut t, 1);
        if let Some(m) = t.mobs.list.get_mut(&g) {
            m.pos = [0.5, -60.0, 1.2];
        }
        if t.players[&p].health < 20.0 {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "tiny magma cubes hurt");
    assert_eq!(t.players[&p].health, 17.0);
}

#[test]
fn slimes_hunt_players_level_with_them() {
    let mut t = sim("cube-target");
    night(&mut t);
    // One player high on a pillar, out of reach; then one on the ground.
    for y in -60..-54 {
        t.set_block(6, y, 0, st("stone", &[]), false);
    }
    let (high, _r1) = join(&mut t, [6.5, -54.0, 0.5]);
    t.players.get_mut(&high).unwrap().gamemode = 0;
    let s = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt("{Size:1}")).unwrap();
    run(&mut t, 100);
    assert_eq!(t.mobs.list[&s].target, None, "6 blocks up: not a target");
    let (low, _r2) = join(&mut t, [3.5, -60.0, 4.5]);
    t.players.get_mut(&low).unwrap().gamemode = 0;
    let mut got = false;
    for _ in 0..100 {
        run(&mut t, 1);
        t.players.get_mut(&low).unwrap().health = 20.0;
        if t.mobs.list[&s].target == Some(low) {
            got = true;
            break;
        }
    }
    assert!(got, "a player on the same level is hunted");
}

#[test]
fn dead_cubes_split_in_half() {
    let mut t = sim("cube-split");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let s = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt(r#"{Size:3,CustomName:"Blob",Tags:["big"],PersistenceRequired:1b}"#)).unwrap();
    t.hurt_mob(s, 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 19);
    assert!(cubes(&t, ty::SLIME).is_empty(), "nothing until the body vanishes");
    run(&mut t, 2);
    let kids = cubes(&t, ty::SLIME);
    assert!((2..=4).contains(&kids.len()), "two to four: {}", kids.len());
    for k in &kids {
        let m = &t.mobs.list[k];
        assert_eq!((size(m), m.health), (2, 4.0), "half the size, full health");
        assert!(m.custom_name.is_some() && m.tags.len() == 1 && m.tags.has("big") && m.persistent, "name, tags and persistence carry over");
        assert!((m.pos[1] - -59.5).abs() < 0.6, "half a block up");
    }
    // Each of those splits into tiny ones, which leave nothing.
    let first = kids[0];
    t.hurt_mob(first, 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 21);
    let tiny: Vec<i32> = cubes(&t, ty::SLIME).into_iter().filter(|k| size(&t.mobs.list[k]) == 1).collect();
    assert!((2..=4).contains(&tiny.len()), "size 1 now: {}", tiny.len());
    let before = cubes(&t, ty::SLIME).len();
    t.hurt_mob(tiny[0], 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 21);
    assert_eq!(cubes(&t, ty::SLIME).len(), before - 1, "a tiny slime just dies");
    // /kill splits too (vanilla kill is damage).
    let g = t.summon_nbt("magma_cube", [0.5, -60.0, 6.5], &nbt("{Size:1}")).unwrap();
    t.hurt_mob(g, f32::MAX, DamageKind::Kill, None);
    run(&mut t, 21);
    assert!(cubes(&t, ty::MAGMA_CUBE).len() >= 2, "magma cubes split");
}

#[test]
fn only_tiny_slimes_drop_slimeballs_and_only_big_magma_cubes_drop_cream() {
    let mut t = sim("cube-loot");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    for i in 0..30 {
        let s = t.summon_nbt("slime", [0.5, -60.0, i as f64 * 2.0], &nbt("{Size:1}")).unwrap();
        t.hurt_mob(s, 100.0, DamageKind::PlayerAttack, Some(p));
    }
    assert_eq!(items(&t, "slime_ball"), 0, "size-2 slimes drop nothing");
    for i in 0..30 {
        let s = t.summon_nbt("slime", [0.5, -60.0, i as f64 * 2.0], &nbt("{Size:0}")).unwrap();
        t.hurt_mob(s, 100.0, DamageKind::PlayerAttack, Some(p));
    }
    let balls = items(&t, "slime_ball");
    assert!(balls > 10 && balls <= 60, "0 to 2 each from tiny slimes: {balls}");
    for i in 0..30 {
        let g = t.summon_nbt("magma_cube", [4.5, -60.0, i as f64 * 2.0], &nbt("{Size:0}")).unwrap();
        t.hurt_mob(g, 100.0, DamageKind::PlayerAttack, Some(p));
    }
    assert_eq!(items(&t, "magma_cream"), 0, "tiny magma cubes drop nothing");
    for i in 0..40 {
        let g = t.summon_nbt("magma_cube", [4.5, -60.0, i as f64 * 2.0], &nbt("{Size:1}")).unwrap();
        t.hurt_mob(g, 100.0, DamageKind::PlayerAttack, Some(p));
    }
    let cream = items(&t, "magma_cream");
    assert!(cream > 0 && cream <= 40, "a quarter of the bigger ones drop one: {cream}");
}

#[test]
fn cubes_save_their_size() {
    let mut t = sim("cube-save");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let s = t.summon_nbt("slime", [0.5, -60.0, 0.5], &nbt("{Size:7}")).unwrap();
    run(&mut t, 30);
    let mut saved = t.mob_nbt(s).unwrap();
    saved.remove("UUID");
    assert_eq!(saved.int("Size"), Some(7), "saved as size - 1");
    assert!(saved.int("wasOnGround").is_some());
    let back = t.summon_nbt("slime", [0.5, -60.0, 20.5], &saved).unwrap();
    let m = &t.mobs.list[&back];
    assert_eq!((size(m), m.max_health()), (8, 64.0));
}
