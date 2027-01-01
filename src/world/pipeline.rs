//! Chunk generation on worker threads, staged like vanilla's chunk pyramid:
//!
//! 1. terrain: biomes and the terrain step for one chunk (`worldgen::terrain`), no neighbours;
//! 2. features: needs the terrain of the 3x3 chunks around it and may write into all of them,
//!    so two feature steps closer than 5 chunks never run at once;
//! 3. full: once every chunk in the 5x5 around a chunk has its features, the blocks of its
//!    3x3 can no longer change. Its light is then computed exactly (light reaches 15 blocks)
//!    and it is handed to the world.
//!
//! Requests come from the world (players' view areas); workers always take the most urgent
//! runnable step, preferring the later stages so that finished chunks flow out early.
//! Players move on while chunks wait their turn: about once a second a worker calls off the
//! requests nobody is near any more, with the steps only they needed, and puts the rest in
//! order of distance to the nearest player (`Pipeline::tidy`).

use super::ChunkPos;
use super::chunk::{BLOCK_MIN_BITS, Blocks, Chunk, Inside, Packed};
use super::light::{self, LightView};
use super::region::Raw;
use super::stow::{self, Made, Small, Stowed};
use super::ticks;
use super::worldgen::biome::{BiomeId, zoom_seed};
use super::worldgen::feature::level::{Hm, facts};
use super::worldgen::layers::{Layers, Values};
use super::worldgen::sampler::{FieldSampler, keep_buffers};
use super::worldgen::far::References;
use super::worldgen::structure::beard::Beardifier;
use super::worldgen::terrain::{Generator, Proto};
use super::worldgen::zoom::Biomes;
use super::zoomed::Spot;
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::nbt::{Compound, Tag};
use crate::net::deflate::{keep_buffer, take_buffer};
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Marks a chunk that nobody made, and since when (`worldgen::own`): it is never saved.
pub const MISSING: &str = "flint:missing";

/// How often a busy pipeline looks for requests to call off (`Pipeline::tidy`).
const TIDY_EVERY: Duration = Duration::from_secs(1);
/// The same where players are only shown the chunks (`Pipeline::follow`): there are many more of
/// them, each is made sooner, and a fast player has a new row of them ahead every few ticks.
const FOLLOW_EVERY: Duration = Duration::from_millis(200);

/// From this many chunks on that lie open while they wait for their neighbours, they take as
/// little room as can be read (`Layers::slim`): that saves some 35 KB for each, and costs a tenth of
/// all the time land is made in, as every neighbour that gets its features writes to them again.
/// (A player who sets out for new land has 300 open with a view of 16 chunks, 600 with one of 34.)
const SLIM_FROM: usize = 1024;

/// Requests start out in the order they were made, behind those already ranked by distance
/// (whose priorities are far smaller).
const FIRST_SEQ: u64 = 1 << 32;

/// Added to the rank of chunks that only players in a hurry are near (`Host::others_first`). Those
/// of `FIRST_SEQ` count as such until `Pipeline::tidy` has ranked them.
const PASSED: u64 = 1 << 31;

/// The rank of steps nobody waits for (`Pipeline::make_ahead`): the workers leave them alone.
const AHEAD: u64 = 1 << 62;

/// The rank of requests away from every player: as if a player were this many chunks away.
const ALONE_DISTANCE: u64 = 5;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Stage {
    /// A terrain step is queued or running; no chunk yet.
    Pending,
    Terrain,
    /// The features step is running (so it is not queued a second time).
    Decorating,
    Featured,
    Full,
}

struct Slot {
    stage: Stage,
    /// The world chunk, once its blocks are final (or it already existed).
    chunk: Option<Arc<Mutex<Made>>>,
    /// The generated chunk while features of its 3x3 may still change it.
    proto: Option<Held>,
    /// A step is using this chunk (as its own chunk or as a neighbour it writes).
    busy: bool,
    /// Standalone light computed (done once its blocks are final).
    lit: bool,
    /// What was saved of it half made is all there is (`Pipeline::save_begun`).
    saved: bool,
    /// Nobody needed it when `Pipeline::tidy` looked last.
    idle: bool,
    /// Nobody made its land (`worldgen::own::Made::missing`).
    missing: u32,
    /// Most urgent request that needs this chunk (lower is sooner).
    prio: u64,
}

enum Job {
    /// Find which chunks a request needs and queue their steps.
    Plan(ChunkPos),
    Terrain(ChunkPos),
    Features(ChunkPos),
    Full(ChunkPos),
    /// Nothing else can run: pack a chunk that waits for its neighbours.
    Pack(ChunkPos),
}

/// A proto chunk kept between steps. Edge chunks can wait a long time for neighbours, so
/// idle workers pack them: like world chunk sections, and then compressed (`stow`), which
/// takes a fortieth of the memory.
enum Held {
    Open(Box<Proto>),
    Packed(Box<PackedProto>),
    /// As its region file has it: nobody has looked into it since it was found there.
    Filed(Raw),
}

#[derive(Clone)]
struct PackedProto {
    cx: i32,
    cz: i32,
    step: i32,
    min_y: i32,
    height: i32,
    /// The blocks of all sections, then their biomes, then the heightmaps.
    body: Small,
    post: Vec<u32>,
    /// All but the heightmaps.
    extra: super::worldgen::feature::level::Extra,
}

impl Held {
    /// (`Pipeline::proto` opens those of files too.)
    fn open(self) -> Box<Proto> {
        match self {
            Held::Open(p) => p,
            Held::Filed(_) => unreachable!("it was read"),
            Held::Packed(k) => {
                let k = *k;
                let mut p = Box::new(Proto { cx: k.cx, cz: k.cz, step: k.step, min_y: k.min_y, height: k.height, blocks: Layers::new(0, 0), biomes: Biomes::new(0, 0), post: k.post, extra: k.extra });
                let raw = k.body.unpack();
                let mut r = stow::Reader::new(&raw);
                let sections = k.height as usize / 16;
                p.blocks = Layers::from_packed(k.height, (0..sections).map(|_| r.blocks()), |v| v);
                p.biomes = match r.u32() as usize {
                    0 => Layers::from_packed(k.height, (0..sections).map(|_| r.blocks()), |v| v as BiomeId).into(),
                    n => {
                        let seed = r.u32() as i64 | (r.u32() as i64) << 32;
                        Biomes::of_cells(k.cx, k.cz, k.min_y, seed, r.take(n).to_vec())
                    }
                };
                p.extra.heights = (0..r.u32()).map(|_| std::array::from_fn(|_| r.u32() as i32)).collect();
                p
            }
        }
    }

    fn pack(p: Box<Proto>) -> Held {
        let mut p = *p;
        let mut out = take_buffer();
        p.blocks.sections().for_each(|s| stow::put_blocks(&pack_section(s, |v| v, BLOCK_MIN_BITS), &mut out));
        match p.biomes.cells() {
            Some((seed, cells)) => {
                out.extend((cells.len() as u32).to_le_bytes());
                out.extend(seed.to_le_bytes());
                out.extend_from_slice(cells);
            }
            None => {
                out.extend(0u32.to_le_bytes());
                (0..p.biomes.sections()).for_each(|s| stow::put_blocks(&p.biomes.section(s), &mut out));
            }
        }
        let heights = std::mem::take(&mut p.extra.heights);
        out.extend((heights.len() as u32).to_le_bytes());
        heights.iter().flatten().for_each(|h| out.extend(h.to_le_bytes()));
        let body = Small::new(&out);
        keep_buffer(out);
        Held::Packed(Box::new(PackedProto { cx: p.cx, cz: p.cz, step: p.step, min_y: p.min_y, height: p.height, body, post: p.post, extra: p.extra }))
    }
}

#[derive(Default)]
struct Inner {
    slots: HashMap<ChunkPos, Slot>,
    /// Chunks asked for as full chunks, by priority.
    wanted: HashMap<ChunkPos, u64>,
    /// The requests made since `tidy` last ranked them all.
    fresh: HashSet<ChunkPos>,
    /// Ready-to-run steps, ordered by (priority, position).
    terrain_q: BTreeSet<(u64, i32, i32)>,
    features_q: BTreeSet<(u64, i32, i32)>,
    full_q: BTreeSet<(u64, i32, i32)>,
    plan_q: VecDeque<(ChunkPos, u64)>,
    /// Full chunks whose slots were dropped: they count as done for their neighbours.
    full_gone: HashSet<ChunkPos>,
    /// Slots holding something unpacked that waits (candidates for `Job::Pack`).
    open: HashSet<ChunkPos>,
    /// Those of them far from everyone: packed before new terrain is made, since a busy
    /// pipeline would otherwise never get to it.
    cold: Vec<ChunkPos>,
    /// When a worker last looked for requests to call off.
    tidied: Option<Instant>,
    /// How many chunks lay open then, waiting for their neighbours.
    waiting: usize,
    /// Where players were then (a far pipeline).
    followed: Vec<super::view::View>,
    stop: bool,
    /// Threads that have not ended.
    workers: usize,
    /// Nobody needs any of this once they have.
    unneeded: bool,
    /// How often `release_memory` was asked for.
    releases: u32,
    /// The request nobody waits for (`Pipeline::make_ahead`). Once somebody does, it is one like
    /// all others, and this is None.
    ahead: Option<ChunkPos>,
    /// A far pipeline (see `Pipeline::far`).
    far: bool,
}

impl Inner {
    fn let_go(&mut self) {
        if self.unneeded && self.workers == 0 {
            *self = Inner { stop: true, far: self.far, ..Inner::default() };
        }
    }

    /// Whether a chunk has its land, waits for more and has features in it, its own or parts of
    /// a neighbour's.
    fn half_made(&self, p: ChunkPos) -> bool {
        let is = |q: ChunkPos, of: [Stage; 2]| self.slots.get(&q).is_some_and(|s| of.contains(&s.stage));
        (is(p, [Stage::Terrain, Stage::Decorating]) || is(p, [Stage::Featured; 2])) && around(p, 1).any(|q| is(q, [Stage::Decorating, Stage::Featured]))
    }
}

/// What the world has of a chunk.
pub enum Found {
    /// The chunk: it is never generated over.
    Full(Chunk),
    /// What was saved of it before it was done: made up to its terrain, or (`true`) with its
    /// own features too.
    Begun(Box<Proto>, bool),
    /// The first, not open.
    Shut(Made),
    /// The second, as the file has it: `Host::unfold` makes it what it is.
    Filed(Raw, bool),
}

/// The world the pipeline works for.
pub trait Host: Send + Sync {
    /// What already exists of a chunk (loaded or saved).
    fn existing(&self, pos: ChunkPos) -> Option<Found>;
    /// A chunk as the file had it when `existing` found it, open now. None if it is unreadable
    /// after all.
    fn unfold(&self, _pos: ChunkPos, _raw: Raw) -> Option<Found> {
        None
    }
    /// A requested chunk is finished: it becomes part of the world.
    fn deliver(&self, pos: ChunkPos, chunk: Chunk);
    /// The same for a surface chunk, stowed away too: the pipeline keeps that same piece.
    fn deliver_stowed(&self, pos: ChunkPos, chunk: Chunk, _small: Option<Stowed>) {
        self.deliver(pos, chunk);
    }
    /// The same for one that nobody waits for (`Pipeline::make_ahead`): it is put where `existing`
    /// finds it, if there is none.
    fn put_by(&self, _pos: ChunkPos, _chunk: &Chunk) {}
    /// Which requests still matter. None: every one of them, always.
    fn interest(&self) -> Option<Interest> {
        None
    }
    /// Whether something else needs the processor more than the chunks that only players in a hurry
    /// are near.
    fn others_first(&self) -> bool {
        false
    }
    /// These requests were dropped, as nothing in `interest` covered them. A host that
    /// wants one after all (someone came back meanwhile) asks `again`.
    fn called_off(&self, _gone: &[ChunkPos], _again: &mut dyn FnMut(ChunkPos)) {}
}

/// The chunks someone still wants (`Host::interest`).
#[derive(Default)]
pub struct Interest {
    /// Squares of chunks that players are being sent.
    pub views: Vec<super::view::View>,
    /// Single chunks, wherever they are.
    pub chunks: HashSet<ChunkPos>,
}

/// How far apart a scouting pipeline has chunks of different coarseness (`Pipeline::coarse`), and the
/// coarsest there are: 16 blocks to a column.
const APART: i32 = 1 << 24;
pub const COARSEST: u32 = 4;

pub struct Pipeline {
    /// Makes surface chunks (`worldgen::far`) instead of real ones: chunks for players too
    /// far away to touch them. The stages are the same but shorter: a surface chunk is done
    /// once the 3x3 around it have their features, its light is its own alone, only the
    /// structures that stand on the ground are built, and what the host no longer has is
    /// simply made again.
    pub far: bool,
    /// A far pipeline for land without a surface of its own to go by (the Nether, the End): its
    /// chunks are made like real ones, and only lit, kept and thrown away like surface chunks.
    pub whole: bool,
    /// A far pipeline: the pipeline of the real chunks. Surface chunks build the same
    /// structures (a village seen from afar is the village found on arrival) from starts
    /// of their own: building a piece can change it (a shipwreck settles on the ground of
    /// the first chunk that builds it), and what surface chunks do must never reach the
    /// real ones.
    real: Option<Arc<Pipeline>>,
    pub generator: Generator,
    /// The dimension the chunks are for.
    pub dim: super::dim::Dim,
    /// Structure starts, when the world generates structures (`generate_structures`).
    pub structures: Option<super::worldgen::structure::Store>,
    host: std::sync::OnceLock<std::sync::Weak<dyn Host>>,
    inner: Mutex<Inner>,
    work: Condvar,
    done: Condvar,
    seq: AtomicU64,
    /// Positions of chunks as they are delivered.
    pub ready: tokio::sync::broadcast::Sender<ChunkPos>,
}

#[inline]
fn key(prio: u64, p: ChunkPos) -> (u64, i32, i32) {
    (prio, p.x, p.z)
}

fn around(p: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos { x: p.x + dx, z: p.z + dz }))
}

impl Pipeline {
    /// `structures`: whether new chunks get structures (villages, temples, ...).
    #[cfg(test)]
    pub fn with_structures(generator: Generator, threads: usize, structures: bool) -> Arc<Self> {
        Self::for_dim(generator, threads, structures, super::dim::Dim::Overworld)
    }

    /// A pipeline making chunks of dimension `dim` (the generator's range must be the
    /// dimension's).
    pub fn for_dim(generator: Generator, threads: usize, structures: bool, dim: super::dim::Dim) -> Arc<Self> {
        let (ready, _) = tokio::sync::broadcast::channel(1024);
        Self::start(generator, threads, structures, dim, None, ready, false)
    }

    /// The same for chunks that are made beside those of the world (`renew.rs`): nobody but its host
    /// hears of them, and its workers give way to all others.
    pub fn aside(generator: Generator, threads: usize, structures: bool, dim: super::dim::Dim) -> Arc<Self> {
        let (ready, _) = tokio::sync::broadcast::channel(1);
        Self::start(generator, threads, structures, dim, None, ready, true)
    }

    /// A pipeline making surface chunks for the overworld. Its chunks are announced on
    /// `ready`, the channel of the pipeline that makes the real ones.
    /// `real`: the pipeline of the real chunks.
    pub fn far(generator: Generator, threads: usize, real: &Arc<Pipeline>) -> Arc<Self> {
        Self::start(generator, threads, real.structures.is_some(), super::dim::Dim::Overworld, Some(real.clone()), real.ready.clone(), false)
    }

    /// The same for somebody who is no player: nobody else hears of its chunks. Any dimension
    /// will do: land that is not seen from above is made whole. Its workers give way to all others.
    pub fn scouting(generator: Generator, threads: usize, real: &Arc<Pipeline>) -> Arc<Self> {
        let (ready, _) = tokio::sync::broadcast::channel(1);
        Self::start(generator, threads, real.structures.is_some(), real.dim, Some(real.clone()), ready, true)
    }

    /// Where a scouting pipeline has the chunks whose columns are `1 << shift` blocks apart, counted
    /// in chunks as wide: each kind far out in a place of its own, so that all of them take turns
    /// with the same workers.
    pub fn coarse(shift: u32, x: i32, z: i32) -> ChunkPos {
        ChunkPos { x: x + shift as i32 * APART, z }
    }

    /// The other way round: (shift, x, z).
    fn as_coarse(p: ChunkPos) -> (u32, i32, i32) {
        let shift = (p.x + APART / 2).div_euclid(APART);
        (shift as u32, p.x - shift * APART, p.z)
    }

    /// The structures that reach a far chunk, by the real chunks in it that have any: this
    /// pipeline's own starts, made with the real chunks' generator (which holds what placing
    /// structures needs worked out once).
    fn far_structures(&self, p: ChunkPos) -> Vec<((i32, i32), References)> {
        let (Some(real), Some(store)) = (&self.real, &self.structures) else { return Vec::new() };
        let (shift, x, z) = Self::as_coarse(p);
        store.references_in(&real.generator, x << shift, z << shift, 1 << shift)
    }

    /// The land of a far chunk, shaped around those.
    fn far_terrain(&self, p: ChunkPos) -> Proto {
        let (shift, x, z) = Self::as_coarse(p);
        let refs: References = self.far_structures(p).into_iter().flat_map(|(_, r)| r).fold(Vec::new(), |mut all: References, (which, starts)| {
            // (One start reaches many of the chunks.)
            let at = all.iter().position(|(w, _)| *w == which).unwrap_or_else(|| {
                all.push((which, Vec::new()));
                all.len() - 1
            });
            for s in starts {
                if !all[at].1.iter().any(|o| Arc::ptr_eq(o, &s)) {
                    all[at].1.push(s);
                }
            }
            all
        });
        let wide = 16 << shift;
        let beard = Beardifier::for_square(&refs, x * wide, z * wide, wide);
        let beard = beard.as_ref().map(|b| b as &dyn FieldSampler);
        if self.whole { self.generator.generate_coarse(x, z, 1 << shift, beard) } else { self.generator.generate_far_coarse(x, z, 1 << shift, beard) }
    }

    /// What stands on it, for the middle one of 3x3.
    fn far_features(&self, p: ChunkPos, protos: &mut [Box<Proto>]) {
        let refs = self.far_structures(p);
        let coarse = protos[4].step > 1;
        if coarse {
            self.generator.build_coarse(protos, &refs);
        }
        let refs = refs.first().filter(|_| !coarse).map_or(&[][..], |(_, r)| r);
        let all = protos.iter_mut().map(|b| &mut **b).collect();
        if self.whole { self.generator.decorate(all, Some(refs)) } else { self.generator.decorate_far(all, Some(refs)) }
        for p in protos {
            p.extra.never_ticks();
        }
    }

    fn start(generator: Generator, threads: usize, structures: bool, dim: super::dim::Dim, real: Option<Arc<Pipeline>>, ready: tokio::sync::broadcast::Sender<ChunkPos>, scouting: bool) -> Arc<Self> {
        let far = real.is_some();
        assert_eq!((generator.min_y, generator.height), (dim.min_y(), dim.height()), "generator range of {}", dim.key());
        let whole = far && !generator.seen_from_above();
        // Surface chunks only build what stands on the ground: nothing else needs a start.
        let structures = structures.then(|| super::worldgen::structure::Store::of_steps(if far && !whole { super::worldgen::far::FAR_STEPS } else { u32::MAX }));
        let p = Arc::new(Pipeline {
            far,
            whole,
            real,
            generator,
            dim,
            structures,
            host: std::sync::OnceLock::new(),
            inner: Mutex::new(Inner { far, workers: threads.max(1), ..Inner::default() }),
            work: Condvar::new(),
            done: Condvar::new(),
            seq: AtomicU64::new(FIRST_SEQ),
            ready,
        });
        for i in 0..threads.max(1) {
            let p = p.clone();
            let work = move || {
                if scouting {
                    crate::plugin::jobs::step_back();
                }
                p.worker()
            };
            let name = if scouting { "scout" } else if far { "fargen" } else { "worldgen" };
            std::thread::Builder::new().name(format!("{name}-{i}")).spawn(work).expect("spawn worldgen thread");
        }
        p
    }

    /// Set once, before the first request.
    pub fn set_host(&self, host: std::sync::Weak<dyn Host>) {
        let _ = self.host.set(host);
    }

    fn host(&self) -> Option<Arc<dyn Host>> {
        self.host.get()?.upgrade()
    }

    fn existing(&self, pos: ChunkPos) -> Option<Found> {
        self.host()?.existing(pos)
    }

    /// Open a chunk that is still as its file has it. (Nothing but a file that was changed by
    /// hand can be unreadable here: the host has told so of all others.)
    fn unfold(&self, pos: ChunkPos, m: &mut Made) {
        let Some(raw) = m.filed() else { return };
        *m = match self.host().and_then(|h| h.unfold(pos, raw)) {
            Some(Found::Full(c)) => Made::new(c),
            _ => Made::new(Chunk::empty_in(0, self.dim)),
        };
    }

    /// The same for one that is half made.
    fn proto(&self, pos: ChunkPos, held: Held) -> Box<Proto> {
        let Held::Filed(raw) = held else { return held.open() };
        match self.host().and_then(|h| h.unfold(pos, raw)) {
            Some(Found::Begun(p, _)) => p,
            _ => Box::new(from_chunk(&Chunk::empty_in(0, self.dim), pos.x, pos.z)),
        }
    }

    /// A chunk that others will need: small if there are many of them (`SLIM_FROM`).
    fn to_wait(&self, mut p: Box<Proto>) -> Box<Proto> {
        p.biomes.rest();
        if self.inner.lock().waiting >= SLIM_FROM {
            p.blocks.slim();
            p.biomes.slim();
        }
        p
    }

    /// Hand a finished chunk to the world, then let waiters and listeners know.
    fn deliver(&self, pos: ChunkPos, chunk: Chunk, small: Option<Stowed>) {
        let ahead = self.inner.lock().ahead == Some(pos);
        if ahead && let Some(h) = self.host() {
            h.put_by(pos, &chunk);
            let mut g = self.inner.lock();
            if g.ahead == Some(pos) {
                g.ahead = None;
                g.wanted.remove(&pos);
                return;
            }
            // (Somebody asked for it meanwhile, or it was given up.)
            if !g.wanted.contains_key(&pos) {
                return;
            }
        }
        // (A surface chunk can be thrown away and asked for again as soon as the host has it: that
        // is a new request, which stays.)
        if self.far {
            self.inner.lock().wanted.remove(&pos);
        }
        if let Some(h) = self.host() {
            if self.far { h.deliver_stowed(pos, chunk, small) } else { h.deliver(pos, chunk) }
        }
        if !self.far {
            self.inner.lock().wanted.remove(&pos);
        }
        self.done.notify_all();
        let _ = self.ready.send(pos);
    }

    pub fn stop(&self) {
        self.inner.lock().stop = true;
        self.work.notify_all();
    }

    /// `stop`, and what was made so far is not needed any more.
    pub fn let_go(&self) {
        self.stop();
        let mut g = self.inner.lock();
        g.unneeded = true;
        g.let_go();
    }

    /// Ask for a full chunk (nothing happens if it was asked for already).
    pub fn request(&self, pos: ChunkPos) {
        self.ask(pos, None);
    }

    /// `request` for a chunk so far from the nearest player (squared): among the others by that.
    pub fn request_at(&self, pos: ChunkPos, distance: u64) {
        self.ask(pos, Some(1 + distance));
    }

    fn ask(&self, pos: ChunkPos, prio: Option<u64>) {
        let mut finished = false;
        let mut g = self.inner.lock();
        if g.ahead == Some(pos) {
            // From now on somebody waits for it: planned once more, its steps are the workers'.
            g.ahead = None;
            g.full_q.remove(&key(AHEAD, pos));
            // (Not if it is made already. Whoever is about to hand it over does, and the host may
            // not have it yet: looked for there, it would be made once more.)
            finished = g.full_gone.contains(&pos) || g.slots.get(&pos).is_some_and(|s| s.stage == Stage::Full);
        } else if g.wanted.contains_key(&pos) {
            return;
        }
        let prio = prio.unwrap_or_else(|| self.seq.fetch_add(1, Ordering::Relaxed));
        g.wanted.insert(pos, prio);
        if !g.far {
            g.fresh.insert(pos);
        }
        if !finished {
            g.plan_q.push_back((pos, prio));
        }
        drop(g);
        self.work.notify_all();
    }

    /// Make a chunk that nobody asked for, on the calling thread and as long as `go_on` says so
    /// before each step. The workers do nothing for it, unless somebody asks for the same chunk
    /// meanwhile. (`Host::put_by` gets it.) False: it was given up. Only for one thread at a time.
    pub fn make_ahead(&self, pos: ChunkPos, go_on: impl Fn() -> bool) -> bool {
        {
            let mut g = self.inner.lock();
            if g.stop || g.wanted.contains_key(&pos) {
                return false;
            }
            g.wanted.insert(pos, AHEAD);
            g.ahead = Some(pos);
        }
        self.run(Job::Plan(pos));
        loop {
            let go = go_on();
            let mut g = self.inner.lock();
            if g.ahead != Some(pos) {
                return true;
            }
            if g.stop || !go {
                g.ahead = None;
                g.wanted.remove(&pos);
                g.full_q.remove(&key(AHEAD, pos));
                return false;
            }
            match Self::next_step(&mut g, AHEAD..u64::MAX) {
                Some(job) => {
                    drop(g);
                    self.run(job);
                }
                // (A worker has one of the chunks it needs.)
                None => drop(self.work.wait_for(&mut g, Duration::from_millis(20))),
            }
        }
    }

    /// Whether the workers were told to end.
    pub fn stopped(&self) -> bool {
        self.inner.lock().stop
    }

    /// Someone is blocked on this requested chunk (the simulation): move it, and every step
    /// it depends on, ahead of everything else in the queues.
    pub fn expedite(&self, pos: ChunkPos) {
        let mut g = self.inner.lock();
        let Some(&old) = g.wanted.get(&pos) else { return };
        if old == 0 {
            return;
        }
        g.wanted.insert(pos, 0);
        if let Some(i) = g.plan_q.iter().position(|e| e.0 == pos) {
            g.plan_q.remove(i);
            g.plan_q.push_front((pos, 0));
        } else {
            for q in around(pos, 3) {
                let Some(s) = g.slots.get_mut(&q) else { continue };
                if s.prio == 0 {
                    continue;
                }
                let was = s.prio;
                s.prio = 0;
                if g.terrain_q.remove(&key(was, q)) {
                    g.terrain_q.insert(key(0, q));
                }
                if g.features_q.remove(&key(was, q)) {
                    g.features_q.insert(key(0, q));
                }
            }
            if g.full_q.remove(&key(old, pos)) {
                g.full_q.insert(key(0, pos));
            }
        }
        drop(g);
        self.work.notify_all();
    }

    /// Have the workers give back to the system what was freed of the memory they asked for
    /// (busy ones do when they are through).
    pub fn release_memory(&self) {
        self.inner.lock().releases += 1;
        self.work.notify_all();
    }

    /// Wait until a requested chunk has been delivered.
    pub fn wait_ready(&self, pos: ChunkPos) {
        let mut g = self.inner.lock();
        // (One that is made ahead by now was handed over before that.)
        while g.wanted.contains_key(&pos) && g.ahead != Some(pos) {
            self.done.wait(&mut g);
        }
    }

    /// Whether a request for this chunk is outstanding.
    #[cfg(test)]
    pub fn is_wanted(&self, pos: ChunkPos) -> bool {
        self.inner.lock().wanted.contains_key(&pos)
    }

    /// The chunks a request still lacks: the 7x7 around it (terrain for the features of
    /// its 5x5). Placeholders are inserted busy so nothing uses them while they are looked up.
    fn missing(&self, g: &mut Inner, pos: ChunkPos, prio: u64) -> Vec<ChunkPos> {
        let mut out = Vec::new();
        if !self.far {
            self.look_again(g, pos);
        }
        for q in around(pos, if self.far { 2 } else { 3 }) {
            // A surface chunk dropped here may be gone from the host too: look again.
            if g.full_gone.contains(&q) && !(self.far && g.full_gone.remove(&q)) {
                continue;
            }
            match g.slots.get_mut(&q) {
                None => {
                    g.slots.insert(q, Slot { stage: Stage::Pending, chunk: None, proto: None, busy: true, lit: false, saved: false, idle: false, missing: 0, prio });
                    out.push(q);
                }
                Some(s) if s.prio > prio => {
                    let old = s.prio;
                    s.prio = prio;
                    if g.terrain_q.remove(&key(old, q)) {
                        g.terrain_q.insert(key(prio, q));
                    }
                    if g.features_q.remove(&key(old, q)) {
                        g.features_q.insert(key(prio, q));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Full chunks were dropped when all around them were full too. Where that is no longer so (the
    /// host lost one, or it is begun anew), those around `pos` are needed once more, and may be
    /// lost themselves: they are looked up again.
    fn look_again(&self, g: &mut Inner, pos: ChunkPos) {
        let mut found = true;
        while std::mem::take(&mut found) {
            for q in around(pos, 3) {
                let whole = |g: &Inner| around(q, 1).all(|r| g.full_gone.contains(&r) || g.slots.get(&r).is_some_and(|s| s.stage == Stage::Full));
                if g.full_gone.contains(&q) && !whole(g) {
                    g.full_gone.remove(&q);
                    self.plan_again(g, q, pos);
                    found = true;
                }
            }
        }
    }

    /// Requests that counted on what was there of `q` are planned again, but for that of `pos`,
    /// which is being planned.
    fn plan_again(&self, g: &mut Inner, q: ChunkPos, pos: ChunkPos) {
        for r in around(q, 3).filter(|r| *r != pos) {
            if let Some(&prio) = g.wanted.get(&r)
                && !g.plan_q.contains(&(r, prio))
            {
                g.plan_q.push_back((r, prio));
            }
        }
    }

    /// Forget the chunks around `pos` that nobody made, if somebody may make them now: a plugin
    /// was loaded since (`worldgen::own`). They are begun anew, and requests that count on them
    /// are planned again. False: a step is using one of them, so not all of it could be done.
    fn begin_anew(&self, g: &mut Inner, pos: ChunkPos) -> bool {
        let now = super::worldgen::own::loaded();
        let mut all = true;
        for q in around(pos, 3) {
            let Some(s) = g.slots.get(&q).filter(|s| s.missing != 0 && s.missing != now) else { continue };
            if s.busy {
                all = false;
                continue;
            }
            let prio = s.prio;
            g.slots.remove(&q);
            g.open.remove(&q);
            g.features_q.remove(&key(prio, q));
            if let Some(&prio) = g.wanted.get(&q) {
                g.full_q.remove(&key(prio, q));
            }
            self.plan_again(g, q, pos);
        }
        all
    }

    /// Finish planning once the missing chunks were looked up. Returns the chunk itself if
    /// it is already full, for delivery.
    fn plan(&self, g: &mut Inner, pos: ChunkPos, prio: u64, found: Vec<(ChunkPos, Option<Found>)>) -> Option<Arc<Mutex<Made>>> {
        let mut existing = Vec::new();
        for (q, c) in found {
            let s = g.slots.get_mut(&q).unwrap();
            s.busy = false;
            match c {
                Some(Found::Full(c)) => {
                    existing.push(q);
                    s.stage = Stage::Full;
                    s.lit = true;
                    s.missing = c.extra.see().int(MISSING).unwrap_or(0) as u32;
                    s.chunk = Some(Arc::new(Mutex::new(Made::new(c))));
                    g.open.insert(q);
                }
                Some(Found::Shut(c)) => {
                    existing.push(q);
                    s.stage = Stage::Full;
                    s.lit = true;
                    s.chunk = Some(Arc::new(Mutex::new(c)));
                }
                Some(Found::Filed(raw, featured)) => {
                    existing.push(q);
                    s.stage = if featured { Stage::Featured } else { Stage::Terrain };
                    s.proto = Some(Held::Filed(raw));
                    s.saved = true;
                }
                Some(Found::Begun(p, featured)) => {
                    existing.push(q);
                    s.stage = if featured { Stage::Featured } else { Stage::Terrain };
                    s.proto = Some(Held::Open(p));
                    s.saved = true;
                    g.open.insert(q);
                }
                None => {
                    g.terrain_q.insert(key(s.prio.min(prio), q));
                }
            }
        }
        if g.slots.get(&pos).is_some_and(|s| s.stage == Stage::Full) {
            // Already a full chunk (it existed, or was generated before): hand it over.
            let c = g.slots[&pos].chunk.clone().unwrap();
            g.open.insert(pos);
            self.found_full(g, pos, &existing);
            return Some(c);
        }
        // (It was whole already, and has been let go since it was looked for: meanwhile the last chunk
        // beside it became whole too, see `collect`. Planned once more, it is found in the world.)
        if !g.slots.contains_key(&pos)
            && let Some(&prio) = g.wanted.get(&pos)
        {
            g.plan_q.push_back((pos, prio));
        }
        for p in around(pos, 2) {
            self.check_features(g, p);
        }
        self.check_full(g, pos);
        self.found_full(g, pos, &existing);
        None
    }

    /// These chunks turned out to exist: the steps around them that other requests wait for
    /// may be able to run now (those requests were planned while the lookup was going on).
    /// One that is wanted itself is handed over: `pos` is by whoever plans it, others are
    /// planned again for that.
    fn found_full(&self, g: &mut Inner, pos: ChunkPos, existing: &[ChunkPos]) {
        for &q in existing {
            if q != pos
                && g.slots.get(&q).is_some_and(|s| s.stage == Stage::Full)
                && let Some(&prio) = g.wanted.get(&q)
            {
                g.plan_q.push_back((q, prio));
            }
            around(q, 1).for_each(|p| self.check_features(g, p));
            around(q, 2).for_each(|p| self.check_full(g, p));
        }
    }

    fn done_enough(g: &Inner, q: ChunkPos, stage: Stage) -> bool {
        g.full_gone.contains(&q) || g.slots.get(&q).is_some_and(|s| s.stage >= stage)
    }

    /// Queue the features step of `p` if all its 3x3 have terrain.
    fn check_features(&self, g: &mut Inner, p: ChunkPos) {
        let Some(s) = g.slots.get(&p) else { return };
        if s.stage != Stage::Terrain {
            return;
        }
        let prio = s.prio;
        if around(p, 1).all(|q| Self::done_enough(g, q, Stage::Terrain)) {
            g.features_q.insert(key(prio, p));
        }
    }

    /// Queue the full step of a wanted chunk once its 5x5 have features.
    fn check_full(&self, g: &mut Inner, pos: ChunkPos) {
        let Some(&prio) = g.wanted.get(&pos) else { return };
        if g.slots.get(&pos).is_none_or(|s| s.stage == Stage::Full) {
            return;
        }
        if around(pos, if g.far { 1 } else { 2 }).all(|q| Self::done_enough(g, q, Stage::Featured)) {
            g.full_q.insert(key(prio, pos));
        }
    }

    /// The most urgent step that can run now, marking the chunks it uses busy.
    /// `held`: but for chunks that only players in a hurry are near.
    fn next_job(g: &mut Inner, held: bool) -> Option<Job> {
        if let Some((p, _)) = g.plan_q.pop_front() {
            return Some(Job::Plan(p));
        }
        if let Some(j) = Self::next_step(g, 0..if held { PASSED } else { AHEAD }) {
            return Some(j);
        }
        // (What is made ahead goes on with the chunks that lie open.)
        if held || g.ahead.is_some() {
            return None;
        }
        while let Some(&p) = g.open.iter().next() {
            g.open.remove(&p);
            if let Some(j) = Self::pack_job(g, p) {
                return Some(j);
            }
        }
        None
    }

    /// The same of those with a rank.
    fn next_step(g: &mut Inner, ranks: std::ops::Range<u64>) -> Option<Job> {
        let ranks = (ranks.start, i32::MIN, i32::MIN)..(ranks.end, i32::MIN, i32::MIN);
        // A step was queued when the chunks it needs had got far enough. Chunks may be forgotten
        // and begun anew since (`trim`, or a host that lost one): then the step waits for them
        // again.
        let ready = |g: &Inner, p: ChunkPos, r: i32, stage: Stage| around(p, r).all(|q| g.slots.get(&q).is_some_and(|s| !s.busy && s.stage >= stage));
        let take = |g: &mut Inner, which: u8| -> Option<ChunkPos> {
            let q = match which {
                0 => &g.full_q,
                1 => &g.features_q,
                _ => &g.terrain_q,
            };
            let found = q.range(ranks.clone()).copied().find(|&(_, x, z)| {
                let p = ChunkPos { x, z };
                match which {
                    0 if g.far => ready(g, p, 0, Stage::Featured),
                    0 => ready(g, p, 1, Stage::Featured),
                    1 => ready(g, p, 1, Stage::Terrain),
                    _ => true,
                }
            })?;
            match which {
                0 => g.full_q.remove(&found),
                1 => g.features_q.remove(&found),
                _ => g.terrain_q.remove(&found),
            };
            Some(ChunkPos { x: found.1, z: found.2 })
        };
        if let Some(p) = take(g, 0) {
            around(p, if g.far { 0 } else { 1 }).for_each(|q| g.slots.get_mut(&q).unwrap().busy = true);
            return Some(Job::Full(p));
        }
        if let Some(p) = take(g, 1) {
            around(p, 1).for_each(|q| g.slots.get_mut(&q).unwrap().busy = true);
            g.slots.get_mut(&p).unwrap().stage = Stage::Decorating;
            return Some(Job::Features(p));
        }
        while ranks.start.0 == 0
            && let Some(p) = g.cold.pop()
        {
            if let Some(j) = Self::pack_job(g, p) {
                return Some(j);
            }
        }
        let p = take(g, 2)?;
        g.slots.get_mut(&p).unwrap().busy = true;
        Some(Job::Terrain(p))
    }

    fn pack_job(g: &mut Inner, p: ChunkPos) -> Option<Job> {
        let s = g.slots.get_mut(&p).filter(|s| !s.busy && (matches!(s.proto, Some(Held::Open(_))) || s.chunk.as_ref().is_some_and(|c| c.lock().is_open())))?;
        s.busy = true;
        Some(Job::Pack(p))
    }

    /// The world chunk of a generated chunk whose blocks are final.
    fn world_chunk(&self, q: ChunkPos, proto: &Proto) -> Chunk {
        let mut c = to_chunk(proto, self.dim);
        // (A surface chunk is never saved: it needs no record of them.)
        if let (Some(st), false, true) = (&self.structures, self.far, c.extra.see().get("structures").is_none()) {
            c.extra.open().insert("structures", Tag::Compound(st.chunk_tag(&self.generator, q.x, q.z)));
        }
        c
    }

    /// Where a chunk is, for its biomes (`Chunk::settle`). (What is seen from afar has a biome for
    /// several blocks.)
    fn spot(&self, p: ChunkPos) -> Option<Spot> {
        (!self.far).then(|| Spot { seed: zoom_seed(self.generator.seed), cx: p.x, cz: p.z })
    }

    /// Whether chunks that only players in a hurry are near have to wait.
    fn held(&self) -> bool {
        !self.far && self.host().is_some_and(|h| h.others_first())
    }

    fn worker(self: Arc<Self>) {
        let mut worked = false;
        let mut releases = 0;
        keep_buffers(true);
        loop {
            let mut held = self.held();
            let job = {
                let mut g = self.inner.lock();
                loop {
                    if g.stop {
                        g.workers -= 1;
                        g.let_go();
                        return;
                    }
                    if !g.wanted.is_empty() && g.tidied.is_none_or(|t| t.elapsed() >= if self.far || held { FOLLOW_EVERY } else { TIDY_EVERY }) {
                        g.tidied = Some(Instant::now());
                        g.waiting = g.slots.values().filter(|s| matches!(s.proto, Some(Held::Open(_)))).count();
                        parking_lot::MutexGuard::unlocked(&mut g, || if self.far { self.follow() } else { self.tidy() });
                        continue;
                    }
                    if let Some(j) = Self::next_job(&mut g, held) {
                        break j;
                    }
                    if held {
                        self.work.wait_for(&mut g, Duration::from_millis(20));
                        held = parking_lot::MutexGuard::unlocked(&mut g, || self.held());
                        continue;
                    }
                    if worked || g.releases != releases {
                        // Going idle after a burst: give the memory it freed back.
                        worked = false;
                        releases = g.releases;
                        parking_lot::MutexGuard::unlocked(&mut g, || {
                            keep_buffers(true); // new ones: the old go
                            crate::memory::give_up_pages();
                        });
                        continue;
                    }
                    self.work.wait(&mut g);
                }
            };
            worked = true;
            crate::memory::again(|| self.run(job));
        }
    }

    /// One step.
    fn run(&self, job: Job) {
        match job {
            Job::Plan(pos) => {
                // (Its rank may be another by now, or the request was called off: `trim`.)
                let Some(prio) = self.inner.lock().wanted.get(&pos).copied() else { return };
                // Generated before and dropped here: the world has it (memory or disk).
                if self.inner.lock().full_gone.contains(&pos) {
                    match self.existing(pos) {
                        Some(Found::Full(c)) => self.deliver(pos, c, None),
                        _ => {
                            let mut g = self.inner.lock();
                            g.full_gone.remove(&pos);
                            self.plan_again(&mut g, pos, pos);
                            g.plan_q.push_back((pos, prio));
                        }
                    }
                    self.work.notify_all();
                    return;
                }
                let missing = {
                    let mut g = self.inner.lock();
                    if self.generator.own.is_some() && !self.begin_anew(&mut g, pos) {
                        // (It takes some milliseconds.)
                        g.plan_q.push_back((pos, prio));
                        self.work.wait_for(&mut g, Duration::from_millis(5));
                        return;
                    }
                    self.missing(&mut g, pos, prio)
                };
                let found: Vec<(ChunkPos, Option<Found>)> = missing
                    .into_iter()
                    .map(|q| match self.existing(q) {
                        // (The world may want it because it could not read it: then it is made anew.)
                        Some(Found::Shut(mut m)) if q == pos => match m.filed() {
                            Some(raw) => (q, self.host().and_then(|h| h.unfold(q, raw))),
                            None => (q, Some(Found::Shut(m))),
                        },
                        Some(Found::Filed(raw, _)) if q == pos => (q, self.host().and_then(|h| h.unfold(q, raw))),
                        found => (q, found),
                    })
                    .collect();
                let full = {
                    let mut g = self.inner.lock();
                    self.plan(&mut g, pos, prio, found)
                };
                if let Some(c) = full {
                    let mut c = {
                        let mut c = c.lock();
                        self.unfold(pos, &mut c);
                        c.copy()
                    };
                    c.settle(self.spot(pos));
                    self.deliver(pos, c, None);
                }
            }
            Job::Terrain(p) => {
                // terrain shaped around the structures that reach this chunk
                let proto = if self.far {
                    Box::new(self.far_terrain(p))
                } else {
                    let beard = self.structures.as_ref().and_then(|st| Beardifier::for_chunk(&st.references(&self.generator, p.x, p.z), p.x, p.z));
                    Box::new(self.generator.generate_shaped(p.x, p.z, beard.as_ref().map(|b| b as &dyn FieldSampler)))
                };
                let proto = self.to_wait(proto);
                let mut g = self.inner.lock();
                let s = g.slots.get_mut(&p).unwrap();
                if proto.extra.missing != 0 && proto.extra.missing != super::worldgen::own::loaded() {
                    // Somebody who may make it has come meanwhile.
                    s.busy = false;
                    let prio = s.prio;
                    g.terrain_q.insert(key(prio, p));
                    return;
                }
                s.missing = proto.extra.missing;
                s.proto = Some(Held::Open(proto));
                s.stage = Stage::Terrain;
                s.busy = false;
                g.open.insert(p);
                for q in around(p, 1) {
                    self.check_features(&mut g, q);
                }
            }
            Job::Features(p) => {
                // The 3x3 are busy, so their protos are this step's alone. A neighbour that
                // was already a full chunk is read from a copy: features never change it.
                let taken: Vec<(Option<Held>, Option<Arc<Mutex<Made>>>)> = {
                    let mut g = self.inner.lock();
                    around(p, 1)
                        .map(|q| {
                            let s = g.slots.get_mut(&q).unwrap();
                            (s.proto.take(), s.chunk.clone())
                        })
                        .collect()
                };
                let mut protos: Vec<Box<Proto>> = taken
                    .into_iter()
                    .zip(around(p, 1))
                    .map(|((proto, chunk), q)| match proto {
                        Some(h) => self.proto(q, h),
                        None => {
                            let chunk = chunk.expect("neighbour has terrain");
                            let mut chunk = chunk.lock();
                            self.unfold(q, &mut chunk);
                            let (shift, x, z) = if self.far { Self::as_coarse(q) } else { (0, q.x, q.z) };
                            let mut p = Box::new(from_chunk(chunk.open(), x, z));
                            p.step = 1 << shift;
                            p
                        }
                    })
                    .collect();
                if self.far {
                    self.far_features(p, &mut protos);
                } else {
                    let refs = self.structures.as_ref().map(|st| st.references(&self.generator, p.x, p.z));
                    self.generator.decorate(protos.iter_mut().map(|b| &mut **b).collect(), refs.as_deref());
                }
                // Chunks whose 3x3 have all had their features can no longer change: they
                // become world chunks (and stay busy until then).
                let (mut finals, mut waiting) = (Vec::new(), Vec::new());
                {
                    let mut g = self.inner.lock();
                    g.slots.get_mut(&p).unwrap().stage = Stage::Featured;
                    for (q, proto) in around(p, 1).zip(protos) {
                        // (Or as good as full, beside one that was begun anew.)
                        if g.slots[&q].stage == Stage::Full || g.slots[&q].chunk.is_some() {
                            g.slots.get_mut(&q).unwrap().busy = false;
                            g.open.insert(q);
                        } else if around(q, 1).all(|r| Self::done_enough(&g, r, Stage::Featured)) {
                            finals.push((q, proto));
                        } else {
                            waiting.push((q, proto));
                        }
                    }
                }
                let waiting: Vec<_> = waiting.into_iter().map(|(q, proto)| (q, self.to_wait(proto))).collect();
                let chunks: Vec<(ChunkPos, Chunk)> = finals
                    .into_iter()
                    .map(|(q, proto)| (q, self.world_chunk(q, &proto)))
                    .collect();
                // (`open` may still name them: `Job::Pack` skips slots without a proto.)
                let mut g = self.inner.lock();
                for (q, proto) in waiting {
                    let s = g.slots.get_mut(&q).unwrap();
                    s.proto = Some(Held::Open(proto));
                    s.busy = false;
                    s.saved = false;
                    g.open.insert(q);
                }
                for (q, chunk) in chunks {
                    let s = g.slots.get_mut(&q).unwrap();
                    s.chunk = Some(Arc::new(Mutex::new(Made::new(chunk))));
                    s.busy = false;
                    s.saved = false;
                    g.open.insert(q);
                }
                let wanted: Vec<ChunkPos> = around(p, 2).filter(|q| g.wanted.contains_key(q)).collect();
                for q in wanted {
                    self.check_full(&mut g, q);
                }
            }
            Job::Pack(p) => {
                let (proto, chunk) = {
                    let mut g = self.inner.lock();
                    let s = g.slots.get_mut(&p).unwrap();
                    (s.proto.take(), s.chunk.clone())
                };
                let held = proto.map(|h| match h {
                    Held::Open(proto) => Held::pack(proto),
                    packed => packed,
                });
                if let Some(c) = chunk {
                    c.lock().stow();
                }
                let mut g = self.inner.lock();
                let s = g.slots.get_mut(&p).unwrap();
                s.proto = held;
                s.busy = false;
            }
            Job::Full(p) if self.far => {
                // A surface chunk's light is worked out within the chunk alone.
                let (chunk, lit) = {
                    let mut g = self.inner.lock();
                    let s = g.slots.get_mut(&p).unwrap();
                    if s.chunk.is_none() {
                        let proto = s.proto.take().expect("a featured chunk").open();
                        s.chunk = Some(Arc::new(Mutex::new(Made::new(to_chunk(&proto, self.dim)))));
                    }
                    (s.chunk.clone().unwrap(), s.lit)
                };
                let (finished, small) = {
                    let mut held = chunk.lock();
                    let c = held.open();
                    if !lit {
                        // Nothing in a surface chunk ever ticks or is saved: the
                        // ticks and post-processing marks of generation are dropped.
                        // (Its heightmaps are `to_chunk`'s: nothing changed it since.)
                        c.extra = Default::default();
                        c.fresh = None;
                        light::relight_chunk_standalone(c);
                        for l in c.sky.iter_mut().chain(c.block_light.iter_mut()) {
                            l.normalize();
                        }
                    }
                    // The chunks beside it hardly need it any more, whoever it is for soon has it
                    // packed: it is stowed away once, for all.
                    match Stowed::pack(c) {
                        Some(s) => match std::mem::replace(&mut *held, Made::Stowed(s.clone())) {
                            Made::Open(c) => (*c, Some(s)),
                            _ => unreachable!("it was opened"),
                        },
                        None => (c.clone(), None),
                    }
                };
                let mut g = self.inner.lock();
                let s = g.slots.get_mut(&p).unwrap();
                s.busy = false;
                s.lit = true;
                s.stage = Stage::Full;
                let wanted = g.wanted.contains_key(&p);
                Self::collect(&mut g, p);
                drop(g);
                if wanted {
                    self.deliver(p, finished, small);
                }
            }
            Job::Full(p) => {
                // Usually the last features step around a chunk made its world chunk. Not
                // if that neighbour had its features already and was looked up only later
                // (a finished chunk read back): then it is made here.
                let protos: Vec<(ChunkPos, Held)> = {
                    let mut g = self.inner.lock();
                    around(p, 1)
                        .filter_map(|q| {
                            let s = g.slots.get_mut(&q).unwrap();
                            if s.chunk.is_some() { None } else { Some((q, s.proto.take().expect("a featured chunk"))) }
                        })
                        .collect()
                };
                for (q, proto) in protos {
                    let c = self.world_chunk(q, &self.proto(q, proto));
                    self.inner.lock().slots.get_mut(&q).unwrap().chunk = Some(Arc::new(Mutex::new(Made::new(c))));
                }
                let (chunks, unlit): (Vec<Arc<Mutex<Made>>>, Vec<bool>) = {
                    let g = self.inner.lock();
                    around(p, 1).map(|q| (g.slots[&q].chunk.clone().unwrap(), !g.slots[&q].lit)).unzip()
                };
                let finished = {
                    let mut guards: Vec<_> = chunks.iter().map(|c| c.lock()).collect();
                    guards.iter_mut().zip(around(p, 1)).for_each(|(c, q)| self.unfold(q, c));
                    for (gd, unlit) in guards.iter_mut().zip(&unlit) {
                        if *unlit {
                            let gd = gd.open();
                            gd.recompute_heightmaps();
                            light::relight_chunk_standalone(gd);
                        }
                    }
                    let mut area = Area { cx: p.x, cz: p.z, chunks: guards.iter_mut().map(|g| g.open()).collect() };
                    light::relight_borders(&mut area);
                    let c = &mut *area.chunks[4];
                    for l in c.sky.iter_mut().chain(c.block_light.iter_mut()) {
                        l.normalize();
                    }
                    // Its blocks are what they will be, for the players as for the neighbours
                    // that still need it: made small here, it is copied, stowed away and kept
                    // in a third of the memory.
                    c.settle(self.spot(p));
                    c.clone()
                };
                let mut g = self.inner.lock();
                for (q, unlit) in around(p, 1).zip(unlit) {
                    let s = g.slots.get_mut(&q).unwrap();
                    s.busy = false;
                    s.lit |= unlit;
                    g.open.insert(q);
                }
                g.slots.get_mut(&p).unwrap().stage = Stage::Full;
                let wanted = g.wanted.contains_key(&p);
                Self::collect(&mut g, p);
                drop(g);
                if wanted {
                    self.deliver(p, finished, None);
                }
            }
        }
        self.work.notify_all();
    }

    /// Drop chunks nothing will read again: full chunks whose 3x3 are all full.
    fn collect(g: &mut Inner, p: ChunkPos) {
        for q in around(p, 1) {
            let done = around(q, 1).all(|r| g.full_gone.contains(&r) || g.slots.get(&r).is_some_and(|s| s.stage == Stage::Full && !s.busy));
            if done && g.slots.remove(&q).is_some() {
                g.full_gone.insert(q);
            }
        }
    }

    /// Forget everything about chunks that `keep` does not name: what was made of them so
    /// far and the requests for them, which are returned (they will never be delivered).
    /// Chunks a step is working on stay. Only for a far pipeline, whose chunks can always
    /// be made again.
    pub fn trim(&self, keep: impl Fn(ChunkPos) -> bool) -> Vec<ChunkPos> {
        assert!(self.far, "only surface chunks can be made again");
        let mut g = self.inner.lock();
        let g = &mut *g;
        // A step in progress holds its chunks busy and expects them there when it ends;
        // the chunks next to a busy one stay too, so that step's results still fit.
        let busy: HashSet<ChunkPos> = g.slots.iter().filter(|(_, s)| s.busy).flat_map(|(p, _)| around(*p, 1)).collect();
        let drop_it = |p: ChunkPos| !keep(p) && !busy.contains(&p);
        g.slots.retain(|p, _| !drop_it(*p));
        g.full_gone.retain(|p| !drop_it(*p));
        g.open.retain(|p| !drop_it(*p));
        for q in [&mut g.terrain_q, &mut g.features_q, &mut g.full_q] {
            q.retain(|&(_, x, z)| !drop_it(ChunkPos { x, z }));
        }
        let mut gone = Vec::new();
        g.wanted.retain(|p, _| {
            let out = !keep(*p);
            if out {
                gone.push(*p);
            }
            !out
        });
        g.plan_q.retain(|(p, _)| keep(*p));
        if let Some(s) = &self.structures {
            s.trim(|x, z| (0..=COARSEST).any(|shift| keep(Self::coarse(shift, x >> shift, z >> shift))));
        }
        // Steps that were waiting for a chunk that is gone now: ask again.
        let planned: HashSet<ChunkPos> = g.plan_q.iter().map(|e| e.0).collect();
        let again: Vec<(ChunkPos, u64)> = g.wanted.iter().map(|(p, prio)| (*p, *prio)).filter(|(p, _)| !planned.contains(p)).collect();
        g.plan_q.extend(again);
        drop(busy);
        self.work.notify_all();
        self.done.notify_all();
        gone
    }

    /// Call off the requests nobody is interested in any more (players flew past them, left
    /// or changed dimension) and forget what was only there for them. For a pipeline of real
    /// chunks, where what features already wrote to must stay: making such a chunk again
    /// would lose the parts its neighbours put into it, or build its own parts in them twice.
    /// So only untouched terrain and steps not begun are dropped, and finished chunks, which
    /// the world has. The rest (the rim of what was made) waits, packed, until it is saved as
    /// it is (`save_begun`): from then on it comes back from there.
    pub fn tidy(&self) {
        if self.far {
            return;
        }
        let Some(host) = self.host() else { return };
        // Requests made from here on may be missing from the answer: they stay.
        self.inner.lock().fresh.clear();
        let Some(interest) = host.interest() else { return };
        let viewed = |p: ChunkPos, extra: i32| interest.views.iter().any(|v| v.has(p, extra));
        // How soon a chunk's steps should run: the nearest to a player first (0 is kept for
        // what the simulation waits for).
        let rank = |p: ChunkPos| {
            let d = interest.views.iter().filter(|v| v.has(p, 3)).map(|v| v.distance(p) + if v.hurries() { PASSED } else { 0 }).min();
            1 + d.unwrap_or(ALONE_DISTANCE * ALONE_DISTANCE)
        };
        let mut gone = Vec::new();
        {
            let mut g = self.inner.lock();
            let g = &mut *g;
            // Kept requests outside every view, and the steps they need (see `missing`).
            let mut alone: HashMap<ChunkPos, i32> = HashMap::new();
            let mut urgent: HashSet<ChunkPos> = HashSet::new();
            let (slots, fresh, ahead) = (&g.slots, &g.fresh, g.ahead);
            g.wanted.retain(|&p, prio| {
                if ahead == Some(p) {
                    return true;
                }
                let waited_for = *prio == 0;
                if waited_for {
                    urgent.extend(around(p, 3));
                } else {
                    *prio = rank(p);
                }
                if viewed(p, 0) {
                    return true;
                }
                // Busy or full: about to be handed over.
                let keep = waited_for || fresh.contains(&p) || interest.chunks.contains(&p) || slots.get(&p).is_some_and(|s| s.busy || s.stage == Stage::Full);
                if keep {
                    for q in around(p, 3) {
                        let d = (q.x - p.x).abs().max((q.z - p.z).abs());
                        alone.entry(q).and_modify(|e| *e = d.min(*e)).or_insert(d);
                    }
                } else {
                    gone.push(p);
                }
                keep
            });
            let waited_for = |p: ChunkPos, r: i32| viewed(p, r) || alone.get(&p).is_some_and(|&d| d <= r);
            let needed = |p: ChunkPos, r: i32| waited_for(p, r) || ahead.is_some_and(|a| (a.x - p.x).abs().max((a.z - p.z).abs()) <= r);
            let mut drop_them = Vec::new();
            let mut idle = HashSet::new();
            // Untouched terrain is known by having no such neighbours: what they did to it has to
            // be saved before they go.
            let parts_saved = |p: ChunkPos| around(p, 1).all(|q| g.slots.get(&q).is_none_or(|n| n.stage > Stage::Terrain || n.saved && !n.busy));
            for (&p, s) in &g.slots {
                if s.busy || needed(p, 3) {
                    continue;
                }
                idle.insert(p);
                let out = match s.stage {
                    Stage::Pending => true,
                    Stage::Terrain => s.saved || !around(p, 1).any(|q| g.slots.get(&q).is_some_and(|n| matches!(n.stage, Stage::Decorating | Stage::Featured))),
                    Stage::Decorating | Stage::Featured => s.saved && parts_saved(p),
                    Stage::Full => !g.wanted.contains_key(&p),
                };
                if out {
                    drop_them.push(p);
                } else if g.open.remove(&p) {
                    g.cold.push(p);
                }
            }
            for p in drop_them {
                g.slots.remove(&p);
                g.open.remove(&p);
            }
            if g.slots.capacity() > 1024 && g.slots.len() * 4 < g.slots.capacity() {
                g.slots.shrink_to_fit();
            }
            for (p, s) in &mut g.slots {
                s.prio = if urgent.contains(p) {
                    0
                } else if waited_for(*p, 3) {
                    rank(*p)
                } else {
                    AHEAD
                };
                s.idle = idle.contains(p);
            }
            // A chunk that stays but is not needed now is queued again by the next request
            // around it (`plan`).
            let (slots, wanted) = (&g.slots, &g.wanted);
            let requeue = |q: &mut BTreeSet<(u64, i32, i32)>, prio: &dyn Fn(ChunkPos) -> Option<u64>| {
                *q = q.iter().filter_map(|&(_, x, z)| prio(ChunkPos { x, z }).map(|n| (n, x, z))).collect();
            };
            requeue(&mut g.terrain_q, &|p| slots.get(&p).map(|s| s.prio));
            requeue(&mut g.features_q, &|p| slots.get(&p).filter(|_| needed(p, 2)).map(|s| s.prio));
            requeue(&mut g.full_q, &|p| wanted.get(&p).copied());
            g.plan_q = g.plan_q.iter().filter_map(|(p, _)| wanted.get(p).map(|n| (*p, *n))).collect();
        }
        if !gone.is_empty() {
            log::debug!("called off {} chunk(s) nobody is near any more", gone.len());
            self.done.notify_all();
            host.called_off(&gone, &mut |p| self.request(p));
        }
        self.work.notify_all();
    }

    /// To be called every five seconds: chunks that wait for a neighbour nobody has asked for yet
    /// (the edge of what players see) leave the memory after a minute, if nobody else keeps them (who
    /// then sees to that). At most `limit` at once.
    /// Returns how many did.
    pub fn rest(&self, limit: usize) -> usize {
        let all: Vec<Small> = {
            let g = self.inner.lock();
            let of = |s: &Slot| match (&s.proto, &s.chunk) {
                (Some(Held::Packed(k)), _) => Some(k.body.clone()),
                (_, Some(c)) => c.try_lock().and_then(|c| c.packed_alone()),
                _ => None,
            };
            g.slots.values().filter(|s| !s.busy).filter_map(of).collect()
        };
        let mut n = 0;
        for s in all {
            n += (n < limit && s.rests() == stow::RESTED && s.harden(true)) as usize;
        }
        n
    }

    /// What `tidy` is for the pipeline of the real chunks, for a far one whose players moved: call
    /// off what nobody sees any more and put the rest in order of distance to the nearest player.
    /// What was made of the others stays until `trim` takes it.
    fn follow(&self) {
        let Some(host) = self.host() else { return };
        let mut gone = Vec::new();
        {
            let mut g = self.inner.lock();
            let g = &mut *g;
            // (Asked with the lock held: a request comes after its view, so none that is in
            // `wanted` can be missing from the answer.)
            let Some(Interest { views, .. }) = host.interest() else { return };
            if views == g.followed {
                return;
            }
            // How far from a player who sees it, or who needs it for a chunk beside it.
            let rank = |p: ChunkPos, margin: i32| views.iter().filter(|v| v.sees(p, margin)).map(|v| 1 + v.distance(p)).min();
            g.wanted.retain(|&p, prio| match rank(p, 0) {
                Some(d) => {
                    *prio = d;
                    true
                }
                None => {
                    gone.push(p);
                    false
                }
            });
            // (`missing` asks for the 5x5 around each.)
            g.slots.retain(|&p, s| match rank(p, 2) {
                Some(d) => {
                    s.prio = d;
                    true
                }
                // (Only the steps not begun: the chunks beside it may count on the others.)
                None => {
                    s.prio = u64::MAX;
                    s.busy || s.stage != Stage::Pending
                }
            });
            let (slots, wanted) = (&g.slots, &g.wanted);
            for q in [&mut g.terrain_q, &mut g.features_q] {
                *q = q.iter().map(|&(_, x, z)| ChunkPos { x, z }).filter(|&p| rank(p, 2).is_some()).filter_map(|p| slots.get(&p).map(|s| key(s.prio, p))).collect();
            }
            g.full_q = g.full_q.iter().map(|&(_, x, z)| ChunkPos { x, z }).filter_map(|p| wanted.get(&p).map(|n| key(*n, p))).collect();
            g.plan_q = g.plan_q.iter().filter_map(|(p, _)| wanted.get(p).map(|n| (*p, *n))).collect();
            g.followed = views;
        }
        if !gone.is_empty() {
            host.called_off(&gone, &mut |p| self.request(p));
        }
        self.work.notify_all();
    }

    /// Every chunk that is asked for or in the making.
    pub fn each_begun(&self, f: &mut dyn FnMut(ChunkPos)) {
        let g = self.inner.lock();
        g.slots.keys().chain(g.wanted.keys()).for_each(|p| f(*p));
    }

    /// Hands to `save` what there is of every chunk that is half made and would not come out the
    /// same if it were begun anew: parts of its neighbours' features are in it, and those are
    /// done. (Only what changed since it was last asked for.) A chunk is not touched while it is
    /// being saved. With it come its `TERRAIN_HEIGHTS`, if they can still be asked for.
    /// `only_idle`: only of those nobody needs. `save` says whether it could.
    pub fn save_begun(&self, only_idle: bool, save: impl Fn(ChunkPos, Chunk, Option<[[i32; 256]; 2]>) -> bool) -> usize {
        let mut list: Vec<ChunkPos> = {
            let g = self.inner.lock();
            g.slots.iter().filter(|(p, s)| !s.saved && (s.idle || !only_idle) && s.missing == 0 && g.half_made(**p)).map(|(p, _)| *p).collect()
        };
        list.sort_unstable_by_key(|p| (p.x, p.z));
        let mut n = 0;
        for p in list {
            let save = |mut c: Chunk, heights: Option<[[i32; 256]; 2]>, stage| {
                c.extra.open().insert("status", Tag::String(if stage == Stage::Featured { "minecraft:features" } else { "minecraft:terrain" }.into()));
                save(p, c, heights)
            };
            n += self.copy_begun(p, save, |s, &saved| s.saved = saved).unwrap_or(false) as usize;
        }
        n
    }

    /// What there is of a half made chunk goes to `f`, and nobody touches the chunk until `then`
    /// was told what came of it.
    fn copy_begun<R>(&self, p: ChunkPos, f: impl FnOnce(Chunk, Option<[[i32; 256]; 2]>, Stage) -> R, then: impl FnOnce(&mut Slot, &R)) -> Option<R> {
        let mut g = self.inner.lock();
        let (proto, chunk, stage) = loop {
            match g.slots.get_mut(&p) {
                None => return None,
                Some(s) if s.stage == Stage::Full => return None,
                // (A step takes some milliseconds, and tells when it is through.)
                Some(s) if s.busy => drop(self.work.wait_for(&mut g, Duration::from_millis(50))),
                Some(s) => {
                    s.busy = true;
                    break (s.proto.take(), s.chunk.clone(), s.stage);
                }
            }
        };
        drop(g);
        let of = |proto: &Proto| (self.world_chunk(p, proto), Some(TERRAIN_HEIGHTS.map(|(h, _)| proto.extra.heights[h as usize])));
        let (c, heights) = match (&chunk, &proto) {
            (Some(c), _) => {
                let mut c = c.lock();
                self.unfold(p, &mut c);
                (c.copy(), None)
            }
            (None, Some(Held::Open(proto))) => of(proto),
            (None, Some(Held::Packed(k))) => of(&Held::Packed(k.clone()).open()),
            (None, Some(Held::Filed(raw))) => of(&self.proto(p, Held::Filed(raw.clone()))),
            (None, None) => unreachable!("a begun chunk has blocks"),
        };
        let r = f(c, heights, stage);
        let mut g = self.inner.lock();
        let s = g.slots.get_mut(&p).unwrap();
        s.proto = proto;
        s.busy = false;
        then(s, &r);
        drop(g);
        self.work.notify_all();
        Some(r)
    }

    /// A look at a chunk that is half made, has its features and lies beside a whole one: at the
    /// edge of the land that is there, vanilla knows what villages and trees have put into such
    /// chunks. (Here those one further out have theirs as well, there they do not.)
    pub fn with_begun<R>(&self, p: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> Option<R> {
        {
            let g = self.inner.lock();
            let whole = |q: ChunkPos| g.full_gone.contains(&q) || g.slots.get(&q).is_some_and(|s| s.stage == Stage::Full);
            if g.slots.get(&p).is_none_or(|s| s.stage != Stage::Featured) || !around(p, 1).any(whole) {
                return None;
            }
        }
        self.copy_begun(p, |c, _, _| f(&c), |_, _| {})
    }

    /// (chunks in the pipeline, chunks asked for) for diagnostics.
    pub fn stats(&self) -> (usize, usize) {
        let g = self.inner.lock();
        (g.slots.len(), g.wanted.len())
    }
}

/// The chunks of a 3x3 area during the full step (index dz * 3 + dx).
struct Area<'a> {
    cx: i32,
    cz: i32,
    chunks: Vec<&'a mut Chunk>,
}

impl LightView for Area<'_> {
    #[inline]
    fn chunk(&self, slot: usize) -> Option<&Chunk> {
        Some(self.chunks[slot])
    }
    fn chunk_mut(&mut self, slot: usize) -> &mut Chunk {
        self.chunks[slot]
    }
    fn origin(&self) -> (i32, i32) {
        (self.cx * 16 - 16, self.cz * 16 - 16)
    }
    fn dim(&self) -> super::dim::Dim {
        self.chunks[4].dim
    }
    fn column_top(&self, x: i32, z: i32) -> i32 {
        self.slot(x, z).map_or(i32::MAX, |i| self.chunks[i].column_top(x & 15, z & 15))
    }
}

/// `pack` for a section of a chunk that was made: one that is the same value throughout (the
/// air above the ground, the stone below, most biomes) is found without building anything.
pub(super) fn pack_section<T: Copy + PartialEq>(vals: Values<T>, to: impl Fn(T) -> u16, min_bits: u8) -> Blocks {
    match vals {
        Values::All(v) => Blocks::one(to(v)),
        Values::Each(vals) => pack(vals, to, min_bits),
        Values::Few(few) => pack(&few.plain(), to, min_bits),
    }
}

/// Paletted values for one section, palette in first-seen order like vanilla.
fn pack<T: Copy + PartialEq>(vals: &[T; 4096], to: impl Fn(T) -> u16, min_bits: u8) -> Blocks {
    if vals[1..] == vals[..4095] {
        return Blocks::one(to(vals[0]));
    }
    let mut pal = vec![vals[0]];
    let mut idx = vec![0u16; 4096];
    // The value before, and its place. Land is made of runs: most rows are one value.
    let (mut last, mut place) = (vals[0], 0);
    for (row, idx) in vals.as_chunks::<16>().0.iter().zip(idx.as_chunks_mut::<16>().0) {
        if *row == [last; 16] {
            *idx = [place; 16];
            continue;
        }
        for (&v, i) in row.iter().zip(idx) {
            if v != last {
                let known = pal.iter().position(|&p| p == v).unwrap_or_else(|| {
                    pal.push(v);
                    pal.len() - 1
                });
                (last, place) = (v, known as u16);
            }
            *i = place;
        }
    }
    Blocks::from_compact(pal.into_iter().map(to).collect(), Some(idx), min_bits)
}

/// A generated proto chunk (the dimension's range) as a world chunk (the storage window).
pub fn to_chunk(p: &Proto, dim: super::dim::Dim) -> Chunk {
    assert_eq!((p.min_y, p.height), (dim.min_y(), dim.height()), "proto range of {}", dim.key());
    let mut c = Chunk::empty_in(0, dim);
    let first = dim.first_section();
    for (s, blocks) in p.blocks.sections().enumerate() {
        let sec = &mut c.sections[first + s];
        sec.blocks = pack_section(blocks, |v| v, BLOCK_MIN_BITS);
        sec.biomes = p.biomes.section(s);
        sec.recount();
    }
    // (The storage has room below some dimensions.)
    let below = first as u16 * 16;
    for (to, tops) in c.heightmaps.plain().iter_mut().zip(p.blocks.tops()) {
        for (to, top) in to.iter_mut().zip(tops) {
            *to = if top == 0 { 0 } else { top + below };
        }
    }
    c.extra.open().insert("status", Tag::String("minecraft:full".into()));
    if p.extra.missing != 0 {
        c.extra.open().insert(MISSING, Tag::Int(p.extra.missing as i32));
    }
    if !p.post.is_empty() {
        // Vanilla's PostProcessing: per section of the range, packed x | y << 4 | z << 8.
        let mut lists: Vec<Vec<Tag>> = vec![Vec::new(); dim.sections()];
        for &i in &p.post {
            let i = i as usize;
            let (sec, rem) = (i / 4096, i % 4096);
            let (y, z, x) = (rem >> 8, (rem >> 4) & 15, rem & 15);
            lists[sec].push(Tag::Short((x | y << 4 | z << 8) as i16));
        }
        c.extra.open().insert("PostProcessing", Tag::List(9, lists.into_iter().map(|l| Tag::List(if l.is_empty() { 0 } else { 2 }, l)).collect()));
    }
    let r = registry();
    let (bx, bz) = (p.cx * 16, p.cz * 16);
    let at = |i: u32| (bx + (i & 15) as i32, p.min_y + (i >> 8) as i32, bz + ((i >> 4) & 15) as i32);
    // Block entities: a block that still has one gets its data, or a fresh one for vanilla's
    // "DUMMY" marker (`LevelChunk.promotePendingBlockEntity`).
    for (&i, data) in &p.extra.block_entities {
        let state = p.blocks[i as usize];
        if !r.info(state).has(flag::BLOCK_ENTITY) {
            continue;
        }
        let mut be = match data {
            Some(d) => {
                // A structure's template may say more than the block keeps.
                let mut be = d.clone();
                if let Some(ty) = crate::data::block_entities::of_block(r.block_of(state).name) {
                    crate::game::container::settle_items(ty, &mut be);
                }
                be
            }
            None => match crate::data::block_entities::of_block(r.block_of(state).name) {
                Some(ty) => {
                    let mut be = Compound::new();
                    be.insert("id", Tag::String(crate::data::block_entities::full_id(ty)));
                    be
                }
                None => continue,
            },
        };
        let (x, y, z) = at(i);
        be.insert("x", Tag::Int(x));
        be.insert("y", Tag::Int(y));
        be.insert("z", Tag::Int(z));
        c.block_entities.insert(crate::world::chunk::be_key(x, y, z), be);
    }
    // Scheduled ticks as a proto chunk has them (`ProtoChunkTicks`): one per type and position,
    // the first scheduled, with delay 0 (they run as soon as the chunk ticks).
    let fluid = |s: u16| if facts().fluid(s).is_lava() { behavior::LAVA } else { behavior::WATER } as u16;
    let fresh = ticks::Fresh::new([&p.extra.block_ticks, &p.extra.fluid_ticks], [&|s| r.block_index(s), &fluid]);
    if ticks::SAVED.iter().any(|k| p.extra.kept.get(k).is_some()) {
        fresh.save(p.cx, p.cz, dim, c.extra.open());
    } else if !fresh.is_empty() {
        c.fresh = Some(Arc::new(fresh));
    }
    // Entities placed by world generation (end crystals; later structure mobs), saved as a
    // proto chunk keeps them until the chunk is live. Always present (maybe empty) so the
    // mob code knows the chunk is new and runs vanilla's chunk generation spawns once.
    c.extra.open().insert("entities", Tag::List(10, p.extra.entities.iter().cloned().map(Tag::Compound).collect()));
    for (k, v) in &p.extra.kept.0 {
        match (v, c.extra.open().get_mut(k)) {
            (Tag::List(_, had), Some(Tag::List(_, new))) => {
                // The ticks it had come first, and those for the same block and place count.
                let same = |a: &Tag, b: &Tag| a.as_compound().zip(b.as_compound()).is_some_and(|(a, b)| ["i", "x", "y", "z"].iter().all(|k| a.get(k) == b.get(k)));
                new.retain(|t| !had.iter().any(|h| same(h, t)));
                new.splice(0..0, had.iter().cloned());
            }
            _ => drop(c.extra.open().insert(k, v.clone())),
        }
    }
    c
}

/// The heightmaps of the terrain before all features, as they are saved.
pub const TERRAIN_HEIGHTS: [(Hm, &str); 2] = [(Hm::WorldSurfaceWg, "WORLD_SURFACE_WG"), (Hm::OceanFloorWg, "OCEAN_FLOOR_WG")];

/// A chunk that was saved half made, to go on with (`Found::Begun`). `heights`: its saved
/// heightmaps, of which two are of the terrain as it was before all features.
pub fn begun(mut c: Chunk, heights: Option<&Compound>, cx: i32, cz: i32) -> Proto {
    let mut p = from_chunk(&c, cx, cz);
    let shift = (c.dim.first_section() as u32 * 16) << 8;
    for (k, be) in std::mem::take(&mut c.block_entities) {
        // (One that says nothing but where it is, is made with its block.)
        if k >= shift && be.0.len() > 4 {
            p.extra.block_entities.insert(k - shift, Some(be));
        }
    }
    if let Some(Tag::List(_, sections)) = c.extra.open().remove("PostProcessing") {
        for (s, list) in sections.iter().enumerate().take(c.dim.sections()) {
            let Tag::List(_, list) = list else { continue };
            for t in list {
                let Tag::Short(at) = t else { continue };
                let at = *at as u32;
                p.post.push(s as u32 * 4096 + ((at >> 4 & 15) << 8 | (at >> 8 & 15) << 4 | at & 15));
            }
        }
    }
    if let Some(Tag::List(_, entities)) = c.extra.open().remove("entities") {
        p.extra.entities = entities.into_iter().filter_map(|t| if let Tag::Compound(e) = t { Some(e) } else { None }).collect();
    }
    for k in ["structures", "blending_data", "block_ticks", "fluid_ticks", "InhabitedTime"] {
        if let Some(t) = c.extra.open().remove(k) {
            p.extra.kept.insert(k, t);
        }
    }
    for (hm, name) in TERRAIN_HEIGHTS {
        let longs = heights.and_then(|h| h.long_array(name)).and_then(|d| Packed::from_longs(c.dim.heightmap_bits(), d, 256));
        if let Some(l) = longs {
            p.extra.heights[hm as usize] = std::array::from_fn(|i| l.get(i) as i32 + p.min_y);
        }
    }
    p
}

/// A world chunk as a proto chunk, for a neighbour's features step to read. Its blocks are
/// final, so whatever is written into the copy is dropped.
pub fn from_chunk(c: &Chunk, cx: i32, cz: i32) -> Proto {
    from_chunk_between(c, cx, cz, i32::MIN..=i32::MAX)
}

/// The sections of a chunk that have blocks at these heights. The others are air here, and no ground
/// is to be looked for in it.
pub fn from_chunk_between(c: &Chunk, cx: i32, cz: i32, ys: std::ops::RangeInclusive<i32>) -> Proto {
    static AIR: crate::world::chunk::Blocks = crate::world::chunk::Blocks::one(0);
    let dim = c.dim;
    let wanted = |i: usize| {
        let low = dim.min_y() + i as i32 * 16;
        low <= *ys.end() && low + 15 >= *ys.start()
    };
    let mut p = Proto::new(cx, cz, dim.min_y(), dim.height());
    let mut palette = [0u64; 4];
    let first = dim.first_section();
    p.blocks = Layers::from_packed(p.height, c.sections.range(dim.section_range()).enumerate().map(|(i, s)| if wanted(i) { &s.blocks } else { &AIR }), |v| v);
    p.biomes = Layers::from_packed(p.height, c.sections.range(dim.section_range()).map(|s| &s.biomes), |v| v as BiomeId).into();
    for sec in c.sections.range(dim.section_range()) {
        match sec.biomes.look() {
            Inside::One(b) => palette[b as usize / 64] |= 1 << (b % 64),
            Inside::Many(pal, _) => {
                for &v in pal {
                    palette[v as usize / 64] |= 1 << (v % 64);
                }
            }
        }
    }
    p.prime();
    p.extra.palette = palette;
    let shift = (first as u32 * 16) << 8;
    for &k in c.block_entities.keys() {
        if k >= shift {
            p.extra.block_entities.insert(k - shift, None);
        }
    }
    if let Some(b) = c.extra.see().get("blending_data") {
        p.extra.kept.insert("blending_data", b.clone());
    }
    p
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::world::worldgen::biome::{self, Source};

    /// A half-made chunk that was packed goes on as it was.
    #[test]
    fn packed_protos_open_the_same() {
        let mut rng = fastrand::Rng::with_seed(3);
        for height in [256, 384] {
            let mut p = Box::new(Proto::new(4, -9, -64, height));
            for i in 0..p.blocks.len() {
                let s = i / 4096;
                p.blocks.set(i, s as u16 * 7 + rng.u16(..[1, 2, 16, 17, 900][s % 5]));
                p.biomes.set(i, (i / 9000) as BiomeId);
            }
            p.prime();
            p.post = vec![5, 9];
            p.extra.fluid_ticks = vec![(7, 8, 9)];
            let (blocks, biomes, extra) = (p.blocks.clone(), p.biomes.clone(), format!("{:?}", (&p.extra.heights, &p.extra.non_air, &p.extra.fluid_ticks, p.extra.palette)));
            let Held::Packed(k) = Held::pack(p) else { panic!("it was packed") };
            let q = Held::Packed(k).open();
            assert_eq!((q.cx, q.cz, q.min_y, q.height, &q.post), (4, -9, -64, height, &vec![5, 9]));
            assert!(q.blocks == blocks && q.biomes == biomes);
            assert_eq!(format!("{:?}", (&q.extra.heights, &q.extra.non_air, &q.extra.fluid_ticks, q.extra.palette)), extra);
        }
    }

    /// Features wait for a neighbour that was forgotten and is made again.
    #[test]
    fn features_wait_for_terrain_made_again() {
        let mut g = Inner::default();
        let slot = |stage| Slot { stage, chunk: None, proto: None, busy: false, lit: false, saved: false, idle: false, missing: 0, prio: 1 };
        let (p, corner) = (ChunkPos { x: 5, z: 5 }, ChunkPos { x: 6, z: 6 });
        for far in [false, true] {
            g.far = far;
            g.slots = around(p, 1).map(|q| (q, slot(Stage::Terrain))).collect();
            g.features_q.insert(key(1, p));
            // It went, and another request began it anew.
            g.slots.insert(corner, slot(Stage::Pending));
            g.terrain_q.insert(key(1, corner));
            assert!(matches!(Pipeline::next_job(&mut g, false), Some(Job::Terrain(q)) if q == corner));
            assert!(Pipeline::next_job(&mut g, false).is_none());
            g.slots.insert(corner, slot(Stage::Terrain));
            assert!(matches!(Pipeline::next_job(&mut g, false), Some(Job::Features(q)) if q == p));
        }
    }

    /// What only somebody in a hurry is near waits while others come first, and nothing else does.
    #[test]
    fn chunks_flown_past_wait() {
        let mut g = Inner::default();
        let (near, passed, new) = (ChunkPos { x: 5, z: 5 }, ChunkPos { x: 50, z: 6 }, ChunkPos { x: 60, z: 6 });
        for (p, prio) in [(near, 90), (passed, PASSED + 1), (new, FIRST_SEQ)] {
            g.slots.insert(p, Slot { stage: Stage::Pending, chunk: None, proto: None, busy: false, lit: false, saved: false, idle: false, missing: 0, prio });
            g.terrain_q.insert(key(prio, p));
        }
        assert!(matches!(Pipeline::next_job(&mut g, true), Some(Job::Terrain(q)) if q == near));
        assert!(Pipeline::next_job(&mut g, true).is_none());
        assert!(matches!(Pipeline::next_job(&mut g, false), Some(Job::Terrain(q)) if q == passed));
        assert!(matches!(Pipeline::next_job(&mut g, false), Some(Job::Terrain(q)) if q == new));
    }

    struct Sink(Mutex<HashMap<ChunkPos, Chunk>>);
    impl Host for Sink {
        fn existing(&self, pos: ChunkPos) -> Option<Found> {
            self.0.lock().get(&pos).cloned().map(Found::Full)
        }
        fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
            self.0.lock().insert(pos, chunk);
        }
    }

    /// A host that throws the first chunk away at once and wants it again.
    #[derive(Default)]
    struct Fickle(std::sync::OnceLock<Arc<Pipeline>>, AtomicU64);
    impl Host for Fickle {
        fn existing(&self, _: ChunkPos) -> Option<Found> {
            None
        }
        fn deliver(&self, pos: ChunkPos, _: Chunk) {
            if self.1.fetch_add(1, Ordering::Relaxed) == 0 {
                let p = self.0.get().unwrap();
                p.trim(|_| false);
                p.request(pos);
            }
        }
    }

    /// A surface chunk that is asked for again while the last request for it is being ended is
    /// made again.
    #[test]
    fn a_new_request_outlives_the_last_one() {
        let dim = super::super::dim::Dim::Overworld;
        let generator = || {
            use crate::world::worldgen::own::Plan;
            Plan::parse(&Plan::to_json("pipe-anew", "x", &["minecraft:forest".into()], false)).unwrap().generator(5, dim).unwrap()
        };
        crate::world::worldgen::own::set_maker("pipe-anew", Arc::new(Flat));
        let real = Pipeline::for_dim(generator(), 1, false, dim);
        let p = Pipeline::scouting(generator(), 2, &real);
        let fickle = Arc::new(Fickle::default());
        let host: Arc<dyn Host> = fickle.clone();
        p.set_host(Arc::downgrade(&host));
        let _ = fickle.0.set(p.clone());
        let pos = ChunkPos { x: 3, z: -2 };
        p.request(pos);
        let since = Instant::now();
        while fickle.1.load(Ordering::Relaxed) < 2 || p.is_wanted(pos) {
            assert!(since.elapsed().as_secs() < 30, "the new request was forgotten");
            std::thread::sleep(Duration::from_millis(2));
        }
        p.stop();
        real.stop();
    }

    /// A host that takes its time, counts what it is given, and wants a chunk just while it is put by.
    #[derive(Default)]
    struct Slow {
        pipeline: std::sync::OnceLock<Arc<Pipeline>>,
        has: Mutex<HashMap<ChunkPos, Chunk>>,
        /// This one takes long to look up.
        slow: Mutex<Option<ChunkPos>>,
        wants: Option<ChunkPos>,
        given: Mutex<Vec<ChunkPos>>,
    }
    impl Host for Slow {
        fn existing(&self, pos: ChunkPos) -> Option<Found> {
            if *self.slow.lock() == Some(pos) {
                std::thread::sleep(Duration::from_millis(300));
            }
            self.has.lock().get(&pos).cloned().map(Found::Full)
        }
        fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
            self.given.lock().push(pos);
            self.has.lock().insert(pos, chunk);
        }
        fn put_by(&self, pos: ChunkPos, chunk: &Chunk) {
            if self.wants == Some(pos) {
                self.pipeline.get().unwrap().request(pos);
                std::thread::sleep(Duration::from_millis(300));
            }
            self.has.lock().entry(pos).or_insert_with(|| chunk.clone());
        }
    }

    fn slow(name: &str, host: Slow) -> (Arc<Slow>, Arc<Pipeline>) {
        use crate::world::worldgen::own::{Plan, set_maker};
        let dim = super::super::dim::Dim::Overworld;
        set_maker(name, Arc::new(Flat));
        let plan = Plan::parse(&Plan::to_json(name, "x", &["minecraft:forest".into()], false)).unwrap();
        let (host, p) = (Arc::new(host), Pipeline::for_dim(plan.generator(5, dim).unwrap(), 2, false, dim));
        let weak: std::sync::Weak<dyn Host> = Arc::downgrade(&host) as _;
        p.set_host(weak);
        let _ = host.pipeline.set(p.clone());
        (host, p)
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let since = Instant::now();
        while !f() {
            assert!(since.elapsed().as_secs() < 30, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A chunk somebody asks for just when it was made ahead, before it is where the host finds it,
    /// is handed over and not made again.
    #[test]
    fn asked_for_while_it_is_put_by() {
        let c = ChunkPos { x: 3, z: -2 };
        let (host, p) = slow("pipe-put-by", Slow { wants: Some(c), ..Slow::default() });
        for q in around(c, 1).filter(|q| *q != c).chain([c]) {
            assert!(p.make_ahead(q, || true));
        }
        until("the request was forgotten", || !p.is_wanted(c));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*host.given.lock(), [c]);
        assert_eq!(p.stats().1, 0);
        p.stop();
    }

    /// A chunk that is there, asked for while it is looked up for its neighbour, is handed over.
    #[test]
    fn found_for_a_neighbour() {
        let (a, c) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 2, z: 1 });
        let (host, p) = slow("pipe-found", Slow::default());
        assert!(p.make_ahead(c, || true));
        let made = std::mem::take(&mut *host.has.lock());
        p.stop();
        let (host, p) = slow("pipe-found", Slow { has: Mutex::new(made), slow: Mutex::new(Some(c)), ..Slow::default() });
        p.request(a);
        std::thread::sleep(Duration::from_millis(100));
        p.request(c);
        until("a request was forgotten", || p.stats().1 == 0);
        let mut given = host.given.lock().clone();
        given.sort_by_key(|p| p.x);
        assert_eq!(given, [a, c]);
        p.stop();
    }

    /// A whole chunk that is asked for once more is handed over, also if the pipeline lets go of it just then, as the
    /// last chunk beside it is whole too.
    #[test]
    fn asked_for_while_it_is_let_go() {
        let (c, last, corner) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 1, z: 1 }, ChunkPos { x: -3, z: -3 });
        let (host, p) = slow("pipe-let-go", Slow::default());
        around(c, 1).filter(|q| *q != last).for_each(|q| p.request(q));
        until("the first ones are not made", || p.stats().1 == 0);
        // (As `tidy` forgets chunks nobody needs: this one is looked up for the request.)
        p.inner.lock().slots.remove(&corner);
        *host.slow.lock() = Some(corner);
        p.request(c);
        std::thread::sleep(Duration::from_millis(50));
        p.request(last);
        until("a request was forgotten", || p.stats().1 == 0);
        assert_eq!(host.given.lock().iter().filter(|q| **q == c).count(), 2);
        p.stop();
    }

    struct Flat;
    impl crate::world::worldgen::own::MakesLand for Flat {
        fn make(&self, _: &crate::world::worldgen::own::Wanted) -> Result<crate::world::worldgen::own::Land, crate::world::worldgen::own::Trouble> {
            Ok(crate::world::worldgen::own::Land { blocks: vec![1; 256 * 70], dressed: true, ..Default::default() })
        }
    }

    /// Chunks a plugin could not make are made once it can, whatever is there around them.
    #[test]
    fn chunks_nobody_made_are_made_later() {
        use crate::world::worldgen::own::{Land, MakesLand, Plan, Trouble, Wanted, set_maker};
        struct Some3(bool);
        impl MakesLand for Some3 {
            fn make(&self, w: &Wanted) -> Result<Land, Trouble> {
                if !self.0 && (w.x * 7 + w.z * 5) % 3 == 0 {
                    return Err(Trouble::Mistake("not now".into()));
                }
                Ok(Land { blocks: vec![1; 256 * 70], dressed: true, ..Land::default() })
            }
        }
        let missing = |c: &Chunk| c.extra.see().get(MISSING).is_some();
        for round in 0..4 {
            let mut rng = fastrand::Rng::with_seed(round);
            let plan = Plan::parse(&Plan::to_json("pipe-late", "x", &["minecraft:forest".into()], round % 2 == 0)).unwrap();
            set_maker("pipe-late", Arc::new(Some3(false)));
            let p = Pipeline::for_dim(plan.generator(5, super::super::dim::Dim::Overworld).unwrap(), 3, false, super::super::dim::Dim::Overworld);
            let sink = Arc::new(Sink(Mutex::new(HashMap::new())));
            let host: Arc<dyn Host> = sink.clone();
            p.set_host(Arc::downgrade(&host));
            let make = |order: &[ChunkPos]| {
                order.iter().for_each(|&c| p.request(c));
                let since = Instant::now();
                while order.iter().any(|&c| p.is_wanted(c)) {
                    assert!(since.elapsed().as_secs() < 60, "round {round}: some are never made");
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            let mut all: Vec<ChunkPos> = (0..64).map(|i| ChunkPos { x: i % 8, z: i / 8 }).collect();
            rng.shuffle(&mut all);
            make(&all);
            let mut again: Vec<ChunkPos> = sink.0.lock().iter().filter(|(_, c)| missing(c)).map(|(p, _)| *p).collect();
            assert!(again.len() > 15 && again.len() < 30, "{}", again.len());
            // Nobody is near them for a while, and they are nowhere else. (Some of them stay.)
            sink.0.lock().retain(|p, c| !missing(c) || p.x == round as i32 % 8);
            again.retain(|p| p.x != round as i32 % 8);
            again.extend((0..10).map(|i| ChunkPos { x: 8 + i % 2, z: i }));
            again.sort_unstable_by_key(|p| (p.x, p.z));
            rng.shuffle(&mut again);
            set_maker("pipe-late", Arc::new(Some3(true)));
            make(&again);
            let chunks = sink.0.lock();
            for q in &again {
                assert!(!missing(&chunks[q]) && chunks[q].sections[0].blocks.get(4000) != 0, "round {round}: {q:?}");
            }
            drop(chunks);
            p.stop();
        }
    }

    /// Light parity with vanilla: relights chunks a vanilla server saved and compares every
    /// stored light section. FLINT_VANILLA_REGION = the world's region folder (e.g.
    /// world/dimensions/minecraft/overworld/region), FLINT_VANILLA_AREA = x0,z0,x1,z1 chunks
    /// whose 3x3 neighbourhoods are all full (forceloaded) chunks.
    #[test]
    #[ignore]
    fn light_matches_vanilla() {
        use crate::world::chunk::{light_sections, min_section, sections};
        use crate::world::region::RegionFile;
        let Ok(dir) = std::env::var("FLINT_VANILLA_REGION") else { return };
        let area: Vec<i32> = std::env::var("FLINT_VANILLA_AREA").unwrap_or("-2,-2,3,3".into()).split(',').map(|v| v.parse().unwrap()).collect();
        let mut regions: HashMap<(i32, i32), RegionFile> = HashMap::new();
        let mut load = |cx: i32, cz: i32| -> Compound {
            let f = regions.entry((cx >> 5, cz >> 5)).or_insert_with(|| RegionFile::open(&std::path::Path::new(&dir).join(format!("r.{}.{}.mca", cx >> 5, cz >> 5)), false).unwrap());
            crate::nbt::read_root(&f.read(cx, cz).unwrap().expect("chunk saved").unpack().unwrap()).unwrap()
        };
        let (mut cells, mut wrong, mut shaped) = (0u64, 0u64, 0u64);
        let (mut alone, mut borders) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for cz in area[1]..=area[3] {
            for cx in area[0]..=area[2] {
                let saved: Vec<Compound> = (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (cx + dx, cz + dz))).map(|(x, z)| load(x, z)).collect();
                let mut chunks: Vec<Chunk> = saved.iter().map(|c| Chunk::from_nbt(c).unwrap()).collect();
                let t = std::time::Instant::now();
                for c in chunks.iter_mut() {
                    light::relight_chunk_standalone(c);
                }
                alone += t.elapsed() / 9;
                let mut a = Area { cx, cz, chunks: chunks.iter_mut().collect() };
                let t = std::time::Instant::now();
                light::relight_borders(&mut a);
                borders += t.elapsed();
                let ours = &chunks[4];
                let r = crate::data::blocks::registry();
                for si in 0..sections() {
                    let b = &ours.sections[si].blocks;
                    shaped += (0..4096).filter(|&i| r.info(b.get(i)).has(flag::SHAPE_OCCLUSION) && r.info(b.get(i)).has(flag::CAN_OCCLUDE)).count() as u64;
                }
                let mut shown = 0;
                for st in saved[4].list("sections").unwrap_or(&[]) {
                    let Some(st) = st.as_compound() else { continue };
                    let li = (st.int("Y").unwrap_or(0) as i32 - min_section() + 1) as usize;
                    if li >= light_sections() {
                        continue;
                    }
                    for (sky, key) in [(true, "SkyLight"), (false, "BlockLight")] {
                        let Some(b) = st.byte_array(key) else { continue };
                        let mine = if sky { &ours.sky[li] } else { &ours.block_light[li] };
                        for i in 0..4096 {
                            let v = (b[i >> 1] as u8 >> ((i & 1) * 4)) & 15;
                            cells += 1;
                            if mine.get(i) != v {
                                wrong += 1;
                                if shown < 5 {
                                    shown += 1;
                                    let (x, y, z) = (cx * 16 + (i & 15) as i32, (li as i32 - 1 + min_section()) * 16 + (i >> 8) as i32, cz * 16 + ((i >> 4) & 15) as i32);
                                    let at = |dy: i32| { let yy = (y + 64 + dy).clamp(0, 383); let s = ours.get(x & 15, yy, z & 15); format!("{}#{s}", r.block_of(s).name) };
                                    eprintln!("{key} at {x} {y} {z}: vanilla {v}, Flint {} (block {}, above {}, below {})", mine.get(i), at(0), at(1), at(-1));
                                }
                            }
                        }
                    }
                }
            }
        }
        let n = ((area[2] - area[0] + 1) * (area[3] - area[1] + 1)) as u32;
        eprintln!("light cells compared: {cells}, different: {wrong}; blocks whose shape stops light: {shaped}; {:?} a chunk alone, {:?} for its borders", alone / n, borders / n);
        assert!(cells > 0);
        assert_eq!(wrong, 0);
    }

    pub fn rss_kb() -> u64 {
        std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS")).and_then(|l| l.split_whitespace().nth(1)?.parse().ok())).unwrap_or(0)
    }

    /// A player's view (radius 10) generated from scratch: time, what the pipeline keeps
    /// afterwards, and memory. `cargo test --release pipeline_view -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pipeline_view() {
        let start = rss_kb();
        let g = crate::world::worldgen::bench::generator_asked_for();
        let before = rss_kb();
        eprintln!("generator: +{} MB", (before - start) / 1024);
        let mut p_gen = Some(g);
        // FLINT_PIPE_AT=cx,cz picks the view's center; FLINT_NO_STRUCTURES=1 leaves them out
        let at: Vec<i32> = std::env::var("FLINT_PIPE_AT").unwrap_or("6,-2".into()).split(',').map(|v| v.parse().unwrap()).collect();
        let (ax, az) = (at[0], at[1]);
        // FLINT_PIPE_R: view radius (default 10); FLINT_PIPE_THREADS: workers (default 3)
        let radius: i32 = std::env::var("FLINT_PIPE_R").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
        let threads: usize = std::env::var("FLINT_PIPE_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
        let p = Pipeline::with_structures(p_gen.take().unwrap(), threads, std::env::var("FLINT_NO_STRUCTURES").is_err());
        let sink_any = Arc::new(Sink(Mutex::new(HashMap::new())));
        let sink: Arc<dyn Host> = sink_any.clone();
        p.set_host(Arc::downgrade(&sink));
        let t = std::time::Instant::now();
        let mut order: Vec<ChunkPos> = around(ChunkPos { x: ax, z: az }, radius).collect();
        order.sort_by_key(|c| (c.x - ax).abs().max((c.z - az).abs()));
        for &c in &order {
            p.request(c);
        }
        let mut peak_open = 0;
        while order.iter().any(|&c| p.is_wanted(c)) && t.elapsed().as_secs() < 60 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let n = p.inner.lock().slots.values().filter(|s| matches!(s.proto, Some(Held::Open(_)))).count();
            peak_open = peak_open.max(n);
        }
        let hwm = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())).unwrap_or(0);
        eprintln!("peak open protos {peak_open}, peak rss {} MB", hwm >> 10);
        if let Some(&c) = order.iter().find(|&&c| p.is_wanted(c)) {
            let g = p.inner.lock();
            eprintln!("stuck on {c:?}: queues terrain {} features {} full {} plan {}", g.terrain_q.len(), g.features_q.len(), g.full_q.len(), g.plan_q.len());
            for q in around(c, 3) {
                match g.slots.get(&q) {
                    Some(s) => eprintln!("  {q:?} {:?} busy {} proto {} chunk {} featq {} fullq {}", s.stage, s.busy, s.proto.is_some(), s.chunk.is_some(), g.features_q.contains(&key(s.prio, q)), g.full_q.contains(&key(s.prio, q))),
                    None => eprintln!("  {q:?} no slot (gone {})", g.full_gone.contains(&q)),
                }
            }
            panic!("pipeline stuck");
        }
        let took = t.elapsed();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let g = p.inner.lock();
        let (mut open, mut packed, mut chunks) = (0, 0, 0);
        for s in g.slots.values() {
            match s.proto {
                Some(Held::Open(_)) => open += 1,
                Some(Held::Packed(_) | Held::Filed(_)) => packed += 1,
                None => {}
            }
            chunks += s.chunk.is_some() as usize;
        }
        eprintln!("{} chunks in {took:?}; slots {} (open protos {open}, packed {packed}, chunks {chunks}); rss +{} MB", order.len(), g.slots.len(), (rss_kb() - before) / 1024);
        // Rough heap sizes: light arrays and paletted sections of the delivered chunks.
        let size = |c: &Chunk| -> usize {
            let blocks = |b: &Blocks| match b.look() {
                Inside::One(_) => 0,
                Inside::Many(palette, idx) => palette.len() * 2 + idx.size(),
            };
            let light = |l: &crate::world::chunk::Light| match l.look() {
                crate::world::chunk::Lit::One(_) => 0,
                crate::world::chunk::Lit::Array(_) => 2048,
                crate::world::chunk::Lit::Bricks(b) => b.size(),
            };
            c.sections.iter().map(|s| blocks(&s.blocks) + blocks(&s.biomes)).sum::<usize>() + c.sky.iter().chain(c.block_light.iter()).map(light).sum::<usize>()
        };
        // What there is to compare two builds by, structures and all: a hash of every block.
        let mut land = 0xcbf29ce484222325u64;
        order.sort_by_key(|c| (c.x, c.z));
        for c in &order {
            for s in sink_any.0.lock()[c].sections.iter() {
                (0..4096).for_each(|i| land = (land ^ s.blocks.get(i) as u64).wrapping_mul(0x100000001b3));
            }
        }
        eprintln!("land {land:016x}");
        // And of how bright it is there, sky light and block light.
        let mut light = 0xcbf29ce484222325u64;
        for c in &order {
            let chunks = sink_any.0.lock();
            for l in chunks[c].sky.iter().chain(chunks[c].block_light.iter()) {
                l.levels().into_iter().for_each(|two| light = (light ^ two as u64).wrapping_mul(0x100000001b3));
            }
        }
        eprintln!("light {light:016x}");
        let delivered: usize = sink_any.0.lock().values().map(size).sum();
        let kept: usize = g.slots.values().filter_map(|s| s.chunk.as_ref()).map(|c| size(&c.lock().copy())).sum();
        let packed: usize = g
            .slots
            .values()
            .filter_map(|s| match &s.proto {
                Some(Held::Packed(k)) => Some(k.body.size()),
                _ => None,
            })
            .sum();
        eprintln!("heap estimate: delivered {} MB, kept chunks {} MB, packed protos {} MB", delivered >> 20, kept >> 20, packed >> 20);
        if let Some(st) = &p.structures {
            let with_refs = sink_any.0.lock().values().filter(|c| c.extra.see().compound("structures").and_then(|s| s.compound("References")).is_some_and(|r| !r.0.is_empty())).count();
            eprintln!("structures: starts held for {} chunks; {with_refs} delivered chunks reference a structure", st.len());
        }
        drop(g);
        p.stop();
    }

    /// Structures show up in generated chunks: the plains village at chunk -134,36 (seed
    /// 12345) is saved with its start and references, and its paths are there.
    #[test]
    #[ignore]
    fn pipeline_structures() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        let p = Pipeline::with_structures(g, 3, true);
        let sink_any = Arc::new(Sink(Mutex::new(HashMap::new())));
        let sink: Arc<dyn Host> = sink_any.clone();
        p.set_host(Arc::downgrade(&sink));
        let center = ChunkPos { x: -134, z: 36 };
        let order: Vec<ChunkPos> = around(center, 2).collect();
        for &c in &order {
            p.request(c);
        }
        let t = std::time::Instant::now();
        while order.iter().any(|&c| p.is_wanted(c)) && t.elapsed().as_secs() < 120 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        eprintln!("{} chunks in {:?}", order.len(), t.elapsed());
        let chunks = sink_any.0.lock();
        let start = chunks[&center].extra.see().compound("structures").and_then(|s| s.compound("starts")).and_then(|s| s.compound("minecraft:village_plains")).cloned();
        assert!(start.is_some(), "village start saved in its chunk");
        let refs = order.iter().filter(|c| chunks[c].extra.see().compound("structures").and_then(|s| s.compound("References")).is_some_and(|r| r.get("minecraft:village_plains").is_some())).count();
        let path = crate::world::worldgen::feature::level::block_index("dirt_path");
        let paths: usize = order
            .iter()
            .map(|c| chunks[c].sections.iter().map(|s| (0..4096).filter(|&i| registry().block_index(s.blocks.get(i)) == path).count()).sum::<usize>())
            .sum();
        eprintln!("{refs} of {} chunks reference the village; {paths} dirt paths", order.len());
        assert!(refs >= 9 && paths >= 20);
        drop(chunks);
        p.stop();
    }
}
