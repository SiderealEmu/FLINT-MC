//! What zombies do in a village and to turtle eggs: `MoveThroughVillageGoal` and
//! `Zombie.ZombieAttackTurtleEggGoal` (a `RemoveBlockGoal`).

use super::super::brain::tasks::closer_to_center;
use super::super::goal::{Goal, flag, reduced};
use super::super::path::Path;
use super::super::poi::Occupancy;
use super::super::{Action, Cx, Mob};
use super::block::MoveToBlock;
use super::{nav, nav_of, pos};
use crate::data::blocks::{flag as bflag, registry};
use crate::goal_any;

/// `MoveThroughVillageGoal`, at night only: near a village, walk from one claimed job
/// block, bed or bell to the next, stopping at doors on the way.
pub struct MoveThroughVillage {
    speed: f64,
    distance: f64,
    /// `canDealWithDoors`.
    doors: fn(&Mob) -> bool,
    path: Option<Path>,
    poi: [i32; 3],
    visited: Vec<[i32; 3]>,
}

crate::clone_fields!(MoveThroughVillage {
    speed, distance, doors, path, poi, visited,
});

impl MoveThroughVillage {
    pub fn new(speed: f64, distance: f64, doors: fn(&Mob) -> bool) -> MoveThroughVillage {
        MoveThroughVillage { speed, distance, doors, path: None, poi: [0; 3], visited: Vec::new() }
    }

    /// The first claimed village block within 10 of `p` it has not been to.
    fn next_poi(&self, cx: &Cx, p: [i32; 3]) -> Option<[i32; 3]> {
        cx.poi.in_range(|k| k.is_village(), p, 10, Occupancy::IsOccupied).map(|r| r.pos).find(|q| !self.visited.contains(q))
    }

    /// `createPath` planned with `canDealWithDoors`; the navigation may open doors from
    /// then on, whatever it could before (vanilla sets it to true, not back).
    fn plan(&self, m: &mut Mob, cx: &Cx, to: [i32; 3]) -> Option<Path> {
        nav_of(m).can_open_doors = (self.doors)(m);
        let path = nav(m, |n, m| n.create_path(m, cx, to, 0));
        nav_of(m).can_open_doors = true;
        path
    }
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    p.map(|v| v.floor() as i32)
}

impl Goal for MoveThroughVillage {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.visited.len() > 15 {
            self.visited.remove(0);
        }
        let at = m.block_pos();
        if cx.is_bright_outside() || !cx.poi.is_close_to_village(at, 6) {
            return false;
        }
        let near = |_: &Mob, cx: &Cx, p: [i32; 3]| {
            let found = if cx.poi.is_village(p) { self.next_poi(cx, p) } else { None };
            found.map_or(f64::NEG_INFINITY, |q| -(0..3).map(|i| ((q[i] - at[i]) as f64).powi(2)).sum::<f64>())
        };
        let Some(land) = pos::land_pos_weighted(m, cx, 15, 7, near) else { return false };
        let Some(poi) = self.next_poi(cx, block_of(land)) else { return false };
        self.poi = poi;
        self.path = self.plan(m, cx, poi);
        if self.path.is_none() {
            let to = [poi[0] as f64 + 0.5, poi[1] as f64, poi[2] as f64 + 0.5];
            let Some(step) = pos::default_towards(m, cx, 10, 7, to, std::f32::consts::FRAC_PI_2 as f64) else { return false };
            self.path = self.plan(m, cx, block_of(step));
        }
        // The path ends at the first door on it.
        let door = self.path.as_ref().and_then(|p| p.nodes.iter().find(|n| super::super::brain::tasks::mob_door_at(cx, [n.x, n.y + 1, n.z]).is_some()));
        if let Some(n) = door {
            let to = [n.x, n.y, n.z];
            self.path = nav(m, |n, m| n.create_path(m, cx, to, 0));
        }
        self.path.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done() && !closer_to_center(self.poi, m.pos, m.width() + self.distance)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (path, speed) = (self.path.take(), self.speed);
        nav(m, |n, m| n.move_along(m, cx, path, speed));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if nav_of(m).done() || closer_to_center(self.poi, m.pos, self.distance) {
            self.visited.push(self.poi);
        }
    }
    goal_any!();
}

fn is_egg(state: u16) -> bool {
    registry().block_of(state).name == "turtle_egg"
}

/// `RemoveBlockGoal.isValidTarget`: turtle eggs with two blocks of air above.
fn egg_target(_m: &Mob, cx: &Cx, [x, y, z]: [i32; 3]) -> bool {
    let air = |y: i32| registry().info(cx.view.block(x, y, z)).has(bflag::AIR);
    is_egg(cx.view.block(x, y, z)) && air(y + 1) && air(y + 2)
}

const RANGE: i32 = 24;
const V_RANGE: i32 = 3;

/// `Zombie.ZombieAttackTurtleEggGoal`: go to the nearest turtle eggs within 24 blocks and
/// jump on them for three seconds, which breaks them all.
#[derive(Clone)]
pub struct AttackTurtleEgg {
    base: MoveToBlock,
    /// `ticksSinceReachedGoal`.
    ticks: i32,
}

impl AttackTurtleEgg {
    pub fn new(speed: f64) -> AttackTurtleEgg {
        let mut base = MoveToBlock::new(speed, RANGE, V_RANGE);
        base.accept = 1.14;
        AttackTurtleEgg { base, ticks: 0 }
    }
}

/// `getPosWithBlock`: the eggs the mob stands in, or next to or just below it.
fn eggs_near(cx: &Cx, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
    let near = [[x, y, z], [x, y - 1, z], [x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1], [x, y - 2, z]];
    near.into_iter().find(|p| is_egg(cx.view.block(p[0], p[1], p[2])))
}

impl Goal for AttackTurtleEgg {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !cx.mob_griefing {
            return false;
        }
        if self.base.next_start > 0 {
            self.base.next_start -= 1;
            return false;
        }
        // Few places have turtle eggs: the chunk sections' palettes rule them out without
        // reading the thousands of blocks in reach (which every zombie would do every ten
        // seconds or so).
        let [x, y, z] = m.block_pos();
        let (min, max) = ([x - RANGE, y - V_RANGE - 1, z - RANGE], [x + RANGE, y + V_RANGE - 1, z + RANGE]);
        if cx.view.may_have(min, max, &is_egg) && self.base.find_nearest(m, cx, egg_target) {
            self.base.next_start = reduced(20);
            true
        } else {
            self.base.next_start = MoveToBlock::default_next(m);
            false
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx, egg_target)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.start(m, cx);
        self.ticks = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.fall_distance = 1.0;
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
        let Some(p) = eggs_near(cx, m.block_pos()).filter(|_| self.base.reached()) else { return };
        let at = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
        if self.ticks > 0 {
            m.vel[1] = 0.3;
            let mut r = || ((m.rng.float() as f64 - 0.5) * 0.08) as f32;
            let spread = [r(), r(), r()];
            cx.push(Action::Particles { name: "item", item: "egg", pos: [at[0], at[1] + 0.7, at[2]], spread, speed: 0.15, count: 3 });
        }
        if self.ticks % 2 == 0 {
            m.vel[1] = -0.3;
            if self.ticks % 6 == 0 && !m.silent {
                let pitch = 0.9 + m.rng.float() * 0.2;
                let on = self.base.pos;
                let pos = [on[0] as f64 + 0.5, on[1] as f64 + 0.5, on[2] as f64 + 0.5];
                let (java, bedrock) = ("entity.zombie.destroy_egg", "block.turtle_egg.attack");
                cx.push(Action::Sound { java, bedrock, pos, volume: 0.5, pitch, source: 5, mob: None, block: 0 });
            }
        }
        if self.ticks > 60 {
            cx.push(Action::RemoveBlock { pos: p });
            for _ in 0..20 {
                let mut r = || (m.rng.gaussian() * 0.02) as f32;
                let spread = [r(), r(), r()];
                cx.push(Action::Particles { name: "poof", item: "", pos: at, spread, speed: 0.15, count: 1 });
            }
            if !m.silent {
                let pitch = 0.9 + m.rng.float() * 0.2;
                let pos = [at[0], at[1] + 0.5, at[2]];
                let (java, bedrock) = ("entity.turtle.egg_break", "block.turtle_egg.break");
                cx.push(Action::Sound { java, bedrock, pos, volume: 0.7, pitch, source: 4, mob: None, block: 0 });
            }
        }
        self.ticks += 1;
    }
    goal_any!();
}
