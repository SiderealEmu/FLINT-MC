//! Dried ghasts, ported from vanilla 26.4.1 `DriedGhastBlock`: in water they soak up a level
//! every 5000 ticks (scheduled from random ticks) and at level 3 a baby happy ghast hatches
//! facing the block's way; out of water they dry back down.

use super::update::*;
use super::*;

const HYDRATION_TICK_DELAY: u32 = 5000;

fn is_dried_ghast(state: u16) -> bool {
    registry().block_of(state).name == "dried_ghast"
}

fn hydration(state: u16) -> u8 {
    registry().prop(state, "hydration").and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn waterlogged(state: u16) -> bool {
    registry().prop(state, "waterlogged") == Some("true")
}

impl Sim {
    /// `DriedGhastBlock.randomTick`: wet or not yet dry, check again in 5000 ticks.
    pub(super) fn dried_ghast_random_tick(&mut self, state: u16, p: P) -> bool {
        if !is_dried_ghast(state) {
            return false;
        }
        let block = kind::block(state);
        if (waterlogged(state) || hydration(state) > 0) && !self.has_block_tick(p, block) {
            self.schedule_block(p, block, HYDRATION_TICK_DELAY, 0);
        }
        true
    }

    /// `DriedGhastBlock.tick`.
    pub(super) fn dried_ghast_tick(&mut self, state: u16, p: P) -> bool {
        if !is_dried_ghast(state) {
            return false;
        }
        let level = hydration(state);
        if !waterlogged(state) {
            if level > 0 {
                self.set_block_flags(p, kind::set_str(state, "hydration", &(level - 1).to_string()), fl::CLIENTS);
                self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(state));
            }
        } else if level < 3 {
            self.play(p, "block.dried_ghast.transition", "", 1.0, 1.0);
            self.set_block_flags(p, kind::set_str(state, "hydration", &(level + 1).to_string()), fl::CLIENTS);
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(state));
        } else {
            self.spawn_ghastling(p, state);
        }
        true
    }

    /// `DriedGhastBlock.spawnGhastling`: the block goes (its water stays), a baby happy
    /// ghast takes its place facing the block's way.
    fn spawn_ghastling(&mut self, p: P, state: u16) {
        self.set_block_flags(p, crate::game::fluid::of(state).legacy_block(), fl::ALL);
        let Some(ty) = crate::game::mob::types::by_name("happy_ghast") else { return };
        // `Direction.getYRot`: south 0, west 90, north 180, east 270.
        let yaw = match registry().prop(state, "facing") {
            Some("west") => 90.0,
            Some("north") => 180.0,
            Some("east") => 270.0,
            _ => 0.0,
        };
        let id = self.alloc_id();
        let pos = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
        // `EntityTypes.HAPPY_GHAST.create` + setBaby(true): no finalizeSpawn.
        let mut m = crate::game::mob::Mob::new(ty, id, pos, crate::game::mob::SpawnReason::Breeding);
        m.set_baby_age(-24000);
        m.yaw = yaw;
        m.head_yaw = yaw;
        m.body_yaw = yaw;
        self.add_mob(m);
        self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.ghastling.spawn", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        self.send_block_changes();
    }
}
