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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub permissions: Vec<String>,
    pub parents: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// The name last seen, for people reading the file.
    pub name: String,
    pub groups: Vec<String>,
    pub permissions: Vec<String>,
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
        let text = match std::fs::read_to_string(&file) {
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
        if let Some(groups) = v.get("groups").and_then(Value::as_object) {
            for (name, g) in groups {
                p.groups.insert(name.to_ascii_lowercase(), Group { permissions: strings(g.get("permissions")), parents: strings(g.get("parents")) });
            }
        }
        if let Some(players) = v.get("players").and_then(Value::as_object) {
            for (uuid, m) in players {
                let Ok(uuid) = Uuid::parse_str(uuid) else {
                    log::warn!("{}: \"{uuid}\" is not a player's UUID; skipping it", file.display());
                    continue;
                };
                let name = m.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                p.players.insert(uuid, Member { name, groups: strings(m.get("groups")), permissions: strings(m.get("permissions")) });
            }
        }
        p
    }

    /// Write the file back (after `/perm` changed something).
    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut groups = Map::new();
        for (name, g) in &self.groups {
            groups.insert(name.clone(), json!({"permissions": g.permissions, "parents": g.parents}));
        }
        let mut players = Map::new();
        for (uuid, m) in &self.players {
            players.insert(uuid.to_string(), json!({"name": m.name, "groups": m.groups, "permissions": m.permissions}));
        }
        let text = serde_json::to_string_pretty(&json!({"groups": groups, "players": players})).unwrap_or_default();
        if let Err(e) = std::fs::write(file, text) {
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

    /// Drop entries that say nothing any more.
    pub fn tidy(&mut self) {
        self.players.retain(|_, m| !m.groups.is_empty() || !m.permissions.is_empty());
        self.groups.retain(|name, g| name == DEFAULT_GROUP || !g.permissions.is_empty() || !g.parents.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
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
        p.groups.insert("default".into(), Group { permissions: s(&["-gems.use"]), parents: vec![] });
        p.groups.insert("vip".into(), Group { permissions: s(&["gems.give"]), parents: s(&["builder"]) });
        p.groups.insert("builder".into(), Group { permissions: s(&["build.*"]), parents: s(&["vip"]) });
        p.member(steve, "Steve").groups.push("vip".into());
        p.member(alex, "Alex").permissions.push("-build.wand".into());
        p.member(alex, "Alex").groups.push("builder".into());
        assert!(!p.has(steve, 0, "gems.use"), "the default group refuses it");
        assert!(p.has(steve, 0, "gems.give") && p.has(steve, 0, "build.wand"), "own group, and the group it inherits from");
        assert!(!p.has(alex, 0, "build.wand") && p.has(alex, 0, "build.fill"), "a player's own refusal comes first");
        assert!(p.has(alex, 0, "gems.give"), "builder inherits vip");
        assert!(!p.has(op, 4, "gems.use"), "the default group even over operators");
        assert_eq!(p.groups_of(steve), vec!["vip".to_string(), "default".to_string()]);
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
