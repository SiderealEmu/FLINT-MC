//! Loot rolled in the world: what a table is told about the place it is rolled in, and blocks of
//! two halves. Compared with vanilla by tools/parity/loot_places.py.

use super::commands::start_packs::own_process;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack, st};
use super::*;
use crate::nbt::Tag;
use serde_json::{Value, json};

/// A table that gives one paper with the names of the conditions that held.
fn probe() -> Value {
    let entity = |who: &str, p: Value| json!({"type": "entity_properties", "entity": who, "predicate": p});
    let block = |b: &str| json!({"type": "match_block", "blocks": b});
    let at = |b: &str| json!({"type": "location_check", "predicate": {"block": {"blocks": b}}});
    let conditions = [
        ("player", entity("this", json!({"entity_type": "player"}))),
        ("nobody", json!({"type": "inverted", "term": entity("this", json!({}))})),
        ("tnt", entity("this", json!({"entity_type": "tnt"}))),
        ("pig", entity("this", json!({"entity_type": "pig"}))),
        ("tagged", entity("this", json!({"entity_tags": {"any_of": ["it"]}}))),
        ("by player", entity("attacker", json!({"entity_type": "player"}))),
        ("clicked", entity("interacting_entity", json!({"entity_type": "player"}))),
        ("stick", json!({"type": "match_tool", "predicate": {"items": "stick"}})),
        ("shears", json!({"type": "match_tool", "predicate": {"items": "shears"}})),
        ("upper", json!({"type": "match_block", "state": {"half": "upper"}})),
        ("lower", json!({"type": "match_block", "state": {"half": "lower"}})),
        ("door", block("oak_door")),
        ("still there", json!({"type": "any_of", "terms": [at("oak_door"), at("tall_grass"), at("chest"), at("oak_planks")]})),
        ("empty", json!({"type": "match_block", "nbt": "{Items:[],CustomName:'Box'}"})),
        ("in the block", json!({"type": "location_check", "predicate": {"position": {"y": {"min": -59.99, "max": -59.01}}}})),
        ("on the ground", json!({"type": "location_check", "predicate": {"position": {"y": {"min": -60, "max": -60}}}})),
    ];
    let notes: Vec<Value> = conditions.into_iter().map(|(name, c)| json!({"type": "set_custom_data", "tag": format!("{{{name:?}:1b}}"), "condition": c})).collect();
    json!({"type": "generic", "pools": [
        {"rolls": 1, "entries": [{"type": "item", "name": "paper", "modifier": notes}]},
        {"rolls": 1, "entries": [{"type": "dynamic", "name": "contents"}]},
        {"rolls": 1, "entries": [{"type": "slots", "slot_source": "p:all"}]},
    ]})
}

/// What lies around: the names on every paper, and other items by name; then it is gone.
fn dropped(s: &mut Sim) -> Vec<String> {
    let mut out = Vec::new();
    for e in s.entities.values() {
        if let Body::Item { stack, .. } = &e.body {
            out.push(match stack.component("custom_data") {
                Some(Tag::Compound(c)) => {
                    let mut names: Vec<&str> = c.0.iter().map(|(k, _)| k.as_str()).collect();
                    names.sort();
                    names.join(", ")
                }
                _ => format!("{} {}", stack.count, stack.info().name),
            });
        }
    }
    out.sort();
    s.entities.retain(|_, e| !matches!(e.body, Body::Item { .. }));
    out
}

fn run(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

fn tick_mobs(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_mobs();
    }
}

/// A player in survival at some distance, with this in hand.
fn miner(s: &mut TestSim, tool: &str) -> i32 {
    let (id, _) = join(s, [8.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.slots[0] = stack(tool, 1);
    id
}

#[test]
fn packs_tables_are_told_who_and_where() {
    let Some(_) = own_process(module_path!(), "packs_tables_are_told_who_and_where") else { return };
    let mut s = sim("loot-places");
    let tables = s.dir.join("datapacks/p/data/minecraft/loot_table");
    for t in ["blocks/oak_planks", "blocks/oak_door", "blocks/tall_grass", "blocks/chest", "blocks/shulker_box", "entities/pig", "shearing/sheep", "gameplay/chicken_lay", "chests/simple_dungeon"] {
        let file = tables.join(format!("{t}.json"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, probe().to_string()).unwrap();
    }
    // Slot sources may name each other.
    let slots = s.dir.join("datapacks/p/data/p/slot_source");
    std::fs::create_dir_all(&slots).unwrap();
    std::fs::write(slots.join("all.json"), r#"{"type": "group", "terms": ["p:box"]}"#).unwrap();
    std::fs::write(slots.join("box.json"), r#"{"type": "slot_range", "source": "block_entity", "slots": "container.*"}"#).unwrap();
    std::fs::write(s.dir.join("datapacks/p/pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
    run(&mut s, "reload");
    run(&mut s, "datapack enable \"file/p\"");
    let outside = |t: &str| crate::game::loot::from_outside(t);
    assert!(outside("minecraft:entities/pig") && !outside("entities/cow"));
    run(&mut s, "gamerule spawn_mobs false");
    let id = miner(&mut s, "stick");
    const P: [i32; 3] = [2, -60, 0];

    // Blocks somebody mines.
    s.set_block(P[0], P[1], P[2], st("oak_planks", &[]), true);
    s.destroy_block(id, P[0], P[1], P[2]);
    assert_eq!(dropped(&mut s), ["in the block, player, stick"]);
    for (block, y, expect) in [
        // The other half of a door breaks by itself, with its own state.
        ("oak_door", -60, ["door, in the block, lower, player, stick", "door, nobody, still there, upper"]),
        ("oak_door", -59, ["door, in the block, lower, nobody, still there", "door, player, stick, upper"]),
        // A tall plant drops before it is gone.
        ("tall_grass", -60, ["in the block, lower, player, stick, still there", "nobody, still there, upper"]),
        ("tall_grass", -59, ["in the block, lower, nobody, still there", "player, stick, still there, upper"]),
    ] {
        s.set_block(2, -60, 0, st(block, &[("half", "lower")]), false);
        s.set_block(2, -59, 0, st(block, &[("half", "upper")]), false);
        s.destroy_block(id, 2, y, 0);
        assert_eq!(dropped(&mut s), expect, "{block} at {y}");
        assert_eq!((s.world.get_block(2, -60, 0), s.world.get_block(2, -59, 0)), (0, 0));
    }
    // A chest has spilled before its table is asked, a shulker box keeps its own.
    run(&mut s, "setblock 2 -60 0 chest{CustomName:'Box',Items:[{Slot:3b,id:egg,count:2}]}");
    s.destroy_block(id, P[0], P[1], P[2]);
    assert_eq!(dropped(&mut s), ["2 egg", "empty, in the block, player, stick"]);
    run(&mut s, "setblock 2 -60 0 shulker_box{Items:[{Slot:3b,id:egg,count:2}]}");
    s.destroy_block(id, P[0], P[1], P[2]);
    assert_eq!(dropped(&mut s), ["2 egg", "2 egg", "in the block, player, stick"]);

    // Blocks that break by a command and by TNT.
    s.set_block(P[0], P[1], P[2], st("oak_planks", &[]), true);
    run(&mut s, "setblock 2 -60 0 air destroy");
    assert_eq!(dropped(&mut s), ["in the block, nobody, still there"]);
    s.set_block(P[0], P[1], P[2], st("oak_planks", &[]), true);
    run(&mut s, "summon tnt 3.5 -60 0.5 {fuse:1,Tags:[it]}");
    s.tick_entities();
    s.tick_entities();
    let got = dropped(&mut s);
    assert!(got.contains(&"in the block, still there, tagged, tnt".to_string()), "{got:?}");

    // Mobs that die, are sheared and lay an egg.
    run(&mut s, "fill -8 -61 -8 12 -61 8 bedrock");
    run(&mut s, "summon pig 2.5 -60 0.5 {NoAI:1b,Tags:[it]}");
    run(&mut s, "damage @e[tag=it,limit=1] 1000 player_attack by p1000");
    tick_mobs(&mut s, 1);
    assert_eq!(dropped(&mut s), ["by player, on the ground, pig, tagged"]);
    run(&mut s, "kill @e[type=!player]");
    dropped(&mut s);
    s.players.get_mut(&id).unwrap().inv.slots[0] = stack("shears", 1);
    run(&mut s, "summon chicken 2.5 -60 0.5 {NoAI:1b,Tags:[it],EggLayTime:1}");
    tick_mobs(&mut s, 3);
    assert_eq!(dropped(&mut s), ["on the ground, tagged"]);
    run(&mut s, "kill @e[type=!player]");
    tick_mobs(&mut s, 1);
    dropped(&mut s);

    // A chest in a minecart that nobody opened: rolled where the cart is.
    run(&mut s, "summon chest_minecart 2.5 -60 0.5 {LootTable:'chests/simple_dungeon'}");
    run(&mut s, "damage @e[type=chest_minecart,limit=1] 1000 generic");
    tick_mobs(&mut s, 1);
    assert_eq!(dropped(&mut s), ["1 chest_minecart", "nobody, on the ground"]);
}

/// Doors, beds and tall plants give what they are made of once, from whichever half.
#[test]
fn blocks_of_two_halves_drop_once() {
    let mut s = sim("two-halves");
    let id = miner(&mut s, "shears");
    let door = |half| st("oak_door", &[("half", half)]);
    let plant = |b: &str, half| st(b, &[("half", half)]);
    let bed = |part| st("white_bed", &[("part", part), ("facing", "east")]);
    const UP: [i32; 3] = [2, -59, 0];
    const EAST: [i32; 3] = [3, -60, 0];
    for (first, second, other, expect) in [
        (door("lower"), door("upper"), UP, vec!["1 oak_door"]),
        (plant("sunflower", "lower"), plant("sunflower", "upper"), UP, vec!["1 sunflower"]),
        (plant("tall_grass", "lower"), plant("tall_grass", "upper"), UP, vec!["2 short_grass"]),
        (bed("foot"), bed("head"), EAST, vec!["1 white_bed"]),
    ] {
        for creative in [false, true] {
            for at in [[2, -60, 0], other] {
                s.players.get_mut(&id).unwrap().gamemode = creative as u8;
                s.set_block(2, -60, 0, first, false);
                s.set_block(other[0], other[1], other[2], second, false);
                s.destroy_block(id, at[0], at[1], at[2]);
                let name = registry().block_of(first).name;
                assert_eq!(dropped(&mut s), if creative { vec![] } else { expect.clone() }, "{name} from {at:?}, creative: {creative}");
                assert_eq!((s.world.get_block(2, -60, 0), s.world.get_block(other[0], other[1], other[2])), (0, 0), "{name} from {at:?}");
            }
        }
    }
}

/// A real pack has whole numbers that are rounded from others of the same name.
#[test]
fn numbers_of_both_kinds_may_have_one_name() {
    use crate::game::{loot_context, predicate};
    use serde_json::{Value, json};
    let Some(_) = own_process(module_path!(), "numbers_of_both_kinds_may_have_one_name") else { return };
    let whole = json!({"type": "from_float", "input": {"type": "round", "input": {"type": "mul", "inputs": [1000, "t:n"]}}});
    let files = |float: Value| {
        let named = |kind: &str, v: &Value| (format!("context_{kind}_provider/t:n"), predicate::json_tag(v));
        predicate::set_pack_entries([named("int", &whole), named("float", &float)].into_iter());
        loot_context::check_file("context_int_provider", "t:n").and(loot_context::check_file("context_float_provider", "t:n"))
    };
    assert_eq!(files(json!({"type": "uniform", "min": "t:other", "max": 2})), Ok(()));
    assert_eq!(files(json!({"type": "mul", "inputs": [2, "t:n"]})), Err("t:n of type minecraft:context_float_provider is recursively called".into()));
    let chest = loot_context::id("chest").unwrap();
    let refused = |modifier: Value| loot_context::check("item_modifier", &modifier, chest).is_err();
    assert!(refused(json!({"type": "set_damage", "damage": "t:n"})), "that is the one that names itself");
    let level = json!({"type": "enchantment_level", "amount": 1});
    assert!(refused(json!({"type": "set_custom_model_data", "floats": {"values": [level]}})));
    assert!(refused(json!({"type": "set_enchantments", "enchantments": {"sharpness": {"type": "from_float", "input": level}}})));
}
