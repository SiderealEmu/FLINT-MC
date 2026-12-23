//! Goals of animals: breeding, following food, following parents and eating grass
//! (vanilla `BreedGoal`, `TemptGoal`, `FollowParentGoal`, `EatBlockGoal`).

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::scene::Ent;
use super::super::types_gen::attr;
use super::super::{Action, Cx, Mob};
use super::{Targeting, nav, nav_of};
use crate::data::blocks::registry;
use crate::goal_any;

/// `BreedGoal`: walk to a partner that is also in love and make a baby together.
#[derive(Clone)]
pub struct Breed {
    pub speed: f64,
    /// A subclass's extra test, asked once a partner is found.
    only_if: Option<fn(&mut Mob, &mut Cx) -> bool>,
    /// What a subclass's `start` does (`FoxBreedGoal`), with the partner's id.
    on_start: Option<fn(&mut Mob, &mut Cx, i32)>,
    partner: Option<i32>,
    love_time: i32,
}

impl Breed {
    pub fn new(speed: f64) -> Breed {
        Breed { speed, only_if: None, on_start: None, partner: None, love_time: 0 }
    }
    pub fn only_if(mut self, f: fn(&mut Mob, &mut Cx) -> bool) -> Breed {
        self.only_if = Some(f);
        self
    }
    pub fn on_start(mut self, f: fn(&mut Mob, &mut Cx, i32)) -> Breed {
        self.on_start = Some(f);
        self
    }

    /// `getFreePartner`: the nearest animal within 8 blocks this one can mate with.
    fn free_partner(m: &mut Mob, cx: &Cx) -> Option<i32> {
        let cond = Targeting::non_combat().range(8.0).ignore_line_of_sight();
        let area = m.bb().inflate(8.0, 8.0, 8.0);
        let cands: Vec<Ent> = cx.scene.near(&area).filter(|e| !e.player && e.id != m.id).cloned().collect();
        let mut best: Option<(f64, i32)> = None;
        for e in &cands {
            if !cond.test(m, cx, e) || !m.b.can_mate(m, e) || e.has(Ent::PANICKING) {
                continue;
            }
            let d = m.dist_sqr(e.pos);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, e.id));
            }
        }
        best.map(|b| b.1)
    }
}

impl Goal for Breed {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.in_love <= 0 {
            return false;
        }
        self.partner = Self::free_partner(m, cx);
        self.partner.is_some() && self.only_if.is_none_or(|f| f(m, cx))
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let (Some(f), Some(p)) = (self.on_start, self.partner) {
            f(m, cx, p);
        }
    }
    fn can_continue(&mut self, _m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(p) = self.partner.and_then(|id| cx.scene.get(id)) else { return false };
        p.alive() && p.has(Ent::IN_LOVE) && self.love_time < 60 && !p.has(Ent::PANICKING)
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.partner = None;
        self.love_time = 0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.partner.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let x_max = m.b.max_head_x_rot(m) as f32;
        m.ai.look.set_with(p.eye(), 10.0, x_max);
        let s = self.speed;
        nav(m, |n, m| n.move_to_entity(m, cx, p.pos, s));
        self.love_time += 1;
        if self.love_time >= adjusted(self, 60) && m.dist_sqr(p.pos) < 9.0 {
            // The sim makes the baby with both parents at hand (and only once, if both
            // partners get here in the same tick).
            cx.push(Action::Breed { id: m.id, partner: p.id });
        }
    }
    goal_any!();
}

/// `TemptGoal`: follow a player holding something the mob likes.
#[derive(Clone)]
pub struct Tempt {
    pub speed: f64,
    pub items: fn(u16) -> bool,
    pub can_scare: bool,
    pub stop_distance: f64,
    pub player: Option<i32>,
    /// The player's position and rotation when the mob started (or last got far away).
    p: [f64; 3],
    rot: [f32; 2],
    calm_down: i32,
    pub running: bool,
}

impl Tempt {
    pub fn new(speed: f64, items: fn(u16) -> bool, can_scare: bool) -> Tempt {
        Tempt { speed, items, can_scare, stop_distance: 2.5, player: None, p: [0.0; 3], rot: [0.0; 2], calm_down: 0, running: false }
    }
}

impl Goal for Tempt {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }
        let cond = Targeting::non_combat().ignore_line_of_sight().range(m.attr(attr::TEMPT_RANGE));
        let items = self.items;
        let players: Vec<Ent> = cx.scene.players().filter(|p| items(p.hands[0]) || items(p.hands[1])).cloned().collect();
        let mut best: Option<(f64, i32)> = None;
        for p in &players {
            if !cond.test(m, cx, p) {
                continue;
            }
            let d = p.dist_sqr(m.pos);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, p.id));
            }
        }
        self.player = best.map(|b| b.1);
        self.player.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.can_scare {
            if let Some(p) = self.player.and_then(|id| cx.scene.get(id)) {
                if m.dist_sqr(p.pos) < 36.0 {
                    if p.dist_sqr(self.p) > 0.010000000000000002 {
                        return false;
                    }
                    if (p.pitch as f64 - self.rot[0] as f64).abs() > 5.0 || (p.yaw as f64 - self.rot[1] as f64).abs() > 5.0 {
                        return false;
                    }
                } else {
                    self.p = p.pos;
                }
                self.rot = [p.pitch, p.yaw];
            }
        }
        self.can_use(m, cx)
    }
    fn start(&mut self, _m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = self.player.and_then(|id| cx.scene.get(id)) {
            self.p = p.pos;
        }
        self.running = true;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.player = None;
        nav_of(m).stop();
        self.calm_down = reduced(100);
        self.running = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.player.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let (y_speed, x_max) = ((m.b.max_head_y_rot(m) + 20) as f32, m.b.max_head_x_rot(m) as f32);
        m.ai.look.set_with(p.eye(), y_speed, x_max);
        if m.dist_sqr(p.pos) < self.stop_distance * self.stop_distance {
            nav_of(m).stop();
        } else {
            let s = self.speed;
            nav(m, |n, m| n.move_to_entity(m, cx, p.pos, s));
        }
    }
    goal_any!();
}

/// `FollowParentGoal`: a baby keeps within a few blocks of the nearest adult of its kind.
#[derive(Clone)]
pub struct FollowParent {
    pub speed: f64,
    parent: Option<i32>,
    recalc: i32,
}

impl FollowParent {
    pub fn new(speed: f64) -> FollowParent {
        FollowParent { speed, parent: None, recalc: 0 }
    }
}

impl Goal for FollowParent {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.baby_age >= 0 {
            return false;
        }
        let area = m.bb().inflate(8.0, 4.0, 8.0);
        let mut best: Option<(f64, i32)> = None;
        for e in cx.scene.near_of(&area, Kinds::One(m.ty)) {
            if e.player || e.ty != m.ty || e.id == m.id || e.has(Ent::BABY) {
                continue;
            }
            let d = m.dist_sqr(e.pos);
            if best.is_none_or(|(bd, _)| d <= bd) {
                best = Some((d, e.id));
            }
        }
        match best {
            Some((d, id)) if d >= 9.0 => {
                self.parent = Some(id);
                true
            }
            _ => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.baby_age >= 0 {
            return false;
        }
        let Some(p) = self.parent.and_then(|id| cx.scene.get(id)) else { return false };
        if !p.alive() {
            return false;
        }
        let d = m.dist_sqr(p.pos);
        (9.0..=256.0).contains(&d)
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.recalc = 0;
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.parent = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.recalc -= 1;
        if self.recalc > 0 {
            return;
        }
        self.recalc = adjusted(self, 10);
        let Some(p) = self.parent.and_then(|id| cx.scene.get(id)).map(|e| e.pos) else { return };
        let s = self.speed;
        nav(m, |n, m| n.move_to_entity(m, cx, p, s));
    }
    goal_any!();
}

/// `EatBlockGoal`: now and then eat the grass underfoot (sheep regrow their wool).
#[derive(Clone, Default)]
pub struct EatBlock {
    pub tick: i32,
}

impl EatBlock {
    pub fn new() -> EatBlock {
        EatBlock::default()
    }
}

fn edible_for_sheep(state: u16) -> bool {
    static TAG: super::super::kinds::animal::BlockTag = super::super::kinds::animal::BlockTag::new("edible_for_sheep");
    TAG.has(registry().block_index(state))
}

impl Goal for EatBlock {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK | flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let chance = adjusted(self, if m.is_baby() { 50 } else { 1000 });
        if m.rng.int(chance) != 0 {
            return false;
        }
        let p = m.block_pos();
        edible_for_sheep(cx.view.block(p[0], p[1], p[2])) || registry().block_of(cx.view.block(p[0], p[1] - 1, p[2])).name == "grass_block"
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.tick > 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.tick = adjusted(self, 40);
        cx.push(Action::EntityEvent { id: m.id, event: 10 });
        nav_of(m).stop();
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.tick = 0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.tick = (self.tick - 1).max(0);
        if self.tick != adjusted(self, 4) {
            return;
        }
        let p = m.block_pos();
        let here = cx.view.block(p[0], p[1], p[2]);
        if edible_for_sheep(here) {
            if cx.mob_griefing {
                cx.push(Action::DestroyBlock { pos: p, drop: false, by: m.id });
            }
            let b = m.b;
            b.ate(m, cx);
            return;
        }
        let below = [p[0], p[1] - 1, p[2]];
        let state = cx.view.block(below[0], below[1], below[2]);
        if registry().block_of(state).name == "grass_block" {
            if cx.mob_griefing {
                cx.push(Action::BreakEffect { pos: below, state });
                cx.push(Action::SetBlockClients { pos: below, state: registry().block("dirt").map_or(state, |b| b.default) });
            }
            let b = m.b;
            b.ate(m, cx);
        }
    }
    goal_any!();
}
