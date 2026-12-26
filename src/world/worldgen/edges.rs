//! The noise along the edges of chunks, which two chunks have in common.
//!
//! A chunk mixes its blocks from noise at the corners of cells, 5 x 5 of them seen from above. The
//! outer ones are the neighbours' too: of 25 columns of corners only 16 are new to a chunk that has
//! neighbours on two sides. So whoever is made first leaves the samples along its edges here, and
//! the neighbour takes them. They are taken once, so what lies here is the rim of the land made so
//! far. Mostly the neighbour is made within seconds or not at all, and an edge takes kilobytes: what
//! nobody came for in a minute is forgotten, and would be worked out again.

use super::sampler::{Ctx, Sampler};
use super::volume::Volume;
use parking_lot::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What samples are of: the cache of a function, or the address of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Cache(usize),
    At(usize),
}

/// The columns of a volume along one edge of a chunk.
struct Edge {
    of: Of,
    min_y: i32,
    step_y: i32,
    rows: usize,
    values: Box<[f32]>,
}

/// All that is known along one edge.
type Known = Vec<Edge>;

/// The edges of one chunk: at its lowest x, its highest, its lowest z and its highest.
pub struct Edges {
    chunk: [i32; 2],
    /// Those the neighbour was here before.
    known: [Option<Known>; 4],
    /// What this chunk leaves on the others.
    made: [Known; 4],
}

impl Edges {
    /// Whether `vol` reaches from one edge of the chunk to the other both ways.
    fn spans(&self, vol: &Volume) -> bool {
        let across = |min: i32, size: i32, step: i32, chunk: i32| min == chunk << 4 && (size - 1) * step == 16;
        across(vol.min_x, vol.size_x, vol.step_x, self.chunk[0]) && across(vol.min_z, vol.size_z, vol.step_z, self.chunk[1])
    }
}

/// Where in a volume of `n` x `n` columns the `i`th one of an edge is.
fn column(side: usize, i: usize, n: usize) -> usize {
    match side {
        0 => i,
        1 => (n - 1) * n + i,
        2 => i * n,
        _ => i * n + n - 1,
    }
}

/// `s.sample_volume`, with what the neighbours know of it. Only for what is `of_place_alone`.
pub fn sample(of: Of, s: &Sampler, ctx: &mut Ctx, out: &mut [f32], vol: &Volume) {
    let Some(mut edges) = ctx.edges.take_if(|e| vol.size_x == vol.size_z && e.spans(vol) && s.of_place_alone()) else {
        return s.sample_volume(ctx, out, vol);
    };
    // (What is asked for on the way is of other places.)
    let (n, rows) = (vol.size_x as usize, vol.size_y as usize);
    // How many rows of each edge are known.
    let mut have = [0; 4];
    for (side, have) in have.iter_mut().enumerate() {
        let Some(e) = edges.known[side].iter().flatten().find(|e| e.of == of && (e.min_y, e.step_y) == (vol.min_y, vol.step_y)) else { continue };
        *have = e.rows.min(rows);
        for (i, from) in e.values.chunks_exact(e.rows).enumerate() {
            out[column(side, i, n) * rows..][..*have].copy_from_slice(&from[..*have]);
        }
    }
    let mut part = |ctx: &mut Ctx, x: std::ops::Range<usize>, z: std::ops::Range<usize>, y: usize| {
        let [nx, nz] = [&x, &z].map(|r| r.len());
        let (from, high) = ([x.start as i32, y as i32, z.start as i32], rows - y);
        let v = Volume {
            size_x: nx as i32,
            size_y: high as i32,
            size_z: nz as i32,
            min_x: vol.block_x(from[0]),
            min_y: vol.block_y(from[1]),
            min_z: vol.block_z(from[2]),
            ..*vol
        };
        let mut b = ctx.acquire(v.size());
        s.sample_volume(ctx, &mut b, &v);
        for (i, column) in b.chunks_exact(high).enumerate() {
            out[((x.start + i / nz) * n + z.start + i % nz) * rows + y..][..high].copy_from_slice(column);
        }
        ctx.release(b);
    };
    let inner = |low: usize, high: usize| (low > 0) as usize..n - (high > 0) as usize;
    let (x, z) = (inner(have[0], have[1]), inner(have[2], have[3]));
    if x.len() == n && z.len() == n {
        s.sample_volume(ctx, out, vol);
    } else {
        part(ctx, x, z, 0);
        // The neighbour's ground may have been lower.
        for (side, &have) in have.iter().enumerate().filter(|(_, have)| (1..rows).contains(*have)) {
            let only = |at: usize| at..at + 1;
            let (x, z) = [(only(0), 0..n), (only(n - 1), 0..n), (0..n, only(0)), (0..n, only(n - 1))][side].clone();
            part(ctx, x, z, have);
        }
    }
    for side in (0..4).filter(|&s| edges.known[s].is_none()) {
        let values = (0..n).flat_map(|i| out[column(side, i, n) * rows..][..rows].iter().copied()).collect();
        edges.made[side].retain(|e| e.of != of);
        edges.made[side].push(Edge { of, min_y: vol.min_y, step_y: vol.step_y, rows, values });
    }
    ctx.edges = Some(edges);
}

/// What lies along an edge: which it is, the samples, and the round they were left in.
type Left = Option<Box<([i32; 3], Known, u32)>>;

/// The edges on the rim of the land, each in the one place it can have.
#[derive(Default)]
pub struct Rim {
    places: OnceLock<Box<[Mutex<Left>]>>,
    /// Calls of `forget_idle` so far.
    round: AtomicU32,
}

impl Rim {
    /// Places along each axis.
    const SIDE: i32 = 64;

    fn place(&self, [x, z, across]: [i32; 3]) -> &Mutex<Left> {
        let places = self.places.get_or_init(|| (0..Self::SIDE * Self::SIDE * 2).map(|_| Default::default()).collect());
        &places[((x.rem_euclid(Self::SIDE) * Self::SIDE + z.rem_euclid(Self::SIDE)) * 2 + across) as usize]
    }

    /// Each edge has the name of the chunk it is the lowest x or z of.
    fn names([cx, cz]: [i32; 2]) -> [[i32; 3]; 4] {
        [[cx, cz, 0], [cx + 1, cz, 0], [cx, cz, 1], [cx, cz + 1, 1]]
    }

    /// For a chunk that is about to be made.
    pub fn take(&self, chunk: [i32; 2]) -> Box<Edges> {
        let known = Self::names(chunk).map(|name| self.place(name).lock().take_if(|left| left.0 == name).map(|left| left.1));
        Box::new(Edges { chunk, known, made: Default::default() })
    }

    #[cfg(test)]
    pub fn forget(&self) {
        self.places.get().iter().flat_map(|p| p.iter()).for_each(|p| *p.lock() = None);
    }

    /// To be called every few seconds: what was left `rounds` calls ago or earlier goes.
    pub fn forget_idle(&self, rounds: u32) {
        let now = self.round.fetch_add(1, Relaxed).wrapping_add(1);
        for p in self.places.get().iter().flat_map(|p| p.iter()) {
            // (Freed when nobody waits for the place any more.)
            let _old = p.lock().take_if(|left| now.wrapping_sub(left.2) >= rounds);
        }
    }

    /// How many edges lie here.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.places.get().iter().flat_map(|p| p.iter()).filter(|p| p.lock().is_some()).count()
    }

    /// Of a chunk that was made.
    pub fn leave(&self, edges: Edges) {
        let round = self.round.load(Relaxed);
        for ((name, made), known) in Self::names(edges.chunk).into_iter().zip(edges.made).zip(edges.known) {
            if known.is_none() {
                *self.place(name).lock() = Some(Box::new((name, made, round)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::world::worldgen::biome::{self, Source};
    use crate::world::worldgen::feature::level::liquid;
    use crate::world::worldgen::terrain::Generator;

    /// The land is the same whichever of its chunks were made before it, though each takes from
    /// them what it can: the noise along its edges, and what is known of the water (`waters`).
    #[test]
    fn neighbours_change_nothing() {
        // (And whatever of it is forgotten in between.)
        let mut idle = 0;
        let mut wet = 0;
        for (dim, preset, places) in [
            ("overworld", Some("overworld"), &[(6, -2), (300, 300), (37, 112), (1000, -2000)][..]),
            ("amplified", Some("overworld"), &[(-140, 30)]),
            ("nether", Some("nether"), &[(40, 40)]),
            ("end", None, &[(80, 80)]),
        ] {
            let new = || {
                let source = preset.map_or_else(Source::the_end, |p| Source::MultiNoise(biome::preset(p).unwrap()));
                Generator::new(dim, source, 12345, -64, 384).unwrap()
            };
            let (g, fresh) = (new(), new());
            for &(cx, cz) in places {
                // From the middle out, so that some have neighbours on one side, some on three.
                let order = [4, 1, 5, 7, 3, 0, 2, 8, 6].map(|i| (cx + i % 3, cz + i / 3));
                let made = order.map(|(x, z)| {
                    idle += 1;
                    if idle % 4 == 0 {
                        g.rs.rim.forget_idle(1 + idle % 3);
                        g.rs.waters.iter().for_each(|w| w.forget_idle(1 + idle % 3));
                    }
                    g.generate(x, z)
                });
                assert!(g.rs.rim.len() > 0);
                (0..12).for_each(|_| g.forget_idle());
                assert_eq!(g.rs.rim.len(), 0);
                for ((x, z), made) in order.into_iter().zip(made) {
                    fresh.rs.forget_neighbours();
                    let alone = fresh.generate(x, z);
                    assert!(alone.blocks.iter().eq(made.blocks.iter()), "{dim}, chunk {x},{z}");
                    assert_eq!(alone.post, made.post, "{dim}, chunk {x},{z}");
                    wet += made.blocks.iter().take(100 * 256).filter(|b| liquid(**b)).count();
                }
            }
        }
        assert!(wet > 20_000, "only {wet} blocks of water and lava");
    }
}
