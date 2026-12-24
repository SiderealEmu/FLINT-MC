//! Goal-based AI (vanilla `GoalSelector`, `WrappedGoal`, `Goal`) and the controls goals
//! steer (`Ai`).

use super::nav::{BodyRotation, JumpControl, LookControl, MoveControl, Navigation};
use super::{Cx, Mob};
use std::any::Any;

/// Which controls a goal takes over (vanilla `Goal.Flag`).
pub mod flag {
    pub const MOVE: u8 = 1;
    pub const LOOK: u8 = 2;
    pub const JUMP: u8 = 4;
    pub const TARGET: u8 = 8;
}

/// A vanilla goal. `can_use` and `can_continue` may update the goal's own state (most pick
/// a target there), as vanilla's do.
pub trait Goal: Send + Sync + Any + CopyGoal {
    fn flags(&self) -> u8 {
        0
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool;
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx)
    }
    fn interruptible(&self) -> bool {
        true
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    fn every_tick(&self) -> bool {
        false
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
}

/// A goal can be copied with all it remembers, for a mob that is thought ahead
/// (`sim/ahead.rs`). `#[derive(Clone)]` on the goal is all it takes.
pub trait CopyGoal {
    fn copied(&self) -> Box<dyn Goal>;
    /// The same into one that is there already: as a rule of the same type, so that nothing has
    /// to be allocated.
    fn copy_to(&self, to: &mut Box<dyn Goal>);
    fn any(&mut self) -> &mut dyn std::any::Any;
}

impl<G: Goal + Clone> CopyGoal for G {
    fn copied(&self) -> Box<dyn Goal> {
        Box::new(self.clone())
    }
    fn copy_to(&self, to: &mut Box<dyn Goal>) {
        match (**to).any().downcast_mut::<G>() {
            Some(to) => to.clone_from(self),
            None => *to = self.copied(),
        }
    }
    fn any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Clone for Box<dyn Goal> {
    fn clone(&self) -> Self {
        (**self).copied()
    }
    fn clone_from(&mut self, from: &Self) {
        (**from).copy_to(self);
    }
}

/// `Goal.adjustedTickDelay`: goals that do not tick every tick run every other tick.
pub fn adjusted(g: &dyn Goal, ticks: i32) -> i32 {
    if g.every_tick() { ticks } else { reduced(ticks) }
}

/// `Goal.reducedTickDelay`.
pub fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

/// Implements the `Any` plumbing of `Goal` for a type.
#[macro_export]
macro_rules! goal_any {
    () => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}

struct Wrapped {
    prio: i32,
    running: bool,
    goal: Box<dyn Goal>,
}

crate::clone_fields!(Wrapped {
    prio, running, goal,
});

/// Goals by priority and the controls each running one holds.
#[derive(Default)]
pub struct GoalSelector {
    goals: Vec<Wrapped>,
    /// Index of the goal holding each flag (bit index), if any.
    locked: [Option<u16>; 4],
    disabled: u8,
}

crate::clone_fields!(GoalSelector {
    goals, locked, disabled,
});

impl GoalSelector {
    pub fn add(&mut self, prio: i32, goal: impl Goal) {
        self.goals.push(Wrapped { prio, running: false, goal: Box::new(goal) });
    }

    pub fn add_boxed(&mut self, prio: i32, goal: Box<dyn Goal>) {
        self.goals.push(Wrapped { prio, running: false, goal });
    }

    pub fn is_empty(&self) -> bool {
        self.goals.is_empty()
    }

    /// Every goal: its priority, whether it runs and its type.
    pub fn list(&self) -> impl Iterator<Item = (i32, bool, &'static str)> + '_ {
        self.goals.iter().map(|w| (w.prio, w.running, w.goal.name()))
    }

    /// Remove goals of a type (stopping them if running).
    pub fn remove<G: Goal>(&mut self, m: &mut Mob, cx: &mut Cx) {
        for w in &mut self.goals {
            if w.running && w.goal.as_any().is::<G>() {
                w.goal.stop(m, cx);
                w.running = false;
            }
        }
        self.goals.retain(|w| !w.goal.as_any().is::<G>());
        self.relock();
    }

    /// Remove goals of a type without running their `stop` (setting AI up).
    pub fn remove_quiet<G: Goal>(&mut self) {
        self.goals.retain(|w| !w.goal.as_any().is::<G>());
        self.relock();
    }

    fn relock(&mut self) {
        for f in 0..4 {
            self.locked[f] = None;
        }
        for (i, w) in self.goals.iter().enumerate() {
            if w.running {
                for f in 0..4 {
                    if w.goal.flags() & (1 << f) != 0 {
                        self.locked[f] = Some(i as u16);
                    }
                }
            }
        }
    }

    pub fn get<G: Goal>(&self) -> Option<&G> {
        self.goals.iter().find_map(|w| w.goal.as_any().downcast_ref::<G>())
    }
    pub fn get_mut<G: Goal>(&mut self) -> Option<&mut G> {
        self.goals.iter_mut().find_map(|w| w.goal.as_any_mut().downcast_mut::<G>())
    }
    pub fn running<G: Goal>(&self) -> bool {
        self.goals.iter().any(|w| w.running && w.goal.as_any().is::<G>())
    }
    /// The goals that are running, for the messages of tests.
    #[cfg(test)]
    pub fn running_names(&self) -> Vec<&'static str> {
        self.goals.iter().filter(|w| w.running).map(|w| w.goal.name().rsplit("::").next().unwrap()).collect()
    }
    /// Whether any goal is running.
    pub fn any_running(&self) -> bool {
        self.goals.iter().any(|w| w.running)
    }

    pub fn set_flag(&mut self, flag: u8, enabled: bool) {
        if enabled { self.disabled &= !flag } else { self.disabled |= flag }
    }

    fn replaceable(&self, i: usize) -> bool {
        let g = &self.goals[i];
        let flags = g.goal.flags();
        (0..4).all(|f| {
            if flags & (1 << f) == 0 {
                return true;
            }
            match self.locked[f] {
                None => true,
                Some(j) => {
                    let o = &self.goals[j as usize];
                    o.goal.interruptible() && g.prio < o.prio
                }
            }
        })
    }

    pub fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        for i in 0..self.goals.len() {
            let w = &mut self.goals[i];
            if w.running && (w.goal.flags() & self.disabled != 0 || !w.goal.can_continue(m, cx)) {
                w.goal.stop(m, cx);
                w.running = false;
            }
        }
        for f in 0..4 {
            if let Some(j) = self.locked[f] {
                if !self.goals[j as usize].running {
                    self.locked[f] = None;
                }
            }
        }
        for i in 0..self.goals.len() {
            if self.goals[i].running || self.goals[i].goal.flags() & self.disabled != 0 || !self.replaceable(i) {
                continue;
            }
            if !self.goals[i].goal.can_use(m, cx) {
                continue;
            }
            let flags = self.goals[i].goal.flags();
            for f in 0..4 {
                if flags & (1 << f) != 0 {
                    if let Some(j) = self.locked[f] {
                        let o = &mut self.goals[j as usize];
                        if o.running {
                            o.goal.stop(m, cx);
                            o.running = false;
                        }
                    }
                    self.locked[f] = Some(i as u16);
                }
            }
            self.goals[i].running = true;
            self.goals[i].goal.start(m, cx);
        }
        self.tick_running(m, cx, true);
    }

    pub fn tick_running(&mut self, m: &mut Mob, cx: &mut Cx, all: bool) {
        for w in &mut self.goals {
            if w.running && (all || w.goal.every_tick()) {
                w.goal.tick(m, cx);
            }
        }
    }

    /// Stop every running goal (the mob died or its AI was switched off).
    pub fn stop_all(&mut self, m: &mut Mob, cx: &mut Cx) {
        for w in &mut self.goals {
            if w.running {
                w.goal.stop(m, cx);
                w.running = false;
            }
        }
        self.locked = [None; 4];
    }
}

/// A mob's brain: its goals and the controls they steer.
#[derive(Default)]
pub struct Ai {
    pub goals: GoalSelector,
    pub targets: GoalSelector,
    pub nav: Navigation,
    pub mover: MoveControl,
    pub look: LookControl,
    pub jump: JumpControl,
    pub body: BodyRotation,
    /// Per-mob overrides of path type costs (vanilla `setPathfindingMalus`).
    pub malus: Vec<(super::blocks::PathType, f32)>,
    /// Entities this mob can or cannot see this tick (vanilla `Sensing`).
    pub seen: Vec<i32>,
    pub unseen: Vec<i32>,
    /// Brain AI (see `brain`): what the mob remembers, and its sensors and behaviours.
    pub mind: super::brain::Mind,
    pub brain: Option<Box<super::brain::Brain>>,
}

crate::clone_fields!(Ai {
    goals, targets, nav, mover, look, jump, body, malus, seen, unseen, mind, brain,
});

impl Ai {
    /// Whether another mob of the kind has the same goals (they depend on its saved data).
    pub fn same_goals(&self, o: &Ai) -> bool {
        let of = |s: &GoalSelector| s.goals.iter().map(|g| (g.prio, (*g.goal).type_id())).collect::<Vec<_>>();
        of(&self.goals) == of(&o.goals) && of(&self.targets) == of(&o.targets)
    }

    pub fn malus(&self, t: super::blocks::PathType) -> f32 {
        if self.nav.waded && t == super::blocks::PathType::Water {
            return 0.0;
        }
        self.malus.iter().find(|(p, _)| *p == t).map_or(t.malus(), |(_, v)| *v)
    }
    pub fn set_malus(&mut self, t: super::blocks::PathType, v: f32) {
        if let Some(e) = self.malus.iter_mut().find(|(p, _)| *p == t) {
            e.1 = v;
        } else {
            self.malus.push((t, v));
        }
    }
}
