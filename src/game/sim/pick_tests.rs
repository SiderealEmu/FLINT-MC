//! Picking blocks and mobs with the middle mouse button (sim/pick.rs), and what a placed
//! block keeps of its item (game/block_data.rs). Where the item goes for Bedrock players is
//! what Mojang's server did in the `pick` script of tools/bedrock_diff.

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::interact_tests::{B, drain, items_on_ground, with_player};
use super::redstone_tests::sim;
use super::update::*;
use super::*;
use crate::nbt::Tag;

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

/// The inventory as `slot:item x count`, and the slot in the hand.
fn bag(s: &Sim, id: i32) -> (Vec<(usize, &'static str, u8)>, usize) {
    let inv = &s.players[&id].inv;
    let l = (0..36).filter(|&i| !inv.slots[i].is_empty()).map(|i| (i, inv.slots[i].info().name, inv.slots[i].count)).collect();
    (l, inv.selected)
}

#[test]
fn a_picked_block_goes_where_each_edition_puts_it() {
    let full: Vec<(usize, &str, u8)> = (0..9).map(|i| (i, "dirt", i as u8 + 1)).collect();
    let with = |more: &[(usize, &'static str, u8)]| full.iter().copied().filter(|a| more.iter().all(|b| b.0 != a.0)).chain(more.iter().copied()).collect::<Vec<_>>();
    // Before, the slot held, then after for Java and for Bedrock with the slot held.
    type Bag<'a> = Vec<(usize, &'a str, u8)>;
    let cases: Vec<(u8, Bag, usize, (Bag, usize), (Bag, usize))> = vec![
        (1, vec![], 3, (vec![(3, "stone", 1)], 3), (vec![(0, "stone", 1)], 0)),
        (1, vec![(4, "dirt", 1), (5, "glass", 1)], 4, (vec![(4, "dirt", 1), (5, "glass", 1), (6, "stone", 1)], 6), (vec![(0, "stone", 1), (4, "dirt", 1), (5, "glass", 1)], 0)),
        (1, vec![(0, "dirt", 1), (5, "stone", 1)], 0, (vec![(0, "dirt", 1), (5, "stone", 1)], 5), (vec![(0, "dirt", 1), (5, "stone", 1)], 5)),
        (1, vec![(0, "dirt", 1), (20, "stone", 5)], 0, (vec![(0, "dirt", 1), (1, "stone", 5)], 1), (vec![(0, "dirt", 1), (1, "stone", 5)], 1)),
        (1, full.clone(), 2, (with(&[(2, "stone", 1), (9, "dirt", 3)]), 2), (with(&[(2, "stone", 1), (9, "dirt", 3)]), 2)),
        (1, with(&[(20, "stone", 5)]), 2, (with(&[(2, "stone", 5), (20, "dirt", 3)]), 2), (with(&[(2, "stone", 5), (20, "dirt", 3)]), 2)),
        (0, vec![], 0, (vec![], 0), (vec![], 0)),
        (0, vec![(0, "dirt", 1), (20, "stone", 5)], 0, (vec![(0, "dirt", 1), (1, "stone", 5)], 1), (vec![(0, "dirt", 1), (1, "stone", 5)], 1)),
        (0, vec![(6, "stone", 5)], 0, (vec![(6, "stone", 5)], 6), (vec![(6, "stone", 5)], 6)),
    ];
    let (mut s, id, _rx) = with_player("pick_where", "stone");
    for (n, (mode, before, hand, java, bedrock)) in cases.into_iter().enumerate() {
        for (edition, want) in [(Edition::Java, java), (Edition::Bedrock, bedrock)] {
            let p = s.players.get_mut(&id).unwrap();
            p.snap.edition = edition;
            p.gamemode = mode;
            for i in 0..36 {
                p.inv.set(i, ItemStack::EMPTY);
            }
            for &(i, name, count) in &before {
                p.inv.set(i, stack(name, count));
            }
            p.inv.selected = hand;
            s.handle(ToGame::PickBlock { id, x: B[0], y: B[1], z: B[2], data: false });
            let mut want = want;
            want.0.sort();
            assert_eq!(bag(&s, id), want, "case {n}, {edition:?}");
        }
    }
}

#[test]
fn blocks_without_an_item_of_their_own_give_another() {
    let mut s = sim("pick_items");
    for (block, item) in [
        ("wheat", "wheat_seeds"),
        ("melon_stem", "melon_seeds"),
        ("attached_pumpkin_stem", "pumpkin_seeds"),
        ("candle_cake", "cake"),
        ("red_candle_cake", "cake"),
        ("potted_poppy", "poppy"),
        ("flower_pot", "flower_pot"),
        ("kelp_plant", "kelp"),
        ("cave_vines", "glow_berries"),
        ("tall_seagrass", "seagrass"),
        ("bamboo_sapling", "bamboo"),
        ("big_dripleaf_stem", "big_dripleaf"),
        ("redstone_wire", "redstone"),
        ("tripwire", "string"),
        ("oak_wall_sign", "oak_sign"),
        ("wall_torch", "torch"),
        ("carrots", "carrot"),
        ("sweet_berry_bush", "sweet_berries"),
        ("cocoa", "cocoa_beans"),
        ("water", ""),
        ("fire", ""),
        ("nether_portal", ""),
        ("frosted_ice", ""),
        ("piston_head", "piston"),
        ("water_cauldron", "cauldron"),
        ("lava_cauldron", "cauldron"),
    ] {
        s.world.set_block(0, -60, 0, kind::default_state(block));
        let got = s.clone_item(B, false);
        assert_eq!(if got.is_empty() { "" } else { got.info().name }, item, "{block}");
    }
    s.command_setblock(B, "light[level=7]");
    let Some(Tag::Compound(c)) = s.clone_item(B, false).component("block_state").cloned() else { panic!() };
    assert_eq!(c.str("level"), Some("7"));
}

#[test]
fn a_chest_picked_with_its_data_is_placed_with_it() {
    let (mut s, id, _rx) = with_player("pick_data", "air");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let mut item = stack("chest", 1);
    item.set_component("custom_name", Tag::String("Loot".into()));
    item.set_component("lore", Tag::List(8, vec![Tag::String("old".into())]));
    item.set_component("container", crate::game::container::items_to_component(&[ItemStack::EMPTY, stack("diamond", 2)]).unwrap());
    let ground = [B[0], B[1] - 1, B[2]];
    let hand = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(hand, item.clone());
    s.use_item_on(id, 0, ground[0], ground[1], ground[2], 1, [0.5, 1.0, 0.5], false);
    let be = s.block_entity_data(B).unwrap();
    assert_eq!(be.get("CustomName"), Some(&Tag::String("Loot".into())));
    assert_eq!(be.list("Items").unwrap().len(), 1);
    assert!(be.compound("components").unwrap().get("minecraft:lore").is_some());
    // Without ctrl it is a plain chest; with it the same as before.
    assert_eq!(s.clone_item(B, false), stack("chest", 1));
    let got = s.clone_item(B, true);
    for c in ["custom_name", "lore", "container"] {
        assert_eq!(got.component(c), item.component(c), "{c}");
    }
    assert_eq!(got.component("block_entity_data"), None);
    // Only a creative player gets the data.
    s.players.get_mut(&id).unwrap().inv.set(hand, ItemStack::EMPTY);
    s.handle(ToGame::PickBlock { id, x: B[0], y: B[1], z: B[2], data: true });
    assert_eq!(s.players[&id].inv.held().component("container"), item.component("container"));
    // A banner gives its patterns without being asked, a spawner only its raw data.
    s.command_setblock(B, "spawner");
    s.world.set_block_entity(B[0], B[1], B[2], "mob_spawner", nbt("{SpawnRange:4s}"));
    assert!(s.clone_item(B, false).components.is_none());
    let Some(Tag::Compound(raw)) = s.clone_item(B, true).component("block_entity_data").cloned() else { panic!() };
    assert_eq!(raw.str("id"), Some("minecraft:mob_spawner"));
    assert!(raw.get("SpawnRange").is_some() && raw.get("x").is_none());
}

#[test]
fn a_head_keeps_its_owner_and_its_note() {
    let (mut s, id, mut rx) = with_player("pick_head", "note_block");
    let mut head = stack("player_head", 1);
    let profile = Tag::Compound(nbt("{name:\"Flint\"}"));
    head.set_component("profile", profile.clone());
    head.set_component("note_block_sound", Tag::String("minecraft:entity.pig.ambient".into()));
    let hand = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(hand, head.clone());
    drain(&mut rx);
    s.use_item_on(id, 0, B[0], B[1], B[2], 1, [0.5, 1.0, 0.5], true);
    let top = [B[0], B[1] + 1, B[2]];
    assert_eq!(s.block_entity_data(top).unwrap().get("profile"), Some(&profile));
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BlockEntityData { ty: "skull", data, .. } if data.get("profile") == Some(&profile))));
    // The note block below plays the head's sound.
    let note = s.bs(B);
    assert_eq!(kind::value(note, "instrument"), Some("custom_head"));
    assert!(s.note_trigger_event(note, B, 0, 0));
    let heard = drain(&mut rx).iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(&**c, crate::game::command_out::CmdEvent::Sound { id, category: 2, .. } if id == "minecraft:entity.pig.ambient")));
    assert!(heard);
    // Broken, it is the same head again.
    s.destroy_block_world(top, true, UPDATE_LIMIT);
    assert_eq!(items_on_ground(&s), [("player_head", 1)]);
    let drop = s.entities.values().find_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.clone()) } else { None }).unwrap();
    assert_eq!((drop.component("profile"), drop.component("note_block_sound")), (head.component("profile"), head.component("note_block_sound")));
    assert!(!s.note_trigger_event(note, B, 0, 0));
}

#[test]
fn mobs_and_things_are_picked_too() {
    let mut s = sim("pick_mobs");
    let (id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
    let at = [10.5, -60.0, 8.5];
    for (mob, data, item) in [
        ("cow", "{NoAI:1b}", "cow_spawn_egg"),
        ("minecart", "{}", "minecart"),
        ("spawner_minecart", "{}", "minecart"),
        ("chest_minecart", "{}", "chest_minecart"),
        ("oak_chest_boat", "{}", "oak_chest_boat"),
        ("armor_stand", "{}", "armor_stand"),
        ("end_crystal", "{}", "end_crystal"),
    ] {
        let m = s.summon_nbt(mob, at, &nbt(data)).unwrap();
        for i in 0..36 {
            s.players.get_mut(&id).unwrap().inv.set(i, ItemStack::EMPTY);
        }
        // Nothing for a survival player who has none, the item for a creative one.
        for (mode, want) in [(0, vec![]), (1, vec![(0, item, 1)])] {
            let p = s.players.get_mut(&id).unwrap();
            p.gamemode = mode;
            p.inv.selected = 0;
            s.handle(ToGame::PickEntity { id, target: m, data: false });
            assert_eq!(bag(&s, id).0, want, "{mob}");
        }
        s.mobs.list.get_mut(&m).unwrap().removed = true;
    }
    // Too far away.
    let far = s.summon_nbt("pig", [30.5, -60.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    s.handle(ToGame::PickEntity { id, target: far, data: false });
    assert!(bag(&s, id).0.iter().all(|i| i.1 != "pig_spawn_egg"));
}
