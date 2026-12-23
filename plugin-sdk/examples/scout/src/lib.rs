//! For explorers: what the game keeps count of, and where things are.
//!
//! - `/find structure|biome <id or #tag>`: the nearest one. The search goes on in the background
//!   (`BlockPos::find_structure`), and the answer comes to `on_place_found`;
//! - `/record`: what you mined, killed and walked (`Player::statistic`), how many advancements
//!   you have and what the next ones are;
//! - `/camp`: a camp where you stand. You come back here after a death
//!   (`Player::set_respawn_point`), the land round it turns into a cherry grove
//!   (`server::set_biome`), and the first one brings what a village's chest would hold
//!   (`server::roll_loot`);
//! - `/ring <blocks> [seconds]`: a world border that only you see and are stopped by
//!   (`Player::set_border`), closing in on the place where you stand; `/ring off` ends it.

use flint_plugin::color;
use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::HashMap;

/// What a camp brings along, once for each player (`storage` remembers who had it).
const SUPPLIES: &str = "minecraft:chests/village/village_plains_house";

#[derive(Default)]
struct Scout {
    /// Who looks for what, by the number of the search.
    searches: HashMap<u32, (String, BlockPos)>,
}

fn find(p: &Player, kind: &str, what: &str) -> Result<(u32, BlockPos), String> {
    let here = p.location.block();
    let request = match kind {
        "structure" => here.find_structure(what)?,
        "biome" => here.find_biome(what)?,
        _ => return Err("Look for a structure or a biome".into()),
    };
    Ok((request, here))
}

/// The way from one block to another, as people say it.
fn direction(from: BlockPos, to: BlockPos) -> &'static str {
    let (dx, dz) = ((to.x - from.x) as f64, (to.z - from.z) as f64);
    const WAYS: [&str; 8] = ["east", "south-east", "south", "south-west", "west", "north-west", "north", "north-east"];
    WAYS[((dz.atan2(dx).to_degrees() / 45.0).round() as i32).rem_euclid(8) as usize]
}

fn record(p: &Player) {
    let all = server::statistics(p.id);
    let sum = |kind: &str| all.iter().filter(|(k, ..)| k == kind).map(|(.., n)| *n as i64).sum::<i64>();
    let walked = ["walk_one_cm", "sprint_one_cm", "crouch_one_cm"].iter().map(|s| p.statistic("custom", s) as i64).sum::<i64>() / 100;
    server::reply(&format!("{}{} blocks mined, {} mobs killed, {walked} blocks walked", color::GOLD, sum("mined"), sum("killed")));
    let advancements = server::advancements();
    let done = |id: &str| p.has_advancement(id);
    // Next is what follows on something they have.
    let (have, lack): (Vec<_>, Vec<_>) = advancements.iter().partition(|a| done(&a.id));
    let next: Vec<&str> = lack.iter().filter(|a| !a.hidden && a.parent.as_deref().is_some_and(done)).map(|a| a.title.as_str()).take(3).collect();
    let next = if next.is_empty() { String::new() } else { format!("; next: {}", next.join(", ")) };
    server::reply(&format!("{} of {} advancements{next}", have.len(), advancements.len()));
}

fn camp(p: &Player) -> Result<(), String> {
    let here = p.location.block();
    p.set_respawn_point(Some(p.location))?;
    let changed = server::set_biome(here.offset(-8, -4, -8), here.offset(8, 8, 8), "minecraft:cherry_grove")?;
    let light = here.light().map_or(0, |l| l.now);
    server::reply(&format!("{}This is your camp: you come back here{}", color::GREEN, if light == 0 { ". It is dark enough for monsters!" } else { "" }));
    if changed > 0 {
        server::reply("The land round it is a cherry grove now");
    }
    let supplied = format!("supplied/{}", p.uuid);
    if storage::get(&supplied).is_none() {
        storage::set(&supplied, "yes")?;
        let supplies = server::roll_loot(SUPPLIES, p.location, Some(p.id), 0.0)?;
        server::reply(&format!("You unpack {} things", supplies.len()));
        for item in &supplies {
            p.give_stack(item)?;
        }
    }
    Ok(())
}

fn ring(p: &Player, args: &[String]) -> Result<(), String> {
    let first = args.first().map(String::as_str);
    if first == Some("off") {
        server::reply(if p.border().is_some() { "The ring is gone" } else { "There is no ring" });
        return p.set_border(None);
    }
    let size: f64 = first.and_then(|a| a.parse().ok()).ok_or("How many blocks wide?")?;
    let seconds: u32 = args.get(1).map_or(Ok(60), |a| a.parse()).map_err(|_| "How many seconds?")?;
    let ring = Border::around(p.location.x, p.location.z, size).moving_to(4.0, seconds * 20).harm(1.0, 0.0);
    p.set_border(Some(ring))?;
    server::reply(&format!("{}The ring closes in on you for {seconds} seconds", color::RED));
    Ok(())
}

impl Plugin for Scout {
    fn enable() -> Result<Self, String> {
        Command::new("find").description("Find the nearest structure or biome").usage("/find structure|biome <id or #tag>").register()?;
        Command::new("record").description("What you have done so far").usage("/record").register()?;
        Command::new("camp").description("Make a camp where you stand").usage("/camp").op_level(2).register()?;
        Command::new("ring").description("A border only for you").usage("/ring <blocks> [seconds], /ring off").register()?;
        Ok(Scout::default())
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can scout");
            return Outcome::Allow;
        };
        let done = match (command.as_str(), &args[..]) {
            ("find", [kind, what]) => find(p, kind, what).map(|(request, here)| {
                self.searches.insert(request, (p.uuid.clone(), here));
                server::reply(&format!("Looking for {what}..."));
            }),
            ("record", []) => {
                record(p);
                Ok(())
            }
            ("camp", []) => camp(p),
            ("ring", [_, ..]) => ring(p, &args),
            _ => return Outcome::Cancel,
        };
        if let Err(why) = done {
            server::reply(&format!("{}{why}", color::RED));
        }
        Outcome::Allow
    }

    fn on_place_found(&mut self, request: u32, found: Option<FoundPlace>) -> Outcome {
        let Some((uuid, from)) = self.searches.remove(&request) else { return Outcome::Unhandled };
        let Some(p) = server::player_by_uuid(&uuid) else { return Outcome::Allow };
        p.send_message(&match found {
            Some(f) => {
                let far = ((f.pos.x - from.x) as f64).hypot((f.pos.z - from.z) as f64);
                format!("{}{} is {far:.0} blocks to the {}, at {} {}", color::AQUA, f.id, direction(from, f.pos), f.pos.x, f.pos.z)
            }
            None => format!("{}There is none near enough", color::RED),
        });
        Outcome::Allow
    }
}

flint_plugin::export!(Scout);
