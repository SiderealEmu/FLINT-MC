//! `SpearUseGoal`: zombies and zombified piglins with a spear in hand lower it ten blocks
//! from their target, run at it, turn off six or seven blocks behind it to come again, and
//! draw back nine to eleven blocks once the charge has worn off. What the lowered spear
//! does to what it meets is the simulation's part (sim/spear.rs).

use super::super::goal::{Goal, flag, reduced};
use super::super::{Cx, Mob, slot};
use super::{nav, nav_of, pos};
use crate::game::ItemStack;
use crate::game::sim::spear::{Kinetic, kinetic_of};
use crate::goal_any;

/// How near the spear is lowered, squared.
const APPROACH_SQR: f64 = 100.0;
/// How near the mob runs before it turns off, squared.
const IN_RANGE_SQR: f64 = 4.0;

/// What the spear in the mob's main hand does in a charge (None: it holds none).
pub fn held_spear(m: &Mob) -> Option<Kinetic> {
    kinetic(&m.equipment[slot::MAINHAND])
}

pub fn kinetic(item: &ItemStack) -> Option<Kinetic> {
    if item.is_empty() { None } else { kinetic_of(item.info().name) }
}

/// `chargeSpeedModifier` of what the mob rides (a camel husk 4, a zombie horse 1.4), and how
/// much farther a rider keeps away.
pub fn mount_factor(m: &Mob, cx: &Cx) -> (f64, f64) {
    if m.vehicle.is_none() {
        return (1.0, 0.0);
    }
    let root = cx.scene.root(m.id, m.vehicle);
    let speed = cx.scene.get(root).map_or(1.0, |v| match v.ty {
        super::super::types_gen::id::CAMEL_HUSK => 4.0,
        super::super::types_gen::id::ZOMBIE_HORSE => 1.4_f32 as f64,
        _ => 1.0,
    });
    (speed, 2.0)
}

/// Somewhere `min` to `max` blocks from the target, on the mob's side of it.
pub fn away(m: &mut Mob, cx: &Cx, min: f64, max: f64, target: [f64; 3]) -> Option<[f64; 3]> {
    pos::land_away_range(m, cx, min, max, 7, target)
}

#[derive(Default)]
struct State {
    /// `reducedTickDelay` ticks of the charge to go (None: not lowered yet; 0: over).
    engaged: Option<i32>,
    /// Drawing back since so many ticks.
    fleeing: Option<i32>,
    away: Option<[f64; 3]>,
    done: bool,
}

pub struct SpearUse {
    /// Speeds in a charge and between them.
    charging: f64,
    repositioning: f64,
    state: Option<State>,
}

impl SpearUse {
    pub fn new(charging: f64, repositioning: f64) -> SpearUse {
        SpearUse { charging, repositioning, state: None }
    }
}

fn able(m: &Mob, cx: &Cx) -> bool {
    m.target.is_some_and(|t| cx.scene.get(t).is_some()) && held_spear(m).is_some()
}

impl Goal for SpearUse {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        able(m, cx) && !m.is_using_item()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.state.as_ref().is_some_and(|s| !s.done) && able(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
        self.state = Some(State::default());
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        m.set_aggressive(false);
        self.state = None;
        m.stop_using_item();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(s) = &mut self.state else { return };
        let Some(t) = m.target.and_then(|t| cx.scene.get(t)).cloned() else { return };
        let d2 = m.dist_sqr(t.pos);
        let (mount, farther) = mount_factor(m, cx);
        m.look_at_entity(&t, 30.0, 30.0);
        m.ai.look.set_with(t.eye(), 30.0, 30.0);
        if s.engaged.is_none() {
            if d2 > APPROACH_SQR {
                let speed = mount * self.repositioning;
                nav(m, |n, m| n.move_to_entity(m, cx, t.pos, speed));
                return;
            }
            s.engaged = Some(held_spear(m).map_or(0, |k| reduced(k.charge_ticks())));
            m.start_using_item(slot::MAINHAND);
        }
        if let Some(left) = s.engaged.as_mut().filter(|n| **n > 0) {
            *left -= 1;
            if *left == 0 {
                m.stop_using_item();
                let d = d2.sqrt();
                s.away = away(m, cx, (9.0 + farther - d).max(0.0), (11.0 + farther - d).max(1.0), t.pos);
                s.fleeing = Some(1);
            }
        }
        if let Some(n) = &mut s.fleeing {
            *n += 1;
            if *n > reduced(100) {
                s.done = true;
                return;
            }
        }
        if let Some(to) = s.away {
            let speed = mount * self.repositioning;
            nav(m, |n, m| n.move_to(m, cx, to, speed));
            if nav_of(m).done() {
                if s.fleeing.is_some() {
                    s.done = true;
                } else {
                    s.away = None;
                }
            }
        } else {
            let speed = mount * self.charging;
            nav(m, |n, m| n.move_to_entity(m, cx, t.pos, speed));
            if d2 < IN_RANGE_SQR || nav_of(m).done() {
                let d = d2.sqrt();
                s.away = away(m, cx, 6.0 + farther - d, 7.0 + farther - d, t.pos);
            }
        }
    }
    goal_any!();
}
