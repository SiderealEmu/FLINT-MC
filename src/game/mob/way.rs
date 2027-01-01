//! `Entity.checkInsideBlocks`: the blocks something meets on its way, in vanilla's order and in
//! its steps, and what they do to it once the way is over (`InsideBlockEffectApplier`). Mobs
//! (`motion::block_effects`), dropped items and their like (sim/item_motion.rs), projectiles
//! (sim/projectile/blocks.rs) and players (sim/player_blocks.rs) all go through here.

use super::blocks::{self, Special};
use super::fluid::{self, Fluid};
use super::motion::{deflate, fluid_height, inside_shape_for, len2, moved};
use super::view::{BlockView, Worth};
use crate::data::blocks::{flag, registry};
use crate::game::physics::{Aabb, Whole};
use rustc_hash::FxHashSet;

type P = [i32; 3];

/// `Entity.Movement`: a move the block effects follow, axis by axis when it carries the
/// movement it was asked to make.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub asked: Option<[f64; 3]>,
}

impl Move {
    /// One that is not taken axis by axis (a teleport, a flight).
    pub fn straight(from: [f64; 3], to: [f64; 3]) -> Move {
        Move { from, to, asked: None }
    }
}

/// `movementThisTick.add`: past a hundred moves the first two become one.
pub fn record(moves: &mut Vec<Move>, m: Move) {
    if moves.len() >= 100 {
        let (a, b) = (moves.remove(0), moves.remove(0));
        moves.insert(0, Move::straight(a.from, b.to));
    }
    add(moves, m);
}

/// (Most have one move in a tick, and each mob keeps the room for its moves.)
fn add(moves: &mut Vec<Move>, m: Move) {
    if moves.capacity() == 0 {
        moves.reserve_exact(1);
    }
    moves.push(m);
}

/// The start of `applyEffectsFromBlocks`: the moves of this tick, and the way from the last of
/// them to where it is now (`old`: where it was before the tick, if it has not moved).
pub fn complete(moves: &mut Vec<Move>, old: [f64; 3], pos: [f64; 3]) {
    match moves.last() {
        None => add(moves, Move::straight(old, pos)),
        Some(l) => {
            let to = l.to;
            if len2(sub(pos, to)) > 9.9999994e-11_f32 as f64 {
                moves.push(Move::straight(to, pos));
            }
        }
    }
}

/// The deflation of the box that looks for blocks.
const EPS: f64 = 1.0e-5_f32 as f64;
/// How many steps of one move are looked at.
const MAX_STEPS: i32 = 16;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn floor3(p: [f64; 3]) -> P {
    p.map(|c| c.below())
}
fn cell(p: P) -> Aabb {
    let min = p.map(|c| c as f64);
    Aabb { min, max: min.map(|c| c + 1.0) }
}

/// A block met on the way.
#[derive(Clone, Copy)]
pub struct Met {
    pub pos: P,
    pub state: u16,
    pub special: Special,
    /// It is in the block itself (`BlockState.entityInside`)...
    pub block: bool,
    /// ... and this is the fluid in it that it touches (`FluidState.entityInside`).
    pub fluid: Option<Fluid>,
    /// It is still in it at the end of the move, or came far (`isPrecise`).
    pub precise: bool,
    /// Its feet went through one of the blocks that break a fall (`onInsideBlock`).
    pub breaks_fall: bool,
    pub step: i32,
}

/// Who is on the way.
pub trait Walker {
    fn alive(&self) -> bool;
    /// How far it has fallen: powder snow gives way only so far.
    fn fallen(&self) -> f64;
    fn meet(&mut self, met: &Met);
    /// Whether a block may do anything to it, or it to the block. (Then nothing comes of `meet`.)
    fn minds(&self, state: u16) -> bool {
        !is_air(state)
    }
    /// Whether an operator's client shows the blocks it goes through (sim/debug_views.rs)...
    fn shown(&self) -> bool {
        false
    }
    /// ...and then every one of them, also air.
    fn pass(&mut self, _p: P, _how: Passed) {}
}

/// `DebugEntityBlockIntersection`: what somebody met of a block on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Passed {
    Block,
    Fluid,
    Air,
}

/// Places that were looked at: hardly ever more than a few, but a ghast sixteen times its size takes
/// 260,000, so more than a few are found by their hash.
#[derive(Default)]
struct Places {
    few: smallvec::SmallVec<[P; 6]>,
    many: FxHashSet<P>,
}

/// How many places are looked through one by one.
const FEW: usize = 32;

impl Places {
    /// Whether `p` was not among them. It is from now on.
    fn add(&mut self, p: P) -> bool {
        if self.few.len() < FEW {
            let new = !self.few.contains(&p);
            if new {
                self.few.push(p);
            }
            return new;
        }
        if self.many.is_empty() {
            self.many.extend(self.few.iter().copied());
        }
        self.many.insert(p)
    }
}

/// `checkInsideBlocks(movements)` for something `size` wide and high.
pub fn walk<V: BlockView + ?Sized>(v: &V, moves: &[Move], size: [f64; 2], who: &mut impl Walker) {
    let shown = who.shown();
    // Most of the time there is nothing on the way but air, grass or rails.
    if !shown && moves.iter().all(|m| none_there(v, m, size, |s| who.minds(s))) {
        return;
    }
    let mut seen = Places::default();
    for m in moves {
        if !shown && none_there(v, m, size, |s| !is_air(s)) {
            continue;
        }
        let mut left = MAX_STEPS;
        let d = sub(m.to, m.from);
        match m.asked {
            Some(a) if len2(d) > 0.0 => {
                let mut p = m.from;
                for axis in step_order(a) {
                    if d[axis] != 0.0 {
                        let mut to = p;
                        to[axis] += d[axis];
                        left -= check(v, p, to, size, who, &mut seen, left);
                        p = to;
                    }
                }
            }
            _ => left -= check(v, m.from, m.to, size, who, &mut seen, MAX_STEPS),
        }
        if left <= 0 {
            check(v, m.to, m.to, size, who, &mut seen, 1);
        }
    }
}

fn is_air(state: u16) -> bool {
    registry().info(state).has(flag::AIR)
}

/// The blocks around the way of something `size` wide and high, the first and the last.
pub fn around(m: &Move, size: [f64; 2]) -> (P, P) {
    let (a, b) = (Aabb::at(m.from, size[0], size[1]), Aabb::at(m.to, size[0], size[1]));
    (std::array::from_fn(|i| a.min[i].min(b.min[i]).below()), std::array::from_fn(|i| a.max[i].max(b.max[i]).below()))
}

/// Whether there is no block around the way that `counts`. (Not looked at for the big and the fast,
/// who go past more than they meet.)
fn none_there<V: BlockView + ?Sized>(v: &V, m: &Move, size: [f64; 2], counts: impl Fn(u16) -> bool) -> bool {
    let (lo, hi) = around(m, size);
    let n: i64 = (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product();
    n <= 24 && (lo[1]..=hi[1]).all(|y| (lo[2]..=hi[2]).all(|z| (lo[0]..=hi[0]).all(|x| !counts(v.block(x, y, z)))))
}

/// `Direction.axisStepOrder`.
fn step_order(d: [f64; 3]) -> [usize; 3] {
    if d[0].abs() < d[2].abs() { [1, 2, 0] } else { [1, 0, 2] }
}

/// The inner `checkInsideBlocks`: one straight line. How many steps it took.
fn check<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3], size: [f64; 2], who: &mut impl Walker, seen: &mut Places, max: i32) -> i32 {
    let at_to = deflate(&Aabb::at(to, size[0], size[1]), EPS);
    let at_from = Aabb::at(from, size[0], size[1]);
    let d = sub(to, from);
    let far = len2(d) > 0.9999900000002526 * 0.9999900000002526;
    let mut steps = 0;
    let (mut dead, shown) = (false, who.shown());
    // (Of a longer way it matters how many steps it took.)
    let worth = if shown || far { None } else { worth(v, &at_to, d, |s| who.minds(s)) };
    cells(&at_to, d, worth.as_ref(), &mut |p, step| {
        if dead || !who.alive() {
            dead = true;
            return false;
        }
        if step >= max {
            return false;
        }
        steps = step;
        let s = v.block(p[0], p[1], p[2]);
        if registry().info(s).has(flag::AIR) {
            if shown {
                who.pass(p, Passed::Air);
            }
            return true;
        }
        let special = blocks::special(s);
        let whole = cell(p);
        let shape = part_that_counts(s, special, who.fallen(), &whole);
        let block = shape.as_ref().is_none_or(|o| comes_through(&at_from, d, o)) || matches!(special, Special::WaterCauldron | Special::LavaCauldron) && walls(s, &whole).any(|o| comes_through(&at_from, d, &o));
        let f = fluid::of(s);
        let in_fluid = comes_through_fluid(v, f, p, &at_from, d);
        if !(block || in_fluid) || !seen.add(p) {
            return true;
        }
        let met = Met {
            pos: p,
            state: s,
            special,
            block,
            fluid: in_fluid.then_some(f),
            precise: far || at_to.intersects(&whole),
            breaks_fall: block && blocks::breaks_fall(s) && passes(from, to, shape.as_ref().unwrap_or(&whole)),
            step,
        };
        who.meet(&met);
        if shown {
            who.pass(p, if in_fluid { Passed::Fluid } else { Passed::Block });
        }
        true
    });
    steps + 1
}

/// Where there is something that `counts` for a box that has gone `d` and is now at `to`, if it is vast.
fn worth<V: BlockView + ?Sized>(v: &V, to: &Aabb, d: [f64; 3], counts: impl Fn(u16) -> bool) -> Option<Worth> {
    let start = moved(to, d.map(|c| -c));
    Worth::of(v, std::array::from_fn(|a| to.min[a].min(start.min[a]).below()), std::array::from_fn(|a| to.max[a].max(start.max[a]).below()), &counts)
}

/// `getEntityInsideCollisionShape` of the block that fills the cell `whole`, if it is not all
/// of it.
fn part_that_counts(state: u16, special: Special, fallen: f64, whole: &Aabb) -> Option<Aabb> {
    inside_shape_for(state, special, fallen).map(|b| {
        let o = whole.min;
        Aabb { min: [o[0] + b[0], o[1] + b[1], o[2] + b[2]], max: [o[0] + b[3], o[1] + b[4], o[2] + b[5]] }
    })
}

/// The boxes of the block itself in the cell `whole`: an arrow that sticks in a cauldron's side is in it as well
/// (`LayeredCauldronBlock.FILLED_SHAPES`).
fn walls(state: u16, whole: &Aabb) -> impl Iterator<Item = Aabb> {
    let (r, o) = (registry(), whole.min);
    r.shapes[r.info(state).shape as usize].iter().map(move |b| Aabb { min: std::array::from_fn(|a| o[a] + b[a] as f64), max: std::array::from_fn(|a| o[a] + b[a + 3] as f64) })
}

/// `Entity.collidedWithFluid`: a box that goes `d` from `bb` touches the fluid at `p`.
fn comes_through_fluid<V: BlockView + ?Sized>(v: &V, f: Fluid, p: P, bb: &Aabb, d: [f64; 3]) -> bool {
    !f.is_empty() && {
        let mut o = cell(p);
        o.max[1] = o.min[1] + fluid_height(v, f, p[0], p[1], p[2]) as f64;
        comes_through(bb, d, &o)
    }
}

/// What a player on the way down met (`ServerPlayer.fallDamageResettingHack`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caught {
    /// Its feet went through a block that breaks a fall, or it touched a portal that does.
    pub fall: bool,
    /// It touched water.
    pub water: bool,
}

/// What catches somebody `size` wide and high whose client took it from `from` down to `to`.
/// `portal`: the ones that end a fall.
pub fn caught<V: BlockView + ?Sized>(v: &V, from: [f64; 3], to: [f64; 3], size: [f64; 2], portal: impl Fn(Special) -> bool) -> Caught {
    let mut met = Caught::default();
    if none_there(v, &Move::straight(from, to), size, |s| !is_air(s)) {
        return met;
    }
    let (at_from, d) = (Aabb::at(from, size[0], size[1]), sub(to, from));
    cells(&Aabb::at(to, size[0], size[1]), d, None, &mut |p, _| {
        let s = v.block(p[0], p[1], p[2]);
        if registry().info(s).has(flag::AIR) {
            return true;
        }
        let (special, whole) = (blocks::special(s), cell(p));
        met.fall |= portal(special) || blocks::breaks_fall(s) && passes(from, to, &part_that_counts(s, special, 0.0, &whole).unwrap_or(whole));
        let f = fluid::of(s);
        met.water |= f.is_water() && comes_through_fluid(v, f, p, &at_from, d);
        true
    });
    met
}

/// `AABB.collidedAlongVector`: a box that goes `d` from `bb` touches `o`.
pub fn comes_through(bb: &Aabb, d: [f64; 3], o: &Aabb) -> bool {
    // A hair less than half its size: what only touches is not met.
    let half: [f64; 3] = std::array::from_fn(|a| (bb.max[a] - bb.min[a]) * 0.5 - 1.0e-7);
    let grown = o.inflate(half[0], half[1], half[2]);
    let from: [f64; 3] = std::array::from_fn(|a| bb.min[a] + (bb.max[a] - bb.min[a]) * 0.5);
    let to: [f64; 3] = std::array::from_fn(|a| from[a] + d[a]);
    holds(&grown, to) || holds(&grown, from) || clip(&grown, from, to).is_some()
}

/// `VoxelShape.clip(from, to) != null` for one box: something that does not move goes through
/// nothing.
fn passes(from: [f64; 3], to: [f64; 3], o: &Aabb) -> bool {
    let d = sub(to, from);
    len2(d) >= 1.0e-7 && (holds(o, std::array::from_fn(|a| from[a] + d[a] * 0.001)) || clip(o, from, to).is_some())
}

/// `AABB.contains`.
fn holds(b: &Aabb, p: [f64; 3]) -> bool {
    (0..3).all(|a| p[a] >= b.min[a] && p[a] < b.max[a])
}

/// `AABB.clip`: how far along the line from `from` to `to` it enters the box.
fn clip(b: &Aabb, from: [f64; 3], to: [f64; 3]) -> Option<f64> {
    let d = sub(to, from);
    let mut at = 1.0;
    let mut hit = false;
    for a in 0..3 {
        if d[a].abs() <= 1.0e-7 {
            continue;
        }
        let s = (if d[a] > 0.0 { b.min[a] } else { b.max[a] } - from[a]) / d[a];
        let on = |o: usize| {
            let c = from[o] + s * d[o];
            b.min[o] - 1.0e-7 < c && c < b.max[o] + 1.0e-7
        };
        if 0.0 < s && s < at && on((a + 1) % 3) && on((a + 2) % 3) {
            at = s;
            hit = true;
        }
    }
    hit.then_some(at)
}

/// `BlockGetter.forEachBlockIntersectedBetween`: calls `f` with the blocks a box that has gone
/// `d` and is now at `to` has met, and the step of the way each belongs to, until it says no. What is
/// not `worth` it is left out of the blocks where it began and those where it is.
fn cells(to: &Aabb, d: [f64; 3], worth: Option<&Worth>, f: &mut impl FnMut(P, i32) -> bool) {
    let (lo, hi) = (floor3(to.min), floor3(to.max));
    if len2(d) < (1.0e-5_f32 * 1.0e-5_f32) as f64 {
        // `BlockPos.betweenClosed`.
        block_run(lo, hi, [1.0; 3], [2, 1, 0], worth, &mut |p| f(p, 0));
        return;
    }
    let start = moved(to, d.map(|c| -c));
    let (lo0, hi0) = (floor3(start.min), floor3(start.max));
    let order = step_order(d);
    if !block_run(lo0, hi0, d, order, worth, &mut |p| f(p, 0)) || (lo, hi) == (lo0, hi0) {
        return;
    }
    let mut new = Places::default();
    let mut visit = |p: P, step: i32| {
        if (0..3).all(|a| lo0[a] <= p[a] && p[a] <= hi0[a]) || !new.add(p) {
            return true;
        }
        f(p, step)
    };
    let Some(steps) = along(to, d, order, &mut visit) else { return };
    block_run(lo, hi, d, order, worth, &mut |p| visit(p, steps + 1));
}

/// `BlockPos.betweenCornersInDirection`: every block between two corners, beginning where the
/// way `d` begins; the last axis of `order` runs fastest. Whether `f` wanted them all.
fn block_run(lo: P, hi: P, d: [f64; 3], order: [usize; 3], worth: Option<&Worth>, f: &mut impl FnMut(P) -> bool) -> bool {
    let at = |a: usize, i: i32| if d[a] >= 0.0 { lo[a] + i } else { hi[a] - i };
    let mut p = [0; 3];
    let [a, b, c] = order;
    for i in 0..=hi[a] - lo[a] {
        p[a] = at(a, i);
        for j in 0..=hi[b] - lo[b] {
            p[b] = at(b, j);
            let mut k = 0;
            while k <= hi[c] - lo[c] {
                p[c] = at(c, k);
                let idle = worth.map_or(0, |w| w.idle(p, c, d[c] >= 0.0));
                if idle == 0 && !f(p) {
                    return false;
                }
                k += idle.max(1);
            }
        }
    }
    true
}

/// `BlockGetter.addCollisionsAlongTravel`: follows one corner of the box from block to block.
/// How many steps that took (none: `f` had enough).
fn along(to: &Aabb, d: [f64; 3], order: [usize; 3], f: &mut impl FnMut(P, i32) -> bool) -> Option<i32> {
    let size: [f64; 3] = std::array::from_fn(|a| to.max[a] - to.min[a]);
    let corner = furthest_corner(d);
    let to_corner: [f64; 3] = std::array::from_fn(|a| to.min[a] + (to.max[a] - to.min[a]) * 0.5 + size[a] * 0.5 * corner[a]);
    let from = sub(to_corner, d);
    let mut at = floor3(from);
    let sign: [i32; 3] = d.map(|c| if c > 0.0 { 1 } else { -((c < 0.0) as i32) });
    let delta: [f64; 3] = std::array::from_fn(|a| if sign[a] == 0 { f64::MAX } else { sign[a] as f64 / d[a] });
    let mut t: [f64; 3] = std::array::from_fn(|a| {
        let part = from[a] - from[a].floor();
        delta[a] * if sign[a] > 0 { 1.0 - part } else { part }
    });
    let mut steps = 0;
    // (`f` has enough after a few. Of a way so long that a double can't tell its blocks apart it
    // would never hear.)
    for _ in 0..1024 {
        if t.iter().all(|&t| t > 1.0) {
            break;
        }
        let a = if t[0] < t[1] {
            if t[0] < t[2] { 0 } else { 2 }
        } else if t[1] < t[2] {
            1
        } else {
            2
        };
        at[a] += sign[a];
        t[a] += delta[a];
        let Some(s) = clip(&cell(at), from, to_corner) else { continue };
        steps += 1;
        let hit: [f64; 3] = std::array::from_fn(|a| (from[a] + s * d_of(from, to_corner, a)).clamp(at[a] as f64 + EPS, at[a] as f64 + 1.0 - EPS));
        let other: P = std::array::from_fn(|a| (hit[a] - size[a] * corner[a]).below());
        let (lo, hi) = (std::array::from_fn(|a| at[a].min(other[a])), std::array::from_fn(|a| at[a].max(other[a])));
        if !block_run(lo, hi, d, order, None, &mut |p| f(p, steps)) {
            return None;
        }
    }
    Some(steps)
}

fn d_of(from: [f64; 3], to: [f64; 3], a: usize) -> f64 {
    to[a] - from[a]
}

/// `BlockGetter.getFurthestCorner`, signs and all.
fn furthest_corner(d: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = d.map(f64::abs);
    let [sx, sy, sz] = d.map(|c| if c >= 0.0 { 1.0 } else { -1.0 });
    if x <= y && x <= z {
        [-sx, -sz, sy]
    } else if y <= z {
        [sz, -sy, -sx]
    } else {
        [-sy, sx, -sz]
    }
}

/// `InsideBlockEffectType`, in the order they are applied within a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Freeze,
    ClearFreeze,
    FireIgnite,
    LavaIgnite,
    Extinguish,
}

/// What the blocks on the way do once it is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Is(Kind),
    /// `inFire` damage, after catching fire.
    Burn(f32),
    /// `Entity.lavaHurt`.
    LavaHurt,
    /// Whoever burns melts powder snow (when griefing is on).
    MeltPowderSnow(P),
    /// Whoever burns and is put out by a water cauldron takes a level of its water.
    LowerCauldron(P),
}

/// `InsideBlockEffectApplier.StepBasedCollector`: within a step each effect counts once and
/// they come in the order of their kinds; the steps follow each other.
#[derive(Default)]
pub struct Effects {
    step: Option<i32>,
    now: [bool; 5],
    before: Vec<(Kind, Deed)>,
    after: Vec<(Kind, Deed)>,
    all: smallvec::SmallVec<[Deed; 4]>,
}

impl Effects {
    /// What a block or fluid does besides what it does at once.
    pub fn meet_block(&mut self, met: &Met) {
        self.advance(met.step);
        match met.special {
            Special::Fire | Special::SoulFire => {
                self.apply(Kind::ClearFreeze);
                self.apply(Kind::FireIgnite);
                self.after.push((Kind::FireIgnite, Deed::Burn(if met.special == Special::SoulFire { 2.0 } else { 1.0 })));
            }
            Special::LavaCauldron => self.lava(),
            Special::WaterCauldron => {
                self.before.push((Kind::Extinguish, Deed::LowerCauldron(met.pos)));
                self.apply(Kind::Extinguish);
            }
            Special::PowderSnow => {
                self.before.push((Kind::Extinguish, Deed::MeltPowderSnow(met.pos)));
                self.apply(Kind::Freeze);
                self.apply(Kind::Extinguish);
            }
            _ => {}
        }
    }

    pub fn meet_fluid(&mut self, met: &Met, f: Fluid) {
        self.advance(met.step);
        if f.is_water() { self.apply(Kind::Extinguish) } else { self.lava() }
    }

    fn lava(&mut self) {
        self.apply(Kind::ClearFreeze);
        self.apply(Kind::LavaIgnite);
        self.after.push((Kind::LavaIgnite, Deed::LavaHurt));
    }

    fn apply(&mut self, k: Kind) {
        self.now[k as usize] = true;
    }

    fn advance(&mut self, step: i32) {
        if self.step != Some(step) {
            self.step = Some(step);
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.now == [false; 5] {
            return;
        }
        for k in [Kind::Freeze, Kind::ClearFreeze, Kind::FireIgnite, Kind::LavaIgnite, Kind::Extinguish] {
            self.all.extend(self.before.iter().filter(|b| b.0 == k).map(|b| b.1));
            if std::mem::take(&mut self.now[k as usize]) {
                self.all.push(Deed::Is(k));
            }
            self.all.extend(self.after.iter().filter(|b| b.0 == k).map(|b| b.1));
        }
        self.before.clear();
        self.after.clear();
    }

    /// `applyAndClear`: all of it, for whoever is still alive at each.
    pub fn take(mut self) -> smallvec::SmallVec<[Deed; 4]> {
        self.flush();
        self.all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing but one kind of block.
    struct Solid(u16);

    impl BlockView for Solid {
        fn block(&self, _x: i32, _y: i32, _z: i32) -> u16 {
            self.0
        }
        fn loaded(&self, _x: i32, _z: i32) -> bool {
            true
        }
        fn light(&self, _x: i32, _y: i32, _z: i32) -> (u8, u8) {
            (0, 0)
        }
        fn height(&self, _kind: usize, _x: i32, _z: i32) -> i32 {
            320
        }
    }

    #[derive(Default)]
    struct Counts {
        met: Vec<P>,
    }

    impl Walker for Counts {
        fn alive(&self) -> bool {
            true
        }
        fn fallen(&self) -> f64 {
            0.0
        }
        fn meet(&mut self, met: &Met) {
            self.met.push(met.pos);
        }
    }

    /// Each block is met once, however many there are. (A ghast of scale 16 stuck in netherrack
    /// held up the server for ten seconds a tick when each was looked for among all the others.)
    #[test]
    fn a_giant_in_the_middle_of_blocks() {
        let v = Solid(registry().block("netherrack").unwrap().default);
        for wide in [0.6, 3.0, 64.0] {
            let (a, b, c) = ([0.5, 10.25, 0.5], [2.75, 10.25, 1.25], [2.75, 8.5, 1.25]);
            let moves = [Move { from: a, to: b, asked: Some([2.25, 0.0, 0.75]) }, Move::straight(b, c)];
            let mut who = Counts::default();
            walk(&v, &moves, [wide, wide], &mut who);
            let met: FxHashSet<P> = who.met.iter().copied().collect();
            assert_eq!(met.len(), who.met.len(), "{wide}: some were met twice");
            // All that lie in the box where each move ends were met.
            for at in [b, c] {
                let box_ = deflate(&Aabb::at(at, wide, wide), 0.01);
                let (lo, hi) = (floor3(box_.min), floor3(box_.max));
                block_run(lo, hi, [1.0; 3], [2, 1, 0], None, &mut |p| {
                    assert!(met.contains(&p), "{wide}: {p:?} was missed");
                    true
                });
            }
        }
    }
}
