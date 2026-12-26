//! Evoker fangs (vanilla `EvokerFangs`): after their warm-up they snap shut, biting every
//! living thing they touch for 6 (magic) damage, and are gone a second later.

use super::kinds::{Behavior, Kind};
use super::scene::Ent;
use super::types_gen::id;
use super::{Action, Cx, Damage, Mob, OnHit, SpawnReason};
use crate::game::DamageKind;
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct Fangs {
    /// `warmupDelayTicks` ("Warmup").
    pub warmup: i32,
    /// `lifeTicks`: counts down once the fangs have snapped.
    pub life: i32,
    /// `sentSpikeEvent`.
    pub sent: bool,
    /// The evoker that called them up ("Owner").
    pub owner: Option<Uuid>,
}

impl Default for Fangs {
    fn default() -> Self {
        Fangs { warmup: 0, life: 22, sent: false, owner: None }
    }
}

pub fn fangs(m: &Mob) -> Option<&Fangs> {
    match &m.kind {
        Kind::Fangs(f) => Some(f),
        _ => None,
    }
}

fn fangs_mut(m: &mut Mob) -> &mut Fangs {
    if !matches!(m.kind, Kind::Fangs(_)) {
        m.kind = Kind::Fangs(Box::default());
    }
    match &mut m.kind {
        Kind::Fangs(f) => f,
        _ => unreachable!(),
    }
}

/// `new EvokerFangs(level, x, y, z, rotation, warmup, owner)` (`yaw` in degrees).
pub fn new(pos: [f64; 3], yaw: f32, warmup: i32, owner: Uuid) -> Mob {
    let mut m = Mob::new(id::EVOKER_FANGS, 0, pos, SpawnReason::MobSummoned);
    (m.yaw, m.old_yaw, m.head_yaw, m.body_yaw) = (yaw, yaw, yaw, yaw);
    let f = fangs_mut(&mut m);
    f.warmup = warmup;
    f.owner = Some(owner);
    m
}

pub struct FangsBehavior;
pub static FANGS: FangsBehavior = FangsBehavior;

/// `dealDamageTo` by fangs `id` at `pos`: 6 magic damage, or indirect magic from the owner, who is
/// spared with everything allied to it.
pub(crate) fn bite(id: i32, pos: [f64; 3], t: &Ent, owner: Option<&Ent>) -> Option<Action> {
    if !t.alive() || t.has(Ent::NOT_TARGETABLE) || owner.is_some_and(|o| o.id == t.id || super::goals::ents_allied(o, t)) {
        return None;
    }
    let damage = match owner {
        None => Damage::of(DamageKind::Magic),
        Some(o) => Damage { kind: DamageKind::IndirectMagic, attacker: Some(o.id), direct: Some(id), pos: Some(pos), breach: 0 },
    };
    Some(Action::Hurt { target: t.id, amount: 6.0, damage, knockback: None, event_only: false, on_hit: OnHit::default() })
}

impl Behavior for FangsBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Fangs(Box::default());
        m.solid = false;
        m.data.set_lifetime(22);
    }
    fn pushable(&self, _m: &Mob) -> bool {
        false
    }
    /// `EvokerFangs.tick` (server side).
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        let f = fangs_mut(m);
        f.warmup -= 1;
        if f.warmup >= 0 {
            return;
        }
        if f.warmup == -8 {
            let owner_uuid = f.owner;
            // `getOwner` finds players in other levels too: the simulation looks for them.
            let owner = owner_uuid.and_then(|u| cx.scene.by_uuid(u)).filter(|e| e.living()).cloned();
            let area = m.bb().inflate(0.2, 0.0, 0.2);
            let mut hit: Vec<Ent> = cx.scene.near(&area).filter(|e| e.living() && e.bb.intersects(&area)).cloned().collect();
            hit.sort_by_key(|e| e.id);
            for t in &hit {
                match owner_uuid.filter(|_| owner.is_none()) {
                    Some(owner) => cx.push(Action::Bite { fangs: m.id, pos: m.pos, target: t.id, owner }),
                    None => bite(m.id, m.pos, t, owner.as_ref()).into_iter().for_each(|a| cx.push(a)),
                }
            }
        }
        let f = fangs_mut(m);
        if !f.sent {
            f.sent = true;
            cx.push(Action::EntityEvent { id: m.id, event: 4 });
        }
        let f = fangs_mut(m);
        f.life -= 1;
        let life = f.life;
        if life < 0 {
            m.removed = true;
        }
        // BDS 1.26.71 (probe `evoker`): from the bite on, DataLifetimeTicks falls by two a
        // tick from 18 down to -1 (Java's fangs count one a tick, from 21).
        m.data.set_lifetime((2 * life - 24).max(-1));
    }
    /// `hurtServer` is always false.
    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let f = fangs(m).cloned().unwrap_or_default();
        c.insert("Warmup", Tag::Int(f.warmup));
        if let Some(u) = f.owner {
            c.insert("Owner", super::save::uuid_tag(u));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let warmup = c.int("Warmup").unwrap_or(0) as i32;
        let owner = c.get("Owner").and_then(super::save::uuid_of);
        let f = fangs_mut(m);
        f.warmup = warmup;
        f.owner = owner;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fangs_save_their_warm_up_and_owner() {
        let mut m = Mob::new(id::EVOKER_FANGS, 0, [0.0; 3], SpawnReason::Command);
        let f = fangs_mut(&mut m);
        f.warmup = 5;
        f.owner = Some(Uuid::from_u128(9));
        let mut c = Compound::new();
        FANGS.save(&m, &mut c);
        let mut back = Mob::new(id::EVOKER_FANGS, 0, [0.0; 3], SpawnReason::Command);
        FANGS.load(&mut back, &c);
        let b = fangs(&back).unwrap();
        assert_eq!((b.warmup, b.owner, b.life), (5, Some(Uuid::from_u128(9)), 22));
    }
}
