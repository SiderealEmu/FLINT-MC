//! Goals of swimmers: strolling through water, coming up for air, finding water again, and
//! schools of fish.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::kinds::fish;
use super::super::scene::Ent;
use super::super::types_gen::base;
use super::super::{Action, Cx, Mob, blocks, fluid, motion, types};
use super::basic::RandomStroll;
use super::{nav, nav_of, pos};
use crate::data::reloaded::FluidTag;
use crate::goal_any;

fn cell(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

fn state(cx: &Cx, p: [i32; 3]) -> u16 {
    cx.view.block(p[0], p[1], p[2])
}

/// `BehaviorUtils.getRandomSwimmablePos`: a random spot a swimmer can be in, or whatever ten
/// more tries ended with.
pub fn swimmable_pos(m: &mut Mob, cx: &Cx, h: i32, v: i32) -> Option<[f64; 3]> {
    let mut p = pos::default_pos(m, cx, h, v);
    let mut count = 0;
    while let Some(q) = p {
        if blocks::pathfindable_water(state(cx, cell(q))) || count >= 10 {
            break;
        }
        count += 1;
        p = pos::default_pos(m, cx, h, v);
    }
    p
}

/// `RandomSwimmingGoal`.
pub fn random_swimming(speed: f64, interval: i32) -> RandomStroll {
    RandomStroll::custom(speed, |m, cx| swimmable_pos(m, cx, 10, 7)).interval(interval)
}

/// `BreathAirGoal`: up to the surface when the air runs low.
#[derive(Clone)]
pub struct BreathAir;

impl BreathAir {
    fn gives_air(cx: &Cx, p: [i32; 3]) -> bool {
        let s = state(cx, p);
        let bubbles = crate::data::blocks::registry().block_of(s).name == "bubble_column";
        (fluid::of(s).is_empty() || bubbles) && blocks::pathfindable_land(s)
    }

    fn find_air(m: &mut Mob, cx: &mut Cx) {
        let p = m.block_pos();
        let to = (p[1]..=p[1] + 8).map(|y| [p[0], y, p[2]]).find(|&q| BreathAir::gives_air(cx, q)).unwrap_or([p[0], (m.pos[1] + 8.0).floor() as i32, p[2]]);
        nav(m, |n, m| n.move_to(m, cx, [to[0] as f64, (to[1] + 1) as f64, to[2] as f64], 1.0));
    }
}

impl Goal for BreathAir {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.air < 140
    }
    fn interruptible(&self) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        nav_of(m).stop();
        BreathAir::find_air(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        BreathAir::find_air(m, cx);
        let input = [m.xxa as f64, m.yya as f64, m.zza as f64];
        motion::move_relative(m, 0.02, input);
        let v = m.vel;
        motion::do_move(m, cx, v);
    }
    goal_any!();
}

/// `TryFindLiquidGoal` for `#dolphin_tries_to_find`: a stranded swimmer throws itself at water close by.
#[derive(Clone)]
pub struct TryFindWater;

impl TryFindWater {
    fn source(cx: &Cx, p: [i32; 3]) -> bool {
        static TAG: FluidTag = FluidTag::new("dolphin_tries_to_find");
        let f = fluid::of(state(cx, p));
        f.is_source() && f.is_in(&TAG)
    }
}

impl Goal for TryFindWater {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.on_ground && !TryFindWater::source(cx, m.block_pos())
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (lo, hi) = (cell(m.pos.map(|a| a - 2.0)), cell(m.pos.map(|a| a + 2.0)));
        // `BlockPos.betweenClosed`: x runs fastest, then y, then z.
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=m.block_pos()[1] {
                for x in lo[0]..=hi[0] {
                    if TryFindWater::source(cx, [x, y, z]) {
                        m.ai.mover.set_wanted([x as f64, y as f64, z as f64], 1.0);
                        return;
                    }
                }
            }
        }
    }
    goal_any!();
}

/// `MoveTowardsRestrictionGoal`: back to the home area when outside it.
#[derive(Clone)]
pub struct MoveTowardsRestriction {
    speed: f64,
    flags: u8,
    wanted: [f64; 3],
}

impl MoveTowardsRestriction {
    pub fn new(speed: f64) -> MoveTowardsRestriction {
        MoveTowardsRestriction { speed, flags: flag::MOVE, wanted: [0.0; 3] }
    }
    /// `setFlags`.
    pub fn flags(mut self, flags: u8) -> MoveTowardsRestriction {
        self.flags = flags;
        self
    }
}

impl Goal for MoveTowardsRestriction {
    fn flags(&self) -> u8 {
        self.flags
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some((home, _)) = m.home.filter(|_| !m.within_home(m.block_pos())) else { return false };
        let to = [home[0] as f64 + 0.5, home[1] as f64, home[2] as f64 + 0.5];
        match pos::default_towards(m, cx, 16, 7, to, std::f32::consts::FRAC_PI_2 as f64) {
            Some(p) => {
                self.wanted = p;
                true
            }
            None => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (w, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, w, s));
    }
    goal_any!();
}

/// `FollowFlockLeaderGoal`: fish of a kind gather behind a leader and follow it.
#[derive(Clone)]
pub struct FollowFlockLeader {
    recalc: i32,
    next_start: i32,
}

impl FollowFlockLeader {
    pub fn new(m: &mut Mob) -> FollowFlockLeader {
        FollowFlockLeader { recalc: 0, next_start: FollowFlockLeader::next_start(m) }
    }
    fn next_start(m: &mut Mob) -> i32 {
        reduced(200 + m.rng.int(200) % 20)
    }
}

impl Goal for FollowFlockLeader {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if fish::has_followers(m) {
            return false;
        }
        if fish::leader(m, cx).is_some() {
            return true;
        }
        if self.next_start > 0 {
            self.next_start -= 1;
            return false;
        }
        self.next_start = FollowFlockLeader::next_start(m);
        // The fish around that could lead (a school with room) or follow (in no school),
        // this one included. Everyone in reach joins the first leader found, or this fish;
        // they answer at the end of the tick (`fish::recruit`).
        let area = m.bb().inflate(8.0, 8.0, 8.0);
        let near: Vec<(i32, bool, bool)> = cx
            .scene
            .near_of(&area, Kinds::One(m.ty))
            .filter(|e| e.ty == m.ty && e.alive() && e.bb.intersects(&area))
            .map(|e| (e.id, e.has(Ent::LEADS_SCHOOL), e.has(Ent::FOLLOWS_SCHOOL)))
            .collect();
        let leader = near.iter().find(|f| f.1).map_or(m.id, |f| f.0);
        for (id, _, follower) in near {
            if !follower && id != leader {
                cx.push(Action::Tell { id: leader, about: id, f: fish::recruit });
            }
        }
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        fish::leader(m, cx).is_some_and(|l| m.dist_sqr(l.pos) <= 121.0)
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.recalc = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        fish::stop_following(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.recalc -= 1;
        if self.recalc > 0 {
            return;
        }
        self.recalc = adjusted(self, 10);
        if let Some(p) = fish::leader(m, cx).map(|l| l.pos) {
            nav(m, |n, m| n.move_to_entity(m, cx, p, 1.0));
        }
    }
    goal_any!();
}

/// `FollowPlayerRiddenEntityGoal`: swim along with a boat (or a nautilus) a player steers.
#[derive(Clone)]
pub struct FollowRiddenEntity {
    /// The class of what is ridden (`types_gen::base`).
    kind: u64,
    recalc: i32,
    following: Option<i32>,
    /// `GO_IN_ENTITY_DIRECTION`: beside it already, and heading where it heads.
    ahead: bool,
}

impl FollowRiddenEntity {
    pub fn new(kind: u64) -> FollowRiddenEntity {
        FollowRiddenEntity { kind, recalc: 0, following: None, ahead: false }
    }

    /// `hasMovedHorizontallyRecently`.
    fn moved(cx: &Cx, e: &Ent) -> bool {
        let v = cx.scene.known_movement(e);
        (v[0] * v[0] + v[2] * v[2]).sqrt() > 1.0e-5
    }

    /// The players steering something of the kind within five blocks.
    fn drivers<'a>(&self, m: &Mob, cx: &'a Cx) -> Vec<&'a Ent> {
        let area = m.bb().inflate(5.0, 5.0, 5.0);
        let rides: Vec<i32> = cx.scene.near(&area).filter(|e| !e.player && types::get(e.ty).is_a(self.kind) && e.bb.intersects(&area)).map(|e| e.id).collect();
        // The first rider steers, which is the one with the lowest id only by custom: any
        // player aboard does for the dolphin.
        rides.iter().filter_map(|&r| cx.scene.players().find(|p| p.vehicle == Some(r))).collect()
    }
}

impl Goal for FollowRiddenEntity {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.following.and_then(|id| cx.scene.get(id)).is_some_and(|p| FollowRiddenEntity::moved(cx, p)) {
            return true;
        }
        self.drivers(m, cx).iter().any(|p| FollowRiddenEntity::moved(cx, p))
    }
    fn can_continue(&mut self, _m: &mut Mob, cx: &mut Cx) -> bool {
        self.following.and_then(|id| cx.scene.get(id)).is_some_and(|p| p.vehicle.is_some() && FollowRiddenEntity::moved(cx, p))
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.following = self.drivers(m, cx).first().map(|p| p.id).or(self.following);
        self.recalc = 0;
        self.ahead = false;
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.following = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let input = [m.xxa as f64, m.yya as f64, m.zza as f64];
        motion::move_relative(m, if self.ahead { 0.01 } else { 0.015 }, input);
        let v = m.vel;
        motion::do_move(m, cx, v);
        self.recalc -= 1;
        if self.recalc > 0 {
            return;
        }
        self.recalc = adjusted(self, 10);
        let Some(p) = self.following.and_then(|id| cx.scene.get(id)) else { return };
        let (at, dist) = (cell(p.pos), m.dist_sqr(p.pos).sqrt());
        let (to, turn) = if self.ahead {
            let d = facing(p.yaw);
            ([at[0] + d[0] * 10, at[1] - 1, at[2] + d[1] * 10], dist > 12.0)
        } else {
            let d = facing(p.yaw);
            ([at[0] - d[0], at[1] - 1, at[2] - d[1]], dist < 4.0)
        };
        nav(m, |n, m| n.move_to(m, cx, to.map(|a| a as f64), 1.0));
        if turn {
            self.recalc = 0;
            self.ahead = !self.ahead;
        }
    }
    goal_any!();
}

/// `Direction.fromYRot`: the x and z step of the way something faces.
pub fn facing(yaw: f32) -> [i32; 2] {
    [[0, 1], [-1, 0], [0, -1], [1, 0]][((yaw as f64 / 90.0 + 0.5).floor() as i64 & 3) as usize]
}

/// Whether an entity type is a guardian of either size (`Guardian.class`).
pub fn is_guardian(ty: u16) -> bool {
    types::get(ty).is_a(base::GUARDIAN)
}
