//! What plugins' own items are good for where the game uses items up: a furnace's fuel, a
//! composter, a crafting grid, a meal, and lava they fall into. (What clients are told of it:
//! `plugin::traits`.)

use super::environment_tests::join;
use super::interact_tests::{block, click, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::machine::Machine;
use crate::game::recipe::recipes;
use crate::nbt::Compound;
use crate::plugin::content::{self, tests::png};
use crate::plugin::{self as pl, ItemBehaviour, ItemTraits, Leftover, Rarity, ToolKind, ToolTier};

const NONE: ItemTraits =
    ItemTraits { description: Vec::new(), rarity: Rarity::Common, burns: 0, composts: 0.0, leaves: Leftover::Nothing, leaves_eaten: None, fireproof: false };

fn item(name: &str, behaviour: ItemBehaviour, traits: ItemTraits) -> (String, pl::CustomItem) {
    let item = pl::CustomItem {
        name: name.into(),
        display_name: name.into(),
        texture: png(16, [200, 30, 60, 255]),
        max_stack: 16,
        handheld: false,
        glint: false,
        behaviour,
        repaired_by: None,
        enchanting: None,
        in_hand: None,
        traits: Some(traits),
        song: None,
    };
    ("gems".to_string(), item)
}

/// The items of a plugin `gems`, there until the guard goes.
fn gems() -> impl Drop {
    let hammer = pl::ToolSpec { kind: ToolKind::Pickaxe, tier: ToolTier::Iron, durability: Some(5), attack_damage: None, attack_speed: None, swing: None };
    let stew = pl::FoodSpec { nutrition: 4, saturation: 4.0, eat_ticks: 10, always_edible: true, drink: false, effects: Vec::new() };
    let left = |id: &str| Leftover::Item(id.into());
    let items = vec![
        item("coke", ItemBehaviour::Plain, ItemTraits { burns: 500, ..NONE }),
        item("jar", ItemBehaviour::Plain, ItemTraits { burns: 100, leaves: left("gems:glass"), ..NONE }),
        item("glass", ItemBehaviour::Plain, NONE),
        item("husk", ItemBehaviour::Plain, ItemTraits { composts: 1.0, fireproof: true, ..NONE }),
        item("mould", ItemBehaviour::Plain, ItemTraits { leaves: Leftover::Itself, ..NONE }),
        item("hammer", ItemBehaviour::Tool(hammer), ItemTraits { leaves: Leftover::Worn(2), ..NONE }),
        item("stew", ItemBehaviour::Food(stew), ItemTraits { leaves_eaten: Some("minecraft:bowl".into()), leaves: left("minecraft:bucket"), ..NONE }),
    ];
    content::tests::with_content(content::Registry::build(content::check(content::Declared { items, ..Default::default() }), 900).unwrap())
}

fn own(name: &str, count: u8) -> ItemStack {
    let c = content::get().unwrap();
    c.stack(c.item(&format!("gems:{name}")).unwrap_or_else(|| panic!("{name} was refused")), count)
}

fn vanilla(name: &str, count: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), count)
}

/// What a stack is and how worn, for a comparison.
fn told(s: &ItemStack) -> (String, u8, u16) {
    let name = content::item_id_of(s).map_or_else(|| if s.is_empty() { String::new() } else { s.info().name.to_string() }, String::from);
    (name, s.count, s.damage())
}

#[test]
fn plugin_items_burn_as_long_as_they_say() {
    let _content = gems();
    let mut lit = |what: ItemStack, block: &str| {
        let mut furnace = Machine::load(block, &mut Compound::new()).unwrap();
        let mut slots = vec![vanilla("raw_iron", 8), what, ItemStack::EMPTY];
        furnace.slot_set(0, &ItemStack::EMPTY, &slots[0].clone());
        let dropped = furnace.tick(&mut slots, pl::Say::Usual, None).drops;
        (furnace.data()[1], told(&slots[1]), dropped.iter().map(told).collect::<Vec<_>>())
    };
    let none = (String::new(), 0, 0);
    assert_eq!(lit(own("coke", 1), "furnace"), (500, none.clone(), vec![]));
    assert_eq!(lit(own("coke", 3), "blast_furnace"), (250, ("gems:coke".into(), 2, 0), vec![]), "half as long where it is twice as hot");
    // What a jar leaves stays where the last one was, and falls out while there are more.
    assert_eq!(lit(own("jar", 1), "furnace"), (100, ("gems:glass".into(), 1, 0), vec![]));
    assert_eq!(lit(own("jar", 2), "furnace"), (100, ("gems:jar".into(), 1, 0), vec![("gems:glass".into(), 1, 0)]));
    assert_eq!(lit(own("glass", 1), "furnace").0, 0, "what says nothing is no fuel");
    // So say the slots, and a hopper that asks.
    assert!(own("coke", 1).cooking_fuel(false).is_some() && own("glass", 1).cooking_fuel(false).is_none() && own("mould", 1).cooking_fuel(false).is_none());
}

#[test]
fn a_composter_takes_plugin_items() {
    let mut s = sim("plugin_compost");
    let _content = gems();
    let (id, _rx) = join(&mut s, [5.5, -60.0, 5.5]);
    let at = [4, -59, 4];
    s.set_block(4, -59, 4, st("composter", &[]), true);
    survival(&mut s, id);
    let slot = s.players[&id].inv.selected;
    let used = |s: &mut TestSim, what: ItemStack| {
        s.players.get_mut(&id).unwrap().inv.set(slot, what);
        click(s, id, at);
        (block(s, at), s.players[&id].inv.slots[slot].count)
    };
    assert_eq!(used(&mut s, own("husk", 3)), ("composter[level=1]".into(), 2));
    assert_eq!(used(&mut s, own("husk", 2)), ("composter[level=2]".into(), 1));
    assert_eq!(used(&mut s, own("glass", 3)), ("composter[level=2]".into(), 3), "nor what says nothing");
}

#[test]
fn a_crafting_grid_keeps_what_plugin_items_leave() {
    let _content = gems();
    // A crafting table of four "planks": what each of them leaves.
    items::put_in_tags(&[("planks", "gems:jar"), ("planks", "gems:mould"), ("planks", "gems:hammer")]);
    crate::game::recipe::install(Some(Default::default()));
    let mut worn = own("hammer", 1);
    worn.set_damage(2);
    let grid = [own("jar", 3), own("mould", 1), worn.clone(), vanilla("oak_planks", 1)];
    let (recipe, made) = recipes().craft(&grid, 2).expect("a crafting table");
    assert_eq!(made.info().name, "crafting_table");
    let left: Vec<_> = recipes().remaining(recipe, &grid).iter().map(told).collect();
    let none = (String::new(), 0, 0);
    assert_eq!(left, [("gems:glass".into(), 1, 0), ("gems:mould".into(), 1, 0), ("gems:hammer".into(), 1, 4), none.clone()]);
    // The hammer breaks when it has not enough left, and two of them make one as ever.
    worn.set_damage(3);
    assert!(recipes().left_of(&worn).is_none());
    let two = [worn.clone(), worn, ItemStack::EMPTY, ItemStack::EMPTY];
    let (recipe, made) = recipes().craft(&two, 2).expect("one repaired");
    assert_eq!(told(&made).0, "gems:hammer");
    assert!(recipes().remaining(recipe, &two).iter().all(ItemStack::is_empty));
    items::put_in_tags(&[]);
    crate::game::recipe::install(None);
}

#[test]
fn a_bowl_is_left_of_a_plugins_stew() {
    let mut s = sim("plugin_stew");
    let _content = gems();
    let (id, _rx) = join(&mut s, [5.5, -60.0, 5.5]);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, own("stew", 1));
    survival(&mut s, id);
    s.use_item(id, 0);
    for _ in 0..12 {
        s.run_tick();
    }
    assert_eq!(told(&s.players[&id].inv.slots[slot]), ("bowl".into(), 1, 0));
}

#[test]
fn lava_spares_what_a_plugin_says_is_fireproof() {
    let mut s = sim("plugin_fireproof");
    let _content = gems();
    let fire = |s: &ItemStack| s.resists(crate::game::DamageKind::Lava);
    assert!(fire(&own("husk", 1)) && !fire(&own("coke", 1)));
    for x in 3..6 {
        for z in 3..6 {
            s.set_block(x, -60, z, st("stone", &[]), true);
            s.set_block(x, -59, z, st(if (x, z) == (4, 4) { "lava" } else { "stone" }, &[]), true);
        }
    }
    let ids = ["husk", "coke"].map(|what| s.spawn_entity([4.5, -58.6, 4.5], [0.0; 3], Body::Item { stack: own(what, 1), pickup_delay: 40 }));
    for _ in 0..40 {
        s.tick_entities();
    }
    assert_eq!(ids.map(|id| s.entities.contains_key(&id)), [true, false]);
}
