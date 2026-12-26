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
    #[inline]
    pub fn at(&self, _x: i32, y: i32, _z: i32) -> Fluid {
        if y < (-54).min(self.sea_level) { Fluid { level: -54, block: ids::LAVA } } else { Fluid { level: self.sea_level, block: self.default_fluid } }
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

/// The twelve centres round the blocks of one column (of one cell of the grid).
struct Column {
    /// The lowest corner of the twelve, and the column.
    of: (usize, i32, i32),
    /// How far each is from the column, squared, times 16, and in the last four bits a number that
    /// puts the later of two at the same distance first, as vanilla does.
    flat: [i32; 12],
    y: [i32; 12],
    centre: [usize; 12],
}

impl Column {
    /// The four nearest to a block, the nearest first: the distance squared, and which centre it is.
    ///
    /// Nothing here is a jump: which centre is nearer than those before is anybody's guess.
    #[inline(always)]
    fn nearest(&self, y: i32) -> [(i32, usize); 4] {
        let mut keys = [0i32; 12];
        for i in 0..12 {
            let dy = self.y[i] - y;
            keys[i] = self.flat[i] + ((dy * dy) << 4);
        }
        let [mut a, mut b, mut c, mut d] = [i32::MAX; 4];
        for k in keys {
            let k = {
                let more = a.max(k);
                a = a.min(k);
                more
            };
            let k = {
                let more = b.max(k);
                b = b.min(k);
                more
            };
            let k = {
                let more = c.max(k);
                c = c.min(k);
                more
            };
            d = d.min(k);
        }
        [a, b, c, d].map(|k| (k >> 4, self.centre[11 - (k & 15) as usize]))
    }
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
            column: Column { of: (usize::MAX, 0, 0), flat: [0; 12], y: [0; 12], centre: [0; 12] },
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
        match self.around[here] {
            Around::Same(f) => {
                let fluid = f.at(y);
                // (Water right above the lava at the bottom flows, if a second centre is near.)
                if fluid != ids::WATER || self.picker.at(x, y - 1, z).at(y - 1) != ids::LAVA {
                    self.schedule_fluid_update = false;
                    return fluid;
                }
            }
            Around::Asked(ENOUGH) => self.around[here] = self.look_around(ctx, xa, ya, za),
            Around::Asked(n) => self.around[here] = Around::Asked(n + 1),
            Around::Mixed => {}
        }
        if self.column.of != (here, x, z) {
            self.stand_in(here, x, z, [xa, ya, za]);
        }
        let [(d1, c1), (d2, c2), (d3, c3), (d4, c4)] = self.column.nearest(y);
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
        if ASKS && density.is_nan() {
            return ASK;
        }
        let mut barrier = f64::NAN;
        let s2 = self.status(ctx, c2);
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

    /// Makes `column` that of (x, z), with the twelve centres from grid cell (xa, ya - 1, za) on.
    fn stand_in(&mut self, here: usize, x: i32, z: i32, [xa, ya, za]: [i32; 3]) {
        self.column.of = (here, x, z);
        for i in 0..12 {
            let (gx, gy, gz) = (xa + i / 6, ya - 1 + i / 2 % 3, za + i % 2);
            let index = self.index(gx, gy, gz);
            let loc = self.location(index, gx, gy, gz);
            let (dx, dz) = (pos_x(loc) - x, pos_z(loc) - z);
            let i = i as usize;
            self.column.flat[i] = (dx * dx + dz * dz) << 4 | (11 - i as i32);
            self.column.y[i] = pos_y(loc);
            self.column.centre[i] = index;
        }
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
        for _ in 0..200_000 {
            // (Few places, so that many are equally far.)
            let far = [3, 12, 24][r.usize(0..3)];
            let at: [[i32; 3]; 12] = std::array::from_fn(|_| [r.i32(-far..far), r.i32(-far..far), r.i32(-far..far)]);
            let y = r.i32(-12..12);
            let (mut d, mut c) = ([i32::MAX; 4], [0usize; 4]);
            let mut column = Column { of: (0, 0, 0), flat: [0; 12], y: [0; 12], centre: std::array::from_fn(|i| i + 100) };
            for (i, [dx, cy, dz]) in at.into_iter().enumerate() {
                column.flat[i] = (dx * dx + dz * dz) << 4 | (11 - i as i32);
                column.y[i] = cy;
                let nd = dx * dx + (cy - y) * (cy - y) + dz * dz;
                ties += d.contains(&nd) as u32;
                if let Some(place) = d.iter().position(|&d| d >= nd) {
                    d[place..].rotate_right(1);
                    c[place..].rotate_right(1);
                    (d[place], c[place]) = (nd, i + 100);
                }
            }
            assert_eq!(column.nearest(y), std::array::from_fn(|i| (d[i], c[i])));
        }
        assert!(ties > 10_000);
    }
}
