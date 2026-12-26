//! Fishing, ported from vanilla 26.4.1 `FishingHook` and `FishingRodItem`: casting a
//! bobber, hooking entities and pulling them in, and catching fish.
//!
//! A bobber flies until it lands in water (then it bobs) or catches on an entity (then it
//! rides along). In water a fish is lured (100 to 600 ticks, less with lure, sooner in the
//! rain and later under cover), swims up over 20 to 80 ticks leaving a wake, and bites for
//! 20 to 40 ticks. Reeling in then rolls `gameplay/fishing` with the rod's luck, and in open
//! water the treasure table may come up. Java clients draw the bobber, its dip and the line
//! themselves; Bedrock clients get its moves, its owner (for the line), what it caught on,
//! and the particles.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::enchant::JavaRandom;
use crate::game::fluid;
use crate::game::mob::projectile::HookState;

/// `FishingHook.MAX_OUT_OF_WATER_TIME`.
const MAX_OUT_OF_WATER: i32 = 10;
/// `FishingHook.retrieve`'s entity event: the client pulls the hooked entity in (its own
/// player).
const PULL_EVENT: u8 = 31;
/// Bedrock's actor events of a bobber (BDS 1.26.71): where the fish swims, seen from the
/// bobber, that it bites, and where in the world the water splashes before it comes.
const BEDROCK_FISH_SWIMS: u8 = 12;
const BEDROCK_FISH_BITES: u8 = 13;
const BEDROCK_FISH_TEASES: u8 = 14;
/// `FishingHook.GRAVITY`.
const GRAVITY: f64 = 0.03_f32 as f64;

/// `FishingHook.OpenWaterType`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenWater {
    Above,
    Inside,
    Invalid,
}

impl Sim {
    /// `FishingHook.tick`.
    pub(super) fn bobber_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        // `Projectile.tick` first: the shot, leaving the owner, burning and water.
        self.projectile_tick_tail(m, owner);
        if m.removed {
            return;
        }
        // (Vanilla's stays while they are in another dimension, less than 32 blocks from here as numbers
        // go, but nobody can reel it in there.)
        let Some(o) = owner.filter(|o| o.player && self.players.get(&o.id).is_none_or(|p| p.snap.dim == self.players.dim)) else {
            m.removed = true;
            return;
        };
        if self.should_stop_fishing(m, o.id) {
            m.removed = true;
            return;
        }
        let on_ground = m.on_ground;
        let p = pj::proj_mut(m).unwrap();
        p.life = if on_ground { p.life + 1 } else { 0 };
        if p.life >= 1200 {
            m.removed = true;
            return;
        }
        let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        let f = fluid::of(self.world.get_block(bp[0], bp[1], bp[2]));
        let water = f.kind == crate::data::behavior::WATER;
        let liquid = if !water {
            0.0
        } else if fluid::of(self.world.get_block(bp[0], bp[1] + 1, bp[2])).kind == f.kind {
            1.0
        } else {
            f.own_height()
        };
        let in_water = liquid > 0.0;
        let h = pj::hook(m).unwrap().clone();
        match h.state {
            HookState::Flying => {
                if h.hooked.is_some() {
                    m.vel = [0.0; 3];
                    pj::proj_mut(m).unwrap().hook.state = HookState::HookedInEntity;
                    return;
                }
                if in_water {
                    m.vel = [m.vel[0] * 0.3, m.vel[1] * 0.2, m.vel[2] * 0.3];
                    pj::proj_mut(m).unwrap().hook.state = HookState::Bobbing;
                    return;
                }
                // `checkCollision`.
                if let Some(hit) = self.bobber_move_hit(m, owner) {
                    self.hit_target_or_deflect(m, owner, hit);
                }
                if m.removed {
                    return;
                }
            }
            HookState::HookedInEntity => {
                if let Some(t) = h.hooked {
                    match self.hooked_anchor(t) {
                        Some(at) => m.pos = at,
                        None => {
                            pj::set_hooked(m, None);
                            pj::proj_mut(m).unwrap().hook.state = HookState::Flying;
                        }
                    }
                }
                return;
            }
            HookState::Bobbing => {
                let v = m.vel;
                let mut force = m.pos[1] + v[1] - bp[1] as f64 - liquid as f64;
                // (`Math.signum`: nothing pulls at one that lies just there.)
                if force.abs() < 0.01 && force != 0.0 {
                    force += force.signum() * 0.1;
                }
                let r = m.rng.float() as f64;
                m.vel = [v[0] * 0.9, v[1] - force * r * 0.2, v[2] * 0.9];
                let open =
                    if h.nibble <= 0 && h.until_hooked <= 0 { true } else { h.open_water && h.out_of_water < MAX_OUT_OF_WATER && self.open_water_at(bp) };
                let hk = &mut pj::proj_mut(m).unwrap().hook;
                hk.open_water = open;
                if in_water {
                    hk.out_of_water = (hk.out_of_water - 1).max(0);
                    if hk.biting {
                        let mut dice = JavaRandom::synced(m.uuid, self.world.game_time());
                        let (a, b) = (dice.next_float(), dice.next_float());
                        m.vel[1] += -0.1 * a as f64 * b as f64;
                        pj::proj_mut(m).unwrap().hook.synced = dice;
                    }
                    self.catching_fish(m, bp);
                } else {
                    hk.out_of_water = (hk.out_of_water + 1).min(MAX_OUT_OF_WATER);
                }
            }
        }
        let hooked = pj::hook(m).is_some_and(|h| h.hooked.is_some());
        if !water && !m.on_ground && !hooked {
            m.vel[1] -= GRAVITY;
        }
        // `move(MoverType.SELF, ...)`: it stops against what it bumps into.
        let movement = m.vel;
        let movement = take_stuck(m, movement);
        let from = m.pos;
        let world = self.world.clone();
        let done = mob::motion::collide(m, &mob::view::Region::new(&world), movement);
        m.pos = add(m.pos, done);
        // (`Mth.equal`: a sideways speed too small to matter is not stopped by anything.)
        let stopped = |i: usize| !mob::motion::mth_equal(done[i], movement[i]);
        let (xc, zc) = (stopped(0), stopped(2));
        m.h_collision = xc || zc;
        m.v_collision = done[1] != movement[1];
        m.on_ground = m.v_collision && movement[1] < 0.0;
        if xc {
            m.vel[0] = 0.0;
        }
        if zc {
            m.vel[2] = 0.0;
        }
        if m.v_collision {
            self.bobber_lands(m, movement[1], done[1]);
        }
        let slow = mob::motion::block_speed_factor(m, &mob::view::Region::new(&world)) as f64;
        (m.vel[0], m.vel[2]) = (m.vel[0] * slow, m.vel[2] * slow);
        let way = Move { from, to: m.pos, asked: Some(movement) };
        self.projectile_block_effects(m, way);
        if m.removed {
            return;
        }
        // `updateRotation`.
        let v = m.vel;
        let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
        m.pitch = lerp_rotation(m.pitch, angle_of(v[1], sd));
        m.yaw = lerp_rotation(m.yaw, angle_of(v[0], v[2]));
        m.head_yaw = m.yaw;
        if pj::hook(m).is_some_and(|h| h.state == HookState::Flying) && (m.on_ground || m.h_collision) {
            m.vel = [0.0; 3];
        }
        let k = 0.92;
        m.vel = [m.vel[0] * k, m.vel[1] * k, m.vel[2] * k];
    }

    /// `Entity.restituteMovementAfterCollisions` for one that fell or rose by `done` instead of
    /// `asked`: slime blocks, beds and the like throw it back.
    fn bobber_lands(&mut self, m: &mut Mob, asked: f64, done: f64) {
        const AIR_DRAG: f64 = 0.98_f32 as f64;
        let world = self.world.clone();
        let view = mob::view::Region::new(&world);
        let on = mob::motion::on_pos_legacy(m, &view);
        let state = world.get_block(on[0], on[1], on[2]);
        let back = (mob::motion::bounce_restitution(state) * 0.8) as f64;
        if asked >= 0.0 || back <= 0.0 || -asked <= GRAVITY || mob::motion::suppresses_bounce(state) {
            m.vel[1] = 0.0;
            return;
        }
        let portion = done / asked;
        m.vel[1] = (portion * GRAVITY - asked) * (1.0 + portion * (AIR_DRAG - 1.0)) * back;
        if registry().block_of(state).name == "shelf_mushroom" {
            let p = mob::motion::pos_below(m, &view);
            self.projectile_sound(p.map(|c| c as f64 + 0.5), "block.shelf_mushroom.bounce", 1.0, 1.0);
        }
        self.game_event(GameEvent::Bounce, m.pos, GameCtx::by(m.id));
    }

    /// `FishingHook.shouldStopFishing` (the caller discards the bobber): the owner is dead,
    /// a spectator, holds no fishing rod, or is over 32 blocks away.
    fn should_stop_fishing(&self, m: &Mob, owner: i32) -> bool {
        let Some(p) = self.players.get(&owner) else { return true };
        let rod = |s: &ItemStack| !s.is_empty() && s.info().name == "fishing_rod";
        let holding = rod(p.inv.held()) || rod(&p.inv.slots[inventory::OFFHAND]);
        let near = dist2(m.pos, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]) <= 1024.0;
        !p.alive() || p.gamemode == 3 || !holding || !near
    }

    /// Where a bobber caught on an entity sits (`hookedIn.getY(0.8)`), or None once the
    /// entity is gone (removed, dead, a spectator, elsewhere).
    fn hooked_anchor(&self, id: i32) -> Option<[f64; 3]> {
        if let Some(p) = self.players.get(&id) {
            if !p.alive() || p.gamemode == 3 || p.snap.dim != self.players.dim {
                return None;
            }
            let h = p.height();
            return Some([p.snap.pos.x, p.snap.pos.y + h * 0.8, p.snap.pos.z]);
        }
        if let Some(e) = self.entities.get(&id) {
            return Some([e.pos[0], e.pos[1] + e.size() * 0.8, e.pos[2]]);
        }
        let m = self.mobs.list.get(&id)?;
        if m.removed || m.dead || m.t.has(MobType::LIVING) && m.health <= 0.0 {
            return None;
        }
        Some([m.pos[0], m.pos[1] + m.height() * 0.8, m.pos[2]])
    }

    /// `ProjectileUtil.getHitResultOnMoveVector` with the bobber's `canHitEntity`: what any
    /// projectile can hit, and items too.
    fn bobber_move_hit(&self, m: &Mob, owner: Option<Owner>) -> Option<Hit> {
        let from = m.pos;
        let mut to = add(from, m.vel);
        let mut hit = clip_flight(&self.world, &shot_who(m), from, to).map(Hit::Block);
        if let Some(h) = hit {
            to = h.pos();
        }
        let mut best = self.nearest_entity_hit(m, owner, from, to).map(|(t, at)| (dist2(from, at), t, at));
        let area = grow(&expand_towards(&m.bb(), m.vel), 1.0);
        let margin = Self::margin(m);
        for e in self.entities.near(&area) {
            if !matches!(e.body, Body::Item { .. }) {
                continue;
            }
            let (id, bb) = (e.listed.id, e.bb());
            if let Some(at) = clip_aabb(&grow(&bb, margin), from, to) {
                let d = dist2(from, at);
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, Target { id, player: false, bb, pos: e.pos }, at));
                }
            }
        }
        if let Some((_, t, at)) = best {
            hit = Some(Hit::Entity(t, at));
        }
        hit
    }

    /// `FishingHook.onHitEntity` / `onHitBlock` (after `Projectile.onHitBlock`): catch on
    /// the entity, or move only as far as the block.
    pub(super) fn bobber_hit(&mut self, m: &mut Mob, hit: Hit) {
        match hit {
            Hit::Entity(t, _) => pj::set_hooked(m, Some(t.id)),
            Hit::Block(b) => {
                let len = length(m.vel);
                let d = dist2(b.pos, m.pos).sqrt();
                if len > 0.0 {
                    m.vel = [m.vel[0] / len * d, m.vel[1] / len * d, m.vel[2] / len * d];
                }
            }
        }
    }

    /// `FishingHook.catchingFish`: luring a fish, its swim up to the bobber, the bite.
    fn catching_fish(&mut self, m: &mut Mob, bp: P) {
        let above = [bp[0], bp[1] + 1, bp[2]];
        let mut speed = 1;
        if m.rng.float() < 0.25 && self.is_raining_at(above) {
            speed += 1;
        }
        if m.rng.float() < 0.5 && self.world.sky_light(above[0], above[1], above[2]) < 15 {
            speed -= 1;
        }
        let mut h = pj::hook(m).unwrap().clone();
        let mut bite = None;
        let deg = std::f32::consts::PI / 180.0;
        if h.nibble > 0 {
            h.nibble -= 1;
            if h.nibble <= 0 {
                h.until_lured = 0;
                h.until_hooked = 0;
                bite = Some(false);
            }
        } else if h.until_hooked > 0 {
            h.until_hooked -= speed;
            if h.until_hooked > 0 {
                // The fish swims up, leaving a wake.
                h.fish_angle += m.rng.triangle(0.0, 9.188) as f32;
                let a = h.fish_angle * deg;
                let (s, c) = (mob::sin(a), mob::cos(a));
                let fx = m.pos[0] + (s * h.until_hooked as f32 * 0.1) as f64;
                let fy = m.pos[1].floor() + 1.0;
                let fz = m.pos[2] + (c * h.until_hooked as f32 * 0.1) as f64;
                if self.water_source_at([fx, fy - 1.0, fz]) {
                    self.fish_news(m, BEDROCK_FISH_SWIMS, [(fx - m.pos[0]) as f32, (fz - m.pos[2]) as f32, a]);
                    if m.rng.float() < 0.15 {
                        self.java_specks("minecraft:bubble", [fx, fy - 0.1_f32 as f64, fz], 1, [s as f64, 0.1, c as f64], 0.0);
                    }
                    let (px, pz) = ((s * 0.04) as f64, (c * 0.04) as f64);
                    self.java_specks("minecraft:fishing", [fx, fy, fz], 0, [pz, 0.01, -px], 1.0);
                    self.java_specks("minecraft:fishing", [fx, fy, fz], 0, [-pz, 0.01, px], 1.0);
                }
            } else {
                // The bite.
                let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.4;
                if !m.silent {
                    self.broadcast_near(m.pos, 16.0, Event::Sound { java: "entity.fishing_bobber.splash", bedrock: "", pos: m.pos, volume: 0.25, pitch });
                }
                let y = m.pos[1] + 0.5;
                let w = m.width();
                let n = (1.0 + w as f32 * 20.0) as i32;
                self.java_specks("minecraft:bubble", [m.pos[0], y, m.pos[2]], n, [w, 0.0, w], 0.2_f32 as f64);
                self.java_specks("minecraft:fishing", [m.pos[0], y, m.pos[2]], n, [w, 0.0, w], 0.2_f32 as f64);
                self.fish_news(m, BEDROCK_FISH_BITES, [0.0, 0.0, h.fish_angle * deg]);
                h.nibble = m.rng.range(20, 40);
                bite = Some(true);
            }
        } else if h.until_lured > 0 {
            h.until_lured -= speed;
            let mut tease = 0.15;
            if h.until_lured < 20 {
                tease += (20 - h.until_lured) as f32 * 0.05;
            } else if h.until_lured < 40 {
                tease += (40 - h.until_lured) as f32 * 0.02;
            } else if h.until_lured < 60 {
                tease += (60 - h.until_lured) as f32 * 0.01;
            }
            if m.rng.float() < tease {
                let a = m.rng.float() * 360.0 * deg;
                let d = 25.0 + m.rng.float() * 35.0;
                let fx = m.pos[0] + (mob::sin(a) * d) as f64 * 0.1;
                let fy = m.pos[1].floor() + 1.0;
                let fz = m.pos[2] + (mob::cos(a) * d) as f64 * 0.1;
                if self.water_source_at([fx, fy - 1.0, fz]) {
                    let n = 2 + m.rng.int(2);
                    self.java_specks("minecraft:splash", [fx, fy, fz], n, [0.1_f32 as f64, 0.0, 0.1_f32 as f64], 0.0);
                    self.fish_news(m, BEDROCK_FISH_TEASES, [fx as f32, fz as f32, h.fish_angle * deg]);
                }
            }
            if h.until_lured <= 0 {
                h.fish_angle = m.rng.float() * 360.0;
                h.until_hooked = m.rng.range(20, 80);
            }
        } else {
            h.until_lured = m.rng.range(100, 600) - h.lure_speed;
            if let Some(o) = self.owner_of(m).filter(|o| o.player) {
                h.until_lured = self.plugin_fish_wait(o.id, m.pos, h.until_lured);
            }
        }
        pj::proj_mut(m).unwrap().hook = h;
        if let Some(b) = bite {
            pj::set_biting(m, b);
        }
    }

    /// What the fish does, for Bedrock's game, which draws the splashes, the wake and the bite
    /// and plays their sounds itself.
    fn fish_news(&self, m: &Mob, event: u8, at: [f32; 3]) {
        self.broadcast(Event::MobUpdates(vec![MobUpdate::Fish { id: m.id, event, at }].into()));
    }

    /// `FluidState.is(Fluids.WATER)`: a water source at the block holding `pos`.
    fn water_source_at(&self, pos: [f64; 3]) -> bool {
        let f = fluid::of(self.world.get_block(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32));
        f.kind == crate::data::behavior::WATER && f.source
    }

    /// `FishingHook.calculateOpenWater`: from a layer below the bobber to two above, the
    /// 5 by 5 squares are all water sources, then all open air (lily pads count as air),
    /// never mixed.
    fn open_water_at(&self, bp: P) -> bool {
        let mut prev = OpenWater::Invalid;
        for dy in -1..=2 {
            let layer = self.open_water_layer([bp[0], bp[1] + dy, bp[2]]);
            match layer {
                OpenWater::Above if prev == OpenWater::Invalid => return false,
                OpenWater::Inside if prev == OpenWater::Above => return false,
                OpenWater::Invalid => return false,
                _ => {}
            }
            prev = layer;
        }
        true
    }

    /// `getOpenWaterTypeForArea` over the 5 by 5 square around `c`.
    fn open_water_layer(&self, c: P) -> OpenWater {
        let mut kind = None;
        for dx in -2..=2 {
            for dz in -2..=2 {
                let t = self.open_water_block([c[0] + dx, c[1], c[2] + dz]);
                kind = Some(match kind {
                    Some(k) if k != t => OpenWater::Invalid,
                    _ => t,
                });
            }
        }
        kind.unwrap_or(OpenWater::Invalid)
    }

    /// `getOpenWaterTypeForBlock`.
    fn open_water_block(&self, p: P) -> OpenWater {
        let state = self.world.get_block(p[0], p[1], p[2]);
        let reg = crate::data::blocks::registry();
        if crate::data::behavior::air(state) || reg.block_of(state).name == "lily_pad" {
            return OpenWater::Above;
        }
        let f = fluid::of(state);
        let no_shape = reg.shapes[reg.info(state).shape as usize].is_empty();
        if f.kind == crate::data::behavior::WATER && f.source && no_shape { OpenWater::Inside } else { OpenWater::Invalid }
    }

    /// `ServerLevel.sendParticles` for the players within 32 blocks: `count` 0 is one
    /// particle moving along `delta` times `speed`, else `count` spread by `delta`.
    pub(in crate::game::sim) fn send_particles(&self, name: &str, pos: [f64; 3], count: i32, delta: [f64; 3], speed: f64) {
        self.specks(name, pos, count, delta, speed, true);
    }

    /// `send_particles` where Bedrock's game makes its own or is told in another way.
    pub(in crate::game::sim) fn java_specks(&self, name: &str, pos: [f64; 3], count: i32, delta: [f64; 3], speed: f64) {
        self.specks(name, pos, count, delta, speed, false);
    }

    fn specks(&self, name: &str, pos: [f64; 3], count: i32, delta: [f64; 3], speed: f64, bedrock: bool) {
        let ty = crate::game::particle::by_name(name);
        debug_assert!(ty.is_some(), "no particle {name}");
        let Some(ty) = ty else { return };
        let Ok(particle) = crate::game::particle::parse(ty, None) else { return };
        let ev = Arc::new(CmdEvent::Particle { particle, force: false, pos, delta: delta.map(|v| v as f32), speed: speed as f32, count });
        for p in self.players.values() {
            if (bedrock || p.snap.edition == Edition::Java) && dist2(pos, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]) < 32.0 * 32.0 {
                p.send(Event::Cmd(ev.clone()));
            }
        }
    }

    // ---------- the rod ----------

    /// The bobber a player has out (`Player.fishing`).
    pub(in crate::game::sim) fn fishing_hook_of(&self, id: i32) -> Option<i32> {
        self.mobs
            .list
            .iter()
            .filter(|(_, m)| m.ty == ty::FISHING_BOBBER && !m.removed && pj::proj(m).is_some_and(|p| p.owner_player && p.owner_id == id))
            .map(|(&i, _)| i)
            .min()
    }

    /// `FishingRodItem.use`: reel the bobber in when one is out (the rod wears by what that
    /// did), else cast one with the rod's luck of the sea and lure.
    pub(in crate::game::sim) fn use_fishing_rod(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let rod = p.inv.slots[slot].clone();
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let pitch = 0.4 / (fastrand::f32() * 0.4 + 0.8);
        if let Some(hook) = self.fishing_hook_of(id) {
            let dmg = self.retrieve(hook, &rod, id);
            let p = self.players.get_mut(&id).unwrap();
            if dmg > 0 && p.gamemode != 1 {
                super::super::damage_item(p, slot, dmg);
            }
            let java = "entity.fishing_bobber.retrieve";
            self.broadcast_near(at, 16.0, Event::Sound { java, bedrock: bedrock_sound(java), pos: at, volume: 1.0, pitch });
            self.use_vibration(GameEvent::ItemInteractFinish, id, slot);
        } else {
            self.throw_sound(ty::FISHING_BOBBER, at, "entity.fishing_bobber.throw", pitch);
            // `getFishingTimeReduction` (Lure) and `getFishingLuckBonus` (Luck of the Sea).
            let less = self.fx_entity(What::FishingTime, &rod, id, 0.0).map_or(5.0 * rod.enchantment("lure") as f32, |v| v.max(0.0));
            let luck = self.fx_entity(What::FishingLuck, &rod, id, 0.0).map_or(rod.enchantment("luck_of_the_sea") as i32, |v| (v as i32).max(0));
            let Some(s) = self.shooter(id) else { return true };
            let hook = self.add_mob(pj::fishing_hook(&s, luck, (less * 20.0) as i32));
            self.shot_fx(hook, &rod);
            self.award_item_stat(id, crate::game::stats::USED, rod.id, 1);
            self.use_vibration(GameEvent::ItemInteractStart, id, slot);
        }
        self.swing(id);
        true
    }

    /// `FishingHook.retrieve` for the bobber `hook` of player `owner`.
    fn retrieve(&mut self, hook: i32, rod: &ItemStack, owner: i32) -> u16 {
        let Some(mut m) = self.mobs.list.remove(&hook) else { return 0 };
        let mut caught = None;
        let dmg = self.retrieve_bobber(&mut m, rod, owner, &mut caught);
        let hooked = pj::hook(&m).and_then(|h| h.hooked);
        self.mobs.list.insert(hook, m);
        // `FishingRodHookedTrigger`: the hooked entity (else the bobber) and the catch.
        if let Some(items) = caught {
            self.adv_fishing(owner, rod, Some(hooked.unwrap_or(hook)), &items);
        }
        dmg
    }

    /// `FishingHook.retrieve`: a hooked entity is pulled towards the owner; a fish on the
    /// line is caught (`gameplay/fishing`): each catch flies to the owner, with an orb of
    /// experience. The bobber is gone after. Returns how much the rod wears: 5 for an
    /// entity (3 for an item), 1 for a catch, 2 when the bobber lay on the ground.
    fn retrieve_bobber(&mut self, m: &mut Mob, rod: &ItemStack, owner: i32, catch: &mut Option<Vec<ItemStack>>) -> u16 {
        if self.should_stop_fishing(m, owner) {
            m.removed = true;
            return 0;
        }
        let h = pj::hook(m).unwrap().clone();
        let Some(p) = self.players.get(&owner) else { return 0 };
        let op = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let mut dmg = 0;
        if let Some(t) = h.hooked {
            self.pull_hooked(m.pos, op, t);
            *catch = Some(Vec::new());
            self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id: m.id, event: PULL_EVENT }].into()));
            dmg = if self.entities.contains_key(&t) { 3 } else { 5 };
        } else if h.nibble > 0 {
            let luck = h.luck as f32 + p.attr(crate::game::attribute::LUCK) as f32;
            let at = LootCtx { tool: Some(rod.clone()), origin: Some(m.pos), this: Some(m.id), luck, random: self.sequences.dice(), ..Default::default() };
            let caught = self.lend(m, |s| s.roll_loot("gameplay/fishing", at));
            let caught: Vec<ItemStack> = caught.into_iter().filter_map(|stack| self.plugin_fish(owner, m.pos, stack)).collect();
            *catch = Some(caught.clone());
            let mut fish = 0;
            for stack in caught {
                if crate::data::items::tags().item("fishes").is_some_and(|t| t.contains(stack.id)) {
                    fish += 1;
                }
                let d = [op[0] - m.pos[0], op[1] - m.pos[1], op[2] - m.pos[2]];
                let up = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().sqrt() * 0.08;
                let yaw = fastrand::f32() * 360.0;
                let mut item = Entity::new(Body::Item { stack, pickup_delay: 0 });
                (item.pos, item.vel, item.rot) = (m.pos, [d[0] * 0.1, d[1] * 0.1 + up, d[2] * 0.1], [yaw, 0.0]);
                item.fished = true;
                self.add_entity(item);
                let v = [(fastrand::f64() * 0.2 - 0.1) * 2.0, fastrand::f64() * 0.2 * 2.0, (fastrand::f64() * 0.2 - 0.1) * 2.0];
                let value = m.rng.int(6) as i16 + 1;
                self.spawn_entity([op[0], op[1] + 0.5, op[2] + 0.5], v, Body::Xp { value, count: 1 });
            }
            if fish > 0 {
                self.award_custom(owner, crate::game::stats::custom::FISH_CAUGHT, fish);
            }
            dmg = 1;
        }
        if m.on_ground {
            dmg = 2;
        }
        m.removed = true;
        dmg
    }

    /// `FishingHook.pullEntity`: a tenth of the way from the bobber to the owner, added to
    /// the hooked entity's motion. Java players pull themselves (entity event 31); Bedrock
    /// players are told their new motion.
    fn pull_hooked(&mut self, from: [f64; 3], to: [f64; 3], id: i32) {
        let d = [(to[0] - from[0]) * 0.1, (to[1] - from[1]) * 0.1, (to[2] - from[2]) * 0.1];
        let v = self.shooter(id).map_or([0.0; 3], |s| s.vel);
        if let Some(p) = self.players.get_mut(&id) {
            // (`addDeltaMovement`: nobody is told.)
            p.melee.server_vel = add(p.melee.server_vel, d);
            if p.snap.edition == Edition::Bedrock {
                p.send(Event::Velocity(add(v, d)));
            }
        } else if let Some(e) = self.entities.get_mut(&id) {
            e.vel = add(e.vel, d);
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.vel = add(m.vel, d);
        }
    }
}
