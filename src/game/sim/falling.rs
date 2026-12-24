//! Falling blocks, ported from vanilla 26.4.1 `FallingBlock`, `Fallable` and
//! `FallingBlockEntity`: sand, gravel, concrete powder (sets in water), anvils (hurt what
//! they land on and chip), dragon eggs, suspicious sand and gravel (break when they land),
//! and falling stalactites. A falling block is a simple entity (sim.rs `Body::Falling`).

use super::item_motion::{AIR_DRAG, Room};
use super::update::*;
use super::*;
use crate::game::{Fall, Landing};
use crate::game::mob::MobType;

/// The falling block entity's width and height.
pub(super) const SIZE: f64 = 0.98_f32 as f64;

/// What a falling block entity carries (vanilla `FallingBlockEntity` fields).
#[derive(Clone)]
pub(super) struct Falling {
    pub state: u16,
    /// Where it began to fall; one that was summoned or loaded does not know.
    pub start: P,
    pub time: i32,
    pub drop_item: bool,
    pub cancel_drop: bool,
    /// Damage per block fallen and the most it does (`setHurtsEntities`).
    pub hurt: Option<(f32, i32)>,
}

/// Which `Fallable` a block is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game) enum Fb {
    /// Sand, red sand, gravel (`ColoredFallingBlock`).
    Plain,
    Concrete,
    Anvil,
    DragonEgg,
    /// Suspicious sand and gravel (`BrushableBlock`).
    Brushable,
}

fn class_of(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}

fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

/// The blocks that fall when nothing holds them up.
pub(in crate::game) fn fallable(state: u16) -> Option<Fb> {
    match class_of(state) {
        "ColoredFallingBlock" | "FallingBlock" | "SandBlock" => Some(Fb::Plain),
        "ConcretePowderBlock" => Some(Fb::Concrete),
        "AnvilBlock" => Some(Fb::Anvil),
        "DragonEggBlock" => Some(Fb::DragonEgg),
        "BrushableBlock" => Some(Fb::Brushable),
        _ => None,
    }
}

/// `FallingBlock.isFree`: a falling block passes through this.
pub(in crate::game) fn is_free(state: u16) -> bool {
    let info = registry().info(state);
    info.has(flag::AIR) || info.has(flag::REPLACEABLE) || kind::of(state) == Kind::Liquid || in_block_tag("fire", state)
}

fn in_block_tag(tag: &str, s: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(s)))
}

fn is_water(state: u16) -> bool {
    crate::game::fluid::of(state).kind == crate::data::behavior::WATER
}

/// The concrete a powder turns into.
fn concrete_of(powder: u16) -> u16 {
    let name = registry().block_of(powder).name;
    def(name.strip_suffix("_powder").unwrap_or(name))
}

/// `ConcretePowderBlock.touchesLiquid`: water beside the block (below only when the block
/// itself holds water), unless the water's face towards it is sturdy.
fn touches_liquid(get: &dyn Fn(P) -> u16, p: P) -> bool {
    let mut test = p;
    for d in 0..6u8 {
        if d != DOWN || is_water(get(test)) {
            test = rel(p, d);
            let s = get(test);
            if is_water(s) && !sturdy(s, d ^ 1) {
                return true;
            }
        }
    }
    false
}

/// `ConcretePowderBlock.getStateForPlacement`: powder placed in or next to water sets.
pub(in crate::game) fn concrete_placement(get: &dyn Fn(P) -> u16, p: P, block: u16) -> u16 {
    if is_water(get(p)) || touches_liquid(get, p) { concrete_of(block) } else { block }
}

/// `FallingBlock.getDelayAfterPlace`.
fn delay(k: Fb) -> u32 {
    if k == Fb::DragonEgg { 5 } else { 2 }
}

/// `AnvilBlock.damage`: anvil, chipped, damaged, then gone.
fn damaged_anvil(state: u16) -> Option<u16> {
    let next = match registry().block_of(state).name {
        "anvil" => "chipped_anvil",
        "chipped_anvil" => "damaged_anvil",
        _ => return None,
    };
    let facing = registry().prop(state, "facing").unwrap_or("north");
    Some(kind::set_str(def(next), "facing", facing))
}

impl Sim {
    /// `FallingBlock.onPlace`.
    pub(super) fn falling_on_place(&mut self, state: u16, p: P) {
        if let Some(k) = fallable(state) {
            self.schedule_block(p, kind::block(state), delay(k), 0);
        }
    }

    /// `FallingBlock.updateShape` (and concrete powder setting next to water).
    pub(super) fn falling_update_shape(&mut self, state: u16, p: P) -> Option<u16> {
        let k = fallable(state)?;
        if k == Fb::Concrete && touches_liquid(&|q| self.bs(q), p) {
            return Some(concrete_of(state));
        }
        self.schedule_block(p, kind::block(state), delay(k), 0);
        Some(state)
    }

    /// `FallingBlock.tick`: with nothing below, the block starts to fall.
    pub(super) fn falling_tick(&mut self, state: u16, p: P) -> bool {
        let Some(k) = fallable(state) else { return false };
        if k == Fb::Brushable {
            // `BrushableBlock.tick`: a block left alone covers itself up again (brush.rs).
            self.brush_reset_tick(state, p);
        }
        if is_free(self.bs(rel(p, DOWN))) && p[1] >= self.dim().min_y() {
            let hurt = (k == Fb::Anvil).then_some((2.0, 40));
            if let Some(id) = self.start_falling(p, state, hurt) {
                if k == Fb::Brushable {
                    if let Some(Body::Falling(f)) = self.entities.get_mut(&id).map(|e| &mut e.body) {
                        f.cancel_drop = true;
                    }
                }
            }
        }
        true
    }

    /// `FallingBlockEntity.fall`: the block leaves its place (any water in it stays) and
    /// falls as an entity. `hurt`: damage per block fallen and the most it does.
    pub(super) fn start_falling(&mut self, p: P, state: u16, hurt: Option<(f32, i32)>) -> Option<i32> {
        let carried = if registry().prop(state, "waterlogged").is_some() { kind::set_str(state, "waterlogged", "false") } else { state };
        let left = crate::game::fluid::of(state).legacy_block();
        if !self.set_and_update(p, left) && self.bs(p) == state {
            // The block stays (a plugin kept it): nothing falls.
            return None;
        }
        let f = Falling { state: carried, start: p, time: 0, drop_item: true, cancel_drop: false, hurt };
        let pos = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
        let id = self.spawn_entity(pos, [0.0; 3], Body::Falling(Box::new(f)));
        self.eng.falls.push(Fall { id, at: p, state: self.bs(p), landed: false });
        Some(id)
    }

    /// `FallingBlockEntity.tick`.
    pub(super) fn tick_falling_block(&mut self, id: i32, room: &mut Room) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        let Body::Falling(f) = &mut e.body else { return };
        if registry().info(f.state).has(flag::AIR) {
            self.remove_falling(id, false);
            return;
        }
        f.time += 1;
        e.vel[1] -= e.gravity();
        let old = e.pos;
        if self.light_move(id, old, room).is_none() {
            return;
        }
        // `handlePortal`: here, between the move and the landing.
        let here = self.dim();
        let left = self.entities.get(&id).filter(|e| e.portal.inside.is_some()).cloned();
        if let Some(new) = self.simple_portal(id)
            && new != id
        {
            // `forceTickAfterTeleportToDuplicate`: on the way into or out of the End the
            // old one still ends its tick, and lands if it can: one block becomes two.
            let Some(ghost) = left.filter(|_| here == Dim::End || self.ent_level(new) == Some(Dim::End)) else { return };
            self.entities.insert(id, ghost);
            self.falling_end(id, old);
            self.entities.remove(&id);
            return;
        }
        self.falling_splash(id, old);
        self.falling_end(id, old);
    }

    /// The end of `FallingBlockEntity.tick`: the landing, or falling on.
    fn falling_end(&mut self, id: i32, old: [f64; 3]) {
        let world = self.world.clone();
        let Some(e) = self.entities.get_mut(&id) else { return };
        let pos = e.pos;
        let Body::Falling(f) = &mut e.body else { return };
        let state = f.state;
        let concrete = fallable(state) == Some(Fb::Concrete);
        let mut bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
        let mut stuck_in_water = concrete && is_water(world.get_block(bp[0], bp[1], bp[2]));
        let speed2 = e.vel.iter().map(|v| v * v).sum::<f64>();
        if concrete && speed2 > 1.0 {
            // A fast powder block sets in the first water source it passed through.
            if let Some(q) = clip_water_source(&world, old, pos) {
                bp = q;
                stuck_in_water = true;
            }
        }
        if !e.on_ground && !stuck_in_water {
            let outside = bp[1] <= world.dim.min_y() || bp[1] >= world.dim.max_y();
            if (f.time > 100 && outside) || f.time > 600 {
                let drop = f.drop_item;
                self.remove_falling(id, drop);
                return;
            }
        } else {
            e.vel = [e.vel[0] * 0.7, e.vel[1] * -0.5, e.vel[2] * 0.7];
            let here = world.get_block(bp[0], bp[1], bp[2]);
            if kind::of(here) != Kind::MovingPiston {
                self.falling_land(id, bp, here, stuck_in_water);
                if !self.entities.contains_key(&id) {
                    return;
                }
            }
        }
        if let Some(e) = self.entities.get_mut(&id) {
            for v in &mut e.vel {
                *v *= AIR_DRAG as f64;
            }
        }
        self.falling_sync(id);
    }

    /// The landing part of `FallingBlockEntity.tick`: place the block if it fits and can
    /// stay, else break it (and drop its item).
    fn falling_land(&mut self, id: i32, bp: P, here: u16, stuck_in_water: bool) {
        let Some(e) = self.entities.get(&id) else { return };
        let Body::Falling(f) = &e.body else { return };
        let (mut state, cancel_drop, drop_item, epos) = (f.state, f.cancel_drop, f.drop_item, e.pos);
        let k = fallable(state);
        if cancel_drop {
            self.remove_falling(id, false);
            self.broken_after_fall(state, bp, id, epos, true);
            return;
        }
        // (`canBeReplaced`: more than one layer of snow stays.)
        let may_replace = place::gives_way(here);
        let continues = is_free(self.bs(rel(bp, DOWN))) && !(k == Some(Fb::Concrete) && stuck_in_water);
        let survives = self.block_can_survive(state, bp) && !continues;
        let drops = drop_item && self.rules.bool("entity_drops");
        if may_replace && survives {
            if registry().prop(state, "waterlogged").is_some() {
                let fl = crate::game::fluid::of(here);
                if fl.source && fl.kind == crate::data::behavior::WATER {
                    state = kind::set_str(state, "waterlogged", "true");
                }
            }
            if self.set_and_update(bp, state) {
                // (The clients lose the entity once they have the block.)
                self.eng.landed.push(Landing { id, at: bp, state: self.bs(bp) });
                self.eng.falls.push(Fall { id, at: bp, state: self.bs(bp), landed: true });
                let tile = self.remove_light(id).and_then(|mut e| e.more.as_mut().and_then(|m| m.tile.take()));
                self.on_land(state, bp, here);
                if let Some(t) = tile {
                    self.falling_tile(bp, t);
                }
            } else if drops {
                self.remove_falling(id, false);
                self.broken_after_fall(state, bp, id, epos, false);
                self.drop_falling_item(state, epos);
            }
        } else {
            self.remove_falling(id, false);
            if drops {
                self.broken_after_fall(state, bp, id, epos, false);
                self.drop_falling_item(state, epos);
            }
        }
    }

    /// `BlockState.canSurvive`.
    pub(super) fn block_can_survive(&self, state: u16, p: P) -> bool {
        use crate::world::worldgen::feature::{level::P as At, survive};
        survive::can_survive(&*self.world, At { x: p[0], y: p[1], z: p[2] }, state)
    }

    /// `Fallable.onLand`.
    fn on_land(&mut self, state: u16, p: P, replaced: u16) {
        match fallable(state) {
            Some(Fb::Anvil) => self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1031, bedrock: 1022, data: 0 }),
            Some(Fb::Concrete) => {
                if is_water(replaced) || touches_liquid(&|q| self.bs(q), p) {
                    self.set_and_update(p, concrete_of(state));
                }
            }
            _ => {}
        }
    }

    /// The block entity of a block that landed takes the `TileEntityData` it fell with, key
    /// by key.
    fn falling_tile(&mut self, p: P, data: crate::nbt::Compound) {
        let target = super::commands::data::DataTarget::Block(p);
        let Ok(mut c) = self.data_get_root(&target) else { return };
        for (k, v) in data.0 {
            c.insert(k, v);
        }
        let _ = self.data_put_root(&target, c);
    }

    /// `Fallable.onBrokenAfterFall`. `worn`: it broke of the fall, and not for want of a place.
    fn broken_after_fall(&mut self, state: u16, p: P, id: i32, pos: [f64; 3], worn: bool) {
        let broken = Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 0, bedrock: 2001, data: crate::data::java_to_bedrock()[state as usize] as i32 };
        match fallable(state) {
            Some(Fb::Anvil) => {
                // (Bedrock shows an anvil without a place as any block that breaks.)
                self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1029, bedrock: if worn { 1020 } else { 0 }, data: 0 });
                if !worn {
                    self.broadcast_near(pos_f(p), 64.0, broken);
                }
            }
            // Suspicious sand and gravel crumble where they land.
            Some(Fb::Brushable) => {
                self.broadcast(Event::BlockBroken { by: -1, x: p[0], y: p[1], z: p[2], state });
                // (The middle of the falling block, which is 0.98 high.)
                self.game_event(GameEvent::BlockDestroy, [pos[0], pos[1] + 0.49, pos[2]], GameCtx::by(id));
            }
            _ if super::speleothem::kind_of(state).is_some() => self.speleothem_broken_after_fall(state, p, false),
            // Java shows nothing but the item.
            _ => self.broadcast_near(pos_f(p), 64.0, broken),
        }
    }

    /// What falls into water splashes on Bedrock. (On Java it makes no sound.)
    fn falling_splash(&self, id: i32, old: [f64; 3]) {
        let Some(e) = self.entities.get(&id) else { return };
        let wet = |p: [f64; 3]| is_water(self.bs(p.map(|c| c.floor() as i32)));
        if wet(e.pos) && !wet(old) {
            let speed = (e.vel[1].abs() * 0.2).min(1.0) as f32;
            let pos = [e.pos[0], e.pos[1] + 0.49, e.pos[2]];
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "splash", extra: crate::game::splash_data(speed), state: 0, entity: "minecraft:falling_block" });
        }
    }

    /// `Entity.spawnAtLocation(block)`: the block's item where the entity was.
    fn drop_falling_item(&mut self, state: u16, pos: [f64; 3]) {
        let own = crate::plugin::content::get().and_then(|c| Some(c.block_item(c.block_at(state)?)));
        let item = || Some(ItemStack::new(crate::data::items::item_for_block(kind::block(state))?, 1));
        if let Some(stack) = own.or_else(item) {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
        }
    }

    /// `FallingBlockEntity.causeFallDamage`: living things in the block's box take
    /// damage; anvils may chip.
    pub(super) fn falling_fall_damage(&mut self, id: i32, fall: f64) {
        let Some(e) = self.entities.get(&id) else { return };
        let Body::Falling(f) = &e.body else { return };
        let Some((per, max)) = f.hurt else { return };
        let n = (fall - 1.0).ceil() as i32;
        if n < 0 {
            return;
        }
        let state = f.state;
        let pos = e.pos;
        let bb = Aabb::at(pos, SIZE, SIZE);
        let kind = if fallable(state) == Some(Fb::Anvil) {
            DamageKind::FallingAnvil
        } else if super::speleothem::kind_of(state).is_some() {
            DamageKind::FallingStalactite
        } else {
            DamageKind::FallingBlock
        };
        let damage = ((n as f32 * per).floor() as i32).min(max) as f32;
        let players: Vec<i32> = self
            .players
            .values()
            .filter(|p| !p.dead && p.gamemode != 1 && p.gamemode != 3 && p.bb().intersects(&bb))
            .map(|p| p.snap.id)
            .collect();
        let mobs: Vec<i32> = self.entities_in_box(&bb).into_iter().map(|(m, _)| m).filter(|m| self.mobs.list.get(m).is_some_and(|m| m.alive() && m.t.has(MobType::LIVING))).collect();
        for p in players {
            self.note_direct_of(id); // the death message names the falling block
            self.eng.damage_from = Some(super::shield::DamageFrom { shot: Some(id), ..super::shield::DamageFrom::at(pos, None) });
            self.hurt(p, damage, kind, None, 0.0);
        }
        for m in mobs {
            self.hurt_mob_with(m, damage, crate::game::mob::Damage { pos: Some(pos), direct: Some(id), ..crate::game::mob::Damage::of(kind) });
        }
        if fallable(state) == Some(Fb::Anvil) && damage > 0.0 && fastrand::f32() < 0.05 + n as f32 * 0.05 {
            if let Some(Body::Falling(f)) = self.entities.get_mut(&id).map(|e| &mut e.body) {
                match damaged_anvil(f.state) {
                    Some(s) => f.state = s,
                    None => f.cancel_drop = true,
                }
            }
        }
    }

    /// Remove a falling block entity, dropping its block's item if `drop` (and the
    /// game rule lets entities drop things).
    fn remove_falling(&mut self, id: i32, drop: bool) {
        let Some(e) = self.remove_light(id) else { return };
        self.broadcast(Event::EntitiesRemoved(vec![id]));
        if let (true, Body::Falling(f)) = (drop && self.rules.bool("entity_drops"), &e.body) {
            self.drop_falling_item(f.state, e.pos);
        }
    }

    /// Position corrections every 20 ticks (vanilla's update interval for falling blocks),
    /// and whenever the block stops.
    fn falling_sync(&mut self, id: i32) {
        let tick = self.tick;
        let Some(e) = self.entities.get_mut(&id).filter(|e| !e.rides()) else { return };
        if (tick as i64 + id as i64) % 20 != 0 && !e.on_ground {
            return;
        }
        let dp = (0..3).map(|a| (e.pos[a] - e.sent_pos[a]).abs()).fold(0.0, f64::max);
        let dv = (0..3).map(|a| (e.vel[a] - e.sent_vel[a]).abs()).fold(0.0, f64::max);
        if dp > 1e-3 || dv > 1e-3 {
            e.sent_pos = e.pos;
            e.sent_vel = e.vel;
            let ev = Event::EntitiesMoved(vec![(id, e.pos, e.vel)]);
            self.broadcast(ev);
        }
    }
}

fn pos_f(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// The first water source (or block holding a source) on the way from `from` to `to`, if
/// no solid block comes first (`Level.clip` with `Fluid.SOURCE_ONLY`). Falling blocks move
/// almost straight down, so the column under the block's centre is walked.
fn clip_water_source(world: &World, from: [f64; 3], to: [f64; 3]) -> Option<P> {
    let (x, z) = (to[0].floor() as i32, to[2].floor() as i32);
    let (y0, y1) = (from[1].floor() as i32, to[1].floor() as i32);
    let step = if y1 < y0 { -1 } else { 1 };
    let mut y = y0;
    loop {
        let s = world.get_block(x, y, z);
        let fl = crate::game::fluid::of(s);
        if fl.source && fl.kind == crate::data::behavior::WATER {
            return Some([x, y, z]);
        }
        if !registry().shapes[registry().info(s).shape as usize].is_empty() {
            return None;
        }
        if y == y1 {
            return None;
        }
        y += step;
    }
}
