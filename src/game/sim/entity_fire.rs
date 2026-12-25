//! Dropped items and experience orbs in fire, lava and cactus: vanilla `Entity.baseTick`'s
//! burning, the end of `applyEffectsFromBlocks` once the blocks an item or orb moved
//! through are found (sim/item_motion.rs; a resting item feels its last move again), and
//! `ItemEntity.hurtServer` / `ExperienceOrb.hurtServer`. Both have 5 health, so an item in
//! fire is gone in 3 ticks and one in lava in 2. An item whose `damage_resistant` lists fire
//! (netherite) never burns.

use super::*;
use crate::game::DamageKind;
use crate::game::mob::way::{Deed, Effects, Kind as EffectKind};

/// `Entity.isInvulnerable`: `Invulnerable`, or a moment of `invulnerable_time` left.
pub(super) fn invulnerable(e: &Entity) -> bool {
    e.invulnerable || e.invulnerable_time > 0
}

/// `fireImmune()`: lit TNT and items that resist `in_fire` (netherite).
pub(super) fn fire_immune(e: &Entity) -> bool {
    match &e.body {
        Body::Item { stack, .. } => stack.resists(DamageKind::InFire),
        Body::Tnt(_) => true,
        _ => false,
    }
}

impl Sim {
    /// `Entity.baseTick` burning: a point of damage every 20th tick of fire, none while in
    /// lava (which hurts on its own), and the fire burns down by one.
    pub(super) fn entity_burn_hurt(&mut self, id: i32, in_lava: bool) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.fire <= 0 {
            return;
        }
        if fire_immune(e) {
            e.fire = 0;
            return;
        }
        let tick_hurts = e.fire % 20 == 0;
        e.fire -= 1;
        if tick_hurts && !in_lava {
            self.entity_hurt(id, DamageKind::OnFire, 1.0, None);
        }
    }

    /// `setSharedFlagOnFire(remainingFireTicks > 0)`, at the end of `baseTick`: clients
    /// show the flames from the tick after it caught fire.
    pub(super) fn entity_fire_flag(&mut self, id: i32) {
        if let Some(e) = self.entities.get_mut(&id) {
            // `setSharedFlagOnFire`: `HasVisualFire` keeps it lit.
            let on = e.fire > 0 || e.visual_fire;
            if on != e.on_fire {
                e.on_fire = on;
                let snap = e.changed(id);
                self.broadcast(Event::EntityFlags(snap));
            }
        }
    }

    /// The end of `applyEffectsFromBlocks` for a light entity, once its blocks are found
    /// (sim/item_motion.rs): fire and lava set it burning and hurt it; water, a water
    /// cauldron or powder snow puts it out (a burning item melts powder snow, and takes a
    /// level from a cauldron), and so does rain. `before` is its fire before the blocks.
    pub(super) fn apply_light_effects(&mut self, id: i32, effects: Effects, before: i32, was_on_fire: bool) {
        for deed in effects.take() {
            let Some(e) = self.entities.get_mut(&id) else { return };
            let immune = fire_immune(e);
            let burns = e.fire > 0 && !immune;
            match deed {
                // `BaseFireBlock.fireIgnite` (an item's fire is never below 0) and `igniteForSeconds(8)`.
                // (Only its data says so: what is not living never thaws by itself.)
                Deed::Is(EffectKind::Freeze) => {
                    let m = e.more_mut();
                    m.frozen = (m.frozen + 1).min(crate::game::mob::motion::TICKS_TO_FREEZE);
                }
                Deed::Is(EffectKind::ClearFreeze) => {
                    if let Some(m) = &mut e.more {
                        m.frozen = 0;
                    }
                }
                Deed::Is(EffectKind::FireIgnite) if !immune => self.entity_ignite(id, 160),
                Deed::Is(EffectKind::LavaIgnite) if !immune => self.entity_ignite(id, 300),
                Deed::Is(EffectKind::Extinguish) => e.fire = e.fire.min(0),
                Deed::Is(_) => {}
                Deed::Burn(amount) => {
                    self.entity_hurt(id, DamageKind::InFire, amount, None);
                }
                Deed::LavaHurt => {
                    let (pos, orb, tenth) = (e.pos, !matches!(e.body, Body::Item { .. }), e.ticks % 10 == 0);
                    if !immune && self.entity_hurt(id, DamageKind::Lava, 4.0, None) {
                        // `shouldPlayLavaHurtSound`: always for an orb; for an item when it was
                        // destroyed or on every tenth tick.
                        let gone = !self.entities.contains_key(&id);
                        if orb || gone || tenth {
                            let pitch = 2.0 + fastrand::f32() * 0.4;
                            self.entity_sound("entity.generic.burn", "fizz", pos, 0.4, pitch);
                        }
                    }
                }
                Deed::MeltPowderSnow(p) => {
                    if burns && self.rules.bool("mob_griefing") {
                        self.destroy_block_world(p, false, 512);
                    }
                }
                Deed::LowerCauldron(p) => {
                    if burns {
                        self.doused_in_cauldron(p);
                    }
                }
            }
        }
        let Some(e) = self.entities.get(&id) else { return };
        let (pos, mut fire, size, immune) = (e.pos, e.fire, e.size(), fire_immune(e));
        // `isInRain`: rain at the block it is in, or at the top of its box.
        if fire > 0 {
            let b = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
            if self.is_raining_at(b) || self.is_raining_at([b[0], (pos[1] + size).floor() as i32, b[2]]) {
                fire = 0;
            }
        }
        // `playEntityOnFireExtinguishedSound`, at most once a second.
        let out = was_on_fire && (fire <= 0 || immune);
        // Not burning and not set alight this tick: back to no fire at all.
        if (fire <= 0 || immune) && fire <= before {
            fire = 0;
        }
        let Some(e) = self.entities.get_mut(&id) else { return };
        e.fire = fire;
        if out && e.extinguish_cooldown <= 0 {
            e.extinguish_cooldown = 20;
            let pitch = 1.6 + (fastrand::f32() - fastrand::f32()) * 0.4;
            self.entity_sound("entity.generic.extinguish_fire", "", pos, 0.7, pitch);
            self.goes_out(pos, size, size);
        }
    }

    /// Something of this size that burned goes out in water or rain, as Mojang's Bedrock server
    /// tells it: a hiss, and smoke from the corner of its box.
    pub(super) fn goes_out(&self, pos: [f64; 3], width: f64, height: f64) {
        /// Bedrock's level event for something that fizzles out, and the smoke it makes.
        const FIZZ: (i32, i32) = (2029, 513);
        let corner = [pos[0] - width / 2.0, pos[1], pos[2] - width / 2.0];
        self.broadcast_near(pos, 64.0, Event::BedrockLevelEvent { pos: corner.map(|v| v as f32), id: FIZZ.0, data: FIZZ.1 });
        let middle = [pos[0], pos[1] + height / 2.0, pos[2]];
        self.broadcast_near(middle, 16.0, Event::LevelSound { pos: middle, name: "fizz", extra: -1, state: 0, entity: "" });
    }

    /// `Entity.igniteForTicks`.
    pub(super) fn entity_ignite(&mut self, id: i32, ticks: i32) {
        if let Some(e) = self.entities.get_mut(&id)
            && e.fire < ticks
        {
            e.fire = ticks;
        }
    }

    /// `ItemEntity.hurtServer` and `ExperienceOrb.hurtServer` for fire, lava and cactus:
    /// health goes down by the damage (whole points), an item lets listening sculk know,
    /// and at 0 it is destroyed (a bundle or filled shulker box spills). `at` is where it
    /// is hurt, if not where it stands now. Whether it was hurt.
    pub(super) fn entity_hurt(&mut self, id: i32, kind: DamageKind, amount: f32, at: Option<[f64; 3]>) -> bool {
        let Some(e) = self.entities.get_mut(&id) else { return false };
        // `isInvulnerableToBase`: fire does nothing to what is immune to it, and nothing that
        // respects invulnerability hurts an invulnerable item or orb.
        if (kind.is_fire() && fire_immune(e)) || (invulnerable(e) && !kind.bypasses_invulnerability()) {
            return false;
        }
        let item = match &e.body {
            Body::Item { stack, .. } => {
                if stack.resists(kind) {
                    return false;
                }
                true
            }
            Body::Xp { .. } => false,
            Body::Falling(_) => {
                e.told.hurt = true;
                return false;
            }
            Body::Tnt(_) => return false,
        };
        e.told.hurt = true;
        e.health = (e.health as f32 - amount) as i16;
        let pos = at.unwrap_or(e.pos);
        let dead = e.health <= 0;
        if item {
            self.game_event(GameEvent::EntityDamage, pos, GameCtx::NONE);
        }
        if dead && let Some(e) = self.remove_light(id) {
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            if let Body::Item { stack, .. } = &e.body {
                self.item_destroyed(pos, stack);
            }
            self.keep_gone(id, e);
        }
        true
    }
}
