//! Frostbites (vanilla `Frostbite`, `RangedZombie`): zombies of the snow. One in four holds an
//! ice ball and throws copies of it from up to 16 blocks away, still closing in; within 3
//! blocks (5 before it started throwing) it fights hand to hand instead, unless it can only
//! see its target and not reach it. What it hits freezes for three seconds. It walks through
//! powder snow unhindered, never freezes, and drowns into a plain zombie (see `zombie.rs`).

use crate::game::mob::scene::Kinds;
use super::super::blocks::PathType;
use super::super::goal::Goal;
use super::super::goals::basic::RandomStroll;
use super::super::goals::combat::{MeleeAttack, within_melee_range};
use super::super::goals::monster::RangedAttack;
use super::super::goals::nav;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::projectile as pj;
use super::super::types_gen::id as ty;
use super::super::{Action, Cx, Difficulty, Mob, Spawned, difficulty, slot};
use super::zombie::{Extra, baby_turtle_on_land, extra, iron_golem, villager};
use crate::goal_any;

/// `getMaxRangedAttackDistance`.
const MAX_RANGE: f32 = 16.0;

/// What a frostbite keeps besides the zombie state.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `isRanged`: throwing just now.
    pub ranged: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(extra(m), Extra::Frostbite(_)) {
        *extra(m) = Extra::Frostbite(State::default());
    }
    match extra(m) {
        Extra::Frostbite(s) => s,
        _ => unreachable!(),
    }
}

/// The constructor: powder snow costs nothing to path through or over.
pub fn create(m: &mut Mob) {
    st(m);
    m.ai.set_malus(PathType::PowderSnow, 0.0);
    m.ai.set_malus(PathType::OnTopOfPowderSnow, 0.0);
}

/// `getRangedAttackIntervalMin` and `Max`: 20 ticks times a factor.
fn intervals(d: Difficulty) -> (i32, i32) {
    match d {
        Difficulty::Peaceful | Difficulty::Normal => (20, 40),
        Difficulty::Easy => (60, 60),
        Difficulty::Hard => (15, 30),
    }
}

/// `addBehaviourGoals`.
pub fn goals(m: &mut Mob) {
    m.ai.goals.add(1, ThrowIceBalls(RangedAttack::new(1.0, 0, 0, MAX_RANGE).interval_by(intervals).keep_moving()));
    let mut melee = MeleeAttack::new(1.0, false).zombie_arms();
    melee.interval = 30;
    m.ai.goals.add(2, melee);
    m.ai.goals.add(3, RandomStroll::new(1.0));
    m.ai.targets.add(1, HurtByTarget::new().alert_others_except(|t| t == ty::ZOMBIFIED_PIGLIN));
    m.ai.targets.add(2, NearestAttackableTarget::players(true));
    m.ai.targets.add(3, NearestAttackableTarget::of(villager, false).only(Kinds::Is(super::super::types_gen::base::ABSTRACTVILLAGER)));
    m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
    m.ai.targets.add(5, NearestAttackableTarget::of(baby_turtle_on_land, true).only(Kinds::One(ty::TURTLE)).interval(10));
}

/// `populateDefaultEquipmentSlots`: one in four holds an ice ball, none wears armour.
pub fn populate_equipment(m: &mut Mob) {
    if m.rng.float() > 0.75 {
        difficulty::equip(m, slot::MAINHAND, "ice_ball");
    }
}

fn holds_ice_ball(m: &Mob) -> bool {
    let held = &m.equipment[slot::MAINHAND];
    !held.is_empty() && held.info().name == "ice_ball"
}

/// `RangedZombie.shouldDoRangedAttack`.
fn should_throw(m: &mut Mob, cx: &Cx) -> bool {
    if !holds_ice_ball(m) {
        return false;
    }
    let Some(t) = m.target.and_then(|id| cx.scene.get(id)).filter(|t| t.alive()).cloned() else { return false };
    let d2 = m.dist_sqr(t.pos);
    if d2 > (MAX_RANGE * MAX_RANGE) as f64 {
        return false;
    }
    if d2 >= if st(m).ranged { 9.0 } else { 25.0 } {
        return true;
    }
    if within_melee_range(m, &t) {
        return false;
    }
    // Close, but out of reach: only when the way there does not lead all the way.
    let path = match &m.ai.nav.path {
        Some(p) => Some((p.target, p.reached)),
        None => nav(m, |n, m| n.create_path_to_entity(m, cx, t.pos, 0)).map(|p| (p.target, p.reached)),
    };
    path.is_some_and(|(to, reached)| to == t.pos.map(|c| c.floor() as i32) && !reached)
}

/// `RangedZombieRangedAttackGoal`.
#[derive(Clone)]
struct ThrowIceBalls(RangedAttack);

impl Goal for ThrowIceBalls {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx) && should_throw(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx) && should_throw(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
        m.set_aggressive(true);
        st(m).ranged = true;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
        m.set_aggressive(false);
        st(m).ranged = false;
        m.data.set_ranged(false);
        m.data.set_attack_pose(0, false, 0);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.data.set_ranged(true);
        m.data.set_attack_pose(0, false, m.target.unwrap_or(0));
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `performRangedAttack`: a copy of its ice ball thrown at the target's lower third.
pub fn perform_ranged_attack(m: &mut Mob, cx: &mut Cx, target: i32) {
    let Some(t) = cx.scene.get(target).cloned() else { return };
    let item = if holds_ice_ball(m) { m.equipment[slot::MAINHAND].clone() } else { pj::default_item(ty::ICE_BALL) };
    let mut ball = pj::from_shooter(ty::ICE_BALL, &pj::Shooter::of_mob(m), item, None);
    let (xd, zd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
    let yd = t.pos[1] + (t.bb.max[1] - t.bb.min[1]) / 3.0 - ball.pos[1];
    let dist = (xd * xd + zd * zd).sqrt();
    // getTrajectoryCorrectionFactor: the gravity of thrown items, 0.03, times 4.
    let uncertainty = (14 - cx.difficulty as i32 * 4) as f32;
    pj::shoot(&mut ball, [xd, yd + dist * 0.12, zd], 1.6, uncertainty);
    cx.push(Action::Spawn(Spawned(Box::new(ball))));
    let pitch = 0.4 / (m.rng.float() * 0.4 + 0.8);
    cx.push(super::own_sound(m, "entity.frostbite.throw", "shoot", 1.0, pitch));
    cx.push(Action::Swing { id: m.id, offhand: false });
}
