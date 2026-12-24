//! A tour of the parts of the Flint plugin API that reach into the world: entities, blocks
//! changing by themselves, explosions, items with names and enchantments, containers,
//! effects, sounds, particles, the plugin's own saved data and messages between plugins.
//! As everywhere in Flint, all of it works the same for Java and Bedrock players.
//!
//! Commands: `/sethome` and `/home` (saved across restarts), `/pet [kind]`, `/unpet`,
//! `/nearby`, `/excalibur`, `/heal`, `/zap`, `/boom`, `/fill-chest`, `/report`,
//! `/counters`, `/ping-plugins`.
//!
//! Rules it keeps:
//! - Names starting with "griefer" may not log in.
//! - Creepers never spawn; pets cannot be hurt; kills pay a bounty.
//! - TNT hurts but breaks no blocks; fire does not spread; water and lava do not flow
//!   over gold blocks.
//! - Bedrock cannot be dropped, barriers cannot be picked up, rotten flesh cannot be eaten.
//! - Only operators may become spectators.
//! - Pistons do not move emerald blocks; dispensers keep their TNT; dropped items do not
//!   go through portals.
//! - "darn" on a sign becomes "d*rn"; a book titled "secret" cannot be signed.
//! - It counts projectile hits and chunks coming and going (`/counters`).

use flint_plugin::prelude::*;
use flint_plugin::{color, info, storage};
use std::collections::HashMap;

#[derive(Default)]
struct Warden {
    /// Each player's pets (entity ids), by the player's id.
    pets: HashMap<i32, Vec<i32>>,
    /// Block changes seen, by cause.
    changes: HashMap<&'static str, u32>,
    spawns: u32,
    deaths: u32,
    /// Projectile hits, pistons that moved, and chunks that came and went.
    hits: u32,
    pistons: u32,
    chunks_in: u32,
    chunks_out: u32,
}

/// A dimension's id without vanilla's namespace: `overworld`, `mypack:moon`.
fn dimension_name(d: Dimension) -> String {
    d.id().trim_start_matches("minecraft:").to_string()
}

fn cause_name(c: BlockCause) -> &'static str {
    match c {
        BlockCause::RandomTick => "random-tick",
        BlockCause::BlockTick => "block-tick",
        BlockCause::Fluid => "fluid",
        BlockCause::Piston => "piston",
        BlockCause::Entity => "entity",
        BlockCause::Explosion => "explosion",
        BlockCause::Deed => "deed",
        BlockCause::Other => "other",
    }
}

fn is_pet(e: &Entity) -> bool {
    e.name.as_deref().is_some_and(|n| n.ends_with("'s pet"))
}

impl Warden {
    fn command(&mut self, p: &Player, command: &str, args: &[String]) -> Result<String, String> {
        Ok(match command {
            "sethome" => {
                let l = p.location;
                storage::set(&format!("home/{}", p.uuid), format!("{} {} {} {}", dimension_name(l.dimension), l.x, l.y, l.z))?;
                "Home set".into()
            }
            "home" => {
                let saved = storage::get(&format!("home/{}", p.uuid)).ok_or("You have no home yet: use /sethome")?;
                let w: Vec<&str> = saved.split(' ').collect();
                let n = |i: usize| w.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                // (By its id, which stays the same when the numbers of data packs' dimensions do not.)
                let dimension = w.first().and_then(|id| Dimension::named(id)).ok_or("Your home is in a dimension this world no longer has")?;
                let home = Location::in_dimension(dimension, n(1), n(2), n(3));
                p.teleport(home);
                // Heard by this player only, where they arrive.
                server::play_sound("minecraft:entity.enderman.teleport", home, 1.0, 1.0, Some(p.id));
                "Welcome home".into()
            }
            "pet" => {
                let kind = args.first().map(String::as_str).unwrap_or("minecraft:wolf");
                let data = format!("{{CustomName:\"{}'s pet\",PersistenceRequired:1b}}", p.name);
                let id = server::spawn_entity(kind, p.location.offset(1.5, 0.0, 0.0), Some(&data))?;
                self.pets.entry(p.id).or_default().push(id);
                let _ = server::spawn_particle("minecraft:heart", p.location.offset(1.5, 1.0, 0.0), 5, Vec3::new(0.3, 0.3, 0.3), 0.0, None);
                format!("Spawned {kind} #{id}")
            }
            "unpet" => {
                let gone = self.pets.remove(&p.id).unwrap_or_default().into_iter().filter(|&id| server::remove_entity(id)).count();
                format!("Sent {gone} pet(s) away")
            }
            "nearby" => {
                let mut kinds: Vec<String> = server::entities_near(p.location, 8.0).into_iter().filter(|e| e.id != p.id).map(|e| e.kind).collect();
                kinds.sort();
                format!("{} nearby: {}", kinds.len(), kinds.join(", "))
            }
            "excalibur" => {
                let sword = ItemStack::new("minecraft:diamond_sword", 1)
                    .named("§6Excalibur")
                    .lore("§7Forged by a plugin")
                    .enchant("minecraft:sharpness", 5)
                    .components("{\"minecraft:custom_data\":{warden:1b}}");
                p.give_stack(&sword)?;
                // Read it back out of the inventory, as the game now holds it.
                let held = server::inventory(p.id)
                    .into_iter()
                    .flatten()
                    .find(|i| i.name.as_deref().is_some_and(|n| n.contains("Excalibur")))
                    .ok_or("The sword is gone")?;
                format!(
                    "{}: sharpness {}, {} line(s) of lore, data {}",
                    held.name.as_deref().unwrap_or(""),
                    held.enchantment("minecraft:sharpness"),
                    held.lore.len(),
                    held.components.as_deref().unwrap_or("")
                )
            }
            "heal" => {
                server::set_health(p.id, p.max_health);
                server::set_food(p.id, 20);
                server::clear_effects(p.id);
                p.add_effect("minecraft:regeneration", 5, 0);
                server::give_experience(p.id, 7);
                let now = server::get_player(p.id).ok_or("gone")?;
                format!("Healed to {} with {} effect(s), level {}", now.health, server::effects(p.id).len(), now.level)
            }
            "zap" => {
                let at = p.location.offset(3.0, 0.0, 0.0);
                server::strike_lightning(at, true);
                server::spawn_particle("minecraft:flame", at, 20, Vec3::new(0.5, 0.5, 0.5), 0.02, None)?;
                "Zap!".into()
            }
            "boom" => {
                server::explode(p.location.offset(0.0, 0.0, 4.0), 3.0, false, false);
                "Boom (no blocks harmed)".into()
            }
            "fill-chest" => {
                let chest = p.block_pos().offset(0, -1, 0);
                for slot in 0..3 {
                    server::set_container_slot(chest, slot, Some(&ItemStack::new("minecraft:emerald", slot as u8 + 1)))?;
                }
                let total: u32 = server::container(chest).ok_or("That is no container")?.iter().flatten().map(|i| i.count as u32).sum();
                format!("The container under you holds {total} item(s)")
            }
            "report" => {
                let s = server::get_server_info();
                let here = p.block_pos();
                let plugins: Vec<String> = server::plugins().into_iter().map(|i| i.id).collect();
                format!(
                    "Flint {} for Java {} and Bedrock {}; time {} weather {:?} keep_inventory={}; biome {} top y={}; plugins: {}; start #{}",
                    s.version,
                    s.java_version,
                    s.bedrock_version,
                    server::time_of_day(),
                    server::get_weather(),
                    server::game_rule("keep_inventory").unwrap_or_default(),
                    server::biome(here),
                    server::highest_block(here.dimension, here.x, here.z).map_or("?".into(), |y| y.to_string()),
                    plugins.join(","),
                    storage::get("starts").unwrap_or_default(),
                )
            }
            "counters" => {
                let mut c: Vec<String> = self.changes.iter().map(|(k, v)| format!("{k}={v}")).collect();
                c.sort();
                format!(
                    "spawns={} deaths={} hits={} pistons={} chunks={}/{} changes: {}",
                    self.spawns,
                    self.deaths,
                    self.hits,
                    self.pistons,
                    self.chunks_in,
                    self.chunks_out,
                    c.join(" ")
                )
            }
            "ping-plugins" => {
                server::publish("showcase:ping", &p.name);
                "Pinged".into()
            }
            _ => return Err("?".into()),
        })
    }
}

impl Plugin for Warden {
    /// It guards things, so it is asked before the plugins that act on them.
    fn info(info: PluginInfo) -> PluginInfo {
        info.asked_first()
    }

    fn enable() -> Result<Self, String> {
        for (name, about) in [
            ("sethome", "Remember this place"),
            ("home", "Go back to your home"),
            ("pet", "Get a pet: /pet [kind]"),
            ("unpet", "Send your pets away"),
            ("nearby", "List what is around you"),
            ("excalibur", "Get a named, enchanted sword"),
            ("heal", "Full health and a little regeneration"),
            ("zap", "Lightning, just for show"),
            ("boom", "An explosion that breaks nothing"),
            ("fill-chest", "Put emeralds in the container under you"),
            ("report", "What the server and the world are like"),
            ("counters", "What the warden has seen"),
            ("ping-plugins", "Send a message to the other plugins"),
        ] {
            Command::new(name).description(about).register()?;
        }
        let starts = storage::get_as::<u32>("starts").unwrap_or(0) + 1;
        storage::set("starts", starts)?;
        info!("on watch (start #{starts})");
        Ok(Warden::default())
    }

    fn on_login(&mut self, name: String, _uuid: String, _edition: Edition, _address: Option<String>) -> LoginOutcome {
        if name.to_lowercase().starts_with("griefer") { LoginOutcome::Deny("The warden does not let griefers in".into()) } else { LoginOutcome::Allow }
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        match self.command(p, &command, &args) {
            Ok(text) => server::reply(&text),
            Err(e) => server::reply(&format!("{}{e}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_player_command(&mut self, player: Player, line: String) -> Outcome {
        if line.starts_with("me ") && line.contains("spam") {
            player.send_message(&format!("{}The warden frowns at spam", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        for id in self.pets.remove(&player.id).unwrap_or_default() {
            server::remove_entity(id);
        }
        Outcome::Allow
    }

    // ----- what players do -----

    fn on_interact_entity(&mut self, player: Player, entity: Entity, _hand: Hand) -> Outcome {
        if is_pet(&entity) {
            player.send_action_bar(&format!("{}{} is happy to see you", color::GREEN, entity.name.unwrap_or_default()));
        }
        Outcome::Allow
    }

    fn on_toggle_sneak(&mut self, player: Player, sneaking: bool) -> Outcome {
        if sneaking {
            player.send_action_bar("Sneaking");
        }
        Outcome::Allow
    }

    fn on_swap_hands(&mut self, player: Player) -> Outcome {
        player.send_message(&format!("{}Warden menu: /home /pet /heal /report", color::AQUA));
        Outcome::Cancel
    }

    fn on_drop_item(&mut self, player: Player, item: ItemStack) -> Outcome {
        if item.id == "minecraft:bedrock" {
            player.send_action_bar(&format!("{}Bedrock stays with you", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_pickup_item(&mut self, _player: Player, item: ItemStack, _entity: i32) -> Outcome {
        if item.id == "minecraft:barrier" { Outcome::Cancel } else { Outcome::Allow }
    }

    fn on_consume(&mut self, player: Player, item: ItemStack) -> Outcome {
        if item.id == "minecraft:rotten_flesh" {
            player.send_message(&format!("{}Better not eat that", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_game_mode_change(&mut self, player: Player, mode: GameMode) -> Outcome {
        if mode == GameMode::Spectator && !player.is_op(2) {
            player.send_message(&format!("{}Only operators may spectate", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_change_dimension(&mut self, player: Player, from: Dimension) -> Outcome {
        player.send_message(&format!("You went from {} to {}", dimension_name(from), dimension_name(player.dimension())));
        Outcome::Allow
    }

    fn on_sign_change(&mut self, _player: Player, _pos: BlockPos, _front: bool, lines: Vec<String>) -> SignOutcome {
        if lines.iter().any(|l| l.contains("darn")) {
            return SignOutcome::Rewrite(lines.iter().map(|l| l.replace("darn", "d*rn")).collect());
        }
        SignOutcome::Allow
    }

    fn on_book_sign(&mut self, player: Player, title: String, _pages: Vec<String>) -> Outcome {
        if title.to_lowercase().contains("secret") {
            player.send_message(&format!("{}Secrets stay unsigned", color::RED));
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    // ----- entities -----

    fn on_entity_spawn(&mut self, entity: Entity) -> Outcome {
        if entity.kind == "minecraft:creeper" {
            return Outcome::Cancel;
        }
        self.spawns += 1;
        Outcome::Allow
    }

    /// Scratches do not count (the amount is what plugins asked before this one left).
    fn on_damage(&mut self, _player: Player, amount: f32, _cause: String, _attacker: Option<i32>) -> DamageOutcome {
        if amount < 1.0 { DamageOutcome::Cancel } else { DamageOutcome::Allow }
    }

    fn on_entity_damage(&mut self, entity: Entity, amount: f32, _cause: String, attacker: Option<i32>) -> DamageOutcome {
        if is_pet(&entity) {
            if let Some(a) = attacker {
                server::send_action_bar(a, &format!("{}Pets cannot be hurt", color::RED));
            }
            return DamageOutcome::Cancel;
        }
        // Tougher golems.
        if entity.kind == "minecraft:iron_golem" {
            return DamageOutcome::Change(amount / 4.0);
        }
        DamageOutcome::Allow
    }

    fn on_entity_death(&mut self, entity: Entity, killer: Option<i32>) -> Outcome {
        self.deaths += 1;
        if let Some(k) = killer.and_then(server::get_player) {
            k.send_message(&format!("{}Bounty for the {}", color::GOLD, entity.kind.trim_start_matches("minecraft:")));
            let _ = server::drop_item(&ItemStack::new("minecraft:emerald", 1).named("§aBounty"), entity.location);
        }
        Outcome::Allow
    }

    fn on_projectile_hit(&mut self, projectile: Entity, _shooter: Option<i32>, hit: ProjectileHit) -> Outcome {
        self.hits += 1;
        let what = match hit {
            ProjectileHit::Block(b) => format!("the block at {} {} {}", b.x, b.y, b.z),
            ProjectileHit::Entity(e) => format!("a {}", e.kind.trim_start_matches("minecraft:")),
        };
        info!("{} hit {what}", projectile.kind.trim_start_matches("minecraft:"));
        Outcome::Allow
    }

    fn on_portal(&mut self, entity: Entity, to: Dimension) -> Outcome {
        if entity.kind == "minecraft:item" {
            info!("kept an item on this side of a portal");
            return Outcome::Cancel;
        }
        info!("{} goes through a portal to {}", entity.name.unwrap_or(entity.kind), dimension_name(to));
        Outcome::Allow
    }

    // ----- the world -----

    fn on_piston(&mut self, _pos: BlockPos, _direction: Direction, _extending: bool, blocks: Vec<BlockPos>) -> Outcome {
        if blocks.iter().any(|&b| server::get_block(b) == "minecraft:emerald_block") {
            return Outcome::Cancel;
        }
        self.pistons += 1;
        Outcome::Allow
    }

    fn on_dispense(&mut self, _pos: BlockPos, item: ItemStack) -> Outcome {
        if item.id == "minecraft:tnt" { Outcome::Cancel } else { Outcome::Allow }
    }

    fn on_chunk_load(&mut self, _chunk: ChunkPos, _new: bool) -> Outcome {
        self.chunks_in += 1;
        Outcome::Allow
    }

    fn on_chunk_unload(&mut self, _chunk: ChunkPos) -> Outcome {
        self.chunks_out += 1;
        Outcome::Allow
    }

    fn on_explode(&mut self, _at: Location, _power: f32, source: Option<Entity>) -> ExplodeOutcome {
        if source.is_some_and(|s| s.kind == "minecraft:tnt") { ExplodeOutcome::KeepBlocks } else { ExplodeOutcome::Allow }
    }

    fn on_block_change(&mut self, pos: BlockPos, _old: String, new: String, cause: BlockCause) -> Outcome {
        *self.changes.entry(cause_name(cause)).or_default() += 1;
        match cause {
            // Fire neither spreads nor starts by itself (flint and steel is a player's doing).
            BlockCause::RandomTick | BlockCause::BlockTick if new.starts_with("minecraft:fire") => Outcome::Cancel,
            // Liquids do not flow over gold blocks.
            BlockCause::Fluid if server::get_block(pos.offset(0, -1, 0)) == "minecraft:gold_block" => Outcome::Cancel,
            _ => Outcome::Allow,
        }
    }

    // ----- other plugins -----

    fn on_message(&mut self, from: String, topic: String, payload: String) -> Outcome {
        info!("{from} says {topic}: {payload}");
        Outcome::Allow
    }
}

flint_plugin::export!(Warden);
