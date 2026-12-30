//! What a building's blocks look like next to each other, where the file does not say it: before 1.13
//! and on Bedrock a fence is only a fence, and which way it reaches is worked out as it is
//! looked at.

use super::{Building, NONE};
use crate::data::blocks::registry;
use crate::data::items::block_extra;
use crate::world::worldgen::df::Anchors;
use crate::world::worldgen::feature::level::{Dir, P, Region, block_of, has_prop, prop_value, with_prop};
use crate::world::worldgen::feature::shape::update_shape;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Proto;

/// How far around a chunk its blocks look.
const MARGIN: i32 = 2;

fn class(s: u16) -> &'static str {
    block_extra(block_of(s)).class
}

/// Blocks whose looks come from those beside them.
fn reaches(s: u16) -> bool {
    matches!(
        class(s),
        "FenceBlock"
            | "IronBarsBlock"
            | "StainedGlassPaneBlock"
            | "WeatheringCopperBarsBlock"
            | "WallBlock"
            | "StairBlock"
            | "WeatheringCopperStairBlock"
            | "FenceGateBlock"
            | "RedstoneWireBlock"
            | "TripWireBlock"
            | "FireBlock"
            | "GrassBlock"
            | "MyceliumBlock"
            | "SnowyBlock"
            | "SpreadingSnowyBlock"
            | "NoteBlock"
            | "ChorusPlantBlock"
    )
}

/// The plants that grow block after block, and whether they grow up: all but the last block is
/// called `<name>_plant` on Java, one and the same on Bedrock.
const GROWING: [(&str, bool); 4] = [("kelp", true), ("twisting_vines", true), ("cave_vines", false), ("weeping_vines", false)];

/// Both halves of a door say everything, of which each half knew a part; the upper half of a tall
/// plant is of the kind below it; a plant of many blocks ends in one place.
fn halves(b: &mut Building) {
    let layer = (b.size[0] * b.size[2]) as usize;
    for i in layer..b.cells.len() {
        let (low, up) = (b.cells[i - layer], b.cells[i]);
        if low != NONE && up != NONE {
            let name = |s: u16| registry().block_of(s).name;
            let same = |s: u16, plant: &str| name(s).strip_prefix(plant).is_some_and(|rest| matches!(rest, "" | "_plant"));
            if let Some((plant, grows_up)) = GROWING.into_iter().find(|g| same(low, g.0) && same(up, g.0)) {
                let inner = if grows_up { i - layer } else { i };
                let s = b.cells[inner];
                b.cells[inner] = registry().state(&format!("{plant}_plant"), |k| registry().prop(s, k)).unwrap_or(s);
                continue;
            }
        }
        if low == NONE || up == NONE || prop_value(up, "half") != Some("upper") || prop_value(low, "half") != Some("lower") || class(low) != class(up) {
            continue;
        }
        if has_prop(low, "hinge") && block_of(low) == block_of(up) {
            let mut door = low;
            for from_above in ["hinge", "powered"] {
                door = with_prop(door, from_above, prop_value(up, from_above).unwrap_or(""));
            }
            b.cells[i - layer] = door;
            b.cells[i] = with_prop(door, "half", "upper");
        } else if matches!(class(low), "DoublePlantBlock" | "TallFlowerBlock") {
            b.cells[i] = with_prop(low, "half", "upper");
        }
    }
}

/// Two chests side by side that look the same way are one, as they always were before 1.13.
pub fn pair_chests(b: &mut Building) {
    let [w, _, d] = b.size.map(|v| v as usize);
    for i in 0..b.cells.len() {
        let s = b.cells[i];
        if s == NONE || !matches!(class(s), "ChestBlock" | "TrappedChestBlock") || prop_value(s, "type") != Some("single") {
            continue;
        }
        // The left half has the other one to its right as it looks.
        let Some(side) = prop_value(s, "facing").and_then(Dir::from_name).map(|f| f.clockwise().step()) else { continue };
        let (x, z) = ((i % w) as i32 + side.0, (i / w % d) as i32 + side.2);
        if x < 0 || z < 0 || x >= w as i32 || z >= d as i32 {
            continue;
        }
        let other = (i as i32 + side.0 + side.2 * w as i32) as usize;
        if b.cells[other] == s {
            b.cells[i] = with_prop(s, "type", "left");
            b.cells[other] = with_prop(s, "type", "right");
        }
    }
}

/// Which blocks' looks are worked out here, by state.
fn wanted(s: u16, walls: bool) -> bool {
    static ALL: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let r = registry();
    let of = |s: u16| if r.is_custom(s) { 0 } else { (reaches(s) as u8) << (class(s) == "WallBlock") as u8 };
    let all = ALL.get_or_init(|| (0..r.state_count() as u16).map(of).collect());
    s != NONE && all[s as usize] & (1 | (walls as u8) << 1) != 0
}

/// The nine chunks around a place, from the ground up, with nothing in them.
fn around(cx: i32, cz: i32, height: i32) -> Vec<Proto> {
    let mut protos: Vec<Proto> = (0..9).map(|i| Proto::new(cx + i % 3 - 1, cz + i / 3 - 1, 0, height)).collect();
    protos.iter_mut().for_each(Proto::prime);
    protos
}

/// Works out how the blocks in `todo`, all of the middle one of these chunks, look next to the
/// others, and tells of each that is another then.
fn reach(protos: &mut [Proto], height: i32, todo: &[P], mut told: impl FnMut(P, u16)) {
    let (cx, cz) = (protos[4].cx, protos[4].cz);
    let mut region = Region {
        chunks: protos.iter_mut().collect(),
        cx,
        cz,
        r: 1,
        min_y: 0,
        height,
        sea_level: 0,
        seed: 0,
        anchors: Anchors { min_y: 0, height, sea_level: 0 },
        gen_depth: height,
        random: Random::legacy(0),
        frozen_wg: None,
        floors: Default::default(),
        log: None,
        shift: 0,
    };
    // (Twice: a stair looks at how those beside it lie, a wall at the shape of the one above.)
    for _ in 0..2 {
        for &p in todo {
            let old = region.get(p);
            let mut new = old;
            for d in [Dir::West, Dir::East, Dir::North, Dir::South, Dir::Down, Dir::Up] {
                let beside = region.get(p.rel(d));
                let s = update_shape(&mut region, new, p, d, beside);
                // (What cannot stay where it is stays all the same.)
                if block_of(s) == block_of(old) {
                    new = s;
                }
            }
            if new != old {
                region.chunk_mut(p.x, p.z).set_raw(p.x & 15, p.y, p.z & 15, new);
                told(p, new);
            }
        }
    }
}

/// Has fences, panes, stairs, wires... reach for each other. `walls`: walls as well. (Files say all
/// of plugins' blocks.)
pub fn settle(b: &mut Building, walls: bool) {
    halves(b);
    let [w, h, d] = b.size.map(|v| v as i32);
    let height = (h + 15) / 16 * 16;
    let at = |x: i32, y: i32, z: i32| (x + z * w + y * w * d) as usize;
    for cz in 0..(d + 15) / 16 {
        for cx in 0..(w + 15) / 16 {
            // From above: a wall is tall under what it carries.
            let mut todo = Vec::new();
            for y in (0..h).rev() {
                for z in cz * 16..(cz * 16 + 16).min(d) {
                    todo.extend((cx * 16..(cx * 16 + 16).min(w)).filter(|&x| wanted(b.cells[at(x, y, z)], walls)).map(|x| P::new(x, y, z)));
                }
            }
            if todo.is_empty() {
                continue;
            }
            let mut protos = around(cx, cz, height);
            for y in 0..h {
                for z in (cz * 16 - MARGIN).max(0)..(cz * 16 + 16 + MARGIN).min(d) {
                    for x in (cx * 16 - MARGIN).max(0)..(cx * 16 + 16 + MARGIN).min(w) {
                        let s = b.cells[at(x, y, z)];
                        if s != NONE && s != 0 {
                            protos[(((z >> 4) - cz + 1) * 3 + (x >> 4) - cx + 1) as usize].set_raw(x & 15, y, z & 15, s);
                        }
                    }
                }
            }
            reach(&mut protos, height, &todo, |p, s| b.cells[at(p.x, p.y, p.z)] = s);
        }
    }
}

/// Leaves this far from a trunk stay.
const LEAVES: i32 = 7;

/// The same for a whole chunk of a world of Bedrock's: `beside` are the blocks of the nine chunks around it
/// (its own, the fifth, are not looked at), those that are there. Worked out as well are what a note
/// block sounds like, the arms of chorus plants, and how far leaves are from a trunk: Bedrock says none
/// of it.
pub fn chunk(b: &mut Building, beside: [Option<&[u16]>; 9]) {
    halves(b);
    let height = b.size[1] as i32;
    let mut todo = Vec::new();
    let mut leaves = false;
    for (i, &s) in b.cells.iter().enumerate().rev().filter(|(_, s)| **s != 0 && **s != NONE) {
        leaves |= is_leaves(s);
        if wanted(s, false) {
            todo.push(P::new(i as i32 & 15, i as i32 >> 8, i as i32 >> 4 & 15));
        }
    }
    let at = |x: i32, y: i32, z: i32| ((y << 8) + ((z & 15) << 4) + (x & 15)) as usize;
    let there = |b: &Building, x: i32, y: i32, z: i32| {
        let n = ((z >> 4) + 1) * 3 + (x >> 4) + 1;
        match if n == 4 { Some(&b.cells[..]) } else { beside[n as usize] } {
            Some(cells) if (0..height).contains(&y) => cells[at(x, y, z)],
            _ => 0,
        }
    };
    if !todo.is_empty() {
        let mut protos = around(0, 0, height);
        // (Only the layers that have to do with it.)
        let mut layers = vec![false; height as usize + 2];
        todo.iter().for_each(|p| layers[p.y as usize..=p.y as usize + 2].fill(true));
        for y in (0..height).filter(|y| layers[*y as usize + 1]) {
            for z in -MARGIN..16 + MARGIN {
                for x in -MARGIN..16 + MARGIN {
                    let s = there(b, x, y, z);
                    if s != 0 && s != NONE {
                        protos[(((z >> 4) + 1) * 3 + (x >> 4) + 1) as usize].set_raw(x & 15, y, z & 15, s);
                    }
                }
            }
        }
        reach(&mut protos, height, &todo, |p, s| b.cells[at(p.x, p.y, p.z)] = s);
        for p in &todo {
            let s = b.cells[at(p.x, p.y, p.z)];
            let new = match class(s) {
                "NoteBlock" => crate::game::sim::note_block_beside(s, there(b, p.x, p.y - 1, p.z), there(b, p.x, p.y + 1, p.z)),
                "ChorusPlantBlock" => chorus(s, |d| there(b, p.x + d.0, p.y + d.1, p.z + d.2)),
                _ => continue,
            };
            b.cells[at(p.x, p.y, p.z)] = new;
        }
    }
    if leaves {
        let near = |b: &Building, x: i32, y: i32, z: i32| there(b, x, y, z);
        // Where there is no land yet, a trunk may still come.
        let open = |x: i32, z: i32| (-1i32..=1).any(|d| (-1i32..=1).any(|e| beside[((e + 1) * 3 + d + 1) as usize].is_none() && (d, e) != (0, 0) && steps_to(x, d) + steps_to(z, e) < LEAVES));
        far_leaves(b, height, near, open);
    }
}

/// How many steps it is from `v` in a chunk to the chunk `d` beside it.
fn steps_to(v: i32, d: i32) -> i32 {
    match d {
        -1 => v + 1,
        1 => 16 - v,
        _ => 0,
    }
}

fn is_leaves(s: u16) -> bool {
    matches!(class(s), "LeavesBlock" | "FallingParticlesLeavesBlock" | "MangroveLeavesBlock" | "TintedParticleLeavesBlock" | "UntintedParticleLeavesBlock")
}

/// `ChorusPlantBlock.getStateWithConnections`.
fn chorus(s: u16, beside: impl Fn((i32, i32, i32)) -> u16) -> u16 {
    let mut out = s;
    for (d, name) in [(Dir::Down, "down"), (Dir::Up, "up"), (Dir::North, "north"), (Dir::South, "south"), (Dir::West, "west"), (Dir::East, "east")] {
        let n = beside(d.step());
        let on = n != NONE && (matches!(class(n), "ChorusPlantBlock" | "ChorusFlowerBlock") || (d == Dir::Down && registry().block_of(n).name == "end_stone"));
        out = with_prop(out, name, if on { "true" } else { "false" });
    }
    out
}

/// Tells every leaf of the chunk how far it is from the next trunk. `open`: whether there may be one that nobody
/// knows of, so that the leaves there have to stay.
fn far_leaves(b: &mut Building, height: i32, there: impl Fn(&Building, i32, i32, i32) -> u16, open: impl Fn(i32, i32) -> bool) {
    let wide = 16 + 2 * LEAVES;
    let (low, high) = {
        let of = |i: usize| (i >> 8) as i32;
        let first = b.cells.iter().position(|s| *s != NONE && is_leaves(*s)).map_or(0, of);
        let last = b.cells.iter().rposition(|s| *s != NONE && is_leaves(*s)).map_or(0, of);
        ((first - LEAVES).max(0), (last + LEAVES + 1).min(height))
    };
    let at = |x: i32, y: i32, z: i32| (((y - low) * wide + z + LEAVES) * wide + x + LEAVES) as usize;
    // Leaves nobody has come to yet, and what they do not grow through.
    const LEAF: u8 = 100;
    const OTHER: u8 = 200;
    let mut far = vec![OTHER; ((high - low) * wide * wide) as usize];
    let mut now = Vec::new();
    for y in low..high {
        for z in -LEAVES..16 + LEAVES {
            for x in -LEAVES..16 + LEAVES {
                let s = there(b, x, y, z);
                if s == 0 || s == NONE {
                    continue;
                }
                if is_leaves(s) {
                    far[at(x, y, z)] = LEAF;
                } else if crate::world::worldgen::feature::shape::leaf_distance(s) == 0 {
                    now.push([x, y, z]);
                }
            }
        }
    }
    for step in 1..LEAVES as u8 {
        let mut next = Vec::new();
        for [x, y, z] in now {
            for [x, y, z] in [[x - 1, y, z], [x + 1, y, z], [x, y - 1, z], [x, y + 1, z], [x, y, z - 1], [x, y, z + 1]] {
                let inside = |v: i32| (-LEAVES..16 + LEAVES).contains(&v);
                if inside(x) && inside(z) && (low..high).contains(&y) && far[at(x, y, z)] == LEAF {
                    far[at(x, y, z)] = step;
                    next.push([x, y, z]);
                }
            }
        }
        now = next;
    }
    const WORDS: [&str; 8] = ["0", "1", "2", "3", "4", "5", "6", "7"];
    for i in 0..b.cells.len() {
        let s = b.cells[i];
        if s != 0 && s != NONE && is_leaves(s) {
            let (x, z) = (i as i32 & 15, i as i32 >> 4 & 15);
            let most = if open(x, z) { LEAVES - 1 } else { LEAVES };
            let d = far[at(x, i as i32 >> 8, z)].min(most as u8);
            b.cells[i] = with_prop(s, "distance", WORDS[d as usize]);
        }
    }
}
