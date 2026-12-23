//! Witches, phantoms and silverfish (mob/kinds/witch.rs, phantom.rs, silverfish.rs) on the
//! flat test world (players stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::effect;
use crate::game::mob::kinds::{phantom, silverfish, witch};
use crate::game::mob::slot;
use crate::game::mob::track::MobUpdate;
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
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect()
}

fn name_at(t: &Sim, x: i32, y: i32, z: i32) -> &'static str {
    registry().block_of(t.world.get_block(x, y, z)).name
}

#[test]
fn silverfish_crawl_out_of_infested_blocks() {
    let mut t = sim("silverfish-infested");
    night(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let infested = st("infested_stone", &[]);
    // A player breaks one by hand.
    t.set_block(3, -60, 0, infested, false);
    t.destroy_block(p, 3, -60, 0);
    let out = of_type(&t, ty::SILVERFISH);
    assert_eq!(out.len(), 1, "a silverfish crawls out");
    assert_eq!(t.mobs.list[&out[0]].pos, [3.5, -60.0, 0.5]);
    t.mobs.list.clear();
    // Silk Touch takes the block without waking it.
    let mut pick = stack("diamond_pickaxe", 1);
    let e = crate::game::enchant::by_key("silk_touch").unwrap();
    crate::game::enchant::write(&mut pick, "enchantments", &[(e.id, 1)]);
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, pick);
    t.set_block(3, -60, 0, infested, false);
    t.destroy_block(p, 3, -60, 0);
    assert!(of_type(&t, ty::SILVERFISH).is_empty(), "not with Silk Touch");
    // Anything else that breaks it with drops lets one out.
    t.set_block(3, -60, 0, infested, false);
    t.destroy_block_world([3, -60, 0], true, 512);
    assert_eq!(of_type(&t, ty::SILVERFISH).len(), 1);
    t.mobs.list.clear();
    // The block_drops rule holds them in.
    t.rules.set("block_drops", 0);
    t.set_block(3, -60, 0, infested, false);
    t.destroy_block_world([3, -60, 0], true, 512);
    assert!(of_type(&t, ty::SILVERFISH).is_empty());
    // The host block maps both ways, keeping deepslate's axis.
    let deep = st("deepslate", &[("axis", "x")]);
    let hidden = silverfish::infested_by_host(deep);
    assert_eq!(hidden, st("infested_deepslate", &[("axis", "x")]));
    assert_eq!(silverfish::host_by_infested(hidden), deep);
    assert!(silverfish::is_host(st("mossy_stone_bricks", &[])) && !silverfish::is_host(st("granite", &[])));
}

#[test]
fn a_hurt_silverfish_wakes_the_ones_hiding_nearby() {
    let mut t = sim("silverfish-friends");
    night(&mut t);
    let (p, _rp) = join(&mut t, [6.5, -60.0, 0.5]);
    let infested = st("infested_stone", &[]);
    let spots = [[2, -60, 3], [-3, -60, 1], [0, -60, -4], [4, -59, 4], [-2, -60, -2], [1, -60, 5]];
    for [x, y, z] in spots {
        t.set_block(x, y, z, infested, false);
    }
    let s = t.summon_nbt("silverfish", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 30);
    assert_eq!(of_type(&t, ty::SILVERFISH).len(), 1, "they stay hidden while nothing happens");
    // Hurt by a player: half a second later the blocks around break open, each time with an
    // even chance that the rest stay shut. Keep hurting it until all are out.
    let mut hits = 0;
    while spots.iter().any(|&[x, y, z]| name_at(&t, x, y, z) == "infested_stone") && hits < 40 {
        // (Back to its spot: each hit knocks it away from the player.)
        t.with_mob(s, |m, _| {
            m.invulnerable_time = 0;
            m.set_health(8.0);
            m.pos = [0.5, -60.0, 0.5];
            m.vel = [0.0; 3];
        });
        t.hurt_mob(s, 0.5, DamageKind::PlayerAttack, Some(p));
        run(&mut t, 14);
        hits += 1;
    }
    assert!(hits >= 2, "not all at once (an even chance to stop after each)");
    assert!(spots.iter().all(|&[x, y, z]| name_at(&t, x, y, z) == "air"), "the infested blocks broke open");
    assert_eq!(of_type(&t, ty::SILVERFISH).len(), 1 + spots.len(), "one silverfish out of each");
    // Without mob griefing the blocks turn back into stone and nothing comes out.
    t.mobs.list.retain(|id, _| *id == s);
    t.rules.set("mob_griefing", 0);
    t.set_block(2, -60, 3, infested, false);
    let mut tries = 0;
    while name_at(&t, 2, -60, 3) == "infested_stone" && tries < 10 {
        t.with_mob(s, |m, _| {
            m.invulnerable_time = 0;
            m.set_health(8.0);
            m.pos = [0.5, -60.0, 0.5];
            m.vel = [0.0; 3];
        });
        t.hurt_mob(s, 0.5, DamageKind::Magic, None);
        run(&mut t, 14);
        tries += 1;
    }
    assert_eq!(name_at(&t, 2, -60, 3), "stone", "magic wakes them too; the block is cleaned");
    assert_eq!(of_type(&t, ty::SILVERFISH).len(), 1);
}

#[test]
fn an_idle_silverfish_hides_in_stone() {
    let mut t = sim("silverfish-merge");
    night(&mut t);
    // A creative player keeps it from despawning without being a target.
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    // A pit of stone: nowhere to stroll, and stone on five sides.
    let stone = st("stone", &[]);
    let pit = [[0, -61, 0], [1, -60, 0], [-1, -60, 0], [0, -60, 1], [0, -60, -1], [1, -59, 0], [-1, -59, 0], [0, -59, 1], [0, -59, -1]];
    for [x, y, z] in pit {
        t.set_block(x, y, z, stone, false);
    }
    let s = t.summon("silverfish", [0.5, -60.0, 0.5]).unwrap();
    let mut gone = false;
    for _ in 0..600 {
        run(&mut t, 1);
        if !t.mobs.list.contains_key(&s) {
            gone = true;
            break;
        }
    }
    assert!(gone, "it went into a block");
    let infested = pit.iter().filter(|&&[x, y, z]| name_at(&t, x, y, z) == "infested_stone").count();
    assert_eq!(infested, 1, "which is infested now");
    // Not with mob griefing off.
    t.rules.set("mob_griefing", 0);
    let s = t.summon("silverfish", [0.5, -60.0, 0.5]).unwrap();
    run(&mut t, 300);
    assert!(t.mobs.list.contains_key(&s), "it stays out when mobs may not change blocks");
}

#[test]
fn witches_throw_potions_at_players() {
    let mut t = sim("witch-throw");
    night(&mut t);
    let (p, _rp) = join(&mut t, [9.5, -60.0, 0.5]);
    // Walls keep it within its 16 blocks of the player: left alone it may stroll out of
    // range before it has seen them.
    let stone = st("stone", &[]);
    for x in -3..=13 {
        for z in -4..=4 {
            if x == -3 || x == 13 || z == -4 || z == 4 {
                for y in -60..=-58 {
                    t.set_block(x, y, z, stone, false);
                }
            }
        }
    }
    let w = t.summon_nbt("witch", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&w].max_health(), 26.0);
    // How soon it sees the player and whether it stops for a drink differ from run to run,
    // so it throws until three potions were seen and one has landed (the player's health
    // is topped up meanwhile).
    let (mut potions, mut thrown_at, mut landed) = (Vec::new(), Vec::new(), false);
    for tick in 0..4000 {
        run(&mut t, 1);
        for id in of_type(&t, ty::SPLASH_POTION) {
            if !potions.contains(&id) {
                potions.push(id);
                thrown_at.push(tick);
            }
        }
        let pl = t.players.get_mut(&p).unwrap();
        landed |= pl.health < 20.0 || [effect::SLOWNESS, effect::POISON, effect::WEAKNESS].iter().any(|&e| pl.effect(e).is_some());
        pl.health = 20.0;
        if potions.len() >= 3 && landed {
            break;
        }
    }
    assert_eq!(t.mobs.list[&w].target, Some(p), "it goes for the player");
    assert!(potions.len() >= 3, "it keeps throwing: {}", potions.len());
    assert!(thrown_at.windows(2).all(|w| w[1] - w[0] >= 60), "a potion every three seconds at most: {thrown_at:?}");
    assert!(landed, "the potions land");
}

#[test]
fn witches_drink_potions_and_resist_magic() {
    let mut t = sim("witch-drink");
    night(&mut t);
    let (p, mut rp) = join(&mut t, [9.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let w = t.summon_nbt("witch", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:0b}")).unwrap();
    // The player is told of it before it can reach for anything: a witch that drinks in its
    // first tick (1 in 20 once it is hurt) comes along with the bottle in its hand.
    run(&mut t, 1);
    // Magic does 15% of its harm.
    assert!(t.hurt_mob(w, 10.0, DamageKind::Magic, None));
    assert!((t.mobs.list[&w].health - 24.5).abs() < 1e-4, "health {}", t.mobs.list[&w].health);
    // Hurt, it drinks a healing potion sooner or later, walking slower meanwhile.
    t.with_mob(w, |m, _| m.set_health(6.0));
    let mut drank = false;
    for _ in 0..600 {
        run(&mut t, 1);
        let m = &t.mobs.list[&w];
        if witch::is_drinking(m) {
            drank = true;
            assert_eq!(m.equipment[slot::MAINHAND].info().name, "potion", "the potion is in its hand");
            assert!(m.attrs.modifier(attr::MOVEMENT_SPEED, "minecraft:drinking").is_some(), "slower while drinking");
            break;
        }
    }
    assert!(drank, "it reaches for a potion");
    // The players watching are shown the bottle a tick later (`handleEquipmentChanges`).
    run(&mut t, 1);
    let mut shown = false;
    while let Ok(e) = rp.try_recv() {
        if let Event::MobUpdates(list) = &*e {
            shown |= list.iter().any(|u| matches!(u, MobUpdate::Equipment { id, slots } if *id == w && slots.iter().any(|(s, i)| *s as usize == slot::MAINHAND && i.info().name == "potion")));
        }
    }
    assert!(shown, "viewers get the potion in its hand");
    run(&mut t, 40);
    let m = &t.mobs.list[&w];
    assert!(!witch::is_drinking(m) || m.health > 6.0, "the first potion is down");
    assert!(m.health >= 10.0, "healing gives 4 health back: {}", m.health);
    // On fire it drinks fire resistance.
    t.with_mob(w, |m, _| {
        m.set_health(26.0);
        m.fire_ticks = 2000;
    });
    let mut resistant = false;
    for _ in 0..400 {
        run(&mut t, 1);
        t.with_mob(w, |m, _| m.set_health(26.0));
        if t.mobs.list[&w].has_effect(effect::FIRE_RESISTANCE) {
            resistant = true;
            break;
        }
    }
    assert!(resistant, "fire resistance when burning");
    let m = &t.mobs.list[&w];
    assert!(m.equipment[slot::MAINHAND].is_empty() && m.attrs.modifier(attr::MOVEMENT_SPEED, "minecraft:drinking").is_none());
}

#[test]
fn phantoms_circle_then_swoop_at_players() {
    let mut t = sim("phantom-swoop");
    night(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let f = t.summon_nbt("phantom", [0.5, -45.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    // A creative player is left alone: it circles its anchor, staying in the air.
    let start = t.mobs.list[&f].pos;
    let mut far = 0.0_f64;
    for _ in 0..200 {
        run(&mut t, 1);
        let m = &t.mobs.list[&f];
        far = far.max(((m.pos[0] - start[0]).powi(2) + (m.pos[2] - start[2]).powi(2)).sqrt());
        assert!(m.pos[1] > -58.0, "it stays up: {:?}", m.pos);
    }
    assert!(far > 4.0, "it flies in circles: {far}");
    assert_eq!(t.mobs.list[&f].target, None);
    assert_eq!(t.mobs.list[&f].attrs.base(attr::ATTACK_DAMAGE), 2.0, "a size 0 phantom bites for 2");
    // A survival player gets swooped at and bitten.
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let mut targeted = false;
    for _ in 0..1200 {
        run(&mut t, 1);
        targeted |= t.mobs.list[&f].target == Some(p);
        if t.players[&p].health < 20.0 {
            break;
        }
    }
    assert!(targeted, "it picks the player");
    assert!(t.players[&p].health < 20.0, "and bites");
    // It climbs away again.
    run(&mut t, 60);
    assert!(t.mobs.list[&f].pos[1] > -59.0);
}

#[test]
fn cats_scare_phantoms_off() {
    let mut t = sim("phantom-cat");
    night(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.summon_nbt("cat", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let f = t.summon_nbt("phantom", [0.5, -52.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let mut targeted = false;
    for _ in 0..600 {
        run(&mut t, 1);
        targeted |= t.mobs.list[&f].target == Some(p);
    }
    assert!(targeted, "it still looks at the player");
    assert_eq!(t.players[&p].health, 20.0, "but never dives with a cat about");
}

#[test]
fn phantom_sizes_scale_the_box_and_the_bite() {
    let mut t = sim("phantom-size");
    night(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let f = t.summon_nbt("phantom", [0.5, -45.0, 0.5], &nbt("{size:3,anchor_pos:[I;4,-30,7]}")).unwrap();
    let m = &t.mobs.list[&f];
    assert_eq!(phantom::size(m), 3);
    assert_eq!(m.attrs.base(attr::ATTACK_DAMAGE), 9.0, "6 + size");
    assert!((m.width() - 0.9_f32 as f64 * 1.45_f32 as f64).abs() < 1e-4, "width {}", m.width());
    let saved = t.mob_nbt(f).unwrap();
    assert_eq!(saved.int("size"), Some(3));
    assert_eq!(saved.get("anchor_pos"), Some(&crate::nbt::Tag::IntArray(vec![4, -30, 7])));
    // A summoned one anchors five blocks above where it appears, and sizes clamp to 64.
    let g = t.summon("phantom", [10.5, -45.0, 0.5]).unwrap();
    assert_eq!(t.mob_nbt(g).unwrap().get("anchor_pos"), Some(&crate::nbt::Tag::IntArray(vec![10, -40, 0])));
    t.with_mob(g, |m, _| phantom::set_size(m, 100));
    assert_eq!(phantom::size(&t.mobs.list[&g]), 64);
}
