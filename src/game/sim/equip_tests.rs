//! Armour put on from the hand (equip.rs).

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, give, held, sounds, survival};
use super::redstone_tests::{TestSim, sim, stack};
use super::*;

fn player(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.player_event_tick(id);
    drain(&mut rx);
    (s, id, rx)
}

fn worn(s: &Sim, id: i32, slot: usize) -> &'static str {
    s.players[&id].inv.slots[slot].info().name
}

/// Use the held item; the Java and Bedrock sounds that follow.
fn wear(s: &mut Sim, id: i32, rx: &mut Rx) -> (Vec<&'static str>, Vec<&'static str>) {
    s.use_item(id, 0);
    s.player_event_tick(id);
    let evs = drain(rx);
    let bedrock = evs.iter().filter_map(|e| if let Event::PlayerSound { name, .. } = &**e { Some(*name) } else { None }).collect();
    (sounds(&evs), bedrock)
}

/// The dead still wear what a command gives them, until the body is gone.
#[test]
fn armour_on_the_dead_is_heard() {
    let (mut s, id, mut rx) = player("equip_dead");
    s.s.keep_inventory = true;
    s.hurt(id, 1000.0, DamageKind::Generic, None, 0.0);
    assert!(s.players[&id].dead);
    s.player_event_tick(id);
    drain(&mut rx);
    s.players.get_mut(&id).unwrap().inv.set(inventory::CHEST, stack("elytra", 1));
    s.player_event_tick(id);
    assert_eq!(sounds(&drain(&mut rx)), ["item.armor.equip_elytra"]);
}

#[test]
fn armour_goes_on_from_the_hand_and_swaps() {
    let (mut s, id, mut rx) = player("equip_swap");
    give(&mut s, id, "iron_helmet", 1);
    assert_eq!(wear(&mut s, id, &mut rx), (vec!["item.armor.equip_iron"], vec!["armor.equip_iron"]));
    assert_eq!((worn(&s, id, inventory::HEAD), held(&s, id).1), ("iron_helmet", 0));
    give(&mut s, id, "turtle_helmet", 1);
    assert_eq!(wear(&mut s, id, &mut rx), (vec!["item.armor.equip_turtle"], vec!["armor.equip_leather"]));
    assert_eq!((worn(&s, id, inventory::HEAD), held(&s, id).0), ("turtle_helmet", "iron_helmet"));
    give(&mut s, id, "elytra", 1);
    assert_eq!(wear(&mut s, id, &mut rx).0, ["item.armor.equip_elytra"]);
    // The very same piece: nothing happens. One with wear on it changes places, and is heard.
    give(&mut s, id, "elytra", 1);
    assert!(wear(&mut s, id, &mut rx).0.is_empty());
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_damage(5);
    assert_eq!(wear(&mut s, id, &mut rx).0, ["item.armor.equip_elytra"]);
    assert_eq!(s.players[&id].inv.slots[inventory::CHEST].damage(), 5);
}

#[test]
fn pumpkins_heads_and_cursed_pieces_stay() {
    let (mut s, id, mut rx) = player("equip_not");
    for item in ["carved_pumpkin", "creeper_head", "skeleton_skull", "shield", "saddle", "wolf_armor"] {
        give(&mut s, id, item, 1);
        wear(&mut s, id, &mut rx);
        assert_eq!(held(&s, id), (item, 1));
        s.players.get_mut(&id).unwrap().using = None;
    }
    let mut cursed = ItemStack::new(items::item_id("iron_boots").unwrap(), 1);
    let mut curse = crate::nbt::Compound::new();
    curse.insert("minecraft:binding_curse", crate::nbt::Tag::Int(1));
    cursed.set_component("enchantments", crate::nbt::Tag::Compound(curse));
    s.players.get_mut(&id).unwrap().inv.set(inventory::FEET, cursed);
    give(&mut s, id, "golden_boots", 1);
    wear(&mut s, id, &mut rx);
    assert_eq!(worn(&s, id, inventory::FEET), "iron_boots");
    // Creative players change it all the same, and keep what they hold when the slot was free.
    s.players.get_mut(&id).unwrap().gamemode = 1;
    wear(&mut s, id, &mut rx);
    assert_eq!((worn(&s, id, inventory::FEET), held(&s, id)), ("golden_boots", ("iron_boots", 1)));
    give(&mut s, id, "iron_leggings", 1);
    wear(&mut s, id, &mut rx);
    assert_eq!((worn(&s, id, inventory::LEGS), held(&s, id)), ("iron_leggings", ("iron_leggings", 1)));
}

#[test]
fn a_shield_put_in_the_other_hand_is_heard_on_java() {
    let (mut s, id, mut rx) = player("equip_shield");
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, ItemStack::new(items::item_id("shield").unwrap(), 1));
    s.player_event_tick(id);
    assert_eq!(sounds(&drain(&mut rx)), ["item.armor.equip_generic"]);
}
