//! Axolotls (vanilla `Axolotl`, `AxolotlAi`): they hunt fish, squid and tadpoles, always
//! fight drowned and guardians, help the player who kills what they attacked, play dead when
//! hurt in water, and dry out after five minutes on land. A water bucket catches them.
//!
//! They think with a brain (see `brain`): play dead, else fight, else idle.

use super::super::brain::{self, Activity, Brain, Mem, Val, animal, aquatic, sense, tasks};
use super::super::nav::{LookKind, MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, HitSound, Mob, OnHit, SpawnReason, combat, motion};
use super::animal::{ItemRef, ItemTag, animal_interact, baby_dims, entity_in};
use super::{Behavior, Interact, bucket, water};
use crate::data::reloaded::FluidTag;
use crate::game::effect::{self, Effect};
use crate::game::mob::blocks::PathType;
use crate::game::{DamageKind, ItemStack};
use crate::nbt::{Compound, Tag};

pub struct Axolotl;
pub static AXOLOTL: Axolotl = Axolotl;

/// `Axolotl.Variant`: the names; all but the last are common.
pub const VARIANTS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];
const RARE: i32 = 4;
/// `AXOLOTL_TOTAL_AIR_SUPPLY` and `TOTAL_PLAYDEAD_TIME`.
const AIR: i32 = 6000;
const PLAY_DEAD: i32 = 200;
/// How long it leaves fish alone after a fight.
const HUNTING_COOLDOWN: i64 = 2400;

static FOOD: ItemTag = ItemTag::new("axolotl_food");
static FISH_BUCKET: ItemRef = ItemRef::new("tropical_fish_bucket");
static WATER_BUCKET: ItemRef = ItemRef::new("water_bucket");

pub fn playing_dead(m: &Mob) -> bool {
    m.data.bool(meta::AXOLOTL_PLAYING_DEAD)
}

fn from_bucket(m: &Mob) -> bool {
    m.data.bool(meta::AXOLOTL_FROM_BUCKET)
}

/// `Variant.byId`.
fn set_variant(m: &mut Mob, v: i32) {
    m.data.set_int(meta::AXOLOTL_VARIANT, if (0..VARIANTS.len() as i32).contains(&v) { v } else { 0 });
}

// ----- AxolotlAi -----

fn speed(m: &Mob) -> f32 {
    if m.in_water() { 0.5 } else { 0.15 }
}

fn chase_speed(m: &Mob) -> f32 {
    if m.in_water() { 0.6 } else { 0.15 }
}

fn is_breeding(m: &Mob) -> bool {
    m.ai.mind.has(Mem::BreedTarget)
}

/// `AxolotlAttackablesSensor`: the nearest drowned or guardian in the water within eight
/// blocks, or something to hunt unless it hunted lately.
#[derive(Clone)]
struct Attackables;

impl sense::Sense for Attackables {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestAttackable, Mem::NearestVisibleLivingEntities, Mem::HasHuntingCooldown]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let hunts = !m.ai.mind.has(Mem::HasHuntingCooldown);
        let found = sense::find_closest(m, cx, |m, e| {
            m.dist_sqr(e.pos) <= 64.0
                && e.has(Ent::IN_WATER)
                && (entity_in(e.ty, "axolotl_always_hostiles") || (hunts && entity_in(e.ty, "axolotl_hunt_targets")))
                && sense::attackable(m, cx, e)
        });
        m.ai.mind.set_opt(Mem::NearestAttackable, found.map(Val::Entity));
    }
}

/// `ValidatePlayDead`: counts the time of playing dead down, and gets up at the end.
fn validate_play_dead() -> Box<dyn brain::Task> {
    brain::one_shot(&[(Mem::PlayDeadTicks, brain::Status::Present), (Mem::HurtByEntity, brain::Status::Registered)], |m, _cx| {
        let left = m.ai.mind.int(Mem::PlayDeadTicks).unwrap_or(0);
        if left <= 0 {
            m.ai.mind.erase(Mem::PlayDeadTicks);
            m.ai.mind.erase(Mem::HurtByEntity);
            m.ai.mind.use_default_activity();
        } else {
            m.ai.mind.set(Mem::PlayDeadTicks, Val::Int(left - 1));
        }
        true
    })
}

/// `PlayDead`.
#[derive(Clone)]
struct PlayDead;

impl brain::Run for PlayDead {
    fn conds(&self) -> &[(Mem, brain::Status)] {
        &[(Mem::PlayDeadTicks, brain::Status::Present), (Mem::HurtByEntity, brain::Status::Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (PLAY_DEAD, PLAY_DEAD)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.in_water()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.in_water() && m.ai.mind.has(Mem::PlayDeadTicks)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
        combat::add_effect(m, Effect::new(effect::REGENERATION, PLAY_DEAD, 0));
    }
}

/// `findNearestValidAttackTarget`.
fn find_target(m: &mut Mob, _cx: &Cx) -> Option<i32> {
    if is_breeding(m) { None } else { m.ai.mind.entity(Mem::NearestAttackable) }
}

/// `onStopAttacking`: a player close by who killed what it was fighting is rewarded.
fn on_stop_attacking(m: &mut Mob, cx: &mut Cx, target: Option<&Ent>) {
    if let Some(t) = target.filter(|t| !t.alive()) {
        cx.push(Action::AxolotlSupport { id: m.id, target: t.id });
    }
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Adult).sensor(sense::HurtBy).sensor(Attackables).sensor(animal::food_temptations());
    b.activity(
        Activity::Core,
        0,
        vec![tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink(), validate_play_dead(), animal::count_down(Mem::TemptationCooldownTicks)],
    );
    let move_about = brain::gate(
        &[(Mem::WalkTarget, brain::Status::Absent)],
        &[],
        false,
        false,
        vec![
            (aquatic::random_swim(0.5), 2),
            (tasks::random_stroll_from(0.15, false), 2),
            (aquatic::walk_to_look_target_in_same_medium(speed, 3), 3),
            (aquatic::only_if(|m| m.in_water()), 5),
            (aquatic::only_if(|m| m.on_ground), 5),
        ],
    );
    static LIQUID: FluidTag = FluidTag::new("axolotl_tries_to_find");
    b.activity_with(
        Activity::Idle,
        vec![
            (0, tasks::look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player)),
            (1, tasks::animal_make_love(ty::AXOLOTL, 0.2, 2)),
            (2, brain::run_one(vec![(animal::follow_temptation(speed), 1), (tasks::baby_follow_adult_at((5, 16), chase_speed), 1)])),
            (3, tasks::start_attacking(find_target)),
            (3, aquatic::try_find_liquid(6, 0.15, &LIQUID)),
            (4, move_about),
        ],
        &[],
        &[],
    );
    b.activity_needing(
        Activity::Fight,
        0,
        vec![
            tasks::stop_attacking_if_target_invalid_with(|_, _, _| false, on_stop_attacking, true),
            tasks::walk_to_attack_target_if_out_of_reach(chase_speed),
            tasks::melee_attack(20),
            tasks::erase_memory_if(is_breeding, Mem::AttackTarget),
        ],
        Mem::AttackTarget,
    );
    b.activity_with(
        Activity::PlayDead,
        vec![(0, brain::timed(PlayDead)), (1, tasks::erase_memory_if(is_breeding, Mem::PlayDeadTicks))],
        &[(Mem::PlayDeadTicks, brain::Status::Present)],
        &[Mem::PlayDeadTicks],
    );
    b.install(m);
}

/// `updateActivity`: once it plays dead it does so to the end; a fight over, it leaves the
/// fish alone for two minutes.
fn update_activity(m: &mut Mob) {
    let old = m.ai.mind.activity();
    if old == Some(Activity::PlayDead) {
        return;
    }
    m.ai.mind.set_activity_to_first_valid(&[Activity::PlayDead, Activity::Fight, Activity::Idle]);
    if old == Some(Activity::Fight) && m.ai.mind.activity() != Some(Activity::Fight) {
        m.ai.mind.set_for(Mem::HasHuntingCooldown, Val::Bool(true), HUNTING_COOLDOWN);
    }
}

/// `AxolotlMoveControl` and `AxolotlLookControl`: neither works while it plays dead.
fn steer(m: &mut Mob) {
    let dead = playing_dead(m);
    m.ai.mover.kind = if dead { MoveKind::Custom } else { MoveKind::SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water: 0.1, outside: 0.5, gravity: false } };
    m.ai.look.kind = if dead { LookKind::Custom } else { LookKind::SmoothSwimming(20) };
}

/// `rehydrate`: a water bottle breaking near by gives it air for a minute and a half.
pub fn rehydrate(m: &mut Mob) {
    let air = (m.air + 1800).min(m.b.max_air(m));
    crate::game::mob::motion::set_air(m, air);
}

impl Behavior for Axolotl {
    fn create(&self, m: &mut Mob) {
        m.ai.set_malus(PathType::Water, 0.0);
        steer(m);
        motion::set_air(m, AIR);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    /// A group shares two colours, and from the third on they are babies.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason == SpawnReason::Bucket {
            return;
        }
        let mut baby = false;
        if group.started {
            baby = group.size >= 2;
        } else {
            *group = Group::ageable(false, 0.0);
            group.variant = m.rng.int(RARE) | m.rng.int(RARE) << 4;
        }
        let v = if m.rng.int(2) == 0 { group.variant & 15 } else { group.variant >> 4 };
        set_variant(m, v);
        if baby {
            m.set_baby_age(-24000);
        }
        finalize_base(m, cx, group);
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Amphibious
    }
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }
    // A baby has its own size (`BABY_DIMENSIONS`) instead of half the adult's.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.375, 0.21, 0.09375))
    }
    fn pushed_by_fluid(&self, _m: &Mob) -> bool {
        false
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        1
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        1
    }
    fn max_air(&self, _m: &Mob) -> i32 {
        AIR
    }
    /// It breathes in water and rain; elsewhere it dries out in five minutes.
    fn handle_air_supply(&self, m: &mut Mob, cx: &mut Cx, before: i32) {
        if m.no_ai {
            return;
        }
        if m.alive() && !motion::in_water_or_rain(m, cx) {
            motion::set_air(m, before - 1);
            if m.air <= -20 {
                motion::set_air(m, 0);
                combat::hurt(m, cx, Damage::of(DamageKind::DryOut), 2.0);
            }
        } else {
            motion::set_air(m, AIR);
        }
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let speed = m.speed;
        water::swim(m, cx, input, speed, false)
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        update_activity(m);
        brain::sync_target(m, cx);
        let dead = m.ai.mind.int(Mem::PlayDeadTicks).is_some_and(|t| t > 0);
        m.data.set_bool(meta::AXOLOTL_PLAYING_DEAD, dead);
        steer(m);
    }
    /// `canBeSeenAsEnemy`: nothing attacks one that plays dead.
    fn scene_flags(&self, m: &Mob) -> u64 {
        if playing_dead(m) { Ent::NOT_TARGETABLE } else { 0 }
    }
    /// One hit in three may make it play dead, the likelier the harder it was and always when
    /// it is weak, if it is in water, lives through the hit and something is to blame.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        let health = m.health;
        if !m.no_ai
            && m.rng.int(3) == 0
            && ((m.rng.int(3) as f32) < amount || health / m.max_health() < 0.5)
            && amount < health
            && m.in_water()
            && (d.attacker.is_some() || d.direct.is_some())
            && !playing_dead(m)
        {
            m.ai.mind.set(Mem::PlayDeadTicks, Val::Int(PLAY_DEAD));
        }
        Some(combat::living_hurt(m, cx, d, amount))
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let sound = (!m.silent).then(|| HitSound {
            java: "entity.axolotl.attack",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch: 1.0,
            source: m.b.sound_source(m),
            mob: Some((m.ty, m.is_baby())),
        });
        combat::do_hurt_target_then(m, cx, target, OnHit { sound, ..OnHit::default() });
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        match (playing_dead(m), m.in_water()) {
            (true, _) => ("", ""),
            (_, true) => ("entity.axolotl.idle_water", "ambient.in.water"),
            _ => ("entity.axolotl.idle_air", "ambient"),
        }
    }
    fn splash_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.axolotl.splash", "splash")
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if let Some(caught) = bucket::pickup(m, cx, player, item) {
            return caught;
        }
        match animal_interact(m, cx, player, item) {
            // `usePlayerItem`: the fish goes, the water stays.
            Interact::Consume(_) if FISH_BUCKET.is(item.id) => Interact::Fill(ItemStack::new(WATER_BUCKET.id(), 1)),
            r => r,
        }
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let v = |m: &Mob| m.data.int(meta::AXOLOTL_VARIANT);
        let look = if a.rng.int(1200) == 0 {
            RARE
        } else if a.rng.bool() {
            v(a)
        } else {
            b.map_or(v(a), v)
        };
        set_variant(&mut c, look);
        c.persistent = true;
        Some(c)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some() || from_bucket(m)
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        !from_bucket(m) && m.custom_name.is_none()
    }

    // ----- in a bucket -----

    fn bucket_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("item.bucket.fill_axolotl", "bucket.fill.fish")
    }
    fn set_from_bucket(&self, m: &mut Mob, on: bool) {
        m.data.set_bool(meta::AXOLOTL_FROM_BUCKET, on);
    }
    fn save_to_bucket(&self, m: &Mob, bucket: &mut ItemStack, tag: &mut Compound) {
        bucket.set_component("axolotl/variant", Tag::String(VARIANTS[m.data.int(meta::AXOLOTL_VARIANT) as usize].into()));
        tag.insert("Age", Tag::Int(m.baby_age));
        tag.insert("AgeLocked", Tag::Byte(m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED) as i8));
        if m.ai.mind.has(Mem::HasHuntingCooldown) {
            tag.insert("HuntingCooldown", Tag::Long(m.ai.mind.ttl(Mem::HasHuntingCooldown)));
        }
    }
    fn load_from_bucket(&self, m: &mut Mob, tag: &Compound) {
        m.set_baby_age(tag.int("Age").unwrap_or(0) as i32);
        m.data.set_bool(meta::AGEABLE_MOB_AGE_LOCKED, tag.int("AgeLocked").unwrap_or(0) != 0);
        match tag.int("HuntingCooldown") {
            Some(t) => m.ai.mind.set_for(Mem::HasHuntingCooldown, Val::Bool(true), t),
            None => m.ai.mind.erase(Mem::HasHuntingCooldown),
        }
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if name == "axolotl/variant"
            && let Some(v) = value.as_str()
        {
            set_variant(m, VARIANTS.iter().position(|n| *n == v).unwrap_or(0) as i32);
        }
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Variant", Tag::Int(m.data.int(meta::AXOLOTL_VARIANT)));
        c.insert("FromBucket", Tag::Byte(from_bucket(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_variant(m, c.int("Variant").unwrap_or(0) as i32);
        m.data.set_bool(meta::AXOLOTL_FROM_BUCKET, c.int("FromBucket").unwrap_or(0) != 0);
    }
}
