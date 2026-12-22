//! What the data packs' tags decide: read again at every `/reload`, by all who ask. Compared
//! with vanilla by tools/parity/tag_packs.py.

use super::commands::start_packs::own_process;
use super::brain_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::click_at;
use super::redstone_tests::{TestSim, sim, stack, st};
use super::*;
use crate::data::sounds::block_sounds;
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
    join(&mut s, [1.5, -60.0, 6.5]);
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (true, false), "{what} with vanilla's tags");
    }
    let tags = s.dir.join("datapacks/p/data/minecraft/tags");
    for (tag, only) in PACK {
        let file = tags.join(format!("{tag}.json"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, serde_json::json!({"replace": true, "values": [only]}).to_string()).unwrap();
    }
    std::fs::write(s.dir.join("datapacks/p/pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
    run(&mut s, "reload");
    run(&mut s, "datapack enable \"file/p\"");
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (false, true), "{what} with the pack's tags");
    }
    // And back.
    run(&mut s, "datapack disable \"file/p\"");
    for (what, a, b) in answers(&mut s) {
        assert_eq!((a, b), (true, false), "{what} with vanilla's tags again");
    }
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
