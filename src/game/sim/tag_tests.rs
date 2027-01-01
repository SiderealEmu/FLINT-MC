//! What the data packs' tags decide: read again at every `/reload`, by all who ask. Compared
//! with vanilla by tools/parity/tag_packs.py.

use super::commands::start_packs::own_process;
use super::brain_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::click_at;
use super::redstone_tests::{TestSim, sim, stack, st};
use super::*;
use crate::data::sounds::block_sounds;
use crate::game::command_out::CmdEvent;
use crate::game::damage::DamageKind;
use crate::game::gameevent::{self, GameEvent};
use crate::game::mob::blocks::{self, PathType};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::{BlockView, Region};
use crate::game::mob::{fluid, kinds::bee, poi, spawn, types};
use crate::nbt::{Compound, Tag as Nbt};
use crate::world::chunk::{HM_MOTION_BLOCKING, hm_test};

fn run(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

/// The only member each of these tags has in the pack.
const PACK: [(&str, &str); 24] = [
    ("block/climbable", "stone"),
    ("block/fall_damage_resetting", "stone"),
    ("block/pathfinding/damaging", "stone"),
    ("block/fences", "glass"),
    ("block/fire", "glowstone"),
    ("block/blocks_motion_in_heightmap", "oak_sign"),
    ("block/cannot_support_snow_layer", "stone"),
    ("block/enables_bubble_column_push_up", "stone"),
    ("fluid/supports_lily_pad", "lava"),
    ("fluid/entity_floatable", "lava"),
    ("fluid/swimmable", "lava"),
    ("fluid/supports_frogspawn", "lava"),
    ("item/noteblock_top_instruments", "stone"),
    ("entity_type/beehive_inhabitors", "pig"),
    ("entity_type/non_controlling_rider", "zombie"),
    ("entity_type/deflects_projectiles", "pig"),
    ("potion/douses_fire", "awkward"),
    ("point_of_interest_type/village", "beehive"),
    ("worldgen/biome/produces_corals_from_bonemeal", "plains"),
    ("block_sound_set/sounds_wooden", "stone"),
    ("game_event/vibrations", "shriek"),
    ("damage_type/is_fire", "cactus"),
    ("enchantment/curse", "sharpness"),
    ("enchantment/in_enchanting_table", "mending"),
];

/// What the game makes of each tag: of one that vanilla has in it, and of the pack's.
fn answers(s: &mut TestSim) -> Vec<(&'static str, bool, bool)> {
    let of = |name: &str| st(name, &[]);
    let path = |name: &str| blocks::path_type(st(name, &[]));
    let potion = |name: &str| {
        let mut c = Compound::new();
        c.insert("potion", Nbt::String(format!("minecraft:{name}")));
        crate::game::effect::potion_is(Some(&Nbt::Compound(c)), "minecraft:douses_fire")
    };
    let biome = |name: &str| spawn::biome_in(registry().biome(name).unwrap() as u8, "produces_corals_from_bonemeal");
    let sounds = |name: &str| block_sounds(st(name, &[])).unwrap().wooden();
    // On blocks put down for it.
    let on = |s: &mut TestSim, below: &str, what: &str| {
        s.set_block_flags([4, -60, 4], of(below), 2 | 16);
        s.set_block_flags([4, -59, 4], ids::AIR, 2 | 16);
        crate::game::place::can_survive(&s.world, 4, -59, 4, of(what))
    };
    let column = |s: &mut TestSim, below: &str| {
        s.command_setblock([0, -61, 0], below);
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            s.command_setblock([x, -60, z], "bedrock");
        }
        s.command_setblock([0, -60, 0], "air");
        s.command_setblock([0, -60, 0], "water");
        s.run(25);
        registry().block_of(s.bs([0, -60, 0])).name == "bubble_column"
    };
    let steered = |s: &mut TestSim, rider: &str| {
        let vehicle = s.summon("pig", [20.5, -60.0, 20.5]).unwrap();
        let rider = s.summon(rider, [20.5, -60.0, 20.5]).unwrap();
        assert!(s.start_riding(rider, vehicle, true));
        let steered = s.mobs.list[&vehicle].has_controlling_passenger();
        s.mobs.list.retain(|_, m| m.id != rider && m.id != vehicle);
        steered
    };
    // `NoteBlock.useItemOn`: the click passes, so that the item is used.
    let tuned = |s: &mut TestSim, item: &str| {
        let id = *s.players.keys().next().unwrap();
        s.players.get_mut(&id).unwrap().inv.slots[0] = stack(item, 1);
        s.set_block_flags([1, -60, 8], of("note_block"), 2 | 16);
        s.set_block_flags([1, -59, 8], ids::AIR, 2 | 16);
        click_at(s, id, [1, -60, 8], 1.0);
        let note = registry().prop(s.bs([1, -60, 8]), "note") != Some("0");
        assert_eq!(note, s.bs([1, -59, 8]) == ids::AIR, "{item}");
        note
    };
    // Shots are turned back; a wind charge so soon after its start flies on.
    let misses = |s: &mut TestSim, who: &str, shot: &str| {
        let at = [5.5, -60.0, -5.5];
        s.summon_nbt(who, at, &nbt("{NoAI:1b}")).unwrap();
        let shot = s.summon_nbt(shot, [at[0] - 2.9, at[1] + 0.3, at[2]], &nbt("{Motion:[3d,0d,0d]}")).unwrap();
        super::shulker_tests::run(s, 1);
        let missed = s.mobs.list.get(&shot).is_some_and(|m| m.vel[0] < 0.0 || m.ty == ty::WIND_CHARGE);
        s.mobs.list.retain(|_, _| false);
        missed
    };
    // Blocks put down once: what was remembered of them must go.
    let harmful = |s: &mut TestSim, x: i32, what: &str| {
        if s.bs([x, -60, -8]) == ids::AIR {
            s.set_block_flags([x, -60, -8], of(what), 2 | 16);
        }
        Region::new(&s.world).walk_type(x, -60, -8, s.world.dim.min_y()) == PathType::Damaging
    };
    let enchants = |tag: &str, name: &str| crate::game::enchant::tag(tag).iter().any(|&e| crate::game::enchant::all()[e as usize].key == name);
    vec![
        ("climbable", blocks::climbable(of("ladder")), blocks::climbable(of("stone"))),
        ("fall_damage_resetting", blocks::breaks_fall(of("cobweb")), blocks::breaks_fall(of("stone"))),
        ("remembered ground", harmful(s, 8, "cactus"), harmful(s, 11, "stone")),
        ("damaging", path("cactus") == PathType::Damaging, path("stone") == PathType::Damaging),
        ("fences", path("oak_fence") == PathType::Fence, path("glass") == PathType::Fence),
        ("fire", path("fire") == PathType::Fire, path("glowstone") == PathType::Fire),
        ("height map", hm_test(HM_MOTION_BLOCKING, of("dirt")), hm_test(HM_MOTION_BLOCKING, of("oak_sign"))),
        ("snow", !on(s, "ice", "snow"), !on(s, "stone", "snow")),
        ("bubble column", column(s, "soul_sand"), column(s, "stone")),
        ("lily pad", on(s, "water", "lily_pad"), on(s, "lava", "lily_pad")),
        ("frogspawn", on(s, "water", "frogspawn"), on(s, "lava", "frogspawn")),
        ("floats", fluid::FLOATABLE.has(1), fluid::FLOATABLE.has(2)),
        ("swims", fluid::SWIMMABLE.has(1), fluid::SWIMMABLE.has(2)),
        ("note block tops", !tuned(s, "zombie_head"), !tuned(s, "stone")),
        ("hives", bee::lives_in_hives(ty::BEE), bee::lives_in_hives(ty::PIG)),
        ("riders", !steered(s, "slime"), !steered(s, "zombie")),
        ("riders by name", types::is(ty::SLIME, "non_controlling_rider"), types::is(ty::ZOMBIE, "non_controlling_rider")),
        ("arrows turned back", misses(s, "breeze", "arrow"), misses(s, "pig", "arrow")),
        ("wind charges", !misses(s, "pig", "wind_charge"), misses(s, "pig", "wind_charge")),
        ("potions", potion("water"), potion("awkward")),
        ("village", poi::Kind::Home.is_village(), poi::Kind::Beehive.is_village()),
        ("corals", biome("warm_ocean"), biome("plains")),
        ("wooden", sounds("oak_planks"), sounds("stone")),
        ("vibrations", GameEvent::Step.is(gameevent::Tag::Vibrations), GameEvent::Shriek.is(gameevent::Tag::Vibrations)),
        ("fire damage", DamageKind::Lava.is_fire(), DamageKind::Cactus.is_fire()),
        ("curses", enchants("curse", "binding_curse"), enchants("curse", "sharpness")),
        ("enchanting table", enchants("in_enchanting_table", "unbreaking"), enchants("in_enchanting_table", "mending")),
    ]
}

#[test]
fn tags_count_at_once_after_a_reload() {
    let Some(_) = own_process(module_path!(), "tags_count_at_once_after_a_reload") else { return };
    let mut s = sim("tags");
    run(&mut s, "gamerule spawn_mobs false");
    let (id, _rx) = join(&mut s, [1.5, -60.0, 6.5]);
    let vine = [2, -58, 6];
    s.set_block_flags(vine, st("vine", &[("north", "true")]), 2 | 16);
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (true, false), "{what} with vanilla's tags");
    }
    // What is kept of what is around a player, while neither they nor a block there moves.
    let held = |s: &Sim| !s.nook(s.players.get(&id).unwrap()).is_open(vine, vine);
    assert!(held(&s), "a vine with vanilla's tags");
    let tags = s.dir.join("datapacks/p/data/minecraft/tags");
    for (tag, only) in PACK {
        let file = tags.join(format!("{tag}.json"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, serde_json::json!({"replace": true, "values": [only]}).to_string()).unwrap();
    }
    std::fs::write(s.dir.join("datapacks/p/pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
    run(&mut s, "reload");
    run(&mut s, "datapack enable \"file/p\"");
    assert!(!held(&s), "a vine with the pack's tags");
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (false, true), "{what} with the pack's tags");
    }
    // And back.
    assert!(!held(&s), "a vine with the pack's tags");
    run(&mut s, "datapack disable \"file/p\"");
    assert!(held(&s), "a vine with vanilla's tags again");
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (true, false), "{what} with vanilla's tags again");
    }
}

/// Tags that vanilla has empty, or that count only together with something else.
#[test]
fn packs_say_what_suffocates_and_what_hurts_nobody() {
    let Some(_) = own_process(module_path!(), "packs_say_what_suffocates_and_what_hurts_nobody") else { return };
    let mut s = sim("tags-breath");
    let suffocate = || {
        ["stone", "oak_planks", "oak_slab", "glass", "soul_sand"].map(|b| crate::data::reloaded::suffocates(st(b, &[])))
    };
    let hurts = || [(ty::PIG, "cactus"), (ty::PIG, "wither_rose"), (ty::FOX, "cactus")].map(|(t, b)| spawn::dangerous(types::get(t), st(b, &[])));
    assert_eq!((suffocate(), hurts()), ([true, true, false, false, true], [true, true, true]));
    let only = |what: &str| format!(r#"{{"replace": true, "values": [{what}]}}"#);
    let files = [("causes_suffocation", only(r#""oak_planks", "oak_slab", "glass""#)), ("default_immune_to", only(r#""cactus""#))];
    let files = files.each_ref().map(|(n, text)| (format!("minecraft/tags/block/{n}.json"), text.as_str()));
    write_pack(&s, "p", &files.each_ref().map(|(n, text)| (n.as_str(), *text)));
    run(&mut s, "reload");
    run(&mut s, "datapack enable \"file/p\"");
    // (Slabs are not whole, glass and soul sand have their own rule, and so does the fox.)
    assert_eq!((suffocate(), hurts()), ([false, true, false, false, true], [false, true, true]));
    run(&mut s, "datapack disable \"file/p\"");
    assert_eq!((suffocate(), hurts()), ([true, true, false, false, true], [true, true, true]));
}

/// Switching a pack on or off is about the packs that are known: one that came since is not one that somebody
/// turned off, so the next `/reload` takes it (and `/datapack list` knows it).
#[test]
fn a_new_pack_is_not_a_disabled_one() {
    let Some(_) = own_process(module_path!(), "a_new_pack_is_not_a_disabled_one") else { return };
    let mut s = sim("new-packs");
    let on = |s: &Sim| s.cmd.fns.selected.join(" ");
    write_pack(&s, "p", &[("a/function/p.mcfunction", "say p")]);
    run(&mut s, "reload");
    assert_eq!(on(&s), "vanilla file/p");
    write_pack(&s, "q", &[("a/function/q.mcfunction", "say q")]);
    run(&mut s, "datapack disable \"file/p\"");
    assert_eq!(on(&s), "vanilla");
    run(&mut s, "datapack enable \"file/q\"");
    assert_eq!(on(&s), "vanilla", "nobody has looked for new ones yet");
    run(&mut s, "reload");
    assert_eq!(on(&s), "vanilla file/q");
    // What the list has found is known, so it is turned off with the next change.
    write_pack(&s, "r", &[("a/function/r.mcfunction", "say r")]);
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    run(&mut s, "reload");
    assert_eq!(on(&s), "vanilla file/q file/p");
}

/// Write a pack with these files into the world's folder.
pub(super) fn write_pack(s: &TestSim, name: &str, files: &[(&str, &str)]) {
    let root = s.dir.join("datapacks").join(name);
    for (path, text) in files {
        let file = root.join("data").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    std::fs::write(root.join("pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
}

/// What the files of a pack say of each other counts from its first load on: functions name its
/// advancements, predicates other predicates.
#[test]
fn a_packs_files_know_each_other_at_once() {
    let Some(_) = own_process(module_path!(), "a_packs_files_know_each_other_at_once") else { return };
    let mut s = sim("know-each-other");
    s.run_tick();
    let done = |what: &str| format!(r#"{{"type": "any_of", "terms": [{what}]}}"#);
    let (one, two) = (done(r#""a:two""#), done(r#"{"type": "weather_check"}"#));
    let click = r#"{"criteria": {"x": {"trigger": "impossible"}}}"#;
    let grant = |name: &str| format!("advancement grant @a only a:{name}\nexecute if predicate a:one if block 0 -62 0 #soils run scoreboard players add #ran o 1\n");
    // (Many packs put tags of their own into the game's namespace.)
    let recipe = r##"{"type": "crafting_shapeless", "ingredients": ["#minecraft:clods"], "result": "stone"}"##;
    write_pack(&s, "p", &[("minecraft/tags/block/soils.json", r#"{"values": ["dirt"]}"#), ("minecraft/tags/item/clods.json", r#"{"values": ["clay_ball"]}"#), ("a/recipe/clod.json", recipe)]);
    write_pack(&s, "p", &[("a/advancement/click.json", click), ("a/function/f.mcfunction", &grant("click")), ("a/function/g.mcfunction", &grant("clack")), ("a/predicate/one.json", &one), ("a/predicate/two.json", &two)]);
    run(&mut s, "scoreboard objectives add o dummy");
    let (p, _rx) = join(&mut s, [8.5, -60.0, 0.5]);
    s.adv_join(p);
    run(&mut s, "forceload add 0 0");
    s.run_tick();
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    let ran = |s: &mut TestSim, f: &str| {
        run(s, "advancement revoke @a everything");
        run(s, "scoreboard players set #ran o 0");
        run(s, &format!("function a:{f}"));
        let has = ["click", "clack"].map(|a| run(s, &format!("execute if entity @a[advancements={{a:{a}=true}}]")).starts_with("Test passed"));
        (run(s, "scoreboard players get #ran o").contains("has 1 "), has)
    };
    assert_eq!(ran(&mut s, "f"), (true, [true, false]));
    assert!(crate::game::recipe::recipes().by_name("a:clod").is_some());
    assert_eq!(ran(&mut s, "g"), (false, [false, false]));
    // An advancement that comes with a reload, and one that goes.
    write_pack(&s, "p", &[("a/advancement/clack.json", click)]);
    std::fs::remove_file(s.dir.join("datapacks/p/data/a/advancement/click.json")).unwrap();
    run(&mut s, "reload");
    assert_eq!(ran(&mut s, "g"), (true, [false, true]));
    assert_eq!(ran(&mut s, "f"), (false, [false, false]));
}

/// What an advancement does "every tick" comes at the player's own turn, not before the levels
/// tick: a player who just joined is a tick old by then, not none (0 is every so many ticks), and hears
/// of the place where they are after 19 more.
#[test]
fn a_players_first_ticks_are_as_vanillas() {
    let Some(_) = own_process(module_path!(), "a_players_first_ticks_are_as_vanillas") else { return };
    let mut s = sim("first-ticks");
    s.run_tick();
    let every = |n: i32| format!(r#", "conditions": {{"player": {{"type": "entity_properties", "entity": "this", "predicate": {{"periodic_tick": {n}}}}}}}"#);
    let mut files = Vec::new();
    for (name, trigger, conditions) in [("first", "tick", String::new()), ("three", "tick", every(3)), ("ages", "tick", every(6000)), ("place", "location", String::new())] {
        files.push((format!("a/advancement/{name}.json"), format!(r#"{{"criteria": {{"x": {{"trigger": "{trigger}"{conditions}}}}}, "rewards": {{"function": "a:{name}"}}}}"#)));
        let again = if name == "first" { String::new() } else { format!("advancement revoke @s only a:{name}\n") };
        files.push((format!("a/function/{name}.mcfunction"), format!("{again}execute store result storage a:t now int 1 run time query gametime\ndata modify storage a:t {name} append from storage a:t now\n")));
    }
    write_pack(&s, "p", &files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    let before = s.world.game_time();
    let (p, _rx) = join(&mut s, [8.5, -60.0, 0.5]);
    s.adv_join(p);
    for _ in 0..25 {
        s.run_tick();
    }
    // (How many ticks after the join, the first tick being 1.)
    let mut at = |name: &str| -> Vec<i64> {
        let said = run(&mut s, &format!("data get storage a:t {name}"));
        said.split(['[', ']', ',', ' ']).filter_map(|n| n.parse::<i64>().ok()).map(|n| n - before as i64).collect()
    };
    assert_eq!(at("first"), [1]);
    assert_eq!(at("three"), [3, 6, 9, 12, 15, 18, 21, 24]);
    assert_eq!(at("place"), [20]);
    assert_eq!(at("ages"), [0; 0]);
}

/// And before what the tick brings the player: an effect that ends in it is still there for "every
/// tick", as it was for the `#tick` functions.
#[test]
fn every_tick_comes_before_a_players_own_turn() {
    let Some(_) = own_process(module_path!(), "every_tick_comes_before_a_players_own_turn") else { return };
    let mut s = sim("before-their-turn");
    s.run_tick();
    let fast = r#"{"type": "entity_properties", "entity": "this", "predicate": {"effects": {"minecraft:speed": {}}}}"#;
    let every = format!(r#"{{"criteria": {{"x": {{"trigger": "tick", "conditions": {{"player": {fast}}}}}}}, "rewards": {{"function": "a:seen"}}}}"#);
    write_pack(&s, "p", &[
        ("a/advancement/fast.json", &every),
        ("a/predicate/fast.json", fast),
        ("a/function/seen.mcfunction", "advancement revoke @s only a:fast\nscoreboard players add #every o 1\n"),
        ("a/function/tick.mcfunction", "execute as @a if predicate a:fast run scoreboard players add #tick o 1\n"),
        ("minecraft/tags/function/tick.json", r#"{"values": ["a:tick"]}"#),
    ]);
    run(&mut s, "scoreboard objectives add o dummy");
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    let (p, _rx) = join(&mut s, [8.5, -60.0, 0.5]);
    s.adv_join(p);
    s.run_tick();
    run(&mut s, "effect give @a speed 1");
    for _ in 0..25 {
        s.run_tick();
    }
    let mut had = |who: &str| run(&mut s, &format!("scoreboard players get {who} o")).split("has ").nth(1).map(|n| n.split(' ').next().unwrap().to_string());
    assert_eq!([had("#tick"), had("#every")], [Some("20".into()), Some("20".into())]);
}

/// What a player earns in their own turn is told in the next tick, after the advancements that ask every
/// tick: a function of theirs may have taken it back by then, and nobody hears of it (vanilla's
/// `ServerPlayer.tick`; data packs that watch what players do work like this).
#[test]
fn what_is_taken_back_is_not_told() {
    let Some(_) = own_process(module_path!(), "what_is_taken_back_is_not_told") else { return };
    let mut s = sim("taken-back");
    s.run_tick();
    write_pack(&s, "p", &[
        ("a/advancement/here.json", r#"{"criteria": {"x": {"trigger": "location"}}, "rewards": {"function": "a:here"}}"#),
        ("a/advancement/every.json", r#"{"criteria": {"x": {"trigger": "tick"}}, "rewards": {"function": "a:every"}}"#),
        ("a/advancement/stays.json", r#"{"criteria": {"x": {"trigger": "impossible"}}}"#),
        ("a/function/here.mcfunction", "scoreboard players add #here o 1\n"),
        ("a/function/every.mcfunction", "advancement revoke @s only a:here\nadvancement revoke @s only a:every\n"),
    ]);
    run(&mut s, "scoreboard objectives add o dummy");
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    s.adv_join(p);
    let mut told = |s: &mut TestSim, ticks: usize| {
        while rx.try_recv().is_ok() {}
        (0..ticks).for_each(|_| s.run_tick());
        std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Cmd(c) if matches!(**c, CmdEvent::Advancements { .. }))).count()
    };
    assert_eq!(told(&mut s, 1), 1, "all there is, at first");
    assert_eq!(told(&mut s, 60), 0);
    assert!(run(&mut s, "scoreboard players get #here o").contains("has 3 ") || run(&mut s, "scoreboard players get #here o").contains("has 4 "));
    run(&mut s, "advancement grant @a only a:stays");
    assert_eq!(told(&mut s, 1), 1, "what stays is told with the next tick");
}

/// All of a player's own turn (`ServerPlayer.doTick`) is over before the next one's begins: what they pick up, the
/// scores that follow them, and only then what advancements ask of their place.
#[test]
fn a_players_turn_is_over_before_the_next_ones() {
    let Some(_) = own_process(module_path!(), "a_players_turn_is_over_before_the_next_ones") else { return };
    let mut s = sim("whole-turns");
    s.run_tick();
    let look = ["xp run scoreboard players get p1000 xp", "total run data get entity p1000 XpTotal", "picked run scoreboard players get p1000 picked", "lying if entity @e[type=item]",
        "ground run data get entity p1000 OnGround", "height run data get entity p1000 Pos[1] 100"];
    let look: String = look.iter().map(|l| l.split_once(' ').unwrap()).map(|(name, how)| format!("execute store result storage a:t {{who:me}}.{name} int 1 {how}\n")).collect();
    let look = |who: &str| look.replace("{who:me}", who);
    write_pack(&s, "p", &[
        ("a/advancement/look.json", r#"{"criteria": {"x": {"trigger": "location"}}, "rewards": {"function": "a:look"}}"#),
        ("a/function/look.mcfunction", "advancement revoke @s only a:look\nexecute if entity @s[name=p1000] run function a:one\nexecute if entity @s[name=p1001] run function a:two\n"),
        ("a/function/one.mcfunction", &(look("one") + "ride @s mount @e[type=pig,limit=1]\n")),
        ("a/function/two.mcfunction", &look("two")),
        ("a/function/tick.mcfunction", "experience add p1000 1 points\nexecute at p1000 run summon item ~ ~ ~ {Item:{id:stone,count:1},PickupDelay:0}\n"),
        ("minecraft/tags/function/tick.json", r#"{"values": ["a:tick"]}"#),
    ]);
    run(&mut s, "scoreboard objectives add xp xp");
    run(&mut s, "scoreboard objectives add picked minecraft.picked_up:minecraft.stone");
    let (one, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (two, _rx2) = join(&mut s, [6.5, -60.0, 6.5]);
    (s.adv_join(one), s.adv_join(two));
    s.run_tick();
    run(&mut s, "summon pig 3.5 -60 3.5 {NoAI:1b}");
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    let mut n = 0;
    while !run(&mut s, "data get storage a:t two").contains("height") {
        s.run_tick();
        n += 1;
        assert!(n < 30);
    }
    let seen = |s: &mut TestSim, who: &str| {
        ["xp", "total", "picked", "lying", "ground", "height"].map(|f| run(s, &format!("data get storage a:t {who}.{f}")).split(": ").nth(1).and_then(|n| n.trim().parse::<i32>().ok()))
    };
    let all = [n, n, n, 0, 1, -6000].map(Some);
    assert_eq!(seen(&mut s, "one"), all);
    // Who got on something as their turn ended is still where they were, and on their feet.
    assert_eq!(seen(&mut s, "two"), all);
    assert_eq!(s.players[&one].feet(), [0.5, -60.0, 0.5]);
    assert!(s.players[&one].vehicle.is_some());
    s.run_tick();
    assert!(!s.players[&one].on_ground() && s.players[&one].feet()[1] > -59.9);
}

/// What a mob wears finds it a tick older already (`LivingEntity.baseTick` after `Entity.tickCount++`).
#[test]
fn a_mob_grows_older_before_its_things_act() {
    let Some(dir) = own_process(module_path!(), "a_mob_grows_older_before_its_things_act") else { return };
    let cost = serde_json::json!({"base": 1, "per_level_above_first": 1});
    let seventh = serde_json::json!({"type": "entity_properties", "entity": "this", "predicate": {"periodic_tick": 7}});
    let zap = serde_json::json!({"description": "", "supported_items": "#enchantable/armor", "weight": 1, "max_level": 1, "min_cost": cost, "max_cost": cost, "anvil_cost": 1, "slots": ["armor"],
        "effects": {"tick": [{"requirements": seventh, "effect": {"type": "run_function", "function": "a:seventh"}}]}});
    let root = dir.join("datapacks/z");
    std::fs::create_dir_all(root.join("data/a/enchantment")).unwrap();
    std::fs::write(root.join("pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": ""}}"#).unwrap();
    std::fs::write(root.join("data/a/enchantment/zap.json"), zap.to_string()).unwrap();
    crate::game::sim::commands::start_packs::read(&dir, None);
    let mut s = sim("older-first");
    let (_, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    write_pack(&s, "p", &[("a/function/seventh.mcfunction", "scoreboard players add seen n 1\n")]);
    run(&mut s, "scoreboard objectives add n dummy");
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    run(&mut s, "summon zombie 3.5 -60 3.5 {NoAI:1b,equipment:{feet:{id:leather_boots,components:{enchantments:{\"a:zap\":1}}}}}");
    let seen: Vec<bool> = (0..15).map(|_| {
        s.run_tick();
        run(&mut s, "execute if score seen n matches 1..").contains("passed") && run(&mut s, "scoreboard players reset seen n").contains("Reset")
    }).collect();
    assert_eq!(seen.iter().enumerate().filter(|(_, x)| **x).map(|(i, _)| i + 1).collect::<Vec<_>>(), [7, 14]);
}

/// They are asked among the entities of their level: what a function of theirs summons there waits
/// for the next tick, in a level that comes later it has a turn in this one.
#[test]
fn players_are_asked_among_the_entities() {
    let Some(_) = own_process(module_path!(), "players_are_asked_among_the_entities") else { return };
    let mut s = sim("asked-among-them");
    // (Side by side, a level that is reached for all of a sudden goes first: apart.rs.)
    s.sides.never = true;
    s.run_tick();
    write_pack(&s, "p", &[
        ("a/advancement/once.json", r#"{"criteria": {"x": {"trigger": "tick"}}, "rewards": {"function": "a:once"}}"#),
        ("a/function/once.mcfunction", "summon tnt 8.5 -50 0.5 {fuse:30}\nexecute in the_nether run summon tnt 8.5 200 0.5 {fuse:30}\n"),
    ]);
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    // (Entities have turns where the land around them is there too, and what was in it.)
    run(&mut s, "execute in the_nether run forceload add -16 -16 31 31");
    run(&mut s, "execute in the_nether run summon tnt 8.5 100 0.5 {fuse:9000}");
    for _ in 0..4000 {
        s.run_tick();
        if run(&mut s, "execute in the_nether if entity @e[type=tnt,nbt={fuse:8990s}]").starts_with("Test passed") {
            break;
        }
        run(&mut s, "execute in the_nether unless entity @e[type=tnt] run summon tnt 8.5 100 0.5 {fuse:9000}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    run(&mut s, "execute in the_nether as @e[type=tnt] run kill @s");
    let (p, _rx) = join(&mut s, [8.5, -60.0, 0.5]);
    s.run_tick();
    s.adv_join(p);
    s.run_tick();
    let fuse = |s: &mut TestSim, d: &str| run(s, &format!("execute in {d} positioned 8 -50 0 run data get entity @e[type=tnt,distance=0..,limit=1] fuse")).split(": ").nth(1).map(str::to_string);
    assert_eq!([fuse(&mut s, "overworld"), fuse(&mut s, "the_nether")], [Some("30s".into()), Some("29s".into())]);
    s.run_tick();
    assert_eq!([fuse(&mut s, "overworld"), fuse(&mut s, "the_nether")], [Some("29s".into()), Some("28s".into())]);
}

/// A player's place is after the creatures and things that came into the level before them, or right after
/// what they ride.
#[test]
fn players_are_asked_after_those_before_them() {
    let Some(_) = own_process(module_path!(), "players_are_asked_after_those_before_them") else { return };
    let mut s = sim("asked-after-them");
    s.run_tick();
    let look = |at: &str| -> String {
        ["cloud_old", "tnt_old", "cloud_new", "tnt_new", "cloud_last", "tnt_last"].iter().map(|e| {
            let field = if e.starts_with("cloud") { "Age" } else { "fuse" };
            format!("execute store result score {e} {at} run data get entity @e[tag={e},limit=1] {field}\n")
        }).collect()
    };
    write_pack(&s, "p", &[
        ("a/advancement/each.json", r#"{"criteria": {"x": {"trigger": "tick"}}, "rewards": {"function": "a:each"}}"#),
        ("a/function/each.mcfunction", &format!("advancement revoke @s only a:each\n{}", look("asked"))),
        ("a/function/tick.mcfunction", &look("tick")),
        ("minecraft/tags/function/tick.json", r#"{"values": ["a:tick"]}"#),
    ]);
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    run(&mut s, "scoreboard objectives add asked dummy");
    run(&mut s, "scoreboard objectives add tick dummy");
    run(&mut s, "forceload add -16 -16 31 31");
    let two = |s: &mut TestSim, n: &str| {
        run(s, &format!("summon area_effect_cloud 8.5 -50 8.5 {{Tags:[\"cloud_{n}\"],Duration:9000}}"));
        run(s, &format!("summon tnt 8.5 -60 8.5 {{Tags:[\"tnt_{n}\"],fuse:9000}}"));
    };
    for _ in 0..4000 {
        s.run_tick();
        run(&mut s, "execute unless entity @e[tag=cloud_old] run summon area_effect_cloud 8.5 -50 8.5 {Tags:[\"cloud_old\"],Duration:9000}");
        run(&mut s, "execute unless entity @e[tag=tnt_old] run summon tnt 8.5 -60 8.5 {Tags:[\"tnt_old\"],fuse:9000}");
        if run(&mut s, "execute if score cloud_old tick matches 5.. if score tnt_old tick matches ..8995").starts_with("Test passed") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    s.adv_join(p);
    // (Tests give players their numbers.)
    s.next_id = s.next_id.max(p + 10);
    two(&mut s, "new");
    run(&mut s, "summon minecart 0.5 -60 4.5 {Tags:[\"cart\"]}");
    two(&mut s, "last");
    s.run_tick();
    s.run_tick();
    let before = |s: &mut TestSim| -> Vec<bool> {
        s.run_tick();
        ["cloud_old", "tnt_old", "cloud_new", "tnt_new", "cloud_last", "tnt_last"].iter().map(|e| {
            let was = |s: &mut TestSim, at: &str| run(s, &format!("scoreboard players get {e} {at}")).split_whitespace().find_map(|w| w.parse::<i32>().ok()).unwrap();
            let (tick, asked) = (was(s, "tick"), was(s, "asked"));
            let gone_on = if e.starts_with("cloud") { asked - tick } else { tick - asked };
            assert!((0..2).contains(&gone_on), "{e}: {tick}, then {asked}");
            gone_on == 1
        }).collect()
    };
    assert_eq!(before(&mut s), [true, true, false, false, false, false]);
    assert!(run(&mut s, "ride @a[limit=1] mount @e[tag=cart,limit=1]").contains("started riding"));
    assert_eq!(before(&mut s), [true, true, true, true, false, false]);
    run(&mut s, "ride @a[limit=1] dismount");
    assert_eq!(before(&mut s), [true, true, false, false, false, false]);
}

/// A function whose text is the same stays as it is, unless something else in the packs is new:
/// its lines may name that.
#[test]
fn only_what_changed_is_read_again() {
    let Some(_) = own_process(module_path!(), "only_what_changed_is_read_again") else { return };
    let mut s = sim("changed-files");
    s.run_tick();
    let table = |item: &str| format!(r#"{{"type": "chest", "pools": [{{"rolls": 1, "entries": [{{"type": "item", "name": "{item}"}}]}}]}}"#);
    write_pack(&s, "p", &[
        ("a/function/same.mcfunction", "execute if block 0 -61 0 #a:soil run return 7\n"),
        ("a/function/other.mcfunction", "return 1\n"),
        ("a/function/wrong.mcfunction", "no such command\n"),
        ("a/tags/block/soil.json", r#"{"values": ["dirt"]}"#),
        ("a/loot_table/l.json", &table("stone")),
        ("a/advancement/x.json", r#"{"criteria": {"x": {"trigger": "impossible"}}}"#),
    ]);
    run(&mut s, "forceload add 0 0");
    s.set_block_flags([0, -61, 0], st("sand", &[]), 2 | 16);
    run(&mut s, "datapack list");
    run(&mut s, "datapack enable \"file/p\"");
    s.run_tick();
    let f = |s: &TestSim, id: &str| s.cmd.fns.fns.get(id).cloned();
    let answer = |s: &mut TestSim, f: &str| run(s, &format!("function a:{f}")).split("returned ").nth(1).map(str::to_string);
    let (same, other, tree) = (f(&s, "a:same").unwrap(), f(&s, "a:other").unwrap(), s.cmd.adv.tree.clone());
    assert!(f(&s, "a:wrong").is_none());
    assert_eq!((answer(&mut s, "same"), answer(&mut s, "other").as_deref()), (None, Some("1")));

    write_pack(&s, "p", &[("a/function/other.mcfunction", "return 2\n"), ("a/function/new.mcfunction", "return 3\n")]);
    run(&mut s, "reload");
    s.run_tick();
    assert!(Arc::ptr_eq(&same, &f(&s, "a:same").unwrap()) && !Arc::ptr_eq(&other, &f(&s, "a:other").unwrap()) && Arc::ptr_eq(&tree, &s.cmd.adv.tree));
    assert_eq!((answer(&mut s, "other").as_deref(), answer(&mut s, "new").as_deref()), (Some("2"), Some("3")));
    // One that is gone, and one that can be read now.
    std::fs::remove_file(s.dir.join("datapacks/p/data/a/function/new.mcfunction")).unwrap();
    write_pack(&s, "p", &[("a/function/wrong.mcfunction", "return 4\n")]);
    run(&mut s, "reload");
    assert!(f(&s, "a:new").is_none());
    assert_eq!(answer(&mut s, "wrong").as_deref(), Some("4"));
    // A file that is wrong leaves everything as it was, and still does when functions change.
    write_pack(&s, "p", &[("a/loot_table/l.json", "{"), ("a/function/other.mcfunction", "return 5\n")]);
    for _ in 0..2 {
        assert!(run(&mut s, "reload").ends_with("Reload failed; keeping old data"));
    }
    assert_eq!(answer(&mut s, "other").as_deref(), Some("2"));
    write_pack(&s, "p", &[("a/loot_table/l.json", &table("stone"))]);
    run(&mut s, "reload");
    assert_eq!(answer(&mut s, "other").as_deref(), Some("5"));
    // A tag that needs a table nobody has, or one that is wrong; it can do without it if it says so.
    let tables = |s: &TestSim, member: &str| write_pack(s, "p", &[("a/tags/loot_table/t.json", &format!(r#"{{"values": ["a:l", {member}]}}"#))]);
    tables(&s, r#""a:m""#);
    assert!(run(&mut s, "reload").ends_with("Reload failed; keeping old data"));
    write_pack(&s, "p", &[("a/loot_table/m.json", r#"{"pools": 1}"#)]);
    assert!(run(&mut s, "reload").ends_with("Reload failed; keeping old data"));
    std::fs::remove_file(s.dir.join("datapacks/p/data/a/loot_table/m.json")).unwrap();
    tables(&s, r#"{"id": "a:m", "required": false}"#);
    assert_eq!(run(&mut s, "reload"), "Reloading!");
    // Another member of the tag.
    write_pack(&s, "p", &[("a/tags/block/soil.json", r#"{"values": ["sand"]}"#)]);
    run(&mut s, "reload");
    s.run_tick();
    assert!(!Arc::ptr_eq(&same, &f(&s, "a:same").unwrap()) && !Arc::ptr_eq(&tree, &s.cmd.adv.tree));
    assert_eq!(answer(&mut s, "same").as_deref(), Some("7"));
    assert!(run(&mut s, "loot spawn 0 -50 0 loot a:l").contains("[Stone]"));
}

/// Like on vanilla's server (Dec 2026, 26.4.1): the vanilla pack can be switched off; its loot,
/// recipes, advancements and templates go with it, while tags stay until some pack has others.
#[test]
fn the_vanilla_pack_can_be_switched_off() {
    let Some(_) = own_process(module_path!(), "the_vanilla_pack_can_be_switched_off") else { return };
    let mut s = sim("no-vanilla");
    s.run_tick();
    write_pack(&s, "biomes", &[("a/tags/worldgen/biome/x.json", r#"{"values": ["plains"]}"#), ("a/recipe/r.json", r#"{"type": "crafting_shapeless", "ingredients": ["dirt"], "result": "stone"}"#)]);
    write_pack(&s, "logs", &[("minecraft/tags/block/logs.json", r#"{"values": ["stone"]}"#)]);
    let failed = "Reload failed; keeping old data";
    let on = |s: &mut Sim| run(s, "datapack list enabled").split_once(": ").map_or(String::new(), |(_, l)| l.replace(" (world)", "").replace(" (built-in)", ""));
    let loot = |s: &mut Sim| run(s, "loot spawn 0 -50 0 loot chests/simple_dungeon").starts_with("Dropped");
    let there = |s: &mut TestSim| {
        s.run_tick();
        let recipe = |id: &str| crate::game::recipe::recipes().by_name(id).is_some();
        let template = crate::world::worldgen::structure::template::find("igloo/top").is_some();
        (loot(s), recipe("minecraft:stick"), recipe("a:r"), !s.cmd.adv.tree.list.is_empty(), template)
    };
    run(&mut s, "datapack list");
    run(&mut s, "forceload add 0 0");
    s.set_block_flags([1, -60, 1], st("oak_log", &[]), 2 | 16);
    assert_eq!((on(&mut s).as_str(), there(&mut s)), ("[vanilla]", (true, true, false, true, true)));
    assert_eq!(run(&mut s, "datapack disable vanilla"), "Disabling data pack [vanilla (built-in)]");
    assert_eq!(run(&mut s, "datapack list enabled"), "There are no data packs enabled");
    assert_eq!(there(&mut s), (false, false, false, false, false));
    assert_eq!(run(&mut s, "datapack disable vanilla"), "Pack 'vanilla' is not enabled!");
    // No pack has block tags, so the ones from before hold; the same goes for biomes.
    assert_eq!(run(&mut s, "execute if block 1 -60 1 #logs"), "Test passed");
    assert_eq!(run(&mut s, "execute if biome 1 -60 1 #is_ocean"), "Test failed");
    assert!(run(&mut s, "execute if biome 1 -60 1 #a:x").starts_with("Can't find tag"));
    // `/reload` leaves it off.
    assert_eq!((run(&mut s, "reload").as_str(), run(&mut s, "datapack list enabled").as_str()), ("Reloading!", "There are no data packs enabled"));
    // With one block tag the swords would be left without theirs.
    assert_eq!(run(&mut s, "datapack enable \"file/logs\""), format!("Enabling data pack [file/logs (world)]\n{failed}"));
    assert_eq!(run(&mut s, "datapack enable \"file/biomes\""), "Enabling data pack [file/biomes (world)]");
    assert_eq!((on(&mut s).as_str(), there(&mut s)), ("[file/biomes]", (false, false, true, false, false)));
    assert_eq!(run(&mut s, "execute if biome 1 -60 1 #a:x"), "Test passed");
    assert!(run(&mut s, "execute if biome 1 -60 1 #is_ocean").starts_with("Can't find tag"));
    assert_eq!(run(&mut s, "execute if block 1 -60 1 #logs"), "Test passed");
    // Back again, below the other one; a biome tag that no pack has any more is gone now.
    run(&mut s, "datapack enable vanilla first");
    assert_eq!((on(&mut s).as_str(), there(&mut s)), ("[vanilla], [file/biomes]", (true, true, true, true, true)));
    run(&mut s, "datapack disable \"file/biomes\"");
    assert!(run(&mut s, "execute if biome 1 -60 1 #a:x").starts_with("Can't find tag"));
    assert_eq!(run(&mut s, "execute if biome 1 -60 1 #is_ocean"), "Test failed");
}

/// A pack's `filter` takes files away from the packs below it, vanilla's among them, but none of
/// its own, and none from the packs above it.
#[test]
fn packs_take_away_files_of_those_below() {
    let Some(_) = own_process(module_path!(), "packs_take_away_files_of_those_below") else { return };
    let mut s = sim("pack-filters");
    s.run_tick();
    let recipe = |from: &str| format!(r#"{{"type": "crafting_shapeless", "ingredients": ["{from}"], "result": "stick"}}"#);
    let (sand, clay) = (recipe("sand"), recipe("clay"));
    let one_block = |b: &str| format!(r#"{{"values": ["{b}"]}}"#);
    let (sponge, glass, ladder) = (one_block("sponge"), one_block("glass"), one_block("ladder"));
    write_pack(&s, "low", &[("a/recipe/r.json", &sand), ("a/recipe/kept.json", &sand), ("a/function/f.mcfunction", "say low"), ("a/function/g.mcfunction", "say low"), ("a/tags/block/t.json", &sponge)]);
    write_pack(&s, "top", &[("a/recipe/r.json", &clay), ("a/function/f.mcfunction", "say top"), ("a/tags/block/t.json", &glass), ("a/tags/block/flowers.json", &ladder)]);
    write_pack(&s, "over", &[("minecraft/recipe/stick.json", &sand), ("minecraft/tags/block/flowers.json", &ladder)]);
    // (A namespace of one entry goes with the path of any other.)
    let filter = r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}, "filter": {"block": [
        {"namespace": "^minecraft$", "path": "^recipe/stick\\.json$"},
        {"namespace": "^a$", "path": "^(recipe/r|function|tags/block/(t|flowers|climbable)\\.|advancement/(?!story/root)|loot_table/chests/simple|structure/igloo/top)"}]}}"#;
    std::fs::write(s.dir.join("datapacks/top/pack.mcmeta"), filter).unwrap();
    let there = |s: &mut TestSim| {
        s.run_tick();
        let recipe = |id: &str| crate::game::recipe::recipes().by_name(id).is_some();
        let template = |id: &str| crate::world::worldgen::structure::template::find(id).is_some();
        let advancements = s.cmd.adv.tree.list.len();
        let loot = ["simple_dungeon", "igloo_chest"].map(|t| run(s, &format!("loot spawn 0 -50 0 loot chests/{t}")).starts_with("Dropped"));
        ([recipe("stick"), recipe("stick_from_bamboo_item"), recipe("a:r"), recipe("a:kept")], [template("igloo/top"), template("igloo/bottom")], loot, advancements)
    };
    run(&mut s, "forceload add 0 0");
    run(&mut s, "datapack list");
    for pack in ["top", "over"] {
        run(&mut s, &format!("datapack disable \"file/{pack}\""));
    }
    run(&mut s, "datapack enable \"file/low\"");
    let all = there(&mut s);
    assert_eq!((all.0, all.1, all.2, all.3 > 1000), ([true; 4], [true; 2], [true; 2], true));
    assert!(crate::game::mob::blocks::climbable(st("ladder", &[])));
    assert_eq!(run(&mut s, "datapack enable \"file/top\""), "Enabling data pack [file/top (world)]");
    assert_eq!(there(&mut s), ([false, true, true, true], [false, true], [false, true], 1));
    assert!(!crate::game::mob::blocks::climbable(st("ladder", &[])));
    let block = |s: &mut TestSim, b: &str, tag: &str| {
        run(s, &format!("setblock 1 -60 1 {b}"));
        let said = run(s, &format!("execute if block 1 -60 1 #{tag}"));
        ["Test passed", "Test failed"].iter().position(|t| said.starts_with(t))
    };
    assert_eq!((block(&mut s, "sponge", "a:t"), block(&mut s, "glass", "a:t")), (Some(1), Some(0)));
    assert_eq!(block(&mut s, "poppy", "flowers"), None, "there is no such tag");
    assert_eq!(block(&mut s, "ladder", "fall_damage_resetting"), None, "it names one that is gone");
    assert_eq!(s.cmd.fns.fns.get("a:f").map(|_| ()), Some(()));
    assert!(!s.cmd.fns.fns.contains_key("a:g"));
    // What a pack above brings is there.
    run(&mut s, "datapack enable \"file/over\"");
    assert_eq!(there(&mut s).0, [true; 4]);
    assert_eq!((block(&mut s, "poppy", "flowers"), block(&mut s, "ladder", "flowers")), (Some(1), Some(0)));
    // Below the others the filter takes nothing but vanilla's.
    run(&mut s, "datapack disable \"file/top\"");
    assert_eq!(there(&mut s), all);
    run(&mut s, "datapack enable \"file/top\" before \"file/low\"");
    assert_eq!((block(&mut s, "sponge", "a:t"), block(&mut s, "glass", "a:t")), (Some(0), Some(0)));
    assert!(s.cmd.fns.fns.contains_key("a:g"));
    // A filter that cannot be read is none.
    std::fs::write(s.dir.join("datapacks/top/pack.mcmeta"), filter.replace("(?!story", "(?story")).unwrap();
    run(&mut s, "reload");
    assert_eq!(there(&mut s), all);
    // Nor may one take away what the files that are left name.
    run(&mut s, "datapack disable \"file/over\"");
    assert_eq!(there(&mut s), all);
    for (gone, why) in [("recipe/stick\\\\.json", "an advancement gives it"), ("loot_table/chests/bastion", "an advancement asks for it"), ("tags/block/wool\\\\.json", "the shears' data")] {
        let filter = format!(r#"{{"pack": {{"min_format": 129, "max_format": 129, "description": "test"}}, "filter": {{"block": [{{"path": "{gone}"}}]}}}}"#);
        std::fs::write(s.dir.join("datapacks/top/pack.mcmeta"), filter).unwrap();
        run(&mut s, "reload");
        assert_eq!(there(&mut s), all, "{why}");
        assert_eq!(block(&mut s, "white_wool", "wool"), Some(0));
    }
}

/// A pack that breaks a tag which vanilla's own files or items need is refused, as a whole.
#[test]
fn tags_the_game_needs_cannot_be_lost() {
    let Some(_) = own_process(module_path!(), "tags_the_game_needs_cannot_be_lost") else { return };
    let mut s = sim("lost-tags");
    s.run_tick();
    let needed = [
        "block/mineable/pickaxe",
        "item/diamond_tool_materials",
        "item/repairs_wolf_armor",
        "damage_type/is_fire",
        "damage_type/bypasses_shield",
        "entity_type/can_equip_saddle",
        "banner_pattern/pattern_item/creeper",
    ];
    let name = |tag: &str| tag.replace('/', "_");
    for tag in needed.into_iter().chain(["block/climbable"]) {
        write_pack(&s, &name(tag), &[(&format!("minecraft/tags/{tag}.json"), r#"{"values": ["nope"]}"#)]);
    }
    run(&mut s, "datapack list");
    for tag in needed {
        let said = run(&mut s, &format!("datapack enable \"file/{}\"", name(tag)));
        assert!(said.ends_with("Reload failed; keeping old data"), "{tag}: {said}");
    }
    assert!(crate::game::mob::blocks::climbable(st("ladder", &[])));
    let said = run(&mut s, "datapack enable \"file/block_climbable\"");
    assert_eq!(said, "Enabling data pack [file/block_climbable (world)]");
    assert!(!crate::game::mob::blocks::climbable(st("ladder", &[])));
}

/// Conditions on fluids go by the fluid (flowing or not) and its two properties.
#[test]
fn conditions_on_fluids() {
    let mut s = sim("fluid-conditions");
    let blocks = [("water", "level", "0"), ("water", "level", "3"), ("water", "level", "8"), ("lava", "level", "0"), ("oak_slab", "waterlogged", "true")];
    for (x, (name, prop, value)) in (0..).step_by(2).zip(blocks) {
        s.set_block_flags([x, -60, 0], st(name, &[(prop, value)]), 2 | 16);
    }
    s.set_block_flags([10, -60, 0], st("stone", &[]), 2 | 16);
    let mut at = |fluid: &str| -> Vec<i32> {
        let hit = |s: &mut TestSim, x: i32| run(s, &format!("execute positioned {x} -60 0 if predicate {{type:\"location_check\",predicate:{{fluid:{fluid}}}}}")).contains("passed");
        (0..=10).step_by(2).filter(|&x| hit(&mut s, x)).collect()
    };
    assert_eq!(at("{fluids:\"water\"}"), [0, 2, 4, 8]);
    assert_eq!(at("{fluids:\"#lava\"}"), [6]);
    assert_eq!(at("{fluids:\"empty\"}"), [10]);
    assert_eq!(at("{state:{source:\"true\"}}"), [0, 6, 8]);
    assert_eq!(at("{state:{source:\"false\"}}"), [2, 4]);
    assert_eq!(at("{state:{level:\"8\"}}"), [0, 4, 6, 8]);
    assert_eq!(at("{state:{level:{max:\"7\"}}}"), [2]);
    assert_eq!(at("{state:{falling:\"true\"}}"), Vec::<i32>::new());
}
