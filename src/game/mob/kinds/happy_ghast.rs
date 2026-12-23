//! Happy ghasts and ghastlings (vanilla `HappyGhast`, `HappyGhastAi`).
//!
//! A grown one drifts about near blocks, comes to players with snowballs or harnesses, and
//! in a harness takes four riders; the first flies it where they look, up with the jump key.
//! It holds still, square to the grid and solid, while somebody stands on it (and half a
//! second longer), so that it can be boarded and built from. It takes four leads from boats
//! and the bigger mounts. It mends slowly by itself, faster in clouds, rain and snow.
//! Ghastlings have a brain instead of goals: they fly after players and grown animals.

use super::animal::{BlockTag, ItemTag, animal_interact};
use super::ghast::{RandomFloatAround, face_movement_direction, normalize};
use super::tame::heal_naturally;
use super::{Behavior, Interact, Kind};
use crate::data::blocks::{flag as block_flag, registry};
use crate::game::envattr::{Attr, Val};
use crate::game::fluid;
use crate::game::mob::brain::animal::{AnimalPanic, count_down, fly_spot, follow_temptation_to, food_temptations, random_flight, swim};
use crate::game::mob::brain::tasks::{baby_follow, look_at_target_sink, move_to_target_sink, walk_to_look_target_if};
use crate::game::mob::brain::{self, Activity, Brain, Mem, run_one, sense};
use crate::game::mob::goal::Goal;
use crate::game::mob::goals::animal::Tempt;
use crate::game::mob::goals::basic::Float;
use crate::game::mob::nav::{LookKind, MoveKind, NavKind, Op};
use crate::game::mob::scene::Ent;
use crate::game::mob::steer::Rider;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{Action, BlockView, Cx, DEG, Damage, Mob, Precipitation, cos, gear, motion, sin, slot, view, wrap_degrees};
use crate::game::physics::Aabb;
use crate::game::ItemStack;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// How long it holds still after the last player above it is gone (`MAX_STILL_TIMEOUT`).
const STILL_TICKS: i32 = 10;
/// `BABY_DIMENSIONS`: a ghastling's share of the grown size.
const BABY_SCALE: f32 = 0.2375;

static FOOD: ItemTag = ItemTag::new("happy_ghast_food");
static TEMPTS: ItemTag = ItemTag::new("happy_ghast_tempt_items");
static AVOIDS: BlockTag = BlockTag::new("happy_ghast_avoids");

/// What a happy ghast keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `GhastMoveControl.floatDuration`: ticks until the next push.
    float_duration: i32,
    /// `serverStillTimeout`: ticks it still holds still.
    pub still: i32,
    /// `leashHolderTime`: ticks since something last hung from it by four leads, down from 5.
    carrying: i32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::HappyGhast(_)) {
        m.kind = Kind::HappyGhast(State::default());
    }
    match &mut m.kind {
        Kind::HappyGhast(s) => s,
        _ => unreachable!(),
    }
}

/// `isOnStillTimeout`.
pub fn holds_still(m: &Mob) -> bool {
    matches!(m.kind, Kind::HappyGhast(s) if s.still > 0)
}

/// `setServerStillTimeout`.
pub fn set_still(m: &mut Mob, ticks: i32) {
    let was = std::mem::replace(&mut st(m).still, ticks);
    if was <= 0 && ticks > 0 {
        // Everyone who sees it hears exactly where it stopped.
        m.tracker.force = true;
        m.tracker.teleport_delay = i32::MAX - 1;
    }
    m.data.set_bool(meta::HAPPY_GHAST_STAYS_STILL, ticks > 0);
}

/// `notifyLeashHolder`: something hangs from it by four leads.
pub fn carries(m: &mut Mob) {
    st(m).carrying = 5;
}

fn harnessed(m: &Mob) -> bool {
    super::super::gear::wears(m, slot::BODY)
}

/// The box above a happy ghast where a player keeps it still (`scanPlayerAboveGhast`).
/// (A thousandth lower than vanilla's: Bedrock positions are eye heights in 32-bit floats.)
pub fn deck(m: &Mob) -> Aabb {
    let b = m.bb();
    let high = (b.max[1] - b.min[1]) / 2.0;
    Aabb { min: [b.min[0] - 1.0, b.max[1] - 1.0e-3, b.min[2] - 1.0], max: [b.max[0] + 1.0, b.max[1] + high, b.max[2] + 1.0] }
}

/// `AABB.contains`.
pub fn contains(b: &Aabb, p: [f64; 3]) -> bool {
    (0..3).all(|i| p[i] >= b.min[i] && p[i] < b.max[i])
}

/// `scanPlayerAboveGhast`: a player who does not ride a happy ghast is on or just over it.
fn player_above(m: &Mob, cx: &Cx) -> bool {
    let deck = deck(m);
    cx.scene.players().filter(|p| !p.has(Ent::SPECTATOR)).any(|p| {
        let root = cx.scene.root(p.id, p.vehicle);
        cx.scene.get(root).is_some_and(|r| r.ty != ty::HAPPY_GHAST && contains(&deck, r.pos))
    })
}

/// What changes when it gains or loses a rider, besides the sound (`addPassenger`,
/// `removePassenger`). `above`: a player stands on it.
pub fn riders_changed(m: &mut Mob, joined: bool, above: bool) {
    if !joined {
        set_still(m, STILL_TICKS);
        if m.passengers.is_empty() {
            m.home = None;
        }
    } else if !above {
        set_still(m, 0);
    } else if st(m).still > STILL_TICKS {
        set_still(m, STILL_TICKS);
    }
}

// ----- moving -----

/// `GhastMoveControl.canReach` for a careful one: nothing in the way of its box, no fluid it
/// is not in already, none of the blocks it avoids, and nothing at all within a block of
/// where it wants to be. The box is stepped along the way a block at a time.
fn can_reach(m: &Mob, cx: &Cx, travel: [f64; 3]) -> bool {
    let reg = registry();
    let block = |p: [i32; 3]| cx.view.block(p[0], p[1], p[2]);
    let cells = |b: &Aabb| {
        let lo = b.min.map(|v| v.floor() as i32);
        let hi = b.max.map(|v| v.floor() as i32);
        (lo, hi)
    };
    let start = m.bb();
    let moved = |d: [f64; 3]| Aabb { min: [0, 1, 2].map(|i| start.min[i] + d[i]), max: [0, 1, 2].map(|i| start.max[i] + d[i]) };
    let (lo, hi) = cells(&moved(travel).inflate(1.0, 1.0, 1.0));
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                let s = block([x, y, z]);
                if !reg.info(s).has(block_flag::AIR) && (AVOIDS.has(reg.block_index(s)) || !fluid::of(s).is_empty() || view::has_shape(s)) {
                    return false;
                }
            }
        }
    }
    let (wet, hot) = (m.in_water(), m.in_lava());
    let len = (travel[0] * travel[0] + travel[1] * travel[1] + travel[2] * travel[2]).sqrt();
    let step = normalize(travel);
    let mut before = cells(&start);
    for i in 1..=len.ceil() as i32 {
        let f = (i as f64).min(len);
        let b = moved(step.map(|s| s * f));
        if !motion::no_collision(m, cx, &b) {
            return false;
        }
        let (lo, hi) = cells(&b);
        let seen = std::mem::replace(&mut before, (lo, hi));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let p = [x, y, z];
                    // Only what the box newly comes to.
                    if (0..3).all(|i| p[i] >= seen.0[i] && p[i] <= seen.1[i]) {
                        continue;
                    }
                    let s = block(p);
                    if reg.info(s).has(block_flag::AIR) {
                        continue;
                    }
                    let f = fluid::of(s);
                    let blocked = !f.is_empty() && if f.kind == crate::data::behavior::LAVA { !hot } else { !wet };
                    if blocked || AVOIDS.has(reg.block_index(s)) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

// ----- the goals of a grown one -----

/// `HappyGhastFloatGoal`.
#[derive(Clone)]
struct FloatUp(Float);

impl Goal for FloatUp {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !m.is_baby() && !holds_still(m) && self.0.can_use(m, cx)
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `TemptGoal.ForNonPathfinders`: a harness or a snowball draws it to within seven blocks;
/// with a harness on, only a snowball.
#[derive(Clone)]
struct FlyAfterFood(Tempt);

impl Goal for FlyAfterFood {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.items = if harnessed(m) { |i| FOOD.has(i) } else { |i| TEMPTS.has(i) };
        !m.is_baby() && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx)
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
        m.ai.mover.set_wait();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.0.player.and_then(|id| cx.scene.get(id)) else { return };
        let (y_max, x_max) = (m.b.max_head_y_rot(m) as f32 + 20.0, m.b.max_head_x_rot(m) as f32);
        let eye = p.eye();
        m.ai.look.set_with(eye, y_max, x_max);
        if m.dist_sqr(p.pos) < 49.0 {
            m.ai.mover.set_wait();
        } else {
            let part = m.rng.double();
            let to = [0, 1, 2].map(|i| (eye[i] - m.pos[i]) * part + m.pos[i]);
            m.ai.mover.set_wanted(to, 1.0);
        }
    }
    goal_any!();
}

// ----- the brain of a ghastling -----

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(food_temptations()).sensor(sense::AdultOfAnyType).sensor(sense::Players);
    b.activity(
        Activity::Core,
        0,
        vec![
            swim(0.8),
            AnimalPanic { spot: fly_spot, ..AnimalPanic::new(2.0) }.task(),
            look_at_target_sink(45, 90),
            move_to_target_sink(),
            count_down(Mem::TemptationCooldownTicks),
        ],
    );
    b.activity(
        Activity::Idle,
        1,
        vec![
            follow_temptation_to(|_| 1.25, |_| 3.0, true),
            baby_follow((3, 16), 1.1, Mem::NearestVisiblePlayer, true),
            baby_follow((3, 16), 1.1, Mem::NearestVisibleAdult, true),
            run_one(vec![(random_flight(1.0), 1), (walk_to_look_target_if(|_| true, |_| 1.0, 3), 1)]),
        ],
    );
    b.activity_if(Activity::Panic, 0, vec![], &[(Mem::IsPanicking, brain::Status::Present)]);
    b.install(m);
}

/// `babyGhastSetup`, `adultGhastSetup`: how it moves and looks. Its goals and its brain
/// each only act at their age.
fn set_up(m: &mut Mob) {
    let baby = m.is_baby();
    m.ai.mover.kind = if baby { MoveKind::Flying { max_turn: 180, hovers: true } } else { MoveKind::Custom };
    m.ai.look.kind = if baby { LookKind::Standard } else { LookKind::Custom };
    m.ai.nav.stop();
    m.ai.nav.kind = HAPPY_GHAST.nav_kind(m);
    m.ai.nav.required_len = if baby { 48.0 } else { 16.0 };
    m.ai.nav.can_float = true;
    if baby {
        set_still(m, 0);
    }
}

// ----- the type -----

pub struct HappyGhast;
pub static HAPPY_GHAST: HappyGhast = HappyGhast;

impl Behavior for HappyGhast {
    fn create(&self, m: &mut Mob) {
        st(m);
        set_up(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(3, FloatUp(float));
        let mut tempt = Tempt::new(1.0, |i| TEMPTS.has(i), false);
        tempt.stop_distance = 7.0;
        m.ai.goals.add(4, FlyAfterFood(tempt));
        m.ai.goals.add(5, RandomFloatAround(16));
        make_brain(m);
    }
    fn age_boundary_reached(&self, m: &mut Mob) {
        set_up(m);
    }

    // ----- size and voice -----

    /// (The sizes below are a ghastling's own.)
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if m.is_baby() { (m.t.width * BABY_SCALE, m.t.height * BABY_SCALE, 0.46875) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn sound_source(&self, _m: &Mob) -> u8 {
        6
    }
    fn sound_volume(&self, m: &Mob) -> f32 {
        if m.is_baby() { 1.0 } else { 4.0 }
    }
    fn voice_pitch(&self, _m: &mut Mob) -> f32 {
        1.0
    }
    fn ambient_sound_interval(&self, m: &Mob) -> i32 {
        if m.passengers.is_empty() { 120 } else { 720 }
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (if m.is_baby() { "entity.ghastling.ambient" } else { "entity.happy_ghast.ambient" }, "ambient")
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (if m.is_baby() { "entity.ghastling.hurt" } else { "entity.happy_ghast.hurt" }, "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (if m.is_baby() { "entity.ghastling.death" } else { "entity.happy_ghast.death" }, "death")
    }

    // ----- moving -----

    fn nav_kind(&self, m: &Mob) -> NavKind {
        if m.is_baby() { NavKind::Fly } else { NavKind::Ground }
    }
    fn climbing(&self, _m: &Mob) -> Option<bool> {
        Some(false)
    }
    /// `checkFallDamage` does nothing.
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn can_breathe_underwater(&self, m: &Mob) -> bool {
        m.is_baby()
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let speed = m.attr(attr::FLYING_SPEED) as f32 * 5.0 / 3.0;
        motion::travel_flying(m, cx, input, speed, speed);
        true
    }
    /// `GhastMoveControl.tick`: nothing while it holds still, else a push towards the wanted
    /// point every two to six ticks.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if holds_still(m) {
            m.ai.mover.set_wait();
            m.ai.nav.stop();
            (m.xxa, m.yya, m.zza) = (0.0, 0.0, 0.0);
            m.set_speed(0.0);
            m.vel = [0.0; 3];
        }
        if m.ai.mover.op != Op::MoveTo {
            return;
        }
        let due = st(m).float_duration <= 0;
        st(m).float_duration -= 1;
        if !due {
            return;
        }
        st(m).float_duration += m.rng.int(5) + 2;
        let w = m.ai.mover.wanted;
        let travel = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
        if can_reach(m, cx, travel) {
            let push = m.attr(attr::FLYING_SPEED) * 5.0 / 3.0;
            let n = normalize(travel);
            m.vel = [0, 1, 2].map(|i| m.vel[i] + n[i] * push);
        } else {
            m.ai.mover.set_wait();
        }
    }
    /// `HappyGhastLookControl`: square to the grid while it holds still, else towards what it
    /// looks at or where it drifts.
    fn look_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if holds_still(m) {
            let mut off = m.yaw % 90.0;
            if off >= 45.0 {
                off -= 90.0;
            }
            if off < -45.0 {
                off += 90.0;
            }
            m.yaw -= off;
            m.head_yaw = m.yaw;
        } else if m.ai.look.cooldown > 0 {
            m.ai.look.cooldown -= 1;
            let w = m.ai.look.wanted;
            m.yaw = -(super::super::atan2(w[0] - m.pos[0], w[2] - m.pos[2]) as f32) * (180.0 / std::f32::consts::PI);
            (m.body_yaw, m.head_yaw) = (m.yaw, m.yaw);
        } else {
            face_movement_direction(m, cx);
        }
    }
    fn walk_target_value(&self, _m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        let air = |y: i32| registry().info(cx.view.block(p[0], y, p[2])).has(block_flag::AIR);
        if !air(p[1]) {
            0.0
        } else if air(p[1] - 1) && !air(p[1] - 2) {
            10.0
        } else {
            5.0
        }
    }
    fn leash_pulled(&self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mover.set_wait();
    }

    // ----- ticking -----

    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if m.is_baby() {
            brain::tick(m, cx);
            m.ai.mind.set_activity_to_first_valid(&[Activity::Panic, Activity::Idle]);
        }
        // checkRestriction: it stays about where it was left, 32 or (grown and bare) 64
        // blocks around.
        if m.leash.is_none() && m.passengers.is_empty() {
            let radius = if !m.is_baby() && !harnessed(m) { 64 } else { 32 };
            let at = m.block_pos();
            let near = |c: [i32; 3]| {
                let far = (radius + 16) as f64;
                (0..3).map(|i| ((c[i] - at[i]) as f64).powi(2)).sum::<f64>() < far * far
            };
            if !m.home.is_some_and(|(c, r)| near(c) && r == radius) {
                m.home = Some((at, radius));
            }
        }
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        m.tracker.precise = holds_still(m);
        // continuousHeal
        if m.alive() && m.health < m.max_health() {
            let quick = in_clouds(m, cx) || precipitation_at(cx, m.block_pos());
            if m.age % if quick { 20 } else { 600 } == 0 {
                heal_naturally(m, 1.0);
            }
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        let s = st(m);
        s.carrying = (s.carrying - 1).max(0);
        let carrying = s.carrying > 0;
        m.data.set_bool(meta::HAPPY_GHAST_IS_LEASH_HOLDER, carrying);
        let still = st(m).still;
        if still > 0 {
            // (Loaded with one: it waits three seconds for its players to come back too.)
            set_still(m, if m.age > 60 { still - 1 } else { still });
        }
        if player_above(m, cx) {
            set_still(m, STILL_TICKS);
        }
        if !m.passengers.is_empty() {
            // HappyGhastBodyRotationControl
            (m.head_yaw, m.body_yaw) = (m.yaw, m.yaw);
        }
        m.data.set_dressed(harnessed(m));
        // canBeCollidedWith
        m.solid = !m.is_baby() && m.alive() && holds_still(m);
    }

    // ----- riding -----

    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.len() < 4
    }
    fn player_controlled(&self, m: &Mob, _hands: [u16; 2]) -> bool {
        harnessed(m) && !holds_still(m)
    }
    fn dismount_to(&self, m: &Mob, _v: &dyn BlockView, _yaw: f32, _width: f64, _poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        Some(([m.pos[0], m.bb().max[1], m.pos[2]], None))
    }
    fn ridden_input(&self, m: &Mob, r: &Rider) -> [f64; 3] {
        let [side, ahead] = r.input.stick;
        let (mut forward, mut up) = (0.0_f32, 0.0_f32);
        if ahead != 0.0 {
            (forward, up) = (cos(r.ent.pitch * DEG), -sin(r.ent.pitch * DEG));
            if ahead < 0.0 {
                forward *= -0.5;
                up *= -0.5;
            }
        }
        if r.input.keys & key::JUMP != 0 {
            up += 0.5;
        }
        let k = 3.9_f32 as f64 * m.attr(attr::FLYING_SPEED);
        [side as f64 * k, up as f64 * k, forward as f64 * k]
    }
    fn ridden_rotation(&self, m: &Mob, r: &Rider) -> (f32, f32) {
        // (The server's own turning, for Bedrock riders, is as slow: `steer::travel_ridden`.)
        let yaw = if r.input.server { r.ent.yaw } else { m.yaw + wrap_degrees(r.ent.yaw - m.yaw) * 0.08 };
        (yaw, r.ent.pitch * 0.5)
    }

    // ----- players -----

    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::BODY || (m.alive() && !m.is_baby())
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn can_fall_in_love(&self, _m: &Mob) -> bool {
        false
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if !m.is_baby() {
            if !item.is_empty() {
                let r = gear::equip_on_target(m, cx, item);
                if r != Interact::Pass {
                    return r;
                }
            }
            if harnessed(m) && !player.has(Ent::CROUCHING) {
                cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
                return Interact::Success;
            }
        }
        animal_interact(m, cx, player, item)
    }
    fn offspring(&self, a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        Some(Mob::new(ty::HAPPY_GHAST, 0, a.pos, crate::game::mob::SpawnReason::Breeding))
    }

    // ----- saving -----

    fn save(&self, m: &Mob, c: &mut Compound) {
        let still = if let Kind::HappyGhast(s) = m.kind { s.still } else { 0 };
        c.insert("still_timeout", Tag::Int(still));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let still = c.int("still_timeout").unwrap_or(0) as i32;
        set_still(m, still);
    }
}

/// `Entity.isInClouds`: clouds one can see are four blocks thick.
fn in_clouds(m: &Mob, cx: &Cx) -> bool {
    if matches!(cx.env(Attr::CLOUD_COLOR, m.pos), Val::Argb([.., a]) if a == 0.0) {
        return false;
    }
    let bottom = cx.env(Attr::CLOUD_HEIGHT, m.pos).as_f32();
    m.pos[1] + m.height() >= bottom as f64 && m.pos[1] <= (bottom + 4.0) as f64
}

/// `Level.precipitationAt` is not NONE: rain or snow falls there.
fn precipitation_at(cx: &Cx, p: [i32; 3]) -> bool {
    cx.raining && cx.view.height(view::HM_MOTION_BLOCKING, p[0], p[2]) <= p[1] && cx.precipitation(p[0], p[1], p[2]) != Precipitation::None
}
