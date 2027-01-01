//! The density of a chunk's blocks, worked out one by one only where rock and air meet.
//!
//! The dear noises are sampled at the corners of cells (4 x 8 x 4 blocks in the overworld), and
//! every block is a mix of the eight corners around it. Vanilla does the mixing, and what comes
//! after it (thin caves, structures' ground), for every block; but all the terrain asks of most
//! blocks is whether their density is above zero. So the formula is first run on intervals for
//! whole cells (`bound::in_cells`): between their lowest corner and their highest. A cell that is
//! rock however its blocks are mixed is done, one that is air is worked out only when an aquifer
//! asks how thin that air is, and the others, with a surface in them, are worked out as ever.
//!
//! The ore veins' densities are the other way round: 0 or less nearly everywhere, which says that
//! there is no vein, and only what is above 0 counts.

use super::bound;
use super::interval::Interval;
use super::sampler::{Ctx, Sampler};
use super::volume::Volume;

/// How far from zero the bound has to be. Far more than the rounding of the few operations
/// between the corners and a block.
const MARGIN: f32 = 1e-3;

/// What stands for a density of 0 or less that nobody has asked for yet.
const THIN: f32 = f32::NAN;
/// What stands for a density of the ground that is no number at all, such as the root of -1 (a pack's function may come to
/// that): it is not above 0 either, whatever is added to it.
const NO_GROUND: f32 = f32::NEG_INFINITY;
/// The same of an ore vein: vanilla asks whether it is 0 or less, or less than a chance. It is neither.
const ALL_VEIN: f32 = f32::INFINITY;
/// What stands for any density above 0.
const SOLID: f32 = 1.0;
/// What stands for any density of 0 or less, where only those above 0 count.
const NONE: f32 = -1.0;

/// Densities of all blocks of a volume, as far as they are needed.
pub struct Density<'s> {
    of: &'s Sampler,
    vol: Volume,
    /// None if every value is there.
    cell: Option<[i32; 3]>,
    values: Vec<f32>,
    /// What stands for no number.
    no_number: f32,
}

impl<'s> Density<'s> {
    /// Of a chunk's blocks up to a height of `layers` or a little more. Those above 0 may be any
    /// other number above 0.
    pub fn new(of: &'s Sampler, ctx: &mut Ctx, all: &Volume, layers: i32) -> Self {
        let mut d = Self::with(of, ctx, &Volume { size_y: layers, ..*all }, NO_GROUND);
        if let Some(cell) = d.cell {
            let bounds = Self::bounds(of, ctx, &d.vol, cell);
            d.sample_cells(ctx, cell, &bounds, |i| {
                if i.min > MARGIN {
                    Some(SOLID)
                } else if i.max < -MARGIN {
                    Some(THIN)
                } else {
                    None
                }
            });
        }
        d
    }

    /// Of an ore vein: of the blocks of `vol` (and a few above it), where those of 0 or less may be any
    /// other number of 0 or less. None if there are no others.
    pub fn above_zero(of: &'s Sampler, ctx: &mut Ctx, vol: &Volume) -> Option<Self> {
        let none = |i: &Interval| (i.max < -MARGIN).then_some(NONE);
        let (cell, whole) = Self::cells(of, vol);
        let bounds = cell.map(|cell| Self::bounds(of, ctx, &whole, cell));
        if bounds.as_ref().is_some_and(|b| b.iter().all(|i| none(i).is_some())) {
            return None;
        }
        let mut d = Self::with(of, ctx, vol, ALL_VEIN);
        if let (Some(cell), Some(bounds)) = (cell, bounds) {
            d.sample_cells(ctx, cell, &bounds, none);
        }
        if d.values.iter().all(|&v| v <= 0.0) {
            ctx.release(d.values);
            return None;
        }
        Some(d)
    }

    /// Of the blocks of `vol` (and a few above it), each worked out when it is asked for, if it
    /// can be alone.
    pub fn nothing_yet(of: &'s Sampler, ctx: &mut Ctx, vol: &Volume) -> Self {
        Self::with(of, ctx, vol, f32::NAN)
    }

    /// The size of the cells, if there are any, and the volume with whole ones.
    fn cells(of: &Sampler, vol: &Volume) -> (Option<[i32; 3]>, Volume) {
        let cell = cell_of(of).filter(|c| {
            [(vol.min_x, vol.size_x, vol.step_x), (vol.min_y, c[1], vol.step_y), (vol.min_z, vol.size_z, vol.step_z)]
                .iter()
                .zip(c)
                .all(|(&(min, size, step), &c)| step == 1 && c > 0 && min % c == 0 && size % c == 0)
        });
        let layers = cell.map_or(vol.size_y, |c| (vol.size_y + c[1] - 1) / c[1] * c[1]);
        (cell, Volume { size_y: layers, ..*vol })
    }

    fn with(of: &'s Sampler, ctx: &mut Ctx, vol: &Volume, no_number: f32) -> Self {
        let (cell, vol) = Self::cells(of, vol);
        let mut values = ctx.acquire(vol.size());
        match cell {
            None => {
                of.sample_in_parts(ctx, &mut values, &vol);
                values.iter_mut().for_each(|v| *v = if v.is_nan() { no_number } else { *v });
            }
            Some(_) => values.fill(THIN),
        }
        Self { of, vol, cell, values, no_number }
    }

    pub fn layers(&self) -> i32 {
        self.vol.size_y
    }

    /// Where the values of a column start, from the lowest up.
    pub fn column(&self, x: i32, z: i32) -> usize {
        self.vol.index(x, 0, z)
    }

    /// The place of a block's value, if it has one.
    pub fn index_of_block(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        self.vol.index_of_block(x, y, z)
    }

    /// The values of the blocks from place `from` to place `to`, which are above each other.
    pub fn run(&self, from: usize, to: usize) -> &[f32] {
        &self.values[from..=to]
    }

    /// Above 0 only if the density is; not a number if it is 0 or less and `ask` has to be called
    /// to know more.
    #[inline]
    pub fn at(&self, i: usize) -> f32 {
        self.values[i]
    }

    /// The density of a block for which `at` has none.
    #[cold]
    pub fn ask(&mut self, ctx: &mut Ctx, i: usize) -> f32 {
        if let Some(cell) = self.cell.filter(|_| self.values[i].is_nan()) {
            let (y, i) = (i as i32 % self.vol.size_y, i as i32 / self.vol.size_y);
            let (x, z) = (i / self.vol.size_z, i % self.vol.size_z);
            self.work_out(ctx, cell, [x / cell[0], y / cell[1], z / cell[2]], 1);
        }
        self.values[i]
    }

    /// `n` cells above each other, from the one at `from`.
    fn work_out(&mut self, ctx: &mut Ctx, cell: [i32; 3], from: [i32; 3], n: i32) {
        let v = &self.vol;
        let [x, y, z] = [from[0] * cell[0], from[1] * cell[1], from[2] * cell[2]];
        let part = Volume::blocks(cell[0], cell[1] * n, cell[2], v.block_x(x), v.block_y(y), v.block_z(z));
        let mut b = ctx.acquire(part.size());
        ctx.whole = Some(*v);
        self.of.sample_volume(ctx, &mut b, &part);
        ctx.whole = None;
        let mut columns = b.chunks_exact(part.size_y as usize);
        for px in 0..cell[0] {
            for pz in 0..cell[2] {
                let to = self.vol.index(x + px, y, z + pz);
                self.values[to..to + part.size_y as usize].iter_mut().zip(columns.next().unwrap()).for_each(|(v, new)| *v = if new.is_nan() { self.no_number } else { *new });
            }
        }
        ctx.release(b);
    }

    /// What the values can be in each cell.
    fn bounds(of: &Sampler, ctx: &mut Ctx, vol: &Volume, cell: [i32; 3]) -> Vec<Interval> {
        ctx.whole = Some(*vol);
        let bounds = bound::in_cells(of, ctx, vol, cell);
        ctx.whole = None;
        bounds
    }

    /// Fills the cells with what `kind` makes of their bounds, and works out those of which it
    /// can't tell.
    fn sample_cells(&mut self, ctx: &mut Ctx, cell: [i32; 3], bounds: &[Interval], kind: impl Fn(&Interval) -> Option<f32>) {
        let v = self.vol;
        let (rows, across) = ((v.size_y / cell[1]) as usize, v.size_z / cell[2]);
        for (i, column) in bounds.chunks_exact(rows).enumerate() {
            let (cx, cz) = (i as i32 / across, i as i32 % across);
            let mut y = 0;
            while y < rows {
                let what = kind(&column[y]);
                let n = column[y..].iter().take_while(|b| kind(b).map(f32::to_bits) == what.map(f32::to_bits)).count();
                match what {
                    None => self.work_out(ctx, cell, [cx, y as i32, cz], n as i32),
                    // (That is what all of them are at first.)
                    Some(what) if what.is_nan() => {}
                    Some(what) => {
                        for px in 0..cell[0] {
                            for pz in 0..cell[2] {
                                let to = v.index(cx * cell[0] + px, y as i32 * cell[1], cz * cell[2] + pz);
                                self.values[to..to + n * cell[1] as usize].fill(what);
                            }
                        }
                    }
                }
                y += n;
            }
        }
    }

    pub fn release(self, ctx: &mut Ctx) {
        ctx.release_grids(0);
        ctx.release(self.values);
    }
}

/// The size of the cells a density function mixes its blocks from, if that is all that is dear in
/// it: what is done for single blocks besides must be cheap, and the same however few of them are
/// asked for at once.
fn cell_of(s: &Sampler) -> Option<[i32; 3]> {
    /// False if there is anything else; `cell` is that of the first `Upscale`.
    fn look(s: &Sampler, cell: &mut Option<[i32; 3]>) -> bool {
        use Sampler::*;
        match s {
            Const(_) | Beardifier | Gradient { .. } => true,
            Upscale { cell: c, .. } => {
                cell.get_or_insert(*c);
                true
            }
            Abs(i) | Square(i) | Cube(i) | Sqrt(i) | LeakyRelu(i, _) | Negate(i) | Squeeze(i) | ConstAdd(i, _) | ConstSub(_, i) | ConstMul(i, _) | ConstMin(i, _) | ConstMax(i, _) | Clamp(i, ..) => look(i, cell),
            RangeChoiceConst { input, .. } => look(input, cell),
            Cache(_, input) => look(input, cell),
            // (One column of it, which must not be mixed from anything.)
            SliceXz(input, ..) => {
                let mut own = None;
                look(input, &mut own) && own.is_none()
            }
            Add(l, r) | Sub(l, r) | Mul(l, r) | Min(l, r, _) | Max(l, r, _) | LerpConstFirst(l, _, r) | LerpConstSecond(l, r, _) => look(l, cell) && look(r, cell),
            Lerp(a, l, r) | RangeChoice { input: a, inside: l, outside: r, .. } | Select1 { input: a, below: l, above: r, .. } => look(a, cell) && look(l, cell) && look(r, cell),
            _ => false,
        }
    }
    let mut cell = None;
    look(s, &mut cell).then_some(cell).flatten()
}

#[cfg(test)]
pub fn has_cells(s: &Sampler) -> bool {
    cell_of(s).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::{self, Source};
    use crate::world::worldgen::router;
    use crate::world::worldgen::terrain::Generator;

    /// Cell by cell, the density is above zero where it is block by block, and the same number
    /// where it is not and is asked for. Most of the overworld's rock is never worked out.
    #[test]
    fn cells_are_the_same_as_blocks() {
        for (dim, src) in [
            ("overworld", Source::MultiNoise(biome::preset("overworld").unwrap())),
            ("amplified", Source::MultiNoise(biome::preset("overworld").unwrap())),
            ("nether", Source::MultiNoise(biome::preset("nether").unwrap())),
            ("end", Source::the_end()),
        ] {
            let g = Generator::new(dim, src, 12345, -64, 384).unwrap();
            let s = &g.settings;
            let density = &g.rs.router[router::FINAL_DENSITY];
            assert!(cell_of(density).is_some(), "{dim} has no cells");
            let (mut solid, mut skipped) = (0, 0);
            for (cx, cz) in [(6, -2), (0, 0), (-140, 30), (37, 112), (-5, 1774), (1000, -2000)] {
                let vol = Volume::blocks(16, s.height, 16, cx << 4, s.min_y, cz << 4);
                let mut full = vec![0f32; vol.size()];
                density.sample_volume(&mut Ctx::cached(), &mut full, &vol);
                let mut ctx = Ctx::cached();
                let mut d = Density::new(density, &mut ctx, &vol, s.height - 3);
                assert_eq!(d.layers(), s.height);
                for (i, &v) in full.iter().enumerate() {
                    let at = d.at(i);
                    assert_eq!(at > 0.0, v > 0.0, "{dim} chunk {cx},{cz}, value {i}: {at} for {v}");
                    solid += (v > 0.0) as usize;
                    if v > 0.0 {
                        skipped += (at == SOLID) as usize;
                    } else {
                        assert_eq!(d.ask(&mut ctx, i).to_bits(), v.to_bits(), "{dim} chunk {cx},{cz}, value {i}");
                    }
                }
                d.release(&mut ctx);
                assert!(ctx.grids.is_empty());
            }
            eprintln!("{dim}: {skipped} of {solid} solid blocks not worked out");
            if dim == "overworld" {
                assert!(skipped * 2 > solid, "{skipped} of {solid}");
            }
        }
    }
}
