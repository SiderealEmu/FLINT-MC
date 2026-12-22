//! Dropped items and experience orbs in fire, lava and cactus: vanilla `Entity.baseTick`'s
//! burning, the end of `applyEffectsFromBlocks` once the blocks an item or orb moved
//! through are found (sim/item_motion.rs; a resting item feels its last move again), and
//! `ItemEntity.hurtServer` / `ExperienceOrb.hurtServer`. Both have 5 health, so an item in
//! fire is gone in 3 ticks and one in lava in 2. An item whose `damage_resistant` lists fire
//! (netherite) never burns.

use super::item_motion::Touched;
use super::*;
use crate::game::DamageKind;
use crate::game::mob::blocks::Special;

/// `ItemStack.canBeHurtBy` turned round: the stack's `damage_resistant` lists the kind. An
/// item without the component on the stack has its default one (netherite: `#is_fire`)
/// unless the stack removes it.
pub(super) fn item_resists(stack: &ItemStack, kind: DamageKind) -> bool {
    let removed = stack.components.as_ref().is_some_and(|c| c.get("!minecraft:damage_resistant").is_some());
    if stack.component("damage_resistant").is_some() || removed {
        return super::shield::resists(stack, kind);
    }
    stack.info().fire_resistant && kind.is_fire()
}

/// `Entity.isInvulnerable`: `Invulnerable`, or a moment of `invulnerable_time` left.
pub(super) fn invulnerable(e: &Entity) -> bool {
    e.invulnerable || e.invulnerable_time > 0
}

/// `fireImmune()`: lit TNT and items that resist `in_fire` (netherite).
pub(super) fn fire_immune(e: &Entity) -> bool {
    match &e.body {
        Body::Item { stack, .. } => item_resists(stack, DamageKind::InFire),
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
                let snap = e.snapshot(id);
                self.broadcast(Event::EntityFlags(snap));
            }
        }
    }

    /// The end of `applyEffectsFromBlocks` for a light entity, once its blocks are found
    /// (sim/item_motion.rs): fire and lava set it burning and hurt it; water, a water
    /// cauldron or powder snow puts it out (a burning item melts powder snow, and takes a
    /// level from a cauldron), and so does rain. `before` is its fire before the blocks.
    pub(super) fn apply_touched(&mut self, id: i32, t: Touched, before: i32, was_on_fire: bool) {
        let Some(e) = self.entities.get(&id) else { return };
        let (size, immune) = (e.size(), fire_immune(e));
        // `BaseFireBlock.fireIgnite` (an item's fire is never below 0) and `igniteForSeconds(8)`.
        if t.fire && !immune {
            self.entity_ignite(id, 160);
        }
        for dmg in t.fire_hurts {
            self.entity_hurt(id, DamageKind::InFire, dmg, None);
            if !self.entities.contains_key(&id) {
                return;
            }
        }
        // `Entity.lavaIgnite` (15 seconds) and `lavaHurt`.
        if t.lava && !immune {
            self.entity_ignite(id, 300);
        }
        for _ in 0..t.lava_hurts {
            let Some(e) = self.entities.get(&id) else { return };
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
        if !self.entities.contains_key(&id) {
            return;
        }
        for (c, sp) in t.before_extinguish {
            if !self.entities.get(&id).is_some_and(|e| e.fire > 0 && !immune) {
                continue;
            }
            if sp == Special::PowderSnow {
                // PowderSnowBlock.entityInside: a burning thing melts it (mob griefing).
                if self.rules.bool("mob_griefing") {
                    self.destroy_block_world(c, false, 512);
                }
                continue;
            }
            // `LayeredCauldronBlock.entityInside`: a burning item put out in a water
            // cauldron takes a level of water with it.
            let s = self.bs(c);
            let level = kind::get_int(s, "level");
            let next = if level <= 1 { registry().block("cauldron").map_or(s, |b| b.default) } else { kind::set_int(s, "level", level - 1) };
            self.set_and_update(c, next);
        }
        let Some(e) = self.entities.get(&id) else { return };
        let (pos, mut fire) = (e.pos, e.fire);
        if t.extinguish {
            fire = fire.min(0);
        }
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
            self.entity_sound("entity.generic.extinguish_fire", "extinguish.fire", pos, 0.7, pitch);
        }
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
                if item_resists(stack, kind) {
                    return false;
                }
                true
            }
            Body::Xp { .. } => false,
            _ => return false,
        };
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
        }
        true
    }
}
