//! Wardens (vanilla `Warden`, `WardenAi`): blind, they go by what they hear, smell and bump
//! into. Whoever makes noise grows more suspicious (`suspects.rs`) until the warden roars at
//! them and attacks, with its fists up close and a sonic boom over a distance. Left alone
//! for a minute it digs itself back into the ground.
//!
//! What it hears comes from sim/gameevent.rs, which works its vibration system.

use super::super::blocks::PathType;
use super::super::brain::animal::swim;
use super::super::brain::memory::Tracker;
use super::super::brain::{self, Activity, Brain, Mem, Run, Status, Task, Val, do_nothing, one_shot, run_one_if, sense, tasks, timed};
use super::super::data::pose;
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::suspects::{Level, Suspects};
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, OnHit, SpawnReason, combat, nav};
use super::{Behavior, Kind};
use crate::game::DamageKind;
use crate::game::gameevent::GameEvent;
use crate::game::vibration::{Data, Heard, User};
use crate::nbt::{Compound, Tag};
use Status::{Absent, Present, Registered};

pub struct Warden;

pub static WARDEN: Warden = Warden;

/// How long it takes to climb out of the ground, dig itself in, roar and sniff.
const EMERGE: i32 = 134;
const DIG: i32 = 100;
const ROAR: i32 = 84;
const SNIFF: i32 = 84;
/// Ticks of a sonic boom, and those before it goes off.
const BOOM: i32 = 60;
const BOOM_CHARGE: i64 = 34;
/// Left alone for so long, it digs itself in.
const PATIENCE: i64 = 1200;
/// `DEFAULT_ANGER`: what a noise or a bump adds.
const ANGER: i32 = 35;

fn st(m: &mut Mob) -> &mut Suspects {
    if !matches!(m.kind, Kind::Warden(_)) {
        m.kind = Kind::Warden(Suspects::default());
    }
    let Kind::Warden(s) = &mut m.kind else { unreachable!() };
    s
}

fn suspects(m: &Mob) -> Option<&Suspects> {
    match &m.kind {
        Kind::Warden(s) => Some(s),
        _ => None,
    }
}

/// `isDiggingOrEmerging`: half in the ground, nothing can touch it.
fn buried(m: &Mob) -> bool {
    matches!(m.pose(), pose::DIGGING | pose::EMERGING)
}

/// `canTargetEntity`, the world border aside.
fn prey(m: &Mob, e: &Ent) -> bool {
    let safe = Ent::CREATIVE | Ent::SPECTATOR | Ent::NOT_TARGETABLE;
    e.living() && e.alive() && e.flags & safe == 0 && !matches!(e.ty, ty::ARMOR_STAND | ty::WARDEN) && (e.team.is_none() || m.team != e.team)
}

/// `canTargetEntity`.
fn can_target(m: &Mob, cx: &Cx, e: &Ent) -> bool {
    prey(m, e) && cx.view.border().contains_box(&e.bb)
}

fn ent<'a>(m: &Mob, cx: &Cx<'a>, mem: Mem) -> Option<&'a Ent> {
    m.ai.mind.entity(mem).and_then(|id| cx.scene.get(id))
}

/// `getActiveAnger`: at whom it is after, or else at the worst of its suspects.
fn anger(m: &Mob) -> i32 {
    suspects(m).map_or(0, |s| s.anger(m.ai.mind.entity(Mem::AttackTarget)))
}

/// `getEntityAngryAt`.
fn angry_at(m: &Mob, cx: &Cx) -> Option<i32> {
    suspects(m).filter(|_| Level::of(anger(m)) == Level::Angry).and_then(|s| s.top(m, cx, can_target))
}

/// `Entity.closerThan(entity, horizontal, vertical)`.
fn closer_than(m: &Mob, e: &Ent, flat: f64, up: f64) -> bool {
    let d = [e.pos[0] - m.pos[0], e.pos[1] - m.pos[1], e.pos[2] - m.pos[2]];
    d[0] * d[0] + d[2] * d[2] < flat * flat && d[1].abs() < up
}

/// `playSound`. What Bedrock's client plays by itself, along with the animation, has no
/// Bedrock name here.
fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32) {
    combat::mob_sound(m, cx, java, bedrock, volume, 1.0);
}

/// `setDigCooldown`: it has reason to stay for another minute, unless it is on its way.
fn stay(m: &mut Mob) {
    if m.ai.mind.has(Mem::DigCooldown) {
        m.ai.mind.set_for(Mem::DigCooldown, Val::Unit, PATIENCE);
    }
}

/// `increaseAngerAt`.
fn suspect(m: &mut Mob, cx: &mut Cx, id: Option<i32>, amount: i32, audible: bool) {
    let Some(e) = id.and_then(|id| cx.scene.get(id)) else { return };
    if m.no_ai || !can_target(m, cx, e) {
        return;
    }
    stay(m);
    // It leaves any other target for a player that made it angry.
    let distracted = !ent(m, cx, Mem::AttackTarget).is_some_and(|t| t.player);
    let now = st(m).increase(e, amount);
    if e.player && distracted && Level::of(now) == Level::Angry {
        m.ai.mind.erase(Mem::AttackTarget);
    }
    if audible && m.pose() != pose::ROARING {
        let (java, bedrock) =
            if Level::of(anger(m)) == Level::Calm { ("entity.warden.listening", "listening") } else { ("entity.warden.listening_angry", "listening_angry") };
        let pitch = combat::voice_pitch(m);
        combat::mob_sound(m, cx, java, bedrock, 10.0, pitch);
    }
}

/// A plugin sets it on somebody: as angry at them as at one it has already roared at, and
/// with no thought of digging itself in.
pub fn set_on(m: &mut Mob, cx: &mut Cx, target: i32) {
    m.ai.mind.set_for(Mem::DigCooldown, Val::Unit, PATIENCE);
    suspect(m, cx, Some(target), 150, false);
    attack(m, target);
}

/// `WardenAi.setDisturbanceLocation`: go and see what is at `pos`, if nobody makes it angry.
fn disturb(m: &mut Mob, cx: &Cx, pos: [i32; 3]) {
    if !cx.view.border().contains_block(pos) || m.ai.mind.has(Mem::AttackTarget) || angry_at(m, cx).is_some() {
        return;
    }
    stay(m);
    let mind = &mut m.ai.mind;
    mind.set_for(Mem::SniffCooldown, Val::Unit, 100);
    mind.set_for(Mem::LookTarget, Val::Look(Tracker::block(pos)), 100);
    mind.set_for(Mem::DisturbanceLocation, Val::Pos(pos), 100);
    mind.erase(Mem::WalkTarget);
}

/// `setAttackTarget`: its fists first, no sonic boom for ten seconds.
fn attack(m: &mut Mob, target: i32) {
    m.ai.mind.erase(Mem::RoarTarget);
    m.ai.mind.set(Mem::AttackTarget, Val::Entity(target));
    m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    m.ai.mind.set_for(Mem::SonicBoomCooldown, Val::Unit, 200);
}

/// `WardenEntitySensor`: the nearest thing it may go after, players first.
#[derive(Clone)]
struct PreySensor;

impl sense::Sense for PreySensor {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestLivingEntities, Mem::NearestVisibleLivingEntities, Mem::NearestAttackable]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        sense::NearestLiving.sense(m, cx);
        let near = m.ai.mind.entities(Mem::NearestLivingEntities);
        let of = |players: bool| near.iter().filter_map(|&id| cx.scene.get(id)).find(|e| e.player == players && can_target(m, cx, e)).map(|e| e.id);
        let found = of(true).or_else(|| of(false));
        m.ai.mind.set_opt(Mem::NearestAttackable, found.map(Val::Entity));
    }
}

/// `SetWardenLookTarget`: with nobody to attack, look at who it is about to roar at, or at
/// where the noise came from.
fn look_at_suspicion() -> Box<dyn Task> {
    let conds = [(Mem::LookTarget, Registered), (Mem::DisturbanceLocation, Registered), (Mem::RoarTarget, Registered), (Mem::AttackTarget, Absent)];
    one_shot(&conds, |m, cx| {
        let Some(p) = ent(m, cx, Mem::RoarTarget).map(Ent::block_pos).or_else(|| m.ai.mind.pos(Mem::DisturbanceLocation)) else { return false };
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
        true
    })
}

/// `SetRoarTarget`.
fn set_roar_target() -> Box<dyn Task> {
    one_shot(&[(Mem::RoarTarget, Absent), (Mem::AttackTarget, Absent), (Mem::CantReachWalkTargetSince, Registered)], |m, cx| {
        let Some(id) = angry_at(m, cx) else { return false };
        m.ai.mind.set(Mem::RoarTarget, Val::Entity(id));
        m.ai.mind.erase(Mem::CantReachWalkTargetSince);
        true
    })
}

/// `TryToSniff`.
fn try_to_sniff() -> Box<dyn Task> {
    let conds = [
        (Mem::IsSniffing, Registered),
        (Mem::WalkTarget, Registered),
        (Mem::SniffCooldown, Absent),
        (Mem::NearestAttackable, Present),
        (Mem::DisturbanceLocation, Absent),
    ];
    one_shot(&conds, |m, _| {
        m.ai.mind.set(Mem::IsSniffing, Val::Unit);
        let wait = m.rng.range(100, 200) as i64;
        m.ai.mind.set_for(Mem::SniffCooldown, Val::Unit, wait);
        m.ai.mind.erase(Mem::WalkTarget);
        m.set_pose(pose::SNIFFING);
        true
    })
}

fn stand_up(m: &mut Mob, from: i32) {
    if m.pose() == from {
        m.set_pose(pose::STANDING);
    }
}

/// `Emerging`.
#[derive(Clone)]
struct Emerging;

impl Run for Emerging {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::IsEmerging, Present), (Mem::WalkTarget, Absent), (Mem::LookTarget, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (EMERGE, EMERGE)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_pose(pose::EMERGING);
        sound(m, cx, "entity.warden.emerge", "", 5.0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        stand_up(m, pose::EMERGING);
    }
}

/// `ForceUnmount`.
#[derive(Clone)]
struct ForceUnmount;

impl Run for ForceUnmount {
    fn conds(&self) -> &[(Mem, Status)] {
        &[]
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.vehicle.is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        cx.push(Action::Dismount { id: m.id });
    }
}

/// `Digging`: into the ground, and gone.
#[derive(Clone)]
struct Digging;

impl Run for Digging {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::AttackTarget, Absent), (Mem::WalkTarget, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (DIG, DIG)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.on_ground || m.in_water() || m.in_lava()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.removed
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.on_ground {
            m.set_pose(pose::DIGGING);
            sound(m, cx, "entity.warden.dig", "", 5.0);
        } else {
            sound(m, cx, "entity.warden.agitated", "agitated", 5.0);
            self.stop(m, cx);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.removed = true;
    }
}

/// `Sniffing`: it finds out about the nearest thing around, and minds it if it is close.
#[derive(Clone)]
struct Sniffing;

impl Run for Sniffing {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::IsSniffing, Present),
            (Mem::AttackTarget, Absent),
            (Mem::WalkTarget, Absent),
            (Mem::LookTarget, Registered),
            (Mem::NearestAttackable, Registered),
            (Mem::DisturbanceLocation, Registered),
            (Mem::SniffCooldown, Registered),
        ]
    }
    fn duration(&self) -> (i32, i32) {
        (SNIFF, SNIFF)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        sound(m, cx, "entity.warden.sniff", "", 5.0);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        stand_up(m, pose::SNIFFING);
        m.ai.mind.erase(Mem::IsSniffing);
        let Some(e) = ent(m, cx, Mem::NearestAttackable).filter(|e| can_target(m, cx, e)) else { return };
        if closer_than(m, e, 6.0, 20.0) {
            suspect(m, cx, Some(e.id), ANGER, true);
        }
        if !m.ai.mind.has(Mem::DisturbanceLocation) {
            disturb(m, cx, e.block_pos());
        }
    }
}

/// `Roar`: then it attacks.
#[derive(Clone)]
struct Roar;

impl Run for Roar {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::RoarTarget, Present), (Mem::AttackTarget, Absent), (Mem::RoarSoundCooldown, Registered), (Mem::RoarSoundDelay, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (ROAR, ROAR)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.ai.mind.set_for(Mem::RoarSoundDelay, Val::Unit, 25);
        m.ai.mind.erase(Mem::WalkTarget);
        let target = ent(m, cx, Mem::RoarTarget);
        if let Some(t) = target {
            tasks::look_at_entity(m, t);
        }
        m.set_pose(pose::ROARING);
        suspect(m, cx, target.map(|t| t.id), 20, false);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.ai.mind.has(Mem::RoarSoundDelay) && !m.ai.mind.has(Mem::RoarSoundCooldown) {
            m.ai.mind.set_for(Mem::RoarSoundCooldown, Val::Unit, ROAR as i64 - 25);
            sound(m, cx, "entity.warden.roar", "", 3.0);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        stand_up(m, pose::ROARING);
        if let Some(t) = m.ai.mind.entity(Mem::RoarTarget) {
            attack(m, t);
        }
        m.ai.mind.erase(Mem::RoarTarget);
    }
}

/// `SonicBoom`: it goes through walls and armour.
#[derive(Clone)]
struct SonicBoom;

impl SonicBoom {
    fn in_range(m: &Mob, e: &Ent) -> bool {
        closer_than(m, e, 15.0, 20.0)
    }

    fn fire(m: &mut Mob, cx: &mut Cx, t: &Ent) {
        // From its chest (`EntityAttachment.WARDEN_CHEST`).
        let from = [m.pos[0], m.pos[1] + 1.6_f32 as f64 * m.scale() as f64, m.pos[2]];
        let eye = t.eye();
        let d = [eye[0] - from[0], eye[1] - from[1], eye[2] - from[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let dir = if len < 1.0e-5_f32 as f64 { [0.0; 3] } else { d.map(|v| v / len) };
        for i in 1..len.floor() as i32 + 7 {
            let pos = [0, 1, 2].map(|a| from[a] + dir[a] * i as f64);
            cx.push(Action::Particles { name: "sonic_boom", item: "", pos, spread: [0.0; 3], speed: 0.0, count: 1 });
        }
        sound(m, cx, "entity.warden.sonic_boom", "sonic_boom", 3.0);
        let push = Some([dir[0] * 2.5, dir[1] * 0.5, dir[2] * 2.5]);
        cx.push(Action::Hurt {
            target: t.id,
            amount: 10.0,
            damage: Damage::by(DamageKind::SonicBoom, m.id),
            knockback: None,
            event_only: false,
            on_hit: OnHit { push, ..Default::default() },
        });
    }
}

impl Run for SonicBoom {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::AttackTarget, Present), (Mem::SonicBoomCooldown, Absent), (Mem::SonicBoomSoundCooldown, Registered), (Mem::SonicBoomSoundDelay, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (BOOM, BOOM)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        ent(m, cx, Mem::AttackTarget).is_some_and(|t| Self::in_range(m, t))
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.ai.mind.set_for(Mem::AttackCoolingDown, Val::Bool(true), BOOM as i64);
        m.ai.mind.set_for(Mem::SonicBoomSoundDelay, Val::Unit, BOOM_CHARGE);
        cx.push(Action::EntityEvent { id: m.id, event: 62 });
        // Bedrock shows it by a flag.
        m.data.set_lifetime(1);
        sound(m, cx, "entity.warden.sonic_charge", "sonic_charge", 3.0);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let target = ent(m, cx, Mem::AttackTarget);
        if let Some(t) = target {
            nav::look_at(m, t.pos);
        }
        if m.ai.mind.has(Mem::SonicBoomSoundDelay) || m.ai.mind.has(Mem::SonicBoomSoundCooldown) {
            return;
        }
        m.ai.mind.set_for(Mem::SonicBoomSoundCooldown, Val::Unit, BOOM as i64 - BOOM_CHARGE);
        if let Some(t) = target.filter(|t| can_target(m, cx, t) && Self::in_range(m, t)) {
            Self::fire(m, cx, t);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.data.set_lifetime(0);
        m.ai.mind.set_for(Mem::SonicBoomCooldown, Val::Unit, 40);
    }
}

/// `SetEntityLookTarget` for whom it attacks.
fn look_at_target() -> Box<dyn Task> {
    one_shot(&[(Mem::LookTarget, Absent), (Mem::NearestVisibleLivingEntities, Present)], |m, cx| {
        let range = m.follow_range();
        let target = m.ai.mind.entity(Mem::AttackTarget);
        let seen = sense::find_closest(m, cx, |m, e| Some(e.id) == target && m.dist_sqr(e.pos) <= range * range);
        let Some(t) = seen.and_then(|id| cx.scene.get(id)) else { return false };
        tasks::look_at_entity(m, t);
        true
    })
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::Players).sensor(PreySensor);
    b.memories(&[Mem::RecentProjectile, Mem::TouchCooldown, Mem::VibrationCooldown]);
    b.activity(Activity::Core, 0, vec![swim(0.8), look_at_suspicion(), tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink()]);
    b.activity_needing(Activity::Emerge, 5, vec![timed(Emerging)], Mem::IsEmerging);
    b.activity_if(Activity::Dig, 0, vec![timed(ForceUnmount), timed(Digging)], &[(Mem::RoarTarget, Absent), (Mem::DigCooldown, Absent)]);
    let stroll = run_one_if(&[(Mem::IsSniffing, Absent)], vec![(tasks::random_stroll(0.5), 2), (do_nothing(30, 60), 1)]);
    b.activity(Activity::Idle, 10, vec![set_roar_target(), try_to_sniff(), stroll]);
    b.activity_needing(Activity::Roar, 10, vec![timed(Roar)], Mem::RoarTarget);
    let lost = |m: &mut Mob, cx: &Cx, t: &Ent| Level::of(anger(m)) != Level::Angry || !can_target(m, cx, t);
    let forget = |m: &mut Mob, cx: &mut Cx, t: Option<&Ent>| {
        // (One that left the level is no suspect any more, or will be back.)
        if let Some(t) = t.filter(|t| !can_target(m, cx, t)) {
            st(m).clear(t.id);
        }
        stay(m);
    };
    let keep_at_it = one_shot(&[(Mem::DigCooldown, Registered)], |m, _| {
        stay(m);
        true
    });
    b.activity_needing(
        Activity::Fight,
        10,
        vec![
            keep_at_it,
            tasks::stop_attacking_if_target_invalid_with(lost, forget, false),
            look_at_target(),
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.2),
            timed(SonicBoom),
            tasks::melee_attack(18),
        ],
        Mem::AttackTarget,
    );
    let go_there = tasks::go_to_target_location(Mem::DisturbanceLocation, 2, 0.7);
    b.activity_needing(Activity::Investigate, 5, vec![set_roar_target(), go_there], Mem::DisturbanceLocation);
    b.activity_needing(Activity::Sniff, 5, vec![set_roar_target(), timed(Sniffing)], Mem::IsSniffing);
    b.install(m);
    m.ai.mind.use_default_activity();
}

/// `updateActivity`'s order.
const ACTIVITIES: [Activity; 7] = [Activity::Emerge, Activity::Dig, Activity::Roar, Activity::Fight, Activity::Investigate, Activity::Sniff, Activity::Idle];

fn show_anger(m: &mut Mob) {
    let now = anger(m);
    m.data.set_int(meta::WARDEN_CLIENT_ANGER_LEVEL, now);
}

impl Behavior for Warden {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 5;
        m.ai.nav.can_float = true;
        m.ai.set_malus(PathType::UnpassableRail, 0.0);
        m.ai.set_malus(PathType::Damaging, 8.0);
        m.ai.set_malus(PathType::PowderSnow, 8.0);
        m.ai.set_malus(PathType::Lava, 8.0);
        m.ai.set_malus(PathType::Fire, 0.0);
        m.ai.set_malus(PathType::FireInNeighbor, 0.0);
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        m.ai.mind.set_for(Mem::DigCooldown, Val::Unit, PATIENCE);
        if m.spawn_reason == SpawnReason::Triggered {
            m.set_pose(pose::EMERGING);
            m.ai.mind.set_for(Mem::IsEmerging, Val::Unit, EMERGE as i64);
            sound(m, cx, "entity.warden.agitated", "", 5.0);
        }
        spawn::finalize_base(m, cx, group);
    }
    /// One that has to stay (a name, a leash) never digs itself in.
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if m.persistent || self.requires_persistence(m) {
            stay(m);
        }
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        if (m.age as i64 + m.id as i64) % 120 == 0 {
            cx.push(Action::Darkness { pos: m.pos, radius: 20.0, team: m.team.clone() });
        }
        if m.age % 20 == 0 {
            let mut s = std::mem::take(st(m));
            s.tick(m, cx, can_target);
            *st(m) = s;
            show_anger(m);
        }
        m.ai.mind.set_activity_to_first_valid(&ACTIVITIES);
        brain::sync_target(m, cx);
        m.data.set_attack_pose(0, false, m.target.unwrap_or(0));
    }

    // ----- its body -----
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if buried(m) { (m.t.width, 1.0, 0.85) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    fn spawn_data(&self, m: &Mob) -> i32 {
        (m.pose() == pose::EMERGING) as i32
    }
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }
    fn path_is_flat(&self) -> bool {
        true
    }
    fn can_ride(&self, _m: &Mob) -> bool {
        false
    }
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn ignores_explosions(&self, m: &Mob) -> bool {
        buried(m)
    }
    fn invulnerable_to(&self, m: &Mob, _cx: &Cx, d: &Damage) -> Option<bool> {
        (buried(m) && !d.kind.bypasses_invulnerability()).then_some(true)
    }
    fn pushable(&self, m: &Mob) -> bool {
        !buried(m)
    }
    fn do_push(&self, m: &mut Mob, cx: &mut Cx, other: &Ent) {
        if !m.no_ai && !m.ai.mind.has(Mem::TouchCooldown) {
            m.ai.mind.set_for(Mem::TouchCooldown, Val::Unit, 20);
            suspect(m, cx, Some(other.id), ANGER, true);
            disturb(m, cx, other.block_pos());
        }
    }

    // ----- fighting -----
    fn can_attack(&self, m: &Mob, target: &Ent) -> bool {
        prey(m, target)
    }
    fn disables_blocking(&self) -> f32 {
        5.0
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        cx.push(Action::EntityEvent { id: m.id, event: 4 });
        let pitch = combat::voice_pitch(m);
        combat::mob_sound(m, cx, "entity.warden.attack_impact", "attack", 10.0, pitch);
        m.ai.mind.set_for(Mem::SonicBoomCooldown, Val::Unit, 40);
        combat::do_hurt_target(m, cx, target);
    }
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        let hurt = combat::living_hurt(m, cx, d, amount);
        if !m.no_ai && !buried(m) {
            suspect(m, cx, d.attacker, Level::ANGRY + 20, false);
            let attacker = d.attacker.and_then(|a| cx.scene.get(a)).filter(|a| a.living());
            if let Some(a) = attacker.filter(|a| !m.ai.mind.has(Mem::AttackTarget) && (d.direct == d.attacker || m.dist_sqr(a.pos) < 25.0)) {
                attack(m, a.id);
            }
        }
        Some(hurt)
    }

    // ----- hearing -----
    fn vibration_user(&self) -> Option<User> {
        Some(User::Warden)
    }
    fn can_receive_vibration(&self, m: &Mob, heard: &Heard) -> bool {
        let deaf = m.no_ai || !m.alive() || m.ai.mind.has(Mem::VibrationCooldown) || buried(m);
        !deaf && heard.in_border && heard.source.is_none_or(|e| !e.living() || prey(m, e))
    }
    fn on_vibration(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], _event: GameEvent, source: Option<i32>, projectile_owner: Option<i32>, _distance: f32) {
        if !m.alive() {
            return;
        }
        m.ai.mind.set_for(Mem::VibrationCooldown, Val::Unit, 40);
        cx.push(Action::EntityEvent { id: m.id, event: 61 });
        let pitch = combat::voice_pitch(m);
        combat::mob_sound(m, cx, "entity.warden.tendril_clicks", "", 5.0, pitch);
        let mut suspicious = pos;
        if let Some(owner) = projectile_owner {
            // The first shot only makes it look where that hit, the next one at the shooter.
            if let Some(o) = cx.scene.get(owner).filter(|o| m.dist_sqr(o.pos) < 900.0) {
                if m.ai.mind.has(Mem::RecentProjectile) {
                    if can_target(m, cx, o) {
                        suspicious = o.block_pos();
                    }
                    suspect(m, cx, Some(owner), ANGER, true);
                } else {
                    suspect(m, cx, Some(owner), 10, true);
                }
            }
            m.ai.mind.set_for(Mem::RecentProjectile, Val::Unit, 100);
        } else {
            suspect(m, cx, source, ANGER, true);
        }
        if Level::of(anger(m)) != Level::Angry {
            let top = suspects(m).and_then(|s| s.top(m, cx, can_target));
            if projectile_owner.is_some() || top.is_none() || top == source {
                disturb(m, cx, suspicious);
            }
        }
    }

    // ----- sounds -----
    fn sound_volume(&self, _m: &Mob) -> f32 {
        4.0
    }
    // Bedrock's client plays these by itself (bedrock/mobs.rs tells it which voice).
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.warden.hurt", "")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.warden.death", "")
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.pose() == pose::ROARING || buried(m) {
            return ("", "");
        }
        let java = match Level::of(anger(m)) {
            Level::Calm => "entity.warden.ambient",
            Level::Agitated => "entity.warden.agitated",
            Level::Angry => "entity.warden.angry",
        };
        (java, "")
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(s) = suspects(m) {
            c.insert("anger", Tag::Compound(s.save()));
        }
        c.insert("listener", Tag::Compound(m.vibration.as_deref().cloned().unwrap_or_default().save()));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        *st(m) = Suspects::load(c.compound("anger"));
        show_anger(m);
        m.vibration = Some(Box::new(Data::load(c.compound("listener"))));
    }
}
