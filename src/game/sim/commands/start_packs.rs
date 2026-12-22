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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data;
    use crate::world::{ChunkPos, GenOptions, World};
    use serde_json::json;
    use std::path::PathBuf;

    /// Packs' files are put in place once in a process and stay there. So a test that needs
    /// some runs in a process of its own: this one starts it (None), and in there gives it
    /// the folder of its world.
    fn own_process(test: &str) -> Option<PathBuf> {
        const DIR: &str = "FLINT_PACK_TEST_WORLD";
        if let Some(d) = std::env::var_os(DIR) {
            return Some(d.into());
        }
        let dir = std::env::temp_dir().join(format!("flint-start-packs-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name, "--nocapture"]).env(DIR, &dir).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
        None
    }

    /// A data pack in the world's folder with these files (path below `data/`).
    fn pack(world: &Path, files: &[(&str, Value)]) {
        let root = world.join("datapacks/p");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
        for (path, v) in files {
            let p = root.join("data").join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v.to_string()).unwrap();
        }
    }

    /// Vanilla's file with some of its keys changed.
    fn changed(path: &str, with: Value) -> Value {
        let mut v: Value = serde_json::from_slice(&crate::vanilla::datapack().get(path).unwrap()).unwrap();
        for (k, x) in with.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    fn overworld(source: Value) -> Value {
        json!({"type": "minecraft:overworld", "generator": {"type": "minecraft:noise", "settings": "minecraft:overworld", "biome_source": source}})
    }

    fn normal() -> GenOptions {
        GenOptions { level_type: "normal".into(), seed: "1".into(), ..GenOptions::flat() }
    }

    #[test]
    fn packs_entries_reach_the_game() {
        let Some(dir) = own_process("packs_entries_reach_the_game") else { return };
        pack(
            &dir,
            &[
                ("fl/worldgen/biome/glow.json", changed("worldgen/biome/plains", json!({"temperature": 0.3}))),
                ("minecraft/dimension/overworld.json", overworld(json!({"type": "minecraft:fixed", "biome": "fl:glow"}))),
                ("fl/enchantment/zap.json", changed("enchantment/sharpness", json!({"description": {"text": "Zap"}, "max_level": 3}))),
                ("minecraft/enchantment/sharpness.json", changed("enchantment/sharpness", json!({"max_level": 7}))),
                ("minecraft/tags/enchantment/non_treasure.json", json!({"values": ["fl:zap", {"id": "fl:gone", "required": false}]})),
                ("fl/painting_variant/big.json", json!({"asset_id": "fl:big", "width": 3, "height": 2})),
                ("fl/jukebox_song/hum.json", json!({"comparator_output": 9, "description": "Hum", "length_in_seconds": 12.5, "sound_event": "minecraft:music_disc.cat"})),
            ],
        );
        read(&dir, None).unwrap();
        check().unwrap();
        assert!(start_files::any() && start_files::fingerprint() != 0);
        // The registries clients are told of have them, in vanilla's order.
        for (reg, id) in [("enchantment", "fl:zap"), ("painting_variant", "fl:big"), ("jukebox_song", "fl:hum"), ("worldgen/biome", "fl:glow")] {
            let names = data::java_registry(reg);
            assert!(names.contains(&id), "{reg}");
            assert!(names.is_sorted_by(|a, b| start_files::id_order(a, b).is_lt()), "{reg}: {names:?}");
        }
        let zap = crate::game::enchant::by_key("fl:zap").unwrap();
        assert_eq!((zap.max_level, zap.full_name(2).to_plain().as_str()), (3, "Zap II"));
        assert_eq!(crate::game::enchant::by_key("sharpness").unwrap().max_level, 7);
        let tag = start_files::tag_ids("enchantment", "non_treasure").unwrap();
        assert_eq!((tag.last().map(String::as_str), tag.iter().any(|t| t == "fl:gone")), (Some("fl:zap"), false));
        let song = crate::game::blockfx::tables::song(crate::game::blockfx::tables::song_by_name("fl:hum").unwrap()).unwrap();
        assert_eq!((song.ticks, song.comparator, song.bedrock, song.bedrock_name.as_str()), (250, 9, "record.cat", "Hum"));
        // And the world is made of the pack's biome.
        let w = World::open_with(&dir, 1, 256, &normal()).unwrap();
        let p = ChunkPos { x: 3, z: -2 };
        let t = std::time::Instant::now();
        while !w.load_if_ready(p) {
            assert!(t.elapsed().as_secs() < 60, "no chunk");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut biomes = std::collections::BTreeSet::new();
        w.fill_biomes(p, |_, _, _, b| {
            biomes.insert(b);
            b
        });
        assert_eq!(biomes.into_iter().collect::<Vec<_>>(), [data::blocks::registry().biome("fl:glow").unwrap()]);
    }

    /// Two biomes that want the same two features in opposite orders.
    #[test]
    fn a_feature_order_cycle_stops_the_start() {
        let Some(dir) = own_process("a_feature_order_cycle_stops_the_start") else { return };
        let biome = |a: &str, b: &str| {
            let mut f = vec![json!([]); 11];
            f[9] = json!([a, b]);
            changed("worldgen/biome/plains", json!({ "features": f }))
        };
        let (grass, tree) = ("minecraft:patch_grass_plain", "minecraft:trees_plains");
        pack(
            &dir,
            &[
                ("fl/worldgen/biome/one.json", biome(grass, tree)),
                ("fl/worldgen/biome/two.json", biome(tree, grass)),
                ("minecraft/dimension/overworld.json", overworld(json!({"type": "minecraft:checkerboard", "biomes": ["fl:one", "fl:two"], "scale": 2}))),
            ],
        );
        read(&dir, None).unwrap();
        check().unwrap();
        let e = World::open_with(&dir, 1, 256, &normal()).err().unwrap().to_string();
        assert!(e.contains("Feature order cycle found, involved sources") && e.contains("fl:one") && e.contains("fl:two"), "{e}");
    }

    #[test]
    fn broken_entries_stop_the_start() {
        let Some(dir) = own_process("broken_entries_stop_the_start") else { return };
        // A file that is no JSON is found while reading.
        pack(&dir, &[("fl/enchantment/none.json", json!({"max_level": 0})), ("fl/worldgen/biome/bad.json", json!({"temperature": "hot"}))]);
        let cut = dir.join("datapacks/p/data/fl/trade_set/cut.json");
        std::fs::create_dir_all(cut.parent().unwrap()).unwrap();
        std::fs::write(&cut, "{\"amount\": 1").unwrap();
        let e = read(&dir, None).unwrap_err();
        assert!(e.contains("Errors in registry minecraft:trade_set") && e.contains("fl:cut"), "{e}");
        // The others once they are looked at, all of them.
        std::fs::remove_file(cut).unwrap();
        read(&dir, None).unwrap();
        let e = check().unwrap_err();
        assert!(e.contains("fl:none") && e.contains("No key weight") && e.contains("fl:bad") && e.contains("Not a number: \"hot\""), "{e}");
    }

    /// `trade_rebalance` brings its own trades, and only to worlds made with it.
    #[test]
    fn the_trade_experiment_changes_the_trades() {
        let level = |n: &str| start_files::tag_ids("villager_trade", n).unwrap();
        let test = "the_trade_experiment_changes_the_trades";
        assert!(std::env::var_os("FLINT_PACK_TEST_WORLD").is_some() || !level("librarian/level_1").iter().any(|t| t.contains("swamp")));
        let Some(dir) = own_process(test) else { return };
        read(&dir, Some((&["vanilla".into(), "trade_rebalance".into()], &[]))).unwrap();
        check().unwrap();
        assert!(level("librarian/level_1").iter().any(|t| t == "librarian/1/emerald_and_book_swamp_enchanted_book"));
        assert!(crate::game::loot::exists("villager_trade", "librarian/1/emerald_and_book_swamp_enchanted_book"));
    }
}
