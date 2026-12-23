//! Locks: what is in a chest is its owner's, a hopper takes only what it is meant to, and a tool
//! carries the name of who made it.
//!
//! - `/lock` and `/unlock` are for the chest, barrel or machine you look at. Others may still look
//!   into it and leave something there, but not take anything out (`on_move_items`), nor do
//!   hoppers, unless they have the same owner (`on_hopper_move`).
//! - `/filter` tells the hopper you look at to take only what you hold, `/filter off` everything.
//! - Tools, weapons and armour say who made them, an anvil works for half the levels, and nobody
//!   makes TNT here (`on_prepare_result`).

use flint_plugin::color;
use flint_plugin::prelude::*;

/// What the plugin keeps on blocks.
const OWNER: &str = "owner";
const ONLY: &str = "only";
const BANNED: &str = "minecraft:tnt";
const SMITHED: [&str; 10] = ["_sword", "_spear", "_pickaxe", "_axe", "_shovel", "_hoe", "_helmet", "_chestplate", "_leggings", "_boots"];

/// The other half of a double chest.
fn other_half(pos: BlockPos) -> Option<BlockPos> {
    let block = server::get_block(pos);
    let right = if block.contains("type=right") {
        1
    } else if block.contains("type=left") {
        -1
    } else {
        return None;
    };
    // Left and right are as the chest sees them, looking out of its front.
    let (x, z) =
        ["facing=north", "facing=south", "facing=west", "facing=east"].iter().position(|f| block.contains(f)).map(|i| [(-1, 0), (1, 0), (0, 1), (0, -1)][i])?;
    Some(pos.offset(x * right, 0, z * right))
}

/// The UUID and the name of who locked this.
fn owner(pos: BlockPos) -> Option<(String, String)> {
    let of = |pos| server::get_data(DataHolder::Block(pos), OWNER);
    let (uuid, name) = of(pos).or_else(|| of(other_half(pos)?))?.split_once(' ').map(|(u, n)| (u.to_string(), n.to_string()))?;
    Some((uuid, name))
}

/// Whose it is, if they are kept from it.
fn closed_to(player: &Player, pos: BlockPos) -> Option<String> {
    owner(pos).filter(|(uuid, _)| *uuid != player.uuid).map(|(_, name)| name)
}

fn lock(player: &Player, on: bool) -> Result<String, String> {
    let pos = player.target_block(6.0).map(|b| b.pos).filter(|p| server::container(*p).is_some()).ok_or("Look at a chest or a machine.")?;
    if let Some(name) = closed_to(player, pos) {
        return Err(format!("That belongs to {name}."));
    }
    let mine = format!("{} {}", player.uuid, player.name);
    for pos in [Some(pos), other_half(pos)].into_iter().flatten() {
        server::set_data(DataHolder::Block(pos), OWNER, on.then_some(mine.as_str()))?;
    }
    Ok(if on { "Only you take things out of it now." } else { "It is anybody's again." }.into())
}

fn filter(player: &Player, off: bool) -> Result<String, String> {
    let hopper = player.target_block(6.0).filter(|b| b.block.starts_with("minecraft:hopper")).ok_or("Look at a hopper.")?.pos;
    if let Some(name) = closed_to(player, hopper) {
        return Err(format!("That belongs to {name}."));
    }
    let only = if off { None } else { Some(player.held_item.as_ref().ok_or("Hold what it is to take.")?.id.clone()) };
    server::set_data(DataHolder::Block(hopper), ONLY, only.as_deref())?;
    Ok(only.map_or("It takes everything.".into(), |id| format!("It takes only {id}.")))
}

struct Locks;

impl Plugin for Locks {
    fn enable() -> Result<Self, String> {
        Command::new("lock").description("Lock the chest you look at").register()?;
        Command::new("unlock").description("Unlock the chest you look at").register()?;
        Command::new("filter").usage("[off]").description("Have the hopper you look at take only what you hold").register()?;
        Ok(Locks)
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let done = sender.player().ok_or("Only players can do that.".to_string()).and_then(|p| match command.as_str() {
            "filter" => filter(p, args.first().is_some_and(|a| a == "off")),
            c => lock(p, c == "lock"),
        });
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_move_items(
        &mut self,
        player: Player,
        _screen: String,
        block: Option<BlockPos>,
        _entity: Option<i32>,
        changes: Vec<SlotChange>,
        _dropped: Vec<ItemStack>,
    ) -> Outcome {
        let name = block.filter(|_| changes.iter().any(SlotChange::takes_out)).and_then(|b| closed_to(&player, b));
        if let Some(name) = &name {
            player.send_action_bar(&format!("{}This is {name}'s. You may leave something, not take it.", color::GOLD));
        }
        Outcome::allow_if(name.is_none())
    }

    fn on_block_break(&mut self, player: Player, pos: BlockPos, _block: String) -> Outcome {
        Outcome::allow_if(closed_to(&player, pos).is_none())
    }

    fn on_hopper_move(&mut self, from: DataHolder, to: DataHolder, item: ItemStack) -> Outcome {
        let whose = |place: DataHolder| if let DataHolder::Block(pos) = place { owner(pos) } else { None };
        let meant = !matches!(to, DataHolder::Block(_)) || server::get_data(to, ONLY).is_none_or(|only| only == item.id);
        Outcome::allow_if(meant && whose(from).is_none_or(|by| whose(to).is_some_and(|to| to == by)))
    }

    fn on_prepare_result(&mut self, player: Player, screen: String, _block: Option<BlockPos>, _inputs: Vec<Option<ItemStack>>, made: Made) -> MadeOutcome {
        let Made { mut item, levels } = made;
        if item.id == BANNED {
            return MadeOutcome::Cancel;
        }
        if screen == "minecraft:anvil" {
            return MadeOutcome::Change(Made::new(item).for_levels(levels.div_ceil(2)));
        }
        if SMITHED.iter().any(|end| item.id.ends_with(end)) && !item.lore.iter().any(|l| l.contains("Made by")) {
            item.lore.push(format!("{}Made by {}", color::GRAY, player.name));
            return MadeOutcome::Change(Made::new(item));
        }
        MadeOutcome::Allow
    }
}

flint_plugin::export!(Locks);
