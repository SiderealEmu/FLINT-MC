//! Goals of hostile mobs: `RangedBowAttackGoal` (skeletons), `RestrictSunGoal` and
//! `FleeSunGoal` (undead that burn in daylight).

use super::super::goal::{Goal, flag};
use super::super::crossbow;
use super::super::kinds::animal::ItemRef;
use super::super::nav::can_see_sky;
use super::super::{Cx, Difficulty, Mob, slot};
use super::{line_of_sight, nav, nav_of};
use crate::goal_any;

static BOW: ItemRef = ItemRef::new("bow");

/// `Mob.isHolding(Items.BOW)`.
pub fn holding_bow(m: &Mob) -> bool {
    BOW.is(m.equipment[slot::MAINHAND].id) || BOW.is(m.equipment[slot::OFFHAND].id)
}

/// `ProjectileUtil.getWeaponHoldingHand(mob, Items.BOW)`: the main hand if it holds a bow,
/// else the off hand.
pub fn bow_hand(m: &Mob) -> usize {
    if BOW.is(m.equipment[slot::MAINHAND].id) { slot::MAINHAND } else { slot::OFFHAND }
}

/// `BowItem.getPowerForTime`.
pub fn bow_power(ticks: i32) -> f32 {
    let p = ticks as f32 / 20.0;
    ((p * p + p * 2.0) / 3.0).min(1.0)
}

/// `RangedBowAttackGoal`: walk into range of the target, strafe around it once it has been
/// seen for a second, and loose an arrow after drawing the bow for a second.
#[derive(Clone)]
pub struct RangedBowAttack {
    speed: f64,
    /// `attackIntervalMin` (set by `reassessWeaponGoal` from the difficulty).
    pub interval: i32,
    radius_sqr: f32,
    attack_time: i32,
    see_time: i32,
    clockwise: bool,
    backwards: bool,
    strafe_time: i32,
}

impl RangedBowAttack {
    pub fn new(speed: f64, interval: i32, radius: f32) -> RangedBowAttack {
        RangedBowAttack { speed, interval, radius_sqr: radius * radius, attack_time: -1, see_time: 0, clockwise: false, backwards: false, strafe_time: -1 }
    }
}

impl Goal for RangedBowAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_some() && holding_bow(m)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        (self.can_use(m, cx) || !nav_of(m).done()) && holding_bow(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(true);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(false);
        self.see_time = 0;
        self.attack_time = -1;
        m.stop_using_item();
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let d2 = m.dist_sqr(t.pos);
        let seen = line_of_sight(m, cx, &t);
        if seen != (self.see_time > 0) {
            self.see_time = 0;
        }
        self.see_time += if seen { 1 } else { -1 };
        let r2 = self.radius_sqr as f64;
        if d2 <= r2 && self.see_time >= 20 {
            nav_of(m).stop();
            self.strafe_time += 1;
        } else {
            let (tp, s) = (t.pos, self.speed);
            nav(m, |n, m| n.move_to_entity(m, cx, tp, s));
            self.strafe_time = -1;
        }
        if self.strafe_time >= 20 {
            if m.rng.float() < 0.3 {
                self.clockwise = !self.clockwise;
            }
            if m.rng.float() < 0.3 {
                self.backwards = !self.backwards;
            }
            self.strafe_time = 0;
        }
        if self.strafe_time > -1 {
            if d2 > (self.radius_sqr * 0.75) as f64 {
                self.backwards = false;
            } else if d2 < (self.radius_sqr * 0.25) as f64 {
                self.backwards = true;
            }
            let (fwd, right) = (if self.backwards { -0.5 } else { 0.5 }, if self.clockwise { 0.5 } else { -0.5 });
            match m.rare_mut().and_then(|r| r.controlled.as_deref_mut()) {
                // getMoveControl is the mount's; the mount turns to the target too.
                Some(v) => {
                    v.ai.mover.strafe(fwd, right);
                    v.look_at_entity(&t, 30.0, 30.0);
                }
                None => m.ai.mover.strafe(fwd, right),
            }
            m.look_at_entity(&t, 30.0, 30.0);
        } else {
            m.ai.look.set_with(t.eye(), 30.0, 30.0);
        }
        if m.is_using_item() {
            if !seen && self.see_time < -60 {
                m.stop_using_item();
            } else if seen {
                let pull = m.ticks_using_item();
                if pull >= 20 {
                    m.stop_using_item();
                    let b = m.b;
                    b.perform_ranged_attack(m, cx, t.id, bow_power(pull));
                    self.attack_time = self.interval;
                }
            }
        } else {
            self.attack_time -= 1;
            if self.attack_time <= 0 && self.see_time >= -60 {
                m.start_using_item(bow_hand(m));
            }
        }
    }
    goal_any!();
}

/// `GoalUtils.hasGroundPathNavigation`.
fn ground_nav(m: &Mob) -> bool {
    matches!(m.ai.nav.kind, super::super::nav::NavKind::Ground | super::super::nav::NavKind::WallClimber)
}

/// `RestrictSunGoal`: in daylight, without a helmet, plan paths that stay out of the sun.
#[derive(Clone)]
pub struct RestrictSun;

impl Goal for RestrictSun {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.is_day() && m.equipment[slot::HEAD].is_empty() && ground_nav(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if ground_nav(m) {
            m.ai.nav.avoid_sun = true;
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if ground_nav(m) {
            m.ai.nav.avoid_sun = false;
        }
    }
    goal_any!();
}

/// `FleeSunGoal`: a burning mob under the open sky runs for a dark spot within 10 blocks.
#[derive(Clone)]
pub struct FleeSun {
    speed: f64,
    wanted: [f64; 3],
}

impl FleeSun {
    pub fn new(speed: f64) -> FleeSun {
        FleeSun { speed, wanted: [0.0; 3] }
    }

    /// `getHidePos`: ten random tries for a spot without sky that the mob likes (a monster
    /// likes the dark).
    pub fn hide_pos(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
        let p = m.block_pos();
        for _ in 0..10 {
            let r = [p[0] + m.rng.int(20) - 10, p[1] + m.rng.int(6) - 3, p[2] + m.rng.int(20) - 10];
            if !can_see_sky(cx.view, r) && m.b.walk_target_value(m, cx, r) < 0.0 {
                return Some([r[0] as f64 + 0.5, r[1] as f64, r[2] as f64 + 0.5]);
            }
        }
        None
    }
}

impl Goal for FleeSun {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.target.is_some() || !cx.is_day() || !m.on_fire() || !can_see_sky(cx.view, m.block_pos()) || !m.equipment[slot::HEAD].is_empty() {
            return false;
        }
        match Self::hide_pos(m, cx) {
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
        let (p, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, p, s));
    }
    goal_any!();
}

/// `RangedAttackGoal`: walk to within the attack radius of the target (stopping once it has
/// been seen for 5 ticks) and attack every interval, sooner the closer it is. Drowned throw
/// tridents with it (`only_if` holding one, `use_item` raising it), frostbites ice balls
/// (`frostbite.rs` wraps it).
#[derive(Clone)]
pub struct RangedAttack {
    speed: f64,
    /// The interval next to the target and at the radius, by difficulty.
    interval: Intervals,
    radius: f32,
    target: Option<i32>,
    attack_time: i32,
    see_time: i32,
    /// An extra test for using the goal (`DrownedTridentAttackGoal`: a trident in hand).
    pub only_if: Option<fn(&Mob) -> bool>,
    /// Aggressive and using the main hand item while attacking.
    pub use_item: bool,
    /// `stopWhenInRange`: stand still while attacking.
    pub stop_in_range: bool,
}

/// The shortest and the longest ranged attack interval of a mob, in ticks.
#[derive(Clone)]
pub enum Intervals {
    Fixed(i32, i32),
    By(fn(Difficulty) -> (i32, i32)),
}

impl RangedAttack {
    pub fn new(speed: f64, interval_min: i32, interval_max: i32, radius: f32) -> RangedAttack {
        let interval = Intervals::Fixed(interval_min, interval_max);
        RangedAttack { speed, interval, radius, target: None, attack_time: -1, see_time: 0, only_if: None, use_item: false, stop_in_range: true }
    }
    /// The interval by difficulty instead.
    pub fn interval_by(mut self, f: fn(Difficulty) -> (i32, i32)) -> Self {
        self.interval = Intervals::By(f);
        self
    }
    /// Go on closing in while attacking.
    pub fn keep_moving(mut self) -> Self {
        self.stop_in_range = false;
        self
    }
    pub fn only_if(mut self, f: fn(&Mob) -> bool) -> Self {
        self.only_if = Some(f);
        self
    }
    pub fn using_item(mut self) -> Self {
        self.use_item = true;
        self
    }
}

impl Goal for RangedAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = m.target.filter(|&t| cx.scene.get(t).is_some_and(|e| e.alive())) else { return false };
        self.target = Some(t);
        self.only_if.is_none_or(|f| f(m))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx) || (self.target.and_then(|t| cx.scene.get(t)).is_some_and(|e| e.alive()) && !nav_of(m).done())
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if self.use_item {
            m.set_aggressive(true);
            m.start_using_item(slot::MAINHAND);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.target = None;
        self.see_time = 0;
        self.attack_time = -1;
        if self.use_item {
            m.stop_using_item();
            m.set_aggressive(false);
        }
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = self.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let d2 = m.dist_sqr(t.pos);
        let seen = line_of_sight(m, cx, &t);
        self.see_time = if seen { self.see_time + 1 } else { 0 };
        if d2 <= (self.radius * self.radius) as f64 && self.see_time >= 5 && self.stop_in_range {
            nav_of(m).stop();
        } else {
            let (tp, s) = (t.pos, self.speed);
            nav(m, |n, m| n.move_to_entity(m, cx, tp, s));
        }
        m.ai.look.set_with(t.eye(), 30.0, 30.0);
        let (min, max) = match self.interval {
            Intervals::Fixed(min, max) => (min, max),
            Intervals::By(f) => f(cx.difficulty),
        };
        self.attack_time -= 1;
        if self.attack_time == 0 {
            if !seen {
                return;
            }
            let dist = d2.sqrt() as f32 / self.radius;
            let power = dist.clamp(0.1, 1.0);
            let b = m.b;
            b.perform_ranged_attack(m, cx, t.id, power);
            self.attack_time = (dist * (max - min) as f32 + min as f32).floor() as i32;
        } else if self.attack_time < 0 {
            let f = d2.sqrt() / self.radius as f64;
            self.attack_time = (min as f64 + f * (max - min) as f64).floor() as i32;
        }
    }
    goal_any!();
}

/// Where a `RangedCrossbowAttack` is in its loop (`CrossbowState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crossbow {
    Uncharged,
    Charging,
    Charged,
    Ready,
}

/// `RangedCrossbowAttackGoal` (pillagers): close in until the target has been in sight for
/// a quarter second and is within `radius`, load the crossbow (a second and a quarter,
/// walking at half speed meanwhile), wait one to two seconds and shoot once it is in sight.
#[derive(Clone)]
pub struct RangedCrossbowAttack {
    state: Crossbow,
    speed: f64,
    radius_sqr: f32,
    see_time: i32,
    attack_delay: i32,
    path_delay: i32,
    /// `CrossbowItem.onUseTick`'s loading sounds, played or not.
    start_sound: bool,
    mid_sound: bool,
}

impl RangedCrossbowAttack {
    pub fn new(speed: f64, radius: f32) -> RangedCrossbowAttack {
        RangedCrossbowAttack {
            state: Crossbow::Uncharged,
            speed,
            radius_sqr: radius * radius,
            see_time: 0,
            attack_delay: 0,
            path_delay: 0,
            start_sound: false,
            mid_sound: false,
        }
    }

    /// `isValidTarget`: a target that is alive.
    fn valid_target(m: &Mob, cx: &Cx) -> bool {
        m.target.and_then(|id| cx.scene.get(id)).is_some_and(|e| e.alive())
    }
}

impl Goal for RangedCrossbowAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::valid_target(m, cx) && crossbow::hand(m).is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::valid_target(m, cx) && (self.can_use(m, cx) || !nav_of(m).done()) && crossbow::hand(m).is_some()
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_aggressive(false);
        m.set_target(None);
        self.see_time = 0;
        if m.is_using_item() {
            m.stop_using_item();
            let b = m.b;
            b.set_charging_crossbow(m, false);
            // (Vanilla then empties the item in use, which `stopUsingItem` has just
            // cleared: the crossbow keeps what it was loading. Nothing is loaded yet.)
        }
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let seen = line_of_sight(m, cx, &t);
        if seen != (self.see_time > 0) {
            self.see_time = 0;
        }
        self.see_time += if seen { 1 } else { -1 };
        let d2 = m.dist_sqr(t.pos);
        let needs_to_move = (d2 > self.radius_sqr as f64 || self.see_time < 5) && self.attack_delay == 0;
        if needs_to_move {
            self.path_delay -= 1;
            if self.path_delay <= 0 {
                // `canRun`: full speed only with nothing loaded or loading.
                let speed = if self.state == Crossbow::Uncharged { self.speed } else { self.speed * 0.5 };
                let tp = t.pos;
                nav(m, |n, m| n.move_to_entity(m, cx, tp, speed));
                // `PATHFINDING_DELAY_RANGE`: one to two seconds.
                self.path_delay = 20 + m.rng.int(21);
            }
        } else {
            self.path_delay = 0;
            nav_of(m).stop();
        }
        m.ai.look.set_with(t.eye(), 30.0, 30.0);
        let b = m.b;
        match self.state {
            Crossbow::Uncharged => {
                if !needs_to_move {
                    if let Some(s) = crossbow::hand(m) {
                        m.start_using_item(s);
                    }
                    self.state = Crossbow::Charging;
                    b.set_charging_crossbow(m, true);
                }
            }
            Crossbow::Charging => {
                if !m.is_using_item() {
                    self.state = Crossbow::Uncharged;
                }
                let pulled = m.ticks_using_item();
                let Some(s) = m.using.map(|u| u.slot) else { return };
                let cb = m.equipment[s].clone();
                let full = crossbow::charge_ticks(&cb, &mut || m.rng.float());
                crossbow::loading_sounds(m, cx, &cb, pulled, full, &mut self.start_sound, &mut self.mid_sound);
                if pulled >= full {
                    // `releaseUsingItem`.
                    crossbow::load(m, cx, s);
                    m.stop_using_item();
                    self.state = Crossbow::Charged;
                    self.attack_delay = 20 + m.rng.int(20);
                    b.set_charging_crossbow(m, false);
                }
            }
            Crossbow::Charged => {
                self.attack_delay -= 1;
                if self.attack_delay == 0 {
                    self.state = Crossbow::Ready;
                }
            }
            Crossbow::Ready => {
                if seen {
                    b.perform_ranged_attack(m, cx, t.id, 1.0);
                    self.state = Crossbow::Uncharged;
                }
            }
        }
    }
    goal_any!();
}
