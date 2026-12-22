//! The motion the server keeps for a player (vanilla's `deltaMovement` of a `ServerPlayer`)
//! and how a hurt pushes one.
//!
//! A player's game moves the player; the server only hears where it went. Knockback still
//! starts at the server: vanilla moves its copy of the player along each tick as if nobody
//! held a key (gravity, friction, what jumps and pushes left), and any hit that counts in
//! full sends that motion to the player's game, which takes it as the player's own. A hit
//! with a direction first adds the push. Java clients work nothing of this out themselves:
//! without the packet a player that a mob hits stays where it is.
//!
//! What is sent when (vanilla `Entity.syncVelocity`, read by the tracker once a tick):
//! - [`Sim::hurt_moves_player`]: a hurt marks the motion, and pushes it by 0.4 unless its
//!   kind has no direction (fire, falls, magic).
//! - [`Sim::knock_player`], [`Sim::push_entity`]: more push on top. They mark nothing, as in
//!   vanilla: what follows a hurt goes out with the hurt.
//! - A player's own attack sends the motion at once (sim/melee.rs).
//!
//! Mojang's Bedrock server sends a motion only when there was a push, so a hurt without one
//! (poison, a fall) leaves a Bedrock player's motion alone.

use super::shield::DamageFrom;
use super::*;
use crate::game::attribute as attr;
use crate::game::combat::{self, Flavor};
use crate::game::mob::motion::{block_friction, modified_friction};
use crate::game::mob::types_gen::attr as full_attr;

/// A player moved: what vanilla's server makes of it (`handleMovePlayer`).
pub(super) fn note_move(p: &mut Player, old: Pos, pos: Pos, tick: u64) {
    let m = &mut p.melee;
    m.known = [pos.x - old.x, pos.y - old.y, pos.z - old.z];
    m.known_tick = tick;
    let stood = old.on_ground && !m.lifted;
    m.lifted = false;
    // Leaving the ground upwards is a jump (`jumpFromGround`), unless a push lifted the
    // player off it.
    if stood && !pos.on_ground && pos.y > old.y {
        let boost = p.effects.iter().find(|e| e.id == effect::JUMP_BOOST).map_or(0.0, |e| 0.1 * (e.amplifier as f64 + 1.0));
        let power = p.attr_values[full_attr::JUMP_STRENGTH as usize] + boost;
        let m = &mut p.melee;
        m.server_vel[1] = m.server_vel[1].max(power);
        if p.sprinting {
            let r = (pos.yaw as f64).to_radians();
            m.server_vel[0] -= r.sin() * 0.2;
            m.server_vel[2] += r.cos() * 0.2;
        }
    } else if !old.on_ground && pos.on_ground {
        // Landing (`updateEntityMovementAfterFallOn`).
        m.server_vel[1] = 0.0;
    }
}

impl Player {
    /// The server's motion of the player goes to its game, if a hurt asked for that.
    fn send_motion(&mut self) {
        let m = &mut self.melee;
        let (sync, pushed) = (m.sync, m.pushed);
        (m.sync, m.pushed) = (false, false);
        if sync && (pushed || self.snap.edition == Edition::Java) {
            self.send(Event::Velocity(self.melee.server_vel));
        }
    }

    /// The motion ends (`setDeltaMovement(Vec3.ZERO)`): a new body, a seat.
    pub(super) fn stop_motion(&mut self) {
        let m = &mut self.melee;
        m.server_vel = [0.0; 3];
        (m.lifted, m.sync, m.pushed) = (false, false, false);
    }
}

/// `LivingEntity.aiStep` and `travel` for a player without input: what a tick leaves of the
/// motion. Walls are not looked at: the motion that knockback starts from only differs for
/// a player that was pushed into one a moment ago.
fn fade(p: &mut Player, world: &World) {
    let pos = p.snap.pos;
    let mut v = p.melee.server_vel;
    if v[0] * v[0] + v[2] * v[2] < 9.0e-6 {
        (v[0], v[2]) = (0.0, 0.0);
    }
    if v[1].abs() < 0.003 {
        v[1] = 0.0;
    }
    // Rising, the server's copy has left the ground, whatever the player's game last said.
    p.melee.lifted = v[1] > 0.0 && pos.on_ground;
    let ground = pos.on_ground && !p.melee.lifted;
    let gravity = {
        let g = p.attr(full_attr::GRAVITY);
        if v[1] <= 0.0 && p.effect(effect::SLOW_FALLING).is_some() { g.min(0.01) } else { g }
    };
    if p.fall_flying {
        // Gliding: about what the player's game does, which it told.
        p.melee.server_vel = p.melee.known;
        return;
    }
    if p.is_flying() {
        let f = modified_friction(0.91, p.attr(full_attr::AIR_DRAG_MODIFIER) as f32) as f64;
        p.melee.server_vel = [v[0] * f, v[1] * 0.6, v[2] * f];
        return;
    }
    if p.env.in_water || p.env.in_lava {
        if ground {
            v[1] = 0.0;
        }
        let (flat, sink) = match p.env.in_water {
            true => (if p.sprinting { 0.9_f32 } else { 0.8 }, gravity / 16.0),
            false => (0.5, gravity / 4.0),
        };
        let y = v[1] * if p.env.in_water { 0.8_f32 } else { 0.5 } as f64;
        p.melee.server_vel = [v[0] * flat as f64, if p.env.in_water && p.sprinting { y } else { y - sink }, v[2] * flat as f64];
        return;
    }
    if ground {
        v[1] = 0.0;
    } else {
        // `handleOnClimbable`: hanging on a ladder.
        let feet = world.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        if feet != 0 && tags().block("climbable").is_some_and(|t| t.contains(registry().block_index(feet))) {
            let most = 0.15_f32 as f64;
            v = [v[0].clamp(-most, most), v[1].max(if p.env.sneaking { 0.0 } else { -most }), v[2].clamp(-most, most)];
        }
    }
    let drag = p.attr(full_attr::AIR_DRAG_MODIFIER) as f32;
    if v[0] != 0.0 || v[2] != 0.0 {
        let mut f = modified_friction(0.91, drag);
        if ground {
            let below = world.get_block(pos.x.floor() as i32, (pos.y - 0.500001).floor() as i32, pos.z.floor() as i32);
            f *= modified_friction(block_friction(below), p.attr(full_attr::FRICTION_MODIFIER) as f32);
        }
        (v[0], v[2]) = (v[0] * f as f64, v[2] * f as f64);
    }
    v[1] = match p.effect(effect::LEVITATION) {
        Some(e) => v[1] + (0.05 * (e.amplifier as f64 + 1.0) - v[1]) * 0.2,
        None => v[1] - gravity,
    } * modified_friction(0.98, drag) as f64;
    p.melee.server_vel = v;
}

impl Sim {
    /// The player's own tick: a push from before the tick (a command's) goes out whole, then
    /// the motion fades.
    pub(super) fn player_motion_tick(&mut self, id: i32) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        p.send_motion();
        if p.vehicle.is_some() || p.sleep.bed.is_some() {
            p.stop_motion();
            return;
        }
        fade(p, &world);
    }

    /// The entities have had their tick: the players they hurt get their motion (vanilla's
    /// tracker, before the next tick lets it fade).
    pub(super) fn send_player_motions(&mut self) {
        for p in self.players.values_mut().filter(|p| p.melee.sync || p.melee.pushed) {
            p.send_motion();
        }
    }

    /// The part of `LivingEntity.hurtServer` that moves the one hurt, for a player and a hit
    /// that counted in full: marked for sending, and `dealDefaultKnockback`. `blocked`: a
    /// shield took part of the hit.
    pub(super) fn hurt_moves_player(&mut self, id: i32, kind: DamageKind, attacker: Option<i32>, from: Option<DamageFrom>, blocked: bool) {
        // A player's attack pushes and sends by the combat rules (sim/melee.rs, spear.rs).
        let by_rules =
            matches!(kind, DamageKind::PlayerAttack | DamageKind::MaceSmash | DamageKind::Spear) && attacker.is_some_and(|a| self.players.contains_key(&a));
        let source = from.map(|f| f.pos).or_else(|| self.entity_pos(attacker?));
        let Some(p) = self.players.get_mut(&id) else { return };
        if !kind.no_impact() && !by_rules {
            p.melee.sync = true;
        }
        if kind.no_knockback() {
            return;
        }
        // Where the hit came from, seen from the player: a projectile's way back, else the
        // source of the damage, else nowhere.
        let me = p.snap.pos;
        let towards = match (from.and_then(|f| f.along), source) {
            (Some(way), _) => [-way[0], -way[1]],
            (None, Some(at)) => [at[0] - me.x, at[2] - me.z],
            (None, None) => [0.0, 0.0],
        };
        if !blocked {
            // `ServerPlayer.indicateDamage`: the view tilts away from the blow.
            p.send(Event::HurtTilt { yaw: towards[1].atan2(towards[0]).to_degrees() as f32 - me.yaw });
        }
        if by_rules {
            return;
        }
        match self.s.combat.knockback {
            Flavor::Java => self.knock_player(id, 0.4_f32 as f64, towards[0], towards[1]),
            Flavor::Bedrock => {
                let Some(t) = self.knock_target(id) else { return };
                let [x, z] = self.some_direction(towards);
                self.set_player_motion(id, combat::knockback_bedrock(&t, [-x, -z], false, 0));
            }
        }
    }

    /// `LivingEntity.knockback` for a player: thrown away from `(x, z)`, which points at
    /// where the push comes from. The player's game hears of it with the hurt it belongs to.
    pub(super) fn knock_player(&mut self, id: i32, strength: f64, x: f64, z: f64) {
        let Some(t) = self.knock_target(id) else { return };
        if strength * (1.0 - t.resistance) > 0.0 {
            self.set_player_motion(id, combat::knock_java(&t, t.vel, strength, self.some_direction([x, z])));
        }
    }

    fn set_player_motion(&mut self, id: i32, vel: [f64; 3]) {
        if let Some(p) = self.players.get_mut(&id) {
            p.melee.server_vel = vel;
            p.melee.pushed = true;
        }
    }

    /// `Entity.push` on a player: added to its motion. As in vanilla a Java player's game
    /// hears of it only if a hurt goes with it; `sync` sends it either way.
    pub(super) fn push_player(&mut self, id: i32, vel: [f64; 3], sync: bool) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead && p.gamemode != 3) else { return };
        let m = &mut p.melee;
        for (v, d) in m.server_vel.iter_mut().zip(vel) {
            *v += d;
        }
        m.pushed = true;
        m.sync |= sync || p.snap.edition == Edition::Bedrock;
    }

    /// A mob brushed against a player (`LivingEntity.pushEntities`): its game moves it aside
    /// by itself, so this is only for the hurt that may follow to start from.
    pub(super) fn shove_player(&mut self, id: i32, vel: [f64; 3]) {
        let Some(p) = self.players.get_mut(&id) else { return };
        for (v, d) in p.melee.server_vel.iter_mut().zip(vel) {
            *v += d;
        }
    }

    /// A player as knockback sees it, by the rule.
    pub(super) fn knock_target(&self, id: i32) -> Option<combat::Target> {
        let p = self.players.get(&id)?;
        let m = &p.melee;
        let on_ground = p.snap.pos.on_ground;
        let vel = match self.s.combat.knockback {
            // The real motion: how the client last moved, after a tick of friction and
            // gravity as Mojang's Bedrock server holds it (a walker's 0.2 blocks a tick are a
            // velocity of 0.11; a standing player is pulled down at 0.0784).
            Flavor::Bedrock if !m.pushed => {
                let k = if self.tick.saturating_sub(m.known_tick) <= 1 { m.known } else { [0.0; 3] };
                let friction = if on_ground { 0.6 * 0.91 } else { 0.91 };
                [k[0] * friction, if on_ground { -0.0784 } else { (k[1] - 0.08) * 0.98 }, k[2] * friction]
            }
            _ => m.server_vel,
        };
        let resistance = p.attr(attr::KNOCKBACK_RESISTANCE).clamp(0.0, 1.0);
        Some(combat::Target { vel, on_ground: on_ground && !m.lifted, resistance })
    }

    /// A horizontal direction of length 1, any one for a source right on the spot.
    fn some_direction(&self, [mut x, mut z]: [f64; 2]) -> [f64; 2] {
        while x * x + z * z < 1.0e-5 {
            x = (fastrand::f64() - fastrand::f64()) * 0.01;
            z = (fastrand::f64() - fastrand::f64()) * 0.01;
        }
        let len = (x * x + z * z).sqrt();
        [x / len, z / len]
    }
}
