//! Graves: what a player had when they died waits for them where it happened.
//!
//! In place of items on the ground there is a gravestone (`on_player_drops`), a block of this
//! plugin's own that holds what lay there. A click looks into it, and breaking it gives back all
//! at once, with the experience (`on_block_drops`). For an hour only the one who died may do
//! either.
//!
//! `/soulbound` binds the item in your hand to you, for three levels: it does not go into the grave,
//! you have it as you come back.
//!
//! And the ground is respected: no tree grows near a grave (`on_tree_grow`), and the undead that
//! are killed near one leave a candle for it and twice the experience (`on_entity_drops`).

use flint_plugin::prelude::*;
use flint_plugin::{color, storage, warn};

const GRAVE: &str = "graves:grave";
const BOUND: &str = "§7Soulbound";
/// Levels a bond costs.
const PRICE: i32 = 3;
/// For how many ticks a grave is only for the one who lies there: an hour.
const PRIVATE: u64 = 72_000;
/// What a gravestone may take the place of.
const FREE: [&str; 11] = ["air", "cave_air", "void_air", "water", "lava", "short_grass", "tall_grass", "fern", "snow", "fire", "vine"];
const UNDEAD: [&str; 5] = ["zombie", "husk", "drowned", "skeleton", "stray"];

#[derive(Clone)]
struct Grave {
    at: BlockPos,
    /// The UUID and the name of who died.
    uuid: String,
    name: String,
    experience: u32,
    dug: u64,
}

impl Grave {
    fn key(at: BlockPos) -> String {
        format!("grave/{} {} {} {}", at.dimension.id(), at.x, at.y, at.z)
    }

    fn save(&self) -> Result<(), Error> {
        storage::set(&Self::key(self.at), format!("{} {} {} {}", self.uuid, self.experience, self.dug, self.name))
    }

    fn load(key: &str) -> Option<Grave> {
        let mut place = key.strip_prefix("grave/")?.split(' ');
        let dimension = Dimension::named(place.next()?)?;
        let mut number = || place.next()?.parse::<i32>().ok();
        let at = BlockPos::in_dimension(dimension, number()?, number()?, number()?);
        let saved = storage::get(key)?;
        let mut parts = saved.splitn(4, ' ');
        let uuid = parts.next()?.to_string();
        let (experience, dug) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some(Grave { at, uuid, name: parts.next()?.to_string(), experience, dug })
    }

    /// Whether this player may have what is in it.
    fn is_for(&self, p: &Player) -> bool {
        p.uuid == self.uuid || p.op_level >= 2 || server::game_time() >= self.dug + PRIVATE
    }
}

struct Graves(Vec<Grave>);

impl Graves {
    /// A grave at most this many blocks from there. Those that are no more (somebody took them
    /// away with a command, or in creative mode, where blocks drop nothing) are forgotten.
    fn near(&mut self, pos: BlockPos, blocks: i32) -> Option<&Grave> {
        let is_near = |g: &Grave| g.at.dimension == pos.dimension && [g.at.x - pos.x, g.at.y - pos.y, g.at.z - pos.z].iter().all(|d| d.abs() <= blocks);
        self.0.retain(|g| {
            let stands = !is_near(g) || server::block(g.at).starts_with(GRAVE);
            if !stands {
                storage::delete(&Grave::key(g.at));
            }
            stands
        });
        self.0.iter().find(|g| is_near(g))
    }

    /// Whether they are kept from a grave (and told so).
    fn closed_to(&mut self, p: &Player, pos: BlockPos) -> bool {
        let Some(g) = self.near(pos, 0).filter(|g| !g.is_for(p)) else { return false };
        p.send_action_bar(&format!("{}Here lies {}. Let them rest.", color::GRAY, g.name));
        true
    }

    /// Put up a grave with these things in it, at the first free place near where they died.
    fn dig(&mut self, p: &Player, items: &[ItemStack], experience: u32) -> Result<BlockPos, String> {
        let feet = p.location.block();
        let free = |pos: &BlockPos| {
            let block = server::block(*pos);
            let name = block.trim_start_matches("minecraft:");
            FREE.contains(&name.split('[').next().unwrap_or(name))
        };
        let around = (0..4).flat_map(|up| [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dz)| feet.offset(dx, up, dz)));
        let at = around.into_iter().find(free).ok_or("there is no room for a grave")?;
        server::set_block(at, &format!("{GRAVE}[facing={}]", p.facing().name()))?;
        for (slot, item) in items.iter().enumerate() {
            if let Err(e) = server::set_container_slot(at, slot as u32, Some(item)) {
                // (Nothing is lost: it all falls as it always did.)
                server::set_block(at, "minecraft:air")?;
                return Err(e.into());
            }
        }
        let grave = Grave { at, uuid: p.uuid.clone(), name: p.name.clone(), experience, dug: server::game_time() };
        grave.save()?;
        self.0.push(grave);
        Ok(at)
    }
}

fn bind(p: &Player) -> Result<String, String> {
    let Some(mut item) = p.held_item.clone() else { return Err("Hold what you want to keep.".into()) };
    if item.lore.iter().any(|l| l == BOUND) {
        return Err("That is yours for good already.".into());
    }
    if p.level < PRICE && p.game_mode != GameMode::Creative {
        return Err(format!("A bond takes {PRICE} levels."));
    }
    item.lore.push(BOUND.into());
    server::set_slot(p.id, p.held_slot() as u8, Some(&item))?;
    if p.game_mode != GameMode::Creative {
        _ = server::set_experience(p.id, p.level - PRICE, 0.0);
    }
    Ok("Not even death will part you.".into())
}

impl Plugin for Graves {
    fn content() -> Content {
        Content::new()
            .model(
                CustomModel::new("gravestone", include_str!("../assets/gravestone.json"))
                    .texture("stone", include_bytes!("../assets/gravestone.png"))
                    .texture("front", include_bytes!("../assets/gravestone_front.png"))
                    .texture("earth", include_bytes!("../assets/grave_earth.png")),
            )
            .block(
                CustomBlock::new("grave", "Grave", include_bytes!("../assets/gravestone.png"))
                    .model("gravestone")
                    .turns(BlockTurn::Horizontal)
                    // Neither creepers nor hoppers get at what is in it.
                    .hardness(2.0)
                    .blast_resistance(1200.0)
                    .holds(BlockHolds::chest(6).takes([]).gives([]))
                    .drops_nothing(),
            )
    }

    fn enable() -> Result<Self, String> {
        Command::new("soulbound").description("Keep the item in your hand when you die").register()?;
        Ok(Graves(storage::keys("grave/").iter().filter_map(|k| Grave::load(k)).collect()))
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        match sender.player().ok_or("Only players have something to keep.".to_string()).and_then(bind) {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_player_drops(&mut self, player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
        let mut drops = drops.keep_if(|item| item.lore.iter().any(|l| l == BOUND));
        if !drops.items.is_empty() {
            match self.dig(&player, &drops.items, drops.experience) {
                Ok(at) => {
                    player.send_message(&format!("{}Your things wait for you at {} {} {}.", color::YELLOW, at.x, at.y, at.z));
                    (drops.items, drops.experience) = (Vec::new(), 0);
                }
                Err(why) => warn!("no grave for {}: {why}", player.name),
            }
        }
        PlayerDropsOutcome::Change(drops)
    }

    fn on_interact(&mut self, player: Player, _hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        if block.is_some_and(|at| self.closed_to(&player, at)) { Outcome::Cancel } else { Outcome::Allow }
    }

    fn on_block_break(&mut self, player: Player, pos: BlockPos, _block: String) -> Outcome {
        if self.closed_to(&player, pos) { Outcome::Cancel } else { Outcome::Allow }
    }

    /// A grave gives back the experience. (What it holds falls out by itself.)
    fn on_block_drops(&mut self, _player: Option<Player>, pos: BlockPos, block: String, mut drops: Drops) -> DropsOutcome {
        let Some(i) = self.0.iter().position(|g| g.at == pos).filter(|_| block.starts_with(GRAVE)) else { return DropsOutcome::Allow };
        drops.experience += self.0.remove(i).experience;
        storage::delete(&Grave::key(pos));
        DropsOutcome::Change(drops)
    }

    fn on_entity_drops(&mut self, entity: Entity, _killer: Option<i32>, mut drops: Drops) -> DropsOutcome {
        if !UNDEAD.contains(&entity.kind.trim_start_matches("minecraft:")) || self.near(entity.location.block(), 8).is_none() {
            return DropsOutcome::Allow;
        }
        drops.items.push(ItemStack::new("minecraft:candle", 1));
        drops.experience *= 2;
        DropsOutcome::Change(drops)
    }

    fn on_tree_grow(&mut self, player: Option<Player>, pos: BlockPos, _block: String, _blocks: Vec<BlockPos>) -> Outcome {
        if self.near(pos, 4).is_none() {
            return Outcome::Allow;
        }
        if let Some(p) = player {
            p.send_action_bar(&format!("{}Nothing grows near a grave.", color::GRAY));
        }
        Outcome::Cancel
    }
}

flint_plugin::export!(Graves);
