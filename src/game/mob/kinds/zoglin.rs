//! Zoglins (vanilla `Zoglin`): what a hoglin turns into outside the Nether.
//!
//! A zoglin attacks every living thing it sees except other zoglins and creepers, and it
//! thinks with a brain (see `brain`): idle, it strolls and looks around; with an attack
//! target it runs at it and hits every two seconds (babies every three quarters of one),
//! tossing what it hits. Whoever hurts it becomes its target for ten seconds, unless that
//! is much further away than what it already fights.

use super::super::brain::{self, Activity, Brain, Mem, Val, sense, tasks};
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Cx, Damage, Mob, combat, ride};
use super::{Behavior, hoglin_base};
use crate::nbt::{Compound, Tag};

pub struct Zoglin;

pub static ZOGLIN: Zoglin = Zoglin;

/// `Zoglin.setBaby`: the data flag; a baby's attack damage is half a point.
pub fn set_baby(m: &mut Mob, baby: bool) {
    m.baby_age = if baby { -1 } else { 0 };
    m.data.set_bool(meta::ZOGLIN_BABY, baby);
    if baby {
        m.attrs.set_base(attr::ATTACK_DAMAGE, 0.5);
    }
}

/// `findNearestValidAttackTarget`: the nearest thing in sight it may attack that is not a
/// zoglin or a creeper.
fn find_target(m: &mut Mob, cx: &Cx) -> Option<i32> {
    sense::find_closest(m, cx, |m, e| e.ty != ty::ZOGLIN && e.ty != ty::CREEPER && sense::attackable(m, cx, e))
}

/// `setAttackTarget`: for ten seconds, unless it is renewed.
fn set_attack_target(m: &mut Mob, target: i32) {
    m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    m.ai.mind.set_for(Mem::AttackTarget, Val::Entity(target), 200);
}

/// `BRAIN_PROVIDER`: the sensors and the core, idle and fight activities.
fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Players);
    b.activity(Activity::Core, 0, vec![tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink()]);
    b.activity(
        Activity::Idle,
        10,
        vec![
            tasks::start_attacking(find_target),
            tasks::look_at_entity_sometimes(8.0, (30, 60)),
            brain::run_one(vec![(tasks::random_stroll(0.4), 2), (tasks::walk_to_look_target_if(|_| true, |_| 0.4, 3), 2), (brain::do_nothing(30, 60), 1)]),
        ],
    );
    b.activity_needing(
        Activity::Fight,
        10,
        vec![
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.0),
            brain::trigger_if(|m| !m.is_baby(), tasks::melee_attack(40)),
            brain::trigger_if(|m| m.is_baby(), tasks::melee_attack(15)),
            tasks::stop_attacking_if_target_invalid(),
        ],
        Mem::AttackTarget,
    );
    b.install(m);
}

/// `updateActivity`: fight when there is a target, else idle; growl when a fight starts.
fn update_activity(m: &mut Mob, cx: &mut Cx) {
    let old = m.ai.mind.activity();
    m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
    if m.ai.mind.activity() == Some(Activity::Fight) && old != Some(Activity::Fight) {
        let (v, p) = (m.b.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, "entity.zoglin.angry", "angry", v, p);
    }
    let fighting = m.ai.mind.has(Mem::AttackTarget);
    m.set_aggressive(fighting);
}

impl Behavior for Zoglin {
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    /// One zoglin in five is a baby.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut super::super::spawn::Group) {
        if m.rng.float() < 0.2 {
            set_baby(m, true);
        }
        super::super::spawn::finalize_base(m, cx, group);
    }
    // A baby has its own size (`BABY_DIMENSIONS`) instead of half the adult's.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if m.is_baby() { (0.75, 0.85, 0.625) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        if m.is_baby() { ride::rotate([0.0, 0.875 * m.scale(), 0.0], m.yaw) } else { ride::default_seat(m, index) }
    }
    /// The brain runs where goals would (`customServerAiStep`); what the rest of the server
    /// calls the mob's target is its ATTACK_TARGET memory.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        update_activity(m, cx);
        brain::sync_target(m, cx);
    }
    /// `doHurtTarget`: the attack animation (entity event 4), the attack sound and the
    /// tossing hit.
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        if !cx.scene.get(target).is_some_and(|e| e.living()) {
            return;
        }
        cx.push(super::super::Action::EntityEvent { id: m.id, event: 4 });
        let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, "entity.zoglin.attack", "attack", v, p);
        hoglin_base::hurt_and_throw(m, cx, target);
    }
    /// `hurtServer`: whoever hurt it becomes the attack target, unless that is much further
    /// away than the one it has.
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        let Some(a) = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living()) else { return };
        if tasks::can_attack(m, cx, a) && !tasks::other_target_much_further(m, cx, a, 4.0) {
            set_attack_target(m, a.id);
        }
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.ai.mind.has(Mem::AttackTarget) { ("entity.zoglin.angry", "angry") } else { ("entity.zoglin.ambient", "ambient") }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("IsBaby", Tag::Byte(m.is_baby() as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_baby(m, c.int("IsBaby").unwrap_or(0) != 0);
    }
}
