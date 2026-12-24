//! Frogs (vanilla `Frog`, `FrogAi`, `ShootTongue`, `Croak`): they croak, leap onto lily pads
//! and dripleaves, catch small slimes and magma cubes with their tongue, and lay frogspawn
//! on water. Tadpoles are in `tadpole`, the frogspawn block in `sim/frogspawn.rs`.
//!
//! They think with a brain (see `brain`): use the tongue, else lay spawn, else long jump,
//! else swim, else idle.

use super::super::brain::longjump::{self, Jumper};
use super::super::brain::{self, Activity, Brain, Mem, Status, Val, WalkTarget, animal as animals, aquatic, sense, tasks};
use super::super::data::{Value, pose};
use super::super::goals;
use super::super::nav::{LookKind, MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Mob, OnHit, combat};
use super::animal::{BlockTag, ItemTag, PARENT_AGE_AFTER_BREEDING, animal_interact, entity_in, select_variant, variant_id, variant_name};
use super::{Behavior, Interact, water};
use crate::data::blocks::registry;
use crate::data::reloaded::FluidTag;
use crate::game::ItemStack;
use crate::game::fluid;
use crate::game::mob::blocks::PathType;
use crate::nbt::{Compound, Tag};

use Status::{Absent, Present, Registered};

pub struct Frog;
pub static FROG: Frog = Frog;

const VARIANTS: &str = "frog_variant";
/// `TIME_BETWEEN_LONG_JUMPS`.
const JUMP_COOLDOWN: (i32, i32) = (100, 140);
/// `EATING_DISTANCE`.
const TONGUE_REACH: f64 = 1.75;

pub static FOOD: ItemTag = ItemTag::new("frog_food");
static JUMP_TO: BlockTag = BlockTag::new("frog_prefer_jump_to");

/// `#frog_prefer_jump_to`: lily pads and big dripleaves.
pub fn prefers_jump_to(state: u16) -> bool {
    JUMP_TO.has(registry().block_index(state))
}

/// The components a frog shows the loot table of what it ate (`frog/variant`).
pub fn loot_components(e: &Ent) -> Vec<(String, String)> {
    if e.ty != ty::FROG {
        return Vec::new();
    }
    let v = if e.has(Ent::WARM_FROG) {
        "warm"
    } else if e.has(Ent::COLD_FROG) {
        "cold"
    } else {
        "temperate"
    };
    vec![("frog/variant".into(), v.into())]
}

/// `Frog.canEat`: slimes and magma cubes of the smallest size, which are half a block wide.
fn can_eat(e: &Ent) -> bool {
    entity_in(e.ty, "frog_food") && e.bb.max[0] - e.bb.min[0] < 0.6
}

fn is_breeding(m: &Mob) -> bool {
    m.ai.mind.has(Mem::BreedTarget)
}

/// `FrogAttackablesSensor`.
#[derive(Clone)]
struct Attackables;

impl sense::Sense for Attackables {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestAttackable, Mem::NearestVisibleLivingEntities, Mem::UnreachableTongueTargets]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let found = sense::find_closest(m, cx, |m, e| {
            can_eat(e) && m.dist_sqr(e.pos) < 100.0 && !m.ai.mind.entities(Mem::UnreachableTongueTargets).contains(&e.id) && sense::attackable(m, cx, e)
        });
        m.ai.mind.set_opt(Mem::NearestAttackable, found.map(Val::Entity));
    }
}

fn find_target(m: &mut Mob, _cx: &Cx) -> Option<i32> {
    if is_breeding(m) { None } else { m.ai.mind.entity(Mem::NearestAttackable) }
}

/// `Croak`: three seconds of it, unless the frog is in water, where it only waits.
#[derive(Clone, Default)]
struct Croak {
    ticks: i32,
}

impl brain::Run for Croak {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 100)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.pose() == pose::STANDING
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.ticks < 60
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if !m.in_liquid() {
            m.set_pose(pose::CROAKING);
            self.ticks = 0;
        }
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.ticks += 1;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_pose(pose::STANDING);
    }
}

fn tongue_target(m: &Mob) -> Option<i32> {
    match m.data.get(meta::FROG_TONGUE_TARGET) {
        Value::OptUint(id) => id.map(|i| i as i32),
        _ => None,
    }
}

fn set_tongue_target(m: &mut Mob, id: Option<i32>) {
    m.data.set(meta::FROG_TONGUE_TARGET, Value::OptUint(id.map(|i| i as u32)));
}

#[derive(Clone, Copy, PartialEq)]
enum Tongue {
    MoveToTarget,
    Catch,
    Eat,
    Done,
}

/// `ShootTongue`: walk up to the target, pull it in and swallow it.
#[derive(Clone)]
struct ShootTongue {
    state: Tongue,
    timer: i32,
    repath: i32,
}

impl ShootTongue {
    fn target<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
        m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id))
    }
    fn walk_to(m: &mut Mob, t: &Ent) {
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(t.pos, 2.0, 0)));
    }
}

/// `addUnreachableTargetToMemory`: the last five it could not get to, for five seconds.
fn cannot_reach(m: &mut Mob, id: i32) {
    let mut list = m.ai.mind.entities(Mem::UnreachableTongueTargets).to_vec();
    if !list.contains(&id) {
        if list.len() == 5 {
            list.remove(0);
        }
        list.push(id);
    }
    m.ai.mind.set_for(Mem::UnreachableTongueTargets, Val::Entities(list), 100);
}

/// `eatEntity`: what the bite kills is gone at once.
fn eat(m: &mut Mob, cx: &mut Cx) {
    combat::sound_along(m, cx, "entity.frog.eat", "eat", 2.0, 1.0);
    let Some(t) = tongue_target(m).and_then(|id| cx.scene.get(id)).filter(|t| t.alive()) else { return };
    let gone = |frog: &mut Mob, cx: &mut Cx, target: i32| {
        cx.push(Action::Tell {
            id: target,
            about: frog.id,
            f: |t, cx, _| {
                if !t.alive() {
                    combat::effects_end(t, cx);
                    t.removed = true;
                }
            },
        });
    };
    combat::do_hurt_target_then(m, cx, t.id, OnHit { attacker: Some(gone), ..OnHit::default() });
}

impl brain::Run for ShootTongue {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Absent), (Mem::LookTarget, Registered), (Mem::AttackTarget, Present), (Mem::IsPanicking, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 100)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = Self::target(m, cx) else { return false };
        let path = goals::nav(m, |n, m| n.create_path_to_entity(m, cx, t.pos, 0));
        if path.is_none_or(|p| p.dist_to_target as f64 >= TONGUE_REACH) {
            m.ai.mind.erase(Mem::AttackTarget);
            cannot_reach(m, t.id);
            return false;
        }
        m.pose() != pose::CROAKING && can_eat(t)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::AttackTarget) && self.state != Tongue::Done && !m.ai.mind.has(Mem::IsPanicking)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = Self::target(m, cx) else { return };
        tasks::look_at_entity(m, t);
        set_tongue_target(m, Some(t.id));
        Self::walk_to(m, t);
        self.repath = 10;
        self.state = Tongue::MoveToTarget;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(id) = m.ai.mind.entity(Mem::AttackTarget) else { return };
        set_tongue_target(m, Some(id));
        match self.state {
            Tongue::MoveToTarget => {
                let Some(t) = cx.scene.get(id) else { return };
                if t.dist_sqr(m.pos) < TONGUE_REACH * TONGUE_REACH {
                    combat::sound_along(m, cx, "entity.frog.tongue", "tongue", 2.0, 1.0);
                    m.set_pose(pose::USING_TONGUE);
                    cx.push(Action::Tell { id, about: m.id, f: pulled_in });
                    self.timer = 0;
                    self.state = Tongue::Catch;
                } else if self.repath <= 0 {
                    Self::walk_to(m, t);
                    self.repath = 10;
                } else {
                    self.repath -= 1;
                }
            }
            Tongue::Catch => {
                self.timer += 1;
                if self.timer > 6 {
                    self.state = Tongue::Eat;
                    eat(m, cx);
                }
            }
            Tongue::Eat if self.timer >= 10 => self.state = Tongue::Done,
            Tongue::Eat => self.timer += 1,
            Tongue::Done => {}
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::AttackTarget);
        set_tongue_target(m, None);
        m.set_pose(pose::STANDING);
    }
}

/// The tongue has hold of `m`: it flies towards the frog.
fn pulled_in(m: &mut Mob, cx: &mut Cx, frog: i32) {
    let Some(f) = cx.scene.get(frog) else { return };
    let d = [f.pos[0] - m.pos[0], f.pos[1] - m.pos[1], f.pos[2] - m.pos[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    m.vel = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|v| v / len * 0.75) };
}

/// `FrogAi.isAcceptableLandingSpot`.
fn landing_spot(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let [x, y, z] = p;
    let (here, below) = (cx.view.block(x, y, z), cx.view.block(x, y - 1, z));
    if [here, below, cx.view.block(x, y + 1, z)].iter().any(|&s| !fluid::of(s).is_empty()) {
        return false;
    }
    if prefers_jump_to(here) || prefers_jump_to(below) {
        return true;
    }
    let drop = |p| longjump::walk_type(cx, p) == PathType::DropDown;
    if drop(p) || (crate::data::behavior::air(here) && drop([x, y - 1, z])) {
        return true;
    }
    longjump::default_landing_spot(m, cx, p)
}

const JUMPER: Jumper = Jumper {
    cooldown: JUMP_COOLDOWN,
    max_height: 2,
    max_width: 4,
    max_velocity: 3.5714288,
    sound: |_| ("entity.frog.long_jump", "jump_to_block"),
    lands_on: landing_spot,
    size: |m| (m.width(), m.height()),
    prefers: Some((&JUMP_TO, 0.5)),
};

fn look_around() -> Box<dyn brain::Task> {
    tasks::look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player)
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy).sensor(Attackables).sensor(animals::food_temptations()).sensor(aquatic::IsInWater);
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::AnimalPanic::new(2.0).task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            animals::count_down(Mem::TemptationCooldownTicks),
            animals::count_down(Mem::LongJumpCooldownTicks),
        ],
    );
    let to_look_target = || tasks::walk_to_look_target_if(|_| true, |_| 1.0, 3);
    static LAND_NEAR: FluidTag = FluidTag::new("frog_tries_to_find_land_near");
    b.activity_with(
        Activity::Idle,
        vec![
            (0, look_around()),
            (0, tasks::animal_make_love(ty::FROG, 1.0, 2)),
            (1, animals::follow_temptation(|_| 1.25)),
            (2, tasks::start_attacking(find_target)),
            (3, aquatic::try_find_land(6, 1.0)),
            (
                4,
                brain::run_one_if(
                    &[(Mem::WalkTarget, Absent)],
                    vec![(tasks::random_stroll(1.0), 1), (to_look_target(), 1), (brain::timed(Croak::default()), 3), (aquatic::only_if(|m| m.on_ground), 2)],
                ),
            ),
        ],
        &[(Mem::LongJumpMidJump, Absent), (Mem::IsInWater, Absent)],
        &[],
    );
    b.activity_with(
        Activity::Swim,
        vec![
            (0, look_around()),
            (1, animals::follow_temptation(|_| 1.25)),
            (2, tasks::start_attacking(find_target)),
            (3, aquatic::try_find_land(8, 1.5)),
            (
                5,
                brain::gate(
                    &[(Mem::WalkTarget, Absent)],
                    &[],
                    false,
                    false,
                    vec![(aquatic::random_swim(0.75), 1), (tasks::random_stroll_from(1.0, true), 1), (to_look_target(), 1), (aquatic::only_if(|m| m.in_water()), 5)],
                ),
            ),
        ],
        &[(Mem::LongJumpMidJump, Absent), (Mem::IsInWater, Present)],
        &[],
    );
    b.activity_with(
        Activity::LaySpawn,
        vec![
            (0, look_around()),
            (1, tasks::start_attacking(find_target)),
            (2, aquatic::try_find_land_near_liquid(8, 1.0, &LAND_NEAR)),
            (3, aquatic::try_lay_spawn()),
            (
                4,
                brain::run_one(vec![
                    (tasks::random_stroll(1.0), 2),
                    (to_look_target(), 1),
                    (brain::timed(Croak::default()), 2),
                    (aquatic::only_if(|m| m.on_ground), 1),
                ]),
            ),
        ],
        &[(Mem::LongJumpMidJump, Absent), (Mem::IsPregnant, Present)],
        &[],
    );
    b.activity_needing(
        Activity::Tongue,
        0,
        vec![tasks::stop_attacking_if_target_invalid(), brain::timed(ShootTongue { state: Tongue::Done, timer: 0, repath: 0 })],
        Mem::AttackTarget,
    );
    b.activity_with(
        Activity::LongJump,
        vec![(0, longjump::long_jump_mid_jump(JUMP_COOLDOWN, ("entity.frog.step", "step"))), (1, longjump::long_jump(JUMPER))],
        &[(Mem::TemptingPlayer, Absent), (Mem::BreedTarget, Absent), (Mem::LongJumpCooldownTicks, Absent), (Mem::IsInWater, Absent)],
        &[],
    );
    b.install(m);
}

fn variant(m: &Mob) -> i32 {
    m.data.int(meta::FROG_VARIANT)
}

impl Behavior for Frog {
    fn create(&self, m: &mut Mob) {
        m.ai.set_malus(PathType::Water, 4.0);
        m.ai.set_malus(PathType::DropDown, -1.0);
        m.ai.mover.kind = MoveKind::SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water: 0.02, outside: 0.1, gravity: true };
        if let Some(v) = variant_id(VARIANTS, "temperate") {
            m.data.set_int(meta::FROG_VARIANT, v);
        }
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if let Some(v) = select_variant(VARIANTS, m, cx) {
            m.data.set_int(meta::FROG_VARIANT, v);
        }
        let wait = m.rng.range(JUMP_COOLDOWN.0, JUMP_COOLDOWN.1);
        m.ai.mind.set(Mem::LongJumpCooldownTicks, Val::Int(wait));
        finalize_base(m, cx, group);
    }
    fn can_be_a_baby(&self, _m: &Mob) -> bool {
        false
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Amphibious
    }
    fn pushed_by_fluid(&self, _m: &Mob) -> bool {
        false
    }
    fn head_rot_speed(&self, _m: &Mob) -> i32 {
        35
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        5
    }
    fn discard_friction(&self, m: &Mob) -> bool {
        longjump::mid_jump(m)
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let speed = m.speed;
        water::swim(m, cx, input, speed, false)
    }
    fn fall_damage_relief(&self, _m: &Mob) -> i32 {
        5
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Tongue, Activity::LaySpawn, Activity::LongJump, Activity::Swim, Activity::Idle]);
        brain::sync_target(m, cx);
        // `FrogLookControl`: it keeps its eyes on what its tongue is after.
        let hunting = tongue_target(m).is_some_and(|id| cx.scene.get(id).is_some());
        m.ai.look.kind = if hunting { LookKind::KeepPitch } else { LookKind::Standard };
    }
    fn scene_flags(&self, m: &Mob) -> u64 {
        match variant_name(VARIANTS, variant(m)) {
            Some("warm") => Ent::WARM_FROG,
            Some("cold") => Ent::COLD_FROG,
            _ => 0,
        }
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        combat::mob_sound(m, cx, "entity.frog.step", "step", 0.15, 1.0);
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        combat::sound_along(m, cx, "entity.frog.eat", "eat", 2.0, 1.0);
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        animal_interact(m, cx, player, item)
    }
    /// `spawnChildFromBreeding`: no baby; the one that was sought out will lay spawn.
    fn breed(&self, a: &mut Mob, b: &mut Mob, cx: &mut Cx) -> bool {
        a.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        b.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        a.in_love = 0;
        b.in_love = 0;
        cx.push(Action::EntityEvent { id: a.id, event: 18 });
        if cx.mob_drops {
            let amount = a.rng.int(7) + 1;
            cx.push(Action::Xp { pos: a.pos, amount });
        }
        a.ai.mind.set(Mem::IsPregnant, Val::Unit);
        true
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if name == "frog/variant"
            && let Some(v) = value.as_str().and_then(|n| variant_id(VARIANTS, n))
        {
            m.data.set_int(meta::FROG_VARIANT, v);
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(n) = variant_name(VARIANTS, variant(m)) {
            c.insert("variant", Tag::String(crate::data::start_files::full(n)));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(v) = c.str("variant").and_then(|n| variant_id(VARIANTS, n)) {
            m.data.set_int(meta::FROG_VARIANT, v);
        }
    }
}
