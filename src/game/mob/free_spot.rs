//! `CollisionGetter.findFreePosition`: the nearest place where a box is clear of the blocks. Who
//! rode something that is gone, whoever leaves a portal, what has grown and new experience orbs are
//! put there.

use super::view::{BlockView, block_boxes_for};
use crate::game::collide::Who;
use crate::game::physics::Aabb;

/// Shapes take coordinates this close together for the same (`Shapes.EPSILON`).
const EPSILON: f64 = 1.0e-7;

/// The point nearest to `want` in the box `centers` where a box of `size` around it meets no
/// block; None when there is no such point.
///
/// Blocks are widened by half the size, which turns the box into a point, and cut out of
/// `centers`. Of points equally near, the one in the first part of what is left counts, parts
/// being put together as vanilla does (`DiscreteVoxelShape.forAllBoxes`).
pub fn free_spot(v: &dyn BlockView, who: &Who, centers: &Aabb, want: [f64; 3], size: [f64; 3]) -> Option<[f64; 3]> {
    if (0..3).any(|a| centers.max[a] - centers.min[a] < EPSILON) {
        return None;
    }
    let half = size.map(|s| s / 2.0);
    let mut blocks = Vec::new();
    let area = Aabb { min: std::array::from_fn(|a| centers.min[a] - size[a]), max: std::array::from_fn(|a| centers.max[a] + size[a]) };
    block_boxes_for(v, who, &area, &mut blocks);
    let border = v.border();
    blocks.retain(|b| border.contains_box(b));
    for b in &mut blocks {
        *b = Aabb { min: std::array::from_fn(|a| b.min[a] - half[a]), max: std::array::from_fn(|a| b.max[a] + half[a]) };
    }
    blocks.retain(|b| b.intersects(centers));
    if blocks.is_empty() {
        return Some(nearest(want, centers));
    }
    // Every side of a block is a cut through `centers`.
    let cuts: [Vec<f64>; 3] = std::array::from_fn(|a| {
        let mut at: Vec<f64> = blocks.iter().flat_map(|b| [b.min[a], b.max[a]]).filter(|&c| c > centers.min[a] && c < centers.max[a]).collect();
        at.extend([centers.min[a], centers.max[a]]);
        at.sort_unstable_by(f64::total_cmp);
        at.dedup_by(|next, last| *last >= *next - EPSILON);
        at
    });
    let [nx, ny, nz] = [0, 1, 2].map(|a: usize| cuts[a].len() - 1);
    let at = |x: usize, y: usize, z: usize| (y * nx + x) * nz + z;
    let mut free = vec![true; nx * ny * nz];
    for b in &blocks {
        // The cells whose middle is in the block.
        let inside: [std::ops::Range<usize>; 3] = std::array::from_fn(|a| {
            let middle = |i: usize| (cuts[a][i] + cuts[a][i + 1]) / 2.0;
            let n = cuts[a].len() - 1;
            let from = (0..n).find(|&i| middle(i) > b.min[a]).unwrap_or(n);
            from..(from..n).find(|&i| middle(i) > b.max[a]).unwrap_or(n)
        });
        for y in inside[1].clone() {
            for x in inside[0].clone() {
                free[at(x, y, 0)..][inside[2].clone()].fill(false);
            }
        }
    }
    let mut best: Option<(f64, [f64; 3])> = None;
    for y in 0..ny {
        for x in 0..nx {
            let mut z = 0;
            while z < nz {
                if !free[at(x, y, z)] {
                    z += 1;
                    continue;
                }
                // As long as it goes, then as wide, then as high.
                let end = (z..nz).find(|&e| !free[at(x, y, e)]).unwrap_or(nz);
                let row = |free: &[bool], x: usize, y: usize| free[at(x, y, z)..at(x, y, 0) + end].iter().all(|&f| f);
                let x1 = (x + 1..nx).find(|&x| !row(&free, x, y)).unwrap_or(nx);
                let y1 = (y + 1..ny).find(|&y| !(x..x1).all(|x| row(&free, x, y))).unwrap_or(ny);
                for y in y..y1 {
                    for x in x..x1 {
                        free[at(x, y, z)..at(x, y, 0) + end].fill(false);
                    }
                }
                let part = Aabb { min: [cuts[0][x], cuts[1][y], cuts[2][z]], max: [cuts[0][x1], cuts[1][y1], cuts[2][end]] };
                let p = nearest(want, &part);
                let d = (0..3).map(|a| (want[a] - p[a]) * (want[a] - p[a])).sum::<f64>();
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, p));
                }
                z = end;
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The point of a box nearest to another.
fn nearest(p: [f64; 3], b: &Aabb) -> [f64; 3] {
    std::array::from_fn(|a| p[a].clamp(b.min[a], b.max[a]))
}

/// `Entity.fudgePositionAfterSizeChange`: where something at `pos` that was `was` wide and high
/// has room now that it is `now`: no farther from its old middle than half of what it has grown.
/// None: there is no room.
pub fn after_growth(v: &dyn BlockView, who: &Who, pos: [f64; 3], was: [f32; 2], now: [f32; 2]) -> Option<[f64; 3]> {
    let more = [0, 1].map(|i| (now[i] - was[i]).max(0.0) as f64 + 1.0e-6);
    let [w, h] = now.map(|s| s as f64);
    let old = was[1] as f64;
    let middle = [pos[0], pos[1] + (was[1] / 2.0) as f64, pos[2]];
    if let Some(c) = free_spot(v, who, &around(middle, [more[0], more[1], more[0]]), middle, [w, h, w]) {
        return Some([c[0], c[1] - (now[1] / 2.0) as f64, c[2]]);
    }
    if now[0] <= was[0] || now[1] <= was[1] {
        return None;
    }
    // At least to the sides.
    let c = free_spot(v, who, &around(middle, [more[0], 1.0e-6, more[0]]), middle, [w, old, w])?;
    Some([c[0], c[1] + (-old / 2.0 + 1.0e-6), c[2]])
}

/// `AABB.ofSize`.
pub fn around(center: [f64; 3], size: [f64; 3]) -> Aabb {
    Aabb { min: std::array::from_fn(|a| center[a] - size[a] / 2.0), max: std::array::from_fn(|a| center[a] + size[a] / 2.0) }
}
