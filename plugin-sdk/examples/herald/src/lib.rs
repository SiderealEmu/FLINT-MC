//! Tells whoever listens what players and their animals get up to, and stops what may not be.
//!
//! - `/herald` lists what is forbidden;
//! - `/herald listen [player]` has you (or them) told of everything, until the same again;
//! - `/herald forbid <what>` has it stopped from now on, `/herald allow <what>` lets it be
//!   again. What can be forbidden: sleeping, teleporting, hunger, containers, riding, hunting
//!   (mobs going after players), pressing (pressure plates), weather (rain and thunder), flying,
//!   gliding, effects, healing, experience, shooting, hitting (shots fly through whoever is in
//!   their way, and blocks do not mind them), emotes, mornings (a night goes on, however many
//!   sleep), homes (beds and respawn anchors), picking (the middle mouse button), scavenging (mobs
//!   picking things up), treasure (chests that came with loot are empty), splashing (potions reach
//!   nobody), beacons, blinking (mobs that are somewhere else at once), jobs and trades (villagers
//!   take up no work, and come to sell nothing), fuel (furnaces and brewing stands stay cold),
//!   bartering (piglins keep the gold), mending, learning (recipes), splitting (slimes leave no
//!   smaller ones), hatching (no chicks out of thrown eggs), rules (game rules stay as they are) and
//!   console (it runs nothing but this).
//!
//! Each event is one method: this is what a plugin that counts, rewards or forbids any of
//! them starts from.

use flint_plugin::prelude::*;
use flint_plugin::storage;

const RULES: [&str; 34] = [
    "sleeping",
    "teleporting",
    "hunger",
    "containers",
    "riding",
    "hunting",
    "pressing",
    "weather",
    "flying",
    "gliding",
    "effects",
    "healing",
    "experience",
    "shooting",
    "hitting",
    "emotes",
    "mornings",
    "homes",
    "picking",
    "scavenging",
    "treasure",
    "splashing",
    "beacons",
    "blinking",
    "jobs",
    "trades",
    "fuel",
    "bartering",
    "mending",
    "learning",
    "splitting",
    "hatching",
    "rules",
    "console",
];

struct Herald {
    forbidden: Vec<String>,
    /// Who hears of it all, by UUID.
    listeners: Vec<String>,
}

/// `minecraft:oak_boat` is an oak boat, and `gems:ruby_knight` a ruby knight.
fn plain(id: &str) -> String {
    let name = id.split('[').next().unwrap_or(id);
    name.rsplit(':').next().unwrap_or(name).replace('_', " ")
}

/// `2 iron ingot and 1 bucket`.
fn list(items: &[ItemStack]) -> String {
    items.iter().map(|i| format!("{} {}", i.count, plain(&i.id))).collect::<Vec<_>>().join(" and ")
}

/// Whoever or whatever it is, by its name.
fn who(e: &Entity) -> String {
    let kind = plain(&e.kind);
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    e.name.clone().unwrap_or_else(|| format!("{article} {kind}"))
}

fn at(pos: &BlockPos) -> String {
    format!("{} {} {}", pos.x, pos.y, pos.z)
}

impl Herald {
    fn say(&self, line: &str) {
        for uuid in &self.listeners {
            if let Some(p) = server::player_by_uuid(uuid) {
                p.send_message(&format!("§e* {line}"));
            }
        }
    }

    /// What is shot hits something all the time: the herald only hears of it, and tells of it, as
    /// long as it is forbidden.
    fn hear_of_hits(&self) -> Result<(), String> {
        server::hear("on_projectile_hit", self.forbidden.iter().any(|f| f == "hitting"))
    }

    /// The same for a number that could be another.
    fn weigh(&self, rule: &str, line: &str) -> AmountOutcome {
        if self.judge(rule, line) == Outcome::Cancel { AmountOutcome::Cancel } else { AmountOutcome::Allow }
    }

    /// Lets it happen and tells of it, or stops it if it is forbidden.
    fn judge(&self, rule: &str, line: &str) -> Outcome {
        if self.forbidden.iter().any(|f| f == rule) {
            self.say(&format!("{line}, but that is forbidden"));
            Outcome::Cancel
        } else {
            self.say(line);
            Outcome::Allow
        }
    }
}

impl Plugin for Herald {
    fn enable() -> Result<Self, String> {
        Command::new("herald").description("What may not happen here").usage("/herald [forbid <what>|allow <what>|listen [player]]").op_level(2).register()?;
        let forbidden = storage::get("forbidden").map(|f| f.split_whitespace().map(String::from).collect()).unwrap_or_default();
        let herald = Herald { forbidden, listeners: Vec::new() };
        herald.hear_of_hits()?;
        Ok(herald)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args[..] {
            [] if self.forbidden.is_empty() => server::reply("§eNothing is forbidden."),
            [] => server::reply(&format!("§eForbidden: {}.", self.forbidden.join(", "))),
            [word @ ("forbid" | "allow"), rule] if RULES.contains(&rule) => {
                self.forbidden.retain(|f| f != rule);
                if word == "forbid" {
                    self.forbidden.push(rule.into());
                }
                if let Err(e) = self.hear_of_hits() {
                    flint_plugin::warn!("{e}");
                }
                if let Err(e) = storage::set("forbidden", self.forbidden.join(" ")) {
                    server::reply(&format!("§cThat is forgotten when the server stops: {e}"));
                }
                server::reply(&format!("§e{} is {}.", rule, if word == "forbid" { "forbidden" } else { "allowed" }));
            }
            ["listen", ref name @ ..] => {
                let who = match (name, sender) {
                    ([name], _) => server::find_player(name),
                    ([], CommandSender::Player(p)) => Some(p),
                    _ => None,
                };
                let Some(p) = who else { return Outcome::Cancel };
                let heard = self.listeners.iter().any(|u| *u == p.uuid);
                if heard {
                    self.listeners.retain(|u| *u != p.uuid);
                } else {
                    self.listeners.push(p.uuid.clone());
                }
                server::reply(&format!("§e{} hears {}.", p.name, if heard { "no more" } else { "of everything now" }));
            }
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        let words: &[&str] = match args.len() {
            0 | 1 => &["allow", "forbid", "listen"],
            2 => &RULES,
            _ => &[],
        };
        Some(words.iter().map(|w| w.to_string()).collect())
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        match player.kicked() {
            Some(why) => self.say(&format!("{} was sent away: {why}", player.name)),
            None => self.say(&format!("{} went", player.name)),
        }
        Outcome::Allow
    }

    fn on_night_skip(&mut self, _dimension: Dimension, sleepers: Vec<Player>) -> Outcome {
        self.judge("mornings", &format!("{} slept until the morning", sleepers.iter().map(|p| &*p.name).collect::<Vec<_>>().join(" and ")))
    }

    fn on_set_spawn(&mut self, player: Player, pos: BlockPos) -> Outcome {
        self.judge("homes", &format!("{} is at home at {}", player.name, at(&pos)))
    }

    fn on_pick_item(&mut self, player: Player, what: Picked, data: bool) -> Outcome {
        let what = match what {
            Picked::Block(pos) => plain(&server::get_block(pos)),
            Picked::Entity(e) => who(&e),
        };
        self.judge("picking", &format!("{} picks {what}{}", player.name, if data { " and all that is in it" } else { "" }))
    }

    fn on_mob_pickup(&mut self, mob: Entity, item: ItemStack, _entity: i32) -> Outcome {
        self.judge("scavenging", &format!("{} picks up {}", who(&mob), list(&[item])))
    }

    fn on_loot(&mut self, table: String, _at: Location, player: Option<Player>, items: Vec<ItemStack>) -> LootOutcome {
        let finder = player.map_or("nobody".to_string(), |p| p.name);
        match self.judge("treasure", &format!("{finder} finds {} things of {table}", items.len())) {
            Outcome::Cancel => LootOutcome::Cancel,
            _ => LootOutcome::Allow,
        }
    }

    fn on_splash(&mut self, splash: Splash) -> SplashOutcome {
        let whom = splash.reached.iter().filter_map(|r| Some(format!("{} ({:.0}%)", who(&server::get_entity(r.target)?), r.strength * 100.0)));
        let what = if splash.cloud.is_some() { "a cloud" } else { "a potion" };
        match self.judge("splashing", &format!("{what} reaches {}", whom.collect::<Vec<_>>().join(" and "))) {
            Outcome::Cancel => SplashOutcome::Cancel,
            _ => SplashOutcome::Allow,
        }
    }

    fn on_mob_effect(&mut self, mob: Entity, effect: Effect, source: Option<i32>) -> Outcome {
        let by = source.filter(|&s| s != mob.id).and_then(server::get_entity).map(|e| format!(" from {}", who(&e))).unwrap_or_default();
        self.judge("effects", &format!("{} gets {} {}{by}", who(&mob), plain(&effect.id), effect.amplifier as u32 + 1))
    }

    fn on_beacon(&mut self, beacon: BlockPos, player: Player, effect: Effect) -> Outcome {
        self.judge("beacons", &format!("the beacon at {} gives {} {} {}", at(&beacon), player.name, plain(&effect.id), effect.amplifier as u32 + 1))
    }

    fn on_mob_teleport(&mut self, mob: Entity, to: Location) -> Outcome {
        self.judge("blinking", &format!("{} is at {:.0} {:.0} {:.0} at once", who(&mob), to.x, to.y, to.z))
    }

    fn on_villager_job(&mut self, villager: Entity, job: Option<String>, was: Option<String>) -> Outcome {
        let is = |job: Option<String>| job.map_or("nothing".to_string(), |j| plain(&j));
        self.judge("jobs", &format!("{} becomes {}, and was {}", who(&villager), is(job), is(was)))
    }

    fn on_offers(&mut self, villager: Entity, offers: Vec<TradeOffer>) -> OffersOutcome {
        let sells: Vec<ItemStack> = offers.into_iter().map(|o| o.gives).collect();
        match self.judge("trades", &format!("{} has {} to give", who(&villager), list(&sells))) {
            Outcome::Cancel => OffersOutcome::Cancel,
            _ => OffersOutcome::Allow,
        }
    }

    fn on_ready(&mut self, player: Player) -> Outcome {
        self.say(&format!("{} sees the world", player.name));
        Outcome::Allow
    }

    fn on_fuel(&mut self, pos: BlockPos, block: String, fuel: ItemStack, lasts: u32) -> AmountOutcome {
        self.weigh("fuel", &format!("the {} at {} burns {} for {lasts}", plain(&block), at(&pos), plain(&fuel.id)))
    }

    fn on_barter(&mut self, piglin: Entity, player: Option<Player>, paid: ItemStack, items: Vec<ItemStack>) -> LootOutcome {
        let to = player.map_or("nobody".to_string(), |p| p.name);
        match self.judge("bartering", &format!("{} gives {to} {} for {}", who(&piglin), list(&items), plain(&paid.id))) {
            Outcome::Cancel => LootOutcome::Cancel,
            _ => LootOutcome::Allow,
        }
    }

    fn on_mend(&mut self, player: Player, item: ItemStack, points: u32) -> AmountOutcome {
        self.weigh("mending", &format!("{}'s {} is mended by {points}", player.name, plain(&item.id)))
    }

    fn on_recipe_unlock(&mut self, player: Player, recipe: String) -> Outcome {
        self.judge("learning", &format!("{} learns to make {}", player.name, plain(&recipe)))
    }

    fn on_split(&mut self, mob: Entity, young: u32) -> AmountOutcome {
        self.weigh("splitting", &format!("{} leaves {young} smaller ones", who(&mob)))
    }

    /// (Most eggs have nothing in them, which is not worth a word.)
    fn on_hatch(&mut self, _egg: ItemStack, _at: Location, thrower: Option<i32>, chicks: u32) -> AmountOutcome {
        if chicks == 0 {
            return AmountOutcome::Allow;
        }
        let by = thrower.and_then(server::get_entity).map_or("somebody".to_string(), |e| who(&e));
        self.weigh("hatching", &format!("{chicks} chicks come out of an egg from {by}"))
    }

    fn on_game_rule(&mut self, rule: String, value: String, was: String) -> Outcome {
        self.judge("rules", &format!("{rule} is {value} from now on, and was {was}"))
    }

    fn on_console_command(&mut self, line: String, remote: bool) -> Outcome {
        // (Or nobody there could allow it again.)
        if line.starts_with("herald ") {
            return Outcome::Allow;
        }
        self.judge("console", &format!("{} runs /{line}", if remote { "somebody from afar" } else { "the console" }))
    }

    fn on_sleep(&mut self, player: Player, bed: BlockPos) -> Outcome {
        self.judge("sleeping", &format!("{} lies down at {}", player.name, at(&bed)))
    }

    fn on_wake(&mut self, player: Player, bed: BlockPos) -> Outcome {
        self.say(&format!("{} gets up from {}", player.name, at(&bed)));
        Outcome::Allow
    }

    fn on_teleport(&mut self, player: Player, to: Location, cause: TeleportCause) -> Outcome {
        let how = match cause {
            TeleportCause::Command => "a command",
            TeleportCause::EnderPearl => "an ender pearl",
            TeleportCause::ChorusFruit => "a chorus fruit",
        };
        self.judge("teleporting", &format!("{how} takes {} to {:.0} {:.0} {:.0}", player.name, to.x, to.y, to.z))
    }

    fn on_hold_slot(&mut self, player: Player, slot: u32, was: u32) -> Outcome {
        self.say(&format!("{} turns from slot {was} to {slot}", player.name));
        Outcome::Allow
    }

    fn on_jump(&mut self, player: Player) -> Outcome {
        self.say(&format!("{} jumps", player.name));
        Outcome::Allow
    }

    fn on_toggle_sprint(&mut self, player: Player, sprinting: bool) -> Outcome {
        self.say(&format!("{} {} running", player.name, if sprinting { "starts" } else { "stops" }));
        Outcome::Allow
    }

    fn on_toggle_flight(&mut self, player: Player, flying: bool) -> Outcome {
        if flying {
            return self.judge("flying", &format!("{} takes off", player.name));
        }
        self.say(&format!("{} stops flying", player.name));
        Outcome::Allow
    }

    fn on_toggle_glide(&mut self, player: Player, gliding: bool) -> Outcome {
        if gliding {
            return self.judge("gliding", &format!("{} glides", player.name));
        }
        self.say(&format!("{} stops gliding", player.name));
        Outcome::Allow
    }

    fn on_wear(&mut self, player: Player, slot: EquipmentSlot, item: Option<ItemStack>, was: Option<ItemStack>) -> Outcome {
        let name = |i: Option<ItemStack>| i.map_or("nothing".into(), |i| plain(&i.id));
        let place = match slot {
            EquipmentSlot::Head => "on the head",
            EquipmentSlot::Chest => "on the chest",
            EquipmentSlot::Legs => "on the legs",
            EquipmentSlot::Feet => "on the feet",
            _ => "in the off hand",
        };
        self.say(&format!("{} has {} {place}, not {}", player.name, name(item), name(was)));
        Outcome::Allow
    }

    fn on_item_break(&mut self, player: Player, item: ItemStack) -> Outcome {
        self.say(&format!("the {} of {} breaks", plain(&item.id), player.name));
        Outcome::Allow
    }

    fn on_effect(&mut self, player: Player, effect: Effect, source: Option<i32>) -> Outcome {
        let by = source.filter(|&s| s != player.id).and_then(server::get_entity).map(|e| format!(" from {}", who(&e))).unwrap_or_default();
        self.judge("effects", &format!("{} gets {} {}{by}", player.name, plain(&effect.id), effect.amplifier as u32 + 1))
    }

    fn on_effect_end(&mut self, player: Player, effect: String) -> Outcome {
        self.say(&format!("{} has no {} any more", player.name, plain(&effect)));
        Outcome::Allow
    }

    fn on_heal(&mut self, player: Player, amount: f32, cause: HealCause) -> HealOutcome {
        let cause = match cause {
            HealCause::Food => "food",
            HealCause::Peaceful => "a peaceful world",
            HealCause::Regeneration => "regeneration",
            HealCause::Healing => "healing",
        };
        match self.judge("healing", &format!("{} gets {amount} back ({cause})", player.name)) {
            Outcome::Cancel => HealOutcome::Cancel,
            _ => HealOutcome::Allow,
        }
    }

    fn on_experience(&mut self, player: Player, points: u32) -> ExperienceOutcome {
        match self.judge("experience", &format!("{} learns {points}", player.name)) {
            Outcome::Cancel => ExperienceOutcome::Cancel,
            _ => ExperienceOutcome::Allow,
        }
    }

    fn on_launch(&mut self, projectile: Entity, shooter: Entity) -> Outcome {
        self.judge("shooting", &format!("{} shoots {}", who(&shooter), who(&projectile)))
    }

    fn on_projectile_hit(&mut self, projectile: Entity, _shooter: Option<i32>, hit: ProjectileHit) -> Outcome {
        let what = match &hit {
            ProjectileHit::Block(b) => format!("the block at {}", at(b)),
            ProjectileHit::Entity(e) => who(e),
        };
        self.judge("hitting", &format!("{} hits {what}", who(&projectile)))
    }

    fn on_blow(&mut self, player: Player, swing: Blow) -> Outcome {
        let at = swing.target.map_or("nobody".to_string(), |t| who(&t));
        self.say(&format!("{} strikes at {at} ({:.0}% ready)", player.name, swing.charge * 100.0));
        Outcome::Allow
    }

    fn on_emote(&mut self, player: Player, _emote: String) -> Outcome {
        self.judge("emotes", &format!("{} does an emote", player.name))
    }

    fn on_level_change(&mut self, player: Player, level: u32, was: u32) -> Outcome {
        self.say(&format!("{} goes from level {was} to {level}", player.name));
        Outcome::Allow
    }

    fn on_hunger(&mut self, player: Player, food: u32) -> Outcome {
        self.judge("hunger", &format!("{} gets hungrier ({food} left)", player.name))
    }

    fn on_craft(&mut self, player: Player, item: ItemStack, recipe: String) -> Outcome {
        self.say(&format!("{} makes {} {} ({recipe})", player.name, item.count, plain(&item.id)));
        Outcome::Allow
    }

    fn on_make(&mut self, pos: BlockPos, block: String, used: Vec<ItemStack>, made: Vec<ItemStack>) -> Outcome {
        self.say(&format!("the {} at {} makes {} of {}", plain(&block), at(&pos), list(&made), list(&used)));
        Outcome::Allow
    }

    fn on_swing(&mut self, player: Player, item: Option<ItemStack>) -> Outcome {
        self.say(&format!("{} swings {} at nothing", player.name, item.map_or("an empty hand".into(), |i| format!("a {}", plain(&i.id)))));
        Outcome::Allow
    }

    fn on_enchant(&mut self, player: Player, item: ItemStack, levels: u32) -> Outcome {
        let spells: Vec<String> = item.enchantments.iter().map(|e| format!("{} {}", plain(&e.id), e.level)).collect();
        self.say(&format!("{} puts {} on a {} for {levels} levels", player.name, spells.join(" and "), plain(&item.id)));
        Outcome::Allow
    }

    fn on_trade(&mut self, player: Player, trader: Entity, item: ItemStack) -> Outcome {
        self.say(&format!("{} buys {} {} from {}", player.name, item.count, plain(&item.id), who(&trader)));
        Outcome::Allow
    }

    fn on_advancement(&mut self, player: Player, advancement: String, title: Option<String>) -> Outcome {
        // The game gives recipes as advancements too: those have no title.
        if let Some(title) = title {
            self.say(&format!("{} has done {title} ({advancement})", player.name));
        }
        Outcome::Allow
    }

    fn on_open_container(&mut self, player: Player, screen: String, block: Option<BlockPos>, entity: Option<i32>) -> Outcome {
        let what = match (&block, entity.and_then(server::get_entity)) {
            (Some(pos), _) => format!("the {} at {}", plain(&server::get_block(*pos)), at(pos)),
            (None, Some(e)) => who(&e),
            (None, None) => "something".into(),
        };
        self.judge("containers", &format!("{} looks into {what} ({screen})", player.name))
    }

    fn on_close_container(&mut self, player: Player, screen: String, _block: Option<BlockPos>, _entity: Option<i32>) -> Outcome {
        self.say(&format!("{} closes it ({screen})", player.name));
        Outcome::Allow
    }

    fn on_tame(&mut self, player: Player, entity: Entity) -> Outcome {
        self.say(&format!("{} is a friend of {} now", who(&entity), player.name));
        Outcome::Allow
    }

    fn on_breed(&mut self, player: Option<Player>, parent: Entity, other: Entity, child: Option<Entity>) -> Outcome {
        let thanks = player.map(|p| format!(", thanks to {}", p.name)).unwrap_or_default();
        let what = if child.is_some() { "a young one" } else { "eggs" };
        self.say(&format!("{} and {} have {what}{thanks}", who(&parent), who(&other)));
        Outcome::Allow
    }

    fn on_mount(&mut self, rider: Entity, vehicle: Entity) -> Outcome {
        self.judge("riding", &format!("{} gets on {}", who(&rider), who(&vehicle)))
    }

    fn on_dismount(&mut self, rider: Entity, vehicle: Option<Entity>) -> Outcome {
        self.say(&format!("{} gets off {}", who(&rider), vehicle.as_ref().map(who).unwrap_or("what is gone".into())));
        Outcome::Allow
    }

    fn on_plate_press(&mut self, pos: BlockPos, block: String, by: Entity) -> Outcome {
        self.judge("pressing", &format!("{} steps on the {} at {}", who(&by), plain(&block), at(&pos)))
    }

    fn on_target(&mut self, mob: Entity, target: Entity) -> Outcome {
        if target.kind != "minecraft:player" {
            return Outcome::Allow;
        }
        self.judge("hunting", &format!("{} goes after {}", who(&mob), who(&target)))
    }

    fn on_weather_change(&mut self, weather: Weather) -> Outcome {
        match weather {
            Weather::Clear => {
                self.say("the sky clears");
                Outcome::Allow
            }
            Weather::Rain => self.judge("weather", "rain is coming"),
            Weather::Thunder => self.judge("weather", "a storm is coming"),
        }
    }
}

flint_plugin::export!(Herald);
