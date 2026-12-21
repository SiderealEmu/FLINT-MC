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

pub(in crate::game::sim) struct Admin {
    pub settings: CmdSettings,
    dir: PathBuf,
    pub ops: Vec<OpEntry>,
    pub whitelist: Vec<(Uuid, String)>,
    pub bans: Vec<BanEntry>,
    pub ip_bans: Vec<BanEntry>,
    /// Name -> UUID of everyone who has joined (vanilla `usercache.json`).
    pub cache: Vec<(String, Uuid)>,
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
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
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
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} +0000", rem / 3600, rem / 60 % 60, rem % 60)
}

fn read_json(path: &Path) -> Vec<Value> {
    match std::fs::read_to_string(path) {
        Ok(s) => match serde_json::from_str::<Value>(&s) {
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
    if let Err(e) = std::fs::write(path, text) {
        log::warn!("could not save {}: {e}", path.display());
    }
}

fn ban_from(v: &Value, key: &str) -> Option<BanEntry> {
    let target = v.get(key)?.as_str()?.to_string();
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let expires = s("expires").filter(|e| e != "forever");
    Some(BanEntry { target, uuid: s("uuid").and_then(|u| Uuid::parse_str(&u).ok()), created: s("created").unwrap_or_else(now_date), source: s("source").unwrap_or_else(|| "(Unknown)".into()), expires, reason: s("reason") })
}

impl Admin {
    /// Read the lists from `dir` (the server's working directory), creating empty files
    /// like vanilla does.
    pub fn load(world: &Path, settings: CmdSettings) -> Admin {
        // Tests keep their files inside their own world folder.
        let dir = if cfg!(test) { world.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")) };
        Self::load_from(dir, settings)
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
        let cache = read_json(&dir.join("usercache.json")).iter().filter_map(|v| Some((v.get("name")?.as_str()?.to_string(), Uuid::parse_str(v.get("uuid")?.as_str()?).ok()?))).collect();
        let a = Admin { settings, dir, ops, whitelist, bans, ip_bans, cache };
        for (file, empty) in [("ops.json", a.ops.is_empty()), ("whitelist.json", a.whitelist.is_empty()), ("banned-players.json", a.bans.is_empty()), ("banned-ips.json", a.ip_bans.is_empty())] {
            if empty && !a.dir.join(file).exists() {
                write_json(&a.dir.join(file), json!([]));
            }
        }
        a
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
        m.insert("reason".into(), json!(b.reason.clone().unwrap_or_else(|| "Banned by an operator.".into())));
        Value::Object(m)
    }
    pub fn save_bans(&self) {
        write_json(&self.dir.join("banned-players.json"), Value::Array(self.bans.iter().map(|b| Self::ban_json(b, "name")).collect()));
    }
    pub fn save_ip_bans(&self) {
        write_json(&self.dir.join("banned-ips.json"), Value::Array(self.ip_bans.iter().map(|b| Self::ban_json(b, "ip")).collect()));
    }
    fn save_cache(&self) {
        let list: Vec<Value> = self.cache.iter().map(|(n, u)| json!({"name": n, "uuid": u.to_string(), "expiresOn": now_date()})).collect();
        write_json(&self.dir.join("usercache.json"), Value::Array(list));
    }

    fn op(&self, uuid: Uuid, name: &str) -> Option<&OpEntry> {
        self.ops.iter().find(|o| o.uuid == uuid).or_else(|| self.ops.iter().find(|o| o.uuid.is_nil() && o.name.eq_ignore_ascii_case(name)))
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
        self.whitelist.iter().any(|(u, n)| *u == uuid || (u.is_nil() && n.eq_ignore_ascii_case(name)))
    }
    fn ban(&self, uuid: Uuid, name: &str) -> Option<&BanEntry> {
        self.bans.iter().find(|b| b.uuid == Some(uuid) || (b.uuid.is_none() && b.target.eq_ignore_ascii_case(name)))
    }
    fn ip_ban(&self, ip: &str) -> Option<&BanEntry> {
        self.ip_bans.iter().find(|b| b.target == ip)
    }

    /// A known player's real name and UUID by name (any case).
    pub fn cached_profile(&self, name: &str) -> Option<(Uuid, String)> {
        self.cache.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(n, u)| (*u, n.clone()))
    }

    /// Remember a player who joined.
    pub fn remember(&mut self, uuid: Uuid, name: &str) {
        if self.cache.iter().any(|(n, u)| *u == uuid && n == name) {
            return;
        }
        self.cache.retain(|(n, u)| *u != uuid && !n.eq_ignore_ascii_case(name));
        self.cache.insert(0, (name.to_string(), uuid));
        self.cache.truncate(1000);
        self.save_cache();
    }

    /// Vanilla `canPlayerLogin`: the reason a player may not join, if any.
    pub fn login_refusal(&mut self, uuid: Uuid, name: &str, ip: Option<IpAddr>, full: bool) -> Option<Text> {
        self.expire();
        if let Some(b) = self.ban(uuid, name) {
            let mut t = Text::tr("multiplayer.disconnect.banned.reason", vec![b.reason_text()]);
            if let Some(e) = &b.expires {
                t = t.append(Text::tr("multiplayer.disconnect.banned.expiration", vec![Text::plain(e.clone())]));
            }
            return Some(t);
        }
        if self.settings.white_list && !self.is_op(uuid, name) && !self.is_whitelisted(uuid, name) {
            return Some(Text::key("multiplayer.disconnect.not_whitelisted"));
        }
        if let Some(b) = ip.and_then(|ip| self.ip_ban(&ip.to_string())) {
            let mut t = Text::tr("multiplayer.disconnect.banned_ip.reason", vec![b.reason_text()]);
            if let Some(e) = &b.expires {
                t = t.append(Text::tr("multiplayer.disconnect.banned_ip.expiration", vec![Text::plain(e.clone())]));
            }
            return Some(t);
        }
        if full && !self.op(uuid, name).is_some_and(|o| o.bypasses_limit) {
            return Some(Text::key("multiplayer.disconnect.server_full"));
        }
        None
    }

    /// Drop bans whose expiry date has passed (dates compare as text in this format when
    /// both are UTC).
    fn expire(&mut self) {
        let now = now_date();
        let before = (self.bans.len(), self.ip_bans.len());
        self.bans.retain(|b| b.expires.as_ref().is_none_or(|e| !e.ends_with("+0000") || *e > now));
        self.ip_bans.retain(|b| b.expires.as_ref().is_none_or(|e| !e.ends_with("+0000") || *e > now));
        if before.0 != self.bans.len() {
            self.save_bans();
        }
        if before.1 != self.ip_bans.len() {
            self.save_ip_bans();
        }
    }
}

impl Sim {
    /// The name vanilla records as a ban's source (`getTextName`).
    fn text_name(&self, src: &Source) -> String {
        match src.entity {
            Some(id) => self.ent_plain_name(id),
            None => match src.origin {
                Origin::Rcon => "Rcon".into(),
                Origin::Block => self.cb_name().to_plain(),
                _ => "Server".into(),
            },
        }
    }

    pub(in crate::game::sim) fn kick(&mut self, id: i32, reason: Text) {
        if let Some(p) = self.players.get(&id) {
            log::info!("Kicked {}: {}", p.snap.name, reason.to_plain());
            p.send(Event::Kick(Arc::new(reason)));
        }
    }

    pub(super) fn cmd_op(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut count = 0;
        for (uuid, name) in self.arg_profiles(a, "targets", src)? {
            if !self.cmd.admin.is_op(uuid, &name) {
                let level = self.cmd.admin.settings.op_permission_level;
                self.cmd.admin.ops.push(OpEntry { uuid, name: name.clone(), level, bypasses_limit: false });
                self.cmd.admin.save_ops();
                self.ok(src, Text::tr("commands.op.success", vec![t(&name)]), true);
                count += 1;
                if let Some(id) = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id) {
                    self.send_commands(id);
                }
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
            if self.cmd.admin.is_op(uuid, &name) {
                self.cmd.admin.ops.retain(|o| o.uuid != uuid && !(o.uuid.is_nil() && o.name.eq_ignore_ascii_case(&name)));
                self.cmd.admin.save_ops();
                self.ok(src, Text::tr("commands.deop.success", vec![t(&name)]), true);
                count += 1;
                if let Some(id) = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id) {
                    self.send_commands(id);
                }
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
            self.ok(src, Text::tr("commands.kick.success", vec![name, reason.clone()]), true);
            count += 1;
        }
        Ok(count)
    }

    pub(super) fn cmd_ban(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_profiles(a, "targets", src)?;
        let reason = if a.has("reason") { Some(self.arg_message(a, "reason", src)?.to_plain()) } else { None };
        let source = self.text_name(src);
        let mut count = 0;
        for (uuid, name) in targets {
            if self.cmd.admin.ban(uuid, &name).is_some() {
                continue;
            }
            let entry = BanEntry { target: name.clone(), uuid: Some(uuid), created: now_date(), source: source.clone(), expires: None, reason: reason.clone() };
            let why = entry.reason_text();
            self.cmd.admin.bans.push(entry);
            self.cmd.admin.save_bans();
            count += 1;
            self.ok(src, Text::tr("commands.ban.success", vec![Text::plain(name.clone()), why]), true);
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
        self.cmd.admin.ip_bans.push(entry);
        self.cmd.admin.save_ip_bans();
        let hit: Vec<i32> = self.cmd.ips.iter().filter(|(_, a)| a.to_string() == ip).map(|(id, _)| *id).collect();
        self.ok(src, Text::tr("commands.banip.success", vec![t(&ip), why]), true);
        if !hit.is_empty() {
            let names: Vec<Text> = hit.iter().map(|&id| self.display_name(id)).collect();
            self.ok(src, Text::tr("commands.banip.info", vec![t(hit.len()), Text::join(names, ", ")]), true);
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
            self.ok(src, Text::key("commands.banlist.none"), false);
        } else {
            self.ok(src, Text::tr("commands.banlist.list", vec![t(list.len())]), false);
            for b in &list {
                self.ok(src, Text::tr("commands.banlist.entry", vec![t(&b.target), t(&b.source), b.reason_text()]), false);
            }
        }
        Ok(list.len() as i32)
    }

    pub(super) fn cmd_pardon(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut count = 0;
        for (uuid, name) in self.arg_profiles(a, "targets", src)? {
            let before = self.cmd.admin.bans.len();
            self.cmd.admin.bans.retain(|b| !(b.uuid == Some(uuid) || (b.uuid.is_none() && b.target.eq_ignore_ascii_case(&name))));
            if self.cmd.admin.bans.len() != before {
                self.cmd.admin.save_bans();
                count += 1;
                self.ok(src, Text::tr("commands.pardon.success", vec![Text::plain(name)]), true);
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
        let before = self.cmd.admin.ip_bans.len();
        self.cmd.admin.ip_bans.retain(|b| b.target != ip);
        if before == self.cmd.admin.ip_bans.len() {
            return Err(CmdError::key("commands.pardonip.failed"));
        }
        self.cmd.admin.save_ip_bans();
        self.ok(src, Text::tr("commands.pardonip.success", vec![t(&ip)]), true);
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
                self.ok(src, Text::key("commands.whitelist.enabled"), true);
                self.kick_unlisted();
                Ok(1)
            }
            "off" => {
                if !self.cmd.admin.settings.white_list {
                    return Err(CmdError::key("commands.whitelist.alreadyOff"));
                }
                self.cmd.admin.settings.white_list = false;
                self.ok(src, Text::key("commands.whitelist.disabled"), true);
                Ok(1)
            }
            "list" => {
                let names: Vec<String> = self.cmd.admin.whitelist.iter().map(|(_, n)| n.clone()).collect();
                if names.is_empty() {
                    self.ok(src, Text::key("commands.whitelist.none"), false);
                } else {
                    self.ok(src, Text::tr("commands.whitelist.list", vec![t(names.len()), t(names.join(", "))]), false);
                }
                Ok(names.len() as i32)
            }
            "add" => {
                let mut count = 0;
                for (uuid, name) in self.arg_profiles(a, "targets", src)? {
                    if !self.cmd.admin.whitelist.iter().any(|(u, _)| *u == uuid) {
                        self.cmd.admin.whitelist.push((uuid, name.clone()));
                        self.cmd.admin.save_whitelist();
                        self.ok(src, Text::tr("commands.whitelist.add.success", vec![Text::plain(name)]), true);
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
                    let before = self.cmd.admin.whitelist.len();
                    self.cmd.admin.whitelist.retain(|(u, n)| *u != uuid && !(u.is_nil() && n.eq_ignore_ascii_case(&name)));
                    if before != self.cmd.admin.whitelist.len() {
                        self.cmd.admin.save_whitelist();
                        self.ok(src, Text::tr("commands.whitelist.remove.success", vec![Text::plain(name)]), true);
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
                self.cmd.admin = Admin::load_from(dir, settings);
                self.ok(src, Text::key("commands.whitelist.reloaded"), true);
                self.kick_unlisted();
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// With `enforce_whitelist`, players no longer on the whitelist leave.
    fn kick_unlisted(&mut self) {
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
