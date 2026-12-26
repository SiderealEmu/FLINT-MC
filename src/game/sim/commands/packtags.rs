//! Data pack tags (vanilla `TagLoader`): every pack's `tags/<registry>/<path>.json` for the
//! same tag merges in pack order (the vanilla pack's own file included), a file with
//! `"replace": true` drops what came before it, and a tag with a missing required entry
//! is left out. The result goes to `items::replace_datapack_overlay`, so every reader of
//! tag files sees it, and the block and item tags are rebuilt from it. Function tags are
//! the function library's own (functions.rs).

use crate::data::items::{self, Overlay};
use crate::game::codec::{self, C, D, F, Read};
use crate::game::predicate;
use serde_json::Value;
use super::packcheck;
pub(super) use crate::data::start_files::needs;
use crate::data::start_files::{full, tag_entry as entry};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A tag file's path below `tags/` as (registry, path): `worldgen/biome/is_ocean` is
/// (`worldgen/biome`, `is_ocean`), `block/mineable/axe` is (`block`, `mineable/axe`).
pub(super) fn split(rest: &str) -> Option<(&str, &str)> {
    let cut = if rest.starts_with("worldgen/") { rest.match_indices('/').nth(1)?.0 } else { rest.find('/')? };
    let (reg, path) = (&rest[..cut], &rest[cut + 1..]);
    is_registry(reg).then_some((reg, path))
}

/// Whether anything looks for tags in `tags/<reg>/`. (Packs for several versions of the game
/// bring the folders of older ones too, such as `tags/blocks/`.)
fn is_registry(reg: &str) -> bool {
    BUILT_IN.split(' ').any(|r| r == reg) || crate::data::start_files::REGISTRIES.contains(&reg) || KINDS.contains(&reg)
}

/// The registries that are part of the game itself (`BuiltInRegistries`).
const BUILT_IN: &str = "activity attribute attribute_type block block_entity_type block_predicate_type chunk_status command_argument_type command_suggestion_type \
    consume_effect_type context_float_provider_type context_int_provider_type context_key_set creative_mode_tab custom_stat data_component_predicate_type \
    data_component_type debug_subscription dialog_action_type dialog_body_type dialog_type dispense_behavior_type enchantment_effect_component_type \
    enchantment_entity_effect_type enchantment_level_based_value_type enchantment_location_based_effect_type enchantment_provider_type \
    enchantment_value_effect_type entity_sub_predicate_type entity_type environment_attribute float_provider_type fluid game_event game_rule \
    height_provider_type incoming_rpc_methods input_control_type int_provider_type item loot_condition_type loot_function_type loot_nbt_provider_type \
    loot_pool_entry_type loot_score_provider_type map_decoration_type memory_module_type menu mob_effect number_format_type outgoing_rpc_methods \
    particle_type permission_check_type permission_type point_of_interest_type pos_rule_test position_source_type potion recipe_book_category \
    recipe_display recipe_serializer recipe_type rule_block_entity_modifier rule_test_type sensor_type slot_display slot_source_type sound_event \
    spawn_condition_type stat_type test_environment_definition_type test_function test_instance_type ticket_type trigger_type villager_profession \
    villager_type worldgen/biome_source worldgen/block_state_provider_type worldgen/carver_type worldgen/chunk_generator worldgen/density_function_type \
    worldgen/feature_size_type worldgen/feature_type worldgen/foliage_placer_type worldgen/material_condition_type worldgen/material_rule_type \
    worldgen/placement_modifier_type worldgen/pool_alias_binding worldgen/root_placer_type worldgen/structure_piece worldgen/structure_placement \
    worldgen/structure_pool_element worldgen/structure_processor worldgen/structure_type worldgen/tree_decorator_type worldgen/trunk_placer_type";

/// The overlay path of a tag: vanilla's own path for `minecraft:`, else with the namespace.
fn key(reg: &str, ns: &str, path: &str) -> String {
    if ns == "minecraft" { format!("tags/{reg}/{path}") } else { format!("tags/{reg}/{ns}:{path}") }
}

/// Registries whose elements Flint can check by id (others take any id).
fn checked_element(reg: &str, id: &str, _required: bool) -> Option<bool> {
    (matches!(reg, "block" | "item" | "entity_type" | "fluid" | "mob_effect" | "game_event" | "potion" | "point_of_interest_type") || crate::data::start_files::REGISTRIES.contains(&reg))
        .then(|| crate::game::predicate::element_exists(reg, id))
}

/// A file of the vanilla data pack itself (not what the installed packs made of it).
pub(super) fn vanilla_json(path: &str) -> Option<Value> {
    serde_json::from_slice(&crate::vanilla::datapack().get(path)?).ok()
}

/// Merge the packs' tag files. `files`: (registry, "ns:path") -> the files in pack order,
/// each with its pack's position in the selection; `vanilla_at`: the vanilla pack's position;
/// `gone`: vanilla's files that a pack takes away; `packs`: the selection; `tell` hears of the
/// tags that do not load (their registry, and what is wrong).
pub(super) fn merge(files: BTreeMap<(String, String), Vec<(usize, Value)>>, vanilla_at: Option<usize>, gone: &BTreeSet<&'static str>, packs: &[String], tell: &mut dyn FnMut(&str, String)) -> Overlay {
    merge_checked(files, vanilla_at, gone, &|_| true, &checked_element, Some((packs, tell)))
}

/// Tags with their values, each with its pack's position in the selection.
type Merged = BTreeMap<(String, String), Vec<(usize, Value)>>;

/// The same file, but the tag can do without all it names.
pub(super) fn needing_nothing(file: &Value) -> Value {
    let values = file.get("values").and_then(Value::as_array).into_iter().flatten();
    let values: Vec<Value> = values.map(|v| serde_json::json!({ "id": entry(v).0, "required": false })).collect();
    serde_json::json!({ "replace": file.get("replace").and_then(Value::as_bool) == Some(true), "values": values })
}

/// Whether a registry has an element, which the tag may need (None: not a registry that can be asked).
type Exists<'a> = &'a dyn Fn(&str, &str, bool) -> Option<bool>;

/// A tag's file (`TagLoader.load`). One that is no tag file is told of and passed over, but the
/// tag is there (true) if it is JSON at all: an empty one, if nobody else has a file for it.
pub(super) fn read_file(raw: &super::packs::Raw) -> Result<Value, (String, bool)> {
    let v = raw.json().map_err(|e| (e, false))?;
    match misread(&v) {
        None => Ok(v),
        Some(e) => Err((e, true)),
    }
}

/// `TagFile.CODEC`: what is wrong with the file.
fn misread(v: &Value) -> Option<String> {
    // (Nearly all are in order, which is quickly seen.)
    let id = |v: Option<&Value>| v.and_then(Value::as_str).is_some_and(|s| codec::identifier(s.strip_prefix('#').unwrap_or(s)).is_ok());
    let bool = |v: Option<&Value>| v.is_none_or(Value::is_boolean);
    let one = |e: &Value| if e.is_object() { id(e.get("id")) && bool(e.get("required")) } else { id(Some(e)) };
    if bool(v.get("replace")) && v.get("values").and_then(Value::as_array).is_some_and(|l| l.iter().all(one)) {
        return None;
    }
    const TAG_OR_ID: C = C::Own(|t| {
        codec::string(t).then(|s| {
            let (sign, id) = s.strip_prefix('#').map_or(("", &*s), |id| ("#", id));
            codec::identifier(id).map_or_else(Read::fail, |id| Read::ok(crate::nbt::Tag::String(format!("{sign}{id}"))))
        })
    });
    const VALUE: C = C::Either(&TAG_OR_ID, &C::Rec(&[F::Must("id", TAG_OR_ID), F::Or("required", C::Bool, D::Bool(true))]));
    const FILE: C = C::Rec(&[F::Must("values", C::List(&VALUE)), F::Or("replace", C::Bool, D::Bool(false))]);
    codec::of_json(|| codec::read(&FILE, &predicate::json_tag(v))).err
}

/// `merge` for the tags of the game's own registries, which cannot be asked yet at first
/// (without `asked`).
pub(super) fn merge_own(files: BTreeMap<(String, String), Vec<(usize, Value)>>, vanilla_at: Option<usize>, gone: &BTreeSet<&'static str>, asked: Option<(&[String], &mut dyn FnMut(&str, String))>) -> Overlay {
    let exists: Exists = if asked.is_some() { &checked_element } else { &|_, _, _| None };
    merge_checked(files, vanilla_at, gone, &|reg| !crate::data::start_files::REGISTRIES.contains(&reg), exists, asked)
}

/// `merge` for the registries `asked` names, whose elements are known by `exists`. `tell`: who
/// hears of what does not load, by the names of these packs.
pub(super) fn merge_checked(
    files: BTreeMap<(String, String), Vec<(usize, Value)>>,
    vanilla_at: Option<usize>,
    gone: &BTreeSet<&'static str>,
    asked: &dyn Fn(&str) -> bool,
    exists: Exists,
    mut tell: Option<(&[String], &mut dyn FnMut(&str, String))>,
) -> Overlay {
    // (Tags of vanilla's that nobody has a file for any more.)
    let lost: Vec<(&str, &str)> = gone.iter().filter_map(|p| split(p.strip_prefix("tags/")?)).filter(|(reg, path)| asked(reg) && !files.contains_key(&(reg.to_string(), full(path)))).collect();
    let vanilla_json = |path: &str| if gone.contains(path) { None } else { vanilla_json(path) };
    let mut merged: Merged = BTreeMap::new();
    for ((reg, id), mut list) in files {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
        if let (Some(at), "minecraft") = (vanilla_at, ns) {
            if let Some(v) = vanilla_json(&format!("tags/{reg}/{path}")) {
                list.push((at, v));
                list.sort_by_key(|(i, _)| *i);
            }
        }
        let mut values = Vec::new();
        for (at, f) in list {
            if f.get("replace").and_then(Value::as_bool) == Some(true) {
                values.clear();
            }
            values.extend(f.get("values").and_then(Value::as_array).into_iter().flatten().map(|v| (at, v.clone())));
        }
        merged.insert((reg, id), values);
    }

    // (A tag no pack touched is vanilla's, if it has one.)
    let vanilla = |(reg, id): &(String, String)| vanilla_at.is_some() && id.strip_prefix("minecraft:").is_some_and(|p| vanilla_json(&format!("tags/{reg}/{p}")).is_some());
    // Tags of vanilla's that no pack has a file for go through the same when they name one that
    // is not there any more.
    if vanilla_at.is_some() {
        let mut bad: BTreeSet<(String, String)> = lost.iter().map(|(reg, path)| (reg.to_string(), full(path))).collect();
        loop {
            let good = loading(&merged, exists, &vanilla);
            bad.extend(merged.keys().filter(|k| !good.contains(*k)).cloned());
            let broken: Vec<_> = naming(&bad, |reg, path| !gone.contains(format!("tags/{reg}/{path}").as_str()) && !merged.contains_key(&(reg.to_string(), full(path))));
            if broken.is_empty() {
                break;
            }
            merged.extend(broken.into_iter().map(|(k, values)| (k, values.into_iter().map(|v| (vanilla_at.unwrap_or(0), v)).collect())));
        }
    }
    let loaded = loading(&merged, exists, &vanilla);
    let mut out: Overlay = lost.into_iter().map(|(reg, path)| (key(reg, "minecraft", path), None)).collect();
    for (reg, id) in merged.keys() {
        let good = loaded.contains(&(reg.clone(), id.clone()));
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        // Optional entries that are not there leave no trace.
        let there = |v: &Value| {
            let (s, required) = entry(v);
            match s.strip_prefix('#').map(|t| (reg.clone(), full(t))) {
                Some(t) => if merged.contains_key(&t) { loaded.contains(&t) } else { vanilla(&t) },
                None => exists(reg, &full(s), required) != Some(false),
            }
        };
        let values = &merged[&(reg.clone(), id.clone())];
        if let (Some((packs, tell)), false) = (&mut tell, good) {
            let from = |at: usize| packs.get(at).map_or("?", |p| p.as_str());
            let shown = |s: &str| s.strip_prefix('#').map_or_else(|| full(s), |t| format!("#{}", full(t)));
            let missing: Vec<String> = values.iter().filter(|(_, v)| entry(v).1 && !there(v)).map(|(at, v)| format!("{} (from {})", shown(entry(v).0), from(*at))).collect();
            tell(reg, format!("Couldn't load tag {id} as it is missing following references: {}", missing.join(", ")));
        }
        let value = good.then(|| Arc::new(serde_json::json!({ "values": values.iter().map(|(_, v)| v).filter(|v| there(v)).collect::<Vec<_>>() })));
        out.insert(key(reg, ns, path), value);
    }
    out
}

/// The tags that load: all that one needs is there, elements the registry has and tags that load.
/// (Tags that need each other do not: vanilla makes one after the other, and finds the first without
/// the other.) `vanilla`: whether there is a tag that no pack touched.
fn loading(merged: &Merged, exists: Exists, vanilla: &dyn Fn(&(String, String)) -> bool) -> HashSet<(String, String)> {
    // How many tags each still waits for, and who waits for a tag.
    let mut waits: HashMap<&(String, String), usize> = HashMap::new();
    let mut users: HashMap<(String, String), Vec<&(String, String)>> = HashMap::new();
    let mut good = Vec::new();
    for (tag, values) in merged {
        let (mut waiting, mut there) = (0, true);
        for (_, v) in values {
            let (s, required) = entry(v);
            match s.strip_prefix('#').map(|t| (tag.0.clone(), full(t))) {
                None => there &= exists(&tag.0, &full(s), required) != Some(false) || !required,
                Some(_) if !required => {}
                Some(t) if !merged.contains_key(&t) => there &= vanilla(&t),
                Some(t) => {
                    waiting += 1;
                    users.entry(t).or_default().push(tag);
                }
            }
        }
        match waiting {
            _ if !there => {}
            0 => good.push(tag),
            n => _ = waits.insert(tag, n),
        }
    }
    let mut at = 0;
    while let Some(&tag) = good.get(at) {
        at += 1;
        for user in users.remove(tag).unwrap_or_default() {
            let Some(n) = waits.get_mut(user) else { continue };
            *n -= 1;
            if *n == 0 {
                good.push(user);
            }
        }
    }
    good.into_iter().cloned().collect()
}

/// The files of vanilla's tags that name one of `tags` (registry, "ns:path"), of those that
/// `wanted` asks for.
fn naming(tags: &BTreeSet<(String, String)>, wanted: impl Fn(&str, &str) -> bool) -> Vec<((String, String), Vec<Value>)> {
    let regs: BTreeSet<&str> = tags.iter().map(|(reg, _)| reg.as_str()).collect();
    let mut out = Vec::new();
    for reg in regs {
        let named = |v: &Value| entry(v).0.strip_prefix('#').is_some_and(|t| tags.contains(&(reg.to_string(), full(t))));
        let prefix = format!("tags/{reg}/");
        for file in crate::vanilla::datapack().names().filter(|k| k.starts_with(&prefix)) {
            let path = &file[prefix.len()..];
            if split(&file["tags/".len()..]) != Some((reg, path)) || !wanted(reg, path) {
                continue;
            }
            let values = vanilla_json(file).and_then(|v| v.get("values")?.as_array().cloned()).unwrap_or_default();
            if values.iter().any(named) {
                out.push(((reg.to_string(), full(path)), values));
            }
        }
    }
    out
}

/// The registries vanilla has tags for.
fn vanilla_registries() -> &'static BTreeSet<&'static str> {
    static R: std::sync::OnceLock<BTreeSet<&'static str>> = std::sync::OnceLock::new();
    R.get_or_init(|| crate::vanilla::datapack().names().filter_map(|k| k.strip_prefix("tags/").and_then(split)).map(|(reg, _)| reg).collect())
}

/// What becomes of the tags of whole registries: vanilla's are gone when its pack is switched
/// off, but a registry for which no tag at all is found keeps those it had
/// (`TagLoader.loadPendingTags`).
pub(super) fn settle(overlay: &mut Overlay, vanilla: bool) {
    let registry = |k: &str| match k.strip_prefix("-tags/") {
        Some(reg) => Some(reg.trim_end_matches('/').to_string()),
        None => k.strip_prefix("tags/").and_then(split).map(|(reg, _)| reg.to_string()),
    };
    let before = items::datapack_overlay();
    let named: BTreeSet<String> = overlay.keys().chain(before.keys()).filter_map(|k| registry(k)).collect();
    let found: BTreeSet<String> = overlay.iter().filter(|(_, v)| v.is_some()).filter_map(|(k, _)| registry(k)).collect();
    let whole = overlay.values().all(|v| v.is_some());
    for reg in named.iter().map(String::as_str).chain(vanilla_registries().iter().copied()).collect::<BTreeSet<_>>() {
        let of_vanilla = vanilla_registries().contains(reg);
        // (Packs may have taken away all of them.)
        let left = |k: &str| k.strip_prefix("tags/").and_then(split).is_some_and(|(r, _)| r == reg) && !overlay.contains_key(k);
        if vanilla && of_vanilla && (whole || found.contains(reg) || crate::vanilla::datapack().names().any(left)) {
            continue;
        }
        if !found.contains(reg) {
            overlay.retain(|k, _| registry(k).as_deref() != Some(reg));
            overlay.extend(before.iter().filter(|(k, _)| registry(k).as_deref() == Some(reg)).map(|(k, v)| (k.clone(), v.clone())));
        } else if of_vanilla {
            overlay.insert(format!("-tags/{reg}/"), None);
        }
    }
}

/// Vanilla's tags that are none any more: (registry, path).
fn lost(overlay: &Overlay) -> BTreeSet<(&'static str, &'static str)> {
    if !overlay.iter().any(|(k, v)| v.is_none() && (k.starts_with("tags/") || k.starts_with("-tags/"))) {
        return BTreeSet::new();
    }
    let gone = |path: &str| match overlay.get(path) {
        Some(v) => v.is_none(),
        None => overlay.keys().any(|k| k.strip_prefix('-').is_some_and(|p| path.starts_with(p))),
    };
    crate::vanilla::datapack().names().filter(|k| k.starts_with("tags/") && gone(k)).filter_map(|k| split(&k["tags/".len()..])).collect()
}

/// What of vanilla's no longer reads without the tags it has lost and the files `gone` that
/// packs took away: its files that `/reload` reads again (as errors; `replaced` says which
/// ones a pack has a file for), then the items' own components. For the tags in place now.
/// `names` takes what they name, also of what a pack has a `broken` file for ("minecraft:recipe minecraft:tnt").
pub(super) fn missed(replaced: impl Fn(&str, &str) -> bool, gone: &BTreeSet<&'static str>, broken: &HashSet<String>, names: &mut crate::game::codec::Named) -> Vec<String> {
    let lost = lost(&items::datapack_overlay());
    let of_kind = |p: &'static str| KINDS.iter().find_map(|kind| p.strip_prefix(kind)?.strip_prefix('/').filter(|name| !replaced(kind, name)));
    let broken = broken.iter().filter_map(|b| b.split_once(" minecraft:")).map(|(_, name)| name);
    let at_start = crate::data::start_files::taken_away().map(|(_, name)| name);
    let mut away: HashSet<&str> = gone.iter().copied().filter_map(of_kind).chain(at_start).chain(broken).collect();
    let mut errors = Vec::new();
    if lost.is_empty() && away.is_empty() {
        return errors;
    }
    let mut seen = HashSet::new();
    loop {
        // (Whether a text has the id of a file that is gone, in quotes.)
        let names_gone = |text: &str| !away.is_empty() && text.split('"').any(|s| away.contains(s.strip_prefix("minecraft:").unwrap_or(s)));
        let (mut wrong, mut read) = (HashSet::new(), Vec::new());
        for kind in KINDS {
            let mut files: Vec<&'static str> = items::datapack_list(kind).filter(|p| p[kind.len()..].starts_with('/') && !seen.contains(p)).collect();
            files.sort_unstable();
            for path in files {
                let name = &path[kind.len() + 1..];
                let Some(bytes) = crate::vanilla::datapack().get(path) else { continue };
                let text = String::from_utf8_lossy(&bytes);
                if replaced(kind, name) || !(seen.is_empty() && lost.iter().any(|(_, tag)| text.contains(tag))) && !names_gone(&text) {
                    continue;
                }
                read.push(path);
                if let Some(e) = serde_json::from_str(&text).ok().and_then(|v: Value| packcheck::file(kind, &v, names).err()) {
                    errors.push(format!("minecraft:{kind} minecraft:{name} (data pack vanilla): {e}"));
                    wrong.insert(name);
                }
            }
        }
        seen.extend(read);
        // Those that name what turned out to be wrong cannot do without it either.
        if wrong.is_empty() {
            break;
        }
        away = wrong;
    }
    if errors.is_empty() {
        let of = |component: &str| match component {
            "tool" => "block",
            "repairable" => "item",
            "damage_resistant" | "blocks_attacks" => "damage_type",
            "equippable" => "entity_type",
            _ => "banner_pattern",
        };
        let missing = crate::game::item_defaults::tags().iter().find(|(component, tag)| lost.contains(&(of(component), tag.as_str())));
        errors.extend(missing.map(|(component, tag)| format!("Missing tag TagKey[minecraft:{} / minecraft:{tag}]", of(component))));
    }
    errors
}

/// The kinds of files besides tags that `/reload` reads again (`RELOADABLE_REGISTRIES`).
pub(super) const KINDS: [&str; 8] = ["advancement", "context_float_provider", "context_int_provider", "item_modifier", "loot_table", "predicate", "recipe", "slot_source"];

// ------------------------------------------------------------------ Java clients

/// The tags in vanilla's configuration capture: (registry, [(tag, network ids)]).
type NetTags = Vec<(String, Vec<(String, Vec<u32>)>)>;

fn vanilla_net_tags() -> &'static NetTags {
    static T: std::sync::OnceLock<NetTags> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        use crate::net::buf::Reader;
        let mut out = NetTags::new();
        let mut r = Reader::new(crate::data::JAVA_CONFIG);
        while r.remaining() > 0 {
            let n = r.uvar().unwrap() as usize;
            let mut p = Reader::new(r.take(n).unwrap());
            if !matches!(p.uvar(), Ok(14)) {
                continue; // not update_tags
            }
            let regs = p.uvar().unwrap_or(0);
            for _ in 0..regs {
                let Ok(reg) = p.str(256) else { break };
                let count = p.uvar().unwrap_or(0);
                let mut tags = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let Ok(tag) = p.str(256) else { break };
                    let n = p.uvar().unwrap_or(0);
                    tags.push((tag.to_string(), (0..n).filter_map(|_| p.uvar().ok()).collect()));
                }
                out.push((reg.to_string(), tags));
            }
        }
        out
    })
}

/// An element's network id in a registry Java clients know (None: not one they know).
fn net_id(reg: &str, id: &str) -> Option<u32> {
    if !NET_REGISTRIES.contains(&reg) {
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        return crate::data::java_registry(reg).iter().position(|&n| n == short).map(|i| i as u32);
    }
    let short = id.strip_prefix("minecraft:")?;
    match reg {
        "block" => {
            let r = crate::data::blocks::registry();
            let b = r.block(short).map(|b| r.block_index(b.default)).filter(|&i| (i as usize) < r.vanilla_blocks)?;
            Some(r.network_id(b))
        }
        "item" => items::item_id(short).map(u32::from),
        "entity_type" => items::ENTITY_TYPES.iter().position(|&n| n == short).map(|i| i as u32),
        "fluid" => ["empty", "water", "lava"].iter().position(|&n| n == short).map(|i| i as u32),
        _ => None,
    }
}

/// Registries whose network ids Flint knows (checked against vanilla's packet in a test).
const NET_REGISTRIES: [&str; 4] = ["block", "item", "entity_type", "fluid"];

fn net_known(reg: &str) -> bool {
    NET_REGISTRIES.contains(&reg) || !crate::data::java_registry(reg).is_empty()
}

/// A registry's tags as the client gets them: each tag's members by network id.
fn net_tags(reg: &str, names: impl IntoIterator<Item = String>) -> Vec<(String, Vec<u32>)> {
    let names: Vec<String> = names.into_iter().collect();
    let ids = crate::game::crew::map(&names, 8, |name| {
        let members = crate::game::predicate::read_tag(reg, name)?;
        let mut ids: Vec<u32> = members.iter().filter_map(|m| net_id(reg, m)).collect();
        ids.sort_unstable();
        ids.dedup();
        Some(ids)
    });
    names.into_iter().zip(ids).filter_map(|(name, ids)| Some((name, ids?))).collect()
}

/// Vanilla's `ClientboundUpdateTagsPacket` body with the data packs' tags in the registries
/// they touch. None: they touch none a Java client knows, and vanilla's own packet stands.
fn java_body(overlay: &Overlay) -> Option<Vec<u8>> {
    let mut touched: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for k in overlay.keys() {
        let Some((reg, name)) = k.strip_prefix("tags/").and_then(split) else { continue };
        if net_known(reg) {
            touched.entry(reg.to_string()).or_default().push(full(name));
        }
    }
    let base = vanilla_net_tags();
    // Entries of the packs' own move the ids of the ones after them, in every tag.
    for (reg, _) in base {
        let short = reg.strip_prefix("minecraft:").unwrap_or(reg);
        if crate::data::start_files::ids(short).next().is_some() && net_known(short) {
            touched.entry(short.to_string()).or_default();
        }
    }
    let off = |reg: &str| overlay.contains_key(&format!("-tags/{reg}/"));
    for (reg, _) in base {
        let short = reg.strip_prefix("minecraft:").unwrap_or(reg);
        if off(short) && net_known(short) {
            touched.entry(short.to_string()).or_default();
        }
    }
    if !touched.keys().any(|r| base.iter().any(|(b, _)| b.strip_prefix("minecraft:") == Some(r))) {
        return None;
    }
    fn var(out: &mut Vec<u8>, mut v: u32) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }
    fn string(out: &mut Vec<u8>, s: &str) {
        var(out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
    }
    let mut lists = Vec::with_capacity(base.len());
    for (reg, tags) in base {
        let short = reg.strip_prefix("minecraft:").unwrap_or(reg);
        let list = match touched.get(short) {
            None if off(short) => continue,
            Some(extra) => {
                let mut names: Vec<String> = tags.iter().map(|(t, _)| t.clone()).collect();
                names.extend(extra.iter().filter(|n| !tags.iter().any(|(t, _)| t == *n)).cloned());
                net_tags(short, names)
            }
            None => tags.clone(),
        };
        // (`TagNetworkSerialization.serializeTagsToNetwork` leaves out registries without tags.)
        if !list.is_empty() {
            lists.push((reg, list));
        }
    }
    let mut out = Vec::new();
    var(&mut out, lists.len() as u32);
    for (reg, list) in lists {
        string(&mut out, reg);
        var(&mut out, list.len() as u32);
        for (tag, ids) in list {
            string(&mut out, &tag);
            var(&mut out, ids.len() as u32);
            for id in ids {
                var(&mut out, id);
            }
        }
    }
    Some(out)
}

/// The tags of blocks and of items among these files, as `items::rebuild_tags` wants them.
fn of_blocks_and_items<'a>(files: impl Iterator<Item = &'a String>) -> Vec<(&'static str, String)> {
    let one = |k: &String| ["block", "item"].into_iter().find_map(|reg| Some((reg, k.strip_prefix("tags/")?.strip_prefix(reg)?.strip_prefix('/')?.to_string())));
    let mut out: Vec<_> = files.filter_map(one).collect();
    out.sort();
    out
}

/// Before the world opens: its first chunks are made (a new world's spawn is looked for) while
/// the packs' other files are still being read. (Not before plugins have added their blocks:
/// the block registry is built the first time anything asks for it.)
pub(super) fn build_early() {
    let extra = of_blocks_and_items(crate::data::start_files::early_tags().iter());
    if !extra.is_empty() {
        items::rebuild_tags(true, &extra);
        items::tags_changed();
    }
}

/// Put an overlay in place: the tag files, the block and item tags built from them, and no
/// tag lookups remembered from before. Returns the overlay it replaces.
pub(super) fn install(overlay: Overlay) -> Overlay {
    if items::datapack_overlay_is(&overlay) {
        return overlay;
    }
    let extra = of_blocks_and_items(overlay.keys());
    let touched = !extra.is_empty() || overlay.contains_key("-tags/block/") || overlay.contains_key("-tags/item/");
    let old = items::replace_datapack_overlay(overlay);
    items::rebuild_tags(touched, &extra);
    items::tags_changed();
    crate::game::damage::reload_tags();
    let java = java_body(&items::datapack_overlay_keys());
    crate::data::set_java_tags(java.map(std::sync::Arc::new));
    old
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Folders of older versions, which packs for several versions still have, are not looked at.
    #[test]
    fn tags_lie_in_the_folders_of_registries() {
        assert_eq!(split("worldgen/biome/is_ocean"), Some(("worldgen/biome", "is_ocean")));
        assert_eq!(["block/mineable/axe", "damage_type/a", "potion/a", "item/a/b"].map(|p| split(p).map(|s| s.1)), [Some("mineable/axe"), Some("a"), Some("a"), Some("a/b")]);
        assert_eq!(["blocks/a", "items/a", "entity_types/a", "functions/a", "worldgen/a"].map(split), [None; 5]);
        // (A file called just `.json`.)
        assert_eq!(split("block/"), Some(("block", "")));
    }

    /// Rebuilt from the vanilla tag files, every registry whose ids Flint knows gives the
    /// packet vanilla sends.
    #[test]
    fn java_tags_rebuild_like_vanilla() {
        let mut checked = 0;
        for (reg, tags) in vanilla_net_tags() {
            let short = reg.strip_prefix("minecraft:").unwrap();
            if !net_known(short) {
                continue;
            }
            let ours = net_tags(short, tags.iter().map(|(t, _)| t.clone()));
            assert_eq!(ours.len(), tags.len(), "{reg}");
            for ((name, a), (_, b)) in ours.iter().zip(tags) {
                let mut b = b.clone();
                b.sort_unstable();
                assert_eq!(a, &b, "{reg} {name}");
            }
            checked += 1;
        }
        assert!(checked >= 4, "{checked}");
    }

    #[test]
    fn paths_split_into_registry_and_tag() {
        assert_eq!(split("block/mineable/axe"), Some(("block", "mineable/axe")));
        assert_eq!(split("worldgen/biome/is_ocean"), Some(("worldgen/biome", "is_ocean")));
        assert_eq!(split("block"), None);
    }

    #[test]
    fn tags_merge_replace_and_fail_like_vanilla() {
        let mut files = BTreeMap::new();
        files.insert(("block".to_string(), "minecraft:wool".to_string()), vec![(1, json!({"values": ["minecraft:stone"]}))]);
        files.insert(("block".to_string(), "minecraft:flowers".to_string()), vec![(1, json!({"replace": true, "values": ["minecraft:stone"]}))]);
        files.insert(("block".to_string(), "t:mix".to_string()), vec![(1, json!({"values": ["minecraft:dirt", "#minecraft:wool", {"id": "minecraft:nope", "required": false}]}))]);
        files.insert(("block".to_string(), "t:bad".to_string()), vec![(1, json!({"values": ["minecraft:not_a_block"]}))]);
        files.insert(("block".to_string(), "t:uses_bad".to_string()), vec![(1, json!({"values": ["#t:bad"]}))]);
        for (tag, needs) in [("a", "b"), ("b", "a"), ("self", "self"), ("uses_a", "a")] {
            files.insert(("block".to_string(), format!("t:{tag}")), vec![(1, json!({"values": ["minecraft:dirt", format!("#t:{needs}")]}))]);
        }
        files.insert(("block".to_string(), "t:may_use_a".to_string()), vec![(1, json!({"values": ["minecraft:dirt", {"id": "#t:a", "required": false}]}))]);
        let mut told = Vec::new();
        let o = merge(files, Some(0), &BTreeSet::new(), &["vanilla".into(), "p".into()], &mut |_, e| told.push(e));
        let values = |k: &str| o[k].as_ref().map(|v| v["values"].as_array().unwrap().len());
        assert_eq!(values("tags/block/wool"), Some(17), "vanilla's sixteen wools and stone");
        assert_eq!(values("tags/block/flowers"), Some(1));
        assert_eq!(values("tags/block/t:mix"), Some(2), "an optional entry that is no block is left out");
        assert_eq!(values("tags/block/t:bad"), None);
        assert_eq!(values("tags/block/t:uses_bad"), None);
        assert_eq!(["a", "b", "self", "uses_a", "may_use_a"].map(|t| values(&format!("tags/block/t:{t}"))), [None, None, None, None, Some(1)], "tags that need each other");
        assert!(told.contains(&"Couldn't load tag t:self as it is missing following references: #t:self (from p)".to_string()), "{told:?}");
    }

    #[test]
    fn wrong_tag_files_are_told_in_vanillas_words() {
        for good in [json!({"values": []}), json!({"values": ["a", "#b:c", {"id": "#d"}, {"id": "e", "required": false}], "replace": true, "more": 1})] {
            assert_eq!(misread(&good), None, "{good}");
        }
        for (bad, words) in [
            (json!([]), "Not a JSON object: []"),
            (json!({}), "No key values in MapLike[{}]"),
            (json!({"values": 3}), "Not a json array: 3"),
            (json!({"values": ["a", "A B"]}), "Failed to parse either. First: Not a valid resource location: A B Non [a-z0-9/._-] character in path of location: minecraft:A B; Second: Not a JSON object: \"A B\""),
            (json!({"values": [{"id": "a", "required": 1}]}), "Not a boolean: 1"),
            (json!({"values": [], "replace": "no"}), "Not a boolean: \"no\""),
        ] {
            assert_eq!(misread(&bad).as_deref(), Some(words), "{bad}");
        }
    }

    /// A tag can name the blocks and items of plugins, and only those there are.
    #[test]
    fn tags_take_what_plugins_add() {
        use crate::data::blocks::TEST_LEAVES;
        let _content = crate::plugin::content::tests::with_test_blocks();
        let of = |reg: &str, tag: &str, id: &str| ((reg.to_string(), format!("minecraft:{tag}")), vec![(1, json!({ "values": [id] }))]);
        let files = [("block", "leaves", TEST_LEAVES), ("item", "leaves", TEST_LEAVES), ("block", "logs", "flint_test:nothing"), ("item", "logs", "flint_test:nothing")];
        let o = merge(files.map(|(reg, tag, id)| of(reg, tag, id)).into_iter().collect(), Some(0), &BTreeSet::new(), &[], &mut |_, _| ());
        for reg in ["block", "item"] {
            let leaves = o[&format!("tags/{reg}/leaves")].as_ref().unwrap_or_else(|| panic!("{reg}"));
            assert!(leaves["values"].as_array().unwrap().contains(&json!(TEST_LEAVES)), "{reg}: {leaves}");
            assert!(o[&format!("tags/{reg}/logs")].is_none(), "{reg}");
        }
    }
}
