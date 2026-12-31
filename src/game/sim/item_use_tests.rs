//! Items used on blocks (item_use.rs) on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::interact_tests::{block, click, drain, give, held, level_events, sounds, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;

const AT: P = [0, -60, 1];

/// A survival player at the origin holding `item`, with `state` put at `AT`.
fn with(name: &str, item: &str, state: &str) -> (TestSim, i32, super::interact_tests::Rx) {
    let mut s = sim(name);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    give(&mut s, id, item, 1);
    s.command_setblock(AT, state);
    drain(&mut rx);
    (s, id, rx)
}

fn water_bottle(s: &mut Sim, id: i32) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, super::dispenser::water_bottle());
}

#[test]
fn buckets_and_bottles_fill_and_empty_cauldrons() {
    let (mut s, id, mut rx) = with("buckets_and_bottles_fill_and_empty_cauldrons", "water_bucket", "cauldron");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "water_cauldron[level=3]");
    assert_eq!(held(&s, id), ("bucket", 1));
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::MobSound { java: "item.bucket.empty", source: 4, .. })), "a sound of blocks");
    give(&mut s, id, "glass_bottle", 2);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "water_cauldron[level=2]");
    assert_eq!(held(&s, id), ("glass_bottle", 1));
    let bottle = s.players[&id].inv.slots.iter().find(|i| i.info().name == "potion").expect("a water bottle").clone();
    assert_eq!(super::dispenser::potion_of(&bottle), Some("minecraft:water"));
    // A bucket wants a full cauldron.
    give(&mut s, id, "bucket", 1);
    click(&mut s, id, AT);
    assert_eq!(held(&s, id), ("bucket", 1));
    water_bottle(&mut s, id);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "water_cauldron[level=3]");
    assert_eq!(held(&s, id), ("glass_bottle", 1));
    give(&mut s, id, "bucket", 1);
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id)), ("cauldron", ("water_bucket", 1)));
}

#[test]
fn lava_and_powder_snow_go_through_cauldrons() {
    for (item, full) in [("lava_bucket", "lava_cauldron"), ("powder_snow_bucket", "powder_snow_cauldron[level=3]")] {
        let (mut s, id, _rx) = with(item,item, "cauldron");
        click(&mut s, id, AT);
        assert_eq!((block(&s, AT).as_str(), held(&s, id)), (full, ("bucket", 1)));
        click(&mut s, id, AT);
        assert_eq!((block(&s, AT).as_str(), held(&s, id)), ("cauldron", (item, 1)));
    }
}

#[test]
fn cauldrons_wash_leather_banners_and_shulker_boxes() {
    let (mut s, id, _rx) = with("cauldrons_wash_leather_banners_and_shulker_boxes", "leather_boots", "water_cauldron[level=3]");
    let slot = s.players[&id].inv.selected;
    // Undyed leather leaves the water alone.
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "water_cauldron[level=3]");
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("dyed_color", crate::nbt::Tag::Int(0xff0000));
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "water_cauldron[level=2]");
    assert!(s.players[&id].inv.held().component("dyed_color").is_none());
    give(&mut s, id, "red_shulker_box", 1);
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id)), ("water_cauldron[level=1]", ("shulker_box", 1)));
    give(&mut s, id, "white_banner", 1);
    let layer = |p: &str| {
        let mut c = crate::nbt::Compound::new();
        c.insert("pattern", crate::nbt::Tag::String(p.into()));
        c.insert("color", crate::nbt::Tag::String("red".into()));
        crate::nbt::Tag::Compound(c)
    };
    let layers = crate::nbt::Tag::List(10, vec![layer("minecraft:cross"), layer("minecraft:creeper")]);
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("banner_patterns", layers);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "cauldron");
    assert_eq!(s.players[&id].inv.held().component("banner_patterns"), Some(&crate::nbt::Tag::List(10, vec![layer("minecraft:cross")])));
}

#[test]
fn a_bottle_fills_at_water_and_turns_dirt_to_mud() {
    let (mut s, id, _rx) = with("a_bottle_fills_at_water_and_turns_dirt_to_mud", "glass_bottle", "water");
    {
        let p = s.players.get_mut(&id).unwrap();
        (p.snap.pos.yaw, p.snap.pos.pitch) = (0.0, 50.0);
    }
    s.use_item(id, 0);
    assert_eq!(held(&s, id), ("potion", 1));
    s.command_setblock(AT, "dirt");
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id)), ("mud", ("glass_bottle", 1)));
}

#[test]
fn axes_strip_scrape_and_unwax() {
    let (mut s, id, mut rx) = with("axes_strip_scrape_and_unwax", "iron_axe", "oak_log[axis=x]");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "stripped_oak_log[axis=x]");
    s.command_setblock(AT, "waxed_weathered_copper");
    drain(&mut rx);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "weathered_copper");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "exposed_copper");
    // The player's own Java client makes the sound and the sparkles; Bedrock gets its events.
    let evs = drain(&mut rx);
    assert!(!sounds(&evs).contains(&"item.axe.scrape"));
    assert!(level_events(&evs).iter().all(|e| e.0 == 0));
    assert_eq!(s.players[&id].inv.held().damage(), 3);
    // A shield in the other hand keeps the tool still unless the player sneaks.
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, ItemStack::new(items::item_id("shield").unwrap(), 1));
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "exposed_copper");
    s.use_item_on(id, 0, AT[0], AT[1], AT[2], 1, [0.5, 1.0, 0.5], true);
    assert_eq!(block(&s, AT), "copper_block");
}

#[test]
fn honeycomb_waxes_and_is_used_up() {
    let (mut s, id, _rx) = with("honeycomb_waxes_and_is_used_up", "honeycomb", "copper_block");
    click(&mut s, id, AT);
    assert_eq!((block(&s, AT).as_str(), held(&s, id).1), ("waxed_copper_block", 0));
    // It leaves a block's shape as it is.
    give(&mut s, id, "honeycomb", 1);
    s.set_block_flags(AT, st("cut_copper_stairs", &[("shape", "outer_left")]), fl::CLIENTS | fl::KNOWN_SHAPE);
    click(&mut s, id, AT);
    assert!(block(&s, AT).starts_with("waxed_cut_copper_stairs[") && block(&s, AT).contains("shape=outer_left"), "{}", block(&s, AT));
}

#[test]
fn hoes_and_shovels_work_the_ground() {
    let (mut s, id, _rx) = with("hoes_and_shovels_work_the_ground", "iron_shovel", "grass_block");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "dirt_path");
    give(&mut s, id, "iron_hoe", 1);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "farmland[moisture=0]");
    s.command_setblock(AT, "rooted_dirt");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "dirt");
    assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == "hanging_roots")));
}

#[test]
fn shears_carve_pumpkins_and_stop_vines() {
    let (mut s, id, mut rx) = with("shears_carve_pumpkins_and_stop_vines", "shears", "pumpkin");
    s.use_item_on(id, 0, AT[0], AT[1], AT[2], 2, [0.5, 0.5, 0.0], false);
    assert_eq!(block(&s, AT), "carved_pumpkin[facing=north]");
    assert!(sounds(&drain(&mut rx)).contains(&"block.pumpkin.carve"));
    assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == "pumpkin_seeds" && stack.count == 4)));
    s.command_setblock(AT, "twisting_vines[age=3]");
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), "twisting_vines[age=25]");
    assert_eq!(s.players[&id].inv.held().damage(), 2);
    click(&mut s, id, AT);
    assert_eq!(s.players[&id].inv.held().damage(), 2, "a stopped vine is left alone");
}

/// Puts what a command calls `item` into the hand.
fn hold(s: &mut Sim, id: i32, item: &str) {
    let stack = crate::command::args::item_stack(item).ok().expect("an item");
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
}

/// The `block_transformer` of a data pack's item: asked by all that have no use of their own.
#[test]
fn whose_turn_a_click_with_a_transformer_is() {
    let (mut s, id, _rx) = with("whose_turn_a_click_with_a_transformer_is", "stick", "oak_log");
    let mut clicked = |item: &str, on: &str| {
        s.command_setblock([AT[0], AT[1] + 1, AT[2]], "air");
        s.command_setblock(AT, on);
        hold(&mut s, id, item);
        click(&mut s, id, AT);
        (block(&s, AT).split('[').next().unwrap().to_string(), block(&s, [AT[0], AT[1] + 1, AT[2]]), held(&s, id).0)
    };
    let of = |on: &str, above: &str, hand: &'static str| (on.to_string(), above.to_string(), hand);
    let axe = "[block_transformer=axe]";
    // (`consume_on_use`: things that come in stacks are used up.)
    for (item, left) in [("stick", "air"), ("bucket", "air"), ("glass_bottle", "air"), ("compass", "air"), ("oak_boat", "oak_boat"), ("shears", "shears"), ("iron_hoe", "iron_hoe")] {
        assert_eq!(clicked(&format!("{item}{axe}"), "oak_log"), of("stripped_oak_log", "air", left), "{item}");
    }
    // A block is placed, and only where it cannot stand does it act as an axe.
    assert_eq!(clicked(&format!("stone{axe}"), "oak_log"), of("oak_log", "stone", "air"));
    assert_eq!(clicked(&format!("wheat_seeds{axe}"), "oak_log"), of("stripped_oak_log", "air", "air"));
    // Honeycomb waxes whatever its data says; others with a use of their own do nothing here.
    assert_eq!(clicked(&format!("honeycomb{axe}"), "oak_log"), of("oak_log", "air", "honeycomb"));
    assert_eq!(clicked("honeycomb[!block_transformer]", "copper_block"), of("waxed_copper_block", "air", "air"));
    for item in ["bone_meal", "lead", "ender_eye", "minecart", "potion", "lily_pad"] {
        assert_eq!(clicked(&format!("{item}{axe}"), "oak_log"), of("oak_log", "air", item), "{item}");
    }
    // An axe without it is a stick.
    assert_eq!(clicked("iron_axe[!block_transformer]", "oak_log"), of("oak_log", "air", "iron_axe"));
}

/// Water makes mud out of any bottle; only one to drink from leaves the glass.
#[test]
fn any_water_bottle_makes_mud() {
    let (mut s, id, _rx) = with("any_water_bottle_makes_mud", "stick", "dirt");
    let water = "[potion_contents={potion:water}]";
    for (item, left) in [("potion", "glass_bottle"), ("splash_potion", "air"), ("lingering_potion", "air")] {
        s.command_setblock(AT, "dirt");
        hold(&mut s, id, &format!("{item}{water}"));
        click(&mut s, id, AT);
        assert_eq!((block(&s, AT).as_str(), held(&s, id).0), ("mud", left), "{item}");
    }
}

#[test]
fn a_sponge_drinks_water_around_it() {
    let mut s = sim("sponge");
    for x in -3..=3 {
        for z in -3..=3 {
            s.set_block(x, -61, z, st("water", &[]), false);
        }
    }
    s.set_block_flags([0, -60, 0], st("sponge", &[]), fl::ALL);
    assert_eq!(block(&s, [0, -60, 0]), "wet_sponge");
    let left = (-3..=3).flat_map(|x| (-3..=3).map(move |z| [x, -61, z])).filter(|&p| block(&s, p).starts_with("water")).count();
    // 49 blocks, of which the four corners are seven steps from the sponge.
    assert_eq!(left, 4);
    // Out of a rail up a slope, too, which nothing holds and which is gone by then.
    s.set_block(8, -61, 0, st("stone", &[]), false);
    s.set_block(8, -60, 0, st("rail", &[("shape", "ascending_west"), ("waterlogged", "true")]), false);
    s.set_block_flags([9, -60, 0], st("sponge", &[]), fl::ALL);
    assert_eq!((block(&s, [9, -60, 0]), block(&s, [8, -60, 0])), ("wet_sponge".to_string(), "air".to_string()));
}

#[test]
fn broken_ice_leaves_water() {
    let (mut s, id, _rx) = with("broken_ice_leaves_water", "iron_pickaxe", "ice");
    s.destroy_block(id, AT[0], AT[1], AT[2]);
    assert_eq!(block(&s, AT), "water[level=0]");
    // Nothing below to hold it.
    s.command_setblock([0, -58, 1], "ice");
    s.command_setblock([0, -59, 1], "air");
    s.destroy_block(id, 0, -58, 1);
    assert_eq!(block(&s, [0, -58, 1]), "air");
}

#[test]
fn water_boils_away_in_the_nether() {
    let mut s = sim("nether_water");
    s.enter(Dim::Nether);
    for x in -2..=2 {
        for z in -2..=2 {
            s.set_block_flags([x, 63, z], st("netherrack", &[]), fl::CLIENTS);
            for y in 64..68 {
                s.set_block_flags([x, y, z], crate::data::generated::AIR, fl::CLIENTS);
            }
        }
    }
    let (id, mut rx) = join(&mut s, [0.5, 64.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.dim = Dim::Nether;
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    drain(&mut rx);
    give(&mut s, id, "water_bucket", 1);
    let floor = [0, 63, 1];
    {
        let p = s.players.get_mut(&id).unwrap();
        (p.snap.pos.yaw, p.snap.pos.pitch) = (0.0, 58.0);
    }
    s.use_item(id, 0);
    assert_eq!((block(&s, rel(floor, UP)).as_str(), held(&s, id)), ("air", ("bucket", 1)));
    // Bedrock hears it hiss and sees no smoke.
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::LevelSound { name: "fizz", .. })));
    assert!(!evs.iter().any(|e| matches!(&**e, Event::Cmd(_))));
    // The fish comes out all the same, and is heard where the player is.
    give(&mut s, id, "cod_bucket", 1);
    s.use_item(id, 0);
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Sound { bedrock: "bucket.empty.fish", pos, .. } if *pos == [0.5, 64.0, 0.5])));
    // A wet sponge dries at once, in a cloud of steam.
    s.set_block_flags(rel(floor, UP), st("wet_sponge", &[]), fl::ALL);
    assert_eq!(block(&s, rel(floor, UP)), "sponge");
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BedrockLevelEvent { pos: [0.5, 64.875, 1.5], id: 3501, .. })));
}

/// What a dispenser that looks `facing` with `{item}{components}` in it leaves in its slot.
fn dispensed(s: &mut Sim, facing: &str, item: &str, components: &str) -> String {
    let at = [4, -58, 4];
    let state = st("dispenser", &[("facing", facing)]);
    s.containers.remove(&at);
    let stack = crate::command::args::item_stack(&format!("{item}{components}")).ok().expect("an item");
    s.put_container(at, state, "dispenser", 9, &[stack]);
    s.dispense_from(crate::game::kind::Kind::Dispenser, state, at);
    s.containers[&at].items[0].info().name.to_string()
}

/// A dispenser with a list of its own on the item (data packs) places any block as if someone looked its way.
#[test]
fn a_dispenser_places_any_block() {
    let mut s = sim("a_dispenser_places_any_block");
    let mut shows = |facing: &str, item: &str, front: P, under: &str| {
        s.command_setblock([front[0], front[1] - 1, front[2]], under);
        s.command_setblock(front, "air");
        let left = dispensed(&mut s, facing, item, "[dispense_behavior=[{type:place_block},{type:drop_item}]]");
        assert_eq!(left, "air", "{item}");
        block(&s, front)
    };
    let (east, up) = ([5, -58, 4], [4, -57, 4]);
    assert_eq!(shows("east", "stone", east, "stone"), "stone");
    // (Stairs and furnaces look along with it and back at it; a log lies along the clicked face.)
    assert_eq!(shows("east", "oak_stairs", east, "stone"), "oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]");
    assert_eq!(shows("east", "furnace", east, "stone"), "furnace[facing=west,lit=false]");
    assert_eq!(shows("east", "oak_log", east, "stone"), "oak_log[axis=y]");
    assert_eq!(shows("east", "oak_log", east, "air"), "oak_log[axis=x]");
    assert_eq!(shows("east", "torch", east, "stone"), "torch");
    assert_eq!(shows("up", "stone", up, "stone"), "stone");
    // What cannot stand there falls out as an item.
    assert_eq!(shows("east", "wheat_seeds", east, "stone"), "air");
}

/// ... and shoots, launches or hatches whatever the item stands for.
#[test]
fn a_dispenser_goes_by_the_items_data() {
    use crate::game::mob::types_gen::id as ty;
    let mut s = sim("a_dispenser_goes_by_the_items_data");
    let kinds = |s: &Sim| s.mobs.list.values().filter(|m| m.alive()).map(|m| m.ty).collect::<Vec<_>>();
    let mut comes = |item: &str, components: &str| {
        dispensed(&mut s, "east", item, components);
        let there = kinds(&s);
        s.mobs.list.values_mut().for_each(|m| m.removed = true);
        s.run_tick();
        there
    };
    let shoot = "dispense_behavior=[{type:shoot_projectile,power:1,uncertainty:0,scale:0.7,offset:[0,0,0]}]";
    assert_eq!(comes("trident", &format!("[{shoot}]")), [ty::TRIDENT]);
    assert_eq!(comes("stick", "[dispense_behavior=[{type:spawn_mob}],entity_data={id:pig}]"), [ty::PIG]);
    assert_eq!(comes("stick", "[dispense_behavior=[{type:spawn_mob}],entity_data={id:minecart}]"), [ty::MINECART]);
    assert!(comes("pig_spawn_egg", "[!entity_data]").is_empty());
}
