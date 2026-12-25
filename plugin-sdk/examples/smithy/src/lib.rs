//! Smithy: a say in what the game does by itself.
//!
//! - A blast furnace makes two ingots of a raw one, a campfire leaves a piece of charcoal beside
//!   the food, a brewing stand signs its potions, and a crafter makes no TNT (`on_prepare_make`).
//! - An enchanting table takes sticks (`on_prepare_enchant`).
//! - Nothing anybody holds or wears breaks: its last bit stays (`on_item_wear`).
//! - Villagers stay what they are, whatever strikes them (`on_transform`), and diamonds lie where
//!   they were dropped until somebody comes (`on_item_despawn`).
//! - Fuel lasts twice as long in a blast furnace (`on_fuel`), experience mends twice as much
//!   (`on_mend`), and piglins give ingots of iron where they would give nuggets (`on_barter`).
//! - `/beyond` says where the nether portal you look at leads (`BlockPos::portal_exit`).

use flint_plugin::color;
use flint_plugin::prelude::*;

fn beyond(player: &Player) -> Result<String, String> {
    let portal = player.target_block(8.0).map(|b| b.pos).ok_or("Look at a portal.")?;
    Ok(match portal.portal_exit()? {
        Some(p) => format!("It leads to {} {} {}.", p.x, p.y, p.z),
        None => "There is no portal on the other side yet.".into(),
    })
}

struct Smithy;

impl Plugin for Smithy {
    fn enable() -> Result<Self, String> {
        Command::new("beyond").description("Where the nether portal you look at leads").register()?;
        Ok(Smithy)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        match sender.player().ok_or("Only players can do that.".to_string()).and_then(beyond) {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_prepare_make(&mut self, _pos: BlockPos, block: String, _used: Vec<ItemStack>, mut made: Vec<ItemStack>) -> MachineOutcome {
        match block.split('[').next().unwrap_or_default() {
            "minecraft:blast_furnace" => made.iter_mut().filter(|i| i.id.ends_with("_ingot")).for_each(|i| i.count *= 2),
            "minecraft:campfire" => made.push(ItemStack::new("minecraft:charcoal", 1)),
            "minecraft:brewing_stand" => made.iter_mut().for_each(|i| i.lore = vec![format!("{}Brewed at the smithy", color::GRAY)]),
            "minecraft:crafter" if made.iter().any(|i| i.id == "minecraft:tnt") => return MachineOutcome::Cancel,
            _ => return MachineOutcome::Allow,
        }
        MachineOutcome::Change(made)
    }

    fn on_prepare_enchant(&mut self, _player: Player, _pos: Option<BlockPos>, item: ItemStack, bookshelves: u32, _offers: Vec<EnchantOffer>) -> EnchantOutcome {
        if item.id != "minecraft:stick" || !item.enchantments.is_empty() {
            return EnchantOutcome::Allow;
        }
        // The last one only with enough books to read up on it.
        let last = if bookshelves < 15 { EnchantOffer::nothing() } else { EnchantOffer::new(30, [("minecraft:knockback", 5), ("minecraft:fire_aspect", 1)]) };
        EnchantOutcome::Change(vec![EnchantOffer::new(1, [("minecraft:knockback", 1)]), EnchantOffer::new(5, [("minecraft:knockback", 3)]), last])
    }

    fn on_item_wear(&mut self, player: Player, item: ItemStack, amount: u32, left: u32) -> AmountOutcome {
        if amount < left {
            return AmountOutcome::Allow;
        }
        let name = item.name.unwrap_or_else(|| item.id.replace("minecraft:", "").replace('_', " "));
        player.send_action_bar(&format!("{}Your {name} needs mending.", color::GOLD));
        AmountOutcome::Change(left.saturating_sub(1))
    }

    fn on_fuel(&mut self, _pos: BlockPos, block: String, _fuel: ItemStack, lasts: u32) -> AmountOutcome {
        if block.starts_with("minecraft:blast_furnace") { AmountOutcome::Change(lasts * 2) } else { AmountOutcome::Allow }
    }

    fn on_mend(&mut self, _player: Player, _item: ItemStack, points: u32) -> AmountOutcome {
        AmountOutcome::Change(points * 2)
    }

    fn on_barter(&mut self, _piglin: Entity, _player: Option<Player>, _paid: ItemStack, mut items: Vec<ItemStack>) -> LootOutcome {
        let nuggets = items.iter_mut().filter(|i| i.id == "minecraft:iron_nugget");
        nuggets.for_each(|i| *i = ItemStack::new("minecraft:iron_ingot", i.count.div_ceil(9)));
        LootOutcome::Change(items)
    }

    fn on_transform(&mut self, mob: Entity, _into: String) -> Outcome {
        Outcome::allow_if(mob.kind != "minecraft:villager")
    }

    fn on_item_despawn(&mut self, item: Entity) -> Outcome {
        Outcome::allow_if(item.item.is_none_or(|i| i.id != "minecraft:diamond"))
    }
}

flint_plugin::export!(Smithy);
