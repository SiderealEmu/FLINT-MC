//! A treasure hunt that everybody plays on their own: what one player looks for, nobody else
//! sees.
//!
//! `/hunt` puts five blocks of gold round the player, which are only there on this player's
//! screen (`Player::show_block`), each with a light over it that is only there for them as well
//! (`Player::show_lights`), so that it is found at night, too. And words that float over the middle and that only they read
//! (`Entity::show_only_to`). A click on a block of gold finds it (`on_shown_block_click`), and the
//! words count along. Whoever has found all gets a gold ingot. `/hunt stop` ends it.
//!
//! The words are not kept with the world (`Entity::set_saved`), so none are left behind whatever
//! happens. Where the player went far away meanwhile they are put up again.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

const GOLD: &str = "minecraft:gold_block";
const LIGHT: u8 = 10;

/// Where the gold goes, from where the player stands.
const SPOTS: [(i32, i32); 5] = [(0, 4), (4, 1), (3, -4), (-3, -4), (-4, 1)];

struct Hunt {
    left: Vec<BlockPos>,
    /// Where the words go, and the UUID of the text display that shows them (its id changes when
    /// the player goes away and comes back).
    over: Location,
    words: String,
}

impl Hunt {
    /// Light up what is left, and have the words say how much that is.
    fn tell(&mut self, p: &Player) -> Result<(), String> {
        p.show_lights(self.left.iter().map(|gold| (gold.offset(0, 1, 0), LIGHT)))?;
        let text = format!("{{billboard:\"center\",text:\"{}\"}}", count(self.left.len()));
        if let Some(words) = server::entity_by_uuid(&self.words) {
            return server::merge_entity_data(words.id, &text);
        }
        let words = server::spawn_entity("minecraft:text_display", self.over, Some(&text))?;
        let words = server::get_entity(words).ok_or("the words are gone")?;
        words.show_only_to(&[&p.uuid])?;
        words.set_saved(false)?;
        self.words = words.uuid;
        Ok(())
    }

    fn end(&self) {
        if let Some(words) = server::entity_by_uuid(&self.words) {
            server::remove_entity(words.id);
        }
    }
}

#[derive(Default)]
struct Hunts {
    /// By the player's UUID.
    running: HashMap<String, Hunt>,
}

fn count(left: usize) -> String {
    format!("{left} block{} of gold to find", if left == 1 { "" } else { "s" })
}

/// The first free place above something to stand on, near the height the player is at.
fn ground(at: BlockPos) -> BlockPos {
    let solid = |p: BlockPos| server::get_block_info(&server::get_block(p)).is_some_and(|i| i.solid);
    (-3..=3).rev().map(|dy| at.offset(0, dy, 0)).find(|p| !solid(*p) && solid(p.offset(0, -1, 0))).unwrap_or(at)
}

fn start(p: &Player) -> Result<Hunt, String> {
    let middle = p.location.block();
    let left: Vec<BlockPos> = SPOTS.iter().map(|(dx, dz)| ground(middle.offset(*dx, 0, *dz))).collect();
    p.show_blocks(left.iter().copied(), Some(GOLD))?;
    let mut hunt = Hunt { left, over: p.location.offset(0.0, 2.6, 0.0), words: String::new() };
    hunt.tell(p)?;
    Ok(hunt)
}

impl Hunts {
    /// The hunt is over: its words go, and what is left of the gold.
    fn end(&mut self, p: &Player) -> bool {
        let Some(hunt) = self.running.remove(&p.uuid) else { return false };
        hunt.end();
        let _ = p.show_blocks(hunt.left, None);
        let _ = p.show_lights([]);
        true
    }
}

impl Plugin for Hunts {
    fn enable() -> Result<Self, String> {
        Command::new("hunt").description("Look for gold that only you can see").usage("/hunt [stop]").register()?;
        Ok(Hunts::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can look for gold");
            return Outcome::Allow;
        };
        match args.first().map(String::as_str) {
            None => {
                self.end(p);
                match start(p) {
                    Ok(hunt) => {
                        server::reply(&format!("{}{}. Click on them!", color::GOLD, count(hunt.left.len())));
                        self.running.insert(p.uuid.clone(), hunt);
                    }
                    Err(why) => server::reply(&format!("{}{why}", color::RED)),
                }
            }
            Some("stop") => server::reply(if self.end(p) { "The hunt is over" } else { "You are not looking for anything" }),
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_shown_block_click(&mut self, player: Player, pos: BlockPos, _block: String, _attack: bool) -> Outcome {
        let Some(hunt) = self.running.get_mut(&player.uuid) else { return Outcome::Allow };
        let Some(i) = hunt.left.iter().position(|p| *p == pos) else { return Outcome::Allow };
        hunt.left.remove(i);
        let _ = player.show_block(pos, None);
        player.play_sound("minecraft:entity.experience_orb.pickup");
        let left = hunt.left.len();
        if left > 0 {
            let _ = hunt.tell(&player);
        } else {
            self.end(&player);
            let _ = player.give("minecraft:gold_ingot", 1);
            player.send_message(&format!("{}You have found all the gold!", color::GOLD));
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.end(&player);
        Outcome::Allow
    }
}

flint_plugin::export!(Hunts);
