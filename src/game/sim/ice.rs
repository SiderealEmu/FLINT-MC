//! Ice that cracks (`CrackingIceBlock`): frosted ice, which melts by itself, and brittle
//! ice, which breaks under who stands on it.

use super::gameevent::GameCtx;
use super::interact::{Ib, ib};
use super::update::*;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::kind;

const MAX_AGE: i32 = 3;
/// `BrittleIceBlock.getTickDelay`.
const BRITTLE_DELAY: u32 = 24;

fn age(state: u16) -> i32 {
    kind::get_int(state, "age")
}

impl Sim {
    /// `FrostedIceBlock.onPlace`, also when it only cracked further.
    pub(super) fn frosted_ice_on_place(&mut self, state: u16, p: P) {
        self.schedule_block(p, kind::block(state), fastrand::u32(60..=120), 0);
    }

    /// `FrostedIceBlock.tick`: it cracks in the light, sooner at the edge.
    pub(super) fn frosted_ice_tick(&mut self, state: u16, p: P) {
        let light = || {
            if self.dim() == crate::world::dim::Dim::End { self.world.block_light(p[0], p[1], p[2]) as i32 } else { self.max_local_raw_brightness(p) }
        };
        let cracks = (fastrand::u32(0..3) == 0 || self.few_alike(state, p, 4)) && light() > 11 - age(state) - registry().info(state).dampening as i32;
        if cracks && self.crack_ice(state, p) {
            self.propagate_melting(state, p);
        } else {
            self.schedule_block(p, kind::block(state), fastrand::u32(20..=40), 0);
        }
    }

    /// `FrostedIceBlock.neighborChanged`: one left alone melts at once.
    pub(super) fn frosted_ice_neighbor_changed(&mut self, state: u16, p: P, block: u16) {
        if block == kind::block(state) && self.few_alike(state, p, 2) {
            self.melt_ice(p);
        }
    }

    /// Fewer than `limit` of the six blocks around are this kind of ice.
    fn few_alike(&self, state: u16, p: P, limit: usize) -> bool {
        (0..6).filter(|&d| kind::block(self.bs(rel(p, d))) == kind::block(state)).count() < limit
    }

    /// `slightlyMelt`: one crack more; true when that was the last.
    fn crack_ice(&mut self, state: u16, p: P) -> bool {
        let brittle = ib(state) == Ib::BrittleIce;
        if age(state) >= MAX_AGE {
            if brittle {
                self.destroy_block_world(p, false, 512);
            } else {
                self.melt_ice(p);
            }
            return true;
        }
        self.set_block_flags(p, kind::set_int(state, "age", age(state) + 1), fl::CLIENTS);
        if brittle {
            let pos = p.map(|c| c as f64 + 0.5);
            self.broadcast_near(pos, 16.0, Event::Sound { java: "block.brittle_ice.crack", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
            if age(state) == 0 {
                let [x, y, z] = p;
                self.broadcast_near(pos, 64.0, Event::LevelEvent { x, y, z, java: 2014, bedrock: 0, data: state as i32 });
            }
        }
        self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: None, state: Some(state) });
        false
    }

    /// `propagateMelting`: the same ice around cracks too.
    fn propagate_melting(&mut self, state: u16, p: P) {
        for d in 0..6 {
            let n = rel(p, d);
            let s = self.bs(n);
            if kind::block(s) == kind::block(state) && !self.crack_ice(s, n) {
                let delay = if ib(state) == Ib::BrittleIce { BRITTLE_DELAY } else { fastrand::u32(20..=40) };
                self.schedule_block(n, kind::block(s), delay, 0);
            }
        }
    }

    /// `BrittleIceBlock.stepOn`: a player's or a mob's weight, once every 24 ticks.
    pub(super) fn brittle_ice_step(&mut self, p: P, by: i32) {
        let state = self.bs(p);
        if ib(state) != Ib::BrittleIce || self.has_block_tick(p, kind::block(state)) {
            return;
        }
        let breaks = if self.players.contains_key(&by) {
            !self.under_spawn_protection(by, p)
        } else {
            self.rules.bool("mob_griefing") && self.mobs.list.get(&by).is_some_and(|m| m.t.has(mob::types::MobType::LIVING) && !m.tagged("does_not_break_brittle_ice"))
        };
        if breaks {
            if self.crack_ice(state, p) {
                self.propagate_melting(state, p);
            }
            self.schedule_block(p, kind::block(state), BRITTLE_DELAY, 0);
        }
    }

    /// `ReplaceDisk`, for Frost Walker and sulfur cubes with blue ice inside: still water
    /// less than `r` blocks around the block under `feet` freezes.
    pub(super) fn freeze_disk(&mut self, by: i32, feet: [f64; 3], r: i32) {
        let (cx, y, cz) = (feet[0].floor() as i32, feet[1].floor() as i32 - 1, feet[2].floor() as i32);
        let ice = kind::default_state("frosted_ice");
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                let p = [x, y, z];
                if (x as f64 + 0.5 - feet[0]).powi(2) + (z as f64 + 0.5 - feet[2]).powi(2) >= (r * r) as f64
                    || self.bs(p) != kind::default_state("water")
                    || !registry().info(self.bs(rel(p, UP))).has(flag::AIR)
                    || self.obstructed(p, ice)
                {
                    continue;
                }
                if self.set_block_flags(p, ice, fl::ALL) {
                    self.game_event_at(GameEvent::BlockPlace, p, GameCtx { source: Some(by), state: None });
                }
            }
        }
    }

    /// `!isUnobstructed`: someone, a vehicle, a crystal, a falling block or lit TNT is where
    /// the block's shape would be.
    pub(super) fn obstructed(&self, p: P, state: u16) -> bool {
        use mob::types_gen::{base, id as ty};
        let reg = registry();
        let boxes = &reg.shapes[reg.info(state).shape as usize];
        // `CollisionContext.placementContext`: scaffolding and powder snow go anywhere.
        if boxes.is_empty() || reg.info(state).has(flag::SHAPE_BY_ENTITY) {
            return false;
        }
        let at = |b: &[f32; 6], o: usize| [0, 1, 2].map(|i| p[i] as f64 + b[i + o] as f64);
        let hits = |bb: &Aabb| boxes.iter().any(|b| Aabb { min: at(b, 0), max: at(b, 3) }.intersects(bb));
        let far = |q: &[f64; 3]| (0..3).any(|i| (q[i] - p[i] as f64).abs() > 24.0);
        self.players.values().any(|o| {
            let pos = [o.snap.pos.x, o.snap.pos.y, o.snap.pos.z];
            !o.dead && o.gamemode != 3 && !far(&pos) && hits(&Aabb::at(pos, PLAYER_WIDTH, PLAYER_HEIGHT))
        }) || self.mobs.list.values().any(|m| {
            !far(&m.pos)
                && !m.removed
                && (m.t.has(mob::types::MobType::LIVING) && !mob::decor::stand::is_marker(m) || m.t.is_a(base::VEHICLEENTITY) || m.ty == ty::END_CRYSTAL)
                && hits(&m.bb())
        }) || self.entities.values().any(|e| matches!(e.body, Body::Falling(_) | Body::Tnt(_)) && !far(&e.pos) && hits(&Aabb::at(e.pos, 0.98, 0.98)))
    }
}
