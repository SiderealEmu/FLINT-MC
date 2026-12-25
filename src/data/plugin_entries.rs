//! The least a plugin's file has to hold for the registries that are read once. Data packs' files are
//! held to vanilla's formats to the letter (`entry_check`), limits and all, and so were plugins'
//! once: then plugins whose land asks for more than vanilla allows (and Flint can give) ended the
//! start. What is wrong with those is told, and they are used as long as this is there. Files of the
//! world generation are tried by building the land with them (`world::worldgen::check_packs`).

use crate::game::{codec, env_format, predicate};
use serde_json::Value;

/// Whether a plugin's file can be used, though vanilla would refuse it.
pub fn usable(reg: &str, v: &Value) -> bool {
    match reg {
        // (Nothing of these can be done without.)
        "world_clock" | "timeline" | "dimension_type" | "enchantment_provider" | "chat_type" => false,
        _ => FORMATS.iter().find(|f| f.0 == reg).is_none_or(|(_, fields)| check(fields, v)),
    }
}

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
    OneOf(&'static [&'static str]),
    /// A record of its own.
    Rec(&'static [Field]),
    /// A list of such records.
    Recs(&'static [Field]),
    /// What a biome says of the air there.
    Attributes,
}

/// A field: its name, whether an entry must have it, and what it holds.
type Field = (&'static str, bool, Is);

use Is::*;

const COST: &[Field] = &[("base", true, Int(i32::MIN as i64, i32::MAX as i64)), ("per_level_above_first", true, Int(i32::MIN as i64, i32::MAX as i64))];
const SPAWN: Field = ("spawn_conditions", true, Recs(&[("priority", true, Int(i32::MIN as i64, i32::MAX as i64)), ("condition", false, Rec(&[("type", true, Id)]))]));
const WOLF_ASSETS: &[Field] = &[("wild", true, Id), ("tame", true, Id), ("angry", true, Id)];
const TRADE_COST: &[Field] = &[("id", true, Id), ("count", false, Provider)];
const PET_SOUNDS: &[Field] = &[("ambient_sound", true, Sound), ("death_sound", true, Sound), ("hurt_sound", true, Sound)];

/// The registries with their fields.
const FORMATS: &[(&str, &[Field])] = &[
    (
        "worldgen/biome",
        &[
            ("has_precipitation", true, Bool),
            ("temperature", true, Num(f64::MIN, f64::MAX)),
            ("temperature_modifier", false, OneOf(&["none", "frozen"])),
            ("downfall", true, Num(f64::MIN, f64::MAX)),
            ("attributes", false, Attributes),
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

/// Whether a record has what it needs, and holds nothing odd.
fn check(fields: &[Field], v: &Value) -> bool {
    v.as_object().is_some_and(|o| fields.iter().all(|&(key, needed, is)| o.get(key).map_or(!needed, |x| holds(is, x))))
}

fn holds(is: Is, v: &Value) -> bool {
    let id = |s: &str| codec::is_id(s);
    // (A number with a fraction is cut off, like vanilla's `Number.intValue`.)
    let num = |f: &dyn Fn(f64) -> bool| v.as_f64().is_some_and(f);
    match is {
        Id => v.as_str().is_some_and(id),
        Str => v.is_string(),
        Text => v.is_string() || v.is_object() || v.as_array().is_some_and(|a| !a.is_empty()),
        Bool => v.is_boolean(),
        Int(lo, hi) => num(&|n| (lo..=hi).contains(&(n as i64))),
        Num(lo, hi) => num(&|n| (lo..=hi).contains(&n)),
        Above => num(&|n| n > 0.0),
        Provider => v.is_number() || v.is_object(),
        Sound => v.get("sound_id").unwrap_or(v).as_str().is_some_and(id),
        List => v.is_array(),
        Set => match v {
            Value::Array(a) => a.iter().all(|x| x.as_str().is_some_and(id)),
            _ => v.as_str().is_some_and(|s| id(s.strip_prefix('#').unwrap_or(s))),
        },
        OneOf(names) => v.as_str().is_some_and(|s| names.contains(&s)),
        Attributes => codec::of_json(|| env_format::biome_map(&predicate::json_tag(v))).err.is_none(),
        Rec(fields) => check(fields, v),
        Recs(fields) => v.as_array().is_some_and(|a| a.iter().all(|x| check(fields, x))),
    }
}
