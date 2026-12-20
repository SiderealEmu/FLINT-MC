//! Bedrock Edition front end: 1.26.71, protocol 2259.
//!
//! One UDP socket carries both transports Bedrock clients use: RakNet (older clients) and
//! NetherNet's WebRTC traffic (1.26.60 and newer, which no longer speak RakNet). A single
//! receive task answers RakNet offline pings directly and routes datagrams of established
//! sessions to their own task through a bounded channel; NetherNet connections are found by
//! the ICE username of their first STUN request. NetherNet clients send their offers to the
//! HTTP signaling endpoint on the same port number over TCP, or over LAN discovery (UDP 7551).

pub mod auth;
mod conn;
mod item;
mod link;
mod mobs;
pub mod nethernet;
mod packets;
mod raknet;
mod recipes;
mod skin;

pub(crate) use item::disk_nbt as item_disk_nbt;
pub use link::Datagram;

use crate::config::Config;
use crate::game::GameHandle;
use link::Link;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

pub const PROTOCOL: i32 = 2259;
pub const VERSION_NAME: &str = "1.26.71";
/// The "level" shown under the server name in server lists.
pub const LEVEL_NAME: &str = "Flint";

/// Where datagrams from one address go: its session's task.
#[derive(Clone)]
pub struct Route {
    tx: mpsc::Sender<Datagram>,
    /// NetherNet sessions get every datagram from their address (STUN, DTLS); RakNet ones
    /// only connected datagrams (offline messages are answered by the receive loop).
    nethernet: bool,
}

pub type Sessions = Arc<Mutex<HashMap<SocketAddr, Route>>>;

/// Everything the Bedrock listeners share.
pub struct Hub {
    pub sock: Arc<UdpSocket>,
    /// The UDP socket's address (its port is the one NetherNet candidates name).
    pub addr: SocketAddr,
    pub cfg: Arc<Config>,
    pub game: GameHandle,
    shared: Arc<conn::Shared>,
    sessions: Sessions,
    pub nn: Option<nethernet::NetherNet>,
    /// Random value LAN clients echo in their login (ServerData nonce).
    pub lan_nonce: String,
}

impl Hub {
    /// Default game mode for server lists: 0 survival, 1 creative, 2 adventure.
    pub fn game_type(&self) -> i32 {
        match self.cfg.gamemode_id() {
            1 => 1,
            2 => 2,
            _ => 0,
        }
    }

    /// `GET /v1/join`: what the client shows before joining.
    pub fn status_json(&self) -> String {
        serde_json::json!({
            "name": self.cfg.motd,
            "protocol": PROTOCOL,
            "version": VERSION_NAME,
            "level": LEVEL_NAME,
            "players": self.game.online(),
            "maxPlayers": self.cfg.max_players,
            "gameType": self.game_type(),
        })
        .to_string()
    }

    /// Answer a NetherNet offer and start the connection's task. `assert`: include our
    /// identity (HTTP signaling); LAN answers go without, as vanilla's do.
    pub fn accept_offer(self: &Arc<Self>, offer: &str, addrs: &[SocketAddr], assert: bool, client: SocketAddr) -> Result<String, nethernet::Refused> {
        let nn = self.nn.as_ref().ok_or_else(|| nethernet::Refused::Offer("NetherNet is off".into()))?;
        // Without Minecraft encryption, a login could be replayed: in online mode the client
        // must prove it holds the key its login names (vanilla LAN offers carry no identity).
        let require = self.cfg.online_mode && assert;
        let (answer, session) = nn.answer(offer, addrs, assert, require, client)?;
        let (tx, rx) = mpsc::channel(1024);
        nn.register(&session, tx.clone());
        let ufrag = session.ufrag.clone();
        let hub = self.clone();
        tokio::spawn(async move {
            let r = conn::run(hub.sock.clone(), rx, Link::NetherNet(Box::new(session)), hub.cfg.clone(), hub.game.clone(), hub.shared.clone()).await;
            if let Err(e) = r {
                log::debug!("bedrock (NetherNet) {client}: {e}");
            }
            if let Some(nn) = &hub.nn {
                nn.unregister(&ufrag);
            }
            hub.sessions.lock().retain(|_, r| !r.tx.same_channel(&tx));
        });
        Ok(answer)
    }
}

pub async fn listen(cfg: Arc<Config>, game: GameHandle) -> std::io::Result<SocketAddr> {
    let sock = Arc::new(UdpSocket::bind(&cfg.bedrock.bind).await?);
    let addr = sock.local_addr()?;
    let guid: u64 = fastrand::u64(..);
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let shared = Arc::new(conn::Shared::new(&cfg));
    if let Some(keys) = shared.oidc.clone() {
        // Load Xbox Live signing keys in the background so the first login is quick.
        tokio::task::spawn_blocking(move || keys.ensure(None));
    }
    let nn = if cfg.bedrock.nethernet {
        match nethernet::identity::ServerKey::load_or_create(std::path::Path::new("nethernet-key.pem")) {
            Ok(key) => {
                let public: Vec<IpAddr> = cfg.bedrock.public_address.split(',').filter_map(|s| s.trim().trim_matches(['[', ']']).parse().ok()).collect();
                Some(nethernet::NetherNet::new(key, public))
            }
            Err(e) => {
                log::error!("NetherNet is off: could not load or create nethernet-key.pem: {e}");
                None
            }
        }
    } else {
        None
    };
    let hub = Arc::new(Hub {
        sock: sock.clone(),
        addr,
        cfg: cfg.clone(),
        game: game.clone(),
        shared: shared.clone(),
        sessions: sessions.clone(),
        nn,
        lan_nonce: format!("{:016x}", fastrand::u64(..)),
    });
    if let Some(nn) = &hub.nn {
        // Signaling: the same port number, over TCP.
        let bind = SocketAddr::new(addr.ip(), addr.port());
        match tokio::net::TcpListener::bind(bind).await {
            Ok(listener) => match nethernet::signaling::tls_acceptor(&cfg.bedrock.tls_cert, &cfg.bedrock.tls_key) {
                Ok(tls) => {
                    log::info!(
                        "Bedrock NetherNet signaling on {bind}/tcp ({}); server key fingerprint {}",
                        if tls.is_some() { "HTTP and HTTPS" } else { "HTTP" },
                        nn.key.fingerprint()
                    );
                    tokio::spawn(nethernet::signaling::serve(hub.clone(), listener, tls));
                }
                Err(e) => log::error!("NetherNet signaling is off: bad TLS certificate or key: {e}"),
            },
            Err(e) => log::error!("NetherNet signaling is off: cannot listen on {bind}/tcp: {e}"),
        }
        if cfg.bedrock.lan_visibility {
            let lan = SocketAddr::new(if addr.is_ipv4() { std::net::Ipv4Addr::UNSPECIFIED.into() } else { std::net::Ipv6Addr::UNSPECIFIED.into() }, nethernet::lan::PORT);
            match UdpSocket::bind(lan).await {
                Ok(s) => {
                    tokio::spawn(nethernet::lan::serve(hub.clone(), s));
                }
                Err(e) => log::warn!("Not visible to Bedrock LAN games lists: cannot listen on {lan}/udp: {e}"),
            }
        }
    }
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        loop {
            let (n, peer) = match sock.recv_from(&mut buf).await {
                Ok(v) => v,
                Err(e) => {
                    // Windows reports ICMP "port unreachable" as a recv error (WSAECONNRESET).
                    log::trace!("udp recv: {e}");
                    continue;
                }
            };
            let data = &buf[..n];
            if n == 0 {
                continue;
            }
            // Established session?
            let route = sessions.lock().get(&peer).cloned();
            if let Some(r) = route {
                if r.nethernet || data[0] & 0x80 != 0 {
                    // Drop on overload rather than buffer without bound; RakNet and SCTP resend.
                    let _ = r.tx.try_send(Datagram { from: peer, data: data.to_vec() });
                    continue;
                }
            }
            // A NetherNet client's first connectivity check from this address?
            if let Some(nn) = &hub.nn {
                if nethernet::is_stun(data) {
                    if let Some(tx) = nn.route_stun(data) {
                        let _ = tx.try_send(Datagram { from: peer, data: data.to_vec() });
                        sessions.lock().insert(peer, Route { tx, nethernet: true });
                    }
                    continue;
                }
            }
            let motd = || {
                format!(
                    "MCPE;{};{};{};{};{};{};{LEVEL_NAME};Creative;1;{};{};0;",
                    cfg.motd.replace(';', ""),
                    PROTOCOL,
                    VERSION_NAME,
                    game.online(),
                    cfg.max_players,
                    guid,
                    addr.port(),
                    addr.port()
                )
            };
            if let Some((reply, mtu)) = raknet::offline(data, &peer, guid, motd) {
                let _ = sock.send_to(&reply, peer).await;
                if let Some(mtu) = mtu {
                    let mut map = sessions.lock();
                    if map.contains_key(&peer) {
                        continue;
                    }
                    let (tx, rx) = mpsc::channel(1024);
                    map.insert(peer, Route { tx, nethernet: false });
                    drop(map);
                    let (sock, cfg, game, shared, sessions) = (sock.clone(), cfg.clone(), game.clone(), shared.clone(), sessions.clone());
                    tokio::spawn(async move {
                        let session = raknet::Session::new(peer, mtu);
                        if let Err(e) = conn::run(sock, rx, Link::RakNet(session), cfg, game, shared).await {
                            log::debug!("bedrock {peer}: {e}");
                        }
                        sessions.lock().remove(&peer);
                    });
                }
            }
        }
    });
    Ok(addr)
}

// ---------- live updates (temporary stubs) ----------

pub struct Parked;

impl Parked {
    pub fn entity_id(&self) -> i32 {
        0
    }
    pub fn record(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    pub fn pump(self, _mux: Arc<crate::upgrade::relay::Mux>, _sid: u32, _rx: mpsc::UnboundedReceiver<Vec<u8>>, _udp: Option<Arc<std::net::UdpSocket>>) {}
    pub fn resume_here(self, _resume: crate::game::Resume, _game: GameHandle) {}
}

pub fn resume_relayed(_mux: Arc<crate::upgrade::relay::Mux>, _sid: u32, _rx: mpsc::UnboundedReceiver<Vec<u8>>, _record: serde_json::Value, _resume: crate::game::Resume, _game: GameHandle) {}

pub fn route_addrs() -> Vec<SocketAddr> {
    Vec::new()
}
