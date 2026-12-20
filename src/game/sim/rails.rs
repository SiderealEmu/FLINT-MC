//! Rails, ported from vanilla 26.4.1: `BaseRailBlock` (survival, placement, updates),
//! `RailState` (how rails join their neighbours and slope up to them), `RailBlock` (curves,
//! switched by a signal at a T junction), `PoweredRailBlock` (powered and activator rails,
//! passing power up to 8 rails along a line) and `DetectorRailBlock`.
//!
//! Detector rails press under minecarts, which the world does not have yet; until then they
//! stay unpowered (`minecarts_on` finds none).

use super::update::*;
use super::*;
use crate::data::behavior::{self, Support};
use crate::game::kind::{self, Kind};

/// `RailShape`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shape {
    NorthSouth,
    EastWest,
    AscEast,
    AscWest,
    AscNorth,
    AscSouth,
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::NorthSouth => "north_south",
            Shape::EastWest => "east_west",
            Shape::AscEast => "ascending_east",
            Shape::AscWest => "ascending_west",
            Shape::AscNorth => "ascending_north",
            Shape::AscSouth => "ascending_south",
            Shape::SouthEast => "south_east",
            Shape::SouthWest => "south_west",
            Shape::NorthWest => "north_west",
            Shape::NorthEast => "north_east",
        }
    }

    fn of(state: u16) -> Shape {
        match kind::value(state, "shape") {
            Some("east_west") => Shape::EastWest,
            Some("ascending_east") => Shape::AscEast,
            Some("ascending_west") => Shape::AscWest,
            Some("ascending_north") => Shape::AscNorth,
            Some("ascending_south") => Shape::AscSouth,
            Some("south_east") => Shape::SouthEast,
            Some("south_west") => Shape::SouthWest,
            Some("north_west") => Shape::NorthWest,
            Some("north_east") => Shape::NorthEast,
            _ => Shape::NorthSouth,
        }
    }

    fn is_slope(self) -> bool {
        matches!(self, Shape::AscEast | Shape::AscWest | Shape::AscNorth | Shape::AscSouth)
    }
}

fn with_shape(state: u16, s: Shape) -> u16 {
    kind::set_str(state, "shape", s.name())
}

/// `BaseRailBlock.isRail`.
#[inline]
pub(super) fn is_rail(state: u16) -> bool {
    matches!(kind::of(state), Kind::Rail | Kind::PoweredRail | Kind::DetectorRail)
}

/// Rails other than the plain one never curve (`isStraight`).
#[inline]
fn straight(state: u16) -> bool {
    kind::of(state) != Kind::Rail
}


/// A `RailState`: one rail and the positions it joins.
struct RailState {
    pos: P,
    state: u16,
    straight: bool,
    conns: Vec<P>,
}

impl RailState {
    fn new(pos: P, state: u16) -> RailState {
        let mut r = RailState { pos, state, straight: straight(state), conns: Vec::with_capacity(4) };
        r.update_connections(Shape::of(state));
        r
    }

    fn update_connections(&mut self, s: Shape) {
        let p = self.pos;
        let up = |q: P| rel(q, UP);
        self.conns.clear();
        let pair = match s {
            Shape::NorthSouth => [rel(p, NORTH), rel(p, SOUTH)],
            Shape::EastWest => [rel(p, WEST), rel(p, EAST)],
            Shape::AscEast => [rel(p, WEST), up(rel(p, EAST))],
            Shape::AscWest => [up(rel(p, WEST)), rel(p, EAST)],
            Shape::AscNorth => [up(rel(p, NORTH)), rel(p, SOUTH)],
            Shape::AscSouth => [rel(p, NORTH), up(rel(p, SOUTH))],
            Shape::SouthEast => [rel(p, EAST), rel(p, SOUTH)],
            Shape::SouthWest => [rel(p, WEST), rel(p, SOUTH)],
            Shape::NorthWest => [rel(p, WEST), rel(p, NORTH)],
            Shape::NorthEast => [rel(p, EAST), rel(p, NORTH)],
        };
        self.conns.extend_from_slice(&pair);
    }

    fn has_connection(&self, q: P) -> bool {
        self.conns.iter().any(|c| c[0] == q[0] && c[2] == q[2])
    }

    fn connects_to(&self, other: &RailState) -> bool {
        self.has_connection(other.pos)
    }

    fn can_connect_to(&self, other: &RailState) -> bool {
        self.connects_to(other) || self.conns.len() != 2
    }
}

impl Sim {
    fn is_rail_at(&self, p: P) -> bool {
        is_rail(self.bs(p))
    }

    /// `RailState.getRail`: a rail at `p`, or just above or below it.
    fn rail_at(&self, p: P) -> Option<RailState> {
        for q in [p, rel(p, UP), rel(p, DOWN)] {
            let s = self.bs(q);
            if is_rail(s) {
                return Some(RailState::new(q, s));
            }
        }
        None
    }

    /// `RailState.removeSoftConnections`: keep only the joins the other rail returns.
    fn rail_remove_soft(&self, r: &mut RailState) {
        let mut i = 0;
        while i < r.conns.len() {
            match self.rail_at(r.conns[i]) {
                Some(o) if o.connects_to(r) => {
                    r.conns[i] = o.pos;
                    i += 1;
                }
                _ => {
                    r.conns.remove(i);
                }
            }
        }
    }

    /// `RailState.countPotentialConnections`.
    fn rail_count_potential(&self, r: &RailState) -> usize {
        HORIZONTAL.iter().filter(|&&d| {
            let q = rel(r.pos, d);
            self.is_rail_at(q) || self.is_rail_at(rel(q, UP)) || self.is_rail_at(rel(q, DOWN))
        }).count()
    }

    /// `RailState.hasNeighborRail`.
    fn rail_has_neighbor(&self, r: &RailState, q: P) -> bool {
        let Some(mut n) = self.rail_at(q) else { return false };
        self.rail_remove_soft(&mut n);
        n.can_connect_to(r)
    }

    /// `RailState.connectTo`: `r` turns to join the rail at `other`.
    fn rail_connect_to(&mut self, r: &mut RailState, other: P) {
        r.conns.push(other);
        let p = r.pos;
        let (north, south, west, east) = (rel(p, NORTH), rel(p, SOUTH), rel(p, WEST), rel(p, EAST));
        let n = r.has_connection(north);
        let s = r.has_connection(south);
        let w = r.has_connection(west);
        let e = r.has_connection(east);
        let mut shape = None;
        if n || s {
            shape = Some(Shape::NorthSouth);
        }
        if w || e {
            shape = Some(Shape::EastWest);
        }
        if !r.straight {
            if s && e && !n && !w {
                shape = Some(Shape::SouthEast);
            }
            if s && w && !n && !e {
                shape = Some(Shape::SouthWest);
            }
            if n && w && !s && !e {
                shape = Some(Shape::NorthWest);
            }
            if n && e && !s && !w {
                shape = Some(Shape::NorthEast);
            }
        }
        shape = self.rail_slope(shape, p);
        r.state = with_shape(r.state, shape.unwrap_or(Shape::NorthSouth));
        self.set_and_update(p, r.state);
    }

    /// Straight shapes slope up to a rail one block higher.
    fn rail_slope(&self, shape: Option<Shape>, p: P) -> Option<Shape> {
        let mut shape = shape;
        if shape == Some(Shape::NorthSouth) {
            if self.is_rail_at(rel(rel(p, NORTH), UP)) {
                shape = Some(Shape::AscNorth);
            }
            if self.is_rail_at(rel(rel(p, SOUTH), UP)) {
                shape = Some(Shape::AscSouth);
            }
        }
        if shape == Some(Shape::EastWest) {
            if self.is_rail_at(rel(rel(p, EAST), UP)) {
                shape = Some(Shape::AscEast);
            }
            if self.is_rail_at(rel(rel(p, WEST), UP)) {
                shape = Some(Shape::AscWest);
            }
        }
        shape
    }

    /// `RailState.place`: the shape a rail takes from its neighbours; the rails it now
    /// points at turn to join it.
    fn rail_place(&mut self, r: &mut RailState, signal: bool, first: bool, default: Shape) {
        let p = r.pos;
        let n = self.rail_has_neighbor(r, rel(p, NORTH));
        let s = self.rail_has_neighbor(r, rel(p, SOUTH));
        let w = self.rail_has_neighbor(r, rel(p, WEST));
        let e = self.rail_has_neighbor(r, rel(p, EAST));
        let mut shape = None;
        let ns = n || s;
        let we = w || e;
        if ns && !we {
            shape = Some(Shape::NorthSouth);
        }
        if we && !ns {
            shape = Some(Shape::EastWest);
        }
        let (se, sw, ne, nw) = (s && e, s && w, n && e, n && w);
        if !r.straight {
            if se && !n && !w {
                shape = Some(Shape::SouthEast);
            }
            if sw && !n && !e {
                shape = Some(Shape::SouthWest);
            }
            if nw && !s && !e {
                shape = Some(Shape::NorthWest);
            }
            if ne && !s && !w {
                shape = Some(Shape::NorthEast);
            }
        }
        if shape.is_none() {
            if ns && we {
                shape = Some(default);
            } else if ns {
                shape = Some(Shape::NorthSouth);
            } else if we {
                shape = Some(Shape::EastWest);
            }
            if !r.straight {
                // A T or cross junction: a signal flips which curve wins.
                let order: [(bool, Shape); 4] = if signal {
                    [(se, Shape::SouthEast), (sw, Shape::SouthWest), (ne, Shape::NorthEast), (nw, Shape::NorthWest)]
                } else {
                    [(nw, Shape::NorthWest), (ne, Shape::NorthEast), (sw, Shape::SouthWest), (se, Shape::SouthEast)]
                };
                for (c, sh) in order {
                    if c {
                        shape = Some(sh);
                    }
                }
            }
        }
        let shape = self.rail_slope(shape, p).unwrap_or(default);
        r.update_connections(shape);
        r.state = with_shape(r.state, shape);
        if first || self.bs(p) != r.state {
            self.set_and_update(p, r.state);
            for i in 0..r.conns.len() {
                if let Some(mut nb) = self.rail_at(r.conns[i]) {
                    self.rail_remove_soft(&mut nb);
                    if nb.can_connect_to(r) {
                        let me = r.pos;
                        self.rail_connect_to(&mut nb, me);
                    }
                }
            }
        }
    }

    /// `BaseRailBlock.updateDir`.
    fn rail_update_dir(&mut self, p: P, state: u16, first: bool) -> u16 {
        let mut r = RailState::new(p, state);
        let signal = self.has_neighbor_signal(p);
        self.rail_place(&mut r, signal, first, Shape::of(state));
        r.state
    }

    /// `BaseRailBlock.updateState(state, level, pos, movedByPiston)`, run when the rail is
    /// placed.
    fn rail_update_state_placed(&mut self, state: u16, p: P, moved: bool) -> u16 {
        let s = self.rail_update_dir(p, state, true);
        if straight(s) {
            self.neighbor_changed_state(s, p, kind::block(s), moved);
        }
        s
    }

    /// `onPlace`.
    pub(super) fn rail_on_place(&mut self, state: u16, p: P, old: u16, moved: bool) {
        if kind::block(old) == kind::block(state) {
            return;
        }
        let s = self.rail_update_state_placed(state, p, moved);
        if kind::of(s) == Kind::DetectorRail {
            self.detector_check_pressed(p, s);
        }
    }

    /// `BaseRailBlock.shouldBeRemoved`: rails need a rigid top below, and slopes a block to
    /// climb.
    fn rail_should_be_removed(&self, p: P, shape: Shape) -> bool {
        let rigid = |q: P| behavior::sturdy(self.bs(q), UP, Support::Rigid);
        if !rigid(rel(p, DOWN)) {
            return true;
        }
        match shape {
            Shape::AscEast => !rigid(rel(p, EAST)),
            Shape::AscWest => !rigid(rel(p, WEST)),
            Shape::AscNorth => !rigid(rel(p, NORTH)),
            Shape::AscSouth => !rigid(rel(p, SOUTH)),
            _ => false,
        }
    }

    /// `neighborChanged`.
    pub(super) fn rail_neighbor_changed(&mut self, state: u16, p: P, block: u16, moved: bool) {
        if kind::block(self.bs(p)) != kind::block(state) {
            return;
        }
        if self.rail_should_be_removed(p, Shape::of(state)) {
            self.drop_block_resources(state, p);
            self.remove_block(p, moved);
            return;
        }
        match kind::of(state) {
            Kind::Rail => {
                // `RailBlock.updateState`: a signal next to a junction re-picks the curve.
                let src = registry().blocks[block as usize].default;
                if self.is_signal_source(src) && self.rail_count_potential(&RailState::new(p, state)) == 3 {
                    self.rail_update_dir(p, state, false);
                }
            }
            Kind::PoweredRail => self.powered_rail_update(state, p),
            _ => {}
        }
    }

    /// `affectNeighborsAfterRemoval` (also when only the shape changed).
    pub(super) fn rail_after_removal(&mut self, state: u16, p: P, moved: bool) {
        if moved {
            return;
        }
        let block = kind::block(state);
        if Shape::of(state).is_slope() {
            self.update_neighbors_at(rel(p, UP), block);
        }
        if straight(state) {
            self.update_neighbors_at(p, block);
            self.update_neighbors_at(rel(p, DOWN), block);
        }
    }

    // ---------- powered and activator rails ----------

    /// `PoweredRailBlock.updateState`.
    fn powered_rail_update(&mut self, state: u16, p: P) {
        let is = kind::get_bool(state, "powered");
        let should = self.has_neighbor_signal(p) || self.powered_rail_search(p, state, true, 0) || self.powered_rail_search(p, state, false, 0);
        if should != is {
            let block = kind::block(state);
            self.set_and_update(p, kind::set_bool(state, "powered", should));
            self.update_neighbors_at(rel(p, DOWN), block);
            if Shape::of(state).is_slope() {
                self.update_neighbors_at(rel(p, UP), block);
            }
        }
    }

    /// `findPoweredRailSignal`: power reaching this rail along the line, up to 8 rails away.
    fn powered_rail_search(&self, p: P, state: u16, forward: bool, depth: u32) -> bool {
        if depth >= 8 {
            return false;
        }
        let [mut x, mut y, mut z] = p;
        let mut below = true;
        let mut shape = Shape::of(state);
        match shape {
            Shape::NorthSouth => z += if forward { 1 } else { -1 },
            Shape::EastWest => x += if forward { -1 } else { 1 },
            Shape::AscEast => {
                if forward {
                    x -= 1;
                } else {
                    x += 1;
                    y += 1;
                    below = false;
                }
                shape = Shape::EastWest;
            }
            Shape::AscWest => {
                if forward {
                    x -= 1;
                    y += 1;
                    below = false;
                } else {
                    x += 1;
                }
                shape = Shape::EastWest;
            }
            Shape::AscNorth => {
                if forward {
                    z += 1;
                } else {
                    z -= 1;
                    y += 1;
                    below = false;
                }
                shape = Shape::NorthSouth;
            }
            Shape::AscSouth => {
                if forward {
                    z += 1;
                    y += 1;
                    below = false;
                } else {
                    z -= 1;
                }
                shape = Shape::NorthSouth;
            }
            _ => {}
        }
        let block = kind::block(state);
        self.powered_rail_same_with_power([x, y, z], block, forward, depth, shape) || (below && self.powered_rail_same_with_power([x, y - 1, z], block, forward, depth, shape))
    }

    /// `isSameRailWithPower`.
    fn powered_rail_same_with_power(&self, q: P, block: u16, forward: bool, depth: u32, dir: Shape) -> bool {
        let s = self.bs(q);
        if kind::block(s) != block {
            return false;
        }
        let mine = Shape::of(s);
        if dir == Shape::EastWest && matches!(mine, Shape::NorthSouth | Shape::AscNorth | Shape::AscSouth) {
            return false;
        }
        if dir == Shape::NorthSouth && matches!(mine, Shape::EastWest | Shape::AscEast | Shape::AscWest) {
            return false;
        }
        if !kind::get_bool(s, "powered") {
            return false;
        }
        self.has_neighbor_signal(q) || self.powered_rail_search(q, s, forward, depth + 1)
    }

    // ---------- detector rails ----------

    /// Minecarts on a detector rail (`getInteractingMinecartOfType`). The world has no
    /// minecarts yet.
    fn minecarts_on(&self, _p: P) -> usize {
        0
    }

    /// `DetectorRailBlock.checkPressed`.
    pub(super) fn detector_check_pressed(&mut self, p: P, state: u16) {
        if !behavior::sturdy(self.bs(rel(p, DOWN)), UP, Support::Rigid) || kind::block(self.bs(p)) != kind::block(state) {
            return;
        }
        let was = kind::get_bool(state, "powered");
        let should = self.minecarts_on(p) > 0;
        let block = kind::block(state);
        if should != was {
            let ns = kind::set_bool(state, "powered", should);
            self.set_and_update(p, ns);
            // `updatePowerToConnected`: the rails it joins hear about it.
            let r = RailState::new(p, ns);
            for c in r.conns {
                let cs = self.bs(c);
                self.neighbor_changed_state(cs, c, kind::block(cs), false);
            }
            self.update_neighbors_at(p, block);
            self.update_neighbors_at(rel(p, DOWN), block);
        }
        if should {
            self.schedule_block(p, block, 20, super::redstone::prio::NORMAL);
        }
        self.update_neighbour_for_output_signal(p, block);
    }
}
