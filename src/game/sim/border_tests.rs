//! The world border as part of the world, on the flat test world (grass top at y = -61).
//! tools/parity/entities/border.txt compares the same and much more with vanilla 26.4.1.

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::world::border::Edges;

/// A border of `size` around the middle of the block at 0, 0.
fn world(name: &str, size: f64) -> TestSim {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    t.console_command("worldborder center 0.5 0.5", false);
    t.console_command(&format!("worldborder set {size:.1}"), false);
    t
}

fn step(t: &mut Sim, n: u32) {
    (0..n).for_each(|_| t.run_tick());
}

fn summon(t: &mut Sim, what: &str) -> i32 {
    let before: std::collections::HashSet<i32> = t.mobs.list.keys().copied().collect();
    t.console_command(&format!("summon {what}"), false);
    t.mobs.list.keys().copied().filter(|id| !before.contains(id)).min().unwrap_or_else(|| panic!("no {what}"))
}

fn place(p: &mut Player, at: [f64; 3]) {
    (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (at[0], at[1], at[2]);
}

#[test]
fn each_dimension_has_its_own() {
    let mut t = world("border_dims", 20.0);
    assert_eq!(t.world.border_of(Dim::Overworld), Edges { min: [-9.5; 2], max: [10.5; 2] });
    let whole = t.world.border_of(Dim::Nether);
    assert_eq!(whole.max[0] - whole.min[0], 59999968.0);
    t.console_command("execute in minecraft:the_nether run worldborder set 100.0", false);
    assert_eq!(t.world.border_of(Dim::Nether), Edges { min: [-50.0; 2], max: [50.0; 2] });
    assert_eq!(t.world.border_of(Dim::Overworld).max, [10.5; 2]);
}

#[test]
fn a_moving_border_is_where_it_was_the_tick_before() {
    let mut t = world("border_moves", 20.0);
    t.console_command("worldborder set 10.0 10", false);
    let widths: Vec<f64> = (0..12)
        .map(|_| {
            t.tick_borders();
            let e = t.world.border();
            e.max[0] - e.min[0]
        })
        .collect();
    assert!(widths[0] == 20.0 && widths[1] == 19.0 && widths[11] == 10.0, "{widths:?}");
}

#[test]
fn a_player_well_outside_is_hurt() {
    let mut t = world("border_harm", 20.0);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    survival(&mut t, p);
    // The safe zone: five blocks.
    place(t.players.get_mut(&p).unwrap(), [15.0, -60.0, 0.5]);
    step(&mut t, 15);
    assert_eq!(t.players[&p].health, 20.0);
    place(t.players.get_mut(&p).unwrap(), [30.5, -60.0, 0.5]);
    step(&mut t, 3);
    // 15 blocks past it, 0.2 for each.
    assert_eq!(t.players[&p].health, 17.0);
}

/// Clients stop at the walls themselves; who does not is put back there.
#[test]
fn a_player_cannot_walk_through() {
    let mut t = world("border_player", 20.0);
    let (p, mut rx) = join(&mut t, [9.0, -60.0, 0.5]);
    let at = |x: f64, z: f64| Pos { x, y: -60.0, z, yaw: 0.0, pitch: 0.0, on_ground: true };
    let teleports = |rx: &mut _| drain(rx).iter().filter_map(|e| if let Event::Teleport(p) = &**e { Some(p.x) } else { None }).collect::<Vec<_>>();
    drain(&mut rx);
    // Java players are believed or not, as on vanilla (player_moves.rs): a little past the
    // wall is taken for rounding.
    t.moved(p, at(10.69, 1.0));
    t.moved(p, at(14.0, 2.0));
    assert!(teleports(&mut rx) == [10.69] && t.players[&p].snap.pos.x == 10.69);
    t.moved(p, at(10.74, 1.0));
    assert!(teleports(&mut rx).is_empty() && t.players[&p].snap.pos.x == 10.74);
    // The others stop at it. The wall stands on the next whole block.
    t.players.get_mut(&p).unwrap().snap.edition = Edition::Bedrock;
    t.moved(p, at(10.69, 1.0));
    assert!(teleports(&mut rx).is_empty() && t.players[&p].snap.pos.x == 10.69);
    // (A little further is taken for its rounding, and not kept.)
    t.moved(p, at(10.74, 1.0));
    assert!(teleports(&mut rx).is_empty() && (t.players[&p].snap.pos.x - 10.7).abs() < 1e-7);
    t.moved(p, at(14.0, 2.0));
    let x = t.players[&p].snap.pos.x;
    assert!((x - 10.7).abs() < 1e-7 && t.players[&p].snap.pos.z == 2.0, "{x}");
    assert_eq!(teleports(&mut rx), [x]);
    // A player well outside walks as it likes, and so does a spectator.
    place(t.players.get_mut(&p).unwrap(), [20.0, -60.0, 0.5]);
    t.moved(p, at(20.5, 0.5));
    assert!(teleports(&mut rx).is_empty());
    place(t.players.get_mut(&p).unwrap(), [9.0, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 3;
    t.moved(p, at(14.0, 0.5));
    assert!(teleports(&mut rx).is_empty() && t.players[&p].snap.pos.x == 14.0);
}

#[test]
fn things_stop_and_arrows_bounce() {
    let mut t = world("border_stop", 20.0);
    let _watcher = join(&mut t, [0.5, -60.0, -8.5]);
    let item = t.spawn_entity([9.5, -60.0, 0.5], [0.6, 0.0, 0.0], Body::Item { stack: stack("stick", 1), pickup_delay: 32767 });
    let stand = summon(&mut t, "armor_stand 9.5 -60 4.5 {Motion:[1.5,0.0,0.0]}");
    let arrow = summon(&mut t, "arrow 8.5 -58 -3.5 {Motion:[2.0,0.0,0.0]}");
    step(&mut t, 2);
    let m = &t.mobs.list[&arrow];
    assert!(m.vel[0] < 0.0 && m.pos[0] < 10.5, "the arrow: {:?} {:?}", m.pos, m.vel);
    step(&mut t, 10);
    let x = t.entities[&item].pos[0];
    assert!((x - 10.875).abs() < 1e-6, "the item stops with its side at the wall: {x}");
    let x = t.mobs.list[&stand].pos[0];
    assert!((x - 10.75).abs() < 1e-6, "the stand: {x}");
}

#[test]
fn blocks_outside_rest() {
    let mut t = world("border_blocks", 20.0);
    let _watcher = join(&mut t, [0.5, -60.0, 8.5]);
    // A piston moves no block that is outside (10 is the last one inside).
    for (z, x) in [(0, 9), (3, 8)] {
        t.put([x, -60, z], st("piston", &[("facing", "east")]));
        t.put([x + 1, -60, z], st("stone", &[]));
        t.put([x + 2, -60, z], st("stone", &[]));
        t.put([x, -60, z + 1], st("redstone_block", &[]));
    }
    t.run(8);
    let name = |t: &TestSim, p| registry().block_of(t.bs(p)).name;
    assert_eq!((name(&t, [10, -60, 0]), name(&t, [12, -60, 0])), ("stone", "air"));
    // One it pushes out never settles there (`LevelChunk.isTicking`).
    assert_eq!((name(&t, [9, -60, 3]), name(&t, [11, -60, 3])), ("piston_head", "moving_piston"));
    // A hopper outside sucks nothing in and hands nothing on.
    for x in [5, 13] {
        t.put_container([x, -59, -5], st("chest", &[]), "chest", 27, &[stack("stick", 4)]);
        t.put([x, -60, -5], st("hopper", &[]));
    }
    step(&mut t, 40);
    assert_eq!((t.count_of([5, -60, -5], "stick"), t.count_of([13, -60, -5], "stick")), (4, 0));
    // An item that falls into the bowl goes in all the same. (Only one: a hopper that has no turns never
    // gets over the pause after it. So the sticks must not fall out of the chest above the other one.)
    t.put([13, -60, -2], st("hopper", &[]));
    t.spawn_entity([13.5, -58.5, -1.5], [0.0; 3], Body::Item { stack: stack("diamond", 1), pickup_delay: 0 });
    step(&mut t, 20);
    assert_eq!(t.count_of([13, -60, -2], "diamond"), 1);
}

/// An armor stand turns with its boat, but no further than 105 degrees from it.
#[test]
fn a_stand_turns_with_its_boat() {
    let mut t = world("border_stand", 100.0);
    let _watcher = join(&mut t, [0.5, -60.0, -8.5]);
    let boat = summon(&mut t, r#"oak_boat 5.5 -60 5.5 {Passengers:[{id:"minecraft:armor_stand",Rotation:[170f,0f]}]}"#);
    step(&mut t, 3);
    let m = &t.mobs.list[&boat];
    let (yaw, rider) = (m.yaw, m.passengers[0]);
    let turned = (t.mobs.list[&rider].yaw - yaw + 540.0).rem_euclid(360.0) - 180.0;
    assert!(t.mobs.list[&rider].ty == ty::ARMOR_STAND && (turned.abs() - 105.0).abs() < 1e-3, "{turned}");
}

#[test]
fn the_spawn_moves_inside() {
    let mut t = world("border_spawn", 20.0);
    t.console_command("setworldspawn 3 -60 3", false);
    assert_eq!(t.world.spawn_point(), t.world.spawn_as_set());
    t.console_command("worldborder center 24.5 0.5", false);
    step(&mut t, 1);
    let s = t.world.spawn();
    assert_eq!((s.0.floor(), s.1, s.2.floor()), (24.0, -60.0, 0.0));
}
