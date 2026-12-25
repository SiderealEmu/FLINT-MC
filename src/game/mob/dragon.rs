//! The ender dragon (vanilla `EnderDragon` with its `EnderDragonPhaseManager`, the eleven
//! `DragonPhaseInstance`s and `DragonFlightHistory`): flight towards each phase's target,
//! the 24-node path graph around the island, the eight body parts (hit boxes Java clients
//! number after the dragon's own id), wing and head hits, block breaking, healing from end
//! crystals, its damage rules and the death sequence. The fight around it (boss bar, exit
//! portal, gateways, respawning) is `sim::dragon_fight`.

use super::decor::Note;
use super::kinds::{Behavior, Kind};
use super::scene::Ent;
use super::types_gen::{id, meta};
use super::view::{HM_MOTION_BLOCKING, HM_MOTION_BLOCKING_NO_LEAVES};
use super::{Action, Cx, DEG, Damage, Mob, OnHit, cos, motion, sin, wrap_degrees};
use crate::game::DamageKind;
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};
use std::sync::Arc;
use uuid::Uuid;

/// What a mob tick knows about the End's dragon fight (vanilla `EnderDragonFight` as the
/// dragon reads it). Only the End has one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FightInfo {
    pub alive_crystals: i32,
    /// The fight's own dragon; other dragons fly without a fight.
    pub dragon: Option<Uuid>,
    pub previously_killed: bool,
}

/// What dragons and crystals tell the fight (handled by `sim::dragon_fight`).
#[derive(Debug)]
pub enum FightEvent {
    /// `updateDragon`: the dragon is around; boss bar progress and name.
    Seen { uuid: Uuid, progress: f32, name: Option<Arc<Tag>> },
    /// `setDragonKilled`.
    Killed { uuid: Uuid },
    /// The death roar every player hears (`globalLevelEvent(1028)`).
    DeathRoar { pos: [i32; 3] },
    /// `EndCrystal.onDestroyedBy`: `crystal` was destroyed by `attacker`'s damage.
    CrystalDestroyed { crystal: i32, uuid: Uuid, pos: [i32; 3], attacker: Option<i32> },
}

/// Body parts, in vanilla's `subEntities` order. Java clients give part `i` the id
/// `dragon id + 1 + i`.
pub mod part {
    pub const HEAD: usize = 0;
    pub const NECK: usize = 1;
    pub const BODY: usize = 2;
    pub const TAIL1: usize = 3;
    pub const WING1: usize = 6;
    pub const WING2: usize = 7;
    pub const COUNT: usize = 8;
    /// (width, height) of each part.
    pub const SIZES: [(f32, f32); COUNT] = [(1.0, 1.0), (3.0, 3.0), (5.0, 3.0), (2.0, 2.0), (2.0, 2.0), (2.0, 2.0), (4.0, 2.0), (4.0, 2.0)];
}

/// Vanilla `EnderDragonPhase`, by id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    HoldingPattern,
    StrafePlayer,
    LandingApproach,
    Landing,
    Takeoff,
    SittingFlaming,
    SittingScanning,
    SittingAttacking,
    ChargingPlayer,
    Dying,
    Hover,
}

impl Phase {
    pub const ALL: [Phase; 11] = [
        Phase::HoldingPattern,
        Phase::StrafePlayer,
        Phase::LandingApproach,
        Phase::Landing,
        Phase::Takeoff,
        Phase::SittingFlaming,
        Phase::SittingScanning,
        Phase::SittingAttacking,
        Phase::ChargingPlayer,
        Phase::Dying,
        Phase::Hover,
    ];
    pub fn id(self) -> i32 {
        self as i32
    }
    /// `EnderDragonPhase.getById`: unknown ids are the holding pattern.
    pub fn by_id(i: i32) -> Phase {
        if (0..11).contains(&i) { Phase::ALL[i as usize] } else { Phase::HoldingPattern }
    }
    /// `isSitting` (hovering counts).
    pub fn sitting(self) -> bool {
        matches!(self, Phase::SittingFlaming | Phase::SittingScanning | Phase::SittingAttacking | Phase::Hover)
    }
    /// The phases built on `AbstractDragonSittingPhase` (arrows and tridents bounce off).
    fn perched(self) -> bool {
        matches!(self, Phase::SittingFlaming | Phase::SittingScanning | Phase::SittingAttacking)
    }
    fn fly_speed(self) -> f32 {
        match self {
            Phase::Landing => 1.5,
            Phase::ChargingPlayer | Phase::Dying => 3.0,
            Phase::Hover => 1.0,
            _ => 0.6,
        }
    }
}

/// A route through the node graph (vanilla `Path` as the dragon uses it).
#[derive(Clone, Debug, PartialEq)]
pub struct NodePath {
    pub nodes: Vec<[i32; 3]>,
    pub next: usize,
}

impl NodePath {
    pub fn done(&self) -> bool {
        self.next >= self.nodes.len()
    }
    fn advance(&mut self) {
        self.next += 1;
    }
    fn next_pos(&self) -> [i32; 3] {
        self.nodes[self.next]
    }
}

/// The dragon's state. Vanilla keeps one instance of each phase class and reuses it, so
/// each phase's fields live here side by side and survive phase changes.
#[derive(Clone, Debug)]
pub struct Dragon {
    pub phase: Phase,
    /// `DragonFlightHistory`: (y, yaw) of the last 64 ticks; `head` is the newest.
    history: [(f64, f32); 64],
    head: i32,
    /// Part positions (bottom centre).
    pub parts: [[f64; 3]; part::COUNT],
    /// How often it has beaten its wings, a tick ago and now, for the sounds of Bedrock: more
    /// often than Java's, whose clients work it out themselves. (Found by fitting the beats of
    /// BDS 1.26.71 to its moves, right to a fifth of a beat.)
    pub flap: [f32; 2],
    /// Ticks to the next growl Bedrock clients hear (Java clients time their own).
    pub growl_time: i32,
    pub in_wall: bool,
    pub death_time: i32,
    pub y_rot_a: f32,
    nearest_crystal: Option<i32>,
    sitting_damage: f32,
    nodes: Option<[[i32; 3]; 24]>,
    /// The part the hit being applied landed on (set by the attacker, body by default).
    pub hit_part: usize,
    // ----- phases -----
    hold_path: Option<NodePath>,
    hold_target: Option<[f64; 3]>,
    hold_clockwise: bool,
    strafe_charge: i32,
    strafe_path: Option<NodePath>,
    strafe_target: Option<[f64; 3]>,
    strafe_attack: Option<i32>,
    strafe_clockwise: bool,
    approach_path: Option<NodePath>,
    approach_target: Option<[f64; 3]>,
    landing_target: Option<[f64; 3]>,
    takeoff_first: bool,
    takeoff_path: Option<NodePath>,
    takeoff_target: Option<[f64; 3]>,
    flame_ticks: i32,
    flame_count: i32,
    flame_cloud: Option<Uuid>,
    scan_time: i32,
    attack_ticks: i32,
    charge_target: Option<[f64; 3]>,
    charge_since: i32,
    dying_target: Option<[f64; 3]>,
    dying_time: i32,
    hover_target: Option<[f64; 3]>,
}

impl Default for Dragon {
    fn default() -> Dragon {
        Dragon {
            phase: Phase::Hover,
            history: [(0.0, 0.0); 64],
            head: -1,
            parts: [[0.0; 3]; part::COUNT],
            flap: [0.0; 2],
            growl_time: 100,
            in_wall: false,
            death_time: 0,
            y_rot_a: 0.0,
            nearest_crystal: None,
            sitting_damage: 0.0,
            nodes: None,
            hit_part: part::BODY,
            hold_path: None,
            hold_target: None,
            hold_clockwise: false,
            strafe_charge: 0,
            strafe_path: None,
            strafe_target: None,
            strafe_attack: None,
            strafe_clockwise: false,
            approach_path: None,
            approach_target: None,
            landing_target: None,
            takeoff_first: false,
            takeoff_path: None,
            takeoff_target: None,
            flame_ticks: 0,
            flame_count: 0,
            flame_cloud: None,
            scan_time: 0,
            attack_ticks: 0,
            charge_target: None,
            charge_since: 0,
            dying_target: None,
            dying_time: 0,
            hover_target: None,
        }
    }
}

impl Dragon {
    /// `DragonFlightHistory.record`.
    fn record(&mut self, y: f64, yaw: f32) {
        if self.head < 0 {
            self.history = [(y, yaw); 64];
        }
        self.head += 1;
        if self.head == 64 {
            self.head = 0;
        }
        self.history[self.head as usize] = (y, yaw);
    }
    /// `DragonFlightHistory.get(delay)`.
    pub fn sample(&self, delay: i32) -> (f64, f32) {
        self.history[((self.head - delay) & 63) as usize]
    }
    /// A part's hit box.
    pub fn part_box(&self, i: usize) -> Aabb {
        let (w, h) = part::SIZES[i];
        Aabb::at(self.parts[i], w as f64, h as f64)
    }
}

pub fn dragon(m: &Mob) -> Option<&Dragon> {
    match &m.kind {
        Kind::Dragon(d) => Some(d),
        _ => None,
    }
}

pub fn dragon_mut(m: &mut Mob) -> Option<&mut Dragon> {
    match &mut m.kind {
        Kind::Dragon(d) => Some(d),
        _ => None,
    }
}

fn d(m: &mut Mob) -> &mut Dragon {
    match &mut m.kind {
        Kind::Dragon(d) => d,
        _ => unreachable!("not a dragon"),
    }
}

fn dr(m: &Mob) -> &Dragon {
    match &m.kind {
        Kind::Dragon(d) => d,
        _ => unreachable!("not a dragon"),
    }
}

/// The fight this dragon belongs to (its UUID is the fight's dragon).
fn fight(m: &Mob, cx: &Cx) -> Option<FightInfo> {
    cx.fight.filter(|f| f.dragon == Some(m.uuid))
}

/// `aliveCrystals` of the dragon's fight (0 without one).
fn crystals(m: &Mob, cx: &Cx) -> i32 {
    fight(m, cx).map_or(0, |f| f.alive_crystals)
}

/// The top of the exit portal's column (`getHeightmapPos(.., getPodiumLocation(origin))`).
fn podium(cx: &Cx, hm: usize) -> [i32; 3] {
    [0, cx.view.height(hm, 0, 0), 0]
}

fn dist_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1.0e-5 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `Vec3.atBottomCenterOf`.
fn bottom_center(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]
}

/// `BlockPos.distToCenterSqr`.
fn dist_to_center_sqr(p: [i32; 3], v: [f64; 3]) -> f64 {
    dist_sqr([p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5], v)
}

/// The fight's player targeting (`TargetingConditions.forCombat()`): alive survival
/// players, not on peaceful.
fn targetable(cx: &Cx, p: &Ent) -> bool {
    p.attackable_player() && cx.difficulty != super::Difficulty::Peaceful
}

// ---------------------------------------------------------------- phases

/// `EnderDragonPhaseManager.setPhase`.
pub fn set_phase(m: &mut Mob, cx: &mut Cx, p: Phase) {
    if dr(m).phase == p {
        return;
    }
    phase_end(m, cx);
    d(m).phase = p;
    m.data.set_int(meta::ENDER_DRAGON_PHASE, p.id());
    phase_begin(m);
}

/// A phase as loaded or first set: no `end` of a phase that never ran.
fn set_phase_quiet(m: &mut Mob, p: Phase) {
    d(m).phase = p;
    m.data.set_int(meta::ENDER_DRAGON_PHASE, p.id());
    phase_begin(m);
}

fn phase_begin(m: &mut Mob) {
    let d = d(m);
    match d.phase {
        Phase::HoldingPattern => {
            d.hold_path = None;
            d.hold_target = None;
        }
        Phase::StrafePlayer => {
            d.strafe_charge = 0;
            d.strafe_target = None;
            d.strafe_path = None;
            d.strafe_attack = None;
        }
        Phase::LandingApproach => {
            d.approach_path = None;
            d.approach_target = None;
        }
        Phase::Landing => d.landing_target = None,
        Phase::Takeoff => {
            d.takeoff_first = true;
            d.takeoff_path = None;
            d.takeoff_target = None;
        }
        Phase::SittingFlaming => {
            d.flame_ticks = 0;
            d.flame_count += 1;
        }
        Phase::SittingScanning => d.scan_time = 0,
        Phase::SittingAttacking => d.attack_ticks = 0,
        Phase::ChargingPlayer => {
            d.charge_target = None;
            d.charge_since = 0;
        }
        Phase::Dying => {
            d.dying_target = None;
            d.dying_time = 0;
        }
        Phase::Hover => d.hover_target = None,
    }
}

/// `DragonSittingFlamingPhase.end`: the breath cloud goes with the phase.
fn phase_end(m: &mut Mob, cx: &mut Cx) {
    if dr(m).phase == Phase::SittingFlaming {
        if let Some(u) = d(m).flame_cloud.take() {
            if let Some(e) = cx.scene.by_uuid(u) {
                cx.push(Action::Remove(e.id));
            }
        }
    }
}

/// `getFlyTargetLocation`.
fn fly_target(d: &Dragon) -> Option<[f64; 3]> {
    match d.phase {
        Phase::HoldingPattern => d.hold_target,
        Phase::StrafePlayer => d.strafe_target,
        Phase::LandingApproach => d.approach_target,
        Phase::Landing => d.landing_target,
        Phase::Takeoff => d.takeoff_target,
        Phase::ChargingPlayer => d.charge_target,
        Phase::Dying => d.dying_target,
        Phase::Hover => d.hover_target,
        Phase::SittingFlaming | Phase::SittingScanning | Phase::SittingAttacking => None,
    }
}

/// `getTurnSpeed`.
fn turn_speed(m: &Mob) -> f32 {
    let rot = (m.vel[0] * m.vel[0] + m.vel[2] * m.vel[2]).sqrt() as f32 + 1.0;
    let dist = rot.min(40.0);
    if dr(m).phase == Phase::Landing { dist / rot } else { 0.7 / dist / rot }
}

/// A target a little above the next node of a path, which moves on (`navigateToNextPathNode`).
fn next_node_target(m: &mut Mob, path: &mut Option<NodePath>) -> Option<[f64; 3]> {
    let p = path.as_mut()?;
    if p.done() {
        return None;
    }
    let c = p.next_pos();
    p.advance();
    let mut y;
    loop {
        y = c[1] as f64 + (m.rng.float() * 20.0) as f64;
        if y >= c[1] as f64 {
            break;
        }
    }
    Some([c[0] as f64, y, c[2] as f64])
}

/// The node to circle to from the closest one (both holding patterns): the next one round
/// the ring, sometimes across and the other way round.
fn circle_target(m: &mut Mob, clockwise: &mut bool, any_crystals: bool, current: usize) -> usize {
    let mut target = current as i32;
    if m.rng.int(8) == 0 {
        *clockwise = !*clockwise;
        target += 6;
    }
    if *clockwise {
        target += 1;
    } else {
        target -= 1;
    }
    if any_crystals {
        target %= 12;
        if target < 0 {
            target += 12;
        }
    } else {
        target -= 12;
        target &= 7;
        target += 12;
    }
    target as usize
}

fn phase_tick(m: &mut Mob, cx: &mut Cx) {
    match dr(m).phase {
        Phase::HoldingPattern => holding_tick(m, cx),
        Phase::StrafePlayer => strafe_tick(m, cx),
        Phase::LandingApproach => approach_tick(m, cx),
        Phase::Landing => landing_tick(m, cx),
        Phase::Takeoff => takeoff_tick(m, cx),
        Phase::SittingFlaming => flaming_tick(m, cx),
        Phase::SittingScanning => scanning_tick(m, cx),
        Phase::SittingAttacking => {
            let d = d(m);
            let t = d.attack_ticks;
            d.attack_ticks += 1;
            if t >= 40 {
                set_phase(m, cx, Phase::SittingFlaming);
            }
        }
        Phase::ChargingPlayer => charging_tick(m, cx),
        Phase::Dying => dying_tick(m, cx),
        Phase::Hover => {
            if dr(m).hover_target.is_none() {
                d(m).hover_target = Some(m.pos);
            }
        }
    }
}

fn wants_new_target(m: &Mob, target: Option<[f64; 3]>) -> bool {
    let dist = target.map_or(0.0, |t| dist_sqr(t, m.pos));
    dist < 100.0 || dist > 22500.0 || m.h_collision || m.v_collision
}

/// `DragonHoldingPatternPhase`.
fn holding_tick(m: &mut Mob, cx: &mut Cx) {
    if !wants_new_target(m, dr(m).hold_target) {
        return;
    }
    if dr(m).hold_path.as_ref().is_some_and(|p| p.done()) {
        let egg = podium(cx, HM_MOTION_BLOCKING_NO_LEAVES);
        let n = crystals(m, cx);
        if m.rng.int(n + 3) == 0 {
            set_phase(m, cx, Phase::LandingApproach);
            return;
        }
        let eggf = [egg[0] as f64, egg[1] as f64, egg[2] as f64];
        let near = cx.scene.nearest_player(eggf, -1.0, |p| targetable(cx, p)).map(|p| (p.id, p.pos));
        let dist = near.map_or(64.0, |(_, pos)| dist_to_center_sqr(egg, pos) / 512.0);
        if let Some((pid, _)) = near {
            if m.rng.int((dist + 2.0) as i32) == 0 || m.rng.int(n + 2) == 0 {
                strafe_player(m, cx, pid);
                return;
            }
        }
    }
    if dr(m).hold_path.as_ref().is_none_or(|p| p.done()) {
        let current = closest_node(m, cx);
        let mut cw = dr(m).hold_clockwise;
        // Vanilla tests `aliveCrystals() >= 0` here, which holds whenever there is a fight.
        let target = circle_target(m, &mut cw, fight(m, cx).is_some(), current);
        d(m).hold_clockwise = cw;
        let mut path = find_path(m, cx, current, target, None);
        if let Some(p) = &mut path {
            p.advance();
        }
        d(m).hold_path = path;
    }
    let mut path = d(m).hold_path.take();
    if let Some(t) = next_node_target(m, &mut path) {
        d(m).hold_target = Some(t);
    }
    d(m).hold_path = path;
}

fn strafe_player(m: &mut Mob, cx: &mut Cx, target: i32) {
    set_phase(m, cx, Phase::StrafePlayer);
    strafe_set_target(m, cx, target);
}

/// `DragonStrafePlayerPhase.setTarget`.
fn strafe_set_target(m: &mut Mob, cx: &mut Cx, target: i32) {
    let Some(t) = cx.scene.get(target).map(|e| e.pos) else { return };
    d(m).strafe_attack = Some(target);
    let current = closest_node(m, cx);
    let to = closest_node_to(m, cx, t);
    let (fx, fz) = (t[0].floor() as i32, t[2].floor() as i32);
    let (xd, zd) = (fx as f64 - m.pos[0], fz as f64 - m.pos[2]);
    let sd = (xd * xd + zd * zd).sqrt();
    let ho = (0.4_f32 as f64 + sd / 80.0 - 1.0).min(10.0);
    let fy = (t[1] + ho).floor() as i32;
    let mut path = find_path(m, cx, current, to, Some([fx, fy, fz]));
    if let Some(p) = &mut path {
        p.advance();
        let tgt = next_node_target(m, &mut path);
        if tgt.is_some() {
            d(m).strafe_target = tgt;
        }
    }
    d(m).strafe_path = path;
}

/// `DragonStrafePlayerPhase.doServerTick`: chase the player, charge a fireball while it is
/// in sight and in front, and fire.
fn strafe_tick(m: &mut Mob, cx: &mut Cx) {
    let target = dr(m).strafe_attack.and_then(|id| cx.scene.get(id).map(|e| (e.pos, e.bb, e.eye())));
    let Some((tpos, tbb, teye)) = target else {
        set_phase(m, cx, Phase::HoldingPattern);
        return;
    };
    if dr(m).strafe_path.as_ref().is_some_and(|p| p.done()) {
        let (xd, zd) = (tpos[0] - m.pos[0], tpos[2] - m.pos[2]);
        let dist = (xd * xd + zd * zd).sqrt();
        let ho = (0.4_f32 as f64 + dist / 80.0 - 1.0).min(10.0);
        d(m).strafe_target = Some([tpos[0], tpos[1] + ho, tpos[2]]);
    }
    let dist = dr(m).strafe_target.map_or(0.0, |t| dist_sqr(t, m.pos));
    if dist < 100.0 || dist > 22500.0 {
        strafe_find_new_target(m, cx);
    }
    if dist_sqr(tpos, m.pos) < 4096.0 {
        if super::goals::has_line_of_sight(m, cx, teye) {
            d(m).strafe_charge += 1;
            let aim = normalize([tpos[0] - m.pos[0], 0.0, tpos[2] - m.pos[2]]);
            let dir = normalize([sin(m.yaw * DEG) as f64, 0.0, -cos(m.yaw * DEG) as f64]);
            let dt = dot(dir, aim) as f32;
            let angle = (dt as f64).acos() as f32 * 180.0 / std::f32::consts::PI + 0.5;
            if dr(m).strafe_charge >= 5 && (0.0..10.0).contains(&angle) {
                let view = view_vector(m.pitch, m.head_yaw);
                let head = dr(m).parts[part::HEAD];
                let start = [head[0] - view[0], head[1] + 0.5 + 0.5, head[2] - view[2]];
                let ty_mid = (tbb.min[1] + tbb.max[1]) / 2.0;
                let dir = normalize([tpos[0] - start[0], ty_mid - start[1], tpos[2] - start[2]]);
                if !m.silent {
                    let bp = m.block_pos();
                    cx.push(Action::LevelEvent { pos: bp, java: 1017, bedrock: 1008, data: 0 });
                }
                let mut ball = super::projectile::hurting_at(id::DRAGON_FIREBALL, start, dir);
                super::projectile::set_owner(&mut ball, Some((m.id, m.uuid, false)));
                ball.yaw = 0.0;
                ball.pitch = 0.0;
                cx.push(Action::Spawn(super::Spawned(Box::new(ball))));
                let d = d(m);
                d.strafe_charge = 0;
                if let Some(p) = &mut d.strafe_path {
                    p.next = p.nodes.len();
                }
                set_phase(m, cx, Phase::HoldingPattern);
            }
        } else if dr(m).strafe_charge > 0 {
            d(m).strafe_charge -= 1;
        }
    } else if dr(m).strafe_charge > 0 {
        d(m).strafe_charge -= 1;
    }
}

fn strafe_find_new_target(m: &mut Mob, cx: &mut Cx) {
    if dr(m).strafe_path.as_ref().is_none_or(|p| p.done()) {
        let current = closest_node(m, cx);
        let mut cw = dr(m).strafe_clockwise;
        let target = circle_target(m, &mut cw, crystals(m, cx) > 0, current);
        d(m).strafe_clockwise = cw;
        let mut path = find_path(m, cx, current, target, None);
        if let Some(p) = &mut path {
            p.advance();
        }
        d(m).strafe_path = path;
    }
    let mut path = d(m).strafe_path.take();
    if let Some(t) = next_node_target(m, &mut path) {
        d(m).strafe_target = Some(t);
    }
    d(m).strafe_path = path;
}

/// `DragonLandingApproachPhase`: fly a path that ends on the portal.
fn approach_tick(m: &mut Mob, cx: &mut Cx) {
    if !wants_new_target(m, dr(m).approach_target) {
        return;
    }
    if dr(m).approach_path.as_ref().is_none_or(|p| p.done()) {
        let current = closest_node(m, cx);
        let egg = podium(cx, HM_MOTION_BLOCKING_NO_LEAVES);
        let eggf = [egg[0] as f64, egg[1] as f64, egg[2] as f64];
        let near = cx.scene.nearest_player(eggf, -1.0, |p| targetable(cx, p)).map(|p| p.pos);
        let target = match near {
            Some(p) => {
                let aim = normalize([p[0], 0.0, p[2]]);
                closest_node_to(m, cx, [-aim[0] * 40.0, 105.0, -aim[2] * 40.0])
            }
            None => closest_node_to(m, cx, [40.0, egg[1] as f64, 0.0]),
        };
        let mut path = find_path(m, cx, current, target, Some(egg));
        if let Some(p) = &mut path {
            p.advance();
        }
        d(m).approach_path = path;
    }
    let mut path = d(m).approach_path.take();
    if let Some(t) = next_node_target(m, &mut path) {
        d(m).approach_target = Some(t);
    }
    let done = path.as_ref().is_some_and(|p| p.done());
    d(m).approach_path = path;
    if done {
        set_phase(m, cx, Phase::Landing);
    }
}

/// `DragonLandingPhase`: down onto the portal, then sit and look around.
fn landing_tick(m: &mut Mob, cx: &mut Cx) {
    if dr(m).landing_target.is_none() {
        d(m).landing_target = Some(bottom_center(podium(cx, HM_MOTION_BLOCKING_NO_LEAVES)));
    }
    if dist_sqr(dr(m).landing_target.unwrap(), m.pos) < 1.0 {
        d(m).flame_count = 0;
        set_phase(m, cx, Phase::SittingScanning);
    }
}

/// `DragonTakeoffPhase`: once out past 10 blocks from the portal, back to circling.
fn takeoff_tick(m: &mut Mob, cx: &mut Cx) {
    if !dr(m).takeoff_first && dr(m).takeoff_path.is_some() {
        let egg = podium(cx, HM_MOTION_BLOCKING_NO_LEAVES);
        if dist_to_center_sqr(egg, m.pos) >= 100.0 {
            set_phase(m, cx, Phase::HoldingPattern);
        }
    } else {
        d(m).takeoff_first = false;
        let current = closest_node(m, cx);
        let look = head_look_vector(m, cx);
        let mut target = closest_node_to(m, cx, [-look[0] * 40.0, 105.0, -look[2] * 40.0]) as i32;
        if crystals(m, cx) > 0 {
            target %= 12;
            if target < 0 {
                target += 12;
            }
        } else {
            target -= 12;
            target &= 7;
            target += 12;
        }
        let mut path = find_path(m, cx, current, target as usize, None);
        if let Some(p) = &mut path {
            p.advance();
            if !p.done() {
                let tgt = next_node_target(m, &mut path);
                d(m).takeoff_target = tgt.or(dr(m).takeoff_target);
            }
        }
        d(m).takeoff_path = path;
    }
}

/// `DragonSittingFlamingPhase`: breathe a cloud of dragon's breath in front of the head.
fn flaming_tick(m: &mut Mob, cx: &mut Cx) {
    d(m).flame_ticks += 1;
    let t = dr(m).flame_ticks;
    if t >= 200 {
        if dr(m).flame_count >= 4 {
            set_phase(m, cx, Phase::Takeoff);
        } else {
            set_phase(m, cx, Phase::SittingScanning);
        }
    } else if t == 10 {
        let head = dr(m).parts[part::HEAD];
        let look = normalize([head[0] - m.pos[0], 0.0, head[2] - m.pos[2]]);
        let x = head[0] + look[0] * 5.0 / 2.0;
        let z = head[2] + look[2] * 5.0 / 2.0;
        let initial = head[1] + 0.5;
        let mut y = initial;
        let (bx, bz) = (x.floor() as i32, z.floor() as i32);
        while cx.view.block(bx, y.floor() as i32, bz) == 0 {
            y -= 1.0;
            if y < 0.0 {
                y = initial;
                break;
            }
        }
        y = y.floor() + 1.0;
        let cloud = super::cloud::breath([x, y, z], Some((m.uuid, m.id)), 5.0, 200, 0.0, 0, 0);
        d(m).flame_cloud = Some(cloud.uuid);
        cx.push(Action::Spawn(super::Spawned(Box::new(cloud))));
    }
}

/// `DragonSittingScanningPhase`: turn to a player close by and roar at it, or after five
/// seconds without one take off (charging a player in range).
fn scanning_tick(m: &mut Mob, cx: &mut Cx) {
    d(m).scan_time += 1;
    let my_y = m.pos[1];
    let near = cx.scene.nearest_player(m.pos, 20.0, |p| targetable(cx, p) && (p.pos[1] - my_y).abs() <= 10.0).map(|p| p.pos);
    if let Some(t) = near {
        if dr(m).scan_time > 25 {
            set_phase(m, cx, Phase::SittingAttacking);
        } else {
            let aim = normalize([t[0] - m.pos[0], 0.0, t[2] - m.pos[2]]);
            let dir = normalize([sin(m.yaw * DEG) as f64, 0.0, -cos(m.yaw * DEG) as f64]);
            let dt = dot(dir, aim) as f32;
            let angle = (dt as f64).acos() as f32 * 180.0 / std::f32::consts::PI + 0.5;
            if !(0.0..=10.0).contains(&angle) {
                let head = dr(m).parts[part::HEAD];
                let (xa, za) = (t[0] - head[0], t[2] - head[2]);
                let delta = wrap_degrees_d(180.0 - super::atan2(xa, za) * (180.0 / std::f32::consts::PI) as f64 - m.yaw as f64).clamp(-100.0, 100.0);
                let d = d(m);
                d.y_rot_a *= 0.8;
                let mut dist = (xa * xa + za * za).sqrt() as f32 + 1.0;
                let rot = dist;
                if dist > 40.0 {
                    dist = 40.0;
                }
                d.y_rot_a += delta as f32 * (0.7 / dist / rot);
                m.yaw += d.y_rot_a;
            }
        }
    } else if dr(m).scan_time >= 100 {
        let far = cx.scene.nearest_player(m.pos, 150.0, |p| targetable(cx, p)).map(|p| p.pos);
        set_phase(m, cx, Phase::Takeoff);
        if let Some(t) = far {
            set_phase(m, cx, Phase::ChargingPlayer);
            d(m).charge_target = Some(t);
        }
    }
}

/// `DragonChargePlayerPhase`.
fn charging_tick(m: &mut Mob, cx: &mut Cx) {
    let Some(t) = dr(m).charge_target else {
        set_phase(m, cx, Phase::HoldingPattern);
        return;
    };
    let since = dr(m).charge_since;
    if since > 0 {
        d(m).charge_since += 1;
        if since >= 10 {
            set_phase(m, cx, Phase::HoldingPattern);
        }
    } else {
        let dist = dist_sqr(t, m.pos);
        if dist < 100.0 || dist > 22500.0 || m.h_collision || m.v_collision {
            d(m).charge_since += 1;
        }
    }
}

/// `DragonDeathPhase`: fly to the portal; the dying starts there.
fn dying_tick(m: &mut Mob, cx: &mut Cx) {
    d(m).dying_time += 1;
    if dr(m).dying_target.is_none() {
        d(m).dying_target = Some(bottom_center(podium(cx, HM_MOTION_BLOCKING)));
    }
    let dist = dist_sqr(dr(m).dying_target.unwrap(), m.pos);
    if !(dist < 100.0) && !(dist > 22500.0) && !m.h_collision && !m.v_collision {
        m.set_health(1.0);
    } else {
        m.set_health(0.0);
    }
}

/// `Entity.calculateViewVector`.
fn view_vector(pitch: f32, yaw: f32) -> [f64; 3] {
    let (xr, yr) = (pitch * DEG, -yaw * DEG);
    let (yc, ys) = (cos(yr), sin(yr));
    let (xc, xs) = (cos(xr), sin(xr));
    [(ys * xc) as f64, (-xs) as f64, (yc * xc) as f64]
}

/// `getHeadLookVector`: where the head looks (`yHeadRot`), which lags behind when the body turns.
pub fn head_look_vector(m: &Mob, cx: &Cx) -> [f64; 3] {
    match dr(m).phase {
        Phase::Landing | Phase::Takeoff => {
            let egg = podium(cx, HM_MOTION_BLOCKING_NO_LEAVES);
            let dist = ((dist_to_center_sqr(egg, m.pos)).sqrt() as f32 / 4.0).max(1.0);
            let y_offset = 6.0 / dist;
            view_vector(-y_offset * 1.5 * 5.0, m.head_yaw)
        }
        p if p.sitting() => view_vector(-45.0, m.head_yaw),
        _ => view_vector(m.pitch, m.head_yaw),
    }
}

fn wrap_degrees_d(a: f64) -> f64 {
    let mut f = a % 360.0;
    if f >= 180.0 {
        f -= 360.0;
    }
    if f < -180.0 {
        f += 360.0;
    }
    f
}

// ---------------------------------------------------------------- nodes

/// The 24 nodes (vanilla `findClosestNode`'s first call): 12 on a ring of 60, 8 on a ring
/// of 40 ten higher, 4 on a ring of 20, each at least y 73 and 5 (15) above the ground.
fn nodes(m: &mut Mob, cx: &Cx) -> [[i32; 3]; 24] {
    if let Some(n) = dr(m).nodes {
        return n;
    }
    let mut n = [[0; 3]; 24];
    for (i, node) in n.iter_mut().enumerate() {
        let mut adj = 5;
        let (r, step, k) = if i < 12 {
            (60.0f32, std::f32::consts::PI / 12.0, i)
        } else if i < 20 {
            adj += 10;
            (40.0, std::f32::consts::PI / 8.0, i - 12)
        } else {
            (20.0, std::f32::consts::PI / 4.0, i - 20)
        };
        let a = 2.0 * (-std::f32::consts::PI + step * k as f32);
        let x = (r * cos(a)).floor() as i32;
        let z = (r * sin(a)).floor() as i32;
        let y = (cx.view.height(HM_MOTION_BLOCKING_NO_LEAVES, x, z) + adj).max(73);
        *node = [x, y, z];
    }
    d(m).nodes = Some(n);
    n
}

const ADJACENCY: [u32; 24] = [
    6146, 8197, 8202, 16404, 32808, 32848, 65696, 131392, 131712, 263424, 526848, 525313, 1581057, 3166214, 2138120, 6373424, 4358208, 12910976, 9044480,
    9706496, 15216640, 13688832, 11763712, 8257536,
];

fn node_dist_sqr(a: [i32; 3], b: [i32; 3]) -> f32 {
    let (x, y, z) = ((b[0] - a[0]) as f32, (b[1] - a[1]) as f32, (b[2] - a[2]) as f32);
    x * x + y * y + z * z
}

fn node_dist(a: [i32; 3], b: [i32; 3]) -> f32 {
    node_dist_sqr(a, b).sqrt()
}

pub fn closest_node(m: &mut Mob, cx: &Cx) -> usize {
    nodes(m, cx);
    closest_node_to(m, cx, m.pos)
}

/// `findClosestNode(x, y, z)`: with no crystals left only the inner rings count.
pub fn closest_node_to(m: &mut Mob, cx: &Cx, p: [f64; 3]) -> usize {
    let n = nodes(m, cx);
    let at = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
    let start = if crystals(m, cx) == 0 { 12 } else { 0 };
    let (mut best, mut best_d) = (0, 10000.0f32);
    for (i, node) in n.iter().enumerate().skip(start) {
        let dd = node_dist_sqr(*node, at);
        if dd < best_d {
            best_d = dd;
            best = i;
        }
    }
    best
}

/// `findPath`: A* over the node graph; `last` is appended after the end node. Without
/// crystals the outer ring is left out. A failed search flies as close as it got.
pub fn find_path(m: &mut Mob, cx: &Cx, from: usize, to: usize, last: Option<[i32; 3]>) -> Option<NodePath> {
    let n = nodes(m, cx);
    let min = if crystals(m, cx) == 0 { 12 } else { 0 };
    let mut g = [0.0f32; 24];
    let mut f = [0.0f32; 24];
    let mut closed = [false; 24];
    let mut came: [Option<usize>; 24] = [None; 24];
    let mut heap_at = [-1i32; 24];
    let mut heap: Vec<usize> = Vec::with_capacity(24);
    f[from] = node_dist(n[from], n[to]);
    heap_insert(&mut heap, &mut heap_at, &f, from);
    let mut closest = from;
    while !heap.is_empty() {
        let open = heap_pop(&mut heap, &mut heap_at, &f);
        if n[open] == n[to] {
            return Some(reconstruct(&n, &came, to, last));
        }
        if node_dist(n[open], n[to]) < node_dist(n[closest], n[to]) {
            closest = open;
        }
        closed[open] = true;
        for i in min..24 {
            if ADJACENCY[open] & (1 << i) == 0 || closed[i] {
                continue;
            }
            let tentative = g[open] + node_dist(n[open], n[i]);
            if heap_at[i] < 0 || tentative < g[i] {
                came[i] = Some(open);
                g[i] = tentative;
                let h = node_dist(n[i], n[to]);
                if heap_at[i] >= 0 {
                    heap_change(&mut heap, &mut heap_at, &mut f, i, tentative + h);
                } else {
                    f[i] = tentative + h;
                    heap_insert(&mut heap, &mut heap_at, &f, i);
                }
            }
        }
    }
    if closest == from {
        return None;
    }
    Some(reconstruct(&n, &came, closest, last))
}

fn reconstruct(n: &[[i32; 3]; 24], came: &[Option<usize>; 24], end: usize, last: Option<[i32; 3]>) -> NodePath {
    let mut out = vec![n[end]];
    let mut at = end;
    while let Some(p) = came[at] {
        out.push(n[p]);
        at = p;
    }
    out.reverse();
    if let Some(l) = last {
        out.push(l);
    }
    NodePath { nodes: out, next: 0 }
}

// Vanilla's `BinaryHeap` (ties go the same way as vanilla's).
fn heap_insert(heap: &mut Vec<usize>, at: &mut [i32; 24], f: &[f32; 24], n: usize) {
    heap.push(n);
    let i = heap.len() - 1;
    at[n] = i as i32;
    heap_up(heap, at, f, i);
}

fn heap_pop(heap: &mut Vec<usize>, at: &mut [i32; 24], f: &[f32; 24]) -> usize {
    let top = heap[0];
    let last = heap.pop().unwrap();
    if !heap.is_empty() {
        heap[0] = last;
        at[last] = 0;
        heap_down(heap, at, f, 0);
    }
    at[top] = -1;
    top
}

fn heap_change(heap: &mut [usize], at: &mut [i32; 24], f: &mut [f32; 24], n: usize, cost: f32) {
    let old = f[n];
    f[n] = cost;
    let i = at[n] as usize;
    if cost < old { heap_up(heap, at, f, i) } else { heap_down(heap, at, f, i) }
}

fn heap_up(heap: &mut [usize], at: &mut [i32; 24], f: &[f32; 24], mut i: usize) {
    let n = heap[i];
    while i > 0 {
        let p = (i - 1) >> 1;
        if !(f[n] < f[heap[p]]) {
            break;
        }
        heap[i] = heap[p];
        at[heap[i]] = i as i32;
        i = p;
    }
    heap[i] = n;
    at[n] = i as i32;
}

fn heap_down(heap: &mut [usize], at: &mut [i32; 24], f: &[f32; 24], mut i: usize) {
    let n = heap[i];
    let size = heap.len();
    loop {
        let l = 1 + (i << 1);
        let r = l + 1;
        if l >= size {
            break;
        }
        let lc = f[heap[l]];
        let rc = if r >= size { f32::INFINITY } else { f[heap[r]] };
        let c = if lc < rc { l } else { r };
        if !(f[heap[c]] < f[n]) {
            break;
        }
        heap[i] = heap[c];
        at[heap[i]] = i as i32;
        i = c;
    }
    heap[i] = n;
    at[n] = i as i32;
}

// ---------------------------------------------------------------- the tick

/// `EnderDragon.aiStep` (it replaces `LivingEntity.aiStep` entirely).
fn dragon_ai_step(m: &mut Mob, cx: &mut Cx) {
    let dd = d(m);
    dd.flap[0] = dd.flap[1];
    if m.health <= 0.0 || m.dead {
        return;
    }
    check_crystals(m, cx);
    let v = m.vel;
    let over_land = (v[0] * v[0] + v[2] * v[2]).sqrt() as f32;
    let flap_speed = 0.2 / (over_land * 6.0 + 1.0) * 2f32.powf(-0.5 * v[1] as f32);
    let dd = d(m);
    dd.flap[1] += match (dd.phase.sitting(), dd.in_wall) {
        (true, _) => 0.1,
        (_, true) => flap_speed * 0.5,
        _ => flap_speed,
    };
    m.yaw = wrap_degrees(m.yaw);
    if m.no_ai {
        d(m).flap[1] = 0.5;
        return;
    }
    let (y, yaw) = (m.pos[1], m.yaw);
    d(m).record(y, yaw);
    let before = dr(m).phase;
    phase_tick(m, cx);
    if dr(m).phase != before {
        phase_tick(m, cx);
    }
    if let Some(t) = fly_target(dr(m)) {
        fly_towards(m, t);
    }
    m.body_yaw = m.yaw;
    place_parts(m, cx);
}

/// The flight towards a phase's target (the middle of `aiStep`).
fn fly_towards(m: &mut Mob, t: [f64; 3]) {
    let (xdd, mut ydd, zdd) = (t[0] - m.pos[0], t[1] - m.pos[1], t[2] - m.pos[2]);
    let dist = xdd * xdd + ydd * ydd + zdd * zdd;
    let max = dr(m).phase.fly_speed() as f64;
    let hd = (xdd * xdd + zdd * zdd).sqrt();
    if hd > 0.0 {
        ydd = (ydd / hd).clamp(-max, max);
    }
    m.vel[1] += ydd * 0.1;
    m.yaw = wrap_degrees(m.yaw);
    let aim = normalize([t[0] - m.pos[0], t[1] - m.pos[1], t[2] - m.pos[2]]);
    let dir = normalize([sin(m.yaw * DEG) as f64, m.vel[1], -cos(m.yaw * DEG) as f64]);
    let dt = (((dot(dir, aim) as f32) + 0.5) / 1.5).max(0.0);
    if xdd.abs() > 1.0e-5 || zdd.abs() > 1.0e-5 {
        let target_yaw = 180.0 - (super::atan2(xdd, zdd) as f32) * (180.0 / std::f32::consts::PI);
        let delta = wrap_degrees(target_yaw - m.yaw).clamp(-50.0, 50.0);
        let ts = turn_speed(m);
        let d = d(m);
        d.y_rot_a *= 0.8;
        d.y_rot_a += delta * ts;
        let a = d.y_rot_a;
        m.yaw += a * 0.1;
    }
    let span = (2.0 / (dist + 1.0)) as f32;
    motion::move_relative(m, 0.06 * (dt * span + (1.0 - span)), [0.0, 0.0, -1.0]);
    let step = if dr(m).in_wall { [m.vel[0] * 0.8_f32 as f64, m.vel[1] * 0.8_f32 as f64, m.vel[2] * 0.8_f32 as f64] } else { m.vel };
    m.pos = [m.pos[0] + step[0], m.pos[1] + step[1], m.pos[2] + step[2]];
    m.h_collision = false;
    m.v_collision = false;
    m.v_collision_below = false;
    let actual = normalize(m.vel);
    let slide = 0.8 + 0.15 * (dot(actual, dir) + 1.0) / 2.0;
    m.vel = [m.vel[0] * slide, m.vel[1] * 0.91_f32 as f64, m.vel[2] * slide];
}

/// Parts follow the body; wings push and hurt what is under them, the head and neck hurt
/// what they touch, and the head, neck and body break through blocks.
fn place_parts(m: &mut Mob, cx: &mut Cx) {
    let pos = m.pos;
    let yaw = m.yaw;
    let (s5, s10) = (dr(m).sample(5), dr(m).sample(10));
    let tilt = (s5.0 - s10.0) as f32 * 10.0 * DEG;
    let (cc_tilt, ss_tilt) = (cos(tilt), sin(tilt));
    let rot1 = yaw * DEG;
    let (ss1, cc1) = (sin(rot1), cos(rot1));
    let set = |d: &mut Dragon, i: usize, x: f64, y: f64, z: f64| d.parts[i] = [pos[0] + x, pos[1] + y, pos[2] + z];
    {
        let d = d(m);
        set(d, part::BODY, (ss1 * 0.5) as f64, 0.0, (-cc1 * 0.5) as f64);
        set(d, part::WING1, (cc1 * 4.5) as f64, 2.0, (ss1 * 4.5) as f64);
        set(d, part::WING2, (cc1 * -4.5) as f64, 2.0, (ss1 * -4.5) as f64);
    }
    if m.hurt_time == 0 {
        let body = dr(m).part_box(part::BODY);
        let (xm, zm) = ((body.min[0] + body.max[0]) / 2.0, (body.min[2] + body.max[2]) / 2.0);
        let sitting = dr(m).phase.sitting();
        for w in [part::WING1, part::WING2] {
            let b = dr(m).part_box(w).inflate(4.0, 2.0, 4.0);
            let area = Aabb { min: [b.min[0], b.min[1] - 2.0, b.min[2]], max: [b.max[0], b.max[1] - 2.0, b.max[2]] };
            let hit: Vec<(i32, [f64; 3], bool)> = cx
                .scene
                .touching(&area)
                .filter(|e| e.id != m.id && e.living() && no_creative_or_spectator(e))
                .map(|e| (e.id, e.pos, recently_unhurt(e, cx) && cx.scene.teams().may_harm(&e.team, &m.team)))
                .collect();
            for (id, p, may_hurt) in hit {
                let (xd, zd) = (p[0] - xm, p[2] - zm);
                let dd = (xd * xd + zd * zd).max(0.1);
                cx.push(Action::Push { target: id, vel: [xd / dd * 4.0, 0.2_f32 as f64, zd / dd * 4.0] });
                if !sitting && may_hurt {
                    cx.push(Action::Hurt { target: id, amount: 5.0, damage: Damage::by(DamageKind::MobAttack, m.id), knockback: None, event_only: false, on_hit: OnHit::default() });
                }
            }
        }
        for p in [part::HEAD, part::NECK] {
            hurt_touching(m, cx, p);
        }
    }
    let ss2 = sin(yaw * DEG - dr(m).y_rot_a * 0.01);
    let cc2 = cos(yaw * DEG - dr(m).y_rot_a * 0.01);
    let y_offset = if dr(m).phase.sitting() { -1.0 } else { (s5.0 - dr(m).sample(0).0) as f32 };
    {
        let d = d(m);
        set(d, part::HEAD, (ss2 * 6.5 * cc_tilt) as f64, (y_offset + ss_tilt * 6.5) as f64, (-cc2 * 6.5 * cc_tilt) as f64);
        set(d, part::NECK, (ss2 * 5.5 * cc_tilt) as f64, (y_offset + ss_tilt * 5.5) as f64, (-cc2 * 5.5 * cc_tilt) as f64);
        for i in 0..3 {
            let p0 = d.sample(12 + i as i32 * 2);
            let rot = yaw * DEG + wrap_degrees(p0.1 - s5.1) * DEG;
            let (ss, cc) = (sin(rot), cos(rot));
            let dd = (i + 1) as f32 * 2.0;
            set(
                d,
                part::TAIL1 + i,
                (-(ss1 * 1.5 + ss * dd) * cc_tilt) as f64,
                p0.0 - s5.0 - ((dd + 1.5) * ss_tilt) as f64 + 1.5,
                ((cc1 * 1.5 + cc * dd) * cc_tilt) as f64,
            );
        }
    }
    let mut wall = false;
    for p in [part::HEAD, part::NECK, part::BODY] {
        let b = dr(m).part_box(p);
        wall |= check_walls(m, cx, &b);
    }
    d(m).in_wall = wall;
    seen(m, cx);
}

fn no_creative_or_spectator(e: &Ent) -> bool {
    !(e.player && (e.has(Ent::CREATIVE) || e.has(Ent::SPECTATOR)))
}

/// `getLastHurtByMobTimestamp() < tickCount - 2` (players' stamps are game times).
fn recently_unhurt(e: &Ent, cx: &Cx) -> bool {
    match e.hurt_by {
        Some((_, t)) if e.player => t + 2 < cx.tick,
        _ => true,
    }
}

/// `EnderDragon.hurt(level, entities)`: 10 to every living thing a head or neck touches.
fn hurt_touching(m: &Mob, cx: &mut Cx, p: usize) {
    let area = dr(m).part_box(p).inflate(1.0, 1.0, 1.0);
    let ids: Vec<i32> =
        cx.scene
            .touching(&area)
            .filter(|e| e.id != m.id && e.living() && no_creative_or_spectator(e) && cx.scene.teams().may_harm(&e.team, &m.team))
            .map(|e| e.id)
            .collect();
    for id in ids {
        cx.push(Action::Hurt { target: id, amount: 10.0, damage: Damage::by(DamageKind::MobAttack, m.id), knockback: None, event_only: false, on_hit: OnHit::default() });
    }
}

fn block_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(crate::data::blocks::registry().block_index(state)))
}

/// `checkWalls`: with mob griefing on, break every block in the box that is not dragon
/// proof; otherwise (or for dragon-immune blocks) report a wall.
fn check_walls(m: &mut Mob, cx: &mut Cx, b: &Aabb) -> bool {
    let (x0, y0, z0) = (b.min[0].floor() as i32, b.min[1].floor() as i32, b.min[2].floor() as i32);
    let (x1, y1, z1) = (b.max[0].floor() as i32, b.max[1].floor() as i32, b.max[2].floor() as i32);
    let (mut wall, mut broke) = (false, false);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let s = cx.view.block(x, y, z);
                if s == 0 || crate::data::blocks::registry().block_of(s).name.ends_with("air") || block_tag("dragon_transparent", s) {
                    continue;
                }
                if cx.mob_griefing && !block_tag("dragon_immune", s) {
                    cx.push(Action::RemoveBlock { pos: [x, y, z] });
                    broke = true;
                } else {
                    wall = true;
                }
            }
        }
    }
    if broke {
        let p = [x0 + m.rng.int(x1 - x0 + 1), y0 + m.rng.int(y1 - y0 + 1), z0 + m.rng.int(z1 - z0 + 1)];
        cx.push(Action::LevelEvent { pos: p, java: 2008, bedrock: 0, data: 0 });
        // (Bedrock's particle 65, as Mojang's server sends it.)
        cx.push(Action::Decor(Note::BedrockEvent { pos: p.map(|v| v as f64 + 0.5), id: 2009, data: 65 }));
    }
    wall
}

/// `updateDragon` for the fight.
fn seen(m: &Mob, cx: &mut Cx) {
    if fight(m, cx).is_some() {
        let progress = m.health / m.max_health();
        cx.push(Action::Fight(FightEvent::Seen { uuid: m.uuid, progress, name: m.custom_name.clone() }));
    }
}

/// `checkCrystals`: heal 1 every 10 ticks from the nearest crystal, and look for the
/// nearest one within 32 now and then.
fn check_crystals(m: &mut Mob, cx: &mut Cx) {
    if let Some(c) = dr(m).nearest_crystal {
        if cx.scene.get(c).is_none() {
            d(m).nearest_crystal = None;
        } else if m.age % 10 == 0 && m.health < m.max_health() {
            let h = m.health + 1.0;
            m.set_health(h);
        }
    }
    if m.rng.int(10) == 0 {
        let area = m.bb().inflate(32.0, 32.0, 32.0);
        let pos = m.pos;
        let near = cx
            .scene
            .near(&area)
            .filter(|e| e.ty == id::END_CRYSTAL && e.bb.intersects(&area))
            .min_by(|a, b| a.dist_sqr(pos).total_cmp(&b.dist_sqr(pos)))
            .map(|e| e.id);
        d(m).nearest_crystal = near;
    }
}

// ---------------------------------------------------------------- damage and death

/// `EnderDragon.onCrystalDestroyed`: losing the crystal it heals from hurts its head; the
/// phase may turn on the player (`player` is the attacker or the nearest player in 64).
pub fn on_crystal_destroyed(m: &mut Mob, cx: &mut Cx, crystal: i32, pos: [i32; 3], player: Option<i32>) {
    if dr(m).nearest_crystal == Some(crystal) {
        d(m).hit_part = part::HEAD;
        let dmg = Damage {
            kind: DamageKind::Explosion,
            attacker: player,
            direct: Some(crystal),
            pos: Some([pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5]),
            breach: 0,
        };
        super::combat::hurt(m, cx, dmg, 10.0);
    }
    if dr(m).phase == Phase::HoldingPattern {
        if let Some(p) = player {
            if cx.scene.get(p).is_some_and(|e| e.alive() && !e.has(Ent::NOT_TARGETABLE)) {
                strafe_player(m, cx, p);
            }
        }
    }
}

/// The nearest player in combat range (64) of a destroyed crystal, when no player broke it.
pub fn crystal_blame(cx: &Cx, pos: [i32; 3]) -> Option<i32> {
    let p = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
    cx.scene.nearest_player(p, 64.0, |e| targetable(cx, e)).map(|e| e.id)
}

/// `EnderDragon.tickDeath`: rise for ten seconds dropping experience, then the fight ends.
fn tick_death(m: &mut Mob, cx: &mut Cx) {
    seen(m, cx);
    d(m).death_time += 1;
    let t = dr(m).death_time;
    let xp = if fight(m, cx).is_some_and(|f| !f.previously_killed) { 12000 } else { 500 };
    if t > 150 && t % 5 == 0 && cx.mob_drops {
        cx.push(Action::Xp { pos: m.pos, amount: (xp as f32 * 0.08) as i32 });
    }
    if t == 1 && !m.silent {
        cx.push(Action::Fight(FightEvent::DeathRoar { pos: m.block_pos() }));
    }
    m.pos[1] += 0.1_f32 as f64;
    for p in d(m).parts.iter_mut() {
        p[1] += 0.1_f32 as f64;
    }
    if t >= 200 {
        if cx.mob_drops {
            cx.push(Action::Xp { pos: m.pos, amount: (xp as f32 * 0.2) as i32 });
        }
        if fight(m, cx).is_some() {
            cx.push(Action::Fight(FightEvent::Killed { uuid: m.uuid }));
        }
        m.removed = true;
        cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
    }
}

/// A new dragon as the fight makes it (`createNewDragon`): circling from the start.
pub fn new_for_fight(id: i32, pos: [f64; 3], yaw: f32) -> Mob {
    let mut m = Mob::new(id::ENDER_DRAGON, id, pos, super::SpawnReason::Event);
    set_phase_quiet(&mut m, Phase::HoldingPattern);
    m.yaw = yaw;
    m.head_yaw = yaw;
    m.body_yaw = yaw;
    m
}

pub struct DragonBehavior;
pub static DRAGON: DragonBehavior = DragonBehavior;

impl Behavior for DragonBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Dragon(Box::default());
        m.no_physics = true;
        set_phase_quiet(m, Phase::Hover);
        let pos = m.pos;
        d(m).parts = [pos; part::COUNT];
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        (m.t.width, m.t.height, m.t.eye)
    }
    fn pushable(&self, _m: &Mob) -> bool {
        false
    }
    fn affected_by_fluids(&self, _m: &Mob) -> bool {
        false
    }
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        5.0
    }
    fn sound_source(&self, _m: &Mob) -> u8 {
        5
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        // EnderDragon keeps LivingEntity's death sound; the roar is level event 1028. Bedrock hears
        // a warning at the deadly blow and "death" when it is over the portal.
        ("entity.generic.death", "mob.warning")
    }
    fn living_ai_step(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        dragon_ai_step(m, cx);
        true
    }
    fn tick_death(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        tick_death(m, cx);
        true
    }
    fn handle_killing_blow(&self, m: &mut Mob, cx: &mut Cx) {
        if !dr(m).phase.sitting() {
            m.set_health(1.0);
            set_phase(m, cx, Phase::Dying);
        }
    }
    fn takes_knockback(&self, m: &Mob) -> bool {
        !dr(m).phase.sitting()
    }
    /// `EnderDragon.kill`: gone at once, no experience or death animation; the fight
    /// counts it as killed.
    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.removed = true;
        cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
        if fight(m, cx).is_some() {
            seen(m, cx);
            cx.push(Action::Fight(FightEvent::Killed { uuid: m.uuid }));
        }
        true
    }
    /// `EnderDragon.hurt`: a hit counts as one even if it takes nothing, which is what most
    /// do that no player is behind.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, dmg: Damage, amount: f32) -> Option<bool> {
        let part = std::mem::replace(&mut d(m).hit_part, part::BODY);
        let phase = dr(m).phase;
        if phase == Phase::Dying {
            return Some(false);
        }
        let mut amount = amount;
        if phase.perched() && dmg.kind.cannot_hurt_perching_ender_dragon() {
            if let Some(direct) = dmg.direct {
                cx.push(Action::Ignite { target: direct, ticks: 20, lit: None });
            }
            amount = 0.0;
        }
        if part != part::HEAD && part != part::NECK {
            amount = amount / 4.0 + amount.min(1.0);
        }
        if amount < 0.01 {
            return Some(false);
        }
        let by_player = dmg.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.player);
        if !by_player && !dmg.kind.always_hurts_ender_dragons() {
            return Some(true);
        }
        let before = m.health;
        super::combat::living_hurt(m, cx, dmg, amount);
        if dr(m).phase.sitting() {
            let lost = before - m.health;
            let max = m.max_health();
            let d = d(m);
            d.sitting_damage += lost;
            if d.sitting_damage > 0.25 * max {
                d.sitting_damage = 0.0;
                set_phase(m, cx, Phase::Takeoff);
            }
        }
        Some(true)
    }
    fn can_be_affected(&self, _m: &Mob, _e: &crate::game::effect::Effect) -> bool {
        false
    }
    fn xp_reward(&self, _m: &mut Mob, _cx: &mut Cx) -> i32 {
        0
    }
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn requires_persistence(&self, _m: &Mob) -> bool {
        true
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let d = dr(m);
        c.insert("DragonPhase", Tag::Int(d.phase.id()));
        c.insert("DragonDeathTime", Tag::Int(d.death_time));
        c.insert("sitting_damage_received", Tag::Float(d.sitting_damage));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(p) = c.int("DragonPhase") {
            set_phase_quiet(m, Phase::by_id(p as i32));
        }
        let d = d(m);
        d.death_time = c.int("DragonDeathTime").unwrap_or(0) as i32;
        d.sitting_damage = c.get("sitting_damage_received").and_then(|t| t.as_f64()).unwrap_or(0.0) as f32;
    }
}
