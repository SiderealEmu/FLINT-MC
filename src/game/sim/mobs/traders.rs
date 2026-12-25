//! The wandering trader spawner (vanilla `WanderingTraderSpawner`, one of the overworld's
//! custom spawners). Once a minute it takes a minute off a day-long countdown; when that
//! runs out it rolls its chance (25%, rising by 25 each day it fails, at most 75%) and
//! then one in ten to bring a trader near a random player: by the village's meeting point
//! if one is within 48 blocks, with two trader llamas on leads. The trader leaves after
//! 48000 ticks, wanders to that point and keeps within 16 blocks of it. The countdown
//! and the chance are the level's saved data `data/minecraft/wandering_trader.dat`.

use crate::data::blocks::registry;
use crate::game::mob::SpawnReason;
use crate::game::mob::kinds::wandering_trader;
use crate::game::mob::poi::{Kind, Occupancy};
use crate::game::mob::spawn::{biome_in, placement_ok};
use crate::game::mob::types;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::{BlockView, HM_MOTION_BLOCKING_NO_LEAVES, Region};
use crate::game::sim::Sim;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;

/// `tickDelay`: a minute between looks.
const TICK_DELAY: i32 = 1200;
/// `DEFAULT_SPAWN_DELAY`: a day between tries.
pub(in crate::game::sim) const SPAWN_DELAY: i32 = 24000;
const MIN_CHANCE: i32 = 25;
const MAX_CHANCE: i32 = 75;

/// The spawner's state: its minute count (not saved) and `WanderingTraderData`, read
/// from the world the first time it is needed.
pub(in crate::game::sim) struct TraderSpawner {
    tick_delay: i32,
    data: Option<TraderData>,
    dirty: bool,
}

impl Default for TraderSpawner {
    fn default() -> Self {
        TraderSpawner { tick_delay: TICK_DELAY, data: None, dirty: false }
    }
}

/// `WanderingTraderData`: "spawn_delay" and "spawn_chance".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game::sim) struct TraderData {
    pub spawn_delay: i32,
    pub spawn_chance: i32,
}

impl Default for TraderData {
    fn default() -> Self {
        TraderData { spawn_delay: SPAWN_DELAY, spawn_chance: MIN_CHANCE }
    }
}

impl TraderData {
    fn from_nbt(c: &Compound) -> TraderData {
        TraderData { spawn_delay: c.int("spawn_delay").map_or(SPAWN_DELAY, |v| v as i32), spawn_chance: c.int("spawn_chance").map_or(MIN_CHANCE, |v| v as i32) }
    }
    fn to_nbt(self) -> Compound {
        let mut c = Compound::new();
        c.insert("spawn_delay", Tag::Int(self.spawn_delay));
        c.insert("spawn_chance", Tag::Int(self.spawn_chance));
        c
    }
}

impl Sim {
    /// `getTraderData`: the saved countdown and chance (read once; vanilla's defaults for a
    /// world that has none).
    pub(in crate::game::sim) fn trader_data(&mut self) -> TraderData {
        if let Some(d) = self.mobs.traders.data {
            return d;
        }
        let path = self.world.dir.join("data/minecraft/wandering_trader.dat");
        let d = crate::world::read_gzip_nbt(&path).ok().and_then(|r| r.compound("data").map(TraderData::from_nbt)).unwrap_or_default();
        self.mobs.traders.data = Some(d);
        d
    }

    fn set_trader_data(&mut self, d: TraderData) {
        let t = &mut self.mobs.traders;
        if t.data != Some(d) {
            t.data = Some(d);
            t.dirty = true;
        }
    }

    /// Write the spawner's data if it changed (with the level's entities).
    pub(in crate::game::sim) fn save_trader_data(&mut self) {
        let Some(d) = self.mobs.traders.data.filter(|_| self.mobs.traders.dirty) else { return };
        match crate::world::write_saved_data(&self.world.dir, "wandering_trader", d.to_nbt()) {
            Ok(()) => self.mobs.traders.dirty = false,
            Err(e) => log::warn!("could not save the wandering trader data: {e}"),
        }
    }

    /// `WanderingTraderSpawner.tick`: in the overworld, every tick that mobs spawn
    /// (vanilla's custom spawners run with the `spawn_mobs` rule, players or not).
    pub(in crate::game::sim) fn tick_trader_spawner(&mut self) {
        if self.dim() != Dim::Overworld || !self.rules.bool("spawn_mobs") || !self.rules.bool("spawn_wandering_traders") {
            return;
        }
        self.mobs.traders.tick_delay -= 1;
        if self.mobs.traders.tick_delay > 0 {
            return;
        }
        self.mobs.traders.tick_delay = TICK_DELAY;
        let mut d = self.trader_data();
        d.spawn_delay -= TICK_DELAY;
        if d.spawn_delay <= 0 {
            d.spawn_delay = SPAWN_DELAY;
            let chance = d.spawn_chance;
            d.spawn_chance = (chance + 25).clamp(MIN_CHANCE, MAX_CHANCE);
            if fastrand::i32(0..100) <= chance && self.spawn_wandering_trader() {
                d.spawn_chance = MIN_CHANCE;
            }
        }
        self.set_trader_data(d);
    }

    /// `WanderingTraderSpawner.spawn`: true when done for the day (a trader came, or there
    /// is nobody to come to: vanilla counts that as done too).
    pub(in crate::game::sim) fn spawn_wandering_trader(&mut self) -> bool {
        // `getRandomPlayer`: any living player in the level.
        let players: Vec<[i32; 3]> = self
            .players
            .values()
            .filter(|p| p.alive())
            .map(|p| [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32])
            .collect();
        if players.is_empty() {
            return true;
        }
        let at = players[fastrand::usize(..players.len())];
        if fastrand::i32(0..10) != 0 {
            return false;
        }
        self.wandering_trader_near(at).is_some()
    }

    /// The rest of `spawn`, from the player's block: a trader (and its llamas) near the
    /// first meeting point within 48 blocks, else near the player. Its id, if it came.
    pub(in crate::game::sim) fn wandering_trader_near(&mut self, player: [i32; 3]) -> Option<i32> {
        let reference = self.mobs.poi.in_range(|k| k == Kind::Meeting, player, 48, Occupancy::Any).next().map_or(player, |r| r.pos);
        let at = self.trader_spawn_position(reference, 48)?;
        if !self.has_room_for_trader(at) {
            return None;
        }
        let world = self.world.clone();
        let region = Region::new(&world);
        if biome_in(region.biome(at[0], at[1], at[2]), "without_wandering_trader_spawns") {
            return None;
        }
        let trader = self.spawn_mob(ty::WANDERING_TRADER, [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5], SpawnReason::Event, None);
        let here = self.mobs.list.get(&trader)?.block_pos();
        for _ in 0..2 {
            // `tryToSpawnLlamaFor`: within 4 blocks of the trader, on its lead.
            if let Some(p) = self.trader_spawn_position(here, 4) {
                let llama = self.spawn_mob(ty::TRADER_LLAMA, [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], SpawnReason::Event, None);
                self.leash_to(llama, trader);
            }
        }
        let m = self.mobs.list.get_mut(&trader)?;
        wandering_trader::set_despawn_delay(m, 48000);
        wandering_trader::set_wander_target(m, Some(reference));
        m.home = Some((reference, 16));
        Some(trader)
    }

    /// `findSpawnPositionNear`: ten tries at a random column within `radius` (x and z), on
    /// its surface, where a trader may stand.
    fn trader_spawn_position(&self, reference: [i32; 3], radius: i32) -> Option<[i32; 3]> {
        let world = self.world.clone();
        let region = Region::new(&world);
        let t = types::get(ty::WANDERING_TRADER);
        for _ in 0..10 {
            let x = reference[0] + fastrand::i32(0..radius * 2) - radius;
            let z = reference[2] + fastrand::i32(0..radius * 2) - radius;
            let y = region.height(HM_MOTION_BLOCKING_NO_LEAVES, x, z);
            if placement_ok(t, &region, [x, y, z]) {
                return Some([x, y, z]);
            }
        }
        None
    }

    /// `hasEnoughSpace`: nothing solid in the 2 x 3 x 2 blocks from the spot up.
    fn has_room_for_trader(&self, p: [i32; 3]) -> bool {
        let world = self.world.clone();
        let region = Region::new(&world);
        let reg = registry();
        (0..=1).all(|dx| (0..=2).all(|dy| (0..=1).all(|dz| reg.shapes[reg.info(region.block(p[0] + dx, p[1] + dy, p[2] + dz)).shape as usize].is_empty())))
    }
}
