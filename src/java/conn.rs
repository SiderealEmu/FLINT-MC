//! One Java Edition connection: handshake → status | login → configuration → play.

use super::codec::{FrameReader, FrameWriter};
use super::packets::{JavaPut, angle, cb, offline_uuid, sb, status_json, unpack_block_pos};
use super::signed;
use farewell::{Listens, Stage};
use crate::config::Config;
use crate::data::java_blocks::{shown, shown_moving};
use crate::data::{self, generated as ids};
use crate::game::command_out::{CmdEvent, TeamInfo};
use crate::game::hashed::Hashed;
use crate::game::player::PlayedOn;
use crate::game::{ClientAsk, Crossing, DamageKind, DebugOf, Dig, Edition, EntityKind, EntitySnapshot, EntityToldAt, Event, EventRx, GameHandle, PlayerSnapshot, Pos, SectionChange, ToGame, inventory};
use crate::net::buf::{Put, Reader};
use crate::net::pace::Pace;
use crate::plugin::{content, menu_pictures, mods};
use crate::world::{ChunkPos, view::View};
use crate::world::dim::Dim;
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use uuid::Uuid;

/// The team of what must not shove the client's player (`Event::ShoveNobody`).
const STILL: &str = "flint.still";

mod ahead;
pub(crate) mod apart;
mod drawings;
mod sparks;
mod blockfx;
mod bossbars;
mod cmd;
mod farewell;
mod held;
mod lists_again;
mod low_pictures;
mod on_body;
mod mod_told;
mod new_mount;
mod pack_again;
pub use mod_told::told_mods;
mod shown;
mod full_picture;
mod plugin_blocks;
mod plugin_screen;
mod relight;
mod scene;
mod server_menu;
mod sounds;
mod stay;
pub(crate) use sounds::sound_source;
mod tune;

pub use held::KEPT;

/// Data shared by all Java connections, built once at startup.
pub struct Shared {
    /// Pre-framed (and, if enabled, pre-compressed) registry + tag packets: the frames
    /// before vanilla's tags, its tags, and the frames after them (data packs that change
    /// tags send their own in its place).
    config_frames: [Vec<u8>; 3],
    /// The oldest protocol that may join.
    oldest: i32,
    /// Online mode: check Java accounts with the 26.4 key exchange and Mojang's session server.
    pub online: bool,
    /// server-icon.png (or the world's icon.png), base64, for the server list.
    favicon: Option<String>,
    /// The status reply and when it was built: vanilla rebuilds it every 5 seconds.
    status: parking_lot::Mutex<Option<(std::time::Instant, Option<Arc<crate::game::Listing>>, Arc<str>)>>,
    /// bug-report-link, shown in the client's pause menu (vanilla server links).
    bug_report_link: Option<String>,
    /// codeofconduct/<language>.txt texts, when the code of conduct is on.
    code_of_conduct: HashMap<String, String>,
    /// The server resource pack every client is offered.
    resource_pack: Option<ResourcePack>,
    /// Who is told of the world before they have answered everything (conn/ahead.rs).
    ahead: Arc<ahead::Ahead>,
}

/// Vanilla `ServerResourcePackInfo` from the resource-pack settings.
struct ResourcePack {
    id: Uuid,
    url: String,
    hash: String,
    required: bool,
    prompt: Option<crate::text::Text>,
}

impl ResourcePack {
    /// Vanilla `getServerPackInfo`.
    fn from_config(cfg: &Config) -> Option<ResourcePack> {
        let url = cfg.resource_pack.trim();
        if url.is_empty() {
            return None;
        }
        let hash = cfg.resource_pack_sha1.trim().to_string();
        if hash.is_empty() {
            log::warn!("You specified a resource pack without providing a sha1 hash. Pack will be updated on the client only if you change the name of the pack.");
        } else if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            log::warn!("Invalid sha1 for resource-pack-sha1");
        }
        let prompt = (!cfg.resource_pack_prompt.is_empty())
            .then(|| match serde_json::from_str::<serde_json::Value>(&cfg.resource_pack_prompt) {
                Ok(v) => Some(crate::text::Text(crate::world::worldgen::structure::template::json_to_nbt(&v))),
                Err(e) => {
                    log::warn!("Failed to parse resource pack prompt '{}': {e}", cfg.resource_pack_prompt);
                    None
                }
            })
            .flatten();
        let id = if cfg.resource_pack_id.is_empty() {
            // `UUID.nameUUIDFromBytes(url)`: MD5, version 3.
            let mut h = super::packets::md5(url.as_bytes());
            h[6] = (h[6] & 0x0f) | 0x30;
            h[8] = (h[8] & 0x3f) | 0x80;
            let id = Uuid::from_bytes(h);
            log::warn!("resource-pack-id missing, using default of {id}");
            id
        } else {
            match Uuid::parse_str(&cfg.resource_pack_id) {
                Ok(id) => id,
                Err(_) => {
                    log::warn!("Failed to parse '{}' into UUID", cfg.resource_pack_id);
                    return None;
                }
            }
        };
        Some(ResourcePack { id, url: url.to_string(), hash, required: cfg.require_resource_pack, prompt })
    }
}

/// Vanilla `readCodeOfConducts`: every codeofconduct/<language>.txt, colour codes removed.
fn read_codes_of_conduct(cfg: &Config) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if !cfg.enable_code_of_conduct {
        return out;
    }
    let Ok(dir) = std::fs::read_dir("codeofconduct") else {
        log::error!("Code of Conduct folder does not exist: codeofconduct");
        return out;
    };
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(lang) = name.strip_suffix(".txt") else { continue };
        match std::fs::read_to_string(entry.path()) {
            Ok(text) => {
                let joined = text.lines().collect::<Vec<_>>().join("\n");
                out.insert(lang.to_lowercase(), strip_color(&joined));
            }
            Err(e) => log::error!("Failed to read Code of Conduct file {name}: {e}"),
        }
    }
    out
}

/// Vanilla `StringUtil.stripColor`: drops `§x` codes.
fn strip_color(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(ch) = it.next() {
        if ch == '§' {
            it.next();
        } else {
            out.push(ch);
        }
    }
    out
}

/// What the configuration phase still has to do after the registries (vanilla configuration
/// tasks), in order.
#[derive(Clone, Copy, PartialEq)]
enum CfgTask {
    CodeOfConduct,
    ResourcePack,
    /// The pack Flint builds from what plugins add (`plugin::content`).
    PluginPack,
    /// The pack with Bedrock's look (`looks`).
    LookPack,
}

impl Setup {
    /// Before the client said anything.
    fn unsaid() -> Self {
        // (Vanilla's `requestedViewDistance` is 2 until the client says otherwise.)
        Self { asked: None, particles: 0, chat_mode: 0, sim_view: 2, allows_listing: false, worn: (0, false), text_filter: false, locale: "en_us".into(), companion: 0, animates: false, has_pack: false, brand: String::new(), menu: Default::default() }
    }

    /// `client_information`.
    fn settings(&mut self, data: &[u8], cfg: &Config) -> io::Result<()> {
        let mut r = Reader::new(data);
        self.locale = r.str(16)?.to_lowercase();
        let (view, allows, particles, chat, worn, filter) = tune::client_information(&mut r)?;
        (self.worn, self.text_filter, self.allows_listing) = (worn, filter, allows);
        (self.asked, self.sim_view) = (Some(view), view.clamp(2, cfg.real_view() as i32));
        (self.particles, self.chat_mode) = (particles, chat);
        Ok(())
    }
}

impl Shared {
    pub fn new(cfg: &Config) -> Self {
        let writer = || {
            let mut w = FrameWriter::new(9); // compressed once, so spend effort on size
            if cfg.java.compression_threshold >= 0 {
                w.set_threshold(cfg.java.compression_threshold as usize);
            }
            w
        };
        let mut parts = [writer(), writer(), writer()];
        let mut part = 0;
        let mut r = Reader::new(data::java_config());
        while r.remaining() > 0 {
            let n = r.uvar().unwrap() as usize;
            let frame = r.take(n).unwrap();
            let tags = Reader::new(frame).uvar().ok() == Some(cb::CFG_UPDATE_TAGS as u32);
            if tags {
                part = 1;
            }
            parts[part].frame(frame);
            if tags {
                part = 2;
            }
        }
        let [a, b, c] = parts;
        let w_out = [a.out, b.out, c.out];
        let bug_report_link = (!cfg.bug_report_link.trim().is_empty()).then(|| cfg.bug_report_link.trim().to_string());
        Self { config_frames: w_out, oldest: super::older::oldest(&cfg.java.oldest_version), online: cfg.online_mode, favicon: load_icon(cfg), status: Default::default(), bug_report_link, code_of_conduct: read_codes_of_conduct(cfg), resource_pack: ResourcePack::from_config(cfg), ahead: Arc::new(ahead::Ahead::new(cfg.java.quick_join)) }
    }
}

/// Vanilla `loadStatusIcon`: server-icon.png next to the server, else the world's icon.png;
/// it must be a 64x64 PNG.
fn load_icon(cfg: &Config) -> Option<String> {
    use base64::Engine;
    let path = [std::path::PathBuf::from("server-icon.png"), std::path::Path::new(&cfg.world).join("icon.png")].into_iter().find(|p| p.is_file())?;
    let bytes = std::fs::read(&path).ok()?;
    // PNG signature, then the IHDR chunk: width and height as big-endian u32s.
    let dims = (bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR")
        .then(|| (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap())));
    match dims {
        Some((64, 64)) => Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
        Some((w, h)) => {
            log::error!("Couldn't load server icon {}: it is {w}x{h}, but must be 64x64", path.display());
            None
        }
        None => {
            log::error!("Couldn't load server icon {}: not a PNG", path.display());
            None
        }
    }
}


/// How a player looks who says so: clients count their turns on and on, the server keeps them
/// within one, and heads up or down no further than they go.
fn turned(yaw: f32, pitch: f32) -> [f32; 2] {
    use crate::game::mob::wrap_degrees;
    [wrap_degrees(yaw), wrap_degrees(pitch).clamp(-90.0, 90.0)]
}

/// `containsInvalidValues`: a client says it, or what it rides, is where nobody can be. (Too far
/// out is no such place: it counts as the edge.)
fn no_place(at: [f64; 3], yaw: f32, pitch: f32) -> bool {
    at.iter().any(|v| v.is_nan()) || !yaw.is_finite() || !pitch.is_finite()
}

fn err(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

impl From<crate::net::buf::DecodeError> for io::Error {
    fn from(e: crate::net::buf::DecodeError) -> Self {
        io::Error::new(io::ErrorKind::InvalidData, e.0)
    }
}

/// The connection's byte stream: the client's socket, or (after a live update) a relay to
/// the older server process that still holds the socket.
enum Sock {
    Tcp(TcpStream),
    Relay(crate::upgrade::relay::Stream),
}

impl tokio::io::AsyncRead for Sock {
    fn poll_read(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<io::Result<()>> {
        match &mut *self {
            Sock::Tcp(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            Sock::Relay(s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl tokio::io::AsyncWrite for Sock {
    fn poll_write(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<io::Result<usize>> {
        match &mut *self {
            Sock::Tcp(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            Sock::Relay(s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }
    fn poll_flush(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<io::Result<()>> {
        match &mut *self {
            Sock::Tcp(s) => std::pin::Pin::new(s).poll_flush(cx),
            Sock::Relay(s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }
    fn poll_shutdown(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<io::Result<()>> {
        match &mut *self {
            Sock::Tcp(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            Sock::Relay(s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// How long a client may take nothing of what it is sent (as long as vanilla waits for a word),
/// and the bytes a second that the slowest line still takes.
const WRITE_PATIENCE: Duration = Duration::from_secs(30);
const SLOWEST_LINE: u64 = 32 * 1024;

struct Conn {
    sock: Sock,
    rd: FrameReader,
    wr: FrameWriter,
    /// What the client understands now, and the packet of its that is being handled: for the
    /// words it gets when the connection ends (conn/farewell.rs).
    stage: Stage,
    last: Option<i32>,
    /// How much of what the client says is listened to at once.
    pace: Pace,
    /// Whole packets are left in `rd` that its pace did not allow to read yet.
    behind: bool,
    /// It is told things before it has answered the ones before (conn/ahead.rs), and may still
    /// speak in this earlier state than the one it is told things in.
    ahead: bool,
    hears: Option<Listens>,
    /// When it was told that it is logged in, and how long the answer took.
    told: std::time::Instant,
    trip: Option<Duration>,
}

impl Conn {
    async fn flush(&mut self) -> io::Result<()> {
        if !self.wr.out.is_empty() {
            self.wr.seal().await;
            // Someone who takes nothing any more would be waited for without end, and what
            // happens around them meanwhile piles up.
            let patience = WRITE_PATIENCE + Duration::from_secs(self.wr.out.len() as u64 / SLOWEST_LINE);
            tokio::time::timeout(patience, self.write_out()).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
            self.wr.after_flush();
        }
        Ok(())
    }

    async fn write_out(&mut self) -> io::Result<()> {
        let sent = self.write_until_answered().await?;
        self.sock.write_all(&self.wr.out[sent..]).await
    }

    /// Read until one full packet is available; returns (id, payload).
    async fn read_packet(&mut self) -> io::Result<(i32, Vec<u8>)> {
        self.last = None;
        while let Some(wait) = self.pace.wait() {
            tokio::time::sleep(wait).await;
        }
        loop {
            if let Some((id, body)) = self.next()? {
                self.last = Some(id);
                self.pace.spend(10.0, body.len());
                return Ok((id, body));
            }
            let start = self.rd.buf.len();
            if self.sock.read_buf(&mut self.rd.buf).await? == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed"));
            }
            self.rd.decrypt_from(start);
        }
    }

    /// The next packet of those that are here already; (id, payload). What a client of an
    /// older version says is turned into today's words (`older`).
    fn next(&mut self) -> io::Result<Option<(i32, Vec<u8>)>> {
        loop {
            if let Some(p) = self.wr.older.as_mut().and_then(|o| o.waiting.pop_front()) {
                return Ok(Some(p));
            }
            let Some(p) = self.rd.next()? else { return Ok(None) };
            let mut r = Reader::new(p.as_slice());
            let id = r.var()?;
            match &mut self.wr.older {
                None => return Ok(Some((id, r.rest().to_vec()))),
                Some(o) => o.incoming(id, r.rest())?,
            }
        }
    }

    /// Whether an older client's packet became several, and some of them are still to come.
    fn halfway(&self) -> bool {
        self.wr.older.as_ref().is_some_and(|o| !o.waiting.is_empty())
    }

    /// The protocol the client speaks.
    fn protocol(&self) -> i32 {
        self.wr.older.as_ref().map_or(super::PROTOCOL, |o| o.protocol())
    }

    /// The states whose looks are entities to this client (`java_blocks::apart_table`).
    fn apart_table(&self) -> Option<&'static [bool]> {
        self.wr.older.as_ref().map_or_else(crate::data::java_blocks::apart_table, |o| o.apart_table())
    }

    fn send(&mut self, id: i32, f: impl FnOnce(&mut Vec<u8>)) {
        f(self.wr.begin(id));
        self.wr.finish();
    }

    fn finish_configuration(&mut self) {
        self.send(cb::CFG_FINISH, |_| {});
        self.stage = Stage::Between(Listens::Configuration);
    }
}

/// `ticket`: its place among those who are not in the game.
pub async fn handle(sock: TcpStream, peer: SocketAddr, cfg: Arc<Config>, game: GameHandle, shared: Arc<Shared>, ticket: crate::net::door::Ticket) -> io::Result<()> {
    // Plugin items come with a resource pack, which Java clients fetch over HTTP: Flint
    // serves it on this same port, so a download can arrive here instead of the game.
    // So does the look of the other edition (`looks`).
    if (content::get().is_some() || crate::looks::java_pack().is_some()) && super::http::is_request(&sock).await {
        return super::http::serve(sock).await;
    }
    let local = sock.local_addr().ok();
    // A live update waits for connections that are logging in to reach the game.
    let logging_in = crate::upgrade::login_with(Some(ticket));
    let mut c = Conn { sock: Sock::Tcp(sock), rd: FrameReader::new(), wr: FrameWriter::new(cfg.compression_level), stage: Stage::Login, last: None, pace: Pace::default(), behind: false, ahead: false, hears: None, told: std::time::Instant::now(), trip: None };

    // Vanilla's `LegacyQueryHandler` looks at the first bytes a connection sends: a pre-1.7
    // server list ping starts with 0xFE and gets the old kick-packet answer.
    // The server list settings can change while the server runs (the management server).
    let live = &game.control;
    let status_on = live.enable_status.load(std::sync::atomic::Ordering::Relaxed);
    if status_on && cfg.enable_legacy_status {
        let n = tokio::time::timeout(Duration::from_secs(10), c.sock.read_buf(&mut c.rd.buf)).await.map_err(|_| err("handshake timeout"))??;
        if n == 0 {
            return Ok(());
        }
        let entry = game.list_entry();
        if let Some(reply) = legacy_status(&c.rd.buf, &crate::text::plainly_coded(&entry.motd), entry.online, entry.max_players, &cfg.allowed_connection_ids) {
            c.sock.write_all(&reply).await?;
            c.sock.flush().await?;
            return Ok(());
        }
    }
    let (id, data) = tokio::time::timeout(Duration::from_secs(10), c.read_packet()).await.map_err(|_| err("handshake timeout"))??;
    if id != sb::INTENTION {
        return Err(err("expected handshake"));
    }
    let mut r = Reader::new(&data);
    let protocol = r.var()?;
    // The address the client dialled: where it can reach this server (the pack download).
    // Anything after a `?` are properties a proxy or launcher added, not the address.
    let (host, query) = split_dialled(r.str(1024)?);
    let allowed = connection_allowed(&cfg.allowed_connection_ids, query);
    let dialled = Dialled { host: host.to_string(), port: r.u16_be()?, local, transferred: false, velocity: false };
    let intent = r.var()?;
    // `ServerHandshakePacketListenerImpl.handleIntention`: allowed-connection-ids closes
    // any other connection before it gets an answer.
    if !allowed {
        return Ok(());
    }
    match intent {
        // enable-status = false: vanilla closes the connection instead of answering.
        1 if !status_on => Ok(()),
        1 => status(&mut c, &cfg, &game, &shared, if shared.oldest <= protocol { protocol } else { super::PROTOCOL }).await,
        3 if !live.accepts_transfers.load(std::sync::atomic::Ordering::Relaxed) => {
            c.goodbye(&crate::text::Text::key("multiplayer.disconnect.transfers_disabled")).await
        }
        2 | 3 => {
            if protocol != super::PROTOCOL && protocol >= shared.oldest {
                c.wr.older = super::older::Older::new(protocol);
            }
            if protocol != c.protocol() {
                // Vanilla `beginLogin`: clients older than 1.16.4 (protocol 754) are told to
                // update; the rest that the server can't take them.
                let key = if protocol < 754 { "multiplayer.disconnect.outdated_client" } else { "multiplayer.disconnect.incompatible" };
                return c.goodbye(&crate::text::Text::tr(key, vec![super::VERSION_NAME.into()])).await;
            }
            crate::looks::settled().await;
            login(c, peer, cfg, game, shared, logging_in, Dialled { transferred: intent == 3, ..dialled }).await
        }
        _ => Err(err("bad intent")),
    }
}

/// `protocol`: the client's where it may join, so that its list says so.
async fn status(c: &mut Conn, cfg: &Config, game: &GameHandle, shared: &Shared, protocol: i32) -> io::Result<()> {
    let mut asked = false;
    loop {
        let (id, data) = tokio::time::timeout(Duration::from_secs(10), c.read_packet()).await.map_err(|_| err("status timeout"))??;
        match id {
            // `ServerStatusPacketListenerImpl`: whoever asks twice is shown the door.
            sb::STATUS_REQUEST if asked => return Ok(()),
            sb::STATUS_REQUEST => {
                asked = true;
                let json = {
                    let mut cached = shared.status.lock();
                    let entry = game.list_entry();
                    match &*cached {
                        Some((at, own, json)) if at.elapsed() < Duration::from_secs(5) && *own == entry.own => json.clone(),
                        _ => {
                            let own = entry.own.as_deref();
                            // hide-online-players: the count without names. Lines a plugin
                            // wrote take the names' place (nobody has their id).
                            let sample = match own.filter(|l| !l.hover.is_empty()) {
                                Some(l) => Some(l.hover.iter().map(|line| (Uuid::nil(), line.clone())).collect()),
                                None => (!game.control.hide_online_players.load(std::sync::atomic::Ordering::Relaxed)).then(|| game.player_sample()),
                            };
                            let icon = own.and_then(|l| l.icon.as_deref()).or(shared.favicon.as_deref());
                            let json: Arc<str> = status_json(&entry.motd, entry.online, entry.max_players, sample.as_deref(), icon, super::services::enforce_secure_chat(), &cfg.status_contact_details).into();
                            *cached = Some((std::time::Instant::now(), entry.own.clone(), json.clone()));
                            json
                        }
                    }
                };
                let ours = format!("\"protocol\":{}", super::PROTOCOL);
                match protocol {
                    super::PROTOCOL => c.send(cb::STATUS_RESPONSE, |b| b.str(&json)),
                    p if super::older::of(p).is_some() => c.send(cb::STATUS_RESPONSE, |b| b.str(&json.replacen(&ours, &format!("\"protocol\":{p}"), 1))),
                    _ => c.send(cb::STATUS_RESPONSE, |b| b.str(&json)),
                }
            }
            sb::PING_REQUEST => {
                c.send(cb::PONG_RESPONSE, |b| b.bytes(&data));
                c.flush().await?;
                return Ok(());
            }
            _ => return Err(err("bad status packet")),
        }
        c.flush().await?;
    }
}

/// `ServerConnectionDetails.fromIntentPacket`: the address in a handshake, and the query
/// properties after a `?` in it (`host?_id=lobby`).
fn split_dialled(host: &str) -> (&str, Option<&str>) {
    match host.split_once('?') {
        Some((host, query)) => (host, Some(query)),
        None => (host, None),
    }
}

/// `DedicatedServer.acceptsConnection`: with allowed-connection-ids set, only a connection
/// whose dialled address has one of the ids as its `_id` property.
fn connection_allowed(allowed: &str, query: Option<&str>) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let Some(id) = query.and_then(query_id) else { return false };
    // Guava's `Splitter.on(',').trimResults().omitEmptyStrings()`.
    allowed.split(',').map(|s| s.trim_matches(|c: char| c <= ' ')).filter(|s| !s.is_empty()).any(|s| s == id)
}

/// `QueryProperties.get("_id")`: `&`-separated `key=value` properties, URL-decoded, the
/// last of a repeated key winning. None without one, or when a property doesn't decode
/// (vanilla's `URLDecoder` throws and the connection closes).
fn query_id(query: &str) -> Option<String> {
    let mut id = None;
    for prop in query.split('&') {
        let (k, v) = prop.split_once('=').unwrap_or((prop, ""));
        let (k, v) = (url_decode(k)?, url_decode(v)?);
        if k == "_id" {
            id = Some(v);
        }
    }
    id
}

/// `URLDecoder.decode(s, UTF_8)`: `+` is a space and `%xx` a byte.
fn url_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => {
                out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The address a client dialled to reach this server (from its handshake), and the one
/// its connection arrived at.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
struct Dialled {
    host: String,
    port: u16,
    local: Option<SocketAddr>,
    /// Another server sent the player here.
    transferred: bool,
    /// The player came through Velocity: `host` and `port` are where their game gets packs from this server
    /// (no host: nowhere).
    velocity: bool,
}

impl Dialled {
    /// Behind Velocity the address that a player dialled is the proxy's, which passes no downloads on. `ip` is
    /// the player's own.
    fn through_velocity(self, cfg: &Config, ip: std::net::IpAddr) -> Dialled {
        let told = cfg.proxy.packs().ok().flatten();
        // Who is on the same network reaches this machine by itself, if it listens there.
        let near = || {
            let port = self.local?.port();
            let bound = cfg.java.bind.parse::<SocketAddr>().ok()?.ip();
            let here = if bound.is_unspecified() { crate::bedrock::nethernet::lan::local_ip_towards(ip) } else { bound };
            (crate::net::tune::is_local(ip) && !here.is_unspecified() && (ip.is_loopback() || !here.is_loopback())).then(|| (here.to_string(), port))
        };
        let (host, port) = told.or_else(near).unwrap_or_default();
        Dialled { host, port, local: None, velocity: true, ..self }
    }

    /// Flint's own packs cannot reach the player.
    fn no_packs(&self) -> bool {
        self.velocity && self.host.is_empty()
    }
}

/// Where a Java client downloads the pack built from plugin items: the address in the
/// settings if one is given, else this server's own port at the address the client
/// dialled (or, when its handshake names none, the one its connection arrived at).
fn plugin_pack_url(cfg: &Config, at: &Dialled, sha1: &str) -> String {
    if !cfg.plugins.java_pack_url.is_empty() {
        return cfg.plugins.java_pack_url.clone();
    }
    own_pack_url(at, sha1)
}

/// A pack's address on this server's own port.
fn own_pack_url(at: &Dialled, sha1: &str) -> String {
    super::http::pack_url(&at.host, at.port, sha1)
        .or_else(|| at.local.and_then(|a| super::http::pack_url(&a.ip().to_string(), a.port(), sha1)))
        .unwrap_or_default()
}

/// Who logged in.
struct Account {
    name: String,
    uuid: Uuid,
    properties: Vec<super::auth::Property>,
}

/// The next packet of someone who logs in, which has to be this one.
async fn login_packet(c: &mut Conn, id: i32) -> io::Result<Vec<u8>> {
    let (got, data) = c.read_packet().await?;
    expect_login(got, &data, id)?;
    Ok(data)
}

/// The client says `got` in the login state, where only `id` makes sense.
fn expect_login(got: i32, data: &[u8], id: i32) -> io::Result<()> {
    match got {
        _ if got == id => Ok(()),
        sb::LOGIN_QUERY_ANSWER | sb::LOGIN_COOKIE_RESPONSE => Err(farewell::unasked()),
        sb::HELLO => Err(farewell::illegal("Unexpected hello packet")),
        sb::KEY => {
            read_key(data)?;
            Err(farewell::illegal("Unexpected key packet"))
        }
        sb::LOGIN_ACKNOWLEDGED => Err(farewell::illegal("Unexpected login acknowledgement packet")),
        sb::OPTIONS_APPLIED => Err(farewell::illegal("Unexpected acknowledgement packet")),
        _ => Err(farewell::unknown_packet(got)),
    }
}

/// The client's public key and its signature.
fn read_key(data: &[u8]) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut r = Reader::new(data);
    let n = r.var()? as usize;
    if n == 0 || n > 512 {
        return Err(err("no client key"));
    }
    Ok((r.take(n)?.to_vec(), r.take(super::keys::SIGNATURE_LEN)?.to_vec()))
}

/// 26.4 key exchange: we send an X25519 key and a salt, the client answers with its own
/// key and an HMAC over the whole exchange, and both sides derive the same keys. The
/// session server check comes next; encryption only starts once the client has
/// acknowledged apply_options.
async fn exchange_keys(c: &mut Conn, name: &str) -> io::Result<super::keys::SessionKeys> {
    let exchange = super::keys::ServerExchange::new().ok_or_else(|| err("key generation failed"))?;
    c.send(cb::KEY, |b| {
        b.i64_be(exchange.salt);
        b.str(super::keys::SERVER_NAME);
        b.var(exchange.public.len() as i32);
        b.bytes(&exchange.public);
        b.bool(true); // should authenticate
    });
    c.flush().await?;
    let data = login_packet(c, sb::KEY).await?;
    let (client_public, signature) = read_key(&data)?;
    match exchange.finish(name, &client_public, c.protocol(), true) {
        Some(k) if k.verify(&signature) => Ok(k),
        _ => Err(farewell::illegal("Protocol error")),
    }
}

/// The exchange before 26.4: the client makes the secret both sides encrypt with. Returns
/// what the session server knows the connection by.
async fn rsa_exchange(c: &mut Conn) -> io::Result<String> {
    use super::older::rsa_key::RsaKey;
    let key = tokio::task::spawn_blocking(RsaKey::get).await.map_err(|_| err("key task"))?;
    let mut challenge = [0; 4];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut challenge).map_err(|_| err("no random numbers"))?;
    let asks = c.protocol() >= super::older::V1_20_5;
    c.send(cb::KEY, |b| {
        b.str("");
        b.var(key.public.len() as i32);
        b.bytes(&key.public);
        b.var(challenge.len() as i32);
        b.bytes(&challenge);
        if asks {
            b.bool(true); // should authenticate
        }
    });
    c.flush().await?;
    let data = login_packet(c, sb::KEY).await?;
    let mut r = Reader::new(&data);
    let mut part = || -> io::Result<Option<Vec<u8>>> {
        let n = r.uvar()? as usize;
        Ok(key.open(r.take(n)?))
    };
    let (secret, answer) = (part()?, part()?);
    let secret: [u8; 16] = match (secret, answer) {
        (Some(s), Some(a)) if a == challenge => s.try_into().map_err(|_| farewell::illegal("Protocol error"))?,
        _ => return Err(farewell::illegal("Protocol error")),
    };
    c.rd.enable_encryption(&secret, &secret);
    c.wr.enable_encryption(&secret, &secret);
    Ok(key.server_hash(&secret))
}

/// Behind Velocity: who the proxy says it is (net/proxy.rs). Whoever comes another way goes again.
async fn ask_velocity(c: &mut Conn, peer: SocketAddr, secret: &str) -> io::Result<crate::net::proxy::Forwarded> {
    use crate::net::proxy::{self, Refused};
    const NUMBER: i32 = 1;
    c.send(cb::LOGIN_QUERY, |b| proxy::question(b, NUMBER));
    c.flush().await?;
    let data = login_packet(c, sb::LOGIN_QUERY_ANSWER).await?;
    let (log, words) = match proxy::answer(&data, NUMBER, secret) {
        Ok(who) if farewell::valid_name(&who.name) && !who.name.is_empty() => return Ok(who),
        Ok(_) => return Err(farewell::illegal("Invalid characters in username")),
        Err(Refused::NotAProxy) => {
            log::info!("{peer} was turned away: it did not come through Velocity, or velocity.toml does not say player-info-forwarding-mode = \"modern\"");
            return Err(farewell::with(crate::text::Text::plain("This server is part of a network. Join through the network's own address.")));
        }
        Err(Refused::WrongSecret) => ("it is not signed with velocity_secret in flint.toml, which has to be the text of Velocity's forwarding.secret", "This server and its proxy have different secrets."),
        Err(Refused::Unclear(what)) => (what, "This server did not understand its proxy."),
    };
    log::warn!("What the proxy at {peer} says of a player does not count: {log}");
    Err(farewell::with(crate::text::Text::plain(words)))
}

/// The login state: who is it, and may they come in? (Behind Velocity `peer` becomes the player's own address.)
async fn log_in(c: &mut Conn, peer: &mut SocketAddr, cfg: &Config, game: &GameHandle, shared: &Shared) -> io::Result<Account> {
    let data = login_packet(c, sb::HELLO).await?;
    let mut r = Reader::new(&data);
    let mut name = r.str(16)?.to_string();
    if name.encode_utf16().count() > 16 {
        return Err(err("name too long"));
    }
    if !farewell::valid_name(&name) {
        return Err(farewell::illegal("Invalid characters in username"));
    }
    // Offline mode: vanilla's offline UUID. Online mode: the account's, from Mojang.
    let mut uuid = offline_uuid(&name);
    let mut properties: Vec<super::auth::Property> = Vec::new();
    if cfg.proxy.velocity() {
        // Velocity has checked the account, and would not take a server that wants to check it again.
        let who = ask_velocity(c, *peer, &cfg.proxy.velocity_secret).await?;
        (uuid, name, properties) = (who.uuid, who.name, who.properties);
        peer.set_ip(who.address);
        if shared.online {
            super::services::ready().await;
        }
    } else if shared.online {
        // Until 26.4 a client sent its secret under the server's RSA key, and all that followed
        // was encrypted at once.
        let (hash, keys) = if c.protocol() < super::older::V26_4 {
            (rsa_exchange(c).await?, None)
        } else {
            let keys = exchange_keys(c, &name).await?;
            (keys.server_id.clone(), Some(keys))
        };
        let (base, who) = (cfg.java.session_server.clone(), name.clone());
        let ip = cfg.prevent_proxy_connections.then(|| peer.ip());
        match tokio::task::spawn_blocking(move || super::auth::has_joined(&base, &who, &hash, ip)).await.map_err(|_| err("auth task"))? {
            Ok(Some(profile)) => {
                uuid = profile.uuid;
                name = profile.name;
                properties = profile.properties;
            }
            Ok(None) => {
                log::info!("{name} ({peer}) failed to verify username");
                return Err(farewell::key("multiplayer.disconnect.unverified_username"));
            }
            Err(e) => {
                log::warn!("session server unreachable while {name} logged in: {e}");
                return Err(farewell::key("multiplayer.disconnect.authservers_down"));
            }
        }
        // Switch encryption on: apply_options is the last plain packet each way.
        if let Some(keys) = keys {
            c.send(cb::APPLY_OPTIONS, |b| b.u8(1)); // ConnectionOptionsPacket.FLAG_ENCRYPTION
            c.flush().await?;
            login_packet(c, sb::OPTIONS_APPLIED).await?;
            c.rd.enable_encryption(&keys.client_to_server_key, &keys.client_to_server_iv);
            c.wr.enable_encryption(&keys.server_to_client_key, &keys.server_to_client_iv);
        }
        super::services::ready().await;
    }

    // Offline mode with skins.offline_lookup: the skin of the Mojang account by this name.
    if !shared.online && properties.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        if let Some(skins) = crate::skin::service().filter(|s| s.offline_lookup()) {
            let who = name.clone();
            properties = tokio::task::spawn_blocking(move || skins.offline_properties(&who)).await.map(|p| p.to_vec()).unwrap_or_default();
        }
    }

    // `verifyLoginAndFinishConnectionSetup`: who may not come in hears it now, and whoever
    // plays with this account already is sent away.
    if let Some(reason) = game.admit(uuid, name.clone().into(), peer.ip()).await? {
        return Err(farewell::with(reason));
    }

    // 26.4 flow: setup_compression, then login_finished with the compression flag; both
    // sides switch on compression right after login_acknowledged.
    let compress = cfg.java.compression_threshold >= 0;
    if compress {
        c.send(cb::SETUP_COMPRESSION, |b| b.var(cfg.java.compression_threshold));
    }
    // (Before 26.4 from this packet on.)
    let at_once = c.protocol() < super::older::V26_4;
    if compress && at_once {
        c.rd.enable_compression();
        c.wr.set_threshold(cfg.java.compression_threshold as usize);
    }
    c.send(cb::LOGIN_FINISHED, |b| {
        b.uuid(&uuid);
        b.str(&name);
        put_properties(b, &properties);
        b.uuid(&Uuid::nil()); // session id
        b.u8(if compress { 2 } else { 0 });
    });
    c.told = std::time::Instant::now();
    // (Velocity passes on what comes early in another order.)
    if c.wr.older.is_none() && !cfg.proxy.velocity() && shared.ahead.takes(peer.ip()) {
        // The rest does not wait for the client's answer (conn/ahead.rs).
        c.ahead = true;
        c.hears = Some(Listens::Login);
    } else {
        c.flush().await?;
        c.stage = Stage::Between(Listens::Login);
        login_packet(c, sb::LOGIN_ACKNOWLEDGED).await?;
    }
    if compress && !at_once {
        c.wr.set_threshold(cfg.java.compression_threshold as usize);
    }
    if c.hears.is_none() {
        c.login_acknowledged();
    }
    c.stage = Stage::Configuration;
    Ok(Account { name, uuid, properties })
}

/// What a client says about itself before it plays.
struct Setup {
    /// The view distance it asks for (None if it did not say): the tuner fits it to the server.
    asked: Option<i32>,
    particles: i32,
    chat_mode: u8,
    sim_view: i32,
    /// "Allow Server Listings" (vanilla's default before the client says: no).
    allows_listing: bool,
    worn: (u8, bool),
    text_filter: bool,
    locale: String,
    /// The plugin block table version the companion mod read (0: no mod).
    companion: i32,
    /// Whether that mod plays the plugins' animations for players.
    animates: bool,
    /// Whether the client loaded the pack built from what plugins add.
    has_pack: bool,
    /// What the game calls itself.
    brand: String,
    menu: server_menu::Told,
}

/// What a player plays with, as far as the game tells.
fn played_on(c: &Conn, brand: String) -> Arc<PlayedOn> {
    Arc::new(PlayedOn { version: super::older::called(c.protocol()).into(), brand, ..Default::default() })
}

/// The configuration state: registries, packs, and what the client says about itself.
///
/// Who takes it ahead of time (conn/ahead.rs) is told all that does not depend on an answer in
/// one go, and may still be saying its first words when this is done.
///
/// `again`: it is the second time for a client that a live update brought here (conn/lists_again.rs).
#[allow(clippy::too_many_arguments)]
async fn configure(c: &mut Conn, peer: SocketAddr, cfg: &Config, shared: &Shared, game: &GameHandle, dialled: &Dialled, name: &str, uuid: Uuid, again: Option<lists_again::Again>) -> io::Result<Setup> {
    let ahead = c.ahead;
    c.send(cb::CFG_CUSTOM_PAYLOAD, |b| {
        b.str("minecraft:brand");
        b.str("Flint");
    });
    // For the optional companion mod (a plain client drops it unread).
    let mods = told_mods();
    let taken_back = again.as_ref().map(|a| a.taken_back.as_slice()).unwrap_or_default();
    for told in taken_back.iter().chain(&mods) {
        c.send(cb::CFG_CUSTOM_PAYLOAD, |b| b.bytes(told));
    }
    if let Some(link) = &shared.bug_report_link {
        // One known link: Either.left(BUG_REPORT = 0), then the address.
        c.send(cb::CFG_SERVER_LINKS, |b| {
            b.var(1);
            b.bool(true);
            b.var(0);
            b.str(link);
        });
    }
    // The world's experiments (the client turns its side of them on), and the vanilla packs
    // the server runs: core plus the feature pack of each experiment.
    let features = crate::game::features::world();
    let flags = features.names();
    c.send(cb::CFG_UPDATE_ENABLED_FEATURES, |b| {
        b.var(flags.len() as i32);
        for f in &flags {
            b.str(f);
        }
    });
    c.send(cb::CFG_SELECT_KNOWN_PACKS, |b| {
        b.var(flags.len() as i32);
        for f in &flags {
            b.str("minecraft");
            b.str(if f == "minecraft:vanilla" { "core" } else { f.trim_start_matches("minecraft:") });
            b.str(super::VERSION_NAME);
        }
    });
    let old_pack = again.as_ref().and_then(|a| a.old_pack);
    // (What it was asked before the first time it is not asked now, and the packs it has it keeps.)
    let first = again.is_none();
    let plugin_pack = again.as_ref().map_or(content::get().is_some_and(|c| c.java_pack().is_some()), |a| a.new_pack);
    let mut said = again.map_or_else(Setup::unsaid, |a| a.said);
    // The client said how it is set up, or has said so on an earlier visit.
    let mut settled = false;
    if ahead {
        if let Some(v) = shared.ahead.visit(uuid) {
            settled = said.settings(&v.settings, cfg).is_ok();
            said.brand = v.brand.into();
        }
        c.wr.out.reserve(shared.config_frames.iter().map(Vec::len).sum());
        registries(c, shared);
    } else {
        c.flush().await?;
    }
    // What the server's menu has for the player: asked for as soon as their language is known.
    let mut menu_asked = None;
    // Vanilla's configuration tasks after the registries: the code of conduct, then the
    // resource pack; the one running now, and a keep-alive waiting for its answer.
    let mut tasks: std::collections::VecDeque<CfgTask> = std::collections::VecDeque::new();
    if first && !shared.code_of_conduct.is_empty() {
        tasks.push_back(CfgTask::CodeOfConduct);
    }
    // Bedrock's look comes first: what the server's own pack draws goes over it.
    let looks = first && crate::looks::java_pack().is_some();
    if (looks && dialled.no_packs()) || (plugin_pack && plugin_pack_url(cfg, dialled, "").is_empty()) {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| log::warn!("Players behind Velocity who are not on this server's own network play without the packs of plugins and looks: set java_pack_address in flint.toml (docs/proxies.md)"));
    }
    if looks && !dialled.no_packs() {
        tasks.push_back(CfgTask::LookPack);
    }
    if first && shared.resource_pack.is_some() {
        tasks.push_back(CfgTask::ResourcePack);
    }
    // The pack built from plugin items, after the server's own.
    if plugin_pack && !plugin_pack_url(cfg, dialled, "").is_empty() {
        tasks.push_back(CfgTask::PluginPack);
    }
    let mut current: Option<CfgTask> = None;
    let mut keep_alive: Option<i64> = None;
    let mut told_packs = false;
    // The registries went out, and what follows them (the menu, the first task) has not.
    let mut to_follow = ahead;
    loop {
        // The code of conduct and the menu are in the player's language.
        let by_language = tasks.front() == Some(&CfgTask::CodeOfConduct) || server_menu::is_any(game);
        if to_follow && (settled || !by_language) {
            to_follow = false;
            if game.control.plugins.load(std::sync::atomic::Ordering::Relaxed) {
                let asked = menu_asked.take().or_else(|| server_menu::ask(game, uuid, name, &said.locale));
                let what = match asked {
                    Some(asked) => {
                        // (The game may take a moment: the client works on what it has.)
                        c.flush().await?;
                        asked.await.unwrap_or_default()
                    }
                    None => Default::default(),
                };
                said.menu = server_menu::configure(c, &what, shared.bug_report_link.is_some());
            }
            current = run_task(c, tasks.pop_front(), cfg, shared, dialled, &said.locale, old_pack);
        }
        c.flush().await?;
        // The end of this state went out and nothing is missing: the rest of the answers is
        // heard in the game. (The companion mod says what it can do before the game asks.)
        if ahead && settled && mods.is_empty() && c.stage == Stage::Between(Listens::Configuration) {
            c.hears.get_or_insert(Listens::Configuration);
            break;
        }
        // `ServerCommonPacketListenerImpl.keepConnectionAlive`: a player reading the code of
        // conduct or downloading the pack takes as long as it takes, but answers meanwhile.
        let (id, data) = match tokio::time::timeout(Duration::from_secs(15), c.read_packet()).await {
            Ok(p) => p?,
            Err(_) if keep_alive.is_none() => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                keep_alive = Some(now);
                // (Once told that this state is over, the client takes no more of its packets.)
                if c.stage == Stage::Configuration {
                    c.send(cb::CFG_KEEP_ALIVE, |b| b.i64_be(now));
                }
                continue;
            }
            Err(_) => return Err(farewell::key("disconnect.timeout")),
        };
        if c.hears == Some(Listens::Login) {
            expect_login(id, &data, sb::LOGIN_ACKNOWLEDGED)?;
            c.login_acknowledged();
            c.hears = None;
            continue;
        }
        let mut done = false;
        match id {
            sb::CFG_SELECT_KNOWN_PACKS if std::mem::replace(&mut told_packs, true) => {
                return Err(farewell::illegal("Unexpected request for task finish"));
            }
            sb::CFG_SELECT_KNOWN_PACKS => {
                ahead::has_core(&data)?;
                if !ahead {
                    registries(c, shared);
                    to_follow = true;
                    // (Who has not said its language by now does not.)
                    settled = true;
                }
            }
            sb::CFG_ACCEPT_CODE_OF_CONDUCT if current == Some(CfgTask::CodeOfConduct) => done = true,
            sb::CFG_RESOURCE_PACK => {
                let mut r = Reader::new(&data);
                let pack = Uuid::from_u64_pair(r.i64_be()? as u64, r.i64_be()? as u64);
                let action = r.var()?;
                // Which pack the answer is about: the one built from plugin items, Bedrock's look
                // or the server's own.
                let plugins = content::get().is_some_and(|c| c.java.id == pack);
                let look = crate::looks::java_pack().is_some_and(|p| p.id == pack);
                let (awaited, required) = match (plugins, look) {
                    (true, _) => (CfgTask::PluginPack, cfg.plugins.require_pack),
                    (_, true) => (CfgTask::LookPack, cfg.looks.require_pack),
                    _ => (CfgTask::ResourcePack, shared.resource_pack.as_ref().is_some_and(|p| p.required)),
                };
                // 1 = declined; 3 accepted and 4 downloaded are steps on the way.
                if action == 1 && required {
                    log::info!("Disconnecting {name} due to resource pack {pack} rejection");
                    let reason = crate::text::Text::key("multiplayer.requiredTexturePrompt.disconnect");
                    log::info!("{name} ({uuid}) lost connection: {}", reason.to_plain());
                    return Err(farewell::with(reason));
                }
                if current == Some(awaited) && action != 3 && action != 4 {
                    if (plugins || look) && action != 0 {
                        let which = if plugins { "the plugin resource pack" } else { "the pack with Bedrock's look" };
                        log::debug!("{name} ({peer}) plays without {which} (answer {action})");
                    }
                    done = true;
                }
                // 0 = loaded: the client draws what the pack holds.
                said.has_pack |= plugins && action == 0;
            }
            sb::CFG_CLIENT_INFORMATION => {
                said.settings(&data, cfg)?;
                settled |= ahead;
                if let Some(visit) = ahead::Visit::new(&data, &said.brand) {
                    shared.ahead.remember(uuid, visit);
                }
                if !told_packs && !ahead {
                    menu_asked = server_menu::ask(game, uuid, name, &said.locale);
                }
            }
            sb::CFG_FINISH if c.stage == Stage::Between(Listens::Configuration) => {
                if ahead {
                    shared.ahead.went(peer.ip(), true);
                }
                break;
            }
            sb::CFG_KEEP_ALIVE => {
                if keep_alive.take() != Some(Reader::new(&data).i64_be()?) {
                    return Err(farewell::key("disconnect.timeout"));
                }
            }
            sb::CFG_COOKIE_RESPONSE => return Err(farewell::unasked()),
            sb::CFG_CUSTOM_PAYLOAD => {
                if let Some(v) = plugin_blocks::companion_hello(&data) {
                    log::debug!("{name} ({peer}) has the Flint companion mod (plugin block table version {v})");
                    said.companion = v;
                }
                said.animates |= crate::plugin::player_moves::answers(&data);
                if let Some(brand) = ahead::brand(&data)? {
                    said.brand = brand;
                }
            }
            _ if c.heard().packet(id).is_none() => return Err(farewell::unknown_packet(id)),
            _ => {}
        }
        if done {
            current = run_task(c, tasks.pop_front(), cfg, shared, dialled, &said.locale, old_pack);
        }
    }
    c.stage = Stage::Play;
    Ok(said)
}

/// Registries and tags: identical for every client, framed once at startup (tags the data packs
/// changed are framed for each client).
fn registries(c: &mut Conn, shared: &Shared) {
    if c.wr.older.is_some() {
        let mut r = Reader::new(data::java_config());
        while r.remaining() > 0 {
            let n = r.uvar().unwrap() as usize;
            let body = r.take(n).unwrap();
            match data::java_tags() {
                Some(tags) if body.first() == Some(&(cb::CFG_UPDATE_TAGS as u8)) => c.send(cb::CFG_UPDATE_TAGS, |b| b.bytes(&tags)),
                _ => c.wr.frame(body),
            }
        }
        return;
    }
    c.wr.out.extend_from_slice(&shared.config_frames[0]);
    match data::java_tags() {
        Some(body) => c.send(cb::CFG_UPDATE_TAGS, |b| b.bytes(&body)),
        None => c.wr.out.extend_from_slice(&shared.config_frames[1]),
    }
    c.wr.out.extend_from_slice(&shared.config_frames[2]);
}

/// Begin the next thing the player has to answer before the game, or end the configuration.
/// `old_pack`: what the client has of plugins' looks already, which goes when the new one is here.
fn run_task(c: &mut Conn, task: Option<CfgTask>, cfg: &Config, shared: &Shared, dialled: &Dialled, locale: &str, old_pack: Option<Uuid>) -> Option<CfgTask> {
    match task {
        Some(CfgTask::CodeOfConduct) => {
            // The player's language, else English, else any.
            let text = shared.code_of_conduct.get(locale).or_else(|| shared.code_of_conduct.get("en_us")).or_else(|| shared.code_of_conduct.values().next()).cloned().unwrap_or_default();
            c.send(cb::CFG_CODE_OF_CONDUCT, |b| b.str(&text));
        }
        Some(CfgTask::ResourcePack) => {
            let p = shared.resource_pack.as_ref().unwrap();
            c.send(cb::CFG_RESOURCE_PACK_PUSH, |b| {
                b.uuid(&p.id);
                b.str(&p.url);
                b.str(&p.hash);
                b.bool(p.required);
                b.bool(p.prompt.is_some());
                if let Some(t) = &p.prompt {
                    t.write_java(b);
                }
            });
        }
        Some(CfgTask::PluginPack) => match content::get().map(|c| &c.java) {
            Some(p) => {
                pack_again::push_plugin_pack(c, cb::CFG_RESOURCE_PACK_PUSH, p, &plugin_pack_url(cfg, dialled, &p.sha1), cfg.plugins.require_pack);
                if let Some(old) = old_pack {
                    pack_again::pop_pack(c, cb::CFG_RESOURCE_PACK_POP, &old);
                }
            }
            None => c.finish_configuration(),
        },
        Some(CfgTask::LookPack) => {
            let p = crate::looks::java_pack().unwrap();
            let url = own_pack_url(dialled, &p.sha1);
            let required = cfg.looks.require_pack;
            c.send(cb::CFG_RESOURCE_PACK_PUSH, |b| {
                b.uuid(&p.id);
                b.str(&url);
                b.str(&p.sha1);
                b.bool(required);
                b.bool(true); // with a line for the question
                b.text_nbt("This server plays by Bedrock Edition's rules. The pack gives your game Bedrock's look.");
            });
        }
        None => c.finish_configuration(),
    }
    task
}

async fn login(
    mut c: Conn,
    mut peer: SocketAddr,
    cfg: Arc<Config>,
    game: GameHandle,
    shared: Arc<Shared>,
    logging_in: crate::upgrade::LoginGuard,
    mut dialled: Dialled,
) -> io::Result<()> {
    let entered = async {
        // `ServerLoginPacketListenerImpl.tick`: 600 ticks are enough to log in.
        let who = tokio::time::timeout(Duration::from_secs(30), log_in(&mut c, &mut peer, &cfg, &game, &shared)).await;
        let who = who.unwrap_or_else(|_| Err(farewell::key("multiplayer.disconnect.slow_login")))?;
        if cfg.proxy.velocity() {
            dialled = std::mem::take(&mut dialled).through_velocity(&cfg, peer.ip());
        }
        let setup = configure(&mut c, peer, &cfg, &shared, &game, &dialled, &who.name, who.uuid, None).await?;
        Ok((who, setup))
    };
    match entered.await {
        Ok((who, setup)) => {
            let arrival = Arrival { listed: !dialled.transferred, pack: pack_again::PackTold::new(dialled), mod_channels: Vec::new(), resume: None };
            enter(c, peer, cfg, game, shared, logging_in, who, setup, arrival).await
        }
        Err(e) => {
            if c.ahead {
                shared.ahead.went(peer.ip(), false);
            }
            c.ended(&e).await;
            Err(e)
        }
    }
}

/// How somebody who has been told everything comes into the game.
struct Arrival {
    /// The client's server list hears of the server.
    listed: bool,
    pack: pack_again::PackTold,
    /// The channels that its mods listen to, as far as they said so before.
    mod_channels: Vec<String>,
    /// It was in the game before the live update that made it hear everything again.
    resume: Option<crate::game::Resume>,
}

/// The configuration is over: into the world.
#[allow(clippy::too_many_arguments)]
async fn enter(
    mut c: Conn,
    peer: SocketAddr,
    cfg: Arc<Config>,
    game: GameHandle,
    shared: Arc<Shared>,
    logging_in: crate::upgrade::LoginGuard,
    who: Account,
    setup: Setup,
    arrival: Arrival,
) -> io::Result<()> {
    let Account { name, uuid, properties } = who;
    let Setup { asked, particles, chat_mode, sim_view, allows_listing, worn, text_filter, locale, companion, animates, has_pack, brand, menu } = setup;

    // ---- play ----
    let (tx, rx) = crate::game::post::post();
    let properties: Arc<[super::auth::Property]> = properties.into();
    let look = crate::skin::Look::new(&properties, uuid, worn.0);
    let skin = skin_for_bedrock(&look);
    let language = crate::vanilla::languages::named(&locale);
    game.send(ToGame::Speaks { uuid, language: language.clone() });
    game.send(ToGame::PlaysOn { uuid, game: played_on(&c, brand.clone()) });
    let join = match game.join_as(uuid, name.clone().into(), Edition::Java, properties.clone(), None, skin.clone().flatten(), Some(peer.ip()), arrival.resume, tx).await {
        Ok(j) => j,
        Err(reason) => return c.goodbye(&reason).await,
    };
    let game = elsewhere(&join, game, uuid, &language, || played_on(&c, brand.clone()));
    let id = join.id;
    if skin.is_none() {
        fetch_skin_for_bedrock(&game, id, look);
    }
    let _seen_by_java = crate::skin::service().map(|s| s.java_player());
    log::debug!("{name} ({peer}) is entity {id}");
    game.send(ToGame::ViewDistance { id, view: sim_view });
    game.set_listing(id, allows_listing);
    game.send(ToGame::SkinLayers { id, parts: worn.0, left_handed: worn.1 });
    let tune = tune::Tune::new(&cfg, peer.ip(), asked.unwrap_or((cfg.max_view() as i32).min(tune::UNSAID_VIEW)), particles);
    let view = tune.tuner.view() as u32;
    log::debug!("{name} plays on a {}: view distance {view}, asked for {}", tune.tuner.device.describe(), asked.map_or("the default".to_string(), |v| v.to_string()));
    let mut p = Play::new(c, &cfg, &game, &join, name.into(), uuid, properties, view, tune, sim_view, allows_listing);
    p.chat_mode = chat_mode;
    p.listed = arrival.listed.then(|| {
        use base64::Engine;
        let entry = game.list_entry();
        let icon = entry.own.as_deref().and_then(|l| l.icon.as_deref()).or(shared.favicon.as_deref());
        (entry.motd.to_string(), icon.and_then(|i| base64::engine::general_purpose::STANDARD.decode(i).ok()))
    });
    p.skin = worn;
    p.language = language;
    p.brand = brand;
    p.stays = p.may_stay();
    p.fit_land();
    p.menu = menu;
    p.set_text_filter(text_filter);
    p.companion = companion;
    p.animates = animates;
    p.reg.has_mod(companion > 0 || animates);
    p.pack_told = Some(arrival.pack);
    p.mod_channels = arrival.mod_channels;
    p.mods_listen();
    p.set_has_pack(has_pack);
    p.took_trip();
    if p.c.hears.is_some() {
        // (Its next words may be here already.)
        p.c.behind = true;
        // The client is still on its way through what it was told ahead of time: nothing harms
        // the player before it is through.
        game.send(ToGame::Arriving { id, on: true });
        p.arriving = Some(ahead::Arriving::new(shared.ahead.clone(), peer.ip(), logging_in));
    } else {
        drop(logging_in);
    }
    play(p, peer, rx, join, None).await
}

/// Run a connection in play until it ends, or until a live update takes it out of this task.
async fn play(mut p: Play, peer: SocketAddr, rx: EventRx, join: crate::game::JoinInfo, resumed: Option<Record>) -> io::Result<()> {
    let (id, game) = (p.id, p.game.clone());
    let result = p.run(rx, join.others, join.time, join.weather, resumed).await;
    if let Some(reply) = p.parked.take() {
        // The game takes the player out itself (quietly) when it freezes for the update.
        let rec = p.record(peer);
        let at = crate::game::Whereabouts { dim: p.dim, pos: [p.pos.x, p.pos.y, p.pos.z], yaw: p.pos.yaw, pitch: p.pos.pitch, dead: p.dead };
        let _ = reply.send(crate::upgrade::Parked::Java(Box::new(Parked { conn: p.c, rec, peer, at })));
        return result;
    }
    if let Err(e) = &result {
        p.c.ended(e).await;
    }
    game.send(ToGame::Leave { id });
    result
}

fn all_layers() -> (u8, bool) {
    (0x7f, false)
}

/// What the next server process needs to carry a Java connection on: who it is, what its
/// client knows (and must be told to forget), and where the byte stream stands.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
pub struct Record {
    peer: String,
    uuid: String,
    name: String,
    properties: Vec<(String, String, Option<String>)>,
    entity_id: i32,
    /// It takes the Nether for the Overworld (`stay`).
    stays: bool,
    view: u32,
    sim_view: i32,
    /// The view distance the client's settings ask for (0: not recorded) and its
    /// "Particles" option, for device-aware tuning.
    asked: i32,
    particles: i32,
    allows_listing: bool,
    /// The layers of the skin that show (all, where an older version did not record them),
    /// and whether the player is left-handed.
    #[serde(default = "all_layers")]
    skin: (u8, bool),
    /// The language of its game (`de_de`).
    language: String,
    /// What the game calls itself.
    #[serde(default)]
    brand: String,
    /// What it has of the server's menu.
    #[serde(default)]
    menu: server_menu::Told,
    /// The debug subscriptions it asked for (sim/debug_views.rs).
    debug: u16,
    chat_mode: u8,
    chat_index: i32,
    /// Whether the player has text filtering on.
    text_filter: bool,
    /// The client shows the screen of the dead.
    dead: bool,
    /// Signed chat: the player's key and where client and server are in step.
    chat: signed::Record,
    dim: String,
    sneaking: bool,
    teleport_id: i32,
    /// The plugin block table version the client's companion mod read (0: none).
    companion: i32,
    /// That mod plays the plugins' animations for players.
    animates: bool,
    /// The channels that mods in the client listen to (`plugin::mods`).
    mod_channels: Vec<String>,
    /// What the companion mod was told of plugins, if there is one (None: not recorded).
    mod_told: Option<mod_told::Told>,
    /// The client loaded the pack built from what plugins add.
    has_pack: bool,
    /// Which one it was offered (None: not recorded).
    pack: Option<pack_again::PackTold>,
    /// Which tags the client has (`tags_told`; 0: not recorded).
    tags: u64,
    /// Every entity the client was shown.
    entities: Vec<i32>,
    chunks: Vec<[i32; 2]>,
    /// Tab list entries.
    tab: Vec<String>,
    bossbars: Vec<String>,
    objectives: Vec<String>,
    teams: Vec<String>,
    /// The open container screen's window id.
    screen: Option<u8>,
    /// Frames carry the data-length field.
    compression: bool,
    /// Bytes read and decrypted but not handled yet (hex).
    buffered: String,
    /// Stream cipher key and state for each direction (hex), in online mode.
    read_cipher: Option<(String, String)>,
    write_cipher: Option<(String, String)>,
    /// The client is of an older version.
    older: Option<super::older::Kept>,
}

/// A number that tells one set of tags from another (FNV-1a over the packet).
fn tags_told(body: &[u8]) -> u64 {
    body.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A set's members in a fixed order (what the client is told to forget must not depend on
/// hash order).
fn sorted<T: Ord>(it: impl Iterator<Item = T>) -> Vec<T> {
    let mut v: Vec<T> = it.collect();
    v.sort_unstable();
    v
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
}

fn cipher_hex(c: Option<([u8; 16], [u8; 16])>) -> Option<(String, String)> {
    c.map(|(k, iv)| (hex(&k), hex(&iv)))
}

fn cipher_unhex(c: &Option<(String, String)>) -> Option<([u8; 16], [u8; 16])> {
    let (k, iv) = c.as_ref()?;
    Some((unhex(k).try_into().ok()?, unhex(iv).try_into().ok()?))
}

/// A Java connection taken out of its task for a live update.
pub struct Parked {
    conn: Conn,
    rec: Record,
    peer: SocketAddr,
    at: crate::game::Whereabouts,
}

impl Parked {
    /// Where its player is.
    pub fn at(&self) -> crate::game::Whereabouts {
        self.at
    }

    pub fn entity_id(&self) -> i32 {
        self.rec.entity_id
    }

    pub fn record(&self) -> serde_json::Value {
        serde_json::to_value(&self.rec).unwrap_or_default()
    }

    /// The next process took over: copy bytes between the socket and it from now on.
    pub fn pump(self, mux: Arc<crate::upgrade::relay::Mux>, sid: u32, rx: mpsc::UnboundedReceiver<Vec<u8>>) {
        tokio::spawn(crate::upgrade::relay::pump_stream(self.conn.sock, mux, sid, rx));
    }

    /// The update was called off: carry on in this process.
    pub fn resume_here(self, resume_game: crate::game::Resume, cfg: Arc<Config>, game: GameHandle) {
        tokio::spawn(async move {
            let peer = self.peer;
            if let Err(e) = resume(self.conn, self.rec, resume_game, peer, cfg, game).await {
                log::debug!("java {peer}: {e}");
            }
        });
    }
}

/// Carry on a connection whose socket the previous server process holds.
pub fn resume_relayed(stream: crate::upgrade::relay::Stream, record: serde_json::Value, resume_game: crate::game::Resume, cfg: Arc<Config>, game: GameHandle) {
    let Ok(rec) = serde_json::from_value::<Record>(record) else {
        log::warn!("A Java connection's handoff record could not be read: it is dropped");
        return;
    };
    let peer: SocketAddr = rec.peer.parse().unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
    // The client's frames keep their login-time shape; which packets get compressed is
    // this process's choice.
    let threshold = rec.compression.then(|| usize::try_from(cfg.java.compression_threshold).unwrap_or(usize::MAX));
    let mut conn = Conn {
        sock: Sock::Relay(stream),
        pace: Pace::default(),
        behind: false,
        ahead: false,
        hears: None,
        told: std::time::Instant::now(),
        trip: None,
        rd: FrameReader::resume(&unhex(&rec.buffered), rec.compression, cipher_unhex(&rec.read_cipher)),
        wr: FrameWriter::resume(cfg.compression_level, threshold, cipher_unhex(&rec.write_cipher)),
        stage: Stage::Play,
        last: None,
    };
    if let Some(k) = &rec.older {
        conn.wr.older = super::older::Older::resume(k);
        if conn.wr.older.is_none() {
            log::warn!("{} plays on a Java version that cannot join any more: dropped", rec.name);
            return;
        }
    }
    tokio::spawn(async move {
        if let Err(e) = resume(conn, rec, resume_game, peer, cfg, game).await {
            log::debug!("java {peer}: {e}");
        }
    });
}

/// Put a connection that was in play back into the game without a new login.
async fn resume(mut c: Conn, rec: Record, mut resume_game: crate::game::Resume, peer: SocketAddr, cfg: Arc<Config>, game: GameHandle) -> io::Result<()> {
    let name: Arc<str> = rec.name.as_str().into();
    let uuid = Uuid::parse_str(&rec.uuid).map_err(|_| err("bad handoff record"))?;
    // Chunk packets are shared and precompressed: a client that logged in without
    // compression cannot take them once the server compresses.
    if !c.wr.compression() && cfg.java.compression_threshold >= 0 {
        c.send(cb::DISCONNECT, |b| b.text_nbt("The server was updated with new network settings. Please join again."));
        return c.flush().await;
    }
    if resume_game.anew {
        return lists_again::tell(c, rec, uuid, peer, cfg, game).await;
    }
    let properties: Arc<[super::auth::Property]> = rec.properties.iter().map(|(n, v, s)| super::auth::Property { name: n.clone(), value: v.clone(), signature: s.clone() }).collect();
    resume_game.id = rec.entity_id;
    let (tx, rx) = crate::game::post::post();
    let look = crate::skin::Look::new(&properties, uuid, rec.skin.0);
    let skin = skin_for_bedrock(&look);
    let language = crate::vanilla::languages::named(&rec.language);
    game.send(ToGame::Speaks { uuid, language: language.clone() });
    game.send(ToGame::PlaysOn { uuid, game: played_on(&c, rec.brand.clone()) });
    let join = match game.join_as(uuid, name.clone(), Edition::Java, properties.clone(), None, skin.clone().flatten(), Some(peer.ip()), Some(resume_game), tx).await {
        Ok(j) => j,
        Err(reason) => return c.goodbye(&reason).await,
    };
    let game = elsewhere(&join, game, uuid, &language, || played_on(&c, rec.brand.clone()));
    if skin.is_none() {
        fetch_skin_for_bedrock(&game, join.id, look);
    }
    let _seen_by_java = crate::skin::service().map(|s| s.java_player());
    let view = rec.view.clamp(2, cfg.max_view().max(2));
    game.send(ToGame::ViewDistance { id: join.id, view: rec.sim_view.clamp(2, cfg.real_view().max(2) as i32) });
    game.set_listing(join.id, rec.allows_listing);
    game.send(ToGame::SkinLayers { id: join.id, parts: rec.skin.0, left_handed: rec.skin.1 });
    if rec.debug != 0 {
        game.send(ToGame::DebugSubscriptions { id: join.id, asked: rec.debug });
    }
    // What the client asked for comes along; how it copes is measured afresh.
    let tune = tune::Tune::new(&cfg, peer.ip(), if rec.asked > 0 { rec.asked } else { view as i32 }, rec.particles);
    let mut p = Play::new(c, &cfg, &game, &join, name, uuid, properties, view, tune, rec.sim_view, rec.allows_listing);
    // The client counts chat messages: the count goes on where the old process stopped.
    (p.chat_mode, p.chat_index) = (rec.chat_mode, rec.chat_index);
    p.skin = rec.skin;
    p.brand = rec.brand.clone();
    // (Its client was told of the biomes that it takes.)
    p.stays = rec.stays;
    p.fit_land();
    p.menu = rec.menu;
    p.set_text_filter(rec.text_filter);
    p.debug = rec.debug;
    // Its login packet said whether chat is secure, so that stays as it is.
    *p.chat = signed::State::restore(&rec.chat);
    if let Some(key) = p.chat.key() {
        game.send(ToGame::ChatKey { id: join.id, key: key.clone() });
    }
    p.sneaking = rec.sneaking;
    p.death_told = rec.dead && rec.dim == p.dim.key();
    p.teleport_id = rec.teleport_id.max(1);
    p.answers_the_last = true;
    p.companion = rec.companion;
    p.animates = rec.animates;
    p.reg.has_mod(rec.companion > 0 || rec.animates);
    p.mod_channels = rec.mod_channels.clone();
    p.mods_listen();
    p.pack_told = rec.pack.clone();
    p.set_has_pack(rec.has_pack);
    p.offer_pack_again(&cfg);
    play(p, peer, rx, join, Some(rec)).await
}

/// The game a player has joined, which may be on another machine than the one that was asked. Then it hears
/// what that one was told already.
fn elsewhere(join: &crate::game::JoinInfo, asked: GameHandle, uuid: Uuid, language: &str, plays_on: impl FnOnce() -> Arc<crate::game::player::PlayedOn>) -> GameHandle {
    let Some(game) = join.game.clone() else { return asked };
    game.send(ToGame::Speaks { uuid, language: language.into() });
    game.send(ToGame::PlaysOn { uuid, game: plays_on() });
    game
}

/// A Java player's skin as Bedrock viewers get it, if it is at hand: `Some(None)` when the
/// player has none to show, `None` when it has to be fetched first.
fn skin_for_bedrock(look: &crate::skin::Look) -> Option<Option<crate::bedrock::skin::SkinData>> {
    crate::skin::service().map_or(Some(None), |s| s.bedrock_skin_cached(look))
}

/// Download and convert a Java player's skin off this task, and hand it to the game when
/// it is ready (`ToGame::SetSkin`): Bedrock viewers see the built-in skin until then.
fn fetch_skin_for_bedrock(game: &GameHandle, id: i32, look: crate::skin::Look) {
    let Some(skins) = crate::skin::service() else { return };
    let game = game.clone();
    tokio::spawn(async move {
        if let Ok(Some(skin)) = tokio::task::spawn_blocking(move || skins.bedrock_skin(&look)).await {
            game.send(ToGame::SetSkin { id, bedrock: Some(skin), java: None });
        }
    });
}

/// A dimension's `minecraft:dimension_type` registry id (the order the client received in
/// configuration).
pub(super) fn dimension_type_id(d: Dim) -> i32 {
    static IDS: crate::world::dim::PerDim<i32> = crate::world::dim::PerDim::new();
    *IDS.get(d, |d| {
        let reg = data::java_registry("minecraft:dimension_type");
        reg.iter().position(|&x| x == crate::world::dimtype::id(d)).unwrap_or(0) as i32
    })
}

/// Damage type registry ids (the order the client received in configuration).
pub(super) fn damage_type_id(kind: DamageKind) -> i32 {
    use std::sync::OnceLock;
    static IDS: OnceLock<Vec<i32>> = OnceLock::new();
    let ids = IDS.get_or_init(|| {
        let reg = data::java_registry("minecraft:damage_type");
        DamageKind::all().map(|k| reg.iter().position(|x| x.strip_prefix("minecraft:").unwrap_or(x) == k.name()).unwrap_or(0) as i32).collect()
    });
    ids[kind.index()]
}

/// Entity data serializer ids (vanilla `EntityDataSerializers`).
mod ser {
    pub const BYTE: i32 = 0;
    pub const INT: i32 = 1;
    pub const FLOAT: i32 = 3;
    pub const ITEM_STACK: i32 = 7;
    pub const BOOLEAN: i32 = 8;
    pub const BLOCK_POS: i32 = 10;
    pub const OPTIONAL_BLOCK_POS: i32 = 11;
    pub const BLOCK_STATE: i32 = 14;
    pub const PARTICLES: i32 = 17;
    pub const OPTIONAL_UNSIGNED_INT: i32 = 19;
    pub const POSE: i32 = 20;
    pub const HUMANOID_ARM: i32 = 42;
}

/// What a client has of an entity whose data is to be told (`Play::entity_data`).
#[derive(Clone, Copy)]
enum Since<'a> {
    /// It just appeared: the type's defaults.
    Nothing,
    /// What it was.
    Was(&'a EntitySnapshot),
    /// All of it but what it holds.
    Stack,
}

/// The entity's data values: at spawn those away from their defaults (vanilla's
/// `getNonDefaultValues`), after a change those that are others now.
fn entity_values(e: &EntitySnapshot, since: Since) -> Vec<u8> {
    let plain = Default::default();
    let look = e.look.as_deref().unwrap_or(&plain);
    let (flags, old, gravity) = match since {
        Since::Nothing => (0, &plain, false),
        Since::Was(w) => (w.java_flags(), w.look.as_deref().unwrap_or(&plain), w.no_gravity),
        Since::Stack => (e.java_flags(), look, e.no_gravity),
    };
    let mut b = Vec::new();
    if e.java_flags() != flags {
        // Entity data 0: the shared flags (burning, glowing).
        b.u8(0);
        b.var(ser::BYTE);
        b.u8(e.java_flags());
    }
    // Entity data 2, 3, 4 and 5: the custom name, whether it always shows, Silent, NoGravity.
    if look.name != old.name {
        b.u8(2);
        b.var(crate::game::mob::types_gen::ser::OPTIONAL_COMPONENT);
        b.bool(look.name.is_some());
        if let Some(n) = &look.name {
            crate::nbt::write_network(n, &mut b);
        }
    }
    for (i, on, was) in [(3, look.name_visible, old.name_visible), (4, look.silent, old.silent), (5, e.no_gravity, gravity)] {
        if on != was {
            b.u8(i);
            b.var(ser::BOOLEAN);
            b.bool(on);
        }
    }
    let was = match since {
        Since::Was(w) => Some(&w.kind),
        _ => None,
    };
    match &e.kind {
        kind if was == Some(kind) => {}
        EntityKind::Item(s) => {
            b.u8(8);
            b.var(ser::ITEM_STACK);
            s.write_java_plain(&mut b);
        }
        EntityKind::Xp(v) => {
            if was.is_some() || *v != 0 {
                b.u8(8);
                b.var(ser::INT);
                b.var(*v as i32);
            }
        }
        EntityKind::FallingBlock(_, start) => {
            let told = if let Some(EntityKind::FallingBlock(_, told)) = was { *told } else { [0; 3] };
            if *start != told {
                b.u8(8);
                b.var(ser::BLOCK_POS);
                b.block_pos(start[0], start[1], start[2]);
            }
        }
        EntityKind::Tnt { fuse, state } => {
            // Data 8 is the fuse, 9 the block it shows (`PrimedTnt`).
            let (old_fuse, old_state) = match was {
                Some(EntityKind::Tnt { fuse, state }) => (*fuse, *state),
                _ => (80, data::blocks::registry().block("tnt").map_or(0, |b| b.default)),
            };
            if *fuse != old_fuse {
                b.u8(8);
                b.var(ser::INT);
                b.var(*fuse);
            }
            if *state != old_state {
                b.u8(9);
                b.var(ser::BLOCK_STATE);
                b.var(shown_moving(*state) as i32);
            }
        }
    }
    b
}

struct Play {
    c: Conn,
    /// The entity the player looks through while a plugin has their camera (`scene`).
    scene: Option<i32>,
    /// Where a plugin has the compass point, instead of to the world spawn.
    own_compass: Option<crate::world::SpawnPoint>,
    /// What the server list says of this server (text, icon), for the client to keep.
    listed: Option<(String, Option<Vec<u8>>)>,
    game: GameHandle,
    id: i32,
    name: Arc<str>,
    uuid: Uuid,
    properties: Arc<[super::auth::Property]>,
    gamemode: u8,
    flight: crate::game::Flight,
    difficulty: u8,
    difficulty_locked: bool,
    /// The game rules when the player joined.
    rules: crate::game::rules::Values,
    /// The world is hardcore (hearts and the death screen show it).
    hardcore: bool,
    pos: Pos,
    view: u32,
    max_view: u32,
    /// How far around players the world runs (the simulation distance the client is told).
    sim_distance: i32,
    /// Device-aware tuning: view distance, chunk window, mob update rate (conn/tune.rs).
    tune: tune::Tune,
    center: ChunkPos,
    /// The chunks the client has, some of them out of view.
    loaded: held::Held,
    /// The chunks of `loaded` that were sent as seen from afar (surface chunks, mostly): the
    /// real chunk follows when the player comes near.
    far_sent: HashSet<ChunkPos>,
    /// The blocks the client is shown in place of the real ones.
    mirages: crate::game::mirage::Mirages,
    /// What it was told of that its chunks leave out.
    bared: crate::world::buried::Bared,
    /// And of the biomes high in the air.
    high_air: crate::world::high_air::HighAir,
    relight: relight::Relight,
    /// The entities that are the looks of some of the plugins' blocks.
    apart: apart::Apart,
    sparks: sparks::Sparks,
    drawings: drawings::Drawings,
    /// Tells the world which chunks are wanted here (the generator drops the rest).
    viewer: crate::world::view::Viewer,
    /// Generated chunks as they become ready (None in superflat worlds).
    chunks_rx: Option<tokio::sync::broadcast::Receiver<ChunkPos>>,
    /// The dimension the player is in, and its world.
    dim: Dim,
    own: crate::game::SpawnInfo,
    world: Arc<crate::world::World>,
    /// Entities this client knows about: entity id -> uuid.
    entities: shown::Ids,
    /// Plugins' models on the bodies this client has, its own player's among them, and what that one
    /// wears while there is no body.
    on_bodies: FxHashMap<i32, Arc<crate::game::on_body::OnBody>>,
    my_on_body: Option<Arc<crate::game::on_body::OnBody>>,
    own_models: crate::game::on_body::Own,
    /// Who else rides those players.
    riders: FxHashMap<i32, Vec<i32>>,
    /// The look of each player this client was last sent (`look` sends what changed).
    looks: FxHashMap<i32, Arc<crate::game::effect::Look>>,
    /// Mobs this client was shown.
    mobs: shown::Ids,
    /// Those of them that it has under another name.
    bodies: shown::Bodies,
    sneaking: bool,
    /// The plugin block the server is digging for this player (`plugin_blocks`), the one
    /// it just broke that way, and the player's real block breaking speed (base and
    /// modifiers), which the client is not told meanwhile.
    slow_dig: Option<[i32; 3]>,
    slow_broke: Option<[i32; 3]>,
    /// The client just took a plugin block for gone at the first tap, and is about to learn
    /// better: until then it digs nothing.
    slow_tap: Option<std::time::Instant>,
    /// When it last swung its arm: it does so all the time while it digs.
    swung: Option<std::time::Instant>,
    /// Players this client was told are spinning in place of an animation it cannot play.
    spinning: rustc_hash::FxHashSet<i32>,
    break_speed: Option<(f64, Vec<(String, f64, u8)>)>,
    /// The plugin block table version the client's companion mod read (0: a client
    /// without the mod), `plugin_blocks`.
    companion: i32,
    /// That mod plays the plugins' animations for players.
    animates: bool,
    /// The channels that mods in the client listen to (`plugin::mods`).
    mod_channels: Vec<String>,
    /// The client loaded the pack built from what plugins add.
    has_pack: bool,
    /// Which one it was offered (None: an older Flint did not say), and whether it has to take it.
    pack_told: Option<pack_again::PackTold>,
    pack_required: bool,
    /// Its spyglasses are another item to it, and the one in this slot is looked through
    /// (`Event::Spyglass`).
    spyglass: (bool, Option<u8>),
    /// For the screen that opens next.
    menu_pictures: Option<menu_pictures::Shown>,
    /// The walking keys last passed on (`ToGame::Input`).
    ride_keys: u8,
    dead: bool,
    /// The screen of the dead stands from before a live update, with what the player died of.
    death_told: bool,
    /// Absorption hearts the client was last told about.
    absorption: f32,
    /// The health, food and "nothing behind the food" the client was told last
    /// (`lastSentHealth`): it hears of changes in these only.
    told_health: Option<(f32, u8, bool)>,
    /// The open container screen: window id and its number of non-player slots.
    screen: Option<(u8, usize, usize)>,
    teleport_id: i32,
    /// A teleport the client has not confirmed yet: its moves are stale until it does.
    awaiting_tp: i32,
    /// It goes to the Nether and back without a loading screen (`stay`), and is on its way now.
    stays: bool,
    crossing: Option<stay::Crossing>,
    /// How often the game put the player somewhere (`Event::places`), as told by its events.
    placed: u32,
    keepalive_pending: Option<i64>,
    /// The client has said something in this state (see `first_word`).
    speaks: bool,
    /// It has yet to answer what it was told ahead of time (conn/ahead.rs).
    arriving: Option<ahead::Arriving>,
    /// After a live update: the client may still answer what the last process asked.
    answers_the_last: bool,
    /// The client said where it is since its last tick ended (`receivedPositionThisTick`).
    moved_this_tick: bool,
    /// For how many more of the client's ticks the game is told when one is over
    /// (`ToGame::Stepped`): for a while after each `Event::Stamp`.
    stamped: u8,
    /// Its ticks as the anti-cheat counts them, and whether the game thinks that it lacks the
    /// land around it.
    clock: crate::game::guard::ClientClock,
    blind: bool,
    /// Kicked: the disconnect packet is queued; close once it is written.
    kicked: bool,
    /// The game it is in does not have it any more (`Event::StandStill`).
    stands: bool,
    /// The view distance the game was told, and the client's "Allow Server Listings".
    sim_view: i32,
    listing: bool,
    /// What its settings say of its skin: the layers that show, and left-handedness.
    skin: (u8, bool),
    /// The language of its game (`de_de`).
    language: String,
    /// What the game calls itself.
    brand: String,
    /// What the client has of the server's menu.
    menu: server_menu::Told,
    /// The debug subscriptions the client asked for.
    debug: u16,
    /// The client's chat setting (0 shown, 1 commands only, 2 hidden), and the number of
    /// chat messages sent so far (each player chat packet carries it; a gap disconnects).
    /// What the player sits on, until the client knows of it.
    new_mount: Option<Box<new_mount::NewMount>>,
    chat_mode: u8,
    chat_index: i32,
    text_filter: bool,
    /// Signed chat (signed.rs).
    chat: Box<signed::State>,
    /// The commands the client was last told of (`Event::Commands`).
    commands: (u8, Option<Arc<crate::command::tree::Tree>>),
    /// What the client holds that only it and this connection know of: tab list entries,
    /// boss bars, scoreboard objectives and teams. A live update's next process has the
    /// client forget them before it sends its own.
    tab: HashSet<Uuid>,
    bossbars: bossbars::BossBars,
    /// Pictures over the hearts and the hunger bar.
    low: low_pictures::Low,
    /// The picture a plugin fills the screen with.
    full: full_picture::Full,
    objectives: HashSet<String>,
    teams: HashSet<String>,
    /// Live updates ask for the connection here.
    reg: crate::upgrade::Registration,
    /// Set when a live update takes the connection: who gets it.
    parked: Option<tokio::sync::oneshot::Sender<crate::upgrade::Parked>>,
    /// Packets a second the client may send on average (vanilla rate-limit); 0: no limit.
    rate_limit: i32,
}

/// `PlayerModelPart.HAT`.
const HAT: u8 = 0x40;

impl Play {
    /// The client loaded the pack built from what plugins add (or not): the game hears.
    fn set_has_pack(&mut self, has: bool) {
        self.has_pack = has;
        if has {
            self.game.send(ToGame::HasPack { id: self.id });
            for (id, on) in self.on_bodies.clone() {
                self.dress(id, Some(&on));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new(c: Conn, cfg: &Config, game: &GameHandle, join: &crate::game::JoinInfo, name: Arc<str>, uuid: Uuid, properties: Arc<[super::auth::Property]>, view: u32, tune: tune::Tune, sim_view: i32, listing: bool) -> Play {
        let mut c = c;
        c.wr.set_level(tune.tuner.profile().compression);
        if let Some(o) = &mut c.wr.older {
            o.grows_from(join.world.seed());
        }
        let protocol = c.protocol();
        // Past the server's view distance there are only surface chunks, in worlds that have them.
        let far = join.world.far_options();
        let view = if far.is_some() { view } else { view.min(cfg.view_distance.max(2)) };
        game.send(ToGame::ChunkRadius { id: join.id, radius: far.map_or(view as i32, |o| o.real_distance.min(view as i32)) });
        Play {
            listed: None,
            c,
            game: game.clone(),
            id: join.id,
            name,
            uuid,
            properties,
            gamemode: join.gamemode,
            flight: join.flight,
            difficulty: join.difficulty,
            own_compass: None,
            difficulty_locked: join.difficulty_locked,
            rules: join.rules.clone(),
            hardcore: cfg.hardcore,
            pos: join.spawn,
            view,
            max_view: cfg.view_distance.min(tune::MAX_VIEW as u32),
            sim_distance: cfg.simulation_distance.clamp(2, cfg.real_view().max(2)) as i32,
            tune,
            center: ChunkPos::of_block(join.spawn.x.floor() as i32, join.spawn.z.floor() as i32),
            loaded: Default::default(),
            far_sent: HashSet::new(),
            mirages: Default::default(),
            bared: Default::default(),
            high_air: Default::default(),
            relight: Default::default(),
            apart: Default::default(),
            sparks: Default::default(),
            drawings: Default::default(),
            viewer: Default::default(),
            chunks_rx: Some(join.world.chunks_ready()),
            dim: join.dim,
            own: join.own.clone(),
            world: join.world.clone(),
            entities: Default::default(),
            // The client makes its own player with full health (20) and default data.
            on_bodies: Default::default(),
            my_on_body: None,
            own_models: Default::default(),
            riders: Default::default(),
            looks: FxHashMap::from_iter([(join.id, Arc::new(crate::game::effect::Look { health: 20.0, ..Default::default() }))]),
            mobs: Default::default(),
            bodies: Default::default(),
            scene: None,
            sneaking: false,
            slow_dig: None,
            slow_broke: None,
            slow_tap: None,
            swung: None,
            spinning: Default::default(),
            break_speed: None,
            companion: 0,
            animates: false,
            mod_channels: Vec::new(),
            has_pack: false,
            pack_told: None,
            pack_required: false,
            spyglass: (false, None),
            menu_pictures: None,
            ride_keys: 0,
            dead: false,
            death_told: false,
            absorption: 0.0,
            told_health: None,
            screen: None,
            teleport_id: 1,
            awaiting_tp: 0,
            stays: false,
            crossing: None,
            placed: 0,
            keepalive_pending: None,
            speaks: false,
            arriving: None,
            answers_the_last: false,
            moved_this_tick: false,
            stamped: 0,
            clock: Default::default(),
            blind: false,
            kicked: false,
            new_mount: None,
            chat_mode: 0,
            language: String::new(),
            brand: String::new(),
            menu: Default::default(),
            chat_index: 0,
            text_filter: false,
            chat: Box::new(signed::State { secure: super::services::enforce_secure_chat(), ..Default::default() }),
            commands: (0, None),
            sim_view,
            listing,
            skin: (0, false),
            debug: 0,
            tab: HashSet::new(),
            bossbars: Default::default(),
            low: Default::default(),
            full: Default::default(),
            objectives: HashSet::new(),
            teams: HashSet::new(),
            reg: crate::upgrade::register(crate::upgrade::Who::Java { protocol, has_mod: false }),
            parked: None,
            stands: false,
            rate_limit: cfg.rate_limit,
        }
    }

    /// Everything the next server process needs to carry this connection on.
    fn record(&self, peer: SocketAddr) -> Record {
        let entities = self.known_entities();
        Record {
            peer: peer.to_string(),
            uuid: self.uuid.to_string(),
            name: self.name.to_string(),
            properties: self.properties.iter().map(|p| (p.name.clone(), p.value.clone(), p.signature.clone())).collect(),
            entity_id: self.id,
            stays: self.stays,
            view: self.view,
            sim_view: self.sim_view,
            asked: self.tune.tuner.asked().0,
            particles: self.tune.particles,
            allows_listing: self.listing,
            skin: self.skin,
            language: self.language.clone(),
            brand: self.brand.clone(),
            menu: self.menu,
            debug: self.debug,
            chat_mode: self.chat_mode,
            chat_index: self.chat_index,
            text_filter: self.text_filter,
            dead: self.dead,
            chat: self.chat.record(),
            dim: self.dim.key().to_string(),
            sneaking: self.sneaking,
            teleport_id: self.teleport_id,
            companion: self.companion,
            animates: self.animates,
            mod_told: Some(mod_told::here().clone()),
            mod_channels: self.mod_channels.clone(),
            has_pack: self.has_pack,
            pack: self.pack_told.clone(),
            tags: tags_told(&data::java_tags_or_vanilla()),
            entities,
            chunks: sorted(self.loaded.iter().map(|p| [p.x, p.z])),
            tab: sorted(self.tab.iter().map(|u| u.to_string())),
            bossbars: sorted(self.bossbars.ids().map(|u| u.to_string())),
            objectives: sorted(self.objectives.iter().cloned()),
            teams: sorted(self.teams.iter().cloned()),
            screen: self.screen.map(|s| s.0),
            compression: self.c.rd.compression(),
            buffered: hex(&self.c.rd.buf),
            read_cipher: cipher_hex(self.c.rd.cipher_state()),
            write_cipher: cipher_hex(self.c.wr.cipher_state()),
            older: self.c.wr.older.as_ref().map(|o| o.keep()),
        }
    }

    async fn run(&mut self, mut rx: EventRx, others: Vec<PlayerSnapshot>, time: crate::game::time::TimeSync, weather: Option<(f32, f32)>, resumed: Option<Record>) -> io::Result<()> {
        match &resumed {
            Some(rec) => {
                self.resume_sequence(rec, &others, &time, weather);
                // The client still has the view distance the last process gave it.
                self.apply_view();
            }
            None => {
                self.join_sequence(&others, &time, weather);
                // What plugins listen to: a mod may wait for it before it says anything.
                if let Some(open) = mods::open_channels() {
                    self.c.send(cb::CUSTOM_PAYLOAD, |b| {
                        b.str(mods::REGISTER);
                        b.bytes(&open);
                    });
                }
            }
        }
        self.c.flush().await?;
        // What the previous process had read but not handled.
        if resumed.is_some() {
            self.take_all()?;
            self.c.flush().await?;
        }

        // (The first keep-alive goes out at the client's first word: `first_word`.)
        let mut keepalive = tokio::time::interval_at(tokio::time::Instant::now() + tune::KEEPALIVE_EVERY, tune::KEEPALIVE_EVERY);
        // Vanilla's `Connection.tickSecond`: a smoothed count of the packets received each
        // second, which rate-limit kicks on.
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.tick().await;
        let (mut received, mut average) = (0u32, 0f32);
        loop {
            // Its land goes to another machine, and the player with it (once it is through with what it was told on
            // its way in).
            if self.stands && self.arriving.is_none() && !self.kicked {
                self.c.flush().await?;
                self.parked = Some(crate::upgrade::rest(self.id));
                self.game.send(ToGame::Stands { id: self.id });
                return Ok(());
            }
            let deadline = self.tune_deadline().into_iter().chain(self.slow_tap).chain(self.sparks.deadline()).chain(self.low.deadline()).min();
            // Whoever says too much is not listened to for a moment (`Pace`).
            let deaf = self.c.pace.wait();
            tokio::select! {
                _ = tokio::time::sleep(deaf.unwrap_or_default()), if deaf.is_some() => received += self.take_all()?,
                // (What came before is read before anything more is taken from the line.)
                _ = std::future::ready(()), if deaf.is_none() && self.c.behind => received += self.take_all()?,
                n = self.c.sock.read_buf(&mut self.c.rd.buf), if deaf.is_none() && !self.c.behind => {
                    let n = n?;
                    if n == 0 { return Ok(()); }
                    let start = self.c.rd.buf.len() - n;
                    self.c.rd.decrypt_from(start);
                    received += self.take_all()?;
                }
                _ = second.tick(), if self.rate_limit > 0 => {
                    average = packet_average(received, average);
                    received = 0;
                    if average > self.rate_limit as f32 {
                        log::warn!("Player exceeded rate-limit (sent {average:?} packets per second)");
                        self.c.send(cb::DISCONNECT, |b| crate::text::Text::key("disconnect.exceeded_packet_rate").write_java(b));
                        self.c.flush().await?;
                        return Ok(());
                    }
                }
                ev = rx.recv() => {
                    let Some(ev) = ev else { return Ok(()) };
                    self.event(&ev);
                    // Drain everything already queued so it goes out in one write.
                    while let Ok(ev) = rx.try_recv() {
                        self.event(&ev);
                    }
                }
                got = async { match self.chunks_rx.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => {
                    use tokio::sync::broadcast::error::{RecvError, TryRecvError};
                    match got {
                        Ok(p) => {
                            let mut ready = vec![p];
                            while let Some(rx) = self.chunks_rx.as_mut() {
                                match rx.try_recv() {
                                    Ok(p) => ready.push(p),
                                    Err(TryRecvError::Lagged(_)) => { ready.clear(); self.update_chunks(true); break; }
                                    Err(_) => break,
                                }
                            }
                            let view = self.chunks_in_view();
                            ready.retain(|p| view.has(*p, 0) && self.wants_chunk(*p));
                            crate::world::view::nearest_first(&mut ready, self.center);
                            self.send_chunks(&ready);
                        }
                        Err(RecvError::Lagged(_)) => self.update_chunks(true),
                        Err(RecvError::Closed) => self.chunks_rx = None,
                    }
                }
                req = self.reg.rx.recv() => {
                    match req {
                        // Everything queued is written: the connection stops exactly here.
                        Some(crate::upgrade::ParkReq::Park(reply)) => {
                            if self.arriving.is_some() {
                                // (An update waits for those; this one said nothing for too long.)
                                return Err(farewell::key("disconnect.timeout"));
                            }
                            while let Ok(ev) = rx.try_recv() {
                                self.event(&ev);
                            }
                            self.c.flush().await?;
                            self.parked = Some(reply);
                            return Ok(());
                        }
                        Some(crate::upgrade::ParkReq::Kick(reason)) => {
                            self.c.send(cb::DISCONNECT, |b| b.text_nbt(&reason));
                            self.kicked = true;
                        }
                        None => {}
                    }
                }
                _ = keepalive.tick() => {
                    self.line_quiet();
                    if let Some(a) = &self.arriving {
                        // It hears nothing before it has answered.
                        if a.since.elapsed() >= ahead::PATIENCE {
                            return Err(farewell::key("disconnect.timeout"));
                        }
                    } else if !self.speaks {
                        // Some bots never say anything of their own.
                        self.first_word();
                    } else if self.keepalive_pending.is_some() {
                        if self.tune.keepalive_sent.elapsed() >= tune::KEEPALIVE_TIMEOUT {
                            self.c.send(cb::DISCONNECT, |b| crate::text::Text::key("disconnect.timeout").write_java(b));
                            self.c.flush().await?;
                            return Ok(());
                        }
                    } else {
                        self.ask_alive();
                    }
                }
                _ = async { match deadline { Some(d) => tokio::time::sleep_until(d.into()).await, None => std::future::pending().await } } => {}
            }
            self.tune_turn();
            self.stay_turn();
            self.sparks_turn();
            self.slow_tap_over();
            self.low_turn();
            self.c.flush().await?;
            if self.kicked {
                return Ok(());
            }
        }
    }

    fn spawn_info(&self, b: &mut Vec<u8>) {
        let shown = self.shown_dim(self.dim);
        // (The level it has: it stays in it when its player leaves the Nether.)
        let level = if shown == self.dim { &self.world } else { &self.game.world };
        b.var(dimension_type_id(shown));
        b.str(shown.key());
        b.var(self.gamemode as i32);
        b.var(self.own.previous_gamemode.map_or(0, |g| g as i32 + 1));
        b.bool(level.is_flat_world());
        b.bool(self.own.last_death.is_some());
        if let Some((dim, p)) = &self.own.last_death {
            b.str(dim);
            b.block_pos(p[0], p[1], p[2]);
        }
        b.var(self.own.portal_cooldown);
        b.var(level.sea_level());
    }

    /// Go to another dimension (vanilla `ServerPlayer.teleport` to another level): the
    /// client drops its chunks and entities and loads the new dimension.
    fn change_dimension(&mut self, c: &crate::game::DimChange) {
        self.end_slow_dig();
        let stays = c.why == Crossing::Journey && self.shown_dim(self.dim) == self.shown_dim(c.dim);
        let walks_on = !stays && self.may_walk_on(self.dim, c);
        let (old, had) = (self.land_left(), if stays { self.known_entities() } else { Vec::new() });
        self.dim = c.dim;
        self.world = c.world.clone();
        self.fit_land();
        self.chunks_rx = Some(c.world.chunks_ready());
        self.loaded.clear();
        self.far_sent.clear();
        self.mirages.clear();
        self.bared.clear();
        self.high_air.clear();
        self.relight.clear();
        self.apart.clear();
        self.sparks.clear();
        self.drawings.clear();
        self.view_for_world();
        self.entities.clear();
        self.mobs.clear();
        self.bodies.clear();
        self.on_bodies.clear();
        self.riders.clear();
        self.tune.throttle.clear();
        self.screen = None;
        self.pos = c.pos;
        self.gamemode = c.gamemode;
        self.own = c.own.clone();
        self.flight.game_mode(c.gamemode);
        if c.why == Crossing::Rebirth {
            self.dead = false;
            self.flight.flying = c.gamemode == 3;
        }
        if c.why != Crossing::Journey {
            // The client's new player starts from the default entity data.
            self.looks.remove(&self.id);
        }
        if stays {
            self.forget_entities(had);
            self.cross(old, c.told);
        } else {
            if walks_on {
                self.c.send(cb::CUSTOM_PAYLOAD, |b| b.str(stay::WALK_ON));
            }
            let mut info = Vec::new();
            self.spawn_info(&mut info);
            self.c.send(cb::RESPAWN, |b| {
                b.extend_from_slice(&info);
                b.u8(c.why.java_keeps());
            });
        }
        self.new_body();
        self.abilities();
        // Vanilla PlayerList.sendLevelInfo.
        self.send_time(&c.time);
        if let Some((rain, thunder)) = c.weather {
            self.game_event(1, 0.0); // START_RAINING
            self.game_event(7, rain);
            self.game_event(8, thunder);
        } else if stays {
            self.game_event(2, 0.0); // STOP_RAINING
            self.game_event(7, 0.0);
            self.game_event(8, 0.0);
        }
        self.compass_points(self.game.world.spawn_point());
        if stays {
            return self.update_chunks(true);
        }
        self.game_event(13, 0.0); // level chunks load start
        self.update_chunks(true);
        self.teleport_by(c.told.0, c.told.1);
    }

    /// What the client's player object starts without after a respawn packet: the
    /// permission level (F3 shortcuts, the game mode switcher), the difficulty, the spawn
    /// point its compass shows (vanilla `PlayerList.respawn`, `ServerPlayer.teleport`).
    fn new_body(&mut self) {
        self.told_health = None;
        self.compass_points(self.game.world.spawn_point());
        let (difficulty, locked) = (self.difficulty, self.difficulty_locked);
        self.c.send(cb::CHANGE_DIFFICULTY, |b| {
            b.u8(difficulty);
            b.bool(locked);
        });
        self.entity_event(self.id, 24 + self.commands.0.min(4));
        self.dress_anew();
    }

    /// The client's player starts over where it is, with what it wears now.
    fn body_anew(&mut self) {
        // It keeps its attributes and data, which has it look and move as before.
        const KEEP_ALL: u8 = 3;
        // The way it looks and moves, as something to add nothing to (`Relative`).
        const AS_IT_WAS: u16 = 0xf8;
        self.end_slow_dig();
        let mut info = Vec::new();
        self.spawn_info(&mut info);
        self.c.send(cb::RESPAWN, |b| {
            b.extend_from_slice(&info);
            b.u8(KEEP_ALL);
        });
        self.new_body();
        self.abilities();
        self.game_event(13, 0.0); // level chunks load start
        self.teleport_by(Pos { yaw: 0.0, pitch: 0.0, ..self.pos }, AS_IT_WAS);
    }

    fn game_event(&mut self, event: u8, value: f32) {
        self.c.send(cb::GAME_EVENT, |b| {
            b.u8(event);
            b.f32_be(value);
        });
    }

    /// ClientboundSetTimePacket: the game time and the clocks that changed, by their
    /// `minecraft:world_clock` registry id.
    fn send_time(&mut self, t: &crate::game::time::TimeSync) {
        static IDS: std::sync::OnceLock<Vec<i32>> = std::sync::OnceLock::new();
        let ids = IDS.get_or_init(|| {
            let reg = crate::data::java_registry("world_clock");
            let place = |c: &String| reg.iter().position(|n| *n == c.strip_prefix("minecraft:").unwrap_or(c));
            crate::game::envattr::clocks().iter().map(|c| place(c).map_or(-1, |i| i as i32)).collect()
        });
        // In the Overworld's level the Nether has noon, which leaves its colours alone.
        let noon = self.is_fooled().then(|| crate::game::envattr::clocks().iter().position(|c| c.trim_start_matches("minecraft:") == "overworld")).flatten();
        self.c.send(cb::SET_TIME, |b| {
            b.i64_be(t.game_time);
            let known: Vec<_> = t.clocks.iter().filter(|(c, _)| ids[*c] >= 0).collect();
            b.var(known.len() as i32);
            for (c, n) in known {
                b.var(ids[*c]);
                if noon == Some(*c) {
                    b.uvar64(6000);
                    b.f32_be(0.0);
                    b.f32_be(0.0);
                    continue;
                }
                b.uvar64(n.total as u64);
                b.f32_be(n.partial);
                b.f32_be(n.rate);
            }
        });
    }

    /// How this client is shown a stack in one of its slots: a spyglass may be another item to it
    /// (`game::zoom`).
    fn spyglass_view(&self) -> impl Fn(&crate::game::ItemStack, Option<usize>) -> std::borrow::Cow<'_, crate::game::ItemStack> + use<> {
        let (told, pack) = (self.spyglass, self.has_pack);
        move |s, slot| crate::game::zoom::shown(s, slot, told, pack)
    }

    fn abilities(&mut self) {
        let mut flags: u8 = match self.gamemode {
            1 => 0x01 | 0x04 | 0x08,
            3 => 0x01 | 0x02 | 0x04,
            _ => 0,
        };
        if self.flight.allowed {
            flags |= 0x04;
        }
        if self.flight.flying && flags & 0x04 != 0 {
            flags |= 0x02;
        }
        let (speed, walk) = (self.flight.wire_speed(), self.flight.wire_walk());
        self.c.send(cb::PLAYER_ABILITIES, |b| {
            b.u8(flags);
            b.f32_be(speed);
            b.f32_be(walk);
        });
    }

    fn join_sequence(&mut self, others: &[PlayerSnapshot], time: &crate::game::time::TimeSync, weather: Option<(f32, f32)>) {
        let id = self.id;
        let view = self.view;
        let real = self.real_radius();
        let secure = self.chat.secure;
        let mut info = Vec::new();
        self.spawn_info(&mut info);
        let rule = ["reduced_debug_info", "immediate_respawn", "limited_crafting"].map(|r| self.rules.bool(r));
        self.c.send(cb::LOGIN, |b| {
            b.i32_be(id);
            b.bool(self.hardcore);
            // Every dimension the server has.
            b.var(Dim::all().count() as i32);
            for d in Dim::all() {
                b.str(d.key());
            }
            b.var(1000); // max players (display only)
            b.var(view as i32);
            b.var(real.min(self.sim_distance)); // simulation distance
            b.bool(rule[0]); // reduced debug info
            b.bool(!rule[1]); // respawn screen
            b.bool(rule[2]); // limited crafting
            b.extend_from_slice(&info);
            b.bool(super::services::online());
            b.bool(secure); // enforces secure chat
        });
        let (difficulty, locked) = (self.difficulty, self.difficulty_locked);
        self.c.send(cb::CHANGE_DIFFICULTY, |b| {
            b.u8(difficulty);
            b.bool(locked);
        });
        self.abilities();
        // Item property sets (furnace inputs...) and the stonecutter's recipe list.
        let r = crate::game::recipe::recipes();
        self.c.send(cb::UPDATE_RECIPES, |b| b.bytes(&r.update_recipes));
        // `sendServerStatus`.
        if let Some((motd, icon)) = self.listed.take() {
            self.c.send(cb::SERVER_DATA, |b| {
                crate::text::Text::plain(motd).write_java(b);
                b.bool(icon.is_some());
                if let Some(icon) = icon {
                    b.var(icon.len() as i32);
                    b.extend_from_slice(&icon);
                }
            });
        }
        // Tab list: ourselves and everyone already online.
        let me = PlayerSnapshot { id: self.id, uuid: self.uuid, name: self.name.clone(), edition: Edition::Java, pos: self.pos, gamemode: self.gamemode, properties: self.properties.clone(), bedrock: None, skin: None, equipment: Arc::new(Default::default()), look: Arc::new(crate::game::effect::Look { skin_parts: self.skin.0, ..Default::default() }), attrs: Default::default(), dim: self.dim, shoulders: [None; 2], on_body: None, list_name: None, list_order: 0, shown_name: None, op: false, chat_key: None };
        self.player_info_add(std::iter::once(&me).chain(others.iter()));
        // Vanilla PlayerList.sendLevelInfo: the clocks, then the weather if it is raining.
        self.send_time(time);
        if let Some((rain, thunder)) = weather {
            self.game_event(1, 0.0); // START_RAINING
            self.game_event(7, rain);
            self.game_event(8, thunder);
        }
        self.game_event(13, 0.0); // level chunks load start
        self.compass_points(self.game.world.spawn_point());
        // (Before the chunks, as in vanilla: on a slow line they take a while.)
        self.teleport();
        self.update_chunks(true);
    }

    /// After a live update (or one that was called off): the client is where it was, in
    /// play, holding what the previous process showed it. Have it forget that, then tell it
    /// what a joining client is told, minus the login itself: no loading screen, no
    /// teleport (the client kept moving meanwhile and says where it is).
    fn resume_sequence(&mut self, rec: &Record, others: &[PlayerSnapshot], time: &crate::game::time::TimeSync, weather: Option<(f32, f32)>) {
        if let Some(window) = rec.screen {
            // Its contents went back into the inventory when the old game let go.
            self.c.send(cb::CONTAINER_CLOSE, |b| b.var(window as i32));
        }
        let me = self.id;
        self.forget_entities(rec.entities.clone());
        let tab: Vec<Uuid> = rec.tab.iter().filter_map(|u| Uuid::parse_str(u).ok()).filter(|u| *u != self.uuid).collect();
        if !tab.is_empty() {
            self.c.send(cb::PLAYER_INFO_REMOVE, |b| {
                b.var(tab.len() as i32);
                for u in &tab {
                    b.uuid(u);
                }
            });
        }
        for u in rec.bossbars.iter().filter_map(|u| Uuid::parse_str(u).ok()) {
            self.c.send(cb::BOSS_EVENT, |b| {
                b.uuid(&u);
                b.var(1); // remove
            });
        }
        for name in &rec.objectives {
            self.c.send(cb::SET_OBJECTIVE, |b| {
                b.str(name);
                b.u8(1); // remove
            });
        }
        for name in &rec.teams {
            self.c.send(cb::SET_PLAYER_TEAM, |b| {
                b.str(name);
                b.u8(1); // remove
            });
        }
        // The camera is the player's own again (the entity it may have followed is gone).
        self.c.send(cb::SET_CAMERA, |b| b.var(me));
        let was = Dim::from_key(&rec.dim);
        let same_level = was.is_some_and(|d| self.shown_dim(d) == self.shown_dim(self.dim));
        if !same_level {
            // The save put the player in another dimension than the client is in: start the
            // client's world over there.
            let mut info = Vec::new();
            self.spawn_info(&mut info);
            self.c.send(cb::RESPAWN, |b| {
                b.extend_from_slice(&info);
                b.u8(3);
            });
        }
        if was != Some(self.dim) {
            self.teleport();
        }
        // What the login packet carried and may differ now.
        let (view, real) = (self.view as i32, self.real_radius());
        self.c.send(cb::SET_CHUNK_CACHE_RADIUS, |b| b.var(view));
        let sim = real.min(self.sim_distance);
        self.c.send(cb::SET_SIMULATION_DISTANCE, |b| b.var(sim));
        self.game_event(3, self.gamemode as f32); // CHANGE_GAME_MODE
        let (difficulty, locked) = (self.difficulty, self.difficulty_locked);
        self.c.send(cb::CHANGE_DIFFICULTY, |b| {
            b.u8(difficulty);
            b.bool(locked);
        });
        self.abilities();
        if let Some(told) = &rec.mod_told {
            self.tell_mod_again(told);
        }
        // (Before the recipes, which may name them.)
        let tags = data::java_tags_or_vanilla();
        if rec.tags != tags_told(&tags) {
            self.c.send(cb::UPDATE_TAGS, |b| b.bytes(&tags));
            self.menu_tags_again();
        }
        let r = crate::game::recipe::recipes();
        self.c.send(cb::UPDATE_RECIPES, |b| b.bytes(&r.update_recipes));
        let me = PlayerSnapshot { id: self.id, uuid: self.uuid, name: self.name.clone(), edition: Edition::Java, pos: self.pos, gamemode: self.gamemode, properties: self.properties.clone(), bedrock: None, skin: None, equipment: Arc::new(Default::default()), look: Arc::new(crate::game::effect::Look { skin_parts: self.skin.0, ..Default::default() }), attrs: Default::default(), dim: self.dim, shoulders: [None; 2], on_body: None, list_name: None, list_order: 0, shown_name: None, op: false, chat_key: None };
        self.player_info_add(std::iter::once(&me).chain(others.iter()));
        self.send_time(time);
        match weather {
            Some((rain, thunder)) => {
                self.game_event(1, 0.0); // START_RAINING
                self.game_event(7, rain);
                self.game_event(8, thunder);
            }
            None => {
                self.game_event(2, 0.0); // STOP_RAINING
                self.game_event(7, 0.0);
                self.game_event(8, 0.0);
            }
        }
        self.compass_points(self.game.world.spawn_point());
        // Chunks: every one in view is sent again (the client replaces its copy in place, so
        // whatever this process loaded is what it shows); the rest are dropped.
        if same_level {
            let view = View::java(ChunkPos::of_block(self.pos.x.floor() as i32, self.pos.z.floor() as i32), self.view as i32);
            for [x, z] in &rec.chunks {
                if !view.has(ChunkPos { x: *x, z: *z }, 0) {
                    self.c.send(cb::FORGET_LEVEL_CHUNK, |b| b.i64_be((*x as u32 as i64) | ((*z as u32 as i64) << 32)));
                }
            }
        }
        self.update_chunks(true);
    }

    fn teleport(&mut self) {
        self.teleport_by(self.pos, 0);
    }

    /// Tell the client where it is now, the parts in `rel` (`Relative` bits) as something to
    /// add to its own.
    fn teleport_by(&mut self, p: Pos, rel: u16) {
        if self.crosses_to(p, rel) {
            return;
        }
        self.teleport_id += 1;
        self.awaiting_tp = self.teleport_id;
        let tid = self.teleport_id;
        self.c.send(cb::PLAYER_POSITION, |b| {
            b.var(tid);
            b.f64_be(p.x);
            b.f64_be(p.y);
            b.f64_be(p.z);
            b.f64_be(0.0);
            b.f64_be(0.0);
            b.f64_be(0.0);
            b.f32_be(p.yaw);
            b.f32_be(p.pitch);
            b.i32_be(rel as i32);
        });
    }

    fn player_info_add<'a>(&mut self, players: impl Iterator<Item = &'a PlayerSnapshot>) {
        let list: Vec<_> = players.collect();
        self.tab.extend(list.iter().map(|p| p.uuid));
        let now = signed::now_ms();
        self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
            // add_player, initialize_chat, update_game_mode, update_listed, update_latency,
            // update_display_name, update_list_order, update_hat
            b.u8(0xff);
            b.var(list.len() as i32);
            for p in &list {
                b.uuid(&p.uuid);
                b.str(&p.name);
                put_properties(b, &p.properties);
                put_chat_key(b, p.chat_key.as_deref(), now);
                b.var(p.gamemode as i32);
                b.bool(true); // listed
                b.var(0); // latency
                b.bool(p.list_name.is_some()); // display name
                if let Some(n) = &p.list_name {
                    crate::text::Text::plain(&**n).write_java(b);
                }
                b.var(p.list_order);
                b.bool(p.look.skin_parts & HAT != 0); // show hat
            }
        });
    }

    fn spawn_player(&mut self, p: &PlayerSnapshot, told: &EntityToldAt) {
        if p.id == self.id {
            return;
        }
        self.entities.insert(p.id);
        self.spinning.remove(&p.id);
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(p.id);
            b.uuid(&p.uuid);
            b.var(ids::ENTITY_PLAYER);
            // Where viewers were last told the player is: what comes next counts from there.
            told.pos.iter().for_each(|c| b.f64_be(*c));
            b.lp_vec3(told.vel);
            b.u8(angle(told.pitch));
            b.u8(angle(told.yaw));
            b.u8(angle(told.head));
            b.var(0);
        });
        self.equipment(p.id, &p.equipment);
        // A new viewer gets what differs from the defaults (`getNonDefaultValues`).
        self.looks.remove(&p.id);
        self.look(p.id, &p.look, false);
        self.attributes(p.id, p.attrs.iter());
        if p.shoulders.iter().any(Option::is_some) {
            self.shoulders(p.id, &p.shoulders);
        }
        if p.on_body.is_some() {
            self.dress(p.id, p.on_body.as_ref());
        }
    }

    /// ClientboundUpdateAttributesPacket for a player.
    fn attributes<'a>(&mut self, id: i32, list: impl ExactSizeIterator<Item = &'a crate::game::attribute::Attr>) {
        if list.len() == 0 {
            return;
        }
        self.c.send(cb::UPDATE_ATTRIBUTES, |b| {
            b.var(id);
            b.var(list.len() as i32);
            for a in list {
                b.var(a.id as i32);
                b.f64_be(a.base);
                b.var(a.mods.len() as i32);
                for m in &a.mods {
                    b.str(&m.id);
                    b.f64_be(m.amount);
                    b.var(m.op as i32);
                }
            }
        });
    }

    /// The parrots on a player's shoulders (`Player.DATA_SHOULDER_PARROT_LEFT/RIGHT`: the
    /// variant, or nothing).
    fn shoulders(&mut self, id: i32, s: &[Option<crate::game::Shoulder>; 2]) {
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            for (i, side) in s.iter().enumerate() {
                b.u8(19 + i as u8);
                b.var(ser::OPTIONAL_UNSIGNED_INT);
                b.var(side.map_or(0, |s| s.variant as i32 + 1));
            }
            b.u8(0xff);
        });
    }

    /// How a player looks: burning, sneaking, sprinting, swimming, invisible, glowing and
    /// gliding (shared flags), its pose, the shivering in powder snow, the swirling particles
    /// and whether they are faint (ambient), the arrows and stingers stuck in it. Like vanilla's dirty entity data, only what
    /// changed since this client was last told goes out.
    fn look(&mut self, id: i32, look: &Arc<crate::game::effect::Look>, again: bool) {
        let own = (id == self.id && look.stance.flat).then(|| Arc::new(crate::game::effect::Look { stance: look.stance.for_themselves(), ..(**look).clone() }));
        let look = own.as_ref().unwrap_or(look);
        // Without an earlier look the client has the defaults (health 1.0).
        let old = self.looks.insert(id, look.clone()).unwrap_or_else(|| Arc::new(crate::game::effect::Look { health: 1.0, ..Default::default() }));
        let flags = |l: &crate::game::effect::Look| {
            l.on_fire as u8 | l.stance.java_flags() | ((l.invisible || l.spectator) as u8) << 5 | (l.glowing as u8) << 6 | (l.gliding as u8) << 7
        };
        let send_flags = again || flags(&old) != flags(look);
        let send_pose = old.stance.pose != look.stance.pose;
        let send_frozen = old.frozen != look.frozen;
        let send_health = old.health != look.health;
        let send_particles = old.particles != look.particles;
        let send_ambient = old.ambient != look.ambient;
        let (send_arrows, send_stingers) = (old.arrows != look.arrows, old.stingers != look.stingers);
        let (send_hand, send_parts) = (old.left_handed != look.left_handed, old.skin_parts != look.skin_parts);
        let (send_absorption, send_score) = (old.absorption != look.absorption && id != self.id, old.score != look.score);
        // (Its own player hears of its air as it happens: `Event::Air`.)
        let send_air = old.breathless != look.breathless && id != self.id;
        if !(send_air || send_hand || send_parts || send_absorption || send_score || send_flags || send_pose || send_frozen || send_health || send_particles || send_ambient || send_arrows || send_stingers) {
            return;
        }
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            if send_flags {
                b.u8(0); // Entity.DATA_SHARED_FLAGS_ID
                b.var(ser::BYTE);
                b.u8(flags(look));
            }
            if send_air {
                b.u8(1); // Entity.DATA_AIR_SUPPLY_ID
                b.var(ser::INT);
                b.var(crate::game::player::MAX_AIR - look.breathless);
            }
            if send_pose {
                b.u8(6); // Entity.DATA_POSE
                b.var(ser::POSE);
                b.var(look.stance.pose as i32);
            }
            if send_frozen {
                b.u8(7); // Entity.DATA_TICKS_FROZEN
                b.var(ser::INT);
                b.var(look.frozen);
            }
            if send_health {
                b.u8(9); // LivingEntity.DATA_HEALTH_ID
                b.var(ser::FLOAT);
                b.f32_be(look.health);
            }
            if send_particles {
                b.u8(10); // LivingEntity.DATA_EFFECT_PARTICLES
                b.var(ser::PARTICLES);
                b.var(look.particles.len() as i32);
                for &(ty, color) in &look.particles {
                    b.var(ty as i32);
                    if crate::game::effect::particle_has_color(ty) {
                        b.i32_be(color as i32);
                    }
                }
            }
            if send_ambient {
                b.u8(11); // LivingEntity.DATA_EFFECT_AMBIENCE_ID
                b.var(ser::BOOLEAN);
                b.bool(look.ambient);
            }
            if send_arrows {
                b.u8(12); // LivingEntity.DATA_ARROW_COUNT_ID
                b.var(ser::INT);
                b.var(look.arrows);
            }
            if send_stingers {
                b.u8(13); // LivingEntity.DATA_STINGER_COUNT_ID
                b.var(ser::INT);
                b.var(look.stingers);
            }
            if send_hand {
                b.u8(15); // Avatar.DATA_PLAYER_MAIN_HAND
                b.var(ser::HUMANOID_ARM);
                b.var(!look.left_handed as i32);
            }
            if send_parts {
                b.u8(16); // Avatar.DATA_PLAYER_MODE_CUSTOMISATION
                b.var(ser::BYTE);
                b.u8(look.skin_parts);
            }
            if send_absorption {
                b.u8(17); // Player.DATA_PLAYER_ABSORPTION_ID
                b.var(ser::FLOAT);
                b.f32_be(look.absorption);
            }
            if send_score {
                b.u8(18); // Player.DATA_SCORE_ID
                b.var(ser::INT);
                b.var(look.score);
            }
            b.u8(0xff);
        });
    }

    fn equipment(&mut self, id: i32, eq: &[crate::game::ItemStack; 6]) {
        if eq.iter().all(|s| s.is_empty()) {
            return;
        }
        // Java EquipmentSlot ordinals: mainhand 0, offhand 1, feet 2, legs 3, chest 4, head 5.
        self.c.send(cb::SET_EQUIPMENT, |b| {
            b.var(id);
            for (i, s) in eq.iter().enumerate() {
                b.u8(i as u8 | if i < 5 { 0x80 } else { 0 });
                s.write_java_plain(b);
            }
        });
    }

    fn spawn_entity(&mut self, e: &EntitySnapshot) {
        self.entities.insert(e.id);
        let ty = match e.kind {
            EntityKind::Item(_) => data::items::entity_type("item"),
            EntityKind::Xp(_) => data::items::entity_type("experience_orb"),
            EntityKind::FallingBlock(..) => data::items::entity_type("falling_block"),
            EntityKind::Tnt { .. } => data::items::entity_type("tnt"),
        };
        // A falling block's spawn data is the block state it shows.
        let spawn_data = if let EntityKind::FallingBlock(s, _) = e.kind { shown_moving(s) as i32 } else { 0 };
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(e.id);
            b.uuid(&e.uuid);
            b.var(ty);
            // Where viewers were last told it is: its moves are told from there.
            e.java.pos.iter().for_each(|c| b.f64_be(*c));
            b.lp_vec3(e.java.vel);
            b.u8(angle(e.java.pitch));
            b.u8(angle(e.java.yaw));
            b.u8(0); // no head
            b.var(spawn_data);
        });
        self.entity_data(e, Since::Nothing);
    }

    /// Tell the client the entity's data values, those it does not know yet.
    fn entity_data(&mut self, e: &EntitySnapshot, since: Since) {
        let values = entity_values(e, since);
        if !values.is_empty() {
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(e.id);
                b.bytes(&values);
                b.u8(0xff);
            });
        }
    }

    /// A player's body plays one of the plugins' animations, or is done with it (None): the
    /// companion mod plays it, any other client makes the nearest movement it knows.
    fn player_move(&mut self, id: i32, play: Option<usize>) {
        use crate::plugin::PlainMove;
        if self.animates {
            let b = crate::plugin::player_moves::play_payload(id, play);
            return self.c.send(cb::CUSTOM_PAYLOAD, |out| out.bytes(&b));
        }
        let moves = crate::plugin::content::get().map_or(&[][..], |c| c.moves());
        let new = play.and_then(|i| moves.get(i));
        // (A game that is told so of its own player makes them small and lowers their eyes.)
        let spins = id != self.id && new.is_some_and(|m| m.instead() == Some(PlainMove::Spin));
        if spins != self.spinning.contains(&id) {
            if spins {
                self.spinning.insert(id)
            } else {
                self.spinning.remove(&id)
            };
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(id);
                b.u8(8); // living entity flags: 4 is the spin attack
                b.var(ser::BYTE);
                b.u8(if spins { 4 } else { 0 });
                b.u8(0xff);
            });
        }
        let kind = match new.and_then(|m| m.instead()) {
            Some(PlainMove::Whack) => 1,
            Some(PlainMove::Stab) => 2,
            _ => return,
        };
        let ticks = new.map_or(6, |m| m.length_ticks());
        self.c.send(cb::SWING_ANIMATION, |b| {
            b.var(id);
            b.var(0); // main hand
            b.var(kind);
            b.var(ticks as i32);
        });
    }

    fn entity_event(&mut self, id: i32, event: u8) {
        self.c.send(cb::ENTITY_EVENT, |b| {
            b.i32_be(id);
            b.u8(event);
        });
    }

    /// Send/unload chunks so the client has exactly the view around `center`.
    fn update_chunks(&mut self, force: bool) {
        let new_center = ChunkPos::of_block(self.pos.x.floor() as i32, self.pos.z.floor() as i32);
        if !force && new_center == self.center {
            return;
        }
        // (Before the client hears where the player is now: it only drops what it still has
        // room for.)
        let view = View::java(new_center, self.view as i32);
        let (gone, back) = self.loaded.turn(view);
        for p in gone {
            self.far_sent.remove(&p);
            self.forget_chunk(p);
        }
        self.apart_beyond(|p| !view.has(p, held::KEPT));
        self.center = new_center;
        if self.crossing.is_none() {
            self.send_center();
        }
        for p in back {
            // A chunk that was unloaded while the player was away is sent again, and so loaded.
            if !self.far_sent.contains(&p) && !self.world.is_loaded(p) {
                self.loaded.remove(&p);
            }
        }
        self.viewer.see(&self.world, self.real_chunks());
        self.send_missing_chunks();
    }

    fn send_center(&mut self) {
        let (cx, cz) = (self.center.x, self.center.z);
        self.c.send(cb::SET_CHUNK_CACHE_CENTER, |b| {
            b.var(cx);
            b.var(cz);
        });
    }

    fn forget_chunk(&mut self, p: ChunkPos) {
        self.c.send(cb::FORGET_LEVEL_CHUNK, |b| b.i64_be((p.x as u32 as i64) | ((p.z as u32 as i64) << 32)));
        self.apart_out(p);
        self.bared.gone(p);
        self.high_air.gone(p);
    }

    /// These chunks are not what the client has any more: they are sent again.
    fn chunks_again(&mut self, list: &[ChunkPos]) {
        let view = self.chunks_in_view();
        let mut any = false;
        for p in list {
            if self.loaded.remove(p) {
                any = true;
                if !view.has(*p, 0) {
                    self.forget_chunk(*p);
                }
            }
        }
        if any {
            self.update_chunks(true);
        }
    }

    /// Send the light of the chunks that were at the edge of what the client has and are not any
    /// more, if it is not what the client has there.
    fn send_light(&mut self) {
        let change = self.world.edits_begun();
        for (p, known, lost) in self.loaded.surrounded() {
            if self.far_sent.contains(&p) {
                continue;
            }
            let Some(light) = self.world.java_light_since(p, known, lost) else { continue };
            self.c.send(cb::LIGHT_UPDATE, |b| {
                b.var(p.x);
                b.var(p.z);
                b.bytes(&light);
            });
            self.loaded.lit(p, change);
            self.light_sent(p, std::time::Instant::now());
        }
    }

    /// Send the chunks of the view the client does not have, nearest first.
    fn send_missing_chunks(&mut self) {
        let mut want = self.chunks_in_view().chunks();
        want.retain(|p| self.wants_chunk(*p));
        if want.is_empty() {
            self.send_light();
        } else {
            self.send_chunks(&want);
        }
    }

    /// Send the chunks of `list` that are ready (`chunks_ready` tells of the rest).
    fn send_chunks(&mut self, list: &[ChunkPos]) {
        if self.crossing.is_some() {
            if self.can_land() {
                self.land();
            }
            return;
        }
        let world = self.world.clone();
        // No more at once than the client has shown it takes in: the rest follow when it
        // confirms these (nearest first, so a player on the move gets what matters).
        let room = self.chunk_room().min(self.tune.at_once());
        let real = self.real_chunks();
        let hurries = self.viewer.hurries();
        let mut ready = Vec::new();
        for p in list {
            // Near the player the real chunk; further out what it looks like from afar.
            let near = real.has(*p, 0);
            let change = world.edits_begun();
            let (e, near) = match if near { world.java_chunk_ready(*p) } else { world.java_far_ready(*p) } {
                Some(e) => (e, near),
                None if near && hurries && !self.loaded.contains(p) => match world.java_meanwhile(*p) {
                    Some(e) => (e, false),
                    None => continue,
                },
                None => continue,
            };
            if ready.len() >= room {
                self.tune.blocked = true;
                break;
            }
            ready.push((*p, e, near, change));
        }
        if ready.is_empty() {
            self.send_light();
            return;
        }
        let mut head = [0u8; 9];
        head[0] = cb::LEVEL_CHUNK_WITH_LIGHT as u8; // single-byte VarInt id
        self.c.wr.reserve(ready.iter().map(|(_, e, ..)| 40 + e.raw.len().max(e.spliced.deflated.len())).sum());
        for batch in ready.chunks(self.tune.batch()) {
            self.batch_sent(batch.len());
            self.c.send(cb::CHUNK_BATCH_START, |_| {});
            for (p, enc, near, change) in batch {
                head[1..5].copy_from_slice(&p.x.to_be_bytes());
                head[5..9].copy_from_slice(&p.z.to_be_bytes());
                self.c.wr.frame_spliced(&head, &enc.raw, &enc.spliced);
                self.loaded.insert(*p, *change);
                self.bared.sent(*p, &enc.hiding);
                self.high_air.sent(*p, enc.plain_from);
                if *near {
                    self.far_sent.remove(p);
                } else {
                    self.far_sent.insert(*p);
                }
            }
            if self.speaks {
                self.batch_ends(batch.len());
            }
            if batch.iter().any(|(p, ..)| (p.x - self.center.x).abs() <= 1 && (p.z - self.center.z).abs() <= 1) {
                self.near_sent();
            }
        }
        let now = std::time::Instant::now();
        let mut again = Vec::new();
        for (p, ..) in &ready {
            let (open, lost) = self.bared.meet(&world, *p, |p| self.loaded.contains(p));
            open.iter().for_each(|s| self.blocks_changed(s));
            again.extend(lost);
            let up = self.high_air.meet(&world, *p, |p| self.loaded.contains(p));
            self.tell_biomes(&up);
            let list = self.mirages.of_chunk(*p, &self.world);
            self.mirages.tells(list.iter().map(|b| b.0));
            self.show_mirages(&list);
            let sea: Vec<_> = self.mirages.sea_of(*p, &self.world).into_iter().map(|(at, state, _)| (at, state)).collect();
            self.mirages.tells(sea.iter().map(|b| b.0));
            self.show_mirages(&sea);
            if !self.mirages.is_empty() {
                let near: Vec<_> = self.mirages.beside_chunk(*p).collect();
                for s in self.bared.beside(&self.world, near) {
                    self.blocks_changed(&s);
                }
            }
            self.light_sent(*p, now);
            self.apart_in(*p);
        }
        world.have_gone(ready.iter().map(|r| r.0).filter(|p| !again.contains(p)));
        if again.is_empty() {
            self.send_light();
        } else {
            self.chunks_again(&again);
        }
    }

    /// Show what became of the structures the client sees from afar.
    fn shades_changed(&mut self, changes: crate::game::shade::Changes) {
        let list = self.mirages.after(changes, &self.world);
        self.show_mirages(&list);
        self.apart_changed(list.iter().map(|(pos, _)| *pos));
    }

    /// Runs after every turn of the connection's loop: near its player's eyes the client knows all
    /// blocks as they are.
    fn bared_turn(&mut self) {
        let eyes = [self.pos.x, self.pos.y + 1.62, self.pos.z];
        for s in self.bared.around(&self.world, eyes) {
            self.blocks_changed(&s);
        }
        let up = self.high_air.around(&self.world, eyes);
        self.tell_biomes(&up);
    }

    /// Tell the client of the biomes in these of its chunks, up to these heights.
    fn tell_biomes(&mut self, list: &[crate::world::high_air::Tell]) {
        if list.is_empty() {
            return;
        }
        let (mut there, mut lost) = (Vec::with_capacity(list.len()), Vec::new());
        for &(p, to) in list {
            let Some((biomes, from)) = self.world.biomes_told(p, to) else {
                lost.push(p);
                continue;
            };
            if from == crate::world::high_air::NOWHERE {
                self.high_air.all_told(p);
            }
            there.push((p, biomes));
        }
        self.send_biomes(there.iter());
        if !lost.is_empty() {
            self.chunks_again(&lost);
        }
    }

    /// Before the client is told of blocks at these places: they may take their colour from
    /// biomes it does not know of.
    fn biomes_beside(&mut self, places: impl Iterator<Item = [i32; 3]>) {
        let up = self.high_air.beside(&self.world, places);
        self.tell_biomes(&up);
    }

    fn send_biomes<'a>(&mut self, list: impl Iterator<Item = &'a (ChunkPos, Vec<u8>)>) {
        let list: Vec<_> = list.collect();
        if list.is_empty() {
            return;
        }
        self.c.send(cb::CHUNKS_BIOMES, |b| {
            b.var(list.len() as i32);
            for (p, data) in list {
                b.i64_be((p.x as u32 as i64) | ((p.z as u32 as i64) << 32));
                b.var(data.len() as i32);
                b.bytes(data);
            }
        });
    }

    /// Show the client blocks that are not there, in the chunks it has as they really are.
    fn show_mirages(&mut self, list: &[([i32; 3], u16)]) {
        // (What can be seen beside them is to be there.)
        for s in self.bared.beside(&self.world, list.iter().copied()) {
            self.blocks_changed(&s);
        }
        let lit: Vec<_> = list.iter().map(|&(at, state)| (at, self.mirages.lit(at, state))).collect();
        self.tell_blocks(&lit);
    }

    /// Tell the client of these blocks, in the chunks it has.
    fn tell_blocks(&mut self, list: &[([i32; 3], u16)]) {
        self.biomes_beside(list.iter().map(|b| b.0));
        for s in crate::game::mirage::by_section(list) {
            if !self.loaded.contains(&ChunkPos { x: s.section[0], z: s.section[2] }) {
                continue;
            }
            match s.blocks[..] {
                [(at, state, _)] => {
                    let [x, y, z] = s.pos(at);
                    self.c.send(cb::BLOCK_UPDATE, |b| {
                        b.block_pos(x, y, z);
                        b.var(shown(state) as i32);
                    });
                }
                _ => super::sections::send(&s, &Default::default(), &mut self.c.wr),
            }
        }
    }

    /// A packet of the client's.
    /// Handle the packets that are here, or as many as the client's allowance lasts for (`Pace`).
    /// How many that were.
    fn take_all(&mut self) -> io::Result<u32> {
        let mut n = 0;
        self.c.behind = false;
        loop {
            if !self.c.halfway() && self.c.pace.wait().is_some() {
                self.c.behind = true;
                break;
            }
            let _packet = crate::nbt::from_client();
            let Some((id, body)) = self.c.next()? else { break };
            n += 1;
            self.c.pace.spend(work(id), body.len());
            self.take_in(id, &body)?;
        }
        Ok(n)
    }

    fn take_in(&mut self, id: i32, data: &[u8]) -> io::Result<()> {
        self.c.last = Some(id);
        if self.c.hears.is_some() {
            self.answers_late(id, data)?;
            self.c.last = None;
            return Ok(());
        }
        if !self.speaks {
            self.first_word();
        }
        self.handle(id, data)?;
        self.c.last = None;
        Ok(())
    }

    /// The client can answer now. Java's game confirms keep-alives and chunk batches on its
    /// network thread the moment they arrive, but it is its main thread that ends the
    /// configuration: it says so first and gets ready to say anything else after that. What
    /// arrives in between throws the player out ("Pipeline has no outbound protocol
    /// configured"). Its first word shows that it is past that.
    fn first_word(&mut self) {
        self.speaks = true;
        self.batches_end();
        // It also measures the latency the tuner starts with.
        self.ask_alive();
    }

    fn ask_alive(&mut self) {
        let k = fastrand::i64(..);
        self.keepalive_pending = Some(k);
        self.tune.keepalive_sent = std::time::Instant::now();
        self.c.send(cb::KEEP_ALIVE, |b| b.i64_be(k));
    }

    /// `updateAwaitingTeleport`: who has yet to answer a teleport may still look around.
    fn only_turns(&mut self, yaw: f32, pitch: f32) {
        if !self.dead {
            [self.pos.yaw, self.pos.pitch] = [yaw, pitch];
            self.game.send(ToGame::Turn { id: self.id, yaw, pitch });
        }
    }

    fn handle(&mut self, id: i32, data: &[u8]) -> io::Result<()> {
        let mut r = Reader::new(data);
        let me = self.id;
        match id {
            sb::MOVE_PLAYER_POS | sb::MOVE_PLAYER_POS_ROT => {
                let (x, y, z) = (r.f64_be()?, r.f64_be()?, r.f64_be()?);
                let (yaw, pitch) = if id == sb::MOVE_PLAYER_POS_ROT { (r.f32_be()?, r.f32_be()?) } else { (self.pos.yaw, self.pos.pitch) };
                let flags = r.u8()?;
                // One place in one of the client's ticks.
                if no_place([x, y, z], yaw, pitch) || std::mem::replace(&mut self.moved_this_tick, true) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.invalid_player_movement"));
                    return Ok(());
                }
                let (x, y, z) = (x.clamp(-3.0e7, 3.0e7), y.clamp(-2.0e7, 2.0e7), z.clamp(-3.0e7, 3.0e7));
                let [yaw, pitch] = turned(yaw, pitch);
                if self.dead || self.awaiting_tp != 0 {
                    if id == sb::MOVE_PLAYER_POS_ROT {
                        self.only_turns(yaw, pitch);
                    }
                    return Ok(());
                }
                let near = (x - self.pos.x).abs().max((z - self.pos.z).abs()) <= crate::game::LONGEST_MOVE;
                self.pos = Pos { x, y, z, yaw, pitch, on_ground: flags & 1 != 0 };
                self.moves_to(id == sb::MOVE_PLAYER_POS_ROT);
                if near {
                    self.update_chunks(false);
                }
            }
            sb::CLIENT_TICK_END => {
                self.moved_this_tick = false;
                // (Before 1.21.2 there was no word for it: here is one after each move.)
                let tick = if self.c.protocol() < super::older::V1_21_2 { None } else { self.clock.tick() };
                if tick.is_some() {
                    self.tell_blind();
                    self.tell_clock(tick);
                }
                if self.stamped > 0 {
                    self.stamped -= 1;
                    self.game.send(ToGame::Stepped { id: me });
                }
            }
            sb::MOVE_PLAYER_ROT => {
                let (yaw, pitch) = (r.f32_be()?, r.f32_be()?);
                if no_place([0.0; 3], yaw, pitch) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.invalid_player_movement"));
                    return Ok(());
                }
                let [yaw, pitch] = turned(yaw, pitch);
                let on_ground = r.u8()? & 1 != 0;
                if self.dead || self.awaiting_tp != 0 {
                    self.only_turns(yaw, pitch);
                } else {
                    (self.pos.yaw, self.pos.pitch, self.pos.on_ground) = (yaw, pitch, on_ground);
                    self.moves_to(true);
                }
            }
            sb::MOVE_PLAYER_STATUS_ONLY if self.awaiting_tp == 0 => {
                let on_ground = r.u8()? & 1 != 0;
                // (Said again it still counts: the server may have thought the player falls.)
                if !self.dead {
                    self.pos.on_ground = on_ground;
                    self.moves_to(false);
                }
            }
            sb::KEEP_ALIVE => {
                if self.keepalive_pending == Some(r.i64_be()?) {
                    self.keepalive_pending = None;
                    self.keepalive_answered();
                } else if !std::mem::take(&mut self.answers_the_last) {
                    return Err(farewell::key("disconnect.timeout"));
                }
            }
            sb::CHAT => {
                let msg = r.str(256)?;
                let (timestamp, salt) = (r.i64_be()?, r.i64_be()?);
                let signature = if r.bool()? { Some(signature(&mut r)?) } else { None };
                let Some(last_seen) = self.last_seen(&mut r)? else { return Ok(()) };
                // `tryHandleChat`: characters that can't be typed kick; with chat hidden
                // in the client's settings nothing is said.
                if !msg.chars().all(crate::game::chat::allowed_char) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.illegal_characters"));
                } else if self.chat_mode == 2 {
                    self.raw_system_chat(&crate::text::Text::key("chat.disabled.options").color("red"), false);
                } else {
                    let body = signed::Body { content: msg.to_string(), timestamp, salt, last_seen };
                    match self.chat.decoder.unpack(self.uuid, self.chat.secure, signature, body, signed::now_ms()) {
                        Ok(signed) => self.game.send(ToGame::Chat { id: me, msg: msg.to_string(), signed: Some(Box::new(signed)) }),
                        Err(why) => {
                            self.log_refused(why);
                            self.chat_refused(why);
                        }
                    }
                }
            }
            sb::CHAT_ACK => {
                if !self.chat.seen.apply_offset(r.var()?) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.chat_validation_failed"));
                }
            }
            sb::CHAT_SESSION_UPDATE => {
                use signed::NewKey;
                let key = signed::ChatKey::read(&mut r)?;
                match self.chat.announce(self.uuid, key, super::services::keys().as_deref()) {
                    NewKey::Taken(key) => self.game.send(ToGame::ChatKey { id: me, key }),
                    NewKey::Kick(why) => self.kick_now(&crate::text::Text::key(why)),
                    NewKey::Ignored => {}
                }
            }
            // A dialog button's custom click: an id, then (length-prefixed) the payload
            // as network NBT, where a lone End tag means none. Only a plugin form's
            // buttons are listened to, and those of the server's menu.
            sb::CUSTOM_CLICK_ACTION => {
                let what = r.str(32767)?;
                let menu = server_menu::clicks(what);
                if menu || what == crate::game::form::JAVA_CLICK {
                    let len = r.var()?.clamp(0, 65536) as usize;
                    let payload = r.take(len)?;
                    let tag = if payload.first().is_none_or(|&t| t == 0) { None } else { crate::nbt::read_network(payload).ok().map(|(t, _)| t) };
                    if menu {
                        self.menu_clicked(tag.as_ref());
                        return Ok(());
                    }
                    let form = match &tag {
                        Some(crate::nbt::Tag::Compound(c)) => c.get("form").and_then(crate::nbt::Tag::as_i64),
                        _ => None,
                    };
                    if let Some(form) = form.and_then(|f| u32::try_from(f).ok()) {
                        self.game.send(ToGame::FormAnswer { id: me, form, answer: crate::game::form::Raw::Java(tag) });
                    }
                }
            }
            sb::CHAT_COMMAND | sb::CHAT_COMMAND_SIGNED => {
                let line = r.str(32767)?.to_string();
                // Commands with messages (/msg, /me...) come with those signed.
                let signed = if id == sb::CHAT_COMMAND_SIGNED {
                    let Some(s) = self.command_signatures(&mut r)? else { return Ok(()) };
                    Some(s)
                } else {
                    None
                };
                if !line.chars().all(crate::game::chat::allowed_char) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.illegal_characters"));
                } else {
                    match self.signed_args(&line, signed) {
                        Ok(signed) => self.game.send(ToGame::Command { id: me, line, signed }),
                        Err(why) => self.chat_refused(why),
                    }
                }
            }
            sb::COMMAND_SUGGESTION => {
                let transaction = r.var()?;
                let text = r.str(32500)?.to_string();
                self.game.send(ToGame::Suggest { id: me, transaction, text });
            }
            sb::CLIENT_INFORMATION => {
                let language = crate::vanilla::languages::named(r.str(16)?);
                if self.language != language {
                    self.language = language.clone();
                    self.game.send(ToGame::Speaks { uuid: self.uuid, language });
                }
                let (v, allows, particles, chat, skin, filter) = tune::client_information(&mut r)?;
                if self.skin != skin {
                    if self.skin.0 != skin.0 {
                        // Bedrock viewers get a skin without the parts that are hidden now.
                        let look = crate::skin::Look::new(&self.properties, self.uuid, skin.0);
                        match skin_for_bedrock(&look) {
                            Some(None) => {}
                            Some(skin) => self.game.send(ToGame::SetSkin { id: me, bedrock: skin, java: None }),
                            None => fetch_skin_for_bedrock(&self.game, me, look),
                        }
                    }
                    self.skin = skin;
                    self.game.send(ToGame::SkinLayers { id: me, parts: skin.0, left_handed: skin.1 });
                }
                self.chat_mode = chat;
                self.set_text_filter(filter);
                self.game.set_listing(me, allows);
                self.listing = allows;
                self.sim_view = v.clamp(2, self.max_view as i32);
                self.game.send(ToGame::ViewDistance { id: me, view: self.sim_view });
                self.client_settings(v, particles);
            }
            sb::PLACE_RECIPE => {
                let window = r.var()?;
                let display = r.var()?;
                let max = r.bool()?;
                if (0..=255).contains(&window) && display >= 0 {
                    self.game.send(ToGame::PlaceRecipe { id: me, window: window as u8, display: display as u32, max });
                }
            }
            sb::RECIPE_BOOK_CHANGE_SETTINGS => {
                let book = r.var()?;
                let (open, filtering) = (r.bool()?, r.bool()?);
                if (0..4).contains(&book) {
                    self.game.send(ToGame::BookSettings { id: me, book: book as u8, open, filtering });
                }
            }
            sb::RECIPE_BOOK_SEEN_RECIPE => {
                let display = r.var()?;
                if display >= 0 {
                    self.game.send(ToGame::RecipeSeen { id: me, display: display as u32 });
                }
            }
            sb::SET_CARRIED_ITEM => {
                let slot = r.i16_be()?;
                if (0..9).contains(&slot) {
                    self.game.send(ToGame::SelectSlot { id: me, slot: slot as u8 });
                }
            }
            sb::SET_CREATIVE_MODE_SLOT => {
                let slot = r.i16_be()?;
                let item = crate::game::ItemStack::read_java_untrusted(&mut r).map(crate::game::zoom::undisguised)?;
                let slot = if slot < 0 { None } else { Some(inventory::from_java(slot).map_or(u8::MAX, |s| s as u8)) };
                self.game.send(ToGame::CreativeSet { id: me, slot, item });
            }
            sb::CONTAINER_CLICK => {
                let window = r.var()?;
                let state_id = r.var()?;
                let slot = r.i16_be()?;
                let button = r.u8()?;
                let mode = r.var()?;
                // What the client thinks came of it: it is told of nothing it guessed right.
                let mut guess = Box::<crate::game::hashed::Guess>::default();
                let n = r.var()?;
                if !(0..=128).contains(&n) {
                    return Err(err("too many changed slots"));
                }
                for _ in 0..n {
                    guess.slots.push((r.i16_be()?, Hashed::read(&mut r)?));
                }
                guess.cursor = Hashed::read(&mut r)?;
                if (0..=255).contains(&window) && (0..=6).contains(&mode) {
                    self.game.send(ToGame::Guess { id: me, guess });
                    self.game.send(ToGame::Click { id: me, window: window as u8, state_id, slot, button, mode: mode as u8 });
                }
            }
            sb::CONTAINER_BUTTON_CLICK => {
                let window = r.var()?;
                let button = r.var()?;
                if (0..=255).contains(&window) {
                    self.game.send(ToGame::Button { id: me, window: window as u8, button });
                }
            }
            sb::SELECT_TRADE => {
                let item = r.var()?;
                self.game.send(ToGame::SelectTrade { id: me, item });
            }
            sb::RENAME_ITEM => {
                let name = r.str(32767)?.to_string();
                self.game.send(ToGame::Rename { id: me, name });
            }
            sb::CONTAINER_SLOT_STATE_CHANGED => {
                let slot = r.var()?;
                let window = r.var()?;
                let enabled = r.bool()?;
                if let Ok(window) = u8::try_from(window) {
                    self.game.send(ToGame::CrafterSlot { id: me, window: Some(window), pos: None, slot, enabled });
                }
            }
            sb::SET_BEACON => {
                // Two optional effect holders: a presence flag, then the registry id.
                let mut effect = || -> crate::net::buf::DResult<Option<u8>> { Ok(if r.bool()? { u8::try_from(r.var()?).ok() } else { None }) };
                let primary = effect()?;
                let secondary = effect()?;
                self.game.send(ToGame::SetBeacon { id: me, primary, secondary });
            }
            sb::CONTAINER_CLOSE => {
                r.var()?;
                // Vanilla closes whatever is open, whatever id the client names.
                self.screen = None;
                self.game.send(ToGame::CloseScreen { id: me });
            }
            sb::PLAYER_ACTION => {
                let action = r.var()?;
                let (x, y, z) = unpack_block_pos(r.i64_be()?);
                let face = r.u8()? % 6;
                let seq = r.var()?;
                self.acts_now();
                let dig = |a| ToGame::Dig { id: me, action: a, x, y, z, face, seq };
                match action {
                    0 => {
                        self.game.send(dig(Dig::Start));
                        // A plugin's block is dug by the server (`plugin_blocks`): the
                        // dig is to finish by itself, the client never says it has.
                        if self.begin_slow_dig([x, y, z]) {
                            self.game.send(ToGame::Dig { id: me, action: Dig::WhenDue, x, y, z, face, seq: 0 });
                        }
                    }
                    1 => self.game.send(dig(Dig::Side)),
                    2 => {
                        self.end_slow_dig();
                        self.game.send(dig(Dig::Abort));
                    }
                    3 => self.game.send(dig(Dig::Finish)),
                    4 => self.game.send(ToGame::DropHeld { id: me, all: true }),
                    5 => self.game.send(ToGame::DropHeld { id: me, all: false }),
                    6 => self.game.send(ToGame::ReleaseUse { id: me }),
                    7 => self.game.send(ToGame::CancelUse { id: me }),
                    8 => self.game.send(ToGame::SwapHands { id: me }),
                    9 => self.game.send(ToGame::Stab { id: me }),
                    _ => {}
                }
                if seq > 0 && !matches!(action, 0..=3) {
                    self.c.send(cb::BLOCK_CHANGED_ACK, |b| b.var(seq));
                }
            }
            sb::USE_ITEM_ON => {
                let hand = r.var()?;
                let (x, y, z) = unpack_block_pos(r.i64_be()?);
                let face = r.var()?;
                let cursor = [r.f32_be()?, r.f32_be()?, r.f32_be()?];
                let _inside = r.bool()?;
                let _border = r.bool()?;
                let seq = r.var()?;
                if !(0..6).contains(&face) || !(0..2).contains(&hand) {
                    return Err(err("bad use_item_on"));
                }
                if self.awaiting_tp != 0 {
                    self.game.send(ToGame::ClickTooSoon { id: me, x, y, z, face: face as u8, seq });
                    return Ok(());
                }
                self.acts_now();
                self.game.send(ToGame::UseItemOn { id: me, hand: hand as u8, x, y, z, face: face as u8, cursor, sneaking: self.sneaking, seq });
            }
            sb::USE_ITEM => {
                let hand = r.var()?;
                let seq = r.var()?;
                // Vanilla turns the player to the packet's rotation first (handleUseItem).
                if r.remaining() >= 8 {
                    let (yaw, pitch) = (r.f32_be()?, r.f32_be()?);
                    let turn = turned(yaw, pitch);
                    if turn != [self.pos.yaw, self.pos.pitch] && yaw.is_finite() && pitch.is_finite() {
                        self.only_turns(turn[0], turn[1]);
                    }
                }
                if (0..2).contains(&hand) {
                    self.game.send(ToGame::UseItem { id: me, hand: hand as u8, seq });
                }
            }
            sb::PICK_ITEM_FROM_BLOCK => {
                let (x, y, z) = unpack_block_pos(r.i64_be()?);
                let data = r.bool()?;
                self.game.send(ToGame::PickBlock { id: me, x, y, z, data });
            }
            super::older::PICK_SLOT => {
                let slot = r.var()?;
                if (0..36).contains(&slot) {
                    self.game.send(ToGame::PickSlot { id: me, slot: slot as u8 });
                }
            }
            sb::PICK_ITEM_FROM_ENTITY => {
                let (target, data) = (r.var()?, r.bool()?);
                self.game.send(ToGame::PickEntity { id: me, target, data });
            }
            sb::ATTACK => {
                let target = r.var()?;
                self.acts_now();
                self.game.send(ToGame::Attack { id: me, target });
            }
            sb::INTERACT => {
                let target = r.var()?;
                let hand = r.var()?;
                // The point clicked, relative to the entity.
                let at = read_lp_vec3(&mut r)?.map(|v| v as f32);
                // Shift pressed in this very tick: the input packet that says so comes after.
                let sneaking = r.bool()?;
                if sneaking != self.sneaking {
                    self.sneaking = sneaking;
                    self.game.send(ToGame::Sneak { id: me, sneaking });
                }
                if (0..2).contains(&hand) {
                    self.game.send(ToGame::InteractEntity { id: me, target, hand: hand as u8, at });
                }
            }
            sb::PUNCH => {
                self.swung = Some(std::time::Instant::now());
                self.game.send(ToGame::Swing { id: me, reset: true });
            }
            sb::PLAYER_ABILITIES => {
                let on = r.u8()? & 0x02 != 0;
                self.flight.flying = on;
                self.game.send(ToGame::Flying { id: me, on });
            }
            sb::PLAYER_COMMAND => {
                let _id = r.var()?;
                match r.var()? {
                    0 => self.game.send(ToGame::LeaveBed { id: me }),
                    1 => self.game.send(ToGame::Sprint { id: me, on: true }),
                    2 => self.game.send(ToGame::Sprint { id: me, on: false }),
                    // The jump key let go on a mount, and how far it was charged.
                    3 => {
                        let scale = r.var()?;
                        self.game.send(ToGame::RideJump { id: me, scale });
                    }
                    // The inventory key while riding: a chest boat opens its chest, a
                    // tame horse its saddlebags.
                    5 => self.game.send(ToGame::VehicleInventory { id: me }),
                    6 => self.game.send(ToGame::Glide { id: me, on: true }),
                    _ => {}
                }
            }
            sb::MOVE_VEHICLE => {
                // The vehicle this player steers, moved by its client.
                let pos = [r.f64_be()?, r.f64_be()?, r.f64_be()?];
                let (yaw, pitch) = (r.f32_be()?, r.f32_be()?);
                let on_ground = r.bool()?;
                if no_place(pos, yaw, pitch) {
                    self.kick_now(&crate::text::Text::key("multiplayer.disconnect.invalid_vehicle_movement"));
                } else if self.awaiting_tp == 0 {
                    let (yaw, pitch) = (crate::game::mob::wrap_degrees(yaw), crate::game::mob::wrap_degrees(pitch));
                    self.game.send(ToGame::MoveVehicle { id: me, pos, yaw, pitch, on_ground: Some(on_ground) });
                }
            }
            sb::PADDLE_BOAT => {
                let (left, right) = (r.bool()?, r.bool()?);
                self.game.send(ToGame::Paddle { id: me, left, right });
            }
            sb::SET_COMMAND_MINECART => {
                // The command block cart's screen: the cart, its command, "track output".
                let entity = r.var()?;
                let command = r.str(32767)?.to_string();
                let track_output = r.bool()?;
                self.game.send(ToGame::CartCommand { id: me, entity, command, track_output });
            }
            sb::PONG => {
                // (The anti-cheat's questions are the ones below zero.)
                let stamp = r.i32_be()?;
                if stamp == full_picture::ASKED {
                    self.full.seen(std::time::Instant::now(), self.tune.tuner.trip());
                } else if stamp < 0 {
                    self.acts_now();
                    self.game.send(ToGame::Fenced { id: me, stamp: !stamp as u32 });
                } else {
                    self.game.send(ToGame::Stamp { id: me, stamp: stamp as u32 });
                }
            }
            sb::PLAYER_INPUT => {
                // Input: forward 1, backward 2, left 4, right 8, jump 16, shift 32, sprint 64.
                let input = r.u8()?;
                let sneaking = input & 0x20 != 0;
                if sneaking != self.sneaking {
                    self.game.send(ToGame::Sneak { id: me, sneaking });
                }
                self.sneaking = sneaking;
                use crate::game::mob::vehicle::boat::key;
                let mut keys = 0;
                for (bit, k) in [(1, key::UP), (2, key::DOWN), (4, key::LEFT), (8, key::RIGHT), (16, key::JUMP), (64, key::SPRINT)] {
                    if input & bit != 0 {
                        keys |= k;
                    }
                }
                if keys != self.ride_keys {
                    self.ride_keys = keys;
                    let axis = |pos: u8, neg: u8| (keys & pos != 0) as i8 as f32 - (keys & neg != 0) as i8 as f32;
                    let stick = [axis(key::LEFT, key::RIGHT), axis(key::UP, key::DOWN)];
                    self.game.send(ToGame::Input { id: me, keys, stick, server: false });
                }
            }
            sb::SEEN_ADVANCEMENTS => {
                // 0 = opened a tab (its id follows), 1 = closed the screen.
                if r.var()? == 0 {
                    let tab = r.str(32767)?.to_string();
                    self.game.send(ToGame::SeenAdvancements { id: me, tab });
                }
            }
            sb::CLIENT_COMMAND => {
                // 0 = respawn, 1 = the statistics screen asks for the counters, 2 = the world
                // options ask for the game rules.
                match r.var()? {
                    0 => self.game.send(ToGame::Respawn { id: me }),
                    1 => self.game.send(ToGame::RequestStats { id: me }),
                    2 => self.game.send(ToGame::Ask { id: me, ask: ClientAsk::RuleValues }),
                    _ => {}
                }
            }
            sb::CHANGE_GAME_MODE | sb::CHANGE_DIFFICULTY | sb::LOCK_DIFFICULTY | sb::SET_GAME_RULE | sb::SPECTATOR_ACTION | sb::TELEPORT_TO_ENTITY | sb::ENTITY_TAG_QUERY | sb::BLOCK_ENTITY_TAG_QUERY => {
                let ask = read_ask(id, &mut r)?;
                self.game.send(ToGame::Ask { id: me, ask });
            }
            sb::PLAY_PING_REQUEST => {
                // The ping chart (F3+3).
                let time = r.i64_be()?;
                self.c.send(cb::PLAY_PONG_RESPONSE, |b| b.i64_be(time));
            }
            sb::ACCEPT_TELEPORTATION => {
                if r.var()? == self.awaiting_tp {
                    self.awaiting_tp = 0;
                    // From where it was sent it goes on to where it says it is, off the ground: part of
                    // the place and the turn may have been left to the client.
                    if r.remaining() >= 32 {
                        let (at, yaw, pitch) = ([r.f64_be()?, r.f64_be()?, r.f64_be()?], r.f32_be()?, r.f32_be()?);
                        if no_place(at, yaw, pitch) {
                            self.kick_now(&crate::text::Text::key("multiplayer.disconnect.invalid_player_movement"));
                            return Ok(());
                        }
                        let [yaw, pitch] = turned(yaw, pitch);
                        self.pos = Pos { x: at[0].clamp(-3.0e7, 3.0e7), y: at[1].clamp(-2.0e7, 2.0e7), z: at[2].clamp(-3.0e7, 3.0e7), yaw, pitch, on_ground: false };
                        self.moves_to(false);
                    }
                }
            }
            sb::CHUNK_BATCH_RECEIVED => self.batch_received(),
            sb::DEBUG_SUBSCRIPTION_REQUEST => {
                let n = r.var()?;
                let mut asked = 0;
                for _ in 0..n {
                    match r.var()? {
                        what @ 0..16 if n <= 32 => asked |= 1 << what,
                        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "bad debug subscriptions")),
                    }
                }
                self.debug = asked;
                self.game.send(ToGame::DebugSubscriptions { id: me, asked });
            }
            sb::CUSTOM_PAYLOAD => {
                let channel = r.str(32767)?;
                if let Some(known) = mods::listens(&self.mod_channels, channel, r.peek_rest()) {
                    self.mod_channels = known;
                }
                if self.mod_answers(data) {
                    return Ok(());
                }
                if mods::heard(channel) {
                    self.game.send(ToGame::FromMod { id: me, channel: channel.to_string(), data: r.rest().to_vec() });
                }
            }
            sb::PLAY_RESOURCE_PACK => self.pack_answer(&mut r)?,
            sb::PLAYER_LOADED => {
                self.game.send(ToGame::Loaded { id: me });
            }
            sb::SIGN_UPDATE | sb::EDIT_BOOK | sb::BUNDLE_ITEM_SELECTED => self.fx_packet(id, &mut r)?,
            sb::SET_COMMAND_BLOCK | sb::SET_STRUCTURE_BLOCK | sb::SET_JIGSAW_BLOCK | sb::JIGSAW_GENERATE | sb::SET_TEST_BLOCK | sb::TEST_INSTANCE_BLOCK_ACTION => self.cmd_packet(id, &mut r)?,
            sb::COOKIE_RESPONSE => return Err(farewell::unasked()),
            _ if self.c.stage.packet(id).is_none() => return Err(farewell::unknown_packet(id)),
            _ => {}
        }
        Ok(())
    }

    /// recipe_book_add: every book entry of these recipes, with flags (1 notification toast,
    /// 2 highlight).
    fn recipe_book_add(&mut self, list: &[(u16, u8)], replace: bool) {
        let r = crate::game::recipe::recipes();
        let entries: Vec<(&[u8], u8)> = list
            .iter()
            .flat_map(|&(rec, flags)| r.displays_of(rec).iter().map(move |&d| (&*r.displays[d as usize].entry, flags)))
            .collect();
        if entries.is_empty() && !replace {
            return;
        }
        self.c.send(cb::RECIPE_BOOK_ADD, |b| {
            b.var(entries.len() as i32);
            for (e, f) in &entries {
                b.bytes(e);
                b.u8(*f);
            }
            b.bool(replace);
        });
    }

    /// A block that fell is a block again: drawn like that until its chunk is built anew.
    fn fall_landed(&mut self, [x, y, z]: [i32; 3], state: u16) {
        if self.loaded.contains(&ChunkPos::of_block(x, z)) {
            self.biomes_beside(std::iter::once([x, y, z]));
            self.c.send(cb::ADD_TRANSIENT_BLOCK, |b| {
                b.block_pos(x, y, z);
                b.var(shown(state) as i32);
            });
        }
    }

    fn block_changed(&mut self, at @ [x, y, z]: [i32; 3], state: u16) {
        if self.loaded.contains(&ChunkPos::of_block(x, z)) {
            self.biomes_beside(std::iter::once(at));
            let state = self.mirages.shown(at, state);
            self.c.send(cb::BLOCK_UPDATE, |b| {
                b.block_pos(x, y, z);
                b.var(shown(state) as i32);
            });
            self.apart_changed(std::iter::once(at));
        }
        self.slow_dig_block_changed(at);
    }

    /// Several blocks of a section changed.
    fn blocks_changed(&mut self, s: &SectionChange) {
        if self.loaded.contains(&ChunkPos { x: s.section[0], z: s.section[2] }) {
            self.biomes_beside(s.blocks.iter().map(|&(at, ..)| s.pos(at)));
            super::sections::send(s, &self.mirages, &mut self.c.wr);
            self.apart_changed(s.blocks.iter().map(|&(at, ..)| s.pos(at)));
        }
        if self.in_slow_dig() {
            for &(at, ..) in &s.blocks {
                self.slow_dig_block_changed(s.pos(at));
            }
        }
    }

    fn event(&mut self, ev: &Event) {
        self.placed = self.placed.wrapping_add(ev.places().is_some() as u32);
        match ev {
            Event::PlayerJoined(p) => self.player_info_add(std::iter::once(p)),
            // Another player's profile changed (a Bedrock player's skin came back signed): a
            // client only reads a profile when the player is added, so they are taken off the
            // tab list and put back, and their body with them.
            Event::PlayerSkin { player: p, told, java, .. } => {
                if *java {
                    if self.tab.remove(&p.uuid) {
                        self.c.send(cb::PLAYER_INFO_REMOVE, |b| {
                            b.var(1);
                            b.uuid(&p.uuid);
                        });
                        self.player_info_add(std::iter::once(p));
                    }
                    if self.entities.remove(&p.id) {
                        self.undress(&[p.id]);
                        self.c.send(cb::REMOVE_ENTITIES, |b| {
                            b.var(1);
                            b.var(p.id);
                        });
                        self.spawn_player(p, told);
                    }
                }
            }
            Event::NewBody => self.body_anew(),
            Event::PlayerShown(p, told) => self.spawn_player(p, told),
            Event::PlayersHidden(list) => {
                self.undress(list);
                let gone: Vec<i32> = list.iter().copied().filter(|id| self.entities.remove(id)).collect();
                if !gone.is_empty() {
                    self.c.send(cb::REMOVE_ENTITIES, |b| {
                        b.var(gone.len() as i32);
                        gone.iter().for_each(|&id| b.var(id));
                    });
                }
            }
            Event::ChangeDimension(c) => self.change_dimension(c),
            Event::PlayerLeft { id, uuid } => {
                self.undress(&[*id]);
                if self.entities.remove(id) {
                    self.c.send(cb::REMOVE_ENTITIES, |b| {
                        b.var(1);
                        b.var(*id);
                    });
                }
                self.tab.remove(uuid);
                self.c.send(cb::PLAYER_INFO_REMOVE, |b| {
                    b.var(1);
                    b.uuid(uuid);
                });
            }
            Event::Moves { java, wire, .. } => {
                let threshold = self.c.wr.threshold();
                let wire = wire.get_or_init(|| super::mobs::updates(java, threshold));
                let (mut run, mut shown) = (0..0, self.entities.walk());
                for (i, u) in java.iter().enumerate() {
                    let id = u.id();
                    if id == self.id || !shown(id) {
                        continue;
                    }
                    self.c.wr.shared(wire, i, &mut run);
                }
                self.c.wr.end_shared(wire, &mut run);
            }
            // System messages: not for a client that hides chat (vanilla
            // `acceptsSystemMessages`), unless above the hotbar.
            Event::Chat(line) => {
                if self.chat_mode != 2 {
                    self.c.send(cb::SYSTEM_CHAT, |b| {
                        b.text_nbt(line);
                        b.bool(false);
                    });
                }
            }
            Event::Message { text, overlay } => self.system_chat(text, *overlay),
            Event::ChatLine(line) => self.chat_line(line),
            Event::Commands { level, tree, .. } => {
                self.commands = (*level, tree.clone());
                self.send_commands(*level, tree.as_deref());
            }
            Event::ChatKey { uuid, key } => self.chat_key(uuid, key),
            Event::Distances { view, sim, own, set } => self.new_distances(*view, *sim, *own, *set),
            Event::Tags(body) => {
                self.c.send(cb::UPDATE_TAGS, |b| b.bytes(body));
                self.menu_tags_again();
            }
            Event::ServerMenu(menu) => self.server_menu(menu),
            Event::SettingsPage { .. } => {} // for Bedrock
            Event::CommandLists(_) => {}
            Event::Suggestions { transaction, start, len, list } => self.send_suggestions(*transaction, *start, *len, list),
            Event::Kick(reason) => {
                self.c.send(cb::DISCONNECT, |b| reason.write_java(b));
                self.kicked = true;
            }
            Event::StandStill => self.stands = true,
            Event::Cmd(ev) => self.cmd_event(ev),
            Event::Fx(fx) => self.fx_event(fx),
            Event::BlockChanged { x, y, z, state, .. } => self.block_changed([*x, *y, *z], *state),
            Event::FallLanded { x, y, z, state } => self.fall_landed([*x, *y, *z], *state),
            Event::FallsLanded(list) => {
                for l in list {
                    if self.entities.contains(&l.id) {
                        self.fall_landed(l.at, l.state);
                    }
                }
            }
            Event::BlocksChanged(s) => self.blocks_changed(s),
            Event::ManyBlocks(m) => {
                for s in &m.sections {
                    match s.blocks[..] {
                        [(at, state, _)] => self.block_changed(s.pos(at), state),
                        _ => self.blocks_changed(s),
                    }
                }
            }
            Event::Shade(s) => {
                let changes = self.mirages.shades.set(s);
                self.shades_changed(changes);
            }
            Event::ChunksAgain(list) => self.chunks_again(list),
            Event::Mirages(list) => {
                for &(pos, state, _) in list.iter() {
                    self.mirages.set(pos, state);
                    let chunk = ChunkPos::of_block(pos[0], pos[2]);
                    if self.mirages.at(pos).is_some() {
                        // (Told of in `mirages_turn`. It may be a shown sea that is there now.)
                        self.mirages.late.add(pos, false);
                        continue;
                    }
                    self.mirages.late.drop(pos);
                    if !self.world.is_loaded(chunk) {
                        // The game does not have the real one at hand: the client gets the whole
                        // chunk again when it is there.
                        self.chunks_again(&[chunk]);
                    }
                }
            }
            Event::MiragesNow(list) => {
                let mut again = Vec::new();
                for &(pos, state, _) in list.iter() {
                    self.mirages.set(pos, state);
                    let chunk = ChunkPos::of_block(pos[0], pos[2]);
                    // (As above, but that the real ones are told of in the same way.)
                    if self.mirages.at(pos).is_some() || self.world.is_loaded(chunk) {
                        self.mirages.late.add(pos, false);
                    } else {
                        self.mirages.late.drop(pos);
                        if !again.contains(&chunk) {
                            again.push(chunk);
                        }
                    }
                }
                self.mirages.late.hurry();
                if !again.is_empty() {
                    self.chunks_again(&again);
                }
            }
            Event::StormLeaves(chunks) => {
                self.mirages.set_storm(chunks, |at| self.loaded.contains(at), &self.world);
                // (As with lights.)
                if self.mirages.is_calm() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            Event::Seas(list) => {
                for (chunk, sea) in list.iter() {
                    self.mirages.set_sea(*chunk, sea.clone(), self.loaded.contains(chunk));
                }
                // (As with lights.)
                if self.mirages.sea_is_still() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            // (Told of in `mirages_turn`. When the last ones go out it is now: a live update may be next.)
            Event::Lights(lights) => {
                let again = self.mirages.set_lights(lights, &self.world);
                if !again.is_empty() {
                    self.chunks_again(&again);
                }
                if lights.is_empty() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            Event::Drawings(news) => self.draw(news),
            Event::BlockLight(list) => self.plugin_block_light(list),
            // A plugin's form is an inline dialog (`Dialog.STREAM_CODEC`: 0, then the
            // definition), whose buttons answer with a custom click.
            Event::Form { id, form } => {
                let newest = self.has_pack && self.c.protocol() == super::PROTOCOL;
                let dialog = if newest { form.java_with_pack(*id) } else { form.java(*id) };
                self.c.send(cb::SHOW_DIALOG, |b| {
                    b.var(0);
                    crate::nbt::write_network(&dialog, b);
                })
            }
            Event::CloseForm => self.c.send(cb::CLEAR_DIALOG, |_| {}),
            Event::Flight(f) => {
                self.flight = *f;
                if self.scene.is_none() {
                    self.abilities();
                }
            }
            Event::ListOrder { uuid, order } => {
                if self.tab.contains(uuid) {
                    self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
                        b.u8(0x40); // update_list_order
                        b.var(1);
                        b.uuid(uuid);
                        b.var(*order);
                    });
                }
            }
            // Java clients put the name together themselves, from the teams.
            Event::ShownName { .. } => {}
            Event::ListName(PlayerSnapshot { uuid, list_name: name, .. }) => {
                if self.tab.contains(uuid) {
                    self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
                        b.u8(0x20); // update_display_name
                        b.var(1);
                        b.uuid(uuid);
                        b.bool(name.is_some());
                        if let Some(n) = name {
                            crate::text::Text::plain(&**n).write_java(b);
                        }
                    });
                }
            }
            Event::TabList { header, footer } => self.c.send(cb::TAB_LIST, |b| {
                header.write_java(b);
                footer.write_java(b);
            }),
            Event::Toast { title, message, icon } => self.toast(title, message, icon),
            // Bedrock's way to show a book; a Java player gets a written book to open.
            Event::Book { .. } => {}
            Event::BlockAction { x, y, z, action, param, block } => {
                // Vanilla sends no block event for a barrel (Bedrock's server does).
                let barrel = crate::data::blocks::registry().blocks[*block as usize].name == "barrel";
                if !barrel && self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.c.send(cb::BLOCK_EVENT, |b| {
                        b.block_pos(*x, *y, *z);
                        b.u8(*action);
                        b.u8(*param);
                        b.var(crate::data::blocks::registry().network_id(*block) as i32);
                    });
                }
            }
            Event::BlockEntityData { x, y, z, ty, data, .. } if self.mirages.at([*x, *y, *z]).is_none() => {
                if crate::world::encode::java_told(ty) && self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    let tag = crate::world::encode::java_update_tag(ty, data);
                    let id = ids::BLOCK_ENTITY_TYPES.iter().position(|t| t == ty).unwrap_or(0);
                    self.c.send(cb::BLOCK_ENTITY_DATA, |b| {
                        b.block_pos(*x, *y, *z);
                        b.var(id as i32);
                        crate::nbt::write_network(&crate::nbt::Tag::Compound(tag), b);
                    });
                }
            }
            // (Something else is shown there.)
            Event::BlockEntityData { .. } => {}
            Event::LevelEvent { x, y, z, java, data, .. } => {
                if *java != 0 && self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.c.send(cb::LEVEL_EVENT, |b| {
                        b.i32_be(*java);
                        b.block_pos(*x, *y, *z);
                        b.i32_be(*data);
                        b.bool(false);
                    });
                }
            }
            Event::Dug { x, y, z, face, tick, .. } => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    // (A plugin's block has a sound of its own, not that of the block it is shown as.)
                    let sound = tick % 4 == 0 && !self.plugin_hit_sound([*x, *y, *z]);
                    self.c.send(cb::LEVEL_EVENT, |b| {
                        b.i32_be(if sound { 2020 } else { 2019 });
                        b.block_pos(*x, *y, *z);
                        b.i32_be(*face as i32);
                        b.bool(false);
                    });
                }
            }
            Event::GlobalLevelEvent { pos, java, data, global, .. } => {
                self.c.send(cb::LEVEL_EVENT, |b| {
                    b.i32_be(*java);
                    b.block_pos(pos[0], pos[1], pos[2]);
                    b.i32_be(*data);
                    b.bool(*global);
                });
            }
            // Bedrock-only sounds and block events.
            Event::LevelSound { .. } | Event::Guarded { .. } | Event::ShieldDown { .. } | Event::BedrockBlockEvent { .. } | Event::BedrockLevelEvent { .. } | Event::BedrockItemBreak { .. } | Event::BedrockLevelEventNbt { .. } | Event::BedrockSleepers { .. } | Event::BedrockFalls(_) | Event::PistonArm { .. } | Event::BedrockMovingBlock { .. } | Event::BedrockPistonHead { .. } | Event::DragonParts { .. } => {}
            Event::Sound { java, pos, volume, pitch, .. } => {
                if !java.is_empty() && self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.c.send(cb::SOUND, |b| {
                        sounds::put_sound(b, java);
                        b.var(sounds::sound_source(java));
                        b.i32_be((pos[0] * 8.0) as i32);
                        b.i32_be((pos[1] * 8.0) as i32);
                        b.i32_be((pos[2] * 8.0) as i32);
                        b.f32_be(*volume);
                        b.f32_be(*pitch);
                        b.i64_be(fastrand::i64(..));
                    });
                }
            }
            Event::Swing { id, offhand, motion, own } => {
                if if *id == self.id { *own } else { self.entities.contains(id) } {
                    self.c.send(cb::SWING_ANIMATION, |b| {
                        b.var(*id);
                        b.var(*offhand as i32);
                        b.var(motion.kind as i32);
                        b.var(motion.ticks);
                    });
                }
            }
            // The game has no emotes here.
            Event::Emote { .. } | Event::Emotes { .. } => {}
            Event::SwingFor { id, .. } => {
                if *id != self.id && self.entities.contains(id) {
                    self.c.send(cb::SWING_ANIMATION, |b| {
                        b.var(*id);
                        b.var(0); // main hand
                        b.var(1); // SwingAnimationType.WHACK
                        b.var(6); // duration
                    });
                }
            }
            Event::BlockBroken { by, x, y, z, state } => {
                // The one who broke it has seen it break, unless the server did the
                // digging for them (a plugin's block).
                let own = *by == self.id && !self.shows_own_break([*x, *y, *z], *state);
                let off = [self.pos.x - *x as f64, self.pos.y - *y as f64, self.pos.z - *z as f64];
                let near = off.iter().map(|d| d * d).sum::<f64>() < 64.0 * 64.0; // (`levelEvent`)
                if !own && near && self.loaded.contains(&ChunkPos::of_block(*x, *z)) && !self.plugin_break_effect([*x, *y, *z], *state) {
                    // `StrawBedBlock.spawnDestroyParticles`: no sound unless someone breaks it.
                    let quiet = *by <= 0 && crate::data::blocks::registry().acts_as(*state) == "straw_bed";
                    self.c.send(cb::LEVEL_EVENT, |b| {
                        b.i32_be(if quiet { 2014 } else { 2001 }); // particles (and sound) of a block breaking
                        b.block_pos(*x, *y, *z);
                        b.i32_be(*state as i32);
                        b.bool(false);
                    });
                }
            }
            Event::BreakProgress { by, x, y, z, stage, .. } => {
                if *by != self.id {
                    let at @ [x, y, z] = self.cracks_at([*x, *y, *z]);
                    self.apart_cracks(*by, at, *stage);
                    self.c.send(cb::BLOCK_DESTRUCTION, |b| {
                        b.var(*by);
                        b.block_pos(x, y, z);
                        b.u8(*stage as u8);
                    });
                } else {
                    self.own_break_progress([*x, *y, *z], *stage);
                }
            }
            Event::EntitySpawned(e) => self.spawn_entity(e),
            Event::EntitiesMoved(_) | Event::ThingsGo { .. } => {} // for Bedrock
            Event::LightUpdates(list) => {
                let threshold = self.c.wr.threshold();
                let wire = list.wire.get_or_init(|| super::mobs::updates(list, threshold));
                let (mut run, mut shown) = (0..0, self.entities.walk());
                for (i, u) in list.iter().enumerate() {
                    if shown(u.id()) {
                        self.c.wr.shared(wire, i, &mut run);
                    }
                }
                self.c.wr.end_shared(wire, &mut run);
            }
            Event::SitsOnNew(vehicle) => self.sits_on_new(*vehicle),
            Event::Riders { vehicle, riders } => {
                if *vehicle == self.id || self.looks.contains_key(vehicle) && self.entities.contains(vehicle) {
                    self.seats(*vehicle, riders);
                    self.knows_mount();
                } else if self.entities.contains(vehicle) || self.mobs.contains(vehicle) {
                    self.c.send(super::mobs::id::SET_PASSENGERS, |b| super::mobs::passengers(b, *vehicle, riders));
                    self.knows_mount();
                } else {
                    self.rides_unknown(*vehicle, riders);
                }
            }
            Event::SeatsMoved(_) | Event::EntityHeld(_) => {} // for Bedrock
            Event::EntityChanged { now, was } => {
                if self.entities.contains(&now.id) {
                    self.entity_data(now, was.as_deref().map_or(Since::Stack, Since::Was));
                }
            }
            Event::EntityFlags(e) => {
                if self.entities.contains(&e.id) {
                    self.c.send(cb::SET_ENTITY_DATA, |b| {
                        b.var(e.id);
                        b.u8(0);
                        b.var(ser::BYTE);
                        b.u8(e.java_flags());
                        b.u8(0xff);
                    });
                }
            }
            Event::EntitiesRemoved(list) => {
                let gone: Vec<i32> = list.iter().copied().filter(|id| *id != self.id && self.entities.remove(id)).collect();
                if !gone.is_empty() {
                    self.c.send(cb::REMOVE_ENTITIES, |b| {
                        b.var(gone.len() as i32);
                        for id in &gone {
                            b.var(*id);
                        }
                    });
                }
            }
            Event::TakeItem { collector, item, count, .. } => {
                if self.entities.contains(item) || self.mobs.contains(item) {
                    self.c.send(cb::TAKE_ITEM_ENTITY, |b| {
                        b.var(*item);
                        b.var(*collector);
                        b.var(*count as i32);
                    });
                }
            }
            Event::Equipment { id, equipment, changed, swapped } => {
                if *id != self.id && self.entities.contains(id) {
                    let mut left = *changed;
                    if *swapped {
                        // Both hands at once (`LivingEntity.handleHandSwap`).
                        self.entity_event(*id, 55);
                        left &= !3;
                    }
                    if left != 0 {
                        self.c.send(cb::SET_EQUIPMENT, |b| {
                            b.var(*id);
                            for (i, s) in equipment.iter().enumerate().filter(|(i, _)| left >> i & 1 != 0) {
                                b.u8(i as u8 | if left >> (i + 1) != 0 { 0x80 } else { 0 });
                                s.write_java_plain(b);
                            }
                        });
                    }
                }
            }
            Event::Hurt { id, kind, attacker, direct, from, .. } => {
                if *id == self.id || self.entities.contains(id) {
                    let ty = damage_type_id(*kind);
                    self.c.send(cb::DAMAGE_EVENT, |b| {
                        b.var(*id);
                        b.var(ty);
                        b.var(attacker.map_or(0, |a| a + 1));
                        b.var(direct.map_or(0, |a| a + 1));
                        b.bool(from.is_some());
                        from.iter().flatten().for_each(|c| b.f64_be(*c));
                    });
                }
            }
            Event::Crit { id, magic } => {
                if *id == self.id || self.entities.contains(id) || self.mobs.contains(id) {
                    self.c.send(cb::ANIMATE, |b| {
                        b.var(*id);
                        b.u8(if *magic { 2 } else { 1 }); // (magic) critical hit
                    });
                }
            }
            // (Java draws its own.)
            Event::AttackMeter(_) => {}
            Event::HoneyDrops { id, landed } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, if *landed { 54 } else { 53 });
                }
            }
            Event::Drowning { id } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 67);
                }
            }
            Event::BedrockPlayerEvent { .. } => {}
            Event::KineticHit { id } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 2);
                }
            }
            Event::Died { id } => {
                // (The one who dies hears it too: the client makes the death sound.)
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 3);
                }
            }
            Event::Poof { id } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 60);
                }
            }
            Event::Using { id, hand } => {
                if *id == self.id || self.entities.contains(id) {
                    let flags = hand.map_or(0u8, |h| 1 | (h << 1));
                    self.c.send(cb::SET_ENTITY_DATA, |b| {
                        b.var(*id);
                        b.u8(8); // living entity flags
                        b.var(ser::BYTE);
                        b.u8(flags);
                        b.u8(0xff);
                    });
                }
            }
            Event::SpinAttack { id, on } => {
                if *id == self.id || self.entities.contains(id) {
                    self.c.send(cb::SET_ENTITY_DATA, |b| {
                        b.var(*id);
                        b.u8(8); // living entity flags: 4 is the spin attack
                        b.var(ser::BYTE);
                        b.u8(if *on { 4 } else { 0 });
                        b.u8(0xff);
                    });
                }
            }
            Event::ToMod { channel, data } => self.c.send(cb::CUSTOM_PAYLOAD, |b| {
                b.str(channel);
                b.bytes(data);
            }),
            Event::Fogs(_) => {}
            // (Older games know no rim for something held, and keep the spyglass that they have.)
            Event::Spyglass { other, raised } if self.c.protocol() >= super::older::V1_21_5 => self.spyglass = (*other, *raised),
            Event::Spyglass { .. } => {}
            Event::OwnBody { shown } => self.c.send(cb::CUSTOM_PAYLOAD, |b| b.bytes(&crate::plugin::own_body::payload(*shown))),
            Event::PlayerMove { id, play } => {
                if *id == self.id || self.entities.contains(id) {
                    self.player_move(*id, *play);
                }
            }
            Event::StandsAboard { .. } => {} // for Bedrock
            Event::ItemBroke { id, slot } => {
                // Entity events 47..=52: main hand, offhand, head, chest, legs, feet.
                let ev = [47, 48, 52, 51, 50, 49][(*slot as usize).min(5)];
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, ev);
                }
            }
            Event::UpdateRecipes => {
                let r = crate::game::recipe::recipes();
                self.c.send(cb::UPDATE_RECIPES, |b| b.bytes(&r.update_recipes));
            }
            Event::RecipeBook { settings, recipes } => {
                let flat: Vec<bool> = settings.iter().flatten().copied().collect();
                self.c.send(cb::RECIPE_BOOK_SETTINGS, |b| flat.iter().for_each(|&v| b.bool(v)));
                let list: Vec<(u16, u8)> = recipes.iter().map(|&(r, hl)| (r, if hl { 2 } else { 0 })).collect();
                self.recipe_book_add(&list, true);
            }
            Event::RecipesUnlocked(list) => {
                let r = crate::game::recipe::recipes();
                let list: Vec<(u16, u8)> = list.iter().map(|&i| (i, 2 | r.get(i).show_notification as u8)).collect();
                self.recipe_book_add(&list, false);
            }
            Event::RecipesRemoved(list) => {
                let r = crate::game::recipe::recipes();
                let ids: Vec<u32> = list.iter().flat_map(|i| r.displays_of(*i).iter().copied()).collect();
                if !ids.is_empty() {
                    self.c.send(cb::RECIPE_BOOK_REMOVE, |b| {
                        b.var(ids.len() as i32);
                        for &d in &ids {
                            b.var(d as i32);
                        }
                    });
                }
            }
            Event::GhostRecipe { window, display } => {
                let r = crate::game::recipe::recipes();
                if let Some(d) = r.displays.get(*display as usize) {
                    let w = *window;
                    self.c.send(cb::PLACE_GHOST_RECIPE, |b| {
                        b.var(w as i32);
                        b.bytes(&d.display);
                    });
                }
            }
            Event::MenuPictures(shown) => self.menu_pictures = Some(shown.clone()),
            Event::OpenScreen { window, kind: kind @ crate::game::menu::MenuKind::Mount { columns, .. }, entity: Some(mount), .. } => {
                self.c.send(cb::MOUNT_SCREEN_OPEN, |b| {
                    b.var(*window as i32);
                    b.var(*columns as i32);
                    b.i32_be(*mount);
                });
                self.screen = Some((*window, kind.own_count(), 0));
            }
            Event::OpenScreen { window, kind, title: custom, .. } => {
                let (w, ty) = (*window, kind.java_type().unwrap_or(0));
                let title = kind.title();
                // (Whoever refused the pack would see what a font has for characters it lacks.)
                let pictures = self.menu_pictures.take().filter(|_| self.has_pack);
                let pictured = pictures.and_then(|shown| Some(menu_pictures::java_title(custom.as_ref()?, &shown)));
                let custom = pictured.as_ref().or(custom.as_ref());
                self.c.send(cb::OPEN_SCREEN, |b| {
                    b.var(w as i32);
                    b.var(ty);
                    match custom {
                        Some(t) => crate::nbt::write_network(t, b),
                        None => b.translate_nbt(title),
                    }
                });
                self.screen = Some((w, kind.own_count(), kind.java_data()));
            }
            Event::MerchantOffers { window, offers, level, xp, show_progress, can_restock, .. } => {
                self.c.send(cb::MERCHANT_OFFERS, |b| {
                    b.var(*window as i32);
                    crate::game::trade::write_java_offers(offers, *level, *xp, *show_progress, *can_restock, b);
                });
            }
            Event::ScreenContent { window, state_id, slots, cursor } => {
                let (w, sid) = (*window, *state_id);
                let spy = self.spyglass_view();
                self.c.send(cb::CONTAINER_SET_CONTENT, |b| {
                    b.var(w as i32);
                    b.var(sid);
                    b.var(slots.len() as i32);
                    for s in slots {
                        spy(s, None).write_java(b);
                    }
                    spy(cursor, None).write_java(b);
                });
            }
            Event::ScreenSlots { window, state_id, slots } => {
                let (w, sid) = (*window, *state_id);
                let spy = self.spyglass_view();
                for (i, s) in slots {
                    self.c.send(cb::CONTAINER_SET_SLOT, |b| {
                        b.var(w as i32);
                        b.var(sid);
                        b.i16_be(*i);
                        spy(s, None).write_java(b);
                    });
                }
            }
            Event::EnchantOptions(_) => {}
            // A Java client opens a command block minecart's screen itself.
            Event::CommandCartScreen { .. } => {}
            // Java has no interact button.
            Event::InteractText { .. } => {}
            Event::ScreenData { window, data, changed } => {
                let w = *window;
                let n = self.screen.map_or(0, |s| s.2);
                for (i, v) in data.iter().enumerate().take(n) {
                    if changed & (1 << i) != 0 {
                        self.c.send(cb::CONTAINER_SET_DATA, |b| {
                            b.var(w as i32);
                            b.i16_be(i as i16);
                            b.i16_be(*v as i16);
                        });
                    }
                }
            }
            Event::ScreenClosed { window } => {
                let w = *window;
                self.c.send(cb::CONTAINER_CLOSE, |b| b.var(w as i32));
                self.screen = None;
            }
            Event::Inventory { window, slots, cursor, state_id } if self.screen.is_some_and(|s| s.0 == *window) => {
                // A container is open: its player slots carry the inventory; armor and
                // offhand (not on screen) go straight to the player's inventory.
                let (w, own, _) = self.screen.unwrap();
                let sid = *state_id;
                let spy = self.spyglass_view();
                for (i, s) in slots {
                    let i = *i as usize;
                    let menu_slot = match i {
                        0..9 => own + 27 + i,
                        9..inventory::MAIN_END => own + i - 9,
                        inventory::FEET..=inventory::OFFHAND => {
                            self.c.send(cb::SET_PLAYER_INVENTORY, |b| {
                                b.var(i as i32);
                                spy(s, Some(i)).write_java(b);
                            });
                            continue;
                        }
                        _ => continue,
                    };
                    self.c.send(cb::CONTAINER_SET_SLOT, |b| {
                        b.var(w as i32);
                        b.var(sid);
                        b.i16_be(menu_slot as i16);
                        spy(s, Some(i)).write_java(b);
                    });
                }
                if let Some(c) = cursor {
                    self.c.send(cb::SET_CURSOR_ITEM, |b| spy(c, None).write_java(b));
                }
            }
            Event::Inventory { slots, cursor, state_id, .. } => {
                let sid = *state_id;
                let spy = self.spyglass_view();
                if slots.len() == inventory::SIZE && cursor.is_some() {
                    let mut all = vec![crate::game::ItemStack::EMPTY; inventory::SIZE];
                    for (i, s) in slots {
                        all[inventory::to_java(*i as usize) as usize] = spy(s, Some(*i as usize)).into_owned();
                    }
                    let carried = cursor.as_ref().map(|c| spy(c, None).into_owned()).unwrap_or_default();
                    self.c.send(cb::CONTAINER_SET_CONTENT, |b| {
                        b.var(0);
                        b.var(sid);
                        b.var(all.len() as i32);
                        for s in &all {
                            s.write_java(b);
                        }
                        carried.write_java(b);
                    });
                } else {
                    for (i, s) in slots {
                        let js = inventory::to_java(*i as usize);
                        self.c.send(cb::CONTAINER_SET_SLOT, |b| {
                            b.var(0);
                            b.var(sid);
                            b.i16_be(js);
                            spy(s, Some(*i as usize)).write_java(b);
                        });
                    }
                    if let Some(c) = cursor {
                        self.c.send(cb::SET_CURSOR_ITEM, |b| spy(c, None).write_java(b));
                    }
                }
            }
            Event::SelectSlot(s) => {
                let s = *s;
                self.c.send(cb::SET_HELD_SLOT, |b| b.var(s as i32));
            }
            Event::Air { air } => {
                let (id, air) = (self.id, *air);
                self.c.send(cb::SET_ENTITY_DATA, |b| {
                    b.var(id);
                    b.u8(1); // Entity.DATA_AIR_SUPPLY_ID
                    b.var(ser::INT);
                    b.var(air);
                    b.u8(0xff);
                });
            }
            Event::Health { health, food, saturation, absorption, .. } => {
                let (h, f, s) = (*health, *food, *saturation);
                if self.told_health.replace((h, f, s == 0.0)) != Some((h, f, s == 0.0)) {
                    self.c.send(cb::SET_HEALTH, |b| {
                        b.f32_be(h);
                        b.var(f as i32);
                        b.f32_be(s);
                    });
                }
                if *absorption != self.absorption {
                    self.absorption = *absorption;
                    let (id, a) = (self.id, *absorption);
                    self.c.send(cb::SET_ENTITY_DATA, |b| {
                        b.var(id);
                        b.u8(17); // Player.DATA_PLAYER_ABSORPTION_ID
                        b.var(ser::FLOAT);
                        b.f32_be(a);
                        b.u8(0xff);
                    });
                }
            }
            Event::EffectSet { effect, amplifier, duration, flags, .. } => {
                let (id, e, a, d, f) = (self.id, *effect, *amplifier, *duration, *flags);
                self.c.send(cb::UPDATE_MOB_EFFECT, |b| {
                    b.var(id);
                    b.var(e as i32);
                    b.var(a as i32);
                    b.var(d);
                    b.u8(f);
                });
            }
            Event::EffectRemoved { effect } => {
                let (id, e) = (self.id, *effect);
                self.c.send(cb::REMOVE_MOB_EFFECT, |b| {
                    b.var(id);
                    b.var(e as i32);
                });
            }
            Event::MountEffect { mount, effect, now } => {
                if !self.mobs.contains(mount) {
                    return;
                }
                match *now {
                    Some((amplifier, duration, flags)) => self.c.send(cb::UPDATE_MOB_EFFECT, |b| {
                        b.var(*mount);
                        b.var(*effect as i32);
                        b.var(amplifier as i32);
                        b.var(duration);
                        b.u8(flags);
                    }),
                    None => self.c.send(cb::REMOVE_MOB_EFFECT, |b| {
                        b.var(*mount);
                        b.var(*effect as i32);
                    }),
                }
            }
            Event::Attributes { id, list, .. } => {
                if *id != self.id {
                    if self.entities.contains(id) {
                        self.attributes(*id, list.iter());
                    }
                } else if !list.is_empty() {
                    self.attributes(*id, list.iter());
                    self.after_attributes(list);
                }
            }
            Event::HatShown { uuid, on } => {
                if self.tab.contains(uuid) {
                    self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
                        b.u8(0x80); // update_hat
                        b.var(1);
                        b.uuid(uuid);
                        b.bool(*on);
                    });
                }
            }
            Event::Look { id, look } | Event::LookAgain { id, look } => {
                if *id == self.id || self.entities.contains(id) {
                    self.look(*id, look, matches!(ev, Event::LookAgain { .. }));
                }
            }
            Event::OnBody { id, on } => self.dress(*id, on.as_ref()),
            Event::Shoulders { id, shoulders } => {
                if *id == self.id || self.entities.contains(id) {
                    self.shoulders(*id, shoulders);
                }
            }
            Event::MapData(u) => {
                // Vanilla `ClientboundMapItemDataPacket`.
                self.c.send(cb::MAP_ITEM_DATA, |b| {
                    b.var(u.id);
                    b.push(u.scale);
                    b.bool(u.locked);
                    match &u.decorations {
                        Some(list) => {
                            b.bool(true);
                            b.var(list.len() as i32);
                            for d in list {
                                b.var(d.ty as i32);
                                b.push(d.x as u8);
                                b.push(d.y as u8);
                                b.push(d.rot & 15);
                                match &d.name {
                                    Some(n) => {
                                        b.bool(true);
                                        crate::nbt::write_network(n, b);
                                    }
                                    None => b.bool(false),
                                }
                            }
                        }
                        None => b.bool(false),
                    }
                    match &u.patch {
                        Some(p) if p.w > 0 => {
                            b.push(p.w);
                            b.push(p.h);
                            b.push(p.x);
                            b.push(p.y);
                            b.var(p.colors.len() as i32);
                            b.extend_from_slice(&p.colors);
                        }
                        _ => b.push(0),
                    }
                });
            }
            Event::Totem { id } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 35);
                }
            }
            Event::Teleported { id } => {
                if *id == self.id || self.entities.contains(id) {
                    self.entity_event(*id, 46);
                }
            }
            Event::Teleport(pos) => {
                self.pos = *pos;
                self.teleport();
                self.update_chunks(false);
            }
            Event::TeleportBy { pos, by, rel } => {
                self.pos = *pos;
                self.teleport_by(*by, *rel);
                self.update_chunks(false);
            }
            Event::Together(list) => {
                self.c.send(cb::BUNDLE_DELIMITER, |_| {});
                list.iter().for_each(|e| self.event(e));
                self.c.send(cb::BUNDLE_DELIMITER, |_| {});
            }
            Event::ShoveNobody(list) => {
                // `EntitySelector.pushableBy`: a team that never collides.
                if !self.teams.contains(STILL) {
                    let none = crate::text::Text::plain("");
                    let info = TeamInfo { display: none.clone(), flags: 0, nametag: 1, collision: 1, color: 16, prefix: none.clone(), suffix: none };
                    let members = list.iter().map(|u| u.to_string()).collect();
                    self.event(&Event::Cmd(Arc::new(CmdEvent::Team { name: STILL.into(), method: 0, info: Some(info), members })));
                }
            }
            Event::Stamp(n) => {
                self.stamped = 100;
                self.c.send(cb::PING, |b| b.i32_be(*n as i32));
            }
            Event::Fence(n) => self.c.send(cb::PING, |b| b.i32_be(!(*n as i32))),
            Event::Turned { pos, by, rel } => {
                (self.pos.yaw, self.pos.pitch) = (pos.yaw, pos.pitch);
                self.c.send(cb::PLAYER_ROTATION, |b| {
                    b.f32_be(by[0]);
                    b.bool(rel[0]);
                    b.f32_be(by[1]);
                    b.bool(rel[1]);
                });
            }
            Event::LookAt { pos, from_eyes, at, entity } => {
                (self.pos.yaw, self.pos.pitch) = (pos.yaw, pos.pitch);
                self.c.send(cb::PLAYER_LOOK_AT, |b| {
                    b.var(*from_eyes as i32);
                    at.iter().for_each(|&v| b.f64_be(v));
                    b.bool(entity.is_some());
                    if let Some((id, eyes)) = entity {
                        b.var(*id);
                        b.var(*eyes as i32);
                    }
                });
            }
            Event::BlockAck(seq) => {
                let seq = *seq;
                self.c.send(cb::BLOCK_CHANGED_ACK, |b| b.var(seq));
            }
            Event::YouDied { message, .. } => {
                self.dead = true;
                if std::mem::take(&mut self.death_told) {
                    return;
                }
                let id = self.id;
                self.c.send(cb::PLAYER_COMBAT_KILL, |b| {
                    b.var(id);
                    message.write_java(b);
                });
            }
            Event::CombatEnter => self.c.send(cb::PLAYER_COMBAT_ENTER, |_| {}),
            Event::CombatEnd { duration } => {
                let d = *duration as i32;
                self.c.send(cb::PLAYER_COMBAT_END, |b| b.var(d));
            }
            Event::Stats(list) => {
                // ClientboundAwardStatsPacket: a map of (stat type, value) to count.
                self.c.send(cb::AWARD_STATS, |b| {
                    b.var(list.len() as i32);
                    for &(ty, id, n) in list {
                        b.var(ty as i32);
                        b.var(id as i32);
                        b.var(n);
                    }
                });
            }
            Event::Sleeping { id, bed } => {
                if *id == self.id || self.entities.contains(id) {
                    if bed.is_none() {
                        self.c.send(cb::ANIMATE, |b| {
                            b.var(*id);
                            b.u8(0); // wake up
                        });
                    }
                    // Pose (SLEEPING 2, STANDING 0) and the living entity's sleeping position,
                    // in one update as vanilla sends them; the pose then counts as sent.
                    if let Some(l) = self.looks.get_mut(id) {
                        Arc::make_mut(l).stance.pose = if bed.is_some() { 2 } else { 0 };
                    }
                    self.c.send(cb::SET_ENTITY_DATA, |b| {
                        b.var(*id);
                        b.u8(6);
                        b.var(ser::POSE);
                        b.var(if bed.is_some() { 2 } else { 0 });
                        b.u8(14);
                        b.var(ser::OPTIONAL_BLOCK_POS);
                        b.bool(bed.is_some());
                        if let Some([x, y, z]) = *bed {
                            b.block_pos(x, y, z);
                        }
                        b.u8(0xff);
                    });
                }
            }
            // Java clients only know the world spawn.
            Event::SpawnPoint { .. } => {}
            Event::PortalTravel => {
                // Vanilla `TeleportTransition.playPortalSound`: level event 1032, which the
                // client plays where the player is.
                self.c.send(cb::LEVEL_EVENT, |b| {
                    b.i32_be(1032);
                    b.block_pos(0, 0, 0);
                    b.i32_be(0);
                    b.bool(false);
                });
            }
            Event::ShowCredits => {
                // `ServerPlayer.showEndCredits`: game event 4 (win game).
                self.c.send(cb::GAME_EVENT, |b| {
                    b.u8(4);
                    b.f32_be(0.0);
                });
            }
            Event::YouRespawned { pos, own, why } => {
                self.dead = false;
                // The client's new body has pressed no keys yet (`LocalPlayer.lastSentInput`).
                self.sneaking = false;
                self.flight.flying = self.gamemode == 3;
                self.own = (**own).clone();
                self.looks.remove(&self.id);
                self.pos = *pos;
                let mut info = Vec::new();
                self.spawn_info(&mut info);
                self.c.send(cb::RESPAWN, |b| {
                    b.extend_from_slice(&info);
                    b.u8(why.java_keeps());
                });
                self.new_body();
                self.abilities();
                self.c.send(cb::GAME_EVENT, |b| {
                    b.u8(13);
                    b.f32_be(0.0);
                });
                self.update_chunks(true);
                self.teleport();
            }
            Event::Explosion { center, radius, blocks, small, blast, silent } => {
                // Vanilla ServerLevel.explode: ClientboundExplodePacket with the caller's
                // particles and sound (TNT's, a wind charge's) and Level's block particle list
                // (none for wind charges).
                let (center, radius, blocks) = (*center, *radius, *blocks);
                if let crate::game::Blast::Own(own, _) = blast {
                    self.c.send(cb::EXPLODE, |b| {
                        center.iter().for_each(|v| b.f64_be(*v));
                        b.f32_be(radius);
                        b.i32_be(blocks);
                        let particle = if *small { &own.small } else { &own.large };
                        b.bool(particle.is_some());
                        particle.iter().for_each(|p| b.extend_from_slice(&p.java));
                        let sound = own.sound.as_ref().filter(|_| !*silent);
                        b.bool(sound.is_some());
                        if let Some(s) = sound {
                            match s.id.strip_prefix("minecraft:").filter(|_| s.range.is_none()) {
                                Some(s) => sounds::put_sound(b, s),
                                None => {
                                    b.var(0); // direct sound event
                                    b.str(&s.id);
                                    b.bool(s.range.is_some());
                                    s.range.iter().for_each(|r| b.f32_be(*r));
                                }
                            }
                        }
                        b.var(own.block_particles.len() as i32);
                        for (p, scaling, speed, weight) in &own.block_particles {
                            b.extend_from_slice(&p.java);
                            b.f32_be(*scaling);
                            b.f32_be(*speed);
                            b.var(*weight);
                        }
                    });
                    return;
                }
                let (small_p, large_p, sound, block_particles) = blast.look();
                let particle = |n: &str| crate::game::particle::by_name(n).unwrap_or(0) as i32;
                let big = particle(if *small { small_p } else { large_p });
                let (poof, smoke) = (particle("minecraft:poof"), particle("minecraft:smoke"));
                self.c.send(cb::EXPLODE, |b| {
                    b.f64_be(center[0]);
                    b.f64_be(center[1]);
                    b.f64_be(center[2]);
                    b.f32_be(radius);
                    b.i32_be(blocks);
                    b.bool(true);
                    b.var(big);
                    b.bool(!*silent);
                    if !*silent {
                        sounds::put_sound(b, sound.trim_start_matches("minecraft:"));
                    }
                    let list: &[(i32, f32)] = if block_particles { &[(poof, 0.5), (smoke, 1.0)] } else { &[] };
                    b.var(list.len() as i32);
                    for &(p, scaling) in list {
                        b.var(p);
                        b.f32_be(scaling);
                        b.f32_be(1.0); // speed
                        b.var(1); // weight
                    }
                });
            }
            Event::GameEvent { event, value } => {
                let (event, value) = (*event, *value);
                self.c.send(cb::GAME_EVENT, |b| {
                    b.u8(event);
                    b.f32_be(value);
                });
            }
            Event::Cooldown { group, ticks } => {
                let (item, ticks) = (crate::plugin::content::cooldown_id(group), *ticks);
                self.c.send(cb::COOLDOWN, |b| {
                    b.str(&item);
                    b.var(ticks);
                });
            }
            Event::Impulse(v) => {
                let (id, v) = (self.id, *v);
                self.c.send(cb::ADD_ENTITY_MOTION, |b| {
                    b.var(id);
                    b.lp_vec3(v);
                });
            }
            Event::DebugSample(sample) => {
                self.c.send(cb::DEBUG_SAMPLE, |b| {
                    b.var(sample.len() as i32);
                    for v in sample {
                        b.i64_be(*v);
                    }
                    b.var(0); // TICK_TIME
                });
            }
            Event::DebugValue { of, what, value } => {
                let packet = match of {
                    DebugOf::Entity(_) => cb::DEBUG_ENTITY_VALUE,
                    DebugOf::Block(_) => cb::DEBUG_BLOCK_VALUE,
                    DebugOf::Chunk(..) => cb::DEBUG_CHUNK_VALUE,
                };
                self.c.send(packet, |b| {
                    match *of {
                        DebugOf::Entity(id) => b.var(id),
                        DebugOf::Block([x, y, z]) => b.block_pos(x, y, z),
                        DebugOf::Chunk(x, z) => b.i64_be((z as i64) << 32 | x as u32 as i64),
                    }
                    b.var(*what as i32);
                    b.bool(value.is_some());
                    b.extend_from_slice(value.as_deref().unwrap_or_default());
                });
            }
            Event::DebugEvent { what, value } => {
                self.c.send(cb::DEBUG_EVENT, |b| {
                    b.var(*what as i32);
                    b.extend_from_slice(value);
                });
            }
            Event::MountImpulse { id, push, vel: _ } => {
                self.c.send(cb::ADD_ENTITY_MOTION, |b| {
                    b.var(*id);
                    b.lp_vec3(*push);
                });
            }
            Event::MountVelocity { id, vel } => {
                self.c.send(cb::SET_ENTITY_MOTION, |b| {
                    b.var(*id);
                    b.lp_vec3(*vel);
                });
            }
            Event::Velocity(v) => {
                let (id, v) = (self.id, *v);
                self.c.send(cb::SET_ENTITY_MOTION, |b| {
                    b.var(id);
                    b.lp_vec3(v);
                });
            }
            Event::HurtTilt { yaw } => {
                let (id, yaw) = (self.id, *yaw);
                self.c.send(cb::HURT_ANIMATION, |b| {
                    b.var(id);
                    b.f32_be(yaw);
                });
            }
            Event::VehicleMove { pos, yaw, pitch, .. } => {
                // The client applies it to whatever it is steering.
                let (pos, yaw, pitch) = (*pos, *yaw, *pitch);
                self.c.send(cb::MOVE_VEHICLE, |b| {
                    b.f64_be(pos[0]);
                    b.f64_be(pos[1]);
                    b.f64_be(pos[2]);
                    b.f32_be(yaw);
                    b.f32_be(pitch);
                });
            }
            Event::Time(t) => self.send_time(t),
            Event::MobsShown(list) => {
                let last = crate::game::mob::track::last_riders(list.iter().filter(|m| !self.mobs.contains(&m.id)));
                for m in list {
                    if !self.mobs.insert(m.id) || self.stands_in(m) {
                        continue;
                    }
                    self.c.send(cb::ADD_ENTITY, |b| super::mobs::add_entity(b, m));
                    for (pid, body) in super::mobs::pairing(m, m.vehicle.is_some_and(|v| last.get(&v) == Some(&m.id))) {
                        self.c.send(pid, |b| b.extend_from_slice(&body));
                    }
                    if let Some(v) = m.vehicle.filter(|v| self.on_bodies.contains_key(v)) {
                        self.seats(v, &m.vehicle_passengers);
                    }
                }
                self.knows_mount();
            }
            Event::MobsWait(list) => self.let_wait(list),
            Event::MobsHidden(list) => {
                self.undress(list);
                let mut gone: Vec<i32> = list.iter().copied().filter(|id| self.mobs.remove(id)).collect();
                for id in &mut gone {
                    self.tune.throttle.forget(*id);
                    *id = self.bodies.take(*id);
                }
                if !gone.is_empty() {
                    self.c.send(cb::REMOVE_ENTITIES, |b| {
                        b.var(gone.len() as i32);
                        for id in &gone {
                            b.var(*id);
                        }
                    });
                }
            }
            Event::MobUpdates(list) => {
                self.send_away();
                let (full, threshold) = (self.tune.full_detail(), self.c.wr.threshold());
                let wire = list.wire.get_or_init(|| super::mobs::updates(list, threshold));
                let (mut run, mut shown) = (0..0, self.mobs.walk());
                let (now, mut first) = (std::time::Instant::now(), Vec::new());
                for (i, u) in list.iter().enumerate() {
                    if !shown(u.id()) {
                        continue;
                    }
                    if self.bodies.has(u.id()) {
                        let mut u = u.clone();
                        *u.id_mut() = self.bodies.of(u.id());
                        if let Some((pid, body)) = super::mobs::update(&u) {
                            self.c.wr.end_shared(wire, &mut run);
                            self.c.send(pid, |b| b.extend_from_slice(&body));
                        }
                        continue;
                    }
                    let passes = full || self.tune.passes(u, self.pos, now, &mut first);
                    for (pid, body) in first.drain(..).filter_map(|f| super::mobs::update(&f)) {
                        self.c.wr.end_shared(wire, &mut run);
                        self.c.send(pid, |b| b.extend_from_slice(&body));
                    }
                    match u {
                        crate::game::mob::track::MobUpdate::Unfelt { id, vel } if self.c.wr.older.is_some() => {
                            self.c.wr.end_shared(wire, &mut run);
                            self.c.send(cb::SET_ENTITY_MOTION, |b| super::mobs::motion(b, *id, *vel));
                        }
                        _ if passes => self.c.wr.shared(wire, i, &mut run),
                        _ => {}
                    }
                }
                self.c.wr.end_shared(wire, &mut run);
            }
            Event::SoundFrom { id, pos, java, volume, pitch, source } if *id != self.id && !self.entities.contains(id) && !self.mobs.contains(id) => {
                // (Vanilla's client is silent about whom it does not know: a horn from beyond its
                // view. What is about to appear is heard all the same.)
                if (pos[0] - self.pos.x).abs().max((pos[2] - self.pos.z).abs()) > self.view as f64 * 16.0 {
                    return;
                }
                self.event(&Event::MobSound { java, bedrock: "", pos: *pos, volume: *volume, pitch: *pitch, source: *source, entity: "", baby: false, block: 0 })
            }
            Event::SoundFrom { id, java, volume, pitch, source, .. } => self.c.send(cb::SOUND_ENTITY, |b| {
                sounds::put_sound(b, java);
                b.var(*source as i32);
                b.var(self.bodies.of(*id));
                b.f32_be(*volume);
                b.f32_be(*pitch);
                b.i64_be(fastrand::i64(..));
            }),
            Event::MobSound { java, pos, volume, pitch, source, .. } => {
                if !java.is_empty() {
                    let (pos, volume, pitch, source) = (*pos, *volume, *pitch, *source);
                    self.c.send(cb::SOUND, |b| {
                        sounds::put_sound(b, java);
                        b.var(source as i32);
                        b.i32_be((pos[0] * 8.0) as i32);
                        b.i32_be((pos[1] * 8.0) as i32);
                        b.i32_be((pos[2] * 8.0) as i32);
                        b.f32_be(volume);
                        b.f32_be(pitch);
                        b.i64_be(fastrand::i64(..));
                    });
                }
            }
            Event::Weather(w) => {
                if let Some(started) = w.started {
                    self.game_event(if started { 1 } else { 2 }, 0.0);
                }
                if let Some(r) = w.rain {
                    self.game_event(7, r);
                }
                if let Some(t) = w.thunder {
                    self.game_event(8, t);
                }
            }
            Event::GameMode { mode, lands } => {
                self.gamemode = *mode;
                self.flight.game_mode(*mode);
                self.flight.flying &= !lands;
                // (Not in a scene: that ends with this.)
                if self.scene.is_none() {
                    self.game_event(3, *mode as f32); // change game mode
                    self.abilities();
                }
            }
            Event::Experience { progress, level, total } => {
                let (p, l, t) = (*progress, *level, *total);
                self.c.send(cb::SET_EXPERIENCE, |b| {
                    b.f32_be(p);
                    b.var(l);
                    b.var(t);
                });
            }
            Event::UseFinished { .. } => self.entity_event(self.id, 9),
            // Bedrock's crumbs and crunch; Java clients get the eating sound as `Sound`.
            Event::Bite { .. } | Event::PlayerSound { .. } | Event::PlayerBlockSound { .. } | Event::ActorSound { .. } => {}
            Event::StackResponse { .. } => {} // Bedrock only
        }
    }
}

/// Vanilla `LegacyQueryHandler`: the answer to a pre-1.7 server list ping, if `first` (the
/// first bytes of a connection) is one. 0xFE alone is the oldest form (MOTD§online§max);
/// 0xFE 0x01 is 1.4 to 1.5, and 1.6 adds an `MC|PingHost` payload that must be well formed.
/// Anything else is a normal connection.
/// An empty reply means close without one (allowed-connection-ids is set and the ping
/// names none of them; pings before 1.6 name no address at all).
fn legacy_status(first: &[u8], motd: &str, online: usize, max: usize, allowed_ids: &str) -> Option<Vec<u8>> {
    fn legacy_string(b: &[u8], at: &mut usize) -> Option<String> {
        let chars = i16::from_be_bytes([*b.get(*at)?, *b.get(*at + 1)?]);
        let bytes = usize::try_from(chars).ok()? * 2;
        let raw = b.get(*at + 2..*at + 2 + bytes)?;
        *at += 2 + bytes;
        let units: Vec<u16> = raw.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&units))
    }
    let (&magic, rest) = first.split_first()?;
    if magic != 0xfe {
        return None;
    }
    let body = if rest.is_empty() {
        if !connection_allowed(allowed_ids, None) {
            return Some(Vec::new());
        }
        format!("{motd}\u{a7}{online}\u{a7}{max}")
    } else {
        if rest[0] != 1 {
            return None;
        }
        let mut query = None;
        if rest.len() > 1 {
            let mut at = 2;
            if rest[1] != 0xfa || legacy_string(rest, &mut at)? != "MC|PingHost" {
                return None;
            }
            let size = u16::from_be_bytes([*rest.get(at)?, *rest.get(at + 1)?]) as usize;
            at += 2;
            if rest.len() - at != size || *rest.get(at)? < 73 {
                return None;
            }
            at += 1;
            let host = legacy_string(rest, &mut at)?;
            let port = i32::from_be_bytes(rest.get(at..at + 4)?.try_into().ok()?);
            if port > 65535 {
                return None;
            }
            query = split_dialled(&host).1.map(str::to_string);
        }
        if !connection_allowed(allowed_ids, query.as_deref()) {
            return Some(Vec::new());
        }
        format!("\u{a7}1\0{}\0{}\0{motd}\0{online}\0{max}", 127, super::VERSION_NAME)
    };
    // The old disconnect packet: 0xFF, the length in UTF-16 units, the text in UTF-16BE.
    let units: Vec<u16> = body.encode_utf16().collect();
    let mut out = vec![0xff];
    out.extend_from_slice(&(units.len() as u16).to_be_bytes());
    for u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
    Some(out)
}

/// How much work a packet makes for the game, in steps or turns (`Pace`).
fn work(id: i32) -> f32 {
    match id {
        // These look through commands, recipes or statistics, or are told to everybody.
        sb::COMMAND_SUGGESTION | sb::PLACE_RECIPE | sb::CLIENT_COMMAND | sb::CLIENT_INFORMATION | sb::CHAT_SESSION_UPDATE | sb::CUSTOM_PAYLOAD => 20.0,
        sb::USE_ITEM_ON | sb::USE_ITEM | sb::PLAYER_ACTION | sb::ATTACK | sb::INTERACT | sb::CONTAINER_CLICK | sb::CONTAINER_BUTTON_CLICK => 4.0,
        _ => 1.0,
    }
}

/// `Mth.lerp(0.75, received, average)`: the new smoothed packets-per-second figure.
fn packet_average(received: u32, average: f32) -> f32 {
    received as f32 + 0.75 * (average - received as f32)
}

/// A player's chat session on the tab list (`RemoteChatSession.Data`): the key their
/// messages are signed with, or none (`ServerPlayer.getChatSession`: nor one that ran out).
fn put_chat_key(b: &mut Vec<u8>, key: Option<&signed::ChatKey>, now: i64) {
    let key = key.filter(|k| !k.expired(now));
    b.bool(key.is_some());
    if let Some(k) = key {
        k.write(b);
    }
}

/// A chat signature in a packet.
fn signature(r: &mut Reader) -> io::Result<signed::Signature> {
    let b = r.take(signed::SIGNATURE_BYTES)?;
    Ok(Arc::new(b.try_into().expect("as long as asked for")))
}

/// What a signed command packet has after the command: the signatures by argument name, and
/// when and after which messages it was sent (`content` stays empty: the server reads the
/// arguments from the command).
struct CommandSignatures {
    signatures: Vec<(String, signed::Signature)>,
    sent: signed::Body,
}

fn put_properties(b: &mut Vec<u8>, props: &[super::auth::Property]) {
    b.var(props.len() as i32);
    for p in props {
        b.str(&p.name);
        b.str(&p.value);
        b.bool(p.signature.is_some());
        if let Some(sig) = &p.signature {
            b.str(sig);
        }
    }
}

/// The packets of `ToGame::Ask`.
fn read_ask(id: i32, r: &mut Reader) -> io::Result<ClientAsk> {
    Ok(match id {
        // (`GameType.STREAM_CODEC`: anything unknown is survival; difficulties go round.)
        sb::CHANGE_GAME_MODE => ClientAsk::GameMode(u8::try_from(r.var()?).ok().filter(|g| *g < 4).unwrap_or(0)),
        sb::CHANGE_DIFFICULTY => ClientAsk::Difficulty(r.var()?.rem_euclid(4) as u8),
        sb::LOCK_DIFFICULTY => ClientAsk::LockDifficulty(r.bool()?),
        sb::SPECTATOR_ACTION => ClientAsk::Spectate(Some(r.var()?).filter(|n| *n != 0).map(|n| n.wrapping_sub(1))),
        sb::TELEPORT_TO_ENTITY => ClientAsk::TeleportTo(Uuid::from_slice(r.take(16)?).unwrap_or_default()),
        sb::ENTITY_TAG_QUERY => ClientAsk::EntityData { query: r.var()?, target: r.var()? },
        sb::BLOCK_ENTITY_TAG_QUERY => {
            let query = r.var()?;
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            ClientAsk::BlockData { query, pos: [x, y, z] }
        }
        _ => {
            let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
            let n = r.var()?;
            if !(0..=256).contains(&n) {
                return Err(bad("too many game rules"));
            }
            let mut list = Vec::new();
            for _ in 0..n {
                let rule = u16::try_from(r.var()?).ok().filter(|i| (*i as usize) < crate::game::rules::RULES.len()).ok_or_else(|| bad("no such game rule"))?;
                list.push((rule, r.str(64)?.to_string()));
            }
            ClientAsk::SetRules(list)
        }
    })
}

/// Vanilla's `LpVec3`: a small vector as three 15-bit fractions of a whole-number scale (one
/// zero byte for nothing at all).
pub(super) fn read_lp_vec3(r: &mut Reader) -> crate::net::buf::DResult<[f64; 3]> {
    let low = r.u8()? as u64;
    if low == 0 {
        return Ok([0.0; 3]);
    }
    let middle = r.u8()? as u64;
    let high = r.i32_be()? as u32 as u64;
    let bits = high << 16 | middle << 8 | low;
    let mut scale = low & 3;
    if low & 4 != 0 {
        scale |= (r.var()? as u32 as u64) << 2;
    }
    let part = |shift: u32| ((bits >> shift & 32767).min(32766) as f64 * 2.0 / 32766.0 - 1.0) * scale as f64;
    Ok([part(3), part(18), part(33)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Click points as a 26.4.1 client packs them (`LpVec3.write`): 1.7 up a stand, a point
    /// far enough out to need the long scale, and nothing.
    #[test]
    fn click_points_unpack() {
        let read = |bytes: &[u8]| {
            let mut r = Reader::new(bytes);
            let v = read_lp_vec3(&mut r).ok().unwrap();
            assert!(r.u8().is_err(), "every byte is used");
            v
        };
        let close = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 2e-4);
        assert_eq!(read(&[0]), [0.0; 3]);
        assert!(close(read(&[250, 255, 127, 255, 217, 149]), [0.0, 1.7, 0.0]));
        assert!(close(read(&[97, 102, 140, 203, 252, 197]), [-0.3, 0.9875, 0.1]));
        assert!(close(read(&[149, 25, 255, 252, 230, 102, 1]), [0.25, -0.5, 5.0]));
    }

    /// Only what is unlike the defaults at first, and what is another later (as vanilla 26.4.1).
    #[test]
    fn an_entitys_values_are_told_once() {
        let mut e = EntitySnapshot { id: 7, uuid: Uuid::nil(), pos: [0.0; 3], vel: [0.0; 3], no_gravity: false, held: false, on_fire: false, look: None, java: Default::default(), kind: EntityKind::Xp(0), fished: false };
        assert!(entity_values(&e, Since::Nothing).is_empty(), "an orb worth nothing");
        e.kind = EntityKind::Xp(3);
        assert_eq!(entity_values(&e, Since::Nothing), [8, 1, 3]);
        let was = e.clone();
        assert!(entity_values(&e, Since::Was(&was)).is_empty());
        e.kind = EntityKind::Xp(0);
        e.no_gravity = true;
        assert_eq!(entity_values(&e, Since::Was(&was)), [5, 8, 1, 8, 1, 0]);
        let mut named = e.clone();
        named.look = Some(Box::new(crate::game::EntityLook { silent: true, glowing: true, ..Default::default() }));
        assert_eq!(entity_values(&named, Since::Was(&e)), [0, 0, 0x40, 4, 8, 1]);
        assert_eq!(entity_values(&e, Since::Was(&named)), [0, 0, 0, 4, 8, 0], "and taken off again");
        named.kind = EntityKind::Item(crate::game::item::ItemStack::new(1, 5));
        assert_eq!(entity_values(&named, Since::Stack)[..2], [8, 7], "a stack alone");
        let state = data::blocks::registry().block("tnt").unwrap().default;
        let lit = |fuse, state| EntitySnapshot { kind: EntityKind::Tnt { fuse, state }, ..was.clone() };
        assert!(entity_values(&lit(80, state), Since::Nothing).is_empty());
        assert_eq!(entity_values(&lit(60, state), Since::Nothing), [8, 1, 60]);
        assert_eq!(entity_values(&lit(60, 1), Since::Was(&lit(60, state))), [9, 14, 1]);
    }

    /// Values compared with a vanilla 26.4.1 server (tools/config_bot.py).
    #[test]
    fn resource_pack_settings_follow_vanilla() {
        let mut cfg = Config::default();
        assert!(ResourcePack::from_config(&cfg).is_none());
        cfg.resource_pack = "https://example.com/pack.zip".into();
        cfg.resource_pack_prompt = r#"{"text":"Please accept","color":"red"}"#.into();
        cfg.require_resource_pack = true;
        let pack = ResourcePack::from_config(&cfg).unwrap();
        // `UUID.nameUUIDFromBytes(url)` when no id is set.
        assert_eq!(pack.id.to_string(), "50227fe1-89d1-393b-8884-7d487e29fa5a");
        assert!(pack.required && pack.prompt.is_some());
        // A prompt that is not JSON is dropped, a bad id drops the whole pack.
        cfg.resource_pack_prompt = "Please".into();
        cfg.resource_pack_id = "11111111-2222-3333-4444-555555555555".into();
        let pack = ResourcePack::from_config(&cfg).unwrap();
        assert_eq!(pack.id.to_string(), "11111111-2222-3333-4444-555555555555");
        assert!(pack.prompt.is_none());
        cfg.resource_pack_id = "nope".into();
        assert!(ResourcePack::from_config(&cfg).is_none());
    }

    #[test]
    fn legacy_pings_get_the_old_answers() {
        fn text(reply: &[u8]) -> String {
            assert_eq!(reply[0], 0xff);
            let units: Vec<u16> = reply[3..].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            assert_eq!(u16::from_be_bytes([reply[1], reply[2]]) as usize, units.len());
            String::from_utf16(&units).unwrap()
        }
        let ask = |b: &[u8]| legacy_status(b, "A Minecraft Server", 2, 20, "");
        assert_eq!(text(&ask(&[0xfe]).unwrap()), "A Minecraft Server\u{a7}2\u{a7}20");
        assert_eq!(text(&ask(&[0xfe, 1]).unwrap()), "\u{a7}1\x00127\x0026.4.1\x00A Minecraft Server\x002\x0020");
        // The 1.6 form: 0xFA, "MC|PingHost", the payload size, protocol 74, host, port.
        let utf16 = |s: &str| s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect::<Vec<u8>>();
        let mut ping = vec![0xfe, 1, 0xfa, 0, 11];
        ping.extend(utf16("MC|PingHost"));
        let mut payload = vec![74, 0, 9];
        payload.extend(utf16("localhost"));
        payload.extend(25565i32.to_be_bytes());
        ping.extend((payload.len() as u16).to_be_bytes());
        ping.extend(&payload);
        assert!(text(&ask(&ping).unwrap()).starts_with("\u{a7}1\x00127"));
        // A payload that is cut short, a modern handshake, or one that only starts like a
        // legacy ping is a normal connection.
        assert!(ask(&ping[..ping.len() - 1]).is_none());
        assert!(ask(&[0x10, 0x00, 0x8b, 0x06]).is_none());
        assert!(ask(&[0xfe, 0x01, 0x00, 0x8b, 0x06]).is_none());
        assert!(ask(&[0xfe, 0x02]).is_none());
    }

    #[test]
    fn allowed_connection_ids_need_an_id_in_the_address() {
        assert_eq!(split_dialled("play.example.com?_id=lobby&x=1"), ("play.example.com", Some("_id=lobby&x=1")));
        assert_eq!(split_dialled("localhost"), ("localhost", None));
        assert!(connection_allowed("", None));
        assert!(connection_allowed("lobby, survival", Some("_id=survival")));
        assert!(connection_allowed("a b", Some("_id=a+b")), "plus is a space");
        assert!(connection_allowed("a/b", Some("x=1&_id=a%2Fb")));
        assert!(connection_allowed("b", Some("_id=a&_id=b")), "the last one counts");
        assert!(!connection_allowed("lobby", None));
        assert!(!connection_allowed("lobby", Some("id=lobby")));
        assert!(!connection_allowed("lobby", Some("_id=lobby&bad=%G1")), "a property that doesn't decode");
        assert!(!connection_allowed(" ", Some("_id=")), "a blank list allows no one");
        // Legacy pings: before 1.6 they name no address, so they are closed unanswered.
        assert_eq!(legacy_status(&[0xfe, 1], "m", 0, 20, "lobby"), Some(Vec::new()));
        assert_eq!(legacy_status(&[0xfe], "m", 0, 20, "lobby"), Some(Vec::new()));
        let utf16 = |s: &str| s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect::<Vec<u8>>();
        let ping = |host: &str| {
            let mut ping = vec![0xfe, 1, 0xfa, 0, 11];
            ping.extend(utf16("MC|PingHost"));
            let mut payload = vec![74, 0, host.len() as u8];
            payload.extend(utf16(host));
            payload.extend(25565i32.to_be_bytes());
            ping.extend((payload.len() as u16).to_be_bytes());
            ping.extend(&payload);
            ping
        };
        assert_eq!(legacy_status(&ping("localhost"), "m", 0, 20, "lobby"), Some(Vec::new()));
        assert!(legacy_status(&ping("localhost?_id=lobby"), "m", 0, 20, "lobby").is_some_and(|r| !r.is_empty()));
    }

    #[test]
    fn rate_limit_average_is_smoothed_like_vanilla() {
        // A burst of 400 packets in one second reads as 100, then decays by a quarter.
        let a = packet_average(400, 0.0);
        assert_eq!(a, 100.0);
        assert_eq!(packet_average(0, a), 75.0);
        // A steady 20 a second creeps up towards 20 and never passes it.
        let mut avg = 0.0;
        for _ in 0..100 {
            avg = packet_average(20, avg);
        }
        assert!(avg > 19.99 && avg <= 20.0);
    }

    #[test]
    fn code_of_conduct_text_loses_colour_codes() {
        assert_eq!(strip_color("§cBe nice\nSecond §lline"), "Be nice\nSecond line");
    }
}
