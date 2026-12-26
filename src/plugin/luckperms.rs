//! `/perm import`: who comes from a server with LuckPerms brings along its groups, ranks and players, as `/lp export` writes
//! them (`{"groups": {"vip": {"nodes": [..]}}, "users": {"<uuid>": {"username": .., "nodes": [..]}}}`, mostly gzipped).
//! What Flint has no place for is counted, so that the owner hears of it.

use super::perms::{DEFAULT_GROUP, Given, Group, Member, Permissions, Values, valid_group, valid_node, valid_value};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The largest file that is read, unpacked.
const LARGEST: u64 = 256 << 20;

/// What was in such a file.
#[derive(Default, Debug)]
pub struct Moved {
    pub groups: BTreeMap<String, Group>,
    pub players: BTreeMap<Uuid, Member>,
    /// Entries that hold on one server or in one world only.
    pub elsewhere: usize,
    /// What a whole group has for a while only.
    pub for_a_while: usize,
    /// Entries that say something Flint does not know (a pattern, say).
    pub unknown: usize,
    pub tracks: usize,
}

/// Everything about one group or player.
#[derive(Default)]
struct Held {
    permissions: Vec<String>,
    groups: Vec<String>,
    values: Values,
    /// How much a prefix counts beside others.
    ranks: BTreeMap<String, i64>,
    weight: i64,
    until: BTreeMap<Given, i64>,
}

/// The file that is meant: the one of that name in the server's folder or in LuckPerms' own, or the newest export there is.
pub fn find(server: &Path, plugins: &Path, name: Option<&str>) -> Option<PathBuf> {
    let theirs = plugins.join("LuckPerms");
    let Some(name) = name else {
        let files = std::fs::read_dir(theirs).ok()?.flatten().map(|e| e.path());
        let exports = files.filter(|f| f.to_str().is_some_and(|f| f.ends_with(".json.gz") || f.ends_with(".json")) && f.is_file());
        return exports.max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok());
    };
    // (Nothing outside of the server's folder.)
    if Path::new(name).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let places = [server.join(name), theirs.join(name)];
    let named = places.iter().flat_map(|p| ["", ".json.gz", ".json"].map(|end| PathBuf::from(format!("{}{end}", p.display()))));
    named.into_iter().find(|f| f.is_file())
}

/// Reads an export. `now`: what is over by then stays behind.
pub fn read(file: &[u8], now: i64) -> Result<Moved, String> {
    let mut text = Vec::new();
    let unpacked = match file.starts_with(&[0x1f, 0x8b]) {
        true => flate2::read::MultiGzDecoder::new(file).take(LARGEST).read_to_end(&mut text),
        false => file.take(LARGEST).read_to_end(&mut text),
    };
    unpacked.map_err(|e| format!("it cannot be unpacked: {e}"))?;
    let all: Value = serde_json::from_slice(&text).map_err(|e| format!("it is no JSON: {e}"))?;
    let part = |name: &str| all[name].as_object();
    if part("groups").is_none() && part("users").is_none() {
        return Err("there are no groups and no users in it, as LuckPerms writes them with /lp export".into());
    }
    let mut out = Moved { tracks: part("tracks").map_or(0, Map::len), ..Default::default() };
    let mut weights = BTreeMap::new();
    let mut groups = BTreeMap::new();
    for (name, about) in part("groups").into_iter().flatten() {
        let held = out.held(about, now, true);
        let name = group(name);
        weights.insert(name.clone(), held.weight);
        groups.insert(name, held);
    }
    // The group that counts for more is asked first.
    let in_order = |mut groups: Vec<String>, own: &str| {
        groups.retain(|g| g != own && g != DEFAULT_GROUP);
        groups.sort_by_key(|g| -weights.get(g).copied().unwrap_or(0));
        groups
    };
    for (name, held) in groups {
        let parents = in_order(held.groups, &name);
        out.groups.insert(name, Group { permissions: held.permissions, parents, values: held.values });
    }
    for (uuid, about) in part("users").into_iter().flatten() {
        let Ok(uuid) = Uuid::parse_str(uuid) else { continue };
        let mut held = out.held(about, now, false);
        held.until.remove(&Given::Group(DEFAULT_GROUP.into()));
        let name = about["username"].as_str().unwrap_or("").to_string();
        let groups = in_order(held.groups, "");
        if !(groups.is_empty() && held.permissions.is_empty() && held.values.is_empty()) {
            out.players.insert(uuid, Member { name, groups, permissions: held.permissions, values: held.values, until: held.until });
        }
    }
    Ok(out)
}

impl Moved {
    fn held(&mut self, about: &Value, now: i64, whole_group: bool) -> Held {
        let mut held = Held::default();
        for node in about["nodes"].as_array().into_iter().flatten() {
            let Some(key) = node["key"].as_str() else { continue };
            let until = node["expiry"].as_i64();
            if until.is_some_and(|until| until <= now) {
                continue;
            }
            // (`server=global` is anywhere.)
            let places = node["context"].as_object();
            if places.into_iter().flatten().any(|(kind, place)| !(kind == "server" && place == "global")) {
                self.elsewhere += 1;
            } else if whole_group && until.is_some() {
                self.for_a_while += 1;
            } else if held.take(key, node["value"].as_bool().unwrap_or(true), until).is_none() {
                self.unknown += 1;
            }
        }
        held
    }
}

impl Held {
    /// One entry. None if it means nothing here.
    fn take(&mut self, key: &str, yes: bool, until: Option<i64>) -> Option<()> {
        // (Those after the kind are written with `\.` where the text itself has a dot.)
        let parts = split(key);
        let given = match &parts[..] {
            [kind, name] if kind == "group" => yes.then(|| Given::Group(group(name)))?,
            [kind, n] if kind == "weight" => {
                self.weight = self.weight.max(n.parse().ok()?);
                return Some(());
            }
            [kind, rank, text @ ..] if (kind == "prefix" || kind == "suffix") && !text.is_empty() => {
                let rank: i64 = rank.parse().ok()?;
                if self.ranks.get(kind).is_none_or(|had| rank > *had) {
                    self.value(kind, &text.join("."))?;
                    self.ranks.insert(kind.clone(), rank);
                }
                return Some(());
            }
            [kind, name, text @ ..] if kind == "meta" && !text.is_empty() => return self.value(&name.to_lowercase(), &text.join(".")),
            [kind, text @ ..] if kind == "displayname" && !text.is_empty() => return self.value(kind, &text.join(".")),
            _ => {
                let node = key.to_lowercase();
                valid_node(&node).then(|| Given::Permission(if yes { node } else { format!("-{node}") }))?
            }
        };
        let list = match &given {
            Given::Group(g) => (&mut self.groups, g),
            Given::Permission(p) => (&mut self.permissions, p),
        };
        let had = list.0.contains(list.1);
        if !had {
            list.0.push(list.1.clone());
        }
        // (Of two times the longer one counts, and for good is the longest.)
        match until {
            Some(until) if !had => drop(self.until.insert(given, until)),
            Some(until) => drop(self.until.entry(given).and_modify(|u| *u = until.max(*u))),
            None => drop(self.until.remove(&given)),
        }
        Some(())
    }

    fn value(&mut self, key: &str, text: &str) -> Option<()> {
        let text = colours(text);
        valid_value(key, &text).then(|| drop(self.values.insert(key.into(), text)))
    }
}

/// The parts of an entry, between its dots.
fn split(key: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut all = key.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '\\' if all.peek().is_some_and(|c| matches!(c, '.' | '/' | '-' | '$' | '\\')) => parts.last_mut().unwrap().extend(all.next()),
            '.' => parts.push(String::new()),
            c => parts.last_mut().unwrap().push(c),
        }
    }
    parts
}

/// A group's name, with `_` for what a name of Flint's cannot have.
fn group(name: &str) -> String {
    let fine = |c: char| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' { c } else { '_' };
    let name: String = name.to_lowercase().chars().map(fine).take(32).collect();
    if valid_group(&name) { name } else { "_".into() }
}

/// `&6`, `&#ffaa00`, `<#ffaa00>` and `&x&f&f&a&a&0&0` as the colour codes both editions have.
fn colours(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let is_mark = |at: usize| all.get(at).is_some_and(|c| matches!(c, '&' | '§'));
    let hex = |from: usize, step: usize| -> Option<char> {
        let digits: Option<String> = (0..6).map(|i| all.get(from + i * step).copied().filter(char::is_ascii_hexdigit)).collect();
        crate::text::nearest_code(&format!("#{}", digits?))
    };
    let mut out = String::new();
    let mut at = 0;
    while at < all.len() {
        let next = all.get(at + 1).copied().unwrap_or(' ');
        let (code, long) = match all[at] {
            '&' | '§' if next == '#' => (hex(at + 2, 1), 8),
            '&' | '§' if next.eq_ignore_ascii_case(&'x') && (0..6).all(|i| is_mark(at + 2 + i * 2)) => (hex(at + 3, 2), 14),
            '&' | '§' => (Some(next.to_ascii_lowercase()).filter(|c| matches!(c, '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')), 2),
            '<' if next == '#' && all.get(at + 8) == Some(&'>') => (hex(at + 2, 1), 9),
            _ => (None, 1),
        };
        match code {
            Some(code) => {
                out.extend(['§', code]);
                at += long;
            }
            None => {
                out.push(all[at]);
                at += 1;
            }
        }
    }
    out
}

impl Permissions {
    /// Adds what came from there to what is here, which counts where both say something.
    pub fn add(&mut self, moved: Moved) {
        fn more(to: &mut Vec<String>, from: Vec<String>) {
            from.into_iter().for_each(|x| {
                if !to.contains(&x) {
                    to.push(x)
                }
            });
        }
        fn values(to: &mut Values, from: Values) {
            from.into_iter().for_each(|(key, text)| drop(to.entry(key).or_insert(text)));
        }
        for (name, from) in moved.groups {
            let to = self.groups.entry(name).or_default();
            more(&mut to.permissions, from.permissions);
            more(&mut to.parents, from.parents);
            values(&mut to.values, from.values);
        }
        for (uuid, from) in moved.players {
            let to = self.players.entry(uuid).or_default();
            if to.name.is_empty() {
                to.name = from.name;
            }
            to.until.extend(from.until.into_iter().filter(|(what, _)| match what {
                Given::Group(g) => !to.groups.contains(g),
                Given::Permission(p) => !to.permissions.contains(p),
            }));
            more(&mut to.groups, from.groups);
            more(&mut to.permissions, from.permissions);
            values(&mut to.values, from.values);
        }
        self.tidy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn export() -> Value {
        json!({
            "metadata": { "generatedBy": "Console", "generatedAt": "2026-12-26 10:00:00 UTC" },
            "groups": {
                "default": { "nodes": [
                    { "type": "permission", "key": "essentials.Home", "value": true },
                    { "type": "regex_permission", "key": "r=essentials\\.(a|b)", "value": true },
                ] },
                "mod": { "nodes": [
                    { "type": "weight", "key": "weight.50", "value": true },
                    { "type": "inheritance", "key": "group.default", "value": true },
                    { "type": "inheritance", "key": "group.helper", "value": true },
                    { "type": "prefix", "key": "prefix.50.&#ffaa00[Mod] &r", "value": true },
                    { "type": "prefix", "key": "prefix.10.old", "value": true },
                    { "type": "permission", "key": "minecraft.command.kick", "value": true },
                    { "type": "permission", "key": "minecraft.command.ban", "value": true, "context": { "world": "world_nether" } },
                    { "type": "permission", "key": "minecraft.command.op", "value": true, "expiry": 2000 },
                ] },
                "helper": { "nodes": [
                    { "type": "weight", "key": "weight.20", "value": true },
                    { "type": "meta", "key": "meta.shop\\.name.v1\\.5", "value": true },
                    { "type": "permission", "key": "gems.*", "value": false, "context": { "server": "global" } },
                ] },
            },
            "tracks": { "staff": { "groups": ["helper", "mod"] } },
            "users": {
                "069a79f4-44e9-4726-a5be-fca90e38aaf5": { "username": "alex", "primaryGroup": "mod", "nodes": [
                    { "type": "inheritance", "key": "group.default", "value": true },
                    { "type": "inheritance", "key": "group.helper", "value": true, "expiry": 5000 },
                    { "type": "inheritance", "key": "group.mod", "value": true },
                    { "type": "permission", "key": "gems.fly", "value": true, "expiry": 900 },
                ] },
                "853c80ef-3c37-49fd-aa49-938b674adae6": { "username": "kim", "nodes": [{ "type": "inheritance", "key": "group.default", "value": true }] },
                "nobody": {},
            },
        })
    }

    #[test]
    fn groups_and_players_come_along() {
        use std::io::Write;
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(export().to_string().as_bytes()).unwrap();
        let moved = read(&packed.finish().unwrap(), 1000).unwrap();
        assert_eq!((moved.elsewhere, moved.for_a_while, moved.unknown, moved.tracks), (1, 1, 1, 1));
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let values = |k: &str, v: &str| Values::from([(k.to_string(), v.to_string())]);
        assert_eq!(moved.groups["default"], Group { permissions: words(&["essentials.home"]), ..Default::default() });
        let helper = Group { permissions: words(&["-gems.*"]), parents: vec![], values: values("shop.name", "v1.5") };
        assert_eq!(moved.groups["helper"], helper);
        let kick = Group { permissions: words(&["minecraft.command.kick"]), parents: words(&["helper"]), values: values("prefix", "§6[Mod] §r") };
        assert_eq!(moved.groups["mod"], kick);
        // The heavier group first; what is over is gone; and who has nothing of their own is not written down.
        let alex = Uuid::parse_str("069a79f4-44e9-4726-a5be-fca90e38aaf5").unwrap();
        let until = BTreeMap::from([(Given::Group("helper".into()), 5000)]);
        let member = Member { name: "alex".into(), groups: words(&["mod", "helper"]), until, ..Default::default() };
        assert_eq!(moved.players, BTreeMap::from([(alex, member)]));

        // What is here already counts.
        let mut here = Permissions::default();
        here.groups.insert("mod".into(), Group { permissions: words(&["gems.give"]), values: values("prefix", "M "), ..Default::default() });
        here.member(alex, "Alex").groups.push("helper".into());
        here.add(moved);
        assert_eq!((here.groups["mod"].permissions.clone(), &here.groups["mod"].values["prefix"][..]), (words(&["gems.give", "minecraft.command.kick"]), "M "));
        let alex = &here.players[&alex];
        assert_eq!((&alex.name[..], alex.groups.clone(), alex.until.len()), ("Alex", words(&["helper", "mod"]), 0));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(read(b"{}", 0).unwrap_err().contains("/lp export"));
        assert!(read(b"[1", 0).unwrap_err().contains("no JSON"));
        assert!(read(&[0x1f, 0x8b, 1, 2], 0).unwrap_err().contains("unpacked"));
        assert!(read(b"{\"users\":[],\"groups\":{\"a\":{\"nodes\":[{},{\"key\":\"\"},{\"key\":\"prefix.x.y\"}]}}}", 0).is_ok_and(|m| m.unknown == 2));
    }

    #[test]
    fn colours_are_codes() {
        for (from, to) in
            [("&6a&zb", "§6a&zb"), ("&x&F&F&5&5&5&5r", "§cr"), ("<#00aa00>g<#1>", "§2g<#1>"), ("a&", "a&"), ("§lé&#12", "§lé&#12"), ("&x&1", "&x§1")]
        {
            assert_eq!(colours(from), to, "{from}");
        }
    }
}
