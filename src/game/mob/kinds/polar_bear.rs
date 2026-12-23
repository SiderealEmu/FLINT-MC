//! `PolarBear`: leaves players alone until they come near a cub or hit it, rears up before it
//! strikes, and hunts foxes.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, flag};
use super::super::goals::animal::FollowParent;
use super::super::goals::basic::{Float, LookAtPlayer, Panic, PanicCause, RandomLookAround, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, ResetUniversalAnger};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{id as ty, meta};
use super::super::{Cx, Mob, combat};
use super::animal::{ageable_interact, baby_dims};
use super::{Behavior, Interact, Kind, tame};
use crate::game::ItemStack;
use crate::goal_any;

pub struct PolarBear;
pub static POLAR_BEAR: PolarBear = PolarBear;

fn standing(m: &mut Mob, on: bool) {
    m.data.set_bool(meta::POLAR_BEAR_STANDING, on);
}

/// `warningSoundTicks`.
fn warning_ticks(m: &mut Mob) -> &mut i32 {
    if !matches!(m.kind, Kind::PolarBear { .. }) {
        m.kind = Kind::PolarBear { warning_ticks: 0 };
    }
    match &mut m.kind {
        Kind::PolarBear { warning_ticks } => warning_ticks,
        _ => unreachable!(),
    }
}

fn angry_at(m: &Mob, cx: &Cx, e: &Ent) -> bool {
    tame::is_angry_at(m, cx, e)
}
fn fox(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::FOX && !e.player
}
fn grown(m: &Mob, _cx: &Cx, _e: &Ent) -> bool {
    !m.is_baby()
}

/// `PolarBearMeleeAttackGoal.checkAndPerformAttack`: it rears up with a roar half a second
/// before it strikes at someone in reach.
fn strike(g: &mut MeleeAttack, m: &mut Mob, cx: &mut Cx, t: &Ent) {
    let near = t.bb.max[0] - t.bb.min[0] + 3.0;
    if g.can_perform(m, cx, t) {
        g.reset_cooldown();
        let b = m.b;
        b.do_hurt_target(m, cx, t.id);
        standing(m, false);
    } else if m.dist_sqr(t.pos) < near * near {
        if g.ticks_until_next() <= 0 {
            standing(m, false);
            g.reset_cooldown();
        }
        if g.ticks_until_next() <= 10 {
            standing(m, true);
            // playWarningSound
            if *warning_ticks(m) <= 0 {
                combat::make_sound(m, cx, "entity.polar_bear.warning", "mob.warning");
                *warning_ticks(m) = 40;
            }
        }
    } else {
        g.reset_cooldown();
        standing(m, false);
    }
}

impl Behavior for PolarBear {
    fn create(&self, m: &mut Mob) {
        warning_ticks(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, MeleeAttack::new(1.25, true).perform(strike).on_stop(|m| standing(m, false)));
        m.ai.goals.add(1, Panic::new(2.0).cause_of(|m| if m.is_baby() { PanicCause::Any } else { PanicCause::Environmental }));
        m.ai.goals.add(4, FollowParent::new(1.25));
        m.ai.goals.add(5, RandomStroll::new(1.0));
        m.ai.goals.add(6, LookAtPlayer::players(6.0));
        m.ai.goals.add(7, RandomLookAround::new());
        m.ai.targets.add(1, BearHurtBy(HurtByTarget::new().alert_only(|o| !o.has(Ent::BABY))));
        let mut near_cub = NearestAttackableTarget::players(true).interval(20).must_reach();
        near_cub.base.range_scale = 0.5;
        m.ai.targets.add(2, DefendCub(near_cub));
        m.ai.targets.add(3, NearestAttackableTarget::players(true).selector(angry_at));
        m.ai.targets.add(4, NearestAttackableTarget::of(fox, true).only(Kinds::One(ty::FOX)).must_reach().selector(grown));
        m.ai.targets.add(5, ResetUniversalAnger::new(false));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !group.started {
            *group = Group::ageable(true, 1.0);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.7, 0.7, 0.34375))
    }
    fn water_slow_down(&self, _m: &Mob) -> f32 {
        0.98
    }
    /// 20 to 39 seconds.
    fn anger_time(&self, _m: &Mob) -> (i32, i32) {
        (400, 780)
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        let w = warning_ticks(m);
        if *w > 0 {
            *w -= 1;
        }
        tame::update_anger(m, cx, true);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.is_baby() { ("entity.polar_bear.ambient_baby", "ambient.baby") } else { ("entity.polar_bear.ambient", "ambient") }
    }
    /// Nothing feeds it; a golden dandelion keeps a cub small.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        ageable_interact(m, cx, player, item)
    }
}

/// `PolarBearHurtByTargetGoal`: a cub does not hit back, it calls the grown bears.
#[derive(Clone)]
struct BearHurtBy(HurtByTarget);

impl Goal for BearHurtBy {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
        if m.is_baby() {
            self.0.alert(m, cx);
            self.0.stop(m, cx);
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `PolarBearAttackPlayersGoal`: goes for a player close by when a cub is around.
#[derive(Clone)]
struct DefendCub(NearestAttackableTarget);

impl Goal for DefendCub {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.is_baby() || !self.0.can_use(m, cx) {
            return false;
        }
        let area = m.bb().inflate(8.0, 4.0, 8.0);
        cx.scene.near_of(&area, Kinds::One(ty::POLAR_BEAR)).any(|e| e.ty == ty::POLAR_BEAR && !e.player && e.has(Ent::BABY) && e.bb.intersects(&area))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}
