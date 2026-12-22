//! The grids that vanilla keeps its shapes on (`VoxelShape`, `Shapes.join`).
//!
//! A shape is a grid of cells, each of them full or empty, and `VoxelShape.collide` looks for the
//! first full cell ahead of the one that the front of the mover is in. So the lines inside of a
//! shape do nothing to what comes from outside, but what is in the shape already (a piston's arm
//! came through it, a slab was put where it stands) stops at the next line on its way. Which lines
//! there are follows from how vanilla puts a shape together: a box whose sides are at eighths is
//! kept on halves, quarters or eighths of the block, any other box has only its own sides, and
//! joining two shapes joins their lines.

use super::physics::Aabb;
use crate::world::movers::Box3;

/// Two lines closer than this are one.
const EPS: f64 = 1.0e-7;

#[derive(Clone)]
pub struct Grid {
    /// Where the lines are, on each axis.
    at: [Vec<f64>; 3],
    /// `CubeVoxelShape`: evenly spaced from 0 to 1.
    even: bool,
    /// Which cells are full: x, then y, then z.
    full: Vec<bool>,
}

/// `Shapes.findBits`: into how many parts of the block an axis is cut for a box from `min` to
/// `max` (as a power of two), if its sides are at eighths.
fn find_bits(min: f64, max: f64) -> Option<u32> {
    if min < -EPS || max > 1.0000001 {
        return None;
    }
    (0..=3).find(|&bits| {
        let n = (1u32 << bits) as f64;
        [min, max].iter().all(|c| (c * n - (c * n + 0.5).floor()).abs() < EPS * n)
    })
}

fn even(parts: usize) -> Vec<f64> {
    (0..=parts).map(|i| i as f64 / parts as f64).collect()
}

/// `Shapes.createIndexMerger`: the lines of two axes put together, and whether they are still
/// evenly spaced.
fn merged(cost: usize, a: &[f64], b: &[f64], both_even: bool) -> (Vec<f64>, bool) {
    // (Halves, quarters and eighths: the finer one has all lines of the other.)
    let parts = a.len().max(b.len()) - 1;
    if both_even && cost * parts <= 256 {
        return (even(parts), true);
    }
    let mut all: Vec<f64> = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let next = if i < a.len() && (j >= b.len() || a[i] < b[j] + EPS) {
            i += 1;
            a[i - 1]
        } else {
            j += 1;
            b[j - 1]
        };
        if all.last().is_none_or(|&last| last < next - EPS) {
            all.push(next);
        }
    }
    (all, false)
}

impl Grid {
    /// `Shapes.create`.
    fn of(b: Box3) -> Grid {
        let bits: [Option<u32>; 3] = std::array::from_fn(|a| find_bits(b[0][a], b[1][a]));
        let [Some(x), Some(y), Some(z)] = bits else {
            return Grid { at: std::array::from_fn(|a| vec![b[0][a], b[1][a]]), even: false, full: vec![true] };
        };
        let at = [x, y, z].map(|bits| even(1 << bits));
        let full = Self::cells(&at).map(|c| Self::holds(&at, c, &b)).collect();
        Grid { at, even: true, full }
    }

    /// The middle of every cell, in the order of `full`.
    fn cells(at: &[Vec<f64>; 3]) -> impl Iterator<Item = [usize; 3]> + use<> {
        let n: [usize; 3] = std::array::from_fn(|a| at[a].len() - 1);
        (0..n[0]).flat_map(move |x| (0..n[1]).flat_map(move |y| (0..n[2]).map(move |z| [x, y, z])))
    }

    /// Whether the middle of a cell is in the box.
    fn holds(at: &[Vec<f64>; 3], c: [usize; 3], b: &Box3) -> bool {
        (0..3).all(|a| {
            let mid = (at[a][c[a]] + at[a][c[a] + 1]) / 2.0;
            b[0][a] < mid && mid < b[1][a]
        })
    }

    fn is_full(&self, [x, y, z]: [usize; 3]) -> bool {
        self.full[(x * (self.at[1].len() - 1) + y) * (self.at[2].len() - 1) + z]
    }

    /// `Shapes.joinUnoptimized` with `OR`.
    fn join(&self, o: &Grid) -> Grid {
        let both = self.even && o.even;
        let (x, ex) = merged(1, &self.at[0], &o.at[0], both);
        let (y, ey) = merged(x.len() - 1, &self.at[1], &o.at[1], both);
        let (z, ez) = merged((x.len() - 1) * (y.len() - 1), &self.at[2], &o.at[2], both);
        let at = [x, y, z];
        let mine = |g: &Grid, c: [usize; 3]| {
            let cell: [Option<usize>; 3] = std::array::from_fn(|a| {
                let mid = (at[a][c[a]] + at[a][c[a] + 1]) / 2.0;
                g.at[a].windows(2).position(|w| w[0] < mid && mid < w[1])
            });
            matches!(cell, [Some(x), Some(y), Some(z)] if g.is_full([x, y, z]))
        };
        let full = Self::cells(&at).map(|c| mine(self, c) || mine(o, c)).collect();
        Grid { at, even: ex && ey && ez, full }
    }

    /// `DiscreteVoxelShape.forAllBoxes`: as few boxes as its scan makes of the shape.
    fn boxes(&self) -> Vec<Box3> {
        let n: [usize; 3] = std::array::from_fn(|a| self.at[a].len() - 1);
        let mut left = self.clone();
        let mut out = Vec::new();
        let row = |g: &Grid, x: usize, y: usize, z: std::ops::Range<usize>| x < n[0] && y < n[1] && z.clone().all(|z| g.is_full([x, y, z]));
        for y in 0..n[1] {
            for x in 0..n[0] {
                let mut z = 0;
                while z < n[2] {
                    if !left.is_full([x, y, z]) {
                        z += 1;
                        continue;
                    }
                    let end = (z..n[2]).find(|&e| !left.is_full([x, y, e])).unwrap_or(n[2]);
                    let (mut ex, mut ey) = (x + 1, y + 1);
                    while row(&left, ex, y, z..end) {
                        ex += 1;
                    }
                    while (x..ex).all(|x| row(&left, x, ey, z..end)) {
                        ey += 1;
                    }
                    for (cx, cy, cz) in (x..ex).flat_map(|x| (y..ey).flat_map(move |y| (z..end).map(move |z| (x, y, z)))) {
                        left.full[(cx * n[1] + cy) * n[2] + cz] = false;
                    }
                    out.push([[self.at[0][x], self.at[1][y], self.at[2][z]], [self.at[0][ex], self.at[1][ey], self.at[2][end]]]);
                    z = end;
                }
            }
        }
        out
    }

    /// `VoxelShape.optimize`: the grid of a shape that is made of these boxes (in the order in
    /// which `forAllBoxes` finds them, which is also the order of the registry's shapes).
    fn from_boxes(boxes: &[Box3]) -> Option<Grid> {
        let mut all = boxes.iter().map(|b| Grid::of(*b));
        let first = all.next()?;
        Some(all.fold(first, |g, b| g.join(&b)))
    }

    /// The grid of a block's shape, given its boxes seen from the block's corner.
    pub fn of_block(boxes: &[[f32; 6]]) -> Option<Grid> {
        let boxes: Vec<Box3> = boxes.iter().map(|b| std::array::from_fn(|i| std::array::from_fn(|a| b[i * 3 + a] as f64))).collect();
        let mut grid = Self::from_boxes(&boxes)?;
        // Two shapes are turned ones (`Shapes.rotate`), whose lines are not what their boxes
        // would give: the arm of a piston that faces up, and an anvil that faces west.
        let lines: &[(usize, &[f64])] = match boxes[0] {
            [[0.375, -0.25, 0.375], [0.625, 1.0, 0.625]] => &[(0, &[0.0, 0.375, 0.625, 1.0]), (2, &[0.0, 0.375, 0.625, 1.0])],
            [[0.125, 0.0, 0.125], [0.875, 0.25, 0.875]] if boxes[1][0][2] == 0.25 => &[(1, &[0.0, 0.25, 0.3125, 0.5, 0.625, 0.75, 1.0])],
            _ => &[],
        };
        for (axis, at) in lines {
            grid.at[*axis] = at.to_vec();
        }
        if !lines.is_empty() {
            grid.full = Self::cells(&grid.at).map(|c| boxes.iter().any(|b| Self::holds(&grid.at, c, b))).collect();
        }
        Some(grid)
    }

    /// The grid of a block that a piston moves, together with the base that stays behind
    /// (`Shapes.or`, which cuts the shape into boxes anew).
    pub fn of_moving(still: &[Box3], moving: &[Box3]) -> Option<Grid> {
        let both = match (Self::from_boxes(still), Self::from_boxes(moving)) {
            (Some(a), Some(b)) => a.join(&b),
            (a, b) => a.or(b)?,
        };
        Self::from_boxes(&both.boxes())
    }

    /// Whether there are lines inside of the shape's bounds at all.
    fn has_inner_lines(&self) -> bool {
        self.at.iter().any(|a| a.len() > 2)
    }

    /// The full cells that may stop something which is inside the shape already, for a shape
    /// whose corner is at `at`: those in `area` that `inside` does not overlap.
    pub fn cells_ahead(&self, at: [f64; 3], inside: &Aabb, area: &Aabb, out: &mut Vec<Aabb>) {
        if !self.has_inner_lines() {
            return;
        }
        for c in Self::cells(&self.at).filter(|&c| self.is_full(c)) {
            let cell = Aabb { min: std::array::from_fn(|a| at[a] + self.at[a][c[a]]), max: std::array::from_fn(|a| at[a] + self.at[a][c[a] + 1]) };
            if cell.intersects(area) && !overlaps(&cell, inside) {
                out.push(cell);
            }
        }
    }
}

/// Whether two boxes share more than what rounding may leave them.
#[inline]
pub fn overlaps(a: &Aabb, b: &Aabb) -> bool {
    (0..3).all(|i| a.min[i] + EPS < b.max[i] && a.max[i] - EPS > b.min[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_as_in_vanilla() {
        let lines = |b: &[[f32; 6]]| Grid::of_block(b).unwrap().at;
        // A slab: halves in height. A whole block and a door have only their sides.
        assert_eq!(lines(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]), [vec![0.0, 1.0], vec![0.0, 0.5, 1.0], vec![0.0, 1.0]]);
        assert_eq!(lines(&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]), [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]]);
        assert_eq!(lines(&[[0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]]), [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 0.1875]]);
    }

    #[test]
    fn an_arm_together_with_its_base() {
        // A sticky piston that faces up, its arm half way back.
        let still = [[[0.0, 0.0, 0.0], [1.0, 0.75, 1.0]]];
        let plate = [[0.0, 0.0, 0.375, 1.0], [0.375, 0.0, 1.0, 0.375], [0.375, 0.625, 1.0, 1.0], [0.625, 0.375, 1.0, 0.625]];
        let mut moving = vec![[[0.375, 0.25, 0.375], [0.625, 1.5, 0.625]]];
        moving.extend(plate.map(|[x0, z0, x1, z1]| [[x0, 1.25, z0], [x1, 1.5, z1]]));
        let across = vec![0.0, 0.375, 0.625, 1.0];
        assert_eq!(Grid::of_moving(&still, &moving).unwrap().at, [across.clone(), vec![0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5], across]);
    }
}
