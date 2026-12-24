//! `Parrot`: a flying jungle bird. Seeds tame it (1 in 10), a cookie kills it; tamed it
//! sits on command (when on the ground), follows its owner and rides on their shoulder
//! (sim/shoulders.rs keeps it while it rides).
//! It perches on leaves and logs, flocks around other mobs, and imitates the hostile mobs
//! around it.

use super::animal::{ItemTag, animal_interact, use_item};
use super::tame;
use super::{Behavior, Interact, Kind, own_sound};
use crate::game::DamageKind;
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::game::mob::blocks::PathType;
use crate::game::mob::goal::Goal;
use crate::game::mob::goals::basic::{Float, FollowMob, LookAtPlayer, LookTarget, Panic, PanicCause, RandomStroll};
use crate::game::mob::goals::tame::{FollowOwner, SitWhenOrderedTo};
use crate::game::mob::nav::{MoveKind, NavKind};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{Action, Cx, Damage, Difficulty, Mob, combat};
use crate::nbt::{Compound, Tag};

static PARROT_FOOD: ItemTag = ItemTag::new("parrot_food");
static PARROT_POISONOUS_FOOD: ItemTag = ItemTag::new("parrot_poisonous_food");

/// `Parrot.Variant`: red_blue, blue, green, yellow_blue, gray.
const VARIANTS: i32 = 5;

/// `MOB_SOUND_MAP`: the mobs a parrot imitates, and how it sounds doing it (Java sound,
/// Bedrock parrot sound event; Bedrock has none for some of them).
const IMITATE: &[(u16, &str, &str)] = &[
    (ty::BLAZE, "entity.parrot.imitate.blaze", "imitate.blaze"),
    (ty::BOGGED, "entity.parrot.imitate.bogged", "imitate.bogged"),
    (ty::BREEZE, "entity.parrot.imitate.breeze", "imitate.breeze"),
    (ty::CAMEL_HUSK, "entity.parrot.imitate.camel_husk", "imitate.camel_husk"),
    (ty::CAVE_SPIDER, "entity.parrot.imitate.spider", "imitate.cave_spider"),
    (ty::CREAKING, "entity.parrot.imitate.creaking", "imitate.creaking"),
    (ty::CREEPER, "entity.parrot.imitate.creeper", "imitate.creeper"),
    (ty::DROWNED, "entity.parrot.imitate.drowned", "imitate.drowned"),
    (ty::ELDER_GUARDIAN, "entity.parrot.imitate.elder_guardian", "imitate.elder_guardian"),
    (ty::ENDER_DRAGON, "entity.parrot.imitate.ender_dragon", "imitate.ender_dragon"),
    (ty::ENDERMITE, "entity.parrot.imitate.endermite", "imitate.endermite"),
    (ty::EVOKER, "entity.parrot.imitate.evoker", "imitate.evocation_illager"),
    (ty::FROSTBITE, "entity.parrot.imitate.frostbite", "imitate.frostbite"),
    (ty::GHAST, "entity.parrot.imitate.ghast", "imitate.ghast"),
    (ty::GUARDIAN, "entity.parrot.imitate.guardian", "imitate.guardian"),
    (ty::HOGLIN, "entity.parrot.imitate.hoglin", ""),
    (ty::HUSK, "entity.parrot.imitate.husk", "imitate.husk"),
    (ty::ILLUSIONER, "entity.parrot.imitate.illusioner", "imitate.illusion_illager"),
    (ty::MAGMA_CUBE, "entity.parrot.imitate.magma_cube", "imitate.magma_cube"),
    (ty::PARCHED, "entity.parrot.imitate.parched", "imitate.parched"),
    (ty::PHANTOM, "entity.parrot.imitate.phantom", "imitate.phantom"),
    (ty::PIGLIN, "entity.parrot.imitate.piglin", ""),
    (ty::PIGLIN_BRUTE, "entity.parrot.imitate.piglin_brute", ""),
    (ty::PILLAGER, "entity.parrot.imitate.pillager", "imitate.pillager"),
    (ty::RAVAGER, "entity.parrot.imitate.ravager", "imitate.ravager"),
    (ty::SHULKER, "entity.parrot.imitate.shulker", "imitate.shulker"),
    (ty::SILVERFISH, "entity.parrot.imitate.silverfish", "imitate.silverfish"),
    (ty::SKELETON, "entity.parrot.imitate.skeleton", "imitate.skeleton"),
    (ty::SLIME, "entity.parrot.imitate.slime", "imitate.slime"),
    (ty::SPIDER, "entity.parrot.imitate.spider", "imitate.spider"),
    (ty::STRAY, "entity.parrot.imitate.stray", "imitate.stray"),
    (ty::VEX, "entity.parrot.imitate.vex", "imitate.vex"),
    (ty::VINDICATOR, "entity.parrot.imitate.vindicator", "imitate.vindication_illager"),
    (ty::WARDEN, "entity.parrot.imitate.warden", "imitate.warden"),
    (ty::WITCH, "entity.parrot.imitate.witch", "imitate.witch"),
    (ty::WITHER, "entity.parrot.imitate.wither", "imitate.wither"),
    (ty::WITHER_SKELETON, "entity.parrot.imitate.wither_skeleton", "imitate.wither_skeleton"),
    (ty::ZOGLIN, "entity.parrot.imitate.zoglin", "imitate.zoglin"),
    (ty::ZOMBIE, "entity.parrot.imitate.zombie", "imitate.zombie"),
    (ty::ZOMBIE_HORSE, "entity.parrot.imitate.zombie_horse", ""),
    (ty::ZOMBIE_NAUTILUS, "entity.parrot.imitate.zombie_nautilus", ""),
    (ty::ZOMBIE_VILLAGER, "entity.parrot.imitate.zombie_villager", "imitate.zombie_villager"),
];

pub struct Parrot;
pub static PARROT: Parrot = Parrot;

/// How a parrot imitates a mob type (Java sound, Bedrock parrot sound event), if it does.
pub fn imitation(ty: u16) -> Option<(&'static str, &'static str)> {
    IMITATE.iter().find(|(t, _, _)| *t == ty).map(|(_, j, b)| (*j, *b))
}

/// `Parrot.getPitch`.
pub fn pitch(m: &mut Mob) -> f32 {
    (m.rng.float() - m.rng.float()) * 0.2 + 1.0
}

fn flying(m: &Mob) -> bool {
    !m.on_ground
}

/// `Parrot.imitateNearbyMobs`: half the time, sound like one of the mobs within 20 blocks
/// that a parrot can imitate (if the one picked is silent, the parrot stays quiet).
pub fn imitate_nearby(m: &mut Mob, cx: &mut Cx, at: [f64; 3]) -> bool {
    if !m.alive() || m.silent || m.rng.int(2) != 0 {
        return false;
    }
    let area = m.bb().inflate(20.0, 20.0, 20.0);
    let near: Vec<(u16, bool)> = cx
        .scene
        .near(&area)
        .filter(|e| !e.player && e.id != m.id && e.bb.intersects(&area) && imitation(e.ty).is_some())
        .map(|e| (e.ty, e.has(Ent::SILENT)))
        .collect();
    if near.is_empty() {
        return false;
    }
    let (t, silent) = near[m.rng.int(near.len() as i32) as usize];
    if silent {
        return false;
    }
    let p = pitch(m);
    let (j, b) = imitation(t).unwrap_or(("", ""));
    cx.push(Action::Sound { java: j, bedrock: b, pos: at, volume: 0.7, pitch: p, source: m.b.sound_source(m), mob: Some((ty::PARROT, false)), block: 0 });
    true
}

/// `Parrot.calculateFlapping` (the server keeps the flap speed for the wing sound) and the
/// slow fall of a gliding parrot.
fn flap_state(m: &mut Mob) -> (f32, f32) {
    match m.kind {
        Kind::Parrot { flap_speed, next_flap, .. } => (flap_speed, next_flap),
        _ => (0.0, 1.0),
    }
}

impl Behavior for Parrot {
    fn can_be_a_baby(&self, _m: &Mob) -> bool {
        false
    }
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Parrot { flap_speed: 0.0, flapping: 1.0, next_flap: 1.0, ride_cooldown: 0 };
        m.ai.mover.kind = MoveKind::Flying { max_turn: 10, hovers: false };
        m.ai.set_malus(PathType::FireInNeighbor, -1.0);
        m.ai.set_malus(PathType::Fire, -1.0);
        m.ai.set_malus(PathType::AvoidInAir, -1.0);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, Panic::tamable(1.25, PanicCause::Environmental));
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(2, SitWhenOrderedTo);
        m.ai.goals.add(2, FollowOwner::new(1.0, 5.0, 1.0));
        m.ai.goals.add(2, RandomStroll::parrot(1.0));
        m.ai.goals.add(3, LandOnOwnersShoulder);
        m.ai.goals.add(3, FollowMob::new(1.0, 3.0, 7.0));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        let v = m.rng.int(VARIANTS);
        m.data.set_int(meta::PARROT_VARIANT, v);
        if !group.started {
            *group = Group::ageable(false, 0.05);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Fly
    }
    fn omnidirectional_air_mover(&self, _m: &Mob) -> bool {
        true
    }
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn can_fly_to_owner(&self, _m: &Mob) -> bool {
        true
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // ShoulderRidingEntity.tick: rideCooldownCounter.
        if let Kind::Parrot { ride_cooldown, .. } = &mut m.kind {
            *ride_cooldown += 1;
        }
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        // (Vanilla imitates before the move, then calculateFlapping after it.)
        if m.rng.int(400) == 0 {
            let p = m.pos;
            imitate_nearby(m, cx, p);
        }
        let on_ground = m.on_ground;
        let riding = m.vehicle.is_some();
        if let Kind::Parrot { flap_speed, flapping, .. } = &mut m.kind {
            *flap_speed = (*flap_speed + (if !on_ground && !riding { 4.0 } else { -1.0 }) * 0.3).clamp(0.0, 1.0);
            if !on_ground && *flapping < 1.0 {
                *flapping = 1.0;
            }
            *flapping *= 0.9;
        }
        if !on_ground && m.vel[1] < 0.0 {
            m.vel[1] *= 0.6;
        }
    }
    fn is_flapping(&self, m: &Mob) -> bool {
        matches!(m.kind, Kind::Parrot { next_flap, .. } if m.fly_dist > next_flap)
    }
    fn on_flap(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.silent {
            cx.push(own_sound(m, "entity.parrot.fly", "fly", 0.15, 1.0));
        }
        let (speed, _) = flap_state(m);
        let next = m.fly_dist + speed / 2.0;
        if let Kind::Parrot { next_flap, .. } = &mut m.kind {
            *next_flap = next;
        }
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        cx.push(super::steps::step(m, "entity.parrot.step", 0.15, 1.0, state));
    }
    fn play_ambient(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        let (j, b) = ambient(m, cx.difficulty);
        let (v, p) = (m.b.sound_volume(m), pitch(m));
        combat::mob_sound(m, cx, j, b, v, p);
        true
    }
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.parrot.hurt", "hurt")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.parrot.death", "death")
    }
    fn on_hurt(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage, amount: f32) -> Option<f32> {
        m.sitting = false;
        Some(amount)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if !m.tame() && PARROT_FOOD.has(item.id) {
            let left = use_item(item, player);
            if !m.silent {
                let p = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
                cx.push(own_sound(m, "entity.parrot.eat", "eat", 1.0, p));
            }
            if m.rng.int(10) == 0 {
                tame::tame(m, player.uuid);
                tame::taming_event(m, cx, true);
            } else {
                tame::taming_event(m, cx, false);
            }
            return Interact::Consume(left);
        }
        if !PARROT_POISONOUS_FOOD.has(item.id) {
            if !flying(m) && m.tame() && m.owner == Some(player.uuid) {
                m.sitting = !m.sitting;
                return Interact::Success;
            }
            return animal_interact(m, cx, player, item);
        }
        // A cookie: poison, and death outright.
        let left = use_item(item, player);
        combat::add_effect(m, Effect::new(effect::POISON, 900, 0));
        if player.has(Ent::CREATIVE) || !m.is_invulnerable() {
            combat::hurt(m, cx, Damage::by(DamageKind::PlayerAttack, player.id), f32::MAX);
        }
        Interact::Consume(left)
    }
    fn is_food(&self, _m: &Mob, _item: &ItemStack) -> bool {
        false
    }
    fn eats(&self, _m: &Mob, item: &ItemStack) -> bool {
        PARROT_FOOD.has(item.id) || PARROT_POISONOUS_FOOD.has(item.id)
    }
    fn can_mate(&self, _m: &Mob, _partner: &Ent) -> bool {
        false
    }
    fn offspring(&self, _a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        None
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Variant", Tag::Int(m.data.int(meta::PARROT_VARIANT)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let v = c.int("Variant").unwrap_or(0) as i32;
        m.data.set_int(meta::PARROT_VARIANT, v.clamp(0, VARIANTS - 1));
    }
}

/// `Parrot.getAmbient` for a parrot.
pub fn ambient(m: &mut Mob, difficulty: Difficulty) -> (&'static str, &'static str) {
    ambient_sound(difficulty == Difficulty::Peaceful, |n| m.rng.int(n))
}

/// `Parrot.getAmbient`: on any difficulty but peaceful, one call in a thousand sounds like
/// a random imitated mob instead (`rng(n)` picks in 0..n).
pub fn ambient_sound(peaceful: bool, mut rng: impl FnMut(i32) -> i32) -> (&'static str, &'static str) {
    if !peaceful && rng(1000) == 0 {
        let (_, j, b) = IMITATE[rng(IMITATE.len() as i32) as usize];
        (j, b)
    } else {
        ("entity.parrot.ambient", "ambient")
    }
}

/// `ShoulderRidingEntity.canSitOnShoulder`: more than 100 ticks since it was made (or got
/// off a shoulder).
fn can_sit_on_shoulder(m: &Mob) -> bool {
    matches!(m.kind, Kind::Parrot { ride_cooldown, .. } if ride_cooldown > 100)
}

/// `LandOnOwnersShoulderGoal` (no flags: it runs beside the other goals). The landing
/// itself is up to the player (on the ground, a free shoulder...), so it asks every time
/// it touches its owner; on success the parrot leaves the world.
#[derive(Clone)]
pub struct LandOnOwnersShoulder;

impl Goal for LandOnOwnersShoulder {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(o) = tame::owner(m, cx) else { return false };
        let can_be_sat_on = o.player && !o.has(Ent::SPECTATOR) && !o.has(Ent::FLYING) && !o.has(Ent::IN_WATER) && !o.has(Ent::IN_POWDER_SNOW);
        !m.sitting && can_be_sat_on && can_sit_on_shoulder(m)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.in_sitting_pose() || m.leash.is_some() {
            return;
        }
        let Some(o) = tame::owner(m, cx) else { return };
        if o.player && m.bb().intersects(&o.bb) {
            let player = o.id;
            cx.push(Action::SitOnShoulder { parrot: m.id, player });
        }
    }
    crate::goal_any!();
}
