//! What the files of the world generation have to look like (`RegistryDataLoader`): every field, and
//! what its numbers may be. The generator's own code (`world::worldgen`) builds on that: it
//! reads what was let through here.

use super::codec::{self, C, C::*, F, F::*, Read, also, either, elements, field, in_turn, list_of, not, read, read_fields};
use super::component_format::{FLOATS, POS, STATE};
use super::entry_format::ANY;
use super::env_format::{self, COUNT, doubles_within, some_weight, within};
use super::predicate::show;
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};

/// The format of a registry's entries (`DIRECT_CODEC`).
pub fn of(registry: &str) -> Option<&'static C> {
    Some(match registry {
        "dimension" => &C::Own(level_stem),
        "worldgen/block_state_provider" => &A_PROVIDER,
        "worldgen/carver" => &A_CARVER,
        "worldgen/density_function" => &A_DENSITY,
        "worldgen/feature" => &A_FEATURE,
        "worldgen/flat_level_generator_preset" => &Rec(&[Must("display", Named("item")), Must("settings", FLAT)]),
        "worldgen/material_condition" => &A_CONDITION,
        "worldgen/material_rule" => &A_RULE,
        "worldgen/multi_noise_biome_source_parameter_list" => &PRESET,
        "worldgen/noise" => &NOISE,
        "worldgen/noise_settings" => &SETTINGS,
        "worldgen/placed_feature" => &A_PLACED,
        "worldgen/processor_list" => &PROCESSOR_LIST,
        "worldgen/structure" => &C::Own(structure),
        "worldgen/structure_set" => &STRUCTURE_SET,
        "worldgen/template_pool" => &POOL,
        "worldgen/world_preset" => &Rec(&[Must(
            "dimensions",
            Then(&Map(&Id, &C::Own(level_stem)), |t| match t.as_compound().is_some_and(|c| c.get("minecraft:overworld").is_some()) {
                true => Read::ok(t),
                false => Read::fail("Missing overworld dimension"),
            }),
        )]),
        _ => return None,
    })
}

/// The kinds of things in the files of the world generation (vanilla's registries of them; those
/// of features: `worldgen::feature::has_type`).
pub(super) fn kinds(registry: &str) -> &'static [&'static str] {
    match registry {
        "block_predicate_type" => &[
            "all_of", "any_of", "below_heightmap", "has_sturdy_face", "height_range", "inside_world_bounds", "matching_biomes",
            "matching_block_tag", "matching_blocks", "matching_fluids", "not", "replaceable", "solid", "true", "unobstructed",
            "volume_match", "would_survive",
        ],
        "height_provider_type" => &["biased_to_bottom", "constant", "trapezoid", "uniform", "very_biased_to_bottom", "weighted_list"],
        "pos_rule_test" => &["always_true", "axis_aligned_linear_pos", "linear_pos"],
        "rule_test_type" => &[
            "all_of", "always_true", "any_of", "block_match", "blockstate_match", "height_match", "not", "random_block_match",
            "random_blockstate_match", "tag_match",
        ],
        "worldgen/biome_source" => &["checkerboard", "fixed", "multi_noise", "the_end"],
        "worldgen/block_state_provider_type" => &[
            "copy_properties", "dual_noise", "noise", "noise_threshold", "random_block", "randomized_int", "rotated",
            "rule_based", "simple", "weighted",
        ],
        "worldgen/carver_type" => &["canyon", "cave"],
        "worldgen/chunk_generator" => &["debug", "flat", "noise"],
        "worldgen/density_function_type" => &[
            "abs", "add", "beardifier", "blend_alpha", "blend_density", "blend_offset", "cache", "ceil", "clamp", "constant",
            "cube", "distance_to_point", "div", "domain_warp", "end_outer_islands", "find_top_surface", "floor", "gradient",
            "half_negative", "interval_select", "lerp", "log", "max", "min", "mul", "negate", "noise", "old_blended_noise", "pow",
            "quarter_negative", "range_choice", "reciprocal", "round", "shift", "shift_a", "shift_b", "sign", "slice", "spline",
            "sqrt", "square", "squeeze", "sub", "truncate", "upscale",
        ],
        "worldgen/feature_size_type" => &["three_layers_feature_size", "two_layers_feature_size"],
        "worldgen/foliage_placer_type" => &[
            "acacia_foliage_placer", "blob_foliage_placer", "bush_foliage_placer", "cherry_foliage_placer",
            "dark_oak_foliage_placer", "fancy_foliage_placer", "jungle_foliage_placer", "mega_pine_foliage_placer",
            "pine_foliage_placer", "poplar_foliage_placer", "random_spread_foliage_placer", "spruce_foliage_placer",
        ],
        "worldgen/material_condition_type" => &[
            "above_preliminary_surface", "biome", "hole", "noise_threshold", "not", "steep", "stone_depth", "temperature",
            "vertical_gradient", "water", "y_above",
        ],
        "worldgen/material_rule_type" => &["bandlands", "block", "condition", "ore_vein", "sequence"],
        "worldgen/placement_modifier_type" => &[
            "biome", "block_predicate_filter", "count", "count_on_every_layer", "cuboid", "environment_scan", "fixed_placement",
            "height_range", "heightmap", "in_square", "noise_based_count", "noise_threshold_count", "offset", "random_chance",
            "randomly_selected", "rarity_filter", "surface_relative_threshold_filter", "surface_water_depth_filter",
        ],
        "worldgen/pool_alias_binding" => &["direct", "random", "random_group"],
        "worldgen/root_placer_type" => &["mangrove_root_placer"],
        "worldgen/structure_placement" => &["concentric_rings", "dimension_origin", "random_spread"],
        "worldgen/structure_pool_element" => &[
            "empty_pool_element", "feature_pool_element", "legacy_single_pool_element", "list_pool_element",
            "single_pool_element",
        ],
        "worldgen/structure_processor" => &[
            "blackstone_replace", "block_age", "block_ignore", "block_rot", "capped", "gravity", "jigsaw_replacement",
            "lava_submerged_block", "nop", "protected_blocks", "rule",
        ],
        "worldgen/structure_type" => &[
            "buried_treasure", "desert_pyramid", "end_city", "fortress", "igloo", "jigsaw", "jungle_temple", "mineshaft",
            "nether_fossil", "ocean_monument", "ocean_ruin", "ruined_portal", "shipwreck", "stronghold", "swamp_hut",
            "woodland_mansion",
        ],
        "worldgen/tree_decorator_type" => &[
            "alter_ground", "attached_to_leaves", "attached_to_logs", "beehive", "cocoa", "creaking_heart", "leave_vine",
            "pale_moss", "place_on_ground", "shelf_mushroom", "trunk_vine",
        ],
        "worldgen/trunk_placer_type" => &[
            "bending_trunk_placer", "cherry_trunk_placer", "dark_oak_trunk_placer", "fancy_trunk_placer", "forking_trunk_placer",
            "giant_trunk_placer", "mega_jungle_trunk_placer", "poplar_trunk_placer", "straight_trunk_placer",
            "upwards_branching_trunk_placer",
        ],
        _ => &[],
    }
}

// ---------- numbers ----------

/// `IntProviders.codec(lo, hi)`.
macro_rules! count {
    ($lo:expr, $hi:expr) => {
        Then(&COUNT, |t| within(t, $lo, $hi))
    };
}

/// `FloatProviders.codec(lo, hi)`.
macro_rules! floats {
    ($lo:expr, $hi:expr) => {
        Then(&FLOATS, |t| floats_within(t, $lo, $hi))
    };
}

/// `Codec.doubleRange(lo, hi)`.
macro_rules! doubles {
    ($lo:expr, $hi:expr) => {
        C::Own(|t| doubles_within(t, $lo, $hi))
    };
}

/// `WeightedList.codec` and `nonEmptyCodec`.
macro_rules! weighted {
    ($of:expr) => {
        List(&Rec(&[Must("data", $of), Must("weight", NotNegative)]))
    };
}
macro_rules! some_weighted {
    ($of:expr) => {
        Then(&weighted!($of), some_weight)
    };
}

const POSITIVE_COUNT: C = count!(1, i32::MAX as i64);
const COUNT_FROM_0: C = count!(0, i32::MAX as i64);
/// `Codec.floatRange(0, 1)`, a chance.
const CHANCE: C = FloatOf(0.0, 1.0);
const CHANCE_64: C = doubles!(0.0, 1.0);
const LAYER: C = doubles!(0.01, 50.0);
const SCALE: C = doubles!(0.001, 1000.0);
const BLOCKS: C = Set("block");

/// What a `FloatProvider` can give at least and at most.
fn float_range(t: &Tag) -> (f32, f32) {
    let Some(c) = t.as_compound() else { return (t.as_f64().unwrap_or(0.0) as f32, t.as_f64().unwrap_or(0.0) as f32) };
    let get = |k: &str| c.float(k).unwrap_or(0.0) as f32;
    match c.str("type").unwrap_or_default().trim_start_matches("minecraft:") {
        "uniform" => (get("min_inclusive"), get("max_exclusive")),
        _ => (get("min"), get("max")),
    }
}

pub(super) fn floats_within(t: Tag, lo: f32, hi: f32) -> Read {
    let (a, b) = float_range(&t);
    let jf = |v: f32| java_float(v as f64, true);
    if a < lo {
        Read::fail(format!("Value provider too low: {} [{}-{}]", jf(lo), jf(a), jf(b)))
    } else if b > hi {
        Read::fail(format!("Value provider too high: {} [{}-{}]", jf(hi), jf(a), jf(b)))
    } else {
        Read::ok(t)
    }
}

/// `ExtraCodecs.intervalCodec`: one value for both ends, a list of the two or an object. `wrong` says what
/// is the matter with two ends that are the wrong way round.
fn interval(of: &C, min: &'static str, max: &'static str, t: &Tag, wrong: fn(f64, f64) -> String) -> Read {
    let two = |a: Tag, b: Tag| Read::ok(list_of(vec![a, b]));
    let turned = |t: Tag| match ends(&t) {
        (a, b) if a > b => Read::fail(wrong(a, b)),
        _ => Read::ok(t),
    };
    either(read(of, t).then(|v| two(v.clone(), v)), || {
        let list = match elements(t) {
            None => not("a list", t),
            Some(l) => {
                let (mut all, mut err) = (Vec::new(), None);
                for r in l.iter().map(|e| read(of, e)) {
                    also(&mut err, r.err);
                    all.extend(r.val);
                }
                // (`Util.fixedSize`: of more than two the first two are taken.)
                Read { val: Some(all), err }.then(|mut all| {
                    let err = (all.len() != 2).then(|| "Input is not a list of 2 elements".to_string());
                    all.truncate(2);
                    Read { val: Some(all).filter(|l| l.len() == 2).map(list_of), err }
                })
            }
        };
        either(list.then(turned), || match t {
            Tag::Compound(c) => {
                let (low, high) = (field(min, of, c), field(max, of, c));
                let mut err = low.err;
                also(&mut err, high.err);
                Read { val: low.val.zip(high.val).map(|(a, b)| list_of(vec![a, b])), err }.then(turned)
            }
            _ => not("a map", t),
        })
    })
}

/// The ends of an `interval` that was read.
fn ends(t: &Tag) -> (f64, f64) {
    let l = elements(t).unwrap_or_default();
    let get = |i: usize| l.get(i).and_then(Tag::as_f64).unwrap_or(0.0);
    (get(0), get(1))
}

/// `InclusiveRange.codec`.
fn inclusive(of: &C, t: &Tag) -> Read {
    interval(of, "min_inclusive", "max_inclusive", t, |_, _| "min_inclusive must be less than or equal to max_inclusive".into())
}

/// `Climate.Parameter.CODEC`.
const PARAMETER: C = C::Own(|t| {
    interval(&FloatOf(-2.0, 2.0), "min", "max", t, |a, b| format!("Cannon construct interval, min > max ({} > {})", java_float(a, true), java_float(b, true)))
});

/// `Climate.ParameterPoint.CODEC`.
const POINT: C = Rec(&[
    Must("temperature", PARAMETER),
    Must("humidity", PARAMETER),
    Must("continentalness", PARAMETER),
    Must("erosion", PARAMETER),
    Must("depth", PARAMETER),
    Must("weirdness", PARAMETER),
    Must("offset", CHANCE),
]);

// ---------- places ----------

/// `VerticalAnchor.CODEC`.
fn anchor(t: &Tag) -> Read {
    let Tag::Compound(c) = t else { return not("a map", t) };
    let mut fields = c.0.iter();
    let (Some((kind, at)), None) = (fields.next(), fields.next()) else {
        return Read::fail(format!("Expected one field, got {} in {}", c.0.len(), show(t)));
    };
    read(&Enum(&["absolute", "above_bottom", "below_top", "relative_to_sea_level"]), &Tag::String(kind.to_string()))
        .then(|_| read(&IntOf(-2032, 2031), at))
        .then(|_| Read::ok(t.clone()))
}

const ANCHOR: C = C::Own(anchor);

/// `HeightProvider.CODEC`.
const HEIGHT: C = C::Own(|t| {
    let kinds = By("type", &Named("height_provider_type"), |kind| match kind {
        "constant" => &[Must("value", ANCHOR)],
        "weighted_list" => &[Must("distribution", some_weighted!(HEIGHT))],
        "trapezoid" => &[Must("min_inclusive", ANCHOR), Must("max_inclusive", ANCHOR), May("plateau", Int)],
        "uniform" => &[Must("min_inclusive", ANCHOR), Must("max_inclusive", ANCHOR)],
        _ => &[Must("min_inclusive", ANCHOR), Must("max_inclusive", ANCHOR), May("inner", IntOf(1, i32::MAX))],
    });
    either(anchor(t), || read(&kinds, t))
});

/// `Heightmap.Types.CODEC`.
const HEIGHTMAP: C = Enum(&["WORLD_SURFACE_WG", "WORLD_SURFACE", "OCEAN_FLOOR_WG", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"]);
const DIRECTION: C = Enum(&["down", "up", "north", "south", "west", "east"]);
const UP_OR_DOWN: C = Then(&DIRECTION, |t| match t.as_str() {
    Some("up" | "down") => Read::ok(t),
    _ => Read::fail("Expected a vertical direction"),
});
const AXIS: C = Enum(&["x", "y", "z"]);
const CAVE_SURFACE: C = Enum(&["ceiling", "floor"]);

/// `Vec3i.offsetCodec(16)`.
const NEAR: C = Then(&POS, |t| {
    let l: Vec<i64> = elements(&t).unwrap_or_default().iter().filter_map(Tag::as_i64).collect();
    if l.iter().all(|v| v.abs() <= 16) {
        return Read::ok(t);
    }
    Read::fail(format!("Position out of range, expected at most 16: Vec3i{{x={}, y={}, z={}}}", l[0], l[1], l[2]))
});

// ---------- blocks ----------

/// `BlockState.CODEC`: a block, or one with its properties. (Properties that cannot be read count
/// for nothing: it is the block's usual state then.)
pub(super) const BLOCK_STATE: C = C::Own(|t| if by_bedrock(t) { Read::ok(t.clone()) } else { either(read(&Named("block"), t), || full_state(t)) });

/// A block by what Bedrock calls it, as the files of its add-ons name one (`feature::addon`).
fn by_bedrock(t: &Tag) -> bool {
    t.as_compound().is_some_and(|c| c.str("flint:bedrock").is_some())
}
const A_BLOCK: C = C::Own(|t| if by_bedrock(t) { Read::ok(t.clone()) } else { read(&Named("block"), t) });

/// `BlockState.FULL_CODEC`.
fn full_state(t: &Tag) -> Read {
    read(&By("id", &Named("block"), |_| &[Lenient("properties", Unit)]), t)
}

/// `FluidState.CODEC`.
const FLUID_STATE: C = By("id", &Named("fluid"), |_| &[Lenient("properties", Unit)]);

const SOME_STATES: C = NonEmpty(&List(&BLOCK_STATE));

/// `NormalNoise.DIRECT_CODEC`.
const NOISE: C = Then(
    &Rec(&[
        May("base_amplitude", doubles!(1.0e-5f32 as f64, 1.0e6)),
        Must("base_octave", IntOf(-32, 32)),
        May("octave_count", IntOf(1, 32)),
        May(
            "normalize",
            C::Either(&Bool, &Then(&Str, |t| match t.as_str().unwrap_or_default() {
                "legacy" => Read::ok(t),
                kind => Read::fail(format!("Invalid normalization type: {kind}")),
            })),
        ),
        May("amplitude_modifiers", ListOf(&doubles!(0.0, 1.0e6), 0, 32)),
    ]),
    |t| {
        let c = t.as_compound();
        let modifiers = c.and_then(|c| elements(c.get("amplitude_modifiers")?)).map_or(0, |l| l.len());
        let octaves = c.and_then(|c| c.int("octave_count")).unwrap_or(1);
        if modifiers != 0 && modifiers as i64 != octaves {
            return Read::fail(format!("amplitude_modifiers had size {modifiers}, but octave_count was {octaves}"));
        }
        Read::ok(t)
    },
);

/// `BlockStateProvider.CODEC`.
pub(super) const PROVIDER: C = C::Own(|t| read(&Holder("worldgen/block_state_provider", &A_PROVIDER), t));

/// `BlockStateProvider.DIRECT_CODEC`: a block state or a kind of provider, but not something that is
/// both.
const A_PROVIDER: C = C::Own(|t| {
    let kinds = By("type", &Named("worldgen/block_state_provider_type"), |kind| match kind {
        "copy_properties" => &[Must("source", PROVIDER)],
        "dual_noise" => &[
            Must("variety", C::Own(|t| inclusive(&Int, t).then(|t| match ends(&t) {
                (a, b) if a < 1.0 => Read::fail(format!("Range limit too low, expected at least 1 [{a}-{b}]")),
                (a, b) if b > 64.0 => Read::fail(format!("Range limit too high, expected at most 64 [{a}-{b}]")),
                _ => Read::ok(t),
            }))),
            Must("slow_noise", NOISE),
            Must("slow_scale", PositiveF),
            All(BY_NOISE),
            Must("states", SOME_STATES),
        ],
        "noise" => &[All(BY_NOISE), Must("states", SOME_STATES)],
        "noise_threshold" => &[
            All(BY_NOISE),
            Must("threshold", FloatOf(-1.0, 1.0)),
            Must("high_chance", CHANCE),
            Must("default_state", BLOCK_STATE),
            Must("low_states", SOME_STATES),
            Must("high_states", SOME_STATES),
        ],
        "random_block" => &[Must("blocks", BLOCKS)],
        "randomized_int" => &[Must("source", PROVIDER), Must("property", Str), Must("values", COUNT)],
        "rotated" => &[Must("state", PROVIDER), May("direction", DIRECTION)],
        "rule_based" => &[May("fallback", PROVIDER), Must("rules", List(&Rec(&[Must("if_true", BLOCK_TEST), Must("then", PROVIDER)])))],
        "simple" => &[Must("state", BLOCK_STATE)],
        // weighted
        _ => &[Must("entries", some_weighted!(BLOCK_STATE))],
    });
    let (state, kind) = (full_state(t), read(&kinds, t));
    match (state.err.is_none(), kind.err.is_none()) {
        (true, true) => Read::fail(format!("Both alternatives read successfully, can not pick the correct one; first: {}; second: {}", show(t), show(t))),
        (true, false) => state,
        (false, true) => kind,
        // (`XorCodec` names the second first.)
        _ => Read::fail(format!("{}; {}", kind.err.unwrap_or_default(), state.err.unwrap_or_default())),
    }
});

const BY_NOISE: &[F] = &[Must("seed", Long), Must("noise", NOISE), Must("scale", PositiveF)];

/// `BlockPredicate.CODEC`.
pub(super) const BLOCK_TEST: C = C::Own(|t| {
    let kinds = By("type", &Named("block_predicate_type"), |kind| match kind {
        "all_of" | "any_of" => &[Must("predicates", List(&BLOCK_TEST))],
        "below_heightmap" => &[Must("heightmap", HEIGHTMAP)],
        "has_sturdy_face" => &[May("offset", NEAR), Must("direction", DIRECTION)],
        "height_range" => &[Must("min_inclusive", ANCHOR), Must("max_inclusive", ANCHOR)],
        "inside_world_bounds" | "replaceable" | "solid" => &[May("offset", NEAR)],
        "matching_biomes" => &[Must("biomes", Set("worldgen/biome"))],
        "matching_block_tag" => &[May("offset", NEAR), Must("tag", Id)],
        "matching_blocks" => &[May("offset", NEAR), Must("blocks", BLOCKS)],
        "matching_fluids" => &[May("offset", NEAR), Must("fluids", Set("fluid")), May("state", STATE)],
        "not" => &[Must("predicate", BLOCK_TEST)],
        "unobstructed" => &[May("offset", POS)],
        "volume_match" => &[F::Own(|c| {
            read_fields(&[Must("min", NEAR), Must("max", NEAR), Must("match", BLOCK_TEST)], c).then(|c| {
                let at = |k: &str| -> Vec<i64> { c.get(k).and_then(elements).unwrap_or_default().iter().filter_map(Tag::as_i64).collect() };
                match at("min").iter().zip(at("max")).all(|(a, b)| *a <= b) {
                    true => Read::ok(c),
                    false => Read::fail("min bound cannot be larger than max bound"),
                }
            })
        })],
        "would_survive" => &[May("offset", NEAR), Must("state", BLOCK_STATE)],
        // true
        _ => &[],
    });
    read(&kinds, t)
});

/// `RuleTest.CODEC`.
const RULE_TEST: C = C::Own(|t| {
    let kinds = By("predicate_type", &Named("rule_test_type"), |kind| match kind {
        "all_of" | "any_of" => &[Must("rules", List(&RULE_TEST))],
        "block_match" => &[Must("block", A_BLOCK)],
        "blockstate_match" => &[Must("block_state", BLOCK_STATE)],
        "height_match" => &[Must("min_inclusive", Int), Must("max_inclusive", Int)],
        "not" => &[Must("rule", RULE_TEST)],
        "random_block_match" => &[Must("block", A_BLOCK), Must("probability", Float)],
        "random_blockstate_match" => &[Must("block_state", BLOCK_STATE), Must("probability", Float)],
        "tag_match" => &[Must("tag", Id)],
        // always_true
        _ => &[],
    });
    read(&kinds, t)
});

const REPLACEMENT: C = Rec(&[Must("target", RULE_TEST), Must("state", BLOCK_STATE)]);

// ---------- the shape of the land ----------

const VALUE: C = FloatOf(-1.0e6, 1.0e6);
/// `DensityFunction.CODEC`.
const DENSITY: C = C::Own(|t| read(&Holder("worldgen/density_function", &A_DENSITY), t));
/// `DensityFunctions.DIRECT_CODEC`.
const A_DENSITY: C = C::Own(|t| {
    let kinds = By("type", &Named("worldgen/density_function_type"), |kind| match kind {
        "constant" => &[Must("value", VALUE)],
        "abs" | "square" | "cube" | "sqrt" | "half_negative" | "quarter_negative" | "reciprocal" | "negate" | "squeeze" | "log" | "sign" | "blend_density" | "cache" => {
            &[Must("input", DENSITY)]
        }
        "floor" | "round" | "ceil" | "truncate" => &[Must("input", DENSITY), May("multiple", DENSITY)],
        "add" | "sub" | "mul" | "div" | "min" | "max" => &[Must("left", DENSITY), Must("right", DENSITY)],
        "clamp" => &[F::Own(|c| {
            read_fields(&[Must("input", DENSITY), Must("min", VALUE), Must("max", VALUE)], c).then(|c| match (c.float("min"), c.float("max")) {
                (Some(a), Some(b)) if b < a => Read::fail(format!("min ({}) must be less than or equal to max ({})", java_float(a, true), java_float(b, true))),
                _ => Read::ok(c),
            })
        })],
        "distance_to_point" => &[Must("point", POS), Must("metric", Enum(&["euclidean", "euclidean_squared", "manhattan", "chebyshev"]))],
        "domain_warp" => &[F::Own(|c| {
            read_fields(&[Must("input", DENSITY), May("offset_x", DENSITY), May("offset_y", DENSITY), May("offset_z", DENSITY)], c).then(|c| {
                let moves = |k: &&str| c.get(k).is_some_and(|t| !nothing(t));
                match ["offset_x", "offset_y", "offset_z"].iter().any(moves) {
                    true => Read::ok(c),
                    false => Read::fail("At least one of offset_x, offset_y, or offset_z must be specified"),
                }
            })
        })],
        "find_top_surface" => &[Must("density", DENSITY), Must("upper_bound", DENSITY), Must("lower_bound", IntOf(-4064, 4062)), Must("cell_height", Positive)],
        "gradient" => &[F::Own(gradient)],
        "interval_select" => &[F::Own(interval_select)],
        "lerp" => &[Must("alpha", DENSITY), Must("first", DENSITY), Must("second", DENSITY)],
        "noise" => &[Must("noise", A_NOISE), Must("xz_scale", Double), Must("y_scale", Double), May("shift_x", DENSITY), May("shift_y", DENSITY), May("shift_z", DENSITY)],
        "old_blended_noise" => {
            &[Must("xz_scale", SCALE), Must("y_scale", SCALE), Must("xz_factor", SCALE), Must("y_factor", SCALE), Must("smear_scale_multiplier", doubles!(1.0, 8.0))]
        }
        "pow" => &[Must("base", DENSITY), Must("exponent", DENSITY)],
        "range_choice" => {
            &[Must("input", DENSITY), Must("min_inclusive", VALUE), Must("max_exclusive", VALUE), Must("when_in_range", DENSITY), Must("when_out_of_range", DENSITY)]
        }
        "shift" | "shift_a" | "shift_b" => &[Must("noise", A_NOISE)],
        "slice" => &[Must("axis", AXIS), Must("coordinate", Int), Must("input", DENSITY)],
        "spline" => &[Must("spline", SPLINE)],
        "upscale" => &[Must("input", DENSITY), Must("x", UPSCALE), Must("y", UPSCALE), Must("z", UPSCALE)],
        // beardifier, blend_alpha, blend_offset, end_outer_islands
        _ => &[],
    });
    either(read(&VALUE, t), || read(&kinds, t))
});

const A_NOISE: C = Holder("worldgen/noise", &NOISE);
const UPSCALE: C = Rec(&[
    Must("mode", Enum(&["nearest_neighbor", "interpolate_linear", "interpolate_cosine", "interpolate_cubic", "b_spline_cubic"])),
    Must("cell_size", IntIn(1, 64)),
]);

/// Whether a density function is the plain number 0.
fn nothing(t: &Tag) -> bool {
    let value = match t {
        Tag::Compound(c) if c.str("type").is_some_and(|k| k.trim_start_matches("minecraft:") == "constant") => c.float("value"),
        t => t.as_f64(),
    };
    value.is_some_and(|v| v == 0.0 && v.is_sign_positive())
}

/// `GradientFunction.CODEC`.
fn gradient(c: &Compound) -> Read<Compound> {
    const COORDINATE: C = C::Either(&Int, &ANCHOR);
    const FIELDS: &[F] = &[
        Must("axis", AXIS),
        May("tiling", Enum(&["clamp_to_edge", "repeat", "mirrored_repeat"])),
        Must("from_coordinate", COORDINATE),
        Must("to_coordinate", COORDINATE),
        Must("from_value", VALUE),
        Must("to_value", VALUE),
    ];
    read_fields(FIELDS, c).then(|c| {
        let (from, to) = (c.get("from_coordinate"), c.get("to_coordinate"));
        let by_anchor = [from, to].iter().flatten().any(|t| t.as_compound().is_some());
        match c.str("axis") {
            _ if from == to => Read::fail("from_coordinate cannot be equal to to_coordinate"),
            Some(axis) if axis != "y" && by_anchor => Read::fail(format!("Cannot use vertical anchor for {axis} axis")),
            _ => Read::ok(c),
        }
    })
}

/// `IntervalSelectFunction.CODEC`.
fn interval_select(c: &Compound) -> Read<Compound> {
    read_fields(&[Must("input", DENSITY), Must("thresholds", List(&VALUE)), Must("functions", ListOf(&DENSITY, 2, i32::MAX as usize))], c).then(|c| {
        let list = |k: &str| c.get(k).and_then(elements).unwrap_or_default().to_vec();
        let (thresholds, functions) = (list("thresholds"), list("functions").len());
        if thresholds.len() + 1 != functions {
            return Read::fail(format!("Expected {} thresholds for {functions} functions, but got {}", functions - 1, thresholds.len()));
        }
        match thresholds.windows(2).all(|w| w[0].as_f64() <= w[1].as_f64()) {
            true => Read::ok(c),
            false => Read::fail("Threshold values must be ordered from smallest to largest"),
        }
    })
}

/// `CubicSpline.codec`.
const SPLINE: C = C::Own(|t| {
    let points = Rec(&[
        Must("coordinate", DENSITY),
        Must("points", NonEmpty(&List(&Rec(&[Must("location", Float), Must("value", SPLINE), Must("derivative", Float)])))),
    ]);
    either(read(&Float, t), || read(&points, t))
});

/// `NoiseGeneratorSettings.DIRECT_CODEC`.
const SETTINGS: C = Rec(&[
    Must(
        "noise",
        Then(&Rec(&[Must("min_y", IntOf(-2032, 2031)), Must("height", IntOf(0, 4064))]), |t| {
            let get = |k: &str| t.as_compound().and_then(|c| c.int(k)).unwrap_or(0);
            let (min_y, height) = (get("min_y"), get("height"));
            let wrong = [
                (min_y + height > 2032, "min_y + height cannot be higher than: 2032"),
                (height % 16 != 0, "height has to be a multiple of 16"),
                (min_y % 16 != 0, "min_y has to be a multiple of 16"),
            ];
            match wrong.into_iter().find(|w| w.0) {
                Some((_, why)) => Read::fail(why),
                None => Read::ok(t),
            }
        }),
    ),
    Must("default_fluid", BLOCK_STATE),
    Must(
        "noise_router",
        Rec(&[
            Must("temperature", DENSITY),
            Must("vegetation", DENSITY),
            Must("continents", DENSITY),
            Must("erosion", DENSITY),
            Must("depth", DENSITY),
            Must("ridges", DENSITY),
            Must("chunk_surface_level", DENSITY),
            Must("final_density", DENSITY),
        ]),
    ),
    Must("material_rule", RULE),
    Must("spawn_target", List(&Map(&Reg("worldgen/density_function"), &PARAMETER))),
    Must("sea_level", Int),
    Must("disable_mob_generation", Bool),
    May(
        "aquifers",
        Rec(&[
            Must("barrier", DENSITY),
            Must("fluid_level_floodedness", DENSITY),
            Must("fluid_level_spread", DENSITY),
            Must("lava", DENSITY),
            Must("exclusion", DENSITY),
            Must("surface_level", DENSITY),
        ]),
    ),
    Must("legacy_random_source", Bool),
    May("debug_functions", List(&Rec(&[Must("label", Str), Must("function", DENSITY)]))),
]);

/// `MaterialRule.CODEC`.
const RULE: C = C::Own(|t| read(&Holder("worldgen/material_rule", &A_RULE), t));
const A_RULE: C = By("type", &Named("worldgen/material_rule_type"), |kind| match kind {
    "block" => &[Must("result_state", BLOCK_STATE)],
    "condition" => &[Must("if_true", CONDITION), Must("then_run", RULE)],
    "ore_vein" => &[
        Must("ore_block", BLOCK_STATE),
        Must("raw_ore_block", BLOCK_STATE),
        Must("filler_block", BLOCK_STATE),
        Must("raw_ore_chance", CHANCE),
        Must("density", DENSITY),
        Must("richness", DENSITY),
        Must("filler_gap", DENSITY),
    ],
    "sequence" => &[Must("sequence", List(&RULE))],
    // bandlands
    _ => &[],
});

/// `MaterialCondition.CODEC`.
const CONDITION: C = C::Own(|t| read(&Holder("worldgen/material_condition", &A_CONDITION), t));
const A_CONDITION: C = By("type", &Named("worldgen/material_condition_type"), |kind| match kind {
    "biome" => &[Must("biome_is", Set("worldgen/biome"))],
    "noise_threshold" => &[Must("noise", Reg("worldgen/noise")), Must("min_threshold", Double), Must("max_threshold", Double), May("is_3d", Bool)],
    "not" => &[Must("invert", CONDITION)],
    "stone_depth" => &[Must("offset", Int), Must("add_surface_depth", Bool), Must("secondary_depth_range", Int), Must("surface_type", CAVE_SURFACE)],
    "vertical_gradient" => &[Must("random_name", Id), Must("true_at_and_below", ANCHOR), Must("false_at_and_above", ANCHOR)],
    "water" => &[Must("offset", Int), Must("surface_depth_multiplier", IntOf(-20, 20)), Must("add_stone_depth", Bool)],
    "y_above" => &[Must("anchor", ANCHOR), Must("surface_depth_multiplier", IntOf(-20, 20)), Must("add_stone_depth", Bool)],
    // above_preliminary_surface, hole, steep, temperature
    _ => &[],
});

/// `WorldCarver.DIRECT_CODEC`.
pub(super) const A_CARVER: C = By("type", &Named("worldgen/carver_type"), |kind| match kind {
    "canyon" => &[
        Must("probability", CHANCE),
        Must("y", HEIGHT),
        Must("vertical_rotation", FLOATS),
        Must(
            "shape",
            Rec(&[
                Must("distance_factor", FLOATS),
                Must("thickness", FLOATS),
                Must("width_smoothness", Positive),
                Must("horizontal_radius_factor", FLOATS),
                Must("vertical_radius_default_factor", Float),
                Must("vertical_radius_center_factor", Float),
                Must("y_scale", FLOATS),
            ]),
        ),
    ],
    // cave
    _ => &[
        Must("probability", CHANCE),
        Must("y", HEIGHT),
        Must("count", COUNT_FROM_0),
        Must("thickness", floats!(0.0, f32::INFINITY)),
        May("weird_thickness_bias", Bool),
        Must("room_vertical_radius_multiplier", FLOATS),
        Must("horizontal_radius_multiplier", FLOATS),
        Must("vertical_radius_multiplier", FLOATS),
        May("start_vertical_radius_multiplier", FLOATS),
        Must("floor_level", floats!(-1.0, 1.0)),
    ],
});

// ---------- features ----------

/// `PlacedFeature.CODEC`.
const PLACED: C = C::Own(|t| read(&Holder("worldgen/placed_feature", &A_PLACED), t));
/// `PlacedFeature.LIST_CODEC` with something in it.
const SOME_PLACED: C = NonEmpty(&SetOf("worldgen/placed_feature", &PLACED));
/// `PlacedFeature.DIRECT_CODEC`.
pub(super) const A_PLACED: C = Rec(&[Must("feature", Holder("worldgen/feature", &A_FEATURE)), Must("placement", List(&PLACEMENT))]);

/// `PlacementModifier.CODEC`.
const PLACEMENT: C = C::Own(|t| {
    let kinds = By("type", &Named("worldgen/placement_modifier_type"), |kind| match kind {
        "block_predicate_filter" => &[Must("predicate", BLOCK_TEST)],
        "count" => &[Must("count", count!(0, 4096))],
        "count_on_every_layer" => &[Must("count", count!(0, 256))],
        "cuboid" => &[Must("xz_size", count!(1, 16)), Must("y_size", count!(1, 16)), May("include_edges", Bool), May("include_interior", Bool)],
        "environment_scan" => {
            &[Must("direction_of_search", UP_OR_DOWN), Must("target_condition", BLOCK_TEST), May("allowed_search_condition", BLOCK_TEST), Must("max_steps", IntOf(1, 32))]
        }
        "fixed_placement" => &[Must("positions", NonEmpty(&List(&POS)))],
        "height_range" => &[Must("height", HEIGHT)],
        "heightmap" => &[Must("heightmap", HEIGHTMAP)],
        "noise_based_count" => &[Must("noise_to_count_ratio", Int), Must("noise_factor", Double), May("noise_offset", Double)],
        "noise_threshold_count" => &[Must("noise_level", Double), Must("below_noise", Int), Must("above_noise", Int)],
        "offset" => &[Must("x", count!(-16, 16)), Must("y", count!(-16, 16)), Must("z", count!(-16, 16))],
        "random_chance" => &[Must("chance", CHANCE)],
        "randomly_selected" => &[Must("placements", NonEmpty(&List(&PLACEMENT)))],
        "rarity_filter" => &[Must("chance", Positive)],
        "surface_relative_threshold_filter" => &[Must("heightmap", HEIGHTMAP), May("min_inclusive", Int), May("max_inclusive", Int)],
        "surface_water_depth_filter" => &[Must("max_water_depth", Int)],
        // biome, in_square
        _ => &[],
    });
    read(&kinds, t)
});

const PROCESSORS: C = Holder("worldgen/processor_list", &PROCESSOR_LIST);
const PATCH: &[F] = &[
    Must("replaceable", BLOCKS),
    Must("ground_state", PROVIDER),
    Must("vegetation_feature", PLACED),
    Must("surface", CAVE_SURFACE),
    Must("depth", count!(1, 128)),
    Must("extra_bottom_block_chance", CHANCE),
    Must("vertical_range", IntOf(1, 256)),
    Must("vegetation_chance", CHANCE),
    Must("xz_radius", COUNT),
    Must("extra_edge_column_chance", CHANCE),
];

/// `Feature.DIRECT_CODEC`.
const A_FEATURE: C = By("type", &Named("worldgen/feature_type"), |kind| match kind {
    "bamboo" => &[Must("probability", CHANCE)],
    "block_blob" => &[Must("state", BLOCK_STATE), Must("can_place_on", BLOCK_TEST)],
    "block_column" => &[
        Must("layers", List(&Rec(&[Must("height", COUNT_FROM_0), Must("provider", PROVIDER)]))),
        Must("direction", DIRECTION),
        Must("allowed_placement", BLOCK_TEST),
        Must("prioritize_tip", Bool),
    ],
    "block_pile" => &[Must("state_provider", PROVIDER)],
    "coral_claw" | "coral_tree" => &[Must("feature", PLACED)],
    "crevasse" => &[
        Must("max_width", IntIn(2, 8)),
        Must("max_length", IntIn(4, 16)),
        Must("min_footprint", IntIn(1, 32)),
        Must("cursor_surface_search_range", Positive),
        Must("column_surface_search_range", Positive),
        Must("twistiness", FloatIn(0.0, 16.0)),
        Must("tapering", FloatIn(0.0, 1.0)),
        Must("turn_factor", FloatIn(0.0, 1.0)),
        Must("carve_depth", POSITIVE_COUNT),
        Must("fill_depth", POSITIVE_COUNT),
        Must("surface_block", PROVIDER),
        Must("fill_block", PROVIDER),
        Must("carvable_blocks", BLOCK_TEST),
        Must("acceptable_barrier", BLOCK_TEST),
    ],
    "delta_feature" => &[Must("contents", BLOCK_STATE), Must("rim", BLOCK_STATE), Must("size", count!(0, 16)), Must("rim_size", count!(0, 16))],
    "disk" => &[Must("state_provider", PROVIDER), Must("target", BLOCK_TEST), Must("radius", count!(0, 8)), Must("half_height", IntOf(0, 4))],
    "end_gateway" => &[May("exit", POS), Must("exact", Bool)],
    "end_podium" => &[May("active", Bool)],
    "end_spike" => &[
        Must("spikes", List(&Rec(&[May("centerX", Int), May("centerZ", Int), May("radius", Int), May("height", Int), May("guarded", Bool)]))),
        May("crystal_invulnerable", Bool),
        May("crystal_beam_target", POS),
    ],
    "fallen_tree" => &[Must("trunk_provider", PROVIDER), Must("log_length", count!(0, 16)), Must("stump_decorators", List(&DECORATOR)), Must("log_decorators", List(&DECORATOR))],
    "fill_layer" => &[Must("height", IntOf(0, 4064)), Must("state", BLOCK_STATE)],
    "fossil" => &[F::Own(|c| {
        const FIELDS: &[F] = &[
            Must("fossil_structures", NonEmpty(&List(&Id))),
            Must("overlay_structures", NonEmpty(&List(&Id))),
            Must("fossil_processors", PROCESSORS),
            Must("overlay_processors", PROCESSORS),
            Must("max_empty_corners_allowed", IntOf(0, 7)),
        ];
        read_fields(FIELDS, c).then(|c| {
            let many = |k: &str| c.get(k).and_then(elements).map(|l| l.len());
            if many("fossil_structures") == many("overlay_structures") { Read::ok(c) } else { Read::fail("Fossil structure lists must be equal lengths") }
        })
    })],
    "geode" => &[
        Must(
            "blocks",
            Rec(&[
                Must("filling_provider", PROVIDER),
                Must("inner_layer_provider", PROVIDER),
                Must("alternate_inner_layer_provider", PROVIDER),
                Must("middle_layer_provider", PROVIDER),
                Must("outer_layer_provider", PROVIDER),
                Must("inner_placements", SOME_STATES),
                Must("cannot_replace", BLOCKS),
                Must("invalid_blocks", BLOCKS),
            ]),
        ),
        Must("layers", Rec(&[May("filling", LAYER), May("inner_layer", LAYER), May("middle_layer", LAYER), May("outer_layer", LAYER)])),
        Must("crack", Rec(&[May("generate_crack_chance", CHANCE_64), May("base_crack_size", doubles!(0.0, 5.0)), May("crack_point_offset", IntOf(0, 10))])),
        May("use_potential_placements_chance", CHANCE_64),
        May("use_alternate_layer0_chance", CHANCE_64),
        May("placements_require_layer0_alternate", Bool),
        May("outer_wall_distance", count!(1, 20)),
        May("distribution_points", count!(1, 20)),
        May("point_offset", count!(0, 10)),
        May("min_gen_offset", Int),
        May("max_gen_offset", Int),
        May("noise_multiplier", CHANCE_64),
        Must("invalid_blocks_threshold", Int),
    ],
    "huge_brown_mushroom" | "huge_red_mushroom" => {
        &[Must("cap_provider", PROVIDER), Must("stem_provider", PROVIDER), May("foliage_radius", Int), Must("can_place_on", BLOCK_TEST)]
    }
    "huge_fungus" => &[
        Must("valid_base_block", BLOCK_STATE),
        Must("stem_state", BLOCK_STATE),
        Must("hat_state", BLOCK_STATE),
        Must("decor_state", BLOCK_STATE),
        Must("replaceable_blocks", BLOCK_TEST),
        May("planted", Bool),
    ],
    "iceberg" => &[Must("state", BLOCK_STATE)],
    "lake" => &[
        Must("fluid", PROVIDER),
        Must("barrier", PROVIDER),
        Must("can_place_feature", BLOCK_TEST),
        Must("can_replace_with_air_or_fluid", BLOCK_TEST),
        Must("can_replace_with_barrier", BLOCK_TEST),
    ],
    "large_speleothem" => &[
        Must("base_block", BLOCK_STATE),
        Must("replaceable_blocks", BLOCKS),
        May("floor_to_ceiling_search_range", IntOf(1, 512)),
        Must("column_radius", count!(1, 16)),
        Must("height_scale", floats!(0.0, 20.0)),
        Must("max_column_radius_to_cave_height_ratio", FloatOf(0.1, 1.0)),
        Must("stalactite_bluntness", floats!(0.1, 10.0)),
        Must("stalagmite_bluntness", floats!(0.1, 10.0)),
        Must("wind_speed", floats!(0.0, 2.0)),
        Must("min_radius_for_wind", IntOf(0, 100)),
        Must("min_bluntness_for_wind", FloatOf(0.0, 5.0)),
    ],
    "multiface_growth" => &[
        Must(
            "block",
            Then(&Named("block"), |t| match t.as_str() {
                Some("minecraft:glow_lichen" | "minecraft:sculk_vein" | "minecraft:resin_clump") => Read::ok(t),
                _ => Read::fail("Growth block should be a multiface spreadeable block"),
            }),
        ),
        May("search_range", IntOf(1, 64)),
        May("can_place_on_floor", Bool),
        May("can_place_on_ceiling", Bool),
        May("can_place_on_wall", Bool),
        May("chance_of_spreading", CHANCE),
        Must("can_be_placed_on", BLOCKS),
    ],
    "netherrack_replace_blobs" => &[Must("target", BLOCK_STATE), Must("state", BLOCK_STATE), Must("radius", count!(0, 12))],
    "ore" | "scattered_ore" => &[Must("targets", List(&REPLACEMENT)), Must("size", IntOf(0, 64)), Must("discard_chance_on_air_exposure", CHANCE)],
    "overlay" | "sequence" | "simple_random_selector" => &[Must("features", SOME_PLACED)],
    "projected_random_patchy_square" => {
        &[Must("block", PROVIDER), Must("project_through", BLOCK_TEST), Must("size", count!(1, 16)), Must("max_projection_height", NotNegative)]
    }
    "random_boolean_selector" => &[Must("feature_true", PLACED), Must("feature_false", PLACED)],
    "random_neighbor_spread" => &[
        Must("block", PROVIDER),
        Must("accepted_neighbors", BLOCKS),
        Must("can_replace", BLOCK_TEST),
        Must("attempts", count!(1, 3000)),
        Must("xz_offset", count!(-16, 16)),
        Must("y_offset", count!(-16, 16)),
    ],
    "random_selector" => &[Must("features", List(&Rec(&[Must("feature", PLACED), Must("chance", CHANCE)]))), Must("default", PLACED)],
    "replace_single_block" => &[Must("targets", List(&REPLACEMENT))],
    "root_system" => &[
        Must("feature", PLACED),
        Must("required_vertical_space_for_tree", IntOf(1, 64)),
        Must("level_test_distance", IntOf(0, 16)),
        Must("max_level_deviation", IntOf(0, 64)),
        Must("root_radius", IntOf(1, 64)),
        Must("root_replaceable", BLOCKS),
        Must("root_state_provider", PROVIDER),
        Must("root_placement_attempts", IntOf(1, 256)),
        Must("root_column_max_height", IntOf(1, 4096)),
        Must("hanging_root_radius", IntOf(1, 64)),
        Must("hanging_roots_vertical_span", IntOf(1, 16)),
        Must("hanging_root_state_provider", PROVIDER),
        Must("hanging_root_placement_attempts", IntOf(1, 256)),
        Must("allowed_vertical_water_for_tree", IntOf(1, 64)),
        Must("allowed_tree_position", BLOCK_TEST),
    ],
    "sculk_patch" => &[
        Must("charge_count", IntOf(1, 32)),
        Must("amount_per_charge", IntOf(1, 500)),
        Must("spread_attempts", IntOf(1, 64)),
        Must("growth_rounds", IntOf(0, 8)),
        Must("spread_rounds", IntOf(0, 8)),
    ],
    "simple_block" => &[Must("to_place", PROVIDER), May("schedule_tick", Bool)],
    "single_block_pillar" => {
        &[Must("block", PROVIDER), May("can_replace", BLOCK_TEST), Must("direction", UP_OR_DOWN), May("chance_to_continue", CHANCE), May("cap_feature", PLACED)]
    }
    "speleothem_cluster" => &[
        Must("base_block", BLOCK_STATE),
        Must("pointed_block", BLOCK_STATE),
        Must("replaceable_blocks", BLOCKS),
        Must("floor_to_ceiling_search_range", IntOf(1, 512)),
        Must("height", count!(1, 128)),
        Must("radius", count!(1, 128)),
        Must("max_stalagmite_stalactite_height_diff", IntOf(0, 64)),
        Must("height_deviation", IntOf(1, 64)),
        Must("speleothem_block_layer_thickness", count!(0, 128)),
        Must("density", floats!(0.0, 2.0)),
        Must("wetness", floats!(0.0, 2.0)),
        Must("chance_of_speleothem_at_max_distance_from_center", CHANCE),
        Must("max_distance_from_edge_affecting_chance_of_speleothem", IntOf(1, 64)),
        Must("max_distance_from_center_affecting_height_bias", IntOf(1, 64)),
        May(
            "placement_options",
            Rec(&[
                Must("placement_mode", Enum(&["floor_and_ceiling", "floor_only", "ceiling_only"])),
                Must("base_block_transformer", Enum(&["none", "set_attached"])),
                Must("allow_water_placement", Bool),
            ]),
        ),
    ],
    "speleothem" => &[
        Must("base_block", BLOCK_STATE),
        Must("pointed_block", BLOCK_STATE),
        Must("replaceable_blocks", BLOCKS),
        May("chance_of_taller_generation", CHANCE),
        May("chance_of_directional_spread", CHANCE),
        May("chance_of_spread_radius2", CHANCE),
        May("chance_of_spread_radius3", CHANCE),
    ],
    "spike" => &[Must("state", BLOCK_STATE), Must("can_place_on", BLOCK_TEST), Must("can_replace", BLOCK_TEST)],
    "spring_feature" => &[Must("state", FLUID_STATE), May("requires_block_below", Bool), May("rock_count", Int), May("hole_count", Int), Must("valid_blocks", BLOCKS)],
    "stepped_column_cluster" => &[
        Must("block", PROVIDER),
        Must("continue_through", BLOCK_TEST),
        Must("can_replace", BLOCK_TEST),
        Must("cannot_place_on", BLOCKS),
        Must("cluster_reach", count!(0, 13)),
        Must("column_count", count!(1, 150)),
        Must("column_reach", count!(0, 3)),
        Must("height", count!(1, 10)),
    ],
    "template" => &[
        Must("templates", weighted!(Rec(&[Must("id", Id), May("rotations", List(&Enum(&["none", "clockwise_90", "180", "counterclockwise_90"])))]))),
        May("processors", PROCESSORS),
    ],
    "tree" => &[
        Must("trunk_provider", PROVIDER),
        Must("trunk_placer", TRUNK),
        Must("foliage_provider", PROVIDER),
        Must("foliage_placer", FOLIAGE),
        May("root_placer", ROOTS),
        Must("minimum_size", TREE_SIZE),
        Must("decorators", List(&DECORATOR)),
        Must("below_trunk_provider", PROVIDER),
    ],
    "underwater_magma" => {
        &[Must("floor_search_range", IntOf(0, 512)), Must("placement_radius_around_floor", IntOf(0, 64)), Must("placement_probability_per_valid_position", CHANCE)]
    }
    "vegetation_patch" | "waterlogged_vegetation_patch" => PATCH,
    "weighted_random_selector" => &[Must("features", weighted!(PLACED))],
    // blue_ice, bonus_chest, chorus_plant, end_island, end_platform, freeze_top_layer, monster_room,
    // no_op, vines, void_start_platform; and Flint's own (their code looks at what they hold)
    _ => &[],
});

// ---------- trees ----------

/// `TrunkPlacer.CODEC`.
const TRUNK: C = By("type", &Named("worldgen/trunk_placer_type"), |kind| match kind {
    "bending_trunk_placer" => &[All(TRUNK_PARTS), May("min_height_for_leaves", Positive), Must("bend_length", count!(1, 64))],
    "cherry_trunk_placer" => &[
        All(TRUNK_PARTS),
        Must("branch_count", count!(1, 3)),
        Must("branch_horizontal_length", count!(2, 16)),
        Must("branch_start_offset_from_top", C::Own(branch_start)),
        Must("branch_end_offset_from_top", count!(-16, 16)),
    ],
    "poplar_trunk_placer" => &[All(TRUNK_PARTS), Must("trunk_height_above_branches", count!(0, 8)), Must("branch_amount", count!(1, 4))],
    "straight_trunk_placer" => &[All(TRUNK_PARTS), May("trunk_width", POSITIVE_COUNT)],
    "upwards_branching_trunk_placer" => &[
        All(TRUNK_PARTS),
        Must("extra_branch_steps", POSITIVE_COUNT),
        Must("place_branch_per_log_probability", CHANCE),
        Must("extra_branch_length", COUNT_FROM_0),
        Must("can_grow_through", BLOCKS),
    ],
    _ => TRUNK_PARTS,
});
const TRUNK_PARTS: &[F] = &[Must("base_height", IntOf(0, 32)), Must("height_rand_a", IntOf(0, 24)), Must("height_rand_b", IntOf(0, 24))];

/// `CherryTrunkPlacer.BRANCH_START_CODEC`.
fn branch_start(t: &Tag) -> Read {
    read(&Rec(&[Must("min_inclusive", Int), Must("max_inclusive", Int)]), t).then(|t| {
        let get = |k: &str| t.as_compound().and_then(|c| c.int(k)).unwrap_or(0);
        let (a, b) = (get("min_inclusive"), get("max_inclusive"));
        if b < a {
            Read::fail(format!("Max must be at least min, min_inclusive: {a}, max_inclusive: {b}"))
        } else if b - a < 1 {
            Read::fail("Need at least 2 blocks variation for the branch starts to fit both branches")
        } else {
            within(t, -16, 0)
        }
    })
}

/// `FoliagePlacer.CODEC`.
const FOLIAGE: C = By("type", &Named("worldgen/foliage_placer_type"), |kind| match kind {
    "blob_foliage_placer" | "bush_foliage_placer" | "fancy_foliage_placer" | "jungle_foliage_placer" => &[All(FOLIAGE_PARTS), Must("height", IntOf(0, 16))],
    "cherry_foliage_placer" => &[
        All(FOLIAGE_PARTS),
        Must("height", count!(4, 16)),
        Must("wide_bottom_layer_hole_chance", CHANCE),
        Must("corner_hole_chance", CHANCE),
        Must("hanging_leaves_chance", CHANCE),
        Must("hanging_leaves_extension_chance", CHANCE),
    ],
    "mega_pine_foliage_placer" => &[All(FOLIAGE_PARTS), Must("crown_height", count!(0, 24))],
    "pine_foliage_placer" => &[All(FOLIAGE_PARTS), Must("height", count!(0, 24))],
    "poplar_foliage_placer" => &[All(FOLIAGE_PARTS), Must("height", count!(5, 16)), Must("side_hole_chance", CHANCE)],
    "random_spread_foliage_placer" => &[All(FOLIAGE_PARTS), Must("foliage_height", count!(1, 512)), Must("leaf_placement_attempts", IntOf(0, 256))],
    "spruce_foliage_placer" => &[All(FOLIAGE_PARTS), Must("trunk_height", count!(0, 24))],
    // acacia, dark oak
    _ => FOLIAGE_PARTS,
});
const FOLIAGE_PARTS: &[F] = &[Must("radius", count!(0, 16)), Must("offset", count!(0, 16))];

/// `RootPlacer.CODEC`.
const ROOTS: C = By("type", &Named("worldgen/root_placer_type"), |_| {
    &[
        Must("trunk_offset_y", COUNT),
        Must("root_provider", PROVIDER),
        May("above_root_placement", Rec(&[Must("above_root_provider", PROVIDER), Must("above_root_placement_chance", CHANCE)])),
        Must(
            "mangrove_root_placement",
            Rec(&[
                Must("can_grow_through", BLOCKS),
                Must("muddy_roots_in", BLOCKS),
                Must("muddy_roots_provider", PROVIDER),
                Must("max_root_width", IntOf(1, 12)),
                Must("max_root_length", IntOf(1, 64)),
                Must("random_skew_chance", CHANCE),
            ]),
        ),
    ]
});

/// `FeatureSize.CODEC`.
const TREE_SIZE: C = By("type", &Named("worldgen/feature_size_type"), |kind| match kind {
    "two_layers_feature_size" => &[May("limit", IntOf(0, 81)), May("lower_size", IntOf(0, 16)), May("upper_size", IntOf(0, 16)), May("min_clipped_height", IntOf(0, 80))],
    _ => &[
        May("limit", IntOf(0, 80)),
        May("upper_limit", IntOf(0, 80)),
        May("lower_size", IntOf(0, 16)),
        May("middle_size", IntOf(0, 16)),
        May("upper_size", IntOf(0, 16)),
        May("min_clipped_height", IntOf(0, 80)),
    ],
});

/// `TreeDecorator.CODEC`.
const DECORATOR: C = By("type", &Named("worldgen/tree_decorator_type"), |kind| match kind {
    "alter_ground" => &[Must("provider", PROVIDER)],
    "attached_to_leaves" => &[
        Must("probability", CHANCE),
        Must("exclusion_radius_xz", IntOf(0, 16)),
        Must("exclusion_radius_y", IntOf(0, 16)),
        Must("block_provider", PROVIDER),
        Must("required_empty_blocks", IntOf(1, 16)),
        Must("directions", NonEmpty(&List(&DIRECTION))),
    ],
    "attached_to_logs" => &[Must("probability", CHANCE), Must("block_provider", PROVIDER), Must("directions", NonEmpty(&List(&DIRECTION)))],
    "pale_moss" => &[Must("leaves_probability", CHANCE), Must("trunk_probability", CHANCE), Must("ground_probability", CHANCE)],
    "place_on_ground" => &[May("tries", Positive), May("radius", NotNegative), May("height", NotNegative), Must("block_state_provider", PROVIDER)],
    "trunk_vine" => &[],
    // beehive, cocoa, creaking_heart, leave_vine, shelf_mushroom
    _ => &[Must("probability", CHANCE)],
});

// ---------- structures ----------

/// `Structure.StructureSettings.CODEC`.
const STRUCTURE: &[F] = &[
    Must("biomes", Set("worldgen/biome")),
    Must(
        "spawn_overrides",
        Map(
            &Enum(&env_format::CATEGORIES),
            &Rec(&[Must("bounding_box", Enum(&["piece", "full"])), Must("spawns", List(&env_format::SPAWNER))]),
        ),
    ),
    Must(
        "step",
        Enum(&[
            "raw_generation",
            "lakes",
            "local_modifications",
            "underground_structures",
            "surface_structures",
            "strongholds",
            "underground_ores",
            "underground_decoration",
            "fluid_springs",
            "vegetal_decoration",
            "top_layer_modification",
        ]),
    ),
    May("terrain_adaptation", Enum(&["none", "bury", "beard_thin", "beard_box", "encapsulate"])),
];

/// `Structure.DIRECT_CODEC`.
fn structure(t: &Tag) -> Read {
    let kinds = By("type", &Named("worldgen/structure_type"), |kind| match kind {
        "jigsaw" => &[F::Own(jigsaw)],
        "mineshaft" => &[All(STRUCTURE), Must("mineshaft_type", Enum(&["normal", "mesa"]))],
        "nether_fossil" => &[All(STRUCTURE), Must("height", HEIGHT)],
        "ocean_ruin" => &[All(STRUCTURE), Must("biome_temp", Enum(&["warm", "cold"])), Must("large_probability", CHANCE), Must("cluster_probability", CHANCE)],
        "ruined_portal" => &[
            All(STRUCTURE),
            Must(
                "setups",
                NonEmpty(&List(&Rec(&[
                    Must("placement", Enum(&["on_land_surface", "partly_buried", "on_ocean_floor", "in_mountain", "underground", "in_nether"])),
                    Must("air_pocket_probability", CHANCE),
                    Must("mossiness", CHANCE),
                    Must("overgrown", Bool),
                    Must("vines", Bool),
                    Must("can_be_cold", Bool),
                    Must("replace_with_blackstone", Bool),
                    Must("weight", PositiveF),
                ]))),
            ),
        ],
        "shipwreck" => &[All(STRUCTURE), Must("is_beached", Bool)],
        _ => STRUCTURE,
    });
    read(&kinds, t)
}

const TEMPLATE_POOL: C = Holder("worldgen/template_pool", &POOL);

/// `JigsawStructure.CODEC`.
fn jigsaw(c: &Compound) -> Read<Compound> {
    /// (The least, the most of each way.)
    const WIDE: C = IntOf(1, 128);
    const PADDING: C = C::Either(&NotNegative, &Rec(&[LENIENT_BOTTOM, LENIENT_TOP]));
    const LENIENT_BOTTOM: F = Lenient("bottom", NotNegative);
    const LENIENT_TOP: F = Lenient("top", NotNegative);
    const FIELDS: &[F] = &[
        All(STRUCTURE),
        Must("start_pool", TEMPLATE_POOL),
        May("start_jigsaw_name", Id),
        Must("size", IntOf(0, 20)),
        Must("start_height", HEIGHT),
        Must("use_expansion_hack", Bool),
        May("project_start_to_heightmap", HEIGHTMAP),
        Must("max_distance_from_center", C::Either(&Rec(&[Must("horizontal", WIDE), May("vertical", IntIn(1, 4064))]), &WIDE)),
        May("pool_aliases", List(&POOL_ALIAS)),
        May("dimension_padding", PADDING),
        May("liquid_settings", Enum(&["ignore_waterlogging", "apply_waterlogging"])),
    ];
    read_fields(FIELDS, c).then(|c| {
        let edge = if matches!(c.str("terrain_adaptation"), None | Some("none")) { 0 } else { 12 };
        let far = match c.get("max_distance_from_center") {
            Some(Tag::Compound(m)) => m.int("horizontal"),
            t => t.and_then(Tag::as_i64),
        };
        if far.unwrap_or(0) + edge > 128 {
            return Read::fail("Horizontal structure size including terrain adaptation must not exceed 128");
        }
        Read::ok(c)
    })
}

/// `PoolAliasBinding.CODEC`.
const POOL_ALIAS: C = C::Own(|t| {
    let kinds = By("type", &Named("worldgen/pool_alias_binding"), |kind| match kind {
        "direct" => &[Must("alias", Id), Must("target", Id)],
        "random" => &[Must("alias", Id), Must("targets", some_weighted!(Id))],
        _ => &[Must("groups", some_weighted!(List(&POOL_ALIAS)))],
    });
    read(&kinds, t)
});

/// `StructureTemplatePool.DIRECT_CODEC`.
const POOL: C = Rec(&[
    Must("fallback", C::Own(|t| read(&TEMPLATE_POOL, t))),
    Must("elements", List(&C::Own(|t| in_turn(&[Must("element", ELEMENT)], &[Must("element", ELEMENT), Must("weight", IntOf(1, 150))], t)))),
]);

/// `StructurePoolElement.CODEC`.
const ELEMENT: C = C::Own(|t| {
    let kinds = By("element_type", &Named("worldgen/structure_pool_element"), |kind| match kind {
        "empty_pool_element" => &[],
        "feature_pool_element" => &[Must("feature", PLACED), All(ELEMENT_PARTS)],
        "list_pool_element" => &[F::Own(|c| {
            read_fields(&[Must("elements", List(&ELEMENT)), All(ELEMENT_PARTS)], c).then(|c| match c.get("elements").and_then(elements) {
                Some(l) if l.is_empty() => codec::throw("Elements are empty"),
                _ => Read::ok(c),
            })
        })],
        _ => &[Must("location", Id), Must("processors", PROCESSORS), All(ELEMENT_PARTS), May("override_liquid_settings", Enum(&["ignore_waterlogging", "apply_waterlogging"]))],
    });
    read(&kinds, t)
});
const ELEMENT_PARTS: &[F] = &[Must("projection", Enum(&["terrain_matching", "rigid"])), May("corner_constraint", ListOf(&C::Own(corners), 1, 10))];

/// `CornerConstraint.DensityPredicate.CODEC`.
fn corners(t: &Tag) -> Read {
    const CORNERS: C = Rec(&[
        Must("density_function", Reg("worldgen/density_function")),
        Must("acceptable_density", C::Own(|t| inclusive(&Double, t))),
        May("padding", IntOf(0, 8)),
        May("corners", Enum(&["top", "bottom", "all"])),
        Must("required_corners", C::Own(|t| inclusive(&IntOf(1, 8), t))),
    ]);
    read(&CORNERS, t).then(|t| {
        let c = t.as_compound();
        let few = c.and_then(|c| c.str("corners")).filter(|k| *k != "all").map(str::to_uppercase);
        match few {
            Some(few) if c.and_then(|c| c.get("required_corners")).is_some_and(|r| ends(r).1 > 4.0) => {
                Read::fail(format!("The number of required corners must be at most 4 when corners is {few}"))
            }
            _ => Read::ok(t),
        }
    })
}

/// `StructureProcessorType.DIRECT_CODEC`.
const PROCESSOR_LIST: C = C::Either(&Rec(&[Must("processors", List(&PROCESSOR))]), &List(&PROCESSOR));

/// `StructureProcessorType.SINGLE_CODEC`.
const PROCESSOR: C = C::Own(|t| {
    let kinds = By("processor_type", &Named("worldgen/structure_processor"), |kind| match kind {
        "block_age" => &[Must("mossiness", Float)],
        "block_ignore" => &[Must("blocks", List(&BLOCK_STATE))],
        "block_rot" => &[May("rottable_blocks", BLOCKS), Must("integrity", CHANCE)],
        "capped" => &[Must("delegate", PROCESSOR), Must("limit", POSITIVE_COUNT)],
        "gravity" => &[May("heightmap", HEIGHTMAP), May("offset", Int)],
        "protected_blocks" => &[Must("value", BLOCKS)],
        // (Where a rule holds and what it does to the block's data are passed over if they cannot be read.)
        "rule" => &[Must("rules", List(&Rec(&[Must("input_predicate", RULE_TEST), Must("location_predicate", RULE_TEST), Must("output_state", BLOCK_STATE), Lenient("position_predicate", POS_TEST)])))],
        // blackstone_replace, jigsaw_replacement, lava_submerged_block, nop
        _ => &[],
    });
    read(&kinds, t)
});

/// `PosRuleTest.CODEC`.
const POS_TEST: C = C::Own(|t| {
    let kinds = By("predicate_type", &Named("pos_rule_test"), |kind| match kind {
        "always_true" => &[],
        _ => &[F::Own(|c| {
            const FIELDS: &[F] = &[May("min_chance", Float), May("max_chance", Float), May("min_dist", Int), May("max_dist", Int), May("axis", AXIS)];
            read_fields(FIELDS, c).then(|c| match (c.int("min_dist").unwrap_or(0), c.int("max_dist").unwrap_or(0)) {
                (min, max) if min >= max => codec::throw(format!("Invalid range: [{min},{max}]")),
                _ => Read::ok(c),
            })
        })],
    });
    read(&kinds, t)
});

/// `StructureSet.DIRECT_CODEC`.
const STRUCTURE_SET: C = Rec(&[
    Must("structures", List(&Rec(&[Must("structure", Holder("worldgen/structure", &C::Own(structure))), Must("weight", Positive)]))),
    Must(
        "placement",
        By("type", &Named("worldgen/structure_placement"), |kind| match kind {
            "dimension_origin" => &[],
            "concentric_rings" => &[
                All(SPREADING),
                Must("distance", IntOf(0, 1023)),
                Must("spread", IntOf(0, 1023)),
                Must("count", IntOf(1, 4095)),
                Must("preferred_biomes", Set("worldgen/biome")),
            ],
            _ => &[F::Own(|c| {
                const FIELDS: &[F] =
                    &[All(SPREADING), Must("spacing", IntOf(0, 4096)), Must("separation", IntOf(0, 4096)), May("spread_type", Enum(&["linear", "triangular"]))];
                read_fields(FIELDS, c).then(|c| match (c.int("spacing"), c.int("separation")) {
                    (Some(spacing), Some(separation)) if spacing <= separation => Read::fail("Spacing has to be larger than separation"),
                    _ => Read::ok(c),
                })
            })],
        }),
    ),
]);

/// `AbstractSpreadingStructurePlacement.placementCodec`.
const SPREADING: &[F] = &[
    May("locate_offset", NEAR),
    May("frequency_reduction_method", Enum(&["default", "legacy_type_1", "legacy_type_2", "legacy_type_3"])),
    May("frequency", CHANCE),
    Must("salt", NotNegative),
    May("exclusion_zone", Rec(&[Must("other_set", OTHER_SET), Must("chunk_count", IntOf(1, 16))])),
];

/// `StructureSet.CODEC` is a `RegistryFileCodec` that takes nothing but names, unlike `Reg`, which says what else it is.
const OTHER_SET: C = C::Own(|t| match read(&Id, t).err {
    None => read(&Reg("worldgen/structure_set"), t),
    Some(_) => Read::fail("Inline definitions not allowed here"),
});

// ---------- dimensions ----------

/// `FlatLevelGeneratorSettings.CODEC`.
const FLAT: C = Then(
    &Rec(&[
        Lenient("structure_overrides", Set("worldgen/structure_set")),
        Lenient("biome", Reg("worldgen/biome")),
        Must("layers", List(&Rec(&[Must("height", IntOf(0, 4064)), Must("block", Named("block"))]))),
        May("lakes", Bool),
        May("features", Bool),
    ]),
    |t| {
        if t.as_compound().is_some_and(|c| c.get("biome").is_none()) {
            codec::remark(crate::world::flat::PLAINS);
        }
        let layers = t.as_compound().and_then(|c| c.get("layers")).and_then(elements).unwrap_or_default().to_vec();
        let high: i64 = layers.iter().filter_map(|l| l.as_compound()?.int("height")).sum();
        if high > 4064 { Read::fail("Sum of layer heights is > 4064") } else { Read::ok(t) }
    },
);

/// `MultiNoiseBiomeSourceParameterList.DIRECT_CODEC`.
const PRESET: C = Rec(&[Must(
    "preset",
    Then(&Id, |t| match t.as_str().unwrap_or_default() {
        "minecraft:nether" | "minecraft:overworld" => Read::ok(t),
        name => Read::fail(format!("Unknown preset: {name}")),
    }),
)]);

/// `Biome.CODEC`. (One that is written out has no name to go by in a chunk: vanilla breaks as soon as land is made, Flint does not
/// start.)
const BIOME: C = C::Own(|t| read(&Holder("worldgen/biome", super::entry_format::of("worldgen/biome").unwrap_or(&Unit)), t));

/// `LevelStem.CODEC`.
fn level_stem(t: &Tag) -> Read {
    const BIOMES: C = By("type", &Named("worldgen/biome_source"), |kind| match kind {
        "checkerboard" => &[Must("biomes", SetOf("worldgen/biome", &BIOME)), May("scale", IntOf(0, 62))],
        "fixed" => &[Must("biome", BIOME)],
        "multi_noise" => &[F::Own(|c| {
            const LIST: &[F] = &[Must("biomes", NonEmpty(&List(&C::Own(|t| in_turn(&[Must("parameters", POINT)], &[Must("parameters", POINT), Must("biome", BIOME)], t)))))];
            const OR: &[F] = &[Must("preset", Holder("worldgen/multi_noise_biome_source_parameter_list", &PRESET))];
            // `Codec.mapEither`: if neither fits, what is wrong with the second is told first.
            let mut list = read_fields(LIST, c);
            if list.err.is_none() {
                return list;
            }
            let preset = read_fields(OR, c);
            if preset.err.is_none() {
                return preset;
            }
            also(&mut list.err, preset.err);
            Read { val: list.val.and(preset.val), err: list.err }
        })],
        // the_end
        _ => &[],
    });
    // (Flint has a kind of its own, for plugins: `worldgen::own`.)
    const KIND: C = C::Own(|t| if t.as_str() == Some("flint:plugin") { Read::ok(t.clone()) } else { read(&Named("worldgen/chunk_generator"), t) });
    const GENERATOR: C = By("type", &KIND, |kind| match kind {
        "flat" => &[Must("settings", FLAT)],
        "noise" => &[Must("biome_source", BIOMES), Must("settings", Holder("worldgen/noise_settings", &SETTINGS))],
        "flint:plugin" => &[May("land", ANY)],
        // debug
        _ => &[],
    });
    read(&Rec(&[Must("type", Holder("dimension_type", &C::Own(env_format::dimension_type))), Must("generator", GENERATOR)]), t)
}
