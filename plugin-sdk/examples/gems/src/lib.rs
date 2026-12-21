//! Items of a plugin's own: a ruby and a magic wand.
//!
//! The plugin says what its items are once, in `content`: a name and a picture each.
//! Flint does the rest for both editions: it builds a resource pack for Java and one for
//! Bedrock, sends them to players as they join, and shows each client the item in its
//! own way. Players install nothing.
//!
//! In the game the items are ordinary: they stack, drop, sit in chests and survive
//! restarts. What they *do* is up to the plugin, through the usual events:
//!
//! - redstone ore drops a ruby when a player breaks it;
//! - using the wand spends a ruby for ten seconds of speed and high jumps;
//! - `/gems` hands out a wand and some rubies (operators), `/gems count` counts rubies.

use flint_plugin::prelude::*;
use std::collections::HashMap;

const RUBY: &str = "gems:ruby";
const WAND: &str = "gems:wand";

#[derive(Default)]
struct Gems {
    /// The tick each player last used the wand: one click can arrive as two events
    /// (the block that was clicked, then the item), and it should count once.
    last_use: HashMap<i32, u64>,
}

fn rubies(player: i32) -> u32 {
    server::inventory(player).iter().flatten().filter(|s| s.id == RUBY).map(|s| s.count as u32).sum()
}

impl Plugin for Gems {
    fn content() -> Content {
        Content::new()
            .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
            .item(CustomItem::new("wand", "Magic Wand", include_bytes!("../assets/wand.png")).max_stack(1).handheld().glint())
    }

    fn enable() -> Result<Self, String> {
        Command::new("gems").description("Get a magic wand and rubies, or count your rubies").usage("/gems [count]").register()?;
        Ok(Gems::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("§cOnly a player can hold gems");
            return Outcome::Allow;
        };
        match args.first().map(String::as_str) {
            Some("count") => server::reply(&format!("§dYou hold {} rubies", rubies(p.id))),
            None if p.is_op(2) => {
                let given = p.give(WAND, 1).and_then(|_| p.give(RUBY, 8));
                match given {
                    Ok(()) => server::reply("§dA magic wand and 8 rubies. Use the wand!"),
                    Err(e) => server::reply(&format!("§c{e}")),
                }
            }
            None => server::reply("§cOnly operators hand out gems. Mine redstone ore for rubies."),
            Some(_) => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        Some(if args.len() == 1 { vec!["count".to_string()] } else { Vec::new() })
    }

    /// Redstone ore holds rubies.
    fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        if player.game_mode != GameMode::Creative && (block.starts_with("minecraft:redstone_ore") || block.starts_with("minecraft:deepslate_redstone_ore")) {
            let at = Location { dimension: pos.dimension, x: pos.x as f64 + 0.5, y: pos.y as f64 + 0.5, z: pos.z as f64 + 0.5, yaw: 0.0, pitch: 0.0 };
            let _ = server::drop_item(&ItemStack::new(RUBY, 1), at);
        }
        Outcome::Allow
    }

    /// The wand turns a ruby into a burst of speed.
    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        if hand != Hand::MainHand || item.is_none_or(|i| i.id != WAND) {
            return Outcome::Allow;
        }
        let now = server::current_tick();
        if self.last_use.insert(player.id, now).is_some_and(|last| now < last + 5) {
            return Outcome::Cancel;
        }
        if server::take_item(player.id, RUBY, 1) == 0 {
            player.send_action_bar("§cThe wand needs a ruby");
            return Outcome::Cancel;
        }
        player.add_effect("minecraft:speed", 10, 1);
        player.add_effect("minecraft:jump_boost", 10, 1);
        player.play_sound("minecraft:block.amethyst_block.chime");
        let _ = server::spawn_particle("minecraft:end_rod", player.location, 20, Vec3 { x: 0.4, y: 0.8, z: 0.4 }, 0.02, None);
        player.send_action_bar(&format!("§dRubies left: {}", rubies(player.id)));
        // Nothing else happens with the click (no door opens, nothing is placed).
        Outcome::Cancel
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.last_use.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Gems);
