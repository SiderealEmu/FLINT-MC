//! A helper (`flint --join <address>`): a machine that runs the part of a world that its lead gives it.
//!
//! It starts from a copy of the world's small files and the lead's settings, like a game that is played again
//! from its journal. Land and players stay on the lead's disk.

use super::depot::Depot;
use super::owners::{LEAD, Machine, Move, Tile};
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
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc as std_mpsc};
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
}

/// What a lead has sent a new helper.
pub struct Welcome {
    pub seat: Arc<Seat>,
    begin: Begin,
}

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
                        Down::Save => _ = notes.send(Note::Else(Order::Save)),
                        Down::Stop => h.over.notify_one(),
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
    Ok(Welcome { seat: Arc::new(Seat::new(Side::Helper(helper), ordered)), begin })
}

/// Joins the world of the lead at this address: its settings take the place of this machine's.
pub fn start(address: &str, cfg: &mut Config) -> std::result::Result<Welcome, String> {
    // (The link has a runtime for itself, as the one of the server is made according to these settings.)
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().thread_name("flint-link").build().map_err(|e| e.to_string())?;
    let rt: &'static _ = Box::leak(Box::new(rt));
    log::info!("Looking for the world at {address}");
    let (to, secret) = (address.to_string(), cfg.link.secret.clone());
    let joined = rt.block_on(async move { join(crate::link::program::find(&to, &secret, crate::link::frames::Side::Helper).await?).await });
    let mut w = joined.map_err(|e| e.to_string())?;
    *cfg = w.unpack(&folder(), cfg)?;
    let _ = crate::game::LISTS_ELSEWHERE.set(folder().join("server"));
    Ok(w)
}

impl Welcome {
    /// Returns when the lead ends the world, or is gone.
    pub async fn ends(&self) {
        let Some(h) = self.seat.helper() else { return std::future::pending().await };
        h.over.notified().await;
        if h.lost.load(Ordering::Acquire) {
            log::error!("The machine with the world is gone. What was not saved there is lost");
        }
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
        // What is this machine's own.
        cfg.link = own.link.clone();
        // (Doors come here as well, wherever that is.)
        if cfg.link.bind.is_empty() {
            cfg.link.bind = "0.0.0.0:0".into();
        }
        cfg.log = own.log.clone();
        cfg.console_editing = own.console_editing;
        cfg.worker_threads = own.worker_threads;
        cfg.generation_threads = own.generation_threads;
        (cfg.multi_core_ticking, cfg.tick_threads) = (own.multi_core_ticking, own.tick_threads);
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

impl Depot for Helper {
    fn chunk(&self, folder: &str, x: i32, z: i32) -> Result<Option<Raw>> {
        match self.question(|n| Up::Chunk { n, folder: folder.into(), x, z })? {
            Answer::Chunk(Ok(r)) => Ok(r.map(|(kind, data)| Raw::of(kind, data.0, 0))),
            Answer::Chunk(Err(e)) => Err(Error::other(e)),
            _ => Err(Error::other("that was no chunk")),
        }
    }

    fn put_chunk(&self, folder: &str, x: i32, z: i32, raw: Raw) -> Result<()> {
        let (kind, data) = raw.parts();
        self.say(Up::PutChunk { folder: folder.into(), x, z, kind, data: Bytes(data.to_vec()) })
    }

    fn flush(&self) -> Result<()> {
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
        self.say(Up::PutFile { path: path.into(), data: Bytes(bytes.to_vec()) })
    }
}
