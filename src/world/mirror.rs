//! Land of a world that another machine runs, for a door to read (`docs/elastic-scaling.md`).
//!
//! A mirror is a `World` without generator, ticks or files. Connections ask it for chunks as they do
//! any other; what it does not have it asks the machine for ([`Ask`]), and hears of each chunk and
//! then of each change ([`News`]). The machine has a [`Feed`] for each world and door, which finds
//! out by itself what has changed: the game does nothing for it.
//!
//! Nothing is told before it is asked for, and a door lets go of what none of its players sees.

use super::chunk::{Blocks, Chunk, Inside, Light, Lit, Packed};
use super::dim::Dim;
use super::heights::Heights;
use super::view::View;
use super::*;
use crate::replay::codec::Bytes;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::hash::Hasher;
use tokio::sync::{broadcast, mpsc};

/// What a door asks of the land behind it.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Ask {
    /// To be told of a chunk from now on.
    Chunk { dim: Dim, pos: ChunkPos },
    /// No longer.
    LetGo { dim: Dim, all: Vec<ChunkPos> },
    /// One of its players sees this from now on, and nothing else.
    View { dim: Dim, id: u64, view: View },
    Unview { dim: Dim, id: u64 },
}

impl Ask {
    pub fn dim(&self) -> Dim {
        match *self {
            Ask::Chunk { dim, .. } | Ask::LetGo { dim, .. } | Ask::View { dim, .. } | Ask::Unview { dim, .. } => dim,
        }
    }
}

/// What a door is told of it.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum News {
    /// The first of each world, and whenever something of it is another.
    Facts(Box<Facts>),
    /// A chunk, or (not `whole`) what has changed in it. `relit`: what of its light may be another.
    Chunk { dim: Dim, pos: ChunkPos, whole: bool, relit: relight::Sections, parts: Bytes },
    /// Nobody sees it any more who was known to: who still wants it has to ask again.
    NotComing { dim: Dim, pos: ChunkPos },
}

/// What a world says of itself.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Facts {
    dim: Dim,
    flat_world: bool,
    debug: bool,
    seed: i64,
    /// The world spawn as it was set, and where the border leaves it.
    spawn: [SpawnPoint; 2],
    border: border::Edges,
    buries: bool,
    plain_air: bool,
    near: i32,
}

/// What makes a world a mirror.
pub(super) struct Mirror {
    asks: mpsc::UnboundedSender<Ask>,
}

impl Mirror {
    fn ask(&self, a: Ask) {
        // (Without a machine nothing comes any more, and the players are on their way out.)
        let _ = self.asks.send(a);
    }
}

// ---------------------------------------------------------------- a chunk in parts

const BLOCKS: u8 = 0;
const BIOMES: u8 = 1;
const SKY: u8 = 2;
const BLOCK_LIGHT: u8 = 3;
const HEIGHTS: u8 = 4;
const ENTITY: u8 = 5;
const NO_ENTITY: u8 = 6;

/// What a door knows of a chunk: a number for each part as it was told last.
#[derive(Default)]
struct Prints {
    parts: Box<[u64]>,
    entities: BTreeMap<u32, u64>,
}

fn print(b: &[u8]) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    h.write(b);
    h.finish()
}

fn put_values(v: &Blocks, out: &mut Vec<u8>) {
    match v.look() {
        Inside::One(v) => {
            out.push(0);
            out.extend(v.to_le_bytes());
        }
        Inside::Many(palette, idx) => {
            out.push(idx.bits);
            out.extend((palette.len() as u16).to_le_bytes());
            palette.iter().for_each(|v| out.extend(v.to_le_bytes()));
            idx.longs().iter().for_each(|v| out.extend(v.to_le_bytes()));
        }
    }
}

fn put_light(l: &Light, out: &mut Vec<u8>) {
    match l.look() {
        Lit::One(v) => out.extend([0, v]),
        _ => {
            out.push(1);
            l.write(out);
        }
    }
}

impl Prints {
    /// Writes what is not known of a chunk yet. Of its light only these sections can have changed.
    fn tell(&mut self, c: &Chunk, relit: relight::Sections, out: &mut Vec<u8>) {
        let (n, lights) = (c.sections.len(), c.sky.len());
        let first = self.parts.is_empty();
        if first {
            self.parts = vec![0; 2 * n + 2 * lights + 1].into();
        }
        let known = &mut self.parts;
        let mut part = |kind: u8, i: usize, at: usize, put: &dyn Fn(&mut Vec<u8>)| {
            let from = out.len();
            out.push(kind);
            out.extend((i as u16).to_le_bytes());
            put(out);
            let now = print(&out[from + 3..]);
            if !first && known[at] == now {
                out.truncate(from);
            }
            known[at] = now;
        };
        for (i, s) in c.sections.iter().enumerate() {
            part(BLOCKS, i, i, &|out| {
                [s.non_air, s.fluids, s.ticking].iter().for_each(|v| out.extend(v.to_le_bytes()));
                put_values(&s.blocks, out);
            });
            part(BIOMES, i, n + i, &|out| put_values(&s.biomes, out));
        }
        for (sky, kind, all, from) in [(true, SKY, &c.sky, 2 * n), (false, BLOCK_LIGHT, &c.block_light, 2 * n + lights)] {
            for (i, l) in all.iter().enumerate().filter(|(i, _)| first || relight::has(relit, sky, *i)) {
                part(kind, i, from + i, &|out| put_light(l, out));
            }
        }
        part(HEIGHTS, 0, 2 * n + 2 * lights, &|out| (0..4).for_each(|k| c.heightmaps.of(k).iter().for_each(|v| out.extend(v.to_le_bytes()))));
        self.entities.retain(|at, _| {
            let there = c.block_entities.contains_key(at);
            if !there {
                out.push(NO_ENTITY);
                out.extend(at.to_le_bytes());
            }
            there
        });
        for (at, be) in &c.block_entities {
            let from = out.len();
            out.push(ENTITY);
            out.extend(at.to_le_bytes());
            out.extend([0; 4]);
            nbt::write_root(be, out);
            let len = (out.len() - from - 9) as u32;
            out[from + 5..from + 9].copy_from_slice(&len.to_le_bytes());
            let now = print(&out[from + 9..]);
            if self.entities.insert(*at, now) == Some(now) {
                out.truncate(from);
            }
        }
    }
}

/// Reads what `Prints::tell` wrote. None: it is not what that writes.
struct Parts<'a>(&'a [u8]);

impl<'a> Parts<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn values(&mut self) -> Option<Blocks> {
        let [bits] = self.array()?;
        let n = self.u16()?;
        if bits == 0 {
            return Some(Blocks::one(n));
        }
        if bits > 16 || n == 0 {
            return None;
        }
        let palette: Vec<u16> = self.take(n as usize * 2)?.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let longs = self.take(Packed::words(bits, 4096) * 8)?.as_chunks().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
        let idx = Packed::from_words(bits, longs);
        let mut all = [0; 4096];
        idx.unpack(&mut all);
        all.iter().all(|&i| i < n).then(|| Blocks::many(palette, idx))
    }

    fn light(&mut self) -> Option<Light> {
        Some(match self.array()? {
            [0] => Light::one(self.array::<1>()?[0]),
            _ => Light::array(self.array()?),
        })
    }

    /// Put all of it where it belongs. Whether block entities were among it.
    fn apply(mut self, c: &mut Chunk) -> Option<bool> {
        let mut entities = false;
        while !self.0.is_empty() {
            let [kind] = self.array()?;
            if matches!(kind, ENTITY | NO_ENTITY) {
                entities = true;
                let at = self.u32()?;
                if kind == NO_ENTITY {
                    c.block_entities.remove(&at);
                } else {
                    let n = self.u32()? as usize;
                    let mut be = nbt::read_root(self.take(n)?).ok()?;
                    be.fit();
                    c.block_entities.insert(at, be);
                }
                continue;
            }
            let i = self.u16()? as usize;
            match kind {
                BLOCKS => {
                    let counts = [self.u16()?, self.u16()?, self.u16()?];
                    let blocks = self.values()?;
                    let s = c.sections.iter_mut().nth(i)?;
                    s.blocks = blocks;
                    [s.non_air, s.fluids, s.ticking] = counts;
                }
                BIOMES => c.sections.iter_mut().nth(i)?.biomes = self.values()?,
                SKY => *c.sky.iter_mut().nth(i)? = self.light()?,
                BLOCK_LIGHT => *c.block_light.iter_mut().nth(i)? = self.light()?,
                HEIGHTS => {
                    let mut all = Box::new([[0; 256]; 4]);
                    for v in all.as_flattened_mut() {
                        *v = self.u16()?;
                    }
                    c.heightmaps = Heights::Plain(all);
                }
                _ => return None,
            }
        }
        Some(entities)
    }
}

// ---------------------------------------------------------------- the machine's side

/// A chunk a door is told of.
struct Told {
    live: Arc<LiveChunk>,
    /// The number of the last change it was told of (`World::edits`).
    edit: u64,
    prints: Prints,
}

/// Tells one door of one world. It can be on any thread but the game's.
pub struct Feed {
    world: Arc<World>,
    told: FxHashMap<ChunkPos, Told>,
    /// Asked for and not there yet, in the order they were.
    wants: Vec<ChunkPos>,
    /// Somebody asked since the last look, or much came at once: all of them have to be looked at.
    look: bool,
    looked: Instant,
    ready: broadcast::Receiver<ChunkPos>,
    /// `World::edits` at the last look.
    edits: u64,
    facts: Option<Facts>,
    /// The views of its players, by the number the door has given them, and their numbers here.
    views: FxHashMap<u64, u64>,
}

/// So many chunks are told of at once, so that other things need not wait for long.
const AT_ONCE: usize = 24;

impl Feed {
    pub fn new(world: Arc<World>) -> Feed {
        let ready = world.chunks_ready();
        Feed { world, told: Default::default(), wants: Vec::new(), look: false, looked: Instant::now(), ready, edits: 0, facts: None, views: Default::default() }
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Chunk { pos, .. } => {
                self.told.remove(&pos);
                if !self.wants.contains(&pos) {
                    self.wants.push(pos);
                }
                self.look = true;
            }
            Ask::LetGo { all, .. } => all.iter().for_each(|p| {
                self.told.remove(p);
                self.wants.retain(|w| w != p);
            }),
            Ask::View { id, view, .. } => {
                let (here, was) = self.world.views.put(self.views.get(&id).copied(), view);
                self.views.insert(id, here);
                if was.is_none_or(|w| w.center != view.center)
                    && let Ok(rt) = tokio::runtime::Handle::try_current()
                {
                    let world = self.world.clone();
                    rt.spawn_blocking(move || world.fetch_around(view.center));
                }
            }
            Ask::Unview { id, .. } => {
                if let Some(here) = self.views.remove(&id) {
                    self.world.views.remove(here);
                }
            }
        }
    }

    /// Whether chunks are on their way, so that it is worth asking for news soon.
    pub fn waits(&self) -> bool {
        !self.wants.is_empty()
    }

    /// What the door does not know yet. To be told before anything the game said until now. True: there is
    /// more of it, for the next time.
    pub fn news(&mut self, out: &mut Vec<News>) -> bool {
        let Some(facts) = self.world.facts() else { return false };
        if self.facts.as_ref() != Some(&facts) {
            self.facts = Some(facts.clone());
            out.push(News::Facts(facts.into()));
        }
        self.changes(out);
        self.arrivals(out);
        self.look
    }

    fn changes(&mut self, out: &mut Vec<News>) {
        if self.told.is_empty() || self.world.edits_begun() == self.edits {
            return;
        }
        // (With the light that follows from the blocks.)
        self.edits = self.world.edits();
        let world = &self.world;
        for (&pos, t) in self.told.iter_mut() {
            if t.changed()
                && let Some((relit, parts)) = t.tell(world, pos)
            {
                out.push(News::Chunk { dim: world.dim, pos, whole: false, relit, parts });
            }
        }
    }

    fn arrivals(&mut self, out: &mut Vec<News>) {
        let mut came = FxHashSet::default();
        loop {
            match self.ready.try_recv() {
                Ok(p) => _ = came.insert(p),
                Err(broadcast::error::TryRecvError::Lagged(_)) => self.look = true,
                Err(_) => break,
            }
        }
        // (Now and then all, should one have come some other way.)
        let all = std::mem::take(&mut self.look) || !self.wants.is_empty() && self.looked.elapsed().as_millis() >= 500;
        if all {
            self.looked = Instant::now();
        } else if came.is_empty() {
            return;
        }
        let (world, told, look) = (&self.world, &mut self.told, &mut self.look);
        let (dim, mut n) = (world.dim, 0);
        self.wants.retain(|&pos| {
            if !(all || came.contains(&pos)) {
                return true;
            }
            if n == AT_ONCE {
                *look = true;
                return true;
            }
            let Some(live) = world.chunk_to_tell(pos) else {
                if world.views.contain(pos) {
                    return true;
                }
                out.push(News::NotComing { dim, pos });
                return false;
            };
            n += 1;
            let mut t = Told { live, edit: 0, prints: Prints::default() };
            let (relit, parts) = t.tell(world, pos).expect("all of it is new");
            out.push(News::Chunk { dim, pos, whole: true, relit, parts });
            told.insert(pos, t);
            false
        });
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.views.values().for_each(|&v| self.world.views.remove(v));
    }
}

impl Told {
    /// The number of its last change.
    fn now(&self) -> u64 {
        self.live.edit.load(Ordering::Acquire).max(self.live.relit.last())
    }

    fn changed(&self) -> bool {
        self.now() > self.edit
    }

    /// What is not known of it yet.
    fn tell(&mut self, world: &World, pos: ChunkPos) -> Option<(relight::Sections, Bytes)> {
        let (now, chunk) = loop {
            world.light_up_around(pos);
            let (now, edits) = (self.now(), self.live.edits.load(Ordering::Acquire));
            let chunk = self.live.chunk.glance();
            // (As in `java_encode`: the light has to be that of the blocks.)
            if !world.light_waits(pos) && self.live.edits.load(Ordering::Acquire) == edits {
                break (now, chunk);
            }
        };
        let relit = self.live.relit.since(self.edit);
        self.edit = now;
        let mut parts = Vec::new();
        self.prints.tell(&chunk, relit, &mut parts);
        (!parts.is_empty() || relit != relight::NONE).then_some((relit, Bytes(parts)))
    }
}

impl World {
    /// What it says of itself. None: it does not know its spawn yet.
    pub fn facts(&self) -> Option<Facts> {
        let spawn = self.spawn.spawn.lock();
        (!spawn.searching).then(|| Facts {
            dim: self.dim,
            flat_world: self.flat_world,
            debug: self.debug,
            seed: self.seed,
            spawn: [spawn.set, spawn.now],
            border: self.border(),
            buries: self.buries(),
            plain_air: self.has_plain_air(),
            near: self.near.load(Ordering::Relaxed),
        })
    }

    /// A chunk a door wants, if it is there; it is on its way otherwise, as long as a player sees it.
    fn chunk_to_tell(self: &Arc<Self>, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.packed(pos, packing::REAL, |_| Some(()))?;
        self.loaded(pos)
    }
}

// ---------------------------------------------------------------- the door's side

/// How a door has its chunks made ready for players.
#[derive(Clone, Copy)]
pub struct Packs {
    pub compression_level: u32,
    /// `network-compression-threshold` of Java's connections.
    pub java_threshold: i32,
}

impl World {
    /// The mirror of a world that says this of itself. It asks for what it needs there.
    pub fn mirror(facts: &Facts, packs: Packs, asks: mpsc::UnboundedSender<Ask>) -> Arc<World> {
        let [set, now] = facts.spawn;
        let spawn = Arc::new(SpawnCell { spawn: Mutex::new(Spawn { set, now, searching: false }), found: Condvar::new() });
        let clock = Arc::new(Clock { started: Instant::now(), now: AtomicU32::new(0) });
        let raw_below = if packs.java_threshold < 0 { usize::MAX } else { packs.java_threshold as usize };
        Self::mirror_with(facts, Mirror { asks }, spawn, Arc::new(border::Borders::new()), clock, packs.compression_level, raw_below)
    }

    /// Another dimension beside it. (What it really is the machine says before anybody goes there.)
    pub(super) fn mirror_beside(&self, m: &Mirror, dim: Dim) -> Arc<World> {
        let facts = Facts { dim, border: self.borders.get(dim), ..self.facts().expect("a mirror knows its spawn") };
        self.mirror_like(m, &facts)
    }

    fn mirror_like(&self, m: &Mirror, facts: &Facts) -> Arc<World> {
        Self::mirror_with(facts, Mirror { asks: m.asks.clone() }, self.spawn.clone(), self.borders.clone(), self.clock.clone(), self.compression_level, self.java_raw_below)
    }

    fn mirror_with(facts: &Facts, mirror: Mirror, spawn: Arc<SpawnCell>, borders: Arc<border::Borders>, clock: Arc<Clock>, compression_level: u32, java_raw_below: usize) -> Arc<World> {
        // (Nothing is ever there, and nobody reads or writes there.)
        let dir = PathBuf::from("the land is on another machine");
        let world = World::whole(Land {
            dim: facts.dim,
            flat_world: facts.flat_world,
            debug: facts.debug,
            safe_spawns: false.into(),
            template: Arc::new(Chunk::empty_in(0, facts.dim)),
            pipeline: None,
            flat_generator: OnceLock::new(),
            flat: None,
            flat_pipeline: None,
            far: None,
            scouts: OnceLock::new(),
            template_java: OnceLock::new(),
            template_bedrock: OnceLock::new(),
            java_raw_below,
            edits: AtomicU64::new(0),
            beside: Default::default(),
            shards: (0..SHARDS).map(|_| RwLock::default()).collect(),
            pending: (0..SHARDS).map(|_| Mutex::new(Default::default())).collect(),
            views: Default::default(),
            near: AtomicI32::new(-1),
            packing: packing::Packing::new(None),
            ready: Default::default(),
            saving: Mutex::new(()),
            store: RegionStore::shared(&facts.dim.folder(&dir).join("region")),
            dir,
            spawn,
            borders,
            compression_level,
            clock,
            portals: Mutex::new(HashMap::new()),
            owed: Default::default(),
            portals_known: Mutex::new(HashSet::new()),
            past: past::Known::new(true),
            travel: Default::default(),
            be_epoch: AtomicU32::new(0),
            game_time: AtomicU64::new(0),
            seed: facts.seed,
            gen_threads: 0,
            structures: false,
            changes: Changes::default(),
            burying: AtomicBool::new(false),
            plain_air: AtomicBool::new(false),
            follow: Default::default(),
            gate: Default::default(),
            deeds: Default::default(),
            division: Default::default(),
            mirror: Some(mirror),
            _lock: None,
        });
        world.hear_facts(facts);
        Arc::new(world)
    }

    fn hear_facts(&self, f: &Facts) {
        {
            let mut s = self.spawn.spawn.lock();
            [s.set, s.now] = f.spawn;
        }
        self.borders.set(self.dim, f.border);
        self.burying.store(f.buries, Ordering::Relaxed);
        self.plain_air.store(f.plain_air, Ordering::Relaxed);
        self.near.store(f.near, Ordering::Relaxed);
    }

    /// A mirror does not have this chunk: it asks for it, once.
    pub(super) fn ask_behind(&self, m: &Mirror, pos: ChunkPos) {
        if self.pending[pos.shard()].lock().insert(pos, None).is_none() {
            m.ask(Ask::Chunk { dim: self.dim, pos });
        }
    }

    /// One of a mirror's players sees this now, or (None) nothing of it any more.
    pub(super) fn view_behind(&self, id: u64, view: Option<View>) {
        if let Some(m) = &self.mirror {
            m.ask(match view {
                Some(view) => Ask::View { dim: self.dim, id, view },
                None => Ask::Unview { dim: self.dim, id },
            });
        }
    }

    /// Takes in what a chunk is, or what has become of it. An error: nobody can have said that.
    fn hear_chunk(&self, pos: ChunkPos, whole: bool, relit: relight::Sections, parts: &[u8]) -> Result<(), &'static str> {
        const WRONG: &str = "a chunk's parts cannot be read";
        let there = self.in_memory(pos);
        match there {
            Some(l) => {
                let entities = Parts(parts).apply(Arc::make_mut(&mut *l.chunk.write())).ok_or(WRONG)?;
                l.relit.note(self.next_edit(), relit);
                self.changed(&l);
                // (There is nowhere to save it.)
                l.dirty.store(false, Ordering::Relaxed);
                if entities {
                    self.be_epoch.fetch_add(1, Ordering::Relaxed);
                }
            }
            None if whole => {
                let mut c = Chunk::empty_in(0, self.dim);
                Parts(parts).apply(&mut c).ok_or(WRONG)?;
                self.insert(&mut self.shards[pos.shard()].write(), pos, Arc::new(c), false, false);
            }
            // (It was let go of while this was on its way.)
            None => return Ok(()),
        }
        if whole {
            self.pending[pos.shard()].lock().remove(&pos);
            let _ = self.packing.ready.send(pos);
        }
        Ok(())
    }

    /// The machine behind a mirror is another now: nothing is known of its land, and nobody looks at it.
    pub fn start_over(&self) {
        self.pending.iter().for_each(|p| p.lock().clear());
        for shard in &self.shards {
            let all: Vec<ChunkPos> = shard.read().keys().copied().collect();
            all.into_iter().for_each(|p| self.drop_chunk(shard.write(), p));
        }
    }

    /// Lets go of what no player of a mirror has seen for so many seconds, and says so.
    pub fn let_go_unseen(&self, secs: u32) -> usize {
        let Some(m) = &self.mirror else { return 0 };
        let (now, views) = (self.look_at_clock(), self.views.all());
        // (What lies beside what they see says which rock is buried.)
        let seen = |p: ChunkPos| views.iter().any(|v| v.has(p, 1));
        let mut all = Vec::new();
        for shard in &self.shards {
            let some: Vec<(ChunkPos, Arc<LiveChunk>)> = shard.read().iter().filter(|(p, _)| !seen(**p)).map(|(p, l)| (*p, l.clone())).collect();
            for (p, l) in some {
                if self.let_go_if(p, l, now, secs) {
                    all.push(p);
                }
            }
        }
        let n = all.len();
        if n > 0 {
            m.ask(Ask::LetGo { dim: self.dim, all });
        }
        n
    }
}

impl Worlds {
    /// A door's worlds take in what the machine says of its own.
    pub fn hear(&self, n: News) -> Result<(), &'static str> {
        match n {
            News::Facts(f) => match (self.opened(f.dim), &self.overworld.mirror) {
                (Some(w), _) => w.hear_facts(&f),
                (None, Some(m)) => {
                    self.others[f.dim.index() - 1].world.write().get_or_insert_with(|| self.overworld.mirror_like(m, &f));
                }
                _ => return Err("these worlds are no mirrors"),
            },
            News::Chunk { dim, pos, whole, relit, parts } => self.opened(dim).ok_or("a chunk of a world nobody spoke of")?.hear_chunk(pos, whole, relit, &parts.0)?,
            News::NotComing { dim, pos } => {
                let w = self.opened(dim).ok_or("a chunk of a world nobody spoke of")?;
                w.pending[pos.shard()].lock().remove(&pos);
                // (Whoever came back to it meanwhile asks again now.)
                let _ = w.packing.ready.send(pos);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::view::Viewer;

    /// A world and its mirror, with a feed between them that loses nothing.
    struct Both {
        real: Arc<World>,
        mirrors: Arc<Worlds>,
        feed: Feed,
        asks: mpsc::UnboundedReceiver<Ask>,
        told: usize,
    }

    impl Both {
        fn new(real: Arc<World>) -> Both {
            let mut feed = Feed::new(real.clone());
            let mut out = Vec::new();
            feed.news(&mut out);
            let [News::Facts(f)] = &out[..] else { panic!("the facts come first") };
            let (tx, asks) = mpsc::unbounded_channel();
            let mirror = World::mirror(f, Packs { compression_level: real.compression_level, java_threshold: 256 }, tx);
            Both { real, mirrors: Worlds::new(mirror), feed, asks, told: 0 }
        }

        fn mirror(&self) -> &Arc<World> {
            &self.mirrors.overworld
        }

        /// What was asked goes over, and the news come back.
        fn pass(&mut self) {
            let over = |b: Vec<u8>| b;
            let (mut a, mut b) = (crate::link::wire::End::new(None), crate::link::wire::End::new(None));
            while let Ok(q) = self.asks.try_recv() {
                let q = over(a.write(&q).unwrap());
                self.feed.ask(b.read(&q).unwrap());
            }
            let mut out = Vec::new();
            self.feed.news(&mut out);
            for n in out {
                let n = over(a.write(&n).unwrap());
                self.told += n.len();
                self.mirrors.hear(b.read(&n).unwrap()).unwrap();
            }
        }

        /// Players of both get the same of these chunks.
        fn compare(&self, all: &[ChunkPos]) {
            let m = self.mirror();
            for &p in all {
                let (a, b) = (self.real.chunk_if_loaded(p).unwrap(), m.chunk_if_loaded(p).unwrap_or_else(|| panic!("{p:?} never came")));
                assert_eq!(a.block_entities, b.block_entities, "{p:?}");
                for (i, (a, b)) in a.sections.iter().zip(b.sections.iter()).enumerate() {
                    assert_eq!((a.non_air, a.fluids, a.ticking), (b.non_air, b.fluids, b.ticking), "{p:?} {i}");
                    assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i)), "blocks {p:?} {i}");
                    assert!((0..4096).all(|i| a.biomes.get(i) == b.biomes.get(i)), "biomes {p:?} {i}");
                }
                for (i, (a, b)) in a.sky.iter().chain(a.block_light.iter()).zip(b.sky.iter().chain(b.block_light.iter())).enumerate() {
                    assert!(a.levels() == b.levels(), "light {p:?} {i}");
                }
                let j = |w: &World| (w.java_chunk(p).spliced.len, w.java_chunk(p).spliced.adler, w.java_chunk(p).hiding.guess, w.java_chunk(p).plain_from);
                assert_eq!(j(&self.real), j(m), "what Java players get of {p:?}");
                let k = |w: &World| (w.bedrock_chunk(p).sub_chunk_count, w.bedrock_chunk(p).spliced.len, w.bedrock_chunk(p).spliced.adler);
                assert_eq!(k(&self.real), k(m), "what Bedrock players get of {p:?}");
            }
        }
    }

    fn square(c: ChunkPos, r: i32) -> Vec<ChunkPos> {
        ready::around(c, r).collect()
    }

    /// Something a game does to a world.
    fn build(w: &World, rng: &mut fastrand::Rng, r: i32) {
        let states = registry().state_count() as u16;
        let [x, z] = std::array::from_fn(|_| rng.i32(-r * 16..(r + 1) * 16));
        let y = rng.i32(-64..120);
        match rng.u8(..10) {
            0 => {
                let (stone, air) = (ids::STONE, ids::AIR);
                let state = if rng.bool() { stone } else { air };
                for i in 0..rng.i32(1..400) {
                    w.set_block(x + i % 8, (y + i / 64).min(319), z + i / 8 % 8, state);
                }
            }
            1 => w.set_block_entity(x, y, z, "sign", Compound::of(vec![("n".into(), Tag::Int(rng.i32(..)))])),
            2 => {
                let b = rng.u8(..40);
                let at = rng.i32(-4..20) * 16;
                w.fill_biomes(ChunkPos::of_block(x, z), |_, y, _, was| if y >= at { b } else { was });
            }
            3 | 4 => _ = w.set_block(x, y, z, registry().block("glowstone").unwrap().default),
            5 => _ = w.set_block(x, y, z, ids::AIR),
            _ => _ = w.set_block(x, y, z, rng.u16(..states)),
        }
    }

    fn world(name: &str, opts: GenOptions) -> (PathBuf, Arc<World>) {
        let dir = std::env::temp_dir().join(format!("flint-mirror-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        (dir, w)
    }

    fn same_land(w: Arc<World>, buried: bool) {
        w.bury(buried);
        w.plain_high_air(buried);
        let mut b = Both::new(w.clone());
        let mut rng = fastrand::Rng::with_seed(5);
        let (here, r) = (ChunkPos { x: 0, z: 0 }, 3);
        let all = square(here, r);
        let mut player = Viewer::default();
        player.look(b.mirror(), here, r);
        // All of it comes, and nobody has to ask again.
        let t = Instant::now();
        all.iter().for_each(|&p| assert!(b.mirror().java_chunk_ready(p).is_none()));
        while !all.iter().all(|&p| b.mirror().is_loaded(p)) {
            b.pass();
            assert!(t.elapsed().as_secs() < 60, "a chunk never came");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let first = std::mem::take(&mut b.told);
        // (What rock is buried depends on all eight around a chunk.)
        let inner = square(here, r - 1);
        b.compare(&inner);
        for _ in 0..60 {
            (0..rng.usize(1..12)).for_each(|_| build(&w, &mut rng, r));
            b.pass();
            b.compare(&inner);
        }
        let small = std::mem::take(&mut b.told);
        b.pass();
        assert_eq!(b.told, 0, "nothing has changed");
        eprintln!("49 chunks: {first} bytes, 60 changes of them: {small}");
        // One block takes little: itself, and the shade it casts.
        w.set_block(3, 200, 3, ids::STONE);
        b.pass();
        assert!((1..80_000).contains(&b.told), "{}", b.told);
        // While the game goes on.
        std::thread::scope(|s| {
            let w = &w;
            let at_work = s.spawn(move || {
                let mut rng = fastrand::Rng::with_seed(6);
                (0..3000).for_each(|_| build(w, &mut rng, r));
            });
            while !at_work.is_finished() {
                b.pass();
            }
        });
        b.pass();
        b.compare(&inner);
        // They go elsewhere: what nobody sees goes, here and there.
        let there = ChunkPos { x: 40, z: 0 };
        player.look(b.mirror(), there, 1);
        assert!(b.mirror().let_go_unseen(0) >= 49);
        b.pass();
        assert!(b.feed.told.is_empty() && !b.mirror().is_loaded(here));
        w.set_block(3, 201, 3, ids::STONE);
        // And what they come back to is as it is now.
        player.look(b.mirror(), here, r);
        all.iter().for_each(|&p| assert!(b.mirror().java_chunk_ready(p).is_none()));
        while !all.iter().all(|&p| b.mirror().is_loaded(p)) {
            b.pass();
        }
        b.compare(&inner);
        drop(player);
        b.pass();
        assert!(b.feed.views.is_empty() && w.seen_by().is_empty());
    }

    #[test]
    fn a_door_has_the_same_land() {
        let (dir, w) = world("flat", GenOptions::flat());
        same_land(w, false);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same of generated land, which takes its time to come; rock that is buried is left out of it.
    #[test]
    fn a_door_has_the_same_generated_land() {
        if !Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            return eprintln!("skipped: no vanilla data");
        }
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
        let (dir, w) = world("normal", opts);
        same_land(w.clone(), true);
        w.stop_generation();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Who leaves before a chunk was made is told so, and gets it when they come back.
    #[test]
    fn what_nobody_sees_is_asked_for_again() {
        if !Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            return eprintln!("skipped: no vanilla data");
        }
        let opts = GenOptions { structures: false, level_type: "normal".into(), seed: "7".into(), threads: 1, far: None, generator_settings: None };
        let (dir, w) = world("again", opts);
        let mut b = Both::new(w.clone());
        let (here, there) = (ChunkPos { x: 300, z: 0 }, ChunkPos { x: 400, z: 0 });
        let mut player = Viewer::default();
        let mut ready = b.mirror().chunks_ready();
        player.look(b.mirror(), here, 1);
        assert!(b.mirror().java_chunk_ready(here).is_none());
        b.pass();
        player.look(b.mirror(), there, 1);
        b.pass();
        b.feed.look = true;
        b.pass();
        assert_eq!(ready.try_recv(), Ok(here), "so that whoever wants it again asks");
        assert!(!b.feed.waits());
        player.look(b.mirror(), here, 1);
        assert!(b.mirror().java_chunk_ready(here).is_none());
        let t = Instant::now();
        while !b.mirror().is_loaded(here) {
            b.pass();
            assert!(t.elapsed().as_secs() < 60, "a chunk never came");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // A block where nothing is at hand is air, and nobody waits for it.
        assert_eq!(b.mirror().get_block(9000, 70, 9000), ids::AIR);
        // Parts that are cut off are an error and not the end.
        for n in [1, 2, 5, 9] {
            assert!(b.mirror().hear_chunk(here, false, relight::NONE, &[0; 64][..n]).is_err());
        }
        w.stop_generation();
        let _ = std::fs::remove_dir_all(dir);
    }
}
