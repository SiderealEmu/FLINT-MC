//! Dropped items, experience orbs, falling blocks and lit TNT on the move: the parts of
//! vanilla's `Entity` that all four use: `EntityFluidInteraction` (water and lava currents,
//! splashes), `move` (collisions, bouncing off slime blocks and beds, the block speed factor),
//! `applyEffectsFromBlocks` (bubble columns, cobwebs, powder snow, honey, slime, fire and the
//! rest) and falls. Then `ItemEntity.tick` and `ExperienceOrb.tick` (falling.rs and
//! explosion.rs have the other two).
//!
//! Each one runs its whole tick before the next, in id order (vanilla ticks entities in the
//! order they joined the level, and ids rise with it), so merging stacks and orbs sees its
//! neighbours as vanilla does: sim/stacks.rs `tick_lights`.

use super::bed::Live;
use super::entity_save::UNLIMITED_AGE;
use super::gameevent::GameCtx;
use super::update::{DOWN, P, UPDATE_LIMIT, sturdy};
use super::*;
use crate::game::collide::{Snow, Who};
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::{self as mblocks, Special};
use crate::game::mob::fluid::{self as mfluid, Fluid};
use crate::game::mob::motion::{self, deflate, expand_towards, swept_hits};
use crate::game::mob::view::{self, BlockView};

/// Vanilla `1.0E-5F`, the shrink of the box that checks the blocks an entity is inside.
pub(super) const INSIDE_EPS: f64 = 1.0e-5_f32 as f64;
/// `getAirDrag`: they keep 98% of their speed each tick.
pub(super) const AIR_DRAG: f32 = 0.98;
const WATER: usize = 0;
const LAVA: usize = 1;

/// One fluid as `EntityFluidInteraction.Tracker` keeps it.
#[derive(Clone, Copy, Default)]
pub(super) struct Track {
    /// Whether the tracker exists: made when a scan meets the fluid, dropped by the first
    /// scan after one that found none of it.
    live: bool,
    was_in: bool,
    height: f64,
    eyes: bool,
    /// The current: `CurrentAccumulator` height, sum and count.
    cur_height: f64,
    current: [f64; 3],
    count: u32,
}

/// What `updateFluidInteraction` found for a light entity: water and lava, and whether it
/// touched water on its way since then (`touchedWhileMoving`).
#[derive(Clone, Copy, Default)]
pub(super) struct Wet([Track; 2], bool);

impl Wet {
    /// `isInWater` / `isInLava`.
    pub(super) fn is_in(&self, i: usize) -> bool {
        self.0[i].live && self.0[i].height > 0.0
    }
    pub(super) fn in_lava(&self) -> bool {
        self.is_in(LAVA)
    }
    pub(super) fn in_water(&self) -> bool {
        self.is_in(WATER)
    }
    /// `getFallDistanceMultiplier`: water takes a fall away, lava half of it. (Falling blocks
    /// never look for fluids: lava does nothing to their falls, and water they met once stays.)
    fn fall_multiplier(&self) -> f64 {
        if self.1 || self.is_in(WATER) {
            0.0
        } else if self.is_in(LAVA) {
            0.5
        } else {
            1.0
        }
    }
    /// `getFluidHeight`.
    fn height(&self, i: usize) -> f64 {
        if self.0[i].live { self.0[i].height } else { 0.0 }
    }
    /// `isEyeInFluid(WATER)`.
    fn eyes_in_water(&self) -> bool {
        self.0[WATER].live && self.0[WATER].eyes
    }
}

/// `Entity.Movement`: a move the block effects follow, axis by axis when it carries the
/// movement it was asked to make.
#[derive(Clone, Copy, Debug)]
pub(super) struct Move {
    pub(super) from: [f64; 3],
    pub(super) to: [f64; 3],
    pub(super) asked: Option<[f64; 3]>,
}

/// Where a light entity ticks: the blocks around it, what else stops it (boats), and lists to
/// fill: one for boxes, and one for the entities that go away.
pub(super) struct Room<'a> {
    pub(super) v: Live<'a>,
    pub(super) solids: &'a [Aabb],
    pub(super) boxes: &'a mut Vec<Aabb>,
    pub(super) gone: &'a mut Vec<i32>,
}

/// What a move ran into.
#[derive(Default)]
pub(super) struct Hit {
    v_below: bool,
    /// The block a bounce came off, and where (`bounceOn`, `GameEvent.BOUNCE`).
    bounced: Option<(u16, [i32; 3])>,
}

#[inline]
fn len2(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

/// `Vec3.normalize`.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = len2(v).sqrt();
    if l < 1.0e-5_f32 as f64 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// `Mth.equal` for doubles.
#[inline]
fn mth_equal(a: f64, b: f64) -> bool {
    (b - a).abs() < 1.0e-5_f32 as f64
}

fn floor3(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

fn state_at(v: &dyn BlockView, p: [i32; 3]) -> u16 {
    v.block(p[0], p[1], p[2])
}

/// `isCollisionShapeFullBlock`.
fn full_block(state: u16) -> bool {
    let reg = registry();
    matches!(reg.shapes[reg.info(state).shape as usize].as_slice(), [b] if *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
}

/// The same for a block that a piston is moving to `p`: full once it is there.
fn full_mover(v: &dyn BlockView, p: [i32; 3]) -> bool {
    let cell = Aabb { min: p.map(|c| c as f64), max: p.map(|c| c as f64 + 1.0) };
    let mut full = false;
    v.movers(&cell, &mut |at, b| full |= at == p && b == cell);
    full
}

/// `getEntityCollisions`: the boxes of the entities others collide with (boats) that meet
/// `area` grown by 1e-7, so one only touching counts; nothing for a box under 1e-7 across.
fn entity_boxes<'a>(solids: &'a [Aabb], area: &Aabb) -> impl Iterator<Item = &'a Aabb> {
    let size = (area.max[0] - area.min[0] + area.max[1] - area.min[1] + area.max[2] - area.min[2]) / 3.0;
    let test = area.inflate(1.0e-7, 1.0e-7, 1.0e-7);
    let any = size >= 1.0e-7;
    solids.iter().filter(move |b| any && b.intersects(&test))
}

/// `noCollision(this, box)` turned round: a block, the world border, or an entity others
/// collide with is in the box (or touches it, for the entity).
fn blocked(v: &dyn BlockView, solids: &[Aabb], who: &Who, area: &Aabb) -> bool {
    view::has_collision_for(v, who, area) || entity_boxes(solids, area).next().is_some()
}

/// `FluidState.getHeightForCamera`: a source under a block with a sturdy bottom fills its
/// block to the top.
fn camera_height(v: &dyn BlockView, f: Fluid, x: i32, y: i32, z: i32) -> f32 {
    if f.is_source() && sturdy(v.block(x, y + 1, z), DOWN) {
        return 1.0;
    }
    motion::fluid_height(v, f, x, y, z)
}

impl Entity {
    pub(super) fn bb(&self) -> Aabb {
        Aabb::at(self.pos, self.size(), self.size())
    }

    pub(super) fn is_item(&self) -> bool {
        matches!(self.body, Body::Item { .. })
    }

    /// `getGravity`.
    pub(super) fn gravity(&self) -> f64 {
        match self.body {
            _ if self.no_gravity => 0.0,
            Body::Xp { .. } => 0.03,
            _ => 0.04,
        }
    }

    /// The type's `eyeHeight`, 85% of the height by default.
    fn eye_height(&self) -> f64 {
        (match self.body {
            Body::Item { .. } => 0.2125_f32,
            Body::Xp { .. } => 0.5 * 0.85_f32,
            Body::Tnt(_) => 0.15_f32,
            Body::Falling(_) => 0.98 * 0.85_f32,
        }) as f64
    }

    /// `CollisionContext.of(entity)`: powder snow holds falling blocks, and stops for a moment
    /// whatever fell more than 2.5 blocks.
    fn who(&self) -> Who<'static> {
        let snow = if matches!(self.body, Body::Falling(_)) { Snow::Rests } else { Snow::Sinks };
        Who { fallen: self.fall, snow, ..Who::thing_at(self.pos) }
    }

    /// `ItemEntity.isMergable`.
    fn mergable(&self) -> bool {
        match &self.body {
            Body::Item { stack, pickup_delay } => {
                *pickup_delay != 32767 && self.age != UNLIMITED_AGE && self.age < DESPAWN_AGE && (stack.count as u32) < stack.max_stack() as u32
            }
            _ => false,
        }
    }

    /// `getOnPos(offset)`.
    fn on_pos(&self, v: &dyn BlockView, off: f32) -> [i32; 3] {
        let y = (self.pos[1] - off as f64).floor() as i32;
        match self.support {
            Some(s) if off <= 1.0e-5 => s,
            Some(s) => {
                let sp = mblocks::special(state_at(v, s));
                if (off <= 0.5 && sp == Special::Fence) || sp == Special::Wall || sp == Special::FenceGate { s } else { [s[0], y, s[2]] }
            }
            None => [self.pos[0].floor() as i32, y, self.pos[2].floor() as i32],
        }
    }

    /// `getBlockPosBelowThatAffectsMyMovement`: items and orbs reach further down.
    fn pos_below(&self, v: &dyn BlockView) -> [i32; 3] {
        self.on_pos(v, if matches!(self.body, Body::Item { .. } | Body::Xp { .. }) { 0.999999 } else { 0.500001 })
    }

    /// `EntityFluidInteraction.update` and `applyCurrentsTo` (fluids push all but falling
    /// blocks). Whether it went into water just now (and it is not its first tick).
    pub(super) fn update_fluids(&mut self, v: &dyn BlockView, first_tick: bool, fast_lava: bool) -> bool {
        self.wet.1 = false;
        for t in self.wet.0.iter_mut().filter(|t| t.live) {
            if t.height == 0.0 && !t.eyes {
                *t = Track::default();
            } else {
                *t = Track { live: true, was_in: true, ..Track::default() };
            }
        }
        // `getFluidInteractionBox`
        let mut bb = deflate(&self.bb(), 0.001);
        if let Some(top) = self.ride.as_ref().and_then(|r| r.dry_below) {
            if top >= bb.max[1] {
                return false;
            }
            bb.min[1] = bb.min[1].max(top);
        }
        let lo = floor3(bb.min);
        let hi = [bb.max[0].ceil() as i32 - 1, bb.max[1].ceil() as i32 - 1, bb.max[2].ceil() as i32 - 1];
        let entity_y = self.pos[1];
        let (ex, ez) = (self.pos[0].floor() as i32, self.pos[2].floor() as i32);
        let eye_y = self.pos[1] + self.eye_height();
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let f = mfluid::of(v.block(x, y, z));
                    if f.is_empty() {
                        continue;
                    }
                    let bottom = y as f64;
                    let top = bottom + motion::fluid_height(v, f, x, y, z) as f64;
                    if top < bb.min[1] {
                        continue;
                    }
                    let t = &mut self.wet.0[if f.is_water() { WATER } else { LAVA }];
                    if !t.live {
                        *t = Track { live: true, ..Track::default() };
                    }
                    if x == ex && z == ez && eye_y >= bottom && eye_y <= bottom + camera_height(v, f, x, y, z) as f64 {
                        t.eyes = true;
                    }
                    t.height = (top - entity_y).max(t.height);
                    let mut flow = motion::flow(v, f, x, y, z);
                    t.cur_height = t.height.max(t.cur_height);
                    if t.cur_height < 0.4 {
                        flow = flow.map(|c| c * t.cur_height);
                    }
                    for a in 0..3 {
                        t.current[a] += flow[a];
                    }
                    t.count += 1;
                }
            }
        }
        let w = &self.wet.0[WATER];
        let entered = !first_tick && w.live && !w.was_in && w.height > 0.0;
        if self.wet.0.iter().any(|t| t.live) {
            let mut impulse = [0.0; 3];
            for (i, t) in self.wet.0.iter().enumerate() {
                if !t.live || t.count == 0 || len2(t.current) < 1.0e-5_f32 as f64 {
                    continue;
                }
                let scale = if i == WATER {
                    0.014
                } else if fast_lava {
                    0.007
                } else {
                    0.0023333333333333335
                };
                let n = normalize(t.current);
                for a in 0..3 {
                    impulse[a] += n[a] * scale;
                }
            }
            let old = self.vel;
            let (nx, nz) = (old[0] + impulse[0], old[2] + impulse[2]);
            let il = len2(impulse).sqrt();
            if nx * nx + nz * nz < 9.0e-6 && il > 1.0e-5_f32 as f64 && il < 0.0045000000000000005 {
                impulse = normalize(impulse).map(|c| c * 0.0045000000000000005);
            }
            self.vel = [old[0] + impulse[0], old[1] + impulse[1], old[2] + impulse[2]];
        }
        entered
    }

    /// `ItemEntity.setFluidMovement`.
    fn fluid_movement(&mut self, keep: f32) {
        let v = self.vel;
        let up = if v[1] < 0.06_f32 as f64 { 5.0e-4_f32 as f64 } else { 0.0 };
        self.vel = [v[0] * keep as f64, v[1] + up, v[2] * keep as f64];
    }

    /// `Entity.moveTowardsClosestSpace`, `speed` being vanilla's random 0.1 to 0.3.
    fn towards_closest_space(&mut self, v: &dyn BlockView, at: [f64; 3], speed: f32) {
        let p = floor3(at);
        let d = [at[0] - p[0] as f64, at[1] - p[1] as f64, at[2] - p[2] as f64];
        // North, south, west, east, up: (axis, step).
        const DIRS: [(usize, i32); 5] = [(2, -1), (2, 1), (0, -1), (0, 1), (1, 1)];
        let (mut best, mut closest) = ((1, 1), f64::MAX);
        for (axis, step) in DIRS {
            let mut n = p;
            n[axis] += step;
            if full_block(state_at(v, n)) || full_mover(v, n) {
                continue;
            }
            let o = if step > 0 { 1.0 - d[axis] } else { d[axis] };
            if o < closest {
                closest = o;
                best = (axis, step);
            }
        }
        let mut vel = self.vel.map(|c| c * 0.75);
        vel[best.0] = (best.1 as f32 * speed) as f64;
        self.vel = vel;
    }

    /// `Entity.checkSupportingBlock`.
    fn check_support(&mut self, v: &dyn BlockView, mv: [f64; 3]) {
        if !self.on_ground {
            self.no_blocks = false;
            self.support = None;
            return;
        }
        let bb = self.bb();
        let test = Aabb { min: [bb.min[0], bb.min[1] - 1.0e-6, bb.min[2]], max: [bb.max[0], bb.min[1], bb.max[2]] };
        let who = Who { at: None, ..self.who() };
        let mut s = motion::find_support(v, &who, self.pos, &test);
        if s.is_some() || self.no_blocks {
            self.support = s;
        } else {
            s = motion::find_support(v, &who, self.pos, &motion::moved(&test, [-mv[0], 0.0, -mv[2]]));
            self.support = s;
        }
        self.no_blocks = s.is_none();
    }

    /// `Entity.move(SELF, delta)` for a light entity: no stepping up, no movement sounds.
    /// The move made, if any, for the block effects.
    /// (`piston`: a piston moves it, `MoverType.PISTON`.)
    fn do_move(&mut self, v: &dyn BlockView, solids: &[Aabb], mut delta: [f64; 3], boxes: &mut Vec<Aabb>, piston: bool) -> (Option<Move>, Hit) {
        let mut hit = Hit::default();
        if self.no_physics {
            self.pos = [self.pos[0] + delta[0], self.pos[1] + delta[1], self.pos[2] + delta[2]];
            return (None, hit);
        }
        if len2(self.stuck) > 1.0e-7 {
            if !piston {
                delta = [delta[0] * self.stuck[0], delta[1] * self.stuck[1], delta[2] * self.stuck[2]];
            }
            self.stuck = [0.0; 3];
            self.vel = [0.0; 3];
        }
        let bb = self.bb();
        let mv = if len2(delta) == 0.0 {
            delta
        } else {
            boxes.clear();
            let area = expand_towards(&bb, delta);
            boxes.extend(entity_boxes(solids, &area));
            let who = self.who();
            boxes.extend(who.walls(v.border(), &area));
            view::block_boxes_for(v, &who, &area, boxes);
            motion::collide_with(delta, &bb, boxes)
        };
        let ml = len2(mv);
        let mut made = None;
        if ml > 1.0e-7 || len2(delta) - ml < 1.0e-7 {
            let from = self.pos;
            self.pos = [from[0] + mv[0], from[1] + mv[1], from[2] + mv[2]];
            made = Some(Move { from, to: self.pos, asked: Some(delta) });
        }
        let (xc, zc) = (!mth_equal(delta[0], mv[0]), !mth_equal(delta[2], mv[2]));
        // The server is the authority over them, so this runs even without a vertical move.
        let v_coll = delta[1] != mv[1];
        hit.v_below = v_coll && delta[1] < 0.0;
        self.on_ground = hit.v_below;
        self.check_support(v, mv);
        let ep = self.on_pos(v, 0.2);
        let es = state_at(v, ep);
        if (delta[1].abs() > 0.0 && v_coll) || xc || zc {
            hit.bounced = self.restitute(v, es, xc, zc, v_coll, hit.v_below, mv);
        }
        let f = self.speed_factor(v) as f64;
        self.vel[0] *= f;
        self.vel[2] *= f;
        (made, hit)
    }

    /// `Entity.restituteMovementAfterCollisions` for something that is not living: it does
    /// not bounce off walls, and a slime block or bed gives back 80% of its own bounce.
    fn restitute(&mut self, v: &dyn BlockView, es: u16, xc: bool, zc: bool, v_coll: bool, v_below: bool, mv: [f64; 3]) -> Option<(u16, [i32; 3])> {
        let mut rest = 0.0f64;
        let cur = self.vel;
        let mut after = cur;
        if xc {
            after[0] = -cur[0] * rest;
        }
        if zc {
            after[2] = -cur[2] * rest;
        }
        let mut bounced = false;
        if v_coll {
            let g = self.gravity();
            if v_below {
                rest = if !(-cur[1] <= g) && !motion::suppresses_bounce(es) { rest.max((motion::bounce_restitution(es) * 0.8) as f64) } else { 0.0 };
            }
            let (comp, drag) = if rest > 0.0 {
                let portion = mv[1] / cur[1];
                bounced = true;
                (portion * g, 1.0 + portion * (AIR_DRAG as f64 - 1.0))
            } else {
                (0.0, 1.0)
            };
            after[1] = (comp - cur[1]) * drag * rest;
        }
        self.vel = after;
        bounced.then(|| (es, self.pos_below(v)))
    }

    /// `getBlockSpeedFactor`: soul sand and honey slow what moves over them.
    fn speed_factor(&self, v: &dyn BlockView) -> f32 {
        let here_state = state_at(v, floor3(self.pos));
        let here = motion::speed_factor(here_state);
        let name = registry().block_of(here_state).name;
        if name == "water" || name == "bubble_column" || here != 1.0 { here } else { motion::speed_factor(state_at(v, self.pos_below(v))) }
    }

    /// The moves the block effects follow (`applyEffectsFromBlocks()`): this tick's move,
    /// and anything since, or else from the old position to here.
    fn record_moves(&mut self, old: [f64; 3], made: Option<Move>) {
        self.moves.clear();
        match made {
            None => self.moves.push(Move { from: old, to: self.pos, asked: None }),
            Some(m) => {
                self.moves.push(m);
                if len2([m.to[0] - self.pos[0], m.to[1] - self.pos[1], m.to[2] - self.pos[2]]) > 9.9999994e-11_f32 as f64 {
                    self.moves.push(Move { from: m.to, to: self.pos, asked: None });
                }
            }
        }
    }

    /// The ground friction after a move: `getAirDrag()` times the friction of the block
    /// below (an item or orb reaches almost a full block down for it).
    fn ground_friction(&self, v: &dyn BlockView) -> f32 {
        if self.on_ground { AIR_DRAG * motion::block_friction(state_at(v, self.pos_below(v))) } else { AIR_DRAG }
    }
}

/// The parts of a move the block effects check, with the move along each axis in turn when
/// it knows the movement it was asked to make (`Direction.axisStepOrder`: Y, then the
/// larger of X and Z, then the other).
fn segments(moves: &[Move]) -> ([([f64; 3], [f64; 3]); 8], usize) {
    let mut out = [([0.0; 3], [0.0; 3]); 8];
    let mut n = 0;
    let mut push = |seg| {
        if n < out.len() {
            out[n] = seg;
            n += 1;
        }
    };
    for m in moves {
        let d = [m.to[0] - m.from[0], m.to[1] - m.from[1], m.to[2] - m.from[2]];
        match m.asked {
            Some(a) if len2(d) > 0.0 => {
                let order = if a[0].abs() < a[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
                let mut p = m.from;
                for axis in order {
                    if d[axis] != 0.0 {
                        let mut to = p;
                        to[axis] += d[axis];
                        push((p, to));
                        p = to;
                    }
                }
            }
            _ => push((m.from, m.to)),
        }
    }
    (out, n)
}

/// The blocks a box meets on its way, in vanilla's order (`forEachBlockIntersectedBetween`):
/// first those it starts in, then what it comes into along the way. (A move is taken axis by
/// axis; one that is not, a teleport, meets every block of the box around it.)
struct Cells {
    first: [i32; 3],
    /// The way to go along each axis, 1 or -1, and how far.
    step: [i32; 3],
    len: [i32; 3],
    /// The axes from the slowest to the fastest.
    order: [usize; 3],
    next: Option<[i32; 3]>,
}

impl Cells {
    fn new(lo: [i32; 3], hi: [i32; 3], d: [f64; 3], order: [usize; 3]) -> Cells {
        let up = d.map(|d| d >= 0.0);
        Cells {
            first: std::array::from_fn(|a| if up[a] { lo[a] } else { hi[a] }),
            step: up.map(|u| if u { 1 } else { -1 }),
            len: std::array::from_fn(|a| hi[a] - lo[a]),
            order,
            next: (0..3).all(|a| hi[a] >= lo[a]).then_some([0; 3]),
        }
    }

    /// The box is at `to` after having gone `d`.
    fn on_way(to: &Aabb, d: [f64; 3]) -> [Cells; 2] {
        let (lo, hi) = (floor3(to.min), floor3(to.max));
        if len2(d) < INSIDE_EPS * INSIDE_EPS {
            // `BlockPos.betweenClosed`.
            return [Cells::new(lo, hi, [0.0; 3], [2, 1, 0]), Cells::new([0; 3], [-1; 3], d, [2, 1, 0])];
        }
        let from = motion::moved(to, d.map(|c| -c));
        let (lo0, hi0) = (floor3(from.min), floor3(from.max));
        // `Direction.axisStepOrder`.
        let order = if d[0].abs() < d[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
        let start = Cells::new(lo0, hi0, d, order);
        // The rest of the way: what lies beyond the box it started in, layer by layer.
        let along = (0..3).fold(1, |m, a| if d[a].abs() > d[m].abs() { a } else { m });
        let (mut l, mut h) = (std::array::from_fn(|a| lo[a].min(lo0[a])), std::array::from_fn(|a| hi[a].max(hi0[a])));
        if (0..3).all(|a| a == along || d[a] == 0.0) {
            if d[along] >= 0.0 { l[along] = hi0[along] + 1 } else { h[along] = lo0[along] - 1 }
        }
        let layers = match along {
            0 => [0, 1, 2],
            2 => [2, 1, 0],
            _ => [1, 0, 2],
        };
        [start, Cells::new(l, h, d, layers)]
    }
}

impl Iterator for Cells {
    type Item = [i32; 3];

    fn next(&mut self) -> Option<[i32; 3]> {
        let i = self.next?;
        let cell = std::array::from_fn(|a| self.first[a] + self.step[a] * i[a]);
        self.next = None;
        for (n, &axis) in self.order.iter().enumerate().rev() {
            if i[axis] < self.len[axis] {
                let mut j = i;
                j[axis] += 1;
                for &faster in &self.order[n + 1..] {
                    j[faster] = 0;
                }
                self.next = Some(j);
                break;
            }
        }
        Some(cell)
    }
}

/// What the blocks a light entity touched this tick do after its velocity effects, in the
/// order `InsideBlockEffectApplier.StepBasedCollector` applies them: FIRE_IGNITE and its
/// hurts, LAVA_IGNITE and its hurts, then EXTINGUISH (water cauldrons and powder snow run
/// just before it).
#[derive(Default)]
pub(super) struct Touched {
    pub(super) fire: bool,
    pub(super) fire_hurts: Vec<f32>,
    pub(super) lava: bool,
    pub(super) lava_hurts: u8,
    pub(super) before_extinguish: Vec<(P, Special)>,
    pub(super) extinguish: bool,
}

impl Sim {
    /// `Entity.baseTick` of an item or orb: fluids, burning, the void, the burning flag.
    /// Whether it is still there.
    fn item_base_tick(&mut self, id: i32, room: &mut Room) -> bool {
        let fast_lava = self.fast_lava();
        let min_y = self.dim().min_y();
        let Some(e) = self.entities.get_mut(&id) else { return false };
        e.extinguish_cooldown -= 1;
        let first = e.ticks == 1;
        if e.update_fluids(&room.v, first, fast_lava) && e.is_item() {
            self.item_splash(id);
        }
        let in_lava = self.entities.get(&id).is_some_and(|e| e.wet.in_lava());
        self.entity_burn_hurt(id, in_lava);
        let Some(e) = self.entities.get(&id) else { return false };
        // checkBelowWorld
        if e.pos[1] < (min_y - 64) as f64 {
            self.remove_light(id);
            room.gone.push(id);
            return false;
        }
        self.entity_fire_flag(id);
        true
    }

    /// `ItemEntity.tick`.
    pub(super) fn tick_item(&mut self, id: i32, room: &mut Room) {
        if !self.item_base_tick(id, room) {
            return;
        }
        let speed = fastrand::f32() * 0.2 + 0.1;
        let Some(e) = self.entities.get_mut(&id) else { return };
        if let Body::Item { pickup_delay, .. } = &mut e.body
            && *pickup_delay > 0
            && *pickup_delay != 32767
        {
            *pickup_delay -= 1;
        }
        let old = e.pos;
        if e.wet.is_in(WATER) && e.wet.height(WATER) > 0.1_f32 as f64 {
            e.fluid_movement(0.99);
        } else if e.wet.in_lava() && e.wet.height(LAVA) > 0.1_f32 as f64 {
            e.fluid_movement(0.95);
        } else {
            e.vel[1] -= e.gravity();
        }
        let bb = e.bb();
        e.no_physics = blocked(&room.v, room.solids, &e.who(), &deflate(&bb, 1.0e-7));
        if e.no_physics {
            e.towards_closest_space(&room.v, [e.pos[0], (bb.min[1] + bb.max[1]) / 2.0, e.pos[2]], speed);
        }
        let h2 = e.vel[0] * e.vel[0] + e.vel[2] * e.vel[2];
        if e.on_ground && !(h2 > 1.0e-5_f32 as f64) && (e.ticks as i64 + id as i64) % 4 != 0 {
            // A resting item feels the blocks of its last move again.
            self.light_block_effects(id, &room.v);
        } else {
            self.light_move(id, old, room);
            let Some(e) = self.entities.get_mut(&id) else { return };
            let ground = e.ground_friction(&room.v) as f64;
            e.vel = [e.vel[0] * ground, e.vel[1] * AIR_DRAG as f64, e.vel[2] * ground];
            if e.on_ground && e.vel[1] < 0.0 {
                e.vel[1] *= -0.5;
            }
        }
        let Some(e) = self.entities.get(&id) else { return };
        let moved = floor3(old) != floor3(e.pos);
        if e.ticks % if moved { 2 } else { 40 } == 0 && e.mergable() {
            self.merge_item(id, room.gone);
        }
        let fast_lava = self.fast_lava();
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.age != UNLIMITED_AGE {
            e.age += 1;
        }
        if e.update_fluids(&room.v, false, fast_lava) {
            self.item_splash(id);
        }
        if self.entities.get(&id).is_some_and(|e| e.age >= DESPAWN_AGE) {
            self.remove_light(id);
            room.gone.push(id);
        }
    }

    /// `ExperienceOrb.tick`.
    pub(super) fn tick_orb(&mut self, id: i32, room: &mut Room) {
        if !self.item_base_tick(id, room) {
            return;
        }
        let r = [fastrand::f32(), fastrand::f32(), fastrand::f32(), fastrand::f32()];
        let speed = fastrand::f32() * 0.2 + 0.1;
        let Some(e) = self.entities.get_mut(&id) else { return };
        let colliding = blocked(&room.v, room.solids, &e.who(), &e.bb());
        if e.wet.eyes_in_water() {
            let m = e.vel;
            e.vel = [m[0] * 0.99_f32 as f64, (m[1] + 5.0e-4_f32 as f64).min(0.06_f32 as f64), m[2] * 0.99_f32 as f64];
        } else if !colliding {
            e.vel[1] -= e.gravity();
        }
        if mfluid::of(state_at(&room.v, floor3(e.pos))).is_lava() {
            e.vel = [((r[0] - r[1]) * 0.2) as f64, 0.2_f32 as f64, ((r[2] - r[3]) * 0.2) as f64];
        }
        let ticks = e.ticks;
        if ticks % 20 == 1 {
            self.merge_orbs(id, room.gone);
        }
        self.orb_follow(id);
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.following.is_none() && colliding && blocked(&room.v, room.solids, &e.who(), &motion::moved(&e.bb(), e.vel)) {
            let bb = e.bb();
            e.towards_closest_space(&room.v, [e.pos[0], (bb.min[1] + bb.max[1]) / 2.0, e.pos[2]], speed);
        }
        let (old, fall) = (e.pos, e.vel[1]);
        let Some(hit) = self.light_move(id, old, room) else { return };
        let Some(e) = self.entities.get_mut(&id) else { return };
        let f = e.ground_friction(&room.v) as f64;
        e.vel = e.vel.map(|c| c * f);
        if hit.v_below && fall < -e.gravity() {
            e.vel[1] = -fall * 0.4;
        }
        e.age += 1;
        if e.age >= DESPAWN_AGE {
            self.remove_light(id);
            room.gone.push(id);
        }
    }

    /// `ExperienceOrb.followNearbyPlayer`: the nearest player within 8 blocks pulls it in.
    fn orb_follow(&mut self, id: i32) {
        let Some(e) = self.entities.get(&id) else { return };
        let pos = e.pos;
        let dist2 = |p: &Player| (p.snap.pos.x - pos[0]).powi(2) + (p.snap.pos.y - pos[1]).powi(2) + (p.snap.pos.z - pos[2]).powi(2);
        let keep = e.following.and_then(|f| self.players.get(&f)).is_some_and(|p| p.snap.dim == self.dim() && p.gamemode != 3 && dist2(p) <= 64.0);
        let following = if keep {
            e.following
        } else {
            // `getNearestPlayer(this, 8)` leaves out spectators; ties go to the lowest id.
            let mut best: Option<(f64, i32)> = None;
            for (&pid, p) in self.players.iter() {
                let d = dist2(p);
                if p.gamemode != 3 && d < 64.0 && best.is_none_or(|(bd, bid)| d < bd || (d == bd && pid < bid)) {
                    best = Some((d, pid));
                }
            }
            best.map(|(_, pid)| pid).filter(|pid| !self.players[pid].dead)
        };
        let target = following
            .and_then(|f| self.players.get(&f))
            .map(|p| [p.snap.pos.x, p.snap.pos.y + (if p.env.sneaking { 1.27_f32 } else { 1.62_f32 }) as f64 / 2.0, p.snap.pos.z]);
        let Some(e) = self.entities.get_mut(&id) else { return };
        e.following = following;
        if let Some(t) = target {
            let d = [t[0] - pos[0], t[1] - pos[1], t[2] - pos[2]];
            let power = 1.0 - len2(d).sqrt() / 8.0;
            let n = normalize(d);
            for a in 0..3 {
                e.vel[a] += n[a] * (power * power * 0.1);
            }
        }
    }

    /// `ItemEntity.mergeWithNeighbours`: stacks of the same item within half a block
    /// sideways (and touching up and down) join, the smaller into the bigger.
    pub(super) fn merge_item(&mut self, id: i32, gone: &mut Vec<i32>) {
        let Some(e) = self.entities.get(&id) else { return };
        let area = e.bb().inflate(0.5, 0.0, 0.5);
        let mut near: Vec<i32> = self.entities.iter().filter(|&(&o, oe)| o != id && oe.mergable() && oe.bb().intersects(&area)).map(|(&o, _)| o).collect();
        near.sort_unstable();
        for other in near {
            if !self.entities.get(&other).is_some_and(|o| o.mergable()) {
                continue;
            }
            self.try_merge(id, other, gone);
            if !self.entities.contains_key(&id) {
                break;
            }
        }
    }

    /// `ItemEntity.tryToMerge`.
    fn try_merge(&mut self, id: i32, other: i32, gone: &mut Vec<i32>) {
        let (Some(a), Some(b)) = (self.entities.get(&id), self.entities.get(&other)) else { return };
        let (Body::Item { stack: sa, .. }, Body::Item { stack: sb, .. }) = (&a.body, &b.body) else { return };
        if a.owner() != b.owner() || sa.count as u32 + sb.count as u32 > sb.max_stack() as u32 || !sa.stacks_with(sb) {
            return;
        }
        let (to, from) = if sb.count < sa.count { (id, other) } else { (other, id) };
        let Some(f) = self.entities.get(&from) else { return };
        let (from_age, from_count, from_delay) = match &f.body {
            Body::Item { stack, pickup_delay } => (f.age, stack.count, *pickup_delay),
            _ => return,
        };
        let Some(t) = self.entities.get_mut(&to) else { return };
        let Body::Item { stack, pickup_delay } = &mut t.body else { return };
        let room = (stack.max_stack().min(64) as i32 - stack.count as i32).max(0);
        let delta = room.min(from_count as i32) as u8;
        stack.count += delta;
        *pickup_delay = (*pickup_delay).max(from_delay);
        t.age = t.age.min(from_age);
        let snap = t.snapshot(to);
        self.broadcast(Event::EntityChanged(snap));
        let Some(f) = self.entities.get_mut(&from) else { return };
        if let Body::Item { stack, .. } = &mut f.body {
            stack.count -= delta;
            if stack.count == 0 {
                self.remove_light(from);
                gone.push(from);
            } else {
                let snap = f.snapshot(from);
                self.broadcast(Event::EntityChanged(snap));
            }
        }
    }

    /// `ExperienceOrb.scanForMerges`: orbs of the same value nearby whose ids are a
    /// multiple of 40 apart fold into this one.
    fn merge_orbs(&mut self, id: i32, gone: &mut Vec<i32>) {
        let Some(e) = self.entities.get(&id) else { return };
        let Body::Xp { value, .. } = e.body else { return };
        let area = e.bb().inflate(0.5, 0.5, 0.5);
        let mut near: Vec<i32> = self
            .entities
            .iter()
            .filter(|&(&o, oe)| o != id && (o - id) % 40 == 0 && matches!(oe.body, Body::Xp { value: v, .. } if v == value) && oe.bb().intersects(&area))
            .map(|(&o, _)| o)
            .collect();
        if near.is_empty() {
            return;
        }
        near.sort_unstable();
        for other in near {
            let Some(o) = self.remove_light(other) else { continue };
            gone.push(other);
            let Body::Xp { count: oc, .. } = o.body else { continue };
            if let Some(e) = self.entities.get_mut(&id)
                && let Body::Xp { count, .. } = &mut e.body
            {
                *count = count.saturating_add(oc);
                e.age = e.age.min(o.age);
            }
        }
        if let Some(e) = self.entities.get(&id) {
            let snap = e.snapshot(id);
            self.broadcast(Event::EntityChanged(snap));
        }
    }

    /// `ExperienceOrb.tryMergeToExisting`: new experience joins an orb of the same value
    /// near where it appears, one of a random fortieth of the orbs (by id). Whether it did.
    pub(super) fn xp_merge_to_existing(&mut self, pos: [f64; 3], value: u16) -> bool {
        let area = Aabb { min: [pos[0] - 0.5, pos[1] - 0.5, pos[2] - 0.5], max: [pos[0] + 0.5, pos[1] + 0.5, pos[2] + 0.5] };
        let class = fastrand::i32(0..40);
        let found = self
            .entities
            .iter()
            .filter(|&(&id, e)| (id - class) % 40 == 0 && matches!(e.body, Body::Xp { value: v, .. } if v == value) && e.bb().intersects(&area))
            .map(|(&id, _)| id)
            .min();
        let Some(e) = found.and_then(|id| self.entities.get_mut(&id)) else { return false };
        if let Body::Xp { count, .. } = &mut e.body {
            *count = count.saturating_add(1);
        }
        e.age = 0;
        true
    }

    /// `Entity.doWaterSplashEffect` for an item: the splash sound and the game event.
    fn item_splash(&mut self, id: i32) {
        let Some(e) = self.entities.get(&id) else { return };
        let (pos, v) = (e.pos, e.vel);
        let speed = (((v[0] * v[0] * 0.2_f32 as f64 + v[1] * v[1] + v[2] * v[2] * 0.2_f32 as f64).sqrt() as f32) * 0.2).min(1.0);
        let pitch = 1.0 + (fastrand::f32() - fastrand::f32()) * 0.4;
        self.entity_sound("entity.generic.splash", "splash", pos, speed, pitch);
        self.game_event(GameEvent::Splash, pos, GameCtx::by(id));
    }

    /// A sound from an item or orb (the ambient category).
    pub(super) fn entity_sound(&mut self, java: &'static str, bedrock: &'static str, pos: [f64; 3], volume: f32, pitch: f32) {
        self.broadcast(Event::MobSound { java, bedrock, pos, volume, pitch, source: 8, entity: "", baby: false, block: 0 });
    }

    /// `Entity.move` at its own speed, then `applyEffectsFromBlocks`; `old` is where it was when
    /// its tick began. What the move ran into, or none if the entity is gone.
    pub(super) fn light_move(&mut self, id: i32, old: [f64; 3], room: &mut Room) -> Option<Hit> {
        let e = self.entities.get_mut(&id)?;
        let vel = e.vel;
        let (made, hit) = e.do_move(&room.v, room.solids, vel, room.boxes, false);
        e.record_moves(old, made);
        self.item_bounced(id, hit.bounced);
        self.light_block_effects(id, &room.v);
        self.entities.contains_key(&id).then_some(hit)
    }

    /// A light entity moved from outside: by an opening shulker box.
    pub(super) fn nudge_light(&mut self, id: i32, d: [f64; 3]) {
        self.with_room(id, d, |s, room| s.light_pushed(id, d, room, false));
    }

    /// The same by a piston, and what the blocks on the way do. (None: it does not go further.)
    pub(super) fn push_light(&mut self, id: i32, d: Option<[f64; 3]>) {
        self.with_room(id, d.unwrap_or_default(), |s, room| {
            let Some(from) = s.entities.get(&id).map(|e| e.pos) else { return };
            if let Some(d) = d {
                s.light_pushed(id, d, room, true);
            }
            let Some(e) = s.entities.get_mut(&id) else { return };
            let own = std::mem::replace(&mut e.moves, vec![Move { from, to: e.pos, asked: None }]);
            s.light_block_effects(id, &room.v);
            if let Some(e) = s.entities.get_mut(&id) {
                e.moves = own;
            }
        });
    }

    fn light_pushed(&mut self, id: i32, d: [f64; 3], room: &mut Room, piston: bool) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        let (_, hit) = e.do_move(&room.v, room.solids, d, room.boxes, piston);
        e.sent_pos = [f64::INFINITY; 3]; // told at the next correction
        self.item_bounced(id, hit.bounced);
    }

    /// What a bounce off a block does besides the bounce (`bounceOn`, `GameEvent.BOUNCE`).
    fn item_bounced(&mut self, id: i32, bounced: Option<(u16, [i32; 3])>) {
        let Some((state, p)) = bounced else { return };
        if registry().block_of(state).name == "shelf_mushroom" {
            let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
            self.broadcast(Event::MobSound {
                java: "block.shelf_mushroom.bounce",
                bedrock: "",
                pos: at,
                volume: 1.0,
                pitch: 1.0,
                source: 4,
                entity: "",
                baby: false,
                block: 0,
            });
        }
        if let Some(pos) = self.entities.get(&id).map(|e| e.pos) {
            self.game_event(GameEvent::Bounce, pos, GameCtx::by(id));
        }
    }

    /// `Entity.applyEffectsFromBlocks` for a light entity along its recorded moves: what
    /// it stands on (`stepOn`), then what it is inside: bubble columns, cobwebs, powder
    /// snow and honey change how it moves at once; cactus hurts at once; fire and lava set
    /// it alight and hurt it, water and rain put it out (sim/entity_fire.rs). Last its fall:
    /// a resting item feels the last bit of it up to three times, as in vanilla.
    fn light_block_effects(&mut self, id: i32, v: &Live) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        if e.no_physics {
            return;
        }
        let ep = e.on_pos(v, 0.2);
        let es = state_at(v, ep);
        let step = if e.on_ground { mblocks::special(es) } else { Special::None };
        let ore = e.on_ground && super::redstone_ore::is_redstone_ore(es);
        if step == Special::Slime {
            // SlimeBlock.stepOn: nothing that moves slowly up or down slides on.
            let ay = e.vel[1].abs();
            if ay < 0.1 {
                let f = 0.4 + ay * 0.2;
                e.vel[0] *= f;
                e.vel[2] *= f;
            }
        }
        let (size, before, was_on_fire) = (e.size(), e.fire, e.fire > 0 && !super::entity_fire::fire_immune(e));
        let (segs, n) = segments(&e.moves);
        let dy: f64 = e.moves.iter().map(|m| m.to[1] - m.from[1]).sum();
        if step == Special::Sculk {
            self.sculk_step_on(ep, es, id);
        }
        // RedStoneOreBlock.stepOn.
        if ore {
            self.redstone_ore_interact(ep);
        }
        let mut t = Touched::default();
        let mut visited: Vec<P> = Vec::new();
        for &(from, to) in &segs[..n] {
            let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
            let at_from = Aabb::at(from, size, size);
            let at_to = deflate(&Aabb::at(to, size, size), INSIDE_EPS);
            let moved_far = len2(d) > 0.9999900000002526f64 * 0.9999900000002526;
            let straight = d.iter().filter(|&&c| c != 0.0).count() <= 1;
            for run in Cells::on_way(&at_to, d) {
                for [x, y, z] in run {
                    let s = v.block(x, y, z);
                    if registry().info(s).has(flag::AIR) {
                        continue;
                    }
                    let cell = Aabb { min: [x as f64, y as f64, z as f64], max: [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0] };
                    if !straight && !swept_hits(&deflate(&at_from, INSIDE_EPS), d, &cell) && !cell.intersects(&at_to) {
                        continue;
                    }
                    let sp = mblocks::special(s);
                    let in_block = match motion::inside_shape_for(s, sp, self.entities.get(&id).map_or(0.0, |e| e.fall)) {
                        None => true,
                        Some(c) => {
                            let o = Aabb { min: [x as f64 + c[0], y as f64 + c[1], z as f64 + c[2]], max: [x as f64 + c[3], y as f64 + c[4], z as f64 + c[5]] };
                            swept_hits(&at_from, d, &o)
                        }
                    };
                    let f = mfluid::of(s);
                    let in_fluid = !f.is_empty() && {
                        let top = y as f64 + motion::fluid_height(v, f, x, y, z) as f64;
                        swept_hits(&at_from, d, &Aabb { min: cell.min, max: [cell.max[0], top, cell.max[2]] })
                    };
                    if !(in_block || in_fluid) || visited.contains(&[x, y, z]) {
                        continue;
                    }
                    visited.push([x, y, z]);
                    if in_block {
                        let precise = moved_far || at_to.intersects(&cell);
                        if !self.light_inside(id, v, [x, y, z], s, sp, precise, &mut t) {
                            return;
                        }
                        // `onInsideBlock`: ladders, vines, cobwebs and berry bushes break
                        // the fall of what passes through them.
                        if (mblocks::climbable(s) || matches!(sp, Special::SweetBerryBush | Special::Cobweb))
                            && motion::segment_hits(from, to, &cell)
                            && let Some(e) = self.entities.get_mut(&id)
                        {
                            e.fall = 0.0;
                        }
                    }
                    if in_fluid {
                        if f.is_lava() {
                            t.lava = true;
                            t.lava_hurts += 1;
                        } else {
                            t.extinguish = true;
                            if let Some(e) = self.entities.get_mut(&id) {
                                e.wet.1 = true;
                            }
                        }
                    }
                }
            }
        }
        self.apply_touched(id, t, before, was_on_fire);
        self.light_fell(id, es, dy);
    }

    /// `Entity.updateFallDistanceAndCheckFallDamage` for a light entity that went `dy` up or
    /// down, over (or onto) the block `on`.
    fn light_fell(&mut self, id: i32, on: u16, dy: f64) {
        let Some(e) = self.entities.get_mut(&id) else { return };
        if dy < 0.0 {
            e.fall -= dy;
        }
        if e.fall == 0.0 {
            return;
        }
        e.fall *= e.wet.fall_multiplier();
        if !e.on_ground {
            return;
        }
        let fell = std::mem::take(&mut e.fall);
        if fell <= 0.0 {
            return;
        }
        let (pos, support, thing) = (e.pos, e.support, matches!(e.body, Body::Item { .. } | Body::Xp { .. }));
        // `HoneyBlock.fallOn`.
        if mblocks::special(on) == Special::Honey {
            let source = if thing { 8 } else { 6 };
            self.broadcast(Event::MobSound {
                java: "block.honey_block.slide",
                bedrock: "",
                pos,
                volume: 1.0,
                pitch: 1.0,
                source,
                entity: "",
                baby: false,
                block: 0,
            });
            self.broadcast(Event::HoneyDrops { id });
        }
        if let Some((distance, modifier, kind)) = motion::fall_on(on, fell, false) {
            self.light_fall_harm(id, distance, modifier, kind);
        }
        let on = support.map_or(on, |p| self.bs(p));
        self.game_event(GameEvent::HitGround, pos, GameCtx::by_block(Some(id), on));
    }

    /// `causeFallDamage`: a falling block hurts what it lands on, and nothing else happens to
    /// these themselves, but the fall is passed on to who sits on them.
    pub(super) fn light_fall_harm(&mut self, id: i32, distance: f64, modifier: f32, kind: crate::game::DamageKind) {
        let Some(e) = self.entities.get(&id) else { return };
        if matches!(e.body, Body::Falling(_)) {
            self.falling_fall_damage(id, distance);
            return;
        }
        let riders = self.passengers_of(id);
        if riders.is_empty() {
            return;
        }
        let (env, scene, world) = (self.mob_env(), self.mob_scene(), self.world.clone());
        let region = view::Region::new(&world);
        self.run_mob_actions(&env, &scene, &region, vec![crate::game::mob::Action::PassengersFall { riders, distance, modifier, kind }]);
    }

    /// One block's `entityInside` for a light entity. False if that destroyed it.
    #[allow(clippy::too_many_arguments)]
    fn light_inside(&mut self, id: i32, v: &Live, p: P, s: u16, sp: Special, precise: bool, t: &mut Touched) -> bool {
        match sp {
            // CactusBlock.entityInside hurts straight away.
            Special::Cactus => {
                self.entity_hurt(id, crate::game::DamageKind::Cactus, 1.0, None);
                return self.entities.contains_key(&id);
            }
            Special::Fire | Special::SoulFire => {
                t.fire = true;
                t.fire_hurts.push(if sp == Special::SoulFire { 2.0 } else { 1.0 });
            }
            Special::LavaCauldron => {
                t.lava = true;
                t.lava_hurts += 1;
            }
            Special::WaterCauldron => {
                t.before_extinguish.push((p, sp));
                t.extinguish = true;
            }
            // WebBlock.entityInside: stuck, for anything.
            Special::Cobweb => {
                if let Some(e) = self.entities.get_mut(&id) {
                    e.stuck = [0.25, 0.05_f32 as f64, 0.25];
                    e.fall = 0.0;
                }
            }
            // PowderSnowBlock.entityInside: what is not living always sinks slowly; a
            // burning item melts it (with mob griefing on) before it goes out.
            Special::PowderSnow => {
                if let Some(e) = self.entities.get_mut(&id) {
                    e.stuck = [0.9_f32 as f64, 1.5, 0.9_f32 as f64];
                    e.fall = 0.0;
                }
                t.before_extinguish.push((p, sp));
                t.extinguish = true;
            }
            Special::Honey => {
                if let Some(e) = self.entities.get_mut(&id)
                    && honey_sliding(e, p)
                {
                    honey_slide(e);
                    e.fall = 0.0;
                }
            }
            Special::BubbleColumn if precise => {
                let above = v.block(p[0], p[1] + 1, p[2]);
                let reg = registry();
                let nothing_above = reg.shapes[reg.info(above).shape as usize].is_empty() && mfluid::of(above).is_empty();
                let down = reg.prop(s, "drag") == Some("true");
                if let Some(e) = self.entities.get_mut(&id) {
                    let y = e.vel[1];
                    e.vel[1] = match (nothing_above, down) {
                        (true, true) => (-0.9f64).max(y - 0.03),
                        (true, false) => 1.8f64.min(y + 0.1),
                        (false, true) => (-0.3f64).max(y - 0.03),
                        (false, false) => 0.7f64.min(y + 0.06),
                    };
                    if !nothing_above {
                        e.fall = 0.0;
                    }
                }
            }
            Special::Hopper => {
                self.hopper_touched(id, p);
                return self.entities.contains_key(&id);
            }
            _ => {
                if let Some(kind) = crate::game::mob::portal::kind_of(sp) {
                    self.simple_in_portal(id, kind, p);
                } else if super::flora::is_big_dripleaf(s) {
                    if let Some(e) = self.entities.get(&id) {
                        self.dripleaf_stood_on(p, e.pos[1], e.on_ground);
                    }
                } else if registry().block_of(s).name == "frogspawn" && self.entities.get(&id).is_some_and(|e| matches!(e.body, Body::Falling(_))) {
                    // `FrogspawnBlock.entityInside`: only falling blocks crush it.
                    self.destroy_block_world(p, false, UPDATE_LIMIT);
                    self.send_block_changes();
                }
            }
        }
        true
    }
}

/// `HoneyBlock.getOldDeltaY`: the fall speed before this tick's gravity and drag.
fn honey_old_dy(dy: f64) -> f64 {
    dy / 0.98_f32 as f64 + 0.08
}

/// `HoneyBlock.isSlidingDown`.
fn honey_sliding(e: &Entity, p: P) -> bool {
    if e.on_ground || e.pos[1] > p[1] as f64 + 0.9375 - 1.0e-7 || honey_old_dy(e.vel[1]) >= -0.08 {
        return false;
    }
    let dx = (p[0] as f64 + 0.5 - e.pos[0]).abs();
    let dz = (p[2] as f64 + 0.5 - e.pos[2]).abs();
    let r = 0.4375 + (e.size() as f32 / 2.0) as f64;
    dx + 1.0e-7 > r || dz + 1.0e-7 > r
}

/// `HoneyBlock.doSlideMovement`.
fn honey_slide(e: &mut Entity) {
    let v = e.vel;
    let old = honey_old_dy(v[1]);
    let new_dy = (-0.05 - 0.08) * 0.98_f32 as f64;
    if old < -0.13 {
        let f = -0.05 / old;
        e.vel = [v[0] * f, new_dy, v[2] * f];
    } else {
        e.vel = [v[0], new_dy, v[2]];
    }
}
