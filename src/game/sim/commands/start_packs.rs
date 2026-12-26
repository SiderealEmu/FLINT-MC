//! The part of the data packs vanilla reads once, before the world opens (`WorldLoader`):
//! which packs a world starts with, their files for the registries that never reload
//! (`data::start_files`: world generation, dimensions, enchantments, variants, trades...)
//! with those registries' tags, and the structure templates, which a new world's spawn
//! search already needs.

use super::packs::{self, Pack};
use super::packtags;
use crate::data::start_files::{self, Files, Unread};
use crate::world::worldgen::own_biomes;
use crate::world::worldgen::structure::template;
use crate::game::plugin_packs;
use crate::game::features::Features;
use crate::memory::Cold;
use crate::plugin::item_looks::given;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

pub use super::packs::set_safe_mode;

/// Read the packs the world in `world` starts with and put their files in place. `fresh`:
/// the world does not exist yet, and these are its initially enabled and disabled packs.
/// Ok: what the owner may want to know about the plugins whose files these are (it is in
/// the log already).
pub fn read(world: &Path, fresh: Option<(&[String], &[String])>) -> Vec<String> {
    let found = packs::discover(world, true);
    let old = fresh.is_none();
    let mut notes = Vec::new();
    let (selected, features) = match fresh {
        Some((enabled, disabled)) => {
            let f = Features::from_packs(enabled);
            (packs::select(&found, enabled, disabled, f, true), f)
        }
        None => {
            let (enabled, disabled) = packs::read_selection(world);
            // The plugins the world was last open with stand in its list of packs.
            for id in enabled.iter().filter(|id| id.starts_with(plugin_packs::PREFIX) && !found.iter().any(|p| &p.id == *id)) {
                notes.push(format!(
                    "this world was made with {}, which does not run now: new land will not have what it adds, and will not fit the land next to it if the plugin shaped that",
                    &id[plugin_packs::PREFIX.len()..]
                ));
                log::warn!("plugins: {}", notes[notes.len() - 1]);
            }
            let shapes_land = |id: &str| plugin_packs::get().iter().any(|p| p.id == id && p.shapes_land());
            for p in found.iter().filter(|p| p.of_plugin() && !enabled.contains(&p.id) && shapes_land(&p.id)) {
                log::warn!(
                    "plugins: {} is new to this world: land that is already there stays as it is, only new land has what the plugin adds",
                    &p.id[plugin_packs::PREFIX.len()..]
                );
            }
            let f = crate::game::features::saved(world);
            (packs::select(&found, &enabled, &disabled, f, true), f)
        }
    };
    log::debug!("starting with the data packs {} ({} experiments)", selected.join(", "), features.names().len() - 1);
    for pack in found.iter().filter(|p| p.assets && selected.contains(&p.id)) {
        log::info!(
            "The data pack {} has pictures, sounds or words for players' games as well (assets/), which nobody is sent. In the folder plugins, instead of the world's datapacks, all of it works, on Java and on Bedrock",
            pack.id
        );
    }
    if old && packs::safe_mode() && !plugin_packs::get().is_empty() {
        log::warn!("Safe mode leaves out what plugins add to the world too: new land will not have it");
    }
    let Gathered { files, patches, structures, gone_templates, tags, in_tags, by_plugins, unread } = gather(&found, &selected);
    start_files::install_tags(packtags::merge_own(tags.files.clone(), tags.vanilla_at, &tags.gone, None).into_iter().collect());
    *OWN_TAGS.lock() = Some(tags);
    template::set_sources(world.join("generated"), Some(template::PackTemplates { files: structures, vanilla_off: false, gone: gone_templates }));
    start_files::install(files, patches, in_tags, by_plugins, unread);
    // (A plugin may have asked for a tag before its packs were there.)
    crate::data::items::tags_changed();
    notes
}

/// So many files are named that would stop the start.
const MOST_TOLD: usize = 8;

/// Whether this version can read the data packs that a world starts with, `plugins` among them: a line for each thing
/// that is wrong, and whether all is well enough. Nothing is written. `others`: there are plugins whose files nobody
/// looked at.
pub fn look_over(world: &Path, plugins: Vec<plugin_packs::PluginPack>, others: bool) -> (Vec<String>, bool) {
    let usual = log::max_level();
    log::set_max_level(log::LevelFilter::Off);
    plugin_packs::install(plugins);
    read(world, None);
    let (mut out, mut good) = (Vec::new(), true);
    if let Err(e) = check() {
        good = false;
        let but = if others { " (unless another plugin brings what is missing)" } else { "" };
        out.push(format!("Data packs: the server would not start with these files{but}:"));
        let mut wrong: Vec<&str> = e.lines().filter(|l| l.starts_with(">>")).map(|l| l.trim_start_matches(['>', ' ']).trim_start_matches("Errors in element ")).collect();
        // (That something is missing comes of a file that cannot be read, for the most part.)
        wrong.sort_by_key(|l| l.contains("Unbound values"));
        out.extend(wrong.iter().take(MOST_TOLD).map(|l| format!("  {}", super::functions::shortly(l))));
        if wrong.len() > MOST_TOLD {
            out.push(format!("  and {} more like these", wrong.len() - MOST_TOLD));
        }
    }
    let (count, more, fine) = super::functions::look_over(world);
    out.extend(more);
    if out.is_empty() {
        out.push(format!("Data packs: {count} looked at, nothing is wrong"));
    }
    log::set_max_level(usual);
    (out, good && fine)
}

/// What the selected packs hold for the start.
struct Gathered {
    files: Files,
    /// The patches for dimensions no pack has a file for (`start_files::patches`).
    patches: BTreeMap<String, Vec<Value>>,
    /// The structure templates.
    structures: std::collections::HashMap<String, Cold>,
    /// Vanilla's templates that a pack takes away.
    gone_templates: std::collections::HashSet<&'static str>,
    /// The tags of the game's own registries.
    tags: OwnTags,
    /// What tags of these registries need and may not be there (`start_files::in_tags`).
    in_tags: Vec<(&'static str, String)>,
    /// The files that are a plugin's, or that one has changed.
    by_plugins: BTreeSet<String>,
    unread: Vec<Unread>,
}

/// The packs' tags of blocks, items, kinds of mobs and so on.
struct OwnTags {
    files: TagFiles,
    selected: Vec<String>,
    vanilla_at: Option<usize>,
    gone: BTreeSet<&'static str>,
}

/// Nobody can say what blocks there are while the packs are read (plugins add theirs later). So their
/// tags are first put together as if all they name were there (`start_files::early_tag`), and these
/// files wait for `check`.
static OWN_TAGS: parking_lot::Mutex<Option<OwnTags>> = parking_lot::Mutex::new(None);

/// The files of each tag, by registry and id, each with its pack's place.
type TagFiles = BTreeMap<(String, String), Vec<(usize, Value)>>;

/// The selected packs' files for the start-time registries, later packs replacing earlier
/// ones, and their structure templates.
fn gather(found: &[Pack], selected: &[String]) -> Gathered {
    let vanilla = crate::vanilla::datapack();
    let mut files = Files::new();
    let mut patches: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut structures = std::collections::HashMap::new();
    let (mut tags, mut own_tags): (TagFiles, TagFiles) = Default::default();
    let mut unread = Vec::new();
    let packs::Counting { files: counting, merges, gone, gone_templates, .. } = packs::counting(found, selected);
    // Each whole file's pack, by its place.
    let mut from: BTreeMap<String, usize> = BTreeMap::new();
    let of_plugin = |at: usize| selected[at].starts_with(plugin_packs::PREFIX);
    let mut by_plugins = BTreeSet::new();
    for (path, stack) in counting {
        let Some((ns, rest)) = path.split_once('/') else { continue };
        if let Some((reg, name)) = rest.strip_prefix("tags/").and_then(|r| r.strip_suffix(".json")).and_then(packtags::split) {
            let ours = start_files::REGISTRIES.contains(&reg);
            for (at, raw) in stack {
                let read = packtags::read_file(&raw);
                // (Of the other registries' tags it is told when all are read again.)
                if let (Err((e, _)), true) = (&read, ours) {
                    log::error!("Couldn't read tag list {ns}:{name} from {ns}:tags/{reg}/{name}.json in data pack {}: {e}", selected[at]);
                }
                if !matches!(read, Err((_, false))) {
                    let tag = if ours { &mut tags } else { &mut own_tags }.entry((reg.to_string(), format!("{ns}:{name}"))).or_default();
                    // (What a plugin names and nobody has does not cost the tag.)
                    tag.extend(read.ok().map(|v| (at, if ours || !of_plugin(at) { v } else { packtags::needing_nothing(&v) })));
                }
            }
            continue;
        }
        let Some((at, raw)) = stack.into_iter().next() else { continue };
        if given::wants(rest)
            && let Ok(bytes) = raw.read()
        {
            given::seen(rest, &bytes);
        }
        if let Some(name) = rest.strip_prefix("structure/").and_then(|r| r.strip_suffix(".nbt")) {
            structures.extend(raw.keep().map(|file| (format!("{ns}:{name}"), file)));
            continue;
        }
        let Some((reg, name)) = rest.strip_suffix(".json").and_then(registry_of) else { continue };
        let key = format!("{reg}/{}", start_files::key(ns, name));
        match raw.json() {
            Ok(v) => {
                from.insert(key.clone(), at);
                by_plugins.extend(of_plugin(at).then(|| key.clone()));
                files.insert(key, Some(Arc::new(v)));
            }
            Err(why) => unread.push(Unread { registry: reg, id: format!("{ns}:{name}"), pack: selected[at].clone(), why }),
        }
    }
    for (at, path, bytes) in merges {
        let mut wrong = |registry, id: String, why: &str| unread.push(Unread { registry, id, pack: selected[at].clone(), why: why.into() });
        let place = path.split_once('/').and_then(|(ns, rest)| Some((ns, registry_of(rest.strip_suffix(".json")?)?)));
        let Some((ns, (reg, name))) = place else {
            wrong("worldgen", path.to_string(), "only files that are read at the start can be merged into");
            continue;
        };
        let patch = match crate::data::packjson::read(bytes) {
            Ok(v) => v,
            Err(e) => {
                wrong(reg, format!("{ns}:{name}"), &e.to_string());
                continue;
            }
        };
        let key = format!("{reg}/{}", start_files::key(ns, name));
        // A whole file takes the place of what was made of the one before.
        if from.get(&key).is_some_and(|whole| *whole > at) {
            continue;
        }
        let have = match files.get(&key) {
            Some(v) => v.as_deref().cloned(),
            None if gone.contains(key.as_str()) => None,
            None => vanilla.get(&key).and_then(|b| serde_json::from_slice(&b).ok()),
        };
        by_plugins.extend(of_plugin(at).then(|| key.clone()));
        match have {
            Some(mut v) => {
                plugin_packs::merge(&mut v, &patch);
                files.insert(key, Some(Arc::new(v)));
            }
            // Vanilla's dimensions stand in the world's settings, not in a file.
            None if reg == "dimension" => patches.entry(key).or_default().push(patch),
            None => wrong(reg, format!("{ns}:{name}"), "there is no such file to merge into"),
        }
    }
    own_biomes::like_others(&mut files);
    for path in gone.iter().filter(|p| registry_of(p).is_some()) {
        files.entry(path.to_string()).or_insert(None);
    }
    // What tags of data packs need, and what only plugins' tags do.
    let (mut needed, mut by_plugins_only) = (BTreeSet::new(), BTreeSet::new());
    for ((reg, _), list) in &tags {
        for (at, file) in list {
            let set = if of_plugin(*at) { &mut by_plugins_only } else { &mut needed };
            set.extend(packtags::needs(file).map(|id| (reg.clone(), id)));
        }
    }
    by_plugins_only.retain(|n| !needed.contains(n));
    // A tag's members are the registry's entries: vanilla's files and the ones above. One that a
    // tag needs may still come, as far as vanilla knows here; the start ends if it does not. (With
    // a plugin's tag it does not: there is no such tag then.)
    let vanilla_at = selected.iter().position(|s| s == "vanilla");
    let wanted = std::cell::RefCell::new(needed_by_vanilla(&files, &unread, &tags, vanilla_at, &gone));
    let exists = |reg: &str, id: &str, required: bool| {
        let key = format!("{reg}/{}", id.strip_prefix("minecraft:").unwrap_or(id));
        let file = files.get(&key);
        let there = file.map_or_else(|| vanilla.contains(&key), |f| f.is_some());
        let required = required && (there || !by_plugins_only.contains(&(reg.to_string(), id.to_string())));
        // (A pack's file may turn out to be broken.)
        if (!there || file.is_some()) && required {
            wanted.borrow_mut().extend(start_files::REGISTRIES.into_iter().find(|r| *r == reg).map(|r| (r, id.to_string())));
        }
        Some(there || required)
    };
    let merged = packtags::merge_checked(tags, vanilla_at, &gone, &|reg| start_files::REGISTRIES.contains(&reg), &exists, Some((selected, &mut |_, e| log::error!("{e}"))));
    let in_tags = wanted.into_inner().into_iter().collect();
    files.extend(merged);
    Gathered { files, patches, structures, gone_templates, in_tags, by_plugins, unread, tags: OwnTags { files: own_tags, selected: selected.to_vec(), vanilla_at, gone } }
}

/// What vanilla's tags need of its entries that packs took away, or have files for, which may turn
/// out to be broken.
fn needed_by_vanilla(files: &Files, unread: &[Unread], tags: &TagFiles, vanilla_at: Option<usize>, gone: &BTreeSet<&'static str>) -> BTreeSet<(&'static str, String)> {
    let vanilla = crate::vanilla::datapack();
    let (mut out, Some(vanilla_at)) = (BTreeSet::new(), vanilla_at) else { return BTreeSet::new() };
    let unread = unread.iter().map(|u| format!("{}/{}", u.registry, u.id.strip_prefix("minecraft:").unwrap_or(&u.id)));
    let changed: std::collections::HashSet<String> = files.keys().cloned().chain(unread).filter(|path| vanilla.contains(path)).collect();
    if changed.is_empty() {
        return out;
    }
    for path in vanilla.names().filter(|path| !gone.contains(path)) {
        let Some((reg, name)) = path.strip_prefix("tags/").and_then(packtags::split) else { continue };
        let Some(reg) = start_files::REGISTRIES.into_iter().find(|r| *r == reg) else { continue };
        let replaced = tags.get(&(reg.to_string(), format!("minecraft:{name}"))).is_some_and(|list| list.iter().any(|(at, v)| *at > vanilla_at && v.get("replace") == Some(&Value::Bool(true))));
        let Some(tag) = (!replaced).then(|| packtags::vanilla_json(path)).flatten() else { continue };
        out.extend(packtags::needs(&tag).filter(|id| id.strip_prefix("minecraft:").is_some_and(|id| changed.contains(&format!("{reg}/{id}")))).map(|id| (reg, id)));
    }
    out
}

/// A file's registry and its name in it, from its path below the namespace without `.json`.
/// (A file may be called just `.json`: what is in it has an empty name, `pack:`.)
fn registry_of(rest: &str) -> Option<(&'static str, &str)> {
    start_files::REGISTRIES.into_iter().find_map(|r| Some((r, rest.strip_prefix(r)?.strip_prefix('/')?)))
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
/// Blocks and items are all known now, those of plugins too, so their tags are worked out first.
pub fn check() -> Result<(), String> {
    // (What is wrong with them is told once all are read again, if the server starts at all.)
    let mut told = Vec::new();
    if let Some(OwnTags { files, selected, vanilla_at, gone }) = OWN_TAGS.lock().take() {
        start_files::install_tags(packtags::merge_own(files, vanilla_at, &gone, Some((&selected, &mut |_, e| told.push(e)))).into_iter().collect());
    }
    packtags::build_early();
    if !start_files::any() && !start_files::tag_gone() {
        return Ok(());
    }
    let mut errors: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let crate::data::entry_check::Found { mut wrong, mut passed } = crate::data::entry_check::check_packs();
    // (The generator and what makes the enchantments only read files that are in order.)
    if wrong.is_empty() {
        wrong = crate::world::worldgen::check_packs();
        wrong.extend(crate::game::enchant_fx::check_packs().into_iter().map(|(id, e)| ("enchantment", id, e)));
    }
    if wrong.is_empty() {
        wrong = crate::data::entry_check::left_empty();
        for (biome, why, by_plugin) in crate::world::worldgen::biome::placed_too_far() {
            if by_plugin { &mut passed } else { &mut wrong }.push(("worldgen/biome", biome, why));
        }
    }
    for (reg, id, e) in wrong {
        let who: Vec<String> = match start_files::unread().iter().find(|u| u.registry == reg && u.id == id) {
            Some(u) => vec![u.pack.clone()],
            // Which plugins had a hand in it.
            None => plugin_packs::who_has(reg, &id).iter().map(|p| format!("{}{p}", plugin_packs::PREFIX)).collect(),
        };
        let by = if who.is_empty() { String::new() } else { format!(" (data pack {})", who.join(", ")) };
        errors.entry(reg).or_default().push(format!("{}{by}: {e}", if id.contains(':') { id } else { format!("minecraft:{id}") }));
    }
    errors.values_mut().for_each(|list| list.sort());
    if !errors.is_empty() {
        told.iter().for_each(|e| log::error!("{e}"));
        return Err(report(&errors));
    }
    if let Some((reg, id)) = crate::game::item_defaults::missing_entry() {
        return Err(format!("Missing element ResourceKey[minecraft:{reg} / {id}]"));
    }
    tell_passed(passed);
    Ok(())
}

/// What vanilla would refuse of the plugins' files, though they are used: a line for each plugin.
fn tell_passed(passed: Vec<crate::data::entry_check::Wrong>) {
    const MOST: usize = 5;
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (reg, id, e) in passed {
        by.entry(plugin_packs::who_has(reg, &id).join(" and ")).or_default().push(if reg == "root" { e } else { format!("{reg}/{id}: {e}") });
    }
    for (who, mut what) in by {
        let more = what.len().saturating_sub(MOST);
        what.truncate(MOST);
        let more = if more > 0 { format!("\n> and {more} more") } else { String::new() };
        let who = if who.is_empty() { "Files of plugins hold".to_string() } else { format!("Files of {who} hold") };
        log::warn!("plugins: {who} what Minecraft's own server would not take. They are used all the same:\n> {}{more}", what.join("\n> "));
    }
}

/// For a test that changes what holds for the whole process: it runs in one of its own. This
/// starts that (None), and in there gives the test a folder for its world.
#[cfg(test)]
pub(in crate::game::sim) fn own_process(module: &str, test: &str) -> Option<std::path::PathBuf> {
    const DIR: &str = "FLINT_PACK_TEST_WORLD";
    if let Some(d) = std::env::var_os(DIR) {
        return Some(d.into());
    }
    let dir = std::env::temp_dir().join(format!("flint-start-packs-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let name = format!("{}::{test}", module.split_once("::").unwrap().1);
    let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name, "--nocapture"]).env(DIR, &dir).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
    None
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
        crate::game::sim::commands::start_packs::own_process(module_path!(), test)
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

    /// A structure a pack brings is seen from afar, though its step is one of those that
    /// vanilla has only for what is under the ground.
    #[test]
    fn packs_structures_show_from_afar() {
        let Some(dir) = own_process("packs_structures_show_from_afar") else { return };
        let house = json!({"weight": 1, "element": {"element_type": "minecraft:single_pool_element", "location": "minecraft:village/plains/houses/plains_small_house_1", "processors": "minecraft:empty", "projection": "rigid"}});
        pack(
            &dir,
            &[
                ("fl/worldgen/template_pool/hut.json", json!({"fallback": "minecraft:empty", "elements": [house]})),
                (
                    "fl/worldgen/structure/hut.json",
                    json!({"type": "minecraft:jigsaw", "biomes": "#minecraft:is_overworld", "step": "underground_structures", "spawn_overrides": {}, "terrain_adaptation": "beard_thin",
                        "start_pool": "fl:hut", "size": 1, "start_height": {"absolute": 0}, "project_start_to_heightmap": "WORLD_SURFACE_WG", "max_distance_from_center": 80, "use_expansion_hack": false}),
                ),
                (
                    "fl/worldgen/structure_set/huts.json",
                    json!({"structures": [{"structure": "fl:hut", "weight": 1}], "placement": {"type": "minecraft:random_spread", "salt": 7, "spacing": 4, "separation": 2}}),
                ),
            ],
        );
        read(&dir, Some((&[], &[])));
        let far = crate::world::far::FarOptions { real_distance: 3, view_distance: 6 };
        let w = World::open_with(&dir, 1, 256, &GenOptions { structures: true, threads: 3, far: Some(far), ..normal() }).unwrap();
        let mut player = crate::world::view::Viewer::default();
        player.look_far(&w, ChunkPos { x: 40, z: 0 }, 3, 6);
        let around: Vec<ChunkPos> = (-4..=4).flat_map(|z| (36..=44).map(move |x| ChunkPos { x, z })).collect();
        let reg = data::blocks::registry();
        let stairs = reg.block_index(reg.block("oak_stairs").unwrap().default);
        let count = |c: &crate::world::chunk::Chunk| c.sections.iter().map(|s| (0..4096).filter(|&i| reg.block_index(s.blocks.get(i)) == stairs).count()).sum::<usize>();
        let t = std::time::Instant::now();
        let mut seen = 0;
        for &p in &around {
            seen += loop {
                if let Some(c) = w.seen_from_afar(p) {
                    break count(&c);
                }
                assert!(t.elapsed().as_secs() < 120, "a surface chunk never came");
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
        }
        let real: usize = around.iter().map(|&p| w.read_chunk(p, |c| count(c))).sum();
        eprintln!("{seen} stairs from afar, {real} in the real chunks");
        assert!(real >= 40, "the pack's houses are there ({real})");
        assert!(seen * 10 >= real * 9 && seen * 9 <= real * 10, "{seen} from afar, {real} there");
        w.stop_generation();
    }

    /// Bedrock players learn what the packs' own biomes look like from the pack made for what
    /// plugins add, which is there for that alone too. Java players need none for it.
    #[test]
    fn packs_biomes_are_in_bedrocks_resource_pack() {
        use crate::plugin::{content, zip};
        let Some(dir) = own_process("packs_biomes_are_in_bedrocks_resource_pack") else { return };
        let glow = json!({"temperature": 0.3, "effects": {"water_color": "#102030", "grass_color": "#a8b08a"}});
        pack(
            &dir,
            &[
                ("fl/worldgen/biome/glow.json", changed("worldgen/biome/plains", glow)),
                ("fl/worldgen/biome/soot.json", changed("worldgen/biome/basalt_deltas", json!({"temperature": 1.5}))),
                ("minecraft/tags/worldgen/biome/is_nether.json", json!({"values": ["fl:soot"]})),
                ("minecraft/worldgen/biome/desert.json", changed("worldgen/biome/desert", json!({"temperature": 1.9}))),
            ],
        );
        read(&dir, None);
        // (Nobody sees that the desert is less hot, but the client is told.)
        assert_eq!(crate::plugin::biome_looks::changed().collect::<Vec<_>>(), [("desert", json!({"temperature": 1.9}))]);
        let reg = content::Registry::build(content::check(content::Declared::default()), 900).unwrap();
        assert!(reg.java_pack().is_none());
        let files: std::collections::HashMap<String, Vec<u8>> = zip::read(&reg.bedrock_pack().unwrap().zip).into_iter().collect();
        let mut biomes: Vec<&str> = files.keys().map(String::as_str).filter(|n| n.starts_with("biomes/") || n.starts_with("fogs/")).collect();
        biomes.sort_unstable();
        assert_eq!(biomes, ["biomes/fl.glow.client_biome.json", "biomes/fl.soot.client_biome.json", "fogs/fl.glow_fog_setting.json", "fogs/fl.soot_fog_setting.json"]);
        let of = |name: &str| serde_json::from_slice::<Value>(&files[name]).unwrap()["minecraft:client_biome"]["components"].clone();
        let glow = of("biomes/fl.glow.client_biome.json");
        assert_eq!(glow["minecraft:grass_appearance"]["color"], "#a8b08a");
        assert_eq!(glow["minecraft:sky_color"]["sky_color"], "#78a7ff");
        // Made of vanilla's basalt deltas, it is what Mojang wrote for them on Bedrock.
        let soot = of("biomes/fl.soot.client_biome.json");
        assert_eq!((&soot["minecraft:lighting_identifier"]["lighting_identifier"], &soot["minecraft:precipitation"]["white_ash"]), (&json!("minecraft:nether_lighting"), &json!(2.01)));
        assert_eq!(soot["minecraft:ambient_sounds"]["loop"], "ambient.basalt_deltas.loop");
        let music: Value = serde_json::from_slice(&files["sounds/music_definitions.json"]).unwrap();
        assert_eq!(music["fl.soot"]["event_name"], "music.game.basalt_deltas");
        assert!(music.get("fl.glow").is_none() && glow.get("minecraft:biome_music").is_none(), "plains say nothing of theirs");
    }

    /// A biome puts on a look: both editions are told of it, are shown it in the biome's place, and
    /// it snows by the look's climate. The biome stays what it is.
    #[test]
    fn biomes_wear_looks() {
        use crate::data::biome_looks as looks;
        use crate::world::encode;
        use crate::world::worldgen::biome;
        let Some(dir) = own_process("biomes_wear_looks") else { return };
        let winter = json!({"of": "minecraft:plains", "changes": {"temperature": 0.0, "effects": {"grass_color": "#8f8a5c"}}});
        pack(
            &dir,
            &[
                ("fl/worldgen/biome/glow.json", changed("worldgen/biome/plains", json!({}))),
                ("fl/worldgen/biome_look/winter/plains.json", winter.clone()),
                ("fl/worldgen/biome_look/autumn/glow.json", json!({"of": "fl:glow", "changes": {"effects": {"foliage_color": "#c8702a"}}})),
                // For a biome nobody has, without changes, and with one no client could read.
                ("fl/worldgen/biome_look/winter/moor.json", json!({"of": "moors:moor", "changes": {}})),
                ("fl/worldgen/biome_look/broken.json", json!({"of": "plains"})),
                ("fl/worldgen/biome_look/wrong.json", json!({"of": "plains", "changes": {"temperature": "cold"}})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        assert_eq!(looks::files().iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["fl:autumn/glow", "fl:winter/plains"]);
        let r = data::blocks::registry();
        let real = r.biomes.len();
        // They come after all real biomes, which keep their numbers.
        let told = data::java_registry("worldgen/biome");
        assert_eq!((told.len(), &told[real..]), (real + 2, &["fl:autumn/glow", "fl:winter/plains"][..]));
        assert!(r.biomes.iter().zip(told).all(|(a, b)| a.0 == *b));
        assert!(r.biome("fl:winter/plains").is_none());
        let bedrock = crate::bedrock::biomes::body();
        assert!(bedrock.windows(16).any(|w| w == b"fl:winter/plains"));

        let mut t = crate::game::sim::redstone_tests::sim("biome-looks");
        let p = ChunkPos { x: 0, z: 0 };
        let plains = r.biome("plains").unwrap();
        let shown = |t: &crate::game::sim::redstone_tests::TestSim| {
            let c = t.world.chunk_if_loaded(p).unwrap();
            assert_eq!(c.biome(0, -60, 0), plains, "it stays plains");
            (encode::java_biomes(&c), encode::java_tail(&c), encode::bedrock_tail(&c, p).1)
        };
        let cold = || biome::cold_enough_now(plains, 0, 64, 0, 63);
        let before = shown(&t);
        let wear = |t: &mut crate::game::sim::redstone_tests::TestSim, look: Option<&str>| {
            let what = looks::find(&[("minecraft:plains".into(), look.map(String::from))]).unwrap();
            t.plug_wear_looks(&what);
        };
        let worn = |t: &crate::game::sim::redstone_tests::TestSim| t.plug_biome_looks().iter().filter(|l| l.worn).map(|l| l.name.clone()).collect::<Vec<_>>();
        assert!(!cold() && worn(&t).is_empty());
        wear(&mut t, Some("fl:winter/plains"));
        // (All levels go by the same climate until the tick is over.)
        assert!(!cold() && worn(&t) == ["fl:winter/plains"]);
        t.tick_repaint();
        let after = shown(&t);
        assert!(before.0 != after.0 && before.1 != after.1 && before.2 != after.2);
        assert!(after.0.windows(2).any(|w| w == [((real + 1) as u8 & 0x7f) | 0x80, ((real + 1) >> 7) as u8]) || real + 1 < 128 && after.0.contains(&((real + 1) as u8)));
        assert!(cold() && !biome::cold_enough_to_snow(plains, 0, 64, 0, 63), "land is made by the biome's own climate");
        // Nothing that was put down for the network before is sent any more.
        assert!(t.world.biomes_with(p, |b| b == plains).is_some_and(|b| b == after.0));
        assert!(t.world.biomes_with(p, |b| b != plains).is_none());
        for wrong in [("minecraft:plains", "fl:autumn/glow"), ("minecraft:plains", "fl:none"), ("fl:none", "fl:winter/plains")] {
            assert!(looks::find(&[(wrong.0.into(), Some(wrong.1.into()))]).is_err(), "{wrong:?}");
        }
        wear(&mut t, None);
        t.tick_repaint();
        assert!(shown(&t) == before && !cold());

        // A plugin that starts anew and puts it on again: nobody sees it go. When it does not, it goes.
        wear(&mut t, Some("fl:winter/plains"));
        t.tick_repaint();
        let (gone, times) = (crate::plugin::deeds::Deed::BiomeLook(plains), looks::changes());
        t.undo_look(gone);
        t.tick_repaint();
        assert!(cold() && worn(&t).is_empty());
        wear(&mut t, Some("fl:winter/plains"));
        (0..200).for_each(|_| t.run_tick());
        assert!(cold() && looks::changes() == times);
        t.undo_look(gone);
        (0..200).for_each(|_| t.run_tick());
        assert!(!cold() && shown(&t) == before);
        // Players who stay through a live update must have been told the same.
        assert!(format!("{:?}", crate::upgrade::told::Told::here()).contains("fl:winter/plains#"));
    }

    /// What a pack takes away of vanilla's (`filter`) is not there when the world is made.
    #[test]
    fn packs_take_away_what_the_world_is_made_of() {
        let Some(dir) = own_process("packs_take_away_what_the_world_is_made_of") else { return };
        // (Nothing of vanilla's that is left may name them, or the start ends.)
        let mut grove = changed("worldgen/biome/cherry_grove", json!({}));
        for step in grove["features"].as_array_mut().unwrap() {
            step.as_array_mut().unwrap().retain(|f| f != "minecraft:trees_cherry");
        }
        pack(&dir, &[("minecraft/worldgen/biome/cherry_grove.json", grove), ("minecraft/worldgen/structure_set/mineshafts.json", changed("worldgen/structure_set/mineshafts", json!({})))]);
        let filter = json!({"block": [{"path": "worldgen/structure_set/(ancient_cities|mineshafts)"}, {"path": "painting_variant/(earth|wind)"}, {"path": "worldgen/placed_feature/trees_cherry\\.json"}]});
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), json!({"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": filter}).to_string()).unwrap();
        read(&dir, None);
        check().unwrap();
        let paintings = data::java_registry("painting_variant");
        assert!(!paintings.contains(&"earth") && !paintings.contains(&"wind") && paintings.contains(&"fire"));
        let sets = crate::world::worldgen::structure::registry();
        assert!(sets.set("ancient_cities").is_none() && sets.set("mineshafts").is_some() && sets.def("ancient_city").is_some());
        assert!(data::items::datapack_json("worldgen/placed_feature/trees_cherry").is_none() && data::items::datapack_json("worldgen/placed_feature/trees_plains").is_some());
        assert!(!crate::game::predicate::registry_has("painting_variant", "earth"));
        let options = GenOptions { level_type: "single_biome_surface".into(), ..normal() };
        let w = World::open_with(&dir, 1, 256, &options).unwrap();
        let t = std::time::Instant::now();
        while !w.load_if_ready(ChunkPos { x: 3, z: -2 }) {
            assert!(t.elapsed().as_secs() < 60, "no chunk");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn packs_entries_reach_the_game() {
        let Some(dir) = own_process("packs_entries_reach_the_game") else { return };
        pack(
            &dir,
            &[
                ("fl/worldgen/biome/glow.json", changed("worldgen/biome/plains", json!({"temperature": 0.3}))),
                // (The name of what is in a file called just `.json` is empty.)
                ("fl/worldgen/biome/.json", changed("worldgen/biome/plains", json!({"temperature": 0.4}))),
                ("fl/tags/worldgen/biome/.json", json!({"values": ["fl:"]})),
                ("minecraft/dimension/overworld.json", overworld(json!({"type": "minecraft:fixed", "biome": "fl:"}))),
                ("fl/enchantment/zap.json", changed("enchantment/sharpness", json!({"description": {"text": "Zap"}, "max_level": 3}))),
                ("minecraft/enchantment/sharpness.json", changed("enchantment/sharpness", json!({"max_level": 7}))),
                ("minecraft/tags/enchantment/non_treasure.json", json!({"values": ["fl:zap", {"id": "fl:gone", "required": false}]})),
                ("fl/painting_variant/big.json", json!({"asset_id": "fl:big", "width": 3, "height": 2})),
                ("fl/jukebox_song/hum.json", json!({"comparator_output": 9, "description": "Hum", "length_in_seconds": 12.5, "sound_event": "minecraft:music_disc.cat"})),
                // (An item in a dialog names entries of registries, and a file does not say of what
                // kind a number is.)
                (
                    "fl/dialog/ask.json",
                    json!({"type": "notice", "title": "Ask", "body": {"type": "item", "item": {"id": "iron_helmet", "components": {"enchantments": {"fl:zap": 1}}}},
                        "action": {"label": "go", "action": {"type": "dynamic/custom", "id": "fl:go", "additions": {"n": 1000}}}}),
                ),
            ],
        );
        read(&dir, None);
        check().unwrap();
        assert!(start_files::any() && start_files::fingerprint() != 0);
        // The registries clients are told of have them, in vanilla's order.
        for (reg, id) in [("enchantment", "fl:zap"), ("painting_variant", "fl:big"), ("jukebox_song", "fl:hum"), ("worldgen/biome", "fl:glow"), ("worldgen/biome", "fl:"), ("dialog", "fl:ask")] {
            let names = data::java_registry(reg);
            assert!(names.contains(&id), "{reg}");
            assert!(names.is_sorted_by(|a, b| start_files::id_order(a, b).is_lt()), "{reg}: {names:?}");
        }
        assert!(data::java_config().windows(6).any(|w| w == b"\x02\x00\x01n\x03\xe8"), "1000 is a short");
        let zap = crate::game::enchant::by_key("fl:zap").unwrap();
        assert_eq!((zap.max_level, zap.full_name(2).to_plain().as_str()), (3, "Zap II"));
        assert_eq!(crate::game::enchant::by_key("sharpness").unwrap().max_level, 7);
        let tag = start_files::tag_ids("enchantment", "non_treasure").unwrap();
        assert_eq!((tag.last().map(String::as_str), tag.iter().any(|t| t == "fl:gone")), (Some("fl:zap"), false));
        let nameless = "fl:";
        assert_eq!(start_files::tag_ids("worldgen/biome", nameless).as_deref(), Some(&[nameless.to_string()][..]));
        let song = crate::game::blockfx::tables::song(crate::game::blockfx::tables::song_by_name("fl:hum").unwrap()).unwrap();
        assert_eq!((song.ticks, song.comparator, song.bedrock, song.bedrock_name().as_str()), (250, 9, Some("record.cat"), "Hum"));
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
        assert_eq!(biomes.into_iter().collect::<Vec<_>>(), [data::blocks::registry().biome("fl:").unwrap()]);
    }

    /// Damage types a data pack brings, and what it puts into vanilla's tags of them. (The whole
    /// of it is compared with a vanilla server by tools/damage_bot.py.)
    #[test]
    fn damage_types_of_packs_count() {
        use crate::game::damage::{DamageKind, Scaling};
        use crate::game::sim::{Sim, environment_tests::join, redstone_tests};
        let Some(dir) = own_process("damage_types_of_packs_count") else { return };
        pack(
            &dir,
            &[
                ("d/damage_type/plain.json", json!({"message_id": "d.plain", "scaling": "never", "exhaustion": 0.0})),
                ("d/damage_type/deep/frost.json", json!({"message_id": "d.frost", "scaling": "always", "exhaustion": 2.5, "effects": "freezing", "death_message_type": "fall_variants"})),
                ("minecraft/damage_type/cactus.json", json!({"message_id": "d.cactus", "scaling": "never", "exhaustion": 1.5})),
                ("minecraft/tags/damage_type/bypasses_armor.json", json!({"values": ["d:deep/frost", "minecraft:cactus"]})),
                ("minecraft/tags/damage_type/is_fire.json", json!({"values": ["d:plain"]})),
                ("d/tags/damage_type/mine.json", json!({"values": ["d:plain", "#minecraft:is_drowning"]})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        let mut s = redstone_tests::sim("pack_damage");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let run = |s: &mut Sim, c: &str| s.console_command(c, false).join("\n").rsplit(": ").next().unwrap().to_string();
        // (The test's world does not have the pack in its folder.)
        let tags = ["bypasses_armor", "is_fire", "d:mine"].map(|t| format!("tags/damage_type/{t}"));
        super::super::packtags::install(tags.into_iter().map(|t| (t.clone(), start_files::get(&t).unwrap().map(Arc::new))).collect());
        let kind = |n: &str| DamageKind::by_name(n).unwrap();
        let (plain, frost) = (kind("d:plain"), kind("d:deep/frost"));
        assert_eq!((plain.message_id(), plain.scaling(), frost.scaling(), frost.id()), ("d.plain", Scaling::Never, Scaling::Always, "d:deep/frost".to_string()));
        assert_eq!((DamageKind::Cactus.message_id(), DamageKind::Cactus.exhaustion(), DamageKind::Fall.message_id()), ("d.cactus", 1.5, "fall"));
        assert!(plain.is_fire() && !frost.is_fire() && frost.bypasses_armor() && DamageKind::Fall.bypasses_armor() && DamageKind::Cactus.bypasses_armor());
        let mine = ["#d:mine".to_string()];
        assert!(plain.is_in(&mine) && DamageKind::Drown.is_in(&mine) && !frost.is_in(&mine));

        // `/damage` on somebody in armour, then a blow with a stick that deals it.
        let mut left = |s: &mut Sim, kind: &str| {
            s.mobs.list.clear();
            run(s, "summon husk 0.5 -60 2.5 {Tags:[t],NoAI:1b,Health:100f,attributes:[{id:max_health,base:100},{id:armor,base:20},{id:armor_toughness,base:20}]}");
            run(s, &format!("damage @e[tag=t,limit=1] 10 {kind}"));
            s.mobs.list.values().next().unwrap().health
        };
        assert_eq!(left(&mut s, "d:deep/frost"), 90.0);
        assert_eq!(left(&mut s, "minecraft:cactus"), 90.0);
        assert!(left(&mut s, "d:plain") > 97.0);
        run(&mut s, r#"item replace entity p1000 weapon.mainhand with stick[damage_type="d:deep/frost"]"#);
        left(&mut s, "d:nothing");
        let p = s.players.get_mut(&id).unwrap();
        p.dress();
        p.attack_ticker = 100;
        let m = *s.mobs.list.keys().next().unwrap();
        s.attack(id, m);
        assert_eq!((s.mobs.list[&m].health, s.mobs.list[&m].last_damage.unwrap().kind), (99.0, frost));

        // Hunger and difficulty go by the type.
        run(&mut s, "difficulty hard");
        s.players.get_mut(&id).unwrap().exhaustion = 0.0;
        let before = s.players[&id].health;
        run(&mut s, "damage p1000 4 d:deep/frost");
        assert_eq!((before - s.players[&id].health, s.players[&id].exhaustion), (6.0, 2.5));

        // The tags of a pack that is switched off are gone; its types stay until a restart.
        super::super::packtags::install(Default::default());
        assert!(!plain.is_fire() && !frost.bypasses_armor() && DamageKind::Fall.bypasses_armor() && !plain.is_in(&mine));
        assert!(left(&mut s, "d:deep/frost") > 97.0);
    }

    /// Enchantments a data pack brings, on things people and mobs hold, wear and shoot. (The
    /// whole of it is compared with a vanilla server by tools/enchantfx_bot.py.)
    #[test]
    fn enchantments_of_packs_do_something() {
        use crate::game::mob::{projectile as pj, slot, types_gen::id as ty};
        use crate::game::sim::{Body, Sim, environment_tests::join, redstone_tests};
        let Some(dir) = own_process("enchantments_of_packs_do_something") else { return };
        let own = |effects: Value| json!({"description": "", "supported_items": "#minecraft:enchantable/durability", "weight": 1, "max_level": 5, "anvil_cost": 1, "slots": ["any"],
            "min_cost": {"base": 1, "per_level_above_first": 1}, "max_cost": {"base": 50, "per_level_above_first": 1}, "effects": effects});
        let one = |kind: &str, k: &str, v: f64| json!([{"effect": {"type": format!("minecraft:{kind}"), k: {"type": "minecraft:linear", "base": v, "per_level_above_first": v}}}]);
        let is = |of: &str, what: &str| json!({"type": "minecraft:entity_properties", "entity": of, "predicate": {"minecraft:entity_type": what}});
        let slow = json!({"type": "minecraft:apply_mob_effect", "to_apply": "minecraft:slowness", "min_duration": 5, "max_duration": 5, "min_amplifier": 1, "max_amplifier": 1});
        let fire = json!({"type": "minecraft:damage_source_properties", "predicate": {"tags": [{"id": "#minecraft:is_fire", "expected": true}]}});
        let on = |who: &str, whom: &str, effect: Value| json!([{"enchanted": who, "affected": whom, "effect": effect}]);
        pack(
            &dir,
            &[
                ("e/enchantment/hit.json", own(json!({"minecraft:damage": [{"effect": {"type": "minecraft:add", "value": 5}, "requirements": is("this", "minecraft:zombie")}],
                    "minecraft:post_attack": on("attacker", "victim", slow.clone()), "minecraft:item_damage": one("multiply", "factor", 3.0)}))),
                ("e/enchantment/worn.json", own(json!({"minecraft:damage_immunity": [{"effect": {}, "requirements": fire}], "minecraft:damage_protection": one("add", "value", 5.0),
                    "minecraft:attributes": [{"id": "e:worn", "attribute": "minecraft:max_health", "amount": 4, "operation": "add_value"}],
                    "minecraft:post_attack": on("victim", "attacker", json!({"type": "minecraft:ignite", "duration": 4})),
                    "minecraft:location_changed": [{"effect": {"type": "minecraft:attribute", "id": "e:here", "attribute": "minecraft:armor", "amount": 3, "operation": "add_value"},
                        "requirements": {"type": "minecraft:location_check", "offsetY": -1, "predicate": {"block": {"blocks": "minecraft:stone"}}}}],
                    "minecraft:equipment_drops": [{"enchanted": "victim", "effect": {"type": "minecraft:set", "value": 0}}]}))),
                ("e/enchantment/fan.json", own(json!({"minecraft:projectile_count": one("add", "value", 2.0), "minecraft:ammo_use": [{"effect": {"type": "minecraft:set", "value": 0}}],
                    "minecraft:projectile_spawned": [{"effect": {"type": "minecraft:ignite", "duration": 10}}]}))),
                ("e/enchantment/soft.json", own(json!({"minecraft:damage": [{"effect": {"type": "minecraft:multiply", "factor": 0}}]}))),
                ("e/enchantment/hot.json", own(json!({"minecraft:tick": [{"effect": {"type": "minecraft:ignite", "duration": 1}}],
                    "minecraft:armor_effectiveness": [{"effect": {"type": "minecraft:set", "value": 1}}]}))),
                ("e/enchantment/worse.json", own(json!({"minecraft:location_changed": [{"effect": {"type": "minecraft:change_item_damage", "amount": 7}}]}))),
                ("e/enchantment/here.json", own(json!({"minecraft:location_changed": [{"effect": slow}],
                    "minecraft:tick": [{"effect": {"type": "minecraft:apply_impulse", "direction": [0, 0, 0], "coordinate_scale": [1, 1, 1], "magnitude": 1}}]}))),
            ],
        );
        read(&dir, None);
        check().unwrap();
        crate::game::enchant_fx::reload();
        let mut s = redstone_tests::sim("pack_enchantments");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let run = |s: &mut Sim, c: &str| s.console_command(c, false).join("\n").rsplit(": ").next().unwrap().to_string();
        for c in ["gamerule natural_health_regeneration false", "gamerule spawn_mobs false", "time set midnight"] {
            run(&mut s, c);
        }
        let summon = |s: &mut Sim, what: &str, more: &str| {
            s.mobs.list.clear();
            run(s, &format!("summon {what} 0.5 -60 2.5 {{Tags:[t],NoAI:1b,Health:100f,attributes:[{{id:max_health,base:100}},{{id:armor,base:0}}]{more}}}"));
        };
        let ready = |s: &mut Sim| {
            let p = s.players.get_mut(&id).unwrap();
            p.dress();
            p.attack_ticker = 100;
        };
        const T: &str = "@e[tag=t,limit=1]";

        // A blow: more harm to zombies, an effect, three times the wear; vanilla's Sharpness
        // beside it counts as ever.
        for (what, left) in [("zombie", "88.0f"), ("husk", "93.0f")] {
            summon(&mut s, what, "");
            run(&mut s, r#"item replace entity p1000 weapon.mainhand with iron_sword[enchantments={"e:hit":1,sharpness:1}]"#);
            ready(&mut s);
            let m = *s.mobs.list.keys().next().unwrap();
            s.attack(id, m);
            assert_eq!(run(&mut s, &format!("data get entity {T} Health")), left, "{what}");
            assert_eq!(run(&mut s, &format!("data get entity {T} active_effects[0].id")), "\"minecraft:slowness\"");
            assert_eq!(s.players[&id].inv.held().damage(), 3);
        }

        // Even a blow whose harm an enchantment takes away is one: it throws and wears the sword.
        summon(&mut s, "zombie", "");
        run(&mut s, r#"item replace entity p1000 weapon.mainhand with iron_sword[enchantments={"e:soft":1}]"#);
        ready(&mut s);
        let m = *s.mobs.list.keys().next().unwrap();
        s.attack(id, m);
        let it = &s.mobs.list[&m];
        assert_eq!((it.health, it.vel, s.players[&id].inv.held().damage()), (100.0, [0.0, 0.0, 0.4f32 as f64], 1));

        // What begins in a place has begun once its other effects have had their tick when it has
        // just put the thing on, and before that when it is in another block. New data takes nothing
        // of it away, nor the armour of what it wears.
        summon(&mut s, "zombie", "");
        s.run_tick();
        run(&mut s, &format!(r#"item replace entity {T} armor.chest with iron_chestplate[enchantments={{"e:here":1}}]"#));
        let lasts = |s: &mut Sim| run(s, &format!("data get entity {T} active_effects[0].duration"));
        s.run_tick();
        assert_eq!(lasts(&mut s), "100");
        s.run_tick();
        assert_eq!(lasts(&mut s), "99");
        run(&mut s, &format!("tp {T} 0.5 -60 3.5"));
        s.run_tick();
        assert_eq!(lasts(&mut s), "99");
        s.run_tick();
        run(&mut s, &format!("data merge entity {T} {{Motion:[0d,0d,0d]}}"));
        assert_eq!(run(&mut s, &format!("attribute {T} armor get")).rsplit(' ').next(), Some("6.0"));
        assert_eq!(run(&mut s, &format!("data get entity {T} current_impulse_context_reset_grace_time")), "9");
        s.run_tick();
        assert_eq!(run(&mut s, &format!("attribute {T} armor get")).rsplit(' ').next(), Some("6.0"));
        assert_eq!(lasts(&mut s), "97");

        // Wear by its own enchantment, on coming into a block, makes it another thing that has just
        // been put on, once and not again with the wear that this gives it.
        summon(&mut s, "husk", r#",equipment:{chest:{id:iron_chestplate,components:{enchantments:{"e:worse":1}}}}"#);
        for wear in [14, 28] {
            (0..4).for_each(|_| s.run_tick());
            assert_eq!(s.mobs.list.values().next().unwrap().equipment[slot::CHEST].damage(), wear);
            run(&mut s, &format!("tp {T} 0.5 -60 3.5"));
        }

        // Fire an enchantment sets hurts in the same tick, before that tick counts down, and what
        // it makes of armour goes for all harm by who holds it.
        summon(&mut s, "husk", r#",equipment:{mainhand:{id:iron_axe,components:{enchantments:{"e:hot":1}}}}"#);
        s.run_tick();
        let it = s.mobs.list.values().next().unwrap();
        assert_eq!((it.health, it.fire_ticks, it.hurt_time, it.invulnerable_time), (99.0, 19, 9, 19));
        let health = s.players[&id].health;
        run(&mut s, &format!("damage p1000 5 arrow by {T}"));
        assert_eq!(s.players[&id].health, health);
        run(&mut s, "damage p1000 6 arrow");
        assert_eq!(s.players[&id].health, health - 2.5, "the first took 3.5 of the shelter, as harm by a mob does here");
        s.players.get_mut(&id).unwrap().health = health;

        // Worn by a zombie: more health, armour while it stands on stone, a fifth of the harm
        // less and none from fire, and whoever hits it burns. Its boots stay as new, and drop:
        // what the victim wears has no say in that.
        summon(&mut s, "zombie", r#",equipment:{feet:{id:iron_boots,components:{enchantments:{"e:worn":1}}}},drop_chances:{feet:1f}"#);
        (0..2).for_each(|_| s.run_tick());
        let attr = |s: &mut Sim, a: &str| run(s, &format!("attribute {T} {a} get")).rsplit(' ').next().unwrap().parse::<f64>().unwrap();
        assert_eq!(attr(&mut s, "max_health"), 104.0);
        let bare = attr(&mut s, "armor");
        run(&mut s, "setblock 0 -61 4 stone");
        for (z, more) in [("4.5", 3.0), ("2.5", 0.0)] {
            run(&mut s, &format!("tp {T} 0.5 -60 {z}"));
            (0..2).for_each(|_| s.run_tick());
            assert_eq!(attr(&mut s, "armor"), bare + more, "at {z}");
        }
        for (kind, left) in [("in_fire", "100.0f"), ("magic", "92.0f")] {
            run(&mut s, &format!("damage {T} 10 {kind}"));
            assert_eq!(run(&mut s, &format!("data get entity {T} Health")), left, "{kind}");
        }
        assert!(s.players[&id].env.fire <= 0);
        run(&mut s, "item replace entity p1000 weapon.mainhand with iron_sword");
        ready(&mut s);
        let m = *s.mobs.list.keys().next().unwrap();
        s.mobs.list.get_mut(&m).unwrap().invulnerable_time = 0;
        s.attack(id, m);
        assert!(s.players[&id].env.fire > 60, "burns");
        assert_eq!(s.mobs.list[&m].equipment[slot::FEET].damage(), 0);
        run(&mut s, &format!("damage {T} 1000 player_attack by p1000"));
        assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == "iron_boots")), "dropped");

        // A bow: three arrows that burn, for none of one's own.
        s.mobs.list.clear();
        run(&mut s, r#"item replace entity p1000 weapon.mainhand with bow[enchantments={"e:fan":1}]"#);
        run(&mut s, "item replace entity p1000 hotbar.1 with arrow 5");
        s.use_item(id, 0);
        s.tick += 20;
        s.stop_using(id);
        let shots: Vec<_> = s.mobs.list.values().filter(|m| m.ty == ty::ARROW).collect();
        assert_eq!(shots.len(), 3);
        assert!(shots.iter().all(|m| m.fire_ticks >= 200 && pj::proj(m).unwrap().pickup == pj::Pickup::CreativeOnly && pj::proj(m).unwrap().item.component("intangible_projectile").is_some()));
        assert_eq!(s.players[&id].inv.slots[1].count, 5);
    }

    /// A world as tall as a data pack may make one (4064 blocks): blocks and light at both
    /// ends, saved and read again, and sent whole; and a dimension of more usual heights
    /// beside it.
    #[test]
    fn worlds_as_tall_as_they_get() {
        use crate::game::sim::ids;
        use crate::world::chunk::{BLOCK_MIN_BITS, Blocks, Chunk};
        use crate::world::{dim::Dim, encode, min_y, height};
        let Some(dir) = own_process("worlds_as_tall_as_they_get") else { return };
        let flat = json!({"type": "minecraft:flat", "settings": {"biome": "minecraft:plains", "layers": [{"block": "minecraft:stone", "height": 3000}]}});
        pack(
            &dir,
            &[
                ("fl/dimension_type/all.json", changed("dimension_type/overworld", json!({"min_y": -2032, "height": 4064, "logical_height": 4064}))),
                ("fl/dimension/all.json", json!({"type": "fl:all", "generator": flat})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        let open = || World::open_with(&dir, 1, 256, &GenOptions::flat()).unwrap();
        let w = open();
        assert_eq!((min_y(), height()), (-2032, 4064));
        let all = Dim::from_key("fl:all").unwrap();
        assert_eq!((all.min_y(), all.max_y(), Dim::Overworld.min_y(), Dim::Overworld.max_y()), (-2032, 2032, -64, 320));
        assert_eq!((all.heightmap_bits(), Dim::Overworld.heightmap_bits()), (12, 9));

        let glow = data::blocks::registry().block("glowstone").unwrap().default;
        let mut t = crate::game::sim::redstone_tests::sim_of(w, dir.join("none")); // it stays after `t`
        t.run_tick();
        let ran = |t: &mut crate::game::sim::Sim, c: &str| t.console_command(&format!("execute in fl:all {c}"), false)[0].clone();
        ran(&mut t, "run forceload add 0 0");
        for (cmd, said) in [
            ("run setblock 8 2031 8 glowstone", "Changed the block at 8, 2031, 8"),
            ("run setblock 8 -2032 8 glowstone", "Changed the block at 8, -2032, 8"),
            ("run setblock 8 -2031 8 air", "Changed the block at 8, -2031, 8"),
            ("run setblock 8 2032 8 stone", "That position is out of this world!"),
            ("run setblock 8 -2033 8 stone", "That position is out of this world!"),
            ("if block 3 967 3 stone if block 3 968 3 air", "Test passed"),
            ("positioned 3 0 3 positioned over world_surface run setblock ~ ~ ~ gold_block", "Changed the block at 3, 968, 3"),
            ("positioned 8 0 8 positioned over motion_blocking run setblock ~ ~-2 ~ water", "Changed the block at 8, 2030, 8"),
            ("positioned 8 0 8 positioned over ocean_floor run setblock ~1 ~-1 ~ water", "Changed the block at 9, 2031, 8"),
            ("positioned 9 0 8 positioned over ocean_floor run setblock ~ ~ ~ gold_block", "Changed the block at 9, 968, 8"),
        ] {
            assert_eq!(ran(&mut t, cmd), said, "{cmd}");
        }
        let looks = |w: &World, when: &str| {
            let c = w.chunk_if_loaded(ChunkPos { x: 0, z: 0 }).unwrap();
            assert_eq!([(8, 2031, 8), (8, -2032, 8), (8, -2031, 8), (3, 968, 3), (3, 2032, 3), (3, -2033, 3)].map(|(x, y, z)| c.at(x, y, z)), [glow, glow, ids::AIR, data::blocks::registry().block("gold_block").unwrap().default, ids::AIR, ids::AIR], "{when}");
            assert_eq!([w.block_light(8, -2031, 8), w.block_light(8, 2025, 8), w.block_light(8, -2030, 8), w.sky_light(3, 1500, 3), w.sky_light(3, 967, 3)], [14, 9, 0, 15, 0], "{when}");
            // A section's palette is sent in the order it has in memory, as on vanilla; saving
            // puts it in the order of the blocks.
            let mut c = Chunk::clone(&c);
            for s in c.sections.iter_mut() {
                let (pal, idx) = s.blocks.compact();
                s.blocks = Blocks::from_compact(pal, idx, BLOCK_MIN_BITS);
            }
            // The packet's heights take 12 bits each here, and its light 256 sections.
            let tail = encode::java_tail(&c);
            assert_eq!(tail[..4], [3, 5, 52, tail[3]], "three height maps, the first of 52 longs");
            tail
        };
        t.enter(all);
        let sent = looks(&t.world, "as built");
        t.enter(Dim::Overworld);
        t.console_command("save-all", false);
        drop(t);
        // The same world opened again: read from disk, it is what was sent before.
        let w = open();
        let p = ChunkPos { x: 0, z: 0 };
        let t = crate::game::sim::redstone_tests::sim_of(w, dir.join("none"));
        let w = t.worlds.get(all);
        let since = std::time::Instant::now();
        while !w.load_if_ready(p) {
            assert!(since.elapsed().as_secs() < 60, "no chunk");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(looks(&w, "as read again") == sent);
    }

    /// What world files may say in more than one way: blocks as a name or as an object, ranges
    /// as a number. (Terralith, Nullscape and Amplified Nether use them.)
    #[test]
    fn world_files_can_be_short() {
        let Some(dir) = own_process("world_files_can_be_short") else { return };
        let router = |down: Value| {
            let mut all = changed("worldgen/noise_settings/end", json!({}))["noise_router"].clone();
            all.as_object_mut().unwrap().values_mut().for_each(|v| *v = json!(0.0));
            all["final_density"] = down;
            all
        };
        let gradient = json!({"type": "gradient", "axis": "y", "from_coordinate": 0, "from_value": 1.0, "to_coordinate": 64, "to_value": -1.0});
        let ground = json!({"type": "sequence", "sequence": [
            {"type": "condition", "if_true": {"type": "y_above", "anchor": {"absolute": 20}, "surface_depth_multiplier": 0, "add_stone_depth": false}, "then_run": {"type": "block", "result_state": {"id": "oak_log", "properties": {"axis": "x"}}}},
            {"type": "block", "result_state": "minecraft:deepslate"},
        ]});
        let flower = json!({"type": "dual_noise", "variety": 2, "slow_noise": {"base_octave": -10}, "slow_scale": 1.0,
            "noise": {"base_octave": -3}, "scale": 1.0, "seed": 1, "states": ["poppy", {"id": "minecraft:tall_grass", "properties": {"half": "lower"}}]});
        pack(
            &dir,
            &[
                ("fl/worldgen/noise_settings/low.json", changed("worldgen/noise_settings/end", json!({
                    "default_fluid": {"id": "lava", "properties": {"level": "0"}}, "sea_level": 40, "material_rule": ground, "noise": {"min_y": 0, "height": 64}, "noise_router": router(gradient),
                    "debug_functions": [],
                }))),
                ("fl/worldgen/feature/flower.json", json!({"type": "simple_block", "to_place": flower})),
                // Enchantments name tags of blocks and mobs, which vanilla reads before them.
                ("fl/enchantment/bane.json", changed("enchantment/sharpness", json!({"supported_items": "#fl:sticks", "effects": {"damage": [{"effect": {"type": "add", "value": 3.0},
                    "requirements": {"type": "entity_properties", "entity": "this", "predicate": {"minecraft:entity_type": "#fl:fish"}}}]}}))),
                ("fl/tags/item/sticks.json", json!({"values": ["stick"]})),
                ("fl/tags/entity_type/fish.json", json!({"values": ["cod", "#minecraft:axolotl_hunt_targets"]})),
                ("fl/tags/block/rocks.json", json!({"values": ["#minecraft:base_stone_nether", "stone"]})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        // Before any other file of the packs is read, land may be made that asks for their tags.
        let rocks = data::reloaded::BlockTag::named("fl:rocks");
        assert_eq!(["basalt", "stone", "dirt"].map(|b| rocks.has(data::blocks::registry().block_index(data::blocks::registry().block(b).unwrap().default))), [true, true, false]);
        use crate::world::worldgen::{biome::Source, terrain::Generator};
        let void = data::blocks::registry().biome("the_void").unwrap();
        let land = Generator::with_settings(&json!("fl:low"), Source::Fixed(void), 1, -64, 384).unwrap().generate(0, 0);
        let st = |name: &str, props: &[(&str, &str)]| data::blocks::registry().state(name, |k| props.iter().find(|(p, _)| *p == k).map(|(_, v)| *v)).unwrap();
        assert_eq!([10, 25, 36, 41].map(|y| land.get(3, y, 3)), [st("deepslate", &[]), st("oak_log", &[("axis", "x")]), st("lava", &[]), 0]);
    }

    /// A downloaded pack's land, block for block: FLINT_PACK=pack.zip FLINT_DIM=minecraft:overworld
    /// FLINT_SEED=12345 FLINT_STRUCT=base, with base.txt from `VALIDATE_PACKS=<folder with the pack>
    /// GenDump structures 12345 base.txt minecraft:overworld $(cat base.centers)`. Run it alone.
    /// FLINT_STARTS=file: where structures start and of which pieces, from `GenDump starts`.
    /// FLINT_FIND=120: a chunk within so many of the middle for each kind of structure.
    #[test]
    #[ignore]
    fn a_packs_land_is_vanillas() {
        let var = |k: &str| std::env::var(k).ok();
        let Some(zip) = var("FLINT_PACK") else { return };
        let dir = std::env::temp_dir().join(format!("flint-packs-land-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("datapacks")).unwrap();
        std::fs::copy(&zip, dir.join("datapacks/p.zip")).unwrap();
        read(&dir, None);
        check().unwrap();
        let seed = var("FLINT_SEED").unwrap_or("12345".into());
        let overworld = World::open_with(&dir, 1, 256, &GenOptions { seed, ..normal() }).unwrap();
        let dim = crate::world::dim::Dim::from_key(&var("FLINT_DIM").unwrap_or("minecraft:overworld".into())).unwrap();
        let w = if dim == crate::world::dim::Dim::Overworld { overworld.clone() } else { World::open_dimension(&overworld, dim) };
        use crate::world::worldgen::{feature, structure};
        let g = w.generator().unwrap();
        let text = |path: String| std::fs::read_to_string(path).unwrap();
        if let Some(r) = var("FLINT_FIND") {
            structure::tests::nearest_starts(g, r.parse().unwrap()).iter().for_each(|(k, (x, z))| println!("near {k} {x},{z}"));
        }
        if let Some(file) = var("FLINT_STARTS") {
            structure::tests::check_starts(g, &text(file));
        }
        let bad = var("FLINT_STRUCT").map_or(0, |b| feature::tests::compare_structures(g, &text(format!("{b}.txt")), &text(format!("{b}.centers"))));
        drop((w, overworld));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(bad, 0);
    }

    /// Dimensions besides vanilla's three: a superflat one, one of noise with a type (and
    /// heights) of its own, and a world preset's that leaves the Nether out.
    #[test]
    fn packs_bring_their_own_dimensions() {
        use crate::game::DamageKind;
        use crate::world::dim::Dim;
        let Some(dir) = own_process("packs_bring_their_own_dimensions") else { return };
        let ow = |settings: &str, ty: &str| json!({"type": ty, "generator": {"type": "minecraft:noise", "settings": settings, "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:desert"}}});
        pack(
            &dir,
            &[
                ("fl/dimension_type/sky.json", changed("dimension_type/overworld", json!({"min_y": 0, "height": 256, "logical_height": 256, "coordinate_scale": 2.0, "timelines": "minecraft:day"}))),
                ("fl/dimension_type/dull.json", changed("dimension_type/the_end", json!({"min_y": -64, "height": 128, "logical_height": 128, "has_ender_dragon_fight": false, "timelines": []}))),
                ("fl/dimension/sky/high.json", ow("minecraft:floating_islands", "fl:sky")),
                ("fl/dimension/plain.json", json!({"type": "minecraft:overworld", "generator": {"type": "minecraft:flat", "settings": {"biome": "minecraft:plains", "layers": [{"block": "minecraft:stone", "height": 80}]}}})),
                ("fl/dimension/dull.json", json!({"type": "fl:dull", "generator": {"type": "minecraft:flat", "settings": {"biome": "minecraft:plains", "layers": []}}})),
                ("fl/worldgen/world_preset/no_nether.json", json!({"dimensions": {"minecraft:overworld": ow("minecraft:overworld", "minecraft:overworld"), "minecraft:the_end": ow("minecraft:end", "minecraft:the_end")}})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        let w = World::open_with(&dir, 1, 256, &GenOptions { level_type: "fl:no_nether".into(), seed: "1".into(), ..GenOptions::flat() }).unwrap();
        // Vanilla's first, then the others by id, and no Nether anywhere.
        assert_eq!(Dim::all().map(Dim::key).collect::<Vec<_>>(), ["minecraft:overworld", "minecraft:the_end", "fl:dull", "fl:plain", "fl:sky/high"]);
        assert_eq!((Dim::from_key("the_nether"), Dim::from_key("fl:gone"), Dim::from_key("the_end")), (None, None, Some(Dim::End)));
        let [dull, plain, sky] = ["fl:dull", "fl:plain", "fl:sky/high"].map(|k| Dim::from_key(k).unwrap());
        assert_eq!((sky.min_y(), sky.max_y(), sky.section_range(), sky.coordinate_scale()), (0, 256, 4..20, 2.0));
        assert_eq!((dull.min_y(), dull.max_y(), dull.has_dragon_fight()), (-64, 64, false));
        assert_eq!([dull, plain, sky].map(Dim::has_weather), [true; 3]);
        // The End's sky goes over a Bedrock client's End only where that is high enough.
        // Others are dimensions of the server's own, with their own heights.
        assert_eq!([Dim::End, dull, plain, sky].map(Dim::bedrock_id), [2, 1000, 1001, 1002]);
        assert_eq!([dull, plain, sky].map(|d| d.bedrock_range().len()), [8, 24, 16]);
        assert_eq!(sky.bedrock_custom().map(|c| (c.min_y, c.height, c.clouds)), Some((0, 256, Some(192))));
        assert_eq!(dull.folder(&dir), dir.join("dimensions/fl/dull"));
        assert_eq!(sky.folder(&dir), dir.join("dimensions/fl/sky/high"));

        let mut t = crate::game::sim::redstone_tests::sim_of(w, dir.clone());
        t.run_tick();
        assert_eq!(t.console_command("execute in fl:gone run seed", false), ["Unknown dimension 'fl:gone'"]);
        assert_eq!(t.console_command("execute in the_nether run seed", false)[0], "Unknown dimension 'minecraft:the_nether'");
        t.console_command("execute in fl:plain run forceload add 0 0", false);
        t.console_command("execute in fl:sky/high run forceload add 0 0", false);
        t.run_tick();
        assert_eq!(t.console_command("execute in fl:plain run setblock 3 16 3 gold_block", false), ["Changed the block at 3, 16, 3"]);
        assert_eq!(t.console_command("execute in fl:plain if block 3 15 3 stone if block 3 16 3 gold_block", false), ["Test passed"]);
        // A pack's dimension is written to its own folder.
        t.console_command("save-all", false);
        assert!(dir.join("dimensions/fl/plain/region/r.0.0.mca").exists());

        // Someone goes there: night falls with the overworld's clock, not where the type
        // has no day.
        let (p, mut rx) = crate::game::sim::environment_tests::join(&mut t, [0.5, 100.0, 0.5]);
        t.console_command("time set midnight", false);
        t.console_command("execute in fl:plain run tp @a 0.5 17 0.5", false);
        assert_eq!((t.players[&p].snap.dim, t.ent_level(p)), (plain, Some(plain)));
        assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, crate::game::Event::ChangeDimension(c) if c.dim == plain && c.world.dim() == plain)));
        t.run_tick();
        t.enter(plain);
        assert_eq!(t.sky_darken(), 11);
        t.enter(sky);
        assert_eq!(t.sky_darken(), 11);
        t.enter(dull);
        assert_eq!(t.sky_darken(), 0);
        // Dying there is answered with the overworld's spawn, and end portals work both ways.
        t.enter(plain);
        t.hurt(p, 1000.0, DamageKind::Generic, None, 0.0);
        assert!(t.players[&p].dead);
        t.handle(crate::game::ToGame::Respawn { id: p });
        assert_eq!(t.players[&p].snap.dim, Dim::Overworld);
        assert_eq!(t.console_command("execute in fl:plain positioned 0 20 0 run summon pig ~ ~ ~ {Tags:[a]}", false), ["Summoned new Pig"]);
        assert_eq!(t.console_command("execute as @e[tag=a] at @s if dimension fl:plain", false), ["Test passed"]);
        assert_eq!(t.console_command("execute in fl:sky/high run tp @e[tag=a] 4 90 4", false), ["Teleported Pig to 4.500000, 90.000000, 4.500000"]);
        assert_eq!(t.console_command("execute as @e[tag=a] at @s if dimension fl:sky/high", false), ["Test passed"]);
        t.enter(Dim::Overworld);

        // Plugins know them all, and reach each from wherever the game is.
        use crate::plugin::{BlockPos, Dimension, Host};
        let known = Host::dimensions(&*t);
        let named = |id: &str| known.iter().find(|d| d.id == id).unwrap();
        assert_eq!(known.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["minecraft:overworld", "minecraft:the_end", "fl:dull", "fl:plain", "fl:sky/high"]);
        assert_eq!((named("fl:dull").lowest, named("fl:dull").highest, named("fl:sky/high").scale), (-64, 63, 2.0));
        assert_eq!((named("minecraft:the_end").dimension, named("fl:plain").dimension), (Dimension::TheEnd, Dimension::Other(plain.index() as u32)));
        let at = |id: &str, y| BlockPos { dimension: named(id).dimension, x: 3, y, z: 3 };
        assert_eq!(Host::get_block(&mut *t, at("fl:plain", 16)), "minecraft:gold_block");
        assert_ne!(Host::get_block(&mut *t, at("minecraft:overworld", 16)), "minecraft:gold_block");
        t.enter(sky);
        Host::set_block(&mut *t, at("fl:plain", 17), "minecraft:emerald_block").unwrap();
        assert_eq!(t.console_command("execute in fl:plain if block 3 17 3 emerald_block", false), ["Test passed"]);
        let pig = t.entities(named("fl:sky/high").dimension).into_iter().find(|e| e.kind == "minecraft:pig").unwrap();
        assert_eq!(pig.location.dimension, named("fl:sky/high").dimension);
        // This world has no Nether, and a plugin does not make one.
        let nether = BlockPos { dimension: Dimension::Nether, x: 3, y: 60, z: 3 };
        assert_eq!(Host::get_block(&mut *t, nether), "minecraft:air");
        assert_eq!(Host::set_block(&mut *t, nether, "minecraft:stone").unwrap_err(), "this world has no minecraft:the_nether");
        assert!(!t.open_levels().contains(&Dim::Nether));
        t.enter(Dim::Overworld);
    }

    /// A dragon waits wherever the dimension's type says so, and each has a fight of its own.
    #[test]
    fn dragon_fights_go_by_the_dimension_type() {
        use crate::game::sim::dragon_fight_tests::{run, until_dragon};
        use crate::world::dim::Dim;
        let Some(dir) = own_process("dragon_fights_go_by_the_dimension_type") else { return };
        let flat = |ty: &str| json!({"type": ty, "generator": {"type": "minecraft:flat", "settings": {"biome": "minecraft:the_end", "layers": [{"block": "minecraft:end_stone", "height": 60}]}}});
        pack(
            &dir,
            &[
                ("fl/dimension_type/lair.json", changed("dimension_type/the_end", json!({"has_ender_dragon_fight": true}))),
                ("fl/dimension_type/calm.json", changed("dimension_type/the_end", json!({"has_ender_dragon_fight": false}))),
                ("fl/dimension/lair.json", flat("fl:lair")),
                ("fl/dimension/calm.json", flat("fl:calm")),
            ],
        );
        read(&dir, None);
        check().unwrap();
        let w = World::open_with(&dir, 1, 256, &GenOptions::flat()).unwrap();
        let [lair, calm] = ["fl:lair", "fl:calm"].map(|k| Dim::from_key(k).unwrap());
        let mut t = crate::game::sim::redstone_tests::sim_of(w, dir.clone());
        t.run_tick();
        t.console_command("gamerule spawn_mobs false", false);
        let (p, _rx) = crate::game::sim::environment_tests::join(&mut t, [0.5, 100.0, 0.5]);
        t.console_command("execute in fl:calm run tp @a 0.5 60 20.5", false);
        t.enter(calm);
        run(&mut t, 30);
        assert!(t.fight.is_none());
        t.enter(Dim::Overworld);
        t.console_command("execute in fl:lair run tp @a 0.5 60 20.5", false);
        t.enter(lair);
        until_dragon(&mut t);
        assert_eq!(t.fight.as_ref().unwrap().bar_players, [p]);
        assert_eq!(t.fight.as_ref().unwrap().exit, Some([0, 59, 0]));
        // The End's own is another one, which has not begun.
        t.enter(Dim::End);
        assert!(t.fight.is_none());
        t.enter(lair);
        // Whoever leaves no longer sees its bar.
        t.enter(Dim::Overworld);
        t.console_command("execute in overworld run tp @a 0.5 100 0.5", false);
        t.fight_drop_absent();
        t.enter(lair);
        assert!(t.fight.as_ref().unwrap().bar_players.is_empty());
        // The commands and the save go to the lair's.
        t.enter(Dim::Overworld);
        t.console_command("save-all", false);
        assert_eq!([lair, calm].map(|d| d.folder(&dir).join("data/minecraft/ender_dragon_fight.dat").exists()), [true, false]);
    }

    /// What plugins bring: files of their own, tags, and changes to parts of vanilla's files
    /// and of the world's own settings, all of it below the world's data packs.
    #[test]
    fn plugins_files_reach_the_world() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("plugins_files_reach_the_world") else { return };
        let file = |path: &str, v: Value, mode| WorldFile { path: path.into(), contents: v.to_string().into_bytes(), mode };
        let (whole, part) = (WorldFileMode::Replace, WorldFileMode::Merge);
        let source = json!({"type": "minecraft:multi_noise", "preset": null, "biomes": [
            {"biome": "one:moor", "parameters": {"temperature": 0, "humidity": 0, "continentalness": 0, "erosion": 0, "depth": 0, "weirdness": 0, "offset": 0}},
        ]});
        plugin_packs::install(vec![
            PluginPack::new(
                "one",
                "One",
                vec![
                    file("one/worldgen/biome/moor.json", changed("worldgen/biome/plains", json!({"temperature": 0.3})), whole),
                    file("minecraft/tags/worldgen/biome/is_forest.json", json!({"values": ["one:moor"]}), whole),
                    file("minecraft/dimension/overworld.json", json!({"generator": {"biome_source": source}}), part),
                    file("minecraft/worldgen/noise_settings/overworld.json", json!({"material_rule": {"type": "minecraft:block", "result_state": "minecraft:gold_block"}}), part),
                    file("minecraft/worldgen/noise/ridge.json", changed("worldgen/noise/ridge", json!({"base_octave": -3})), whole),
                    file("one/loot_table/chests/moor.json", json!({"type": "minecraft:chest", "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]}]}), whole),
                ],
            ),
            PluginPack::new(
                "two",
                "Two",
                vec![
                    file("minecraft/worldgen/noise_settings/overworld.json", json!({"sea_level": 40, "noise_router": {"temperature": 0.25}}), part),
                    file("minecraft/tags/worldgen/biome/is_forest.json", json!({"values": ["minecraft:desert"]}), whole),
                ],
            ),
        ]);
        pack(&dir, &[("minecraft/worldgen/noise/ridge.json", changed("worldgen/noise/ridge", json!({"base_octave": -5})))]);

        read(&dir, Some((&[], &[])));
        check().unwrap();
        // Both plugins' changes to the one file, and the rest of it as it was.
        let vanilla: Value = serde_json::from_slice(&crate::vanilla::datapack().get("worldgen/noise_settings/overworld").unwrap()).unwrap();
        let s = data::items::datapack_json("worldgen/noise_settings/overworld").unwrap();
        assert_eq!((&s["sea_level"], &s["noise_router"]["temperature"], &s["material_rule"]["type"]), (&json!(40), &json!(0.25), &json!("minecraft:block")));
        assert_eq!((&s["noise_router"]["erosion"], &s["noise"]), (&vanilla["noise_router"]["erosion"], &vanilla["noise"]));
        // Tags gather what every pack says.
        let forest = start_files::tag_ids("worldgen/biome", "is_forest").unwrap();
        assert!(["forest", "one:moor", "desert"].iter().all(|b| forest.iter().any(|f| f == b)), "{forest:?}");
        // The world's own pack is above the plugins.
        assert_eq!(data::items::datapack_json("worldgen/noise/ridge").unwrap()["base_octave"], json!(-5));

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
        assert_eq!(biomes.into_iter().collect::<Vec<_>>(), [data::blocks::registry().biome("one:moor").unwrap()]);
        // The world's saved settings do not know of it.
        let saved = crate::world::read_gzip_nbt(&dir.join("data/minecraft/world_gen_settings.dat")).unwrap();
        assert!(!format!("{saved:?}").contains("moor"));

        // The packs are listed and on, right above vanilla's, and stay on.
        let mut t = crate::game::sim::redstone_tests::sim_of(w, dir.clone());
        t.run_tick();
        let said = t.console_command("datapack list enabled", false).concat();
        assert!(said.contains("[vanilla (built-in)], [plugin/one (built-in)], [plugin/two (built-in)], [file/p (world)]"), "{said}");
        let said = t.console_command("datapack disable \"plugin/one\"", false).concat();
        assert!(said.contains("belongs to a plugin: /plugins off one "), "{said}");
        assert_eq!(t.console_command("loot spawn 0 100 0 loot one:chests/moor", false), ["Dropped 1 [Diamond]"]);

        // Commands take ids of any namespace, as long as there is such an entry.
        let said = t.console_command("locate biome one:moor", false).concat();
        assert!(said.contains("one:moor"), "{said}");
        let said = t.console_command("locate biome one:bog", false).concat();
        assert!(said.contains("Can't find element 'one:bog'"), "{said}");

        // Worlds that are not made of noise, or have one biome, are left alone.
        for (preset, takes) in [("normal", true), ("amplified", true), ("flat", false), ("debug_all_block_states", false), ("single_biome_surface", false)] {
            let mut ws = crate::nbt::Compound::new();
            ws.insert("dimensions", crate::nbt::Tag::Compound(crate::world::dimgen::new_dimensions(preset, None).unwrap()));
            let has = match crate::world::dimgen::terrain(Some(&ws), crate::world::dim::Dim::Overworld).unwrap().unwrap() {
                crate::world::dimgen::Terrain::Noise(n) => n.source.possible_biomes() == [data::blocks::registry().biome("one:moor").unwrap()],
                _ => false,
            };
            assert_eq!(has, takes, "{preset}");
        }
    }

    /// What vanilla refuses in a data pack for its limits, a plugin may ask for, and gets it.
    #[test]
    fn plugins_may_go_beyond_vanillas_limits() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("plugins_may_go_beyond_vanillas_limits") else { return };
        let file = |path: &str, v: Value, mode| WorldFile { path: path.into(), contents: v.to_string().into_bytes(), mode };
        let (whole, part) = (WorldFileMode::Replace, WorldFileMode::Merge);
        let up = |y: i32, block: &str| {
            json!({"feature": {"type": "minecraft:simple_block", "to_place": {"id": block}}, "placement": [
                {"type": "minecraft:heightmap", "heightmap": "WORLD_SURFACE_WG"}, {"type": "minecraft:offset", "x": 0, "y": y, "z": 0},
            ]})
        };
        let biome = json!({"features": [["one:high", up(50, "minecraft:emerald_block")]], "carvers": []});
        let source = json!({"type": "minecraft:multi_noise", "preset": null, "biomes": [
            {"biome": "one:moor", "parameters": {"temperature": 0, "humidity": 0, "continentalness": 0, "erosion": 0, "depth": 0, "weirdness": 0, "offset": 0}},
        ]});
        let pool = json!({"fallback": "minecraft:empty", "elements": [
            {"weight": 200, "element": {"element_type": "minecraft:single_pool_element", "location": "minecraft:igloo/top", "processors": "minecraft:empty", "projection": "rigid"}},
        ]});
        let files = vec![
            file("one/worldgen/placed_feature/high.json", up(40, "minecraft:gold_block"), whole),
            file("one/worldgen/biome/moor.json", changed("worldgen/biome/plains", biome), whole),
            file("minecraft/dimension/overworld.json", json!({"generator": {"biome_source": source}}), part),
            file("one/worldgen/template_pool/huts.json", pool, whole),
            file("one/tags/worldgen/biome/ours.json", json!({"values": ["one:moor", "one:not_there"]}), whole),
            file("one/villager_trade/odd.json", json!({"wants": {"id": "minecraft:stick", "count": 1000}, "gives": {"id": "minecraft:stone", "count": -5}}), whole),
        ];
        plugin_packs::install(vec![PluginPack::new("one", "One", files)]);
        read(&dir, Some((&[], &[])));
        let found = crate::data::entry_check::check_packs();
        assert_eq!(found.wrong, []);
        let odd: Vec<&str> = found.passed.iter().map(|(_, id, _)| id.as_str()).collect();
        assert!(["one:high", "one:moor", "one:huts"].iter().all(|id| odd.contains(id)), "{:?}", found.passed);
        check().unwrap();
        // (Its name is no constant: `data::reloaded` looks up those the source has among vanilla's.)
        let ours = ("worldgen/biome", "one:ours");
        assert!(start_files::tag_ids(ours.0, ours.1).is_none());

        let w = World::open_with(&dir, 1, 256, &normal()).unwrap();
        let p = ChunkPos { x: 3, z: -2 };
        let t = std::time::Instant::now();
        while !w.load_if_ready(p) {
            assert!(t.elapsed().as_secs() < 60, "no chunk");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let r = data::blocks::registry();
        let at = |name: &str| (-60..300).find(|y| (0..256).any(|i| r.block_of(w.get_block(48 + i % 16, *y, -32 + i / 16)).name == name)).unwrap_or_else(|| panic!("no {name}"));
        assert_eq!(at("emerald_block"), at("gold_block") + 10);
    }

    #[test]
    fn a_plugins_broken_file_stops_the_start() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("a_plugins_broken_file_stops_the_start") else { return };
        let merge = |path: &str, text: &str| WorldFile { path: path.into(), contents: text.into(), mode: WorldFileMode::Merge };
        plugin_packs::install(vec![PluginPack::new(
            "bad",
            "Bad",
            vec![merge("minecraft/worldgen/biome/plains.json", "{"), merge("minecraft/worldgen/biome/plain.json", "{}"), merge("minecraft/loot_table/chests/igloo_chest.json", "{}")],
        )]);
        read(&dir, None);
        let e = check().unwrap_err();
        for want in ["minecraft:plains (data pack plugin/bad): EOF", "minecraft:plain (data pack plugin/bad): there is no such file", "igloo_chest.json (data pack plugin/bad): only files"] {
            assert!(e.contains(want), "{e}");
        }
    }

    /// A file that reads well and still is of no use: the report says whose doing it is.
    #[test]
    fn the_report_names_the_plugins() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("the_report_names_the_plugins") else { return };
        let merge = |v: Value| WorldFile { path: "minecraft/worldgen/noise_settings/overworld.json".into(), contents: v.to_string().into(), mode: WorldFileMode::Merge };
        plugin_packs::install(vec![
            PluginPack::new("good", "Good", vec![merge(json!({"sea_level": 50}))]),
            PluginPack::new("idle", "Idle", vec![]),
            PluginPack::new("bad", "Bad", vec![merge(json!({"noise_router": {"erosion": {"type": "minecraft:nonsense"}}}))]),
        ]);
        read(&dir, None);
        let e = check().unwrap_err();
        assert!(e.contains("minecraft:overworld (data pack plugin/good, plugin/bad): "), "{e}");
    }

    /// Clocks and timelines of a pack, and what they, its biomes and its dimension types make of
    /// the environment. (Random packs are compared with a vanilla server by
    /// tools/parity/environment.py.)
    #[test]
    fn packs_change_the_environment() {
        use crate::game::envattr::{self, Attr, Now};
        use crate::world::dim::Dim;
        let Some(dir) = own_process("packs_change_the_environment") else { return };
        let two = |a: Value, b: Value| json!([{"ticks": 0, "value": a}, {"ticks": 50, "value": b}]);
        let timeline = json!({
            "clock": "e:tide", "period_ticks": 100,
            "time_markers": {"e:high": {"ticks": 50, "show_in_commands": true}, "e:hidden": 7},
            "tracks": {
                "gameplay/sky_light_level": {"modifier": "subtract", "keyframes": two(json!(0), json!(10))},
                "gameplay/piglins_zombify": {"keyframes": two(json!(false), json!(true))},
                "visual/sky_color": {"modifier": "multiply", "ease": "constant", "keyframes": two(json!("#ffffff"), json!("#000000"))}
            }
        });
        let nether = json!({"attributes": {"gameplay/fast_lava": false, "gameplay/water_evaporates": {"modifier": "nand", "argument": true}}, "timelines": "e:tides", "default_clock": "e:tide"});
        pack(
            &dir,
            &[
                ("e/world_clock/tide.json", json!({})),
                ("e/timeline/tides.json", timeline),
                ("minecraft/dimension_type/the_nether.json", changed("dimension_type/the_nether", nether)),
                ("minecraft/worldgen/biome/desert.json", changed("worldgen/biome/desert", json!({"attributes": {"gameplay/snow_golem_melts": {"modifier": "xor", "argument": false}}}))),
            ],
        );
        read(&dir, None);
        check().unwrap();
        assert_eq!(envattr::clocks(), ["minecraft:overworld", "minecraft:the_end", "e:tide"]);
        let mut s = crate::game::sim::redstone_tests::sim("pack_environment");
        let run = |s: &mut crate::game::sim::Sim, c: &str| s.console_command(c, false).join("\n");
        run(&mut s, "gamerule advance_time false");
        assert_eq!(run(&mut s, "time of e:tide set 125"), "Set e:tide to 125 tick(s)");
        assert_eq!(run(&mut s, "time of e:tide query e:tides"), "Timeline e:tides is at 25 tick(s)");
        assert!(run(&mut s, "execute in the_nether run time query e:tides repetition").contains('1'));
        let nether = Now::of(Dim::Nether, &s.time);
        assert_eq!((nether.everywhere(Attr::SKY_LIGHT_LEVEL).as_f32(), nether.everywhere(Attr::PIGLINS_ZOMBIFY).as_bool()), (10.0, false));
        assert_eq!([Attr::FAST_LAVA, Attr::WATER_EVAPORATES].map(|a| envattr::fixed(Dim::Nether, a).unwrap().as_bool()), [false, true]);
        let melts = |b: &str| Now::on_day(Dim::Overworld, 0).at(Attr::SNOW_GOLEM_MELTS, || data::blocks::registry().biome(b).unwrap()).as_bool();
        assert_eq!((melts("desert"), melts("badlands")), (false, true));
        // To the marker, over which it goes on in the next round.
        assert!(run(&mut s, "time of e:tide set e:high").contains("e:high"));
        assert_eq!(run(&mut s, "time of e:tide query time"), "Clock e:tide is at 150 tick(s)");
        assert!(Now::of(Dim::Nether, &s.time).everywhere(Attr::PIGLINS_ZOMBIFY).as_bool());
        let console = s.server_source(super::super::Origin::Console);
        let shown = s.suggestions(&console, "time of e:tide set ").1;
        assert_eq!(shown.iter().filter(|(n, _)| n.contains(':')).map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["e:high"]);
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
        read(&dir, None);
        check().unwrap();
        let e = World::open_with(&dir, 1, 256, &normal()).err().unwrap().to_string();
        assert!(e.contains("Feature order cycle found, involved sources") && e.contains("fl:one") && e.contains("fl:two"), "{e}");
    }

    /// Features that may lie more than a chunk out of their own (`Biome.validateRegistry`).
    #[test]
    fn far_features_stop_the_start() {
        let Some(dir) = own_process("far_features_stop_the_start") else { return };
        let square = json!({"type": "minecraft:in_square"});
        let offset = |x: Value, z: Value| json!({"type": "minecraft:offset", "x": x, "y": 0, "z": z});
        let placed = |mods: Vec<Value>| json!({"feature": {"type": "minecraft:no_op"}, "placement": mods});
        let some = json!({"type": "minecraft:trapezoid", "min": -7, "max": 7, "plateau": 0});
        let boxes = json!({"type": "minecraft:cuboid", "xz_size": {"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": 9}, "y_size": 1});
        let one_of = json!({"type": "minecraft:randomly_selected", "placements": [offset(json!(-9), json!(1)), {"type": "minecraft:fixed_placement", "positions": [[3, 0, -1]]}]});
        let mut steps = vec![json!([]); 11];
        steps[9] = json!(["fl:just", "fl:twice", "fl:boxes", placed(vec![offset(json!(-16), json!(0)), offset(json!(0), json!(-1))])]);
        let moor = changed("worldgen/biome/plains", json!({ "features": steps }));
        pack(
            &dir,
            &[
                // (No biome has this one.)
                ("fl/worldgen/placed_feature/alone.json", placed(vec![square.clone(), square.clone(), square.clone()])),
                ("fl/worldgen/placed_feature/just.json", placed(vec![square.clone(), offset(json!(16), json!(-16)), one_of.clone()])),
                ("fl/worldgen/placed_feature/twice.json", placed(vec![square.clone(), square.clone(), offset(some.clone(), some)])),
                ("fl/worldgen/placed_feature/boxes.json", placed(vec![one_of, square.clone(), boxes, square])),
                ("fl/worldgen/biome/moor.json", moor.clone()),
                ("fl/worldgen/biome/moor_too.json", moor),
            ],
        );
        read(&dir, None);
        let e = check().unwrap_err();
        let far = "fl:just (features[9][0]) has [-25, 32], fl:twice (features[9][1]) has [-7, 37], fl:boxes (features[9][2]) has [-9, 53], [unregistered] (features[9][3]) has [-17, 0]";
        assert!(e.contains(&format!("Errors in element fl:moor: Placement(s) cover too large domain in XZ plane, must be at most [-16, 31]: {far}")), "{e}");
        // Each is told of once.
        assert!(!e.contains("moor_too") && !e.contains("alone"), "{e}");
    }

    #[test]
    fn broken_entries_stop_the_start() {
        let Some(dir) = own_process("broken_entries_stop_the_start") else { return };
        // A file that is no JSON is found while reading.
        pack(&dir, &[("fl/enchantment/none.json", json!({"max_level": 0})), ("fl/worldgen/biome/bad.json", json!({"temperature": "hot"}))]);
        let cut = dir.join("datapacks/p/data/fl/trade_set/cut.json");
        std::fs::create_dir_all(cut.parent().unwrap()).unwrap();
        std::fs::write(&cut, "{\"amount\": 1").unwrap();
        read(&dir, None);
        let e = check().unwrap_err();
        assert!(e.contains("Errors in registry minecraft:trade_set") && e.contains("fl:cut (data pack file/p): "), "{e}");
        // The others are told of with it.
        assert!(e.contains("fl:none") && e.contains("No key weight") && e.contains("fl:bad") && e.contains("Not a number: \"hot\""), "{e}");
    }

    /// Packs that take entries of vanilla's away, or put a broken file in their place, in vanilla's words
    /// (tools/parity/load_packs.py).
    #[test]
    fn what_vanilla_needs_is_missed() {
        let Some(dir) = own_process("what_vanilla_needs_is_missed") else { return };
        pack(&dir, &[("minecraft/enchantment/sharpness.json", json!({})), ("minecraft/tags/enchantment/treasure.json", json!({"values": ["fl:none"]})), ("fl/dimension/x.json", json!({}))]);
        let filter = json!({"block": [{"path": "enchantment/mending"}, {"path": "worldgen/feature/oak\\.json"}, {"path": "jukebox_song/cat"}]});
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), json!({"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": filter}).to_string()).unwrap();
        read(&dir, None);
        let e = check().unwrap_err();
        assert!(e.contains(">> Errors in element minecraft:sharpness: No key "), "{e}");
        let unbound = |reg: &str, ids: &str| format!(">> Errors in element minecraft:{reg}: Unbound values in registry ResourceKey[minecraft:root / minecraft:{reg}]: [{ids}]");
        assert!(e.contains(&unbound("enchantment", "minecraft:mending, fl:none, minecraft:sharpness")) && e.contains(&unbound("worldgen/feature", "minecraft:oak")), "{e}");
        // (Dimensions come later, and what items need.)
        assert!(!e.contains("fl:x") && !e.contains("jukebox_song"), "{e}");
    }

    /// Something has to be left of the kinds of animals, their sounds and the paintings.
    #[test]
    fn no_start_without_any_wolf() {
        let Some(dir) = own_process("no_start_without_any_wolf") else { return };
        let mut one = changed("pig_variant/cold", json!({}));
        one["spawn_conditions"] = json!([{"priority": 0}]);
        pack(&dir, &[("fl/pig_variant/one.json", one)]);
        let filter = json!({"block": [{"path": "(wolf_sound|pig|cow)_variant/.*"}, {"path": "cat_variant/[a-r].*"}]});
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), json!({"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": filter}).to_string()).unwrap();
        read(&dir, None);
        let e = check().unwrap_err();
        let none = |reg: &str| format!("\n>> Errors in element minecraft:{reg}: Registry must be non-empty: minecraft:{reg}");
        assert!(e.contains("Errors in registry minecraft:root") && e.contains(&(none("cow_variant") + &none("wolf_sound_variant"))), "{e}");
        assert_eq!(e.matches("non-empty").count(), 2, "{e}");
    }

    /// Tags of blocks and kinds of mobs that vanilla's own land, dimensions and enchantments cannot do
    /// without: one that a pack broke (what it names is not there), and one that it takes away.
    #[test]
    fn vanillas_files_need_their_tags() {
        let Some(dir) = own_process("vanillas_files_need_their_tags") else { return };
        let unknown = json!({"values": ["minecraft:nothing"]});
        pack(&dir, &[("minecraft/tags/block/mud.json", unknown), ("minecraft/tags/block/infiniburn_end.json", json!({"values": [{"id": "minecraft:nothing", "required": false}, "dirt"]}))]);
        let filter = json!({"block": [{"path": "tags/entity_type/sensitive_to_smite\\.json"}]});
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), json!({"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": filter}).to_string()).unwrap();
        read(&dir, None);
        let e = check().unwrap_err();
        // (`lush_ground_replaceable` needs it by way of three others.)
        assert!(e.contains(">> Errors in element minecraft:clay_with_dripleaves: Missing tag: 'minecraft:lush_ground_replaceable' in 'minecraft:block'"), "{e}");
        assert!(e.contains(">> Errors in element minecraft:smite: Missing tag: 'minecraft:sensitive_to_smite' in 'minecraft:entity_type'"), "{e}");
        assert!(e.contains("ResourceKey[minecraft:root / minecraft:enchantment]: [minecraft:smite]") && e.contains("minecraft:moss_patch,") && !e.contains("the_end"), "{e}");
    }

    /// A plugin's tag may name what is not there (another plugin's block, say): the rest of it counts.
    #[test]
    fn a_plugins_tag_does_not_cost_the_start() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("a_plugins_tag_does_not_cost_the_start") else { return };
        let file = |path: &str, v: Value| WorldFile { path: path.into(), contents: v.to_string().into_bytes(), mode: WorldFileMode::Replace };
        plugin_packs::install(vec![PluginPack::new("one", "One", vec![file("minecraft/tags/block/mud.json", json!({"values": ["other:mud", "#other:muds", "minecraft:gold_block"]}))])]);
        read(&dir, None);
        check().unwrap();
        let mud = crate::game::predicate::read_tag("block", "minecraft:mud").unwrap();
        assert!(mud.iter().any(|b| b.ends_with("gold_block")) && mud.iter().any(|b| b.ends_with("muddy_mangrove_roots")) && !mud.iter().any(|b| b.starts_with("other:")), "{mud:?}");
    }

    /// One broken pack in the plugins folder is left out alone: what the others bring counts.
    #[test]
    fn a_plugins_broken_recipe_costs_only_that_plugin() {
        use crate::game::plugin_packs::{self, PluginPack};
        use crate::game::sim::commands::functions::Functions;
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("a_plugins_broken_recipe_costs_only_that_plugin") else { return };
        let file = |path: &str, text: &str| WorldFile { path: path.into(), contents: text.into(), mode: WorldFileMode::Replace };
        plugin_packs::install(vec![
            PluginPack::new("old", "Old", vec![file("old/recipe/map.json", r#"{"type": "minecraft:crafting_shapeless", "ingredients": 5}"#), file("old/function/a.mcfunction", "say old")]),
            PluginPack::new("older", "Older", vec![file("older/predicate/p.json", "[7]"), file("older/function/a.mcfunction", "say older")]),
            PluginPack::new("good", "Good", vec![file("good/function/a.mcfunction", "say good"), file("good/loot_table/x.json", r#"{"type": "minecraft:chest"}"#)]),
            // (The game's own chests ask for that tag, which nobody can read with it.)
            PluginPack::new("tagged", "Tagged", vec![file("minecraft/tags/enchantment/on_random_loot.json", r#"{"values": ["tagged:none"]}"#)]),
        ]);
        read(&dir, None);
        check().unwrap();
        let mut fns = Functions::load(&dir, 2, Default::default());
        let there = |fns: &Functions| ["old:a", "older:a", "good:a"].map(|id| fns.has(id));
        assert_eq!(there(&fns), [false, false, true]);
        let told = fns.plugins_left_out();
        assert!(told.len() == 3 && told[0].starts_with("old has data pack files") && told[1].starts_with("older has") && told[2].starts_with("tagged has"), "{told:?}");
        // They stay out, or `/reload` would keep what it has for good.
        assert!(fns.reload(None));
        assert_eq!(there(&fns), [false, false, true]);
        // A pack of the world's own is another matter: as in vanilla, nothing is read then.
        pack(&dir, &[("own/recipe/map.json", json!({"type": "minecraft:crafting_shapeless", "ingredients": 5}))]);
        assert!(!fns.reload(None));
        assert_eq!(there(&fns), [false, false, true]);
        assert_eq!(there(&Functions::load(&dir, 2, Default::default())), [false; 3]);
    }

    /// What `--check-plugins` says of data packs before somebody updates.
    #[test]
    fn packs_are_looked_over_without_a_server() {
        use crate::game::plugin_packs::PluginPack;
        use crate::plugin::{WorldFile, WorldFileMode};
        let Some(dir) = own_process("packs_are_looked_over_without_a_server") else { return };
        let file = |path: &str, text: &str| WorldFile { path: path.into(), contents: text.into(), mode: WorldFileMode::Replace };
        pack(&dir, &[("own/predicate/p.json", json!([7])), ("own/worldgen/biome/x.json", json!({}))]);
        let plugins = vec![
            PluginPack::new("old", "Old", vec![file("old/recipe/map.json", r#"{"type": "minecraft:crafting_shapeless", "ingredients": 5}"#)]),
            PluginPack::new("good", "Good", vec![file("good/function/a.mcfunction", "say good"), file("good/function/b.mcfunction", "sey good")]),
        ];
        let (lines, good) = look_over(&dir, plugins, false);
        let told = lines.join("\n");
        assert!(!good, "{told}");
        for want in ["the server would not start with these files:\n  own:x: No key ", "Data pack plugin/old: would be left out: recipe old:map", "Data pack file/p: would switch off all data packs: predicate own:p", "good:b: "] {
            assert!(told.contains(want), "{want} is not in {told}");
        }
        assert!(!told.contains("plugin/good") && !dir.join("level.dat").exists(), "{told}");
    }

    #[test]
    fn items_need_their_songs() {
        let Some(dir) = own_process("items_need_their_songs") else { return };
        pack(&dir, &[("fl/recipe/x.json", json!({}))]);
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": {"block": [{"path": "jukebox_song/cat"}]}}"#).unwrap();
        read(&dir, None);
        assert_eq!(check().unwrap_err(), "Missing element ResourceKey[minecraft:jukebox_song / minecraft:cat]");
    }

    #[test]
    fn no_land_without_its_biomes() {
        let Some(dir) = own_process("no_land_without_its_biomes") else { return };
        pack(&dir, &[("minecraft/worldgen/biome/plains.json", changed("worldgen/biome/plains", json!({})))]);
        let filter = json!({"block": [{"path": "worldgen/biome/(plains|desert)\\.json"}, {"path": "dimension_type/the_end"}]});
        std::fs::write(dir.join("datapacks/p/pack.mcmeta"), json!({"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": filter}).to_string()).unwrap();
        read(&dir, None);
        let e = check().unwrap_err();
        assert!(e.contains("minecraft:worldgen/biome]: [minecraft:desert]") && e.contains("minecraft:dimension_type]: [minecraft:the_end]"), "{e}");
    }

    /// A pack's trades may lie under a name of its own.
    #[test]
    fn trades_under_a_packs_own_name() {
        use crate::game::{loot, trade};
        let Some(dir) = own_process("trades_under_a_packs_own_name") else { return };
        pack(
            &dir,
            &[
                ("shop/villager_trade/fruit/apples.json", json!({"wants": {"id": "minecraft:emerald"}, "gives": {"id": "minecraft:apple"}})),
                ("shop/tags/villager_trade/fruit.json", json!({"values": ["shop:fruit/apples"]})),
                ("minecraft/trade_set/farmer/level_1.json", json!({"trades": ["shop:fruit/apples"], "amount": 1})),
                ("shop/trade_set/stall/level_1.json", json!({"trades": "#shop:fruit", "amount": 1})),
            ],
        );
        read(&dir, None);
        check().unwrap();
        for (trader, set) in [("minecraft:farmer", "farmer/level_1"), ("shop:stall", "shop:stall/level_1")] {
            let mut offers = Vec::new();
            trade::roll_set(set, &loot::Ctx { random: loot::Rand::seeded(1), ..Default::default() }, &mut offers);
            assert_eq!(offers.iter().map(|o| o.sell.info().name).collect::<Vec<_>>(), ["apple"], "{set}");
            assert!(trade::known(Some(trader)).iter().any(|t| t.level == 1 && t.id == "shop:fruit/apples"), "{trader}");
        }
    }

    /// `trade_rebalance` brings its own trades, and only to worlds made with it.
    #[test]
    fn the_trade_experiment_changes_the_trades() {
        let level = |n: &str| start_files::tag_ids("villager_trade", n).unwrap();
        let test = "the_trade_experiment_changes_the_trades";
        assert!(std::env::var_os("FLINT_PACK_TEST_WORLD").is_some() || !level("librarian/level_1").iter().any(|t| t.contains("swamp")));
        let Some(dir) = own_process(test) else { return };
        read(&dir, Some((&["vanilla".into(), "trade_rebalance".into()], &[])));
        check().unwrap();
        assert!(level("librarian/level_1").iter().any(|t| t == "librarian/1/emerald_and_book_swamp_enchanted_book"));
        assert!(crate::game::loot::exists("villager_trade", "librarian/1/emerald_and_book_swamp_enchanted_book"));
    }
}
