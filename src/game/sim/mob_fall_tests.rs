//! How mobs fall, sink and swim, where a comparison of every kind in shafts full of water,
//! bubbles, honey and so on (tools/parity/fall_sweep.py) found Flint different. The speeds are
//! vanilla's.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};

/// A shaft of five by five blocks and fifteen high, full of `what`.
fn shaft(name: &str, what: &str, floor: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    let _ = join(&mut t, [12.5, -60.0, 0.5]);
    for line in [
        "fill -3 -60 -3 3 -44 3 glass hollow".to_string(),
        format!("fill -2 -61 -2 2 -61 2 {floor}"),
        "fill -2 -60 -2 2 -60 2 air".to_string(),
        format!("fill -2 -60 -2 2 -46 2 {what}"),
    ] {
        t.console_command(&line, false);
    }
    t
}

fn speeds(t: &mut TestSim, mob: &str, ticks: usize) -> Vec<f64> {
    let m = t.summon_nbt(mob, [0.5, -48.0, 0.5], &nbt("{}")).unwrap();
    (0..ticks)
        .map(|_| {
            run(t, 1);
            (t.mobs.list[&m].vel[1] * 1000.0).round() / 1000.0
        })
        .collect()
}

/// The blocks a mob is in act in the order it comes to them: on its way down the open top of
/// the column first, whose pull the blocks below it hold back again.
#[test]
fn wide_mobs_in_bubble_columns() {
    let mut t = shaft("fall-down", "bubble_column[drag=true]", "magma_block");
    assert_eq!(speeds(&mut t, "giant", 6)[2..], [-0.3; 4]);
    let mut t = shaft("fall-up", "bubble_column[drag=false]", "soul_sand");
    let up = speeds(&mut t, "elder_guardian", 3);
    assert!(up.contains(&1.6), "nine open columns push after those below: {up:?}");
}

/// `Mob.jumpInLiquid`: who does not float leaps.
#[test]
fn breezes_leap_out_of_water() {
    let mut t = shaft("fall-breeze", "water", "stone");
    let up = speeds(&mut t, "breeze", 30);
    assert!(up.iter().any(|&v| v > 0.3), "{up:?}");
    let mut t = shaft("fall-cow", "water", "stone");
    let up = speeds(&mut t, "cow", 30);
    assert!(up.iter().all(|&v| v < 0.2), "{up:?}");
}
