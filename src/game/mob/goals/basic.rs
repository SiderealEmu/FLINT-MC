//! Goals almost every mob has: floating, panicking, strolling and looking around.

use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::nav::look_at;
use super::super::scene::Ent;
use super::super::{Cx, Mob, fluid, view};
use super::{Targeting, manhattan_find, nav, pos};
use crate::goal_any;

/// `FloatGoal`: jump to stay at the surface of water (and lava).
pub struct Float;

impl Float {
    /// Also lets the mob's navigation float, as the vanilla constructor does.
    pub fn new(m: &mut Mob) -> Float {
        m.ai.nav.can_float = true;
        Float
    }
}

impl Goal for Float {
    fn flags(&self) -> u8 {
        flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        (m.in_water() && m.water.height > m.fluid_jump_threshold()) || m.in_lava()
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.rng.float() < 0.8 {
            m.ai.jump.jump();
        }
    }
    goal_any!();
}

/// Which damage makes a mob panic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicCause {
    /// `panic_causes`.
    Any,
    /// `panic_environmental_causes` (babies of some mobs, tamed animals).
    Environmental,
}

/// `PanicGoal`: run somewhere random (or into nearby water when burning) after being hurt.
pub struct Panic {
    pub speed: f64,
    pub cause: PanicCause,
    target: [f64; 3],
    pub running: bool,
    /// `TamableAnimalPanicGoal`: teleport to a far owner while panicking.
    pub tamable: bool,
}

impl Panic {
    pub fn new(speed: f64) -> Panic {
        Panic { speed, cause: PanicCause::Any, target: [0.0; 3], running: false, tamable: false }
    }
    /// `TamableAnimal.TamableAnimalPanicGoal`.
    pub fn tamable(speed: f64, cause: PanicCause) -> Panic {
        Panic { tamable: true, ..Panic::with_cause(speed, cause) }
    }
    pub fn with_cause(speed: f64, cause: PanicCause) -> Panic {
        Panic { cause, ..Panic::new(speed) }
    }

    fn should_panic(&self, m: &Mob, cx: &Cx) -> bool {
        // `getLastDamageSource` is only kept for 40 ticks after the hurt.
        m.last_damage.is_some_and(|d| {
            cx.tick.saturating_sub(m.last_damage_tick) <= 40
                && match self.cause {
                    PanicCause::Any => d.kind.panic_cause(),
                    PanicCause::Environmental => d.kind.panic_environmental(),
                }
        })
    }
}

/// `PanicGoal.lookForWater`.
pub fn look_for_water(m: &Mob, cx: &Cx, xz: i32) -> Option<[i32; 3]> {
    let p = m.block_pos();
    if view::has_shape(cx.view.block(p[0], p[1], p[2])) {
        return None;
    }
    manhattan_find(p, xz, 1, xz, xz + 1 + xz, |q| fluid::of(cx.view.block(q[0], q[1], q[2])).is_water())
}

impl Goal for Panic {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !self.should_panic(m, cx) {
            return false;
        }
        if m.on_fire() {
            if let Some(w) = look_for_water(m, cx, 5) {
                self.target = [w[0] as f64, w[1] as f64, w[2] as f64];
                return true;
            }
        }
        match pos::default_pos(m, cx, 5, 4) {
            Some(p) => {
                self.target = p;
                true
            }
            None => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.ai.nav.done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (t, s) = (self.target, self.speed);
        nav(m, |n, m| n.move_to(m, cx, t, s));
        self.running = true;
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        use super::super::kinds::tame;
        if self.tamable && !tame::unable_to_move_to_owner(m, cx) && tame::should_try_teleport(m, cx) {
            tame::try_teleport_to_owner(m, cx);
        }
    }
    goal_any!();
}

/// Where a strolling mob picks its next spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroll {
    /// `RandomStrollGoal`: anywhere 10 across, 7 up or down.
    Default,
    /// `WaterAvoidingRandomStrollGoal`: dry land, except with this small chance.
    AvoidWater(f32),
}

/// `RandomStrollGoal` and `WaterAvoidingRandomStrollGoal`.
pub struct RandomStroll {
    pub speed: f64,
    pub interval: i32,
    pub check_no_action_time: bool,
    pub kind: Stroll,
    pub force: bool,
    wanted: [f64; 3],
}

impl RandomStroll {
    pub fn new(speed: f64) -> RandomStroll {
        RandomStroll { speed, interval: 120, check_no_action_time: true, kind: Stroll::Default, force: false, wanted: [0.0; 3] }
    }
    pub fn avoiding_water(speed: f64) -> RandomStroll {
        RandomStroll { kind: Stroll::AvoidWater(0.001), ..RandomStroll::new(speed) }
    }
    pub fn avoiding_water_with(speed: f64, probability: f32) -> RandomStroll {
        RandomStroll { kind: Stroll::AvoidWater(probability), ..RandomStroll::new(speed) }
    }
    pub fn interval(mut self, ticks: i32) -> RandomStroll {
        self.interval = ticks;
        self
    }
    pub fn no_action_check(mut self, on: bool) -> RandomStroll {
        self.check_no_action_time = on;
        self
    }

    fn position(&self, m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
        match self.kind {
            Stroll::Default => pos::default_pos(m, cx, 10, 7),
            Stroll::AvoidWater(p) => {
                if m.in_water() {
                    pos::land_pos(m, cx, 15, 7).or_else(|| pos::default_pos(m, cx, 10, 7))
                } else if m.rng.float() >= p {
                    pos::land_pos(m, cx, 10, 7)
                } else {
                    pos::default_pos(m, cx, 10, 7)
                }
            }
        }
    }
}

impl Goal for RandomStroll {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.has_controlling_passenger() {
            return false;
        }
        if !self.force {
            if self.check_no_action_time && m.no_action_time >= 100 {
                return false;
            }
            if m.rng.int(reduced(self.interval)) != 0 {
                return false;
            }
        }
        let Some(p) = self.position(m, cx) else {
            return false;
        };
        self.wanted = p;
        self.force = false;
        true
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.ai.nav.done() && !m.has_controlling_passenger()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (w, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, w, s));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.nav.stop();
    }
    goal_any!();
}

/// What a `LookAtPlayer` goal looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookTarget {
    Player,
    /// Mobs of a type (`types_gen::id`).
    Mob(u16),
    /// Any mob whose type has these base class bits (`types_gen::base`).
    Base(u64),
}

/// `LookAtPlayerGoal`: now and then, watch the nearest player (or mob of a kind).
pub struct LookAtPlayer {
    pub what: LookTarget,
    pub distance: f32,
    pub probability: f32,
    pub only_horizontal: bool,
    look_at: Option<i32>,
    look_time: i32,
}

impl LookAtPlayer {
    pub fn new(what: LookTarget, distance: f32) -> LookAtPlayer {
        LookAtPlayer { what, distance, probability: 0.02, only_horizontal: false, look_at: None, look_time: 0 }
    }
    pub fn players(distance: f32) -> LookAtPlayer {
        LookAtPlayer::new(LookTarget::Player, distance)
    }
    pub fn probability(mut self, p: f32) -> LookAtPlayer {
        self.probability = p;
        self
    }
    pub fn horizontal(mut self) -> LookAtPlayer {
        self.only_horizontal = true;
        self
    }
}

impl Goal for LookAtPlayer {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.rng.float() >= self.probability {
            return false;
        }
        if m.target.is_some() {
            self.look_at = m.target;
        }
        let cond = Targeting::non_combat().range(self.distance as f64);
        let eye = m.eye();
        let what = self.what;
        let found = match what {
            LookTarget::Player => {
                let mut best: Option<(f64, i32)> = None;
                for p in cx.scene.players() {
                    if !cond.test(m, cx, p) {
                        continue;
                    }
                    let d = p.dist_sqr(eye);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, p.id));
                    }
                }
                best.map(|b| b.1)
            }
            _ => {
                let r = self.distance as f64;
                let area = m.bb().inflate(r, 3.0, r);
                let cands: Vec<&Ent> = cx
                    .scene
                    .near(&area)
                    .filter(|e| {
                        !e.player
                            && e.living()
                            && match what {
                                LookTarget::Mob(t) => e.ty == t,
                                LookTarget::Base(b) => super::super::types::get(e.ty).is_a(b),
                                LookTarget::Player => false,
                            }
                    })
                    .collect();
                let mut best: Option<(f64, i32)> = None;
                for e in cands {
                    if !cond.test(m, cx, e) {
                        continue;
                    }
                    let d = e.dist_sqr(eye);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, e.id));
                    }
                }
                best.map(|b| b.1)
            }
        };
        self.look_at = found;
        found.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = self.look_at.and_then(|id| cx.scene.get(id)) else {
            return false;
        };
        if !t.alive() {
            return false;
        }
        let d = self.distance as f64;
        m.dist_sqr(t.pos) <= d * d && self.look_time > 0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.look_time = adjusted(self, 40 + m.rng.int(40));
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.look_at = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = self.look_at.and_then(|id| cx.scene.get(id)) else {
            return;
        };
        if t.alive() {
            let y = if self.only_horizontal { m.eye()[1] } else { t.eye()[1] };
            look_at(m, [t.pos[0], y, t.pos[2]]);
            self.look_time -= 1;
        }
    }
    goal_any!();
}

/// `RandomLookAroundGoal`.
#[derive(Default)]
pub struct RandomLookAround {
    rel: [f64; 2],
    look_time: i32,
}

impl RandomLookAround {
    pub fn new() -> RandomLookAround {
        RandomLookAround::default()
    }
}

impl Goal for RandomLookAround {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.rng.float() < 0.02
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.look_time >= 0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let r = std::f64::consts::TAU * m.rng.double();
        self.rel = [r.cos(), r.sin()];
        self.look_time = 20 + m.rng.int(20);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.look_time -= 1;
        let e = m.eye();
        look_at(m, [m.pos[0] + self.rel[0], e[1], m.pos[2] + self.rel[1]]);
    }
    goal_any!();
}
