//! What the brains of animals have in common: following food, and running when hurt.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::sense::Sense;
use super::{Run, Task, timed};
use crate::game::ItemStack;
use crate::game::mob::goals::{Targeting, manhattan_find, nav_of, pos};
use crate::game::mob::types_gen::attr;
use crate::game::mob::{Cx, Mob, fluid, view};

use Status::{Absent, Present, Registered};

/// `TemptingSensor.forAnimal`: the nearest player who holds this mob's food.
pub struct Tempted;

impl Sense for Tempted {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::TemptingPlayer]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let cond = Targeting::non_combat().ignore_line_of_sight().range(m.attr(attr::TEMPT_RANGE));
        let mut best: Option<(f64, i32)> = None;
        for p in cx.scene.players() {
            let food = p.hands.iter().any(|&h| h != 0 && m.b.is_food(m, &ItemStack::new(h, 1)));
            if !food || !cond.test(m, cx, p) || p.vehicle == Some(m.id) {
                continue;
            }
            let d = p.dist_sqr(m.pos);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, p.id));
            }
        }
        m.ai.mind.set_opt(Mem::TemptingPlayer, best.map(|b| Val::Entity(b.1)));
    }
}

/// `FollowTemptation`.
struct FollowTemptation {
    speed: fn(&Mob) -> f32,
    close_enough: f64,
}

pub fn follow_temptation(speed: fn(&Mob) -> f32) -> Box<dyn Task> {
    timed(FollowTemptation { speed, close_enough: 2.5 })
}

impl Run for FollowTemptation {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::LookTarget, Registered),
            (Mem::WalkTarget, Registered),
            (Mem::TemptationCooldownTicks, Absent),
            (Mem::TemptingPlayer, Present),
            (Mem::BreedTarget, Absent),
            (Mem::IsPanicking, Absent),
        ]
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::TemptingPlayer) && !m.ai.mind.has(Mem::BreedTarget) && !m.ai.mind.has(Mem::IsPanicking)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = m.ai.mind.entity(Mem::TemptingPlayer).and_then(|id| cx.scene.get(id)) else { return };
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(p, true)));
        if m.dist_sqr(p.pos) < self.close_enough * self.close_enough {
            m.ai.mind.erase(Mem::WalkTarget);
        } else {
            let speed = (self.speed)(m);
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(p, false), speed, 2)));
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.set(Mem::TemptationCooldownTicks, Val::Int(100));
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
    }
}

/// `CountDownCooldownTicks`.
struct CountDown([(Mem, Status); 1]);

pub fn count_down(mem: Mem) -> Box<dyn Task> {
    timed(CountDown([(mem, Present)]))
}

impl Run for CountDown {
    fn conds(&self) -> &[(Mem, Status)] {
        &self.0
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.int(self.0[0].0).is_some_and(|t| t > 0)
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let left = m.ai.mind.int(self.0[0].0).unwrap_or(0);
        m.ai.mind.set(self.0[0].0, Val::Int(left - 1));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(self.0[0].0);
    }
}

/// `AnimalPanic`: hurt, it runs about for five seconds or so, to water when it burns.
struct AnimalPanic {
    speed: f32,
    /// Is what hurt it something this mob runs from?
    causes: fn(&Mob) -> bool,
    to: fn(&mut Mob, &Cx) -> Option<[f64; 3]>,
}

/// The mob's last damage is in `#panic_causes`.
pub fn panic_cause(m: &Mob) -> bool {
    m.last_damage.is_some_and(|d| d.kind.panic_cause())
}

/// The mob's last damage is in `#panic_environmental_causes`.
pub fn panic_environmental(m: &Mob) -> bool {
    m.last_damage.is_some_and(|d| d.kind.panic_environmental())
}

pub fn animal_panic(speed: f32) -> Box<dyn Task> {
    animal_panic_from(speed, panic_cause)
}

pub fn animal_panic_from(speed: f32, causes: fn(&Mob) -> bool) -> Box<dyn Task> {
    animal_panic_to(speed, causes, |m, cx| pos::land_pos(m, cx, 5, 4))
}

pub fn animal_panic_to(speed: f32, causes: fn(&Mob) -> bool, to: fn(&mut Mob, &Cx) -> Option<[f64; 3]>) -> Box<dyn Task> {
    timed(AnimalPanic { speed, causes, to })
}

/// `AnimalPanic.lookForWater`: a mob two blocks wide wants two by two blocks of it.
fn look_for_water(m: &Mob, cx: &Cx) -> Option<[i32; 3]> {
    let p = m.block_pos();
    if view::has_shape(cx.view.block(p[0], p[1], p[2])) {
        return None;
    }
    let water = |x: i32, y: i32, z: i32| fluid::of(cx.view.block(x, y, z)).is_water();
    let wide = m.width().ceil() == 2.0;
    manhattan_find(p, 5, 1, 5, 11, |[x, y, z]| water(x, y, z) && (!wide || water(x, y, z + 1) && water(x + 1, y, z) && water(x + 1, y, z + 1)))
}

impl Run for AnimalPanic {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsPanicking, Registered), (Mem::HurtBy, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 120)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::HurtBy) && (self.causes)(m) || m.ai.mind.has(Mem::IsPanicking)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.set(Mem::IsPanicking, Val::Bool(true));
        m.ai.mind.erase(Mem::WalkTarget);
        nav_of(m).stop();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !nav_of(m).done() {
            return;
        }
        let water = if m.on_fire() { look_for_water(m, cx) } else { None };
        let to = match water {
            Some(w) => Some([w[0] as f64 + 0.5, w[1] as f64, w[2] as f64 + 0.5]),
            None => (self.to)(m, cx),
        };
        if let Some(p) = to {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(p, self.speed, 0)));
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::IsPanicking);
    }
}
