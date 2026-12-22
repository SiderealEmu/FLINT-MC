//! What loot tables, item modifiers, loot conditions and number providers have to look like:
//! vanilla's codecs of `LootTable`, `LootItemFunctions`, `LootItemCondition`,
//! `ContextIntProviders` and what they are made of, as tables for `codec::read`.
//!
//! What comes out is what was written, in full: defaults left out, ids with their namespace.
//! Item data keeps its kinds of numbers: see `kept`.

use super::codec::{C, C::*, D, F, F::*, Read, read, read_fields, string};
use super::component_format::{self as items, BLOCK_FIELDS, DYES_AND_PATTERNS, EXPLOSION, ITEM, OPERATIONS, RGB, SHAPES, SLOTS, TEXT, TITLES, WRITABLE_PAGES, WRITTEN_PAGES};
use super::predicate::{self, show};
use super::predicate_format::{self as tests, SLOT_RANGE};
use crate::command::args;
use crate::command::reader::Reader;
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};

/// A loot table that is written out.
pub fn table(t: &Tag) -> Read {
    read(&TABLE, t)
}

/// An item modifier that is written out: one, or a list of them.
pub fn modifier(t: &Tag) -> Read {
    read(&ONE_OR_LIST, t)
}

/// One item modifier (a file of a data pack holds one).
pub fn function(t: &Tag) -> Read {
    read(&FUNCTION, t)
}

pub fn condition(t: &Tag) -> Read {
    read(&CONDITION, t)
}

pub fn int_provider(t: &Tag) -> Read {
    read(&INT, t)
}

pub fn float_provider(t: &Tag) -> Read {
    read(&FLOAT, t)
}

pub fn slot_source(t: &Tag) -> Read {
    read(&SLOT_SOURCE, t)
}

// ---------- parts ----------

/// `LootContext.EntityTarget`.
const TARGETS: [&str; 6] = ["this", "attacker", "direct_attacker", "attacking_player", "target_entity", "interacting_entity"];
const TARGET: C = Enum(&TARGETS);
const WHEN: F = May("condition", A_CONDITION);
const ADD: F = Or("add", Bool, D::Bool(false));

pub(super) const A_CONDITION: C = Holder("predicate", &C::Own(condition));
const AN_INT: C = Holder("context_int_provider", &C::Own(int_provider));
const A_FLOAT: C = Holder("context_float_provider", &C::Own(float_provider));
const A_MODIFIER: C = Holder("item_modifier", &C::Own(modifier));
pub(super) const A_TABLE: C = Holder("loot_table", &C::Own(table));
const A_SLOT_SOURCE: C = Holder("slot_source", &C::Own(slot_source));

/// Where something is taken from (`LootContextArg`): which of the names, `more` besides the
/// entities.
fn source(t: &Tag, more: &[&str]) -> Read {
    string(t).then(|s| if TARGETS.contains(&s.as_str()) || more.contains(&s.as_str()) { Read::ok(Tag::String(s)) } else { Read::fail(format!("Unknown element id: {s}")) })
}

const NBT_PATH: C = C::Own(|t| {
    string(t).then(|s| match args::stored_path(&mut Reader::new(&s)) {
        Ok(_) => Read::ok(Tag::String(s)),
        Err(e) => Read::fail(format!("Failed to parse path {s}: {}", super::component_format::syntax_message(&e))),
    })
});

/// A value of item data as a string that `predicate::json_tag` makes the same value of: a loot
/// table goes on as JSON, which has only one kind of number.
fn kept(r: Read) -> Read {
    r.map(|t| predicate::typed(&t))
}

const KEPT_TEXT: C = C::Own(|t| kept(read(&TEXT, t)));
const ITEM_TEST: C = C::Own(|t| kept(items::item_like(t)));

/// `ListOperation`: what becomes of a list there is already, of at most `MAX`.
const fn onto<const MAX: i32>() -> F {
    F::Own(|c| {
        const MODES: C = Enum(&["replace_all", "replace_section", "insert", "append"]);
        super::codec::by(
            "mode",
            &MODES,
            |kind| match kind {
                "replace_section" => &[Or("offset", NotNegative, D::Int(0)), May("size", NotNegative)],
                "insert" => &[Or("offset", NotNegative, D::Int(0))],
                _ => &[],
            },
            c,
        )
        .then(|c| match c.int("size") {
            Some(n) if n > MAX as i64 => Read::fail(format!("Size value too large: {n}, max size is {MAX}")),
            _ => Read::ok(c),
        })
    })
}

// ---------- tables ----------

const TABLE: C = Rec(&[
    // (Which places a table is made for is not looked at, so a wrong `type` does nothing.)
    May("random_sequence", Id),
    Or("pools", List(&POOL), D::Nothing),
    May("modifier", A_MODIFIER),
]);
const POOL: C = Rec(&[Must("entries", List(&ENTRY)), WHEN, May("modifier", A_MODIFIER), Must("rolls", AN_INT), May("bonus_rolls", A_FLOAT)]);
const ENTRY: C = C::Own(|t| read(&ENTRIES, t));
const WEIGHED: &[F] = &[Or("weight", Int, D::Int(1)), Or("quality", Int, D::Int(0)), WHEN, May("modifier", A_MODIFIER)];
const EXPAND: F = Or("expand", Bool, D::Bool(false));
const ENTRIES: C = By("type", &Named("loot_pool_entry_type"), |kind| match kind {
    "empty" => WEIGHED,
    "item" => &[Must("name", ITEM), All(WEIGHED)],
    "loot_table" => &[Must("value", SetOf("loot_table", &A_TABLE)), EXPAND, All(WEIGHED)],
    "dynamic" => &[Must("name", Id), All(WEIGHED)],
    "tag" => &[Must("items", Set("item")), EXPAND, All(WEIGHED)],
    "slots" => &[Must("slot_source", A_SLOT_SOURCE), All(WEIGHED)],
    _ => &[Or("children", List(&ENTRY), D::Nothing), WHEN, May("modifier", A_MODIFIER)],
});

const SLOT_SOURCE: C = C::Either(&SLOT_KINDS, &SetOf("slot_source", &Holder("slot_source", &SLOT_KINDS)));
const SLOT_KINDS: C = By("type", &Named("slot_source_type"), |kind| match kind {
    "group" => &[Must("terms", SetOf("slot_source", &Holder("slot_source", &C::Own(slot_kind))))],
    "filtered" => &[Must("slot_source", A_SLOT_SOURCE), Must("item_filter", ITEM_TEST)],
    "limit_slots" => &[Must("slot_source", A_SLOT_SOURCE), Must("limit", Positive)],
    "slot_range" => &[Or("source", C::Own(|t| source(t, &["block_entity", "container"])), D::Str("container")), Must("slots", SLOT_RANGE)],
    "contents" => &[Must("slot_source", A_SLOT_SOURCE), Must("component", HOLDS)],
    _ => &[],
});

fn slot_kind(t: &Tag) -> Read {
    read(&SLOT_KINDS, t)
}

/// The components that hold items (`ContainerComponentManipulators`).
const HOLDS: C = Then(&Named("data_component_type"), |t| match t.as_str() {
    Some("minecraft:container" | "minecraft:bundle_contents" | "minecraft:charged_projectiles") => Read::ok(t),
    _ => Read::fail("No items in component"),
});

// ---------- item modifiers ----------

const ONE_OR_LIST: C = C::Either(&FUNCTION, &FUNCTIONS);
const FUNCTIONS: C = SetOf("item_modifier", &Holder("item_modifier", &C::Own(function)));
const ENCHANTMENTS: F = May("options", Set("enchantment"));
const COSTS: F = Or("include_additional_cost_component", Bool, D::Bool(false));
const COMPONENTS: C = List(&Named("data_component_type"));
const COPY: C = Rec(&[Must("source", NBT_PATH), Must("target", NBT_PATH), Must("op", Enum(&["replace", "append", "merge"]))]);
/// `NbtProviders`: a storage, or something of the context.
const NBT_OF: C = C::Own(|t| source(t, &["block_entity"]));
const NBT_SOURCE: C =
    C::Either(&NBT_OF, &By("type", &Named("loot_nbt_provider_type"), |kind| if kind == "storage" { &[Must("source", Id)] } else { &[Must("target", NBT_OF)] }));
const ATTRIBUTE: C = Rec(&[
    Must("id", Id),
    Must("attribute", Named("attribute")),
    Must("operation", Enum(&OPERATIONS)),
    Must("amount", A_FLOAT),
    Must("slot", NonEmpty(&Compact(&List(&Enum(&SLOTS)), &Enum(&SLOTS)))),
]);
const ONTO: F = onto::<{ i32::MAX }>();
const ONTO_100: F = onto::<100>();
const ONTO_256: F = onto::<256>();

const FUNCTION: C = By("type", &Named("loot_function_type"), |kind| match kind {
    "set_count" => &[WHEN, Must("count", AN_INT), ADD],
    "set_item" => &[WHEN, Must("item", ITEM)],
    "enchant_with_levels" => &[WHEN, Must("levels", AN_INT), ENCHANTMENTS, COSTS],
    "enchant_randomly" => &[WHEN, ENCHANTMENTS, Or("only_compatible", Bool, D::Bool(true)), COSTS],
    "set_enchantments" => &[WHEN, Or("enchantments", Map(&Reg("enchantment"), &AN_INT), D::Empty), ADD],
    "set_custom_data" => &[WHEN, Must("tag", C::Own(|t| kept(items::nbt_like(t))))],
    "set_components" => &[WHEN, Must("components", C::Own(|t| kept(items::patch(t))))],
    "furnace_smelt" => &[WHEN, Or("use_input_count", Bool, D::Bool(true))],
    "enchanted_count_increase" => &[WHEN, Must("enchantment", Reg("enchantment")), Must("count", A_FLOAT), Or("limit", Int, D::Int(0))],
    "set_damage" => &[WHEN, Must("damage", A_FLOAT), ADD],
    "set_attributes" => &[WHEN, Must("modifiers", List(&ATTRIBUTE)), Or("replace", Bool, D::Bool(true))],
    "set_name" => &[WHEN, May("name", KEPT_TEXT), May("entity", TARGET), Or("target", Enum(&["custom_name", "item_name"]), D::Str("custom_name"))],
    "exploration_map" => &[
        WHEN,
        Must("destination", Set("worldgen/structure")),
        Or("decoration", Named("map_decoration_type"), D::Str("minecraft:mansion")),
        Or("zoom", Then(&Int, |t| Read::ok(Tag::Int(t.as_i64().unwrap_or(0) as i8 as i32))), D::Int(2)),
        Or("search_radius", Int, D::Int(50)),
        Or("skip_existing_chunks", Bool, D::Bool(true)),
    ],
    "set_stew_effect" => &[WHEN, Or("effects", STEW_EFFECTS, D::Nothing)],
    "copy_name" => &[WHEN, Must("source", C::Own(|t| source(t, &["block_entity"])))],
    "set_contents" => &[WHEN, Must("component", HOLDS), Must("entries", List(&ENTRY))],
    "modify_contents" => &[WHEN, Must("component", HOLDS), Must("modifier", A_MODIFIER)],
    "filtered" => &[WHEN, Must("item_filter", ITEM_TEST), May("on_pass", A_MODIFIER), May("on_fail", A_MODIFIER)],
    "limit_count" => &[WHEN, Must("limit", Rec(&[May("min", AN_INT), May("max", AN_INT)]))],
    "apply_bonus" => &[WHEN, Must("enchantment", Reg("enchantment")), F::Own(formula)],
    "set_loot_table" => &[WHEN, Must("loot_table_id", TABLE_ID), Or("seed", Long, D::Long(0))],
    "set_lore" => &[WHEN, Must("lore", ListOf(&KEPT_TEXT, 0, 256)), ONTO_256, May("entity", TARGET)],
    "fill_player_head" => &[WHEN, Must("entity", TARGET)],
    "copy_custom_data" => &[WHEN, Must("source", NBT_SOURCE), Must("ops", List(&COPY))],
    "copy_state" => &[WHEN, Must("block", Named("block")), Must("properties", List(&Str))],
    "set_banner_pattern" => &[WHEN, Must("patterns", DYES_AND_PATTERNS), Must("append", Bool)],
    "set_potion" => &[WHEN, Must("id", Named("potion"))],
    "set_random_dyes" => &[WHEN, Must("number_of_dyes", AN_INT)],
    "set_random_potion" => &[WHEN, May("options", Set("potion"))],
    "set_instrument" => &[WHEN, Must("options", Set("instrument"))],
    "sequence" => &[WHEN, Must("functions", FUNCTIONS)],
    "copy_components" => &[WHEN, Must("source", C::Own(|t| source(t, &["block_entity", "tool"]))), May("include", COMPONENTS), May("exclude", COMPONENTS)],
    "set_fireworks" => &[
        WHEN,
        May("explosions", Rec(&[Must("values", ListOf(&EXPLOSION, 0, 256)), ONTO_256])),
        May("flight_duration", Then(&Int, |t| Read::ok(Tag::Int(t.as_i64().unwrap_or(0) as u8 as i32)))),
    ],
    "set_firework_explosion" => {
        &[WHEN, May("shape", Enum(&SHAPES)), May("colors", List(&Int)), May("fade_colors", List(&Int)), May("trail", Bool), May("twinkle", Bool)]
    }
    "set_book_cover" => &[WHEN, May("title", TITLES), May("author", Str), May("generation", IntIn(0, 3))],
    "set_written_book_pages" => &[WHEN, Must("pages", C::Own(|t| kept(read(&WRITTEN_PAGES, t)))), ONTO],
    "set_writable_book_pages" => &[WHEN, Must("pages", WRITABLE_PAGES), ONTO_100],
    "toggle_tooltips" => &[WHEN, Must("toggles", C::Own(|t| kept(read(&Map(&Named("data_component_type"), &Bool), t))))],
    "set_ominous_bottle_amplifier" => &[WHEN, Must("amplifier", AN_INT)],
    "set_custom_model_data" => &[
        WHEN,
        May("floats", Rec(&[Must("values", List(&A_FLOAT)), ONTO])),
        May("flags", Rec(&[Must("values", List(&Bool)), ONTO])),
        May("strings", Rec(&[Must("values", List(&Str)), ONTO])),
        May("colors", Rec(&[Must("values", List(&C::Either(&AN_INT, &RGB))), ONTO])),
    ],
    // explosion_decay, discard
    _ => &[WHEN],
});

const STEW_EFFECTS: C = Then(&List(&Rec(&[Must("type", Named("mob_effect")), Must("duration", AN_INT)])), |t| {
    let mut seen: Vec<&str> = Vec::new();
    for e in t.as_list().unwrap_or_default() {
        let Some(id) = e.as_compound().and_then(|c| c.str("type")) else { continue };
        if seen.contains(&id) {
            return Read::fail(format!("Encountered duplicate mob effect: '{id}'"));
        }
        seen.push(id);
    }
    Read::ok(t)
});

/// (Only the id of a table, not one written out.)
const TABLE_ID: C = Then(&A_TABLE, |t| if t.as_str().is_some() { Read::ok(t) } else { Read::fail("Only tag names supported") });

/// `ApplyBonusCount`'s `formula` and its `parameters`.
fn formula(c: &Compound) -> Read<Compound> {
    let Some(kind) = c.get("formula") else { return Read::fail(format!("Missing \"formula\" in: MapLike[{}]", show(&Tag::Compound(c.clone())))) };
    read(&Id, kind).then(|id| {
        let fields: &'static C = match id.as_str().unwrap_or_default() {
            "minecraft:binomial_with_bonus_count" => &Rec(&[Must("extra", Int), Must("probability", Float)]),
            "minecraft:ore_drops" => &Unit,
            "minecraft:uniform_bonus_count" => &Rec(&[Must("bonusMultiplier", Int)]),
            other => return Read::fail(format!("No formula type with id: '{other}'")),
        };
        let none = Tag::Compound(Compound::new());
        read(fields, c.get("parameters").unwrap_or(&none)).map(|p| {
            let mut out = Compound::new();
            out.insert("formula", id);
            out.insert("parameters", p);
            out
        })
    })
}

// ---------- conditions ----------

const CONDITIONS: C = SetOf("predicate", &A_CONDITION);
/// `IntRangePredicate`, `FloatRangePredicate`: a number, or what it is at least and at most.
const INTS: C = C::Either(&AN_INT, &Rec(&[May("min", AN_INT), May("max", AN_INT)]));
const FLOATS: C = C::Either(&A_FLOAT, &Rec(&[May("min", A_FLOAT), May("max", A_FLOAT)]));
const OFFSET: &[F] = &[Or("offsetX", Int, D::Int(0)), Or("offsetY", Int, D::Int(0)), Or("offsetZ", Int, D::Int(0))];

const CONDITION: C = By("type", &Named("loot_condition_type"), |kind| match kind {
    "all_of" | "any_of" => &[Must("terms", CONDITIONS)],
    "inverted" => &[Must("term", A_CONDITION)],
    "random_chance" => &[Must("chance", A_FLOAT)],
    "random_chance_with_enchanted_bonus" => {
        &[Must("unenchanted_chance", FloatOf(0.0, 1.0)), Must("enchanted_chance", PER_LEVEL), Must("enchantment", Reg("enchantment"))]
    }
    "entity_properties" => &[May("predicate", C::Own(|t| kept(tests::entity(t)))), Must("entity", TARGET)],
    "entity_scores" => &[Must("scores", Map(&Str, &INTS)), Must("entity", TARGET)],
    "float_value_check" => &[Must("value", A_FLOAT), Must("test", FLOATS)],
    "int_value_check" => &[Must("value", AN_INT), Must("test", INTS)],
    "location_check" => &[May("predicate", C::Own(|t| kept(tests::location(t)))), All(OFFSET)],
    // (Its parts stand in the condition itself.)
    "match_block" => &[F::Own(|c| read_fields(BLOCK_FIELDS, c).map(|c| Compound(c.0.into_iter().map(|(k, v)| (k, predicate::typed(&v))).collect())))],
    "match_tool" => &[May("predicate", ITEM_TEST)],
    "table_bonus" => &[Must("enchantment", Reg("enchantment")), Must("chances", NonEmpty(&List(&Float)))],
    "time_check" => &[Must("clock", Reg("world_clock")), May("period", Long), Must("value", INTS)],
    "weather_check" => &[May("raining", Bool), May("thundering", Bool)],
    "damage_source_properties" => &[May("predicate", C::Own(|t| kept(tests::damage_source(t))))],
    "enchantment_active_check" => &[Must("active", Bool)],
    "environment_attribute_check" => &[F::Own(|c| {
        // (What the value has to look like goes by the attribute.)
        super::codec::field_with("attribute", c, |t| super::env_format::attribute(t)).then(|a| {
            super::codec::field_with("value", c, |t| kept(super::env_format::value(a, t))).map(|v| {
                let mut out = Compound::new();
                out.insert("attribute", Tag::String(format!("minecraft:{}", a.def().name)));
                out.insert("value", v);
                out
            })
        })
    })],
    // killed_by_player, survives_explosion
    _ => &[],
});

/// `LevelBasedValue`: a number by an enchantment's level.
const PER_LEVEL: C = C::Own(|t| read(&C::Either(&Float, &PER_LEVELS), t));
const PER_LEVELS: C = By("type", &Named("enchantment_level_based_value_type"), |kind| match kind {
    "clamped" => &[F::Own(|c| {
        read_fields(&[Must("value", PER_LEVEL), Must("min", Float), Must("max", Float)], c).then(|c| match (c.float("min"), c.float("max")) {
            (Some(a), Some(b)) if b <= a => Read::fail(format!("Max must be larger than min, min: {}, max: {}", java_float(a, true), java_float(b, true))),
            _ => Read::ok(c),
        })
    })],
    "fraction" => &[Must("numerator", PER_LEVEL), Must("denominator", PER_LEVEL)],
    "levels_squared" => &[Must("added", Float)],
    "linear" => &[Must("base", Float), Must("per_level_above_first", Float)],
    "exponent" => &[Must("base", PER_LEVEL), Must("power", PER_LEVEL)],
    _ => &[Must("values", List(&Float)), Must("fallback", PER_LEVEL)],
});

fn env(t: &Tag, number: Option<&str>) -> Read {
    match predicate::env_attribute(t, number) {
        Ok(a) => Read::ok(Tag::String(format!("minecraft:{}", a.def().name))),
        Err(e) => Read::fail(e),
    }
}

// ---------- number providers ----------

const STORED: &[F] = &[Must("storage", Id), Must("path", NBT_PATH)];
/// `ScoreboardNameProviders`: whose score.
const WHOSE: C = C::Either(&TARGET, &By("type", &Named("loot_score_provider_type"), |kind| if kind == "fixed" { &[Must("name", Str)] } else { &[Must("target", TARGET)] }));

/// `WeightedList.nonEmptyCodec`.
fn weighed(t: Tag) -> Read {
    let any = t.as_list().unwrap_or_default().iter().any(|e| e.as_compound().and_then(|c| c.int("weight")).is_some_and(|w| w > 0));
    if any { Read::ok(t) } else { Read::fail("Weighted list must contain at least one entry with non-zero weight") }
}

const INT: C = C::Either(&Int, &By("type", &Named("context_int_provider_type"), |kind| match kind {
    "constant" => &[Must("value", Int)],
    "uniform" => &[Must("min", AN_INT), Must("max", AN_INT)],
    "binomial" => &[Must("n", AN_INT), Must("p", A_FLOAT)],
    "sub" | "div" | "mod" | "floor_div" | "floor_mod" => &[Must("left", AN_INT), Must("right", AN_INT)],
    "add" | "mul" | "min" | "max" | "avg" => &[Must("inputs", SetOf("context_int_provider", &AN_INT))],
    "pow" => &[Must("base", AN_INT), Must("exponent", AN_INT)],
    "conditional" => &[Must("condition", A_CONDITION), Must("on_true", AN_INT), May("on_false", AN_INT)],
    "number_dispatcher" => &[Must("cases", List(&Rec(&[Must("condition", A_CONDITION), Must("value", AN_INT)]))), May("default", AN_INT)],
    "weighted_list" => &[Must("distribution", Then(&List(&Rec(&[Must("data", AN_INT), Must("weight", NotNegative)])), weighed))],
    "storage" => &[All(STORED), May("fallback", AN_INT)],
    "score" => &[Must("target", WHOSE), Must("score", Str), May("fallback", AN_INT)],
    "from_float" => &[Must("input", A_FLOAT)],
    "environment_attribute" => &[Must("attribute", C::Own(|t| env(t, Some("an integer"))))],
    _ => &[Must("input", AN_INT)],
}));

const FLOAT: C = C::Either(&Float, &By("type", &Named("context_float_provider_type"), |kind| match kind {
    "constant" => &[Must("value", Float)],
    "uniform" => &[Must("min", A_FLOAT), Must("max", A_FLOAT)],
    "sub" | "div" | "mod" => &[Must("left", A_FLOAT), Must("right", A_FLOAT)],
    "add" | "mul" | "min" | "max" | "avg" | "length" => &[Must("inputs", SetOf("context_float_provider", &A_FLOAT))],
    "pow" => &[Must("base", A_FLOAT), Must("exponent", A_FLOAT)],
    "conditional" => &[Must("condition", A_CONDITION), Must("on_true", A_FLOAT), May("on_false", A_FLOAT)],
    "number_dispatcher" => &[Must("cases", List(&Rec(&[Must("condition", A_CONDITION), Must("value", A_FLOAT)]))), May("default", A_FLOAT)],
    "weighted_list" => &[Must("distribution", Then(&List(&Rec(&[Must("data", A_FLOAT), Must("weight", NotNegative)])), weighed))],
    "storage" => &[All(STORED), May("fallback", A_FLOAT)],
    "from_int" => &[Must("input", AN_INT)],
    "enchantment_level" => &[Must("amount", PER_LEVEL)],
    "environment_attribute" => &[Must("attribute", C::Own(|t| env(t, Some("a float"))))],
    _ => &[Must("input", A_FLOAT)],
}));
