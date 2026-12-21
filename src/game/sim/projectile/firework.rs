//! Firework rockets, ported from vanilla 26.4.1 `FireworkRocketEntity` and
//! `FireworkRocketItem`: rockets set off from a block, shot from crossbows and dispensers,
//! and the ones a gliding player sets off to fly faster.
//!
//! A rocket rises (speeding up sideways by 1.15 a tick unless it was shot at an angle),
//! bursts when its lifetime runs out or when it hits something, and a rocket with
//! explosions hurts the living entities within 5 blocks that it can see. Java clients draw
//! the burst from the rocket's item (entity event 17) and fly an attached rocket's glider
//! themselves; Bedrock clients get actor event 25, the blast sounds, and a push when they
//! set one off while gliding (as Geyser does).

use super::*;

/// `FireworkRocketItem.ROCKET_PLACEMENT_OFFSET`: how far out of the clicked face a rocket
/// starts.
const PLACEMENT_OFFSET: f64 = 0.15;
/// `FireworkRocketEntity.explode`'s entity event (the client draws the burst).
const BURST_EVENT: u8 = 17;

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
            let done = mob::motion::collide(m, &region, movement);
            m.pos = add(m.pos, done);
            m.h_collision = done[0] != movement[0] || done[2] != movement[2];
            m.v_collision = done[1] != movement[1];
            m.on_ground = m.v_collision && movement[1] < 0.0;
            self.projectile_inside_blocks(m, from);
            m.vel = movement;
            hit
        };
        if let Some(h) = hit {
            if !m.no_physics && !m.removed {
                self.hit_target_or_deflect(m, owner, h);
            }
        }
        if m.removed {
            return;
        }
        // `updateRotation`.
        let v = m.vel;
        let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
        m.pitch = lerp_rotation(m.pitch, (v[1].atan2(sd) * (180.0 / std::f64::consts::PI)) as f32);
        m.yaw = lerp_rotation(m.yaw, (v[0].atan2(v[2]) * (180.0 / std::f64::consts::PI)) as f32);
        m.head_yaw = m.yaw;
        let p = pj::proj_mut(m).unwrap();
        if p.life == 0 && !m.silent {
            let java = "entity.firework_rocket.launch";
            self.broadcast_near(m.pos, 48.0, Event::Sound { java, bedrock: bedrock_sound(java), pos: m.pos, volume: 3.0, pitch: 1.0 });
        }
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
        let mut hit = clip_blocks(&self.world, from, to).map(Hit::Block);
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
            if p.dead || p.snap.dim != self.players.dim {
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
            return Some(([pos[0] + hand[0] * 0.5, pos[1] + hand[1] * 0.5, pos[2] + hand[2] * 0.5], [0.0; 3]));
        }
        let m = self.mobs.list.get_mut(&id)?;
        if m.removed || !m.alive() {
            return None;
        }
        if m.data.flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::FALL_FLYING) {
            let look = mob::motion::view_vector(m.pitch, m.yaw);
            let v = m.vel;
            m.vel = [
                v[0] + look[0] * 0.1 + (look[0] * 1.5 - v[0]) * 0.5,
                v[1] + look[1] * 0.1 + (look[1] * 1.5 - v[1]) * 0.5,
                v[2] + look[2] * 0.1 + (look[2] * 1.5 - v[2]) * 0.5,
            ];
            m.tracker.sync_velocity = true;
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
                if Self::reacts_to_entities(state) {
                    self.eng.mover = Some((m.bb(), false));
                    if kind::of(state) == Kind::Tripwire {
                        self.wire_entity_inside(b.block, state, true);
                    } else {
                        self.entity_inside_block(b.block, state);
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
        self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id: m.id, event: BURST_EVENT }]));
        // Bedrock clients hear the blasts from the server (Dragonfly): a large blast for a
        // large ball, a twinkle for each twinkling star.
        let item = pj::proj(m).unwrap().item.clone();
        let stars = pj::explosions(&item);
        for e in &stars {
            let large = e.str("shape").is_some_and(|s| s.trim_start_matches("minecraft:") == "large_ball");
            let name = if large { "large.blast" } else { "blast" };
            self.broadcast(Event::LevelSound { pos: m.pos, name, extra: -1, state: 0, entity: "" });
            if e.int("has_twinkle").is_some_and(|v| v != 0) {
                self.broadcast(Event::LevelSound { pos: m.pos, name: "twinkle", extra: -1, state: 0, entity: "" });
            }
        }
        let n = stars.len();
        m.removed = true;
        self.firework_damage(m, owner, n);
    }

    /// `FireworkRocketEntity.dealExplosionDamage`: with explosions, 5 + 2 a star to the
    /// entity it is stuck to, and that scaled by `sqrt((5 - distance) / 5)` to every other
    /// living entity within 5 blocks that it can see (from the rocket to the feet or the
    /// middle of the body).
    fn firework_damage(&mut self, m: &Mob, owner: Option<Owner>, stars: usize) {
        if stars == 0 {
            return;
        }
        let amount = 5.0 + stars as f32 * 2.0;
        let attached = pj::proj(m).and_then(|p| p.attached);
        if let Some(t) = attached.and_then(|a| self.target_of(a)) {
            self.projectile_hurt(m, owner, t, DamageKind::Fireworks, amount, [0.0; 3]);
        }
        let area = grow(&m.bb(), 5.0);
        for t in self.targets_in(&area) {
            // The dragon's body parts are not living entities.
            if Some(t.id) == attached || !t.player && !self.mobs.list.contains_key(&t.id) {
                continue;
            }
            let d = dist2(m.pos, t.pos).sqrt();
            if d > 5.0 {
                continue;
            }
            let h = t.bb.max[1] - t.bb.min[1];
            let sees = (0..2).any(|i| clip_blocks(&self.world, m.pos, [t.pos[0], t.pos[1] + h * 0.5 * i as f64, t.pos[2]]).is_none());
            if sees {
                let dmg = amount * ((5.0 - d) / 5.0).sqrt() as f32;
                self.projectile_hurt(m, owner, t, DamageKind::Fireworks, dmg, [0.0; 3]);
            }
        }
    }

    // ---------- the rocket item ----------

    /// `FireworkRocketItem.useOn`: a rocket set off from the clicked spot, just out of the
    /// face. Gliding players don't (their client asks again with `use`; a Bedrock client
    /// doesn't, so it gets the boost here). The rocket is used up (creative players keep it).
    pub(in crate::game::sim) fn use_firework_on(&mut self, id: i32, hand: u8, block: P, face: u8, cursor: [f32; 3]) {
        let Some(p) = self.players.get(&id) else { return };
        if p.fall_flying {
            if p.snap.edition == Edition::Bedrock {
                self.boost_with_firework(id, hand);
            }
            return;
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
        let Some(s) = self.shooter(id) else { return };
        pj::set_owner(&mut m, Some((s.id, s.uuid, s.player)));
        self.add_mob(m);
        self.used_stat(id, slot);
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack;
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.broadcast(Event::Swing { id });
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
        let bedrock = p.snap.edition == Edition::Bedrock;
        let Some(s) = self.shooter(id) else { return false };
        // Whatever the glider holds on leads is let go (`dropAllLeashConnections`).
        if self.drop_all_leash_connections(id, None) {
            self.broadcast(Event::MobSound { java: "item.lead.break", bedrock: "lead.break", pos: s.pos, volume: 1.0, pitch: 1.0, source: 6, entity: "", baby: false, block: 0 });
        }
        let m = pj::firework_attached(stack.clone(), &s);
        self.add_mob(m);
        self.used_stat(id, slot);
        if bedrock {
            // Geyser's push for a Bedrock glider: two blocks a tick the way they look, on
            // top of how they move.
            let look = mob::motion::view_vector(s.pitch, s.yaw);
            let v = [look[0] * 2.0 + s.vel[0], look[1] * 2.0 + s.vel[1], look[2] * 2.0 + s.vel[2]];
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Velocity(v));
            }
        }
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack;
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.broadcast(Event::Swing { id });
        true
    }

    /// `FireworkRocketItem.asProjectile` from a dispenser: a rocket shot at an angle from
    /// just outside the dispenser's face.
    pub(super) fn firework_from_dispenser(&mut self, at: [f64; 3], d: [f64; 3], stack: &ItemStack, power: f32, uncertainty: f32) {
        let mut m = pj::firework_shot(stack.with_count(1), at, None);
        pj::shoot(&mut m, d, power, uncertainty);
        self.add_mob(m);
    }
}
