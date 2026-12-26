//! Many blocks put down together (`many.rs`) come to the same as one after the other.

use super::many::{ONE_BY_ONE, is_silent};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::kind;

/// What the boxes are made of: mostly blocks that do nothing, and some of all that do.
const QUIET: [&str; 14] = ["stone", "air", "dirt", "grass_block", "oak_planks", "glass", "oak_log", "snow_block", "podzol", "oak_slab", "iron_ore", "ice", "slime_block", "white_wool"];
const LOUD: [&str; 46] = [
    "water", "lava", "sand", "gravel", "torch", "wall_torch", "redstone_wire", "redstone_block", "redstone_torch", "repeater", "comparator", "observer", "piston", "sticky_piston", "redstone_lamp", "lever",
    "oak_fence", "glass_pane", "oak_stairs", "cobblestone_wall", "oak_door", "chest", "hopper", "furnace", "short_grass", "poppy", "tall_grass", "oak_leaves", "oak_sapling", "cactus", "sugar_cane", "vine",
    "ladder", "snow", "fire", "sponge", "bamboo", "scaffolding", "pointed_dripstone", "carved_pumpkin", "tnt", "cave_air", "farmland", "kelp", "magma_block", "bell",
];

fn any_state(rng: &mut fastrand::Rng, name: &str) -> u16 {
    let b = registry().block(name).unwrap_or_else(|| panic!("no block {name}"));
    if name == "oak_slab" { b.default } else { b.base + rng.u16(0..b.state_count() as u16) }
}

fn words(state: u16) -> String {
    let props: Vec<String> = registry().props(state).map(|(k, v)| format!("{k}={v}")).collect();
    format!("{}[{}]", registry().block_of(state).name, props.join(","))
}

/// A heap of blocks, `/fill` and `/clone` over it at random, and some ticks: what there is, waits and is told
/// after each step.
fn fills(name: &str, seed: u64, one_by_one: bool) -> Vec<(String, String)> {
    ONE_BY_ONE.set(one_by_one);
    fastrand::seed(seed);
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    let (_, mut rx) = super::environment_tests::join(&mut s, [0.5, -20.0, 0.5]);
    let loud = [0, 1, 4, 20][seed as usize % 4];
    let pick = |rng: &mut fastrand::Rng| {
        let name = if rng.u32(0..100) < loud { LOUD[rng.usize(0..LOUD.len())] } else { QUIET[rng.usize(0..QUIET.len())] };
        any_state(rng, name)
    };
    for x in -10..12 {
        for z in -10..12 {
            for y in -61..-50 {
                let state = if rng.bool() { crate::data::generated::AIR } else { pick(&mut rng) };
                s.world.set_block(x, y, z, state);
            }
        }
    }
    let mut seen = Vec::new();
    for step in 0..14 {
        let corner = |rng: &mut fastrand::Rng| [rng.i32(-12..14), rng.i32(-62..-48), rng.i32(-12..14)];
        let (a, b) = (corner(&mut rng), corner(&mut rng));
        let what = if rng.u32(0..3) == 0 { "air".to_string() } else { words(pick(&mut rng)) };
        let mode = match rng.u32(0..9) {
            0 => " keep".to_string(),
            1 => " hollow".to_string(),
            2 => " outline".to_string(),
            3 => " strict".to_string(),
            4 => " replace #minecraft:dirt".to_string(),
            5 => format!(" replace {}", registry().block_of(pick(&mut rng)).name),
            6 => " destroy".to_string(),
            _ => String::new(),
        };
        let line = if rng.u32(0..3) == 0 {
            let to = corner(&mut rng);
            let how = ["", " replace force", " masked", " masked move", " replace move", " filtered #minecraft:planks"][rng.usize(0..6)];
            let strict = if rng.u32(0..4) == 0 { " strict" } else { "" };
            // (`strict` stands before the way it is done.)
            format!("clone {} {} {} {} {} {} {} {} {}{strict}{how}", a[0], a[1], a[2], b[0], b[1], b[2], to[0], to[1], to[2])
        } else {
            format!("fill {} {} {} {} {} {} {what}{mode}", a[0], a[1], a[2], b[0], b[1], b[2])
        };
        let said = s.console_command(&line, false);
        assert!(!said.iter().any(|l| l.contains("<--[HERE]")), "{line}: {said:?}");
        let line = format!("{line}: {said:?}");
        look(&mut s, &mut rx, &line, &mut seen);
        s.run(1 + step % 3);
        look(&mut s, &mut rx, &format!("ticks after {line}"), &mut seen);
    }
    ONE_BY_ONE.set(false);
    seen
}

fn look(s: &mut TestSim, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, what: &str, seen: &mut Vec<(String, String)>) {
    let mut out = format!("dice {}\nqueued {:?}\n", fastrand::get_seed(), s.eng.pending);
    s.flush();
    s.world.light_up();
    for x in -20..22 {
        for y in -64..-44 {
            for z in -20..22 {
                let b = s.world.get_block(x, y, z);
                out += &format!("{x} {y} {z}: {} light {} {}\n", words(b), s.world.sky_light(x, y, z), s.world.block_light(x, y, z));
            }
        }
    }
    let now = s.game_time();
    for c in (-2..=2).flat_map(|x| (-2..=2).map(move |z| ChunkPos { x, z })) {
        let mut saved = crate::nbt::Compound::new();
        s.world.here().ticks.lock().save_chunk(c, &mut saved, now);
        out += &format!("{saved:?}\n");
        s.world.with_loaded_chunk(c, |c| {
            let counts: Vec<_> = c.sections.iter().map(|s| (s.non_air, s.fluids, s.ticking)).collect();
            out += &format!("{counts:?} {:?} {:?}\n", c.block_entities, (0..4).map(|k| (0..256).map(|i| c.heightmaps.get(k, i)).collect::<Vec<_>>()).collect::<Vec<_>>());
        });
    }
    while let Ok(ev) = rx.try_recv() {
        out += &format!("{ev:?}\n");
    }
    seen.push((what.to_string(), out));
}

#[test]
fn fills_and_clones_are_as_good_as_one_after_the_other() {
    for seed in std::env::var("MANY").map_or(0..12, |s| s.parse::<u64>().map_or(0..12, |n| n..n + 100)) {
        let (old, new) = (fills("many-old", seed, true), fills("many-new", seed, false));
        assert_eq!(old.len(), new.len());
        for ((what, a), (_, b)) in old.iter().zip(&new) {
            if a != b {
                let other: Vec<_> = a.lines().zip(b.lines()).filter(|(a, b)| a != b).take(6).map(|(a, b)| format!("one by one: {}\ntogether:   {}", &a[..a.len().min(600)], &b[..b.len().min(600)])).collect();
                panic!("seed {seed}, {what}:\n{}", other.join("\n"));
            }
        }
    }
}

/// What the list of silent blocks says, asked of the game itself: beside every kind of block, they
/// stay what they are, and nothing changes, waits or is told.
#[test]
fn silent_blocks_do_nothing() {
    let r = registry();
    let mut s = sim("silent");
    let (_, mut rx) = super::environment_tests::join(&mut s, [0.5, -20.0, 0.5]);
    s.run(1);
    while rx.try_recv().is_ok() {}
    let p = [5, -40, 5];
    let states: Vec<u16> = r.blocks.iter().flat_map(|b| (b.base..b.base + b.state_count() as u16).filter(|&s| is_silent(s)).take(4)).collect();
    assert!(states.len() > 400, "{}", states.len());
    let others: Vec<u16> = r.blocks.iter().filter(|b| !r.is_custom(b.default)).map(|b| b.default).collect();
    let waits = |s: &TestSim| {
        let mut saved = crate::nbt::Compound::new();
        s.world.here().ticks.lock().save_chunk(ChunkPos::of_block(p[0], p[2]), &mut saved, 0);
        format!("{saved:?}")
    };
    let none = waits(&s);
    for &state in &states {
        let name = words(state);
        assert!(!r.info(state).has(flag::BLOCK_ENTITY) && crate::data::behavior::fluid(state).0 == 0, "{name}");
        // It comes, in the place of another silent one, and it goes.
        s.world.set_block(p[0], p[1], p[2], st("stone", &[]));
        let before = s.world.block_changes();
        s.set_block_flags(p, state, fl::CLIENTS);
        assert!(s.world.block_changes() - before <= 1 && s.bs(p) == state, "{name} does something when it comes");
        let before = s.world.block_changes();
        for &other in &others {
            for d in ALL_DIRS {
                let new = s.update_shape(state, p, d, rel(p, d), other);
                let ground = d == UP && kind::get(state, "snowy").is_some();
                let want = if ground { kind::set_bool(state, "snowy", crate::game::place::in_tag("snow", other)) } else { state };
                assert_eq!(new, want, "{name} beside {}", words(other));
            }
            s.exec_neighbor_changed(state, p, kind::block(other), None, false);
        }
        s.update_neighbours_on_block_set(p, st("stone", &[]));
        assert_eq!(s.world.block_changes(), before, "{name} changes something");
        assert_eq!(waits(&s), none, "{name} waits for something");
        s.eng.pending.clear();
        s.eng.pending_set.clear();
        while let Ok(ev) = rx.try_recv() {
            panic!("{name} says {ev:?}");
        }
    }
}

/// Blocks of the box are read again when something else changes them while it is filled: a sponge
/// drinks up the water that others were to replace.
#[test]
fn what_others_change_meanwhile_is_seen() {
    let sponges = |one_by_one| {
        ONE_BY_ONE.set(one_by_one);
        let mut s = sim("many-meanwhile");
        for i in 0..256 {
            s.world.set_block(i % 16, -59, i / 16, st("water", &[]));
        }
        s.console_command("fill 0 -59 0 15 -59 15 sponge replace water", false);
        ONE_BY_ONE.set(false);
        (0..256).filter(|i| registry().block_of(s.world.get_block(i % 16, -59, i / 16)).name.ends_with("sponge")).collect::<Vec<_>>()
    };
    let (old, new) = (sponges(true), sponges(false));
    assert_eq!(old, new);
    assert!((2..100).contains(&new.len()), "{}", new.len());
}

/// The short way is taken where it can be, and only there.
#[test]
fn who_does_something_keeps_a_clone_from_the_short_way() {
    let mut s = sim("many-short");
    let cells: Vec<(P, u16)> = (0..64).map(|i| ([i % 8, -50, i / 8], st("stone", &[]))).collect();
    assert!(s.lay_silently(&cells, false) && cells.iter().all(|c| s.bs(c.0) == c.1));
    let mut twice = cells.clone();
    twice.push((cells[3].0, st("dirt", &[])));
    assert!(!s.lay_silently(&twice, false));
    s.world.set_block(3, -49, 3, st("sand", &[]));
    assert!(!s.lay_silently(&cells, false) && s.lay_silently(&cells, true));
    s.world.set_block(3, -50, 3, st("chest", &[]));
    assert!(!s.lay_silently(&cells, true) && s.bs([3, -50, 3]) == st("chest", &[]));
}

/// Of a row of pistons that `/fill` puts down beside power, the last one in the box has its turn first, as in
/// vanilla (held to it by tools/parity/block_fuzz.py with FILLS=1).
#[test]
fn the_last_piston_of_a_fill_goes_first() {
    let mut s = sim("many-pistons");
    s.console_command("setblock 9 -49 7 oak_pressure_plate[powered=true] strict", false);
    s.console_command("fill 1 -50 7 9 -50 7 piston[facing=west]", false);
    s.run(4);
    let out = |x: i32| kind::get_bool(s.bs([x, -50, 7]), "extended");
    assert_eq!(registry().block_of(s.bs([8, -50, 7])).name, "piston_head");
    assert!(out(9) && (0..8).all(|x| registry().block_of(s.bs([x, -50, 7])).name == "piston" && !out(x)));
}

/// What a block that `/fill … destroy` broke tells those around it when it goes, it tells them again
/// once everything stands (a lever: the blocks around its floor), `/setblock … destroy` does not.
/// (Looked at on vanilla.)
#[test]
fn a_broken_lever_is_heard_again_after_a_fill() {
    let mut s = sim("many-lever");
    let mut opened = |command: &str| {
        for c in ["setblock 2 -50 2 lever[face=floor,facing=north,powered=true] strict", "setblock 3 -51 2 redstone_block", command] {
            s.console_command(c, false);
        }
        let door = s.bs([2, -50, 2]);
        assert_eq!(registry().block_of(door).name, "oak_door");
        s.console_command("fill 2 -51 2 3 -50 2 air", false);
        kind::get_bool(door, "open")
    };
    assert!(opened("fill 2 -50 2 2 -50 2 oak_door[half=upper] destroy"));
    assert!(!opened("setblock 2 -50 2 oak_door[half=upper] destroy"));
}

/// Vanilla's `/clone` takes the block ticks of the whole box along, also with `strict` and where the
/// filter leaves blocks out, and those of the tick that is running.
#[test]
fn a_clone_waits_as_the_original_does() {
    let mut s = sim("many-ticks");
    let sand = registry().block_index(st("sand", &[]));
    s.console_command("setblock 2 -50 2 sand", false);
    s.console_command("clone 0 -52 0 4 -48 4 8 -52 0 strict", false);
    s.console_command("clone 0 -52 0 4 -48 4 0 -52 8 filtered stone", false);
    let waits = |s: &TestSim| [[2, -50, 2], [10, -50, 2], [2, -50, 10]].map(|p| s.has_block_tick(p, sand));
    assert_eq!(waits(&s), [true; 3]);
    s.run(3);
    assert_eq!(waits(&s), [false; 3]);
    assert!([[2, -50, 2], [10, -50, 2]].iter().all(|&p| s.bs(p) == crate::data::generated::AIR));

    let now = s.world.game_time();
    let run = |x, sub| crate::world::ticks::Scheduled { trigger: now, priority: 0, sub, pos: [x, -50, 2], ty: sand };
    s.eng.due = std::sync::Arc::new(vec![run(2, 7), run(3, 9), run(6, 10)]);
    s.console_command("clone 0 -52 0 4 -48 4 8 -52 0 strict", false);
    let mut copies = s.world.block_ticks_inside([5, -52, 0], [20, -48, 4]);
    copies.sort_unstable();
    assert_eq!(copies.iter().map(|t| (t.pos[0], t.trigger, t.sub)).collect::<Vec<_>>(), [(10, now, 10), (11, now, 12)]);
}
