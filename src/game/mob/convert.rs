//! `Mob.convertTo` with `ConversionType.SINGLE` (zombies drowning, husks, villagers turning
//! into zombie villagers...): the new mob takes over the old one's place, looks and state.

use super::types_gen::{base, meta};
use super::{Action, Cx, Mob, SpawnReason, Spawned, slot};

/// What `ConversionParams.single(mob, keepEquipment, preserveCanPickUpLoot)` carries over.
#[derive(Clone, Copy)]
pub struct Params {
    pub keep_equipment: bool,
    pub preserve_loot: bool,
}

/// `Mob.setBaby` of the new mob's class.
pub fn set_baby(m: &mut Mob, baby: bool) {
    if m.t.is_a(base::ZOMBIE) {
        super::kinds::zombie::set_baby(m, baby);
    } else if m.ty == super::types_gen::id::ZOGLIN {
        super::kinds::zoglin::set_baby(m, baby);
    } else if m.ty == super::types_gen::id::PIGLIN {
        super::kinds::piglin::set_baby(m, baby);
    } else if m.t.is_a(base::AGEABLEMOB) {
        m.set_baby_age(if baby { m.b.baby_start_age() } else { 0 });
    }
}

/// Build the mob `from` turns into (`ConversionType.SINGLE.convert` and `convertCommon`).
/// The caller runs its own after-conversion step, then `finish` adds it and discards `from`.
pub fn single(from: &mut Mob, to_ty: u16, p: Params) -> Mob {
    let mut to = Mob::new(to_ty, 0, from.pos, SpawnReason::Conversion);
    // copyPosition, then the movement and body state.
    to.old_pos = from.pos;
    to.yaw = from.yaw;
    to.pitch = from.pitch;
    to.old_yaw = from.yaw;
    to.vel = from.vel;
    if p.keep_equipment {
        for s in 0..slot::COUNT {
            if !from.equipment[s].is_empty() {
                to.equipment[s] = std::mem::take(&mut from.equipment[s]);
                to.drop_chances[s] = from.drop_chances[s];
            }
        }
        to.equipment_dirty = true;
        from.equipment_dirty = true;
    }
    to.fall_distance = from.fall_distance;
    // (Only for how long, not by whom.)
    if from.last_hurt_by_player_time != 0 {
        to.last_hurt_by_player_time = from.last_hurt_by_player_time;
    }
    let gliding = from.data.flag(meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING);
    to.set_shared_flag(super::data::flag::FALL_FLYING, gliding);
    to.hurt_time = from.hurt_time;
    to.body_yaw = from.body_yaw;
    // (Vanilla forgets where it looked: a new body's head is turned anywhere.)
    to.head_yaw = from.rng.float() * 360.0;
    to.on_ground = from.on_ground;
    if let Some(bed) = super::sleep::bed(from) {
        to.data.set(meta::LIVING_ENTITY_SLEEPING_POS, super::data::Value::Pos(Some(bed)));
    }
    // `to.setLeashedTo(holder, true)`: a lead goes over only when its holder is known. (Vanilla has
    // made the knot of one just loaded by now.)
    if let Some(l) = from.rare_mut().and_then(|r| r.leash.take()).filter(|l| l.holder().is_some() || matches!(l, super::Leash::Knot(_))) {
        super::leash::attach(&mut to, l);
    }
    common(from, &mut to, p.preserve_loot);
    to
}

/// `ConversionType.convertCommon`: what every conversion carries over (effects, names,
/// flags, persistence, tags, age).
pub fn common(from: &Mob, to: &mut Mob, preserve_loot: bool) {
    super::combat::set_absorption(to, from.absorption);
    for e in &from.effects {
        super::combat::add_effect(to, e.clone());
    }
    if from.is_baby() {
        set_baby(to, true);
    }
    if from.t.is_a(base::AGEABLEMOB) && to.t.is_a(base::AGEABLEMOB) {
        to.set_baby_age(from.baby_age);
        to.forced_age = from.forced_age;
        to.forced_age_timer = from.forced_age_timer;
    }
    to.angry_at = from.angry_at;
    if preserve_loot {
        to.can_pick_up_loot = from.can_pick_up_loot;
    }
    to.set_left_handed(from.left_handed);
    to.set_no_ai(from.no_ai);
    to.persistent |= from.persistent;
    to.data.set_bool(meta::ENTITY_CUSTOM_NAME_VISIBLE, from.data.bool(meta::ENTITY_CUSTOM_NAME_VISIBLE));
    to.set_shared_flag(super::data::flag::ON_FIRE, from.fire_ticks > 0 && !from.fire_immune());
    to.invulnerable = from.invulnerable;
    // (Not `damageCooldownTime`: the next blow hits a new one in full.)
    if from.spared != 0 {
        to.spared = from.spared;
    }
    to.portal.cooldown = from.portal.cooldown;
    to.set_no_gravity(from.no_gravity);
    to.set_silent(from.silent);
    to.tags = from.tags.clone();
    to.set_custom_name(from.custom_name.clone());
    if from.custom_data.is_some() {
        to.custom_data = from.custom_data.clone();
    }
    if from.t.is_a(base::ZOMBIE) && to.t.is_a(base::ZOMBIE) && super::kinds::zombie::can_break_doors(from) {
        super::kinds::zombie::set_can_break_doors(to, true);
    }
}

/// Whether it may turn into something else now: a plugin that said no is not asked again at once.
pub fn may(m: &Mob, cx: &Cx) -> bool {
    m.stays_until <= cx.tick
}

/// `addFreshEntity` for the new mob (it joins `from`'s team) and `discard` of the old one.
pub fn finish(from: &mut Mob, cx: &mut Cx, to: Mob) {
    let (rider, mount) = (from.passengers.first().copied(), from.vehicle);
    cx.push(Action::Converted { from: from.id, rider, mount, team: from.team.clone(), mob: Spawned(Box::new(to)) });
    from.removed = true;
}
