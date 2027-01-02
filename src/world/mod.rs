//! World storage: vanilla (Anvil) worlds on disk, chunks in memory.
//!
//! Chunks are loaded lazily from region files the first time anything asks for them and
//! unloaded again once idle (saved first if they changed). Chunks that do not exist on
//! disk share one immutable generated "template" chunk (copy-on-write), so roaming into
//! new terrain costs almost no RAM, and the template's network encoding is built once.
//! Saves use vanilla's 26.x format so the same world opens in vanilla and in Flint.

pub mod ahead;
pub mod areas;
pub mod border;
pub mod bricks;
pub mod building;
pub mod chunk;
pub mod copy;
pub mod deeds;
pub mod crossing;
pub mod datafix;
pub mod dim;
pub mod dimgen;
pub mod dimtype;
mod due;
pub mod disk;
pub mod encode;
mod flood;
mod frays;
pub mod light;
mod recent;
pub mod relight;
mod relit;
pub mod bulk;
pub mod made;
pub mod mirror;
pub mod missing;
mod old;
mod owed;
pub mod over;
mod past;
pub mod movers;
pub mod optimize;
pub mod far;
pub mod follow;
mod hollow;
mod lanes;
pub mod reveal;
mod heights;
pub mod high_air;
pub mod odds;
pub mod extra;
pub mod held;
pub mod flat;
mod packing;
pub mod pipeline;
mod read;
pub mod ready;
pub mod renew;
pub mod stow;
pub mod region;
pub mod safe_spawn;
pub mod sites;
mod slim;
pub mod ticks;
mod tinted;
mod tight;
mod veil;
pub mod view;
pub mod walks;
#[cfg(test)]
mod save_bench;
#[cfg(test)]
mod wire_bench;
pub mod buried;
pub mod gate;
pub mod worldgen;
mod written;
mod zoomed;

use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::net::deflate::{keep_buffer, take_buffer};
use crate::nbt::{self, Compound, Tag};
use chunk::Chunk;
use encode::{BedrockChunk, JavaChunk};
use parking_lot::{Condvar, Mutex, MutexGuard, RwLock};
use region::RegionStore;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// What chunks have room for, the same in every dimension: the lowest y and how many blocks
/// from there up. That is vanilla's overworld, and more where a data pack's dimension reaches
/// further. Settled as the world opens (`dim::install`), before there is any chunk.
/// Which heights a dimension has is another question: ask it (`Dim::min_y`, `Dim::contains_y`).
static ROOM: [AtomicI32; 2] = [AtomicI32::new(-64), AtomicI32::new(384)];

#[inline]
pub fn min_y() -> i32 {
    ROOM[0].load(Ordering::Relaxed)
}
#[inline]
pub fn height() -> i32 {
    ROOM[1].load(Ordering::Relaxed)
}
/// Make room for blocks from `low` up to `high`.
fn make_room(low: i32, high: i32) {
    let (low, high) = (low.min(min_y()), high.max(min_y() + height()));
    ROOM[0].store(low, Ordering::Relaxed);
    ROOM[1].store(high - low, Ordering::Relaxed);
}

/// The level.dat of a world made now.
fn new_level() -> Compound {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(NEW_LEVEL_DAT).read_to_end(&mut out).expect("built-in level.dat");
    nbt::read_root(&out).expect("built-in level.dat")
}

const SHARDS: usize = 64;

static NEW_LEVEL_DAT: &[u8] = include_bytes!("../assets/new_world/level.dat");
static NEW_WORLD_GEN: &[u8] = include_bytes!("../assets/new_world/world_gen_settings.dat");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub fn of_block(x: i32, z: i32) -> Self {
        Self { x: x >> 4, z: z >> 4 }
    }
    #[inline]
    fn shard(self) -> usize {
        // Cheap integer hash spreading neighbours across shards.
        let h = (self.x as u32).wrapping_mul(0x9E37_79B1) ^ (self.z as u32).wrapping_mul(0x85EB_CA77);
        (h >> 26) as usize % SHARDS
    }
}

/// How long a chunk's network encodings are kept after a player was sent one.
const ENCODED_SECS: u32 = 60;

/// The same where nobody else is within `NOBODY_NEAR` chunks of seeing it: no one will ask for it
/// again soon, and players who live far apart have some hundred such chunks each. (Most went as soon as
/// the player had them: `World::have_gone`.)
const ENCODED_SECS_ALONE: u32 = 3;
const NOBODY_NEAR: i32 = 2;

/// At most so many chunks are packed harder at once (`stow::Keep::harden`).
const HARDENED: usize = 1000;
/// And so many that stay open are laid close together (`stow::Keep::veil`, `close_up`): for a moment both copies
/// take memory, up to 10 KB each.
const CLOSED_UP: usize = 1000;

/// For so many rounds of `World::stow_idle` (five seconds each) nobody may have looked at a chunk that
/// is packed harder, if the game goes on elsewhere. (Who walks and sees 16 chunks far leaves none alone
/// that long ahead of them: it would be unpacked again at once.)
const LEFT_ALONE: u8 = 4;

/// So many chunks further than the game goes on, land is in memory: who flies there takes a
/// second or two, and it is read from the disk by then (`World::fetch_around`).
const AHEAD: i32 = 3;
/// And so many further it is packed no harder than what the game itself may unpack in passing.
const NEXT: i32 = 1;

/// An encoding that went to this many players was worth making small.
const MANY_USES: u32 = 8;

/// Tells how long the server has run.
struct Clock {
    started: Instant,
    /// Seconds, as of the last look.
    now: AtomicU32,
}

/// A loaded chunk plus its lazily built network encodings (one per edition).
pub struct LiveChunk {
    chunk: stow::Keep,
    java: RwLock<Option<Arc<JavaChunk>>>,
    bedrock: RwLock<Option<Arc<BedrockChunk>>>,
    /// When one of the encodings was last asked for.
    sent: AtomicU32,
    /// How often each of the encodings was sent ([`MANY_USES`] where none was made lately).
    java_uses: AtomicU32,
    bedrock_uses: AtomicU32,
    /// How often the contents have changed.
    edits: AtomicU32,
    /// Shares the template's encodings (never modified since it was generated).
    generated: AtomicBool,
    dirty: held::Dirty,
    last_used: AtomicU32,
    /// The worldgen heightmaps (WORLD_SURFACE_WG, OCEAN_FLOOR_WG) as vanilla's live chunk
    /// has them: made when first asked for and never updated, gone when the chunk unloads.
    wg_heights: Mutex<WgHeights>,
    /// The structures that reach into it (`sites`), found when first asked for.
    sites: std::sync::OnceLock<Box<[sites::Site]>>,
    /// For how many ticks players have been near (`getInhabitedTime`). It is saved when the
    /// chunk is for another reason, as in vanilla.
    inhabited: AtomicU64,
    /// What its blocks are to mobs that look for a way (`walks`), while some do.
    walks: RwLock<Option<Arc<walks::Walks>>>,
    /// The number of its last change (`World::edits`).
    edit: AtomicU64,
    /// Those with which its light changed.
    relit: relight::Relit,
    /// The `edit` after which its contents were laid out in cubes (`Chunk::settle`), or one
    /// of `FRESH` and `STAYING`.
    settled: AtomicU64,
    /// For how many rounds of `World::stow_idle` it has been so and not stowed away (`CALM`).
    calm: AtomicU8,
    /// It was only looked into to finish what its generation left to do.
    in_passing: AtomicBool,
    /// It was made ahead and nobody has come to it yet (`ahead`).
    unseen: AtomicBool,
    /// What its dice can come to (`odds`).
    odds: odds::Odds,
    /// The last round of each listener (`World::listen`) in which it changed.
    touched: [AtomicU32; 2],
}

/// Chunks whose blocks or biomes have changed since somebody began to listen, each named once, and
/// those that have come or gone.
#[derive(Default)]
struct Listener {
    /// The number of the round it listens in; 0 as long as nobody does.
    round: AtomicU32,
    heard: Mutex<Vec<ChunkPos>>,
    /// How many there are in `heard`.
    many: AtomicUsize,
}

/// Who listens for chunks that change: what is worked out before it is needed holds for all others.
#[derive(Clone, Copy)]
pub enum Ear {
    RandomTicks,
    Spawning,
}

/// Whether an encoding made now is worth making small, by the uses of the one before it. Land
/// that keeps changing (water that runs, leaves that fall) is encoded again and again, each
/// time for a player or two.
fn worth_it(uses: &AtomicU32) -> bool {
    uses.swap(0, Ordering::Relaxed) >= MANY_USES
}

/// Whether no more than one player sees a chunk or is `NOBODY_NEAR` chunks from it. (The game holds a
/// view for each beside that of their connection.)
fn only_one_near(views: &[view::View], p: ChunkPos) -> bool {
    views.iter().filter(|v| v.has(p, NOBODY_NEAR)).nth(2).is_none()
}

/// `LiveChunk::settled` of a chunk `World::stow_idle` has not come by yet, and of one it has
/// seen once. Many chunks are only loaded to be sent, and are stowed away the second time.
const FRESH: u64 = u64::MAX;
const STAYING: u64 = u64::MAX - 1;
/// A chunk that stays open and as it is for so many rounds (50 s) has what its rock is made of packed
/// (`Chunk::veil`), and what was looked up of that is let go of after as many. Whoever only comes through
/// is gone by then.
const CALM: u8 = 10;

impl LiveChunk {
    fn is_encoded(&self) -> bool {
        self.java.read().is_some() || self.bedrock.read().is_some()
    }

    /// Lay out a chunk in cubes that came from a file and was not changed since (`Chunk::settle`).
    fn settle_new(&self, at: zoomed::Spot) {
        let edit = self.edit.load(Ordering::Acquire);
        if self.settled.load(Ordering::Relaxed) >= STAYING && self.chunk.settle(at) {
            self.settled.store(edit, Ordering::Relaxed);
        }
    }

    fn new(chunk: Arc<Chunk>, now: u32) -> LiveChunk {
        LiveChunk {
            inhabited: AtomicU64::new(0),
            chunk: stow::Keep::new(chunk),
            java: RwLock::new(None),
            bedrock: RwLock::new(None),
            sent: AtomicU32::new(now),
            java_uses: AtomicU32::new(MANY_USES),
            bedrock_uses: AtomicU32::new(MANY_USES),
            edits: AtomicU32::new(0),
            generated: AtomicBool::new(false),
            dirty: held::Dirty::new(false),
            last_used: AtomicU32::new(now),
            wg_heights: Mutex::new([None, None]),
            sites: Default::default(),
            walks: RwLock::new(None),
            edit: AtomicU64::new(0),
            relit: Default::default(),
            settled: AtomicU64::new(FRESH),
            calm: AtomicU8::new(0),
            unseen: AtomicBool::new(false),
            in_passing: AtomicBool::new(false),
            odds: Default::default(),
            touched: Default::default(),
        }
    }

    /// Keep an encoding of the chunk as it was after so many `edits`, unless it has changed
    /// since then.
    fn keep_encoded<T>(&self, place: &RwLock<Option<Arc<T>>>, encoded: &Arc<T>, edits: u32) {
        let mut place = place.write();
        if self.edits.load(Ordering::Acquire) == edits {
            *place = Some(encoded.clone());
        }
    }

    /// Nobody will ask for the packets made of the chunk soon.
    fn drop_encoded(&self) {
        self.java.write().take();
        self.bedrock.write().take();
        self.java_uses.store(MANY_USES, Ordering::Relaxed);
        self.bedrock_uses.store(MANY_USES, Ordering::Relaxed);
    }

    /// The packets made of the chunk so far say something else than they would now.
    fn forget_encoded(&self) {
        #[cfg(test)]
        EDITS_HERE.set(EDITS_HERE.get() + 1);
        self.edits.fetch_add(1, Ordering::AcqRel);
        *self.java.write() = None;
        *self.bedrock.write() = None;
    }

    /// The chunk as it is now. Let go of it before changing a block in it.
    pub fn read(&self) -> impl std::ops::Deref<Target = Arc<Chunk>> + '_ {
        self.chunk.read()
    }

    /// Whether it has not changed since a change's number (`World::edits`).
    pub fn same_since(&self, edit: u64) -> bool {
        self.edit.load(Ordering::Acquire) <= edit
    }
}

/// The loaded chunks a run of block reads (`World::block_near`) has met: reading another block
/// of one of them takes no lookup. It holds the chunks themselves, not copies, so what changes
/// in the meantime is read as it is. Chunks in it do not unload: keep one for a tick at most,
/// or `forget` them.
pub struct Near {
    /// One place for each chunk of an area of 8 x 8.
    chunks: RefCell<[Option<(ChunkPos, Arc<LiveChunk>)>; 64]>,
    /// The places taken, a bit for each.
    taken: std::cell::Cell<u64>,
    /// The blocks read last, if they are kept (`Near::keeping`).
    read: Option<recent::Read>,
    /// The same by whole cubes (`Near::by_cubes`).
    cubes: Option<recent::Cubes>,
    /// Reads go through this thread's sheet (`over`).
    thinks: bool,
}

impl Default for Near {
    fn default() -> Near {
        Near { chunks: RefCell::new([const { None }; 64]), taken: Default::default(), read: None, cubes: None, thinks: false }
    }
}

impl Near {
    /// One that also keeps the blocks themselves, for who reads the same ones often. It is for
    /// one world until `forget`.
    pub fn keeping() -> Near {
        Near { read: Some(Default::default()), ..Default::default() }
    }

    /// The same for who reads everything around many places, and changes little.
    pub fn by_cubes() -> Near {
        Near { cubes: Some(Default::default()), ..Default::default() }
    }

    /// One for who only reads in thoughts (`over`).
    pub fn thinking() -> Near {
        Near { thinks: true, ..Default::default() }
    }

    /// Whether it holds this chunk.
    pub fn has(&self, pos: ChunkPos) -> bool {
        self.chunks.borrow()[Near::place(pos)].as_ref().is_some_and(|(p, _)| *p == pos)
    }

    fn place(pos: ChunkPos) -> usize {
        ((pos.x & 7) << 3 | (pos.z & 7)) as usize
    }

    /// Let go of all chunks.
    pub fn forget(&self) {
        if let Some(r) = &self.read {
            r.forget();
        }
        if let Some(c) = &self.cubes {
            c.forget();
        }
        let mut taken = self.taken.take();
        if taken != 0 {
            let mut chunks = self.chunks.borrow_mut();
            while taken != 0 {
                chunks[taken.trailing_zeros() as usize] = None;
                taken &= taken - 1;
            }
        }
    }
}

/// For how long players have been near a saved chunk.
const INHABITED: &str = "InhabitedTime";

/// A chunk's two worldgen heightmaps (first free y per column), each None until asked for.
pub type WgHeights = [Option<Box<[i32; 256]>>; 2];

/// How new terrain is made.
#[derive(Clone, Debug)]
pub struct GenOptions {
    /// The world preset of new worlds: "normal", "flat" (superflat), "amplified",
    /// "large_biomes", "single_biome_surface"..., or a data pack's own.
    pub level_type: String,
    /// Seed for new worlds: a number, any text (hashed like vanilla), or empty for random.
    pub seed: String,
    /// Worker threads for terrain generation; 0 = one fewer than the CPU cores.
    pub threads: usize,
    /// Send surface chunks beyond a distance (`[far_terrain]`), in worlds with vanilla terrain.
    pub far: Option<far::FarOptions>,
    /// New worlds generate structures (vanilla generate-structures); an existing world keeps
    /// what its world_gen_settings say.
    pub structures: bool,
    /// Vanilla's generator-settings for a new superflat world (a JSON object); None takes
    /// the default preset without a word.
    pub generator_settings: Option<serde_json::Value>,
}

impl GenOptions {
    /// A superflat world without structures (what tests open: nothing but the layers).
    pub fn flat() -> Self {
        GenOptions { structures: false, level_type: "flat".into(), seed: String::new(), threads: 1, far: None, generator_settings: None }
    }

    /// New worlds are the one of the demo (`WorldOptions.DEMO_OPTIONS`).
    pub fn of_the_demo(&mut self) {
        self.structures = true;
        (self.level_type, self.seed) = ("normal".into(), "North Carolina".into());
    }
}

/// `WorldOptions.parseSeed`: a number, else Java's `String.hashCode`, else random.
pub fn parse_seed(s: &str) -> i64 {
    let s = s.trim();
    if s.is_empty() {
        return fastrand::i64(..);
    }
    if let Ok(v) = s.parse::<i64>() {
        return v;
    }
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32)) as i64
}

pub(crate) fn gen_settings_of(dir: &Path) -> Option<Compound> {
    read_gzip_nbt(&dir.join("data/minecraft/world_gen_settings.dat"))
        .ok()
        .or_else(|| read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|l| l.compound("Data")?.compound("WorldGenSettings").cloned()))
}

/// A dimension, or one of the areas it is split into, which have the land in common (see `areas`).
pub struct World {
    land: Arc<Land>,
    /// This area's tracks. In the dimension's own world: those of all land that is in no area.
    here: Arc<areas::Tracks>,
    /// Which area this is, and how the dimension is split. None: the dimension's own.
    mine: Option<(Arc<areas::Split>, usize)>,
}

/// What all areas of a dimension have in common.
pub struct Land {
    /// Which dimension this is.
    pub dim: dim::Dim,
    /// `WorldData.isFlatWorld`: the overworld is a superflat one.
    flat_world: bool,
    /// See `is_debug`.
    debug: bool,
    /// Plugins shape the land: places to appear at have to be safe (`safe_spawn`).
    safe_spawns: std::sync::atomic::AtomicBool,
    template: Arc<Chunk>,
    /// Terrain generation for worlds with vanilla terrain (None: superflat template).
    pipeline: Option<Arc<pipeline::Pipeline>>,
    /// What `structure_generator` answers with in a superflat world (made on first use).
    flat_generator: OnceLock<Option<worldgen::terrain::Generator>>,
    /// A superflat dimension's settings.
    flat: Option<flat::FlatSettings>,
    /// A superflat world with structures, lakes or features: the generator of the chunks
    /// that are not just the template (`flat_needs`).
    flat_pipeline: Option<Arc<pipeline::Pipeline>>,
    /// Surface chunks for players' far view (the overworld of a world with vanilla terrain).
    far: Option<far::Far>,
    /// The same for plugins, made when one first asks (`look_from_afar`).
    scouts: OnceLock<Option<far::Far>>,
    template_java: OnceLock<Arc<JavaChunk>>,
    template_bedrock: OnceLock<Arc<BedrockChunk>>,
    java_raw_below: usize,
    /// How many changes chunks had, also by coming and going.
    edits: AtomicU64,
    beside: relit::Beside,
    shards: Vec<RwLock<rustc_hash::FxHashMap<ChunkPos, Arc<LiveChunk>>>>,
    /// Chunks asked of the generator and not delivered yet (sharded like `shards`), with the
    /// time in seconds the game last asked for them itself (None: only for players to see).
    pending: Vec<Mutex<HashMap<ChunkPos, Option<u32>>>>,
    /// What players are being sent (see `Viewer`).
    views: Arc<view::Views>,
    /// How far around players the game goes on (`goes_on_within`). -1: not known yet.
    near: AtomicI32,
    /// The chunks on their way to players.
    packing: packing::Packing,
    /// Which chunks have their neighbours.
    ready: ready::Ready,
    store: Arc<Mutex<RegionStore>>,
    /// Held while a chunk is saved, from looking at it to its being written.
    saving: Mutex<()>,
    pub dir: PathBuf,
    spawn: Arc<SpawnCell>,
    /// Where each dimension ends (shared by all of them).
    borders: Arc<border::Borders>,
    compression_level: u32,
    /// (Shared by all dimensions.)
    clock: Arc<Clock>,
    /// Goes up when a chunk comes or goes.
    travel: AtomicU64,
    /// Bumped whenever a block entity's data is replaced (`set_block_entity`), so code that
    /// keeps a parsed copy of one (spawners) notices when something else rewrote it.
    be_epoch: AtomicU32,
    /// Nether portal blocks in loaded chunks (vanilla keeps them as points of interest).
    /// Found by looking at section palettes when a chunk loads, so chunks without portals
    /// cost a few comparisons, and kept up to date as blocks change.
    portals: Mutex<HashMap<ChunkPos, Vec<[i32; 3]>>>,
    /// Where light waits for chunks that are not there.
    owed: owed::Owed,
    /// Chunks a portal search has looked at, loaded or not: `portals` stays right for them
    /// after they are unloaded (nothing changes a chunk that isn't loaded), so mobs streaming
    /// through a portal don't have the chunks around its far side read again and again.
    portals_known: Mutex<HashSet<ChunkPos>>,
    /// Which chunks are of older terrain, for new ones beside them.
    past: past::Known,
    /// The game time in ticks (scheduled tick delays count from it).
    game_time: AtomicU64,
    /// The world seed (slime chunks, chunk generation spawns).
    seed: i64,
    /// Generator threads and whether structures generate (for the other dimensions).
    gen_threads: usize,
    structures: bool,
    /// Which chunks changed when, once a plugin asked (`changed_chunks`).
    changes: Changes,
    /// Rock that nobody sees is left out of what players are sent (`buried`).
    burying: AtomicBool,
    /// Java players are sent one biome in place of several high in the air (`high_air`).
    plain_air: AtomicBool,
    /// What becomes of the blocks that plugins follow.
    pub follow: follow::Follow,
    /// While the game is written down: where chunks wait to come in (`gate`).
    gate: OnceLock<gate::Gate>,
    /// What of it is this machine's, if it runs on several.
    deeds: OnceLock<deeds::Deeds>,
    /// How it is split into areas.
    division: areas::Division,
    /// It is the land of a world that another machine runs.
    mirror: Option<mirror::Mirror>,
    _lock: Option<std::fs::File>,
}

/// The collision boxes (least and greatest corner) of open shulker boxes, which stand up to
/// half a block out of their own block.
#[derive(Default)]
pub struct Lids {
    any: AtomicBool,
    boxes: RwLock<Vec<[[f64; 3]; 2]>>,
    /// Where they are, each with the block that holds things up as an open one does.
    open: RwLock<Vec<([i32; 3], u16)>>,
    /// Goes up with every change.
    pub version: AtomicU64,
}

impl Lids {
    pub fn set(&self, boxes: Vec<[[f64; 3]; 2]>, open: Vec<([i32; 3], u16)>) {
        self.version.fetch_add(1, Ordering::Relaxed);
        self.any.store(!boxes.is_empty(), Ordering::Relaxed);
        *self.boxes.write() = boxes;
        *self.open.write() = open;
    }

    /// The stand-in for an open box at a position.
    #[inline]
    fn stand_in(&self, pos: [i32; 3]) -> Option<u16> {
        if !self.any.load(Ordering::Relaxed) {
            return None;
        }
        self.open.read().iter().find(|o| o.0 == pos).map(|o| o.1)
    }

    /// Calls `f` with every one. (There is hardly ever one: this is a single load then.)
    #[inline]
    pub fn each(&self, mut f: impl FnMut([f64; 3], [f64; 3])) {
        if self.any.load(Ordering::Relaxed) {
            self.boxes.read().iter().for_each(|b| f(b[0], b[1]));
        }
    }
}

/// Counts chunk changes for plugins that keep up with the world (maps). Off, and free but
/// for one load, until the first question.
#[derive(Default)]
struct Changes {
    on: AtomicBool,
    /// The number of the last change, and the last change of each chunk that had one.
    seen: Mutex<(u64, HashMap<ChunkPos, u64>)>,
}

impl Changes {
    #[inline]
    fn mark(&self, pos: ChunkPos) {
        if self.on.load(Ordering::Relaxed) {
            let mut g = self.seen.lock();
            g.0 += 1;
            let n = g.0;
            g.1.insert(pos, n);
        }
    }
}

/// The nether portal block states (one per axis).
fn portal_states() -> std::ops::Range<u16> {
    static S: std::sync::OnceLock<std::ops::Range<u16>> = std::sync::OnceLock::new();
    S.get_or_init(|| registry().block("nether_portal").map_or(0..0, |b| b.base..b.base + b.state_count())).clone()
}

/// Whether a state is a nether portal block.
#[inline]
pub fn is_nether_portal(state: u16) -> bool {
    portal_states().contains(&state)
}

/// Nether portal blocks in a chunk: only sections whose palette lists a portal state are
/// read block by block.
fn find_portals(pos: ChunkPos, c: &Chunk) -> Vec<[i32; 3]> {
    let states = portal_states();
    let mut out = Vec::new();
    for (s, sec) in c.sections.iter().enumerate() {
        if !sec.blocks.may_have(|st| states.contains(&st)) {
            continue;
        }
        for i in 0..4096usize {
            if states.contains(&sec.blocks.get(i)) {
                out.push([pos.x * 16 + (i & 15) as i32, min_y() + s as i32 * 16 + (i >> 8) as i32, pos.z * 16 + ((i >> 4) & 15) as i32]);
            }
        }
    }
    out
}

/// Ticking block entities in a chunk read from disk, in the order vanilla has them take
/// turns then.
fn find_tickers(c: &Chunk) -> Vec<[i32; 3]> {
    if c.block_entities.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<[i32; 3]> = c.block_entities.values().filter_map(|be| Some([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32])).collect();
    java_load_order(&mut all);
    // (A block that a piston was moving has a turn only here, to be picked up again:
    // `Sim::adopt_moving`.)
    all.retain(|&[x, y, z]| {
        let state = c.get(x, y - min_y(), z);
        works(state) || registry().block_of(state).name == "moving_piston"
    });
    all
}

/// Whether a block has a block entity that ticks (`EntityBlock.getTicker`).
fn works(state: u16) -> bool {
    let r = registry();
    if !r.info(state).has(flag::BLOCK_ENTITY) {
        return false;
    }
    let block = crate::game::kind::block(state);
    crate::data::block_entities::of(block).is_some_and(crate::game::container::ticks)
        && (r.block_of(state).name != "jukebox" || ["has_record", "playlist_mode"].iter().any(|p| r.prop(state, p) == Some("true")))
}

/// The order in which vanilla starts the block entities of a chunk it loads: it saves them as
/// a `HashSet` of positions lists them, and keeps them in fastutil's open hash map, which it
/// walks from the last place to the first (`registerAllBlockEntitiesAfterLevelLoad`).
fn java_load_order(all: &mut Vec<[i32; 3]>) {
    let hash = |p: &[i32; 3]| p[1].wrapping_add(p[2].wrapping_mul(31)).wrapping_mul(31).wrapping_add(p[0]);
    let cap = nbt::java_table_size(all.len());
    nbt::java_hash_sort(all, cap, hash);
    // `HashCommon.mix`, then the next free place.
    let put = |table: &mut Vec<Option<[i32; 3]>>, p: [i32; 3]| {
        let h = (hash(&p) as u32).wrapping_mul(0x9E37_79B9);
        let mut at = (h ^ (h >> 16)) as usize & (table.len() - 1);
        while table[at].is_some() {
            at = (at + 1) & (table.len() - 1);
        }
        table[at] = Some(p);
    };
    let mut table = vec![None; 32];
    for (i, &p) in all.iter().enumerate() {
        put(&mut table, p);
        // Three quarters full: twice the size, filled from the last place to the first.
        if i + 1 > table.len() * 3 / 4 {
            let mut bigger = vec![None; table.len() * 2];
            for p in table.iter().rev().flatten() {
                put(&mut bigger, *p);
            }
            table = bigger;
        }
    }
    all.clear();
    all.extend(table.into_iter().rev().flatten());
}

pub(crate) fn read_gzip_nbt(path: &Path) -> io::Result<Compound> {
    let raw = crate::files::read(path)?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out)?;
    nbt::read_root(&out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub(crate) fn write_gzip_nbt(path: &Path, c: &Compound) -> io::Result<()> {
    // (The copy shares all there is with what the game goes on with.)
    let c = c.clone();
    crate::files::write_made(path, move || gzip_nbt(&c))
}

/// What a file with this data holds.
pub(crate) fn gzip_nbt(c: &Compound) -> Vec<u8> {
    let mut raw = Vec::new();
    nbt::write_root(c, &mut raw);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&raw).and_then(|()| gz.finish()).expect("memory takes it all")
}

/// Write vanilla saved data: `data/minecraft/<name>.dat` = `{data: ..., DataVersion}`.
pub(crate) fn write_saved_data(dir: &Path, name: &str, data: Compound) -> io::Result<()> {
    let d = dir.join("data/minecraft");
    std::fs::create_dir_all(&d)?;
    let mut root = Compound::new();
    root.insert("data", Tag::Compound(data));
    root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
    write_gzip_nbt(&d.join(format!("{name}.dat")), &root)
}

/// Whether the world is hardcore (level.dat `difficulty_settings.hardcore`); `set` writes it
/// first (a world made just now takes the server's setting).
pub fn level_hardcore(dir: &Path, set: Option<bool>) -> bool {
    if let Some(on) = set {
        let _ = update_level_dat(dir, |d| {
            let mut ds = d.compound("difficulty_settings").cloned().unwrap_or_default();
            ds.insert("hardcore", Tag::Byte(on as i8));
            if on {
                ds.insert("difficulty", Tag::String("hard".into()));
            }
            d.insert("difficulty_settings", Tag::Compound(ds));
        });
    }
    read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|l| l.compound("Data")?.compound("difficulty_settings")?.get("hardcore")?.as_i64()).is_some_and(|v| v != 0)
}

/// Notes in a new world's settings that it has a bonus chest (vanilla's file says so as well).
pub fn note_bonus_chest(dir: &Path) -> io::Result<()> {
    let file = dir.join("data/minecraft/world_gen_settings.dat");
    let mut all = read_gzip_nbt(&file)?;
    if let Some(Tag::Compound(d)) = all.get_mut("data") {
        d.insert("bonus_chest", Tag::Byte(1));
    }
    write_gzip_nbt(&file, &all)
}

/// Whether the world's difficulty is locked (level.dat `difficulty_settings.locked`); `set`
/// writes it first.
pub fn level_difficulty_locked(dir: &Path, set: Option<bool>) -> bool {
    if let Some(on) = set {
        let r = update_level_dat(dir, |d| {
            let mut ds = d.compound("difficulty_settings").cloned().unwrap_or_default();
            ds.insert("locked", Tag::Byte(on as i8));
            d.insert("difficulty_settings", Tag::Compound(ds));
        });
        if let Err(e) = r {
            log::warn!("could not save the difficulty's lock in level.dat: {e}");
        }
        return on;
    }
    read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|l| l.compound("Data")?.compound("difficulty_settings")?.get("locked")?.as_i64()).is_some_and(|v| v != 0)
}

/// See to it that a world's level.dat can be read: if it cannot, or is not there, the one before
/// it takes its place, as in vanilla. (Without one, a new world would be made over the old.)
pub fn find_level_dat(dir: &Path) -> io::Result<()> {
    let (level, old) = (dir.join("level.dat"), dir.join("level.dat_old"));
    let wrong = match read_gzip_nbt(&level) {
        Ok(_) => return Ok(()),
        Err(e) => e,
    };
    let missing = wrong.kind() == io::ErrorKind::NotFound;
    if read_gzip_nbt(&old).is_err() {
        return if missing { Ok(()) } else { Err(io::Error::new(wrong.kind(), format!("{} cannot be read: {wrong}", level.display()))) };
    }
    log::error!("{} {}: the one before it is used", level.display(), if missing { "is missing".into() } else { format!("cannot be read ({wrong})") });
    if !missing {
        std::fs::rename(&level, dir.join("level.dat_corrupted"))?;
    }
    crate::files::replace(&level, &std::fs::read(&old)?)
}

/// Change level.dat's `Data` compound in place.
pub(crate) fn update_level_dat(dir: &Path, f: impl FnOnce(&mut Compound)) -> io::Result<()> {
    // (One at a time: each writes back what the others left.)
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock();
    let path = dir.join("level.dat");
    let mut level = read_gzip_nbt(&path)?;
    if let Some(Tag::Compound(data)) = level.get_mut("Data") {
        f(data);
    }
    write_gzip_nbt(&path, &level)
}

/// The files a world begins with. `all_new`: all its land will be made here, by the rules of today.
pub(crate) fn begin(dir: &Path, opts: &GenOptions, all_new: bool) -> io::Result<()> {
    std::fs::create_dir_all(dir.join("data/minecraft"))?;
    let mut level = new_level();
    if let Some(Tag::Compound(data)) = level.get_mut("Data") {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "world".into());
        data.insert("LevelName", Tag::String(name));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        data.insert("LastPlayed", Tag::Long(now));
        // A new world starts at game time 0 (the template was saved a little later).
        data.insert("Time", Tag::Long(0));
        // Until its spawn is found (vanilla looks again when it was stopped before).
        data.insert("initialized", Tag::Byte(0));
        if all_new {
            data.insert(past::ALL_NEW, Tag::Byte(1));
        }
    }
    let mut ws = {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(NEW_WORLD_GEN).read_to_end(&mut out)?;
        nbt::read_root(&out).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
    };
    if let Some(Tag::Compound(data)) = ws.get_mut("data") {
        let preset = dimgen::preset_id(&opts.level_type);
        let dims = dimgen::new_dimensions(&preset, opts.generator_settings.as_ref()).map_err(io::Error::other)?;
        data.insert("dimensions", Tag::Compound(dims));
        // A superflat world has a seed too (slime chunks, where structures go); an
        // unset one stays the template's, as nothing random shows in most of them.
        if preset != "flat" || !opts.seed.trim().is_empty() {
            data.insert("seed", Tag::Long(parse_seed(&opts.seed)));
        }
        data.insert("generate_structures", Tag::Byte(opts.structures as i8));
    }
    write_gzip_nbt(&dir.join("data/minecraft/world_gen_settings.dat"), &ws)?;
    // (Last: with it, there is a world here.)
    write_gzip_nbt(&dir.join("level.dat"), &level)
}

impl World {
    /// Open the world in `dir`, creating a new superflat world there if none exists.
    /// `java_threshold`: the Java compression threshold (-1 = compression off).
    pub fn open(dir: &Path, compression_level: u32, java_threshold: i32) -> io::Result<Arc<Self>> {
        Self::open_with(dir, compression_level, java_threshold, &GenOptions::flat())
    }

    /// Open the world in `dir`, creating it as `gen` says if none exists.
    pub fn open_with(dir: &Path, compression_level: u32, java_threshold: i32, opts: &GenOptions) -> io::Result<Arc<Self>> {
        let world = Self::open_prepared(dir, compression_level, java_threshold, opts, None)?;
        world.search_spawn();
        Ok(world)
    }

    /// `open_with`, with the terrain generator built ahead (`prepare`) if there is one. The
    /// caller sees to it that `search_spawn` runs.
    pub fn open_prepared(dir: &Path, compression_level: u32, java_threshold: i32, opts: &GenOptions, prepared: Option<Prepared>) -> io::Result<Arc<Self>> {
        let level_path = dir.join("level.dat");
        find_level_dat(dir)?;
        let mut created = false;
        if !level_path.exists() {
            begin(dir, opts, true)?;
            created = true;
        }
        let prepared = match prepared {
            Some(p) if !created => p,
            _ => Prepared::new(dir, opts).map_err(io::Error::other)?,
        };
        made::settle(dir);
        // The other dimensions open when someone first goes there: what is wrong with them
        // has to come out now.
        for d in dim::Dim::all().skip(1) {
            dimgen::terrain(prepared.gen_settings.as_ref(), d).map_err(io::Error::other)?;
        }
        let mut level = read_gzip_nbt(&level_path)?;
        // `initialized`: the world has its spawn (one that does not say so has).
        let mut searching = level.compound("Data").and_then(|d| d.int("initialized")) == Some(0);
        if searching && prepared.terrain.pipeline.is_none() {
            let pos = prepared.terrain.flat.as_ref().map(|f| f.spawn(&prepared.terrain.template));
            update_level_dat(dir, |d| spawn_found(d, pos))?;
            level = read_gzip_nbt(&level_path)?;
            searching = false;
        }
        let data = level.compound("Data").cloned().unwrap_or_default();
        let sp = data.compound("spawn");
        let pos = match sp.and_then(|s| s.get("pos")) {
            Some(Tag::IntArray(p)) if p.len() == 3 => [p[0], p[1], p[2]],
            _ => match (data.int("SpawnX"), data.int("SpawnY"), data.int("SpawnZ")) {
                (Some(x), Some(y), Some(z)) => [x as i32, y as i32, z as i32],
                _ => [0, prepared.terrain.template.top_y() + 1, 0],
            },
        };
        let angle = |k: &str| sp.and_then(|s| s.float(k)).unwrap_or(0.0) as f32;
        // `findRespawnDimension`: one the world does not have (any more) is the overworld.
        let dim = sp.and_then(|s| s.str("dimension")).and_then(dim::Dim::from_key).unwrap_or(dim::Dim::Overworld);
        let spawn = SpawnPoint { dim, pos, yaw: angle("yaw"), pitch: angle("pitch") };
        let region_dir = dim::Dim::Overworld.folder(dir).join("region");
        Self::open_rest(dir, compression_level, java_threshold, created, searching, data, spawn, region_dir, prepared)
    }
}

/// What makes a dimension's chunks, ready to go.
struct Terrain {
    /// What a chunk without a generator starts as: a superflat world's layers.
    template: Arc<Chunk>,
    /// The terrain generator (None in a superflat dimension).
    pipeline: Option<Arc<pipeline::Pipeline>>,
    flat: Option<flat::FlatSettings>,
    /// See `World::flat_generator` and `World::flat_pipeline`.
    flat_generator: OnceLock<Option<worldgen::terrain::Generator>>,
    flat_pipeline: Option<Arc<pipeline::Pipeline>>,
}

impl Terrain {
    fn new(gen_settings: Option<&Compound>, d: dim::Dim, threads: usize, structures: bool) -> Result<Terrain, String> {
        Terrain::of(dimgen::terrain(gen_settings, d)?, dimgen::seed(gen_settings), d, threads, structures, false)
    }

    /// The terrain of a dimension of an open world, its seed, and whether it has structures.
    /// `aside`: once more, for `renew.rs`.
    fn in_world(dir: &Path, d: dim::Dim, threads: usize, seed: i64, structures: bool, aside: bool) -> (Result<Terrain, String>, i64, bool) {
        if d.is_spare() {
            // A plugin made it.
            return match made::read(dir).ok().and_then(|mut l| l.worlds.remove(d.key())) {
                Some(m) => (m.terrain().and_then(|t| Terrain::of(Some(t), m.seed, d, threads, m.structures, aside)), m.seed, m.structures),
                None => (Err(format!("{} is not in the list of worlds plugins made", d.key())), seed, false),
            };
        }
        let settings = gen_settings_of(dir);
        let terrain = dimgen::terrain(settings.as_ref(), d).and_then(|t| Terrain::of(t, dimgen::seed(settings.as_ref()), d, threads, structures, aside));
        (terrain, seed, structures)
    }

    fn of(made_of: Option<dimgen::Terrain>, seed: i64, d: dim::Dim, threads: usize, structures: bool, aside: bool) -> Result<Terrain, String> {
        let start = |g, builds| if aside { pipeline::Pipeline::aside(g, threads, builds, d) } else { pipeline::Pipeline::for_dim(g, threads, builds, d) };
        let level = if aside { log::Level::Debug } else { log::Level::Info };
        let main = d == dim::Dim::Overworld;
        let empty = || {
            let biome = registry().biome(match d {
                dim::Dim::Overworld => "plains",
                dim::Dim::Nether => "nether_wastes",
                dim::Dim::End => "the_end",
                _ => "plains",
            });
            let mut c = Chunk::empty_in(biome.unwrap_or(0), d);
            c.extra.open().insert("status", Tag::String("minecraft:full".into()));
            c
        };
        let mut t = Terrain { template: Arc::new(if main { chunk::flat_template() } else { empty() }), pipeline: None, flat: None, flat_generator: OnceLock::new(), flat_pipeline: None };
        let title = if main { "Terrain".to_string() } else { d.key().to_string() };
        match made_of {
            Some(dimgen::Terrain::Noise(n)) => {
                let g = n.generator(seed, d).map_err(|e| format!("cannot generate \"{}\" terrain: {e}", n.name()))?;
                log::log!(level, "{title}: vanilla \"{}\", seed {seed}, {threads} generator thread(s)", n.name());
                if main && !structures {
                    log::log!(level, "Structures are off (generate_structures)");
                }
                if crate::data::start_files::any() {
                    g.check_features().map_err(|e| format!("cannot generate \"{}\" terrain: {e}", n.name()))?;
                }
                t.pipeline = Some(start(g, structures));
            }
            Some(dimgen::Terrain::Debug) => {
                log::log!(level, "{title}: every block state (the debug world)");
                t.pipeline = Some(start(worldgen::terrain::Generator::debug(seed, d.min_y(), d.height())?, false));
            }
            Some(dimgen::Terrain::Own(plan)) => {
                log::log!(level, "{title}: made by the plugin {}, seed {seed}, {threads} generator thread(s)", plan.plugin);
                let builds = structures && plan.structures.is_some();
                t.pipeline = Some(start(plan.generator(seed, d)?, builds));
            }
            Some(dimgen::Terrain::Flat(f)) => t.flat = Some(f),
            // A world from before Flint saved its settings is a default superflat one.
            None if main => t.flat = Some(flat::FlatSettings::default_preset()),
            None => log::warn!("{} is not in the world's settings: its new chunks will be empty", d.key()),
        }
        if let Some(f) = &t.flat {
            t.template = Arc::new(f.template(d));
            // (Without any of these no chunk needs a generator: `structure_generator` makes
            // one if somebody asks.)
            let needed = structures || f.lakes || f.features;
            match needed.then(|| f.generator(seed, d)).transpose() {
                Ok(None) => {}
                Ok(Some(g)) => {
                    let builds = structures && !g.structure_state().possible.is_empty();
                    if builds || f.lakes || f.features {
                        log::log!(
                            level,
                            "{} with {}{}{}",
                            if main { "Superflat world".to_string() } else { format!("{title}: superflat") },
                            if builds { "structures" } else { "no structures" },
                            if f.lakes { ", lava lakes" } else { "" },
                            if f.features { ", biome features" } else { "" }
                        );
                        t.flat_pipeline = Some(start(g, builds));
                    } else {
                        let _ = t.flat_generator.set(Some(g));
                    }
                }
                Err(e) => log::warn!("no generator for the superflat world: {e}"),
            }
        }
        Ok(t)
    }
}

/// The world spawn (`LevelData.RespawnData`): a block of any dimension, and an angle.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SpawnPoint {
    pub dim: dim::Dim,
    pub pos: [i32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

struct Spawn {
    set: SpawnPoint,
    /// See `World::spawn_point`.
    now: SpawnPoint,
    /// A new world's spawn is not known yet (`World::search_spawn`).
    searching: bool,
}

/// The world spawn, shared by its dimensions.
struct SpawnCell {
    spawn: Mutex<Spawn>,
    found: Condvar,
}

impl SpawnCell {
    /// The spawn, once it is known.
    fn lock(&self) -> MutexGuard<'_, Spawn> {
        let mut s = self.spawn.lock();
        self.found.wait_while(&mut s, |s| s.searching);
        s
    }
}

/// Note a new world's spawn in level.dat's `Data`.
fn spawn_found(data: &mut Compound, pos: Option<[i32; 3]>) {
    if let (Some(pos), Some(Tag::Compound(sp))) = (pos, data.get_mut("spawn")) {
        sp.insert("pos", Tag::IntArray(pos.to_vec()));
    }
    data.insert("initialized", Tag::Byte(1));
}

/// The part of opening a world that does not touch the saved game: its terrain generator.
/// A live update builds it while the old process still runs the world (`World::prepare`).
pub struct Prepared {
    gen_settings: Option<Compound>,
    threads: usize,
    structures: bool,
    terrain: Terrain,
    far: Option<far::Far>,
}

impl Prepared {
    fn new(dir: &Path, opts: &GenOptions) -> Result<Prepared, String> {
        // The terrain generator: from data/minecraft/world_gen_settings.dat, or level.dat's
        // WorldGenSettings in worlds older than 26.x.
        let gen_settings = gen_settings_of(dir);
        let file = dir.join("data/minecraft/world_gen_settings.dat");
        if file.exists()
            && let Err(e) = read_gzip_nbt(&file)
        {
            // (With other settings new land would not fit the land that is there.)
            return Err(format!("{} cannot be read ({e}). It says what the world's land is made of: put it back from a backup", file.display()));
        }
        // (Tests share a process: only those with packs, in one of their own, differ.)
        if cfg!(not(test)) || crate::data::start_files::any() {
            dim::install(&dimgen::list(gen_settings.as_ref())?)?;
        }
        let threads = if opts.threads > 0 { opts.threads } else { std::thread::available_parallelism().map(|n| n.get().saturating_sub(1)).unwrap_or(1).max(1) };
        let structures =
            gen_settings.as_ref().and_then(|s| s.compound("data").or(Some(s))?.get("generate_structures").cloned()).is_none_or(|t| !matches!(t, Tag::Byte(0)));
        let terrain = Terrain::new(gen_settings.as_ref(), dim::Dim::Overworld, threads, structures)?;
        // Surface chunks for the far view: for terrain that is seen from above.
        let far = match (&terrain.pipeline, opts.far, dimgen::terrain(gen_settings.as_ref(), dim::Dim::Overworld)?) {
            (Some(p), Some(o), Some(dimgen::Terrain::Noise(n))) if p.generator.seen_from_above() => {
                let g = n.generator(dimgen::seed(gen_settings.as_ref()), dim::Dim::Overworld)?;
                log::info!("Far terrain: real chunks within {} chunks of a player, surface chunks out to {}", o.real_distance, o.view_distance);
                Some(far::Far::new(g, threads, p, o))
            }
            (_, Some(_), _) => {
                log::info!("Far terrain is off: this world's terrain has no surface to show from afar");
                None
            }
            _ => None,
        };
        Ok(Prepared { gen_settings, threads, structures, terrain, far })
    }
}

impl World {
    /// Build the terrain generator of the world in `dir` ahead of opening it. None when
    /// there is no such world yet (opening creates it), or when its settings cannot be used
    /// (opening says why).
    pub fn prepare(dir: &Path, opts: &GenOptions) -> Option<Prepared> {
        find_level_dat(dir).ok()?;
        dir.join("level.dat").exists().then(|| Prepared::new(dir, opts).ok()).flatten()
    }

    #[allow(clippy::too_many_arguments)]
    fn open_rest(
        dir: &Path,
        compression_level: u32,
        java_threshold: i32,
        created: bool,
        searching: bool,
        data: Compound,
        spawn: SpawnPoint,
        region_dir: std::path::PathBuf,
        prepared: Prepared,
    ) -> io::Result<Arc<Self>> {
        let Prepared { gen_settings, threads, structures, terrain, far } = prepared;
        // Hold vanilla's session lock so two servers never write the same world.
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("session.lock"))?;
        if lock.try_lock().is_err() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} is in use by another server", dir.display())));
        }
        (&lock).write_all("☃".as_bytes())?;

        log::info!(
            "{} world \"{}\" ({}), spawn {} {} {}",
            if created { "Created" } else { "Opened" },
            data.str("LevelName").unwrap_or("world"),
            dir.display(),
            spawn.pos[0],
            spawn.pos[1],
            spawn.pos[2]
        );
        let seed = dimgen::seed(gen_settings.as_ref());
        let all_new = data.get(past::ALL_NEW).is_some();
        let Terrain { template, pipeline, flat, flat_generator, flat_pipeline } = terrain;
        let packing = packing::Packing::new(pipeline.as_ref().or(flat_pipeline.as_ref()).map(|p| p.ready.clone()));
        let world = World::whole(Land {
            dim: dim::Dim::Overworld,
            flat_world: flat.is_some(),
            debug: pipeline.as_ref().is_some_and(|p| p.generator.is_debug()),
            safe_spawns: safe_spawn::shaped_by_plugins(pipeline.as_ref().or(flat_pipeline.as_ref())).into(),
            template,
            pipeline,
            flat_generator,
            flat,
            flat_pipeline,
            far,
            scouts: OnceLock::new(),
            template_java: OnceLock::new(),
            template_bedrock: OnceLock::new(),
            java_raw_below: if java_threshold < 0 { usize::MAX } else { java_threshold as usize },
            edits: AtomicU64::new(0),
            beside: Default::default(),
            shards: (0..SHARDS).map(|_| RwLock::default()).collect(),
            pending: (0..SHARDS).map(|_| Mutex::new(Default::default())).collect(),
            views: Default::default(),
            near: AtomicI32::new(-1),
            packing,
            ready: Default::default(),
            saving: Mutex::new(()),
            store: RegionStore::shared(&region_dir),
            dir: dir.to_path_buf(),
            spawn: Arc::new(SpawnCell { spawn: Mutex::new(Spawn { set: spawn, now: spawn, searching }), found: Condvar::new() }),
            borders: Arc::new(border::Borders::new()),
            compression_level,
            clock: Arc::new(Clock { started: Instant::now(), now: AtomicU32::new(0) }),
            portals: Mutex::new(HashMap::new()),
            owed: Default::default(),
            portals_known: Mutex::new(HashSet::new()),
            past: past::Known::new(all_new),
            travel: Default::default(),
            be_epoch: AtomicU32::new(0),
            game_time: AtomicU64::new(data.long("Time").unwrap_or(0).max(0) as u64),
            seed,
            gen_threads: threads,
            structures,
            changes: Changes::default(),
            burying: AtomicBool::new(false),
            plain_air: AtomicBool::new(false),
            follow: Default::default(),
            gate: Default::default(),
            deeds: Default::default(),
            division: Default::default(),
            mirror: None,
            _lock: Some(lock),
        });
        world.load_map_references();
        let world = Arc::new(world);
        if let Some(p) = world.gen_pipeline() {
            let host: Arc<dyn pipeline::Host> = world.clone();
            p.set_host(Arc::downgrade(&host));
        }
        if let Some(f) = &world.far {
            f.serve(&world);
        }
        world.look_back();
        Ok(world)
    }

    /// Look for a new world's spawn, if it has none yet: it takes the first chunks of the
    /// terrain. Whoever asks for the spawn meanwhile waits (`SpawnCell`).
    pub fn search_spawn(&self) {
        if !self.spawn.spawn.lock().searching {
            return self.mend_spawn();
        }
        let t = Instant::now();
        let (x, y, z) = self.find_spawn();
        // (Written first: a world that says it has a spawn has the right one.)
        if let Err(e) = update_level_dat(&self.dir, |d| spawn_found(d, Some([x, y, z]))) {
            log::warn!("could not save the spawn point: {e}");
        }
        let mut s = self.spawn.spawn.lock();
        let at = SpawnPoint { pos: [x, y, z], ..s.set };
        *s = Spawn { set: at, now: at, searching: false };
        drop(s);
        self.spawn.found.notify_all();
        log::info!("Spawn point {x} {y} {z} ({:.1} s)", t.elapsed().as_secs_f64());
    }

    /// Where plugins shape the land, a world made before Flint looked for safe spawns can have
    /// its spawn on top of a tree: bring it down. (Whoever joins meanwhile is put on safe ground
    /// around the old one.)
    fn mend_spawn(&self) {
        let old = self.spawn_as_set();
        if !self.wants_safe_spawns() || old.dim != self.dim {
            return;
        }
        if let Some(pos) = self.down_from_the_tree(old.pos)
            && self.spawn_as_set() == old
        {
            self.set_spawn(SpawnPoint { pos, ..old });
            log::info!("The world spawn was on top of a tree ({} {} {}): it is on the ground at {} {} {} now", old.pos[0], old.pos[1], old.pos[2], pos[0], pos[1], pos[2]);
        }
    }

    /// Another dimension of an open world, which holds the session lock for it. Its chunks
    /// live in the dimension's own folder; it shares the world's seed and game time.
    pub fn open_dimension(overworld: &World, d: dim::Dim) -> Arc<Self> {
        assert_ne!(d, dim::Dim::Overworld);
        if let Some(m) = &overworld.mirror {
            return overworld.mirror_beside(m, d);
        }
        let dir = &overworld.dir;
        let threads = overworld.gen_threads;
        let (terrain, seed, structures) = Terrain::in_world(dir, d, threads, overworld.seed, overworld.structures, false);
        // Its settings were read when the world opened, so a failure here is a rare one
        // (material rules or density functions a pack broke): no terrain rather than wrong
        // terrain that would stay.
        let terrain = terrain.unwrap_or_else(|e| {
            log::error!("{e}; new chunks there will be empty");
            Terrain::new(None, d, threads, false).expect("an empty dimension")
        });
        let Terrain { template, pipeline, flat, flat_generator, flat_pipeline } = terrain;
        let packing = packing::Packing::new(pipeline.as_ref().or(flat_pipeline.as_ref()).map(|p| p.ready.clone()));
        let world = World::whole(Land {
            dim: d,
            flat_world: overworld.flat_world,
            debug: pipeline.as_ref().is_some_and(|p| p.generator.is_debug()),
            safe_spawns: safe_spawn::shaped_by_plugins(pipeline.as_ref().or(flat_pipeline.as_ref())).into(),
            template,
            pipeline,
            flat_generator,
            flat,
            flat_pipeline,
            far: None,
            scouts: OnceLock::new(),
            template_java: OnceLock::new(),
            template_bedrock: OnceLock::new(),
            java_raw_below: overworld.java_raw_below,
            edits: AtomicU64::new(0),
            beside: Default::default(),
            shards: (0..SHARDS).map(|_| RwLock::default()).collect(),
            pending: (0..SHARDS).map(|_| Mutex::new(Default::default())).collect(),
            views: Default::default(),
            near: AtomicI32::new(-1),
            packing,
            ready: Default::default(),
            saving: Mutex::new(()),
            store: RegionStore::shared(&d.folder(dir).join("region")),
            dir: dir.to_path_buf(),
            spawn: overworld.spawn.clone(),
            borders: overworld.borders.clone(),
            compression_level: overworld.compression_level,
            clock: overworld.clock.clone(),
            portals: Mutex::new(HashMap::new()),
            owed: Default::default(),
            portals_known: Mutex::new(HashSet::new()),
            past: past::Known::new(overworld.past.all_new),
            travel: Default::default(),
            be_epoch: AtomicU32::new(0),
            game_time: AtomicU64::new(overworld.game_time()),
            seed,
            gen_threads: threads,
            structures,
            // A plugin that keeps up with the world hears of the first chunks here too.
            changes: Changes { on: AtomicBool::new(overworld.changes.on.load(Ordering::Relaxed)), ..Changes::default() },
            burying: AtomicBool::new(overworld.buries()),
            plain_air: AtomicBool::new(overworld.has_plain_air()),
            follow: overworld.follow.beside(),
            gate: Default::default(),
            deeds: Default::default(),
            division: Default::default(),
            mirror: None,
            _lock: None,
        });
        world.share_like(overworld);
        world.load_map_references();
        let world = Arc::new(world);
        if let Some(p) = world.gen_pipeline() {
            let host: Arc<dyn pipeline::Host> = world.clone();
            p.set_host(Arc::downgrade(&host));
        }
        world.look_back();
        world.keep_gate_like(overworld);
        world
    }

    /// Its generator asks it for what older versions, or itself, left there.
    fn look_back(self: &Arc<Self>) {
        if let Some(p) = &self.pipeline {
            let past: Arc<dyn worldgen::blend::Past> = self.clone();
            p.generator.set_past(Arc::downgrade(&past));
        }
    }

    /// Which dimension this world is.
    #[inline]
    pub fn dim(&self) -> dim::Dim {
        self.dim
    }

    /// The world spawn (one for all dimensions), where a world border over it leaves it
    /// (`MinecraftServer.getRespawnData`).
    pub fn spawn_point(&self) -> SpawnPoint {
        self.spawn.lock().now
    }

    /// The world spawn as it was set, wherever the world border is.
    pub fn spawn_as_set(&self) -> SpawnPoint {
        self.spawn.lock().set
    }

    /// Where the world border leaves the world spawn (`updateEffectiveRespawnData`).
    pub fn adjust_spawn(&self, now: SpawnPoint) {
        self.spawn.lock().now = now;
    }

    /// The block centre of `spawn_point`.
    pub fn spawn(&self) -> (f64, f64, f64) {
        let [x, y, z] = self.spawn_point().pos;
        (x as f64 + 0.5, y as f64, z as f64 + 0.5)
    }

    /// Where this dimension ends.
    #[inline]
    pub fn border(&self) -> border::Edges {
        self.borders.get(self.dim)
    }

    /// Where any dimension of this world ends, open or not.
    pub fn border_of(&self, d: dim::Dim) -> border::Edges {
        self.borders.get(d)
    }

    /// The game moves a dimension's border (`/worldborder`, every tick while it moves).
    pub fn set_border(&self, d: dim::Dim, e: border::Edges) {
        self.borders.set(d, e);
    }

    /// Move the world spawn (`/setworldspawn`) and record it in level.dat.
    pub fn set_spawn(&self, to: SpawnPoint) {
        let SpawnPoint { dim, pos, yaw, pitch } = to;
        *self.spawn.lock() = Spawn { set: to, now: to, searching: false };
        let saved = update_level_dat(&self.dir, |data| {
            let mut sp = data.compound("spawn").cloned().unwrap_or_default();
            sp.insert("pos", Tag::IntArray(pos.to_vec()));
            sp.insert("yaw", Tag::Float(yaw));
            sp.insert("pitch", Tag::Float(pitch));
            sp.insert("dimension", Tag::String(dim.key().into()));
            data.insert("spawn", Tag::Compound(sp));
        });
        if let Err(e) = saved {
            log::warn!("could not save the spawn point: {e}");
        }
    }

    /// This dimension is a superflat one.
    pub fn is_flat(&self) -> bool {
        self.flat.is_some()
    }

    /// The one biome that everything is made with here (`FixedBiomeSource`), if it is so.
    pub fn fixed_biome(&self) -> Option<u8> {
        let name = if self.debug { "plains" } else { &self.flat.as_ref()?.biome };
        registry().biome(name).or_else(|| registry().biome("plains"))
    }

    /// The world counts as superflat (clients draw a flat-world horizon): its overworld is.
    pub fn is_flat_world(&self) -> bool {
        self.flat_world
    }

    /// Vanilla's debug world: every block state side by side, and nothing ever changes.
    pub fn is_debug(&self) -> bool {
        self.debug
    }

    /// `ChunkGenerator.getSeaLevel`.
    pub fn sea_level(&self) -> i32 {
        match &self.pipeline {
            Some(p) => p.generator.settings.sea_level,
            None if self.flat.is_some() => -63,
            // Only worlds without saved settings: vanilla's three.
            None => *[63, 32, 0].get(self.dim.index()).unwrap_or(&63),
        }
    }

    /// `VerticalAnchor.Context.from`: what heights in features count from here.
    pub fn anchors(&self) -> worldgen::df::Anchors {
        match self.generator() {
            Some(g) => g.settings.anchors(),
            // (`FlatLevelSource`: from 0 on, 384 blocks.)
            None => worldgen::df::Anchors { min_y: self.dim.min_y().max(0), height: self.dim.height().min(384), sea_level: self.sea_level() },
        }
    }

    /// `ChunkGenerator.getGenDepth`.
    pub fn gen_depth(&self) -> i32 {
        self.generator().map_or(384, |g| g.settings.own_height)
    }

    /// Vanilla's initial spawn: the climate-based origin, then the first chunk of an 11x11
    /// spiral around it with a dry spot to stand on. In land that plugins shape, a safe spot,
    /// if there is one.
    fn find_spawn(&self) -> (i32, i32, i32) {
        let p = self.pipeline.as_ref().unwrap();
        if self.debug {
            return (0, 80, 0);
        }
        let (ox, oz) = p.generator.spawn_origin();
        let center = ChunkPos::of_block(ox, oz);
        let safe = self.wants_safe_spawns().then(|| Self::spiral(center, |c| self.safe_spawn_in_chunk(c))).flatten();
        safe.or_else(|| Self::spiral(center, |c| self.spawn_in_chunk(c))).unwrap_or((center.x * 16 + 8, 64, center.z * 16 + 8))
    }

    /// What `find` has for the first chunk it has something for, in vanilla's order around a
    /// new world's origin.
    fn spiral<R>(center: ChunkPos, find: impl Fn(ChunkPos) -> Option<R>) -> Option<R> {
        let (mut x, mut z, mut dx, mut dz) = (0i32, 0i32, 0i32, -1i32);
        for _ in 0..121 {
            if (-5..=5).contains(&x) && (-5..=5).contains(&z) {
                let found = find(ChunkPos { x: center.x + x, z: center.z + z });
                if found.is_some() {
                    return found;
                }
            }
            if x == z || (x < 0 && x == -z) || (x > 0 && x == 1 - z) {
                let old = dx;
                dx = -dz;
                dz = old;
            }
            x += dx;
            z += dz;
        }
        None
    }

    /// `PlayerSpawnFinder.getSpawnPosInChunk`.
    fn spawn_in_chunk(&self, pos: ChunkPos) -> Option<(i32, i32, i32)> {
        self.read_chunk(pos, |c| {
            for lx in 0..16 {
                for lz in 0..16 {
                    if let Some(found) = respawn_pos_in(c, pos.x * 16 + lx, pos.z * 16 + lz) {
                        return Some(found);
                    }
                }
            }
            None
        })
    }

    /// `PlayerSpawnFinder.getLevelRespawnPos`: the block a player can stand in on top of a
    /// column, if the column has dry ground (the chunk is loaded if need be).
    pub fn respawn_pos_at(&self, x: i32, z: i32) -> Option<(i32, i32, i32)> {
        self.read_chunk(ChunkPos::of_block(x, z), |c| respawn_pos_in(c, x, z))
    }

    /// Positions of chunks as they become ready to be sent, or have been generated.
    pub fn chunks_ready(&self) -> tokio::sync::broadcast::Receiver<ChunkPos> {
        self.packing.ready.subscribe()
    }

    /// The pipeline new chunks come from: the terrain generator, or a superflat world's
    /// generator of structures and features.
    fn gen_pipeline(&self) -> Option<&Arc<pipeline::Pipeline>> {
        self.pipeline.as_ref().or(self.flat_pipeline.as_ref())
    }

    /// Whether a new chunk of a superflat world must be generated: it may hold part of a
    /// structure, or the world has lakes or features. Every other one is the template
    /// (the fill-layer features only put back blocks the template already has).
    fn flat_needs(&self, fp: &pipeline::Pipeline, pos: ChunkPos) -> bool {
        if self.flat.as_ref().is_some_and(|f| f.lakes || f.features) {
            return true;
        }
        fp.structures.as_ref().is_some_and(|st| st.touch(&fp.generator, pos.x, pos.z))
    }

    /// Let go of the session lock so the next server process of a live update can open
    /// the world (`false`), or take it back when that update is called off (`true`).
    pub fn set_session_lock(&self, held: bool) -> bool {
        match &self._lock {
            Some(f) if held => f.try_lock().is_ok(),
            Some(f) => f.unlock().is_ok(),
            None => true,
        }
    }

    pub fn stop_generation(&self) {
        // (The search for a new world's spawn needs the generator until it is through.)
        drop(self.spawn.lock());
        if let Some(p) = self.gen_pipeline() {
            p.stop();
        }
        for f in self.fars() {
            f.stop();
        }
    }

    /// The world is another process's now (a live update): what this one holds of it goes, though
    /// connections still know the world. Nothing is saved.
    pub fn let_go(&self) {
        self.stop_generation();
        self.store.lock().close();
        self.gen_pipeline().iter().for_each(|p| p.let_go());
        self.fars().for_each(|f| f.let_go());
        for shard in &self.shards {
            let chunks = std::mem::take(&mut *shard.write());
            drop(chunks);
        }
        self.each(|t| {
            *t.ticks.lock() = Default::default();
            *t.tickers.lock() = Default::default();
        });
        *self.portals.lock() = Default::default();
        *self.portals_known.lock() = Default::default();
    }

    /// Seconds since the server started, as of the last look at the clock. Every read of a block
    /// notes this, and the computer's clock takes longer than the read.
    #[inline]
    fn now(&self) -> u32 {
        self.clock.now.load(Ordering::Relaxed)
    }

    /// Look at the clock: each tick, and where time spans are measured.
    pub fn look_at_clock(&self) -> u32 {
        let now = self.clock.started.elapsed().as_secs() as u32;
        self.clock.now.fetch_max(now, Ordering::Relaxed).max(now)
    }

    /// The chunk, if it was saved whole.
    fn load(&self, pos: ChunkPos) -> Option<Chunk> {
        let raw = self.load_raw(pos)?;
        let mut c = match self.read_beside(pos, &raw) {
            Some(c) => c,
            None => self.read_raw(pos, raw, true)?.0,
        };
        if c.unlit {
            self.light_from_around(pos, &mut c);
        }
        Some(c)
    }

    /// What was saved of a chunk, how far it had been made, and its saved heightmaps if that is
    /// not all the way. `whole`: only a whole one is of use.
    fn load_part(&self, pos: ChunkPos, whole: bool) -> Option<(Chunk, old::Done, Option<Compound>)> {
        self.read_raw(pos, self.load_raw(pos)?, whole)
    }

    fn load_raw(&self, pos: ChunkPos) -> Option<region::Raw> {
        let raw = self.store.lock().read_raw(pos.x, pos.z);
        raw.unwrap_or_else(|e| {
            log::warn!("chunk {} {}: {e}", pos.x, pos.z);
            None
        })
    }

    fn read_raw(&self, pos: ChunkPos, raw: region::Raw, whole: bool) -> Option<(Chunk, old::Done, Option<Compound>)> {
        let bytes = raw.unpack().inspect_err(|e| log::warn!("chunk {} {}: {e}", pos.x, pos.z)).ok()?;
        self.read_part(pos, &bytes, whole)
    }

    /// The same from its bytes.
    fn read_part(&self, pos: ChunkPos, bytes: &[u8], whole: bool) -> Option<(Chunk, old::Done, Option<Compound>)> {
        let parsed = read::chunk(bytes).map_err(|e| e.0).and_then(|(mut c, sections)| {
            // (One of another version has to be changed first, as tags.)
            let ready = c.int("DataVersion") == Some(crate::data::generated::DATA_VERSION as i64) && sections.iter().any(|s| s.biomes.is_some());
            if !ready {
                c = nbt::read_root(bytes).map_err(|e| e.0)?;
            }
            let done = self.bring_up_to_date(&mut c);
            if done == old::Done::Nothing || whole && done != old::Done::Full {
                return Ok(None);
            }
            let mut ch = if ready { Chunk::read(&c, &sections, self.dim)? } else { Chunk::read_nbt(&c, self.dim)? };
            if !ready {
                self.biomes_of_blocks(pos, &c, &mut ch);
            }
            let heights = if done == old::Done::Full { None } else { c.remove("Heightmaps") };
            ch.take_extra(c);
            Ok(Some((ch, done, heights.and_then(|h| if let Tag::Compound(h) = h { Some(h) } else { None }))))
        });
        match parsed {
            Ok(ch) => ch,
            Err(e) => {
                log::warn!("chunk {} {} is unreadable ({e}); using generated terrain", pos.x, pos.z);
                None
            }
        }
    }

    /// Put a chunk into the loaded set (or return the one already there).
    fn insert(&self, w: &mut rustc_hash::FxHashMap<ChunkPos, Arc<LiveChunk>>, pos: ChunkPos, mut chunk: Arc<Chunk>, generated: bool, dirty: bool) -> Arc<LiveChunk> {
        if let Some(l) = w.get(&pos) {
            return l.clone();
        }
        let _still = self.stays_split();
        let tracks = self.at(pos);
        {
            let mut all = tracks.ticks.lock();
            all.load_chunk(pos, &chunk.extra.see());
            if let Some(fresh) = &chunk.fresh {
                all.add_fresh(pos, fresh, self.dim);
            }
        }
        if chunk.fresh.is_some() {
            Arc::make_mut(&mut chunk).fresh = None;
        }
        // (Its light was worked out: that is saved.)
        let dirty = dirty || chunk.unlit;
        if chunk.unlit {
            Arc::make_mut(&mut chunk).unlit = false;
        }
        let found = if generated { Vec::new() } else { find_tickers(&chunk) };
        let portals = if generated { Vec::new() } else { find_portals(pos, &chunk) };
        let inhabited = chunk.extra.see().long(INHABITED).unwrap_or(0).max(0) as u64;
        // (All this is kept there from now on: as saved lists the ticks weigh more than the blocks,
        // and without a time of its own a chunk has what most have.)
        let told = |k: &str| ticks::SAVED.contains(&k) || k == INHABITED;
        if chunk.extra.see().0.iter().any(|(k, _)| told(k)) {
            Arc::make_mut(&mut chunk).extra.open().0.retain(|(k, _)| !told(k));
        }
        let came = self.next_edit();
        let live = Arc::new(LiveChunk {
            unseen: AtomicBool::new(chunk.extra.see().get(ahead::UNSEEN).is_some()),
            inhabited: AtomicU64::new(inhabited),
            generated: AtomicBool::new(generated),
            dirty: held::Dirty::new(dirty),
            edit: AtomicU64::new(came),
            relit: relight::Relit::from(came),
            ..LiveChunk::new(chunk, self.look_at_clock())
        });
        // (Before anybody can read its light.)
        if self.owed.to(pos) {
            tracks.due.came(pos);
        }
        w.insert(pos, live.clone());
        // (Once it can be looked up: who begins to listen later sees it.)
        tracks.touch(pos, &live);
        self.travel.fetch_add(1, Ordering::Release);
        if generated || dirty {
            self.changes.mark(pos);
        }
        if live.chunk.read().extra.see().list("PostProcessing").is_some_and(|l| l.iter().any(|s| matches!(s, crate::nbt::Tag::List(_, v) if !v.is_empty()))) {
            tracks.post_pending.lock().push(pos);
        }
        if !found.is_empty() {
            let first = tracks.next_turn.fetch_add(found.len() as u64, Ordering::Relaxed);
            tracks.tickers.lock().insert(pos, found.into_iter().zip(first..).map(|(p, n)| (n, p)).collect());
            tracks.tickers_version.fetch_add(1, Ordering::Relaxed);
        }
        if !portals.is_empty() {
            self.portals.lock().insert(pos, portals);
        }
        live
    }

    /// Take a loaded chunk's generation `PostProcessing` positions (vanilla order: by section,
    /// then as listed), removing them from the chunk.
    pub fn take_post_processing(&self, pos: ChunkPos) -> Vec<[i32; 3]> {
        use crate::nbt::Tag;
        let Some(l) = self.shards[pos.shard()].read().get(&pos).cloned() else { return Vec::new() };
        let Some(Tag::List(_, secs)) = Arc::make_mut(&mut *l.chunk.write()).extra.open().remove("PostProcessing") else { return Vec::new() };
        l.dirty.store(true, Ordering::Relaxed);
        l.generated.store(false, Ordering::Release);
        l.in_passing.store(true, Ordering::Relaxed);
        let mut out = Vec::new();
        for (i, sec) in secs.iter().enumerate() {
            let Tag::List(_, v) = sec else { continue };
            for t in v {
                let Tag::Short(packed) = t else { continue };
                let packed = *packed as i32;
                let y = self.dim.min_y() + i as i32 * 16 + ((packed >> 4) & 15);
                out.push([pos.x * 16 + (packed & 15), y, pos.z * 16 + ((packed >> 8) & 15)]);
            }
        }
        out
    }

    /// What makes this dimension's chunks, a second time: a pipeline that has no host yet, or the one
    /// all chunks are like. (It takes a moment.)
    fn made_again(&self, threads: usize) -> Result<(Option<Arc<pipeline::Pipeline>>, Arc<Chunk>), String> {
        let t = Terrain::in_world(&self.dir, self.dim, threads, self.seed, self.structures, true).0?;
        Ok((t.pipeline.or(t.flat_pipeline), t.template))
    }

    /// What `new`, a chunk made again (`renew.rs`), has still to do from `lo` to `hi`: water that will
    /// flow, blocks that will look around. It comes as it does with new land.
    pub fn renew_ticks(&self, pos: ChunkPos, new: &Chunk, lo: [i32; 3], hi: [i32; 3]) {
        use crate::nbt::Tag;
        let inside = |p: [i32; 3]| (0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i]));
        if let Some(fresh) = &new.fresh {
            self.at(pos).ticks.lock().add_some_fresh(pos, fresh, self.dim, self.game_time(), inside);
        }
        let Some(l) = self.shards[pos.shard()].read().get(&pos).cloned() else { return };
        let Some(Tag::List(_, secs)) = new.extra.see().get("PostProcessing").cloned() else { return };
        let mut any = false;
        let (bx, by, bz) = (pos.x * 16, self.dim.min_y(), pos.z * 16);
        let secs: Vec<Tag> = secs
            .into_iter()
            .enumerate()
            .map(|(i, sec)| {
                let Tag::List(_, mut v) = sec else { return sec };
                v.retain(|t| matches!(t, Tag::Short(s) if inside([bx + (*s as i32 & 15), by + i as i32 * 16 + (*s as i32 >> 4 & 15), bz + (*s as i32 >> 8 & 15)])));
                any |= !v.is_empty();
                Tag::List(if v.is_empty() { 0 } else { 2 }, v)
            })
            .collect();
        if any {
            // (What it had left to do itself is done by now, or was where this is.)
            Arc::make_mut(&mut *l.chunk.write()).extra.open().insert("PostProcessing", Tag::List(9, secs));
            l.dirty.store(true, Ordering::Relaxed);
            self.changes.mark(pos);
            self.at(pos).post_pending.lock().push(pos);
        }
    }

    /// The chunk at `pos` if it can be had without waiting: loaded, on disk, or (in a
    /// superflat world) the template. With a generator, a missing chunk is queued and None
    /// is returned until it is ready.
    fn try_live(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.ask_live(pos, true)
    }

    /// `try_live` for a chunk to send to a player. The request only stands while the chunk
    /// is in some player's view (`Viewer`).
    fn try_live_viewed(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.ask_live(pos, false)
    }

    /// `game`: the game itself needs the chunk. The request stands for a while (`ASKED_SECS`)
    /// even if no player is near.
    fn ask_live(&self, pos: ChunkPos, game: bool) -> Option<Arc<LiveChunk>> {
        let shard = &self.shards[pos.shard()];
        let there = shard.read().get(&pos).cloned();
        if let Some(l) = there {
            l.last_used.store(self.now(), Ordering::Relaxed);
            self.come_to(pos, &l);
            return Some(l);
        }
        if let Some(g) = self.gate.get() {
            return if g.is_the_game() { self.fetch(g, pos, gate::How::Ask) } else { self.ask_outside(g, pos, game) };
        }
        if ready::past_the_edge(pos) {
            return Some(self.insert(&mut shard.write(), pos, Arc::new(Chunk::empty_in(0, self.dim)), false, false));
        }
        if let Some(m) = &self.mirror {
            self.ask_behind(m, pos);
            return None;
        }
        if self.elsewhere(pos) {
            self.wait_for_land(pos, game, false);
            return None;
        }
        let pl = match (&self.pipeline, &self.flat_pipeline) {
            (Some(pl), _) => pl,
            (None, Some(fp)) if self.pending[pos.shard()].lock().contains_key(&pos) || self.flat_needs(fp, pos) => fp,
            _ => {
                let loaded = self.load(pos);
                let generated = loaded.is_none();
                let chunk = loaded.map(Arc::new).unwrap_or_else(|| self.template.clone());
                return Some(self.insert(&mut shard.write(), pos, chunk, generated, false));
            }
        };
        let pending = &self.pending[pos.shard()];
        if let Some(asked) = pending.lock().get_mut(&pos) {
            if game {
                *asked = Some(self.look_at_clock());
            }
            return None;
        }
        if let Some(c) = self.load(pos) {
            let l = self.insert(&mut shard.write(), pos, Arc::new(c), false, false);
            self.come_to(pos, &l);
            return Some(l);
        }
        let w = shard.read();
        if let Some(l) = w.get(&pos) {
            return Some(l.clone());
        }
        let new = match pending.lock().entry(pos) {
            Entry::Vacant(e) => {
                e.insert(game.then(|| self.look_at_clock()));
                true
            }
            Entry::Occupied(_) => false,
        };
        if new {
            pl.request(pos);
        }
        None
    }

    /// The chunk at `pos`, waiting for it to be generated if need be (not in a search:
    /// `ready::without_waiting`).
    fn live(&self, pos: ChunkPos) -> Arc<LiveChunk> {
        over::not_in_thoughts();
        if World::searching() {
            return self.look_for(pos);
        }
        if let Some(l) = self.try_live(pos) {
            return l;
        }
        if let Some(g) = self.gate.get() {
            return self.wait_at(g, pos);
        }
        if self.mirror.is_some() {
            // (Nobody who speaks to players may wait for another machine.)
            return self.nothing();
        }
        if self.elsewhere(pos) {
            if let Some(l) = self.borrowed(pos) {
                return l;
            }
            if !self.land_now(pos) {
                return self.as_it_was(pos);
            }
            if let Some(l) = self.try_live(pos) {
                return l;
            }
        }
        let pl = self.gen_pipeline().expect("only generated chunks can be missing");
        self.ready.waits.fetch_add(1, Ordering::Relaxed);
        let t = Instant::now();
        loop {
            pl.expedite(pos);
            pl.wait_ready(pos);
            if let Some(l) = self.try_live(pos) {
                log::debug!("waited {:.0} ms for chunk {} {}", t.elapsed().as_secs_f64() * 1000.0, pos.x, pos.z);
                return l;
            }
        }
    }

    /// Changes whenever a ticking block entity appears or goes away.
    pub fn tickers_version(&self) -> u32 {
        let mut n = 0u32;
        self.each(|t| n = n.wrapping_add(t.tickers_version.load(Ordering::Relaxed)));
        n
    }

    /// The loaded chunks that have ticking block entities.
    pub fn ticker_chunks(&self) -> Vec<ChunkPos> {
        let mut all = Vec::new();
        self.each(|t| all.extend(t.tickers.lock().iter().filter(|(_, v)| !v.is_empty()).map(|(p, _)| *p)));
        all
    }

    /// Those of one chunk, each with its turn (lower ones go first).
    pub fn tickers_in(&self, chunk: ChunkPos, to: &mut Vec<(u64, [i32; 3])>) {
        if let Some(list) = self.at(chunk).tickers.lock().get(&chunk) {
            to.extend(list);
        }
    }

    /// The turn of the ticking block entity there.
    pub fn turn_at(&self, p: [i32; 3]) -> Option<u64> {
        let chunk = ChunkPos::of_block(p[0], p[2]);
        self.at(chunk).tickers.lock().get(&chunk)?.iter().find(|t| t.1 == p).map(|t| t.0)
    }

    /// Ticking block entities in loaded chunks, each with its turn (lower ones go first).
    #[cfg(test)]
    pub fn tickers(&self) -> Vec<(ChunkPos, Vec<(u64, [i32; 3])>)> {
        let mut all = Vec::new();
        self.each(|t| all.extend(t.tickers.lock().iter().map(|(p, v)| (*p, v.clone()))));
        all
    }

    /// What came with its chunk and had its one turn (a block a piston was moving).
    pub fn has_no_more_turns(&self, [x, y, z]: [i32; 3]) {
        self.set_ticker(x, y, z, false);
    }

    fn set_ticker(&self, x: i32, y: i32, z: i32, on: bool) {
        let tracks = self.at(ChunkPos::of_block(x, z));
        let mut t = tracks.tickers.lock();
        let list = t.entry(ChunkPos::of_block(x, z)).or_default();
        let had = list.iter().position(|p| p.1 == [x, y, z]);
        match (had, on) {
            (None, true) => list.push((tracks.next_turn.fetch_add(1, Ordering::Relaxed), [x, y, z])),
            (Some(i), false) => {
                list.swap_remove(i);
            }
            _ => return,
        }
        if list.is_empty() {
            t.remove(&ChunkPos::of_block(x, z));
        }
        tracks.tickers_version.fetch_add(1, Ordering::Relaxed);
    }

    fn loaded(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        over::not_in_thoughts();
        self.in_memory(pos)
    }

    /// A chunk in memory, for a look on the side: it counts as nothing.
    pub fn look_in(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.in_memory(pos)
    }

    fn in_memory(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        self.shards[pos.shard()].read().get(&pos).cloned()
    }

    /// The chunks that changed or were made after change number `since`, by position, and
    /// the number of the last change. Counting starts with the first call, from 0 every time
    /// the server starts: a number above the count is of an earlier time, and means 0.
    fn changed_chunks(&self, since: u64) -> (u64, Vec<ChunkPos>) {
        self.changes.on.store(true, Ordering::Relaxed);
        let g = self.changes.seen.lock();
        let since = if since > g.0 { 0 } else { since };
        let mut list: Vec<ChunkPos> = g.1.iter().filter(|(_, n)| **n > since).map(|(p, _)| *p).collect();
        list.sort_by_key(|p| (p.z, p.x));
        (g.0, list)
    }

    /// A chunk to read, from memory or else from the world's files. It is not kept in
    /// memory, so reading a whole world does not fill it; nothing is ever generated. None too for
    /// one that was made ahead and that nobody has come to yet (`ahead`).
    pub fn peek_chunk(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.chunk_if_loaded(pos).or_else(|| self.load(pos).map(Arc::new)).filter(|c| c.extra.see().get(ahead::UNSEEN).is_none())
    }

    /// The regions (squares of 32 by 32 chunks) that have a file, sorted.
    pub fn saved_regions(&self) -> Vec<(i32, i32)> {
        self.store.lock().regions()
    }

    /// The chunks of a region that are in its file.
    pub fn saved_chunks(&self, rx: i32, rz: i32) -> Vec<ChunkPos> {
        self.store.lock().chunks(rx, rz).into_iter().map(|(x, z)| ChunkPos { x, z }).collect()
    }

    /// A snapshot of a chunk that is in memory (never loads or generates). Mobs read blocks
    /// through these so a tick takes no locks per block.
    pub fn chunk_if_loaded(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.light_up_around(pos);
        self.shards[pos.shard()].read().get(&pos).map(|l| l.chunk.read().clone())
    }

    /// The same as its blocks are now, and whether its light is up to date with them. (Whoever only
    /// asks for blocks need not wait for light.)
    pub fn blocks_if_loaded(&self, pos: ChunkPos) -> Option<(Arc<Chunk>, bool)> {
        let lit = !self.light_waits(pos);
        self.shards[pos.shard()].read().get(&pos).map(|l| (l.chunk.read().clone(), lit))
    }

    /// A chunk in memory as it is now, for somebody who looks at it later on another thread.
    pub fn chunk_as_is(&self, pos: ChunkPos) -> Option<stow::AsIs> {
        self.light_up_around(pos);
        self.shards[pos.shard()].read().get(&pos).map(|l| l.chunk.as_is())
    }

    /// `ChunkAccess.incrementInhabitedTime`, for so many ticks at once.
    pub fn inhabit(&self, pos: ChunkPos, ticks: u64) {
        if let Some(l) = self.shards[pos.shard()].read().get(&pos) {
            l.inhabited.fetch_add(ticks, Ordering::Relaxed);
        }
    }

    /// `ChunkAccess.getInhabitedTime` (0 for a chunk not loaded).
    pub fn inhabited(&self, pos: ChunkPos) -> i64 {
        self.shards[pos.shard()].read().get(&pos).map_or(0, |l| l.inhabited.load(Ordering::Relaxed) as i64)
    }

    /// Java chunk packet tail for `pos` (shared, cheap to clone), waiting for generation.
    pub fn java_chunk(&self, pos: ChunkPos) -> Arc<JavaChunk> {
        self.java_encode(self.live(pos), pos)
    }

    /// The Java encoding of a chunk, if there is one of it as it is now.
    fn java_encoded(&self, live: &LiveChunk, pos: ChunkPos) -> Option<Arc<JavaChunk>> {
        self.light_up_around(pos);
        if live.generated.load(Ordering::Acquire) && crate::data::biome_looks::changes() == 0 {
            return Some(self.template_java.get_or_init(|| Arc::new(JavaChunk::build(&self.template, self.compression_level, true, self.java_raw_below))).clone());
        }
        live.sent.store(self.look_at_clock(), Ordering::Relaxed);
        let e = live.java.read().clone()?;
        if live.java_uses.fetch_add(1, Ordering::Relaxed) > 0 && self.guesses_too_much(pos, &e.hiding) {
            // (To stay: that one is worth making small.)
            live.java_uses.store(MANY_USES, Ordering::Relaxed);
            *live.java.write() = None;
            return None;
        }
        Some(e)
    }

    fn java_encode(&self, live: Arc<LiveChunk>, pos: ChunkPos) -> Arc<JavaChunk> {
        if let Some(e) = self.java_encoded(&live, pos) {
            return e;
        }
        let (edits, chunk) = loop {
            let edits = live.edits.load(Ordering::Acquire);
            let chunk = live.chunk.glance();
            // (The game goes on meanwhile. A client is only told of blocks that change later,
            // so the light has to be that of the blocks it gets.)
            if !self.light_waits(pos) && live.edits.load(Ordering::Acquire) == edits {
                break (edits, chunk);
            }
            self.light_up_around(pos);
        };
        let chunk = chunk.unveiled();
        let (out, hiding) = self.buried(pos, &chunk);
        let (out, plain_from) = if self.has_plain_air() { high_air::leave_out(&chunk, out) } else { (out, high_air::NOWHERE) };
        let e = Arc::new(JavaChunk { hiding, plain_from, ..JavaChunk::build(out.as_ref().unwrap_or(&chunk), self.compression_level, worth_it(&live.java_uses), self.java_raw_below) });
        live.keep_encoded(&live.java, &e, edits);
        e
    }

    /// Bedrock chunk packet tail for `pos` (shared, cheap to clone), waiting for generation.
    pub fn bedrock_chunk(&self, pos: ChunkPos) -> Arc<BedrockChunk> {
        self.bedrock_encode(self.live(pos), pos)
    }

    /// The Bedrock encoding of a chunk, if there is one of it as it is now.
    fn bedrock_encoded(&self, live: &LiveChunk, pos: ChunkPos) -> Option<Arc<BedrockChunk>> {
        if live.generated.load(Ordering::Acquire) && crate::data::biome_looks::changes() == 0 {
            return Some(self.template_bedrock.get_or_init(|| Arc::new(BedrockChunk::build(&self.template, self.compression_level, true, pos))).clone());
        }
        live.sent.store(self.look_at_clock(), Ordering::Relaxed);
        let e = live.bedrock.read().clone()?;
        if live.bedrock_uses.fetch_add(1, Ordering::Relaxed) > 0 && self.guesses_too_much(pos, &e.hiding) {
            // (To stay: that one is worth making small.)
            live.bedrock_uses.store(MANY_USES, Ordering::Relaxed);
            *live.bedrock.write() = None;
            return None;
        }
        Some(e)
    }

    /// A player has got these chunks: what was made to be sent goes at once where nobody else is near.
    pub fn have_gone(&self, list: impl Iterator<Item = ChunkPos>) {
        let views = self.views.all();
        let list: Vec<ChunkPos> = list.collect();
        for l in list.iter().filter(|p| only_one_near(&views, **p)).filter_map(|p| self.loaded(*p)) {
            l.drop_encoded();
        }
        if let Some(f) = &self.far {
            f.have_gone(&list, &views);
        }
    }

    /// Whether a chunk is as it was when `e` was made.
    pub fn bedrock_is_still(&self, pos: ChunkPos, e: &Arc<BedrockChunk>) -> bool {
        let Some(live) = self.loaded(pos) else { return false };
        let now = if live.generated.load(Ordering::Acquire) { self.bedrock_encoded(&live, pos) } else { live.bedrock.read().clone() };
        now.is_some_and(|now| Arc::ptr_eq(&now, e) || (now.sub_chunk_count, now.spliced.len, now.spliced.adler) == (e.sub_chunk_count, e.spliced.len, e.spliced.adler))
    }

    fn bedrock_encode(&self, live: Arc<LiveChunk>, pos: ChunkPos) -> Arc<BedrockChunk> {
        if let Some(e) = self.bedrock_encoded(&live, pos) {
            return e;
        }
        let edits = live.edits.load(Ordering::Acquire);
        let chunk = live.chunk.glance().unveiled();
        let (out, hiding) = self.buried(pos, &chunk);
        let e = Arc::new(BedrockChunk { hiding, ..BedrockChunk::build(out.as_ref().unwrap_or(&chunk), self.compression_level, worth_it(&live.bedrock_uses), pos) });
        live.keep_encoded(&live.bedrock, &e, edits);
        e
    }

    /// Load a chunk (or queue its generation) without waiting, marking it in use; true once
    /// it is live (force-loaded chunks).
    pub fn load_if_ready(&self, pos: ChunkPos) -> bool {
        self.try_live(pos).is_some()
    }

    /// Mark the chunks around a player as in use so they stay loaded.
    pub fn keep_loaded(&self, center: ChunkPos, radius: i32) {
        let now = self.look_at_clock();
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let p = ChunkPos { x: center.x + dx, z: center.z + dz };
                if let Some(l) = self.shards[p.shard()].read().get(&p) {
                    l.last_used.store(now, Ordering::Relaxed);
                }
            }
        }
    }

    /// The game goes on in the chunks within `radius` of each player, and reads their
    /// neighbours at most.
    pub fn goes_on_within(&self, radius: i32) {
        self.near.store(radius, Ordering::Relaxed);
    }

    /// Whether a chunk is only there to be seen: the game does nothing in it.
    fn only_seen(&self, pos: ChunkPos) -> bool {
        let near = self.near.load(Ordering::Relaxed);
        near >= 0 && !self.views.near(pos, near + 1)
    }

    /// Whether a chunk is more than `ahead` further out than the game goes on: `fetch_around` comes
    /// for it before the game gets there.
    fn far_out(&self, pos: ChunkPos, ahead: i32) -> bool {
        let near = self.near.load(Ordering::Relaxed);
        near < 0 || !self.views.near(pos, near + 1 + ahead + 1)
    }

    /// A player came into this chunk: what the game will read there and a little further on is in
    /// memory from now on. Only for threads that may wait for the disk.
    fn fetch_around(&self, center: ChunkPos) {
        let near = self.near.load(Ordering::Relaxed);
        if near < 0 {
            return;
        }
        let r = near + 1 + AHEAD;
        let mut all: Vec<ChunkPos> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| ChunkPos { x: center.x + x, z: center.z + z })).collect();
        all.sort_unstable_by_key(|p| (p.x - center.x).abs().max((p.z - center.z).abs()));
        for p in all {
            let l = self.shards[p.shard()].read().get(&p).cloned();
            if let Some(l) = l {
                let away = (p.x - center.x).abs().max((p.z - center.z).abs());
                l.chunk.fetch(away <= near + 1 + NEXT);
            }
        }
    }

    /// Look at a whole chunk as it is now (loading it if needed). `f` holds no lock: it may
    /// wait for others who want to change the chunk, or light it.
    pub fn read_chunk<R>(&self, pos: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> R {
        let c = self.live(pos).chunk.read().clone();
        f(&c)
    }

    /// The game time in ticks.
    #[inline]
    pub fn game_time(&self) -> u64 {
        self.game_time.load(Ordering::Relaxed)
    }

    pub fn set_game_time(&self, t: u64) {
        self.game_time.store(t, Ordering::Relaxed);
    }

    /// Change a loaded chunk's biomes block by block (`/fillbiome`): `f(x, y, z, biome)`
    /// gives each block's new biome. How many blocks changed, or None if not loaded.
    pub fn fill_biomes(&self, pos: ChunkPos, mut f: impl FnMut(i32, i32, i32, u8) -> u8) -> Option<usize> {
        let l = self.loaded(pos)?;
        let mut n = 0;
        {
            let mut g = l.chunk.write();
            let c = Arc::make_mut(&mut *g);
            for (s, sec) in c.sections.iter_mut().enumerate() {
                for i in 0..4096usize {
                    let cur = sec.biomes.get(i) as u8;
                    let new = f(pos.x * 16 + (i & 15) as i32, min_y() + s as i32 * 16 + (i >> 8) as i32, pos.z * 16 + ((i >> 4) & 15) as i32, cur);
                    if new != cur {
                        sec.biomes.set(i, new as u16, chunk::BIOME_MIN_BITS);
                        n += 1;
                    }
                }
            }
        }
        if n > 0 {
            self.changes.mark(pos);
            self.changed(&l);
            self.at(pos).touch(pos, &l);
        }
        Some(n)
    }

    /// A loaded chunk's biomes as Java's chunks_biomes packet carries them.
    pub fn java_biomes(&self, pos: ChunkPos) -> Option<Vec<u8>> {
        let l = self.loaded(pos)?;
        let c = l.chunk.read();
        Some(encode::java_biomes(&c))
    }

    /// Biomes look different from now on: no chunk is sent any more as it was put down for the
    /// network. Gives all there are.
    pub fn looks_changed(&self) -> Vec<ChunkPos> {
        let mut out = self.far.as_ref().map_or(Vec::new(), |f| f.looks_changed());
        for shard in &self.shards {
            for (p, l) in shard.read().iter() {
                l.edits.fetch_add(1, Ordering::AcqRel);
                (*l.java.write(), *l.bedrock.write()) = (None, None);
                out.push(*p);
            }
        }
        out
    }

    /// A chunk's biomes as Java's chunks_biomes packet carries them, if one of these is among
    /// them: of the real chunk, or of what it looks like from afar.
    pub fn biomes_with(&self, pos: ChunkPos, some: impl Fn(u8) -> bool) -> Option<Vec<u8>> {
        let c = match self.loaded(pos) {
            Some(l) => l.chunk.glance(),
            None => self.far.as_ref()?.glance(pos)?,
        };
        let has = |s: &chunk::Section| match s.biomes.look() {
            chunk::Inside::One(b) => some(b as u8),
            chunk::Inside::Many(all, _) => all.iter().any(|&b| some(b as u8)),
        };
        c.sections.iter().any(has).then(|| encode::java_biomes(&c))
    }

    /// The terrain generator (None in superflat worlds).
    pub fn generator(&self) -> Option<&worldgen::terrain::Generator> {
        self.pipeline.as_ref().map(|p| &p.generator)
    }

    /// The generator structures are placed with (`/place`, the jigsaw block): the terrain
    /// generator, or in a superflat overworld one that answers like vanilla's
    /// `FlatLevelSource` with the template's column. `generator()` stays None there.
    /// The world generates structures (`generate_structures` when it was made): vanilla's
    /// `findNearestMapStructure` finds none in a world without them.
    pub fn generates_structures(&self) -> bool {
        self.structures
    }

    pub fn structure_generator(&self) -> Option<&worldgen::terrain::Generator> {
        if let Some(p) = &self.pipeline {
            return Some(&p.generator);
        }
        if let Some(p) = &self.flat_pipeline {
            return Some(&p.generator);
        }
        let settings = self.flat.as_ref()?;
        let flat = self.flat_generator.get_or_init(|| {
            settings.generator(self.seed, self.dim).map_err(|e| log::warn!("no structure generator for the flat world: {e}")).ok()
        });
        flat.as_ref()
    }

    /// A loaded chunk's worldgen heightmaps as far as they were asked for (see `LiveChunk`).
    pub fn wg_heights(&self, pos: ChunkPos) -> Option<WgHeights> {
        let l = self.loaded(pos)?;
        let maps = l.wg_heights.lock().clone();
        maps.iter().any(|m| m.is_some()).then_some(maps)
    }

    /// Keep a loaded chunk's worldgen heightmaps (those it has none of yet).
    pub fn set_wg_heights(&self, pos: ChunkPos, maps: WgHeights) {
        if let Some(l) = self.loaded(pos) {
            let mut have = l.wg_heights.lock();
            for (h, m) in have.iter_mut().zip(maps) {
                if h.is_none() {
                    *h = m;
                }
            }
        }
    }

    /// The structure starts of this world's chunks (None where structures are off).
    pub fn structure_store(&self) -> Option<&worldgen::structure::Store> {
        self.gen_pipeline().and_then(|p| p.structures.as_ref())
    }

    /// A chunk that already exists, in memory or on disk (never generates one).
    fn existing(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        let shard = &self.shards[pos.shard()];
        if let Some(l) = shard.read().get(&pos) {
            return Some(l.clone());
        }
        if let Some(g) = self.gate.get() {
            return if g.is_the_game() { self.fetch(g, pos, gate::How::Saved) } else { self.look_outside(g, pos) };
        }
        if self.pending[pos.shard()].lock().contains_key(&pos) || self.elsewhere(pos) {
            return None;
        }
        let c = self.load(pos)?;
        Some(self.insert(&mut shard.write(), pos, Arc::new(c), false, false))
    }

    /// How many maps point at the start of `structure` in chunk `pos` (vanilla
    /// `StructureStart.references`), from the saved chunk if it exists, else from the start
    /// held for generation. None when there is no such start.
    pub fn start_references(&self, pos: ChunkPos, structure: usize) -> Option<i32> {
        let key = worldgen::structure::registry().defs[structure].full_id();
        if let Some(l) = self.existing(pos) {
            let c = l.chunk.read();
            let extra = c.extra.see();
            let start = extra.compound("structures").and_then(|s| s.compound("starts")).and_then(|s| s.compound(&key))?;
            let saved = start.int("references").unwrap_or(0) as i32;
            // A map made while the chunk was being generated counted on the start only.
            return Some(saved.max(self.structure_store().map_or(0, |st| st.map_references(pos.x, pos.z, structure))));
        }
        let (g, st) = (self.structure_generator()?, self.structure_store()?);
        st.start_of(g, pos.x, pos.z, structure).map(|s| s.lock().unwrap().references)
    }

    /// One more map points at the start of `structure` in chunk `pos`
    /// (`StructureManager.addReference`): saved with the chunk, or with the start once its
    /// chunk is generated.
    pub fn add_start_reference(&self, pos: ChunkPos, structure: usize) {
        use crate::nbt::Tag;
        let key = worldgen::structure::registry().defs[structure].full_id();
        if let Some(l) = self.existing(pos) {
            let mut w = l.chunk.write();
            let has = w.extra.see().compound("structures").and_then(|s| s.compound("starts")).is_some_and(|s| s.compound(&key).is_some());
            if !has {
                return;
            }
            let chunk = Arc::make_mut(&mut *w);
            if let Some(Tag::Compound(st)) = chunk.extra.open().get_mut("structures")
                && let Some(Tag::Compound(starts)) = st.get_mut("starts")
                && let Some(Tag::Compound(start)) = starts.get_mut(&key)
            {
                let n = start.int("references").unwrap_or(0) as i32;
                start.insert("references", Tag::Int(n + 1));
            }
            drop(w);
            l.dirty.store(true, Ordering::Relaxed);
            return;
        }
        if let (Some(g), Some(st)) = (self.structure_generator(), self.structure_store()) {
            st.add_map_reference(g, pos.x, pos.z, structure);
        }
    }

    /// Where the explorer map references to starts in ungenerated chunks are saved.
    fn map_refs_path(&self) -> PathBuf {
        self.dim.folder(&self.dir).join("data/flint/structure_references.dat")
    }

    /// Read the saved explorer map references (before any chunk generates).
    fn load_map_references(&self) {
        let Some(st) = self.structure_store() else { return };
        let path = self.map_refs_path();
        if !path.exists() {
            return;
        }
        match read_gzip_nbt(&path) {
            Ok(root) => st.load_map_references(root.compound("data").unwrap_or(&root)),
            Err(e) => log::warn!("{}: {e}", path.display()),
        }
    }

    /// Save the explorer map references if they changed.
    fn save_map_references(&self) {
        let Some(c) = self.structure_store().and_then(|st| st.take_map_references_tag()) else { return };
        let path = self.map_refs_path();
        // (Held on to: the files of a world a plugin removes are not to come back.)
        let store = self.store.lock();
        if store.closed() {
            return;
        }
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(c));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Err(e) = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| write_gzip_nbt(&path, &root)) {
            log::error!("saving {} failed: {e}", path.display());
        }
    }

    /// Whether the chunk is in memory (never loads or generates it).
    #[inline]
    pub fn is_loaded(&self, pos: ChunkPos) -> bool {
        over::not_in_thoughts();
        self.shards[pos.shard()].read().contains_key(&pos)
    }

    /// The block at a position if its chunk is in memory (never loads or waits). Outside the
    /// world's height: air.
    #[inline]
    pub fn loaded_block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        if !self.dim.contains_y(y) {
            return Some(ids::AIR);
        }
        if over::on() {
            return self.thought_block(x, y, z);
        }
        let l = self.loaded(ChunkPos::of_block(x, z))?;
        let c = l.chunk.read();
        Some(c.get(x & 15, y - min_y(), z & 15))
    }

    /// Schedule a block (`kind` Block, `ty` = block index) or fluid tick `delay` ticks from now.
    /// Ignored when the chunk is not loaded or the position already waits for one.
    pub fn schedule_tick(&self, kind: ticks::Kind, pos: [i32; 3], ty: ticks::TickType, delay: u32, priority: i8) {
        if over::on() {
            return self.think_tick((kind, pos, ty, delay, priority));
        }
        let now = self.game_time();
        if self.at(ChunkPos::of_block(pos[0], pos[2])).ticks.lock().schedule(kind, pos, ty, now + delay as u64, priority) {
            if let Some(l) = self.loaded(ChunkPos::of_block(pos[0], pos[2])) {
                l.dirty.store(true, Ordering::Relaxed);
            }
        }
    }

    /// The block ticks waiting in a box, both corners included.
    pub fn block_ticks_inside(&self, min: [i32; 3], max: [i32; 3]) -> Vec<ticks::Scheduled> {
        let chunks = (min[0] >> 4..=max[0] >> 4).flat_map(|x| (min[2] >> 4..=max[2] >> 4).map(move |z| ChunkPos { x, z }));
        chunks.flat_map(|c| self.at(c).ticks.lock().blocks.inside(c, min, max)).collect()
    }

    /// The second half of vanilla's `LevelTicks.copyAreaFrom`: these block ticks at another place too, in
    /// the same order among each other. Where one of the kind waits already, that one stays.
    pub fn copy_block_ticks(&self, from: &[ticks::Scheduled], by: [i32; 3]) {
        let (Some(first), Some(last)) = (from.iter().map(|t| t.sub).min(), from.iter().map(|t| t.sub).max()) else { return };
        for t in from {
            let pos = [0, 1, 2].map(|i| t.pos[i] + by[i]);
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            if self.at(chunk).ticks.lock().schedule_copy(ticks::Kind::Block, ticks::Scheduled { pos, sub: t.sub - first + last + 1, ..*t })
                && let Some(l) = self.loaded(chunk)
            {
                l.dirty.store(true, Ordering::Relaxed);
            }
        }
    }

    /// `read_chunk` if the chunk is in memory (never loads it).
    pub fn with_loaded_chunk<R>(&self, pos: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> Option<R> {
        let c = self.loaded(pos)?.chunk.read().clone();
        Some(f(&c))
    }

    /// A look at a chunk at the edge of the land that is there, one that waits to be made whole
    /// (`Pipeline::with_begun`).
    pub fn with_begun_chunk<R>(&self, pos: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> Option<R> {
        self.gen_pipeline()?.with_begun(pos, f)
    }

    /// Like `with_loaded_chunk`, reading the chunk from disk when it is not in memory
    /// (never generates one): vanilla's structure lookups load the chunks holding starts.
    pub fn with_existing_chunk<R>(&self, pos: ChunkPos, f: impl FnOnce(&Chunk) -> R) -> Option<R> {
        let c = self.existing(pos)?.chunk.read().clone();
        Some(f(&c))
    }

    /// A chunk in memory, marked as used, to read again and again (`LiveChunk::read`)
    /// without looking it up each time.
    pub fn hold(&self, pos: ChunkPos) -> Option<Arc<LiveChunk>> {
        let l = self.loaded(pos)?;
        l.last_used.store(self.now(), Ordering::Relaxed);
        Some(l)
    }

    /// The chunks at these places that are in memory. Whoever keeps them for more than a tick has
    /// to say so again and again (`still_held`), and must let go of them when nobody needs them:
    /// they do not unload.
    pub fn hold_all(&self, at: &[ChunkPos]) -> Vec<Option<Arc<LiveChunk>>> {
        at.iter().map(|&p| self.hold(p)).collect()
    }

    /// A chunk that somebody has held for longer is still in use.
    #[inline]
    pub fn still_held(&self, l: &LiveChunk) {
        let now = self.now();
        if l.last_used.load(Ordering::Relaxed) != now {
            l.last_used.store(now, Ordering::Relaxed);
        }
    }

    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !self.dim.contains_y(y) {
            return ids::AIR;
        }
        if over::on() {
            return self.thought_block(x, y, z).unwrap_or(ids::AIR);
        }
        self.live(ChunkPos::of_block(x, z)).chunk.read().get(x & 15, y - min_y(), z & 15)
    }

    /// The block to ask whether it carries redstone power: the one there, but for an open shulker
    /// box one with just its back.
    #[inline]
    pub fn unlidded(&self, near: &Near, x: i32, y: i32, z: i32) -> u16 {
        self.any(|t| t.lids.stand_in([x, y, z])).unwrap_or_else(|| self.block_near(near, x, y, z))
    }

    /// The block to ask what can lean on it (`getBlockSupportShape`): as above, and for one that
    /// a piston moves a block of that shape.
    #[inline]
    pub fn support(&self, x: i32, y: i32, z: i32) -> u16 {
        self.any(|t| t.lids.stand_in([x, y, z])).or_else(|| self.moved_holds([x, y, z])).unwrap_or_else(|| self.get_block(x, y, z))
    }

    /// `support` for many reads close together.
    #[inline]
    pub fn support_near(&self, near: &Near, x: i32, y: i32, z: i32) -> u16 {
        self.any(|t| t.lids.stand_in([x, y, z])).or_else(|| self.moved_holds([x, y, z])).unwrap_or_else(|| self.block_near(near, x, y, z))
    }

    /// `get_block` for many reads close together.
    #[inline]
    pub fn block_near(&self, near: &Near, x: i32, y: i32, z: i32) -> u16 {
        self.read_near(near, x, y, z, |pos| Some(self.live(pos))).unwrap_or(ids::AIR)
    }

    /// `loaded_block` for many reads close together.
    #[inline]
    pub fn loaded_block_near(&self, near: &Near, x: i32, y: i32, z: i32) -> Option<u16> {
        self.read_near(near, x, y, z, |pos| self.loaded(pos))
    }

    /// `set_block` has just made this the block there: `block_near` need not look.
    #[inline]
    pub fn wrote_near(&self, near: &Near, [x, y, z]: [i32; 3], state: u16) {
        if let Some(r) = &near.read {
            r.wrote(&self.here.recent, x, y, z, state);
        }
    }

    #[inline]
    fn read_near(&self, near: &Near, x: i32, y: i32, z: i32, find: impl FnOnce(ChunkPos) -> Option<Arc<LiveChunk>>) -> Option<u16> {
        if !self.dim.contains_y(y) {
            return Some(ids::AIR);
        }
        match &near.read {
            Some(r) => r.get(&self.here.recent, x, y, z, || self.read_chunk_near(near, x, y, z, find)),
            None if near.thinks => self.thought_block(x, y, z),
            None => match &near.cubes {
                Some(c) => {
                    let block = c.get(&self.here.recent, x, y, z, || self.in_chunk_near(near, x, z, find, |c| c.cube(x & 15, y - min_y(), z & 15)));
                    #[cfg(test)]
                    assert_eq!(block, self.read_chunk_near(near, x, y, z, |pos| self.loaded(pos)), "the block kept for {x} {y} {z}");
                    block
                }
                None => self.read_chunk_near(near, x, y, z, find),
            },
        }
    }

    #[inline]
    fn read_chunk_near(&self, near: &Near, x: i32, y: i32, z: i32, find: impl FnOnce(ChunkPos) -> Option<Arc<LiveChunk>>) -> Option<u16> {
        self.in_chunk_near(near, x, z, find, |c| c.get(x & 15, y - min_y(), z & 15))
    }

    #[inline]
    fn in_chunk_near<R>(&self, near: &Near, x: i32, z: i32, find: impl FnOnce(ChunkPos) -> Option<Arc<LiveChunk>>, look: impl FnOnce(&Chunk) -> R) -> Option<R> {
        self.at_chunk_near(near, x, z, find, |l| look(&l.chunk.read()))
    }

    #[inline]
    fn at_chunk_near<R>(&self, near: &Near, x: i32, z: i32, find: impl FnOnce(ChunkPos) -> Option<Arc<LiveChunk>>, look: impl FnOnce(&LiveChunk) -> R) -> Option<R> {
        let pos = ChunkPos::of_block(x, z);
        let mut chunks = near.chunks.borrow_mut();
        let i = Near::place(pos);
        let place = &mut chunks[i];
        let l = match place {
            Some((p, l)) if *p == pos => l,
            _ => {
                let l = find(pos)?;
                near.taken.set(near.taken.get() | 1 << i);
                &place.insert((pos, l)).1
            }
        };
        Some(look(l))
    }

    /// Whether a comparator may stand one or two blocks to a side of a block, where it reads what that
    /// holds: false only when none does.
    pub fn comparator_near(&self, near: &Near, [x, y, z]: [i32; 3]) -> bool {
        if near.thinks || !self.dim.contains_y(y) {
            return true;
        }
        let section = (y - min_y()) as usize >> 4;
        let at = |x: i32, z: i32| self.at_chunk_near(near, x, z, |pos| self.loaded(pos), |l| l.may_compare(section)) == Some(true);
        let over = |v: i32| match v & 15 {
            0 | 1 => -2,
            14 | 15 => 2,
            _ => 0,
        };
        let (dx, dz) = (over(x), over(z));
        at(x, z) || dx != 0 && at(x + dx, z) || dz != 0 && at(x, z + dz)
    }

    /// Whether a block in the box (corners included) may pass the test: false only when none does. (What
    /// kinds there are in a section is known without looking at its blocks.)
    pub fn may_have_near(&self, near: &Near, lo: [i32; 3], hi: [i32; 3], f: impl Fn(u16) -> bool) -> bool {
        if near.thinks {
            return true;
        }
        let up = |y: i32| ((y - min_y()).clamp(0, height() - 1) >> 4) as usize;
        let rows = up(lo[1])..=up(hi[1]);
        (lo[0] >> 4..=hi[0] >> 4).any(|cx| {
            (lo[2] >> 4..=hi[2] >> 4).any(|cz| {
                self.in_chunk_near(near, cx << 4, cz << 4, |pos| Some(self.live(pos)), |c| rows.clone().any(|s| c.sections[s].blocks.may_have(&f))) != Some(false)
            })
        })
    }

    /// Sky light at a block (15 above the world, 0 below it; always 0 in the Nether).
    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if !self.dim.has_skylight() {
            return 0;
        }
        if y >= self.dim.max_y() {
            return 15;
        }
        if y < self.dim.min_y() {
            return 0;
        }
        let li = ((y - min_y()) >> 4) as usize + 1;
        let i = (((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize;
        let pos = ChunkPos::of_block(x, z);
        self.light_up_around(pos);
        self.live(pos).chunk.read().sky[li].get(i)
    }

    /// Block light at a block (0 outside the world).
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if !self.dim.contains_y(y) {
            return 0;
        }
        let li = ((y - min_y()) >> 4) as usize + 1;
        let i = (((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize;
        let pos = ChunkPos::of_block(x, z);
        self.light_up_around(pos);
        self.live(pos).chunk.read().block_light[li].get(i)
    }

    /// Vanilla `getRawBrightness(pos, darkening)`: the larger of sky light less `darkening`
    /// and block light.
    pub fn raw_brightness(&self, x: i32, y: i32, z: i32, darkening: i32) -> i32 {
        (self.sky_light(x, y, z) as i32 - darkening).max(self.block_light(x, y, z) as i32)
    }

    /// Set a block (its light follows: `due`); returns the previous state, or None if out of
    /// range or unchanged.
    pub fn set_block(&self, x: i32, y: i32, z: i32, state: u16) -> Option<u16> {
        if over::on() {
            return self.think_block([x, y, z], state);
        }
        let r = registry();
        if !self.dim.contains_y(y) || state as usize >= r.state_count() || self.debug {
            return None;
        }
        debug_assert!(!World::searching(), "a search changes a block");
        let center = ChunkPos::of_block(x, z);
        let live = self.live(center);
        let ly = y - min_y();
        let cur = {
            let c = live.chunk.read();
            let cur = c.get(x & 15, ly, z & 15);
            // Vanilla keeps no cave air where a whole section has nothing in it.
            if cur == state || [state, cur].iter().all(|&s| r.info(s).has(flag::AIR)) && c.sections[ly as usize >> 4].is_empty() {
                return None;
            }
            cur
        };
        if light_differs(cur, state) {
            self.keep_light_of_crops(&live, [x, y, z]);
        }
        let mut g = live.chunk.write();
        let c = Arc::make_mut(&mut *g);
        let high = c.heightmaps.get(chunk::HM_WORLD_SURFACE, ((z & 15) << 4 | x & 15) as usize);
        let prev = c.set(x & 15, ly, z & 15, state);
        if prev == state {
            return None;
        }
        live.odds_after(c, [x & 15, ly, z & 15], prev, state, high);
        fix_block_entity(c, x, y, z, prev, state);
        // Most changes (redstone power, crop age, fluid levels) leave light alone (vanilla
        // `LightEngine.hasDifferentLightProperties`); the others are lit together later.
        let tracks = self.at(center);
        if light_differs(prev, state) {
            tracks.due.add(x, ly + 16, z, prev);
        }
        drop(g);
        self.opened(&tracks, prev, state, [x, y, z]);
        self.has_changed(&tracks, x, y, z, !crate::game::kind::only_power(prev, state));
        self.changed(&live);
        tracks.touch(center, &live);
        self.changes.mark(center);
        self.follow.changed(|| self.area().unwrap_or(0), [x, y, z], prev, state);
        self.after_set(x, y, z, prev, state);
        Some(prev)
    }

    /// Forget the chunks heard of so far and listen for others.
    pub fn listen(&self, ear: Ear) {
        let l = &self.here.listeners[ear as usize];
        let mut heard = l.heard.lock();
        heard.clear();
        l.many.store(0, Ordering::Release);
        // (No two rounds of any area have the same number: chunks may go from one to another.)
        let round = loop {
            match self.division.rounds.fetch_add(1, Ordering::Relaxed).wrapping_add(1) {
                0 => continue,
                n => break n,
            }
        };
        l.round.store(round, Ordering::Release);
    }

    /// The chunks that have changed, come or gone since `listen`, but for the first `known` of them
    /// (which counts on).
    pub fn heard(&self, ear: Ear, known: &mut usize) -> Vec<ChunkPos> {
        let l = &self.here.listeners[ear as usize];
        if l.many.load(Ordering::Acquire) == *known {
            return Vec::new();
        }
        let heard = l.heard.lock();
        let new = heard[*known..].to_vec();
        *known = heard.len();
        new
    }

    /// Whether this chunk is one of them.
    #[inline]
    pub fn heard_of(&self, ear: Ear, l: &LiveChunk) -> bool {
        l.touched[ear as usize].load(Ordering::Acquire) == self.here.listeners[ear as usize].round.load(Ordering::Relaxed)
    }

    /// How many blocks have been changed so far.
    pub fn block_changes(&self) -> u64 {
        self.here.recent.count()
    }

    /// The blocks changed since there were so many changes; `None` if they are too many to tell.
    pub fn blocks_changed_since(&self, count: u64) -> Option<impl Iterator<Item = [i32; 3]>> {
        self.here.recent.since(count)
    }

    /// How many blocks have been changed so far, and how many of these changes were more than power
    /// that came or went.
    #[inline]
    pub fn changes_and_built(&self) -> (u64, u64) {
        (self.here.recent.count(), self.here.recent.built())
    }

    /// `blocks_changed_since` for those that were more than that.
    pub fn blocks_built_since(&self, count: u64) -> Option<impl Iterator<Item = [i32; 3]>> {
        self.here.recent.built_since(count)
    }

    /// `watched_changes` tells when this block becomes another one. Whether it did not before.
    pub fn watch_block(&self, p: [i32; 3]) -> bool {
        self.here.recent.watch(p)
    }

    /// Whether `watched_changes` has something to tell.
    #[inline]
    pub fn watched_blocks_changed(&self) -> bool {
        self.here.recent.watched_one_changed()
    }

    /// The watched blocks that have changed since the last call (and maybe some others).
    pub fn watched_changes(&self) -> Vec<[i32; 3]> {
        self.here.recent.watched_changes()
    }

    /// No block is watched any more.
    pub fn unwatch_blocks(&self) {
        self.here.recent.unwatch();
    }

    fn next_edit(&self) -> u64 {
        #[cfg(test)]
        EDITS_HERE.set(EDITS_HERE.get() + 1);
        self.edits.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// The number of the last change to any chunk: a block, light, a biome, or that it came or
    /// went.
    #[inline]
    pub fn edits(&self) -> u64 {
        self.light_up();
        self.edits.load(Ordering::Acquire)
    }

    /// The number of the last change so far, without the light that is still to follow from it:
    /// that gets a later one.
    #[inline]
    pub fn edits_begun(&self) -> u64 {
        self.edits.load(Ordering::Acquire)
    }

    /// The number of the last change to a chunk; None: it is not in memory. (Whoever only asks for
    /// blocks need not wait for light.)
    pub fn last_edit(&self, pos: ChunkPos) -> Option<u64> {
        self.shards[pos.shard()].read().get(&pos).map(|l| l.edit.load(Ordering::Acquire))
    }

    /// What a Java client lacks of a loaded chunk's light, if anything, as the body of a light update: it knows the
    /// light from after that change. `lost`: and has been without one of the chunks around it (`encode::light_from_beside`).
    pub fn java_light_since(&self, pos: ChunkPos, edit: u64, lost: bool) -> Option<Vec<u8>> {
        self.light_up_around(pos);
        let l = self.loaded(pos)?;
        let changed = l.relit.since(edit);
        if changed == relight::NONE && !lost {
            return None;
        }
        let c = l.chunk.read();
        if changed == relight::NONE && encode::light_from_beside(&c) == relight::NONE {
            return None;
        }
        let mut out = Vec::with_capacity(6 << 10);
        encode::java_some_light(&c, changed, &mut out);
        Some(out)
    }

    /// Whether a chunk is as it was at a change's number: not loaded then and now, or loaded and
    /// not changed since.
    pub fn same_since(&self, pos: ChunkPos, loaded: bool, edit: u64) -> bool {
        self.light_up_around(pos);
        match self.shards[pos.shard()].read().get(&pos) {
            Some(l) => loaded && l.edit.load(Ordering::Acquire) <= edit,
            None => !loaded,
        }
    }

    /// A chunk's contents changed: save it, rebuild its network encodings.
    fn changed(&self, l: &LiveChunk) {
        l.edit.store(self.next_edit(), Ordering::Release);
        l.dirty.store(true, Ordering::Relaxed);
        l.generated.store(false, Ordering::Release);
        l.forget_encoded();
    }

    fn after_set(&self, x: i32, y: i32, z: i32, prev: u16, state: u16) {
        let r = registry();
        self.walks_changed(x, y, z, prev, state);
        let (was, is) = (works(prev), works(state));
        // Another block has a turn of its own, after everyone else's.
        let other = was && is && r.block_of(prev).name != r.block_of(state).name;
        if other {
            self.set_ticker(x, y, z, false);
        }
        if was != is || other {
            self.set_ticker(x, y, z, is);
        }
        let (was, is) = (is_nether_portal(prev), is_nether_portal(state));
        if was != is {
            let mut ports = self.portals.lock();
            let pos = ChunkPos::of_block(x, z);
            let list = ports.entry(pos).or_default();
            if is {
                list.push([x, y, z]);
            } else {
                list.retain(|p| *p != [x, y, z]);
                if list.is_empty() {
                    ports.remove(&pos);
                }
            }
        }
    }

    /// The nether portal blocks of a chunk that is loaded or that `load_existing` was asked for.
    pub fn portal_blocks(&self, pos: ChunkPos) -> Vec<[i32; 3]> {
        self.portals.lock().get(&pos).cloned().unwrap_or_default()
    }

    /// Make sure the portals of the chunks at `positions` that exist (in memory or saved on
    /// disk) are known, reading saved ones on several threads the first time; chunks never
    /// made are not generated. Vanilla's portal search does the same with its points of
    /// interest (`PoiManager.ensureLoadedAndValid`).
    pub fn load_existing(&self, positions: &[ChunkPos]) {
        let fresh: Vec<ChunkPos> = {
            let known = self.portals_known.lock();
            positions.iter().copied().filter(|p| !known.contains(p)).collect()
        };
        if fresh.is_empty() {
            return;
        }
        if let Some(g) = self.gate.get() {
            return self.know_portals(g, &fresh);
        }
        let now = self.look_at_clock();
        let mut missing = Vec::new();
        for &p in &fresh {
            match self.loaded(p) {
                Some(l) => l.last_used.store(now, Ordering::Relaxed),
                None if !self.pending[p.shard()].lock().contains_key(&p) && !self.elsewhere(p) => missing.push(p),
                None => {}
            }
        }
        // Chunks that were never made hold no portals (making one looks for them).
        let absent = Mutex::new(HashSet::new());
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(missing.len().div_ceil(8));
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&p) = missing.get(i) else { break };
                        // Without a generator every chunk exists (flat worlds use a template).
                        if self.pipeline.is_none() {
                            self.try_live(p);
                        } else if let Some(c) = self.load(p) {
                            let shard = &self.shards[p.shard()];
                            self.insert(&mut shard.write(), p, Arc::new(c), false, false);
                        } else {
                            absent.lock().insert(p);
                        }
                    }
                });
            }
        });
        let absent = absent.into_inner();
        for p in fresh {
            // Under the shard's lock, as `unload_idle` looks: a chunk is never dropped
            // between the look and the note.
            let shard = self.shards[p.shard()].read();
            if absent.contains(&p) || shard.contains_key(&p) {
                self.portals_known.lock().insert(p);
            }
        }
    }

    pub fn has_block_entity(&self, x: i32, y: i32, z: i32) -> bool {
        self.dim.contains_y(y) && self.live(ChunkPos::of_block(x, z)).chunk.read().block_entities.contains_key(&chunk::be_key(x, y, z))
    }

    /// A block entity's saved data (vanilla form, with id and position), if any.
    pub fn block_entity(&self, x: i32, y: i32, z: i32) -> Option<crate::nbt::Compound> {
        if !self.dim.contains_y(y) {
            return None;
        }
        self.live(ChunkPos::of_block(x, z)).chunk.read().block_entities.get(&chunk::be_key(x, y, z)).cloned()
    }

    /// Entities world generation left in a loaded chunk (vanilla proto chunk `entities`),
    /// taken out so they join the world once.
    /// `None` when the chunk was not generated by this server since it was last saved
    /// with its entities (only freshly generated chunks carry the list, maybe empty).
    pub fn take_generated_entities(&self, pos: ChunkPos) -> Option<Vec<crate::nbt::Compound>> {
        use crate::nbt::Tag;
        let l = self.shards[pos.shard()].read().get(&pos).cloned()?;
        l.chunk.read().extra.see().get("entities")?;
        let list = Arc::make_mut(&mut *l.chunk.write()).extra.open().remove("entities");
        l.dirty.store(true, Ordering::Relaxed);
        match list {
            Some(Tag::List(_, v)) => Some(v.into_iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }).collect()),
            _ => Some(Vec::new()),
        }
    }

    /// Where a chunk is, for its biomes (`Chunk::settle`).
    fn spot(&self, pos: ChunkPos) -> zoomed::Spot {
        zoomed::Spot { seed: worldgen::biome::zoom_seed(self.seed), cx: pos.x, cz: pos.z }
    }

    /// The world seed.
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Where this dimension's entity region files live (vanilla `entities` beside `region`).
    pub fn entities_dir(&self) -> std::path::PathBuf {
        self.dim.folder(&self.dir).join("entities")
    }

    /// Store a block entity's data; `id`, `x`, `y` and `z` are filled in.
    pub fn set_block_entity(&self, x: i32, y: i32, z: i32, id: &str, mut c: crate::nbt::Compound) {
        use crate::nbt::Tag;
        if over::on() {
            return over::spoil();
        }
        if !self.dim.contains_y(y) {
            return;
        }
        c.insert("id", Tag::String(crate::data::block_entities::full_id(id)));
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        self.put_block_entity(x, y, z, c);
    }

    /// `set_block_entity` for data that says itself what and where it is.
    pub fn put_block_entity(&self, x: i32, y: i32, z: i32, c: crate::nbt::Compound) {
        if over::on() {
            return over::spoil();
        }
        if !self.dim.contains_y(y) {
            return;
        }
        let l = self.live(ChunkPos::of_block(x, z));
        Arc::make_mut(&mut *l.chunk.write()).block_entities.insert(chunk::be_key(x, y, z), c);
        self.changed(&l);
        self.be_epoch.fetch_add(1, Ordering::Relaxed);
    }

    /// How many times `set_block_entity` has replaced a block entity's data.
    pub fn block_entity_epoch(&self) -> u32 {
        self.be_epoch.load(Ordering::Relaxed)
    }

    /// `set_block_entity` for data clients never see (what a sculk sensor last heard): the
    /// chunk is saved again, but its cached packets stay.
    pub fn set_block_entity_quiet(&self, x: i32, y: i32, z: i32, id: &str, mut c: crate::nbt::Compound) {
        use crate::nbt::Tag;
        if over::on() {
            return over::spoil();
        }
        if !self.dim.contains_y(y) {
            return;
        }
        c.insert("id", Tag::String(crate::data::block_entities::full_id(id)));
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        let l = self.live(ChunkPos::of_block(x, z));
        Arc::make_mut(&mut *l.chunk.write()).block_entities.insert(chunk::be_key(x, y, z), c);
        l.dirty.store(true, Ordering::Relaxed);
        l.generated.store(false, Ordering::Release);
    }

    /// A loaded chunk's block light between two block heights as the body of a Java light
    /// update (`encode::java_block_light`), for light a client cannot work out by itself
    /// (a glowing block a plugin added, which the client takes for another block). None
    /// when the chunk is not loaded.
    pub fn java_block_light(&self, pos: ChunkPos, lo_y: i32, hi_y: i32) -> Option<Vec<u8>> {
        self.light_up_around(pos);
        let slot = self.loaded(pos)?;
        let chunk = slot.chunk.read();
        let li = |y: i32| (((y - min_y()).clamp(-16, height() + 15) >> 4) + 1) as usize;
        let mut out = Vec::with_capacity(4200);
        encode::java_block_light(&chunk, li(lo_y), li(hi_y), &mut out);
        Some(out)
    }

    /// Another number after a chunk has come or gone: `loaded_positions` is the same, in the same
    /// order, as long as this is.
    pub fn travel(&self) -> u64 {
        self.travel.load(Ordering::Acquire)
    }

    /// The positions of the chunks in memory.
    pub fn loaded_positions(&self) -> Vec<ChunkPos> {
        self.shards.iter().flat_map(|s| s.read().keys().copied().collect::<Vec<_>>()).collect()
    }

    pub fn loaded_chunks(&self) -> usize {
        self.shards.iter().map(|s| s.read().len()).sum()
    }

    fn save_chunk(&self, pos: ChunkPos, l: &LiveChunk) {
        // (One at a time: a thread that is behind may not write over what a later one wrote.)
        let _one = self.saving.lock();
        self.light_up_around(pos);
        if !l.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let chunk = l.chunk.glance().unveiled();
        if chunk.extra.see().get(pipeline::MISSING).is_some() {
            return;
        }
        let mut buf = take_buffer();
        self.saved_form(pos, &chunk, l.inhabited.load(Ordering::Relaxed), &mut buf, |buf| {
            let _still = self.stays_split();
            self.at(pos).ticks.lock().write_chunk(pos, buf, self.game_time());
        });
        if let Err(e) = region::Raw::pack(&buf).and_then(|r| self.store.lock().write_raw(pos.x, pos.z, r)) {
            log::error!("saving chunk {} {} failed: {e}", pos.x, pos.z);
            l.dirty.store(true, Ordering::Relaxed);
        }
        keep_buffer(buf);
        // What far viewers were shown of this chunk is out of date now.
        for f in self.fars() {
            f.forget(pos);
        }
    }

    /// A chunk as it is saved. `ticks` writes its scheduled ticks.
    fn saved_form(&self, pos: ChunkPos, chunk: &Chunk, inhabited: u64, buf: &mut Vec<u8>, ticks: impl FnOnce(&mut Vec<u8>)) {
        let mut c = chunk.frame_nbt(pos.x, pos.z);
        c.insert(INHABITED, Tag::Long(inhabited as i64));
        ticks::SAVED.iter().for_each(|k| drop(c.remove(k)));
        self.past.save_heights(pos, &mut c);
        chunk.write_nbt(&c, buf, ticks);
    }

    /// Save the chunks at the rim of the generated land that are half made: what their
    /// neighbours' features put into them is nowhere else.
    fn save_begun(&self) {
        self.save_begun_too(false, &|_, _| {});
    }

    /// The same, and `also` gets each of them the way it is saved. `only_idle`: only of those
    /// that nobody needs, which can be forgotten then.
    fn save_begun_too(&self, only_idle: bool, also: &dyn Fn(ChunkPos, &region::Raw)) {
        let Some(p) = self.gen_pipeline() else { return };
        p.save_begun(only_idle, |pos, chunk, heights| {
            let mut c = chunk.to_nbt(pos.x, pos.z);
            // (Its light comes last of all.)
            c.remove("flint:light");
            // (Nor are its biomes of 4x4x4 blocks of use once it has its features.)
            let terrain = c.str("status") == Some("minecraft:terrain");
            let mut biomes = if terrain { p.generator.noise_biomes(pos.x, pos.z).to_sections() } else { HashMap::new() };
            if let Some(Tag::List(_, sections)) = c.get_mut("sections") {
                for s in sections.iter_mut().filter_map(|t| if let Tag::Compound(s) = t { Some(s) } else { None }) {
                    s.remove("SkyLight");
                    s.remove("BlockLight");
                    if let Some(b) = s.int("Y").and_then(|y| biomes.remove(&(y as i32))) {
                        s.insert("noise_biomes", Tag::Compound(b));
                    }
                }
            }
            if let (Some(heights), Some(Tag::Compound(all))) = (heights, c.get_mut("Heightmaps")) {
                for ((_, name), of) in pipeline::TERRAIN_HEIGHTS.iter().zip(heights) {
                    let mut p = chunk::Packed::new(self.dim.heightmap_bits(), 256);
                    of.iter().enumerate().for_each(|(i, h)| p.set(i, (h - self.dim.min_y()) as u32));
                    all.insert(*name, Tag::LongArray(p.longs().iter().map(|&l| l as i64).collect()));
                }
            }
            let mut buf = Vec::with_capacity(16 * 1024);
            nbt::write_root(&c, &mut buf);
            let write = |r| {
                also(pos, &r);
                self.store.lock().write_raw(pos.x, pos.z, r)
            };
            let saved = region::Raw::pack(&buf).and_then(write);
            if let Err(e) = &saved {
                log::error!("saving the begun chunk {} {} failed: {e}", pos.x, pos.z);
            }
            saved.is_ok()
        });
    }

    /// What was saved is on the disk, and there to stay.
    fn flush_regions(&self) {
        if let Err(e) = self.store.lock().flush() {
            log::error!("flushing region files failed: {e}");
        }
    }

    /// Save every changed chunk. Returns how many were written.
    pub fn save_all(&self) -> usize {
        self.light_up();
        let mut n = 0;
        for shard in &self.shards {
            let entries: Vec<(ChunkPos, Arc<LiveChunk>)> =
                shard.read().iter().filter(|(_, l)| l.dirty.load(Ordering::Relaxed)).map(|(p, l)| (*p, l.clone())).collect();
            for (p, l) in entries {
                self.save_chunk(p, &l);
                n += 1;
            }
        }
        self.save_begun();
        self.flush_regions();
        self.save_map_references();
        n
    }

    /// Save and drop chunks nobody has touched for `idle_secs`.
    pub fn unload_idle(&self, idle_secs: u32) -> usize {
        let now = self.look_at_clock();
        let mut n = 0;
        if let Some(f) = &self.far {
            f.evict(self.views.all().iter().map(|v| (v.center, v.far)), now);
        }
        if let Some(f) = self.scouts.get().and_then(|f| f.as_ref()) {
            f.evict(std::iter::empty(), now);
        }
        self.packing.unlike.lock().retain(|p, _| self.views.contain(*p));
        self.forget_those_beside();
        if let Some(p) = self.gen_pipeline() {
            p.tidy();
            // Half made chunks nobody needs are forgotten once they are saved. (A backup under
            // way does that itself: `Held::begun`.)
            let _one = self.saving.lock();
            if !self.store.lock().is_frozen() {
                self.save_begun_too(true, &|_, _| {});
            }
        }
        for shard in &self.shards {
            let idle: Vec<(ChunkPos, Arc<LiveChunk>)> = shard
                .read()
                .iter()
                .inspect(|(_, l)| l.tidy_walks(now))
                .filter(|(_, l)| now.saturating_sub(l.last_used.load(Ordering::Relaxed)) >= idle_secs)
                .map(|(p, l)| (*p, l.clone()))
                .collect();
            for (p, l) in idle {
                self.save_chunk(p, &l);
                if let Some(g) = self.gate.get() {
                    // (The game lets go of it itself, between two turns.)
                    drop(l);
                    g.may_leave(p, idle_secs);
                    continue;
                }
                n += self.let_go_if(p, l, now, idle_secs) as usize;
            }
        }
        self.flush_regions();
        self.forget_starts();
        n
    }

    /// Drop a chunk that is saved, if nobody started using it again meanwhile, and no light of the
    /// chunks beside it is still to come in.
    fn let_go_if(&self, p: ChunkPos, l: Arc<LiveChunk>, now: u32, idle_secs: u32) -> bool {
        self.light_up_around(p);
        let w = self.shards[p.shard()].write();
        let goes = Arc::strong_count(&l) == 2 && !self.light_waits(p) && !l.dirty.load(Ordering::Relaxed) && now.saturating_sub(l.last_used.load(Ordering::Relaxed)) >= idle_secs;
        if goes {
            self.drop_chunk(w, p);
        }
        goes
    }

    /// A chunk goes out of memory.
    fn drop_chunk(&self, mut w: parking_lot::RwLockWriteGuard<rustc_hash::FxHashMap<ChunkPos, Arc<LiveChunk>>>, p: ChunkPos) {
        let gone = w.remove(&p);
        crate::memory::slim(&mut *w);
        self.travel.fetch_add(1, Ordering::Release);
        self.next_edit();
        let _still = self.stays_split();
        let tracks = self.at(p);
        gone.iter().for_each(|l| tracks.touch(p, l));
        tracks.ticks.lock().unload_chunk(p);
        if tracks.tickers.lock().remove(&p).is_some() {
            tracks.tickers_version.fetch_add(1, Ordering::Relaxed);
        }
        if !self.portals_known.lock().contains(&p) {
            self.portals.lock().remove(&p);
        }
        drop(w);
        self.ready.unloaded(p);
    }

    /// Make the chunks smaller that nobody has looked into since this was called last
    /// (`stow`), and drop the encodings nobody has been sent for a while: they are made again
    /// for the next player who comes along. Returns how many chunks were stowed away.
    pub fn stow_idle(&self) -> usize {
        let now = self.look_at_clock();
        let views = self.views.all();
        let alone = |p: ChunkPos| only_one_near(&views, p);
        let (mut n, mut hard, mut closed_up) = (0, 0, 0);
        for shard in &self.shards {
            let all: Vec<(ChunkPos, Arc<LiveChunk>)> = shard.read().iter().map(|(p, l)| (*p, l.clone())).collect();
            for (pos, l) in all {
                // (New land far out was packed already, and is opened once more for what its
                // generation left to do. Nobody will look into it again.)
                let done = l.in_passing.swap(false, Ordering::Relaxed) && self.only_seen(pos);
                if l.chunk.stow() || done && l.chunk.put_away() {
                    l.calm.store(0, Ordering::Relaxed);
                    n += 1;
                } else {
                    // Near players: it stays as it can be read, but what was built or lit
                    // since the last time can be small again.
                    let (edit, was) = (l.edit.load(Ordering::Acquire), l.settled.load(Ordering::Relaxed));
                    if was == FRESH {
                        l.settled.store(STAYING, Ordering::Relaxed);
                    } else if was != edit {
                        l.calm.store(0, Ordering::Relaxed);
                        if l.chunk.settle(self.spot(pos)) {
                            l.settled.store(edit, Ordering::Relaxed);
                        }
                    } else {
                        // (From `CALM` on it was done, and is counted on from there.)
                        let calm = l.calm.load(Ordering::Relaxed) + 1;
                        let now = if calm < CALM || calm > CALM && closed_up >= CLOSED_UP {
                            calm.min(CALM * 2)
                        } else if calm == CALM {
                            // (Somebody may have it in their hands: the next time, then.)
                            let done = closed_up < CLOSED_UP && l.chunk.veil(self.spot(pos), false);
                            closed_up += done as usize;
                            CALM - !done as u8
                        } else {
                            closed_up += l.chunk.close_up() as usize;
                            if calm >= CALM * 2 && l.chunk.veil(self.spot(pos), true) { CALM } else { calm.min(CALM * 2) }
                        };
                        l.calm.store(now, Ordering::Relaxed);
                    }
                }
                let quiet = now.saturating_sub(l.sent.load(Ordering::Relaxed));
                if quiet >= ENCODED_SECS || quiet >= ENCODED_SECS_ALONE && l.is_encoded() && alone(pos) {
                    l.drop_encoded();
                }
                let rests = l.chunk.rests();
                // (Near players somebody may still come by.)
                let rested = rests == stow::RESTED;
                if hard < HARDENED && (rested || rests >= LEFT_ALONE && self.far_out(pos, NEXT)) {
                    hard += l.chunk.harden(rested && quiet >= ENCODED_SECS && self.far_out(pos, AHEAD)) as usize;
                }
            }
        }
        hard += self.gen_pipeline().map_or(0, |p| p.rest(HARDENED));
        n + hard + self.fars().map(|f| f.stow(now, ENCODED_SECS)).sum::<usize>()
    }

    /// What holds surface chunks, for players and for plugins.
    fn fars(&self) -> impl Iterator<Item = &far::Far> {
        self.far.iter().chain(self.scouts.get().and_then(|f| f.as_ref()))
    }

    /// To be called every few seconds: what is only kept for a while goes when nobody asked for
    /// it lately.
    pub fn forget_idle(&self) {
        if let Some(p) = self.gen_pipeline() {
            p.generator.forget_idle();
        }
        self.fars().for_each(|f| f.forget_idle());
    }

    /// Give memory that was freed back to the system: what other threads freed of the chunks
    /// a generator thread made is only given back by that thread.
    pub fn release_memory(&self) {
        if let Some(p) = self.gen_pipeline() {
            p.release_memory();
        }
        crate::memory::release();
    }
}

/// One column of `PlayerSpawnFinder.getLevelRespawnPos`.
fn respawn_pos_in(c: &Chunk, x: i32, z: i32) -> Option<(i32, i32, i32)> {
    let r = registry();
    let top_full = |s: u16| r.shapes[r.info(s).shape as usize].iter().any(|b| b[4] >= 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0);
    let top = c.top(chunk::HM_MOTION_BLOCKING, x, z);
    let surface = c.top(chunk::HM_WORLD_SURFACE, x, z);
    let floor = c.top(chunk::HM_OCEAN_FLOOR, x, z);
    if surface <= top && surface > floor {
        return None;
    }
    let mut y = (top + 1).min(c.dim.max_y() - 1);
    while y >= c.dim.min_y() {
        let s = c.at(x, y, z);
        if r.info(s).has(flag::HAS_FLUID) {
            break;
        }
        if top_full(s) {
            return Some((x, y + 1, z));
        }
        y -= 1;
    }
    None
}

/// Vanilla `LightEngine.hasDifferentLightProperties` (plus sky passing, which Flint's sky
/// light reads from the state). Vanilla lights a place anew whenever a block there has a shape that
/// light stops at. Here it has to be another shape: farmland that dries, a daylight detector or a
/// sculk sensor with another signal leave all light as it is.
fn light_differs(old: u16, new: u16) -> bool {
    let r = registry();
    let (o, n) = (r.info(old), r.info(new));
    o.emission != n.emission
        || o.dampening != n.dampening
        || (o.has(flag::SHAPE_OCCLUSION) || n.has(flag::SHAPE_OCCLUSION)) && !light::same_faces(old, new)
        || o.has(flag::SKYLIGHT_DOWN) != n.has(flag::SKYLIGHT_DOWN)
}

/// Drop a block entity that no longer fits the block, and start an empty one for a new block
/// that has one (clients need its entry in chunk data to draw chests, signs, banners...).
fn fix_block_entity(c: &mut Chunk, x: i32, y: i32, z: i32, prev: u16, state: u16) {
    let r = registry();
    let key = chunk::be_key(x, y, z);
    let name = r.block_of(state).name;
    let has = r.info(state).has(flag::BLOCK_ENTITY);
    if !c.block_entities.is_empty() && !(has && crate::game::container::keeps_block_entity(r.block_of(prev).name, name)) {
        c.block_entities.remove(&key);
    }
    if has {
        if let Some(ty) = crate::data::block_entities::of(crate::game::kind::block(state)).filter(|_| !c.block_entities.contains_key(&key)) {
            let mut be = Compound::new();
            be.insert("id", Tag::String(crate::data::block_entities::full_id(ty)));
            be.insert("x", Tag::Int(x));
            be.insert("y", Tag::Int(y));
            be.insert("z", Tag::Int(z));
            if name == "chain_command_block" {
                // Vanilla's `newBlockEntity`: a new chain command block is always active.
                be.insert("auto", Tag::Byte(1));
            }
            if name == "structure_block" {
                // `new StructureBlockEntity`: its mode is the block's (clients read a
                // missing mode as DATA).
                be.insert("mode", Tag::String(r.prop(state, "mode").unwrap_or("load").to_ascii_uppercase()));
            }
            c.block_entities.insert(key, be);
        }
    }
}

impl pipeline::Host for World {
    fn existing(&self, pos: ChunkPos) -> Option<pipeline::Found> {
        self.light_up_around(pos);
        if let Some(c) = self.gate.get().and_then(|g| g.waits(pos)) {
            return Some(pipeline::Found::Full(Arc::unwrap_or_clone(c)));
        }
        if let Some(l) = self.loaded(pos) {
            // (Whether somebody made it is only asked where plugins make the land.)
            return Some(match self.generator() {
                Some(g) if g.own.is_none() => pipeline::Found::Shut(l.chunk.stowed()),
                _ => pipeline::Found::Full(Arc::unwrap_or_clone(l.chunk.glance())),
            });
        }
        let raw = match self.store.lock().read_raw(pos.x, pos.z) {
            Ok(raw) => raw?,
            Err(e) => {
                log::warn!("chunk {} {}: {e}", pos.x, pos.z);
                return None;
            }
        };
        // The few kilobytes it takes in the file are all there is of it until a step looks into it.
        match raw.clone().unpack().ok().and_then(|b| old::how_far(&b)) {
            Some(old::Done::Full) => Some(pipeline::Found::Shut(stow::Made::Filed(raw))),
            Some(done) => Some(pipeline::Found::Filed(raw, done == old::Done::Features)),
            None => self.unfold(pos, raw),
        }
    }

    fn unfold(&self, pos: ChunkPos, raw: region::Raw) -> Option<pipeline::Found> {
        let bytes = raw.unpack().inspect_err(|e| log::warn!("chunk {} {}: {e}", pos.x, pos.z)).ok()?;
        let (chunk, done, heights) = self.read_part(pos, &bytes, false)?;
        Some(match done {
            old::Done::Full => pipeline::Found::Full(chunk),
            _ => pipeline::Found::Begun(Box::new(pipeline::begun(chunk, heights.as_ref(), pos.x, pos.z)), done == old::Done::Features),
        })
    }

    fn deliver(&self, pos: ChunkPos, chunk: Chunk) {
        let mut w = self.shards[pos.shard()].write();
        // (Looked at with the lock held: `gate::begin` takes them all.)
        if let Some(g) = self.gate.get() {
            drop(w);
            return self.wait_in_the_hall(g, pos, chunk, true);
        }
        // New terrain is saved when it unloads, like vanilla.
        let live = self.insert(&mut w, pos, Arc::new(chunk), false, true);
        // (The generator has settled it.)
        live.settled.store(live.edit.load(Ordering::Relaxed), Ordering::Relaxed);
        self.pending[pos.shard()].lock().remove(&pos);
        for f in self.fars() {
            f.forget(pos);
        }
    }

    fn put_by(&self, pos: ChunkPos, chunk: &Chunk) {
        World::put_by(self, pos, chunk);
    }

    fn interest(&self) -> Option<pipeline::Interest> {
        let views = self.views.all();
        let now = self.look_at_clock();
        let mut chunks = HashSet::new();
        for shard in &self.pending {
            chunks.extend(shard.lock().iter().filter(|(_, asked)| asked_lately(**asked, now)).map(|(p, _)| *p));
        }
        Some(pipeline::Interest { views, chunks })
    }

    fn others_first(&self) -> bool {
        self.far.as_ref().is_some_and(|f| f.behind())
    }

    fn called_off(&self, gone: &[ChunkPos], again: &mut dyn FnMut(ChunkPos)) {
        let now = self.look_at_clock();
        for &p in gone {
            // Players name their view before they ask for its chunks, and the game marks its
            // requests here: with this lock held, nobody can be left waiting for the chunk.
            let mut pending = self.pending[p.shard()].lock();
            let asked = pending.remove(&p).flatten();
            if asked_lately(asked, now) || self.views.contain(p) {
                pending.insert(p, asked);
                again(p);
            }
        }
    }
}

/// How long a request of the game itself stands with no player near the chunk.
const ASKED_SECS: u32 = 30;

fn asked_lately(asked: Option<u32>, now: u32) -> bool {
    asked.is_some_and(|t| now.saturating_sub(t) < ASKED_SECS)
}

/// Every dimension of a world. The overworld is always open; the others open the first time
/// something needs them, so a dimension nobody visits costs no threads, memory or files.
pub struct Worlds {
    pub overworld: Arc<World>,
    others: Vec<Place>,
    /// Held while the list of the worlds plugins made is changed. (Whoever also needs a
    /// place's world takes that first.)
    listing: Mutex<()>,
}

/// A dimension's world.
#[derive(Default)]
struct Place {
    world: RwLock<Option<Arc<World>>>,
    /// The world of a plugin that was here and was removed, as long as anyone still has it.
    gone: Mutex<std::sync::Weak<World>>,
    /// It was made just now, and is being opened.
    opening: AtomicBool,
    /// How many copies are being made: of it, or it of another.
    copies: AtomicU32,
    /// It should have been a copy of another, and that went wrong.
    failed: Mutex<Option<String>>,
}

impl Worlds {
    pub fn new(overworld: Arc<World>) -> Arc<Self> {
        Arc::new(Worlds { overworld, others: dim::Dim::every().skip(1).map(|_| Place::default()).collect(), listing: Mutex::new(()) })
    }

    /// The world of a dimension, opening it if it is not open yet. (Whoever else asks for it
    /// meanwhile waits.)
    pub fn get(&self, d: dim::Dim) -> Arc<World> {
        self.opened(d).unwrap_or_else(|| self.open_in(&mut self.others[d.index() - 1].world.write(), d))
    }

    fn open_in(&self, place: &mut Option<Arc<World>>, d: dim::Dim) -> Arc<World> {
        let open = || {
            log::info!("Opening {}", d.key());
            World::open_dimension(&self.overworld, d)
        };
        place.get_or_insert_with(open).clone()
    }

    /// The world of a dimension if it is open.
    pub fn opened(&self, d: dim::Dim) -> Option<Arc<World>> {
        match d {
            dim::Dim::Overworld => Some(self.overworld.clone()),
            // (One that is just being opened is not open yet.)
            _ => self.others[d.index() - 1].world.try_read()?.clone(),
        }
    }

    /// A world for the list of those plugins make: it is there from now on, also after a
    /// restart. It opens on a thread of its own, since the terrain of some takes a moment, and
    /// so does copying all there is in another.
    pub fn make(self: &Arc<Self>, key: &str, mut made: made::Made, source: Option<copy::Source>) -> Result<dim::Dim, String> {
        let dir = &self.overworld.dir;
        let listing = self.listing.lock();
        if dim::Dim::from_key(key).is_some() {
            return Err(format!("{key} is there already"));
        }
        let mut list = made::read(dir)?;
        list.made += 1;
        made.number = list.made;
        made.copying = source.is_some();
        if made.copying && copy::saved(&made::folder(dir, key)) > 0 {
            return Err(format!("there are files of a world {key} already"));
        }
        let number = made.number;
        let listed = made.listed(key)?;
        // Nobody may still have the world that was in the place before.
        let free = |d: dim::Dim| {
            let p = &self.others[d.index() - 1];
            p.world.try_read().is_some_and(|w| w.is_none()) && p.gone.lock().strong_count() == 0
        };
        list.worlds.insert(key.to_string(), made);
        // (The list first: a world that is there and not on it could not be opened.)
        made::write(dir, &list).map_err(|e| format!("the list of worlds cannot be saved: {e}"))?;
        let d = dim::put(&listed, free).inspect_err(|_| {
            list.worlds.remove(key);
            if let Err(e) = made::write(dir, &list) {
                log::error!("The list of worlds plugins made cannot be saved: {e}");
            }
        })?;
        drop(listing);
        let (worlds, name) = (self.clone(), d.key());
        let opening = &self.others[d.index() - 1].opening;
        opening.store(true, Ordering::Release);
        *self.others[d.index() - 1].failed.lock() = None;
        let copies: Vec<usize> = source.iter().flat_map(|s| [s.from, d]).filter(|&d| d != dim::Dim::Overworld).map(|d| d.index() - 1).collect();
        copies.iter().for_each(|&i| _ = self.others[i].copies.fetch_add(1, Ordering::AcqRel));
        let copying = source.is_some();
        let undo = copies.clone();
        let done = |w: &Worlds, copies: &[usize]| copies.iter().for_each(|&i| _ = w.others[i].copies.fetch_sub(1, Ordering::AcqRel));
        let (held, begun) = std::sync::mpsc::channel();
        let opens = std::thread::Builder::new().name("open-world".into()).spawn(move || {
            let place = &worlds.others[d.index() - 1];
            let mut world = place.world.write();
            if let Some(s) = source {
                *place.failed.lock() = worlds.copy_saved(s, d, number, held).err();
                done(&worlds, &copies);
            }
            // (It may have been removed since.)
            if d.there() && d.key() == name {
                worlds.open_in(&mut world, d);
            }
            place.opening.store(false, Ordering::Release);
        });
        if let Err(e) = opens {
            opening.store(false, Ordering::Release);
            if copying {
                *self.others[d.index() - 1].failed.lock() = Some(e.to_string());
                done(self, &undo);
            } else {
                log::warn!("{key} opens when someone goes there: {e}");
            }
        }
        // (A copy begins before anything else can happen in the other world.)
        if copying {
            let _ = begun.recv();
        }
        Ok(d)
    }

    /// Copy what is saved of one dimension for another that is being opened. `held` hears of
    /// it as soon as nothing that happens in the first can do harm any more.
    fn copy_saved(&self, s: copy::Source, to: dim::Dim, number: u64, held: std::sync::mpsc::Sender<()>) -> Result<(), String> {
        let dir = &self.overworld.dir;
        let (from, folder) = (s.from.folder(dir), to.folder(dir));
        let copied = || -> io::Result<()> {
            let place = (s.from != dim::Dim::Overworld).then(|| self.others[s.from.index() - 1].world.read());
            let open = place.as_ref().map_or(Some(self.overworld.clone()), |p| (**p).clone());
            let _ = held.send(());
            if let Some(w) = open {
                // It goes on as ever, and waits for one file at a time if it has to save.
                drop(place);
                w.save_all();
                // (What another thread began to save before is written by then as well.)
                drop(w.saving.lock());
                let regions = w.store.lock().regions();
                for r in regions {
                    w.store.lock().copy(r, &folder.join("region"))?;
                }
            } else {
                // (Nobody can open it before this is done.)
                copy::files(&from, &folder, &copy::PARTS[..1])?;
            }
            match s.entities {
                Some(e) => e.recv().map_err(|_| io::Error::other("nobody keeps its entities any more"))??,
                None => copy::files(&from, &folder, &copy::PARTS[1..])?,
            }
            copy::own_entities(&folder, s.from, to, number)
        };
        copied().map_err(|e| e.to_string())?;
        // All of it is there: a server that starts again finds it.
        let _one = self.listing.lock();
        let mut list = made::read(dir)?;
        list.worlds.get_mut(to.key()).ok_or("it is not in the list of worlds")?.copying = false;
        made::write(dir, &list).map_err(|e| e.to_string())
    }

    /// Whether others are being copied from this world, or it from another: until that is
    /// done it cannot be removed.
    pub fn copying(&self, d: dim::Dim) -> bool {
        d.is_spare() && self.others[d.index() - 1].copies.load(Ordering::Acquire) > 0
    }

    /// Why this world, which should have been a copy of another, is none (asked once).
    pub fn copy_failed(&self, d: dim::Dim) -> Option<String> {
        self.others[d.index() - 1].failed.lock().take()
    }

    /// Whether a world a plugin just made is still being opened: whoever goes there waits.
    pub fn opening(&self, d: dim::Dim) -> bool {
        d.is_spare() && self.others[d.index() - 1].opening.load(Ordering::Acquire)
    }

    /// What a dimension is made of, for another like it. None where nothing says so.
    pub fn made_of(&self, d: dim::Dim) -> Option<made::Made> {
        let world = &self.overworld;
        if d.is_spare() {
            return made::read(&world.dir).ok()?.worlds.remove(d.key());
        }
        let stem = dimgen::stem(gen_settings_of(&world.dir).as_ref(), d.key())?.0;
        Some(made::Made { stem, seed: world.seed, structures: world.structures, number: 0, copying: false })
    }

    /// A world a plugin made is gone for good, its files too. Nobody may be in it any more.
    pub fn unmake(&self, d: dim::Dim) -> Result<(), String> {
        let dir = &self.overworld.dir;
        let none = || format!("{} is no world a plugin made", d.key());
        if !d.is_spare() || !d.there() {
            return Err(none());
        }
        let place = &self.others[d.index() - 1];
        // (Waits for one that is just being opened.)
        let mut world = place.world.write();
        let _one = self.listing.lock();
        let mut list = made::read(dir)?;
        list.worlds.remove(d.key()).ok_or_else(none)?;
        if let Some(w) = world.take() {
            w.stop_generation();
            // Whatever is still being saved comes too late.
            w.store.lock().close();
            *place.gone.lock() = Arc::downgrade(&w);
        }
        // (The files first: should the server be stopped right here, there is an empty world
        // of that name, and never a new one with the old one's blocks in it.)
        made::delete_files(&d.folder(dir)).map_err(|e| format!("its files cannot be moved: {e}"))?;
        made::write(dir, &list).map_err(|e| format!("the list of worlds cannot be saved: {e}"))?;
        dim::take_away(d);
        Ok(())
    }

    /// The world of a dimension to read what is saved of it: opened now if nobody was there
    /// since the server started but there are files of it; None if it was never made.
    pub fn saved(&self, d: dim::Dim) -> Option<Arc<World>> {
        if !d.there() {
            return None;
        }
        self.opened(d).or_else(|| {
            let mut files = std::fs::read_dir(d.folder(&self.overworld.dir).join("region")).ok()?;
            files.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|e| e == "mca"))).then(|| self.get(d))
        })
    }

    /// The changes of a dimension's chunks after number `since` (`World::changed_chunks`).
    /// From the first question on they are counted in every dimension, those that open later
    /// from their first chunk.
    pub fn changed_chunks(&self, d: dim::Dim, since: u64) -> (u64, Vec<ChunkPos>) {
        for w in self.open() {
            w.changes.on.store(true, Ordering::Relaxed);
        }
        self.opened(d).map_or((0, Vec::new()), |w| w.changed_chunks(since))
    }

    /// Every open world, the overworld first.
    pub fn open(&self) -> Vec<Arc<World>> {
        dim::Dim::all().filter_map(|d| self.opened(d)).collect()
    }
}

#[cfg(test)]
thread_local! {
    /// How many changes to chunks this thread has made, without the light that was still due (`light_what_is_due`).
    pub static EDITS_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::light::LightView;
    use super::*;

    /// Printed by Java: a `HashSet` of positions put into fastutil's map, whose values are
    /// walked (which numbers of the sorted list come first).
    #[test]
    fn block_entities_start_in_vanilla_order() {
        let cases: [(&[[i32; 3]], &[usize]); 3] = [
            (&[[-23, -54, 63], [-25, 31, 55], [-21, 32, 49]], &[2, 1, 0]),
            (&[[-18, -58, 55], [-29, -53, 58], [-27, -52, 53], [-27, -45, 58], [-18, -43, 62], [-26, -29, 60], [-29, -17, 57], [-27, -8, 61], [-31, -3, 48], [-28, 0, 60], [-19, 18, 55], [-25, 24, 55], [-17, 32, 62]], &[7, 11, 6, 3, 0, 5, 2, 10, 1, 9, 8, 4, 12]),
            (&[[-28, -60, 62], [-23, -56, 48], [-19, -49, 56], [-30, -48, 53], [-21, -48, 55], [-21, -44, 53], [-26, -37, 60], [-28, -36, 58], [-23, -30, 61], [-31, -22, 53], [-26, -17, 48], [-23, -13, 58], [-27, -13, 60], [-27, -11, 63], [-29, -9, 48], [-31, 3, 58], [-30, 8, 62], [-19, 9, 50], [-20, 9, 60], [-23, 15, 57], [-24, 16, 61], [-17, 19, 57], [-20, 24, 55], [-23, 31, 52], [-17, 31, 55], [-31, 31, 60], [-25, 35, 53], [-29, 37, 48], [-27, 38, 50], [-22, 39, 52]], &[21, 11, 4, 5, 9, 2, 0, 23, 10, 20, 13, 25, 29, 7, 14, 6, 16, 24, 26, 19, 27, 18, 15, 8, 22, 12, 17, 3, 1, 28]),
        ];
        for (all, want) in cases {
            let mut v = all.to_vec();
            java_load_order(&mut v);
            assert_eq!(v, want.iter().map(|&i| all[i]).collect::<Vec<_>>());
        }
    }

    /// Block entities tick in the order they came to be; a jukebox joins in with its disc.
    #[test]
    fn block_entities_take_turns() {
        let dir = std::env::temp_dir().join(format!("flint-world-turns-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = World::open(&dir, 1, 256).unwrap();
        let of = |name: &str, prop: &str| registry().state(name, |k| (k == prop).then_some("true")).unwrap();
        let (hopper, furnace, silent, playing) = (of("hopper", ""), of("furnace", ""), of("jukebox", ""), of("jukebox", "has_record"));
        let turns = |w: &World| {
            let mut all: Vec<_> = w.tickers().into_iter().flat_map(|(_, l)| l).collect();
            all.sort_unstable();
            all.into_iter().map(|(_, p)| p[0]).collect::<Vec<_>>()
        };
        for (x, state) in [(40, hopper), (3, hopper), (20, silent), (-9, furnace), (5, hopper)] {
            w.set_block(x, -60, 0, state);
        }
        assert_eq!(turns(&w), [40, 3, -9, 5]);
        w.set_block(20, -60, 0, playing);
        // Another block starts anew; the same one in another state does not.
        w.set_block(40, -60, 0, furnace);
        w.set_block(3, -60, 0, registry().with_prop(hopper, "enabled", "false"));
        assert_eq!(turns(&w), [3, -9, 5, 20, 40]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A world without its level.dat, or with a broken one, goes on with the one before it, and
    /// is not made anew.
    #[test]
    fn the_level_dat_before_is_used() {
        let dir = std::env::temp_dir().join(format!("flint-level-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        drop(World::open(&dir, 1, 256).unwrap());
        let (level, old) = (dir.join("level.dat"), dir.join("level.dat_old"));
        update_level_dat(&dir, |d| _ = d.insert("LevelName", Tag::String("mine".into()))).unwrap();
        let name = || read_gzip_nbt(&level).unwrap().compound("Data").unwrap().get("LevelName").cloned();
        let mine = name();
        std::fs::rename(&level, &old).unwrap();
        drop(World::open(&dir, 1, 256).unwrap());
        assert_eq!(name(), mine);
        std::fs::write(&level, b"half").unwrap();
        drop(World::open(&dir, 1, 256).unwrap());
        assert_eq!((name(), std::fs::read(dir.join("level.dat_corrupted")).unwrap()), (mine, b"half".to_vec()));
        // Neither can be read: that is no reason to make a new world over this one.
        std::fs::write(&level, b"half").unwrap();
        std::fs::write(&old, b"half").unwrap();
        assert!(World::open(&dir, 1, 256).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_edit_save_reload() {
        let dir = std::env::temp_dir().join(format!("flint-world-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let torch = registry().state("torch", |_| None).unwrap();
        {
            let w = World::open(&dir, 1, 256).unwrap();
            assert_eq!(w.get_block(5, -61, 5), ids::GRASS_BLOCK);
            assert_eq!(w.set_block(5, -60, 5, torch), Some(ids::AIR));
            assert_eq!(w.set_block(15, -60, 15, ids::STONE), Some(ids::AIR));
            // Light crossed into the loaded neighbour chunk.
            w.get_block(16, -60, 16);
            w.set_block(16, -60, 15, ids::STONE);
            assert_eq!(w.save_all(), 2);
        }
        let w = World::open(&dir, 1, 256).unwrap();
        assert_eq!(w.get_block(5, -60, 5), torch);
        assert_eq!(w.get_block(15, -60, 15), ids::STONE);
        assert_eq!(w.get_block(16, -60, 15), ids::STONE);
        assert_eq!(w.get_block(100, -61, 100), ids::GRASS_BLOCK);
        let l = w.live(ChunkPos { x: 0, z: 0 });
        let c = l.chunk.read();
        assert_eq!(c.light(false, 5, -60 - min_y() + 16, 5), 14);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn flat_world(name: &str, structures: bool, settings: Option<serde_json::Value>) -> (PathBuf, Arc<World>) {
        let dir = std::env::temp_dir().join(format!("flint-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures, level_type: "flat".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: settings };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        (dir, w)
    }

    /// Vanilla 26.4.1's default superflat world of seed 12345 answers `/locate structure
    /// #minecraft:village` with 336 80 and `minecraft:stronghold` with -304 -1728 (the
    /// strongholds of a superflat world are placed with ring seed 0).
    #[test]
    fn superflat_structures_are_where_vanilla_puts_them() {
        let (dir, w) = flat_world("flat-structures", true, None);
        let reg = worldgen::structure::registry();
        let g = w.structure_generator().unwrap();
        let villages: Vec<usize> = ["village_plains", "village_desert", "village_savanna", "village_snowy", "village_taiga"].iter().filter_map(|id| reg.def(id)).collect();
        let (pos, d) = worldgen::structure::locate::find_nearest(g, &villages, [0, 0, 0], 100, &mut |_, _| true).unwrap();
        assert_eq!((pos[0], pos[2], reg.defs[d].id.as_str()), (336, 80, "village_plains"));
        let (pos, _) = worldgen::structure::locate::find_nearest(g, &[reg.def("stronghold").unwrap()], [0, 0, 0], 100, &mut |_, _| true).unwrap();
        assert_eq!((pos[0], pos[2]), (-304, -1728));
        // Only the overrides: no mineshafts or ruined portals in the default preset.
        assert!(worldgen::structure::locate::find_nearest(g, &[reg.def("mineshaft").unwrap()], [0, 0, 0], 20, &mut |_, _| true).is_none());
        // A cartographer's map to a desert village, which a world of plains cannot have: the
        // thousands of plains villages on the way are not built to find that out.
        let start = std::time::Instant::now();
        assert!(worldgen::structure::locate::find_nearest(g, &[reg.def("village_desert").unwrap()], [0, 0, 0], 50, &mut |_, _| true).is_none());
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
        // Chunks a structure reaches are generated; the others are the shared template.
        let village = w.live(ChunkPos { x: 21, z: 5 });
        assert!(!Arc::ptr_eq(&village.chunk.read(), &w.template), "the village chunk is its own");
        let has_block_above_grass = (0..16).any(|x| (0..16).any(|z| w.get_block(336 + x - 8, -60, 80 + z - 8) != ids::AIR));
        assert!(has_block_above_grass, "village buildings stand on the grass");
        let plain = w.live(ChunkPos { x: 3, z: 3 });
        assert!(Arc::ptr_eq(&plain.chunk.read(), &w.template), "an empty chunk stays the template");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The netherrack around a ruined portal is there as well in chunks the portal's box does not
    /// reach, whichever chunk is read first.
    #[test]
    fn superflat_portals_spill_into_the_chunks_beside_them() {
        let settings = || {
            let layers = serde_json::json!([{ "block": "minecraft:bedrock", "height": 1 }, { "block": "minecraft:dirt", "height": 2 }, { "block": "minecraft:grass_block", "height": 1 }]);
            Some(serde_json::json!({ "biome": "minecraft:swamp", "layers": layers, "structure_overrides": ["minecraft:ruined_portals"] }))
        };
        let spilled = |name: &str, beside_first: bool| {
            let (dir, w) = flat_world(name, true, settings());
            let g = w.structure_generator().unwrap();
            let kind = worldgen::structure::registry().def("ruined_portal_swamp").unwrap();
            let (pos, _) = worldgen::structure::locate::find_nearest(g, &[kind], [0, 0, 0], 100, &mut |_, _| true).unwrap();
            let st = w.structure_store().unwrap();
            let around = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| ChunkPos { x: (pos[0] >> 4) + x, z: (pos[2] >> 4) + z }));
            let (own, beside): (Vec<ChunkPos>, Vec<ChunkPos>) = around(3).partition(|p| !st.references(g, p.x, p.z).is_empty());
            let in_order = if beside_first { [&beside, &own] } else { [&own, &beside] };
            in_order.into_iter().flatten().for_each(|p| w.read_chunk(*p, |_| ()));
            let mut found = Vec::new();
            for p in &beside {
                for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (p.x * 16 + x, p.z * 16 + z))) {
                    found.extend((-64..0).filter(|&y| ["netherrack", "magma_block"].contains(&worldgen::feature::level::block_name(w.get_block(x, y, z)))).map(|y| (x, y, z)));
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
            found
        };
        let found = spilled("flat-spill", false);
        assert!(!found.is_empty());
        assert_eq!(found, spilled("flat-spill-2", true));
    }

    /// The starts of structures far from everybody are forgotten, and a village that was half built
    /// then is the same in the end as one built in one go.
    #[test]
    fn a_village_goes_on_where_it_was_left() {
        let build = |name: &str, leave: bool| {
            let (dir, w) = flat_world(name, true, None);
            let held = || w.structure_store().unwrap().len();
            let part = |xs: std::ops::Range<i32>| xs.flat_map(|x| (-3..14).map(move |z| ChunkPos { x, z })).for_each(|p| w.read_chunk(p, |_| ()));
            part(13..21);
            if leave {
                let before = held();
                w.save_all();
                // (What the generator still has in hand is let go of once it is saved.)
                for _ in 0..3 {
                    w.unload_idle(0);
                }
                assert!(before > 400 && held() == 0, "{before}, then {}", held());
            }
            part(21..30);
            let mut blocks = Vec::new();
            for p in (13..30).flat_map(|x| (-3..14).map(move |z| ChunkPos { x, z })) {
                w.read_chunk(p, |c| blocks.extend((0..height()).flat_map(|y| (0..256).map(move |i| (y, i))).map(|(y, i)| c.get(i & 15, y, i >> 4))));
            }
            let _ = std::fs::remove_dir_all(&dir);
            blocks
        };
        let (left, whole) = (build("flat-left", true), build("flat-whole", false));
        assert!(left == whole, "{} blocks differ", left.iter().zip(&whole).filter(|(a, b)| a != b).count());
        let grass = whole.iter().filter(|b| **b == ids::GRASS_BLOCK).count();
        assert!(grass < 17 * 17 * 256, "there is a village");
    }

    /// A saved chunk that looks whole and can't be read is made anew when somebody wants it, and is
    /// no hindrance to the land beside it.
    #[test]
    fn a_chunk_that_can_not_be_read_is_made_anew() {
        let (dir, w) = flat_world("flat-broken", true, None);
        let (broken, beside) = (ChunkPos { x: 21, z: 5 }, ChunkPos { x: 22, z: 5 });
        let blocks = |w: &World, p| w.read_chunk(p, |c| (0..height()).flat_map(|y| (0..256).map(move |i| (y, i))).map(|(y, i)| c.get(i & 15, y, i >> 4)).collect::<Vec<_>>());
        let was = blocks(&w, broken);
        w.save_all();
        (0..3).for_each(|_| _ = w.unload_idle(0));
        let raw = w.store.lock().read_raw(broken.x, broken.z).unwrap().unwrap();
        let mut c = nbt::read_root(&raw.unpack().unwrap()).unwrap();
        let Some(Tag::List(_, sections)) = c.get_mut("sections") else { panic!("it has sections") };
        for s in sections {
            let Tag::Compound(s) = s else { panic!("a section") };
            s.insert("block_states", Tag::Compound(Compound::new()));
        }
        let mut bytes = Vec::new();
        nbt::write_root(&c, &mut bytes);
        assert_eq!(old::how_far(&bytes), Some(old::Done::Full));
        w.store.lock().write(broken.x, broken.z, &bytes).unwrap();
        assert!(blocks(&w, beside).contains(&ids::GRASS_BLOCK));
        (0..3).for_each(|_| _ = w.unload_idle(0));
        assert!(blocks(&w, broken) == was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Block parity with a superflat world a vanilla server made: FLINT_VANILLA_REGION = its
    /// region folder, FLINT_VANILLA_AREA = x0,z0,x1,z1 chunks (all saved full chunks),
    /// FLINT_VANILLA_SETTINGS = its generator-settings JSON (none: the default preset); seed
    /// 12345 with structures.
    #[test]
    #[ignore]
    fn superflat_matches_vanilla() {
        let Ok(region) = std::env::var("FLINT_VANILLA_REGION") else { return };
        let area: Vec<i32> = std::env::var("FLINT_VANILLA_AREA").unwrap().split(',').map(|v| v.parse().unwrap()).collect();
        let settings = std::env::var("FLINT_VANILLA_SETTINGS").ok().map(|s| serde_json::from_str(&s).unwrap());
        let (dir, w) = flat_world("flat-vanilla", true, settings);
        let r = registry();
        let mut regions: HashMap<(i32, i32), region::RegionFile> = HashMap::new();
        let (mut cells, mut wrong) = (0u64, 0u64);
        let mut shown = 0;
        let mut pairs: std::collections::BTreeMap<(&str, &str), u32> = Default::default();
        for cz in area[1]..=area[3] {
            for cx in area[0]..=area[2] {
                let f = regions.entry((cx >> 5, cz >> 5)).or_insert_with(|| region::RegionFile::open(&Path::new(&region).join(format!("r.{}.{}.mca", cx >> 5, cz >> 5)), false).unwrap());
                let Some(bytes) = f.read(cx, cz).unwrap().map(|r| r.unpack().unwrap()) else { continue };
                let nbt = nbt::read_root(&bytes).unwrap();
                if nbt.str("status").or(nbt.str("Status")) != Some("minecraft:full") {
                    continue;
                }
                let theirs = Chunk::from_nbt(&nbt).unwrap();
                w.read_chunk(ChunkPos { x: cx, z: cz }, |ours| {
                    for y in 0..height() {
                        for z in 0..16 {
                            for x in 0..16 {
                                cells += 1;
                                let (a, b) = (ours.get(x, y, z), theirs.get(x, y, z));
                                if a != b {
                                    wrong += 1;
                                    *pairs.entry((r.block_of(b).name, r.block_of(a).name)).or_insert(0u32) += 1;
                                    if shown < 12 {
                                        shown += 1;
                                        eprintln!("{} {} {}: vanilla {}#{b}, Flint {}#{a}", cx * 16 + x, y + min_y(), cz * 16 + z, r.block_of(b).name, r.block_of(a).name);
                                    }
                                }
                            }
                        }
                    }
                });
            }
        }
        // Expect some: random ticks and post-processing of the vanilla save (crops, grass
        // under paths, iron bars and torches of strongholds), and trees and plants that
        // depend on the order chunks were decorated in (as between two vanilla runs).
        eprintln!("superflat blocks compared: {cells}, different: {wrong}: {pairs:?}");
        assert!(cells > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// generate-structures off: a superflat world is the template everywhere, and its
    /// Nether builds no fortresses.
    #[test]
    fn superflat_without_structures_is_the_template() {
        let (dir, w) = flat_world("flat-nostructures", false, None);
        assert!(w.flat_pipeline.is_none());
        let village = w.live(ChunkPos { x: 21, z: 5 });
        assert!(Arc::ptr_eq(&village.chunk.read(), &w.template));
        let nether = World::open_dimension(&w, dim::Dim::Nether);
        assert!(nether.structure_store().is_none(), "no Nether structures either");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Nether and the End generate in their own worlds, keep their build ranges and
    /// light rules, and survive a save and reload.
    #[test]
    fn nether_and_end_generate_save_reload() {
        use dim::Dim;
        let dir = std::env::temp_dir().join(format!("flint-dims-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
        let glow = registry().state("glowstone", |_| None).unwrap();
        let pos = ChunkPos { x: 0, z: 0 };
        let mut kept = Vec::new();
        {
            let ow = World::open_with(&dir, 1, 256, &opts).unwrap();
            for d in [Dim::Nether, Dim::End] {
                let w = World::open_dimension(&ow, d);
                assert!(w.generator().is_some(), "{} has a generator", d.key());
                let c = w.read_chunk(pos, |c| c.clone());
                assert_eq!(c.dim, d);
                // Nothing outside the build range, in storage or on the wire.
                for si in (0..chunk::sections()).filter(|s| !d.section_range().contains(s)) {
                    assert!(c.sections[si].is_empty(), "{} section {si}", d.key());
                }
                if d == Dim::Nether {
                    assert_eq!(w.get_block(3, 0, 5), ids::BEDROCK);
                    assert_eq!(w.get_block(3, 127, 5), ids::BEDROCK);
                    assert_eq!(w.sky_light(3, 200, 5), 0);
                    assert!(c.sky.iter().all(|l| l.uniform() == Some(0)));
                    assert_eq!(w.set_block(3, 300, 5, ids::STONE), None);
                    assert_eq!(w.set_block(3, -5, 5, ids::STONE), None);
                } else {
                    let end_stone = registry().state("end_stone", |_| None).unwrap();
                    assert!((40..80).any(|y| w.get_block(0, y, 0) == end_stone), "the main island is at 0 0");
                    assert_eq!(w.sky_light(0, 200, 0), 15);
                }
                assert!(w.set_block(4, 100, 4, glow).is_some());
                assert_eq!(w.block_light(4, 101, 4), 14);
                assert!(w.save_all() >= 1);
                w.stop_generation();
                kept.push((d, w.read_chunk(pos, |c| c.clone())));
            }
            ow.stop_generation();
        }
        let ow = World::open_with(&dir, 1, 256, &opts).unwrap();
        for (d, want) in kept {
            let w = World::open_dimension(&ow, d);
            let got = w.read_chunk(pos, |c| c.clone());
            for si in 0..chunk::sections() {
                for i in 0..4096 {
                    assert_eq!(got.sections[si].blocks.get(i), want.sections[si].blocks.get(i), "{} section {si} block {i}", d.key());
                }
            }
            assert_eq!(got.heightmaps, want.heightmaps, "{} heightmaps", d.key());
            assert_eq!(w.get_block(4, 100, 4), glow);
            assert_eq!(w.block_light(4, 101, 4), 14);
            if d == Dim::Nether {
                assert!(got.sky.iter().all(|l| l.uniform() == Some(0)));
            }
            // Chunk packets cover only the range (16 sections; Bedrock's Nether 8).
            let tail = encode::bedrock_tail(&got, pos);
            assert!(tail.0 as usize <= d.bedrock_range().len());
            let java = encode::java_tail(&got);
            assert!(!java.is_empty());
            w.stop_generation();
        }
        ow.stop_generation();
        drop(ow);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Vanilla's own Nether and End chunks load, and save back the same (`FLINT_VANILLA_WORLD`,
    /// default /home/user/vworld/world, with chunk 0 0 generated in both).
    #[test]
    fn vanilla_nether_end_chunks_roundtrip() {
        use dim::Dim;
        let world = PathBuf::from(std::env::var("FLINT_VANILLA_WORLD").unwrap_or("/home/user/vworld/world".into()));
        for d in [Dim::Nether, Dim::End] {
            let mut store = RegionStore::new(d.folder(&world).join("region"));
            let Ok(Some(bytes)) = store.read(0, 0) else { continue };
            let orig = nbt::read_root(&bytes).unwrap();
            let c = Chunk::from_nbt_in(&orig, d).unwrap();
            let out = c.to_nbt(0, 0);
            assert_eq!(out.int("yPos"), orig.int("yPos"), "{}", d.key());
            // Vanilla may leave out the light-only sections below and above the range.
            let ys = |t: &Compound| {
                t.list("sections")
                    .unwrap()
                    .iter()
                    .map(|s| s.as_compound().unwrap())
                    .filter(|s| s.get("block_states").is_some())
                    .map(|s| s.int("Y").unwrap())
                    .collect::<Vec<_>>()
            };
            assert_eq!(ys(&out), ys(&orig), "{} section Ys", d.key());
            let by_y = |t: &Compound, y: i64| t.list("sections").unwrap().iter().map(|s| s.as_compound().unwrap()).find(|s| s.int("Y") == Some(y)).cloned();
            for b in orig.list("sections").unwrap() {
                let b = b.as_compound().unwrap();
                let a = by_y(&out, b.int("Y").unwrap()).expect("section kept");
                let zero = |l: Option<&[u8]>| l.is_none_or(|l| l.iter().all(|&v| v == 0));
                if !(zero(a.byte_array("BlockLight")) && zero(b.byte_array("BlockLight"))) {
                    assert_eq!(a.byte_array("BlockLight"), b.byte_array("BlockLight"), "{} block light Y {:?}", d.key(), a.int("Y"));
                }
                assert_eq!(a.byte_array("SkyLight").is_some(), d.has_skylight());
            }
            let back = Chunk::from_nbt_in(&out, d).unwrap();
            for si in d.section_range() {
                for i in 0..4096 {
                    assert_eq!(back.sections[si].blocks.get(i), c.sections[si].blocks.get(i));
                }
            }
            for name in chunk::HM_NAMES {
                assert_eq!(out.compound("Heightmaps").unwrap().long_array(name), orig.compound("Heightmaps").unwrap().long_array(name), "{} {name}", d.key());
            }
            if d == Dim::Nether {
                assert_eq!(c.get(0, 0 - min_y(), 0), ids::BEDROCK);
            }
            println!("{}: chunk 0 0 round-trips", d.key());
        }
    }

    /// Round trip through vanilla: `FLINT_TEST_WORLD=<dir> FLINT_TEST_PHASE=edit|check`.
    /// Run "edit", open and stop the world in vanilla, then run "check".
    #[test]
    #[ignore]
    fn vanilla_roundtrip() {
        let dir = PathBuf::from(std::env::var("FLINT_TEST_WORLD").expect("FLINT_TEST_WORLD"));
        let phase = std::env::var("FLINT_TEST_PHASE").expect("FLINT_TEST_PHASE");
        let r = registry();
        let gold = r.state("gold_block", |_| None).unwrap();
        let glow = r.state("glowstone", |_| None).unwrap();
        let stairs = r
            .state("oak_stairs", |k| match k {
                "facing" => Some("east"),
                "half" => Some("top"),
                _ => None,
            })
            .unwrap();
        let edits: Vec<(i32, i32, i32, u16)> =
            (0..12).map(|i| (-16, 75 + i, 16, gold)).chain([(-1, 90, 15, glow), (0, 90, 16, stairs), (-20, 80, 20, ids::AIR)]).collect();
        let w = World::open(&dir, 1, 256).unwrap();
        if phase == "edit" {
            for &(x, y, z, s) in &edits {
                w.set_block(x, y, z, s);
            }
            println!("saved {} chunks", w.save_all());
        } else {
            for &(x, y, z, s) in &edits {
                assert_eq!(w.get_block(x, y, z), s, "at {x} {y} {z}: {}", r.block_of(w.get_block(x, y, z)).name);
            }
            println!("all {} edits survived vanilla", edits.len());
        }
    }
}
