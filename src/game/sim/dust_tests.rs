//! Dust that knows its neighbours (`dust.rs`) comes to the same as dust that asks each time.

use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::kind;

const FIELDS: [(&str, i32); 9] = [("redstone_wire", 60), ("stone", 14), ("glass", 5), ("oak_slab", 4), ("lever", 3), ("redstone_block", 1), ("redstone_ore", 1), ("target", 1), ("air", 11)];
const WORKS: [(&str, i32); 34] = [
    ("redstone_wire", 90), ("repeater", 9), ("comparator", 5), ("observer", 6), ("redstone_torch", 4), ("redstone_wall_torch", 4), ("redstone_lamp", 4),
    ("piston", 3), ("sticky_piston", 4), ("slime_block", 2), ("redstone_block", 2), ("lever", 3), ("stone", 22), ("glass", 4), ("water", 1),
    ("hopper", 2), ("dropper", 1), ("note_block", 2), ("copper_bulb", 2), ("target", 1), ("oak_trapdoor", 2), ("trapped_chest", 1), ("oak_slab", 3),
    ("oak_stairs", 1), ("oak_fence", 1), ("oak_door", 1), ("powered_rail", 1), ("shulker_box", 1), ("stone_button", 1), ("oak_pressure_plate", 1),
    ("daylight_detector", 1), ("sand", 1), ("grass_block", 1), ("tripwire_hook", 1),
];

const DIODES: [(&str, i32); 22] = [
    ("repeater", 70), ("comparator", 22), ("observer", 22), ("redstone_wire", 12), ("redstone_torch", 5), ("redstone_wall_torch", 4), ("redstone_lamp", 4),
    ("sticky_piston", 3), ("slime_block", 2), ("redstone_block", 3), ("lever", 6), ("stone", 30), ("glass", 2), ("copper_bulb", 3), ("shulker_box", 2),
    ("hopper", 1), ("note_block", 1), ("tnt", 1), ("chiseled_bookshelf", 1), ("oak_slab", 2), ("sand", 2), ("grass_block", 1),
];

/// How a random world of dust is run.
#[derive(Clone, Copy)]
struct Way {
    /// Dust asks each time, and so do diodes.
    never: bool,
    ties_never: bool,
    /// Mostly diodes, no dust to speak of.
    diodes: bool,
    one_thread: bool,
}

/// Heaps of dust with other things between it, disturbed at random: what there is, waits and is told
/// after every tick.
fn piles(name: &str, seed: u64, way: Way) -> Vec<(String, Vec<u16>)> {
    let mut rng = mob::Rng::seeded(seed as i64 as _);
    let mut s = sim(name);
    s.eng.dust.never = way.never;
    s.eng.ties.never = way.ties_never;
    s.blocks.never = way.one_thread;
    s.rules.set("spawn_mobs", 0);
    if seed % 5 == 4 {
        s.cmd.admin.settings.max_chained_neighbor_updates = [500, 3000, -1][rng.int(3) as usize];
    }
    let (id, mut rx) = super::environment_tests::join(&mut s, [0.5, -30.0, 0.5]);
    s.players.get_mut(&id).unwrap().all_ears = true;
    let parts: &[(&str, i32)] = if way.diodes { &DIODES } else if seed % 3 == 0 { &FIELDS } else { &WORKS };
    let all: i32 = parts.iter().map(|p| p.1).sum();
    let pick = |rng: &mut mob::Rng| {
        let mut n = rng.int(all);
        let name = parts.iter().find(|p| {
            n -= p.1;
            n < 0
        });
        let b = registry().block(name.unwrap().0).unwrap();
        if b.name == "redstone_wire" { b.default } else { b.base + rng.int(b.state_count() as i32) as u16 }
    };
    let (many, wide) = if seed % 2 == 0 { (5, 9) } else { (16, 5) };
    let heaps: Vec<P> = (0..many).map(|_| [rng.int(58) - 29, -60, rng.int(58) - 29]).collect();
    for h in &heaps {
        for x in 0..wide {
            for z in 0..wide {
                s.world.set_block(h[0] + x, -60, h[2] + z, st("stone", &[]));
                for y in 1..4 {
                    if y == 1 || rng.int(3) == 0 {
                        let state = pick(&mut rng);
                        s.put([h[0] + x, -60 + y, h[2] + z], state);
                    }
                }
            }
        }
    }
    let mut seen = Vec::new();
    let mut view: HashMap<P, u16> = HashMap::new();
    for tick in 0..100 {
        for _ in 0..rng.int(4) + 1 {
            let h = heaps[rng.int(heaps.len() as i32) as usize];
            let p = [h[0] + rng.int(wide), -59 + rng.int(3), h[2] + rng.int(wide)];
            let there = s.bs(p);
            if kind::of(there) == kind::Kind::Lever {
                s.lever_pull(there, p);
                continue;
            }
            let state = match rng.int(6) {
                0 => crate::data::generated::AIR,
                1 | 2 => st("redstone_block", &[]),
                _ => pick(&mut rng),
            };
            s.put(p, state);
        }
        s.run(1);
        let blocks = places().map(|p| s.world.get_block(p[0], p[1], p[2])).collect();
        let now = s.game_time();
        let mut waits = String::new();
        for c in (-3..=3).flat_map(|x| (-3..=3).map(move |z| ChunkPos { x, z })) {
            let mut saved = crate::nbt::Compound::new();
            s.world.here().ticks.lock().save_chunk(c, &mut saved, now);
            waits += &format!("{saved:?}");
        }
        let mut told = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            match &*ev {
                &Event::BlockChanged { x, y, z, state, .. } => {
                    view.insert([x, y, z], state);
                }
                Event::BlocksChanged(c) => {
                    for &(at, state, _) in &c.blocks {
                        view.insert(c.pos(at), state);
                    }
                }
                Event::ManyBlocks(m) => {
                    for c in &m.sections {
                        view.extend(c.blocks.iter().map(|&(at, state, _)| (c.pos(at), state)));
                    }
                }
                ev => told.push(format!("{ev:?}")),
            }
        }
        // (Clients move what pistons push by themselves.)
        let mut stale: Vec<_> = view.iter().filter(|&(&p, &state)| state != s.bs(p) && !s.eng.pending.contains(&p)).map(|(&p, &state)| (p, state)).collect();
        stale.sort_unstable();
        let mut outputs: Vec<_> = s.eng.comparators.iter().map(|(p, v)| (*p, *v)).collect();
        outputs.sort_unstable();
        seen.push((format!("tick {tick} dice {}\n{outputs:?}\n{stale:?}\n{waits}\n{}", fastrand::get_seed(), told.join("\n")), blocks));
    }
    seen
}

fn places() -> impl Iterator<Item = P> {
    (-34..42).flat_map(|x| (-60..-54).flat_map(move |y| (-34..42).map(move |z| [x, y, z])))
}

fn same(seed: u64, a: &[(String, Vec<u16>)], b: &[(String, Vec<u16>)], what: &str) {
    for ((a, was), (b, is)) in a.iter().zip(b) {
        let name = |s: u16| format!("{} {:?}", registry().block_of(s).name, registry().props(s).collect::<Vec<_>>());
        let other: Vec<_> = places().zip(was.iter().zip(is)).filter(|(_, (a, b))| a != b).map(|(p, (&a, &b))| format!("{p:?}: {}, knows: {}", name(a), name(b))).collect();
        assert!(other.is_empty(), "seed {seed}, {what}, {}:\n{}", a.lines().next().unwrap(), other.join("\n"));
        if a != b {
            let (x, y) = a.lines().zip(b.lines()).find(|(x, y)| x != y).unwrap_or(("more", "less"));
            let at = x.bytes().zip(y.bytes()).position(|(x, y)| x != y).unwrap_or(0).saturating_sub(200);
            let cut = |s: &str| s.chars().skip(at).take(500).collect::<String>();
            panic!("seed {seed}, {what}, {}:\nasks each time: {}\nknows:           {}", a.lines().next().unwrap(), cut(x), cut(y));
        }
    }
}

#[test]
fn dust_that_knows_does_the_same() {
    for seed in std::env::var("DUST").map_or(0..6, |s| s.parse::<u64>().map_or(0..6, |n| n..n + 60)) {
        let run = |name: &str, never, one_thread| {
            fastrand::seed(seed);
            piles(name, seed, Way { never, ties_never: never, diodes: false, one_thread })
        };
        let old = run("dust-old", true, true);
        same(seed, &old, &run("dust-new", false, true), "one thread");
        same(seed, &old, &run("dust-many", false, false), "many threads");
    }
}

/// The same for repeaters, comparators and observers (`ties.rs`).
#[test]
fn diodes_that_know_do_the_same() {
    for seed in std::env::var("DIODES").map_or(0..8, |s| s.parse::<u64>().map_or(0..8, |n| n..n + 60)) {
        let run = |name: &str, ties_never, one_thread| {
            fastrand::seed(seed);
            piles(name, seed, Way { never: false, ties_never, diodes: true, one_thread })
        };
        let old = run("diodes-old", true, true);
        same(seed, &old, &run("diodes-new", false, true), "one thread");
        same(seed, &old, &run("diodes-many", false, false), "many threads");
    }
}

/// A square of dust with nothing beside it.
fn square(s: &mut TestSim, wide: i32) {
    for x in 0..wide {
        for z in 0..wide {
            s.put([x, -60, z], st("redstone_wire", &[]));
        }
    }
}

#[test]
fn a_field_is_worked_out_at_once() {
    for wide in [3, 8, 11] {
        let mut s = sim("field");
        square(&mut s, wide);
        for on in [true, false, true] {
            let state = if on { st("redstone_block", &[]) } else { ids::AIR };
            s.set_block_flags([-1, -60, 0], state, fl::ALL);
            for x in 0..wide {
                for z in 0..wide {
                    let want = if on { (15 - x - z).max(0) } else { 0 };
                    assert_eq!(kind::power(s.bs([x, -60, z])), want, "{wide} wide, {on}: {x} {z}");
                }
            }
        }
    }
}

#[test]
fn a_wires_sides_are_read_from_a_table() {
    let wire = registry().block("redstone_wire").unwrap();
    for state in wire.base..wire.base + wire.state_count() as u16 {
        for (d, name) in HORIZONTAL.into_iter().zip(["north", "east", "south", "west"]) {
            assert_eq!(kind::wire_side(state, d), kind::get(state, name));
        }
        assert_eq!((kind::power(state), kind::with_power(state, 7)), (kind::get_int(state, "power"), kind::set_int(state, "power", 7)));
    }
}

/// Prints how long a square takes to go on or off, in the old way and the new one, and how many
/// changes that is.
#[test]
#[ignore]
fn dust_bench() {
    for wide in [2, 4, 6, 8, 10, 11, 15] {
        for never in [true, false] {
            let mut s = sim("dust-bench");
            square(&mut s, wide);
            s.eng.dust.never = never;
            s.eng.upd.longest = 0;
            let n = 100;
            let (mut took, mut most) = (0.0, 0);
            // (From the middle of a side: the longest way of all.)
            for i in 0..n {
                let state = if i % 2 == 0 { st("redstone_block", &[]) } else { ids::AIR };
                let t = std::time::Instant::now();
                s.set_block_flags([-1, -60, wide / 2], state, fl::ALL);
                took += t.elapsed().as_secs_f64() * 1e6;
                most = most.max(s.eng.upd.longest);
            }
            eprintln!("{wide:2} wide, {}: {:9.1} us, {most} updates at most", if never { "asks " } else { "knows" }, took / n as f64);
        }
    }
}
