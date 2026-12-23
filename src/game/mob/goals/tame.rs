//! Goals of tamed animals: `SitWhenOrderedToGoal`, `FollowOwnerGoal`, `BegGoal`.

use super::super::blocks::PathType;
use super::super::goal::{Goal, adjusted, flag};
use super::super::kinds::tame;
use super::super::scene::Ent;
use super::super::{Cx, Mob};
use super::{Targeting, nav, nav_of};
use crate::goal_any;

/// `SitWhenOrderedToGoal`: sit while told to (and keep a tamed animal sitting if its
/// owner is gone, unless the owner is close by and was just attacked).
#[derive(Clone)]
pub struct SitWhenOrderedTo;

impl Goal for SitWhenOrderedTo {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let ordered = m.sitting;
        if !ordered && !m.tame() {
            return false;
        }
        if m.in_water() || !m.on_ground {
            return false;
        }
        match tame::owner(m, cx) {
            None => true,
            Some(o) => {
                let attacked = o.hurt_by.is_some_and(|(id, t)| cx.tick.saturating_sub(t) <= 100 && cx.scene.get(id).is_some_and(|e| e.alive()));
                if m.dist_sqr(o.pos) < 144.0 && attacked { false } else { ordered }
            }
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.sitting
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
        m.set_in_sitting_pose(true);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_in_sitting_pose(false);
    }
    goal_any!();
}

/// `FollowOwnerGoal`: walk back to the owner when they get far, teleporting past 12 blocks.
#[derive(Clone)]
pub struct FollowOwner {
    pub speed: f64,
    pub start: f32,
    pub stop: f32,
    owner: Option<i32>,
    recalc: i32,
    old_water: f32,
}

impl FollowOwner {
    pub fn new(speed: f64, start: f32, stop: f32) -> FollowOwner {
        FollowOwner { speed, start, stop, owner: None, recalc: 0, old_water: 0.0 }
    }
}

impl Goal for FollowOwner {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(o) = tame::owner(m, cx) else { return false };
        if tame::unable_to_move_to_owner(m, cx) {
            return false;
        }
        if m.dist_sqr(o.pos) < (self.start * self.start) as f64 {
            return false;
        }
        self.owner = Some(o.id);
        true
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if nav_of(m).done() || tame::unable_to_move_to_owner(m, cx) {
            return false;
        }
        let Some(o) = self.owner.and_then(|id| cx.scene.get(id)) else { return false };
        m.dist_sqr(o.pos) > (self.stop * self.stop) as f64
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.recalc = 0;
        self.old_water = m.ai.malus(PathType::Water);
        m.ai.set_malus(PathType::Water, 0.0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.owner = None;
        nav_of(m).stop();
        m.ai.set_malus(PathType::Water, self.old_water);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(o) = self.owner.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let far = tame::should_try_teleport(m, cx);
        if !far {
            let x = m.b.max_head_x_rot(m) as f32;
            m.ai.look.set_with(o.eye(), 10.0, x);
        }
        self.recalc -= 1;
        if self.recalc <= 0 {
            self.recalc = adjusted(self, 10);
            if far {
                tame::try_teleport_to_owner(m, cx);
            } else {
                let (p, s) = (o.pos, self.speed);
                nav(m, |n, m| n.move_to_entity(m, cx, p, s));
            }
        }
    }
    goal_any!();
}

/// `BegGoal`: tilt the head at a nearby player holding something tasty.
#[derive(Clone)]
pub struct Beg {
    pub look_distance: f32,
    /// What counts as interesting in a hand (bones and food for wolves).
    pub interesting: fn(&Mob, u16) -> bool,
    /// The data flag set while begging (`DATA_INTERESTED_ID`).
    pub interested: u8,
    player: Option<i32>,
    look_time: i32,
}

impl Beg {
    pub fn new(look_distance: f32, interesting: fn(&Mob, u16) -> bool, interested: u8) -> Beg {
        Beg { look_distance, interesting, interested, player: None, look_time: 0 }
    }
    fn holding(&self, m: &Mob, p: &Ent) -> bool {
        p.hands.iter().any(|&i| i != 0 && (self.interesting)(m, i))
    }
}

impl Goal for Beg {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let cond = Targeting::non_combat().range(self.look_distance as f64);
        let mut ps: Vec<(f64, Ent)> = cx.scene.players().map(|p| (p.dist_sqr(m.pos), p.clone())).collect();
        ps.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.player = None;
        for (_, p) in ps {
            if cond.test(m, cx, &p) {
                self.player = Some(p.id);
                return self.holding(m, &p);
            }
        }
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(p) = self.player.and_then(|id| cx.scene.get(id)) else { return false };
        if !p.alive() {
            return false;
        }
        let d = self.look_distance as f64;
        if m.dist_sqr(p.pos) > d * d {
            return false;
        }
        self.look_time > 0 && self.holding(m, p)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_bool(self.interested, true);
        let r = m.rng.int(40);
        self.look_time = adjusted(self, 40 + r);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_bool(self.interested, false);
        self.player = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = self.player.and_then(|id| cx.scene.get(id)) {
            let x = m.b.max_head_x_rot(m) as f32;
            m.ai.look.set_with(p.eye(), 10.0, x);
        }
        self.look_time -= 1;
    }
    goal_any!();
}
