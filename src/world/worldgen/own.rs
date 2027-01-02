//! Land that a plugin makes itself: a generator of type `flint:plugin`, which a world made by a
//! plugin has (`server.create-world`), or a dimension a plugin's data pack writes down.
//!
//! The worker threads of the world's pipeline ask the plugin for one chunk after another. What
//! it says is kept for a while, since a chunk's neighbours want to know its biomes too. There is
//! not always an answer: the plugin may be gone, or make a mistake. A chunk without one is
//! empty, so that nobody waits for it for good, and never saved, so that it is made after all
//! once the plugin can.

use super::aquifer::AIR;
use super::biome::{BiomeId, NoiseBiomes, Source};
use super::df::Loader;
use super::layers::Layers;
use super::own_ground::{self, Shape};
use super::terrain::Generator;
use crate::data::blocks::registry;
use crate::nbt::Compound;
use crate::world::dim::Dim;
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long chunks wait for a plugin that is not there: it may be being loaded anew.
const PATIENCE: Duration = Duration::from_secs(5);
/// After this many mistakes in a row the plugin is not asked again until it is loaded anew.
const MISTAKES: u32 = 16;
/// How many chunks' answers are kept.
const KEPT: usize = 4096;
/// And in how many of these the blocks still are, for chunks that somebody asked about before they
/// were made.
const WITH_BLOCKS: usize = 1024;
/// The longest text that says which land is meant.
pub const NAME_MAX: usize = 4096;

/// The chunk a plugin is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// The dimension's id.
    pub world: String,
    pub land: String,
    pub seed: i64,
    pub x: i32,
    pub z: i32,
    pub min_y: i32,
    pub height: i32,
    /// How many biomes there are to choose from.
    pub biomes: usize,
}

/// A chunk of land, as a plugin made it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Land {
    /// Block states by `(layer * 16 + z) * 16 + x`, from the lowest layer up; what is missing at
    /// the end is air.
    pub blocks: Vec<u16>,
    /// The block states there may be among them, if they are known; else none.
    pub states: Vec<u16>,
    /// What is in some of them (`Wanted::height` layers of 256 at the most).
    pub contents: Vec<(u32, Compound)>,
    /// Places in the land's list of biomes: none (the first is everywhere), 16 (one for each
    /// column of 4x4 blocks) or 16 for each four layers.
    pub biomes: Vec<u8>,
    /// Its stone gets the ground that belongs to the biome.
    pub dressed: bool,
}

/// Tell `f` of all `blocks` that `is` is true of, from the first on. `wanted` are all such blocks there may be:
/// most layers have none of them, and for a few of them a layer is looked through many blocks at a time.
pub fn find(blocks: &[u16], wanted: &[u16], is: impl Fn(u16) -> bool, mut f: impl FnMut(u32, u16)) {
    if wanted.is_empty() {
        return;
    }
    for (layer, n) in blocks.chunks(256).zip(0u32..) {
        let has = |w: u16| layer.iter().fold(0, |any, &b| any | (b == w) as u16) != 0;
        if wanted.len() > 16 || wanted.iter().any(|&w| has(w)) {
            for (&b, i) in layer.iter().zip(n * 256..) {
                if is(b) {
                    f(i, b);
                }
            }
        }
    }
}

/// What went wrong.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Mistake(String),
    /// It is no use to ask again.
    Hopeless(String),
}

/// A plugin that makes land. It is asked by several threads at once.
pub trait MakesLand: Send + Sync {
    fn make(&self, wanted: &Wanted) -> Result<Land, Trouble>;
}

#[derive(Default)]
struct Makers {
    by_plugin: HashMap<String, Maker>,
    /// Those that were asked for and are not there: since when, and whether the log says so.
    absent: HashMap<String, (Instant, bool)>,
    /// The server stops: no more land is made.
    closed: bool,
}

struct Maker {
    who: Arc<dyn MakesLand>,
    mistakes: u32,
}

static MAKERS: Mutex<Option<Makers>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
/// Goes up whenever a plugin that makes land is loaded.
static LOADED: AtomicU32 = AtomicU32::new(1);

/// What tells whether a plugin was loaded since: a chunk nobody made is worth another try then.
pub fn loaded() -> u32 {
    LOADED.load(Ordering::Acquire)
}

/// This plugin makes its land itself from now on.
pub fn set_maker(plugin: &str, who: Arc<dyn MakesLand>) {
    let mut all = MAKERS.lock();
    let all = all.get_or_insert_default();
    all.absent.remove(plugin);
    all.closed = false;
    let before = all.by_plugin.insert(plugin.into(), Maker { who, mistakes: 0 });
    LOADED.fetch_add(1, Ordering::AcqRel);
    CHANGED.notify_all();
    drop(before);
}

/// The server stops, or hands over to a new one: nobody is asked for land any more, nor waited for.
pub fn close() {
    MAKERS.lock().get_or_insert_default().closed = true;
    CHANGED.notify_all();
}

/// It does so no more, unless somebody else has taken its place by now.
pub fn drop_maker(plugin: &str, who: &Arc<dyn MakesLand>) {
    let mut all = MAKERS.lock();
    let all = all.get_or_insert_default();
    if all.by_plugin.get(plugin).is_some_and(|m| Arc::ptr_eq(&m.who, who)) {
        all.by_plugin.remove(plugin);
        // (Whoever comes after it would be there already: nobody waits for that.)
        all.absent.insert(plugin.into(), (Instant::now().checked_sub(PATIENCE).unwrap_or_else(Instant::now), false));
    }
}

/// Whoever makes the land of a plugin, as soon as there is somebody.
fn maker(plugin: &str) -> Option<Arc<dyn MakesLand>> {
    let mut lock = MAKERS.lock();
    loop {
        let all = lock.get_or_insert_default();
        if all.closed {
            return None;
        }
        if let Some(m) = all.by_plugin.get(plugin) {
            return (m.mistakes < MISTAKES).then(|| m.who.clone());
        }
        let (since, told) = all.absent.entry(plugin.into()).or_insert((Instant::now(), false));
        let until = *since + PATIENCE;
        if Instant::now() >= until {
            if !std::mem::replace(told, true) {
                log::warn!("The plugin {plugin} is not there, which makes the land of its worlds: their new chunks are empty, and made once it is back");
            }
            return None;
        }
        CHANGED.wait_until(&mut lock, until);
    }
}

/// Note how it went. True when it is asked no more.
fn went(plugin: &str, who: &Arc<dyn MakesLand>, end: &Result<(), Trouble>) -> bool {
    let mut all = MAKERS.lock();
    let Some(m) = all.as_mut().and_then(|a| a.by_plugin.get_mut(plugin)).filter(|m| Arc::ptr_eq(&m.who, who)) else { return false };
    let before = m.mistakes;
    m.mistakes = match end {
        Ok(()) if before < MISTAKES => 0,
        Err(Trouble::Mistake(_)) => before.saturating_add(1),
        Err(Trouble::Hopeless(_)) => MISTAKES.max(before),
        Ok(()) => before,
    };
    before < MISTAKES && m.mistakes >= MISTAKES
}

/// A `flint:plugin` generator as it is written down.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub plugin: String,
    /// Tells the plugin which of its lands is meant.
    pub land: String,
    pub biomes: Vec<BiomeId>,
    /// Trees, ores and the like, as the biomes have them.
    pub features: bool,
    /// The game's caves go through its ground.
    pub caves: bool,
    /// The game's structures stand on it: these sets of them, or all (none are named).
    pub structures: Option<Vec<String>>,
    /// Up to where water stands (where the noise settings do not mean the right height).
    pub sea_level: Option<i32>,
    /// The noise settings whose rules dress the ground.
    settings: Option<Value>,
}

impl Plan {
    pub fn to_json(plugin: &str, land: &str, biomes: &[String], features: bool) -> Value {
        json!({"type": "flint:plugin", "plugin": plugin, "land": land, "biomes": biomes, "features": features})
    }

    pub fn parse(g: &Value) -> Result<Plan, String> {
        let text = |key: &str| g.get(key).and_then(Value::as_str);
        let plugin = text("plugin").ok_or("a flint:plugin generator without a `plugin`")?;
        let land = text("land").unwrap_or_default();
        if land.len() > NAME_MAX {
            return Err(format!("the name of a land has at most {NAME_MAX} bytes"));
        }
        let named: Vec<&str> = match g.get("biomes") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) => list.iter().map(|b| b.as_str().ok_or("a biome is named by its id")).collect::<Result<_, _>>()?,
            Some(_) => return Err("`biomes` has to be a list".into()),
        };
        let mut biomes = Vec::new();
        for id in if named.is_empty() { vec!["minecraft:plains"] } else { named } {
            let b = registry().biome(id).ok_or_else(|| format!("unknown biome {id}"))?;
            if biomes.contains(&b) {
                return Err(format!("the biome {id} is there twice"));
            }
            biomes.push(b);
        }
        let yes = |key: &str| match g.get(key) {
            None => Ok(false),
            Some(v) => v.as_bool().ok_or_else(|| format!("`{key}` has to be true or false")),
        };
        let structures = match g.get("structures") {
            None | Some(Value::Bool(false)) => None,
            Some(Value::Bool(true)) => Some(Vec::new()),
            Some(Value::Array(list)) => {
                let sets = list.iter().map(|s| s.as_str().map(String::from).ok_or("a set of structures is named by its id")).collect::<Result<Vec<_>, _>>()?;
                (!sets.is_empty()).then_some(sets)
            }
            Some(_) => return Err("`structures` has to be true, false or a list".into()),
        };
        let sea_level = match g.get("sea_level") {
            None => None,
            Some(v) => Some(v.as_i64().and_then(|v| i32::try_from(v).ok()).ok_or("`sea_level` has to be a height")?),
        };
        Ok(Plan {
            plugin: plugin.into(),
            land: land.into(),
            biomes,
            features: yes("features")?,
            caves: yes("caves")?,
            structures,
            sea_level,
            settings: g.get("settings").cloned(),
        })
    }

    pub fn generator(&self, seed: i64, d: Dim) -> Result<Generator, String> {
        let usual = match d.type_id() {
            "the_nether" => "nether",
            "the_end" => "end",
            _ => "overworld",
        };
        let settings = self.settings.clone().unwrap_or_else(|| usual.into());
        let source = match self.biomes[..] {
            [one] => Source::Fixed(one),
            _ => Source::Named(self.biomes.clone()),
        };
        let mut loader = Loader::default();
        if self.caves {
            own_ground::stand_in(&mut loader);
        }
        let mut g = Generator::with_loader(&mut loader, &settings, source, seed, d.min_y(), d.height(), self.sea_level)?;
        g.added = super::feature::added::of(d);
        if let Some(sets) = self.structures.as_ref().filter(|s| !s.is_empty()) {
            g.only_structures(sets);
        }
        g.own = Some(Own::new(self.clone(), crate::data::start_files::full(d.key()), self.caves && own_ground::asked(&loader)));
        Ok(g)
    }
}

/// A chunk as the generator goes on with it.
pub struct Made {
    pub land: Land,
    pub biomes: Arc<NoiseBiomes>,
    /// Nobody made it (0: somebody did): what `loaded` said when it was asked for.
    pub missing: u32,
}

/// What is kept of an answer: the blocks until the chunk is made of them, the rest for longer.
struct Answer {
    biomes: Arc<NoiseBiomes>,
    shape: Arc<Shape>,
    /// The land, with its blocks apart: how many there are, and these made small.
    land: Option<(Land, usize, Layers<u16>)>,
}

impl Answer {
    fn land(&mut self) -> Option<Land> {
        let (mut land, n, blocks) = self.land.take()?;
        land.blocks = blocks.to_vec();
        land.blocks.truncate(n);
        Some(land)
    }

    fn keep(&mut self, mut land: Land) {
        let mut blocks = std::mem::take(&mut land.blocks);
        let n = blocks.len();
        blocks.resize(n.next_multiple_of(16 * 256), AIR);
        self.land = Some((land, n, Layers::from_slice(&blocks)));
    }
}

#[derive(Default)]
struct Kept {
    /// None: a thread is asking for it.
    chunks: HashMap<(i32, i32), Option<Answer>>,
    /// The oldest first.
    order: VecDeque<(i32, i32)>,
    /// Those that were kept with their blocks, the oldest first.
    with_blocks: VecDeque<(i32, i32)>,
}

/// The land of one world.
pub struct Own {
    pub plan: Plan,
    /// The noise of its settings has caves too, not only the biomes (`own_ground::asked`).
    pub noise_caves: bool,
    world: String,
    kept: Mutex<Kept>,
    done: Condvar,
    /// Nobody said what a chunk is like when somebody asked (0: that never was): what `loaded` said then.
    gap: AtomicU32,
}

/// A thread is asking for a chunk: whatever comes of it, others do not wait for it forever.
struct Asking<'a>(&'a Own, (i32, i32));

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        let mut kept = self.0.kept.lock();
        if let Some(None) = kept.chunks.get(&self.1) {
            kept.chunks.remove(&self.1);
        }
        self.0.done.notify_all();
    }
}

impl Own {
    fn new(plan: Plan, world: String, noise_caves: bool) -> Own {
        Own { plan, noise_caves, world, kept: Mutex::default(), done: Condvar::new(), gap: AtomicU32::new(0) }
    }

    /// The chunk as the plugin made it, to go on with. (Who asks for it again has it made again.)
    pub fn chunk(&self, seed: i64, min_y: i32, height: i32, cx: i32, cz: i32) -> Made {
        let kept = |a: &mut Answer| Some(Made { land: a.land()?, biomes: a.biomes.clone(), missing: 0 });
        let new = |a: &mut Answer, land: &mut Option<Land>| Made { land: land.take().unwrap_or_default(), biomes: a.biomes.clone(), missing: 0 };
        let nothing = |missing| Made { land: Land::default(), biomes: Arc::new(self.cells(&[], min_y, height)), missing };
        self.answer(seed, min_y, height, (cx, cz), kept, new).unwrap_or_else(nothing)
    }

    /// Its biomes alone: its neighbours want to know them.
    pub fn biomes(&self, seed: i64, min_y: i32, height: i32, cx: i32, cz: i32) -> Arc<NoiseBiomes> {
        let get = |a: &mut Answer| a.biomes.clone();
        self.answer(seed, min_y, height, (cx, cz), |a| Some(get(a)), |a, _| get(a)).unwrap_or_else(|_| Arc::new(self.cells(&[], min_y, height)))
    }

    /// How its ground lies: caves and structures want to know that, also of chunks far from their own.
    /// None: nobody makes it.
    pub fn shape(&self, g: &Generator, cx: i32, cz: i32) -> Option<Arc<Shape>> {
        let get = |a: &mut Answer| a.shape.clone();
        self.answer(g.seed, g.min_y, g.height, (cx, cz), |a| Some(get(a)), |a, _| get(a)).map_err(|at| self.gap.store(at, Ordering::Relaxed)).ok()
    }

    /// One column of it, from the lowest layer to the highest block: ground, liquids, and what is open.
    pub fn column(&self, g: &Generator, x: i32, z: i32) -> Vec<u16> {
        let i = ((z & 15) * 16 + (x & 15)) as usize;
        let kept = |a: &mut Answer| a.land.as_ref().map(|(_, _, b)| (i..b.len()).step_by(256).map(|i| b[i]).collect());
        let new = |_: &mut Answer, land: &mut Option<Land>| land.iter().flat_map(|l| l.blocks.iter().skip(i).step_by(256).copied()).collect();
        let column: Vec<u16> = self.answer(g.seed, g.min_y, g.height, (x >> 4, z >> 4), kept, new).unwrap_or_default();
        own_ground::column(&column)
    }

    /// Whether what was found out while nobody made its land (`shape`) can be found out now.
    pub fn is_back(&self) -> bool {
        let gap = self.gap.load(Ordering::Relaxed);
        gap != 0 && gap != loaded() && self.gap.compare_exchange(gap, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    }

    /// What `get` finds in the answer that is kept, or else `new` in a new one and its land. An error:
    /// nobody makes the chunk (see `Made::missing`).
    fn answer<R>(
        &self,
        seed: i64,
        min_y: i32,
        height: i32,
        at: (i32, i32),
        get: impl Fn(&mut Answer) -> Option<R>,
        new: impl Fn(&mut Answer, &mut Option<Land>) -> R,
    ) -> Result<R, u32> {
        let mut kept = self.kept.lock();
        loop {
            match kept.chunks.get_mut(&at) {
                Some(Some(a)) => match get(a) {
                    Some(r) => return Ok(r),
                    None => break,
                },
                Some(None) => self.done.wait(&mut kept),
                None => break,
            }
        }
        let first = kept.chunks.insert(at, None).is_none();
        drop(kept);
        // (If it comes to nothing, the next who wants it asks again.)
        let _asking = Asking(self, at);
        let wanted = Wanted { world: self.world.clone(), land: self.plan.land.clone(), seed, x: at.0, z: at.1, min_y, height, biomes: self.plan.biomes.len() };
        let now = loaded();
        let land = self.ask(&wanted).ok_or(now)?;
        let mut answer = Answer { biomes: Arc::new(self.cells(&land.biomes, min_y, height)), shape: Arc::new(Shape::of(&land.blocks, height)), land: None };
        let mut land = Some(land);
        let r = new(&mut answer, &mut land);
        let with_blocks = land.is_some();
        if let Some(land) = land {
            answer.keep(land);
        }
        let mut kept = self.kept.lock();
        kept.chunks.insert(at, Some(answer));
        if with_blocks {
            kept.with_blocks.push_back(at);
            if kept.with_blocks.len() > WITH_BLOCKS
                && let Some(old) = kept.with_blocks.pop_front()
                && let Some(Some(a)) = kept.chunks.get_mut(&old)
            {
                a.land = None;
            }
        }
        if first {
            kept.order.push_back(at);
            if kept.order.len() > KEPT
                && let Some(old) = kept.order.pop_front()
            {
                kept.chunks.remove(&old);
            }
        }
        Ok(r)
    }

    fn ask(&self, wanted: &Wanted) -> Option<Land> {
        let plugin = &self.plan.plugin;
        let Some(who) = maker(plugin) else {
            log::debug!("chunk {} {} of {} stays empty for now: {plugin} does not make its land", wanted.x, wanted.z, wanted.world);
            return None;
        };
        let said = who.make(wanted).and_then(|land| check(&land, wanted).map_err(Trouble::Mistake).map(|()| land));
        let end = said.as_ref().map(|_| ()).map_err(Trouble::clone);
        let over = went(plugin, &who, &end);
        if let Err(Trouble::Mistake(why) | Trouble::Hopeless(why)) = &end {
            log::error!("plugin {plugin}: chunk {} {} of {} is left empty for now: {why}", wanted.x, wanted.z, wanted.world);
        }
        if over {
            log::error!("plugin {plugin}: it is asked for no more land until it is loaded again");
        }
        said.ok()
    }

    /// The biomes of a chunk's 4x4x4 cells.
    fn cells(&self, said: &[u8], min_y: i32, height: i32) -> NoiseBiomes {
        let count = height as usize / 4 * 16;
        let all = &self.plan.biomes;
        let cells = match said.len() {
            0 => vec![all[0]; count],
            n => (0..count).map(|i| all[said[if n == 16 { i % 16 } else { i }] as usize]).collect(),
        };
        NoiseBiomes::from_cells(cells, min_y >> 2)
    }
}

/// Whether an answer is one.
fn check(land: &Land, w: &Wanted) -> Result<(), String> {
    let most = w.height as usize * 256;
    if land.blocks.len() > most {
        return Err(format!("it has {} blocks, and {most} fit into it", land.blocks.len()));
    }
    let cells = w.height as usize / 4 * 16;
    if ![0, 16, cells].contains(&land.biomes.len()) {
        return Err(format!("it names {} biomes: none, 16 or {cells} are possible", land.biomes.len()));
    }
    if let Some(b) = land.biomes.iter().find(|b| **b as usize >= w.biomes) {
        return Err(format!("there is no biome {b} in the land's list of {}", w.biomes));
    }
    if let Some((at, _)) = land.contents.iter().find(|(at, _)| *at as usize >= land.blocks.len()) {
        return Err(format!("something is in block {at}, which it does not have"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Says how often it was asked, by the height of the only layers it makes.
    #[derive(Default)]
    struct Counts(AtomicU32);

    impl MakesLand for Counts {
        fn make(&self, w: &Wanted) -> Result<Land, Trouble> {
            let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            std::thread::sleep(Duration::from_millis(20));
            match w.land.as_str() {
                "bad" => Err(Trouble::Mistake("no".into())),
                "never" => Err(Trouble::Hopeless("not me".into())),
                "wrong" => Ok(Land { biomes: vec![9; 16], ..Land::default() }),
                _ => Ok(Land { blocks: vec![1; n as usize], ..Land::default() }),
            }
        }
    }

    fn own(plugin: &str, land: &str) -> Own {
        let plan = Plan::parse(&Plan::to_json(plugin, land, &[], false)).unwrap();
        Own::new(plan, "a:b".into(), false)
    }

    /// Blocks are found in order, whether a few kinds are looked for or many.
    #[test]
    fn wanted_blocks_are_found() {
        let mut r = fastrand::Rng::with_seed(4);
        for (wanted, n) in [(0u16, 5000), (1, 5000), (3, 256 * 9), (16, 4000), (17, 4000), (40, 900), (2, 0)] {
            let wanted: Vec<u16> = (0..wanted).map(|k| 100 + k * 7).collect();
            let blocks: Vec<u16> = (0..n).map(|i| if i / 700 % 2 == 0 && r.u8(0..20) == 0 { 99 + r.u16(0..3) + 7 * r.u16(0..wanted.len() as u16 + 1) } else { 3 }).collect();
            let mut found = Vec::new();
            find(&blocks, &wanted, |b| wanted.contains(&b), |i, b| found.push((i, b)));
            let plain: Vec<(u32, u16)> = (0..).zip(blocks).filter(|(_, b)| wanted.contains(b)).collect();
            assert!(found == plain && (plain.len() > 5 || wanted.is_empty() || n == 0), "{} of {} kinds", plain.len(), wanted.len());
        }
    }

    #[test]
    fn a_chunk_is_asked_for_once() {
        let who = Arc::new(Counts::default());
        set_maker("own-once", who.clone());
        let own = own("own-once", "good");
        std::thread::scope(|s| (0..6).for_each(|_| drop(s.spawn(|| own.biomes(1, 0, 16, 3, 4)))));
        assert_eq!(own.chunk(1, 0, 16, 3, 4).land.blocks.len(), 1);
        own.biomes(1, 0, 16, 3, 4);
        assert_eq!(who.0.load(Ordering::SeqCst), 1);
        assert_eq!(own.chunk(1, 0, 16, 4, 4).land.blocks.len(), 2);
        // Its blocks went into the chunk that was made of it.
        assert_eq!(own.chunk(1, 0, 16, 3, 4).land.blocks.len(), 3);
        assert_eq!(own.kept.lock().order.len(), 2);
    }

    #[test]
    fn mistakes_end_when_the_plugin_is_loaded_again() {
        let who = Arc::new(Counts::default());
        set_maker("own-bad", who.clone());
        let bad = own("own-bad", "bad");
        for i in 0..20 {
            assert!(bad.chunk(1, 0, 16, i, 0).missing != 0);
        }
        assert_eq!(who.0.load(Ordering::SeqCst), MISTAKES);
        // One that went well before that makes up for all.
        let who = Arc::new(Counts::default());
        set_maker("own-bad", who.clone());
        let (good, wrong) = (own("own-bad", "good"), own("own-bad", "wrong"));
        for i in 0..20 {
            assert!(wrong.chunk(1, 0, 16, i, 0).missing != 0 && good.chunk(1, 0, 16, i, 0).missing == 0);
        }
        assert!(own("own-bad", "never").chunk(1, 0, 16, 0, 0).missing != 0 && good.chunk(1, 0, 16, 99, 0).missing != 0);
        assert_eq!(who.0.load(Ordering::SeqCst), 41);
        // An older one that goes takes nothing from the one there is now.
        let new: Arc<dyn MakesLand> = Arc::new(Counts::default());
        set_maker("own-bad", new.clone());
        drop_maker("own-bad", &(who as Arc<dyn MakesLand>));
        assert_eq!(good.chunk(1, 0, 16, 99, 0).missing, 0);
        // Nobody waits for one that is really gone.
        drop_maker("own-bad", &new);
        let began = Instant::now();
        assert!(good.chunk(1, 0, 16, 100, 0).missing != 0 && began.elapsed() < PATIENCE / 2);
    }

    #[test]
    fn chunks_wait_for_a_plugin_that_comes_back() {
        let own = own("own-late", "good");
        std::thread::scope(|s| {
            let waits = s.spawn(|| own.chunk(1, 0, 16, 0, 0).missing);
            std::thread::sleep(Duration::from_millis(50));
            set_maker("own-late", Arc::new(Counts::default()));
            assert_eq!(waits.join().unwrap(), 0);
        });
    }

    #[test]
    fn plans_say_what_is_wrong_with_them() {
        let parse = |j: Value| Plan::parse(&j).map(|p| p.biomes.len());
        assert_eq!(parse(json!({"plugin": "a"})), Ok(1));
        assert_eq!(parse(json!({"plugin": "a", "biomes": ["desert", "minecraft:plains"], "features": true})), Ok(2));
        assert!(parse(json!({})).is_err());
        assert!(parse(json!({"plugin": "a", "biomes": "desert"})).unwrap_err().contains("has to be a list"));
        assert!(parse(json!({"plugin": "a", "biomes": ["deserted"]})).unwrap_err().contains("unknown biome deserted"));
        assert!(parse(json!({"plugin": "a", "features": 1})).is_err());
    }
}
