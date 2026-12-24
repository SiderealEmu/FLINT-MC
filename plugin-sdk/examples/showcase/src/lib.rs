//! A tour of the Flint plugin API. Everything here works the same for Java and Bedrock
//! players; the plugin never needs to know which edition someone plays.
//!
//! - Greets players with a message and a title, and counts joins in `joins.txt` (kept in
//!   the plugin's data folder, `plugins/showcase/`).
//! - `/hello [name]` (tab-completes online players), `/spawn`, `/kit`, `/later`,
//!   `/where`, and `/setblock-here <block>` for operators (or whoever has the permission
//!   `showcase.setblock`).
//! - Chat: "darn" is softened, and messages starting with `!` are kept private.
//! - Gold blocks cannot be broken and TNT cannot be placed.
//! - Fall damage is switched off.
//! - Glass drops itself, iron ore ingots, mobs with a name their name tag, and birches do not grow.
//! - Answers another plugin's `showcase:ping` message with a pong, and tells one that asks how
//!   many `joins` there were. `/ask <plugin>[,<plugin>...] <question> [details]` (operators) asks
//!   some itself.

use flint_plugin::prelude::*;
use flint_plugin::{color, info};
use std::collections::HashMap;

#[derive(Default)]
struct Showcase {
    /// Timer task -> the player who asked for it with /later.
    later: HashMap<u32, i32>,
    joins: u64,
}

const JOINS: &str = "/joins.txt";

impl Plugin for Showcase {
    fn enable() -> Result<Self, String> {
        Command::new("hello").description("Say hello to someone").usage("/hello [player]").register()?;
        Command::new("spawn").description("Go back to the world spawn").usage("/spawn").register()?;
        Command::new("kit").description("Get a starter kit").usage("/kit").register()?;
        Command::new("later").description("Get a message in half a second").usage("/later").register()?;
        Command::new("where").description("Show where you are").usage("/where").alias("whereami").register()?;
        // Operators of level 2 by default; the server's owner can give the permission to
        // anyone else, or take it away (`/perm`).
        Command::new("setblock-here").description("Set the block under you").usage("/setblock-here <block>").op_level(2).permission("showcase.setblock").register()?;
        Command::new("ask").description("Ask a plugin something").usage("/ask <plugin>[,<plugin>...] <question> [details]").op_level(2).register()?;
        let joins = std::fs::read_to_string(JOINS).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        info!("ready; {joins} joins so far");
        Ok(Showcase { joins, ..Default::default() })
    }

    fn disable(&mut self) {
        info!("saving before shutdown");
        let _ = std::fs::write(JOINS, self.joins.to_string());
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        self.joins += 1;
        let _ = std::fs::write(JOINS, self.joins.to_string());
        let edition = match player.edition {
            Edition::Java => "Java",
            Edition::Bedrock => "Bedrock",
        };
        player.send_message(&format!("{}Welcome, {}! {}You joined from {edition} Edition (join #{}).", color::GREEN, player.name, color::GRAY, self.joins));
        player.send_title(&format!("{}Hi {}", color::GOLD, player.name), "Have fun");
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        info!("{} left", player.name);
        Outcome::Allow
    }

    fn on_chat(&mut self, player: Player, message: String) -> ChatOutcome {
        if let Some(secret) = message.strip_prefix('!') {
            player.send_message(&format!("{}(only you can see this) {secret}", color::GRAY));
            return ChatOutcome::Cancel;
        }
        if message.contains("darn") {
            return ChatOutcome::Rewrite(message.replace("darn", "d*rn"));
        }
        ChatOutcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        match command.as_str() {
            "hello" => {
                let who = args.first().map(String::as_str).unwrap_or(sender.name());
                server::reply(&format!("{}Hello, {who}!", color::YELLOW));
            }
            "spawn" => {
                let Some(p) = sender.player() else {
                    server::reply("Only players can do that");
                    return Outcome::Allow;
                };
                p.teleport(server::spawn_location());
                server::reply("Whoosh!");
            }
            "kit" => {
                let Some(p) = sender.player() else { return Outcome::Allow };
                if let Err(e) = p.give("minecraft:diamond", 3).and_then(|_| p.give("minecraft:bread", 5)) {
                    server::reply(&format!("{}{e}", color::RED));
                }
                let diamonds: u32 = server::inventory(p.id).iter().flatten().filter(|s| s.id == "minecraft:diamond").map(|s| s.count as u32).sum();
                server::reply(&format!("You now have {diamonds} diamonds"));
            }
            "later" => {
                let Some(p) = sender.player() else { return Outcome::Allow };
                let task = server::schedule(10, 0);
                self.later.insert(task, p.id);
                server::reply("See you in half a second");
            }
            "ask" => {
                let [who, question, details @ ..] = args.as_slice() else { return Outcome::Cancel };
                for who in who.split(',') {
                    server::reply(&match server::ask(who, question, &details.join(" ")) {
                        Ok(Some(answer)) => format!("{who}: {answer}"),
                        Ok(None) => format!("{who} has no answer to that"),
                        Err(why) => format!("{}{why}", color::RED),
                    });
                }
            }
            "where" | "whereami" => match sender.player() {
                Some(p) => {
                    let b = p.block_pos();
                    let mode = match p.game_mode {
                        GameMode::Survival => "Survival",
                        GameMode::Creative => "Creative",
                        GameMode::Adventure => "Adventure",
                        GameMode::Spectator => "Spectator",
                    };
                    let under = server::get_block(b.offset(0, -1, 0));
                    server::reply(&format!("You are at {} {} {} in {mode} mode, standing on {under}", b.x, b.y, b.z));
                }
                None => server::reply(&format!("{} player(s) online", server::online_players().len())),
            },
            "setblock-here" => {
                let (Some(p), Some(block)) = (sender.player(), args.first()) else { return Outcome::Cancel };
                let below = p.block_pos().offset(0, -1, 0);
                match server::set_block(below, block) {
                    Ok(()) => server::reply(&format!("Now {}", server::get_block(below))),
                    Err(e) => server::reply(&format!("{}{e}", color::RED)),
                }
            }
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
        match command.as_str() {
            "hello" if args.len() == 1 => Some(server::online_players().into_iter().map(|p| p.name).collect()),
            "setblock-here" if args.len() == 1 => Some(vec!["minecraft:stone".into(), "minecraft:gold_block".into(), "minecraft:glass".into()]),
            _ => Some(Vec::new()),
        }
    }

    fn on_block_break(&mut self, player: Player, _pos: BlockPos, block: String) -> Outcome {
        if block == "minecraft:gold_block" {
            player.send_action_bar(&format!("{}Gold blocks are protected", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_block_place(&mut self, player: Player, _pos: BlockPos, block: String, _face: Direction) -> Outcome {
        if block.starts_with("minecraft:tnt") {
            player.send_message(&format!("{}No TNT here!", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_damage(&mut self, player: Player, amount: f32, cause: String, _attacker: Option<i32>) -> DamageOutcome {
        match cause.as_str() {
            "minecraft:fall" => {
                player.send_action_bar(&format!("{}No fall damage here ({amount} saved)", color::GREEN));
                DamageOutcome::Cancel
            }
            // Blunt cactuses.
            "minecraft:cactus" => DamageOutcome::Change(amount / 2.0),
            _ => DamageOutcome::Allow,
        }
    }

    /// No shield stops a ravager.
    fn on_shield_block(&mut self, _player: Player, _shield: ItemStack, _amount: f32, _cause: String, attacker: Option<i32>) -> Outcome {
        match attacker.and_then(server::get_entity) {
            Some(e) if e.kind == "minecraft:ravager" => Outcome::Cancel,
            _ => Outcome::Allow,
        }
    }

    /// Cod comes out of the water cooked, and twice; pufferfish get away.
    fn on_fish(&mut self, player: Player, _at: Location, item: ItemStack) -> FishOutcome {
        match item.id.as_str() {
            "minecraft:cod" => FishOutcome::Replace(ItemStack::new("minecraft:cooked_cod", 2)),
            "minecraft:pufferfish" => {
                player.send_action_bar(&format!("{}The pufferfish got away", color::YELLOW));
                FishOutcome::Cancel
            }
            _ => FishOutcome::Allow,
        }
    }

    /// Fish bite twice as fast.
    fn on_fish_wait(&mut self, _player: Player, _at: Location, ticks: u32) -> FishWaitOutcome {
        FishWaitOutcome::Change(ticks / 2)
    }

    /// Glass drops itself when a player breaks it, and iron ore ingots, with a point of experience
    /// for each. Cobwebs leave nothing.
    fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, block: String, mut drops: Drops) -> DropsOutcome {
        match block.as_str() {
            "minecraft:glass" if player.is_some() => drops.items = vec![ItemStack::new("minecraft:glass", 1)],
            "minecraft:iron_ore" => {
                for item in drops.items.iter_mut().filter(|i| i.id == "minecraft:raw_iron") {
                    item.id = "minecraft:iron_ingot".into();
                    drops.experience += item.count as u32;
                }
            }
            "minecraft:cobweb" => return DropsOutcome::Cancel,
            _ => return DropsOutcome::Allow,
        }
        DropsOutcome::Change(drops)
    }

    /// A mob with a name leaves its name tag, and nothing else.
    fn on_entity_drops(&mut self, entity: Entity, _killer: Option<i32>, _drops: Drops) -> DropsOutcome {
        match entity.name {
            Some(name) => DropsOutcome::Change(Drops { items: vec![ItemStack::new("minecraft:name_tag", 1).named(&name)], experience: 0 }),
            None => DropsOutcome::Allow,
        }
    }

    /// No birches: somebody here is allergic to them.
    fn on_tree_grow(&mut self, player: Option<Player>, _pos: BlockPos, block: String, blocks: Vec<BlockPos>) -> Outcome {
        if !block.starts_with("minecraft:birch_sapling") {
            return Outcome::Allow;
        }
        if let Some(p) = player {
            p.send_action_bar(&format!("{}Atchoo! That would have been {} blocks of birch", color::YELLOW, blocks.len()));
        }
        Outcome::Cancel
    }

    fn on_death(&mut self, player: Player, message: String) -> Outcome {
        info!("{} died: {message}", player.name);
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if let Some(id) = self.later.remove(&task) {
            server::send_message(id, &format!("{}Later!", color::AQUA));
        }
        Outcome::Allow
    }
    /// Other plugins can ask whether this one is there: a `showcase:ping` gets a pong.
    fn on_message(&mut self, from: String, topic: String, payload: String) -> Outcome {
        if topic == "showcase:ping" {
            server::broadcast(&format!("{}Pong from showcase to {from} ({payload})", color::GRAY));
            server::publish("showcase:pong", &payload);
        }
        Outcome::Allow
    }

    fn on_ask(&mut self, _from: String, question: String, _details: String) -> Reply {
        if question == "joins" { Reply::Answer(self.joins.to_string()) } else { Reply::Pass }
    }
}

flint_plugin::export!(Showcase);
