//! For duels: a sword larger than the game has, and blows of its own.
//!
//! - `/duel sword`: a greatsword. It is almost twice as large in the hand as the game's swords
//!   (`CustomItem::size_in_hand`), and a blow with it takes longer (`ToolSpec::swing`);
//! - its blows follow each other, from the right, from the left, and the third all the way round
//!   (`on_blow` and `Player::play`). One struck too early begins again;
//! - sneaking with it: you stand on guard until you get up (`Player::stop_playing`);
//! - `/duel bow`: you bow, as is proper.
//!
//! The animations are a file as Blockbench exports it. Bedrock players see them, and Java players
//! with the companion mod; other Java players see the movements named for them in `content`.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

const GREATSWORD: &str = "duel:greatsword";
/// Blows that belong together, and for how many ticks the next one may take.
const COMBO: [&str; 3] = ["slash", "backslash", "whirl"];
const PAUSE: u64 = 30;

#[derive(Default)]
struct Duel {
    /// Which blow comes next for whom, and when the last one was.
    combos: HashMap<i32, (usize, u64)>,
}

fn has_greatsword(p: &Player) -> bool {
    p.held_item.as_ref().is_some_and(|i| i.id == GREATSWORD)
}

impl Plugin for Duel {
    fn content() -> Content {
        Content::new()
            .item(
                CustomItem::new("greatsword", "Greatsword", include_bytes!("../assets/greatsword.png"))
                    .tool(ToolSpec::new(ToolKind::Sword, ToolTier::Iron).attack_damage(9.0).attack_speed(1.2).swing(ArmMotionKind::Whack, 10))
                    .size_in_hand(1.8)
                    .grip(0.15),
            )
            .recipe(CustomRecipe::shaped("greatsword", &["##", "##", "#/"]).key('#', "minecraft:iron_ingot").key('/', "minecraft:stick").makes(GREATSWORD, 1))
            .player_animations(
                include_str!("../assets/moves.animation.json"),
                &[("slash", PlainMove::Whack), ("backslash", PlainMove::Whack), ("whirl", PlainMove::Spin)],
            )
    }

    fn enable() -> Result<Self, String> {
        Command::new("duel").description("A greatsword, and how to greet").usage("/duel sword|bow").register()?;
        Ok(Duel::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can duel");
            return Outcome::Allow;
        };
        let done = match args.first().map(String::as_str) {
            Some("sword") => p.give(GREATSWORD, 1),
            Some("bow") => p.play("bow"),
            _ => return Outcome::Cancel,
        };
        if let Err(why) = done {
            server::reply(&format!("{}{why}", color::RED));
        }
        Outcome::Allow
    }

    fn on_blow(&mut self, player: Player, blow: Blow) -> Outcome {
        if !has_greatsword(&player) {
            return Outcome::Unhandled;
        }
        let now = server::current_tick();
        let (next, last) = self.combos.get(&player.id).copied().unwrap_or_default();
        // Too early or too late, and it begins again.
        let next = if blow.charge < 0.9 || now > last + PAUSE { 0 } else { next };
        self.combos.insert(player.id, ((next + 1) % COMBO.len(), now));
        _ = player.play(COMBO[next]);
        Outcome::Allow
    }

    fn on_toggle_sneak(&mut self, player: Player, sneaking: bool) -> Outcome {
        _ = if !sneaking {
            player.stop_playing()
        } else if has_greatsword(&player) {
            player.play("guard")
        } else {
            return Outcome::Unhandled;
        };
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.combos.remove(&player.id);
        Outcome::Unhandled
    }
}

flint_plugin::export!(Duel);
