//! Hoglins (vanilla `Hoglin`, `HoglinAi`).
//!
//! A hoglin is an animal that fights: it charges any player it sees and tosses what it
//! hits, and the grown hoglins that see it join in. It thinks with a brain (see `brain`):
//!
//! - idle, it strolls, looks around, breeds when fed crimson fungus, and a baby follows the
//!   nearest adult;
//! - with an attack target it fights (grown ones hit every two seconds, babies every three
//!   quarters of one);
//! - it flees ("avoid") from piglins that outnumber the hoglins in sight, and a baby flees
//!   from whatever hurts it;
//! - warped fungus, nether portals and respawn anchors repel it: within eight blocks of one
//!   it is pacified, drops its target and walks away.
//!
//! Outside the Nether it shakes, and after fifteen seconds turns into a zoglin.

use super::super::brain::{self, Activity, Brain, Mem, Val, sense, tasks};
use super::super::convert::{self, Params};
use super::super::goals::manhattan_find;
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, SpawnReason, combat, ride};
use super::animal::{BlockTag, ItemTag, animal_interact, baby_dims};
use super::{Behavior, Interact, Kind, hoglin_base};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::nbt::{Compound, Tag};

pub struct Hoglin;

pub static HOGLIN: Hoglin = Hoglin;

static REPELLENTS: BlockTag = BlockTag::new("hoglin_repellents");
static FOOD: ItemTag = ItemTag::new("hoglin_food");

/// `CONVERSION_TIME`: ticks outside the Nether before it becomes a zoglin.
const CONVERSION_TIME: i32 = 300;

/// A hoglin's own state.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// "TimeInOverworld": ticks spent where piglins and hoglins zombify.
    pub time_in_overworld: i32,
    /// "CannotBeHunted": piglins leave it alone.
    pub cannot_be_hunted: bool,
    /// `isConverting`, as of its last AI tick.
    pub converting: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Hoglin(_)) {
        m.kind = Kind::Hoglin(State::default());
    }
    match &mut m.kind {
        Kind::Hoglin(s) => s,
        _ => unreachable!(),
    }
}

fn state(m: &Mob) -> State {
    match &m.kind {
        Kind::Hoglin(s) => s.clone(),
        _ => State::default(),
    }
}

pub fn immune_to_zombification(m: &Mob) -> bool {
    m.data.bool(meta::HOGLIN_IMMUNE_TO_ZOMBIFICATION)
}

/// `isConverting`: not immune, thinking, and somewhere piglins zombify.
pub fn is_converting(m: &Mob, cx: &Cx) -> bool {
    !immune_to_zombification(m) && !m.no_ai && cx.dim.piglins_zombify
}

/// `canBeHunted`: grown, and not told otherwise.
pub fn can_be_hunted(m: &Mob) -> bool {
    !m.is_baby() && !state(m).cannot_be_hunted
}

// ----- HoglinAi -----

fn is_pacified(m: &Mob) -> bool {
    m.ai.mind.has(Mem::Pacified)
}

fn is_breeding(m: &Mob) -> bool {
    m.ai.mind.has(Mem::BreedTarget)
}

fn near_repellent(m: &Mob) -> bool {
    m.ai.mind.has(Mem::NearestRepellent)
}

/// `piglinsOutnumberHoglins`: more grown piglins in sight than grown hoglins, itself
/// counted (never for a baby).
fn piglins_outnumber_hoglins(m: &Mob) -> bool {
    if m.is_baby() {
        return false;
    }
    let piglins = m.ai.mind.int(Mem::VisibleAdultPiglinCount).unwrap_or(0);
    let hoglins = m.ai.mind.int(Mem::VisibleAdultHoglinCount).unwrap_or(0) + 1;
    piglins > hoglins
}

fn wants_to_stop_fleeing(m: &Mob) -> bool {
    !m.is_baby() && !piglins_outnumber_hoglins(m)
}

/// `findNearestValidAttackTarget`: the nearest player it sees and may attack, unless it is
/// pacified or breeding.
fn find_target(m: &mut Mob, _cx: &Cx) -> Option<i32> {
    if is_pacified(m) || is_breeding(m) { None } else { m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer) }
}

/// `BehaviorUtils.getNearestTarget`: the nearer of the entity a memory holds and `other`.
fn nearest_target(m: &Mob, cx: &Cx, mem: Mem, other: i32) -> i32 {
    let cur = m.ai.mind.entity(mem).and_then(|id| cx.scene.get(id));
    match (cur, cx.scene.get(other)) {
        (Some(cur), Some(other)) => tasks::nearest_of(m, cur, other),
        _ => other,
    }
}

/// `setAvoidTarget`: flee it for 5 to 20 seconds.
fn set_avoid_target(m: &mut Mob, target: i32) {
    m.ai.mind.erase(Mem::AttackTarget);
    m.ai.mind.erase(Mem::WalkTarget);
    let ttl = m.rng.range(100, 400) as i64;
    m.ai.mind.set_for(Mem::AvoidTarget, Val::Entity(target), ttl);
}

/// `retreatFromNearestTarget`: flee the nearest of what it flees, what it fights and
/// `new_target`.
fn retreat_from_nearest_target(m: &mut Mob, cx: &mut Cx, new_target: i32) {
    let nearest = nearest_target(m, cx, Mem::AvoidTarget, new_target);
    let nearest = nearest_target(m, cx, Mem::AttackTarget, nearest);
    set_avoid_target(m, nearest);
}

/// `setAttackTarget`: for ten seconds, unless it is renewed.
fn set_attack_target(m: &mut Mob, target: i32) {
    m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    m.ai.mind.erase(Mem::BreedTarget);
    m.ai.mind.set_for(Mem::AttackTarget, Val::Entity(target), 200);
}

/// `setAttackTargetIfCloserThanCurrent`.
fn set_attack_target_if_closer(m: &mut Mob, cx: &mut Cx, new_target: i32) {
    if !is_pacified(m) {
        let nearest = nearest_target(m, cx, Mem::AttackTarget, new_target);
        set_attack_target(m, nearest);
    }
}

/// Have every grown hoglin this one sees run `f` about `about` (`getVisibleAdultHoglins`):
/// they hear it once every mob has had its turn this tick.
fn tell_visible_adult_hoglins(m: &Mob, cx: &mut Cx, about: i32, f: fn(&mut Mob, &mut Cx, i32)) {
    for &id in m.ai.mind.entities(Mem::NearestVisibleAdultHoglins) {
        cx.push(Action::Tell { id, about, f });
    }
}

/// `onHitTarget`: a grown hoglin that hit a piglin while outnumbered flees it and takes
/// the hoglins it sees along; otherwise those join its attack.
fn on_hit_target(m: &mut Mob, cx: &mut Cx, target: &Ent) {
    if m.is_baby() {
        return;
    }
    if target.ty == ty::PIGLIN && piglins_outnumber_hoglins(m) {
        set_avoid_target(m, target.id);
        tell_visible_adult_hoglins(m, cx, target.id, retreat_from_nearest_target);
    } else {
        tell_visible_adult_hoglins(m, cx, target.id, set_attack_target_if_closer);
    }
}

/// `wasHurtBy`: a baby runs; a grown one strikes back (not at hoglins, nor at piglins
/// while it flees) and calls the others.
fn was_hurt_by(m: &mut Mob, cx: &mut Cx, attacker: &Ent) {
    m.ai.mind.erase(Mem::Pacified);
    m.ai.mind.erase(Mem::BreedTarget);
    if m.is_baby() {
        retreat_from_nearest_target(m, cx, attacker.id);
        return;
    }
    if m.ai.mind.is_active(Activity::Avoid) && attacker.ty == ty::PIGLIN {
        return;
    }
    if attacker.ty == ty::HOGLIN || tasks::other_target_much_further(m, cx, attacker, 4.0) {
        return;
    }
    if sense::attackable(m, cx, attacker) {
        set_attack_target(m, attacker.id);
        tell_visible_adult_hoglins(m, cx, attacker.id, set_attack_target_if_closer);
    }
}

/// `getSoundForCurrentActivity`.
fn sound_for_activity(m: &Mob) -> (&'static str, &'static str) {
    const RETREAT: (&str, &str) = ("entity.hoglin.retreat", "retreat");
    match m.ai.mind.activity() {
        None => ("", ""),
        Some(Activity::Avoid) => RETREAT,
        Some(_) if state(m).converting => RETREAT,
        Some(Activity::Fight) => ("entity.hoglin.angry", "angry"),
        Some(_) if near_repellent(m) => RETREAT,
        Some(_) => ("entity.hoglin.ambient", "ambient"),
    }
}

/// `updateActivity`: fight, else flee, else idle; a sound when that changes.
fn update_activity(m: &mut Mob, cx: &mut Cx) {
    let old = m.ai.mind.activity();
    m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Avoid, Activity::Idle]);
    if m.ai.mind.activity() != old {
        let (java, bedrock) = sound_for_activity(m);
        if !java.is_empty() {
            let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
            combat::mob_sound(m, cx, java, bedrock, v, p);
        }
    }
    let fighting = m.ai.mind.has(Mem::AttackTarget);
    m.set_aggressive(fighting);
}

/// `HoglinSpecificSensor`: the nearest repellent block within 8 blocks (4 up or down), and
/// the grown piglins and hoglins in sight.
struct HoglinSensor;

impl sense::Sense for HoglinSensor {
    fn requires(&self) -> &'static [Mem] {
        &[
            Mem::NearestVisibleLivingEntities,
            Mem::NearestRepellent,
            Mem::NearestVisibleAdultPiglin,
            Mem::NearestVisibleAdultHoglins,
            Mem::VisibleAdultPiglinCount,
            Mem::VisibleAdultHoglinCount,
        ]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let reg = registry();
        let repellent = manhattan_find(m.block_pos(), 8, 4, 8, 20, |p| REPELLENTS.has(reg.block_index(cx.view.block(p[0], p[1], p[2]))));
        m.ai.mind.set_opt(Mem::NearestRepellent, repellent.map(Val::Pos));
        let adults = sense::find_all(m, cx, |_, e| !e.has(Ent::BABY) && (e.ty == ty::PIGLIN || e.ty == ty::HOGLIN));
        let is = |id: &i32, t: u16| cx.scene.get(*id).is_some_and(|e| e.ty == t);
        let piglins: Vec<i32> = adults.iter().copied().filter(|id| is(id, ty::PIGLIN)).collect();
        let hoglins: Vec<i32> = adults.iter().copied().filter(|id| is(id, ty::HOGLIN)).collect();
        let mind = &mut m.ai.mind;
        mind.set_opt(Mem::NearestVisibleAdultPiglin, piglins.first().map(|&id| Val::Entity(id)));
        mind.set(Mem::VisibleAdultPiglinCount, Val::Int(piglins.len() as i32));
        mind.set(Mem::VisibleAdultHoglinCount, Val::Int(hoglins.len() as i32));
        mind.set(Mem::NearestVisibleAdultHoglins, Val::Entities(hoglins));
    }
}

/// `createIdleMovementBehaviors`.
fn idle_movement() -> Box<dyn brain::Task> {
    brain::run_one(vec![(tasks::random_stroll(0.4), 2), (tasks::walk_to_look_target_if(|_| true, |_| 0.4, 3), 2), (brain::do_nothing(30, 60), 1)])
}

/// `BRAIN_PROVIDER` and `HoglinAi.getActivities`: the sensors and the core, idle, fight
/// and retreat activities.
fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::Adult).sensor(HoglinSensor);
    b.activity(Activity::Core, 0, vec![tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink()]);
    b.activity(
        Activity::Idle,
        10,
        vec![
            tasks::become_passive_if_memory_present(Mem::NearestRepellent, 200),
            tasks::animal_make_love(ty::HOGLIN, 0.6, 2),
            tasks::walk_away_from_pos(Mem::NearestRepellent, 1.0, 8, true),
            tasks::start_attacking(find_target),
            brain::trigger_if(|m| !m.is_baby(), tasks::walk_away_from_entity(Mem::NearestVisibleAdultPiglin, 0.4, 8, false)),
            tasks::look_at_entity_sometimes(8.0, (30, 60)),
            tasks::baby_follow_adult((5, 16), 0.6),
            idle_movement(),
        ],
    );
    b.activity_needing(
        Activity::Fight,
        10,
        vec![
            tasks::become_passive_if_memory_present(Mem::NearestRepellent, 200),
            tasks::animal_make_love(ty::HOGLIN, 0.6, 2),
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.0),
            brain::trigger_if(|m| !m.is_baby(), tasks::melee_attack(40)),
            brain::trigger_if(|m| m.is_baby(), tasks::melee_attack(15)),
            tasks::stop_attacking_if_target_invalid(),
            tasks::erase_memory_if(is_breeding, Mem::AttackTarget),
        ],
        Mem::AttackTarget,
    );
    b.activity_needing(
        Activity::Avoid,
        10,
        vec![
            tasks::walk_away_from_entity(Mem::AvoidTarget, 1.3, 15, false),
            idle_movement(),
            tasks::look_at_entity_sometimes(8.0, (30, 60)),
            tasks::erase_memory_if(wants_to_stop_fleeing, Mem::AvoidTarget),
        ],
        Mem::AvoidTarget,
    );
    b.install(m);
}

/// `finishConversion`: a zoglin takes its place, dizzy for ten seconds.
fn finish_conversion(m: &mut Mob, cx: &mut Cx) {
    let mut z = convert::single(m, ty::ZOGLIN, Params { keep_equipment: true, preserve_loot: false });
    combat::add_effect(&mut z, cx, Effect::new(effect::NAUSEA, 200, 0), None);
    convert::finish(m, cx, z);
}

impl Behavior for Hoglin {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 5;
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    /// One hoglin in five is a baby.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.rng.float() < 0.2 {
            m.set_baby_age(-24000);
        }
        finalize_base(m, cx, group);
    }
    /// `ageBoundaryReached`: a baby's attack is half a point, a grown one's six.
    fn age_boundary_reached(&self, m: &mut Mob) {
        m.attrs.set_base(attr::ATTACK_DAMAGE, if m.is_baby() { 0.5 } else { 6.0 });
    }
    // A baby has its own size (`BABY_DIMENSIONS`) instead of half the adult's.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.75, 0.85, 0.625))
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        if m.is_baby() { ride::rotate([0.0, 0.875 * m.scale(), 0.0], m.yaw) } else { ride::default_seat(m, index) }
    }
    /// `customServerAiStep`: the brain, then the time outside the Nether.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        let converting = is_converting(m, cx);
        st(m).converting = converting;
        m.data.set_shaking(converting);
        brain::tick(m, cx);
        update_activity(m, cx);
        brain::sync_target(m);
        if !converting {
            st(m).time_in_overworld = 0;
            return;
        }
        let s = st(m);
        s.time_in_overworld += 1;
        if s.time_in_overworld > CONVERSION_TIME {
            let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
            combat::mob_sound(m, cx, "entity.hoglin.converted_to_zombified", "converted_to_zombified", v, p);
            finish_conversion(m, cx);
        }
    }
    /// `doHurtTarget`: the attack animation (entity event 4), the attack sound, the word
    /// to the other hoglins and the tossing hit.
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let Some(t) = cx.scene.get(target).filter(|e| e.living()) else { return };
        cx.push(Action::EntityEvent { id: m.id, event: 4 });
        let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, "entity.hoglin.attack", "attack", v, p);
        on_hit_target(m, cx, t);
        hoglin_base::hurt_and_throw(m, cx, target);
    }
    /// `hurtServer`: what `HoglinAi.wasHurtBy` makes of a living attacker.
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        if let Some(a) = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living()) {
            was_hurt_by(m, cx, a);
        }
    }
    /// `getWalkTargetValue`: never near a repellent; crimson nylium is home.
    fn walk_target_value(&self, m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if let Some(r) = m.ai.mind.pos(Mem::NearestRepellent) {
            let d: i64 = (0..3).map(|i| ((r[i] - p[i]) as i64).pow(2)).sum();
            if d < 64 {
                return -1.0;
            }
        }
        if registry().block_of(cx.view.block(p[0], p[1] - 1, p[2])).name == "crimson_nylium" { 10.0 } else { 0.0 }
    }
    /// `mobInteract`: an animal; one that was fed stays for good.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        let r = animal_interact(m, cx, player, item);
        if !matches!(r, Interact::Pass) {
            m.persistent = true;
        }
        r
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    /// `canFallInLove`: not while a repellent has pacified it.
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        !is_pacified(m) && m.in_love <= 0
    }
    /// `getBreedOffspring`: the baby stays for good.
    fn offspring(&self, a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut child = Mob::new(ty::HOGLIN, 0, a.pos, SpawnReason::Breeding);
        child.persistent = true;
        Some(child)
    }
    /// A monster among animals: it leaves when nobody is near, always gives experience (5,
    /// a baby 3) and sounds hostile.
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        true
    }
    fn drops_experience(&self, _m: &Mob) -> bool {
        true
    }
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        if m.is_baby() { 3 } else { 5 }
    }
    fn sound_source(&self, _m: &Mob) -> u8 {
        5
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        sound_for_activity(m)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let s = state(m);
        c.insert("IsImmuneToZombification", Tag::Byte(immune_to_zombification(m) as i8));
        c.insert("TimeInOverworld", Tag::Int(s.time_in_overworld));
        c.insert("CannotBeHunted", Tag::Byte(s.cannot_be_hunted as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_bool(meta::HOGLIN_IMMUNE_TO_ZOMBIFICATION, c.int("IsImmuneToZombification").unwrap_or(0) != 0);
        let s = st(m);
        s.time_in_overworld = c.int("TimeInOverworld").unwrap_or(0) as i32;
        s.cannot_be_hunted = c.int("CannotBeHunted").unwrap_or(0) != 0;
    }
}
