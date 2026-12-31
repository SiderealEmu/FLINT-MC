//! Water and lava: a port of vanilla 26.x `FlowingFluid`, `WaterFluid`, `LavaFluid`,
//! `LiquidBlock` and the `LiquidBlockContainer` blocks (waterlogging, kelp, seagrass).
//!
//! Fluids live in block states (`game::fluid`). A fluid changes only in its scheduled fluid
//! tick: a flowing block recomputes itself from its neighbours (`get_new_liquid`), then every
//! fluid spreads down, or sideways towards the nearest drop within the slope distance.
//! Spreading into a block that cannot hold a fluid is blocked by the faces of collision
//! shapes (`can_pass_through_wall`, vanilla `Shapes.mergedFaceOccludes`). Lava meeting water
//! hardens into obsidian, cobblestone, stone or basalt; water next to blue ice freezes into
//! brittle ice.
//!
//! The liquids of plugins flow by the same rules, with a pace and a reach of their own
//! (`fluid::Own`), and turn into what their plugin says next to other fluids.

use super::update::*;
use super::*;
use crate::data::reloaded::{BlockTag, FluidTag, Reloaded};
use crate::data::behavior::{self, LAVA, WATER};
use crate::data::blocks::registry;
use crate::game::collide::covers_unit_square;
use crate::game::fluid::{self, FluidState};
use std::cell::RefCell;
use std::collections::HashMap;

/// Blocks the fluid code checks by identity.
struct Names {
    soul_soil: u16,
    blue_ice: u16,
    kelp: u16,
    kelp_plant: u16,
    seagrass: u16,
    tall_seagrass: u16,
    barrier: u16,
    dried_ghast: u16,
    bubble_column: u16,
    obsidian: u16,
    cobblestone: u16,
    stone: u16,
    basalt: u16,
    brittle_ice: u16,
    /// Per block index: in `#washed_away_by_fluids` (air, water, lava, torches, flowers...).
    washed: Vec<bool>,
}

/// Whoever looks for the nearest drop may go through a block without a shape, or fall into one from
/// above; or the block has a shape that lets it through on some sides.
const OPEN: u8 = 1;
const DROP: u8 = 2;
const ODD: u8 = 4;

fn cell_of(kind: u8, state: u16) -> u8 {
    const AIR: u16 = crate::data::generated::AIR;
    let f = fluid::of(state);
    let flows = FluidState::flowing(kind, 8);
    let holds = can_hold_fluid(state, flows);
    let way = |d| can_pass_through_wall(d, AIR, state);
    let through = match holds && !(f.kind == kind && f.source) {
        true if behavior::empty_shape(state) => OPEN,
        true if HORIZONTAL.into_iter().any(way) => ODD,
        _ => 0,
    };
    through | if way(DOWN) && (f.kind == kind || holds) { DROP } else { 0 }
}

#[inline]
fn cell(kind: u8, state: u16) -> u8 {
    static CELLS: Reloaded<[Vec<u8>; 2]> = Reloaded::new();
    let of = |kind| (0..registry().state_count()).map(|s| cell_of(kind, s as u16)).collect();
    match kind {
        WATER => CELLS.get_or_init(|| [of(WATER), of(LAVA)])[0][state as usize],
        LAVA => CELLS.get_or_init(|| [of(WATER), of(LAVA)])[1][state as usize],
        _ => cell_of(kind, state),
    }
}

fn names() -> &'static Names {
    static N: Reloaded<Names> = Reloaded::new();
    N.get_or_init(|| {
        let r = registry();
        let idx = |n: &str| r.block_index(r.block(n).unwrap_or_else(|| panic!("no block {n}")).default);
        let def = |n: &str| r.block(n).unwrap_or_else(|| panic!("no block {n}")).default;
        let tag = crate::data::items::tags().block("washed_away_by_fluids");
        let washed = (0..r.blocks.len()).map(|i| tag.is_some_and(|t| t.contains(i as u16))).collect();
        Names {
            soul_soil: idx("soul_soil"),
            blue_ice: idx("blue_ice"),
            kelp: idx("kelp"),
            kelp_plant: idx("kelp_plant"),
            seagrass: idx("seagrass"),
            tall_seagrass: idx("tall_seagrass"),
            barrier: idx("barrier"),
            dried_ghast: idx("dried_ghast"),
            bubble_column: idx("bubble_column"),
            obsidian: def("obsidian"),
            cobblestone: def("cobblestone"),
            stone: def("stone"),
            basalt: def("basalt"),
            brittle_ice: def("brittle_ice"),
            washed,
        }
    })
}

/// Vanilla `canHoldAnyFluid`: liquid containers and `#washed_away_by_fluids`.
#[inline]
fn can_hold_any_fluid(state: u16) -> bool {
    let b = kind::block(state);
    behavior::liquid_container(b) || names().washed.get(b as usize).copied().unwrap_or(false)
}

/// Vanilla `LiquidBlockContainer.canPlaceLiquid` (`creative`: placed by a creative player).
pub(super) fn can_place_liquid(state: u16, f: FluidState, creative: bool) -> bool {
    let n = names();
    let b = kind::block(state);
    if b == n.kelp || b == n.kelp_plant || b == n.seagrass || b == n.tall_seagrass {
        return false;
    }
    if b == n.barrier && !creative {
        return false;
    }
    if registry().prop(state, "type") == Some("double") {
        return false; // a double slab
    }
    f.kind == WATER && f.source
}

/// Vanilla `canHoldSpecificFluid`.
#[inline]
fn can_hold_specific(state: u16, f: FluidState) -> bool {
    !behavior::liquid_container(kind::block(state)) || can_place_liquid(state, f, false)
}

#[inline]
fn can_hold_fluid(state: u16, f: FluidState) -> bool {
    can_hold_any_fluid(state) && can_hold_specific(state, f)
}

/// Vanilla `canPassThroughWall`: false when the two blocks' collision shapes together cover
/// the face between them.
pub(super) fn can_pass_through_wall(dir: u8, src: u16, tgt: u16) -> bool {
    if behavior::full_block_shape(tgt) || behavior::full_block_shape(src) {
        return false;
    }
    if behavior::empty_shape(src) && behavior::empty_shape(tgt) {
        return true;
    }
    thread_local! {
        static CACHE: RefCell<HashMap<(u16, u16, u8), bool>> = RefCell::new(HashMap::new());
    }
    CACHE.with(|c| {
        if let Some(&v) = c.borrow().get(&(src, tgt, dir)) {
            return v;
        }
        let v = !merged_face_occludes(src, tgt, dir);
        let mut c = c.borrow_mut();
        if c.len() >= 8192 {
            c.clear();
        }
        c.insert((src, tgt, dir), v);
        v
    })
}

/// Vanilla `Shapes.mergedFaceOccludes(shape, occluder, direction)` on collision boxes: the
/// boxes of the block on the negative side that reach its positive face, together with the
/// boxes of the other block that reach its negative face, cover the whole face.
fn merged_face_occludes(src: u16, tgt: u16, dir: u8) -> bool {
    const EPS: f32 = 1e-5;
    let r = registry();
    let boxes = |s: u16| &r.shapes[r.info(s).shape as usize];
    // Box coordinates are x, y, z.
    let a = match dir {
        DOWN | UP => 1,
        NORTH | SOUTH => 2,
        _ => 0,
    };
    let positive = matches!(dir, UP | SOUTH | EAST);
    let (first, second) = if positive { (src, tgt) } else { (tgt, src) };
    let (fb, sb) = (boxes(first), boxes(second));
    let fmax = fb.iter().map(|b| b[a + 3]).fold(f32::NEG_INFINITY, f32::max);
    let smin = sb.iter().map(|b| b[a]).fold(f32::INFINITY, f32::min);
    let mut rects: Vec<[f32; 4]> = Vec::new();
    let (u, v) = ((a + 1) % 3, (a + 2) % 3);
    if (fmax - 1.0).abs() < EPS {
        rects.extend(fb.iter().filter(|b| (b[a + 3] - 1.0).abs() < EPS).map(|b| [b[u], b[v], b[u + 3], b[v + 3]]));
    }
    if smin.abs() < EPS {
        rects.extend(sb.iter().filter(|b| b[a].abs() < EPS).map(|b| [b[u], b[v], b[u + 3], b[v + 3]]));
    }
    covers_unit_square(&rects)
}

/// Whether a state's collision boxes cover the whole of one face (vanilla
/// `Block.isFaceFull(getCollisionShape(), face)`).
pub(super) fn face_full(state: u16, face: u8) -> bool {
    const EPS: f32 = 1e-5;
    let r = registry();
    let boxes = &r.shapes[r.info(state).shape as usize];
    let a = match face {
        DOWN | UP => 1,
        NORTH | SOUTH => 2,
        _ => 0,
    };
    let (u, v) = ((a + 1) % 3, (a + 2) % 3);
    let positive = matches!(face, UP | SOUTH | EAST);
    let rects: Vec<[f32; 4]> = boxes
        .iter()
        .filter(|b| if positive { (b[a + 3] - 1.0).abs() < EPS } else { b[a].abs() < EPS })
        .map(|b| [b[u], b[v], b[u + 3], b[v + 3]])
        .collect();
    covers_unit_square(&rects)
}

static PUSHES_UP: BlockTag = BlockTag::new("enables_bubble_column_push_up");
static DRAGS_DOWN: BlockTag = BlockTag::new("enables_bubble_column_drag_down");

/// `LiquidBlock.shouldBubbleColumnOccupy`: a source block (of water).
#[inline]
fn should_bubble_occupy(state: u16) -> bool {
    static FLUIDS: FluidTag = FluidTag::new("bubble_column_can_occupy");
    let f = fluid::of(state);
    kind::of(state) == Kind::Liquid && f.source && FLUIDS.has(f.kind)
}

/// `BubbleColumnBlock.canOccupy`.
#[inline]
fn can_bubble_occupy(state: u16) -> bool {
    kind::block(state) == names().bubble_column || should_bubble_occupy(state)
}

/// A source of a plugin's liquid as it is with this block above it: one with more of the same on
/// top is drawn as high as its block. Every other state as it is.
pub(super) fn covered(state: u16, above: u16) -> u16 {
    let f = fluid::of(state);
    let Some(own) = fluid::own(f.kind).filter(|_| f.source) else { return state };
    if fluid::of(above).kind == f.kind { registry().with_prop(own.base, "level", crate::data::blocks::COVERED) } else { own.base }
}

/// Blocks to each side of a fluid that the search for the nearest drop can see: one step to the
/// side, up to four more from there.
const SLOPE_REACH: i32 = 5;
const SLOPE_SIDE: i32 = 2 * SLOPE_REACH + 1;

/// Vanilla `FlowingFluid.SpreadContext`: what the search for the nearest drop has seen, by place.
struct SpreadCtx {
    /// The fluid that spreads.
    from: P,
    /// (The state of a block and one more, 0 where nobody looked yet.)
    states: [u16; (SLOPE_SIDE * SLOPE_SIDE) as usize],
    /// Places known to be a drop, and places known to be none.
    holes: u128,
    solid: u128,
}

impl SpreadCtx {
    fn new(from: P) -> SpreadCtx {
        SpreadCtx { from, states: [0; (SLOPE_SIDE * SLOPE_SIDE) as usize], holes: 0, solid: 0 }
    }

    /// The number of a place at the height of the fluid.
    fn at(&self, p: P) -> usize {
        ((p[2] - self.from[2] + SLOPE_REACH) * SLOPE_SIDE + p[0] - self.from[0] + SLOPE_REACH) as usize
    }
}

/// The blocks around a fluid that looks for the nearest drop, a bit for each (see `SpreadCtx::at`).
struct Floor {
    ctx: SpreadCtx,
    kind: u8,
    /// Looked at so far; those it can flow through, and those of them (or beside it) with a drop.
    known: u128,
    open: u128,
    drops: u128,
    /// Something with a shape of its own is among them.
    odd: bool,
}

/// A step to every side. (Nobody gets further than the edge.)
#[inline]
fn all_beside(set: u128) -> u128 {
    set << 1 | set >> 1 | set << SLOPE_SIDE | set >> SLOPE_SIDE
}

impl Floor {
    #[inline]
    fn look(&mut self, sim: &Sim, set: u128) {
        let mut new = set & !self.known;
        self.known |= new;
        while new != 0 {
            let i = new.trailing_zeros() as i32;
            new &= new - 1;
            let p = [self.ctx.from[0] + i % SLOPE_SIDE - SLOPE_REACH, self.ctx.from[1], self.ctx.from[2] + i / SLOPE_SIDE - SLOPE_REACH];
            let is = cell(self.kind, sim.bs(p));
            self.odd |= is & ODD != 0;
            if is & OPEN != 0 {
                self.open |= 1 << i;
                self.drops |= ((cell(self.kind, sim.bs(rel(p, DOWN))) & DROP != 0) as u128) << i;
            }
        }
    }
}

impl Sim {
    /// `slope_distance` from `p`, a block without a shape that lies next to the fluid, or 0 with a
    /// drop right there: all places a step away at once. None if some block in reach has a shape of
    /// its own that may let the fluid through or not.
    fn slope_by_sets(&self, p: P, floor: &mut Floor) -> Option<i32> {
        let start = 1u128 << floor.ctx.at(p);
        if cell(floor.kind, self.bs(rel(p, DOWN))) & DROP != 0 {
            return Some(0);
        }
        let (mut seen, mut edge) = (start, start);
        for pass in 1..=self.slope_find_distance(floor.kind) {
            let back = if pass == 1 { 1 << floor.ctx.at(floor.ctx.from) } else { 0 };
            edge = all_beside(edge) & !seen & !back;
            floor.look(self, edge);
            if floor.odd {
                return None;
            }
            if edge & floor.drops != 0 {
                return Some(pass);
            }
            edge &= floor.open;
            if edge == 0 {
                break;
            }
            seen |= edge;
        }
        Some(1000)
    }

    #[inline]
    fn fluid_at(&self, p: P) -> FluidState {
        fluid::of(self.bs(p))
    }

    /// `EnvironmentAttributes.FAST_LAVA`: the Nether.
    pub(super) fn fast_lava(&self) -> bool {
        match envattr::fixed(self.dim(), Attr::FAST_LAVA) {
            Some(v) => v.as_bool(),
            None => self.now().everywhere(Attr::FAST_LAVA).as_bool(),
        }
    }

    /// Vanilla `getTickDelay`.
    pub(super) fn fluid_tick_delay(&self, kind: u8) -> u32 {
        match kind {
            WATER => 5,
            LAVA if self.fast_lava() => 10,
            LAVA => 30,
            _ => fluid::own(kind).map_or(0, |own| own.flows.pace as u32),
        }
    }

    fn drop_off(&self, kind: u8) -> i32 {
        match fluid::own(kind) {
            Some(own) => own.drop_off(),
            None if kind == LAVA && !self.fast_lava() => 2,
            None => 1,
        }
    }

    /// The amount that is left of one a block on. 0: it does not come that far.
    fn next_amount(&self, kind: u8, amount: u8) -> i32 {
        let next = amount as i32 - self.drop_off(kind);
        if next < fluid::own(kind).map_or(1, |own| own.least()) { 0 } else { next }
    }

    fn slope_find_distance(&self, kind: u8) -> i32 {
        // (Lava looks two blocks far, which is as far as it can still flow: so do plugins' of its
        // kind.)
        if kind != WATER && self.drop_off(kind) > 1 { 2 } else { 4 }
    }

    fn can_convert_to_source(&self, kind: u8) -> bool {
        match kind {
            WATER => self.rules.bool("water_source_conversion"),
            LAVA => self.rules.bool("lava_source_conversion"),
            _ => fluid::own(kind).is_some_and(|own| own.flows.renews),
        }
    }

    /// Vanilla `FlowingFluid.getHeight`: a full block under the same fluid.
    fn fluid_height(&self, f: FluidState, p: P) -> f32 {
        if !f.is_empty() && self.fluid_at(rel(p, UP)).kind == f.kind { 1.0 } else { f.own_height() }
    }

    /// Vanilla `FluidState.canBeReplacedWith` for the fluid `f` at `p`.
    fn can_be_replaced_with(&self, f: FluidState, p: P, other: FluidState, dir: u8) -> bool {
        match f.kind {
            WATER => dir == DOWN && other.kind != WATER,
            LAVA => self.fluid_height(f, p) >= 0.44444445 && other.kind == WATER,
            0 => true,
            // Plugins', as water: only what falls on them takes their place.
            _ => dir == DOWN && other.kind != f.kind,
        }
    }

    /// Vanilla `getNewLiquid`: what fluid `kind` makes of the block at `p` from its neighbours.
    fn get_new_liquid(&self, kind: u8, p: P, state: u16) -> FluidState {
        let mut highest = 0u8;
        let mut sources = 0;
        for d in HORIZONTAL {
            let ns = self.bs(rel(p, d));
            let f = fluid::of(ns);
            if f.kind == kind && can_pass_through_wall(d, state, ns) {
                if f.source {
                    sources += 1;
                }
                highest = highest.max(f.amount);
            }
        }
        if sources >= 2 && self.can_convert_to_source(kind) {
            let below = self.bs(rel(p, DOWN));
            let bf = fluid::of(below);
            if behavior::solid(below) || (bf.kind == kind && bf.source) {
                return FluidState::source_of(kind);
            }
        }
        let above = self.bs(rel(p, UP));
        let af = fluid::of(above);
        if !af.is_empty() && af.kind == kind && can_pass_through_wall(UP, state, above) {
            return FluidState::flowing(kind, 8);
        }
        let amount = self.next_amount(kind, highest);
        if amount <= 0 { FluidState::EMPTY } else { FluidState::flowing(kind, amount as u8) }
    }

    /// Vanilla `canMaybePassThrough`.
    fn can_maybe_pass_through(&self, kind: u8, src_state: u16, dir: u8, tstate: u16, tf: FluidState) -> bool {
        !(tf.kind == kind && tf.source) && can_hold_any_fluid(tstate) && can_pass_through_wall(dir, src_state, tstate)
    }

    /// Vanilla `canPassThrough`.
    fn can_pass_through(&self, kind: u8, src_state: u16, dir: u8, tstate: u16, tf: FluidState) -> bool {
        self.can_maybe_pass_through(kind, src_state, dir, tstate, tf) && can_hold_specific(tstate, FluidState::flowing(kind, 8))
    }

    /// Vanilla `isWaterHole`: the fluid could fall from `top` into `bottom`.
    fn is_water_hole(&self, kind: u8, top_state: u16, bottom_state: u16) -> bool {
        if !can_pass_through_wall(DOWN, top_state, bottom_state) {
            return false;
        }
        fluid::of(bottom_state).kind == kind || can_hold_fluid(bottom_state, FluidState::flowing(kind, 8))
    }

    fn is_hole(&self, ctx: &mut SpreadCtx, kind: u8, p: P, state: u16) -> bool {
        let bit = 1u128 << ctx.at(p);
        if (ctx.holes | ctx.solid) & bit == 0 {
            let known = if self.is_water_hole(kind, state, self.bs(rel(p, DOWN))) { &mut ctx.holes } else { &mut ctx.solid };
            *known |= bit;
        }
        ctx.holes & bit != 0
    }

    fn source_neighbor_count(&self, kind: u8, p: P) -> usize {
        HORIZONTAL.iter().filter(|&&d| {
            let f = self.fluid_at(rel(p, d));
            f.kind == kind && f.source
        }).count()
    }

    /// Vanilla `getSlopeDistance`: steps to the nearest drop from `p`, which lies next to the fluid
    /// (that is on side `from`), and 1000 when there is none in reach. Vanilla walks every way there
    /// is, one after the other; here all places a step away are looked at, then those two steps
    /// away and so on, each once, which finds the same nearest drop.
    fn slope_distance(&self, kind: u8, p: P, from: u8, state: u16, ctx: &mut SpreadCtx) -> i32 {
        let mut seen = 1u128 << ctx.at(p);
        let mut edge: Vec<(P, u16)> = vec![(p, state)];
        let mut next: Vec<(P, u16)> = Vec::new();
        for pass in 1..=self.slope_find_distance(kind) {
            for (q, state) in edge.drain(..) {
                for d in HORIZONTAL {
                    if pass == 1 && d == from {
                        continue;
                    }
                    let tp = rel(q, d);
                    let i = ctx.at(tp);
                    if seen & 1 << i != 0 {
                        continue;
                    }
                    if ctx.states[i] == 0 {
                        ctx.states[i] = self.bs(tp).wrapping_add(1);
                    }
                    let ts = ctx.states[i].wrapping_sub(1);
                    if self.can_pass_through(kind, state, d, ts, fluid::of(ts)) {
                        if self.is_hole(ctx, kind, tp, ts) {
                            return pass;
                        }
                        seen |= 1 << i;
                        next.push((tp, ts));
                    }
                }
            }
            std::mem::swap(&mut edge, &mut next);
        }
        1000
    }

    /// Vanilla `getSpread`: the sides to flow to (towards the nearest drop), in `EnumMap`
    /// order (north, south, west, east).
    fn get_spread(&self, kind: u8, p: P, state: u16) -> Vec<(u8, FluidState)> {
        let mut lowest = 1000;
        let mut result: Vec<(u8, FluidState)> = Vec::new();
        let mut floor: Option<Floor> = None;
        for d in HORIZONTAL {
            let tp = rel(p, d);
            let ts = self.bs(tp);
            let tf = fluid::of(ts);
            if !self.can_maybe_pass_through(kind, state, d, ts, tf) {
                continue;
            }
            let nf = self.get_new_liquid(kind, tp, ts);
            if !can_hold_specific(ts, nf) {
                continue;
            }
            let floor = floor.get_or_insert_with(|| Floor { ctx: SpreadCtx::new(p), kind, known: 0, open: 0, drops: 0, odd: false });
            let quick = if behavior::empty_shape(ts) && !floor.odd { self.slope_by_sets(tp, floor) } else { None };
            let distance = quick.unwrap_or_else(|| {
                let ctx = &mut floor.ctx;
                if self.is_hole(ctx, kind, tp, ts) { 0 } else { self.slope_distance(kind, tp, opposite(d), ts, ctx) }
            });
            if distance < lowest {
                result.clear();
            }
            if distance <= lowest {
                if self.can_be_replaced_with(tf, tp, nf, d) {
                    result.push((d, nf));
                }
                lowest = distance;
            }
        }
        result.sort_by_key(|e| e.0);
        result
    }

    /// Vanilla `spread`.
    fn spread(&mut self, p: P, state: u16, f: FluidState) {
        if f.is_empty() {
            return;
        }
        let kind = f.kind;
        let bp = rel(p, DOWN);
        let bstate = self.bs(bp);
        let bf = fluid::of(bstate);
        if self.can_maybe_pass_through(kind, state, DOWN, bstate, bf) {
            let nbf = self.get_new_liquid(kind, bp, bstate);
            if self.can_be_replaced_with(bf, bp, nbf, DOWN) && can_hold_specific(bstate, nbf) {
                self.spread_to(kind, bp, bstate, DOWN, nbf);
                if self.source_neighbor_count(kind, p) >= 3 {
                    self.spread_to_sides(p, f, state);
                }
                return;
            }
        }
        if f.source || !self.is_water_hole(kind, state, bstate) {
            self.spread_to_sides(p, f, state);
        }
    }

    fn spread_to_sides(&mut self, p: P, f: FluidState, state: u16) {
        let own = fluid::own(f.kind).is_some();
        let n = if f.falling() && !own { 7 } else { self.next_amount(f.kind, f.amount) };
        if n > 0 {
            for (d, nf) in self.get_spread(f.kind, p, state) {
                let np = rel(p, d);
                let ns = self.bs(np);
                self.spread_to(f.kind, np, ns, d, nf);
            }
        }
    }

    /// Vanilla `spreadTo` (`LavaFluid.spreadTo` hardens water below into stone).
    fn spread_to(&mut self, kind: u8, p: P, state: u16, dir: u8, target: FluidState) {
        if kind == LAVA && dir == DOWN && fluid::of(state).kind == WATER {
            if kind::of(state) == Kind::Liquid {
                self.set_and_update(p, names().stone);
            }
            self.fizz(p);
            return;
        }
        if behavior::liquid_container(kind::block(state)) {
            self.place_liquid(p, state, target);
        } else {
            if !behavior::air(state) {
                if kind == LAVA {
                    self.fizz(p);
                }
                // (Bedrock sees it go without a sound or a crumb.)
                self.destroy_block_told(p, true, UPDATE_LIMIT, None, crate::game::JAVA_ONLY);
            }
            self.set_and_update(p, target.legacy_block());
        }
    }

    /// Vanilla `LiquidBlockContainer.placeLiquid`: a water source waterlogs the block
    /// (putting out lit campfires and candles). True when it took the fluid.
    pub(super) fn place_liquid(&mut self, p: P, state: u16, f: FluidState) -> bool {
        let n = names();
        let r = registry();
        let b = kind::block(state);
        if b == n.kelp || b == n.kelp_plant || b == n.seagrass || b == n.tall_seagrass {
            return false;
        }
        if r.prop(state, "type") == Some("double") || r.prop(state, "waterlogged") != Some("false") || !(f.kind == WATER && f.source) {
            return false;
        }
        let wet = kind::set_bool(state, "waterlogged", true);
        // (Water puts nothing out in a plugin's block that has a `lit` of its own.)
        let lit = !r.is_custom(state) && r.prop(state, "lit") == Some("true");
        let name = r.block_of(state).name;
        if super::campfire::is_campfire(name) {
            if lit {
                let [x, y, z] = p;
                let pos = p.map(|c| c as f64 + 0.5);
                self.broadcast_near(pos, 16.0, Event::MobSound { java: "entity.generic.extinguish_fire", bedrock: "extinguish.fire", pos, volume: 1.0, pitch: 1.0, source: 4, entity: "", baby: false, block: 0 });
                self.broadcast(Event::LevelEvent { x, y, z, java: 1009, bedrock: 0, data: 0 });
                self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(None));
            }
            self.set_and_update(p, kind::set_bool(wet, "lit", false));
        } else if lit {
            // A candle goes out (vanilla `AbstractCandleBlock.extinguish`, flags 11).
            self.set_block_flags(p, kind::set_bool(wet, "lit", false), fl::ALL_IMMEDIATE);
            self.play(p, "block.candle.extinguish", "extinguish.candle", 1.0, 1.0);
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(None));
        } else {
            self.set_and_update(p, wet);
            if b == n.dried_ghast {
                self.play(p, "block.dried_ghast.place_in_water", "", 1.0, 1.0);
            }
        }
        let d = self.fluid_tick_delay(WATER);
        self.schedule_fluid(p, WATER, d);
        true
    }

    /// Lava fizzing (level event 1501; Bedrock has one with the pitch in thousandths, which is
    /// 2.6 and up to 0.8 more or less).
    pub(super) fn fizz(&mut self, p: P) {
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 1501, bedrock: 0, data: 0 });
        // (Any will do, but no dice: the clients' ears are no reason to throw them.)
        let any = |by: i64| (self.tick as i64 * by + x as i64 * 31 + z as i64 * 17 + y as i64).rem_euclid(801) as i32;
        let pitch = 2600 + any(7919) - any(104_729);
        self.broadcast_near(pos_f(p), 64.0, Event::BedrockLevelEvent { pos: [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5], id: 1004, data: pitch });
    }

    /// Vanilla `LavaFluid.getSpreadDelay`: rising lava sometimes waits four times longer.
    fn spread_delay(&self, p: P, old: FluidState, new: FluidState) -> u32 {
        let d = self.fluid_tick_delay(old.kind);
        if old.kind == LAVA
            && !old.is_empty()
            && !new.is_empty()
            && !old.falling()
            && !new.falling()
            && self.fluid_height(new, p) > self.fluid_height(old, p)
            && fastrand::u32(0..4) != 0
        {
            d * 4
        } else {
            d
        }
    }

    /// Vanilla `LiquidBlock.shouldSpreadLiquid`: lava touching water hardens (obsidian from a
    /// source, cobblestone from flowing lava, basalt over soul soil next to blue ice); water
    /// next to blue ice turns into brittle ice.
    fn should_spread_liquid(&mut self, p: P, state: u16) -> bool {
        let n = names();
        let f = fluid::of(state);
        if f.kind == LAVA {
            let over_soul_soil = kind::block(self.bs(rel(p, DOWN))) == n.soul_soil;
            for d in [DOWN, SOUTH, NORTH, EAST, WEST] {
                let np = rel(p, opposite(d));
                let ns = self.bs(np);
                if fluid::of(ns).kind == WATER {
                    let b = if self.fluid_at(p).source { n.obsidian } else { n.cobblestone };
                    self.set_and_update(p, b);
                    self.fizz(p);
                    return false;
                }
                if over_soul_soil && kind::block(ns) == n.blue_ice {
                    self.set_and_update(p, n.basalt);
                    self.fizz(p);
                    return false;
                }
            }
        }
        if let Some(own) = fluid::own(f.kind) {
            for d in [UP, DOWN, NORTH, SOUTH, WEST, EAST] {
                if let Some(makes) = own.hardens(self.fluid_at(rel(p, d)).kind) {
                    self.set_and_update(p, makes);
                    self.fizz(p);
                    return false;
                }
            }
        }
        if f.kind == WATER {
            for d in HORIZONTAL {
                if kind::block(self.bs(rel(p, opposite(d)))) == n.blue_ice {
                    self.set_and_update(p, n.brittle_ice);
                    return false;
                }
            }
        }
        true
    }

    /// `LiquidBlock.neighborChanged`: lava meeting water hardens; otherwise the fluid ticks.
    /// Water over soul sand or a magma block starts a bubble column.
    pub(super) fn liquid_neighbor_changed(&mut self, state: u16, p: P) {
        if self.should_spread_liquid(p, state) {
            let k = fluid::of(state).kind;
            let d = self.fluid_tick_delay(k);
            self.schedule_fluid(p, k, d);
        }
        if should_bubble_occupy(state) {
            let below = self.bs(rel(p, DOWN));
            self.try_schedule_bubble_column(state, p, below);
        }
    }

    /// A fluid inside a block hears that a neighbour changed. Liquid blocks tick when they or
    /// the neighbour are a source (`LiquidBlock.updateShape`); waterlogged blocks, kelp,
    /// seagrass and bubble columns always do, tall seagrass never (it has no `updateShape`).
    pub(super) fn fluid_shape_update(&mut self, state: u16, p: P, fluid: u8, dir: u8, nstate: u16) {
        if kind::block(state) == names().tall_seagrass {
            return;
        }
        let liquid = kind::of(state) == Kind::Liquid;
        if !liquid || fluid::of(state).source || fluid::of(nstate).source {
            let d = self.fluid_tick_delay(fluid);
            self.schedule_fluid(p, fluid, d);
        }
        if liquid && dir == DOWN && should_bubble_occupy(state) {
            self.try_schedule_bubble_column(state, p, nstate);
        }
    }

    /// `LiquidBlock.tryScheduleBubbleBlockColumn`.
    fn try_schedule_bubble_column(&mut self, state: u16, p: P, below: u16) {
        let b = kind::block(below);
        if DRAGS_DOWN.has(b) || PUSHES_UP.has(b) {
            self.schedule_block(p, kind::block(state), 20, 0);
        }
    }

    /// `LiquidBlock.tick` (a block tick, not the fluid's): a water source over soul sand or
    /// magma fills with a bubble column.
    pub(super) fn liquid_block_tick(&mut self, state: u16, p: P) {
        if should_bubble_occupy(state) {
            let below = self.bs(rel(p, DOWN));
            self.update_bubble_column(p, state, below);
        }
    }

    /// `BubbleColumnBlock.updateShape` (the water tick was scheduled by `fluid_shape_update`).
    pub(super) fn bubble_column_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> u16 {
        let n = names();
        let below = kind::block(self.bs(rel(p, DOWN)));
        let survives = below == n.bubble_column || PUSHES_UP.has(below) || DRAGS_DOWN.has(below);
        if !survives || dir == DOWN || (dir == UP && kind::block(nstate) != n.bubble_column && can_bubble_occupy(nstate)) {
            self.schedule_block(p, n.bubble_column, 5, 0);
        }
        state
    }

    /// `BubbleColumnBlock.tick`.
    pub(super) fn bubble_column_tick(&mut self, state: u16, p: P) {
        let below = self.bs(rel(p, DOWN));
        self.update_bubble_column(p, state, below);
    }

    /// `BubbleColumnBlock.updateColumn`: the column at `p` and the water sources above it take
    /// the state the block below asks for (pushing up over soul sand, dragging down over
    /// magma, plain water over anything else).
    fn update_bubble_column(&mut self, p: P, occupy: u16, below: u16) {
        if !can_bubble_occupy(occupy) {
            return;
        }
        let n = names();
        let r = registry();
        let col = if kind::block(below) == n.bubble_column {
            below
        } else if PUSHES_UP.has(kind::block(below)) {
            kind::set_bool(r.blocks[n.bubble_column as usize].default, "drag", false)
        } else if DRAGS_DOWN.has(kind::block(below)) {
            kind::set_bool(r.blocks[n.bubble_column as usize].default, "drag", true)
        } else if kind::block(occupy) == n.bubble_column {
            crate::data::generated::WATER
        } else {
            occupy
        };
        self.set_block_flags(p, col, fl::CLIENTS);
        let mut q = rel(p, UP);
        while can_bubble_occupy(self.bs(q)) {
            if !self.set_block_flags(q, col, fl::CLIENTS) {
                return;
            }
            q = rel(q, UP);
        }
    }

    /// `LiquidBlock.onPlace`.
    pub(super) fn liquid_on_place(&mut self, state: u16, p: P, _old: u16) {
        let is = covered(state, self.bs(rel(p, UP)));
        if is != state {
            self.set_block_flags(p, is, fl::CLIENTS | fl::KNOWN_SHAPE);
        }
        self.liquid_neighbor_changed(is, p);
    }

    /// Generation's `PostProcessing` for chunks whose neighbours have come (vanilla
    /// `LevelChunk.postProcessGeneration`): fluids at marked positions tick (aquifer and lake
    /// edges start flowing) and other blocks fix their shape against their neighbours.
    pub(super) fn post_process_chunks(&mut self) {
        let list = std::mem::take(&mut *self.world.here().post_pending.lock());
        if list.is_empty() {
            return;
        }
        let views = self.world.seen_by();
        let mut keep = Vec::new();
        for cp in list {
            if !self.world.is_loaded(cp) {
                continue; // it comes back when the chunk loads again
            }
            // Not only where blocks tick: all that players see has its shape. But a chunk that is only there
            // because something looked at a block in it waits, as in vanilla: what flows out of it could bring
            // in the next one, and that the one behind it, without an end.
            // (Most of them lie at the edge of what is there: their neighbours come first, whoever sees them.)
            let seen = || self.surrounded(cp) && (views.iter().any(|v| v.has(cp, 1)) || self.chunk_ticks(cp));
            if !self.eng.tick_all && !seen() {
                keep.push(cp);
                continue;
            }
            let marked = self.world.take_post_processing(cp);
            log::debug!("post-processing {} blocks in chunk {} {}", marked.len(), cp.x, cp.z);
            for p in marked {
                let state = self.bs(p);
                if fluid::of(state).kind != 0 {
                    self.tick_fluid(state, p);
                }
                if kind::of(state) == Kind::Liquid {
                    self.liquid_block_tick(state, p);
                } else {
                    let new = self.update_from_neighbour_shapes(state, p);
                    if new != state {
                        // Vanilla uses flags 276 (no client update: its chunk is not sent yet);
                        // Flint may have sent the chunk already.
                        self.set_block_flags(p, new, fl::CLIENTS | fl::KNOWN_SHAPE | fl::SKIP_BE_SIDE_EFFECTS);
                    }
                }
            }
        }
        self.world.here().post_pending.lock().extend(keep);
    }

    /// A scheduled fluid tick (`FlowingFluid.tick`).
    pub(super) fn tick_fluid(&mut self, state: u16, p: P) {
        let mut f = fluid::of(state);
        let mut state = state;
        if !f.source {
            let nf = self.get_new_liquid(f.kind, p, self.bs(p));
            let delay = self.spread_delay(p, f, nf);
            if nf.is_empty() {
                f = nf;
                state = crate::data::generated::AIR;
                self.set_and_update(p, state);
            } else if nf != f {
                f = nf;
                state = f.legacy_block();
                self.set_and_update(p, state);
                self.schedule_fluid(p, f.kind, delay);
            }
        }
        self.spread(p, state, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `FlowingFluid.getSlopeDistance` as vanilla has it: every way there is, one after the other.
    fn every_way(s: &Sim, kind: u8, p: P, pass: i32, from: u8, state: u16) -> i32 {
        let mut lowest = 1000;
        for d in HORIZONTAL.into_iter().filter(|&d| d != from) {
            let tp = rel(p, d);
            let ts = s.bs(tp);
            if s.can_pass_through(kind, state, d, ts, fluid::of(ts)) {
                if s.is_water_hole(kind, ts, s.bs(rel(tp, DOWN))) {
                    return pass;
                }
                if pass < s.slope_find_distance(kind) {
                    lowest = lowest.min(every_way(s, kind, tp, pass + 1, opposite(d), ts));
                }
            }
        }
        lowest
    }

    /// Water and lava on random floors with walls, slabs, fences, doors and holes.
    #[test]
    fn the_nearest_drop_is_vanillas() {
        let s = super::super::redstone_tests::sim("nearest_drop");
        let mut rng = fastrand::Rng::with_seed(5);
        let walls = [
            st("stone", &[]),
            st("oak_slab", &[("type", "bottom"), ("waterlogged", "false")]),
            st("oak_slab", &[("type", "top"), ("waterlogged", "false")]),
            st("oak_stairs", &[("facing", "north"), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")]),
            st("oak_stairs", &[("facing", "west"), ("half", "top"), ("shape", "straight"), ("waterlogged", "false")]),
            registry().block("oak_fence").unwrap().default,
            registry().block("oak_door").unwrap().default,
            registry().block("water").unwrap().default,
            registry().block("lava").unwrap().default,
            registry().block("tall_grass").unwrap().default,
            registry().block("glass_pane").unwrap().default,
        ];
        let (mut found, mut by_sets) = ([0; 6], [0; 6]);
        for round in 0..1500 {
            let p = [rng.i32(-20..20), -50, rng.i32(-20..20)];
            let (holes, thick) = (rng.u32(0..12), rng.u32(0..60));
            for x in -6..=6 {
                for z in -6..=6 {
                    let floor = if rng.u32(0..100) < holes { crate::data::generated::AIR } else { walls[if rng.u32(0..10) == 0 { rng.usize(0..walls.len()) } else { 0 }] };
                    let wall = if rng.u32(0..100) < thick { walls[rng.usize(0..walls.len())] } else { crate::data::generated::AIR };
                    s.world.set_block(p[0] + x, p[1] - 1, p[2] + z, floor);
                    s.world.set_block(p[0] + x, p[1], p[2] + z, wall);
                }
            }
            for kind in [WATER, LAVA] {
                let mut ctx = SpreadCtx::new(p);
                let mut floor = Floor { ctx: SpreadCtx::new(p), kind, known: 0, open: 0, drops: 0, odd: false };
                for d in HORIZONTAL {
                    let tp = rel(p, d);
                    let state = s.bs(tp);
                    if behavior::empty_shape(state) {
                        let hole = s.is_water_hole(kind, state, s.bs(rel(tp, DOWN)));
                        let vanilla = if hole { 0 } else { every_way(&s, kind, tp, 1, opposite(d), state) };
                        if let Some(at_once) = s.slope_by_sets(tp, &mut floor) {
                            assert_eq!(at_once, vanilla, "round {round}, {kind} at {p:?}, side {d}, by sets");
                            by_sets[at_once.min(5) as usize] += 1;
                        }
                    }
                    if s.is_hole(&mut ctx, kind, tp, state) {
                        continue; // (Nobody asks further.)
                    }
                    let ours = s.slope_distance(kind, tp, opposite(d), state, &mut ctx);
                    assert_eq!(ours, every_way(&s, kind, tp, 1, opposite(d), state), "round {round}, {kind} at {p:?}, side {d}");
                    found[ours.min(5) as usize] += 1;
                }
            }
        }
        assert!(found[1..].iter().all(|&n| n > 100), "{found:?}");
        assert!(by_sets.iter().all(|&n| n > 50), "{by_sets:?}");
    }

    fn st(name: &str, props: &[(&str, &str)]) -> u16 {
        registry().state(name, |k| props.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)).unwrap()
    }

    #[test]
    fn walls_between_shapes() {
        let air = crate::data::generated::AIR;
        let bottom = st("oak_slab", &[("type", "bottom"), ("waterlogged", "false")]);
        let top = st("oak_slab", &[("type", "top"), ("waterlogged", "false")]);
        let stone = crate::data::generated::STONE;
        assert!(can_pass_through_wall(EAST, air, air));
        assert!(!can_pass_through_wall(EAST, air, stone));
        // A bottom slab's side covers only half of the face.
        assert!(can_pass_through_wall(EAST, air, bottom));
        // A bottom slab's top face is not at the top of its block.
        assert!(can_pass_through_wall(DOWN, air, bottom));
        // ...but a top slab's top face fills the face below the source.
        assert!(!can_pass_through_wall(DOWN, air, top));
        assert!(can_pass_through_wall(UP, bottom, air));
        assert!(!can_pass_through_wall(UP, top, air));
        // Bottom slab beside a top slab: together they cover the face.
        assert!(!can_pass_through_wall(EAST, bottom, top));
        assert!(can_pass_through_wall(EAST, bottom, bottom));
    }
}
