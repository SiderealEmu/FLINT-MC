//! For explorers: what the game keeps count of, and where things are.
//!
//! - `/find structure|biome|point <id or #tag>`: the nearest one (`point`: a bed, a bell, a lodestone, a
//!   beehive, which mobs look for too). The search goes on in the background
//!   (`BlockPos::find_structure`), and the answer comes to `on_place_found`. A flag on the locator
//!   bar points the way (`Player::set_mark`), and so does a compass (`Player::set_compass`), until
//!   you are there, or until `/find off`;
//! - `/around`: which structures you are in (`BlockPos::structures`), and whether in one of their
//!   houses or rooms. In an ocean monument something looks at you;
//! - `/follow <player>`: a mark that goes along with somebody; `/follow` without a name ends it;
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
use std::collections::{BTreeMap, HashMap};

/// What a camp brings along, once for each player (`storage` remembers who had it).
const SUPPLIES: &str = "minecraft:chests/village/village_plains_house";

#[derive(Default)]
struct Scout {
    /// Who looks for what, by the number of the search.
    searches: HashMap<u32, (String, BlockPos)>,
    /// Where the flags are that players are led to, by who is on the way, and the timer that looks
    /// every second who has got there.
    flags: BTreeMap<i32, BlockPos>,
    timer: Option<u32>,
}

/// The name of the flag's mark: a second one with it takes the place of the first.
const FLAG: &str = "flag";

fn find(p: &Player, kind: &str, what: &str) -> Result<(u32, BlockPos), String> {
    let here = p.location.block();
    let request = match kind {
        "structure" => here.find_structure(what)?,
        "biome" => here.find_biome(what)?,
        "point" => here.find_point_of_interest(what)?,
        _ => return Err("Look for a structure, a biome or a point of interest".into()),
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

impl Scout {
    fn lead(&mut self, p: &Player, to: BlockPos) -> Result<(), String> {
        p.set_mark(FLAG, &Mark::at(to).icon("scout:flag").color(0xff_5555))?;
        p.set_compass(Some(to));
        self.flags.insert(p.id, to);
        self.timer.get_or_insert_with(|| server::schedule(20, 20));
        Ok(())
    }

    /// True if there was a flag.
    fn stop_leading(&mut self, player: i32) -> bool {
        server::remove_mark(player, FLAG);
        server::set_compass(player, None);
        self.flags.remove(&player).is_some()
    }
}

/// What the land here was made with.
fn whereabouts(p: &Player) {
    let here = p.location.block();
    let all = here.structures();
    if all.is_empty() {
        server::reply("Nothing was built here when the world was made");
    }
    for s in &all {
        let wide = (s.high.x - s.low.x + 1, s.high.z - s.low.z + 1);
        let place = if s.in_piece { "in one of its houses or rooms" } else { "between its houses or rooms" };
        server::reply(&format!("{}You are in {}, {} by {} blocks, {place}", color::AQUA, s.id, wide.0, wide.1));
    }
    if all.iter().any(|s| s.id == "minecraft:monument") {
        p.show_screen_effect(ScreenEffect::ElderGuardian);
    }
}

/// Have a mark go along with somebody.
fn follow(p: &Player, whom: Option<&String>) -> Result<(), String> {
    let Some(name) = whom else {
        p.remove_mark("friend");
        server::reply("You follow nobody");
        return Ok(());
    };
    let friend = server::find_player(name).filter(|f| f.id != p.id).ok_or("They are not here")?;
    p.set_mark("friend", &Mark::on(friend.id).color(0x55_ffff))?;
    server::reply(&format!("The locator bar shows where {} is", friend.name));
    Ok(())
}

impl Plugin for Scout {
    fn content() -> Content {
        Content::new().icon(CustomIcon::new("flag", include_bytes!("../assets/flag.png")))
    }

    fn enable() -> Result<Self, String> {
        Command::new("follow").description("See where somebody is").usage("/follow [player]").register()?;
        Command::new("find").description("Find the nearest structure, biome or point of interest").usage("/find structure|biome|point <id or #tag>, /find off").register()?;
        Command::new("around").description("Which structures you are in").usage("/around").register()?;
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
            ("find", [off]) if off == "off" => {
                server::reply(if self.stop_leading(p.id) { "The flag is gone" } else { "There is no flag" });
                Ok(())
            }
            ("follow", [] | [_]) => follow(p, args.first()),
            ("around", []) => {
                whereabouts(p);
                Ok(())
            }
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
        let Some((uuid, from)) = self.searches.remove(&request) else { return Outcome::Allow };
        let Some(p) = server::player_by_uuid(&uuid) else { return Outcome::Allow };
        p.send_message(&match found {
            Some(f) => {
                // (The search knows no height. As high as they stand, the mark points neither up nor down.)
                let to = BlockPos { y: p.location.block().y, ..f.pos };
                if let Err(why) = self.lead(&p, to) {
                    p.send_message(&format!("{}{why}", color::RED));
                }
                let far = ((f.pos.x - from.x) as f64).hypot((f.pos.z - from.z) as f64);
                format!("{}{} is {far:.0} blocks to the {}, at {} {}", color::AQUA, f.id, direction(from, f.pos), f.pos.x, f.pos.z)
            }
            None => format!("{}There is none near enough", color::RED),
        });
        Outcome::Allow
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        for (player, to) in self.flags.clone() {
            let Some(p) = server::get_player(player) else {
                self.flags.remove(&player);
                continue;
            };
            let far = (to.x as f64 - p.location.x).hypot(to.z as f64 - p.location.z);
            if p.location.dimension == to.dimension && far < 16.0 {
                self.stop_leading(player);
                p.send_action_bar(&format!("{}You are there", color::GREEN));
            }
        }
        if self.flags.is_empty()
            && let Some(timer) = self.timer.take()
        {
            server::cancel_task(timer);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Scout);
