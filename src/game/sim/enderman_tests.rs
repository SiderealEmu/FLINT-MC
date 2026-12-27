//! Endermen and endermites (mob/kinds/enderman.rs) on the flat test world (players stand at
//! y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::enderman::{carried, is_creepy, set_carried, stared_at};
use crate::game::mob::types_gen::attr;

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
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn items(s: &Sim, name: &str) -> usize {
    s.entities
        .values()
        .map(|e| match &e.body {
            Body::Item { stack, .. } if stack.info().name == name => stack.count as usize,
            _ => 0,
        })
        .sum()
}

/// Turn a player to look at a point from their eyes.
fn look_at(s: &mut Sim, p: i32, at: [f64; 3]) {
    let pl = s.players.get_mut(&p).unwrap();
    let eye = [pl.snap.pos.x, pl.snap.pos.y + 1.62, pl.snap.pos.z];
    let d = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]];
    let h = (d[0] * d[0] + d[2] * d[2]).sqrt();
    pl.snap.pos.yaw = (d[2].atan2(d[0]).to_degrees() - 90.0) as f32;
    pl.snap.pos.pitch = (-(d[1].atan2(h)).to_degrees()) as f32;
}

fn eyes(s: &Sim, e: i32) -> [f64; 3] {
    s.mobs.list[&e].eye()
}

#[test]
fn staring_at_an_enderman_makes_it_hunt_you() {
    let mut t = sim("enderman-stare");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
    // Freeze it while the player turns to it (no wandering off the sight line).
    t.mobs.list.get_mut(&e).unwrap().no_ai = true;
    let at = eyes(&t, e);
    look_at(&mut t, p, at);
    t.mobs.list.get_mut(&e).unwrap().no_ai = false;
    let mut hunted = false;
    for _ in 0..40 {
        let at = eyes(&t, e);
        look_at(&mut t, p, at);
        run(&mut t, 1);
        let m = &t.mobs.list[&e];
        if m.target == Some(p) {
            hunted = true;
            break;
        }
    }
    assert!(hunted, "a stare makes it target the player");
    let m = &t.mobs.list[&e];
    assert!(stared_at(m) && is_creepy(m), "stared at and creepy");
    assert!((m.attr(attr::MOVEMENT_SPEED) - 0.45).abs() < 1e-6, "runs at 0.3 + 0.15: {}", m.attr(attr::MOVEMENT_SPEED));
}

#[test]
fn a_carved_pumpkin_hides_your_stare() {
    let mut t = sim("enderman-pumpkin");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().inv.slots[inventory::HEAD] = stack("carved_pumpkin", 1);
    let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
    t.mobs.list.get_mut(&e).unwrap().no_ai = true;
    for _ in 0..10 {
        let at = eyes(&t, e);
        look_at(&mut t, p, at);
        run(&mut t, 1);
    }
    t.mobs.list.get_mut(&e).unwrap().no_ai = false;
    for _ in 0..40 {
        let at = eyes(&t, e);
        look_at(&mut t, p, at);
        run(&mut t, 1);
    }
    let m = &t.mobs.list[&e];
    assert_eq!(m.target, None, "no target");
    assert!(!stared_at(m));
}

#[test]
fn endermen_dodge_projectiles_and_splashes() {
    let mut t = sim("enderman-dodge");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
    let before = t.mobs.list[&e].pos;
    assert!(!t.hurt_mob(e, 6.0, DamageKind::Arrow, Some(p)), "arrows never hurt it");
    let m = &t.mobs.list[&e];
    assert_eq!(m.health, 40.0);
    assert_ne!(m.pos, before, "it teleported away");
    assert!((m.pos[1] - -60.0).abs() < 1e-9, "onto the ground: {:?}", m.pos);
    // A splash of harming does nothing either, but water hurts.
    let d = mob::Damage { kind: DamageKind::IndirectMagic, attacker: Some(p), direct: None, pos: None, breach: 0 };
    assert_eq!(t.with_mob(e, |m, cx| crate::game::mob::combat::hurt_by_potion(m, cx, d, 6.0, false)), Some(false));
    assert_eq!(t.mobs.list[&e].health, 40.0);
    assert_eq!(t.with_mob(e, |m, cx| crate::game::mob::combat::hurt_by_potion(m, cx, d, 1.0, true)), Some(true));
    assert_eq!(t.mobs.list[&e].health, 39.0);
}

#[test]
fn water_hurts_endermen_and_they_teleport_out() {
    let mut t = sim("enderman-water");
    night(&mut t);
    let (p, mut rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let water = st("water", &[("level", "0")]);
    for x in -1..=1 {
        for z in -1..=1 {
            t.set_block(x, -60, z, water, false);
        }
    }
    // (The new spot is often too far away to be heard: until one lands near enough. Of 40 there was none once.)
    for _ in 0..400 {
        let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
        while rp.try_recv().is_ok() {}
        let mut left = false;
        for _ in 0..40 {
            run(&mut t, 1);
            let m = &t.mobs.list[&e];
            if m.health < 40.0 && (m.pos[0] - 0.5).abs() + (m.pos[2] - 0.5).abs() > 2.0 {
                left = true;
                break;
            }
        }
        assert!(left, "hurt, then gone from the water: {:?} {}", t.mobs.list[&e].pos, t.mobs.list[&e].health);
        // Each edition is told of its way in its own words.
        let (mut java, mut bedrock) = (0, 0);
        let (mut java_heard, mut bedrock_heard) = (Vec::new(), Vec::new());
        while let Ok(ev) = rp.try_recv() {
            java += matches!(&*ev, Event::LevelEvent { java: 2018, bedrock: 0, .. }) as i32;
            bedrock += matches!(&*ev, Event::BedrockLevelEventNbt { id: 2023, .. }) as i32;
            if let Event::MobSound { java, bedrock, pos, .. } = &*ev {
                java_heard.extend((*java == "entity.enderman.teleport").then_some(*pos));
                bedrock_heard.extend((*bedrock == "teleport").then_some(*pos));
            }
        }
        assert!(java > 0 && java == bedrock, "{java} {bedrock}");
        t.console_command("kill @e[type=enderman]", false);
        run(&mut t, 25);
        if java != 1 || java_heard.is_empty() {
            continue;
        }
        // Java's players hear it twice where it is, Bedrock's where it was and where it is.
        assert_eq!(java_heard, [java_heard[0]; 2]);
        assert_eq!(bedrock_heard.len(), 2);
        assert!((bedrock_heard[0][0] - 0.5).abs() < 1.5 && (bedrock_heard[0][2] - 0.5).abs() < 1.5, "{bedrock_heard:?}");
        assert_eq!(bedrock_heard[1], java_heard[0]);
        return;
    }
    panic!("none landed within earshot");
}

#[test]
fn endermen_pick_up_and_put_down_blocks() {
    let mut t = sim("enderman-blocks");
    night(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let dirt = st("dirt", &[]);
    // A two-high ring of dirt around it.
    for x in -1..=1 {
        for z in -1..=1 {
            if x != 0 || z != 0 {
                t.set_block(x, -60, z, dirt, false);
                t.set_block(x, -59, z, dirt, false);
            }
        }
    }
    let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
    let mut took = false;
    for _ in 0..3000 {
        run(&mut t, 1);
        if carried(&t.mobs.list[&e]) != 0 {
            took = true;
            break;
        }
    }
    assert!(took, "it picked up a block");
    assert_eq!(carried(&t.mobs.list[&e]), dirt);
    let left = (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |z| [(x, -60, z), (x, -59, z)]))
        .filter(|&(x, y, z)| (x != 0 || z != 0) && t.world.get_block(x, y, z) == dirt)
        .count();
    assert_eq!(left, 15, "one block went");
    // Putting it down (the goal's roll is 1 in 1000): on grass, in the open.
    let grass = st("grass_block", &[("snowy", "false")]);
    let m = t.mobs.list.get_mut(&e).unwrap();
    set_carried(m, grass);
    m.pos = [5.5, -60.0, 5.5];
    t.with_mob(e, |m, cx| cx.push(mob::Action::PlaceCarried { by: m.id, pos: [6, -60, 6], state: grass }));
    assert_eq!(t.world.get_block(6, -60, 6), grass, "placed");
    assert_eq!(carried(&t.mobs.list[&e]), 0);
    // Not where an entity stands (the player).
    set_carried(t.mobs.list.get_mut(&e).unwrap(), grass);
    t.with_mob(e, |m, cx| cx.push(mob::Action::PlaceCarried { by: m.id, pos: [10, -60, 0], state: grass }));
    assert_ne!(t.world.get_block(10, -60, 0), grass, "not on the player");
    // With mob griefing off it never picks anything up.
    t.rules.set("mob_griefing", 0);
    let m = t.mobs.list.get_mut(&e).unwrap();
    set_carried(m, 0);
    m.pos = [0.5, -60.0, 0.5];
    run(&mut t, 1000);
    assert_eq!(carried(&t.mobs.list[&e]), 0);
}

#[test]
fn a_dead_enderman_drops_its_block_as_if_silk_touched() {
    let mut t = sim("enderman-drop");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let e = t.summon_nbt("enderman", [0.5, -60.0, 0.5], &nbt(r#"{carriedBlockState:{id:"minecraft:grass_block",properties:{snowy:"false"}}}"#)).unwrap();
    assert_eq!(carried(&t.mobs.list[&e]), st("grass_block", &[("snowy", "false")]));
    let saved = t.mob_nbt(e).unwrap();
    assert_eq!(saved.str("carriedBlockState"), Some("minecraft:grass_block"), "a default state is saved by its name alone");
    assert!(t.mobs.list[&e].b.requires_persistence(&t.mobs.list[&e]), "carrying makes it persistent");
    t.hurt_mob(e, 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 1);
    assert_eq!(items(&t, "grass_block"), 1, "grass, not dirt");
}

#[test]
fn endermen_go_for_endermites() {
    let mut t = sim("enderman-mites");
    night(&mut t);
    let (p, _rp) = join(&mut t, [12.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let e = t.summon("enderman", [0.5, -60.0, 0.5]).unwrap();
    let mite = t.summon("endermite", [4.5, -60.0, 0.5]).unwrap();
    t.mobs.list.get_mut(&mite).unwrap().no_ai = true;
    let mut targeted = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if t.mobs.list.get(&e).is_some_and(|m| m.target == Some(mite)) || !t.mobs.list.contains_key(&mite) {
            targeted = true;
            break;
        }
    }
    assert!(targeted, "it went for the endermite");
    assert!(!stared_at(&t.mobs.list[&e]), "no stare needed");
}

#[test]
fn endermites_live_two_minutes_unless_persistent() {
    let mut t = sim("endermite-life");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    // A pen, so they can't wander more than 32 blocks off and despawn (vanilla checkDespawn).
    let stone = st("stone", &[]);
    for x in -2i32..=2 {
        for z in -2..=4 {
            if x.abs() == 2 || z == -2 || z == 4 {
                t.set_block(x, -60, z, stone, false);
                t.set_block(x, -59, z, stone, false);
            }
        }
    }
    let a = t.summon("endermite", [0.5, -60.0, 0.5]).unwrap();
    let b = t.summon_nbt("endermite", [0.5, -60.0, 2.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 2398);
    assert!(t.mobs.list.contains_key(&a));
    assert_eq!(t.mob_nbt(a).unwrap().int("Lifetime"), Some(2398));
    run(&mut t, 3);
    assert!(!t.mobs.list.contains_key(&a), "gone after 2400 ticks");
    assert!(t.mobs.list.contains_key(&b), "a persistent one stays");
}

#[test]
fn monsters_drop_vanilla_experience() {
    let mut t = sim("monster-xp");
    night(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let z = t.summon_nbt("zombie", [0.5, -60.0, 0.5], &nbt("{IsBaby:0b}")).unwrap();
    t.hurt_mob(z, 100.0, DamageKind::PlayerAttack, Some(p));
    let mite = t.summon("endermite", [0.5, -60.0, 4.5]).unwrap();
    t.hurt_mob(mite, 100.0, DamageKind::PlayerAttack, Some(p));
    let xp: u32 = t.entities.values().map(|e| if let Body::Xp { value, count } = &e.body { *value as u32 * *count as u32 } else { 0 }).sum();
    assert_eq!(xp, 5 + 3, "a zombie gives 5, an endermite 3");
}
