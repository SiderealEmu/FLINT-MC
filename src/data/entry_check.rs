//! Whether the files data packs bring for the registries that are read once (enchantments,
//! paintings, songs, animal variants, trades, features, structures...) are what vanilla's formats
//! ask for (`entry_format`). If they are, the world generation is built with them to see that it
//! can be (`world::worldgen::check_packs`). A file that fails stops the server before the world
//! opens, as in vanilla.

use super::plugin_entries;
use super::start_files::{self, REGISTRIES};
use crate::game::codec::{self, Named};
use crate::game::{entry_format, envattr, predicate};
use serde_json::Value;

/// An entry that is wrong: its registry, its id, the reasons.
pub type Wrong = (&'static str, String, String);

/// What is not as vanilla's formats have it.
pub struct Found {
    /// With these the server does not start.
    pub wrong: Vec<Wrong>,
    /// These are plugins', and are used all the same.
    pub passed: Vec<Wrong>,
}

/// What is wrong with the packs' entries.
pub fn check_packs() -> Found {
    let (mut wrong, mut passed) = (Vec::new(), Vec::new());
    let (mut names, mut theirs) = (Named::new(), Named::new());
    let mut read = |reg: &'static str, wrong: &mut Vec<Wrong>| {
        wrong.extend(start_files::unread().iter().filter(|u| u.registry == reg).map(|u| (reg, u.id.clone(), u.why.clone())));
        for (id, v) in start_files::as_written(reg) {
            let plugin = start_files::by_plugin(reg, id);
            let read = check(reg, &v, if plugin { &mut theirs } else { &mut names });
            for e in codec::left_out() {
                if plugin {
                    passed.push((reg, id.to_string(), e));
                } else {
                    log::error!("{e}");
                }
            }
            if let Err(e) = read {
                if plugin && plugin_entries::usable(reg, &v) { &mut passed } else { &mut *wrong }.push((reg, id.to_string(), e));
            }
        }
    };
    let (dimensions, world) = REGISTRIES.split_last().unwrap();
    // (What is no registry's: a plugin's patch for some other file.)
    wrong.extend(start_files::unread().iter().filter(|u| !REGISTRIES.contains(&u.registry)).map(|u| (u.registry, u.id.clone(), u.why.clone())));
    for reg in world {
        read(reg, &mut wrong);
    }
    // (Vanilla looks at dimensions once all the others are there.)
    if wrong.is_empty() {
        read(dimensions, &mut wrong);
    }
    // (The tags of these registries are read with them, `ElementLookup.fromWritableRegistry`.)
    names.extend(start_files::in_tags().iter().map(|(reg, id)| (*reg, false, id.clone())));
    // (No plugin's kind of dimension can do without its clock.)
    names.extend(theirs.extract_if(.., |(reg, ..)| matches!(*reg, "world_clock" | "timeline")));
    theirs.retain(|n| !names.contains(n));
    names_of_vanilla(&mut wrong, &mut names);
    let broken = names_of(&wrong);
    let missing = |names: &Named| codec::unbound(names, |reg, id| broken.contains(&(reg, id.to_string()))).into_iter().map(|(reg, e)| ("root", reg.to_string(), e)).collect::<Vec<_>>();
    wrong.extend(missing(&names));
    passed.extend(missing(&theirs));
    if wrong.is_empty() {
        wrong = markers_there_twice();
    }
    Found { wrong, passed }
}

/// Which entries are wrong: their registries and whole ids.
fn names_of(wrong: &[Wrong]) -> std::collections::HashSet<(&'static str, String)> {
    wrong.iter().map(|(reg, id, _)| (*reg, start_files::full(id))).collect()
}

/// What vanilla's own entries name, if packs took some of them away or put a broken one in the place
/// of one: the others may not do without it. The same goes for tags of blocks, items and so on: an
/// entry of vanilla's that names one nobody has is wrong itself.
fn names_of_vanilla(wrong: &mut Vec<Wrong>, names: &mut Named) {
    let broken = names_of(wrong);
    let vanilla = crate::vanilla::datapack();
    let all = || REGISTRIES.into_iter().flat_map(|reg| vanilla.names().filter_map(move |path| Some((reg, path, path.strip_prefix(reg)?.strip_prefix('/')?))));
    if !start_files::tag_gone() && !all().any(|(reg, path, id)| start_files::gone(path) || broken.contains(&(reg, start_files::full(id)))) {
        return;
    }
    // (These are named by the game itself, all but one.)
    names.extend(all().filter(|(reg, _, id)| matches!(*reg, "dimension_type" | "worldgen/biome") && *id != "overworld_caves").map(|(reg, _, id)| (reg, false, start_files::full(id))));
    for (reg, path, id) in all().filter(|(_, path, _)| !start_files::gone(path) && !start_files::has(path)) {
        if let Some(v) = vanilla.get(path).filter(|_| !broken.contains(&(reg, start_files::full(id)))).and_then(|b| serde_json::from_slice(&b).ok()) {
            let read = check(reg, &v, names);
            codec::left_out().iter().for_each(|e| log::error!("{e}"));
            wrong.extend(read.err().map(|e| (reg, id.to_string(), e)));
        }
    }
    // (And what the tags need of those.)
    let new: std::collections::HashSet<_> = names_of(wrong).into_iter().filter(|w| !broken.contains(w)).collect();
    if new.is_empty() {
        return;
    }
    for path in vanilla.names().chain(start_files::added("tags/")) {
        let reg = new.iter().map(|(reg, _)| *reg).find(|reg| path.strip_prefix("tags/").and_then(|p| p.strip_prefix(reg)).is_some_and(|p| p.starts_with('/')));
        let Some((reg, file)) = reg.zip(crate::data::items::datapack_json(path)) else { continue };
        names.extend(start_files::needs(&file).map(|id| (reg, id)).filter(|n| new.contains(n)).map(|(reg, id)| (reg, false, id)));
    }
}

/// What is wrong with an entry; what it names of these registries is added to `names`.
fn check(reg: &str, v: &Value, names: &mut Named) -> Result<(), String> {
    let Some(format) = entry_format::of(reg) else { return Ok(()) };
    // (Dimensions are read once the others are there for good.)
    let regs: &[&str] = if reg == "dimension" { &[] } else { &REGISTRIES };
    codec::loading_of(regs, names, || codec::of_json(|| codec::caught(|| codec::read(format, &predicate::json_tag(v))))).result().map(|_| ())
}

/// Registries that must have something in them (`RegistryValidator.nonEmpty`), if packs take all of it away.
pub fn left_empty() -> Vec<Wrong> {
    const NEEDED: [&str; 13] = [
        "wolf_variant",
        "wolf_sound_variant",
        "pig_variant",
        "pig_sound_variant",
        "frog_variant",
        "cat_variant",
        "cat_sound_variant",
        "cow_variant",
        "cow_sound_variant",
        "chicken_variant",
        "chicken_sound_variant",
        "zombie_nautilus_variant",
        "painting_variant",
    ];
    let less: std::collections::BTreeSet<_> = start_files::taken_away().map(|(reg, _)| reg).collect();
    let empty = |reg: &&str| {
        let folder = format!("{reg}/");
        less.contains(reg) && start_files::ids(reg).next().is_none() && crate::vanilla::datapack().names().filter(|n| n.starts_with(&folder)).all(start_files::gone)
    };
    NEEDED.into_iter().filter(empty).map(|reg| ("root", reg.to_string(), format!("Registry must be non-empty: minecraft:{reg}"))).collect()
}

/// `Timeline.validateRegistry`: a clock has each time marker once.
fn markers_there_twice() -> Vec<Wrong> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Vanilla's own entries, and those of its experiments, pass.
    #[test]
    fn vanilla_entries_pass() {
        let mut wrong = Vec::new();
        for (pack, root) in [(crate::vanilla::datapack(), ""), (crate::vanilla::experiments(), "trade_rebalance/minecraft/")] {
            let mut names = Named::new();
            for reg in REGISTRIES {
                let prefix = format!("{root}{reg}/");
                let mut any = false;
                for n in pack.names().filter(|n| n.starts_with(&prefix)) {
                    let v = serde_json::from_slice(&pack.get(n).unwrap()).unwrap();
                    wrong.extend(check(reg, &v, &mut names).err().map(|e| format!("{n}: {e}")));
                    any = true;
                }
                assert!(any || !root.is_empty() || matches!(reg, "dimension" | "worldgen/biome_look" | "dimension_crossing"), "{reg}");
            }
            // (The experiment's tags are not loaded here.)
            if root.is_empty() {
                assert!(names.len() > 100);
                assert_eq!(codec::unbound(&names, |_, _| false), []);
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn broken_entries_are_told_apart() {
        let names = std::cell::RefCell::new(Named::new());
        let told = |reg: &str, v: Value| check(reg, &v, &mut names.borrow_mut()).err().unwrap_or_default();
        let has = |e: String, parts: &[&str]| assert!(parts.iter().all(|p| e.contains(p)), "{e}");
        has(told("enchantment", json!({"description": "x", "max_level": 0})), &["No key slots", "Value must be within range [1;255]: 0"]);
        has(told("frog_variant", json!({"asset_id": "a:b", "spawn_conditions": [{}]})), &["No key priority"]);
        assert_eq!(told("painting_variant", json!({"asset_id": "A b", "width": 17, "height": 1.0})).matches("; ").count(), 1);
        assert_ne!(told("trade_set", json!({"trades": ["a:b", 3], "amount": 1})), "");
        let line = |parameter: &str| json!({"translation_key": "%s", "parameters": [parameter], "style": {"color": "red"}});
        let chat = |a: &str, b: &str| told("chat_type", json!({"chat": line(a), "narration": line(b)}));
        assert_eq!(chat("sender", "target"), "");
        assert_eq!(chat("sender", "nobody"), "Unknown element name: nobody");
        assert_eq!(told("enchantment_provider", json!({"type": "by_cost", "enchantments": [], "cost": 3})), "");
        assert_ne!(told("enchantment_provider", json!({"type": "by_cost_with_difficulty", "enchantments": [], "min_cost": 0, "max_cost_span": 0})), "");
        assert_ne!(told("zombie_nautilus_variant", json!({"asset_id": "a", "model": "cold", "spawn_conditions": []})), "");
        assert_ne!(told("test_environment", json!({"type": "game_rules", "rules": {"pvp": 3}})), "");
        assert_ne!(told("sulfur_cube_archetype", json!({"items": "#planks"})), "");
        let light = |n: i32| told("trial_spawner", json!({"spawn_potentials": [{"weight": 1, "data": {"entity": {}, "custom_spawn_rules": {"block_light_limit": n}}}]}));
        assert_eq!((light(15).as_str(), light(16).is_empty()), ("", false));
        // An entity's id that is none is left out and told.
        let entity = |e: Value| told("trial_spawner", json!({"spawn_potentials": [{"weight": 1, "data": {"entity": e}}]}));
        assert_eq!((entity(json!("Bad Id")).as_str(), entity(json!(7)).as_str()), ("Not a compound tag: \"Bad Id\"", "Not a compound tag: 7b"));
        codec::left_out();
        assert_eq!((entity(json!({"id": 0.5})).as_str(), entity(json!({"id": "pig"})).as_str()), ("", ""));
        assert_eq!(codec::left_out(), ["Failed to read field (id=0.5f): Not a string"]);
    }

    /// What the world is made of is read first: it cannot name what `/reload` reads, and its numbers know who asks.
    #[test]
    fn world_files_cannot_name_what_is_read_later() {
        let names = std::cell::RefCell::new(Named::new());
        let told = |reg: &str, v: Value| check(reg, &v, &mut names.borrow_mut()).err().unwrap_or_default();
        let has = |e: String, part: &str| assert!(e.contains(part), "{e}");
        let trade = |more: Value| {
            let mut t = json!({"wants": {"id": "emerald"}, "gives": {"id": "stone"}});
            t.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            told("villager_trade", t)
        };
        assert_eq!(trade(json!({"max_uses": 12, "xp": 2, "merchant_predicate": {"type": "any_of", "terms": []}})), "");
        has(trade(json!({"merchant_predicate": "tool/can_shear"})), "Registry does not exist: minecraft:predicate");
        has(trade(json!({"merchant_predicate": {"type": "any_of", "terms": "#a:b"}})), "Registry minecraft:predicate is not available in this context");
        has(trade(json!({"max_uses": "a:b"})), "Registry does not exist: minecraft:context_int_provider");
        // A trade knows who sells and where, not who strikes.
        let score = |target: &str| json!({"type": "score", "target": target, "score": "x"});
        assert_eq!(trade(json!({"max_uses": score("this"), "wants": {"id": "emerald", "count": score("this")}})), "");
        has(trade(json!({"max_uses": score("attacker")})), "Validation error:  at .max_uses: [Error] Parameters [<parameter minecraft:attacking_entity>] are not provided");
        has(trade(json!({"wants": {"id": "emerald", "count": score("attacker")}})), "Validation error:  at .wants.count: [Error] Parameters [");
        // Who never takes it does not mind what is given.
        let given = json!({"type": "set_count", "count": score("attacker")});
        has(trade(json!({"given_item_modifier": given})), "Validation error:  at .given_item_modifier: [Error] Parameters [");
        assert_eq!(trade(json!({"given_item_modifier": given, "merchant_predicate": {"type": "any_of", "terms": []}})), "");
    }

    /// Numbers no generator could stand, and other things in the files of the world generation.
    #[test]
    fn broken_land_is_told_apart() {
        let names = std::cell::RefCell::new(Named::new());
        let told = |reg: &str, v: Value| check(&format!("worldgen/{reg}"), &v, &mut names.borrow_mut()).err().unwrap_or_default();
        let pool = |weight: i64, more: Value| {
            let mut e = json!({"element_type": "single_pool_element", "location": "a:b", "processors": "empty", "projection": "rigid"});
            e.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            told("template_pool", json!({"fallback": "empty", "elements": [{"weight": weight, "element": e}]}))
        };
        assert_eq!((pool(150, json!({})).as_str(), pool(1, json!({"override_liquid_settings": "ignore_waterlogging"})).as_str()), ("", ""));
        assert_eq!(pool(99_999_999_999, json!({})).is_empty() || pool(151, json!({})).is_empty() || pool(0, json!({})).is_empty(), false);
        let corners = |which: &str, n: i32| pool(1, json!({"corner_constraint": [{"density_function": "y", "acceptable_density": [0, 1], "corners": which, "required_corners": n}]}));
        assert_eq!((corners("all", 8), corners("top", 4)), (String::new(), String::new()));
        assert_ne!(corners("all", 9), "");
        assert_ne!(corners("top", 5), "");
        // An interval has two ends, and what is wrong with one is told before that there are too few.
        let erosion = |v: Value| {
            let point = json!({"temperature": 0, "humidity": 0, "continentalness": 0, "erosion": v, "depth": 0, "weirdness": 0, "offset": 0});
            let source = json!({"type": "multi_noise", "biomes": [{"parameters": point, "biome": "plains"}]});
            told("world_preset", json!({"dimensions": {"overworld": {"type": "overworld", "generator": {"type": "noise", "settings": "overworld", "biome_source": source}}}}))
        };
        assert_eq!((erosion(json!([-1, 1])), erosion(json!(0.5))), (String::new(), String::new()));
        assert_eq!(erosion(json!([-1, 3])).matches("Second: Failed to parse either. First: Value 3.0 outside of range [-2.0:2.0]; Input is not a list of 2 elements; Second: Not a JSON object: [-1,3]").count(), 1);
        assert_eq!(erosion(json!([-1])).matches("First: Input is not a list of 2 elements; Second").count(), 1);
        // The wrong way round it is no interval in the one form it has.
        assert_eq!(erosion(json!([1, -0.5])).matches("Second: Failed to parse either. First: Cannon construct interval, min > max (1.0 > -0.5); Second: Not a JSON object: [1,-0.5]").count(), 1);
        assert_eq!(erosion(json!({"min": 1, "max": 0})).matches("; Second: Cannon construct interval, min > max (1.0 > 0.0)").count(), 1);
        // Another set of structures cannot be written out.
        let beside = |other: Value| {
            let zone = json!({"type": "random_spread", "salt": 1, "spacing": 32, "separation": 8, "exclusion_zone": {"chunk_count": 10, "other_set": other}});
            told("structure_set", json!({"structures": [], "placement": zone}))
        };
        assert_eq!((beside(json!("a:b")), beside(json!(7)), beside(json!("A b"))), (String::new(), "Inline definitions not allowed here".into(), "Inline definitions not allowed here".into()));
        // An exception costs the file, wherever it comes from, and it is all that is told.
        let rule = |position: Value| {
            let always = json!({"predicate_type": "always_true"});
            told("processor_list", json!([{"processor_type": "rule", "rules": [{"input_predicate": always, "location_predicate": always, "output_state": "stone", "position_predicate": position}]}]))
        };
        assert_eq!(rule(json!({"predicate_type": "linear_pos", "max_dist": 1.5, "axis": "w"})), "");
        assert_eq!(rule(json!({"predicate_type": "axis_aligned_linear_pos", "max_dist": 1, "axis": "w"})), "");
        assert_eq!(rule(json!({"predicate_type": "axis_aligned_linear_pos", "max_dist": "far", "axis": "w"})), "Invalid range: [0,0]");
        assert_eq!((rule(json!({"predicate_type": "nearby", "max_dist": -1})), rule(json!({"max_dist": -1}))), (String::new(), String::new()));
        assert_eq!(pool(0, json!({"element_type": "list_pool_element", "elements": []})), "Elements are empty");
        assert_eq!(pool(1, json!({"element_type": "list_pool_element", "elements": [7]})), "Elements are empty");
        let ends = erosion(json!({}));
        assert!(ends.contains("Second: No key max in MapLike[{}]; No key min in MapLike[{}]"), "{ends}");
        // A preset can be written out in its place, a biome's name cannot be a tag.
        let from = |source: Value| told("world_preset", json!({"dimensions": {"overworld": {"type": "overworld", "generator": {"type": "noise", "settings": "overworld", "biome_source": source}}}}));
        assert_eq!(from(json!({"type": "multi_noise", "preset": {"preset": "nether"}})), "");
        assert!(from(json!({"type": "multi_noise", "preset": {"preset": "end"}})).starts_with("Unknown preset: minecraft:end; No key biomes"));
        assert!(from(json!({"type": "fixed", "biome": "#plains"})).starts_with("Not a JSON object: \"#plains\""));
        // Neither biomes nor a preset: the preset is told first.
        let nothing = told("world_preset", json!({"dimensions": {"overworld": {"type": "overworld", "generator": {"type": "noise", "settings": "overworld", "biome_source": {"type": "multi_noise"}}}}}));
        assert!(nothing.starts_with("No key preset in MapLike[{\"type\":\"multi_noise\"}]; No key biomes in MapLike["), "{nothing}");
        // Of a pair the second is looked at only if the first is of any use.
        let one = |e: Value| told("template_pool", json!({"fallback": "empty", "elements": [e]}));
        assert_eq!(one(json!({"element": 3})).matches("No key weight").count(), 0);
        assert_eq!(one(json!({"element": {"element_type": "empty_pool_element"}})).matches("No key weight").count(), 1);
        let noise = |v: Value| told("noise", v);
        assert_eq!(noise(json!({"base_octave": -3, "octave_count": 2, "amplitude_modifiers": [1, 0.5]})), "");
        assert_ne!(noise(json!({"base_octave": -3, "octave_count": 3, "amplitude_modifiers": [1, 0.5]})), "");
        assert_ne!(noise(json!({"base_octave": -33})), "");
        // Whole numbers may be written with a point.
        let ore = |size: Value| told("feature", json!({"type": "ore", "size": size, "discard_chance_on_air_exposure": 0, "targets": []}));
        assert_eq!((ore(json!(64.0)).as_str(), ore(json!(65)).is_empty(), ore(json!("9")).is_empty()), ("", false, false));
        let up = |y: i32| told("placed_feature", json!({"feature": "a:b", "placement": [{"type": "offset", "x": 0, "y": y, "z": 0}]}));
        assert_eq!((up(16).as_str(), up(17).as_str(), up(-18).as_str()), ("", "Value provider too high: 16 [17-17]", "Value provider too low: -16 [-18--18]"));
        assert_ne!(told("density_function", json!({"type": "nonsense"})), "");
        assert_ne!(told("feature", json!({"type": "nonsense"})), "");
    }

    /// What files name of the registries they are loaded with may come later, but not never.
    #[test]
    fn names_nobody_has() {
        let mut names = Named::new();
        assert_eq!(check("enchantment_provider", &json!({"type": "single", "enchantment": "t:x", "level": 1}), &mut names), Ok(()));
        assert_eq!(check("enchantment_provider", &json!({"type": "by_cost", "enchantments": "#t:y", "cost": 1}), &mut names), Ok(()));
        assert_eq!(check("test_environment", &json!({"type": "clock_time", "clock": "overworld", "time": 1}), &mut names), Ok(()));
        let one = |names: &Named| codec::unbound(names, |_, _| false);
        assert_eq!(one(&names), [("enchantment", "Unbound values in registry ResourceKey[minecraft:root / minecraft:enchantment]: [t:x]".to_string())]);
        names.remove(&("enchantment", false, "t:x".to_string()));
        assert_eq!(one(&names), [("enchantment", "Unbound tags in registry ResourceKey[minecraft:root / minecraft:enchantment]: [t:y]".to_string())]);
    }

    /// A biome is taken without those of its features that cannot be read.
    #[test]
    fn a_biome_without_some_of_its_features() {
        let mut names = Named::new();
        let biome = |features: Value| {
            json!({"has_precipitation": true, "temperature": 1, "downfall": 1, "effects": {"water_color": 5}, "carvers": [], "features": features})
        };
        assert_eq!(check("worldgen/biome", &biome(json!([["a:b", "#c:d", 5], 7])), &mut names), Ok(()));
        assert_eq!(names.iter().map(|n| n.2.as_str()).collect::<Vec<_>>(), ["a:b"]);
        assert!(check("worldgen/biome", &biome(json!(7)), &mut names).is_err());
        // (A step is a list or a tag, not one feature.)
        assert_eq!(check("worldgen/biome", &biome(json!(["d:e"])), &mut names), Ok(()));
        assert_eq!(names.len(), 1);
        codec::left_out();
    }
}
