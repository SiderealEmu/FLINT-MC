//! Every player finds loot of their own in the chests of the world.
//!
//! Whoever comes to a dungeon second finds an empty chest. With this plugin a chest that came with
//! loot shows each player what they find in it, and keeps what they leave there: nobody comes too
//! late. Chests that players put down themselves are as ever, and so are carts with chests.
//!
//! - The game writes on such a chest which loot table it is to be filled from, until somebody looks
//!   into it. The plugin reads that, keeps the chest shut (`on_open_container`), rolls the table for
//!   the player and shows them a menu of their own (`ItemMenu::stash`) in its place.
//! - Who breaks such a chest, or puts a hopper under it, would get its loot for everybody: they get
//!   none of it (`on_loot`).
//! - `/treasure forget` has all chests be new to everybody (operators).

use flint_plugin::prelude::*;
use flint_plugin::{permission, stash};

/// The slots of a chest.
const SLOTS: u32 = 27;

struct Treasure;

/// The loot table a chest is still to be filled from.
fn table(pos: BlockPos) -> Option<String> {
    let data = server::block_data(pos)?;
    let (_, rest) = data.split_once("LootTable:")?;
    let quote = rest.chars().next()?;
    rest[1..].split(quote).next().map(str::to_string)
}

/// What a player's own chest is kept under: 64 letters, digits, `_` and `-` at the most.
fn own(pos: BlockPos, player: &Player) -> String {
    let dimension = match pos.dimension {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::TheEnd => 2,
        Dimension::Other(n) => 3 + n,
    };
    format!("{dimension}_{}_{}_{}_{}", pos.x, pos.y, pos.z, player.uuid.replace('-', ""))
}

/// Fills a player's own chest the first time they look into it.
fn fill(name: &str, table: &str, pos: BlockPos, player: &Player) -> Result<(), String> {
    if stash::names().iter().any(|n| n == name) {
        return Ok(());
    }
    // Here and there in the chest, as the game does it.
    let mut dice = Dice::at(server::current_tick() as i64, pos.x, pos.z, pos.y as u32);
    let mut free: Vec<u32> = (0..SLOTS).collect();
    for item in server::roll_loot(table, pos.center(), Some(player.id), 0.0)? {
        if free.is_empty() {
            break;
        }
        stash::set(name, free.swap_remove(dice.below(free.len() as u32) as usize), Some(&item))?;
    }
    Ok(())
}

impl Plugin for Treasure {
    fn enable() -> Result<Self, String> {
        permission::declare("treasure.forget", "Have all chests be new to everybody", 2)?;
        Command::new("treasure").description("Chests with loot for everybody").usage("/treasure forget").permission("treasure.forget").register()?;
        Ok(Treasure)
    }

    fn on_command(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        if args != ["forget"] {
            return Outcome::Cancel;
        }
        let names = stash::names();
        for name in &names {
            if let Err(why) = stash::remove(name) {
                server::reply(&format!("§c{why}"));
            }
        }
        server::reply(&format!("§e{} chests are new again.", names.len()));
        Outcome::Allow
    }

    fn on_open_container(&mut self, player: Player, _screen: String, block: Option<BlockPos>, _entity: Option<i32>) -> Outcome {
        let Some((pos, table)) = block.and_then(|pos| Some((pos, table(pos)?))) else { return Outcome::Allow };
        let name = own(pos, &player);
        let shown =
            fill(&name, &table, pos, &player).and_then(|()| Ok(player.show_menu(&ItemMenu::new("Treasure", (SLOTS / 9) as u8).open(0..SLOTS).stash(&name))?));
        match shown {
            Ok(_) => {
                _ = server::play_sound("minecraft:block.chest.open", pos.center(), 0.5, 1.0, None);
                Outcome::Cancel
            }
            Err(why) => {
                flint_plugin::warn!("a chest at {} {} {} is as ever: {why}", pos.x, pos.y, pos.z);
                Outcome::Allow
            }
        }
    }

    fn on_loot(&mut self, _table: String, _at: Location, player: Option<Player>, _items: Vec<ItemStack>) -> LootOutcome {
        if player.is_none() { LootOutcome::Cancel } else { LootOutcome::Allow }
    }
}

flint_plugin::export!(Treasure);
