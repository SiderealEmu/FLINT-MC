//! Small things plugins do to what a player sees (plugin API 0.121): where a compass points, how far
//! they see, a view that shakes, the ghost of an elder guardian; and what land was made with, and
//! noises for sculk.

use super::*;
use crate::game::command_out::{CmdEvent, ForBedrock};
use crate::game::gameevent::GameEvent;
use crate::plugin as pl;
use crate::world::SpawnPoint;
use crate::world::worldgen::structure;

/// `ClientboundGameEventPacket.GUARDIAN_ELDER_EFFECT`.
const ELDER_GHOST: u8 = 10;

/// The view of a Java player that shakes: once in so many ticks, until the plugins' tick `until`.
pub struct Shaking {
    every: u64,
    until: u64,
}

impl Sim {
    pub(super) fn plug_compass(&mut self, id: i32, target: Option<pl::BlockPos>) {
        let to = target.map(|t| SpawnPoint { dim: game_dim(t.dimension), pos: [t.x, t.y, t.z], yaw: 0.0, pitch: 0.0 });
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Compass(to))));
        }
    }

    pub(super) fn plug_view_distance(&mut self, id: i32, chunks: Option<u32>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let own = chunks.map(|c| c as i32);
        if std::mem::replace(&mut p.own_view, own) != own {
            let p = &self.players[&id];
            p.send(self.distances_for(p));
        }
    }

    /// How far around players the chunks of a world are the real ones, at the most.
    pub(super) fn view_in(&self, w: &World) -> i32 {
        w.far_options().map_or(self.s.view_distance, |o| o.real_distance)
    }

    /// How far a player is shown the world, and how far of that it runs.
    pub(super) fn distances_for(&self, p: &Player) -> Event {
        Event::Distances { view: self.s.view_distance, sim: self.s.simulation_distance, own: p.own_view, set: self.cmd.view_set }
    }

    pub(super) fn plug_shake(&mut self, id: i32, strength: f32, ticks: u32) {
        self.plugins.shaking.remove(&id);
        let Some(p) = self.players.get(&id) else { return };
        match p.snap.edition {
            Edition::Bedrock => {
                let tell = |shake| p.send(Event::Cmd(Arc::new(CmdEvent::ForBedrock(shake))));
                // (Otherwise it adds up with what is left of the one before.)
                tell(ForBedrock::Shake { stop: true, intensity: 0.0, seconds: 0.0, turning: false });
                if ticks > 0 {
                    tell(ForBedrock::Shake { stop: false, intensity: strength, seconds: ticks as f32 / 20.0, turning: false });
                }
            }
            // One jerk is always as strong as another, and over in half a second.
            Edition::Java if ticks > 0 => {
                let every = if strength >= 2.0 {
                    3
                } else if strength >= 1.0 {
                    5
                } else {
                    9
                };
                self.plugins.shaking.insert(id, Shaking { every, until: self.tick + ticks as u64 });
            }
            Edition::Java => {}
        }
    }

    /// The next jerk for those who feel one.
    pub(super) fn plugin_shaking_tick(&mut self) {
        let now = self.tick;
        self.plugins.shaking.retain(|_, s| s.until > now);
        for (id, s) in &self.plugins.shaking {
            if (s.until - now) % s.every == 0
                && let Some(p) = self.players.get(id)
            {
                // (Each time from another side.)
                p.send(Event::HurtTilt { yaw: (now * 137 % 360) as f32 });
            }
        }
    }

    pub(super) fn plug_screen_effect(&mut self, id: i32, what: pl::ScreenEffect) {
        let Some(p) = self.players.get(&id) else { return };
        p.send(match what {
            pl::ScreenEffect::ElderGuardian => Event::GameEvent { event: ELDER_GHOST, value: 1.0 },
            pl::ScreenEffect::Totem => Event::Totem { id },
        });
    }

    pub(super) fn plug_structures_at(&mut self, at: pl::BlockPos) -> Vec<pl::StructureHere> {
        let d = game_dim(at.dimension);
        if !d.there() || self.worlds.opening(d) {
            return Vec::new();
        }
        let p = [at.x, at.y, at.z];
        let world = self.worlds.get(d);
        let found = world.with_sites(ChunkPos::of_block(at.x, at.z), |sites| {
            let there = sites.iter().filter(|s| s.holds(p)).map(|s| {
                let [low, high] = s.corners();
                pl::StructureHere {
                    id: plugins::namespaced(&structure::registry().defs[s.def].id),
                    low: plugins::api_pos(low, d),
                    high: plugins::api_pos(high, d),
                    in_piece: s.piece_at(p),
                }
            });
            there.collect()
        });
        found.unwrap_or_default()
    }

    pub(super) fn plug_vibration(&mut self, at: pl::Location, event: &str, by: Option<i32>) -> Result<(), String> {
        let ev = GameEvent::by_name(event).ok_or_else(|| format!("the game has no event {event:?}"))?;
        self.plug_enter(at.dimension)?;
        self.game_event(ev, [at.x, at.y, at.z], gameevent::GameCtx { source: by, state: None });
        Ok(())
    }
}
