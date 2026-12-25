//! What the blocks and fluids a projectile flies through do to it, and it to them
//! (`Entity.applyEffectsFromBlocks`, `Projectile.onInsideBubbleColumn`): fire and lava set an
//! arrow alight, water puts it out, bubble columns lift it or pull it down, honey slows what
//! slides along it, and plates, wires, buttons and portals notice it.

use super::*;
use crate::game::mob::blocks::Special;
use crate::game::mob::motion;
use crate::game::mob::way::{self, Deed, Effects, Kind as EffectKind, Met, Move};

/// Whether a block does nothing at all to a shot or a dropped item that is in it, nor they to the
/// block (`Shot::meet`, `Sim::light_inside`).
pub(in crate::game::sim) fn leaves_shots_alone(state: u16) -> bool {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    let quiet = |s: u16| mob::blocks::special(s) == Special::None && mob::fluid::of(s).is_empty() && !Sim::reacts_to_entities(s) && !crate::game::sim::flora::is_big_dripleaf(s);
    T.get_or_init(|| (0..registry().state_count()).map(|s| quiet(s as u16)).collect())[state as usize]
}

impl Sim {
    /// `Entity.updateFluidInteraction`: how deep it is in water and lava, the splash, and the
    /// currents, which push everything but an arrow that is stuck.
    pub(super) fn projectile_fluids(&mut self, m: &mut Mob) {
        let world = self.world.clone();
        let region = Region::new(&world);
        let first = pj::proj(m).map_or(m.age <= 1, |p| p.first_tick);
        let pushed = !(pj::class(m.ty) == Some(Class::Arrow) && pj::proj(m).is_some_and(|p| p.in_ground));
        let fast_lava = self.fast_lava();
        motion::fluid_contact(m, &region, fast_lava, pushed, &mut |m| {
            if !first {
                self.projectile_splash(m);
            }
        });
        let in_water = m.in_water();
        if let Some(p) = pj::proj_mut(m) {
            p.in_water = in_water;
        }
    }

    /// `ThrowableProjectile.handleFirstTickBubbleColumn`: what is thrown inside a bubble
    /// column feels it before it moves.
    pub(super) fn thrown_in_bubbles(&mut self, m: &mut Mob) {
        let bb = m.bb();
        let (lo, hi) = (bb.min.map(|c| c.floor() as i32), bb.max.map(|c| c.floor() as i32));
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let state = self.world.get_block(x, y, z);
                    if mob::blocks::special(state) == Special::BubbleColumn {
                        self.bubbles_move(m, [x, y, z], state);
                    }
                }
            }
        }
    }

    /// `applyEffectsFromBlocks` for a projectile that made `way`. It is out of the mob list
    /// while it flies, so plates and buttons find it through `eng.mover`.
    pub(super) fn projectile_block_effects(&mut self, m: &mut Mob, way: Move) {
        // `isAffectedByBlocks`.
        if m.removed || (m.ty != ty::SHULKER_BULLET && (m.no_physics || pj::proj(m).is_some_and(|p| p.no_physics))) {
            return;
        }
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut moves = vec![way];
        way::complete(&mut moves, way.from, m.pos);
        let sunk = m.sunk();
        for w in moves.iter_mut().filter(|_| sunk != 0.0) {
            (w.from[1], w.to[1]) = (w.from[1] - sunk, w.to[1] - sunk);
        }
        let (was_on_fire, was_freezing, fire_before) = (m.on_fire(), m.frozen_ticks > 0, m.fire_ticks);
        let size = [m.width(), m.height()];
        let going = [0, 1, 2].map(|i| m.pos[i] - way.from[i]);
        let mut shot = Shot { sim: self, m, going, effects: Effects::default() };
        way::walk(&region, &moves, size, &mut shot);
        let effects = shot.effects;
        for deed in effects.take() {
            if m.removed {
                break;
            }
            self.shot_effect(m, deed);
        }
        // `updateFallDistanceAndCheckFallDamage`.
        let dy: f64 = moves.iter().map(|w| w.to[1] - w.from[1]).sum();
        if dy < 0.0 {
            m.fall_distance -= dy;
        }
        m.fall_distance *= motion::fall_distance_multiplier(m);
        if m.on_ground {
            if m.fall_distance > 0.0 {
                self.game_event(GameEvent::HitGround, m.pos, GameCtx::by(m.id));
            }
            m.fall_distance = 0.0;
        }
        if m.fire_ticks > 0 && self.shot_in_rain(m) {
            m.fire_ticks = 0;
        }
        if ((was_on_fire && !m.on_fire()) || (was_freezing && m.frozen_ticks <= 0)) && m.extinguish_cooldown <= 0 {
            m.extinguish_cooldown = 20;
            // (`Fireball` is quiet about it.)
            if !m.silent && !pj::is_fireball(m.ty) {
                let pitch = 1.6 + (m.rng.float() - m.rng.float()) * 0.4;
                self.shot_sound(m, "entity.generic.extinguish_fire", "", 0.7, pitch);
                if was_on_fire && !m.on_fire() {
                    self.goes_out(m.pos, m.width(), m.height());
                }
            }
        }
        if !m.on_fire() && m.fire_ticks <= fire_before {
            m.fire_ticks = 0;
        }
    }

    /// `Entity.isInRain`.
    pub(super) fn shot_in_rain(&self, m: &Mob) -> bool {
        let [x, y, z] = m.block_pos();
        self.is_raining_at([x, y, z]) || self.is_raining_at([x, m.bb().max[1].floor() as i32, z])
    }

    fn shot_sound(&self, m: &Mob, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        self.broadcast(Event::MobSound { java, bedrock, pos: m.pos, volume, pitch, source: 6, entity: "", baby: false, block: 0 });
    }

    /// What the blocks on the way do once it is over.
    fn shot_effect(&mut self, m: &mut Mob, deed: Deed) {
        match deed {
            Deed::Is(EffectKind::Freeze) => {
                m.in_powder_snow = true;
                motion::freeze_for(m, 1);
            }
            Deed::Is(EffectKind::ClearFreeze) => motion::set_frozen(m, 0),
            Deed::Is(EffectKind::FireIgnite) if !m.fire_immune() => motion::ignite_for_ticks(m, 160, None),
            Deed::Is(EffectKind::LavaIgnite) if !m.fire_immune() => motion::ignite_for_ticks(m, 300, None),
            Deed::Is(EffectKind::Extinguish) => m.fire_ticks = m.fire_ticks.min(0),
            Deed::Is(_) => {}
            Deed::Burn(_) => {
                self.shot_hurt(m, true);
            }
            Deed::LavaHurt => {
                if !m.fire_immune() && self.shot_hurt(m, true) && !m.silent {
                    let pitch = 2.0 + m.rng.float() * 0.4;
                    self.shot_sound(m, "entity.generic.burn", "fizz", 0.4, pitch);
                }
            }
            Deed::MeltPowderSnow(p) => {
                if m.on_fire() && self.rules.bool("mob_griefing") {
                    self.destroy_block_world(p, false, 512);
                }
            }
            Deed::LowerCauldron(p) => {
                if m.on_fire() {
                    self.doused_in_cauldron(p);
                }
            }
        }
    }

    /// Harm that is no hit: only shulker bullets mind, and go. Whether it was hurt.
    pub(super) fn shot_hurt(&mut self, m: &mut Mob, fire: bool) -> bool {
        if m.removed {
            return false;
        }
        if m.ty != ty::SHULKER_BULLET {
            // `Projectile.hurtServer`: `markHurt`.
            if pj::marks_hurt(m.ty) && !m.invulnerable && !(fire && m.fire_immune()) {
                m.tracker.sync_velocity = true;
            }
            return false;
        }
        m.removed = true;
        self.bullet_breaks(m.id, m.pos, m.silent);
        true
    }

    /// `onInsideBubbleColumn` and `onAboveBubbleColumn`: a push without a limit, but for ender
    /// pearls, which move like any other entity.
    fn bubbles_move(&mut self, m: &mut Mob, p: P, state: u16) {
        if pj::class(m.ty) == Some(Class::Arrow) && pj::proj(m).is_some_and(|p| p.in_ground) {
            return;
        }
        let above = self.world.get_block(p[0], p[1] + 1, p[2]);
        let reg = registry();
        let top = reg.shapes[reg.info(above).shape as usize].is_empty() && mob::fluid::of(above).is_empty();
        let down = reg.prop(state, "drag") == Some("true");
        let y = m.vel[1];
        m.vel[1] = if m.ty == ty::ENDER_PEARL {
            match (top, down) {
                (true, true) => (-0.9f64).max(y - 0.03),
                (true, false) => 1.8f64.min(y + 0.1),
                (false, true) => (-0.3f64).max(y - 0.03),
                (false, false) => 0.7f64.min(y + 0.06),
            }
        } else {
            y + match (top, down) {
                (_, true) => -0.03,
                (true, false) => 0.1,
                (false, false) => 0.06,
            }
        };
        if top {
            self.bubble_burst(p);
        } else {
            m.fall_distance = 0.0;
        }
    }

    /// `entityInside` of the blocks that do something at once.
    fn shot_inside(&mut self, m: &mut Mob, met: &Met, going: [f64; 3]) {
        let (p, state) = (met.pos, met.state);
        match met.special {
            Special::Cobweb => motion::stuck_in(m, [0.25, 0.05_f32 as f64, 0.25]),
            Special::PowderSnow => {
                motion::stuck_in(m, [0.9_f32 as f64, 1.5, 0.9_f32 as f64]);
                if (m.vel[0] != 0.0 || m.vel[2] != 0.0) && m.rng.bool() {
                    self.snowflake([m.pos[0], p[1] as f64 + 1.0, m.pos[2]]);
                }
            }
            Special::Cactus => {
                self.shot_hurt(m, false);
            }
            Special::Honey if motion::honey_sliding(m, p) => motion::honey_slide(m),
            Special::BubbleColumn if met.precise => self.bubbles_move(m, p, state),
            sp => {
                if let Some(kind) = mob::portal::kind_of(sp) {
                    if mob::portal::can_use(m, false) && (kind != PortalKind::Gateway || self.gateway_admits(p, m.bb(), going)) {
                        mob::portal::enter(m, kind, p, false);
                    }
                    if kind == PortalKind::Gateway && m.ty == ty::ENDER_PEARL {
                        self.pearl_in_gateway(m, state);
                    }
                } else if Self::reacts_to_entities(state) {
                    self.eng.mover = Some((m.bb(), pj::class(m.ty) == Some(Class::Arrow)));
                    self.entity_inside_block(p, state, true, crate::game::sim::redstone::By::Shot(m));
                    self.eng.mover = None;
                } else if crate::game::sim::flora::is_big_dripleaf(state) {
                    self.dripleaf_stood_on(p, m.pos[1], m.on_ground);
                }
            }
        }
    }
}

/// A projectile on its way through blocks.
struct Shot<'s> {
    sim: &'s mut Sim,
    m: &'s mut Mob,
    going: [f64; 3],
    effects: Effects,
}

impl way::Walker for Shot<'_> {
    fn alive(&self) -> bool {
        !self.m.removed
    }
    fn fallen(&self) -> f64 {
        self.m.fall_distance
    }
    fn shown(&self) -> bool {
        self.sim.passes_are_watched()
    }
    fn pass(&mut self, p: P, how: way::Passed) {
        self.sim.passed(p, how);
    }
    fn meet(&mut self, met: &Met) {
        if met.block {
            self.sim.shot_inside(self.m, met, self.going);
            self.effects.meet_block(met);
            if met.breaks_fall {
                self.m.fall_distance = 0.0;
            }
        }
        if let Some(f) = met.fluid {
            let contact = if f.is_water() { &mut self.m.water } else { &mut self.m.lava };
            contact.touched = true;
            self.effects.meet_fluid(met, f);
        }
    }
}
