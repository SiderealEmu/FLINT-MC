//! Runes: enchantments of a plugin's own (`Content::enchantment`). They are at enchanting tables,
//! in chests and with librarians, and `/enchant` knows them (`/enchant @s runes:ember`).
//!
//! - **Ember Touch**, on tools that dig, smelts what they dig (`on_block_drops`). It does not go
//!   together with Silk Touch.
//! - **Leap**, on boots, up to III: higher jumps and softer landings. That is all attributes, so
//!   there is no code for it.
//! - **Thirst**, on swords and axes, up to III: whoever strikes a mob with one gets some health
//!   back (`on_entity_damage`).
//! - **Curse of Rust** makes things wear twice as fast (`on_item_wear`). It is a treasure of a
//!   kind: only in chests.
//! - **Echo** is for this plugin's own wand alone: it shoots once more for each level.

use flint_plugin::prelude::*;
use flint_plugin::warn;

const EMBER: &str = "runes:ember";
const THIRST: &str = "runes:thirst";
const RUST: &str = "runes:rust";
const ECHO: &str = "runes:echo";

/// What a furnace makes of an item, as many as there are of it.
fn smelted(item: &ItemStack) -> Option<ItemStack> {
    let recipe = server::recipes_using(&item.id).into_iter().find(|r| r.place == RecipePlace::Furnace)?;
    Some(ItemStack { count: item.count * recipe.makes.count, ..recipe.makes })
}

struct Runes;

impl Plugin for Runes {
    fn content() -> Content {
        let wand = CustomItem::new("wand", "Rune Wand", include_bytes!("../assets/wand.png"));
        Content::new()
            // A stick takes no enchantments of the game's, so the wand takes this plugin's alone.
            .item(wand.max_stack(1).handheld().enchanting("minecraft:stick", 15))
            .recipe(CustomRecipe::shaped("wand", &["A", "/", "/"]).key('A', "minecraft:amethyst_shard").key('/', "minecraft:stick").makes("runes:wand", 1))
            .enchantment(
                CustomEnchantment::new("ember", "Ember Touch", &["#minecraft:enchantable/mining"])
                    .cost(15, 0, 50)
                    .weight(2)
                    .anvil_cost(4)
                    .excludes(&["minecraft:silk_touch"])
                    .works_in(&[EquipmentSlot::MainHand]),
            )
            .enchantment(
                CustomEnchantment::new("leap", "Leap", &["#minecraft:enchantable/foot_armor"])
                    .levels(3)
                    .works_in(&[EquipmentSlot::Feet])
                    .attribute("minecraft:jump_strength", AttributeChange::AddShare, 0.2, 0.2)
                    .attribute("minecraft:safe_fall_distance", AttributeChange::Add, 2.0, 2.0),
            )
            .enchantment(
                CustomEnchantment::new("thirst", "Thirst", &["#minecraft:swords", "#minecraft:axes"])
                    .levels(3)
                    .at_table(&["#minecraft:swords"])
                    .works_in(&[EquipmentSlot::MainHand]),
            )
            .enchantment(
                CustomEnchantment::new("rust", "Curse of Rust", &["#minecraft:enchantable/durability"])
                    .cost(25, 0, 25)
                    .weight(1)
                    .curse()
                    .found(EnchantmentFound::LOOT),
            )
            .enchantment(CustomEnchantment::new("echo", "Echo", &["runes:wand"]).levels(4).cost(1, 8, 40))
    }

    fn enable() -> Result<Self, String> {
        Ok(Runes)
    }

    fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, _block: String, mut drops: Drops) -> DropsOutcome {
        if player.is_none_or(|p| p.enchantment(EMBER) == 0) {
            return DropsOutcome::Allow;
        }
        for item in &mut drops.items {
            if let Some(made) = smelted(item) {
                *item = made;
            }
        }
        DropsOutcome::Change(drops)
    }

    fn on_entity_damage(&mut self, _entity: Entity, _amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
        if let Some(who) = attacker.filter(|_| cause == "minecraft:player_attack").and_then(server::get_entity) {
            let level = who.enchantment(THIRST);
            if level > 0 {
                _ = server::set_health(who.id, who.health + level as f32);
            }
        }
        DamageOutcome::Allow
    }

    fn on_item_wear(&mut self, _player: Player, item: ItemStack, amount: u32, _left: u32) -> AmountOutcome {
        if item.enchantment(RUST) == 0 { AmountOutcome::Allow } else { AmountOutcome::Change(amount * 2) }
    }

    fn on_interact(&mut self, player: Player, _hand: Hand, item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        let Some(wand) = item.filter(|i| i.id == "runes:wand") else { return Outcome::Allow };
        if server::item_cooldown(player.id, &wand.id) == 0 {
            for _ in 0..=wand.enchantment(ECHO) {
                if let Err(why) = player.shoot(&Shot::new("minecraft:snowball", 1.5).spread(4.0)) {
                    warn!("the wand does not shoot: {why}");
                }
            }
            let _ = server::set_item_cooldown(player.id, &wand.id, 10);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Runes);
