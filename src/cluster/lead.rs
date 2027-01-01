//! The lead: keeps the list of who owns what, has the world's disk, and sets the pace.
//!
//! Whatever is said about land is said while the list is locked, so that everybody hears it in the order it
//! happened. Nobody waits for anything with that lock.

use super::depot::{is_land, is_players};
use super::owners::{LEAD, Machine, Move, Owners, Tile};
use super::words::{Typed, Begin, Down, Out, Up, ends, hear};
use super::{Carried, Files, Note, Order, Seat, Side};
use crate::game::{Event, Shared};
use crate::link::frames::Pipe;
use crate::link::machines::Machines;
use crate::replay::codec::Bytes;
use crate::world::deeds::Office;
use crate::world::dim::Dim;
use crate::world::region::{Raw, RegionStore};
use crate::world::Worlds;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Result};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, OnceLock, Weak, mpsc as std_mpsc};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

/// How often it looks whether a patch could move to where there is more room.
const LOOKS: Duration = Duration::from_secs(2);
/// So long helpers may take to save all they have when the world ends.
const FAREWELL: Duration = Duration::from_secs(30);
/// So long a helper may take for a tick before it is given up.
const PATIENCE: Duration = Duration::from_secs(20);

/// Who wants land of somebody else is heard of first, and where they are right after that.
const A_MOMENT: Duration = Duration::from_millis(60);

struct Peer {
    out: Out<Down>,
    /// It has its world, and ticks with the others.
    ready: bool,
    /// The last tick it said it has done.
    done: u64,
    /// It has players, or land.
    awake: bool,
    /// Where it lets doors in.
    doors: Option<SocketAddr>,
    /// Who waits until it has saved everything.
    saves: Option<std_mpsc::Sender<()>>,
}

/// What a helper's settings come from.
pub struct Basis {
    pub settings: String,
    pub view_distance: u32,
    pub difficulty: String,
    pub hardcore: bool,
}

impl Basis {
    pub fn of(cfg: &crate::config::Config, plugins: bool) -> std::result::Result<Basis, String> {
        if plugins {
            return Err("plugins see one machine only, so a world with plugins stays on one for now".into());
        }
        Ok(Basis { settings: cfg.without_secrets()?, view_distance: cfg.view_distance, difficulty: cfg.difficulty.clone(), hardcore: cfg.hardcore })
    }
}

pub struct Lead {
    owners: Mutex<Owners>,
    /// (Never locked around `owners`, only within.)
    peers: Mutex<BTreeMap<Machine, Peer>>,
    next: Mutex<Machine>,
    /// The tick that began last.
    went: AtomicU64,
    pub(super) worlds: Arc<OnceLock<Arc<Worlds>>>,
    notes: std_mpsc::Sender<Note>,
    orders: mpsc::UnboundedSender<Order>,
    basis: Basis,
    /// Those helpers have asked for, by their folders.
    stores: Mutex<BTreeMap<String, Arc<Mutex<RegionStore>>>>,
    /// Somebody wants land of somebody else.
    wishes: Notify,
    /// A helper has done its tick, or is gone.
    bell: Notify,
    /// The ways to the helpers, for the players who are connected to this machine.
    ways: OnceLock<Arc<Machines>>,
}

impl Lead {
    /// This machine has the world, and others may come.
    pub fn seat(basis: Basis) -> Arc<Seat> {
        let worlds = Arc::new(OnceLock::new());
        let (orders, ordered) = mpsc::unbounded_channel();
        let notes = super::mailman(worlds.clone(), orders.clone());
        let mut owners = Owners::default();
        owners.join(LEAD);
        let lead = Arc::new(Lead { owners: Mutex::new(owners), peers: Default::default(), next: Mutex::new(LEAD), went: AtomicU64::new(0), worlds, notes, orders, basis, stores: Default::default(), wishes: Notify::new(), bell: Notify::new(), ways: OnceLock::new() });
        tokio::spawn(clerk(Arc::downgrade(&lead)));
        Arc::new(Seat::new(Side::Lead(lead), ordered))
    }

    /// Somebody hears something about land. (With the owners locked.)
    fn say(&self, m: Machine, what: Note) {
        if m == LEAD {
            let _ = self.notes.send(what);
        } else if let Some(p) = self.peers.lock().get(&m) {
            let _ = p.out.send(match what {
                Note::Given(t) => Down::Given(t),
                Note::Give(v) => Down::Give(v),
                Note::Go { tick, shared } => Down::Go { tick, shared },
                Note::Else(_) => return,
            });
        }
    }

    fn give(&self, all: Vec<(Machine, Tile)>) {
        let mut by: BTreeMap<Machine, Vec<Tile>> = BTreeMap::new();
        all.into_iter().for_each(|(m, t)| by.entry(m).or_default().push(t));
        by.into_iter().for_each(|(m, t)| self.say(m, Note::Given(t)));
    }

    /// Returns what is theirs at once.
    fn ask(&self, m: Machine, tiles: &[Tile], from: Option<Tile>, tell: bool) -> Vec<Tile> {
        let mut o = self.owners.lock();
        let got = o.ask(m, tiles, from);
        if got.len() < tiles.len() {
            self.wishes.notify_one();
        }
        if tell && !got.is_empty() {
            self.say(m, Note::Given(got.clone()));
        }
        got
    }

    fn back(&self, m: Machine, tiles: &[Tile]) {
        let mut o = self.owners.lock();
        let all = o.back(m, tiles);
        self.give(all);
        self.wishes.notify_one();
    }

    /// A patch is ready to be somebody else's.
    pub(super) fn left(&self, from: Machine, v: &Move, players: Vec<Carried>) {
        let mut o = self.owners.lock();
        let ours = o.moved(from, v.to, &v.land);
        if !ours.is_empty() {
            self.say(v.to, Note::Given(ours));
        }
        // (Its new machine is gone: they stay with this one.)
        let to = if v.to == LEAD || self.peers.lock().contains_key(&v.to) { v.to } else { LEAD };
        if !players.is_empty() {
            let _ = self.orders.send(Order::Sent(players.iter().map(|c| c.id).collect()));
            crate::link::machine::moved(&players, to);
            if let Some(w) = self.ways.get() {
                w.moved(players, to);
            }
        }
        self.wishes.notify_one();
    }

    /// The game here, whose players may have to go to others.
    pub fn leads(&self, ways: Arc<Machines>) {
        let _ = self.ways.set(ways);
    }

    /// All doors hear which helpers there are.
    fn tell_doors(&self) {
        let all: BTreeMap<Machine, SocketAddr> = self.peers.lock().iter().filter_map(|(m, p)| Some((*m, p.doors?))).collect();
        if let Some(w) = self.ways.get() {
            w.know(all.clone());
        }
        crate::link::machine::machines(&all);
    }

    pub(super) fn about(&self, m: Machine, players: Vec<Tile>, pinned: Vec<Tile>) {
        let goes = m != LEAD && !pinned.is_empty();
        self.owners.lock().about(m, players, pinned);
        if goes {
            self.wishes.notify_one();
        }
    }

    /// Whether somebody is on another machine.
    pub fn others_awake(&self) -> bool {
        self.peers.lock().values().any(|p| p.ready && p.awake)
    }

    pub fn is_alone(&self) -> bool {
        self.peers.lock().is_empty()
    }

    /// The players of all machines hear this, but those of one that have heard it already.
    pub fn tell(&self, but: Option<Machine>, e: &Arc<Event>) {
        self.peers.lock().iter().filter(|(m, p)| p.ready && Some(**m) != but).for_each(|(_, p)| _ = p.out.send(Down::Tell(e.clone())));
    }

    /// Only those of one machine,
    pub fn tell_only(&self, m: Machine, e: Arc<Event>) {
        self.put(m, Down::Tell(e));
    }

    /// or one of them.
    pub fn to(&self, m: Machine, id: i32, e: Arc<Event>) {
        self.put(m, Down::To(id, e));
    }

    /// Something that was typed elsewhere, and is done there.
    pub fn run(&self, m: Machine, t: Typed) {
        self.put(m, Down::Run(t.into()));
    }

    pub fn send_away(&self, m: Machine, who: Uuid) {
        self.put(m, Down::SendAway(who));
    }

    /// What changed on the scoreboard, also for the one it comes from: then it knows that this is through.
    pub fn scores(&self, t: &crate::game::ScoresTold) {
        self.peers.lock().values().filter(|p| p.ready).for_each(|p| _ = p.out.send(Down::Scores(t.clone().into())));
    }

    pub fn scores_for(&self, m: Machine, t: crate::game::ScoresTold) {
        self.put(m, Down::Scores(t.into()));
    }

    fn put(&self, m: Machine, d: Down) {
        if let Some(p) = self.peers.lock().get(&m) {
            let _ = p.out.send(d);
        }
    }

    /// How many helpers tick with this machine.
    #[cfg(test)]
    pub fn ready(&self) -> usize {
        self.peers.lock().values().filter(|p| p.ready).count()
    }

    /// Who has what.
    pub fn told(&self) -> String {
        self.owners.lock().told()
    }

    #[cfg(test)]
    pub fn load(&self, m: Machine) -> usize {
        self.owners.lock().load(m)
    }

    #[cfg(test)]
    pub fn owner(&self, t: Tile) -> Option<Machine> {
        self.owners.lock().owner(t)
    }

    /// Everybody begins this tick.
    pub fn go(&self, tick: u64, shared: impl FnOnce() -> Shared) {
        let all = self.peers.lock();
        self.went.store(tick, Relaxed);
        if !all.values().any(|p| p.ready) {
            return;
        }
        let shared = Box::new(shared());
        for p in all.values().filter(|p| p.ready) {
            let _ = p.out.send(Down::Go { tick, shared: shared.clone() });
        }
    }

    /// Returns when something has become of another machine.
    pub async fn wakes(&self) {
        self.bell.notified().await;
    }

    /// Returns once all have done the tick that began last.
    pub async fn all_done(&self) {
        let tick = self.went.load(Relaxed);
        let since = Instant::now();
        loop {
            let rings = self.bell.notified();
            if self.peers.lock().values().all(|p| !p.ready || p.done >= tick) {
                return;
            }
            let _ = tokio::time::timeout(Duration::from_secs(1), rings).await;
            if since.elapsed() > PATIENCE {
                // (Its link goes with it, and then its land is free.)
                let mut all = self.peers.lock();
                all.retain(|m, p| {
                    let late = p.ready && p.done < tick;
                    if late {
                        log::error!("Machine {m} has not done a tick for {} s, and is given up", PATIENCE.as_secs());
                    }
                    !late
                });
                return;
            }
        }
    }

    pub(super) fn all_save(&self) {
        let (tx, rx) = std_mpsc::channel::<()>();
        for p in self.peers.lock().values_mut().filter(|p| p.ready) {
            p.saves = Some(tx.clone());
            let _ = p.out.send(Down::Save);
        }
        drop(tx);
        // (Nobody says anything: the last one lets go of it.)
        if rx.recv_timeout(FAREWELL) == Err(std_mpsc::RecvTimeoutError::Timeout) {
            log::error!("Not all machines have saved what they have");
        }
    }

    /// The world ends: the helpers save what they have, and go.
    pub async fn farewell(&self) {
        self.peers.lock().values().for_each(|p| _ = p.out.send(Down::Stop));
        let since = Instant::now();
        while !self.is_alone() && since.elapsed() < FAREWELL {
            let _ = tokio::time::timeout(Duration::from_millis(100), self.bell.notified()).await;
        }
    }

    /// Serves a helper whose handshake is done, until it goes.
    pub fn serve(self: &Arc<Self>, pipe: Pipe, name: String, from: Option<IpAddr>) -> Result<()> {
        let lead = self.clone();
        let rt = tokio::runtime::Handle::current();
        let (out, mut frames) = ends::<Down>(pipe);
        std::thread::Builder::new().name("flint-helper".into()).spawn(move || {
            let me = match lead.welcome(out) {
                Ok(m) => m,
                Err(e) => return log::warn!("{name} could not join this world: {e}"),
            };
            log::info!("{name} joins this world as machine {}", me.0);
            let m = me.0;
            let mut said = me;
            rt.block_on(hear(&mut frames, |u| lead.hears(&mut said, from, u)));
            log::info!("Machine {m} ({name}) is gone");
            lead.peers.lock().remove(&m);
            {
                let mut o = lead.owners.lock();
                let all = o.gone(m);
                lead.give(all);
            }
            let _ = lead.orders.send(Order::Lost(m));
            rt.block_on(async { lead.tell_doors() });
            lead.bell.notify_waiters();
            lead.bell.notify_one();
            lead.wishes.notify_one();
        })?;
        Ok(())
    }

    /// A new helper gets what it starts with. It belongs to the world once it has done a tick.
    fn welcome(&self, out: Out<Down>) -> Result<(Machine, Out<Down>)> {
        let (tx, rx) = std_mpsc::sync_channel(1);
        self.orders.send(Order::Files(tx)).map_err(|_| Error::other("the game has ended"))?;
        let Files { tick, files } = rx.recv().map_err(|_| Error::other("the game has ended"))?;
        let m = {
            let mut n = self.next.lock();
            *n += 1;
            *n
        };
        let b = &self.basis;
        let begin = Begin {
            you: m,
            tick,
            settings: b.settings.clone(),
            view_distance: b.view_distance,
            difficulty: b.difficulty.clone(),
            hardcore: b.hardcore,
            files: files.into_iter().map(|(p, d)| (p, Bytes(d))).collect(),
        };
        let _ = out.send(Down::Begin(begin.into()));
        self.peers.lock().insert(m, Peer { out: out.clone(), ready: false, done: 0, awake: false, doors: None, saves: None });
        Ok((m, out))
    }

    /// False: it is not worth listening to any more.
    fn hears(&self, (m, out): &mut (Machine, Out<Down>), from: Option<IpAddr>, said: Up) -> bool {
        let m = *m;
        match said {
            Up::Ask { tiles, from, .. } => _ = self.ask(m, &tiles, from, true),
            Up::NeverMind(tiles) => self.owners.lock().never_mind(m, &tiles),
            Up::Back(tiles) => self.back(m, &tiles),
            Up::Left(v, players) => self.left(m, &v, players),
            Up::Tell(e) => _ = self.orders.send(Order::Tell(m, e)),
            Up::To(id, e) => _ = self.orders.send(Order::To(id, e)),
            Up::Sleep(all) => _ = self.orders.send(Order::Sleep(m, all)),
            Up::Run(t) => _ = self.orders.send(Order::Run(t)),
            // (It may say that it is somebody else.)
            Up::Scores(t) => _ = self.orders.send(Order::Scores(crate::game::ScoresTold { from: m, whole: false, ..*t }.into())),
            Up::Saved => {
                if let Some(p) = self.peers.lock().get_mut(&m) {
                    p.saves = None;
                }
            }
            Up::Leave => {
                log::info!("Machine {m} is about to leave");
                self.owners.lock().retires(m);
                self.wishes.notify_one();
            }
            Up::Doors(port) => {
                if let Some(p) = self.peers.lock().get_mut(&m) {
                    p.doors = from.map(|ip| SocketAddr::new(ip, port));
                }
                self.tell_doors();
            }
            Up::Players(at, home) => self.about(m, at, home),
            Up::Chunk { n, folder, x, z } => {
                let is = self.store(&folder).and_then(|s| s.lock().read_raw(x, z));
                let is = is.map(|r| r.map(|r| (r.parts().0, Bytes(r.parts().1.to_vec())))).map_err(|e| e.to_string());
                let _ = out.send(Down::Chunk { n, is });
            }
            Up::PutChunk { folder, x, z, kind, data } => {
                if !self.owns(m, &folder, x, z) {
                    log::error!("Machine {m} wanted to save the chunk {x} {z} in {folder}, which is not in its land");
                } else if let Err(e) = self.store(&folder).and_then(|s| s.lock().write_raw(x, z, Raw::of(kind, data.0, 0))) {
                    log::error!("The chunk {x} {z} in {folder} could not be saved: {e}");
                }
            }
            Up::Flush { n } => {
                let is = self.flush().map_err(|e| e.to_string());
                let _ = out.send(Down::Flushed { n, is });
            }
            Up::File { n, path } => {
                let is = match self.file(&path).map(|p| crate::files::read(&p)) {
                    Ok(Ok(b)) => Ok(Some(Bytes(b))),
                    Ok(Err(e)) if e.kind() == ErrorKind::NotFound => Ok(None),
                    Ok(Err(e)) | Err(e) => Err(e.to_string()),
                };
                let _ = out.send(Down::File { n, is });
            }
            Up::PutFile { path, data } => {
                let put = self.file(&path).and_then(|p| {
                    p.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                    crate::files::put(&p, &data.0, false)
                });
                if let Err(e) = put {
                    log::error!("{path} could not be saved: {e}");
                }
            }
            Up::Awake(is) => {
                if let Some(p) = self.peers.lock().get_mut(&m) {
                    p.awake = is;
                }
                self.bell.notify_one();
            }
            Up::Done(tick) => {
                let mut all = self.peers.lock();
                // (None: it was given up.)
                let Some(p) = all.get_mut(&m) else { return false };
                if p.ready {
                    p.done = tick;
                } else {
                    (p.ready, p.done) = (true, self.went.load(Relaxed));
                    drop(all);
                    self.owners.lock().join(m);
                    let _ = self.orders.send(Order::Everyone(m));
                    log::info!("Machine {m} is ready");
                }
                self.bell.notify_one();
            }
        }
        true
    }

    fn dir(&self) -> &Path {
        &self.worlds.wait().overworld.dir
    }

    fn store(&self, folder: &str) -> Result<Arc<Mutex<RegionStore>>> {
        if !is_land(folder) {
            return Err(Error::new(ErrorKind::InvalidInput, format!("{folder} is no folder for land")));
        }
        // (Kept: what was written is in the files for good once they are flushed.)
        Ok(self.stores.lock().entry(folder.into()).or_insert_with(|| RegionStore::shared(&self.dir().join(folder))).clone())
    }

    fn file(&self, path: &str) -> Result<std::path::PathBuf> {
        if !is_players(path) {
            return Err(Error::new(ErrorKind::InvalidInput, format!("{path} is no player's")));
        }
        Ok(self.dir().join(path))
    }

    fn flush(&self) -> Result<()> {
        let all: Vec<_> = self.stores.lock().values().cloned().collect();
        all.iter().map(|s| s.lock().flush()).fold(Ok(()), |all, r| all.and(r))
    }

    /// Whether a chunk in one of the world's folders is in land of this machine.
    fn owns(&self, m: Machine, folder: &str, x: i32, z: i32) -> bool {
        let dir = self.dir();
        let at = dir.join(folder);
        let Some(d) = Dim::all().find(|d| at.parent() == Some(&d.folder(dir))) else { return false };
        self.owners.lock().owner(Tile::of_chunk(d.index() as u16, x, z)) == Some(m)
    }
}

/// The lead's own worlds ask here.
pub(super) struct Desk(pub Arc<Lead>);

impl Office for Desk {
    fn ask(&self, tiles: &[Tile], from: Option<Tile>, _: bool) -> Vec<Tile> {
        self.0.ask(LEAD, tiles, from, false)
    }
    fn never_mind(&self, tiles: &[Tile]) {
        self.0.owners.lock().never_mind(LEAD, tiles);
    }
    fn back(&self, tiles: &[Tile]) {
        self.0.back(LEAD, tiles);
    }
}

/// Has patches move where two machines want the same land, and now and then one to where there is more room.
async fn clerk(lead: Weak<Lead>) {
    let mut look = tokio::time::Instant::now() + LOOKS;
    loop {
        let Some(l) = lead.upgrade() else { return };
        let looks = tokio::select! {
            _ = async {
                l.wishes.notified().await;
                tokio::time::sleep(A_MOMENT).await;
            } => false,
            _ = tokio::time::sleep_until(look) => true,
        };
        let mut o = l.owners.lock();
        let free = o.overdue();
        l.give(free);
        let mut all = o.decide();
        if looks {
            look = tokio::time::Instant::now() + LOOKS;
            all.extend(o.spread());
        }
        for m in o.retired() {
            if let Some(p) = l.peers.lock().get(&m) {
                let _ = p.out.send(Down::Stop);
            }
        }
        for v in all {
            let how = if v.land.is_empty() { log::Level::Debug } else { log::Level::Info };
            log::log!(how, "A patch of {} tile(s) moves from machine {} to machine {}", v.land.len(), v.from, v.to);
            l.say(v.from, Note::Give(v));
        }
    }
}
