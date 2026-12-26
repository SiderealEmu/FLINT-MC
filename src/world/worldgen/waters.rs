//! What the aquifers of neighbouring chunks have in common.
//!
//! An aquifer looks far around: whether there is water at one of its centres hangs on how high the
//! ground is in thirteen places up to three chunks away, and a chunk asks for the centres of nine
//! chunks. The next chunk asks for most of them again. But where a centre is, how high its water
//! stands and where the ground is there hang on nothing but the seed, so each is worked out once
//! and kept here by the chunk it lies in.

use super::aquifer::Fluid;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

/// Stands for a height, or a fluid, that nobody has asked for.
const NO_HEIGHT: i32 = i32::MIN;
const NO_FLUID: u32 = u32::MAX;

/// Of the 16 x 16 columns from (x * 16, z * 16) on.
pub struct Cell {
    at: [i32; 2],
    /// The preliminary surface level of every fourth block (x * 4 + z).
    surfaces: [AtomicI32; 16],
    /// The water at the centres, from the lowest up: the level in the upper half, the block in the
    /// lower.
    fluids: Box<[AtomicU32]>,
}

impl Cell {
    pub fn new(at: [i32; 2], centres: usize) -> Self {
        Self { at, surfaces: std::array::from_fn(|_| AtomicI32::new(NO_HEIGHT)), fluids: (0..centres).map(|_| AtomicU32::new(NO_FLUID)).collect() }
    }

    pub fn surface(&self, i: usize) -> Option<i32> {
        Some(self.surfaces[i].load(Relaxed)).filter(|&s| s != NO_HEIGHT)
    }

    pub fn keep_surface(&self, i: usize, level: i32) {
        self.surfaces[i].store(level, Relaxed);
    }

    pub fn fluid(&self, i: usize) -> Option<Fluid> {
        let f = self.fluids.get(i)?.load(Relaxed);
        (f != NO_FLUID).then_some(Fluid { level: f as i32 >> 16, block: f as u16 })
    }

    /// (A level too far from 0 is not kept.)
    pub fn keep_fluid(&self, i: usize, f: Fluid) {
        if let (Some(kept), Ok(level)) = (self.fluids.get(i), i16::try_from(f.level)) {
            kept.store((level as u32) << 16 | f.block as u32, Relaxed);
        }
    }
}

/// The cells asked for last, each in the one place it can have, with the round it was asked for in.
#[derive(Default)]
pub struct Waters {
    places: OnceLock<Box<[Mutex<Option<(Arc<Cell>, u32)>>]>>,
    /// Calls of `forget_idle` so far.
    round: AtomicU32,
}

impl Waters {
    /// Places along each axis: with fewer, land made on two sides of a player far apart would
    /// drive each other out.
    const SIDE: i32 = 64;

    #[cfg(test)]
    pub fn forget(&self) {
        self.places.get().iter().flat_map(|p| p.iter()).for_each(|p| *p.lock() = None);
    }

    /// To be called every few seconds: what nobody asked for in the last `rounds` calls goes.
    pub fn forget_idle(&self, rounds: u32) {
        let now = self.round.fetch_add(1, Relaxed).wrapping_add(1);
        for p in self.places.get().iter().flat_map(|p| p.iter()) {
            let _old = p.lock().take_if(|(_, asked)| now.wrapping_sub(*asked) >= rounds);
        }
    }

    pub fn cell(&self, at: [i32; 2], centres: usize) -> Arc<Cell> {
        let round = self.round.load(Relaxed);
        let places = self.places.get_or_init(|| (0..Self::SIDE * Self::SIDE).map(|_| Default::default()).collect());
        let mut place = places[(at[0].rem_euclid(Self::SIDE) * Self::SIDE + at[1].rem_euclid(Self::SIDE)) as usize].lock();
        if let Some((c, asked)) = place.as_mut().filter(|(c, _)| c.at == at) {
            *asked = round;
            return c.clone();
        }
        place.insert((Arc::new(Cell::new(at, centres)), round)).0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::{self, Source};
    use crate::world::worldgen::router::AQUIFER_FIELDS;
    use crate::world::worldgen::sampler::Ctx;
    use crate::world::worldgen::terrain::Generator;
    use crate::world::worldgen::volume::Volume;

    /// A place asked for by itself is as high as one asked for with others.
    #[test]
    fn a_surface_is_the_same_alone_and_among_others() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let surface = &g.rs.aquifers.as_ref().unwrap()[AQUIFER_FIELDS.iter().position(|f| *f == "surface_level").unwrap()];
        let mut r = fastrand::Rng::with_seed(3);
        for _ in 0..1_000 {
            let (x, z) = (r.i32(-200_000..200_000) * 16, r.i32(-200_000..200_000) * 16);
            let mut levels = [0f32; 16];
            surface.sample_volume(&mut Ctx::cached(), &mut levels, &Volume::stepped(4, 1, 4, x, 0, z, 4, 1, 4));
            for (i, level) in levels.into_iter().enumerate() {
                assert_eq!(surface.sample_value(&mut Ctx::cached(), x + i as i32 / 4 * 4, 0, z + i as i32 % 4 * 4), level, "{x}, {z}, {i}");
            }
        }
    }

    #[test]
    fn a_cell_keeps_what_it_is_told() {
        let w = Waters::default();
        let c = w.cell([-3, 70], 5);
        assert_eq!((c.surface(7), c.fluid(4)), (None, None));
        c.keep_surface(7, -12);
        for (i, level) in [(0, 63), (1, -54), (2, -2032 << 4), (3, 40_000), (9, 1)] {
            c.keep_fluid(i, Fluid { level, block: 86 });
        }
        let again = w.cell([-3, 70], 5);
        assert_eq!((again.surface(7), again.surface(8)), (Some(-12), None));
        let levels: Vec<_> = (0..10).map(|i| again.fluid(i).map(|f| (f.level, f.block))).collect();
        assert_eq!(levels[..4], [Some((63, 86)), Some((-54, 86)), Some((-2032 << 4, 86)), None]);
        assert!(levels[4..].iter().all(Option::is_none));
        // Another in the same place drives it out.
        assert_eq!(w.cell([61, 6], 5).surface(7), None);
        assert_eq!(w.cell([-3, 70], 5).surface(7), None);
        // It stays as long as somebody asks for it now and then.
        w.cell([-3, 70], 5).keep_surface(7, 3);
        for _ in 0..4 {
            w.forget_idle(2);
            assert_eq!(w.cell([-3, 70], 5).surface(7), Some(3));
        }
        (0..2).for_each(|_| w.forget_idle(2));
        assert_eq!(w.cell([-3, 70], 5).surface(7), None);
    }
}
