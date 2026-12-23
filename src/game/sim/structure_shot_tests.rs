//! Shots at moving structures, and hoppers beside them (plugin API 0.84), on the flat test world
//! (grass top at y = -61). The last test is with the example `wagon`.

use super::environment_tests::join;
use super::projectile_block_tests::launch;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::Mob;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::{self as pl, Host};

type P3 = [f64; 3];
const EAST: P3 = [1.0, 0.0, 0.0];
const DOWN: &[(&str, &str)] = &[("facing", "down")];

fn vec3(x: f64, y: f64, z: f64) -> pl::Vec3 {
    pl::Vec3 { x, y, z }
}

fn block(x: i32, y: i32, z: i32, b: &str) -> pl::StructureBlock {
    pl::StructureBlock { x, y, z, block: format!("minecraft:{b}") }
}

fn world(name: &str) -> TestSim {
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    join(&mut s, [0.5, -60.0, 20.5]);
    s
}

/// A structure with the middle of the block it turns round at `at`.
fn ship(s: &mut Sim, at: P3, blocks: &[pl::StructureBlock], solid: bool) -> i32 {
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0 };
    let id = s.spawn_structure(blocks, at).unwrap();
    s.set_structure_solid(id, solid).unwrap();
    id
}

/// A wall of stone, 3 blocks wide and high, its middle at `at`.
fn wall(s: &mut Sim, at: P3) -> i32 {
    let blocks: Vec<_> = (0..9).map(|i| block(0, i / 3 - 1, i % 3 - 1, "stone")).collect();
    ship(s, at, &blocks, true)
}

fn drive(s: &mut Sim, id: i32, v: P3, degrees: f64) {
    s.drive_structure(id, pl::StructureMotion { velocity: vec3(v[0], v[1], v[2]), axis: vec3(0.0, 1.0, 0.0), degrees }).unwrap();
}

fn run(s: &mut TestSim, ticks: u32) {
    (0..ticks).for_each(|_| s.run_tick());
}

fn shot(s: &Sim, id: i32) -> Option<&Mob> {
    s.mobs.list.get(&id).map(|m| &**m).filter(|m| !m.removed)
}

fn sticks(s: &Sim, id: i32) -> bool {
    shot(s, id).and_then(pj::proj).is_some_and(|p| p.in_ground && p.stuck.is_some())
}

fn close(a: P3, b: P3) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 0.02)
}

/// An arrow sticks in the wall of a structure and goes where that goes, however it turns; it
/// falls when its block is taken away, and flies through a structure that is not solid.
#[test]
fn arrows_stick_in_structures_and_go_along() {
    let mut s = world("shots-stick");
    let id = wall(&mut s, [6.5, -57.5, 0.5]);
    let ghost = ship(&mut s, [3.5, -57.5, 0.5], &[block(0, 0, 0, "stone")], false);
    let arrow = launch(&mut s, ty::ARROW, [0.5, -57.5, 0.5], EAST, 2.0);
    run(&mut s, 6);
    assert!(sticks(&s, arrow) && s.mobs.list.contains_key(&ghost));
    // (Drawn back by 0.05 from the face at x = 6.)
    assert!(close(shot(&s, arrow).unwrap().pos, [5.95, -57.5, 0.5]), "{:?}", shot(&s, arrow).unwrap().pos);
    let on = pj::proj(shot(&s, arrow).unwrap()).unwrap().stuck.unwrap();
    assert_eq!((on.structure, on.at), (id, [0, 0, 0]));

    drive(&mut s, id, [0.0, 0.1, 0.25], 0.0);
    run(&mut s, 20);
    drive(&mut s, id, [0.0; 3], 0.0);
    run(&mut s, 1);
    assert!(sticks(&s, arrow));
    assert!(close(shot(&s, arrow).unwrap().pos, [5.95, -55.5, 5.5]), "{:?}", shot(&s, arrow).unwrap().pos);
    // A quarter turn, seen from above against the clock: what was west of the middle is south.
    drive(&mut s, id, [0.0; 3], 4.5);
    run(&mut s, 20);
    drive(&mut s, id, [0.0; 3], 0.0);
    run(&mut s, 1);
    let a = shot(&s, arrow).unwrap();
    assert!(close(a.pos, [6.5, -55.5, 6.05]) || close(a.pos, [6.5, -55.5, 4.95]), "{:?}", a.pos);
    // It points at the wall as before (an arrow's angles: atan2(x, z)).
    let to = [a.yaw.to_radians().sin() as f64, a.yaw.to_radians().cos() as f64];
    assert!((to[0]).abs() < 0.01 && (to[1] * (5.5 - a.pos[2]).signum() - 1.0).abs() < 0.01, "{:?} at {:?}", a.yaw, a.pos);

    // Who moves it away pulls it out.
    let there = shot(&s, arrow).unwrap().pos;
    s.mobs.list.get_mut(&arrow).unwrap().pos[0] -= 5.0;
    run(&mut s, 2);
    assert!(!sticks(&s, arrow));
    let m = s.mobs.list.get_mut(&arrow).unwrap();
    (m.pos, m.vel) = (there, [0.0; 3]);
    pj::set_in_ground(m, true);
    // Which structure it is in is not saved: it finds that out when it is there again.
    pj::proj_mut(s.mobs.list.get_mut(&arrow).unwrap()).unwrap().stuck = None;
    run(&mut s, 2);
    assert!(sticks(&s, arrow) && pj::proj(shot(&s, arrow).unwrap()).unwrap().stuck.unwrap().at == [0; 3]);
    // (`launch` lets nothing fall.)
    s.mobs.list.get_mut(&arrow).unwrap().no_gravity = false;
    Host::set_structure_block(&mut *s, pl::StructurePos { structure: id, x: 0, y: 0, z: 0 }, None).unwrap();
    run(&mut s, 30);
    let a = shot(&s, arrow).unwrap();
    assert!(!sticks(&s, arrow) && a.pos[1] < -59.0, "it lies on the ground: {:?}", a.pos);
}

/// Nothing slips through a structure that is fast, and one that is put down has the arrows in
/// its blocks still.
#[test]
fn fast_structures_and_those_put_down() {
    let mut s = world("shots-fast");
    let id = wall(&mut s, [20.5, -57.5, 0.5]);
    drive(&mut s, id, [-1.6, 0.0, 0.0], 0.0);
    // (It crosses the way of the wall in the middle of a tick, and hardly moves itself.)
    let slow = launch(&mut s, ty::ARROW, [10.3, -57.5, 0.5], EAST, 0.05);
    let away = launch(&mut s, ty::ARROW, [16.3, -57.5, 1.2], [-1.0, 0.0, 0.0], 1.0);
    run(&mut s, 9);
    assert!(sticks(&s, slow) && sticks(&s, away), "{:?} {:?}", shot(&s, slow).map(|m| m.pos), shot(&s, away).map(|m| m.pos));
    let x = s.mobs.list[&id].pos[0];
    let at = |s: &Sim, a: i32| shot(s, a).unwrap().pos[0] - x;
    // The wall came up to the one from its west side and caught the other from behind: both are
    // in its west face.
    assert!((at(&s, slow) + 0.55).abs() < 0.03 && (at(&s, away) + 0.5).abs() < 0.2, "{} {}", at(&s, slow), at(&s, away));

    drive(&mut s, id, [0.0; 3], 0.0);
    s.move_structure(id, vec3(8.5, -57.5, 0.5), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 0).unwrap();
    run(&mut s, 2);
    s.land_structure(id).unwrap();
    run(&mut s, 5);
    let a = shot(&s, slow).unwrap();
    assert!(pj::proj(a).is_some_and(|p| p.in_ground && p.stuck.is_none()), "it is in the block of the world");
    assert!(close(a.pos, [7.95, -57.5, 0.5]), "{:?}", a.pos);
}

/// What else flies: a snowball bursts, a fireball goes off, a pearl takes its thrower along.
#[test]
fn other_shots_hit_structures_too() {
    let mut s = world("shots-other");
    wall(&mut s, [6.5, -57.5, 0.5]);
    for kind in [ty::SNOWBALL, ty::SMALL_FIREBALL, ty::WIND_CHARGE, ty::SHULKER_BULLET, ty::LLAMA_SPIT] {
        let id = launch(&mut s, kind, [2.5, -57.5, 0.5], EAST, 1.0);
        run(&mut s, 8);
        assert!(shot(&s, id).is_none(), "{kind} flew on: {:?}", shot(&s, id).map(|m| m.pos));
    }
    // (And a fire does not hang in the air there.)
    assert!((4..=6).all(|x| s.bs([x, -58, 0]) == 0));
    let beside = launch(&mut s, ty::SNOWBALL, [2.5, -57.5, 3.5], EAST, 1.0);
    run(&mut s, 8);
    assert!(shot(&s, beside).is_some_and(|m| m.pos[0] > 7.0));
}

fn filled(s: &mut Sim, at: [i32; 3], block: &str, props: &[(&str, &str)], things: &[(usize, &str, u8)]) {
    s.set_block(at[0], at[1], at[2], st(block, props), false);
    s.load_container(at);
    for (slot, name, n) in things {
        s.containers.get_mut(&at).unwrap().items[*slot] = ItemStack::new(items::item_id(name).unwrap(), *n);
    }
}

/// How many items are in a block of the world, and in one of a structure.
fn inside(s: &Sim, at: [i32; 3]) -> u32 {
    s.containers[&at].items.iter().map(|i| i.count as u32).sum()
}
fn aboard(s: &mut Sim, structure: i32, [x, y, z]: [i32; 3]) -> u32 {
    s.structure_container(pl::StructurePos { structure, x, y, z }).unwrap().into_iter().flatten().map(|i| i.count as u32).sum()
}

/// Hoppers fill and empty the barrel of a structure that lets them, when it is there.
#[test]
fn hoppers_reach_what_a_structure_holds() {
    let mut s = world("shots-hoppers");
    let blocks = [block(0, 0, 0, "barrel"), block(1, 0, 0, "furnace"), block(2, 0, 0, "stone")];
    let id = ship(&mut s, [4.5, -57.5, 0.5], &blocks, false);
    let (over, under) = ([4, -57, 0], [4, -59, 0]);
    filled(&mut s, over, "hopper", DOWN, &[(0, "dirt", 5)]);
    filled(&mut s, under, "hopper", DOWN, &[]);
    run(&mut s, 30);
    assert_eq!((inside(&s, over), aboard(&mut s, id, [0; 3])), (5, 0), "it was not said to let them");
    s.set_structure_hoppers(id, true).unwrap();
    assert!(s.structure(id).unwrap().hoppers);
    run(&mut s, 80);
    assert_eq!((inside(&s, over), aboard(&mut s, id, [0; 3]), inside(&s, under)), (0, 0, 5), "in at the top, out at the bottom");

    // Fuel goes into a furnace from the side, and nothing else does.
    filled(&mut s, [5, -58, 1], "hopper", &[("facing", "north")], &[(0, "dirt", 3), (1, "coal", 2)]);
    run(&mut s, 40);
    assert_eq!((inside(&s, [5, -58, 1]), aboard(&mut s, id, [1, 0, 0])), (3, 2));

    // Away it goes, and those that wait sleep until it comes back.
    s.move_structure(id, vec3(4.5, -57.5, 6.5), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 10).unwrap();
    run(&mut s, 11);
    filled(&mut s, over, "hopper", DOWN, &[(0, "gravel", 1)]);
    run(&mut s, 40);
    assert_eq!(inside(&s, over), 1);
    assert!(s.tickers.rests(&over));
    // It is back at once, a quarter turn round and a quarter of a block off: the barrel is
    // still the one in that place. (Gliding there, the furnace would come by first.)
    let half = std::f64::consts::FRAC_1_SQRT_2;
    s.move_structure(id, vec3(4.7, -57.7, 0.3), pl::Turn { x: 0.0, y: half, z: 0.0, w: half }, 0).unwrap();
    run(&mut s, 30);
    let left = aboard(&mut s, id, [0; 3]);
    assert_eq!((inside(&s, over), left, inside(&s, under)), (0, 0, 6), "{:?}", s.containers[&under].machine);

    // A dropper puts things into it, too.
    s.set_block(under[0], under[1], under[2], 0, false);
    filled(&mut s, [3, -58, 0], "dropper", &[("facing", "east")], &[(0, "stick", 2)]);
    s.set_block(3, -59, 0, st("redstone_block", &[]), true);
    run(&mut s, 10);
    assert_eq!((inside(&s, [3, -58, 0]), aboard(&mut s, id, [0; 3])), (1, 1));
}

/// The example `wagon`: a hit on its target stops it, one more sends it on, and snowballs fly
/// through it.
#[test]
fn plugins_say_what_comes_of_a_shot() {
    let Some(settings) = pl::runtime_tests::settings_with("shots-wagon", &["wagon"]) else { return };
    let mut s = sim("shots-wagon");
    s.rules.set("spawn_mobs", 0);
    s.plugins.replace(Some(Box::new(pl::Runtime::load(&settings).expect("plugins load"))));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let snap = &s.players[&p].snap;
    let op = commands::admin::OpEntry { uuid: snap.uuid, name: snap.name.to_string(), level: 4, bypasses_limit: false };
    s.cmd.admin.ops.push(op);
    // Looking south, it stands three blocks that way, its target to the east.
    s.player_command(p, "wagon 10");
    let id = *s.mobs.moving.keys().next().expect("a wagon");
    let pos = |s: &Sim| s.mobs.list[&id].pos;
    assert_eq!(pos(&s), [0.5, -59.5, 3.5]);
    let ball = launch(&mut s, ty::SNOWBALL, [6.5, -59.5, 3.5], [-1.0, 0.0, 0.0], 1.0);
    run(&mut s, 12);
    assert!(shot(&s, ball).is_some_and(|m| m.pos[0] < -2.0), "it flew through: {:?}", shot(&s, ball).map(|m| m.pos));
    // Off it goes after five seconds (by the clock of the plugins).
    let began = std::time::Instant::now();
    while pos(&s)[2] < 5.0 && began.elapsed().as_secs() < 20 {
        run(&mut s, 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(pos(&s)[2] >= 5.0, "it never left");
    let target = |s: &Sim, ahead: f64| [6.5, -58.5, pos(s)[2] + ahead];
    let from = target(&s, 0.4);
    let first = launch(&mut s, ty::ARROW, from, [-1.0, 0.0, 0.0], 3.0);
    run(&mut s, 4);
    assert!(sticks(&s, first));
    let stood = pos(&s);
    run(&mut s, 10);
    assert_eq!(pos(&s), stood, "it stands still");
    let from = target(&s, 0.0);
    launch(&mut s, ty::ARROW, from, [-1.0, 0.0, 0.0], 3.0);
    run(&mut s, 10);
    assert!(pos(&s)[2] > stood[2] + 1.0, "on it goes");
    assert!(sticks(&s, first), "with the arrow in it");
}
