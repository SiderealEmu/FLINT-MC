//! The `redstone_experiments` experiment (vanilla's built-in pack of that name): redstone
//! dust that works out a whole line at once and tells its neighbours in a fixed order.
//!
//! Without it, a wire that changes tells everything around it, in an order that depends on
//! where in the world it lies (`DefaultRedstoneWireEvaluator`). With it, every neighbour
//! update carries an [`Orientation`]: which way the signal travels. A wire that hears one
//! first finds the new power of every wire connected to it (`calculateCurrentChanges`), then
//! sets them, then tells the blocks along the line, nearest first (`causeNeighborUpdates`).
//! Where vanilla has no direction to go by it draws one at random, and so does Flint.
//!
//! Ported from vanilla 26.4.1: `Orientation`, `ExperimentalRedstoneUtils`,
//! `ExperimentalRedstoneWireEvaluator`.

use super::redstone::{power, wire_connected};
use super::update::*;
use super::*;
use rustc_hash::FxHashMap;

/// The way a signal travels (`Orientation`): the direction it goes, which way is up for it,
/// and which side it looks to first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation {
    up: u8,
    front: u8,
    /// `SideBias.RIGHT` (left otherwise).
    right: bool,
}

impl Orientation {
    /// `Orientation.random`: one of the 48, `n` picks it.
    fn nth(n: u8) -> Orientation {
        let up = n / 8;
        // The four directions that are not on the axis of `up`.
        let front = (axis(up) * 2 + 2 + (n / 2) % 4) % 6;
        Orientation { up, front, right: n % 2 == 1 }
    }

    pub fn with_front(self, front: u8) -> Orientation {
        let up = if front == self.up {
            opposite(self.front)
        } else if front == opposite(self.up) {
            self.front
        } else {
            self.up
        };
        Orientation { up, front, right: self.right }
    }

    fn with_up(self, up: u8) -> Orientation {
        let front = if up == self.front {
            opposite(self.up)
        } else if up == opposite(self.front) {
            self.up
        } else {
            self.front
        };
        Orientation { up, front, right: self.right }
    }

    /// `withFrontPreserveUp`: straight up or down keeps the orientation as it is.
    fn with_front_preserve_up(self, front: u8) -> Orientation {
        if axis(front) == axis(self.up) { self } else { self.with_front(front) }
    }

    fn left(self) -> Orientation {
        Orientation { right: false, ..self }
    }

    /// The side it looks to first: `front` x `up`, or the other way for the left.
    fn side(self) -> u8 {
        let (f, u) = (place::DIRS[self.front as usize], place::DIRS[self.up as usize]);
        let cross = (f.1 * u.2 - f.2 * u.1, f.2 * u.0 - f.0 * u.2, f.0 * u.1 - f.1 * u.0);
        let side = place::DIRS.iter().position(|d| *d == cross).unwrap_or(0) as u8;
        if self.right { side } else { opposite(side) }
    }

    /// `getDirections`: back, front, the two sides, down, up (as the orientation has them).
    fn directions(self) -> [u8; 6] {
        let side = self.side();
        [opposite(self.front), self.front, side, opposite(side), opposite(self.up), self.up]
    }
}

/// A wire whose power is being worked out.
struct Wire {
    pos: P,
    power: i32,
    toward: Orientation,
    /// Waiting in the list of wires to turn off, or on.
    in_off: bool,
    in_on: bool,
}

/// One run of `ExperimentalRedstoneWireEvaluator`: the wires met so far, in that order.
#[derive(Default)]
struct Run {
    wires: Vec<Wire>,
    index: FxHashMap<P, usize>,
    off: VecDeque<usize>,
    on: VecDeque<usize>,
}

impl Run {
    /// `setPower`: a wire met before keeps its orientation.
    fn set_power(&mut self, pos: P, power: i32, toward: Orientation) -> usize {
        match self.index.get(&pos) {
            Some(&i) => {
                self.wires[i].power = power;
                i
            }
            None => {
                self.wires.push(Wire { pos, power, toward, in_off: false, in_on: false });
                self.index.insert(pos, self.wires.len() - 1);
                self.wires.len() - 1
            }
        }
    }

    fn push_off(&mut self, i: usize) {
        self.wires[i].in_off = true;
        self.off.push_back(i);
    }

    fn push_on(&mut self, i: usize) {
        self.wires[i].in_on = true;
        self.on.push_back(i);
    }

    /// `getWireSignal`: the power worked out so far, or the block's.
    fn signal(&self, pos: P, state: u16) -> i32 {
        match self.index.get(&pos) {
            Some(&i) => self.wires[i].power,
            None if kind::of(state) == Kind::Wire => power(state),
            None => 0,
        }
    }
}

impl Sim {
    pub(super) fn wire_experiment(&self) -> bool {
        self.s.features.has(crate::game::features::Flag::RedstoneExperiments)
    }

    /// `ExperimentalRedstoneUtils.initialOrientation`: where a signal that starts here goes
    /// (none without the experiment). What is not given is random.
    pub(super) fn initial_orientation(&self, front: Option<u8>, up: Option<u8>) -> Option<Orientation> {
        if !self.wire_experiment() {
            return None;
        }
        let mut o = Orientation::nth(fastrand::u8(0..48)).left();
        if let Some(up) = up {
            o = o.with_up(up);
        }
        if let Some(front) = front {
            o = o.with_front(front);
        }
        Some(o)
    }

    /// `ExperimentalRedstoneWireEvaluator.updatePowerStrength`. `placed`: the wire at `start`
    /// is new, so the wires around it take their shape from it.
    pub(super) fn wire_experiment_update(&mut self, start: P, toward: Option<Orientation>, placed: bool) {
        // `getInitialOrientation`.
        let toward = toward.unwrap_or_else(|| Orientation::nth(fastrand::u8(0..48))).with_up(UP).left();
        let mut run = Run::default();
        self.wire_run_changes(&mut run, start, toward);
        let mut first = true;
        run.wires.retain(|w| {
            let state = self.bs(w.pos);
            let changed = kind::of(state) == Kind::Wire && power(state) != w.power;
            if changed {
                let flags = if placed && first { fl::CLIENTS } else { fl::CLIENTS | fl::SKIP_SHAPE_ON_WIRE };
                self.set_block_flags(w.pos, kind::set_int(state, "power", w.power), flags);
            }
            first = false;
            changed
        });
        for w in &run.wires {
            self.wire_tell_neighbors(w.pos, w.toward);
        }
    }

    /// `causeNeighborUpdates` for one wire.
    fn wire_tell_neighbors(&mut self, p: P, toward: Orientation) {
        let state = self.bs(p);
        if kind::of(state) != Kind::Wire {
            return;
        }
        let wire = kind::block(state);
        for d in toward.directions() {
            // `isConnected`: the four sides it points to, and the block below.
            if d == UP || (d != DOWN && !wire_connected(state, d)) {
                continue;
            }
            let np = rel(p, d);
            let ns = self.bs(np);
            let on = toward.with_front_preserve_up(d);
            self.neighbor_changed_state_toward(ns, np, wire, false, Some(on));
            if conductor(ns) {
                for d2 in on.directions() {
                    if d2 != opposite(d) {
                        self.neighbor_changed_toward(rel(np, d2), wire, Some(on.with_front_preserve_up(d2)));
                    }
                }
            }
        }
    }

    /// `calculateCurrentChanges`: turn off every wire that lost its power, then turn on
    /// the ones another source still reaches.
    fn wire_run_changes(&mut self, run: &mut Run, start: P, toward: Orientation) {
        let state = self.bs(start);
        if kind::of(state) == Kind::Wire {
            let i = run.set_power(start, power(state), toward);
            run.push_off(i);
        } else {
            self.wire_spread(run, start, 0, toward, true);
        }
        while let Some(i) = run.off.pop_front() {
            run.wires[i].in_off = false;
            let Wire { pos, power: old, toward, .. } = run.wires[i];
            let block = self.wire_block_signal(pos);
            let new = block.max(self.wire_run_incoming(run, pos));
            let set = if new < old {
                if block > 0 && !run.wires[i].in_on {
                    run.push_on(i);
                }
                0
            } else {
                new
            };
            run.wires[i].power = set;
            self.wire_spread(run, pos, set, toward, old > new);
        }
        while let Some(i) = run.on.pop_front() {
            run.wires[i].in_on = false;
            let Wire { pos, power: old, toward, .. } = run.wires[i];
            // Never less than it has by now (vanilla stops with an error if it were).
            let new = self.wire_block_signal(pos).max(self.wire_run_incoming(run, pos)).max(old);
            run.wires[i].power = new;
            self.wire_spread(run, pos, new, toward, false);
        }
    }

    /// `propagateChangeToNeighbors`: the wires next to `p`, then those one step up or down.
    fn wire_spread(&mut self, run: &mut Run, p: P, power: i32, toward: Orientation, off: bool) {
        // `toward` has up on top: the first four directions are the horizontal ones.
        let dirs = toward.directions();
        let flat = &dirs[..4];
        for &d in flat {
            self.wire_enqueue(run, rel(p, d), power, toward.with_front(d), off);
        }
        // Down through the open sides, then up unless a block is on top.
        for &d in flat {
            let side = rel(p, d);
            if !conductor(self.bs(side)) {
                self.wire_enqueue(run, rel(side, DOWN), power, toward.with_front(d), off);
            }
        }
        if !conductor(self.bs(rel(p, UP))) {
            for &d in flat {
                self.wire_enqueue(run, rel(rel(p, d), UP), power, toward.with_front(d), off);
            }
        }
    }

    /// `enqueueNeighborWire`.
    fn wire_enqueue(&mut self, run: &mut Run, p: P, from: i32, toward: Orientation, off: bool) {
        let state = self.bs(p);
        if kind::of(state) != Kind::Wire {
            return;
        }
        let known = run.index.get(&p).copied();
        let to = known.map_or(power(state), |i| run.wires[i].power);
        if to < from - 1 && !known.is_some_and(|i| run.wires[i].in_on) {
            let i = run.set_power(p, to, toward);
            run.push_on(i);
        }
        if off && to > from && !known.is_some_and(|i| run.wires[i].in_off) {
            let i = run.set_power(p, to, toward);
            run.push_off(i);
        }
    }

    /// `getIncomingWireSignal` with the powers worked out so far.
    fn wire_run_incoming(&self, run: &Run, p: P) -> i32 {
        self.wire_incoming(p, |q, s| run.signal(q, s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_48_orientations() {
        let mut seen = Vec::new();
        for n in 0..48 {
            let o = Orientation::nth(n);
            assert_ne!(axis(o.up), axis(o.front), "{n}");
            assert!(!seen.contains(&o), "{n}");
            let mut dirs = o.directions();
            assert_eq!(dirs[0], opposite(o.front));
            assert_eq!(dirs[5], o.up);
            dirs.sort_unstable();
            assert_eq!(dirs, [0, 1, 2, 3, 4, 5]);
            seen.push(o);
        }
        // Facing north with the sky above, the left hand points west.
        let o = Orientation { up: UP, front: NORTH, right: false };
        assert_eq!(o.directions(), [SOUTH, NORTH, WEST, EAST, DOWN, UP]);
        // Turning up tips the sky backwards.
        assert_eq!(o.with_front(UP), Orientation { up: SOUTH, front: UP, right: false });
        assert_eq!(o.with_front(DOWN), Orientation { up: NORTH, front: DOWN, right: false });
        assert_eq!(o.with_up(NORTH), Orientation { up: NORTH, front: DOWN, right: false });
        assert_eq!(o.with_front_preserve_up(DOWN), o);
        assert_eq!(o.with_front(EAST).directions(), [WEST, EAST, NORTH, SOUTH, DOWN, UP]);
    }
}
