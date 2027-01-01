//! Where a dimension ends (vanilla `WorldBorder`): its four edges, and what they stop. The
//! game keeps the rest of a border (its size, how it moves, what it does to players) with
//! the `/worldborder` command (game/sim/commands/border.rs) and puts the edges here, where
//! everything that moves through a world can see them.

use super::dim::Dim;
use crate::game::physics::Aabb;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Vanilla keeps positions this far inside the far edges.
const INSIDE: f64 = 1.0e-5_f32 as f64;

/// The lowest x and z that are inside, and the highest x and z.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Edges {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Edges {
    /// No border at all.
    pub const NONE: Edges = Edges { min: [f64::NEG_INFINITY; 2], max: [f64::INFINITY; 2] };

    pub fn center(&self) -> [f64; 2] {
        [(self.min[0] + self.max[0]) / 2.0, (self.min[1] + self.max[1]) / 2.0]
    }

    /// `isWithinBounds(x, z)`.
    pub fn contains(&self, x: f64, z: f64) -> bool {
        self.nearly_contains(x, z, 0.0)
    }

    /// `isWithinBounds(x, z, margin)`.
    fn nearly_contains(&self, x: f64, z: f64, margin: f64) -> bool {
        x >= self.min[0] - margin && x < self.max[0] + margin && z >= self.min[1] - margin && z < self.max[1] + margin
    }

    /// `isWithinBounds(BlockPos)`.
    pub fn contains_block(&self, p: [i32; 3]) -> bool {
        self.contains(p[0] as f64, p[2] as f64)
    }

    /// `isWithinBounds(ChunkPos)`.
    pub fn contains_chunk(&self, cx: i32, cz: i32) -> bool {
        self.contains((cx * 16) as f64, (cz * 16) as f64) && self.contains((cx * 16 + 15) as f64, (cz * 16 + 15) as f64)
    }

    /// `isWithinBounds(AABB)`.
    pub fn contains_box(&self, b: &Aabb) -> bool {
        self.contains(b.min[0], b.min[2]) && self.contains(b.max[0] - INSIDE, b.max[2] - INSIDE)
    }

    /// `getDistanceToBorder`: negative outside.
    pub fn distance(&self, x: f64, z: f64) -> f64 {
        (x - self.min[0]).min(self.max[0] - x).min(z - self.min[1]).min(self.max[1] - z)
    }

    /// `clampVec3ToBound`: a point moved just inside.
    pub fn clamp(&self, x: f64, z: f64) -> (f64, f64) {
        (x.min(self.max[0] - INSIDE).max(self.min[0]), z.min(self.max[1] - INSIDE).max(self.min[1]))
    }

    /// `getCollisionShape` for something at `x`, `z` that moves through `area`, where it is
    /// near enough to meet it (`isInsideCloseToBorder`): four walls on whole blocks, without
    /// an end. Whoever is well outside walks freely.
    pub fn walls(&self, x: f64, z: f64, area: &Aabb) -> Option<[Aabb; 4]> {
        let reach = (area.max[0] - area.min[0]).max(area.max[2] - area.min[2]).max(1.0);
        if self.distance(x, z) >= reach * 2.0 || !self.nearly_contains(x, z, reach) {
            return None;
        }
        const LOW: f64 = f64::NEG_INFINITY;
        const HIGH: f64 = f64::INFINITY;
        Some([
            Aabb { min: [LOW; 3], max: [self.min[0].floor(), HIGH, HIGH] },
            Aabb { min: [self.max[0].ceil(), LOW, LOW], max: [HIGH; 3] },
            Aabb { min: [LOW; 3], max: [HIGH, HIGH, self.min[1].floor()] },
            Aabb { min: [LOW, LOW, self.max[1].ceil()], max: [HIGH; 3] },
        ])
    }

    /// `noBorderCollision` turned round: `area` reaches into a wall.
    pub fn in_wall(&self, x: f64, z: f64, area: &Aabb) -> bool {
        self.walls(x, z, area).is_some_and(|w| w.iter().any(|w| w.intersects(area)))
    }

    /// `clipIncludingBorder`: where something that flies from `from` to `to` meets the border.
    pub fn stops(&self, from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
        (self.contains(from[0], from[2]) && !self.contains(to[0], to[2])).then(|| {
            let (x, z) = self.clamp(to[0], to[2]);
            [x, to[1], z]
        })
    }
}

/// The edges of every dimension, open or not.
pub(super) struct Borders(Vec<[AtomicU64; 4]>);

impl Borders {
    pub(super) fn new() -> Borders {
        let b = Borders(Dim::every().map(|_| Default::default()).collect());
        for d in Dim::every() {
            b.set(d, Edges::NONE);
        }
        b
    }

    pub(super) fn get(&self, d: Dim) -> Edges {
        let [a, b, c, e] = &self.0[d.index()];
        let v = |a: &AtomicU64| f64::from_bits(a.load(Relaxed));
        Edges { min: [v(a), v(b)], max: [v(c), v(e)] }
    }

    pub(super) fn set(&self, d: Dim, e: Edges) {
        for (cell, v) in self.0[d.index()].iter().zip([e.min[0], e.min[1], e.max[0], e.max[1]]) {
            cell.store(v.to_bits(), Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: Edges = Edges { min: [-10.5, -8.0], max: [10.5, 8.0] };

    #[test]
    fn knows_what_is_inside() {
        assert!(E.contains(-10.5, 0.0) && !E.contains(10.5, 0.0) && !E.contains(0.0, -8.1));
        assert!(E.contains_block([-10, 0, 7]) && !E.contains_block([-11, 0, 0]) && !E.contains_block([0, 0, 8]));
        assert!(!E.contains_chunk(0, 0) && Edges { min: [0.0; 2], max: [15.5, 16.0] }.contains_chunk(0, 0));
        // A box may touch the far edge.
        assert!(E.contains_box(&Aabb::at([10.2, 0.0, 0.0], 0.6, 1.8)) && !E.contains_box(&Aabb::at([10.21, 0.0, 0.0], 0.6, 1.8)));
        assert_eq!((E.distance(0.0, 6.0), E.distance(13.0, 0.0)), (2.0, -2.5));
        assert_eq!(E.clamp(20.0, -20.0), (10.5 - INSIDE, -8.0));
        assert!(Edges::NONE.contains(1.0e9, -1.0e9));
    }

    #[test]
    fn its_walls_stand_on_whole_blocks() {
        let near = Aabb::at([9.0, 0.0, 0.0], 0.6, 1.8);
        let walls = E.walls(9.0, 0.0, &near).unwrap();
        assert_eq!((walls[0].max[0], walls[1].min[0], walls[2].max[2], walls[3].min[2]), (-11.0, 11.0, -8.0, 8.0));
        assert!(!E.in_wall(9.0, 0.0, &near) && E.in_wall(10.8, 0.0, &Aabb::at([10.8, 0.0, 0.0], 0.6, 1.8)));
        // Neither someone in the middle nor someone far outside meets them.
        assert!(E.walls(0.0, 0.0, &Aabb::at([0.0; 3], 0.6, 1.8)).is_none());
        assert!(E.walls(12.0, 0.0, &Aabb::at([12.0, 0.0, 0.0], 0.6, 1.8)).is_none());
        assert!(Edges::NONE.walls(0.0, 0.0, &near).is_none());
    }

    #[test]
    fn it_stops_what_flies_out() {
        assert_eq!(E.stops([9.0, 5.0, 0.0], [12.0, 4.0, 1.0]), Some([10.5 - INSIDE, 4.0, 1.0]));
        assert_eq!(E.stops([9.0, 5.0, 0.0], [10.0, 4.0, 1.0]), None);
        assert_eq!(E.stops([11.0, 5.0, 0.0], [12.0, 4.0, 1.0]), None);
    }
}
