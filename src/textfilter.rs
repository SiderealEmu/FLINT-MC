//! The chat filter service (vanilla's text-filtering-config): what players write in chat, on
//! signs and in books goes to an outside service first, which says which characters players who
//! have text filtering on (a setting of Microsoft accounts) should not see. Both kinds of service
//! vanilla knows are here: `LegacyTextFilter` (text-filtering-version 0) and
//! `PlayerSafetyServiceTextFilter` (1). What becomes of the answers is in game/sim/textfilter.rs.

mod sign_in;

use crate::management::Obj;
use crate::text::Text;
use base64::Engine;
use parking_lot::{Condvar, Mutex};
use serde_json::{Map, Value};
use sign_in::SignIn;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use uuid::Uuid;

/// Which characters of a text the filter took out (`FilterMask`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Mask {
    #[default]
    Pass,
    /// The whole text is not to be shown.
    Full,
    /// A bit per UTF-16 unit, as Java's `BitSet` writes them (`toByteArray`).
    Partial(Box<[u8]>),
}

impl Mask {
    /// These units of a text of `len` units are out.
    fn of(units: &[i64], len: usize) -> Mask {
        let mut bits = vec![0u8; len.div_ceil(8)];
        for &i in units.iter().filter(|&&i| (0..len as i64).contains(&i)) {
            bits[i as usize / 8] |= 1 << (i % 8);
        }
        while bits.last() == Some(&0) {
            bits.pop();
        }
        Mask::Partial(bits.into())
    }

    pub fn is_pass(&self) -> bool {
        *self == Mask::Pass
    }

    /// The text with `#` for what is out; None when nothing of it may be shown (`apply`).
    pub fn apply(&self, text: &str) -> Option<String> {
        match self {
            Mask::Pass => Some(text.to_string()),
            Mask::Full => None,
            Mask::Partial(bits) => {
                let units: Vec<u16> = text.encode_utf16().enumerate().map(|(i, u)| if is_set(bits, i) { b'#' as u16 } else { u }).collect();
                Some(String::from_utf16_lossy(&units))
            }
        }
    }

    /// `FilteredText.filteredOrEmpty`.
    pub fn or_empty(&self, text: &str) -> String {
        self.apply(text).unwrap_or_default()
    }

    /// The text as the client shows it, the `#` grey and explained (`applyWithFormatting`).
    pub fn formatted(&self, text: &str) -> Option<Text> {
        let Mask::Partial(bits) = self else { return self.apply(text).map(Text::plain) };
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = Text::empty();
        let mut at = 0;
        while at < units.len() {
            let hidden = is_set(bits, at);
            let end = (at..units.len()).find(|&i| is_set(bits, i) != hidden).unwrap_or(units.len());
            out = out.append(if hidden { Text::plain("#".repeat(end - at)).color("dark_gray").hover(Text::key("chat.filtered")) } else { Text::plain(String::from_utf16_lossy(&units[at..end])) });
            at = end;
        }
        Some(out)
    }
}

fn is_set(bits: &[u8], i: usize) -> bool {
    bits.get(i / 8).is_some_and(|b| b >> (i % 8) & 1 != 0)
}

/// Whose words they are.
#[derive(Clone, Debug)]
pub struct Writer {
    pub uuid: Uuid,
    pub name: Arc<str>,
}

enum Work {
    Check { ticket: u64, texts: Vec<String> },
    Join,
    Leave,
}

/// The requests that wait. One player's are made one after the other, different players' at the
/// same time, on as many threads as `maxConcurrentRequests` allows.
#[derive(Default)]
struct Queue {
    /// The players with requests waiting or under way.
    work: HashMap<Uuid, VecDeque<(Writer, Work)>>,
    /// Whose turn it is next.
    ready: VecDeque<Uuid>,
    threads: usize,
    idle: usize,
}

enum Kind {
    Legacy {
        rule: i64,
        /// The body for "v1/chat"; other endpoints get a newer one.
        old_body: bool,
        join: String,
        leave: String,
        authorization: String,
    },
    Safety {
        /// Events that hide the whole text.
        full: Vec<String>,
        sign_in: SignIn,
    },
}

type Answer = Box<dyn Fn(u64, Vec<Mask>) + Send + Sync>;

pub struct TextFilter {
    kind: Kind,
    chat: String,
    server: String,
    room: String,
    /// So many characters taken out hide the whole text; 0: when all are, -1: never.
    hashes_to_drop: i64,
    max_requests: usize,
    agent: ureq::Agent,
    queue: Mutex<Queue>,
    more: Condvar,
    answer: OnceLock<Answer>,
}

impl std::fmt::Debug for TextFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextFilter").field("chat", &self.chat).finish_non_exhaustive()
    }
}

impl TextFilter {
    /// `ServerTextFilter.createFromConfig`: None without a config.
    pub fn from_config(config: &str, version: i32) -> Result<Option<Arc<TextFilter>>, String> {
        if config.trim().is_empty() {
            return Ok(None);
        }
        if !(0..=1).contains(&version) {
            return Err("unsupported text_filtering_version".into());
        }
        let json: Value = serde_json::from_str(config).map_err(|e| format!("text_filtering_config is not JSON: {e}"))?;
        let c = json.as_object().ok_or("text_filtering_config is not a JSON object")?;
        let server = text(c, "serverId", Some(""))?;
        let room = text(c, "roomId", Some("Java:Chat"))?;
        let hashes_to_drop = int(c, "hashesToDrop", -1)?;
        let max_requests = usize::try_from(int(c, "maxConcurrentRequests", 7)?).ok().filter(|&n| n > 0).ok_or("maxConcurrentRequests has to be more than 0")?;
        let host = text(c, "apiServer", None)?;
        let (kind, chat, read_timeout) = if version == 0 {
            let key = text(c, "apiKey", None)?;
            if key.is_empty() {
                return Err("Missing API key".into());
            }
            let none = Map::new();
            let endpoints = object(c, "endpoints")?.unwrap_or(&none);
            let chat = text(endpoints, "chat", Some("v1/chat"))?;
            let url = |path: &str| resolve(&host, &format!("/{path}"));
            let kind = Kind::Legacy {
                rule: int(c, "ruleId", 1)?,
                old_body: chat == "v1/chat",
                join: url(&text(endpoints, "join", Some("v1/join"))?)?,
                leave: url(&text(endpoints, "leave", Some("v1/leave"))?)?,
                authorization: format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(&key)),
            };
            (kind, url(&chat)?, 2000)
        } else {
            let chat = resolve(&host, &text(c, "apiPath", None)?)?;
            let full = array(c, "fullyFilteredEvents")?.ok_or("Missing fullyFilteredEvents")?;
            let full = full.iter().map(|v| primitive(v).ok_or_else(|| "fullyFilteredEvents has to hold strings".to_string())).collect::<Result<_, _>>()?;
            let timeout = int(c, "connectionReadTimeoutMs", 2000)?;
            let sign_in = SignIn::new(
                text(c, "tenantId", None)?,
                text(c, "applicationId", None)?,
                text(c, "scope", None)?,
                &text(c, "certificatePath", None)?,
                &text(c, "certificatePassword", Some(""))?,
            )?;
            (Kind::Safety { full, sign_in }, chat, timeout)
        };
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for these requests
        let _ = rustls::crypto::ring::default_provider().install_default();
        let read = Some(Duration::from_millis(read_timeout.max(0) as u64)).filter(|t| !t.is_zero());
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(read)
            .timeout_recv_body(read)
            .http_status_as_error(false)
            .user_agent(format!("Minecraft server{}", crate::java::VERSION_NAME))
            .build()
            .into();
        Ok(Some(Arc::new(TextFilter { kind, chat, server, room, hashes_to_drop, max_requests, agent, queue: Default::default(), more: Condvar::new(), answer: OnceLock::new() })))
    }

    /// Who hears the answers: the ticket of the request and a mask for each of its texts.
    pub fn answers_to(&self, f: impl Fn(u64, Vec<Mask>) + Send + Sync + 'static) {
        let _ = self.answer.set(Box::new(f));
    }

    /// Ask about texts someone wrote.
    pub fn check(self: &Arc<Self>, who: Writer, ticket: u64, texts: Vec<String>) {
        self.submit(who, Work::Check { ticket, texts });
    }

    /// Only the legacy service is told who comes and goes.
    pub fn joined(self: &Arc<Self>, who: Writer) {
        if matches!(self.kind, Kind::Legacy { .. }) {
            self.submit(who, Work::Join);
        }
    }

    pub fn left(self: &Arc<Self>, who: Writer) {
        if matches!(self.kind, Kind::Legacy { .. }) {
            self.submit(who, Work::Leave);
        }
    }

    fn submit(self: &Arc<Self>, who: Writer, work: Work) {
        let mut q = self.queue.lock();
        let uuid = who.uuid;
        if let Some(list) = q.work.get_mut(&uuid) {
            list.push_back((who, work));
            return;
        }
        q.work.insert(uuid, [(who, work)].into());
        q.ready.push_back(uuid);
        if q.ready.len() > q.idle && q.threads < self.max_requests {
            q.threads += 1;
            let (me, n) = (self.clone(), q.threads);
            if let Err(e) = std::thread::Builder::new().name(format!("chat-filter-{n}")).spawn(move || me.worker()) {
                q.threads -= 1;
                log::warn!("Cannot start a thread for the chat filter: {e}");
            }
        }
        self.more.notify_one();
    }

    fn worker(&self) {
        let mut q = self.queue.lock();
        loop {
            let Some(uuid) = q.ready.pop_front() else {
                q.idle += 1;
                self.more.wait(&mut q);
                q.idle -= 1;
                continue;
            };
            let Some((who, work)) = q.work.get_mut(&uuid).and_then(VecDeque::pop_front) else {
                q.work.remove(&uuid);
                continue;
            };
            drop(q);
            self.handle(&who, work);
            q = self.queue.lock();
            if q.work.get(&uuid).is_some_and(|l| !l.is_empty()) {
                q.ready.push_back(uuid);
            } else {
                q.work.remove(&uuid);
            }
        }
    }

    fn handle(&self, who: &Writer, work: Work) {
        match work {
            Work::Check { ticket, texts } => {
                let masks = texts.iter().map(|t| self.ask(who, t)).collect();
                if let Some(f) = self.answer.get() {
                    f(ticket, masks);
                }
            }
            Work::Join | Work::Leave => {
                let Kind::Legacy { join, leave, .. } = &self.kind else { return };
                let url = if matches!(work, Work::Join) { join } else { leave };
                let body = Obj::new().str("server", &self.server).str("room", &self.room).str("user_id", &who.uuid.to_string()).str("user_display_name", &who.name).done();
                if let Err(e) = self.post(url, body) {
                    log::warn!("Failed to send join/leave packet to {url} for player {}: {e}", who.name);
                }
            }
        }
    }

    /// `requestMessageProcessing`: a text the service gives no clear word on is hidden.
    fn ask(&self, who: &Writer, text: &str) -> Mask {
        if text.is_empty() {
            return Mask::Pass;
        }
        let answer = self.post(&self.chat, self.body(who, text)).and_then(|r| {
            let r = r.unwrap_or_else(|| "{}".into());
            let r: Value = serde_json::from_str(&r).map_err(|e| e.to_string())?;
            self.read(text, r.as_object().ok_or("the answer is not a JSON object")?)
        });
        answer.unwrap_or_else(|e| {
            log::warn!("Failed to validate message '{text}': {e}");
            Mask::Full
        })
    }

    fn body(&self, who: &Writer, text: &str) -> String {
        let uuid = who.uuid.to_string();
        match &self.kind {
            Kind::Legacy { rule, old_body: true, .. } => Obj::new()
                .int("rule", *rule)
                .str("server", &self.server)
                .str("room", &self.room)
                .str("player", &uuid)
                .str("player_display_name", &who.name)
                .str("text", text)
                .str("language", "*"),
            Kind::Legacy { rule, .. } => Obj::new()
                .str("rule_id", &rule.to_string())
                .str("category", &self.server)
                .str("subcategory", &self.room)
                .str("user_id", &uuid)
                .str("user_display_name", &who.name)
                .str("text", text)
                .str("language", "*"),
            Kind::Safety { .. } => Obj::new()
                .str("userId", &uuid)
                .str("userDisplayName", &who.name)
                .str("server", &self.server)
                .str("room", &self.room)
                .str("area", "JavaChatRealms")
                .str("data", text)
                .str("language", "*"),
        }
        .done()
    }

    /// `filterText`: what the service answered about a text.
    fn read(&self, text: &str, answer: &Map<String, Value>) -> Result<Mask, String> {
        match &self.kind {
            Kind::Legacy { .. } => {
                if flag(answer, "response", false)? {
                    return Ok(Mask::Pass);
                }
                if !answer.contains_key("hashed") {
                    return Ok(Mask::Full);
                }
                self::text(answer, "hashed", None)?;
                self.mask(text, array(answer, "hashes")?.ok_or("Missing hashes")?)
            }
            Kind::Safety { full, .. } => {
                let Some(result) = object(answer, "result")? else { return Ok(Mask::Full) };
                if !flag(result, "filtered", true)? {
                    return Ok(Mask::Pass);
                }
                for e in array(result, "events")?.unwrap_or(&[]) {
                    let id = self::text(e.as_object().ok_or("an event is not an object")?, "id", Some(""))?;
                    if full.contains(&id) {
                        return Ok(Mask::Full);
                    }
                }
                self.mask(text, array(result, "redactedTextIndex")?.unwrap_or(&[]))
            }
        }
    }

    /// `parseMask`: the places of the characters that are out.
    fn mask(&self, text: &str, removed: &[Value]) -> Result<Mask, String> {
        let len = text.encode_utf16().count();
        let n = removed.len();
        if n == 0 {
            return Ok(Mask::Pass);
        }
        let drop = match self.hashes_to_drop {
            -1 => false,
            0 => n == len,
            most => n as i64 >= most,
        };
        if drop {
            return Ok(Mask::Full);
        }
        // (Gson reads whole numbers out of texts and fractions as well.)
        let place = |v: &Value| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str()?.parse().ok()).filter(|i| *i >= 0);
        let units: Option<Vec<i64>> = removed.iter().map(place).collect();
        Ok(Mask::of(&units.ok_or("a removed character has no place")?, len))
    }

    /// The body of the answer (None for "no content"). Blocking.
    fn post(&self, url: &str, body: String) -> Result<Option<String>, String> {
        let authorization = match &self.kind {
            Kind::Legacy { authorization, .. } => authorization.clone(),
            Kind::Safety { sign_in, .. } => format!("Bearer {}", sign_in.token(&self.agent)?),
        };
        let mut r = self
            .agent
            .post(url)
            .header("Content-Type", "application/json; charset=utf-8")
            .header("Accept", "application/json")
            .header("Authorization", authorization)
            .send(body)
            .map_err(|e| e.to_string())?;
        match r.status().as_u16() {
            204 => Ok(None),
            200..300 => r.body_mut().read_to_string().map(Some).map_err(|e| e.to_string()),
            _ => Err(r.status().to_string()),
        }
    }
}

/// `path` as a link on `host` means it (`URI.resolve`).
fn resolve(host: &str, path: &str) -> Result<String, String> {
    let web = |u: &str| u.starts_with("http://") || u.starts_with("https://");
    if web(path) {
        return Ok(path.to_string());
    }
    if !web(host) {
        return Err(format!("apiServer is not a web address: {host}"));
    }
    let start = host.find("://").unwrap() + 3;
    let host_end = host[start..].find(['/', '?', '#']).map_or(host.len(), |i| start + i);
    let (origin, rest) = host.split_at(host_end);
    if path.starts_with('/') {
        return Ok(format!("{origin}/{}", path.trim_start_matches('/')));
    }
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    Ok(format!("{origin}{}{path}", rest.rfind('/').map_or("/", |i| &rest[..=i])))
}

// `GsonHelper`: a field that is there has to be of the right kind.

fn primitive(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn text(o: &Map<String, Value>, key: &str, default: Option<&str>) -> Result<String, String> {
    match o.get(key) {
        None => default.map(Into::into).ok_or_else(|| format!("Missing {key}, expected to find a string")),
        Some(v) => primitive(v).ok_or_else(|| format!("Expected {key} to be a string")),
    }
}

fn int(o: &Map<String, Value>, key: &str, default: i64) -> Result<i64, String> {
    o.get(key).map_or(Ok(default), |v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).ok_or_else(|| format!("Expected {key} to be a whole number")))
}

fn flag(o: &Map<String, Value>, key: &str, default: bool) -> Result<bool, String> {
    o.get(key).map_or(Ok(default), |v| primitive(v).map(|s| s.eq_ignore_ascii_case("true")).ok_or_else(|| format!("Expected {key} to be true or false")))
}

fn array<'a>(o: &'a Map<String, Value>, key: &str) -> Result<Option<&'a [Value]>, String> {
    o.get(key).map(|v| v.as_array().map(Vec::as_slice).ok_or_else(|| format!("Expected {key} to be a list"))).transpose()
}

fn object<'a>(o: &'a Map<String, Value>, key: &str) -> Result<Option<&'a Map<String, Value>>, String> {
    o.get(key).map(|v| v.as_object().ok_or_else(|| format!("Expected {key} to be an object"))).transpose()
}

#[cfg(test)]
#[path = "textfilter/tests.rs"]
pub(crate) mod tests;
