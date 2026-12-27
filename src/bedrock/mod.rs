//! Bedrock Edition front end: 1.26.71, protocol 2259.
//!
//! One UDP socket carries both transports Bedrock clients use: RakNet (older clients) and
//! NetherNet's WebRTC traffic (1.26.60 and newer, which no longer speak RakNet). A single
//! receive task answers RakNet offline pings directly and routes datagrams of established
//! sessions to their own task through a bounded channel; NetherNet connections are found by
//! the ICE username of their first STUN request. NetherNet clients send their offers to the
//! HTTP signaling endpoint on the same port number over TCP, or over LAN discovery (UDP 7551).

pub mod auth;
pub(crate) mod biomes;
pub mod blocks;
mod camera;
mod conn;
pub(crate) mod custom_blocks;
mod display;
pub mod hand;
pub mod heads;
mod held;
mod item;
#[cfg(test)]
pub(crate) use item::wings::is_shown_as;
mod link;
pub mod mannequin;
mod mobs;
#[cfg(test)]
mod molang;
pub mod nethernet;
mod packets;
pub mod parts;
mod properties;
mod raknet;
mod recipes;
mod rules;
pub mod shared;
pub mod skin;
pub mod sounds;
mod stand;
pub(crate) mod structure;

pub use conn::{Parked, frame_block, resume_relayed};
pub(crate) use item::creative as creative_inventory;
pub(crate) use item::{carried_block, disk_nbt as item_disk_nbt};
pub(crate) use item::from_disk as item_from_disk;
pub(crate) use item::le;
pub(crate) use item::potion_of;
#[cfg(test)]
pub(crate) use item::registry_body as item_registry_body;
#[cfg(test)]
pub(crate) use item::tests::plugin_items_are_written_as_vanillas;
pub use link::Datagram;

/// What Bedrock calls a vanilla item (`minecraft:diamond`).
pub fn item_name(item: u16) -> Option<&'static str> {
    recipes::bedrock_name(crate::data::items::item(item).bedrock_id)
}

/// What Java calls the item that Bedrock calls so (`beef`), or once did (`planks` with the data 1): both
/// without `minecraft:`.
pub(crate) fn java_item(name: &str, data: u16) -> Option<&'static str> {
    use crate::data::items;
    use crate::world::building::{old_block_of_bedrock, old_item};
    let known = |id: u16| items::item(id).name;
    let now = recipes::bedrock_id(&format!("minecraft:{name}")).and_then(|id| items::item_from_bedrock(id, data)).filter(|id| *id != 0);
    let was = || old_block_of_bedrock(name).or_else(|| old_item(name, 0)).and_then(items::item_id);
    let of_data = old_item(name, data).filter(|_| data > 0).and_then(items::item_id);
    of_data.or(now).or_else(|| items::item_id(name)).or_else(was).or_else(|| items::item_id(&older_name(name, data)?)).map(known)
}

/// Names that only Bedrock had for items, and that its files still have here and there, in Java's words.
fn older_name(name: &str, data: u16) -> Option<String> {
    const PATTERNS: [&str; 8] = ["creeper", "skull", "flower", "mojang", "field_masoned", "bordure_indented", "piglin", "globe"];
    const BOATS: [&str; 9] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "bamboo", "cherry"];
    let now = match name {
        "appleenchanted" => "enchanted_golden_apple",
        "banner_pattern" => return Some(format!("{}_banner_pattern", PATTERNS.get(data as usize)?)),
        "carrotonastick" => "carrot_on_a_stick",
        "chest_boat" => {
            let wood = *BOATS.get(data as usize)?;
            return Some(format!("{wood}_chest_{}", if wood == "bamboo" { "raft" } else { "boat" }));
        }
        "clownfish" => "tropical_fish",
        "concretepowder" => return crate::world::building::old_item("concrete_powder", data).map(str::to_string),
        "darkoak_sign" => "dark_oak_sign",
        "emptymap" => "map",
        "evocation_illager_spawn_egg" => "evoker_spawn_egg",
        "fireball" => "fire_charge",
        "fireworkscharge" => "firework_star",
        "horsearmorleather" => "leather_horse_armor",
        "horsearmoriron" => "iron_horse_armor",
        "horsearmorgold" => "golden_horse_armor",
        "horsearmordiamond" => "diamond_horse_armor",
        "lodestone_compass" | "lodestonecompass" => "compass",
        "muttonraw" => "mutton",
        "muttoncooked" => "cooked_mutton",
        "netherstar" => "nether_star",
        "sealantern" => "sea_lantern",
        "totem" => "totem_of_undying",
        "turtle_shell_piece" => "turtle_scute",
        _ => return Some(format!("music_disc_{}", name.strip_prefix("record_")?)),
    };
    Some(now.to_string())
}

/// Java's name of the potion in a Bedrock bottle with this data value (Java has none of decay).
pub(crate) fn potion_name(data: u32) -> Option<&'static str> {
    item::POTIONS.get(data as usize).copied().filter(|&name| name != "decay")
}

/// The first Bedrock item network id no vanilla item uses: plugin items are numbered
/// from there.
pub fn first_custom_item_id() -> i16 {
    recipes::first_free_item_id()
}

use crate::config::Config;
use crate::game::GameHandle;
use crate::net::door::Door;
use link::Link;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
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

/// The packets every Bedrock connection gets, built once per process (the listener and
/// connections a live update carried over share them).
fn shared(cfg: &Config) -> Arc<conn::Shared> {
    static SHARED: OnceLock<Arc<conn::Shared>> = OnceLock::new();
    SHARED.get_or_init(|| Arc::new(conn::Shared::new(cfg))).clone()
}

/// Build now what the listener needs and takes a moment to make (the shared packets are
/// compressed, NetherNet makes a DTLS certificate), before anyone waits for it: at once, or
/// `aside` on threads of their own.
pub fn warm(cfg: &Config, aside: bool) {
    let nethernet = |cfg: &Config| {
        if cfg.bedrock.nethernet {
            WARM_NETHERNET.get_or_init(|| Mutex::new(nethernet_of(cfg)));
        }
    };
    if !aside {
        shared(cfg);
        return nethernet(cfg);
    }
    let thread = |name: &str| std::thread::Builder::new().name(name.into());
    let (a, b) = (cfg.clone(), cfg.clone());
    thread("bedrock-packets").spawn(move || drop(shared(&a))).expect("a thread for Bedrock's packets");
    thread("nethernet-keys").spawn(move || nethernet(&b)).expect("a thread for NetherNet's keys");
}

/// NetherNet's keys, made ahead by `warm` until the listener takes them.
static WARM_NETHERNET: OnceLock<Mutex<Option<nethernet::NetherNet>>> = OnceLock::new();

/// What `warm` made, once it is there.
fn warmed(cfg: &Config) -> (Arc<conn::Shared>, Option<nethernet::NetherNet>) {
    let nn = cfg.bedrock.nethernet.then(|| WARM_NETHERNET.get_or_init(|| Mutex::new(None)).lock().take().or_else(|| nethernet_of(cfg)));
    (shared(cfg), nn.flatten())
}

/// NetherNet with the server's key (`nethernet-key.pem`, made on the first start).
fn nethernet_of(cfg: &Config) -> Option<nethernet::NetherNet> {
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
}

/// The listener's sessions, for live updates.
static SESSIONS: OnceLock<Sessions> = OnceLock::new();

/// The addresses this process's Bedrock sessions talk from: after a live update the next
/// process reads the UDP socket and passes their datagrams back here.
pub fn route_addrs() -> Vec<SocketAddr> {
    let mut v: Vec<SocketAddr> = SESSIONS.get().map(|s| s.lock().keys().copied().collect()).unwrap_or_default();
    v.sort();
    v
}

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
    /// Places for those who are not in the game yet.
    door: Arc<Door>,
    /// And for offers of the LAN list: nobody has to show there that an address is theirs.
    lan_door: Arc<Door>,
}

/// Connections on their way into the game: from one address, and in all.
const DOOR_EACH: usize = 32;
const DOOR_ALL: usize = 1024;
/// With more than this many, a client has to show first that it gets what is sent to it.
const MANY: usize = 64;
const LAN_EACH: usize = 8;
const LAN_ALL: usize = 64;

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
        let entry = self.game.list_entry();
        let (name, second) = entry.lines();
        serde_json::json!({
            "name": name,
            "protocol": PROTOCOL,
            "version": VERSION_NAME,
            "level": second.unwrap_or(LEVEL_NAME),
            "players": entry.online,
            "maxPlayers": entry.max_players,
            "gameType": self.game_type(),
        })
        .to_string()
    }

    /// Answer a NetherNet offer and start the connection's task. `assert`: include our
    /// identity (HTTP signaling); LAN answers go without, as vanilla's do.
    pub fn accept_offer(self: &Arc<Self>, offer: &str, addrs: &[SocketAddr], assert: bool, client: SocketAddr) -> Result<String, nethernet::Refused> {
        let nn = self.nn.as_ref().ok_or_else(|| nethernet::Refused::Offer("NetherNet is off".into()))?;
        // During a live update nobody new is let in here: the next process takes them.
        if *crate::upgrade::gate().borrow() != crate::upgrade::Gate::Open {
            return Err(nethernet::Refused::Offer("the server is updating".into()));
        }
        let door = if assert { &self.door } else { &self.lan_door };
        let ticket = door.ticket(client.ip()).ok_or_else(|| nethernet::Refused::Offer("too many connections under way".into()))?;
        let login = crate::upgrade::login_with(Some(ticket));
        // Without Minecraft encryption, a login could be replayed: in online mode the client
        // must prove it holds the key its login names (vanilla LAN offers carry no identity).
        let require = self.cfg.online_mode && assert;
        let (answer, session) = nn.answer(offer, addrs, assert, require, client)?;
        let (tx, rx) = mpsc::channel(1024);
        nn.register(&session, tx.clone());
        let ufrag = session.ufrag.clone();
        let hub = self.clone();
        let done = {
            let hub = hub.clone();
            conn::Cleanup::new(move || {
                if let Some(nn) = &hub.nn {
                    nn.unregister(&ufrag);
                }
                hub.sessions.lock().retain(|addr, r| {
                    let mine = r.tx.same_channel(&tx);
                    if mine {
                        crate::upgrade::route(addr, false);
                    }
                    !mine
                });
            })
        };
        tokio::spawn(async move {
            let r = conn::run(hub.sock.clone(), rx, Link::NetherNet(Box::new(session)), hub.cfg.clone(), hub.game.clone(), hub.shared.clone(), login, done).await;
            if let Err(e) = r {
                log::debug!("bedrock (NetherNet) {client}: {e}");
            }
        });
        Ok(answer)
    }

    /// Hand a datagram to the session it belongs to: one of this process's, or one an
    /// older process still holds after a live update. False: it belongs to no session.
    fn deliver(&self, peer: SocketAddr, data: &[u8]) -> bool {
        let route = self.sessions.lock().get(&peer).cloned();
        if let Some(r) = route {
            if r.nethernet || data[0] & 0x80 != 0 {
                // Drop on overload rather than buffer without bound; RakNet and SCTP resend.
                let _ = r.tx.try_send(Datagram { from: peer, data: data.to_vec() });
                return true;
            }
        }
        // Connected RakNet datagrams, and everything WebRTC sends (STUN, DTLS records).
        let stun = nethernet::is_stun(data);
        let session_traffic = data[0] & 0x80 != 0 || stun || (20..64).contains(&data[0]);
        if session_traffic && crate::upgrade::is_legacy(&peer) && crate::upgrade::to_upstream(&peer, data) {
            return true;
        }
        if !stun {
            return false;
        }
        // A NetherNet client's first connectivity check from this address?
        if let Some(tx) = self.nn.as_ref().and_then(|nn| nn.route_stun(data)) {
            let _ = tx.try_send(Datagram { from: peer, data: data.to_vec() });
            self.sessions.lock().insert(peer, Route { tx, nethernet: true });
            crate::upgrade::route(&peer, true);
            return true;
        }
        // Or a client of an older process, talking from a new address.
        crate::upgrade::to_upstream(&peer, data) || self.nn.is_some()
    }
}

pub async fn listen(cfg: Arc<Config>, game: GameHandle) -> std::io::Result<SocketAddr> {
    let sock = Arc::new(crate::upgrade::udp_socket("bedrock", &cfg.bedrock.bind).await?);
    let addr = sock.local_addr()?;
    let guid: u64 = fastrand::u64(..);
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let _ = SESSIONS.set(sessions.clone());
    // Signaling: the same port number, over TCP.
    let bind = SocketAddr::new(addr.ip(), addr.port());
    let signaling = if cfg.bedrock.nethernet { Some(crate::upgrade::tcp_listener("bedrock-signaling", &bind.to_string()).await) } else { None };
    let lan = SocketAddr::new(if addr.is_ipv4() { std::net::Ipv4Addr::UNSPECIFIED.into() } else { std::net::Ipv6Addr::UNSPECIFIED.into() }, nethernet::lan::PORT);
    let lan_sock = if cfg.bedrock.nethernet && cfg.bedrock.lan_visibility { Some(crate::upgrade::udp_socket("bedrock-lan", &lan.to_string()).await) } else { None };
    // What `warm` makes may take a moment longer than the rest of the start. What clients
    // send meanwhile waits in the sockets, and so does a live update.
    let starting = crate::upgrade::login();
    let serve = async move {
        let (shared, nn) = {
            let cfg = cfg.clone();
            tokio::task::spawn_blocking(move || warmed(&cfg)).await.expect("what Bedrock's listener needs")
        };
        if let Some(keys) = shared.oidc.clone() {
            // Load Xbox Live signing keys in the background so the first login is quick.
            tokio::task::spawn_blocking(move || keys.ensure(None));
        }
        let hub = Arc::new(Hub {
            sock: sock.clone(),
            addr,
            cfg: cfg.clone(),
            game: game.clone(),
            shared: shared.clone(),
            sessions: sessions.clone(),
            nn,
            lan_nonce: format!("{:016x}", fastrand::u64(..)),
            door: Door::new(DOOR_EACH, DOOR_ALL),
            lan_door: Door::new(LAN_EACH, LAN_ALL),
        });
        if let Some(nn) = &hub.nn {
            match signaling {
                None => {}
                Some(Ok(listener)) => {
                    let tls = nethernet::signaling::Certificate::load(&cfg.bedrock.tls_cert, &cfg.bedrock.tls_key);
                    log::info!(
                        "Bedrock NetherNet signaling on {bind}/tcp ({}); server key fingerprint {}",
                        if tls.as_ref().is_some_and(|t| t.acceptor().is_some()) { "HTTP and HTTPS" } else { "HTTP" },
                        nn.key.fingerprint()
                    );
                    tokio::spawn(nethernet::signaling::serve(hub.clone(), listener, tls));
                }
                Some(Err(e)) => log::error!("NetherNet signaling is off: cannot listen on {bind}/tcp: {e}"),
            }
            match lan_sock {
                None => {}
                Some(Ok(s)) => {
                    tokio::spawn(nethernet::lan::serve(hub.clone(), s));
                }
                Some(Err(e)) => log::warn!("Not visible to Bedrock LAN games lists: cannot listen on {lan}/udp: {e}"),
            }
        }
        // After a live update the next process reads the socket and passes this one's
        // datagrams back.
        {
            let hub = hub.clone();
            crate::upgrade::set_udp_feed(move |peer, data| {
                if !data.is_empty() {
                    hub.deliver(peer, data);
                }
            });
        }
        tokio::spawn(async move {
            let mut buf = vec![0u8; 2048];
            let mut gate = crate::upgrade::gate();
            let cookies = raknet::Cookies::new();
            loop {
                // During a live update the sessions that exist are still served, but nobody
                // new is taken; afterwards the socket is the next process's to read.
                let Some(open) = crate::upgrade::reading(&mut gate).await else { return };
                let received = tokio::select! {
                    r = sock.recv_from(&mut buf) => r,
                    _ = gate.changed() => continue,
                };
                let (n, peer) = match received {
                    Ok(v) => v,
                    Err(e) => {
                        // Windows reports ICMP "port unreachable" as a recv error (WSAECONNRESET).
                        log::trace!("udp recv: {e}");
                        continue;
                    }
                };
                let data = &buf[..n];
                if n == 0 || hub.deliver(peer, data) || !open {
                    continue;
                }
                let motd = || {
                    let entry = game.list_entry();
                    let (name, second) = entry.lines();
                    format!(
                        "MCPE;{};{};{};{};{};{};{};Creative;1;{};{};0;",
                        name.replace(';', ""),
                        PROTOCOL,
                        VERSION_NAME,
                        entry.online,
                        entry.max_players,
                        guid,
                        second.unwrap_or(LEVEL_NAME).replace(';', ""),
                        addr.port(),
                        addr.port()
                    )
                };
                if let Some((reply, mtu)) = raknet::offline(data, &peer, guid, &cookies, hub.door.waiting() > MANY, motd) {
                    if let Some(mtu) = mtu {
                        // (Asked again: the answer was lost.)
                        if sessions.lock().contains_key(&peer) {
                            let _ = sock.send_to(&reply, peer).await;
                            continue;
                        }
                        let Some(ticket) = hub.door.ticket(peer.ip()) else { continue };
                        let (tx, rx) = mpsc::channel(1024);
                        sessions.lock().insert(peer, Route { tx, nethernet: false });
                        let login = crate::upgrade::login_with(Some(ticket));
                        let (sock, cfg, game, shared, sessions) = (sock.clone(), cfg.clone(), game.clone(), shared.clone(), sessions.clone());
                        let done = conn::Cleanup::new(move || {
                            sessions.lock().remove(&peer);
                            crate::upgrade::route(&peer, false);
                        });
                        tokio::spawn(async move {
                            let session = raknet::Session::new(peer, mtu);
                            if let Err(e) = conn::run(sock, rx, Link::RakNet(session), cfg, game, shared, login, done).await {
                                log::debug!("bedrock {peer}: {e}");
                            }
                        });
                    }
                    let _ = sock.send_to(&reply, peer).await;
                }
            }
        });
        drop(starting);
    };
    // (In a live update everything was made before the old process let go.)
    if crate::upgrade::taking_over() { serve.await } else { drop(tokio::spawn(serve)) }
    Ok(addr)
}

