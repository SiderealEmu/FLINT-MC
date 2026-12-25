//! Armour put on from the hand (equip.rs).

use super::environment_tests::join;
use super::interact_tests::{Rx, drain, give, held, survival};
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

/// The players' own sounds among them, for Java.
fn sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter().filter_map(|e| if let Event::MobSound { java, source: 7, .. } = &**e { Some(*java) } else { None }).filter(|j| !j.is_empty()).collect()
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

/// What commands put on is heard each time, also the same piece with something changed about it.
#[test]
fn each_change_of_armour_by_a_command_is_heard() {
    let (mut s, id, mut rx) = player("equip_command");
    let mut worn = stack("elytra", 1);
    let mut put = |s: &mut Sim, slot: i32, item: &ItemStack| {
        assert!(s.set_entity_slot(id, slot, item.clone()));
        sounds(&drain(&mut rx))
    };
    assert_eq!(put(&mut s, 102, &worn), ["item.armor.equip_elytra"]);
    assert!(put(&mut s, 102, &worn).is_empty());
    worn.set_damage(5);
    assert_eq!(put(&mut s, 102, &worn), ["item.armor.equip_elytra"]);
    assert_eq!(put(&mut s, 99, &stack("shield", 1)), ["item.armor.equip_generic"]);
    assert_eq!(put(&mut s, 105, &made_to_wear(r#"{slot:"body",equip_sound:"minecraft:entity.cat.purr"}"#)), ["entity.cat.purr"]);
    assert_eq!(put(&mut s, 98, &made_to_wear(r#"{slot:"mainhand",equip_sound:"minecraft:entity.cat.purr"}"#)), ["entity.cat.purr"]);
    // It is not heard once more when the player has their turn.
    s.player_event_tick(id);
    assert!(put(&mut s, 102, &ItemStack::EMPTY).is_empty());
    s.players.get_mut(&id).unwrap().gamemode = 3;
    assert!(put(&mut s, 102, &worn).is_empty());
}

/// A worn helmet changes places with another of its kind on the cursor.
#[test]
fn a_piece_for_another_of_its_kind_is_heard() {
    let (mut s, id, mut rx) = player("equip_kind");
    let p = s.players.get_mut(&id).unwrap();
    let mut old = stack("iron_helmet", 1);
    old.set_damage(90);
    p.inv.set(inventory::HEAD, old);
    s.player_event_tick(id);
    drain(&mut rx);
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set_cursor(stack("iron_helmet", 1));
    let state_id = p.inv.state(0);
    s.handle(ToGame::Click { id, window: 0, state_id, slot: 5, button: 0, mode: inventory::mode::PICKUP });
    assert_eq!(s.players[&id].inv.cursor.damage(), 90);
    s.player_event_tick(id);
    assert_eq!(sounds(&drain(&mut rx)), ["item.armor.equip_iron"]);
    s.player_event_tick(id);
    assert!(sounds(&drain(&mut rx)).is_empty());
}

/// A stick that says where it is worn, and by whom.
fn made_to_wear(says: &str) -> ItemStack {
    let mut s = stack("stick", 1);
    s.set_component("equippable", crate::command::snbt::parse_str(says).ok().unwrap());
    s
}

#[test]
fn what_an_item_says_of_itself_decides_where_it_is_worn() {
    let (mut s, id, _rx) = player("equip_made");
    let sel = s.players[&id].inv.selected;
    let shift = |s: &mut Sim, i: ItemStack| {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.set(sel, i);
        let state_id = p.inv.state(0);
        s.handle(ToGame::Click { id, window: 0, state_id, slot: 36 + sel as i16, button: 0, mode: inventory::mode::QUICK_MOVE });
    };
    // One goes on, the others where they always go.
    shift(&mut s, made_to_wear(r#"{slot:"chest"}"#).with_count(3));
    let inv = &s.players[&id].inv;
    assert_eq!((inv.slots[inventory::CHEST].count, inv.slots[9].count, inv.slots[sel].count), (1, 2, 0));
    // Made for skeletons: a player neither puts it on nor moves it with a shift-click.
    let bones = made_to_wear(r##"{slot:"legs",allowed_entities:"#minecraft:skeletons"}"##);
    shift(&mut s, bones.clone());
    assert_eq!((s.players[&id].inv.slots[inventory::LEGS].count, s.players[&id].inv.slots[sel].count), (0, 1));
    s.use_item(id, 0);
    assert_eq!((s.players[&id].inv.slots[inventory::LEGS].count, s.players[&id].inv.slots[sel].count), (0, 1));
    assert!(!s.players[&id].inv.may_place(inventory::LEGS, &bones));
    // A helmet that lost its `equippable` goes nowhere.
    let mut hat = stack("iron_helmet", 1);
    hat.components.get_or_insert_with(Default::default).insert("!minecraft:equippable", crate::nbt::Tag::Compound(Default::default()));
    assert!(!s.players[&id].inv.may_place(inventory::HEAD, &hat));
}

#[test]
fn players_put_on_body_armour_made_for_them() {
    let (mut s, id, mut rx) = player("equip_body");
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, made_to_wear(r#"{slot:"body",equip_sound:"minecraft:entity.cat.purr"}"#));
    assert_eq!(wear(&mut s, id, &mut rx).0, ["entity.cat.purr"]);
    let inv = &s.players[&id].inv;
    assert_eq!((inv.at(inventory::BODY).info().name, inv.slots[sel].count), ("stick", 0));
}

/// The key for the other hand, over a slot of a screen: a shield goes there without a sound.
#[test]
fn a_shield_swapped_in_a_screen_is_not_heard() {
    let (mut s, id, mut rx) = player("equip_swap_key");
    s.players.get_mut(&id).unwrap().inv.set(9, stack("shield", 1));
    let click = |s: &mut Sim, slot, button, mode| {
        let state_id = s.players.get_mut(&id).unwrap().inv.state(0);
        s.take(ToGame::Click { id, window: 0, state_id, slot, button, mode });
        s.player_event_tick(id);
    };
    click(&mut s, 9, 40, 2);
    assert_eq!(worn(&s, id, inventory::OFFHAND), "shield");
    assert!(sounds(&drain(&mut rx)).is_empty());
    // Taken out and put back by hand it is.
    click(&mut s, 45, 0, 0);
    click(&mut s, 45, 0, 0);
    assert_eq!(sounds(&drain(&mut rx)), ["item.armor.equip_generic"]);
}

/// The key that drops the held item starts the next blow anew, even with an empty hand.
#[test]
fn dropping_nothing_costs_the_blow_its_strength() {
    let (mut s, id, _rx) = player("drop_nothing");
    s.players.get_mut(&id).unwrap().attack_ticker = 50;
    s.take(ToGame::DropHeld { id, all: false });
    assert_eq!(s.players[&id].attack_ticker, 0);
}

/// A Bedrock player's drop key drops what it says if that is there, out of any slot. If not,
/// nothing falls, and the client is told what it has, as it has taken the items out already.
#[test]
fn a_bedrock_drop_is_all_or_nothing() {
    let (mut s, id, mut rx) = player("drop_from");
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    // How many fall, and which slots the client is told of.
    let mut drop = |s: &mut Sim, what: Option<(u8, u8)>| {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.set(3, stack("oak_planks", 5));
        p.inv.set(20, stack("stone", 7));
        p.inv.take_dirty();
        s.entities.clear();
        drain(&mut rx);
        s.handle(ToGame::DropFrom { id, what });
        let falls: u32 = s.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { stack.count as u32 } else { 0 }).sum();
        let left = |i: usize| s.players[&id].inv.slots[i].count as u32;
        assert_eq!(left(3) + left(20) + falls, 12, "{what:?}");
        let told: Vec<u8> = drain(&mut rx)
            .iter()
            .filter_map(|e| if let Event::Inventory { slots, .. } = &**e { Some(slots.iter().map(|s| s.0)) } else { None })
            .flatten()
            .collect();
        (falls, told)
    };
    for (slot, n) in [(3, 1), (3, 2), (3, 5), (20, 7)] {
        assert_eq!(drop(&mut s, Some((slot, n))), (n as u32, vec![slot]));
    }
    for what in [None, Some((3, 6)), Some((3, 0)), Some((4, 1)), Some((36, 1)), Some((255, 255))] {
        let (falls, told) = drop(&mut s, what);
        assert!(falls == 0 && told.len() == inventory::SIZE, "{what:?}: {falls} fall, told of {told:?}");
    }
    // Spectators keep what they have.
    s.players.get_mut(&id).unwrap().gamemode = 3;
    assert_eq!(drop(&mut s, Some((3, 1))).0, 0);
}
