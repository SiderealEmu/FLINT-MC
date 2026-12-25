//! Redstone dust that knows its neighbours.
//!
//! In vanilla a wire whose power changes tells the six neighbours of itself and of its six
//! neighbours: 42 notices, one after another. Each wire that hears of it works out its power anew,
//! for which it asks some 40 blocks around it, and if that differs it tells its own 42. A field of 64
//! wires that goes on or off comes to thousands of changes that way, nearly all of them undone
//! again before the tick is over.
//!
//! What may be seen of that is the order in which other blocks (a repeater, a piston) hear, and how
//! much power there is at that moment; then what each wire ends with. That is kept to the letter.
//! But what a wire has to ask is always the same until somebody builds something there. So each
//! wire that is told of anything gets a `Node`, which holds
//!
//! - the wires its power may come from, and whether anything else could give it some,
//! - who of its 42 neighbours does anything at all when told (air and stone do not), in order,
//! - who does anything when it only changes its power beside it (an observer that looks at it).
//!
//! A change then runs from node to node in vanilla's order (`Frame`: how far a wire has got with
//! telling), without a look at the world, which is only brought up to date before somebody else is
//! told, and in the end.
//!
//! Where nobody else listens at all, the order cannot be seen, and there is only one way for the
//! powers to come to rest: each wire has what it is given or one less than the strongest wire that
//! feeds it. So when such a field takes long, it is worked out at once (`Sim::dust_settle`).
//!
//! A change of blocks that is more than power going on or off (`kind::only_power`) makes the nodes
//! nearby look again.

use super::redstone::{SIDE_NONE, java_hash_order, wire_side};
use super::update::*;
use super::*;
use crate::data::behavior;
use crate::game::kind::{self, Kind};
use crate::world::over;
use rustc_hash::FxHashMap;

/// In place of a node: somebody who is told in the usual way.
const CALL: u32 = u32::MAX;
/// How far from a wire a block may be that its node rests on.
const REACH: i32 = 3;
/// What a wire does after a change, by numbers: it tells the wires diagonally below and above of its
/// shape (`updateIndirectNeighbourShapes`), its neighbours, the diagonal ones again, and then all
/// 42 of its power.
const SIDES: u8 = 8;
const AGAIN: u8 = 14;
const NOTICES: u8 = 22;
/// After so many changes in a row it is time to see whether the field can be worked out at once.
const LONG: u32 = 24;
/// The largest field that is. (In vanilla a chain of updates breaks off after a million, which these
/// never come near.)
const FIELD: usize = 128;
/// So many wires are remembered.
const MOST: usize = 1 << 16;
/// For so many ticks they are when no dust changes.
const REMEMBERED: u64 = 1200;

/// Properties of a node.
const LOOKED: u8 = 1;
/// Its `tells` are known.
const TIED: u8 = 2;
/// It is a wire on firm ground, and nothing around it is in motion.
const SOUND: u8 = 4;
/// Something else than a wire may give it power.
const FED: u8 = 8;

struct Node {
    pos: P,
    /// Changes whenever what it rests on does.
    age: u32,
    /// The thought that knows that it rests on what is around it.
    noted: u32,
    has: u8,
    /// The state here, and the one in the world, as of `seen`.
    state: u16,
    real: u16,
    seen: u32,
    /// It is right as things are since this many changes.
    right: u64,
    /// What others than wires give it, as of `heard`.
    given: i32,
    heard: u64,
    /// The directions from which a neighbour's change of shape would change nothing here.
    settled: u8,
    /// Which wires there are diagonally below and above (see `SIDES`).
    diagonal: u8,
    /// Its place and its neighbours in the order in which their neighbours are told: 0, or a
    /// direction and one.
    order: [u8; 7],
    feeds: Vec<u32>,
    /// The wires it feeds.
    fed: Vec<u32>,
    /// Who does something when told: which of the steps it is, and the node.
    tells: Vec<(u8, u32)>,
    /// Its place in the field that is worked out.
    here: u32,
}

/// A wire that is telling others of its change.
#[derive(Clone, Copy)]
struct Frame {
    node: u32,
    age: u32,
    /// The next of the node's `tells`, and which step that is at least.
    at: u16,
    step: u8,
    diagonal: u8,
    state: u16,
}

/// The wires of a level, as far as anything has changed there.
#[derive(Default)]
pub struct Dust {
    /// Everything goes the usual way (tests compare the two).
    #[cfg(test)]
    pub never: bool,
    /// Which world this is about.
    world: usize,
    nodes: Vec<Node>,
    at: FxHashMap<P, u32>,
    /// The nodes that rest on something in a cube of 8 x 8 x 8 blocks.
    near: FxHashMap<u64, Vec<u32>>,
    frames: Vec<Frame>,
    /// The nodes whose state the world does not have yet.
    unwritten: Vec<u32>,
    /// Grows when some node has to look again.
    moved: u32,
    /// Grows with every change of power here, and when anything may have changed elsewhere.
    changes: u64,
    /// Grows when anything may have changed elsewhere.
    others: u64,
    /// States seen at an earlier time are read again.
    epoch: u32,
    /// The thought this is (a level's own simulation has only one that never ends).
    thought: u32,
    /// How many of the world's changes are taken into account, and of those that are more than power.
    known: u64,
    known_built: u64,
    /// In a helper: the same for the real world, as of the beginning of the thought.
    known_before: (u64, u64),
    /// What the last thought has built, which nobody else knows of.
    built: Vec<P>,
    /// Changes in a row since the first one, and after how many it is time to look.
    run: u32,
    look_at: u32,
    used: u64,
    field: Vec<u32>,
    levels: [Vec<u32>; 16],
    mark: u32,
}

/// How a wire is after it was asked.
enum Now {
    Same,
    Other(i32),
    /// That is for the usual way.
    Ask,
}

impl Dust {
    fn forget_all(&mut self) {
        self.nodes = Vec::new();
        self.at = Default::default();
        self.near = Default::default();
        self.unwritten.clear();
        self.frames.clear();
        self.built.clear();
        self.epoch += 1;
        self.moved += 1;
    }

    /// What others give may be another power, and the wires' states too. (A comparator's signal
    /// changes without its block doing so.)
    fn anything_may_have_changed(&mut self) {
        self.others += 1;
        self.changes += 1;
    }

    /// The chain of updates is over (or was broken off).
    pub(super) fn stop(&mut self) {
        self.frames.clear();
    }

    /// The state there is another one now.
    fn changed_at(&mut self, p: P) {
        if let Some(&n) = self.at.get(&p) {
            self.nodes[n as usize].seen = self.epoch.wrapping_sub(1);
        }
    }

    /// Take into account what has changed in the real world after the first `known` changes.
    fn follow_world(&mut self, world: &World, known: (u64, u64), now: (u64, u64)) {
        if now.0 - known.0 > 64 {
            self.epoch += 1;
        } else {
            match world.blocks_changed_since(known.0) {
                Some(changed) => changed.for_each(|p| self.changed_at(p)),
                None => self.epoch += 1,
            }
        }
        if now.1 != known.1 {
            match world.blocks_built_since(known.1) {
                Some(built) => built.for_each(|p| self.built_at(p)),
                None => self.all_look_again(),
            }
        }
    }

    /// The node of a place. (Whether there is a wire comes out when it looks.)
    fn node(&mut self, pos: P) -> u32 {
        if let Some(&n) = self.at.get(&pos) {
            return n;
        }
        let n = self.nodes.len() as u32;
        self.nodes.push(Node {
            pos,
            age: 0,
            noted: 0,
            has: 0,
            state: 0,
            real: 0,
            seen: self.epoch.wrapping_sub(1),
            right: u64::MAX,
            given: 0,
            heard: u64::MAX,
            settled: 0,
            diagonal: 0,
            order: [0; 7],
            feeds: Vec::new(),
            fed: Vec::new(),
            tells: Vec::new(),
            here: 0,
        });
        self.at.insert(pos, n);
        cubes_round(pos, |c| self.near.entry(over::cube(c)).or_default().push(n));
        n
    }

    /// Something was built at `p`, or has moved.
    fn built_at(&mut self, p: P) {
        let Some(near) = self.near.get(&over::cube(p)) else { return };
        for &n in near {
            let node = &mut self.nodes[n as usize];
            if node.has != 0 && (0..3).all(|i| (node.pos[i] - p[i]).abs() <= REACH) {
                node.has = 0;
                node.age += 1;
                self.moved += 1;
            }
        }
    }

    fn all_look_again(&mut self) {
        for node in &mut self.nodes {
            node.has = 0;
            node.age += 1;
        }
        self.moved += 1;
    }
}

/// A place in each cube of 8 x 8 x 8 blocks that lies within reach.
fn cubes_round(p: P, mut f: impl FnMut(P)) {
    let ends = |v: i32| [(v - REACH) >> 3, (v + REACH) >> 3];
    let [xs, ys, zs] = p.map(ends);
    for x in xs[0]..=xs[1] {
        for y in ys[0]..=ys[1] {
            for z in zs[0]..=zs[1] {
                f([x << 3, y << 3, z << 3]);
            }
        }
    }
}

/// What a block is to the wires around it.
#[derive(Clone, Copy, Default)]
pub(super) struct Part {
    /// Does nothing when a neighbour tells it of a change (`exec_neighbor_changed`).
    pub deaf: bool,
    /// Never gives power.
    mute: bool,
    /// Does nothing when the wire beside it changes its power and no more (`update_shape`).
    still: bool,
    /// What it is may change without the block changing.
    pub odd: bool,
}

pub(super) fn part(state: u16) -> Part {
    static T: std::sync::OnceLock<Vec<Part>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        (0..r.blocks.len()).map(|b| if r.is_custom(r.blocks[b].default) { Part::default() } else { part_of(b as u16, r.blocks[b].default) }).collect()
    })[kind::block(state) as usize]
}

fn part_of(block: u16, state: u16) -> Part {
    use Kind::*;
    let k = kind::of(state);
    let class = crate::data::items::block_extra(block).class;
    let plain = || super::interact::ib(state) == super::interact::Ib::None && matches!(class, "Block" | "RotatedPillarBlock" | "IceBlock" | "HalfTransparentBlock" | "TransparentBlock" | "StainedGlassBlock");
    // (Whether it is snowy: a wire is no snow.)
    let ground = || matches!(class, "GrassBlock" | "MyceliumBlock" | "SnowyBlock");
    Part {
        deaf: match k {
            Air | RedstoneBlock | Lever | Button | PressurePlate | WeightedPlate | Observer | TrappedChest | Target | Lectern | DaylightDetector | TripwireHook | Tripwire | RedstoneOre | LightningRod | SculkSensor | BubbleColumn => true,
            Other => !super::update::hears(state),
            _ => false,
        },
        mute: match k {
            Wire | Air | Lamp | NoteBlock | Door | TrapDoor | FenceGate | CopperBulb | Tripwire | RedstoneOre | Tnt | Bell | Piston | PistonHead | Dispenser | Dropper | Crafter | Hopper | PoweredRail | Rail | Shelf | Liquid | BubbleColumn => true,
            Other => !behavior::signal_source(state) && registry().blocks[block as usize].name != "test_block",
            _ => false,
        },
        still: match k {
            Air | RedstoneBlock | Lamp | Target | CopperBulb | Dispenser | Dropper | Hopper | Piston => true,
            Other => plain() || ground(),
            _ => false,
        },
        odd: k == MovingPiston || class.contains("ShulkerBox"),
    }
}

/// Whether a block does nothing when a wire, a diode or an observer in direction `dir` of it
/// changes its power.
pub(super) fn stays_still(state: u16, dir: u8) -> bool {
    match kind::of(state) {
        Kind::Observer => kind::facing(state) != Some(dir),
        // (One that comes in from the side might lock it.)
        Kind::Repeater => dir >= 2 && kind::facing(state).is_some_and(|f| axis(f) == axis(dir)),
        Kind::Comparator | Kind::RedTorch => dir != DOWN,
        Kind::RedWallTorch => kind::facing(state).is_some_and(|f| opposite(dir) != f),
        Kind::Other if dir == UP && kind::get_bool(state, "snowy") => false,
        _ => part(state).still,
    }
}

impl Sim {
    /// Take into account what has changed in the world since the last time.
    #[inline]
    fn dust_follow(&mut self) {
        let thinks = self.helper.is_some();
        let now = if thinks { over::changes() } else { self.world.changes_and_built() };
        let d = &mut self.eng.dust;
        if (d.known, d.known_built) != now || d.world != Arc::as_ptr(&self.world) as usize {
            self.dust_catch_up(now);
        }
    }

    #[cold]
    fn dust_catch_up(&mut self, now: (u64, u64)) {
        let world = Arc::as_ptr(&self.world) as usize;
        let d = &mut self.eng.dust;
        if d.world != world || d.nodes.len() > MOST && d.frames.is_empty() {
            d.forget_all();
            d.world = world;
        } else if self.helper.is_some() {
            over::changed_since(d.known, |(p, built)| {
                d.changed_at(p);
                if built {
                    d.built_at(p);
                    d.built.push(p);
                }
            });
        } else {
            d.follow_world(&self.world, (d.known, d.known_built), now);
        }
        (d.known, d.known_built) = now;
    }

    /// In a helper: another thought begins, about the world as it is now.
    pub(super) fn dust_thinks_anew(&mut self) {
        let world = Arc::as_ptr(&self.world) as usize;
        let now = self.world.changes_and_built();
        let d = &mut self.eng.dust;
        if d.world != world || d.nodes.len() > MOST || self.tick.saturating_sub(d.used) > REMEMBERED {
            d.forget_all();
            d.world = world;
        } else {
            // What the last thought has built was never built.
            for p in std::mem::take(&mut d.built) {
                d.built_at(p);
            }
            d.follow_world(&self.world, d.known_before, now);
        }
        d.known_before = now;
        d.frames.clear();
        d.unwritten.clear();
        d.epoch += 1;
        d.thought += 1;
        d.used = self.tick;
        (d.known, d.known_built) = (0, 0);
    }

    /// Nothing has happened to dust for a while: what is known of it goes.
    pub(super) fn dust_rests(&mut self) {
        let d = &mut self.eng.dust;
        if !d.nodes.is_empty() && self.tick.saturating_sub(d.used) > REMEMBERED {
            d.forget_all();
        }
    }

    /// A wire is told of a change beside it. Whether that is done with.
    pub(super) fn dust_hears(&mut self, p: P, state: u16) -> bool {
        #[cfg(test)]
        if self.eng.dust.never {
            return false;
        }
        if !self.eng.upd.nothing_added() || self.plugins.hear_changes().is_some_and(|h| h.dust) || self.debug.wants(debug_views::UPDATES) {
            return false;
        }
        self.dust_follow();
        self.eng.dust.anything_may_have_changed();
        self.eng.dust.used = self.tick;
        let n = self.eng.dust.node(p);
        let power = match self.dust_ask(n) {
            Now::Same => return self.eng.dust.nodes[n as usize].state == state,
            Now::Ask => return false,
            Now::Other(v) => v,
        };
        if self.eng.dust.nodes[n as usize].state != state {
            return false;
        }
        let base = self.eng.dust.frames.len();
        (self.eng.dust.run, self.eng.dust.look_at) = (0, LONG);
        if !self.dust_change(n, power, base) {
            return false;
        }
        let done = self.dust_run(base);
        self.dust_write();
        if !done {
            let moved = self.eng.dust.moved;
            self.eng.upd.go_on(Upd::Dust { base: base as u32, moved });
        }
        true
    }

    /// The wires from `base` on go on telling: the next one to be told is no wire, or not sure of
    /// itself. Whether there is more to do.
    pub(super) fn dust_goes_on(&mut self, base: usize, moved: &mut u32) -> bool {
        loop {
            self.dust_follow();
            let d = &mut self.eng.dust;
            d.anything_may_have_changed();
            if d.moved != *moved {
                if d.frames[base..].iter().any(|f| d.nodes[f.node as usize].age != f.age) {
                    self.dust_hands_over(base);
                    return false;
                }
                *moved = d.moved;
            }
            (d.run, d.look_at) = (0, LONG);
            let done = self.dust_run(base);
            self.dust_write();
            if done {
                return false;
            }
            let d = &mut self.eng.dust;
            let f = d.frames.last_mut().expect("somebody is telling");
            let node = &d.nodes[f.node as usize];
            let (step, p, state, order) = (node.tells[f.at as usize].0, node.pos, f.state, node.order);
            f.at += 1;
            f.step = step + 1;
            match step {
                NOTICES.. => {
                    let (src, dir) = ((step - NOTICES) / 6, (step - NOTICES) % 6);
                    let q = rel(source(p, order[src as usize]), UPDATE_ORDER[dir as usize]);
                    let there = self.bs(q);
                    self.exec_neighbor_changed(there, q, kind::block(state), None, false);
                }
                SIDES..AGAIN => {
                    let dir = SHAPE_ORDER[(step - SIDES) as usize];
                    self.exec_shape_update(opposite(dir), rel(p, dir), p, state, fl::CLIENTS, UPDATE_LIMIT - 1);
                }
                _ => {
                    let (dir, q, beside) = diagonal(p, step % AGAIN);
                    let there = self.bs(beside);
                    self.exec_shape_update(opposite(dir), q, beside, there, fl::CLIENTS, UPDATE_LIMIT - 1);
                }
            }
            if !self.eng.upd.nothing_added() || self.helper.is_some() && over::spoiled() {
                return true;
            }
        }
    }

    /// Something was built where wires are telling of their changes: they go on in the usual way.
    fn dust_hands_over(&mut self, base: usize) {
        let mut left = self.eng.dust.frames.split_off(base);
        while let Some(f) = left.pop() {
            let node = &self.eng.dust.nodes[f.node as usize];
            let (p, order) = (node.pos, node.order);
            let block = kind::block(f.state);
            for step in f.step..NOTICES {
                let shape = if (SIDES..AGAIN).contains(&step) {
                    let dir = SHAPE_ORDER[(step - SIDES) as usize];
                    Some((dir, rel(p, dir), p, f.state))
                } else {
                    let (dir, q, beside) = diagonal(p, step % AGAIN);
                    (f.diagonal >> (step % AGAIN) & 1 != 0).then(|| (dir, q, beside, self.bs(beside)))
                };
                if let Some((dir, pos, npos, nstate)) = shape {
                    self.eng.upd.go_on(Upd::Shape { dir: opposite(dir), nstate, pos, npos, flags: fl::CLIENTS, limit: UPDATE_LIMIT - 1 });
                }
            }
            let step = f.step.max(NOTICES) - NOTICES;
            for src in step / 6..7 {
                let idx = if src == step / 6 { step % 6 } else { 0 };
                self.eng.upd.go_on(Upd::Multi { src: source(p, order[src as usize]), block, way: None, skip: 6, idx });
            }
        }
    }

    /// Tell wire after wire until somebody else is to be told (false), or all have been.
    fn dust_run(&mut self, base: usize) -> bool {
        loop {
            let d = &mut self.eng.dust;
            if d.frames.len() == base {
                return true;
            }
            let f = d.frames.last_mut().expect("there are some");
            let tells = &d.nodes[f.node as usize].tells;
            // Those who have been right since the last change still are.
            while let Some(&(_, n)) = tells.get(f.at as usize)
                && n != CALL
                && d.nodes[n as usize].right == d.changes
            {
                f.at += 1;
            }
            let Some(&(step, n)) = tells.get(f.at as usize) else {
                d.frames.pop();
                continue;
            };
            f.step = step;
            if n == CALL {
                return false;
            }
            match self.dust_ask(n) {
                Now::Same => self.eng.dust.frames.last_mut().expect("it is telling").at += 1,
                Now::Ask => return false,
                Now::Other(v) => {
                    let last = self.eng.dust.frames.len() - 1;
                    if !self.dust_change(n, v, base) {
                        return false;
                    }
                    if let Some(f) = self.eng.dust.frames.get_mut(last) {
                        f.at += 1;
                        f.step = step + 1;
                    }
                }
            }
        }
    }

    /// What the wire should have.
    fn dust_ask(&mut self, n: u32) -> Now {
        let d = &self.eng.dust;
        let node = &d.nodes[n as usize];
        if node.right == d.changes && node.has & LOOKED != 0 {
            return Now::Same;
        }
        if node.has & LOOKED == 0 || self.helper.is_some() && node.noted != d.thought {
            self.dust_looks(n);
        }
        let node = &self.eng.dust.nodes[n as usize];
        if node.has & SOUND == 0 {
            return Now::Ask;
        }
        let given = if node.has & FED == 0 { 0 } else { self.dust_given(n) };
        let mut best = 0;
        if given < 15 {
            for i in 0..self.eng.dust.nodes[n as usize].feeds.len() {
                let f = self.eng.dust.nodes[n as usize].feeds[i];
                best = best.max(kind::power(self.dust_state(f)));
            }
        }
        let target = given.max(best - 1);
        if kind::power(self.dust_state(n)) == target {
            let d = &mut self.eng.dust;
            d.nodes[n as usize].right = d.changes;
            return Now::Same;
        }
        Now::Other(target)
    }

    /// What others than wires give it.
    fn dust_given(&mut self, n: u32) -> i32 {
        let d = &self.eng.dust;
        let node = &d.nodes[n as usize];
        if node.heard == d.others {
            return node.given;
        }
        let given = self.wire_block_signal(node.pos);
        let d = &mut self.eng.dust;
        let node = &mut d.nodes[n as usize];
        (node.given, node.heard) = (given, d.others);
        given
    }

    #[inline]
    fn dust_state(&mut self, n: u32) -> u16 {
        let d = &self.eng.dust;
        let node = &d.nodes[n as usize];
        if node.seen == d.epoch {
            return node.state;
        }
        let state = self.bs(node.pos);
        let d = &mut self.eng.dust;
        let node = &mut d.nodes[n as usize];
        (node.state, node.real, node.seen) = (state, state, d.epoch);
        state
    }

    /// The wire gets another power, and begins to tell. False: that has to go the usual way.
    fn dust_change(&mut self, n: u32, power: i32, base: usize) -> bool {
        if self.eng.dust.nodes[n as usize].has & TIED == 0 {
            self.dust_ties(n);
        }
        let node = &self.eng.dust.nodes[n as usize];
        let more = 2 * node.diagonal.count_ones() + 6 + 7;
        let most = self.knows().map_or_else(|| self.cmd.admin.settings.max_chained_neighbor_updates, |s| s.chain_limit) as i64;
        if !self.eng.upd.takes(more, most) {
            return false;
        }
        let d = &mut self.eng.dust;
        let node = &mut d.nodes[n as usize];
        if node.state == node.real {
            d.unwritten.push(n);
        }
        node.state = kind::with_power(node.state, power);
        d.changes += 1;
        // It is as it should be until something else changes.
        node.right = d.changes;
        d.frames.push(Frame { node: n, age: node.age, at: 0, step: 0, diagonal: node.diagonal, state: node.state });
        d.run += 1;
        if d.run >= d.look_at && !(0..1_000_000).contains(&most) {
            d.look_at = d.look_at.saturating_mul(4);
            self.dust_settle(base);
        }
        true
    }

    /// The world gets what has changed here.
    fn dust_write(&mut self) {
        let mut list = std::mem::take(&mut self.eng.dust.unwritten);
        for &n in &list {
            let node = &self.eng.dust.nodes[n as usize];
            let (p, was, state) = (node.pos, node.real, node.state);
            if was == state {
                continue;
            }
            let noted = self.before_change(p, state);
            let prev = self.world.set_block(p[0], p[1], p[2], state);
            debug_assert_eq!(prev, Some(was), "the wire at {p:?}");
            if let Some(held) = noted {
                self.changed(p, was, state, held);
            }
            self.mark_changed(p);
            self.eng.dust.nodes[n as usize].real = state;
        }
        list.clear();
        let now = if self.helper.is_some() { over::changes() } else { self.world.changes_and_built() };
        let d = &mut self.eng.dust;
        d.unwritten = list;
        // (Only these, and they were power alone.)
        d.known = now.0;
        debug_assert_eq!(d.known_built, now.1);
    }

    /// See what is around a wire.
    #[inline(never)]
    fn dust_looks(&mut self, n: u32) {
        let d = &mut self.eng.dust;
        let (p, thought) = (d.nodes[n as usize].pos, d.thought);
        d.nodes[n as usize].noted = thought;
        if self.helper.is_some() {
            cubes_round(p, over::rests_on);
        }
        if self.eng.dust.nodes[n as usize].has & LOOKED != 0 {
            return;
        }
        let mut feeds = std::mem::take(&mut self.eng.dust.nodes[n as usize].feeds);
        feeds.clear();
        let state = self.dust_state(n);
        let (mut has, mut settled, mut around) = (LOOKED, 0, [0; 6]);
        let wire = kind::block(state);
        if kind::of(state) == Kind::Wire {
            let mut odd = false;
            let mut fed = false;
            for d in ALL_DIRS {
                let q = rel(p, d);
                let s = self.bs(q);
                around[d as usize] = s;
                odd |= part(s).odd;
                fed |= !part(s).mute;
            }
            let covered = conductor(around[UP as usize]);
            for d in ALL_DIRS {
                let (q, s) = (rel(p, d), around[d as usize]);
                let conducts = conductor(s);
                for e in ALL_DIRS {
                    if e == opposite(d) {
                        continue;
                    }
                    let t = self.bs(rel(q, e));
                    odd |= part(t).odd;
                    fed |= conducts && !part(t).mute;
                    if d >= 2 && kind::block(t) == wire && (e == UP && conducts && !covered || e == DOWN && !conducts) {
                        feeds.push(self.eng.dust.node(rel(q, e)));
                    }
                }
                if d >= 2 && kind::block(s) == wire {
                    feeds.push(self.eng.dust.node(q));
                }
            }
            if !odd {
                for dir in HORIZONTAL {
                    settled |= ((self.wire_update_shape(state, p, dir, state) == state) as u8) << dir;
                }
                settled |= ((self.wire_connection_state(state, p) == state) as u8) << UP;
                has |= if fed { FED } else { 0 };
                has |= if Sim::wire_can_survive_on(around[DOWN as usize]) { SOUND } else { 0 };
            }
        }
        let node = &mut self.eng.dust.nodes[n as usize];
        (node.has, node.settled, node.feeds) = (has, settled, feeds);
        (node.right, node.heard) = (u64::MAX, u64::MAX);
    }

    /// Whether the wire at `q` has the shape it should, so that a change in direction `dir` of it is
    /// nothing to it.
    fn dust_is_settled(&mut self, q: P, dir: u8) -> bool {
        let n = self.eng.dust.node(q);
        if self.eng.dust.nodes[n as usize].has & LOOKED == 0 {
            self.dust_looks(n);
        }
        self.eng.dust.nodes[n as usize].settled >> dir & 1 != 0
    }

    /// Find out who does anything when the wire tells of a change.
    #[inline(never)]
    fn dust_ties(&mut self, n: u32) {
        let node = &mut self.eng.dust.nodes[n as usize];
        let (p, mut tells, mut fed) = (node.pos, std::mem::take(&mut node.tells), std::mem::take(&mut node.fed));
        let state = self.dust_state(n);
        let wire = kind::block(state);
        (tells.clear(), fed.clear());
        let mut places = Vec::with_capacity(7);
        places.push(p);
        places.extend(ALL_DIRS.map(|d| rel(p, d)));
        java_hash_order(&mut places);
        let order: [u8; 7] = std::array::from_fn(|i| ALL_DIRS.iter().position(|&d| rel(p, d) == places[i]).map_or(0, |d| ALL_DIRS[d] + 1));
        // The wires diagonally below and above, where it leads there.
        let (mut there, mut told) = (0u8, 0u8);
        for step in 0..SIDES {
            let (dir, q, _) = diagonal(p, step);
            if wire_side(state, dir) != SIDE_NONE && kind::block(self.bs(rel(p, dir))) != wire && kind::block(self.bs(q)) == wire {
                there |= 1 << step;
                told |= (!self.dust_is_settled(q, opposite(dir)) as u8) << step;
            }
        }
        let calls = |tells: &mut Vec<(u8, u32)>, from: u8| (0..SIDES).filter(|s| told >> s & 1 != 0).for_each(|s| tells.push((from + s, CALL)));
        calls(&mut tells, 0);
        for (i, dir) in SHAPE_ORDER.into_iter().enumerate() {
            let q = rel(p, dir);
            let s = self.bs(q);
            let still = if kind::block(s) == wire { dir >= 2 && self.dust_is_settled(q, opposite(dir)) } else { stays_still(s, opposite(dir)) };
            if !still {
                tells.push((SIDES + i as u8, CALL));
            }
        }
        calls(&mut tells, AGAIN);
        for (i, &src) in order.iter().enumerate() {
            for (j, &dir) in UPDATE_ORDER.iter().enumerate() {
                let q = rel(source(p, src), dir);
                let s = self.bs(q);
                let step = NOTICES + (i * 6 + j) as u8;
                if kind::block(s) == wire {
                    let m = self.eng.dust.node(q);
                    if self.eng.dust.nodes[m as usize].has & LOOKED == 0 {
                        self.dust_looks(m);
                    }
                    if self.eng.dust.nodes[m as usize].feeds.contains(&n) && !fed.contains(&m) {
                        fed.push(m);
                    }
                    tells.push((step, m));
                } else if !part(s).deaf {
                    tells.push((step, CALL));
                }
            }
        }
        let node = &mut self.eng.dust.nodes[n as usize];
        (node.tells, node.fed, node.order, node.diagonal) = (tells, fed, order, there);
        node.has |= TIED;
    }

    /// Work out at once how the wires come to rest, if nobody else hears of them. (Each frame's
    /// wire was told by the one before it, so all belong to one field.)
    #[inline(never)]
    fn dust_settle(&mut self, base: usize) {
        // Who belongs to it.
        // (Up to 15 it is a power.)
        self.eng.dust.mark = self.eng.dust.mark.max(15) + 1;
        let mark = self.eng.dust.mark;
        let mut field = std::mem::take(&mut self.eng.dust.field);
        field.clear();
        let first = self.eng.dust.frames[base].node;
        field.push(first);
        self.eng.dust.nodes[first as usize].here = mark;
        let mut i = 0;
        let mut closed = true;
        while closed && let Some(&n) = field.get(i) {
            i += 1;
            if self.eng.dust.nodes[n as usize].has & LOOKED == 0 || self.helper.is_some() && self.eng.dust.nodes[n as usize].noted != self.eng.dust.thought {
                self.dust_looks(n);
            }
            if self.eng.dust.nodes[n as usize].has & SOUND == 0 {
                closed = false;
                break;
            }
            if self.eng.dust.nodes[n as usize].has & TIED == 0 {
                self.dust_ties(n);
            }
            let d = &mut self.eng.dust;
            for k in 0..d.nodes[n as usize].tells.len() {
                let m = d.nodes[n as usize].tells[k].1;
                if m == CALL {
                    closed = false;
                    break;
                }
                if d.nodes[m as usize].here != mark {
                    d.nodes[m as usize].here = mark;
                    field.push(m);
                }
            }
            closed &= field.len() <= FIELD;
        }
        if !closed {
            self.eng.dust.look_at = u32::MAX;
            self.eng.dust.field = field;
            return;
        }
        // Whoever is not right must still be told of something, or it would stay as it is.
        let d = &mut self.eng.dust;
        d.mark += 1;
        let told = d.mark;
        for f in &d.frames[base..] {
            for k in f.at as usize..d.nodes[f.node as usize].tells.len() {
                let m = d.nodes[f.node as usize].tells[k].1;
                d.nodes[m as usize].here = told;
            }
        }
        for &n in &field {
            if self.eng.dust.nodes[n as usize].here != told && !matches!(self.dust_ask(n), Now::Same) {
                self.eng.dust.field = field;
                return;
            }
        }
        // From the strongest down: what is given, and one less for each step from there.
        let mut levels = std::mem::take(&mut self.eng.dust.levels);
        for &n in &field {
            let given = if self.eng.dust.nodes[n as usize].has & FED == 0 { 0 } else { self.dust_given(n) };
            self.dust_state(n);
            self.eng.dust.nodes[n as usize].here = given as u32;
            levels[given as usize].push(n);
        }
        let d = &mut self.eng.dust;
        for level in (1..16).rev() {
            while let Some(n) = levels[level].pop() {
                if d.nodes[n as usize].here != level as u32 {
                    continue;
                }
                for k in 0..d.nodes[n as usize].fed.len() {
                    let m = d.nodes[n as usize].fed[k];
                    let node = &mut d.nodes[m as usize];
                    if node.here + 1 < level as u32 {
                        node.here = level as u32 - 1;
                        levels[level - 1].push(m);
                    }
                }
            }
        }
        levels[0].clear();
        d.levels = levels;
        d.changes += 1;
        for &n in &field {
            let node = &mut d.nodes[n as usize];
            let state = kind::with_power(node.state, node.here as i32);
            node.right = d.changes;
            if state != node.state {
                if node.state == node.real {
                    d.unwritten.push(n);
                }
                node.state = state;
            }
        }
        d.frames.truncate(base);
        d.field = field;
    }
}

/// The place of an entry in a node's `order`.
fn source(p: P, entry: u8) -> P {
    if entry == 0 { p } else { rel(p, entry - 1) }
}

/// The direction, the wire and the block it takes the change for, of a step before `SIDES`.
fn diagonal(p: P, step: u8) -> (u8, P, P) {
    let (dir, v) = (HORIZONTAL[step as usize / 2], if step % 2 == 0 { DOWN } else { UP });
    (dir, rel(rel(p, dir), v), rel(p, v))
}
