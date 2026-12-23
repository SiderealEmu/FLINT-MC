//! Shulker bullets, ported from vanilla 26.4.1 `ShulkerBullet`.
//!
//! A shulker fires one with `projectile::shulker_bullet` (the mobs side). Here it homes in:
//! it heads one block-grid direction at a time towards its target (picking again every 10 to
//! 50 ticks, when it lines up with the target, or when a block is in the way), steering its
//! motion a fifth of the way to 0.15 blocks a tick (growing 2.5% a tick). Without a target it
//! falls. It flies through blocks but bursts on them; an entity it hits takes 4 damage and
//! levitates for 10 seconds. Anything that hits it (an attack, an arrow, a snowball) breaks
//! it, and it is gone in peaceful.

use super::*;
use crate::game::effect::{self, Effect};

/// `ShulkerBullet.SPEED`.
const SPEED: f64 = 0.15;
/// `ShulkerBullet.getDefaultGravity`.
const GRAVITY: f64 = 0.04;
/// Block steps of the 3D data values (down, up, north, south, west, east).
const STEP: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// The axis of a 3D data value direction (0 x, 1 y, 2 z).
fn axis_of(dir: u8) -> u8 {
    match dir {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    p.map(|v| v.floor() as i32)
}

/// The bullet's target as found this tick.
#[derive(Clone, Copy)]
struct Aim {
    pos: [f64; 3],
    height: f64,
    /// Alive and not a spectator: the bullet steers towards it (else it falls).
    homing: bool,
}

impl Sim {
    /// `ShulkerBullet.tick` (with `checkDespawn` in front).
    pub(super) fn bullet_tick(&mut self, m: &mut Mob) {
        if self.s.difficulty == 0 {
            m.removed = true;
            return;
        }
        let owner = self.owner_of(m);
        self.projectile_tick_tail(m, owner);
        if m.removed {
            return;
        }
        let target = self.bullet_target(m);
        // The constructor's first pick, which needs the world.
        if let Some(axis) = pj::bullet(m).and_then(|b| b.first_pick) {
            pj::proj_mut(m).unwrap().bullet.first_pick = None;
            self.bullet_pick(m, Some(axis), target);
        }
        if target.is_some_and(|t| t.homing) {
            let b = &mut pj::proj_mut(m).unwrap().bullet;
            b.delta = b.delta.map(|d| (d * 1.025).clamp(-1.0, 1.0));
            let d = b.delta;
            m.vel = [m.vel[0] + (d[0] - m.vel[0]) * 0.2, m.vel[1] + (d[1] - m.vel[1]) * 0.2, m.vel[2] + (d[2] - m.vel[2]) * 0.2];
        } else if !m.no_gravity {
            m.vel[1] -= GRAVITY;
        }
        let hit = self.hit_on_move_vector(m, owner);
        let from = m.pos;
        m.pos = add(m.pos, m.vel);
        let way = Move::straight(from, m.pos);
        self.projectile_block_effects(m, way);
        if m.portal.inside.is_some() && (self.portal_holds(m) || self.projectile_portal(m)) {
            return;
        }
        if let Some(h) = hit {
            if !m.removed {
                self.hit_target_or_deflect(m, owner, h);
            }
        }
        rotate_towards_movement(m, 0.5);
        let Some(t) = target else { return };
        if m.removed {
            return;
        }
        let b = &mut pj::proj_mut(m).unwrap().bullet;
        if b.steps > 0 {
            b.steps -= 1;
            if b.steps == 0 {
                let axis = b.dir.map(axis_of);
                self.bullet_pick(m, axis, Some(t));
            }
        }
        let Some(dir) = pj::bullet(m).and_then(|b| b.dir) else { return };
        let cur = block_of(m.pos);
        let axis = axis_of(dir);
        let s = STEP[dir as usize];
        let next = [cur[0] + s[0], cur[1] + s[1], cur[2] + s[2]];
        let tp = block_of(t.pos);
        if self.loaded_and_can_stand_on(next) || cur[axis as usize] == tp[axis as usize] {
            self.bullet_pick(m, Some(axis), Some(t));
        }
    }

    /// `EntityReference.getEntity` for the bullet's target: a player or entity in this
    /// level, or nothing (and the bullet forgets it).
    fn bullet_target(&mut self, m: &mut Mob) -> Option<Aim> {
        let b = pj::bullet(m)?;
        let uuid = b.target?;
        let here = self.players.dim;
        let player = |p: &Player| Aim {
            pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
            height: p.height(),
            homing: !p.dead && p.gamemode != 3,
        };
        let found = match self.players.get(&b.target_id).filter(|p| p.snap.uuid == uuid && p.snap.dim == here) {
            Some(p) => Some((p.snap.id, player(p))),
            None => match self.players.values().find(|p| p.snap.uuid == uuid && p.snap.dim == here) {
                Some(p) => Some((p.snap.id, player(p))),
                None => self
                    .mobs
                    .list
                    .get(&b.target_id)
                    .filter(|o| o.uuid == uuid && !o.removed)
                    .or_else(|| self.mobs.list.get(&self.mobs.list.by_uuid(uuid)?))
                    .map(|o| (o.id, Aim { pos: o.pos, height: o.bb().max[1] - o.bb().min[1], homing: o.alive() })),
            },
        };
        let b = &mut pj::proj_mut(m).unwrap().bullet;
        match found {
            Some((id, aim)) => {
                b.target_id = id;
                Some(aim)
            }
            None => {
                b.target = None;
                b.target_id = 0;
                None
            }
        }
    }

    /// `ShulkerBullet.selectNextMoveDirection`: within 2 blocks of the target's middle, head
    /// straight for it; else one block along a free direction towards it (off `avoid`), or
    /// a random one. Then 10 to 50 ticks until the next pick.
    fn bullet_pick(&self, m: &mut Mob, avoid: Option<u8>, target: Option<Aim>) {
        let cur = block_of(m.pos);
        let (tp, y_off) = match target {
            None => ([cur[0], cur[1] - 1, cur[2]], 0.5),
            Some(t) => {
                let yo = t.height * 0.5;
                (block_of([t.pos[0], t.pos[1] + yo, t.pos[2]]), yo)
            }
        };
        let mut aim = [tp[0] as f64 + 0.5, tp[1] as f64 + y_off, tp[2] as f64 + 0.5];
        let mut sel = None;
        let c = [tp[0] as f64 + 0.5 - m.pos[0], tp[1] as f64 + 0.5 - m.pos[1], tp[2] as f64 + 0.5 - m.pos[2]];
        if c[0] * c[0] + c[1] * c[1] + c[2] * c[2] >= 4.0 {
            let empty = |d: u8| {
                let s = STEP[d as usize];
                crate::data::behavior::air(self.world.get_block(cur[0] + s[0], cur[1] + s[1], cur[2] + s[2]))
            };
            let mut options = Vec::new();
            for axis in 0..3u8 {
                if avoid == Some(axis) {
                    continue;
                }
                // (towards +, towards -) along the axis: east/west, up/down, south/north.
                let (plus, minus) = [(5, 4), (1, 0), (3, 2)][axis as usize];
                let (c, t) = (cur[axis as usize], tp[axis as usize]);
                if c < t && empty(plus) {
                    options.push(plus);
                } else if c > t && empty(minus) {
                    options.push(minus);
                }
            }
            let mut s = m.rng.int(6) as u8;
            if options.is_empty() {
                let mut attempts = 5;
                while !empty(s) && attempts > 0 {
                    s = m.rng.int(6) as u8;
                    attempts -= 1;
                }
            } else {
                s = options[m.rng.int(options.len() as i32) as usize];
            }
            let st = STEP[s as usize];
            aim = [m.pos[0] + st[0] as f64, m.pos[1] + st[1] as f64, m.pos[2] + st[2] as f64];
            sel = Some(s);
        }
        let d = [aim[0] - m.pos[0], aim[1] - m.pos[1], aim[2] - m.pos[2]];
        let dist = length(d);
        let steps = 10 + m.rng.int(5) * 10;
        let b = &mut pj::proj_mut(m).unwrap().bullet;
        b.dir = sel;
        b.delta = if dist == 0.0 { [0.0; 3] } else { d.map(|v| v / dist * SPEED) };
        b.steps = steps;
        m.tracker.sync_velocity = true;
    }

    /// `Level.loadedAndEntityCanStandOn`: a loaded block whose collision shape covers its top.
    fn loaded_and_can_stand_on(&self, p: [i32; 3]) -> bool {
        if !self.world.is_loaded(ChunkPos { x: p[0] >> 4, z: p[2] >> 4 }) {
            return false;
        }
        let reg = crate::data::blocks::registry();
        let state = self.world.get_block(p[0], p[1], p[2]);
        reg.shapes[reg.info(state).shape as usize].iter().any(|b| b[4] >= 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0)
    }

    /// `ShulkerBullet.onHitEntity` / `onHitBlock`, then `onHit`'s `destroy`: 4 damage and
    /// levitation for 10 seconds when it hurts, or a burst at a block.
    pub(super) fn bullet_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match hit {
            Hit::Entity(t, _) => {
                let living_owner = owner.filter(|o| self.is_living(o.id, o.player));
                let living = t.player || self.mobs.list.get(&t.id).is_some_and(|o| o.t.has(MobType::LIVING));
                if self.projectile_hurt(m, living_owner, t, DamageKind::MobProjectile, 4.0, [0.0; 3]) && living {
                    self.give_effect(t, Effect::new(effect::LEVITATION, 200, 0), Some(owner.map_or(m.id, |o| o.id)));
                }
            }
            Hit::Block(_) => {
                self.send_particles("minecraft:explosion", m.pos, 2, [0.2; 3], 0.0);
                self.sound_of(m, "entity.shulker_bullet.hit", 1.0, 1.0);
            }
        }
        m.removed = true;
        self.game_event(GameEvent::EntityDamage, m.pos, GameCtx::by(m.id));
    }

    /// `ShulkerBullet.hurtServer`: any hit breaks it, with a sound and sparks. Always true.
    pub(in crate::game::sim) fn bullet_hurt(&mut self, id: i32) -> bool {
        let Some(o) = self.mobs.list.get_mut(&id) else { return false };
        o.removed = true;
        let (pos, silent) = (o.pos, o.silent);
        self.bullet_breaks(id, pos, silent);
        true
    }

    pub(super) fn bullet_breaks(&mut self, id: i32, pos: [f64; 3], silent: bool) {
        if !silent {
            self.projectile_sound(pos, "entity.shulker_bullet.hurt", 1.0, 1.0);
        }
        self.send_particles("minecraft:crit", pos, 15, [0.2; 3], 0.0);
        self.game_event(GameEvent::EntityDamage, pos, GameCtx::by(id));
    }
}
