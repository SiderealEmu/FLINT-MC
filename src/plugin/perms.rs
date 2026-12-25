//! Permissions: named rights such as `gems.give` that plugins ask about, and that the
//! server's owner hands to players and groups in `permissions.json` (next to `ops.json`) or
//! with `/perm`. Plugins declare their nodes with a default (the operator level that has
//! the right when nobody said otherwise), and a plugin command may need one.
//!
//! How a player's right is decided, the first answer winning:
//! 1. the player's own entries,
//! 2. the entries of the player's groups, in the order they were given, each followed by
//!    the groups it inherits from,
//! 3. the entries of the group `default`, which every player is in,
//! 4. the node's default: the operator level that has it (a node nobody declared needs
//!    level 4).
//!
//! Within one set of entries the most specific entry decides: `gems.give` before
//! `gems.*` before `*`, and at the same place a refusal (`-gems.give`) before a grant.
//!
//! Vanilla commands have nodes too, `minecraft.command.<name>`, whose default is the level
//! vanilla asks for. An alias shares its command's node (`/tp` is
//! `minecraft.command.teleport`). Granting one lets a player use the command whatever
//! their level; refusing one takes it from an operator. Inside a command, vanilla's
//! level rules still hold. Entity selectors (`@a`) need level 2 or
//! `minecraft.command.selector`.
//!
//! Players and groups can have values too, words under a name such as `prefix` that say nothing
//! about rights: plugins show them (`{player.prefix}`). The first who has one decides, in the order
//! above.
//!
//! A group a player is in, or a permission of their own, can be theirs for a while only. When that
//! is over stands in the file, by the clock on the wall: it goes by while the server is off, too.

use crate::game::sim::{date_secs, date_text};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The file, in the server's working directory.
pub const FILE: &str = "permissions.json";
/// The group every player is in.
pub const DEFAULT_GROUP: &str = "default";
/// The level an undeclared node needs.
pub const UNDECLARED_LEVEL: u8 = 4;
/// How deep groups may inherit from groups (a loop stops there too).
const MAX_DEPTH: usize = 8;
/// Vanilla commands' nodes: this and the command's name.
pub const VANILLA: &str = "minecraft.command.";
/// `@a` and the like, inside any command. (No command has this name.)
pub const SELECTOR: &str = "minecraft.command.selector";

/// The command a vanilla top-level command name stands for: an alias (`tp`, `tell`, `xp`)
/// gives the command it leads to, any other its own name.
pub fn vanilla_command(tree: &crate::command::tree::Tree, name: &str) -> Option<String> {
    let id = tree.command(name)?;
    let target = tree.node(id).redirect.filter(|&r| tree.node(crate::command::tree::ROOT).children.contains(&r));
    Some(target.map_or_else(|| name.to_string(), |r| tree.node(r).name.to_string()))
}

/// The level vanilla asks for to use one of its commands by name (None: no such command).
fn vanilla_level(name: &str) -> Option<u8> {
    let t = crate::command::tree::tree();
    t.command(name).map(|c| t.node(c).level)
}

/// What is said about a group or a player, by its name.
pub type Values = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub permissions: Vec<String>,
    pub parents: Vec<String>,
    pub values: Values,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// The name last seen, for people reading the file.
    pub name: String,
    pub groups: Vec<String>,
    pub permissions: Vec<String>,
    pub values: Values,
    /// What of these ends by itself, and when, in seconds since 1970.
    pub until: BTreeMap<Given, i64>,
}

/// Something a player was given. In the file it is `group vip`, or the permission as it stands.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Given {
    Group(String),
    Permission(String),
}

impl Given {
    fn read(text: &str) -> Given {
        text.strip_prefix("group ").map_or_else(|| Given::Permission(text.into()), |g| Given::Group(g.into()))
    }
}

impl std::fmt::Display for Given {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Given::Group(g) => write!(f, "group {g}"),
            Given::Permission(p) => f.write_str(p),
        }
    }
}

impl Member {
    pub fn has(&self, what: &Given) -> bool {
        match what {
            Given::Group(g) => self.groups.contains(g),
            Given::Permission(p) => self.permissions.contains(p),
        }
    }

    pub fn give(&mut self, what: &Given) {
        if !self.has(what) {
            match what {
                Given::Group(g) => self.groups.push(g.clone()),
                Given::Permission(p) => self.permissions.push(p.clone()),
            }
        }
    }

    pub fn take(&mut self, what: &Given) {
        match what {
            Given::Group(g) => self.groups.retain(|x| x != g),
            Given::Permission(p) => self.permissions.retain(|x| x != p),
        }
    }
}

/// The longest that something is given for: a hundred years.
const LONGEST: i64 = 100 * 365 * 86400;

/// A time as an owner writes it, in seconds: `30d`, `2h`, `1w3d`, `90s`.
pub fn span(text: &str) -> Option<i64> {
    let mut all = 0i64;
    let mut rest = text;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let n: i64 = rest[..digits].parse().ok()?;
        let unit = match rest.as_bytes()[digits].to_ascii_lowercase() {
            b's' => 1,
            b'm' => 60,
            b'h' => 3600,
            b'd' => 86400,
            b'w' => 7 * 86400,
            _ => return None,
        };
        all = all.checked_add(n.checked_mul(unit)?)?;
        rest = &rest[digits + 1..];
    }
    (1..=LONGEST).contains(&all).then_some(all)
}

/// How long that is, in the largest unit that says it well.
pub fn long(secs: i64) -> String {
    let (n, unit) = match secs {
        ..120 => (secs.max(0), "second"),
        120..7200 => (secs / 60, "minute"),
        7200..172_800 => (secs / 3600, "hour"),
        _ => (secs / 86400, "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// A node a plugin declared.
#[derive(Clone, Debug, PartialEq)]
pub struct Declared {
    pub plugin: String,
    pub description: String,
    pub level: u8,
}

#[derive(Debug, Default)]
pub struct Permissions {
    file: Option<PathBuf>,
    pub groups: BTreeMap<String, Group>,
    pub players: BTreeMap<Uuid, Member>,
    /// Nodes plugins declared, by node.
    pub declared: BTreeMap<String, Declared>,
    /// When the first thing of somebody's ends.
    next: Option<i64>,
}

/// Whether a node is well formed: dot-separated parts of lowercase letters, digits, `-`
/// and `_`, the last of which may be `*`; or `*` alone.
pub fn valid_node(node: &str) -> bool {
    if node == "*" {
        return true;
    }
    let parts: Vec<&str> = node.split('.').collect();
    // A leading `-` marks a refusal in the file, so no node starts with one.
    node.len() <= 128
        && !node.starts_with('-')
        && parts.iter().enumerate().all(|(i, p)| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'))
                || (*p == "*" && i == parts.len() - 1 && i > 0)
        })
}

/// A group name: lowercase letters, digits, `-` and `_`.
pub fn valid_group(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// So many bytes a value may have.
pub const LONGEST_VALUE: usize = 1024;

/// Whether a group or a player can have this value: its name is a word's, and it is one line.
pub fn valid_value(key: &str, value: &str) -> bool {
    super::fill::valid(key) && value.len() <= LONGEST_VALUE && !value.contains(['\n', '\r'])
}

/// What one set of entries says about a node: Some(true) granted, Some(false) refused,
/// None when no entry matches.
pub fn decide(entries: &[String], node: &str) -> Option<bool> {
    // Candidates from the most specific: the node, then `a.b.*`, `a.*`, `*`.
    let mut candidates = vec![node.to_string()];
    let mut rest = node;
    while let Some(i) = rest.rfind('.') {
        rest = &rest[..i];
        candidates.push(format!("{rest}.*"));
    }
    candidates.push("*".into());
    for c in &candidates {
        let refused = entries.iter().any(|e| e.strip_prefix('-') == Some(c.as_str()));
        if refused {
            return Some(false);
        }
        if entries.iter().any(|e| e == c) {
            return Some(true);
        }
    }
    None
}

impl Permissions {
    /// Read `permissions.json` from `dir` (a missing file is an empty one).
    pub fn load(dir: &Path) -> Permissions {
        let file = dir.join(FILE);
        let mut p = Permissions { file: Some(file.clone()), ..Default::default() };
        let text = match crate::files::read_text(&file) {
            Ok(t) => t,
            Err(_) => return p,
        };
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("{} is not valid JSON ({e}); starting without permissions", file.display());
                return p;
            }
        };
        let strings = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str()).map(str::to_string).collect()).unwrap_or_default()
        };
        let values = |v: Option<&Value>| -> Values {
            v.and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
        };
        if let Some(groups) = v.get("groups").and_then(Value::as_object) {
            for (name, g) in groups {
                let g = Group { permissions: strings(g.get("permissions")), parents: strings(g.get("parents")), values: values(g.get("values")) };
                p.groups.insert(name.to_ascii_lowercase(), g);
            }
        }
        if let Some(players) = v.get("players").and_then(Value::as_object) {
            for (uuid, m) in players {
                let Ok(uuid) = Uuid::parse_str(uuid) else {
                    log::warn!("{}: \"{uuid}\" is not a player's UUID; skipping it", file.display());
                    continue;
                };
                let name = m.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                let mut until = BTreeMap::new();
                for (what, when) in values(m.get("until")) {
                    match date_secs(&when) {
                        Some(when) => drop(until.insert(Given::read(&what), when)),
                        None => log::warn!("{}: \"{when}\" is not a time such as 2027-01-31 18:00:00 +0000; {name} keeps {what}", file.display()),
                    }
                }
                let m = Member { name, groups: strings(m.get("groups")), permissions: strings(m.get("permissions")), values: values(m.get("values")), until };
                p.players.insert(uuid, m);
            }
        }
        p.tidy();
        p
    }

    /// Write the file back (after `/perm` changed something).
    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let with = |mut v: Value, values: &Values| {
            if !values.is_empty() {
                v["values"] = json!(values);
            }
            v
        };
        let mut groups = Map::new();
        for (name, g) in &self.groups {
            groups.insert(name.clone(), with(json!({"permissions": g.permissions, "parents": g.parents}), &g.values));
        }
        let mut players = Map::new();
        for (uuid, m) in &self.players {
            let mut told = with(json!({"name": m.name, "groups": m.groups, "permissions": m.permissions}), &m.values);
            if !m.until.is_empty() {
                told["until"] = m.until.iter().map(|(what, when)| (what.to_string(), Value::String(date_text(*when)))).collect::<Map<_, _>>().into();
            }
            players.insert(uuid.to_string(), told);
        }
        let text = serde_json::to_string_pretty(&json!({"groups": groups, "players": players})).unwrap_or_default();
        if let Err(e) = crate::files::write(file, text.into_bytes()) {
            log::warn!("could not save {}: {e}", file.display());
        }
    }

    /// Whether a player has a right. `level`: their operator level.
    pub fn has(&self, uuid: Uuid, level: u8, node: &str) -> bool {
        if let Some(m) = self.players.get(&uuid) {
            if let Some(v) = decide(&m.permissions, node) {
                return v;
            }
            let mut seen = Vec::new();
            for g in &m.groups {
                if let Some(v) = self.group_decides(g, node, 0, &mut seen) {
                    return v;
                }
            }
        }
        if let Some(v) = self.group_decides(DEFAULT_GROUP, node, 0, &mut Vec::new()) {
            return v;
        }
        level >= self.default_level(node)
    }

    /// The operator level that has a node when nobody said otherwise.
    pub fn default_level(&self, node: &str) -> u8 {
        if node == SELECTOR {
            return 2;
        }
        if let Some(name) = node.strip_prefix(VANILLA) {
            return vanilla_level(name).unwrap_or(UNDECLARED_LEVEL);
        }
        self.declared.get(node).map_or(UNDECLARED_LEVEL, |d| d.level)
    }

    fn group_decides(&self, name: &str, node: &str, depth: usize, seen: &mut Vec<String>) -> Option<bool> {
        if depth > MAX_DEPTH || seen.iter().any(|s| s == name) {
            return None;
        }
        seen.push(name.to_string());
        let g = self.groups.get(name)?;
        if let Some(v) = decide(&g.permissions, node) {
            return Some(v);
        }
        g.parents.iter().find_map(|p| self.group_decides(p, node, depth + 1, seen))
    }

    /// What is said about a player under this name: about them, or else about the first of their
    /// groups (or of those it inherits from) that says something, `default` last.
    pub fn value(&self, uuid: Uuid, key: &str) -> Option<&str> {
        let own = self.players.get(&uuid);
        if let Some(v) = own.and_then(|m| m.values.get(key)) {
            return Some(v);
        }
        let mut seen = Vec::new();
        let groups = own.into_iter().flat_map(|m| &m.groups).map(String::as_str).chain([DEFAULT_GROUP]);
        groups.into_iter().find_map(|g| self.group_value(g, key, 0, &mut seen))
    }

    fn group_value(&self, name: &str, key: &str, depth: usize, seen: &mut Vec<String>) -> Option<&str> {
        if depth > MAX_DEPTH || seen.iter().any(|s| s == name) {
            return None;
        }
        seen.push(name.to_string());
        let g = self.groups.get(name)?;
        g.values.get(key).map(String::as_str).or_else(|| g.parents.iter().find_map(|p| self.group_value(p, key, depth + 1, seen)))
    }

    /// Note the nodes the plugins declared (replacing the last list).
    pub fn set_declared(&mut self, list: BTreeMap<String, Declared>) {
        self.declared = list;
    }

    /// The groups a player is in, as `/perm` shows them (always ending with `default`).
    pub fn groups_of(&self, uuid: Uuid) -> Vec<String> {
        let mut out: Vec<String> = self.players.get(&uuid).map(|m| m.groups.clone()).unwrap_or_default();
        if !out.iter().any(|g| g == DEFAULT_GROUP) {
            out.push(DEFAULT_GROUP.into());
        }
        out
    }

    /// The member entry of a player, made when it is first needed.
    pub fn member(&mut self, uuid: Uuid, name: &str) -> &mut Member {
        let m = self.players.entry(uuid).or_default();
        if !name.is_empty() {
            m.name = name.to_string();
        }
        m
    }

    /// Take a group away, also from its players and from the groups that inherit from it. False:
    /// nobody has said anything about one of that name.
    pub fn remove_group(&mut self, name: &str) -> bool {
        let mut had = self.groups.remove(name).is_some();
        let lists = self.players.values_mut().map(|m| &mut m.groups).chain(self.groups.values_mut().map(|g| &mut g.parents));
        for list in lists {
            let n = list.len();
            list.retain(|g| g != name);
            had |= list.len() < n;
        }
        had
    }

    /// Whether something of somebody's is over.
    pub fn over(&self, now: i64) -> bool {
        self.next.is_some_and(|n| n <= now)
    }

    /// Take from everybody what is over: who that was, and what.
    pub fn end(&mut self, now: i64) -> Vec<(String, Given)> {
        let mut over = Vec::new();
        for m in self.players.values_mut() {
            for what in m.until.extract_if(.., |_, when| *when <= now).map(|(what, _)| what).collect::<Vec<_>>() {
                m.take(&what);
                over.push((m.name.clone(), what));
            }
        }
        self.tidy();
        over
    }

    /// Drop entries that say nothing any more.
    pub fn tidy(&mut self) {
        for m in self.players.values_mut().filter(|m| !m.until.is_empty()) {
            let until = std::mem::take(&mut m.until);
            m.until = until.into_iter().filter(|(what, _)| m.has(what)).collect();
        }
        self.next = self.players.values().flat_map(|m| m.until.values()).min().copied();
        self.players.retain(|_, m| !m.groups.is_empty() || !m.permissions.is_empty() || !m.values.is_empty());
        self.groups.retain(|name, g| name == DEFAULT_GROUP || !g.permissions.is_empty() || !g.parents.is_empty() || !g.values.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn vanilla_commands_have_nodes_at_their_own_levels() {
        let p = Permissions::default();
        assert_eq!(p.default_level("minecraft.command.time"), 2);
        assert_eq!(p.default_level("minecraft.command.help"), 0);
        assert_eq!(p.default_level("minecraft.command.stop"), 4);
        assert_eq!(p.default_level("minecraft.command.no_such_command"), UNDECLARED_LEVEL);
        let t = crate::command::tree::tree();
        assert_eq!(vanilla_command(t, "tp").as_deref(), Some("teleport"));
        assert_eq!(vanilla_command(t, "xp").as_deref(), Some("experience"));
        assert_eq!(vanilla_command(t, "w").as_deref(), Some("msg"));
        assert_eq!(vanilla_command(t, "time").as_deref(), Some("time"));
        // `execute run` leads back to the top, not to a command: execute is its own.
        assert_eq!(vanilla_command(t, "execute").as_deref(), Some("execute"));
        let u = Uuid::from_u128(7);
        let mut p = Permissions::default();
        p.member(u, "Helper").permissions = s(&["minecraft.command.time", "-minecraft.command.help"]);
        assert!(p.has(u, 0, "minecraft.command.time"));
        assert!(!p.has(u, 4, "minecraft.command.help"));
        assert!(!p.has(u, 0, "minecraft.command.weather"));
        assert!(p.has(u, 2, "minecraft.command.weather"));
    }

    #[test]
    fn players_read_and_see_the_vanilla_commands_their_permissions_give() {
        use crate::command::{args::ParseCtx, dispatch, tree::tree};
        let mut pl = crate::plugin::Plugins::default();
        let u = Uuid::from_u128(9);
        pl.perms.member(u, "Helper").permissions = s(&["minecraft.command.teleport", "-minecraft.command.help"]);
        // The alias goes with its command.
        assert_eq!(pl.vanilla_changes(u, 0), ["+teleport", "+tp", "-help"]);
        let own = pl.own_tree(u, 0).expect("a tree of their own");
        let level0 = ParseCtx::new(0);
        assert!(dispatch::parse(tree(), "tp Steve 1 2 3", &level0).is_err());
        assert!(dispatch::parse(&own, "tp Steve 1 2 3", &level0).is_ok());
        assert!(dispatch::parse(&own, "teleport 1 2 3", &level0).is_ok());
        assert!(dispatch::parse(tree(), "help", &level0).is_ok());
        assert!(dispatch::parse(&own, "help", &level0).is_err());
        // Vanilla's rules inside the command still hold: selectors need level 2.
        assert!(dispatch::parse(&own, "tp @s 1 2 3", &level0).is_err());
        // What their client is told.
        let has = |t: &crate::command::tree::Tree, word: &[u8]| t.java_packet(0).windows(word.len()).any(|w| w == word);
        let sent = pl.tree_for(u, 0).expect("a tree of their own");
        assert!(has(&sent, b"teleport") && !has(tree(), b"teleport"));
        assert!(!pl.perms.has(u, 0, SELECTOR) && pl.perms.has(u, 2, SELECTOR));
        assert!(dispatch::parse(&own, "tp @s 1 2 3", &level0.with_selectors(true)).is_ok());
        // Taken from an operator.
        let op = Uuid::from_u128(10);
        pl.perms.member(op, "Op").permissions = s(&["-minecraft.command.stop"]);
        let own = pl.own_tree(op, 4).expect("a tree of their own");
        assert!(dispatch::parse(&own, "stop", &ParseCtx::new(4)).is_err());
        assert!(dispatch::parse(&own, "time set day", &ParseCtx::new(4)).is_ok());
        // Nobody else gets a tree of their own.
        assert!(pl.own_tree(Uuid::from_u128(11), 2).is_none());
        assert!(pl.tree_for(Uuid::from_u128(11), 2).is_none());
    }

    #[test]
    fn times_as_owners_write_them() {
        let spans = ["30d", "12h", "1w3d", "90S", "1d12h30m"].map(|t| span(t).unwrap());
        assert_eq!(spans, [2_592_000, 43_200, 864_000, 90, 131_400]);
        for wrong in ["", "30", "d", "3 d", "-3d", "3y", "0s", "99999999999999999999d", "9223372036854775807w"] {
            assert_eq!(span(wrong), None, "{wrong}");
        }
        assert_eq!([1, 119, 120, 7199, 7200, 172_800].map(long), ["1 second", "119 seconds", "2 minutes", "119 minutes", "2 hours", "2 days"]);
    }

    #[test]
    fn nodes_and_the_most_specific_entry() {
        for ok in ["gems.give", "gems.*", "*", "my-plugin.admin.reload", "a_b.c1"] {
            assert!(valid_node(ok), "{ok}");
        }
        for bad in ["", "Gems.give", "gems..give", ".gems", "gems.", "*.give", "gems.*.give", "gems give", "-gems.give"] {
            assert!(!valid_node(bad), "{bad}");
        }
        assert_eq!(decide(&s(&["gems.give"]), "gems.give"), Some(true));
        assert_eq!(decide(&s(&["gems.*"]), "gems.give"), Some(true));
        assert_eq!(decide(&s(&["gems.*"]), "gems"), None);
        assert_eq!(decide(&s(&["*", "-gems.*"]), "gems.give"), Some(false));
        assert_eq!(decide(&s(&["-gems.*", "gems.give"]), "gems.give"), Some(true), "the exact node is more specific");
        assert_eq!(decide(&s(&["gems.give", "-gems.give"]), "gems.give"), Some(false), "a refusal at the same place wins");
        assert_eq!(decide(&s(&["gems.give"]), "gems.take"), None);
        assert_eq!(decide(&s(&["*"]), "anything.at.all"), Some(true));
    }

    #[test]
    fn players_groups_defaults_and_the_file() {
        let dir = std::env::temp_dir().join(format!("flint-perms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (steve, alex, op) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let mut p = Permissions::load(&dir);
        p.set_declared(BTreeMap::from([
            ("gems.use".to_string(), Declared { plugin: "gems".into(), description: String::new(), level: 0 }),
            ("gems.give".to_string(), Declared { plugin: "gems".into(), description: String::new(), level: 2 }),
        ]));
        // Nobody said anything: the declared defaults, and level 4 for the rest.
        assert!(p.has(steve, 0, "gems.use"));
        assert!(!p.has(steve, 0, "gems.give") && p.has(op, 2, "gems.give"));
        assert!(!p.has(op, 3, "warden.reload") && p.has(op, 4, "warden.reload"));
        // Groups, inheritance (with a loop) and the default group.
        let values = |list: &[(&str, &str)]| -> Values { list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
        p.groups.insert("default".into(), Group { permissions: s(&["-gems.use"]), parents: vec![], values: values(&[("prefix", "§7"), ("chat", "grey")]) });
        p.groups.insert("vip".into(), Group { permissions: s(&["gems.give"]), parents: s(&["builder"]), values: values(&[("prefix", "§6VIP ")]) });
        p.groups.insert("builder".into(), Group { permissions: s(&["build.*"]), parents: s(&["vip"]), values: values(&[("prefix", "§2B "), ("homes", "5")]) });
        p.member(steve, "Steve").groups.push("vip".into());
        p.member(alex, "Alex").permissions.push("-build.wand".into());
        p.member(alex, "Alex").groups.push("builder".into());
        assert!(!p.has(steve, 0, "gems.use"), "the default group refuses it");
        assert!(p.has(steve, 0, "gems.give") && p.has(steve, 0, "build.wand"), "own group, and the group it inherits from");
        assert!(!p.has(alex, 0, "build.wand") && p.has(alex, 0, "build.fill"), "a player's own refusal comes first");
        assert!(p.has(alex, 0, "gems.give"), "builder inherits vip");
        assert!(!p.has(op, 4, "gems.use"), "the default group even over operators");
        assert_eq!(p.groups_of(steve), vec!["vip".to_string(), "default".to_string()]);
        // What is said about them, in the same order.
        p.member(alex, "Alex").values.insert("nick".into(), "Lexi".into());
        assert_eq!(["prefix", "homes", "chat", "nick"].map(|k| p.value(steve, k)), [Some("§6VIP "), Some("5"), Some("grey"), None]);
        assert_eq!(["prefix", "nick"].map(|k| p.value(alex, k)), [Some("§2B "), Some("Lexi")]);
        assert_eq!(p.value(op, "prefix"), Some("§7"));
        assert!(valid_value("prefix", "") && !valid_value("Prefix", "a") && !valid_value("a", "b\nc"));
        // Saved and read back the same.
        p.save();
        let back = Permissions::load(&dir);
        assert_eq!((back.groups.clone(), back.players.clone()), (p.groups.clone(), p.players.clone()));
        assert_eq!(back.players[&steve].name, "Steve");
        // A broken file is read as an empty one.
        std::fs::write(dir.join(FILE), "{ nope").unwrap();
        assert!(Permissions::load(&dir).players.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
