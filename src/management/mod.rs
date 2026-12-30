//! The management server: vanilla's JSON-RPC 2.0 admin protocol over WebSocket
//! (`management-server-enabled`), the protocol of `net.minecraft.server.jsonrpc`.
//!
//! A client connects to `ws://host:port/` (or `wss://` with TLS) and proves it knows the
//! secret with `Authorization: Bearer <secret>`, or, from a browser, with the
//! `Sec-WebSocket-Protocol: minecraft-v1,<secret>` header and an allowed `Origin`. Requests
//! are JSON-RPC objects or batches; methods (`minecraft:allowlist/add` and the like) run on
//! the game thread (`Sim::management`). Notifications (players joining, operators added,
//! game rules changed...) go to every connection through [`Notifier`].
//!
//! Replies are written like vanilla's (Gson's `JsonElement.toString`, fields in codec order)
//! so a client sees the same bytes from Flint as from a vanilla server.

pub(crate) mod pkcs12;
pub mod schema;
mod tls;

use crate::game::GameHandle;
use crate::net::door::{Door, Ticket};
use serde_json::Value;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{broadcast, watch};

/// Vanilla's `HANDSHAKE_TIMEOUT_MILLIS`.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections that have not shown the secret (yet): from one address, and in all.
const DOOR_EACH: usize = 16;
const DOOR_ALL: usize = 128;
/// Netty's `HttpObjectAggregator` and `WebSocketFrameAggregator` limits.
const MAX_MESSAGE: usize = 65536;
/// `ServerActivityMonitor`: at most one activity notification per 30 seconds.
const ACTIVITY_EVERY: Duration = Duration::from_secs(30);

// ---------- notifications ----------

/// Sends notifications to every open management connection. Cheap to clone; does nothing
/// when the management server is off or nobody is connected.
#[derive(Clone, Default)]
pub struct Notifier(Option<Arc<Hub>>);

struct Hub {
    tx: broadcast::Sender<Arc<str>>,
    last_activity: parking_lot::Mutex<Option<Instant>>,
    /// `status-heartbeat-interval` in seconds (0: no heartbeat).
    heartbeat: watch::Sender<u32>,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Notifier(on)" } else { "Notifier(off)" })
    }
}

impl Notifier {
    /// No management server: notifications go nowhere.
    pub const OFF: Notifier = Notifier(None);

    /// A notifier for a running management server.
    pub fn new(heartbeat: u32) -> Notifier {
        let (tx, _) = broadcast::channel(4096);
        let (heartbeat, _) = watch::channel(heartbeat);
        Notifier(Some(Arc::new(Hub { tx, last_activity: parking_lot::Mutex::new(None), heartbeat })))
    }

    /// Someone is connected to hear notifications.
    pub fn listening(&self) -> bool {
        self.0.as_ref().is_some_and(|h| h.tx.receiver_count() > 0)
    }

    /// Send `minecraft:notification/<name>` with its one parameter (JSON text), made only
    /// when someone listens.
    pub fn send(&self, name: &str, param: impl FnOnce() -> String) {
        if self.listening() {
            self.post(name, Some(param()));
        }
    }

    /// Send a notification that has no parameter.
    pub fn send_bare(&self, name: &str) {
        if self.listening() {
            self.post(name, None);
        }
    }

    fn post(&self, name: &str, param: Option<String>) {
        let Some(h) = &self.0 else { return };
        let mut s = format!(r#"{{"jsonrpc":"2.0","method":"minecraft:notification/{name}""#);
        if let Some(p) = param {
            s.push_str(",\"params\":[");
            s.push_str(&p);
            s.push(']');
        }
        s.push('}');
        let _ = h.tx.send(Arc::from(s));
    }

    /// `ServerActivityMonitor.reportLoginActivity`: a player is logging in.
    pub fn login_activity(&self) {
        let Some(h) = &self.0 else { return };
        let now = Instant::now();
        let mut last = h.last_activity.lock();
        if last.is_none_or(|t| now.duration_since(t) >= ACTIVITY_EVERY) {
            *last = Some(now);
            drop(last);
            self.send_bare("server/activity");
        }
    }

    /// `status-heartbeat-interval`.
    pub fn heartbeat(&self) -> u32 {
        self.0.as_ref().map_or(0, |h| *h.heartbeat.borrow())
    }

    /// Change the heartbeat interval; false when there is no management server to beat
    /// (vanilla then keeps the old value).
    pub fn set_heartbeat(&self, secs: u32) -> bool {
        match &self.0 {
            Some(h) => {
                h.heartbeat.send_replace(secs);
                true
            }
            None => false,
        }
    }

    fn subscribe(&self) -> Option<broadcast::Receiver<Arc<str>>> {
        self.0.as_ref().map(|h| h.tx.subscribe())
    }
}

// ---------- JSON in vanilla's order ----------

/// A JSON string the way Gson's `JsonWriter` writes it (not HTML-safe).
pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\u{8}' => o.push_str("\\b"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\u{c}' => o.push_str("\\f"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A JSON object whose fields come out in the order they are added, like a codec writes
/// them.
pub struct Obj(String);

impl Default for Obj {
    fn default() -> Self {
        Obj::new()
    }
}

impl Obj {
    pub fn new() -> Obj {
        Obj(String::from("{"))
    }
    fn key(&mut self, k: &str) {
        if self.0.len() > 1 {
            self.0.push(',');
        }
        self.0.push_str(&quote(k));
        self.0.push(':');
    }
    /// A field holding JSON text.
    pub fn raw(mut self, k: &str, json: &str) -> Obj {
        self.key(k);
        self.0.push_str(json);
        self
    }
    pub fn str(self, k: &str, v: &str) -> Obj {
        let q = quote(v);
        self.raw(k, &q)
    }
    pub fn opt_str(self, k: &str, v: Option<&str>) -> Obj {
        match v {
            Some(v) => self.str(k, v),
            None => self,
        }
    }
    pub fn int(self, k: &str, v: i64) -> Obj {
        self.raw(k, &v.to_string())
    }
    pub fn bool(self, k: &str, v: bool) -> Obj {
        self.raw(k, if v { "true" } else { "false" })
    }
    pub fn done(mut self) -> String {
        self.0.push('}');
        self.0
    }
}

/// A JSON array of JSON texts.
pub fn array(items: impl IntoIterator<Item = String>) -> String {
    let mut s = String::from("[");
    for (i, it) in items.into_iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&it);
    }
    s.push(']');
    s
}

/// A player as the protocol shows one (`PlayerDto`).
pub fn player_json(id: uuid::Uuid, name: &str) -> String {
    Obj::new().str("id", &id.to_string()).str("name", name).done()
}

// ---------- errors ----------

/// What went wrong with a request (`JsonRPCErrors`), with vanilla's detail text.
#[derive(Debug, Clone, PartialEq)]
pub enum RpcError {
    Parse(String),
    InvalidRequest(Option<String>),
    MethodNotFound(String),
    InvalidParams(String),
    Internal(Option<String>),
}

impl RpcError {
    pub fn params(msg: impl Into<String>) -> RpcError {
        RpcError::InvalidParams(msg.into())
    }

    fn parts(&self) -> (i32, &'static str, Option<&str>) {
        match self {
            RpcError::Parse(d) => (-32700, "Parse error", Some(d)),
            RpcError::InvalidRequest(d) => (-32600, "Invalid Request", d.as_deref()),
            RpcError::MethodNotFound(d) => (-32601, "Method not found", Some(d)),
            RpcError::InvalidParams(d) => (-32602, "Invalid params", Some(d)),
            RpcError::Internal(d) => (-32603, "Internal error", d.as_deref()),
        }
    }

    /// The error reply (`JsonRPCUtils.createError`) for request id `id` (JSON text).
    pub fn reply(&self, id: &str) -> String {
        let (code, message, data) = self.parts();
        let mut e = Obj::new().int("code", code as i64).str("message", message);
        if let Some(d) = data.filter(|d| !d.trim().is_empty()) {
            e = e.str("data", d);
        }
        Obj::new().str("jsonrpc", "2.0").raw("id", id).raw("error", &e.done()).done()
    }
}

/// A method's answer: its result as JSON text.
pub type RpcResult = Result<String, RpcError>;

fn success(id: &str, result: &str) -> String {
    Obj::new().str("jsonrpc", "2.0").raw("id", id).raw("result", result).done()
}

/// Gson's `JsonElement.toString` for a parsed value (for ids echoed back and values quoted
/// in error texts). Object keys keep serde's order, which is sorted.
pub fn gson(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quote(s),
        Value::Array(a) => array(a.iter().map(gson)),
        Value::Object(o) => {
            let mut s = Obj::new();
            for (k, v) in o {
                s = s.raw(k, &gson(v));
            }
            s.done()
        }
    }
}

// ---------- the method table ----------

/// `Identifier.tryParse` for a method name: `namespace:path` with the default namespace
/// `minecraft`; None when either part has a character identifiers do not allow.
fn method_key(s: &str) -> Option<String> {
    let (ns, path) = match s.split_once(':') {
        Some((ns, path)) => (if ns.is_empty() { "minecraft" } else { ns }, path),
        None => ("minecraft", s),
    };
    let ns_ok = ns.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'));
    let path_ok = path.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/'));
    (ns_ok && path_ok).then(|| format!("{ns}:{path}"))
}

/// An incoming method (one with a result; notifications go out only).
fn incoming(key: &str) -> Option<&'static schema::Method> {
    schema::METHODS.iter().find(|m| m.name == key && m.result.is_some())
}

/// The `rpc.discover` document (`DiscoveryService.discover`).
pub fn discover() -> String {
    let methods = schema::METHODS.iter().map(|m| {
        let params = array(m.param.iter().map(|(name, schema)| Obj::new().str("name", name).raw("schema", schema).bool("required", true).done()));
        let mut o = Obj::new().str("name", m.name).str("description", m.description).raw("params", &params);
        if let Some((name, schema)) = m.result {
            o = o.raw("result", &Obj::new().str("name", name).raw("schema", schema).done());
        }
        o.done()
    });
    let mut schemas = Obj::new();
    for (name, schema) in schema::COMPONENTS {
        schemas = schemas.raw(name, schema);
    }
    Obj::new()
        .str("openrpc", "1.3.2")
        .raw("info", &Obj::new().str("title", "Minecraft Server JSON-RPC").str("version", "3.1.0").done())
        .raw("methods", &array(methods))
        .raw("components", &Obj::new().raw("schemas", &schemas.done()).done())
        .done()
}

// ---------- the server ----------

/// What the HTTP upgrade request must show (`AuthenticationHandler`).
struct Auth {
    secret: String,
    origins: Vec<String>,
}

/// Vanilla's `SecurityConfig.isValid`: 40 letters and digits.
pub fn valid_secret(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// `SecurityConfig.generateSecretKey`.
pub fn generate_secret() -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut key = [0u8; 40];
    // (A secret that can be guessed is worse than no server.)
    getrandom_fill(&mut key).expect("the system gives no random numbers");
    key.iter().map(|b| CHARS[*b as usize % CHARS.len()] as char).collect()
}

fn getrandom_fill(buf: &mut [u8]) -> Result<(), ()> {
    use ring::rand::SecureRandom;
    ring::rand::SystemRandom::new().fill(buf).map_err(|_| ())
}

/// Start listening (vanilla `JsonRpc.create`). The caller checked that the server is on and
/// its secret valid. Returns the address it listens on.
pub async fn listen(cfg: &crate::config::Config, game: GameHandle) -> io::Result<SocketAddr> {
    let host = cfg.management_server_host.clone();
    let bind = if host.contains(':') && !host.starts_with('[') { format!("[{host}]:{}", cfg.management_server_port) } else { format!("{host}:{}", cfg.management_server_port) };
    log::info!("Starting json RPC server on {host}:{}", cfg.management_server_port);
    let tls = if cfg.management_server_tls_enabled {
        match tls::acceptor(&cfg.management_server_tls_keystore, &cfg.management_server_tls_keystore_password) {
            Ok(a) => Some(a),
            Err(e) => {
                tls::print_instructions();
                return Err(io::Error::other(format!("Failed to configure TLS for the server management protocol: {e}")));
            }
        }
    } else {
        None
    };
    let listener = crate::upgrade::tcp_listener("management", &bind).await?;
    let addr = listener.local_addr()?;
    log::info!("Json-RPC Management connection listening on {host}:{}", addr.port());
    let auth = Arc::new(Auth { secret: cfg.management_server_secret.clone(), origins: cfg.management_server_allowed_origins.split(',').map(str::to_string).collect() });
    heartbeat(game.clone());
    let door = Door::new(DOOR_EACH, DOOR_ALL);
    tokio::spawn(async move {
        let mut gate = crate::upgrade::gate();
        let mut next_id = 0u32;
        loop {
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            let accepted = tokio::select! {
                r = listener.accept() => r,
                _ = gate.changed() => continue,
            };
            let Ok((sock, peer)) = accepted else {
                // (Out of file handles, say: it does not pass at once.)
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let Some(ticket) = door.ticket(peer.ip()) else { continue };
            let _ = sock.set_nodelay(true);
            next_id += 1;
            let (id, auth, game, tls) = (next_id, auth.clone(), game.clone(), tls.clone());
            tokio::spawn(async move {
                let r = match tls {
                    Some(t) => match tokio::time::timeout(HANDSHAKE_TIMEOUT, t.accept(sock)).await {
                        Ok(Ok(s)) => serve(s, peer, ticket, id, &auth, &game).await,
                        Ok(Err(e)) => Err(e),
                        Err(_) => Ok(()),
                    },
                    None => serve(sock, peer, ticket, id, &auth, &game).await,
                };
                if let Err(e) = r {
                    log::debug!("Management connection {peer}: {e}");
                }
            });
        }
    });
    Ok(addr)
}

/// The status heartbeat (`scheduleHeartbeat`): every `status-heartbeat-interval` seconds,
/// the server's status to every connection.
fn heartbeat(game: GameHandle) {
    let Some(hub) = game.control.notify().0.clone() else { return };
    let mut rx = hub.heartbeat.subscribe();
    tokio::spawn(async move {
        loop {
            let secs = *rx.borrow_and_update();
            if secs == 0 {
                if rx.changed().await.is_err() {
                    return;
                }
                continue;
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(secs as u64)) => {
                    let status = status_json(&game);
                    game.control.notify().send("server/status", || status);
                }
                r = rx.changed() => if r.is_err() { return },
            }
        }
    });
}

/// `ServerStateService.status`, from what the network side knows.
pub fn status_json(game: &GameHandle) -> String {
    let players: Vec<String> = game.listing.lock().iter().map(|l| player_json(l.uuid, &l.name)).collect();
    let mut o = Obj::new().bool("started", true);
    if !players.is_empty() {
        o = o.raw("players", &array(players));
    }
    o.raw("version", &Obj::new().str("name", crate::java::VERSION_NAME).int("protocol", crate::java::PROTOCOL as i64).done()).done()
}

/// The HTTP request that opens a connection.
struct Request {
    path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Read the request head (up to the blank line); what follows it stays in `rest`.
async fn read_head<S: AsyncRead + Unpin>(s: &mut S, rest: &mut Vec<u8>) -> io::Result<Option<Request>> {
    let mut buf = Vec::with_capacity(1024);
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            rest.extend_from_slice(&buf[end + 4..]);
            let text = String::from_utf8_lossy(&buf[..end]).into_owned();
            let mut lines = text.split("\r\n");
            let first = lines.next().unwrap_or("");
            let mut parts = first.split(' ');
            let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            if method != "GET" {
                return Ok(None);
            }
            let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
            return Ok(Some(Request { path: path.to_string(), headers }));
        }
        if buf.len() > 8192 {
            return Ok(None);
        }
        let mut chunk = [0u8; 2048];
        let n = s.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// `AuthenticationHandler.performSecurityChecks`: Ok(true) when the secret came in the
/// WebSocket protocol header (the reply then names the protocol).
fn check(req: &Request, auth: &Auth) -> Result<bool, &'static str> {
    let valid = |k: &str| !k.is_empty() && constant_eq(k.as_bytes(), auth.secret.as_bytes());
    if let Some(token) = req.header("Authorization").and_then(|h| h.strip_prefix("Bearer ")) {
        return if valid(token.trim()) { Ok(false) } else { Err("Invalid API key") };
    }
    if let Some(token) = req.header("Sec-WebSocket-Protocol").and_then(|h| h.strip_prefix("minecraft-v1,")) {
        let origin = req.header("Origin").unwrap_or("");
        if origin.is_empty() || !auth.origins.iter().any(|o| o == origin) {
            return Err("Origin Not Allowed");
        }
        return if valid(token.trim()) { Ok(true) } else { Err("Invalid API key") };
    }
    Err("Missing API key")
}

/// `MessageDigest.isEqual`: compares in time that does not depend on where they differ.
fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `ticket`: its place among those that have not shown the secret.
async fn serve<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, peer: SocketAddr, ticket: Ticket, id: u32, auth: &Auth, game: &GameHandle) -> io::Result<()> {
    let mut rest = Vec::new();
    let Ok(head) = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_head(&mut s, &mut rest)).await else { return Ok(()) };
    let Some(req) = head? else { return Ok(()) };
    let in_protocol = match check(&req, auth) {
        Ok(p) => p,
        Err(reason) => {
            log::debug!("Authentication rejected for connection with ip {}: {reason}", peer.ip());
            let body = format!(r#"{{"error":"Unauthorized","message":"{reason}"}}"#);
            let reply = format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            s.write_all(reply.as_bytes()).await?;
            return s.shutdown().await;
        }
    };
    drop(ticket);
    let upgrade = req.header("Upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    let key = req.header("Sec-WebSocket-Key").map(str::to_string);
    let path = req.path.split('?').next().unwrap_or("");
    let (true, Some(key), "/") = (upgrade, key, path) else {
        let body = "not a WebSocket handshake request: missing upgrade";
        let reply = format!("HTTP/1.1 400 Bad Request\r\ncontent-length: {}\r\n\r\n{body}", body.len());
        s.write_all(reply.as_bytes()).await?;
        return s.shutdown().await;
    };
    let accept = {
        use base64::Engine;
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        h.update(key.as_bytes());
        h.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
        base64::engine::general_purpose::STANDARD.encode(h.finalize())
    };
    let mut reply = format!("HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: upgrade\r\nsec-websocket-accept: {accept}\r\n");
    if in_protocol {
        reply.push_str("sec-websocket-protocol: minecraft-v1\r\n");
    }
    reply.push_str("\r\n");
    s.write_all(reply.as_bytes()).await?;
    let Some(mut notes) = game.control.notify().subscribe() else { return Ok(()) };
    log::info!("RPC Connection #{id}: Management connection opened for /{peer}");
    let r = connection(&mut s, rest, &mut notes, id, game).await;
    log::info!("RPC Connection #{id}: Management connection closed for /{peer}");
    r
}

/// One WebSocket frame from the client.
struct Frame {
    fin: bool,
    op: u8,
    data: Vec<u8>,
}

/// Read one frame; None when the client sent something a WebSocket server must refuse.
async fn read_frame<S: AsyncRead + Unpin>(s: &mut S, buf: &mut Vec<u8>) -> io::Result<Option<Frame>> {
    async fn need<S: AsyncRead + Unpin>(s: &mut S, buf: &mut Vec<u8>, n: usize) -> io::Result<()> {
        while buf.len() < n {
            let mut chunk = [0u8; 8192];
            let got = s.read(&mut chunk).await?;
            if got == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            buf.extend_from_slice(&chunk[..got]);
        }
        Ok(())
    }
    need(s, buf, 2).await?;
    let (b0, b1) = (buf[0], buf[1]);
    let masked = b1 & 0x80 != 0;
    let mut len = (b1 & 0x7f) as usize;
    let mut at = 2;
    if len == 126 {
        need(s, buf, 4).await?;
        len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        at = 4;
    } else if len == 127 {
        need(s, buf, 10).await?;
        len = u64::from_be_bytes(buf[2..10].try_into().unwrap()).min(usize::MAX as u64) as usize;
        at = 10;
    }
    // Client frames are masked, and at most 64 KiB (netty's maxFramePayloadLength).
    if !masked || len > MAX_MESSAGE || b0 & 0x70 != 0 {
        return Ok(None);
    }
    need(s, buf, at + 4 + len).await?;
    let mask = [buf[at], buf[at + 1], buf[at + 2], buf[at + 3]];
    let data: Vec<u8> = buf[at + 4..at + 4 + len].iter().enumerate().map(|(i, b)| b ^ mask[i & 3]).collect();
    buf.drain(..at + 4 + len);
    Ok(Some(Frame { fin: b0 & 0x80 != 0, op: b0 & 0x0f, data }))
}

async fn write_frame<S: AsyncWrite + Unpin>(s: &mut S, op: u8, data: &[u8]) -> io::Result<()> {
    let mut f = Vec::with_capacity(data.len() + 10);
    f.push(0x80 | op);
    match data.len() {
        n if n < 126 => f.push(n as u8),
        n if n < 65536 => {
            f.push(126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(data);
    s.write_all(&f).await?;
    s.flush().await
}

/// What the read side has for the connection loop.
enum Incoming {
    Text(String),
    Note(Arc<str>),
    Closed,
}

async fn connection<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, mut buf: Vec<u8>, notes: &mut broadcast::Receiver<Arc<str>>, id: u32, game: &GameHandle) -> io::Result<()> {
    let mut message: Option<(u8, Vec<u8>)> = None;
    loop {
        let next = tokio::select! {
            // Notifications wait while a request is answered, so a reply comes before the
            // notifications its method caused (as vanilla's event loop writes them).
            n = notes.recv() => match n {
                Ok(n) => Incoming::Note(n),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => Incoming::Closed,
            },
            f = read_frame(s, &mut buf) => match f? {
                None => {
                    let _ = write_frame(s, 0x8, &1002u16.to_be_bytes()).await;
                    Incoming::Closed
                }
                Some(f) => match f.op {
                    0x8 => {
                        let _ = write_frame(s, 0x8, &f.data[..f.data.len().min(2)]).await;
                        Incoming::Closed
                    }
                    0x9 => {
                        write_frame(s, 0xA, &f.data).await?;
                        continue;
                    }
                    0xA => continue,
                    op @ (0x1 | 0x2) if message.is_none() => {
                        if f.fin {
                            if op == 0x2 {
                                continue;
                            }
                            match String::from_utf8(f.data) {
                                Ok(t) => Incoming::Text(t),
                                Err(_) => Incoming::Closed,
                            }
                        } else {
                            message = Some((op, f.data));
                            continue;
                        }
                    }
                    0x0 if message.is_some() => {
                        let (op, mut data) = message.take().unwrap();
                        if data.len() + f.data.len() > MAX_MESSAGE {
                            let _ = write_frame(s, 0x8, &1009u16.to_be_bytes()).await;
                            return Ok(());
                        }
                        data.extend_from_slice(&f.data);
                        if !f.fin {
                            message = Some((op, data));
                            continue;
                        }
                        if op == 0x2 {
                            continue;
                        }
                        match String::from_utf8(data) {
                            Ok(t) => Incoming::Text(t),
                            Err(_) => Incoming::Closed,
                        }
                    }
                    _ => {
                        let _ = write_frame(s, 0x8, &1002u16.to_be_bytes()).await;
                        Incoming::Closed
                    }
                },
            },
        };
        match next {
            Incoming::Closed => return Ok(()),
            Incoming::Note(n) => write_frame(s, 0x1, n.as_bytes()).await?,
            Incoming::Text(t) => match handle_text(&t, id, game).await {
                Some(Ok(reply)) => write_frame(s, 0x1, reply.as_bytes()).await?,
                Some(Err(())) => return Ok(()),
                None => {}
            },
        }
    }
}

/// `Connection.channelRead0`: a message's reply, if any; Err when the connection must close
/// (a batch holding something that is not an object).
async fn handle_text(text: &str, conn: u32, game: &GameHandle) -> Option<Result<String, ()>> {
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return Some(Ok(RpcError::Parse(format!("com.google.gson.JsonSyntaxException: {e}")).reply("null"))),
    };
    match v {
        Value::Object(o) => handle_object(&o, conn, game).await.map(Ok),
        Value::Array(items) => {
            let mut out = Vec::new();
            for it in &items {
                let Value::Object(o) = it else { return Some(Err(())) };
                if let Some(r) = handle_object(o, conn, game).await {
                    out.push(r);
                }
            }
            Some(Ok(array(out)))
        }
        _ => Some(Ok(RpcError::InvalidRequest(None).reply("null"))),
    }
}

/// `Connection.handleJsonObject`.
async fn handle_object(o: &serde_json::Map<String, Value>, conn: u32, game: &GameHandle) -> Option<String> {
    let internal = || Some(RpcError::Internal(Some("Unknown error handling request - check server logs for stack trace".into())).reply("null"));
    let id = o.get("id");
    // `GsonHelper.getAsString`: any primitive reads as text; anything else is an error.
    let method = match o.get("method") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        Some(_) => return internal(),
    };
    let result = o.get("result");
    let params = o.get("params");
    let error = match o.get("error") {
        None => None,
        Some(Value::Object(e)) => Some(e),
        Some(_) => return internal(),
    };
    match (&method, result, error) {
        (Some(method), None, None) => {
            if let Some(id) = id {
                if !(id.is_null() || id.is_number() || id.is_string()) {
                    return Some(RpcError::InvalidRequest(Some("Invalid request id - only String, Number and NULL supported".into())).reply("null"));
                }
            }
            let r = dispatch(method, params, conn, game).await;
            let id = gson(id?);
            Some(match r {
                Ok(result) => success(&id, &result),
                Err(e) => e.reply(&id),
            })
        }
        (None, Some(result), None) if id.is_some() => {
            log::warn!("Received unknown response (id: {}): {}", gson(id.unwrap()), gson(result));
            None
        }
        (None, None, Some(e)) => {
            log::error!("Received error (id: {}): {}", id.map(gson).unwrap_or_else(|| "null".into()), gson(&Value::Object(e.clone())));
            None
        }
        _ => Some(RpcError::InvalidRequest(None).reply(&id.map(gson).unwrap_or_else(|| "null".into()))),
    }
}

/// `Connection.dispatchIncomingRequest` with `IncomingRpcMethod.apply`'s parameter rules.
async fn dispatch(method: &str, params: Option<&Value>, conn: u32, game: &GameHandle) -> RpcResult {
    let Some(key) = method_key(method) else { return Err(RpcError::InvalidRequest(Some(format!("Failed to parse method value: {method}")))) };
    let (param_name, name) = if key == "minecraft:rpc.discover" {
        (None, "rpc.discover")
    } else {
        match incoming(&key) {
            Some(m) => (m.param.map(|p| p.0), m.name),
            None => return Err(RpcError::MethodNotFound(format!("Method not found: {method}"))),
        }
    };
    let param = match (param_name, params) {
        (None, None) => None,
        (None, Some(Value::Array(a))) if a.is_empty() => None,
        (None, Some(_)) => return Err(RpcError::params("Expected no params, or an empty array")),
        (Some(name), Some(Value::Object(o))) => match o.get(name) {
            Some(v) => Some(v.clone()),
            None => return Err(RpcError::params(format!("Params passed by-name, but expected param [{name}] does not exist"))),
        },
        (Some(_), Some(Value::Array(a))) if a.len() == 1 => Some(a[0].clone()),
        (Some(_), Some(Value::Array(_))) => return Err(RpcError::params("Expected exactly one element in the params array")),
        (Some(_), _) => return Err(RpcError::params("Expected params as array or named")),
    };
    if name == "rpc.discover" {
        return Ok(discover());
    }
    game.management(name.strip_prefix("minecraft:").unwrap_or(name), param, conn).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_names_parse_like_identifiers() {
        assert_eq!(method_key("players").as_deref(), Some("minecraft:players"));
        assert_eq!(method_key("rpc.discover").as_deref(), Some("minecraft:rpc.discover"));
        assert_eq!(method_key("minecraft:allowlist/add").as_deref(), Some("minecraft:allowlist/add"));
        assert_eq!(method_key("nope:bad method"), None);
        assert_eq!(method_key("Players"), None);
        assert!(incoming("minecraft:allowlist/add").is_some());
        assert!(incoming("minecraft:notification/players/joined").is_none(), "notifications only go out");
    }

    #[test]
    fn replies_are_written_like_gson() {
        assert_eq!(RpcError::MethodNotFound("Method not found: minecraft:nope".into()).reply("2"), r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"Method not found","data":"Method not found: minecraft:nope"}}"#);
        assert_eq!(RpcError::InvalidRequest(None).reply("null"), r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid Request"}}"#);
        assert_eq!(quote("don't <b>\u{2028}\u{1}"), "\"don't <b>\\u2028\\u0001\"");
        assert_eq!(success("\"a\"", "[]"), r#"{"jsonrpc":"2.0","id":"a","result":[]}"#);
    }

    /// The document lists every method once, with the components in Java `HashMap` order.
    #[test]
    fn discovery_document() {
        let doc: Value = serde_json::from_str(&discover()).expect("valid JSON");
        assert_eq!(doc["methods"].as_array().map(Vec::len), Some(schema::METHODS.len()));
        let mut names: Vec<String> = schema::COMPONENTS.iter().map(|c| c.0.to_string()).collect();
        let listed = names.clone();
        crate::nbt::java_set_order(&mut names);
        assert_eq!(names, listed, "components in the order a Java HashMap gives them");
        assert!(discover().starts_with(r##"{"openrpc":"1.3.2","info":{"title":"Minecraft Server JSON-RPC","version":"3.1.0"},"methods":[{"name":"minecraft:allowlist","description":"Get the allowlist","params":[],"result":{"name":"allowlist","schema":{"type":"array","items":{"$ref":"#/components/schemas/player"}}}}"##));
    }

    #[test]
    fn secrets() {
        assert!(valid_secret("abcdefghijABCDEFGHIJ0123456789abcdefghij"));
        assert!(!valid_secret("abcdefghij"));
        assert!(!valid_secret("abcdefghijABCDEFGHIJ0123456789abcdefghi!"));
        let s = generate_secret();
        assert!(valid_secret(&s), "{s}");
    }
}
