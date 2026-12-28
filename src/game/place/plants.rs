//! `getStateForPlacement` and `canSurvive` of plants that hang, climb or grow in columns.

use super::*;
use crate::world::worldgen::feature::{level::{Dir, P}, survive::View};

/// `MultifaceBlock.canAttachTo`: a full face of the neighbour towards the block.
fn attaches(world: &impl View, p: P, d: Dir) -> bool {
    crate::world::worldgen::feature::basic::can_attach_to(world, p, d)
}

/// The way a column plant grows (`GrowingPlantBlock.growthDirection`), its head and its body.
fn column(cls: &str) -> Option<(Dir, &'static str, &'static str)> {
    Some(match cls {
        "KelpBlock" | "KelpPlantBlock" => (Dir::Up, "kelp", "kelp_plant"),
        "TwistingVinesBlock" | "TwistingVinesPlantBlock" => (Dir::Up, "twisting_vines", "twisting_vines_plant"),
        "WeepingVinesBlock" | "WeepingVinesPlantBlock" => (Dir::Down, "weeping_vines", "weeping_vines_plant"),
        "CaveVinesBlock" | "CaveVinesPlantBlock" => (Dir::Down, "cave_vines", "cave_vines_plant"),
        _ => return None,
    })
}

/// `canSurvive` of these plants; None for any other block.
pub(super) fn can_survive(world: &impl View, p: P, state: u16) -> Option<bool> {
    let at = |q: P| world.get(q);
    let is = |s: u16, n: &str| name(s) == n;
    let cls = class(state);
    if let Some((grow, head, body)) = column(cls) {
        let q = p.rel(grow.opposite());
        let on = at(q);
        return Some(!(head == "kelp" && in_tag("cannot_support_kelp", on)) && (is(on, head) || is(on, body) || world.sturdy(q, grow)));
    }
    Some(match cls {
        "BambooStalkBlock" | "BambooSaplingBlock" => in_tag("supports_bamboo", at(p.below())),
        "HangingMossBlock" => {
            // `canStayAtPosition`.
            let above = at(p.above());
            attaches(world, p, Dir::Up) || is(above, "pale_hanging_moss")
        }
        "VineBlock" => vine_faces(world, p, state).iter().any(|&f| f),
        "ChorusFlowerBlock" => {
            let below = at(p.below());
            if is(below, "chorus_plant") || in_tag("supports_chorus_flower", below) {
                return Some(true);
            }
            let air = |s: u16| registry().info(s).has(flag::AIR);
            let around = Dir::HORIZONTAL.map(|d| at(p.rel(d)));
            air(below) && around.iter().all(|&n| is(n, "chorus_plant") || air(n)) && around.iter().filter(|&&n| is(n, "chorus_plant")).count() == 1
        }
        "ChorusPlantBlock" => {
            let air = |s: u16| registry().info(s).has(flag::AIR);
            let holds = |s: u16| is(s, "chorus_plant") || in_tag("supports_chorus_plant", s);
            let below = at(p.below());
            let between = !air(at(p.above())) && !air(below);
            for d in Dir::HORIZONTAL {
                let q = p.rel(d);
                if is(at(q), "chorus_plant") {
                    if between {
                        return Some(false);
                    }
                    if holds(at(q.below())) {
                        return Some(true);
                    }
                }
            }
            holds(below)
        }
        _ => return None,
    })
}

const VINE_FACES: [(Dir, &str); 5] = [(Dir::Up, "up"), (Dir::North, "north"), (Dir::South, "south"), (Dir::West, "west"), (Dir::East, "east")];

/// `VineBlock.canSupportAtFace`.
fn vine_holds(world: &impl View, p: P, d: Dir) -> bool {
    if d == Dir::Down {
        return false;
    }
    let above = world.get(p.above());
    attaches(world, p, d) || (d != Dir::Up && class(above) == "VineBlock" && registry().prop(above, DIR_NAMES[d as usize]) == Some("true"))
}

/// The faces of a vine that still hold on to something (`getUpdatedState`).
fn vine_faces(world: &impl View, p: P, state: u16) -> [bool; 5] {
    let stays = |d| if d == Dir::Up { crate::world::worldgen::feature::basic::vine_top_stays(world, p) } else { vine_holds(world, p, d) };
    VINE_FACES.map(|(d, n)| registry().prop(state, n) == Some("true") && stays(d))
}

/// `is(FluidTags.WATER) && isFull()`: a source, or water that falls.
pub(super) fn full_water(state: u16) -> bool {
    let f = crate::game::fluid::of(state);
    f.kind == crate::data::behavior::WATER && f.amount == 8
}

/// `getStateForPlacement` of these plants at `p`, where `target` is now: None for any other
/// block, Some(None) when it can't go there.
pub(super) fn placed(world: &World, look: &[u8], p: P, target: u16, block: u16) -> Option<Option<u16>> {
    let r = registry();
    let at = |q: P| world.get_block(q.x, q.y, q.z);
    let default = crate::game::kind::default_state;
    let cls = class(block);
    if let Some((grow, head, body)) = column(cls) {
        if head == "kelp" && !full_water(target) {
            return Some(None);
        }
        let next = at(p.rel(grow));
        return Some(Some(if name(next) == head || name(next) == body {
            default(body)
        } else {
            r.with_prop(default(head), "age", &fastrand::u32(0..25).to_string())
        }));
    }
    Some(match cls {
        "SeagrassBlock" => full_water(target).then_some(block),
        "BambooStalkBlock" => {
            let below = at(p.below());
            if crate::game::fluid::of(target).kind != 0 || !in_tag("supports_bamboo", below) {
                None
            } else if name(below) == "bamboo_sapling" {
                Some(r.with_prop(block, "age", "0"))
            } else if name(below) == "bamboo" {
                Some(r.with_prop(block, "age", if r.prop(below, "age") == Some("0") { "0" } else { "1" }))
            } else {
                let above = at(p.above());
                Some(if name(above) == "bamboo" { r.with_prop(block, "age", r.prop(above, "age").unwrap_or("0")) } else { default("bamboo_sapling") })
            }
        }
        "ChorusPlantBlock" => {
            let mut s = block;
            for d in Dir::ALL {
                let n = at(p.rel(d));
                let joins = matches!(name(n), "chorus_plant" | "chorus_flower") || (d == Dir::Down && in_tag("supports_chorus_plant", n));
                s = r.with_prop(s, DIR_NAMES[d as usize], if joins { "true" } else { "false" });
            }
            Some(s)
        }
        "MossyCarpetBlock" => Some(crate::world::worldgen::feature::basic::carpet_updated(block, world, p, true)),
        // Planted by hand it is fully grown.
        "MangrovePropaguleBlock" => Some(r.with_prop(block, "age", "4")),
        "VineBlock" => {
            // A face more on the vine that is there, or a new vine.
            let there = class(target) == cls;
            let base = if there { target } else { block };
            for &d in look {
                let dir = Dir::ALL[d as usize];
                let n = DIR_NAMES[d as usize];
                if dir != Dir::Down && !(there && r.prop(base, n) == Some("true")) && vine_holds(world, p, dir) {
                    return Some(Some(r.with_prop(base, n, "true")));
                }
            }
            there.then_some(base)
        }
        _ => return None,
    })
}
