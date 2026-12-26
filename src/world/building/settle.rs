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

/// Has fences, panes, stairs, wires... reach for each other. `walls`: walls as well. (Files say all
/// of plugins' blocks.)
pub fn settle(b: &mut Building, walls: bool) {
    halves(b);
    let [w, h, d] = b.size.map(|v| v as i32);
    let height = (h + 15) / 16 * 16;
    let at = |x: i32, y: i32, z: i32| (x + z * w + y * w * d) as usize;
    let mut known: std::collections::HashMap<u16, bool> = Default::default();
    let mut wanted = |s: u16| s != NONE && *known.entry(s).or_insert_with(|| reaches(s) && !registry().is_custom(s) && (walls || class(s) != "WallBlock"));
    for cz in 0..(d + 15) / 16 {
        for cx in 0..(w + 15) / 16 {
            // From above: a wall is tall under what it carries.
            let mut todo = Vec::new();
            for y in (0..h).rev() {
                for z in cz * 16..(cz * 16 + 16).min(d) {
                    todo.extend((cx * 16..(cx * 16 + 16).min(w)).filter(|&x| wanted(b.cells[at(x, y, z)])).map(|x| P::new(x, y, z)));
                }
            }
            if todo.is_empty() {
                continue;
            }
            let mut protos: Vec<Proto> = (0..9).map(|i| Proto::new(cx + i % 3 - 1, cz + i / 3 - 1, 0, height)).collect();
            protos.iter_mut().for_each(Proto::prime);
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
                for &p in &todo {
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
                        b.cells[at(p.x, p.y, p.z)] = new;
                    }
                }
            }
        }
    }
}
