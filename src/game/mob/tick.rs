//! One mob tick, in vanilla's order: `ServerLevel` despawn check, `Entity.baseTick`,
//! `LivingEntity.baseTick`, `Mob.baseTick` (ambient sounds), `LivingEntity.tick`
//! (`aiStep` with `Mob.serverAiStep`), `Mob.aiStep` (burning in daylight) and `Mob.tick`.

use super::goal::flag;
use super::kinds::animal;
use super::types_gen::{base, meta};
use super::nav::{look_tick, move_tick};
use super::types::Category;
use super::{Action, Cx, Difficulty, Mob, MobType, combat, motion};

/// Tick a mob once. It may end up `removed` (despawned, died).
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    if wakes(m, cx) && begin(m, cx) {
        lives(m, cx);
    }
}

/// `setOldPosAndRot`, `tickCount++`: what a tick does to anybody, and all it does to displays,
/// interactions and markers.
#[inline]
pub fn grow_older(m: &mut Mob) {
    m.old_pos = m.pos;
    m.old_yaw = m.yaw;
    m.old_look = [m.head_yaw, m.pitch];
    m.age = m.age.wrapping_add(1);
    if m.spared > 0 {
        m.spared -= 1;
    }
    if m.age % 64 == 0 {
        m.shed();
    }
}

/// What comes before anything it does itself, or that its things do: whether it stays, and is a tick older.
pub fn wakes(m: &mut Mob, cx: &mut Cx) -> bool {
    if m.removed {
        return false;
    }
    // `Entity.checkDespawn`: only a `Mob` goes when it is far from everybody. Boats, carts and
    // arrows stay where they are, and so do armor stands.
    if m.t.is_a(base::MOB) {
        check_despawn(m, cx);
    } else if m.ty == super::types_gen::id::SHULKER_BULLET && cx.difficulty == Difficulty::Peaceful {
        m.removed = true;
    }
    if m.removed {
        return false;
    }
    grow_older(m);
    // Displays, interactions and markers have an empty tick: they only grow older.
    !super::decor::display::is_inert(m.ty, m.t.base)
}

/// The first part of a tick (after `wakes`), up to the look at what it wears
/// (`LivingEntity.detectEquipmentUpdates`). Whether there is more to come (`lives`).
pub fn begin(m: &mut Mob, cx: &mut Cx) -> bool {
    let b = m.b;
    // Item frames, paintings and leash knots have a `tick` that never reaches
    // `Entity.baseTick`: they do not burn, float or use portals.
    if m.t.is_a(base::BLOCKATTACHEDENTITY) {
        b.tick(m, cx);
        return false;
    }
    // Nor has an end crystal's, which feels blocks and portals all the same.
    if m.ty == super::types_gen::id::END_CRYSTAL {
        b.tick(m, cx);
        return false;
    }
    b.pre_tick(m, cx);
    // (Also a creeper that blew up: it moves and shoves no more.)
    if m.removed || matches!(cx.out.last(), Some(super::Action::Remove(id)) if *id == m.id) {
        return false;
    }
    if m.ty == super::types_gen::id::PUFFERFISH {
        m.refit(cx.view);
    }

    // The start of Entity.baseTick (computeSpeed first). A mob that goes through a portal is taken over by the
    // simulation, which has it `finish` its tick on the other side of a gateway.
    let before = m.last_known_pos.replace(m.pos).unwrap_or(m.pos);
    m.known_speed = [0, 1, 2].map(|a| m.pos[a] - before[a]);
    if m.boarding_cooldown > 0 {
        m.boarding_cooldown -= 1;
    }
    !super::portal::handle(m, cx) && finish_base(m, cx)
}

/// The rest of a tick, after the portal step of `Entity.baseTick`.
pub fn finish(m: &mut Mob, cx: &mut Cx) {
    if finish_base(m, cx) {
        lives(m, cx);
    }
}

/// The rest of `LivingEntity.baseTick` and what comes before `detectEquipmentUpdates`, or the whole
/// rest of the tick of something that does not live. Whether there is more to come (`lives`).
fn finish_base(m: &mut Mob, cx: &mut Cx) -> bool {
    let is_mob = !m.t.has(MobType::LIVING) || m.t.is_a(base::MOB);
    // Entity.baseTick / LivingEntity.baseTick
    let air = m.air;
    motion::base_tick(m, cx);
    if m.t.has(MobType::LIVING) {
        living_base_tail(m, cx);
        // `refreshDirtyAttributes`, and whoever has been fed.
        m.refit(cx.view);
        // Mob.baseTick
        if is_mob {
            let t = m.ambient_sound_time;
            m.ambient_sound_time += 1;
            if m.alive() && m.rng.int(1000) < t {
                m.ambient_sound_time = -m.b.ambient_sound_interval(m);
                play_ambient_sound(m, cx);
            }
            // The end of WaterAnimal.baseTick and AgeableWaterCreature.baseTick.
            let b = m.b;
            b.handle_air_supply(m, cx, air);
        }
    }
    if m.removed {
        return false;
    }

    // Entities that are not living have only their type's own tick (vanilla `Entity.tick`
    // overrides): no AI, no LivingEntity travel.
    if !m.t.has(MobType::LIVING) {
        let b = m.b;
        b.tick(m, cx);
        return false;
    }
    // LivingEntity.tick: arrows and stingers fall out in time.
    for (i, key) in [meta::LIVING_ENTITY_ARROW_COUNT, meta::LIVING_ENTITY_STINGER_COUNT].into_iter().enumerate() {
        let n = m.data.int(key);
        if n > 0 {
            let left = m.stuck_things[i].tick(n);
            m.data.set_int(key, left);
        }
    }

    // LivingEntity.tick
    super::consume::update_using_item(m, cx);
    true
}

/// `LivingEntity.tick` from the look at its equipment on.
pub fn lives(m: &mut Mob, cx: &mut Cx) {
    let is_mob = m.t.is_a(base::MOB);
    let b = m.b;
    if m.equipment_dirty {
        m.equipment_dirty = false;
        m.tracker.equipment = true;
        m.data.set_saddled(!m.equipment[super::slot::SADDLE].is_empty());
        combat::refresh_equipment(m);
        m.boots_at = None; // (the new ones look at the block it stands on, too)
        b.equipment_changed(m, cx);
    }
    super::sleep::tick(m, cx);
    if !b.living_ai_step(m, cx) {
        // Monster.aiStep
        if m.t.is_a(base::MONSTER) {
            b.update_no_action_time(m, cx);
        }
        b.pre_ai_step(m, cx);
        if is_mob {
            motion::ai_step(m, cx, server_ai_step);
        } else {
            motion::ai_step(m, cx, |_, _| {});
        }
        // Mob.aiStep
        if m.told_burning().unwrap_or_else(|| m.b.burns_in_daylight(m)) {
            motion::burn_in_daylight(m, cx);
        }
        if is_mob {
            super::pickup::look_for_loot(m, cx);
        }
        // AgeableMob.aiStep, Animal.aiStep
        if m.t.is_a(base::AGEABLEMOB) {
            animal::ageable_ai_step(m, cx);
            m.refit(cx.view);
            if m.t.is_a(base::ANIMAL) {
                animal::animal_ai_step(m, cx);
            }
        }
        b.ai_step(m, cx);
    }
    if is_mob {
        // (Only Bedrock clients are told whom a mob is after. On Mojang's server one that has
        // just come is after nobody yet: players are told of it before it looks around.)
        let target = m.target.filter(|_| m.alive() && m.age > 1).unwrap_or(0);
        m.data.set_target(target);
    }
    motion::turn(m);
    if super::sleep::sleeping(m) {
        m.pitch = 0.0;
    }
    if m.data.flag(meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING) {
        m.glided += 1;
    } else if m.glided != 0 {
        m.glided = 0;
    }
    if m.impulse.0 > 0 {
        m.impulse.0 -= 1;
    }

    // Mob.tick
    if is_mob && m.age % 5 == 0 {
        update_control_flags(m, cx);
    }
    m.ai.look.held = false;
    // `onAttributeUpdated`: nobody has more health than their most.
    if m.t.has(MobType::LIVING) && m.health > m.max_health() {
        m.set_health(m.max_health());
    }
    // (More absorption than fits only goes where something was done to how much fits.)
    if m.absorption > 0.0 && m.attrs.is_touched(super::types_gen::attr::MAX_ABSORPTION) {
        let most = m.attr(super::types_gen::attr::MAX_ABSORPTION) as f32;
        if m.absorption > most {
            super::combat::set_absorption(m, most);
        }
    }
    b.tick(m, cx);
    // `KineticWeapon.damageEntities` (vanilla: the first thing in the next tick).
    if m.using.is_some() && super::goals::spear::held_spear(m).is_some() {
        cx.push(Action::SpearCharge { id: m.id });
    }
}

/// The end of `LivingEntity.baseTick`: death, memories of attackers, effects.
fn living_base_tail(m: &mut Mob, cx: &mut Cx) {
    if m.health <= 0.0 || m.dead {
        let b = m.b;
        if !b.tick_death(m, cx) {
            combat::tick_death(m, cx);
        }
    }
    if m.last_hurt_by_player_time > 0 {
        m.last_hurt_by_player_time -= 1;
    } else if m.last_hurt_by_player.is_some() {
        m.last_hurt_by_player = None;
    }
    // What was read from data names them by UUID.
    if let Some((0, uuid)) = m.last_hurt_by_player
        && let Some(p) = cx.scene.player_by_uuid(uuid)
    {
        m.last_hurt_by_player = Some((p.id, uuid));
    }
    if m.last_hurt_by_mob.is_none()
        && let Some(uuid) = m.last_hurt_by_uuid
    {
        m.last_hurt_by_mob = cx.scene.by_uuid(uuid).map(|e| e.id);
        if m.last_hurt_by_mob.is_none() && m.age.wrapping_sub(m.last_hurt_by_mob_time) > 100 {
            m.last_hurt_by_uuid = None;
        }
    }
    if let Some(id) = m.last_hurt_mob {
        if !cx.scene.get(id).is_some_and(|e| e.alive()) {
            m.last_hurt_mob = None;
        }
    }
    if let Some(id) = m.last_hurt_by_mob {
        let found = cx.scene.get(id).map(|e| e.alive());
        if found.is_none() {
            // (Somewhere else, or gone: the mob's data keeps who it was for a while.)
            m.last_hurt_by_mob = None;
        } else if found == Some(false) || m.age.wrapping_sub(m.last_hurt_by_mob_time) > 100 {
            m.last_hurt_by_mob = None;
            if let Some(r) = m.rare_mut() {
                r.last_hurt_by_uuid = None;
            }
        }
    }
    combat::tick_effects(m, cx);
}

/// `Mob.playAmbientSound`.
pub fn play_ambient_sound(m: &mut Mob, cx: &mut Cx) {
    let b = m.b;
    if b.play_ambient(m, cx) {
        return;
    }
    if let Some(sound) = m.told_ambient() {
        return combat::own_sound(m, cx, sound);
    }
    let (j, mut b) = b.ambient_sound(m);
    if j.is_empty() && b.is_empty() {
        return;
    }
    // Bedrock's raiders are heard from further off during a raid.
    if b == "ambient" && super::kinds::raider::has_active_raid(m, cx) {
        b = "ambient.in.raid";
    }
    let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
    combat::mob_sound(m, cx, j, b, v, p);
}

/// `Mob.serverAiStep`: sensing, goals (every other tick unless they tick every tick),
/// navigation, type AI, then the move, look and jump controls.
pub fn server_ai_step(m: &mut Mob, cx: &mut Cx) {
    m.no_action_time += 1;
    m.ai.seen.clear();
    m.ai.unseen.clear();
    super::goals::check_target(m, cx);
    let full = (m.age as i64 + m.id as i64) % 2 == 0 || m.age <= 1;
    let mut targets = std::mem::take(&mut m.ai.targets);
    if full {
        targets.tick(m, cx)
    } else {
        targets.tick_running(m, cx, false)
    }
    m.ai.targets = targets;
    if m.duty.is_some() {
        super::duty::choose(m, cx);
    }
    if !(cx.ask_targets && super::errand::waits(m, cx)) {
        let mut goals = std::mem::take(&mut m.ai.goals);
        if full {
            goals.tick(m, cx)
        } else {
            goals.tick_running(m, cx, false)
        }
        m.ai.goals = goals;
    }
    if m.errand.is_some() {
        super::errand::tick(m, cx);
    }
    if m.duty.is_some() {
        super::duty::tick(m, cx);
    }

    if !m.b.frozen(m) {
        let mut nav = std::mem::take(&mut m.ai.nav);
        nav.tick(m, cx);
        m.ai.nav = nav;
    }

    if m.t.is_a(base::ANIMAL) {
        animal::animal_custom_ai(m);
    }
    let b = m.b;
    b.custom_ai(m, cx);
    if b.frozen(m) {
        m.jumping = false;
        return;
    }
    move_tick(m, cx);
    if !m.ai.look.held {
        look_tick(m, cx);
    }
    // JumpControl.tick
    if !b.jump_tick(m, cx) {
        m.jumping = m.ai.jump.jump;
        m.ai.jump.jump = false;
    }
}

/// `Mob.updateControlFlags`: a mob steered by another mob leaves moving and looking to it. A
/// ravager does not when a raider rides it (`Ravager.updateControlFlags`), and one that a plugin sent
/// somewhere or has at work does not wander off meanwhile.
fn update_control_flags(m: &mut Mob, cx: &Cx) {
    let raider = |id: i32| cx.scene.get(id).is_some_and(|e| super::kinds::animal::entity_in(e.ty, "raiders"));
    let no_controller = !m.controlled_by_mob || (m.ty == super::types_gen::id::RAVAGER && m.controller.is_some_and(raider));
    let not_in_boat = !m.in_boat;
    m.ai.goals.set_flag(flag::MOVE, no_controller && !super::errand::busy(m));
    m.ai.goals.set_flag(flag::JUMP, no_controller && not_in_boat);
    m.ai.goals.set_flag(flag::LOOK, no_controller && !super::duty::strikes(m));
}

/// `Mob.checkDespawn`.
pub fn check_despawn(m: &mut Mob, cx: &mut Cx) {
    if cx.difficulty == Difficulty::Peaceful && !m.t.has(MobType::PEACEFUL) {
        m.removed = true;
        return;
    }
    let persistent = m.persistent || m.b.requires_persistence(m);
    let Some(p) = cx.scene.players().filter(|p| !p.has(super::scene::Ent::SPECTATOR)).map(|p| p.dist_sqr(m.pos)).min_by(|a, b| a.total_cmp(b)) else {
        return;
    };
    let cat: Category = m.t.category;
    let far = cat.despawn_distance() as f64;
    if !persistent && p > far * far && m.b.remove_when_far_away(m, p) {
        m.removed = true;
    }
    let near = Category::NO_DESPAWN_DISTANCE as f64;
    if !persistent && m.no_action_time > 600 && m.rng.int(800) == 0 && p > near * near && m.b.remove_when_far_away(m, p) {
        m.removed = true;
    } else if p < near * near {
        m.no_action_time = 0;
    }
}
