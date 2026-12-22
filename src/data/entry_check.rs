//! Whether the files data packs bring for the registries that are lists of plain records
//! (enchantments, paintings, songs, animal variants, trades...) hold what vanilla's formats
//! (`DIRECT_CODEC`s) ask for. World generation files are checked by building them
//! (`world::worldgen::check_packs`). A file that fails stops the server before the world
//! opens, as in vanilla.

use super::start_files;
use crate::game::codec::{self, Read};
use crate::game::{env_format, envattr, predicate};
use serde_json::Value;

/// What a field may hold.
#[derive(Clone, Copy)]
enum Is {
    /// An id with or without a namespace.
    Id,
    Str,
    /// A text component.
    Text,
    Bool,
    Int(i64, i64),
    /// A number from the first to the second; `Above`: more than nothing.
    Num(f64, f64),
    Above,
    /// A number or a number provider.
    Provider,
    /// A sound event: an id, or `{sound_id, range}`.
    Sound,
    List,
    /// One id, a list of ids or a `#tag`.
    Set,
    /// `#tag` only.
    Tag,
    OneOf(&'static [&'static str]),
    /// A record of its own.
    Rec(&'static [Field]),
    /// A list of such records.
    Recs(&'static [Field]),
    /// What one of vanilla's formats that is there in full says to it.
    Exact(fn(&crate::nbt::Tag) -> Read),
}

/// A field: its name, whether an entry must have it, and what it holds.
type Field = (&'static str, bool, Is);

use Is::*;

const COST: &[Field] = &[("base", true, Int(i32::MIN as i64, i32::MAX as i64)), ("per_level_above_first", true, Int(i32::MIN as i64, i32::MAX as i64))];
const SPAWN: Field = ("spawn_conditions", true, Recs(&[("priority", true, Int(i32::MIN as i64, i32::MAX as i64)), ("condition", false, Rec(&[("type", true, Id)]))]));
const WOLF_ASSETS: &[Field] = &[("wild", true, Id), ("tame", true, Id), ("angry", true, Id)];
const DECORATION: &[Field] = &[("translation_key", true, Str), ("parameters", true, List)];
const TRADE_COST: &[Field] = &[("id", true, Id), ("count", false, Provider)];
const PET_SOUNDS: &[Field] = &[("ambient_sound", true, Sound), ("death_sound", true, Sound), ("hurt_sound", true, Sound)];

/// The registries checked here with their fields.
const FORMATS: &[(&str, &[Field])] = &[
    // Its features and the rest are checked with the world generation files.
    (
        "worldgen/biome",
        &[
            ("has_precipitation", true, Bool),
            ("temperature", true, Num(f64::MIN, f64::MAX)),
            ("temperature_modifier", false, OneOf(&["none", "frozen"])),
            ("downfall", true, Num(f64::MIN, f64::MAX)),
            ("attributes", false, Exact(env_format::biome_map)),
            ("effects", true, Rec(&[])),
            ("features", true, List),
            ("carvers", true, Set),
        ],
    ),
    (
        "enchantment",
        &[
            ("description", true, Text),
            ("supported_items", true, Set),
            ("primary_items", false, Set),
            ("weight", true, Int(1, 1024)),
            ("max_level", true, Int(1, 255)),
            ("min_cost", true, Rec(COST)),
            ("max_cost", true, Rec(COST)),
            ("anvil_cost", true, Int(0, i32::MAX as i64)),
            ("slots", true, List),
            ("exclusive_set", false, Set),
            ("effects", false, Rec(&[])),
        ],
    ),
    ("painting_variant", &[("width", true, Int(1, 16)), ("height", true, Int(1, 16)), ("asset_id", true, Id), ("title", false, Text), ("author", false, Text)]),
    ("jukebox_song", &[("sound_event", true, Sound), ("description", true, Text), ("length_in_seconds", true, Above), ("comparator_output", true, Int(0, 15))]),
    ("banner_pattern", &[("asset_id", true, Id), ("translation_key", true, Str)]),
    ("decorated_pot_pattern", &[("asset_id", true, Id)]),
    ("trim_pattern", &[("asset_id", true, Id), ("description", true, Text), ("decal", false, Bool)]),
    ("trim_material", &[("palette_id", true, Id), ("description", true, Text)]),
    (
        "instrument",
        &[("sound_event", true, Sound), ("use_duration", true, Num(0.0, f64::MAX)), ("range", true, Above), ("durability_damage", false, Int(0, i32::MAX as i64)), ("description", true, Text)],
    ),
    (
        "damage_type",
        &[
            ("message_id", true, Str),
            ("scaling", true, OneOf(&["never", "when_caused_by_living_non_player", "always"])),
            ("exhaustion", true, Num(f64::MIN, f64::MAX)),
            ("effects", false, OneOf(&["hurt", "thorns", "drowning", "burning", "poking", "freezing"])),
            ("death_message_type", false, OneOf(&["default", "fall_variants", "intentional_game_design"])),
        ],
    ),
    ("chat_type", &[("chat", true, Rec(DECORATION)), ("narration", true, Rec(DECORATION))]),
    ("wolf_variant", &[("assets", true, Rec(WOLF_ASSETS)), ("baby_assets", true, Rec(WOLF_ASSETS)), SPAWN]),
    ("pig_variant", &[("asset_id", true, Id), ("baby_asset_id", true, Id), ("model", false, OneOf(&["normal", "cold"])), SPAWN]),
    ("cow_variant", &[("asset_id", true, Id), ("baby_asset_id", true, Id), ("model", false, OneOf(&["normal", "cold", "warm"])), SPAWN]),
    ("chicken_variant", &[("asset_id", true, Id), ("baby_asset_id", true, Id), ("model", false, OneOf(&["normal", "cold"])), SPAWN]),
    ("cat_variant", &[("asset_id", true, Id), ("baby_asset_id", true, Id), SPAWN]),
    ("frog_variant", &[("asset_id", true, Id), SPAWN]),
    ("zombie_nautilus_variant", &[("asset_id", true, Id), SPAWN]),
    ("wolf_sound_variant", &[("adult_sounds", true, Rec(PET_SOUNDS)), ("baby_sounds", true, Rec(PET_SOUNDS))]),
    ("cat_sound_variant", &[("adult_sounds", true, Rec(PET_SOUNDS)), ("baby_sounds", true, Rec(PET_SOUNDS))]),
    ("pig_sound_variant", &[("adult_sounds", true, Rec(PET_SOUNDS)), ("baby_sounds", true, Rec(PET_SOUNDS))]),
    ("chicken_sound_variant", &[("adult_sounds", true, Rec(PET_SOUNDS)), ("baby_sounds", true, Rec(PET_SOUNDS))]),
    ("cow_sound_variant", &[("ambient_sound", false, Sound), ("death_sound", false, Sound), ("hurt_sound", false, Sound), ("step_sound", false, Sound)]),
    (
        "block_sound_set",
        &[
            ("volume", false, Num(1.0e-5, 10.0)),
            ("pitch", false, Num(1.0e-5, 2.0)),
            ("break_sound", false, Sound),
            ("step_sound", false, Sound),
            ("place_sound", false, Sound),
            ("hit_sound", false, Sound),
            ("fall_sound", false, Sound),
        ],
    ),
    (
        "sulfur_cube_archetype",
        &[("items", true, Set), ("attribute_modifiers", true, List), ("buoyant", false, Bool), ("knockback_modifiers", true, Rec(&[])), ("sound_settings", true, Rec(&[]))],
    ),
    ("dialog", &[("type", true, Id), ("title", true, Text)]),
    ("villager_trade", &[("wants", true, Rec(TRADE_COST)), ("additional_wants", false, Rec(TRADE_COST)), ("gives", true, Rec(&[("id", true, Id)])), ("max_uses", false, Provider), ("xp", false, Provider)]),
    ("trade_set", &[("trades", true, Set), ("amount", true, Provider), ("allow_duplicates", false, Bool), ("random_sequence", false, Id)]),
];

/// Those whose formats are there in full.
const EXACT: &[(&str, fn(&crate::nbt::Tag) -> Read)] =
    &[("world_clock", |t| codec::read(&codec::C::Unit, t)), ("timeline", env_format::timeline), ("dimension_type", env_format::dimension_type)];

/// What is wrong with the packs' entries: (registry, id, the reasons).
pub fn check_packs() -> Vec<(&'static str, String, String)> {
    let mut out = Vec::new();
    for &(reg, fields) in FORMATS {
        for (id, v) in start_files::entries(reg) {
            if let Err(e) = check(fields, v) {
                out.push((reg, id.to_string(), e));
            }
        }
    }
    for &(reg, format) in EXACT {
        for (id, v) in start_files::entries(reg) {
            if let Err(e) = exactly(format, v) {
                out.push((reg, id.to_string(), e));
            }
        }
    }
    out.extend(missing());
    if out.is_empty() { markers_there_twice() } else { out }
}

fn exactly(format: fn(&crate::nbt::Tag) -> Read, v: &Value) -> Result<(), String> {
    codec::of_json(|| format(&predicate::json_tag(v))).result().map(|_| ())
}

/// The clocks and timelines that packs name and nobody has (`MappedRegistry.freeze`).
fn missing() -> Vec<(&'static str, String, String)> {
    let (mut clocks, mut timelines, mut tags) = (Vec::new(), Vec::new(), Vec::new());
    for (_, v) in start_files::entries("timeline") {
        clocks.extend(v.get("clock").and_then(Value::as_str));
    }
    for (_, v) in start_files::entries("dimension_type") {
        clocks.extend(v.get("default_clock").and_then(Value::as_str));
        match v.get("timelines") {
            Some(Value::String(s)) if s.starts_with('#') => tags.push(&s[1..]),
            Some(Value::String(s)) => timelines.push(s.as_str()),
            Some(Value::Array(l)) => timelines.extend(l.iter().filter_map(Value::as_str)),
            _ => {}
        }
    }
    let there = |id: &str| super::items::datapack_json(&format!("timeline/{}", id.strip_prefix("minecraft:").unwrap_or(id))).is_some();
    clocks.retain(|c| envattr::clock_by_id(c).is_none());
    timelines.retain(|t| !there(t));
    tags.retain(|t| start_files::tag_ids("timeline", t).is_none());
    let mut out: Vec<(&'static str, String, String)> = Vec::new();
    for (reg, what, names) in [("world_clock", "values", clocks), ("timeline", "values", timelines), ("timeline", "tags", tags)] {
        let mut names: Vec<String> = names.into_iter().map(start_files::full).filter(|id| crate::command::reader::valid_id(id).is_some()).collect();
        names.sort_by(|a, b| start_files::id_order(a, b));
        names.dedup();
        // (Vanilla looks at the tags of a registry only if the rest is there.)
        if !names.is_empty() && !out.iter().any(|(_, r, _)| r == reg) {
            out.push(("root", reg.to_string(), format!("Unbound {what} in registry ResourceKey[minecraft:root / minecraft:{reg}]: [{}]", names.join(", "))));
        }
    }
    out
}

/// `Timeline.validateRegistry`: a clock has each time marker once.
fn markers_there_twice() -> Vec<(&'static str, String, String)> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for m in envattr::markers() {
        if !seen.insert((m.clock, &m.name)) {
            let why = format!("ResourceKey[minecraft:clock_time_marker / {}] was defined multiple times in {}", m.name, envattr::clocks()[m.clock]);
            out.retain(|(_, id, _)| *id != m.timeline);
            out.push(("timeline", m.timeline.clone(), why));
        }
    }
    out
}

/// Every reason a record is not what its format asks for, as vanilla joins them.
fn check(fields: &[Field], v: &Value) -> Result<(), String> {
    let Some(o) = v.as_object() else { return Err(format!("Not a map: {v}")) };
    let mut errors = Vec::new();
    for &(key, needed, is) in fields {
        match o.get(key) {
            None if needed => errors.push(format!("No key {key}")),
            None => {}
            Some(x) => errors.extend(holds(is, x).err().map(|e| if matches!(is, Exact(_)) { e } else { format!("{key}: {e}") })),
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

fn holds(is: Is, v: &Value) -> Result<(), String> {
    let id = |s: &str| crate::command::reader::valid_id(s).map(|_| ()).ok_or_else(|| format!("Not a valid resource location: {s}"));
    let str = || v.as_str().ok_or_else(|| format!("Not a string: {v}"));
    let num = || v.as_f64().ok_or_else(|| format!("Not a number: {v}"));
    match is {
        Id => id(str()?),
        Str => str().map(|_| ()),
        Text if v.is_string() || v.is_object() || v.as_array().is_some_and(|a| !a.is_empty()) => Ok(()),
        Text => Err(format!("Not a text component: {v}")),
        Bool => v.as_bool().map(|_| ()).ok_or_else(|| format!("Not a boolean: {v}")),
        // A number with a fraction is cut off, like vanilla's `Number.intValue`.
        Int(lo, hi) => match num()? as i64 {
            n if (lo..=hi).contains(&n) => Ok(()),
            n => Err(format!("Value must be within range [{lo};{hi}]: {n}")),
        },
        Num(lo, hi) => match num()? {
            n if (lo..=hi).contains(&n) => Ok(()),
            n => Err(format!("Value must be within range [{lo};{hi}]: {n}")),
        },
        Above => match num()? {
            n if n > 0.0 => Ok(()),
            n => Err(format!("Value must be positive: {n}")),
        },
        Provider if v.is_number() || v.is_object() => Ok(()),
        Provider => Err(format!("Not a number: {v}")),
        Sound => match v {
            Value::Object(o) => o.get("sound_id").and_then(|s| s.as_str()).ok_or("No key sound_id".to_string()).and_then(id),
            _ => id(str()?),
        },
        List => v.as_array().map(|_| ()).ok_or_else(|| format!("Not a list: {v}")),
        Set => match v {
            Value::Array(a) => a.iter().try_for_each(|x| x.as_str().ok_or_else(|| format!("Not a string: {x}")).and_then(id)),
            _ => str().and_then(|s| id(s.strip_prefix('#').unwrap_or(s))),
        },
        Tag => str()?.strip_prefix('#').ok_or_else(|| "Not a tag id".to_string()).and_then(id),
        OneOf(names) => {
            let s = str()?;
            if names.contains(&s) { Ok(()) } else { Err(format!("Unknown element name: {s}")) }
        }
        Rec(fields) => check(fields, v),
        Exact(format) => exactly(format, v),
        Recs(fields) => v.as_array().ok_or_else(|| format!("Not a list: {v}"))?.iter().try_for_each(|x| check(fields, x)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vanilla's own entries, and those of its experiments, pass.
    #[test]
    fn vanilla_entries_pass() {
        for (pack, root) in [(crate::vanilla::datapack(), ""), (crate::vanilla::experiments(), "trade_rebalance/minecraft/")] {
            let entries = |reg: &str| {
                let prefix = format!("{root}{reg}/");
                let all: Vec<(&str, Value)> = pack.names().filter(|n| n.starts_with(&prefix)).map(|n| (n, serde_json::from_slice(&pack.get(n).unwrap()).unwrap())).collect();
                assert!(!all.is_empty() || !root.is_empty(), "{reg}");
                all
            };
            for &(reg, fields) in FORMATS {
                for (n, v) in entries(reg) {
                    assert_eq!(check(fields, &v), Ok(()), "{n}");
                }
            }
            for &(reg, format) in EXACT {
                for (n, v) in entries(reg) {
                    assert_eq!(exactly(format, &v), Ok(()), "{n}");
                }
            }
        }
    }

    #[test]
    fn broken_entries_are_told_apart() {
        let fields = |reg: &str| FORMATS.iter().find(|f| f.0 == reg).unwrap().1;
        let e = check(fields("enchantment"), &serde_json::json!({"description": "x", "max_level": 0})).unwrap_err();
        assert!(e.contains("No key slots") && e.contains("max_level: Value must be within range [1;255]: 0"), "{e}");
        assert_eq!(check(fields("frog_variant"), &serde_json::json!({"asset_id": "a:b", "spawn_conditions": [{}]})), Err("spawn_conditions: No key priority".into()));
        assert_eq!(check(fields("painting_variant"), &serde_json::json!({"asset_id": "A b", "width": 17, "height": 1.0})).unwrap_err().matches("; ").count(), 1);
        assert!(check(fields("trade_set"), &serde_json::json!({"trades": ["a:b", 3], "amount": 1})).is_err());
    }
}
