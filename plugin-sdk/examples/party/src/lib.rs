//! Particles of a plugin's own: confetti, smoke and lights that no game has.
//!
//! - A party popper (paper, string and gunpowder in the crafting grid, or `/party`) goes off when it is
//!   used: thirty scraps of paper fly out of it the way one looks, tumble and sink to the ground.
//!   They are one white particle in five colours. A puff of smoke that grows and fades stays behind.
//! - `/party lights` has lights dance around whoever asked for them for a minute, as bright at night as
//!   by day. `/party lights off` ends it.
//! - `/party fountain` has a fountain of sparks play in front of them, and `/party fountain 12` a higher one. That effect is a
//!   file, `assets/fountain.particle.json`, as Snowstorm makes them: how its sparks fly, grow and change their colour is
//!   written there, and players of both editions see it.

use flint_plugin::color;
use flint_plugin::prelude::*;
use flint_plugin::warn;
use std::collections::BTreeMap;

const POPPER: &str = "party:popper";
const PAPER: &str = "party:paper";
const PUFF: &str = "party:puff";
const LIGHT: &str = "party:light";
const FOUNTAIN: &str = "party:fountain";

/// What the paper is multiplied with, and the lights.
const COLOURS: [u32; 5] = [0xf0565a, 0xffd23f, 0x5ec962, 0x4aa8ff, 0xd66bff];
/// How many scraps are in a popper, of each colour.
const SCRAPS: u32 = 6;
/// How often lights appear, in ticks, and for how long.
const OFTEN: u32 = 5;
const MINUTE: u32 = 20 * 60;

#[derive(Default)]
struct Party {
    dice: Option<Dice>,
    /// Around whom lights dance, and for how many ticks more.
    lights: BTreeMap<i32, u32>,
}

/// A number from -1 to 1.
fn any(dice: &mut Dice) -> f64 {
    dice.between(-1000, 1000) as f64 / 1000.0
}

fn tinted(particle: &str, colour: u32) -> String {
    format!("{particle}{{color:{colour}}}")
}

impl Party {
    fn pop(&mut self, p: &Player) -> Result<(), String> {
        let dice = self.dice.get_or_insert_with(|| Dice::at(0, 0, 0, 0));
        let way = p.location.direction();
        // In front of their eyes, where the hand holds it.
        let mouth = p.location.offset(way.x * 0.7, 1.4 + way.y * 0.7, way.z * 0.7);
        for colour in COLOURS {
            let paper = tinted(PAPER, colour);
            for _ in 0..SCRAPS {
                // With a count of 0 there is one, and it flies this way.
                let to = Vec3 { x: way.x + any(dice) * 0.35, y: way.y + 0.25 + any(dice) * 0.35, z: way.z + any(dice) * 0.35 };
                let speed = 0.35 + any(dice) as f32 * 0.15;
                server::spawn_particle(&paper, mouth, 0, to, speed, None)?;
            }
        }
        server::spawn_particle(PUFF, mouth, 5, Vec3 { x: 0.1, y: 0.1, z: 0.1 }, 0.01, None)?;
        server::play_sound("minecraft:entity.firework_rocket.blast", mouth, 1.0, 1.4, None);
        Ok(())
    }
}

impl Plugin for Party {
    fn content() -> Content {
        // The picture of the paper is eight, one below the other: a scrap that turns over and over.
        let paper = CustomParticle::new("paper", include_bytes!("../assets/paper.png")).size(0.18).life(50, 90).gravity(0.012).drag(0.09).spin(6.0);
        let puff = CustomParticle::new("puff", include_bytes!("../assets/puff.png")).size(0.3).end_size(0.9).life(16, 26).gravity(-0.002).drag(0.05).fades();
        let light = CustomParticle::new("light", include_bytes!("../assets/light.png")).size(0.22).end_size(0.05).life(30, 50).gravity(-0.0006).glows().fades();
        Content::new()
            .item(CustomItem::new("popper", "Party Popper", include_bytes!("../assets/popper.png")).max_stack(16))
            .recipe(CustomRecipe::shapeless("popper", &["minecraft:paper", "minecraft:string", "minecraft:gunpowder"]).makes(POPPER, 2))
            .particle(paper)
            .particle(puff)
            .particle(light)
            .particle(CustomParticle::from_file("fountain", include_bytes!("../assets/sparks.png"), include_bytes!("../assets/fountain.particle.json")))
    }

    fn enable() -> Result<Self, String> {
        Command::new("party")
            .description("Party poppers, lights that dance around you, or a fountain")
            .permission("party.party")
            .form([])
            .form([part::word("lights")])
            .form([part::word("lights"), part::word("off")])
            .form([part::word("fountain")])
            .form([part::word("fountain"), part::whole("high", 2..=20)])
            .register()?;
        server::schedule(OFTEN, OFTEN);
        Ok(Party::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let Some(p) = sender.player().cloned() else {
            server::reply("A party is for players");
            return Outcome::Allow;
        };
        let given = Command::given();
        let said = if given.has("off") {
            self.lights.remove(&p.id);
            "The lights are out"
        } else if given.has("lights") {
            self.lights.insert(p.id, MINUTE);
            "Lights dance around you for a minute"
        } else if given.has("fountain") {
            // How fast they fly up is a variable of the file's: twice the height times the fall.
            let speed = (2.0 * 9.0 * given.whole("high").unwrap_or(3) as f32).sqrt();
            let way = p.location.direction();
            let there = p.location.offset(way.x * 4.0, 0.1, way.z * 4.0);
            if let Err(e) = server::spawn_particle(&format!("{FOUNTAIN}{{variables:{{high:{speed}}}}}"), there, 1, Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 0.0, None) {
                warn!("no fountain: {e}");
            }
            "A fountain plays in front of you"
        } else if p.give(POPPER, 3).is_ok() {
            "Three party poppers: use one to let it off"
        } else {
            "The poppers are all gone"
        };
        server::reply(&format!("{}{said}", color::GOLD));
        Outcome::Allow
    }

    fn on_interact(&mut self, player: Player, _hand: Hand, item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        if item.is_none_or(|i| i.id != POPPER) {
            return Outcome::Allow;
        }
        if let Err(e) = self.pop(&player) {
            warn!("no confetti: {e}");
        }
        if player.game_mode != GameMode::Creative {
            server::take_item(player.id, POPPER, 1);
        }
        Outcome::Cancel
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        let dice = self.dice.get_or_insert_with(|| Dice::at(0, 0, 0, 0));
        self.lights.retain(|id, left| {
            let Some(p) = server::get_player(*id) else { return false };
            let light = tinted(LIGHT, *dice.pick(&COLOURS));
            _ = server::spawn_particle(&light, p.location.offset(0.0, 1.2, 0.0), 2, Vec3 { x: 1.4, y: 0.6, z: 1.4 }, 0.012, None);
            *left = left.saturating_sub(OFTEN);
            *left > 0
        });
        Outcome::Allow
    }
}

flint_plugin::export!(Party);
