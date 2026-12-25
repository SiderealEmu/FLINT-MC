//! Sniffers (vanilla `Sniffer`, `SnifferAi`): they scent and sniff about, walk to a spot
//! they can dig, and dig up torchflower seeds and pitcher pods. Two in love lay an egg (the
//! egg block is not here: it is a block).
//!
//! They think with a brain (see `brain`): dig, else walk to where they smelled something,
//! else idle.

use crate::game::mob::drops::{self, About};
use super::super::brain::memory::GlobalPos;
use super::super::brain::{self, Activity, Brain, Mem, Run, Status, Val, WalkTarget, animal as animals, sense, tasks};
use super::super::data::Value;
use super::super::goals::{self, pos};
use super::super::motion::{self, view_vector};
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, combat};
use super::animal::{BlockTag, ItemRef, ItemTag, PARENT_AGE_AFTER_BREEDING, animal_interact};
use super::{Behavior, Interact};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::PathType;

use Status::{Absent, Present};

pub struct Sniffer;
pub static SNIFFER: Sniffer = Sniffer;

static FOOD: ItemTag = ItemTag::new("sniffer_food");
static EGG: ItemRef = ItemRef::new("sniffer_egg");
static DIGGABLE: BlockTag = BlockTag::new("sniffer_diggable_block");

/// It lays an egg.
pub fn lay_egg(m: &mut Mob, cx: &mut Cx) {
    let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 0.5;
    combat::mob_sound(m, cx, "block.sniffer_egg.plop", "plop", 1.0, pitch);
    combat::drop_item(m, cx, ItemStack::new(EGG.id(), 1));
}

/// `Sniffer.State`, by its number.
pub mod state {
    pub const IDLING: i32 = 0;
    pub const FEELING_HAPPY: i32 = 1;
    pub const SCENTING: i32 = 2;
    pub const SNIFFING: i32 = 3;
    pub const SEARCHING: i32 = 4;
    pub const DIGGING: i32 = 5;
    pub const RISING: i32 = 6;
}

pub fn state_of(m: &Mob) -> i32 {
    m.data.get(meta::SNIFFER_STATE).as_int()
}

/// `transitionTo`.
fn transition_to(m: &mut Mob, cx: &mut Cx, to: i32) {
    match to {
        state::FEELING_HAPPY => combat::mob_sound(m, cx, "entity.sniffer.happy", "", 1.0, 1.0),
        state::SCENTING => {
            let pitch = if m.is_baby() { 1.3 } else { 1.0 };
            combat::mob_sound(m, cx, "entity.sniffer.scenting", "", 1.0, pitch);
        }
        state::SNIFFING => combat::mob_sound(m, cx, "entity.sniffer.sniffing", "", 1.0, 1.0),
        state::RISING => combat::mob_sound(m, cx, "entity.sniffer.digging_stop", "", 1.0, 1.0),
        state::DIGGING => {
            m.data.set_int(meta::SNIFFER_DROP_SEED_AT_TICK, m.age as i32 + 120);
            cx.push(Action::EntityEvent { id: m.id, event: 63 });
        }
        _ => {}
    }
    m.data.set(meta::SNIFFER_STATE, Value::Int(to));
}

/// `SnifferAi.resetSniffing`.
fn reset_sniffing(m: &mut Mob, cx: &mut Cx) {
    m.ai.mind.erase(Mem::SnifferDigging);
    m.ai.mind.erase(Mem::SnifferSniffingTarget);
    transition_to(m, cx, state::IDLING);
}

fn is_tempted(m: &Mob) -> bool {
    m.ai.mind.has(Mem::TemptingPlayer)
}

fn is_panicking(m: &Mob) -> bool {
    m.ai.mind.has(Mem::IsPanicking)
}

fn can_sniff(m: &Mob) -> bool {
    !is_tempted(m) && !is_panicking(m) && !m.in_water() && m.in_love <= 0 && m.on_ground && m.vehicle.is_none() && m.leash.is_none()
}

/// `getHeadBlock`: the block its nose is in, 2.25 blocks ahead.
fn head_block(m: &Mob) -> [i32; 3] {
    let v = view_vector(m.pitch, m.yaw);
    [(m.pos[0] + v[0] * 2.25).floor() as i32, (m.pos[1] + 0.2_f32 as f64).floor() as i32, (m.pos[2] + v[2] * 2.25).floor() as i32]
}

/// `canDig()`: with its nose over a block it can dig.
fn can_dig_here(m: &mut Mob, cx: &Cx) -> bool {
    if is_panicking(m) || is_tempted(m) || m.is_baby() || m.in_water() || !m.on_ground || m.vehicle.is_some() {
        return false;
    }
    let [x, y, z] = head_block(m);
    can_dig(m, cx, [x, y - 1, z])
}

/// `canDig(BlockPos)`: diggable, not dug lately, and within its reach.
fn can_dig(m: &mut Mob, cx: &Cx, p: [i32; 3]) -> bool {
    if !DIGGABLE.has(registry().block_index(cx.view.block(p[0], p[1], p[2]))) {
        return false;
    }
    if m.ai.mind.globals(Mem::SnifferExploredPositions).iter().any(|(dim, at)| *at == p && **dim == *cx.dim.name) {
        return false;
    }
    goals::nav(m, |n, m| n.create_path(m, cx, p, 1)).is_some_and(|p| p.reached)
}

/// `calculateDigPosition`.
fn find_dig_position(m: &mut Mob, cx: &Cx) -> Option<[i32; 3]> {
    (0..5).find_map(|i| {
        let p = pos::land_pos(m, cx, 10 + 2 * i, 3)?;
        let p = [p[0].floor() as i32, p[1].floor() as i32 - 1, p[2].floor() as i32];
        (cx.view.border().contains_block(p) && can_dig(m, cx, p)).then_some(p)
    })
}

/// `storeExploredPosition`: the last 21 spots it dug are left alone.
fn store_explored(m: &mut Mob, cx: &Cx, p: [i32; 3]) {
    let mut list: Vec<GlobalPos> = m.ai.mind.globals(Mem::SnifferExploredPositions).iter().take(20).cloned().collect();
    list.insert(0, (cx.dim.name.into(), p));
    m.ai.mind.set(Mem::SnifferExploredPositions, Val::Globals(list));
}

/// `dropSeed`: what it dug up lies at its nose.
fn drop_seed(m: &mut Mob, cx: &mut Cx) {
    if m.data.int(meta::SNIFFER_DROP_SEED_AT_TICK) != m.age as i32 {
        return;
    }
    let at = head_block(m).map(|v| v as f64);
    drops::roll(m, cx, "gameplay/sniffer_digging", About::Gift, move |_, cx, got| {
        for stack in got {
            cx.push(Action::DropItem { pos: at, stack, vel: None });
        }
    });
    combat::mob_sound(m, cx, "entity.sniffer.drop_seed", "", 1.0, 1.0);
}

/// Another behaviour with `resetSniffing` before its start (the overrides in
/// `SnifferAi.initIdleActivity`).
#[derive(Clone)]
struct ResetFirst<R>(R);

impl<R: Run> Run for ResetFirst<R> {
    fn conds(&self) -> &[(Mem, Status)] {
        self.0.conds()
    }
    fn duration(&self) -> (i32, i32) {
        self.0.duration()
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_start(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        reset_sniffing(m, cx);
        self.0.start(m, cx);
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn times_out(&self) -> bool {
        self.0.times_out()
    }
}

/// `SnifferAi.Digging`.
#[derive(Clone)]
struct Digging;

impl Run for Digging {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsPanicking, Absent), (Mem::WalkTarget, Absent), (Mem::SnifferDigging, Present), (Mem::SniffCooldown, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (160, 180)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        can_sniff(m)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::SnifferDigging) && can_dig_here(m, cx) && m.in_love <= 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::DIGGING);
    }
    fn ended(&mut self, m: &mut Mob, cx: &mut Cx, timed_out: bool) {
        if timed_out {
            m.ai.mind.set_for(Mem::SniffCooldown, Val::Unit, 9600);
        } else {
            reset_sniffing(m, cx);
        }
    }
}

/// `SnifferAi.FinishedDigging`: it gets up again.
#[derive(Clone)]
struct FinishedDigging;

impl Run for FinishedDigging {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsPanicking, Absent), (Mem::WalkTarget, Absent), (Mem::SnifferDigging, Present), (Mem::SniffCooldown, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (40, 40)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::SnifferDigging)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::RISING);
    }
    fn ended(&mut self, m: &mut Mob, cx: &mut Cx, timed_out: bool) {
        transition_to(m, cx, state::IDLING);
        if timed_out {
            // Vanilla remembers the block it stands on, not the one it dug.
            let p = motion::on_pos(m, cx.view, 1.0e-5);
            store_explored(m, cx, p);
        }
        m.ai.mind.erase(Mem::SnifferDigging);
        m.ai.mind.set(Mem::SnifferHappy, Val::Bool(true));
    }
}

/// `SnifferAi.FeelingHappy`.
#[derive(Clone)]
struct FeelingHappy;

impl Run for FeelingHappy {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::SnifferHappy, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (40, 100)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::FEELING_HAPPY);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::IDLING);
        m.ai.mind.erase(Mem::SnifferHappy);
    }
}

/// `SnifferAi.Scenting`: nose up in the wind.
#[derive(Clone)]
struct Scenting;

impl Run for Scenting {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsPanicking, Absent), (Mem::SnifferDigging, Absent), (Mem::SnifferSniffingTarget, Absent), (Mem::SnifferHappy, Absent), (Mem::BreedTarget, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (40, 80)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !is_tempted(m)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::SCENTING);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::IDLING);
    }
}

/// `SnifferAi.Sniffing`: afterwards it knows where to dig, if there is such a place.
#[derive(Clone)]
struct Sniffing;

impl Run for Sniffing {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Absent), (Mem::SnifferSniffingTarget, Absent), (Mem::SniffCooldown, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (40, 80)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.is_baby() && can_sniff(m)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        can_sniff(m)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::SNIFFING);
    }
    fn ended(&mut self, m: &mut Mob, cx: &mut Cx, timed_out: bool) {
        transition_to(m, cx, state::IDLING);
        if !timed_out {
            return;
        }
        if let Some(p) = find_dig_position(m, cx) {
            m.ai.mind.set(Mem::SnifferSniffingTarget, Val::Pos(p));
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(brain::Tracker::block(p), 1.25, 0)));
        }
    }
}

/// `SnifferAi.Searching`: nose to the ground on the way there.
#[derive(Clone)]
struct Searching;

impl Run for Searching {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Present), (Mem::IsPanicking, Absent), (Mem::SnifferSniffingTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (600, 600)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        can_sniff(m)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !can_sniff(m) {
            transition_to(m, cx, state::IDLING);
            return false;
        }
        match (m.ai.mind.walk_target(), m.ai.mind.pos(Mem::SnifferSniffingTarget)) {
            (Some(w), Some(p)) => w.target.block_pos(cx) == p,
            _ => false,
        }
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        transition_to(m, cx, state::SEARCHING);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if can_dig_here(m, cx) && can_sniff(m) {
            m.ai.mind.set(Mem::SnifferDigging, Val::Bool(true));
        }
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::SnifferSniffingTarget);
    }
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.memories(&[Mem::SnifferExploredPositions]);
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(sense::Players).sensor(animals::food_temptations());
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::swim(0.8),
            animals::AnimalPanic { on_start: reset_sniffing, ..animals::AnimalPanic::new(2.0) }.task(),
            tasks::move_to_target_sink_for(500, 700),
            animals::count_down(Mem::TemptationCooldownTicks),
        ],
    );
    b.activity_with(
        Activity::Sniff,
        vec![(0, brain::timed(Searching))],
        &[(Mem::IsPanicking, Absent), (Mem::SnifferSniffingTarget, Present), (Mem::WalkTarget, Present)],
        &[],
    );
    b.activity_with(
        Activity::Dig,
        vec![(0, brain::timed(Digging)), (0, brain::timed(FinishedDigging))],
        &[(Mem::IsPanicking, Absent), (Mem::WalkTarget, Absent), (Mem::SnifferDigging, Present)],
        &[],
    );
    let follow = animals::FollowTemptation { speed: |_| 1.25, close_enough: |m| if m.is_baby() { 2.5 } else { 3.5 }, to_eyes: false };
    b.activity_with(
        Activity::Idle,
        vec![
            (0, brain::timed(ResetFirst(tasks::MakeLove::new(ty::SNIFFER, 1.0, 2)))),
            (1, brain::timed(ResetFirst(follow))),
            (2, tasks::look_at_target_sink(45, 90)),
            (3, brain::timed(FeelingHappy)),
            (
                4,
                brain::run_one(vec![
                    (tasks::walk_to_look_target_if(|_| true, |_| 1.0, 3), 2),
                    (brain::timed(Scenting), 1),
                    (brain::timed(Sniffing), 1),
                    (tasks::look_at_entity_if(|e| e.player, 6.0), 1),
                    (tasks::random_stroll(1.0), 1),
                    (brain::do_nothing(5, 20), 2),
                ]),
            ),
        ],
        &[(Mem::SnifferDigging, Absent)],
        &[],
    );
    b.install(m);
}

/// In these states it takes a mate.
fn free_to_mate(m: &Mob) -> bool {
    matches!(state_of(m), state::IDLING | state::SCENTING | state::FEELING_HAPPY)
}

impl Behavior for Sniffer {
    fn create(&self, m: &mut Mob) {
        m.data.set(meta::SNIFFER_STATE, Value::Int(state::IDLING));
        m.ai.nav.can_float = true;
        m.ai.set_malus(PathType::Water, -1.0);
        m.ai.set_malus(PathType::OnTopOfPowderSnow, -1.0);
        m.ai.set_malus(PathType::DamageCautious, -1.0);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Dig, Activity::Sniff, Activity::Idle]);
    }
    /// `onPathfindingStart`: burning or wet, it does not mind water on its way.
    fn path_malus(&self, m: &Mob, malus: &mut [f32]) {
        if m.on_fire() || m.in_water() {
            malus[PathType::Water as usize] = 0.0;
        }
    }
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if state_of(m) != state::DIGGING {
            return;
        }
        if m.age % 10 == 0 {
            let pos = head_block(m).map(|v| v as f64 + 0.5);
            cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos, by: Some(m.id), state: None });
        }
        drop_seed(m, cx);
    }
    fn on_death(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage) {
        transition_to(m, cx, state::IDLING);
    }
    fn jump_from_ground(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        let power = motion::jump_power(m, cx);
        motion::jump_with(m, power);
        if m.ai.mover.speed > 0.0 && m.vel[0] * m.vel[0] + m.vel[2] * m.vel[2] < 0.01 {
            motion::move_relative(m, 0.1, [0.0, 0.0, 1.0]);
        }
        true
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if state_of(m) == state::DIGGING { (m.t.width, m.t.height - 0.4, 0.81) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        50
    }
    fn baby_start_age(&self) -> i32 {
        -48000
    }
    fn scene_flags(&self, m: &Mob) -> u64 {
        if free_to_mate(m) { 0 } else { Ent::BUSY_SNIFFER }
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    /// Fed, it eats twice as loud: `Animal.mobInteract` and its own override both play it.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        let done = animal_interact(m, cx, player, item);
        if !matches!(done, Interact::Pass) && self.is_food(m, item) {
            self.eating_sound(m, cx);
        }
        done
    }
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        partner.id != m.id
            && partner.ty == ty::SNIFFER
            && free_to_mate(m)
            && !partner.has(Ent::BUSY_SNIFFER)
            && m.in_love > 0
            && partner.has(Ent::IN_LOVE)
    }
    /// `spawnChildFromBreeding`: an egg.
    fn breed(&self, a: &mut Mob, b: &mut Mob, cx: &mut Cx) -> bool {
        a.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        b.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        a.in_love = 0;
        b.in_love = 0;
        cx.push(Action::EntityEvent { id: a.id, event: 18 });
        if cx.mob_drops {
            let xp = a.rng.int(7) + 1;
            cx.push(Action::Xp { pos: a.pos, amount: xp });
        }
        lay_egg(a, cx);
        true
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let pitch = m.rng.float() * 0.4 + 0.8;
        combat::sound_along(m, cx, "entity.sniffer.eat", "", 1.0, pitch);
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        combat::mob_sound(m, cx, "entity.sniffer.step", "step", 0.15, 1.0);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if matches!(state_of(m), state::DIGGING | state::SEARCHING) { ("", "") } else { ("entity.sniffer.idle", "ambient") }
    }
}
