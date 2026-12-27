//! What there is on this server, for plugins to list: the names of a registry, its tags, the
//! commands (API 0.137).

use super::{KnownCommand, Plugins, content};
use crate::command::tree::{ROOT, Tree};
use crate::command::{dispatch::smart_usage, suggest};
use crate::data::{blocks, generated, items, start_files};
use crate::game::{loot, particle, wire};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The registries besides those of data packs (`start_files::REGISTRIES`).
const OTHERS: [&str; 18] = [
    "advancement",
    "attribute",
    "block",
    "block_entity_type",
    "custom_stat",
    "entity_type",
    "fluid",
    "item",
    "item_modifier",
    "loot_table",
    "mob_effect",
    "particle_type",
    "point_of_interest_type",
    "potion",
    "predicate",
    "recipe",
    "sound_event",
    "villager_profession",
];

/// The names of all there is of a kind: the game's own first, then by id those that plugins and
/// data packs bring.
pub fn registry(kind: &str) -> Result<Vec<String>, String> {
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let full = |n: &&str| if n.contains(':') { n.to_string() } else { format!("minecraft:{n}") };
    let own = content::get();
    let mut out: Vec<String> = match kind {
        "block" => blocks::registry().blocks.iter().map(|b| b.id().into_owned()).collect(),
        "item" => generated::ITEM_NAMES.iter().map(full).chain(own.into_iter().flat_map(|c| &c.items).map(|i| i.id.clone())).collect(),
        "particle_type" => particle::NAMES.iter().map(full).chain(own.into_iter().flat_map(|c| c.particles()).map(|p| p.id.clone())).collect(),
        "sound_event" => wire::sound_names().iter().map(full).chain(own.into_iter().flat_map(|c| c.sounds()).map(|s| s.id.clone())).collect(),
        "mob_effect" => items::MOB_EFFECTS.iter().map(full).collect(),
        "potion" => items::POTION_TYPES.iter().map(full).collect(),
        "block_entity_type" => generated::BLOCK_ENTITY_TYPES.iter().map(full).collect(),
        "custom_stat" => crate::game::stats::CUSTOM_NAMES.iter().map(full).collect(),
        "villager_profession" => crate::game::mob::kinds::villager::PROFESSIONS.iter().map(full).collect(),
        "fluid" => ["empty", "flowing_water", "water", "flowing_lava", "lava"].iter().map(full).collect(),
        "loot_table" | "item_modifier" | "predicate" => loot::ids(kind),
        _ if OTHERS.contains(&kind) => suggest::registry(kind),
        _ => {
            // (`biome` for `worldgen/biome`, as a tag's kind is called.)
            let folder = start_files::REGISTRIES.iter().find(|r| r.strip_prefix("worldgen/").unwrap_or(r) == kind || **r == kind);
            suggest::registry(folder.ok_or_else(|| {
                let mut all: Vec<&str> = OTHERS.into_iter().chain(start_files::REGISTRIES.iter().map(|r| r.strip_prefix("worldgen/").unwrap_or(r))).collect();
                all.sort_unstable();
                format!("there is no registry {kind}; there are {}", all.join(", "))
            })?)
        }
    };
    let games = out.iter().filter(|n| n.starts_with("minecraft:")).count();
    out.sort_by_key(|n| !n.starts_with("minecraft:"));
    out[games..].sort_unstable();
    out.dedup();
    Ok(out)
}

impl Plugins {
    /// The commands there are, or those that a player may use: the tree they get (none: vanilla's)
    /// and their level.
    pub fn known_commands(&self, theirs: Option<(Option<Arc<Tree>>, u8)>) -> Vec<KnownCommand> {
        let (tree, level) = theirs.unwrap_or_else(|| (self.tree.clone(), 4));
        let tree = tree.as_deref().unwrap_or_else(|| crate::command::tree::tree());
        let mut out: BTreeMap<(String, Option<String>), KnownCommand> = BTreeMap::new();
        for &c in &tree.node(ROOT).children {
            let node = tree.node(c);
            if node.hidden || node.level > level {
                continue;
            }
            let theirs = self.commands.get(node.name).filter(|_| node.of_plugin());
            // The name it has first, where this is another one for it.
            let first = match theirs {
                Some(i) => {
                    let here = |name: &str| self.commands.get(name).is_some_and(|o| (o.plugin, &o.main) == (i.plugin, &i.main));
                    if here(&i.main) { i.main.clone() } else { format!("{}:{}", i.id, i.main) }
                }
                None => tree.node(node.redirect.filter(|&r| r != ROOT).unwrap_or(c)).name.to_string(),
            };
            let known = out.entry((first.clone(), theirs.map(|i| i.id.clone()))).or_insert_with(|| {
                let usage = match theirs {
                    Some(i) => i.usage.lines().map(str::to_string).collect(),
                    None => {
                        let at = tree.command(&first).unwrap_or(c);
                        let parts = smart_usage(tree, at, level);
                        if parts.is_empty() { vec![format!("/{first}")] } else { parts.iter().map(|p| format!("/{first} {p}")).collect() }
                    }
                };
                KnownCommand {
                    name: first.clone(),
                    aliases: Vec::new(),
                    description: node.description.as_deref().unwrap_or("").into(),
                    usage,
                    plugin: theirs.map(|i| i.id.clone()),
                }
            });
            if node.name != first {
                known.aliases.push(node.name.into());
            }
        }
        out.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every registry there is a name for has something in it, and says each name once.
    #[test]
    fn every_registry_tells_its_names() {
        let folders = start_files::REGISTRIES.iter().map(|r| r.strip_prefix("worldgen/").unwrap_or(r));
        let mut empty = Vec::new();
        for name in OTHERS.into_iter().chain(folders) {
            let all = registry(name).unwrap_or_else(|e| panic!("{name}: {e}"));
            // (Advancements are there once some world was opened.)
            if all.is_empty() && name != "advancement" {
                empty.push(name);
            }
            assert!(all.iter().all(|n| n.contains(':') && !n.contains("minecraft:minecraft")), "{name}: {all:?}");
            let mut once = all.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), all.len(), "{name}");
        }
        // (There only where plugins or data packs bring some. What dimensions there are the world says.)
        assert_eq!(empty, ["item_modifier", "biome_look", "dimension_crossing", "dimension"]);
    }

    #[test]
    fn names_are_whole_and_the_plugins_among_them() {
        let has = |kind: &str, name: &str| registry(kind).unwrap().iter().any(|n| n == name);
        assert!(has("block", "minecraft:air") && has("block", "minecraft:stone"));
        assert!(has("minecraft:item", "minecraft:diamond_sword") && has("entity_type", "minecraft:pig"));
        assert!(has("sound_event", "minecraft:entity.pig.ambient") && has("particle_type", "minecraft:flame"));
        assert!(has("biome", "minecraft:plains") && has("worldgen/biome", "minecraft:plains") && has("enchantment", "minecraft:mending"));
        // (The blocks of plugins that all tests have come last.)
        let blocks = registry("block").unwrap();
        let games = blocks.iter().filter(|n| n.starts_with("minecraft:")).count();
        assert!(games < blocks.len() && blocks[games..].iter().all(|n| n.starts_with("flint")));
        let e = registry("blocks").unwrap_err();
        assert!(e.starts_with("there is no registry blocks; there are advancement, "), "{e}");
    }
}
