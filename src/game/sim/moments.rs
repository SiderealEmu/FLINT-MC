//! A helper hands everything it has over to the lead as it is between two ticks, about once a second
//! (`cluster::shelf`), and a lead to the machine that stands in for it (`cluster::twin`). When one dies, all it had
//! goes on from there.
//!
//! The game stands still only to gather what is in memory. Packing and sending it is done beside it, as for a
//! backup.

use super::*;
use crate::cluster::keeper::Keeper;
use crate::cluster::owners::Move;
use crate::cluster::{Carried, Seat};
use crate::nbt::Compound;
use crate::world::held::Held;
use crate::world::region::{Raw, RegionStore};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::time::Instant;

/// How far the moments are apart at least,
const APART: Duration = Duration::from_secs(1);
/// and at most.
const AT_MOST: Duration = Duration::from_secs(10);
/// So many times as long as the game stands still for one it goes on before the next,
const GAME: u32 = 50;
/// and so many times as long as another thread is busy with it.
const BESIDE: u32 = 4;
/// What a lead has of the world as a whole goes along this often: it is in many small files.
const WHOLE: Duration = Duration::from_secs(10);

pub(super) struct State {
    /// When the last one began, and how long the game stood still for it.
    last: (Instant, Duration),
    /// How long it took beside the game, in microseconds.
    beside: Arc<AtomicU64>,
    /// Patches that are all saved and gone from here, which the lead hears after that.
    pub parting: Vec<(Move, Vec<Carried>)>,
    /// Somebody waits for one, and is told when it is there.
    asked: bool,
    tell: bool,
    /// Land was here when it was looked at last.
    had: bool,
    /// When the small files went along last (the lead's).
    files: Option<Instant>,
    /// The machine that was told last (the lead's).
    twin: u32,
}

impl Default for State {
    fn default() -> State {
        State { last: (Instant::now(), Duration::ZERO), beside: Arc::default(), parting: Vec::new(), asked: false, tell: false, had: false, files: None, twin: 0 }
    }
}

type Strays = Vec<((i32, i32), Vec<Compound>)>;

/// All there is at one moment, on its way to the lead.
struct Parcel {
    /// The world's folder, in which everything has its path.
    world: PathBuf,
    held: Vec<Held>,
    /// What is in no chunk that is loaded, by the folder of the dimension's entities.
    strays: Vec<(PathBuf, Strays)>,
    players: Vec<(Uuid, Box<dyn FnOnce() -> Compound + Send>)>,
    /// Ends when what was written of entities before the moment is written.
    written: std::sync::mpsc::Receiver<()>,
    stores: Vec<Arc<parking_lot::Mutex<RegionStore>>>,
    /// It goes to the world's disk. (Else that has to be told as well, some time.)
    for_good: bool,
}

fn named(world: &Path, dir: &Path) -> Option<Arc<str>> {
    let names: Option<Vec<&str>> = dir.strip_prefix(world).ok()?.iter().map(|n| n.to_str()).collect();
    Some(names?.join("/").into())
}

impl Parcel {
    fn send(mut self, h: &dyn Keeper) {
        let _ = self.written.recv();
        // (Statistics and advancements: a thread of their own writes them.)
        crate::files::settle(false);
        for (uuid, data) in std::mem::take(&mut self.players) {
            if let Some(p) = player::data_path(Path::new(""), &uuid).to_str() {
                h.file(&p.replace('\\', "/"), &crate::world::gzip_nbt(&data()), false);
            }
        }
        for w in &mut self.held {
            let Some(folder) = named(&self.world, &w.store().0) else { continue };
            for c in std::mem::take(&mut w.chunks) {
                let raw = w.pack(&c).inspect_err(|e| log::error!("saving chunk {} {} failed: {e}", c.pos.x, c.pos.z)).ok();
                if let Some(raw) = &raw {
                    h.chunk(&folder, (c.pos.x, c.pos.z), raw, false);
                }
                if self.for_good || raw.is_none() {
                    w.is_kept(&c, raw.is_some());
                }
            }
        }
        for (dir, strays) in std::mem::take(&mut self.strays) {
            let Some(folder) = named(&self.world, &dir) else { continue };
            let store = RegionStore::shared(&dir);
            for ((x, z), more) in strays {
                let there = store.lock().read(x, z).ok().flatten();
                let mut all = there.map_or_else(Vec::new, |b| mob::store::entities(&b));
                all.extend(more);
                let mut buf = Vec::new();
                crate::nbt::write_root(&mob::store::chunk(x, z, all), &mut buf);
                if let Ok(raw) = Raw::pack(&buf) {
                    h.chunk(&folder, (x, z), &raw, false);
                }
            }
        }
        for w in &self.held {
            let Some(folder) = named(&self.world, &w.store().0) else { continue };
            for (pos, raw) in w.begun() {
                h.chunk(&folder, (pos.x, pos.z), &raw, false);
            }
        }
    }
}

impl Sim {
    /// The lead wants to have everything as it is now. `tell`: and waits until it has.
    pub(super) fn wants_moment(&mut self, tell: bool) {
        self.moments.asked = true;
        self.moments.tell |= tell;
    }

    /// The same as `look_for_moment`, for whoever has no seat at hand.
    pub(super) fn look_for_moment_now(&mut self) {
        if let Some(seat) = self.s.seat.clone() {
            self.look_for_moment(&seat);
        }
    }

    /// Between two ticks: is it time for the next one?
    pub(super) fn look_for_moment(&mut self, seat: &Arc<Seat>) {
        let (h, twin): (Arc<dyn Keeper>, _) = match (seat.helper(), seat.lead().and_then(|l| l.twin())) {
            (Some(h), _) => (h.clone(), None),
            (_, Some(t)) => (t.clone(), Some(t)),
            _ => return,
        };
        if let Some(t) = twin.as_ref().filter(|t| t.machine != self.moments.twin) {
            // (Another one: it has heard of nothing yet.)
            self.moments.twin = t.machine;
            self.moments.files = None;
            self.worlds.open().iter().for_each(|w| w.tell_anew());
        }
        let has = twin.is_some() || self.has_anything();
        let m = &self.moments;
        let beside = Duration::from_micros(m.beside.load(Ordering::Relaxed));
        let apart = (m.last.1 * GAME).max(beside * BESIDE).clamp(APART, AT_MOST);
        // (Once more after the last land is gone: then there is nothing left that could be lost.)
        let due = m.asked || !m.parting.is_empty() || (has || m.had) && m.last.0.elapsed() >= apart;
        if !due || !h.cut().begins() {
            return;
        }
        let started = Instant::now();
        let files = twin.is_some() && self.moments.files.is_none_or(|t| t.elapsed() >= WHOLE);
        if files {
            self.moments.files = Some(started);
        }
        h.moment();
        let parcel = self.everything_now(&*h, twin.is_none(), files);
        let m = &mut self.moments;
        m.last = (started, started.elapsed());
        m.had = has;
        m.asked = false;
        let (parting, tell, beside) = (std::mem::take(&mut m.parting), std::mem::take(&mut m.tell), m.beside.clone());
        log::debug!("A moment took the game {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        let seat = seat.clone();
        let run = move || {
            let began = Instant::now();
            let stores = parcel.stores.clone();
            parcel.send(&*h);
            h.whole();
            stores.iter().for_each(|s| s.lock().is_late(false));
            parting.into_iter().for_each(|(v, players)| seat.left(v, players));
            if let Some(h) = seat.helper().filter(|_| tell) {
                h.saved();
            }
            h.cut().is_over();
            beside.store(began.elapsed().as_micros() as u64, Ordering::Relaxed);
        };
        std::thread::Builder::new().name("flint-moment".into()).spawn(run).expect("a thread that saves");
    }

    /// `files`: also what is of no place.
    fn everything_now(&mut self, h: &dyn Keeper, for_good: bool, files: bool) -> Parcel {
        let world = self.worlds.overworld.dir.clone();
        let (done, written) = std::sync::mpsc::channel();
        let mut strays = Vec::new();
        let mut stores = Vec::new();
        if for_good || files {
            self.adv_save_all();
            self.stats_save_all();
        }
        if !for_good {
            // (Not as seldom as the rest: what somebody has paid with is there, or both are not.)
            self.cmd.scores.save();
            self.cmd.storage.save();
            self.cmd.bars.save();
        }
        if files {
            self.save_maps();
            self.rules.save();
            self.sequences.save(&self.world.dir);
            self.save_time();
            self.save_cmd();
        }
        // (Also of those who have just left.)
        self.write_aways(true);
        self.each_level(|s| {
            if s.on_stage() {
                return;
            }
            let more = s.write_mobs(false);
            let dir = s.world.entities_dir();
            if !more.is_empty() {
                strays.push((dir.clone(), more));
            }
            if let Some(store) = &s.mobs.store {
                store.is_late(done.clone());
                stores.extend([dir.with_file_name("poi"), dir].iter().map(|d| RegionStore::shared(d)));
            }
            s.save_level();
        });
        let players = self.players.all().map(|p| (p.snap.uuid, Box::new(p.save_later()) as Box<dyn FnOnce() -> Compound + Send>)).collect();
        let held: Vec<Held> = self.worlds.open().iter().map(|w| w.hold_news()).collect();
        stores.extend(held.iter().map(|w| w.store().1));
        h.cut().goes_on();
        Parcel { world, held, strays, players, written, stores, for_good }
    }
}
