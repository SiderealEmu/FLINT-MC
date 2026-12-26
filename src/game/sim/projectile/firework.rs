//! Firework rockets, ported from vanilla 26.4.1 `FireworkRocketEntity` and
//! `FireworkRocketItem`: rockets set off from a block, shot from crossbows and dispensers,
//! and the ones a gliding player sets off to fly faster.
//!
//! A rocket rises (speeding up sideways by 1.15 a tick unless it was shot at an angle),
//! bursts when its lifetime runs out or when it hits something, and a rocket with
//! explosions hurts the living entities within 5 blocks that it can see. Java clients draw
//! the burst from the rocket's item (entity event 17) and fly an attached rocket's glider
//! themselves; Bedrock clients get actor event 25 and, when they set one off while gliding,
//! how long it pushes them.

use super::*;
use crate::game::blockfx::{Drive, Fx};

/// `FireworkRocketItem.ROCKET_PLACEMENT_OFFSET`: how far out of the clicked face a rocket
/// starts.
const PLACEMENT_OFFSET: f64 = 0.15;
/// `FireworkRocketEntity.explode`'s entity event (the client draws the burst).
const BURST_EVENT: u8 = 17;

/// A rocket's push on the glider it is stuck to, who moves at speed `v`.
fn rocket_push(v: [f64; 3], look: [f64; 3]) -> [f64; 3] {
    let along = |i: usize| v[i] + look[i] * 0.1 + (look[i] * 1.5 - v[i]) * 0.5;
    [along(0), along(1), along(2)]
}

impl Sim {
    /// `FireworkRocketEntity.tick`.
    pub(super) fn firework_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        // `Projectile.tick` first: the shot, leaving the owner, burning and water.
        self.projectile_tick_tail(m, owner);
        if m.removed {
            return;
        }
        let attached = pj::proj(m).and_then(|p| p.attached);
        let hit = if let Some(a) = attached {
            // Stuck to a glider: it follows them (a gliding player's hand), and Java clients
            // push their own player along; a gliding mob is pushed here.
            if let Some((pos, vel)) = self.follow_glider(a) {
                m.pos = pos;
                m.vel = vel;
                m.mark_moved();
            }
            self.move_vector_hit(m, owner)
        } else {
            if !pj::shot_at_angle(m) {
                let k = if m.h_collision { 1.0 } else { 1.15 };
                m.vel = [m.vel[0] * k, m.vel[1] + 0.04, m.vel[2] * k];
            }
            let movement = m.vel;
            let hit = self.move_vector_hit(m, owner);
            let from = m.pos;
            // `move(MoverType.SELF, ...)`: it slides along what it bumps into.
            let world = self.world.clone();
            let region = mob::view::Region::new(&world);
            // (Closed shulkers and boats are in the way as well.)
            let way = super::super::around::around_move(&m.bb(), movement);
            let solid = self.mobs.list.any_near(&way, |o| o.solid && o.alive());
            let scene = if solid { self.scene_in_box(m.id, &way) } else { mob::Scene::new(Vec::new()) };
            let (env, mut out) = (self.mob_env(), Vec::new());
            let asked = {
                let mut cx = env.cx(&region, &scene, &mut out);
                mob::motion::do_move(m, &mut cx, movement);
                mob::motion::stands_on(m, &mut cx);
                m.moves.pop().and_then(|w| w.asked).unwrap_or(movement)
            };
            m.moves.clear();
            // Bedrock's clients hear no steps of a rocket.
            for a in &mut out {
                if let mob::Action::Sound { bedrock, .. } = a {
                    *bedrock = "";
                }
            }
            if !out.is_empty() {
                self.lend(m, |s| s.run_mob_actions(&env, &region, out));
            }
            if m.removed {
                return;
            }
            let way = Move { from, to: m.pos, asked: Some(asked) };
            self.projectile_block_effects(m, way);
            m.vel = movement;
            hit
        };
        if let Some(h) = hit {
            if !m.no_physics && !m.removed {
                self.hit_target_or_deflect(m, owner, h);
                m.mark_moved();
            }
        }
        // (Also one that burst on the way.)
        if pj::proj(m).is_some_and(|p| p.life == 0) && !m.silent {
            let java = "entity.firework_rocket.launch";
            self.broadcast_near(m.pos, 48.0, Event::Sound { java, bedrock: bedrock_sound(java), pos: m.pos, volume: 3.0, pitch: 1.0 });
        }
        if m.removed {
            return;
        }
        // `updateRotation`.
        let v = m.vel;
        let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
        m.pitch = lerp_rotation(m.pitch, angle_of(v[1], sd));
        m.yaw = lerp_rotation(m.yaw, angle_of(v[0], v[2]));
        m.head_yaw = m.yaw;
        let p = pj::proj_mut(m).unwrap();
        p.life += 1;
        if p.life > p.lifetime {
            self.firework_explode(m, owner);
        }
    }

    /// `ProjectileUtil.getHitResultOnMoveVector`: the block, then the nearest entity, along
    /// the motion.
    fn move_vector_hit(&self, m: &Mob, owner: Option<Owner>) -> Option<Hit> {
        let from = m.pos;
        let mut to = add(from, m.vel);
        let mut hit = self.clip_way(m, from, to).map(Hit::Block);
        if let Some(h) = hit {
            to = h.pos();
        }
        if let Some((t, at)) = self.nearest_entity_hit(m, owner, from, to) {
            hit = Some(Hit::Entity(t, at));
        }
        hit
    }

    /// Where a rocket stuck to an entity goes this tick and the motion it takes (the
    /// entity's): at a gliding player's rocket hand, or on the entity itself. A gliding mob
    /// is pushed the way it looks. None when the entity is gone.
    fn follow_glider(&mut self, id: i32) -> Option<([f64; 3], [f64; 3])> {
        if let Some(p) = self.players.get(&id) {
            if !p.alive() || p.snap.dim != self.players.dim {
                return None;
            }
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            if !p.fall_flying {
                return Some((pos, [0.0; 3]));
            }
            // `getHandHoldingItemAngle`: half a block out, 80 degrees right of the facing
            // (left when only the off hand holds rockets).
            let is_rocket = |s: &ItemStack| !s.is_empty() && s.info().name == "firework_rocket";
            let off_only = is_rocket(&p.inv.slots[inventory::OFFHAND]) && !is_rocket(p.inv.held());
            let hand = mob::motion::view_vector(0.0, p.snap.pos.yaw + if off_only { -80.0 } else { 80.0 });
            let look = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = rocket_push(p.melee.server_vel, look);
            }
            return Some(([pos[0] + hand[0] * 0.5, pos[1] + hand[1] * 0.5, pos[2] + hand[2] * 0.5], [0.0; 3]));
        }
        let m = self.mobs.list.get_mut(&id)?;
        if m.removed || !m.alive() {
            return None;
        }
        if m.data.flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::FALL_FLYING) {
            let look = mob::motion::view_vector(m.pitch, m.yaw);
            m.vel = rocket_push(m.vel, look);
        }
        Some((m.pos, m.vel))
    }

    /// `FireworkRocketEntity.onHitEntity` / `onHitBlock`: an entity always sets it off; a
    /// block first feels it (`entityInside`), then sets it off if it has explosions.
    pub(super) fn firework_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match hit {
            Hit::Entity(..) => self.firework_explode(m, owner),
            Hit::Block(b) => {
                let state = self.world.get_block(b.block[0], b.block[1], b.block[2]);
                if b.aboard.is_none() && Self::reacts_to_entities(state) {
                    self.eng.mover = Some((m.bb(), false));
                    if kind::of(state) == Kind::Tripwire {
                        self.wire_entity_inside(b.block, state, true);
                    } else {
                        self.entity_inside_block(b.block, state, true, crate::game::sim::redstone::By::Shot(m));
                    }
                    self.eng.mover = None;
                }
                if !pj::explosions(&pj::proj(m).unwrap().item).is_empty() {
                    self.firework_explode(m, owner);
                }
            }
        }
    }

    /// `FireworkRocketEntity.explode`: the burst (entity event 17), its damage, and the
    /// rocket is gone.
    fn firework_explode(&mut self, m: &mut Mob, owner: Option<Owner>) {
        if m.removed {
            return;
        }
        self.reach_doer(owner.map(|o| o.id));
        self.show_at_once(m);
        self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id: m.id, event: BURST_EVENT }].into()));
        // Bedrock clients play the blasts themselves (Mojang's server sends only the event).
        self.game_event(GameEvent::Explode, m.pos, GameCtx::maybe(owner.map(|o| o.id)));
        let n = pj::explosions(&pj::proj(m).unwrap().item).len();
        m.removed = true;
        self.firework_damage(m, owner, n);
    }

    /// `FireworkRocketEntity.dealExplosionDamage`: with explosions, 5 + 2 a star to the
    /// entity it is stuck to, and that scaled by `sqrt((5 - distance) / 5)` to every other
    /// living entity within 5 blocks that it can see (from the rocket to the feet or the
    /// middle of the body).
    fn firework_damage(&mut self, m: &mut Mob, owner: Option<Owner>, stars: usize) {
        if stars == 0 {
            return;
        }
        let amount = 5.0 + stars as f32 * 2.0;
        let attached = pj::proj(m).and_then(|p| p.attached);
        if let Some(t) = attached.and_then(|a| self.target_of(a)) {
            self.projectile_hurt(m, owner, t, DamageKind::Fireworks, amount, [0.0; 3]);
        }
        let area = grow(&m.bb(), 5.0);
        for t in self.living_in(&area) {
            if Some(t.id) == attached {
                continue;
            }
            if dist2(m.pos, t.pos) > 25.0 {
                continue;
            }
            let h = t.bb.max[1] - t.bb.min[1];
            let sees = (0..2).any(|i| clip_blocks_for(&self.world, &shot_who(m), m.pos, [t.pos[0], t.pos[1] + h * 0.5 * i as f64, t.pos[2]]).is_none());
            if sees {
                // `Entity.distanceTo` is a float.
                let [x, y, z] = [0, 1, 2].map(|i| (m.pos[i] - t.pos[i]) as f32);
                let d = (x * x + y * y + z * z).sqrt() as f64;
                let dmg = amount * ((5.0 - d) / 5.0).sqrt() as f32;
                self.projectile_hurt(m, owner, t, DamageKind::Fireworks, dmg, [0.0; 3]);
            }
        }
    }

    // ---------- the rocket item ----------

    /// `FireworkRocketItem.useOn`: a rocket set off from the clicked spot, just out of the
    /// face. Gliding players don't (their client asks again with `use`; a Bedrock client
    /// doesn't, so it gets the boost here). The rocket is used up (creative players keep it).
    pub(in crate::game::sim) fn use_firework_on(&mut self, id: i32, hand: u8, block: P, face: u8, cursor: [f32; 3]) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if p.fall_flying {
            if p.snap.edition == Edition::Bedrock {
                self.boost_with_firework(id, hand);
            }
            return false;
        }
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let (dx, dy, dz) = crate::game::place::DIRS[face as usize];
        let at = [
            block[0] as f64 + cursor[0] as f64 + dx as f64 * PLACEMENT_OFFSET,
            block[1] as f64 + cursor[1] as f64 + dy as f64 * PLACEMENT_OFFSET,
            block[2] as f64 + cursor[2] as f64 + dz as f64 * PLACEMENT_OFFSET,
        ];
        let mut m = pj::firework(at, stack.clone());
        let Some(s) = self.shooter(id) else { return false };
        pj::set_owner(&mut m, Some((s.id, s.uuid, s.player)));
        let shot = self.add_mob(m);
        self.shot_fx(shot, &stack);
        self.used_stat(id, slot);
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack;
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.swing(id);
        true
    }

    /// `FireworkRocketItem.use`: only while gliding, a rocket stuck to the player that pushes
    /// them along for its flight. True when it was used.
    pub(super) fn boost_with_firework(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if !p.fall_flying {
            return false;
        }
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        if self.rocket_behind(id, &stack).is_none() {
            return false;
        }
        self.used_stat(id, slot);
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack;
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.swing(id);
        true
    }

    /// A rocket stuck to a gliding player, wherever it comes from. Its id.
    pub(in crate::game::sim) fn rocket_behind(&mut self, id: i32, stack: &ItemStack) -> Option<i32> {
        let bedrock = self.players.get(&id)?.snap.edition == Edition::Bedrock;
        let s = self.shooter(id)?;
        // Whatever the glider holds on leads is let go (`dropAllLeashConnections`).
        if self.drop_all_leash_connections(id, None) {
            self.sound_from(None, id, s.pos, "item.lead.break", 1.0, 1.0, 6);
            self.broadcast(Event::MobSound { java: "", bedrock: "lead.break", pos: s.pos, volume: 1.0, pitch: 1.0, source: 6, entity: "", baby: false, block: 0 });
        }
        let m = pj::firework_attached(stack.clone(), &s);
        let lasts = pj::proj(&m).map_or(0, |p| p.lifetime.max(0)) as u64;
        let shot = self.add_mob(m);
        self.shot_fx(shot, stack);
        if bedrock {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Fx(Fx::Driven { by: Drive::Rocket, ticks: lasts as i32 }));
            }
        }
        let now = self.tick;
        let p = self.players.get_mut(&id).unwrap();
        // (Its client hears of the rocket, and of its end, a bit later.)
        p.guard.rocket = p.guard.rocket.max(now + lasts + 40);
        Some(shot)
    }

    /// `FireworkRocketItem.asProjectile` from a dispenser: a rocket shot at an angle from
    /// just outside the dispenser's face.
    pub(super) fn firework_from_dispenser(&mut self, at: [f64; 3], d: [f64; 3], stack: &ItemStack, power: f32, uncertainty: f32) {
        let mut m = pj::firework_shot(stack.with_count(1), at, None);
        pj::shoot(&mut m, d, power, uncertainty);
        let shot = self.add_mob(m);
        self.shot_fx(shot, stack);
    }
}
