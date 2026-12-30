//! Vanilla's `redstone_experiments`: wires that work out a whole line at once, and block
//! updates that know which way they travel, so a line of wire tells its neighbours in the
//! order the signal runs instead of an order that depends on where in the world it lies.
//! Only worlds made with the experiment have it (`features.rs`); elsewhere nothing here runs
//! and every update travels without an [`Orientation`].

use super::update::*;
use super::*;
use crate::game::features::Flag;
use crate::game::kind::{self, Kind};
use std::collections::hash_map::Entry;

/// Vanilla `Orientation`: which way a block update travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation {
    up: u8,
    front: u8,
    /// `SideBias.RIGHT`: of the two sides, the right one comes first.
    right: bool,
}

impl Orientation {
    #[cfg(test)]
    pub fn new(up: u8, front: u8, right: bool) -> Orientation {
        debug_assert_ne!(axis(up), axis(front));
        Orientation { up, front, right }
    }

    /// `Orientation.getIndex`, which is what clients read.
    pub fn index(self) -> u8 {
        let sideways = axis(self.front) == axis(if axis(self.up) == axis(UP) { EAST } else { UP });
        let backwards = self.front & 1 == 0;
        self.up << 3 | (sideways as u8) << 2 | (backwards as u8) << 1 | self.right as u8
    }

    /// Any of the 48.
    pub fn random() -> Orientation {
        let up = fastrand::u8(..6);
        let front = fastrand::u8(..4);
        Orientation { up, front: if front >= up & 6 { front + 2 } else { front }, right: fastrand::bool() }
    }

    /// `withFront`: the top gives way when the front takes its axis.
    pub fn with_front(self, front: u8) -> Orientation {
        let up = if front == self.up {
            opposite(self.front)
        } else if front == opposite(self.up) {
            self.front
        } else {
            self.up
        };
        Orientation { up, front, ..self }
    }

    /// `withUp`: the front gives way when the top takes its axis.
    pub fn with_up(self, up: u8) -> Orientation {
        let front = if up == self.front {
            opposite(self.up)
        } else if up == opposite(self.front) {
            self.up
        } else {
            self.front
        };
        Orientation { up, front, ..self }
    }

    /// `withFrontPreserveUp`.
    pub fn turned(self, front: u8) -> Orientation {
        if axis(front) == axis(self.up) { self } else { Orientation { front, ..self } }
    }

    pub fn left(self) -> Orientation {
        Orientation { right: false, ..self }
    }

    /// The side that comes first.
    fn side(self) -> u8 {
        let v = |d: u8| {
            let (x, y, z) = place::DIRS[d as usize];
            [x, y, z]
        };
        let (f, u) = (v(self.front), v(self.up));
        let right = [f[1] * u[2] - f[2] * u[1], f[2] * u[0] - f[0] * u[2], f[0] * u[1] - f[1] * u[0]];
        let right = ALL_DIRS.into_iter().find(|&d| v(d) == right).unwrap_or(EAST);
        if self.right { right } else { opposite(right) }
    }

    /// `getDirections`: back, front, the two sides, down and up as it sees them. The first
    /// four are `getHorizontalDirections`, the last two `getVerticalDirections`.
    pub fn directions(self) -> [u8; 6] {
        let side = self.side();
        [opposite(self.front), self.front, side, opposite(side), opposite(self.up), self.up]
    }
}

/// A wire whose power is worked out again.
struct Wire {
    pos: P,
    power: i32,
    way: Orientation,
    /// Waiting to be turned off, or on.
    off: bool,
    on: bool,
}

/// Vanilla `ExperimentalRedstoneWireEvaluator`.
#[derive(Default)]
struct Evaluator {
    /// In the order they were found.
    wires: Vec<Wire>,
    index: HashMap<P, usize>,
    turn_off: VecDeque<usize>,
    turn_on: VecDeque<usize>,
}

impl Evaluator {
    /// `setPower`: a wire found before keeps its orientation.
    fn set_power(&mut self, pos: P, power: i32, way: Orientation) -> usize {
        match self.index.entry(pos) {
            Entry::Occupied(e) => {
                self.wires[*e.get()].power = power;
                *e.get()
            }
            Entry::Vacant(e) => {
                e.insert(self.wires.len());
                self.wires.push(Wire { pos, power, way, off: false, on: false });
                self.wires.len() - 1
            }
        }
    }

    fn turn_off(&mut self, i: usize) {
        self.wires[i].off = true;
        self.turn_off.push_back(i);
    }

    fn turn_on(&mut self, i: usize) {
        self.wires[i].on = true;
        self.turn_on.push_back(i);
    }

    /// `getWireSignal`: what it was given here, else what it has in the world.
    fn power(&self, pos: P, state: u16) -> i32 {
        match self.index.get(&pos) {
            Some(&i) => self.wires[i].power,
            None if kind::of(state) == Kind::Wire => kind::get_int(state, "power"),
            None => 0,
        }
    }

    /// `propagateChangeToNeighbors`.
    fn spread(&mut self, sim: &Sim, pos: P, power: i32, way: Orientation, off: bool) {
        let dirs = way.directions();
        let (around, vertical) = dirs.split_at(4);
        for &d in around {
            self.enqueue(sim, rel(pos, d), power, way.with_front(d), off);
        }
        for &v in vertical {
            let over = rel(pos, v);
            let solid = conductor(sim.carrier(over));
            for &d in around {
                let through = if v == UP { !solid } else { v == DOWN && !conductor(sim.carrier(rel(pos, d))) };
                if through {
                    self.enqueue(sim, rel(over, d), power, way.with_front(d), off);
                }
            }
        }
    }

    /// `enqueueNeighborWire`.
    fn enqueue(&mut self, sim: &Sim, pos: P, from: i32, way: Orientation, off: bool) {
        let state = sim.bs(pos);
        if kind::of(state) != Kind::Wire {
            return;
        }
        let to = self.power(pos, state);
        let known = self.index.get(&pos).copied();
        if to < from - 1 && !known.is_some_and(|i| self.wires[i].on) {
            let i = self.set_power(pos, to, way);
            self.turn_on(i);
        }
        if off && to > from && !known.is_some_and(|i| self.wires[i].off) {
            let i = self.set_power(pos, to, way);
            self.turn_off(i);
        }
    }

    /// `calculateCurrentChanges`.
    fn run(&mut self, sim: &mut Sim, start: P, way: Orientation) {
        let state = sim.bs(start);
        if kind::of(state) == Kind::Wire {
            let i = self.set_power(start, kind::get_int(state, "power"), way);
            self.turn_off(i);
        } else {
            self.spread(sim, start, 0, way, true);
        }
        while let Some(i) = self.turn_off.pop_front() {
            self.wires[i].off = false;
            let Wire { pos, power: old, way, on, .. } = self.wires[i];
            let block = sim.wire_block_signal(pos);
            let new = block.max(sim.wire_incoming_by(pos, |p, s| self.power(p, s)));
            let set = if new < old {
                // It goes out first, and on again by the block that powers it.
                if block > 0 && !on {
                    self.turn_on(i);
                }
                0
            } else {
                new
            };
            self.wires[i].power = set;
            self.spread(sim, pos, set, way, old > new);
        }
        while let Some(i) = self.turn_on.pop_front() {
            self.wires[i].on = false;
            let Wire { pos, power: old, way, .. } = self.wires[i];
            let new = sim.wire_block_signal(pos).max(sim.wire_incoming_by(pos, |p, s| self.power(p, s)));
            // (Vanilla gives up when it is less, which never happens.)
            self.wires[i].power = new.max(old);
            self.spread(sim, pos, new, way, false);
        }
    }
}

impl Sim {
    /// Whether this world was made with the experiment.
    pub(super) fn redstone_experiment(&self) -> bool {
        self.s.features.has(Flag::RedstoneExperiments)
    }

    /// `ExperimentalRedstoneUtils.initialOrientation`: which way an update sets out, by chance
    /// where neither its front nor its top is given. `None` in worlds without the experiment.
    pub(super) fn set_out(&self, front: Option<u8>, up: Option<u8>) -> Option<Orientation> {
        if !self.redstone_experiment() {
            return None;
        }
        let mut o = Orientation::random().left();
        if let Some(up) = up {
            o = o.with_up(up);
        }
        if let Some(front) = front {
            o = o.with_front(front);
        }
        Some(o)
    }

    /// `ExperimentalRedstoneWireEvaluator.updatePowerStrength`. `placed`: the wire at `p` is
    /// new, and the wires around it look at their shapes again.
    pub(super) fn wire_update_line(&mut self, p: P, way: Option<Orientation>, placed: bool) {
        let way = way.unwrap_or_else(Orientation::random).with_up(UP).left();
        let mut ev = Evaluator::default();
        ev.run(self, p, way);
        let mut changed = Vec::with_capacity(ev.wires.len());
        for (i, w) in ev.wires.into_iter().enumerate() {
            let state = self.bs(w.pos);
            if kind::of(state) != Kind::Wire || kind::get_int(state, "power") == w.power {
                continue;
            }
            let flags = if placed && i == 0 { fl::CLIENTS } else { fl::CLIENTS | fl::SKIP_SHAPE_ON_WIRE };
            self.set_block_flags(w.pos, kind::set_int(state, "power", w.power), flags);
            changed.push((w.pos, w.way));
        }
        // `causeNeighborUpdates`: the blocks it points at, and those behind the solid ones.
        let wire = super::redstone::wire_block();
        for &(pos, way) in &changed {
            let state = self.bs(pos);
            for d in way.directions() {
                let points = if axis(d) == axis(UP) { d == DOWN } else { kind::of(state) == Kind::Wire && super::redstone::wire_connected(state, d) };
                if !points {
                    continue;
                }
                let np = rel(pos, d);
                let ns = self.bs(np);
                let on = way.turned(d);
                self.neighbor_changed_full(ns, np, wire, on.into(), false);
                if conductor(self.carrier(np)) {
                    for e in on.directions() {
                        if e != opposite(d) {
                            self.neighbor_changed_way(rel(np, e), wire, on.turned(e).into());
                        }
                    }
                }
            }
        }
        if self.debug.wants(debug_views::WIRES) {
            changed.into_iter().for_each(|(pos, way)| self.tell_block(debug_views::WIRES, pos, way.index()));
        }
    }
}
