//! `redstone_experiments` (sim/wire_experiment.rs). The exact numbers come from a vanilla
//! 26.4.1 server: with `PARITY_EXPERIMENT=redstone_experiments` every scenario of
//! tools/parity agrees with it on every tick.

use super::redstone_tests::{TestSim, experiment, sim, st};
use super::update::*;
use super::wire_experiment::Orientation;
use super::*;

fn new_world(name: &str) -> TestSim {
    let mut s = sim(name);
    experiment(&mut s, "redstone_experiments");
    s
}

/// The forks of tools/parity/scenarios/fork_repeater.txt, moved to `ox`: a wire runs in each
/// of the four directions and forks, and each arm fires a piston at the same cell. Which
/// piston got it says which arm was told first: true for the left one.
fn forks(s: &mut TestSim, ox: i32) -> [bool; 4] {
    let mut pistons = Vec::new();
    for line in include_str!("../../../tools/parity/scenarios/fork_repeater.txt").lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w[..] {
            ["set", x, y, z, spec] => {
                let p = [ox + x.parse::<i32>().unwrap(), y.parse().unwrap(), z.parse().unwrap()];
                if spec.starts_with("piston") {
                    pistons.push(p);
                }
                // Up to the point where the sources go.
                if spec != "air" {
                    s.command_setblock(p, spec);
                }
            }
            ["step", _] if pistons.len() == 8 => s.run(4),
            _ => {}
        }
    }
    // The right arm's piston comes first, the left arm's after it.
    std::array::from_fn(|i| {
        let out = |p: P| s.prop(p, "extended") == "true";
        let (right, left) = (out(pistons[2 * i]), out(pistons[2 * i + 1]));
        assert!(right != left, "fork {i}: one piston takes the cell ({right}, {left})");
        left
    })
}

#[test]
fn a_fork_starts_on_the_left_wherever_it_lies() {
    let mut s = new_world("wirefork");
    for ox in [0, 37, 74] {
        assert_eq!(forks(&mut s, ox), [true; 4]);
    }
}

#[test]
fn without_the_experiment_a_fork_goes_by_its_place() {
    let mut s = sim("wireforkold");
    assert_eq!(s.set_out(Some(EAST), Some(UP)), None);
    assert_eq!(forks(&mut s, 0), [true, false, false, true]);
}

#[test]
fn a_line_goes_on_and_off_at_once() {
    let mut s = new_world("wireline");
    for x in 1..=16 {
        s.command_setblock([x, -60, 0], "redstone_wire");
    }
    let line = |s: &TestSim| (1..=16).map(|x| s.prop([x, -60, 0], "power").parse().unwrap()).collect::<Vec<i32>>();
    s.command_setblock([0, -60, 0], "redstone_block");
    assert_eq!(line(&s), (0..16).rev().collect::<Vec<_>>());
    // A second source at the far end holds its part of the line.
    s.command_setblock([17, -60, 0], "redstone_block");
    s.command_setblock([0, -60, 0], "air");
    assert_eq!(line(&s), (0..16).collect::<Vec<_>>());
    s.command_setblock([8, -60, 0], "stone");
    assert_eq!(s.prop([7, -60, 0], "power"), "0");
    assert_eq!(s.prop([9, -60, 0], "power"), "8");
    assert_eq!(s.bs([8, -60, 0]), st("stone", &[]));
}

#[test]
fn an_orientation_knows_its_sides() {
    let north = Orientation::new(UP, NORTH, false);
    assert_eq!(north.directions(), [SOUTH, NORTH, WEST, EAST, DOWN, UP]);
    assert_eq!(Orientation::new(UP, NORTH, true).directions(), [SOUTH, NORTH, EAST, WEST, DOWN, UP]);
    // Turning round a corner keeps the top; turning up or down tips it over.
    assert_eq!(north.with_front(EAST), Orientation::new(UP, EAST, false));
    assert_eq!(north.with_front(UP), Orientation::new(SOUTH, UP, false));
    assert_eq!(north.with_front(DOWN), Orientation::new(NORTH, DOWN, false));
    assert_eq!(north.turned(UP), north);
    assert_eq!(north.with_up(NORTH), Orientation::new(NORTH, DOWN, false));
    let mut seen = HashSet::new();
    for _ in 0..5000 {
        let mut d = Orientation::random().directions();
        seen.insert(d);
        d.sort();
        assert_eq!(d, [0, 1, 2, 3, 4, 5]);
    }
    assert_eq!(seen.len(), 48);
}
