//! The part of the data packs vanilla reads once, before the world opens (`WorldLoader`):
//! which packs a world starts with, their files for the registries that never reload
//! (`data::start_files`: world generation, dimensions, enchantments, variants, trades...)
//! with those registries' tags, and the structure templates, which a new world's spawn
//! search already needs.

use super::packs::{self, Pack};
use super::packtags;
use crate::data::start_files::{self, Files};
use crate::game::features::Features;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

pub use super::packs::set_safe_mode;

/// Read the packs the world in `world` starts with and put their files in place. `fresh`:
/// the world does not exist yet, and these are its initially enabled and disabled packs.
/// Err: files that cannot be read; vanilla does not start with them.
pub fn read(world: &Path, fresh: Option<(&[String], &[String])>) -> Result<(), String> {
    let found = packs::discover(world);
    let (selected, features) = match fresh {
        Some((enabled, disabled)) => {
            let f = Features::from_packs(enabled);
            (packs::select(&found, enabled, disabled, f), f)
        }
        None => {
            let (enabled, disabled) = packs::read_selection(world);
            let f = crate::game::features::saved(world);
            (packs::select(&found, &enabled, &disabled, f), f)
        }
    };
    log::debug!("starting with the data packs {} ({} experiments)", selected.join(", "), features.names().len() - 1);
    let (files, structures) = gather(&found, &selected)?;
    crate::world::worldgen::structure::template::set_sources(world.join("generated"), structures);
    start_files::install(files);
    Ok(())
}

/// The selected packs' files for the start-time registries, later packs replacing earlier
/// ones, and their structure templates.
fn gather(found: &[Pack], selected: &[String]) -> Result<(Files, std::collections::HashMap<String, Vec<u8>>), String> {
    let vanilla = crate::vanilla::datapack();
    let mut files = Files::new();
    let mut structures = std::collections::HashMap::new();
    let mut tags: BTreeMap<(String, String), Vec<(usize, Value)>> = BTreeMap::new();
    let mut errors: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut after_vanilla = false;
    for (at, id) in selected.iter().enumerate() {
        after_vanilla |= id == "vanilla";
        let Some(pack) = found.iter().find(|p| &p.id == id) else { continue };
        for (path, bytes) in pack.data_files() {
            let Some((ns, rest)) = path.split_once('/') else { continue };
            if let Some(name) = rest.strip_prefix("structure/").and_then(|r| r.strip_suffix(".nbt")) {
                structures.insert(format!("{ns}:{name}"), bytes);
                continue;
            }
            let Some(rest) = rest.strip_suffix(".json") else { continue };
            if let Some((reg, name)) = rest.strip_prefix("tags/").and_then(packtags::split) {
                if start_files::REGISTRIES.contains(&reg) {
                    match serde_json::from_slice(&bytes) {
                        Ok(v) => tags.entry((reg.to_string(), format!("{ns}:{name}"))).or_default().push((at, v)),
                        Err(e) => log::error!("Couldn't read tag list {ns}:{name} from {ns}:tags/{reg}/{name}.json in data pack {id}: {e}"),
                    }
                }
                continue;
            }
            let Some((reg, name)) = registry_of(rest) else { continue };
            if crate::command::reader::valid_id(&format!("{ns}:{name}")).is_none() {
                log::error!("Invalid path in data pack {id}: {path}, ignoring");
                continue;
            }
            let key = format!("{reg}/{}", start_files::key(ns, name));
            // A pack below the vanilla one only adds what vanilla does not have.
            if !after_vanilla && vanilla.contains(&key) {
                continue;
            }
            match serde_json::from_slice::<Value>(&bytes) {
                Ok(v) => {
                    files.insert(key, Some(Arc::new(v)));
                }
                Err(e) => errors.entry(reg).or_default().push(format!("{ns}:{name} (data pack {id}): {e}")),
            }
        }
    }
    if !errors.is_empty() {
        return Err(report(&errors));
    }
    // A tag's members are the registry's entries: vanilla's files and the ones above.
    let vanilla_at = selected.iter().position(|s| s == "vanilla");
    let exists = |reg: &str, id: &str| {
        let key = format!("{reg}/{}", id.strip_prefix("minecraft:").unwrap_or(id));
        Some(files.contains_key(&key) || vanilla.contains(&key))
    };
    let merged = packtags::merge_checked(tags, vanilla_at, &exists);
    files.extend(merged);
    Ok((files, structures))
}

/// A file's registry and its name in it, from its path below the namespace without `.json`.
fn registry_of(rest: &str) -> Option<(&'static str, &str)> {
    start_files::REGISTRIES.into_iter().find_map(|r| rest.strip_prefix(r)?.strip_prefix('/').filter(|n| !n.is_empty()).map(|n| (r, n)))
}

/// Vanilla's `printFullDetailsToLog`: the errors, by registry.
pub(super) fn report(errors: &BTreeMap<&str, Vec<String>>) -> String {
    let mut out = String::from("Registry loading errors:");
    for (reg, list) in errors {
        out.push_str(&format!("\n> Errors in registry minecraft:{reg}:"));
        for e in list {
            out.push_str(&format!("\n>> Errors in element {e}"));
        }
    }
    out
}

/// Check that Flint can use every file the packs brought, before the world opens. Terrain
/// made from half a pack would stay in the world for good, so a file that cannot be read
/// stops the server like it stops vanilla.
pub fn check() -> Result<(), String> {
    if !start_files::any() {
        return Ok(());
    }
    let mut errors: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let records = crate::data::entry_check::check_packs();
    let mut world = crate::world::worldgen::check_packs();
    // What is wrong with an entry is said once.
    world.retain(|(reg, id, _)| !records.iter().any(|(r, i, _)| r == reg && i == id));
    for (reg, id, e) in records.into_iter().chain(world) {
        errors.entry(reg).or_default().push(format!("{}: {e}", if id.contains(':') { id } else { format!("minecraft:{id}") }));
    }
    if errors.is_empty() { Ok(()) } else { Err(report(&errors)) }
}
