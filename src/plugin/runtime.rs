//! Running plugins with wasmtime: loading, the server functions plugins call, and calling
//! their events.

use super::config::Config;
use super::jobs::{self, Jobs, Line, News, Pool, Seen};
use super::changes::{self, Change};
use super::powers::{self, Power, Powers, Rules};
use super::prints::Prints;
use super::times::{For, Load, Spent, Ticks, Times};
use super::fill::Said;
use super::deeds::Deed;
use super::alarms::Alarms;
use super::holding::Holding;
use super::impact;
use super::scripts::{self, Script};
use super::{counts, fill, game_pictures, ground, java, memories, moving, *};
use crate::game::stats::Stat;
use crate::game::plugin_packs::PluginPack;
use crate::plugin::older;
use crate::world::worldgen::own::{self, Land, MakesLand, Trouble, Wanted};
use parking_lot::Mutex;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, Weak};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};
use wasmtime::component::types::ComponentItem;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

mod closely;
mod early;
mod renew;

pub use closely::Sight;
pub use renew::{Again, Fresh, Renewal};

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "plugin-sdk/wit",
        world: "plugin",
    });
}

use bindings::Plugin as Bindings;
use bindings::flint::plugin::server;

/// The plugin API version this server runs (the WIT package version).
pub const API_VERSION: &str = "0.163.0";

/// How many ticks a player's view shakes at most (`shake-camera`).
const MOST_SHAKING: u32 = 72_000;

/// As many sounds as somebody can hear in place of one (`on-sounds`).
const MOST_INSTEAD: usize = 8;

/// As many fogs as a player can have laid over the biome's (`set-fogs`).
const MOST_FOGS: usize = 16;

/// Whether this can be the identifier of a fog: `space:name`.
fn is_fog(id: &str) -> bool {
    let word = |w: &str| !w.is_empty() && w.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-.".contains(&c));
    id.len() <= 256 && id.split_once(':').is_some_and(|(space, name)| word(space) && name.split('/').all(word))
}

/// The plugin API itself.
pub const API: &str = include_str!("../../plugin-sdk/wit/flint.wit");

/// How often the engine's epoch moves on: no call looks at the clock more often than that.
const EPOCH_MS: u64 = 50;

/// Ticks (50 ms) since the server started: plugin timers run on this clock, also while
/// nobody is online and the game does not tick.
fn now_tick() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    match COUNTED.load(Ordering::Relaxed) {
        REAL => (START.get_or_init(Instant::now).elapsed().as_millis() / 50) as u64,
        n => n,
    }
}

/// The ticks so far where the game counts them: in a test of a plugin (`crate::playtest`), which
/// goes as fast as it can.
static COUNTED: AtomicU64 = AtomicU64::new(REAL);
const REAL: u64 = u64::MAX;

/// From now on plugin timers go by [`next_tick`].
pub fn count_ticks() {
    COUNTED.store(0, Ordering::Relaxed);
}

pub fn next_tick() {
    COUNTED.fetch_add(1, Ordering::Relaxed);
}

/// A plugin's store data: its sandbox, and what it registered.
pub struct State {
    id: String,
    /// Its id again, for whoever is asked by a call of its.
    whose: &'static str,
    /// The script it runs, if it is one.
    script: Option<Arc<Script>>,
    /// Where it says what went wrong.
    errors: Option<Prints>,
    /// What the log was told of that lately.
    repeats: repeats::Repeats,
    /// The version of the plugin API it was built for (the 85 of 0.85), when that is an older one.
    older: Option<u32>,
    /// What the owner forbids it, and what it has done of what they could forbid.
    forbidden: Powers,
    done: Powers,
    /// What the log knows it wanted to do all the same.
    refused: Powers,
    /// The sounds the plugin named that there are not, each of which is told once.
    misnamed: BTreeSet<String>,
    host: HostPtr,
    /// Which changes of blocks it hears of (`hear-changes`; None: of all).
    changes: Option<Arc<changes::Rules>>,
    /// Which statistics (`hear-statistics`; None: all).
    counts: Option<counts::Rules>,
    /// Whose sounds it has a say in (`shape-sounds`).
    shapes: BTreeSet<i32>,
    /// With which items it hears of clicks and the like (`hear-with`).
    holding: Holding,
    /// The command being handled.
    used: Option<Used>,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    /// The objects of a plugin in Java, once it has made some.
    heap: Option<java::Heap>,
    commands: Vec<CommandSpec>,
    /// Permissions the plugin declared (with `register-permission` or a command's).
    permissions: Vec<PermissionSpec>,
    /// Its words that texts can hold (`register-word`), and what each is.
    words: BTreeMap<String, String>,
    commands_dirty: bool,
    /// Somebody looks at the plugin closely.
    look: Option<Box<closely::Look>>,
    timers: Vec<Timer>,
    /// What it does at times of the day.
    alarms: Alarms,
    next_task: u32,
    /// Events it wants to hear of again, and no more, said since the last call began.
    hears: [Evs; 2],
    /// The plugin's key-value store (`storage.json` in its data folder).
    storage: BTreeMap<String, String>,
    storage_bytes: usize,
    storage_file: Option<PathBuf>,
    /// The store changed since it was saved, and when it was last saved.
    storage_dirty: bool,
    storage_saved: Instant,
    /// What a script does with it, and with its database, as it is read.
    early: early::Early,
    /// Its settings. (None as it is first asked who it is.)
    config: Option<Arc<Config>>,
    /// What the plugin says in several languages (`translate`).
    texts: Arc<super::languages::Texts>,
    /// Messages for the other plugins, sent once this call returns.
    outbox: Vec<(String, String)>,
    /// Every loaded plugin.
    peers: Arc<Vec<PluginInfo>>,
    /// How every plugin in the folder is doing, and what the owner should know besides.
    folder: Arc<(Vec<PluginStanding>, Vec<String>)>,
    /// The plugin's database, opened when it is first used, and where it lives.
    db: Option<db::Database>,
    db_file: Option<PathBuf>,
    db_max_mb: u32,
    /// When the call that is running started, the processor time its thread had used by then (known
    /// from the first beat of the clock on), and how long a call may take.
    call_started: Instant,
    busy_then: Option<Duration>,
    timeout: Duration,
    /// Web requests: who may be reached, the client (made at the first request), and
    /// the answers coming back from the threads that carry them.
    net_policy: Arc<net::Policy>,
    net_agent: Option<ureq::Agent>,
    net_next: u32,
    net_in_flight: u32,
    net_done: (Sender<net::Done>, Receiver<net::Done>),
    /// Places looked for on threads of their own (`find-place`): the next number, how many are
    /// under way, and what was found.
    find_next: u32,
    finding: u32,
    found: (Sender<Found>, Receiver<Found>),
    sockets: sockets::Sockets,
    /// Its TCP lines, and the ports it listens on.
    lines: tcp::Lines,
    /// Work it has done on other cores (`start-job`), who does it, and what it takes to make the
    /// instance of the plugin that a job gets.
    jobs: Jobs,
    pool: Option<(Arc<Pool>, Arc<Maker>)>,
    /// The channels it opened for mods in players' games.
    mod_channels: BTreeMap<String, mods::Open>,
    /// In a job: how it talks to the plugin, and what it can read.
    job: Option<(Line, Seen)>,
    /// This instance only makes land (`make-chunk`).
    land: bool,
    /// The other plugins (none while this one only says who it is).
    shelf: Weak<Shelf>,
    /// How many plugins wait for the answer of this one, each for the next.
    depth: u32,
    /// The time it waited in this call for others' answers, for commands, for the disk under its
    /// database and for what the server builds, which is not its own: no more than `PATIENCE` allows.
    let_off: Duration,
    /// The time other plugins worked on their answers for it in this call.
    others: Duration,
    /// What it was told of that is wrong with its things.
    odd: super::odd::Told,
}

/// A plugin's store may hold this much (keys and values).
const STORAGE_MAX: usize = 8 << 20;
/// A changed store is written at most this often while the server runs (and when it stops).
const STORAGE_SAVE_SECS: u64 = 30;
/// Messages a plugin may have waiting, and how big one may be.
const OUTBOX_MAX: usize = 256;
const MESSAGE_MAX: usize = 64 << 10;
/// A question to another plugin, and its answer, may be this big.
const ASK_MAX: usize = 1 << 20;
/// How many plugins may wait for each other's answers in a row: each takes up to half a MiB
/// (`Config::max_wasm_stack`) of the game thread's stack.
const ASK_DEEP: u32 = 4;
/// So many words of its own a plugin may have, and so many bytes each may stand for.
const WORDS: usize = 256;
const WORD_SAYS: usize = 64 << 10;

/// Chunks further out than this are outside the world.
const MAX_CHUNK: i32 = 30_000_000 / 16;
/// Particles that go to players hundreds of blocks away, in one call.
const MOST_FROM_AFAR: u32 = 500;
/// The longest line `raycast` follows, in blocks.
const RAY_MAX: f64 = 128.0;

/// The last moment there is a date for: the end of the year 9999.
const LAST_MOMENT: u64 = 253_402_300_799;

struct Timer {
    id: u32,
    due: u64,
    period: u32,
}

impl State {
    fn new(id: &str, wasi: WasiCtx, max_memory: usize) -> State {
        State {
            db: None,
            db_file: None,
            db_max_mb: 256,
            call_started: Instant::now(),
            busy_then: None,
            timeout: Duration::from_secs(1),
            net_policy: Arc::default(),
            net_agent: None,
            net_next: 1,
            net_in_flight: 0,
            net_done: std::sync::mpsc::channel(),
            find_next: 1,
            finding: 0,
            found: std::sync::mpsc::channel(),
            sockets: Default::default(),
            lines: Default::default(),
            jobs: Jobs::default(),
            pool: None,
            job: None,
            mod_channels: BTreeMap::new(),
            land: false,
            shelf: Weak::new(),
            depth: 0,
            let_off: Duration::ZERO,
            others: Duration::ZERO,
            odd: Default::default(),
            id: id.to_string(),
            whose: own_names::whose(id),
            script: None,
            errors: None,
            repeats: Default::default(),
            older: None,
            forbidden: Powers::NONE,
            done: Powers::NONE,
            refused: Powers::NONE,
            misnamed: BTreeSet::new(),
            host: HostPtr::default(),
            changes: None,
            counts: None,
            shapes: BTreeSet::new(),
            holding: Holding::default(),
            used: None,
            wasi,
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(max_memory).instances(64).tables(64).memories(64).build(),
            heap: None,
            commands: Vec::new(),
            permissions: Vec::new(),
            words: BTreeMap::new(),
            commands_dirty: false,
            look: None,
            timers: Vec::new(),
            alarms: Alarms::default(),
            hears: [Evs::NONE; 2],
            next_task: 1,
            storage: BTreeMap::new(),
            storage_bytes: 0,
            storage_file: None,
            storage_dirty: false,
            storage_saved: Instant::now(),
            early: Default::default(),
            config: None,
            texts: Arc::default(),
            outbox: Vec::new(),
            peers: Arc::default(),
            folder: Arc::default(),
        }
    }

    /// Read the plugin's store from its data folder.
    fn load_storage(&mut self, file: PathBuf) {
        if let Ok(text) = crate::files::read_text(&file) {
            match serde_json::from_str::<BTreeMap<String, String>>(&text) {
                Ok(map) => {
                    self.storage_bytes = map.iter().map(|(k, v)| k.len() + v.len()).sum();
                    self.storage = map;
                }
                Err(e) => log::warn!("plugin {}: cannot read {}: {e}", self.id, file.display()),
            }
        }
        self.storage_file = Some(file);
    }

    /// The plugin's database, opened (or made) the first time.
    fn db(&mut self) -> Result<&mut db::Database, String> {
        let pretends = self.pretends();
        if self.db.is_none() {
            let file = if pretends { Some(PathBuf::from(":memory:")) } else { self.db_file.clone() }.ok_or("the database is not available here")?;
            let (max_mb, budget) = (self.db_max_mb, self.timeout);
            // (A new one is flushed to the disk several times.)
            let db = self.away_from_the_world(|| db::Database::open(&file, max_mb, budget))?;
            if self.job.is_some() || self.land {
                db.wait_longer();
            }
            self.db = Some(db);
        }
        let until = self.call_started + self.timeout.mul_f32(0.9);
        let db = self.db.as_mut().unwrap();
        db.set_call_end(until);
        Ok(db)
    }

    /// Statements in the database. The time they wait for the disk, or for whoever else has the
    /// database, is not the plugin's: only what they compute counts.
    fn in_db<R>(&mut self, work: impl FnOnce(&mut db::Database) -> Result<R, String>) -> Result<R, String> {
        let db = self.db()?;
        let (began, busy) = (Instant::now(), busy());
        let r = work(db);
        if let (Some(before), Some(after)) = (busy, self::busy()) {
            self.let_off(began.elapsed().saturating_sub(after.saturating_sub(before)));
        }
        r
    }

    /// Write the store if it changed (`force`: now; otherwise only every so often).
    fn save_storage(&mut self, force: bool) {
        if !self.storage_dirty || (!force && self.storage_saved.elapsed().as_secs() < STORAGE_SAVE_SECS) {
            return;
        }
        self.storage_dirty = false;
        self.storage_saved = Instant::now();
        let Some(file) = &self.storage_file else { return };
        let r = serde_json::to_string(&self.storage)
            .map_err(|e| e.to_string())
            .and_then(|t| crate::files::write(file, t.into_bytes()).map_err(|e| e.to_string()));
        if let Err(e) = r {
            log::warn!("plugin {}: cannot save {}: {e}", self.id, file.display());
        }
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

/// What a plugin runs.
#[derive(Clone)]
struct Code {
    pre: bindings::PluginPre<State>,
    /// The script it is, if it is one: `pre` is the same for all of them.
    script: Option<Arc<Script>>,
}

/// A plugin's code and what an instance of it is given.
struct Maker {
    engine: Engine,
    code: Code,
    info: PluginInfo,
    /// The folder with the plugins and their folders.
    folder: PathBuf,
    config: Arc<Config>,
    max_memory: usize,
    database_max_mb: u32,
    /// How long a job may take.
    job_time: Duration,
    /// What it did on other cores.
    away: Mutex<Times>,
}

struct Loaded {
    info: PluginInfo,
    /// The file it came from, and how old that was.
    file: String,
    modified: Option<SystemTime>,
    /// The version of the plugin API it was built for, when that is an older one.
    older: Option<String>,
    /// What it may ask for beyond the game itself. None: its file does not tell.
    wants: Option<Powers>,
    /// How heavy its author says it is, from 1 to 10.
    impact: Option<u8>,
    /// Why it does not run: it is held back, did not start, or stopped.
    why: Option<String>,
    /// The owner switched it off.
    off: bool,
    store: Store<State>,
    /// The memory that `store` has given it.
    memories: memories::Memories,
    bindings: Bindings,
    /// Events this plugin handles; cleared as it answers `unhandled`.
    wanted: Evs,
    enabled: bool,
    /// It trapped and is not called again.
    failed: bool,
    /// The game knows that (`take_fallen`).
    failure_told: bool,
    /// Makes the land of its worlds. (It goes on with that when the plugin itself has stopped:
    /// each instance has nothing to do with the others.)
    land: Option<Landmaker>,
    /// What it spent the game's time on.
    times: Times,
    /// How long it took to start (its `enable`), when it was last started.
    start_took: Option<Duration>,
}

/// Makes land with a plugin: with as many instances of it as threads ask at once.
struct Copies {
    maker: Arc<Maker>,
    /// Those that have nothing to do, and since when; the last one went last.
    idle: Mutex<Vec<(Instant, Store<State>, Bindings)>>,
}

/// What a plugin that runs makes land with, until it is gone.
struct Landmaker(Arc<Copies>);

impl Landmaker {
    fn new(p: &Loaded) -> Option<Landmaker> {
        let (_, maker) = p.store.data().pool.clone()?;
        let copies = Arc::new(Copies { maker, idle: Mutex::default() });
        own::set_maker(&p.info.id, copies.clone());
        Some(Landmaker(copies))
    }
}

impl Drop for Landmaker {
    fn drop(&mut self) {
        let who: Arc<dyn MakesLand> = self.0.clone();
        own::drop_maker(&self.0.maker.info.id, &who);
    }
}

impl MakesLand for Copies {
    fn make(&self, w: &Wanted) -> Result<Land, Trouble> {
        let began = Instant::now();
        let idle = self.idle.lock().pop();
        let (mut store, bindings) = match idle {
            Some((_, store, bindings)) => (store, bindings),
            None => {
                let state = self.maker.state().map_err(Trouble::Mistake)?;
                self.maker.make(State { land: true, timeout: ground::TIME, ..state }).map_err(Trouble::Mistake)?
            }
        };
        let chunk = WantedChunk { world: w.world.clone(), land: w.land.clone(), seed: w.seed, x: w.x, z: w.z, min_y: w.min_y, height: w.height as u32 };
        let said = alone(&mut store, |s| bindings.flint_plugin_events().call_make_chunk(s, &chunk));
        self.maker.away.lock().add(For::Other("make_chunk"), began.elapsed());
        // (One that went wrong is not asked again: who knows what is left in its memory.)
        let said = said.map_err(|e| {
            let (why, short) = why_it_stopped(store.data(), &e);
            log::debug!("plugin {}: making chunk {} {} of {}: {why}", self.maker.info.id, w.x, w.z, w.world);
            Trouble::Mistake(short)
        })?;
        self.idle.lock().push((Instant::now(), store, bindings));
        log::debug!("plugin {}: chunk {} {} of {} took {:.1} ms", self.maker.info.id, w.x, w.z, w.world, began.elapsed().as_secs_f64() * 1000.0);
        match said {
            ChunkOutcome::Unhandled => Err(Trouble::Hopeless("the plugin makes no land".into())),
            ChunkOutcome::Failed(why) => Err(Trouble::Mistake(why)),
            ChunkOutcome::Made(made) => ground::land(made).map_err(Trouble::Mistake),
        }
    }
}

impl Copies {
    fn resting(&self) -> bool {
        self.idle.try_lock().is_some_and(|i| !i.is_empty())
    }

    /// Let those go that have had nothing to do for a while.
    fn tidy(&self) {
        let gone: Vec<_> = self.idle.try_lock().map_or_else(Vec::new, |mut i| i.extract_if(.., |(since, ..)| since.elapsed() > ground::IDLE).collect());
        drop(gone);
    }
}

/// Have an instance of a plugin that has nothing to do with the game do something.
fn alone<R>(store: &mut Store<State>, work: impl FnOnce(&mut Store<State>) -> R) -> R {
    let mut nobody = NoServer;
    let st = store.data_mut();
    st.host.set(&mut nobody);
    st.call_starts(Instant::now());
    store.set_epoch_deadline(1);
    let end = work(store);
    let st = store.data_mut();
    st.host.clear();
    if let Some(db) = &mut st.db {
        db.end_call();
    }
    end
}

/// The plugins, in the order they are asked about events; those held back come last. A plugin
/// that is called is taken out for that long, so that it can ask one of the others (`ask`),
/// and none is ever called while it runs already.
struct Shelf {
    all: Vec<RefCell<Loaded>>,
    /// Who they are, which can be read while they run, too.
    who: Vec<PluginInfo>,
}

// SAFETY: the shelf is a `Runtime`'s, and its plugins' stores only look at it (`State::shelf`)
// while that calls into them. A `Runtime` is no `Sync`, so all of this is on one thread at a time.
unsafe impl Sync for Shelf {}

impl Shelf {
    fn iter(&self) -> impl DoubleEndedIterator<Item = Ref<'_, Loaded>> + ExactSizeIterator {
        self.all.iter().map(RefCell::borrow)
    }
    fn iter_mut(&self) -> impl DoubleEndedIterator<Item = RefMut<'_, Loaded>> + ExactSizeIterator {
        self.all.iter().map(RefCell::borrow_mut)
    }
    fn at(&self, i: usize) -> Ref<'_, Loaded> {
        self.all[i].borrow()
    }
    fn at_mut(&self, i: usize) -> RefMut<'_, Loaded> {
        self.all[i].borrow_mut()
    }

    /// Ask the running plugins that go by the name `who`, one after the other, until one has an
    /// answer. `from` is the plugin that asks: it is in the middle of a call.
    fn ask(&self, from: &mut State, who: &str, question: &str, details: &str) -> Result<Option<String>, String> {
        let (id, depth, host) = (from.id.clone(), from.depth + 1, from.host.get());
        for (p, info) in self.all.iter().zip(&self.who) {
            // (A plugin does not answer itself.)
            if info.id == id || !stands_for(info, who) {
                continue;
            }
            let Ok(mut p) = p.try_borrow_mut() else { return Err(format!("{} waits for an answer itself", info.id)) };
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(Ev::Ask) {
                continue;
            }
            p.store.data_mut().depth = depth;
            let began = Instant::now();
            let answer = call(p, host, For::Other("on_ask"), None, |b, s| b.flint_plugin_events().call_on_ask(s, &id, question, details));
            from.others += began.elapsed();
            p.store.data_mut().depth = 0;
            match answer {
                Some(Reply::Unhandled) => p.wanted.set(Ev::Ask, false),
                Some(Reply::Pass) => {}
                Some(Reply::Answer(a)) if a.len() > ASK_MAX => return Err(format!("the answer of {} is bigger than {} MiB", p.info.id, ASK_MAX >> 20)),
                Some(Reply::Answer(a)) => return Ok(Some(a)),
                Some(Reply::Refuse(why)) => return Err(why),
                None => return Err(format!("{} stopped over it", p.info.id)),
            }
        }
        Ok(None)
    }

    /// What the running plugins have to say for a word in a text: the one whose it is, or one that
    /// `offers` what the word begins with. `about`: the player the text is about. `depth`: so many
    /// plugins wait for this. One that is in the middle of a call cannot be asked.
    fn word(&self, host: &mut (dyn Host + 'static), depth: u32, name: &str, detail: &str, about: Option<&Player>) -> Said {
        for (p, info) in self.all.iter().zip(&self.who) {
            let Ok(mut p) = p.try_borrow_mut() else { continue };
            let p = &mut *p;
            if !p.enabled || p.failed {
                continue;
            }
            let offered = || info.offers.iter().find_map(|o| Some(format!("{}{}", info.id, name.strip_prefix(o.as_str()).filter(|r| r.starts_with('.'))?)));
            let words = &p.store.data().words;
            let Some(own) = Some(name.to_string()).filter(|n| words.contains_key(n)).or_else(|| offered().filter(|n| words.contains_key(n))) else { continue };
            p.store.data_mut().depth = depth;
            let said = call(p, &mut *host, For::Other("on_word"), None, |b, s| b.flint_plugin_events().call_on_word(s, &own, detail, about));
            p.store.data_mut().depth = 0;
            return match said {
                Some(Some(mut s)) => {
                    s.truncate(s.floor_char_boundary(WORD_SAYS));
                    Said::Is(s)
                }
                Some(None) => Said::Nothing,
                None => Said::Unknown,
            };
        }
        Said::Unknown
    }

    /// Fill in the words of a text (`fill`): the game's own, then the plugins'.
    fn fill_in(&self, host: &mut (dyn Host + 'static), depth: u32, text: &str, about: Option<i32>) -> String {
        let player = about.filter(|_| text.contains('{')).and_then(|id| host.player(id));
        let about = player.as_ref().map(|p| p.id);
        fill::fill(text, |name, detail| match host.word(name, detail, about) {
            Said::Unknown if depth < ASK_DEEP => self.word(host, depth, name, detail, player.as_ref()),
            said => said,
        })
    }

    /// The words of the plugins that run. (`mine`: those of the one that asks, which is in the
    /// middle of a call.)
    fn known_words(&self, mine: Option<&BTreeMap<String, String>>) -> Vec<WordSpec> {
        let spec = |(name, description): (&String, &String)| WordSpec { name: name.clone(), description: description.clone() };
        let mut out: Vec<WordSpec> = mine.into_iter().flatten().map(spec).collect();
        for p in self.all.iter().filter_map(|p| p.try_borrow().ok()) {
            if p.enabled && !p.failed {
                out.extend(p.store.data().words.iter().map(spec));
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

/// The loaded plugins.
pub struct Runtime {
    plugins: Arc<Shelf>,
    /// The threads that do the plugins' jobs.
    pool: Arc<Pool>,
    /// (Its plugins must not be used by two threads at once, see `Shelf`.)
    one_thread: PhantomData<Cell<()>>,
    /// The ones that can run, in the order they start.
    start: Vec<usize>,
    /// Files in the folder that are not used, and why.
    unused: Vec<(String, String)>,
    /// What the owner may want to know, though it stops nothing.
    notes: Vec<String>,
    /// The same about what they add to the game, which stays as it is over a reload.
    content_notes: Vec<String>,
    /// What is wrong with the data packs that some of them are.
    pack_troubles: Vec<String>,
    /// Commands two plugins want, from the last look at them.
    command_clashes: Vec<String>,
    /// What plugins kept from happening, the last one first.
    stopped: Vec<Stopped>,
    /// The ticks that the plugins' times are from.
    ticks: Ticks,
    /// How many ticks it has been there for.
    ticked: u64,
    /// The plugin that has just asked for what the others are being asked about: it is not
    /// asked itself.
    asking: Option<String>,
    /// The item in the event that is told just now, for `hear-with`: outside of those that have one nobody asks.
    item: Option<String>,
    /// The block (its state) that event is about, for `hear-on`.
    block: Option<u16>,
    commands_dirty: bool,
}

/// Something plugins were asked about and one of them did not allow.
#[derive(Clone, Debug)]
pub struct Stopped {
    pub ev: Ev,
    /// The id of the plugin that said no.
    pub plugin: String,
    pub times: u32,
    pub last: Instant,
}

/// How many kinds of things `/plugins stopped` looks back on.
const STOPPED_MAX: usize = 32;

/// How a plugin is doing, for `/plugins`.
#[derive(Clone, Debug)]
pub struct Standing {
    pub info: PluginInfo,
    pub file: String,
    pub modified: Option<SystemTime>,
    /// The version of the plugin API it was built for, when that is an older one.
    pub older: Option<String>,
    pub runs: bool,
    pub off: bool,
    pub why: Option<String>,
    /// The names of its commands.
    pub commands: Vec<String>,
    /// What it may ask for beyond the game itself (None: its file does not tell), what of that
    /// it has done, and what the owner forbids it.
    pub wants: Option<Powers>,
    pub done: Powers,
    pub forbidden: Powers,
    /// How heavy its author says it is, from 1 to 10.
    pub impact: Option<u8>,
}

fn engine() -> wasmtime::Result<Engine> {
    let mut cfg = wasmtime::Config::new();
    cfg.epoch_interruption(true);
    // (What plugins in Java are made of.)
    cfg.wasm_function_references(true).wasm_gc(true).wasm_exceptions(true);
    memories::from_here(&mut cfg);
    let engine = Engine::new(&cfg)?;
    // Moves the epoch on while the engine lives, so that calls look at the clock (see `keep_time`).
    let weak = engine.weak();
    let _ = std::thread::Builder::new().name("flint-plugin-clock".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(EPOCH_MS));
            match weak.upgrade() {
                Some(e) => e.increment_epoch(),
                None => break,
            }
        }
    });
    Ok(engine)
}

/// What plugins can import: WASI (files in their folder only, no network) and the server.
fn linker(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    let mut linker = Linker::<State>::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Bindings::add_to_linker::<State, HasSelf<State>>(&mut linker, |s| s)?;
    java::add_to_linker(&mut linker, |s| &mut s.heap)?;
    scripts::add_to_linker(&mut linker, |s| s.script.as_ref(), State::reads_script)?;
    no_sleep(&mut linker)?;
    no_links(&mut linker)?;
    Ok(linker)
}

/// What time it is for plugins: what the server's own clock says, also where a test counts it.
struct OnTheWall;

impl wasmtime_wasi::HostWallClock for OnTheWall {
    fn resolution(&self) -> Duration {
        Duration::from_nanos(1)
    }

    fn now(&self) -> Duration {
        crate::wall::now()
    }
}

/// Plugins run on the game thread, so they must never wait: `wasi:clocks` timers are
/// replaced by ones that are already due. A plugin that sleeps (`std::thread::sleep`)
/// carries on at once instead of stalling the game; waiting is what `schedule` is for.
fn no_sleep(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    use wasmtime_wasi::clocks::{WasiClocksCtxView, WasiClocksView};
    use wasmtime_wasi::p2::bindings::clocks::monotonic_clock::{self, Duration, Instant};
    struct NoSleep;
    struct View<'a>(WasiClocksCtxView<'a>);
    impl wasmtime::component::HasData for NoSleep {
        type Data<'a> = View<'a>;
    }
    impl monotonic_clock::Host for View<'_> {
        fn now(&mut self) -> wasmtime::Result<Instant> {
            monotonic_clock::Host::now(&mut self.0)
        }
        fn resolution(&mut self) -> wasmtime::Result<Duration> {
            monotonic_clock::Host::resolution(&mut self.0)
        }
        fn subscribe_instant(&mut self, when: Instant) -> wasmtime::Result<wasmtime::component::Resource<wasmtime_wasi::p2::DynPollable>> {
            let now = monotonic_clock::Host::now(&mut self.0)?;
            slept(when.saturating_sub(now));
            monotonic_clock::Host::subscribe_duration(&mut self.0, 0)
        }
        fn subscribe_duration(&mut self, wait: Duration) -> wasmtime::Result<wasmtime::component::Resource<wasmtime_wasi::p2::DynPollable>> {
            slept(wait);
            monotonic_clock::Host::subscribe_duration(&mut self.0, 0)
        }
    }
    // (A pause between two messages that is none is hard to understand.)
    fn slept(nanoseconds: u64) {
        if nanoseconds >= 1_000_000 {
            super::odd::say("a plugin cannot sleep, or the whole game would wait with it: it goes on at once. What is to come later is for `schedule`, or for `await sleep(...)` where its language has that".into());
        }
    }
    linker.allow_shadowing(true);
    monotonic_clock::add_to_linker::<State, NoSleep>(linker, |s| View(s.clocks()))?;
    linker.allow_shadowing(false);
    Ok(())
}

/// Plugins make no links in their folders. They could not follow one that leads out of there
/// themselves, but the server would, which keeps files there for them (`storage.json`).
fn no_links(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    use wasmtime_wasi::p2::bindings::sync::filesystem::types::{Descriptor, ErrorCode};
    type Asked = (wasmtime::component::Resource<Descriptor>, String, String);
    let refuse = |linker: &mut Linker<State>| {
        let mut files = linker.instance("wasi:filesystem/types@0.2.12")?;
        files.func_wrap("[method]descriptor.symlink-at", |_, _: Asked| Ok((Err::<(), _>(ErrorCode::NotPermitted),)))
    };
    // (There has to be such a call already. If a newer wasmtime has it under another name, this one
    // would take the place of none, and nobody would notice.)
    if refuse(linker).is_ok() {
        wasmtime::bail!("wasmtime's own call that makes links has another name now: see no_links");
    }
    linker.allow_shadowing(true);
    refuse(linker)?;
    linker.allow_shadowing(false);
    Ok(())
}

/// The `flint:plugin` interfaces a component uses, and their versions.
fn api_versions(c: &Component, engine: &Engine) -> Vec<String> {
    let ty = c.component_type();
    let mut v: Vec<String> = ty
        .imports(engine)
        .map(|(n, _)| n.to_string())
        .chain(ty.exports(engine).map(|(n, _)| n.to_string()))
        .filter_map(|n| n.strip_prefix("flint:plugin/").and_then(|r| r.split_once('@')).map(|(_, v)| v.to_string()))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// What a component may ask for beyond the game itself, by the calls it names. None: that does
/// not tell.
fn wanted_powers(c: &Component, engine: &Engine) -> Option<Powers> {
    Powers::of_calls(&calls_of(c, engine))
}

/// The calls to the server that a component names.
fn calls_of(c: &Component, engine: &Engine) -> Vec<String> {
    let mut calls = Vec::new();
    for (name, item) in c.component_type().imports(engine) {
        if let ComponentItem::ComponentInstance(i) = item.ty
            && name.starts_with("flint:plugin/server@")
        {
            calls.extend(i.exports(engine).map(|(call, _)| call.to_string()));
        }
    }
    calls
}

/// Whether a file in the plugins folder is a plugin, by its name.
pub(super) fn is_plugin(file: &std::path::Path) -> bool {
    file.extension().is_some_and(|x| x.eq_ignore_ascii_case("wasm")) || scripts::is_one(file)
}

/// The plugin files in the folder, in the order of their names.
fn plugin_files(s: &Settings) -> Vec<PathBuf> {
    if let Err(e) = std::fs::create_dir_all(&s.folder) {
        log::warn!("cannot make the plugins folder {}: {e}", s.folder.display());
        return Vec::new();
    }
    let Ok(dir) = std::fs::read_dir(&s.folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        dir.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| is_plugin(p) && (p.is_file() || super::packs::is_one(p))).collect();
    files.sort();
    files
}

/// How often the log says how far the plugins are while their code is made.
const TELL_AGAIN: Duration = Duration::from_secs(5);

/// What the log says before the code of the plugin at `n` is made: a server with many plugins does
/// that for the better part of a minute at its first start, and would seem to hang. None when it
/// will not take long.
fn being_made(files: &[PathBuf], n: usize) -> Option<String> {
    // (All scripts are run by the same code.)
    let (scripts, others): (Vec<_>, Vec<_>) = files[n..].iter().partition(|f| scripts::is_one(f));
    let left: u64 = others.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum::<u64>() + if scripts.is_empty() { 0 } else { scripts::weight() };
    let all = files.len();
    (left >= 2 << 20).then(|| match n {
        0 => format!("Making {all} plugin(s) ready for this machine. That takes a while, but only once for each version of a plugin and of Flint"),
        _ => format!("Making plugins ready for this machine, once for each version: {n} of {all} are ready"),
    })
}

/// Remove the kept code of plugins that are not in the folder any more.
pub(super) fn tidy_code(s: &Settings) {
    if !s.code_shared {
        compiled::tidy(&s.code_folder, &plugin_files(s));
    }
}

/// The file that lists the plugins the owner switched off, in the plugins folder.
const OFF_FILE: &str = "off.txt";

/// The ids of the plugins the owner switched off.
pub(super) fn switched_off(s: &Settings) -> BTreeSet<String> {
    let text = std::fs::read_to_string(s.folder.join(OFF_FILE)).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
}

/// Switch a plugin on or off for the next time the plugins are loaded.
pub(super) fn switch(s: &Settings, id: &str, on: bool) -> std::io::Result<()> {
    let mut off = switched_off(s);
    if on {
        off.remove(id);
    } else {
        off.insert(id.to_string());
    }
    let mut text = String::from("# Plugins that are switched off, one id to a line (/plugins off <id>, /plugins on <id>).\n");
    for id in off {
        text.push_str(&id);
        text.push('\n');
    }
    crate::files::replace(&s.folder.join(OFF_FILE), text.as_bytes())
}

/// The plugins of the folder as code that is ready to run, and how they go together. Making
/// it can take a while, and needs nothing of the game.
pub struct Ready {
    engine: Engine,
    /// Who each plugin is, and its code.
    found: Vec<fit::Found>,
    code: Vec<Code>,
    /// The files that are no use, and why.
    broken: Vec<(String, String)>,
    plan: fit::Plan,
    /// Those that run and say that they keep a database.
    keepers: Vec<String>,
    /// How long it took.
    took: Duration,
}

impl Ready {
    /// Make every plugin in the folder ready. None when there are none.
    pub fn make(s: &Settings) -> Option<Ready> {
        Ready::make_for(s, None)
    }

    /// The same for an engine that is there already, so that some of them can go into a runtime
    /// that others are in.
    fn make_for(s: &Settings, there: Option<Engine>) -> Option<Ready> {
        let files = plugin_files(s);
        if files.is_empty() {
            return None;
        }
        let started = Instant::now();
        let engine = match there.map_or_else(engine, Ok) {
            Ok(e) => e,
            Err(e) => {
                log::error!("plugins are off: cannot start the WebAssembly engine: {e}");
                return None;
            }
        };
        let linker = match linker(&engine) {
            Ok(l) => l,
            Err(e) => {
                log::error!("plugins are off: {e}");
                return None;
            }
        };
        let (mut found, mut code, mut broken) = (Vec::new(), Vec::new(), Vec::new());
        let mut keeps = Vec::new();
        let mut told: Option<Instant> = None;
        // What runs scripts, once one is there.
        let mut runs_scripts = None;
        // One after the other: worker threads would keep the memory they freed.
        for (n, f) in files.iter().enumerate() {
            let file = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let making = || {
                if told.is_none_or(|t| t.elapsed() >= TELL_AGAIN) && let Some(line) = being_made(&files, n) {
                    log::info!("{line}");
                    told = Some(Instant::now());
                }
            };
            let script = scripts::is_one(f).then(|| Script::new(f, &s.folder, &s.code_folder)).transpose();
            let code_of = script.as_ref().map_err(String::clone).and_then(|script| match script {
                Some(_) => runs_scripts.get_or_insert_with(|| scripts::component(&engine, &s.code_folder, making)).clone(),
                None => compiled::component(&engine, f, &s.code_folder, making),
            });
            let script = script.ok().flatten();
            let calls = code_of.as_ref().map(|c| calls_of(c, &engine)).unwrap_or_default();
            match code_of.and_then(|c| identify(&engine, &linker, &c, s, script)) {
                Ok((pre, info, older)) => {
                    // (What runs scripts can call everything.)
                    let (wants, keeps_data) = match pre.script.as_ref().map(|s| s.asks()) {
                        Some(asks) => (asks.wants, asks.db),
                        None => {
                            let wants = Powers::of_calls(&calls);
                            (wants, wants.is_some() && calls.iter().any(|c| c.starts_with("db-")))
                        }
                    };
                    keeps.push(keeps_data);
                    let modified = match &pre.script {
                        Some(script) => script.modified(),
                        None => f.metadata().and_then(|m| m.modified()).ok(),
                    };
                    let impact = pre.script.is_none().then(|| impact::of_file(f)).flatten();
                    found.push(fit::Found { file, modified, older, info, wants, impact });
                    code.push(pre);
                }
                Err(why) => broken.push((file, why)),
            }
        }
        let plan = fit::plan(&found, &broken, &switched_off(s));
        let keepers = plan.start.iter().filter(|&&i| keeps[i]).map(|&i| found[i].info.id.clone()).collect();
        Some(Ready { engine, found, code, broken, plan, keepers, took: started.elapsed() })
    }

    /// Make the databases of those that have none yet: the game goes on meanwhile.
    fn make_databases(&self, s: &Settings) {
        self.keepers.iter().for_each(|id| db::Database::prepare(&db::file(&s.folder, id), s.database_max_mb.max(1)));
    }

    /// Who the plugin in this file is, once it is known that it runs here. Its code is kept for
    /// when it is put to use. And what it may ask for beyond the game itself, if its file tells.
    pub fn look_at(s: &Settings, file: &std::path::Path) -> Result<(PluginInfo, Option<Powers>), String> {
        let engine = engine().map_err(|e| format!("cannot start the WebAssembly engine: {e}"))?;
        let linker = linker(&engine).map_err(|e| e.to_string())?;
        let script = scripts::is_one(file).then(|| Script::new(file, &s.folder, &s.code_folder)).transpose()?;
        let code = match script {
            Some(_) => scripts::component(&engine, &s.code_folder, || ())?,
            None => compiled::component(&engine, file, &s.code_folder, || ())?,
        };
        identify(&engine, &linker, &code, s, script).map(|(made, info, _)| {
            let wants = made.script.as_ref().map(|s| s.asks().wants);
            (info, wants.unwrap_or_else(|| wanted_powers(&code, &engine)))
        })
    }

    /// The plugins' ids, also of those that will not run.
    pub fn ids(&self) -> Vec<String> {
        self.found.iter().map(|f| f.info.id.clone()).collect()
    }

    /// The data packs among those that are to run, and whether there are other plugins, which may bring such files too.
    pub fn data_packs(&self) -> (Vec<PluginPack>, bool) {
        let mut packs = Vec::new();
        for &i in &self.plan.start {
            let rest = self.code[i].script.as_ref().filter(|s| s.is_pack()).and_then(|s| s.data_pack());
            let info = &self.found[i].info;
            packs.extend(rest.map(|rest| PluginPack { filter: rest.filter, ..PluginPack::new(&info.id, &info.name, rest.world) }));
        }
        (packs, self.plan.start.iter().any(|&i| self.code[i].script.as_ref().is_none_or(|s| !s.is_pack())))
    }

    /// What becomes of each plugin file, a line for each, and whether every one that is to run does.
    pub fn report(&self) -> (Vec<String>, bool) {
        let mut out = Vec::new();
        let mut good = self.broken.is_empty();
        for (i, f) in self.found.iter().enumerate() {
            let what = match self.plan.held.get(&i) {
                None => "runs".to_string(),
                Some(fit::Held::Off) => "is switched off".into(),
                Some(fit::Held::Copy(why)) => format!("is not used: {why}"),
                Some(fit::Held::Unfit(why)) => {
                    good = false;
                    format!("cannot run: {why}")
                }
            };
            out.push(format!("{}: {} {} (plugin API {}) {what}", f.file, f.info.id, f.info.version, f.older.as_deref().unwrap_or(API_VERSION)));
            out.extend(powers::news(None, f.wants).map(|n| format!("  {n}")));
            out.extend(self.odd(i).into_iter().map(|n| format!("  {n}")));
        }
        out.extend(self.broken.iter().map(|(file, why)| format!("{file}: cannot be loaded: {why}")));
        (out, good)
    }

    /// What a script calls that there is not.
    fn odd(&self, i: usize) -> Vec<String> {
        self.code[i].script.as_ref().map(|s| s.odd()).unwrap_or_default()
    }

    /// What loading these plugins would change (`/plugins check`) in the ones there are. One
    /// line for each thing that is new, the good news first.
    pub fn compare(&self, rt: Option<&Runtime>) -> Vec<String> {
        let mut out = Vec::new();
        let now = rt.map(Runtime::standings).unwrap_or_default();
        let unused = |file: &str, why: &str| rt.is_some_and(|r| r.unused.iter().any(|(f, w)| f == file && w == why));
        let runs = |id: &str| now.iter().find(|n| n.runs && n.info.id == id);
        let starts: BTreeSet<&str> = self.plan.start.iter().map(|&i| self.found[i].info.id.as_str()).collect();
        for &i in &self.plan.start {
            let (new, wants) = (&self.found[i].info, self.found[i].wants);
            match runs(&new.id) {
                Some(n) if n.info.version == new.version && n.modified == self.found[i].modified => continue,
                Some(n) if n.info.version == new.version => out.push(format!("§a{} {} starts anew: its file has changed", new.id, new.version)),
                Some(n) => out.push(format!("§a{} goes from {} to {}", new.id, n.info.version, new.version)),
                None => out.push(format!("§a{} {} starts", new.id, new.version)),
            }
            out.extend(powers::news(runs(&new.id).map(|n| n.wants), wants).map(|n| format!("§e  {n}")));
            out.extend(self.odd(i).into_iter().map(|n| format!("§e  {n}")));
        }
        let held = |id: &str| self.plan.held.iter().find(|(i, h)| self.found[**i].info.id == id && !matches!(h, fit::Held::Copy(_)));
        for n in now.iter().filter(|n| n.runs && !starts.contains(n.info.id.as_str()) && held(&n.info.id).is_none()) {
            out.push(format!("§e{} {} is gone: its file is not there any more or cannot be loaded", n.info.id, n.info.version));
        }
        for (&i, why) in &self.plan.held {
            let id = &self.found[i].info.id;
            match why {
                fit::Held::Off if runs(id).is_some() => out.push(format!("§e{id} is switched off")),
                fit::Held::Off => {}
                fit::Held::Copy(why) if unused(&self.found[i].file, why) => {}
                fit::Held::Copy(why) => out.push(format!("§7{} is not used: {why}", self.found[i].file)),
                fit::Held::Unfit(why) if now.iter().any(|n| &n.info.id == id && n.why.as_ref() == Some(why)) => {}
                fit::Held::Unfit(why) => out.push(format!("§c{id} cannot run: {why}")),
            }
        }
        out.extend(self.broken.iter().filter(|(f, why)| !unused(f, why)).map(|(f, why)| format!("§c{f} cannot be loaded: {why}")));
        out.extend(self.plan.notes.iter().filter(|n| rt.is_none_or(|r| !r.notes.contains(n))).map(|n| format!("§e{n}")));
        out
    }
}

/// Whether a plugin is the one, or offers the thing, that others call by this name.
fn stands_for(p: &PluginInfo, name: &str) -> bool {
    p.id == name || p.offers.iter().any(|x| x == name)
}

impl Runtime {
    /// Compile and instantiate every plugin in the folder. None when there are none.
    pub fn load(s: &Settings) -> Option<Runtime> {
        Runtime::start(s, Ready::make(s)?)
    }

    /// Instantiate plugins that were made ready, in the order they are asked about events.
    /// The ones held back come after them: they do not run, but the blocks and items they
    /// add stay in the game.
    fn assemble(s: &Settings, ready: &Ready) -> Runtime {
        let Ready { engine, found, code, broken, plan, .. } = ready;
        let fit::Plan { start, asked, held, notes } = plan;
        let mut plugins: Vec<Loaded> = Vec::new();
        let mut unused = broken.clone();
        let rules = Rules::read(&s.folder);
        let pool = Pool::new(s.job_threads);
        // Where each of the found plugins ended up.
        let mut place: BTreeMap<usize, usize> = BTreeMap::new();
        let back = held.iter().filter(|(_, h)| !matches!(h, fit::Held::Copy(_))).map(|(&i, _)| i);
        for i in asked.iter().copied().chain(back) {
            let fit::Found { file, info, modified, older, wants, impact } = &found[i];
            match instantiate(engine, &code[i], info, file, s, &pool) {
                Ok(mut p) => {
                    match held.get(&i) {
                        Some(fit::Held::Off) => p.off = true,
                        Some(fit::Held::Unfit(why)) => p.why = Some(why.clone()),
                        Some(fit::Held::Copy(_)) | None => {}
                    }
                    (p.modified, p.older, p.wants, p.impact) = (*modified, older.clone(), *wants, *impact);
                    p.store.data_mut().forbidden = rules.forbidden(&info.id);
                    p.store.data_mut().older = older.as_ref().and_then(|v| v.split('.').nth(1)?.parse().ok());
                    place.insert(i, plugins.len());
                    plugins.push(p);
                }
                Err(e) => unused.push((file.clone(), e)),
            }
        }
        for (i, h) in held {
            if let fit::Held::Copy(why) = h {
                unused.push((found[*i].file.clone(), why.clone()));
            }
        }
        let start: Vec<usize> = start.iter().filter_map(|i| place.get(i).copied()).collect();
        let notes = notes.clone();
        let who = plugins.iter().map(|p| p.info.clone()).collect();
        let plugins = Arc::new(Shelf { who, all: plugins.into_iter().map(RefCell::new).collect() });
        for mut p in plugins.iter_mut() {
            p.store.data_mut().shelf = Arc::downgrade(&plugins);
        }
        let mut rt =
            Runtime { pool, plugins, one_thread: PhantomData, start, unused, notes, content_notes: Vec::new(), pack_troubles: Vec::new(), command_clashes: Vec::new(), stopped: Vec::new(), ticks: Ticks::default(), ticked: 0, asking: None, item: None, block: None, commands_dirty: true };
        rt.tell_peers();
        rt
    }

    /// The plugins that were made ready, ready to be enabled. The log says how they are.
    pub fn start(s: &Settings, ready: Ready) -> Option<Runtime> {
        let started = Instant::now();
        let rt = Runtime::assemble(s, &ready);
        let took = ready.took + started.elapsed();
        drop(ready);
        rt.begin(s, took);
        Some(rt)
    }

    /// They are about to start: say how they are in the log. It took so long to make them ready.
    pub fn begin(&self, s: &Settings, took: Duration) {
        let rt = self;
        for (file, why) in &rt.unused {
            log::error!("plugin {file} is not used: {why}");
        }
        for p in rt.plugins.iter() {
            match &p.why {
                Some(why) => log::error!("plugin {} does not run: {why}", p.info.id),
                None if p.off => log::info!("Plugin {} is switched off (/plugins on {})", p.info.id, p.info.id),
                None => {}
            }
        }
        for mut p in rt.plugins.iter_mut() {
            if p.why.is_none() && !p.off && p.land.is_none() {
                p.land = Landmaker::new(&p);
            }
        }
        for n in &rt.notes {
            log::warn!("plugins: {n}");
        }
        let older: Vec<String> = rt.plugins.iter().filter_map(|p| Some(format!("{} ({})", p.info.id, p.older.as_ref()?))).collect();
        if !older.is_empty() {
            log::info!("Built for an older plugin API than {API_VERSION}, and run all the same: {}", older.join(", "));
        }
        // Compiling is a burst of allocation; give it back.
        crate::memory::release();
        log::info!("Loaded {} plugin(s) in {:.0} ms", rt.start.len(), took.as_secs_f64() * 1000.0);
        if !s.network.is_empty() {
            log::info!("Plugins allowed to use the network ([plugins.network]): {}", s.network.plugins().join(", "));
        }
    }

    /// Tell every plugin which ones there are now, in the order they started, and how those in
    /// the folder are doing.
    fn tell_peers(&mut self) {
        let peers: Vec<PluginInfo> =
            self.start.iter().map(|&i| self.plugins.at(i)).filter(|p| !p.failed && p.why.is_none()).map(|p| p.info.clone()).collect();
        let peers = Arc::new(peers);
        let state = |p: &Loaded| match &p.why {
            _ if p.off => PluginState::Off,
            Some(why) => PluginState::Stopped(why.clone()),
            None => PluginState::Running,
        };
        let standing = |p: &Loaded| PluginStanding {
            info: p.info.clone(),
            file: p.file.clone(),
            state: state(p),
            commands: if p.failed { Vec::new() } else { p.store.data().commands.clone() },
        };
        let standings = self.plugins.iter().map(|p| standing(&p)).collect();
        let unused = self.unused.iter().map(|(file, why)| format!("{file} is not used: {why}"));
        let folder = Arc::new((standings, unused.chain(self.notes()).collect()));
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            let st = p.store.data_mut();
            (st.peers, st.folder) = (peers.clone(), folder.clone());
        }
    }

    /// Ask every plugin what it adds to the game: its items, blocks, icons, recipes, loot
    /// changes, models and land additions, each with the plugin's id. The server is not there
    /// yet during this call (see `NoServer`). A plugin that is held back only adds what may
    /// lie in the world or in a chest already: its blocks and items, and how they look.
    pub fn content(&mut self) -> content::Declared {
        let mut out = content::Declared::default();
        let mut enchantments = Vec::new();
        let mut arts = Vec::new();
        let mut lengths = BTreeMap::new();
        let mut away = false;
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            // (A pack is only read now, all of it.)
            let pack = p.store.data().script.clone().filter(|s| s.is_pack());
            let usual = p.store.data().timeout;
            if pack.is_some() {
                p.store.data_mut().timeout = scripts::FIRST_LOOK;
            }
            let from = pack.as_ref().and_then(|p| p.source());
            let told = call(p, &mut NoServer, For::Itself, None, |b, s| b.call_content(s));
            p.store.data_mut().timeout = usual;
            // SAFETY: its `store` is here, so it does not run.
            unsafe { p.memories.step_done() };
            let (packed, rest) = pack.map_or_else(Default::default, |pack| {
                pack.close();
                (pack.packed(), pack.rest())
            });
            if let Some(mut c) = told {
                super::short_names::write_out(&p.info.id, &mut c);
                game_pictures::fill(&p.info.id, &mut c, &crate::vanilla::client::find, &mut away, &mut out.notes);
                moving::cut(&p.info.id, &mut c, &mut out.notes);
                out.names.push((p.info.id.clone(), p.info.name.clone()));
                if !c.languages.is_empty() {
                    let texts = Arc::new(super::languages::read(&p.info.id, c.languages, &mut out.notes));
                    p.store.data_mut().texts = texts.clone();
                    out.languages.push((p.info.id.clone(), texts));
                }
                out.items.extend(c.items.into_iter().map(|it| (p.info.id.clone(), it)));
                out.blocks.extend(c.blocks.into_iter().map(|b| (p.info.id.clone(), b)));
                out.icons.extend(c.icons.into_iter().map(|ic| (p.info.id.clone(), ic)));
                out.menu_pictures.extend(c.menu_pictures.into_iter().map(|m| (p.info.id.clone(), m)));
                out.item_boards.extend(c.item_boards.into_iter().map(|b| (p.info.id.clone(), b)));
                out.models.extend(c.models.into_iter().map(|m| (p.info.id.clone(), m)));
                if out.leaves.is_none() {
                    out.leaves = c.leaves_in_wind.map(|l| (p.info.id.clone(), l));
                }
                if out.plants.is_none() {
                    out.plants = c.plants_in_wind.map(|s| (p.info.id.clone(), s));
                }
                out.glowing.extend(c.glowing_pictures.into_iter().map(|g| (p.info.id.clone(), g)));
                if !c.enchantments.is_empty() {
                    enchantments.push((p.info.clone(), c.enchantments, !p.off && p.why.is_none()));
                }
                let own = super::arts::Arts { songs: c.songs, horns: c.horns, paintings: c.paintings };
                super::arts::lengths(&p.info.id, &c.sounds, &mut lengths);
                if !own.is_empty() {
                    arts.push((p.info.clone(), own));
                }
                if p.off || p.why.is_some() {
                    continue;
                }
                out.recipes.extend(c.recipes.into_iter().map(|r| (p.info.id.clone(), r)));
                out.loot.extend(c.loot.into_iter().map(|l| (p.info.id.clone(), l)));
                out.land.extend(c.land.into_iter().map(|l| (p.info.id.clone(), l)));
                if !c.world_files.is_empty() {
                    out.world_files.push(PluginPack::new(&p.info.id, &p.info.name, c.world_files));
                } else if !rest.world.is_empty() {
                    out.world_files.push(PluginPack { filter: rest.filter, from, ..PluginPack::new(&p.info.id, &p.info.name, rest.world) });
                }
                for (language, words) in rest.words {
                    let all = out.words.entry(language).or_default();
                    words.into_iter().for_each(|(key, word)| {
                        all.entry(key).or_insert(word);
                    });
                }
                out.sounds.extend(c.sounds.into_iter().map(|s| (p.info.id.clone(), s)));
                out.mobs.extend(c.mobs.into_iter().map(|m| (p.info.id.clone(), m)));
                out.mob_changes.extend(c.mob_changes.into_iter().map(|m| (p.info.id.clone(), m)));
                out.picture_changes.extend(c.picture_changes.into_iter().map(|m| (p.info.id.clone(), m)));
                out.pictures |= c.pictures;
                out.own_body |= c.own_body;
                let maker = p.store.data().pool.as_ref().map(|(_, maker)| maker);
                out.toasts |= maker.is_some_and(|m| calls_of(m.code.pre.instance_pre().component(), &m.engine).iter().any(|c| c == super::toasts::CALL));
                out.pack_files.extend(c.pack_files.into_iter().chain(packed).map(|f| (p.info.id.clone(), f)));
                out.player_animations.extend(c.player_animations.into_iter().map(|a| (p.info.id.clone(), a)));
                out.skins.extend(c.skins.into_iter().map(|s| (p.info.id.clone(), s)));
                out.particles.extend(c.particles.into_iter().map(|k| (p.info.id.clone(), k)));
                out.look.extend(c.look.into_iter().map(|s| (p.info.id.clone(), s)));
            }
        }
        let names = super::languages::Names::new(out.languages.clone());
        fn into_pack(packs: &mut Vec<PluginPack>, info: &PluginInfo, files: Vec<(String, serde_json::Value)>) {
            let at = packs.iter().position(|p| p.plugin() == info.id).unwrap_or_else(|| {
                packs.push(PluginPack::new(&info.id, &info.name, Vec::new()));
                packs.len() - 1
            });
            files.into_iter().for_each(|(path, json)| packs[at].add(path, json));
        }
        for (info, own) in arts {
            let made = super::arts::make(&info.id, own, &lengths, &names, &mut out.notes);
            into_pack(&mut out.world_files, &info, made.files);
            out.paintings.extend(made.paintings);
            for (sound, blocks) in made.far {
                let most = out.far.entry(sound).or_default();
                *most = blocks.max(*most);
            }
        }
        for (plugin, it) in &mut out.items {
            let Some(song) = it.song.as_ref().map(|s| super::arts::own_id(plugin, s)) else { continue };
            let (space, name) = song.split_once(':').unwrap_or_default();
            let path = format!("{space}/jukebox_song/{name}.json");
            // (Anybody else's may come with a data pack of the world.)
            let there = match space {
                "minecraft" => crate::vanilla::datapack().contains(&format!("jukebox_song/{name}")),
                _ => space != plugin || out.world_files.iter().any(|p| p.files.contains_key(&path)),
            };
            if !there {
                out.notes.push(format!("the item {plugin}:{} is no disc: there is no song {song}", it.name));
                it.song = None;
            }
        }
        for (info, list, run) in enchantments {
            let has_tag = |tag: &str| {
                let (space, name) = tag.trim_start_matches('#').split_once(':').unwrap_or(("minecraft", tag));
                let path = format!("{space}/tags/item/{name}.json");
                space == "minecraft" && crate::vanilla::datapack().contains(&format!("tags/item/{name}")) || out.world_files.iter().any(|p| p.files.contains_key(&path))
            };
            let (files, fits) = super::enchants::files(&info.id, list, &names, run, has_tag, &mut out.notes);
            out.enchantments.extend(fits);
            into_pack(&mut out.world_files, &info, files);
        }
        out.world_files.retain(|p| !p.files.is_empty() || !p.merges.is_empty());
        // As they start, not as they are asked: what a plugin needs comes before it.
        let starts = |pack: &PluginPack| self.start.iter().position(|&i| self.plugins.at(i).info.id == pack.plugin());
        out.world_files.sort_by_key(starts);
        out
    }

    /// Why a plugin cannot start, though it fits: something it needs did not start.
    fn let_down(&self, i: usize) -> Option<String> {
        // (One it needs that starts after it needs it too: such a ring is not a reason.)
        let at = self.start.iter().position(|&o| o == i)?;
        let before = &self.start[..at];
        self.plugins.at(i).info.needs.iter().filter(|n| !n.optional).find_map(|n| {
            let mut who = before.iter().map(|&o| self.plugins.at(o)).filter(|o| stands_for(&o.info, &n.id)).peekable();
            let down = who.peek()?.info.id.clone();
            who.all(|o| !o.enabled || o.failed).then(|| format!("it needs {}, and {down} did not start", n.id))
        })
    }

    /// Call every plugin's `enable` (once, after loading), what they need first. Those that run
    /// already just go on.
    pub fn enable_all(&mut self, host: &mut (dyn Host + 'static)) {
        // (With players on, nobody is to feel it.)
        let alone = host.players().is_empty();
        for i in self.start.clone() {
            if self.plugins.at(i).enabled {
                continue;
            }
            if let Some(why) = self.let_down(i) {
                let mut p = self.plugins.at_mut(i);
                log::error!("plugin {} does not run: {why}", p.info.id);
                p.why = Some(why);
                drop(p);
                self.tell_peers();
                continue;
            }
            let mut lent = self.plugins.at_mut(i);
            let p = &mut *lent;
            if let Err(why) = p.reads_again() {
                log::error!("plugin {} did not start: {why}", p.info.id);
                p.why = Some(why);
                drop(lent);
                self.tell_peers();
                continue;
            }
            // Its store, as it is on disk now: the plugins may have been loaded a while ago
            // (in a live update, while the old server's plugins were still running and
            // saving).
            if let Some(file) = p.store.data().storage_file.clone() {
                p.store.data_mut().load_storage(file);
            }
            if let Some(config) = &p.store.data().config {
                config.begin();
            }
            // What an earlier run of the plugin showed on its web site is gone (a reload).
            web::site(&p.info.id).clear();
            let timeout = p.store.data().timeout;
            p.store.data_mut().timeout = timeout * START;
            let began = Instant::now();
            let started = call(p, host, For::Itself, None, |b, s| b.call_enable(s));
            p.start_took = Some(began.elapsed().saturating_sub(p.store.data().others));
            p.store.data_mut().timeout = timeout;
            match started {
                Some(Ok(())) => {
                    p.enabled = true;
                    log::info!("Enabled plugin {} {}", p.info.name, p.info.version);
                }
                Some(Err(e)) => {
                    log::error!("plugin {} did not start: {e}", p.info.id);
                    p.failed = true;
                    p.why = Some(format!("it did not start: {e}"));
                }
                None => {}
            }
            if alone {
                // SAFETY: its `store` is here, so it does not run.
                unsafe { p.memories.step_done() };
            } else {
                p.memories.step_done_slowly();
            }
            if p.store.data().commands_dirty {
                self.commands_dirty = true;
            }
            let failed = p.failed;
            drop(lent);
            if failed {
                self.tell_peers();
            }
        }
    }

    /// The world is being saved: so is what plugins keep beside it.
    pub fn save(&self) {
        for mut p in self.plugins.iter_mut() {
            let state = p.store.data_mut();
            state.save_storage(true);
            if let Some(db) = &state.db {
                db.firm_up();
            }
        }
    }

    /// The server stops, and the plugins have: their databases are whole files afterwards.
    pub fn close_databases(&mut self) {
        db::settle();
        let mut folder = None;
        for mut p in self.plugins.iter_mut() {
            let state = p.store.data_mut();
            if let Some(db) = state.db.take() {
                db.finish();
            }
            folder = folder.or(state.db_file.clone());
        }
        // (Those of plugins that were taken away while the server ran.)
        if let Some(plugins) = folder.as_deref().and_then(Path::parent).and_then(Path::parent) {
            db::whole(plugins);
        }
    }

    /// Call every running plugin's `disable` (shutdown or reload), what they need last.
    pub fn disable_all(&mut self, host: &mut (dyn Host + 'static)) {
        self.disable_some(host, |_| true);
    }

    pub fn wanted(&self) -> Evs {
        self.plugins.iter().filter(|p| p.enabled && !p.failed).fold(Evs::NONE, |m, p| m.and(p.wanted))
    }

    /// Which changes of blocks the plugins hear of: the rules of each that hears of any (None: it
    /// hears of all).
    pub fn changes(&self) -> Vec<Option<Arc<changes::Rules>>> {
        self.plugins.iter().filter(|p| p.enabled && !p.failed && p.wanted.has(Ev::BlockChange)).map(|p| p.store.data().changes.clone()).collect()
    }

    /// Other blocks are in the tags now: what the plugins asked to hear of is worked out anew.
    pub fn kinds_anew(&mut self) {
        for mut p in self.plugins.iter_mut() {
            let st = p.store.data_mut();
            st.changes = st.changes.take().map(|r| Arc::new(r.anew()));
            st.holding.tags_changed();
        }
    }

    /// Some plugin has a task waiting, a store to save or a web request under way: `tick`
    /// has work to do.
    pub fn has_timers(&self) -> bool {
        self.plugins.iter().any(|p| {
            let st = p.store.data();
            if p.land.as_ref().is_some_and(|l| l.0.resting()) {
                return true;
            }
            p.enabled && !p.failed && (!st.timers.is_empty() || st.storage_dirty || st.net_in_flight > 0 || st.finding > 0 || !st.sockets.is_empty() || !st.lines.is_empty() || !st.jobs.is_empty())
        })
    }

    pub fn has_alarms(&self) -> bool {
        self.plugins.iter().any(|p| p.enabled && !p.failed && !p.store.data().alarms.is_empty())
    }

    /// The clock on the wall shows a time that some plugin does something at: `tick` has work to do.
    pub fn alarm_rings(&self) -> bool {
        let now = crate::wall::secs();
        self.plugins.iter().any(|p| p.enabled && !p.failed && p.store.data().alarms.ring(now))
    }

    /// Some plugin waits for what does not come with the game's ticks: a web answer, a job, a line
    /// to somewhere else.
    pub fn waits(&self) -> bool {
        self.at_work() || self.plugins.iter().any(|p| p.enabled && !p.failed && (!p.store.data().sockets.is_empty() || !p.store.data().lines.is_empty()))
    }

    /// The same without the lines, which may stay open for good.
    pub fn at_work(&self) -> bool {
        self.plugins.iter().any(|p| {
            let st = p.store.data();
            p.enabled && !p.failed && (st.net_in_flight > 0 || st.finding > 0 || !st.jobs.is_empty())
        })
    }

    /// Some plugin has messages for the others.
    pub fn has_mail(&self) -> bool {
        self.plugins.iter().any(|p| !p.store.data().outbox.is_empty())
    }

    /// Hand the messages plugins published to the other plugins. Answers published while
    /// this runs go out too, for a few rounds: plugins that never stop answering each
    /// other lose the rest.
    pub fn deliver(&mut self, host: &mut (dyn Host + 'static)) {
        for round in 0.. {
            let mail: Vec<(usize, String, String)> = self
                .plugins
                .iter_mut()
                .enumerate()
                .flat_map(|(i, mut p)| std::mem::take(&mut p.store.data_mut().outbox).into_iter().map(move |(t, m)| (i, t, m)))
                .collect();
            if mail.is_empty() {
                break;
            }
            if round == 8 {
                log::warn!("plugins keep answering each other's messages: {} dropped", mail.len());
                break;
            }
            for (from, topic, payload) in mail {
                let sender = self.plugins.at(from).info.id.clone();
                for (i, mut p) in self.plugins.iter_mut().enumerate() {
                    let p = &mut *p;
                    if i == from || !p.enabled || p.failed || !p.wanted.has(Ev::Message) {
                        continue;
                    }
                    if call(p, host, For::Other("on_message"), None, |b, s| b.flint_plugin_events().call_on_message(s, &sender, &topic, &payload)) == Some(Told::Unhandled) {
                        p.wanted.set(Ev::Message, false);
                    }
                }
            }
        }
    }

    /// The plugins that stopped by themselves since last asked. (Their commands are gone too:
    /// there is something to `take_commands`.)
    pub fn take_fallen(&mut self) -> Vec<String> {
        self.plugins.iter_mut().filter(|p| p.failed && !p.failure_told).map(|mut p| {
            p.failure_told = true;
            p.info.id.clone()
        }).collect()
    }

    /// The commands of running plugins and the permissions they declared, if they changed
    /// since last asked.
    pub fn take_commands(&mut self) -> Option<Vec<CommandInfo>> {
        let dirty =
            std::mem::take(&mut self.commands_dirty) | self.plugins.iter_mut().fold(false, |d, mut p| d | std::mem::take(&mut p.store.data_mut().commands_dirty));
        if !dirty {
            return None;
        }
        let mut out: Vec<CommandInfo> = Vec::new();
        let mut taken: BTreeMap<String, usize> = BTreeMap::new();
        let mut clashes = Vec::new();
        // Every command goes by `/<plugin>:<name>` too. When two plugins want the same name,
        // the one asked first has it, and a command's own name comes before another's alias.
        let plugins: Vec<_> = self.plugins.iter().collect();
        let all = |alias: bool| {
            plugins.iter().enumerate().filter(|(_, p)| p.enabled && !p.failed).flat_map(move |(i, p)| {
                p.store.data().commands.iter().flat_map(move |c| {
                    let names = if alias { c.aliases.as_slice() } else { std::slice::from_ref(&c.name) };
                    names.iter().map(move |n| (i, &p.info.id, c, n))
                })
            })
        };
        for (i, id, c, name) in all(false).chain(all(true)) {
            let full = format!("{id}:{name}");
            let info = |name: String, shown| CommandInfo {
                name,
                shown,
                plugin: i,
                id: id.clone(),
                main: c.name.clone(),
                usage: if c.usage.is_empty() { super::typed::usage(&c.name, &c.forms) } else { c.usage.clone() },
                forms: super::typed::forms(id, &c.forms),
                description: c.description.clone(),
                op_level: c.op_level.min(4),
                permission: c.permission.clone(),
            };
            let first = *taken.entry(name.clone()).or_insert(i);
            if first == i {
                if !out.iter().any(|o| &o.name == name) {
                    out.push(info(name.clone(), true));
                    out.push(info(full, false));
                }
                continue;
            }
            clashes.push(format!("{} and {id} both have the command /{name}: it is {}'s, and /{full} is {id}'s", plugins[first].info.id, plugins[first].info.id));
            out.push(info(full, true));
        }
        for c in &clashes {
            if !self.command_clashes.contains(c) {
                log::warn!("plugins: {c}");
            }
        }
        drop(plugins);
        self.command_clashes = clashes;
        self.tell_peers();
        Some(out)
    }

    /// The permission nodes the running plugins declared (commands' own nodes included).
    pub fn declared_permissions(&self) -> std::collections::BTreeMap<String, super::perms::Declared> {
        let mut declared = std::collections::BTreeMap::new();
        for p in self.plugins.iter().filter(|p| p.enabled && !p.failed) {
            for d in &p.store.data().permissions {
                declared.insert(d.node.clone(), super::perms::Declared { plugin: p.info.id.clone(), description: d.description.clone(), level: d.default_level.min(4) });
            }
        }
        declared
    }

    pub fn list(&self) -> Vec<(String, String, bool)> {
        self.plugins.iter().map(|p| (p.info.name.clone(), p.info.version.clone(), p.enabled && !p.failed)).collect()
    }

    /// The ids of all plugins, in the order of the alphabet.
    pub fn ids(&self) -> BTreeSet<String> {
        self.plugins.iter().map(|p| p.info.id.clone()).collect()
    }

    /// How each plugin is doing, in the order they are asked about events.
    pub fn standings(&self) -> Vec<Standing> {
        let standing = |p: &Loaded| Standing {
            info: p.info.clone(),
            file: p.file.clone(),
            modified: p.modified,
            older: p.older.clone(),
            runs: p.enabled && !p.failed,
            off: p.off,
            why: p.why.clone(),
            commands: p.store.data().commands.iter().map(|c| c.name.clone()).collect(),
            wants: p.wants,
            done: p.store.data().done,
            forbidden: p.store.data().forbidden,
            impact: p.impact,
        };
        self.plugins.iter().map(|p| standing(&p)).collect()
    }

    /// Fill in the words of a text (`fill`), which is about player `about`.
    pub fn fill_in(&self, host: &mut (dyn Host + 'static), text: &str, about: Option<i32>) -> String {
        self.plugins.fill_in(host, 1, text, about)
    }

    /// The words that plugins have something to say for.
    pub fn known_words(&self) -> Vec<WordSpec> {
        self.plugins.known_words(None)
    }

    /// The owner forbids or allows something: that counts from now on.
    pub fn set_rules(&self, rules: &Rules) {
        for mut p in self.plugins.iter_mut() {
            let forbidden = rules.forbidden(&p.info.id);
            let s = p.store.data_mut();
            s.refused = s.refused.without(Power::ALL.into_iter().filter(|x| !forbidden.has(*x)).collect());
            s.forbidden = forbidden;
        }
    }

    /// Files in the plugins folder that are not used, and why.
    pub fn unused(&self) -> &[(String, String)] {
        &self.unused
    }

    /// What the owner may want to know about how the plugins go together.
    pub fn notes(&self) -> Vec<String> {
        let wrong = self.plugins.iter().filter(|p| !p.off).flat_map(|p| p.store.data().config.as_ref().map_or_else(Vec::new, |c| c.troubles()));
        self.notes.iter().chain(&self.content_notes).chain(&self.command_clashes).cloned().chain(wrong).collect()
    }

    /// The settings of each plugin that has some, by the plugins' ids.
    pub fn configs(&self) -> Vec<(String, Arc<Config>)> {
        let mut all: Vec<_> =
            self.plugins.iter().filter_map(|p| Some((p.info.id.clone(), p.store.data().config.clone().filter(|c| !c.is_empty())?))).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// The owner changed these settings of a plugin. Only that plugin hears of it.
    pub fn on_settings_change(&mut self, host: &mut (dyn Host + 'static), plugin: &str, settings: &[String]) {
        // (Something may be wrong with the file now, or put right.)
        self.tell_peers();
        if let Some(mut p) = self.running(plugin).filter(|_| !settings.is_empty()) {
            call(&mut p, host, For::Other("on_settings_change"), None, |b, s| b.flint_plugin_events().call_on_settings_change(s, settings));
        }
    }

    /// Something about what the plugins add to the game that the owner may want to know.
    pub fn add_note(&mut self, note: String) {
        log::warn!("plugins: {note}");
        self.keep_note(note);
    }

    /// The same for something that is in the log already.
    pub fn keep_note(&mut self, note: String) {
        self.content_notes.push(note);
    }

    /// The plugins of a reload go on with what the game started with, and with what there
    /// was to say about that.
    pub fn take_over_from(&mut self, old: &Runtime) {
        self.content_notes.clone_from(&old.content_notes);
        self.pack_troubles.clone_from(&old.pack_troubles);
    }

    /// Some of the plugins are data packs that do not count, a line for each that begins with its id.
    pub fn packs_left_out(&mut self, told: Vec<String>) {
        self.pack_troubles = told;
    }

    pub fn pack_troubles(&self) -> &[String] {
        &self.pack_troubles
    }

    /// Whether the plugin `later` says itself that it goes with `first`.
    pub fn goes_with(&self, first: &str, later: &str) -> bool {
        let plugin = |id: &str| self.plugins.iter().find(|p| p.info.id == id);
        let (Some(first), Some(later)) = (plugin(first), plugin(later)) else { return false };
        later.info.needs.iter().any(|n| stands_for(&first.info, &n.id))
    }

    /// What plugins kept from happening, the last one first.
    pub fn stopped(&self) -> &[Stopped] {
        &self.stopped
    }

    /// Some of what the plugins have in memory and hardly need goes to the disk.
    pub fn put_away(&mut self) {
        self.ticked = self.ticked.wrapping_add(1);
        for mut p in self.plugins.iter_mut() {
            // SAFETY: its `store` is here, so it does not run.
            if unsafe { p.memories.tick(self.ticked) } {
                break;
            }
        }
    }

    /// All of it, as the game stands still from now on.
    pub fn all_away(&mut self) {
        // SAFETY: as above.
        self.plugins.iter_mut().for_each(|mut p| unsafe { p.memories.all_away() });
    }

    /// How much of the plugins' memory is the server's own now.
    #[cfg(all(test, target_os = "linux", target_pointer_width = "64"))]
    pub fn own_memory(&self) -> usize {
        self.plugins.iter_mut().map(|p| p.memories.own()).sum()
    }

    /// A tick begins, for the clocks that say how much of it the plugins take.
    pub fn count_tick(&mut self) {
        self.put_away();
        if !self.ticks.count() {
            return;
        }
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if let Some(burden) = p.times.burden(&p.info.id) {
                log::warn!("{burden}");
            }
            p.times.turn();
            if let Some((_, maker)) = &p.store.data().pool {
                maker.away.lock().turn();
            }
        }
    }

    /// How much each plugin did lately, and in how many ticks.
    pub fn loads(&self) -> (Vec<Load>, u32) {
        let load = |p: &Loaded| Load {
            id: p.info.id.clone(),
            runs: p.enabled && !p.failed,
            start: p.start_took,
            game: p.times.all(),
            away: p.store.data().pool.as_ref().map(|(_, maker)| maker.away.lock().all()).unwrap_or_default(),
        };
        (self.plugins.iter().map(|p| load(&p)).collect(), self.ticks.covered())
    }

    fn note_stopped(&mut self, ev: Ev, i: usize) {
        let p = self.plugins.at(i);
        let mut s = match self.stopped.iter().position(|s| s.ev == ev && s.plugin == p.info.id) {
            Some(at) => self.stopped.remove(at),
            None => Stopped { ev, plugin: p.info.id.clone(), times: 0, last: Instant::now() },
        };
        s.times = s.times.saturating_add(1);
        s.last = Instant::now();
        self.stopped.insert(0, s);
        self.stopped.truncate(STOPPED_MAX);
    }

    /// Call `f` on each running plugin that wants `ev`, until it says to stop. A plugin
    /// answering `unhandled` is not sent this kind of event again.
    fn each<R>(
        &mut self,
        host: &mut (dyn Host + 'static),
        ev: Ev,
        mut f: impl FnMut(&Bindings, &mut Store<State>) -> wasmtime::Result<R>,
        mut seen: impl FnMut(&R) -> Answer,
    ) {
        let mut stopped_by = None;
        for (i, mut p) in self.plugins.iter_mut().enumerate() {
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(ev) || self.asking.as_deref() == Some(p.info.id.as_str()) || !p.store.data().holding.hears(ev, self.item.as_deref(), self.block) {
                continue;
            }
            let Some(r) = call(p, host, For::Event(ev), None, &mut f) else { continue };
            match seen(&r) {
                Answer::Unhandled => p.wanted.set(ev, false),
                Answer::Go => {}
                Answer::Stop => {
                    stopped_by = Some(i);
                    break;
                }
            }
        }
        if let Some(i) = stopped_by {
            self.note_stopped(ev, i);
        }
    }

    pub fn on_join(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Join, |b, s| b.flint_plugin_events().call_on_join(s, player), |o| answer(*o));
    }

    pub fn on_quit(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Quit, |b, s| b.flint_plugin_events().call_on_quit(s, player), |o| answer(*o));
    }

    /// The message to send (None: cancelled).
    pub fn on_chat(&mut self, host: &mut (dyn Host + 'static), player: &Player, message: String) -> Option<(String, Option<String>)> {
        let mut msg = Some(message);
        let mut format = None;
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            let Some(m) = &msg else { break };
            if !p.enabled || p.failed || !p.wanted.has(Ev::Chat) {
                continue;
            }
            match call(p, host, For::Other("on_chat"), None, |b, s| b.flint_plugin_events().call_on_chat(s, player, m)) {
                Some(ChatOutcome::Unhandled) => p.wanted.set(Ev::Chat, false),
                Some(ChatOutcome::Cancel) => msg = None,
                Some(ChatOutcome::Rewrite(t)) => msg = Some(t),
                Some(ChatOutcome::Format(line)) => format = Some(line),
                Some(ChatOutcome::Allow) | None => {}
            }
        }
        msg.map(|m| (m, format))
    }

    /// Run a plugin command. False when the plugin wants its usage shown.
    pub fn on_command(&mut self, host: &mut (dyn Host + 'static), cmd: &CommandInfo, used: impl Into<Used>, args: &[String]) -> bool {
        let used = used.into();
        let mut p = self.plugins.at_mut(cmd.plugin);
        if !p.enabled || p.failed {
            return true;
        }
        let name = cmd.own_name().to_string();
        let sender = used.sender.clone();
        !matches!(
            call(&mut p, host, For::Other("on_command"), Some(used), |b, s| b.flint_plugin_events().call_on_command(s, &sender, &name, args)),
            Some(Outcome::Cancel | Outcome::Unhandled)
        )
    }

    /// A player answered a form: only the plugin that showed it hears of it.
    pub fn on_form_response(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, form: u32, response: &FormResponse) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_form_response"), None, |b, s| b.flint_plugin_events().call_on_form_response(s, player, form, response));
    }

    /// A player picked something in the server's menu: only the plugin that put it there hears.
    pub fn on_menu_entry(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, entry: &str) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_menu_entry"), None, |b, s| b.flint_plugin_events().call_on_menu_entry(s, player, entry));
    }

    /// Chunks a plugin asked for are there: only that plugin hears.
    pub fn on_chunks_ready(&mut self, host: &mut (dyn Host + 'static), plugin: &str, chunks: &[ChunkPos]) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_chunks_ready"), None, |b, s| b.flint_plugin_events().call_on_chunks_ready(s, chunks));
    }

    /// Land a plugin wanted back as it was is there, or will not be: only that plugin hears.
    pub fn on_land_renewed(&mut self, host: &mut (dyn Host + 'static), plugin: &str, number: u32, changed: Result<u32, &str>) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_land_renewed"), None, |b, s| b.flint_plugin_events().call_on_land_renewed(s, number, changed));
    }

    /// Blocks a plugin follows came, went or turned: only that plugin hears.
    pub fn on_followed_blocks(&mut self, host: &mut (dyn Host + 'static), plugin: &str, blocks: &[FollowedBlock]) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_followed_blocks"), None, |b, s| b.flint_plugin_events().call_on_followed_blocks(s, blocks));
    }

    /// A player clicked a slot of an item menu: only the plugin that showed it hears.
    pub fn on_menu_click(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, menu: u32, slot: u32, click: MenuClick) {
        let Some(mut p) = self.running(plugin) else { return };
        call(&mut p, host, For::Other("on_menu_click"), None, |b, s| b.flint_plugin_events().call_on_menu_click(s, player, menu, slot, click));
    }

    /// A plugin that is running, by its id.
    fn running(&self, id: &str) -> Option<RefMut<'_, Loaded>> {
        self.plugins.iter_mut().find(|p| p.info.id == id).filter(|p| p.enabled && !p.failed)
    }

    /// Whether a player may take what is in a slot of an item menu: the plugin that showed it says.
    pub fn on_menu_take(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, menu: u32, slot: u32, item: &ItemStack) -> bool {
        let Some(mut p) = self.running(plugin) else { return false };
        // (Nothing is given out by a plugin that stopped over it.)
        call(&mut p, host, For::Other("on_menu_take"), None, |b, s| b.flint_plugin_events().call_on_menu_take(s, player, menu, slot, item)).is_some_and(|o| o != Outcome::Cancel)
    }

    /// A player changed what is in these slots of an item menu.
    pub fn on_menu_change(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, menu: u32, slots: &[u32]) {
        if let Some(mut p) = self.running(plugin) {
            call(&mut p, host, For::Other("on_menu_change"), None, |b, s| b.flint_plugin_events().call_on_menu_change(s, player, menu, slots));
        }
    }

    /// A player took an offer of a plugin's trade screen.
    pub fn on_offer_taken(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, menu: u32, offer: u32) {
        if let Some(mut p) = self.running(plugin) {
            call(&mut p, host, For::Other("on_offer_taken"), None, |b, s| b.flint_plugin_events().call_on_offer_taken(s, player, menu, offer));
        }
    }

    /// A skin this plugin gave a player is on them, or cannot be had.
    pub fn on_skin(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, skin: &NpcSkin, problem: Option<&str>) {
        if let Some(mut p) = self.running(plugin) {
            call(&mut p, host, For::Other("on_skin"), None, |b, s| b.flint_plugin_events().call_on_skin(s, player, skin, problem));
        }
    }

    /// An item menu went from a player's screen, with these items in its open slots. False when
    /// the plugin is not there to hear it.
    pub fn on_menu_close(&mut self, host: &mut (dyn Host + 'static), plugin: &str, player: &Player, menu: u32, items: &[MenuItem]) -> bool {
        let Some(mut p) = self.running(plugin) else { return false };
        call(&mut p, host, For::Other("on_menu_close"), None, |b, s| b.flint_plugin_events().call_on_menu_close(s, player, menu, items)).is_some()
    }

    /// Tab completion candidates for a plugin command.
    pub fn on_complete(&mut self, host: &mut (dyn Host + 'static), cmd: &CommandInfo, sender: CommandSender, args: &[String]) -> Vec<String> {
        let mut p = self.plugins.at_mut(cmd.plugin);
        if !p.enabled || p.failed || !p.wanted.has(Ev::Complete) {
            return Vec::new();
        }
        let name = cmd.own_name().to_string();
        match call(&mut p, host, For::Other("on_complete"), None, |b, s| b.flint_plugin_events().call_on_complete(s, &sender, &name, args)) {
            Some(Some(list)) => list,
            Some(None) => {
                p.wanted.set(Ev::Complete, false);
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// Cancellable events: false when a plugin cancelled.
    /// `asked_by`: the plugin that has the player break it (`break-block-as`).
    pub fn on_block_break(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str, asked_by: Option<&str>) -> bool {
        let mut ok = true;
        self.asking = asked_by.map(String::from);
        self.with(player.held_item.as_ref());
        self.each(host, Ev::BlockBreak, |b, s| b.flint_plugin_events().call_on_block_break(s, player, pos, block), |o| cancel(*o, &mut ok));
        self.asking = None;
        ok
    }

    /// `face`: the side of the clicked block the new one goes against.
    pub fn on_block_place(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str, face: Direction) -> bool {
        let mut ok = true;
        self.each(host, Ev::BlockPlace, |b, s| b.flint_plugin_events().call_on_block_place(s, player, pos, block, face), |o| cancel(*o, &mut ok));
        ok
    }

    /// `face`: the side of the block the player hit.
    pub fn on_block_hit(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str, face: Direction) -> bool {
        self.with(player.held_item.as_ref());
        self.ask(host, Ev::BlockHit, |b, s| b.flint_plugin_events().call_on_block_hit(s, player, pos, block, face))
    }

    pub fn on_shown_block_click(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, block: &str, attack: bool) {
        self.tell(host, Ev::ShownBlockClick, |b, s| b.flint_plugin_events().call_on_shown_block_click(s, player, pos, block, attack));
    }

    /// A player let go of an item they held in use (`finished`: it ended by itself).
    pub fn on_item_release(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, hand: Hand, ticks: u32, finished: bool) {
        self.with(Some(item));
        self.tell(host, Ev::ItemRelease, |b, s| b.flint_plugin_events().call_on_item_release(s, player, item, hand, ticks, finished));
    }

    pub fn on_interact(&mut self, host: &mut (dyn Host + 'static), player: &Player, hand: Hand, item: Option<&ItemStack>, block: Option<BlockPos>) -> bool {
        let mut ok = true;
        self.with(item);
        let item = item.cloned();
        self.each(host, Ev::Interact, |b, s| b.flint_plugin_events().call_on_interact(s, player, hand, item.as_ref(), block), |o| cancel(*o, &mut ok));
        ok
    }

    pub fn on_move(&mut self, host: &mut (dyn Host + 'static), player: &Player, from: Location, to: Location) -> bool {
        let mut ok = true;
        self.each(host, Ev::Move, |b, s| b.flint_plugin_events().call_on_move(s, player, from, to), |o| cancel(*o, &mut ok));
        ok
    }

    /// How much a player is hurt (None: a plugin cancelled).
    pub fn on_damage(&mut self, host: &mut (dyn Host + 'static), player: &Player, amount: f32, cause: &str, attacker: Option<i32>) -> Option<f32> {
        self.damage(host, Ev::Damage, amount, |b, s, amount| b.flint_plugin_events().call_on_damage(s, player, amount, cause, attacker))
    }

    /// A raised shield is about to stop `amount` of damage: whether it does.
    pub fn on_shield_block(&mut self, host: &mut (dyn Host + 'static), player: &Player, shield: &ItemStack, amount: f32, cause: &str, attacker: Option<i32>) -> bool {
        self.ask(host, Ev::ShieldBlock, |b, s| b.flint_plugin_events().call_on_shield_block(s, player, shield, amount, cause, attacker))
    }

    /// Somebody is about to press a pressure plate: whether they do.
    pub fn on_plate_press(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str, by: &Entity) -> bool {
        self.ask(host, Ev::PlatePress, |b, s| b.flint_plugin_events().call_on_plate_press(s, pos, block, by))
    }

    /// The damage left after every plugin had its say (None: cancelled). Each plugin sees
    /// the amount the one before it left.
    fn damage(
        &mut self,
        host: &mut (dyn Host + 'static),
        ev: Ev,
        amount: f32,
        mut f: impl FnMut(&Bindings, &mut Store<State>, f32) -> wasmtime::Result<DamageOutcome>,
    ) -> Option<f32> {
        let now = Cell::new(Some(amount));
        self.each(
            host,
            ev,
            |b, s| f(b, s, now.get().unwrap_or(0.0)),
            |o| match *o {
                DamageOutcome::Unhandled => Answer::Unhandled,
                DamageOutcome::Change(to) if to > 0.0 => {
                    now.set(Some(to.min(f32::MAX)));
                    Answer::Go
                }
                // Not a number: as if it had not answered.
                DamageOutcome::Change(to) if to.is_nan() => Answer::Go,
                // A hit that does no damage (a snowball) still pushes: a plugin that scales
                // every hit leaves it as it is.
                DamageOutcome::Change(_) if now.get().is_some_and(|a| a <= 0.0) => Answer::Go,
                DamageOutcome::Allow => Answer::Go,
                DamageOutcome::Cancel | DamageOutcome::Change(_) => {
                    now.set(None);
                    Answer::Stop
                }
            },
        );
        now.get()
    }

    /// What is on a player's hook. Each plugin sees what the one before it left there.
    pub fn on_fish(&mut self, host: &mut (dyn Host + 'static), player: &Player, at: Location, item: &ItemStack) -> Catch {
        let now = RefCell::new(Catch::Keep);
        self.each(
            host,
            Ev::Fish,
            |b, s| {
                let item = if let Catch::Other(i) = &*now.borrow() { i.clone() } else { item.clone() };
                b.flint_plugin_events().call_on_fish(s, player, at, &item)
            },
            |o| match o {
                FishOutcome::Unhandled => Answer::Unhandled,
                FishOutcome::Allow => Answer::Go,
                FishOutcome::Replace(item) if item.count > 0 => {
                    now.replace(Catch::Other(item.clone()));
                    Answer::Go
                }
                FishOutcome::Cancel | FishOutcome::Replace(_) => {
                    now.replace(Catch::Nothing);
                    Answer::Stop
                }
            },
        );
        now.into_inner()
    }

    /// How many ticks until a fish comes near a bobber. Each plugin sees what the one
    /// before it made of it.
    pub fn on_fish_wait(&mut self, host: &mut (dyn Host + 'static), player: &Player, at: Location, ticks: u32) -> u32 {
        let now = Cell::new(ticks);
        self.each(
            host,
            Ev::FishWait,
            |b, s| b.flint_plugin_events().call_on_fish_wait(s, player, at, now.get()),
            |o| match *o {
                FishWaitOutcome::Unhandled => Answer::Unhandled,
                FishWaitOutcome::Allow => Answer::Go,
                FishWaitOutcome::Change(to) => {
                    now.set(to.max(1));
                    Answer::Go
                }
            },
        );
        now.get()
    }

    /// What a block drops now (None: nobody touched it). Each plugin sees what the one before
    /// it made of it.
    pub fn on_block_drops(&mut self, host: &mut (dyn Host + 'static), player: Option<&Player>, pos: BlockPos, block: &str, drops: Drops) -> Option<Drops> {
        self.on_drops(host, Ev::BlockDrops, drops, |b, s, d| b.flint_plugin_events().call_on_block_drops(s, player, pos, block, d))
    }

    /// What a mob drops now.
    pub fn on_entity_drops(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, killer: Option<i32>, drops: Drops) -> Option<Drops> {
        self.on_drops(host, Ev::EntityDrops, drops, |b, s, d| b.flint_plugin_events().call_on_entity_drops(s, entity, killer, d))
    }

    fn on_drops(
        &mut self,
        host: &mut (dyn Host + 'static),
        ev: Ev,
        drops: Drops,
        mut f: impl FnMut(&Bindings, &mut Store<State>, &Drops) -> wasmtime::Result<DropsOutcome>,
    ) -> Option<Drops> {
        let (now, touched) = (RefCell::new(drops), Cell::new(false));
        self.each(
            host,
            ev,
            |b, s| {
                let d = now.borrow().clone();
                f(b, s, &d)
            },
            |o| {
                let (d, answer) = match o {
                    DropsOutcome::Unhandled => return Answer::Unhandled,
                    DropsOutcome::Allow => return Answer::Go,
                    DropsOutcome::Cancel => (Drops { items: Vec::new(), experience: 0 }, Answer::Stop),
                    DropsOutcome::Change(d) => (d.clone(), Answer::Go),
                };
                now.replace(d);
                touched.set(true);
                answer
            },
        );
        touched.get().then(|| now.into_inner())
    }

    /// What a dying player leaves behind, and what they keep.
    pub fn on_player_drops(&mut self, host: &mut (dyn Host + 'static), player: &Player, drops: PlayerDrops) -> Parting {
        let (now, left) = (RefCell::new(drops), Cell::new(Some(false)));
        self.each(
            host,
            Ev::PlayerDrops,
            |b, s| {
                let d = now.borrow().clone();
                b.flint_plugin_events().call_on_player_drops(s, player, &d)
            },
            |o| match o {
                PlayerDropsOutcome::Unhandled => Answer::Unhandled,
                PlayerDropsOutcome::Allow => Answer::Go,
                PlayerDropsOutcome::Cancel => {
                    left.set(None);
                    Answer::Stop
                }
                PlayerDropsOutcome::Change(d) => {
                    now.replace(d.clone());
                    left.set(Some(true));
                    Answer::Go
                }
            },
        );
        match left.get() {
            None => Parting::KeepAll,
            Some(false) => Parting::Usual,
            Some(true) => Parting::Changed(now.into_inner()),
        }
    }

    /// Whether a tree may grow.
    pub fn on_tree_grow(&mut self, host: &mut (dyn Host + 'static), player: Option<&Player>, pos: BlockPos, block: &str, blocks: &[BlockPos]) -> bool {
        let mut go = true;
        self.each(host, Ev::TreeGrow, |b, s| b.flint_plugin_events().call_on_tree_grow(s, player, pos, block, blocks), |o| cancel(*o, &mut go));
        go
    }

    /// How much health a player gets back (None: a plugin cancelled). Each plugin sees what the
    /// one before it made of it.
    pub fn on_heal(&mut self, host: &mut (dyn Host + 'static), player: &Player, amount: f32, cause: HealCause) -> Option<f32> {
        let now = Cell::new(Some(amount));
        self.each(
            host,
            Ev::Heal,
            |b, s| b.flint_plugin_events().call_on_heal(s, player, now.get().unwrap_or(0.0), cause),
            |o| match *o {
                HealOutcome::Unhandled => Answer::Unhandled,
                HealOutcome::Change(to) if to > 0.0 => {
                    now.set(Some(to.min(f32::MAX)));
                    Answer::Go
                }
                // (Not a number: as if it had not answered.)
                HealOutcome::Change(to) if to.is_nan() => Answer::Go,
                HealOutcome::Allow => Answer::Go,
                HealOutcome::Cancel | HealOutcome::Change(_) => {
                    now.set(None);
                    Answer::Stop
                }
            },
        );
        now.get()
    }

    /// How many points of experience a player gets (0: none).
    pub fn on_experience(&mut self, host: &mut (dyn Host + 'static), player: &Player, points: u32) -> u32 {
        let now = Cell::new(points);
        self.each(
            host,
            Ev::Experience,
            |b, s| b.flint_plugin_events().call_on_experience(s, player, now.get()),
            |o| match *o {
                ExperienceOutcome::Unhandled => Answer::Unhandled,
                ExperienceOutcome::Allow => Answer::Go,
                ExperienceOutcome::Change(to) if to > 0 => {
                    now.set(to);
                    Answer::Go
                }
                ExperienceOutcome::Cancel | ExperienceOutcome::Change(_) => {
                    now.set(0);
                    Answer::Stop
                }
            },
        );
        now.get()
    }

    /// A player is about to get an effect: whether they do.
    pub fn on_effect(&mut self, host: &mut (dyn Host + 'static), player: &Player, effect: &Effect, source: Option<i32>) -> bool {
        self.ask(host, Ev::Effect, |b, s| b.flint_plugin_events().call_on_effect(s, player, effect, source))
    }

    pub fn on_effect_end(&mut self, host: &mut (dyn Host + 'static), player: &Player, effect: &str) {
        self.tell(host, Ev::EffectEnd, |b, s| b.flint_plugin_events().call_on_effect_end(s, player, effect));
    }

    pub fn on_jump(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.tell(host, Ev::Jump, |b, s| b.flint_plugin_events().call_on_jump(s, player));
    }

    pub fn on_toggle_sprint(&mut self, host: &mut (dyn Host + 'static), player: &Player, sprinting: bool) {
        self.tell(host, Ev::ToggleSprint, |b, s| b.flint_plugin_events().call_on_toggle_sprint(s, player, sprinting));
    }

    pub fn on_toggle_flight(&mut self, host: &mut (dyn Host + 'static), player: &Player, flying: bool) -> bool {
        self.ask(host, Ev::ToggleFlight, |b, s| b.flint_plugin_events().call_on_toggle_flight(s, player, flying))
    }

    pub fn on_get_up(&mut self, host: &mut (dyn Host + 'static), player: &Player, pose: BodyPose) {
        self.tell(host, Ev::GetUp, |b, s| b.flint_plugin_events().call_on_get_up(s, player, pose));
    }

    pub fn on_toggle_glide(&mut self, host: &mut (dyn Host + 'static), player: &Player, gliding: bool) -> bool {
        self.ask(host, Ev::ToggleGlide, |b, s| b.flint_plugin_events().call_on_toggle_glide(s, player, gliding))
    }

    pub fn on_wear(&mut self, host: &mut (dyn Host + 'static), player: &Player, slot: EquipmentSlot, item: Option<&ItemStack>, was: Option<&ItemStack>) {
        self.tell(host, Ev::Wear, |b, s| b.flint_plugin_events().call_on_wear(s, player, slot, item, was));
    }

    pub fn on_item_break(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack) {
        self.tell(host, Ev::ItemBreak, |b, s| b.flint_plugin_events().call_on_item_break(s, player, item));
    }

    /// Somebody shot or threw something: whether it flies on.
    pub fn on_launch(&mut self, host: &mut (dyn Host + 'static), projectile: &Entity, shooter: &Entity) -> bool {
        self.ask(host, Ev::Launch, |b, s| b.flint_plugin_events().call_on_launch(s, projectile, shooter))
    }

    pub fn on_death(&mut self, host: &mut (dyn Host + 'static), player: &Player, message: &str) {
        self.each(host, Ev::Death, |b, s| b.flint_plugin_events().call_on_death(s, player, message), |o| answer(*o));
    }

    pub fn on_respawn(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.each(host, Ev::Respawn, |b, s| b.flint_plugin_events().call_on_respawn(s, player), |o| answer(*o));
    }

    /// A cancellable event: false when a plugin cancelled.
    fn ask(&mut self, host: &mut (dyn Host + 'static), ev: Ev, f: impl FnMut(&Bindings, &mut Store<State>) -> wasmtime::Result<Outcome>) -> bool {
        let mut ok = true;
        self.each(host, ev, f, |o| cancel(*o, &mut ok));
        ok
    }

    /// The event that comes next is about this item.
    fn with(&mut self, item: Option<&ItemStack>) {
        self.item = item.map(|i| i.id.clone());
    }

    /// The click, blow or broken block that comes next is on this one (None: on none).
    pub fn on_block(&mut self, state: Option<u16>) {
        self.block = state;
    }

    /// An event plugins only hear about.
    fn tell<O: Into<Told> + Copy>(&mut self, host: &mut (dyn Host + 'static), ev: Ev, f: impl FnMut(&Bindings, &mut Store<State>) -> wasmtime::Result<O>) {
        self.each(host, ev, f, |o| answer(*o));
    }

    /// The reason a plugin refused this login (None: they may come in), and whether one has room
    /// for them on a full server.
    pub fn on_login(&mut self, host: &mut (dyn Host + 'static), name: &str, uuid: &str, edition: Edition, address: Option<&str>) -> (Option<String>, bool) {
        let (mut deny, mut admit) = (None, false);
        self.each(
            host,
            Ev::Login,
            |b, s| {
                let address = address.filter(|_| !s.data().forbidden.has(Power::Addresses));
                let said = b.flint_plugin_events().call_on_login(&mut *s, name, uuid, edition, address);
                if address.is_some() && !matches!(said, Ok(LoginOutcome::Unhandled)) {
                    s.data_mut().done.add(Power::Addresses);
                }
                said
            },
            |o| match o {
                LoginOutcome::Unhandled => Answer::Unhandled,
                LoginOutcome::Allow => Answer::Go,
                LoginOutcome::Deny(why) => {
                    deny = Some(why.clone());
                    Answer::Stop
                }
                LoginOutcome::Admit => {
                    admit = true;
                    Answer::Go
                }
            },
        );
        (deny, admit)
    }

    pub fn on_player_command(&mut self, host: &mut (dyn Host + 'static), player: &Player, line: &str) -> bool {
        self.ask(host, Ev::PlayerCommand, |b, s| b.flint_plugin_events().call_on_player_command(s, player, line))
    }

    pub fn on_interact_entity(&mut self, host: &mut (dyn Host + 'static), player: &Player, entity: &Entity, hand: Hand) -> bool {
        self.ask(host, Ev::InteractEntity, |b, s| b.flint_plugin_events().call_on_interact_entity(s, player, entity, hand))
    }

    pub fn on_toggle_sneak(&mut self, host: &mut (dyn Host + 'static), player: &Player, sneaking: bool) {
        self.tell(host, Ev::ToggleSneak, |b, s| b.flint_plugin_events().call_on_toggle_sneak(s, player, sneaking));
    }

    /// The lines to put on the sign (None: cancelled). Each plugin sees the lines the one
    /// before it left.
    pub fn on_sign_change(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos, front: bool, lines: Vec<String>) -> Option<Vec<String>> {
        let mut out = Some(lines);
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            let Some(l) = &out else { break };
            if !p.enabled || p.failed || !p.wanted.has(Ev::SignChange) {
                continue;
            }
            match call(p, host, For::Other("on_sign_change"), None, |b, s| b.flint_plugin_events().call_on_sign_change(s, player, pos, front, l)) {
                Some(SignOutcome::Unhandled) => p.wanted.set(Ev::SignChange, false),
                Some(SignOutcome::Cancel) => out = None,
                Some(SignOutcome::Rewrite(new)) => out = Some(new),
                Some(SignOutcome::Allow) | None => {}
            }
        }
        out
    }

    /// The line to announce (None: nothing is said). Each plugin sees the line the one
    /// before it left.
    pub fn on_announce(&mut self, host: &mut (dyn Host + 'static), player: &Player, kind: Announcement, line: &str) -> Announce {
        let mut out = Announce::Keep;
        let mut line = line.to_string();
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(Ev::Announce) {
                continue;
            }
            match call(p, host, For::Other("on_announce"), None, |b, s| b.flint_plugin_events().call_on_announce(s, player, kind, &line)) {
                Some(ChatOutcome::Unhandled) => p.wanted.set(Ev::Announce, false),
                Some(ChatOutcome::Cancel) => return Announce::Silent,
                Some(ChatOutcome::Rewrite(new) | ChatOutcome::Format(new)) => {
                    line = new.replacen(crate::game::chat::MESSAGE, &line, 1);
                    out = Announce::Say(line.clone());
                }
                Some(ChatOutcome::Allow) | None => {}
            }
        }
        out
    }

    pub fn on_book_sign(&mut self, host: &mut (dyn Host + 'static), player: &Player, title: &str, pages: &[String]) -> bool {
        self.ask(host, Ev::BookSign, |b, s| b.flint_plugin_events().call_on_book_sign(s, player, title, pages))
    }

    pub fn on_projectile_hit(&mut self, host: &mut (dyn Host + 'static), projectile: &Entity, shooter: Option<i32>, hit: &ProjectileHit) -> ShotOutcome {
        let mut spent = false;
        let goes = self.ask(host, Ev::ProjectileHit, |b, s| {
            let said = b.flint_plugin_events().call_on_projectile_hit(&mut *s, projectile, shooter, hit)?;
            // (There was nothing to cancel before API 0.86, and before 0.96 a potion broke all the
            // same.)
            let older = s.data().older.unwrap_or(u32::MAX);
            spent |= said == Outcome::Cancel && older >= 96;
            Ok(if said == Outcome::Cancel && older < 86 { Outcome::Allow } else { said })
        });
        match (goes, spent) {
            (true, _) => ShotOutcome::Hits,
            (false, false) => ShotOutcome::Idle,
            (false, true) => ShotOutcome::Spent,
        }
    }

    pub fn on_portal(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, to: Dimension) -> bool {
        self.ask(host, Ev::Portal, |b, s| b.flint_plugin_events().call_on_portal(s, entity, to))
    }

    pub fn on_piston(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, direction: Direction, extending: bool, blocks: &[BlockPos]) -> bool {
        self.ask(host, Ev::Piston, |b, s| b.flint_plugin_events().call_on_piston(s, pos, direction, extending, blocks))
    }

    pub fn on_dispense(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, item: &ItemStack) -> bool {
        self.ask(host, Ev::Dispense, |b, s| b.flint_plugin_events().call_on_dispense(s, pos, item))
    }

    pub fn on_chunk_load(&mut self, host: &mut (dyn Host + 'static), chunk: ChunkPos, new: bool) {
        self.tell(host, Ev::ChunkLoad, |b, s| b.flint_plugin_events().call_on_chunk_load(s, chunk, new));
    }

    pub fn on_chunk_unload(&mut self, host: &mut (dyn Host + 'static), chunk: ChunkPos) {
        self.tell(host, Ev::ChunkUnload, |b, s| b.flint_plugin_events().call_on_chunk_unload(s, chunk));
    }

    pub fn on_redstone(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str, power: u8, was: u8) {
        self.tell(host, Ev::Redstone, |b, s| b.flint_plugin_events().call_on_redstone(s, pos, block, power, was));
    }

    pub fn on_contents_change(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str) {
        self.tell(host, Ev::ContentsChange, |b, s| b.flint_plugin_events().call_on_contents_change(s, pos, block));
    }

    pub fn on_structure_arrive(&mut self, host: &mut (dyn Host + 'static), id: i32) {
        self.tell(host, Ev::StructureArrive, |b, s| b.flint_plugin_events().call_on_structure_arrive(s, id));
    }

    pub fn on_structure_click(&mut self, host: &mut (dyn Host + 'static), player: &Player, click: &StructureClick) {
        self.tell(host, Ev::StructureClick, |b, s| b.flint_plugin_events().call_on_structure_click(s, player, click));
    }

    pub fn on_structure_shot(&mut self, host: &mut (dyn Host + 'static), projectile: &Entity, shooter: Option<i32>, hit: &StructureHit) -> bool {
        self.ask(host, Ev::StructureShot, |b, s| b.flint_plugin_events().call_on_structure_shot(s, projectile, shooter, hit))
    }

    pub fn on_swap_hands(&mut self, host: &mut (dyn Host + 'static), player: &Player) -> bool {
        self.ask(host, Ev::SwapHands, |b, s| b.flint_plugin_events().call_on_swap_hands(s, player))
    }

    pub fn on_emote(&mut self, host: &mut (dyn Host + 'static), player: &Player, emote: &str) -> bool {
        self.ask(host, Ev::Emote, |b, s| b.flint_plugin_events().call_on_emote(s, player, emote))
    }

    pub fn on_drop_item(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack) -> bool {
        self.ask(host, Ev::DropItem, |b, s| b.flint_plugin_events().call_on_drop_item(s, player, item))
    }

    pub fn on_pickup_item(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, entity: i32) -> bool {
        self.ask(host, Ev::PickupItem, |b, s| b.flint_plugin_events().call_on_pickup_item(s, player, item, entity))
    }

    pub fn on_consume(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack) -> bool {
        self.with(Some(item));
        self.ask(host, Ev::Consume, |b, s| b.flint_plugin_events().call_on_consume(s, player, item))
    }

    pub fn on_game_mode_change(&mut self, host: &mut (dyn Host + 'static), player: &Player, mode: GameMode) -> bool {
        self.ask(host, Ev::GameModeChange, |b, s| b.flint_plugin_events().call_on_game_mode_change(s, player, mode))
    }

    pub fn on_change_dimension(&mut self, host: &mut (dyn Host + 'static), player: &Player, from: Dimension) {
        self.tell(host, Ev::ChangeDimension, |b, s| b.flint_plugin_events().call_on_change_dimension(s, player, from));
    }

    pub fn on_entity_spawn(&mut self, host: &mut (dyn Host + 'static), entity: &Entity) -> bool {
        self.ask(host, Ev::EntitySpawn, |b, s| b.flint_plugin_events().call_on_entity_spawn(s, entity))
    }

    /// How much a mob is hurt (None: a plugin cancelled).
    pub fn on_entity_damage(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, amount: f32, cause: &str, attacker: Option<i32>) -> Option<f32> {
        self.damage(host, Ev::EntityDamage, amount, |b, s, amount| b.flint_plugin_events().call_on_entity_damage(s, entity, amount, cause, attacker))
    }

    pub fn on_entity_death(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, killer: Option<i32>) {
        self.tell(host, Ev::EntityDeath, |b, s| b.flint_plugin_events().call_on_entity_death(s, entity, killer));
    }

    /// What plugins say about an explosion: the first to cancel wins, else blocks stay
    /// if any plugin wants them kept.
    pub fn on_explode(&mut self, host: &mut (dyn Host + 'static), at: Location, power: f32, source: Option<&Entity>) -> Blast {
        let mut blast = Blast::Allow;
        self.each(
            host,
            Ev::Explode,
            |b, s| b.flint_plugin_events().call_on_explode(s, at, power, source),
            |o| match o {
                ExplodeOutcome::Unhandled => Answer::Unhandled,
                ExplodeOutcome::Allow => Answer::Go,
                ExplodeOutcome::KeepBlocks => {
                    blast = Blast::KeepBlocks;
                    Answer::Go
                }
                ExplodeOutcome::Cancel => {
                    blast = Blast::Cancel;
                    Answer::Stop
                }
            },
        );
        blast
    }

    /// (`seen`: the same by numbers, for the rules of those that have some.)
    pub fn on_block_change(&mut self, host: &mut (dyn Host + 'static), seen: Option<&Change>, pos: BlockPos, old: &str, new: &str, cause: BlockCause) -> bool {
        self.ask(host, Ev::BlockChange, |b, s| {
            if s.data().changes.as_ref().is_some_and(|r| seen.is_some_and(|c| !r.asks(c))) {
                return Ok(Outcome::Allow);
            }
            // (Before API 0.96 a player's deed was one of the `other` causes, which nobody can cancel.)
            let only_told = cause == BlockCause::Deed && s.data().older.is_some_and(|v| v < 96);
            let says = b.flint_plugin_events().call_on_block_change(s, pos, old, new, cause)?;
            Ok(if only_told && says == Outcome::Cancel { Outcome::Allow } else { says })
        })
    }

    /// The same for those who only want to know of it, when it has happened.
    pub fn block_changed(&mut self, host: &mut (dyn Host + 'static), seen: &Change, pos: BlockPos, old: &str, new: &str) {
        self.tell(host, Ev::BlockChange, |b, s| {
            if !s.data().changes.as_ref().is_some_and(|r| r.is_told(seen)) {
                return Ok(Outcome::Allow);
            }
            b.flint_plugin_events().call_on_block_change(s, pos, old, new, seen.cause)
        });
    }

    pub fn on_portal_open(&mut self, host: &mut (dyn Host + 'static), way: PortalWay, blocks: &[BlockPos]) -> bool {
        self.ask(host, Ev::PortalOpen, |b, s| b.flint_plugin_events().call_on_portal_open(s, way, blocks))
    }

    pub fn on_push(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, push: Vec3, blast: Location) -> bool {
        self.ask(host, Ev::Push, |b, s| b.flint_plugin_events().call_on_push(s, entity, push, blast))
    }

    pub fn on_lead(&mut self, host: &mut (dyn Host + 'static), player: &Player, entity: &Entity, to: Option<LeadEnd>) -> bool {
        self.ask(host, Ev::Lead, |b, s| b.flint_plugin_events().call_on_lead(s, player, entity, to))
    }

    /// A mob is where a plugin sent it (`there`), or gave up on the way.
    pub fn on_arrive(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, place: Vec3, there: bool) {
        self.tell(host, Ev::Arrive, |b, s| b.flint_plugin_events().call_on_arrive(s, mob, place, there));
    }

    /// Somebody is about to die, whom `totem` would save.
    pub fn on_dying(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, cause: &str, attacker: Option<i32>, totem: Option<&ItemStack>) -> Dying {
        let mut end = Dying::Usual;
        self.each(
            host,
            Ev::Dying,
            |b, s| b.flint_plugin_events().call_on_dying(s, entity, cause, attacker, totem),
            |o| match *o {
                DyingOutcome::Unhandled => Answer::Unhandled,
                // (Not a number: as if it had not answered.)
                DyingOutcome::Save(health) if health.is_nan() => Answer::Go,
                DyingOutcome::Allow => Answer::Go,
                DyingOutcome::Save(health) => {
                    end = Dying::Saved(health.max(1.0));
                    Answer::Stop
                }
                DyingOutcome::Die => {
                    end = Dying::Dies;
                    Answer::Stop
                }
            },
        );
        end
    }

    /// A blow is about to throw somebody back: how, in the end.
    pub fn on_knockback(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, push: Vec3, cause: KnockbackCause, by: Option<i32>) -> Say<Vec3> {
        self.say(
            host,
            Ev::Knockback,
            push,
            |b, s, push| b.flint_plugin_events().call_on_knockback(s, entity, *push, cause, by),
            |o| match *o {
                KnockbackOutcome::Unhandled => Heard::Unhandled,
                KnockbackOutcome::Allow => Heard::Allow,
                KnockbackOutcome::Cancel => Heard::Cancel,
                KnockbackOutcome::Change(v) if [v.x, v.y, v.z].iter().all(|a| a.is_finite()) => Heard::Change(v),
                KnockbackOutcome::Change(_) => Heard::Allow,
            },
        )
    }

    /// Somebody is about to burn for `ticks`.
    pub fn on_ignite(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, ticks: u32, cause: FireCause, by: Option<i32>) -> Say<u32> {
        self.say(host, Ev::Ignite, ticks, |b, s, n| b.flint_plugin_events().call_on_ignite(s, entity, *n, cause, by), amount_said)
    }

    pub fn on_lightning(&mut self, host: &mut (dyn Host + 'static), at: Location, cause: BoltCause, by: Option<&Entity>) -> bool {
        self.ask(host, Ev::Lightning, |b, s| b.flint_plugin_events().call_on_lightning(s, at, cause, by))
    }

    pub fn on_sleep(&mut self, host: &mut (dyn Host + 'static), player: &Player, bed: BlockPos) -> bool {
        self.ask(host, Ev::Sleep, |b, s| b.flint_plugin_events().call_on_sleep(s, player, bed))
    }

    pub fn on_wake(&mut self, host: &mut (dyn Host + 'static), player: &Player, bed: BlockPos) {
        self.tell(host, Ev::Wake, |b, s| b.flint_plugin_events().call_on_wake(s, player, bed));
    }

    pub fn on_teleport(&mut self, host: &mut (dyn Host + 'static), player: &Player, to: Location, cause: TeleportCause) -> bool {
        self.ask(host, Ev::Teleport, |b, s| b.flint_plugin_events().call_on_teleport(s, player, to, cause))
    }

    pub fn on_hold_slot(&mut self, host: &mut (dyn Host + 'static), player: &Player, slot: u32, was: u32) {
        self.tell(host, Ev::HoldSlot, |b, s| b.flint_plugin_events().call_on_hold_slot(s, player, slot, was));
    }

    pub fn on_blow(&mut self, host: &mut (dyn Host + 'static), player: &Player, swing: &Blow) {
        self.tell(host, Ev::Blow, |b, s| b.flint_plugin_events().call_on_blow(s, player, swing));
    }

    pub fn on_level_change(&mut self, host: &mut (dyn Host + 'static), player: &Player, level: u32, was: u32) {
        self.tell(host, Ev::LevelChange, |b, s| b.flint_plugin_events().call_on_level_change(s, player, level, was));
    }

    pub fn on_hunger(&mut self, host: &mut (dyn Host + 'static), player: &Player, food: u32) -> bool {
        self.ask(host, Ev::Hunger, |b, s| b.flint_plugin_events().call_on_hunger(s, player, food))
    }

    pub fn on_craft(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, recipe: &str) {
        self.tell(host, Ev::Craft, |b, s| b.flint_plugin_events().call_on_craft(s, player, item, recipe));
    }

    pub fn on_enchant(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, levels: u32) {
        self.tell(host, Ev::Enchant, |b, s| b.flint_plugin_events().call_on_enchant(s, player, item, levels));
    }

    pub fn on_make(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str, used: &[ItemStack], made: &[ItemStack]) {
        self.tell(host, Ev::Make, |b, s| b.flint_plugin_events().call_on_make(s, pos, block, used, made));
    }

    pub fn on_swing(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: Option<&ItemStack>) {
        self.with(item);
        self.tell(host, Ev::Swing, |b, s| b.flint_plugin_events().call_on_swing(s, player, item));
    }

    /// For the plugins that opened the channel, and no others.
    pub fn on_mod_message(&mut self, host: &mut (dyn Host + 'static), player: &Player, channel: &str, data: &[u8]) {
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(Ev::ModMessage) || !p.store.data().mod_channels.contains_key(channel) {
                continue;
            }
            if call(p, host, For::Other("on_mod_message"), None, |b, s| b.flint_plugin_events().call_on_mod_message(s, player, channel, data)) == Some(Told::Unhandled) {
                p.wanted.set(Ev::ModMessage, false);
            }
        }
    }

    pub fn on_trade(&mut self, host: &mut (dyn Host + 'static), player: &Player, trader: &Entity, item: &ItemStack) {
        self.tell(host, Ev::Trade, |b, s| b.flint_plugin_events().call_on_trade(s, player, trader, item));
    }

    pub fn on_advancement(&mut self, host: &mut (dyn Host + 'static), player: &Player, advancement: &str, title: Option<&str>) {
        self.tell(host, Ev::Advancement, |b, s| b.flint_plugin_events().call_on_advancement(s, player, advancement, title));
    }

    pub fn on_open_container(&mut self, host: &mut (dyn Host + 'static), player: &Player, screen: &str, block: Option<BlockPos>, entity: Option<i32>) -> bool {
        self.ask(host, Ev::OpenContainer, |b, s| b.flint_plugin_events().call_on_open_container(s, player, screen, block, entity))
    }

    pub fn on_move_items(
        &mut self,
        host: &mut (dyn Host + 'static),
        player: &Player,
        screen: &str,
        (block, entity): (Option<BlockPos>, Option<i32>),
        changes: &[SlotChange],
        dropped: &[ItemStack],
    ) -> bool {
        self.ask(host, Ev::MoveItems, |b, s| b.flint_plugin_events().call_on_move_items(s, player, screen, block, entity, changes, dropped))
    }

    /// What comes out of a grid or a work block. Each plugin sees what the one before it made of it.
    pub fn on_prepare_result(
        &mut self,
        host: &mut (dyn Host + 'static),
        player: &Player,
        screen: &str,
        block: Option<BlockPos>,
        inputs: &[Option<ItemStack>],
        made: Made,
    ) -> Verdict {
        let (now, said) = (RefCell::new(made), Cell::new(Some(false)));
        self.each(
            host,
            Ev::PrepareResult,
            |b, s| {
                let m = now.borrow().clone();
                b.flint_plugin_events().call_on_prepare_result(s, player, screen, block, inputs, &m)
            },
            |o| match o {
                MadeOutcome::Unhandled => Answer::Unhandled,
                MadeOutcome::Allow => Answer::Go,
                MadeOutcome::Cancel => {
                    said.set(None);
                    Answer::Stop
                }
                MadeOutcome::Change(m) => {
                    now.replace(m.clone());
                    said.set(Some(true));
                    Answer::Go
                }
            },
        );
        match said.get() {
            None => Verdict::Nothing,
            Some(false) => Verdict::Usual,
            Some(true) => Verdict::Other(now.into_inner()),
        }
    }

    /// Something plugins may change, keep from happening or leave alone: each sees what the one
    /// before it made of it.
    fn say<T: Clone, R>(
        &mut self,
        host: &mut (dyn Host + 'static),
        ev: Ev,
        first: T,
        mut f: impl FnMut(&Bindings, &mut Store<State>, &T) -> wasmtime::Result<R>,
        read: impl Fn(&R) -> Heard<T>,
    ) -> Say<T> {
        let now: RefCell<Say<T>> = RefCell::new(Say::Usual);
        self.each(
            host,
            ev,
            |b, s| {
                let is = if let Say::Other(t) = &*now.borrow() { t.clone() } else { first.clone() };
                f(b, s, &is)
            },
            |r| match read(r) {
                Heard::Unhandled => Answer::Unhandled,
                Heard::Allow => Answer::Go,
                Heard::Cancel => {
                    now.replace(Say::Nothing);
                    Answer::Stop
                }
                Heard::Change(t) => {
                    now.replace(Say::Other(t));
                    Answer::Go
                }
            },
        );
        now.into_inner()
    }

    /// By how much an item wears that would break at `left`.
    pub fn on_item_wear(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, amount: u32, left: u32) -> Say<u32> {
        self.say(
            host,
            Ev::ItemWear,
            amount,
            |b, s, n| b.flint_plugin_events().call_on_item_wear(s, player, item, *n, left),
            amount_said,
        )
    }

    /// What the three buttons of an enchanting table offer.
    pub fn on_prepare_enchant(
        &mut self,
        host: &mut (dyn Host + 'static),
        player: &Player,
        pos: Option<BlockPos>,
        item: &ItemStack,
        bookshelves: u32,
        offers: Vec<EnchantOffer>,
    ) -> Say<Vec<EnchantOffer>> {
        self.say(
            host,
            Ev::PrepareEnchant,
            offers,
            |b, s, o| b.flint_plugin_events().call_on_prepare_enchant(s, player, pos, item, bookshelves, o),
            |o| match o {
                EnchantOutcome::Unhandled => Heard::Unhandled,
                EnchantOutcome::Allow => Heard::Allow,
                EnchantOutcome::Cancel => Heard::Cancel,
                EnchantOutcome::Change(o) => Heard::Change(o.clone()),
            },
        )
    }

    /// What a machine makes of what it uses.
    pub fn on_prepare_make(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str, used: &[ItemStack], made: Vec<ItemStack>) -> Say<Vec<ItemStack>> {
        self.say(
            host,
            Ev::PrepareMake,
            made,
            |b, s, m| b.flint_plugin_events().call_on_prepare_make(s, pos, block, used, m),
            |o| match o {
                MachineOutcome::Unhandled => Heard::Unhandled,
                MachineOutcome::Allow => Heard::Allow,
                MachineOutcome::Cancel => Heard::Cancel,
                MachineOutcome::Change(m) => Heard::Change(m.clone()),
            },
        )
    }

    pub fn on_transform(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, into: &str) -> bool {
        self.ask(host, Ev::Transform, |b, s| b.flint_plugin_events().call_on_transform(s, mob, into))
    }

    pub fn on_item_despawn(&mut self, host: &mut (dyn Host + 'static), item: &Entity) -> bool {
        self.ask(host, Ev::ItemDespawn, |b, s| b.flint_plugin_events().call_on_item_despawn(s, item))
    }

    pub fn on_mob_pickup(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, item: &ItemStack, entity: i32) -> bool {
        self.ask(host, Ev::MobPickup, |b, s| b.flint_plugin_events().call_on_mob_pickup(s, mob, item, entity))
    }

    pub fn on_night_skip(&mut self, host: &mut (dyn Host + 'static), dimension: Dimension, sleepers: &[Player]) -> bool {
        self.ask(host, Ev::NightSkip, |b, s| b.flint_plugin_events().call_on_night_skip(s, dimension, sleepers))
    }

    pub fn on_set_spawn(&mut self, host: &mut (dyn Host + 'static), player: &Player, pos: BlockPos) -> bool {
        self.ask(host, Ev::SetSpawn, |b, s| b.flint_plugin_events().call_on_set_spawn(s, player, pos))
    }

    pub fn on_pick_item(&mut self, host: &mut (dyn Host + 'static), player: &Player, what: &Picked, data: bool) -> bool {
        self.ask(host, Ev::PickItem, |b, s| b.flint_plugin_events().call_on_pick_item(s, player, what, data))
    }

    /// Whom a potion reaches and how strongly, if plugins changed that.
    pub fn on_splash(&mut self, host: &mut (dyn Host + 'static), splash: Splash) -> Option<Vec<Splashed>> {
        let (now, touched) = (RefCell::new(splash), Cell::new(false));
        self.each(
            host,
            Ev::Splash,
            |b, s| {
                let splash = now.borrow().clone();
                b.flint_plugin_events().call_on_splash(s, &splash)
            },
            |o| {
                let (reached, answer) = match o {
                    SplashOutcome::Unhandled => return Answer::Unhandled,
                    SplashOutcome::Allow => return Answer::Go,
                    SplashOutcome::Cancel => (Vec::new(), Answer::Stop),
                    SplashOutcome::Change(to) => (to.clone(), Answer::Go),
                };
                let mut now = now.borrow_mut();
                // (Nobody else comes in, and nobody twice.)
                let to = |id: i32| reached.iter().find(|r| r.target == id).map(|r| if r.strength > 0.0 { r.strength.min(1.0) } else { 0.0 });
                now.reached.retain_mut(|r| to(r.target).is_some_and(|strength| {
                    r.strength = strength;
                    strength > 0.0
                }));
                touched.set(true);
                if now.reached.is_empty() { Answer::Stop } else { answer }
            },
        );
        touched.get().then(|| now.into_inner().reached)
    }

    pub fn on_mob_effect(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, effect: &Effect, source: Option<i32>) -> bool {
        self.ask(host, Ev::MobEffect, |b, s| b.flint_plugin_events().call_on_mob_effect(s, mob, effect, source))
    }

    pub fn on_mob_teleport(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, to: Location) -> bool {
        self.ask(host, Ev::MobTeleport, |b, s| b.flint_plugin_events().call_on_mob_teleport(s, mob, to))
    }

    pub fn on_villager_job(&mut self, host: &mut (dyn Host + 'static), villager: &Entity, job: Option<&str>, was: Option<&str>) -> bool {
        self.ask(host, Ev::VillagerJob, |b, s| b.flint_plugin_events().call_on_villager_job(s, villager, job, was))
    }

    /// What a machine makes of its fuel: how long it burns.
    pub fn on_fuel(&mut self, host: &mut (dyn Host + 'static), pos: BlockPos, block: &str, fuel: &ItemStack, lasts: u32) -> Say<u32> {
        self.say(host, Ev::Fuel, lasts, |b, s, n| b.flint_plugin_events().call_on_fuel(s, pos, block, fuel, *n), amount_said)
    }

    /// What a piglin gives for its gold, if plugins say it is something else.
    pub fn on_barter(&mut self, host: &mut (dyn Host + 'static), piglin: &Entity, player: Option<&Player>, paid: &ItemStack, items: Vec<ItemStack>) -> Say<Vec<ItemStack>> {
        self.say(
            host,
            Ev::Barter,
            items,
            |b, s, items| b.flint_plugin_events().call_on_barter(s, piglin, player, paid, items),
            |o| match o {
                LootOutcome::Unhandled => Heard::Unhandled,
                LootOutcome::Allow => Heard::Allow,
                LootOutcome::Cancel => Heard::Cancel,
                LootOutcome::Change(items) => Heard::Change(items.clone()),
            },
        )
    }

    pub fn on_recipe_unlock(&mut self, host: &mut (dyn Host + 'static), player: &Player, recipe: &str) -> bool {
        self.ask(host, Ev::RecipeUnlock, |b, s| b.flint_plugin_events().call_on_recipe_unlock(s, player, recipe))
    }

    pub fn on_mend(&mut self, host: &mut (dyn Host + 'static), player: &Player, item: &ItemStack, points: u32) -> Say<u32> {
        self.say(host, Ev::Mend, points, |b, s, n| b.flint_plugin_events().call_on_mend(s, player, item, *n), amount_said)
    }

    pub fn on_split(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, young: u32) -> Say<u32> {
        self.say(host, Ev::Split, young, |b, s, n| b.flint_plugin_events().call_on_split(s, mob, *n), amount_said)
    }

    pub fn on_hatch(&mut self, host: &mut (dyn Host + 'static), egg: &ItemStack, at: Location, thrower: Option<i32>, chicks: u32) -> Say<u32> {
        self.say(host, Ev::Hatch, chicks, |b, s, n| b.flint_plugin_events().call_on_hatch(s, egg, at, thrower, *n), amount_said)
    }

    pub fn on_ready(&mut self, host: &mut (dyn Host + 'static), player: &Player) {
        self.tell(host, Ev::Ready, |b, s| b.flint_plugin_events().call_on_ready(s, player));
    }

    pub fn on_console_command(&mut self, host: &mut (dyn Host + 'static), line: &str, remote: bool) -> bool {
        self.ask(host, Ev::ConsoleCommand, |b, s| b.flint_plugin_events().call_on_console_command(s, line, remote))
    }

    pub fn on_game_rule(&mut self, host: &mut (dyn Host + 'static), rule: &str, value: &str, was: &str) -> bool {
        self.ask(host, Ev::GameRule, |b, s| b.flint_plugin_events().call_on_game_rule(s, rule, value, was))
    }

    pub fn on_beacon(&mut self, host: &mut (dyn Host + 'static), beacon: BlockPos, player: &Player, effect: &Effect) -> bool {
        self.ask(host, Ev::Beacon, |b, s| b.flint_plugin_events().call_on_beacon(s, beacon, player, effect))
    }

    /// What somebody has to sell besides, if plugins say it is something else.
    pub fn on_offers(&mut self, host: &mut (dyn Host + 'static), villager: &Entity, offers: Vec<TradeOffer>) -> Option<Vec<TradeOffer>> {
        let (now, touched) = (RefCell::new(offers), Cell::new(false));
        self.each(
            host,
            Ev::Offers,
            |b, s| {
                let offers = now.borrow().clone();
                b.flint_plugin_events().call_on_offers(s, villager, &offers)
            },
            |o| {
                let (offers, answer) = match o {
                    OffersOutcome::Unhandled => return Answer::Unhandled,
                    OffersOutcome::Allow => return Answer::Go,
                    OffersOutcome::Cancel => (Vec::new(), Answer::Stop),
                    OffersOutcome::Change(offers) => (offers.clone(), Answer::Go),
                };
                now.replace(offers);
                touched.set(true);
                answer
            },
        );
        touched.get().then(|| now.into_inner())
    }

    /// What was counted of a player: each plugin hears of what it wants to know.
    pub fn on_statistics(&mut self, host: &mut (dyn Host + 'static), player: &Player, counted: &[(Stat, Counted)]) {
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(Ev::Statistics) {
                continue;
            }
            let rules = &p.store.data().counts;
            let mine: Vec<Counted> = counted.iter().filter(|(stat, _)| rules.as_ref().is_none_or(|r| r.take(*stat))).map(|(_, c)| c.clone()).collect();
            if !mine.is_empty() && call(p, host, For::Event(Ev::Statistics), None, |b, s| b.flint_plugin_events().call_on_statistics(s, player, &mine)) == Some(Told::Unhandled) {
                p.wanted.set(Ev::Statistics, false);
            }
        }
    }

    pub fn on_inventory_change(&mut self, host: &mut (dyn Host + 'static), player: &Player, changes: &[InventoryChange]) {
        self.tell(host, Ev::InventoryChange, |b, s| b.flint_plugin_events().call_on_inventory_change(s, player, changes));
    }

    /// Whose sounds some plugin has a say in, of those who are `here`.
    pub fn shaped(&mut self, here: impl Fn(i32) -> bool) -> BTreeSet<i32> {
        let mut all = BTreeSet::new();
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            p.store.data_mut().shapes.retain(|&id| here(id));
            if p.enabled && !p.failed && p.wanted.has(Ev::Sounds) {
                all.extend(&p.store.data().shapes);
            }
        }
        all
    }

    /// What players hear in place of some of these sounds, by the sound's place in the list and the
    /// player. Each plugin is asked about its own players, and about nothing that one before it changed.
    pub fn on_sounds(&mut self, host: &mut (dyn Host + 'static), sounds: &[HeardSound], hearers: &[Hearer]) -> BTreeMap<(u32, i32), Vec<PlayedSound>> {
        let mut changed = BTreeMap::new();
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if !p.enabled || p.failed || !p.wanted.has(Ev::Sounds) {
                continue;
            }
            // (Which of all the sounds each of those it is told is.)
            let mut which = Vec::new();
            let mut mine: Vec<HeardSound> = Vec::new();
            let shapes = &p.store.data().shapes;
            for (i, s) in (0u32..).zip(sounds) {
                let by: Vec<i32> = s.hearers.iter().copied().filter(|&h| shapes.contains(&h) && !changed.contains_key(&(i, h))).collect();
                if !by.is_empty() {
                    which.push(i);
                    mine.push(HeardSound { sound: s.sound.clone(), hearers: by, ..*s });
                }
            }
            if mine.is_empty() {
                continue;
            }
            let who: Vec<Hearer> = hearers.iter().copied().filter(|h| shapes.contains(&h.player)).collect();
            match call(p, host, For::Event(Ev::Sounds), None, |b, s| b.flint_plugin_events().call_on_sounds(s, &mine, &who)) {
                Some(SoundsOutcome::Unhandled) => p.wanted.set(Ev::Sounds, false),
                Some(SoundsOutcome::Allow) | None => {}
                Some(SoundsOutcome::Change(answers)) => {
                    for a in answers {
                        if mine.get(a.sound as usize).is_none_or(|s| !s.hearers.contains(&a.player)) {
                            continue;
                        }
                        let st = p.store.data_mut();
                        let instead = a.instead.into_iter().take(MOST_INSTEAD).filter_map(|s| st.playable(s)).collect();
                        changed.entry((which[a.sound as usize], a.player)).or_insert(instead);
                    }
                }
            }
        }
        changed
    }

    /// What is in a chest that had a loot table, if a plugin says it is something else.
    pub fn on_loot(&mut self, host: &mut (dyn Host + 'static), table: &str, at: Location, player: Option<&Player>, items: Vec<ItemStack>) -> Option<Vec<ItemStack>> {
        let (now, touched) = (RefCell::new(items), Cell::new(false));
        self.each(
            host,
            Ev::Loot,
            |b, s| {
                let items = now.borrow().clone();
                b.flint_plugin_events().call_on_loot(s, table, at, player, &items)
            },
            |o| {
                let (items, answer) = match o {
                    LootOutcome::Unhandled => return Answer::Unhandled,
                    LootOutcome::Allow => return Answer::Go,
                    LootOutcome::Cancel => (Vec::new(), Answer::Stop),
                    LootOutcome::Change(items) => (items.clone(), Answer::Go),
                };
                now.replace(items);
                touched.set(true);
                answer
            },
        );
        touched.get().then(|| now.into_inner())
    }

    pub fn on_hopper_move(&mut self, host: &mut (dyn Host + 'static), from: DataHolder, to: DataHolder, item: &ItemStack) -> bool {
        self.ask(host, Ev::HopperMove, |b, s| b.flint_plugin_events().call_on_hopper_move(s, from, to, item))
    }

    pub fn on_close_container(&mut self, host: &mut (dyn Host + 'static), player: &Player, screen: &str, block: Option<BlockPos>, entity: Option<i32>) {
        self.tell(host, Ev::CloseContainer, |b, s| b.flint_plugin_events().call_on_close_container(s, player, screen, block, entity));
    }

    pub fn on_tame(&mut self, host: &mut (dyn Host + 'static), player: &Player, entity: &Entity) {
        self.tell(host, Ev::Tame, |b, s| b.flint_plugin_events().call_on_tame(s, player, entity));
    }

    pub fn on_breed(&mut self, host: &mut (dyn Host + 'static), player: Option<&Player>, parent: &Entity, other: &Entity, child: Option<&Entity>) {
        self.tell(host, Ev::Breed, |b, s| b.flint_plugin_events().call_on_breed(s, player, parent, other, child));
    }

    pub fn on_mount(&mut self, host: &mut (dyn Host + 'static), rider: &Entity, vehicle: &Entity) -> bool {
        self.ask(host, Ev::Mount, |b, s| b.flint_plugin_events().call_on_mount(s, rider, vehicle))
    }

    /// Somebody or something is in a plugin's liquid.
    pub fn on_fluid_touch(&mut self, host: &mut (dyn Host + 'static), entity: &Entity, pos: BlockPos, fluid: &str, eyes: bool) {
        self.tell(host, Ev::FluidTouch, |b, s| b.flint_plugin_events().call_on_fluid_touch(s, entity, pos, fluid, eyes));
    }

    /// A bell rings: false when a plugin keeps it from it.
    pub fn on_bell(&mut self, host: &mut (dyn Host + 'static), bell: BlockPos, by: Option<&Entity>) -> bool {
        self.ask(host, Ev::Bell, |b, s| b.flint_plugin_events().call_on_bell(s, bell, by))
    }

    /// The same for a note block.
    pub fn on_note(&mut self, host: &mut (dyn Host + 'static), block: BlockPos, instrument: &str, note: u32, player: Option<&Player>) -> bool {
        self.ask(host, Ev::Note, |b, s| b.flint_plugin_events().call_on_note(s, block, instrument, note, player))
    }

    /// What plugins say to something the anti-cheat finds wrong.
    pub fn on_suspicion(&mut self, host: &mut (dyn Host + 'static), player: &Player, what: Suspicion, details: &str, times: u32, prevents: bool) -> SuspicionOutcome {
        let mut said = SuspicionOutcome::Allow;
        self.each(
            host,
            Ev::Suspicion,
            |b, s| b.flint_plugin_events().call_on_suspicion(s, player, what, details, times, prevents),
            |o| match *o {
                SuspicionOutcome::Unhandled => Answer::Unhandled,
                SuspicionOutcome::Allow => Answer::Go,
                SuspicionOutcome::Cancel => {
                    said = SuspicionOutcome::Cancel;
                    Answer::Go
                }
                SuspicionOutcome::LetThrough => {
                    said = SuspicionOutcome::LetThrough;
                    Answer::Stop
                }
            },
        );
        said
    }

    /// (Only that it starts can be cancelled.)
    pub fn on_raid(&mut self, host: &mut (dyn Host + 'static), raid: &Raid, step: RaidStep, player: Option<&Player>) -> bool {
        self.ask(host, Ev::Raid, |b, s| b.flint_plugin_events().call_on_raid(s, raid, step, player))
    }

    pub fn on_dismount(&mut self, host: &mut (dyn Host + 'static), rider: &Entity, vehicle: Option<&Entity>) {
        self.tell(host, Ev::Dismount, |b, s| b.flint_plugin_events().call_on_dismount(s, rider, vehicle));
    }

    pub fn on_target(&mut self, host: &mut (dyn Host + 'static), mob: &Entity, target: &Entity) -> bool {
        self.ask(host, Ev::Target, |b, s| b.flint_plugin_events().call_on_target(s, mob, target))
    }

    /// Somebody was banned, or their ban was lifted.
    pub fn on_ban(&mut self, host: &mut (dyn Host + 'static), ban: &Ban, lifted: bool) {
        self.tell(host, Ev::Ban, |b, s| b.flint_plugin_events().call_on_ban(s, ban, lifted));
    }

    /// Somebody is on the allow list now, or off it.
    pub fn on_allow(&mut self, host: &mut (dyn Host + 'static), who: &KnownPlayer, allowed: bool) {
        self.tell(host, Ev::Allow, |b, s| b.flint_plugin_events().call_on_allow(s, who, allowed));
    }

    /// Somebody's level as an operator is not what it `was`.
    pub fn on_operator(&mut self, host: &mut (dyn Host + 'static), who: &Operator, was: u8) {
        self.tell(host, Ev::Operator, |b, s| b.flint_plugin_events().call_on_operator(s, who, was));
    }

    pub fn on_weather_change(&mut self, host: &mut (dyn Host + 'static), weather: Weather) -> bool {
        self.ask(host, Ev::WeatherChange, |b, s| b.flint_plugin_events().call_on_weather_change(s, weather))
    }

    /// Run the timers that are due.
    pub fn tick(&mut self, host: &mut (dyn Host + 'static)) {
        let now = now_tick();
        for mut p in self.plugins.iter_mut() {
            let p = &mut *p;
            if let Some(land) = &p.land {
                land.0.tidy();
            }
            if !p.enabled || p.failed {
                continue;
            }
            // Answers to web requests, in the order they came back. (Those of requests that it makes
            // now are for the next tick, however soon they come: it may go on asking.)
            for _ in 0..p.store.data().net_in_flight {
                let Ok(done) = p.store.data().net_done.1.try_recv() else { break };
                p.store.data_mut().net_in_flight -= 1;
                let result = done.result.map(|a| HttpResponse { status: a.status, headers: a.headers, body: a.body });
                if call(p, host, For::Other("on_http_response"), None, |b, s| b.flint_plugin_events().call_on_http_response(s, done.number, result.as_ref().map_err(String::as_str))).is_none() {
                    break;
                }
            }
            // Places it looked for.
            for _ in 0..p.store.data().finding {
                let Ok((request, found)) = p.store.data().found.1.try_recv() else { break };
                p.store.data_mut().finding -= 1;
                if call(p, host, For::Other("on_place_found"), None, |b, s| b.flint_plugin_events().call_on_place_found(s, request, found.as_ref())).is_none() {
                    break;
                }
            }
            // What its jobs have to say. (Not all of it at once, when they say more and more.)
            for _ in 0..jobs::NEWS_MAX {
                let Some((job, name, news)) = p.store.data_mut().jobs.next() else { break };
                let what = For::Other(if matches!(news, News::End(_)) { "on_job_done" } else { "on_job_progress" });
                let told = call(p, host, what, None, |b, s| match &news {
                    News::Progress(data) => b.flint_plugin_events().call_on_job_progress(s, job, &name, data),
                    News::End(end) => b.flint_plugin_events().call_on_job_done(s, job, &name, end.as_ref().map(Vec::as_slice).map_err(String::as_str)),
                });
                if told.is_none() {
                    break;
                }
            }
            // What its sockets have to say, no more than was waiting for it.
            let mut left = BTreeMap::new();
            while !p.failed && !p.store.data().sockets.is_empty() {
                let Some((socket, news)) = p.store.data_mut().sockets.next(&mut left) else { break };
                let event = match news {
                    sockets::News::Open => SocketEvent::Open,
                    sockets::News::Word(sockets::Word::Text(t)) => SocketEvent::Message(SocketMessage::Text(t)),
                    sockets::News::Word(sockets::Word::Data(d)) => SocketEvent::Message(SocketMessage::Data(d)),
                    sockets::News::Closed(code, reason) => SocketEvent::Closed(SocketEnd { code, reason }),
                };
                call(p, host, For::Other("on_socket"), None, |b, s| b.flint_plugin_events().call_on_socket(s, socket, &event));
            }
            // And its TCP lines.
            let mut left = BTreeMap::new();
            while !p.failed && !p.store.data().lines.is_empty() {
                let Some((line, news)) = p.store.data_mut().lines.next(&mut left) else { break };
                let event = match news {
                    tcp::News::Open => TcpEvent::Open,
                    tcp::News::Caller(port, from) => TcpEvent::Caller(TcpCaller { port, address: from.ip().to_string() }),
                    tcp::News::Data(data) => TcpEvent::Data(data),
                    tcp::News::Closed(why) => TcpEvent::Closed(why),
                };
                call(p, host, For::Other("on_tcp"), None, |b, s| b.flint_plugin_events().call_on_tcp(s, line, &event));
            }
            if p.failed {
                p.store.data_mut().sockets = Default::default();
                p.store.data_mut().lines = Default::default();
                continue;
            }
            let due: Vec<u32> = {
                let st = p.store.data_mut();
                let mut due = Vec::new();
                st.timers.retain_mut(|t| {
                    if t.due > now {
                        return true;
                    }
                    due.push(t.id);
                    t.due = now + t.period as u64;
                    t.period > 0
                });
                due.extend(st.alarms.due(crate::wall::secs()));
                due
            };
            for task in due {
                if call(p, host, For::Other("on_timer"), None, |b, s| b.flint_plugin_events().call_on_timer(s, task)).is_none() {
                    break;
                }
            }
            p.store.data_mut().save_storage(false);
        }
    }
}

enum Answer {
    Unhandled,
    Go,
    Stop,
}

/// What a plugin says to a number.
fn amount_said(o: &AmountOutcome) -> Heard<u32> {
    match o {
        AmountOutcome::Unhandled => Heard::Unhandled,
        AmountOutcome::Allow => Heard::Allow,
        AmountOutcome::Cancel => Heard::Cancel,
        AmountOutcome::Change(n) => Heard::Change(*n),
    }
}

/// What one plugin says to `Runtime::say`.
enum Heard<T> {
    Unhandled,
    Allow,
    Cancel,
    Change(T),
}

fn answer(o: impl Into<Told>) -> Answer {
    if o.into() == Told::Unhandled { Answer::Unhandled } else { Answer::Go }
}

/// The API's `heard`, which `Heard` here is not.
use super::Heard as Told;

/// Some events could be called off once, or look as if they could: that a plugin cancels one it is
/// only told of does nothing.
impl From<Outcome> for Told {
    fn from(o: Outcome) -> Told {
        if o == Outcome::Unhandled { Told::Unhandled } else { Told::Heard }
    }
}

/// A cancellable event: the first plugin to cancel stops it.
fn cancel(o: Outcome, ok: &mut bool) -> Answer {
    match o {
        Outcome::Unhandled => Answer::Unhandled,
        Outcome::Allow => Answer::Go,
        Outcome::Cancel => {
            *ok = false;
            Answer::Stop
        }
    }
}

/// One call into a plugin, with the simulation lent to it. A trap disables the plugin.
fn call<R>(
    p: &mut Loaded,
    host: &mut (dyn Host + 'static),
    what: For,
    used: Option<Used>,
    f: impl FnOnce(&Bindings, &mut Store<State>) -> wasmtime::Result<R>,
) -> Option<R> {
    if p.failed {
        return None;
    }
    let began = Instant::now();
    {
        let st = p.store.data_mut();
        st.host.set(host);
        st.used = used;
        st.call_starts(began);
        st.others = Duration::ZERO;
    }
    if let Some(l) = &mut p.store.data_mut().look {
        l.begins();
    }
    p.store.set_epoch_deadline(1);
    let before = super::odd::begins();
    let asked = own_names::asks(p.store.data().whose);
    let r = f(&p.bindings, &mut p.store);
    own_names::asks(asked);
    let st = p.store.data_mut();
    super::odd::ends(before, &mut st.odd, &st.id);
    st.host.get().has_looked();
    st.host.clear();
    st.used = None;
    let [again, no_more] = std::mem::take(&mut st.hears);
    p.wanted = p.wanted.without(no_more).and(again);
    if let Some(db) = &mut st.db
        && db.end_call()
    {
        log::warn!("plugin {}: a database transaction was still open when its event returned; it was rolled back (said once)", st.id);
    }
    if what != For::Itself {
        let took = began.elapsed().saturating_sub(st.others);
        if let Some(l) = &mut st.look {
            l.ends(what, took);
        }
        p.times.add(what, took);
        if let Some(hitch) = p.times.hitch(&p.info.id, what, took) {
            log::warn!("{hitch}");
        }
    }
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            let (why, short) = why_it_stopped(p.store.data(), &e);
            log::error!("plugin {} stopped and is now disabled: {why}", p.info.id);
            p.failed = true;
            p.store.data_mut().jobs.stop_all();
            p.why = Some(format!("it stopped: {short}"));
            p.store.data_mut().commands_dirty = true;
            None
        }
    }
}

/// How many times longer than anything else a plugin's `enable` may take: it may have files to
/// read and a database to make, on a slow disk.
const START: u32 = 5;

/// The processor time this thread has used so far, as well as the system knows it (Windows counts it
/// in steps of about 16 ms).
fn busy() -> Option<Duration> {
    #[cfg(unix)]
    {
        let mut t: libc::timespec = unsafe { std::mem::zeroed() };
        // SAFETY: it only fills in `t`.
        (unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) } == 0).then(|| Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn GetThreadTimes(thread: isize, made: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        }
        let [mut made, mut ended, mut kernel, mut user] = [0; 4];
        // SAFETY: it only fills in the four times, in steps of 100 ns.
        let told = unsafe { GetThreadTimes(GetCurrentThread(), &mut made, &mut ended, &mut kernel, &mut user) } != 0;
        told.then(|| Duration::from_nanos((kernel + user) * 100))
    }
    #[cfg(not(any(unix, windows)))]
    None
}

/// How many times as long as a plugin itself the server, other plugins and a machine that is busy
/// with something else may keep it in one call.
const PATIENCE: u32 = 20;

/// Have the plugin in `store` stopped when its time is up, unless others took it to answer, or
/// commands to run: `call_started` has moved on by that. The clock decides, since epochs come late on
/// a busy machine.
fn keep_time(store: &mut Store<State>) {
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(|mut s| {
        closely::stopped(&mut s);
        let left = s.data_mut().time_left();
        let st = s.data();
        Ok(match &st.job {
            _ if left.is_zero() => UpdateDeadline::Interrupt,
            Some((line, _)) if line.stopped() => UpdateDeadline::Interrupt,
            Some(_) => UpdateDeadline::Continue(1),
            None if st.look.is_some() => UpdateDeadline::Continue(1),
            None => UpdateDeadline::Continue((left.as_millis() as u64).div_ceil(EPOCH_MS).max(1)),
        })
    });
}

/// Who a plugin is, its code linked to what the server offers, and the version of the plugin API
/// it was built for when that is an older one.
fn identify(engine: &Engine, linker: &Linker<State>, component: &Component, s: &Settings, script: Option<Arc<Script>>) -> Result<(Code, PluginInfo, Option<String>), String> {
    let max_memory = (s.max_memory_mb.max(1) as usize) << 20;
    let versions = api_versions(component, engine);
    if versions.is_empty() {
        return Err("not a Flint plugin (it does not use the flint:plugin API)".into());
    }
    let older = older::built_for(&versions, API_VERSION)?;
    let pre = linker.instantiate_pre(component).map_err(|e| format!("cannot be linked: {e}"))?;
    let pre = bindings::PluginPre::new(pre).map_err(|e| format!("does not export what a plugin must: {e}"))?;
    // A first instance with no data folder says who the plugin is.
    let mut probe = Store::new(engine, State::new("?", WasiCtx::builder().build(), max_memory));
    probe.data_mut().script = script.clone();
    probe.limiter(|s| &mut s.limits);
    probe.data_mut().timeout = script.as_ref().map_or(Duration::from_millis(s.timeout_ms.max(1) as u64), |_| scripts::FIRST_LOOK);
    let began = Instant::now();
    probe.data_mut().call_starts(began);
    keep_time(&mut probe);
    let b = pre.instantiate(&mut probe).map_err(|e| format!("failed to start: {e}"))?;
    let why = |e| match script.as_ref().and_then(|s| s.failure()) {
        Some(why) => why,
        None => format!("failed to say who it is: {}", in_short(&e, &trapped(&e))),
    };
    let info = b.call_info(&mut probe).map_err(why)?;
    drop(probe);
    if let Some(s) = &script {
        log::debug!("script {}: read in {:.1} ms", s.id, began.elapsed().as_secs_f64() * 1000.0);
    }
    if let Some(s) = script.as_ref().filter(|s| s.id != info.id) {
        return Err(format!("a script's id is the name of its file, {}. It calls itself {}: give the file that name, or leave out the id", s.id, info.id));
    }
    if !valid_name(&info.id) {
        return Err(format!("its id \"{}\" must be lowercase letters, digits, - and _", info.id));
    }
    super::config::check(&info.settings)?;
    Ok((Code { pre, script }, info, older))
}

/// A plugin with its data folder, ready to be called.
fn instantiate(engine: &Engine, code: &Code, info: &PluginInfo, file: &str, s: &Settings, pool: &Arc<Pool>) -> Result<Loaded, String> {
    let maker = Maker {
        engine: engine.clone(),
        code: code.clone(),
        info: info.clone(),
        folder: s.folder.clone(),
        config: Arc::new(Config::open(info, &s.folder)),
        max_memory: (s.max_memory_mb.max(1) as usize) << 20,
        database_max_mb: s.database_max_mb.max(1),
        job_time: Duration::from_secs(s.job_seconds.max(1) as u64),
        away: Mutex::default(),
    };
    let mut state = maker.state()?;
    state.load_storage(s.folder.join(&info.id).join("storage.json"));
    state.timeout = Duration::from_millis(s.timeout_ms.max(1) as u64);
    state.net_policy = s.network.clone();
    let maker = Arc::new(maker);
    state.pool = Some((pool.clone(), maker.clone()));
    let (made, memories) = memories::of(|| maker.make(state));
    let (store, bindings) = made?;
    Ok(Loaded { info: info.clone(), file: file.to_string(), modified: None, older: None, wants: None, impact: None, why: None, off: false, store, memories, bindings, wanted: Evs::ALL, enabled: false, failed: false, failure_told: false, land: None, times: Times::default(), start_took: None })
}

impl Maker {
    /// The sandbox of an instance: the plugin's own folder, and its database.
    fn state(&self) -> Result<State, String> {
        let data = self.folder.join(&self.info.id);
        // (A pack for Java's game keeps nothing, so it needs no folder.)
        let folder = !self.code.script.as_ref().is_some_and(|s| s.is_pack());
        let mut wasi = WasiCtx::builder();
        let errors = Prints::errors(&self.info.id);
        wasi.stdout(Prints::output(&self.info.id)).stderr(errors.clone()).allow_blocking_current_thread(true).wall_clock(OnTheWall);
        // (For languages that tidy up memory themselves, which have to know when it is time: plugin-sdk/csharp/runner.)
        wasi.env("FLINT_MAX_MEMORY", self.max_memory.to_string());
        if folder {
            std::fs::create_dir_all(&data).map_err(|e| format!("cannot make its folder {}: {e}", data.display()))?;
            wasi.preopened_dir(&data, "/", FsPerms::ReadWrite).map_err(|e| format!("cannot open its folder {}: {e}", data.display()))?;
        }
        let mut state = State::new(&self.info.id, wasi.build(), self.max_memory);
        state.script = self.code.script.clone();
        state.errors = Some(errors);
        // Outside the plugin's own folder: the plugin can put any bytes into that one.
        state.db_file = Some(db::file(&self.folder, &self.info.id));
        state.db_max_mb = self.database_max_mb;
        state.config = Some(self.config.clone());
        Ok(state)
    }

    fn make(&self, state: State) -> Result<(Store<State>, Bindings), String> {
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        keep_time(&mut store);
        let bindings = self.code.pre.instantiate(&mut store).map_err(|e| format!("failed to start: {e}"))?;
        Ok((store, bindings))
    }

    /// Do a job, on a thread that has nothing to do with the game.
    fn job(&self, state: State, name: &str, input: &[u8]) -> Result<Vec<u8>, String> {
        let started = Instant::now();
        let (mut store, bindings) = self.make(state)?;
        let end = alone(&mut store, |s| bindings.flint_plugin_events().call_run_job(s, name, input));
        self.away.lock().add(For::Other("run_job"), started.elapsed());
        let st = store.data();
        log::debug!("plugin {}: job {name} took {:.1} ms", self.info.id, started.elapsed().as_secs_f64() * 1000.0);
        match end {
            Ok(JobEnd::Done(d)) if d.len() > jobs::DATA_MAX => Err(format!("what came out of it is bigger than {} MiB", jobs::DATA_MAX >> 20)),
            Ok(JobEnd::Done(d)) => Ok(d),
            Ok(JobEnd::Failed(why)) => Err(why),
            Ok(JobEnd::Unhandled) => Err(format!("the plugin has no job \"{name}\"")),
            Err(_) if st.job.as_ref().is_some_and(|j| j.0.stopped()) => Err("it was stopped".into()),
            Err(e) => {
                let (why, short) = why_it_stopped(st, &e);
                log::error!("plugin {}: its job {name} stopped: {why}", self.info.id);
                Err(short)
            }
        }
    }
}

/// Why a plugin did not come to the end of a call, for the log, and in one line.
fn why_it_stopped(s: &State, e: &wasmtime::Error) -> (String, String) {
    let why = trapped(e);
    let by_itself = matches!(e.downcast_ref::<wasmtime::Trap>(), Some(wasmtime::Trap::UnreachableCodeReached));
    match s.errors.as_ref().and_then(|p| p.why_it_broke()).filter(|_| by_itself) {
        // (Where the engine of a script was as it gave up says nothing.)
        Some((short, Some(places))) => (format!("{short}{places}"), short),
        Some((short, None)) => (why, short),
        None => {
            let short = in_short(e, &why);
            (why, short)
        }
    }
}

/// Why a call into a plugin did not end well.
fn trapped(e: &wasmtime::Error) -> String {
    let mut why = if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::Interrupt) {
        "it ran for too long".to_string()
    } else if e.is::<java::Full>() || e.is::<wasmtime::GcHeapOutOfMemory<()>>() {
        java::Full.to_string()
    } else {
        return format!("{e:?}");
    };
    // (The first few say it: an endless recursion has thousands.)
    java::methods(e).iter().take(8).for_each(|m| why += &format!("\n    at {m}"));
    why
}

/// The same in one line: what it was, without where.
fn in_short(e: &wasmtime::Error, why: &str) -> String {
    let first = why.lines().next().unwrap_or_default();
    if first.starts_with("error while executing") { e.root_cause().to_string() } else { first.to_string() }
}

impl State {
    fn host(&mut self) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_look();
        h
    }

    /// The same for what has to do with players and the server only, not with what is in a world.
    fn lightly(&mut self) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_ask();
        h
    }

    /// From now on it wants to hear of an event, whatever it answered before, or does not.
    fn hears_again(&mut self, ev: Ev, hears: bool) {
        let [again, no_more] = &mut self.hears;
        again.set(ev, hears);
        no_more.set(ev, !hears);
    }

    /// With one player only.
    fn meeting(&mut self, player: i32) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_meet(player);
        h
    }

    /// With the blocks at a place only.
    fn seeing(&mut self, d: Dimension, x: i32, z: i32) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_see(d, x, z);
        h
    }

    /// With one entity only.
    fn touching(&mut self, entity: i32) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_touch(entity);
        h
    }

    /// With two entities only, or with one if there is no other.
    fn touching_both(&mut self, entity: i32, other: Option<i32>) -> &mut dyn Host {
        let Some(other) = other else { return self.touching(entity) };
        let h = self.host.get();
        h.about_to_touch_both(entity, other);
        h
    }

    /// With what is up to `far` blocks from a place only.
    fn around(&mut self, d: Dimension, [x, z]: [f64; 2], far: f64) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_look_around(d, [x - far, z - far], [x + far, z + far]);
        h
    }

    /// With all that has to do with one block.
    fn beside(&mut self, pos: BlockPos) -> &mut dyn Host {
        self.around(pos.dimension, [pos.x as f64, pos.z as f64], 1.0)
    }

    /// The same to change the block. What comes of it at once goes no farther than what a player's
    /// click does.
    fn changing(&mut self, pos: BlockPos) -> &mut dyn Host {
        self.around(pos.dimension, [pos.x as f64, pos.z as f64], 48.0)
    }

    /// The same for all blocks between two places (x and z).
    fn changing_between(&mut self, d: Dimension, [x0, z0]: [f64; 2], [x1, z1]: [f64; 2]) -> &mut dyn Host {
        let h = self.host.get();
        h.about_to_look_around(d, [x0 - 48.0, z0 - 48.0], [x1 + 48.0, z1 + 48.0]);
        h
    }

    /// With what a plugin's data is kept on.
    fn keeping(&mut self, on: DataHolder) -> &mut dyn Host {
        match on {
            DataHolder::Block(pos) => self.beside(pos),
            DataHolder::Entity(id) => self.touching(id),
            DataHolder::Structure(pos) => self.touching(pos.structure),
        }
    }

    /// With all who are up to `far` blocks from a place, or with some players only.
    fn telling(&mut self, at: Location, far: f64, only: Option<&[i32]>) -> &mut dyn Host {
        let h = self.host.get();
        match only {
            Some(players) => players.iter().for_each(|&p| h.about_to_meet(p)),
            None => h.about_to_tell(at.dimension, [at.x - far, at.z - far], [at.x + far, at.z + far]),
        }
        h
    }

    fn show_particles(&mut self, shown: super::Particles, only: Option<Vec<i32>>) -> Result<(), Error> {
        let super::Particles { at, spread, speed, far, .. } = shown;
        a_place(at)?;
        a_number(speed)?;
        a_way(spread)?;
        let count = shown.count.min(if far { MOST_FROM_AFAR } else { 10_000 });
        let only = only.as_deref();
        Ok(self.telling(at, if far { 512.0 } else { 32.0 }, only).spawn_particle(super::Particles { count, ..shown }, only)?)
    }

    /// With nothing that is in the game: what kinds of blocks there are and the like.
    fn knowing(&mut self) -> &mut dyn Host {
        self.host.get()
    }

    /// The plugin did something that ends when it stops, or took it back.
    fn did(&mut self, what: Deed, done: bool) {
        let host = self.host.get();
        host.did(&self.id, what, done);
    }

    /// Blocks that the plugin shows a player, or no longer does.
    fn shows(&mut self, player: i32, blocks: &[ShownBlock]) {
        for b in blocks {
            self.did(Deed::Block(player, crate::game::game_dim(b.pos.dimension), [b.pos.x, b.pos.y, b.pos.z]), b.block.is_some());
        }
    }

    /// A model somebody is to wear, if it is one of this plugin's and can lie like that.
    fn worn_model(&self, w: WornModel) -> Result<WornModel, String> {
        use crate::game::on_body::{FARTHEST, SIZES};
        let model = if w.model.contains(':') { w.model } else { format!("{}:{}", self.id, w.model) };
        if model.split_once(':').is_none_or(|(ns, _)| ns != self.id) {
            return Err(format!("{model} is not a model of this plugin's own"));
        }
        if super::content::get().is_none_or(|c| c.model(&model).is_none()) {
            return Err(format!("unknown model {model}"));
        }
        if ![w.offset.x, w.offset.y, w.offset.z].iter().all(|v| v.abs() <= FARTHEST as f64) {
            return Err(format!("a worn model can be at most {FARTHEST} blocks from its place each way"));
        }
        if !w.pose.x.is_finite() || !w.pose.y.is_finite() || !SIZES.contains(&w.scale) {
            return Err(format!("the pose must be numbers, and the scale {} to {}", SIZES.start(), SIZES.end()));
        }
        Ok(WornModel { model, ..w })
    }

    /// The whole name of a bonus of this plugin's.
    fn bonus_id(&self, id: &str) -> Result<String, String> {
        let whole = super::arts::own_id(&self.id, id);
        match whole.strip_prefix(&*self.id).and_then(|rest| rest.strip_prefix(':')) {
            Some(name) if !name.is_empty() && name.len() <= 100 && crate::game::codec::is_id(&whole) => Ok(whole),
            Some(_) => Err(format!("\"{id}\" is no name for a bonus: up to 100 of a to z, 0 to 9, _ - . and /, such as \"grip\"")),
            None => Err(format!("the bonus {id} is not this plugin's: its bonuses are called {}:<name>, or just <name>", self.id)),
        }
    }

    /// An error in a job, for what only the plugin itself can do.
    fn not_in_a_job(&self) -> Result<(), String> {
        match (&self.job, self.land) {
            (Some(_), _) => Err("a job cannot do that: have the plugin do it when the job is done".into()),
            (_, true) => Err("the plugin cannot do that while it makes land".into()),
            _ => Ok(()),
        }
    }

    /// An error when a player has left.
    fn here(&mut self, player: i32) -> Result<(), Error> {
        if self.meeting(player).is_here(player) { Ok(()) } else { Err(Error::gone(fails::NO_PLAYER)) }
    }

    /// The same of an entity that is gone, or a player.
    fn there(&mut self, entity: i32) -> Result<(), Error> {
        if self.touching(entity).is_there(entity) { Ok(()) } else { Err(Error::gone(fails::NO_ENTITY)) }
    }

    /// Whether the plugin may do this: an error when the owner forbids it.
    fn may(&mut self, power: Power) -> Result<(), Error> {
        // (The owner is told of what a script names, so that is all that it may.)
        if self.script.as_ref().is_some_and(|s| s.asks().wants.is_some_and(|w| !w.has(power))) {
            if self.refused.add(power) {
                log::warn!("plugin {} wants to {}, but nowhere names a call for that: write it out, as in server.kick(...)", self.id, power.said());
            }
            return Err(Error::not_allowed("a script has to name what it calls, as in server.kick(...)".into()));
        }
        if !self.forbidden.has(power) {
            self.done.add(power);
            return Ok(());
        }
        let (id, name) = (&self.id, power.name());
        if self.refused.add(power) {
            log::warn!("plugin {id} wants to {}, which it may not (/plugins allow {id} {name})", power.said());
        }
        Err(Error::not_allowed(format!("the owner of this server does not let {id} {}", power.said())))
    }

    /// The full name of a sound. What cannot be one is nothing to play or to stop, and a Java
    /// client that is told such a name leaves the server.
    fn sound_name(&mut self, sound: &str) -> Option<String> {
        let sound = &*own_names::sound(sound);
        let name = crate::game::codec::identifier(sound).ok();
        let there = name.as_deref().is_some_and(|n| n.strip_prefix("minecraft:").is_none_or(|n| crate::game::wire::sound_id(n).is_some()));
        if !there && self.misnamed.len() < 32 && !self.misnamed.contains(sound) {
            self.misnamed.insert(sound.chars().take(100).collect());
            match &name {
                None => log::warn!("plugin {}: {sound:?} is not the name of a sound (small letters, digits and _ - . / only; said once)", self.id),
                // (It is played all the same: a player's own resource pack may have it.)
                Some(_) => log::warn!("plugin {}: {} (said once)", self.id, super::near::sound(sound)),
            }
        }
        name
    }

    /// `play-sound`, by this slider if one is said.
    fn sound_by(&mut self, category: Option<SoundCategory>, sound: String, at: Location, volume: f32, pitch: f32, only: Option<Vec<i32>>) -> Result<(), Error> {
        a_place(at)?;
        a_number(volume)?;
        a_number(pitch)?;
        // (Of a name that cannot be a sound's the log tells once.)
        let sound = self.sound_name(&sound).ok_or_else(|| format!("{sound} is not the name of a sound"))?;
        let only = only.as_deref();
        self.telling(at, 64.0 * 16.0, only).play_sound(category, &sound, at, volume.clamp(0.0, 64.0), pitch.clamp(0.0, 2.0), only);
        Ok(())
    }

    /// A sound to play as one can be played, if it can.
    fn playable(&mut self, s: PlayedSound) -> Option<PlayedSound> {
        let there = Location { dimension: Dimension::Overworld, x: s.at.x, y: s.at.y, z: s.at.z, yaw: 0.0, pitch: 0.0 };
        if !sane(there) || !s.volume.is_finite() || !s.pitch.is_finite() {
            return None;
        }
        Some(PlayedSound { sound: self.sound_name(&s.sound)?, volume: s.volume.clamp(0.0, 64.0), pitch: s.pitch.clamp(0.0, 2.0), ..s })
    }

    /// What a job may read, when this is one.
    /// A job has the time to wait for the game's words in a language, if they are on their way.
    fn await_words(&self, language: &str) {
        if let Some((line, _)) = &self.job {
            crate::vanilla::languages::wait(language, &|| line.stopped());
        }
    }

    fn reads(&self) -> Option<&dyn jobs::Reads> {
        self.job.as_ref().map(|(_, seen)| &*seen.reads)
    }

    /// Have the server do something that may take it longer than a plugin has: a command, a
    /// structure to build.
    fn build<R>(&mut self, work: impl FnOnce(&mut dyn Host) -> R) -> R {
        let began = Instant::now();
        let r = work(self.host());
        self.not_mine(began);
        r
    }

    /// The same for a command: many plugins count with one what is near a place.
    fn commanding<R>(&mut self, line: &str, work: impl FnOnce(&mut dyn Host) -> R) -> R {
        let began = Instant::now();
        let h = self.host.get();
        h.about_to_run(line);
        let r = work(h);
        self.not_mine(began);
        r
    }

    /// The same for looking at what is between two blocks and nothing else.
    fn looking_between<R>(&mut self, a: BlockPos, b: BlockPos, work: impl FnOnce(&mut dyn Host) -> R) -> R {
        let began = Instant::now();
        let h = self.host.get();
        h.about_to_look_around(a.dimension, [a.x.min(b.x) as f64, a.z.min(b.z) as f64], [a.x.max(b.x) as f64, a.z.max(b.z) as f64]);
        let r = work(h);
        self.not_mine(began);
        r
    }

    /// Work that needs nothing of the world, so that a job can have it done too.
    fn away_from_the_world<R>(&mut self, work: impl FnOnce() -> R) -> R {
        let began = Instant::now();
        let r = work();
        self.not_mine(began);
        r
    }

    /// The time since `began` does not count towards how long this call may take, within reason:
    /// a plugin that has the server work without end is stopped too.
    fn not_mine(&mut self, began: Instant) {
        self.let_off(began.elapsed());
    }

    fn call_starts(&mut self, now: Instant) {
        self.call_started = now;
        self.busy_then = None;
        self.let_off = Duration::ZERO;
    }

    /// How much longer the call may take. A machine that stands still, or has too much else to
    /// do, is not the plugin's fault either: once the clock says that the time is up, only what this
    /// thread has really worked counts.
    fn time_left(&mut self) -> Duration {
        let took = self.call_started.elapsed();
        if let Some(now) = busy() {
            // (Asked at the first beat of the clock, not at the start: most calls are over before
            // that, and to ask takes as long as some of them.)
            let then = *self.busy_then.get_or_insert_with(|| now.saturating_sub(took.min(Duration::from_millis(EPOCH_MS))));
            if took >= self.timeout {
                self.let_off(took.saturating_sub(now.saturating_sub(then)));
            }
        }
        self.timeout.saturating_sub(self.call_started.elapsed())
    }

    fn let_off(&mut self, took: Duration) {
        let took = took.min((self.timeout * PATIENCE).saturating_sub(self.let_off));
        self.let_off += took;
        self.call_started += took;
    }

    /// A permission this plugin may declare: well formed, and under its own id.
    fn own_node(&self, node: &str) -> Result<(), String> {
        if !super::perms::valid_node(node) || !node.starts_with(&format!("{}.", self.id)) {
            // (`shop.sell` of a plugin whose file is called my-shop.)
            let own = format!("{}.{}", self.id, node.split_once('.').map_or(node, |(_, rest)| rest));
            let meant = if super::perms::valid_node(&own) { format!(": did you mean \"{own}\"?") } else { ".".to_string() };
            return Err(format!("\"{node}\" is not a permission of this plugin{meant} It starts with \"{}.\", as its file is called, then lowercase letters, digits, - and _ between dots", self.id));
        }
        Ok(())
    }

    /// Entity `id` shows one of this plugin's models (another plugin's are that plugin's).
    fn own_model(&mut self, id: i32) -> Result<(), String> {
        match self.touching(id).model_of(id) {
            Some(m) if m.split_once(':').is_some_and(|(ns, _)| ns == self.id) => Ok(()),
            Some(m) => Err(format!("{m} is not a model of this plugin's own")),
            None => Err(format!("entity {id} is not a model")),
        }
    }
}

/// Where a data pack keeps tags of a kind.
fn tag_folder(kind: TagKind) -> &'static str {
    match kind {
        TagKind::Block => "block",
        TagKind::Item => "item",
        TagKind::EntityType => "entity_type",
        TagKind::Fluid => "fluid",
        TagKind::Biome => "worldgen/biome",
        TagKind::DamageType => "damage_type",
        TagKind::Structure => "worldgen/structure",
    }
}

/// The event a plugin means.
fn event_named(event: &str) -> Result<Ev, String> {
    super::times::event(event).ok_or_else(|| format!("there is no event {event} that a plugin can stop hearing of"))
}

/// The server functions a plugin calls (its imports).
impl server::Host for State {
    fn log(&mut self, level: LogLevel, message: String) {
        let level = match level {
            LogLevel::Trace => log::Level::Trace,
            LogLevel::Debug => log::Level::Debug,
            LogLevel::Info => log::Level::Info,
            LogLevel::Warn => log::Level::Warn,
            LogLevel::Error => match self.repeats.told(message, Instant::now()) {
                Some(line) => return log::error!("[{}] {line}", self.id),
                None => return,
            },
        };
        log::log!(level, "[{}] {message}", self.id);
    }

    fn online_players(&mut self) -> Vec<Player> {
        self.lightly().players()
    }

    fn get_player(&mut self, id: i32) -> Option<Player> {
        self.meeting(id).player(id)
    }

    fn find_player(&mut self, name: String) -> Option<Player> {
        self.host().find_player(&name)
    }

    fn player_language(&mut self, player: i32) -> String {
        self.host().player_language(player)
    }

    fn client(&mut self, player: i32) -> Option<PlayerClient> {
        self.meeting(player).client(player)
    }

    fn idle_time(&mut self, player: i32) -> u32 {
        self.meeting(player).idle_time(player)
    }

    fn translate(&mut self, key: String, args: Vec<String>, language: String) -> Option<String> {
        let language = crate::vanilla::languages::named(&language);
        self.await_words(&language);
        super::languages::translate(&self.texts, &key, args, &language)
    }

    fn name_of(&mut self, what: Named, id: String, language: String) -> String {
        let language = crate::vanilla::languages::named(&language);
        self.await_words(&language);
        match self.reads() {
            Some(r) => r.name_of(what, &id, &language),
            None => self.lightly().name_of(what, &id, &language),
        }
    }

    fn stack_name(&mut self, item: ItemStack, language: String) -> String {
        let language = crate::vanilla::languages::named(&language);
        self.await_words(&language);
        match self.reads() {
            Some(r) => r.stack_name(&item, &language),
            None => self.lightly().stack_name(&item, &language),
        }
    }

    fn get_known_player(&mut self, who: String) -> Option<KnownPlayer> {
        self.host().known_player(&who)
    }

    fn known_players(&mut self) -> Vec<KnownPlayer> {
        self.host().known_players()
    }

    fn bans(&mut self) -> Vec<Ban> {
        self.host().bans()
    }

    fn get_ban(&mut self, who: String) -> Option<Ban> {
        self.host().get_ban(&who)
    }

    fn add_ban(&mut self, who: String, reason: Option<String>, seconds: Option<u64>, source: Option<String>) -> Result<Ban, Error> {
        self.may(Power::Bans)?;
        let source = source.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| self.id.clone());
        Ok(self.host().add_ban(&who, reason, seconds, source)?)
    }

    fn lift_ban(&mut self, who: String) -> bool {
        self.may(Power::Bans).is_ok() && self.host().lift_ban(&who)
    }

    fn allow_list(&mut self) -> Vec<KnownPlayer> {
        self.host().allow_list()
    }

    fn set_allowed(&mut self, who: String, allowed: bool) -> Result<bool, Error> {
        self.may(Power::Bans)?;
        Ok(self.host().set_allowed(&who, allowed)?)
    }

    fn operators(&mut self) -> Vec<Operator> {
        self.host().operators()
    }

    fn set_operator(&mut self, who: String, level: u8) -> Result<(), Error> {
        self.may(Power::Operators)?;
        Ok(self.host().set_operator(&who, level)?)
    }

    fn player_address(&mut self, player: i32) -> Option<String> {
        self.may(Power::Addresses).ok()?;
        self.host().player_address(player)
    }

    fn server_setting(&mut self, name: String) -> Option<String> {
        self.lightly().server_setting(&name)
    }

    fn set_server_setting(&mut self, name: String, value: String) -> Result<(), Error> {
        self.may(Power::Settings)?;
        let plugin = self.id.clone();
        Ok(self.host().set_server_setting(&plugin, &name, &value)?)
    }

    fn get_setting(&mut self, name: String) -> Option<SettingValue> {
        self.config.as_ref()?.get(&name)
    }

    fn set_setting(&mut self, name: String, value: SettingValue) -> Result<(), Error> {
        Ok(self.config.as_ref().ok_or("a plugin that says who it is has no settings yet")?.set(&name, value).map(|_| ())?)
    }

    fn get_away_player(&mut self, uuid: String) -> Option<AwayPlayer> {
        self.host().away_player(&uuid)
    }

    fn away_items(&mut self, uuid: String, items: PlayerItems) -> Result<Vec<Option<ItemStack>>, Error> {
        self.may(Power::Away)?;
        Ok(self.host().away_items(&uuid, items)?)
    }

    fn set_away_slot(&mut self, uuid: String, items: PlayerItems, slot: u8, item: Option<ItemStack>) -> Result<(), Error> {
        self.may(Power::Away)?;
        Ok(self.host().set_away_slot(&uuid, items, slot, item.as_ref())?)
    }

    fn open_away_items(&mut self, viewer: i32, uuid: String, items: PlayerItems, can_change: bool) -> Result<(), Error> {
        self.may(Power::Away)?;
        self.host().open_away_items(viewer, &uuid, items, can_change)?;
        self.did(Deed::Screen(viewer), true);
        Ok(())
    }

    fn move_away_player(&mut self, uuid: String, to: Location) -> Result<(), Error> {
        self.may(Power::Away)?;
        Ok(self.host().move_away_player(&uuid, to)?)
    }

    fn broadcast(&mut self, message: String) {
        super::odd::in_texts("broadcast", [&*message]);
        self.lightly().broadcast(&message)
    }

    fn send_message(&mut self, player: i32, message: String) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("send-message", [&*message]);
        self.meeting(player).send_message(player, &message);
        Ok(())
    }

    fn send_parts(&mut self, player: i32, parts: Vec<MessagePart>) -> Result<(), Error> {
        super::words::check(&parts)?;
        Ok(self.meeting(player).send_parts(player, &parts)?)
    }

    fn broadcast_parts(&mut self, parts: Vec<MessagePart>) -> Result<(), Error> {
        super::words::check(&parts)?;
        self.lightly().broadcast_parts(&parts);
        Ok(())
    }

    fn send_action_bar(&mut self, player: i32, message: String) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("send-action-bar", [&*message]);
        self.meeting(player).send_action_bar(player, &message);
        Ok(())
    }

    fn send_title(&mut self, player: i32, title: String, subtitle: String, fade_in: u32, stay: u32, fade_out: u32) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("send-title", [&*title, &*subtitle]);
        self.meeting(player).send_title(player, &title, &subtitle, [fade_in, stay, fade_out]);
        Ok(())
    }

    fn reply(&mut self, message: String) {
        super::odd::in_texts("reply", [&*message]);
        if let Some(to) = self.used.as_ref().map(|u| u.sender.clone()) {
            self.lightly().reply(&to, &message);
        }
    }

    fn transfer(&mut self, player: i32, host: String, port: u16) -> bool {
        let host = host.trim();
        !host.is_empty() && host.len() <= 255 && self.may(Power::Transfers).is_ok() && self.host().transfer(player, host, port)
    }

    fn kick(&mut self, player: i32, reason: String) -> Result<(), Error> {
        self.may(Power::Bans)?;
        self.here(player)?;
        self.host().kick(player, &reason);
        Ok(())
    }

    fn get_server_info(&mut self) -> ServerInfo {
        match &self.job {
            Some((_, seen)) => seen.info.clone(),
            None => self.lightly().server_info(),
        }
    }

    fn dimensions(&mut self) -> Vec<DimensionInfo> {
        match &self.job {
            Some((_, seen)) => seen.dimensions.clone(),
            None => self.lightly().dimensions(),
        }
    }

    fn create_world(&mut self, world: NewWorld) -> Result<Dimension, Error> {
        self.may(Power::Worlds)?;
        let id = self.id.clone();
        Ok(self.host().create_world(&id, &world)?)
    }

    fn remove_world(&mut self, world: Dimension) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.host().remove_world(&id, world)?)
    }

    fn hold_chunks(&mut self, chunks: Vec<ChunkPos>) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.host().hold_chunks(&id, &chunks)?)
    }

    fn release_chunks(&mut self, chunks: Vec<ChunkPos>) {
        let id = self.id.clone();
        self.host().release_chunks(&id, &chunks)
    }

    fn renew_land(&mut self, from: BlockPos, to: BlockPos, entities: bool) -> Result<u32, Error> {
        let id = self.id.clone();
        Ok(self.lightly().renew_land(&id, from, to, entities)?)
    }

    fn follow_blocks(&mut self, kinds: Vec<String>, turns: bool) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.host().follow_blocks(&id, &kinds, turns)?)
    }

    fn hear_changes(&mut self, rules: Vec<ChangeRule>) -> Result<(), Error> {
        self.not_in_a_job()?;
        self.changes = Some(Arc::new(changes::Rules::read(rules)?));
        // (It wants the event again, whatever it answered before.)
        self.hears_again(Ev::BlockChange, true);
        Ok(())
    }

    fn plugins(&mut self) -> Vec<PluginInfo> {
        self.peers.as_ref().clone()
    }

    fn plugin_standings(&mut self) -> Vec<PluginStanding> {
        self.folder.0.clone()
    }

    fn plugin_problems(&mut self) -> Vec<String> {
        let here = |id: &str| self.folder.0.iter().any(|p| p.info.id == id);
        self.folder.1.iter().cloned().chain(super::missing_plugins(here)).collect()
    }

    fn player_by_uuid(&mut self, uuid: String) -> Option<Player> {
        self.lightly().player_by_uuid(&uuid)
    }

    fn teleport(&mut self, entity: i32, to: Location) -> Result<i32, Error> {
        a_place(to)?;
        let host = self.host.get();
        host.about_to_move(entity, to);
        Ok(host.teleport(entity, to)?)
    }

    fn set_game_mode(&mut self, player: i32, mode: GameMode) -> Result<(), Error> {
        self.here(player)?;
        self.host().set_game_mode(player, mode);
        Ok(())
    }

    fn set_health(&mut self, entity: i32, health: f32) -> Result<(), Error> {
        a_number(health)?;
        self.there(entity)?;
        self.touching(entity).set_health(entity, health);
        Ok(())
    }

    fn set_flight(&mut self, player: i32, flight: Flight) -> Result<(), Error> {
        self.here(player)?;
        let speed = if flight.speed.is_finite() { flight.speed.clamp(0.0, 10.0) } else { 1.0 };
        self.host().set_flight(player, Flight { speed, ..flight });
        self.did(Deed::Flight(player), true);
        Ok(())
    }

    fn get_flight(&mut self, player: i32) -> Option<Flight> {
        self.meeting(player).flight(player)
    }

    fn hold_still(&mut self, player: i32, still: bool) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.host().hold_still(&plugin, player, still);
        Ok(())
    }

    fn hide_player(&mut self, player: i32, seen_by: Option<Viewers>) -> Result<(), Error> {
        self.here(player)?;
        self.host().hide_player(player, seen_by);
        self.did(Deed::Hidden(player), true);
        Ok(())
    }

    fn keep_out_of_view(&mut self, player: i32, of: Vec<String>) -> Result<(), Error> {
        let some = !of.is_empty();
        self.lightly().keep_out_of_view(player, of)?;
        self.did(Deed::OutOfView(player), some);
        Ok(())
    }

    fn out_of_view_of(&mut self, player: i32) -> Vec<String> {
        self.lightly().out_of_view_of(player)
    }

    fn show_player(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        self.host().show_player(player);
        self.did(Deed::Hidden(player), false);
        Ok(())
    }

    fn show_own_body(&mut self, player: i32, shown: bool) -> Result<(), Error> {
        self.here(player)?;
        self.host().show_own_body(player, shown);
        self.did(Deed::OwnBody(player), shown);
        Ok(())
    }

    fn set_fogs(&mut self, player: i32, fogs: Vec<String>) -> Result<(), Error> {
        if fogs.len() > MOST_FOGS {
            return Err(format!("{} fogs are more than the {MOST_FOGS} there can be", fogs.len()).into());
        }
        let fogs: Vec<String> = fogs.iter().map(|f| crate::data::start_files::full(f)).collect();
        if let Some(f) = fogs.iter().find(|f| !is_fog(f)) {
            return Err(format!("{f:?} is no identifier of a fog, such as minecraft:fog_ocean").into());
        }
        let plugin = self.id.clone();
        self.meeting(player).set_fogs(&plugin, player, fogs);
        Ok(())
    }

    fn set_compass(&mut self, player: i32, target: Option<BlockPos>) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).set_compass(player, target);
        self.did(Deed::Compass(player), target.is_some());
        Ok(())
    }

    fn set_view_distance(&mut self, player: i32, chunks: Option<u32>) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).set_view_distance(player, chunks.map(|c| c.clamp(2, 32)));
        self.did(Deed::View(player), chunks.is_some());
        Ok(())
    }

    fn set_unnoticed_by(&mut self, player: i32, by: Onlookers) -> Result<(), Error> {
        self.here(player)?;
        self.host().set_unnoticed_by(player, by);
        self.did(Deed::Unnoticed(player), by != Onlookers::empty());
        Ok(())
    }

    fn unnoticed_by(&mut self, player: i32) -> Onlookers {
        self.meeting(player).unnoticed_by(player)
    }

    fn show_blocks(&mut self, player: i32, blocks: Vec<ShownBlock>) -> Result<(), Error> {
        self.meeting(player).show_blocks(player, &blocks)?;
        self.shows(player, &blocks);
        Ok(())
    }

    fn show_blocks_now(&mut self, player: i32, blocks: Vec<ShownBlock>) -> Result<(), Error> {
        self.meeting(player).show_blocks_now(player, &blocks)?;
        self.shows(player, &blocks);
        Ok(())
    }

    fn show_lights(&mut self, player: i32, lights: Vec<ShownLight>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.lightly().show_lights(&plugin, player, lights)?)
    }

    fn draw(&mut self, player: i32, drawings: Vec<Drawing>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.meeting(player).draw(&plugin, player, &drawings)?)
    }

    fn erase(&mut self, player: i32, names: Option<Vec<String>>) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).erase(&plugin, player, names.as_deref());
        Ok(())
    }

    fn show_sea(&mut self, player: i32, chunks: Vec<ShownSea>) -> Result<(), Error> {
        self.lightly().show_sea(player, &chunks)?;
        // (Taking a sea back is no deed: the chunks it is still in are the rest of one.)
        if chunks.iter().any(|c| c.heights.iter().any(|h| *h != 0)) {
            self.did(Deed::Sea(player), true);
        }
        Ok(())
    }

    fn show_covered_sea(&mut self, player: i32, covers: Vec<String>, chunks: Vec<CoveredSea>) -> Result<(), Error> {
        self.lightly().show_covered_sea(player, &covers, &chunks)?;
        if chunks.iter().any(|c| c.sea.heights.iter().any(|h| *h != 0) || c.cover.iter().any(|n| *n != 0)) {
            self.did(Deed::Sea(player), true);
        }
        Ok(())
    }

    fn show_storm_leaves(&mut self, player: i32, chunks: Vec<ChunkPos>) -> Result<(), Error> {
        self.meeting(player).show_storm_leaves(player, &chunks)?;
        self.did(Deed::StormLeaves(player), !chunks.is_empty());
        Ok(())
    }

    fn show_real_blocks(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).show_real_blocks(player);
        Ok(())
    }

    fn set_seen_by(&mut self, entity: i32, players: Option<Vec<String>>) -> Result<(), Error> {
        Ok(self.touching(entity).set_seen_by(entity, players)?)
    }

    fn set_saved(&mut self, entity: i32, saved: bool) -> Result<(), Error> {
        self.touching(entity).set_saved(entity, saved)?;
        self.did(Deed::Entity(entity), !saved);
        Ok(())
    }

    fn entity_by_uuid(&mut self, uuid: String) -> Option<Entity> {
        let host = self.host.get();
        host.about_to_list();
        host.entity_by_uuid(&uuid)
    }

    fn seen_by(&mut self, entity: i32) -> Option<Vec<String>> {
        self.touching(entity).seen_by(entity)
    }

    fn can_see(&mut self, viewer: i32, player: i32) -> bool {
        self.meeting(viewer).can_see(viewer, player)
    }

    fn carried_over(&mut self, player: i32) -> bool {
        self.meeting(player).carried_over(player)
    }

    fn ping(&mut self, player: i32) -> Option<u32> {
        self.meeting(player).ping(player)
    }

    fn set_player_time(&mut self, player: i32, time: Option<PlayerTime>) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).set_player_time(player, time);
        self.did(Deed::Time(player), time.is_some());
        Ok(())
    }

    fn set_player_weather(&mut self, player: i32, weather: Option<Weather>) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).set_player_weather(player, weather);
        self.did(Deed::Weather(player), weather.is_some());
        Ok(())
    }

    fn set_player_clock(&mut self, player: i32, clock: String, time: Option<PlayerTime>) -> Result<(), Error> {
        use crate::game::{envattr, time::OVERWORLD};
        let n = envattr::clock_by_id(&clock).ok_or_else(|| format!("there is no clock {clock}"))?;
        if n == OVERWORLD {
            return Err("the time of day is `set-player-time`".into());
        }
        self.meeting(player).set_player_clock(player, n, time);
        self.did(Deed::Clock(player, n), time.is_some());
        Ok(())
    }

    fn set_weather_areas(&mut self, dimension: Dimension, areas: Option<Vec<WeatherArea>>) -> Result<(), Error> {
        if let Some(areas) = &areas {
            if areas.len() > 256 {
                return Err(format!("{} areas are too many: 256 at most", areas.len()).into());
            }
            let fine = |a: &WeatherArea| {
                let strength = 0.0..=1.0;
                a.x.is_finite() && a.z.is_finite() && a.radius >= 0.0 && a.radius.is_finite() && a.edge >= 0.0 && strength.contains(&a.rain) && strength.contains(&a.thunder)
            };
            if let Some(a) = areas.iter().find(|a| !fine(a)) {
                return Err(format!("not an area of weather: {a:?}").into());
            }
        }
        let plugin = self.id.clone();
        self.lightly().set_weather_areas(&plugin, dimension, areas);
        Ok(())
    }

    fn weather_at(&mut self, at: Location) -> SkyStrength {
        self.lightly().weather_at(at)
    }

    fn set_frozen_ticks(&mut self, entity: i32, ticks: u32) -> Result<(), Error> {
        self.there(entity)?;
        self.touching(entity).set_frozen_ticks(entity, ticks.min(72_000));
        Ok(())
    }

    fn set_list_name(&mut self, player: i32, name: Option<String>) -> Result<(), Error> {
        self.here(player)?;
        self.lightly().set_list_name(player, name.as_deref());
        self.did(Deed::ListName(player), name.is_some());
        Ok(())
    }

    fn set_list_order(&mut self, player: i32, order: i32) -> Result<(), Error> {
        self.here(player)?;
        self.lightly().set_list_order(player, order);
        self.did(Deed::ListOrder(player), order != 0);
        Ok(())
    }

    fn set_name_tag(&mut self, player: i32, tag: Option<NameTag>) -> Result<(), Error> {
        if let Some(t) = &tag {
            super::words::check_tag(t)?;
        }
        let some = tag.is_some();
        self.host().set_name_tag(player, tag)?;
        self.did(Deed::NameTag(player), some);
        Ok(())
    }

    fn name_tag(&mut self, player: i32) -> Option<NameTag> {
        self.meeting(player).name_tag(player)
    }

    fn set_server_list(&mut self, entry: Option<ServerList>) -> Result<(), Error> {
        let listing = entry.map(super::words::listing).transpose()?;
        let some = listing.is_some();
        self.host().set_server_list(listing);
        self.did(Deed::ServerList, some);
        Ok(())
    }

    fn objectives(&mut self) -> Vec<Objective> {
        self.host().objectives()
    }

    fn set_objective(&mut self, o: Objective) -> Result<(), Error> {
        super::words::check_board("an objective", &o.name, &[&o.display])?;
        Ok(self.host().set_objective(&o)?)
    }

    fn remove_objective(&mut self, name: String) -> bool {
        self.host().remove_objective(&name)
    }

    fn show_objective(&mut self, place: ScorePlace, objective: Option<String>) -> Result<(), Error> {
        Ok(self.host().show_objective(place, objective.as_deref())?)
    }

    fn score(&mut self, holder: String, objective: String) -> Option<i32> {
        self.lightly().score(&holder, &objective)
    }

    fn set_score(&mut self, holder: String, objective: String, value: i32) -> Result<(), Error> {
        super::words::check_holder(&holder)?;
        Ok(self.host().set_score(&holder, &objective, value, false).map(drop)?)
    }

    fn add_score(&mut self, holder: String, objective: String, by: i32) -> Result<i32, Error> {
        super::words::check_holder(&holder)?;
        Ok(self.host().set_score(&holder, &objective, by, true)?)
    }

    fn reset_score(&mut self, holder: String, objective: String) -> bool {
        self.host().reset_score(&holder, &objective)
    }

    fn scores(&mut self, objective: String) -> Vec<(String, i32)> {
        self.lightly().scores(&objective)
    }

    fn teams(&mut self) -> Vec<Team> {
        self.host().teams()
    }

    fn set_team(&mut self, t: Team) -> Result<(), Error> {
        super::words::check_board("a team", &t.name, &[&t.display, &t.prefix, &t.suffix])?;
        Ok(self.host().set_team(&t)?)
    }

    fn remove_team(&mut self, name: String) -> bool {
        self.host().remove_team(&name)
    }

    fn team_members(&mut self, name: String) -> Vec<String> {
        self.host().team_members(&name)
    }

    fn join_team(&mut self, holder: String, team: String) -> Result<(), Error> {
        super::words::check_holder(&holder)?;
        Ok(self.host().join_team(&holder, &team)?)
    }

    fn leave_team(&mut self, holder: String) -> bool {
        self.host().leave_team(&holder)
    }

    fn team_of(&mut self, holder: String) -> Option<String> {
        self.host().team_of(&holder)
    }

    fn open_workstation(&mut self, player: i32, station: Workstation) -> Result<(), Error> {
        self.host().open_workstation(player, station)?;
        self.did(Deed::Screen(player), true);
        Ok(())
    }

    fn open_inventory(&mut self, viewer: i32, owner: i32, items: PlayerItems, can_change: bool) -> Result<(), Error> {
        self.host().open_inventory(viewer, owner, items, can_change)?;
        self.did(Deed::Screen(viewer), true);
        Ok(())
    }

    fn open_disposal(&mut self, player: i32, title: String, rows: u8) -> Result<(), Error> {
        self.host().open_disposal(player, &title, rows)?;
        self.did(Deed::Screen(player), true);
        Ok(())
    }

    fn load_chunk(&mut self, chunk: ChunkPos) -> bool {
        self.host().load_chunk(chunk)
    }

    fn set_food(&mut self, player: i32, food: u8) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).set_food(player, food.min(20));
        Ok(())
    }

    fn get_hunger(&mut self, player: i32) -> Option<Hunger> {
        self.meeting(player).hunger(player)
    }

    fn set_item_lines(&mut self, item: String, lines: Vec<String>) -> Result<(), Error> {
        Ok(super::item_lines::set(&self.id, &item, lines)?)
    }

    fn respawn_point(&mut self, player: i32) -> Option<Location> {
        self.meeting(player).respawn_point(player)
    }

    fn set_respawn_point(&mut self, player: i32, to: Option<Location>) -> Result<(), Error> {
        if to.is_some_and(|to| !sane(to)) {
            return Err("not a place".into());
        }
        Ok(self.host().set_respawn_point(player, to)?)
    }

    fn statistic(&mut self, player: i32, kind: String, what: String) -> Result<i32, Error> {
        Ok(self.meeting(player).statistic(player, &kind, &what)?)
    }

    fn statistics(&mut self, player: i32) -> Vec<(String, String, i32)> {
        self.meeting(player).statistics(player)
    }

    fn statistic_of(&mut self, uuid: String, kind: String, what: String) -> Result<i32, Error> {
        Ok(self.host().statistic_of(&uuid, &kind, &what)?)
    }

    fn top_statistic(&mut self, most: u32, kind: String, what: String) -> Result<Vec<Ranked>, Error> {
        Ok(self.host().top_statistic(most, &kind, &what)?)
    }

    fn has_played_before(&mut self, player: i32) -> bool {
        self.meeting(player).has_played_before(player)
    }

    fn set_statistic(&mut self, player: i32, kind: String, what: String, value: i32) -> Result<(), Error> {
        Ok(self.host().set_statistic(player, &kind, &what, value)?)
    }

    fn advancements(&mut self) -> Vec<Advancement> {
        self.host().advancements()
    }

    fn get_advancement(&mut self, player: i32, id: String) -> Result<AdvancementProgress, Error> {
        Ok(self.meeting(player).advancement(player, &id)?)
    }

    fn grant_advancement(&mut self, player: i32, id: String, criterion: Option<String>) -> Result<bool, Error> {
        // (Plugins say it again and again of what somebody did long ago. To give it is for everybody to see.)
        let had = self.meeting(player).advancement(player, &id).is_ok_and(|a| criterion.as_ref().map_or(a.done, |c| a.has.contains(c)));
        if had {
            return Ok(false);
        }
        Ok(self.host().set_advancement(player, &id, criterion.as_deref(), true)?)
    }

    fn revoke_advancement(&mut self, player: i32, id: String, criterion: Option<String>) -> Result<bool, Error> {
        Ok(self.host().set_advancement(player, &id, criterion.as_deref(), false)?)
    }

    fn add_exhaustion(&mut self, player: i32, amount: f32) -> Result<(), Error> {
        a_number(amount)?;
        self.here(player)?;
        if amount > 0.0 {
            self.meeting(player).add_exhaustion(player, amount);
        }
        Ok(())
    }

    fn set_experience(&mut self, player: i32, level: i32, progress: f32) -> Result<(), Error> {
        a_number(progress)?;
        self.here(player)?;
        self.meeting(player).set_experience(player, level.max(0), progress.clamp(0.0, 1.0));
        Ok(())
    }

    fn give_experience(&mut self, player: i32, points: i32) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).give_experience(player, points);
        Ok(())
    }

    fn add_effect(&mut self, entity: i32, effect: Effect) -> bool {
        self.touching(entity).add_effect(entity, &effect)
    }

    fn remove_effect(&mut self, entity: i32, id: String) -> bool {
        self.touching(entity).remove_effect(entity, &id)
    }

    fn clear_effects(&mut self, entity: i32) -> Result<(), Error> {
        self.there(entity)?;
        self.touching(entity).clear_effects(entity);
        Ok(())
    }

    fn effects(&mut self, entity: i32) -> Vec<Effect> {
        self.touching(entity).effects(entity)
    }

    fn give_item(&mut self, player: i32, item: ItemStack) -> Result<(), Error> {
        // (What they have no room for falls to the ground, and those around them hear it.)
        Ok(self.touching(player).give_item(player, &item)?)
    }

    fn take_item(&mut self, player: i32, id: String, count: u32) -> u32 {
        self.meeting(player).take_item(player, &id, count)
    }

    fn count_items(&mut self, player: i32, id: String) -> u32 {
        self.meeting(player).count_items(player, &id)
    }

    fn room_for(&mut self, player: i32, item: ItemStack) -> u32 {
        self.meeting(player).room_for(player, &item)
    }

    fn inventory(&mut self, player: i32) -> Vec<Option<ItemStack>> {
        self.meeting(player).inventory(player)
    }

    fn set_inventory(&mut self, player: i32, items: Vec<Option<ItemStack>>) -> Result<(), Error> {
        Ok(self.host().set_inventory(player, &items)?)
    }

    fn read_data(&mut self, data: Option<String>, path: String) -> Option<String> {
        crate::game::sim::read_data(data.as_deref()?, &path)
    }

    fn learn_recipe(&mut self, player: i32, recipe: String) -> Result<bool, Error> {
        Ok(self.host().set_recipe(player, &recipe, true)?)
    }

    fn forget_recipe(&mut self, player: i32, recipe: String) -> Result<bool, Error> {
        Ok(self.host().set_recipe(player, &recipe, false)?)
    }

    fn knows_recipe(&mut self, player: i32, recipe: String) -> bool {
        self.meeting(player).knows_recipe(player, &recipe)
    }

    fn set_slot(&mut self, player: i32, slot: u8, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.meeting(player).set_slot(player, slot, item.as_ref())?)
    }

    fn held_slot(&mut self, player: i32) -> Option<u32> {
        self.meeting(player).held_slot(player)
    }

    fn set_held_slot(&mut self, player: i32, slot: u32) -> Result<(), Error> {
        Ok(self.touching(player).set_held_slot(player, slot)?)
    }

    fn ender_chest(&mut self, player: i32) -> Vec<Option<ItemStack>> {
        self.meeting(player).ender_chest(player)
    }

    fn set_ender_slot(&mut self, player: i32, slot: u8, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.meeting(player).set_ender_slot(player, slot, item.as_ref())?)
    }

    fn set_ender_chest(&mut self, player: i32, items: Vec<Option<ItemStack>>) -> Result<(), Error> {
        Ok(self.meeting(player).set_ender_chest(player, &items)?)
    }

    fn container(&mut self, pos: BlockPos) -> Option<Vec<Option<ItemStack>>> {
        self.beside(pos).container(pos)
    }

    fn set_container(&mut self, pos: BlockPos, items: Vec<Option<ItemStack>>) -> Result<(), Error> {
        Ok(self.changing(pos).set_container(pos, &items)?)
    }

    fn set_container_slot(&mut self, pos: BlockPos, slot: u32, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.changing(pos).set_container_slot(pos, slot, item.as_ref())?)
    }

    fn insert_item(&mut self, pos: BlockPos, item: ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, Error> {
        Ok(self.changing(pos).insert_item(pos, &item, side)?)
    }

    fn extract_item(&mut self, pos: BlockPos, id: Option<String>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, Error> {
        Ok(self.changing(pos).extract_item(pos, id.as_deref(), count, side)?)
    }

    fn get_entity(&mut self, id: i32) -> Option<Entity> {
        self.touching(id).entity(id)
    }

    fn entities(&mut self, dimension: Dimension) -> Vec<Entity> {
        let host = self.host.get();
        host.about_to_list();
        host.entities(dimension)
    }

    fn entities_near(&mut self, center: Location, radius: f64) -> Vec<Entity> {
        if !sane(center) || !radius.is_finite() {
            return Vec::new();
        }
        let radius = radius.clamp(0.0, 512.0);
        self.around(center.dimension, [center.x, center.z], radius).entities_near(center, radius)
    }

    fn spawn_entity(&mut self, kind: String, at: Location, data: Option<String>) -> Result<i32, Error> {
        if !sane(at) {
            return Err("that position is outside the world".into());
        }
        // (Some are made by a command, which goes to the overworld first. A UUID may be somebody's far away, and
        // riders are made one by one.)
        let by_command = matches!(kind.strip_prefix("minecraft:").unwrap_or(&kind), "item" | "experience_orb" | "tnt" | "falling_block");
        let far = by_command && (at.dimension != Dimension::Overworld || data.as_ref().is_some_and(|d| d.contains("UUID") || d.contains("Passengers")));
        let host = if far { self.host() } else { self.around(at.dimension, [at.x, at.z], 16.0) };
        let id = host.spawn_entity(&kind, at, data.as_deref())?;
        // (`saved: false` in the data, as `set-saved` has it.)
        if data.is_some_and(|d| d.contains("saved")) && !host.is_saved(id) {
            self.did(Deed::Entity(id), true);
        }
        Ok(id)
    }

    fn drop_item(&mut self, item: ItemStack, at: Location) -> Result<i32, Error> {
        if !sane(at) {
            return Err("that position is outside the world".into());
        }
        Ok(self.around(at.dimension, [at.x, at.z], 16.0).drop_item(&item, at)?)
    }

    fn remove_entity(&mut self, id: i32) -> bool {
        self.touching(id).remove_entity(id)
    }

    fn damage(&mut self, entity: i32, amount: f32, attacker: Option<i32>, kind: Option<String>) -> Result<bool, Error> {
        a_number(amount)?;
        Ok(self.touching_both(entity, attacker).damage(entity, amount.max(0.0), attacker, kind.as_deref())?)
    }

    fn entity_data(&mut self, id: i32) -> Option<String> {
        self.touching(id).entity_data(id)
    }

    fn merge_entity_data(&mut self, id: i32, data: String) -> Result<(), Error> {
        // (With these it may come to be somewhere else.)
        let moves = ["Pos", "Passengers"].iter().any(|k| data.contains(k));
        let host = if moves { self.host() } else { self.touching(id) };
        host.merge_entity_data(id, &data)?;
        // (`saved` in the data, as `set-saved` has it.)
        if data.contains("saved") {
            let gone = !host.is_saved(id);
            self.did(Deed::Entity(id), gone);
        }
        Ok(())
    }

    fn set_entity_name(&mut self, id: i32, name: Option<String>) -> Result<(), Error> {
        self.there(id)?;
        self.touching(id).set_entity_name(id, name.as_deref());
        Ok(())
    }

    fn entity_tags(&mut self, id: i32) -> Vec<String> {
        self.touching(id).entity_tags(id)
    }

    fn has_entity_tag(&mut self, id: i32, tag: String) -> bool {
        self.touching(id).has_entity_tag(id, &tag)
    }

    fn add_entity_tag(&mut self, id: i32, tag: String) -> Result<bool, Error> {
        if tag.is_empty() || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.+".contains(&b)) {
            return Err(format!("{tag:?} cannot be a tag: that is a word of letters, digits, _, -, . and +").into());
        }
        Ok(self.touching(id).add_entity_tag(id, &tag)?)
    }

    fn remove_entity_tag(&mut self, id: i32, tag: String) -> bool {
        self.touching(id).remove_entity_tag(id, &tag)
    }

    fn velocity(&mut self, id: i32) -> Option<Vec3> {
        self.touching(id).velocity(id)
    }

    fn equipment(&mut self, id: i32) -> Vec<Option<ItemStack>> {
        self.touching(id).equipment(id)
    }

    fn set_equipment(&mut self, id: i32, slot: EquipmentSlot, item: Option<ItemStack>, drop_chance: Option<f32>) -> Result<(), Error> {
        Ok(self.touching(id).set_equipment(id, slot, item.as_ref(), drop_chance)?)
    }

    fn killer(&mut self, id: i32) -> Option<i32> {
        self.touching(id).killer(id)
    }

    fn mob(&mut self, id: i32) -> Option<MobState> {
        self.touching(id).get_mob(id)
    }

    fn set_owner(&mut self, id: i32, player: Option<String>) -> Result<(), Error> {
        Ok(self.host().set_owner(id, player.as_deref())?)
    }

    fn set_sitting(&mut self, id: i32, sitting: bool) -> Result<(), Error> {
        Ok(self.host().set_sitting(id, sitting)?)
    }

    fn set_baby(&mut self, id: i32, grows_in: Option<u32>) -> Result<(), Error> {
        Ok(self.touching(id).set_baby(id, grows_in)?)
    }

    fn set_in_love(&mut self, id: i32, ticks: u32, by: Option<i32>) -> Result<(), Error> {
        Ok(self.host().set_in_love(id, ticks, by)?)
    }

    fn set_lead(&mut self, id: i32, to: Option<LeadEnd>) -> Result<(), Error> {
        Ok(self.host().set_lead(id, to)?)
    }

    fn set_thinks(&mut self, id: i32, thinks: bool) -> Result<(), Error> {
        Ok(self.touching(id).set_thinks(id, thinks)?)
    }

    fn set_stays(&mut self, id: i32, stays: bool) -> Result<(), Error> {
        Ok(self.touching(id).set_stays(id, stays)?)
    }

    fn set_saddle(&mut self, id: i32, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.touching(id).set_gear(id, true, item.as_ref())?)
    }

    fn set_body_gear(&mut self, id: i32, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.touching(id).set_gear(id, false, item.as_ref())?)
    }

    fn set_touch_button(&mut self, id: i32, text: Option<String>) -> Result<(), Error> {
        if text.as_ref().is_some_and(|t| t.chars().count() > 64 || t.chars().any(char::is_control)) {
            return Err("a button holds up to 64 characters in one line".into());
        }
        Ok(self.touching(id).set_touch_button(id, text)?)
    }

    fn touch_button(&mut self, id: i32) -> Option<String> {
        self.touching(id).touch_button(id)
    }

    fn suspicions(&mut self, player: i32) -> Vec<(Suspicion, u32)> {
        self.meeting(player).suspicions(player)
    }

    fn kicked(&mut self, player: i32) -> Option<String> {
        self.meeting(player).kicked(player)
    }

    fn raids(&mut self, dimension: Dimension) -> Vec<Raid> {
        self.host().raids(dimension)
    }

    fn start_raid(&mut self, at: BlockPos, omen: u32) -> Result<Raid, Error> {
        Ok(self.host().start_raid(at, omen)?)
    }

    fn stop_raid(&mut self, dimension: Dimension, id: i32) -> bool {
        self.host().stop_raid(dimension, id)
    }

    fn dragon_fight(&mut self, dimension: Dimension) -> Option<DragonState> {
        self.host().dragon_fight(dimension)
    }

    fn respawn_dragon(&mut self, dimension: Dimension) -> Result<(), Error> {
        Ok(self.host().respawn_dragon(dimension)?)
    }

    fn get_spawning(&mut self, dimension: Dimension, group: SpawnGroup) -> Spawning {
        self.lightly().spawning(dimension, group)
    }

    fn set_spawning(&mut self, dimension: Dimension, group: SpawnGroup, to: Option<Spawning>) -> Result<(), Error> {
        let deed = self.host().set_spawning(dimension, group, to)?;
        self.did(deed, to.is_some());
        Ok(())
    }

    fn find_way(&mut self, id: i32, to: Vec3) -> Result<FoundWay, Error> {
        if ![to.x, to.y, to.z].iter().all(|c| c.is_finite()) {
            return Err("that is no place".into());
        }
        Ok(self.touching(id).find_way(id, to)?)
    }

    fn select(&mut self, selector: String, at: Location, by: Option<i32>) -> Result<Vec<Entity>, Error> {
        if !sane(at) {
            return Err("that is no place in a world".into());
        }
        let h = self.host.get();
        h.about_to_select(&selector, at);
        Ok(h.select(&selector, at, by)?)
    }

    fn count_entities(&mut self, selector: String, at: Location, by: Option<i32>) -> Result<u32, Error> {
        if !sane(at) {
            return Err("that is no place in a world".into());
        }
        let h = self.host.get();
        h.about_to_select(&selector, at);
        Ok(h.count_entities(&selector, at, by)?)
    }

    fn spawn_reason(&mut self, id: i32) -> Option<String> {
        self.touching(id).spawn_reason(id).map(str::to_string)
    }

    fn walk_to(&mut self, id: i32, to: Vec3, speed: f64) -> Result<bool, Error> {
        if ![to.x, to.y, to.z, speed].iter().all(|c| c.is_finite()) {
            return Err("that is no place or speed".into());
        }
        Ok(self.touching(id).walk_to(id, to, speed.clamp(0.0, 10.0))?)
    }

    fn is_walking(&mut self, id: i32) -> bool {
        self.touching(id).is_walking(id)
    }

    fn stop_walking(&mut self, id: i32) -> Result<(), Error> {
        self.there(id)?;
        self.touching(id).stop_walking(id);
        Ok(())
    }

    fn look_at(&mut self, id: i32, at: Vec3) -> Result<(), Error> {
        if ![at.x, at.y, at.z].iter().all(|c| c.is_finite()) {
            return Err("that is no place".into());
        }
        Ok(self.touching(id).look_at(id, at)?)
    }

    fn swing_arm(&mut self, entity: i32, hand: Hand) -> Result<(), Error> {
        Ok(self.touching(entity).swing_arm(entity, hand)?)
    }

    fn spawn_npc(&mut self, at: Location, npc: Npc) -> Result<i32, Error> {
        if !sane(at) {
            return Err("that position is outside the world".into());
        }
        let plugin = self.id.clone();
        Ok(self.host().spawn_npc(&plugin, at, &npc)?)
    }

    fn get_npc(&mut self, entity: i32) -> Option<Npc> {
        self.touching(entity).npc(entity)
    }

    fn set_npc(&mut self, entity: i32, npc: Npc) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.touching(entity).set_npc(&plugin, entity, &npc)?)
    }

    fn attack_target(&mut self, id: i32) -> Option<i32> {
        self.touching(id).attack_target(id)
    }

    fn set_attack_target(&mut self, id: i32, target: Option<i32>) -> Result<(), Error> {
        Ok(self.touching_both(id, target).set_attack_target(id, target)?)
    }

    fn attribute(&mut self, entity: i32, name: String) -> Option<f64> {
        self.touching(entity).attribute(entity, &name)
    }

    fn enchantment_level(&mut self, entity: i32, id: String) -> u8 {
        self.touching(entity).enchantment_level(entity, &id)
    }

    fn set_task(&mut self, id: i32, task: Option<MobTask>) -> Result<(), Error> {
        Ok(self.touching(id).set_task(id, task.as_ref())?)
    }

    fn task(&mut self, id: i32) -> Option<MobTask> {
        self.touching(id).get_task(id)
    }

    fn set_fighter(&mut self, id: i32, fighter: Option<Fighter>) -> Result<(), Error> {
        Ok(self.touching(id).set_fighter(id, fighter.as_ref())?)
    }

    fn get_fighter(&mut self, id: i32) -> Option<Fighter> {
        self.touching(id).get_fighter(id)
    }

    fn get_breath(&mut self, entity: i32) -> Option<Breath> {
        self.touching(entity).get_breath(entity)
    }

    fn set_breath(&mut self, entity: i32, ticks: u32) -> Result<(), Error> {
        Ok(self.touching(entity).set_breath(entity, ticks)?)
    }

    fn absorption(&mut self, entity: i32) -> f32 {
        self.touching(entity).get_absorption(entity)
    }

    fn set_absorption(&mut self, entity: i32, half_hearts: f32) -> Result<(), Error> {
        if !(0.0..=2048.0).contains(&half_hearts) {
            return Err("that is no number of half hearts (0 to 2048)".into());
        }
        Ok(self.touching(entity).set_absorption(entity, half_hearts)?)
    }

    fn rest_after_hurt(&mut self, entity: i32) -> Option<u32> {
        self.touching(entity).rest_after_hurt(entity)
    }

    fn set_rest_after_hurt(&mut self, entity: i32, ticks: Option<u32>) -> Result<(), Error> {
        if ticks.is_some_and(|t| t > 200) {
            return Err("at most 200 ticks".into());
        }
        Ok(self.touching(entity).set_rest_after_hurt(entity, ticks)?)
    }

    fn set_attribute(&mut self, entity: i32, name: String, base: f64) -> Result<(), Error> {
        if !base.is_finite() {
            return Err("that is no value".into());
        }
        Ok(self.touching(entity).set_attribute(entity, &name, base)?)
    }

    fn add_bonus(&mut self, entity: i32, attribute: String, bonus: AttributeBonus) -> Result<(), Error> {
        if !bonus.amount.is_finite() {
            return Err("that is no amount".into());
        }
        let bonus = AttributeBonus { id: self.bonus_id(&bonus.id)?, ..bonus };
        Ok(self.touching(entity).add_bonus(entity, &attribute, &bonus)?)
    }

    fn remove_bonus(&mut self, entity: i32, attribute: String, id: String) -> Result<bool, Error> {
        let id = self.bonus_id(&id)?;
        Ok(self.touching(entity).remove_bonus(entity, &attribute, &id)?)
    }

    fn bonuses(&mut self, entity: i32, attribute: String) -> Vec<AttributeBonus> {
        self.touching(entity).bonuses(entity, &attribute)
    }

    fn add_velocity(&mut self, id: i32, by: Vec3) -> Result<(), Error> {
        let by = a_way(by)?;
        self.there(id)?;
        self.touching(id).add_velocity(id, by);
        Ok(())
    }

    fn on_ground(&mut self, id: i32) -> bool {
        self.touching(id).on_ground(id)
    }

    fn set_velocity(&mut self, id: i32, v: Vec3) -> Result<(), Error> {
        let v = a_way(v)?;
        self.there(id)?;
        self.touching(id).set_velocity(id, v);
        Ok(())
    }

    fn set_on_fire(&mut self, id: i32, ticks: u32) -> bool {
        self.touching(id).set_on_fire(id, ticks)
    }

    fn fire_ticks(&mut self, id: i32) -> u32 {
        self.touching(id).fire_ticks(id)
    }

    fn eye_location(&mut self, id: i32) -> Option<Location> {
        self.touching(id).eye_location(id)
    }

    fn raycast(&mut self, start: Location, direction: Vec3, distance: f64, stops: RayStops, ignore: Option<i32>) -> Option<RayHit> {
        let numbers = [direction.x, direction.y, direction.z, distance].iter().all(|c| c.is_finite());
        if !sane(start) || !numbers || distance <= 0.0 {
            return None;
        }
        let distance = distance.min(RAY_MAX);
        let near = self.around(start.dimension, [start.x, start.z], distance);
        near.raycast(start, direction, distance, stops, ignore)
    }

    fn set_item_entity(&mut self, id: i32, item: ItemStack) -> Result<(), Error> {
        Ok(self.touching(id).set_item_entity(id, &item)?)
    }

    fn mount(&mut self, id: i32, vehicle: i32) -> Result<(), Error> {
        Ok(self.host().mount(id, vehicle)?)
    }

    fn dismount(&mut self, id: i32) -> bool {
        self.host().dismount(id)
    }

    fn vehicle(&mut self, id: i32) -> Option<i32> {
        self.touching(id).vehicle(id)
    }

    fn passengers(&mut self, id: i32) -> Vec<i32> {
        self.touching(id).passengers(id)
    }

    fn held_keys(&mut self, player: i32) -> Option<HeldKeys> {
        self.meeting(player).held_keys(player)
    }

    fn spawn_model(&mut self, model: String, at: Location, pose: ModelPose) -> Result<i32, Error> {
        // A bare name is the plugin's own model; another plugin's is that plugin's to use.
        let id = if model.contains(':') { model } else { format!("{}:{model}", self.id) };
        if id.split_once(':').is_none_or(|(ns, _)| ns != self.id) {
            return Err(format!("{id} is not a model of this plugin's own").into());
        }
        if ![at.x, at.y, at.z].iter().all(|c| c.is_finite()) || !pose.x.is_finite() || !pose.y.is_finite() {
            return Err("the place and pose must be numbers".into());
        }
        Ok(self.around(at.dimension, [at.x, at.z], 1.0).spawn_model(&id, at, pose)?)
    }

    fn wear_model(&mut self, player: i32, name: String, worn: Option<WornModel>) -> Result<(), Error> {
        self.here(player)?;
        if name.is_empty() || name.len() > 64 || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-.".contains(&c)) {
            return Err(format!("{name:?} is no name for something worn: up to 64 of a to z, 0 to 9, _ - and .").into());
        }
        let worn = worn.map(|w| self.worn_model(w)).transpose()?;
        let plugin = self.id.clone();
        Ok(self.touching(player).wear_model(&plugin, player, &name, worn.as_ref())?)
    }

    fn worn_models(&mut self, player: i32) -> Vec<(String, WornModel)> {
        let plugin = self.id.clone();
        self.touching(player).worn_models(&plugin, player)
    }

    fn pose_model(&mut self, id: i32, pose: ModelPose) -> Result<(), Error> {
        self.own_model(id)?;
        if !pose.x.is_finite() || !pose.y.is_finite() {
            return Err("the pose must be numbers".into());
        }
        Ok(self.touching(id).pose_model(id, pose)?)
    }

    fn spin_model(&mut self, id: i32, axis: ModelAxis, degrees: f32) -> Result<(), Error> {
        self.own_model(id)?;
        if !degrees.is_finite() {
            return Err("the spin must be a number".into());
        }
        let max = super::models::MAX_SPIN;
        Ok(self.touching(id).spin_model(id, axis, degrees.clamp(-max, max))?)
    }

    fn play_animation(&mut self, entity: i32, name: String) -> Result<(), Error> {
        // (A mob's are its own, whoever plays them.)
        let name = if name.contains(':') {
            name
        } else {
            format!("{}:{name}", self.id)
        };
        self.touching(entity).play_animation(entity, Some(&name))?;
        self.did(Deed::Moves(entity), true);
        Ok(())
    }

    fn stop_animation(&mut self, entity: i32) -> Result<(), Error> {
        self.touching(entity).play_animation(entity, None)?;
        self.did(Deed::Moves(entity), false);
        Ok(())
    }

    fn block(&mut self, pos: BlockPos) -> String {
        self.seeing(pos.dimension, pos.x, pos.z).get_block(pos)
    }

    fn set_block(&mut self, pos: BlockPos, block: String) -> Result<(), Error> {
        Ok(self.changing(pos).set_block(pos, &block)?)
    }

    fn fill_blocks(&mut self, from: BlockPos, to: BlockPos, block: String) -> Result<u32, Error> {
        // (Corners in two dimensions are an error, whoever is asked.)
        let ([ax, az], [bx, bz]) = ([from.x, from.z].map(f64::from), [to.x, to.z].map(f64::from));
        let host = self.changing_between(from.dimension, [ax.min(bx), az.min(bz)], [ax.max(bx), az.max(bz)]);
        Ok(host.fill_blocks(from, to, &block)?)
    }

    fn read_blocks(&mut self, from: BlockPos, to: BlockPos) -> Result<BlockArea, Error> {
        Ok(self.looking_between(from, to, |h| h.read_blocks(from, to))?)
    }

    fn set_blocks(&mut self, at: BlockPos, area: BlockArea, how: AreaPlacing) -> Result<u32, Error> {
        let began = Instant::now();
        // (It may lie turned.)
        let ([x, z], long) = ([at.x, at.z].map(f64::from), area.width.max(area.depth) as f64);
        let r = self.changing_between(at.dimension, [x, z], [x + long, z + long]).set_blocks(at, &area, how);
        self.not_mine(began);
        Ok(r?)
    }

    fn turned_block(&mut self, block: String, turn: TemplateTurn, mirror: TemplateMirror) -> Result<String, Error> {
        Ok(self.lightly().turned_block(&block, turn, mirror)?)
    }

    fn set_block_property(&mut self, pos: BlockPos, name: String, value: String) -> Result<(), Error> {
        Ok(self.changing(pos).set_block_property(pos, &name, &value)?)
    }

    fn whole_block(&mut self, pos: BlockPos) -> Vec<BlockPos> {
        self.beside(pos).whole_block(pos)
    }

    fn sit_down(&mut self, entity: i32, pos: BlockPos, seat: u32) -> Result<(), Error> {
        Ok(self.host().sit_down(entity, pos, seat)?)
    }

    fn sitters(&mut self, pos: BlockPos) -> Vec<Option<i32>> {
        self.host().sitters(pos)
    }

    fn sit_at(&mut self, entity: i32, at: Location) -> Result<(), Error> {
        if ![at.x, at.y, at.z].iter().all(|v| v.is_finite()) {
            return Err("not a position".into());
        }
        let turn = |v: f32| if v.is_finite() { v } else { 0.0 };
        let at = Location { yaw: turn(at.yaw), pitch: turn(at.pitch), ..at };
        Ok(self.host().sit_at(entity, at)?)
    }

    fn set_pose(&mut self, player: i32, pose: Option<BodyPose>) -> Result<(), Error> {
        self.host().set_pose(player, pose)?;
        self.did(Deed::Flat(player), pose.is_some());
        Ok(())
    }

    fn pose(&mut self, player: i32) -> Option<BodyPose> {
        self.meeting(player).pose(player)
    }

    fn spawn_structure(&mut self, blocks: Vec<StructureBlock>, at: Location) -> Result<i32, Error> {
        if ![at.x, at.y, at.z].iter().all(|v| v.is_finite()) {
            return Err("not a position".into());
        }
        Ok(self.host().spawn_structure(&blocks, at)?)
    }

    fn lift_structure(&mut self, blocks: Vec<BlockPos>, middle: BlockPos) -> Result<i32, Error> {
        Ok(self.host().lift_structure(&blocks, middle)?)
    }

    fn drive_structure(&mut self, id: i32, motion: StructureMotion) -> Result<(), Error> {
        let StructureMotion { velocity: v, axis: a, degrees } = motion;
        if ![v.x, v.y, v.z, a.x, a.y, a.z, degrees].iter().all(|v| v.is_finite()) {
            return Err("not a motion".into());
        }
        // As fast as anything a player can follow, and no more than half round in a tick.
        let velocity = Vec3 { x: v.x.clamp(-10.0, 10.0), y: v.y.clamp(-10.0, 10.0), z: v.z.clamp(-10.0, 10.0) };
        Ok(self.touching(id).drive_structure(id, StructureMotion { velocity, axis: a, degrees: degrees.clamp(-180.0, 180.0) })?)
    }

    fn move_structure(&mut self, id: i32, to: Vec3, turn: Turn, ticks: u32) -> Result<(), Error> {
        if ![to.x, to.y, to.z, turn.x, turn.y, turn.z, turn.w].iter().all(|v| v.is_finite()) {
            return Err("not a position".into());
        }
        // (Who is put somewhere at once may leave the land of others behind.)
        let host = if ticks > 0 { self.touching(id) } else { self.host() };
        Ok(host.move_structure(id, to, turn, ticks)?)
    }

    fn land_structure(&mut self, id: i32) -> Result<(), Error> {
        Ok(self.host().land_structure(id)?)
    }

    fn get_structure(&mut self, id: i32) -> Option<Structure> {
        self.touching(id).structure(id)
    }

    fn structure_blocks(&mut self, id: i32) -> Vec<StructureBlock> {
        self.touching(id).structure_blocks(id)
    }

    fn structures(&mut self) -> Vec<i32> {
        self.lightly().structures()
    }

    fn set_structure_clicks(&mut self, id: i32, blocks: StructureClicks) -> Result<(), Error> {
        Ok(self.touching(id).set_structure_clicks(id, &blocks)?)
    }

    fn set_structure_solid(&mut self, id: i32, solid: bool) -> Result<(), Error> {
        Ok(self.touching(id).set_structure_solid(id, solid)?)
    }

    fn set_structure_hoppers(&mut self, id: i32, reach: bool) -> Result<(), Error> {
        Ok(self.touching(id).set_structure_hoppers(id, reach)?)
    }

    fn structure_standing(&mut self, id: i32) -> Vec<i32> {
        self.touching(id).structure_standing(id)
    }

    fn raycast_structures(&mut self, start: Location, direction: Vec3, distance: f64) -> Option<StructureHit> {
        let numbers = [direction.x, direction.y, direction.z, distance].iter().all(|c| c.is_finite());
        if !sane(start) || !numbers || distance <= 0.0 {
            return None;
        }
        // (Each has all of itself in one area: whoever is on the way there is in this one.)
        let far = distance.min(RAY_MAX);
        let long = direction.x.hypot(direction.y).hypot(direction.z).max(1.0e-9);
        let [x, z] = [start.x + direction.x / long * far, start.z + direction.z / long * far];
        let h = self.host.get();
        h.about_to_look_around(start.dimension, [start.x.min(x), start.z.min(z)], [start.x.max(x), start.z.max(z)]);
        h.raycast_structures(start, direction, far)
    }

    fn structure_point(&mut self, id: i32, point: Vec3) -> Option<Vec3> {
        if ![point.x, point.y, point.z].iter().all(|c| c.is_finite()) {
            return None;
        }
        self.touching(id).structure_point(id, point)
    }

    fn structure_block_at(&mut self, pos: StructurePos) -> Option<String> {
        self.touching(pos.structure).structure_block_at(pos)
    }

    fn set_structure_block(&mut self, pos: StructurePos, block: Option<String>) -> Result<(), Error> {
        Ok(self.touching(pos.structure).set_structure_block(pos, block.as_deref())?)
    }

    fn structure_container(&mut self, pos: StructurePos) -> Option<Vec<Option<ItemStack>>> {
        self.touching(pos.structure).structure_container(pos)
    }

    fn set_structure_slot(&mut self, pos: StructurePos, slot: u32, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.touching(pos.structure).set_structure_slot(pos, slot, item.as_ref())?)
    }

    fn structure_insert(&mut self, pos: StructurePos, item: ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, Error> {
        Ok(self.touching(pos.structure).structure_insert(pos, &item, side)?)
    }

    fn structure_extract(&mut self, pos: StructurePos, id: Option<String>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, Error> {
        Ok(self.touching(pos.structure).structure_extract(pos, id.as_deref(), count, side)?)
    }

    fn structure_data(&mut self, pos: StructurePos) -> Option<String> {
        self.touching(pos.structure).structure_data(pos)
    }

    fn merge_structure_data(&mut self, pos: StructurePos, data: String) -> Result<(), Error> {
        Ok(self.touching(pos.structure).merge_structure_data(pos, &data)?)
    }

    fn get_fluid(&mut self, pos: BlockPos) -> Option<Fluid> {
        self.beside(pos).fluid(pos)
    }

    fn take_fluid(&mut self, pos: BlockPos) -> Option<String> {
        self.changing(pos).take_fluid(pos)
    }

    fn place_fluid(&mut self, pos: BlockPos, fluid: String) -> Result<bool, Error> {
        Ok(self.changing(pos).place_fluid(pos, &fluid)?)
    }

    fn break_block(&mut self, pos: BlockPos, drops: bool) -> bool {
        self.changing(pos).break_block(pos, drops)
    }

    fn break_block_as(&mut self, player: i32, pos: BlockPos) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.host().break_block_as(&id, player, pos)?)
    }

    fn block_data(&mut self, pos: BlockPos) -> Option<String> {
        self.beside(pos).block_data(pos)
    }

    fn sign_lines(&mut self, pos: BlockPos, back: bool) -> Option<Vec<String>> {
        self.beside(pos).sign_lines(pos, back)
    }

    fn set_sign_lines(&mut self, pos: BlockPos, lines: Vec<String>, back: bool) -> Result<(), Error> {
        Ok(self.changing(pos).set_sign_lines(pos, &lines, back)?)
    }

    fn data(&mut self, on: DataHolder, key: String) -> Option<String> {
        let id = self.id.clone();
        self.keeping(on).get_data(&id, on, &key)
    }

    fn set_data(&mut self, on: DataHolder, key: String, value: Option<String>) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.keeping(on).set_data(&id, on, &key, value.as_deref())?)
    }

    fn data_keys(&mut self, on: DataHolder) -> Vec<String> {
        let id = self.id.clone();
        self.keeping(on).data_keys(&id, on)
    }

    fn item_in_use(&mut self, player: i32) -> Option<ItemUse> {
        self.meeting(player).item_in_use(player)
    }

    fn wear_item(&mut self, player: i32, hand: Hand, amount: u16) -> Result<bool, Error> {
        Ok(self.meeting(player).wear_item(player, hand, amount)?)
    }

    fn cursor_item(&mut self, player: i32) -> Option<ItemStack> {
        self.meeting(player).cursor_item(player)
    }

    fn set_cursor_item(&mut self, player: i32, item: Option<ItemStack>) -> Result<(), Error> {
        Ok(self.meeting(player).set_cursor_item(player, item.as_ref())?)
    }

    fn boost_glide(&mut self, player: i32, rocket: Option<ItemStack>) -> Result<i32, Error> {
        Ok(self.host().boost_glide(player, rocket.as_ref())?)
    }

    fn attack_strength(&mut self, player: i32) -> f32 {
        self.meeting(player).attack_strength(player)
    }

    fn set_item_cooldown(&mut self, player: i32, item: String, ticks: u32) -> Result<(), Error> {
        Ok(self.meeting(player).set_item_cooldown(player, &item, ticks)?)
    }

    fn item_cooldown(&mut self, player: i32, item: String) -> u32 {
        self.meeting(player).item_cooldown(player, &item)
    }

    fn shoot(&mut self, shooter: i32, shot: Shot) -> Result<i32, Error> {
        Ok(self.touching(shooter).shoot(shooter, &shot)?)
    }

    fn merge_block_data(&mut self, pos: BlockPos, data: String) -> Result<(), Error> {
        Ok(self.changing(pos).merge_block_data(pos, &data)?)
    }

    fn highest_block(&mut self, dimension: Dimension, x: i32, z: i32) -> Option<i32> {
        self.seeing(dimension, x, z).highest_block(dimension, x, z)
    }

    fn redstone_power(&mut self, pos: BlockPos) -> u8 {
        self.beside(pos).redstone_power(pos).min(15)
    }

    fn set_redstone_output(&mut self, pos: BlockPos, power: u8) -> Result<(), Error> {
        if power > 15 {
            return Err(format!("redstone power is 0 to 15, not {power}").into());
        }
        // Only a block of the plugin's own: another plugin's machine is that plugin's to run.
        let block = self.seeing(pos.dimension, pos.x, pos.z).get_block(pos);
        if !block.split('[').next().is_some_and(|id| id.split_once(':').is_some_and(|(ns, _)| ns == self.id)) {
            return Err(format!("{block} is not a block of this plugin's own").into());
        }
        Ok(self.changing(pos).set_redstone_output(pos, power)?)
    }

    fn set_side_redstone_output(&mut self, pos: BlockPos, side: Direction, power: u8) -> Result<(), Error> {
        if power > 15 {
            return Err(format!("redstone power is 0 to 15, not {power}").into());
        }
        let block = self.seeing(pos.dimension, pos.x, pos.z).get_block(pos);
        if !block.split('[').next().is_some_and(|id| id.split_once(':').is_some_and(|(ns, _)| ns == self.id)) {
            return Err(format!("{block} is not a block of this plugin's own").into());
        }
        Ok(self.changing(pos).set_side_redstone_output(pos, side, power)?)
    }

    fn side_redstone_power(&mut self, pos: BlockPos, side: Direction) -> u8 {
        self.beside(pos).side_redstone_power(pos, side).min(15)
    }

    fn biome(&mut self, pos: BlockPos) -> String {
        self.seeing(pos.dimension, pos.x, pos.z).biome(pos)
    }

    fn set_biome(&mut self, from: BlockPos, to: BlockPos, biome: String) -> Result<u32, Error> {
        Ok(self.host().set_biome(from, to, &biome)?)
    }

    fn light(&mut self, pos: BlockPos) -> Option<LightLevel> {
        // (Who asks first after many blocks changed has all their light made.)
        self.looking_between(pos, pos, |h| h.light(pos))
    }

    fn templates(&mut self) -> Vec<String> {
        self.host().templates()
    }

    fn template_size(&mut self, id: String) -> Result<Vec3, Error> {
        Ok(self.lightly().template_size(&id)?)
    }

    fn template_blocks(&mut self, id: String, turn: TemplateTurn, mirror: TemplateMirror) -> Result<Vec<(BlockPos, String)>, Error> {
        Ok(self.host().template_blocks(&id, turn, mirror)?)
    }

    fn place_template(&mut self, id: String, at: BlockPos, how: TemplatePlacing) -> Result<(), Error> {
        Ok(self.build(|h| h.place_template(&id, at, how))?)
    }

    fn save_template(&mut self, name: String, from: BlockPos, to: BlockPos, entities: bool) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.build(|h| h.save_template(&plugin, &name, from, to, entities))?)
    }

    fn read_building(&mut self, file: Vec<u8>) -> Result<Building, Error> {
        Ok(self.away_from_the_world(|| super::buildings::read(&file))?)
    }

    fn write_building(&mut self, what: Building, format: BuildingFormat) -> Result<Vec<u8>, Error> {
        Ok(self.away_from_the_world(|| super::buildings::write(&what, format))?)
    }

    fn template_building(&mut self, id: String) -> Result<Building, Error> {
        Ok(self.away_from_the_world(|| super::buildings::of_template(&id))?)
    }

    fn copy_building(&mut self, from: BlockPos, to: BlockPos, entities: bool) -> Result<Building, Error> {
        Ok(self.build(|h| h.copy_building(from, to, entities))?)
    }

    fn place_building(&mut self, at: BlockPos, what: Building, how: AreaPlacing) -> Result<u32, Error> {
        Ok(self.build(|h| h.place_building(at, &what, how))?)
    }

    fn save_building(&mut self, name: String, what: Building) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.build(|h| h.save_building(&plugin, &name, &what))?)
    }

    fn remove_template(&mut self, name: String) -> Result<bool, Error> {
        let plugin = self.id.clone();
        Ok(self.host().remove_template(&plugin, &name)?)
    }

    fn place_feature(&mut self, id: String, at: BlockPos) -> Result<(), Error> {
        Ok(self.build(|h| h.place_feature(&id, at))?)
    }

    fn place_structure(&mut self, id: String, at: BlockPos) -> Result<(), Error> {
        Ok(self.build(|h| h.place_structure(&id, at))?)
    }

    fn bone_meal(&mut self, at: BlockPos) -> bool {
        self.changing(at).bone_meal(at)
    }

    fn random_tick(&mut self, at: BlockPos) -> bool {
        self.changing(at).random_tick(at)
    }

    fn find_place(&mut self, near: BlockPos, kind: PlaceKind, what: String) -> Result<u32, Error> {
        if self.finding >= FINDS_MAX {
            return Err(format!("{FINDS_MAX} places are looked for already: wait for an answer").into());
        }
        // (Structures and biomes are found by the seed, points of interest among those that are kept.)
        let far = if kind == PlaceKind::PointOfInterest { 288.0 } else { 1.0 };
        let find = self.around(near.dimension, [near.x as f64, near.z as f64], far).find_place(near, kind, &what)?;
        let (number, tell) = (self.find_next, self.found.0.clone());
        std::thread::Builder::new().name("find-place".into()).spawn(move || _ = tell.send((number, find()))).map_err(|e| e.to_string())?;
        self.find_next = self.find_next.wrapping_add(1).max(1);
        self.finding += 1;
        Ok(number)
    }

    fn points_of_interest(&mut self, near: BlockPos, radius: u32, what: String) -> Result<Vec<PointOfInterest>, Error> {
        let far = radius.min(super::POINTS_FAR);
        Ok(self.around(near.dimension, [near.x as f64, near.z as f64], far as f64 + 16.0).points_of_interest(near, far, &what)?)
    }

    fn structures_at(&mut self, pos: BlockPos) -> Vec<StructureHere> {
        self.seeing(pos.dimension, pos.x, pos.z).structures_at(pos)
    }

    fn portal_exit(&mut self, pos: BlockPos) -> Result<Option<BlockPos>, Error> {
        Ok(self.build(|h| h.portal_exit(pos))?)
    }

    fn is_loaded(&mut self, pos: BlockPos) -> bool {
        self.seeing(pos.dimension, pos.x, pos.z).is_loaded(pos)
    }

    fn is_in_play(&mut self, pos: BlockPos) -> bool {
        self.beside(pos).is_in_play(pos)
    }

    fn block_hardness(&mut self, block: String) -> Option<f32> {
        self.knowing().block_hardness(&block)
    }

    fn read_chunk(&mut self, chunk: ChunkPos) -> Option<ChunkBlocks> {
        if !(-MAX_CHUNK..=MAX_CHUNK).contains(&chunk.x) || !(-MAX_CHUNK..=MAX_CHUNK).contains(&chunk.z) {
            return None;
        }
        match self.reads() {
            Some(r) => r.read_chunk(chunk),
            None => self.knowing().read_chunk(chunk),
        }
    }

    fn look_from_afar(&mut self, chunks: Vec<ChunkPos>) -> Result<Vec<ChunkBlocks>, Error> {
        self.look_from_farther(chunks, 1)
    }

    fn look_from_farther(&mut self, chunks: Vec<ChunkPos>, step: u32) -> Result<Vec<ChunkBlocks>, Error> {
        if !matches!(step, 1 | 2 | 4 | 8 | 16) {
            return Err("columns are 1, 2, 4, 8 or 16 blocks apart".into());
        }
        let Some((line, seen)) = &self.job else { return Err("land is only looked at from afar in a job (start-job): it takes a while".into()) };
        let Some(first) = chunks.first() else { return Ok(Vec::new()) };
        if chunks.len() > AFAR_MAX {
            return Err(format!("{AFAR_MAX} chunks at a time").into());
        }
        let reach = MAX_CHUNK / step as i32;
        if chunks.iter().any(|c| !(-reach..=reach).contains(&c.x) || !(-reach..=reach).contains(&c.z)) {
            return Err("that is outside the world".into());
        }
        if chunks.iter().any(|c| c.dimension != first.dimension) {
            return Err("chunks of one dimension at a time".into());
        }
        let until = self.call_started + self.timeout;
        Ok(seen.reads.look_from_afar(first.dimension, &chunks, step, &|| line.stopped() || Instant::now() >= until)?)
    }

    fn open_mod_channel(&mut self, channel: String) -> Result<(), Error> {
        self.not_in_a_job()?;
        if self.mod_channels.contains_key(&channel) {
            return Ok(());
        }
        if self.mod_channels.len() >= mods::CHANNELS_MAX {
            return Err(format!("a plugin has {} channels at most", mods::CHANNELS_MAX).into());
        }
        let (open, new) = mods::open(&channel)?;
        self.mod_channels.insert(channel.clone(), open);
        if new {
            self.host().channel_opened(&channel);
        }
        Ok(())
    }

    fn mod_channels(&mut self, player: i32) -> Vec<String> {
        self.meeting(player).mod_channels(player)
    }

    fn send_to_mod(&mut self, player: i32, channel: String, data: Vec<u8>) -> Result<(), Error> {
        if !self.mod_channels.contains_key(&channel) {
            return Err(format!("the plugin has not opened the channel {channel} (open-mod-channel)").into());
        }
        if data.len() > mods::DATA_MAX {
            return Err(format!("that is more than {} bytes", mods::DATA_MAX).into());
        }
        Ok(self.host().send_to_mod(player, &channel, data)?)
    }

    fn saved_regions(&mut self, dimension: Dimension) -> Vec<(i32, i32)> {
        match self.reads() {
            Some(r) => r.saved_regions(dimension),
            None => self.knowing().saved_regions(dimension),
        }
    }

    fn saved_chunks(&mut self, dimension: Dimension, region_x: i32, region_z: i32) -> Vec<ChunkPos> {
        match self.reads() {
            Some(r) => r.saved_chunks(dimension, region_x, region_z),
            None => self.knowing().saved_chunks(dimension, region_x, region_z),
        }
    }

    fn changed_chunks(&mut self, dimension: Dimension, since: u64) -> ChunkChanges {
        match self.reads() {
            Some(r) => r.changed_chunks(dimension, since),
            None => self.knowing().changed_chunks(dimension, since),
        }
    }

    fn show_picture(&mut self, player: i32, id: String, picture: ScreenPicture) -> Result<(), Error> {
        super::pictures::check(&picture)?;
        let plugin = self.id.clone();
        Ok(self.meeting(player).show_picture(&plugin, player, &id, &picture)?)
    }

    fn hide_picture(&mut self, player: i32, id: String) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).hide_picture(&plugin, player, &id);
        Ok(())
    }

    fn show_item(&mut self, player: i32, id: String, item: ItemStack, corner: ScreenCorner, x: i32, y: u8) -> Result<(), Error> {
        let item = super::item_pictures::OnScreen::new(&crate::game::game_stack(&item)?, corner, x, y)?;
        let plugin = self.id.clone();
        Ok(self.meeting(player).show_item(&plugin, player, &id, item)?)
    }

    fn show_full_picture(&mut self, player: i32, picture: FullPicture) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.meeting(player).show_full_picture(&plugin, player, picture)?)
    }

    fn hide_full_picture(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).hide_full_picture(&plugin, player);
        Ok(())
    }

    fn can_show_pictures(&mut self, player: i32) -> bool {
        self.meeting(player).can_show_pictures(player)
    }

    fn new_map(&mut self) -> Result<i32, Error> {
        let plugin = self.id.clone();
        Ok(self.host().new_map(&plugin)?)
    }

    fn draw_map(&mut self, map: i32, x: u8, y: u8, width: u8, height: u8, pixels: Vec<u32>) -> Result<(), Error> {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || x as usize + w > 128 || y as usize + h > 128 {
            return Err(format!("a map is 128 by 128 pixels: {width}x{height} at {x},{y} does not fit").into());
        }
        if pixels.len() != w * h {
            return Err(format!("{width}x{height} is {} pixels, not {}", w * h, pixels.len()).into());
        }
        let plugin = self.id.clone();
        Ok(self.host().draw_map(&plugin, map, x, y, width, &pixels)?)
    }

    fn set_map_markers(&mut self, map: i32, markers: Vec<MapMarker>) -> Result<(), Error> {
        if markers.len() > 64 {
            return Err(format!("a map holds at most 64 markers, not {}", markers.len()).into());
        }
        if markers.iter().any(|m| !m.x.is_finite() || !m.y.is_finite() || !m.rotation.is_finite()) {
            return Err("a marker's place and rotation must be numbers".into());
        }
        let plugin = self.id.clone();
        Ok(self.host().set_map_markers(&plugin, map, &markers)?)
    }

    fn items(&mut self) -> Vec<ItemInfo> {
        if self.host.there() { super::lists::items() } else { Vec::new() }
    }

    fn item_durability(&mut self, item: ItemStack) -> Option<u32> {
        let s = crate::game::game_stack(&item).ok()?;
        s.is_damageable().then(|| s.max_damage().into())
    }

    fn recipes_for(&mut self, item: String) -> Vec<RecipeInfo> {
        if self.host.there() { super::lists::recipes_for(&item) } else { Vec::new() }
    }

    fn recipes_using(&mut self, item: String) -> Vec<RecipeInfo> {
        if self.host.there() { super::lists::recipes_using(&item) } else { Vec::new() }
    }

    fn would_make(&mut self, place: RecipePlace, items: Vec<Option<ItemStack>>, width: u8) -> Result<Vec<Product>, Error> {
        if !self.host.there() {
            return Ok(Vec::new());
        }
        Ok(super::lists::would_make(place, &items, width)?)
    }

    fn loot_tables(&mut self) -> Vec<String> {
        if self.host.there() { super::finds::tables() } else { Vec::new() }
    }

    fn loot_of(&mut self, table: String) -> Result<Vec<LootLine>, Error> {
        if !self.host.there() {
            return Err("the server is not running yet".into());
        }
        Ok(super::finds::lines(&table).ok_or_else(|| super::near::of("loot table", &table, "loot_table"))?)
    }

    fn loot_with(&mut self, item: String) -> Vec<String> {
        if self.host.there() { self.build(|_| super::finds::tables_with(&item)) } else { Vec::new() }
    }

    fn loot_json(&mut self, table: String) -> Option<String> {
        self.host.there().then(|| super::finds::json(&table)).flatten()
    }

    fn known_trades(&mut self, trader: Option<String>) -> Vec<KnownTrade> {
        if self.host.there() { self.build(|_| super::finds::trades(trader.as_deref())) } else { Vec::new() }
    }

    fn tag_members(&mut self, kind: TagKind, tag: String) -> Option<Vec<String>> {
        if !self.host.there() {
            return None;
        }
        crate::game::predicate::tag_members(tag_folder(kind), &recipes::full_id(tag.strip_prefix('#').unwrap_or(&tag)))
    }

    fn tags(&mut self, kind: TagKind) -> Vec<String> {
        if !self.host.there() {
            return Vec::new();
        }
        crate::command::suggest::registry_tags(tag_folder(kind))
    }

    fn registry(&mut self, name: String) -> Result<Vec<String>, Error> {
        if !self.host.there() {
            return Err("there is no server yet: ask in enable or later".into());
        }
        if name.strip_prefix("minecraft:").unwrap_or(&name) == "dimension" {
            return Ok(self.dimensions().into_iter().map(|d| d.id).collect());
        }
        Ok(super::known::registry(&name)?)
    }

    fn commands(&mut self, player: Option<i32>) -> Vec<KnownCommand> {
        self.lightly().known_commands(player)
    }

    fn has_tag(&mut self, kind: TagKind, id: String, tag: String) -> bool {
        if !self.host.there() {
            return false;
        }
        // (A block's state names its block first.)
        let id = id.split('[').next().unwrap_or("");
        let id = recipes::full_id(&match kind {
            TagKind::Item => own_names::item(id),
            TagKind::Block => own_names::block(id),
            _ => id.into(),
        });
        let tag = recipes::full_id(tag.strip_prefix('#').unwrap_or(&tag));
        let own = matches!(kind, TagKind::Item).then(|| super::content::get().and_then(|c| Some(c.stack(c.item(&id)?, 1)))).flatten();
        own.map_or_else(|| crate::game::predicate::in_tag(tag_folder(kind), &tag, &id), |s| s.in_tag(&tag))
    }

    fn clicked(&mut self) -> Option<BlockClick> {
        // (Before API 0.96 it told of clicks on blocks alone.)
        if self.older.is_some_and(|v| v < 96) && self.lightly().aimed() {
            return None;
        }
        self.lightly().clicked()
    }

    fn get_origin(&mut self) -> Origin {
        self.lightly().origin()
    }

    fn other_half(&mut self, pos: BlockPos, block: String) -> Option<BlockPos> {
        self.lightly().other_half(pos, &block)
    }

    fn get_block_info(&mut self, block: String) -> Option<BlockInfo> {
        self.knowing().block_info(&block)
    }

    fn block_boxes(&mut self, block: String, kind: BlockBoxesKind) -> Option<Vec<BlockBox>> {
        self.lightly().block_boxes(&block, kind)
    }

    fn show_cracks(&mut self, pos: BlockPos, progress: Option<f32>) -> Result<(), Error> {
        if progress.is_some_and(|p| !p.is_finite()) {
            return Err("progress must be a number".into());
        }
        Ok(self.changing(pos).show_cracks(pos, progress.map(|p| p.clamp(0.0, 1.0)))?)
    }

    fn spawn_location(&mut self) -> Location {
        self.knowing().spawn_location()
    }

    fn set_spawn_location(&mut self, to: Location) -> Result<(), Error> {
        if !sane(to) {
            return Err("not a place".into());
        }
        Ok(self.host().set_spawn_location(to)?)
    }

    fn get_border(&mut self, dimension: Dimension) -> Option<Border> {
        self.host().border(dimension)
    }

    fn set_border(&mut self, dimension: Dimension, border: Border) -> Result<(), Error> {
        check_border(&border)?;
        Ok(self.host().set_border(dimension, &border)?)
    }

    fn player_border(&mut self, player: i32) -> Option<Border> {
        self.meeting(player).player_border(player)
    }

    fn set_player_border(&mut self, player: i32, border: Option<Border>) -> Result<(), Error> {
        border.as_ref().map_or(Ok(()), check_border)?;
        self.host().set_player_border(player, border.as_ref())?;
        self.did(Deed::Border(player), border.is_some());
        Ok(())
    }

    fn roll_loot(&mut self, table: String, at: Location, who: Option<i32>, luck: f32) -> Result<Vec<ItemStack>, Error> {
        if !sane(at) || !luck.is_finite() {
            return Err("not a place, or not a number for the luck".into());
        }
        Ok(self.host().roll_loot(&table, at, who, luck)?)
    }

    fn time_of_day(&mut self, dimension: Option<Dimension>) -> u32 {
        self.lightly().time_of_day(dimension)
    }

    fn day(&mut self, dimension: Option<Dimension>) -> u64 {
        self.lightly().day(dimension)
    }

    fn set_time_of_day(&mut self, ticks: Option<u32>, dimension: Option<Dimension>) -> Result<(), Error> {
        Ok(self.host().set_time_of_day(ticks.map(|t| t % 24000), dimension)?)
    }

    fn game_time(&mut self) -> u64 {
        self.lightly().game_time()
    }

    fn get_weather(&mut self, dimension: Option<Dimension>) -> Weather {
        self.lightly().weather(dimension)
    }

    fn biome_looks(&mut self) -> Vec<BiomeLook> {
        self.host().biome_looks()
    }

    fn set_biome_looks(&mut self, looks: Vec<(String, Option<String>)>) -> Result<(), Error> {
        let what = crate::data::biome_looks::find(&looks)?;
        self.host().wear_looks(&what);
        for (biome, look) in what {
            self.did(Deed::BiomeLook(biome), look != 0);
        }
        Ok(())
    }

    fn set_weather(&mut self, weather: Option<Weather>, duration: Option<u32>, dimension: Option<Dimension>) -> Result<(), Error> {
        Ok(self.host().set_weather(weather, duration.map(|d| d.clamp(1, 1_000_000)), dimension)?)
    }

    fn game_rule(&mut self, name: String, dimension: Option<Dimension>) -> Option<String> {
        self.lightly().game_rule(&name, dimension)
    }

    fn set_game_rule(&mut self, name: String, value: Option<String>, dimension: Option<Dimension>) -> Result<(), Error> {
        self.may(Power::Settings)?;
        Ok(self.host().set_game_rule(&name, value.as_deref(), dimension)?)
    }

    fn get_difficulty(&mut self, dimension: Option<Dimension>) -> Difficulty {
        self.lightly().difficulty(dimension)
    }

    fn set_difficulty(&mut self, difficulty: Option<Difficulty>, dimension: Option<Dimension>) -> Result<(), Error> {
        self.may(Power::Settings)?;
        Ok(self.host().set_difficulty(difficulty, dimension)?)
    }

    fn explode(&mut self, at: Location, power: f32, fire: bool, break_blocks: bool, by: Option<i32>) -> Result<(), Error> {
        a_place(at)?;
        a_number(power)?;
        // Vanilla's biggest (the wither's birth) is 7; much more only stalls the tick. What it
        // takes depends on who stands there: a slime 50 blocks wide takes a second.
        if power > 0.0 {
            let power = power.min(32.0);
            let began = Instant::now();
            // (Whose it is may be anywhere, and hears of what it did. What comes of broken blocks goes as far as in `changing`.)
            let far = power as f64 * 2.0 + if break_blocks || fire { 48.0 } else { 0.0 };
            let host = if by.is_none() { self.around(at.dimension, [at.x, at.z], far) } else { self.host() };
            let r = host.explode(at, power, fire, break_blocks, by);
            self.not_mine(began);
            r?;
        }
        Ok(())
    }

    fn make_vibration(&mut self, at: Location, event: String, by: Option<i32>) -> Result<(), Error> {
        if !sane(at) {
            return Err("that is nowhere".into());
        }
        Ok(self.around(at.dimension, [at.x, at.z], 48.0).make_vibration(at, &event, by)?)
    }

    fn strike_lightning(&mut self, at: Location, effect_only: bool) -> Result<(), Error> {
        a_place(at)?;
        Ok(self.around(at.dimension, [at.x, at.z], 16.0).strike_lightning(at, effect_only)?)
    }

    fn play_sound(&mut self, sound: String, at: Location, volume: f32, pitch: f32, only: Option<Vec<i32>>) -> Result<(), Error> {
        self.sound_by(None, sound, at, volume, pitch, only)
    }

    fn play_sound_as(&mut self, category: SoundCategory, sound: String, at: Location, volume: f32, pitch: f32, only: Option<Vec<i32>>) -> Result<(), Error> {
        self.sound_by(Some(category), sound, at, volume, pitch, only)
    }

    fn shape_sounds(&mut self, player: i32, on: bool) -> Result<(), Error> {
        self.not_in_a_job()?;
        if on {
            self.meeting(player).shape_sounds(player)?;
            self.shapes.insert(player);
            self.hears_again(Ev::Sounds, true);
        } else {
            self.shapes.remove(&player);
        }
        Ok(())
    }

    fn stop_sound(&mut self, player: i32, sound: Option<String>) -> Result<(), Error> {
        self.here(player)?;
        let sound = match sound {
            // (What cannot be a sound is not heard.)
            Some(s) => match self.sound_name(&s) {
                Some(s) => Some(s),
                None => return Ok(()),
            },
            None => None,
        };
        self.host().stop_sound(player, sound.as_deref());
        Ok(())
    }

    fn spawn_particle(&mut self, particle: String, at: Location, count: u32, spread: Vec3, speed: f32, only: Option<Vec<i32>>) -> Result<(), Error> {
        self.show_particles(super::Particles { particle: &particle, at, count, spread, speed, far: false }, only)
    }

    fn spawn_particle_far(&mut self, particle: String, at: Location, count: u32, spread: Vec3, speed: f32, only: Option<Vec<i32>>) -> Result<(), Error> {
        self.show_particles(super::Particles { particle: &particle, at, count, spread, speed, far: true }, only)
    }

    fn set_block_effects(&mut self, blocks: String, effects: Vec<BlockEffect>) -> Result<(), Error> {
        let id = self.id.clone();
        Ok(self.lightly().set_block_effects(&id, &blocks, effects)?)
    }

    fn refuse(&mut self, message: String) {
        if self.used.is_some() {
            self.lightly().refuse(&message);
        }
    }

    fn command_values(&mut self) -> Vec<CommandGiven> {
        self.used.as_ref().map(|u| u.values.clone()).unwrap_or_default()
    }

    fn command_place(&mut self) -> Option<Location> {
        self.used.as_ref().map(|u| u.place)
    }

    fn set_command_names(&mut self, name_list: String, names: Vec<String>) -> Result<(), Error> {
        self.not_in_a_job()?;
        let names = super::typed::names(&name_list, names)?;
        let list = super::typed::list_name(&self.id, &name_list);
        self.host().set_command_names(list, names);
        Ok(())
    }

    fn register_command(&mut self, spec: CommandSpec) -> Result<(), Error> {
        self.not_in_a_job()?;
        super::typed::check(&spec.forms)?;
        let spec = CommandSpec { name: spec.name.to_ascii_lowercase(), aliases: spec.aliases.iter().map(|a| a.to_ascii_lowercase()).collect(), ..spec };
        for n in std::iter::once(&spec.name).chain(spec.aliases.iter()) {
            if !valid_name(n) {
                return Err(format!("\"{n}\" is not a valid command name (lowercase letters, digits, - and _)").into());
            }
            if n == "plugins" || n == "perm" || n == "crosssave" || n == "replay" || n == "watch" {
                return Err(format!("/{n} belongs to the server").into());
            }
        }
        if let Some(node) = &spec.permission {
            self.own_node(node)?;
            if node.ends_with('*') {
                return Err(format!("\"{node}\" is a wildcard: a command needs one permission by its own name").into());
            }
            // A node the plugin has not declared gets the command's level as its default.
            if !self.permissions.iter().any(|p| &p.node == node) {
                self.permissions.push(PermissionSpec { node: node.clone(), description: format!("Use /{}", spec.name), default_level: spec.op_level.min(4) });
            }
        }
        self.commands.retain(|c| c.name != spec.name);
        self.commands.push(spec);
        self.commands_dirty = true;
        Ok(())
    }

    fn register_permission(&mut self, spec: PermissionSpec) -> Result<(), Error> {
        self.not_in_a_job()?;
        self.own_node(&spec.node)?;
        if spec.node.ends_with('*') {
            return Err(format!("\"{}\" is a wildcard: declare each permission by its own name", spec.node).into());
        }
        let spec = PermissionSpec { default_level: spec.default_level.min(4), description: spec.description.chars().take(256).collect(), ..spec };
        self.permissions.retain(|p| p.node != spec.node);
        self.permissions.push(spec);
        self.commands_dirty = true;
        Ok(())
    }

    fn has_permission(&mut self, player: i32, node: String) -> bool {
        self.meeting(player).has_permission(player, &node)
    }

    fn member_has_permission(&mut self, uuid: String, node: String) -> bool {
        self.lightly().member_has_permission(&uuid, &node)
    }

    fn groups(&mut self) -> Vec<PlayerGroup> {
        self.lightly().groups()
    }

    fn set_group(&mut self, group: PlayerGroup) -> Result<(), Error> {
        self.may(Power::Operators)?;
        Ok(self.host().set_group(group)?)
    }

    fn remove_group(&mut self, name: String) -> Result<bool, Error> {
        self.may(Power::Operators)?;
        Ok(self.host().remove_group(&name))
    }

    fn member(&mut self, uuid: String) -> GroupMember {
        let nobody = || GroupMember { uuid: uuid.clone(), name: String::new(), groups: Vec::new(), permissions: Vec::new(), values: Vec::new() };
        self.lightly().member(&uuid).unwrap_or_else(nobody)
    }

    fn set_member(&mut self, member: GroupMember) -> Result<(), Error> {
        self.may(Power::Operators)?;
        Ok(self.host().set_member(member)?)
    }

    fn endings(&mut self, uuid: String) -> Vec<(Grant, u64)> {
        self.lightly().endings(&uuid)
    }

    fn set_ending(&mut self, uuid: String, what: Grant, at: Option<u64>) -> Result<(), Error> {
        self.may(Power::Operators)?;
        Ok(self.host().set_ending(&uuid, what, at)?)
    }

    fn value(&mut self, uuid: String, name: String) -> Option<String> {
        self.lightly().value_of(&uuid, &name)
    }

    fn set_value(&mut self, uuid: String, name: String, value: Option<String>) -> Result<(), Error> {
        Ok(self.host().set_value(&uuid, &name, value.as_deref())?)
    }

    fn fill_in(&mut self, text: String, player: Option<i32>) -> String {
        let Some(shelf) = self.shelf.upgrade().filter(|_| text.contains('{')) else { return text };
        let began = Instant::now();
        let filled = shelf.fill_in(self.host.get(), self.depth + 1, &text, player);
        self.others += began.elapsed();
        self.not_mine(began);
        filled
    }

    fn register_word(&mut self, spec: WordSpec) -> Result<(), Error> {
        self.not_in_a_job()?;
        if !fill::valid(&spec.name) || !spec.name.starts_with(&format!("{}.", self.id)) {
            return Err(format!("\"{}\" is no word of this plugin: it starts with \"{}.\", then lowercase letters, digits, - and _ between dots", spec.name, self.id).into());
        }
        if self.words.len() >= WORDS && !self.words.contains_key(&spec.name) {
            return Err(format!("a plugin has at most {WORDS} words").into());
        }
        self.words.insert(spec.name, spec.description.chars().filter(|c| !c.is_control()).take(256).collect());
        Ok(())
    }

    fn known_words(&mut self) -> Vec<WordSpec> {
        let mut out = self.lightly().known_words();
        if let Some(shelf) = self.shelf.upgrade() {
            out.extend(shelf.known_words(Some(&self.words)));
        }
        out
    }

    fn run_command(&mut self, line: String) -> Vec<String> {
        match self.may(Power::Commands) {
            Ok(()) => {
                let out = self.commanding(&line, |h| h.run_command(&line));
                // (Few look at what came back, and a command that is none is always a mistake.)
                if let [why, .., at] = &out[..]
                    && at.ends_with("<--[HERE]")
                {
                    super::odd::say(format!("the command `{line}` cannot be run: {why} {at}"));
                }
                out
            }
            Err(why) => vec![why.message],
        }
    }

    fn run_quietly(&mut self, line: String) -> Result<Vec<String>, Error> {
        self.may(Power::Commands)?;
        Ok(self.commanding(&line, |h| h.run_quietly(&line))?)
    }

    fn run_command_as(&mut self, player: i32, line: String) -> Result<(), Error> {
        self.may(Power::Commands)?;
        self.here(player)?;
        self.build(|h| h.run_command_as(player, &line));
        Ok(())
    }

    fn show_form(&mut self, player: i32, form: Form) -> Result<u32, Error> {
        let plugin = self.id.clone();
        Ok(self.host().show_form(&plugin, player, form)?)
    }

    fn close_form(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.host().close_form(&plugin, player);
        Ok(())
    }

    fn set_menu_entry(&mut self, entry: MenuEntry) -> Result<(), Error> {
        if let Some(node) = &entry.permission {
            self.own_node(node)?;
        }
        let (plugin, texts) = (self.id.clone(), self.texts.clone());
        Ok(self.lightly().set_menu_entry(&plugin, entry, texts)?)
    }

    fn remove_menu_entry(&mut self, id: String) -> bool {
        let plugin = self.id.clone();
        self.lightly().remove_menu_entry(&plugin, &id)
    }

    fn show_server_menu(&mut self, player: i32) -> bool {
        self.meeting(player).show_server_menu(player)
    }

    fn show_menu(&mut self, player: i32, menu: ItemMenu) -> Result<u32, Error> {
        let plugin = self.id.clone();
        Ok(self.host().show_menu(&plugin, player, menu)?)
    }

    fn open_trades(&mut self, player: i32, title: String, offers: Vec<TradeOffer>) -> Result<u32, Error> {
        let plugin = self.id.clone();
        Ok(self.host().open_trades(&plugin, player, &title, &offers)?)
    }

    fn set_trades(&mut self, player: i32, offers: Vec<TradeOffer>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.host().set_trades(&plugin, player, &offers)?)
    }

    fn villager_trades(&mut self, entity: i32) -> Result<Vec<TradeOffer>, Error> {
        Ok(self.host().villager_trades(entity)?)
    }

    fn set_villager_trades(&mut self, entity: i32, offers: Vec<TradeOffer>) -> Result<(), Error> {
        Ok(self.host().set_villager_trades(entity, &offers)?)
    }

    fn set_menu_item(&mut self, player: i32, slot: u32, item: Option<ItemStack>) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).set_menu_item(&plugin, player, slot, item);
        Ok(())
    }

    fn set_menu_title(&mut self, player: i32, title: String, pictures: Vec<String>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.meeting(player).set_menu_title(&plugin, player, title, &pictures)?)
    }

    fn close_menu(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.host().close_menu(&plugin, player);
        Ok(())
    }

    fn menu_items(&mut self, player: i32) -> Vec<MenuItem> {
        let plugin = self.id.clone();
        self.host().menu_items(&plugin, player)
    }

    fn stash_items(&mut self, name: String) -> Result<Vec<MenuItem>, Error> {
        let plugin = self.id.clone();
        Ok(self.host().stash_items(&plugin, &name)?)
    }

    fn set_stash_item(&mut self, name: String, slot: u32, item: Option<ItemStack>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.host().set_stash_item(&plugin, &name, slot, item)?)
    }

    fn add_to_stash(&mut self, name: String, slots: u32, item: ItemStack) -> Result<Option<ItemStack>, Error> {
        let plugin = self.id.clone();
        Ok(self.host().add_to_stash(&plugin, &name, slots, item)?)
    }

    fn remove_stash(&mut self, name: String) -> Result<bool, Error> {
        let plugin = self.id.clone();
        Ok(self.host().remove_stash(&plugin, &name)?)
    }

    fn stashes(&mut self) -> Vec<String> {
        let plugin = self.id.clone();
        self.host().stashes(&plugin)
    }

    fn set_boss_bar(&mut self, player: i32, id: String, bar: BossBar) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("set-boss-bar", [&*bar.title]);
        let plugin = self.id.clone();
        self.meeting(player).set_boss_bar(&plugin, player, &id, &bar);
        Ok(())
    }

    fn remove_boss_bar(&mut self, player: i32, id: String) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).remove_boss_bar(&plugin, player, &id);
        Ok(())
    }

    fn set_mark(&mut self, player: i32, name: String, mark: Mark) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.lightly().set_mark(&plugin, player, &name, &mark)?)
    }

    fn remove_mark(&mut self, player: i32, name: String) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.lightly().remove_mark(&plugin, player, &name);
        Ok(())
    }

    fn set_disguise(&mut self, player: i32, disguise: Option<Disguise>) -> Result<(), Error> {
        let plugin = self.id.clone();
        self.host().set_disguise(&plugin, player, disguise.as_ref())?;
        self.did(Deed::Disguise(player), disguise.is_some());
        Ok(())
    }

    fn get_disguise(&mut self, player: i32) -> Option<Disguise> {
        self.meeting(player).disguise(player)
    }

    fn set_skin(&mut self, player: i32, skin: Option<NpcSkin>) -> Result<(), Error> {
        let plugin = self.id.clone();
        self.host().set_skin(&plugin, player, skin.as_ref())?;
        self.did(Deed::Skin(player), skin.is_some());
        Ok(())
    }

    fn skin(&mut self, player: i32) -> Option<NpcSkin> {
        self.meeting(player).skin(player)
    }

    fn skin_textures(&mut self, player: i32) -> Option<(String, Option<String>)> {
        self.meeting(player).skin_textures(player)
    }

    fn move_camera(&mut self, player: i32, shots: Vec<CameraShot>) -> Result<(), Error> {
        let plugin = self.id.clone();
        Ok(self.host().move_camera(&plugin, player, &shots)?)
    }

    fn release_camera(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.host().release_camera(&plugin, player);
        Ok(())
    }

    fn camera(&mut self, player: i32) -> Option<Location> {
        self.meeting(player).camera(player)
    }

    fn fade_screen(&mut self, player: i32, color: u32, fade_in: u32, stay: u32, fade_out: u32) -> bool {
        let there = self.host().fade_screen(player, color, [fade_in, stay, fade_out]);
        self.did(Deed::Fade(player), there);
        there
    }

    fn shake_camera(&mut self, player: i32, strength: f32, ticks: u32) -> Result<(), Error> {
        self.here(player)?;
        let strength = if strength.is_finite() { strength.clamp(0.0, 4.0) } else { 0.0 };
        self.meeting(player).shake_camera(player, strength, if strength > 0.0 { ticks.min(MOST_SHAKING) } else { 0 });
        self.did(Deed::Shaking(player), strength > 0.0 && ticks > 0);
        Ok(())
    }

    fn set_zoom(&mut self, player: i32, times: f32, ticks: u32) -> Result<(), Error> {
        self.here(player)?;
        let times = if times.is_finite() { times.clamp(1.0, 10.0) } else { 1.0 };
        self.meeting(player).set_zoom(player, times, ticks.min(200));
        self.did(Deed::Zoom(player), times > 1.0);
        Ok(())
    }

    fn set_spyglass(&mut self, player: i32, times: Option<f32>) -> Result<(), Error> {
        self.here(player)?;
        // (The game's own is one of 10.)
        let times = times.filter(|t| t.is_finite() && *t < 10.0).map(|t| t.max(1.0));
        self.meeting(player).set_spyglass(player, times);
        self.did(Deed::Spyglass(player), times.is_some());
        Ok(())
    }

    fn show_screen_effect(&mut self, player: i32, what: ScreenEffect) -> Result<(), Error> {
        self.here(player)?;
        self.meeting(player).show_screen_effect(player, what);
        Ok(())
    }

    fn set_sidebar(&mut self, player: i32, title: String, lines: Vec<String>) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("set-sidebar", lines.iter().chain([&title]).map(|t| &**t));
        let plugin = self.id.clone();
        self.meeting(player).set_sidebar(&plugin, player, &title, &lines);
        Ok(())
    }

    fn clear_sidebar(&mut self, player: i32) -> Result<(), Error> {
        self.here(player)?;
        let plugin = self.id.clone();
        self.meeting(player).clear_sidebar(&plugin, player);
        Ok(())
    }

    fn set_tab_list(&mut self, player: i32, header: String, footer: String) -> Result<(), Error> {
        self.here(player)?;
        super::odd::in_texts("set-tab-list", [&*header, &*footer]);
        self.meeting(player).set_tab_list(player, &header, &footer);
        Ok(())
    }

    fn show_toast(&mut self, player: i32, toast: Toast) -> Result<(), Error> {
        Ok(self.meeting(player).show_toast(player, &toast)?)
    }

    fn show_book(&mut self, player: i32, book: Book) -> Result<(), Error> {
        Ok(self.host().show_book(player, &book)?)
    }

    fn icon(&mut self, id: String) -> Option<String> {
        // Content is the same for the whole run, so this needs nothing of the game.
        let icons = content::get()?;
        icons.icon(&own_names::own(&id, |n| icons.icon(n).is_some())).map(String::from)
    }

    fn start_job(&mut self, name: String, input: Vec<u8>) -> Result<u32, Error> {
        self.not_in_a_job()?;
        let (Some((pool, maker)), Some(reads)) = (self.pool.clone(), self.lightly().reads()) else { return Err("the server is not running yet".into()) };
        if input.len() > jobs::DATA_MAX {
            return Err(format!("what it is to know is bigger than {} MiB", jobs::DATA_MAX >> 20).into());
        }
        let (info, dimensions) = (self.lightly().server_info(), self.lightly().dimensions());
        let seen = Seen { reads, info, dimensions };
        let (texts, peers, folder) = (self.texts.clone(), self.peers.clone(), self.folder.clone());
        let work = {
            let name = name.clone();
            move |line: &Line| {
                let state = State { job: Some((line.clone(), seen)), timeout: maker.job_time, texts, peers, folder, ..maker.state()? };
                maker.job(state, &name, &input)
            }
        };
        Ok(self.jobs.start(&pool, &self.id, name, work)?)
    }

    fn cancel_job(&mut self, job: u32) -> bool {
        self.jobs.cancel(job)
    }

    fn job_progress(&mut self, data: Vec<u8>) -> Result<(), Error> {
        let Some((line, _)) = &self.job else { return Err("this is no job".into()) };
        if data.len() > jobs::DATA_MAX {
            return Err(format!("that is more than {} MiB", jobs::DATA_MAX >> 20).into());
        }
        if line.say(News::Progress(data), Some(self.call_started + self.timeout)) { Ok(()) } else { Err("nobody listens any more".into()) }
    }

    fn hear_statistics(&mut self, names: Vec<String>) -> Result<(), Error> {
        self.not_in_a_job()?;
        self.counts = Some(counts::Rules::read(&names)?);
        self.hears_again(Ev::Statistics, true);
        Ok(())
    }

    fn hear(&mut self, event: String, hears: bool) -> Result<(), Error> {
        self.not_in_a_job()?;
        self.hears_again(event_named(&event)?, hears);
        Ok(())
    }

    fn hear_with(&mut self, event: String, items: Vec<String>) -> Result<(), Error> {
        self.not_in_a_job()?;
        let ev = event_named(&event)?;
        self.holding.set(ev, &items)?;
        self.hears_again(ev, true);
        Ok(())
    }

    fn hear_on(&mut self, event: String, blocks: Vec<String>) -> Result<(), Error> {
        self.not_in_a_job()?;
        let ev = event_named(&event)?;
        self.holding.set_blocks(ev, &blocks)?;
        self.hears_again(ev, true);
        Ok(())
    }

    fn schedule(&mut self, delay: u32, period: u32) -> u32 {
        let id = self.next_task;
        self.next_task = self.next_task.wrapping_add(1).max(1);
        self.timers.push(Timer { id, due: now_tick() + delay.max(1) as u64, period });
        id
    }

    fn cancel_task(&mut self, task: u32) {
        self.timers.retain(|t| t.id != task);
        self.alarms.cancel(task);
    }

    fn local_time(&mut self, moment: Option<u64>) -> ClockTime {
        let unix = moment.map_or_else(crate::wall::secs, |m| m.min(LAST_MOMENT) as i64);
        let ahead = crate::wall::ahead(unix);
        let shown = unix + ahead;
        let (days, rest) = (shown.div_euclid(86_400), shown.rem_euclid(86_400));
        let (year, month, day) = crate::wall::civil_from_days(days);
        ClockTime {
            year: year as i32,
            month: month as u8,
            day: day as u8,
            weekday: crate::wall::weekday_of(days) + 1,
            hour: (rest / 3600) as u8,
            minute: (rest / 60 % 60) as u8,
            second: (rest % 60) as u8,
            ahead: (ahead / 60) as i32,
        }
    }

    fn schedule_at(&mut self, times: Vec<String>) -> Result<u32, Error> {
        self.not_in_a_job()?;
        let times = crate::wall::read(&times)?;
        let id = self.next_task;
        self.alarms.add(id, times, crate::wall::secs())?;
        self.next_task = self.next_task.wrapping_add(1).max(1);
        Ok(id)
    }

    fn next_time(&mut self, times: Vec<String>) -> Result<Option<u64>, Error> {
        Ok(crate::wall::next(&crate::wall::read(&times)?, crate::wall::secs()).map(|at| at.max(0) as u64))
    }

    fn current_tick(&mut self) -> u64 {
        now_tick()
    }

    fn storage_get(&mut self, key: String) -> Option<String> {
        self.pretends();
        self.storage.get(&key).cloned()
    }

    fn storage_set(&mut self, key: String, value: String) -> Result<(), Error> {
        let real = !self.pretends();
        if real {
            self.not_in_a_job()?;
        }
        let old = self.storage.get(&key).map_or(0, |v| key.len() + v.len());
        let new = key.len() + value.len();
        if self.storage_bytes - old + new > STORAGE_MAX {
            return Err(format!("the store is full ({} MiB)", STORAGE_MAX >> 20).into());
        }
        self.storage_bytes = self.storage_bytes - old + new;
        self.storage.insert(key, value);
        self.storage_dirty |= real;
        Ok(())
    }

    fn storage_delete(&mut self, key: String) {
        let real = !self.pretends();
        if let Some(v) = self.storage.remove(&key) {
            self.storage_bytes -= key.len() + v.len();
            self.storage_dirty |= real;
        }
    }

    fn storage_keys(&mut self, prefix: String) -> Vec<String> {
        self.pretends();
        self.storage.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).map(|(k, _)| k.clone()).collect()
    }

    fn db_execute(&mut self, sql: String, params: Vec<DbValue>) -> Result<u64, Error> {
        let params: Vec<db::Value> = params.into_iter().map(db_in).collect();
        Ok(self.in_db(|db| db.execute(&sql, &params))?)
    }

    fn db_query(&mut self, sql: String, params: Vec<DbValue>) -> Result<DbRows, Error> {
        let params: Vec<db::Value> = params.into_iter().map(db_in).collect();
        let rows = self.in_db(|db| db.query(&sql, &params))?;
        Ok(DbRows { columns: rows.columns, rows: rows.rows.into_iter().map(|r| r.into_iter().map(db_out).collect()).collect() })
    }

    fn db_batch(&mut self, sql: String) -> Result<(), Error> {
        Ok(self.in_db(|db| db.batch(&sql))?)
    }

    fn db_last_insert_id(&mut self) -> i64 {
        self.db.as_ref().map_or(0, |d| d.last_insert_id())
    }

    fn http_send(&mut self, req: HttpRequest) -> Result<u32, Error> {
        self.not_in_a_job()?;
        self.may(Power::Network)?;
        if self.net_in_flight >= net::IN_FLIGHT_MAX {
            return Err(format!("{} requests are already under way: wait for an answer", net::IN_FLIGHT_MAX).into());
        }
        let number = self.net_next;
        let job = net::prepare(&self.net_policy, &self.id, number, &req.method, &req.url, req.headers, req.body, req.timeout_ms)?;
        let agent = self.net_agent.get_or_insert_with(|| net::agent(self.net_policy.clone(), &self.id)).clone();
        net::send(agent, job, self.net_done.0.clone())?;
        self.net_next = self.net_next.wrapping_add(1).max(1);
        self.net_in_flight += 1;
        Ok(number)
    }

    fn http_allowed(&mut self, url: String) -> bool {
        net::allowed(&self.net_policy, &self.id, &url)
    }

    fn socket_open(&mut self, url: String, headers: Vec<(String, String)>) -> Result<u32, Error> {
        self.not_in_a_job()?;
        self.may(Power::Network)?;
        Ok(self.sockets.open(&self.net_policy, &self.id, &url, headers)?)
    }

    fn socket_send(&mut self, socket: u32, message: SocketMessage) -> Result<(), Error> {
        let word = match message {
            SocketMessage::Text(t) => sockets::Word::Text(t),
            SocketMessage::Data(d) => sockets::Word::Data(d),
        };
        Ok(self.sockets.send(socket, word)?)
    }

    fn socket_close(&mut self, socket: u32, code: u16, reason: String) -> Result<(), Error> {
        Ok(self.sockets.close(socket, code, &reason)?)
    }

    fn tcp_connect(&mut self, host: String, port: u16, tls: bool) -> Result<u32, Error> {
        self.not_in_a_job()?;
        self.may(Power::Network)?;
        Ok(self.lines.connect(&self.net_policy, &self.id, &host, port, tls)?)
    }

    fn tcp_listen(&mut self, port: u16) -> Result<(), Error> {
        self.not_in_a_job()?;
        self.may(Power::Network)?;
        Ok(self.lines.listen(&self.net_policy, &self.id, port)?)
    }

    fn tcp_stop_listening(&mut self, port: u16) {
        self.lines.stop_listening(port)
    }

    fn tcp_send(&mut self, line: u32, data: Vec<u8>) -> Result<(), Error> {
        Ok(self.lines.send(line, data)?)
    }

    fn tcp_close(&mut self, line: u32) {
        self.lines.close(line)
    }

    fn web_address(&mut self) -> Option<String> {
        web::address(&self.id)
    }

    fn web_folder(&mut self, path: String, folder: String) -> Result<(), Error> {
        let root = self.storage_file.as_ref().and_then(|f| f.parent()).ok_or("the plugin has no folder here")?;
        Ok(web::site(&self.id).folder(&path, root, &folder)?)
    }

    fn web_page(&mut self, path: String, content_type: String, body: Option<Vec<u8>>) -> Result<(), Error> {
        Ok(web::site(&self.id).page(&path, &content_type, body)?)
    }

    fn ask(&mut self, who: String, question: String, details: String) -> Result<Option<String>, Error> {
        if question.len() + details.len() > ASK_MAX {
            return Err(format!("the question is bigger than {} MiB", ASK_MAX >> 20).into());
        }
        if self.depth + 1 >= ASK_DEEP {
            return Err(format!("{ASK_DEEP} plugins wait for each other's answers already").into());
        }
        let Some(shelf) = self.shelf.upgrade() else { return Ok(None) };
        let began = Instant::now();
        let r = shelf.ask(self, &who, &question, &details);
        self.not_mine(began);
        Ok(r?)
    }

    fn publish(&mut self, topic: String, payload: String) -> Result<(), Error> {
        self.not_in_a_job()?;
        if topic.len() + payload.len() > MESSAGE_MAX {
            return Err(format!("a message is at most {} KiB long", MESSAGE_MAX >> 10).into());
        }
        if self.outbox.len() >= OUTBOX_MAX {
            return Err(format!("{OUTBOX_MAX} messages of this plugin wait to be sent already").into());
        }
        self.outbox.push((topic, payload));
        Ok(())
    }
}

/// A place a plugin may name: finite and inside the world.
fn db_in(v: DbValue) -> db::Value {
    match v {
        DbValue::Null => db::Value::Null,
        DbValue::Integer(n) => db::Value::Integer(n),
        DbValue::Real(f) => db::Value::Real(f),
        DbValue::Text(t) => db::Value::Text(t),
        DbValue::Blob(b) => db::Value::Blob(b),
    }
}

fn db_out(v: db::Value) -> DbValue {
    match v {
        db::Value::Null => DbValue::Null,
        db::Value::Integer(n) => DbValue::Integer(n),
        db::Value::Real(f) => DbValue::Real(f),
        db::Value::Text(t) => DbValue::Text(t),
        db::Value::Blob(b) => DbValue::Blob(b),
    }
}

/// Most places a plugin looks for at once.
const FINDS_MAX: u32 = 4;
/// The most chunks a job looks at from afar at once.
const AFAR_MAX: usize = 64;
/// The number of a `find-place`, and what it found.
type Found = (u32, Option<FoundPlace>);

fn check_border(b: &Border) -> Result<(), String> {
    let size = |s: f64| (1.0..=59_999_968.0).contains(&s);
    if !size(b.size) || b.moves.is_some_and(|m| !size(m.to)) {
        return Err("a border is 1 to 59999968 blocks wide".into());
    }
    if ![b.center_x, b.center_z].iter().all(|c| c.abs() <= 29_999_984.0) {
        return Err("a border's middle is no further out than 29999984".into());
    }
    if ![b.safe_blocks, b.damage_per_block].iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err("the harm past a border, and how far it is safe, are 0 or more".into());
    }
    Ok(())
}

fn sane(l: Location) -> bool {
    [l.x, l.y, l.z].iter().all(|v| v.is_finite() && v.abs() < 30_000_000.0) && l.yaw.is_finite() && l.pitch.is_finite()
}

fn a_place(l: Location) -> Result<(), Error> {
    if sane(l) { Ok(()) } else { Err(fails::NOWHERE.into()) }
}

fn a_number(n: f32) -> Result<(), Error> {
    if n.is_finite() { Ok(()) } else { Err(fails::NO_NUMBER.into()) }
}

/// A way something flies in, no faster than clients (and vanilla) believe it.
fn a_way(v: Vec3) -> Result<Vec3, Error> {
    if ![v.x, v.y, v.z].iter().all(|c| c.is_finite()) {
        return Err(fails::NO_NUMBER.into());
    }
    let c = |c: f64| c.clamp(-10.0, 10.0);
    Ok(Vec3 { x: c(v.x), y: c(v.y), z: c(v.z) })
}

impl bindings::flint::plugin::types::Host for State {}

#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;
