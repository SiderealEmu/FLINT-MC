//! Pistons, ported from vanilla 26.4.1: `PistonBaseBlock` (when to extend, block events,
//! moving blocks), `PistonStructureResolver` (which blocks move or break, slime and honey
//! included), `PistonHeadBlock`, `MovingPistonBlock` and `PistonMovingBlockEntity` (the
//! two-tick move, finished in the block entity phase of the tick).
//!
//! Moving blocks keep their data here while they move, ticked in the order they were made
//! as vanilla's block entity tickers are; their block entity is also written to the chunk
//! so a save in the middle of a move keeps it. Moving blocks push items, orbs and mobs out
//! of their way (slime launches them, honey drags what stands on it), and Java's players. Those
//! move themselves as well: where their client says they are is held to where the piston has
//! them, and one that missed a step (a slow computer) is put there.

use std::sync::OnceLock;

use super::update::*;
use super::*;
use crate::data::behavior::{self, Push};
use crate::game::kind::{self, Kind};
use crate::nbt::{Compound, Tag};
use crate::world::movers::{Mover, boxes_off};

/// Vanilla `PistonStructureResolver.MAX_PUSH_DEPTH`.
const MAX_PUSH: usize = 12;

/// A `PistonMovingBlockEntity`.
#[derive(Clone, Debug)]
pub struct Moving {
    /// Which ticker slot this block entity owns (vanilla rebinds a position's ticker when its
    /// block entity is replaced, so the replacement keeps the old one's place in the order).
    slot: u32,
    pub moved: u16,
    pub dir: u8,
    pub extending: bool,
    pub source: bool,
    pub progress: f32,
    pub progress_o: f32,
    pub last_ticked: u64,
}

impl Moving {
    /// `getPushDirection`.
    fn push_dir(&self) -> u8 {
        if self.extending { self.dir } else { opposite(self.dir) }
    }

    /// `getExtendedProgress`: how far it is from its position, along `dir`.
    fn offset(&self) -> f64 {
        (if self.extending { self.progress - 1.0 } else { 1.0 - self.progress }) as f64
    }
}

/// Moving piston block entities and their tick order.
#[derive(Default)]
pub struct Pistons {
    pub map: rustc_hash::FxHashMap<P, Moving>,
    order: Vec<(P, u32)>,
    next_slot: u32,
    /// Vanilla `ServerLevel.isHandlingTick`: scheduled ticks are running.
    pub handling_tick: bool,
}

impl Pistons {
    /// Those on land that others have now go on there.
    pub(super) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.map(&mut self.map, to, |l| &mut l.eng.pistons.map);
        let mut order = std::mem::take(&mut self.order);
        order.retain(|&(p, _)| {
            let Some(a) = deal.at(p) else { return true };
            let there = &mut to[a].as_mut().expect("it is here").eng.pistons;
            there.order.push((p, there.next_slot));
            there.next_slot += 1;
            false
        });
        self.order = order;
    }
}

struct Ids {
    moving: u16,
    head: u16,
    piston: u16,
    sticky: u16,
    slime: u16,
    honey: u16,
    /// Arms by the way they face, whole and short ones.
    heads: [[u16; 6]; 2],
}

fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        let r = registry();
        let b = |n: &str| r.block(n).map(|b| b.default).expect(n);
        let head = |short, d| kind::set_dir(kind::set_bool(b("piston_head"), "short", short), "facing", d);
        let heads = [false, true].map(|short| [0, 1, 2, 3, 4, 5].map(|d| head(short, d)));
        Ids { heads, moving: b("moving_piston"), head: b("piston_head"), piston: b("piston"), sticky: b("sticky_piston"), slime: b("slime_block"), honey: b("honey_block") }
    })
}

#[inline]
fn is(state: u16, block_default: u16) -> bool {
    kind::block(state) == kind::block(block_default)
}

#[inline]
fn facing(state: u16) -> u8 {
    kind::get_dir(state, "facing").unwrap_or(NORTH)
}

#[inline]
fn is_piston_base(state: u16) -> bool {
    is(state, ids().piston) || is(state, ids().sticky)
}

fn is_sticky_block(state: u16) -> bool {
    is(state, ids().slime) || is(state, ids().honey)
}

fn can_stick_to_each_other(a: u16, b: u16) -> bool {
    let (h, s) = (ids().honey, ids().slime);
    if is(a, h) && is(b, s) || is(a, s) && is(b, h) {
        return false;
    }
    is_sticky_block(a) || is_sticky_block(b)
}

fn step(d: u8) -> (i32, i32, i32) {
    place::DIRS[d as usize]
}

fn rel_n(p: P, d: u8, n: i32) -> P {
    let (dx, dy, dz) = step(d);
    [p[0] + dx * n, p[1] + dy * n, p[2] + dz * n]
}

/// `MovingPistonBlock` state facing `dir`, default or sticky.
fn moving_state(dir: u8, sticky: bool) -> u16 {
    let s = kind::set_dir(ids().moving, "facing", dir);
    kind::set_str(s, "type", if sticky { "sticky" } else { "normal" })
}

/// A `piston` block entity as vanilla saves it, from the numbers `save_moving` has for it.
fn moving_entity([x, y, z, moved, told, progress]: [i32; 6]) -> Vec<(String, Tag)> {
    let id = crate::data::block_entities::full_id("piston");
    let all = [
        ("blockState", crate::world::chunk::state_tag(moved as u16)),
        ("facing", Tag::Byte(told as i8)),
        ("progress", Tag::Float(f32::from_bits(progress as u32))),
        ("extending", Tag::Byte((told >> 8 & 1) as i8)),
        ("source", Tag::Byte((told >> 9 & 1) as i8)),
        ("id", Tag::String(id)),
        ("x", Tag::Int(x)),
        ("y", Tag::Int(y)),
        ("z", Tag::Int(z)),
    ];
    all.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

impl Pistons {
    /// Nothing is on its way.
    pub(super) fn none(&self) -> bool {
        self.order.is_empty()
    }

    /// `Level.setBlockEntity`: a new moving block at `p` (taking over the ticker of the one
    /// it replaces, if any).
    fn put(&mut self, p: P, mut m: Moving) {
        if let Some(old) = self.map.get(&p) {
            m.slot = old.slot;
        } else {
            m.slot = self.next_slot;
            self.next_slot = self.next_slot.wrapping_add(1);
            self.order.push((p, m.slot));
        }
        self.map.insert(p, m);
    }

    /// `removeBlockEntity`.
    pub fn remove(&mut self, p: P) -> Option<Moving> {
        self.map.remove(&p)
    }
}

/// `PistonStructureResolver`.
struct Resolver {
    piston: P,
    extending: bool,
    start: P,
    push_dir: u8,
    piston_dir: u8,
    to_push: Vec<P>,
    to_destroy: Vec<P>,
}

impl Sim {
    fn mk_resolver(p: P, dir: u8, extending: bool) -> Resolver {
        let (push_dir, start) = if extending { (dir, rel(p, dir)) } else { (opposite(dir), rel_n(p, dir, 2)) };
        Resolver { piston: p, extending, start, push_dir, piston_dir: dir, to_push: Vec::new(), to_destroy: Vec::new() }
    }

    fn resolve(&self, r: &mut Resolver) -> bool {
        r.to_push.clear();
        r.to_destroy.clear();
        let next = self.bs(r.start);
        if !self.is_pushable(next, r.start, r.push_dir, false, r.piston_dir) {
            if r.extending && behavior::push(next) == Push::Destroy {
                r.to_destroy.push(r.start);
                return true;
            }
            return false;
        }
        if !self.add_block_line(r, r.start, r.push_dir) {
            return false;
        }
        let mut i = 0;
        while i < r.to_push.len() {
            let p = r.to_push[i];
            if is_sticky_block(self.bs(p)) && !self.add_branching_blocks(r, p) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn add_block_line(&self, r: &mut Resolver, start: P, dir: u8) -> bool {
        let mut next = self.bs(start);
        if registry().info(next).has(flag::AIR) {
            return true;
        }
        if !self.is_pushable(next, start, r.push_dir, false, dir) {
            return true;
        }
        if start == r.piston || r.to_push.contains(&start) {
            return true;
        }
        let mut count = 1usize;
        if count + r.to_push.len() > MAX_PUSH {
            return false;
        }
        let back = opposite(r.push_dir);
        while is_sticky_block(next) {
            let p = rel_n(start, back, count as i32);
            let prev = next;
            next = self.bs(p);
            if registry().info(next).has(flag::AIR) || !can_stick_to_each_other(prev, next) || !self.is_pushable(next, p, r.push_dir, false, back) || p == r.piston {
                break;
            }
            count += 1;
            if count + r.to_push.len() > MAX_PUSH {
                return false;
            }
        }
        let mut added = 0usize;
        for i in (0..count).rev() {
            r.to_push.push(rel_n(start, back, i as i32));
            added += 1;
        }
        let mut i = 1;
        loop {
            let p = rel_n(start, r.push_dir, i);
            if let Some(collision) = r.to_push.iter().position(|q| *q == p) {
                Self::reorder_at_collision(r, added, collision);
                for j in 0..=collision + added {
                    let bp = r.to_push[j];
                    if is_sticky_block(self.bs(bp)) && !self.add_branching_blocks(r, bp) {
                        return false;
                    }
                }
                return true;
            }
            next = self.bs(p);
            if registry().info(next).has(flag::AIR) {
                return true;
            }
            if !self.is_pushable(next, p, r.push_dir, true, r.push_dir) || p == r.piston {
                return false;
            }
            if behavior::push(next) == Push::Destroy {
                r.to_destroy.push(p);
                return true;
            }
            if r.to_push.len() >= MAX_PUSH {
                return false;
            }
            r.to_push.push(p);
            added += 1;
            i += 1;
        }
    }

    fn reorder_at_collision(r: &mut Resolver, added: usize, collision: usize) {
        let n = r.to_push.len();
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(&r.to_push[..collision]);
        out.extend_from_slice(&r.to_push[n - added..]);
        out.extend_from_slice(&r.to_push[collision..n - added]);
        r.to_push = out;
    }

    fn add_branching_blocks(&self, r: &mut Resolver, from: P) -> bool {
        let from_state = self.bs(from);
        for d in ALL_DIRS {
            if axis(d) != axis(r.push_dir) {
                let np = rel(from, d);
                let ns = self.bs(np);
                if can_stick_to_each_other(ns, from_state) && !self.add_block_line(r, np, d) {
                    return false;
                }
            }
        }
        true
    }

    /// `PistonBaseBlock.isPushable`.
    pub(super) fn is_pushable(&self, state: u16, p: P, dir: u8, allow_destroy: bool, conn_dir: u8) -> bool {
        if !self.in_height(p[1]) || !self.world.border().contains_block(p) {
            return false;
        }
        let info = registry().info(state);
        if info.has(flag::AIR) {
            return true;
        }
        if dir == DOWN && p[1] == self.dim().min_y() || dir == UP && p[1] == self.dim().max_y() - 1 {
            return false;
        }
        if !is_piston_base(state) {
            if info.hardness == -1.0 || info.has(flag::WHOLE) {
                return false;
            }
            match behavior::push(state) {
                Push::Block => return false,
                Push::Destroy => return allow_destroy,
                Push::PushOnly => return dir == conn_dir,
                _ => {}
            }
        } else if kind::get_bool(state, "extended") {
            return false;
        }
        !info.has(flag::BLOCK_ENTITY)
    }

    /// `PistonBaseBlock.getNeighborSignal` (quasi-connectivity: the block above counts).
    fn piston_neighbor_signal(&self, p: P, push_dir: u8) -> bool {
        for d in ALL_DIRS {
            if d != push_dir && self.has_signal(rel(p, d), d) {
                return true;
            }
        }
        if self.has_signal(p, DOWN) {
            return true;
        }
        let above = rel(p, UP);
        for d in ALL_DIRS {
            if d != DOWN && self.has_signal(rel(above, d), d) {
                return true;
            }
        }
        false
    }

    /// `PistonBaseBlock.checkIfExtend`.
    pub(super) fn piston_check_if_extend(&mut self, state: u16, p: P) {
        self.piston_check(state, p, p);
    }

    /// The same for a piston at `p`; the one at `turn` gets the turn that comes of it.
    fn piston_check(&mut self, state: u16, p: P, turn: P) {
        let dir = facing(state);
        let extend = self.piston_neighbor_signal(p, dir);
        let extended = kind::get_bool(state, "extended");
        if extend && !extended {
            let mut r = Self::mk_resolver(p, dir, true);
            if self.resolve(&mut r) {
                self.block_event(turn, kind::block(state), 0, dir as i32);
            }
        } else if !extend && extended {
            let pushed = rel_n(p, dir, 2);
            let ps = self.bs(pushed);
            let mut event = 1;
            if is(ps, ids().moving) && facing(ps) == dir && !self.beyond_thought() {
                if let Some(m) = self.eng.pistons.map.get(&pushed) {
                    if m.extending && (m.progress_o.max(0.0) < 0.5 || self.game_time() == m.last_ticked || self.eng.pistons.handling_tick) {
                        event = 2;
                    }
                }
            }
            self.block_event(turn, kind::block(state), event, dir as i32);
        }
    }

    /// `PistonBaseBlock.triggerEvent`.
    pub(super) fn piston_trigger_event(&mut self, state: u16, p: P, a: i32, b: i32) -> bool {
        let dir = facing(state);
        let sticky = is(state, ids().sticky);
        let extended_state = kind::set_bool(state, "extended", true);
        let extend = self.piston_neighbor_signal(p, dir);
        if extend && (a == 1 || a == 2) {
            self.set_block_flags(p, extended_state, fl::CLIENTS);
            return false;
        }
        if !extend && a == 0 {
            return false;
        }
        if a == 0 {
            if !self.move_blocks(p, dir, true, sticky) {
                return false;
            }
            self.set_block_flags(p, extended_state, fl::MOVE_BY_PISTON | fl::CLIENTS | fl::NEIGHBORS);
            self.play(p, "block.piston.extend", "piston.out", 0.5, fastrand::f32() * 0.25 + 0.6);
            self.game_event_at(GameEvent::BlockActivate, p, GameCtx::block(extended_state));
        } else if a == 1 || a == 2 {
            let front = rel(p, dir);
            if self.eng.pistons.map.contains_key(&front) {
                self.moving_final_tick(front);
            }
            let ms = moving_state(dir, sticky);
            let base = kind::set_dir(if sticky { ids().sticky } else { ids().piston }, "facing", (b & 7) as u8);
            self.set_block_flags(p, ms, fl::SKIP_BE_SIDE_EFFECTS | fl::KNOWN_SHAPE | fl::INVISIBLE);
            self.new_moving(p, base, dir, false, true);
            self.update_neighbors_at(p, kind::block(ms));
            self.update_neighbour_shapes(ms, p, fl::CLIENTS, UPDATE_LIMIT);
            let mut pulled = false;
            if sticky {
                let two = rel_n(p, dir, 2);
                let moving = self.bs(two);
                let mut piece = false;
                if is(moving, ids().moving) {
                    if let Some(m) = self.eng.pistons.map.get(&two) {
                        if m.dir == dir && m.extending {
                            self.moving_final_tick(two);
                            piece = true;
                        }
                    }
                }
                if !piece {
                    let air = registry().info(moving).has(flag::AIR);
                    if a != 1 || air || !self.is_pushable(moving, two, opposite(dir), false, dir) || behavior::push(moving) != Push::Normal && !is_piston_base(moving) {
                        self.remove_block(front, false);
                    } else {
                        pulled = self.move_blocks(p, dir, false, sticky);
                    }
                }
            } else {
                self.remove_block(front, false);
            }
            self.play(p, "block.piston.contract", "piston.in", 0.5, fastrand::f32() * 0.15 + 0.6);
            self.game_event_at(GameEvent::BlockDeactivate, p, GameCtx::block(ms));
            if !pulled {
                self.piston_arm(p, sticky, 3, 1.0, Vec::new());
            }
        }
        true
    }

    /// `PistonBaseBlock.moveBlocks`.
    fn move_blocks(&mut self, piston: P, dir: u8, extending: bool, sticky: bool) -> bool {
        let arm = rel(piston, dir);
        if !extending && is(self.bs(arm), ids().head) {
            self.set_block_flags(arm, crate::data::generated::AIR, fl::SKIP_BE_SIDE_EFFECTS | fl::KNOWN_SHAPE | fl::INVISIBLE);
        }
        let mut r = Self::mk_resolver(piston, dir, extending);
        if !self.resolve(&mut r) {
            return false;
        }
        // A plugin may stop it (`on-piston`) before anything moves.
        if !self.plugin_piston(piston, dir, extending, &r.to_push) {
            return false;
        }
        // `deleteAfterMove` is a HashMap<BlockPos, BlockState>: kept in insertion order, then
        // iterated in Java's hash order.
        let mut delete_after: Vec<(P, u16)> = Vec::new();
        let mut shapes = Vec::with_capacity(r.to_push.len());
        for &p in &r.to_push {
            let s = self.bs(p);
            shapes.push(s);
            delete_after.push((p, s));
        }
        let mut to_update: Vec<u16> = Vec::with_capacity(r.to_push.len() + r.to_destroy.len());
        let push_dir = if extending { dir } else { opposite(dir) };
        // (The clients move the blocks they have there.)
        self.tell_bared();
        let stones: Vec<P> = r.to_push.iter().zip(&shapes).filter(|(_, s)| crate::world::buried::rock(**s)).map(|(p, _)| *p).collect();
        let bared = self.world.bared_by(&stones, true);
        self.tell_these(None, bared);
        // Bedrock draws the move from the arm and the blocks it takes along.
        let attached: Vec<P> = r.to_push.iter().rev().copied().collect();
        self.piston_arm(piston, sticky, if extending { 1 } else { 3 }, if extending { 0.0 } else { 1.0 }, attached);
        for i in (0..r.to_destroy.len()).rev() {
            let p = r.to_destroy[i];
            let s = self.bs(p);
            self.drop_block_resources(s, p);
            self.set_block_flags(p, crate::data::generated::AIR, fl::KNOWN_SHAPE | fl::CLIENTS);
            to_update.push(s);
        }
        for i in (0..r.to_push.len()).rev() {
            let from = r.to_push[i];
            let s = self.bs(from);
            let to = rel(from, push_dir);
            delete_after.retain(|(q, _)| *q != to);
            let ms = kind::set_dir(ids().moving, "facing", dir);
            self.set_block_flags(to, ms, fl::SKIP_BE_SIDE_EFFECTS | fl::MOVE_BY_PISTON | fl::INVISIBLE);
            self.new_moving(to, shapes[i], dir, extending, false);
            self.tell_bedrock_near(pos_f(to), 64.0, || Event::BedrockMovingBlock { pos: to, moved: shapes[i], piston, expanding: extending });
            to_update.push(s);
        }
        if extending {
            let head = kind::set_str(kind::set_dir(ids().head, "facing", dir), "type", if sticky { "sticky" } else { "normal" });
            let ms = moving_state(dir, sticky);
            delete_after.retain(|(q, _)| *q != arm);
            self.set_block_flags(arm, ms, fl::SKIP_BE_SIDE_EFFECTS | fl::MOVE_BY_PISTON | fl::INVISIBLE);
            self.new_moving(arm, head, dir, true, true);
            self.tell_bedrock_near(pos_f(arm), 64.0, || Event::BedrockPistonHead { pos: arm, state: head });
        }
        let air = crate::data::generated::AIR;
        let mut keys: Vec<P> = delete_after.iter().map(|(p, _)| *p).collect();
        super::redstone::java_hash_order(&mut keys);
        for &p in &keys {
            self.set_block_flags(p, air, fl::MOVE_BY_PISTON | fl::KNOWN_SHAPE | fl::CLIENTS);
        }
        self.world.bared_already(&stones);
        for &p in &keys {
            let old = delete_after.iter().find(|(q, _)| *q == p).map(|(_, s)| *s).unwrap_or(air);
            self.update_indirect_neighbour_shapes(old, p, fl::CLIENTS, UPDATE_LIMIT);
            self.update_neighbour_shapes(air, p, fl::CLIENTS, UPDATE_LIMIT);
            self.update_indirect_neighbour_shapes(air, p, fl::CLIENTS, UPDATE_LIMIT);
        }
        let way = self.set_out(Some(push_dir), None);
        let mut idx = 0;
        for i in (0..r.to_destroy.len()).rev() {
            let s = to_update[idx];
            idx += 1;
            let p = r.to_destroy[i];
            self.affect_neighbors_after_removal(s, p, false);
            self.update_indirect_neighbour_shapes(s, p, fl::CLIENTS, UPDATE_LIMIT);
            self.update_neighbors_way(p, kind::block(s), 6, way);
        }
        for i in (0..r.to_push.len()).rev() {
            let s = to_update[idx];
            idx += 1;
            self.update_neighbors_way(r.to_push[i], kind::block(s), 6, way);
        }
        if extending {
            self.update_neighbors_way(arm, kind::block(ids().head), 6, way);
        }
        true
    }

    /// `MovingPistonBlock.newMovingBlockEntity` + `setBlockEntity`.
    pub(super) fn new_moving(&mut self, p: P, moved: u16, dir: u8, extending: bool, source: bool) {
        self.eng.pistons.put(p, Moving { slot: 0, moved, dir, extending, source, progress: 0.0, progress_o: 0.0, last_ticked: 0 });
        self.show_moving(p);
        self.save_moving(p);
    }

    /// Write a moving block's entity to the chunk (vanilla's `piston` block entity).
    fn save_moving(&mut self, p: P) {
        let Some(m) = self.eng.pistons.map.get(&p) else { return };
        let told = [p[0], p[1], p[2], m.moved as i32, m.dir as i32 | (m.extending as i32) << 8 | (m.source as i32) << 9, m.progress_o.to_bits() as i32];
        self.world.put_block_entity(p[0], p[1], p[2], Compound::later(moving_entity, told));
    }

    /// How far moving blocks are, for the chunks that are saved now.
    pub(super) fn store_moving(&mut self) {
        let under_way: Vec<P> = self.eng.pistons.order.iter().map(|(p, _)| *p).collect();
        for p in under_way {
            if is(self.bs(p), ids().moving) {
                self.save_moving(p);
            }
        }
    }

    /// Pistons that were to go off in the next tick (`Level.blockEvent`) do so now: these
    /// events are not saved.
    pub(super) fn pistons_set_off(&mut self) {
        self.run_block_events();
    }

    /// What a block is that a piston moves to `p` (any other block is itself).
    pub(super) fn moved_block(&self, state: u16, p: P) -> u16 {
        if !is(state, ids().moving) {
            return state;
        }
        self.eng.pistons.map.get(&p).map_or(state, |m| m.moved)
    }

    /// Pick up a moving block whose entity came from disk (a world saved mid-move).
    pub(super) fn adopt_moving(&mut self, p: P) {
        if self.eng.pistons.map.contains_key(&p) {
            return;
        }
        let Some(be) = self.world.block_entity(p[0], p[1], p[2]) else { return };
        let moved = be.get("blockState").and_then(crate::world::chunk::state_of).unwrap_or(crate::data::generated::AIR);
        let dir = be.int("facing").filter(|d| (0..6).contains(d)).map_or(DOWN, |d| d as u8);
        let progress = match be.get("progress") {
            Some(Tag::Float(f)) => *f,
            _ => 0.0,
        };
        let b = |k: &str| matches!(be.get(k), Some(Tag::Byte(v)) if *v != 0);
        let (extending, source) = (b("extending"), b("source"));
        self.eng.pistons.put(p, Moving { slot: 0, moved, dir, extending, source, progress, progress_o: progress, last_ticked: 0 });
        self.show_moving(p);
    }

    /// `PistonMovingBlockEntity.finalTick`.
    pub(super) fn moving_final_tick(&mut self, p: P) {
        let Some(m) = self.eng.pistons.map.get(&p).cloned() else { return };
        if m.progress_o >= 1.0 {
            return;
        }
        self.eng.pistons.remove(p);
        self.show_moving(p);
        self.piston_arm_done(p, &m);
        if is(self.bs(p), ids().moving) {
            let new = if m.source { crate::data::generated::AIR } else { self.update_from_neighbour_shapes(m.moved, p) };
            self.set_and_update(p, new);
            let way = self.set_out(Some(m.push_dir()), None);
            self.neighbor_changed_way(p, kind::block(new), way);
        }
    }

    /// The block at `p` stopped being a moving piston (`LevelChunk.setBlockState`): the
    /// block entity finishes its move first unless the change skips side effects.
    pub(super) fn moving_removed(&mut self, p: P, flags: u32) {
        if flags & fl::SKIP_BE_SIDE_EFFECTS == 0 {
            self.moving_final_tick(p);
        }
        self.eng.pistons.remove(p);
        self.show_moving(p);
    }

    /// The block entity phase for moving blocks (`PistonMovingBlockEntity.tick`).
    pub(super) fn tick_pistons(&mut self) {
        let n = self.eng.pistons.order.len();
        if n == 0 {
            return;
        }
        let mut cache: rustc_hash::FxHashMap<ChunkPos, bool> = Default::default();
        let mut dead = Vec::new();
        let border = self.world.border();
        for i in 0..n {
            let (p, slot) = self.eng.pistons.order[i];
            match self.eng.pistons.map.get(&p) {
                Some(m) if m.slot == slot => {}
                _ => {
                    dead.push(i);
                    continue;
                }
            }
            let cp = ChunkPos::of_block(p[0], p[2]);
            let ticks = *cache.entry(cp).or_insert_with(|| self.chunk_ticks(cp));
            if !ticks || !border.contains_block(p) {
                continue;
            }
            self.tick_moving(p);
        }
        if !dead.is_empty() || self.eng.pistons.order.len() > n {
            let map = &self.eng.pistons.map;
            self.eng.pistons.order.retain(|(p, slot)| map.get(p).is_some_and(|m| m.slot == *slot));
        }
    }

    fn tick_moving(&mut self, p: P) {
        let now = self.game_time();
        let Some(m) = self.eng.pistons.map.get_mut(&p) else { return };
        m.last_ticked = now;
        m.progress_o = m.progress;
        if m.progress_o >= 1.0 {
            let m = self.eng.pistons.remove(p).unwrap();
            self.show_moving(p);
            self.piston_arm_done(p, &m);
            if is(self.bs(p), ids().moving) {
                let mut new = self.update_from_neighbour_shapes(m.moved, p);
                if registry().info(new).has(flag::AIR) {
                    self.set_block_flags(p, m.moved, fl::SKIP_BE_SIDE_EFFECTS | fl::MOVE_BY_PISTON | fl::INVISIBLE | fl::KNOWN_SHAPE);
                    self.update_or_destroy(m.moved, new, p, fl::ALL, UPDATE_LIMIT);
                } else {
                    if kind::get_bool(new, "waterlogged") {
                        new = kind::set_bool(new, "waterlogged", false);
                    }
                    self.set_block_flags(p, new, fl::MOVE_BY_PISTON | fl::CLIENTS | fl::NEIGHBORS);
                    let way = self.set_out(Some(m.push_dir()), None);
                    self.neighbor_changed_way(p, kind::block(new), way);
                }
            }
        } else {
            let before = m.clone();
            let new_progress = m.progress + 0.5;
            self.move_collided_entities(p, &before, new_progress);
            self.move_stuck_entities(p, &before, new_progress);
            let Some(m) = self.eng.pistons.map.get_mut(&p) else { return };
            m.progress = new_progress.min(1.0);
            self.show_moving(p);
        }
    }

    // ---------- entities (PistonMovingBlockEntity.moveCollidedEntities) ----------

    /// The box an entity has now (items, orbs, mobs and players).
    pub(super) fn entity_box_now(&self, id: i32) -> Option<physics::Aabb> {
        self.entities.get(&id).map(|e| e.bb()).or_else(|| self.mobs.list.get(&id).map(|m| m.bb())).or_else(|| self.players.get(&id).map(|p| p.bb()))
    }

    /// The players in `area` that a piston takes along. (Bedrock clients are only told of the
    /// piston, and believed. Who rides goes where its mount does.)
    fn players_in_way(&self, area: &physics::Aabb) -> Vec<(i32, physics::Aabb)> {
        let goes = |p: &&Player| p.snap.edition == Edition::Java && p.gamemode != 3 && p.vehicle.is_none() && p.sleep.bed.is_none() && p.alive();
        self.players.values().filter(goes).map(|p| (p.snap.id, p.bb())).filter(|(_, b)| b.intersects(area)).collect()
    }

    /// `Entity.move` by a piston, for the server's own copy of a player.
    fn piston_moves_player(&mut self, id: i32, d: [f64; 3]) {
        let Some(d) = self.limit_piston_movement(id, d) else { return };
        let Some(p) = self.players.get(&id) else { return };
        let (from, bb, step) = (p.feet(), p.bb(), p.attr(mob::types_gen::attr::STEP_HEIGHT));
        let walls = self.walls_for(p);
        let moved = mob::motion::collide_stepping(&bb, d, step as f32, p.melee.grounded, |area, out| walls.boxes(&bb, area, out));
        if moved == [0.0; 3] {
            return;
        }
        let to = [from[0] + moved[0], from[1] + moved[1], from[2] + moved[2]];
        let Some(p) = self.players.get_mut(&id) else { return };
        p.snap.pos = Pos { x: to[0], y: to[1], z: to[2], ..p.snap.pos };
        if d[1] != 0.0 {
            p.melee.stopped_below = d[1] < 0.0 && moved[1] != d[1];
            p.stands(p.melee.stopped_below, to, moved);
        }
        p.moved = true;
        self.any_moved = true;
    }

    fn entity_on_ground(&self, id: i32) -> bool {
        let own = self.entities.get(&id).map(|e| e.on_ground).or_else(|| self.mobs.list.get(&id).map(|m| m.on_ground));
        own.or_else(|| self.players.get(&id).map(|p| p.on_ground())).unwrap_or(false)
    }

    fn entity_pos_now(&self, id: i32) -> Option<[f64; 3]> {
        self.entities.get(&id).map(|e| e.pos).or_else(|| self.mobs.list.get(&id).map(|m| m.pos)).or_else(|| self.players.get(&id).map(|p| p.feet()))
    }

    /// `moveEntityByPiston`: a block that goes `way` moves it, in the direction `movement`.
    fn move_entity_by_piston(&mut self, way: u8, id: i32, delta: f64, movement: u8) {
        let (dx, dy, dz) = step(movement);
        let world = self.world.clone();
        world.piston_pushes(Some(way));
        let d = [delta * dx as f64, delta * dy as f64, delta * dz as f64];
        if self.players.contains_key(&id) {
            self.piston_moves_player(id, d);
        } else {
            self.piston_move_entity(id, d);
        }
        world.piston_pushes(None);
    }

    /// Tells the world where the block moving to `p` is now, or that there is none any more
    /// (`PistonMovingBlockEntity.getCollisionShape`).
    fn show_moving(&self, p: P) {
        let Some(m) = self.eng.pistons.map.get(&p) else { return self.world.at(ChunkPos::of_block(p[0], p[2])).movers.remove(p) };
        let base = (!m.extending && m.source && is_piston_base(m.moved)).then(|| kind::set_bool(m.moved, "extended", true));
        let block = if m.source {
            // (An arm: the type has no part in its shape.)
            ids().heads[(m.extending != (1.0 - m.progress < 0.25)) as usize][m.dir as usize]
        } else {
            m.moved
        };
        // (An arm that is all the way back is one whole block with its base (`Shapes.or`): whoever
        // stood on the base is inside that now, and nothing holds them up.)
        let whole = base.is_some() && m.progress >= 1.0;
        self.world.at(ChunkPos::of_block(p[0], p[2])).movers.put(
            p,
            Mover {
                way: (m.progress < 1.0).then(|| m.push_dir()),
                still: base.map(|b| if whole { m.moved } else { b }),
                moving: (!whole).then(|| (block, m.dir, m.offset())),
                // (On its way a block leaves no side whole that anything could lean on, but for the
                // one it comes from.)
                holds: if m.progress >= 1.0 { Some(if base.is_some() { m.moved } else { block }) } else { base },
            },
        );
    }

    /// The moving block's collision boxes where the block is now (`moveByPositionAndProgress`).
    fn moving_boxes(p: P, m: &Moving, state: u16) -> Vec<physics::Aabb> {
        Self::boxes_at(p, m.dir, m.offset(), state)
    }

    /// The collision boxes of a block `cur` blocks from `p` in direction `dir`.
    fn boxes_at(p: P, dir: u8, cur: f64, state: u16) -> Vec<physics::Aabb> {
        boxes_off(p, state, dir, cur).map(|[min, max]| physics::Aabb { min, max }).collect()
    }

    /// `getCollisionRelatedBlockState`: a retracting piston's own base moves as a head.
    fn moving_collision_state(m: &Moving) -> u16 {
        if !m.extending && m.source && is_piston_base(m.moved) {
            // (Its type has no part in its shape.)
            ids().heads[(m.progress > 0.25) as usize][facing(m.moved) as usize]
        } else {
            m.moved
        }
    }

    /// `moveCollidedEntities`: entities in the way of the moving block are pushed out in
    /// front of it (and bounced along by slime).
    fn move_collided_entities(&mut self, p: P, m: &Moving, new_progress: f32) {
        let movement = if m.extending { m.dir } else { opposite(m.dir) };
        let dp = (new_progress - m.progress) as f64;
        let boxes = Self::moving_boxes(p, m, Self::moving_collision_state(m));
        if boxes.is_empty() {
            return;
        }
        let mut bounds = boxes[0];
        for b in &boxes[1..] {
            for a in 0..3 {
                bounds.min[a] = bounds.min[a].min(b.min[a]);
                bounds.max[a] = bounds.max[a].max(b.max[a]);
            }
        }
        let area = minmax(&movement_area(&bounds, movement, dp), &bounds);
        let mut found = self.entities_in_box(&area);
        found.extend(self.players_in_way(&area));
        if found.is_empty() {
            return;
        }
        let bounce = is(m.moved, ids().slime);
        let (sx, sy, sz) = step(movement);
        for (id, _) in found {
            if bounce {
                if let Some(mut v) = self.entity_velocity(id) {
                    match movement >> 1 {
                        0 => v[1] = sy as f64,
                        1 => v[2] = sz as f64,
                        _ => v[0] = sx as f64,
                    }
                    // (Mobs and vehicles: nobody hears of it before their next update.)
                    match self.mobs.list.get_mut(&id).filter(|m| m.ty != mob::types_gen::id::SHULKER) {
                        Some(m) => m.vel = v,
                        None => self.set_entity_velocity(id, v),
                    }
                }
            }
            let Some(ebb) = self.entity_box_now(id) else { continue };
            let mut delta: f64 = 0.0;
            for b in &boxes {
                let mb = movement_area(b, movement, dp);
                if mb.intersects(&ebb) {
                    delta = delta.max(get_movement(&mb, movement, &ebb));
                    if delta >= dp {
                        break;
                    }
                }
            }
            if delta > 0.0 {
                let delta = delta.min(dp) + 0.01;
                self.move_entity_by_piston(movement, id, delta, movement);
                if !m.extending && m.source {
                    self.fix_entity_within_piston_base(p, id, movement, dp);
                }
            }
        }
    }

    /// `fixEntityWithinPistonBase`: a retracting arm leaves nothing stuck inside its base.
    fn fix_entity_within_piston_base(&mut self, p: P, id: i32, direction: u8, dp: f64) {
        let Some(ebb) = self.entity_box_now(id) else { return };
        let bx = physics::Aabb { min: [p[0] as f64, p[1] as f64, p[2] as f64], max: [p[0] as f64 + 1.0, p[1] as f64 + 1.0, p[2] as f64 + 1.0] };
        if !ebb.intersects(&bx) {
            return;
        }
        let opp = opposite(direction);
        let delta = get_movement(&bx, opp, &ebb) + 0.01;
        let inter = physics::Aabb { min: [0, 1, 2].map(|a| ebb.min[a].max(bx.min[a])), max: [0, 1, 2].map(|a| ebb.max[a].min(bx.max[a])) };
        let delta_inter = get_movement(&bx, opp, &inter) + 0.01;
        if (delta - delta_inter).abs() < 0.01 {
            let delta = delta.min(dp) + 0.01;
            self.move_entity_by_piston(direction, id, delta, opp);
        }
    }

    /// `moveStuckEntities`: entities standing on a honey block moving sideways go with it.
    fn move_stuck_entities(&mut self, p: P, m: &Moving, new_progress: f32) {
        if !is(m.moved, ids().honey) {
            return;
        }
        let movement = if m.extending { m.dir } else { opposite(m.dir) };
        if movement < 2 {
            return;
        }
        let reg = registry();
        let top = reg.shapes[reg.info(m.moved).shape as usize].iter().map(|b| b[4] as f64).fold(0.0, f64::max);
        let cur = m.offset();
        let (dx, dy, dz) = step(m.dir);
        let o = [p[0] as f64 + cur * dx as f64, p[1] as f64 + cur * dy as f64, p[2] as f64 + cur * dz as f64];
        let aabb = physics::Aabb { min: [o[0], o[1] + top, o[2]], max: [o[0] + 1.0, o[1] + 1.5000010000000001, o[2] + 1.0] };
        let dp = (new_progress - m.progress) as f64;
        let mut found = self.entities_in_box(&aabb);
        found.extend(self.players_in_way(&aabb));
        let stuck: Vec<i32> = found
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| {
                // `matchesStickyCritera`: on the ground, and standing on this block or with
                // its centre over the box.
                let Some(pos) = self.entity_pos_now(id) else { return false };
                let support = self.entities.get(&id).map_or_else(|| self.mobs.list.get(&id).and_then(|m| m.support), |e| e.support);
                let supported = support == Some(p);
                self.entity_on_ground(id) && (supported || (pos[0] >= aabb.min[0] && pos[0] <= aabb.max[0] && pos[2] >= aabb.min[2] && pos[2] <= aabb.max[2]))
            })
            .collect();
        for id in stuck {
            self.move_entity_by_piston(movement, id, dp, movement);
        }
    }

    // ---------- PistonHeadBlock ----------

    fn head_fitting_base(head: u16, base: u16) -> bool {
        let want = if kind::value(head, "type") == Some("sticky") { ids().sticky } else { ids().piston };
        is(base, want) && kind::get_bool(base, "extended") && facing(base) == facing(head)
    }

    fn head_can_survive(&self, head: u16, p: P) -> bool {
        let base = self.bs(rel(p, opposite(facing(head))));
        Self::head_fitting_base(head, base) || is(base, ids().moving) && facing(base) == facing(head)
    }

    /// `PistonHeadBlock.updateShape`.
    pub(super) fn head_update_shape(&mut self, state: u16, p: P, dir: u8) -> u16 {
        if opposite(dir) == facing(state) && !self.head_can_survive(state, p) {
            return crate::data::generated::AIR;
        }
        state
    }

    /// `PistonHeadBlock.neighborChanged`: passes the update on to the base.
    pub(super) fn head_neighbor_changed(&mut self, state: u16, p: P, block: u16, way: Way) {
        if self.head_can_survive(state, p) {
            let back = opposite(facing(state));
            self.neighbor_changed_way(rel(p, back), block, way.map(|o| o.with_front(back)));
        }
    }

    /// `PistonHeadBlock.affectNeighborsAfterRemoval`: the base goes too.
    pub(super) fn head_after_removal(&mut self, state: u16, p: P) {
        let bp = rel(p, opposite(facing(state)));
        if Self::head_fitting_base(state, self.bs(bp)) {
            self.destroy_block_world(bp, true, UPDATE_LIMIT);
        }
    }

    /// `PistonHeadBlock.playerWillDestroy`: a creative player breaking the head breaks the
    /// base without drops.
    pub(super) fn head_player_will_destroy(&mut self, state: u16, p: P) {
        let bp = rel(p, opposite(facing(state)));
        if Self::head_fitting_base(state, self.bs(bp)) {
            self.destroy_block_world(bp, false, UPDATE_LIMIT);
        }
    }

    /// Bedrock draws the piston arm from the piston's block actor (state 0 retracted,
    /// 1 extending, 2 extended, 3 retracting; progress is how far out the arm is). As
    /// Mojang's server does, it says when a move begins, with the blocks that go along
    /// (`attached`, the farthest first), and when it is done: the client moves the arm.
    fn piston_arm(&mut self, p: P, sticky: bool, state: u8, progress: f32, attached: Vec<P>) {
        self.tell_bedrock_near(pos_f(p), 64.0, || Event::PistonArm { x: p[0], y: p[1], z: p[2], sticky, state, progress, attached });
    }

    /// A piston's own moving block (the arm or the base) has arrived.
    fn piston_arm_done(&mut self, p: P, m: &Moving) {
        if !m.source {
            return;
        }
        let base = if m.extending { rel(p, opposite(m.dir)) } else { p };
        let sticky = if m.extending { kind::value(m.moved, "type") == Some("sticky") } else { is(m.moved, ids().sticky) };
        let (state, progress) = if m.extending { (2, 1.0) } else { (0, 0.0) };
        self.piston_arm(base, sticky, state, progress, Vec::new());
    }

    /// Dispatch for the piston kinds from the redstone/neighbour hooks.
    pub(super) fn piston_neighbor_changed(&mut self, k: Kind, state: u16, p: P, block: u16, way: Way) {
        match k {
            Kind::Piston => self.piston_check_if_extend(state, p),
            Kind::PistonHead => self.head_neighbor_changed(state, p, block, way),
            _ => {}
        }
    }

    pub(super) fn piston_on_place(&mut self, state: u16, p: P, old: u16) {
        if kind::block(old) != kind::block(state) && !self.eng.pistons.map.contains_key(&p) {
            self.piston_check(state, p, self.eng.fill_ends.unwrap_or(p));
        }
    }
}

/// `PistonMath.getMovementArea`: the slab a box sweeps moving `amount` towards `dir`.
fn movement_area(b: &physics::Aabb, dir: u8, amount: f64) -> physics::Aabb {
    let positive = matches!(dir, UP | SOUTH | EAST);
    let delta = if positive { amount } else { -amount };
    let (lo, hi) = (delta.min(0.0), delta.max(0.0));
    let mut out = *b;
    let axis = match dir >> 1 {
        0 => 1,
        1 => 2,
        _ => 0,
    };
    let edge = if positive { b.max[axis] } else { b.min[axis] };
    out.min[axis] = edge + lo;
    out.max[axis] = edge + hi;
    out
}

/// `AABB.minmax`: the box around both.
fn minmax(a: &physics::Aabb, b: &physics::Aabb) -> physics::Aabb {
    physics::Aabb { min: [0, 1, 2].map(|i| a.min[i].min(b.min[i])), max: [0, 1, 2].map(|i| a.max[i].max(b.max[i])) }
}

/// `getMovement`: how far `b` must move along `dir` to leave `outside`.
fn get_movement(outside: &physics::Aabb, dir: u8, b: &physics::Aabb) -> f64 {
    match dir {
        EAST => outside.max[0] - b.min[0],
        WEST => b.max[0] - outside.min[0],
        DOWN => b.max[1] - outside.min[1],
        SOUTH => outside.max[2] - b.min[2],
        NORTH => b.max[2] - outside.min[2],
        _ => outside.max[1] - b.min[1],
    }
}
