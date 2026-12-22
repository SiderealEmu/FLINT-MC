use super::*;
use crate::data::items::{ITEMS, item_id};

/// What the tables say of every item is what vanilla's own components say.
#[test]
fn items_do_what_their_components_say() {
    for id in 1..ITEMS.len() as u16 {
        let s = ItemStack::new(id, 1);
        let name = s.info().name;
        let of = |c: &str| super::super::item_defaults::get(id, c);
        // The same stack that says all of it itself.
        let mut own = s.clone();
        for c in ["food", "consumable", "use_remainder", "use_cooldown", "tool", "weapon", "cooking_fuel", "brewing_fuel", "enchantable", "repairable", "provides_trim_material", "equippable"] {
            if let Some(t) = of(c) {
                own.set_component(c, t.into_owned());
            }
        }
        {
            use crate::game::mob::decor::stand::{equip_sound, made_for};
            let worn = |s: &ItemStack| (made_for(s), equip_sound(s).filter(|_| made_for(s).is_some()));
            assert_eq!(worn(&s), worn(&own), "{name}");
        }
        let food = |s: &ItemStack| s.food().map(|f| (f.nutrition, f.saturation, f.always));
        assert_eq!(food(&s), food(&own), "{name}");
        assert_eq!((s.consume_ticks(), s.is_drunk(), s.use_cooldown()), (own.consume_ticks(), own.is_drunk(), own.use_cooldown()), "{name}");
        if s.consume_ticks().is_some() {
            assert_eq!(s.consume_sound(), own.consume_sound(), "{name}");
            assert_eq!(format!("{:?}", s.on_consume()), format!("{:?}", own.on_consume()), "{name}");
        }
        assert_eq!(s.use_remainder().map(|r| (r.id, r.count)), own.use_remainder().map(|r| (r.id, r.count)), "{name}");
        assert_eq!((s.tool().is_some(), s.breaks_in_creative(), s.wear_per_hit()), (own.tool().is_some(), own.breaks_in_creative(), own.wear_per_hit()), "{name}");
        if let (Some(a), Some(b)) = (s.tool(), own.tool()) {
            assert_eq!(a.damage_per_block(), b.damage_per_block(), "{name}");
            for block in ["stone", "cobweb", "oak_log", "dirt", "diamond_ore", "white_wool", "oak_leaves", "bamboo", "obsidian"] {
                let r = registry();
                let block = r.block_index(r.block(block).unwrap().default);
                assert_eq!((a.speed(block), a.correct_for_drops(block)), (b.speed(block), b.correct_for_drops(block)), "{name}");
            }
        }
        for fast in [false, true] {
            assert_eq!(s.cooking_fuel(fast), own.cooking_fuel(fast), "{name}");
        }
        assert_eq!((s.brewing_fuel(), s.enchantability()), (own.brewing_fuel(), own.enchantability()), "{name}");
        assert_eq!((s.trim_material(), s.cooldown_group()), (own.trim_material(), own.cooldown_group()), "{name}");
        for with in ["diamond", "oak_planks", "leather", "iron_ingot", "phantom_membrane", "turtle_scute"] {
            let with = ItemStack::new(item_id(with).unwrap(), 1);
            assert_eq!(s.repaired_by(&with), own.repaired_by(&with), "{name}");
        }
    }
}

#[test]
fn a_stack_can_go_without() {
    let go = |s: &mut ItemStack, name: &str| s.components.get_or_insert_with(Default::default).insert(format!("!minecraft:{name}"), Tag::Compound(Compound::new()));
    let mut s = ItemStack::new(item_id("bread").unwrap(), 1);
    assert!(s.food().is_some() && s.consume_ticks() == Some(32));
    go(&mut s, "food");
    go(&mut s, "consumable");
    assert!(s.food().is_none() && s.consume_ticks().is_none() && s.compost().is_some());
    go(&mut s, "compostable");
    assert!(s.compost().is_none());
}
