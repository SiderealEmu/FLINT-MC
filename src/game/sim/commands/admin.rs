//! Operators, the whitelist and bans in vanilla's files (`ops.json`, `whitelist.json`,
//! `banned-players.json`, `banned-ips.json`, `usercache.json`, next to `flint.toml`), the
//! login checks, and their commands.

use super::*;
use serde_json::{Value, json};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct OpEntry {
    pub uuid: Uuid,
    pub name: String,
    pub level: u8,
    pub bypasses_limit: bool,
}

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct BanEntry {
    /// Player name or IP address.
    pub target: String,
    pub uuid: Option<Uuid>,
    pub created: String,
    pub source: String,
    /// None: forever.
    pub expires: Option<String>,
    pub reason: Option<String>,
}

impl BanEntry {
    fn reason_text(&self) -> Text {
        match &self.reason {
            Some(r) => Text::plain(r.clone()),
            None => Text::key("multiplayer.disconnect.banned.reason.default"),
        }
    }
}

/// Whose account a name was (`CachedUserNameToIdResolver.GameProfileInfo`).
#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Known {
    pub name: String,
    pub uuid: Uuid,
    /// From then on a Java name is asked for again: accounts are renamed.
    pub until: i64,
}

pub(in crate::game::sim) struct Admin {
    pub settings: CmdSettings,
    dir: PathBuf,
    pub ops: Vec<OpEntry>,
    pub whitelist: Vec<(Uuid, String)>,
    pub bans: Vec<BanEntry>,
    pub ip_bans: Vec<BanEntry>,
    /// Everyone who has joined or was asked for by name (vanilla `usercache.json`), the last first.
    pub cache: Vec<Known>,
    /// Those the whitelist turned away lately: whom to add when their name is typed.
    pub knocked: Vec<(Uuid, String)>,
    /// What Mojang said about names, while commands wait for it (whois.rs).
    pub answers: Vec<(String, whois::Answer)>,
    /// The bucket counts of vanilla's four list maps (ops, whitelist, bans, IP bans): a
    /// Java `HashMap` only grows, and its order depends on it.
    tables: [usize; 4],
}

/// Vanilla's offline-mode UUID: version 3 from `OfflinePlayer:<name>`.
pub(in crate::game::sim) fn offline_uuid(name: &str) -> Uuid {
    let digest = md5(format!("OfflinePlayer:{name}").as_bytes());
    let mut b = digest;
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

/// Minimal MD5 (RFC 1321), only for offline UUIDs.
fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = input.to_vec();
    let bits = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (mut f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, v) in [a0, b0, c0, d0].iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

/// Now in vanilla's ban date format (`yyyy-MM-dd HH:mm:ss Z`, UTC).
pub(in crate::game::sim) fn now_date() -> String {
    date_text(now_secs())
}

/// Seconds since 1970 (wall clock: ban dates, not game logic).
pub(crate) fn now_secs() -> i64 {
    crate::wall::secs()
}

/// (year, month, day, hour, minute, second) of a UTC time.
pub(in crate::game::sim) fn civil(secs: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y, m, d, rem / 3600, rem / 60 % 60, rem % 60)
}

/// Howard Hinnant's days_from_civil.
pub(in crate::game::sim) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// A time in vanilla's ban date format, in UTC.
pub(crate) fn date_text(secs: i64) -> String {
    let (y, m, d, h, mi, s) = civil(secs);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02} +0000")
}

/// Read a ban date (`yyyy-MM-dd HH:mm:ss Z`, any offset: vanilla writes its own time zone).
pub(crate) fn date_secs(s: &str) -> Option<i64> {
    let (date, rest) = s.trim().split_once(' ')?;
    let (time, zone) = rest.split_once(' ').unwrap_or((rest, "+0000"));
    let mut d = date.splitn(3, '-').map(|x| x.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.splitn(3, ':').map(|x| x.parse::<i64>().ok());
    let (h, mi, sec) = (t.next()??, t.next()??, t.next()??);
    let zone = zone.trim();
    let (sign, digits) = match zone.as_bytes().first()? {
        b'+' => (1, &zone[1..]),
        b'-' => (-1, &zone[1..]),
        _ => return None,
    };
    let digits: String = digits.chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 {
        return None;
    }
    let off = digits[..2].parse::<i64>().ok()? * 3600 + digits[2..].parse::<i64>().ok()? * 60;
    Some(days_from_civil(y, m, day) * 86400 + h * 3600 + mi * 60 + sec - sign * off)
}

fn read_json(path: &Path) -> Vec<Value> {
    match crate::files::read(path) {
        Ok(s) => match crate::data::packjson::read_first(&s) {
            Ok(Value::Array(a)) => a,
            _ => {
                log::warn!("{} is not a JSON list; ignoring it", path.display());
                Vec::new()
            }
        },
        Err(_) => Vec::new(),
    }
}

fn write_json(path: &Path, v: Value) {
    let text = serde_json::to_string_pretty(&v).unwrap_or_else(|_| "[]".into());
    if let Err(e) = crate::files::write(path, text.into_bytes()) {
        log::warn!("could not save {}: {e}", path.display());
    }
}

fn ban_from(v: &Value, key: &str) -> Option<BanEntry> {
    let target = v.get(key)?.as_str()?.to_string();
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let expires = s("expires").filter(|e| e != "forever");
    Some(BanEntry { target, uuid: s("uuid").and_then(|u| Uuid::parse_str(&u).ok()), created: s("created").unwrap_or_else(now_date), source: s("source").unwrap_or_else(|| "(Unknown)".into()), expires, reason: s("reason") })
}

/// Where the lists are: the server's working directory.
pub(crate) fn admin_dir(world: &Path) -> PathBuf {
    if let Some(d) = ELSEWHERE.get() {
        return d.clone();
    }
    // Tests keep their files inside their own world folder.
    if cfg!(test) { world.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")) }
}

/// Where the lists are of a server that is played again from its journal.
pub(crate) static ELSEWHERE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The lists that are in `admin_dir`.
pub(crate) const LISTS: [&str; 6] = ["ops.json", "whitelist.json", "banned-players.json", "banned-ips.json", "usercache.json", crate::game::links::FILE];

/// The name of a file that is one of them, where they are.
pub(crate) fn server_list(path: &Path) -> Option<&'static str> {
    let name = LISTS.into_iter().find(|n| path.file_name().is_some_and(|f| f == *n))?;
    let dir = match ELSEWHERE.get() {
        Some(d) => d.clone(),
        None => std::env::current_dir().ok()?,
    };
    (path.parent() == Some(&dir) || path.parent() == Some(Path::new(""))).then_some(name)
}

/// What they say.
pub(crate) fn server_lists(world: &Path) -> Vec<(String, Vec<u8>)> {
    let dir = admin_dir(world);
    LISTS.iter().filter_map(|n| Some((n.to_string(), crate::files::read(&dir.join(n)).ok()?))).collect()
}

impl Admin {
    /// Read the lists from `dir` (the server's working directory), creating empty files
    /// like vanilla does.
    pub fn load(world: &Path, settings: CmdSettings) -> Admin {
        Self::load_from(admin_dir(world), settings)
    }

    /// Nobody, and no files.
    pub(super) fn blank(settings: CmdSettings) -> Admin {
        Admin { settings, dir: PathBuf::new(), ops: Vec::new(), whitelist: Vec::new(), bans: Vec::new(), ip_bans: Vec::new(), cache: Vec::new(), knocked: Vec::new(), answers: Vec::new(), tables: [16; 4] }
    }

    pub fn load_from(dir: PathBuf, settings: CmdSettings) -> Admin {
        let ops = read_json(&dir.join("ops.json"))
            .iter()
            .filter_map(|v| {
                let uuid = Uuid::parse_str(v.get("uuid")?.as_str()?).ok()?;
                let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                let level = v.get("level").and_then(|l| l.as_u64()).unwrap_or(0).min(4) as u8;
                let bypasses_limit = v.get("bypassesPlayerLimit").and_then(|b| b.as_bool()).unwrap_or(false);
                Some(OpEntry { uuid, name, level, bypasses_limit })
            })
            .collect();
        let whitelist = read_json(&dir.join("whitelist.json")).iter().filter_map(|v| Some((Uuid::parse_str(v.get("uuid")?.as_str()?).ok()?, v.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string()))).collect();
        let bans = read_json(&dir.join("banned-players.json")).iter().filter_map(|v| ban_from(v, "name")).collect();
        let ip_bans = read_json(&dir.join("banned-ips.json")).iter().filter_map(|v| ban_from(v, "ip")).collect();
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        let known = |v: &Value| Some(Known { name: text(v, "name")?, uuid: Uuid::parse_str(&text(v, "uuid")?).ok()?, until: text(v, "expiresOn").and_then(|d| date_secs(&d)).unwrap_or(0) });
        let cache = read_json(&dir.join("usercache.json")).iter().filter_map(known).collect();
        let mut a = Admin { settings, dir, ops, whitelist, bans, ip_bans, cache, knocked: Vec::new(), answers: Vec::new(), tables: [16; 4] };
        a.order();
        for (file, empty) in [("ops.json", a.ops.is_empty()), ("whitelist.json", a.whitelist.is_empty()), ("banned-players.json", a.bans.is_empty()), ("banned-ips.json", a.ip_bans.is_empty())] {
            if empty && !a.dir.join(file).exists() {
                write_json(&a.dir.join(file), json!([]));
            }
        }
        a
    }

    /// Put the four lists in the order vanilla's maps (keyed by UUID text, or IP address)
    /// keep them: lists, files and notifications come out in it.
    pub fn order(&mut self) {
        fn sort<T>(v: &mut [T], table: &mut usize, key: impl Fn(&T) -> String) {
            *table = (*table).max(crate::nbt::java_table_size(v.len()));
            crate::nbt::java_hash_sort(v, *table, |e| crate::nbt::java_string_hash(&key(e)));
        }
        let [t0, t1, t2, t3] = &mut self.tables;
        sort(&mut self.ops, t0, |o| o.uuid.to_string());
        sort(&mut self.whitelist, t1, |w| w.0.to_string());
        sort(&mut self.bans, t2, |b| b.uuid.map_or_else(|| b.target.clone(), |u| u.to_string()));
        sort(&mut self.ip_bans, t3, |b| b.target.clone());
    }

    pub fn save_ops(&self) {
        let list: Vec<Value> = self.ops.iter().map(|o| json!({"uuid": o.uuid.to_string(), "name": o.name, "level": o.level, "bypassesPlayerLimit": o.bypasses_limit})).collect();
        write_json(&self.dir.join("ops.json"), Value::Array(list));
    }
    pub fn save_whitelist(&self) {
        let list: Vec<Value> = self.whitelist.iter().map(|(u, n)| json!({"uuid": u.to_string(), "name": n})).collect();
        write_json(&self.dir.join("whitelist.json"), Value::Array(list));
    }
    fn ban_json(b: &BanEntry, key: &str) -> Value {
        let mut m = serde_json::Map::new();
        if let Some(u) = b.uuid {
            m.insert("uuid".into(), json!(u.to_string()));
        }
        m.insert(key.into(), json!(b.target));
        m.insert("created".into(), json!(b.created));
        m.insert("source".into(), json!(b.source));
        m.insert("expires".into(), json!(b.expires.clone().unwrap_or_else(|| "forever".into())));
        if let Some(why) = &b.reason {
            m.insert("reason".into(), json!(why));
        }
        Value::Object(m)
    }
    pub fn save_bans(&self) {
        write_json(&self.dir.join("banned-players.json"), Value::Array(self.bans.iter().map(|b| Self::ban_json(b, "name")).collect()));
    }
    pub fn save_ip_bans(&self) {
        write_json(&self.dir.join("banned-ips.json"), Value::Array(self.ip_bans.iter().map(|b| Self::ban_json(b, "ip")).collect()));
    }
    fn save_cache(&self) {
        let list: Vec<Value> = self.cache.iter().map(|k| json!({"name": k.name, "uuid": k.uuid.to_string(), "expiresOn": date_text(k.until)})).collect();
        write_json(&self.dir.join("usercache.json"), Value::Array(list));
    }

    fn op(&self, uuid: Uuid, name: &str) -> Option<&OpEntry> {
        self.ops.iter().find(|o| o.uuid == uuid).or_else(|| self.ops.iter().find(|o| self.by_name(o.uuid, &o.name, name)))
    }
    /// An entry of the lists that means whoever has its name: one without a UUID, and in offline
    /// mode one that was made of a typed name (vanilla makes that of the name in lower case, which
    /// is nobody's: `op Steve` before Steve has ever joined would be for nothing).
    fn by_name(&self, uuid: Uuid, listed: &str, name: &str) -> bool {
        listed.eq_ignore_ascii_case(name) && (uuid.is_nil() || !self.settings.online_mode && uuid == offline_uuid(&listed.to_lowercase()))
    }
    pub fn is_op(&self, uuid: Uuid, name: &str) -> bool {
        self.op(uuid, name).is_some()
    }
    /// The folder the lists live in (the working directory; a test's world folder).
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    /// A player's permission level.
    pub fn level(&self, uuid: Uuid, name: &str) -> u8 {
        self.op(uuid, name).map(|o| o.level).unwrap_or(0)
    }
    pub fn is_whitelisted(&self, uuid: Uuid, name: &str) -> bool {
        self.whitelist.iter().any(|(u, n)| *u == uuid || self.by_name(*u, n, name))
    }
    pub(in crate::game::sim) fn ban(&self, uuid: Uuid, name: &str) -> Option<&BanEntry> {
        self.bans.iter().find(|b| b.uuid == Some(uuid) || self.by_name(b.uuid.unwrap_or_default(), &b.target, name))
    }
    pub(in crate::game::sim) fn ip_ban(&self, ip: &str) -> Option<&BanEntry> {
        self.ip_bans.iter().find(|b| b.target == ip)
    }

    /// A known player's real name and UUID by name (any case).
    pub fn cached_profile(&self, name: &str) -> Option<(Uuid, String)> {
        self.cache.iter().find(|k| k.name.eq_ignore_ascii_case(name)).map(|k| (k.uuid, k.name.clone()))
    }

    /// The name an account had when it was last seen (`nameToIdCache`).
    pub fn known_as(&self, uuid: Uuid) -> Option<String> {
        self.cache.iter().find(|k| k.uuid == uuid).map(|k| k.name.clone())
    }

    /// Remember a player who joined, or whom Mojang knows: for a month, as vanilla does.
    pub fn remember(&mut self, uuid: Uuid, name: &str) {
        const DAY: i64 = 86400;
        let until = now_secs() + 30 * DAY;
        self.knocked.retain(|k| k.0 != uuid);
        // (Who comes every hour does not have the file written each time.)
        if self.cache.iter().any(|k| k.uuid == uuid && k.name == name && k.until > until - DAY) {
            return;
        }
        let bedrock = whois::is_bedrock(uuid, name);
        self.cache.retain(|k| k.uuid != uuid && !(k.name.eq_ignore_ascii_case(name) && whois::is_bedrock(k.uuid, &k.name) == bedrock));
        self.cache.insert(0, Known { name: name.to_string(), uuid, until });
        self.cache.truncate(1000);
        self.save_cache();
    }

    /// The same for a ban alone.
    pub fn ban_refusal(&mut self, uuid: Uuid, name: &str) -> Option<Text> {
        self.expire();
        let b = self.ban(uuid, name)?;
        let mut t = Text::tr("multiplayer.disconnect.banned.reason", vec![b.reason_text()]);
        if let Some(e) = &b.expires {
            t = t.append(Text::tr("multiplayer.disconnect.banned.expiration", vec![Text::plain(e.clone())]));
        }
        Some(t)
    }

    /// The same for a banned address.
    pub fn ip_ban_refusal(&self, ip: &str) -> Option<Text> {
        let b = self.ip_ban(ip)?;
        let mut t = Text::tr("multiplayer.disconnect.banned_ip.reason", vec![b.reason_text()]);
        if let Some(e) = &b.expires {
            t = t.append(Text::tr("multiplayer.disconnect.banned_ip.expiration", vec![Text::plain(e.clone())]));
        }
        Some(t)
    }

    /// Vanilla `canPlayerLogin`: the reason a player may not join, if any.
    pub fn login_refusal(&mut self, uuid: Uuid, name: &str, ip: Option<IpAddr>, full: bool) -> Option<Text> {
        if let Some(t) = self.ban_refusal(uuid, name) {
            return Some(t);
        }
        if self.settings.white_list && !self.is_op(uuid, name) && !self.is_whitelisted(uuid, name) {
            self.turned_away(uuid, name);
            return Some(Text::key("multiplayer.disconnect.not_whitelisted"));
        }
        if let Some(t) = ip.and_then(|ip| self.ip_ban_refusal(&ip.to_string())) {
            return Some(t);
        }
        if full && !self.op(uuid, name).is_some_and(|o| o.bypasses_limit) {
            return Some(Text::key("multiplayer.disconnect.server_full"));
        }
        None
    }

    /// Drop bans whose expiry date has passed.
    pub(in crate::game::sim) fn expire(&mut self) {
        let now = now_secs();
        let before = (self.bans.len(), self.ip_bans.len());
        self.bans.retain(|b| b.expires.as_deref().and_then(date_secs).is_none_or(|e| e > now));
        self.ip_bans.retain(|b| b.expires.as_deref().and_then(date_secs).is_none_or(|e| e > now));
        if before.0 != self.bans.len() {
            self.save_bans();
        }
        if before.1 != self.ip_bans.len() {
            self.save_ip_bans();
        }
    }
}

/// A time as `DateTimeFormatter.ISO_INSTANT` writes it (whole seconds: ban files keep no
/// more).
pub(in crate::game::sim) fn iso_instant(secs: i64) -> String {
    let (y, m, d, h, mi, s) = civil(secs);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// An operator as the management protocol shows one.
pub(in crate::game::sim) fn op_json(o: &OpEntry) -> String {
    use crate::management::Obj;
    Obj::new().raw("player", &crate::management::player_json(o.uuid, &o.name)).int("permissionLevel", o.level as i64).bool("bypassesPlayerLimit", o.bypasses_limit).done()
}

/// A player ban as the management protocol shows one (`UserBanDto`).
pub(in crate::game::sim) fn user_ban_json(b: &BanEntry) -> String {
    use crate::management::Obj;
    Obj::new()
        .raw("player", &crate::management::player_json(b.uuid.unwrap_or_default(), &b.target))
        .opt_str("reason", b.reason.as_deref())
        .str("source", &b.source)
        .opt_str("expires", b.expires.as_deref().and_then(date_secs).map(iso_instant).as_deref())
        .done()
}

/// An IP ban as the management protocol shows one (`IpBanDto`).
pub(in crate::game::sim) fn ip_ban_json(b: &BanEntry) -> String {
    use crate::management::Obj;
    Obj::new().str("ip", &b.target).opt_str("reason", b.reason.as_deref()).str("source", &b.source).opt_str("expires", b.expires.as_deref().and_then(date_secs).map(iso_instant).as_deref()).done()
}

/// Vanilla `BanListEntry.equals`: the same source, expiry, reason and user (not the date).
fn same_ban(a: &BanEntry, b: &BanEntry) -> bool {
    a.source == b.source && a.reason == b.reason && a.uuid == b.uuid && a.target == b.target && a.expires.as_deref().map(date_secs) == b.expires.as_deref().map(date_secs)
}

impl Sim {
    // ---------- list changes (vanilla's StoredUserList kinds), with their notifications ----------

    /// `PlayerList.op`: adds or replaces the entry (and always notifies, like vanilla).
    /// No level: `op-permission-level`; no bypass: what the player had.
    pub(in crate::game::sim) fn admin_op(&mut self, uuid: Uuid, name: &str, level: Option<u8>, bypass: Option<bool>) {
        let a = &mut self.cmd.admin;
        let level = level.unwrap_or(a.settings.op_permission_level);
        let bypasses_limit = bypass.unwrap_or_else(|| a.ops.iter().any(|o| o.uuid == uuid && o.bypasses_limit));
        let entry = OpEntry { uuid, name: name.to_string(), level, bypasses_limit };
        let was = a.ops.iter().find(|o| o.uuid == uuid).map_or(0, |o| o.level);
        match a.ops.iter_mut().find(|o| o.uuid == uuid) {
            Some(o) => *o = entry.clone(),
            None => a.ops.push(entry.clone()),
        }
        a.order();
        a.save_ops();
        self.cmd.control.notify().send("operators/added", || op_json(&entry));
        self.plugin_operator(&entry, level, was);
        self.op_changed(uuid);
    }

    /// `PlayerList.deop`; false when the player was no operator.
    pub(in crate::game::sim) fn admin_deop(&mut self, uuid: Uuid, name: &str) -> bool {
        let a = &mut self.cmd.admin;
        let Some(i) = a.ops.iter().position(|o| o.uuid == uuid || a.by_name(o.uuid, &o.name, name)) else { return false };
        let old = a.ops.remove(i);
        a.save_ops();
        self.cmd.control.notify().send("operators/removed", || op_json(&old));
        self.plugin_operator(&old, 0, old.level);
        self.op_changed(uuid);
        true
    }

    pub(in crate::game::sim) fn admin_clear_ops(&mut self) {
        let old = std::mem::take(&mut self.cmd.admin.ops);
        for o in &old {
            self.cmd.control.notify().send("operators/removed", || op_json(o));
            self.plugin_operator(o, 0, o.level);
        }
        self.cmd.admin.save_ops();
        for o in &old {
            self.op_changed(o.uuid);
        }
    }

    /// The operators, as the lead has them.
    pub(in crate::game::sim) fn ops_are(&mut self, all: &[(Uuid, String, u8, bool)]) {
        let new = all.iter().map(|(uuid, name, level, bypasses_limit)| OpEntry { uuid: *uuid, name: name.clone(), level: *level, bypasses_limit: *bypasses_limit }).collect();
        let old = std::mem::replace(&mut self.cmd.admin.ops, new);
        let level = |ops: &[OpEntry], who: Uuid| ops.iter().find(|o| o.uuid == who).map(|o| o.level);
        let other: Vec<Uuid> = self.players.all().map(|p| p.snap.uuid).filter(|u| level(&old, *u) != level(&self.cmd.admin.ops, *u)).collect();
        other.into_iter().for_each(|u| self.op_changed(u));
    }

    /// An online player's permission level may have changed: send their commands again.
    fn op_changed(&mut self, uuid: Uuid) {
        let level = |p: &Player, s: &Sim| s.cmd.admin.level(p.snap.uuid, &p.snap.name);
        let Some((id, op)) = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| (p.snap.id, level(p, self) >= 2)) else { return };
        self.send_commands(id);
        // Bedrock's list of players shows who is an operator.
        if let Some(p) = self.players.all_mut().find(|p| p.snap.id == id) {
            p.snap.op = op;
        }
        let rank = Arc::new(crate::game::command_out::CmdEvent::Rank { id, op });
        for p in self.players.all().filter(|p| p.snap.id != id) {
            p.send(Event::Cmd(rank.clone()));
        }
    }

    /// `UserWhiteList.add` (replaces, always notifies).
    pub(in crate::game::sim) fn admin_allow(&mut self, uuid: Uuid, name: &str) {
        let a = &mut self.cmd.admin;
        let new = !a.whitelist.iter().any(|w| w.0 == uuid);
        match a.whitelist.iter_mut().find(|w| w.0 == uuid) {
            Some(w) => w.1 = name.to_string(),
            None => a.whitelist.push((uuid, name.to_string())),
        }
        a.order();
        a.save_whitelist();
        self.cmd.control.notify().send("allowlist/added", || crate::management::player_json(uuid, name));
        if new {
            self.plugin_allowed(uuid, name, true);
        }
    }

    /// `UserWhiteList.remove`; false when the player was not on the list.
    pub(in crate::game::sim) fn admin_disallow(&mut self, uuid: Uuid, name: &str) -> bool {
        let a = &mut self.cmd.admin;
        let left: Vec<(Uuid, String)> = a.whitelist.iter().filter(|(u, n)| *u != uuid && !a.by_name(*u, n, name)).cloned().collect();
        if left.len() == a.whitelist.len() {
            return false;
        }
        a.whitelist = left;
        a.save_whitelist();
        self.cmd.control.notify().send("allowlist/removed", || crate::management::player_json(uuid, name));
        self.plugin_allowed(uuid, name, false);
        true
    }

    pub(in crate::game::sim) fn admin_clear_allowlist(&mut self) {
        let old = std::mem::take(&mut self.cmd.admin.whitelist);
        for (u, n) in &old {
            self.cmd.control.notify().send("allowlist/removed", || crate::management::player_json(*u, n));
            self.plugin_allowed(*u, n, false);
        }
        self.cmd.admin.save_whitelist();
    }

    /// `UserBanList.add`; false when the very same ban is already there.
    pub(in crate::game::sim) fn admin_ban(&mut self, entry: BanEntry) -> bool {
        let a = &mut self.cmd.admin;
        let i = a.bans.iter().position(|b| b.uuid == entry.uuid && (b.uuid.is_some() || b.target.eq_ignore_ascii_case(&entry.target)));
        if i.is_some_and(|i| same_ban(&a.bans[i], &entry)) {
            return false;
        }
        match i {
            Some(i) => a.bans[i] = entry.clone(),
            None => a.bans.push(entry.clone()),
        }
        a.order();
        a.save_bans();
        self.cmd.control.notify().send("bans/added", || user_ban_json(&entry));
        self.plugin_ban(&entry, false);
        true
    }

    /// `UserBanList.remove`; false when the player was not banned.
    pub(in crate::game::sim) fn admin_pardon(&mut self, uuid: Uuid, name: &str) -> bool {
        let a = &mut self.cmd.admin;
        let of_them = |b: &BanEntry| b.uuid == Some(uuid) || (b.uuid.is_none() && b.target.eq_ignore_ascii_case(name));
        let Some(old) = a.bans.iter().find(|b| of_them(b)).cloned() else { return false };
        a.bans.retain(|b| !of_them(b));
        a.save_bans();
        self.cmd.control.notify().send("bans/removed", || crate::management::player_json(uuid, name));
        self.plugin_ban(&old, true);
        true
    }

    pub(in crate::game::sim) fn admin_clear_bans(&mut self) {
        let old = std::mem::take(&mut self.cmd.admin.bans);
        for b in old.iter().filter(|b| b.uuid.is_some()) {
            self.cmd.control.notify().send("bans/removed", || crate::management::player_json(b.uuid.unwrap_or_default(), &b.target));
            self.plugin_ban(b, true);
        }
        self.cmd.admin.save_bans();
    }

    /// `IpBanList.add`; false when the very same ban is already there.
    pub(in crate::game::sim) fn admin_ban_ip(&mut self, entry: BanEntry) -> bool {
        let a = &mut self.cmd.admin;
        let i = a.ip_bans.iter().position(|b| b.target == entry.target);
        if i.is_some_and(|i| same_ban(&a.ip_bans[i], &entry)) {
            return false;
        }
        match i {
            Some(i) => a.ip_bans[i] = entry.clone(),
            None => a.ip_bans.push(entry.clone()),
        }
        a.order();
        a.save_ip_bans();
        self.cmd.control.notify().send("ip_bans/added", || ip_ban_json(&entry));
        self.plugin_ban(&entry, false);
        true
    }

    /// `IpBanList.remove`; false when the address was not banned.
    pub(in crate::game::sim) fn admin_pardon_ip(&mut self, ip: &str) -> bool {
        let a = &mut self.cmd.admin;
        let Some(old) = a.ip_ban(ip).cloned() else { return false };
        a.ip_bans.retain(|b| b.target != ip);
        a.save_ip_bans();
        self.cmd.control.notify().send("ip_bans/removed", || crate::management::quote(ip));
        self.plugin_ban(&old, true);
        true
    }

    pub(in crate::game::sim) fn admin_clear_ip_bans(&mut self) {
        let old = std::mem::take(&mut self.cmd.admin.ip_bans);
        for b in &old {
            self.cmd.control.notify().send("ip_bans/removed", || crate::management::quote(&b.target));
            self.plugin_ban(b, true);
        }
        self.cmd.admin.save_ip_bans();
    }

    /// The name vanilla records as a ban's source (`getTextName`).
    fn text_name(&self, src: &Source) -> String {
        match src.entity {
            Some(id) => self.ent_plain_name(id),
            None => match src.origin {
                Origin::Rcon => "Rcon".into(),
                Origin::Player(id) => self.other(id).map_or("Somebody".into(), |p| p.name.to_string()),
                Origin::Block => self.cb_name().to_plain(),
                _ => "Server".into(),
            },
        }
    }

    pub(in crate::game::sim) fn kick(&mut self, id: i32, reason: Text) {
        if let Some(p) = self.players.get_mut(&id) {
            log::info!("Kicked {}: {}", p.snap.name, reason.to_plain());
            let reason = Arc::new(reason);
            p.kicked = Some(reason.clone());
            p.send(Event::Kick(reason));
        }
    }

    /// The player a Bedrock account is in the game when it is linked: rights and bans asked for
    /// by its gamertag are theirs.
    pub(in crate::game::sim) fn as_played(&self, uuid: Uuid, name: String) -> (Uuid, String) {
        self.cmd.control.links.plays_as(uuid).map_or((uuid, name), |java| (java.uuid, java.name.to_string()))
    }

    pub(super) fn cmd_op(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut count = 0;
        for (uuid, name) in self.arg_profiles(a, "targets", src)? {
            let (uuid, name) = self.as_played(uuid, name);
            if !self.cmd.admin.is_op(uuid, &name) {
                self.admin_op(uuid, &name, None, None);
                ok!(self, src, Text::tr("commands.op.success", vec![t(&name)]), true);
                self.say_edition(src, uuid, &name);
                count += 1;
            }
        }
        if count == 0 {
            return Err(CmdError::key("commands.op.failed"));
        }
        Ok(count)
    }

    pub(super) fn cmd_deop(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut count = 0;
        for (uuid, name) in self.arg_profiles(a, "targets", src)? {
            let (uuid, name) = if self.cmd.admin.is_op(uuid, &name) { (uuid, name) } else { self.as_played(uuid, name) };
            if self.cmd.admin.is_op(uuid, &name) && self.admin_deop(uuid, &name) {
                ok!(self, src, Text::tr("commands.deop.success", vec![t(&name)]), true);
                count += 1;
            }
        }
        if count == 0 {
            return Err(CmdError::key("commands.deop.failed"));
        }
        Ok(count)
    }

    pub(super) fn cmd_kick(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let reason = if a.has("reason") { self.arg_message(a, "reason", src)? } else { Text::key("multiplayer.disconnect.kicked") };
        let mut count = 0;
        for id in targets {
            let name = self.display_name(id);
            self.kick(id, reason.clone());
            ok!(self, src, Text::tr("commands.kick.success", vec![name, reason.clone()]), true);
            count += 1;
        }
        Ok(count)
    }

    pub(super) fn cmd_ban(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets: Vec<(Uuid, String)> = self.arg_profiles(a, "targets", src)?.into_iter().map(|(u, n)| self.as_played(u, n)).collect();
        let reason = if a.has("reason") { Some(self.arg_message(a, "reason", src)?.to_plain()) } else { None };
        let source = self.text_name(src);
        let mut count = 0;
        for (uuid, name) in targets {
            if self.cmd.admin.ban(uuid, &name).is_some() {
                continue;
            }
            let entry = BanEntry { target: name.clone(), uuid: Some(uuid), created: now_date(), source: source.clone(), expires: None, reason: reason.clone() };
            let why = entry.reason_text();
            self.admin_ban(entry);
            count += 1;
            ok!(self, src, Text::tr("commands.ban.success", vec![Text::plain(name.clone()), why]), true);
            if let Some(id) = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id) {
                self.kick(id, Text::key("multiplayer.disconnect.banned"));
            }
        }
        if count == 0 {
            return Err(CmdError::key("commands.ban.failed"));
        }
        Ok(count)
    }

    pub(super) fn cmd_ban_ip(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = a.str("target").unwrap_or("").to_string();
        let ip = if target.parse::<IpAddr>().is_ok() {
            target
        } else {
            match self.player_by_name(&target).and_then(|id| self.players.get(&id)).and_then(|p| self.cmd.ips.get(&p.snap.id)) {
                Some(ip) => ip.to_string(),
                None => return Err(CmdError::key("commands.banip.invalid")),
            }
        };
        if self.cmd.admin.ip_ban(&ip).is_some() {
            return Err(CmdError::key("commands.banip.failed"));
        }
        let reason = if a.has("reason") { Some(self.arg_message(a, "reason", src)?.to_plain()) } else { None };
        let entry = BanEntry { target: ip.clone(), uuid: None, created: now_date(), source: self.text_name(src), expires: None, reason };
        let why = entry.reason_text();
        self.admin_ban_ip(entry);
        let hit: Vec<i32> = self.cmd.ips.iter().filter(|(_, a)| a.to_string() == ip).map(|(id, _)| *id).collect();
        ok!(self, src, Text::tr("commands.banip.success", vec![t(&ip), why]), true);
        if !hit.is_empty() {
            let names: Vec<Text> = hit.iter().map(|&id| self.display_name(id)).collect();
            ok!(self, src, Text::tr("commands.banip.info", vec![t(hit.len()), Text::list(names)]), true);
        }
        for &id in &hit {
            self.kick(id, Text::key("multiplayer.disconnect.ip_banned"));
        }
        Ok(hit.len() as i32)
    }

    pub(super) fn cmd_banlist(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let mode = path.get(1).copied().unwrap_or("");
        let mut list: Vec<BanEntry> = Vec::new();
        if mode != "ips" {
            list.extend(self.cmd.admin.bans.iter().cloned());
        }
        if mode != "players" {
            list.extend(self.cmd.admin.ip_bans.iter().cloned());
        }
        if list.is_empty() {
            ok!(self, src, Text::key("commands.banlist.none"), false);
        } else {
            ok!(self, src, Text::tr("commands.banlist.list", vec![t(list.len())]), false);
            for b in &list {
                ok!(self, src, Text::tr("commands.banlist.entry", vec![t(&b.target), t(&b.source), b.reason_text()]), false);
            }
        }
        Ok(list.len() as i32)
    }

    pub(super) fn cmd_pardon(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut count = 0;
        for (uuid, name) in self.arg_profiles(a, "targets", src)? {
            let played = self.as_played(uuid, name.clone());
            if let Some((_, name)) = [(uuid, name), played].into_iter().find(|(u, n)| self.admin_pardon(*u, n)) {
                count += 1;
                ok!(self, src, Text::tr("commands.pardon.success", vec![Text::plain(name)]), true);
            }
        }
        if count == 0 {
            return Err(CmdError::key("commands.pardon.failed"));
        }
        Ok(count)
    }

    pub(super) fn cmd_pardon_ip(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ip = a.str("target").unwrap_or("").to_string();
        if ip.parse::<IpAddr>().is_err() {
            return Err(CmdError::key("commands.pardonip.invalid"));
        }
        if !self.admin_pardon_ip(&ip) {
            return Err(CmdError::key("commands.pardonip.failed"));
        }
        ok!(self, src, Text::tr("commands.pardonip.success", vec![t(&ip)]), true);
        Ok(1)
    }

    pub(super) fn cmd_whitelist(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        match path.get(1).copied().unwrap_or("") {
            "on" => {
                if self.cmd.admin.settings.white_list {
                    return Err(CmdError::key("commands.whitelist.alreadyOn"));
                }
                self.cmd.admin.settings.white_list = true;
                crate::config::save_setting("white_list", "true");
                ok!(self, src, Text::key("commands.whitelist.enabled"), true);
                self.kick_unlisted();
                Ok(1)
            }
            "off" => {
                if !self.cmd.admin.settings.white_list {
                    return Err(CmdError::key("commands.whitelist.alreadyOff"));
                }
                self.cmd.admin.settings.white_list = false;
                crate::config::save_setting("white_list", "false");
                ok!(self, src, Text::key("commands.whitelist.disabled"), true);
                Ok(1)
            }
            "list" => {
                let names: Vec<String> = self.cmd.admin.whitelist.iter().map(|(_, n)| n.clone()).collect();
                if names.is_empty() {
                    ok!(self, src, Text::key("commands.whitelist.none"), false);
                } else {
                    ok!(self, src, Text::tr("commands.whitelist.list", vec![t(names.len()), t(names.join(", "))]), false);
                }
                Ok(names.len() as i32)
            }
            "add" => {
                let mut count = 0;
                for (uuid, name) in self.arg_profiles(a, "targets", src)? {
                    let (uuid, name) = self.as_played(uuid, name);
                    if !self.cmd.admin.whitelist.iter().any(|(u, _)| *u == uuid) {
                        self.admin_allow(uuid, &name);
                        ok!(self, src, Text::tr("commands.whitelist.add.success", vec![Text::plain(name.clone())]), true);
                        self.say_edition(src, uuid, &name);
                        count += 1;
                    }
                }
                if count == 0 {
                    return Err(CmdError::key("commands.whitelist.add.failed"));
                }
                Ok(count)
            }
            "remove" => {
                let mut count = 0;
                for (uuid, name) in self.arg_profiles(a, "targets", src)? {
                    let played = self.as_played(uuid, name.clone());
                    if let Some((_, name)) = [(uuid, name), played].into_iter().find(|(u, n)| self.admin_disallow(*u, n)) {
                        ok!(self, src, Text::tr("commands.whitelist.remove.success", vec![Text::plain(name)]), true);
                        count += 1;
                    }
                }
                if count == 0 {
                    return Err(CmdError::key("commands.whitelist.remove.failed"));
                }
                self.kick_unlisted();
                Ok(count)
            }
            "reload" => {
                let settings = self.cmd.admin.settings.clone();
                let dir = self.cmd.admin.dir.clone();
                let tables = self.cmd.admin.tables;
                let knocked = std::mem::take(&mut self.cmd.admin.knocked);
                let answers = std::mem::take(&mut self.cmd.admin.answers);
                self.cmd.admin = Admin { knocked, answers, ..Admin::load_from(dir, settings) };
                // Vanilla reloads into the same maps, which keep their size.
                for (t, old) in self.cmd.admin.tables.iter_mut().zip(tables) {
                    *t = (*t).max(old);
                }
                self.cmd.admin.order();
                ok!(self, src, Text::key("commands.whitelist.reloaded"), true);
                self.kick_unlisted();
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// With `enforce_whitelist`, players no longer on the whitelist leave.
    pub(in crate::game::sim) fn kick_unlisted(&mut self) {
        let admin = &self.cmd.admin;
        if !(admin.settings.white_list && admin.settings.enforce_whitelist) {
            return;
        }
        let gone: Vec<i32> = self.players.all().filter(|p| !admin.is_op(p.snap.uuid, &p.snap.name) && !admin.is_whitelisted(p.snap.uuid, &p.snap.name)).map(|p| p.snap.id).collect();
        for id in gone {
            self.kick(id, Text::key("multiplayer.disconnect.not_whitelisted"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_uuids_match_vanilla() {
        // UUID.nameUUIDFromBytes("OfflinePlayer:Notch")
        assert_eq!(offline_uuid("Notch").to_string(), "b50ad385-829d-3141-a216-7e7d7539ba7f");
        assert_eq!(md5(b"").iter().map(|b| format!("{b:02x}")).collect::<String>(), "d41d8cd98f00b204e9800998ecf8427e");
    }
    #[test]
    fn formats_dates() {
        let d = now_date();
        assert_eq!(d.len(), 25);
        assert!(d.ends_with(" +0000"));
    }
}
