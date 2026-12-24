//! A village that keeps watch.
//!
//! - `/watchman` (operators): somebody who keeps watch, where you stand. A click on them has their
//!   news. On a phone a tap would hit them, so the button there says "Any news?"
//!   (`Entity::set_touch_button`);
//! - `/siege [omen]` (operators): a raid on the village you are in. Everybody hears of each wave, and
//!   those who fought get an emerald for each once it is won;
//! - who rings a bell calls everybody, but only every ten seconds: until then it stays silent for
//!   players (`on_bell`);
//! - at night note blocks are silent (`on_note`).

use flint_plugin::color;
use flint_plugin::prelude::*;

const NAME: &str = "§6Watchman";
/// Night, in the ticks of a day.
const NIGHT: std::ops::Range<u32> = 13_000..23_000;

#[derive(Default)]
struct Watchman {
    /// The timer that runs since somebody rang.
    rang: Option<u32>,
}

fn is_watchman(e: &Entity) -> bool {
    e.kind == "minecraft:mannequin" && e.name.as_deref() == Some(NAME)
}

fn hire(p: &Player) -> Result<String, String> {
    let who = Npc::new(NAME).watching(12.0).spawn(p.location)?;
    who.set_touch_button(Some("Any news?"))?;
    server::set_equipment(who.id, EquipmentSlot::MainHand, Some(&ItemStack::new("minecraft:lantern", 1)), Some(0.0))?;
    Ok("Somebody keeps watch here now".into())
}

fn news() -> String {
    match Raid::all(Dimension::Overworld).iter().find(|r| r.state == RaidState::Ongoing) {
        Some(r) if r.raiders.is_empty() => format!("They come! {} of {} waves are to come", r.waves - r.wave, r.waves),
        Some(r) => format!("{} raiders are out there, wave {} of {}", r.raiders.len(), r.wave, r.waves),
        None if NIGHT.contains(&server::time_of_day()) => "All is quiet. Go to bed!".into(),
        None => "All is quiet".into(),
    }
}

impl Plugin for Watchman {
    fn enable() -> Result<Self, String> {
        Command::new("watchman").description("Somebody who keeps watch").op_level(2).register()?;
        Command::new("siege").description("A raid on this village").op_level(2).form([]).form([part::whole("omen", 1..=5)]).register()?;
        Ok(Watchman::default())
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else { return Outcome::Cancel };
        let done = if command == "watchman" {
            hire(p)
        } else {
            let omen = args.first().and_then(|a| a.parse().ok()).unwrap_or(1);
            Raid::start(p.block_pos(), omen).map(|r| format!("A raid of {} waves is on its way", r.waves))
        };
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_interact_entity(&mut self, player: Player, entity: Entity, hand: Hand) -> Outcome {
        if !is_watchman(&entity) {
            return Outcome::Allow;
        }
        if hand == Hand::MainHand {
            player.send_message(&format!("{NAME}§r: {}", news()));
        }
        Outcome::Cancel
    }

    fn on_raid(&mut self, raid: Raid, step: RaidStep, player: Option<Player>) -> Outcome {
        match step {
            RaidStep::Starts => match player {
                Some(p) => server::broadcast(&format!("§c{} brought a raid upon us!", p.name)),
                None => server::broadcast("§cA siege begins!"),
            },
            RaidStep::Wave => server::broadcast(&format!("§cWave {} of {}: {} raiders", raid.wave, raid.waves, raid.raiders.len())),
            RaidStep::Won => {
                server::broadcast("§aThe village is safe");
                for hero in raid.heroes.iter().filter_map(|h| server::player_by_uuid(h)) {
                    _ = hero.give("minecraft:emerald", raid.waves as u8);
                }
            }
            RaidStep::Lost => server::broadcast("§4The village has fallen"),
            RaidStep::Stopped => server::broadcast("§7The raiders went home"),
        }
        Outcome::Allow
    }

    fn on_bell(&mut self, _bell: BlockPos, by: Option<Entity>) -> Outcome {
        // (Redstone and villagers may ring as they like.)
        let Some(who) = by.filter(Entity::is_player) else { return Outcome::Allow };
        if self.rang.is_some() {
            return Outcome::Cancel;
        }
        self.rang = Some(server::schedule(200, 0));
        server::broadcast(&format!("§e{} rings the bell!", who.name.unwrap_or_default()));
        Outcome::Allow
    }

    fn on_timer(&mut self, timer: u32) -> Outcome {
        if self.rang == Some(timer) {
            self.rang = None;
        }
        Outcome::Allow
    }

    fn on_note(&mut self, _block: BlockPos, _instrument: String, _note: u32, player: Option<Player>) -> Outcome {
        if !NIGHT.contains(&server::time_of_day()) {
            return Outcome::Allow;
        }
        if let Some(p) = player {
            p.send_action_bar("§7Hush, people sleep");
        }
        Outcome::Cancel
    }
}

flint_plugin::export!(Watchman);
