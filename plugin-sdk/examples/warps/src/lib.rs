//! Warps: places with a name that everybody can go to.
//!
//! - `/warp <name>` takes a player there, and `/warps` lists the names there are.
//! - `/setwarp <name> [<where>]` keeps the place one stands at, or another; `/delwarp <name>`
//!   forgets it. Both are for operators, or for whom the owner gives `warps.edit`.
//! - `/warp <name> <who>` sends others there. It is for a permission of its own, `warps.send`, and
//!   works in command blocks too: `warp arena @a[distance=..5]` behind a pressure plate is a gate.
//! - `/parts <kind> <value>` shows what the server makes of each kind of part that a command can
//!   have, before a plugin hears of it.
//!
//! The commands say how they are written (`Command::form`). So both editions show their parts and
//! complete them, the names of the warps too, and this plugin never sees a warp called `to` where
//! a player should stand, or a place that is no place.

use flint_plugin::prelude::*;
use flint_plugin::storage;

/// The list of names the commands complete.
const PLACES: &str = "places";

struct Warps;

fn key(name: &str) -> String {
    format!("warp.{}", name.to_lowercase())
}

fn names() -> Vec<String> {
    storage::keys("warp.").into_iter().map(|k| k["warp.".len()..].to_string()).collect()
}

/// Tell the server which warps there are now: from here on they are completed.
fn tell_names() -> Result<(), String> {
    server::set_command_names(PLACES, &names())
}

fn keep(name: &str, at: &Location) -> Result<(), String> {
    // (The id of the dimension: its number may be another after a restart.)
    let line = format!("{} {} {} {} {} {}", at.dimension.id(), at.x, at.y, at.z, at.yaw, at.pitch);
    storage::set(&key(name), line)?;
    tell_names()
}

fn place(name: &str) -> Option<Location> {
    let line = storage::get(&key(name))?;
    let words: Vec<&str> = line.split(' ').collect();
    let n = |i: usize| words.get(i)?.parse::<f64>().ok();
    let (yaw, pitch) = (n(4)? as f32, n(5)? as f32);
    Some(Location { yaw, pitch, ..Location::in_dimension(Dimension::named(words[0])?, n(1)?, n(2)?, n(3)?) })
}

fn warp(sender: &CommandSender, given: &Given) {
    let name = given.text("name").unwrap_or_default();
    let Some(to) = place(name) else {
        return server::refuse(&format!("There is no warp called {name}: /warps lists them"));
    };
    let who = given.players("who");
    let others = given.has("who");
    if others && sender.player().is_some_and(|p| !p.has_permission("warps.send")) {
        return server::refuse("You may only go there yourself");
    }
    let who = if others { who } else { sender.player().cloned().into_iter().collect() };
    if who.is_empty() {
        return server::refuse("Say who is to go there");
    }
    for p in &who {
        p.teleport(to);
        p.send_action_bar(&format!("§b{name}"));
    }
    match &who[..] {
        [one] => server::reply(&format!("{} is at {name} now", one.name)),
        all => server::reply(&format!("{} players are at {name} now", all.len())),
    }
}

/// What a part was given, in words.
fn told(value: &CommandValue) -> String {
    match value {
        CommandValue::Text(s) => format!("the text \"{s}\""),
        CommandValue::YesNo(b) => format!("{b}"),
        CommandValue::Whole(n) => format!("{n}"),
        CommandValue::Number(n) => format!("{n}"),
        CommandValue::Player(p) => format!("the player {}", p.name),
        CommandValue::Players(p) => format!("players: {}", p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")),
        CommandValue::Entity(e) => format!("a {}", e.kind),
        CommandValue::Entities(e) => format!("entities: {}", e.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>().join(", ")),
        CommandValue::Position(at) => format!("{:.2} {:.2} {:.2} in {}", at.x, at.y, at.z, at.dimension.id()),
        CommandValue::BlockPosition(at) => format!("the block at {} {} {}", at.x, at.y, at.z),
        CommandValue::Item(i) => format!("{}, damaged by {}", i.id, i.damage),
        CommandValue::Block(b) => format!("the block {b}"),
        CommandValue::Dimension(d) => d.id(),
    }
}

impl Plugin for Warps {
    fn enable() -> Result<Self, String> {
        permission::declare("warps.send", "Send others to a warp", 2)?;
        Command::new("warp")
            .description("Go to a place by its name")
            .form([part::name("name", PLACES)])
            .form([part::name("name", PLACES), part::players("who")])
            .register()?;
        Command::new("warps").description("The places there are").form([]).register()?;
        Command::new("setwarp")
            .description("Give a place a name")
            .op_level(2)
            .permission("warps.edit")
            .form([part::name("name", PLACES)])
            .form([part::name("name", PLACES), part::position("where")])
            .register()?;
        Command::new("delwarp").description("Forget a place").op_level(2).permission("warps.edit").form([part::name("name", PLACES)]).register()?;
        Command::new("parts")
            .description("What a plugin hears of a part of its command")
            .form([part::word("choice"), part::choice("value", &["red", "green", "blue"])])
            .form([part::word("yes-no"), part::yes_no("value")])
            .form([part::word("whole"), part::whole("value", 1..=64)])
            .form([part::word("number"), part::number("value", 0.0..=1.0)])
            .form([part::word("time"), part::time("value")])
            .form([part::word("player"), part::player("value")])
            .form([part::word("players"), part::players("value")])
            .form([part::word("entity"), part::entity("value")])
            .form([part::word("entities"), part::entities("value")])
            .form([part::word("position"), part::position("value")])
            .form([part::word("block-position"), part::block_position("value")])
            .form([part::word("item"), part::item("value")])
            .form([part::word("block"), part::block("value")])
            .form([part::word("dimension"), part::dimension("value")])
            .form([part::word("text"), part::text("value"), part::rest("and-the-rest")])
            // (A part may be called what a word before it is.)
            .form([part::word("value"), part::text("value")])
            .form([part::word("here")])
            .register()?;
        tell_names()?;
        Ok(Warps)
    }

    fn on_command(&mut self, sender: CommandSender, command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        let name = given.text("name").unwrap_or_default();
        match command.as_str() {
            "warp" => warp(&sender, &given),
            "warps" => {
                let names = names();
                server::reply(&if names.is_empty() { "There are no warps".to_string() } else { format!("Warps: {}", names.join(", ")) });
            }
            "setwarp" => {
                let Some(at) = given.position("where").or_else(server::command_place) else { return Outcome::Cancel };
                match keep(name, &at) {
                    Ok(()) => server::reply(&format!("{name} is at {:.1} {:.1} {:.1} now", at.x, at.y, at.z)),
                    Err(why) => server::refuse(&why),
                }
            }
            "delwarp" if place(name).is_none() => server::refuse(&format!("There is no warp called {name}")),
            "delwarp" => {
                storage::delete(&key(name));
                let _ = tell_names();
                server::reply(&format!("There is no {name} any more"));
            }
            _ if given.has("here") => {
                if let Some(at) = server::command_place() {
                    server::reply(&format!("{} is at {}", sender.name(), told(&CommandValue::Position(at))));
                }
            }
            _ => {
                let parts = given.parts();
                let values: Vec<String> = parts.iter().skip(1).filter_map(|p| given.value(p)).map(told).collect();
                server::reply(&format!("{}: {}", parts[0], values.join(" and ")));
            }
        }
        Outcome::Allow
    }

    /// Only `/parts text` has parts the server asks a plugin about.
    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        let words: &[&str] = if args.len() == 2 { &["hello", "good morning"] } else { &["everybody", "moon"] };
        Some(words.iter().map(|w| w.to_string()).collect())
    }
}

flint_plugin::export!(Warps);
