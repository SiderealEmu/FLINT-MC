//! The behaviours the newer animals share (camels, goats, frogs, axolotls, sniffers,
//! nautiluses...): swimming up, panicking, walking after the player who holds their food,
//! cooldowns and looking around.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::sense::Sense;
use super::{Run, Task, one_shot, timed};
use crate::game::mob::goals::{Targeting, manhattan_find, nav_of, pos};
use crate::game::mob::motion::view_vector;
use crate::game::mob::scene::Ent;
use crate::game::mob::types_gen::attr;
use crate::game::mob::{Cx, Mob, view};
use crate::game::{DamageKind, ItemStack};

use Status::{Absent, Present, Registered};

// ----- the food sensor -----

/// `TemptingSensor`: the nearest player within the mob's tempt range (walls do not hide
/// them) holding something the test likes in either hand, in TEMPTING_PLAYER.
#[derive(Clone)]
pub struct Tempting(pub fn(&Mob, &ItemStack) -> bool);

/// `TemptingSensor.forAnimal`: what the animal eats.
pub fn food_temptations() -> Tempting {
    Tempting(|m, item| m.b.is_food(m, item))
}

impl Sense for Tempting {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::TemptingPlayer]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let cond = Targeting::non_combat().ignore_line_of_sight().range(m.attr(attr::TEMPT_RANGE));
        let mut best: Option<(f64, i32)> = None;
        for p in cx.scene.players().filter(|p| !p.has(Ent::SPECTATOR)) {
            let likes = p.hands.iter().any(|&h| h != 0 && (self.0)(m, &ItemStack::new(h, 1)));
            if !likes || m.passengers.contains(&p.id) || !cond.test(m, cx, p) {
                continue;
            }
            let d = m.dist_sqr(p.pos);
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, p.id));
            }
        }
        m.ai.mind.set_opt(Mem::TemptingPlayer, best.map(|b| Val::Entity(b.1)));
    }
}

// ----- core behaviours -----

/// `Swim`: keep its head above water (and lava).
pub fn swim(chance: f32) -> Box<dyn Task> {
    swim_if(chance, |_| true)
}

/// The same, only while `can` holds.
pub fn swim_if(chance: f32, can: fn(&Mob) -> bool) -> Box<dyn Task> {
    #[derive(Clone)]
    struct Swim(f32, fn(&Mob) -> bool);
    impl Run for Swim {
        fn conds(&self) -> &[(Mem, Status)] {
            &[]
        }
        fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
            self.1(m) && (m.floats() || m.in_lava())
        }
        fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
            self.can_start(m, cx)
        }
        fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
            if m.rng.float() < self.0 {
                m.ai.jump.jump();
            }
        }
    }
    timed(Swim(chance, can))
}

/// `AnimalPanic`: hurt by something frightening, it runs from spot to spot for five to six
/// seconds, to water when it burns. IS_PANICKING holds meanwhile.
#[derive(Clone)]
pub struct AnimalPanic {
    pub speed: f32,
    /// `panicCausingDamageTypes`: the kinds of damage it runs from.
    pub cause: fn(&Mob, DamageKind) -> bool,
    /// `positionGetter`: where to run.
    pub spot: fn(&mut Mob, &Cx) -> Option<[f64; 3]>,
    /// More that must hold to start, and what happens first when it does (overrides of
    /// `checkExtraStartConditions` and `start`).
    pub can_start: fn(&Mob, &Cx) -> bool,
    pub on_start: fn(&mut Mob, &mut Cx),
}

impl AnimalPanic {
    /// `new AnimalPanic(speedMultiplier)`.
    pub fn new(speed: f32) -> AnimalPanic {
        AnimalPanic { speed, cause: |_, kind| kind.panic_cause(), spot: |m, cx| pos::land_pos(m, cx, 5, 4), can_start: |_, _| true, on_start: |_, _| {} }
    }
    pub fn task(self) -> Box<dyn Task> {
        timed(self)
    }
}

/// The spots of `new AnimalPanic(speedMultiplier, flyHeight)` with height 0, for mobs that
/// fly or swim: ahead of them, in the air or the water.
pub fn fly_spot(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
    let v = view_vector(m.pitch, m.yaw);
    pos::air_and_water(m, cx, 5, 4, 0, v[0], v[2], std::f64::consts::FRAC_PI_2)
}

/// `RandomStroll.fly(speed)`.
pub fn random_flight(speed: f32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let v = view_vector(m.pitch, m.yaw);
        let to = pos::air_and_water(m, cx, 10, 7, -2, v[0], v[2], std::f64::consts::FRAC_PI_2);
        m.ai.mind.set_opt(Mem::WalkTarget, to.map(|p| Val::Walk(WalkTarget::point(p, speed, 0))));
        true
    })
}

/// `AnimalPanic.lookForWater`: water within 5 blocks; a mob nearly two blocks wide wants
/// two by two of it.
fn look_for_water(m: &Mob, cx: &Cx) -> Option<[i32; 3]> {
    let p = m.block_pos();
    if view::has_shape(cx.view.block(p[0], p[1], p[2])) {
        return None;
    }
    let water = |x: i32, y: i32, z: i32| pos::is_water(cx, [x, y, z]);
    let wide = m.width().ceil() as i32 == 2;
    manhattan_find(p, 5, 1, 5, 11, |[x, y, z]| water(x, y, z) && (!wide || (water(x, y, z + 1) && water(x + 1, y, z) && water(x + 1, y, z + 1))))
}

impl Run for AnimalPanic {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsPanicking, Registered), (Mem::HurtBy, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 120)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let hurt = m.ai.mind.has(Mem::HurtBy) && m.last_damage.is_some_and(|d| (self.cause)(m, d.kind));
        (hurt || m.ai.mind.has(Mem::IsPanicking)) && (self.can_start)(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        (self.on_start)(m, cx);
        m.ai.mind.set(Mem::IsPanicking, Val::Bool(true));
        m.ai.mind.erase(Mem::WalkTarget);
        nav_of(m).stop();
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !nav_of(m).done() {
            return;
        }
        let water = if m.on_fire() { look_for_water(m, cx) } else { None };
        let to = match water {
            Some(w) => Some([w[0] as f64 + 0.5, w[1] as f64, w[2] as f64 + 0.5]),
            None => (self.spot)(m, cx),
        };
        if let Some(p) = to {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(p, self.speed, 0)));
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::IsPanicking);
    }
}

/// `CountDownCooldownTicks`: take one off the number a memory holds each tick, and forget
/// it at the end.
pub fn count_down(mem: Mem) -> Box<dyn Task> {
    #[derive(Clone)]
    struct CountDown([(Mem, Status); 1]);
    impl Run for CountDown {
        fn conds(&self) -> &[(Mem, Status)] {
            &self.0
        }
        fn times_out(&self) -> bool {
            false
        }
        fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
            m.ai.mind.int(self.0[0].0).is_some_and(|n| n > 0)
        }
        fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
            let mem = self.0[0].0;
            if let Some(n) = m.ai.mind.int(mem) {
                m.ai.mind.set(mem, Val::Int(n - 1));
            }
        }
        fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
            m.ai.mind.erase(self.0[0].0);
        }
    }
    timed(CountDown([(mem, Present)]))
}

// ----- idling -----

/// `FollowTemptation`: walk after the TEMPTING_PLAYER until within `close_enough` blocks,
/// for as long as they hold the food; afterwards it is not interested for five seconds.
#[derive(Clone)]
pub struct FollowTemptation {
    pub speed: fn(&Mob) -> f32,
    pub close_enough: fn(&Mob) -> f64,
    /// `lookInTheEyes`: go to the height of the player's eyes (swimmers and fliers).
    pub to_eyes: bool,
}

/// `new FollowTemptation(speedModifier)`: up to 2.5 blocks.
pub fn follow_temptation(speed: fn(&Mob) -> f32) -> Box<dyn Task> {
    follow_temptation_to(speed, |_| 2.5, false)
}

pub fn follow_temptation_to(speed: fn(&Mob) -> f32, close_enough: fn(&Mob) -> f64, to_eyes: bool) -> Box<dyn Task> {
    timed(FollowTemptation { speed, close_enough, to_eyes })
}

impl Run for FollowTemptation {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::LookTarget, Registered),
            (Mem::WalkTarget, Registered),
            (Mem::TemptationCooldownTicks, Absent),
            (Mem::TemptingPlayer, Present),
            (Mem::BreedTarget, Absent),
            (Mem::IsPanicking, Absent),
        ]
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        let mind = &m.ai.mind;
        mind.has(Mem::TemptingPlayer) && !mind.has(Mem::BreedTarget) && !mind.has(Mem::IsPanicking)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        // A player who left is forgotten the next time the sensor looks.
        let Some(p) = m.ai.mind.entity(Mem::TemptingPlayer).and_then(|id| cx.scene.get(id)) else { return };
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(p, true)));
        let close = (self.close_enough)(m);
        if m.dist_sqr(p.pos) < close * close {
            m.ai.mind.erase(Mem::WalkTarget);
        } else {
            let to = Tracker::Entity { id: p.id, eye: self.to_eyes, target_eye: self.to_eyes, at: p.pos };
            let speed = (self.speed)(m);
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(to, speed, 2)));
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.set(Mem::TemptationCooldownTicks, Val::Int(100));
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
    }
}

/// `RandomLookAround`: with nothing to look at, look some way within `max_yaw` of ahead,
/// then not again for `interval` ticks (GAZE_COOLDOWN_TICKS).
pub fn random_look_around(interval: (i32, i32), max_yaw: f32, min_pitch: f32, max_pitch: f32) -> Box<dyn Task> {
    #[derive(Clone)]
    struct LookAround {
        interval: (i32, i32),
        max_yaw: f32,
        min_pitch: f32,
        pitch_range: f32,
    }
    impl Run for LookAround {
        fn conds(&self) -> &[(Mem, Status)] {
            &[(Mem::LookTarget, Absent), (Mem::GazeCooldownTicks, Absent)]
        }
        fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
            let pitch = (m.rng.float() * self.pitch_range + self.min_pitch).clamp(-90.0, 90.0);
            let yaw = m.yaw + 2.0 * m.rng.float() * self.max_yaw - self.max_yaw;
            let (e, d) = (m.eye(), view_vector(pitch, yaw));
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::point([e[0] + d[0], e[1] + d[1], e[2] + d[2]])));
            let wait = m.rng.range(self.interval.0, self.interval.1);
            m.ai.mind.set(Mem::GazeCooldownTicks, Val::Int(wait));
        }
    }
    timed(LookAround { interval, max_yaw, min_pitch, pitch_range: max_pitch - min_pitch })
}
