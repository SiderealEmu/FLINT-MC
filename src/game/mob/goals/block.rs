//! `MoveToBlockGoal` (walk to the nearest block of some kind and stay on it) and the
//! goals built on it.

use super::super::goal::{Goal, flag, reduced};
use super::super::kinds::animal::BlockTag;
use super::super::{Cx, Mob};
use super::nav;
use crate::data::blocks::{flag as bflag, registry};
use crate::goal_any;

/// The shared part of vanilla's `MoveToBlockGoal`. The goals that use it call its
/// methods with their own target test.
#[derive(Clone)]
pub struct MoveToBlock {
    pub speed: f64,
    pub range: i32,
    pub vrange: i32,
    pub vstart: i32,
    pub next_start: i32,
    pub try_ticks: i32,
    max_stay: i32,
    pub pos: [i32; 3],
    reached: bool,
    /// `getMoveToTarget`: the block above the one found (most goals), or the block itself
    /// (a strider walks into the lava it found).
    pub stand_above: bool,
    /// `shouldRecalculatePath`: a new path every this many ticks of trying.
    pub recalc_every: i32,
    /// `acceptedDistance`: how near the middle of the target counts as there.
    pub accept: f64,
}

pub type Valid = fn(&Mob, &Cx, [i32; 3]) -> bool;

impl MoveToBlock {
    pub fn new(speed: f64, range: i32, vrange: i32) -> MoveToBlock {
        MoveToBlock {
            speed,
            range,
            vrange,
            vstart: 0,
            next_start: 0,
            try_ticks: 0,
            max_stay: 0,
            pos: [0; 3],
            reached: false,
            stand_above: true,
            recalc_every: 40,
            accept: 1.0,
        }
    }
    /// `canUse` with `nextStartTick` given as ticks to wait next time.
    pub fn can_use(&mut self, m: &mut Mob, cx: &Cx, next: i32, valid: Valid) -> bool {
        if self.next_start > 0 {
            self.next_start -= 1;
            return false;
        }
        self.next_start = next;
        self.find_nearest(m, cx, valid)
    }
    /// `MoveToBlockGoal.nextStartTick`: 200..400 ticks, halved for goals ticking every other tick.
    pub fn default_next(m: &mut Mob) -> i32 {
        reduced(200 + m.rng.int(200))
    }
    pub fn can_continue(&self, m: &Mob, cx: &Cx, valid: Valid) -> bool {
        self.try_ticks >= -self.max_stay && self.try_ticks <= 1200 && valid(m, cx, self.pos)
    }
    /// `getMoveToTarget`.
    fn target(&self) -> [i32; 3] {
        [self.pos[0], self.pos[1] + self.stand_above as i32, self.pos[2]]
    }
    pub fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let t = self.target();
        let (p, s) = ([t[0] as f64 + 0.5, t[1] as f64, t[2] as f64 + 0.5], self.speed);
        nav(m, |n, m| n.move_to(m, cx, p, s));
        self.try_ticks = 0;
        let r = m.rng.int(1200) + 1200;
        self.max_stay = m.rng.int(r) + 1200;
    }
    /// `tick`.
    pub fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let t = self.target();
        let c = [t[0] as f64 + 0.5, t[1] as f64 + 0.5, t[2] as f64 + 0.5];
        let d2 = (c[0] - m.pos[0]).powi(2) + (c[1] - m.pos[1]).powi(2) + (c[2] - m.pos[2]).powi(2);
        if d2 >= self.accept * self.accept {
            self.reached = false;
            self.try_ticks += 1;
            if self.try_ticks % self.recalc_every == 0 {
                let (p, s) = ([t[0] as f64 + 0.5, t[1] as f64, t[2] as f64 + 0.5], self.speed);
                nav(m, |n, m| n.move_to(m, cx, p, s));
            }
        } else {
            self.reached = true;
            self.try_ticks -= 1;
        }
    }
    pub fn reached(&self) -> bool {
        self.reached
    }
    /// `findNearestBlock`: rings outwards from the mob, layer by layer (0, 1, -1, 2, -2...
    /// starting at `vstart`), checking the block below each spot.
    pub fn find_nearest(&mut self, m: &Mob, cx: &Cx, valid: Valid) -> bool {
        let b = m.block_pos();
        let mut y = self.vstart;
        while y <= self.vrange {
            for r in 0..self.range {
                let mut x = 0;
                while x <= r {
                    let mut z = if x < r && x > -r { r } else { 0 };
                    while z <= r {
                        let p = [b[0] + x, b[1] + y - 1, b[2] + z];
                        if valid(m, cx, p) {
                            self.pos = p;
                            return true;
                        }
                        z = if z > 0 { -z } else { 1 - z };
                    }
                    x = if x > 0 { -x } else { 1 - x };
                }
            }
            y = if y > 0 { -y } else { 1 - y };
        }
        false
    }
}

fn is_air(cx: &Cx, p: [i32; 3]) -> bool {
    registry().info(cx.view.block(p[0], p[1], p[2])).has(bflag::AIR)
}

static CATS_CAN_SIT_ON: BlockTag = BlockTag::new("cats_can_sit_on");
static CATS_CAN_LIE_ON: BlockTag = BlockTag::new("cats_can_lie_on");
static BEDS: BlockTag = BlockTag::new("beds");

/// A cat may lie down on this block (beds and the like).
pub fn cats_can_lie_on(state: u16) -> bool {
    CATS_CAN_LIE_ON.has(registry().block_index(state))
}

/// `CatSitOnBlockGoal.isValidTarget`: air above; a closed chest, a lit furnace, or the foot
/// of a bed among `cats_can_sit_on`.
fn cat_sit_target(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    if !is_air(cx, [p[0], p[1] + 1, p[2]]) {
        return false;
    }
    let r = registry();
    let state = cx.view.block(p[0], p[1], p[2]);
    let block = r.block_index(state);
    if !CATS_CAN_SIT_ON.has(block) {
        return false;
    }
    match r.block_of(state).name {
        "chest" => !cx.scene.open().contains(&p),
        "furnace" => r.prop(state, "lit") == Some("true"),
        _ if BEDS.has(block) => r.prop(state, "part").is_none_or(|v| v != "head"),
        _ => true,
    }
}

/// `CatLieOnBlockGoal.isValidTarget`.
fn cat_lie_target(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    is_air(cx, [p[0], p[1] + 1, p[2]]) && cats_can_lie_on(cx.view.block(p[0], p[1], p[2]))
}

/// `CatSitOnBlockGoal`: a tamed cat goes to sit on a chest, a lit furnace or a bed.
#[derive(Clone)]
pub struct CatSitOnBlock {
    pub base: MoveToBlock,
}

impl CatSitOnBlock {
    pub fn new(speed: f64) -> CatSitOnBlock {
        CatSitOnBlock { base: MoveToBlock::new(speed, 8, 1) }
    }
}

impl Goal for CatSitOnBlock {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.tame() || m.sitting {
            return false;
        }
        let next = if self.base.next_start > 0 { 0 } else { MoveToBlock::default_next(m) };
        self.base.can_use(m, cx, next, cat_sit_target)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx, cat_sit_target)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.start(m, cx);
        m.set_in_sitting_pose(false);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_in_sitting_pose(false);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
        m.set_in_sitting_pose(self.base.reached());
    }
    goal_any!();
}

/// `CatLieOnBlockGoal`: a tamed cat lies down on a bed nearby.
#[derive(Clone)]
pub struct CatLieOnBlock {
    pub base: MoveToBlock,
    lying: u8,
}

impl CatLieOnBlock {
    pub fn new(speed: f64, range: i32, lying: u8) -> CatLieOnBlock {
        let mut base = MoveToBlock::new(speed, range, 6);
        base.vstart = -2;
        CatLieOnBlock { base, lying }
    }
}

impl Goal for CatLieOnBlock {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.tame() || m.sitting || m.data.bool(self.lying) {
            return false;
        }
        self.base.can_use(m, cx, 40, cat_lie_target)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx, cat_lie_target)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.start(m, cx);
        m.set_in_sitting_pose(false);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_bool(self.lying, false);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
        m.set_in_sitting_pose(false);
        if !self.base.reached() {
            m.data.set_bool(self.lying, false);
        } else if !m.data.bool(self.lying) {
            m.data.set_bool(self.lying, true);
        }
    }
    goal_any!();
}
