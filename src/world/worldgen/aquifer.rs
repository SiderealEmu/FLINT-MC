//! Aquifers (`Aquifer.NoiseBasedAquifer`): underground water and lava pockets with barriers
//! between them, and the global sea/lava levels.

use super::rand::Positional;
use super::router::RandomState;
use super::sampler::{Ctx, Sampler};
use super::volume::Volume;
use super::waters::{Cell, Waters};
use crate::data::generated as ids;
use std::sync::Arc;

/// `NoiseColumn.SOLID`: the noise says stone (the material rules pick the block later).
pub const SOLID: u16 = u16::MAX;
pub const AIR: u16 = ids::AIR;
/// What a block is depends on how thin its air is.
pub const ASK: u16 = u16::MAX - 1;
/// `DimensionType.WAY_BELOW_MIN_Y`.
pub const WAY_BELOW_MIN_Y: i32 = -2032 << 4;

/// `Aquifer.FluidStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    pub level: i32,
    pub block: u16,
}

impl Fluid {
    #[inline]
    pub fn at(self, y: i32) -> u16 {
        if y < self.level { self.block } else { AIR }
    }
}

/// `NoiseBasedChunkGenerator.createFluidPicker`.
#[derive(Clone, Copy, Debug)]
pub struct FluidPicker {
    pub sea_level: i32,
    pub default_fluid: u16,
}

impl FluidPicker {
    /// Below it the land is full of lava.
    #[inline]
    fn lava_level(&self) -> i32 {
        (-54).min(self.sea_level)
    }

    /// What is at a height, and the last height from there to `last` where that is the same.
    #[inline]
    fn alike(&self, y: i32, last: i32) -> (u16, i32) {
        let f = self.at(0, y, 0);
        (f.at(y), same_side(f.level, y, same_side(self.lava_level(), y, last)))
    }

    #[inline]
    pub fn at(&self, _x: i32, y: i32, _z: i32) -> Fluid {
        if y < self.lava_level() { Fluid { level: -54, block: ids::LAVA } } else { Fluid { level: self.sea_level, block: self.default_fluid } }
    }
}

const SURFACE_OFFSETS: [[i32; 2]; 13] = [[0, 0], [-2, -1], [-1, -1], [0, -1], [1, -1], [-3, 0], [-2, 0], [-1, 0], [1, 0], [-2, 1], [-1, 1], [0, 1], [1, 1]];

fn similarity(d1: i32, d2: i32) -> f64 {
    1.0 - (d2 - d1) as f64 / 25.0
}

const FLOWING_UPDATE_SIMILARITY: f64 = 1.0 - (144 - 100) as f64 / 25.0;

fn mth_map(v: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    let t = (v - a) / (b - a);
    c + t * (d - c)
}

/// What is known of twelve centres that are next to each other.
#[derive(Clone, Copy)]
enum Around {
    /// That many blocks between them were asked for.
    Asked(u8),
    /// One and the same fluid level: no barriers between them, nothing that flows.
    Same(Fluid),
    Mixed,
}

/// So many blocks between twelve centres are worked out one by one before all twelve are looked at.
/// (With fewer blocks some of the twelve would never have been needed.)
const ENOUGH: u8 = 12;

/// Blocks above each other that have the same twelve centres round them: the height of a cell of the grid.
const ROWS: usize = 12;

/// The twelve centres round the blocks of a cell of the grid, from the lowest corner of the cell.
struct Twelve {
    x: [i16; 12],
    y: [i16; 12],
    z: [i16; 12],
    centre: [usize; 12],
}

/// The blocks of one column in one cell of the grid.
struct Column {
    /// The lowest corner of their twelve centres, and the column.
    of: (usize, i32, i32),
    /// The lowest of the blocks.
    low: i32,
    /// For each of them, from the lowest up, the four nearest centres, the nearest first: how far
    /// it is, squared, times 16, and in the last four bits 11 less its number. So the later of two at the same
    /// distance comes first, as in vanilla. (All of it is below 1,500 times 16. There are 16 to fill
    /// whole registers.)
    near: [[i16; 16]; 4],
    centre: [usize; 12],
}

impl Column {
    /// Finds the nearest centres of all the blocks, which are `x` and `z` from the corner of the cell.
    ///
    /// Nothing here is a jump: which centre is nearer than those before is anybody's guess. And the blocks
    /// go side by side, so that it takes hardly more than for one of them.
    fn look(&mut self, of: &Twelve, x: i16, z: i16) {
        let [mut a, mut b, mut c, mut d] = [[i16::MAX; 16]; 4];
        for i in 0..12 {
            let (dx, dz) = (of.x[i] - x, of.z[i] - z);
            let flat = (dx * dx + dz * dz) << 4 | (11 - i as i16);
            let mut k = [0i16; 16];
            for (row, k) in k.iter_mut().enumerate() {
                let dy = of.y[i] - row as i16;
                *k = flat + ((dy * dy) << 4);
            }
            for row in 0..16 {
                let (k0, a0) = (k[row], a[row]);
                a[row] = a0.min(k0);
                let (k0, b0) = (a0.max(k0), b[row]);
                b[row] = b0.min(k0);
                let (k0, c0) = (b0.max(k0), c[row]);
                c[row] = c0.min(k0);
                d[row] = d[row].min(c0.max(k0));
            }
        }
        self.near = [a, b, c, d];
        self.centre = of.centre;
    }

    /// One of the four nearest to a block: the distance squared, and which centre it is.
    #[inline(always)]
    fn nearest(&self, n: usize, y: i32) -> (i32, usize) {
        let k = self.near[n][(y - self.low) as usize & 15];
        ((k >> 4) as i32, self.centre[11 - (k & 15) as usize])
    }
}

/// How much further the second nearest centre has to be for a block to belong to the nearest alone, and how much
/// further for nothing to flow there (`similarity` 0 and `FLOWING_UPDATE_SIMILARITY`; both are distances squared).
const ALONE: i32 = 25;
const STILL: i32 = 45;

/// The last of the heights from `y` to `last` that are on the same side of a level.
#[inline(always)]
fn same_side(level: i32, y: i32, last: i32) -> i32 {
    if y < level { last.min(level - 1) } else { last.max(level) }
}

pub struct NoiseAquifer {
    barrier: Arc<Sampler>,
    floodedness: Arc<Sampler>,
    spread: Arc<Sampler>,
    lava: Arc<Sampler>,
    exclusion: Arc<Sampler>,
    surface: Arc<Sampler>,
    random: Positional,
    cache: Vec<Option<Fluid>>,
    locations: Vec<i64>,
    /// By the lowest corner of the twelve centres round a block: whether these are all alike.
    around: Vec<Around>,
    picker: FluidPicker,
    skip_above: i32,
    /// The highest preliminary surface level around the chunk: no local fluid level is above it.
    max_surface: i32,
    min_gx: i32,
    min_gy: i32,
    min_gz: i32,
    size_gx: i32,
    size_gz: i32,
    /// What is known of the chunks from (min_gx - 3, min_gz - 1) on, and what other chunks know of
    /// them (None: this land is not like any other).
    cells: Vec<Option<Arc<Cell>>>,
    waters: Option<Arc<Waters>>,
    /// Surfaces are not the same whether they are asked for one by one or together (`Warp`): then it
    /// is done as vanilla does it.
    at_once: bool,
    /// The lowest centres of a cell, and how many there are above each other.
    cell_gy: i32,
    cell_centres: usize,
    column: Column,
    /// What `column` is made of, for the cells of the grid that were asked for, and by the lowest corner of the
    /// twelve which one it is (`u16::MAX`: nobody asked yet).
    twelve: Vec<Twelve>,
    twelve_at: Vec<u16>,
    pub schedule_fluid_update: bool,
}

#[inline]
fn grid_y(b: i32) -> i32 {
    b.div_euclid(12)
}


#[inline]
fn pos_x(l: i64) -> i32 {
    (l >> 38) as i32
}
#[inline]
fn pos_y(l: i64) -> i32 {
    ((l << 52) >> 52) as i32
}
#[inline]
fn pos_z(l: i64) -> i32 {
    ((l << 26) >> 38) as i32
}

pub enum Aquifer {
    Disabled(FluidPicker),
    Noise(Box<NoiseAquifer>),
}

impl Aquifer {
    /// `Aquifer.Config.create`, through the chunk's caching context.
    pub fn new(rs: &RandomState, ctx: &mut Ctx, vol: &Volume, picker: FluidPicker) -> Self {
        let Some(a) = &rs.aquifers else { return Aquifer::Disabled(picker) };
        // Config field order: barrier, floodedness, spread, lava, exclusion, surface_level.
        let [barrier, exclusion, floodedness, spread, lava, surface] = a.clone();
        let min_gx = ((vol.min_x - 5) >> 4) + 0;
        let max_gx = ((vol.max_x() - 5) >> 4) + 1;
        let size_gx = max_gx - min_gx + 1;
        let min_gy = grid_y(vol.min_y + 1) - 1;
        let max_gy = grid_y(vol.max_y() + 1) + 1;
        let size_gy = max_gy - min_gy + 1;
        let min_gz = ((vol.min_z - 5) >> 4) + 0;
        let max_gz = ((vol.max_z() - 5) >> 4) + 1;
        let size_gz = max_gz - min_gz + 1;
        let total = (size_gx * size_gy * size_gz) as usize;
        let mut aq = NoiseAquifer {
            barrier,
            floodedness,
            spread,
            lava,
            exclusion,
            surface,
            random: rs.factory("minecraft:aquifer"),
            cache: vec![None; total],
            locations: vec![i64::MAX; total],
            around: vec![Around::Asked(0); total],
            picker,
            skip_above: 0,
            max_surface: 0,
            min_gx,
            min_gy,
            min_gz,
            size_gx,
            size_gz,
            cells: vec![None; ((size_gx + 4) * (size_gz + 2)) as usize],
            waters: rs.waters.clone().filter(|_| ctx.blender.is_none() && ctx.land.is_none()),
            at_once: rs.waters.is_none(),
            cell_gy: grid_y(rs.heights.0 + 1) - 1,
            cell_centres: (grid_y(rs.heights.0 + rs.heights.1) - grid_y(rs.heights.0 + 1) + 3).max(0) as usize,
            column: Column { of: (usize::MAX, 0, 0), low: 0, near: [[0; 16]; 4], centre: [0; 12] },
            twelve: Vec::new(),
            twelve_at: vec![u16::MAX; total],
            schedule_fluid_update: false,
        };
        aq.max_surface = aq.max_surface_level(ctx);
        let max_surface = aq.max_surface + 8;
        let skip_gy = grid_y(max_surface + 12) + 1;
        aq.skip_above = skip_gy * 12 + 11 - 1;
        Aquifer::Noise(Box::new(aq))
    }

    /// What a block is.
    #[inline]
    pub fn compute(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, density: f64) -> u16 {
        self.block::<false>(ctx, x, y, z, density)
    }

    /// The same where a density that is not a number stands for one of 0 or less that is not worked out yet: `ASK` if it has
    /// to be. (A pack's function can also come to no number at all, the root of -1 for one.)
    #[inline]
    pub fn compute_or_ask(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, density: f64) -> u16 {
        self.block::<true>(ctx, x, y, z, density)
    }

    #[inline]
    fn block<const ASKS: bool>(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, density: f64) -> u16 {
        match self {
            Aquifer::Disabled(p) => {
                if density > 0.0 {
                    SOLID
                } else {
                    p.at(x, y, z).at(y)
                }
            }
            Aquifer::Noise(a) => a.block::<ASKS>(ctx, x, y, z, density),
        }
    }

    /// What a block is if its density is 0 or less, and the last height from there up or down to `last` where
    /// that is the same: wherever the density is 0 or less, however much less, and without anything that flows.
    /// None: it has to be looked at by itself (`compute`).
    #[inline]
    pub fn alike(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, last: i32) -> Option<(u16, i32)> {
        match self {
            Aquifer::Disabled(p) => Some(p.alike(y, last)),
            Aquifer::Noise(a) => a.alike(ctx, x, y, z, last),
        }
    }

    /// The height from which every block with a density of 0 or less is air (`compute`
    /// returns AIR without looking).
    ///
    /// Every fluid level is the sea level or at most the lowest preliminary surface around
    /// its aquifer centre, so none is above `top` = the higher of the sea level and the
    /// highest preliminary surface. From `top` up there is no fluid, and from 5 blocks
    /// above it the pressure between two aquifers is negative whatever the barrier noise
    /// says (`pressure`: gradient = (top - y - 0.5) / 2.5 < -2), so nothing turns solid.
    pub fn air_from(&self) -> i32 {
        match self {
            Aquifer::Disabled(p) => p.sea_level,
            Aquifer::Noise(a) => a.picker.sea_level.max(a.max_surface) + 5,
        }
    }

    #[inline]
    pub fn should_schedule_fluid_update(&self) -> bool {
        match self {
            Aquifer::Disabled(_) => false,
            Aquifer::Noise(a) => a.schedule_fluid_update,
        }
    }
}

impl NoiseAquifer {
    /// The chunk (gx, gz), which is one of those `cells` is for.
    fn cell(&mut self, gx: i32, gz: i32) -> &Arc<Cell> {
        let i = (gx - self.min_gx + 3) * (self.size_gz + 2) + gz - self.min_gz + 1;
        let centres = self.cell_centres;
        self.cells[i as usize].get_or_insert_with(|| match &self.waters {
            Some(w) => w.cell([gx, gz], centres),
            None => Arc::new(Cell::new([gx, gz], centres)),
        })
    }

    fn surface_level(&mut self, ctx: &mut Ctx, bx: i32, bz: i32) -> i32 {
        let at = ((bx >> 2 & 3) * 4 + (bz >> 2 & 3)) as usize;
        if let Some(v) = self.cell(bx >> 4, bz >> 4).surface(at) {
            return v;
        }
        let v = (self.surface.sample_value(ctx, bx >> 2 << 2, 0, bz >> 2 << 2) as f64).floor() as i32;
        self.cell(bx >> 4, bz >> 4).keep_surface(at, v);
        v
    }

    /// The highest surface wherever a centre can be.
    fn max_surface_level(&mut self, ctx: &mut Ctx) -> i32 {
        let mut max = i32::MIN;
        // (In the last chunks no centre is further than 9 blocks in.)
        let (nx, nz) = (self.size_gx * 4 - 1, self.size_gz * 4 - 1);
        if self.at_once {
            let vol = Volume::stepped(nx, 1, nz, self.min_gx << 4, 0, self.min_gz << 4, 4, 1, 4);
            let mut levels = ctx.acquire(vol.size());
            self.surface.sample_volume(ctx, &mut levels, &vol);
            for (i, level) in levels.iter().enumerate() {
                let (x, z) = (i as i32 / nz, i as i32 % nz);
                self.cell(self.min_gx + x / 4, self.min_gz + z / 4).keep_surface((x % 4 * 4 + z % 4) as usize, (*level as f64).floor() as i32);
            }
            ctx.release(levels);
        }
        for x in (0..nx).step_by(4) {
            for z in (0..nz).step_by(4) {
                let (gx, gz) = (self.min_gx + x / 4, self.min_gz + z / 4);
                let cell = self.cell(gx, gz).clone();
                let wanted = || (0..16).filter(|i| x + i / 4 < nx && z + i % 4 < nz).map(|i| cell.surface(i as usize));
                if wanted().any(|s| s.is_none()) {
                    let mut levels = [0f32; 16];
                    self.surface.sample_volume(ctx, &mut levels, &Volume::stepped(4, 1, 4, gx << 4, 0, gz << 4, 4, 1, 4));
                    for (i, level) in levels.into_iter().enumerate() {
                        cell.keep_surface(i, (level as f64).floor() as i32);
                    }
                }
                max = wanted().flatten().fold(max, i32::max);
            }
        }
        max
    }

    #[inline]
    fn index(&self, gx: i32, gy: i32, gz: i32) -> usize {
        (((gy - self.min_gy) * self.size_gz + (gz - self.min_gz)) * self.size_gx + (gx - self.min_gx)) as usize
    }

    fn block<const ASKS: bool>(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, density: f64) -> u16 {
        if density > 0.0 {
            self.schedule_fluid_update = false;
            return SOLID;
        }
        let global = self.picker.at(x, y, z);
        if y > self.skip_above {
            self.schedule_fluid_update = false;
            return global.at(y);
        }
        if global.at(y) == ids::LAVA {
            self.schedule_fluid_update = false;
            return ids::LAVA;
        }
        let (xa, ya, za) = ((x - 5) >> 4, grid_y(y + 1), (z - 5) >> 4);
        let here = self.index(xa, ya, za);
        match self.what_is_around(ctx, here, [xa, ya, za]) {
            Around::Same(f) => {
                let fluid = f.at(y);
                // (Water right above the lava at the bottom flows, if a second centre is near.)
                if fluid != ids::WATER || self.picker.at(x, y - 1, z).at(y - 1) != ids::LAVA {
                    self.schedule_fluid_update = false;
                    return fluid;
                }
            }
            Around::Asked(_) | Around::Mixed => {}
        }
        self.stand_in(here, x, z, [xa, ya, za]);
        let [(d1, c1), (d2, c2)] = [self.column.nearest(0, y), self.column.nearest(1, y)];
        let [(d3, c3), (d4, c4)] = [self.column.nearest(2, y), self.column.nearest(3, y)];
        let s1 = self.status(ctx, c1);
        let sim12 = similarity(d1, d2);
        let fluid = s1.at(y);
        if sim12 <= 0.0 {
            if sim12 >= FLOWING_UPDATE_SIMILARITY {
                let s2 = self.status(ctx, c2);
                self.schedule_fluid_update = s1 != s2;
            } else {
                self.schedule_fluid_update = false;
            }
            return fluid;
        }
        if fluid == ids::WATER && self.picker.at(x, y - 1, z).at(y - 1) == ids::LAVA {
            self.schedule_fluid_update = true;
            return fluid;
        }
        let s2 = self.status(ctx, c2);
        // (Between centres that are alike there is no barrier, whatever the density.)
        if ASKS && density.is_nan() && !(s1 == s2 && s1 == self.status(ctx, c3)) {
            return ASK;
        }
        let mut barrier = f64::NAN;
        let b12 = sim12 * self.pressure(ctx, x, y, z, &mut barrier, s1, s2);
        if density + b12 > 0.0 {
            self.schedule_fluid_update = false;
            return SOLID;
        }
        let s3 = self.status(ctx, c3);
        let sim13 = similarity(d1, d3);
        if sim13 > 0.0 {
            let b13 = sim12 * sim13 * self.pressure(ctx, x, y, z, &mut barrier, s1, s3);
            if density + b13 > 0.0 {
                self.schedule_fluid_update = false;
                return SOLID;
            }
        }
        let sim23 = similarity(d2, d3);
        if sim23 > 0.0 {
            let b23 = sim12 * sim23 * self.pressure(ctx, x, y, z, &mut barrier, s2, s3);
            if density + b23 > 0.0 {
                self.schedule_fluid_update = false;
                return SOLID;
            }
        }
        let flow12 = s1 != s2;
        let flow23 = sim23 >= FLOWING_UPDATE_SIMILARITY && s2 != s3;
        let flow13 = sim13 >= FLOWING_UPDATE_SIMILARITY && s1 != s3;
        self.schedule_fluid_update = if !flow12 && !flow23 && !flow13 {
            sim13 >= FLOWING_UPDATE_SIMILARITY && similarity(d1, d4) >= FLOWING_UPDATE_SIMILARITY && s1 != self.status(ctx, c4)
        } else {
            true
        };
        fluid
    }

    /// `Aquifer::alike`. It goes by what `block` does, without its density.
    fn alike(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, last: i32) -> Option<(u16, i32)> {
        let global = self.picker.alike(y, last);
        let mut last = same_side(self.skip_above + 1, y, global.1);
        if y > self.skip_above {
            return Some((global.0, last));
        }
        if global.0 == ids::LAVA {
            return Some(global);
        }
        // From here to `last` there is no lava in the land's own depths, but right below there can be.
        let over_lava = |p: &FluidPicker, y: i32| p.at(x, y - 1, z).at(y - 1) == ids::LAVA;
        let (xa, ya, za) = ((x - 5) >> 4, grid_y(y + 1), (z - 5) >> 4);
        let low = ya * ROWS as i32 - 1;
        last = last.clamp(low, low + ROWS as i32 - 1);
        let here = self.index(xa, ya, za);
        if let Around::Same(f) = self.what_is_around(ctx, here, [xa, ya, za]) {
            let fluid = f.at(y);
            last = same_side(f.level, y, last);
            if fluid != ids::WATER || !over_lava(&self.picker, y) {
                if last < y && fluid == ids::WATER && over_lava(&self.picker, last) {
                    last += 1;
                }
                return Some((fluid, last));
            }
            last = y;
        }
        self.stand_in(here, x, z, [xa, ya, za]);
        let fluid = self.settled(ctx, x, y, z)?;
        let step = if last < y { -1 } else { 1 };
        let mut to = y;
        while to != last && self.settled(ctx, x, to + step, z) == Some(fluid) {
            to += step;
        }
        Some((fluid, to))
    }

    /// What a block of `column` is if its density is 0 or less. None: that depends on how much less, or something flows there.
    #[inline(always)]
    fn settled(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32) -> Option<u16> {
        let [(d1, c1), (d2, c2)] = [self.column.nearest(0, y), self.column.nearest(1, y)];
        let s1 = self.status(ctx, c1);
        let fluid = s1.at(y);
        if d2 - d1 >= STILL {
            return Some(fluid);
        }
        if s1 != self.status(ctx, c2) {
            return None;
        }
        if d2 - d1 >= ALONE {
            return Some(fluid);
        }
        if fluid == ids::WATER && self.picker.at(x, y - 1, z).at(y - 1) == ids::LAVA {
            return None;
        }
        // No barriers between centres that are alike, and nothing flows unless the fourth is another and near.
        let [(d3, c3), (d4, c4)] = [self.column.nearest(2, y), self.column.nearest(3, y)];
        let alike = s1 == self.status(ctx, c3) && (d3 - d1 >= STILL || d4 - d1 >= STILL || s1 == self.status(ctx, c4));
        alike.then_some(fluid)
    }

    /// What is known of the twelve centres from grid cell (xa, ya - 1, za) on. Who asks often enough has them looked at.
    #[inline]
    fn what_is_around(&mut self, ctx: &mut Ctx, here: usize, [xa, ya, za]: [i32; 3]) -> Around {
        match self.around[here] {
            Around::Asked(ENOUGH) => self.around[here] = self.look_around(ctx, xa, ya, za),
            Around::Asked(n) => self.around[here] = Around::Asked(n + 1),
            _ => {}
        }
        self.around[here]
    }

    /// Makes `column` that of (x, z), with the twelve centres from grid cell (xa, ya - 1, za) on.
    #[inline]
    fn stand_in(&mut self, here: usize, x: i32, z: i32, [xa, ya, za]: [i32; 3]) {
        if self.column.of == (here, x, z) {
            return;
        }
        if self.twelve_at[here] == u16::MAX {
            self.find_twelve(here, [xa, ya, za]);
        }
        (self.column.of, self.column.low) = ((here, x, z), ya * ROWS as i32 - 1);
        self.column.look(&self.twelve[self.twelve_at[here] as usize], (x - (xa << 4)) as i16, (z - (za << 4)) as i16);
    }

    #[cold]
    fn find_twelve(&mut self, here: usize, [xa, ya, za]: [i32; 3]) {
        let mut of = Twelve { x: [0; 12], y: [0; 12], z: [0; 12], centre: [0; 12] };
        for i in 0..12 {
            let (gx, gy, gz) = (xa + i / 6, ya - 1 + i / 2 % 3, za + i % 2);
            let index = self.index(gx, gy, gz);
            let loc = self.location(index, gx, gy, gz);
            let i = i as usize;
            of.x[i] = (pos_x(loc) - (xa << 4)) as i16;
            of.y[i] = (pos_y(loc) - (ya * ROWS as i32 - 1)) as i16;
            of.z[i] = (pos_z(loc) - (za << 4)) as i16;
            of.centre[i] = index;
        }
        self.twelve_at[here] = self.twelve.len() as u16;
        self.twelve.push(of);
    }

    /// Where the centre of a grid cell is.
    #[inline(always)]
    fn location(&mut self, index: usize, gx: i32, gy: i32, gz: i32) -> i64 {
        if self.locations[index] == i64::MAX {
            let mut r = self.random.at(gx, gy, gz);
            let lx = (gx << 4) + r.next_int_bound(10);
            let ly = gy * 12 + r.next_int_bound(9);
            let lz = (gz << 4) + r.next_int_bound(10);
            self.locations[index] = super::mth::pack_pos(lx, ly, lz);
        }
        self.locations[index]
    }

    /// Whether the twelve centres round the blocks of a grid cell are alike.
    #[cold]
    fn look_around(&mut self, ctx: &mut Ctx, xa: i32, ya: i32, za: i32) -> Around {
        let mut same = None;
        for gy in ya - 1..=ya + 1 {
            for (gx, gz) in [(xa, za), (xa + 1, za), (xa, za + 1), (xa + 1, za + 1)] {
                let index = self.index(gx, gy, gz);
                self.location(index, gx, gy, gz);
                let s = self.status(ctx, index);
                if *same.get_or_insert(s) != s {
                    return Around::Mixed;
                }
            }
        }
        same.map_or(Around::Mixed, Around::Same)
    }

    fn pressure(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, barrier: &mut f64, a: Fluid, b: Fluid) -> f64 {
        let (t1, t2) = (a.at(y), b.at(y));
        if (t1 == ids::LAVA && t2 == ids::WATER) || (t1 == ids::WATER && t2 == ids::LAVA) {
            return 2.0;
        }
        let diff = (a.level - b.level).abs();
        if diff == 0 {
            return 0.0;
        }
        let avg = 0.5 * (a.level + b.level) as f64;
        let above = y as f64 + 0.5 - avg;
        let base = diff as f64 / 2.0;
        let toward_middle = base - above.abs();
        let gradient = if above > 0.0 {
            let c = 0.0 + toward_middle;
            if c > 0.0 { c / 1.5 } else { c / 2.5 }
        } else {
            let c = 3.0 + toward_middle;
            if c > 0.0 { c / 3.0 } else { c / 10.0 }
        };
        let noise = if !(gradient < -2.0) && !(gradient > 2.0) {
            if barrier.is_nan() {
                *barrier = self.barrier.sample_value(ctx, x, y, z) as f64;
            }
            *barrier
        } else {
            0.0
        };
        2.0 * (noise + gradient)
    }

    fn status(&mut self, ctx: &mut Ctx, index: usize) -> Fluid {
        if let Some(s) = self.cache[index] {
            return s;
        }
        let loc = self.locations[index];
        // Vanilla works it out for each chunk again.
        let (i, across) = (index as i32, self.size_gx * self.size_gz);
        let at = (self.min_gy + i / across - self.cell_gy) as usize;
        let cell = self.cell(self.min_gx + i % self.size_gx, self.min_gz + i % across / self.size_gx).clone();
        let s = cell.fluid(at).unwrap_or_else(|| {
            let s = self.compute_fluid(ctx, pos_x(loc), pos_y(loc), pos_z(loc));
            cell.keep_fluid(at, s);
            s
        });
        self.cache[index] = Some(s);
        s
    }

    fn compute_fluid(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32) -> Fluid {
        let global = self.picker.at(x, y, z);
        let mut lowest = i32::MAX;
        let top = y + 12;
        let bottom = y - 12;
        let mut center_under = false;
        for o in SURFACE_OFFSETS {
            let (sx, sz) = (x + (o[0] << 4), z + (o[1] << 4));
            let surface = self.surface_level(ctx, sx, sz);
            let adjusted = surface + 8;
            let start = o[0] == 0 && o[1] == 0;
            if start && bottom > adjusted {
                return global;
            }
            let pokes = top > adjusted;
            if pokes || start {
                let at_surface = self.picker.at(sx, adjusted, sz);
                if at_surface.at(adjusted) != AIR {
                    if start {
                        center_under = true;
                    }
                    if pokes {
                        return at_surface;
                    }
                }
            }
            lowest = lowest.min(surface);
        }
        let level = self.compute_surface_level(ctx, x, y, z, global, lowest, center_under);
        Fluid { level, block: self.fluid_type(ctx, x, y, z, global, level) }
    }

    fn compute_surface_level(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, global: Fluid, lowest: i32, center_under: bool) -> i32 {
        let below = lowest + 8 - y;
        let factor = if center_under {
            let t = (below as f64 - 0.0) / (64.0 - 0.0);
            if t < 0.0 { 1.0 } else if t > 1.0 { 0.0 } else { 1.0 + t * (0.0 - 1.0) }
        } else {
            0.0
        };
        let noise = (self.floodedness.sample_value(ctx, x, y, z) as f64).clamp(-1.0, 1.0);
        let partial = noise - mth_map(factor, 1.0, 0.0, -0.8, 0.4);
        let full = noise - mth_map(factor, 1.0, 0.0, -0.3, 0.8);
        // Dry whatever the exclusion says, which vanilla asks first and which is dear.
        if !(partial > 0.0 || full > 0.0) || self.exclusion.sample_value(ctx, x, y, z) as f64 > 0.0 {
            return WAY_BELOW_MIN_Y;
        }
        if full > 0.0 { global.level } else { self.randomized_level(ctx, x, y, z, lowest) }
    }

    fn randomized_level(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, lowest: i32) -> i32 {
        let (cx, cy, cz) = (x.div_euclid(16), y.div_euclid(40), z.div_euclid(16));
        let middle = cy * 40 + 20;
        let spread = (self.spread.sample_value(ctx, cx, cy, cz) * 10.0) as f64;
        let q = (spread / 3.0).floor() as i32 * 3;
        lowest.min(middle + q)
    }

    fn fluid_type(&mut self, ctx: &mut Ctx, x: i32, y: i32, z: i32, global: Fluid, level: i32) -> u16 {
        let mut t = global.block;
        if level <= -10 && level != WAY_BELOW_MIN_Y && global.block != ids::LAVA {
            let (cx, cy, cz) = (x.div_euclid(64), y.div_euclid(40), z.div_euclid(64));
            let v = self.lava.sample_value(ctx, cx, cy, cz) as f64;
            if v.abs() > 0.3 {
                t = ids::LAVA;
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four nearest centres, as vanilla's walk through the twelve finds them, ties and all.
    #[test]
    fn the_nearest_centres_are_those_vanilla_finds() {
        let mut r = fastrand::Rng::with_seed(9);
        let mut ties = 0;
        for _ in 0..30_000 {
            // (Few places, so that many are equally far, and none further than they are in the grid.)
            let far = [3, 12, 20][r.usize(0..3)];
            let at: [[i32; 3]; 12] = std::array::from_fn(|_| [r.i32(-far..=far), r.i32(-far..=far).clamp(-11, 21), r.i32(-far..=far)]);
            let (x, z, low) = (r.i32(0..4), r.i32(0..4), r.i32(-80..80));
            let of = |i: usize| at.map(|p| p[i] as i16);
            let all = Twelve { x: of(0).map(|v| v + x as i16), y: of(1), z: of(2).map(|v| v + z as i16), centre: std::array::from_fn(|i| i + 100) };
            let mut column = Column { of: (0, 0, 0), low, near: [[0; 16]; 4], centre: [0; 12] };
            column.look(&all, x as i16, z as i16);
            for row in 0..ROWS as i32 {
                let (mut d, mut c) = ([i32::MAX; 4], [0usize; 4]);
                for (i, [dx, cy, dz]) in at.into_iter().enumerate() {
                    let nd = dx * dx + (cy - row) * (cy - row) + dz * dz;
                    ties += d.contains(&nd) as u32;
                    if let Some(place) = d.iter().position(|&d| d >= nd) {
                        d[place..].rotate_right(1);
                        c[place..].rotate_right(1);
                        (d[place], c[place]) = (nd, i + 100);
                    }
                }
                for n in 0..4 {
                    assert_eq!(column.nearest(n, low + row), (d[n], c[n]));
                }
            }
        }
        assert!(ties > 10_000);
    }
}
