//! Goals almost every mob has: floating, panicking, strolling and looking around.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::nav::look_at;
use super::super::scene::Ent;
use super::super::{Cx, Mob, fluid, view};
use super::{Targeting, manhattan_find, nav, nav_of, pos};
use crate::goal_any;

/// `FloatGoal`: jump to stay at the surface of water (and lava).
#[derive(Clone)]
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
        m.floats() || m.in_lava()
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
#[derive(Clone)]
pub struct Panic {
    pub speed: f64,
    pub cause: PanicCause,
    target: [f64; 3],
    pub running: bool,
    /// `TamableAnimalPanicGoal`: teleport to a far owner while panicking.
    pub tamable: bool,
    /// Which damage counts, when that changes (polar bears: any for a cub, fire and the
    /// like for a grown one).
    cause_of: Option<fn(&Mob) -> PanicCause>,
    /// A `shouldPanic` that also asks this (foxes not while they defend someone).
    only_if: Option<fn(&Mob) -> bool>,
    /// Runs no further, and stops walking, once this holds (a panda that sat down).
    until: Option<fn(&Mob) -> bool>,
    /// Always runs for water this near, burning or not (turtles).
    water: Option<i32>,
    /// What a subclass adds to every tick (rabbits).
    on_tick: Option<fn(&mut Mob)>,
}

impl Panic {
    pub fn new(speed: f64) -> Panic {
        Panic { speed, cause: PanicCause::Any, target: [0.0; 3], running: false, tamable: false, cause_of: None, only_if: None, until: None, water: None, on_tick: None }
    }
    /// `TamableAnimal.TamableAnimalPanicGoal`.
    pub fn tamable(speed: f64, cause: PanicCause) -> Panic {
        Panic { tamable: true, ..Panic::with_cause(speed, cause) }
    }
    pub fn with_cause(speed: f64, cause: PanicCause) -> Panic {
        Panic { cause, ..Panic::new(speed) }
    }
    pub fn cause_of(mut self, f: fn(&Mob) -> PanicCause) -> Panic {
        self.cause_of = Some(f);
        self
    }
    pub fn only_if(mut self, f: fn(&Mob) -> bool) -> Panic {
        self.only_if = Some(f);
        self
    }
    pub fn until(mut self, f: fn(&Mob) -> bool) -> Panic {
        self.until = Some(f);
        self
    }
    pub fn to_water(mut self, range: i32) -> Panic {
        self.water = Some(range);
        self
    }
    pub fn on_tick(mut self, f: fn(&mut Mob)) -> Panic {
        self.on_tick = Some(f);
        self
    }

    fn should_panic(&self, m: &Mob, cx: &Cx) -> bool {
        if self.only_if.is_some_and(|f| !f(m)) {
            return false;
        }
        let cause = self.cause_of.map_or(self.cause, |f| f(m));
        // `getLastDamageSource` is only kept for 40 ticks after the hurt.
        m.last_damage.is_some_and(|d| {
            cx.tick.saturating_sub(m.last_damage_tick) <= 40
                && match cause {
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
        if m.on_fire() || self.water.is_some() {
            if let Some(w) = look_for_water(m, cx, self.water.unwrap_or(5)) {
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
        if self.until.is_some_and(|f| f(m)) {
            nav_of(m).stop();
            return false;
        }
        !nav_of(m).done()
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
        if let Some(f) = self.on_tick {
            f(m);
        }
    }
    goal_any!();
}

/// Where a strolling mob picks its next spot.
#[derive(Clone, Copy, Debug)]
pub enum Stroll {
    /// `RandomStrollGoal`: anywhere 10 across, 7 up or down.
    Default,
    /// `WaterAvoidingRandomStrollGoal`: dry land, except with this small chance.
    AvoidWater(f32),
    /// `ParrotWanderGoal`: a free spot on leaves or logs nearby, else
    /// `WaterAvoidingRandomFlyingGoal` (hovering ahead, or anywhere in air or water).
    Parrot,
    /// A subclass's own `getPosition` (iron golems keep to villages).
    Custom(fn(&mut Mob, &Cx) -> Option<[f64; 3]>),
}

/// `WaterAvoidingRandomFlyingGoal.getPosition`.
pub fn flying_pos(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    // getViewVector(0): only its horizontal part is used.
    let (yaw, pitch) = ((m.yaw as f64).to_radians(), (m.pitch as f64).to_radians());
    let (xd, zd) = ((-yaw).sin() * pitch.cos(), (-yaw).cos() * pitch.cos());
    let half_pi = std::f32::consts::FRAC_PI_2;
    pos::hover(m, cx, 8, 7, xd, zd, half_pi, 3, 1).or_else(|| pos::air_and_water(m, cx, 8, 4, -2, xd, zd, half_pi as f64))
}

/// `ParrotWanderGoal.getTreePos`: the first free two-high spot on leaves or a log within 3
/// across and 6 up or down (x fastest, then y, then z).
fn tree_pos(m: &Mob, cx: &Cx) -> Option<[f64; 3]> {
    use crate::data::blocks::{flag as bflag, registry};
    static LOGS: crate::game::mob::kinds::animal::BlockTag = crate::game::mob::kinds::animal::BlockTag::new("logs");
    static LEAVES: crate::game::mob::kinds::animal::BlockTag = crate::game::mob::kinds::animal::BlockTag::new("leaves");
    let reg = registry();
    let at = m.block_pos();
    let (x0, y0, z0) = ((m.pos[0] - 3.0).floor() as i32, (m.pos[1] - 6.0).floor() as i32, (m.pos[2] - 3.0).floor() as i32);
    let (x1, y1, z1) = ((m.pos[0] + 3.0).floor() as i32, (m.pos[1] + 6.0).floor() as i32, (m.pos[2] + 3.0).floor() as i32);
    let air = |x: i32, y: i32, z: i32| reg.info(cx.view.block(x, y, z)).has(bflag::AIR);
    for z in z0..=z1 {
        for y in y0..=y1 {
            for x in x0..=x1 {
                if [x, y, z] == at {
                    continue;
                }
                let below = reg.block_index(cx.view.block(x, y - 1, z));
                if (LEAVES.has(below) || LOGS.has(below)) && air(x, y, z) && air(x, y + 1, z) {
                    return Some([x as f64 + 0.5, y as f64, z as f64 + 0.5]);
                }
            }
        }
    }
    None
}

/// `RandomStrollGoal` and `WaterAvoidingRandomStrollGoal`.
#[derive(Clone)]
pub struct RandomStroll {
    pub speed: f64,
    pub interval: i32,
    pub check_no_action_time: bool,
    pub kind: Stroll,
    pub force: bool,
    /// A subclass's extra test, checked before anything else in `canUse`
    /// (`MoveBackToVillageGoal`: only outside a village).
    pub only_if: Option<fn(&Mob, &Cx) -> bool>,
    /// `setFlags`.
    pub flags: u8,
    wanted: [f64; 3],
}

impl RandomStroll {
    pub fn new(speed: f64) -> RandomStroll {
        RandomStroll { speed, interval: 120, check_no_action_time: true, kind: Stroll::Default, force: false, only_if: None, flags: flag::MOVE, wanted: [0.0; 3] }
    }
    pub fn avoiding_water(speed: f64) -> RandomStroll {
        RandomStroll { kind: Stroll::AvoidWater(0.001), ..RandomStroll::new(speed) }
    }
    /// `ParrotWanderGoal`.
    pub fn parrot(speed: f64) -> RandomStroll {
        RandomStroll { kind: Stroll::Parrot, ..RandomStroll::new(speed) }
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
    /// A stroll whose spot a subclass picks.
    pub fn custom(speed: f64, position: fn(&mut Mob, &Cx) -> Option<[f64; 3]>) -> RandomStroll {
        RandomStroll { kind: Stroll::Custom(position), ..RandomStroll::new(speed) }
    }
    /// `setFlags`: what the stroll keeps other goals from doing.
    pub fn flags(mut self, flags: u8) -> RandomStroll {
        self.flags = flags;
        self
    }
    pub fn only_if(mut self, test: fn(&Mob, &Cx) -> bool) -> RandomStroll {
        self.only_if = Some(test);
        self
    }

    fn position(&self, m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
        match self.kind {
            Stroll::Default => pos::default_pos(m, cx, 10, 7),
            Stroll::Custom(f) => f(m, cx),
            Stroll::Parrot => {
                let mut p = None;
                if m.in_water() {
                    p = pos::land_pos(m, cx, 15, 15);
                }
                if m.rng.float() >= 0.001 {
                    p = tree_pos(m, cx);
                }
                p.or_else(|| flying_pos(m, cx))
            }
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
        self.flags
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.only_if.is_some_and(|f| !f(m, cx)) {
            return false;
        }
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
        !nav_of(m).done() && !m.has_controlling_passenger()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (w, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, w, s));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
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
#[derive(Clone)]
pub struct LookAtPlayer {
    pub what: LookTarget,
    pub distance: f32,
    pub probability: f32,
    pub only_horizontal: bool,
    /// Only while this holds (`FoxLookAtPlayerGoal`).
    pub only_if: Option<fn(&Mob) -> bool>,
    look_at: Option<i32>,
    look_time: i32,
}

impl LookAtPlayer {
    pub fn new(what: LookTarget, distance: f32) -> LookAtPlayer {
        LookAtPlayer { what, distance, probability: 0.02, only_horizontal: false, only_if: None, look_at: None, look_time: 0 }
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
    pub fn only_if(mut self, f: fn(&Mob) -> bool) -> LookAtPlayer {
        self.only_if = Some(f);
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
                    .near_of(
                        &area,
                        match what {
                            LookTarget::Mob(t) => Kinds::One(t),
                            LookTarget::Base(b) => Kinds::Is(b),
                            LookTarget::Player => Kinds::One(super::super::types_gen::id::PLAYER),
                        },
                    )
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
        found.is_some() && self.only_if.is_none_or(|f| f(m))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.only_if.is_some_and(|f| !f(m)) {
            return false;
        }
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
#[derive(Clone, Default)]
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

/// `FollowMobGoal`: keep near some other kind of mob (parrots flock around anything).
#[derive(Clone)]
pub struct FollowMob {
    speed: f64,
    stop_distance: f32,
    area: f32,
    following: Option<i32>,
    recalc: i32,
    old_water_cost: f32,
}

impl FollowMob {
    pub fn new(speed: f64, stop_distance: f32, area: f32) -> FollowMob {
        FollowMob { speed, stop_distance, area, following: None, recalc: 0, old_water_cost: 0.0 }
    }
}

impl Goal for FollowMob {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let a = self.area as f64;
        let area = m.bb().inflate(a, a, a);
        // Any mob of another kind (vanilla compares classes), in the order found.
        let found = cx.scene.near(&area).find(|e| e.id != m.id && !e.player && super::super::types::get(e.ty).is_a(super::super::types_gen::base::MOB) && e.ty != m.ty && e.bb.intersects(&area) && !e.has(Ent::INVISIBLE));
        self.following = found.map(|e| e.id);
        self.following.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(e) = self.following.and_then(|id| cx.scene.get(id)) else { return false };
        let s = self.stop_distance as f64;
        !nav_of(m).done() && m.dist_sqr(e.pos) > s * s
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        use super::super::blocks::PathType;
        self.recalc = 0;
        self.old_water_cost = m.ai.malus(PathType::Water);
        m.ai.set_malus(PathType::Water, 0.0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        use super::super::blocks::PathType;
        self.following = None;
        nav_of(m).stop();
        m.ai.set_malus(PathType::Water, self.old_water_cost);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(e) = self.following.and_then(|id| cx.scene.get(id)).cloned() else { return };
        if m.leash.is_some() {
            return;
        }
        let max_x = m.b.max_head_x_rot(m) as f32;
        m.ai.look.set_with(e.eye(), 10.0, max_x);
        self.recalc -= 1;
        if self.recalc > 0 {
            return;
        }
        self.recalc = adjusted(self, 10);
        let d = m.dist_sqr(e.pos);
        let s = self.stop_distance as f64;
        if d > s * s {
            let (p, sp) = (e.pos, self.speed);
            nav(m, |n, m| n.move_to_entity(m, cx, p, sp));
        } else {
            nav_of(m).stop();
            // Vanilla compares with the stop distance itself, not its square: too close,
            // so step back. (Its other case, standing exactly where the other mob looks,
            // never happens.)
            if d <= s {
                let (dx, dz) = (e.pos[0] - m.pos[0], e.pos[2] - m.pos[2]);
                let to = [m.pos[0] - dx, m.pos[1], m.pos[2] - dz];
                let sp = self.speed;
                nav(m, |n, m| n.move_to(m, cx, to, sp));
            }
        }
    }
    goal_any!();
}
