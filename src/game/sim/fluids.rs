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

use super::update::*;
use super::*;
use crate::data::behavior::{self, LAVA, WATER};
use crate::data::blocks::registry;
use crate::game::fluid::{self, FluidState};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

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
    magma_block: u16,
    soul_sand: u16,
    bubble_column: u16,
    water_block: u16,
    obsidian: u16,
    cobblestone: u16,
    stone: u16,
    basalt: u16,
    brittle_ice: u16,
    /// Per block index: in `#washed_away_by_fluids` (air, water, lava, torches, flowers...).
    washed: Vec<bool>,
}

fn names() -> &'static Names {
    static N: OnceLock<Names> = OnceLock::new();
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
            magma_block: idx("magma_block"),
            soul_sand: idx("soul_sand"),
            bubble_column: idx("bubble_column"),
            water_block: idx("water"),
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

/// Whether rectangles `[u0, v0, u1, v1]` cover the unit square.
fn covers_unit_square(rects: &[[f32; 4]]) -> bool {
    if rects.is_empty() {
        return false;
    }
    let mut us: Vec<f32> = vec![0.0, 1.0];
    let mut vs: Vec<f32> = vec![0.0, 1.0];
    for r in rects {
        us.extend([r[0].clamp(0.0, 1.0), r[2].clamp(0.0, 1.0)]);
        vs.extend([r[1].clamp(0.0, 1.0), r[3].clamp(0.0, 1.0)]);
    }
    us.sort_by(f32::total_cmp);
    us.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    vs.sort_by(f32::total_cmp);
    vs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for i in 0..us.len() - 1 {
        for j in 0..vs.len() - 1 {
            let (cu, cv) = ((us[i] + us[i + 1]) / 2.0, (vs[j] + vs[j + 1]) / 2.0);
            if !rects.iter().any(|r| r[0] <= cu && cu <= r[2] && r[1] <= cv && cv <= r[3]) {
                return false;
            }
        }
    }
    true
}

/// `LiquidBlock.shouldBubbleColumnOccupy`: a water source block.
#[inline]
fn should_bubble_occupy(state: u16) -> bool {
    let f = fluid::of(state);
    kind::of(state) == Kind::Liquid && f.kind == WATER && f.source
}

/// `BubbleColumnBlock.canOccupy`.
#[inline]
fn can_bubble_occupy(state: u16) -> bool {
    kind::block(state) == names().bubble_column || should_bubble_occupy(state)
}

/// Vanilla `FlowingFluid.SpreadContext`: holes found while looking for the nearest drop.
struct SpreadCtx {
    holes: HashMap<(i32, i32), bool>,
}

impl Sim {
    #[inline]
    fn fluid_at(&self, p: P) -> FluidState {
        fluid::of(self.bs(p))
    }

    /// `EnvironmentAttributes.FAST_LAVA`: the Nether.
    pub(super) fn fast_lava(&self) -> bool {
        self.dim() == crate::world::dim::Dim::Nether
    }

    /// Vanilla `getTickDelay`.
    pub(super) fn fluid_tick_delay(&self, kind: u8) -> u32 {
        match kind {
            WATER => 5,
            LAVA if self.fast_lava() => 10,
            LAVA => 30,
            _ => 0,
        }
    }

    fn drop_off(&self, kind: u8) -> i32 {
        if kind == LAVA && !self.fast_lava() { 2 } else { 1 }
    }

    fn slope_find_distance(&self, kind: u8) -> i32 {
        if kind == LAVA && !self.fast_lava() { 2 } else { 4 }
    }

    fn can_convert_to_source(&self, kind: u8) -> bool {
        match kind {
            WATER => self.rules.bool("water_source_conversion"),
            LAVA => self.rules.bool("lava_source_conversion"),
            _ => false,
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
            _ => true,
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
        let amount = highest as i32 - self.drop_off(kind);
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

    fn is_hole(&self, ctx: &mut SpreadCtx, kind: u8, p: P) -> bool {
        if let Some(&h) = ctx.holes.get(&(p[0], p[2])) {
            return h;
        }
        let h = self.is_water_hole(kind, self.bs(p), self.bs(rel(p, DOWN)));
        ctx.holes.insert((p[0], p[2]), h);
        h
    }

    fn source_neighbor_count(&self, kind: u8, p: P) -> usize {
        HORIZONTAL.iter().filter(|&&d| {
            let f = self.fluid_at(rel(p, d));
            f.kind == kind && f.source
        }).count()
    }

    /// Vanilla `getSlopeDistance`: steps to the nearest drop, 1000 when there is none in reach.
    fn slope_distance(&self, kind: u8, p: P, pass: i32, from: u8, state: u16, ctx: &mut SpreadCtx) -> i32 {
        let mut lowest = 1000;
        for d in HORIZONTAL {
            if d == from {
                continue;
            }
            let tp = rel(p, d);
            let ts = self.bs(tp);
            if self.can_pass_through(kind, state, d, ts, fluid::of(ts)) {
                if self.is_hole(ctx, kind, tp) {
                    return pass;
                }
                if pass < self.slope_find_distance(kind) {
                    lowest = lowest.min(self.slope_distance(kind, tp, pass + 1, opposite(d), ts, ctx));
                }
            }
        }
        lowest
    }

    /// Vanilla `getSpread`: the sides to flow to (towards the nearest drop), in `EnumMap`
    /// order (north, south, west, east).
    fn get_spread(&self, kind: u8, p: P, state: u16) -> Vec<(u8, FluidState)> {
        let mut lowest = 1000;
        let mut result: Vec<(u8, FluidState)> = Vec::new();
        let mut ctx: Option<SpreadCtx> = None;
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
            let ctx = ctx.get_or_insert_with(|| SpreadCtx { holes: HashMap::new() });
            let distance = if self.is_hole(ctx, kind, tp) { 0 } else { self.slope_distance(kind, tp, 1, opposite(d), ts, ctx) };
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
        let n = if f.falling() { 7 } else { f.amount as i32 - self.drop_off(f.kind) };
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
                self.destroy_block_world(p, true, UPDATE_LIMIT);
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
                self.play(p, "block.fire.extinguish", "extinguish.fire", 1.0, 1.0);
                let [x, y, z] = p;
                self.broadcast(Event::LevelEvent { x, y, z, java: 1009, bedrock: 0, data: 0 });
            }
            self.set_and_update(p, kind::set_bool(wet, "lit", false));
        } else if lit {
            // A candle goes out (vanilla `AbstractCandleBlock.extinguish`, flags 11).
            self.set_block_flags(p, kind::set_bool(wet, "lit", false), fl::ALL_IMMEDIATE);
            self.play(p, "block.candle.extinguish", "extinguish.candle", 1.0, 1.0);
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

    /// Lava fizzing (level event 1501; Bedrock: evaporation and the extinguish sound).
    pub(super) fn fizz(&mut self, p: P) {
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 1501, bedrock: 0, data: 0 });
        self.broadcast_near(pos_f(p), 64.0, Event::BedrockLevelEvent { pos: [x as f32, y as f32 + 1.2, z as f32], id: 2016, data: 0 });
        self.play(p, "", "extinguish.fire", 1.0, 1.0);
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
            self.try_schedule_bubble_column(p, below);
        }
    }

    /// A fluid inside a block hears that a neighbour changed. Liquid blocks tick when they or
    /// the neighbour are a source (`LiquidBlock.updateShape`); waterlogged blocks, kelp,
    /// seagrass and bubble columns always do.
    pub(super) fn fluid_shape_update(&mut self, state: u16, p: P, fluid: u8, dir: u8, nstate: u16) {
        let liquid = kind::of(state) == Kind::Liquid;
        if !liquid || fluid::of(state).source || fluid::of(nstate).source {
            let d = self.fluid_tick_delay(fluid);
            self.schedule_fluid(p, fluid, d);
        }
        if liquid && dir == DOWN && should_bubble_occupy(state) {
            self.try_schedule_bubble_column(p, nstate);
        }
    }

    /// `LiquidBlock.tryScheduleBubbleBlockColumn`.
    fn try_schedule_bubble_column(&mut self, p: P, below: u16) {
        let n = names();
        let b = kind::block(below);
        if b == n.magma_block || b == n.soul_sand {
            self.schedule_block(p, n.water_block, 20, 0);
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
        let survives = below == n.bubble_column || below == n.soul_sand || below == n.magma_block;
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
        } else if kind::block(below) == n.soul_sand {
            kind::set_bool(r.blocks[n.bubble_column as usize].default, "drag", false)
        } else if kind::block(below) == n.magma_block {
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
        self.liquid_neighbor_changed(state, p);
    }

    /// Generation's `PostProcessing` for chunks that just started ticking (vanilla
    /// `LevelChunk.postProcessGeneration`): fluids at marked positions tick (aquifer and lake
    /// edges start flowing) and other blocks fix their shape against their neighbours.
    pub(super) fn post_process_chunks(&mut self) {
        let list = std::mem::take(&mut *self.world.post_pending.lock());
        if list.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        for cp in list {
            if !self.world.is_loaded(cp) {
                continue; // it comes back when the chunk loads again
            }
            if !self.chunk_ticks(cp) {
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
        self.world.post_pending.lock().extend(keep);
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
