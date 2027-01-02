//! What the blocks and fluids on a player's way do to them (`Entity.applyEffectsFromBlocks`,
//! `ServerPlayer.fallDamageResettingHack`): the way is every move the client made since the
//! last tick and the one the server made with its own copy (sim/player_motion.rs), axis by
//! axis, as for everything else (mob/way.rs).
//!
//! Burning, breath and walls, which do not follow the way, are in sim/environment.rs.

use super::environment::{FIRE_IMMUNE_TICKS, freeze_for, ignite_for, set_fire};
use super::player_moves::Went;
use super::*;
use crate::game::combat::Footing;
use crate::game::DamageKind;
use crate::game::fluid;
use crate::game::mob::blocks::{Special, special};
use crate::game::mob::fluid as mfluid;
use crate::game::mob::motion;
use crate::game::mob::view::{BlockView, Region};
use crate::game::mob::way::{self, Deed, Effects, Kind as EffectKind, Met, Move};
use crate::game::player::PortalKind;

type P = [i32; 3];

/// Moves further than this in one packet are not walked, flown or fallen.
const TOO_FAR: f64 = 64.0;

/// How deep a player is in water and lava, and how the currents push them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Contact {
    pub water: f64,
    pub lava: f64,
    pub push: [f64; 3],
}

/// Whether a block may do anything when a player stands on it (`Block.stepOn`).
pub(super) fn minds_steps(s: u16) -> bool {
    matches!(special(s), Special::Magma | Special::TurtleEgg | Special::Sculk | Special::BrittleIce | Special::Slime) || super::redstone_ore::is_redstone_ore(s)
}

impl Player {
    /// `ServerPlayer.resetFallDistance`.
    pub(super) fn end_fall(&mut self) {
        let far = std::mem::take(&mut self.fall_distance);
        self.fell = Some(self.fell.filter(|f| *f > 0.0).unwrap_or(far));
        if let Some(good) = &mut self.guard.good {
            good.fell = 0.0;
        }
    }

    /// `Player.makeStuckInBlock`: the next move comes only so far, and the fall is over.
    fn stuck_in(&mut self, by: [f64; 3]) {
        if !self.is_flying() {
            self.end_fall();
            self.env.held = by;
        }
        if self.impulse_grace == 0 {
            self.impulse_at = None;
        }
    }

    /// What `stuckSpeedMultiplier` does to a move: it is that much shorter, once, and leaves
    /// no speed.
    pub(super) fn held_back(&mut self, d: [f64; 3]) -> Option<[f64; 3]> {
        let by = std::mem::take(&mut self.env.held);
        if by == [0.0; 3] {
            return None;
        }
        self.melee.server_vel = [0.0; 3];
        Some([d[0] * by[0], d[1] * by[1], d[2] * by[2]])
    }

    /// `addMovementThisTick`. Being put somewhere else forgets the moves before it.
    pub(super) fn record_move(&mut self, m: Move) {
        let placed = self.placed.load(std::sync::atomic::Ordering::Relaxed);
        if self.env.moves_since != placed {
            self.env.moves_since = placed;
            self.env.moves.clear();
        }
        way::record(&mut self.env.moves, m);
    }

    /// The moves since the last tick, as far as they still count.
    pub(super) fn moves_now(&self) -> &[Move] {
        if self.env.moves_since == self.placed.load(std::sync::atomic::Ordering::Relaxed) { &self.env.moves } else { &[] }
    }

    /// The moves since the last tick.
    fn take_moves(&mut self) -> Vec<Move> {
        let mut moves = std::mem::take(&mut self.env.moves);
        if self.env.moves_since != self.placed.load(std::sync::atomic::Ordering::Relaxed) {
            moves.clear();
        }
        moves
    }
}

impl Sim {
    /// `Entity.updateFluidInteraction`: the fluids the player's box is in.
    pub(super) fn player_contact(&self, p: &Player) -> Contact {
        let mut c = Contact::default();
        let Some(b) = self.player_fluid_box(p) else { return c };
        let (lo, hi) = (b.min.map(|v| v.floor() as i32), b.max.map(|v| v.ceil() as i32 - 1));
        if self.nook(p).is_open(lo, hi) {
            return c;
        }
        let region = Region::new(&self.world);
        let pushed = !p.is_flying();
        // Height, sum of the currents and how many, for water and lava.
        let mut cur = [(0.0f64, [0.0f64; 3], 0u32); 2];
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let f = mfluid::of(region.block(x, y, z));
                    if f.is_empty() {
                        continue;
                    }
                    let top = y as f64 + motion::fluid_height(&region, f, x, y, z) as f64;
                    if top < b.min[1] {
                        continue;
                    }
                    let (depth, i) = if f.is_water() { (&mut c.water, 0) } else { (&mut c.lava, 1) };
                    *depth = depth.max(top - p.snap.pos.y);
                    if pushed {
                        let mut flow = motion::flow(&region, f, x, y, z);
                        let acc = &mut cur[i];
                        acc.0 = acc.0.max(*depth);
                        if acc.0 < 0.4 {
                            flow = flow.map(|v| v * acc.0);
                        }
                        acc.1 = [0, 1, 2].map(|a| acc.1[a] + flow[a]);
                        acc.2 += 1;
                    }
                }
            }
        }
        // `CurrentAccumulator.getImpulse`: players go with the mean of the currents.
        for (i, (_, sum, n)) in cur.into_iter().enumerate() {
            if n != 0 && motion::len2(sum) >= 1.0e-5_f32 as f64 {
                let scale = if i == 0 {
                    0.014
                } else if self.fast_lava() {
                    0.007
                } else {
                    0.0023333333333333335
                };
                c.push = [0, 1, 2].map(|a| c.push[a] + sum[a] * (1.0 / n as f64) * scale);
            }
        }
        c
    }

    /// `Entity.move` for a move the client made: it counts for the blocks on the way, and what
    /// holds the player, stops it or slows it on the ground takes the speed of the server's
    /// copy. `went`: how that copy fared on the same way (Java).
    pub(super) fn player_moved_along(&mut self, id: i32, old: Pos, pos: Pos, went: Option<Went>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let (from, to) = ([old.x, old.y, old.z], [pos.x, pos.y, pos.z]);
        let d = [0, 1, 2].map(|i| to[i] - from[i]);
        let held = p.held_back(d);
        if d.iter().any(|c| c.abs() > TOO_FAR) {
            return;
        }
        let d = held.unwrap_or(d);
        let went = went.unwrap_or(Went { to: [0, 1, 2].map(|i| from[i] + d[i]), asked: d, moved: d, fine: true });
        if went.to != from || motion::len2(went.asked) < 1.0e-7 {
            p.record_move(Move { from, to: went.to, asked: Some(went.asked) });
        }
        let (v, g) = (p.melee.server_vel, p.pull());
        if went.asked != went.moved && v != [0.0; 3] {
            let Some(p) = self.players.get(&id) else { return };
            let (after, bounced) = self.rebound(p, v, &went, from, g);
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = after;
            }
            if bounced {
                self.player_bounced(id, [0, 1, 2].map(|i| from[i] + went.moved[i]));
            }
        }
        // (What it stands on is looked for anew by a move up or down.)
        let footing = self.players.get(&id).and_then(|p| match went.asked[1] {
            0.0 => p.footing(),
            _ => p.melee.stopped_below.then_some(Footing { at: went.to, came: went.moved }),
        });
        self.player_block_speed(id, went.to, footing);
    }

    /// `getBlockSpeedFactor` at the end of a move to `at`: soul sand and honey.
    fn player_block_speed(&mut self, id: i32, at: [f64; 3], footing: Option<Footing>) {
        let Some(p) = self.players.get(&id) else { return };
        let v = p.melee.server_vel;
        if v[0] == 0.0 && v[2] == 0.0 {
            return;
        }
        let f = self.block_speed_at(p, at, footing) as f64;
        if f != 1.0
            && let Some(p) = self.players.get_mut(&id)
        {
            p.melee.server_vel = [v[0] * f, v[1], v[2] * f];
        }
    }

    /// `getBlockPosBelowThatAffectsMyMovement`: the block that makes a player at `at` slip.
    pub(super) fn player_moves_on(&self, p: &Player, at: [f64; 3], footing: Option<Footing>) -> u16 {
        let (under, s) = self.player_support(at, p.width(), footing);
        if matches!(special(s), Special::Wall | Special::FenceGate) {
            return s;
        }
        self.bs([under[0], (at[1] - 0.500001_f32 as f64).floor() as i32, under[2]])
    }

    /// `LivingEntity.getJumpPower` of a player.
    pub(super) fn jump_power(&self, id: i32) -> f32 {
        let Some(p) = self.players.get(&id) else { return 0.0 };
        let factor = |s: u16| crate::data::items::block_extra(registry().block_index(s)).jump_factor;
        let mut here = factor(self.bs(p.feet().map(|c| c.floor() as i32)));
        if here == 1.0 {
            here = factor(self.player_moves_on(p, p.feet(), p.footing()));
        }
        p.attr(attribute::JUMP_STRENGTH) as f32 * here + 0.1 * p.effect_level(effect::JUMP_BOOST) as f32
    }

    /// `Player.getBlockSpeedFactor` for a player at `at`.
    pub(super) fn block_speed_at(&self, p: &Player, at: [f64; 3], footing: Option<Footing>) -> f32 {
        if p.is_flying() || p.fall_flying {
            return 1.0;
        }
        let factor = |s: u16| crate::data::items::block_extra(registry().block_index(s)).speed_factor;
        let here = self.bs(at.map(|c| c.floor() as i32));
        let base = if factor(here) != 1.0 || matches!(registry().block_of(here).name, "water" | "bubble_column") {
            factor(here)
        } else {
            factor(self.player_moves_on(p, at, footing))
        };
        let efficiency = p.attr(attribute::MOVEMENT_EFFICIENCY) as f32;
        base + efficiency * (1.0 - base)
    }

    /// `updateFallDistanceAndCheckFallDamageForClientControlledEntity` and what
    /// `handleMovePlayer` does after it: a player's client took it from `old` to `pos`.
    pub(super) fn player_falls(&mut self, id: i32, old: Pos, pos: Pos) {
        let dy = pos.y - old.y;
        // (A floor on its way up may lift them in the tick in which they come down on it.)
        let lands = pos.on_ground || dy > 0.0 && self.has_landed(id);
        let down = self.fell(id, -dy);
        let portals = self.rules.int("players_nether_portal_default_delay") == 0;
        let Some(p) = self.players.get(&id) else { return };
        if p.gamemode == 3 {
            if let Some(p) = self.players.get_mut(&id) {
                p.end_fall();
            }
            return;
        }
        // (What is far off to the side is a teleport: nothing is met on such a way.)
        let near = (pos.x - old.x).abs().max((pos.z - old.z).abs()) <= TOO_FAR;
        let caught = if dy < 0.0 && near {
            let region = Region::new(&self.world);
            // (Of a longer fall only the end is looked at.)
            way::caught(&region, [old.x, old.y.min(pos.y + TOO_FAR), old.z], [pos.x, pos.y, pos.z], [p.width(), p.height()], |s| ends_falls(s, portals))
        } else {
            way::Caught::default()
        };
        let Some(p) = self.players.get_mut(&id) else { return };
        if caught.fall {
            p.end_fall();
        }
        p.env.touched_water |= caught.water;
        // The drop of this move counts first, also on the move that lands.
        if dy < 0.0 {
            p.fall_distance += down;
        }
        // `EntityFluidInteraction.getFallDistanceMultiplier`.
        if p.env.touched_water || p.env.in_water {
            p.end_fall();
        } else if p.env.in_lava {
            p.fall_distance *= 0.5;
        }
        if lands {
            let fell = p.fall_distance;
            if fell > 0.0 {
                self.player_lands(id, fell, [old.x, old.y, old.z]);
            }
            if let Some(p) = self.players.get_mut(&id) {
                p.end_fall();
            }
        } else if dy > 0.0 {
            // Moving up ends a fall. (Not where nothing in the game could have done it: `guard.rs`.)
            if p.guard.moves.risen {
                p.fall_distance = (p.fall_distance - dy).max(0.0);
            } else {
                p.end_fall();
            }
        }
        if let Some(p) = self.players.get_mut(&id) {
            let fell = p.fall_distance;
            if let Some(good) = p.guard.good.as_mut().filter(|g| g.at == [pos.x, pos.y, pos.z]) {
                good.fell = fell;
            }
        }
    }

    /// `applyEffectsFromBlocks`: what the player stands on, then all it met on its way, then
    /// rain, and the count of ticks in a fire.
    pub(super) fn player_block_effects(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.laid_to_rest()) else { return };
        let mut moves = p.take_moves();
        if p.gamemode == 3 {
            return;
        }
        let (old, size, grounded) = (p.feet(), [p.width(), p.height()], p.melee.grounded);
        let pos = [0, 1, 2].map(|i| old[i] + p.melee.slid[i]);
        way::complete(&mut moves, old, pos);
        let cause = self.plugins.cause.replace(crate::plugin::BlockCause::Entity);
        let behind = std::mem::replace(&mut self.plugins.behind, crate::plugin::Behind::who(id));
        if grounded {
            self.player_steps_on(id, pos, size[0]);
        }
        let Some(p) = self.players.get(&id) else { return };
        let (was_on_fire, was_freezing, fire_before) = (p.env.fire > 0, p.env.frozen > 0, p.env.fire);
        // (Most of the time there is only air on the way.)
        let nook = self.nook(p);
        let nothing = moves.iter().all(|m| {
            let (lo, hi) = way::around(m, size);
            nook.is_air(lo, hi)
        });
        if !nothing || self.passes_are_watched() {
            let world = self.world.clone();
            let region = Region::new(&world);
            let going = self.known_motion(id);
            let mut on_way = OnWay { sim: self, id, pos, width: size[0], grounded, going, effects: Effects::default() };
            way::walk(&region, &moves, size, &mut on_way);
            let effects = on_way.effects;
            for deed in effects.take() {
                self.player_deed(id, pos, deed);
            }
        }
        (self.plugins.cause, self.plugins.behind) = (cause, behind);
        let in_rain = self.players.get(&id).is_some_and(|p| self.player_in_rain(p));
        let Some(p) = self.players.get_mut(&id) else { return };
        if in_rain {
            p.env.fire = p.env.fire.min(0);
        }
        let burned = was_on_fire && p.env.fire <= 0;
        let extinguished = burned || (was_freezing && p.env.frozen <= 0);
        let ignited = p.env.fire > fire_before;
        if p.env.fire <= 0 && !ignited {
            set_fire(p, -FIRE_IMMUNE_TICKS);
        }
        moves.clear();
        p.env.moves = moves;
        if ignited {
            self.plugins_mind_fire(id);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let dead = p.health <= 0.0;
        if extinguished && p.env.extinguish_cooldown <= 0 {
            // `playEntityOnFireExtinguishedSound`.
            p.env.extinguish_cooldown = 20;
            let pitch = 1.6 + (fastrand::f32() - fastrand::f32()) * 0.4;
            self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.generic.extinguish_fire", bedrock: "", pos, volume: 0.7, pitch });
            // (Not what dies of the lava.)
            if burned && !dead {
                self.goes_out(pos, size[0], size[1]);
            }
        }
    }

    /// `Block.stepOn` of the block a player at `pos` stands on, every tick.
    fn player_steps_on(&mut self, id: i32, pos: [f64; 3], width: f64) {
        // Hardly any block does something, and which of up to four it stands on takes longer to
        // find out.
        let (half, y) = (width / 2.0, (pos[1] - 0.2_f32 as f64).floor() as i32);
        let (x0, x1) = ((pos[0] - half).floor() as i32, (pos[0] + half).floor() as i32);
        let (z0, z1) = ((pos[2] - half).floor() as i32, (pos[2] + half).floor() as i32);
        let Some(p) = self.players.get(&id) else { return };
        // Who lies in a bed is still held by what they stood on before, since no move of theirs
        // counts until they get up (`mainSupportingBlockPos`): in that column it looks beside the bed.
        let (footing, width) = match p.sleep.bed {
            // (One who joined in bed has stood on nothing yet.)
            Some(_) if p.melee.footing != Default::default() => (Some(p.melee.footing), p.scaled(crate::game::stance::width(crate::game::stance::pose::STANDING))),
            _ if (x0..=x1).any(|x| (z0..=z1).any(|z| minds_steps(self.bs([x, y, z])))) => (p.footing(), width),
            _ => return,
        };
        let (at, state) = self.player_on_pos(pos, width, footing);
        let Some(p) = self.players.get_mut(&id) else { return };
        let (careful, stirs) = (p.env.sneaking, p.stirs_blocks());
        match special(state) {
            Special::Magma => {
                let frost_walker = p.inv.slots[inventory::FEET].enchantment("frost_walker") > 0;
                if !careful && !frost_walker {
                    self.hurt(id, 1.0, DamageKind::HotFloor, None, 0.0);
                }
            }
            Special::TurtleEgg => {
                if !careful && stirs && !self.under_spawn_protection(id, at) {
                    self.turtle_egg_trample(at, 100);
                }
            }
            Special::Sculk if stirs => self.sculk_step_on(at, state, id),
            Special::BrittleIce if stirs => self.brittle_ice_step(at, id),
            Special::Slime => {
                let v = &mut p.melee.server_vel;
                let dy = v[1].abs();
                if dy < 0.1 && !careful {
                    let k = 0.4 + dy * 0.2;
                    (v[0], v[2]) = (v[0] * k, v[2] * k);
                }
            }
            _ if !careful && stirs && super::redstone_ore::is_redstone_ore(state) => self.redstone_ore_interact(at),
            _ => {}
        }
    }

    /// One of the things the blocks on the way do once it is over (`InsideBlockEffectApplier`).
    fn player_deed(&mut self, id: i32, pos: [f64; 3], deed: Deed) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead) else { return };
        let on_fire = p.env.fire > 0;
        // `mayInteract`.
        let may_build = p.gamemode != 2;
        match deed {
            Deed::Is(EffectKind::Freeze) => {
                p.env.in_powder_snow = true;
                freeze_for(p, 1);
            }
            Deed::Is(EffectKind::ClearFreeze) => p.env.frozen = 0,
            Deed::Is(EffectKind::FireIgnite) => {
                // `BaseFireBlock.fireIgnite` for players: 1 or 2 ticks closer to catching fire,
                // then 8 seconds of burning.
                let out = p.env.fire <= 0;
                if p.env.fire < 0 {
                    p.env.fire += 1;
                } else {
                    let f = p.env.fire + fastrand::i32(1..3);
                    set_fire(p, f);
                }
                if p.env.fire >= 0 {
                    ignite_for(p, 160, None);
                    if out && p.survival_like() {
                        p.env.lit = Some(crate::plugin::FireCause::Fire.into());
                    }
                }
            }
            Deed::Is(EffectKind::LavaIgnite) => ignite_for(p, 300, Some(crate::plugin::FireCause::Lava.into())),
            Deed::Is(EffectKind::Extinguish) => p.env.fire = p.env.fire.min(0),
            Deed::Burn(amount) => {
                self.hurt(id, amount, DamageKind::InFire, None, 0.0);
            }
            Deed::LavaHurt => {
                if self.hurt(id, 4.0, DamageKind::Lava, None, 0.0) {
                    let pitch = 2.0 + fastrand::f32() * 0.4;
                    self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.generic.burn", bedrock: "", pos, volume: 0.4, pitch });
                }
            }
            Deed::MeltPowderSnow(b) => {
                if on_fire && may_build {
                    self.destroy_block_world(b, false, update::UPDATE_LIMIT);
                }
            }
            Deed::LowerCauldron(b) => {
                if on_fire && may_build {
                    self.doused_in_cauldron(b);
                }
            }
        }
    }
}

/// `ServerPlayer.isFallDamageResettingPortal`. `nether`: nether portals work at once.
fn ends_falls(s: Special, nether: bool) -> bool {
    matches!(s, Special::EndPortal | Special::EndGateway) || s == Special::NetherPortal && nether
}

/// A player on its way through blocks.
struct OnWay<'s> {
    sim: &'s mut Sim,
    id: i32,
    /// Where the server's copy is.
    pos: [f64; 3],
    width: f64,
    grounded: bool,
    /// `getKnownMovement`: how the client moves it.
    going: [f64; 3],
    effects: Effects,
}

impl way::Walker for OnWay<'_> {
    fn alive(&self) -> bool {
        self.sim.players.get(&self.id).is_some_and(|p| p.alive())
    }
    fn fallen(&self) -> f64 {
        self.sim.players.get(&self.id).map_or(0.0, |p| p.fall_distance)
    }
    fn shown(&self) -> bool {
        self.sim.passes_are_watched()
    }
    fn pass(&mut self, p: P, how: way::Passed) {
        self.sim.passed(p, how);
    }
    fn meet(&mut self, met: &Met) {
        if met.block {
            self.inside(met);
            self.effects.meet_block(met);
            // `ServerPlayer.onInsideBlock`.
            let ends = met.breaks_fall
                || ends_falls(met.special, false)
                || met.special == Special::NetherPortal && self.sim.rules.int("players_nether_portal_default_delay") == 0;
            self.sim.adv_entered_block(self.id, met.state);
            if ends && let Some(p) = self.player() {
                p.end_fall();
            }
        }
        if let Some(f) = met.fluid {
            if f.is_water()
                && let Some(p) = self.player()
            {
                p.env.touched_water = true;
            }
            self.effects.meet_fluid(met, f);
        }
    }
}

impl OnWay<'_> {
    fn player(&mut self) -> Option<&mut Player> {
        self.sim.players.get_mut(&self.id)
    }

    /// `BlockState.entityInside`: what a block does at once.
    fn inside(&mut self, met: &Met) {
        let (id, p, s) = (self.id, met.pos, met.state);
        match met.special {
            Special::Cobweb => {
                if let Some(p) = self.player() {
                    let by = if p.effect(effect::WEAVING).is_some() { [0.5, 0.25, 0.5] } else { [0.25, 0.05_f32 as f64, 0.25] };
                    p.stuck_in(by);
                }
            }
            Special::SweetBerryBush => {
                if let Some(p) = self.player() {
                    p.stuck_in([0.8_f32 as f64, 0.75, 0.8_f32 as f64]);
                }
                let fast = 0.003_f32 as f64;
                if registry().prop(s, "age") != Some("0") && (self.going[0].abs() >= fast || self.going[2].abs() >= fast) {
                    self.sim.hurt(id, 1.0, DamageKind::SweetBerryBush, None, 0.0);
                }
            }
            Special::PowderSnow => {
                if special(self.sim.bs(self.pos.map(|c| c.floor() as i32))) != Special::PowderSnow {
                    return;
                }
                if let Some(p) = self.player() {
                    p.stuck_in([0.9_f32 as f64, 1.5, 0.9_f32 as f64]);
                }
                if (self.going[0] != 0.0 || self.going[2] != 0.0) && fastrand::bool() {
                    self.sim.snowflake([self.pos[0], p[1] as f64 + 1.0, self.pos[2]]);
                }
            }
            sp @ (Special::Campfire | Special::SoulCampfire) => {
                if registry().prop(s, "lit") == Some("true") {
                    self.sim.hurt(id, if sp == Special::SoulCampfire { 2.0 } else { 1.0 }, DamageKind::Campfire, None, 0.0);
                }
            }
            Special::Cactus => {
                self.sim.hurt(id, 1.0, DamageKind::Cactus, None, 0.0);
            }
            Special::WitherRose => {
                // Creative players get it too, like vanilla.
                if self.sim.s.difficulty != 0 {
                    self.sim.add_effect(id, effect::Effect::new(effect::WITHER, 40, 0));
                }
            }
            Special::Honey => self.honey(p, s),
            Special::BubbleColumn if met.precise => self.bubbles(p, s),
            Special::NetherPortal => self.sim.player_in_portal(id, PortalKind::Nether, p),
            Special::EndPortal => self.sim.player_in_portal(id, PortalKind::End, p),
            Special::EndGateway => self.sim.player_in_portal(id, PortalKind::Gateway, p),
            _ if !self.player().is_some_and(|p| p.stirs_blocks()) => {}
            _ => {
                if Sim::reacts_to_entities(s) {
                    self.sim.entity_inside_block(p, s, true, super::redstone::By::Entity(id));
                } else if super::flora::is_big_dripleaf(s) {
                    self.sim.dripleaf_stood_on(p, self.pos[1], self.grounded);
                }
            }
        }
    }

    /// `HoneyBlock.entityInside`: who hangs on its side slides down slowly.
    fn honey(&mut self, at: P, state: u16) {
        let (pos, half) = (self.pos, (self.width as f32 / 2.0) as f64);
        if self.grounded || pos[1] > at[1] as f64 + 0.9375 - 1.0e-7 {
            return;
        }
        let Some(p) = self.player() else { return };
        let v = p.melee.server_vel;
        // `getOldDeltaY`: the speed before this tick's gravity and drag.
        let old = v[1] / 0.98_f32 as f64 + 0.08;
        let off = |a: usize| (at[a] as f64 + 0.5 - pos[a]).abs() + 1.0e-7 > 0.4375 + half;
        if old >= -0.08 || !(off(0) || off(2)) {
            return;
        }
        let flat = if old < -0.13 { -0.05 / old } else { 1.0 };
        p.melee.server_vel = [v[0] * flat, (-0.05 - 0.08) * 0.98_f32 as f64, v[2] * flat];
        // (`maybeDoSlideAchievement` comes before the fall is forgotten.)
        if self.sim.game_time() % 20 == 0 {
            self.sim.adv_slide_down(self.id, state);
        }
        if let Some(p) = self.sim.players.get_mut(&self.id) {
            p.end_fall();
        }
        // `maybeDoSlideEffects`.
        if fastrand::u32(0..5) == 0 {
            self.sim.landing_sound(self.id, pos, "block.honey_block.slide", 1.0, 1.0);
        }
        if fastrand::u32(0..5) == 0 {
            self.sim.broadcast(Event::HoneyDrops { id: self.id, landed: false });
        }
    }

    /// `BubbleColumnBlock.entityInside`: up or down, more at the surface.
    fn bubbles(&mut self, at: P, state: u16) {
        let above = self.sim.bs([at[0], at[1] + 1, at[2]]);
        let reg = registry();
        let nothing_above = reg.shapes[reg.info(above).shape as usize].is_empty() && fluid::of(above).is_empty();
        let down = reg.prop(state, "drag") == Some("true");
        let Some(p) = self.player().filter(|p| !p.is_flying()) else { return };
        let v = &mut p.melee.server_vel[1];
        *v = match (nothing_above, down) {
            (true, true) => (-0.9f64).max(*v - 0.03),
            (true, false) => 1.8f64.min(*v + 0.1),
            (false, true) => (-0.3f64).max(*v - 0.03),
            (false, false) => 0.7f64.min(*v + 0.06),
        };
        if nothing_above {
            self.sim.bubble_burst(at);
        } else {
            p.end_fall();
        }
    }
}
