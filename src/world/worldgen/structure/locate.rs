//! Finding the nearest structure (/locate, exploration maps, eyes of ender).

use super::{Placement, generate_one, registry, strip, try_generate};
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
    // (In a land a plugin makes, chunks have to be made to look at.)
    let radius = if g.own.is_some() { radius.min(8) } else { radius };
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
    // `StructureCheck.checkStructurePresence`: where none of those wanted could stand, the
    // others of the set (a whole village, say) are not built just to be turned down.
    // Chunks that were saved have what they have, whatever this version would put there.
    let past = g.past().filter(|p| !p.all_new());
    let past = past.as_ref();
    let saved = &|cx: i32, cz: i32| -> Option<Vec<usize>> {
        let starts = past?.starts(cx, cz)?;
        Some(starts.0.iter().filter(|(_, s)| s.as_compound().is_some_and(|s| s.str("id") != Some("INVALID"))).filter_map(|(id, _)| reg.def(strip(id))).collect())
    };
    let may_be = |set: usize, cx: i32, cz: i32| past.is_some_and(|p| p.starts(cx, cz).is_some()) || state.is_structure_chunk(g, set, cx, cz);
    let could = &|set: usize, list: &[usize], (cx, cz): (i32, i32)| -> bool {
        if let Some(there) = saved(cx, cz) {
            return there.iter().any(|d| list.contains(d));
        }
        reg.sets[set].entries.iter().all(|e| list.contains(&e.0)) || list.iter().any(|&d| generate_one(g, d, cx, cz).is_some())
    };
    let mut generating_at = |set: usize, list: &[usize], cx: i32, cz: i32| -> Option<([i32; 3], usize)> {
        let structure = match saved(cx, cz) {
            Some(there) => *list.iter().find(|d| there.contains(d))?,
            None => try_generate(g, set, cx, cz).map(|s| s.structure).filter(|d| list.contains(d))?,
        };
        if !accept((cx, cz), structure) {
            return None;
        }
        let off = reg.sets[set].locate_offset;
        Some(([cx * 16 + off.0, off.1, cz * 16 + off.2], structure))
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
                let Some(rings) = state.rings(*set) else { continue };
                let mut closest: Option<([i32; 3], usize)> = None;
                let mut closest_d = f64::MAX;
                // (Only those that may be closer than what was found before them have to be
                // looked for: these, if the structure fits everywhere.)
                let above = (32 - origin[1]) as f64;
                let between = |p: &super::RingPlace| {
                    let (near, far) = p.between(origin[0] as f64, origin[2] as f64);
                    (near + above * above, far + above * above)
                };
                let mut surely = f64::MAX;
                rings.look_for(
                    g,
                    rings.list.iter().filter(|p| {
                        let (near, far) = between(p);
                        let may = near < surely;
                        surely = surely.min(far);
                        may
                    }),
                );
                for p in &rings.list {
                    if between(p).0 >= closest_d {
                        continue;
                    }
                    let (cx, cz) = rings.place(g, p);
                    let d = dist2([cx * 16 + 8, 32, cz * 16 + 8]);
                    if closest.is_none() || d < closest_d {
                        if may_be(*set, cx, cz)
                            && could(*set, list, (cx, cz))
                            && let Some(hit) = generating_at(*set, list, cx, cz)
                        {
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
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let (ocx, ocz) = (origin[0] >> 4, origin[2] >> 4);
    for r in 0..=radius {
        let mut found = false;
        for (set, list) in &spread {
            let Placement::Spread { spacing, .. } = reg.sets[*set].placement else { continue };
            let ring: Vec<(i32, i32)> = (-r..=r)
                .flat_map(|x| (-r..=r).map(move |z| (x, z)))
                .filter(|(x, z)| x.abs() == r || z.abs() == r)
                .map(|(x, z)| state.spread_chunk(&reg.sets[*set], ocx + spacing * x, ocz + spacing * z))
                .filter(|&(cx, cz)| may_be(*set, cx, cz))
                .collect();
            // Whether any could stand there is asked for a few chunks at once.
            let hit = ring.chunks(threads).find_map(|part| {
                let fits: Vec<bool> = std::thread::scope(|sc| {
                    let rest: Vec<_> = part[1..].iter().map(|&at| sc.spawn(move || could(*set, list, at))).collect();
                    std::iter::once(could(*set, list, part[0])).chain(rest.into_iter().map(|t| t.join().unwrap())).collect()
                });
                part.iter().zip(fits).filter(|p| p.1).find_map(|(&(cx, cz), _)| generating_at(*set, list, cx, cz))
            });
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
