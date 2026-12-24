//! The management server's methods on the game thread (vanilla `IncomingRpcMethods` and the
//! services behind them): the allowlist, bans, operators, players, server state, settings and
//! game rules. The network side (WebSocket, JSON-RPC, notifications) is src/management.
//!
//! Parameters are read the way vanilla's codecs read them (strict types, its error texts),
//! lists come out in the order vanilla's hash maps hold them, and every change notifies the
//! connections like vanilla's list classes do.

use super::admin::{BanEntry, date_text, ip_ban_json, now_date, offline_uuid, op_json, user_ban_json};
use super::*;
use crate::game::rules::{RULES, enabled, find};
use crate::management::{Obj, RpcError, RpcResult, array, gson, player_json, quote};
use serde_json::{Map, Value};

type R<T> = Result<T, RpcError>;

const BAN_SOURCE: &str = "Management server";
pub(in crate::game::sim) const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
pub(in crate::game::sim) const GAME_TYPES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];

// ---------- reading parameters like vanilla's codecs (JsonOps) ----------

fn bad(msg: impl Into<String>) -> RpcError {
    RpcError::params(msg)
}

fn p_bool(v: &Value) -> R<bool> {
    v.as_bool().ok_or_else(|| bad(format!("Not a boolean: {}", gson(v))))
}

/// `Codec.INT`: any JSON number, cut to an int like `Number.intValue`.
fn p_int(v: &Value) -> R<i32> {
    match v {
        Value::Number(n) => Ok(n.as_i64().map(|i| i as i32).or_else(|| n.as_f64().map(|f| f as i32)).unwrap_or(0)),
        _ => Err(bad(format!("Not a number: {}", gson(v)))),
    }
}

fn p_str(v: &Value) -> R<&str> {
    v.as_str().ok_or_else(|| bad(format!("Not a string: {}", gson(v))))
}

fn p_obj(v: &Value) -> R<&Map<String, Value>> {
    v.as_object().ok_or_else(|| bad(format!("Not a JSON object: {}", gson(v))))
}

/// A required field (`fieldOf`).
fn field<'a>(o: &'a Map<String, Value>, k: &str) -> R<&'a Value> {
    o.get(k).filter(|v| !v.is_null()).ok_or_else(|| bad(format!("No key {k} in MapLike[{}]", gson(&Value::Object(o.clone())))))
}

/// An optional field (`optionalFieldOf`: present but wrong is an error).
fn opt<'a>(o: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    o.get(k).filter(|v| !v.is_null())
}

/// A list of `T` (`listOf`): elements that fail are dropped and their errors joined.
fn p_list<T>(v: &Value, mut each: impl FnMut(&Value) -> R<T>) -> R<Vec<T>> {
    let a = v.as_array().ok_or_else(|| bad(format!("Not a json array: {}", gson(v))))?;
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for e in a {
        match each(e) {
            Ok(t) => out.push(t),
            Err(RpcError::InvalidParams(m)) => errors.push(m),
            Err(e) => return Err(e),
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(bad(errors.join("; "))) }
}

/// `UUIDUtil.STRING_CODEC`.
fn p_uuid(v: &Value) -> R<Uuid> {
    let s = p_str(v)?;
    Uuid::parse_str(s).ok().filter(|_| s.len() <= 36).ok_or_else(|| bad(format!("Invalid UUID {s}: Invalid UUID string: {s}")))
}

/// `PlayerDto`: an id, a name, both or neither.
#[derive(Clone, Debug, Default)]
struct PlayerDto {
    id: Option<Uuid>,
    name: Option<String>,
}

impl PlayerDto {
    fn read(v: &Value) -> R<PlayerDto> {
        let o = p_obj(v)?;
        Ok(PlayerDto { id: opt(o, "id").map(p_uuid).transpose()?, name: opt(o, "name").map(|n| p_str(n).map(str::to_string)).transpose()? })
    }

    fn json(&self) -> String {
        let mut o = Obj::new();
        if let Some(id) = self.id {
            o = o.str("id", &id.to_string());
        }
        o.opt_str("name", self.name.as_deref()).done()
    }
}

/// `Message`: a literal or a translatable text with plain string arguments.
fn p_message(v: &Value) -> R<Option<Text>> {
    let o = p_obj(v)?;
    let literal = opt(o, "literal").map(p_str).transpose()?;
    let key = opt(o, "translatable").map(p_str).transpose()?;
    // lenientOptionalFieldOf: a broken list counts as none.
    let params: Option<Vec<String>> = opt(o, "translatableParams").and_then(|p| p.as_array()).and_then(|a| a.iter().map(|s| s.as_str().map(str::to_string)).collect());
    Ok(match (key, literal) {
        (Some(k), _) => Some(match params {
            Some(args) => Text::tr(k, args.into_iter().map(Text::plain).collect()),
            None => Text::key(k),
        }),
        (None, Some(l)) => Some(Text::plain(l.to_string())),
        (None, None) => None,
    })
}

/// `ExtraCodecs.INSTANT_ISO8601` (`DateTimeFormatter.ISO_INSTANT`): seconds since 1970, with
/// Java's error texts for what it refuses.
fn p_instant(v: &Value) -> R<i64> {
    let s = p_str(v)?;
    parse_instant(s).map_err(bad)
}

pub(in crate::game::sim) fn parse_instant(s: &str) -> Result<i64, String> {
    let b = s.as_bytes();
    let fail = |i: usize| format!("Text '{s}' could not be parsed at index {i}");
    let mut i = 0;
    let digits = |i: &mut usize, min: usize, max: usize| -> Result<i64, String> {
        let start = *i;
        while *i < b.len() && *i - start < max && b[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i - start < min {
            return Err(fail(start));
        }
        Ok(s[start..*i].parse::<i64>().unwrap_or(0))
    };
    let lit = |i: &mut usize, c: u8| -> Result<(), String> {
        if b.get(*i).is_some_and(|x| x.eq_ignore_ascii_case(&c)) {
            *i += 1;
            Ok(())
        } else {
            Err(fail(*i))
        }
    };
    let neg = match b.first() {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut year = digits(&mut i, 4, 10)?;
    if neg {
        year = -year;
    }
    lit(&mut i, b'-')?;
    let month = digits(&mut i, 2, 2)?;
    lit(&mut i, b'-')?;
    let day = digits(&mut i, 2, 2)?;
    lit(&mut i, b'T')?;
    let hour = digits(&mut i, 2, 2)?;
    lit(&mut i, b':')?;
    let minute = digits(&mut i, 2, 2)?;
    lit(&mut i, b':')?;
    let second = digits(&mut i, 2, 2)?;
    if b.get(i) == Some(&b'.') {
        i += 1;
        digits(&mut i, 0, 9)?;
    }
    let offset = match b.get(i) {
        Some(b'Z' | b'z') => {
            i += 1;
            0
        }
        Some(&c @ (b'+' | b'-')) => {
            i += 1;
            let h = digits(&mut i, 2, 2)?;
            let mut m = 0;
            if b.get(i) == Some(&b':') {
                i += 1;
                m = digits(&mut i, 2, 2)?;
                if b.get(i) == Some(&b':') {
                    i += 1;
                    digits(&mut i, 2, 2)?;
                }
            }
            (h * 3600 + m * 60) * if c == b'-' { -1 } else { 1 }
        }
        _ => return Err(fail(i)),
    };
    if i != b.len() {
        return Err(format!("Text '{s}' could not be parsed, unparsed text found at index {i}"));
    }
    let range = |name: &str, lo: i64, hi: i64, v: i64| if (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("Text '{s}' could not be parsed: Invalid value for {name} (valid values {lo} - {hi}): {v}")) };
    range("MonthOfYear", 1, 12, month)?;
    range("DayOfMonth", 1, 31, day)?;
    range("HourOfDay", 0, 23, hour)?;
    range("MinuteOfHour", 0, 59, minute)?;
    range("SecondOfMinute", 0, 59, second)?;
    Ok(admin::days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second - offset)
}

/// Java's `Objects.hashCode` of an optional string.
fn str_hash(s: Option<&str>) -> i32 {
    s.map_or(0, crate::nbt::java_string_hash)
}

/// `UUID.hashCode`.
fn uuid_hash(u: Uuid) -> i32 {
    let (hi, lo) = u.as_u64_pair();
    let hilo = hi ^ lo;
    ((hilo >> 32) as i32) ^ (hilo as i32)
}

/// A record's `hashCode` (`ObjectMethods`): 31 * h + each component's hash.
fn record_hash(parts: &[i32]) -> i32 {
    parts.iter().fold(0i32, |h, p| h.wrapping_mul(31).wrapping_add(*p))
}

/// `NameAndId.hashCode`.
fn name_id_hash(u: Uuid, name: &str) -> i32 {
    record_hash(&[uuid_hash(u), crate::nbt::java_string_hash(name)])
}

/// `Optional<Instant>.hashCode` for whole seconds.
fn instant_hash(secs: Option<i64>) -> i32 {
    secs.map_or(0, |s| (s ^ ((s as u64) >> 32) as i64) as i32)
}

/// Items in the order a Java `HashSet` built from them in this order iterates.
fn hash_set_order<T>(v: &mut Vec<T>, hash: impl Fn(&T) -> i32) {
    let cap = crate::nbt::java_table_size(v.len());
    crate::nbt::java_hash_sort(v, cap, hash);
}

/// A user ban as the management protocol states one (`UserBan`): player, reason, source,
/// expiry.
#[derive(Clone, Debug, PartialEq)]
struct Ban {
    uuid: Uuid,
    name: String,
    reason: Option<String>,
    source: String,
    expires: Option<i64>,
}

impl Ban {
    fn hash(&self) -> i32 {
        record_hash(&[name_id_hash(self.uuid, &self.name), str_hash(self.reason.as_deref()), crate::nbt::java_string_hash(&self.source), instant_hash(self.expires)])
    }
    fn entry(&self) -> BanEntry {
        BanEntry { target: self.name.clone(), uuid: Some(self.uuid), created: now_date(), source: self.source.clone(), expires: self.expires.map(date_text), reason: self.reason.clone() }
    }
    fn of(b: &BanEntry) -> Option<Ban> {
        Some(Ban { uuid: b.uuid?, name: b.target.clone(), reason: b.reason.clone(), source: b.source.clone(), expires: b.expires.as_deref().and_then(admin::date_secs) })
    }
}

/// An IP ban as stated (`IpBan`).
#[derive(Clone, Debug, PartialEq)]
struct IpBan {
    ip: String,
    reason: Option<String>,
    source: String,
    expires: Option<i64>,
}

impl IpBan {
    fn hash(&self) -> i32 {
        record_hash(&[crate::nbt::java_string_hash(&self.ip), str_hash(self.reason.as_deref()), crate::nbt::java_string_hash(&self.source), instant_hash(self.expires)])
    }
    fn entry(&self) -> BanEntry {
        BanEntry { target: self.ip.clone(), uuid: None, created: now_date(), source: self.source.clone(), expires: self.expires.map(date_text), reason: self.reason.clone() }
    }
    fn of(b: &BanEntry) -> IpBan {
        IpBan { ip: b.target.clone(), reason: b.reason.clone(), source: b.source.clone(), expires: b.expires.as_deref().and_then(admin::date_secs) }
    }
}

/// Guava `InetAddresses.isInetAddress`: an IPv4 or IPv6 literal.
fn is_ip(s: &str) -> bool {
    s.parse::<std::net::IpAddr>().is_ok()
}

/// The common fields of the ban DTOs: reason, source, expires.
fn ban_fields(o: &Map<String, Value>) -> R<(Option<String>, String, Option<i64>)> {
    let reason = opt(o, "reason").map(|r| p_str(r).map(str::to_string)).transpose()?;
    let source = opt(o, "source").map(|r| p_str(r).map(str::to_string)).transpose()?.unwrap_or_else(|| BAN_SOURCE.into());
    let expires = opt(o, "expires").map(p_instant).transpose()?;
    Ok((reason, source, expires))
}

impl Sim {
    /// Run one management method (its name without `minecraft:`) with its parameter; the
    /// result is JSON text.
    pub(in crate::game::sim) fn management(&mut self, method: &str, param: Option<Value>, conn: u32) -> RpcResult {
        let p = param.unwrap_or(Value::Null);
        let log = |msg: String| log::info!("RPC Connection #{conn}: {msg}");
        match method {
            "allowlist" => Ok(self.rpc_allowlist()),
            "allowlist/set" => {
                let wanted = p_list(&p, PlayerDto::read)?;
                let mut users: Vec<(Uuid, String)> = Vec::new();
                for d in &wanted {
                    if let Some(u) = self.rpc_user(d) {
                        if !users.contains(&u) {
                            users.push(u);
                        }
                    }
                }
                let mut current: Vec<(Uuid, String)> = self.cmd.admin.whitelist.clone();
                hash_set_order(&mut users, |(u, n)| name_id_hash(*u, n));
                hash_set_order(&mut current, |(u, n)| name_id_hash(*u, n));
                for (u, n) in current.iter().filter(|c| !users.contains(c)) {
                    log(format!("Remove player '{}' from allowlist", name_id(*u, n)));
                    self.admin_disallow(*u, n);
                }
                for (u, n) in users.iter().filter(|c| !current.contains(c)) {
                    log(format!("Add player '{}' to allowlist", name_id(*u, n)));
                    self.admin_allow(*u, n);
                }
                log("Kick unlisted players".into());
                self.kick_unlisted();
                Ok(self.rpc_allowlist())
            }
            "allowlist/add" => {
                for d in p_list(&p, PlayerDto::read)? {
                    if let Some((u, n)) = self.rpc_user(&d) {
                        log(format!("Add player '{}' to allowlist", name_id(u, &n)));
                        self.admin_allow(u, &n);
                    }
                }
                Ok(self.rpc_allowlist())
            }
            "allowlist/remove" => {
                for d in p_list(&p, PlayerDto::read)? {
                    if let Some((u, n)) = self.rpc_user(&d) {
                        log(format!("Remove player '{}' from allowlist", name_id(u, &n)));
                        self.admin_disallow(u, &n);
                    }
                }
                log("Kick unlisted players".into());
                self.kick_unlisted();
                Ok(self.rpc_allowlist())
            }
            "allowlist/clear" => {
                log("Clear allowlist".into());
                self.admin_clear_allowlist();
                Ok(self.rpc_allowlist())
            }
            "bans" => Ok(self.rpc_bans()),
            "bans/add" | "bans/set" => {
                let dtos = p_list(&p, |v| {
                    let o = p_obj(v)?;
                    let player = PlayerDto::read(field(o, "player")?)?;
                    let (reason, source, expires) = ban_fields(o)?;
                    Ok((player, reason, source, expires))
                })?;
                let mut bans: Vec<Ban> = Vec::new();
                for (player, reason, source, expires) in dtos {
                    if let Some((uuid, name)) = self.rpc_user(&player) {
                        bans.push(Ban { uuid, name, reason, source, expires });
                    }
                }
                if method == "bans/add" {
                    for b in bans {
                        log(format!("Add player '{}' to banlist. Reason: '{}'", b.name, b.reason.as_deref().unwrap_or("Banned by an operator.")));
                        self.admin_ban(b.entry());
                        self.rpc_kick_uuid(b.uuid, Text::key("multiplayer.disconnect.banned"));
                    }
                } else {
                    let mut wanted = bans;
                    wanted.dedup();
                    let mut current: Vec<Ban> = self.cmd.admin.bans.iter().filter_map(Ban::of).collect();
                    hash_set_order(&mut wanted, Ban::hash);
                    hash_set_order(&mut current, Ban::hash);
                    for b in current.iter().filter(|b| !wanted.contains(b)) {
                        log(format!("Remove player '{}' from banlist", name_id(b.uuid, &b.name)));
                        self.admin_pardon(b.uuid, &b.name);
                    }
                    for b in wanted.iter().filter(|b| !current.contains(b)) {
                        log(format!("Add player '{}' to banlist. Reason: '{}'", b.name, b.reason.as_deref().unwrap_or("Banned by an operator.")));
                        self.admin_ban(b.entry());
                        self.rpc_kick_uuid(b.uuid, Text::key("multiplayer.disconnect.banned"));
                    }
                }
                Ok(self.rpc_bans())
            }
            "bans/remove" => {
                for d in p_list(&p, PlayerDto::read)? {
                    if let Some((u, n)) = self.rpc_user(&d) {
                        log(format!("Remove player '{}' from banlist", name_id(u, &n)));
                        self.admin_pardon(u, &n);
                    }
                }
                Ok(self.rpc_bans())
            }
            "bans/clear" => {
                self.admin_clear_bans();
                Ok(self.rpc_bans())
            }
            "ip_bans" => Ok(self.rpc_ip_bans()),
            "ip_bans/add" => {
                let dtos = p_list(&p, |v| {
                    let o = p_obj(v)?;
                    let player = opt(o, "player").map(PlayerDto::read).transpose()?;
                    let ip = opt(o, "ip").map(|i| p_str(i).map(str::to_string)).transpose()?;
                    let (reason, source, expires) = ban_fields(o)?;
                    Ok((player, ip, reason, source, expires))
                })?;
                let mut kick: Vec<i32> = Vec::new();
                for (player, ip, reason, source, expires) in dtos {
                    let ip = match ip.filter(|i| is_ip(i)) {
                        Some(ip) => Some(ip),
                        None => player.and_then(|d| self.rpc_online(&d)).and_then(|id| self.cmd.ips.get(&id)).map(|a| a.to_string()),
                    };
                    let Some(ip) = ip else { continue };
                    log(format!("Add ip '{ip}' to ban list"));
                    self.admin_ban_ip(IpBan { ip: ip.clone(), reason, source, expires }.entry());
                    kick.extend(self.rpc_with_address(&ip));
                }
                for id in kick {
                    self.kick(id, Text::key("multiplayer.disconnect.ip_banned"));
                }
                Ok(self.rpc_ip_bans())
            }
            "ip_bans/set" => {
                let dtos = p_list(&p, |v| {
                    let o = p_obj(v)?;
                    let ip = p_str(field(o, "ip")?)?.to_string();
                    let (reason, source, expires) = ban_fields(o)?;
                    Ok(IpBan { ip, reason, source, expires })
                })?;
                let mut wanted: Vec<IpBan> = Vec::new();
                for b in dtos.into_iter().filter(|b| is_ip(&b.ip)) {
                    if !wanted.contains(&b) {
                        wanted.push(b);
                    }
                }
                let mut current: Vec<IpBan> = self.cmd.admin.ip_bans.iter().map(IpBan::of).collect();
                hash_set_order(&mut wanted, IpBan::hash);
                hash_set_order(&mut current, IpBan::hash);
                for b in current.iter().filter(|b| !wanted.contains(b)) {
                    log(format!("Remove ip '{}' from ban list", b.ip));
                    self.admin_pardon_ip(&b.ip);
                }
                let added: Vec<IpBan> = wanted.iter().filter(|b| !current.contains(b)).cloned().collect();
                for b in &added {
                    log(format!("Add ip '{}' to ban list", b.ip));
                    self.admin_ban_ip(b.entry());
                }
                for b in &added {
                    for id in self.rpc_with_address(&b.ip) {
                        self.kick(id, Text::key("multiplayer.disconnect.ip_banned"));
                    }
                }
                Ok(self.rpc_ip_bans())
            }
            "ip_bans/remove" => {
                for ip in p_list(&p, |v| p_str(v).map(str::to_string))? {
                    log(format!("Remove ip '{ip}' from ban list"));
                    self.admin_pardon_ip(&ip);
                }
                Ok(self.rpc_ip_bans())
            }
            "ip_bans/clear" => {
                log("Clear ip ban list".into());
                self.admin_clear_ip_bans();
                Ok(self.rpc_ip_bans())
            }
            "players" => Ok(array(self.rpc_players().into_iter().map(|(_, u, n)| player_json(u, &n)))),
            "players/kick" => {
                let dtos = p_list(&p, |v| {
                    let o = p_obj(v)?;
                    let player = PlayerDto::read(field(o, "player")?)?;
                    let message = opt(o, "message").map(p_message).transpose()?.flatten();
                    Ok((player, message))
                })?;
                let mut kicked = Vec::new();
                for (d, message) in dtos {
                    if let Some(id) = self.rpc_online(&d) {
                        log(format!("Remove player '{}'", self.players.get(&id).map(|p| p.snap.name.to_string()).unwrap_or_default()));
                        self.kick(id, message.unwrap_or_else(|| Text::key("multiplayer.disconnect.kicked")));
                        kicked.push(d.json());
                    }
                }
                Ok(array(kicked))
            }
            "operators" => Ok(self.rpc_operators()),
            "operators/add" | "operators/set" => {
                let dtos = p_list(&p, |v| {
                    let o = p_obj(v)?;
                    let player = PlayerDto::read(field(o, "player")?)?;
                    let level = opt(o, "permissionLevel").map(p_int).transpose()?.map(|l| l.clamp(0, 4) as u8);
                    let bypass = opt(o, "bypassesPlayerLimit").map(p_bool).transpose()?;
                    Ok((player, level, bypass))
                })?;
                let mut ops = Vec::new();
                for (d, level, bypass) in dtos {
                    if let Some((u, n)) = self.rpc_user(&d) {
                        ops.push((u, n, level, bypass));
                    }
                }
                if method == "operators/add" {
                    for (u, n, level, bypass) in ops {
                        log(format!("Op '{}'", name_id(u, &n)));
                        self.admin_op(u, &n, level, bypass);
                    }
                } else {
                    // Vanilla compares (player, level, bypass) records; levels hash by
                    // identity there, so the order of the changes is not repeatable.
                    let mut wanted: Vec<(Uuid, String, Option<u8>, Option<bool>)> = Vec::new();
                    for o in ops {
                        if !wanted.contains(&o) {
                            wanted.push(o);
                        }
                    }
                    let current: Vec<(Uuid, String, Option<u8>, Option<bool>)> = self.cmd.admin.ops.iter().map(|o| (o.uuid, o.name.clone(), Some(o.level), Some(o.bypasses_limit))).collect();
                    for (u, n, _, _) in current.iter().filter(|c| !wanted.contains(c)) {
                        log(format!("Deop '{}'", name_id(*u, n)));
                        self.admin_deop(*u, n);
                    }
                    for (u, n, level, bypass) in wanted.iter().filter(|c| !current.contains(c)) {
                        log(format!("Op '{}'", name_id(*u, n)));
                        self.admin_op(*u, n, *level, *bypass);
                    }
                }
                Ok(self.rpc_operators())
            }
            "operators/remove" => {
                for d in p_list(&p, PlayerDto::read)? {
                    if let Some((u, n)) = self.rpc_user(&d) {
                        log(format!("Deop '{}'", name_id(u, &n)));
                        self.admin_deop(u, &n);
                    }
                }
                Ok(self.rpc_operators())
            }
            "operators/clear" => {
                log("Clear operator list".into());
                self.admin_clear_ops();
                Ok(self.rpc_operators())
            }
            "server/status" => Ok(self.rpc_status()),
            "server/save" => {
                let flush = p_bool(&p)?;
                log(format!("Save everything. SuppressLogs: true, flush: {flush}, force: true"));
                self.save_everything();
                Ok("true".into())
            }
            "server/stop" => {
                log("Halt server. WaitForShutdown: false".into());
                self.cmd.control.stop.notify_one();
                Ok("true".into())
            }
            "server/system_message" => {
                let o = p_obj(&p)?;
                let message = p_message(field(o, "message")?)?;
                let overlay = p_bool(field(o, "overlay")?)?;
                // lenientOptionalFieldOf: a broken list counts as none.
                let receivers: Option<Vec<PlayerDto>> = opt(o, "receivingPlayers").and_then(|v| v.as_array()).and_then(|a| a.iter().map(|e| PlayerDto::read(e).ok()).collect());
                let Some(text) = message else { return Ok("false".into()) };
                let targets: Vec<i32> = match &receivers {
                    Some(list) if list.is_empty() => return Ok("false".into()),
                    Some(list) => list.iter().filter_map(|d| self.rpc_online(d)).collect(),
                    None => {
                        log(format!("Broadcast system message (overlay: {overlay}): '{}'", text.to_plain()));
                        self.rpc_players().into_iter().map(|(id, _, _)| id).collect()
                    }
                };
                let text = Arc::new(text);
                for id in targets {
                    if let Some(pl) = self.players.get(&id) {
                        pl.send(Event::Message { text: text.clone(), overlay });
                    }
                }
                Ok("true".into())
            }
            "gamerules" => Ok(array(RULES.iter().filter(|r| enabled(r.0, self.s.features)).map(|r| rule_json(r.0, r.1, self.rules.get(r.0))))),
            "gamerules/update" => {
                let o = p_obj(&p)?;
                let key = p_str(field(o, "key")?)?;
                let id = if key.contains(':') { key.to_string() } else { format!("minecraft:{key}") };
                let i = find(&id).filter(|_| id.starts_with("minecraft:")).ok_or_else(|| bad(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:game_rule]: {id}")))?;
                let (name, is_bool, _) = RULES[i];
                let raw = field(o, "value")?;
                let v = if is_bool {
                    p_bool(raw)? as i32
                } else {
                    let v = p_int(raw)?;
                    let (lo, hi) = rule_bounds(name);
                    if v < lo || hi.is_some_and(|h| v > h) {
                        let range = match hi {
                            Some(h) => format!("[{lo}..{h}]"),
                            None => format!("[{lo}..+\u{221e})"),
                        };
                        return Err(bad(format!("Value must be within range {range}: {v}")));
                    }
                    v
                };
                if !enabled(name, self.s.features) {
                    return Err(RpcError::Internal(Some(format!("Tried to access invalid game rule {id}"))));
                }
                let old = self.rules.get(name);
                self.set_rule(name, v);
                let show = |v: i32| if is_bool { (v != 0).to_string() } else { v.to_string() };
                log(format!("Game rule '{id}' updated from '{}' to '{}'", show(old), show(v)));
                Ok(rule_json(name, is_bool, v))
            }
            m if m.starts_with("serversettings/") => self.rpc_setting(&m["serversettings/".len()..], p, &format!("RPC Connection #{conn}")),
            _ => Err(RpcError::MethodNotFound(format!("Method not found: minecraft:{method}"))),
        }
    }

    /// A server setting: `<name>` reads it, `<name>/set` changes it (and saves flint.toml,
    /// as vanilla saves server.properties). `by` is who does it, for the log.
    pub(in crate::game::sim) fn rpc_setting(&mut self, name: &str, p: Value, by: &str) -> RpcResult {
        use std::sync::atomic::Ordering::Relaxed;
        let (name, set) = match name.strip_suffix("/set") {
            Some(n) => (n, true),
            None => (name, false),
        };
        let save = crate::config::save_setting;
        let log = |what: &str, v: &dyn std::fmt::Display| log::info!("{by}: Set {what} to '{v}'");
        let b = |v: bool| v.to_string();
        let n = |v: i32| v.to_string();
        let c = self.cmd.control.clone();
        Ok(match name {
            "autosave" => {
                if set {
                    let v = p_bool(&p)?;
                    log("autosave", &v);
                    c.no_autosave.store(!v, Relaxed);
                }
                b(!c.no_autosave.load(Relaxed))
            }
            "difficulty" => {
                if set {
                    let s = p_str(&p)?;
                    let d = DIFFICULTIES.iter().position(|x| *x == s).ok_or_else(|| bad(format!("Unknown element name: {s}")))? as u8;
                    log("difficulty", &s);
                    save("difficulty", &crate::config::toml_string(s));
                    let d = if self.cmd.admin.settings.hardcore { 3 } else { d };
                    if self.s.difficulty != d {
                        self.s.difficulty = d;
                        self.tell_difficulty();
                    }
                }
                quote(DIFFICULTIES[self.s.difficulty as usize & 3])
            }
            "enforce_allowlist" | "use_allowlist" => {
                let enforce = name == "enforce_allowlist";
                if set {
                    let v = p_bool(&p)?;
                    log(name, &v);
                    if enforce {
                        self.cmd.admin.settings.enforce_whitelist = v;
                        save("enforce_whitelist", &b(v));
                    } else {
                        self.cmd.admin.settings.white_list = v;
                        save("white_list", &b(v));
                    }
                    self.kick_unlisted();
                }
                b(if enforce { self.cmd.admin.settings.enforce_whitelist } else { self.cmd.admin.settings.white_list })
            }
            "max_players" => {
                if set {
                    let v = p_int(&p)?;
                    log("max players", &v);
                    c.max_players.store(v, Relaxed);
                    self.s.max_players = v.max(0) as usize;
                    save("max_players", &n(v.max(0)));
                }
                n(c.max_players.load(Relaxed))
            }
            "pause_when_empty_seconds" => {
                if set {
                    let v = p_int(&p)?;
                    log("pause when empty seconds", &v);
                    self.s.cmd.pause_when_empty_seconds = v;
                    self.cmd.admin.settings.pause_when_empty_seconds = v;
                    save("pause_when_empty_seconds", &n(v));
                }
                n(self.s.cmd.pause_when_empty_seconds)
            }
            "player_idle_timeout" => {
                if set {
                    let v = p_int(&p)?;
                    log("player idle timeout", &v);
                    self.cmd.admin.settings.player_idle_timeout = v;
                    save("player_idle_timeout", &n(v));
                }
                n(self.cmd.admin.settings.player_idle_timeout)
            }
            "allow_flight" => {
                if set {
                    let v = p_bool(&p)?;
                    log("allow flight", &v);
                    self.cmd.admin.settings.allow_flight = v;
                    save("allow_flight", &b(v));
                }
                b(self.cmd.admin.settings.allow_flight)
            }
            "motd" => {
                if set {
                    let v = p_str(&p)?;
                    log("MOTD", &v);
                    *c.motd.write() = Arc::from(v);
                    save("motd", &crate::config::toml_string(v));
                }
                quote(&c.motd.read())
            }
            "spawn_protection_radius" => {
                if set {
                    let v = p_int(&p)?;
                    log("spawn protection radius", &v);
                    self.cmd.admin.settings.spawn_protection = v;
                    save("spawn_protection", &n(v));
                }
                n(self.cmd.admin.settings.spawn_protection)
            }
            "force_game_mode" => {
                if set {
                    let v = p_bool(&p)?;
                    log("force game mode", &v);
                    self.cmd.admin.settings.force_gamemode = v;
                    save("force_gamemode", &b(v));
                    if v {
                        self.force_game_mode();
                    }
                }
                b(self.cmd.admin.settings.force_gamemode)
            }
            "game_mode" => {
                if set {
                    let s = p_str(&p)?;
                    let g = GAME_TYPES.iter().position(|x| *x == s).ok_or_else(|| bad(format!("Unknown element name: {s}")))? as u8;
                    log("game mode", &s);
                    self.s.gamemode = g;
                    save("gamemode", &crate::config::toml_string(s));
                    if self.cmd.admin.settings.force_gamemode {
                        self.force_game_mode();
                    }
                }
                quote(GAME_TYPES[self.s.gamemode as usize & 3])
            }
            "view_distance" => {
                if set {
                    let v = p_int(&p)?;
                    log("view distance", &v);
                    self.cmd.distances = Some([v, self.cmd.distances.map_or(self.s.simulation_distance, |d| d[1])]);
                    self.new_distances();
                    save("view_distance", &n(v.max(0)));
                }
                n(self.cmd.distances.map_or(self.s.view_distance, |d| d[0]))
            }
            "simulation_distance" => {
                if set {
                    let v = p_int(&p)?;
                    log("simulation distance", &v);
                    self.cmd.distances = Some([self.cmd.distances.map_or(self.s.view_distance, |d| d[0]), v]);
                    self.new_distances();
                    save("simulation_distance", &n(v.max(0)));
                }
                n(self.cmd.distances.map_or(self.s.simulation_distance, |d| d[1]))
            }
            "accept_transfers" => {
                if set {
                    let v = p_bool(&p)?;
                    log("accepts transfers", &v);
                    c.accepts_transfers.store(v, Relaxed);
                    save("accepts_transfers", &b(v));
                }
                b(c.accepts_transfers.load(Relaxed))
            }
            "status_heartbeat_interval" => {
                if set {
                    let v = p_int(&p)?;
                    if c.notify().set_heartbeat(v.max(0) as u32) {
                        log("status heartbeat interval", &v);
                        save("status_heartbeat_interval", &n(v.max(0)));
                    } else {
                        log::info!("{by}: The heartbeat interval was not updated to the new value of {v} seconds as the json rpc server is null or a pre-existing heartbeat failed to get canceled");
                    }
                }
                n(c.notify().heartbeat() as i32)
            }
            "operator_user_permission_level" => {
                if set {
                    let v = p_int(&p)?.clamp(0, 4) as u8;
                    log("operator user permission level", &v);
                    self.cmd.admin.settings.op_permission_level = v;
                    save("op_permission_level", &v.to_string());
                }
                n(self.cmd.admin.settings.op_permission_level as i32)
            }
            "hide_online_players" => {
                if set {
                    let v = p_bool(&p)?;
                    log("hide online players", &v);
                    c.hide_online_players.store(v, Relaxed);
                    save("hide_online_players", &b(v));
                }
                b(c.hide_online_players.load(Relaxed))
            }
            "status_replies" => {
                if set {
                    let v = p_bool(&p)?;
                    log("status replies", &v);
                    c.enable_status.store(v, Relaxed);
                    save("enable_status", &b(v));
                }
                b(c.enable_status.load(Relaxed))
            }
            "entity_broadcast_range" => {
                if set {
                    let v = p_int(&p)?;
                    log("entity broadcast range percentage", &v);
                    self.cmd.admin.settings.entity_broadcast_range_percentage = v;
                    save("entity_broadcast_range_percentage", &n(v));
                }
                n(self.cmd.admin.settings.entity_broadcast_range_percentage)
            }
            _ => return Err(RpcError::MethodNotFound(format!("Method not found: minecraft:serversettings/{name}"))),
        })
    }

    /// The view or simulation distance was set: everyone online is told, whoever joins later is too.
    /// (Chunks run at most as far as they are shown. The real chunks of worlds with surface
    /// chunks beyond them keep their own distance.)
    fn new_distances(&mut self) {
        let Some([view, sim]) = self.cmd.distances else { return };
        if self.worlds.get(Dim::Overworld).far_options().is_none() {
            self.s.view_distance = view.clamp(2, 32);
        }
        self.s.simulation_distance = sim.clamp(2, self.s.view_distance);
        self.broadcast_all(Event::Distances { view: self.s.view_distance, sim: self.s.simulation_distance });
    }

    /// `enforceGameTypeForPlayers`: everyone plays the default game mode.
    fn force_game_mode(&mut self) {
        let g = self.s.gamemode;
        let ids: Vec<i32> = self.players.all_ids().copied().collect();
        for id in ids {
            self.set_gamemode(id, g);
        }
    }

    /// A game rule changed (by /gamerule, the management server or a test): store it, pass
    /// it on to the simulation and clients, and notify.
    pub(in crate::game::sim) fn set_rule(&mut self, name: &str, v: i32) {
        self.rules.set(name, v);
        self.apply_rules();
        self.rule_changed(name, v);
        if let Some(i) = find(name) {
            let is_bool = RULES[i].1;
            self.cmd.control.notify().send("gamerules/updated", || rule_json(name, is_bool, v));
        }
    }

    /// `saveEverything`, as the management server and autosave run it: players, data, then
    /// the chunks between the saving and saved notifications.
    pub(in crate::game::sim) fn save_everything(&mut self) {
        self.save_all_blocking();
        self.save_cmd();
        self.cmd.control.notify().send_bare("server/saving");
        self.worlds.open().iter().for_each(|w| drop(w.save_all()));
        crate::files::settle(true);
        self.cmd.control.notify().send_bare("server/saved");
    }

    /// Everyone online in the order they joined (entity ids grow): (id, uuid, name).
    fn rpc_players(&self) -> Vec<(i32, Uuid, String)> {
        let mut v: Vec<(i32, Uuid, String)> = self.players.all().map(|p| (p.snap.id, p.snap.uuid, p.snap.name.to_string())).collect();
        v.sort_by_key(|p| p.0);
        v
    }

    /// `ServerStateService.status`.
    fn rpc_status(&self) -> String {
        let players: Vec<String> = self.rpc_players().into_iter().map(|(_, u, n)| player_json(u, &n)).collect();
        let mut o = Obj::new().bool("started", true);
        if !players.is_empty() {
            o = o.raw("players", &array(players));
        }
        o.raw("version", &Obj::new().str("name", crate::java::VERSION_NAME).int("protocol", crate::java::PROTOCOL as i64).done()).done()
    }

    fn rpc_allowlist(&self) -> String {
        array(self.cmd.admin.whitelist.iter().map(|(u, n)| player_json(*u, n)))
    }
    fn rpc_bans(&self) -> String {
        array(self.cmd.admin.bans.iter().filter(|b| b.uuid.is_some()).map(user_ban_json))
    }
    fn rpc_ip_bans(&self) -> String {
        array(self.cmd.admin.ip_bans.iter().map(ip_ban_json))
    }
    fn rpc_operators(&self) -> String {
        array(self.cmd.admin.ops.iter().map(op_json))
    }

    /// `MinecraftPlayerListService.getUser`: by id from the user cache (or an online
    /// player), else by name through the cache, made offline when the server is.
    fn rpc_user(&mut self, d: &PlayerDto) -> Option<(Uuid, String)> {
        if let Some(id) = d.id {
            if let Some((n, _)) = self.cmd.admin.cache.iter().find(|(_, u)| *u == id) {
                return Some((id, n.clone()));
            }
            return self.players.all().find(|p| p.snap.uuid == id).map(|p| (id, p.snap.name.to_string()));
        }
        let name = d.name.as_deref()?;
        if let Some((u, real)) = self.cmd.admin.cached_profile(name) {
            return Some((u, real));
        }
        if let Some(p) = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(name)) {
            return Some((p.snap.uuid, p.snap.name.to_string()));
        }
        if self.cmd.admin.settings.online_mode {
            // Vanilla asks Mojang's profile service here; Flint's game thread does not.
            return None;
        }
        let lower = name.to_lowercase();
        let uuid = offline_uuid(&lower);
        self.cmd.admin.remember(uuid, &lower);
        Some((uuid, lower))
    }

    /// `getPlayer(id, name)`: an online player, by id if given, else by name.
    fn rpc_online(&self, d: &PlayerDto) -> Option<i32> {
        match (d.id, &d.name) {
            (Some(u), _) => self.players.all().find(|p| p.snap.uuid == u).map(|p| p.snap.id),
            (None, Some(n)) => self.player_by_name(n),
            _ => None,
        }
    }

    /// Players connected from this address (`getPlayersWithAddress`), in join order.
    pub(in crate::game::sim) fn rpc_with_address(&self, ip: &str) -> Vec<i32> {
        let mut v: Vec<i32> = self.cmd.ips.iter().filter(|(_, a)| a.to_string() == ip).map(|(id, _)| *id).collect();
        v.sort_unstable();
        v
    }

    fn rpc_kick_uuid(&mut self, uuid: Uuid, reason: Text) {
        if let Some(id) = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id) {
            self.kick(id, reason);
        }
    }
}

/// `NameAndId.toString` (a record).
fn name_id(u: Uuid, n: &str) -> String {
    format!("NameAndId[id={u}, name={n}]")
}

/// A typed game rule (`GameRuleUpdate` with its type): type, value, key.
fn rule_json(name: &str, is_bool: bool, v: i32) -> String {
    let o = if is_bool { Obj::new().str("type", "boolean").bool("value", v != 0) } else { Obj::new().str("type", "integer").int("value", v as i64) };
    o.str("key", &format!("minecraft:{name}")).done()
}

/// Vanilla's bounds of the integer game rules: (min, max).
pub(super) fn rule_bounds(name: &str) -> (i32, Option<i32>) {
    match name {
        "fire_spread_radius_around_player" => (-1, None),
        "max_block_modifications" => (1, None),
        "max_minecart_speed" => (1, Some(1000)),
        "max_snow_accumulation_height" => (0, Some(8)),
        _ => (0, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instants_are_read_like_java() {
        assert_eq!(parse_instant("2099-01-02T03:04:05Z"), Ok(4071006245));
        assert_eq!(parse_instant("1970-01-01T01:00:00+01:00"), Ok(0));
        assert_eq!(parse_instant("tomorrow").unwrap_err(), "Text 'tomorrow' could not be parsed at index 0");
        assert_eq!(parse_instant("2099-01-02T03:04:05Zx").unwrap_err(), "Text '2099-01-02T03:04:05Zx' could not be parsed, unparsed text found at index 20");
        assert!(parse_instant("2099-13-02T03:04:05Z").unwrap_err().contains("MonthOfYear"));
        assert_eq!(admin::iso_instant(4071006245), "2099-01-02T03:04:05Z");
        assert_eq!(admin::date_secs(&date_text(4071006245)), Some(4071006245));
        assert_eq!(admin::date_secs("2099-01-02 04:04:05 +0100"), Some(4071006245));
    }

    #[test]
    fn hashes_match_java() {
        // UUID.fromString("40f5db53-a47a-33ee-b1f6-db0e20deded4").hashCode() and the record hash
        // of NameAndId(that, "alice"), from a JShell session.
        let u = Uuid::parse_str("40f5db53-a47a-33ee-b1f6-db0e20deded4").unwrap();
        let (hi, lo) = u.as_u64_pair();
        let hilo = hi ^ lo;
        assert_eq!(uuid_hash(u), ((hilo >> 32) as i32) ^ (hilo as i32));
        assert_eq!(name_id_hash(u, "alice"), uuid_hash(u).wrapping_mul(31).wrapping_add(crate::nbt::java_string_hash("alice")));
        assert_eq!(instant_hash(Some(4071006245)), (4071006245i64 ^ (4071006245i64 >> 32)) as i32);
    }
}
