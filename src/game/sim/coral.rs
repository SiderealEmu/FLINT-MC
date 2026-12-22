//! Coral, which dies out of water (`CoralBlock`, `CoralPlantBlock`, `CoralFanBlock`,
//! `CoralWallFanBlock`), sniffer eggs (`SnifferEggBlock`) and frogspawn (`FrogspawnBlock`).

use super::gameevent::GameCtx;
use super::interact::{Ib, ib};
use super::update::*;
use super::*;
use crate::data::behavior::WATER;
use crate::game::fluid;

/// `REGULAR_HATCH_TIME_TICKS`, and with moss below; the egg cracks twice on the way.
const HATCH_TICKS: u32 = 24000;
const BOOSTED_TICKS: u32 = 12000;

impl Sim {
    /// `scanForWater`: water in the block or next to it.
    fn coral_wet(&self, state: u16, p: P) -> bool {
        fluid::of(state).kind == WATER || (0..6).any(|d| fluid::of(self.bs(rel(p, d))).kind == WATER)
    }

    /// `tryScheduleDieTick`: dry coral has three to five seconds left.
    pub(super) fn coral_dries(&mut self, state: u16, p: P) {
        if !self.coral_wet(state, p) {
            self.schedule_block(p, kind::block(state), fastrand::u32(60..100), 0);
        }
    }

    pub(super) fn coral_tick(&mut self, state: u16, p: P) {
        if self.coral_wet(state, p) {
            return;
        }
        let mut dead = kind::default_state(&format!("dead_{}", registry().block_of(state).name));
        for key in ["waterlogged", "facing"] {
            if let Some(v) = registry().prop(state, key) {
                dead = kind::set_str(dead, key, v);
            }
        }
        self.set_block_flags(p, dead, fl::CLIENTS);
        if ib(state) == Ib::Coral && registry().prop(state, "facing").is_none() {
            // Mojang's Bedrock server puts the dead plant down with its sound.
            let pos = p.map(|c| c as f64 + 0.5);
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "place", extra: -1, state: dead, entity: "" });
        }
    }

    /// `SnifferEggBlock.onPlace`, also when it cracked further.
    pub(super) fn sniffer_egg_on_place(&mut self, state: u16, p: P) {
        let below = registry().block_index(self.bs(rel(p, DOWN)));
        let boosted = tags().block("sniffer_egg_hatch_boost").is_some_and(|t| t.contains(below));
        if boosted {
            let [x, y, z] = p;
            self.broadcast_near(p.map(|c| c as f64 + 0.5), 64.0, Event::LevelEvent { x, y, z, java: 3009, bedrock: 0, data: 0 });
            self.broadcast_near(p.map(|c| c as f64 + 0.5), 64.0, Event::BedrockLevelEvent { pos: p.map(|c| c as f32), id: 2034, data: crate::data::java_to_bedrock()[state as usize] as i32 });
        }
        self.game_event_at(GameEvent::BlockPlace, p, GameCtx { source: None, state: Some(state) });
        let time = if boosted { BOOSTED_TICKS } else { HATCH_TICKS } / 3;
        self.schedule_block(p, kind::block(state), time + fastrand::u32(0..300), 0);
    }

    /// `SnifferEggBlock.tick`: it cracks twice, then a snifflet comes out.
    pub(super) fn sniffer_egg_tick(&mut self, state: u16, p: P) {
        let hatch = kind::get_int(state, "hatch");
        let pitch = 0.9 + fastrand::f32() * 0.2;
        if hatch < 2 {
            self.play(p, "block.sniffer_egg.crack", "block.sniffer_egg.crack", 0.7, pitch);
            self.set_block_flags(p, kind::set_int(state, "hatch", hatch + 1), fl::CLIENTS);
            return;
        }
        self.play(p, "block.sniffer_egg.hatch", "block.sniffer_egg.hatch", 0.7, pitch);
        self.destroy_block_world(p, false, 512);
        let Some(ty) = mob::types::by_name("sniffer") else { return };
        let id = self.alloc_id();
        let mut m = mob::Mob::new(ty, id, p.map(|c| c as f64 + 0.5), mob::SpawnReason::Breeding);
        m.set_baby_age(-24000);
        // `wrapDegrees`.
        let yaw = fastrand::f32() * 360.0;
        m.yaw = if yaw >= 180.0 { yaw - 360.0 } else { yaw };
        self.add_mob(m);
    }

    /// Player placing a block of coral: it looks around for water once more
    /// (`CoralBlock.getStateForPlacement`; the plants do it in `onPlace`).
    pub(super) fn coral_block_placed(&mut self, p: P) {
        let state = self.bs(p);
        if ib(state) == Ib::CoralBlock {
            self.coral_dries(state, p);
        }
    }
}

impl Sim {
    /// `FrogspawnBlock.onPlace`: tadpoles come out after three to ten minutes.
    pub(super) fn frogspawn_on_place(&mut self, state: u16, p: P) {
        self.schedule_block(p, kind::block(state), fastrand::u32(3600..12000), 0);
    }

    /// `FrogspawnBlock.tick`: without water below it breaks, else two to five tadpoles hatch.
    pub(super) fn frogspawn_tick(&mut self, state: u16, p: P) {
        let alive = place::can_survive(&self.world, p[0], p[1], p[2], state);
        self.destroy_block_world(p, false, 512);
        if !alive {
            return;
        }
        self.play(p, "block.frogspawn.hatch", "block.frog_spawn.hatch", 1.0, 1.0);
        let Some(ty) = mob::types::by_name("tadpole") else { return };
        for _ in 0..fastrand::u32(2..6) {
            let at = || fastrand::f64().clamp(0.2, 0.8);
            let pos = [p[0] as f64 + at(), p[1] as f64 - 0.5, p[2] as f64 + at()];
            let id = self.alloc_id();
            let mut m = mob::Mob::new(ty, id, pos, mob::SpawnReason::Breeding);
            let yaw = fastrand::u32(1..361) as f32;
            m.yaw = if yaw >= 180.0 { yaw - 360.0 } else { yaw };
            m.persistent = true;
            self.add_mob(m);
        }
    }
}
