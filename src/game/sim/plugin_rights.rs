//! Who may come in, who is an operator and how the server is set, as plugins ask for it and
//! change it (plugin API 0.93). The lists and their files are the commands' (`commands::admin`),
//! the settings the management protocol's (`commands::management`), so all three agree.

use super::commands::admin::{BanEntry, OpEntry, date_secs, date_text, now_date, now_secs};
use super::commands::management::{DIFFICULTIES, GAME_TYPES};
use super::*;
use crate::plugin::{self as pl, Ev, News};
use serde_json::Value;
use std::net::IpAddr;

/// The longest a ban with an end lasts: a hundred years.
const LONGEST: u64 = 100 * 365 * 86_400;
/// What a player reads of why they are banned is this long at most.
const MOST_WORDS: usize = 2_000;

/// The settings that are numbers, and what they can be.
const NUMBERS: [(&str, i32, i32); 9] = [
    ("max_players", 0, i32::MAX),
    ("pause_when_empty_seconds", 0, i32::MAX),
    ("player_idle_timeout", 0, i32::MAX),
    ("spawn_protection_radius", 0, i32::MAX),
    ("view_distance", 2, 32),
    ("simulation_distance", 2, 32),
    ("status_heartbeat_interval", 0, i32::MAX),
    ("operator_user_permission_level", 1, 4),
    ("entity_broadcast_range", 10, 1000),
];

/// A ban as plugins see it.
fn api_ban(b: &BanEntry) -> pl::Ban {
    let address = b.uuid.is_none() && b.target.parse::<IpAddr>().is_ok();
    pl::Ban {
        who: b.uuid.map_or_else(|| b.target.clone(), |u| u.to_string()),
        name: b.target.clone(),
        address,
        reason: b.reason.clone(),
        source: b.source.clone(),
        created: date_secs(&b.created).unwrap_or(0),
        until: b.expires.as_deref().and_then(date_secs),
    }
}

fn api_operator(o: &OpEntry) -> pl::Operator {
    pl::Operator { uuid: o.uuid.to_string(), name: o.name.clone(), level: o.level, when_full: o.bypasses_limit }
}

/// The address, written the way the lists have it, if this is one.
fn address(who: &str) -> Option<String> {
    who.trim().parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

/// Whether this is who is meant by a name or a UUID.
fn is(who: &str, uuid: Option<Uuid>, name: &str) -> bool {
    match Uuid::parse_str(who) {
        Ok(asked) => uuid == Some(asked),
        Err(_) => name.eq_ignore_ascii_case(who),
    }
}

impl Sim {
    /// The account a plugin means, whether it was ever here or not. Of two linked accounts it is
    /// the one that plays.
    fn account(&mut self, who: &str) -> Result<(Uuid, String), String> {
        let who = who.trim();
        let known = self.plug_known_player(who).and_then(|k| Some((Uuid::parse_str(&k.uuid).ok()?, k.name)));
        let (uuid, name) = match (known, Uuid::parse_str(who)) {
            (Some(known), _) => known,
            (None, Ok(uuid)) => (uuid, uuid.to_string()),
            (None, Err(_)) => {
                if who.is_empty() || who.chars().count() > 32 || who.chars().any(char::is_control) {
                    return Err(format!("\"{who}\" is no player's name"));
                }
                self.cmd.admin.profile_of(who).ok_or_else(|| format!("nobody called {who} has been here: give their UUID"))?
            }
        };
        Ok(self.as_played(uuid, name))
    }

    pub(super) fn plug_bans(&mut self) -> Vec<pl::Ban> {
        self.cmd.admin.expire();
        let admin = &self.cmd.admin;
        admin.bans.iter().chain(&admin.ip_bans).map(api_ban).collect()
    }

    /// The entry of a banned player or address.
    fn ban_of(&mut self, who: &str) -> Option<BanEntry> {
        self.cmd.admin.expire();
        if let Some(ip) = address(who) {
            return self.cmd.admin.ip_ban(&ip).cloned();
        }
        let who = who.trim();
        let found = |s: &Sim, who: &str| s.cmd.admin.bans.iter().find(|b| is(who, b.uuid, &b.target)).cloned();
        // (Banned as the account they play as, asked for by the other one.)
        found(self, who).or_else(|| {
            let known = self.plug_known_player(who)?;
            let (uuid, _) = self.as_played(Uuid::parse_str(&known.uuid).ok()?, known.name);
            found(self, &uuid.to_string())
        })
    }

    pub(super) fn plug_ban(&mut self, who: &str) -> Option<pl::Ban> {
        self.ban_of(who).as_ref().map(api_ban)
    }

    pub(super) fn plug_add_ban(&mut self, who: &str, reason: Option<String>, seconds: Option<u64>, source: String) -> Result<pl::Ban, String> {
        if seconds == Some(0) {
            return Err("a ban lasts for a second at least".into());
        }
        let reason = reason.filter(|r| !r.trim().is_empty());
        if reason.as_ref().is_some_and(|r| r.chars().count() > MOST_WORDS) {
            return Err(format!("the reason is longer than {MOST_WORDS} characters"));
        }
        let expires = seconds.map(|n| date_text(now_secs() + n.min(LONGEST) as i64));
        let ip = address(who);
        let (uuid, target) = match &ip {
            Some(ip) => (None, ip.clone()),
            None => self.account(who).map(|(uuid, name)| (Some(uuid), name))?,
        };
        let entry = BanEntry { target, uuid, created: now_date(), source, expires, reason };
        let told = api_ban(&entry);
        match (ip, uuid) {
            (Some(ip), _) => {
                self.admin_ban_ip(entry);
                let why = self.cmd.admin.ip_ban_refusal(&ip);
                for id in self.rpc_with_address(&ip) {
                    self.kick(id, why.clone().unwrap_or_default());
                }
            }
            (None, uuid) => {
                let uuid = uuid.unwrap_or_default();
                self.admin_ban(entry);
                let here = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id);
                if let Some(id) = here
                    && let Some(why) = self.cmd.admin.ban_refusal(uuid, &told.name)
                {
                    self.kick(id, why);
                }
            }
        }
        Ok(told)
    }

    pub(super) fn plug_lift_ban(&mut self, who: &str) -> bool {
        match self.ban_of(who) {
            Some(b) if b.uuid.is_none() && address(&b.target).is_some() => self.admin_pardon_ip(&b.target),
            Some(b) => self.admin_pardon(b.uuid.unwrap_or_default(), &b.target),
            None => false,
        }
    }

    /// Somebody of the server's lists.
    fn listed(&self, uuid: Uuid, name: &str) -> pl::KnownPlayer {
        let online = self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.snap.id);
        pl::KnownPlayer { uuid: uuid.to_string(), name: name.to_string(), online }
    }

    pub(super) fn plug_allow_list(&self) -> Vec<pl::KnownPlayer> {
        self.cmd.admin.whitelist.iter().map(|(uuid, name)| self.listed(*uuid, name)).collect()
    }

    pub(super) fn plug_set_allowed(&mut self, who: &str, allowed: bool) -> Result<bool, String> {
        let there = self.cmd.admin.whitelist.iter().find(|(uuid, name)| is(who.trim(), Some(*uuid), name)).cloned();
        let (uuid, name) = match there {
            Some(there) => there,
            None => self.account(who)?,
        };
        if !allowed {
            let gone = self.admin_disallow(uuid, &name);
            self.kick_unlisted();
            return Ok(gone);
        }
        if self.cmd.admin.whitelist.iter().any(|w| w.0 == uuid) {
            return Ok(false);
        }
        self.admin_allow(uuid, &name);
        Ok(true)
    }

    pub(super) fn plug_operators(&self) -> Vec<pl::Operator> {
        self.cmd.admin.ops.iter().map(api_operator).collect()
    }

    pub(super) fn plug_set_operator(&mut self, who: &str, level: u8) -> Result<(), String> {
        if level > 4 {
            return Err(format!("{level} is no operator's level: they go from 1 to 4, and 0 is for none"));
        }
        let there = self.cmd.admin.ops.iter().find(|o| is(who.trim(), Some(o.uuid), &o.name)).map(|o| (o.uuid, o.name.clone()));
        let (uuid, name) = match there {
            Some(there) => there,
            None => self.account(who)?,
        };
        match level {
            0 => _ = self.admin_deop(uuid, &name),
            _ if self.cmd.admin.ops.iter().any(|o| o.uuid == uuid && o.level == level) => {}
            _ => self.admin_op(uuid, &name, Some(level), None),
        }
        Ok(())
    }

    pub(super) fn plug_address(&self, player: i32) -> Option<String> {
        self.cmd.ips.get(&player).map(IpAddr::to_string)
    }

    /// A setting as JSON has it.
    fn setting(&mut self, name: &str) -> Option<Value> {
        // (With `/set` at its end it would be a change.)
        let name = Some(name).filter(|n| !n.contains('/'))?;
        serde_json::from_str(&self.rpc_setting(name, Value::Null, "A plugin").ok()?).ok()
    }

    pub(super) fn plug_setting(&mut self, name: &str) -> Option<String> {
        Some(match self.setting(name)? {
            Value::String(s) => s,
            v => v.to_string(),
        })
    }

    pub(super) fn plug_set_setting(&mut self, plugin: &str, name: &str, value: &str) -> Result<(), String> {
        let wrong = |what: &str| Err(format!("\"{value}\" cannot be the server's {name}: {what}"));
        let value = match self.setting(name).ok_or_else(|| format!("the server has no setting \"{name}\""))? {
            Value::Bool(_) => match value.trim() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => return wrong("it is true or false"),
            },
            Value::Number(_) => {
                let (_, least, most) = NUMBERS.into_iter().find(|n| n.0 == name).unwrap_or(("", 0, i32::MAX));
                match value.trim().parse::<i32>() {
                    Ok(n) if (least..=most).contains(&n) => n.into(),
                    _ if most == i32::MAX => return wrong(&format!("it is a number from {least} on")),
                    _ => return wrong(&format!("it is a number from {least} to {most}")),
                }
            }
            _ if name == "motd" => value.into(),
            _ => {
                let of = if name == "difficulty" { &DIFFICULTIES } else { &GAME_TYPES };
                if !of.contains(&value.trim()) {
                    return wrong(&format!("it is one of {}", of.join(", ")));
                }
                value.trim().into()
            }
        };
        self.rpc_setting(&format!("{name}/set"), value, &format!("The plugin {plugin}")).map(drop).map_err(|e| format!("{e:?}"))
    }

    /// Plugins hear of a ban, or of its end.
    pub(super) fn plugin_ban(&mut self, entry: &BanEntry, lifted: bool) {
        if self.plugins.subscribed(Ev::Ban) {
            self.plugins.news.push(News::Ban(api_ban(entry), lifted));
        }
    }

    /// Plugins hear who is on the allow list now, or off it.
    pub(super) fn plugin_allowed(&mut self, uuid: Uuid, name: &str, allowed: bool) {
        if self.plugins.subscribed(Ev::Allow) {
            let who = self.listed(uuid, name);
            self.plugins.news.push(News::Allow(who, allowed));
        }
    }

    /// Plugins hear of an operator who had another level before (0 for none, and 0 now for one who
    /// is none any more).
    pub(super) fn plugin_operator(&mut self, entry: &OpEntry, level: u8, was: u8) {
        if level != was && self.plugins.subscribed(Ev::Operator) {
            self.plugins.news.push(News::Operator(pl::Operator { level, ..api_operator(entry) }, was));
        }
    }
}
