//! What a blast reaches, worked out for many rays and many bodies at a time.
//!
//! When a thousand TNT go off in a few ticks, nearly all of their time goes into two questions:
//! which blocks the 1,352 rays of each blast reach, and how much of every body around its middle can
//! see (27 lines to each lit TNT, and there are hundreds of them in the crater). Vanilla goes along
//! every ray and line block after block and asks the world each time. Here the surroundings are read
//! in one go, into a form that answers quickly:
//!
//! - `reached`: what a step costs lies in a cube of numbers, and eight rays walk through it side by
//!   side. All take the same steps as vanilla's, in the same numbers.
//! - `Sight`: a bit for every place where something solid may be. Mostly there is none between a
//!   body and the middle, which a few ands tell for all lines at once; else they walk as in vanilla,
//!   but eight side by side, and look at a block's shape only where there is one.
//! - `Desk`: in a tick with many blasts other cores walk the rays, while the game's own sees to the
//!   bodies. What the rays go through has been read before, so nothing that happens meanwhile matters to them.

use super::explosion::resistance;
use super::update::P;
use crate::data::blocks::{flag, registry};
use crate::data::generated::AIR;
use crate::game::collide::Who;
use crate::game::mob::view::{self, BlockView};
use crate::game::physics::{Aabb, Whole};
use crate::world::World;
use crate::world::bulk::KEEP;
use parking_lot::Mutex;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// So many rays go side by side.
const LANES: usize = 8;
/// The rays of a blast.
pub(super) const RAYS: usize = 1352;
/// What a ray loses with each step, whatever is there.
const DECAY: f32 = 0.225_000_01;
/// Rays that may take more are not for here. (The largest blast in the game has 7 as its power, which
/// makes 42.)
const MOST_STEPS: usize = 52;
/// The length of a step.
const STEP: f64 = 0.3f32 as f64;

/// Whether the processor works on eight numbers at a time (AVX2).
#[cfg(target_arch = "x86_64")]
#[inline]
fn is_wide() -> bool {
    #[cfg(test)]
    if NARROW.get() {
        return false;
    }
    is_x86_feature_detected!("avx2")
}

#[cfg(test)]
thread_local! {
    /// Do as an older processor would.
    pub(super) static NARROW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The steps of the rays in vanilla's order: from the middle to the outer places of a cube of 16 by
/// 16 by 16, 0.3 blocks at a time.
pub(super) fn rays() -> &'static [[f64; 3]; RAYS] {
    static STEPS: OnceLock<Box<[[f64; 3]; RAYS]>> = OnceLock::new();
    STEPS.get_or_init(|| {
        let mut out = Box::new([[0.0; 3]; RAYS]);
        let outer = (0..4096).map(|n| [n >> 8, n >> 4 & 15, n & 15]).filter(|at| at.iter().any(|&c| c == 0 || c == 15));
        for (ray, at) in out.iter_mut().zip(outer) {
            let d = at.map(|c| (c as f32 / 15.0 * 2.0 - 1.0) as f64);
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            *ray = d.map(|c| c / len * STEP);
        }
        out
    })
}

/// The same for rays that go side by side: by axis, then by ray.
fn lanes() -> &'static [[[f64; LANES]; 3]; RAYS / LANES] {
    static STEPS: OnceLock<Box<[[[f64; LANES]; 3]; RAYS / LANES]>> = OnceLock::new();
    STEPS.get_or_init(|| {
        let mut out = Box::new([[[0.0; LANES]; 3]; RAYS / LANES]);
        for (i, ray) in rays().iter().enumerate() {
            (0..3).for_each(|a| out[i / LANES][a][i % LANES] = ray[a]);
        }
        out
    })
}

/// What a step in a block of each state takes from a ray of a plain blast.
fn tolls() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| (0..registry().state_count()).map(|s| toll(resistance(s as u16))).collect())
}

/// The same, given what a block resists (None: it is not there for the blast).
#[inline]
pub(super) fn toll(resistance: Option<f32>) -> f32 {
    resistance.map_or(0.0, |r| (r + 0.3) * 0.3)
}

/// Something solid may be in a block, for somebody at least.
const SOLID: u8 = 1;
/// It may stand out at the top.
const TALL: u8 = 2;
/// It fills its place, for everybody.
const FULL: u8 = 4;

/// Which of these each state is.
fn kinds() -> &'static [u8] {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    let r = registry();
    let of = |s: usize| {
        let info = r.info(s as u16);
        let shape = &r.shapes[info.shape as usize];
        if info.has(flag::SHAPE_BY_ENTITY | flag::SHAPE_BY_PLACE) || shape.iter().any(|b| b[4] > 1.0) {
            SOLID | TALL
        } else {
            match shape[..] {
                [] => 0,
                [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] => SOLID | FULL,
                _ => SOLID,
            }
        }
    };
    T.get_or_init(|| (0..r.state_count()).map(of).collect())
}

/// Which of them one is.
#[inline]
fn build(kinds: &[u8], state: u16) -> u8 {
    // (Land that is not loaded has nothing in it.)
    kinds.get(state as usize).copied().unwrap_or(if state == KEEP { 0 } else { SOLID | TALL })
}

/// The places a blast takes.
#[derive(Default)]
pub(super) struct Reached {
    /// Those where something was, but maybe also some (if it is not a plain blast: all) where nothing was.
    pub places: Vec<P>,
    /// How many there are with all others.
    pub many: usize,
    /// All of them: where the cube begins that they lie in, how wide it is, and a 1 for each.
    marks: (P, i32, Vec<u8>),
}

impl Reached {
    /// Of all these places it is not known whether something is there.
    pub fn of(places: Vec<P>) -> Reached {
        Reached { many: places.len(), places, ..Reached::default() }
    }

    /// Whether the blast takes a place that `places` may not have.
    pub fn takes(&self, p: P) -> bool {
        let (lo, side, marks) = &self.marks;
        let at: P = std::array::from_fn(|a| p[a] - lo[a]);
        at.iter().all(|c| (0..*side).contains(c)) && marks[((at[1] * side + at[2]) * side + at[0]) as usize] != 0
    }

    /// All of them.
    pub fn all(&self) -> Vec<P> {
        let (lo, side, marks) = &self.marks;
        if marks.is_empty() {
            return self.places.clone();
        }
        let side = *side as usize;
        marks.iter().enumerate().filter(|m| *m.1 != 0).map(|(i, _)| [lo[0] + (i % side) as i32, lo[1] + (i / (side * side)) as i32, lo[2] + (i / side % side) as i32]).collect()
    }
}

/// So many steps rays of this power take at most, and how far they lead.
fn steps(power: f32) -> (usize, i32) {
    // (A ray starts with 1.3 times the power at most.)
    let steps = ((power.max(0.0) * 1.3 / DECAY) as usize).saturating_add(2);
    (steps, ((steps - 1) as f64 * STEP + 1.0e-6).ceil() as i32)
}

/// `ServerExplosion.calculateExplodedPositions` of a plain blast, among what `Sight::around` has seen:
/// every place it takes.
pub(super) fn reached(world: &World, sight: &Sight, center: [f64; 3], power: f32, dice: &mut fastrand::Rng) -> Reached {
    let steps = steps(power).0;
    let costs = costs(world.dim, sight);
    let left = left(power, dice);
    let mut gone = vec![0u8; costs.len()];
    let walk = Walk { lo: sight.lo, side: sight.wide, center, steps };
    walk.go_all(&costs, &left, 0..RAYS / LANES, &mut gone);
    walk.places(gone, sight)
}

/// What each ray starts with.
fn left(power: f32, dice: &mut fastrand::Rng) -> [f32; RAYS] {
    std::array::from_fn(|_| power * (0.7 + dice.f32() * 0.6))
}

/// What a step takes from a ray at each of the places `Sight::around` has seen.
fn costs(dim: crate::world::dim::Dim, sight: &Sight) -> Vec<f32> {
    // (`around` has made it as wide as it is high and deep.)
    let side = sight.wide as usize;
    let (layer, all) = (side * side, side * side * side);
    let tolls = tolls();
    let mut costs = vec![0.0f32; all];
    for ((costs, states), row) in costs.chunks_exact_mut(side).zip(sight.states.chunks_exact(side)).zip(&sight.rows) {
        if row.any != 0 {
            costs.iter_mut().zip(states).for_each(|(c, &s)| *c = tolls.get(s as usize).copied().unwrap_or(0.0));
        }
    }
    for (y, costs) in (sight.lo[1]..).zip(costs.chunks_exact_mut(layer)) {
        if !dim.contains_y(y) {
            // (Rays end there.)
            costs.fill(f32::INFINITY);
        }
    }
    costs
}

/// So many of the rays that go side by side are one piece of work.
const PIECE: usize = 13;
const PIECES: usize = (RAYS / LANES).div_ceil(PIECE);

/// The rays of one blast, walked by whoever has time.
pub(super) struct Rays {
    sight: Arc<Sight>,
    dim: crate::world::dim::Dim,
    walk: Walk,
    left: [f32; RAYS],
    costs: OnceLock<Vec<f32>>,
    /// A byte for each place, eight to a number.
    gone: Vec<AtomicU64>,
    next: AtomicUsize,
    done: AtomicUsize,
}

impl Rays {
    /// The same as `reached`, which is to be had from `finish`.
    fn new(world: &World, sight: Arc<Sight>, center: [f64; 3], power: f32, dice: &mut fastrand::Rng) -> Rays {
        let walk = Walk { lo: sight.lo, side: sight.wide, center, steps: steps(power).0 };
        let gone = (0..sight.states.len().div_ceil(8)).map(|_| AtomicU64::new(0)).collect();
        Rays { dim: world.dim, walk, left: left(power, dice), costs: OnceLock::new(), gone, next: AtomicUsize::new(0), done: AtomicUsize::new(0), sight }
    }

    /// Take piece after piece, until none is left.
    fn work(&self) {
        let (mut gone, mut pieces) = (Vec::new(), 0);
        loop {
            let piece = self.next.fetch_add(1, Ordering::Relaxed);
            if piece >= PIECES {
                break;
            }
            pieces += 1;
            let make = || costs(self.dim, &self.sight);
            // (Who has the first piece makes it, in some microseconds: nobody goes to sleep for that.)
            let costs = if piece == 0 {
                self.costs.get_or_init(make)
            } else {
                let soon = (0..1 << 12).find_map(|_| {
                    let there = self.costs.get();
                    if there.is_none() {
                        std::hint::spin_loop();
                    }
                    there
                });
                soon.unwrap_or_else(|| self.costs.get_or_init(make))
            };
            gone.resize(self.gone.len() * 8, 0);
            self.walk.go_all(costs, &self.left, piece * PIECE..((piece + 1) * PIECE).min(RAYS / LANES), &mut gone);
        }
        if pieces == 0 {
            return;
        }
        for (all, mine) in self.gone.iter().zip(gone.as_chunks::<8>().0) {
            let mine = u64::from_ne_bytes(*mine);
            if mine != 0 {
                all.fetch_or(mine, Ordering::Relaxed);
            }
        }
        self.done.fetch_add(pieces, Ordering::Release);
    }

    /// What they have reached. The caller does what nobody has begun with.
    pub fn finish(&self) -> Reached {
        self.work();
        let mut asked = 0u64;
        while self.done.load(Ordering::Acquire) < PIECES {
            asked += 1;
            // (A helper that the system has put aside is back in a moment.)
            if asked < 1000 { std::hint::spin_loop() } else { std::thread::yield_now() }
            assert!(asked < 1 << 32, "the rays of a blast never end");
        }
        let mut gone = vec![0u8; self.gone.len() * 8];
        for (to, from) in gone.as_chunks_mut::<8>().0.iter_mut().zip(&self.gone) {
            *to = from.load(Ordering::Relaxed).to_ne_bytes();
        }
        gone.truncate(self.sight.states.len());
        self.walk.places(gone, &self.sight)
    }
}

/// Where helpers wait for the next blast while there is one after the other. They go as soon as none has come
/// for a while, or the game is through with them: a core that only waits is taken from others.
#[derive(Default)]
pub(super) struct Desk {
    rays: Mutex<Option<Arc<Rays>>>,
    /// How many there have been.
    number: AtomicUsize,
    /// How many helpers are on their way or here.
    here: AtomicUsize,
    closed: AtomicBool,
}

/// So many blasts in a tick are worth it.
const MANY: u32 = 4;
/// So many helpers at most: more hardly find a piece to do.
const HELPERS: usize = 3;
/// How long they wait.
const PATIENCE: Duration = Duration::from_micros(400);

impl Desk {
    /// Lay out the rays of a blast.
    fn put(self: &Arc<Self>, rays: Arc<Rays>) {
        *self.rays.lock() = Some(rays);
        self.number.fetch_add(1, Ordering::Release);
        let crew = crate::game::crew::crew();
        // (The others have work of their own.)
        let most = crew.helpers().div_ceil(2).min(HELPERS);
        let missing = most.saturating_sub(self.here.load(Ordering::Relaxed));
        if missing > 0 {
            self.here.fetch_add(missing, Ordering::Relaxed);
            let desk = self.clone();
            crew.soon(missing, move |_| {
                desk.help();
                desk.here.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }

    fn help(&self) {
        let (mut done, mut since) = (0, Instant::now());
        while !self.closed.load(Ordering::Relaxed) {
            let number = self.number.load(Ordering::Acquire);
            if number == done {
                (0..32).for_each(|_| std::hint::spin_loop());
                if since.elapsed() > PATIENCE {
                    return;
                }
                continue;
            }
            let rays = self.rays.lock().clone();
            if let Some(rays) = rays {
                rays.work();
            }
            (done, since) = (number, Instant::now());
        }
    }
}

/// The blasts of a tick.
#[derive(Default)]
pub(in crate::game) struct Blasts {
    many: u32,
    desk: Option<Arc<Desk>>,
}

impl Blasts {
    /// Begin with the rays of a plain blast among what `Sight::around` has seen, if others can walk them.
    pub(super) fn begin(&mut self, world: &World, sight: &Arc<Sight>, center: [f64; 3], power: f32, dice: &mut fastrand::Rng) -> Option<Arc<Rays>> {
        self.many += 1;
        if self.many < MANY || crate::game::crew::crew().helpers() == 0 {
            return None;
        }
        let rays = Arc::new(Rays::new(world, sight.clone(), center, power, dice));
        self.desk.get_or_insert_default().put(rays.clone());
        Some(rays)
    }

    /// There are no more in this tick.
    pub(super) fn end(&mut self) {
        self.many = 0;
        if let Some(d) = self.desk.take() {
            d.closed.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Blasts {
    fn drop(&mut self) {
        self.end();
    }
}

struct Walk {
    /// The cube all rays stay in.
    lo: P,
    side: i32,
    center: [f64; 3],
    /// No ray takes more.
    steps: usize,
}

impl Walk {
    /// Marks the places that these rays (by eights) get through with something left.
    fn go_all(&self, costs: &[f32], left: &[f32; RAYS], rays: Range<usize>, gone: &mut [u8]) {
        #[cfg(target_arch = "x86_64")]
        if is_wide() {
            // SAFETY: this processor can do it.
            return unsafe { self.go_wide(costs, left, rays, gone) };
        }
        self.go::<{ cfg!(not(target_arch = "x86_64")) }>(costs, left, rays, gone);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn go_wide(&self, costs: &[f32], left: &[f32; RAYS], rays: Range<usize>, gone: &mut [u8]) {
        self.go::<true>(costs, left, rays, gone);
    }

    /// `ROUNDS`: the processor rounds numbers down by itself.
    #[inline(always)]
    fn go<const ROUNDS: bool>(&self, costs: &[f32], left: &[f32; RAYS], rays: Range<usize>, gone: &mut [u8]) {
        let (lo, side) = (self.lo.map(|l| l as f64), self.side as f64);
        let below = |c: f64| if ROUNDS { c.floor() } else { floor(c) };
        let mut way = [[0u32; LANES]; MOST_STEPS];
        for (step, left) in lanes()[rays.clone()].iter().zip(&left.as_chunks::<LANES>().0[rays]) {
            let [mut x, mut y, mut z] = self.center.map(|c| [c; LANES]);
            let mut left = *left;
            // Where they go, and how many steps each gets through with something left.
            let mut through = [0u32; LANES];
            for at in &mut way[..self.steps] {
                for i in 0..LANES {
                    // (Whole numbers, all of them exact.)
                    let place = ((below(y[i]) - lo[1]) * side + (below(z[i]) - lo[2])) * side + (below(x[i]) - lo[0]);
                    // SAFETY: `reached` lets nothing through that is not a number, or 30 million away from
                    // 0; a ray adds a few blocks to that.
                    at[i] = unsafe { place.to_int_unchecked::<i32>() } as u32;
                }
                let mut cost = [0.0; LANES];
                for i in 0..LANES {
                    cost[i] = costs[at[i] as usize];
                }
                let mut go_on = 0;
                for i in 0..LANES {
                    left[i] -= cost[i];
                    // (Nothing ever gives a ray something back: it stays below zero.)
                    through[i] += (left[i] > 0.0) as u32;
                    left[i] -= DECAY;
                    go_on += (left[i] > 0.0) as u32;
                }
                if go_on == 0 {
                    break;
                }
                for i in 0..LANES {
                    x[i] += step[0][i];
                    y[i] += step[1][i];
                    z[i] += step[2][i];
                }
            }
            for i in 0..LANES {
                way[..through[i] as usize].iter().for_each(|at| gone[at[i] as usize] = 1);
            }
        }
    }

    /// The marked places.
    fn places(&self, gone: Vec<u8>, sight: &Sight) -> Reached {
        let side = self.side as usize;
        let mut out = Reached { places: Vec::with_capacity(64), ..Reached::default() };
        // (Eight at a time: to most places no ray comes, and mostly nothing is where one does.)
        let (marks, rest) = gone.as_chunks::<8>();
        let marks = marks.iter().map(|m| u64::from_le_bytes(*m)).chain([rest.iter().rev().fold(0, |all, &m| all << 8 | m as u64)]);
        for (from, mut left) in (0..).step_by(8).zip(marks) {
            out.many += left.count_ones() as usize;
            while left != 0 {
                let i: usize = from + left.trailing_zeros() as usize / 8;
                left &= left - 1;
                if sight.states[i] != AIR {
                    out.places.push([self.lo[0] + (i % side) as i32, self.lo[1] + (i / (side * side)) as i32, self.lo[2] + (i / side % side) as i32]);
                }
            }
        }
        out.marks = (self.lo, self.side, gone);
        out
    }
}

/// `f64::floor` for numbers that `reached` has looked at, without a call.
#[inline(always)]
fn floor(c: f64) -> f64 {
    // SAFETY: see `Walk::go`.
    let i = unsafe { c.to_int_unchecked::<i32>() } as f64;
    i - (c < i) as i32 as f64
}

/// What is around the middle of a blast.
pub(super) struct Sight {
    lo: P,
    /// How many places in x, y and z. (32 in x at most.)
    wide: i32,
    high: i32,
    deep: i32,
    /// The blocks there, x fastest, then z, then y.
    states: Vec<u16>,
    /// What each is like (`kinds`).
    builds: Vec<u8>,
    /// By y, then z.
    rows: Vec<Row>,
}

/// A row of blocks along x, a bit for each.
#[derive(Clone, Copy, Default)]
struct Row {
    solid: u32,
    tall: u32,
    /// Not 0: there is something, solid or not.
    any: u16,
}

/// So far beside a line its cells can lie: vanilla moves its ends by a ten millionth of its length.
const ASIDE: f64 = 1.0e-5;
/// A share of a line that is far more than what is lost by rounding, or by moving its ends.
const SURE: f64 = 1.0e-4;
/// So many lines go side by side.
const LINES: usize = 8;

impl Sight {
    /// All that a plain blast of this power looks at: the places its rays come to, and those between
    /// it and the bodies in its reach. None if that is not for here: a blast far larger than any in
    /// the game, or one at the edge of the world.
    pub(super) fn around(world: &World, center: [f64; 3], power: f32) -> Option<Sight> {
        let (steps, reach) = steps(power);
        // (The feet of a body are no further away than twice the power.)
        let reach = reach.max((power as f64 * 2.0) as i32 + 1);
        if steps > MOST_STEPS || reach > 15 || center[0].abs() > 29_999_900.0 || center[2].abs() > 29_999_900.0 || center[1].is_nan() || center[1].abs() > 1.0e6 {
            return None;
        }
        Some(Self::read(world, center.map(|c| c.below() - reach), center.map(|c| c.below() + reach)))
    }

    /// For lines between `center` and places in `bodies`. (Others find their way as well, only that
    /// blocks outside of here are asked for.)
    pub(super) fn new(world: &World, center: [f64; 3], bodies: &Aabb) -> Sight {
        // (Nobody further away than twice the blast's power is asked about; a body may be larger.)
        let from: P = std::array::from_fn(|a| (center[a].min(bodies.min[a]) - ASIDE).below().max(center[a].below().saturating_sub(15)));
        let to: P = std::array::from_fn(|a| (center[a].max(bodies.max[a]) + ASIDE).below().min(center[a].below().saturating_add(15)));
        if center.iter().any(|c| c.is_nan() || c.abs() > 1.0e9) || (0..3).any(|a| to[a] < from[a]) {
            return Sight { lo: from, wide: 0, high: 0, deep: 0, states: Vec::new(), builds: Vec::new(), rows: Vec::new() };
        }
        Self::read(world, from, to)
    }

    fn read(world: &World, from: P, to: P) -> Sight {
        let [wide, high, deep] = std::array::from_fn(|a| to[a] - from[a] + 1);
        let all = (wide * high * deep) as usize;
        let mut states = vec![0u16; all];
        world.read_box(from, to, &mut states);
        let mut builds = vec![0u8; all];
        let kinds = kinds();
        let rows = states.chunks_exact(wide as usize).zip(builds.chunks_exact_mut(wide as usize)).map(|(states, builds)| {
            // (Mostly there is nothing at all.)
            let mut row = Row { any: states.iter().fold(0, |any, s| any | s), ..Row::default() };
            if row.any != AIR {
                for (x, (&s, b)) in states.iter().zip(builds).enumerate() {
                    *b = build(kinds, s);
                    row.solid |= ((*b & SOLID) as u32) << x;
                    row.tall |= ((*b & TALL) as u32 / TALL as u32) << x;
                }
            }
            row
        }).collect();
        Sight { lo: from, wide, high, deep, states, builds, rows }
    }

    /// Whether it is known that nothing solid is there.
    #[inline(always)]
    fn is_clear(&self, x: i32, y: i32, z: i32) -> bool {
        let (x, y, z) = (x.wrapping_sub(self.lo[0]), y.wrapping_sub(self.lo[1]), z.wrapping_sub(self.lo[2]));
        let inside = (x as u32) < self.wide as u32 && (y as u32) < self.high as u32 && (z as u32) < self.deep as u32;
        inside && self.rows[(y * self.deep + z) as usize].solid >> x & 1 == 0
    }

    /// Whether it is known that nothing solid is in the way of any line from a place in a box to the
    /// middle: all of them lie in a cone, which is looked at piece by piece.
    #[inline]
    fn all_clear(&self, lo: [f64; 3], hi: [f64; 3], center: [f64; 3]) -> bool {
        let from = self.lo.map(|l| l as f64);
        // Lines that rise from the top of the ground, where everything lies that has come to rest, begin
        // a hair below it. They go through no block there, unless it is higher than a block.
        let on_ground = center[1] - lo[1] > 1.0e-6 && lo[1] == lo[1].below() as f64;
        let ground = if on_ground { (lo[1] - from[1]) as i32 - 1 } else { i32::MIN };
        let (lo, hi, center): ([f64; 3], [f64; 3], [f64; 3]) = (std::array::from_fn(|a| lo[a] - from[a]), std::array::from_fn(|a| hi[a] - from[a]), std::array::from_fn(|a| center[a] - from[a]));
        let far = (0..3).fold(0.0, |far: f64, a| far.max(center[a] - lo[a]).max(hi[a] - center[a]));
        if !(far < 64.0) {
            return false;
        }
        let pieces = (far * 0.5) as i32 + 1;
        let share = 1.0 / pieces as f64;
        // What the cone covers where a piece of it ends.
        let (mut low, mut high) = (lo, hi);
        for piece in 1..=pieces {
            let t = if piece == pieces { 1.0 } else { piece as f64 * share };
            let next_low: [f64; 3] = std::array::from_fn(|a| lo[a] + (center[a] - lo[a]) * t);
            let next_high: [f64; 3] = std::array::from_fn(|a| hi[a] + (center[a] - hi[a]) * t);
            let from: P = std::array::from_fn(|a| (low[a].min(next_low[a]) - ASIDE).below());
            let to: P = std::array::from_fn(|a| (high[a].max(next_high[a]) + ASIDE).below());
            if from.iter().any(|&l| l < 0) || to[0] >= self.wide || to[1] >= self.high || to[2] >= self.deep || from[0] > to[0] {
                return false;
            }
            let bits = u32::MAX >> (31 - (to[0] - from[0])) << from[0];
            for y in from[1]..=to[1] {
                let row = (y * self.deep) as usize;
                let (solid, tall) = self.rows[row + from[2] as usize..=row + to[2] as usize].iter().fold((0, 0), |(solid, tall), r| (solid | r.solid, tall | r.tall));
                if if y == ground { tall } else { solid } & bits != 0 {
                    return false;
                }
            }
            (low, high) = (next_low, next_high);
        }
        true
    }

    /// Whether all lines between the middle and places in a box stay in here.
    fn holds(&self, lo: [f64; 3], hi: [f64; 3], center: [f64; 3]) -> bool {
        let size = [self.wide, self.high, self.deep];
        (0..3).all(|a| (lo[a].min(center[a]) - ASIDE).below() >= self.lo[a] && (hi[a].max(center[a]) + ASIDE).below() < self.lo[a] + size[a])
    }

    /// How many of these lines to the middle have something solid in the way: `view::is_blocked` for eight
    /// at a time. All of them stay in here. What is not `on` is no line.
    #[inline(always)]
    fn blocked_lines<const ROUNDS: bool>(&self, who: &Who, from: &[[f64; LINES]; 3], on: [bool; LINES], to: [f64; 3]) -> usize {
        // (All that happens to a line is what `view::walk_ray` does, in the same numbers. A choice is made
        // with masks of bits, which processors do for several numbers at once.)
        let mask = |yes: bool| (yes as u64).wrapping_neg();
        let below = |c: f64| if ROUNDS { c.floor() } else { c.below() as f64 };
        let apart = [1.0, (self.wide * self.deep) as f64, self.wide as f64];
        let mut on = on.map(mask);
        let mut blocked = 0;
        // How far along the line the next cell begins, by axis; how far it is from cell to cell; and
        // what a step there adds to the number of the cell.
        let (mut next, mut far, mut step) = ([[0.0f64; LINES]; 3], [[0.0f64; LINES]; 3], [[0.0f64; LINES]; 3]);
        let mut cell = [0.0f64; LINES];
        // Where on the line they came into the cell.
        let mut came = [0.0f64; LINES];
        for a in 0..3 {
            let lo = self.lo[a] as f64;
            for i in 0..LINES {
                let (f, t) = (from[a][i], to[a]);
                let (end, start) = (t + -1.0e-7 * (f - t), f + -1.0e-7 * (t - f));
                let floor = below(start);
                cell[i] += (floor - lo) * apart[a];
                let sign = 1.0f64.copysign(end - start);
                far[a][i] = sign / (end - start);
                let part = start - floor;
                next[a][i] = far[a][i] * if sign > 0.0 { 1.0 - part } else { part };
                step[a][i] = sign * apart[a];
            }
        }
        for i in 0..LINES {
            // (A line from the middle to itself goes nowhere.)
            on[i] &= mask(from[0][i] != to[0] || from[1][i] != to[1] || from[2][i] != to[2]);
        }
        loop {
            let mut at = [0u32; LINES];
            for i in 0..LINES {
                // SAFETY: the number of a cell in here, as `holds` has said.
                at[i] = unsafe { cell[i].to_int_unchecked::<i32>() } as u32;
            }
            let solid: [u8; LINES] = std::array::from_fn(|i| self.builds[at[i] as usize]);
            if u64::from_ne_bytes(solid) != 0 {
                for i in 0..LINES {
                    if solid[i] == 0 || on[i] == 0 {
                        continue;
                    }
                    let goes = next[0][i].min(next[1][i]).min(next[2][i]).min(1.0);
                    // Through the inside of a whole block, and not only just: that is clear at once.
                    let sure = solid[i] & FULL != 0 && came[i] > SURE && goes - came[i] > SURE && (0..3).any(|a| (from[a][i] - to[a]).abs() > 0.05);
                    if sure || self.is_hit(who, at[i], from.map(|f| f[i]), to) {
                        on[i] = 0;
                        blocked += 1;
                    }
                }
            }
            let mut any = 0;
            for i in 0..LINES {
                on[i] &= mask(next[0][i] <= 1.0) | mask(next[1][i] <= 1.0) | mask(next[2][i] <= 1.0);
                any |= on[i];
            }
            if any == 0 {
                return blocked;
            }
            for i in 0..LINES {
                let (xy, xz, yz) = (mask(next[0][i] < next[1][i]), mask(next[0][i] < next[2][i]), mask(next[1][i] < next[2][i]));
                let (x, y) = (xy & xz, !xy & yz);
                let go = [x & on[i], y & on[i], !(x | y) & on[i]];
                came[i] = f64::from_bits(next[0][i].to_bits() & go[0] | next[1][i].to_bits() & go[1] | next[2][i].to_bits() & go[2]);
                for a in 0..3 {
                    next[a][i] += f64::from_bits(far[a][i].to_bits() & go[a]);
                    cell[i] += f64::from_bits(step[a][i].to_bits() & go[a]);
                }
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn blocked_lines_wide(&self, who: &Who, from: &[[f64; LINES]; 3], on: [bool; LINES], to: [f64; 3]) -> usize {
        self.blocked_lines::<true>(who, from, on, to)
    }

    /// Whether a line meets the block in a cell.
    #[inline(never)]
    fn is_hit(&self, who: &Who, cell: u32, from: [f64; 3], to: [f64; 3]) -> bool {
        let (i, wide, deep) = (cell as i32, self.wide, self.deep);
        let at = [self.lo[0] + i % wide, self.lo[1] + i / (wide * deep), self.lo[2] + i / wide % deep];
        view::is_in_way(self.states[cell as usize], at, who, from, to)
    }
}

/// `ServerExplosion.getSeenPercent`: the share of points on the box with a clear line to the
/// centre.
pub(super) fn seen_percent<V: BlockView>(v: &V, sight: &Sight, who: &Who, center: [f64; 3], bb: &Aabb) -> f32 {
    let steps: [f64; 3] = std::array::from_fn(|a| 1.0 / ((bb.max[a] - bb.min[a]) * 2.0 + 1.0));
    if steps.iter().any(|&s| s < 0.0) {
        return 0.0;
    }
    // Nearly always nothing is in the way of anything. (The points lie within the box, or half a block
    // from its lower corner if it is smaller than that.)
    if sight.all_clear(bb.min, [bb.max[0].max(bb.min[0] + 0.5), bb.max[1], bb.max[2].max(bb.min[2] + 0.5)], center) {
        return 1.0;
    }
    let beside = |step: f64| (1.0 - (1.0 / step).floor() * step) / 2.0;
    let off = [beside(steps[0]), 0.0, beside(steps[2])];
    let place = |a: usize, part: f64| bb.min[a] + part * (bb.max[a] - bb.min[a]) + off[a];
    // Vanilla goes over them by adding up steps, to 1.0 and no further.
    let parts = |a: usize| std::iter::successors(Some(0.0), move |p| Some(p + steps[a])).take_while(|&p| p <= 1.0);
    let (mut hits, mut count) = (0, 0);
    let in_layer = parts(0).count() * parts(2).count();
    let (first, last) = (place(0, 0.0).min(place(0, 1.0)), place(0, 0.0).max(place(0, 1.0)));
    let (front, back) = (place(2, 0.0).min(place(2, 1.0)), place(2, 0.0).max(place(2, 1.0)));
    if sight.holds([first, place(1, 0.0), front], [last, place(1, 1.0), back], center) {
        let mut lines = Lines { sight, who, center, from: [[0.0; LINES]; 3], many: 0, blocked: 0 };
        for x in parts(0).map(|p| place(0, p)) {
            for y in parts(1).map(|p| place(1, p)) {
                for z in parts(2).map(|p| place(2, p)) {
                    lines.add([x, y, z]);
                    count += 1;
                }
            }
        }
        return (count - lines.done()) as f32 / count as f32;
    }
    for up in parts(1) {
        let y = place(1, up);
        count += in_layer;
        if sight.all_clear([first, y, front], [last, y, back], center) {
            hits += in_layer;
            continue;
        }
        for x in parts(0).map(|p| place(0, p)) {
            for z in parts(2).map(|p| place(2, p)) {
                hits += !view::is_blocked(v, who, [x, y, z], center, |x, y, z| sight.is_clear(x, y, z)) as usize;
            }
        }
    }
    hits as f32 / count as f32
}

/// Lines to the middle, looked at as soon as there are enough of them.
struct Lines<'a> {
    sight: &'a Sight,
    who: &'a Who<'a>,
    center: [f64; 3],
    from: [[f64; LINES]; 3],
    many: usize,
    blocked: usize,
}

impl Lines<'_> {
    #[inline]
    fn add(&mut self, from: [f64; 3]) {
        (0..3).for_each(|a| self.from[a][self.many] = from[a]);
        self.many += 1;
        if self.many == LINES {
            self.look();
        }
    }

    fn look(&mut self) {
        let on = std::array::from_fn(|i| i < self.many);
        self.many = 0;
        #[cfg(target_arch = "x86_64")]
        if is_wide() {
            // SAFETY: this processor can do it.
            self.blocked += unsafe { self.sight.blocked_lines_wide(self.who, &self.from, on, self.center) };
            return;
        }
        self.blocked += self.sight.blocked_lines::<{ cfg!(not(target_arch = "x86_64")) }>(self.who, &self.from, on, self.center);
    }

    /// How many have something in the way.
    fn done(mut self) -> usize {
        if self.many > 0 {
            for i in self.many..LINES {
                (0..3).for_each(|a| self.from[a][i] = self.center[a]);
            }
            self.look();
        }
        self.blocked
    }
}
