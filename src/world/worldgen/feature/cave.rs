//! Cave decoration: vegetation patches (moss, clay pools), multiface growth (glow lichen,
//! sculk veins), azalea root systems and underwater magma.

use super::super::providers::{IntP, Whole};
use super::super::rand::Random;
use super::basic::{between_closed, can_attach_to, holds_face};
use super::level::*;
use super::placement::Placed;
use super::predicate::*;
use super::state::{StateP, provider};
use super::survive::can_survive;
use super::{Feature, Features, Place, placed};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "vegetation_patch" | "waterlogged_vegetation_patch" => Arc::new(VegetationPatch {
            replaceable: BlockSet::parse(field(v, "replaceable")?)?,
            ground: provider(field(v, "ground_state")?)?,
            vegetation: placed(field(v, "vegetation_feature")?)?,
            inwards: if str_of(v, "surface")? == "ceiling" { Dir::Up } else { Dir::Down },
            depth: IntP::parse(field(v, "depth")?)?,
            extra_bottom: float(v, "extra_bottom_block_chance")?,
            vertical_range: int(v, "vertical_range")?,
            vegetation_chance: float(v, "vegetation_chance")?,
            xz_radius: IntP::parse(field(v, "xz_radius")?)?,
            extra_edge: float(v, "extra_edge_column_chance")?,
            waterlogged: t == "waterlogged_vegetation_patch",
        }),
        "multiface_growth" => {
            let block = block_index(strip(str_of(v, "block")?));
            Arc::new(MultifaceGrowth {
                block,
                sculk: block_name(crate::data::blocks::registry().blocks[block as usize].default) == "sculk_vein",
                search_range: int_or(v, "search_range", 10),
                floor: bool_or(v, "can_place_on_floor", false),
                ceiling: bool_or(v, "can_place_on_ceiling", false),
                wall: bool_or(v, "can_place_on_wall", false),
                spread_chance: float_or(v, "chance_of_spreading", 0.5),
                placed_on: BlockSet::parse(field(v, "can_be_placed_on")?)?,
            })
        }
        "root_system" => Arc::new(RootSystem {
            tree: placed(field(v, "feature")?)?,
            space: int(v, "required_vertical_space_for_tree")?,
            level_test: int(v, "level_test_distance")?,
            max_deviation: int(v, "max_level_deviation")?,
            root_radius: int(v, "root_radius")?,
            root_replaceable: BlockSet::parse(field(v, "root_replaceable")?)?,
            root_state: provider(field(v, "root_state_provider")?)?,
            root_attempts: int(v, "root_placement_attempts")?,
            column_max: int(v, "root_column_max_height")?,
            hanging_radius: int(v, "hanging_root_radius")?,
            hanging_span: int(v, "hanging_roots_vertical_span")?,
            hanging_state: provider(field(v, "hanging_root_state_provider")?)?,
            hanging_attempts: int(v, "hanging_root_placement_attempts")?,
            water: int(v, "allowed_vertical_water_for_tree")?,
            allowed: BlockPred::parse(field(v, "allowed_tree_position")?)?,
        }),
        "geode" => Arc::new(parse_geode(v)?),
        "underwater_magma" => Arc::new(UnderwaterMagma {
            search: int(v, "floor_search_range")?,
            radius: int(v, "placement_radius_around_floor")?,
            chance: float(v, "placement_probability_per_valid_position")?,
        }),
        _ => return Ok(None),
    }))
}

/// `Column.scan`: (floor, ceiling) around `p`, or None when `p` is not inside.
pub fn column_scan(l: &Region, p: P, range: i32, inside: impl Fn(u16) -> bool, edge: impl Fn(u16) -> bool) -> Option<(Option<i32>, Option<i32>)> {
    if !inside(l.get(p)) {
        return None;
    }
    let scan = |d: i32| {
        let mut y = p.y;
        let mut i = 1;
        while i < range && inside(l.get(p.at_y(y))) {
            y += d;
            i += 1;
        }
        if edge(l.get(p.at_y(y))) { Some(y) } else { None }
    };
    let ceiling = scan(1);
    let floor = scan(-1);
    Some((floor, ceiling))
}

// ---------------------------------------------------------------- vegetation patch

struct VegetationPatch {
    replaceable: BlockSet,
    ground: Arc<StateP>,
    vegetation: Arc<Placed>,
    inwards: Dir,
    depth: IntP,
    extra_bottom: f32,
    vertical_range: i32,
    vegetation_chance: f32,
    xz_radius: IntP,
    extra_edge: f32,
    waterlogged: bool,
}

impl VegetationPatch {
    fn ground_patch(&self, l: &mut Region, r: &mut Random, o: P, xr: i32, zr: i32) -> JSet {
        let inwards = self.inwards;
        let outwards = inwards.opposite();
        let mut surface = JSet::new();
        for dx in -xr..=xr {
            let xe = dx == -xr || dx == xr;
            for dz in -zr..=zr {
                let ze = dz == -zr || dz == zr;
                let edge = xe || ze;
                let corner = xe && ze;
                let edge_not_corner = edge && !corner;
                if corner || (edge_not_corner && (self.extra_edge == 0.0 || r.next_float() > self.extra_edge)) {
                    continue;
                }
                let mut p = o.offset(dx, 0, dz);
                let mut k = 0;
                while l.is_air(p) && k < self.vertical_range {
                    p = p.rel(inwards);
                    k += 1;
                }
                let mut k = 0;
                while !l.is_air(p) && k < self.vertical_range {
                    p = p.rel(outwards);
                    k += 1;
                }
                let below = p.rel(inwards);
                if l.is_air(p) && facts().sturdy(l.get(below), outwards) {
                    let depth = self.depth.sample(r) + if self.extra_bottom > 0.0 && r.next_float() < self.extra_bottom { 1 } else { 0 };
                    if self.place_ground(l, r, below, depth) {
                        surface.insert(below);
                    }
                }
            }
        }
        if !self.waterlogged {
            return surface;
        }
        let mut water = JSet::new();
        for p in surface.iter() {
            let exposed = [Dir::North, Dir::East, Dir::South, Dir::West, Dir::Down].iter().any(|&d| !facts().sturdy(l.get(p.rel(d)), d.opposite()));
            if !exposed {
                water.insert(p);
            }
        }
        let w = blocks().s_water;
        for p in water.iter() {
            l.set(p, w, 2);
        }
        water
    }

    fn place_ground(&self, l: &mut Region, r: &mut Random, mut p: P, depth: i32) -> bool {
        for i in 0..depth {
            let s = self.ground.get(l, r, p);
            let below = l.get(p);
            if block_of(s) != block_of(below) {
                if !self.replaceable.contains(below) {
                    return i != 0;
                }
                l.set(p, s, 2);
                p = p.rel(self.inwards);
            }
        }
        true
    }
}

impl Place for VegetationPatch {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let xr = self.xz_radius.sample(r) + 1;
        let zr = self.xz_radius.sample(r) + 1;
        let surface = self.ground_patch(l, r, o, xr, zr);
        #[cfg(test)]
        if let Ok(v) = std::env::var("FLINT_TRACE_PATCH") {
            let c: Vec<i32> = v.split(',').map(|x| x.parse().unwrap()).collect();
            if surface.contains(P::new(c[0], c[1], c[2])) {
                eprintln!("PATCH origin {:?} radius {xr},{zr} n={} order {:?}", o, surface.len(), surface.to_vec());
            }
        }
        let up = self.inwards.opposite();
        for p in surface.iter() {
            if self.vegetation_chance > 0.0 && r.next_float() < self.vegetation_chance {
                if self.waterlogged {
                    if self.vegetation.place(f, l, r, p.below().rel(up), false) {
                        let s = l.get(p);
                        if has_prop(s, "waterlogged") && !prop_bool(s, "waterlogged") {
                            l.set(p, with_prop(s, "waterlogged", "true"), 2);
                        }
                    }
                } else {
                    self.vegetation.place(f, l, r, p.rel(up), false);
                }
            }
        }
        !surface.is_empty()
    }
}

// ---------------------------------------------------------------- multiface growth

/// `MultifaceBlock.hasFace`.
#[inline]
pub fn has_face(s: u16, d: Dir) -> bool {
    /// One bit for each direction whose property is true, by state.
    static FACES: OnceLock<Vec<u8>> = OnceLock::new();
    let faces = FACES.get_or_init(|| {
        let states = facts().states() as u16;
        (0..states).map(|s| Dir::ALL.iter().fold(0, |all, d| all | (prop_bool(s, d.name()) as u8) << *d as u8)).collect()
    });
    faces[s as usize] >> d as u8 & 1 != 0
}

/// Of each state: what can grow on its sides (`holds_face`, a bit for each direction), which of them are sturdy (the next six), and these.
fn kinds() -> &'static [u32] {
    static KINDS: OnceLock<Vec<u32>> = OnceLock::new();
    KINDS.get_or_init(|| {
        let no_veins = ["sculk", "sculk_catalyst", "moving_piston"].map(block_index);
        let states = 0..facts().states() as u16;
        states
            .map(|s| {
                let f = facts().fluid(s);
                let sides = Dir::ALL.iter().map(|&d| (holds_face(s, d) as u32) << d as u32 | (facts().sturdy(s, d) as u32) << (6 + d as u32));
                let water = f.is_source_of(FLUID_WATER);
                let others = [
                    (AIR_THERE, is_air(s)),
                    (WATER_THERE, block_of(s) == blocks().water && f.source),
                    (REPLACEABLE, replaceable(s)),
                    (OTHER_FLUID, !f.is_empty() && !water),
                    (NO_VEINS, no_veins.contains(&block_of(s))),
                ];
                sides.chain(others.into_iter().map(|(bit, yes)| if yes { bit } else { 0 })).fold(0, |all, k| all | k)
            })
            .collect()
    })
}

const AIR_THERE: u32 = 1 << 12;
const WATER_THERE: u32 = 1 << 13;
const REPLACEABLE: u32 = 1 << 14;
/// Some fluid, but no source of water.
const OTHER_FLUID: u32 = 1 << 15;
const NO_VEINS: u32 = 1 << 16;
/// What `Multiface::kind` adds: it makes room for what grows, and which faces of that it has already (from here on up).
const FREE: u32 = 1 << 17;
const TAKEN: u32 = 18;

/// `MultifaceBlock` placement and `MultifaceSpreader` for glow lichen and sculk veins.
pub struct Multiface {
    pub block: u16,
    pub sculk: bool,
}

impl Multiface {
    fn default_state(&self) -> u16 {
        crate::data::blocks::registry().blocks[self.block as usize].default
    }

    /// `isValidStateForPlacement`.
    pub fn valid_for_placement(&self, l: &Region, old: u16, p: P, d: Dir) -> bool {
        if block_of(old) == self.block && has_face(old, d) {
            return false;
        }
        can_attach_to(l, p, d)
    }

    /// `getStateForPlacement(oldState, level, pos, direction)`.
    pub fn state_for_placement(&self, l: &Region, old: u16, p: P, d: Dir) -> Option<u16> {
        if !self.valid_for_placement(l, old, p, d) {
            return None;
        }
        let s = if block_of(old) == self.block {
            old
        } else if facts().fluid(old).is_source_of(FLUID_WATER) {
            with_prop(self.default_state(), "waterlogged", "true")
        } else {
            self.default_state()
        };
        Some(with_prop(s, d.name(), "true"))
    }

    /// Whether what is at a place could make room, whichever face is to grow there. (Half of
    /// `stateCanBeReplaced`; asked first, since most places are rock.)
    fn makes_room(&self, existing: u16) -> bool {
        is_air(existing)
            || block_of(existing) == self.block
            || (block_of(existing) == blocks().water && facts().fluid(existing).source)
            || (self.sculk && replaceable(existing))
    }

    /// The rest of `stateCanBeReplaced` where it makes room, and `isValidStateForPlacement`.
    /// `on`: the block the face is to hold on to. `behind`: if it goes round a corner, the one that is on the other
    /// side of the face, beside where it comes from.
    fn grows_into(&self, on: u16, behind: impl FnOnce() -> Option<u16>, face: Dir, existing: u16) -> bool {
        if block_of(existing) == self.block && has_face(existing, face) || !holds_face(on, face) {
            return false;
        }
        if !self.sculk {
            return true;
        }
        static B: OnceLock<[u16; 3]> = OnceLock::new();
        let b = B.get_or_init(|| [block_index("sculk"), block_index("sculk_catalyst"), block_index("moving_piston")]);
        let against = block_of(on);
        if against == b[0] || against == b[1] || against == b[2] {
            return false;
        }
        if behind().is_some_and(|b| facts().sturdy(b, face)) {
            return false;
        }
        if is_air(existing) {
            return true;
        }
        let f = facts().fluid(existing);
        if !f.is_empty() && !f.is_source_of(FLUID_WATER) {
            return false;
        }
        !in_tag(existing, tag("fire"))
    }

    pub fn can_spread_into(&self, l: &Region, source: P, at: P, face: Dir) -> bool {
        let e = l.get(at);
        let behind = || (source.manhattan(at) == 2).then(|| l.get(source.rel(face.opposite())));
        self.makes_room(e) && self.grows_into(l.get(at.rel(face)), behind, face, e)
    }

    pub fn other_valid_source(&self, s: u16) -> bool {
        self.sculk && block_of(s) != self.block
    }

    /// `getSpreadFromFaceTowardDirection`.
    pub fn spread_target(&self, l: &Region, s: u16, p: P, from: Dir, toward: Dir) -> Option<(P, Dir)> {
        if toward.axis() == from.axis() {
            return None;
        }
        if !(self.other_valid_source(s) || has_face(s, from) && !has_face(s, toward)) {
            return None;
        }
        let candidates = [(p, toward), (p.rel(toward), from), (p.rel(toward).rel(from), toward.opposite())];
        candidates.into_iter().find(|&(q, face)| self.can_spread_into(l, p, q, face))
    }

    /// `MultifaceSpreader.spreadAll`: spreads from every face toward every direction and
    /// returns how many spreads happened. `same_only` limits it to the same position (the
    /// sculk vein's same-space spreader).
    pub fn spread_all(&self, l: &mut Region, s: u16, p: P, post: bool, same_only: bool) -> u32 {
        const HERE: usize = 13;
        const fn step(d: Dir) -> isize {
            [-3, 3, -1, 1, -9, 9][d as usize]
        }
        let faces = Dir::ALL.map(|d| has_face(s, d));
        let from_all = self.other_valid_source(s);
        if !from_all && faces == [false; 6] {
            return 0;
        }
        // Everything it looks at lies in the 27 blocks around: what there is to know of each is a few bits.
        let mut n = 0;
        let mut near = l.around(p);
        let mut of = [0u32; 27];
        for (of, &s) in of.iter_mut().zip(&near) {
            *of = self.kind(s);
        }
        for from in Dir::ALL {
            if !(from_all || faces[from as usize]) {
                continue;
            }
            for toward in Dir::ALL {
                if toward.axis() == from.axis() || !from_all && faces[toward as usize] {
                    continue;
                }
                let beside = HERE.wrapping_add_signed(step(toward));
                let below = HERE.wrapping_add_signed(step(from));
                let corner = beside.wrapping_add_signed(step(from));
                // Into a block, on which side there, and what it holds on to there.
                let grows = |to: usize, face: Dir, on: usize| of[to] & FREE != 0 && of[to] >> (TAKEN + face as u32) & 1 == 0 && of[on] >> face as u32 & 1 != 0;
                let back = toward.opposite();
                let (to, face) = if grows(HERE, toward, beside) {
                    (HERE, toward)
                } else if same_only {
                    continue;
                } else if grows(beside, from, corner) {
                    (beside, from)
                } else if grows(corner, back, below) && !(self.sculk && of[beside] >> (6 + back as u32) & 1 != 0) {
                    // (Round a corner: not where what is beside it closes the way.)
                    (corner, back)
                } else {
                    continue;
                };
                let q = p.offset(to as i32 / 9 - 1, to as i32 / 3 % 3 - 1, to as i32 % 3 - 1);
                if let Some(ns) = self.state_for_placement(l, near[to], q, face) {
                    if post {
                        l.mark_post(q);
                    }
                    if l.set(q, ns, 2) {
                        n += 1;
                    }
                    near[to] = l.get(q);
                    of[to] = self.kind(near[to]);
                }
            }
        }
        n
    }

    /// What `spread_all` has to know of a block: `kinds`, as far as it matters to what grows here, and what that finds there.
    #[inline(always)]
    fn kind(&self, s: u16) -> u32 {
        let mut k = kinds()[s as usize];
        let own = block_of(s) == self.block;
        let mut free = own || k & (AIR_THERE | WATER_THERE) != 0;
        if self.sculk {
            // `stateCanBeReplaced` of sculk veins, but for the side it comes from.
            free = k & AIR_THERE != 0 || (free || k & REPLACEABLE != 0) && k & OTHER_FLUID == 0 && !in_tag(s, tag("fire"));
            if k & NO_VEINS != 0 {
                k &= !0x3f;
            }
        }
        if own {
            for d in Dir::ALL {
                k |= (has_face(s, d) as u32) << (TAKEN + d as u32);
            }
        }
        if free { k | FREE } else { k }
    }

    /// `spreadFromFaceTowardRandomDirection`.
    pub fn spread_from_face(&self, l: &mut Region, s: u16, p: P, from: Dir, r: &mut Random, post: bool) -> bool {
        let mut dirs = Dir::ALL;
        shuffle(&mut dirs, r);
        for toward in dirs {
            if let Some((q, face)) = self.spread_target(l, s, p, from, toward) {
                let old = l.get(q);
                if let Some(ns) = self.state_for_placement(l, old, q, face) {
                    if post {
                        l.mark_post(q);
                    }
                    if l.set(q, ns, 2) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

struct MultifaceGrowth {
    block: u16,
    sculk: bool,
    search_range: i32,
    floor: bool,
    ceiling: bool,
    wall: bool,
    spread_chance: f32,
    placed_on: BlockSet,
}

impl MultifaceGrowth {
    fn valid_dirs(&self) -> Vec<Dir> {
        let mut v = Vec::with_capacity(6);
        if self.ceiling {
            v.push(Dir::Up);
        }
        if self.floor {
            v.push(Dir::Down);
        }
        if self.wall {
            v.extend(Dir::HORIZONTAL);
        }
        v
    }

    fn try_place(&self, mf: &Multiface, l: &mut Region, p: P, old: u16, r: &mut Random, dirs: &[Dir]) -> bool {
        for &d in dirs {
            if self.placed_on.contains(l.get(p.rel(d))) {
                let Some(ns) = mf.state_for_placement(l, old, p, d) else { return false };
                l.set(p, ns, 3);
                l.mark_post(p);
                if r.next_float() < self.spread_chance {
                    mf.spread_from_face(l, ns, p, d, r, true);
                }
                return true;
            }
        }
        false
    }
}

fn air_or_water(s: u16) -> bool {
    is_air(s) || block_of(s) == blocks().water
}

impl Place for MultifaceGrowth {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let old = l.get(o);
        if !air_or_water(old) {
            return false;
        }
        let mf = Multiface { block: self.block, sculk: self.sculk };
        let mut dirs = self.valid_dirs();
        shuffle(&mut dirs, r);
        if self.try_place(&mf, l, o, old, r, &dirs) {
            return true;
        }
        for &search in &dirs {
            let mut placement: Vec<Dir> = self.valid_dirs().into_iter().filter(|&d| d != search.opposite()).collect();
            shuffle(&mut placement, r);
            // Vanilla looks for `search_range` steps, but takes each from the origin: what the first finds is what all
            // the others would (`try_place` changes nothing and draws no number unless it places something).
            if self.search_range > 0 {
                let p = o.rel(search);
                let s = l.get(p);
                if (air_or_water(s) || block_of(s) == self.block) && self.try_place(&mf, l, p, s, r, &placement) {
                    return true;
                }
            }
        }
        false
    }
}

// ---------------------------------------------------------------- root system

struct RootSystem {
    tree: Arc<Placed>,
    space: i32,
    level_test: i32,
    max_deviation: i32,
    root_radius: i32,
    root_replaceable: BlockSet,
    root_state: Arc<StateP>,
    root_attempts: i32,
    column_max: i32,
    hanging_radius: i32,
    hanging_span: i32,
    hanging_state: Arc<StateP>,
    hanging_attempts: i32,
    water: i32,
    allowed: BlockPred,
}

impl RootSystem {
    fn space_for_tree(&self, l: &Region, p: P) -> bool {
        let mut q = p;
        for i in 1..=self.space {
            q = q.above();
            let s = l.get(q);
            if !is_air(s) && !(i + 1 <= self.water && facts().fluid(s).is_water()) {
                return false;
            }
        }
        if self.level_test > 0 {
            for i in 0..4 {
                let c = p.rel_n(Dir::from_2d(i), self.level_test);
                let below = l.get(c.below_n(self.max_deviation));
                let above = l.get(c.above_n(self.max_deviation));
                if is_air(below) || !is_air(above) {
                    return false;
                }
            }
        }
        true
    }

    fn place_dirt_and_tree(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> Option<P> {
        let mut w = o;
        for y in 0..self.column_max {
            w = w.above();
            if l.height_at(Hm::WorldSurface, w.x, w.z) < w.y {
                return None;
            }
            if self.allowed.test(l, w) && self.space_for_tree(l, w) {
                let below = w.below();
                if l.fluid(below).is_lava() || !is_solid(l.get(below)) {
                    return None;
                }
                if self.tree.place(f, l, r, w, false) {
                    for yy in o.y..o.y + y {
                        self.rooted_dirt(l, r, o.x, o.z, P::new(o.x, yy, o.z));
                    }
                    return Some(w);
                }
            }
        }
        None
    }

    fn rooted_dirt(&self, l: &mut Region, r: &mut Random, ox: i32, oz: i32, mut w: P) {
        for _ in 0..self.root_attempts {
            let dx = r.next_int_bound(self.root_radius) - r.next_int_bound(self.root_radius);
            let dz = r.next_int_bound(self.root_radius) - r.next_int_bound(self.root_radius);
            w = w.offset(dx, 0, dz);
            if self.root_replaceable.contains(l.get(w)) {
                let s = self.root_state.get(l, r, w);
                l.set(w, s, 2);
            }
            w.x = ox;
            w.z = oz;
        }
    }
}

impl Place for RootSystem {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !l.is_air(o) {
            return false;
        }
        if self.place_dirt_and_tree(f, l, r, o).is_some() {
            for _ in 0..self.hanging_attempts {
                let dx = r.next_int_bound(self.hanging_radius) - r.next_int_bound(self.hanging_radius);
                let dy = r.next_int_bound(self.hanging_span) - r.next_int_bound(self.hanging_span);
                let dz = r.next_int_bound(self.hanging_radius) - r.next_int_bound(self.hanging_radius);
                let w = o.offset(dx, dy, dz);
                if l.is_air(w) {
                    let s = self.hanging_state.get(l, r, w);
                    if can_survive(l, w, s) && facts().sturdy(l.get(w.above()), Dir::Down) {
                        l.set(w, s, 2);
                    }
                }
            }
        }
        true
    }
}

// ---------------------------------------------------------------- underwater magma

struct UnderwaterMagma {
    search: i32,
    radius: i32,
    chance: f32,
}

impl UnderwaterMagma {
    fn visible(l: &Region, p: P, covered: Dir) -> bool {
        !facts().occludes_face(l.get(p), covered)
    }
    fn valid(l: &Region, p: P) -> bool {
        let s = l.get(p);
        if block_of(s) == blocks().water || is_air(s) || Self::visible(l, p.below(), Dir::Up) {
            return false;
        }
        for d in Dir::HORIZONTAL {
            if Self::visible(l, p.rel(d), d.opposite()) {
                return false;
            }
        }
        true
    }
}

impl Place for UnderwaterMagma {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let water = blocks().water;
        let Some((Some(floor), _)) = column_scan(l, o, self.search, |s| block_of(s) == water, |s| block_of(s) != water) else { return false };
        let f = o.at_y(floor);
        let rad = self.radius;
        let magma = default_state("magma_block");
        let mut n = 0;
        for p in between_closed(f.offset(-rad, -rad, -rad), f.offset(rad, rad, rad)) {
            if r.next_float() < self.chance && Self::valid(l, p) {
                l.set(p, magma, 2);
                n += 1;
            }
        }
        n > 0
    }
}

// ---------------------------------------------------------------- geodes

pub struct Geode {
    filling: Arc<StateP>,
    inner: Arc<StateP>,
    alt_inner: Arc<StateP>,
    middle: Arc<StateP>,
    outer: Arc<StateP>,
    placements: Vec<u16>,
    cannot_replace: BlockSet,
    invalid: BlockSet,
    layers: [f64; 4],
    crack_chance: f64,
    crack_size: f64,
    crack_offset: i32,
    potential_chance: f64,
    alt_chance: f64,
    require_alt: bool,
    wall: IntP,
    points: IntP,
    point_offset: IntP,
    min_off: i32,
    max_off: i32,
    noise_mult: f64,
    invalid_threshold: i32,
}

pub fn parse_geode(v: &Value) -> R<Geode> {
    let b = field(v, "blocks")?;
    let layers = v.get("layers").cloned().unwrap_or(Value::Null);
    let crack = v.get("crack").cloned().unwrap_or(Value::Null);
    let f = |o: &Value, k: &str, d: f64| o.get(k).and_then(|x| x.as_f64()).unwrap_or(d);
    let ip = |k: &str, a: i32, z: i32| -> R<IntP> {
        match v.get(k) {
            Some(x) => IntP::parse(x),
            None => Ok(IntP::Uniform(a, z)),
        }
    };
    Ok(Geode {
        filling: provider(field(b, "filling_provider")?)?,
        inner: provider(field(b, "inner_layer_provider")?)?,
        alt_inner: provider(field(b, "alternate_inner_layer_provider")?)?,
        middle: provider(field(b, "middle_layer_provider")?)?,
        outer: provider(field(b, "outer_layer_provider")?)?,
        placements: field(b, "inner_placements")?.as_array().ok_or("inner_placements")?.iter().map(parse_state).collect::<R<_>>()?,
        cannot_replace: BlockSet::parse(field(b, "cannot_replace")?)?,
        invalid: BlockSet::parse(field(b, "invalid_blocks")?)?,
        layers: [f(&layers, "filling", 1.7), f(&layers, "inner_layer", 2.2), f(&layers, "middle_layer", 3.2), f(&layers, "outer_layer", 4.2)],
        crack_chance: f(&crack, "generate_crack_chance", 1.0),
        crack_size: f(&crack, "base_crack_size", 2.0),
        crack_offset: crack.get("crack_point_offset").and_then(|x| x.whole()).unwrap_or(2) as i32,
        potential_chance: f(v, "use_potential_placements_chance", 0.35),
        alt_chance: f(v, "use_alternate_layer0_chance", 0.0),
        require_alt: bool_or(v, "placements_require_layer0_alternate", true),
        wall: ip("outer_wall_distance", 4, 5)?,
        points: ip("distribution_points", 3, 4)?,
        point_offset: ip("point_offset", 1, 2)?,
        min_off: int_or(v, "min_gen_offset", -16),
        max_off: int_or(v, "max_gen_offset", 16),
        noise_mult: f(v, "noise_multiplier", 0.05),
        invalid_threshold: int(v, "invalid_blocks_threshold")?,
    })
}

impl Place for Geode {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        static NOISE: OnceLock<super::super::noise::NormalNoise> = OnceLock::new();
        let noise = NOISE.get_or_init(|| super::super::noise::NormalNoise::parity(-4, &[1.0])).create(&mut Random::legacy(l.seed));
        let n = self.points.sample(r);
        let adj = n as f64 / self.wall.max_inclusive() as f64;
        let inner_air = 1.0 / self.layers[0].sqrt();
        let innermost = 1.0 / (self.layers[1] + adj).sqrt();
        let inner_crust = 1.0 / (self.layers[2] + adj).sqrt();
        let outer_crust = 1.0 / (self.layers[3] + adj).sqrt();
        let crack_size = 1.0 / (self.crack_size + r.next_double() / 2.0 + if n > 3 { adj } else { 0.0 }).sqrt();
        let crack = (r.next_float() as f64) < self.crack_chance;
        let mut invalid = 0;
        let mut points = Vec::new();
        for _ in 0..n {
            let x = self.wall.sample(r);
            let y = self.wall.sample(r);
            let z = self.wall.sample(r);
            let p = o.offset(x, y, z);
            let s = l.get(p);
            if is_air(s) || self.invalid.contains(s) {
                invalid += 1;
                if invalid > self.invalid_threshold {
                    return false;
                }
            }
            points.push((p, self.point_offset.sample(r)));
        }
        let mut cracks = Vec::new();
        if crack {
            let k = r.next_int_bound(4);
            let c = n * 2 + 1;
            let (dx, dz) = match k {
                0 => (c, 0),
                1 => (0, c),
                2 => (c, c),
                _ => (0, 0),
            };
            for y in [7, 5, 1] {
                cracks.push(o.offset(dx, y, dz));
            }
        }
        let mut potential = Vec::new();
        let cannot = &self.cannot_replace;
        let can = |s: u16| !cannot.contains(s);
        let air = blocks().s_air;
        // The noise is worked out a layer across Z at a time, column by column. It moves a shell by no more than `most` (and what
        // is rounded away): rows along X that are further outside than that, by the places in them next to each point, are left out.
        let ends = (self.min_off.min(self.max_off), self.min_off.max(self.max_off));
        let (low, side) = (o.offset(ends.0, ends.0, ends.0), (ends.1 - ends.0 + 1) as usize);
        let mut noises = vec![0f32; side * side];
        let mut column = super::super::noise::ColumnNoise::default();
        let most = points.len() as f64 * noise.bound().max.max(-noise.bound().min) as f64 * self.noise_mult.abs() + 1e-6;
        let (mut row, mut outside) = (None, false);
        for p in between_closed(low, o.offset(ends.1, ends.1, ends.1)) {
            if p.x == low.x && p.y == low.y {
                for (x, out) in noises.chunks_exact_mut(side).enumerate() {
                    column.run(&noise, low.x + x as i32, low.y, p.z, out);
                }
            }
            if row != Some((p.y, p.z)) {
                row = Some((p.y, p.z));
                let nearest: f64 = points.iter().map(|(q, po)| 1.0 / (P::new(q.x, p.y, p.z).dist_sqr(*q) + *po as f64).sqrt()).sum();
                outside = nearest + most < outer_crust;
            }
            if outside {
                continue;
            }
            let off = noises[(p.x - low.x) as usize * side + (p.y - low.y) as usize] as f64 * self.noise_mult;
            let mut shell = 0.0;
            for (q, po) in &points {
                shell += 1.0 / (p.dist_sqr(*q) + *po as f64).sqrt() + off;
            }
            if shell < outer_crust {
                continue;
            }
            if shell >= inner_air {
                let s = self.filling.get(l, r, p);
                l.safe_set(p, s, can);
                continue;
            }
            let mut crack_sum = 0.0;
            for q in &cracks {
                crack_sum += 1.0 / (p.dist_sqr(*q) + self.crack_offset as f64).sqrt() + off;
            }
            if crack && crack_sum >= crack_size {
                l.safe_set(p, air, can);
                for d in Dir::ALL {
                    let a = p.rel(d);
                    let fs = l.get(a);
                    if !facts().fluid(fs).is_empty() {
                        l.schedule_fluid_tick(a, fs, 0);
                    }
                }
            } else if shell >= innermost {
                let alt = (r.next_float() as f64) < self.alt_chance;
                let s = if alt { self.alt_inner.get(l, r, p) } else { self.inner.get(l, r, p) };
                l.safe_set(p, s, can);
                if (!self.require_alt || alt) && (r.next_float() as f64) < self.potential_chance {
                    potential.push(p);
                }
            } else if shell >= inner_crust {
                let s = self.middle.get(l, r, p);
                l.safe_set(p, s, can);
            } else if shell >= outer_crust {
                let s = self.outer.get(l, r, p);
                l.safe_set(p, s, can);
            }
        }
        for c in potential {
            let mut s = self.placements[r.next_int_bound(self.placements.len() as i32) as usize];
            for d in Dir::ALL {
                s = super::state::try_set(s, "facing", d.name());
                let q = c.rel(d);
                let qs = l.get(q);
                let f = facts().fluid(qs);
                s = super::state::try_set(s, "waterlogged", if f.source { "true" } else { "false" });
                if is_air(qs) || (block_of(qs) == blocks().water && f.amount == 8) {
                    l.safe_set(q, s, can);
                    break;
                }
            }
        }
        true
    }
}
