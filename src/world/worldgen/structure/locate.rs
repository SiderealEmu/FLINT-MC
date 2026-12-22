//! Finding the nearest structure (/locate, exploration maps, eyes of ender).

use super::{Placement, generate_one, registry, try_generate};
use crate::world::worldgen::terrain::Generator;

/// Vanilla `ChunkGenerator.findNearestMapStructure`: concentric-ring sets by their ring
/// positions, random-spread sets ring by ring out to `radius` chunks. `accept(start chunk,
/// structure)` is asked about every start found on the way, in vanilla's order, and may
/// turn it down: exploration maps skip structures already on a map and claim the ones they
/// take (`tryAddReference`); /locate takes anything.
pub fn find_nearest(
    g: &Generator,
    wanted: &[usize],
    origin: [i32; 3],
    radius: i32,
    accept: &mut dyn FnMut((i32, i32), usize) -> bool,
) -> Option<([i32; 3], usize)> {
    let reg = registry();
    let state = g.structure_state();
    // Placements to scan with the wanted structures they hold, in first-seen order.
    let mut scans: Vec<(usize, Vec<usize>)> = Vec::new();
    for &d in wanted.iter().filter(|&&d| state.may_have(d)) {
        for &s in &state.possible {
            if reg.sets[s].entries.iter().any(|e| e.0 == d) {
                match scans.iter_mut().find(|e| e.0 == s) {
                    Some(e) => e.1.push(d),
                    None => scans.push((s, vec![d])),
                }
            }
        }
    }
    let mut generating_at = |set: usize, list: &[usize], cx: i32, cz: i32| -> Option<([i32; 3], usize)> {
        if !state.is_structure_chunk(g, set, cx, cz) {
            return None;
        }
        // `StructureCheck.checkStructurePresence`: where none of those wanted could stand, the
        // others of the set (a whole village, say) are not built just to be turned down.
        let others = reg.sets[set].entries.iter().any(|e| !list.contains(&e.0));
        if others && !list.iter().any(|&d| generate_one(g, d, cx, cz).is_some()) {
            return None;
        }
        let start = try_generate(g, set, cx, cz)?;
        if !list.contains(&start.structure) || !accept((cx, cz), start.structure) {
            return None;
        }
        let off = reg.sets[set].locate_offset;
        Some(([cx * 16 + off.0, off.1, cz * 16 + off.2], start.structure))
    };
    let dist2 = |p: [i32; 3]| -> f64 {
        let d = [(p[0] - origin[0]) as f64, (p[1] - origin[1]) as f64, (p[2] - origin[2]) as f64];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    let mut nearest: Option<([i32; 3], usize)> = None;
    let mut best = f64::MAX;
    let mut spread = Vec::new();
    for (set, list) in &scans {
        match reg.sets[*set].placement {
            Placement::Rings { .. } => {
                let Some((positions, _)) = state.ring_positions(g, *set) else { continue };
                let mut closest: Option<([i32; 3], usize)> = None;
                let mut closest_d = f64::MAX;
                for &(cx, cz) in positions {
                    let d = dist2([cx * 16 + 8, 32, cz * 16 + 8]);
                    if closest.is_none() || d < closest_d {
                        if let Some(hit) = generating_at(*set, list, cx, cz) {
                            closest = Some(hit);
                            closest_d = d;
                        }
                    }
                }
                if let Some(hit) = closest {
                    let d = dist2(hit.0);
                    if d < best {
                        best = d;
                        nearest = Some(hit);
                    }
                }
            }
            Placement::Spread { .. } => spread.push((*set, list.clone())),
            Placement::Origin => {}
        }
    }
    let (ocx, ocz) = (origin[0] >> 4, origin[2] >> 4);
    for r in 0..=radius {
        let mut found = false;
        for (set, list) in &spread {
            let Placement::Spread { spacing, .. } = reg.sets[*set].placement else { continue };
            let mut hit = None;
            'ring: for x in -r..=r {
                let x_edge = x == -r || x == r;
                for z in -r..=r {
                    if x_edge || z == -r || z == r {
                        let (cx, cz) = state.spread_chunk(&reg.sets[*set], ocx + spacing * x, ocz + spacing * z);
                        if let Some(h) = generating_at(*set, list, cx, cz) {
                            hit = Some(h);
                            break 'ring;
                        }
                    }
                }
            }
            if let Some(h) = hit {
                found = true;
                let d = dist2(h.0);
                if d < best {
                    best = d;
                    nearest = Some(h);
                }
            }
        }
        if found {
            return nearest;
        }
    }
    nearest
}
