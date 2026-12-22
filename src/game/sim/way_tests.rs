//! What blocks do to whoever passes through them (mob/way.rs): mobs, dropped items and shots.
//! The numbers are vanilla 26.4.1's: tools/parity/entities/blocks_across.txt and
//! blocks_down.txt compare whole runs.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;

/// A flat world with somebody in it, and a level tunnel along x whose third block is `row[0]`.
fn tunnel(name: &str, row: &[&str]) -> TestSim {
    let mut s = sim(name);
    join(&mut s, [12.5, -60.0, 40.5]);
    for x in -1..=12 {
        for (y, z) in [(-60, -1), (-59, -1), (-60, 1), (-59, 1), (-58, 0)] {
            put(&mut s, [x, y, z], "glass");
        }
    }
    for (i, b) in row.iter().enumerate() {
        let x = 2 + i as i32;
        put(&mut s, [x, -61, 0], if *b == "soul_fire" { "soul_sand" } else { "netherrack" });
        put(&mut s, [x, -60, 0], b);
    }
    s
}

/// A shaft one block wide with these blocks in it.
fn shaft(name: &str, floor: &str, cells: &[(i32, &str)]) -> TestSim {
    let mut s = sim(name);
    join(&mut s, [12.5, -60.0, 40.5]);
    for y in -61..=-46 {
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            put(&mut s, [x, y, z], "glass");
        }
    }
    put(&mut s, [0, -61, 0], floor);
    for &(y, b) in cells {
        put(&mut s, [0, y, 0], b);
    }
    s
}

fn put(s: &mut Sim, p: P, name: &str) {
    s.set_block_flags(p, registry().block(name).unwrap().default, fl::CLIENTS);
}

fn summon(s: &mut Sim, kind: &str, at: [f64; 3], data: &str) -> i32 {
    let c = crate::command::snbt::parse_str(data).ok().unwrap();
    s.summon_nbt(kind, at, c.as_compound().unwrap()).unwrap()
}

/// Something that flies along the tunnel at speed `v`.
fn fly(s: &mut Sim, kind: &str, v: f64, more: &str) -> i32 {
    let y = if matches!(kind, "arrow" | "shulker_bullet") { -59.7 } else { -60.0 };
    summon(s, kind, [0.5, y, 0.5], &format!("{{Motion:[{v:?},0.0,0.0],NoGravity:1b,Silent:1b{more}}}"))
}

fn tick(s: &mut Sim) {
    s.tick += 1;
    s.tick_entities();
    s.tick_mobs();
}

fn fire(s: &Sim, id: i32) -> i32 {
    s.entities.get(&id).map(|e| e.fire).unwrap_or_else(|| s.mobs.list[&id].fire_ticks)
}

const STICK: &str = ",Item:{id:\"minecraft:stick\",count:1},PickupDelay:32767";
const SNOW: P = [3, -60, 0];

/// Three blocks in one tick, one after the other: fire and then snow leaves an item cold and the
/// snow melted, snow and then fire leaves it burning and the snow whole.
#[test]
fn the_order_of_the_blocks_counts() {
    let mut s = tunnel("way-fire-snow", &["fire", "powder_snow"]);
    let item = fly(&mut s, "item", 3.0, STICK);
    tick(&mut s);
    assert_eq!((s.entities[&item].pos[0], fire(&s, item)), (3.5, 0));
    assert_eq!(s.bs(SNOW), 0, "it burned when it came to the snow");

    let mut s = tunnel("way-snow-fire", &["powder_snow", "fire"]);
    let item = fly(&mut s, "item", 3.0, STICK);
    tick(&mut s);
    assert_eq!(fire(&s, item), 160);
    assert_ne!(s.bs([2, -60, 0]), 0, "nothing burned in the snow");
}

/// Mobs and arrows do not skip what they pass in one tick.
#[test]
fn the_fast_catch_fire_too() {
    for kind in ["husk", "arrow"] {
        let mut s = tunnel(&format!("way-fast-{kind}"), &["fire", "", ""].map(|b| if b.is_empty() { "air" } else { b }));
        let id = fly(&mut s, kind, 4.0, "");
        tick(&mut s);
        assert_eq!(s.mobs.list[&id].pos[0], 4.5, "{kind} is past the fire");
        assert!(fire(&s, id) >= 159, "{kind} burns: {}", fire(&s, id));
    }
}

/// A shulker bullet flies through walls, and still any harm is its end.
#[test]
fn shulker_bullets_break_in_fire() {
    let mut s = tunnel("way-bullet", &["fire"]);
    let id = fly(&mut s, "shulker_bullet", 0.5, ",TXD:0.5d,Steps:99");
    for t in 1..=3 {
        assert!(s.mobs.list.contains_key(&id), "gone before tick {t}");
        tick(&mut s);
    }
    assert!(!s.mobs.list.contains_key(&id));
}

/// Shots remember how far they fell: powder snow holds an arrow that comes from high up, a
/// little below its top, and lets one through that does not.
#[test]
fn powder_snow_holds_what_fell_far() {
    let snow = [(-60, "powder_snow"), (-59, "powder_snow"), (-58, "powder_snow")];
    let mut s = shaft("way-snow-arrow", "stone", &snow);
    let far = summon(&mut s, "arrow", [0.5, -54.0, 0.5], "{pickup:0b}");
    for _ in 0..20 {
        tick(&mut s);
    }
    let m = &s.mobs.list[&far];
    assert!((m.pos[1] + 57.0500000230968).abs() < 1.0e-9 && (m.fall_distance - 3.1).abs() < 1.0e-6, "{:?} {}", m.pos, m.fall_distance);
    let near = summon(&mut s, "arrow", [0.5, -56.5, 0.5], "{pickup:0b}");
    for _ in 0..20 {
        tick(&mut s);
    }
    assert!(s.mobs.list[&near].pos[1] < -57.5, "{:?}", s.mobs.list[&near].pos);
}

/// Bubble columns lift a trident by the same 0.06 a tick from its first one on.
#[test]
fn bubbles_lift_tridents() {
    let bubbles = st("bubble_column", &[("drag", "false")]);
    let mut s = shaft("way-bubbles", "soul_sand", &[]);
    for y in -60..=-55 {
        s.set_block_flags([0, y, 0], bubbles, fl::CLIENTS);
    }
    let id = summon(&mut s, "trident", [0.5, -59.9, 0.5], "{pickup:0b}");
    let want = [0.009400000572204588, 0.019306000656127933];
    for (t, v) in want.into_iter().enumerate() {
        tick(&mut s);
        assert_eq!(s.mobs.list[&id].vel[1], v, "tick {}", t + 1);
    }
}

/// A plate is pressed by an item that is over it at any time of its way, a tripwire too, but not
/// by a marker.
#[test]
fn plates_and_wires_notice_the_fast() {
    for (block, on) in [("oak_pressure_plate", "powered"), ("tripwire", "powered")] {
        let mut s = tunnel(&format!("way-{block}"), &[block]);
        fly(&mut s, "item", 1.6, STICK);
        tick(&mut s);
        assert_eq!(registry().prop(s.bs([2, -60, 0]), on), Some("true"), "{block}");
    }
    let mut s = tunnel("way-marker", &["tripwire"]);
    summon(&mut s, "armor_stand", [2.5, -60.0, 0.5], "{Marker:1b}");
    tick(&mut s);
    assert_eq!(registry().prop(s.bs([2, -60, 0]), "powered"), Some("false"));
}
