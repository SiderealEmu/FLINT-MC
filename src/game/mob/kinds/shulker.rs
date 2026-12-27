//! Shulkers (vanilla `Shulker`).
//!
//! A shulker sits in one block, holding on to a full face of a block next to it. Closed it
//! has 20 more armour and arrows bounce off; now and then it peeks out, and with a player in
//! sight (level with it, by the face it sits on) it opens and shoots homing bullets. Its
//! shell is solid, and opening pushes whatever is in the way. Without a face to hold it
//! takes another one or teleports up to eight blocks; so it does when badly hurt, and when
//! another shulker's bullet hits it open it may leave a new shulker behind.

use crate::game::mob::scene::Kinds;
use super::super::combat;
use super::super::goal::{Goal, flag, reduced};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, follow_distance};
use super::super::nav::{LookKind, rotate_towards};
use super::super::scene::Ent;
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, SpawnReason, Spawned, motion, projectile as pj, sin, teleport, types};
use super::animal::BlockTag;
use super::{Behavior, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::collide::{self, Who};
use crate::game::gameevent::GameEvent;
use crate::game::physics::Aabb;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

pub struct Shulker;

pub static SHULKER: Shulker = Shulker;

static NO_TELEPORT_TO: BlockTag = BlockTag::new("shulker_does_not_teleport_to");

/// The armour of a closed shell (`COVERED_ARMOR_MODIFIER`).
const COVERED: &str = "minecraft:covered";
const NO_COLOR: u8 = 16;
/// `Direction`, by its 3D data value.
const DOWN: u8 = 0;
pub const STEP: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// What a shulker keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `currentPeekAmount`: how far the shell is open now (0 to 1), and a tick ago.
    peek: f32,
    old_peek: f32,
    /// The block it was last in: elsewhere it closes (`setPos`).
    at: Option<[i32; 3]>,
    riding: bool,
}

fn get(m: &Mob) -> State {
    if let Kind::Shulker(s) = &m.kind { *s } else { State::default() }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Shulker(_)) {
        m.kind = Kind::Shulker(State::default());
    }
    match &mut m.kind {
        Kind::Shulker(s) => s,
        _ => unreachable!(),
    }
}

/// `getAttachFace`: the side its block to hold on to is on.
pub fn face(m: &Mob) -> u8 {
    (m.data.int(meta::SHULKER_ATTACH_FACE) as u8).min(5)
}

fn set_face(m: &mut Mob, face: u8) {
    m.data.set_int(meta::SHULKER_ATTACH_FACE, face as i32);
}

/// `getRawPeekAmount`: how far it wants to be open, in percent.
pub fn raw_peek(m: &Mob) -> u8 {
    m.data.get(meta::SHULKER_PEEK).as_byte()
}

/// `isClosed`.
fn closed(m: &Mob) -> bool {
    raw_peek(m) == 0
}

/// The dye it is coloured with, 16 for none.
pub fn color(m: &Mob) -> u8 {
    m.data.get(meta::SHULKER_COLOR).as_byte()
}

pub(crate) fn set_raw_peek(m: &mut Mob, cx: &mut Cx, amount: u8) {
    m.attrs.remove_modifier(attr::ARMOR, COVERED);
    let (sound, bedrock, event) = if amount == 0 {
        m.attrs.set_modifier(attr::ARMOR, COVERED, 20.0, 0);
        ("entity.shulker.close", "shulker.close", GameEvent::ContainerClose)
    } else {
        ("entity.shulker.open", "shulker.open", GameEvent::ContainerOpen)
    };
    play(m, cx, sound, bedrock, 1.0, 1.0);
    cx.push(Action::GameEvent { event, pos: m.pos, by: Some(m.id), state: None });
    m.data.set_byte(meta::SHULKER_PEEK, amount);
}

fn play(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
    if !m.silent {
        combat::mob_sound(m, cx, java, bedrock, volume, pitch);
    }
}

// ----- the shell -----

/// `getPhysicalPeek`: how far the lid is off, in blocks.
fn physical_peek(amount: f32) -> f32 {
    0.5 - sin((0.5 + amount) * std::f32::consts::PI) * 0.5
}

/// `getScale`, at most 3 (`sanitizeScale`).
fn size(m: &Mob) -> f32 {
    (m.attrs.get(attr::SCALE) as f32).min(3.0)
}

/// `getProgressDeltaAabb`: the shell of a shulker at `pos` opening along `dir`, between two
/// amounts (-1: all of it).
pub fn shell(size: f32, dir: u8, from: f32, to: f32, pos: [f64; 3]) -> Aabb {
    let s = size as f64;
    let (most, least) = (from.max(to) as f64, from.min(to) as f64);
    let mut b = Aabb { min: [-s * 0.5, 0.0, -s * 0.5], max: [s * 0.5, s, s * 0.5] };
    for a in 0..3 {
        let step = STEP[dir as usize][a] as f64;
        if step > 0.0 {
            b.max[a] += most * s;
            b.min[a] += (1.0 + least) * s;
        } else if step < 0.0 {
            b.min[a] -= most * s;
            b.max[a] -= (1.0 + least) * s;
        }
        b.min[a] += pos[a];
        b.max[a] += pos[a];
    }
    b
}

/// `makeBoundingBox`.
pub fn bb(m: &Mob, pos: [f64; 3]) -> Aabb {
    shell(size(m), face(m) ^ 1, -1.0, physical_peek(get(m).peek), pos)
}

/// `setPos`: a shulker is always in the middle of a block, unless something carries it.
pub fn settle(m: &mut Mob) {
    if m.ty == ty::SHULKER && m.vehicle.is_none() {
        m.pos = [m.pos[0].floor() + 0.5, (m.pos[1] + 0.5).floor(), m.pos[2].floor() + 0.5];
        m.old_pos = m.pos;
        m.data.set_anchor(m.block_pos());
    }
}

/// Put somewhere by a spawn or a teleport: that alone does not close it (`setPosRaw`).
pub fn placed(m: &mut Mob) {
    settle(m);
    if let Kind::Shulker(s) = &mut m.kind {
        s.at = None;
    }
}

/// `updatePeekAmount` and `onPeekAmountChange`: the shell moves towards how open it wants to
/// be, pushing what is in the way.
fn move_shell(m: &mut Mob, cx: &mut Cx) {
    let target = raw_peek(m) as f32 * 0.01;
    let s = st(m);
    s.old_peek = s.peek;
    if s.peek == target {
        return;
    }
    s.peek = if s.peek < target { (s.peek + 0.05).min(target) } else { (s.peek - 0.05).max(target) };
    let (now, before) = (physical_peek(s.peek), physical_peek(s.old_peek));
    let (dir, size) = (face(m) ^ 1, size(m));
    let push = ((now - before) * size) as f64;
    if push <= 0.0 {
        return;
    }
    let step = STEP[dir as usize].map(|c| c as f64 * push);
    cx.push(Action::LidPush { by: m.id, area: shell(size, dir, before, now, m.pos), step });
}

// ----- where it can sit -----

/// `BlockState.entityCanStandOnFace`: the block's collision shape fills that side.
fn holds(cx: &Cx, m: &Mob, p: [i32; 3], side: u8) -> bool {
    if !cx.view.loaded(p[0], p[2]) {
        return false;
    }
    let state = cx.view.block(p[0], p[1], p[2]);
    let a = (side as usize / 2 + 1) % 3;
    let (u, v) = ((a + 1) % 3, (a + 2) % 3);
    let at = if side & 1 == 1 { 0.999_999_9 } else { 1.0e-7 };
    let rects: Vec<[f32; 4]> =
        collide::boxes(state, p, &Who::mob(m)).iter().filter(|b| b[a] <= at && b[a + 3] >= at).map(|b| [b[u], b[v], b[u + 3], b[v + 3]]).collect();
    collide::covers_unit_square(&rects)
}

/// `level.noCollision(this, box)`: no block and no solid entity in it.
fn free(cx: &Cx, m: &Mob, area: &Aabb) -> bool {
    motion::no_collision(m, cx, area)
}

/// `canStayAt`.
fn can_stay_at(m: &Mob, cx: &Cx, p: [i32; 3], face: u8) -> bool {
    let state = cx.view.block(p[0], p[1], p[2]);
    let r = registry();
    // Only the moving block a piston pushes through it is no reason to leave.
    if !r.info(state).has(bflag::AIR) && !(p == m.block_pos() && r.block_of(state).name == "moving_piston") {
        return false;
    }
    let d = STEP[face as usize];
    if !holds(cx, m, [p[0] + d[0], p[1] + d[1], p[2] + d[2]], face ^ 1) {
        return false;
    }
    let open = shell(size(m), face ^ 1, -1.0, 1.0, [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]);
    free(cx, m, &open.inflate(-1.0e-6, -1.0e-6, -1.0e-6))
}

/// `findAttachableSurface`.
fn find_face(m: &Mob, cx: &Cx, p: [i32; 3]) -> Option<u8> {
    (0..6).find(|&f| can_stay_at(m, cx, p, f))
}

/// `teleportSomewhere`: to a free block at most eight away on each axis, with a face to hold
/// on to.
pub fn teleport(m: &mut Mob, cx: &mut Cx) -> bool {
    if m.no_ai || !m.alive() || teleport::held(m, cx) {
        return false;
    }
    let from = m.block_pos();
    let (stood, held, mark) = (m.pos, face(m), cx.out.len());
    for _ in 0..5 {
        let to = from.map(|c| c + m.rng.range(-8, 8));
        if to[1] <= cx.dim.min_y || !cx.view.loaded(to[0], to[2]) || !registry().info(cx.view.block(to[0], to[1], to[2])).has(bflag::AIR) {
            continue;
        }
        if !cx.view.border().contains_block(to) {
            continue;
        }
        let cell = Aabb { min: to.map(|c| c as f64), max: to.map(|c| c as f64 + 1.0) };
        if !free(cx, m, &cell.inflate(-1.0e-6, -1.0e-6, -1.0e-6)) {
            continue;
        }
        let Some(face) = find_face(m, cx, to) else { continue };
        let d = STEP[face as usize];
        if NO_TELEPORT_TO.has(registry().block_index(cx.view.block(to[0] + d[0], to[1] + d[1], to[2] + d[2]))) {
            continue;
        }
        if m.vehicle.is_some() {
            cx.push(Action::Unseat { id: m.id });
        }
        if !m.passengers.is_empty() {
            cx.push(Action::Eject { vehicle: m.id, at: m.pos });
        }
        set_face(m, face);
        play(m, cx, "entity.shulker.teleport", "teleport", 1.0, 1.0);
        m.pos = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
        m.old_pos = m.pos;
        m.tracker.force = true;
        m.data.set_anchor(to);
        st(m).at = Some(to);
        cx.push(Action::GameEvent { event: GameEvent::Teleport, pos: from.map(|c| c as f64 + 0.5), by: Some(m.id), state: None });
        // The trail of particles: `BlockUtil.packDifferenceInPosition` with radius 8.
        let packed = (to[0] - from[0] + 8) << 16 | (to[1] - from[1] + 8) << 8 | (to[2] - from[2] + 8);
        cx.push(Action::LevelEvent { pos: from, java: 2016, bedrock: 0, data: packed });
        m.data.set_byte(meta::SHULKER_PEEK, 0);
        m.set_target(None);
        teleport::ask(m, cx, stood, Some(held), mark);
        return true;
    }
    false
}

/// It is at a place and holds on to this face, without a word to anybody.
pub fn put(m: &mut Mob, face: u8) {
    let at = m.block_pos();
    set_face(m, face);
    m.data.set_anchor(at);
    st(m).at = Some(at);
}

/// `hitByShulkerBullet`: it teleports, and the fewer shulkers there are around the likelier
/// it leaves another in its place.
fn hit_by_bullet(m: &mut Mob, cx: &mut Cx) {
    let (pos, area) = (m.pos, m.bb().inflate(8.0, 8.0, 8.0));
    if closed(m) || !teleport(m, cx) {
        return;
    }
    let others = cx.scene.near_of(&area, Kinds::One(ty::SHULKER)).filter(|e| e.ty == ty::SHULKER && e.id != m.id && e.alive() && e.bb.intersects(&area)).count();
    let own = m.bb().intersects(&area) as usize;
    let fails = (others + own) as f32 - 1.0;
    if m.rng.float() < fails / 5.0 {
        return;
    }
    let mut new = Mob::new(ty::SHULKER, 0, pos, SpawnReason::Breeding);
    new.data.set_byte(meta::SHULKER_COLOR, color(m));
    settle(&mut new);
    cx.push(Action::Spawn(Spawned(Box::new(new))));
}

// ----- goals -----

/// `ShulkerAttackGoal`: open up and shoot at the target within 20 blocks, every one to six
/// seconds.
#[derive(Clone, Default)]
struct Attack {
    time: i32,
}

impl Goal for Attack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.difficulty != Difficulty::Peaceful && m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| t.alive())
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.time = 20;
        set_raw_peek(m, cx, 100);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        set_raw_peek(m, cx, 0);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if cx.difficulty == Difficulty::Peaceful {
            return;
        }
        self.time -= 1;
        let Some(t) = m.target.and_then(|t| cx.scene.get(t)).cloned() else { return };
        m.ai.look.set_with(t.eye(), 180.0, 180.0);
        if m.dist_sqr(t.pos) >= 400.0 {
            m.set_target(None);
        } else if self.time <= 0 {
            self.time = 20 + m.rng.int(10) * 20 / 2;
            // The axis of the face it sits on is not the bullet's first way.
            let axis = [1, 2, 0][face(m) as usize / 2];
            cx.push(Action::Spawn(Spawned(Box::new(pj::shulker_bullet(m, (t.id, t.uuid), axis)))));
            let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
            play(m, cx, "entity.shulker.shoot", "shoot", 2.0, pitch);
        }
    }
    goal_any!();
}

/// `ShulkerPeekGoal`: look out for one to three seconds.
#[derive(Clone, Default)]
struct Peek {
    time: i32,
}

impl Goal for Peek {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.target.is_none() && m.rng.int(reduced(40)) == 0 && can_stay_at(m, cx, m.block_pos(), face(m))
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.target.is_none() && self.time > 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.time = reduced(20 * (1 + m.rng.int(3)));
        set_raw_peek(m, cx, 30);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.target.is_none() {
            set_raw_peek(m, cx, 0);
        }
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.time -= 1;
    }
    goal_any!();
}

/// `ShulkerDefenseAttackGoal.getTargetSearchArea`: far along the face it sits on, four
/// blocks away from it.
fn enemy_in_front(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    let far = follow_distance(m);
    let mut reach = [far; 3];
    reach[[1, 2, 0][face(m) as usize / 2]] = 4.0;
    types::get(e.ty).is_a(base::ENEMY) && e.bb.intersects(&m.bb().inflate(reach[0], reach[1], reach[2]))
}

/// `ShulkerDefenseAttackGoal`: a shulker on a team shoots monsters.
#[derive(Clone)]
struct Defend(NearestAttackableTarget);

impl Goal for Defend {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.team.is_some() && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `ShulkerLookControl.getYRotD`: the head turns about the way the shell opens.
fn yaw_to(m: &Mob, at: [f64; 3]) -> Option<f32> {
    let up = STEP[(face(m) ^ 1) as usize].map(|c| c as f32);
    // `Direction.getRotation` applied to south.
    let forward: [f32; 3] = match face(m) ^ 1 {
        1 => [0.0, 0.0, 1.0],
        0 => [0.0, 0.0, -1.0],
        _ => [0.0, -1.0, 0.0],
    };
    let right = [up[1] * forward[2] - up[2] * forward[1], up[2] * forward[0] - up[0] * forward[2], up[0] * forward[1] - up[1] * forward[0]];
    let eye = m.eye();
    let out = [(at[0] - m.pos[0]) as f32, (at[1] - eye[1]) as f32, (at[2] - m.pos[2]) as f32];
    let dot = |a: [f32; 3]| a[0] * out[0] + a[1] * out[1] + a[2] * out[2];
    let (r, f) = (dot(right), dot(forward));
    if r.abs() <= 1.0e-5 && f.abs() <= 1.0e-5 { None } else { Some(super::super::angle_of(-r as f64, f as f64)) }
}

impl Behavior for Shulker {
    /// `setDeltaMovement` does nothing.
    fn takes_knockback(&self, _m: &Mob) -> bool {
        false
    }
    fn create(&self, m: &mut Mob) {
        st(m);
        m.solid = true;
        m.xp_reward = 5;
        m.ai.look.kind = LookKind::Custom;
        m.data.define(meta::SHULKER_COLOR, super::super::data::Value::Byte(NO_COLOR));
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, LookAtPlayer::new(LookTarget::Player, 8.0).probability(0.02).horizontal());
        m.ai.goals.add(4, Attack::default());
        m.ai.goals.add(7, Peek::default());
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new().ignoring(|t| t == ty::SHULKER).alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, Defend(NearestAttackableTarget::living(enemy_in_front, true)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut super::super::spawn::Group) {
        m.yaw = 0.0;
        m.old_yaw = 0.0;
        m.head_yaw = 0.0;
        super::super::spawn::finalize_base(m, cx, group);
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        // Open on the floor it stands taller, its eyes higher.
        let up = if face(m) == DOWN { 1.0 + get(m).peek } else { 1.0 };
        (m.t.width, m.t.height * up, m.t.eye * up)
    }

    // ----- staying put -----
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        m.vel = [0.0; 3];
        settle(m);
        let (at, riding) = (m.block_pos(), m.vehicle.is_some());
        let s = st(m);
        let moved = s.at.is_some_and(|p| p != at);
        let (on, off) = (riding && !s.riding, s.riding && !riding);
        s.at = Some(at);
        s.riding = riding;
        if moved {
            m.data.set_byte(meta::SHULKER_PEEK, 0);
        }
        if on {
            set_face(m, DOWN);
        }
        if off {
            m.body_yaw = 0.0;
        }
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, _input: [f64; 3]) -> bool {
        m.vel = [0.0; 3];
        motion::do_move(m, cx, [0.0; 3]);
        true
    }
    fn turns_body(&self, _m: &Mob) -> bool {
        false
    }
    fn look_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        m.pitch = 0.0;
        let l = m.ai.look.clone();
        if l.cooldown > 0 {
            m.ai.look.cooldown -= 1;
            if let Some(y) = yaw_to(m, l.wanted) {
                m.head_yaw = rotate_towards(m.head_yaw, y, l.y_speed);
            }
        } else {
            m.head_yaw = rotate_towards(m.head_yaw, m.body_yaw, 10.0);
        }
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        180
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        180
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        m.vel = [0.0; 3];
        let at = m.block_pos();
        if m.vehicle.is_none() && !can_stay_at(m, cx, at, face(m)) {
            match find_face(m, cx, at) {
                Some(f) => set_face(m, f),
                None => {
                    teleport(m, cx);
                }
            }
        }
        move_shell(m, cx);
    }

    // ----- sounds -----
    fn sound_source(&self, _m: &Mob) -> u8 {
        5
    }
    fn play_ambient(&self, m: &mut Mob, _cx: &mut Cx) -> bool {
        closed(m)
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (if closed(m) { "entity.shulker.hurt_closed" } else { "entity.shulker.hurt" }, "hurt")
    }

    // ----- being hurt -----
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        let direct = d.direct.and_then(|id| cx.scene.get(id)).map(|e| e.ty);
        if closed(m) && direct.and_then(pj::class) == Some(pj::Class::Arrow) {
            return Some(false);
        }
        if !combat::living_hurt(m, cx, d, amount) {
            return Some(false);
        }
        if (m.health as f64) < m.max_health() as f64 * 0.5 && m.rng.int(4) == 0 {
            teleport(m, cx);
        } else if d.kind.is_projectile() && direct == Some(ty::SHULKER_BULLET) {
            hit_by_bullet(m, cx);
        }
        Some(true)
    }

    // ----- colours and saving -----
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("AttachFace", Tag::Byte(face(m) as i8));
        c.insert("Peek", Tag::Byte(raw_peek(m) as i8));
        c.insert("Color", Tag::Byte(color(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        // (`Direction.from3DDataValue`.)
        set_face(m, c.byte("AttachFace").map_or(DOWN, |f| (f as i32 % 6).unsigned_abs() as u8));
        m.data.set_byte(meta::SHULKER_PEEK, c.byte("Peek").unwrap_or(0) as u8);
        m.data.set_byte(meta::SHULKER_COLOR, c.byte("Color").unwrap_or(NO_COLOR as i8) as u8);
    }
}
