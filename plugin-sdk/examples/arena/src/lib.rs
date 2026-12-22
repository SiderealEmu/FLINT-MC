//! Worlds a plugin makes while the server runs, and removes again.
//!
//! - `/arena` takes you into the arena, a world with nothing in it but a floor of glass that
//!   the plugin lays the first time somebody asks;
//! - `/arena new` throws that world away, with everything that was built or dropped in it, and
//!   makes another;
//! - `/wild <seed>` takes you into a world like the overworld, but of that seed;
//! - `/wild end` throws it away;
//! - `/leave` takes you back to where you were.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage, warn};

/// How far the floor reaches from the middle, and how high it lies.
const FLOOR: i32 = 20;
const HEIGHT: i32 = 64;

#[derive(Default)]
struct Arena {
    /// Who wants to go into the arena as soon as its floor is there.
    waiting: Vec<i32>,
    /// The task that waits for the old arena to go.
    again: Option<u32>,
}

fn home_key(p: &Player) -> String {
    format!("home:{}", p.uuid)
}

impl Arena {
    /// The arena, made if it is not there, with its chunks asked for: nobody may be in it, and
    /// `on_chunks_ready` goes on when they are there.
    fn prepare() -> Result<(), String> {
        let world = NewWorld::empty("arena").open()?;
        server::hold_chunks(&world.chunks((-FLOOR, -FLOOR), (FLOOR, FLOOR)))
    }

    /// Send a player into one of the plugin's worlds, and remember where they were.
    fn go(&self, p: &Player, to: Location) -> Result<(), String> {
        let from = p.location;
        if !from.dimension.id().starts_with("arena:") {
            storage::set(&home_key(p), format!("{} {} {} {}", from.dimension.id(), from.x, from.y, from.z))?;
        }
        p.teleport(to);
        Ok(())
    }

    fn command(&mut self, p: &Player, command: &str, args: &[&str]) -> Result<Option<String>, String> {
        Ok(Some(match (command, args) {
            ("arena", []) => {
                self.waiting.push(p.id);
                Arena::prepare()?;
                return Ok(None);
            }
            ("arena", ["new"]) => {
                if let Some(old) = Dimension::named("arena:arena") {
                    old.remove()?;
                }
                // The name is free again when the old world is gone.
                self.waiting.push(p.id);
                self.again = Some(server::schedule(1, 0));
                "The arena is swept clean.".into()
            }
            ("wild", ["end"]) => {
                Dimension::named("arena:wild").ok_or("there is no wild world")?.remove()?;
                "The wild world is no more.".into()
            }
            ("wild", [seed]) => {
                let seed = seed.parse::<i64>().map_err(|_| format!("{seed} is not a seed"))?;
                let world = NewWorld::like("wild", Dimension::Overworld).seed(seed).open()?;
                // High up; whoever cannot fly falls slowly.
                p.add_effect("slow_falling", 60, 0);
                self.go(p, world.at(0.5, 200.0, 0.5))?;
                return Ok(None);
            }
            ("leave", []) => {
                let home = storage::get(&home_key(p)).ok_or("You have not been anywhere.")?;
                let parts: Vec<&str> = home.split(' ').collect();
                let [dimension, x, y, z] = parts[..] else { return Err("Nobody knows where you were.".into()) };
                let number = |s: &str| s.parse::<f64>().unwrap_or(0.0);
                // (That dimension may be gone by now too.)
                let dimension = Dimension::named(dimension).unwrap_or(Dimension::Overworld);
                p.teleport(dimension.at(number(x), number(y), number(z)));
                storage::delete(&home_key(p));
                return Ok(None);
            }
            _ => return Err("/arena [new], /wild <seed|end>, /leave".into()),
        }))
    }
}

impl Plugin for Arena {
    fn enable() -> Result<Self, String> {
        Command::new("arena").description("Into the arena, or a fresh one").usage("/arena [new]").register()?;
        Command::new("wild").description("Into a world of another seed").usage("/wild <seed|end>").register()?;
        Command::new("leave").description("Back to where you were").register()?;
        Ok(Arena::default())
    }

    fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) -> Outcome {
        let Some(world) = chunks.first().map(|c| c.dimension) else { return Outcome::Unhandled };
        // A new one has no floor yet. (Better to look than to write down that it was laid: the
        // server's owner can start with another world, and the plugin's notes stay.)
        if server::get_block(world.block(0, HEIGHT, 0)) == "minecraft:air" {
            if let Err(e) = server::fill_blocks(world.block(-FLOOR, HEIGHT, -FLOOR), world.block(FLOOR, HEIGHT, FLOOR), "minecraft:glass") {
                warn!("the arena has no floor: {e}");
            }
        }
        server::release_chunks(&chunks);
        for id in std::mem::take(&mut self.waiting) {
            if let Some(p) = server::get_player(id) {
                if let Err(e) = self.go(&p, world.at(0.5, HEIGHT as f64 + 1.0, 0.5)) {
                    p.send_message(&format!("{}{e}", color::RED));
                }
            }
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if self.again == Some(task) {
            self.again = None;
            if let Err(e) = Arena::prepare() {
                warn!("no new arena: {e}");
            }
        }
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("Only players can go anywhere.");
            return Outcome::Allow;
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match self.command(&p, &command, &args) {
            Ok(Some(line)) => server::reply(&line),
            Ok(None) => {}
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Arena);
