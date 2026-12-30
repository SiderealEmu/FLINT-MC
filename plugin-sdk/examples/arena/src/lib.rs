//! Worlds a plugin makes while the server runs, and removes again.
//!
//! - `/arena` takes you into the arena, a world with nothing in it but a floor of glass that
//!   the plugin lays the first time somebody asks. It has rules of its own: it is noon there for
//!   good, and nobody loses what they carry, whatever it is elsewhere;
//! - `/arena new` throws that world away, with everything that was built or dropped in it, and
//!   makes another;
//! - `/match` begins a match for everybody who is in the arena: in a copy of it, as it is
//!   built by then, with two teams and a count of who struck down how many;
//! - `/match end` says who won and throws the copy away: the arena is as it was;
//! - `/wild <seed>` takes you into a world like the overworld, but of that seed;
//! - `/wild end` throws it away;
//! - `/leave` takes you back to where you were.

use flint_plugin::prelude::*;
use flint_plugin::{color, storage, warn};

/// How far the floor reaches from the middle, and how high it lies.
const FLOOR: i32 = 20;
const HEIGHT: i32 = 64;

/// What the match is counted by, and its teams.
const KILLS: &str = "arena.kills";
const TEAMS: [(&str, &str, TextColour, f64); 2] = [("arena.red", "Red", TextColour::Red, -8.0), ("arena.blue", "Blue", TextColour::Blue, 8.0)];

#[derive(Default)]
struct Arena {
    /// Who wants to go into the arena as soon as its floor is there.
    waiting: Vec<i32>,
    /// The task that waits for the old arena to go.
    again: Option<u32>,
    /// The match that is on.
    game: Option<Match>,
}

struct Match {
    world: Dimension,
    /// Who is to fight in it, by id: every other one is in the second team.
    players: Vec<i32>,
}

fn home_key(p: &Player) -> String {
    format!("home:{}", p.uuid)
}

/// What is another way in the arena than on the rest of the server. (Its copies have it as well.)
const RULES: [(&str, &str); 3] = [("advance_time", "false"), ("keep_inventory", "true"), ("spawn_mobs", "false")];

impl Arena {
    /// The arena, made if it is not there, with its chunks asked for: nobody may be in it, and
    /// `on_chunks_ready` goes on when they are there.
    fn prepare() -> Result<(), Error> {
        let world = NewWorld::empty("arena").open()?;
        for (rule, value) in RULES {
            server::set_game_rule(rule, Some(value), Some(world))?;
        }
        server::set_time_of_day(Some(6000), Some(world))?;
        server::hold_chunks(&world.chunks((-FLOOR, -FLOOR), (FLOOR, FLOOR)))
    }

    /// Begin a match with everybody who is in the arena, and who asked for it.
    fn begin(&mut self, asked: &Player) -> Result<String, String> {
        if self.game.is_some() {
            return Err("There is a match already: /match end".into());
        }
        let arena = Dimension::named("arena:arena").ok_or("There is no arena yet: /arena")?;
        let mut players: Vec<i32> = server::online_players().iter().filter(|p| p.location.dimension == arena).map(|p| p.id).collect();
        if !players.contains(&asked.id) {
            players.push(asked.id);
        }
        // Each match has a name of its own: the last one's world may still be on its way out.
        let name = (1..).map(|n| format!("match-{n}")).find(|n| Dimension::named(&format!("arena:{n}")).is_none()).expect("a free name");
        let world = NewWorld::copy(&name, arena).open()?;
        server::hold_chunks(&world.chunks((-FLOOR, -FLOOR), (FLOOR, FLOOR)))?;
        for (name, display, colour, _) in TEAMS {
            Team::new(name, display).colour(colour).no_friendly_fire().set()?;
        }
        // The game counts this one by itself.
        Objective::new(KILLS, "§6Kills").counting("playerKillCount").show(ScorePlace::Sidebar)?;
        let n = players.len();
        self.game = Some(Match { world, players });
        Ok(format!("A match for {n}."))
    }

    /// The copy is there: everybody to their corner.
    fn fight(&self, game: &Match) -> Result<(), String> {
        for (i, id) in game.players.iter().enumerate() {
            let Some(p) = server::get_player(*id) else { continue };
            let (team, _, _, x) = TEAMS[i % 2];
            p.join_team(team)?;
            p.set_score(KILLS, 0)?;
            self.go(&p, game.world.at(x, HEIGHT as f64 + 1.0, 0.5))?;
        }
        Ok(())
    }

    fn end(&mut self) -> Result<String, String> {
        let game = self.game.take().ok_or("There is no match")?;
        let scores = server::scores(KILLS);
        let sum = |team: &str| -> i32 {
            let members = server::team_members(team);
            scores.iter().filter(|(who, _)| members.contains(who)).map(|s| s.1).sum()
        };
        let (red, blue) = (sum(TEAMS[0].0), sum(TEAMS[1].0));
        let won = match red.cmp(&blue) {
            std::cmp::Ordering::Greater => "Red wins",
            std::cmp::Ordering::Less => "Blue wins",
            std::cmp::Ordering::Equal => "Nobody wins",
        };
        Arena::clear();
        for id in game.players {
            if let Some(p) = server::get_player(id).filter(|p| p.location.dimension == game.world) {
                self.home(&p)?;
            }
        }
        game.world.remove()?;
        Ok(format!("{won}, {red} to {blue}."))
    }

    /// The teams and the count are gone.
    fn clear() {
        TEAMS.iter().for_each(|t| _ = server::remove_team(t.0));
        server::remove_objective(KILLS);
    }

    /// Back to where a player was before.
    fn home(&self, p: &Player) -> Result<(), String> {
        let home = storage::get(&home_key(p)).ok_or("You have not been anywhere.")?;
        let parts: Vec<&str> = home.split(' ').collect();
        let [dimension, x, y, z] = parts[..] else { return Err("Nobody knows where you were.".into()) };
        let number = |s: &str| s.parse::<f64>().unwrap_or(0.0);
        // (That dimension may be gone by now too.)
        let dimension = Dimension::named(dimension).unwrap_or(Dimension::Overworld);
        p.teleport(dimension.at(number(x), number(y), number(z)));
        storage::delete(&home_key(p));
        Ok(())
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
                self.home(p)?;
                return Ok(None);
            }
            ("match", []) => self.begin(p)?,
            ("match", ["end"]) => self.end()?,
            _ => return Err("/arena [new], /match [end], /wild <seed|end>, /leave".into()),
        }))
    }
}

impl Plugin for Arena {
    fn enable() -> Result<Self, String> {
        Command::new("arena").description("Into the arena, or a fresh one").usage("/arena [new]").register()?;
        Command::new("wild").description("Into a world of another seed").usage("/wild <seed|end>").register()?;
        Command::new("leave").description("Back to where you were").register()?;
        Command::new("match").description("A match in a copy of the arena").usage("/match [end]").register()?;
        // Whatever match was on when the server stopped is over.
        for d in server::dimensions().iter().filter(|d| d.id.starts_with("arena:match-")) {
            d.dimension.remove()?;
            Arena::clear();
        }
        Ok(Arena::default())
    }

    fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) {
        let Some(world) = chunks.first().map(|c| c.dimension) else { return };
        if let Some(game) = self.game.as_ref().filter(|g| g.world == world) {
            if let Err(e) = self.fight(game) {
                warn!("the match does not begin: {e}");
            }
            server::release_chunks(&chunks);
            return;
        }
        // A new one has no floor yet. (Better to look than to write down that it was laid: the
        // server's owner can start with another world, and the plugin's notes stay.)
        if server::block(world.block(0, HEIGHT, 0)) == "minecraft:air" {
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
    }

    fn on_timer(&mut self, task: u32) {
        if self.again == Some(task) {
            self.again = None;
            if let Err(e) = Arena::prepare() {
                warn!("no new arena: {e}");
            }
        }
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
