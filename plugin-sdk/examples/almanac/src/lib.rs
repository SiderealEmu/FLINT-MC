//! Almanac: a plugin that knows where things come from.
//!
//! - `/from` tells how to get the item in your hand, `/from <item>` how to get another one: what
//!   makes it, which loot tables give it and how likely, and who sells it.
//! - `/loot-in <table>` tells what is in a loot table (`/loot-in minecraft:chests/simple_dungeon`).
//! - `/mix` tells what the nine things in your hotbar would make as a crafting grid, row by row,
//!   and what would stay of them. Nothing is used up.
//!
//! All of it is asked of the server when a player asks (`server::recipes_for`,
//! `server::loot_with`, `server::loot_of`, `server::known_trades`, `server::would_make`), so data
//! packs' and other plugins' things are in it too.

use flint_plugin::color::{AQUA, GOLD, GRAY, RED, WHITE};
use flint_plugin::prelude::*;

/// At most so many lines of a kind: chat is short.
const LINES: usize = 6;

struct Almanac {
    /// Every item's id, for the suggestions while somebody types.
    items: Vec<String>,
    tables: Vec<String>,
}

/// `minecraft:stone` for `stone`.
fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn percent(chance: f32) -> String {
    if chance >= 0.995 {
        return "always".into();
    }
    // (Two figures: 12%, 1.2%, 0.12%.)
    let p = chance * 100.0;
    let places = if p >= 10.0 {
        0
    } else if p >= 1.0 {
        1
    } else {
        2
    };
    format!("{p:.places$}%")
}

fn count(least: u32, most: u32) -> String {
    match (least, most) {
        (1, 1) => String::new(),
        (a, b) if a == b => format!("{a} "),
        (a, b) => format!("{a} to {b} "),
    }
}

/// `if killed_by_player, if not tool/can_silk_touch`
fn conditions(all: &[LootCondition]) -> String {
    let one = |c: &LootCondition| format!(", if {}{}", if c.not { "not " } else { "" }, c.name.trim_start_matches("minecraft:"));
    all.iter().map(one).collect()
}

fn place(at: RecipePlace) -> &'static str {
    match at {
        RecipePlace::Crafting => "Crafted",
        RecipePlace::Furnace => "Smelted",
        RecipePlace::BlastFurnace => "Blasted",
        RecipePlace::Smoker => "Smoked",
        RecipePlace::Campfire => "Grilled",
        RecipePlace::Stonecutter => "Cut",
        RecipePlace::SmithingTable => "Forged",
        RecipePlace::BrewingStand => "Brewed",
    }
}

/// Say the first few of these, and how many more there are.
fn tell(title: &str, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    server::reply(&format!("{GOLD}{title}"));
    let more = lines.len().saturating_sub(LINES);
    lines.iter().take(LINES).for_each(|l| server::reply(&format!("{GRAY}- {WHITE}{l}")));
    if more > 0 {
        server::reply(&format!("{GRAY}- and {more} more"));
    }
}

impl Almanac {
    fn from(&self, player: &Player, id: &str) -> Result<(), String> {
        let language = player.language();
        let name = |s: &ItemStack| s.name_in(&language);
        if !self.items.iter().any(|i| i == id) {
            return Err(format!("There is no item {id}"));
        }
        server::reply(&format!("{AQUA}{}{GRAY} ({id})", name(&ItemStack::new(id, 1))));

        let recipe = |r: RecipeInfo| {
            // The first of the items that will do, each once.
            let mut needs: Vec<(String, u32)> = Vec::new();
            for item in r.ingredients.iter().filter_map(|any| any.first()) {
                let of = name(item);
                match needs.iter_mut().find(|n| n.0 == of) {
                    Some(n) => n.1 += 1,
                    None => needs.push((of, 1)),
                }
            }
            let needs: Vec<String> = needs.into_iter().map(|(of, n)| if n > 1 { format!("{n} {of}") } else { of }).collect();
            format!("{} from {}", place(r.place), needs.join(", "))
        };
        let recipes: Vec<String> = server::recipes_for(id).into_iter().map(recipe).collect();

        // The likeliest table first.
        let mut loot: Vec<(f32, String)> = Vec::new();
        for table in server::loot_with(id) {
            let lines = server::loot_of(&table)?;
            let Some(best) = lines.into_iter().filter(|l| l.item.id == id).max_by(|a, b| a.chance.total_cmp(&b.chance)) else { continue };
            let of = table.trim_start_matches("minecraft:");
            let many = count(best.least, best.most);
            let many = if many.is_empty() { many } else { format!("{}, ", many.trim_end()) };
            loot.push((best.chance, format!("{of}: {many}{}{}", percent(best.chance), conditions(&best.conditions))));
        }
        loot.sort_by(|a, b| b.0.total_cmp(&a.0));
        let loot: Vec<String> = loot.into_iter().map(|l| l.1).collect();

        let sold = server::known_trades(None).into_iter().filter(|t| t.gives.id == id).map(|t| {
            let price = if t.wants_most > t.wants.count as u32 { format!("{} to {}", t.wants.count, t.wants_most) } else { t.wants.count.to_string() };
            let also = t.also.as_ref().map_or(String::new(), |s| format!(" and {} {}", s.count, name(s)));
            let level = if t.level > 0 { format!(" of level {}", t.level) } else { String::new() };
            format!("{}{level}: {price} {}{also}, {}", t.trader.trim_start_matches("minecraft:"), name(&t.wants), percent(t.chance))
        });
        let sold: Vec<String> = sold.collect();

        if recipes.is_empty() && loot.is_empty() && sold.is_empty() {
            server::reply(&format!("{GRAY}Nothing makes, drops or sells it."));
        }
        tell("Made", recipes);
        tell("Found", loot);
        tell("Sold", sold);
        Ok(())
    }

    fn loot(&self, player: &Player, table: &str) -> Result<(), String> {
        let language = player.language();
        let lines = server::loot_of(table)?;
        let line = |l: LootLine| format!("{}{}: {}{}", count(l.least, l.most), l.item.name_in(&language), percent(l.chance), conditions(&l.conditions));
        if lines.is_empty() {
            server::reply(&format!("{GRAY}There is nothing in {table}"));
        }
        tell(table, lines.into_iter().map(line).collect());
        Ok(())
    }

    fn mix(&self, player: &Player) -> Result<(), String> {
        let language = player.language();
        let mut hotbar = server::inventory(player.id);
        hotbar.resize(9, None);
        let made = server::would_make(RecipePlace::Crafting, &hotbar, 3)?;
        let Some(cake) = made.first() else {
            server::reply(&format!("{GRAY}These make nothing"));
            return Ok(());
        };
        let left: Vec<String> = cake.left.iter().flatten().map(|s| s.name_in(&language)).collect();
        let stays = if left.is_empty() { String::new() } else { format!("{GRAY}, and leave {}", left.join(", ")) };
        server::reply(&format!("These make {AQUA}{} {}{stays}", cake.makes.count, cake.makes.name_in(&language)));
        Ok(())
    }
}

impl Plugin for Almanac {
    fn enable() -> Result<Self, String> {
        Command::new("from").description("Where an item comes from").usage("/from [item]").register()?;
        Command::new("loot-in").description("What a loot table can give").usage("/loot-in <table>").register()?;
        Command::new("mix").description("What the things in your hotbar would make").usage("/mix").register()?;
        Ok(Almanac { items: server::items().into_iter().map(|i| i.id).collect(), tables: server::loot_tables() })
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(player) = sender else {
            server::reply("Only players have an almanac");
            return Outcome::Allow;
        };
        let told = match (command.as_str(), args.first()) {
            ("from", Some(id)) => self.from(&player, &full(id)),
            ("from", None) => match &player.held_item {
                Some(item) => self.from(&player, &item.id),
                None => Err("Hold something, or say what: /from <item>".into()),
            },
            ("loot-in", Some(table)) => self.loot(&player, &full(table)),
            ("loot-in", None) => Err("Say which one: /loot-in minecraft:chests/simple_dungeon".into()),
            _ => self.mix(&player),
        };
        if let Err(e) = told {
            server::reply(&format!("{RED}{e}"));
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
        let all = match command.as_str() {
            "from" => &self.items,
            "loot-in" => &self.tables,
            _ => return None,
        };
        let begun = args.last().map_or("", String::as_str);
        Some(all.iter().filter(|id| id.contains(begun)).take(50).cloned().collect())
    }
}

flint_plugin::export!(Almanac);
