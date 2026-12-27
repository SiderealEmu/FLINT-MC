//! What the enabled data packs add to the registries vanilla reads once, before the world
//! opens (`RegistryDataLoader.WORLD_REGISTRIES` and the dimensions): world generation,
//! dimension types, enchantments, mob variants, trades and the like. `/reload` never
//! touches them.
//!
//! The pack loader (`game::start_packs`) fills this in before anything else looks at the
//! game's data. From then on `items::datapack_json` finds the packs' files under vanilla's
//! paths ("worldgen/biome/plains") and, for other namespaces, under
//! "worldgen/biome/ns:path"; the biome list and the registries Java clients are told of
//! include them too.

use super::packed::Packed;
use parking_lot::RwLock;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// The registries, by their folder below `data/<namespace>/`.
pub const REGISTRIES: [&str; 56] = [
    "dimension_type",
    "worldgen/biome",
    // Flint's own (`biome_looks`).
    "worldgen/biome_look",
    // Flint's own (`java::stay`).
    "dimension_crossing",
    "chat_type",
    "worldgen/carver",
    "worldgen/feature",
    "worldgen/placed_feature",
    "worldgen/structure",
    "worldgen/structure_set",
    "worldgen/processor_list",
    "worldgen/template_pool",
    "worldgen/noise_settings",
    "worldgen/noise",
    "worldgen/density_function",
    "worldgen/material_rule",
    "worldgen/material_condition",
    "worldgen/world_preset",
    "worldgen/flat_level_generator_preset",
    "trim_pattern",
    "trim_material",
    "trial_spawner",
    "wolf_variant",
    "wolf_sound_variant",
    "pig_variant",
    "pig_sound_variant",
    "frog_variant",
    "cat_variant",
    "cat_sound_variant",
    "cow_variant",
    "cow_sound_variant",
    "sulfur_cube_archetype",
    "chicken_variant",
    "chicken_sound_variant",
    "zombie_nautilus_variant",
    "painting_variant",
    "damage_type",
    "worldgen/multi_noise_biome_source_parameter_list",
    "banner_pattern",
    "enchantment",
    "enchantment_provider",
    "jukebox_song",
    "instrument",
    "test_environment",
    "test_instance",
    "dialog",
    "world_clock",
    "timeline",
    "villager_trade",
    "trade_set",
    "decorated_pot_pattern",
    "block_transformer",
    "worldgen/block_state_provider",
    "block_sound_set",
    "dispense_behavior",
    // Not a world registry, but read right after them (`DIMENSION_REGISTRIES`).
    "dimension",
];

/// The packs' files, by path. A tag's file is what the packs' files for it merge into;
/// None: that tag could not be loaded, or a pack takes vanilla's file away.
pub type Files = BTreeMap<String, Option<Arc<Value>>>;

/// A file that is no JSON.
pub struct Unread {
    pub registry: &'static str,
    pub id: String,
    pub pack: String,
    pub why: String,
}

struct Start {
    files: BTreeMap<String, Option<Packed>>,
    /// The paths vanilla has no file for.
    added: Vec<&'static str>,
    patches: BTreeMap<String, Vec<Packed>>,
    in_tags: Vec<(&'static str, String)>,
    by_plugins: BTreeSet<String>,
    unread: Vec<Unread>,
}

static START: OnceLock<Start> = OnceLock::new();

/// The packs' tags of blocks, items, kinds of entities and so on. All tags are read again right
/// after the start, but the files that are only read at the start name them (enchantments, world
/// generation, dimension types).
static TAGS: RwLock<Files> = RwLock::new(Files::new());

pub fn install_tags(tags: Files) {
    *TAGS.write() = tags;
}

/// A tag's file by its path, until the packs' tags are read for good (None: no pack has it;
/// Some(None): it could not be loaded).
pub fn early_tag(path: &str) -> Option<Option<Arc<Value>>> {
    TAGS.read().get(path).cloned()
}

/// Whether packs take away or broke a tag: one of those, or one of the registries read at the start.
pub fn tag_gone() -> bool {
    TAGS.read().values().any(|t| t.is_none()) || START.get().is_some_and(|s| s.files.iter().any(|(path, f)| f.is_none() && path.starts_with("tags/")))
}

/// The paths of all those tags.
pub fn early_tags() -> Vec<String> {
    TAGS.read().keys().cloned().collect()
}

/// Put the packs' files in place, once, before anything reads the game's data. `patches`:
/// see `patches`; `in_tags`, `unread`: see there; `by_plugins`: the paths of the files that are a
/// plugin's, or that one has changed.
pub fn install(files: Files, patches: BTreeMap<String, Vec<Value>>, in_tags: Vec<(&'static str, String)>, by_plugins: BTreeSet<String>, unread: Vec<Unread>) {
    if files.is_empty() && patches.is_empty() && unread.is_empty() {
        return;
    }
    let vanilla = crate::vanilla::datapack();
    let added = files.keys().filter(|k| !vanilla.contains(k)).map(|k| &*Box::leak(k.clone().into_boxed_str())).collect();
    // (They are asked for at the start, and hardly ever again.)
    let files = files.into_iter().map(|(k, v)| (k, v.map(|v| Packed::new(&v)))).collect();
    let patches = patches.into_iter().map(|(k, v)| (k, v.iter().map(Packed::new).collect())).collect();
    if START.set(Start { files, added, patches, in_tags, by_plugins, unread }).is_err() {
        log::error!("the data packs' world files were already in place");
    }
}

/// The files that are no JSON: the server will not start with them, once it has looked at the others too.
pub fn unread() -> &'static [Unread] {
    START.get().map_or(&[], |s| &s.unread)
}

/// Entries (registry and id) that tags need and nobody has, or that a pack has a file for, which
/// may turn out to be broken.
pub fn in_tags() -> &'static [(&'static str, String)] {
    START.get().map_or(&[], |s| &s.in_tags)
}

/// Whether an entry is as a plugin wants it. Those may hold what vanilla refuses.
pub fn by_plugin(registry: &str, id: &str) -> bool {
    START.get().is_some_and(|s| !s.by_plugins.is_empty() && s.by_plugins.contains(&format!("{registry}/{id}")))
}

/// Whether a data pack changes anything that is only read at the start.
pub fn any() -> bool {
    START.get().is_some()
}

/// A number that tells one set of pack files from another (0: there are none).
pub fn fingerprint() -> u64 {
    static F: OnceLock<u64> = OnceLock::new();
    *F.get_or_init(|| {
        START.get().map_or(0, |s| {
            let patches = s.patches.iter().map(|(k, v)| (format!("{k} patches"), Some(Arc::new(Value::Array(v.iter().map(Packed::open).collect())))));
            hash(s.files.iter().map(|(k, v)| (k.clone(), v.as_ref().map(|v| Arc::new(v.open())))).chain(patches))
        })
    })
}

/// JSON merge patches for a file that no pack has: a dimension's, whose entry stands in the
/// world's own settings ("dimension/overworld"). Applied in order.
pub fn patches(path: &str) -> Vec<Value> {
    START.get().and_then(|s| s.patches.get(path)).map_or(Vec::new(), |v| v.iter().map(Packed::open).collect())
}

/// FNV-1a over the paths and contents, never 0.
fn hash(files: impl Iterator<Item = (String, Option<Arc<Value>>)>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |b: &[u8]| b.iter().chain(&[0]).for_each(|&b| h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    for (k, v) in files {
        add(k.as_bytes());
        add(v.as_ref().map_or(String::new(), |v| v.to_string()).as_bytes());
    }
    h.max(1)
}

/// Whether a pack takes away this file of vanilla's.
pub fn gone(path: &str) -> bool {
    START.get().and_then(|s| s.files.get(path)).is_some_and(|f| f.is_none())
}

/// Vanilla's entries that packs take away: their registries and names.
pub fn taken_away() -> impl Iterator<Item = (&'static str, &'static str)> {
    let files = START.get().into_iter().flat_map(|s| s.files.iter());
    files.filter(|(_, f)| f.is_none()).filter_map(|(path, _)| REGISTRIES.into_iter().find_map(|reg| Some((reg, path.strip_prefix(reg)?.strip_prefix('/')?))))
}

/// Whether the packs have this file.
pub fn has(path: &str) -> bool {
    START.get().and_then(|s| s.files.get(path)).is_some_and(|f| f.is_some())
}

/// A pack's file (Some(None): a tag the packs broke, or a file they take away). It is made anew
/// for each who asks: keep what is needed of it.
pub fn get(path: &str) -> Option<Option<Value>> {
    START.get()?.files.get(path).map(|f| f.as_ref().map(|f| without_nulls(f.open())))
}

/// Without the fields that are `null`: for Minecraft they are not there.
fn without_nulls(mut v: Value) -> Value {
    fn clean(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.retain(|_, v| !v.is_null());
                o.values_mut().for_each(clean);
            }
            Value::Array(l) => l.iter_mut().for_each(clean),
            _ => {}
        }
    }
    clean(&mut v);
    v
}

/// A value of a tag file: what it names, and whether the tag needs it.
pub fn tag_entry(v: &Value) -> (&str, bool) {
    match v {
        Value::String(s) => (s, true),
        Value::Object(o) => (o.get("id").and_then(Value::as_str).unwrap_or(""), o.get("required").and_then(Value::as_bool).unwrap_or(true)),
        _ => ("", true),
    }
}

/// The elements a tag's file cannot do without, by their whole ids.
pub fn needs(file: &Value) -> impl Iterator<Item = String> + '_ {
    let values = file.get("values").and_then(Value::as_array).into_iter().flatten();
    values.map(tag_entry).filter(|(id, required)| *required && !id.starts_with('#')).map(|(id, _)| full(id))
}

/// The packs' files vanilla has none for, below a folder ("worldgen/structure/").
pub fn added(prefix: &str) -> impl Iterator<Item = &'static str> + use<'_> {
    START.get().map_or(&[][..], |s| &s.added).iter().copied().filter(move |p| p.starts_with(prefix))
}

/// Every file of the packs in a registry, as (id without `minecraft:`, contents).
pub fn entries(registry: &str) -> impl Iterator<Item = (&'static str, Value)> + use<'_> {
    as_written(registry).map(|(id, v)| (id, without_nulls(v)))
}

/// The same just as they stand in the files.
pub fn as_written(registry: &str) -> impl Iterator<Item = (&'static str, Value)> + use<'_> {
    files_in(registry).map(|(id, f)| (id, f.open()))
}

/// The ids alone.
pub fn ids(registry: &str) -> impl Iterator<Item = &'static str> + use<'_> {
    files_in(registry).map(|(id, _)| id)
}

fn files_in(registry: &str) -> impl Iterator<Item = (&'static str, &'static Packed)> + use<'_> {
    START
        .get()
        .into_iter()
        .flat_map(|s| s.files.iter())
        .filter_map(move |(k, v)| Some((k.strip_prefix(registry)?.strip_prefix('/')?, v.as_ref()?)))
}

/// An id's path below its folder: "plains" for `minecraft:plains`, else the id itself.
pub fn key(ns: &str, path: &str) -> String {
    if ns == "minecraft" { path.to_string() } else { format!("{ns}:{path}") }
}

/// The whole id for one that may leave out `minecraft:`.
pub fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// A tag's members in the order vanilla holds them, nested tags in place, each once, without
/// `minecraft:` (None: there is no such tag).
pub fn tag_ids(registry: &str, tag: &str) -> Option<Vec<String>> {
    fn add(registry: &str, tag: &str, out: &mut Vec<String>, depth: u8) -> bool {
        let strip = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
        let Some(j) = super::items::datapack_json(&format!("tags/{registry}/{}", strip(tag))) else { return false };
        for v in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
            let Some(id) = v.as_str().or_else(|| v.get("id")?.as_str()) else { continue };
            match id.strip_prefix('#') {
                Some(t) if depth < 32 => {
                    add(registry, t, out, depth + 1);
                }
                Some(_) => {}
                None if out.iter().any(|o| *o == strip(id)) => {}
                None => out.push(strip(id)),
            }
        }
        true
    }
    let mut out = Vec::new();
    add(registry, tag.trim_start_matches('#'), &mut out, 0).then_some(out)
}

/// The order vanilla gives the entries of a registry it reads from files: by file path,
/// then by namespace (`Identifier.compareTo`). Takes ids with or without `minecraft:`.
pub fn id_order(a: &str, b: &str) -> Ordering {
    let split = |s: &'_ str| -> (String, String) {
        let (ns, path) = s.split_once(':').unwrap_or(("minecraft", s));
        (format!("{path}.json"), ns.to_string())
    };
    split(a).cmp(&split(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_sort_by_path_then_namespace() {
        let mut v = vec!["zebra:a", "plains", "ab:plains", "forest/x", "forest", "forest_a", "z:plains"];
        v.sort_by(|a, b| id_order(a, b));
        assert_eq!(v, ["zebra:a", "forest", "forest/x", "forest_a", "ab:plains", "plains", "z:plains"]);
    }

    /// The registry list names the folders vanilla's own data has.
    #[test]
    fn vanilla_has_the_registries() {
        let names: Vec<&str> = crate::vanilla::datapack().names().collect();
        for r in REGISTRIES {
            let has = names.iter().any(|n| n.strip_prefix(r).is_some_and(|x| x.starts_with('/')));
            assert_eq!(has, !matches!(r, "dimension" | "worldgen/biome_look" | "dimension_crossing"), "{r}");
        }
    }
}
