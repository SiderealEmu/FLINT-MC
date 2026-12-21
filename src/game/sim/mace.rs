//! The mace's smash attack (`MaceItem`): what a hit out of a fall does besides its damage
//! (`combat::smash_bonus`). Density and Breach are part of the damage, Wind Burst throws the
//! attacker up again.

use super::*;
use crate::game::attribute as attr;
use crate::game::command_out::CmdEvent;
use crate::game::mob::types::MobType;
use crate::game::{Blast, particle};

/// `MaceItem.canSmashAttack`.
pub(super) fn can_smash(p: &Player) -> bool {
    p.fall_distance > 1.5 && !p.fall_flying
}

impl Sim {
    /// `EnchantmentHelper.modifyArmorEffectiveness`: the Breach level of the weapon a melee
    /// hit was made with.
    pub(super) fn breach_of(&self, kind: DamageKind, attacker: Option<i32>) -> u8 {
        if !matches!(kind, DamageKind::PlayerAttack | DamageKind::MaceSmash | DamageKind::Spear | DamageKind::MobAttack) {
            return 0;
        }
        let Some(a) = attacker else { return 0 };
        match self.players.get(&a) {
            Some(p) => p.inv.held().enchantment("breach"),
            None => self.mobs.list.get(&a).map_or(0, |m| m.equipment[mob::slot::MAINHAND].enchantment("breach")),
        }
    }

    /// `MaceItem.hurtEnemy`, Wind Burst, then `postHurtEnemy`. `bb` is the target's box.
    pub(super) fn mace_smash(&mut self, id: i32, h: &super::melee::Hit, fall: f64, target: i32, bb: &Aabb) {
        let at = [(bb.min[0] + bb.max[0]) / 2.0, bb.min[1], (bb.min[2] + bb.max[2]) / 2.0];
        let grounded = match self.players.get(&target) {
            Some(p) => p.snap.pos.on_ground,
            None => self.mobs.list.get(&target).is_some_and(|m| m.on_ground),
        };
        let Some(a) = self.players.get_mut(&id) else { return };
        // The attacker hangs in the air for a moment, and only what it falls from here on
        // can hurt it.
        a.melee.server_vel[1] = 0.01;
        a.impulse_y = Some(a.impulse_y.filter(|y| *y <= a.snap.pos.y).unwrap_or(a.snap.pos.y));
        a.impulse_grace = a.impulse_grace.max(40);
        a.smash_landing |= grounded;
        let v = a.melee.server_vel;
        let eye = [h.apos[0], h.apos[1] + 1.62, h.apos[2]];
        let flying = a.is_flying() || a.fall_flying;
        a.send(Event::Velocity(v));
        let (java, bedrock) = match (grounded, fall > 5.0) {
            (false, _) => ("item.mace.smash_air", "mace.smash_air"),
            (true, false) => ("item.mace.smash_ground", "mace.smash_ground"),
            (true, true) => ("item.mace.smash_ground_heavy", "mace.heavy_smash_ground"),
        };
        self.broadcast_near(h.apos, 16.0, Event::Sound { java, bedrock: "", pos: h.apos, volume: 1.0, pitch: 1.0 });
        self.broadcast_near(h.apos, 16.0, Event::LevelSound { pos: eye, name: bedrock, extra: -1, state: 0, entity: "" });
        self.smash_shockwave(id, fall, target, at, bb);
        let burst = h.weapon.enchantment("wind_burst");
        if burst > 0 && !flying {
            self.explode_as(h.apos, 3.5, false, super::explosion::Interaction::Trigger, None, None, Blast::WindBurst(burst));
        }
        if let Some(a) = self.players.get_mut(&id) {
            a.fall_distance = 0.0;
        }
    }

    /// `MaceItem.knockback`: dust under the target, and everyone living within 3.5 blocks of
    /// it is pushed away.
    fn smash_shockwave(&mut self, id: i32, fall: f64, target: i32, at: [f64; 3], bb: &Aabb) {
        const RANGE: f64 = 3.5;
        let on = [at[0].floor() as i32, (at[1] - 1.0e-5).floor() as i32, at[2].floor() as i32];
        self.broadcast_near(pos_f(on), 64.0, Event::LevelEvent { x: on[0], y: on[1], z: on[2], java: 2013, bedrock: 0, data: 750 });
        self.broadcast_near(at, 64.0, Event::BedrockLevelEvent { pos: at.map(|c| c as f32), id: 9815, data: 0 });
        let Some(a) = self.players.get(&id) else { return };
        let (dim, my_team) = (a.snap.dim, self.cmd.scores.team_of(&a.snap.name).map(|t| t.name.clone()));
        let owner = self.players.get(&target).map(|p| p.snap.uuid);
        let area = bb.inflate(RANGE, RANGE, RANGE);
        // The push on someone standing at `pos` (`getKnockbackPower`).
        let push = |pos: [f64; 3], resistance: f64| -> Option<[f64; 3]> {
            let d = [pos[0] - at[0], pos[1] - at[1], pos[2] - at[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if l > RANGE {
                return None;
            }
            let power = (RANGE - l) * 0.7f32 as f64 * if fall > 5.0 { 2.0 } else { 1.0 } * (1.0 - resistance);
            let k = if l < 1.0e-5 { 0.0 } else { power / l };
            (power > 0.0).then_some([d[0] * k, 0.7f32 as f64, d[2] * k])
        };
        let mut players: Vec<(i32, [f64; 3])> = Vec::new();
        for p in self.players.values() {
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            if p.snap.id == id
                || p.snap.id == target
                || p.dead
                || p.gamemode == 3
                || p.snap.dim != dim
                || p.gamemode == 1 && p.is_flying()
                || !Aabb::at(pos, PLAYER_WIDTH, PLAYER_HEIGHT).intersects(&area)
                || my_team.is_some() && self.cmd.scores.team_of(&p.snap.name).map(|t| &t.name) == my_team.as_ref()
            {
                continue;
            }
            if let Some(v) = push(pos, p.attr(attr::KNOCKBACK_RESISTANCE)) {
                players.push((p.snap.id, v));
            }
        }
        for (pid, k) in players {
            let Some(p) = self.players.get_mut(&pid) else { continue };
            let v = &mut p.melee.server_vel;
            *v = [v[0] + k[0], v[1] + k[1], v[2] + k[2]];
            let v = *v;
            p.send(Event::Velocity(v));
        }
        for (&mid, m) in self.mobs.list.iter_mut() {
            if mid == target
                || m.removed
                || !m.t.has(MobType::LIVING)
                || !m.bb().intersects(&area)
                || my_team.is_some() && m.team.as_deref() == my_team.as_deref()
                || owner.is_some() && m.owner == owner
                || m.ty == mob::types_gen::id::ARMOR_STAND && mob::decor::stand::is_marker(m)
            {
                continue;
            }
            if let Some(k) = push(m.pos, m.attr(mob::types_gen::attr::KNOCKBACK_RESISTANCE)) {
                m.vel = [m.vel[0] + k[0], m.vel[1] + k[1], m.vel[2] + k[2]];
                m.tracker.sync_velocity = true;
            }
        }
    }

    /// `ServerPlayer.checkFallDamage` after a smash: dust from the block landed on.
    pub(super) fn smash_landed(p: &Player, world: &World, fell: f64) {
        let on = [p.snap.pos.x.floor() as i32, (p.snap.pos.y - 0.2).floor() as i32, p.snap.pos.z.floor() as i32];
        let name = registry().block_of(world.get_block(on[0], on[1], on[2])).name;
        let mut options = crate::nbt::Compound::new();
        options.insert("block_state", crate::nbt::Tag::String(name.into()));
        let Some(dust) = particle::by_name("minecraft:block").and_then(|ty| particle::parse(ty, Some(&options)).ok()) else { return };
        let ev = CmdEvent::Particle {
            particle: dust,
            force: false,
            pos: [on[0] as f64 + 0.5, on[1] as f64 + 1.0, on[2] as f64 + 0.5],
            delta: [0.3; 3],
            speed: 0.15,
            count: (50.0 * fell).clamp(0.0, 200.0) as i32,
        };
        p.send(Event::Cmd(Arc::new(ev)));
    }
}
