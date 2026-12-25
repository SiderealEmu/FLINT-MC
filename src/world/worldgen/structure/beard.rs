//! `Beardifier`: the density structures add to the terrain around them, so villages sit on
//! raised ground, ancient cities get a hollow box and trail ruins end up buried.

use super::bb::BoundingBox;
use super::even::Ground;
use super::jigsaw::{JigsawPiece, Junction, Projection};
use super::{Adapt, Shared, registry};
use crate::world::worldgen::sampler::FieldSampler;
use crate::world::worldgen::volume::Volume;
use std::sync::OnceLock;

const RADIUS: i32 = 12;
const SIZE: i32 = 24;

/// `BEARD_KERNEL`: e^(-d²/16) over a 24³ box, as floats.
fn kernel() -> &'static [f32] {
    static K: OnceLock<Vec<f32>> = OnceLock::new();
    K.get_or_init(|| {
        let mut k = vec![0f32; (SIZE * SIZE * SIZE) as usize];
        for zi in 0..SIZE {
            for xi in 0..SIZE {
                for yi in 0..SIZE {
                    let (dx, dy, dz) = ((xi - RADIUS) as f64, (yi - RADIUS) as f64 + 0.5, (zi - RADIUS) as f64);
                    let d2 = dx * dx + dy * dy + dz * dz;
                    k[(zi * SIZE * SIZE + xi * SIZE + yi) as usize] = std::f64::consts::E.powf(-d2 / 16.0) as f32;
                }
            }
        }
        k
    })
}

/// `Mth.fastInvSqrt`.
fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let i = 6910469410427058090i64 - (x.to_bits() as i64 >> 1);
    let y = f64::from_bits(i as u64);
    y * (1.5 - half * y * y)
}

fn length_sq(x: f32, y: f32, z: f32) -> f32 {
    x * x + y * y + z * z
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let d2 = length_sq(dx, dy, dz);
    if d2 >= 36.0 { 0.0 } else { 1.0 - d2.sqrt() / 6.0 }
}

fn beard(dx: i32, dy: i32, dz: i32, to_ground: i32) -> f32 {
    let (xi, yi, zi) = (dx + RADIUS, dy + RADIUS, dz + RADIUS);
    if !(0..SIZE).contains(&xi) || !(0..SIZE).contains(&yi) || !(0..SIZE).contains(&zi) {
        return 0.0;
    }
    let dyo = to_ground as f32 + 0.5;
    let d2 = length_sq(dx as f32, dyo, dz as f32);
    let value = -dyo * fast_inv_sqrt((d2 / 2.0) as f64) as f32 / 2.0;
    value * kernel()[(zi * SIZE * SIZE + xi * SIZE + yi) as usize]
}

struct Rigid {
    bb: BoundingBox,
    adapt: Adapt,
    ground_level_delta: i32,
}

pub struct Beardifier {
    rigids: Vec<Rigid>,
    junctions: Vec<Junction>,
    affected: BoundingBox,
    /// For structures with `flint:even_ground`, which stand on ground made for them instead.
    even: Option<Ground>,
}

impl Beardifier {
    /// `forStructuresInChunk`: from the chunk's structure references (None when no structure
    /// shapes the terrain here, `Beardifier.EMPTY`).
    pub fn for_chunk(refs: &[(usize, Vec<Shared>)], cx: i32, cz: i32) -> Option<Beardifier> {
        Self::for_square(refs, cx * 16, cz * 16, 16)
    }

    /// The same for `side` by `side` blocks from `x0`, `z0`.
    pub fn for_square(refs: &[(usize, Vec<Shared>)], x0: i32, z0: i32, side: i32) -> Option<Beardifier> {
        let last = side - 1;
        let reg = registry();
        let mut rigids = Vec::new();
        let mut junctions = Vec::new();
        let mut any: Option<BoundingBox> = None;
        let mut even: Option<Ground> = None;
        let mut include = |b: BoundingBox| match &mut any {
            Some(a) => a.encapsulate(&b),
            None => any = Some(b),
        };
        for (structure, starts) in refs {
            let adapt = reg.defs[*structure].adapt;
            if adapt == Adapt::None {
                continue;
            }
            for s in starts {
                let s = s.lock().unwrap();
                let jigsaw = |p: &'_ dyn super::Piece| p.as_any().downcast_ref::<JigsawPiece>().is_some_and(|j| j.street.is_some());
                let evened = s.pieces.iter().any(|p| jigsaw(&**p));
                for p in &s.pieces {
                    let bb = *p.bb();
                    if !bb.intersects_xz(x0 - RADIUS, z0 - RADIUS, x0 + last + RADIUS, z0 + last + RADIUS) {
                        continue;
                    }
                    match p.as_any().downcast_ref::<JigsawPiece>() {
                        Some(j) if evened => {
                            let even = even.get_or_insert_with(|| Ground::new(x0, z0, side));
                            match &j.street {
                                Some(street) => even.street(street, &j.cells()),
                                None => even.house(&bb, bb.min_y + j.ground_level_delta),
                            }
                        }
                        Some(j) => {
                            if j.element.projection() == Projection::Rigid {
                                rigids.push(Rigid { bb, adapt, ground_level_delta: j.ground_level_delta });
                                include(bb);
                            }
                            for jn in &j.junctions {
                                let (x, z) = (jn.source_x, jn.source_z);
                                if x > x0 - RADIUS && z > z0 - RADIUS && x < x0 + last + RADIUS && z < z0 + last + RADIUS {
                                    junctions.push(*jn);
                                    include(BoundingBox::new(x, jn.source_ground_y, z, x, jn.source_ground_y, z));
                                }
                            }
                        }
                        None => {
                            rigids.push(Rigid { bb, adapt, ground_level_delta: 0 });
                            include(bb);
                        }
                    }
                }
            }
        }
        let even = even.filter(|e| !e.is_empty());
        if any.is_none() && even.is_none() {
            return None;
        }
        // (Without any others it is far from everything.)
        let affected = any.map_or(BoundingBox::new(0, i32::MIN / 2, 0, 0, i32::MIN / 2, 0), |a| a.inflated(24, 24, 24));
        Some(Beardifier { rigids, junctions, affected, even })
    }

    fn value(&self, x: i32, y: i32, z: i32) -> f32 {
        let mut v = 0f32;
        for r in &self.rigids {
            let b = &r.bb;
            let dx = 0.max((b.min_x - x).max(x - b.max_x));
            let dz = 0.max((b.min_z - z).max(z - b.max_z));
            let ground = b.min_y + r.ground_level_delta;
            let to_ground = y - ground;
            let dy = match r.adapt {
                Adapt::None => 0,
                Adapt::Bury | Adapt::BeardThin => to_ground,
                Adapt::BeardBox => 0.max((ground - y).max(y - b.max_y)),
                Adapt::Encapsulate => 0.max((b.min_y - y).max(y - b.max_y)),
            };
            v += match r.adapt {
                Adapt::None => 0.0,
                Adapt::Bury => bury(dx as f32, dy as f32 / 2.0, dz as f32),
                Adapt::BeardThin | Adapt::BeardBox => beard(dx, dy, dz, to_ground) * 0.8,
                Adapt::Encapsulate => bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8,
            };
        }
        for j in &self.junctions {
            let (dx, dy, dz) = (x - j.source_x, y - j.source_ground_y, z - j.source_z);
            v += beard(dx, dy, dz, dy) * 0.4;
        }
        v
    }
}

impl FieldSampler for Beardifier {
    fn sample_volume(&self, out: &mut [f32], vol: &Volume) {
        out.fill(0.0);
        let a = &self.affected;
        if !a.intersects(&BoundingBox::new(vol.min_x, vol.min_y, vol.min_z, vol.max_x(), vol.max_y(), vol.max_z())) {
            return;
        }
        let x0 = 0.max(a.min_x - vol.min_x).div_euclid(vol.step_x);
        let y0 = 0.max(a.min_y - vol.min_y).div_euclid(vol.step_y);
        let z0 = 0.max(a.min_z - vol.min_z).div_euclid(vol.step_z);
        let x1 = (vol.size_x - 1).min((a.max_x - vol.min_x).div_euclid(vol.step_x));
        let y1 = (vol.size_y - 1).min((a.max_y - vol.min_y).div_euclid(vol.step_y));
        let z1 = (vol.size_z - 1).min((a.max_z - vol.min_z).div_euclid(vol.step_z));
        for x in x0..=x1 {
            let bx = vol.block_x(x);
            for z in z0..=z1 {
                let bz = vol.block_z(z);
                for y in y0..=y1 {
                    out[vol.index(x, y, z)] = self.value(bx, vol.block_y(y), bz);
                }
            }
        }
    }

    fn even_ground(&self) -> Option<&Ground> {
        self.even.as_ref()
    }

    fn max_y(&self) -> i32 {
        self.affected.max_y
    }

    fn is_zero_in(&self, low: [i32; 3], high: [i32; 3]) -> bool {
        let near = |b: BoundingBox| b.intersects(&BoundingBox::new(low[0], low[1], low[2], high[0], high[1], high[2]));
        // (A piece reaches less than `RADIUS` blocks to all sides, from its box or its ground.)
        let reaches = |r: &Rigid| {
            let (b, ground) = (&r.bb, r.bb.min_y + r.ground_level_delta);
            let (from, to) = match r.adapt {
                Adapt::None => return false,
                Adapt::Bury | Adapt::BeardThin => (ground, ground),
                Adapt::BeardBox | Adapt::Encapsulate => (ground.min(b.min_y), ground.max(b.max_y)),
            };
            near(BoundingBox::new(b.min_x, from, b.min_z, b.max_x, to, b.max_z).inflated(RADIUS, RADIUS, RADIUS))
        };
        let joins = |j: &Junction| {
            let (x, y, z) = (j.source_x, j.source_ground_y, j.source_z);
            near(BoundingBox::new(x, y, z, x, y, z).inflated(RADIUS, RADIUS, RADIUS))
        };
        !near(self.affected) || !(self.rigids.iter().any(reaches) || self.junctions.iter().any(joins))
    }

    fn sample_value(&self, x: i32, y: i32, z: i32) -> f32 {
        if self.affected.is_inside(crate::world::worldgen::feature::level::P::new(x, y, z)) { self.value(x, y, z) } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::rand::Random;

    /// Where a box is said to be untouched by all structures, it is, block by block; and not
    /// all others are.
    #[test]
    fn boxes_far_from_structures_are_zero() {
        let mut r = Random::xoroshiro(7);
        let mut far = 0;
        for _ in 0..300 {
            let mut any = |n: i32| r.next_int_bound(n);
            let mut rigids = Vec::new();
            for _ in 0..1 + any(3) {
                let (x, y, z) = (any(40) - 20, any(40), any(40) - 20);
                let bb = BoundingBox::new(x, y, z, x + any(12), y + any(20), z + any(12));
                let adapt = [Adapt::None, Adapt::Bury, Adapt::BeardThin, Adapt::BeardBox, Adapt::Encapsulate][any(5) as usize];
                rigids.push(Rigid { bb, adapt, ground_level_delta: any(8) - 3 });
            }
            let mut affected = rigids[0].bb;
            rigids.iter().for_each(|r| affected.encapsulate(&r.bb));
            let b = Beardifier { rigids, junctions: Vec::new(), affected: affected.inflated(24, 24, 24), even: None };
            for _ in 0..40 {
                let low = [any(96) - 48, any(96) - 28, any(96) - 48];
                let high = [low[0] + 3, low[1] + 7, low[2] + 3];
                if !b.is_zero_in(low, high) {
                    continue;
                }
                far += 1;
                for (x, y, z) in (0..128).map(|i| (low[0] + i % 4, low[1] + i / 16, low[2] + i / 4 % 4)) {
                    assert_eq!(b.sample_value(x, y, z), 0.0, "at {x},{y},{z}");
                }
            }
        }
        assert!(far > 3000, "{far} of 12000 boxes");
    }
}
