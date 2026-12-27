//! Commands from the console and what they do. Entities are found by tag without a look at all
//! of them (`tagged.rs`; every search of a test build checks itself against such a look).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::Sim;
use crate::game::command_out::CmdEvent;
use crate::game::Event;

fn cmd(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

/// How many a selector finds.
fn count(s: &mut Sim, sel: &str) -> usize {
    let said = cmd(s, &format!("execute if entity {sel}"));
    if said == "Test failed" { 0 } else { said.strip_prefix("Test passed. Count: ").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{said}")) }
}

/// `/tp` by steps tells an entity how far it goes, as vanilla does: the sum has the last digits of that.
#[test]
fn steps_are_counted_from_where_somebody_is() {
    let mut s = sim("command-steps");
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "summon armor_stand 1.5 -60 2.5 {Tags:[a],NoGravity:1b}");
    cmd(&mut s, "summon item 1.5 -60 2.5 {Tags:[a],Item:{id:stone},NoGravity:1b,PickupDelay:32767s}");
    cmd(&mut s, "summon minecart 1.5 -60 2.5 {Tags:[a],NoGravity:1b,Passengers:[{id:marker,Tags:[b]}]}");
    let all = |s: &mut Sim, what: &str| -> Vec<String> {
        (0..4).map(|i| ["type=armor_stand", "type=item", "type=minecart", "tag=b"][i]).map(|t| cmd(s, &format!("data get entity @e[{t},limit=1] {what}"))).collect()
    };
    cmd(&mut s, "execute positioned 0.0 -60 0.0 run tp @e[tag=a] ~-.01 ~.25 ~-1");
    let at = all(&mut s, "Pos[0]");
    assert!(at.iter().all(|x| x.ends_with(": -0.010000000000000009d")), "{at:?}");
    // From where they are, that is none.
    cmd(&mut s, "execute as @e[tag=a] at @s run tp @s ~ ~ ~");
    assert_eq!(all(&mut s, "Pos[0]"), at);
    // A place is a place.
    cmd(&mut s, "execute positioned 0.0 -60 0.0 run tp @e[tag=a] -.01 -59.75 ~1");
    let at = all(&mut s, "Pos[0]");
    assert!(at.iter().all(|x| x.ends_with(": -0.01d")), "{at:?}");
}

/// The flame of a cart with a furnace is lit by its next tick, not by data.
#[test]
fn a_furnace_cart_burns_with_its_next_tick() {
    use crate::game::mob::types_gen::meta::MINECART_FURNACE_ID_FUEL as FUEL;
    let mut s = sim("command-furnace-cart");
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "summon furnace_minecart 1.5 -60 2.5 {Tags:[a]}");
    s.run_tick();
    let id = s.mobs.list.values().find(|m| m.tags.has("a")).unwrap().id;
    cmd(&mut s, "data merge entity @e[tag=a,limit=1] {Fuel:100s}");
    assert!(!s.mobs.list[&id].data.bool(FUEL));
    s.run_tick();
    assert!(s.mobs.list[&id].data.bool(FUEL));
}

/// What a plugin shows only to some, or doesn't want kept, is known of an item with nothing else to it, too.
#[test]
fn an_item_only_some_see_stays_one() {
    let mut s = sim("command-seen-item");
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "summon item 1.5 -60 2.5 {Item:{id:stone},\"flint:seen_by\":[[I;1,2,3,4]],\"flint:unsaved\":1b}");
    let id = *s.entities.keys().next().unwrap();
    assert_eq!((s.entities[&id].seen_by().map(|l| l.len()), s.unsaved(id)), (Some(1), true));
    cmd(&mut s, "data merge entity @e[type=item,limit=1] {Age:5s}");
    assert_eq!((s.entities[&id].seen_by().map(|l| l.len()), s.unsaved(id)), (Some(1), true));
}

#[test]
fn tags_find_those_that_have_them() {
    let mut s = sim("command-tags");
    // (Nobody finds what is in land that is not loaded.)
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "execute in the_nether run forceload add 0 0");
    for i in 0..40 {
        cmd(&mut s, &format!("summon marker {}.5 -60 0.5 {{Tags:[\"all\",\"m{}\"]}}", i % 8, i % 4));
    }
    cmd(&mut s, "summon pig 2.5 -60 2.5 {NoAI:1b,Tags:[\"all\",\"m1\",\"pig\"]}");
    cmd(&mut s, "summon item 2.5 -60 3.5 {Item:{id:\"stone\"},Tags:[\"all\",\"m1\"]}");
    assert_eq!([count(&mut s, "@e[tag=all]"), count(&mut s, "@e[tag=m1]"), count(&mut s, "@e[tag=m1,tag=all,type=marker]")], [42, 12, 10]);
    assert_eq!([count(&mut s, "@e[tag=m1,type=!marker]"), count(&mut s, "@e[tag=pig,tag=!m1]"), count(&mut s, "@e[tag=none]"), count(&mut s, "@e[tag=]")], [2, 0, 0, 0]);
    // By place, too: near and far, few and many.
    assert_eq!(count(&mut s, "@e[x=2.5,y=-60,z=2.5,distance=..1.5,tag=all]"), 2);
    assert_eq!(count(&mut s, "@e[x=2.5,y=-60,z=2.5,distance=..1.5,tag=pig]"), 1);
    assert_eq!(count(&mut s, "@e[x=2.5,y=-60,z=2.5,distance=..100,tag=m1]"), 12);
    assert_eq!(cmd(&mut s, "tag @e[type=marker,limit=3] add few"), "Added tag 'few' to 3 entities");
    // (Those of a few, looked up one by one, and of most, gone through in a row: in any order, some twice or not there.)
    let all: Vec<i32> = s.mobs.list.keys().copied().collect();
    let (last, gone) = (*all.last().unwrap(), all.last().unwrap() + 1);
    let mut set = |ids: &[i32], on: bool| s.mobs.list.set_tags(ids, "odd", on);
    assert_eq!(set(&[last, all[0], last, gone], true), [Some(true), Some(true), Some(false), None]);
    let most: Vec<Option<bool>> = all.iter().map(|id| Some(![all[0], last].contains(id))).chain([None]).collect();
    assert_eq!(set(&[&all[..], &[gone]].concat(), true), most);
    assert_eq!(set(&all[1..], false), vec![Some(true); all.len() - 1]);
    assert_eq!((set(&[], false), set(&all, false).iter().filter(|c| **c == Some(true)).count()), (vec![], 1));
    assert_eq!(cmd(&mut s, "tag @e[tag=all] add all"), "Target either already has the tag or has too many tags");
    assert_eq!(count(&mut s, "@e[tag=few,tag=all]"), 3);
    assert_eq!(cmd(&mut s, "tag @e[tag=few] remove all"), "Removed tag 'all' from 3 entities");
    assert_eq!([count(&mut s, "@e[tag=all]"), count(&mut s, "@e[tag=few]"), count(&mut s, "@e[tag=few,tag=all]")], [39, 3, 0]);
    // Whatever else writes them, and the world going on.
    cmd(&mut s, "data modify entity @e[tag=pig,limit=1] Tags set value [\"other\"]");
    cmd(&mut s, "data modify entity @e[type=item,limit=1] Tags append value \"other\"");
    s.run_tick();
    assert_eq!([count(&mut s, "@e[tag=pig]"), count(&mut s, "@e[tag=other]"), count(&mut s, "@e[tag=all]")], [0, 2, 38]);
    // Elsewhere they are others.
    cmd(&mut s, "execute in the_nether run tp @e[tag=other] 0 100 0");
    assert_eq!(count(&mut s, "@e[tag=other]"), 2);
    cmd(&mut s, "execute in overworld run tp @e[tag=other] 0 -60 0");
    assert_eq!([count(&mut s, "@e[tag=other]"), count(&mut s, "@e[tag=other,distance=..100000]")], [2, 2]);
    cmd(&mut s, "kill @e[tag=all]");
    s.run_tick();
    assert_eq!([count(&mut s, "@e[tag=all]"), count(&mut s, "@e[tag=few]"), count(&mut s, "@e[tag=other]")], [0, 3, 1]);
    cmd(&mut s, "tp @e[tag=few,limit=1] 1000 -60 0");
    assert_eq!(count(&mut s, "@e[tag=few]"), 2);
}

/// A selector without a place means all levels: none is passed over where somebody matches, and
/// what is known of land in one counts for nothing in another.
#[test]
fn a_search_in_all_levels_misses_nobody() {
    let mut s = sim("command-levels");
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "execute in the_nether run forceload add 0 0");
    cmd(&mut s, "execute in the_nether run forceload add 1000 0");
    cmd(&mut s, "execute in the_end run forceload add 0 0");
    cmd(&mut s, "summon marker 0 -60 0 {Tags:[\"a\",\"far\"]}");
    cmd(&mut s, "execute in the_nether run summon marker 1000 90 0 {Tags:[\"far\",\"b\"]}");
    cmd(&mut s, "execute in the_nether run summon item 0 90 0 {Item:{id:\"stone\"},Tags:[\"c\"],NoGravity:1b}");
    cmd(&mut s, "execute in the_end run summon pig 0 90 0 {NoAI:1b,Tags:[\"b\"]}");
    for d in ["overworld", "the_nether", "the_end"] {
        let mut n = |sel: &str| cmd(&mut s, &format!("execute in {d} if entity {sel}")).replace("Test passed. Count: ", "").replace("Test failed", "0");
        let found = ["@e", "@e[tag=a]", "@e[tag=b]", "@e[tag=c]", "@e[tag=far]", "@e[tag=b,tag=far]", "@e[type=pig]", "@e[type=item]", "@e[type=!pig,tag=b]", "@e[type=cow]", "@e[tag=!b]"].map(&mut n);
        assert_eq!(found.join(" "), "4 1 2 1 2 1 1 1 1 0 2", "from {d}");
    }
    // The land the first is on now is loaded in the Nether only.
    s.run_tick();
    cmd(&mut s, "tp @e[tag=a] 1000 -60 0");
    assert_eq!([count(&mut s, "@e[tag=a]"), count(&mut s, "@e[tag=far]"), count(&mut s, "@e[type=marker]")], [0, 1, 1]);
}

/// Over a column with nothing in it is the bottom of its dimension, which in the End is higher than
/// the room all dimensions share.
#[test]
fn over_the_void_is_the_bottom_of_the_dimension() {
    let mut s = sim("command-over-void");
    s.run_tick();
    // (Right after `/forceload` is soon enough.)
    cmd(&mut s, "execute in the_end run forceload add 300 300");
    let maps = ["world_surface", "motion_blocking", "motion_blocking_no_leaves", "ocean_floor"];
    for map in maps {
        cmd(&mut s, &format!("execute in the_end positioned 300 50 300 positioned over {map} run summon marker ~ ~ ~ {{Tags:[\"{map}\"]}}"));
    }
    s.run_tick();
    for map in maps {
        let at = cmd(&mut s, &format!("data get entity @e[tag={map},limit=1] Pos[1]"));
        assert!(at.ends_with(" 0.0d"), "{map}: {at}");
    }
    cmd(&mut s, "execute in the_end run setblock 300 7 300 stone");
    assert_eq!(cmd(&mut s, "execute in the_end positioned 300 50 300 positioned over world_surface run setblock ~ ~ ~ stone"), "Changed the block at 300, 8, 300");
}

#[test]
fn a_range_of_rotation_without_an_end_stops_at_359() {
    let mut s = sim("command-rotation");
    for (tag, yaw) in [("a", 0.0), ("b", 90.0), ("c", -90.0), ("d", -1.0)] {
        cmd(&mut s, &format!("summon marker 0 -60 0 {{Tags:[\"{tag}\"],Rotation:[{yaw}f,0f]}}"));
    }
    let who = |s: &mut Sim, range: &str| ["a", "b", "c", "d"].into_iter().filter(|t| count(s, &format!("@e[tag={t},y_rotation={range}]")) == 1).collect::<String>();
    assert_eq!(who(&mut s, "0.."), "abcd");
    assert_eq!(who(&mut s, "-1.."), "d", "an end that is not given is 359, which is -1");
    assert_eq!(who(&mut s, "..90"), "ab", "and a start 0");
    assert_eq!(who(&mut s, "80..280"), "bc");
    assert_eq!(who(&mut s, "270..10"), "acd");
}

#[test]
fn cave_air_stays_only_where_something_is() {
    let mut s = sim("command-cave-air");
    // (The section at the bottom holds the ground, the next one nothing.)
    assert_eq!(cmd(&mut s, "fill 0 -60 0 0 -40 0 cave_air"), "Successfully filled 12 block(s)");
    assert_eq!(cmd(&mut s, "execute if block 0 -49 0 cave_air"), "Test passed");
    assert_eq!(cmd(&mut s, "execute if block 0 -48 0 cave_air"), "Test failed");
}

#[test]
fn players_wear_body_armour_and_saddles_by_command() {
    let mut s = sim("command-tack");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, "item replace entity @p armor.body with diamond_horse_armor");
    cmd(&mut s, "item replace entity @p saddle with saddle");
    s.run_tick();
    assert_eq!(cmd(&mut s, "execute if items entity @p armor.body diamond_horse_armor"), "Test passed. Count: 1");
    assert_eq!(s.players[&id].attr(crate::game::attribute::ARMOR), 11.0, "it protects them, too");
    assert_eq!(cmd(&mut s, "item replace entity @p armor.body with apple"), "No targets accepted item 1 minecraft:apple into the specified slots");
    let saved = s.players[&id].inv.to_nbt().1;
    assert!(saved.compound("body").is_some() && saved.compound("saddle").is_some());
    assert!(cmd(&mut s, "clear @p saddle").starts_with("Removed 1 item"));
    assert_eq!(cmd(&mut s, "execute if items entity @p saddle *"), "Test failed");
    cmd(&mut s, "kill @p");
    assert_eq!(count(&mut s, "@e[type=item]"), 1);
    assert!(s.players[&id].inv.tack.iter().all(|t| t.is_empty()));
}

/// Vanilla's empty stack has no components, so it says that it holds one, whatever was typed.
#[test]
fn air_stacks_to_one() {
    let mut s = sim("command-air");
    let (_id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let one = "minecraft:air can only stack up to 1";
    assert_eq!(cmd(&mut s, "item replace entity @p container.0 with air 2"), one);
    assert_eq!(cmd(&mut s, "item replace entity @p container.0 with air[max_stack_size=5] 4"), one);
    assert_eq!(cmd(&mut s, "give @p air 101"), "Can't give more than 100 of [Air]");
    assert!(cmd(&mut s, "give @p air 100").starts_with("Gave 100 [Air]"));
}

/// A chest that commands reach into stays at hand, and still everybody sees what is in it.
#[test]
fn comparators_hear_of_commands_but_not_beside_a_pot() {
    let mut s = sim("command-comparator");
    cmd(&mut s, "forceload add 3 3");
    s.run_tick();
    for (block, want) in [("barrel", 1), ("decorated_pot", 0)] {
        cmd(&mut s, &format!("setblock 3 -60 3 {block}"));
        cmd(&mut s, "setblock 4 -60 3 comparator[facing=west]");
        (0..4).for_each(|_| s.run_tick());
        cmd(&mut s, "item replace block 3 -60 3 container.0 with stone 40");
        (0..4).for_each(|_| s.run_tick());
        assert_eq!(cmd(&mut s, "data get block 4 -60 3 OutputSignal"), format!("4, -60, 3 has the following block data: {want}"), "{block}");
        cmd(&mut s, "setblock 4 -60 3 air");
    }
}

/// Orbs may be worth less than nothing and be more than 65,535 in one, and how a scale is shown is
/// rounded as Java does.
#[test]
fn orbs_worth_less_than_nothing() {
    let mut s = sim("orbs-below-nothing");
    let cmd = |s: &mut Sim, c: &str| s.console_command(c, false).concat();
    cmd(&mut s, "summon experience_orb 3 -40 3 {Value:-5s,Count:70000,Tags:[o]}");
    for (path, says) in [
        ("Value", "Experience Orb has the following entity data: -5s"),
        ("Count", "Experience Orb has the following entity data: 70000"),
        ("Value 0.125", "Value on Experience Orb after scale factor of 0.13 is -1"),
        ("Value 1.005", "Value on Experience Orb after scale factor of 1.01 is -6"),
    ] {
        assert_eq!(cmd(&mut s, &format!("data get entity @n[tag=o] {path}")), says);
    }
}

#[test]
fn item_commands_leave_the_chest_as_it_is_saved() {
    let mut s = sim("command-chest");
    cmd(&mut s, "setblock 3 -60 3 chest");
    cmd(&mut s, "item replace block 3 -60 3 container.4 with diamond 7");
    let count = |c: Option<crate::nbt::Compound>| c.and_then(|c| c.list("Items").map(|l| l.len()));
    assert_eq!(count(s.block_entity_view([3, -60, 3])), Some(1), "seen at once");
    assert_eq!(cmd(&mut s, "execute if blocks 3 -60 3 3 -60 3 3 -60 3 all"), "Test passed. Count: 1");
    cmd(&mut s, "setblock 4 -60 3 chest");
    assert_eq!(cmd(&mut s, "execute if blocks 3 -60 3 3 -60 3 4 -60 3 all"), "Test failed", "one is empty");
    // Nothing but air is like anything, as far as `masked` goes; other air is no air here, and
    // over the top of the world there is another kind.
    assert_eq!(cmd(&mut s, "execute if blocks 3 -50 3 4 -49 4 3 -60 3 masked"), "Test passed. Count: 0");
    assert_eq!(cmd(&mut s, "execute unless blocks 3 -50 3 4 -49 4 3 -60 3 masked"), "Test failed. Count: 0");
    assert_eq!(cmd(&mut s, "execute if blocks 3 318 3 3 319 3 3 319 3 masked"), "Test passed. Count: 0");
    assert_eq!(cmd(&mut s, "execute if blocks 3 318 3 3 319 3 3 319 3 all"), "Test failed");
    cmd(&mut s, "setblock 3 -50 3 cave_air");
    assert_eq!(cmd(&mut s, "execute if blocks 3 -50 3 3 -50 3 3 -48 3 masked"), "Test failed");
    assert_eq!(cmd(&mut s, "execute if blocks 3 -50 3 3 -50 3 3 -50 3 masked"), "Test passed. Count: 1");
    cmd(&mut s, "data modify block 3 -60 3 Items[0].count set value 9");
    assert_eq!(cmd(&mut s, "execute if items block 3 -60 3 container.4 diamond"), "Test passed. Count: 9");
    cmd(&mut s, "setblock 3 -60 3 air");
    cmd(&mut s, "setblock 3 -60 3 barrel");
    assert_eq!(cmd(&mut s, "execute if items block 3 -60 3 container.* *"), "Test failed", "a new block is a new container");
    cmd(&mut s, "item replace block 3 -60 3 container.2 with diamond 3");
    for _ in 0..400 {
        s.run_tick();
    }
    assert!(s.containers.is_empty(), "it is let go after a while");
    assert_eq!(count(s.world.block_entity(3, -60, 3)), Some(1), "and was written back");
}

/// Searches by place that need no look at everybody (every one is held against one that does).
#[test]
fn the_nearest_and_anybody_near_are_found_in_a_crowd() {
    let mut s = sim("command-near");
    cmd(&mut s, "forceload add -16 -16 31 31");
    s.run_tick();
    let mut rng = fastrand::Rng::with_seed(41);
    for i in 0..120 {
        let (what, x, z) = (["marker", "pig", "item", "shulker", "item_frame"][i % 5], rng.i32(0..60), rng.i32(0..60));
        let data = if what == "item" { "{Item:{id:\"stone\"},NoGravity:1b}" } else { "{NoAI:1b,Facing:1b}" };
        cmd(&mut s, &format!("summon {what} {}.25 -60 {}.75 {data}", x / 2 - 8, z / 2 - 8));
    }
    cmd(&mut s, "scoreboard objectives add n dummy");
    for i in 0..60 {
        let at = format!("execute positioned {} -60 {}", rng.i32(-10..24), rng.i32(-10..24));
        let kind = ["type=marker,", "", "type=!pig,", "type=item,", "type=shulker,"][i % 5];
        let (reach, few) = (rng.i32(1..12), rng.i32(1..11));
        cmd(&mut s, &format!("{at} as @e[{kind}distance=..{reach},sort=nearest,limit={few}] run scoreboard players add @s n 1"));
        cmd(&mut s, &format!("{at} as @e[{kind}distance=2..{reach},sort=nearest,limit=1] run scoreboard players add @s n 1"));
        cmd(&mut s, &format!("{at} if entity @e[{kind}distance=..{few}] unless entity @e[{kind}distance=3..4] run scoreboard players add #some n 1"));
        cmd(&mut s, &format!("{at} if entity @e[{kind}dx=3,dy=1,dz=3,scores={{n=2..}}] run scoreboard players add #some n 1"));
    }
    // Of those as near the first to come is meant, and there is one even where all are far.
    for c in ["kill @e", "summon marker 3 -60 0 {Tags:[\"a\"]}", "summon marker -3 -60 0 {Tags:[\"b\"]}", "summon marker 0 -60 12 {Tags:[\"c\"]}"] {
        cmd(&mut s, c);
    }
    for _ in 0..20 {
        cmd(&mut s, "summon marker 0 -60 -9");
    }
    let mut first = |c: &str| cmd(&mut s, &format!("execute positioned 0 -60 0 run tag @e[type=marker,{c}] list"));
    let near = first("distance=..20,sort=nearest,limit=1");
    assert_eq!(near, "Marker has 1 tag(s): b");
    let near = first("distance=..20,sort=nearest,limit=2");
    assert_eq!(near, "The 2 entities have 2 total tag(s): a, b");
    assert_eq!(first("distance=10..20,sort=nearest,limit=1"), "Marker has 1 tag(s): c");
}

#[test]
fn spreadplayers_puts_them_on_the_highest_ground_there_is() {
    let mut s = sim("command-spread");
    cmd(&mut s, "forceload add 0 0");
    s.run_tick();
    cmd(&mut s, "summon marker 1 -60 1");
    let mut to = |c: &str, max: &str| {
        cmd(&mut s, c);
        let said = cmd(&mut s, &format!("spreadplayers 4.5 4.5 0 1 {max}false @e[type=marker]"));
        (said.starts_with("Spread 1"), s.mobs.list.values().find(|m| !m.removed).unwrap().pos[1])
    };
    assert_eq!(to("fill 2 -50 2 7 -50 7 stone", ""), (true, -49.0));
    // Below the roof, or on it if it is lower than asked for.
    assert_eq!(to("fill 2 40 2 7 40 7 glass", "under 40 "), (true, -49.0));
    assert_eq!(to("say", "under 41 "), (true, 41.0));
    assert_eq!(to("say", "under 2147483647 "), (true, 41.0));
    // Nothing but water, and nothing at all.
    assert_eq!(to("fill 2 41 2 7 41 7 water", ""), (false, 41.0));
    assert_eq!(to("fill 2 -64 2 7 41 7 air", ""), (false, 41.0));
}

/// What a function makes and kills again, over and over, is not found any more.
#[test]
fn the_killed_are_gone_from_their_tags() {
    let mut s = sim("command-killed-tags");
    for i in 0..60 {
        cmd(&mut s, "summon marker 1 -60 1 {Tags:[\"new\"]}");
        assert_eq!(cmd(&mut s, "execute if entity @e[tag=new]"), "Test passed. Count: 1", "round {i}");
        if i % 7 == 0 {
            cmd(&mut s, "summon pig 1 -60 1 {Tags:[\"new\",\"old\"],NoAI:1b}");
            cmd(&mut s, "tag @e[type=pig] remove new");
        }
        assert_eq!(cmd(&mut s, "kill @e[tag=new]"), "Killed Marker");
        assert_eq!(cmd(&mut s, "execute if entity @e[tag=new]"), "Test failed");
        assert_eq!(cmd(&mut s, "execute if entity @e[tag=old]"), format!("Test passed. Count: {}", i / 7 + 1));
    }
}

/// `/execute as … in …`: who runs a command need not be in the level it runs in, and still has
/// its name, its eyes and its loot.
#[test]
fn an_entity_runs_commands_in_another_level() {
    let mut s = sim("command-elsewhere");
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, "execute in the_nether run forceload add 0 0");
    cmd(&mut s, "summon pig 2 -60 2 {NoAI:1b,CustomName:\"Bacon\"}");
    let eye = s.mobs.list.values().next().unwrap().eye_height();
    cmd(&mut s, "summon item 2 -60 4 {Item:{id:\"stone\"}}");
    cmd(&mut s, "execute in the_nether run summon marker 0 90 0 {Tags:[\"mark\"]}");
    while rx.try_recv().is_ok() {}
    cmd(&mut s, "execute as @e[type=pig] in the_nether run me waves");
    cmd(&mut s, "execute as @e[type=item] in the_nether run w p1000 psst");
    let mut said = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let Event::ChatLine(l) = &*ev {
            said.push(l.text().to_plain());
        }
    }
    assert_eq!(said, ["* Bacon waves", "Stone whispers to you: psst"]);
    cmd(&mut s, "execute as @e[type=pig] at @s anchored eyes in the_nether run tp @e[tag=mark] ^ ^ ^");
    assert_eq!(cmd(&mut s, "data get entity @e[tag=mark,limit=1] Pos[1] 1000"), format!("Pos[1] on Marker after scale factor of 1000.00 is {}", ((eye - 60.0) * 1000.0).floor()));
    let loot = cmd(&mut s, "execute as @e[type=pig] in the_nether run loot spawn 0 100 0 kill @s");
    assert!(loot.contains("minecraft:entities/pig"), "{loot}");
}

/// What a new mob is told to do comes after the mob.
#[test]
fn a_new_mob_swings_once_it_is_seen() {
    let mut s = sim("command-swing");
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    while rx.try_recv().is_ok() {}
    assert_eq!(cmd(&mut s, "execute summon pig run swing @s offhand"), "Made Pig swing an arm");
    s.track_mobs();
    let mut seen = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::MobsShown(l) => seen.extend(l.iter().map(|_| "shown")),
            Event::Cmd(c) if matches!(**c, CmdEvent::SwingArm { hand: 1, .. }) => seen.push("swings"),
            _ => {}
        }
    }
    assert_eq!(seen, ["shown", "swings"]);
}

#[test]
fn the_source_itself_has_to_be_in_the_box() {
    let mut s = sim("command-source-box");
    cmd(&mut s, "forceload add 0 0");
    cmd(&mut s, "summon pig 2.5 -60 2.5 {NoAI:1b,Tags:[\"a\"]}");
    cmd(&mut s, "summon item 2.5 -60 2.5 {Item:{id:\"stone\"},Tags:[\"a\"]}");
    for (only, both) in [("x=2,y=-60,z=2,dx=0,dy=0,dz=0", 2), ("x=2,y=-59.5,z=2,dx=0,dy=0,dz=0", 1), ("x=2,y=-300,z=2,dx=0", 0), ("x=6,dx=5,dy=300", 0)] {
        let said = cmd(&mut s, &format!("execute as @e[tag=a] at @s if entity @s[{only}]"));
        assert_eq!(said.matches("Test passed").count(), both, "{only}: {said}");
    }
}

/// `updateInvisibilityStatus`: armor stands show no swirls, and whether somebody's last ones
/// were a beacon's stays as it was.
#[test]
fn swirls_of_effects_as_clients_are_told() {
    use crate::game::effect::Effect;
    use crate::game::mob::{data::Value, types_gen::{id as ty, meta}};
    let mut s = sim("command-swirls");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, "summon armor_stand 2 -60 2");
    cmd(&mut s, "summon pig 2 -60 4 {NoAI:1b,active_effects:[{id:speed,duration:3,ambient:1b}]}");
    cmd(&mut s, "effect give @e[type=armor_stand] glowing 30");
    let told = |s: &Sim, ty: u16| {
        let m = s.mobs.list.values().find(|m| m.ty == ty).unwrap();
        let swirls = matches!(m.data.get(meta::LIVING_ENTITY_EFFECT_PARTICLES), Value::Particles(p) if !p.is_empty());
        (swirls, m.data.bool(meta::LIVING_ENTITY_EFFECT_AMBIENCE))
    };
    s.run_tick();
    assert_eq!((told(&s, ty::ARMOR_STAND), told(&s, ty::PIG)), ((false, false), (true, true)));
    for _ in 0..4 {
        s.run_tick();
    }
    assert_eq!(told(&s, ty::PIG), (false, true));
    cmd(&mut s, "effect give @e[type=pig] luck");
    s.run_tick();
    assert_eq!(told(&s, ty::PIG), (true, false));
    // Players' too.
    let look = |s: &Sim| (!s.players[&id].snap.look.particles.is_empty(), s.players[&id].snap.look.ambient);
    s.add_effect(id, Effect { ambient: true, ..Effect::new(crate::game::effect::by_name("speed").unwrap(), 2, 0) });
    s.run_tick();
    assert_eq!(look(&s), (true, true));
    for _ in 0..3 {
        s.run_tick();
    }
    assert_eq!(look(&s), (false, true));
}

/// `SwingState.startIfAble`: nobody begins another swing in the first half of one, and mobs
/// strike with what they hold as players do.
#[test]
fn an_arm_swings_half_way_before_it_begins_again() {
    use crate::game::{mob::Action, sim::arm::Motion};
    let mut s = sim("command-swing-half");
    let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, "summon zombie 3 -60 3 {NoAI:1b,equipment:{mainhand:{id:golden_spear}}}");
    s.run_tick();
    let mut swings = |s: &mut Sim, who: &str| {
        while rx.try_recv().is_ok() {}
        assert!(cmd(s, &format!("swing {who} mainhand stab 10")).ends_with("swing an arm"));
        let mut n = 0;
        while let Ok(ev) = rx.try_recv() {
            n += matches!(&*ev, Event::Cmd(c) if matches!(**c, CmdEvent::SwingArm { kind: 2, duration: 10, .. })) as i32;
        }
        n
    };
    for who in ["@p", "@e[type=zombie]"] {
        let seen: Vec<i32> = (0..8)
            .map(|_| {
                let n = swings(&mut s, who);
                s.run_tick();
                n
            })
            .collect();
        assert_eq!(seen, [1, 0, 0, 0, 0, 0, 1, 0], "{who}");
    }
    let zombie = s.mobs.list.values().next().unwrap();
    assert!(matches!(zombie.blow(false), Action::Swing { motion: Motion { kind: 2, ticks: 19 }, .. }));
}

/// `Entity.getEyeHeight` of those that are not living.
#[test]
fn eyes_of_items_and_the_like() {
    let mut s = sim("command-eyes");
    cmd(&mut s, "forceload add 0 0");
    for (what, eyes) in [("item 2.5 -60 2.5 {Item:{id:stone},Tags:[a]}", "-59.787499994039536d"), ("experience_orb 2.5 -60 2.5 {Tags:[a]}", "-59.57499998807907d"), ("falling_block 2.5 -60 2.5 {Tags:[a]}", "-59.16699993610382d"), ("tnt 2.5 -60 2.5 {Tags:[a]}", "-59.849999994039536d")] {
        cmd(&mut s, &format!("summon {what}"));
        let said = cmd(&mut s, "execute as @e[tag=a] at @s anchored eyes positioned ^ ^ ^ summon marker run data get entity @s Pos[1]");
        assert!(said.ends_with(eyes), "{what}: {said}");
        cmd(&mut s, "kill @e");
    }
}

/// Vanilla looks past the end of the text there, and Java's words are the answer.
#[test]
fn a_path_that_ends_in_a_bracket() {
    let mut s = sim("command-path-bracket");
    let said = cmd(&mut s, "data get storage x a[");
    assert!(said.contains("Could not parse command: Index 21 out of bounds for length 21"), "{said}");
    assert!(cmd(&mut s, "data get storage x a[]a").contains("Expected '.'"));
}

/// `/forceload add` waits for a chunk that is not there, and with it everything that was forced or
/// given up counts (as `ServerLevel.setChunkForced` does it). What vanilla said is written here.
#[test]
fn a_forced_chunk_is_there_at_once() {
    let Some(_) = super::commands::start_packs::own_process(module_path!(), "a_forced_chunk_is_there_at_once") else { return };
    let mut s = sim("forced-at-once");
    s.run_tick();
    cmd(&mut s, "scoreboard objectives add o dummy");
    let look = |name: &str, x: i32, z: i32| {
        let say = format!("run scoreboard players add {name}");
        format!("scoreboard players set {name} o 0\nexecute unless block {x} 0 {z} bedrock {say} o 1\nexecute if loaded {x} 0 {z} {say} o 2\n")
    };
    let first = [
        look("a", 1000, 1000),
        "forceload add 1000 1000\n".into(),
        look("b", 1000, 1000) + &look("c", 1032, 1000) + &look("d", 1048, 1000),
        // (This one is there already, on the edge: nothing is waited for.)
        "forceload add 1032 1000\n".into(),
        look("e", 1064, 1000),
        "forceload remove 1000 1000\n".into(),
        look("f", 968, 1000),
        "forceload add 3000 3000\n".into(),
        look("g", 3000, 3000) + &look("h", 984, 1000) + &look("i", 1064, 1000),
        "setblock 3000 0 3000 stone\nexecute if block 3000 0 3000 stone run scoreboard players set set o 1\n".into(),
        // (Who is in a chunk that came just now is not found before the next tick.)
        "summon armor_stand 3000 1 3000 {Tags:[\"zz\"],NoGravity:1b}\nscoreboard players set found o 0\nexecute if entity @e[tag=zz] run scoreboard players add found o 1\n".into(),
    ];
    let second = [
        "execute if entity @e[tag=zz] run scoreboard players add found o 2\n".into(),
        look("a", 3000, 3000) + &look("b", 3032, 3000),
        "forceload add 3032 3000\n".into(),
        look("c", 3032, 3000),
        "forceload add 5000 5000\n".into(),
        look("d", 3032, 3000) + &look("e", 5000, 5000),
        "forceload remove 3032 3000\n".into(),
        look("f", 3032, 3000),
    ];
    // (Chunks beside a forced one are there, but not finished: they are waited for as well.)
    let third = [
        "forceload add 7000 7000 7032 7000\n".into(),
        look("a", 7064, 7000) + &look("b", 7080, 7000),
        "forceload add 9000 9000\nforceload add 9016 9000\n".into(),
        look("c", 9048, 9000) + &look("d", 9064, 9000),
    ];
    let files = [("a/function/first.mcfunction", first.concat()), ("a/function/second.mcfunction", second.concat()), ("a/function/third.mcfunction", third.concat())];
    super::tag_tests::write_pack(&s, "p", &files.each_ref().map(|(name, text)| (*name, text.as_str())));
    cmd(&mut s, "datapack list");
    cmd(&mut s, "datapack enable \"file/p\"");
    let scores = |s: &mut Sim, names: &str| -> String {
        names.split(' ').map(|n| cmd(s, &format!("scoreboard players get {n} o")).split(' ').nth(2).unwrap_or("?").to_string()).collect()
    };
    cmd(&mut s, "function a:first");
    assert_eq!(scores(&mut s, "a b c d e f g h i set found"), "01100110110");
    s.run_tick();
    cmd(&mut s, "function a:second");
    assert_eq!(scores(&mut s, "a b c d e f found"), "3113132");
    s.run_tick();
    cmd(&mut s, "function a:third");
    assert_eq!(scores(&mut s, "a b c d"), "1010");
}

#[tokio::test]
async fn a_name_means_the_player_who_has_it() {
    let mut s = sim("command-names");
    let ids = [0.5, 2.5, 4.5].map(|x| join(&mut s, [x, -60.0, 0.5]).0);
    for (id, name) in ids.iter().zip(["Ann", "Bob", "ANN"]) {
        s.players.get_mut(id).unwrap().snap.name = name.into();
    }
    let named = |s: &Sim, name: &str| s.players.named(name).map(|p| p.snap.id);
    assert_eq!(["ann", "bOB", "Ann", "#ann", "an", ""].map(|n| named(&s, n)), [Some(ids[0]), Some(ids[1]), Some(ids[0]), None, None, None]);
    cmd(&mut s, "scoreboard objectives add o dummy");
    cmd(&mut s, "scoreboard players set bob o 3");
    cmd(&mut s, "scoreboard players set bobby o 4");
    assert_eq!(cmd(&mut s, "scoreboard players get Bob o"), "Bob has 3 [o]");
    assert_eq!(cmd(&mut s, "scoreboard players get @a[name=Bob,limit=1] o"), "Bob has 3 [o]");
    // Who left has no name any more, but keeps the score of the name as it was.
    s.leave(ids[0]);
    s.leave(ids[1]);
    assert_eq!(["ann", "bob"].map(|n| named(&s, n)), [Some(ids[2]), None]);
    assert_eq!(cmd(&mut s, "scoreboard players get Bob o"), "Bob has 3 [o]");
    assert!(cmd(&mut s, "scoreboard players get bob o").contains("none is set"));
}
