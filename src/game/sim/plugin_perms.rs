//! `/perm`: the server's owner sees and changes who has which permission
//! (`plugin::perms`, saved in `permissions.json`). Operators of level 4 and the console.

use super::Sim;
use super::commands::Origin;
use crate::plugin::perms::{self, DEFAULT_GROUP, valid_group, valid_node};
use crate::text::Text;
use uuid::Uuid;

const USAGE: &[&str] = &[
    "/perm check <player> <permission>",
    "/perm player <player> [add|remove <permission>]",
    "/perm player <player> group add|remove <group>",
    "/perm group <group> [add|remove <permission>]",
    "/perm group <group> parent add|remove <group>",
    "/perm player <player> set <name> <text> | unset <name>",
    "/perm group <group> set <name> <text> | unset <name>",
    "/perm group <group> delete",
    "/perm groups | nodes | reload",
];

impl Sim {
    pub(super) fn cmd_perm(&mut self, origin: Origin, args: &[String]) {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = match a.as_slice() {
            ["check", who, node] => self.perm_check(who, node),
            ["player", who] => self.perm_show_player(who),
            ["player", who, op @ ("add" | "remove"), node] => self.perm_player_node(who, *op == "add", node),
            ["player", who, "group", op @ ("add" | "remove"), group] => self.perm_player_group(who, *op == "add", group),
            ["player", who, "set", key, text @ ..] if !text.is_empty() => self.perm_player_value(who, key, Some(text.join(" "))),
            ["player", who, "unset", key] => self.perm_player_value(who, key, None),
            ["group", group] => self.perm_show_group(group),
            ["group", group, "delete"] => self.perm_group_delete(group),
            ["group", group, "set", key, text @ ..] if !text.is_empty() => self.perm_group_value(group, key, Some(text.join(" "))),
            ["group", group, "unset", key] => self.perm_group_value(group, key, None),
            ["group", group, op @ ("add" | "remove"), node] => self.perm_group_node(group, *op == "add", node),
            ["group", group, "parent", op @ ("add" | "remove"), parent] => self.perm_group_parent(group, *op == "add", parent),
            ["groups"] => {
                let mut names: Vec<String> = self.plugins.perms.groups.keys().cloned().collect();
                if !names.iter().any(|g| g == DEFAULT_GROUP) {
                    names.insert(0, DEFAULT_GROUP.into());
                }
                Ok(vec![format!("Groups: {}", names.join(", "))])
            }
            ["nodes"] => {
                let p = &self.plugins.perms;
                let mut lines: Vec<String> =
                    p.declared.iter().map(|(node, d)| format!("§e{node}§r ({}, level {}): {}", d.plugin, d.level, d.description)).collect();
                if lines.is_empty() {
                    lines.push("§7No plugin declares a permission".into());
                }
                lines.push(format!("§e{}<command>§r: each vanilla command, at the level vanilla asks for", perms::VANILLA));
                Ok(lines)
            }
            ["reload"] => {
                let declared = std::mem::take(&mut self.plugins.perms.declared);
                self.plugins.perms = perms::Permissions::load(self.cmd.admin.dir());
                self.plugins.perms.set_declared(declared);
                self.plugins.perms_told = Default::default();
                self.perms_changed(false);
                Ok(vec![format!("§aRead {} again", perms::FILE)])
            }
            _ => Err(USAGE.iter().map(|u| format!("§cUsage: {u}")).collect()),
        };
        for line in out.unwrap_or_else(|e| e) {
            self.send_to(origin, Text::plain(line));
        }
    }

    /// A player by name: online, or known from an earlier visit.
    fn perm_target(&self, name: &str) -> Result<(Uuid, String, u8), Vec<String>> {
        if let Some(p) = self.player_by_name(name).and_then(|id| self.players.get(&id)) {
            return Ok((p.snap.uuid, p.snap.name.to_string(), self.cmd.admin.level(p.snap.uuid, &p.snap.name)));
        }
        if let Some((uuid, name)) = self.cmd.admin.cached_profile(name) {
            let level = self.cmd.admin.level(uuid, &name);
            return Ok((uuid, name, level));
        }
        if let Some((uuid, m)) = self.plugins.perms.players.iter().find(|(_, m)| m.name.eq_ignore_ascii_case(name)) {
            return Ok((*uuid, m.name.clone(), self.cmd.admin.level(*uuid, &m.name)));
        }
        Err(vec![format!("§cNo player called {name} has been on this server")])
    }

    fn perm_check(&self, who: &str, node: &str) -> Result<Vec<String>, Vec<String>> {
        let (uuid, name, level) = self.perm_target(who)?;
        let node = node.to_ascii_lowercase();
        if !valid_node(&node) || node.ends_with('*') {
            return Err(vec![format!("§c\"{node}\" is not a permission")]);
        }
        let yes = self.plugins.perms.has(uuid, level, &node);
        Ok(vec![if yes { format!("§a{name} has {node}") } else { format!("§c{name} does not have {node}") }])
    }

    fn perm_show_player(&self, who: &str) -> Result<Vec<String>, Vec<String>> {
        let (uuid, name, level) = self.perm_target(who)?;
        let p = &self.plugins.perms;
        let own = p.players.get(&uuid).map(|m| m.permissions.join(", ")).filter(|s| !s.is_empty()).unwrap_or_else(|| "none".into());
        let values = p.players.get(&uuid).map(|m| said(&m.values)).unwrap_or_default();
        Ok(vec![format!("§e{name}§r (operator level {level}): groups {}; own permissions: {own}{values}", p.groups_of(uuid).join(", "))])
    }

    fn perm_show_group(&self, group: &str) -> Result<Vec<String>, Vec<String>> {
        let group = group.to_ascii_lowercase();
        let g = self.plugins.perms.groups.get(&group).cloned().unwrap_or_default();
        let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
        Ok(vec![format!("§eGroup {group}§r: permissions {}; inherits from {}{}", list(&g.permissions), list(&g.parents), said(&g.values))])
    }

    fn perm_player_node(&mut self, who: &str, add: bool, node: &str) -> Result<Vec<String>, Vec<String>> {
        let (uuid, name, _) = self.perm_target(who)?;
        let node = entry(node)?;
        let m = self.plugins.perms.member(uuid, &name);
        let changed = change(&mut m.permissions, &node, add);
        self.perms_saved(changed);
        Ok(vec![done(changed, add, &node, &name)])
    }

    fn perm_player_group(&mut self, who: &str, add: bool, group: &str) -> Result<Vec<String>, Vec<String>> {
        let (uuid, name, _) = self.perm_target(who)?;
        let group = group_name(group)?;
        if group == DEFAULT_GROUP {
            return Err(vec!["§cEvery player is in the group default".into()]);
        }
        let m = self.plugins.perms.member(uuid, &name);
        let changed = change(&mut m.groups, &group, add);
        self.perms_saved(changed);
        Ok(vec![done(changed, add, &format!("group {group}"), &name)])
    }

    fn perm_group_node(&mut self, group: &str, add: bool, node: &str) -> Result<Vec<String>, Vec<String>> {
        let group = group_name(group)?;
        let node = entry(node)?;
        let g = self.plugins.perms.groups.entry(group.clone()).or_default();
        let changed = change(&mut g.permissions, &node, add);
        self.perms_saved(changed);
        Ok(vec![done(changed, add, &node, &format!("group {group}"))])
    }

    fn perm_group_parent(&mut self, group: &str, add: bool, parent: &str) -> Result<Vec<String>, Vec<String>> {
        let (group, parent) = (group_name(group)?, group_name(parent)?);
        if group == parent {
            return Err(vec!["§cA group cannot inherit from itself".into()]);
        }
        let g = self.plugins.perms.groups.entry(group.clone()).or_default();
        let changed = change(&mut g.parents, &parent, add);
        self.perms_saved(changed);
        Ok(vec![done(changed, add, &format!("what group {parent} has"), &format!("group {group}"))])
    }

    fn perm_player_value(&mut self, who: &str, key: &str, text: Option<String>) -> Result<Vec<String>, Vec<String>> {
        let (uuid, name, _) = self.perm_target(who)?;
        let m = self.plugins.perms.member(uuid, &name);
        let out = set_value(&mut m.values, key, text, &name);
        self.plugins.perms.tidy();
        self.plugins.perms.save();
        out
    }

    fn perm_group_value(&mut self, group: &str, key: &str, text: Option<String>) -> Result<Vec<String>, Vec<String>> {
        let group = group_name(group)?;
        let g = self.plugins.perms.groups.entry(group.clone()).or_default();
        let out = set_value(&mut g.values, key, text, &format!("group {group}"));
        self.plugins.perms.tidy();
        self.plugins.perms.save();
        out
    }

    fn perm_group_delete(&mut self, group: &str) -> Result<Vec<String>, Vec<String>> {
        let group = group_name(group)?;
        let had = self.plugins.perms.remove_group(&group);
        self.perms_saved(had);
        Ok(vec![if had { format!("§aThe group {group} is gone, and nobody is in it any more") } else { format!("§7There is no group {group}") }])
    }

    /// After a change: save the file and give players their command lists again.
    fn perms_saved(&mut self, changed: bool) {
        if changed {
            self.plugins.perms.tidy();
            self.perms_changed(true);
        }
    }

    /// Whether a command's source may use `@` selectors: from level 2, or as a player's
    /// permissions say (`minecraft.command.selector`).
    pub(super) fn may_select(&self, src: &super::commands::Source) -> bool {
        let uuid = if let Origin::Player(id) = src.origin { self.players.get(&id).map(|p| p.snap.uuid) } else { None };
        match uuid {
            Some(uuid) => self.plugins.perms.has(uuid, src.level, crate::plugin::perms::SELECTOR),
            None => src.level >= 2,
        }
    }

    pub(super) fn perms_changed(&mut self, save: bool) {
        if save {
            self.plugins.perms.save();
        }
        self.plugins.permissions_changed();
        for id in self.players.all_ids().copied().collect::<Vec<_>>() {
            self.send_commands(id);
        }
    }
}

/// A permission as `/perm` takes it: a node, or `-node` to take it away.
fn entry(node: &str) -> Result<String, Vec<String>> {
    let node = node.to_ascii_lowercase();
    if valid_node(node.strip_prefix('-').unwrap_or(&node)) {
        Ok(node)
    } else {
        Err(vec![format!("§c\"{node}\" is not a permission (such as gems.give, gems.*, or -gems.give to take it away)")])
    }
}

fn group_name(name: &str) -> Result<String, Vec<String>> {
    let name = name.to_ascii_lowercase();
    if valid_group(&name) { Ok(name) } else { Err(vec![format!("§c\"{name}\" is not a group name (lowercase letters, digits, - and _)")]) }
}

/// What is said about somebody, behind the rest of `/perm`'s line about them.
fn said(values: &perms::Values) -> String {
    let list: Vec<String> = values.iter().map(|(k, v)| format!("{k} \"{v}§r\"")).collect();
    if list.is_empty() { String::new() } else { format!("; {}", list.join(", ")) }
}

/// A text as somebody types it: spaces at its ends stand in quotes, and `&6` is a colour, as Java's
/// chat takes no `§`.
fn typed(text: &str) -> String {
    let text = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
    let mut out = String::with_capacity(text.len() + 4);
    let mut all = text.chars().peekable();
    while let Some(c) = all.next() {
        let code = c == '&' && all.peek().is_some_and(|n| matches!(n, '0'..='9' | 'a'..='f' | 'k'..='o' | 'r'));
        out.push(if code { '§' } else { c });
    }
    out
}

fn set_value(values: &mut perms::Values, key: &str, text: Option<String>, whom: &str) -> Result<Vec<String>, Vec<String>> {
    let Some(text) = text else {
        return Ok(vec![match values.remove(key) {
            Some(_) => format!("§aNothing is said about the {key} of {whom} any more"),
            None => format!("§7{whom} has no {key}"),
        }]);
    };
    let text = typed(&text);
    if !perms::valid_value(key, &text) {
        return Err(vec![format!("§c\"{key}\" is no name for it (lowercase letters, digits, -, _ and dots), or the text is longer than 1024 letters")]);
    }
    values.insert(key.to_string(), text.clone());
    Ok(vec![format!("§aThe {key} of {whom} is \"{text}§a\"")])
}

/// Add or remove an entry; whether anything changed.
fn change(list: &mut Vec<String>, item: &str, add: bool) -> bool {
    let had = list.iter().any(|x| x == item);
    if add && !had {
        list.push(item.to_string());
        true
    } else if !add && had {
        list.retain(|x| x != item);
        true
    } else {
        false
    }
}

fn done(changed: bool, add: bool, what: &str, whom: &str) -> String {
    let refusal;
    let what = match what.strip_prefix('-') {
        Some(node) => {
            refusal = format!("a refusal of {node}");
            refusal.as_str()
        }
        None => what,
    };
    match (changed, add) {
        (true, true) => format!("§aGave {whom} {what}"),
        (true, false) => format!("§aTook {what} from {whom}"),
        (false, true) => format!("§7{whom} already has {what}"),
        (false, false) => format!("§7{whom} does not have {what} to take"),
    }
}
