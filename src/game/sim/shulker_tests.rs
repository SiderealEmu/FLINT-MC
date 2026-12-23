//! Shulkers (mob/kinds/shulker.rs, sim/mobs/shulkers.rs) on the flat test world (players
//! stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::effect;
use crate::game::mob::Mob;
use crate::game::mob::kinds::shulker::{self, color, face, raw_peek};
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::{attr, id as ty, meta};

const DOWN: u8 = 0;
const UP: u8 = 1;
const EAST: u8 = 5;

fn calm(name: &str) -> TestSim {
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    s
}

pub(super) fn run(s: &mut Sim, n: u32) {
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

fn put(t: &mut Sim, [x, y, z]: [i32; 3], block: &str) {
    t.set_block(x, y, z, st(block, &[]), false);
}

fn at(t: &Sim, id: i32) -> &Mob {
    &t.mobs.list[&id]
}

fn shulkers(t: &Sim) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty::SHULKER && m.alive() && !m.removed).map(|m| m.id).collect()
}

/// Someone far enough away to be left alone, so that the mobs near them tick.
fn watcher(t: &mut Sim) -> i32 {
    let (p, _) = join(t, [30.5, -60.0, 0.5]);
    p
}

/// How far a shulker wants to be open, kept there.
fn open(t: &mut Sim, id: i32, percent: u8) {
    t.mobs.list.get_mut(&id).unwrap().data.set_byte(meta::SHULKER_PEEK, percent);
}

#[test]
fn it_sits_in_the_middle_of_a_block_and_holds_on_to_a_face() {
    let mut t = calm("shulker-sit");
    watcher(&mut t);
    let s = t.summon_nbt("shulker", [2.2, -59.7, 3.9], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(at(&t, s).pos, [2.5, -60.0, 3.5]);
    run(&mut t, 5);
    let m = at(&t, s);
    assert_eq!((m.pos, face(m), m.max_health(), color(m)), ([2.5, -60.0, 3.5], DOWN, 30.0, 16));
    // The ground goes, but there is a block over it.
    put(&mut t, [2, -59, 3], "stone");
    put(&mut t, [2, -61, 3], "air");
    run(&mut t, 1);
    assert_eq!((at(&t, s).pos, face(at(&t, s))), ([2.5, -60.0, 3.5], UP));
    // Then one at its side: with two to choose from it takes the first.
    put(&mut t, [3, -60, 3], "stone");
    put(&mut t, [2, -59, 3], "air");
    run(&mut t, 1);
    assert_eq!(face(at(&t, s)), EAST);
    // A slab does not fill the face.
    put(&mut t, [3, -60, 3], "stone_slab");
    run(&mut t, 1);
    assert_eq!((at(&t, s).pos, face(at(&t, s))), ([2.5, -60.0, 3.5], EAST), "without AI it can't teleport");
}

#[test]
fn without_a_face_to_hold_it_teleports_to_one() {
    let mut t = calm("shulker-teleport");
    watcher(&mut t);
    let s = t.summon("shulker", [2.5, -60.0, 3.5]).unwrap();
    run(&mut t, 1);
    open(&mut t, s, 30);
    put(&mut t, [2, -61, 3], "air");
    for _ in 0..400 {
        run(&mut t, 1);
        if at(&t, s).pos != [2.5, -60.0, 3.5] {
            break;
        }
    }
    let m = at(&t, s);
    assert!(m.pos != [2.5, -60.0, 3.5], "it left");
    assert_eq!(raw_peek(m), 0, "closed");
    let d: Vec<f64> = (0..3).map(|a| (m.pos[a] - [2.5, -60.0, 3.5][a]).abs()).collect();
    assert!(d.iter().all(|&d| d <= 8.0), "eight blocks a jump: {d:?}");
    assert_eq!((m.pos[0] - m.pos[0].floor(), m.pos[1] - m.pos[1].floor()), (0.5, 0.0));
    let (p, f) = (m.block_pos(), face(m));
    let step = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]][f as usize];
    let held = t.world.get_block(p[0] + step[0], p[1] + step[1], p[2] + step[2]);
    assert!(held != 0, "there is a block where it holds on");
}

#[test]
fn the_shell_opens_as_vanilla_does_and_lifts_what_is_on_it() {
    let mut t = calm("shulker-lid");
    watcher(&mut t);
    let s = t.summon_nbt("shulker", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let cow = t.summon_nbt("cow", [0.5, -58.9, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let top = |t: &Sim| at(t, s).bb().max[1];
    run(&mut t, 2);
    assert_eq!(top(&t), -59.0, "a closed shell fills the block");
    t.mobs.list.get_mut(&cow).unwrap().pos[1] = -59.0;
    open(&mut t, s, 100);
    let mut last = -59.0;
    for tick in 1..=20 {
        run(&mut t, 1);
        let peek = 0.05 * tick as f64;
        let lid = 0.5 - ((0.5 + peek) * std::f64::consts::PI).sin() * 0.5;
        assert!((top(&t) - (-59.0 + lid)).abs() < 1e-3, "tick {tick}: {}", top(&t));
        assert!(top(&t) >= last);
        last = top(&t);
        assert!((at(&t, cow).pos[1] - top(&t)).abs() < 1e-3, "tick {tick}: the cow is on the lid: {}", at(&t, cow).pos[1]);
    }
    assert_eq!(top(&t), -58.0, "wide open it is two blocks tall");
    assert!((at(&t, s).eye()[1] - -59.0).abs() < 1e-6, "with its eyes at the top of the lower half");
    // Closing pulls nobody down.
    open(&mut t, s, 0);
    run(&mut t, 20);
    assert_eq!((top(&t), at(&t, cow).pos[1].round()), (-59.0, -58.0));
    // On a wall the lid goes sideways, and other shulkers stay where they are.
    put(&mut t, [0, -58, 8], "stone");
    let w = t.summon_nbt("shulker", [1.5, -58.0, 8.5], &nbt("{NoAI:1b,AttachFace:4b}")).unwrap();
    run(&mut t, 1);
    open(&mut t, w, 100);
    run(&mut t, 20);
    let b = at(&t, w).bb();
    assert_eq!((b.min, b.max), ([1.0, -58.0, 8.0], [3.0, -57.0, 9.0]));
}

#[test]
fn others_stand_on_it_and_cannot_walk_through() {
    let mut t = calm("shulker-solid");
    watcher(&mut t);
    let s = t.summon_nbt("shulker", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let stand = t.summon("armor_stand", [0.5, -57.0, 0.5]).unwrap();
    let mut low = 0.0_f64;
    for _ in 0..40 {
        run(&mut t, 1);
        low = low.min(at(&t, stand).pos[1]);
    }
    assert!((low - -59.0).abs() < 1e-6, "it landed on the shell: {low}");
    assert_eq!(at(&t, s).pos, [0.5, -60.0, 0.5]);
}

#[test]
fn a_shell_that_closed_has_more_armour_and_arrows_bounce_off() {
    let mut t = calm("shulker-armour");
    watcher(&mut t);
    let s = t.summon("shulker", [0.5, -60.0, 0.5]).unwrap();
    // Let it peek once.
    let mut peeked = false;
    for _ in 0..4000 {
        run(&mut t, 1);
        let open = raw_peek(at(&t, s)) == 30;
        assert_eq!(at(&t, s).attr(attr::ARMOR), if open || !peeked { 0.0 } else { 20.0 });
        peeked |= open;
        if peeked && !open {
            break;
        }
    }
    assert!(peeked && raw_peek(at(&t, s)) == 0, "it looked out and closed again");
    let shoot = |t: &mut Sim| {
        let id = t.add_mob(pj::new(ty::ARROW, [0.5, -59.5, 4.5]));
        t.hurt_mob(s, 6.0, DamageKind::Arrow, Some(id))
    };
    assert!(!shoot(&mut t), "closed");
    assert_eq!(at(&t, s).health, 30.0);
    let open_it = |t: &mut Sim| t.with_mob(s, |m, cx| shulker::set_raw_peek(m, cx, 30));
    open_it(&mut t);
    assert_eq!(at(&t, s).attr(attr::ARMOR), 0.0);
    assert!(shoot(&mut t), "open");
    assert!(at(&t, s).health < 30.0);
}

#[test]
fn it_opens_and_shoots_bullets_that_make_players_float() {
    let mut t = calm("shulker-shoot");
    // (Within 8 blocks it now and then closes just to look at the player.)
    let (p, _rx) = join(&mut t, [0.5, -60.0, 12.5]);
    let s = t.summon("shulker", [0.5, -60.0, 0.5]).unwrap();
    // Only its own: a bullet that turns round and hits it makes a second shulker, which shoots too.
    let shooter = at(&t, s).uuid;
    let (mut shots, mut opened) = (Vec::new(), 0);
    for tick in 1..=400 {
        run(&mut t, 1);
        if raw_peek(at(&t, s)) == 100 && opened == 0 {
            opened = tick;
        }
        for m in t.mobs.list.values().filter(|m| m.ty == ty::SHULKER_BULLET && pj::proj(m).unwrap().owner == Some(shooter)) {
            if !shots.iter().any(|&(id, _)| id == m.id) {
                shots.push((m.id, tick));
            }
        }
        if t.players[&p].effects.iter().any(|e| e.id == effect::LEVITATION) {
            break;
        }
    }
    assert!(opened > 0 && !shots.is_empty(), "opened at {opened}, shots {shots:?}");
    assert!((18..=22).contains(&(shots[0].1 - opened)), "the first after a second: {opened} {shots:?}");
    for w in shots.windows(2) {
        assert!(w[1].1 - w[0].1 >= 20 && w[1].1 - w[0].1 <= 111, "{shots:?}");
    }
    let e = t.players[&p].effects.iter().find(|e| e.id == effect::LEVITATION).expect("levitation");
    assert_eq!((e.amplifier, e.duration), (0, 200));
}

#[test]
fn another_shulkers_bullet_may_leave_a_new_one_behind() {
    let mut t = calm("shulker-more");
    watcher(&mut t);
    // It finds a place about one time in four.
    let (mut news, mut tries, mut stayed) = (0, 0, 0);
    for n in 0..400 {
        if tries == 6 {
            break;
        }
        let x = 0.5 + (n % 3) as f64;
        let s = t.summon_nbt("shulker", [x, -60.0, 0.5], &nbt("{Color:3b}")).unwrap();
        run(&mut t, 1);
        t.with_mob(s, |m, cx| shulker::set_raw_peek(m, cx, 100));
        let from = at(&t, s).pos;
        let bullet = t.add_mob(pj::new(ty::SHULKER_BULLET, [x, -59.5, 3.5]));
        assert!(t.hurt_mob(s, 4.0, DamageKind::MobProjectile, Some(bullet)));
        run(&mut t, 1);
        let all = shulkers(&t);
        if at(&t, s).pos != from {
            tries += 1;
            // Alone in the area it always leaves one, with its colour, where it was (which
            // moves on at once if the first is in its way there).
            if let Some(&new) = all.iter().find(|&&o| o != s) {
                assert_eq!(color(at(&t, new)), 3);
                stayed += (at(&t, new).pos == from) as u32;
                news += 1;
            }
        }
        for id in all {
            t.mobs.list.get_mut(&id).unwrap().removed = true;
        }
        run(&mut t, 1);
        t.mobs.list.retain(|_, m| m.ty != ty::SHULKER_BULLET);
    }
    assert_eq!((news, tries), (6, 6));
    assert!(stayed >= 4, "{stayed}");
}

#[test]
fn colour_face_and_peek_are_saved() {
    let mut t = calm("shulker-save");
    watcher(&mut t);
    put(&mut t, [0, -58, 0], "stone");
    let s = t.summon_nbt("shulker", [1.5, -58.0, 0.5], &nbt("{NoAI:1b,AttachFace:4b,Color:14b,Peek:30b}")).unwrap();
    run(&mut t, 10);
    let m = at(&t, s);
    assert_eq!((face(m), color(m), raw_peek(m)), (4, 14, 30));
    let saved = crate::game::mob::save::save(m);
    assert_eq!((saved.int("AttachFace"), saved.int("Color"), saved.int("Peek")), (Some(4), Some(14), Some(30)));
    // Teleported by a command it lands in the middle of a block, open as it was.
    t.shift_mob(s, [5.9, -60.0, 5.1]);
    run(&mut t, 1);
    let m = at(&t, s);
    assert_eq!((m.pos, raw_peek(m), face(m)), ([5.5, -60.0, 5.5], 30, DOWN));
}

#[test]
fn a_mob_drops_what_its_own_loot_table_says() {
    let mut t = calm("mob-own-loot");
    watcher(&mut t);
    let names = |t: &mut Sim| -> Vec<&'static str> {
        let v = t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name) } else { None }).collect();
        t.entities.clear();
        v
    };
    for (table, expect) in [("minecraft:empty", None), ("entities/snow_golem", Some("snowball")), ("entities/iron_golem", Some("iron_ingot"))] {
        let c = t.summon_nbt("chicken", [0.5, -60.0, 0.5], &nbt(&format!("{{DeathLootTable:\"{table}\",DeathLootTableSeed:7L}}"))).unwrap();
        let saved = crate::game::mob::save::save(at(&t, c));
        assert_eq!((saved.int("DeathLootTableSeed"), saved.str("DeathLootTable").is_some()), (Some(7), true));
        // (A snow golem drops 0 to 15.)
        t.hurt_mob(c, 1000.0, DamageKind::Kill, None);
        let got = names(&mut t);
        assert!(got.iter().all(|g| Some(*g) == expect || expect == Some("iron_ingot") && *g == "poppy"), "{table}: {got:?}");
        assert!(expect != Some("iron_ingot") || got.contains(&"iron_ingot"), "{got:?}");
    }
}

#[test]
fn an_opening_shulker_box_pushes_what_lies_on_it() {
    let mut t = calm("box-lid");
    put(&mut t, [0, -60, 0], "shulker_box");
    t.set_block(3, -60, 0, st("shulker_box", &[("facing", "east")]), false);
    let stack = || ItemStack::new(crate::data::items::item_id("apple").unwrap(), 1);
    let on = t.spawn_entity([0.5, -59.0, 0.5], [0.0; 3], Body::Item { stack: stack(), pickup_delay: 10 });
    let beside = t.spawn_entity([4.2, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack(), pickup_delay: 10 });
    for p in [[0, -60, 0], [3, -60, 0]] {
        t.lid(p, 1, None);
    }
    for _ in 0..10 {
        t.tick_box_lids();
    }
    let (a, b) = (t.entities[&on].pos, t.entities[&beside].pos);
    assert!((a[1] - -58.0).abs() < 0.15, "{a:?}");
    assert!((b[0] - 5.13).abs() < 0.15 && b[1] == -60.0, "{b:?}");
    // Things come to rest on the raised lid, half a block up; one on its way there stops.
    for _ in 0..60 {
        t.tick_entities();
    }
    let on_lid = t.entities[&on].pos;
    assert!((on_lid[1] - -58.5).abs() < 0.01, "{on_lid:?}");
    assert!(t.entities[&beside].pos[0] >= 5.0, "{:?}", t.entities[&beside].pos);
    let (a, b) = (on_lid, t.entities[&beside].pos);
    // It stays open without moving anything, and closing moves nothing either.
    t.tick_box_lids();
    t.lid([0, -60, 0], -1, None);
    t.lid([3, -60, 0], -1, None);
    for _ in 0..12 {
        t.tick_box_lids();
    }
    assert_eq!((t.entities[&on].pos, t.entities[&beside].pos), (a, b));
    assert!(t.eng.box_lids.is_empty());
    for _ in 0..60 {
        t.tick_entities();
    }
    assert!((t.entities[&on].pos[1] - -59.0).abs() < 0.01, "the lid went down again");
    // A boat in front of the lid keeps it shut, an item does not.
    let state = t.bs([0, -60, 0]);
    assert!(!t.lid_blocked([0, -60, 0], state));
    t.summon_nbt("oak_boat", [0.5, -58.9, 0.5], &Default::default()).unwrap();
    assert!(t.lid_blocked([0, -60, 0], state));
    put(&mut t, [4, -60, 0], "stone");
    assert!(t.lid_blocked([3, -60, 0], t.bs([3, -60, 0])));
}

/// Bedrock's shulker box has no state for the way it faces: its block actor tells, with the
/// block and in the chunk (as Mojang's server sends it).
#[test]
fn bedrock_is_told_which_way_a_box_faces() {
    let mut t = calm("shulker_facing");
    t.set_block(3, -60, 5, st("red_shulker_box", &[("facing", "west")]), true);
    let actor = |t: &TestSim| crate::world::encode::bedrock_block_actor(3, -60, 5, t.bs([3, -60, 5]), None).unwrap();
    let a = actor(&t);
    assert_eq!((a.str("id"), a.int("facing")), (Some("ShulkerBox"), Some(4)));
    let (_, tail) = t.world.read_chunk(crate::world::ChunkPos { x: 0, z: 0 }, |c| crate::world::encode::bedrock_tail(c, crate::world::ChunkPos { x: 0, z: 0 }));
    let mut nbt = Vec::new();
    crate::nbt::write_bedrock_network(&a, &mut nbt);
    assert!(tail.windows(nbt.len()).any(|w| w == nbt), "in the chunk too");
}

/// `ShulkerBoxBlock.getBlockSupportShape`: an open box holds things up on its back alone and
/// is no redstone conductor.
#[test]
fn an_open_shulker_box_lets_go_of_what_hangs_on_it() {
    let mut t = calm("box-sides");
    for (at, facing, back) in [([0, -58, 0], "up", 0), ([8, -58, 0], "east", 4), ([16, -58, 0], "north", 3), ([24, -58, 0], "down", 1)] {
        t.set_block(at[0], at[1], at[2], st("shulker_box", &[("facing", facing)]), false);
        let around: Vec<(u8, [i32; 3], u16)> = (0..6)
            .map(|d| {
                let button = match d {
                    0 => st("stone_button", &[("face", "ceiling")]),
                    1 => st("stone_button", &[("face", "floor")]),
                    d => st("stone_button", &[("face", "wall"), ("facing", kind::DIR_NAMES[d as usize])]),
                };
                (d, update::rel(at, d), button)
            })
            .collect();
        for &(_, p, b) in &around {
            t.set_block(p[0], p[1], p[2], b, false);
        }
        t.lid(at, 1, None);
        t.tick_box_lids();
        for &(d, p, b) in &around {
            assert_eq!(t.bs(p), if d == back { b } else { ids::AIR }, "{facing}, side {d}");
        }
        // A new one holds on again once the box is shut.
        let (p, b) = around.iter().find(|a| a.0 != back).map(|a| (a.1, a.2)).unwrap();
        assert!(!place::can_survive(&t.world, p[0], p[1], p[2], b));
        for _ in 0..12 {
            t.tick_box_lids();
        }
        t.lid(at, -1, None);
        for _ in 0..12 {
            t.tick_box_lids();
        }
        assert!(place::can_survive(&t.world, p[0], p[1], p[2], b));
    }
    // A torch below powers the box, and the box the lamp beside it, but only while shut.
    t.set_block_flags([0, -60, 9], st("redstone_torch", &[]), 3);
    t.set_block_flags([0, -59, 9], st("shulker_box", &[("facing", "up")]), 3);
    t.put([1, -59, 9], st("redstone_lamp", &[]));
    t.run(2);
    assert_eq!(t.prop([1, -59, 9], "lit"), "true");
    t.lid([0, -59, 9], 1, None);
    t.tick_box_lids();
    t.run(6);
    assert_eq!(t.prop([1, -59, 9], "lit"), "false");
    for _ in 0..12 {
        t.tick_box_lids();
    }
    t.lid([0, -59, 9], -1, None);
    for _ in 0..12 {
        t.tick_box_lids();
    }
    t.run(2);
    assert_eq!(t.prop([1, -59, 9], "lit"), "true");
}

/// `Shulker.teleportSomewhere` out of a boat, with somebody on its back: it is where it went, and
/// they step down where it was.
#[test]
fn it_teleports_out_of_a_boat_and_leaves_its_rider() {
    let mut t = calm("shulker-leaves-boat");
    watcher(&mut t);
    let boat = t.summon_nbt("oak_boat", [4.5, -60.0, 4.5], &nbt("{Passengers:[{id:shulker,Passengers:[{id:pig,NoAI:1b}]}]}")).unwrap();
    let s = t.passengers_of(boat)[0];
    let pig = t.passengers_of(s)[0];
    let was = at(&t, s).pos;
    let mut to = None;
    for _ in 0..50 {
        if t.with_mob(s, |m, cx| crate::game::mob::kinds::shulker::teleport(m, cx).then_some(m.pos)).flatten().is_some_and(|p| {
            to = Some(p);
            true
        }) {
            break;
        }
    }
    assert_eq!(Some(at(&t, s).pos), to);
    assert!(t.passengers_of(boat).is_empty() && t.vehicle_of(s).is_none() && t.vehicle_of(pig).is_none());
    assert!((0..3).all(|i| (at(&t, pig).pos[i] - was[i]).abs() < 2.0), "{was:?} {:?}", at(&t, pig).pos);
}
