//! What the world does to players, ported from vanilla 26.4.1 `Entity.baseTick`,
//! `LivingEntity.baseTick` and `aiStep`, and `Entity.applyEffectsFromBlocks`: burning
//! (being on fire, fire blocks, lava), drowning, suffocating inside blocks, cactus, sweet
//! berry bushes, magma blocks, wither roses, water and lava cauldrons, and freezing in powder
//! snow. Lit campfires burn through campfire.rs. Mobs get the same from mob/motion.rs.

use super::*;
use crate::data::blocks::{flag as bflag, registry};
use crate::game::fluid;
use crate::game::mob::blocks::{self as mblocks, Special};
use crate::game::mob::motion;
use crate::game::mob::vehicle::boat;

/// `Player.getFireImmuneTicks`: ticks of standing in fire before catching it.
const FIRE_IMMUNE_TICKS: i32 = 20;
const MAX_AIR: i32 = 300;
/// `Entity.getTicksRequiredToFreeze`.
const TICKS_TO_FREEZE: i32 = 140;

// `InsideBlockEffectType`, in the order they apply.
const FREEZE: usize = 0;
const CLEAR_FREEZE: usize = 1;
const FIRE_IGNITE: usize = 2;
const LAVA_IGNITE: usize = 3;
const EXTINGUISH: usize = 4;

/// Work queued around an inside effect (`InsideBlockEffectApplier.runBefore/runAfter`).
enum After {
    Hurt(DamageKind, f32),
    LavaHurt,
    /// Burning players melt the powder snow they stand in.
    MeltPowderSnow([i32; 3]),
    /// Burning players put out in a water cauldron lower its level.
    LowerCauldron([i32; 3]),
}

/// The inside effects collected this tick (vanilla `InsideBlockEffectApplier.StepBasedCollector`).
#[derive(Default)]
struct Inside {
    on: [bool; 5],
    before: Vec<(usize, After)>,
    after: Vec<(usize, After)>,
}

/// Creative and spectator players (vanilla `abilities.invulnerable`).
#[inline]
fn invulnerable(p: &Player) -> bool {
    p.gamemode == 1 || p.gamemode == 3
}

/// `Player.setRemainingFireTicks`: invulnerable players burn for a tick at most.
pub(super) fn set_fire(p: &mut Player, ticks: i32) {
    p.env.fire = if invulnerable(p) { ticks.min(1) } else { ticks };
}

/// `Entity.igniteForTicks`.
pub(super) fn ignite_for(p: &mut Player, ticks: i32) {
    if p.env.fire < ticks {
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
        !st.is_empty() && t.contains(st.id)
    })
}

/// `Entity.freezeForTicks` (powder snow and the freezing effect).
pub(super) fn freeze_for(p: &mut Player, ticks: i32) {
    if can_freeze(p) {
        p.env.frozen = (p.env.frozen + ticks).min(TICKS_TO_FREEZE);
    }
}

/// A player's height: crouching players are 1.5 blocks tall.
/// The player's box height and eye height follow its pose (sim/stance.rs).
pub(super) fn height(p: &Player) -> f64 {
    crate::game::stance::height(p.stance.pose)
}

pub(super) fn eye_y(p: &Player) -> f64 {
    p.snap.pos.y + crate::game::stance::eye_height(p.stance.pose)
}

/// The inside of a cauldron that does something to entities in it.
pub(super) fn cauldron_content(state: u16, sp: Special) -> Option<[f64; 6]> {
    match sp {
        Special::LavaCauldron => Some([2.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0, 14.0 / 16.0, 15.0 / 16.0, 14.0 / 16.0]),
        Special::WaterCauldron => {
            let level = registry().prop(state, "level").and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0);
            Some([2.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0, 14.0 / 16.0, (6.0 + level * 3.0) / 16.0, 14.0 / 16.0])
        }
        _ => None,
    }
}

impl Sim {
    /// `FluidState.getHeight`: full when the same fluid is above.
    pub(super) fn fluid_height_at(&self, x: i32, y: i32, z: i32) -> (fluid::FluidState, f64) {
        let f = fluid::of(self.world.get_block(x, y, z));
        if f.is_empty() {
            return (f, 0.0);
        }
        let h = if fluid::of(self.world.get_block(x, y + 1, z)).kind == f.kind { 1.0 } else { f.own_height() as f64 };
        (f, h)
    }

    /// The player's box overlaps lava (vanilla `isInLava`, the box shrunk by 0.001).
    fn player_in_lava(&self, p: &Player) -> bool {
        self.player_in_fluid(p, crate::data::behavior::LAVA)
    }

    /// `getFluidInteractionBox`: the player's box shrunk by 0.001; in a boat only what is
    /// above its sides.
    fn player_fluid_box(&self, p: &Player) -> Option<Aabb> {
        let b = Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, height(p)).inflate(-0.001, -0.001, -0.001);
        match p.vehicle.and_then(|v| self.mobs.list.get(&v)).filter(|v| boat::is_boat(v.ty)) {
            Some(v) => boat::rider_box(&v.bb(), &super::bed::Live(&self.world), b),
            None => Some(b),
        }
    }

    /// The player's box touches a fluid of this kind: vanilla `EntityFluidInteraction.update`
    /// (`isInWater`, `isInLava`).
    fn player_in_fluid(&self, p: &Player, kind: u8) -> bool {
        let Some(b) = self.player_fluid_box(p) else { return false };
        let (lo, hi) = (b.min.map(|v| v.floor() as i32), b.max.map(|v| v.floor() as i32));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let (f, h) = self.fluid_height_at(x, y, z);
                    if f.kind == kind && y as f64 + h >= b.min[1] {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `Entity.isEyeInFluid(WATER)`: the eyes are under water.
    pub(super) fn player_eye_in_water(&self, p: &Player) -> bool {
        let ey = eye_y(p);
        let (x, y, z) = (p.snap.pos.x.floor() as i32, ey.floor() as i32, p.snap.pos.z.floor() as i32);
        let (f, h) = self.fluid_height_at(x, y, z);
        f.kind == crate::data::behavior::WATER
            && ey <= motion::camera_top(&super::bed::Live(&self.world), f.source, y, y as f64 + h, [x, z])
            && self.player_fluid_box(p).is_some_and(|b| b.min[1] <= y as f64 + h && b.min[1].floor() <= y as f64)
    }

    /// `Entity.isInWall`: the eyes are inside a block that suffocates.
    fn player_in_wall(&self, p: &Player) -> bool {
        if p.gamemode == 3 {
            return false;
        }
        let w = PLAYER_WIDTH * 0.8;
        let e = [p.snap.pos.x, eye_y(p), p.snap.pos.z];
        let eb = Aabb { min: [e[0] - w / 2.0, e[1] - 5.0e-7, e[2] - w / 2.0], max: [e[0] + w / 2.0, e[1] + 5.0e-7, e[2] + w / 2.0] };
        let reg = registry();
        for x in eb.min[0].floor() as i32..=eb.max[0].floor() as i32 {
            for y in eb.min[1].floor() as i32..=eb.max[1].floor() as i32 {
                for z in eb.min[2].floor() as i32..=eb.max[2].floor() as i32 {
                    let info = reg.info(self.world.get_block(x, y, z));
                    // `isSuffocating` defaults to full, motion-blocking cubes, as conductors do.
                    if info.has(bflag::AIR) || !info.has(bflag::CONDUCTOR) {
                        continue;
                    }
                    let hit = reg.shapes[info.shape as usize].iter().any(|s| {
                        let o = Aabb { min: [x as f64 + s[0] as f64, y as f64 + s[1] as f64, z as f64 + s[2] as f64], max: [x as f64 + s[3] as f64, y as f64 + s[4] as f64, z as f64 + s[5] as f64] };
                        o.intersects(&eb)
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
        self.is_raining_at([x, y, z]) || self.is_raining_at([x, (p.snap.pos.y + height(p)).floor() as i32, z])
    }

    /// One tick of the world acting on a player.
    pub(super) fn player_environment(&mut self, id: i32) {
        if !self.players.get(&id).is_some_and(|p| !p.dead) {
            return;
        }
        self.env_base_tick(id);
        self.env_block_effects(id);
        self.env_freezing(id);
        // LivingEntity.tick: arrows and stingers fall out in time.
        if let Some(e) = self.players.get_mut(&id).map(|p| &mut p.env) {
            e.arrows = e.stuck[0].tick(e.arrows);
            e.stingers = e.stuck[1].tick(e.stingers);
        }
        self.env_sync(id);
    }

    /// `Entity.baseTick` (burning) and `LivingEntity.baseTick` (walls, breath).
    fn env_base_tick(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let in_water = self.player_in_fluid(p, crate::data::behavior::WATER);
        let in_lava = self.player_in_lava(p);
        let in_wall = self.player_in_wall(p);
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let past_border = self.border_harm(at[0], at[2], &Aabb::at(at, PLAYER_WIDTH, height(p)));
        let eye_water = self.player_eye_in_water(p) && {
            let e = [p.snap.pos.x.floor() as i32, eye_y(p).floor() as i32, p.snap.pos.z.floor() as i32];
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
        p.env.extinguish_cooldown -= 1;
        p.env.in_powder_snow = false;
        if p.env.fire > 0 {
            if p.env.fire % 20 == 0 && !in_lava {
                hurts.push((DamageKind::OnFire, 1.0));
            }
            let f = p.env.fire - 1;
            set_fire(p, f);
        }
        if in_wall {
            hurts.push((DamageKind::InWall, 1.0));
        } else if let Some(harm) = past_border {
            hurts.push((DamageKind::OutsideBorder, harm));
        }
        let water_breathing = [effect::WATER_BREATHING, effect::CONDUIT_POWER, effect::BREATH_OF_THE_NAUTILUS].iter().any(|&e| p.effect(e).is_some());
        let refills = p.effect(effect::BREATH_OF_THE_NAUTILUS).is_none() || p.effect(effect::WATER_BREATHING).is_some() || p.effect(effect::CONDUIT_POWER).is_some();
        if eye_water {
            if !water_breathing && !invulnerable(p) {
                // `decreaseAirSupply`: respiration (oxygen bonus) may keep the breath.
                let bonus = p.attr(crate::game::attribute::OXYGEN_BONUS);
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
        for (kind, amount) in hurts {
            self.hurt(id, amount, kind, None, 0.0);
        }
    }

    /// `Entity.applyEffectsFromBlocks`: the block underfoot (`stepOn`), then every block the
    /// player's box is in (`checkInsideBlocks`), then rain and the fire countdown.
    fn env_block_effects(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        if p.gamemode == 3 {
            return;
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let moved = p.env.last_pos.map_or([0.0; 3], |l| [pos[0] - l[0], pos[1] - l[1], pos[2] - l[2]]);
        let sneaking = p.env.sneaking;
        let frost_walker = p.inv.slots[inventory::FEET].enchantment("frost_walker") > 0;
        let on_ground = p.snap.pos.on_ground;
        let was_on_fire = p.env.fire > 0;
        let was_freezing = p.env.frozen > 0;
        let prev_fire = p.env.fire;
        let b = Aabb::at(pos, PLAYER_WIDTH, height(p));
        let mut hurts: Vec<(DamageKind, f32)> = Vec::new();
        let mut wither = false;
        // `MagmaBlock.stepOn`: careful (sneaking) steps and frost walker don't burn.
        let under = self.world.get_block(pos[0].floor() as i32, (pos[1] - 0.2).floor() as i32, pos[2].floor() as i32);
        if on_ground && mblocks::special(under) == Special::Magma && !sneaking && !frost_walker {
            hurts.push((DamageKind::HotFloor, 1.0));
        }
        // `TurtleEggBlock.stepOn` (vanilla steps happen as the player moves; not under spawn
        // protection).
        let step = [pos[0].floor() as i32, (pos[1] - 0.2).floor() as i32, pos[2].floor() as i32];
        if on_ground && !sneaking && (moved[0] != 0.0 || moved[2] != 0.0) && !self.under_spawn_protection(id, step) {
            self.turtle_egg_trample(step, 100);
        }
        // `SculkSensorBlock.stepOn` and `SculkShriekerBlock.stepOn`.
        if on_ground && mblocks::special(under) == Special::Sculk {
            self.sculk_step_on(step, under, id);
        }
        if on_ground && mblocks::special(under) == Special::BrittleIce {
            self.brittle_ice_step(step, id);
        }
        // `RedStoneOreBlock.stepOn`: not when sneaking.
        if on_ground && !sneaking && super::redstone_ore::is_redstone_ore(under) {
            self.redstone_ore_interact(step);
        }
        let mut inside = Inside::default();
        // The first portal block the player is in (sim/portal.rs).
        let mut portal: Option<(crate::game::player::PortalKind, [i32; 3])> = None;
        // Big dripleaves the player is in (stands on).
        let mut leaves: Vec<[i32; 3]> = Vec::new();
        let inner = Aabb { min: b.min.map(|v| v + 1.0e-5_f32 as f64), max: b.max.map(|v| v - 1.0e-5_f32 as f64) };
        let (lo, hi) = (inner.min.map(|v| v.floor() as i32), inner.max.map(|v| v.floor() as i32));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let s = self.world.get_block(x, y, z);
                    if registry().info(s).has(bflag::AIR) {
                        continue;
                    }
                    let sp = mblocks::special(s);
                    let in_block = match cauldron_content(s, sp) {
                        None => true,
                        Some(c) => {
                            let o = Aabb { min: [x as f64 + c[0], y as f64 + c[1], z as f64 + c[2]], max: [x as f64 + c[3], y as f64 + c[4], z as f64 + c[5]] };
                            o.intersects(&b)
                        }
                    };
                    let (f, h) = self.fluid_height_at(x, y, z);
                    let in_fluid = !f.is_empty() && {
                        let o = Aabb { min: [x as f64, y as f64, z as f64], max: [x as f64 + 1.0, y as f64 + h, z as f64 + 1.0] };
                        o.intersects(&b)
                    };
                    if in_block {
                        if super::flora::is_big_dripleaf(s) {
                            leaves.push([x, y, z]);
                        }
                        match sp {
                            Special::Fire | Special::SoulFire => {
                                inside.on[CLEAR_FREEZE] = true;
                                inside.on[FIRE_IGNITE] = true;
                                inside.after.push((FIRE_IGNITE, After::Hurt(DamageKind::InFire, if sp == Special::SoulFire { 2.0 } else { 1.0 })));
                            }
                            Special::Cactus => hurts.push((DamageKind::Cactus, 1.0)),
                            Special::SweetBerryBush => {
                                let horizontal = moved[0] * moved[0] + moved[2] * moved[2] > 0.0;
                                if registry().prop(s, "age") != Some("0") && horizontal && (moved[0].abs() >= 0.003f32 as f64 || moved[2].abs() >= 0.003f32 as f64) {
                                    hurts.push((DamageKind::SweetBerryBush, 1.0));
                                }
                            }
                            Special::PowderSnow => {
                                inside.before.push((EXTINGUISH, After::MeltPowderSnow([x, y, z])));
                                inside.on[FREEZE] = true;
                                inside.on[EXTINGUISH] = true;
                            }
                            Special::WitherRose => wither = true,
                            Special::LavaCauldron => {
                                inside.on[LAVA_IGNITE] = true;
                                inside.after.push((LAVA_IGNITE, After::LavaHurt));
                            }
                            Special::WaterCauldron => {
                                inside.before.push((EXTINGUISH, After::LowerCauldron([x, y, z])));
                                inside.on[EXTINGUISH] = true;
                            }
                            Special::NetherPortal if portal.is_none() => portal = Some((crate::game::player::PortalKind::Nether, [x, y, z])),
                            Special::EndGateway if portal.is_none() => portal = Some((crate::game::player::PortalKind::Gateway, [x, y, z])),
                            Special::EndPortal if portal.is_none() => {
                                // `EndPortalBlock.SHAPE`: only the middle of the block counts.
                                let o = Aabb { min: [x as f64, y as f64 + 6.0 / 16.0, z as f64], max: [x as f64 + 1.0, y as f64 + 12.0 / 16.0, z as f64 + 1.0] };
                                if o.intersects(&b) {
                                    portal = Some((crate::game::player::PortalKind::End, [x, y, z]));
                                }
                            }
                            _ => {}
                        }
                    }
                    if in_fluid {
                        if f.kind == crate::data::behavior::WATER {
                            inside.on[EXTINGUISH] = true;
                        } else {
                            inside.on[CLEAR_FREEZE] = true;
                            inside.on[LAVA_IGNITE] = true;
                            inside.after.push((LAVA_IGNITE, After::LavaHurt));
                        }
                    }
                }
            }
        }
        if let Some((kind, at)) = portal {
            self.player_in_portal(id, kind, at);
        }
        for leaf in leaves {
            self.dripleaf_stood_on(leaf, pos[1], on_ground);
        }
        for (kind, amount) in hurts {
            self.hurt(id, amount, kind, None, 0.0);
        }
        if wither && self.s.difficulty != 0 {
            // `WitherRoseBlock.entityInside` (creative players get it too, like vanilla).
            self.add_effect(id, effect::Effect::new(effect::WITHER, 40, 0));
        }
        self.apply_inside(id, inside);
        let in_rain = self.players.get(&id).is_some_and(|p| self.player_in_rain(p));
        let Some(p) = self.players.get_mut(&id) else { return };
        if in_rain {
            p.env.fire = p.env.fire.min(0);
        }
        let extinguished = (was_on_fire && p.env.fire <= 0) || (was_freezing && p.env.frozen <= 0);
        let ignited = p.env.fire > prev_fire;
        if p.env.fire <= 0 && !ignited {
            set_fire(p, -FIRE_IMMUNE_TICKS);
        }
        p.env.last_pos = Some(pos);
        if extinguished && p.env.extinguish_cooldown <= 0 {
            // `playEntityOnFireExtinguishedSound`.
            p.env.extinguish_cooldown = 20;
            let pitch = 1.6 + (fastrand::f32() - fastrand::f32()) * 0.4;
            self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.generic.extinguish_fire", bedrock: "extinguish.fire", pos, volume: 0.7, pitch });
        }
    }

    /// Run the collected inside effects in their vanilla order, each with the work queued
    /// before and after it.
    fn apply_inside(&mut self, id: i32, inside: Inside) {
        for t in 0..5 {
            for (tt, a) in &inside.before {
                if *tt == t {
                    self.inside_after(id, a);
                }
            }
            if inside.on[t] {
                let Some(p) = self.players.get_mut(&id) else { return };
                if p.dead {
                    return;
                }
                match t {
                    FREEZE => {
                        p.env.in_powder_snow = true;
                        freeze_for(p, 1);
                    }
                    CLEAR_FREEZE => p.env.frozen = 0,
                    FIRE_IGNITE => {
                        // `BaseFireBlock.fireIgnite` for players: 1 or 2 ticks closer to
                        // catching fire, then 8 seconds of burning.
                        if p.env.fire < 0 {
                            p.env.fire += 1;
                        } else {
                            let f = p.env.fire + fastrand::i32(1..3);
                            set_fire(p, f);
                        }
                        if p.env.fire >= 0 {
                            ignite_for(p, 160);
                        }
                    }
                    LAVA_IGNITE => ignite_for(p, 300),
                    _ => p.env.fire = p.env.fire.min(0),
                }
            }
            for (tt, a) in &inside.after {
                if *tt == t {
                    self.inside_after(id, a);
                }
            }
        }
    }

    fn inside_after(&mut self, id: i32, a: &After) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead {
            return;
        }
        let on_fire = p.env.fire > 0;
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        match *a {
            After::Hurt(kind, amount) => {
                self.hurt(id, amount, kind, None, 0.0);
            }
            After::LavaHurt => {
                if self.hurt(id, 4.0, DamageKind::Lava, None, 0.0) {
                    let pitch = 2.0 + fastrand::f32() * 0.4;
                    self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.generic.burn", bedrock: "fizz", pos, volume: 0.4, pitch });
                }
            }
            After::MeltPowderSnow(b) => {
                if on_fire && self.players.get(&id).is_some_and(|p| p.gamemode != 2) {
                    self.destroy_block_world(b, false, update::UPDATE_LIMIT);
                }
            }
            After::LowerCauldron(b) => {
                if on_fire && self.players.get(&id).is_some_and(|p| p.gamemode != 2) {
                    self.doused_in_cauldron(b);
                }
            }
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
    fn env_sync(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.snap.look.on_fire != (p.env.fire > 0) || p.snap.look.frozen != p.env.frozen {
            let speed_changed = (p.snap.look.frozen > 0) != (p.env.frozen > 0) || p.env.frozen > 0;
            p.effects_dirty = true;
            if speed_changed {
                p.refresh_attrs();
            }
        }
        if p.env.air != p.env.air_sent {
            p.env.air_sent = p.env.air;
            p.send(Event::Air { air: p.env.air });
        }
    }
}
