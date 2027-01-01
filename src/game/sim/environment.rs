//! What the world does to players, ported from vanilla 26.4.1 `Entity.baseTick` and
//! `LivingEntity.baseTick` and `aiStep`: burning, drowning, suffocating inside blocks and
//! freezing. What the blocks on their way do to them (fire, lava, cactus, cobwebs, portals...)
//! is in player_blocks.rs. Mobs get the same from mob/motion.rs.

use super::*;
use crate::data::blocks::registry;
use crate::game::fluid;
use crate::game::mob::motion;
use crate::game::player::MAX_AIR;

/// `Player.getFireImmuneTicks`: ticks of standing in fire before catching it.
pub(super) const FIRE_IMMUNE_TICKS: i32 = 20;
/// `Entity.getTicksRequiredToFreeze`.
const TICKS_TO_FREEZE: i32 = 140;

/// Creative and spectator players (vanilla `abilities.invulnerable`).
#[inline]
fn invulnerable(p: &Player) -> bool {
    p.gamemode == 1 || p.gamemode == 3
}

/// `Player.setRemainingFireTicks`: invulnerable players burn for a tick at most.
pub(super) fn set_fire(p: &mut Player, ticks: i32) {
    p.env.fire = if invulnerable(p) { ticks.min(1) } else { ticks };
}

/// `LivingEntity.igniteForTicks`: the burning time (fire protection cuts it) says how long. `lit`:
/// what does it, where plugins are to be asked.
pub(super) fn ignite_for(p: &mut Player, ticks: i32, lit: Option<super::plugin_fights::Lit>) {
    let ticks = (ticks as f64 * p.attr(crate::game::attribute::BURNING_TIME)).ceil() as i32;
    if p.env.fire < ticks {
        if p.env.fire <= 0 && !invulnerable(p) {
            p.env.lit = lit;
        }
        set_fire(p, ticks);
    }
    p.env.frozen = 0;
}

/// `LivingEntity.canFreeze`: not spectating, not burning, no leather armour on.
fn can_freeze(p: &Player) -> bool {
    if p.gamemode == 3 || p.env.fire > 0 {
        return false;
    }
    let Some(t) = crate::data::items::tags().item("freeze_immune_wearables") else { return true };
    !(inventory::FEET..=inventory::HEAD).any(|s| {
        let st = &p.inv.slots[s];
        !st.is_empty() && t.contains(st.acts_as())
    })
}

/// `Entity.freezeForTicks` (powder snow and the freezing effect).
pub(super) fn freeze_for(p: &mut Player, ticks: i32) {
    if can_freeze(p) {
        p.env.frozen = (p.env.frozen + ticks).min(TICKS_TO_FREEZE);
    }
}

impl Sim {
    /// `FluidState.getHeight`: full when the same fluid is above.
    pub(super) fn fluid_height_at(&self, x: i32, y: i32, z: i32) -> (fluid::FluidState, f64) {
        let f = fluid::felt(self.world.get_block(x, y, z));
        if f.is_empty() {
            return (f, 0.0);
        }
        let h = if fluid::felt(self.world.get_block(x, y + 1, z)).kind == f.kind { 1.0 } else { f.own_height() as f64 };
        (f, h)
    }

    /// `getFluidInteractionBox`: the player's box shrunk by 0.001; in a boat only what is
    /// above its sides.
    pub(super) fn player_fluid_box(&self, p: &Player) -> Option<Aabb> {
        let mut b = p.bb().inflate(-0.001, -0.001, -0.001);
        if let Some(top) = p.vehicle.and_then(|v| self.dry_below(v)) {
            if top >= b.max[1] {
                return None;
            }
            b.min[1] = b.min[1].max(top);
        }
        Some(b)
    }

    /// `Entity.isEyeInFluid(WATER)`: the eyes are under water.
    pub(super) fn player_eye_in_water(&self, p: &Player) -> bool {
        self.player_eye_in(p) == crate::data::behavior::WATER
    }

    /// The fluid the eyes are in (`behavior::EMPTY` for none).
    pub(super) fn player_eye_in(&self, p: &Player) -> u8 {
        let ey = p.eye()[1];
        let (x, y, z) = (p.snap.pos.x.floor() as i32, ey.floor() as i32, p.snap.pos.z.floor() as i32);
        if self.nook(p).is_open([x, y, z], [x, y, z]) {
            return crate::data::behavior::EMPTY;
        }
        // (Who is shown air there by a plugin, or the foam of a wave, sees no water and need not hold
        // their breath.)
        if p.shown_at(p.snap.dim, [x, y, z]).is_some_and(|s| crate::data::behavior::fluid(s).0 == crate::data::behavior::EMPTY) {
            return crate::data::behavior::EMPTY;
        }
        let (f, h) = self.fluid_height_at(x, y, z);
        let covered = f.kind != crate::data::behavior::EMPTY
            && ey <= motion::camera_top(&super::bed::Live(&self.world, &Near::default()), f.source, y, y as f64 + h, [x, z])
            && self.player_fluid_box(p).is_some_and(|b| b.min[1] <= y as f64 + h && b.min[1].floor() <= y as f64);
        if covered { f.kind } else { crate::data::behavior::EMPTY }
    }

    /// `Entity.isInWall`: the eyes are inside a block that suffocates.
    fn player_in_wall(&self, p: &Player) -> bool {
        if p.gamemode == 3 {
            return false;
        }
        let w = p.width() * 0.8;
        let e = p.eye();
        let eb = Aabb { min: [e[0] - w / 2.0, e[1] - 5.0e-7, e[2] - w / 2.0], max: [e[0] + w / 2.0, e[1] + 5.0e-7, e[2] + w / 2.0] };
        let (lo, hi) = (eb.min.map(|v| v.floor() as i32), eb.max.map(|v| v.floor() as i32));
        if self.nook(p).is_open(lo, hi) {
            return false;
        }
        let reg = registry();
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let s = self.world.get_block(x, y, z);
                    if !crate::data::reloaded::suffocates(s) {
                        continue;
                    }
                    let hit = reg.shapes[reg.info(s).shape as usize].iter().any(|s| {
                        let o = Aabb { min: [x as f64 + s[0] as f64, y as f64 + s[1] as f64, z as f64 + s[2] as f64], max: [x as f64 + s[3] as f64, y as f64 + s[4] as f64, z as f64 + s[5] as f64] };
                        o.reaches_into(&eb)
                    });
                    if hit {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `Entity.isInRain`: rain falls on the feet or the head.
    pub(super) fn player_in_rain(&self, p: &Player) -> bool {
        let (x, y, z) = (p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32);
        self.is_raining_at([x, y, z]) || self.is_raining_at([x, (p.snap.pos.y + p.height()).floor() as i32, z])
    }

    /// One tick of the world acting on a player.
    pub(super) fn player_surroundings(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let (dead, just) = (p.dead, p.death_ticks == 0);
        // (The dead are still thrown about by what killed them, and heard.)
        self.player_server_motion(id);
        self.player_block_effects(id);
        if self.players.get(&id).is_some_and(|p| p.portal.won_game) {
            return;
        }
        if dead {
            // (Who has just died in this tick still shows whether it burns.)
            if just {
                self.env_sync(id);
            }
            return;
        }
        self.env_freezing(id);
        // LivingEntity.tick: arrows and stingers fall out in time.
        if let Some(e) = self.players.get_mut(&id).map(|p| &mut p.env) {
            e.arrows = e.stuck[0].tick(e.arrows);
            e.stingers = e.stuck[1].tick(e.stingers);
        }
        self.env_sync(id);
    }

    /// All that the world does to a player in a tick.
    #[cfg(test)]
    pub(super) fn player_environment(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| !p.dead) {
            self.env_base_tick(id);
            self.player_surroundings(id);
        }
    }

    /// `Entity.baseTick` (burning) and `LivingEntity.baseTick` (walls, breath).
    pub(super) fn env_base_tick(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let contact = self.player_contact(p);
        let (in_water, in_lava) = (contact.water > 0.0, contact.lava > 0.0);
        // (Fluids and fire go on with the dead; walls, the border and breath do not.)
        let alive = !p.dead;
        let in_wall = alive && self.player_in_wall(p);
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let past_border = self.border_harm(id, at[0], at[2], &p.bb()).filter(|_| alive);
        let eye_water = self.player_eye_in_water(p) && {
            let e = [p.snap.pos.x.floor() as i32, p.eye()[1].floor() as i32, p.snap.pos.z.floor() as i32];
            kind::of(self.world.get_block(e[0], e[1], e[2])) != Kind::BubbleColumn
        };
        let mut hurts: Vec<(DamageKind, f32)> = Vec::new();
        // `onEnterFluid`: going in is a splash, but not for one who joins there.
        if in_water && !p.env.in_water && p.age > 1 {
            self.player_splash(id);
        }
        // Java clients notice by themselves when their ears go under; Bedrock's are told.
        let under = self.players.get(&id).is_some_and(|p| self.player_eye_in_water(p));
        if self.players.get(&id).is_some_and(|p| p.env.under != under && p.age > 1 && p.gamemode != 3) {
            self.player_level_sound(id, true, 0.9, if under { "ambient.underwater.enter" } else { "ambient.underwater.exit" }, -1);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        p.env.under = under;
        p.env.in_water = in_water;
        p.env.in_lava = in_lava;
        p.env.lava_depth = contact.lava;
        p.env.touched_water = false;
        // `applyCurrentsTo`.
        p.melee.server_vel = motion::with_current(p.melee.server_vel, contact.push);
        p.env.extinguish_cooldown -= 1;
        p.env.in_powder_snow = false;
        if p.env.fire > 0 {
            if p.env.fire % 20 == 0 && !in_lava {
                hurts.push((DamageKind::OnFire, 1.0));
            }
            let f = p.env.fire - 1;
            set_fire(p, f);
        }
        // `checkBelowWorld`.
        if at[1] < (p.snap.dim.min_y() - 64) as f64 {
            hurts.push((DamageKind::Void, 4.0));
        }
        if in_wall {
            hurts.push((DamageKind::InWall, 1.0));
        } else if let Some(harm) = past_border {
            hurts.push((DamageKind::OutsideBorder, harm));
        }
        let water_breathing = [effect::WATER_BREATHING, effect::CONDUIT_POWER, effect::BREATH_OF_THE_NAUTILUS].iter().any(|&e| p.effect(e).is_some());
        let refills = p.effect(effect::BREATH_OF_THE_NAUTILUS).is_none() || p.effect(effect::WATER_BREATHING).is_some() || p.effect(effect::CONDUIT_POWER).is_some();
        if !alive {
            // (Nothing breathes.)
        } else if eye_water {
            if !water_breathing && !invulnerable(p) {
                // `decreaseAirSupply`: respiration (oxygen bonus) may keep the breath.
                let bonus = p.attr(crate::game::attribute::OXYGEN_BONUS);
                p.attrs_used |= 1 << crate::game::attribute::OXYGEN_BONUS;
                if !(bonus > 0.0 && fastrand::f64() >= 1.0 / (bonus + 1.0)) {
                    p.env.air -= 1;
                }
                if p.env.air <= -20 {
                    p.env.air = 0;
                    hurts.push((DamageKind::Drown, 2.0));
                }
            } else if p.env.air < MAX_AIR && refills {
                p.env.air = (p.env.air + 4).min(MAX_AIR);
            }
        } else if p.env.air < MAX_AIR {
            p.env.air = (p.env.air + 4).min(MAX_AIR);
        }
        let mount = p.vehicle.filter(|_| eye_water && alive);
        for (kind, amount) in hurts {
            if kind == DamageKind::Drown {
                self.broadcast(Event::Drowning { id });
            }
            self.hurt(id, amount, kind, None, 0.0);
        }
        // `dismountsUnderwater`: most mounts throw off who has the head under water.
        if mount.and_then(|v| self.mobs.list.get(&v)).is_some_and(|m| crate::game::mob::types::is(m.ty, "dismounts_underwater")) {
            self.stop_riding(id);
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.env.burns = p.env.fire > 0;
        }
    }

    /// `LivingEntity.aiStep` freezing: thaws out of powder snow, and frozen players take a
    /// point of damage every 2 seconds.
    fn env_freezing(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let freezing_effect = p.effect(effect::FREEZING).is_some();
        if !can_freeze(p) || (!p.env.in_powder_snow && !freezing_effect) {
            p.env.frozen = (p.env.frozen - 2).max(0);
        }
        if p.age % 40 == 0 && p.env.frozen >= TICKS_TO_FREEZE && can_freeze(p) {
            let amount = if freezing_effect { 1.5 } else { 1.0 };
            self.hurt(id, amount, DamageKind::Freeze, None, 0.0);
        }
    }

    /// Tell clients what changed: burning and shivering (shared with everyone through the
    /// player's look), the slowdown of being frozen, and the player's own breath.
    pub(super) fn env_sync(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.snap.look.on_fire != p.env.burns || p.snap.look.frozen != p.env.frozen {
            let speed_changed = (p.snap.look.frozen > 0) != (p.env.frozen > 0) || p.env.frozen > 0;
            p.effects_dirty = true;
            if speed_changed {
                p.refresh_attrs();
            }
        }
        if p.env.air != p.env.air_sent {
            p.env.air_sent = p.env.air;
            p.effects_dirty = true;
            p.send(Event::Air { air: p.env.air });
        }
    }
}
