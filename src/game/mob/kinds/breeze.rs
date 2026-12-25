//! Breezes (vanilla `Breeze`, `BreezeAi`): they leap around their target, slide past it and
//! shoot wind charges, and turn back what is shot at them (`Sim::hit_target_or_deflect`).
//!
//! A breeze fights in turns, kept apart by its memories: draw breath and leap to a spot
//! behind the target (`LongJump`), shoot (`Shoot`), and slide somewhere else when it can't
//! leap (`Slide`, which only picks the spot; the idle activity's `SlideSink` goes there).

use super::super::blocks::PathType;
use super::super::brain::animal::swim;
use super::super::brain::longjump::{jump_vector, push_off};
use super::super::brain::tasks::{self, MoveToTargetSink};
use super::super::brain::{self, Activity, Brain, Mem, Run, Status, Task, Val, WalkTarget, memory, sense, timed};
use super::super::data::pose;
use super::super::goals::pos;
use super::super::motion::view_vector;
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty};
use super::super::{Action, Cx, Damage, Difficulty, Mob, Spawned, combat, projectile as pj, spawn, view};
use super::{Behavior, Kind};
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::game::collide::Who;
use crate::game::{DamageKind, effect, fluid};
use Status::{Absent, Present, Registered};

pub struct Breeze;

pub static BREEZE: Breeze = Breeze;

/// Ticks of a leap's breath, of a shot's breath and what comes after it.
const INHALING: i64 = 10;
const SHOOT_DELAY: i64 = 15;
const SHOOT_RECOVER: i64 = 4;
const SHOOT_COOLDOWN: i64 = 10;
const SLIDE_SPEED: f32 = 0.6;
/// `ALLOWED_ANGLES` of a leap, in degrees.
const ANGLES: [i32; 5] = [40, 55, 60, 75, 80];

type V3 = [f64; 3];

fn dist_sqr(a: V3, b: V3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn target<'a>(m: &Mob, cx: &Cx<'a>) -> Option<&'a Ent> {
    m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id))
}

/// `playSound`: at volume 1 unless told otherwise.
fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str) {
    combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
}

/// `setDiscardFriction`: on while it leaps.
fn set_leaping(m: &mut Mob, on: bool) {
    m.kind = Kind::Breeze(on);
}

/// `Entity.lookAt(EYES, point)`: the whole mob faces a point at once.
fn face(m: &mut Mob, at: V3) {
    m.look_at_point(at, 360.0, 360.0);
    m.yaw = super::super::wrap_degrees(m.yaw);
    m.head_yaw = m.yaw;
    m.body_yaw = m.yaw;
}

/// `BreezeUtil.randomPointBehindTarget`: 4 to 8 blocks behind its back, give or take.
fn behind(m: &mut Mob, t: &Ent) -> V3 {
    let angle = t.head_yaw + 180.0 + m.rng.gaussian() as f32 * 90.0 / 2.0;
    let r = (4.0 + m.rng.float() * 4.0) as f64;
    let d = view_vector(0.0, angle);
    [t.pos[0] + d[0] * r, t.pos[1] + d[1] * r, t.pos[2] + d[2] * r]
}

/// `BreezeUtil.hasLineOfSight`: nothing solid between its feet and a spot.
fn clear_to(m: &Mob, cx: &Cx, to: V3) -> bool {
    let range = m.attr(attr::FOLLOW_RANGE).max(50.0);
    dist_sqr(m.pos, to) <= range * range && view::clip_for(cx.view, &Who::mob(m), m.pos, to, false).is_none()
}

/// `BreezeAttackEntitySensor`: the nearest thing it may attack.
#[derive(Clone)]
struct AttackSensor;

impl sense::Sense for AttackSensor {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestLivingEntities, Mem::NearestVisibleLivingEntities, Mem::NearestAttackable]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        sense::NearestLiving.sense(m, cx);
        let near = m.ai.mind.entities(Mem::NearestLivingEntities).to_vec();
        let found =
            near.into_iter().find(|&id| cx.scene.get(id).is_some_and(|e| !e.has(Ent::CREATIVE) && !e.has(Ent::SPECTATOR) && sense::attackable(m, cx, e)));
        m.ai.mind.set_opt(Mem::NearestAttackable, found.map(Val::Entity));
    }
}

/// `getHurtBy`.
fn hurt_by(m: &mut Mob, cx: &Cx) -> Option<i32> {
    let d = m.last_damage.as_ref().filter(|_| m.ai.mind.has(Mem::HurtBy))?;
    d.attacker.filter(|&a| cx.scene.get(a).is_some_and(|e| e.living()))
}

/// `SlideToTargetSink`: a short walk with a pose of its own; it shoots after it.
#[derive(Clone)]
struct SlideSink(MoveToTargetSink);

impl Run for SlideSink {
    fn conds(&self) -> &[(Mem, Status)] {
        self.0.conds()
    }
    fn duration(&self) -> (i32, i32) {
        self.0.duration()
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_start(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
        sound(m, cx, "entity.breeze.slide", "");
        m.set_pose(pose::SLIDING);
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
        m.set_pose(pose::STANDING);
        if m.ai.mind.has(Mem::AttackTarget) {
            m.ai.mind.set_for(Mem::BreezeShoot, Val::Unit, 60);
        }
    }
}

/// `Shoot`: a breath, a wind charge, a moment's rest.
#[derive(Clone)]
struct Shoot;

impl Run for Shoot {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::AttackTarget, Present),
            (Mem::BreezeShootCooldown, Absent),
            (Mem::BreezeShootCharging, Absent),
            (Mem::BreezeShootRecovering, Absent),
            (Mem::BreezeShoot, Present),
            (Mem::WalkTarget, Absent),
            (Mem::BreezeJumpTarget, Absent),
        ]
    }
    fn duration(&self) -> (i32, i32) {
        let t = (SHOOT_DELAY + 1 + SHOOT_RECOVER) as i32;
        (t, t)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.pose() != pose::STANDING {
            return false;
        }
        let Some(t) = target(m, cx) else { return false };
        let near = m.dist_sqr(t.pos) < 256.0;
        if !near {
            m.ai.mind.erase(Mem::BreezeShoot);
        }
        near
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::AttackTarget) && m.ai.mind.has(Mem::BreezeShoot)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.mind.has(Mem::AttackTarget) {
            m.set_pose(pose::SHOOTING);
        }
        m.ai.mind.set_for(Mem::BreezeShootCharging, Val::Unit, SHOOT_DELAY);
        sound(m, cx, "entity.breeze.inhale", "");
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.pose() == pose::SHOOTING {
            m.set_pose(pose::STANDING);
        }
        m.ai.mind.set_for(Mem::BreezeShootCooldown, Val::Unit, SHOOT_COOLDOWN);
        m.ai.mind.erase(Mem::BreezeShoot);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = target(m, cx) else { return };
        face(m, t.pos);
        if m.ai.mind.has(Mem::BreezeShootCharging) || m.ai.mind.has(Mem::BreezeShootRecovering) {
            return;
        }
        m.ai.mind.set_for(Mem::BreezeShootRecovering, Val::Unit, SHOOT_RECOVER);
        // `getFiringYPosition`.
        let from = [m.pos[0], m.pos[1] + (m.height() as f32 / 2.0) as f64 + 0.3_f32 as f64, m.pos[2]];
        let aim = (t.bb.max[1] - t.bb.min[1]) * if t.vehicle.is_some() { 0.8 } else { 0.3 };
        let d = [t.pos[0] - m.pos[0], t.pos[1] + aim - from[1], t.pos[2] - m.pos[2]];
        let level = match cx.difficulty {
            Difficulty::Peaceful => 0,
            Difficulty::Easy => 1,
            Difficulty::Normal => 2,
            Difficulty::Hard => 3,
        };
        let mut charge = pj::breeze_wind_charge(&pj::Shooter::of_mob(m), from);
        pj::shoot(&mut charge, d, 0.7, (5 - level * 4) as f32);
        cx.push(Action::Spawn(Spawned(Box::new(charge))));
        combat::mob_sound(m, cx, "entity.breeze.shoot", "shoot", 1.5, 1.0);
    }
}

/// `LongJump`.
#[derive(Clone)]
struct LongJump;

impl LongJump {
    /// `canRun`: on the ground (or in shallow water), with a spot to leap to.
    fn find_spot(m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.on_ground && !m.in_water() || m.floats() || m.in_lava() {
            return false;
        }
        if m.ai.mind.has(Mem::BreezeJumpTarget) {
            return true;
        }
        let Some(t) = target(m, cx) else { return false };
        let range = m.attr(attr::FOLLOW_RANGE);
        if m.dist_sqr(t.pos) >= range * range {
            m.ai.mind.erase(Mem::AttackTarget);
            return false;
        }
        if m.dist_sqr(t.pos).sqrt() as f32 - 4.0 <= 0.0 || !Self::room_above(m, cx) {
            return false;
        }
        let near = behind(m, t);
        let Some(p) = Self::surface(m, cx, near) else { return false };
        if spawn::dangerous(m.t, cx.view.block(p[0], p[1] - 1, p[2])) {
            return false;
        }
        let middle = p.map(|c| c as f64 + 0.5);
        if !clear_to(m, cx, middle) && !clear_to(m, cx, [middle[0], middle[1] + 4.0, middle[2]]) {
            return false;
        }
        m.ai.mind.set(Mem::BreezeJumpTarget, Val::Pos(p));
        true
    }

    /// `canJumpFromCurrentPosition`: not off honey, and four blocks of air or water above.
    fn room_above(m: &Mob, cx: &Cx) -> bool {
        let [x, y, z] = m.block_pos();
        let reg = registry();
        if reg.block_of(cx.view.block(x, y, z)).name == "honey_block" {
            return false;
        }
        (1..=4).all(|i| {
            let s = cx.view.block(x, y + i, z);
            reg.info(s).has(flag::AIR) || fluid::of(s).kind == behavior::WATER
        })
    }

    /// `snapToSurface`: over the ground up to 10 below, or else what is up to 10 above.
    fn surface(m: &Mob, cx: &Cx, at: V3) -> Option<[i32; 3]> {
        let who = Who::mob(m);
        let hit = |to: f64| view::clip_for(cx.view, &who, at, [at[0], at[1] + to, at[2]], false);
        let (p, _) = hit(-10.0).or_else(|| hit(10.0))?;
        let b = memory::block_of(p);
        Some([b[0], b[1] + 1, b[2]])
    }

    /// `calculateOptimalJumpVector`: the first angle, in any order, that gets it there.
    fn leap(m: &mut Mob, cx: &Cx, to: [i32; 3]) -> Option<V3> {
        let mut angles = ANGLES;
        for i in (1..angles.len()).rev() {
            let j = m.rng.int(i as i32 + 1) as usize;
            angles.swap(i, j);
        }
        let max = 0.058333334 * m.attr(attr::FOLLOW_RANGE) as f32;
        let to = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
        let mut v = angles.into_iter().find_map(|a| jump_vector(m, cx, to, max, a, None))?;
        if let Some(e) = m.effect(effect::JUMP_BOOST) {
            let len = dist_sqr(v, [0.0; 3]).sqrt();
            v[1] += v[1] / len * (0.1 * (e.amplifier as f32 + 1.0)) as f64;
        }
        Some(v)
    }
}

impl Run for LongJump {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::AttackTarget, Present),
            (Mem::BreezeJumpCooldown, Absent),
            (Mem::BreezeJumpInhaling, Registered),
            (Mem::BreezeJumpTarget, Registered),
            (Mem::BreezeShoot, Absent),
            (Mem::WalkTarget, Absent),
            (Mem::BreezeLeavingWater, Registered),
        ]
    }
    fn duration(&self) -> (i32, i32) {
        (200, 200)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::find_spot(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.pose() != pose::STANDING && !m.ai.mind.has(Mem::BreezeJumpCooldown)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.ai.mind.has(Mem::BreezeJumpInhaling) {
            m.ai.mind.set_for(Mem::BreezeJumpInhaling, Val::Unit, INHALING);
        }
        m.set_pose(pose::INHALING);
        // Bedrock clients play this one, the breath of a shot and the slide by themselves.
        // (`Level.playSound(null, breeze, ..)`)
        cx.push(Action::SoundFrom { id: m.id, java: "entity.breeze.charge", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 5, mob: None, except: None });
        if let Some(p) = m.ai.mind.pos(Mem::BreezeJumpTarget) {
            face(m, p.map(|c| c as f64 + 0.5));
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let wet = m.in_water();
        if !wet {
            m.ai.mind.erase(Mem::BreezeLeavingWater);
        }
        let now = m.pose();
        if now == pose::INHALING && !m.ai.mind.has(Mem::BreezeJumpInhaling) {
            let leap = m.ai.mind.pos(Mem::BreezeJumpTarget).and_then(|to| Self::leap(m, cx, to));
            let Some(v) = leap else {
                m.set_pose(pose::STANDING);
                return;
            };
            if wet {
                m.ai.mind.set(Mem::BreezeLeavingWater, Val::Unit);
            }
            sound(m, cx, "entity.breeze.jump", "jump");
            m.set_pose(pose::LONG_JUMPING);
            m.yaw = m.body_yaw;
            set_leaping(m, true);
            push_off(m, v);
        } else if now == pose::LONG_JUMPING && (m.on_ground || wet && !m.ai.mind.has(Mem::BreezeLeavingWater)) {
            sound(m, cx, "entity.breeze.land", "land");
            m.set_pose(pose::STANDING);
            set_leaping(m, false);
            let wait = if m.ai.mind.has(Mem::HurtBy) { 2 } else { 10 };
            m.ai.mind.set_for(Mem::BreezeJumpCooldown, Val::Unit, wait);
            m.ai.mind.set_for(Mem::BreezeShoot, Val::Unit, 100);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if matches!(m.pose(), pose::LONG_JUMPING | pose::INHALING) {
            m.set_pose(pose::STANDING);
        }
        m.ai.mind.erase(Mem::BreezeJumpTarget);
        m.ai.mind.erase(Mem::BreezeJumpInhaling);
        m.ai.mind.erase(Mem::BreezeLeavingWater);
    }
}

/// `ShootWhenStuck`: riding, wet or floating it can't leap or slide, so it shoots.
fn shoot_when_stuck() -> Box<dyn Task> {
    #[derive(Clone)]
    struct WhenStuck;
    impl Run for WhenStuck {
        fn conds(&self) -> &[(Mem, Status)] {
            &[
                (Mem::AttackTarget, Present),
                (Mem::BreezeJumpInhaling, Absent),
                (Mem::BreezeJumpTarget, Absent),
                (Mem::WalkTarget, Absent),
                (Mem::BreezeShoot, Absent),
            ]
        }
        fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
            m.vehicle.is_some() || m.in_water() || m.has_effect(effect::LEVITATION)
        }
        fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
            m.ai.mind.set_for(Mem::BreezeShoot, Val::Unit, 60);
        }
    }
    timed(WhenStuck)
}

/// `Slide`: pick a spot to slide to: away from a target that is too close, else behind it
/// or somewhere on the ring around it.
fn slide() -> Box<dyn Task> {
    #[derive(Clone)]
    struct Slide;
    impl Run for Slide {
        fn conds(&self) -> &[(Mem, Status)] {
            &[(Mem::AttackTarget, Present), (Mem::WalkTarget, Absent), (Mem::BreezeJumpCooldown, Absent), (Mem::BreezeShoot, Absent)]
        }
        fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
            m.on_ground && !m.in_water() && m.pose() == pose::STANDING
        }
        fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
            let Some(t) = target(m, cx) else { return };
            // `withinInnerCircleRange`.
            let c = m.block_pos().map(|c| c as f64 + 0.5);
            let flat = (t.pos[0] - c[0]).powi(2) + (t.pos[2] - c[2]).powi(2);
            let mut to = None;
            if flat < 16.0 && (t.pos[1] - c[1]).abs() < 10.0 {
                to = pos::default_away(m, cx, 5, 5, t.pos).filter(|&p| clear_to(m, cx, p) && dist_sqr(t.pos, p) > dist_sqr(t.pos, m.pos));
            }
            let to = to.unwrap_or_else(|| if m.rng.bool() { behind(m, t) } else { on_the_ring(m, t) });
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(to, SLIDE_SPEED, 1)));
        }
    }
    timed(Slide)
}

/// `randomPointInMiddleCircle`: on the way to the target, 4 to 8 blocks short of it.
fn on_the_ring(m: &mut Mob, t: &Ent) -> V3 {
    let d = [t.pos[0] - m.pos[0], t.pos[1] - m.pos[1], t.pos[2] - m.pos[2]];
    let len = dist_sqr(d, [0.0; 3]).sqrt();
    let r = len - (8.0 - 4.0 * m.rng.double());
    let k = if len < 1.0e-5_f32 as f64 { 0.0 } else { r / len };
    [m.pos[0] + d[0] * k, m.pos[1] + d[1] * k, m.pos[2] + d[2] * k]
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(sense::Players).sensor(AttackSensor);
    b.activity(Activity::Core, 0, vec![swim(0.8), tasks::look_at_target_sink(45, 90)]);
    b.activity(
        Activity::Idle,
        0,
        vec![
            tasks::start_attacking(|m, _| m.ai.mind.entity(Mem::NearestAttackable)),
            tasks::start_attacking(hurt_by),
            timed(SlideSink(MoveToTargetSink::new(20, 40))),
            brain::run_one(vec![(brain::do_nothing(20, 100), 1), (tasks::random_stroll(SLIDE_SPEED), 2)]),
        ],
    );
    b.activity_if(
        Activity::Fight,
        0,
        vec![tasks::stop_attacking_unless_attackable_lately(100), timed(Shoot), timed(LongJump), shoot_when_stuck(), slide()],
        &[(Mem::AttackTarget, Present), (Mem::WalkTarget, Absent)],
    );
    b.install(m);
    m.ai.mind.set_default_activity(Activity::Fight);
    m.ai.mind.use_default_activity();
}

impl Behavior for Breeze {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 10;
        m.ai.set_malus(PathType::OnTopOfDropDown, -1.0);
        m.ai.set_malus(PathType::Fire, -1.0);
        set_leaping(m, false);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
        brain::sync_target(m, cx);
    }
    /// `canAttack`.
    fn can_attack(&self, _m: &Mob, target: &Ent) -> bool {
        target.player || target.ty == ty::IRON_GOLEM
    }
    fn discard_friction(&self, m: &Mob) -> bool {
        matches!(m.kind, Kind::Breeze(true))
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        30
    }
    fn head_rot_speed(&self, _m: &Mob) -> i32 {
        25
    }
    /// `isInvulnerableTo`: breezes don't hurt each other.
    fn invulnerable_to(&self, _m: &Mob, cx: &Cx, d: &Damage) -> Option<bool> {
        d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|a| a.ty == ty::BREEZE).then_some(true)
    }
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fall_distance: f64, _modifier: f32, _kind: DamageKind) -> bool {
        if fall_distance > 3.0 {
            // Java hears the end of a long leap twice; Bedrock's own breezes land once.
            sound(m, cx, "entity.breeze.land", if m.pose() == pose::LONG_JUMPING { "" } else { "land" });
        }
        false
    }
    // (Bedrock's are not silent, so their clients play these two.)
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.breeze.hurt", "")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.breeze.death", "")
    }
    /// `playAmbientSound`: Java clients play it (and its whirling) by themselves; Bedrock's
    /// are told.
    fn play_ambient(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.target.is_none() || !m.on_ground {
            sound(m, cx, "", if m.on_ground { "ambient" } else { "ambient.in.air" });
        }
        true
    }
}
