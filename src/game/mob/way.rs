//! The way an entity takes through the blocks in a tick (`Entity.Movement`,
//! `Entity.checkInsideBlocks`): which blocks it meets, and in what order. The order counts
//! where one block's effect builds on another's: at the top of a bubble column, a wide mob
//! on its way up goes twice as fast as one that hangs there.

use super::motion::moved;
use crate::game::physics::Aabb;

/// Vanilla `1.0E-5F`.
const EPS: f64 = 1.0e-5_f32 as f64;

/// `Entity.Movement`: a move the block effects follow, axis by axis when it carries the
/// movement it was asked to make.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub asked: Option<[f64; 3]>,
}

fn len2(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

fn floor3(p: [f64; 3]) -> [i32; 3] {
    p.map(|c| c.floor() as i32)
}

impl Move {
    /// The parts the block effects check, with the move along each axis in turn when it knows
    /// the movement it was asked to make (`Direction.axisStepOrder`: Y, then the larger of X
    /// and Z, then the other).
    pub fn parts(&self) -> impl Iterator<Item = ([f64; 3], [f64; 3])> + use<> {
        let d: [f64; 3] = std::array::from_fn(|a| self.to[a] - self.from[a]);
        let mut out = [None; 3];
        match self.asked {
            Some(a) if len2(d) > 0.0 => {
                let order = if a[0].abs() < a[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
                let mut p = self.from;
                for (part, axis) in out.iter_mut().zip(order) {
                    if d[axis] != 0.0 {
                        let mut to = p;
                        to[axis] += d[axis];
                        *part = Some((p, to));
                        p = to;
                    }
                }
            }
            _ => out[0] = Some((self.from, self.to)),
        }
        out.into_iter().flatten()
    }
}

/// The blocks a box meets on its way, in vanilla's order (`forEachBlockIntersectedBetween`):
/// first those it starts in, then what it comes into along the way. (A move is taken axis by
/// axis; one that is not, a teleport, meets every block of the box around it.)
pub struct Cells {
    first: [i32; 3],
    /// The way to go along each axis, 1 or -1, and how far.
    step: [i32; 3],
    len: [i32; 3],
    /// The axes from the slowest to the fastest.
    order: [usize; 3],
    next: Option<[i32; 3]>,
}

impl Cells {
    fn new(lo: [i32; 3], hi: [i32; 3], d: [f64; 3], order: [usize; 3]) -> Cells {
        let up = d.map(|d| d >= 0.0);
        Cells {
            first: std::array::from_fn(|a| if up[a] { lo[a] } else { hi[a] }),
            step: up.map(|u| if u { 1 } else { -1 }),
            len: std::array::from_fn(|a| hi[a] - lo[a]),
            order,
            next: (0..3).all(|a| hi[a] >= lo[a]).then_some([0; 3]),
        }
    }

    /// The box is at `to` after having gone `d`.
    pub fn on_way(to: &Aabb, d: [f64; 3]) -> [Cells; 2] {
        let (lo, hi) = (floor3(to.min), floor3(to.max));
        if len2(d) < EPS * EPS {
            // `BlockPos.betweenClosed`.
            return [Cells::new(lo, hi, [0.0; 3], [2, 1, 0]), Cells::new([0; 3], [-1; 3], d, [2, 1, 0])];
        }
        let from = moved(to, d.map(|c| -c));
        let (lo0, hi0) = (floor3(from.min), floor3(from.max));
        // `Direction.axisStepOrder`.
        let order = if d[0].abs() < d[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
        let start = Cells::new(lo0, hi0, d, order);
        // The rest of the way: what lies beyond the box it started in, layer by layer.
        let along = (0..3).fold(1, |m, a| if d[a].abs() > d[m].abs() { a } else { m });
        let (mut l, mut h) = (std::array::from_fn(|a| lo[a].min(lo0[a])), std::array::from_fn(|a| hi[a].max(hi0[a])));
        if (0..3).all(|a| a == along || d[a] == 0.0) {
            if d[along] >= 0.0 { l[along] = hi0[along] + 1 } else { h[along] = lo0[along] - 1 }
        }
        let layers = match along {
            0 => [0, 1, 2],
            2 => [2, 1, 0],
            _ => [1, 0, 2],
        };
        [start, Cells::new(l, h, d, layers)]
    }
}

impl Iterator for Cells {
    type Item = [i32; 3];

    fn next(&mut self) -> Option<[i32; 3]> {
        let i = self.next?;
        let cell = std::array::from_fn(|a| self.first[a] + self.step[a] * i[a]);
        self.next = None;
        for (n, &axis) in self.order.iter().enumerate().rev() {
            if i[axis] < self.len[axis] {
                let mut j = i;
                j[axis] += 1;
                for &faster in &self.order[n + 1..] {
                    j[faster] = 0;
                }
                self.next = Some(j);
                break;
            }
        }
        Some(cell)
    }
}
