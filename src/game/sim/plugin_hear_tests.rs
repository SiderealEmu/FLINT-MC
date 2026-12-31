//! Plugins that say which changes of blocks they want to hear of (`hear-changes`): they are asked about those
//! and about no others. On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::plugin::{BlockCause, runtime_tests};

fn world(name: &str, plugin: &str) -> Option<TestSim> {
    let mut s = sim(name);
    s.plugins.replace(Some(runtime_tests::load(name, &[plugin])?));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some(s)
}

fn console(s: &mut Sim, line: &str) -> String {
    s.console_command(line, false).join("\n")
}

/// How often a plugin was asked about a block.
fn asked(s: &Sim) -> u32 {
    s.plugins.runtime().unwrap().loads().0[0].game.iter().find(|(what, _)| what.name() == "on_block_change").map_or(0, |c| c.1.calls as u32)
}

/// It is about to turn into something: whether it may, and how often that was asked.
fn turns(s: &mut Sim, p: [i32; 3], old: &str, new: &str) -> (bool, u32) {
    s.plugins.approved = Some(p);
    s.set_block_flags(p, st(old, &[]), fl::KNOWN_SHAPE);
    s.plugins.approved = None;
    let was = asked(s);
    s.plugins.cause = Some(BlockCause::Fluid);
    let may = s.plugin_block_change(p, st(new, &[]));
    s.plugins.cause = None;
    (may, asked(s) - was)
}

#[test]
fn a_plugin_hears_of_what_it_asked_for() {
    let Some(mut s) = world("hear_asked", "misbehave") else { return };
    let p = [3, -60, 3];
    // It had no use for the first, and is not asked again.
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 1));
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 0));
    // Now it has.
    assert_eq!(console(&mut s, "listen minecraft:stone #minecraft:beds"), "Ok(())");
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 1));
    assert_eq!(turns(&mut s, p, "water", "cobblestone"), (true, 0));
    assert_eq!(turns(&mut s, p, "water", "red_bed"), (true, 1));
    let heard = console(&mut s, "heard");
    assert!(heard.starts_with("minecraft:stone, minecraft:red_bed["), "{heard}");
    // A block there is none of changes nothing.
    assert_eq!(console(&mut s, "listen minecraft:stonk"), "Err(Error { kind: ErrorKind::Other, message: \"there is no block minecraft:stonk: did you mean minecraft:stone?\" })");
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 1));
    assert_eq!(console(&mut s, "listen minecraft:dirt"), "Ok(())");
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 0));
    // It has heard enough, and changes its mind once more.
    console(&mut s, "deaf");
    assert_eq!(turns(&mut s, p, "water", "dirt"), (true, 1));
    assert_eq!(turns(&mut s, p, "water", "dirt"), (true, 0));
    console(&mut s, "listen minecraft:dirt");
    assert_eq!(turns(&mut s, p, "water", "dirt"), (true, 1));
    // It is enough to know of stone afterwards.
    console(&mut s, "listen later minecraft:stone minecraft:cobblestone");
    console(&mut s, "heard");
    for new in ["stone", "dirt", "cobblestone"] {
        assert_eq!(turns(&mut s, p, "water", new), (true, 0));
    }
    let was = asked(&s);
    s.ask_of_new();
    assert_eq!((asked(&s) - was, console(&mut s, "heard").as_str()), (2, "minecraft:stone, minecraft:cobblestone"));
    s.ask_of_new();
    assert_eq!(asked(&s) - was, 2, "each once");
    console(&mut s, "listen minecraft:dirt");
    // The blocks in the tags are looked up anew.
    s.plugins.tags_changed();
    assert_eq!(turns(&mut s, p, "water", "dirt"), (true, 1));
    assert_eq!(turns(&mut s, p, "water", "stone"), (true, 0));
}

#[test]
fn a_claim_is_asked_about_its_own_land() {
    let Some(mut s) = world("hear_claims", "claims") else { return };
    let (id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    let (inside, outside) = ([12, -60, 12], [40, -60, 8]);
    assert!(s.plugins.hear_changes().is_none(), "no land, no questions");
    assert_eq!(turns(&mut s, inside, "water", "stone"), (true, 0));
    s.handle(ToGame::Command { id, line: "claim 6".into(), signed: None });
    assert!(s.plugins.hear_changes().is_some_and(|h| !h.all && h.dust));
    assert_eq!(turns(&mut s, inside, "water", "stone").1, 1);
    assert_eq!(turns(&mut s, outside, "water", "stone"), (true, 0));
    // An explosion is asked about where it reaches in, and only the rest breaks.
    let blocks = [inside, outside];
    for p in blocks {
        s.set_block_flags(p, st("dirt", &[]), fl::ALL);
    }
    let was = asked(&s);
    let (breaks, _) = s.plugin_blast_blocks(&blocks);
    assert_eq!((breaks.to_vec(), asked(&s) - was), (vec![outside], 1));
    s.handle(ToGame::Command { id, line: "claim remove".into(), signed: None });
    assert!(s.plugins.hear_changes().is_none());
}

#[test]
fn what_comes_in_a_tick_waits_for_its_end() {
    // (`warden` lets no creepers in.)
    let Some(mut s) = world("hear_new", "warden") else { return };
    s.rules.set("spawn_mobs", 0);
    let (_, mut rx) = join(&mut s, [8.5, -60.0, 8.5]);
    s.run_tick();
    let asked = |s: &Sim| s.plugins.runtime().unwrap().loads().0[0].game.iter().find(|(what, _)| what.name() == "on_entity_spawn").map_or(0, |c| c.1.calls as u32);
    let was = asked(&s);
    let mut shown = |s: &mut Sim| {
        s.flush();
        let mut ids = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::MobsShown(l) => ids.extend(l.iter().map(|m| m.id)),
                Event::EntitySpawned(e) => ids.push(e.id),
                _ => {}
            }
        }
        ids
    };
    shown(&mut s);
    // In the middle of a tick.
    s.looks.in_level = true;
    let at = [10.5, -60.0, 8.5];
    let creeper = s.spawn_mob(mob::types_gen::id::CREEPER, at, mob::SpawnReason::Natural, None);
    let cow = s.spawn_mob(mob::types_gen::id::COW, at, mob::SpawnReason::Natural, None);
    let gone = s.spawn_mob(mob::types_gen::id::PIG, at, mob::SpawnReason::Natural, None);
    let stone = ItemStack::new(crate::data::items::item_id("stone").unwrap(), 1);
    let item = s.spawn_entity([9.5, -60.0, 8.5], [0.0; 3], Body::Item { stack: stone.clone(), pickup_delay: 0 });
    let other = s.spawn_entity([9.5, -60.0, 8.5], [0.0; 3], Body::Item { stack: stone, pickup_delay: 0 });
    s.mobs.list.get_mut(&gone).unwrap().removed = true;
    s.track_mobs();
    s.track_entities();
    s.merge_item(item, &mut Vec::new());
    assert_eq!((asked(&s) - was, shown(&mut s)), (0, vec![]));
    assert!(s.entities.contains_key(&other), "nothing becomes of it before that");
    // An egg somebody uses is asked about at once.
    let egg = s.spawn_mob(mob::types_gen::id::CREEPER, at, mob::SpawnReason::SpawnItemUse, None);
    assert!(asked(&s) - was == 1 && s.mobs.list[&egg].removed);
    // The tick is over.
    s.looks.in_level = false;
    s.ask_of_new();
    assert_eq!(asked(&s) - was, 5);
    assert!(s.mobs.list[&creeper].removed && !s.mobs.list[&cow].removed);
    s.track_mobs();
    assert_eq!(shown(&mut s), [item, other, cow]);
}

#[test]
fn a_plugin_hears_of_clicks_with_its_items() {
    let Some(mut s) = world("hear_with", "misbehave") else { return };
    let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
    let clicks = |s: &mut Sim, item: &str| {
        let calls = |s: &Sim| s.plugins.runtime().unwrap().loads().0[0].game.iter().find(|(what, _)| what.name() == "on_interact").map_or(0, |c| c.1.calls as u32);
        let inv = &mut s.players.get_mut(&id).unwrap().inv;
        inv.slots[inv.selected] = if item.is_empty() { ItemStack::EMPTY } else { ItemStack::new(crate::data::items::item_id(item).unwrap(), 1) };
        let was = calls(s);
        assert!(s.plugin_interact(id, 0, None));
        calls(s) - was
    };
    assert_eq!([clicks(&mut s, ""), clicks(&mut s, "stick"), clicks(&mut s, "stone")], [1, 1, 1], "all of them unless it says so");
    assert_eq!(console(&mut s, "holding stick gems:*"), "Ok(())");
    assert_eq!([clicks(&mut s, ""), clicks(&mut s, "stick"), clicks(&mut s, "stone")], [0, 1, 0]);
    // A wrong item changes nothing, and no item brings all of them back.
    assert_eq!(console(&mut s, "holding minecraft:stonk"), "Err(Error { kind: ErrorKind::Other, message: \"there is no item minecraft:stonk: did you mean minecraft:stone?\" })");
    assert_eq!([clicks(&mut s, "stick"), clicks(&mut s, "stone")], [1, 0]);
    assert_eq!(console(&mut s, "holding"), "Ok(())");
    assert_eq!([clicks(&mut s, ""), clicks(&mut s, "stone")], [1, 1]);
}

#[test]
fn a_plugin_hears_of_clicks_on_its_blocks() {
    let Some(mut s) = world("hear_on", "misbehave") else { return };
    let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
    let (stone, bell) = ([4, -60, 2], [4, -60, 3]);
    for (at, block) in [(stone, "stone"), (bell, "bell")] {
        s.world.set_block(at[0], at[1], at[2], crate::data::blocks::registry().block(block).unwrap().default);
    }
    let clicks = |s: &mut Sim, on: Option<[i32; 3]>| {
        let calls = |s: &Sim| s.plugins.runtime().unwrap().loads().0[0].game.iter().find(|(what, _)| what.name() == "on_interact").map_or(0, |c| c.1.calls as u32);
        let was = calls(s);
        assert!(s.plugin_interact(id, 0, on));
        calls(s) - was
    };
    let all = |s: &mut Sim| [Some(stone), Some(bell), None].map(|on| clicks(s, on));
    assert_eq!(all(&mut s), [1, 1, 1], "all of them unless it says so");
    assert_eq!(console(&mut s, "clicked bell"), "Ok(())");
    assert_eq!(all(&mut s), [0, 1, 0]);
    assert_eq!(console(&mut s, "clicked stonk"), "Err(Error { kind: ErrorKind::Other, message: \"there is no block stonk: did you mean minecraft:stone?\" })");
    assert_eq!(all(&mut s), [0, 1, 0]);
    assert_eq!(console(&mut s, "clicked"), "Ok(())");
    assert_eq!(all(&mut s), [1, 1, 1]);
}
