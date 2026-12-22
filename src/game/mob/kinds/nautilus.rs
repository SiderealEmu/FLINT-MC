//! Nautiluses and zombie nautiluses (vanilla `AbstractNautilus`, `Nautilus`, `NautilusAi`,
//! `ZombieNautilus`, `ZombieNautilusAi`).
//!
//! They swim about the ocean and charge at pufferfish and at whoever hurts them. A grown one
//! is tamed with pufferfish; it then takes a saddle and armour, stays about where it was left
//! and carries one player, who breathes under water meanwhile, swims it wherever they look
//! and dashes ahead with the jump key. Out of the water a nautilus dries out. A zombie
//! nautilus burns in daylight unless armour covers it, never has young, and some drowned
//! with a trident ride one (`bring_mount`).
//!
//! Not here: the world border as the limit of what they charge at.

use super::animal::{self, ItemTag, animal_interact, use_item};
use super::tame::{can_heal_naturally, feed, tame, taming_event};
use super::{Behavior, Interact, Kind, water};
use crate::game::effect::{self, Effect};
use crate::game::gameevent::GameEvent;
use crate::game::mob::brain::animal::{AnimalPanic, Tempting, count_down, fly_spot, follow_temptation_to};
use crate::game::mob::brain::tasks::{
    animal_make_love, living_by_uuid_memory, look_at_target_sink, move_to_target_sink, start_attacking, walk_to_look_target_if,
};
use crate::game::mob::brain::{self, Activity, Brain, Mem, Run, Status, Task, Val, WalkTarget, gate, one_shot, sense, timed};
use crate::game::mob::goals::{Targeting, has_line_of_sight, nav_of, pos, water::swimmable_pos};
use crate::game::mob::nav::{LookKind, MoveKind, NavKind};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{self, Group, finalize_base};
use crate::game::mob::steer::Rider;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{Action, Cx, DEG, Damage, Jockey, Mob, OnHit, SpawnReason, combat, cos, fluid, gear, motion, sin, slot, types, wrap_degrees};
use crate::game::{DamageKind, ItemStack};
use crate::nbt::{Compound, Tag};

/// `DASH_COOLDOWN_TICKS`.
const DASH_COOLDOWN: i32 = 40;
/// `TIME_BETWEEN_NON_PLAYER_ATTACKS`.
const ATTACK_PAUSE: (i32, i32) = (2400, 3600);
/// `ANGER_DURATION`.
const ANGER_TICKS: i64 = 400;
const VARIANTS: &str = "zombie_nautilus_variant";

static FOOD: ItemTag = ItemTag::new("nautilus_food");
static TAMING_ITEMS: ItemTag = ItemTag::new("nautilus_taming_items");
static BUCKET_FOOD: ItemTag = ItemTag::new("nautilus_bucket_food");
static WATER_BUCKET: animal::ItemRef = animal::ItemRef::new("water_bucket");

/// What a nautilus keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    dash_cooldown: i32,
    /// `playerJumpPendingScale`: the dash a rider moved by the server asked for.
    pending: f32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Nautilus(_)) {
        m.kind = Kind::Nautilus(State::default());
    }
    match &mut m.kind {
        Kind::Nautilus(s) => s,
        _ => unreachable!(),
    }
}

/// `isAggravated`: nobody can put a lead on it then.
pub fn aggravated(m: &Mob) -> bool {
    m.ai.mind.has(Mem::AngryAt) || m.ai.mind.has(Mem::AttackTarget)
}

/// One of a nautilus's sounds: under water or on land, of a zombie, a grown one or a baby.
macro_rules! voices {
    ($m:expr, $what:literal) => {{
        let m: &Mob = $m;
        match (m.ty == ty::ZOMBIE_NAUTILUS, m.is_baby(), m.under_water()) {
            (true, _, true) => concat!("entity.zombie_nautilus.", $what),
            (true, _, false) => concat!("entity.zombie_nautilus.", $what, "_land"),
            (false, true, true) => concat!("entity.baby_nautilus.", $what),
            (false, true, false) => concat!("entity.baby_nautilus.", $what, "_land"),
            (false, false, true) => concat!("entity.nautilus.", $what),
            (false, false, false) => concat!("entity.nautilus.", $what, "_land"),
        }
    }};
}

// ----- dashing -----

fn dashing(m: &Mob) -> bool {
    m.data.bool(meta::ABSTRACT_NAUTILUS_DASH)
}

/// `setDashing`; the change itself starts the cooldown when none runs
/// (`onSyncedDataUpdated`).
fn set_dashing(m: &mut Mob, on: bool) {
    if dashing(m) == on {
        return;
    }
    m.data.set_bool(meta::ABSTRACT_NAUTILUS_DASH, on);
    let s = st(m);
    if s.dash_cooldown == 0 {
        s.dash_cooldown = DASH_COOLDOWN;
    }
}

// ----- the brain -----

/// `RandomStroll.swim(speed)`: a swim ahead in steps of one to ten blocks, up to the last
/// one that is still in water.
pub fn random_swim(speed: f32) -> Box<dyn Task> {
    const TIERS: [(i32, i32); 6] = [(1, 1), (3, 3), (5, 5), (6, 5), (7, 7), (10, 7)];
    fn target(m: &mut Mob, cx: &Cx) -> Option<[f64; 3]> {
        let mut last: Option<[f64; 3]> = None;
        for (h, v) in TIERS {
            let to = match last {
                None => swimmable_pos(m, cx, h, v),
                Some(p) => {
                    let d = [p[0] - m.pos[0], p[1] - m.pos[1], p[2] - m.pos[2]];
                    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    let n = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|a| a / len) };
                    Some([m.pos[0] + n[0] * h as f64, m.pos[1] + n[1] * v as f64, m.pos[2] + n[2] * h as f64])
                }
            };
            let restrict = pos::mob_restricted(m, h as f64);
            let ok = to.filter(|p| {
                let c = p.map(|a| a.floor() as i32);
                !fluid::of(cx.view.block(c[0], c[1], c[2])).is_empty() && !pos::restricted(restrict, m, c)
            });
            if ok.is_none() {
                return last;
            }
            last = ok;
        }
        last
    }
    one_shot(&[(Mem::WalkTarget, Status::Absent)], move |m, cx| {
        if !m.in_water() {
            return false;
        }
        let to = target(m, cx);
        m.ai.mind.set_opt(Mem::WalkTarget, to.map(|p| Val::Walk(WalkTarget::point(p, speed, 0))));
        true
    })
}

/// `NautilusAi.findNearestValidAttackTarget`: whoever angered it, or now and then a
/// pufferfish; tame ones and babies leave everyone alone.
fn find_target(m: &mut Mob, cx: &Cx) -> Option<i32> {
    if m.ai.mind.has(Mem::BreedTarget) || !m.in_water() || m.is_baby() || m.tame() {
        return None;
    }
    if let Some(t) = living_by_uuid_memory(m, cx, Mem::AngryAt).filter(|t| t.has(Ent::IN_WATER)) {
        if sense::attackable_unseen(m, cx, t) {
            return Some(t.id);
        }
    }
    if m.ai.mind.has(Mem::AttackTargetCooldown) {
        return None;
    }
    set_attack_pause(m);
    if m.rng.float() < 0.5 {
        return None;
    }
    sense::find_closest(m, cx, |_, e| e.has(Ent::IN_WATER) && types::is(e.ty, "nautilus_hostiles"))
}

fn set_attack_pause(m: &mut Mob) {
    let wait = m.rng.range(ATTACK_PAUSE.0, ATTACK_PAUSE.1);
    m.ai.mind.set(Mem::AttackTargetCooldown, Val::Int(wait));
}

/// `ChargeAttack`: it shoots straight at where its target was and rams the first thing it
/// may fight on the way; then it waits four seconds.
struct ChargeAttack {
    speed: f32,
    sound: &'static str,
    velocity: [f64; 3],
    from: [f64; 3],
}

impl ChargeAttack {
    const PAUSE: i32 = 80;
    const KNOCKBACK: f32 = 2.0;
    /// `maxChargeDistance` and `maxTargetDetectionDistance`.
    const FURTHEST: f64 = 12.0;
    const REACH: f64 = 11.0;

    fn task(speed: f32, sound: &'static str) -> Box<dyn Task> {
        timed(ChargeAttack { speed, sound, velocity: [0.0; 3], from: [0.0; 3] })
    }
    fn target<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
        m.ai.mind.entity(Mem::AttackTarget).and_then(|id| cx.scene.get(id))
    }
    /// `ATTACK_TARGET_CONDITIONS`.
    fn may_ram(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
        t.living() && (cx.mob_griefing || t.ty != ty::ARMOR_STAND) && cx.view.border().contains_box(&t.bb) && Targeting::combat().test(m, cx, t)
    }
}

impl Run for ChargeAttack {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::ChargeCooldownTicks, Status::Absent), (Mem::AttackTarget, Status::Present)]
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = ChargeAttack::target(m, cx) else { return false };
        !m.tame()
            && m.dist_sqr(self.from) < Self::FURTHEST * Self::FURTHEST
            && m.dist_sqr(t.pos) < Self::REACH * Self::REACH
            && has_line_of_sight(m, cx, t.eye())
            && !m.ai.mind.has(Mem::ChargeCooldownTicks)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.from = m.pos;
        self.velocity = [0.0; 3];
        if let Some(t) = ChargeAttack::target(m, cx) {
            let d = [t.pos[0] - m.pos[0], t.pos[1] - m.pos[1], t.pos[2] - m.pos[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if len >= 1.0e-5_f32 as f64 {
                self.velocity = d.map(|a| a / len * self.speed as f64);
            }
        }
        if self.can_continue(m, cx) {
            combat::mob_sound(m, cx, self.sound, "", 1.0, 1.0);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = ChargeAttack::target(m, cx) else { return };
        m.look_at_entity(t, 360.0, 360.0);
        m.vel = self.velocity;
        let (scene, bb) = (cx.scene, m.bb());
        let Some(hit) = scene.near(&bb).into_iter().find(|e| e.id != m.id && e.bb.intersects(&bb) && ChargeAttack::may_ram(m, cx, e)) else { return };
        if m.passengers.contains(&hit.id) {
            return;
        }
        let levels = |id: u8| m.effect(id).map_or(0, |e| e.amplifier as i32 + 1);
        let boost = 0.25 * (levels(effect::SPEED) - levels(effect::SLOWNESS)) as f32;
        let force = (self.speed * m.attr(attr::MOVEMENT_SPEED) as f32).clamp(0.2, 2.0) + boost;
        let push = (force * Self::KNOCKBACK) as f64;
        cx.push(Action::Hurt {
            target: hit.id,
            amount: m.attr(attr::ATTACK_DAMAGE) as f32,
            damage: Damage { kind: DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
            knockback: (push > 0.0).then(|| (push, sin(m.yaw * DEG) as f64, -cos(m.yaw * DEG) as f64)),
            event_only: false,
            on_hit: OnHit::default(),
        });
        if push > 0.0 {
            m.vel[0] *= 0.6;
            m.vel[2] *= 0.6;
        }
        self.stop(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.set(Mem::ChargeCooldownTicks, Val::Int(Self::PAUSE));
        m.ai.mind.erase(Mem::AttackTarget);
    }
}

fn make_brain(m: &mut Mob) {
    let zombie = m.ty == ty::ZOMBIE_NAUTILUS;
    let mut b = Brain::new();
    b.memories(&[Mem::AngryAt, Mem::AttackTargetCooldown, Mem::BreedTarget]);
    b.sensor(sense::NearestLiving).sensor(sense::Adult).sensor(sense::Players).sensor(sense::HurtBy);
    b.sensor(Tempting(|_, item| FOOD.has(item.id)));
    let mut core = Vec::new();
    if !zombie {
        core.push(AnimalPanic { spot: fly_spot, ..AnimalPanic::new(1.6) }.task());
    }
    core.push(look_at_target_sink(45, 90));
    core.push(move_to_target_sink());
    core.push(count_down(Mem::TemptationCooldownTicks));
    core.push(count_down(Mem::ChargeCooldownTicks));
    core.push(count_down(Mem::AttackTargetCooldown));
    b.activity(Activity::Core, 0, core);
    let mut idle = Vec::new();
    if !zombie {
        idle.push(animal_make_love(ty::NAUTILUS, 0.4, 2));
    }
    idle.push(follow_temptation_to(if zombie { |_| 0.9 } else { |_| 1.3 }, |m| if m.is_baby() { 2.5 } else { 3.5 }, false));
    idle.push(start_attacking(find_target));
    idle.push(gate(&[(Mem::WalkTarget, Status::Absent)], &[], false, false, vec![(random_swim(1.0), 2), (walk_to_look_target_if(|_| true, |_| 1.0, 3), 3)]));
    b.activity(Activity::Idle, 1, idle);
    let charge = if zombie { ChargeAttack::task(0.5, "entity.zombie_nautilus.dash") } else { ChargeAttack::task(0.6, "entity.nautilus.dash") };
    b.activity_with(
        Activity::Fight,
        vec![(0, charge)],
        &[
            (Mem::AttackTarget, Status::Present),
            (Mem::TemptingPlayer, Status::Absent),
            (Mem::BreedTarget, Status::Absent),
            (Mem::ChargeCooldownTicks, Status::Absent),
        ],
        &[],
    );
    b.install(m);
}

// ----- at home, and at the rider's service -----

/// `checkRestriction`: a tame one stays about where it was left, 32 blocks around, or 16
/// with a saddle on and while it is small.
fn check_home(m: &mut Mob) {
    if m.leash.is_some() || !m.passengers.is_empty() || !m.tame() {
        return;
    }
    let radius = if !m.is_baby() && m.equipment[slot::SADDLE].is_empty() { 32 } else { 16 };
    let at = m.block_pos();
    let near = |c: [i32; 3]| (0..3).map(|i| ((c[i] - at[i]) as f64).powi(2)).sum::<f64>() < ((radius + 8) as f64).powi(2);
    if !m.home.is_some_and(|(c, r)| near(c) && r == radius) {
        m.home = Some((at, radius));
    }
}

/// `applyEffects`: its rider holds their breath without losing any.
fn lend_breath(m: &Mob, cx: &mut Cx) {
    let Some(p) = m.passengers.first().and_then(|&id| cx.scene.get(id)).filter(|e| e.player) else { return };
    if !p.has_effect(effect::BREATH_OF_THE_NAUTILUS) || cx.tick % 40 == 0 {
        let breath = Effect { ambient: true, ..Effect::new(effect::BREATH_OF_THE_NAUTILUS, 60, 0) };
        cx.push(Action::AddEffect { target: p.id, effect: breath, source: None });
    }
}

/// The end of `Drowned.finalizeSpawn`: half of the drowned with a trident come on a zombie
/// nautilus, but not in rivers.
pub fn bring_mount(m: &mut Mob, cx: &mut Cx) {
    let reason = m.spawn_reason;
    if !matches!(reason, SpawnReason::Natural | SpawnReason::Structure) || m.equipment[slot::MAINHAND].info().name != "trident" {
        return;
    }
    let p = m.block_pos();
    if m.rng.float() >= 0.5 || m.is_baby() || spawn::biome_in(cx.view.biome(p[0], p[1], p[2]), "more_frequent_drowned_spawns") {
        return;
    }
    let mut n = Mob::new(ty::ZOMBIE_NAUTILUS, 0, m.pos, reason);
    n.persistent = reason == SpawnReason::Structure;
    (n.yaw, n.head_yaw, n.body_yaw) = (m.yaw, m.yaw, m.yaw);
    let b = n.b;
    b.finalize_spawn(&mut n, cx, &mut Group::default());
    m.jockey = Some(Jockey::RideNew(Box::new(n)));
}

/// `usePlayerItem`: a bucket of fish leaves the bucket with its water.
fn eaten(item: &ItemStack, r: Interact) -> Interact {
    match r {
        Interact::Consume(_) if BUCKET_FOOD.has(item.id) => Interact::Fill(ItemStack::new(WATER_BUCKET.id(), 1)),
        r => r,
    }
}

// ----- the types -----

pub struct Nautilus;
pub static NAUTILUS: Nautilus = Nautilus;

impl Behavior for Nautilus {
    fn can_be_a_baby(&self, m: &Mob) -> bool {
        m.ty != ty::ZOMBIE_NAUTILUS
    }
    fn create(&self, m: &mut Mob) {
        water::at_home_in_water(m);
        m.ai.mover.kind = MoveKind::SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water: 0.011, outside: 0.0, gravity: true };
        m.ai.look.kind = LookKind::SmoothSwimming(10);
        if m.ty == ty::ZOMBIE_NAUTILUS {
            if let Some(v) = animal::variant_id(VARIANTS, "temperate") {
                m.data.set_int(meta::ZOMBIE_NAUTILUS_VARIANT, v);
            }
        }
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.ty == ty::ZOMBIE_NAUTILUS {
            if let Some(v) = animal::select_variant(VARIANTS, m, cx) {
                m.data.set_int(meta::ZOMBIE_NAUTILUS_VARIANT, v);
            }
            if !group.started {
                // canBeABaby
                *group = Group::ageable(false, 0.0);
            }
        }
        set_attack_pause(m);
        finalize_base(m, cx, group);
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Water
    }
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }

    // ----- riding -----

    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        if m.is_baby() { [0.0, 0.5 * m.scale(), 0.0] } else { crate::game::mob::ride::default_seat(m, index) }
    }
    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.is_empty()
    }
    fn player_controlled(&self, m: &Mob, _hands: [u16; 2]) -> bool {
        !m.equipment[slot::SADDLE].is_empty()
    }
    /// Ahead is where the rider looks, up and down too; backwards at half the speed.
    fn ridden_input(&self, _m: &Mob, r: &Rider) -> [f64; 3] {
        let [side, ahead] = r.input.stick;
        if ahead == 0.0 {
            return [side as f64, 0.0, 0.0];
        }
        let back = if ahead < 0.0 { -0.5 } else { 1.0 };
        let pitch = r.ent.pitch * DEG;
        [side as f64, (-sin(pitch) * back) as f64, (cos(pitch) * back) as f64]
    }
    /// It turns half the way to where its rider looks each tick.
    fn ridden_rotation(&self, m: &Mob, r: &Rider) -> (f32, f32) {
        let turn = wrap_degrees(r.ent.yaw - m.yaw);
        (if r.input.server { r.ent.yaw } else { m.yaw + turn * 0.5 }, r.ent.pitch * 0.5)
    }
    fn ridden_speed(&self, m: &mut Mob, _r: &Rider) -> f32 {
        m.attr(attr::MOVEMENT_SPEED) as f32 * if m.in_water() { 0.0325 } else { 0.02 }
    }
    fn tick_ridden(&self, m: &mut Mob, cx: &mut Cx, r: &Rider, _input: [f64; 3]) {
        if !r.input.server {
            return;
        }
        let amount = std::mem::take(&mut st(m).pending);
        if amount > 0.0 {
            // executeRidersJump
            let power = if m.in_water() { 1.2_f32 } else { 0.5 };
            let far = (power * amount) as f64 * m.attr(attr::MOVEMENT_SPEED) * motion::block_speed_factor(m, cx.view) as f64;
            let look = motion::view_vector(r.ent.pitch, r.ent.yaw);
            for (v, l) in m.vel.iter_mut().zip(look) {
                *v += l * far;
            }
            st(m).dash_cooldown = DASH_COOLDOWN;
            set_dashing(m, true);
            m.mark_moved();
        }
    }
    fn can_ride_jump(&self, m: &Mob) -> bool {
        !m.equipment[slot::SADDLE].is_empty()
    }
    fn jump_cooldown(&self, m: &Mob) -> i32 {
        if let Kind::Nautilus(s) = &m.kind { s.dash_cooldown } else { 0 }
    }
    /// (Bedrock clients play the dash themselves.)
    fn ride_jump(&self, m: &mut Mob, cx: &mut Cx, _scale: i32) {
        let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, voices!(m, "dash"), "", v, p);
        cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
        set_dashing(m, true);
    }
    fn rider_jumps(&self, m: &mut Mob, scale: i32) {
        if self.can_ride_jump(m) && self.jump_cooldown(m) <= 0 {
            st(m).pending = super::horse::pending_scale(scale);
        }
    }

    // ----- movement -----

    fn pushed_by_fluid(&self, _m: &Mob) -> bool {
        false
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let speed = m.speed;
        water::swim(m, cx, input, speed, false)
    }

    // ----- sounds -----

    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (voices!(m, "ambient"), if m.under_water() { "ambient.in.water" } else { "ambient" })
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (voices!(m, "hurt"), if m.under_water() { "hurt.in.water" } else { "hurt" })
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (voices!(m, "death"), if m.under_water() { "death.in.water" } else { "death" })
    }
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let java = match (m.ty, m.is_baby()) {
            (ty::ZOMBIE_NAUTILUS, _) => "entity.zombie_nautilus.eat",
            (_, true) => "entity.baby_nautilus.eat",
            _ => "entity.nautilus.eat",
        };
        let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
        combat::mob_sound(m, cx, java, "eat", v, p);
    }

    // ----- air and damage -----

    /// Out of the water a nautilus dries out; a zombie one cannot run out of air.
    fn handle_air_supply(&self, m: &mut Mob, cx: &mut Cx, before: i32) {
        if m.ty == ty::NAUTILUS && !m.no_ai {
            water::choke_on_land_of(m, cx, before, DamageKind::DryOut);
        }
    }
    fn sun_protection_slot(&self, _m: &Mob) -> usize {
        slot::BODY
    }
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, _amount: f32) {
        // NautilusAi.setAngerTarget
        let Some(t) = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living()) else { return };
        if sense::attackable_unseen(m, cx, t) {
            m.ai.mind.erase(Mem::CantReachWalkTargetSince);
            m.ai.mind.set_for(Mem::AngryAt, Val::Uuid(t.uuid), ANGER_TICKS);
        }
    }
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        !matches!(s, slot::SADDLE | slot::BODY) || (m.alive() && !m.is_baby() && m.tame())
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some() || m.tame()
    }
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        true
    }

    // ----- ticking -----

    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
        brain::sync_target(m, cx);
        check_home(m);
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        lend_breath(m, cx);
        if dashing(m) && self.jump_cooldown(m) < 35 {
            set_dashing(m, false);
        }
        let s = st(m);
        if s.dash_cooldown > 0 {
            s.dash_cooldown -= 1;
            if s.dash_cooldown == 0 {
                let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
                combat::mob_sound(m, cx, voices!(m, "dash_ready"), "dash_ready", v, p);
            }
        }
        let waits = st(m).dash_cooldown > 0;
        m.data.set_dash_wait(waits);
    }

    // ----- players and young -----

    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        m.persistent = true;
        if m.is_baby() {
            return eaten(item, animal_interact(m, cx, player, item));
        }
        let sneaking = player.has(Ent::CROUCHING);
        if m.tame() && sneaking {
            cx.push(Action::OpenVehicle { player: player.id, vehicle: m.id });
            return Interact::Success;
        }
        let food = self.is_food(m, item);
        if food && !m.tame() {
            // tryToTame
            let left = use_item(item, player);
            let tamed = m.rng.int(3) == 0;
            if tamed {
                tame(m, player.uuid);
                nav_of(m).stop();
            }
            taming_event(m, cx, tamed);
            self.eating_sound(m, cx);
            return eaten(item, Interact::Consume(left));
        }
        if food && can_heal_naturally(m) {
            return eaten(item, feed(m, cx, player, item, 2.0, 1.0));
        }
        let r = gear::equip_on_target(m, cx, item);
        if r != Interact::Pass {
            return r;
        }
        if m.tame() && !food {
            cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
            return Interact::Success;
        }
        eaten(item, animal_interact(m, cx, player, item))
    }
    fn is_food(&self, m: &Mob, item: &ItemStack) -> bool {
        if m.tame() || m.is_baby() { FOOD.has(item.id) } else { TAMING_ITEMS.has(item.id) }
    }
    fn offspring(&self, a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        if a.ty == ty::ZOMBIE_NAUTILUS {
            return None;
        }
        let mut c = Mob::new(ty::NAUTILUS, 0, a.pos, SpawnReason::Breeding);
        if a.tame() {
            c.set_owner(a.owner);
        }
        Some(c)
    }

    // ----- saving -----

    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if let (ty::ZOMBIE_NAUTILUS, "zombie_nautilus/variant", Tag::String(n)) = (m.ty, name, value) {
            if let Some(v) = animal::variant_id(VARIANTS, n) {
                m.data.set_int(meta::ZOMBIE_NAUTILUS_VARIANT, v);
            }
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if m.ty == ty::ZOMBIE_NAUTILUS {
            if let Some(n) = animal::variant_name(VARIANTS, m.data.int(meta::ZOMBIE_NAUTILUS_VARIANT)) {
                c.insert("variant", Tag::String(format!("minecraft:{n}")));
            }
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if m.ty == ty::ZOMBIE_NAUTILUS {
            if let Some(v) = c.str("variant").and_then(|n| animal::variant_id(VARIANTS, n)) {
                m.data.set_int(meta::ZOMBIE_NAUTILUS_VARIANT, v);
            }
        }
    }
}
