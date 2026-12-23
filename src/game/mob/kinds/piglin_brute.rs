//! Piglin brutes (vanilla `PiglinBrute`, `PiglinBruteAi`): the guards of bastions.
//!
//! A brute carries a golden axe and attacks every player it sees, gold armour or not, and
//! wither skeletons and withers too. It thinks with a brain (see `brain`):
//!
//! - idle, it looks at players and other piglins, strolls, walks up to other piglins and
//!   keeps near the spot where it spawned (its HOME memory);
//! - with an attack target it fights, hitting once a second; it always goes for the
//!   nearest valid target, so a nearer player takes over from a further one;
//! - whoever hurts it (other than a piglin) is remembered for thirty seconds even out of
//!   sight, and the grown piglins near it are told (see `piglin_base`).
//!
//! It opens and shuts doors on its way, and outside the Nether it turns into a zombified
//! piglin after fifteen seconds.

use super::super::brain::{self, Activity, Brain, Mem, Val, sense, tasks};
use super::super::difficulty;
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::id as ty;
use super::super::{Cx, Damage, Mob, combat, slot};
use super::{Behavior, piglin_base};
use crate::game::ItemStack;
use crate::nbt::Compound;

pub struct PiglinBrute;

pub static PIGLIN_BRUTE: PiglinBrute = PiglinBrute;

/// `ACTIVITY_SOUND_LIKELIHOOD_PER_TICK`.
const ACTIVITY_SOUND_CHANCE: f32 = 0.0125;

// ----- PiglinBruteAi -----

/// `findNearestValidAttackTarget`: the one it is angry at if that may be attacked (seen or
/// not), else the nearest player it sees and may attack, else the nearest wither skeleton
/// or wither in sight.
fn find_target(m: &mut Mob, cx: &Cx) -> Option<i32> {
    if let Some(t) = piglin_base::anger_target(m, cx) {
        if sense::attackable_unseen(m, cx, t) {
            return Some(t.id);
        }
    }
    m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer).or_else(|| m.ai.mind.entity(Mem::NearestVisibleNemesis))
}

/// `isNearestValidAttackTarget`.
fn is_nearest_valid_target(m: &mut Mob, cx: &Cx, target: &Ent) -> bool {
    find_target(m, cx) == Some(target.id)
}

/// `playActivitySound`: the angry grunt while it fights.
fn play_activity_sound(m: &mut Mob, cx: &mut Cx) {
    if m.ai.mind.activity() == Some(Activity::Fight) {
        let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, "entity.piglin_brute.angry", "angry", v, p);
    }
}

/// `updateActivity`: fight, else idle; a grunt when it starts to fight.
fn update_activity(m: &mut Mob, cx: &mut Cx) {
    let old = m.ai.mind.activity();
    m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
    if m.ai.mind.activity() != old {
        play_activity_sound(m, cx);
    }
    let fighting = m.ai.mind.has(Mem::AttackTarget);
    m.set_aggressive(fighting);
}

/// `PiglinBruteSpecificSensor`: the nearest wither skeleton or wither in sight (its
/// nemesis), and the grown piglins near it.
#[derive(Clone)]
struct BruteSensor;

impl sense::Sense for BruteSensor {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestVisibleLivingEntities, Mem::NearestVisibleNemesis, Mem::NearbyAdultPiglins]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let nemesis = sense::find_closest(m, cx, |_, e| e.ty == ty::WITHER_SKELETON || e.ty == ty::WITHER);
        let piglins = piglin_base::find_nearby_adult_piglins(m, cx);
        m.ai.mind.set_opt(Mem::NearestVisibleNemesis, nemesis.map(Val::Entity));
        m.ai.mind.set(Mem::NearbyAdultPiglins, Val::Entities(piglins));
    }
}

fn is_player(e: &Ent) -> bool {
    e.player
}

fn is_piglin(e: &Ent) -> bool {
    e.ty == ty::PIGLIN
}

fn is_brute(e: &Ent) -> bool {
    e.ty == ty::PIGLIN_BRUTE
}

/// `createIdleLookBehaviors`: one of looking at a player, a piglin, a brute or anything
/// within 8 blocks, or nothing for a while.
fn idle_look() -> Box<dyn brain::Task> {
    brain::run_one(vec![
        (tasks::look_at_entity_if(is_player, 8.0), 1),
        (tasks::look_at_entity_if(is_piglin, 8.0), 1),
        (tasks::look_at_entity_if(is_brute, 8.0), 1),
        (tasks::look_at_entity_if(|_| true, 8.0), 1),
        (brain::do_nothing(30, 60), 1),
    ])
}

/// `createIdleMovementBehaviors`: one of a stroll, walking up to a piglin or a brute,
/// walking home (within 100 blocks of it), strolling around home (within 5), or nothing.
fn idle_movement() -> Box<dyn brain::Task> {
    brain::run_one(vec![
        (tasks::random_stroll(0.6), 2),
        (tasks::interact_with(is_piglin, 8, Mem::InteractionTarget, 0.6, 2), 2),
        (tasks::interact_with(is_brute, 8, Mem::InteractionTarget, 0.6, 2), 2),
        (tasks::stroll_to_poi(Mem::Home, 0.6, 2, 100), 2),
        (tasks::stroll_around_poi(Mem::Home, 0.6, 5), 2),
        (brain::do_nothing(30, 60), 1),
    ])
}

/// `BRAIN_PROVIDER` and `PiglinBruteAi.getActivities`. (The nearest-items sensor comes
/// with mobs that pick items up.)
fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.memories(&[Mem::NearestVisibleAdultPiglins]);
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::HurtBy).sensor(BruteSensor);
    b.activity(
        Activity::Core,
        0,
        vec![tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink(), tasks::interact_with_door(), tasks::stop_being_angry_if_target_dead()],
    );
    b.activity(Activity::Idle, 10, vec![tasks::start_attacking(find_target), idle_look(), idle_movement(), tasks::set_look_and_interact(is_player, 4)]);
    b.activity_needing(
        Activity::Fight,
        10,
        vec![
            tasks::stop_attacking_if_target_invalid_with(|m, cx, t| !is_nearest_valid_target(m, cx, t), |_, _, _| {}, true),
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.0),
            tasks::melee_attack(20),
        ],
        Mem::AttackTarget,
    );
    b.install(m);
}

impl Behavior for PiglinBrute {
    fn wants_to_pick_up(&self, _m: &Mob, _cx: &Cx, item: &ItemStack) -> bool {
        // Brutes care for nothing but a golden axe.
        item.info().name == "golden_axe"
    }
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 20;
        piglin_base::create(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    /// `finalizeSpawn`: where it spawns is its home, and it holds a golden axe.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        m.ai.mind.set(Mem::Home, Val::Global(cx.dim.name.into(), m.block_pos()));
        difficulty::equip(m, slot::MAINHAND, "golden_axe");
        finalize_base(m, cx, group);
    }
    /// `customServerAiStep`: the brain, a grunt now and then while it fights, then the
    /// time outside the Nether.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        piglin_base::before_brain(m, cx);
        brain::tick(m, cx);
        update_activity(m, cx);
        if m.rng.float() < ACTIVITY_SOUND_CHANCE {
            play_activity_sound(m, cx);
        }
        brain::sync_target(m, cx);
        piglin_base::conversion_tick(m, cx, ("entity.piglin_brute.converted_to_zombified", "converted_to_zombified"));
    }
    /// `hurtServer`: a living attacker that is no piglin makes it, and the piglins near
    /// it, angry.
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        if let Some(a) = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living() && !piglin_base::is_piglin(e)) {
            piglin_base::maybe_retaliate(m, cx, a);
        }
    }
    /// `playAmbientSound`: only while it idles.
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.ai.mind.is_active(Activity::Idle) { ("entity.piglin_brute.ambient", "ambient") } else { ("", "") }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        piglin_base::save(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        piglin_base::load(m, c);
    }
}
