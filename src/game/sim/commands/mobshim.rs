//! Stand-ins for the mob code's command entry points (`mob_nbt`, `load_mob_nbt`,
//! `summon_nbt`, `hurt_mob` in src/game/sim/mobs.rs), which are written on the mobs
//! branch but not on main yet. Same names and signatures: delete this file when they
//! land (the duplicate definitions will not compile).

use super::*;
use crate::game::effect;
use crate::game::mob::{self, MobType};
use crate::nbt::{Compound, Tag};

impl Sim {
    /// `/summon` with data: the summon position wins over any `Pos` in it.
    pub(in crate::game::sim) fn summon_nbt(&mut self, name: &str, pos: [f64; 3], nbt: &Compound) -> Option<i32> {
        let id = self.summon(name, pos)?;
        if !nbt.0.is_empty() {
            let mut c = nbt.clone();
            c.remove("Pos");
            self.load_mob_nbt(id, &c);
        }
        Some(id)
    }

    // ---------------------------------------------------------------- saved form

    /// A mob's saved data as `/data get entity` and `nbt=` see it (the common
    /// `Entity`, `LivingEntity` and `Mob` fields).
    pub(in crate::game::sim) fn mob_nbt(&self, id: i32) -> Option<Compound> {
        let m = self.mob(id)?;
        let mut c = Compound::new();
        let living = m.t.has(MobType::LIVING);
        c.insert("id", Tag::String(super::select::mob_type_id(m.ty).into()));
        c.insert("Pos", Tag::List(6, m.pos.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Motion", Tag::List(6, m.vel.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Rotation", Tag::List(5, vec![Tag::Float(m.yaw), Tag::Float(m.pitch)]));
        c.insert("fall_distance", Tag::Double(m.fall_distance));
        c.insert("Fire", Tag::Short(m.fire_ticks.clamp(i16::MIN as i32, i16::MAX as i32) as i16));
        c.insert("Air", Tag::Short(m.air.clamp(i16::MIN as i32, i16::MAX as i32) as i16));
        c.insert("OnGround", Tag::Byte(m.on_ground as i8));
        c.insert("Invulnerable", Tag::Byte(m.invulnerable as i8));
        c.insert("PortalCooldown", Tag::Int(0));
        c.insert("UUID", Tag::IntArray(super::select::uuid_ints(m.uuid)));
        if let Some(n) = &m.custom_name {
            c.insert("CustomName", (**n).clone());
        }
        if m.silent {
            c.insert("Silent", Tag::Byte(1));
        }
        if m.no_gravity {
            c.insert("NoGravity", Tag::Byte(1));
        }
        if m.glowing {
            c.insert("Glowing", Tag::Byte(1));
        }
        if m.frozen_ticks > 0 {
            c.insert("TicksFrozen", Tag::Int(m.frozen_ticks));
        }
        if !m.tags.is_empty() {
            c.insert("Tags", Tag::List(8, m.tags.iter().map(|s| Tag::String(s.clone())).collect()));
        }
        if living {
            c.insert("Health", Tag::Float(m.health));
            c.insert("HurtTime", Tag::Short(m.hurt_time as i16));
            c.insert("HurtByTimestamp", Tag::Int(m.last_hurt_by_mob_time as i32));
            c.insert("DeathTime", Tag::Short(m.death_time as i16));
            c.insert("AbsorptionAmount", Tag::Float(m.absorption));
            c.insert("attributes", m.attrs.to_nbt());
            if !m.effects.is_empty() {
                c.insert("active_effects", Tag::List(10, m.effects.iter().map(|e| Tag::Compound(e.write())).collect()));
            }
            c.insert("FallFlying", Tag::Byte(0));
            c.insert("CanPickUpLoot", Tag::Byte(m.can_pick_up_loot as i8));
            c.insert("PersistenceRequired", Tag::Byte(m.persistent as i8));
            c.insert("LeftHanded", Tag::Byte(m.left_handed as i8));
            if m.no_ai {
                c.insert("NoAI", Tag::Byte(1));
            }
            if m.t.is_a(mob::types_gen::base::AGEABLEMOB) {
                c.insert("Age", Tag::Int(m.baby_age));
                c.insert("ForcedAge", Tag::Int(m.forced_age));
            }
        }
        Some(c)
    }

    /// Apply saved data to a mob, keeping its UUID (vanilla `Entity.load`), for the
    /// fields `mob_nbt` shows.
    pub(in crate::game::sim) fn load_mob_nbt(&mut self, id: i32, c: &Compound) -> bool {
        let Some(m) = self.mob_mut(id) else { return false };
        let list3 = |k: &str| -> Option<[f64; 3]> {
            let l = c.list(k)?;
            (l.len() == 3).then(|| [l[0].as_f64().unwrap_or(0.0), l[1].as_f64().unwrap_or(0.0), l[2].as_f64().unwrap_or(0.0)])
        };
        let flag = |k: &str| c.int(k).map(|v| v != 0);
        if let Some(p) = list3("Pos") {
            m.pos = p.map(|v| v.clamp(-30_000_512.0, 30_000_512.0));
            m.old_pos = m.pos;
            m.tracker.force = true;
        }
        if let Some(v) = list3("Motion") {
            m.vel = v.map(|x| if x.abs() > 10.0 { 0.0 } else { x });
            m.tracker.sync_velocity = true;
        }
        if let Some(l) = c.list("Rotation") {
            if l.len() == 2 {
                let yaw = l[0].as_f64().unwrap_or(0.0) as f32;
                let pitch = l[1].as_f64().unwrap_or(0.0) as f32;
                m.yaw = mob::wrap_degrees(yaw);
                m.pitch = mob::wrap_degrees(pitch).clamp(-90.0, 90.0);
                m.head_yaw = m.yaw;
                m.body_yaw = m.yaw;
                m.tracker.force = true;
            }
        }
        if let Some(f) = c.get("fall_distance").and_then(|t| t.as_f64()) {
            m.fall_distance = f;
        }
        if let Some(f) = c.int("Fire") {
            m.fire_ticks = f as i32;
        }
        if let Some(a) = c.int("Air") {
            m.air = a as i32;
        }
        if let Some(g) = flag("OnGround") {
            m.on_ground = g;
        }
        if let Some(v) = flag("Invulnerable") {
            m.invulnerable = v;
        }
        if let Some(n) = c.get("CustomName") {
            m.set_custom_name(Some(Arc::new(n.clone())));
        }
        if let Some(v) = flag("Silent") {
            m.set_silent(v);
        }
        if let Some(v) = flag("NoGravity") {
            m.set_no_gravity(v);
        }
        if let Some(v) = flag("Glowing") {
            m.glowing = v;
            m.refresh_look();
        }
        if let Some(v) = c.int("TicksFrozen") {
            m.frozen_ticks = v as i32;
        }
        if let Some(l) = c.list("Tags") {
            m.tags = l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect();
        }
        if m.t.has(MobType::LIVING) {
            if let Some(l) = c.list("attributes") {
                m.attrs.load_nbt(l);
            }
            if let Some(h) = c.get("Health").and_then(|t| t.as_f64()) {
                m.set_health(h as f32);
            }
            if let Some(a) = c.get("AbsorptionAmount").and_then(|t| t.as_f64()) {
                m.absorption = (a as f32).max(0.0);
            }
            if let Some(l) = c.list("active_effects") {
                m.effects = l.iter().filter_map(|t| effect::Effect::read(t.as_compound()?)).collect();
                m.effects_dirty = true;
                mob::combat::refresh_effect_attrs(m);
                m.refresh_look();
            }
            if let Some(v) = flag("CanPickUpLoot") {
                m.can_pick_up_loot = v;
            }
            if let Some(v) = flag("PersistenceRequired") {
                m.persistent = v;
            }
            if let Some(v) = flag("LeftHanded") {
                m.set_left_handed(v);
            }
            if let Some(v) = flag("NoAI") {
                m.set_no_ai(v);
            }
            if m.t.is_a(mob::types_gen::base::AGEABLEMOB) {
                if let Some(age) = c.int("Age") {
                    m.set_baby_age(age as i32);
                }
                if let Some(f) = c.int("ForcedAge") {
                    m.forced_age = f as i32;
                }
            }
        }
        true
    }

    // ---------------------------------------------------------------- kill, damage

    /// Hurt a mob from a command: true if it took the damage.
    pub(in crate::game::sim) fn hurt_mob(&mut self, id: i32, amount: f32, kind: DamageKind, _attacker: Option<i32>) -> bool {
        let Some(m) = self.mob_mut(id) else { return false };
        if !m.alive() || (m.invulnerable && !kind.bypasses_invulnerability()) {
            return false;
        }
        if !m.t.has(MobType::LIVING) {
            m.removed = true;
            return true;
        }
        let h = m.health - amount.max(0.0);
        m.set_health(h);
        if m.health <= 0.0 {
            m.removed = true;
        }
        true
    }
}
