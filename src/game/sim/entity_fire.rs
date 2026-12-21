//! Dropped items and experience orbs in fire, lava and cactus: vanilla `Entity.baseTick`'s
//! burning, `applyEffectsFromBlocks` over the blocks an item or orb moved through this tick
//! (a resting item feels its last move again), and `ItemEntity.hurtServer` /
//! `ExperienceOrb.hurtServer`. Both have 5 health, so an item in fire is gone in 3 ticks and
//! one in lava in 2. An item whose `damage_resistant` lists fire (netherite) never burns.

use super::environment::cauldron_content;
use super::update::P;
use super::*;
use crate::data::behavior::LAVA;
use crate::game::DamageKind;
use crate::game::mob::blocks::{self as mblocks, Special};
use crate::game::mob::motion::{deflate, expand_towards, swept_hits};

/// Vanilla `1.0E-5F`, the shrink of the box that checks the blocks an entity is inside.
const INSIDE_EPS: f64 = 1.0e-5_f32 as f64;

/// What the blocks touched this tick do, collected the way
/// `InsideBlockEffectApplier.StepBasedCollector` collects them and applied in its order:
/// FIRE_IGNITE and its hurts, LAVA_IGNITE and its hurts, then EXTINGUISH (water cauldrons
/// run just before it).
#[derive(Default)]
struct Touched {
    fire: bool,
    fire_hurts: Vec<f32>,
    lava: bool,
    lava_hurts: u8,
    cauldrons: Vec<P>,
    extinguish: bool,
}

/// `ItemStack.canBeHurtBy` turned round: the stack's `damage_resistant` lists the kind. An
/// item without the component on the stack has its default one (netherite: `#is_fire`)
/// unless the stack removes it.
fn item_resists(stack: &ItemStack, kind: DamageKind) -> bool {
    let removed = stack.components.as_ref().is_some_and(|c| c.get("!minecraft:damage_resistant").is_some());
    if stack.component("damage_resistant").is_some() || removed {
        return super::shield::resists(stack, kind);
    }
    stack.info().fire_resistant && kind.is_fire()
}

/// `fireImmune()`: items that resist `in_fire` (netherite); orbs never are.
fn fire_immune(e: &Entity) -> bool {
    matches!(&e.body, Body::Item { stack, .. } if item_resists(stack, DamageKind::InFire))
}

impl Sim {
    /// Burning and block effects for the items and orbs that ticked, each with where it
    /// stood when its tick began.
    pub(super) fn entity_fire(&mut self, ticked: Vec<(i32, [f64; 3])>) {
        for (id, start) in ticked {
            self.entity_burn(id, start);
            self.entity_touch_blocks(id);
        }
    }

    /// `Entity.baseTick` burning: a point of damage every 20th tick of fire, none while in
    /// lava (which hurts on its own), and the fire burns down by one.
    fn entity_burn(&mut self, id: i32, start: [f64; 3]) {
        self.entity_burn_hurt(id, start);
        // `setSharedFlagOnFire(remainingFireTicks > 0)`, at the end of `baseTick`: clients
        // show the flames from the tick after it caught fire.
        if let Some(e) = self.entities.get_mut(&id) {
            let on = e.fire > 0;
            if on != e.on_fire {
                e.on_fire = on;
                let snap = e.snapshot(id);
                self.broadcast(Event::EntityFlags(snap));
            }
        }
    }

    fn entity_burn_hurt(&mut self, id: i32, start: [f64; 3]) {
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
        let size = e.size();
        if tick_hurts && !self.entity_in_lava(start, size) {
            self.entity_hurt(id, DamageKind::OnFire, 1.0, Some(start));
        }
    }

    /// `Entity.isInLava` as `updateFluidInteraction` finds it: the box, shrunk by 0.001,
    /// reaches below the top of some lava.
    fn entity_in_lava(&self, pos: [f64; 3], size: f64) -> bool {
        let b = deflate(&Aabb::at(pos, size, size), 0.001);
        let lo = b.min.map(|v| v.floor() as i32);
        let hi = b.max.map(|v| v.ceil() as i32);
        for x in lo[0]..hi[0] {
            for y in lo[1]..hi[1] {
                for z in lo[2]..hi[2] {
                    let (f, h) = self.fluid_height_at(x, y, z);
                    if f.kind == LAVA && y as f64 + h >= b.min[1] {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `applyEffectsFromBlocks` for an item or orb: cactus hurts at once; fire and lava set
    /// it burning and hurt it; water puts it out, and so does rain.
    fn entity_touch_blocks(&mut self, id: i32) {
        let Some(e) = self.entities.get(&id) else { return };
        let Some((from, to)) = e.last_move else { return };
        let (size, before, immune) = (e.size(), e.fire, fire_immune(e));
        let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let moving = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= INSIDE_EPS * INSIDE_EPS;
        let at_from = Aabb::at(from, size, size);
        let small_from = deflate(&at_from, INSIDE_EPS);
        let at_to = deflate(&Aabb::at(to, size, size), INSIDE_EPS);
        let area = expand_towards(&small_from, d);
        let lo = area.min.map(|v| v.floor() as i32);
        let hi = area.max.map(|v| v.floor() as i32);
        let mut t = Touched::default();
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let cell = Aabb { min: [x as f64, y as f64, z as f64], max: [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0] };
                    if moving && !swept_hits(&small_from, d, &cell) && !cell.intersects(&at_to) {
                        continue;
                    }
                    let s = self.world.get_block(x, y, z);
                    if registry().info(s).has(flag::AIR) {
                        continue;
                    }
                    let sp = mblocks::special(s);
                    let in_block = match cauldron_content(s, sp) {
                        None => true,
                        Some(c) => {
                            let o = Aabb { min: [x as f64 + c[0], y as f64 + c[1], z as f64 + c[2]], max: [x as f64 + c[3], y as f64 + c[4], z as f64 + c[5]] };
                            swept_hits(&at_from, d, &o)
                        }
                    };
                    let (f, h) = self.fluid_height_at(x, y, z);
                    let in_fluid = !f.is_empty() && swept_hits(&at_from, d, &Aabb { min: cell.min, max: [cell.max[0], y as f64 + h, cell.max[2]] });
                    if in_block {
                        match sp {
                            // CactusBlock.entityInside hurts straight away.
                            Special::Cactus => {
                                self.entity_hurt(id, DamageKind::Cactus, 1.0, None);
                                if !self.entities.contains_key(&id) {
                                    return;
                                }
                            }
                            Special::Fire | Special::SoulFire => {
                                t.fire = true;
                                t.fire_hurts.push(if sp == Special::SoulFire { 2.0 } else { 1.0 });
                            }
                            Special::LavaCauldron => {
                                t.lava = true;
                                t.lava_hurts += 1;
                            }
                            Special::WaterCauldron => {
                                t.cauldrons.push([x, y, z]);
                                t.extinguish = true;
                            }
                            _ => {}
                        }
                    }
                    if in_fluid {
                        if f.kind == LAVA {
                            t.lava = true;
                            t.lava_hurts += 1;
                        } else {
                            t.extinguish = true;
                        }
                    }
                }
            }
        }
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
            let (pos, orb, tenth) = (e.pos, !matches!(e.body, Body::Item { .. }), e.age % 10 == 0);
            if !immune && self.entity_hurt(id, DamageKind::Lava, 4.0, None) {
                // `shouldPlayLavaHurtSound`: always for an orb; for an item when it was
                // destroyed or on every tenth tick.
                let gone = !self.entities.contains_key(&id);
                if orb || gone || tenth {
                    let pitch = 2.0 + fastrand::f32() * 0.4;
                    self.broadcast(Event::MobSound {
                        java: "entity.generic.burn",
                        bedrock: "fizz",
                        pos,
                        volume: 0.4,
                        pitch,
                        source: 6,
                        entity: "",
                        baby: false,
                        block: 0,
                    });
                }
            }
        }
        if !self.entities.contains_key(&id) {
            return;
        }
        // `LayeredCauldronBlock.entityInside`: a burning item put out in a water cauldron
        // takes a level of water with it.
        for c in t.cauldrons {
            if self.entities.get(&id).is_some_and(|e| e.fire > 0 && !immune) {
                let s = self.bs(c);
                let level = kind::get_int(s, "level");
                let next = if level <= 1 { registry().block("cauldron").map_or(s, |b| b.default) } else { kind::set_int(s, "level", level - 1) };
                self.set_and_update(c, next);
            }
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
        // Not burning and not set alight this tick: back to no fire at all.
        if (fire <= 0 || immune) && fire <= before {
            fire = 0;
        }
        if let Some(e) = self.entities.get_mut(&id) {
            e.fire = fire;
        }
    }

    /// `Entity.igniteForTicks`.
    fn entity_ignite(&mut self, id: i32, ticks: i32) {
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
    fn entity_hurt(&mut self, id: i32, kind: DamageKind, amount: f32, at: Option<[f64; 3]>) -> bool {
        let Some(e) = self.entities.get_mut(&id) else { return false };
        // `isInvulnerableToBase`: fire does nothing to what is immune to it.
        if kind.is_fire() && fire_immune(e) {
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
        if dead && let Some(e) = self.entities.remove(&id) {
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            if let Body::Item { stack, .. } = &e.body {
                self.item_destroyed(pos, stack);
            }
        }
        true
    }
}
