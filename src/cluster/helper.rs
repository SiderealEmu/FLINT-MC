//! A helper (`flint --join <address>`): a machine that runs the part of a world that its lead gives it.
//!
//! It starts from a copy of the world's small files and the lead's settings, like a game that is played again
//! from its journal. Land and players stay on the lead's disk.

use super::depot::Depot;
use super::keeper::{Cut, Keeper, is_late};
use super::owners::{LEAD, Machine, Move, Tile};
use super::twin::{self, Copy, StandIn};
use super::words::{Typed, Begin, Down, Out, Up, ends, hear};
use super::{Carried, Note, Order, Seat, Side, Sleepers};
use crate::config::Config;
use crate::game::Event;
use crate::link::frames::Pipe;
use crate::replay::codec::Bytes;
use crate::world::deeds::Office;
use crate::world::region::Raw;
use crate::world::Worlds;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::io::{Error, ErrorKind, Result};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc as std_mpsc};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc, oneshot};

/// What came of a question to the lead's disk.
enum Answer {
    Chunk(std::result::Result<Option<(u8, Bytes)>, String>),
    Flushed(std::result::Result<(), String>),
    File(std::result::Result<Option<Bytes>, String>),
}

pub struct Helper {
    pub me: Machine,
    /// None once the lead is gone.
    out: Mutex<Option<Out<Up>>>,
    questions: Mutex<FxHashMap<u64, std_mpsc::SyncSender<Answer>>>,
    next: AtomicU64,
    pub(super) worlds: Arc<OnceLock<Arc<Worlds>>>,
    /// The lead said that the world ends, or is gone.
    pub over: Notify,
    /// It is gone without a word.
    pub lost: AtomicBool,
    /// What the lead has heard last.
    awake: AtomicBool,
    cut: Cut,
    flushed: Mutex<Instant>,
    /// The lead has ended the world.
    told: AtomicBool,
    /// Where doors come.
    port: AtomicU16,
    /// Where what the lead saves goes, if this one stands in.
    copies: Mutex<Option<(std_mpsc::Sender<Copy>, std::thread::JoinHandle<()>)>>,
    /// The copy is whole.
    has_all: AtomicBool,
    /// Whoever stands in.
    twin: Mutex<Option<SocketAddr>>,
}

/// The same for the program that it starts as.
pub const JOIN: &str = "FLINT_JOINS";
/// Where this program helps when it starts again, if not where it was told to.
pub static JOINS: OnceLock<String> = OnceLock::new();

/// How often the lead's files are to be on its disk for good.
const FIRM: Duration = Duration::from_secs(10);

/// What a lead has sent a new helper.
pub struct Welcome {
    pub seat: Arc<Seat>,
    begin: Begin,
    /// Where it joined.
    at: String,
}

/// So long somebody who has just called may not know yet whether others can join.
const OPENS: Duration = Duration::from_secs(5);
/// So long the doors have to say that they don't hear of the lead either.
const AGREED: Duration = Duration::from_secs(4);

fn gone() -> Error {
    Error::new(ErrorKind::BrokenPipe, "the machine with the world is gone")
}

/// A name in a helper's own folder that says that all of it may be thrown away.
const OURS: &str = "a-copy-made-by-flint-join.txt";

/// Joins the world at the other end of a link whose handshake is done.
pub async fn join(pipe: Pipe) -> Result<Welcome> {
    let (out, mut frames) = ends::<Up>(pipe);
    let (orders, ordered) = mpsc::unbounded_channel();
    let worlds = Arc::new(OnceLock::new());
    let notes = super::mailman(worlds.clone(), orders);
    let (begun, begins) = oneshot::channel::<(Arc<Helper>, Begin)>();
    tokio::spawn(async move {
        let (mut begun, mut out) = (Some(begun), Some(out));
        let mut me: Option<Arc<Helper>> = None;
        hear(&mut frames, |d: Down| {
            let h = match (d, &me) {
                (Down::Begin(b), None) => {
                    let h = Arc::new(Helper {
                        me: b.you,
                        out: Mutex::new(out.take()),
                        questions: Default::default(),
                        next: AtomicU64::new(0),
                        worlds: worlds.clone(),
                        over: Notify::new(),
                        lost: AtomicBool::new(false),
                        awake: AtomicBool::new(false),
                        cut: Cut::default(),
                        flushed: Mutex::new(Instant::now()),
                        told: AtomicBool::new(false),
                        port: AtomicU16::new(0),
                        copies: Mutex::new(None),
                        has_all: AtomicBool::new(false),
                        twin: Mutex::new(None),
                    });
                    me = Some(h.clone());
                    return begun.take().is_some_and(|b2| b2.send((h, *b)).is_ok());
                }
                (Down::Begin(_), Some(_)) | (_, None) => return false,
                (d, Some(h)) => {
                    match d {
                        Down::Given(t) => _ = notes.send(Note::Given(t)),
                        Down::Give(v) => _ = notes.send(Note::Give(v)),
                        Down::Go { tick, shared } => _ = notes.send(Note::Go { tick, shared }),
                        Down::Tell(e) => _ = notes.send(Note::Else(Order::Tell(LEAD, e))),
                        Down::To(id, e) => _ = notes.send(Note::Else(Order::To(id, e))),
                        Down::Run(t) => _ = notes.send(Note::Else(Order::Run(t))),
                        Down::Scores(t) => _ = notes.send(Note::Else(Order::Scores(t))),
                        Down::SendAway(who) => _ = notes.send(Note::Else(Order::SendAway(who))),
                        Down::Chunk { n, is } => h.answered(n, Answer::Chunk(is)),
                        Down::Flushed { n, is } => h.answered(n, Answer::Flushed(is)),
                        Down::File { n, is } => h.answered(n, Answer::File(is)),
                        Down::Save { tell } => _ = notes.send(Note::Else(Order::Save { tell })),
                        Down::Copy(c) => _ = h.copies.lock().as_ref().map(|(tx, _)| tx.send(c)),
                        Down::Twin(at) => *h.twin.lock() = at,
                        Down::Stop => {
                            h.told.store(true, Ordering::Release);
                            h.over.notify_one();
                        }
                        Down::Begin(_) => {}
                    }
                    h
                }
            };
            let _ = h;
            true
        })
        .await;
        if let Some(h) = me {
            // (Whoever waits for an answer hears that there is none.)
            h.out.lock().take();
            h.questions.lock().clear();
            h.lost.store(true, Ordering::Release);
            h.over.notify_one();
        }
    });
    let (helper, begin) = begins.await.map_err(|_| gone())?;
    Ok(Welcome { seat: Arc::new(Seat::new(Side::Helper(helper), ordered)), begin, at: String::new() })
}

/// Joins the world of the lead at this address: its settings take the place of this machine's.
pub fn start(address: &str, cfg: &mut Config) -> std::result::Result<Welcome, String> {
    // (The link has a runtime for itself, as the one of the server is made according to these settings.)
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().thread_name("flint-link").build().map_err(|e| e.to_string())?;
    let rt: &'static _ = Box::leak(Box::new(rt));
    log::info!("Looking for the world at {address}");
    let (to, secret) = (address.to_string(), cfg.link.secret.clone());
    let begun = Instant::now();
    let joined = rt.block_on(async move {
        loop {
            match join(crate::link::program::find(&to, &secret, crate::link::frames::Side::Helper).await?).await {
                // (Whoever is about to take over does not let anybody in yet.)
                Err(e) if e.kind() == ErrorKind::BrokenPipe && begun.elapsed() < OPENS => tokio::time::sleep(Duration::from_millis(100)).await,
                r => return r,
            }
        }
    });
    let mut w = joined.map_err(|e| e.to_string())?;
    w.at = address.into();
    *cfg = w.unpack(&folder(), cfg)?;
    let _ = crate::game::LISTS_ELSEWHERE.set(folder().join("server"));
    Ok(w)
}

impl Welcome {
    /// Returns when the lead ends the world, or is gone.
    pub async fn ends(&self) {
        let Some(h) = self.seat.helper() else { return std::future::pending().await };
        h.over.notified().await;
        if h.was_lost() {
            log::error!("The machine with the world is gone");
        }
    }

    /// This machine keeps a copy of everything from now on, to go on with the world if the lead dies.
    pub fn stands_in(&self) -> Result<()> {
        let Some(h) = self.seat.helper() else { return Ok(()) };
        let mut copy = StandIn::new(&twin::folder(), &self.begin.settings)?;
        let (tx, rx) = std_mpsc::channel();
        let me = h.clone();
        let thread = std::thread::Builder::new().name("flint-copy".into()).spawn(move || {
            for c in rx {
                let counts = matches!(c, Copy::Old { .. } | Copy::OldFile { .. });
                match copy.hears(c) {
                    Ok(true) => {
                        log::info!("This machine has a copy of the whole world, and goes on with it if the first one dies");
                        me.has_all.store(true, Ordering::Release);
                        let _ = me.say(Up::HasAll);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        me.has_all.store(false, Ordering::Release);
                        return log::error!("The copy of the world cannot be kept, and this machine does not stand in for the first one any more: {e}");
                    }
                }
                if counts {
                    let _ = me.say(Up::Copied);
                }
            }
            if let Err(e) = copy.flush() {
                me.has_all.store(false, Ordering::Release);
                log::error!("The copy of the world could not be written: {e}");
            }
        })?;
        *h.copies.lock() = Some((tx, thread));
        h.say(Up::StandsIn)
    }

    /// The lead is gone. Whether this program is to start again: as the lead of its copy, or to help the one that is
    /// it now.
    pub async fn goes_on(&self, own: &Config) -> bool {
        let Some(h) = self.seat.helper().filter(|h| h.was_lost()) else { return false };
        if h.has_all.load(Ordering::Acquire) {
            let till = Instant::now() + AGREED;
            while !crate::link::machine::all_leadless() {
                if Instant::now() >= till {
                    log::error!("No door says that the first machine is gone for it, too: this one does not take over. The copy is in {}", twin::folder().display());
                    return false;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // (What has come is still to be written.)
            let copying = h.copies.lock().take();
            if let Some((tx, thread)) = copying {
                drop(tx);
                let _ = tokio::task::spawn_blocking(move || thread.join()).await;
            }
            if !h.has_all.load(Ordering::Acquire) {
                return false;
            }
            let host = own.link.bind.rsplit_once(':').map_or("0.0.0.0", |b| b.0);
            return match twin::takes_over(&twin::folder(), format!("{host}:{}", h.port.load(Ordering::Relaxed))) {
                Ok(()) => {
                    log::warn!("This machine goes on with the world, as it was at the last whole moment");
                    true
                }
                Err(e) => {
                    log::error!("This machine cannot take over: {e}");
                    false
                }
            };
        }
        let Some(mut at) = *h.twin.lock() else { return false };
        // (What is beside the lead is not beside this machine.)
        if at.ip().is_loopback()
            && let Ok(mut all) = tokio::net::lookup_host(&self.at).await
            && let Some(lead) = all.next()
        {
            at.set_ip(lead.ip());
        }
        log::info!("The world goes on at {at}, and this machine helps there");
        let _ = JOINS.set(at.to_string());
        true
    }

    pub fn tick(&self) -> u64 {
        self.begin.tick
    }

    /// Puts the copy into a folder of its own, and returns the settings to start with there. `own`: this
    /// machine's settings, of which only those about the machine itself hold.
    pub fn unpack(&mut self, folder: &Path, own: &Config) -> std::result::Result<Config, String> {
        let trouble = |e: Error| format!("{}: {e}", folder.display());
        if folder.exists() {
            if !folder.join(OURS).exists() {
                return Err(format!("{} is in the way: it is not a copy that --join made", folder.display()));
            }
            std::fs::remove_dir_all(folder).map_err(trouble)?;
        }
        std::fs::create_dir_all(folder).map_err(trouble)?;
        std::fs::write(folder.join(OURS), "Everything in this folder is a copy, and is thrown away at the next start.\n").map_err(trouble)?;
        for (path, data) in std::mem::take(&mut self.begin.files) {
            if path.split('/').any(|n| n.is_empty() || n == "." || n == ".." || n.contains(['\\', ':'])) {
                return Err(format!("the lead sent a file with the name {path}"));
            }
            let to = folder.join(&path);
            // (A folder for land has no files here, and only has to be there.)
            if super::depot::is_land(&path) {
                std::fs::create_dir_all(&to).map_err(trouble)?;
                continue;
            }
            to.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(trouble)?;
            std::fs::write(&to, &data.0).map_err(trouble)?;
        }
        let b = &self.begin;
        let mut cfg = Config::parse(&b.settings)?;
        cfg.world = folder.join("world").to_string_lossy().into_owned();
        cfg.view_distance = b.view_distance;
        cfg.difficulty = b.difficulty.clone();
        cfg.hardcore = b.hardcore;
        // Everybody comes through doors, and what goes on beside the game goes on at the lead.
        (cfg.java.enabled, cfg.bedrock.enabled) = (false, false);
        (cfg.rcon.enabled, cfg.enable_query, cfg.management_server_enabled) = (false, false, false);
        (cfg.plugins.enabled, cfg.history.enabled, cfg.replays.automatic) = (false, false, false);
        cfg.idle_terrain.enabled = false;
        cfg.far_terrain.enabled = false;
        cfg.backup.every_minutes = 0;
        cfg.replays.folder = own.replays.folder.clone();
        cfg.its_own(own);
        // (Doors come here as well, wherever that is.)
        if cfg.link.bind.is_empty() {
            cfg.link.bind = "0.0.0.0:0".into();
        }
        // (Before the world opens.)
        let Some(h) = self.seat.helper() else { return Err("this is no helper".into()) };
        super::depot::lies_at(Path::new(&cfg.world), h.clone());
        Ok(cfg)
    }
}

/// Where a helper has its copy.
pub fn folder() -> PathBuf {
    PathBuf::from("joined")
}

impl Helper {
    /// The lead is gone without a word.
    fn was_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire) && !self.told.load(Ordering::Acquire)
    }

    fn say(&self, u: Up) -> Result<()> {
        self.out.lock().as_ref().and_then(|o| o.send(u).ok()).ok_or_else(gone)
    }

    fn answered(&self, n: u64, a: Answer) {
        if let Some(q) = self.questions.lock().remove(&n) {
            let _ = q.send(a);
        }
    }

    /// Waits until the lead has answered.
    fn question(&self, ask: impl FnOnce(u64) -> Up) -> Result<Answer> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std_mpsc::sync_channel(1);
        self.questions.lock().insert(n, tx);
        if let Err(e) = self.say(ask(n)) {
            self.questions.lock().remove(&n);
            return Err(e);
        }
        rx.recv().map_err(|_| gone())
    }

    pub(super) fn left(&self, v: Move, players: Vec<Carried>) {
        let _ = self.say(Up::Left(v, players));
    }

    pub(super) fn tell(&self, e: &Arc<Event>) {
        let _ = self.say(Up::Tell(e.clone()));
    }

    pub(super) fn sleep(&self, all: Vec<Sleepers>) {
        let _ = self.say(Up::Sleep(all));
    }

    /// For one player, who is not here.
    pub fn to(&self, id: i32, e: Arc<Event>) {
        let _ = self.say(Up::To(id, e));
    }

    /// Something that was typed here, and is done elsewhere.
    pub fn run(&self, t: Typed) {
        let _ = self.say(Up::Run(t.into()));
    }

    pub(super) fn scores(&self, t: crate::game::ScoresTold) {
        let _ = self.say(Up::Scores(t.into()));
    }

    /// The lead wanted that.
    pub fn saved(&self) {
        let _ = self.say(Up::Saved);
    }

    /// Doors can come here.
    pub fn lets_doors_in(&self, port: u16) {
        self.port.store(port, Ordering::Relaxed);
        let _ = self.say(Up::Doors(port));
    }

    pub(super) fn players(&self, at: Vec<Tile>, home: Vec<Tile>) {
        let _ = self.say(Up::Players(at, home));
    }

    /// This machine has done a tick, or (the first time) is ready for one.
    pub fn done(&self, tick: u64) {
        let _ = self.say(Up::Done(tick));
    }

    /// Whether it has anything to do.
    pub fn is_awake(&self, is: bool) {
        if self.awake.swap(is, Ordering::Relaxed) != is {
            let _ = self.say(Up::Awake(is));
        }
    }

    /// Whoever is here goes on at the lead, with their land. Returns once nothing is left here.
    pub async fn retire(&self) {
        let _ = self.say(Up::Leave);
        self.over.notified().await;
    }

    /// Everything is saved: the lead need not wait any more.
    pub fn leave(&self) {
        self.cut.rests(|| !self.lost.load(Ordering::Acquire));
        let _ = self.say(Up::Whole);
        self.out.lock().take();
    }
}

#[cfg(test)]
impl Helper {
    /// As if its power was cut.
    pub fn dies(&self) {
        self.out.lock().take();
    }
}

impl Office for Helper {
    fn ask(&self, tiles: &[Tile], from: Option<Tile>, now: bool) -> Vec<Tile> {
        let _ = self.say(Up::Ask { tiles: tiles.to_vec(), from, now });
        Vec::new()
    }
    fn never_mind(&self, tiles: &[Tile]) {
        let _ = self.say(Up::NeverMind(tiles.to_vec()));
    }
    fn back(&self, tiles: &[Tile]) {
        let _ = self.say(Up::Back(tiles.to_vec()));
    }
}

impl Keeper for Helper {
    fn cut(&self) -> &Cut {
        &self.cut
    }
    fn chunk(&self, folder: &str, at: (i32, i32), raw: &Raw, late: bool) {
        let (kind, data) = raw.parts();
        let _ = self.say(Up::PutChunk { folder: folder.into(), x: at.0, z: at.1, kind, data: Bytes(data.to_vec()), late });
    }
    fn file(&self, path: &str, bytes: &[u8], late: bool) {
        let _ = self.say(Up::PutFile { path: path.into(), data: Bytes(bytes.to_vec()), late });
    }
    fn moment(&self) {
        let _ = self.say(Up::Moment);
    }
    fn whole(&self) {
        let _ = self.say(Up::Whole);
    }
}

impl Depot for Helper {
    fn chunk(&self, folder: &str, x: i32, z: i32) -> Result<Option<Raw>> {
        match self.question(|n| Up::Chunk { n, folder: folder.into(), x, z })? {
            Answer::Chunk(Ok(r)) => Ok(r.map(|(kind, data)| Raw::of(kind, data.0, 0))),
            Answer::Chunk(Err(e)) => Err(Error::other(e)),
            _ => Err(Error::other("that was no chunk")),
        }
    }

    fn put_chunk(&self, folder: &str, x: i32, z: i32, raw: Raw, late: bool) -> Result<()> {
        let (kind, data) = raw.parts();
        self.say(Up::PutChunk { folder: folder.into(), x, z, kind, data: Bytes(data.to_vec()), late })
    }

    fn flush(&self) -> Result<()> {
        // (What is not whole yet is not on the lead's disk at all.)
        {
            let mut last = self.flushed.lock();
            if last.elapsed() < FIRM {
                return Ok(());
            }
            *last = Instant::now();
        }
        match self.question(|n| Up::Flush { n })? {
            Answer::Flushed(r) => r.map_err(Error::other),
            _ => Err(Error::other("that was no answer")),
        }
    }

    fn file(&self, path: &str) -> Result<Vec<u8>> {
        match self.question(|n| Up::File { n, path: path.into() })? {
            Answer::File(Ok(Some(b))) => Ok(b.0),
            Answer::File(Ok(None)) => Err(ErrorKind::NotFound.into()),
            Answer::File(Err(e)) => Err(Error::other(e)),
            _ => Err(Error::other("that was no file")),
        }
    }

    fn put_file(&self, path: &str, bytes: &[u8]) -> Result<()> {
        self.say(Up::PutFile { path: path.into(), data: Bytes(bytes.to_vec()), late: is_late(path, &self.cut) })
    }
}
