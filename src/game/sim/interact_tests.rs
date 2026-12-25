//! Cake, composters and flower pots on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::update::*;
use super::*;

pub(super) type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

pub(super) fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

pub(super) fn give(s: &mut Sim, id: i32, item: &str, n: u8) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    let stack = if n == 0 { ItemStack::EMPTY } else { ItemStack::new(items::item_id(item).unwrap(), n) };
    p.inv.set(slot, stack);
}

pub(super) fn held(s: &Sim, id: i32) -> (&'static str, u8) {
    let st = s.players[&id].inv.held();
    (st.info().name, st.count)
}

pub(super) fn survival(s: &mut Sim, id: i32) {
    s.players.get_mut(&id).unwrap().gamemode = 0;
}

pub(super) fn block(s: &Sim, p: P) -> String {
    let r = registry();
    let st = s.bs(p);
    let props: Vec<String> = r.props(st).map(|(k, v)| format!("{k}={v}")).collect();
    if props.is_empty() { r.block_of(st).name.to_string() } else { format!("{}[{}]", r.block_of(st).name, props.join(",")) }
}

/// Right-click the block at `p` with the main hand, on its top face at height `cy`.
pub(super) fn click_at(s: &mut Sim, id: i32, p: P, cy: f32) {
    s.use_item_on(id, 0, p[0], p[1], p[2], 1, [0.5, cy, 0.5], false);
}

pub(super) fn click(s: &mut Sim, id: i32, p: P) {
    click_at(s, id, p, 0.4);
}

pub(super) fn sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Sound { java, .. } | Event::SoundFrom { java, .. } if !java.is_empty() => Some(*java),
            _ => None,
        })
        .collect()
}

pub(super) fn level_events(evs: &[Arc<Event>]) -> Vec<(i32, i32)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::LevelEvent { java, data, .. } if *java != 0 => Some((*java, *data)),
            _ => None,
        })
        .collect()
}

pub(super) fn items_on_ground(s: &Sim) -> Vec<(&'static str, u8)> {
    let mut v: Vec<_> = s
        .entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } => Some((stack.info().name, stack.count)),
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v
}

/// Every block entity ticks (the test world has no players for hoppers to be near).
pub(super) fn tick_block_entities(s: &mut Sim) {
    for (_, list) in s.world.tickers() {
        for (_, p) in list {
            if s.ticking.insert(p) {
                s.tickers.push(p);
            }
        }
    }
    s.tick_machines();
}

pub(super) const B: P = [0, -60, 0];

pub(super) fn with_player(name: &str, block: &str) -> (super::redstone_tests::TestSim, i32, Rx) {
    let mut s = sim(name);
    s.command_setblock(B, block);
    let (id, rx) = join(&mut s, [0.5, -60.0, 2.5]);
    survival(&mut s, id);
    (s, id, rx)
}

// ---------- cake ----------

#[test]
fn a_hungry_player_eats_cake_slice_by_slice() {
    let (mut s, id, _rx) = with_player("cake_eat", "cake");
    // Full: the click passes (and with an empty hand nothing else happens).
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "cake[bites=0]");
    {
        let p = s.players.get_mut(&id).unwrap();
        p.food = 3;
        p.saturation = 0.0;
    }
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "cake[bites=1]");
    assert_eq!((s.players[&id].food, s.players[&id].saturation), (5, 0.4));
    // Whatever the main hand holds, the cake is eaten.
    give(&mut s, id, "stone", 5);
    for bites in 2..=6 {
        click(&mut s, id, B);
        assert_eq!(block(&s, B), format!("cake[bites={bites}]"));
    }
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "air");
    assert_eq!(s.players[&id].food, 17);
    assert_eq!(held(&s, id), ("stone", 5));
}

#[test]
fn a_full_player_places_blocks_against_cake() {
    let (mut s, id, _rx) = with_player("cake_full", "cake");
    give(&mut s, id, "stone", 1);
    s.use_item_on(id, 0, B[0], B[1], B[2], 4, [0.0, 0.3, 0.5], false);
    assert_eq!(block(&s, B), "cake[bites=0]");
    assert_eq!(block(&s, [B[0] - 1, B[1], B[2]]), "stone");
}

#[test]
fn creative_players_eat_cake_when_full() {
    let (mut s, id, _rx) = with_player("cake_creative", "cake");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "cake[bites=1]");
}

#[test]
fn the_offhand_does_not_eat() {
    let (mut s, id, _rx) = with_player("cake_offhand", "cake");
    s.players.get_mut(&id).unwrap().food = 3;
    s.use_item_on(id, 1, B[0], B[1], B[2], 1, [0.5, 0.4, 0.5], false);
    assert_eq!(block(&s, B), "cake[bites=0]");
}

#[test]
fn a_candle_goes_on_an_uneaten_cake() {
    let (mut s, id, mut rx) = with_player("cake_candle", "cake");
    give(&mut s, id, "red_candle", 2);
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "red_candle_cake[lit=false]");
    assert_eq!(held(&s, id), ("red_candle", 1));
    assert!(sounds(&drain(&mut rx)).contains(&"block.cake.add_candle"));
    // On a cake with a bite out of it the candle does nothing: the player eats instead.
    let c: P = [2, -60, 0];
    s.command_setblock(c, "cake[bites=1]");
    s.players.get_mut(&id).unwrap().food = 3;
    click(&mut s, id, c);
    assert_eq!(block(&s, c), "cake[bites=2]");
    assert_eq!(held(&s, id), ("red_candle", 1));
}

#[test]
fn a_candle_cake_is_pinched_out_from_above_and_eaten_as_a_whole_cake() {
    let (mut s, id, mut rx) = with_player("candle_cake", "candle_cake[lit=true]");
    s.players.get_mut(&id).unwrap().food = 3;
    give(&mut s, id, "", 0);
    drain(&mut rx);
    // Above half height with an empty hand: the flame goes out.
    click_at(&mut s, id, B, 0.9);
    assert_eq!(block(&s, B), "candle_cake[lit=false]");
    assert!(sounds(&drain(&mut rx)).contains(&"block.candle.extinguish"));
    assert_eq!(s.players[&id].food, 3);
    // Unlit, the same click eats: a cake with one bite is left and the candle drops.
    click_at(&mut s, id, B, 0.9);
    assert_eq!(block(&s, B), "cake[bites=1]");
    assert_eq!(s.players[&id].food, 5);
    assert_eq!(items_on_ground(&s), [("candle", 1)]);
}

#[test]
fn flint_and_steel_lights_a_candle_cake() {
    let (mut s, id, _rx) = with_player("candle_cake_light", "candle_cake");
    s.players.get_mut(&id).unwrap().food = 3;
    give(&mut s, id, "flint_and_steel", 1);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "candle_cake[lit=true]");
    assert_eq!(s.players[&id].food, 3, "the cake was not eaten");
}

#[test]
fn cake_needs_something_solid_below() {
    let mut s = sim("cake_support");
    s.command_setblock([0, -60, 0], "stone");
    s.command_setblock([0, -59, 0], "cake");
    s.command_setblock([2, -60, 0], "stone");
    s.command_setblock([2, -59, 0], "candle_cake");
    s.set_block(0, -60, 0, 0, true);
    s.set_block(2, -60, 0, 0, true);
    s.run_tick();
    assert_eq!(block(&s, [0, -59, 0]), "air");
    assert_eq!(block(&s, [2, -59, 0]), "air");
    // Breaking off drops what the block drops: the candle, nothing for the cake.
    assert_eq!(items_on_ground(&s), [("candle", 1)]);
}

// ---------- composter ----------

#[test]
fn compostable_items_fill_a_composter() {
    let (mut s, id, mut rx) = with_player("composter_fill", "composter");
    give(&mut s, id, "pumpkin_pie", 20);
    drain(&mut rx);
    // An empty composter always takes its first layer; a pie always adds one.
    for level in 1..=7 {
        click(&mut s, id, B);
        assert_eq!(block(&s, B), format!("composter[level={level}]"));
    }
    assert_eq!(held(&s, id), ("pumpkin_pie", 13));
    assert_eq!(level_events(&drain(&mut rx)), vec![(1500, 1); 7]);
    // Full: the click is taken, nothing is used.
    click(&mut s, id, B);
    assert_eq!(held(&s, id), ("pumpkin_pie", 13));
    // A second later it is ripe.
    for _ in 0..19 {
        s.run_tick();
    }
    assert_eq!(block(&s, B), "composter[level=7]");
    s.run_tick();
    s.run_tick();
    assert_eq!(block(&s, B), "composter[level=8]");
    assert!(sounds(&drain(&mut rx)).contains(&"block.composter.ready"));
    // Ripe, a click with anything in the main hand takes the bone meal.
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "composter[level=0]");
    assert_eq!(held(&s, id), ("pumpkin_pie", 13));
    assert_eq!(items_on_ground(&s), [("bone_meal", 1)]);
    assert!(sounds(&drain(&mut rx)).contains(&"block.composter.empty"));
}

#[test]
fn seeds_fill_a_composter_about_three_times_in_ten() {
    let (mut s, id, mut rx) = with_player("composter_chance", "composter[level=1]");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    give(&mut s, id, "wheat_seeds", 1);
    drain(&mut rx);
    let mut added = 0;
    for _ in 0..2000 {
        s.command_setblock(B, "composter[level=1]");
        click(&mut s, id, B);
        added += (block(&s, B) == "composter[level=2]") as u32;
    }
    assert!((480..=720).contains(&added), "{added} of 2000");
    // A miss still uses the item up and tells clients (level event 1500 with 0).
    let evs = level_events(&drain(&mut rx));
    assert_eq!(evs.len(), 2000);
    assert_eq!(evs.iter().filter(|e| **e == (1500, 1)).count() as u32, added);
    // Creative keeps the item.
    assert_eq!(held(&s, id), ("wheat_seeds", 1));
}

#[test]
fn other_items_do_nothing_to_a_composter() {
    let (mut s, id, _rx) = with_player("composter_other", "composter[level=3]");
    give(&mut s, id, "stick", 1);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "composter[level=3]");
    assert_eq!(held(&s, id), ("stick", 1));
}

#[test]
fn a_composter_placed_full_ripens() {
    let mut s = sim("composter_placed");
    s.command_setblock(B, "composter[level=7]");
    for _ in 0..22 {
        s.run_tick();
    }
    assert_eq!(block(&s, B), "composter[level=8]");
}

#[test]
fn hoppers_feed_and_empty_a_composter() {
    let mut s = sim("composter_hopper");
    // A hopper pointing down into a composter, and a hopper below the composter.
    s.command_setblock([0, -58, 0], "hopper[facing=down]");
    s.command_setblock([0, -59, 0], "composter");
    s.command_setblock([0, -60, 0], "hopper[facing=north]");
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    // A stick never goes in; pies behind it do, one at a time.
    s.inv_put(&top, 0, ItemStack::new(items::item_id("stick").unwrap(), 1));
    s.inv_put(&top, 1, ItemStack::new(items::item_id("pumpkin_pie").unwrap(), 10));
    let mut levels = Vec::new();
    for _ in 0..200 {
        // The world's scheduled ticks, then the hoppers: both are looked at.
        s.run_tick();
        levels.push(block(&s, [0, -59, 0]));
        tick_block_entities(&mut s);
        levels.push(block(&s, [0, -59, 0]));
    }
    levels.dedup();
    // It fills, ripens and is emptied from below in the tick it ripens (block ticks come
    // before hoppers), then takes the 3 pies left.
    let want: Vec<String> = [0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3].iter().map(|l| format!("composter[level={l}]")).collect();
    assert_eq!(levels, want);
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    assert_eq!(s.inv_get(&top, 0).info().name, "stick");
    assert!(s.inv_get(&top, 1).is_empty());
    let bottom = s.hopper_inv([0, -60, 0]).unwrap();
    let got = s.inv_get(&bottom, 0);
    assert_eq!((got.info().name, got.count), ("bone_meal", 1));
    // A hopper whose slots hold other things empties the composter all the same.
    for i in 0..5 {
        s.inv_put(&bottom, i, ItemStack::new(items::item_id("stick").unwrap(), 1));
    }
    s.command_setblock([0, -59, 0], "composter[level=8]");
    for _ in 0..9 {
        tick_block_entities(&mut s);
    }
    assert_eq!(block(&s, [0, -59, 0]), "composter[level=0]");
    assert!((0..5).all(|i| s.inv_get(&bottom, i).info().name == "stick"));
}

// ---------- flower pots ----------

#[test]
fn plants_go_into_a_pot_and_come_out_again() {
    let (mut s, id, _rx) = with_player("pot", "flower_pot");
    give(&mut s, id, "poppy", 3);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "potted_poppy");
    assert_eq!(held(&s, id), ("poppy", 2));
    // A full pot takes the click of another plant and nothing happens.
    give(&mut s, id, "dandelion", 1);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "potted_poppy");
    assert_eq!(held(&s, id), ("dandelion", 1));
    // Anything else in the main hand takes the plant out.
    give(&mut s, id, "stick", 1);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "flower_pot");
    let inv = &s.players[&id].inv;
    assert!(inv.slots.iter().any(|st| !st.is_empty() && st.info().name == "poppy" && st.count == 1), "the poppy is back in the inventory");
    // An empty pot takes the click: the stick's own use (nothing) does not run either.
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "flower_pot");
}

#[test]
fn every_pottable_plant_has_its_potted_block() {
    let (mut s, id, _rx) = with_player("pot_all", "flower_pot");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    for (item, potted) in [("azalea", "potted_azalea_bush"), ("oak_sapling", "potted_oak_sapling"), ("cactus", "potted_cactus"), ("bamboo", "potted_bamboo"), ("crimson_roots", "potted_crimson_roots"), ("torchflower", "potted_torchflower")] {
        s.command_setblock(B, "flower_pot");
        give(&mut s, id, item, 1);
        click(&mut s, id, B);
        assert_eq!(block(&s, B), potted);
    }
}

#[test]
fn bedrock_gets_the_plant_in_the_pot_block_actor() {
    let r = registry();
    let poppy = r.block("potted_poppy").unwrap().default;
    let a = crate::world::encode::bedrock_block_actor(1, 2, 3, poppy, None).unwrap();
    assert_eq!(a.str("id"), Some("FlowerPot"));
    assert_eq!(a.compound("PlantBlock").and_then(|p| p.str("name")), Some("minecraft:poppy"));
    assert!(crate::game::blockfx::bedrock_update_twice(poppy));
    let empty = crate::world::encode::bedrock_block_actor(1, 2, 3, r.block("flower_pot").unwrap().default, None).unwrap();
    assert_eq!(empty.str("id"), Some("FlowerPot"));
    assert!(empty.get("PlantBlock").is_none());
    // And a chunk carries it for players who arrive later.
    let mut s = sim("pot_chunk");
    s.command_setblock(B, "potted_oak_sapling");
    let pos = crate::world::ChunkPos { x: 0, z: 0 };
    let chunk = s.world.chunk_if_loaded(pos).unwrap();
    let (_, tail) = crate::world::encode::bedrock_tail(&chunk, pos);
    let has = |needle: &[u8]| tail.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"FlowerPot") && has(b"minecraft:oak_sapling"));
}

/// Bedrock has one block for all beds and none for the way a head on the floor looks: Mojang's
/// server tells both in block actors, with a change of the block and in the chunk.
#[test]
fn bedrock_is_told_the_colour_of_beds_and_how_heads_lie() {
    use crate::nbt::Tag;
    let mut s = sim("beds_heads");
    s.command_setblock(B, "lime_bed[facing=east,part=head]");
    let up = [B[0], B[1] + 1, B[2]];
    s.command_setblock(up, "dragon_head[rotation=5,powered=true]");
    let actor = |at: [i32; 3]| crate::world::encode::bedrock_block_actor(at[0], at[1], at[2], s.bs(at), None).unwrap();
    let (bed, head) = (actor(B), actor(up));
    assert_eq!((bed.str("id"), bed.get("color")), (Some("Bed"), Some(&Tag::Byte(5))));
    assert_eq!((head.str("id"), head.get("Rotation"), head.get("DoingAnimation"), head.get("SkullType")), (Some("Skull"), Some(&Tag::Float(112.5)), Some(&Tag::Byte(1)), Some(&Tag::Byte(-1))));
    let pos = crate::world::ChunkPos { x: 0, z: 0 };
    let (_, tail) = crate::world::encode::bedrock_tail(&s.world.chunk_if_loaded(pos).unwrap(), pos);
    let count = |needle: &[u8]| tail.windows(needle.len()).filter(|w| *w == needle).count();
    assert_eq!((count(b"\x03Bed"), count(b"\x05Skull")), (1, 1));
    assert!(crate::world::encode::bedrock_block_actor(0, 0, 0, registry().block("straw_bed").unwrap().default, None).is_none());
}

/// Every block with a block actor on Bedrock brings it along in the chunk, also where Java has
/// no block entity, or has one the server knows nothing about yet.
#[test]
fn bedrock_chunks_bring_every_block_actor() {
    let mut s = sim("chunk_actors");
    let kinds = [
        ("bell", "Bell"), ("chest", "Chest"), ("hopper", "Hopper"), ("water_cauldron[level=2]", "Cauldron"), ("lodestone", "Lodestone"), ("note_block", "Music"),
        ("campfire", "Campfire"), ("conduit", "Conduit"), ("comparator", "Comparator"), ("spawner", "MobSpawner"), ("end_portal", "EndPortal"), ("jukebox", "Jukebox"),
        ("chiseled_bookshelf", "ChiseledBookshelf"), ("sticky_piston", "PistonArm"), ("piston[extended=true]", "PistonArm"), ("vault", "Vault"),
    ];
    for (i, (block, _)) in kinds.iter().enumerate() {
        let (x, z) = (i as i32 & 15, 3 + (i as i32 >> 4));
        s.command_setblock([x, -51, z], "stone");
        s.command_setblock([x, -50, z], block);
    }
    let pos = crate::world::ChunkPos { x: 0, z: 0 };
    let (_, tail) = crate::world::encode::bedrock_tail(&s.world.chunk_if_loaded(pos).unwrap(), pos);
    for (block, id) in kinds {
        let needle = [&[id.len() as u8], id.as_bytes()].concat();
        let want = kinds.iter().filter(|k| k.1 == id).count();
        assert_eq!(tail.windows(needle.len()).filter(|w| *w == needle).count(), want, "{block}");
    }
}

/// `/clear <player> <item> 0` only counts (the bots read inventories with it).
#[test]
fn clear_with_a_count_of_zero_counts() {
    let (mut s, id, _rx) = with_player("clear_count", "stone");
    give(&mut s, id, "poppy", 5);
    let name = s.players[&id].snap.name.to_string();
    let out = s.console_command(&format!("clear {name} poppy 0"), false);
    assert!(out.iter().any(|l| l.contains('5')), "{out:?}");
    assert_eq!(held(&s, id), ("poppy", 5));
    let out = s.console_command(&format!("clear {name} stick 0"), false);
    assert!(out.iter().all(|l| !l.contains("Found")), "{out:?}");
}

/// `PitcherCropBlock`: a pitcher pod makes a crop of one block, which stays by itself until it
/// is half grown.
#[test]
fn a_pitcher_pod_can_be_planted() {
    let (mut s, id, _rx) = with_player("pitcher_pod", "farmland[moisture=7]");
    survival(&mut s, id);
    give(&mut s, id, "pitcher_pod", 2);
    click_at(&mut s, id, B, 0.9);
    let crop = [B[0], B[1] + 1, B[2]];
    assert_eq!(block(&s, crop), "pitcher_crop[age=0,half=lower]");
    assert_eq!(block(&s, B), "farmland[moisture=7]");
    assert_eq!(held(&s, id), ("pitcher_pod", 1));
    s.run(3);
    assert_eq!(block(&s, crop), "pitcher_crop[age=0,half=lower]");
}

/// Bedrock's place sounds name the block the item carries, whichever way the new one looks.
#[test]
fn bedrock_place_sounds_name_the_items_block() {
    let (mut s, id, mut rx) = with_player("place_sounds", "grass_block");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let at = [B[0], B[1] + 1, B[2]];
    for (item, name, carried) in [("oak_stairs", "place", true), ("sea_pickle", "item.use.on", true), ("snow", "item.use.on", true), ("white_candle", "item.use.on", true), ("oak_door", "place", false), ("skeleton_skull", "place", false), ("bamboo", "block.bamboo_sapling.place", false)] {
        s.command_setblock(at, "air");
        give(&mut s, id, item, 1);
        drain(&mut rx);
        click_at(&mut s, id, B, 1.0);
        let heard = drain(&mut rx).iter().find_map(|e| match **e {
            Event::LevelSound { name, extra, state, .. } => Some((name, extra, state)),
            _ => None,
        });
        let block = items::item_id(item).map(crate::bedrock::carried_block).unwrap();
        let want = match (carried, item) {
            (true, _) => (name, block as i32, 0),
            (false, "bamboo") => (name, -1, 0),
            _ => (name, -1, s.bs(at)),
        };
        assert_eq!(heard, Some(want), "{item}");
    }
    // A second layer of snow is a block like any other.
    s.command_setblock(at, "snow");
    give(&mut s, id, "snow", 1);
    drain(&mut rx);
    click_at(&mut s, id, at, 0.125);
    assert_eq!(block(&s, at), "snow[layers=2]");
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::LevelSound { name: "place", .. })));
}

/// Whatever an item is used on: it is only spent for a block that then stands there, and what
/// was clicked stays.
#[test]
fn no_item_is_spent_for_a_block_that_is_not_there() {
    let (mut s, id, _rx) = with_player("spent_blocks", "stone");
    survival(&mut s, id);
    let r = registry();
    let above = [B[0], B[1] + 1, B[2]];
    let (mut placed, mut odd) = (std::collections::BTreeSet::new(), Vec::new());
    let grounds = ["stone", "grass_block", "farmland[moisture=7]", "sand", "soul_sand", "end_stone", "clay", "mud", "crimson_nylium", "mycelium", "obsidian", "jungle_log"];
    for info in items::ITEMS.iter().filter(|i| i.block != items::NONE && !matches!(i.class, "BucketItem" | "SolidBucketItem")) {
        for ground in grounds {
            for wet in [false, true] {
                s.command_setblock(above, if wet { "water" } else { "air" });
                s.command_setblock([above[0], above[1] + 1, above[2]], "air");
                s.command_setblock(B, ground);
                let (under, before) = (s.bs(B), s.bs(above));
                give(&mut s, id, info.name, 2);
                click_at(&mut s, id, B, 1.0);
                let spent = held(&s, id) != (info.name, 2);
                let now = r.block_of(s.bs(B)).name;
                if spent != (s.bs(above) != before) || now != r.block_of(under).name && now != "dirt" {
                    odd.push(format!("{} on {ground}, wet {wet}, spent {spent}: {} on {now}", info.name, block(&s, above)));
                }
                if spent {
                    placed.insert(info.name);
                }
            }
        }
    }
    assert!(odd.is_empty(), "{odd:#?}");
    assert!(placed.len() > 900, "{}", placed.len());
}

/// Whoever clicks hears of their own things at once. The blocks, and that the clicks were seen, come
/// when the tick ends, once for all of it and in that order (`ServerGamePacketListenerImpl.tick`).
#[test]
fn clicks_are_confirmed_when_the_tick_ends() {
    let mut s = sim("interact_told");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut rb) = join(&mut s, [4.5, -60.0, 0.5]);
    let p = s.players.get_mut(&a).unwrap();
    p.inv.set(p.inv.selected, ItemStack::new(crate::data::items::item_id("stone").unwrap(), 5));
    s.flush();
    let (_, _) = (drain(&mut ra), drain(&mut rb));
    let acks = |l: &[Arc<Event>]| l.iter().filter_map(|e| if let Event::BlockAck(n) = &**e { Some(*n) } else { None }).collect::<Vec<_>>();
    let blocks = |l: &[Arc<Event>]| l.iter().position(|e| matches!(&**e, Event::BlocksChanged(c) if c.blocks.len() == 2));
    for (seq, z) in [(1, 2), (2, 3)] {
        s.handle(ToGame::UseItemOn { id: a, hand: 0, x: 0, y: -61, z, face: 1, cursor: [0.5, 1.0, 0.5], sneaking: false, seq });
        assert!(s.click.placed);
        let now = drain(&mut ra);
        assert!(now.iter().any(|e| matches!(&**e, Event::Inventory { slots, .. } if slots.iter().any(|(_, st)| st.count as i32 == 5 - seq))));
        assert!(acks(&now).is_empty() && blocks(&now).is_none());
    }
    assert!(!drain(&mut rb).iter().any(|e| matches!(&**e, Event::BlockChanged { .. } | Event::BlocksChanged(_))));
    s.flush();
    let (mine, theirs) = (drain(&mut ra), drain(&mut rb));
    assert_eq!(acks(&mine), [2]);
    assert!(blocks(&mine).unwrap() < mine.iter().position(|e| matches!(&**e, Event::BlockAck(_))).unwrap());
    assert!(blocks(&theirs).is_some() && acks(&theirs).is_empty());
    s.flush();
    assert!(acks(&drain(&mut ra)).is_empty(), "once is enough");
}
