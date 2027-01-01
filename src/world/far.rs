//! Surface chunks for players' far view (`worldgen::far`).
//!
//! Past `real_distance` chunks from a player nothing needs to tick or be touched, so a
//! player is sent what such a chunk looks like from above instead of the real chunk: far
//! cheaper to make, never saved and never ticked. This cache holds them while a player can
//! see them. The world itself never reads them: when a player comes near, the real chunk
//! is made as always and replaces the surface chunk on that player's screen.
//!
//! A chunk that exists for real (loaded, or saved by an earlier visit) is shown as it is,
//! so what players built is seen from afar too. Of a saved one only what can be seen from
//! outside is kept (`hollow`).
//!
//! A view of 96 chunks has 29,000 of them, so each is kept small from the start: whoever makes one
//! puts it into the packet it is asked for and compresses it before anybody else gets it. The packet
//! goes once the only player who sees the chunk has it.
//!
//! Who leaves mostly comes back: from the Nether, from home, the next evening. So chunks nobody sees
//! any more stay on the disk for a while (`State::left`), where they take next to no memory. To make
//! them again would take ten times as long as to read them.

use super::encode::{BedrockChunk, JavaChunk};
use super::pipeline::{self, Pipeline};
use super::reveal::Unlike;
use super::stow::{Keep, Left, Made, Stowed};
use super::view::{View, Views};
use super::worldgen::own::loaded;
use super::{Chunk, ChunkPos, World, hollow, packing};
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, Weak};
use std::sync::atomic::{AtomicU32, Ordering};

/// The most chunks a player can be shown: what Bedrock's game goes up to on a PC.
pub const MAX_VIEW: u32 = 96;
/// How long after a player has gone (seconds) the chunks they saw are kept for their return.
const GONE_SECS: u32 = 30;
/// How long they lie on the disk after that, and how many at most: a little more than one player sees
/// who sees as far as can be. They take about 80 bytes of memory and 1.5 KB of the disk each.
const LEFT_SECS: u32 = 3600;
const MOST_LEFT: usize = 40_000;

/// How far real chunks and surface chunks reach (the `[far_terrain]` settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarOptions {
    /// Chunks around a player that are real.
    pub real_distance: i32,
    /// How far a player sees at most, surface chunks included.
    pub view_distance: i32,
}

/// What a player beyond `real_distance` is sent for one chunk.
pub struct FarChunk {
    pub(super) chunk: Keep,
    java: RwLock<Option<Arc<JavaChunk>>>,
    bedrock: RwLock<Option<Arc<BedrockChunk>>>,
    /// When one of the two was last asked for.
    sent: AtomicU32,
    /// Where the real chunk is another one, once somebody who was shown this came near.
    pub(super) unlike: OnceLock<Arc<Unlike>>,
    /// It comes from the world's files.
    saved: bool,
}

impl FarChunk {
    fn new(chunk: Keep, now: u32, saved: bool) -> Arc<FarChunk> {
        Arc::new(FarChunk { chunk, java: RwLock::new(None), bedrock: RwLock::new(None), sent: AtomicU32::new(now), unlike: OnceLock::new(), saved })
    }

    /// What it looks like.
    pub fn look(&self) -> Arc<Chunk> {
        self.chunk.glance()
    }

    fn drop_packets(&self) {
        (*self.java.write(), *self.bedrock.write()) = (None, None);
    }
}

/// A chunk nobody has seen `since` then, and how often plugins had been loaded (`own::loaded`): after the
/// next time they may shape the land another way.
struct Lying {
    what: Left,
    since: u32,
    plugins: u32,
}

impl Lying {
    fn stowed(&self) -> Option<Stowed> {
        (self.plugins == loaded()).then(|| self.what.stowed())
    }
}

#[derive(Default)]
struct State {
    chunks: Mutex<HashMap<ChunkPos, Arc<FarChunk>>>,
    /// Those nobody has seen for a while. Whoever holds both locks took this one first.
    left: Mutex<HashMap<ChunkPos, Lying>>,
    /// Asked of the far pipeline and not delivered yet, and which packets are waited for
    /// (`packing::JAVA_FAR`, `BEDROCK_FAR`).
    pending: Mutex<HashMap<ChunkPos, u8>>,
    /// The world's time in seconds when it was last looked at.
    now: AtomicU32,
    /// Where players are now. (Not for the surface chunks plugins look at.)
    views: OnceLock<Arc<Views>>,
    /// The world they are in. (The same.)
    world: OnceLock<Weak<World>>,
}

impl State {
    /// The chunk if it is there, also if it lay on the disk for who comes back.
    fn find(&self, pos: ChunkPos) -> Option<Arc<FarChunk>> {
        if let Some(f) = self.chunks.lock().get(&pos) {
            return Some(f.clone());
        }
        let mut left = self.left.lock();
        let stowed = left.remove(&pos)?.stowed()?;
        let f = FarChunk::new(Keep::stowed_away(stowed), self.now.load(Ordering::Relaxed), false);
        // (Unless it was made again meanwhile.)
        Some(self.chunks.lock().entry(pos).or_insert(f).clone())
    }

    /// Nobody sees these any more: they go to the disk, or if they can't, for good. `LEFT_SECS` later
    /// they go from there.
    fn leave(&self, seen: impl Fn(ChunkPos) -> bool, now: u32) -> usize {
        // (Only connections know of players: what plugins look at is not looked at again.)
        if self.views.get().is_some() {
            let going: Vec<Arc<FarChunk>> = self.chunks.lock().iter().filter(|(p, f)| !f.saved && !seen(**p)).map(|(_, f)| f.clone()).collect();
            // (Most are packed by now, `Far::stow`. Nobody waits for this.)
            for f in going {
                f.chunk.harden(true);
            }
        }
        let plugins = loaded();
        let mut left = self.left.lock();
        let mut chunks = self.chunks.lock();
        let before = chunks.len();
        chunks.retain(|p, f| {
            let stays = seen(*p);
            if !stays
                && !f.saved
                && let Some(what) = f.chunk.left()
            {
                left.insert(*p, Lying { what, since: now, plugins });
            }
            stays
        });
        let n = before - chunks.len();
        drop(chunks);
        left.retain(|_, l| now.saturating_sub(l.since) < LEFT_SECS && l.plugins == plugins);
        if let Some(more) = left.len().checked_sub(MOST_LEFT).filter(|n| *n > 0) {
            let mut all: Vec<(u32, ChunkPos)> = left.iter().map(|(p, l)| (l.since, *p)).collect();
            all.select_nth_unstable_by_key(more, |(since, _)| *since);
            all[..more].iter().for_each(|(_, p)| drop(left.remove(p)));
        }
        crate::memory::slim(&mut *left);
        n
    }

    /// What is known of the chunk is out of date.
    fn forget(&self, pos: ChunkPos) -> Option<Arc<FarChunk>> {
        // (With the lock held, `find` cannot bring it back.)
        let mut left = self.left.lock();
        left.remove(&pos);
        self.chunks.lock().remove(&pos)
    }

    /// Whether the chunk is on its way. It is waited for with these packets as well now.
    fn awaited(&self, pos: ChunkPos, what: u8) -> bool {
        self.pending.lock().get_mut(&pos).map(|w| *w |= what).is_some()
    }
}

/// Whether no more than one player sees this chunk from afar, or soon might. (Only connections know
/// of a far view.)
fn only_for_one(views: &[View], p: ChunkPos) -> bool {
    views.iter().filter(|v| v.far > v.radius && v.sees(p, super::NOBODY_NEAR)).nth(1).is_none()
}

impl pipeline::Host for State {
    fn existing(&self, pos: ChunkPos) -> Option<pipeline::Found> {
        let f = self.chunks.lock().get(&pos).cloned();
        let Some(f) = f else {
            return self.left.lock().get(&pos).and_then(Lying::stowed).map(|s| pipeline::Found::Shut(Made::Stowed(s)));
        };
        // (One from the files may have to be made anew: `worldgen::own::Made::missing`.)
        Some(if f.saved { pipeline::Found::Full(Arc::unwrap_or_clone(f.chunk.glance())) } else { pipeline::Found::Shut(f.chunk.stowed()) })
    }

    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        self.deliver_stowed(pos, chunk, None);
    }

    /// It is ready to be sent, and small, when others hear of it. If they made its packet, chunks
    /// would lie open by the thousand until it was their turn.
    fn deliver_stowed(&self, pos: ChunkPos, chunk: Chunk, small: Option<Stowed>) {
        let now = self.now.load(Ordering::Relaxed);
        let what = self.pending.lock().get(&pos).copied().unwrap_or(0);
        let looks = crate::data::biome_looks::changes();
        let f = match self.world.get().and_then(Weak::upgrade).filter(|_| what != 0) {
            Some(w) => {
                let f = match small.or_else(|| Stowed::pack(&chunk)) {
                    Some(s) => FarChunk::new(Keep::stowed_away(s), now, false),
                    None => FarChunk::new(Keep::new(Arc::new(chunk.clone())), now, false),
                };
                w.encode_far(&f, &chunk, pos, what & packing::JAVA_FAR != 0, what & packing::BEDROCK_FAR != 0);
                f
            }
            None => FarChunk::new(Keep::new(Arc::new(chunk)), now, false),
        };
        self.chunks.lock().insert(pos, f.clone());
        // (`looks_changed` may have gone by before it was there.)
        if looks != crate::data::biome_looks::changes() {
            f.drop_packets();
        }
        self.pending.lock().remove(&pos);
    }

    fn interest(&self) -> Option<pipeline::Interest> {
        Some(pipeline::Interest { views: self.views.get()?.all(), chunks: HashSet::new() })
    }

    fn called_off(&self, gone: &[ChunkPos], again: &mut dyn FnMut(ChunkPos)) {
        for &p in gone {
            // Players name their view before they ask for its chunks: with this lock held, nobody
            // can be left waiting for the chunk.
            let mut pending = self.pending.lock();
            if self.views.get().is_some_and(|v| v.seen_at(p).is_some()) {
                again(p);
            } else {
                pending.remove(&p);
            }
        }
    }
}

pub(super) struct Far {
    pub opts: FarOptions,
    pipeline: Arc<Pipeline>,
    state: Arc<State>,
    /// Where players were lately, how far they saw and the time in seconds, to know what to
    /// keep.
    viewers: Mutex<Vec<(ChunkPos, i32, u32)>>,
}

impl Far {
    /// `real`: the pipeline that makes the world's real chunks.
    pub fn new(generator: super::worldgen::terrain::Generator, threads: usize, real: &Arc<Pipeline>, opts: FarOptions) -> Self {
        Self::with(Pipeline::far(generator, threads, real), opts)
    }

    /// Surface chunks for plugins (`World::look_from_afar`), which keeps those of players apart.
    fn scouts(generator: super::worldgen::terrain::Generator, threads: usize, real: &Arc<Pipeline>) -> Self {
        Self::with(Pipeline::scouting(generator, threads, real), FarOptions { real_distance: 0, view_distance: 0 })
    }

    /// `World::forget_idle`.
    pub(super) fn forget_idle(&self) {
        self.pipeline.generator.forget_idle();
    }

    fn with(pipeline: Arc<Pipeline>, opts: FarOptions) -> Self {
        let state = Arc::new(State::default());
        let host: Arc<dyn pipeline::Host> = state.clone();
        pipeline.set_host(Arc::downgrade(&host));
        Far { opts, pipeline, state, viewers: Mutex::new(Vec::new()) }
    }

    /// `World::looks_changed`.
    pub(super) fn looks_changed(&self) -> Vec<ChunkPos> {
        let forget = |(p, f): (&ChunkPos, &Arc<FarChunk>)| {
            f.drop_packets();
            *p
        };
        self.state.chunks.lock().iter().map(forget).collect()
    }

    pub(super) fn glance(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        let f = self.state.chunks.lock().get(&pos).cloned()?;
        Some(f.chunk.glance())
    }

    /// Whose players see them: what is nearest to one is made first, and what nobody sees any
    /// more is not made.
    pub fn serve(&self, world: &Arc<World>) {
        let _ = self.state.views.set(world.views.clone());
        let _ = self.state.world.set(Arc::downgrade(world));
    }

    /// Somebody in a hurry waits for more than the next row of their view: what they are to
    /// see comes before the real chunks they fly past.
    pub fn behind(&self) -> bool {
        let Some(views) = self.state.views.get() else { return false };
        let Some(radius) = views.all().iter().filter(|v| v.hurries()).map(|v| v.far).max() else { return false };
        self.pipeline.stats().1 > 2 * radius as usize
    }

    /// Whether somebody waits for chunks of these.
    pub fn busy(&self) -> bool {
        self.pipeline.stats().1 > 0
    }

    pub fn stop(&self) {
        self.pipeline.stop();
    }

    /// Nobody will ask for any of them again.
    pub fn let_go(&self) {
        self.state.left.lock().clear();
        self.state.chunks.lock().clear();
        self.pipeline.let_go();
    }

    /// Have the surface chunk made, unless it is there or on its way, and `what` packets of it.
    fn ask(&self, pos: ChunkPos, what: u8) -> Option<Arc<FarChunk>> {
        if self.state.pending.lock().insert(pos, what).is_none() {
            // (It may have come since the caller looked: then nothing is on its way any more.)
            if let Some(f) = self.state.find(pos) {
                self.state.pending.lock().remove(&pos);
                return Some(f);
            }
            // The nearest first, also among what others asked for before.
            match self.state.views.get().and_then(|v| v.seen_at(pos)) {
                Some(d) => self.pipeline.request_at(pos, d),
                None => self.pipeline.request(pos),
            }
        }
        None
    }

    /// The real chunk at `pos` changed on disk: what the cache holds of it is out of date.
    pub fn forget(&self, pos: ChunkPos) {
        if let Some(f) = self.state.forget(pos) {
            // (Those who were shown it may keep it, but nobody is sent it any more.)
            f.drop_packets();
        }
    }

    /// Players have got these: their packets go where nobody else sees them.
    pub(super) fn have_gone(&self, list: &[ChunkPos], views: &[View]) {
        for p in list.iter().filter(|p| only_for_one(views, **p)) {
            let f = self.state.chunks.lock().get(p).cloned();
            if let Some(f) = f {
                f.drop_packets();
            }
        }
    }

    /// Somebody looks at the chunks up to `radius` from `center`: they are kept for a while.
    fn look(&self, center: ChunkPos, radius: i32, now: u32) {
        let mut v = self.viewers.lock();
        match v.iter_mut().find(|(c, r, _)| (*c, *r) == (center, radius)) {
            Some(known) => known.2 = now,
            None => v.push((center, radius, now)),
        }
    }

    /// Drop what no player can see any more. `views`: where players are now and how far each
    /// sees. Returns how many chunks went.
    pub fn evict(&self, views: impl Iterator<Item = (ChunkPos, i32)>, now: u32) -> usize {
        self.state.now.store(now, Ordering::Relaxed);
        let seen: Vec<(ChunkPos, i32)> = {
            let mut v = self.viewers.lock();
            for (c, r) in views {
                v.retain(|(d, s, _)| *d != c || *s > r);
                v.push((c, r, now));
            }
            v.retain(|(_, _, t)| now.saturating_sub(*t) < GONE_SECS);
            v.iter().map(|&(c, r, _)| (c, r)).collect()
        };
        let near = |p: ChunkPos, extra: i32| seen.iter().any(|(c, r)| (p.x - c.x).abs() <= r + extra && (p.z - c.z).abs() <= r + extra);
        let n = self.state.leave(|p| near(p, 2), now);
        // The pipeline keeps a margin: the steps of a chunk at the edge need its neighbours.
        let gone = self.pipeline.trim(|p| near(p, 5));
        let mut pending = self.state.pending.lock();
        for p in gone {
            pending.remove(&p);
        }
        n
    }

    /// Compress the chunks nobody has looked into since the last time, those that rest and lie in
    /// nobody's way into less room, and drop the packets nobody was sent for `idle` seconds (they are
    /// made again when someone wants them).
    pub fn stow(&self, now: u32, idle: u32) -> usize {
        self.state.now.store(now, Ordering::Relaxed);
        let all: Vec<(ChunkPos, Arc<FarChunk>)> = self.state.chunks.lock().iter().map(|(p, f)| (*p, f.clone())).collect();
        let views = self.state.views.get().map(|v| v.all()).unwrap_or_default();
        // (That takes its time: while players wait for more chunks, theirs are made first.)
        let most = if self.busy() { super::HARDENED } else { 4 * super::HARDENED };
        let (mut n, mut hard) = (0, 0);
        for (p, f) in all {
            n += f.chunk.stow() as usize;
            let rests = f.chunk.rests();
            if now.saturating_sub(f.sent.load(Ordering::Relaxed)) >= idle {
                f.drop_packets();
            }
            if hard < most && rests > 0 && !views.iter().any(|v| v.makes_for(p)) && f.chunk.harden(rests == super::stow::RESTED) {
                hard += 1;
            }
        }
        n + hard + self.pipeline.rest(super::HARDENED)
    }

    /// (surface chunks held, chunks in the far pipeline, chunks asked for).
    pub fn stats(&self) -> (usize, usize, usize) {
        let (slots, wanted) = self.pipeline.stats();
        (self.state.chunks.lock().len(), slots, wanted)
    }
}

impl World {
    /// The far view settings, when this world sends surface chunks.
    pub fn far_options(&self) -> Option<FarOptions> {
        self.far.as_ref().map(|f| f.opts)
    }

    /// (surface chunks held, chunks in the far pipeline, chunks asked for), for diagnostics.
    pub fn far_stats(&self) -> Option<(usize, usize, usize)> {
        self.far.as_ref().map(|f| f.stats())
    }

    /// What to show of the chunk at `pos` to a player who is far from it, if it is ready:
    /// the real chunk if there is one, else a surface chunk (queued if not made yet).
    fn far_source(&self, pos: ChunkPos, what: u8) -> Option<Result<Arc<super::LiveChunk>, Arc<FarChunk>>> {
        if let Some(l) = self.loaded(pos) {
            return Some(Ok(l));
        }
        let Some(far) = &self.far else {
            return self.try_live_viewed(pos).map(Ok);
        };
        if let Some(f) = far.state.find(pos) {
            return Some(Err(f));
        }
        if far.state.awaited(pos, what) {
            return None;
        }
        // Saved by an earlier visit: show it as it was left, without loading it into the
        // world (it does not tick for someone who only sees it from afar).
        if let Some((mut c, ..)) = self.load_part(pos, true) {
            hollow::hollow(&mut c);
            let f = FarChunk::new(Keep::new(Arc::new(c)), self.now(), true);
            far.state.chunks.lock().insert(pos, f.clone());
            return Some(Err(f));
        }
        far.ask(pos, what).map(Err)
    }

    /// What a player who is far from the chunk is shown of it, once it is made.
    #[cfg(test)]
    pub fn seen_from_afar(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.java_far_ready(pos)?;
        match self.far_source(pos, 0)? {
            Ok(l) => Some(l.chunk.glance()),
            Err(f) => Some(f.chunk.glance()),
        }
    }

    /// What makes chunks for plugins to look at from afar, from the first time one asks: surface
    /// chunks where the land has a surface, whole ones in the Nether and the End. None: this world's
    /// land cannot be made twice (it is flat, a plugin's own or the debug world's).
    fn scouts(&self) -> Option<&Far> {
        let make = || {
            let real = self.pipeline.as_ref().filter(|p| self.dim.is_vanilla() && (p.generator.seen_from_above() || self.dim != super::dim::Dim::Overworld && p.generator.is_noise()))?;
            let settings = super::gen_settings_of(&self.dir);
            let super::dimgen::Terrain::Noise(n) = super::dimgen::terrain(settings.as_ref(), self.dim).ok()?? else { return None };
            let g = n.generator(super::dimgen::seed(settings.as_ref()), self.dim).ok()?;
            // (Half of them, and no fewer than two where there are three: one alone leaves cores idle.)
            Some(Far::scouts(g, self.gen_threads.div_ceil(2), real))
        };
        self.scouts.get_or_init(make).as_ref()
    }

    /// What chunks look like from afar, wherever they are, in the order asked for: as they are if
    /// they are loaded or saved, else surface chunks, which never become part of the world.
    /// Waits until all of them are made, or `stopped` says that nobody wants them any more.
    pub fn look_from_afar(&self, wanted: &[ChunkPos], stopped: &dyn Fn() -> bool) -> Result<Vec<Arc<Chunk>>, String> {
        self.look_from_farther(wanted, 0, stopped)
    }

    /// `look_from_afar` for land where only one column in so many shows: the columns are `1 << shift`
    /// blocks apart (up to `pipeline::COARSEST`), and `wanted` counts in chunks as many times as wide.
    /// One of them costs about as much as one chunk. What stands on the land is coarse as well: there
    /// is as much forest as in the real one, of fewer and wider trees. Structures are the real ones.
    pub fn look_from_farther(&self, wanted: &[ChunkPos], shift: u32, stopped: &dyn Fn() -> bool) -> Result<Vec<Arc<Chunk>>, String> {
        let coarse: Vec<ChunkPos> = wanted.iter().map(|p| Pipeline::coarse(shift, p.x, p.z)).collect();
        let wanted = &coarse[..];
        let far = self.scouts().ok_or("the land of this dimension cannot be seen from afar")?;
        let mut seen: Vec<Option<Arc<Chunk>>> = vec![None; wanted.len()];
        // (The smallest square round all of them.)
        let span = |f: fn(&ChunkPos) -> i32| (wanted.iter().map(f).min().unwrap_or(0), wanted.iter().map(f).max().unwrap_or(0));
        let ((x0, x1), (z0, z1)) = (span(|p| p.x), span(|p| p.z));
        let center = ChunkPos { x: x0 + (x1 - x0) / 2, z: z0 + (z1 - z0) / 2 };
        let radius = (x1 - center.x).max(z1 - center.z);
        loop {
            far.look(center, radius, self.now());
            for (pos, seen) in wanted.iter().zip(&mut seen).filter(|(_, s)| s.is_none()) {
                *seen = if shift == 0 { self.glimpse(far, *pos) } else { self.glimpse_coarse(far, *pos, shift) };
            }
            if seen.iter().all(|s| s.is_some()) {
                return Ok(seen.into_iter().flatten().collect());
            }
            if stopped() {
                return Err("it took too long, or nobody wants it any more".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }

    /// One chunk of `look_from_afar`, if it is there already; else it is on its way.
    fn glimpse(&self, far: &Far, pos: ChunkPos) -> Option<Arc<Chunk>> {
        if let Some(c) = self.chunk_if_loaded(pos) {
            return Some(c);
        }
        if let Some(f) = far.state.chunks.lock().get(&pos) {
            return Some(f.chunk.glance());
        }
        if far.state.awaited(pos, 0) {
            return None;
        }
        if let Some(c) = self.load_for(far, pos) {
            return Some(Arc::new(c));
        }
        far.ask(pos, 0).map(|f| f.chunk.glance())
    }

    /// A saved chunk as it is shown to those who are far away.
    fn load_for(&self, far: &Far, pos: ChunkPos) -> Option<Chunk> {
        // (Not where one looks from below as well: under the End's islands it is dark.)
        if far.pipeline.whole {
            return self.load(pos);
        }
        let mut c = self.load_part(pos, true)?.0;
        hollow::hollow(&mut c);
        Some(c)
    }

    /// The same for a coarse one, with what is loaded or saved in it as that is.
    fn glimpse_coarse(&self, far: &Far, pos: ChunkPos, shift: u32) -> Option<Arc<Chunk>> {
        let made = far.state.chunks.lock().get(&pos).cloned();
        let made = made.or_else(|| far.ask(pos, 0))?.chunk.glance();
        let (side, z0) = (1 << shift, pos.z << shift);
        let x0 = (pos.x - Pipeline::coarse(shift, 0, 0).x) << shift;
        let mut out: Option<Chunk> = None;
        for i in 0..side * side {
            let at = ChunkPos { x: x0 + i % side, z: z0 + i / side };
            let there = self.chunk_if_loaded(at).or_else(|| {
                self.saved(at).then(|| self.load_for(far, at))?.map(Arc::new)
            });
            if let Some(c) = there {
                out.get_or_insert_with(|| (*made).clone()).take_columns(&c, shift, (i % side) as usize, (i / side) as usize);
            }
        }
        Some(out.map_or(made, Arc::new))
    }

    /// The blocks of a chunk that is at hand, for the world or for those who see it from afar.
    pub fn glance(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        if let Some(l) = self.loaded(pos) {
            return Some(l.chunk.glance());
        }
        let f = self.far.as_ref()?.state.chunks.lock().get(&pos)?.clone();
        // (A player comes near: they get three real chunks beside it.)
        Some(f.chunk.glance_first())
    }

    /// How many sections of it there are up to the highest with a block in it.
    pub(super) fn sections_filled(&self, pos: ChunkPos) -> Option<usize> {
        if let Some(l) = self.loaded(pos) {
            return Some(l.chunk.filled());
        }
        self.far.as_ref()?.state.chunks.lock().get(&pos).map(|f| f.chunk.filled())
    }

    /// Java chunk packet tail for a chunk far from the player, if it is ready.
    pub fn java_far_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<JavaChunk>> {
        if self.far.is_none() {
            return self.java_chunk_ready(pos);
        }
        self.packed_far(pos, packing::JAVA_FAR, |l| self.java_encoded(l, pos), |f| f.java.read().clone()).map(|(e, _)| e)
    }

    /// Bedrock chunk packet tail for a chunk far from the player, if it is ready, and what it was
    /// made from if that is not the real chunk.
    pub fn bedrock_far_ready(self: &Arc<Self>, pos: ChunkPos) -> Option<(Arc<BedrockChunk>, Option<Arc<FarChunk>>)> {
        if self.far.is_none() {
            return self.bedrock_chunk_ready(pos).map(|e| (e, None));
        }
        self.packed_far(pos, packing::BEDROCK_FAR, |l| self.bedrock_encoded(l, pos), |f| f.bedrock.read().clone())
    }

    /// `java_far_ready` for a chunk near a player who comes by before the real one is made: it
    /// is shown as it looks from afar meanwhile. None where nothing has to be made.
    pub fn java_meanwhile(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<JavaChunk>> {
        if self.to_be_made(pos) { self.java_far_ready(pos) } else { None }
    }

    /// The same for Bedrock.
    pub fn bedrock_meanwhile(self: &Arc<Self>, pos: ChunkPos) -> Option<(Arc<BedrockChunk>, Option<Arc<FarChunk>>)> {
        if self.to_be_made(pos) { self.bedrock_far_ready(pos) } else { None }
    }

    /// Whether the player at `center` is in such a hurry that what they see is not made in time.
    pub fn outrun(&self, center: ChunkPos) -> bool {
        self.far.as_ref().is_some_and(|f| f.behind()) && self.views.all().iter().any(|v| v.hurries() && v.has(center, 0))
    }

    fn to_be_made(&self, pos: ChunkPos) -> bool {
        self.far.is_some() && !self.is_loaded(pos) && !self.saved(pos)
    }

    fn packed_far<T>(self: &Arc<Self>, pos: ChunkPos, what: u8, live: impl Fn(&super::LiveChunk) -> Option<T>, far: impl Fn(&FarChunk) -> Option<T>) -> Option<(T, Option<Arc<FarChunk>>)> {
        let state = &self.far.as_ref()?.state;
        loop {
            let there = self.loaded(pos);
            let seen = if there.is_none() { state.chunks.lock().get(&pos).cloned() } else { None };
            if let Some(e) = there.as_ref().and_then(|l| live(l)).or_else(|| far(seen.as_ref()?)) {
                if let Some(f) = &seen {
                    f.sent.store(self.now(), Ordering::Relaxed);
                }
                return Some((e, seen));
            }
            if there.is_none() && seen.is_none() && !self.saved(pos) {
                // To be made; `chunks_ready` tells when it is.
                if state.awaited(pos, what) || self.far_source(pos, what).is_none() {
                    return None;
                }
            }
            if !self.pack(pos, what) {
                return None;
            }
        }
    }

    /// Put what the chunk looks like from afar into the form for either edition, if it is there.
    pub(super) fn pack_far(&self, pos: ChunkPos, java: bool, bedrock: bool) {
        match self.far_source(pos, 0) {
            Some(Ok(live)) => {
                if java {
                    self.java_encode(live.clone(), pos);
                }
                if bedrock {
                    self.bedrock_encode(live, pos);
                }
            }
            Some(Err(f)) => {
                f.sent.store(self.now(), Ordering::Relaxed);
                let chunk = f.chunk.glance();
                self.encode_far(&f, &chunk, pos, java, bedrock);
                // Nothing else reads it but the makers of the chunks beside it, once.
                drop(chunk);
                f.chunk.put_away();
            }
            None => {}
        }
    }

    /// A surface chunk as it goes out to Java (None: as it is), and from which height on it has one biome
    /// in place of several (`high_air`).
    fn for_java(&self, chunk: &Chunk) -> (Option<Chunk>, i32) {
        if !self.has_plain_air() {
            return (None, super::high_air::NOWHERE);
        }
        let (out, plain_from) = super::high_air::leave_out(chunk, None);
        (super::tinted::leave_out(chunk, out), plain_from)
    }

    /// Make the packets of a surface chunk that are not there. `chunk`: what is in it.
    fn encode_far(&self, f: &FarChunk, chunk: &Chunk, pos: ChunkPos, java: bool, bedrock: bool) {
        // (Made anew if biomes put on another look meanwhile.)
        let looks = crate::data::biome_looks::changes();
        if java && f.java.read().is_none() {
            let (out, plain_from) = self.for_java(chunk);
            let e = Arc::new(JavaChunk { plain_from, ..JavaChunk::build(out.as_ref().unwrap_or(chunk), self.compression_level, true, self.java_raw_below) });
            let mut place = f.java.write();
            *place = (looks == crate::data::biome_looks::changes()).then_some(e);
        }
        if bedrock && f.bedrock.read().is_none() {
            let e = Arc::new(BedrockChunk::build(chunk, self.compression_level, true, pos));
            let mut place = f.bedrock.write();
            *place = (looks == crate::data::biome_looks::changes()).then_some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::GenOptions;
    use crate::world::chunk;
    use crate::world::light::LightView;
    use crate::world::view::Viewer;
    use std::time::{Duration, Instant};

    /// Poll until every chunk of the square is ready (surface chunks arrive on threads).
    fn wait_far(w: &Arc<World>, center: ChunkPos, r: i32) -> Duration {
        let t = Instant::now();
        loop {
            let mut left = 0;
            for dz in -r..=r {
                for dx in -r..=r {
                    left += w.java_far_ready(ChunkPos { x: center.x + dx, z: center.z + dz }).is_none() as i32;
                }
            }
            if left == 0 {
                return t.elapsed();
            }
            assert!(t.elapsed() < Duration::from_secs(120), "{left} surface chunks never arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Surface chunks are made on request, lit, encoded for both editions, dropped when no
    /// player is near, made again on the next request, and give way to real chunks.
    #[test]
    fn far_cache_lifecycle() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // (One worker: what grows over from the chunks beside one goes by which of them was made first, as in
        // vanilla, and two workers do not always make them in the same order.)
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 1, far: Some(FarOptions { real_distance: 3, view_distance: 6 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        assert_eq!(w.far_options(), Some(FarOptions { real_distance: 3, view_distance: 6 }));
        let center = ChunkPos { x: 40, z: -30 };
        let loaded = w.loaded_chunks();
        w.save_all();
        let mut player = Viewer::default();
        player.look_far(&w, center, 3, 6);
        let took = wait_far(&w, center, 6);
        // (A worker hands its chunk in first and crosses it off the list right after.)
        let t = Instant::now();
        while w.far_stats().unwrap().2 > 0 && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let (held, slots, wanted) = w.far_stats().unwrap();
        eprintln!("169 surface chunks in {:.0} ms; cache {held}, pipeline slots {slots}", took.as_secs_f64() * 1e3);
        assert_eq!((held, wanted), (169, 0));
        // Nothing of it is in the world: no chunk is loaded, nothing is saved. (One that the search
        // for a spawn point looked at may have gone meanwhile, as on a slow Windows machine.)
        assert!(w.loaded_chunks() <= loaded, "{} of {loaded}", w.loaded_chunks());
        assert_eq!(w.save_all(), 0);
        // A surface chunk has ground, sky light above it and none deep inside it.
        let f = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        let seen = f.chunk.glance();
        let top = seen.heightmaps.get(chunk::HM_WORLD_SURFACE, 0) as i32;
        assert!(top > 64, "ground at {top}");
        assert_eq!(seen.light(true, 0, top + 16 + 1, 0), 15);
        assert_eq!(seen.light(true, 0, 16 + 8, 0), 0);
        assert!(w.bedrock_far_ready(center).is_some());
        // The player goes far away: at the next clean-up everything here is dropped.
        player.look_far(&w, ChunkPos { x: 500, z: 500 }, 3, 6);
        w.unload_idle(1000);
        // (Chunks a worker is busy with stay until the clean-up after.)
        let t = Instant::now();
        while w.far_stats().unwrap() != (0, 0, 0) {
            assert!(t.elapsed() < Duration::from_secs(20), "left: {:?}", w.far_stats());
            std::thread::sleep(Duration::from_millis(20));
            w.unload_idle(1000);
        }
        // And comes back once it does not even lie on the disk any more: it is all made again, the same.
        w.far.as_ref().unwrap().state.left.lock().clear();
        player.look_far(&w, center, 3, 6);
        wait_far(&w, center, 6);
        let again = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        let again = again.chunk.glance();
        let both = seen.sections.iter().zip(again.sections.iter());
        let other: usize = both.map(|(a, b)| (0..4096).filter(|&i| a.blocks.get(i) != b.blocks.get(i)).count()).sum();
        assert_eq!(other, 0, "blocks are others");
        // Part of it is dropped while the rest stays; the dropped part is made again.
        w.far.as_ref().unwrap().viewers.lock().clear();
        player.look_far(&w, ChunkPos { x: center.x + 10, z: center.z }, 3, 6);
        w.unload_idle(1000);
        let (held, _, _) = w.far_stats().unwrap();
        assert!(held > 0 && held < 169, "{held} kept");
        player.look_far(&w, center, 3, 6);
        wait_far(&w, center, 6);
        // The real chunk, once made, is what far viewers get too.
        let real = w.read_chunk(center, |c| c.clone());
        assert!(w.far.as_ref().unwrap().state.chunks.lock().get(&center).is_none());
        let shown = w.java_far_ready(center).unwrap();
        let direct = w.java_chunk_ready(center).unwrap();
        assert!(Arc::ptr_eq(&shown, &direct));
        // A tower is built on it, at its very side.
        let (gold, base) = (crate::data::blocks::registry().block("gold_block").unwrap().default, real.heightmaps.get(chunk::HM_WORLD_SURFACE, 0) as i32 + crate::world::min_y());
        (base..base + 60).for_each(|y| _ = w.set_block(center.x * 16, y, center.z * 16, gold));
        let real = w.read_chunk(center, |c| c.clone());
        // Saved and unloaded, it is shown from disk without being loaded again.
        assert!(w.save_all() >= 1);
        w.unload_idle(0);
        assert!(!w.is_loaded(center));
        assert!(w.java_far_ready(center).is_some());
        assert!(!w.is_loaded(center));
        let from_disk = w.far.as_ref().unwrap().state.chunks.lock().get(&center).unwrap().clone();
        assert_eq!(from_disk.chunk.glance().heightmaps, real.heightmaps);
        assert!((base..base + 60).all(|y| from_disk.chunk.glance().at(0, y, 0) == gold), "the tower from afar");
        // Of what is under the ground, only as much as can be seen: a fraction of the packet.
        let (seen, whole) = (w.bedrock_far_ready(center).unwrap().0, BedrockChunk::build(&real, 1, true, center));
        let bytes = |b: &BedrockChunk| b.spliced.deflated.len();
        eprintln!("a saved chunk: {} bytes from afar, {} in full", bytes(&seen), bytes(&whole));
        assert!(bytes(&seen) * 2 < bytes(&whole), "{} bytes from afar, {} in full", bytes(&seen), bytes(&whole));
        // Packed away once it was sent, and without its packet after a while.
        assert!(from_disk.chunk.is_stowed());
        w.far.as_ref().unwrap().stow(w.now() + 100, 60);
        assert!(from_disk.bedrock.read().is_none());
        assert!(w.bedrock_far_ready(center).is_some());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a player saw lies on the disk once they have gone, for an hour or until it was made for real.
    #[test]
    fn who_comes_back_finds_what_they_saw() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: Some(FarOptions { real_distance: 2, view_distance: 5 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let (center, elsewhere) = (ChunkPos { x: 40, z: -30 }, ChunkPos { x: 500, z: 500 });
        let far = w.far.as_ref().unwrap();
        let all = || (-5..=5).flat_map(|z| (-5..=5).map(move |x| ChunkPos { x: center.x + x, z: center.z + z }));
        let mut player = Viewer::default();
        player.look_far(&w, center, 2, 5);
        wait_far(&w, center, 5);
        let sent = |p: ChunkPos| {
            let c = w.seen_from_afar(p).unwrap();
            let (java, bedrock) = (w.java_far_ready(p).unwrap(), w.bedrock_far_ready(p).unwrap().0);
            (java.spliced.adler, bedrock.spliced.adler, bedrock.raw_len, c.sections.iter().map(|s| (0..4096).map(|i| s.blocks.get(i)).collect::<Vec<_>>()).collect::<Vec<_>>())
        };
        let before: Vec<_> = all().map(sent).collect();
        // (Nothing is left to do for the chunks around them.)
        let gone = |player: &mut Viewer, now: u32| {
            player.look_far(&w, elsewhere, 2, 5);
            far.viewers.lock().clear();
            far.evict(std::iter::empty(), now);
            far.state.chunks.lock().len()
        };
        let now = w.now();
        assert_eq!(gone(&mut player, now), 0, "nothing lies open for nobody");
        assert!(all().all(|p| far.state.left.lock().contains_key(&p)));
        // Back again, they are there at once and the same: nobody has to make them.
        player.look_far(&w, center, 2, 5);
        for p in all() {
            assert!(far.state.find(p).is_some() && !far.state.left.lock().contains_key(&p));
        }
        assert!(before == all().map(sent).collect::<Vec<_>>(), "something looks another way");
        assert_eq!(gone(&mut player, now), 0);
        // One that was made for real meanwhile is shown as it is.
        w.read_chunk(center, |_| ());
        assert!(!far.state.left.lock().contains_key(&center), "what it looked like is out of date");
        // What is built there meanwhile is seen by who comes back, and by who does so again.
        let gold = crate::data::blocks::registry().block("gold_block").unwrap().default;
        (200..260).for_each(|y| _ = w.set_block(center.x * 16 + 3, y, center.z * 16 + 3, gold));
        assert!(w.save_all() >= 1);
        w.unload_idle(0);
        assert!(!w.is_loaded(center));
        for _ in 0..2 {
            player.look_far(&w, center, 2, 5);
            wait_far(&w, center, 5);
            let c = w.seen_from_afar(center).unwrap();
            assert!((200..260).all(|y| c.at(3, y, 3) == gold), "the tower is missing");
            drop(c);
            assert_eq!(gone(&mut player, now), 0);
            assert!(!far.state.left.lock().contains_key(&center), "its file has it");
        }
        let held = far.state.left.lock().len();
        assert!(held > 100, "{held}");
        // After an hour they go from the disk as well.
        far.evict(std::iter::empty(), now + LEFT_SECS - 1);
        assert_eq!(far.state.left.lock().len(), held);
        far.evict(std::iter::empty(), now + LEFT_SECS);
        assert_eq!(far.state.left.lock().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A surface chunk is stowed away and has its packet when others hear of it. The packets go once the
    /// only player who sees it has them, stay while another does, and are the same when made again.
    #[test]
    fn a_far_chunk_is_small_and_ready_when_it_comes() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-small-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: Some(FarOptions { real_distance: 2, view_distance: 6 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        w.plain_high_air(true);
        let center = ChunkPos { x: 40, z: -30 };
        // (Where another test gives a biome another look meanwhile, packets go and are made anew.)
        let looks = crate::data::biome_looks::changes();
        let calm = || looks == crate::data::biome_looks::changes();
        let mut player = Viewer::default();
        player.look_far(&w, center, 2, 6);
        let list: Vec<ChunkPos> = (-4..=4).flat_map(|z| [4, 5, 6].map(|x| ChunkPos { x: center.x + x, z: center.z + z })).collect();
        let state = &w.far.as_ref().unwrap().state;
        let there = |p: ChunkPos| state.chunks.lock().get(&p).cloned();
        for (i, &p) in list.iter().enumerate() {
            // (Every third is asked for by both editions.)
            assert!(w.java_far_ready(p).is_none());
            assert!(i % 3 != 0 || w.bedrock_far_ready(p).is_none());
        }
        let t = Instant::now();
        let leaves = |s: u16| crate::data::blocks::registry().block_of(s).name.ends_with("_leaves");
        let mut trees = 0;
        for (i, &p) in list.iter().enumerate() {
            let f = loop {
                match there(p) {
                    Some(f) => break f,
                    None => std::thread::sleep(Duration::from_millis(1)),
                }
                assert!(t.elapsed() < Duration::from_secs(120), "{p:?} never came");
            };
            assert!(f.chunk.is_stowed(), "{p:?}");
            // (Both may have been asked for when the maker had looked already: then the second is made as before.)
            let sent = f.java.read().clone();
            assert!(sent.is_some() || !calm(), "{p:?}");
            let c = f.chunk.glance();
            // Leaves look for their tree in the first tick of a chunk, and this one never has any.
            trees += (0..256).any(|i| (60..200).any(|y| leaves(c.at(i & 15, y, i >> 4)))) as usize;
            assert!(c.fresh.is_none(), "{p:?}");
            let (out, plain_from) = w.for_java(&c);
            let e = JavaChunk::build(out.as_ref().unwrap_or(&c), w.compression_level, true, w.java_raw_below);
            if let Some(sent) = sent.filter(|_| calm()) {
                assert_eq!((sent.plain_from, sent.spliced.len, sent.spliced.adler), (plain_from, e.spliced.len, e.spliced.adler), "{p:?}");
            }
            if i % 3 == 0 {
                let sent = loop {
                    match w.bedrock_far_ready(p) {
                        Some((e, _)) => break e,
                        None => std::thread::sleep(Duration::from_millis(1)),
                    }
                };
                let e = BedrockChunk::build(&c, w.compression_level, true, p);
                assert!((sent.sub_chunk_count, sent.spliced.len, sent.spliced.adler) == (e.sub_chunk_count, e.spliced.len, e.spliced.adler) || !calm(), "{p:?}");
            }
        }
        assert!(trees > 0, "nothing in them would tick");
        // Somebody else comes near some of them.
        let packed = || list.iter().filter(|p| there(**p).unwrap().java.read().is_some()).count();
        assert!(packed() == list.len() || !calm());
        let mut other = Viewer::default();
        other.look_far(&w, ChunkPos { x: center.x + 9, z: center.z + 10 }, 2, 6);
        w.have_gone(list.iter().copied());
        let left = packed();
        assert!(left > 0 && left < list.len() || !calm(), "{left}");
        drop(other);
        w.have_gone(list.iter().copied());
        assert_eq!(packed(), 0);
        let c = there(list[0]).unwrap();
        while w.java_far_ready(list[0]).is_none() {
            assert!(t.elapsed() < Duration::from_secs(120), "it is not made again");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(Arc::ptr_eq(&c, &there(list[0]).unwrap()) && c.chunk.is_stowed());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Nether and the End have no surface to go by: what is seen of them from afar is the land
    /// one finds on arrival, block for block. (But for the blocks at a chunk's edge that depend on
    /// which neighbour was decorated first.)
    #[test]
    fn the_nether_and_the_end_from_afar_are_the_real_ones() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        use crate::world::dim::Dim;
        let dir = std::env::temp_dir().join(format!("flint-afar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
        let over = World::open_with(&dir, 1, 256, &opts).unwrap();
        // (In the End: among the outer islands.)
        for (dim, at) in [(Dim::Nether, ChunkPos { x: 20, z: -9 }), (Dim::End, ChunkPos { x: 80, z: 12 })] {
            let w = World::open_dimension(&over, dim);
            let wanted: Vec<ChunkPos> = (0..16).map(|i| ChunkPos { x: at.x + i % 4, z: at.z + i / 4 }).collect();
            let t = Instant::now();
            let seen = w.look_from_afar(&wanted, &|| t.elapsed() > Duration::from_secs(120)).unwrap();
            eprintln!("{dim:?}: 16 chunks from afar in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
            assert_eq!(w.loaded_chunks(), 0, "none of it is in the world");
            let (mut other, mut solid) = (0, 0);
            for (pos, far) in wanted.iter().zip(&seen) {
                let real = w.read_chunk(*pos, |c| c.clone());
                for y in dim.min_y()..dim.max_y() {
                    for i in 0..256 {
                        let (a, b) = (far.at(i & 15, y, i >> 4), real.at(i & 15, y, i >> 4));
                        other += (a != b) as usize;
                        solid += (b != 0) as usize;
                    }
                }
            }
            eprintln!("{dim:?}: {other} of {solid} blocks are others");
            assert!(solid > 10_000, "{dim:?}: there is land");
            assert!(other * 500 < solid, "{dim:?}: {other} of {solid} blocks are others");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What was saved of the Nether and the End is shown as it was left, the dark undersides of
    /// islands and what was built inside too.
    #[test]
    fn the_saved_nether_and_end_from_afar_are_as_they_were_left() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        use crate::world::dim::Dim;
        let dir = std::env::temp_dir().join(format!("flint-afar-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
        let over = World::open_with(&dir, 1, 256, &opts).unwrap();
        let gold = crate::data::blocks::registry().block("gold_block").unwrap().default;
        // (In the End: in the middle of the great island.)
        for (dim, at) in [(Dim::Nether, ChunkPos { x: 20, z: -9 }), (Dim::End, ChunkPos { x: 0, z: 2 })] {
            let w = World::open_dimension(&over, dim);
            w.read_chunk(at, |_| ());
            for y in [20, 60] {
                w.set_block(at.x * 16 + 5, y, at.z * 16 + 5, gold);
            }
            let left = w.read_chunk(at, |c| c.clone());
            assert!(w.save_all() >= 1);
            w.unload_idle(0);
            let t = Instant::now();
            let seen = w.look_from_afar(&[at], &|| t.elapsed() > Duration::from_secs(120)).unwrap().remove(0);
            assert!(!w.is_loaded(at));
            for y in dim.min_y()..dim.max_y() {
                for i in 0..256 {
                    assert_eq!(seen.at(i & 15, y, i >> 4), left.at(i & 15, y, i >> 4), "{dim:?} {} {y} {}", i & 15, i >> 4);
                }
            }
            assert_eq!(seen.at(5, 20, 5), gold);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Coarse land is the real one, column for column: what stands there too, and what was built and
    /// saved or is loaded.
    #[test]
    fn coarse_land_has_what_was_built() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        use crate::world::dim::Dim;
        let dir = std::env::temp_dir().join(format!("flint-coarse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
        let over = World::open_with(&dir, 1, 256, &opts).unwrap();
        let gold = crate::data::blocks::registry().block("gold_block").unwrap().default;
        // (A village; in the End: among the outer islands.)
        for (dim, at) in [(Dim::Overworld, ChunkPos { x: -136, z: 32 }), (Dim::Nether, ChunkPos { x: 16, z: -16 }), (Dim::End, ChunkPos { x: 80, z: 8 })] {
            let w = if dim == Dim::Overworld { over.clone() } else { World::open_dimension(&over, dim) };
            let limit = Instant::now();
            let stopped = || limit.elapsed() > Duration::from_secs(120);
            let of: Vec<ChunkPos> = (0..64).map(|i| ChunkPos { x: at.x + i % 8, z: at.z + i / 8 }).collect();
            let fine = w.look_from_afar(&of, &stopped).unwrap();
            for shift in 1..=3 {
                let n = 8 >> shift;
                let wanted: Vec<ChunkPos> = (0..n * n).map(|i| ChunkPos { x: (at.x >> shift) + i % n, z: (at.z >> shift) + i / n }).collect();
                let look = || {
                    let t = Instant::now();
                    (w.look_from_farther(&wanted, shift, &stopped).unwrap(), t.elapsed().as_secs_f64() * 1e3)
                };
                let (seen, ms) = look();
                let (mut same, mut all, mut built, mut built_there) = (0, 0, 0, 0);
                let reg = crate::data::blocks::registry();
                let work = |s: u16| ["planks", "dirt_path", "cobblestone", "_log", "bricks", "purpur"].iter().any(|n| reg.block_of(s).name.contains(n));
                for i in 0..(128 >> shift) * (128 >> shift) {
                    let (x, z) = (i % (128 >> shift), i / (128 >> shift));
                    let far = &seen[((z >> 4) * n + (x >> 4)) as usize];
                    let near = &fine[(((z << shift) >> 4) * 8 + ((x << shift) >> 4)) as usize];
                    for y in dim.min_y()..dim.max_y() {
                        let (a, b) = (far.at(x & 15, y, z & 15), near.at(x << shift & 15, y, z << shift & 15));
                        same += (a == b && b != 0) as i32;
                        all += (b != 0) as i32;
                        built += work(b) as i32;
                        built_there += (work(a) && work(b)) as i32;
                    }
                }
                eprintln!("{dim:?}, {} blocks a column: {same} of {all} blocks the same, of what is built {built_there} of {built}; {ms:.0} ms", 1 << shift);
                assert!(same * 100 > all * 90, "{dim:?} {shift}: {same} of {all}");
                // Somebody builds a tower: loaded, then only saved.
                let there = ChunkPos { x: at.x + 5, z: at.z + 6 };
                w.read_chunk(there, |_| ());
                let y = dim.max_y() - 20 - shift as i32;
                w.set_block(there.x * 16 + 8, y, there.z * 16, gold);
                for loaded in [true, false] {
                    if !loaded {
                        w.save_all();
                        w.unload_idle(0);
                    }
                    assert_eq!(w.is_loaded(there), loaded);
                    let (x, z) = ((5 * 16 + 8) >> shift, (6 * 16) >> shift);
                    assert_eq!(look().0[((z >> 4) * n + (x >> 4)) as usize].at(x & 15, y, z & 15), gold, "{dim:?} {shift} loaded: {loaded}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A village shows from afar, where the real chunks have it (seed 12345 has one at
    /// chunk -134, 36): its paths and houses stand on the same ground in the surface chunks
    /// as in the real ones.
    #[test]
    fn villages_show_from_afar() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-village-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 3, view_distance: 10 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let village = ChunkPos { x: -134, z: 36 };
        Viewer::default().look_far(&w, ChunkPos { x: village.x + 8, z: village.z }, 3, 10);
        wait_far(&w, village, 2);
        let reg = crate::data::blocks::registry();
        let path = crate::world::worldgen::feature::level::block_index("dirt_path");
        let around: Vec<ChunkPos> = (-2..=2).flat_map(|dz| (-2..=2).map(move |dx| ChunkPos { x: village.x + dx, z: village.z + dz })).collect();
        let far: Vec<Arc<Chunk>> = around.iter().map(|p| w.far.as_ref().unwrap().state.chunks.lock().get(p).expect("a surface chunk").chunk.glance()).collect();
        assert!(around.iter().all(|p| !w.is_loaded(*p)));
        let paths = |c: &Chunk| c.sections.iter().map(|s| (0..4096).filter(|&i| reg.block_index(s.blocks.get(i)) == path).count()).sum::<usize>();
        let far_paths: usize = far.iter().map(|c| paths(c)).sum();
        // The real chunks of the same place.
        let (mut real_paths, mut same, mut columns) = (0, 0, 0);
        for (p, f) in around.iter().zip(&far) {
            let real = w.read_chunk(*p, |c| c.clone());
            real_paths += paths(&real);
            for i in 0..256 {
                columns += 1;
                same += (f.heightmaps.get(chunk::HM_WORLD_SURFACE, i) == real.heightmaps.get(chunk::HM_WORLD_SURFACE, i)) as usize;
            }
        }
        eprintln!("village: {far_paths} path blocks from afar, {real_paths} in the real chunks; {same} of {columns} columns the same height");
        assert!(real_paths >= 20, "the real village has paths ({real_paths})");
        assert!(far_paths * 10 >= real_paths * 9 && far_paths * 9 <= real_paths * 10, "paths from afar {far_paths}, real {real_paths}");
        // (Trees differ in places, and by which neighbour's trees were planted first.)
        assert!(same * 100 >= columns * 80, "{same} of {columns} columns the same height");
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Someone flies away from land that is still being made: it is given up for the land where they
    /// are, of which the nearest comes first in whatever order it was asked for. Back again, they get
    /// all of the first.
    #[test]
    fn surface_chunks_follow_the_player() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        const R: i32 = 9;
        let opts = GenOptions { structures: false, level_type: "normal".into(), seed: "12345".into(), threads: 1, far: Some(FarOptions { real_distance: 2, view_distance: R }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let square = |c: ChunkPos, r: i32| (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos { x: c.x + dx, z: c.z + dz })).collect::<Vec<_>>();
        let made = |list: &[ChunkPos]| {
            let chunks = w.far.as_ref().unwrap().state.chunks.lock();
            list.iter().filter(|p| chunks.contains_key(p)).count()
        };
        // (Asked for once each: nothing may be forgotten.)
        let ask = |list: &[ChunkPos]| list.iter().for_each(|p| drop(w.java_far_ready(*p)));
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !done() {
                assert!(t.elapsed() < Duration::from_secs(120), "{what}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let (a, b) = (ChunkPos { x: 40, z: -30 }, ChunkPos { x: 90, z: -30 });
        let (first, second) = (square(a, R), square(b, R));
        let mut player = Viewer::default();
        player.look_far(&w, a, 2, R);
        ask(&first);
        wait("nothing was made", &|| made(&first) > 5);
        player.look_far(&w, b, 2, R);
        ask(&second);
        let near = square(b, 3);
        wait("the nearest land never came", &|| made(&near) == near.len());
        let (behind, there) = (made(&first), made(&second));
        eprintln!("with the {} nearest there: {behind} made behind the player, {there} of {} around them", near.len(), second.len());
        assert!(behind < first.len() / 3, "{behind} made for nobody");
        assert!(there < second.len() * 2 / 3, "{there} made before the nearest were");
        wait("some of the land never came", &|| made(&second) == second.len());
        player.look_far(&w, a, 2, R);
        ask(&first);
        wait("some of the land never came to one who was back", &|| made(&first) == first.len());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Someone goes back and forth for a while: what is behind them is forgotten and asked for
    /// again while steps next to it wait and run. Every worker lives through it, and in the end
    /// all of the view is there.
    #[test]
    fn far_views_come_and_go() {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-far-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: false, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 2, view_distance: 5 }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let far = w.far.as_ref().unwrap();
        let workers = Arc::strong_count(&far.pipeline);
        let mut rng = fastrand::Rng::with_seed(7);
        let mut at = ChunkPos { x: 40, z: -30 };
        let end = Instant::now() + Duration::from_secs(4);
        let mut now = 0;
        while Instant::now() < end {
            at = ChunkPos { x: 40 + rng.i32(-9..=9), z: -30 + rng.i32(-9..=9) };
            for dz in -5..=5 {
                for dx in -5..=5 {
                    let _ = w.java_far_ready(ChunkPos { x: at.x + dx, z: at.z + dz });
                }
            }
            std::thread::sleep(Duration::from_millis(rng.u64(1..12)));
            // (By now nobody remembers the last place.)
            now += GONE_SECS;
            far.evict([(at, 5)].into_iter(), now);
            assert_eq!(Arc::strong_count(&far.pipeline), workers, "a worker died");
        }
        wait_far(&w, at, 5);
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn rss_mb() -> f64 {
        let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
        statm.split(' ').nth(1).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
    }

    /// Memory of a whole far view (run with --ignored --nocapture; FLINT_FAR_VIEW, default 32).
    #[test]
    #[ignore]
    fn far_memory() {
        let dir = std::env::temp_dir().join(format!("flint-farmem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r: i32 = std::env::var("FLINT_FAR_VIEW").ok().and_then(|v| v.parse().ok()).unwrap_or(32);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 3, far: Some(FarOptions { real_distance: 8, view_distance: r }), generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        let center = ChunkPos { x: 40, z: -30 };
        let mut player = Viewer::default();
        player.look_far(&w, center, 8, r);
        let before = rss_mb();
        let took = wait_far(&w, center, r);
        let n = (2 * r + 1) * (2 * r + 1);
        eprintln!("{n} surface chunks in {:.1} s; memory {:.0} MB -> {:.0} MB; stats {:?}", took.as_secs_f64(), before, rss_mb(), w.far_stats());
        let far = w.far.as_ref().unwrap();
        let (mut blocks, mut light, mut java) = (0usize, 0usize, 0usize);
        for f in far.state.chunks.lock().values() {
            let chunk = f.chunk.glance();
            let heap = |b: &chunk::Blocks| match b.look() {
                chunk::Inside::One(_) => 0,
                chunk::Inside::Many(palette, idx) => palette.len() * 2 + idx.size(),
            };
            blocks += chunk.sections.iter().map(|s| heap(&s.blocks) + heap(&s.biomes)).sum::<usize>();
            light += chunk.sky.iter().chain(chunk.block_light.iter()).filter(|l| l.uniform().is_none()).count() * 2048;
            java += f.java.read().as_ref().map_or(0, |j| j.raw.len() + j.spliced.deflated.len());
        }
        let mut extra = Vec::new();
        for f in far.state.chunks.lock().values() {
            crate::nbt::write_root(&f.chunk.glance().extra.see(), &mut extra);
        }
        eprintln!("extra per chunk as NBT: {} bytes; block entities {}", extra.len() / n as usize, far.state.chunks.lock().values().map(|f| f.chunk.glance().block_entities.len()).sum::<usize>());
        eprintln!("per surface chunk: blocks and biomes {} bytes, light {} bytes, Java packet {} bytes", blocks / n as usize, light / n as usize, java / n as usize);
        std::thread::sleep(Duration::from_secs(3));
        crate::memory::release();
        eprintln!("after settling: {:.0} MB; stats {:?}", rss_mb(), w.far_stats());
        far.state.chunks.lock().clear();
        crate::memory::release();
        eprintln!("without the cache (pipeline only): {:.0} MB", rss_mb());
        far.viewers.lock().clear();
        player.look_far(&w, ChunkPos { x: 5000, z: 5000 }, 3, 3);
        for _ in 0..5 {
            w.unload_idle(1000);
            std::thread::sleep(Duration::from_millis(200));
        }
        crate::memory::release();
        eprintln!("after dropping it all: {:.0} MB; stats {:?}", rss_mb(), w.far_stats());
        w.stop_generation();
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
