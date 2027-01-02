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

/// `beard` where the ground is what the height is measured from, for all places around it, a
/// column of `SIZE` blocks after the other: nearly all of a village.
fn thin() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| {
        let places = (0..SIZE * SIZE * SIZE).map(|i| [i / SIZE / SIZE - RADIUS, i / SIZE % SIZE - RADIUS, i % SIZE - RADIUS]);
        places.map(|[dx, dz, dy]| beard(dx, dy, dz, dy)).collect()
    })
}

/// What a piece adds to a column of blocks that is so far from it along X and along Z, by how many
/// blocks are above or below it: nothing at the last place, `RADIUS` away.
type Away = [[[f32; RADIUS as usize + 1]; RADIUS as usize]; RADIUS as usize];

/// `Away` of `Adapt::Encapsulate` and of `Adapt::Bury`.
fn buried() -> &'static [Away; 2] {
    static T: OnceLock<Box<[Away; 2]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut all = Box::new([[[[0.0; RADIUS as usize + 1]; RADIUS as usize]; RADIUS as usize]; 2]);
        for (dx, dz, dy) in (0..RADIUS).flat_map(|x| (0..RADIUS).flat_map(move |z| (0..=RADIUS).map(move |y| (x, z, y)))) {
            let at = [dx, dz, dy].map(|n| n as usize);
            all[0][at[0]][at[1]][at[2]] = bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8;
            all[1][at[0]][at[1]][at[2]] = bury(dx as f32, dy as f32 / 2.0, dz as f32);
        }
        all
    })
}

struct Rigid {
    bb: BoundingBox,
    adapt: Adapt,
    ground_level_delta: i32,
}

impl Rigid {
    fn ground(&self) -> i32 {
        self.bb.min_y + self.ground_level_delta
    }

    /// How far a column is from the piece, along X and along Z.
    fn away(&self, x: i32, z: i32) -> [i32; 2] {
        let b = &self.bb;
        [0.max((b.min_x - x).max(x - b.max_x)), 0.max((b.min_z - z).max(z - b.max_z))]
    }

    /// What it adds to a block of a column that is so far `away`.
    fn value(&self, [dx, dz]: [i32; 2], y: i32) -> f32 {
        let (b, ground) = (&self.bb, self.ground());
        let to_ground = y - ground;
        match self.adapt {
            Adapt::None => 0.0,
            Adapt::Bury => bury(dx as f32, to_ground as f32 / 2.0, dz as f32),
            Adapt::BeardThin => beard(dx, to_ground, dz, to_ground) * 0.8,
            Adapt::BeardBox => beard(dx, 0.max((ground - y).max(y - b.max_y)), dz, to_ground) * 0.8,
            Adapt::Encapsulate => {
                let dy = 0.max((b.min_y - y).max(y - b.max_y));
                bury(dx as f32 / 2.0, dy as f32 / 2.0, dz as f32 / 2.0) * 0.8
            }
        }
    }

    /// The lowest and the highest block to which it can add anything in a column less than
    /// `RADIUS` away.
    fn reach(&self) -> (i32, i32) {
        let (b, ground) = (&self.bb, self.ground());
        let (low, high) = match self.adapt {
            // (Nothing.)
            Adapt::None => return (0, -1),
            Adapt::Bury | Adapt::BeardThin => (ground, ground),
            Adapt::BeardBox => (ground, b.max_y),
            Adapt::Encapsulate => (b.min_y, b.max_y),
        };
        (low - RADIUS, high + RADIUS)
    }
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
            v += r.value(r.away(x, z), y);
        }
        for j in &self.junctions {
            let (dx, dy, dz) = (x - j.source_x, y - j.source_ground_y, z - j.source_z);
            v += beard(dx, dy, dz, dy) * 0.4;
        }
        v
    }

    /// Adds `strength` times what a level of ground does to the blocks of one column near it.
    /// `at` is the place of the column from the ground, `bottom` that of its lowest block.
    #[inline]
    fn add_thin(out: &mut [f32], at: [i32; 2], bottom: i32, strength: f32) {
        let column = &thin()[((at[0] + RADIUS) * SIZE + at[1] + RADIUS) as usize * SIZE as usize..][..SIZE as usize];
        // The first of `column` that is in `out`, and where it is there.
        let (from, to) = ((bottom + RADIUS).max(0) as usize, (-RADIUS - bottom).max(0) as usize);
        if from < column.len() && to < out.len() {
            for (o, v) in out[to..].iter_mut().zip(&column[from..]) {
                *o += v * strength;
            }
        }
    }
}

/// Adds to the blocks of a column, the lowest of which is at `bottom`, what a piece between `low` and
/// `high` does: the same to all beside it, and to those above and below it by how far they are (`Away`).
fn add_buried(out: &mut [f32], bottom: i32, (low, high): (i32, i32), by: &[f32; RADIUS as usize + 1]) {
    let at = |y: i32| (y - bottom).clamp(0, out.len() as i32) as usize;
    let (from, to) = (at(low), at(high + 1));
    let (below, rest) = out.split_at_mut(from);
    let (beside, above) = rest.split_at_mut(to - from);
    // (The last of them is `low - bottom - below.len() + 1` blocks below it.)
    for (o, v) in below.iter_mut().rev().zip(&by[(low - bottom - from as i32 + 1).clamp(0, RADIUS) as usize..]) {
        *o += v;
    }
    for o in beside {
        *o += by[0];
    }
    for (o, v) in above.iter_mut().zip(&by[(bottom + to as i32 - high).clamp(0, RADIUS) as usize..]) {
        *o += v;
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
        if vol.step_y != 1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    for y in y0..=y1 {
                        out[vol.index(x, y, z)] = self.value(vol.block_x(x), vol.block_y(y), vol.block_z(z));
                    }
                }
            }
            return;
        }
        // Piece by piece, each only where it reaches: a sum of floats hangs on its order, which
        // for every block is that of `value`, and what is left out is 0.
        let (bottom, top) = (vol.block_y(y0), vol.block_y(y1));
        let near = |at: i32| (-RADIUS..RADIUS).contains(&at);
        for r in &self.rigids {
            let (low, high) = r.reach();
            let (low, high) = (low.max(bottom), high.min(top));
            if low > high {
                continue;
            }
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let away = r.away(vol.block_x(x), vol.block_z(z));
                    if !near(away[0]) || !near(away[1]) {
                        continue;
                    }
                    let from = vol.index(x, low - vol.min_y, z);
                    let out = &mut out[from..=from + (high - low) as usize];
                    let by = |which: usize| &buried()[which][away[0] as usize][away[1] as usize];
                    match r.adapt {
                        Adapt::BeardThin => Self::add_thin(out, away, low - r.ground(), 0.8),
                        Adapt::Encapsulate => add_buried(out, low, (r.bb.min_y, r.bb.max_y), by(0)),
                        Adapt::Bury => add_buried(out, low, (r.ground(), r.ground()), by(1)),
                        _ => out.iter_mut().zip(low..).for_each(|(o, y)| *o += r.value(away, y)),
                    }
                }
            }
        }
        for j in &self.junctions {
            if top - j.source_ground_y < -RADIUS || bottom - j.source_ground_y >= RADIUS {
                continue;
            }
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let at = [vol.block_x(x) - j.source_x, vol.block_z(z) - j.source_z];
                    if near(at[0]) && near(at[1]) {
                        let from = vol.index(x, y0, z);
                        Self::add_thin(&mut out[from..=from + (y1 - y0) as usize], at, bottom - j.source_ground_y, 0.4);
                    }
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

    fn reach(&self) -> Option<(i32, i32)> {
        let rigids = self.rigids.iter().map(Rigid::reach).filter(|(low, high)| low <= high);
        let junctions = self.junctions.iter().map(|j| (j.source_ground_y - RADIUS, j.source_ground_y + RADIUS));
        rigids.chain(junctions).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    fn sample_value(&self, x: i32, y: i32, z: i32) -> f32 {
        if self.affected.is_inside(crate::world::worldgen::feature::level::P::new(x, y, z)) { self.value(x, y, z) } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::rand::Random;

    /// A volume's values, worked out piece by piece, are those of its single blocks.
    #[test]
    fn a_volume_is_its_blocks() {
        let mut r = Random::xoroshiro(7);
        let mut touched = 0;
        for round in 0..400 {
            let mut any = |n: i32| r.next_int_bound(n);
            let mut rigids = Vec::new();
            for _ in 0..1 + any(4) {
                let (x, y, z) = (any(40) - 20, any(40), any(40) - 20);
                let bb = BoundingBox::new(x, y, z, x + any(12), y + any(20), z + any(12));
                let adapt = [Adapt::None, Adapt::Bury, Adapt::BeardThin, Adapt::BeardBox, Adapt::Encapsulate][any(5) as usize];
                rigids.push(Rigid { bb, adapt, ground_level_delta: any(8) - 3 });
            }
            let mut affected = rigids[0].bb;
            rigids.iter().for_each(|r| affected.encapsulate(&r.bb));
            let mut junctions = Vec::new();
            for _ in 0..any(4) {
                let [x, y, z] = [any(40) - 20, any(60) - 10, any(40) - 20];
                junctions.push(Junction { source_x: x, source_ground_y: y, source_z: z, delta_y: 0, dest: Projection::Rigid });
                affected.encapsulate(&BoundingBox::new(x, y, z, x, y, z));
            }
            let b = Beardifier { rigids, junctions, affected: affected.inflated(24, 24, 24), even: None };
            let step = if round % 8 == 0 { 4 } else { 1 };
            let vol = Volume::stepped(1 + any(16), 1 + any(90), 1 + any(16), any(60) - 30, any(80) - 40, any(60) - 30, step, step, step);
            let mut out = vec![9f32; vol.size()];
            b.sample_volume(&mut out, &vol);
            let reach = b.reach().unwrap_or((0, -1));
            for x in 0..vol.size_x {
                for z in 0..vol.size_z {
                    for y in 0..vol.size_y {
                        let (v, [x, y, z]) = (out[vol.index(x, y, z)], [vol.block_x(x), vol.block_y(y), vol.block_z(z)]);
                        assert_eq!(v.to_bits(), b.sample_value(x, y, z).to_bits(), "round {round} at {x},{y},{z}");
                        touched += (v != 0.0) as usize;
                        assert!(v == 0.0 || (reach.0..=reach.1).contains(&y), "round {round} at {x},{y},{z}: it reaches from {} to {}", reach.0, reach.1);
                    }
                }
            }
        }
        assert!(touched > 100_000, "{touched} blocks touched");
    }
}
