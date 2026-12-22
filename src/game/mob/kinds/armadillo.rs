//! Armadillos (vanilla `Armadillo`, `ArmadilloAi`): they roll up when the undead, a sprinting
//! or riding player, or whoever hit them comes near, shed scutes, and give one to a brush.

use super::super::brain::sense::{self, Sense};
use super::super::brain::{self, Activity, Brain, Mem, Run, Status, Val, animal as animals, tasks};
use super::super::data::Value;
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, combat, types};
use super::animal::{ItemRef, ItemTag, animal_interact, baby_dims, drop_gift};
use super::{Behavior, Interact, Kind, own_sound};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::loot::{self, This};
use crate::nbt::{Compound, Tag};

use Status::{Absent, Present};

pub struct Armadillo;
pub static ARMADILLO: Armadillo = Armadillo;

static FOOD: ItemTag = ItemTag::new("armadillo_food");
pub static BRUSH: ItemRef = ItemRef::new("brush");
/// What a brushing wears off the brush.
pub const BRUSH_WEAR: u16 = 16;

/// `ArmadilloState`.
pub mod state {
    pub const IDLE: i32 = 0;
    pub const ROLLING: i32 = 1;
    pub const SCARED: i32 = 2;
    pub const UNROLLING: i32 = 3;
    pub const NAMES: [&str; 4] = ["idle", "rolling", "scared", "unrolling"];
}
/// `animationDuration` of the states.
const ROLL_TICKS: i32 = 10;
const PEEK_TICKS: i32 = 50;
const UNROLL_TICKS: i64 = 30;
/// How long danger is remembered, and how much of that is left once it has gone.
const DANGER_TICKS: i64 = 80;
const DANGER_AROUND: i64 = 75;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// `scuteTime`; None until it is first drawn.
    scute_time: Option<i32>,
    in_state: i32,
    /// Ticks left of a peek out of the shell (Bedrock shows it as a state).
    peek: i32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Armadillo(_)) {
        m.kind = Kind::Armadillo(State::default());
    }
    let Kind::Armadillo(s) = &mut m.kind else { unreachable!() };
    s
}

fn now(m: &Mob) -> i32 {
    m.data.int(meta::ARMADILLO_ARMADILLO_STATE)
}

fn switch(m: &mut Mob, to: i32) {
    if now(m) != to {
        m.data.set(meta::ARMADILLO_ARMADILLO_STATE, Value::Int(to));
        st(m).in_state = 0;
    }
}

/// `isScared`: rolled up, or on the way in or out.
pub fn scared(m: &Mob) -> bool {
    now(m) != state::IDLE
}

/// `pickNextScuteDropTime`: five to ten minutes.
fn next_scute(m: &mut Mob) -> i32 {
    m.rng.int(6000) + 6000
}

/// `canStayRolledUp`.
fn can_stay_rolled_up(m: &Mob) -> bool {
    !m.ai.mind.has(Mem::IsPanicking) && !m.in_liquid() && m.leash.is_none() && m.vehicle.is_none() && m.passengers.is_empty()
}

fn stirs(m: &Mob, cx: &mut Cx, event: GameEvent) {
    cx.push(Action::GameEvent { event, pos: m.pos, by: Some(m.id), state: None });
}

/// `rollUp`.
fn roll_up(m: &mut Mob, cx: &mut Cx) {
    if scared(m) {
        return;
    }
    // stopInPlace
    m.ai.nav.stop();
    (m.xxa, m.yya, m.speed) = (0.0, 0.0, 0.0);
    m.vel = [0.0; 3];
    m.in_love = 0;
    stirs(m, cx, GameEvent::EntityAction);
    combat::make_sound(m, cx, "entity.armadillo.roll", "");
    switch(m, state::ROLLING);
}

/// `rollOut`.
fn roll_out(m: &mut Mob, cx: &mut Cx) {
    if scared(m) {
        stirs(m, cx, GameEvent::EntityAction);
        combat::make_sound(m, cx, "entity.armadillo.unroll_finish", "");
        switch(m, state::IDLE);
    }
}

/// `isScaredBy`.
fn scared_by(m: &Mob, e: &Ent) -> bool {
    let mut near = m.bb();
    for (i, by) in [7.0, 2.0, 7.0].into_iter().enumerate() {
        near.min[i] -= by;
        near.max[i] += by;
    }
    near.intersects(&e.bb)
        && (types::is(e.ty, "undead")
            || m.last_hurt_by_mob == Some(e.id)
            || (e.player && !e.has(Ent::SPECTATOR) && (e.has(Ent::SPRINTING) || e.vehicle.is_some())))
}

/// `SensorType.ARMADILLO_SCARE_DETECTED` (a `MobSensor`).
struct Danger;

impl Sense for Danger {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestLivingEntities, Mem::DangerDetectedRecently]
    }
    fn scan_rate(&self) -> i32 {
        5
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !can_stay_rolled_up(m) {
            m.ai.mind.erase(Mem::DangerDetectedRecently);
        } else if m.ai.mind.entities(Mem::NearestLivingEntities).iter().any(|&id| cx.scene.get(id).is_some_and(|e| scared_by(m, e))) {
            m.ai.mind.set_for(Mem::DangerDetectedRecently, Val::Bool(true), DANGER_TICKS);
        }
    }
}

/// `ArmadilloBallUp`: rolled up until the danger has been gone for a while, peeking out of
/// the shell now and then.
#[derive(Default)]
struct BallUp {
    next_peek: i32,
    danger_was_around: bool,
}

impl BallUp {
    fn pick(m: &mut Mob) -> i32 {
        PEEK_TICKS + m.rng.range(100, 400)
    }
}

impl Run for BallUp {
    fn conds(&self) -> &[(Mem, Status)] {
        &[]
    }
    fn duration(&self) -> (i32, i32) {
        (6000, 6000)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.on_ground && !m.in_liquid()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        scared(m)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        roll_up(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !can_stay_rolled_up(m) {
            roll_out(m, cx);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.next_peek = (self.next_peek - 1).max(0);
        // shouldSwitchToScaredState
        if now(m) == state::ROLLING && st(m).in_state > ROLL_TICKS {
            switch(m, state::SCARED);
            if m.on_ground {
                cx.push(own_sound(m, "entity.armadillo.land", "", 1.0, 1.0));
            }
            return;
        }
        // (No memory left counts as forever.)
        let left = m.ai.mind.ttl(Mem::DangerDetectedRecently);
        let around = left > DANGER_AROUND;
        if around != self.danger_was_around {
            self.next_peek = BallUp::pick(m);
        }
        self.danger_was_around = around;
        match now(m) {
            state::SCARED => {
                if self.next_peek == 0 && m.on_ground && around {
                    cx.push(Action::EntityEvent { id: m.id, event: 64 });
                    st(m).peek = PEEK_TICKS;
                    self.next_peek = BallUp::pick(m);
                }
                if left < UNROLL_TICKS {
                    cx.push(own_sound(m, "entity.armadillo.unroll_start", "", 1.0, 1.0));
                    switch(m, state::UNROLLING);
                }
            }
            state::UNROLLING if left > UNROLL_TICKS => switch(m, state::SCARED),
            _ => {}
        }
    }
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(animals::food_temptations()).sensor(sense::Adult).sensor(Danger);
    // `ArmadilloPanic`: only fire, lava and the like make it run; otherwise it rolls up.
    let mut panic = animals::AnimalPanic::new(2.0);
    panic.cause = |_, kind| kind.panic_environmental();
    panic.on_start = roll_out;
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::swim(0.8),
            panic.task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink_if(|m| !scared(m)),
            animals::count_down(Mem::TemptationCooldownTicks),
            animals::count_down(Mem::GazeCooldownTicks),
            // `ARMADILLO_ROLLING_OUT`
            brain::one_shot(&[(Mem::DangerDetectedRecently, Absent)], |m, cx| {
                let was = scared(m);
                roll_out(m, cx);
                was
            }),
        ],
    );
    b.activity_with(
        Activity::Idle,
        vec![
            (0, tasks::look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player)),
            (1, tasks::animal_make_love(ty::ARMADILLO, 1.0, 1)),
            (
                2,
                brain::run_one(vec![
                    (animals::follow_temptation_to(|_| 1.25, |m| if m.is_baby() { 1.0 } else { 2.0 }, false), 1),
                    (tasks::baby_follow_adult((5, 16), 1.25), 1),
                ]),
            ),
            (3, animals::random_look_around((150, 250), 30.0, 0.0, 0.0)),
            (
                4,
                brain::run_one_if(
                    &[(Mem::WalkTarget, Absent)],
                    vec![(tasks::random_stroll(1.0), 1), (tasks::walk_to_look_target_if(|_| true, |_| 1.0, 3), 1), (brain::do_nothing(30, 60), 1)],
                ),
            ),
        ],
        &[],
        &[],
    );
    b.activity_with(
        Activity::Panic,
        vec![(0, brain::timed(BallUp::default()))],
        &[(Mem::DangerDetectedRecently, Present), (Mem::IsPanicking, Absent)],
        &[],
    );
    b.install(m);
}

/// `brushOffScute`: with a brush in hand or in a dispenser, an adult gives a scute.
pub fn brush(m: &mut Mob, cx: &mut Cx, tool: &ItemStack) -> bool {
    if m.is_baby() {
        return false;
    }
    let mut this = This::default();
    m.b.loot_this(m, &mut this);
    let ctx = loot::Ctx { tool: Some(tool), origin: Some(m.pos), this: Some(&this), random: cx.scene.loot_dice(0), ..Default::default() };
    for s in loot::roll("brush/armadillo", &ctx) {
        combat::drop_item(m, cx, s);
    }
    cx.push(own_sound(m, "entity.armadillo.brush", "mob.armadillo.brush", 1.0, 1.0));
    stirs(m, cx, GameEvent::EntityInteract);
    true
}

impl Behavior for Armadillo {
    fn create(&self, m: &mut Mob) {
        m.ai.nav.can_float = true;
        let first = next_scute(m);
        st(m).scute_time = Some(first);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Panic, Activity::Idle]);
        if !m.alive() {
            return;
        }
        let left = match st(m).scute_time {
            Some(t) => t - 1,
            None => next_scute(m),
        };
        st(m).scute_time = Some(left);
        if left <= 0 && cx.mob_drops {
            drop_gift(m, cx, "gameplay/armadillo_shed");
            let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
            cx.push(own_sound(m, "entity.armadillo.scute_drop", "mob.armadillo.scute_drop", 1.0, pitch));
            stirs(m, cx, GameEvent::EntityPlace);
            st(m).scute_time = Some(next_scute(m));
        }
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        let curled = scared(m);
        if curled {
            m.head_yaw = m.body_yaw;
        }
        let s = st(m);
        s.in_state += 1;
        s.peek = if curled { (s.peek - 1).max(0) } else { 0 };
        let peeking = s.peek > 0;
        m.data.set_attack_pose(peeking as u8, false, 0);
    }
    // A baby has its own size (`BABY_DIMENSIONS`).
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.42, 0.39, 0.21875))
    }
    fn max_head_y_rot(&self, m: &Mob) -> i32 {
        if scared(m) { 0 } else { 32 }
    }
    fn turns_body(&self, m: &Mob) -> bool {
        !scared(m)
    }
    /// The shell takes half of a blow, and a point more.
    fn on_hurt(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage, amount: f32) -> Option<f32> {
        Some(if scared(m) { (amount - 1.0) / 2.0 } else { amount })
    }
    fn took_damage(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {
        if m.no_ai || m.health <= 0.0 || m.dead {
            return;
        }
        if d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(Ent::living) {
            m.ai.mind.set_for(Mem::DangerDetectedRecently, Val::Bool(true), DANGER_TICKS);
            if can_stay_rolled_up(m) {
                roll_up(m, cx);
            }
        } else if d.kind.panic_environmental() {
            roll_out(m, cx);
        }
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if BRUSH.is(item.id) && brush(m, cx, item) {
            return Interact::Damage(BRUSH_WEAR);
        }
        if scared(m) { Interact::Pass } else { animal_interact(m, cx, player, item) }
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.in_love <= 0 && !scared(m)
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        combat::make_sound(m, cx, "entity.armadillo.eat", "");
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        combat::mob_sound(m, cx, "entity.armadillo.step", "step", 0.15, 1.0);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if scared(m) { ("", "") } else { ("entity.armadillo.ambient", "ambient") }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        if scared(m) { ("entity.armadillo.hurt_reduced", "hurt.reduced") } else { ("entity.armadillo.hurt", "hurt") }
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.armadillo.death", "death")
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("state", Tag::String(state::NAMES[now(m).clamp(0, 3) as usize].into()));
        if let Kind::Armadillo(State { scute_time: Some(t), .. }) = &m.kind {
            c.insert("scute_time", Tag::Int(*t));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let saved = match c.get("state") {
            Some(Tag::String(s)) => state::NAMES.iter().position(|n| n == s).unwrap_or(0),
            _ => 0,
        };
        switch(m, saved as i32);
        if let Some(t) = c.get("scute_time").and_then(Tag::as_i64) {
            st(m).scute_time = Some(t as i32);
        }
    }
}
