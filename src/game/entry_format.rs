//! What the files of the registries that are read once, at the start, have to look like
//! (`RegistryDataLoader.WORLD_REGISTRIES`). Those of the world generation: `land_format`.

use super::codec::{self, C, C::*, F, F::*, Read, not, partly, read};
use super::component_format::{self, DOUBLE_BOUNDS, FLOATS, ITEM, OPERATIONS, SLOTS, SOUND, TEMPLATE, TEXT};
use super::enchant_format::AT_PLACES;
use super::env_format::{self, COUNT};
use super::land_format::{A_CARVER, A_PLACED, PROVIDER};
use super::loot_format::{A_CONDITION, A_FLOAT, A_MODIFIER, AN_INT};
use super::trade;
use crate::command::snbt::to_snbt;
use crate::nbt::{Compound, Tag};

/// The format of a registry's entries (`DIRECT_CODEC`).
pub fn of(registry: &str) -> Option<&'static C> {
    Some(match registry {
        "banner_pattern" => &component_format::BANNER_PATTERN,
        "block_sound_set" => &Rec(&[
            May("volume", FloatIn(1.0e-5, 10.0)),
            May("pitch", FloatIn(1.0e-5, 2.0)),
            May("break_sound", SOUND),
            May("step_sound", SOUND),
            May("place_sound", SOUND),
            May("hit_sound", SOUND),
            May("fall_sound", SOUND),
        ]),
        "block_transformer" => &ListOf(
            &Rec(&[
                Must("block_state_provider", PROVIDER),
                May("sound", SOUND),
                May("particle", Enum(&["none", "scrape", "wax_on", "wax_off"])),
                May("disallowed_faces", List(&Enum(&["down", "up", "north", "south", "west", "east"]))),
                May("loot", Id),
                May("drop_strategy", Enum(&["clicked_face", "from_middle"])),
                May("update_from_neighbors", Bool),
                May("transform_type", Enum(&["single_block", "copper_chest"])),
                May("consume_on_use", Bool),
                May("item_damage_per_use", NotNegative),
            ]),
            1,
            200,
        ),
        "cat_sound_variant" => &Rec(&[Must("adult_sounds", CAT_SOUNDS), Must("baby_sounds", CAT_SOUNDS)]),
        "cat_variant" => &Rec(&[ASSET, BABY, SPAWN]),
        "chat_type" => &Rec(&[Must("chat", CHAT_LINE), Must("narration", CHAT_LINE)]),
        "chicken_sound_variant" => &Rec(&[Must("adult_sounds", Rec(FOUR_SOUNDS)), Must("baby_sounds", Rec(FOUR_SOUNDS))]),
        "chicken_variant" | "pig_variant" => &Rec(&[May("model", Enum(&["normal", "cold"])), ASSET, BABY, SPAWN]),
        "cow_sound_variant" => &Rec(FOUR_SOUNDS),
        "cow_variant" => &Rec(&[May("model", Enum(&["normal", "cold", "warm"])), ASSET, BABY, SPAWN]),
        "damage_type" => &Rec(&[
            Must("message_id", Str),
            Must("scaling", Enum(&["never", "when_caused_by_living_non_player", "always"])),
            Must("exhaustion", Float),
            May("effects", Enum(&["hurt", "thorns", "drowning", "burning", "poking", "freezing"])),
            May("death_message_type", Enum(&["default", "fall_variants", "intentional_game_design"])),
        ]),
        "decorated_pot_pattern" => &Rec(&[ASSET]),
        "dialog" => &C::Own(super::dialog_format::dialog),
        "dimension_type" => &C::Own(env_format::dimension_type),
        "dispense_behavior" => &component_format::DISPENSES,
        // (What it does is read by enchant_fx.rs.)
        "enchantment" => &Rec(&[
            Must("description", TEXT),
            Must("supported_items", Set("item")),
            May("primary_items", Set("item")),
            Must("weight", IntIn(1, 1024)),
            Must("max_level", IntIn(1, 255)),
            Must("min_cost", COST),
            Must("max_cost", COST),
            Must("anvil_cost", NotNegative),
            Must("slots", List(&Enum(&SLOTS))),
            May("exclusive_set", Set("enchantment")),
            May("effects", super::enchant_format::EFFECTS),
        ]),
        "enchantment_provider" => &By("type", &Named("enchantment_provider_type"), |kind| match kind {
            "single" => &[Must("enchantment", Reg("enchantment")), Must("level", COUNT)],
            "by_cost" => &[Must("enchantments", Set("enchantment")), Must("cost", COUNT)],
            _ => &[Must("enchantments", Set("enchantment")), Must("min_cost", IntIn(1, 10000)), Must("max_cost_span", IntIn(0, 10000))],
        }),
        "frog_variant" => &Rec(&[ASSET, SPAWN]),
        "instrument" => &component_format::INSTRUMENT,
        "jukebox_song" => &Rec(&[Must("sound_event", SOUND), Must("description", TEXT), Must("length_in_seconds", PositiveF), Must("comparator_output", IntIn(0, 15))]),
        "painting_variant" => &Rec(&[Must("width", IntIn(1, 16)), Must("height", IntIn(1, 16)), ASSET, May("title", TEXT), May("author", TEXT)]),
        "pig_sound_variant" => &Rec(&[Must("adult_sounds", PIG_SOUNDS), Must("baby_sounds", PIG_SOUNDS)]),
        "sulfur_cube_archetype" => &Rec(&[
            Must("items", Set("item")),
            Must("attribute_modifiers", List(&Rec(&[Must("attribute", Named("attribute")), Must("id", Id), Must("amount", Double), Must("operation", Enum(&OPERATIONS))]))),
            May("buoyant", Bool),
            May("explosion", Rec(&[Must("power", NotNegative), Must("causes_fire", Bool), Must("fuse", Positive)])),
            May("contact_damage", Rec(&[Must("damage_type", Reg("damage_type")), Must("amount", Then(&FLOATS, |t| super::land_format::floats_within(t, 0.0, f32::INFINITY))), Must("attribute_to_source", Bool)])),
            Must("knockback_modifiers", Rec(&[Must("horizontal_power", Float), Must("vertical_power", Float)])),
            Must(
                "sound_settings",
                Rec(&[May("hit_sound", SOUND), May("push_sound", SOUND), Must("push_sound_impulse_threshold", Float), Must("push_sound_cooldown", Float)]),
            ),
            May("location_based_effects", AT_PLACES),
        ]),
        "test_environment" => &TEST_ENVIRONMENT,
        "test_instance" => &By("type", &Named("test_instance_type"), |kind| if kind == "function" { &[Must("function", Id), All(TEST)] } else { TEST }),
        "timeline" => &C::Own(env_format::timeline),
        "trade_set" => &Rec(&[
            Must("trades", Set("villager_trade")),
            Must("amount", AN_INT),
            May("allow_duplicates", Bool),
            May("random_sequence", Id),
            May(trade::GROUPS, List(&Rec(&[Must("trades", Set("villager_trade")), Must("amount", AN_INT), May("allow_duplicates", Bool)]))),
            May(trade::RESTOCKS, Bool),
        ]),
        "trial_spawner" => &Rec(&[
            May("spawn_range", IntOf(1, 128)),
            May("total_mobs", NOT_NEGATIVE),
            May("simultaneous_mobs", NOT_NEGATIVE),
            May("total_mobs_added_per_player", NOT_NEGATIVE),
            May("simultaneous_mobs_added_per_player", NOT_NEGATIVE),
            May("ticks_between_spawn", IntOf(0, i32::MAX)),
            May("spawn_potentials", List(&Rec(&[Must("data", SPAWNED), Must("weight", NotNegative)]))),
            May("loot_tables_to_eject", List(&Rec(&[Must("data", Id), Must("weight", NotNegative)]))),
            May("items_to_drop_when_ominous", Id),
        ]),
        "trim_material" => &component_format::A_TRIM_MATERIAL,
        "trim_pattern" => &component_format::A_TRIM_PATTERN,
        "villager_trade" => &Then(
            &Rec(&[
                Must("wants", TRADED),
                May("additional_wants", TRADED),
                Must("gives", TEMPLATE),
                May("max_uses", AN_INT),
                May("xp", AN_INT),
                May("reputation_discount", A_FLOAT),
                May("merchant_predicate", A_CONDITION),
                May("given_item_modifier", A_MODIFIER),
                May("double_trade_price_enchantments", Set("enchantment")),
                May(trade::REWARD, Bool),
                May(trade::ONE_OF, List(&C::Own(|t| read(of("villager_trade").unwrap(), t)))),
            ]),
            |t| match super::loot_context::check_trade(&super::predicate::tag_json(&t)) {
                Ok(()) => Read::ok(t),
                Err((at, e)) => Read::fail(format!("Validation error:  at .{at}: [Error] {e}")),
            },
        ),
        "wolf_sound_variant" => &Rec(&[Must("adult_sounds", WOLF_SOUNDS), Must("baby_sounds", WOLF_SOUNDS)]),
        "wolf_variant" => &Rec(&[Must("assets", WOLF_LOOKS), Must("baby_assets", WOLF_LOOKS), SPAWN]),
        "world_clock" => &Unit,
        "worldgen/biome" => &Rec(&[
            Must("has_precipitation", Bool),
            Must("temperature", Float),
            May("temperature_modifier", Enum(&["none", "frozen"])),
            Must("downfall", Float),
            May("attributes", C::Own(env_format::biome_map)),
            Must(
                "effects",
                Rec(&[
                    Must("water_color", env_format::HEX_OR_RGB),
                    May("foliage_color", env_format::HEX_OR_RGB),
                    May("dry_foliage_color", env_format::HEX_OR_RGB),
                    May("grass_color", env_format::HEX_OR_RGB),
                    May("grass_color_modifier", Enum(&["none", "dark_forest", "swamp"])),
                ]),
            ),
            Must("carvers", C::Own(|t| partly("Carver: ", read(&SetOf("worldgen/carver", &Holder("worldgen/carver", &A_CARVER)), t)))),
            Must("features", C::Own(|t| partly("Features: ", read(&List(&ListedSet("worldgen/placed_feature", &Holder("worldgen/placed_feature", &A_PLACED))), t)))),
        ]),
        "zombie_nautilus_variant" => &Rec(&[May("model", Enum(&["normal", "warm"])), ASSET, SPAWN]),
        _ => return super::land_format::of(registry),
    })
}

/// Whether an entry that is written out, where one could be named, can be read.
pub fn can_be_read(registry: &str, v: &serde_json::Value) -> bool {
    of(registry).is_some_and(|c| codec::of_json(|| read(c, &super::predicate::json_tag(v))).err.is_none())
}

pub(super) const ANY: C = C::Own(|t| Read::ok(t.clone()));
const NOT_NEGATIVE: C = FloatOf(0.0, f32::MAX);

/// `ChatTypeDecoration.CODEC`.
const CHAT_LINE: C = Rec(&[
    Must("translation_key", Str),
    Must("parameters", List(&Enum(&["sender", "target", "content"]))),
    May("style", C::Own(component_format::style)),
]);

/// `Enchantment.Cost`.
const COST: C = Rec(&[Must("base", Int), Must("per_level_above_first", Int)]);

/// `TradeCost`.
const TRADED: C = Rec(&[Must("id", ITEM), May("count", AN_INT), May("components", C::Own(component_format::exact))]);

// ---------- animals ----------

const ASSET: F = Must("asset_id", Id);
const BABY: F = Must("baby_asset_id", Id);
/// `SpawnPrioritySelectors`.
const SPAWN: F = Must(
    "spawn_conditions",
    List(&Rec(&[
        May(
            "condition",
            By("type", &Named("spawn_condition_type"), |kind| match kind {
                "structure" => &[Must("structures", Set("worldgen/structure"))],
                "biome" => &[Must("biomes", Set("worldgen/biome"))],
                _ => &[Must("range", DOUBLE_BOUNDS)],
            }),
        ),
        Must("priority", Int),
    ])),
);
const WOLF_LOOKS: C = Rec(&[Must("wild", Id), Must("tame", Id), Must("angry", Id)]);

const FOUR_SOUNDS: &[F] = &[May("ambient_sound", SOUND), May("hurt_sound", SOUND), May("death_sound", SOUND), May("step_sound", SOUND)];
const PIG_SOUNDS: C = Rec(&[All(FOUR_SOUNDS), May("eat_sound", SOUND)]);
const WOLF_SOUNDS: C = Rec(&[All(FOUR_SOUNDS), May("growl_sound", SOUND), May("pant_sound", SOUND), May("whine_sound", SOUND)]);
const CAT_SOUNDS: C = Rec(&[
    May("ambient_sound", SOUND),
    May("stray_ambient_sound", SOUND),
    May("hiss_sound", SOUND),
    May("hurt_sound", SOUND),
    May("death_sound", SOUND),
    May("eat_sound", SOUND),
    May("beg_for_food_sound", SOUND),
    May("purr_sound", SOUND),
    May("purreow_sound", SOUND),
]);

// ---------- spawners ----------

/// `SpawnData`.
const SPAWNED: C = Rec(&[
    Must("entity", C::Own(spawned)),
    May("custom_spawn_rules", Rec(&[F::Own(light_limits)])),
    May("equipment", Rec(&[Must("loot_table", Id), May("slot_drop_chances", Either(&Float, &Map(&Enum(&["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"]), &Float)))])),
]);

/// The entity: its id is read once more by itself, and one that is none is left out.
fn spawned(t: &Tag) -> Read {
    component_format::compound(t).then(|t| {
        if let Some(id) = t.as_compound().and_then(|c| c.get("id")) {
            partly(&format!("Failed to read field (id={}): ", to_snbt(id)), codec::of_nbt(|| read(&Id, id)));
        }
        Read::ok(t)
    })
}

fn light_limits(c: &Compound) -> Read<Compound> {
    let wrong = |k: &str| super::spawner::light_range(c.get(k)).is_none();
    if wrong("block_light_limit") || wrong("sky_light_limit") { Read::fail("Light values must be withing range [0, 15]") } else { Read::ok(Compound::new()) }
}

// ---------- tests ----------

const AN_ENVIRONMENT: C = Holder("test_environment", &C::Own(|t| read(&TEST_ENVIRONMENT, t)));
/// `TestEnvironmentDefinition.DIRECT_CODEC`.
const TEST_ENVIRONMENT: C = By("type", &Named("test_environment_definition_type"), |kind| match kind {
    "all_of" => &[Must("definitions", List(&AN_ENVIRONMENT))],
    "clock_time" => &[Must("clock", Reg("world_clock")), Must("time", NotNegative)],
    "difficulty" => &[Must("difficulty", Enum(&["peaceful", "easy", "normal", "hard"]))],
    "function" => &[May("setup", Id), May("teardown", Id)],
    "game_rules" => &[Must("rules", C::Own(game_rules))],
    "timeline_attributes" => &[Must("timelines", List(&Reg("timeline")))],
    _ => &[Must("weather", Enum(&["clear", "rain", "thunder"]))],
});

/// `GameRuleMap`.
fn game_rules(t: &Tag) -> Read {
    if t.as_compound().is_none() {
        return not("a map", t);
    }
    let rule = |k: &str| {
        let name = k.strip_prefix("minecraft:").unwrap_or(k);
        super::rules::RULES.iter().find(|r| r.0 == name)
    };
    super::codec::map(
        t,
        |k| if rule(k).is_some() { Read::ok(k.to_string()) } else { Read::fail(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:game_rule]: {k}")) },
        |k, v| read(if rule(k).is_some_and(|r| r.1) { &Bool } else { &Int }, v),
        true,
        str::to_string,
    )
}

/// `TestData`.
const TEST: &[F] = &[
    Must("environment", AN_ENVIRONMENT),
    May("dimension", Id),
    Must("structure", Id),
    Must("max_ticks", Positive),
    May("setup_ticks", NotNegative),
    May("required", Bool),
    May("rotation", Enum(&["none", "clockwise_90", "180", "counterclockwise_90"])),
    May("manual_only", Bool),
    May("max_attempts", Positive),
    May("required_successes", Positive),
    May("sky_access", Bool),
    May("padding", IntIn(0, 128)),
];
