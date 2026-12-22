//! Horns, lodestone compasses, the debug stick, the knowledge book and adventure mode
//! (special_items.rs) on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::interact_tests::{Rx, block, click, drain, give, held, sounds, survival};
use super::redstone_tests::{TestSim, sim};
use super::special_items::lodestone_target;
use super::update::P;
use super::*;
use crate::nbt::{Compound, Tag};

const AT: P = [0, -60, 1];

fn with(name: &str, state: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.command_setblock(AT, state);
    drain(&mut rx);
    (s, id, rx)
}

/// Put one `item` with a component in the player's hand.
fn hold(s: &mut Sim, id: i32, item: &str, component: &str, value: Tag) {
    give(s, id, item, 1);
    let p = s.players.get_mut(&id).unwrap();
    let mut st = p.inv.held().clone();
    st.set_component(component, value);
    let slot = p.inv.selected;
    p.inv.set(slot, st);
}

/// Game ticks: the level, then the player.
fn tick(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_player(id);
        s.compass_tick(id);
        s.send_block_changes();
    }
}

fn messages(l: &[Arc<Event>]) -> Vec<String> {
    l.iter()
        .filter_map(|e| match &**e {
            Event::Message { text, overlay: true } => Some(format!("{text:?}")),
            _ => None,
        })
        .collect()
}

#[test]
fn a_horn_sounds_once_in_seven_seconds() {
    let (mut s, id, mut rx) = with("a_horn_sounds_once_in_seven_seconds", "air");
    let (_, mut near) = join(&mut s, [3.5, -60.0, 0.5]);
    drain(&mut near);
    hold(&mut s, id, "goat_horn", "instrument", Tag::String("minecraft:call_goat_horn".into()));
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    let heard = drain(&mut near);
    assert!(sounds(&heard).contains(&"item.goat_horn.sound.5"));
    let own = drain(&mut rx);
    assert!(!sounds(&own).contains(&"item.goat_horn.sound.5"), "the player's Java client plays it itself");
    assert!(own.iter().any(|e| matches!(&**e, Event::PlayerSound { name: "horn_call5", .. })));
    assert!(own.iter().any(|e| matches!(&**e, Event::Cooldown { ticks: 140, .. })));
    assert!(s.players[&id].using.is_some());
    s.handle(ToGame::ReleaseUse { id });
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    assert!(!sounds(&drain(&mut near)).contains(&"item.goat_horn.sound.5"), "still cooling down");
    tick(&mut s, id, 141);
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    assert!(sounds(&drain(&mut near)).contains(&"item.goat_horn.sound.5"));
    tick(&mut s, id, 139);
    assert!(s.players[&id].using.is_some());
    tick(&mut s, id, 1);
    tick(&mut s, id, 1);
    assert!(s.players[&id].using.is_none(), "held up for 140 ticks");
}

#[test]
fn a_compass_points_to_its_lodestone_until_it_is_gone() {
    let (mut s, id, mut rx) = with("a_compass_points_to_its_lodestone_until_it_is_gone", "lodestone");
    give(&mut s, id, "compass", 2);
    click(&mut s, id, AT);
    assert!(sounds(&drain(&mut rx)).contains(&"item.lodestone_compass.lock"));
    // Of two, one is bound and goes to the inventory.
    assert_eq!(held(&s, id), ("compass", 1));
    assert!(s.players[&id].inv.held().component("lodestone_tracker").is_none());
    let bound = |s: &Sim| s.players[&id].inv.slots.iter().filter(|i| i.component("lodestone_tracker").is_some()).cloned().collect::<Vec<_>>();
    assert_eq!(bound(&s).len(), 1);
    // The last one changes in the hand.
    click(&mut s, id, AT);
    assert_eq!(bound(&s).len(), 2);
    assert_eq!(lodestone_target(s.players[&id].inv.held()), Some(("minecraft:overworld", AT)));
    tick(&mut s, id, 1);
    assert!(bound(&s).iter().all(|c| lodestone_target(c).is_some()));
    s.command_setblock(AT, "air");
    tick(&mut s, id, 1);
    assert_eq!(bound(&s).len(), 2, "still lodestone compasses");
    assert!(bound(&s).iter().all(|c| lodestone_target(c).is_none()), "pointing nowhere");
}

#[test]
fn the_debug_stick_turns_properties() {
    let (mut s, id, mut rx) = with("the_debug_stick_turns_properties", "oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]");
    give(&mut s, id, "debug_stick", 1);
    let before = block(&s, AT);
    click(&mut s, id, AT);
    assert_eq!(block(&s, AT), before, "not in survival");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let name = s.players[&id].snap.name.clone();
    s.console_command(&format!("op {name}"), false);
    drain(&mut rx);
    click(&mut s, id, AT);
    assert!(block(&s, AT).contains("facing=south"), "{}", block(&s, AT));
    assert!(messages(&drain(&mut rx)).iter().any(|m| m.contains("debug_stick.update")));
    // A hit takes the first property, the next hit the second; the block stays.
    for _ in 0..2 {
        s.handle(ToGame::Dig { id, action: Dig::Start, x: AT[0], y: AT[1], z: AT[2], face: 1, seq: 1 });
        tick(&mut s, id, 1);
    }
    assert!(messages(&drain(&mut rx)).iter().any(|m| m.contains("debug_stick.select") && m.contains("half")));
    click(&mut s, id, AT);
    assert!(block(&s, AT).contains("half=top"), "{}", block(&s, AT));
    s.command_setblock(AT, "stone");
    click(&mut s, id, AT);
    assert!(messages(&drain(&mut rx)).iter().any(|m| m.contains("debug_stick.empty")));
}

#[test]
fn a_knowledge_book_teaches_its_recipes() {
    let (mut s, id, mut rx) = with("a_knowledge_book_teaches_its_recipes", "air");
    hold(&mut s, id, "knowledge_book", "recipes", Tag::List(8, vec![Tag::String("minecraft:beacon".into()), Tag::String("minecraft:anvil".into())]));
    drain(&mut rx);
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::RecipesUnlocked(l) if l.len() == 2)));
    assert!(s.players[&id].inv.held().is_empty());
}

#[test]
fn adventure_players_need_the_right_item() {
    let (mut s, id, _rx) = with("adventure_players_need_the_right_item", "stone");
    s.players.get_mut(&id).unwrap().gamemode = 2;
    let blocks = |b: &str| {
        let mut c = Compound::new();
        c.insert("blocks", Tag::String(b.into()));
        Tag::Compound(c)
    };
    give(&mut s, id, "dirt", 4);
    click(&mut s, id, AT);
    assert_eq!(held(&s, id), ("dirt", 4));
    hold(&mut s, id, "dirt", "can_place_on", blocks("minecraft:glass"));
    click(&mut s, id, AT);
    assert_eq!(held(&s, id), ("dirt", 1), "not on stone");
    hold(&mut s, id, "dirt", "can_place_on", blocks("minecraft:stone"));
    click(&mut s, id, AT);
    assert_eq!(held(&s, id).1, 0);
    // Breaking: only what the tool names.
    let dig = |s: &mut Sim| {
        s.handle(ToGame::Dig { id, action: Dig::Start, x: AT[0], y: AT[1], z: AT[2], face: 1, seq: 1 });
        tick(s, id, 40);
        s.handle(ToGame::Dig { id, action: Dig::Finish, x: AT[0], y: AT[1], z: AT[2], face: 1, seq: 1 });
        tick(s, id, 1);
        block(s, AT)
    };
    give(&mut s, id, "diamond_pickaxe", 1);
    assert_eq!(dig(&mut s), "stone");
    hold(&mut s, id, "diamond_pickaxe", "can_break", Tag::List(10, vec![blocks("minecraft:dirt"), blocks("#minecraft:base_stone_overworld")]));
    assert_eq!(dig(&mut s), "air");
}
