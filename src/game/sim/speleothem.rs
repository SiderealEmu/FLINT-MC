//! Pointed dripstone, icicles and sulfur spikes, ported from vanilla 26.4.1 `SpeleothemBlock`,
//! `PointedDripstoneBlock`, `IcicleBlock` and `SulfurSpikeBlock`: placement and thickness,
//! breaking without support (stalactites fall), growing under a block of their own kind
//! (dripstone needs water two blocks up), dripping water and lava into cauldrons below
//! (`AbstractCauldronBlock.tick`), turning mud into clay, and icicles melting near light or
//! magma.

use super::update::*;
use super::*;
use crate::data::blocks::{flag, registry};

/// Which speleothem a block is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game) enum Sp {
    Dripstone,
    Icicle,
    Sulfur,
}

fn class_of(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}

fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

pub(in crate::game) fn kind_of(state: u16) -> Option<Sp> {
    match class_of(state) {
        "PointedDripstoneBlock" => Some(Sp::Dripstone),
        "IcicleBlock" => Some(Sp::Icicle),
        "SulfurSpikeBlock" => Some(Sp::Sulfur),
        _ => None,
    }
}

impl Sp {
    /// The block a speleothem grows under (`blockToGrowOn`).
    fn grows_on(self) -> &'static str {
        match self {
            Sp::Dripstone => "dripstone_block",
            Sp::Icicle => "packed_ice",
            Sp::Sulfur => "sulfur",
        }
    }
    fn max_growth_length(self) -> i32 {
        match self {
            Sp::Dripstone => 7,
            Sp::Icicle => 4,
            Sp::Sulfur => 2,
        }
    }
    /// Level event for a fallen stalactite breaking (`getStalactiteLandingSound`).
    fn landing_event(self) -> i32 {
        match self {
            Sp::Dripstone => 1045,
            Sp::Icicle => 1055,
            Sp::Sulfur => 1052,
        }
    }
}

fn block_name(state: u16) -> &'static str {
    registry().block_of(state).name
}

fn same_block(a: u16, b: u16) -> bool {
    registry().block_index(a) == registry().block_index(b)
}

/// The direction its tip points (`vertical_direction`).
pub(super) fn tip_dir(state: u16) -> u8 {
    if registry().prop(state, "vertical_direction") == Some("down") { DOWN } else { UP }
}

fn thickness(state: u16) -> &'static str {
    registry().prop(state, "thickness").unwrap_or("tip")
}

fn with(state: u16, k: &str, v: &str) -> u16 {
    registry().with_prop(state, k, v)
}

/// `isSpeleothemWithDirection`.
fn is_sp_with_dir(state: u16, tip: u8) -> bool {
    kind_of(state).is_some() && tip_dir(state) == tip
}

fn is_stalagmite(state: u16) -> bool {
    is_sp_with_dir(state, UP)
}

fn is_stalactite(state: u16) -> bool {
    is_sp_with_dir(state, DOWN)
}

fn is_tip(state: u16, merged_too: bool) -> bool {
    kind_of(state).is_some() && match thickness(state) {
        "tip" => true,
        "tip_merge" => merged_too,
        _ => false,
    }
}

/// `isFreeHangingStalactite`.
fn free_hanging(state: u16) -> bool {
    is_stalactite(state) && thickness(state) == "tip" && registry().prop(state, "waterlogged") != Some("true")
}

/// `isValidSpeleothemPlacement`.
fn valid_placement(get: &dyn Fn(P) -> u16, p: P, block: u16, tip: u8) -> bool {
    let behind = get(rel(p, tip ^ 1));
    sturdy(behind, tip) || (is_sp_with_dir(behind, tip) && same_block(behind, block))
}

/// `calculateSpeleothemThickness`.
fn calc_thickness(get: &dyn Fn(P) -> u16, p: P, block: u16, tip: u8, merge: bool) -> &'static str {
    let base = tip ^ 1;
    let front = get(rel(p, tip));
    if is_sp_with_dir(front, base) && same_block(front, block) {
        if !merge && thickness(front) != "tip_merge" { "tip" } else { "tip_merge" }
    } else if !is_sp_with_dir(front, tip) {
        "tip"
    } else {
        let t = thickness(front);
        if t != "tip" && t != "tip_merge" {
            if !is_sp_with_dir(get(rel(p, base)), tip) { "base" } else { "middle" }
        } else {
            "frustum"
        }
    }
}

/// `getStateForPlacement` (and icicles' `attached`). `look_down`: the player looks down,
/// so the tip points up.
pub(in crate::game) fn placement(get: &dyn Fn(P) -> u16, p: P, block: u16, look_down: bool, sneaking: bool) -> Option<u16> {
    let default_tip = if look_down { UP } else { DOWN };
    let tip = if valid_placement(get, p, block, default_tip) {
        default_tip
    } else if valid_placement(get, p, block, default_tip ^ 1) {
        default_tip ^ 1
    } else {
        return None;
    };
    let t = calc_thickness(get, p, block, tip, !sneaking);
    let water = crate::game::fluid::of(get(p));
    let mut s = with(with(block, "vertical_direction", if tip == DOWN { "down" } else { "up" }), "thickness", t);
    s = with(s, "waterlogged", if water.source && water.kind == crate::data::behavior::WATER { "true" } else { "false" });
    if kind_of(block) == Some(Sp::Icicle) {
        let attached = (tip == DOWN && !same_block(get(rel(p, UP)), block)) || (tip == UP && !same_block(get(rel(p, DOWN)), block));
        s = with(s, "attached", if attached { "true" } else { "false" });
    }
    Some(s)
}

impl Sim {
    fn sp_valid_placement(&self, p: P, block: u16, tip: u8) -> bool {
        valid_placement(&|q| self.sup(q), p, block, tip)
    }

    /// `SpeleothemBlock.updateShape`.
    pub(super) fn speleothem_update_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> Option<u16> {
        kind_of(state)?;
        let (fk, _, _) = crate::data::behavior::fluid(state);
        if fk != 0 {
            self.fluid_shape_update(state, p, fk, dir, nstate);
        }
        if dir != UP && dir != DOWN {
            return Some(state);
        }
        let tip = tip_dir(state);
        let block = kind::block(state);
        if tip == DOWN && self.has_block_tick(p, block) {
            return Some(state);
        }
        if dir == tip ^ 1 && !self.sp_valid_placement(p, state, tip) {
            self.schedule_block(p, block, if tip == DOWN { 2 } else { 1 }, 0);
            return Some(state);
        }
        let merge = thickness(state) == "tip_merge";
        let t = calc_thickness(&|q| self.bs(q), p, state, tip, merge);
        Some(with(state, "thickness", t))
    }

    /// `SpeleothemBlock.tick`: an unsupported stalagmite breaks, a stalactite falls.
    pub(super) fn speleothem_tick(&mut self, state: u16, p: P) -> bool {
        if kind_of(state).is_none() {
            return false;
        }
        if is_stalagmite(state) && !self.sp_valid_placement(p, state, UP) {
            self.destroy_block_world(p, true, UPDATE_LIMIT);
        } else {
            self.spawn_falling_stalactite(state, p);
        }
        true
    }

    /// `spawnFallingStalactite`: the stalactite falls from here down to its tip; the tip
    /// hurts what it lands on (1 per block fallen for each block of size, at most 40).
    fn spawn_falling_stalactite(&mut self, state: u16, p: P) {
        let mut q = p;
        let mut s = state;
        while is_stalactite(s) {
            let tip = is_tip(s, true);
            let hurt = tip.then(|| ((1 + p[1] - q[1]).max(6) as f32, 40));
            self.start_falling(q, s, hurt);
            if tip {
                break;
            }
            q = rel(q, DOWN);
            s = self.bs(q);
        }
    }

    /// `Fallable.onBrokenAfterFall` for speleothems: the landing sound.
    pub(super) fn speleothem_broken_after_fall(&mut self, state: u16, p: P, silent: bool) {
        if let (Some(k), false) = (kind_of(state), silent) {
            self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: k.landing_event(), bedrock: 0, data: 0 });
            // The bits of the block, and the sound.
            let data = crate::data::java_to_bedrock()[state as usize] as i32;
            for id in [2021, 1064] {
                self.broadcast_near(pos_f(p), 64.0, Event::BedrockLevelEvent { pos: p.map(|c| c as f32), id, data });
            }
        }
    }

    /// Random ticks: dripstone moves fluid first, icicles may melt, then all may grow.
    pub(super) fn speleothem_random_tick(&mut self, state: u16, p: P) -> bool {
        let Some(k) = kind_of(state) else { return false };
        match k {
            Sp::Dripstone => {
                self.maybe_transfer_fluid(state, p, fastrand::f32());
                self.speleothem_grow_tick(k, state, p);
            }
            Sp::Icicle => {
                let start = self.stalactite_start(state, p) || (is_stalagmite(state) && !same_block(self.bs(rel(p, DOWN)), state));
                if !start && self.icicle_would_melt(p) {
                    if !is_stalagmite(state) && (!is_tip(state, true) || is_air(self.bs(rel(p, DOWN)))) {
                        self.spawn_falling_stalactite(state, p);
                    } else {
                        self.destroy_block_world(p, true, UPDATE_LIMIT);
                    }
                } else {
                    self.speleothem_grow_tick(k, state, p);
                }
            }
            Sp::Sulfur => self.speleothem_grow_tick(k, state, p),
        }
        true
    }

    /// `isStalactiteStartPos`.
    fn stalactite_start(&self, state: u16, p: P) -> bool {
        is_stalactite(state) && !same_block(self.bs(rel(p, UP)), state)
    }

    /// `IcicleBlock.wouldMelt`.
    fn icicle_would_melt(&self, p: P) -> bool {
        let melts = |s: u16| in_block_tag("melts_icicle_above", s);
        self.water_evaporates(p) || self.world.block_light(p[0], p[1], p[2]) > 4 || melts(self.bs(rel(p, DOWN))) || melts(self.bs([p[0], p[1] - 2, p[2]]))
    }

    /// `SpeleothemBlock.randomTick`: now and then, a stalactite under its block grows down,
    /// or a stalagmite grows up under it.
    fn speleothem_grow_tick(&mut self, k: Sp, state: u16, p: P) {
        if fastrand::f32() < 0.011377778 && self.stalactite_start(state, p) {
            self.grow_speleothem(k, state, p);
        }
    }

    /// `canGrow`.
    fn sp_can_grow(&self, k: Sp, p: P) -> bool {
        if block_name(self.bs(rel(p, UP))) != k.grows_on() {
            return false;
        }
        match k {
            Sp::Dripstone => {
                let f = crate::game::fluid::of(self.bs([p[0], p[1] + 2, p[2]]));
                f.source && f.kind == crate::data::behavior::WATER
            }
            Sp::Icicle => !self.icicle_would_melt(p) && is_stalactite(self.bs(p)),
            Sp::Sulfur => true,
        }
    }

    /// `growStalactiteOrStalagmiteIfPossible`.
    fn grow_speleothem(&mut self, k: Sp, state: u16, p: P) {
        if !self.sp_can_grow(k, p) {
            return;
        }
        let Some(tip_pos) = self.find_tip(state, p, k.max_growth_length(), false) else { return };
        let tip_state = self.bs(tip_pos);
        if !(free_hanging(tip_state) && self.can_tip_grow(tip_state, tip_pos)) {
            return;
        }
        // Icicles only grow down; the others pick up or down.
        let down = k == Sp::Icicle || fastrand::bool();
        if down {
            self.grow_at(k, tip_state, tip_pos, DOWN);
        } else {
            self.grow_stalagmite_below(k, tip_state, tip_pos);
        }
    }

    /// `findTip`.
    fn find_tip(&self, state: u16, p: P, max: i32, merged_too: bool) -> Option<P> {
        if is_tip(state, merged_too) {
            return Some(p);
        }
        let dir = tip_dir(state);
        self.find_vertical(p, dir, max, |_, s| same_block(s, state) && tip_dir(s) == dir, |s| is_tip(s, merged_too))
    }

    /// `findBlockVertical`.
    fn find_vertical(&self, p: P, dir: u8, max: i32, path: impl Fn(P, u16) -> bool, target: impl Fn(u16) -> bool) -> Option<P> {
        let mut q = p;
        for _ in 1..max {
            q = rel(q, dir);
            let s = self.bs(q);
            if target(s) {
                return Some(q);
            }
            if !self.in_height(q[1]) || !path(q, s) {
                return None;
            }
        }
        None
    }

    /// `canTipGrow`.
    fn can_tip_grow(&self, tip_state: u16, tip_pos: P) -> bool {
        let dir = tip_dir(tip_state);
        let s = self.bs(rel(tip_pos, dir));
        if !crate::game::fluid::of(s).is_empty() {
            return false;
        }
        is_air(s) || unmerged_tip_with_dir(s, dir ^ 1, tip_state)
    }

    /// `grow`.
    fn grow_at(&mut self, k: Sp, of: u16, from: P, dir: u8) {
        let target = rel(from, dir);
        let existing = self.bs(target);
        if unmerged_tip_with_dir(existing, dir ^ 1, of) && k != Sp::Icicle {
            // createMergedTips
            let (stalactite, stalagmite) = if tip_dir(existing) == UP { (rel(target, UP), target) } else { (target, rel(target, DOWN)) };
            self.create_speleothem(of, stalactite, DOWN, "tip_merge");
            self.create_speleothem(of, stalagmite, UP, "tip_merge");
        } else if is_air(existing) || block_name(existing) == "water" {
            self.create_speleothem(of, target, dir, "tip");
        }
    }

    /// `createSpeleothem` (an icicle's new piece is never the attached one).
    fn create_speleothem(&mut self, of: u16, p: P, dir: u8, t: &str) {
        let f = crate::game::fluid::of(self.bs(p));
        let water = f.source && f.kind == crate::data::behavior::WATER;
        let mut s = with(with(registry().block_of(of).default, "vertical_direction", if dir == DOWN { "down" } else { "up" }), "thickness", t);
        s = with(s, "waterlogged", if water { "true" } else { "false" });
        self.set_and_update(p, s);
    }

    /// `growStalagmiteBelow`.
    fn grow_stalagmite_below(&mut self, k: Sp, of: u16, above: P) {
        let mut q = above;
        for _ in 0..10 {
            q = rel(q, DOWN);
            let s = self.bs(q);
            if !crate::game::fluid::of(s).is_empty() {
                return;
            }
            if unmerged_tip_with_dir(s, UP, of) && self.can_tip_grow(s, q) {
                self.grow_at(k, of, q, UP);
                return;
            }
            let below = rel(q, DOWN);
            if self.sp_valid_placement(q, of, UP) && crate::game::fluid::of(self.bs(below)).kind != crate::data::behavior::WATER {
                self.grow_at(k, of, below, UP);
                return;
            }
            // Only dripstone stops at blocks the drips cannot pass.
            if k == Sp::Dripstone && !self.can_drip_through(s, q) {
                return;
            }
        }
    }

    // ---------- dripping ----------

    /// `PointedDripstoneBlock.canDripThrough`.
    fn can_drip_through(&self, s: u16, p: P) -> bool {
        let r = registry();
        let info = r.info(s);
        if info.has(flag::AIR) {
            return true;
        }
        if info.has(flag::SOLID_RENDER) || !crate::game::fluid::of(s).is_empty() {
            return false;
        }
        // The middle 4x4 column must be free of collision boxes.
        let (lo, hi) = (6.0 / 16.0 + 1e-7, 10.0 / 16.0 - 1e-7);
        !collide::shape_at(s, p).iter().any(|b| (b[0] as f64) < hi && (b[3] as f64) > lo && (b[2] as f64) < hi && (b[5] as f64) > lo && b[4] > b[1])
    }

    /// `getFluidAboveStalactite`: the fluid (or mud) over the stalactite's root block.
    /// Returns (position, fluid kind, source, block there).
    fn fluid_above_stalactite(&self, state: u16, p: P) -> Option<(P, u8, bool, u16)> {
        if !is_stalactite(state) {
            return None;
        }
        // findRootBlock: up through the same stalactite to the first other block.
        let root = self.find_vertical(p, UP, 11, |_, s| same_block(s, state) && tip_dir(s) == DOWN, |s| !same_block(s, state))?;
        let above = rel(root, UP);
        let s = self.bs(above);
        if block_name(s) == "mud" && !self.water_evaporates(above) {
            return Some((above, crate::data::behavior::WATER, true, s));
        }
        let f = crate::game::fluid::of(s);
        Some((above, f.kind, f.source, s))
    }

    /// `PointedDripstoneBlock.maybeTransferFluid`: water over a stalactite drips into a
    /// cauldron below (after 50 ticks plus the fall), lava a third as often; water under mud
    /// dries it to clay.
    pub(super) fn maybe_transfer_fluid(&mut self, state: u16, p: P, r: f32) {
        if r > 0.17578125 || !self.stalactite_start(state, p) {
            return;
        }
        let Some((at, fluid, source, src_state)) = self.fluid_above_stalactite(state, p) else { return };
        if !source {
            return;
        }
        let chance = match fluid {
            crate::data::behavior::WATER => 0.17578125,
            crate::data::behavior::LAVA => 0.05859375,
            _ => return,
        };
        if r >= chance {
            return;
        }
        let Some(tip) = self.find_tip(state, p, 11, false) else { return };
        if block_name(src_state) == "mud" && fluid == crate::data::behavior::WATER {
            self.set_and_update(at, def("clay"));
            self.push_entities_up(at, src_state, def("clay"));
            self.game_event_at(GameEvent::BlockChange, at, GameCtx::block(def("clay")));
            self.drip_event(tip, true);
        } else if let Some(c) = self.find_vertical(tip, DOWN, 11, |p, s| self.can_drip_through(s, p), |s| cauldron_receives(s, fluid)) {
            self.drip_event(tip, fluid == crate::data::behavior::WATER);
            let delay = 50 + (tip[1] - c[1]) as u32;
            self.schedule_block(c, kind::block(self.bs(c)), delay, 0);
        }
    }

    /// Level event 1504 (Bedrock: 2028, whose data is the kind of particle that drops).
    fn drip_event(&self, tip: P, water: bool) {
        let at = pos_f(tip);
        self.broadcast_near(at, 64.0, Event::LevelEvent { x: tip[0], y: tip[1], z: tip[2], java: 1504, bedrock: 0, data: 0 });
        self.broadcast_near(at, 64.0, Event::BedrockLevelEvent { pos: tip.map(|v| v as f32), id: 2028, data: if water { 28 } else { 29 } });
    }

    /// `AbstractCauldronBlock.tick`: a drip lands from the stalactite above.
    pub(super) fn cauldron_tick(&mut self, state: u16, p: P) -> bool {
        if !is_cauldron(state) {
            return false;
        }
        let Some(tip) = self.find_vertical(p, UP, 11, |p, s| self.can_drip_through(s, p), free_hanging) else { return true };
        let tip_state = self.bs(tip);
        let fluid = match self.fluid_above_stalactite(tip_state, tip) {
            Some((_, f, true, _)) => f,
            _ => return true,
        };
        if fluid != 0 && cauldron_receives(state, fluid) {
            self.receive_drip(state, p, fluid);
        }
        true
    }

    /// `receiveStalactiteDrip`.
    fn receive_drip(&mut self, state: u16, p: P, fluid: u8) {
        let water = fluid == crate::data::behavior::WATER;
        let next = match block_name(state) {
            "cauldron" if water => registry().block("water_cauldron").map(|b| b.default),
            "cauldron" => registry().block("lava_cauldron").map(|b| b.default),
            "water_cauldron" => {
                let level = kind::get_int(state, "level");
                (level < 3).then(|| kind::set_int(state, "level", level + 1))
            }
            _ => None,
        };
        let Some(next) = next else { return };
        self.set_and_update(p, next);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(next));
        let (java, bedrock) = if water {
            ("block.pointed_dripstone.drip_water_into_cauldron", "cauldron_drip.water.pointed_dripstone")
        } else {
            ("block.pointed_dripstone.drip_lava_into_cauldron", "cauldron_drip.lava.pointed_dripstone")
        };
        let c = pos_f(p);
        // Java hears level event 1047/1046; Bedrock its own sound.
        self.broadcast_near(c, 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: if water { 1047 } else { 1046 }, bedrock: 0, data: 0 });
        self.broadcast_near(c, 16.0, Event::LevelSound { pos: c, name: bedrock, extra: -1, state: 0, entity: "" });
        self.dripped_into_cauldron(p, water, if water { kind::get_int(next, "level") as u8 } else { 3 });
        let _ = java;
    }
}

/// `isUnmergedTipWithDirection` for the same block as `of`.
fn unmerged_tip_with_dir(s: u16, dir: u8, of: u16) -> bool {
    is_tip(s, false) && tip_dir(s) == dir && same_block(s, of)
}

fn is_air(s: u16) -> bool {
    registry().info(s).has(flag::AIR)
}

fn in_block_tag(tag: &str, s: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(s)))
}

fn pos_f(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// Any of the four cauldrons (`AbstractCauldronBlock`).
pub(super) fn is_cauldron(s: u16) -> bool {
    matches!(class_of(s), "CauldronBlock" | "LayeredCauldronBlock" | "LavaCauldronBlock")
}

/// `canReceiveStalactiteDrip`: an empty cauldron takes either; a water cauldron more water.
fn cauldron_receives(s: u16, fluid: u8) -> bool {
    match block_name(s) {
        "cauldron" => true,
        "water_cauldron" => fluid == crate::data::behavior::WATER,
        _ => false,
    }
}
