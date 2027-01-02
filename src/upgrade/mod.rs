//! Live updates: a new Flint binary takes over a running server and nobody is disconnected.
//!
//! The running ("old") process saves the world, takes every player out of its game without
//! a word to their clients, and starts the new binary as a child. The child inherits the
//! listening sockets, loads the world, and gets every connection back as a *session*: the
//! old process keeps the socket (or the RakNet / NetherNet transport, whose state cannot
//! move between processes) and relays what the client and the new game say to each other
//! over one loopback connection (`relay`). The new process resyncs each client in place:
//! no login, no loading screen, the same entity id.
//!
//! The old process stays only as long as it relays someone (or, without a service manager
//! that can be told about the new main process, as a parent waiting for the child). If the
//! new binary fails before it commits, the old game thaws and carries on.

pub mod journal;
pub mod relay;
pub mod sockets;
pub(crate) mod told;

use crate::config::Config;
use crate::game::{Busy, FrozenPlayer, GameHandle, Resume, Whereabouts};
use crate::replay::codec::Bytes;
use parking_lot::Mutex;
use relay::Mux;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
pub use told::Who;
use told::{InTheWay, Told};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot, watch};

/// Version of the handoff (the environment, the relay frames, the session records' frame).
/// Records themselves are tolerant JSON: unknown fields are ignored, missing ones default.
pub const HANDOFF: u32 = 1;
/// The oldest handoff version this binary can take over from.
pub const HANDOFF_MIN: u32 = 1;
pub const ENV: &str = "FLINT_UPGRADE";
pub const CHECK_ARG: &str = "--upgrade-check";
/// `flint --upgrade-wait <pid>`: what an old process turns into once it relays nobody.
pub const WAIT_ARG: &str = "--upgrade-wait";

/// A play connection taken out of its task: the network end and what the client knows.
pub enum Parked {
    Java(Box<crate::java::Parked>),
    Bedrock(Box<crate::bedrock::Parked>),
}

/// What a live update asks of a connection in play.
pub enum ParkReq {
    /// Stop, and hand the connection over.
    Park(oneshot::Sender<Parked>),
    /// The next version does not speak this client's protocol: say why and close.
    Kick(Arc<str>),
}

/// Whether listeners take new connections.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gate {
    Open,
    /// An update is being prepared: connections wait in the backlog; UDP is still read for
    /// the sessions that exist.
    Paused,
    /// The listeners belong to the next process.
    Closed,
    /// This process has not taken over yet: nothing may be read from the shared sockets.
    Waiting,
}

/// What the update needs from the running server.
#[derive(Clone)]
pub struct Ctx {
    pub game: GameHandle,
    pub cfg: Arc<Config>,
    /// Held by the background saver while it writes; an update holds it for good.
    pub io: Arc<tokio::sync::Mutex<()>>,
    /// The arguments this process was started with (the next one gets the same).
    pub args: Vec<std::ffi::OsString>,
    /// Its place among the machines of its world.
    pub seat: Option<Arc<crate::cluster::Seat>>,
    /// The path this process was started from: the default place to find the new binary.
    pub exe: PathBuf,
}

type UdpFeed = Arc<dyn Fn(SocketAddr, &[u8]) + Send + Sync>;

/// A connection in play.
struct Connection {
    /// Whose it is, as far as it matters to what the game was told.
    who: Who,
    tx: mpsc::UnboundedSender<ParkReq>,
}

struct Global {
    conns: Mutex<HashMap<u64, Connection>>,
    next_conn: AtomicU64,
    logins: AtomicUsize,
    gate: watch::Sender<Gate>,
    /// Duplicates of the listening sockets, kept to hand to the next process.
    kept: Mutex<Vec<(String, socket2::Socket)>>,
    /// Sockets inherited from the previous process, until a listener claims them.
    inherited: Mutex<HashMap<String, sockets::Raw>>,
    busy: AtomicBool,
    /// The file that the last update took: the one this process was started from by an older one,
    /// then the one it hands over to.
    taken: Mutex<Option<OnDisk>>,
    /// Flint looks at its own file by itself (`watch_binary`).
    watches: AtomicBool,
    /// An update to that file goes on when these players have left.
    waits: Mutex<Option<Vec<Who>>>,
    ctx: Mutex<Option<Ctx>>,
    /// The older process this one took over from: it relays the sessions it still holds.
    upstream: Mutex<Option<Arc<Mux>>>,
    /// UDP addresses whose datagrams belong to an older process's sessions.
    legacy: Mutex<HashSet<SocketAddr>>,
    /// The newer process that took over from this one.
    downstream: Mutex<Option<Arc<Mux>>>,
    /// Takes datagrams the newer process forwards for this one's Bedrock sessions.
    udp_feed: Mutex<Option<UdpFeed>>,
    handed: watch::Sender<bool>,
    /// The server is to stop: no update starts any more, and one under way is called off.
    /// (Who said so.)
    stopping: watch::Sender<Option<&'static str>>,
    /// The older process passed on that the server is to stop.
    passed_on: AtomicBool,
    /// What somebody had typed on the older process's console, which this one goes on with.
    typed: Mutex<Option<String>>,
    child: Mutex<Option<std::process::Child>>,
    /// systemd knows the child as the main process: this one may exit once it relays nobody.
    may_leave: AtomicBool,
    /// The handover is complete (every relayed connection has its session).
    settled: AtomicBool,
    /// An older Flint process takes in this one's child when this one ends: it may end as
    /// soon as it relays nobody (see `sockets::adopt_orphans`).
    adopted: AtomicBool,
}

fn g() -> &'static Global {
    static G: OnceLock<Global> = OnceLock::new();
    G.get_or_init(|| Global {
        conns: Default::default(),
        next_conn: AtomicU64::new(1),
        logins: AtomicUsize::new(0),
        gate: watch::channel(Gate::Open).0,
        kept: Default::default(),
        inherited: Default::default(),
        busy: AtomicBool::new(false),
        taken: Default::default(),
        watches: AtomicBool::new(false),
        waits: Default::default(),
        ctx: Default::default(),
        upstream: Default::default(),
        legacy: Default::default(),
        downstream: Default::default(),
        udp_feed: Default::default(),
        handed: watch::channel(false).0,
        stopping: watch::channel(None).0,
        passed_on: AtomicBool::new(false),
        typed: Default::default(),
        child: Default::default(),
        may_leave: AtomicBool::new(false),
        settled: AtomicBool::new(false),
        adopted: AtomicBool::new(false),
    })
}

pub fn init(ctx: Ctx) {
    *g().ctx.lock() = Some(ctx);
    journal::keep_spare();
}

/// `flint --upgrade-check`: a running server asks the binary it is about to hand over to
/// what it is. Prints one line of JSON.
pub fn check_reply() -> String {
    serde_json::json!({
        "flint_upgrade": true,
        "version": env!("CARGO_PKG_VERSION"),
        "handoff_min": HANDOFF_MIN,
        "handoff_max": HANDOFF,
        "java": crate::java::PROTOCOL,
        "bedrock": crate::bedrock::PROTOCOL,
    })
    .to_string()
}

// ---------- connections ----------

/// A play connection's registration: park requests arrive on `rx`.
pub struct Registration {
    id: u64,
    pub rx: mpsc::UnboundedReceiver<ParkReq>,
}

impl Registration {
    /// Whether the player's game has the companion mod.
    pub fn has_mod(&self, has: bool) {
        if let Some(Who::Java { has_mod, .. }) = g().conns.lock().get_mut(&self.id).map(|c| &mut c.who) {
            *has_mod = has;
        }
    }

    /// Whether a Bedrock game that is sent out finds the way back by itself.
    pub fn returns(&self, can: bool) {
        if let Some(Who::Bedrock { returns }) = g().conns.lock().get_mut(&self.id).map(|c| &mut c.who) {
            *returns = can;
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        g().conns.lock().remove(&self.id);
    }
}

/// Register a connection that reached play (and can be handed over from now on).
pub fn register(who: Who) -> Registration {
    let (tx, rx) = mpsc::unbounded_channel();
    let id = g().next_conn.fetch_add(1, Ordering::Relaxed);
    g().conns.lock().insert(id, Connection { who, tx });
    Registration { id, rx }
}

/// Give the players' connections a moment to say goodbye when the server stops.
pub async fn until_all_left() {
    let gone = || g().conns.lock().is_empty();
    if gone() {
        return;
    }
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if gone() {
            break;
        }
    }
    // What they wrote last may still be on its way through Bedrock's transport.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

/// Held by a connection while it logs in: an update waits for these to reach play. With it
/// goes the connection's place at the door (`net/door.rs`).
pub struct LoginGuard(#[allow(dead_code)] Option<crate::net::door::Ticket>);

impl Drop for LoginGuard {
    fn drop(&mut self) {
        g().logins.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn login() -> LoginGuard {
    login_with(None)
}

pub fn login_with(ticket: Option<crate::net::door::Ticket>) -> LoginGuard {
    g().logins.fetch_add(1, Ordering::AcqRel);
    LoginGuard(ticket)
}

// ---------- a door whose server is replaced ----------

/// Every connection in play stops where it is, and nobody new comes in, until `go_on`.
pub async fn stand_still() -> Vec<Parked> {
    set_gate(Gate::Paused);
    let deadline = Instant::now() + Duration::from_secs(15);
    while g().logins.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let ask = |(_, _, tx): (u64, Who, mpsc::UnboundedSender<ParkReq>)| {
        let (reply, rx) = oneshot::channel();
        tx.send(ParkReq::Park(reply)).is_ok().then_some(rx)
    };
    let mut waiting: Vec<_> = in_play().into_iter().filter_map(ask).collect();
    // (Those who were on their way from one machine to another stand already.)
    waiting.extend(std::mem::take(&mut *RESTING.lock()).into_values().map(|r| r.1));
    let (mut all, deadline) = (Vec::new(), tokio::time::Instant::now() + Duration::from_secs(5));
    for rx in waiting {
        if let Ok(Ok(p)) = tokio::time::timeout_at(deadline, rx).await {
            all.push(p);
        }
    }
    all
}

/// Players whose land goes to another machine: their connections have stopped (or are about to) and wait until
/// it is known which game they go on in. By their entity ids.
static RESTING: Mutex<BTreeMap<i32, (Instant, oneshot::Receiver<Parked>)>> = Mutex::new(BTreeMap::new());

/// Nobody rests for longer than this.
const REST: Duration = Duration::from_secs(30);

static STOOD: Mutex<BTreeMap<i32, Instant>> = Mutex::new(BTreeMap::new());

/// The connection of this player stops here, and hands itself over to what this returns.
pub fn rest(id: i32) -> oneshot::Sender<Parked> {
    let (tx, rx) = oneshot::channel();
    let since = Instant::now();
    RESTING.lock().insert(id, (since, rx));
    tokio::spawn(async move {
        tokio::time::sleep(REST).await;
        // (Nobody knew what to do with it. It ends with this. The same player may rest once more by now.)
        let mut all = RESTING.lock();
        if all.get(&id).is_some_and(|r| r.0 == since) {
            all.remove(&id);
            log::warn!("A player's connection ends, as no machine has taken it over");
        }
    });
    tx
}

/// The connection of this player, if it rests here.
pub async fn rested(id: i32) -> Option<Parked> {
    let (since, rx) = RESTING.lock().remove(&id)?;
    STOOD.lock().insert(id, since);
    rx.await.ok()
}

/// Since when the connection of a player who goes on now has rested. (Asked once.)
pub fn stood(id: i32) -> Option<Instant> {
    STOOD.lock().remove(&id)
}

/// They go on. `frozen`: what the game before knew of them; None when it ended without a word, and the
/// world may be older than they saw it last.
pub fn go_on(parked: Vec<Parked>, frozen: Option<&BTreeMap<i32, FrozenPlayer>>, cfg: &Arc<Config>, game: &GameHandle) {
    for p in parked {
        let id = match &p {
            Parked::Java(p) => p.entity_id(),
            Parked::Bedrock(p) => p.entity_id(),
        };
        go_on_with(p, frozen.map(|f| f.get(&id).copied().unwrap_or_default()), frozen, Vec::new(), cfg, game);
    }
    set_gate(Gate::Open);
}

/// One of them goes on, in any game. `mail`: what it said that nobody has done yet.
pub fn go_on_one(p: Parked, was: Option<FrozenPlayer>, mail: Vec<Bytes>, cfg: &Arc<Config>, game: &GameHandle) {
    go_on_with(p, was, None, mail, cfg, game);
}

fn go_on_with(mut p: Parked, was: Option<FrozenPlayer>, guests: Option<&BTreeMap<i32, FrozenPlayer>>, mail: Vec<Bytes>, cfg: &Arc<Config>, game: &GameHandle) {
    let at = match &p {
        Parked::Java(p) => p.at(),
        Parked::Bedrock(p) => p.at(),
    };
    if let (Parked::Bedrock(p), Some(f)) = (&mut p, guests) {
        p.note_transient(f, false);
    }
    let from = was.is_none().then_some(at);
    let was = was.unwrap_or_default();
    let resume = Resume { id: 0, sprinting: was.sprinting, sneaking: was.sneaking, from, busy: was.busy, anew: false, mail };
    match p {
        Parked::Java(p) => p.resume_here(resume, cfg.clone(), game.clone()),
        Parked::Bedrock(p) => p.resume_here(resume, game.clone()),
    }
}

// ---------- listeners ----------

pub fn gate() -> watch::Receiver<Gate> {
    g().gate.subscribe()
}

fn set_gate(v: Gate) {
    g().gate.send_replace(v);
}

/// Wait until new connections may be taken; false once the listeners belong to the next
/// process (the accept loop ends).
pub async fn accepting(rx: &mut watch::Receiver<Gate>) -> bool {
    loop {
        match *rx.borrow_and_update() {
            Gate::Open => return true,
            Gate::Closed => return false,
            Gate::Paused | Gate::Waiting => {}
        }
        if rx.changed().await.is_err() {
            return false;
        }
    }
}

/// Wait until the shared UDP socket may be read (`Some(new sessions allowed)`), or `None`
/// once it belongs to the next process.
pub async fn reading(rx: &mut watch::Receiver<Gate>) -> Option<bool> {
    loop {
        match *rx.borrow_and_update() {
            Gate::Open => return Some(true),
            Gate::Paused => return Some(false),
            Gate::Closed => return None,
            Gate::Waiting => {}
        }
        if rx.changed().await.is_err() {
            return None;
        }
    }
}

fn keep(name: &str, sock: socket2::SockRef<'_>) {
    match sock.try_clone() {
        Ok(dup) => {
            let mut kept = g().kept.lock();
            kept.retain(|(n, _)| n != name);
            kept.push((name.to_string(), dup));
        }
        Err(e) => log::warn!("{name} listener cannot be handed to a later update: {e}"),
    }
}

fn claim(name: &str, want: &SocketAddr) -> Option<socket2::Socket> {
    let raw = g().inherited.lock().remove(name)?;
    // SAFETY: the previous process left this socket open for us; the name was claimed once.
    let sock = unsafe { sockets::from_raw(raw) };
    let _ = sockets::set_inherit(&sock, false);
    match sock.local_addr().ok().and_then(|a| a.as_socket()) {
        Some(a) if a == *want => Some(sock),
        other => {
            log::info!("{name} listener moved from {other:?} to {want}: binding anew");
            None
        }
    }
}

/// The address of a `bind` setting, which may have a name for the machine: `localhost:25565`.
pub async fn resolve(bind: &str) -> std::io::Result<SocketAddr> {
    tokio::net::lookup_host(bind).await?.next().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no address"))
}

/// A listening TCP socket on `bind`: the previous process's (after a live update) or a new
/// one. It is remembered under `name` for the next update.
pub async fn tcp_listener(name: &str, bind: &str) -> std::io::Result<TcpListener> {
    let addr = resolve(bind).await?;
    let listener = match claim(name, &addr) {
        Some(sock) => {
            let std: std::net::TcpListener = sock.into();
            std.set_nonblocking(true)?;
            TcpListener::from_std(std)?
        }
        None => TcpListener::bind(addr).await?,
    };
    keep(name, socket2::SockRef::from(&listener));
    Ok(listener)
}

pub async fn udp_socket(name: &str, bind: &str) -> std::io::Result<UdpSocket> {
    let addr = resolve(bind).await?;
    let sock = match claim(name, &addr) {
        Some(sock) => {
            let std: std::net::UdpSocket = sock.into();
            std.set_nonblocking(true)?;
            UdpSocket::from_std(std)?
        }
        None => UdpSocket::bind(addr).await?,
    };
    keep(name, socket2::SockRef::from(&sock));
    Ok(sock)
}

/// Why a port could not be opened, and what to do about it. `table`: where flint.toml has it.
pub fn no_port(bind: &str, kind: &str, table: &str, e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    let port = bind.rsplit_once(':').map_or(bind, |(_, p)| p);
    match e.kind() {
        AddrInUse => format!("another program already uses port {port} ({kind}), most likely another Flint or Minecraft server that still runs. Stop that one, or give this one another port: bind under {table} in flint.toml (now \"{bind}\")"),
        PermissionDenied => format!("this system does not let Flint use port {port} ({kind}). Ports below 1024 are often for administrators only: set another one with bind under {table} in flint.toml (now \"{bind}\")"),
        AddrNotAvailable => format!("this computer does not have the address in \"{bind}\". Use 0.0.0.0:{port} for all of its addresses: bind under {table} in flint.toml"),
        _ => format!("it cannot listen on \"{bind}\" ({kind}): {e}. That is bind under {table} in flint.toml"),
    }
}

/// A send-only duplicate of a kept UDP socket, for the sessions an old process relays (it
/// is not polled, so traffic for the new process does not wake this one).
pub fn udp_sender(name: &str) -> Option<std::net::UdpSocket> {
    let kept = g().kept.lock();
    let (_, s) = kept.iter().find(|(n, _)| n == name)?;
    let dup: std::net::UdpSocket = s.try_clone().ok()?.into();
    dup.set_nonblocking(true).ok()?;
    Some(dup)
}

/// Close inherited sockets no listener claimed (a listener was switched off).
pub fn close_unclaimed() {
    for (name, raw) in g().inherited.lock().drain() {
        log::info!("Closing the previous process's {name} listener (not used any more)");
        // SAFETY: inherited and never claimed.
        drop(unsafe { sockets::from_raw(raw) });
    }
}

// ---------- UDP shared between processes ----------

/// Whether datagrams from `addr` belong to an older process's session.
pub fn is_legacy(addr: &SocketAddr) -> bool {
    g().legacy.lock().contains(addr)
}

/// Pass a datagram to the older process (false: there is none).
pub fn to_upstream(addr: &SocketAddr, data: &[u8]) -> bool {
    let Some(up) = g().upstream.lock().clone() else { return false };
    if up.is_down() {
        return false;
    }
    let mut b = Vec::with_capacity(data.len() + 48);
    relay::put_addr(&mut b, addr);
    b.extend_from_slice(data);
    up.send(relay::UDP, 0, &b);
    true
}

/// The Bedrock listener's way in for datagrams a newer process forwards.
pub fn set_udp_feed(f: impl Fn(SocketAddr, &[u8]) + Send + Sync + 'static) {
    *g().udp_feed.lock() = Some(Arc::new(f));
}

/// A session of this process started or stopped using `addr`: the newer process (if any)
/// forwards or stops forwarding its datagrams.
pub fn route(addr: &SocketAddr, add: bool) {
    if let Some(down) = g().downstream.lock().clone() {
        let mut b = Vec::new();
        relay::put_addr(&mut b, addr);
        down.send(if add { relay::ROUTE_ADD } else { relay::ROUTE_DEL }, 0, &b);
    }
}

// ---------- the new process ----------

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Env {
    handoff: u32,
    relay: String,
    token: String,
    sockets: HashMap<String, sockets::Raw>,
    /// An older Flint process takes in the new process's child when the new process ends
    /// (see `sockets::adopt_orphans`), so the new process may end once it relays nobody.
    adopts: bool,
    /// What the data packs hold that is only read at the start (`start_files::fingerprint`).
    packs: u64,
    /// The running server looks itself whether what changed in plugins and data packs stands
    /// in the way (`Told`). One from before that leaves it to the new process, which then
    /// takes no other pack files than the old one had.
    judges: bool,
    /// Somebody can type at the bottom of the terminal, which the new process's lines have to
    /// respect until it gets the terminal.
    edits: bool,
    /// What the new process is started from. By the time it looks itself there may be another.
    file: Option<OnDisk>,
}

/// A file as it was at some moment. One that was put in its place has another size or date.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
struct OnDisk {
    path: String,
    len: u64,
    /// Since 1970.
    changed: Option<Duration>,
    /// What stands for all that is in it, if somebody read it (`read`).
    #[serde(default)]
    holds: Option<String>,
}

impl PartialEq for OnDisk {
    fn eq(&self, o: &OnDisk) -> bool {
        (&self.path, self.len, self.changed) == (&o.path, o.len, o.changed)
    }
}

impl OnDisk {
    fn look(path: &std::path::Path) -> Option<OnDisk> {
        let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let changed = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Some(OnDisk { path: OnDisk::name(path), len: m.len(), changed, holds: None })
    }

    /// `look`, and what is in it. `None`: it is not there, or was written meanwhile.
    async fn read(path: &std::path::Path) -> Option<OnDisk> {
        let path = path.to_path_buf();
        let read = move || {
            use std::io::Read;
            let mut now = OnDisk::look(&path)?;
            let (mut file, mut part) = (std::fs::File::open(&path).ok()?, vec![0; 1 << 18]);
            let mut all = ring::digest::Context::new(&ring::digest::SHA256);
            loop {
                match file.read(&mut part).ok()? {
                    0 => break,
                    n => all.update(&part[..n]),
                }
            }
            now.holds = Some(all.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect());
            (OnDisk::look(&path)? == now).then_some(now)
        };
        tokio::task::spawn_blocking(read).await.ok()?
    }

    /// Whether the same is in both, as far as both were read: a file can be written twice, or only be touched.
    fn holds_same(&self, o: &OnDisk) -> bool {
        self.len == o.len && self.holds.is_some() && self.holds == o.holds
    }

    fn name(path: &std::path::Path) -> String {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
    }
}

/// The file this process was started from. (An older process that started it says so: the system calls
/// a file that was replaced since then "flint (deleted)".)
pub fn own_file() -> PathBuf {
    let told = g().taken.lock().as_ref().map(|f| PathBuf::from(&f.path));
    told.unwrap_or_else(|| std::env::current_exe().unwrap_or_else(|_| PathBuf::from("flint")))
}

/// What is said where one of the two does not know about `Told`: the players that stay
/// connected know the registries of the old process.
const PACKS_CHANGED: &str = "a data pack's files for world generation, biomes, enchantments or other registries changed since the server started; restart the server to switch to it";

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Handoff {
    handoff: u32,
    next_entity_id: i32,
    /// The most ticks that any player has been at something that goes on (`Busy::ticks`).
    busy_for: u64,
    /// UDP addresses of Bedrock sessions the old process (or one before it) holds.
    routes: Vec<String>,
    /// The terminal is the new process's from now on: what was typed there so far.
    typed: Option<String>,
    sessions: Vec<Session>,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Session {
    sid: u32,
    /// "java" or "bedrock".
    edition: String,
    sprinting: bool,
    sneaking: bool,
    /// Where it was, if the world is another one now (`/backup restore`).
    from: Option<At>,
    busy: Busy,
    /// The lists that its game was told are others now: it has to hear all of them again
    /// (`Told`). A version that does not know this field is not asked for it.
    again: bool,
    /// The edition's own record (see `java::Record`, `bedrock::Record`).
    record: serde_json::Value,
}

/// `game::Whereabouts` on its way to another process.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
pub struct At {
    dim: String,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
    dead: bool,
}

impl From<Whereabouts> for At {
    fn from(w: Whereabouts) -> At {
        At { dim: w.dim.key().to_string(), pos: w.pos, yaw: w.yaw, pitch: w.pitch, dead: w.dead }
    }
}

impl At {
    /// (None: the world has no such dimension now.)
    pub fn there(&self) -> Option<Whereabouts> {
        let dim = crate::world::dim::Dim::from_key(&self.dim)?;
        Some(Whereabouts { dim, pos: self.pos, yaw: self.yaw, pitch: self.pitch, dead: self.dead })
    }
}

/// The new process is to find the world as it is in a backup.
pub struct Rewind {
    /// The folder of the world's backups, and which one.
    pub backups: PathBuf,
    pub number: u32,
    /// Nobody else is at the backups meanwhile.
    pub busy: crate::backup::Busy,
}

/// A server being taken over: connected to the old process, not yet committed.
pub struct Takeover {
    stream: TcpStream,
    handoff: Handoff,
}

/// Whether this process was started by a running server to replace it.
pub fn taking_over() -> bool {
    std::env::var_os(ENV).is_some()
}

/// Whether the running server has a line to type in on the terminal (see `Env::edits`).
pub fn shares_terminal() -> bool {
    std::env::var(ENV).ok().and_then(|env| serde_json::from_str::<Env>(&env).ok()).is_some_and(|env| env.edits)
}

/// The line somebody had begun on the console of the server this process took over from, if
/// that server left the terminal to this one.
pub fn typed() -> Option<String> {
    g().typed.lock().take()
}

/// If this process was started by a running server to replace it, connect to that server
/// and learn what is being handed over. Listeners wait until `commit`. `edits`: this process
/// would take the console's line over.
pub async fn takeover(edits: bool) -> Option<Result<Takeover, String>> {
    let env = std::env::var(ENV).ok()?;
    Some(takeover_from(&env, edits).await)
}

async fn takeover_from(env: &str, edits: bool) -> Result<Takeover, String> {
    let env: Env = serde_json::from_str(env).map_err(|e| format!("bad {ENV}: {e}"))?;
    if !(HANDOFF_MIN..=HANDOFF).contains(&env.handoff) {
        return Err(format!("the running server hands over in format {}, this binary understands {HANDOFF_MIN} to {HANDOFF}", env.handoff));
    }
    let packs = crate::data::start_files::fingerprint();
    if !env.judges && env.packs != packs {
        return Err(PACKS_CHANGED.into());
    }
    set_gate(Gate::Waiting);
    g().adopted.store(env.adopts, Ordering::Release);
    *g().taken.lock() = env.file;
    *g().inherited.lock() = env.sockets;
    let mut stream = TcpStream::connect(&env.relay).await.map_err(|e| format!("cannot reach the running server at {}: {e}", env.relay))?;
    let _ = stream.set_nodelay(true);
    let hello = serde_json::json!({ "token": env.token, "version": env!("CARGO_PKG_VERSION"), "pid": std::process::id(), "packs": packs, "told": env.judges.then(Told::here), "edits": edits && env.edits && crate::terminal::could_edit() }).to_string();
    relay::write_frame(&mut stream, relay::HELLO, 0, hello.as_bytes()).await.map_err(|e| e.to_string())?;
    // The running server now saves what changed, lets logins finish, stops its connections
    // and its game, and then says who is online.
    let (ty, _, payload) = tokio::time::timeout(Duration::from_secs(120), relay::read_frame(&mut stream)).await.map_err(|_| "the running server did not answer".to_string())?.map_err(|e| e.to_string())?;
    if ty != relay::SESSIONS {
        return Err("unexpected answer from the running server".into());
    }
    let handoff: Handoff = serde_json::from_slice(&payload).map_err(|e| format!("bad session list: {e}"))?;
    log::info!("Taking over from the running server: {} player(s) stay connected", handoff.sessions.len());
    Ok(Takeover { stream, handoff })
}

impl Takeover {
    /// Entity ids start here, above everything the old process handed out.
    pub fn first_entity_id(&self) -> i32 {
        self.handoff.next_entity_id.max(1)
    }

    /// The game's ticks start here: past what any player has been at for so long.
    pub fn first_tick(&self) -> u64 {
        self.handoff.busy_for.next_multiple_of(1200)
    }

    /// The world is loaded and the game runs: take the server. From here the old process
    /// only relays. Then every session carries on in this process's game.
    pub async fn commit(self, cfg: Arc<Config>, game: GameHandle) -> Result<(), String> {
        let Takeover { mut stream, handoff } = self;
        let mux = Mux::new();
        // Every session's receiving end exists before any of its data can arrive.
        enum Carry {
            Java(relay::Stream),
            Bedrock(mpsc::UnboundedReceiver<Vec<u8>>),
        }
        let mut carried = Vec::new();
        for s in handoff.sessions {
            let link = match s.edition.as_str() {
                "java" => Carry::Java(relay::Stream::new(mux.clone(), s.sid)),
                _ => Carry::Bedrock(mux.open(s.sid)),
            };
            carried.push((s, link));
        }
        // (From here on the old process passes stop signals on to this one.)
        #[cfg(unix)]
        sockets::note_early(true);
        relay::write_frame(&mut stream, relay::COMMIT, 0, &[]).await.map_err(|e| e.to_string())?;
        let (ty, ..) = tokio::time::timeout(Duration::from_secs(30), relay::read_frame(&mut stream)).await.map_err(|_| "the running server did not confirm".to_string())?.map_err(|e| format!("the running server went back to running by itself ({e})"))?;
        if ty != relay::COMMIT_OK {
            return Err("the running server did not confirm".into());
        }
        let (ctl_tx, mut ctl) = mpsc::unbounded_channel();
        mux.start(stream, ctl_tx);
        journal::taken_over();
        crate::logger::file_is_mine(true);
        let g = g();
        if handoff.typed.is_none() {
            crate::terminal::shared(false);
        }
        *g.typed.lock() = handoff.typed;
        *g.legacy.lock() = handoff.routes.iter().filter_map(|a| a.parse().ok()).collect();
        *g.upstream.lock() = Some(mux.clone());
        // What the old process still tells us: routes, console lines it read, a stop signal.
        let control_game = game.clone();
        tokio::spawn(async move {
            let console = Console::new(control_game.clone());
            while let Some(c) = ctl.recv().await {
                match c.ty {
                    relay::ROUTE_ADD | relay::ROUTE_DEL => {
                        if let Some((addr, _)) = relay::take_addr(&c.payload) {
                            if c.ty == relay::ROUTE_ADD {
                                g.legacy.lock().insert(addr);
                            } else {
                                g.legacy.lock().remove(&addr);
                            }
                            // A process that took over from this one forwards by the same list.
                            route(&addr, c.ty == relay::ROUTE_ADD);
                        }
                    }
                    relay::CONSOLE => {
                        let line = String::from_utf8_lossy(&c.payload).into_owned();
                        if !console_line(&line) {
                            console.run(line);
                        }
                    }
                    relay::SHUTDOWN => {
                        g.passed_on.store(true, Ordering::Release);
                        control_game.control.stop.notify_one();
                    }
                    _ => {}
                }
            }
        });
        let up = mux.clone();
        tokio::spawn(async move {
            up.wait_down().await;
            let g = self::g();
            g.legacy.lock().clear();
            *g.upstream.lock() = None;
            crate::terminal::shared(false);
            log::info!("The previous server process is gone");
        });
        set_gate(Gate::Open);
        for (s, link) in carried {
            let resume = Resume { id: 0, sprinting: s.sprinting, sneaking: s.sneaking, from: s.from.and_then(|a| a.there()), busy: s.busy, anew: s.again, mail: Vec::new() };
            match link {
                Carry::Java(stream) => crate::java::resume_relayed(stream, s.record, resume, cfg.clone(), game.clone()),
                Carry::Bedrock(rx) => crate::bedrock::resume_relayed(mux.clone(), s.sid, rx, s.record, resume, cfg.clone(), game.clone()),
            }
        }
        Ok(())
    }
}

// ---------- the old process ----------

/// A console or RCON line: `upgrade` (optionally with the new binary's path) is Flint's own.
pub fn is_command(line: &str) -> Option<Option<PathBuf>> {
    let line = line.trim().trim_start_matches('/');
    let mut words = line.splitn(2, char::is_whitespace);
    if !matches!(words.next(), Some("upgrade")) {
        return None;
    }
    Some(words.next().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from))
}

/// `upgrade` over RCON: only to the file the server's owner chose (the one this process was
/// started from, or `[upgrade] binary`). A path names any program on the machine, or on
/// another one, and whoever has the password of RCON is not to run programs.
pub async fn run_from_afar(exe: Option<PathBuf>) -> Result<String, String> {
    if exe.is_some() {
        return Err("over RCON it is only `upgrade`, without a path. Set `[upgrade] binary` in flint.toml, or type the path in the server's console".into());
    }
    run(None).await
}

/// The answer to a console line that is still being worked on.
type Answer = oneshot::Receiver<Vec<String>>;

/// What is typed at the console. Several lines may come at once (someone pastes them, or a
/// script writes them): they run in their order, and so do their answers come to the log (the
/// game writes its own there while it runs a line).
pub struct Console {
    game: GameHandle,
    answers: mpsc::UnboundedSender<Answer>,
}

impl Console {
    pub fn new(game: GameHandle) -> Console {
        let (answers, list) = mpsc::unbounded_channel();
        tokio::spawn(tell_in_order(list, Duration::from_secs(5), |out| log::info!("{out}")));
        Console { game, answers }
    }

    /// Run a line: Flint's own `upgrade`, or a game command.
    pub fn run(&self, line: String) {
        let answer = match is_command(&line) {
            Some(exe) => {
                let (told, answer) = oneshot::channel();
                tokio::spawn(async move {
                    let out = run(exe).await.unwrap_or_else(|e| failed(&e));
                    let _ = told.send(vec![out]);
                });
                answer
            }
            None => self.game.begin_command(line, false),
        };
        let _ = self.answers.send(answer);
    }
}

/// Tell the answers one after the other. One that takes longer than `patience` holds the others
/// up no more, and is told when it is there.
async fn tell_in_order(mut list: mpsc::UnboundedReceiver<Answer>, patience: Duration, tell: impl Fn(String) + Copy + Send + 'static) {
    while let Some(mut answer) = list.recv().await {
        match tokio::time::timeout(patience, &mut answer).await {
            Ok(out) => out.unwrap_or_default().into_iter().for_each(tell),
            Err(_) => {
                tokio::spawn(async move { answer.await.unwrap_or_default().into_iter().for_each(tell) });
            }
        }
    }
}

const ALREADY: &str = "an update is already running";

/// Hand the server to a new binary (`exe`, or the path this process was started from).
/// What came of it goes to the log, and to a file that stays (`journal`).
pub async fn run(exe: Option<PathBuf>) -> Result<String, String> {
    let file = exe.clone().or_else(|| g().ctx.lock().as_ref().map(|c| c.exe.clone()));
    let r = run_with(exe, None).await;
    match &r {
        // (An updater and `watch`, say, both asked for it.)
        Err(e) if e == ALREADY && takes(file).await => log::info!("The update that is already running takes this file"),
        Err(e) => log::error!("{}", failed(e)),
        Ok(_) => {}
    }
    r
}

/// `run`, and the new process gets the world as it is in a backup.
pub async fn run_with(exe: Option<PathBuf>, rewind: Option<Rewind>) -> Result<String, String> {
    let g = g();
    let ctx = g.ctx.lock().clone().ok_or("the server is still starting")?;
    if let Some(s) = &ctx.seat {
        if s.helper().is_some() {
            return Err("this machine runs a part of a world for another one: stop it, and start the new version".into());
        }
        if s.lead().is_some_and(|l| !l.is_alone()) {
            return Err("other machines run parts of this world: stop them first (who plays there goes on here), and start them with the new version afterwards".into());
        }
    }
    if *g.handed.borrow() {
        return Err("this process already handed the server over".into());
    }
    if g.busy.swap(true, Ordering::AcqRel) {
        return Err(ALREADY.into());
    }
    // (Looked at after `busy` is set, which `call_off` looks at after setting this.)
    if let Some(why) = stopping() {
        g.busy.store(false, Ordering::Release);
        return Err(why);
    }
    // (A backup that is being made is given up, and there is no other until this is over.)
    let none = if rewind.is_none() { Some(crate::backup::hold_off().await) } else { None };
    let exe = exe.unwrap_or_else(|| ctx.exe.clone());
    *g.taken.lock() = OnDisk::look(&exe);
    *g.waits.lock() = None;
    // (The new process is told what is in it: it may be written once more while this goes on.)
    if let Some(read) = OnDisk::read(&exe).await {
        *g.taken.lock() = Some(read);
    }
    let r = run_inner(&ctx, exe, rewind).await;
    if r.is_err() {
        crate::terminal::shared(false);
        crate::terminal::take_back();
    }
    // (Before `call_off` hears that it is over, and the process ends.)
    match &r {
        Ok(msg) => journal::note(msg),
        Err(e) => journal::note(&failed(e)),
    }
    if r.is_ok() {
        // (The world and its backups are the new process's from now on.)
        std::mem::forget(none);
    }
    g.busy.store(false, Ordering::Release);
    r
}

/// Whether the last update took just this file, as it is now, or one with the same in it.
async fn takes(file: Option<PathBuf>) -> bool {
    let (Some(file), Some(taken)) = (file, g().taken.lock().clone()) else { return false };
    let Some(now) = OnDisk::look(&file) else { return false };
    now == taken || (now.len == taken.len && OnDisk::read(&file).await.is_some_and(|now| now.holds_same(&taken)))
}

/// Why no update goes on, if the server was told to stop.
fn stopping() -> Option<String> {
    let by = (*g().stopping.borrow())?;
    Some(format!("the server was told to stop by {by}"))
}

/// Resolves when the server is told to stop, with what an update says then.
async fn told_to_stop() -> String {
    let mut rx = g().stopping.subscribe();
    loop {
        if let Some(why) = stopping() {
            return why;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// What is said of an update that did not happen. (Ctrl+C in a terminal also ends the new
/// process: that the server was told to stop is the reason all the same.)
pub fn failed(e: &str) -> String {
    match stopping() {
        Some(why) => format!("Update failed: {why}"),
        None => format!("Update failed, still running the old version: {e}"),
    }
}

/// Who told the game to stop: a command, or the older process, which was told to itself.
pub fn stopped_by() -> &'static str {
    if g().passed_on.load(Ordering::Acquire) { "the process it was updated from, which was told to" } else { "a stop command" }
}

/// The server is to stop. An update that is under way is called off first: otherwise the new
/// version could take over while this process saves and ends, and go on running although
/// somebody stopped the server. True: it had taken over already, so it is the one to stop
/// (`relay_until_done`).
pub async fn call_off(by: &'static str) -> bool {
    let g = g();
    g.stopping.send_replace(Some(by));
    let updating = g.busy.load(Ordering::Acquire);
    while g.busy.load(Ordering::Acquire) && !is_handed_over() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if !updating && !is_handed_over() {
        journal::note_stop(by);
    }
    is_handed_over()
}

struct Check {
    version: String,
    java: bool,
    bedrock: bool,
}

impl Check {
    /// Whether the new version speaks with this game. (Older Java games are turned to today's.)
    fn speaks(&self, who: Who) -> bool {
        match who {
            Who::Java { .. } => self.java,
            Who::Bedrock { .. } => self.bedrock,
        }
    }
}

/// Ask the new binary what it is, before anything changes.
async fn preflight(exe: &std::path::Path) -> Result<Check, String> {
    if !exe.is_file() {
        return Err(format!("{} is not a file", exe.display()));
    }
    let path = exe.to_path_buf();
    let out = tokio::time::timeout(Duration::from_secs(20), tokio::task::spawn_blocking(move || std::process::Command::new(&path).arg(CHECK_ARG).stdin(std::process::Stdio::null()).output()))
        .await
        .map_err(|_| format!("{} did not answer {CHECK_ARG}", exe.display()))?
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = text.lines().rev().find_map(|l| serde_json::from_str(l.trim()).ok()).unwrap_or_default();
    if v["flint_upgrade"] != true {
        // Ended by the system, say, before it got to answer: not a word about its version then.
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            let said = said.lines().rev().find(|l| !l.trim().is_empty()).map_or(String::new(), |l| format!(": {}", l.trim()));
            return Err(format!("{} does not start ({}){said}", exe.display(), out.status));
        }
        return Err(format!("{} cannot take over a running server (it is older than live updates, or not Flint); restart the server to switch to it", exe.display()));
    }
    let (min, max) = (v["handoff_min"].as_u64().unwrap_or(0) as u32, v["handoff_max"].as_u64().unwrap_or(0) as u32);
    if !(min..=max).contains(&HANDOFF) {
        return Err(format!("{} takes over from handoff formats {min} to {max}, this server hands over in format {HANDOFF}; restart the server to switch to it", exe.display()));
    }
    Ok(Check { version: v["version"].as_str().unwrap_or("?").to_string(), java: v["java"] == crate::java::PROTOCOL, bedrock: v["bedrock"] == crate::bedrock::PROTOCOL })
}

async fn run_inner(ctx: &Ctx, exe: PathBuf, rewind: Option<Rewind>) -> Result<String, String> {
    let g = g();
    let started = Instant::now();
    let mark = journal::mark();
    journal::note(&format!("Asked to update to {}", exe.display()));
    let check = preflight(&exe).await?;
    log::info!("Updating to {} (version {}) without disconnecting anyone", exe.display(), check.version);

    // The new version starts while the game still runs: it loads its data and plugins, and
    // says so when all that is left is the world itself. Nobody waits for any of that.
    let mut starting = start_child(ctx, &exe).map_err(|(e, _)| e)?;
    let ready = match starting.ready(mark).await {
        // (Asked now as well, so that a hopeless update stops nobody.)
        Ok((s, told, edits)) => match told_again(&check, told.as_ref(), &in_play()) {
            Ok(_) => Ok((s, told, edits)),
            Err(w) => {
                // (Ended before it hears that nobody talks to it any more, and complains.)
                let _ = starting.child.kill();
                Err((put_off(ctx, &exe, rewind.is_some(), w), Some(&mut starting.child)))
            }
        },
        Err(e) => Err(e),
    };
    let (mut stream, told, edits) = match ready {
        Ok(r) => r,
        Err((e, child)) => {
            // Nothing was paused: the game never noticed.
            if let Some(child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(e);
        }
    };
    let mut child = starting.child;
    let warmed = Instant::now();
    // What changed since the last autosave is written out now, so the save inside the
    // pause has little left to do.
    {
        let _io = ctx.io.lock().await;
        let open = ctx.game.worlds.open();
        let _ = tokio::task::spawn_blocking(move || open.iter().map(|w| w.save_all()).sum::<usize>()).await;
    }

    // No new connections from here (they wait in the backlog); the ones logging in get to finish.
    set_gate(Gate::Paused);
    let deadline = Instant::now() + Duration::from_secs(15);
    while g.logins.load(Ordering::Acquire) > 0 && Instant::now() < deadline && stopping().is_none() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let paused = Instant::now();
    // (In the order they joined: the next process lets them back in in that order.)
    let conns = in_play();
    let again = match stopping() {
        Some(why) => Err(why),
        None => told_again(&check, told.as_ref(), &conns).map_err(|w| put_off(ctx, &exe, rewind.is_some(), w)),
    };
    let again = match again {
        Ok(again) => again,
        Err(why) => {
            let _ = child.kill();
            let _ = child.wait();
            set_gate(Gate::Open);
            return Err(why);
        }
    };

    // Every connection in play stops where it is and gives up its network end.
    let mut waiting = Vec::new();
    for (_, who, tx) in conns {
        if check.speaks(who) {
            let (reply, rx) = oneshot::channel();
            if tx.send(ParkReq::Park(reply)).is_ok() {
                waiting.push((rx, again.contains(&who)));
            }
        } else {
            let _ = tx.send(ParkReq::Kick("The server was updated to a newer Minecraft version. Update your game, then join again.".into()));
        }
    }
    let (mut parked, mut hear_again) = (Vec::new(), Vec::new());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    for (rx, again) in waiting {
        if let Ok(Ok(p)) = tokio::time::timeout_at(deadline, rx).await {
            parked.push(p);
            hear_again.push(again);
        }
    }

    // So do those behind doors.
    crate::link::machine::pause().await;

    let parked_at = Instant::now();

    // The game saves everything and stands still; the background saver is locked out.
    let Some(frozen) = ctx.game.freeze().await else {
        crate::link::machine::go_on();
        let _ = child.kill();
        let _ = child.wait();
        set_gate(Gate::Open);
        return Err("the game is shutting down".into());
    };
    crate::link::machine::frozen(&frozen.players);
    let io = ctx.io.clone().lock_owned().await;
    let open = ctx.game.worlds.open();
    let save = move || {
        let saved = open.iter().map(|w| w.save_all()).sum::<usize>();
        crate::files::settle(false);
        saved
    };
    let saved = tokio::task::spawn_blocking(save).await.unwrap_or(0);
    let world = ctx.game.world.dir.clone();
    let rewound = match &rewind {
        None => Ok(()),
        Some(r) => {
            // What the game changed since the files were put together (`backup::restore`), and
            // the word that they are the world now.
            let (backups, number, world) = (r.backups.clone(), r.number, world.clone());
            let go = move || {
                crate::world::region::RegionStore::let_go(&world);
                let stop = AtomicBool::new(false);
                crate::backup::restore::stage(&backups, number, &world, &stop).and_then(|()| crate::backup::restore::commit(&backups, number, &world))?;
                crate::backup::restored(&backups, number);
                Ok::<_, std::io::Error>(())
            };
            tokio::task::spawn_blocking(go).await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()))
        }
    };
    // The child opens the world next: it needs the session lock.
    ctx.game.world.set_session_lock(false);
    let saved_at = Instant::now();

    let mut sessions = Vec::new();
    for (sid, p) in parked.iter_mut().enumerate() {
        let (edition, id, record) = match p {
            Parked::Java(p) => ("java", p.entity_id(), p.record()),
            Parked::Bedrock(p) => {
                p.note_transient(&frozen.players, rewind.is_some());
                ("bedrock", p.entity_id(), p.record())
            }
        };
        let was = frozen.players.get(&id).copied().unwrap_or_default();
        let from = rewind.is_some().then(|| was.at.into());
        // (In a world of another day the block may be another one.)
        let busy = if rewind.is_some() { was.busy.in_another_day() } else { was.busy };
        sessions.push(Session { sid: sid as u32, edition: edition.into(), sprinting: was.sprinting, sneaking: was.sneaking, from, busy, again: hear_again[sid], record });
    }
    let mut routes: Vec<String> = crate::bedrock::route_addrs().iter().map(|a| a.to_string()).collect();
    routes.extend(g.legacy.lock().iter().map(|a| a.to_string()));
    routes.sort();
    let busy_for = frozen.players.values().map(|p| p.busy.ticks()).max().unwrap_or(0);
    let typed = if edits { crate::terminal::lend() } else { None };
    let reads = typed.is_some();
    let handoff = Handoff { handoff: HANDOFF, next_entity_id: frozen.next_entity_id, busy_for, routes, sessions, typed };

    let handed = match rewound {
        Ok(()) => hand_over(&mut stream, child, &handoff, mark).await,
        Err(e) => Err((e, Some(child))),
    };
    let child = match handed {
        Ok(child) => child,
        Err((e, child)) => {
            // Called off: this process carries on as if nothing happened.
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
            if rewind.is_some() {
                if crate::backup::restore::begun(&world) {
                    crate::terminal::close();
                    // The world is not the one this process knows any more.
                    log::error!("{e}. The world is (or, once the server starts again, will be) as it was in the backup: start the server again.");
                    std::process::exit(1);
                }
                crate::backup::restore::forget(&world);
            }
            if !ctx.game.world.set_session_lock(true) {
                log::warn!("could not take the world's session lock back");
            }
            ctx.game.thaw();
            drop(io);
            crate::link::machine::go_on();
            for (p, s) in parked.into_iter().zip(handoff.sessions) {
                let resume = Resume { id: 0, sprinting: s.sprinting, sneaking: s.sneaking, from: None, busy: s.busy, anew: false, mail: Vec::new() };
                match p {
                    Parked::Java(p) => p.resume_here(resume, ctx.cfg.clone(), ctx.game.clone()),
                    Parked::Bedrock(p) => p.resume_here(resume, ctx.game.clone()),
                }
            }
            set_gate(Gate::Open);
            return Err(e);
        }
    };

    // Committed: the world and the listeners are the child's. This process relays.
    // (The relay exists before anything can see that the server was handed over.)
    let mux = Mux::new();
    *g.downstream.lock() = Some(mux.clone());
    g.handed.send_replace(true);
    crate::terminal::given(reads);
    crate::logger::file_is_mine(false);
    set_gate(Gate::Closed);
    // (Doors look for the next process where they found this one.)
    crate::link::machine::leave().await;
    let udp = udp_sender("bedrock").map(Arc::new);
    g.kept.lock().clear();
    // The saver never runs again here.
    std::mem::forget(io);
    // Players, not connections: a split-screen console carries several on one.
    let n: usize = parked.iter().map(|p| match p {
        Parked::Java(_) => 1,
        Parked::Bedrock(p) => p.players(),
    }).sum();
    for (sid, p) in parked.into_iter().enumerate() {
        let rx = mux.open(sid as u32);
        match p {
            Parked::Java(p) => p.pump(mux.clone(), sid as u32, rx),
            Parked::Bedrock(p) => p.pump(mux.clone(), sid as u32, rx, udp.clone()),
        }
    }
    let _ = relay::write_frame(&mut stream, relay::COMMIT_OK, 0, &[]).await;
    let (ctl_tx, mut ctl) = mpsc::unbounded_channel();
    mux.start(stream, ctl_tx);
    tokio::spawn(async move {
        while let Some(c) = ctl.recv().await {
            if c.ty == relay::UDP {
                if let Some((addr, data)) = relay::take_addr(&c.payload) {
                    let feed = self::g().udp_feed.lock().clone();
                    if let Some(feed) = feed {
                        feed(addr, data);
                    }
                }
            }
        }
    });
    if let Some(r) = rewind {
        std::mem::forget(r.busy);
    }
    let pid = child.id();
    *g.child.lock() = Some(child);
    if sockets::notify_main_pid(pid) {
        g.may_leave.store(true, Ordering::Release);
    }
    ctx.game.discard().await;
    g.settled.store(true, Ordering::Release);
    let of_them = match hear_again.iter().filter(|a| **a).count() {
        0 => String::new(),
        n => format!(", {n} of whom are told anew what a game hears on joining"),
    };
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let msg = format!("Updated to version {} (process {pid}); {n} player(s) stayed connected{of_them}, paused {:.0} ms", check.version, ms(paused.elapsed()));
    log::info!(
        "{msg}: {:.0} ms to stop the connections, {:.0} ms to save ({saved} chunk(s)), {:.0} ms for the new version to open the world. Before the pause the new version took {:.0} ms to get ready. This process now only relays the players' connections.",
        ms(parked_at - paused),
        ms(saved_at - parked_at),
        ms(saved_at.elapsed()),
        ms(warmed - started),
    );
    Ok(msg)
}

/// The connections in play, in the order the players joined.
fn in_play() -> Vec<(u64, Who, mpsc::UnboundedSender<ParkReq>)> {
    let mut conns: Vec<_> = g().conns.lock().iter().map(|(id, c)| (*id, c.who, c.tx.clone())).collect();
    conns.sort_unstable_by_key(|c| c.0);
    conns
}

/// Who of these players (those whose games the new version speaks with) has to be told everything
/// anew by it; or why it cannot take over while they are here. `told`: what it tells players who
/// join.
fn told_again(check: &Check, told: Option<&Told>, conns: &[(u64, Who, mpsc::UnboundedSender<ParkReq>)]) -> Result<HashSet<Who>, InTheWay> {
    let here: HashSet<Who> = conns.iter().map(|c| c.1).filter(|w| check.speaks(*w)).collect();
    match told {
        Some(new) if !here.is_empty() => Told::here().again(new, here),
        _ => Ok(HashSet::new()),
    }
}

/// What is said of an update that players stand in the way of: `watch_binary` goes on with it
/// when they have left, if it is one to the file that it looks at.
fn put_off(ctx: &Ctx, exe: &std::path::Path, rewinds: bool, w: InTheWay) -> String {
    let by_itself = g().watches.load(Ordering::Acquire) && !rewinds && exe == ctx.exe;
    *g().waits.lock() = by_itself.then_some(w.who);
    let then = if by_itself { "Flint tries again by itself when they have left" } else { "ask for the update again when they have left, or restart the server" };
    format!("{}; {then}", w.why)
}

/// How a new version that ended says why, after ": " (nothing if it did not).
fn its_reason(mark: u64, child: &std::process::Child) -> String {
    journal::said_since(mark, child.id()).map_or(String::new(), |why| format!(": {why}"))
}

type Failed = (String, Option<std::process::Child>);

/// The new binary, started and on its way to being ready.
struct Starting {
    child: std::process::Child,
    listener: TcpListener,
    token: String,
}

/// Start the new binary. It inherits the listening sockets and connects back when it has
/// loaded everything that does not need the world.
fn start_child(ctx: &Ctx, exe: &std::path::Path) -> Result<Starting, Failed> {
    let g = g();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| {
        l.set_nonblocking(true)?;
        TcpListener::from_std(l)
    });
    let listener = listener.map_err(|e| (format!("cannot open the handoff socket: {e}"), None))?;
    let addr = listener.local_addr().map_err(|e| (e.to_string(), None))?;
    let mut token = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut token).map_err(|_| ("no random numbers".to_string(), None))?;
    let token: String = token.iter().map(|b| format!("{b:02x}")).collect();

    // The child inherits the listening sockets (only for the moment it is started).
    let adopts = sockets::adopts() || g.adopted.load(Ordering::Acquire);
    let mut env = Env { handoff: HANDOFF, relay: addr.to_string(), token: token.clone(), sockets: HashMap::new(), adopts, packs: crate::data::start_files::fingerprint(), judges: true, edits: crate::terminal::editing(), file: g.taken.lock().clone() };
    crate::terminal::shared(env.edits);
    let child = {
        let kept = g.kept.lock();
        for (name, sock) in kept.iter() {
            if sockets::set_inherit(sock, true).is_ok() {
                env.sockets.insert(name.clone(), sockets::raw(sock));
            }
        }
        let child = sockets::spawn(exe, &ctx.args, &serde_json::to_string(&env).unwrap_or_default());
        for (_, sock) in kept.iter() {
            let _ = sockets::set_inherit(sock, false);
        }
        child
    };
    let child = child.map_err(|e| (format!("cannot start {}: {e}", exe.display()), None))?;
    Ok(Starting { child, listener, token })
}

impl Starting {
    /// Wait until the new binary says it is ready for the world. The game is still running
    /// meanwhile, so a slow start costs the players nothing (a slow machine with many plugins makes
    /// their code ready for minutes); a quarter of an hour is the limit.
    /// On an error the child comes back to be stopped, unless it already ended. With the
    /// connection comes what the new version tells players who join, if it says so, and whether
    /// it would take over the line that is typed on the console.
    async fn ready(&mut self, mark: u64) -> Result<(TcpStream, Option<Told>, bool), (String, Option<&mut std::process::Child>)> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(900);
        let mut poll = tokio::time::interval(Duration::from_millis(25));
        let (stream, told, edits) = loop {
            tokio::select! {
                r = self.listener.accept() => {
                    let Ok((mut s, _)) = r else { continue };
                    if let Ok(Ok((relay::HELLO, _, payload))) = tokio::time::timeout(Duration::from_secs(5), relay::read_frame(&mut s)).await {
                        let v: serde_json::Value = serde_json::from_slice(&payload).unwrap_or_default();
                        if v["token"].as_str() == Some(self.token.as_str()) {
                            let told = serde_json::from_value::<Option<Told>>(v["told"].clone()).unwrap_or_default();
                            // (A version that does not know of such files says nothing.)
                            if told.is_none() && v["packs"].as_u64().unwrap_or(0) != crate::data::start_files::fingerprint() {
                                return Err((PACKS_CHANGED.into(), Some(&mut self.child)));
                            }
                            break (s, told, v["edits"] == true);
                        }
                    }
                }
                _ = poll.tick() => {
                    if let Ok(Some(status)) = self.child.try_wait() {
                        return Err((format!("the new version stopped while starting ({status}){}", its_reason(mark, &self.child)), None));
                    }
                }
                _ = tokio::time::sleep_until(deadline) => return Err(("the new version did not start in time".into(), Some(&mut self.child))),
                why = told_to_stop() => return Err((why, Some(&mut self.child))),
            }
        };
        let _ = stream.set_nodelay(true);
        Ok((stream, told, edits))
    }
}

/// The game stands still and is saved: tell the new binary who is online, and wait until
/// it has opened the world and commits to taking over.
async fn hand_over(stream: &mut TcpStream, mut child: std::process::Child, handoff: &Handoff, mark: u64) -> Result<std::process::Child, Failed> {
    // The players are waiting from here on: give up after a minute.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let list = serde_json::to_vec(handoff).unwrap_or_default();
    if let Err(e) = relay::write_frame(stream, relay::SESSIONS, 0, &list).await {
        return Err((format!("the new version hung up: {e}"), Some(child)));
    }
    loop {
        tokio::select! {
            r = relay::read_frame(stream) => {
                return match r {
                    Ok((relay::COMMIT, ..)) => Ok(child),
                    Ok(_) => Err(("the new version answered out of turn".into(), Some(child))),
                    Err(_) => {
                        let status = tokio::time::timeout(Duration::from_secs(2), async {
                            loop {
                                if let Ok(Some(s)) = child.try_wait() { break s.to_string(); }
                                tokio::time::sleep(Duration::from_millis(25)).await;
                            }
                        }).await.unwrap_or_else(|_| "still running".into());
                        Err((format!("the new version gave up while starting ({status}){}", its_reason(mark, &child)), Some(child)))
                    }
                };
            }
            _ = tokio::time::sleep_until(deadline) => return Err(("the new version did not get ready in time".into(), Some(child))),
            why = told_to_stop() => return Err((why, Some(child))),
        }
    }
}

/// `[upgrade] watch`: update by itself when the binary on disk changes.
pub async fn watch_binary() {
    let Some(exe) = g().ctx.lock().as_ref().map(|c| c.exe.clone()) else { return };
    // What this process runs (or last tried), and what the file looked like a moment ago.
    let from = g().taken.lock().clone().filter(|f| f.path == OnDisk::name(&exe));
    let mut current = from.clone().or_else(|| OnDisk::look(&exe));
    let mut seen = current.clone();
    g().watches.store(true, Ordering::Release);
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if is_handed_over() {
            return;
        }
        let now = OnDisk::look(&exe);
        if now.is_none() || now == current {
            let gone = now.is_some() && now == *g().taken.lock() && g().waits.lock().as_ref().is_some_and(|w| !g().conns.lock().values().any(|c| w.contains(&c.who)));
            if gone && !g().busy.load(Ordering::Acquire) {
                log::info!("The players whom the update to {} waited for have left: updating", exe.display());
                if run(None).await.is_ok() {
                    return;
                }
            }
            seen = now;
            continue;
        }
        // Still being written? Wait until two looks agree.
        if now != seen {
            seen = now;
            continue;
        }
        let busy = g().busy.load(Ordering::Acquire);
        if now == *g().taken.lock() {
            // Whoever put it there (an updater, say) has started the update as well.
            if busy {
                log::info!("{} changed on disk: an update to it is already running", exe.display());
            }
            current = now;
            continue;
        }
        if busy {
            // Yet another one: its turn comes when the update is over. Here if that fails, and otherwise
            // in the new process, which is told what it was started from.
            continue;
        }
        // (An updater wrote it twice, or something touched it.)
        if let Some(from) = from.as_ref().filter(|f| f.holds.is_some() && now.as_ref().is_some_and(|now| now.len == f.len)) {
            match OnDisk::read(&exe).await {
                // Written just now: look again.
                None => continue,
                Some(read) if read.holds_same(from) => {
                    log::info!("{} was written again and is what runs here already: no update", exe.display());
                    current = now;
                    continue;
                }
                Some(_) => {}
            }
        }
        log::info!("{} changed on disk: updating", exe.display());
        match run(None).await {
            Ok(_) => return,
            // Not again until the file changes once more.
            Err(_) => current = now,
        }
    }
}

/// Resolves once this process handed the server over (it only relays from then on).
pub async fn handed_over() {
    let mut rx = g().handed.subscribe();
    while !*rx.borrow_and_update() {
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub fn is_handed_over() -> bool {
    *g().handed.borrow()
}

/// After a handoff the terminal is shared with the new process: a line this one read goes
/// there. False: not handed over, the line is this process's own.
pub fn console_line(line: &str) -> bool {
    if !is_handed_over() {
        return false;
    }
    if let Some(down) = g().downstream.lock().clone() {
        down.send(relay::CONSOLE, 0, line.as_bytes());
    }
    true
}

/// Life after the handoff: relay until nobody is left and pass stop signals on. Then this
/// process is only needed as the one a terminal or service manager started: it exits if
/// systemd follows the new process, and otherwise shrinks to a waiter that ends when the
/// new process does. Returns the exit code.
pub async fn relay_until_done(mut stop: mpsc::UnboundedReceiver<&str>) -> i32 {
    let g = g();
    let Some(down) = g.downstream.lock().clone() else { return 0 };
    let mut check = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = down.wait_down() => break,
            Some(_) = stop.recv() => down.send(relay::SHUTDOWN, 0, &[]),
            _ = check.tick() => {
                if g.settled.load(Ordering::Acquire) && down.sessions() == 0 {
                    if g.may_leave.load(Ordering::Acquire) {
                        log::info!("Nobody is left on the old process's connections: it exits");
                        return 0;
                    }
                    break;
                }
            }
        }
    }
    // The new process ended, or nobody is left to relay: all this process still does is
    // stand in for the new one, if anything.
    let child = g.child.lock().take();
    let Some(mut child) = child else { return 0 };
    let code = |s: std::process::ExitStatus| s.code().unwrap_or(1);
    // A process an update started, whose parent takes in what it leaves behind: it ends, and
    // the server it started becomes that parent's child.
    if g.adopted.load(Ordering::Acquire) {
        if let Ok(Some(s)) = child.try_wait() {
            return code(s);
        }
        log::info!("Nobody is left on the old process's connections: it exits (process {} runs the server)", child.id());
        return 0;
    }
    // The first process that takes in what later updates leave behind waits for whichever
    // process runs the server, however many updates come. Its waiter reaps the child itself.
    #[cfg(unix)]
    if sockets::adopts() {
        if !down.is_down() {
            log::info!("Nobody is left on the old process's connections: it only waits for the server (process {}) from here", child.id());
        }
        let e = sockets::become_waiter(child.id(), &mut stop).await;
        log::debug!("could not shrink to a waiter ({e}): waiting as is");
    }
    if let Ok(Some(s)) = child.try_wait() {
        return code(s);
    }
    #[cfg(unix)]
    {
        if !down.is_down() {
            log::info!("Nobody is left on the old process's connections: it only waits for the server (process {}) from here", child.id());
        }
        let e = sockets::become_waiter(child.id(), &mut stop).await;
        log::debug!("could not shrink to a waiter ({e}): waiting as is");
    }
    loop {
        tokio::select! {
            Some(_) = stop.recv() => down.send(relay::SHUTDOWN, 0, &[]),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                match child.try_wait() {
                    Ok(Some(s)) => return code(s),
                    Ok(None) => {}
                    Err(_) => return 0,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_file_that_changes_again_is_another_one() {
        let dir = std::env::temp_dir().join(format!("flint-taken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("flint");
        assert_eq!(OnDisk::look(&file), None);
        assert_eq!(OnDisk::look(&dir), None);
        std::fs::write(&file, "one").unwrap();
        let first = OnDisk::look(&file).unwrap();
        assert_eq!(OnDisk::look(&file).as_ref(), Some(&first));
        // (The new process is told of it in words.)
        let env = Env { file: Some(first.clone()), ..Default::default() };
        let told: Env = serde_json::from_str(&serde_json::to_string(&env).unwrap()).unwrap();
        assert_eq!(told.file.as_ref(), Some(&first));
        // An older server does not say.
        assert_eq!(serde_json::from_str::<Env>("{\"handoff\":1}").unwrap().file, None);
        // Another of the same size, a moment later.
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::write(&file, "two").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
        let second = OnDisk::look(&file).unwrap();
        assert_ne!(second, first);
        let of = |f: &std::path::Path| takes(Some(f.to_path_buf()));
        *g().taken.lock() = Some(first);
        assert!(!of(&file).await);
        *g().taken.lock() = Some(second);
        assert!(of(&file).await);
        // The same written once more is no other one, if somebody read what was in it.
        let read = OnDisk::read(&file).await.unwrap();
        assert_eq!(OnDisk::look(&file).as_ref(), Some(&read));
        let told: OnDisk = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        std::fs::write(&file, "two").unwrap();
        assert!(!of(&file).await);
        *g().taken.lock() = Some(told.clone());
        assert!(of(&file).await && OnDisk::look(&file).unwrap() != told);
        std::fs::write(&file, "six").unwrap();
        assert!(!of(&file).await);
        std::fs::remove_file(&file).unwrap();
        assert!(!of(&file).await);
        *g().taken.lock() = None;
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn upgrade_is_a_console_command_of_its_own() {
        assert_eq!(is_command("upgrade"), Some(None));
        assert_eq!(is_command("/upgrade  /srv/flint-next "), Some(Some(PathBuf::from("/srv/flint-next"))));
        assert_eq!(is_command("upgrades"), None);
        assert_eq!(is_command("say upgrade"), None);
    }

    #[tokio::test]
    async fn rcon_names_no_program() {
        let r = run_from_afar(Some(PathBuf::from("/bin/true"))).await;
        assert!(r.is_err_and(|e| e.contains("without a path")));
    }

    #[tokio::test]
    async fn answers_at_the_console_come_in_order() {
        static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let (answers, list) = mpsc::unbounded_channel();
        let (told, mut waiting): (Vec<_>, Vec<_>) = (0..4).map(|_| oneshot::channel()).unzip();
        waiting.drain(..).for_each(|w| answers.send(w).unwrap());
        drop(answers);
        let telling = tokio::spawn(tell_in_order(list, Duration::from_millis(300), |out| TOLD.lock().push(out)));
        // Answered from the last to the first, but for the second, which takes its time.
        let mut slow = None;
        for (i, t) in told.into_iter().enumerate().rev() {
            if i == 1 {
                slow = Some(t);
            } else {
                t.send(vec![format!("{i}a"), format!("{i}b")]).unwrap();
            }
        }
        telling.await.unwrap();
        assert_eq!(*TOLD.lock(), ["0a", "0b", "2a", "2b", "3a", "3b"]);
        slow.unwrap().send(vec!["late".into()]).unwrap();
        for _ in 0..200 {
            if TOLD.lock().len() == 7 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(TOLD.lock().last().unwrap(), "late");
    }

    #[test]
    fn the_check_reply_is_what_preflight_reads() {
        let v: serde_json::Value = serde_json::from_str(&check_reply()).unwrap();
        assert_eq!(v["flint_upgrade"], true);
        assert!((v["handoff_min"].as_u64().unwrap()..=v["handoff_max"].as_u64().unwrap()).contains(&(HANDOFF as u64)));
        assert_eq!(v["java"], crate::java::PROTOCOL);
        assert_eq!(v["bedrock"], crate::bedrock::PROTOCOL);
    }

    #[test]
    fn handoff_records_tolerate_other_versions() {
        // A newer process may add fields and an older one may lack some: both still read.
        let h: Handoff = serde_json::from_str(r#"{"handoff":1,"next_entity_id":42,"new_field":true,"sessions":[{"sid":0,"edition":"java","record":{"x":1},"extra":[1,2]}]}"#).unwrap();
        assert_eq!((h.next_entity_id, h.sessions.len(), h.routes.len()), (42, 1, 0));
        assert!(!h.sessions[0].sprinting);
        assert_eq!(h.sessions[0].busy, Busy::default());
        let h: Handoff = serde_json::from_str(r#"{"sessions":[{"busy":{"dig":{"at":[1,2,3],"ticks":7,"new":0},"new":1}}]}"#).unwrap();
        assert_eq!((h.sessions[0].busy.dig.unwrap().at, h.sessions[0].busy.ticks()), ([1, 2, 3], 7));
    }
}
