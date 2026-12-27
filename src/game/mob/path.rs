//! A* path finding (vanilla `PathFinder`, `Path`, `Node`, `BinaryHeap`) and the node
//! evaluators: walking (`WalkNodeEvaluator`), amphibious, swimming and flying.

use super::blocks::{self, PATH_TYPES, PathType};
use super::fluid;
use super::Mob;
use super::decor::solid::Ship;
use super::view::{self, BlockView};
use crate::data::generated as ids;
use crate::game::collide::Who;
use crate::game::physics::Aabb;
use rustc_hash::FxHashMap;
use crate::memory::Kept;
use std::sync::Arc;

/// Which node evaluator a navigation uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Eval {
    #[default]
    Walk,
    /// Turtles, axolotls, drowned; `shallow` (`prefersShallowSwimming`) is the frog, with the
    /// rest of its own `FrogNodeEvaluator`: lily pads and big dripleaves are no floor to it.
    Amphibious {
        shallow: bool,
    },
    /// Fish, squid, dolphins (`allowBreaching` for dolphins).
    Swim {
        breach: bool,
    },
    Fly,
}

/// What path finding needs to know about the mob.
#[derive(Clone, Debug)]
pub struct PathMob {
    pub pos: [f64; 3],
    pub width: f32,
    pub height: f32,
    pub step: f32,
    pub on_ground: bool,
    pub in_water: bool,
    /// In what it floats on (`isInFloatableFluid`).
    pub in_floatable: bool,
    pub malus: [f32; PATH_TYPES],
    pub can_float: bool,
    pub can_open_doors: bool,
    pub can_pass_doors: bool,
    pub can_walk_over_fences: bool,
    /// Striders walk on lava.
    pub stands_on_lava: bool,
    pub max_fall: i32,
    pub min_y: i32,
    pub sea_level: i32,
    /// A heart-bound creaking's heart: no path leads further than 32 blocks from it, unless
    /// that is nearer to it than the mob is now.
    pub home: Option<[i32; 3]>,
    /// Wardens: up and down costs nothing (`distanceToXZ` between two nodes).
    pub flat: bool,
    /// It needs two places side by side only because it is on a structure that stands askew: the middle
    /// between the two is where it walks.
    pub askew: bool,
}

impl PathMob {
    fn block_pos(&self) -> [i32; 3] {
        [self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32]
    }
    #[inline]
    fn malus(&self, t: PathType) -> f32 {
        self.malus[t as usize]
    }
    fn bb(&self) -> Aabb {
        Aabb::at(self.pos, self.width as f64, self.height as f64)
    }
}

/// What it costs to walk along the very edge of a moving structure, half over it: a push is enough and
/// the mob is overboard.
const OVER_EDGE: f32 = 8.0;

#[derive(Clone, Debug)]
pub struct Node {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    heap: i32,
    g: f32,
    h: f32,
    pub f: f32,
    came_from: u32,
    pub closed: bool,
    pub walked: f32,
    pub cost_malus: f32,
    pub ty: PathType,
}

impl Node {
    fn new(x: i32, y: i32, z: i32) -> Node {
        Node { x, y, z, heap: -1, g: 0.0, h: 0.0, f: 0.0, came_from: u32::MAX, closed: false, walked: 0.0, cost_malus: 0.0, ty: PathType::Blocked }
    }
    fn dist(&self, x: i32, y: i32, z: i32) -> f32 {
        let (dx, dy, dz) = ((x - self.x) as f32, (y - self.y) as f32, (z - self.z) as f32);
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
    fn manhattan(&self, p: [i32; 3]) -> f32 {
        ((p[0] - self.x).abs() + (p[1] - self.y).abs() + (p[2] - self.z).abs()) as f32
    }
    /// `cloneAndMove`: this node, but somewhere else.
    pub fn moved_to(&self, x: i32, y: i32, z: i32) -> Node {
        Node { x, y, z, ..self.clone() }
    }
    pub fn pos(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }
}

/// A found path: nodes from the mob to the target (or as close as it got).
#[derive(Debug)]
pub struct Path {
    pub nodes: Vec<Node>,
    pub next: usize,
    pub target: [i32; 3],
    pub dist_to_target: f32,
    pub reached: bool,
    pub searched: Option<Arc<Searched>>,
    pub deck: Option<Box<Deck>>,
}

crate::clone_fields!(Path {
    nodes, next, target, dist_to_target, reached, searched, deck,
});

/// A way over a moving structure is one over that one's own blocks. `Path::nodes` and `target` are where
/// those are in the world as of now (`Path::sail`), for all who only want to know that.
#[derive(Clone, Debug)]
pub struct Deck {
    pub ship: i32,
    /// The nodes, as places of the structure go.
    cells: Vec<[i32; 3]>,
    /// Where the middle of the mob goes in each of them (x and z).
    middles: Vec<[f64; 2]>,
    target: [i32; 3],
    /// How wide the mob was there (`Ship::girth`).
    pub width: f32,
}

/// All a search looked at (`Path.DebugData`), kept only while an operator's client asks for it
/// (`Cx::tell_paths`).
#[derive(Debug)]
pub struct Searched {
    pub open: Vec<Node>,
    pub closed: Vec<Node>,
    pub targets: Vec<Node>,
}

impl Path {
    pub fn done(&self) -> bool {
        self.next >= self.nodes.len()
    }
    pub fn end(&self) -> Option<&Node> {
        self.nodes.last()
    }
    pub fn next_node(&self) -> &Node {
        &self.nodes[self.next]
    }
    /// Node `i`, as places of the structure go if it is a way over one.
    pub fn cell(&self, i: usize) -> [i32; 3] {
        self.deck.as_ref().map_or_else(|| self.nodes[i].pos(), |d| d.cells[i])
    }
    /// Where the mob's feet go for node `i` (`getEntityPosAtNode`), with the same in mind.
    pub fn entity_pos_at(&self, width: f64, i: usize) -> [f64; 3] {
        if let Some(d) = &self.deck {
            return [d.middles[i][0], d.cells[i][1] as f64, d.middles[i][1]];
        }
        let [x, y, z] = self.cell(i);
        let off = ((width + 1.0) as i32) as f64 * 0.5;
        [x as f64 + off, y as f64, z as f64 + off]
    }
    pub fn same_as(&self, o: &Path) -> bool {
        let ship = |p: &Path| p.deck.as_ref().map(|d| d.ship);
        self.nodes.len() == o.nodes.len() && ship(self) == ship(o) && (0..self.nodes.len()).all(|i| self.cell(i) == o.cell(i))
    }
    pub fn truncate(&mut self, i: usize) {
        self.nodes.truncate(i);
        if let Some(d) = &mut self.deck {
            d.cells.truncate(i);
            d.middles.truncate(i);
        }
    }
    /// The same as a way over this structure, whose blocks (`aboard`) it was found over for this mob.
    pub fn over(mut self, ship: &Ship, aboard: &dyn BlockView, m: &PathMob) -> Path {
        let cells: Vec<_> = self.nodes.iter().map(Node::pos).collect();
        let middles = cells.iter().map(|&c| middle(aboard, c, m)).collect();
        self.deck = Some(Box::new(Deck { ship: ship.id, cells, middles, target: self.target, width: m.width }));
        self.sail(ship);
        self
    }
    /// Its structure is there now.
    pub fn sail(&mut self, ship: &Ship) {
        let Some(d) = &self.deck else { return };
        for (n, &at) in self.nodes.iter_mut().zip(&d.cells) {
            [n.x, n.y, n.z] = ship.block_at(at);
        }
        self.target = ship.block_at(d.target);
    }
}

/// Where the middle of a mob goes in a place on a structure: that of all blocks it takes. Who takes two side
/// by side of which one is over nothing would walk along the very edge then, and be overboard with the next
/// push or turn of the ship: they go over the middle of the other one, if nothing stands behind it.
fn middle(v: &dyn BlockView, [x, y, z]: [i32; 3], m: &PathMob) -> [f64; 2] {
    let places = (m.width + 1.0) as i32;
    let mut at = [x, z].map(|v| v as f64 + places as f64 * 0.5);
    if places == 2 {
        let of = |x, y, z| walk_type_of(v, x, y, z, m.min_y);
        // The two blocks of a row along the edge, `i` places on.
        let row = |axis: usize, i: i32| [0, 1].map(|k| if axis == 0 { (x + i, z + k) } else { (x + k, z + i) });
        let over = |axis, i| row(axis, i).iter().all(|&(x, z)| of(x, y, z) == PathType::Open && of(x, y - 1, z) != PathType::Walkable);
        let free = |axis, i| row(axis, i).iter().all(|&(x, z)| matches!(of(x, y, z), PathType::Open | PathType::Walkable));
        for (axis, at) in at.iter_mut().enumerate() {
            match (over(axis, 0), over(axis, 1)) {
                (false, true) if free(axis, -1) => *at -= 0.5,
                (true, false) if free(axis, 2) => *at += 0.5,
                _ => {}
            }
        }
    }
    at
}

struct Target {
    pos: [i32; 3],
    best_h: f32,
    best: u32,
    reached: bool,
}

fn key(x: i32, y: i32, z: i32) -> i64 {
    crate::world::worldgen::mth::pack_pos(x, y, z)
}

/// `Direction.Plane.HORIZONTAL`: north, east, south, west. Which way round comes first decides between two of the
/// same length.
const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// What a search knows of a place: its node, and what the place is to the mob.
#[derive(Clone, Copy, Default)]
struct Place {
    node: Option<u32>,
    ty: Option<PathType>,
}

/// The room a search works in, left (empty) for the next one.
#[derive(Default)]
struct Room {
    nodes: Vec<Node>,
    places: FxHashMap<i64, Place>,
    collisions: FxHashMap<[u64; 6], bool>,
    heap: Vec<u32>,
}

static ROOM: Kept<Room> = Kept::new();

impl Drop for Finder<'_> {
    fn drop(&mut self) {
        use std::mem::take;
        let (nodes, places) = (take(&mut self.nodes), take(&mut self.places));
        let mut room = Room { nodes, places, collisions: take(&mut self.collisions), heap: take(&mut self.heap) };
        room.nodes.clear();
        room.places.clear();
        room.collisions.clear();
        room.heap.clear();
        ROOM.put(room);
    }
}

/// One path search.
pub struct Finder<'a> {
    v: &'a dyn BlockView,
    m: &'a PathMob,
    /// What it is to the blocks it would run into.
    who: Who<'a>,
    eval: Eval,
    nodes: Vec<Node>,
    places: FxHashMap<i64, Place>,
    collisions: FxHashMap<[u64; 6], bool>,
    heap: Vec<u32>,
    /// Keep what was looked at (`Path::searched`).
    tell: bool,
    /// A plugin sent the mob (`Finder::sent`).
    sent: bool,
    ew: i32,
    eh: i32,
    ed: i32,
    mob_pos: [i32; 3],
    /// How many blocks were looked at.
    looked: i64,
}

/// A search ends once it has looked at this many blocks, as it does after so many places. Nobody of
/// vanilla's size comes near: something sixteen times as large takes thousands for every place.
const MOST_LOOKED: i64 = 1 << 20;

impl<'a> Finder<'a> {
    pub fn new(v: &'a dyn BlockView, m: &'a PathMob, eval: Eval) -> Finder<'a> {
        let ew = (m.width + 1.0).floor() as i32;
        let eh = (m.height + 1.0).floor() as i32;
        let Room { nodes, places, collisions, heap } = ROOM.take().unwrap_or_default();
        Finder {
            v,
            m,
            who: Who::thing_at(m.pos),
            eval,
            nodes,
            places,
            collisions,
            heap,
            tell: false,
            sent: false,
            ew,
            eh,
            ed: ew,
            mob_pos: m.block_pos(),
            looked: 0,
        }
    }

    /// The search is this mob's: some walk on powder snow.
    pub fn of(mut self, mob: &'a Mob) -> Finder<'a> {
        self.who = Who { feet: self.who.feet, at: self.who.at, ..Who::mob(mob) };
        self
    }

    /// `PathFinder.setCaptureDebug`.
    pub fn telling(mut self, tell: bool) -> Finder<'a> {
        self.tell = tell;
        self
    }

    /// A way a plugin asks for: it may be as long as is said, however often the search looks at its nodes.
    pub fn sent(mut self, sent: bool) -> Finder<'a> {
        self.sent = sent;
        self
    }

    fn node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let p = self.places.entry(key(x, y, z)).or_default();
        *p.node.get_or_insert_with(|| {
            self.nodes.push(Node::new(x, y, z));
            self.nodes.len() as u32 - 1
        })
    }

    // ----- heap -----

    fn heap_insert(&mut self, n: u32) {
        let i = self.heap.len();
        self.heap.push(n);
        self.nodes[n as usize].heap = i as i32;
        self.up(i);
    }
    fn heap_pop(&mut self) -> u32 {
        let top = self.heap[0];
        let last = self.heap.pop().unwrap();
        if !self.heap.is_empty() {
            self.heap[0] = last;
            self.nodes[last as usize].heap = 0;
            self.down(0);
        }
        self.nodes[top as usize].heap = -1;
        top
    }
    fn change_cost(&mut self, n: u32, cost: f32) {
        let old = self.nodes[n as usize].f;
        self.nodes[n as usize].f = cost;
        let i = self.nodes[n as usize].heap as usize;
        if cost < old { self.up(i) } else { self.down(i) }
    }
    fn up(&mut self, mut i: usize) {
        let n = self.heap[i];
        let cost = self.nodes[n as usize].f;
        while i > 0 {
            let p = (i - 1) >> 1;
            let pn = self.heap[p];
            if !(cost < self.nodes[pn as usize].f) {
                break;
            }
            self.heap[i] = pn;
            self.nodes[pn as usize].heap = i as i32;
            i = p;
        }
        self.heap[i] = n;
        self.nodes[n as usize].heap = i as i32;
    }
    fn down(&mut self, mut i: usize) {
        let n = self.heap[i];
        let cost = self.nodes[n as usize].f;
        let size = self.heap.len();
        loop {
            let l = 1 + (i << 1);
            let r = l + 1;
            if l >= size {
                break;
            }
            let ln = self.heap[l];
            let lc = self.nodes[ln as usize].f;
            let (rn, rc) = if r >= size { (u32::MAX, f32::INFINITY) } else { (self.heap[r], self.nodes[self.heap[r] as usize].f) };
            if lc < rc {
                if !(lc < cost) {
                    break;
                }
                self.heap[i] = ln;
                self.nodes[ln as usize].heap = i as i32;
                i = l;
            } else {
                if !(rc < cost) {
                    break;
                }
                self.heap[i] = rn;
                self.nodes[rn as usize].heap = i as i32;
                i = r;
            }
        }
        self.heap[i] = n;
        self.nodes[n as usize].heap = i as i32;
    }

    // ----- world queries -----

    #[inline]
    fn state(&self, x: i32, y: i32, z: i32) -> u16 {
        self.v.block(x, y, z)
    }
    #[inline]
    fn type_from_state(&self, x: i32, y: i32, z: i32) -> PathType {
        blocks::path_type(self.state(x, y, z))
    }
    fn floatable(&self, x: i32, y: i32, z: i32) -> bool {
        fluid::of(self.state(x, y, z)).is_in(&fluid::FLOATABLE)
    }
    fn has_collisions(&mut self, bb: &Aabb) -> bool {
        let k = [bb.min[0].to_bits(), bb.min[1].to_bits(), bb.min[2].to_bits(), bb.max[0].to_bits(), bb.max[1].to_bits(), bb.max[2].to_bits()];
        if let Some(&c) = self.collisions.get(&k) {
            return c;
        }
        let c = view::has_collision_for(self.v, &self.who, bb);
        self.looked += self.takes();
        self.collisions.insert(k, c);
        c
    }

    /// `WalkNodeEvaluator.getFloorLevel(level, pos)`.
    fn floor_level_static(&self, x: i32, y: i32, z: i32) -> f64 {
        let s = self.state(x, y - 1, z);
        (y - 1) as f64 + if view::has_shape(s) { view::shape_top(s) } else { 0.0 }
    }
    fn floor_level(&self, x: i32, y: i32, z: i32) -> f64 {
        let amphibious = matches!(self.eval, Eval::Amphibious { .. });
        if (self.m.can_float || amphibious) && self.floatable(x, y, z) { y as f64 + 0.5 } else { self.floor_level_static(x, y, z) }
    }

    /// `WalkNodeEvaluator.getPathTypeStatic`.
    fn walk_type(&self, x: i32, y: i32, z: i32) -> PathType {
        self.v.walk_type(x, y, z, self.m.min_y)
    }

    /// The evaluator's `getPathType` for one block.
    fn path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        // `Creaking.HomeNodeEvaluator`.
        if let Some(home) = self.m.home {
            let from = |p: [i32; 3]| (0..3).map(|a| (home[a] - p[a]) as f64).map(|d| d * d).sum::<f64>();
            let far = from([x, y, z]);
            if far > 1024.0 && far >= from(self.m.block_pos()) {
                return PathType::Blocked;
            }
        }
        match self.eval {
            Eval::Walk | Eval::Swim { .. } => self.walk_type(x, y, z),
            Eval::Amphibious { shallow } => {
                if shallow && super::kinds::frog::prefers_jump_to(self.state(x, y - 1, z)) {
                    return PathType::Open;
                }
                if self.type_from_state(x, y, z) == PathType::Water {
                    for (dx, dy, dz) in [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)] {
                        if self.type_from_state(x + dx, y + dy, z + dz) == PathType::Blocked {
                            return PathType::WaterBorder;
                        }
                    }
                    PathType::Water
                } else {
                    self.walk_type(x, y, z)
                }
            }
            Eval::Fly => {
                let mut t = self.type_from_state(x, y, z);
                if t == PathType::Open && y >= self.m.min_y + 1 {
                    let below = self.type_from_state(x, y - 1, z);
                    t = match below {
                        PathType::Fire | PathType::Lava => PathType::Fire,
                        PathType::Damaging => PathType::Damaging,
                        PathType::AvoidInAir => PathType::AvoidInAir,
                        PathType::Fence => {
                            if [x, y - 1, z] != self.mob_pos {
                                PathType::Fence
                            } else {
                                t
                            }
                        }
                        PathType::Walkable | PathType::Open | PathType::Water => PathType::Open,
                        _ => PathType::Walkable,
                    };
                }
                if t == PathType::Walkable || t == PathType::Open { self.v.danger_around(x, y, z).unwrap_or(t) } else { t }
            }
        }
    }

    /// `getPathTypeOfMob`: the worst type over the blocks the mob's box covers.
    fn type_of_mob(&mut self, x: i32, y: i32, z: i32) -> PathType {
        let takes = self.takes();
        if let Eval::Swim { .. } = self.eval {
            self.looked += takes;
            return self.swim_type_of_mob(x, y, z);
        }
        let mut set = 0u32;
        let mob = self.mob_pos;
        // Most of what a giant fills is air over all that stands there, and that is open to all.
        let mut high = self.eh;
        if takes > 512
            && self.m.home.is_none()
            && let Some(top) = self.v.above_all([x - 1, z - 1], [x + self.ew, z + self.ed])
        {
            high = (top + 1).saturating_sub(y).clamp(0, self.eh);
            if high < self.eh {
                set |= 1 << PathType::Open as u32;
            }
        }
        self.looked += self.ew as i64 * (high as i64 + 1) * self.ed as i64;
        for dx in 0..self.ew {
            for dy in 0..high {
                for dz in 0..self.ed {
                    let (xx, yy, zz) = (x + dx, y + dy, z + dz);
                    let mut t = self.path_type(xx, yy, zz);
                    if t == PathType::DoorWoodClosed && self.m.can_open_doors && self.m.can_pass_doors {
                        t = PathType::WalkableDoor;
                    }
                    if t == PathType::DoorOpen && !self.m.can_pass_doors {
                        t = PathType::Blocked;
                    }
                    if t == PathType::Rail
                        && self.path_type(mob[0], mob[1], mob[2]) != PathType::Rail
                        && self.path_type(mob[0], mob[1] - 1, mob[2]) != PathType::Rail
                    {
                        t = PathType::UnpassableRail;
                    }
                    set |= 1 << t as u32;
                }
            }
        }
        if set.count_ones() == 1 {
            return PathType::from_u8(set.trailing_zeros() as u8);
        }
        if set & (1 << PathType::Fence as u32) != 0 {
            return PathType::Fence;
        }
        if set & (1 << PathType::UnpassableRail as u32) != 0 {
            return PathType::UnpassableRail;
        }
        let mut worst = PathType::Blocked;
        let mut worst_malus = self.m.malus(worst);
        for i in 0..PATH_TYPES as u32 {
            if set & (1 << i) == 0 {
                continue;
            }
            let t = PathType::from_u8(i as u8);
            let malus = self.m.malus(t);
            if malus < 0.0 {
                return t;
            }
            if malus >= worst_malus {
                worst_malus = malus;
                worst = t;
            }
        }
        let current = self.path_type(x, y, z);
        if self.ew > 1 {
            let cheaper = self.m.malus(current) < worst_malus;
            if cheaper && self.m.malus(PathType::BigMobsCloseToDanger) < worst_malus { PathType::BigMobsCloseToDanger } else { worst }
        } else if current == PathType::Open && worst != PathType::Open && worst_malus == 0.0 {
            PathType::Open
        } else {
            worst
        }
    }

    fn swim_type_of_mob(&self, x: i32, y: i32, z: i32) -> PathType {
        let mut last = (x, y, z);
        for xx in x..x + self.ew {
            for yy in y..y + self.eh {
                for zz in z..z + self.ed {
                    last = (xx, yy, zz);
                    let s = self.state(xx, yy, zz);
                    let f = fluid::of(s);
                    let below = self.state(xx, yy - 1, zz);
                    if f.is_empty() && blocks::pathfindable_water(below) && crate::data::behavior::air(s) {
                        return PathType::Breach;
                    }
                    if !f.is_water() {
                        return PathType::Blocked;
                    }
                }
            }
        }
        // Vanilla checks the last position the loop visited.
        let s = self.state(last.0, last.1, last.2);
        if blocks::pathfindable_water(s) { PathType::Water } else { PathType::Blocked }
    }

    /// How many blocks it fills.
    fn takes(&self) -> i64 {
        self.ew as i64 * self.eh as i64 * self.ed as i64
    }

    fn cached_type(&mut self, x: i32, y: i32, z: i32) -> PathType {
        let k = key(x, y, z);
        if let Some(Place { ty: Some(t), .. }) = self.places.get(&k) {
            return *t;
        }
        let t = self.type_of_mob(x, y, z);
        self.places.entry(k).or_default().ty = Some(t);
        t
    }

    // ----- walking -----

    fn can_start_at(&mut self, x: i32, y: i32, z: i32) -> bool {
        let t = self.cached_type(x, y, z);
        match self.eval {
            Eval::Fly => self.m.malus(t) >= 0.0,
            _ => t != PathType::Open && self.m.malus(t) >= 0.0,
        }
    }

    fn start_node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let n = self.node(x, y, z);
        let t = self.cached_type(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.ty = t;
        node.cost_malus = self.m.malus(t);
        n
    }

    fn start(&mut self) -> Option<u32> {
        let m = self.m;
        let bb = m.bb();
        match self.eval {
            Eval::Swim { .. } => {
                return Some(self.node(bb.min[0].floor() as i32, (bb.min[1] + 0.5).floor() as i32, bb.min[2].floor() as i32));
            }
            Eval::Amphibious { shallow } if m.in_water => {
                let up = if shallow { 0.0 } else { 0.5 };
                return Some(self.start_node(bb.min[0].floor() as i32, (bb.min[1] + up).floor() as i32, bb.min[2].floor() as i32));
            }
            Eval::Fly => {
                let (bx, bz) = (m.pos[0].floor() as i32, m.pos[2].floor() as i32);
                let mut y;
                if m.can_float && m.in_water {
                    y = m.pos[1].floor() as i32;
                    while crate::data::blocks::registry().block_of(self.state(bx, y, bz)).name == "water" {
                        y += 1;
                    }
                } else {
                    y = (m.pos[1] + 0.5).floor() as i32;
                }
                if !self.can_start_at(bx, y, bz) {
                    let by = m.pos[1].floor() as i32;
                    for (cx, cz) in [(bb.min[0], bb.min[2]), (bb.min[0], bb.max[2]), (bb.max[0], bb.min[2]), (bb.max[0], bb.max[2])] {
                        let (cx, cz) = (cx.floor() as i32, cz.floor() as i32);
                        if self.can_start_at(cx, by, cz) {
                            return Some(self.start_node(cx, by, cz));
                        }
                    }
                }
                return Some(self.start_node(bx, y, bz));
            }
            _ => {}
        }
        let (bx, bz) = (m.pos[0].floor() as i32, m.pos[2].floor() as i32);
        let mut y = m.pos[1].floor() as i32;
        let state = self.state(bx, y, bz);
        let lava = |s: u16| fluid::of(s).is_lava();
        if !(m.stands_on_lava && lava(state)) {
            if m.can_float && m.in_floatable {
                while self.floatable(bx, y, bz) {
                    y += 1;
                }
                y -= 1;
            } else if m.on_ground {
                y = (m.pos[1] + 0.5).floor() as i32;
            } else {
                let mut cy = (m.pos[1] + 1.0).floor() as i32;
                while cy > m.min_y {
                    y = cy;
                    cy -= 1;
                    let below = self.state(bx, cy, bz);
                    if below != ids::AIR && !blocks::pathfindable_land(below) {
                        break;
                    }
                }
            }
        } else {
            while lava(self.state(bx, y, bz)) {
                y += 1;
            }
            y -= 1;
        }
        if !self.can_start_at(bx, y, bz) {
            for (cx, cz) in [(bb.min[0], bb.min[2]), (bb.min[0], bb.max[2]), (bb.max[0], bb.min[2]), (bb.max[0], bb.max[2])] {
                let (cx, cz) = (cx.floor() as i32, cz.floor() as i32);
                if self.can_start_at(cx, y, cz) {
                    return Some(self.start_node(cx, y, cz));
                }
            }
        }
        Some(self.start_node(bx, y, bz))
    }

    fn update_cost_to_max(&mut self, x: i32, y: i32, z: i32, t: PathType, cost: f32) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.ty = t;
        node.cost_malus = node.cost_malus.max(cost);
        n
    }
    fn blocked_node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.ty = PathType::Blocked;
        node.cost_malus = -1.0;
        n
    }
    fn closed_node(&mut self, x: i32, y: i32, z: i32, t: PathType) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.closed = true;
        node.ty = t;
        node.cost_malus = t.malus();
        n
    }

    fn partial(t: PathType) -> bool {
        matches!(t, PathType::Fence | PathType::DoorWoodClosed | PathType::DoorIronClosed)
    }

    fn can_reach_without_collision(&mut self, n: u32) -> bool {
        let m = self.m;
        let mut bb = m.bb();
        let node = &self.nodes[n as usize];
        let size = [bb.max[0] - bb.min[0], bb.max[1] - bb.min[1], bb.max[2] - bb.min[2]];
        let mut d = [node.x as f64 - m.pos[0] + size[0] / 2.0, node.y as f64 - m.pos[1] + size[1] / 2.0, node.z as f64 - m.pos[2] + size[2] / 2.0];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let avg = (size[0] + size[1] + size[2]) / 3.0;
        let steps = (len / avg).ceil().max(1.0) as i32;
        for a in &mut d {
            *a *= 1.0 / steps as f64;
        }
        for _ in 1..=steps {
            bb = Aabb { min: [bb.min[0] + d[0], bb.min[1] + d[1], bb.min[2] + d[2]], max: [bb.max[0] + d[0], bb.max[1] + d[1], bb.max[2] + d[2]] };
            if self.has_collisions(&bb) {
                return false;
            }
        }
        true
    }

    /// Whether it goes down deeper than a step in some of the places it takes there.
    fn over_edge(&self, x: i32, y: i32, z: i32) -> bool {
        let deep = |x, z| self.path_type(x, y, z) == PathType::Open && self.path_type(x, y - 1, z) != PathType::Walkable;
        (x..x + self.ew).any(|x| (z..z + self.ed).any(|z| deep(x, z)))
    }

    fn jump_height(&self) -> f64 {
        1.125f64.max(self.m.step as f64)
    }

    #[allow(clippy::too_many_arguments)]
    fn find_accepted(&mut self, x: i32, y: i32, z: i32, jump: i32, height: f64, dir: (i32, i32), current: PathType) -> Option<u32> {
        let amphibious = matches!(self.eval, Eval::Amphibious { .. });
        let floor = self.floor_level(x, y, z);
        if floor - height > self.jump_height() {
            return None;
        }
        let t = self.cached_type(x, y, z);
        let mut cost = self.m.malus(t);
        if cost >= 0.0 && self.m.askew && t != PathType::Open && self.over_edge(x, y, z) {
            cost = cost.max(OVER_EDGE);
        }
        let mut best = None;
        if cost >= 0.0 {
            best = Some(self.update_cost_to_max(x, y, z, t, cost));
        }
        if Self::partial(current) {
            if let Some(b) = best {
                if self.nodes[b as usize].cost_malus >= 0.0 && !self.can_reach_without_collision(b) {
                    best = None;
                }
            }
        }
        if t == PathType::Walkable || (amphibious && t == PathType::Water) {
            return best;
        }
        let best_bad = best.is_none_or(|b| self.nodes[b as usize].cost_malus < 0.0);
        if best_bad
            && jump > 0
            && (t != PathType::Fence || self.m.can_walk_over_fences)
            && t != PathType::UnpassableRail
            && t != PathType::DropDown
            && t != PathType::PowderSnow
        {
            best = self.try_jump_on(x, y, z, jump, height, dir, current);
        } else if !amphibious && t == PathType::Water && !self.m.can_float {
            best = self.first_non_water_below(x, y, z, best);
        } else if t == PathType::Open {
            best = Some(self.first_ground_below(x, y, z));
        } else if Self::partial(t) && best.is_none() {
            best = Some(self.closed_node(x, y, z, t));
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    fn try_jump_on(&mut self, x: i32, y: i32, z: i32, jump: i32, height: f64, dir: (i32, i32), current: PathType) -> Option<u32> {
        let above = self.find_accepted(x, y + 1, z, jump - 1, height, dir, current)?;
        if self.m.width >= 1.0 {
            return Some(above);
        }
        let at = &self.nodes[above as usize];
        if at.ty != PathType::Open && at.ty != PathType::Walkable {
            return Some(above);
        }
        let (ax, ay, az) = (at.x, at.y, at.z);
        let cx = (x - dir.0) as f64 + 0.5;
        let cz = (z - dir.1) as f64 + 0.5;
        let hw = self.m.width as f64 / 2.0;
        let from = self.floor_level(cx.floor() as i32, y + 1, cz.floor() as i32) + 0.001;
        let to = self.m.height as f64 + self.floor_level(ax, ay, az) - 0.002;
        // (`AABB` puts the ends in order: for flat mobs `to` can be the lower one.)
        let bb = Aabb { min: [cx - hw, from.min(to), cz - hw], max: [cx + hw, from.max(to), cz + hw] };
        if self.has_collisions(&bb) { None } else { Some(above) }
    }

    fn first_non_water_below(&mut self, x: i32, mut y: i32, z: i32, mut best: Option<u32>) -> Option<u32> {
        y -= 1;
        while y > self.m.min_y {
            let t = self.cached_type(x, y, z);
            if t != PathType::Water {
                return best;
            }
            best = Some(self.update_cost_to_max(x, y, z, t, self.m.malus(t)));
            y -= 1;
        }
        best
    }

    fn first_ground_below(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let mut cy = y - 1;
        while cy >= self.m.min_y {
            if y - cy > self.m.max_fall {
                return self.blocked_node(x, cy, z);
            }
            let t = self.cached_type(x, cy, z);
            let cost = self.m.malus(t);
            if t != PathType::Open {
                return if cost >= 0.0 { self.update_cost_to_max(x, cy, z, t, cost) } else { self.blocked_node(x, cy, z) };
            }
            cy -= 1;
        }
        self.blocked_node(x, y, z)
    }

    fn neighbor_valid(&self, n: Option<u32>, current: u32) -> bool {
        match n {
            None => false,
            Some(n) => {
                let node = &self.nodes[n as usize];
                !node.closed && (node.cost_malus >= 0.0 || self.nodes[current as usize].cost_malus < 0.0)
            }
        }
    }

    fn diagonal_valid(&self, pos: u32, ew: Option<u32>, ns: Option<u32>) -> bool {
        let (Some(ew), Some(ns)) = (ew, ns) else {
            return false;
        };
        let (p, ew, ns) = (&self.nodes[pos as usize], &self.nodes[ew as usize], &self.nodes[ns as usize]);
        if ns.y > p.y || ew.y > p.y {
            return false;
        }
        if ew.ty == PathType::WalkableDoor || ns.ty == PathType::WalkableDoor {
            return false;
        }
        if self.m.width > 1.0 && (ew.cost_malus > 0.0 || ns.cost_malus > 0.0) {
            return false;
        }
        let posts = ns.ty == PathType::Fence && ew.ty == PathType::Fence && (self.m.width as f64) < 0.5;
        (ns.y < p.y || ns.cost_malus >= 0.0 || posts) && (ew.y < p.y || ew.cost_malus >= 0.0 || posts)
    }

    fn diagonal_node_valid(&self, n: Option<u32>) -> bool {
        match n {
            None => false,
            Some(n) => {
                let node = &self.nodes[n as usize];
                !node.closed && node.ty != PathType::WalkableDoor && node.cost_malus >= 0.0
            }
        }
    }

    fn walk_neighbors(&mut self, out: &mut Vec<u32>, cur: u32) {
        let (x, y, z) = (self.nodes[cur as usize].x, self.nodes[cur as usize].y, self.nodes[cur as usize].z);
        let above = self.cached_type(x, y + 1, z);
        let current = self.cached_type(x, y, z);
        let jump = if self.m.malus(above) >= 0.0 && current != PathType::Sticky { self.m.step.max(1.0).floor() as i32 } else { 0 };
        let height = self.floor_level(x, y, z);
        let mut sides = [None; 4];
        for (i, d) in HORIZONTAL.iter().enumerate() {
            let n = self.find_accepted(x + d.0, y, z + d.1, jump, height, *d, current);
            sides[i] = n;
            if self.neighbor_valid(n, cur) {
                out.push(n.unwrap());
            }
        }
        for (i, d) in HORIZONTAL.iter().enumerate() {
            let j = (i + 1) % 4; // clockwise
            let d2 = HORIZONTAL[j];
            if self.diagonal_valid(cur, sides[i], sides[j]) {
                let n = self.find_accepted(x + d.0 + d2.0, y, z + d.1 + d2.1, jump, height, *d, current);
                if self.diagonal_node_valid(n) {
                    out.push(n.unwrap());
                }
            }
        }
        if let Eval::Amphibious { shallow } = self.eval {
            let up = self.find_accepted(x, y + 1, z, (jump - 1).max(0), height, (0, 0), current);
            let down = self.find_accepted(x, y - 1, z, jump, height, (0, 0), current);
            if self.neighbor_valid(up, cur) && self.nodes[up.unwrap() as usize].ty == PathType::Water {
                out.push(up.unwrap());
            }
            if self.neighbor_valid(down, cur) && self.nodes[down.unwrap() as usize].ty == PathType::Water && current != PathType::DropDown {
                out.push(down.unwrap());
            }
            if shallow {
                for &n in out.iter() {
                    let node = &mut self.nodes[n as usize];
                    if node.ty == PathType::Water && node.y < self.m.sea_level - 10 {
                        node.cost_malus += 1.0;
                    }
                }
            }
        }
    }

    // ----- swimming -----

    fn swim_accepted(&mut self, x: i32, y: i32, z: i32, breach: bool) -> Option<u32> {
        let t = self.cached_type(x, y, z);
        if (breach && t == PathType::Breach) || t == PathType::Water {
            let cost = self.m.malus(t);
            if cost >= 0.0 {
                let n = self.node(x, y, z);
                let empty = fluid::of(self.state(x, y, z)).is_empty();
                let node = &mut self.nodes[n as usize];
                node.ty = t;
                node.cost_malus = node.cost_malus.max(cost);
                if empty {
                    node.cost_malus += 8.0;
                }
                return Some(n);
            }
        }
        None
    }

    fn swim_neighbors(&mut self, out: &mut Vec<u32>, cur: u32, breach: bool) {
        let (x, y, z) = (self.nodes[cur as usize].x, self.nodes[cur as usize].y, self.nodes[cur as usize].z);
        // Direction.values(): down, up, north, south, west, east.
        let dirs = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)];
        let mut got = [None; 6];
        for (i, d) in dirs.iter().enumerate() {
            let n = self.swim_accepted(x + d.0, y + d.1, z + d.2, breach);
            got[i] = n;
            if n.is_some_and(|n| !self.nodes[n as usize].closed) {
                out.push(n.unwrap());
            }
        }
        let has_malus = |f: &Self, n: Option<u32>| n.is_some_and(|n| f.nodes[n as usize].cost_malus >= 0.0);
        // (And the one clockwise of each.)
        let idx = |d: (i32, i32)| match d {
            (0, 1) => 3,
            (-1, 0) => 4,
            (0, -1) => 2,
            _ => 5,
        };
        for i in 0..4 {
            let d = HORIZONTAL[i];
            let d2 = HORIZONTAL[(i + 1) % 4];
            if has_malus(self, got[idx(d)]) && has_malus(self, got[idx(d2)]) {
                let n = self.swim_accepted(x + d.0 + d2.0, y, z + d.1 + d2.1, breach);
                if n.is_some_and(|n| !self.nodes[n as usize].closed) {
                    out.push(n.unwrap());
                }
            }
        }
    }

    // ----- flying -----

    fn fly_accepted(&mut self, x: i32, y: i32, z: i32) -> Option<u32> {
        let t = self.cached_type(x, y, z);
        let cost = self.m.malus(t);
        if cost < 0.0 {
            return None;
        }
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.ty = t;
        node.cost_malus = node.cost_malus.max(cost);
        if t == PathType::Walkable {
            node.cost_malus += 1.0;
        }
        Some(n)
    }

    fn fly_neighbors(&mut self, out: &mut Vec<u32>, cur: u32) {
        let (x, y, z) = (self.nodes[cur as usize].x, self.nodes[cur as usize].y, self.nodes[cur as usize].z);
        let a = |f: &mut Self, dx: i32, dy: i32, dz: i32| f.fly_accepted(x + dx, y + dy, z + dz);
        let open = |f: &Self, n: Option<u32>| n.is_some_and(|n| !f.nodes[n as usize].closed);
        let ok = |f: &Self, n: Option<u32>| n.is_some_and(|n| f.nodes[n as usize].cost_malus >= 0.0);
        let south = a(self, 0, 0, 1);
        let west = a(self, -1, 0, 0);
        let east = a(self, 1, 0, 0);
        let north = a(self, 0, 0, -1);
        let up = a(self, 0, 1, 0);
        let down = a(self, 0, -1, 0);
        for n in [south, west, east, north, up, down] {
            if open(self, n) {
                out.push(n.unwrap());
            }
        }
        let su = a(self, 0, 1, 1);
        let wu = a(self, -1, 1, 0);
        let eu = a(self, 1, 1, 0);
        let nu = a(self, 0, 1, -1);
        let sd = a(self, 0, -1, 1);
        let wd = a(self, -1, -1, 0);
        let ed = a(self, 1, -1, 0);
        let nd = a(self, 0, -1, -1);
        let ne = a(self, 1, 0, -1);
        let se = a(self, 1, 0, 1);
        let nw = a(self, -1, 0, -1);
        let sw = a(self, -1, 0, 1);
        for (n, p, q) in [
            (su, south, up),
            (wu, west, up),
            (eu, east, up),
            (nu, north, up),
            (sd, south, down),
            (wd, west, down),
            (ed, east, down),
            (nd, north, down),
            (ne, north, east),
            (se, south, east),
            (nw, north, west),
            (sw, south, west),
        ] {
            if open(self, n) && ok(self, p) && ok(self, q) {
                out.push(n.unwrap());
            }
        }
        let corners = [
            ((1, 1, -1), ne, north, east, up, nu, eu),
            ((1, 1, 1), se, south, east, up, su, eu),
            ((-1, 1, -1), nw, north, west, up, nu, wu),
            ((-1, 1, 1), sw, south, west, up, su, wu),
            ((1, -1, -1), ne, north, east, down, nd, ed),
            ((1, -1, 1), se, south, east, down, sd, ed),
            ((-1, -1, -1), nw, north, west, down, nd, wd),
            ((-1, -1, 1), sw, south, west, down, sd, wd),
        ];
        for ((dx, dy, dz), a1, a2, a3, a4, a5, a6) in corners {
            let n = a(self, dx, dy, dz);
            if open(self, n) && [a1, a2, a3, a4, a5, a6].iter().all(|&o| ok(self, o)) {
                out.push(n.unwrap());
            }
        }
    }

    fn neighbors(&mut self, out: &mut Vec<u32>, cur: u32) {
        out.clear();
        match self.eval {
            Eval::Walk | Eval::Amphibious { .. } => self.walk_neighbors(out, cur),
            Eval::Swim { breach } => self.swim_neighbors(out, cur, breach),
            Eval::Fly => self.fly_neighbors(out, cur),
        }
    }

    /// Search from the mob towards any of `targets`; the shortest path that reaches one
    /// within `reach` (Manhattan distance), else the one ending closest.
    pub fn find(mut self, targets: &[[i32; 3]], max_len: f32, reach: i32, max_visited: i32) -> Option<Path> {
        let from = self.start()?;
        let mut ts: Vec<Target> = targets
            .iter()
            .map(|&p| {
                let p = if let Eval::Amphibious { .. } = self.eval { [p[0], p[1], p[2]] } else { p };
                Target { pos: p, best_h: f32::MAX, best: u32::MAX, reached: false }
            })
            .collect();
        let best_h = |f: &Self, ts: &mut [Target], n: u32| {
            let node = &f.nodes[n as usize];
            let mut best = f32::MAX;
            for t in ts.iter_mut() {
                let h = node.dist(t.pos[0], t.pos[1], t.pos[2]);
                if h < t.best_h {
                    t.best_h = h;
                    t.best = n;
                }
                best = best.min(h);
            }
            best
        };
        self.nodes[from as usize].g = 0.0;
        let h = best_h(&self, &mut ts, from);
        self.nodes[from as usize].h = h;
        self.nodes[from as usize].f = h;
        self.heap_insert(from);
        let mut count = 0;
        let mut neigh = Vec::with_capacity(32);
        let (fx, fy, fz) = (self.nodes[from as usize].x, self.nodes[from as usize].y, self.nodes[from as usize].z);
        let mut any_reached = false;
        let mut looked_at = Vec::new();
        while !self.heap.is_empty() {
            count += 1;
            if count >= max_visited || self.looked >= MOST_LOOKED {
                break;
            }
            let cur = self.heap_pop();
            self.nodes[cur as usize].closed = true;
            for t in ts.iter_mut() {
                if self.nodes[cur as usize].manhattan(t.pos) <= reach as f32 {
                    t.reached = true;
                    any_reached = true;
                }
            }
            if any_reached {
                break;
            }
            if self.tell {
                looked_at.push(cur);
            }
            if self.nodes[cur as usize].dist(fx, fy, fz) >= max_len {
                continue;
            }
            self.neighbors(&mut neigh, cur);
            for &n in &neigh {
                let (c, nn) = (&self.nodes[cur as usize], &self.nodes[n as usize]);
                let d = c.dist(nn.x, if self.m.flat { c.y } else { nn.y }, nn.z);
                let walked = c.walked + d;
                let g = c.g + d + nn.cost_malus;
                let in_open = nn.heap >= 0;
                if !self.sent {
                    // (Vanilla notes it also when the way there from here is not the one it takes, so
                    // that long ways round seem longer than they are.)
                    self.nodes[n as usize].walked = walked;
                }
                if walked < max_len && (!in_open || g < self.nodes[n as usize].g) {
                    self.nodes[n as usize].walked = walked;
                    self.nodes[n as usize].came_from = cur;
                    self.nodes[n as usize].g = g;
                    let h = best_h(&self, &mut ts, n) * 1.5;
                    self.nodes[n as usize].h = h;
                    if in_open {
                        self.change_cost(n, g + h);
                    } else {
                        self.nodes[n as usize].f = g + h;
                        self.heap_insert(n);
                    }
                }
            }
        }
        let mut best: Option<Path> = None;
        for t in &ts {
            if any_reached && !t.reached {
                continue;
            }
            if t.best == u32::MAX {
                continue;
            }
            let p = self.reconstruct(t.best, t.pos, t.reached);
            let better = match &best {
                None => true,
                Some(b) if any_reached => p.nodes.len() < b.nodes.len(),
                Some(b) => p.dist_to_target < b.dist_to_target || (p.dist_to_target == b.dist_to_target && p.nodes.len() < b.nodes.len()),
            };
            if better {
                best = Some(p);
            }
        }
        if self.tell
            && let Some(p) = &mut best
        {
            let open = self.heap.iter().map(|&n| self.nodes[n as usize].clone()).collect();
            let closed = looked_at.iter().map(|&n| self.nodes[n as usize].clone()).collect();
            let targets = ts.iter().map(|t| Node::new(t.pos[0], t.pos[1], t.pos[2])).collect();
            p.searched = Some(Arc::new(Searched { open, closed, targets }));
        }
        best
    }

    fn reconstruct(&self, end: u32, target: [i32; 3], reached: bool) -> Path {
        let mut nodes = Vec::new();
        let mut n = end;
        loop {
            nodes.push(self.nodes[n as usize].clone());
            let c = self.nodes[n as usize].came_from;
            if c == u32::MAX {
                break;
            }
            n = c;
        }
        nodes.reverse();
        let dist = nodes.last().map_or(f32::MAX, |l| l.manhattan(target));
        Path { nodes, next: 0, target, dist_to_target: dist, reached, searched: None, deck: None }
    }

    /// The type of one position for this mob (used by `MoveControl` strafing checks).
    pub fn type_at(&mut self, x: i32, y: i32, z: i32) -> PathType {
        self.path_type(x, y, z)
    }
}

/// `WalkNodeEvaluator.getFloorLevel`: the top of the collision shape under a position.
pub fn floor_level(v: &dyn BlockView, x: i32, y: i32, z: i32) -> f64 {
    let s = v.block(x, y - 1, z);
    (y - 1) as f64 + if view::has_shape(s) { view::shape_top(s) } else { 0.0 }
}

/// `WalkNodeEvaluator.getPathTypeStatic`, worked out from the blocks (`BlockView::walk_type`
/// may know it).
pub fn walk_type_of<V: BlockView + ?Sized>(v: &V, x: i32, y: i32, z: i32, min_y: i32) -> PathType {
    let t = blocks::path_type(v.block(x, y, z));
    if t != PathType::Open || y <= min_y {
        return t;
    }
    match blocks::path_type(v.block(x, y - 1, z)) {
        PathType::Open | PathType::Water | PathType::Lava | PathType::Walkable => PathType::Open,
        PathType::Fire => PathType::Fire,
        PathType::Damaging => PathType::Damaging,
        PathType::Sticky => PathType::Sticky,
        PathType::PowderSnow => PathType::OnTopOfPowderSnow,
        PathType::DamageCautious => PathType::DamageCautious,
        PathType::DropDown => PathType::OnTopOfDropDown,
        _ => v.danger_around(x, y, z).unwrap_or(PathType::Walkable),
    }
}

/// What `danger_around` can say.
pub const DANGERS: [Option<PathType>; 5] =
    [None, Some(PathType::DamagingInNeighbor), Some(PathType::FireInNeighbor), Some(PathType::WaterBorder), Some(PathType::DamageCautious)];

/// `WalkNodeEvaluator.checkNeighbourBlocks`, worked out from the blocks (`BlockView::danger_around`
/// may know it): the first of the 24 around, not straight above or below, that is a danger.
pub fn danger_around_of<V: BlockView + ?Sized>(v: &V, x: i32, y: i32, z: i32) -> Option<PathType> {
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                match blocks::path_type(v.block(x + dx, y + dy, z + dz)) {
                    PathType::Damaging => return Some(PathType::DamagingInNeighbor),
                    PathType::Fire | PathType::Lava => return Some(PathType::FireInNeighbor),
                    PathType::Water => return Some(PathType::WaterBorder),
                    PathType::DamageCautious => return Some(PathType::DamageCautious),
                    _ => {}
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::view::TestView;

    fn walker(pos: [f64; 3]) -> PathMob {
        let mut malus = [0.0; PATH_TYPES];
        for i in 0..PATH_TYPES {
            malus[i] = PathType::from_u8(i as u8).malus();
        }
        PathMob {
            pos,
            width: 0.6,
            height: 1.95,
            step: 0.6,
            on_ground: true,
            in_water: false,
            in_floatable: false,
            malus,
            can_float: false,
            can_open_doors: false,
            can_pass_doors: true,
            can_walk_over_fences: false,
            stands_on_lava: false,
            max_fall: 3,
            min_y: -64,
            sea_level: 63,
            home: None,
            flat: false,
            askew: false,
        }
    }

    /// (Sixteen times as large, and with a plugin's or a command's view of 2048 blocks: vanilla looks at
    /// a hundred million blocks then.)
    #[test]
    fn a_giant_gives_up_sooner() {
        let mut v = TestView::new();
        v.floor(63, 60, "stone");
        let m = PathMob { width: 9.6, height: 31.2, ..walker([0.5, 64.0, 0.5]) };
        let p = Finder::new(&v, &m, Eval::Walk).find(&[[90, 64, 20]], 2048.0, 1, 2048 * 16).unwrap();
        assert!(!p.reached && p.nodes.last().unwrap().x > 5, "it goes where it came nearest");
        // One of vanilla's size finds out that there is no way.
        let p = Finder::new(&v, &walker([0.5, 64.0, 0.5]), Eval::Walk).find(&[[90, 64, 20]], 2048.0, 1, 2048 * 16).unwrap();
        assert!(!p.reached && p.nodes.last().unwrap().x > 58);
    }

    #[test]
    fn walks_around_a_wall() {
        let mut v = TestView::new();
        v.floor(-1, 12, "stone");
        // A wall at x = 2 from z = -5 to 5, two blocks high.
        for z in -5..=5 {
            v.set(2, 0, z, "stone");
            v.set(2, 1, z, "stone");
        }
        let m = walker([0.5, 0.0, 0.5]);
        let p = Finder::new(&v, &m, Eval::Walk).find(&[[5, 0, 0]], 32.0, 0, 512).expect("a path");
        assert!(p.reached, "should reach the target");
        assert_eq!(p.end().unwrap().pos(), [5, 0, 0]);
        assert!(p.nodes.iter().all(|n| n.x != 2 || n.z.abs() > 5), "path must not cross the wall");
        assert!(p.nodes.len() > 6);
    }

    /// Neighbours are looked at in vanilla's order (north, east, south, west), which decides between
    /// ways that cost the same.
    #[test]
    fn of_two_equal_ways_takes_the_one_vanilla_takes() {
        let mut v = TestView::new();
        v.floor(-1, 12, "stone");
        for z in -1..=1 {
            v.set(2, 0, z, "stone");
            v.set(2, 1, z, "stone");
        }
        let m = walker([0.5, 0.0, 0.5]);
        let p = Finder::new(&v, &m, Eval::Walk).find(&[[4, 0, 0]], 32.0, 0, 512).expect("a path");
        let way: Vec<_> = p.nodes.iter().map(|n| (n.x, n.z)).collect();
        assert_eq!(way, [(0, 0), (1, 1), (1, 2), (2, 2), (3, 2), (4, 1), (4, 0)]);
    }

    #[test]
    fn climbs_one_block_but_not_two() {
        let mut v = TestView::new();
        v.floor(-1, 6, "stone");
        for z in -6..=6 {
            v.set(2, 0, z, "stone");
        }
        let m = walker([0.5, 0.0, 0.5]);
        let p = Finder::new(&v, &m, Eval::Walk).find(&[[4, 0, 0]], 32.0, 0, 512).expect("a path");
        assert!(p.reached);
        assert!(p.nodes.iter().any(|n| n.y == 1 && n.x == 2), "path must step onto the one-block wall");
        // A fence can't be stepped over.
        let mut v = TestView::new();
        v.floor(-1, 6, "stone");
        for z in -6..=6 {
            v.set(2, 0, z, "oak_fence");
        }
        let p = Finder::new(&v, &m, Eval::Walk).find(&[[4, 0, 0]], 32.0, 0, 512);
        assert!(p.is_none_or(|p| !p.reached));
    }

    #[test]
    fn swims_and_flies() {
        let mut v = TestView::new();
        for x in -4..=4 {
            for z in -4..=4 {
                for y in -3..=0 {
                    v.set(x, y, z, "water");
                }
            }
        }
        let mut m = walker([0.5, -2.0, 0.5]);
        m.width = 0.5;
        m.height = 0.3;
        m.malus[PathType::Water as usize] = 0.0;
        let p = Finder::new(&v, &m, Eval::Swim { breach: false }).find(&[[3, -3, 3]], 32.0, 0, 512).expect("swim path");
        assert!(p.reached);
        let v = TestView::new();
        let mut m = walker([0.5, 10.0, 0.5]);
        m.on_ground = false;
        let p = Finder::new(&v, &m, Eval::Fly).find(&[[4, 14, -3]], 32.0, 0, 512).expect("fly path");
        assert!(p.reached);
    }
}
