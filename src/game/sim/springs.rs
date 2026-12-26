//! Sulfur springs (vanilla `PotentSulfurBlock` and its block entity): potent sulfur under
//! one to four blocks of still water. The gas above the water makes everyone dizzy; over a
//! magma block the spring erupts now and then, over lava all the time, and throws whatever
//! is above it into the air.
//!
//! The clients draw the gas and the plume themselves from the block's state (a Java client
//! also throws its own player).

use super::gameevent::GameCtx;
use super::update::*;
use super::*;
use crate::data::behavior::WATER;
use crate::game::blockfx::{Drive, Fx};
use crate::game::collide::{self, Who};
use crate::game::effect::{self, Effect};
use crate::game::fluid;
use crate::game::mob::view;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::rand::Random;

/// `ALLOWED_WATER_BLOCKS_ABOVE`.
const MAX_WATER: i32 = 4;
const NAUSEA_TICKS: i32 = 80;
const GAS_RANGE: f64 = 3.0;
/// `GEYSER_SALT`.
const SALT: i64 = -904011478;

/// What a spring keeps between its ticks.
#[derive(Default)]
pub(in crate::game) struct Spring {
    /// Seconds it still waits or erupts; None until the saved number was read.
    left: Option<i32>,
    /// The tick the eruption began (`eruptionTick`).
    since: u64,
}

fn is_source(state: u16) -> bool {
    let f = fluid::of(state);
    f.kind == WATER && f.source
}

fn is_water_block(state: u16) -> bool {
    registry().block_of(state).name == "water"
}

/// `isGeyserPassableBlock`, seen from height `from`.
fn passable(state: u16, y: i32, from: i32) -> bool {
    registry().info(state).has(crate::data::blocks::flag::AIR) || is_water_block(state) || collide::boxes(state, [0, y, 0], &Who::thing(from as f64)).is_empty()
}

/// `validBlockState`: what a spring at `p` in state `state` is with what lies around it
/// now, and whether a new wait begins.
fn valid(world: &World, state: u16, p: P) -> (u16, bool) {
    let at = |y: i32| world.get_block(p[0], y, p[2]);
    let now = registry().prop(state, "potent_sulfur_state").unwrap_or("dry");
    let set = |s: &str| kind::set_str(state, "potent_sulfur_state", s);
    if !is_source(at(p[1] + 1)) {
        return (set("dry"), false);
    }
    let below = at(p[1] - 1);
    let fl = fluid::of(below);
    let still = fl.kind == 0 || fl.source;
    let tagged = |tag: &str| still && tags().block(tag).is_some_and(|t| t.contains(registry().block_index(below)));
    if tagged("causes_continuous_geyser_eruptions") {
        (set("continuous"), false)
    } else if tagged("causes_periodic_geyser_eruptions") {
        (if now == "erupting" { state } else { set("dormant") }, !matches!(now, "erupting" | "dormant"))
    } else {
        (set("wet"), false)
    }
}

fn player_box(p: &Player) -> physics::Aabb {
    p.bb()
}

/// `PotentSulfurBlock.getStateForPlacement`.
pub(in crate::game) fn placed(world: &World, state: u16, p: P) -> u16 {
    valid(world, state, p).0
}

impl Sim {
    /// `PotentSulfurBlock.updateShape`.
    pub(super) fn spring_update_shape(&mut self, state: u16, p: P) -> u16 {
        let (new, waits) = valid(&self.world, state, p);
        if waits {
            self.bx.springs.entry(p).or_default().left = Some(-1);
        }
        new
    }

    /// `PotentSulfurBlock.onPlace`: an eruption begins.
    pub(super) fn spring_on_place(&mut self, state: u16, p: P) {
        if self.world.block_entity(p[0], p[1], p[2]).is_none() {
            self.world.set_block_entity(p[0], p[1], p[2], "potent_sulfur", Compound::new());
        }
        let (java, bedrock) = match registry().prop(state, "potent_sulfur_state") {
            Some("erupting") => ("block.potent_sulfur.geyser_eruption", "geyser_eruption_start"),
            Some("continuous") => ("block.potent_sulfur.geyser_continuous_eruption", "geyser_continuous_eruption_start"),
            _ => return,
        };
        self.bx.springs.entry(p).or_default().since = self.game_time();
        let pos = p.map(|c| c as f64 + 0.5);
        self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: bedrock, extra: -1, state: 0, entity: "" });
        self.block_event(p, kind::block(state), 0, 0);
        self.play(p, java, "", 1.0, 1.0);
        self.game_event_at(GameEvent::BlockActivate, p, GameCtx { source: None, state: Some(state) });
    }

    pub(super) fn spring_replaced(&mut self, p: P) {
        self.bx.springs.remove(&p);
    }

    /// The block entity's server tick.
    pub(super) fn spring_tick(&mut self, p: P, state: u16) {
        let now = self.game_time();
        match registry().prop(state, "potent_sulfur_state") {
            Some("wet") => self.spring_gas(p, now),
            Some("dormant") => {
                self.spring_wait(p, state, now);
                self.spring_gas(p, now);
            }
            Some("erupting") => {
                self.spring_launch(p, "geyser_eruption_active", now);
                self.spring_wait(p, state, now);
            }
            Some("continuous") => self.spring_launch(p, "geyser_continuous_eruption_active", now),
            _ => {}
        }
    }

    /// `findNoxiousGasSourceBlock`: the first block above the water, if it is open and the
    /// water is no more than four deep.
    fn spring_top(&self, p: P) -> Option<P> {
        for y in p[1] + 1..=p[1] + MAX_WATER + 1 {
            let at = [p[0], y, p[2]];
            let s = self.bs(at);
            let open = passable(s, y, p[1]);
            if !is_source(s) || !is_water_block(s) && !open {
                return open.then_some(at);
            }
        }
        None
    }

    /// `SERVER_NAUSEA_EFFECT_TICKER`.
    fn spring_gas(&mut self, p: P, now: u64) {
        if now % 10 != 0 {
            return;
        }
        let Some(top) = self.spring_top(p) else { return };
        let [x, y, z] = top.map(|c| c as f64);
        let area = physics::Aabb { min: [x - 2.5, y, z - 2.5], max: [x + 3.5, y + 1.0, z + 3.5] };
        let nausea = Effect { ambient: true, ..Effect::new(effect::NAUSEA, NAUSEA_TICKS, 0) };
        let mut players: Vec<i32> = self.players.values().filter(|p| p.alive() && p.gamemode != 3 && player_box(p).intersects(&area)).map(|p| p.snap.id).collect();
        players.sort_unstable();
        for id in players {
            let pl = &self.players[&id];
            let eye = pl.eye();
            if self.gas_reaches(top, eye) {
                self.add_effect(id, nausea.clone());
            }
        }
        let near = self.mobs.list.near(&area).into_iter().filter(|m| !m.removed && !m.dead && m.t.has(mob::types::MobType::LIVING) && m.bb().intersects(&area));
        let mut mobs: Vec<(i32, [f64; 3])> = near.map(|m| (m.id, m.eye())).collect();
        mobs.sort_unstable_by_key(|m| m.0);
        for (id, eye) in mobs {
            if self.gas_reaches(top, eye) && self.plugin_mob_effect(id, &nausea, None) {
                self.with_mob(id, |m, _| mob::combat::add_effect(m, nausea.clone()));
            }
        }
    }

    /// `canBeReachedByNoxiousGas`: eyes over the same water, within three blocks.
    fn gas_reaches(&self, top: P, eye: [f64; 3]) -> bool {
        let at = eye.map(|c| c.floor() as i32);
        let mid = top.map(|c| c as f64 + 0.5);
        if !passable(self.bs(at), at[1], at[1] - 1) || (0..3).map(|a| (eye[a] - mid[a]).powi(2)).sum::<f64>() > GAS_RANGE * GAS_RANGE {
            return false;
        }
        let below = [eye[0], eye[1] - 1.0, eye[2]];
        is_source(self.bs(below.map(|c| c.floor() as i32))) && view::clip(&view::Region::new(&self.world), [mid[0], mid[1] - 1.0, mid[2]], below, false).is_none()
    }

    /// `SERVER_WAITING_COUNTDOWN_TICKER`: seconds until the next eruption or its end.
    fn spring_wait(&mut self, p: P, state: u16, now: u64) {
        if now % 20 != 0 {
            return;
        }
        let Some(top) = self.spring_top(p) else { return };
        let mut left = match self.bx.springs.get(&p).and_then(|s| s.left) {
            Some(c) => c,
            None => match self.world.block_entity(p[0], p[1], p[2]).as_ref().and_then(|be| be.get("countdown")) {
                Some(&Tag::Int(c)) => c,
                _ => -1,
            },
        };
        let dormant = registry().prop(state, "potent_sulfur_state") == Some("dormant");
        if left <= 0 {
            let water = top[1] - p[1] - 1;
            let mut r = Random::xoroshiro(self.world.seed() ^ SALT).fork_positional().at(p[0], p[1], p[2]);
            left = if dormant {
                10 * (water - 1) + r.next_int_between(15, 30)
            } else {
                r.next_int();
                water - 1 + r.next_int_between(1, 2)
            };
        }
        // (With no water above, an eruption may have no time at all.)
        left = (left - 1).max(0);
        self.bx.springs.entry(p).or_default().left = Some(left);
        let mut be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        be.insert("countdown", Tag::Int(left));
        self.world.set_block_entity_quiet(p[0], p[1], p[2], "potent_sulfur", be);
        if left == 0 {
            self.set_and_update(p, kind::set_str(state, "potent_sulfur_state", if dormant { "erupting" } else { "dormant" }));
            if !dormant {
                self.game_event_at(GameEvent::BlockDeactivate, p, GameCtx { source: None, state: Some(state) });
            }
        }
    }

    /// `LAUNCH_ENTITY_TICKER`: up to six blocks for every block of water, everything over
    /// the spring is pushed up until it is fast enough.
    fn spring_launch(&mut self, p: P, bedrock: &'static str, now: u64) {
        let Some(top) = self.spring_top(p) else { return };
        // The roar: Java clients make it themselves.
        let since = match self.bx.springs.entry(p).or_default() {
            s if s.since == 0 => {
                s.since = now;
                now
            }
            s => s.since,
        };
        if now > since && (now - since) % 40 == 0 {
            let pos = [top[0] as f64 + 0.5, top[1] as f64, top[2] as f64 + 0.5];
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: bedrock, extra: -1, state: 0, entity: "" });
        }
        let water = top[1] - p[1] - 1;
        let open = (0..6 * water).take_while(|i| passable(self.bs([p[0], p[1] + 1 + i, p[2]]), p[1] + 1 + i, p[1])).count();
        let [x, y, z] = p.map(|c| c as f64);
        // `expandTowards` by less than nothing reaches down instead.
        let reach = open as f64 - 1.0;
        let area = physics::Aabb { min: [x, y + 1.0 + reach.min(0.0), z], max: [x + 1.0, y + 2.0 + reach.max(0.0), z + 1.0] };
        let limit = 0.3f32 as f64 + water as f64 * 0.1;
        let push = 0.2f32 as f64;
        for (id, _) in self.entities_in_box(&area) {
            if let Some(e) = self.entities.get_mut(&id) {
                if e.vel[1] < limit {
                    e.vel[1] += push;
                }
            } else if let Some(m) = self.mobs.list.get_mut(&id) {
                if m.vel[1] > -0.5 {
                    m.fall_distance = m.fall_distance.min(1.0);
                }
                // What a player steers moves on their side.
                let steered = m.controller.is_some() && !m.controlled_by_mob;
                if !steered && m.vehicle.is_none() && !m.tagged("not_affected_by_geysers") && m.vel[1] < limit {
                    m.vel[1] += push;
                }
            }
        }
        for p in self.players.values_mut() {
            if p.alive() && p.gamemode != 3 && player_box(p).intersects(&area) {
                p.fall_distance = p.fall_distance.min(1.0);
                // (Its client pushes it up: Java's by itself, Bedrock's when told, each tick anew.)
                p.guard.geyser = now + 40;
                if p.snap.edition == Edition::Bedrock && !p.is_flying() && p.vehicle.is_none() {
                    p.send(Event::Fx(Fx::Driven { by: Drive::Geyser, ticks: 100 }));
                }
            }
        }
    }
}
