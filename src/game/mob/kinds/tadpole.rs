//! Tadpoles (vanilla `Tadpole`, `TadpoleAi`): fish that hatch from frogspawn and turn into
//! frogs after twenty minutes, sooner when fed slime balls. A water bucket catches them.
//!
//! They have the goals of any fish and a small brain (see `brain`) beside them.

use crate::game::mob::scene::Kinds;
use super::super::brain::{self, Activity, Brain, Mem, Status, animal as animals, aquatic, sense, tasks};
use super::super::convert;
use super::super::free_spot::after_growth;
use super::super::goals::basic::Panic;
use super::super::goals::combat::AvoidEntity;
use super::super::goals::water::random_swimming;
use super::super::nav::{LookKind, MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::spawn::Group;
use super::super::types_gen::{id as ty, meta};
use super::super::{Cx, Mob, SpawnReason, combat};
use super::animal::{age_lock_changed, age_lock_particles, golden_dandelion_works, speed_up_seconds, use_item};
use super::frog::FOOD;
use super::{Behavior, Interact, Kind, bucket, water};
use crate::game::ItemStack;
use crate::game::collide::Who;
use crate::nbt::{Compound, Tag};

pub struct Tadpole;
pub static TADPOLE: Tadpole = Tadpole;

/// `ticksToBeFrog`.
const TICKS_TO_BE_FROG: i32 = 24000;

/// Its age in ticks.
pub fn age(m: &Mob) -> i32 {
    match m.kind {
        Kind::Tadpole(age) => age,
        _ => 0,
    }
}

fn age_locked(m: &Mob) -> bool {
    m.data.bool(meta::TADPOLE_AGE_LOCKED)
}

/// Whether it eats this now (`isFood` while it may grow).
pub fn eats(m: &Mob, item: &ItemStack) -> bool {
    FOOD.has(item.id) && !age_locked(m)
}

/// `setAge`: old enough, it becomes a frog.
fn set_age(m: &mut Mob, cx: &mut Cx, age: i32) {
    m.kind = Kind::Tadpole(age);
    if age < TICKS_TO_BE_FROG || m.removed || !convert::may(m, cx) {
        return;
    }
    let mut frog = convert::single(m, ty::FROG, convert::Params { keep_equipment: false, preserve_loot: false });
    let b = frog.b;
    b.finalize_spawn(&mut frog, cx, &mut Group::default());
    frog.persistent = true;
    let size = |m: &Mob| [m.width() as f32, m.height() as f32];
    if let Some(to) = after_growth(cx.view, &Who::mob(&frog), frog.pos, size(m), size(&frog)) {
        frog.pos = to;
    }
    combat::mob_sound(m, cx, "entity.tadpole.grow_up", "", 0.15, 1.0);
    convert::finish(m, cx, frog);
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::HurtBy).sensor(animals::food_temptations());
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::AnimalPanic::new(2.0).task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            animals::count_down(Mem::TemptationCooldownTicks),
        ],
    );
    let swim_about = brain::gate(
        &[(Mem::WalkTarget, Status::Absent)],
        &[],
        false,
        false,
        vec![(aquatic::random_swim(0.5), 2), (tasks::walk_to_look_target_if(|_| true, |_| 0.5, 3), 3), (aquatic::only_if(|m| m.in_water()), 5)],
    );
    b.activity(
        Activity::Idle,
        0,
        vec![tasks::look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player), animals::follow_temptation(|_| 1.25), swim_about],
    );
    b.install(m);
}

impl Behavior for Tadpole {
    fn create(&self, m: &mut Mob) {
        water::at_home_in_water(m);
        m.kind = Kind::Tadpole(0);
        m.ai.mover.kind = MoveKind::SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water: 0.02, outside: 0.1, gravity: true };
        m.ai.look.kind = LookKind::SmoothSwimming(10);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, Panic::new(1.25));
        m.ai.goals.add(2, AvoidEntity::new(|_, _, e| e.player, 8.0, 1.6, 1.4).only(Kinds::One(ty::PLAYER)));
        m.ai.goals.add(4, random_swimming(1.0, 40));
        make_brain(m);
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Water
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let sink = m.target.is_none();
        water::swim(m, cx, input, 0.01, sink)
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Idle]);
    }
    /// `AbstractFish.aiStep`: on land it flops.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.in_water() && m.on_ground && m.v_collision {
            water::flop(m, 0.05, 0.4_f32 as f64);
            combat::make_sound(m, cx, "entity.tadpole.flop", "flop");
        }
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if !age_locked(m) {
            let next = age(m) + 1;
            set_age(m, cx, next);
        }
        let locked = age_locked(m);
        age_lock_particles(m, cx, locked);
    }
    /// `playStepSound`: silent.
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn drops_experience(&self, _m: &Mob) -> bool {
        false
    }
    // `fromBucket` is always true: it never despawns.
    fn requires_persistence(&self, _m: &Mob) -> bool {
        true
    }
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if eats(m, item) {
            let now = age(m);
            let grown = now + speed_up_seconds((TICKS_TO_BE_FROG - now).max(0)) * 20;
            set_age(m, cx, grown);
            return Interact::Consume(use_item(item, player));
        }
        if golden_dandelion_works(m, item) {
            let locked = !age_locked(m);
            m.data.set_bool(meta::TADPOLE_AGE_LOCKED, locked);
            set_age(m, cx, 0);
            return age_lock_changed(m, cx, player, item, locked);
        }
        bucket::pickup(m, cx, player, item).unwrap_or(Interact::Pass)
    }

    // ----- in a bucket -----

    fn bucket_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("item.bucket.fill_tadpole", "bucket.fill.fish")
    }
    fn save_to_bucket(&self, m: &Mob, _bucket: &mut ItemStack, tag: &mut Compound) {
        self.save_age(m, tag);
    }
    fn load_from_bucket(&self, m: &mut Mob, tag: &Compound) {
        if let Some(a) = tag.int("Age") {
            m.kind = Kind::Tadpole(a as i32);
        }
        m.data.set_bool(meta::TADPOLE_AGE_LOCKED, tag.int("AgeLocked").unwrap_or(0) != 0);
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("FromBucket", Tag::Byte(1));
        self.save_age(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        // (Old enough, it turns into a frog on its first tick.)
        m.kind = Kind::Tadpole(c.int("Age").unwrap_or(0) as i32);
        m.data.set_bool(meta::TADPOLE_AGE_LOCKED, c.int("AgeLocked").unwrap_or(0) != 0);
    }
}

impl Tadpole {
    fn save_age(&self, m: &Mob, c: &mut Compound) {
        c.insert("Age", Tag::Int(age(m)));
        c.insert("AgeLocked", Tag::Byte(age_locked(m) as i8));
    }
}

/// `FrogspawnBlock.spawnTadpoles`: one tadpole as it hatches.
pub fn hatch(id: i32, pos: [f64; 3], yaw: f32) -> Mob {
    let mut m = Mob::new(ty::TADPOLE, id, pos, SpawnReason::Breeding);
    m.old_pos = pos;
    m.yaw = yaw;
    m.old_yaw = yaw;
    m.head_yaw = yaw;
    m.body_yaw = yaw;
    m.persistent = true;
    m
}
