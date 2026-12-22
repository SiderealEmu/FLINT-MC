//! What tests of entities, places, blocks and damage have to look like: vanilla's codecs in
//! `net.minecraft.advancements.predicates`, as tables for `codec::read`. (Tests of items are
//! in `component_format`.)

use super::codec::{C, C::*, D, F, F::*, Read, map, read, string};
use super::component_format::{self as items, BLOCK_FIELDS, BOUNDS, DOUBLE_BOUNDS, STATE};
use crate::command::args;
use crate::nbt::Tag;

/// `EntityPredicate`: kinds of tests, and the values of each.
pub fn entity(t: &Tag) -> Read {
    let key = |k: &str| read(&Named("entity_sub_predicate_type"), &Tag::String(k.into())).map(|t| t.as_str().unwrap_or_default().to_string());
    map(t, key, |k, v| read(part(k.trim_start_matches("minecraft:")), v), true, str::to_string)
}

pub fn location(t: &Tag) -> Read {
    read(&LOCATION, t)
}

pub fn damage_source(t: &Tag) -> Read {
    read(&DAMAGE_SOURCE, t)
}

pub fn damage(t: &Tag) -> Read {
    read(&DAMAGE, t)
}

pub fn distance(t: &Tag) -> Read {
    read(&DISTANCE, t)
}

pub fn effects(t: &Tag) -> Read {
    read(&EFFECTS, t)
}

/// `StatePropertiesPredicate`.
pub fn state(t: &Tag) -> Read {
    read(&STATE, t)
}

/// A range of whole numbers, and one of any (`MinMaxBounds`).
const fn ints(name: &'static str) -> F {
    Or(name, BOUNDS, D::Empty)
}

const fn numbers(name: &'static str) -> F {
    Or(name, DOUBLE_BOUNDS, D::Empty)
}

const ENTITY: C = C::Own(entity);
const ITEM_TEST: C = C::Own(items::item_like);
pub(super) const SLOT_RANGE: C = C::Own(|t| string(t).then(|s| if args::slot_range(&s).is_some() { Read::ok(Tag::String(s)) } else { Read::fail(format!("Unknown element name: {s}")) }));

const LOCATION: C = Rec(&[
    May("position", Rec(&[numbers("x"), numbers("y"), numbers("z")])),
    May("biomes", Set("worldgen/biome")),
    May("structures", Set("worldgen/structure")),
    May("dimension", Id),
    May("smokey", Bool),
    May("light", Rec(&[ints("light")])),
    May("block", Rec(BLOCK_FIELDS)),
    May("fluid", Rec(&[May("fluids", Set("fluid")), May("state", STATE)])),
    May("can_see_sky", Bool),
]);
const DISTANCE: C = Rec(&[numbers("x"), numbers("y"), numbers("z"), numbers("horizontal"), numbers("absolute")]);
const EFFECTS: C = Map(&Named("mob_effect"), &Rec(&[ints("amplifier"), ints("duration"), May("ambient", Bool), May("visible", Bool)]));
const DAMAGE_SOURCE: C = Rec(&[
    Or("tags", List(&Rec(&[Must("id", Set("damage_type")), Must("expected", Bool)])), D::Nothing),
    May("direct_entity", ENTITY),
    May("source_entity", ENTITY),
    May("is_direct", Bool),
]);
const DAMAGE: C = Rec(&[numbers("dealt"), numbers("taken"), May("source_entity", ENTITY), May("blocked", Bool), May("type", DAMAGE_SOURCE)]);

/// `EntitySubPredicates`.
fn part(name: &str) -> &'static C {
    match name {
        "entity_type" => &Set("entity_type"),
        "location" | "stepping_on" | "movement_affected_by" => &LOCATION,
        "distance" => &DISTANCE,
        "movement" => const { &Rec(&[numbers("x"), numbers("y"), numbers("z"), numbers("speed"), numbers("horizontal_speed"), numbers("vertical_speed"), numbers("fall_distance")]) },
        "effects" => &EFFECTS,
        "nbt" => &C::Own(items::nbt_like),
        "flags" => &Rec(&[
            May("is_on_ground", Bool),
            May("is_on_fire", Bool),
            May("is_sneaking", Bool),
            May("is_sprinting", Bool),
            May("is_swimming", Bool),
            May("is_flying", Bool),
            May("is_baby", Bool),
            May("is_in_water", Bool),
            May("is_fall_flying", Bool),
        ]),
        "equipment" => &Rec(&[
            May("head", ITEM_TEST),
            May("chest", ITEM_TEST),
            May("legs", ITEM_TEST),
            May("feet", ITEM_TEST),
            May("body", ITEM_TEST),
            May("saddle", ITEM_TEST),
            May("mainhand", ITEM_TEST),
            May("offhand", ITEM_TEST),
        ]),
        "periodic_tick" => &Positive,
        "vehicle" | "passenger" | "targeted_entity" => &ENTITY,
        "team" => &Str,
        "slots" => &Map(&SLOT_RANGE, &ITEM_TEST),
        "components" => &C::Own(items::exact),
        "predicates" => &C::Own(items::predicates),
        "entity_tags" => &Rec(&[May("any_of", List(&Str)), May("all_of", List(&Str)), May("none_of", List(&Str))]),
        "type_specific/lightning" => const { &Rec(&[ints("blocks_set_on_fire"), May("entity_struck", ENTITY)]) },
        "type_specific/fishing_hook" => &Rec(&[May("in_open_water", Bool)]),
        "type_specific/player" => &PLAYER,
        "type_specific/cube_mob" => const { &Rec(&[ints("size")]) },
        "type_specific/raider" => &Rec(&[Or("has_raid", Bool, D::Bool(false)), Or("is_captain", Bool, D::Bool(false))]),
        _ => &Rec(&[May("sheared", Bool)]),
    }
}

const PLAYER: C = Rec(&[
    ints("level"),
    Or("food", Rec(&[ints("level"), numbers("saturation")]), D::Empty),
    Or("gamemode", List(&Enum(&["survival", "creative", "adventure", "spectator"])), D::Nothing),
    Or("stats", List(&STAT), D::Nothing),
    Or("recipes", Map(&Id, &Bool), D::Empty),
    Or("advancements", Map(&Id, &C::Either(&Bool, &Map(&Str, &Bool))), D::Empty),
    May("looking_at", ENTITY),
    May("input", Rec(&[May("forward", Bool), May("backward", Bool), May("left", Bool), May("right", Bool), May("jump", Bool), May("sneak", Bool), May("sprint", Bool)])),
]);

/// `PlayerPredicate.StatMatcher`: a kind of statistic, of which thing.
const VALUE: F = ints("value");
const STAT: C = By("type", &Named("stat_type"), |kind| match kind {
    "mined" => &[Must("stat", Named("block")), VALUE],
    "custom" => &[Must("stat", Named("custom_stat")), VALUE],
    "killed" | "killed_by" => &[Must("stat", Named("entity_type")), VALUE],
    _ => &[Must("stat", Named("item")), VALUE],
});
