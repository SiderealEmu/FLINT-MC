//! Camels and camel husks (vanilla `Camel`, `CamelAi`, `CamelHusk`).
//!
//! To vanilla a camel is a horse (`horse`) that is always tame: it takes a saddle and two
//! riders, never rears, and dashes ahead where a horse jumps. It thinks with a brain, not
//! with goals, and now and then sits down for a while. How long it has been sitting or
//! standing is the game time it last changed (`LastPoseTick`, negative while it sits), which
//! clients draw it by; while it sits or is getting up or down it does not move.
//!
//! Camel husks carry husks about in the desert at night. They go when nobody is near,
//! unless a player has clicked them.

use super::animal::{self, ItemTag, animal_interact};
use super::horse::{self, state, state_mut};
use super::tame::{can_heal_naturally, heal_naturally};
use super::{Behavior, Interact};
use crate::game::gameevent::GameEvent;
use crate::game::mob::brain::animal::{AnimalPanic, count_down, follow_temptation_to, food_temptations, random_look_around, swim};
use crate::game::mob::brain::tasks::{
    animal_make_love, baby_follow_adult, look_at_entity_sometimes_if, look_at_target_sink, move_to_target_sink, random_stroll, walk_to_look_target_if,
};
use crate::game::mob::brain::{self, Activity, Brain, Mem, Run, Status, do_nothing, run_one, run_one_if, sense, timed, trigger_if};
use crate::game::mob::data::{Value, pose};
use crate::game::mob::nav::{LookKind, MoveKind, Op, rotate_if_necessary, standard_look, standard_move};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::steer::Rider;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{Action, BlockView, Cx, DEG, Damage, Jockey, Mob, SpawnReason, combat, cos, gear, motion, ride, sin, slot, view};
use crate::game::physics::Aabb;
use crate::game::{DamageKind, ItemStack};
use crate::nbt::{Compound, Tag};

/// `DASH_COOLDOWN_TICKS`.
const DASH_COOLDOWN: i32 = 55;
/// `SITDOWN_DURATION_TICKS` and `STANDUP_DURATION_TICKS`.
const SIT_TICKS: i64 = 40;
const STAND_TICKS: i64 = 52;
/// `SITTING_HEIGHT_DIFFERENCE`: how much lower a sitting camel is.
const SIT_DROP: f32 = 1.43;

static CAMEL_FOOD: ItemTag = ItemTag::new("camel_food");
static HUSK_FOOD: ItemTag = ItemTag::new("camel_husk_food");

// ----- sitting and standing -----

/// `isCamelSitting` (or on its way down).
pub fn sitting(m: &Mob) -> bool {
    state(m).is_some_and(|s| s.pose_tick < 0)
}

/// `getPoseTime`: ticks since it last sat down or stood up.
pub fn pose_time(m: &Mob) -> i64 {
    state(m).map_or(0, |s| s.now - s.pose_tick.abs())
}

/// `isInPoseTransition`.
pub fn changing_pose(m: &Mob) -> bool {
    pose_time(m) < if sitting(m) { SIT_TICKS } else { STAND_TICKS }
}

/// `refuseToMove`.
pub fn refuses_to_move(m: &Mob) -> bool {
    sitting(m) || changing_pose(m)
}

/// `resetLastPoseChangeTick`.
fn set_pose_tick(m: &mut Mob, at: i64) {
    state_mut(m).pose_tick = at;
    m.data.set(meta::CAMEL_LAST_POSE_CHANGE_TICK, Value::Long(at));
}

/// `resetLastPoseChangeTickToFullStand`.
fn stood_long_ago(m: &mut Mob, now: i64) {
    set_pose_tick(m, (now - STAND_TICKS - 1).max(0));
}

fn acted(m: &Mob, cx: &mut Cx) {
    cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
}

/// Bedrock clients play the sounds of sitting, standing up and dashing themselves (BDS sends
/// none of them, only the one of being ready to dash again).
fn voice(m: &mut Mob, cx: &mut Cx, camel: &'static str, husk: &'static str) {
    let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
    combat::mob_sound(m, cx, if m.ty == ty::CAMEL { camel } else { husk }, "", v, p);
}

/// `sitDown`.
pub fn sit_down(m: &mut Mob, cx: &mut Cx) {
    if sitting(m) {
        return;
    }
    voice(m, cx, "entity.camel.sit", "entity.camel_husk.sit");
    m.set_pose(pose::SITTING);
    acted(m, cx);
    state_mut(m).now = cx.tick as i64;
    set_pose_tick(m, -(cx.tick as i64));
}

/// `standUp`.
pub fn stand_up(m: &mut Mob, cx: &mut Cx) {
    if !sitting(m) {
        return;
    }
    voice(m, cx, "entity.camel.stand", "entity.camel_husk.stand");
    m.set_pose(pose::STANDING);
    acted(m, cx);
    state_mut(m).now = cx.tick as i64;
    set_pose_tick(m, cx.tick as i64);
}

/// `standUpInstantly`: on its feet as if it had never sat.
pub fn stand_up_instantly(m: &mut Mob, cx: &mut Cx) {
    m.set_pose(pose::STANDING);
    acted(m, cx);
    stood_long_ago(m, cx.tick as i64);
}

/// `canCamelChangePose`: there is room for it the other way.
fn can_change_pose(m: &Mob, cx: &Cx) -> bool {
    let (w, h, _) = size(m.is_baby(), !sitting(m), m);
    let s = m.attr(attr::SCALE);
    let area = Aabb::at(m.pos, w as f64 * s, h as f64 * s).inflate(-1.0e-7, -1.0e-7, -1.0e-7);
    motion::colliders_at(m, cx.view, cx.scene, &area).is_empty()
}

/// The width, height and eye height of a camel (`getDefaultDimensions`).
fn size(baby: bool, sits: bool, m: &Mob) -> (f32, f32, f32) {
    match (baby, sits) {
        (true, true) => (0.95, 0.425, 0.41),
        (true, false) => (0.95, 1.4, 1.38),
        (false, true) => (m.t.width, m.t.height - SIT_DROP, 0.845),
        (false, false) => (m.t.width, m.t.height, m.t.eye),
    }
}

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + t * (b - a)
}

/// `getBodyAnchorAnimationYOffset`: how high its back is where a rider sits, front or rear,
/// as it sits down or gets up (hind legs first).
fn back_height(m: &Mob, front: bool, scale: f32) -> f64 {
    let base = m.height() - if m.is_baby() { 0.09375 } else { 0.375 };
    let drop = scale * SIT_DROP;
    let vertical = drop - scale * 0.2;
    let bottom = drop - vertical;
    let sits = sitting(m);
    if !changing_pose(m) {
        return if sits { base + bottom as f64 } else { base };
    }
    let (duration, half, flex) = match (sits, front) {
        (true, true) => (SIT_TICKS as f32, 28.0, 0.5),
        (true, false) => (SIT_TICKS as f32, 28.0, 0.1),
        (false, true) => (STAND_TICKS as f32, 24.0, 0.6),
        (false, false) => (STAND_TICKS as f32, 32.0, 0.35),
    };
    let t = (pose_time(m) as f32).clamp(0.0, duration);
    let first = t < half;
    let part = if first { t / half } else { (t - half) / (duration - half) };
    let flex = drop - flex * vertical;
    let y = match (sits, first) {
        (true, true) => lerp(part, drop, flex),
        (true, false) => lerp(part, flex, bottom),
        (false, true) => lerp(part, bottom - drop, bottom - flex),
        (false, false) => lerp(part, bottom - flex, 0.0),
    };
    base + y as f64
}

// ----- dashing -----

fn dashing(m: &Mob) -> bool {
    m.data.bool(meta::CAMEL_DASH)
}

/// `setDashing`; the change itself starts the cooldown when none runs
/// (`onSyncedDataUpdated`).
fn set_dashing(m: &mut Mob, on: bool) {
    if dashing(m) == on {
        return;
    }
    m.data.set_bool(meta::CAMEL_DASH, on);
    let s = state_mut(m);
    if s.dash_cooldown == 0 {
        s.dash_cooldown = DASH_COOLDOWN;
    }
}

// ----- the brain -----

/// `CamelAi.RandomSitting`: after twenty seconds one way, it may sit down or get up.
struct RandomSitting;

impl Run for RandomSitting {
    fn conds(&self) -> &[(Mem, Status)] {
        &[]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !m.in_water() && pose_time(m) >= 20 * 20 && m.leash.is_none() && m.on_ground && !m.has_controlling_passenger() && can_change_pose(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if sitting(m) {
            stand_up(m, cx);
        } else if !m.ai.mind.has(Mem::IsPanicking) {
            sit_down(m, cx);
        }
    }
}

fn make_brain(m: &mut Mob) {
    let free = |m: &Mob| !refuses_to_move(m);
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(food_temptations()).sensor(sense::Adult);
    b.activity(
        Activity::Core,
        0,
        vec![
            swim(0.8),
            AnimalPanic { can_start: |m, _| !horse::mob_controlled(m), on_start: stand_up_instantly, ..AnimalPanic::new(4.0) }.task(),
            look_at_target_sink(45, 90),
            move_to_target_sink(),
            count_down(Mem::TemptationCooldownTicks),
            count_down(Mem::GazeCooldownTicks),
        ],
    );
    b.activity(
        Activity::Idle,
        0,
        vec![
            look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player),
            animal_make_love(ty::CAMEL, 1.0, 2),
            run_one(vec![
                (follow_temptation_to(|_| 2.5, |m| if m.is_baby() { 2.5 } else { 3.5 }, false), 1),
                (trigger_if(free, baby_follow_adult((5, 16), 2.5)), 1),
            ]),
            random_look_around((150, 250), 30.0, 0.0, 0.0),
            run_one_if(
                &[(Mem::WalkTarget, Status::Absent)],
                vec![
                    (trigger_if(free, random_stroll(2.0)), 1),
                    (trigger_if(free, walk_to_look_target_if(|_| true, |_| 2.0, 3)), 1),
                    (timed(RandomSitting), 1),
                    (do_nothing(30, 60), 1),
                ],
            ),
        ],
    );
    b.install(m);
}

// ----- feeding -----

/// `fedFood` with `handleEating`: heals two, puts a grown one in love, makes a calf grow.
fn fed(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    let heals = can_heal_naturally(m);
    if heals {
        heal_naturally(m, 2.0);
    }
    let b = m.b;
    let loves = m.baby_age == 0 && b.can_fall_in_love(m);
    if loves {
        animal::set_in_love(m, cx, Some(player.uuid));
    }
    let grows = animal::can_age_up(m);
    if grows {
        animal::age_up(m, 10, false);
    }
    if !heals && !loves && !grows {
        return Interact::Pass;
    }
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
    combat::mob_sound(m, cx, if m.ty == ty::CAMEL { "entity.camel.eat" } else { "entity.camel_husk.eat" }, "eat", 1.0, pitch);
    cx.push(Action::GameEvent { event: GameEvent::Eat, pos: m.pos, by: Some(m.id), state: None });
    Interact::Consume(animal::use_item(item, player))
}

/// The end of `Husk.finalizeSpawn`: one husk in ten that has the room comes with an iron
/// spear on a camel husk, with a parched behind it.
pub fn bring_camel_husk(m: &mut Mob, cx: &mut Cx) {
    let t = crate::game::mob::types::get(ty::CAMEL_HUSK);
    let at = [m.pos[0].floor() + 0.5, m.pos[1].floor(), m.pos[2].floor() + 0.5];
    if view::has_collision(cx.view, &Aabb::at(at, t.width as f64, t.height as f64)) || m.rng.float() >= 0.1 {
        return;
    }
    if let Some(spear) = crate::data::items::item_id("iron_spear") {
        m.set_item(slot::MAINHAND, ItemStack::new(spear, 1));
    }
    let mut new = |kind: u16| {
        let mut n = Mob::new(kind, 0, m.pos, SpawnReason::Natural);
        let b = n.b;
        b.finalize_spawn(&mut n, cx, &mut Group::default());
        n
    };
    let camel = new(ty::CAMEL_HUSK);
    let mut parched = new(ty::PARCHED);
    (parched.yaw, parched.head_yaw, parched.body_yaw) = (m.yaw, m.yaw, m.yaw);
    m.jockey = Some(Jockey::Share(Box::new(camel), Box::new(parched)));
}

// ----- the type -----

pub struct Camel;
pub static CAMEL: Camel = Camel;

impl Behavior for Camel {
    fn can_be_a_baby(&self, m: &Mob) -> bool {
        m.ty != ty::CAMEL_HUSK
    }
    fn create(&self, m: &mut Mob) {
        state_mut(m);
        m.ai.mover.kind = MoveKind::Custom;
        m.ai.look.kind = LookKind::Custom;
        m.ai.nav.can_float = true;
        m.ai.nav.can_walk_over_fences = true;
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        state_mut(m).now = cx.tick as i64;
        stood_long_ago(m, cx.tick as i64);
        if !group.started {
            *group = Group::ageable(true, 0.2);
        }
        finalize_base(m, cx, group);
    }

    // ----- size -----

    /// (The sizes below are a calf's own; `getAgeScale` is only used for its seat.)
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        size(m.is_baby(), m.pose() == pose::SITTING, m)
    }

    // ----- riding -----

    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        self.seat_for(m, index, false)
    }
    fn seat_for(&self, m: &Mob, index: usize, animal: bool) -> [f64; 3] {
        let driver = index == 0;
        let scale = (m.scale() * if m.is_baby() { 0.6 } else { 1.0 }) as f32;
        let mut ahead = 0.5_f32;
        if m.passengers.len() > 1 {
            if !driver {
                ahead = -0.7;
            }
            if animal {
                ahead += 0.2;
            }
        }
        ride::rotate([0.0, back_height(m, driver, scale), (ahead * scale) as f64], m.yaw)
    }
    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.len() <= 2
    }
    fn player_controlled(&self, m: &Mob, _hands: [u16; 2]) -> bool {
        !m.equipment[slot::SADDLE].is_empty()
    }
    fn dismount_to(&self, m: &Mob, v: &dyn BlockView, _yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        Some(horse::dismount(m, v, width, poses))
    }
    fn ridden_input(&self, m: &Mob, r: &Rider) -> [f64; 3] {
        if refuses_to_move(m) { [0.0; 3] } else { horse::stick_input(r) }
    }
    fn ridden_rotation(&self, m: &Mob, r: &Rider) -> (f32, f32) {
        if refuses_to_move(m) { (m.yaw, m.pitch) } else { (r.ent.yaw, r.ent.pitch * 0.5) }
    }
    fn ridden_speed(&self, m: &mut Mob, r: &Rider) -> f32 {
        let bonus = if r.ent.has(Ent::SPRINTING) && self.jump_cooldown(m) == 0 { 0.1 } else { 0.0 };
        m.attr(attr::MOVEMENT_SPEED) as f32 + bonus
    }
    fn tick_ridden(&self, m: &mut Mob, cx: &mut Cx, r: &Rider, _input: [f64; 3]) {
        if r.input.server && m.on_ground {
            let amount = std::mem::take(&mut state_mut(m).pending);
            if amount > 0.0 {
                // executeRidersJump
                let ahead = 22.2222_f32 as f64 * amount as f64 * m.attr(attr::MOVEMENT_SPEED) * motion::block_speed_factor(m, cx.view) as f64;
                let up = (1.4285_f32 * amount * motion::jump_power_of(m, cx, 1.0)) as f64;
                m.vel[0] -= sin(m.yaw * DEG) as f64 * ahead;
                m.vel[1] += up;
                m.vel[2] += cos(m.yaw * DEG) as f64 * ahead;
                state_mut(m).dash_cooldown = DASH_COOLDOWN;
                set_dashing(m, true);
            }
        }
        let forward = if r.input.server { r.input.stick[1] > 0.0 } else { r.input.keys & key::UP != 0 && r.input.keys & key::DOWN == 0 };
        if forward && sitting(m) && !changing_pose(m) {
            stand_up(m, cx);
        }
    }
    fn can_ride_jump(&self, m: &Mob) -> bool {
        !refuses_to_move(m) && !m.equipment[slot::SADDLE].is_empty()
    }
    fn jump_cooldown(&self, m: &Mob) -> i32 {
        state(m).map_or(0, |s| s.dash_cooldown)
    }
    fn ride_jump(&self, m: &mut Mob, cx: &mut Cx, _scale: i32) {
        voice(m, cx, "entity.camel.dash", "entity.camel_husk.dash");
        acted(m, cx);
        set_dashing(m, true);
    }
    fn rider_jumps(&self, m: &mut Mob, scale: i32) {
        if self.can_ride_jump(m) && self.jump_cooldown(m) <= 0 && m.on_ground {
            state_mut(m).pending = horse::pending_scale(scale);
        }
    }

    // ----- movement -----

    fn pushable(&self, m: &Mob) -> bool {
        m.passengers.is_empty()
    }
    fn climbing(&self, _m: &Mob) -> Option<bool> {
        Some(false)
    }
    fn immobile(&self, m: &Mob) -> bool {
        (m.health <= 0.0 && !m.passengers.is_empty() && !m.equipment[slot::SADDLE].is_empty()) || horse::is_eating(m)
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        30
    }
    /// `CamelMoveControl`: it gets up to go somewhere, unless a lead drags it there.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.mover.op == Op::MoveTo && m.leash.is_none() && sitting(m) && !changing_pose(m) && can_change_pose(m, cx) {
            stand_up(m, cx);
        }
        standard_move(m, cx);
    }
    /// `CamelLookControl`: its head follows whoever steers it.
    fn look_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if !m.has_controlling_passenger() {
            standard_look(m, true);
        }
    }
    /// `CamelBodyRotationControl`.
    fn turns_body(&self, m: &Mob) -> bool {
        !refuses_to_move(m)
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        if !refuses_to_move(m) || !m.on_ground {
            return false;
        }
        (m.vel[0], m.vel[2]) = (0.0, 0.0);
        motion::travel_usual(m, cx, [0.0, input[1], 0.0]);
        true
    }
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) -> bool {
        horse::fall(m, cx, fd, modifier, kind);
        true
    }

    // ----- sounds -----

    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.8
    }
    fn ambient_sound_interval(&self, _m: &Mob) -> i32 {
        400
    }

    // ----- damage and gear -----

    fn absorb_hurt(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage, _amount: f32) -> bool {
        stand_up_instantly(m, cx);
        false
    }
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::SADDLE || (m.alive() && !m.is_baby())
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        m.ty == ty::CAMEL_HUSK
    }
    fn leash_pulled(&self, m: &mut Mob, cx: &mut Cx) {
        horse::set_eating(m, false);
        if sitting(m) && !changing_pose(m) && can_change_pose(m, cx) {
            stand_up(m, cx);
        }
    }

    // ----- ticking -----

    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        state_mut(m).now = cx.tick as i64;
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Idle]);
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        horse::ai_step(m, cx, true);
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        horse::tick(m);
        let cooldown = self.jump_cooldown(m);
        if dashing(m) && cooldown < 50 && (m.on_ground || m.in_liquid() || m.vehicle.is_some()) {
            set_dashing(m, false);
        }
        let s = state_mut(m);
        if s.dash_cooldown > 0 {
            s.dash_cooldown -= 1;
            if s.dash_cooldown == 0 {
                combat::mob_sound(m, cx, if m.ty == ty::CAMEL { "entity.camel.dash_ready" } else { "entity.camel_husk.dash_ready" }, "dash_ready", 1.0, 1.0);
            }
        }
        let waits = state_mut(m).dash_cooldown > 0;
        m.data.set_dash_wait(waits);
        if refuses_to_move(m) {
            // clampHeadRotationToBody
            m.head_yaw = rotate_if_necessary(m.head_yaw, m.body_yaw, 30.0);
        }
        if sitting(m) && m.in_water() {
            stand_up_instantly(m, cx);
        }
    }

    // ----- players and calves -----

    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if m.ty == ty::CAMEL_HUSK {
            m.persistent = true;
        }
        if player.has(Ent::CROUCHING) && !m.is_baby() {
            cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
            return Interact::Success;
        }
        if !item.is_empty() {
            let r = gear::equip_on_target(m, cx, item);
            if r != Interact::Pass {
                return r;
            }
            if self.is_food(m, item) {
                return fed(m, cx, player, item);
            }
        }
        if m.is_baby() {
            return animal_interact(m, cx, player, item);
        }
        if m.passengers.len() >= 2 {
            return Interact::Pass;
        }
        horse::take_rider(m, cx, player);
        Interact::Silent
    }
    fn is_food(&self, m: &Mob, item: &ItemStack) -> bool {
        if m.ty == ty::CAMEL { CAMEL_FOOD.has(item.id) } else { HUSK_FOOD.has(item.id) }
    }
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.ty == ty::CAMEL && m.in_love <= 0
    }
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        partner.id != m.id && m.ty == ty::CAMEL && matches!(partner.ty, ty::CAMEL | ty::CAMEL_HUSK) && horse::can_parent(m) && partner.has(Ent::CAN_PARENT)
    }
    fn offspring(&self, a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        (a.ty == ty::CAMEL).then(|| Mob::new(ty::CAMEL, 0, a.pos, SpawnReason::Breeding))
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        horse::save(m, c);
        c.insert("LastPoseTick", Tag::Long(state(m).map_or(0, |s| s.pose_tick)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        horse::load(m, c);
        let at = c.int("LastPoseTick").unwrap_or(0);
        if at < 0 {
            m.set_pose(pose::SITTING);
        }
        set_pose_tick(m, at);
    }
}
