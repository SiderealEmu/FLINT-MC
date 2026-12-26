use super::*;
use crate::world::worldgen::biome::{Source, preset};
use crate::world::worldgen::feature::added::{Added, VEGETAL_DECORATION};
use crate::world::worldgen::terrain::{Generator, Proto};

fn state(name: &str) -> u16 {
    registry().block(name).unwrap().default
}

/// The nine chunks around one of grass, with that one decorated.
fn land(feature: Value) -> Vec<Proto> {
    let mut g = Generator::new("overworld", Source::MultiNoise(preset("overworld").unwrap()), 12345, -64, 384).unwrap();
    let added = Added::parse("cool:thing", "minecraft:overworld", VEGETAL_DECORATION, &json!({"feature": feature, "placement": []}), &[]).unwrap();
    g.added = vec![Arc::new(added)];
    let top = |chunk: &Proto, i: usize| (0..384).rev().map(|y| chunk.blocks[y * 256 + i]).find(|&s| s != 0);
    static GRASS: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let middle = *GRASS.get_or_init(|| {
        let all_grass = |x: &i32| {
            let chunk = g.generate(*x, 0);
            (0..256).all(|i| top(&chunk, i) == Some(state("grass_block")))
        };
        (0..1000).step_by(4).find(all_grass).expect("there is grass")
    });
    let mut chunks: Vec<Proto> = (0..9).map(|i| g.generate(middle + i % 3 - 1, i / 3 - 1)).collect();
    g.decorate(chunks.iter_mut().collect(), None);
    chunks
}

fn one(kind: &str, body: Value) -> Value {
    json!({"type": "flint:addon", format!("minecraft:{kind}"): body})
}

/// A rule that puts this somewhere on the ground of a chunk so many times.
fn rule(feature: Value, times: u32) -> Value {
    let even = json!({"distribution": "uniform", "extent": [0, 16]});
    one(
        "feature_rules",
        json!({
            "description": {"places_feature": feature}, "biomes": ["#minecraft:is_overworld"],
            "distribution": {"iterations": times, "x": even, "z": even, "y": "query.heightmap(variable.worldx, variable.worldz)"}
        }),
    )
}

/// What lies in the chunks, from x and z -16 up to 31 with the middle one at 0 0.
struct Seen(Vec<Proto>);

impl Seen {
    fn at(&self, p: P) -> u16 {
        let chunk = &self.0[((p.x >> 4) + 1 + ((p.z >> 4) + 1) * 3) as usize];
        chunk.blocks[((p.y + 64) * 256 + (p.z & 15) * 16 + (p.x & 15)) as usize]
    }
    fn all(&self, s: impl Fn(u16) -> bool) -> Vec<P> {
        let places = (-64..320).flat_map(|y| (-16..32).flat_map(move |z| (-16..32).map(move |x| P::new(x, y, z))));
        places.filter(|&p| s(self.at(p))).collect()
    }
    fn count(&self, name: &str) -> usize {
        self.all(|s| block_name(s) == name).len()
    }
}

#[test]
fn single_blocks_stand_where_they_may() {
    let on = json!({"places_block": "minecraft:gold_block", "may_attach_to": {"bottom": ["minecraft:grass_block", "minecraft:sand"]}, "may_replace": ["minecraft:air"]});
    let seen = Seen(land(rule(one("single_block_feature", on), 40)));
    let gold = seen.all(|s| s == state("gold_block"));
    assert!(gold.len() > 5, "{}", gold.len());
    for p in gold {
        assert!((0..16).contains(&p.x) && (0..16).contains(&p.z), "{p:?} is not in the chunk");
        assert!(["grass_block", "sand", "dirt"].contains(&block_name(seen.at(p.below()))), "{p:?}");
    }
    // One that asks for something that is not there.
    let never = json!({"places_block": "minecraft:gold_block", "may_attach_to": {"bottom": "minecraft:bedrock"}});
    assert_eq!(Seen(land(rule(one("single_block_feature", never), 40))).count("gold_block"), 0);
}

#[test]
fn every_trunk_carries_every_crown() {
    let [gold, green] = ["minecraft:gold_block", "minecraft:emerald_block"];
    let high = json!({"base": 6, "intervals": [3, 2]});
    let near = |a: i32, b: i32| json!({"range_min": a, "range_max": b});
    let crowns = [
        ("canopy", json!({"canopy_offset": {"min": -3, "max": 0}, "variation_chance": [50.0, 50.0, 50.0, 100.0], "leaf_block": green})),
        ("acacia_canopy", json!({"canopy_size": 3, "leaf_block": green})),
        ("fancy_canopy", json!({"height": 4, "radius": 3, "leaf_block": green})),
        ("mega_canopy", json!({"canopy_height": 3, "base_radius": 2, "core_width": 2, "leaf_block": green})),
        ("mega_pine_canopy", json!({"canopy_height": near(3, 8), "base_radius": 0, "radius_step_modifier": 3.5, "core_width": 2, "leaf_block": green})),
        ("pine_canopy", json!({"canopy_height": near(3, 5), "base_radius": 1, "leaf_block": green})),
        ("roofed_canopy", json!({"canopy_height": 4, "core_width": 2, "outer_radius": 2, "inner_radius": 3, "leaf_block": green})),
        ("spruce_canopy", json!({"lower_offset": near(1, 3), "upper_offset": near(0, 3), "max_radius": near(2, 4), "leaf_block": green})),
        ("random_spread_canopy", json!({"canopy_height": 2, "canopy_radius": 3, "leaf_placement_attempts": 50, "leaf_blocks": [[green, 3], [green, 1.5]]})),
        (
            "cherry_canopy",
            json!({"height": 5, "radius": 4, "wide_bottom_layer_hole_chance": 25, "corner_hole_chance": 25, "hanging_leaves_chance": 17, "hanging_leaves_extension_chance": 33, "leaf_block": green}),
        ),
        (
            "poplar_canopy",
            json!({"height": near(8, 12), "radius": [{"value": 4, "weight": 2}, {"value": 5, "weight": 1}], "leaf_block": green, "branch_block": gold}),
        ),
    ];
    let branches = json!({"branch_length": near(1, 4), "branch_position": near(1, 3), "branch_chance": 100.0, "branch_canopy": {"acacia_canopy": {"canopy_size": 2, "leaf_block": green}}});
    let lean = json!({"allow_diagonal_growth": true, "lean_height": near(1, 5), "lean_steps": near(1, 4)});
    let trunks = [
        ("trunk", json!({"trunk_height": near(4, 7), "height_modifier": near(-2, 1), "trunk_block": gold})),
        ("acacia_trunk", json!({"trunk_width": 1, "trunk_height": high, "trunk_lean": lean, "branches": branches, "trunk_block": gold})),
        ("acacia_trunk", json!({"trunk_width": 2, "trunk_height": high, "trunk_lean": lean, "trunk_block": gold})),
        ("mega_trunk", json!({"trunk_width": 2, "trunk_height": {"base": 13, "intervals": [3, 15]}, "trunk_block": gold})),
        (
            "mega_trunk",
            json!({
                "trunk_width": 2, "trunk_height": {"base": 13, "intervals": [3, 5]}, "trunk_block": gold,
                "branches": {
                    "branch_length": 5, "branch_slope": 0.5, "branch_interval": near(2, 6), "branch_altitude_factor": {"min": 0.5, "max": 1.0},
                    "branch_canopy": {"mega_canopy": {"canopy_height": near(2, 4), "base_radius": 1, "leaf_block": green}}
                }
            }),
        ),
        ("fancy_trunk", json!({"trunk_height": {"base": 5, "variance": 12, "scale": 0.618}, "trunk_block": gold})),
        (
            "cherry_trunk",
            json!({
                "trunk_height": {"base": 7, "intervals": [1]}, "trunk_block": gold,
                "branches": {
                    "tree_type_weights": {"one_branch": 1, "two_branches": 1, "two_branches_and_trunk": 1},
                    "branch_horizontal_length": near(2, 5), "branch_start_offset_from_top": near(-4, -2), "branch_end_offset_from_top": near(-1, 1)
                }
            }),
        ),
        (
            "mangrove_trunk",
            json!({"trunk_height": {"base": 2, "height_rand_a": 1, "height_rand_b": 4}, "branches": {"branch_length": near(0, 2), "branch_steps": near(1, 5), "branch_chance": 50}, "trunk_block": gold}),
        ),
        (
            "poplar_trunk",
            json!({"trunk_height": near(9, 12), "remaining_trunk_height_above_branches": 3, "amount_of_foliage_support_branches": near(1, 3), "trunk_block": gold}),
        ),
    ];
    for (trunk, of) in &trunks {
        for (crown, leaves) in &crowns {
            let tree = one(
                "tree_feature",
                json!({"base_block": "minecraft:coal_block", "may_grow_on": ["minecraft:grass_block", "minecraft:dirt", "minecraft:sand"], *trunk: of, *crown: leaves}),
            );
            let seen = Seen(land(rule(tree, 12)));
            let logs = seen.all(|s| s == state("gold_block"));
            assert!(logs.len() > 3 && seen.count("emerald_block") > 3, "{trunk} with {crown}: {} logs, {} leaves", logs.len(), seen.count("emerald_block"));
            assert!(seen.count("coal_block") > 0, "{trunk} with {crown} stands on nothing");
        }
    }
}

#[test]
fn what_hangs_on_a_tree_and_lies_around_it() {
    let hangs = json!({"decoration_chance": 100.0, "decoration_block": "minecraft:vine", "num_steps": 2, "step_direction": "down"});
    let tree = json!({
        "trunk": {"trunk_height": 6, "trunk_block": "minecraft:oak_log", "trunk_decoration": hangs},
        "canopy": {"canopy_offset": {"min": 0, "max": 0}, "min_width": 0, "leaf_block": "minecraft:oak_leaves"},
        "base_block": "minecraft:podzol", "base_cluster": {"may_replace": ["minecraft:grass_block"], "num_clusters": 6, "cluster_radius": 2}
    });
    let without = Seen(land(rule(one("tree_feature", tree.clone()), 0)));
    let seen = Seen(land(rule(one("tree_feature", tree), 6)));
    assert!(seen.count("vine") > without.count("vine") + 10);
    assert!(seen.count("podzol") > without.count("podzol") + 5);
    // A vine clings to the log beside it.
    let clings = |p: P, s: u16| Dir::HORIZONTAL.into_iter().any(|d| prop_bool(s, d.name()) && block_name(seen.at(p.rel(d))) == "oak_log");
    assert!(seen.all(|s| block_name(s) == "vine").into_iter().any(|p| clings(p, seen.at(p))));
    // A fallen one: its stump, and the rest beside it.
    let fallen = json!({"fallen_trunk": {"log_length": {"range_min": 4, "range_max": 7}, "trunk_block": "minecraft:cherry_log", "log_decoration_feature": one("single_block_feature", json!({"places_block": "minecraft:gold_block", "may_replace": ["minecraft:cherry_log"]}))}});
    let seen = Seen(land(rule(one("tree_feature", fallen.clone()), 20)));
    assert!(seen.count("gold_block") > 20);
    let bare = json!({"fallen_trunk": {"log_length": 4, "trunk_block": "minecraft:cherry_log"}});
    let seen = Seen(land(rule(one("tree_feature", bare), 20)));
    assert!(seen.all(|s| block_name(s) == "cherry_log" && prop_value(s, "axis") != Some("y")).len() >= 8);
}

#[test]
fn one_begins_where_the_last_ended() {
    let block = |name: &str| {
        one("single_block_feature", json!({"places_block": name, "may_replace": ["minecraft:air", "minecraft:short_grass", "minecraft:tall_grass"]}))
    };
    let over = |feature: Value| one("scatter_feature", json!({"places_feature": feature, "iterations": 1, "x": 0, "y": 1, "z": 0}));
    let row = one(
        "sequence_feature",
        json!({"features": [block("minecraft:gold_block"), over(block("minecraft:iron_block")), over(block("minecraft:diamond_block"))]}),
    );
    let seen = Seen(land(rule(row, 10)));
    let top = seen.all(|s| s == state("diamond_block"));
    assert!(!top.is_empty());
    for p in top {
        assert_eq!(["iron_block", "gold_block"].map(|name| state(name)), [seen.at(p.below()), seen.at(p.offset(0, -2, 0))]);
    }
    // The first of several that finds a place, and one by chance.
    let nowhere = one("single_block_feature", json!({"places_block": "minecraft:gold_block", "may_replace": ["minecraft:bedrock"]}));
    let first =
        one("aggregate_feature", json!({"features": [nowhere, block("minecraft:iron_block"), block("minecraft:diamond_block")], "early_out": "first_success"}));
    let seen = Seen(land(rule(first, 10)));
    assert!(seen.count("iron_block") > 0 && seen.count("diamond_block") == 0);
    let any = one("weighted_random_feature", json!({"features": [[block("minecraft:iron_block"), 1], [block("minecraft:diamond_block"), 0]]}));
    let seen = Seen(land(rule(any, 10)));
    assert!(seen.count("iron_block") > 0 && seen.count("diamond_block") == 0);
    let when = |high: &str| json!({"places_feature": block("minecraft:iron_block"), "condition": high});
    let list = |high: &str| one("conditional_list", json!({"conditional_features": [when(high)]}));
    assert!(Seen(land(rule(list("variable.worldy > 0"), 10))).count("iron_block") > 0);
    assert_eq!(Seen(land(rule(list("query.is_biome('minecraft:nowhere')"), 10))).count("iron_block"), 0);
}

#[test]
fn grids_go_through_all_of_an_area() {
    let cells = |step, offset| (0..4).map(|n| in_grid(n, [0, 7], step, offset)).collect::<Vec<_>>();
    assert_eq!(cells(4, 0), [(0, 0), (4, 0), (0, 1), (4, 1)]);
    assert_eq!(cells(3, 2), [(2, 0), (5, 0), (0, 1), (3, 1)]);
    let grid = json!({"distribution": "fixed_grid", "extent": [0, 15], "step_size": 4});
    let body = json!({
        "description": {"places_feature": one("single_block_feature", json!({"places_block": "minecraft:gold_block"}))}, "biomes": ["#minecraft:is_overworld"],
        "distribution": {"iterations": 16, "x": grid, "y": 250, "z": grid}
    });
    let places = Seen(land(one("feature_rules", body))).all(|s| s == state("gold_block"));
    assert_eq!(places.len(), 16, "{places:?}");
    assert!(places.iter().all(|p| p.x % 4 == 0 && p.z % 4 == 0 && p.y == 250));
}

#[test]
fn lists_of_blocks_know_old_names_and_tags() {
    let kinds = Kinds::read(&json!(["minecraft:tallgrass", {"name": "minecraft:dirt"}, {"tags": "query.any_tag('sand', 'x')"}, "minecraft:no_such_thing"]));
    assert!(["short_grass", "fern", "dirt", "sand", "red_sand"].iter().all(|name| kinds.has(state(name))));
    assert!(!kinds.has(state("stone")));
    let lying = Kinds::read(&json!({"name": "minecraft:oak_log", "states": {"pillar_axis": "x"}}));
    assert!(lying.has(with_prop(state("oak_log"), "axis", "x")) && !lying.has(state("oak_log")));
    assert_eq!(leaning(state("vine"), Dir::East), with_prop(state("vine"), "east", "true"));
    assert_eq!(prop_value(leaning(state("ladder"), Dir::East), "facing"), Some("west"));
}

#[test]
fn ranges_and_chances() {
    let sample = |v: Value| {
        let of = range(Some(&v), 9, [0, 100]);
        [of.min_inclusive(), of.max_inclusive()]
    };
    assert_eq!(sample(json!(5)), [5, 5]);
    assert_eq!(sample(json!({"range_min": 2, "range_max": 5})), [2, 4]);
    assert_eq!(sample(json!([2, 5])), [2, 4]);
    assert_eq!(sample(json!({"range_min": 7, "range_max": 7})), [7, 7]);
    assert_eq!(sample(json!("much")), [9, 9]);
    assert_eq!(chance(Some(&json!(25)), 0.0), 0.25);
    assert_eq!(chance(Some(&json!({"numerator": 1, "denominator": 4})), 0.0), 0.25);
}

#[test]
fn mistakes_are_told() {
    let why = |v: Value| One::read(&v).err().unwrap_or_default();
    assert_eq!(why(one("tree_feature", json!({"trunk": {"trunk_block": "minecraft:oak_log"}}))), "the tree has no canopy");
    assert_eq!(why(one("single_block_feature", json!({"places_block": "minecraft:unobtainium"}))), "there is no block minecraft:unobtainium");
    assert_eq!(why(one("scatter_feature", json!({"places_feature": "cool:nothing"}))), "there is no feature cool:nothing");
    let bad = json!({"places_feature": one("single_block_feature", json!({"places_block": "minecraft:stone"})), "iterations": "query.moon_phase("});
    assert!(why(one("scatter_feature", bad)).starts_with("the formula"));
    let mut deep = one("single_block_feature", json!({"places_block": "minecraft:stone"}));
    for _ in 0..40 {
        deep = one("sequence_feature", json!({"features": [deep]}));
    }
    assert!(why(deep).starts_with(TOO_DEEP));
}
