//! The interact button of Bedrock touch screens (sim/touch.rs): the texts are the ones
//! Mojang's server sends for the same things (the `touch` script of tools/bedrock_diff).

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;

fn hold(s: &mut Sim, id: i32, item: &str) {
    let stack = if item.is_empty() { ItemStack::EMPTY } else { ItemStack::new(crate::data::items::item_id(item).unwrap(), 1) };
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.slots[slot] = stack;
}

fn texts(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<std::borrow::Cow<'static, str>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::InteractText { text } = &*e {
            out.push(text.clone());
        }
    }
    out
}

#[test]
fn the_button_names_what_a_tap_would_do() {
    let mut t = sim("touch_texts");
    let s = &mut *t;
    let (id, mut rx) = join(s, [8.5, -60.0, 8.5]);
    let at = [10.5, -60.0, 8.5];
    let cases: &[(&str, &str, &str, &str)] = &[
        ("oak_boat", "{}", "", "action.interact.ride.boat"),
        ("oak_chest_boat", "{}", "", "action.interact.ride.boat"),
        ("minecart", "{}", "", "action.interact.ride.minecart"),
        ("chest_minecart", "{}", "", "action.interact.opencontainer"),
        ("hopper_minecart", "{}", "", "action.interact.opencontainer"),
        ("cushion", "{}", "", "action.interact.ride.cushion"),
        ("pig", "{NoAI:1b}", "lead", "action.interact.leash"),
        ("pig", "{NoAI:1b}", "", ""),
        ("pig", "{NoAI:1b}", "saddle", "action.interact.saddle"),
        ("pig", "{NoAI:1b}", "carrot", "action.interact.feed"),
        ("cow", "{NoAI:1b}", "bucket", "action.interact.milk"),
        ("cow", "{NoAI:1b}", "wheat", "action.interact.feed"),
        ("cow", "{NoAI:1b,Age:-24000}", "bucket", ""),
        ("sheep", "{NoAI:1b}", "shears", "action.interact.shear"),
        ("sheep", "{NoAI:1b,Sheared:1b}", "shears", ""),
        ("sheep", "{NoAI:1b}", "red_dye", "action.interact.dye"),
        ("sheep", "{NoAI:1b}", "white_dye", ""),
        ("sheep", "{NoAI:1b,Sheared:1b}", "red_dye", ""),
        ("bogged", "{NoAI:1b}", "shears", "action.interact.shear"),
        ("bogged", "{NoAI:1b,sheared:1b}", "shears", ""),
        ("creeper", "{NoAI:1b}", "flint_and_steel", "action.interact.creeper"),
        ("creeper", "{NoAI:1b,ignited:1b}", "flint_and_steel", ""),
        ("piglin", "{NoAI:1b}", "gold_ingot", "action.interact.barter"),
        ("piglin", "{NoAI:1b,IsBaby:1b}", "gold_ingot", ""),
        ("zombie_villager", "{NoAI:1b}", "golden_apple", ""),
        ("zombie_villager", "{NoAI:1b,active_effects:[{id:\"weakness\",duration:200}]}", "golden_apple", "action.interact.cure"),
        ("cat", "{NoAI:1b}", "cod", "action.interact.tame"),
        ("ocelot", "{NoAI:1b}", "cod", "action.interact.feed"),
        ("cow", "{NoAI:1b}", "cow_spawn_egg", "action.interact.spawn_egg_baby"),
        ("zombie", "{NoAI:1b}", "zombie_spawn_egg", "action.interact.spawn_egg_baby"),
        ("creeper", "{NoAI:1b}", "creeper_spawn_egg", ""),
        ("villager", "{NoAI:1b}", "", "action.interact.trade"),
        ("wandering_trader", "{NoAI:1b}", "", "action.interact.trade"),
        ("wolf", "{NoAI:1b}", "bone", "action.interact.tame"),
        ("parrot", "{NoAI:1b}", "wheat_seeds", "action.interact.tame"),
        ("armor_stand", "{}", "iron_helmet", "action.interact.armorstand.equip"),
        ("armor_stand", "{}", "", ""),
        ("armor_stand", "{Marker:1b}", "iron_helmet", ""),
        ("pig", "{NoAI:1b}", "name_tag", ""),
        ("zombie", "{NoAI:1b}", "", ""),
        ("iron_golem", "{NoAI:1b,Health:50f}", "iron_ingot", "action.interact.repair"),
        ("iron_golem", "{NoAI:1b}", "iron_ingot", ""),
        ("snow_golem", "{NoAI:1b}", "shears", "action.interact.shear"),
        ("snow_golem", "{NoAI:1b,Pumpkin:0b}", "shears", ""),
        ("sulfur_cube", "{Size:1,NoAI:1b}", "oak_planks", "action.interact.give_sulfur_cube"),
        ("sulfur_cube", "{Size:1,NoAI:1b}", "stick", ""),
        ("sulfur_cube", "{Size:1,NoAI:1b}", "shears", ""),
        ("sulfur_cube", "{Size:1,NoAI:1b,equipment:{body:{id:\"minecraft:tnt\",count:1}}}", "shears", "action.interact.take_sulfur_cube"),
        ("sulfur_cube", "{Size:1,NoAI:1b,equipment:{body:{id:\"minecraft:tnt\",count:1}}}", "tnt", ""),
        ("sulfur_cube", "{Size:0,NoAI:1b,Age:-24000}", "slime_ball", "action.interact.feed"),
        ("sulfur_cube", "{Size:0,NoAI:1b,Age:-24000}", "oak_planks", ""),
    ];
    for &(kind, data, item, want) in cases {
        hold(s, id, item);
        let target = s.summon_nbt(kind, at, &nbt(data)).unwrap();
        s.touch_look(id, target);
        assert_eq!(s.players[&id].touch.text, want, "{kind} {data} holding {item:?}");
        s.touch_look(id, 0);
        assert_eq!(s.players[&id].touch.text, "");
        s.mobs.list.get_mut(&target).unwrap().removed = true;
        s.mobs.list.remove(&target);
    }
    // Each change is sent once; a look at nothing clears a shown button.
    let sent = texts(&mut rx);
    assert_eq!(sent.iter().filter(|t| t.is_empty()).count(), sent.iter().filter(|t| !t.is_empty()).count());
}

#[test]
fn the_button_follows_what_the_player_holds() {
    let mut t = sim("touch_follows");
    let s = &mut *t;
    let (id, mut rx) = join(s, [8.5, -60.0, 8.5]);
    let pig = s.summon_nbt("pig", [10.5, -60.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    s.touch_look(id, pig);
    assert_eq!(texts(&mut rx), Vec::<&str>::new(), "an empty hand does nothing to a pig");
    hold(s, id, "lead");
    for _ in 0..4 {
        s.tick += 1;
        s.tick_touch();
    }
    assert_eq!(texts(&mut rx), vec!["action.interact.leash"]);
    // Once on the player's lead, the same tap takes it off.
    s.interact_mob(id, pig, 0);
    for _ in 0..4 {
        s.tick += 1;
        s.tick_touch();
    }
    assert_eq!(texts(&mut rx), vec!["action.interact.unleash"]);
    // A sneaking player gets off nothing and boards nothing.
    let boat = s.summon_nbt("oak_boat", [6.5, -60.0, 8.5], &nbt("{}")).unwrap();
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    s.touch_look(id, boat);
    assert_eq!(s.players[&id].touch.text, "");
    s.players.get_mut(&id).unwrap().env.sneaking = false;
    s.touch_look(id, boat);
    assert_eq!(s.players[&id].touch.text, "action.interact.ride.boat");
}

/// What only a pet's owner is offered.
#[test]
fn the_button_offers_an_owner_the_collar_and_the_armour() {
    let mut t = sim("touch_pets");
    let s = &mut *t;
    let (id, _rx) = join(s, [8.5, -60.0, 8.5]);
    let me = s.players[&id].snap.uuid;
    let worn = r#"equipment:{body:{id:"minecraft:wolf_armor",count:1,components:{"minecraft:damage":20}}}"#;
    for (kind, data, item, own, want) in [
        ("wolf", String::new(), "blue_dye", true, "action.interact.dye"),
        ("wolf", String::new(), "blue_dye", false, ""),
        ("wolf", String::new(), "red_dye", true, ""),
        ("cat", String::new(), "blue_dye", true, "action.interact.dye"),
        ("wolf", String::new(), "wolf_armor", true, "action.interact.equipwolfarmor"),
        ("wolf", format!("{worn},"), "shears", true, "action.interact.removewolfarmor"),
        ("wolf", format!("{worn},Sitting:1b,"), "armadillo_scute", true, "action.interact.repairwolfarmor"),
        ("wolf", format!("{worn},"), "wolf_armor", true, ""),
    ] {
        hold(s, id, item);
        let target = s.summon_nbt(kind, [10.5, -60.0, 8.5], &nbt(&format!("{{{data}NoAI:1b}}"))).unwrap();
        let m = s.mobs.list.get_mut(&target).unwrap();
        crate::game::mob::kinds::tame::tame(m, if own { me } else { uuid::Uuid::from_u128(5) });
        s.touch_look(id, target);
        assert_eq!(s.players[&id].touch.text, want, "{kind} {data} holding {item:?}, own {own}");
        s.touch_look(id, 0);
        s.mobs.list.remove(&target);
    }
}

/// With `[combat] bedrock_offhand = "java"`: what the off hand would do, where the main hand does nothing.
#[test]
fn the_button_asks_the_off_hand_too() {
    let mut t = sim("touch_offhand");
    let s = &mut *t;
    let (id, _rx) = join(s, [8.5, -60.0, 8.5]);
    let cow = s.summon_nbt("cow", [10.5, -60.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    s.players.get_mut(&id).unwrap().inv.slots[inventory::OFFHAND] = ItemStack::new(crate::data::items::item_id("wheat").unwrap(), 2);
    assert_eq!(s.interact_text(id, cow), "");
    s.s.combat.any_offhand = true;
    assert_eq!(s.interact_text(id, cow), "action.interact.feed");
    hold(s, id, "bucket");
    assert_eq!(s.interact_text(id, cow), "action.interact.milk");
}
