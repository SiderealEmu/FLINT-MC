//! What players speak and what things are called in it.

use super::environment_tests::join;
use super::plugin_languages::name_of;
use super::redstone_tests::sim;
use super::*;
use crate::plugin::content::tests::with_test_blocks;
use crate::plugin::{Host, ItemStack as Stack, Named};

#[test]
fn a_players_language_is_known_from_the_start() {
    let mut s = sim("language");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let uuid = s.players[&a].snap.uuid;
    assert_eq!(s.player_language(a), "en_us", "a client that says nothing");
    // They choose another one while they play.
    s.handle(ToGame::Speaks { uuid, language: "de_de".into() });
    assert_eq!(s.player_language(a), "de_de");
    assert!(s.tongues.is_empty());
    // Back on another connection before the old one is gone, and then as usual.
    assert_eq!(s.tongue(uuid), "de_de");
    let other = Uuid::from_u128(99);
    s.handle(ToGame::Speaks { uuid: other, language: "fr_fr".into() });
    assert_eq!((s.tongue(other).as_str(), s.tongue(other).as_str()), ("fr_fr", "en_us"), "it is kept until they are in");
    assert_eq!(s.player_language(12345), "en_us");
}

#[test]
fn everything_has_a_name() {
    let _content = with_test_blocks();
    let named = |what, id: &str| name_of(what, id).to_plain();
    for (what, id, is) in [
        (Named::Item, "minecraft:stick", "Stick"),
        (Named::Item, "stone", "Stone"),
        (Named::Block, "minecraft:oak_stairs[facing=east,half=top]", "Oak Stairs"),
        (Named::Block, "minecraft:wall_torch", "Torch"),
        (Named::Block, "minecraft:oak_wall_sign", "Oak Sign"),
        (Named::Entity, "minecraft:zombie", "Zombie"),
        (Named::Effect, "minecraft:speed", "Speed"),
        (Named::Enchantment, "minecraft:sharpness", "Sharpness"),
        (Named::Biome, "minecraft:plains", "Plains"),
        (Named::Attribute, "minecraft:max_health", "Max Health"),
        // What nobody has named.
        (Named::Biome, "gems:deep/ruby_cave", "Deep Ruby Cave"),
        (Named::Item, "gems:nothing_such", "Nothing Such"),
        (Named::Enchantment, "gems:no_such", "No Such"),
        (Named::Block, "", ""),
    ] {
        assert_eq!(named(what, id), is, "{id}");
    }
    let c = crate::plugin::content::get().unwrap();
    for b in &c.blocks {
        assert_eq!(named(Named::Block, &b.id), b.display);
    }
    for i in &c.items {
        assert_eq!(named(Named::Item, &i.id), i.display);
    }
}

#[test]
fn every_block_has_a_name_in_the_games_words() {
    let odd: Vec<&str> = crate::data::blocks::registry()
        .blocks
        .iter()
        .map(|b| b.name)
        .filter(|n| !n.contains(':'))
        .filter(|n| {
            let t = name_of(Named::Block, n);
            t.0.as_compound().is_none()
        })
        .collect();
    assert!(odd.is_empty(), "{odd:?}");
}

#[test]
fn a_stack_is_called_as_players_read_it() {
    crate::vanilla::languages::put("xx_st", &[("block.minecraft.stone", "Stein"), ("item.minecraft.potion.effect.swiftness", "Trank der Schnelligkeit")]);
    let s = sim("stack_names");
    let one = |id: &str| Stack { id: id.into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    assert_eq!(s.stack_name(&one("minecraft:stone"), "xx_st"), "Stein");
    assert_eq!(s.stack_name(&one("minecraft:dirt"), "xx_st"), "Dirt");
    let potion = Stack { components: Some(r#"{"minecraft:potion_contents":{potion:"minecraft:strong_swiftness"}}"#.into()), ..one("minecraft:potion") };
    assert_eq!((s.stack_name(&potion, "en_us").as_str(), s.stack_name(&potion, "xx_st").as_str()), ("Potion of Swiftness", "Trank der Schnelligkeit"));
    let own = Stack { name: Some("§6Mine".into()), ..one("minecraft:stone") };
    assert!(s.stack_name(&own, "xx_st").contains("§6Mine"));
}
