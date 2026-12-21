//! Brushing suspicious sand and gravel.

use super::environment_tests::join;
use super::interact_tests::*;
use super::redstone_tests::sim;
use super::update::P;
use super::*;
use crate::game::blockfx::Fx;
use crate::nbt::{Compound, Tag};

/// The suspicious block: one block north of the player's feet.
const S: P = [0, -60, -1];

/// A world with a suspicious block and a player in survival who stands south of it, looks
/// down at its side and holds a brush; a second player watches.
fn dig(name: &str, block: &str) -> (super::redstone_tests::TestSim, i32, Rx, Rx) {
    let mut s = sim(name);
    s.command_setblock([0, -61, -1], "stone");
    s.command_setblock(S, block);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.9]);
    let (_, other) = join(&mut s, [3.5, -60.0, 0.5]);
    survival(&mut s, id);
    give(&mut s, id, "brush", 1);
    let p = s.players.get_mut(&id).unwrap();
    // Yaw 180 looks north, pitch 60 down: the view meets the block's south face.
    p.snap.pos.yaw = 180.0;
    p.snap.pos.pitch = 60.0;
    s.send_block_changes();
    (s, id, rx, other)
}

/// One game tick: the level (scheduled block ticks), then the player.
fn tick(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_entities();
        s.tick_player(id);
        s.send_block_changes();
    }
}

fn dusted(s: &Sim) -> i32 {
    kind::get_int(s.bs(S), "dusted")
}

fn hides(s: &mut Sim, loot: &str) {
    let mut be = Compound::new();
    be.insert("LootTable", Tag::String(loot.into()));
    s.world.set_block_entity(S[0], S[1], S[2], "brushable_block", be);
}

fn hides_item(s: &mut Sim, item: &str, n: u8) {
    let mut be = Compound::new();
    be.insert("item", Tag::Compound(ItemStack::new(items::item_id(item).unwrap(), n).to_nbt()));
    s.world.set_block_entity(S[0], S[1], S[2], "brushable_block", be);
}

/// The block entity data the last update sent to clients.
fn shown(evs: &[Arc<Event>]) -> Option<Compound> {
    evs.iter().rev().find_map(|e| match &**e {
        Event::BlockEntityData { ty: "brushable_block", data, .. } => Some((**data).clone()),
        _ => None,
    })
}

fn brushed_away(evs: &[Arc<Event>]) -> usize {
    evs.iter().filter(|e| matches!(&***e, Event::Fx(Fx::Brushed { .. }))).count()
}

#[test]
fn a_held_brush_strokes_every_ten_ticks_until_the_find_drops() {
    let (mut s, id, mut rx, mut other) = dig("brush_hold", "suspicious_sand");
    hides_item(&mut s, "emerald", 1);
    drain(&mut rx);
    drain(&mut other);
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    assert!(s.players[&id].using.is_some(), "the brush is held in use");
    tick(&mut s, id, 4);
    assert_eq!(dusted(&s), 0, "the first stroke ends on the fifth tick");
    tick(&mut s, id, 1);
    assert_eq!(dusted(&s), 1);
    assert_eq!(sounds(&drain(&mut other)), ["item.brush.brushing.sand"], "the others hear the bristles");
    let mine = drain(&mut rx);
    assert!(sounds(&mine).is_empty(), "the brusher's own client plays the sound");
    let tag = shown(&mine).expect("the block entity goes out with the block");
    assert_eq!(tag.get("hit_direction"), Some(&Tag::Byte(3)), "the face the brushing began on (south), a byte as vanilla writes it");
    assert!(tag.compound("item").is_some(), "the find shows");
    let java = crate::world::encode::java_update_tag("brushable_block", &tag);
    assert_eq!(java.0.len(), 2, "Java gets the find and the face, nothing else: {java:?}");
    // Strokes 2 to 9: the block shows more after the third and the sixth.
    tick(&mut s, id, 10);
    assert_eq!(dusted(&s), 1);
    tick(&mut s, id, 10);
    assert_eq!(dusted(&s), 2);
    tick(&mut s, id, 30);
    assert_eq!(dusted(&s), 3);
    tick(&mut s, id, 30);
    assert_eq!(block(&s, S), "suspicious_sand[dusted=3]", "nine strokes are not enough");
    assert!(items_on_ground(&s).is_empty());
    drain(&mut other);
    tick(&mut s, id, 10);
    assert_eq!(block(&s, S), "sand", "the tenth stroke leaves plain sand");
    assert_eq!(items_on_ground(&s), [("emerald", 1)]);
    let at = s.entities.values().find_map(|e| matches!(e.body, Body::Item { .. }).then_some(e.pos)).unwrap();
    assert_eq!(at, [0.5, -59.375, 0.5], "the find lies in front of the face that was brushed");
    assert_eq!(brushed_away(&drain(&mut other)), 1, "everyone sees the block crumble");
    assert_eq!(s.players[&id].inv.held().damage(), 1, "uncovering a find wears the brush");
    assert!(s.world.block_entity(S[0], S[1], S[2]).is_none(), "plain sand keeps nothing");
    // The brush goes on sweeping over plain sand, with the plain sound, for ten seconds.
    tick(&mut s, id, 10);
    assert_eq!(sounds(&drain(&mut other)), ["item.brush.brushing.generic"]);
    assert!(s.players[&id].using.is_some());
    tick(&mut s, id, 95);
    assert!(s.players[&id].using.is_none(), "the use ends by itself after 200 ticks");
}

#[test]
fn a_block_left_alone_covers_itself_up_again() {
    let (mut s, id, _rx, mut other) = dig("brush_reset", "suspicious_gravel");
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    tick(&mut s, id, 35);
    assert_eq!(dusted(&s), 2, "four strokes");
    assert_eq!(sounds(&drain(&mut other)), ["item.brush.brushing.gravel"; 4]);
    s.handle(ToGame::ReleaseUse { id });
    assert!(s.players[&id].using.is_none());
    // Nothing for forty ticks after the last stroke, then two strokes less every four ticks.
    tick(&mut s, id, 38);
    assert_eq!(dusted(&s), 2);
    tick(&mut s, id, 4);
    assert_eq!(dusted(&s), 1, "four strokes became two");
    drain(&mut other);
    tick(&mut s, id, 4);
    assert_eq!(dusted(&s), 0);
    let last = shown(&drain(&mut other)).unwrap();
    assert!(last.get("hit_direction").is_none(), "an untouched block names no face");
    assert_eq!(s.bx.brushed[&S].count, 0, "the block stays known as one that was brushed");
    assert_eq!(s.players[&id].inv.held().damage(), 0, "strokes alone do not wear the brush");
}

#[test]
fn the_first_stroke_rolls_the_loot_table() {
    let (mut s, id, _rx, _other) = dig("brush_loot", "suspicious_sand");
    hides(&mut s, "minecraft:archaeology/desert_well");
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    tick(&mut s, id, 5);
    let be = s.world.block_entity(S[0], S[1], S[2]).unwrap();
    assert!(be.get("LootTable").is_none(), "the table is used up");
    let item = ItemStack::from_nbt(be.compound("item").expect("a desert well always hides something"));
    assert!(matches!(item.info().name, "arms_up_pottery_sherd" | "brewer_pottery_sherd" | "brick" | "emerald" | "stick" | "suspicious_stew"), "{}", item.info().name);
    tick(&mut s, id, 90);
    assert_eq!(block(&s, S), "sand");
    assert_eq!(items_on_ground(&s), [(item.info().name, 1)]);
}

#[test]
fn looking_away_ends_the_brushing() {
    let (mut s, id, _rx, _other) = dig("brush_away", "suspicious_sand");
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    tick(&mut s, id, 5);
    assert_eq!(dusted(&s), 1);
    // Straight up there is nothing in reach.
    s.players.get_mut(&id).unwrap().snap.pos.pitch = -90.0;
    tick(&mut s, id, 1);
    assert!(s.players[&id].using.is_none());
    // A click while looking at no block does not start a use (the client's block is stale).
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    assert!(s.players[&id].using.is_none());
}

#[test]
fn creative_brushes_do_not_wear_and_adventure_players_cannot_brush() {
    let (mut s, id, _rx, _other) = dig("brush_modes", "suspicious_sand");
    hides_item(&mut s, "diamond", 1);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    tick(&mut s, id, 95);
    assert_eq!(block(&s, S), "sand");
    assert_eq!(s.players[&id].inv.held().damage(), 0);
    s.handle(ToGame::ReleaseUse { id });
    s.command_setblock(S, "suspicious_sand");
    s.players.get_mut(&id).unwrap().gamemode = 2;
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    assert!(s.players[&id].using.is_none());
}

#[test]
fn a_bedrock_click_is_one_try_at_a_stroke() {
    let (mut s, id, mut rx, mut other) = dig("brush_bedrock", "suspicious_sand");
    hides_item(&mut s, "emerald", 1);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let level_sounds = |evs: &[Arc<Event>]| evs.iter().filter(|e| matches!(&***e, Event::LevelSound { name: "brush", .. })).count();
    drain(&mut rx);
    drain(&mut other);
    // A click every tick, as fast as a client can send them: the block's own pause lets a
    // stroke through every ten ticks, the sound comes every nine.
    for _ in 0..20 {
        s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
        tick(&mut s, id, 1);
    }
    assert_eq!(s.bx.brushed[&S].count, 2);
    assert_eq!(level_sounds(&drain(&mut rx)), 3, "the brusher's own game gets the sound from the server");
    assert_eq!(level_sounds(&drain(&mut other)), 3);
    assert!(s.players[&id].using.is_some(), "the others see the arm brushing");
    // A click every ten ticks: every click is a stroke.
    for _ in 0..8 {
        tick(&mut s, id, 10);
        s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    }
    s.send_block_changes();
    assert_eq!(block(&s, S), "sand");
    assert_eq!(items_on_ground(&s), [("emerald", 1)]);
    assert_eq!(brushed_away(&drain(&mut rx)), 1);
    assert_eq!(s.players[&id].inv.held().damage(), 1);
}

#[test]
fn bedrock_is_told_the_strokes_and_the_face() {
    let (mut s, id, _rx, mut other) = dig("brush_actor", "suspicious_gravel");
    let actor = |s: &Sim, be: &Compound| crate::world::encode::bedrock_block_actor(S[0], S[1], S[2], s.bs(S), Some(be)).unwrap();
    // A block nobody touched, without a loot table: Mojang's server names an empty one.
    let fresh = actor(&s, &s.brush_shown(S));
    assert_eq!(fresh.str("id"), Some("BrushableBlock"));
    assert_eq!(fresh.str("type"), Some("minecraft:suspicious_gravel"));
    assert_eq!(fresh.str("LootTable"), Some("loot_tables/entities/empty_brushable_block.json"));
    assert_eq!((fresh.int("brush_count"), fresh.get("brush_direction")), (Some(0), Some(&Tag::Byte(6))));
    assert!(crate::world::encode::bedrock_block_actor(S[0], S[1], S[2], s.bs(S), None).is_none(), "a bare block update carries no actor");
    drain(&mut other);
    s.use_item_on(id, 0, S[0], S[1], S[2], 3, [0.5, 0.5, 1.0], false);
    tick(&mut s, id, 25);
    let a = actor(&s, &shown(&drain(&mut other)).unwrap());
    assert_eq!((a.int("brush_count"), a.get("brush_direction")), (Some(3), Some(&Tag::Byte(3))));
    assert!(a.get("LootTable").is_none() && a.get("item").is_none());
    // Covered up again, the block names no face, and no loot table any more: the first
    // stroke used it up.
    s.handle(ToGame::ReleaseUse { id });
    tick(&mut s, id, 60);
    assert_eq!(dusted(&s), 0);
    let a = actor(&s, &shown(&drain(&mut other)).unwrap());
    assert_eq!((a.int("brush_count"), a.get("brush_direction")), (Some(0), Some(&Tag::Byte(6))));
    assert!(a.get("LootTable").is_none());
}
