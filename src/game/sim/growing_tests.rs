//! Where mobs go that have become wider or higher (`Mob::refit`, mob/free_spot.rs). The numbers
//! are vanilla 26.4.1's: tools/parity/entities/growing.txt compares 88 scenes.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;

/// A flat world with somebody in it, or nothing moves.
fn level(name: &str) -> TestSim {
    let mut s = sim(name);
    join(&mut s, [12.5, -60.0, 12.5]);
    s
}

fn fill(s: &mut Sim, lo: P, hi: P) {
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                s.set_block_flags([x, y, z], st("stone", &[]), fl::CLIENTS);
            }
        }
    }
}

pub(super) fn summon(s: &mut Sim, kind: &str, at: [f64; 3], data: &str) -> i32 {
    let c = crate::command::snbt::parse_str(&format!("{{NoAI:1b,Silent:1b,{data}}}")).ok().unwrap();
    s.summon_nbt(kind, at, c.as_compound().unwrap()).unwrap()
}

fn ticks(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_mobs();
    }
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1.0e-6)
}

/// Its middle stays where it is in the open, and goes as far from a wall or the ground as it
/// has to.
#[test]
fn a_piglet_that_comes_of_age_finds_room() {
    let mut s = level("grow-pig");
    fill(&mut s, [4, -60, 0], [4, -59, 0]);
    let ground = summon(&mut s, "pig", [0.5, -60.0, 0.5], "Age:-3");
    let air = summon(&mut s, "pig", [0.5, -56.0, 4.5], "Age:-3");
    let wall = summon(&mut s, "pig", [5.26, -60.0, 0.5], "Age:-3");
    let small = [s.mobs.list[&air].width(), s.mobs.list[&air].height()];
    ticks(&mut s, 5);
    let at = |id: i32| s.mobs.list[&id].pos;
    assert!(!s.mobs.list[&air].is_baby() && small[0] < 0.9);
    assert_eq!(at(ground), [0.5, -60.0, 0.5]);
    assert!(near(at(air), [0.5, -56.0 - (0.9 - small[1]) / 2.0, 4.5]), "{:?}", at(air));
    assert!(near(at(wall), [5.45, -60.0, 0.5]), "{:?}", at(wall));
}

/// Without any room it stays where it is.
#[test]
fn in_stone_there_is_no_room() {
    let mut s = level("grow-stone");
    fill(&mut s, [-1, -60, -1], [1, -57, 1]);
    let id = summon(&mut s, "pig", [0.4, -59.3, 0.3], "Age:-3");
    ticks(&mut s, 5);
    assert_eq!(s.mobs.list[&id].pos, [0.4, -59.3, 0.3]);
}

/// A chick starts around the point where its egg broke, pushed out of the block it hit; in a
/// place too small for it none hatches.
#[test]
fn chicks_hatch_only_where_they_fit() {
    let mut s = level("grow-egg");
    assert!(s.hatch_chick([0.5, -60.0, 0.5], 0.0, "egg"));
    let chick = s.mobs.list.values().find(|m| m.t.name == "chicken").unwrap();
    assert!(near(chick.pos, [0.5, -60.0, 0.5]), "{:?}", chick.pos);
    fill(&mut s, [-1, -60, -1], [1, -57, 1]);
    assert!(!s.hatch_chick([0.5, -58.5, 0.5], 0.0, "egg"));
}
