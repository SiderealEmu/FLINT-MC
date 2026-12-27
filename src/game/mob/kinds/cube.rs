//! Slimes and magma cubes (vanilla `AbstractCubeMob`, `Slime`, `MagmaCube`): cubes of size
//! 1 to 127 that hop about in a random direction, hop faster at players (and iron golems)
//! within 4 blocks up or down, and hurt what they touch. Size scales their box, health
//! (size²), speed, damage and experience; a dead cube bigger than 1 splits into two to four
//! cubes of half its size. Tiny slimes do no harm; magma cubes always do (2 more), hop four
//! times less often but higher, leap out of lava and wear size × 3 armour.

use crate::game::mob::scene::Kinds;
use super::super::attrs::Attrs;
use super::super::convert;
use super::super::difficulty;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::combat::within_melee_range;
use super::super::goals::target::NearestAttackableTarget;
use super::super::goals::{can_attack, line_of_sight};
use super::super::nav::{MoveKind, Op};
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, HitSound, Mob, OnHit, SpawnReason, Spawned, own, rotlerp, combat};
use super::{Behavior, Kind};
use crate::game::DamageKind;
use crate::game::effect;
use crate::game::loot::This;
use crate::nbt::{Compound, Tag};

pub struct Cube {
    magma: bool,
}

pub static SLIME: Cube = Cube { magma: false };
pub static MAGMA_CUBE: Cube = Cube { magma: true };

/// `AbstractCubeMob.MAX_SIZE`.
pub const MAX_SIZE: i32 = 127;

/// `getSize`.
pub fn size(m: &Mob) -> i32 {
    m.data.int(meta::ABSTRACT_CUBE_MOB_ID_SIZE)
}

/// `isTiny`.
pub fn tiny(m: &Mob) -> bool {
    size(m) <= 1
}

/// `setSize(size, updateHealth)` with each type's extras: the size sets health (size²),
/// speed, attack damage and experience; magma cubes also get armour.
pub fn set_size(m: &mut Mob, size: i32, update_health: bool) {
    let actual = size.clamp(1, MAX_SIZE);
    m.data.set_int(meta::ABSTRACT_CUBE_MOB_ID_SIZE, actual);
    size_attrs(m.ty, &mut m.attrs, size);
    if update_health {
        let max = m.max_health();
        m.set_health(max);
    }
    if m.ty != ty::SULFUR_CUBE {
        m.xp_reward = actual;
    }
}

fn size_attrs(kind: u16, attrs: &mut Attrs, size: i32) {
    let actual = size.clamp(1, MAX_SIZE);
    // Sulfur cubes: 4 a size (`setCubeMobHealth`).
    let health = if kind == ty::SULFUR_CUBE { 4 * actual } else { actual * actual };
    attrs.set_base(attr::MAX_HEALTH, health as f64);
    attrs.set_base(attr::MOVEMENT_SPEED, (0.2_f32 + 0.1_f32 * actual as f32) as f64);
    if kind == ty::SULFUR_CUBE {
        return;
    }
    attrs.set_base(attr::ATTACK_DAMAGE, actual as f64);
    if kind == ty::MAGMA_CUBE {
        // Vanilla uses the size asked for here, not the clamped one.
        attrs.set_base(attr::ARMOR, (size * 3) as f64);
    }
}

/// What reading data does to the attributes of a cube that is there before those in the data
/// are read: the size's come back.
pub fn attrs_before(kind: u16, attrs: &mut Attrs, c: &Compound) {
    if matches!(kind, ty::SLIME | ty::MAGMA_CUBE | ty::SULFUR_CUBE) {
        size_attrs(kind, attrs, c.int("Size").map_or(0, |v| v as i32).wrapping_add(1));
    }
}

/// `CubeMobMoveControl` and what the landing squish remembers.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// The heading the cube turns to (`CubeMobMoveControl.yRot`).
    pub yrot: f32,
    pub jump_delay: i32,
    /// Hops three times as often (`isAggressive`: it can hurt its target, or follows food).
    pub hasty: bool,
    pub was_on_ground: bool,
}

pub(super) fn state(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Cube(_) | Kind::SulfurCube(_)) {
        m.kind = Kind::Cube(State::default());
    }
    match &mut m.kind {
        Kind::Cube(s) => s,
        Kind::SulfurCube(s) => &mut s.cube,
        _ => unreachable!(),
    }
}

/// `CubeMobMoveControl.setDirection`.
pub(super) fn set_direction(m: &mut Mob, yaw: f32, hasty: bool) {
    let s = state(m);
    s.yrot = yaw;
    s.hasty = hasty;
}

/// `CubeMobMoveControl.setWantedMovement`.
pub(super) fn set_wanted_movement(m: &mut Mob, speed: f64) {
    m.ai.mover.speed = speed;
    m.ai.mover.op = Op::MoveTo;
}

/// `getSoundPitch`.
pub(super) fn sound_pitch(m: &mut Mob) -> f32 {
    let adjust = if tiny(m) { 1.4 } else { 0.8 };
    ((m.rng.float() - m.rng.float()) * 0.2 + 1.0) * adjust
}

/// `CubeMobMoveControl.tick`: turn up to 90° a tick, and hop when on the ground, with
/// `jump_delay` ticks (a third when hasty) until the next hop. True when it hops: the jump
/// sound is the caller's.
pub(super) fn move_control(m: &mut Mob, jump_delay: impl FnOnce(&mut Mob) -> i32) -> bool {
    let want = state(m).yrot;
    m.yaw = rotlerp(m.yaw, want, 90.0);
    m.head_yaw = m.yaw;
    m.body_yaw = m.yaw;
    if m.ai.mover.op != Op::MoveTo {
        m.zza = 0.0;
        return false;
    }
    m.ai.mover.op = Op::Wait;
    let speed = (m.ai.mover.speed * m.attr(attr::MOVEMENT_SPEED)) as f32;
    m.set_speed(speed);
    if !m.on_ground {
        return false;
    }
    let delay = state(m).jump_delay;
    state(m).jump_delay = delay - 1;
    if delay > 0 {
        m.xxa = 0.0;
        m.zza = 0.0;
        m.set_speed(0.0);
        return false;
    }
    let mut next = jump_delay(m);
    if state(m).hasty {
        next /= 3;
    }
    state(m).jump_delay = next;
    m.ai.jump.jump();
    true
}

/// The end of `AbstractCubeMob.tick`: whether the cube landed in this tick. Bedrock draws
/// the squash and stretch from an event in the actor data (1 landed, 2 took off).
pub(super) fn landed(m: &mut Mob) -> bool {
    let (ground, was) = (m.on_ground, state(m).was_on_ground);
    state(m).was_on_ground = ground;
    if ground != was {
        m.data.set_client_event(if ground { 1 } else { 2 });
    }
    ground && !was
}

/// `playSound(getSquishSound(), ..)`: how high a landing squish sounds.
pub(super) fn squish_pitch(m: &mut Mob) -> f32 {
    ((m.rng.float() - m.rng.float()) * 0.2 + 1.0) / 0.8
}

impl Cube {
    /// `canDealDamage`: tiny slimes are harmless.
    fn can_deal_damage(&self, m: &Mob) -> bool {
        (self.magma || !tiny(m)) && !m.no_ai
    }
    /// `getAttackDamage`.
    fn attack_damage(&self, m: &Mob) -> f32 {
        m.attr(attr::ATTACK_DAMAGE) as f32 + if self.magma { 2.0 } else { 0.0 }
    }
    /// `getJumpDelay`.
    fn jump_delay(&self, m: &mut Mob) -> i32 {
        let d = m.rng.int(20) + 10;
        if self.magma { d * 4 } else { d }
    }
    fn jump_sound(&self, m: &Mob) -> &'static str {
        match (self.magma, tiny(m)) {
            (true, _) => "entity.magma_cube.jump",
            (false, true) => "entity.slime.jump_small",
            (false, false) => "entity.slime.jump",
        }
    }
    fn squish_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        match (self.magma, tiny(m)) {
            (true, true) => ("entity.magma_cube.squish_small", "squish.small"),
            (true, false) => ("entity.magma_cube.squish", "squish.big"),
            (false, true) => ("entity.slime.squish_small", "squish.small"),
            (false, false) => ("entity.slime.squish", "squish.big"),
        }
    }
    /// `dealDamage`: a touch hurts if the cube can reach and see its victim.
    fn deal_damage(&self, m: &mut Mob, cx: &mut Cx, t: &Ent) {
        if !m.alive() || !cx.scene.teams().may_harm(&t.team, &m.team) || !within_melee_range(m, t) || !line_of_sight(m, cx, t) {
            return;
        }
        let amount = self.attack_damage(m);
        let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
        let sound = (!m.silent).then(|| HitSound {
            java: "entity.slime.attack",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch,
            source: 5,
            mob: Some((m.ty, false)),
        });
        cx.push(Action::Hurt {
            target: t.id,
            amount,
            damage: Damage { kind: DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
            knockback: None,
            event_only: false,
            on_hit: OnHit { sound, ..OnHit::default() },
        });
    }
}

fn iron_golem(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

/// Players only within 4 blocks up or down.
fn level_with(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    (e.pos[1] - m.pos[1]).abs() <= 4.0
}

// ----- goals -----

/// `CubeMobAttackGoal`: face the target and hop at it, faster when the hops can hurt; it
/// tires after 300 ticks.
#[derive(Clone)]
struct CubeAttack {
    tired: i32,
}

impl Goal for CubeAttack {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| can_attack(m, cx, t))
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.tired = reduced(300);
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| can_attack(m, cx, t)) {
            return false;
        }
        self.tired -= 1;
        self.tired > 0
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = m.target.and_then(|t| cx.scene.get(t)).cloned() {
            m.look_at_entity(&t, 10.0, 10.0);
        }
        let hasty = if m.ty == ty::MAGMA_CUBE { MAGMA_CUBE.can_deal_damage(m) } else { SLIME.can_deal_damage(m) };
        set_direction(m, m.yaw, hasty);
    }
    crate::goal_any!();
}

/// `CubeMobFloatGoal`: hop up out of water and lava.
#[derive(Clone)]
pub(super) struct CubeFloat;

impl Goal for CubeFloat {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.in_liquid()
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.rng.float() < 0.8 {
            m.ai.jump.jump();
        }
        set_wanted_movement(m, 1.2);
    }
    crate::goal_any!();
}

/// `CubeMobKeepOnJumpingGoal`.
#[derive(Clone)]
pub(super) struct KeepOnJumping;

impl Goal for KeepOnJumping {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.vehicle.is_none()
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_wanted_movement(m, 1.0);
    }
    crate::goal_any!();
}

/// `CubeMobRandomDirectionGoal`: without a target, pick a new heading now and then.
#[derive(Clone, Default)]
pub(super) struct RandomDirection {
    chosen: f32,
    next: i32,
}

impl Goal for RandomDirection {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_none() && (m.on_ground || m.in_liquid() || m.has_effect(effect::LEVITATION))
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.next -= 1;
        if self.next <= 0 {
            let r = 40 + m.rng.int(60);
            self.next = adjusted(self, r);
            self.chosen = m.rng.int(360) as f32;
        }
        set_direction(m, self.chosen, false);
    }
    crate::goal_any!();
}

impl Behavior for Cube {
    fn can_be_a_baby(&self, _m: &Mob) -> bool {
        false
    }
    fn create(&self, m: &mut Mob) {
        m.data.set_int(meta::ABSTRACT_CUBE_MOB_ID_SIZE, 1);
        set_size(m, 1, true);
        m.ai.mover.kind = MoveKind::Custom;
        state(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.can_float = true;
        m.ai.goals.add(1, CubeFloat);
        m.ai.goals.add(2, CubeAttack { tired: 0 });
        m.ai.goals.add(4, RandomDirection::default());
        m.ai.goals.add(5, KeepOnJumping);
        m.ai.targets.add(1, NearestAttackableTarget::players(true).selector(level_with));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !group.started {
            *group = Group::ageable(false, 0.05);
        }
        spawn::finalize_base(m, cx, group);
        // setSpawnSize: 1, 2 or 4, bigger more often where the local difficulty is high.
        let special = difficulty::at(cx, m.block_pos()).special();
        let mut scale = m.rng.int(3);
        if scale < 2 && m.rng.float() < 0.5 * special {
            scale += 1;
        }
        set_size(m, 1 << scale, true);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let s = size(m) as f32;
        (m.t.width * s, m.t.height * s, m.t.eye * s)
    }
    fn seat(&self, m: &Mob, _index: usize) -> [f64; 3] {
        // (Young cubes are no smaller, but the usual half of the young counts here.)
        let young = if m.is_baby() { 0.5 } else { 1.0 };
        [0.0, m.height() - 0.015625 * size(m) as f64 * m.scale() * young, 0.0]
    }
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if move_control(m, |m| self.jump_delay(m)) {
            let (volume, pitch) = (self.sound_volume(m), sound_pitch(m));
            let java = self.jump_sound(m);
            if !m.silent {
                combat::mob_sound(m, cx, java, "jump", volume, pitch);
            }
        }
    }
    fn jump_from_ground(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        // No sprint boost and no keeping a faster rise; magma cubes hop higher with size.
        let boost = if self.magma { size(m) as f32 * 0.1 } else { 0.0 };
        m.vel[1] = (super::super::motion::jump_power(m, cx) + boost) as f64;
        m.mark_moved();
        true
    }
    fn jump_in_liquid(&self, m: &mut Mob, lava: bool) {
        if self.magma && lava {
            m.vel[1] = (0.22_f32 + size(m) as f32 * 0.05) as f64;
            m.mark_moved();
        } else {
            m.vel[1] += 0.04_f32 as f64;
        }
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        0
    }
    fn sound_source(&self, _m: &Mob) -> u8 {
        5
    }
    fn sound_volume(&self, m: &Mob) -> f32 {
        0.4 * size(m) as f32
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        let java = match (self.magma, tiny(m)) {
            (true, true) => "entity.magma_cube.hurt_small",
            (true, false) => "entity.magma_cube.hurt",
            (false, true) => "entity.slime.hurt_small",
            (false, false) => "entity.slime.hurt",
        };
        (java, "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        let java = match (self.magma, tiny(m)) {
            (true, true) => "entity.magma_cube.death_small",
            (true, false) => "entity.magma_cube.death",
            (false, true) => "entity.slime.death_small",
            (false, false) => "entity.slime.death",
        };
        (java, "death")
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        // The squish of a landing.
        if landed(m) {
            let (java, bedrock) = self.squish_sound(m);
            let volume = self.sound_volume(m);
            let pitch = squish_pitch(m);
            if !m.silent {
                combat::mob_sound(m, cx, java, bedrock, volume, pitch);
            }
        }
    }
    fn touched_by_players(&self) -> bool {
        true
    }
    fn player_touch(&self, m: &mut Mob, cx: &mut Cx, player: &Ent) {
        if self.can_deal_damage(m) {
            self.deal_damage(m, cx, player);
        }
    }
    fn splits(&self, m: &Mob) -> bool {
        size(m) > 1
    }
    fn removed_dead(&self, m: &mut Mob, cx: &mut Cx) {
        if self.splits(m) {
            let count = 2 + m.rng.int(3);
            split(m, cx, count, |_| {});
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.cube_size = Some(size(m));
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        save(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        load(m, c);
    }
}

/// `AbstractCubeMob.addAdditionalSaveData`.
pub(super) fn save(m: &Mob, c: &mut Compound) {
    c.insert("Size", Tag::Int(size(m) - 1));
    let was = match &m.kind {
        Kind::Cube(s) => s.was_on_ground,
        Kind::SulfurCube(s) => s.cube.was_on_ground,
        _ => false,
    };
    c.insert("wasOnGround", Tag::Byte(was as i8));
}

/// `AbstractCubeMob.readAdditionalSaveData`.
pub(super) fn load(m: &mut Mob, c: &Compound) {
    // Vanilla sets the size before the living data loads: saved attributes and health
    // then win over the size's, and a cube without saved health has full health.
    let size = c.int("Size").map_or(0, |v| v as i32);
    set_size(m, size.wrapping_add(1), false);
    if let Some(l) = c.list("attributes") {
        m.load_attributes(l);
    }
    let health = c.float("Health").map_or(m.max_health(), |h| h as f32);
    m.set_health(health);
    state(m).was_on_ground = c.flag("wasOnGround");
}

/// The most of them that plugins get out of one.
pub const MOST: i32 = 16;

/// `AbstractCubeMob.remove`: a dead cube bigger than 1 splits into `count` half-size cubes
/// around where it was; `set_up` makes each what its type needs.
pub(super) fn split(m: &mut Mob, cx: &mut Cx, count: i32, set_up: fn(&mut Mob)) {
    let size = size(m);
    let offset = m.width() as f32 / 2.0;
    // (Plugins may want more of them: those stand where the others do.)
    let mut young = Vec::new();
    for i in 0..if cx.ask_splits { MOST.max(count) } else { count } {
        let i = i % 4;
        let xd = ((i % 2) as f32 - 0.5) * offset;
        let zd = ((i / 2) as f32 - 0.5) * offset;
        let mut to = Mob::new(m.ty, 0, m.pos, SpawnReason::Triggered);
        convert::common(m, &mut to, false);
        set_size(&mut to, size / 2, true);
        own::like(m, &mut to);
        to.pos = [m.pos[0] + xd as f64, m.pos[1] + 0.5, m.pos[2] + zd as f64];
        to.old_pos = to.pos;
        to.yaw = m.rng.float() * 360.0;
        to.old_yaw = to.yaw;
        to.head_yaw = m.rng.float() * 360.0;
        to.pitch = 0.0;
        set_up(&mut to);
        if cx.ask_splits {
            young.push(Spawned(Box::new(to)));
        } else {
            cx.push(Action::Converted { from: m.id, rider: None, mount: None, team: m.team.clone(), mob: Spawned(Box::new(to)) });
        }
    }
    if cx.ask_splits {
        cx.push(Action::Splits { from: m.id, count: count as usize, team: m.team.clone(), young });
    }
}
