//! Spawn eggs: what the item gives its mob (name, variants, data), babies from an egg of the
//! mob's own kind, peaceful worlds, dispensers.

use super::decor_tests::nbt;
use super::interact_tests::{give, held, with_player};
use super::*;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{self, Mob};
use crate::nbt::Tag;

const B: [i32; 3] = [0, -60, 0];

/// An egg with these components, used on the ground: the mob that comes of it.
fn hatch(s: &mut Sim, id: i32, egg: &str, components: &str) -> Option<Box<Mob>> {
    s.mobs.list.clear();
    let slot = s.players[&id].inv.selected;
    let mut stack = ItemStack::new(crate::data::items::item_id(egg).unwrap(), 1);
    for (k, v) in &nbt(components).0 {
        stack.set_component(k, v.clone());
    }
    s.players.get_mut(&id).unwrap().inv.set(slot, stack);
    let state = s.bs(B);
    s.use_spawn_egg(id, slot, B, state, 1);
    let made = s.mobs.list.keys().next().copied()?;
    s.mobs.list.remove(&made)
}

#[test]
fn an_eggs_name_and_variants_go_to_its_mob() {
    let (mut s, id, _rx) = with_player("egg_parts", "stone");
    s.command_setblock(B, "stone");
    let m = hatch(&mut s, id, "cow_spawn_egg", r#"{custom_name:"Bess","cow/variant":"minecraft:warm",custom_data:{a:1}}"#).unwrap();
    let c = mob::save::save(&m);
    assert_eq!((c.str("CustomName"), c.str("variant")), (Some("Bess"), Some("minecraft:warm")));
    assert_eq!(c.compound("data").and_then(|d| d.int("a")), Some(1));
    assert_eq!(m.pos[1], -59.0, "on top of the block");
    for (egg, components, key, want) in [
        ("sheep_spawn_egg", r#"{"sheep/color":"lime"}"#, "Color", 5),
        ("wolf_spawn_egg", r#"{"wolf/collar":"blue"}"#, "CollarColor", 11),
        ("cat_spawn_egg", r#"{"cat/collar":"blue"}"#, "CollarColor", 11),
        ("parrot_spawn_egg", r#"{"parrot/variant":"gray"}"#, "Variant", 4),
        ("llama_spawn_egg", r#"{"llama/variant":"brown"}"#, "Variant", 2),
        ("shulker_spawn_egg", r#"{"shulker/color":"black"}"#, "Color", 15),
        ("axolotl_spawn_egg", r#"{"axolotl/variant":"blue"}"#, "Variant", 4),
        ("rabbit_spawn_egg", r#"{"rabbit/variant":"evil"}"#, "RabbitType", 99),
    ] {
        let m = hatch(&mut s, id, egg, components).unwrap();
        assert_eq!(mob::save::save(&m).int(key), Some(want), "{egg} {components}");
    }
    let m = hatch(&mut s, id, "horse_spawn_egg", r#"{"horse/variant":"black"}"#).unwrap();
    assert_eq!(m.data.int(meta::HORSE_ID_TYPE_VARIANT) & 255, 4);
    assert_eq!((m.health, m.health <= 30.0), (m.max_health(), true), "a horse out of an egg is as healthy as it can be, not more");
    let m = hatch(&mut s, id, "villager_spawn_egg", r#"{"villager/variant":"minecraft:snow"}"#).unwrap();
    assert_eq!(mob::save::save(&m).compound("VillagerData").and_then(|d| d.str("type").map(String::from)).as_deref(), Some("minecraft:snow"));
}

#[test]
fn an_eggs_entity_data_is_merged_into_its_mob() {
    let (mut s, id, _rx) = with_player("egg_data", "stone");
    s.command_setblock(B, "stone");
    let m = hatch(
        &mut s,
        id,
        "zombie_spawn_egg",
        r#"{entity_data:{id:"minecraft:zombie",NoAI:1b,Tags:["x"],equipment:{head:{id:"minecraft:iron_helmet",count:1}}}}"#,
    )
    .unwrap();
    assert!(m.no_ai && m.tags.len() == 1 && m.tags.has("x") && m.equipment[mob::slot::HEAD].info().name == "iron_helmet");
    assert_eq!([m.pos[0], m.pos[2]], [0.5, 0.5]);
    // The data may name another type, and that is what comes out.
    let m = hatch(&mut s, id, "zombie_spawn_egg", r#"{entity_data:{id:"minecraft:pig",Age:-100}}"#).unwrap();
    assert_eq!((m.ty, m.baby_age), (ty::PIG, -100));
    // Also one that is no mob.
    assert!(hatch(&mut s, id, "zombie_spawn_egg", r#"{entity_data:{id:"minecraft:tnt",fuse:200s}}"#).is_none());
    assert!(s.entities.values().any(|e| matches!(e.body, Body::Tnt { .. })));
}

#[test]
fn an_egg_of_its_own_kind_gives_a_mob_a_baby() {
    let (mut s, id, _rx) = with_player("egg_baby", "stone");
    s.rules.set("spawn_mobs", 0);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    for (kind, baby) in [
        ("zombie", true),
        ("husk", true),
        ("drowned", true),
        ("zombie_villager", true),
        ("zombified_piglin", true),
        ("piglin", true),
        ("zoglin", true),
        ("cow", true),
        ("villager", true),
        ("skeleton", false),
        ("creeper", false),
        ("parrot", false),
        ("slime", false),
        ("frog", false),
        ("wandering_trader", false),
    ] {
        s.mobs.list.clear();
        let parent = s.summon_nbt(kind, [2.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
        give(&mut s, id, &format!("{kind}_spawn_egg"), 2);
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("custom_name", Tag::String("Tiny".into()));
        let egg = s.players[&id].inv.slots[slot].clone();
        assert_eq!(mob::from_item::egg_has_baby(&s.mobs.list[&parent], &egg), baby, "{kind}: the button");
        s.interact_mob(id, parent, 0);
        s.tick_mobs();
        let child = s.mobs.list.values().find(|m| m.id != parent);
        assert_eq!(child.is_some(), baby, "{kind}");
        assert_eq!(held(&s, id).1, if baby { 1 } else { 2 }, "{kind}");
        if let Some(c) = child {
            assert!(c.is_baby() && c.custom_name.is_some() && c.equipment.iter().all(|i| i.is_empty()), "{kind}");
        }
    }
    // Another kind's egg does nothing.
    s.mobs.list.clear();
    let husk = s.summon_nbt("husk", [2.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    give(&mut s, id, "zombie_spawn_egg", 1);
    s.interact_mob(id, husk, 0);
    s.tick_mobs();
    assert_eq!(s.mobs.list.len(), 1);
}

#[test]
fn eggs_make_no_monsters_in_a_peaceful_world() {
    let (mut s, id, _rx) = with_player("egg_peace", "stone");
    s.command_setblock(B, "stone");
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.s.difficulty = 0;
    assert!(hatch(&mut s, id, "zombie_spawn_egg", "{}").is_none());
    assert_eq!(held(&s, id), ("zombie_spawn_egg", 1), "the egg is kept");
    assert!(hatch(&mut s, id, "cow_spawn_egg", "{}").is_some());
    assert_eq!(held(&s, id).1, 0);
}

#[test]
fn a_dispensed_egg_brings_its_name_too() {
    let (mut s, _id, _rx) = with_player("egg_dispense", "stone");
    s.command_setblock([5, -60, 4], "air");
    let mut egg = ItemStack::new(crate::data::items::item_id("pig_spawn_egg").unwrap(), 1);
    egg.set_component("custom_name", Tag::String("Porky".into()));
    s.put_container([4, -60, 4], super::redstone_tests::st("dispenser", &[("facing", "east")]), "dispenser", 9, &[egg]);
    s.command_setblock([4, -59, 4], "redstone_block");
    for _ in 0..8 {
        s.tick_level();
    }
    let pigs: Vec<_> = s.mobs.list.values().filter(|m| m.ty == ty::PIG).collect();
    assert!(pigs.len() == 1 && pigs[0].custom_name.is_some());
}
