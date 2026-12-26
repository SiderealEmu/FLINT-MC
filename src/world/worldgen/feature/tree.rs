//! Trees (`TreeFeature`) with every trunk, foliage and root placer, the tree decorators and
//! fallen trees (`FallenTreeFeature`).
//!
//! Vanilla records the blocks a tree places in `HashSet<BlockPos>`s and walks them while
//! drawing random numbers, so the sets are [`JSet`]s that iterate in Java's order.

use crate::data::reloaded::BlockTag;
use super::super::mth;
use super::super::providers::{IntP, Whole, between_inclusive};
use super::super::rand::Random;
use super::basic::between_closed;
use super::level::*;
use super::predicate::*;
use super::shape::{Voxels, update_shape_at_edge};
use super::addon::Kinds;
use super::state::{StateP, provider, try_set};
use super::{Feature, Features, Place};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

pub(super) mod addon;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "tree" => Arc::new(Tree::parse(v)?),
        "fallen_tree" => Arc::new(FallenTree {
            trunk: provider(field(v, "trunk_provider")?)?,
            length: IntP::parse(field(v, "log_length")?)?,
            stump: decorators(v.get("stump_decorators"))?,
            log: decorators(v.get("log_decorators"))?,
        }),
        _ => return Ok(None),
    }))
}

static REPLACEABLE_BY_TREES: BlockTag = BlockTag::new("replaceable_by_trees");

/// `TreeFeature.validTreePos`.
pub fn valid_tree_pos(l: &Region, p: P) -> bool {
    let s = l.get(p);
    is_air(s) || REPLACEABLE_BY_TREES.has(block_of(s))
}

fn is_logs(s: u16) -> bool {
    in_tag(s, blocks().logs)
}

const AXES: [&str; 3] = ["x", "y", "z"];

fn axis_name(d: Dir) -> &'static str {
    AXES[d.axis() as usize]
}

// ---------------------------------------------------------------- the placed blocks

#[derive(Default)]
struct Sets {
    roots: JSet,
    trunks: JSet,
    foliage: JSet,
    decorations: JSet,
}

impl Sets {
    fn root(&mut self, l: &mut Region, p: P, s: u16) {
        self.roots.insert(p);
        l.set(p, s, 19);
    }
    fn trunk(&mut self, l: &mut Region, p: P, s: u16) {
        self.trunks.insert(p);
        l.set(p, s, 19);
    }
    fn leaf(&mut self, l: &mut Region, p: P, s: u16) {
        self.foliage.insert(p);
        l.set(p, s, 19);
    }
}

/// `FoliagePlacer.FoliageAttachment`.
#[derive(Clone, Copy)]
struct Att {
    pos: P,
    radius: i32,
    height_off: i32,
    sx: i32,
    sz: i32,
}

impl Att {
    fn new(pos: P, radius: i32, double: bool) -> Att {
        let s = if double { 2 } else { 1 };
        Att { pos, radius, height_off: 0, sx: s, sz: s }
    }
    fn double(&self) -> bool {
        self.sx == 2 && self.sz == 2
    }
}

// ---------------------------------------------------------------- the feature

pub struct Tree {
    trunk: Arc<StateP>,
    trunk_placer: TrunkPlacer,
    foliage: Arc<StateP>,
    foliage_placer: FoliagePlacer,
    roots: Option<Roots>,
    size: Size,
    decorators: Vec<Deco>,
    ignore_vines: bool,
    below: Arc<StateP>,
    /// What the boughs carry, if that is not what the trunk does.
    boughs: Option<Box<Tree>>,
}

impl Tree {
    fn parse(v: &Value) -> R<Tree> {
        Ok(Tree {
            trunk: provider(field(v, "trunk_provider")?)?,
            trunk_placer: TrunkPlacer::parse(field(v, "trunk_placer")?)?,
            foliage: provider(field(v, "foliage_provider")?)?,
            foliage_placer: FoliagePlacer::parse(field(v, "foliage_placer")?)?,
            roots: v.get("root_placer").map(Roots::parse).transpose()?,
            size: Size::parse(field(v, "minimum_size")?)?,
            decorators: decorators(v.get("decorators"))?,
            ignore_vines: bool_or(v, "ignore_vines", false),
            below: provider(field(v, "below_trunk_provider")?)?,
            boughs: None,
        })
    }

    /// How high its trunk is; None if it has no room.
    fn do_place(&self, l: &mut Region, r: &mut Random, origin: P, s: &mut Sets) -> Option<i32> {
        let tree_height = self.trunk_placer.tree_height(r);
        let foliage_height = self.foliage_placer.foliage_height(r, tree_height);
        let trunk_height = tree_height - foliage_height;
        let leaf_radius = self.foliage_placer.foliage_radius(r, trunk_height);
        let trunk_origin = match &self.roots {
            Some(rp) => origin.above_n(rp.offset_y.sample(r)),
            None => origin,
        };
        let min_y = origin.y.min(trunk_origin.y);
        let max_y = origin.y.max(trunk_origin.y) + tree_height + 1;
        if min_y < l.min_y + 1 || max_y > l.max_y() + 1 {
            return None;
        }
        let clipped = self.max_free_tree_height(l, tree_height, trunk_origin);
        if clipped < tree_height && !self.size.min_clipped.is_some_and(|m| clipped >= m) {
            return None;
        }
        if let Some(rp) = &self.roots {
            if !rp.place_roots(l, r, s, origin, trunk_origin) {
                return None;
            }
        }
        let attachments = self.trunk_placer.place_trunk(self, l, r, s, clipped, trunk_origin);
        for (i, a) in attachments.into_iter().enumerate() {
            match &self.boughs {
                Some(own) if i > 0 => {
                    let high = own.foliage_placer.foliage_height(r, clipped);
                    let wide = own.foliage_placer.foliage_radius(r, clipped - high);
                    own.foliage_placer.create_foliage(own, l, r, s, clipped, a, high, wide);
                }
                _ => self.foliage_placer.create_foliage(self, l, r, s, clipped, a, foliage_height, leaf_radius),
            }
        }
        Some(clipped)
    }

    /// Grows one, with what hangs on it. How high its trunk is; None if it has no room.
    fn grow(&self, l: &mut Region, r: &mut Random, origin: P, decorate: Option<&dyn Fn(&mut Region, &mut Random, &Ctx, &mut DecoSet)>) -> Option<i32> {
        let mut s = Sets::default();
        let high = self.do_place(l, r, origin, &mut s)?;
        if s.trunks.is_empty() && s.foliage.is_empty() {
            return None;
        }
        if let Some(decorate) = decorate {
            decorate(l, r, &Ctx::new(&s.trunks, &s.foliage, &s.roots), &mut DecoSet(Some(&mut s.decorations)));
        }
        // BoundingBox.encapsulatingPositions(roots, trunks, foliage, decorations)
        let mut min = P::new(i32::MAX, i32::MAX, i32::MAX);
        let mut max = P::new(i32::MIN, i32::MIN, i32::MIN);
        for p in s.roots.iter().chain(s.trunks.iter()).chain(s.foliage.iter()).chain(s.decorations.iter()) {
            min = P::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = P::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
        if min.x > max.x {
            return None;
        }
        let mut shape = update_leaves(l, min, max, &s);
        for p in s.foliage.iter() {
            shape.fill_at(p);
        }
        update_shape_at_edge(l, &shape, 3);
        Some(high)
    }

    fn max_free_tree_height(&self, l: &Region, max_height: i32, at: P) -> i32 {
        let vine = block_index("vine");
        for y in 0..=max_height + 1 {
            let rad = self.size.at(max_height, y);
            for x in -rad..=rad {
                for z in -rad..=rad {
                    let p = at.offset(x, y, z);
                    if !self.trunk_placer.is_free(l, p) || !self.ignore_vines && l.is(p, vine) {
                        return y - 2;
                    }
                }
            }
        }
        max_height
    }
}

impl Place for Tree {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, origin: P) -> bool {
        let all = |l: &mut Region, r: &mut Random, c: &Ctx, out: &mut DecoSet| self.decorators.iter().for_each(|d| d.place(f, l, r, c, out));
        self.grow(l, r, origin, if self.decorators.is_empty() { None } else { Some(&all) }).is_some()
    }
}

/// `LeavesBlock.getOptionalDistanceAt`.
fn optional_leaf_distance(s: u16) -> Option<i32> {
    static PREVENTS: BlockTag = BlockTag::new("prevents_nearby_leaf_decay");
    static SCAFFOLDING: OnceLock<u16> = OnceLock::new();
    if PREVENTS.has(block_of(s)) {
        return Some(0);
    }
    if block_of(s) == *SCAFFOLDING.get_or_init(|| block_index("scaffolding")) {
        return None;
    }
    prop_int(s, "distance")
}

/// `TreeFeature.updateLeaves`: leaf distances spread from the logs, breadth first.
fn update_leaves(l: &mut Region, min: P, max: P, s: &Sets) -> Voxels {
    let mut shape = Voxels::new(min, max);
    for p in s.trunks.iter().chain(s.decorations.iter()).chain(s.roots.iter()) {
        shape.fill_at(p);
    }
    let mut check: Vec<P> = s.trunks.to_vec();
    let mut next: Vec<P> = Vec::new();
    let mut distance = 0;
    while !check.is_empty() || !next.is_empty() {
        if check.is_empty() {
            check.append(&mut next);
            distance += 1;
        }
        let p = check.pop().unwrap();
        let nd = distance + 1;
        for d in Dir::ALL {
            let np = p.rel(d);
            if !shape.inside(np) || shape.get_at(np) {
                continue;
            }
            let ns = l.get(np);
            if let Some(ex) = optional_leaf_distance(ns) {
                if ex >= nd {
                    l.set(np, with_prop(ns, "distance", &nd.to_string()), 19);
                    shape.fill_at(np);
                    if nd + 1 < 7 {
                        next.push(np);
                    }
                }
            }
        }
    }
    shape
}

// ---------------------------------------------------------------- feature size

struct Size {
    limit: i32,
    upper_limit: i32,
    lower: i32,
    middle: i32,
    upper: i32,
    three: bool,
    min_clipped: Option<i32>,
}

impl Size {
    fn parse(v: &Value) -> R<Size> {
        let three = strip(ty(v)) == "three_layers_feature_size";
        Ok(Size {
            limit: int_or(v, "limit", 1),
            upper_limit: int_or(v, "upper_limit", 1),
            lower: int_or(v, "lower_size", 0),
            middle: int_or(v, "middle_size", 1),
            upper: int_or(v, "upper_size", 1),
            three,
            min_clipped: v.get("min_clipped_height").and_then(|x| x.whole()).map(|x| x as i32),
        })
    }
    fn at(&self, tree_height: i32, yo: i32) -> i32 {
        if yo < self.limit {
            self.lower
        } else if self.three && yo < tree_height - self.upper_limit {
            self.middle
        } else {
            self.upper
        }
    }
}

// ---------------------------------------------------------------- trunk placers

struct TrunkPlacer {
    base: i32,
    rand_a: i32,
    rand_b: i32,
    kind: Trunk,
    /// The only blocks that such a tree takes the place of, if it is more particular than Java's.
    only: Option<Kinds>,
}

enum Trunk {
    Straight(IntP),
    /// It leans to one side below its top, and so does a bough to another.
    Forking { lean: Lean, bough: Option<IntP> },
    Giant,
    MegaJungle(Boughs),
    /// Twice as thick, with short logs beside it.
    DarkOak { lean: Lean, bough: Option<IntP> },
    Bending { min_leaves: i32, bend: IntP },
    Fancy,
    Upwards { steps: IntP, chance: f32, length: IntP, through: BlockSet },
    Cherry { count: IntP, horizontal: IntP, start: (i32, i32), end: IntP },
    Poplar { above: IntP, amount: IntP },
}

/// How a trunk leans, and how often a place for a bough has one. Java has these numbers in its code, Bedrock in the
/// trees' files.
struct Lean {
    /// How far below the top it begins.
    below: IntP,
    steps: IntP,
    /// (Of so many times.)
    boughs: (i32, i32),
    /// How far under the place where the trunk leans the bough begins.
    under: IntP,
}

/// The boughs of a tall jungle tree.
struct Boughs {
    long: i32,
    slope: f32,
    /// How far they are from one another.
    apart: IntP,
    /// The lowest and the highest place, of the height of the tree.
    from: f32,
    to: f32,
}

impl TrunkPlacer {
    fn parse(v: &Value) -> R<TrunkPlacer> {
        let kind = match strip(ty(v)) {
            "straight_trunk_placer" => Trunk::Straight(v.get("trunk_width").map(IntP::parse).transpose()?.unwrap_or(IntP::Const(1))),
            "forking_trunk_placer" => Trunk::Forking {
                lean: Lean { below: IntP::Uniform(1, 4), steps: IntP::Uniform(1, 3), boughs: (1, 1), under: IntP::Uniform(1, 2) },
                bough: Some(IntP::Uniform(1, 3)),
            },
            "giant_trunk_placer" => Trunk::Giant,
            "mega_jungle_trunk_placer" => Trunk::MegaJungle(Boughs { long: 5, slope: 0.5, apart: IntP::Uniform(2, 5), from: 0.5, to: 1.0 }),
            "dark_oak_trunk_placer" => Trunk::DarkOak {
                lean: Lean { below: IntP::Uniform(0, 3), steps: IntP::Uniform(0, 2), boughs: (1, 3), under: IntP::Const(1) },
                bough: Some(IntP::Uniform(2, 4)),
            },
            "bending_trunk_placer" => Trunk::Bending { min_leaves: int_or(v, "min_height_for_leaves", 1), bend: IntP::parse(field(v, "bend_length")?)? },
            "fancy_trunk_placer" => Trunk::Fancy,
            "upwards_branching_trunk_placer" => Trunk::Upwards {
                steps: IntP::parse(field(v, "extra_branch_steps")?)?,
                chance: float(v, "place_branch_per_log_probability")?,
                length: IntP::parse(field(v, "extra_branch_length")?)?,
                through: BlockSet::parse(field(v, "can_grow_through")?)?,
            },
            "cherry_trunk_placer" => {
                let st = field(v, "branch_start_offset_from_top")?;
                Trunk::Cherry {
                    count: IntP::parse(field(v, "branch_count")?)?,
                    horizontal: IntP::parse(field(v, "branch_horizontal_length")?)?,
                    start: (int(st, "min_inclusive")?, int(st, "max_inclusive")?),
                    end: IntP::parse(field(v, "branch_end_offset_from_top")?)?,
                }
            }
            "poplar_trunk_placer" => Trunk::Poplar {
                above: IntP::parse(field(v, "trunk_height_above_branches")?)?,
                amount: IntP::parse(field(v, "branch_amount")?)?,
            },
            t => return Err(format!("unknown trunk placer {t}")),
        };
        Ok(TrunkPlacer { base: int(v, "base_height")?, rand_a: int(v, "height_rand_a")?, rand_b: int(v, "height_rand_b")?, kind, only: None })
    }

    fn tree_height(&self, r: &mut Random) -> i32 {
        self.base + r.next_int_bound(self.rand_a + 1) + r.next_int_bound(self.rand_b + 1)
    }

    /// Whether a log or leaves may be at a place.
    fn room(&self, l: &Region, p: P) -> bool {
        self.only.as_ref().map_or_else(|| valid_tree_pos(l, p), |only| only.has(l.get(p)))
    }

    fn valid(&self, l: &Region, p: P) -> bool {
        if self.room(l, p) {
            return true;
        }
        match &self.kind {
            Trunk::Upwards { through, .. } => through.contains(l.get(p)),
            _ => false,
        }
    }

    fn is_free(&self, l: &Region, p: P) -> bool {
        self.valid(l, p) || is_logs(l.get(p))
    }

    /// `placeLog`, with the optional axis modifier.
    fn log(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, p: P, axis: Option<&str>) -> bool {
        if !self.valid(l, p) {
            return false;
        }
        let mut st = t.trunk.get(l, r, p);
        if let Some(a) = axis {
            st = try_set(st, "axis", a);
        }
        s.trunk(l, p, st);
        true
    }

    fn log_if_free(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, p: P) {
        if self.is_free(l, p) {
            self.log(t, l, r, s, p, None);
        }
    }

    fn below_trunk(t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, p: P) {
        if let Some(st) = t.below.get_optional(l, r, p) {
            s.trunk(l, p, st);
        }
    }

    fn place_trunk(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P) -> Vec<Att> {
        match &self.kind {
            Trunk::Straight(width) => {
                let w = width.sample(r);
                let nw = o.rel_n(Dir::North, (w - 1) / 2).rel_n(Dir::West, (w - 1) / 2);
                let se = o.rel_n(Dir::South, w / 2).rel_n(Dir::East, w / 2);
                for p in between_closed(nw, se) {
                    Self::below_trunk(t, l, r, s, p.below());
                }
                for y in 0..h {
                    for p in between_closed(nw, se) {
                        self.log(t, l, r, s, p.above_n(y), None);
                    }
                }
                vec![Att { pos: nw.above_n(h), radius: 0, height_off: 0, sx: w, sz: w }]
            }
            Trunk::Forking { lean, bough } => self.forking(t, l, r, s, h, o, lean, bough.as_ref()),
            Trunk::Giant => self.giant(t, l, r, s, h, o),
            Trunk::MegaJungle(boughs) => {
                let mut out = self.giant(t, l, r, s, h, o);
                let mut branch = (h as f32 * boughs.to) as i32 - boughs.apart.sample(r);
                let rises = (boughs.long as f32 * boughs.slope).ceil() as i32;
                while branch > (h as f32 * boughs.from) as i32 {
                    let angle = r.next_float() * (std::f64::consts::PI * 2.0) as f32;
                    let (mut bx, mut bz) = (0, 0);
                    for b in 0..boughs.long {
                        bx = (1.5f32 + mth::cos(angle as f64) * b as f32) as i32;
                        bz = (1.5f32 + mth::sin(angle as f64) * b as f32) as i32;
                        self.log(t, l, r, s, o.offset(bx, branch - rises + (b as f32 * boughs.slope) as i32, bz), None);
                    }
                    out.push(Att::new(o.offset(bx, branch, bz), -2, false));
                    branch -= boughs.apart.sample(r).max(1);
                }
                out
            }
            Trunk::DarkOak { lean, bough } => self.dark_oak(t, l, r, s, h, o, lean, bough.as_ref()),
            Trunk::Bending { min_leaves, bend } => {
                let dir = Dir::random_horizontal(r);
                let log_height = h - 1;
                let mut p = o;
                Self::below_trunk(t, l, r, s, p.below());
                let mut out = Vec::new();
                for i in 0..=log_height {
                    if i + 1 >= log_height + r.next_int_bound(2) {
                        p = p.rel(dir);
                    }
                    if self.room(l, p) {
                        self.log(t, l, r, s, p, None);
                    }
                    if i >= *min_leaves {
                        out.push(Att::new(p, 0, false));
                    }
                    p = p.above();
                }
                let len = bend.sample(r);
                for _ in 0..=len {
                    if self.room(l, p) {
                        self.log(t, l, r, s, p, None);
                    }
                    out.push(Att::new(p, 0, false));
                    p = p.rel(dir);
                }
                out
            }
            Trunk::Fancy => self.fancy(t, l, r, s, h, o),
            Trunk::Upwards { steps, chance, length, .. } => {
                let mut out = Vec::new();
                for hp in 0..h {
                    let cur = o.y + hp;
                    let lp = P::new(o.x, cur, o.z);
                    if self.log(t, l, r, s, lp, None) && hp < h - 1 && r.next_float() < *chance {
                        let dir = Dir::random_horizontal(r);
                        let len = length.sample(r);
                        let pos = 0.max(len - length.sample(r) - 1);
                        let st = steps.sample(r);
                        self.upwards_branch(t, l, r, s, h, &mut out, lp, cur, dir, pos, st);
                    }
                    if hp == h - 1 {
                        out.push(Att::new(P::new(o.x, cur + 1, o.z), 0, false));
                    }
                }
                out
            }
            Trunk::Cherry { count, horizontal, start, end } => self.cherry(t, l, r, s, h, o, count, horizontal, *start, end),
            Trunk::Poplar { above, amount } => {
                Self::below_trunk(t, l, r, s, o.below());
                let up_to = h - above.sample(r);
                for y in 0..h {
                    self.log(t, l, r, s, o.above_n(y), None);
                    // Direction.allShuffled, horizontal ones only (drawn every step)
                    let mut all = Dir::ALL;
                    shuffle(&mut all, r);
                    let dirs: Vec<Dir> = all.into_iter().filter(|d| d.is_horizontal()).collect();
                    if up_to - 1 == y {
                        let n = amount.sample(r);
                        for d in dirs.iter().take(n.max(0) as usize) {
                            self.log(t, l, r, s, o.above_n(y).rel(*d), Some(axis_name(*d)));
                        }
                    }
                }
                vec![Att::new(o.above_n(up_to), 0, false)]
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn forking(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P, how: &Lean, bough: Option<&IntP>) -> Vec<Att> {
        Self::below_trunk(t, l, r, s, o.below());
        let mut out = Vec::new();
        let lean = Dir::random_horizontal(r);
        let lean_height = h - how.below.sample(r);
        let mut lean_steps = how.steps.min_inclusive() + how.steps.max_inclusive() - how.steps.sample(r);
        let (mut tx, mut tz) = (o.x, o.z);
        let mut ey = None;
        for yo in 0..h {
            let yy = o.y + yo;
            if yo >= lean_height && lean_steps > 0 {
                let (sx, _, sz) = lean.step();
                tx += sx;
                tz += sz;
                lean_steps -= 1;
            }
            if self.log(t, l, r, s, P::new(tx, yy, tz), None) {
                ey = Some(yy + 1);
            }
        }
        if let Some(y) = ey {
            out.push(Att::new(P::new(tx, y, tz), 1, false));
        }
        let (mut tx, mut tz) = (o.x, o.z);
        let branch = Dir::random_horizontal(r);
        if let Some(bough) = bough.filter(|_| branch != lean && (how.boughs.1 == 1 || r.next_int_bound(how.boughs.1) < how.boughs.0)) {
            let branch_pos = lean_height - how.under.sample(r);
            let mut branch_steps = bough.sample(r);
            let mut ey = None;
            let mut yo = branch_pos;
            while yo < h && branch_steps > 0 {
                if yo >= 1 {
                    let yy = o.y + yo;
                    let (sx, _, sz) = branch.step();
                    tx += sx;
                    tz += sz;
                    if self.log(t, l, r, s, P::new(tx, yy, tz), None) {
                        ey = Some(yy + 1);
                    }
                }
                yo += 1;
                branch_steps -= 1;
            }
            if let Some(y) = ey {
                out.push(Att::new(P::new(tx, y, tz), 0, false));
            }
        }
        out
    }

    fn giant(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P) -> Vec<Att> {
        let below = o.below();
        Self::below_trunk(t, l, r, s, below);
        Self::below_trunk(t, l, r, s, below.offset(1, 0, 0));
        Self::below_trunk(t, l, r, s, below.offset(0, 0, 1));
        Self::below_trunk(t, l, r, s, below.offset(1, 0, 1));
        for hh in 0..h {
            self.log_if_free(t, l, r, s, o.offset(0, hh, 0));
            if hh < h - 1 {
                self.log_if_free(t, l, r, s, o.offset(1, hh, 0));
                self.log_if_free(t, l, r, s, o.offset(1, hh, 1));
                self.log_if_free(t, l, r, s, o.offset(0, hh, 1));
            }
        }
        vec![Att::new(o.above_n(h), 0, true)]
    }

    #[allow(clippy::too_many_arguments)]
    fn dark_oak(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P, how: &Lean, bough: Option<&IntP>) -> Vec<Att> {
        let mut out = Vec::new();
        let below = o.below();
        Self::below_trunk(t, l, r, s, below);
        Self::below_trunk(t, l, r, s, below.offset(1, 0, 0));
        Self::below_trunk(t, l, r, s, below.offset(0, 0, 1));
        Self::below_trunk(t, l, r, s, below.offset(1, 0, 1));
        let lean = Dir::random_horizontal(r);
        let lean_height = h - how.below.sample(r);
        let mut lean_steps = how.steps.min_inclusive() + how.steps.max_inclusive() - how.steps.sample(r);
        let (x, y, z) = (o.x, o.y, o.z);
        let (mut tx, mut tz) = (x, z);
        let ey = y + h - 1;
        let leaves = blocks().leaves;
        for dy in 0..h {
            if dy >= lean_height && lean_steps > 0 {
                let (sx, _, sz) = lean.step();
                tx += sx;
                tz += sz;
                lean_steps -= 1;
            }
            let p = P::new(tx, y + dy, tz);
            let st = l.get(p);
            if is_air(st) || in_tag(st, leaves) {
                self.log(t, l, r, s, p, None);
                self.log(t, l, r, s, p.offset(1, 0, 0), None);
                self.log(t, l, r, s, p.offset(0, 0, 1), None);
                self.log(t, l, r, s, p.offset(1, 0, 1), None);
            }
        }
        out.push(Att::new(P::new(tx, ey, tz), 0, true));
        let Some(bough) = bough else { return out };
        for ox in -1..=2 {
            for oz in -1..=2 {
                if (ox < 0 || ox > 1 || oz < 0 || oz > 1) && r.next_int_bound(how.boughs.1) < how.boughs.0 {
                    let length = bough.sample(r);
                    for by in 0..length {
                        self.log(t, l, r, s, P::new(x + ox, ey - by - 1, z + oz), None);
                    }
                    out.push(Att::new(P::new(x + ox, ey, z + oz), 0, false));
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn upwards_branch(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, out: &mut Vec<Att>, lp: P, cur: i32, dir: Dir, branch_pos: i32, mut steps: i32) {
        let mut height_along = cur + branch_pos;
        let (mut x, mut z) = (lp.x, lp.z);
        let mut i = branch_pos;
        while i < h && steps > 0 {
            if i >= 1 {
                let ph = cur + i;
                let (sx, _, sz) = dir.step();
                x += sx;
                z += sz;
                height_along = ph;
                let p = P::new(x, ph, z);
                if self.log(t, l, r, s, p, None) {
                    height_along += 1;
                }
                out.push(Att::new(p, 0, false));
            }
            i += 1;
            steps -= 1;
        }
        if height_along - cur > 1 {
            let fp = P::new(x, height_along, z);
            out.push(Att::new(fp, 0, false));
            out.push(Att::new(fp.below_n(2), 0, false));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cherry(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P, count: &IntP, horizontal: &IntP, start: (i32, i32), end: &IntP) -> Vec<Att> {
        Self::below_trunk(t, l, r, s, o.below());
        let first = 0.max(h - 1 + between_inclusive(r, start.0, start.1));
        let mut second = 0.max(h - 1 + between_inclusive(r, start.0, start.1 - 1));
        if second >= first {
            second += 1;
        }
        let n = count.sample(r);
        let middle = n == 3;
        let both = n >= 2;
        let trunk_height = if middle {
            h
        } else if both {
            first.max(second) + 1
        } else {
            first + 1
        };
        for y in 0..trunk_height {
            self.log(t, l, r, s, o.above_n(y), None);
        }
        let mut out = Vec::new();
        if middle {
            out.push(Att::new(o.above_n(trunk_height), 0, false));
        }
        let dir = Dir::random_horizontal(r);
        let a = self.cherry_branch(t, l, r, s, h, o, dir, first, first < trunk_height - 1, horizontal, end);
        out.push(a);
        if both {
            let b = self.cherry_branch(t, l, r, s, h, o, dir.opposite(), second, second < trunk_height - 1, horizontal, end);
            out.push(b);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn cherry_branch(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, h: i32, o: P, dir: Dir, from: i32, middle_up: bool, horizontal: &IntP, end: &IntP) -> Att {
        // The sideways modifier always uses the first branch's axis (both branches share it).
        let side = axis_name(dir);
        let mut lp = o.above_n(from);
        let end_off = h - 1 + end.sample(r);
        let away = middle_up || end_off < from;
        let dist = horizontal.sample(r) + if away { 1 } else { 0 };
        let end_pos = o.rel_n(dir, dist).above_n(end_off);
        let steps = if away { 2 } else { 1 };
        for _ in 0..steps {
            lp = lp.rel(dir);
            self.log(t, l, r, s, lp, Some(side));
        }
        let vertical = if end_pos.y > lp.y { Dir::Up } else { Dir::Down };
        loop {
            let distance = lp.manhattan(end_pos);
            if distance == 0 {
                return Att::new(end_pos.above(), 0, false);
            }
            let chance = (end_pos.y - lp.y).abs() as f32 / distance as f32;
            let grow_up = r.next_float() < chance;
            lp = lp.rel(if grow_up { vertical } else { dir });
            self.log(t, l, r, s, lp, if grow_up { None } else { Some(side) });
        }
    }

    fn fancy(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, tree_height: i32, o: P) -> Vec<Att> {
        let height = tree_height + 2;
        let trunk_height = mth::floor(height as f64 * 0.618);
        Self::below_trunk(t, l, r, s, o.below());
        let clusters = 1.min(mth::floor(1.382 + (height as f64 / 13.0).powf(2.0)));
        let trunk_top = o.y + trunk_height;
        let mut rel_y = height - 5;
        // (attachment position, branch base y)
        let mut coords: Vec<(P, i32)> = vec![(o.above_n(rel_y), trunk_top)];
        while rel_y >= 0 {
            let shape = fancy_shape(height, rel_y);
            if shape >= 0.0 {
                for _ in 0..clusters {
                    let radius = shape as f64 * (r.next_float() as f64 + 0.328);
                    let angle = (r.next_float() * 2.0f32) as f64 * std::f64::consts::PI;
                    let x = radius * angle.sin() + 0.5;
                    let z = radius * angle.cos() + 0.5;
                    let start = o.offset(mth::floor(x), rel_y - 1, mth::floor(z));
                    let end = start.above_n(5);
                    if self.limb(t, l, r, s, start, end, false) {
                        let dx = o.x - start.x;
                        let dz = o.z - start.z;
                        let branch_height = start.y as f64 - ((dx * dx + dz * dz) as f64).sqrt() * 0.381;
                        let branch_top = if branch_height > trunk_top as f64 { trunk_top } else { branch_height as i32 };
                        let base = P::new(o.x, branch_top, o.z);
                        if self.limb(t, l, r, s, base, start, false) {
                            coords.push((start, base.y));
                        }
                    }
                }
            }
            rel_y -= 1;
        }
        self.limb(t, l, r, s, o, o.above_n(trunk_height), true);
        let trim = |local_y: i32| local_y as f64 >= height as f64 * 0.2;
        for &(pos, base_y) in &coords {
            let base = P::new(o.x, base_y, o.z);
            if base != pos && trim(base_y - o.y) {
                self.limb(t, l, r, s, base, pos, true);
            }
        }
        coords.iter().filter(|(_, b)| trim(b - o.y)).map(|(p, _)| Att::new(*p, 0, false)).collect()
    }

    /// `FancyTrunkPlacer.makeLimb`.
    #[allow(clippy::too_many_arguments)]
    fn limb(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, start: P, end: P, place: bool) -> bool {
        if !place && start == end {
            return true;
        }
        let d = end.sub(start);
        let steps = d.x.abs().max(d.y.abs()).max(d.z.abs());
        let fx = d.x as f32 / steps as f32;
        let fy = d.y as f32 / steps as f32;
        let fz = d.z as f32 / steps as f32;
        for i in 0..=steps {
            let fi = i as f32;
            let p = start.offset(floor_f(0.5 + fi * fx), floor_f(0.5 + fi * fy), floor_f(0.5 + fi * fz));
            if place {
                let xd = (p.x - start.x).abs();
                let zd = (p.z - start.z).abs();
                let m = xd.max(zd);
                let axis = if m > 0 { if xd == m { "x" } else { "z" } } else { "y" };
                self.log(t, l, r, s, p, Some(axis));
            } else if !self.is_free(l, p) {
                return false;
            }
        }
        true
    }
}

/// `Mth.floor(float)`.
fn floor_f(f: f32) -> i32 {
    let i = f as i32;
    if f < i as f32 { i - 1 } else { i }
}

/// `FancyTrunkPlacer.treeShape`.
fn fancy_shape(height: i32, y: i32) -> f32 {
    if (y as f32) < height as f32 * 0.3 {
        return -1.0;
    }
    let radius = height as f32 / 2.0;
    let adjacent = radius - y as f32;
    let mut distance = (radius * radius - adjacent * adjacent).sqrt();
    if adjacent == 0.0 {
        distance = radius;
    } else if adjacent.abs() >= radius {
        return 0.0;
    }
    distance * 0.5
}

// ---------------------------------------------------------------- foliage placers

struct FoliagePlacer {
    radius: IntP,
    offset: IntP,
    kind: Foliage,
}

enum Foliage {
    Blob(i32),
    Bush(i32),
    Fancy(i32),
    Spruce(IntP),
    Pine(IntP),
    Acacia,
    Jungle(i32),
    /// The same, always as high as it says.
    Round(IntP),
    /// (How much wider it is at its foot.)
    MegaPine(IntP, f32),
    DarkOak,
    RandomSpread(IntP, i32),
    Cherry { height: IntP, wide_hole: f32, corner_hole: f32, hanging: f32, hanging_ext: f32 },
    Poplar { height: IntP, side_hole: f32 },
    /// Bedrock's `canopy`: layers from `low` to `high` over the trunk, each wider than the one above it by
    /// `slope.0 / slope.1`, that leave out their corners by chance (from the lowest layer up).
    Layers { low: i32, high: i32, least: i32, slope: (i32, i32), corners: Vec<f32> },
}

impl FoliagePlacer {
    fn parse(v: &Value) -> R<FoliagePlacer> {
        let kind = match strip(ty(v)) {
            "blob_foliage_placer" => Foliage::Blob(int(v, "height")?),
            "bush_foliage_placer" => Foliage::Bush(int(v, "height")?),
            "fancy_foliage_placer" => Foliage::Fancy(int(v, "height")?),
            "spruce_foliage_placer" => Foliage::Spruce(IntP::parse(field(v, "trunk_height")?)?),
            "pine_foliage_placer" => Foliage::Pine(IntP::parse(field(v, "height")?)?),
            "acacia_foliage_placer" => Foliage::Acacia,
            "jungle_foliage_placer" => Foliage::Jungle(int(v, "height")?),
            "mega_pine_foliage_placer" => Foliage::MegaPine(IntP::parse(field(v, "crown_height")?)?, 3.5),
            "dark_oak_foliage_placer" => Foliage::DarkOak,
            "random_spread_foliage_placer" => Foliage::RandomSpread(IntP::parse(field(v, "foliage_height")?)?, int(v, "leaf_placement_attempts")?),
            "cherry_foliage_placer" => Foliage::Cherry {
                height: IntP::parse(field(v, "height")?)?,
                wide_hole: float(v, "wide_bottom_layer_hole_chance")?,
                corner_hole: float(v, "corner_hole_chance")?,
                hanging: float(v, "hanging_leaves_chance")?,
                hanging_ext: float(v, "hanging_leaves_extension_chance")?,
            },
            "poplar_foliage_placer" => Foliage::Poplar { height: IntP::parse(field(v, "height")?)?, side_hole: float(v, "side_hole_chance")? },
            t => return Err(format!("unknown foliage placer {t}")),
        };
        Ok(FoliagePlacer { radius: IntP::parse(field(v, "radius")?)?, offset: IntP::parse(field(v, "offset")?)?, kind })
    }

    fn foliage_height(&self, r: &mut Random, tree_height: i32) -> i32 {
        match &self.kind {
            Foliage::Blob(h) | Foliage::Bush(h) | Foliage::Fancy(h) | Foliage::Jungle(h) => *h,
            Foliage::Spruce(th) => 4.max(tree_height - th.sample(r)),
            Foliage::Pine(h) | Foliage::MegaPine(h, _) | Foliage::Round(h) | Foliage::RandomSpread(h, _) => h.sample(r),
            Foliage::Cherry { height, .. } | Foliage::Poplar { height, .. } => height.sample(r),
            Foliage::Acacia => 0,
            Foliage::DarkOak => 4,
            Foliage::Layers { low, high, .. } => high - low + 1,
        }
    }

    fn foliage_radius(&self, r: &mut Random, trunk_height: i32) -> i32 {
        let base = self.radius.sample(r);
        match self.kind {
            Foliage::Pine(_) => base + r.next_int_bound((trunk_height + 1).max(1)),
            _ => base,
        }
    }

    /// `shouldSkipLocation` (distances already made absolute).
    fn skip(&self, r: &mut Random, dx: i32, y: i32, dz: i32, rad: i32, double: bool) -> bool {
        match &self.kind {
            Foliage::Blob(_) => dx == rad && dz == rad && (r.next_int_bound(2) == 0 || y == 0),
            Foliage::Bush(_) => dx == rad && dz == rad && r.next_int_bound(2) == 0,
            Foliage::Fancy(_) => {
                let (a, b) = (dx as f32 + 0.5, dz as f32 + 0.5);
                a * a + b * b > (rad * rad) as f32
            }
            Foliage::Spruce(_) | Foliage::Pine(_) => dx == rad && dz == rad && rad > 0,
            Foliage::Acacia => {
                if y == 0 {
                    (dx > 1 || dz > 1) && dx != 0 && dz != 0
                } else {
                    dx == rad && dz == rad && rad > 0
                }
            }
            Foliage::Jungle(_) | Foliage::Round(_) | Foliage::MegaPine(..) => dx + dz >= 7 || dx * dx + dz * dz > rad * rad,
            Foliage::DarkOak => {
                if y == -1 && !double {
                    dx == rad && dz == rad
                } else {
                    y == 1 && dx + dz > rad * 2 - 2
                }
            }
            Foliage::RandomSpread(..) | Foliage::Poplar { .. } => false,
            Foliage::Layers { low, corners, .. } => {
                let bare = corners.get((y - low) as usize).or(corners.last()).copied().unwrap_or(0.0);
                dx == rad && dz == rad && bare > 0.0 && r.next_float() < bare
            }
            Foliage::Cherry { wide_hole, corner_hole, .. } => {
                if y == -1 && (dx == rad || dz == rad) && r.next_float() < *wide_hole {
                    return true;
                }
                let corner = dx == rad && dz == rad;
                if rad > 2 {
                    corner || dx + dz > rad * 2 - 2 && r.next_float() < *corner_hole
                } else {
                    corner && r.next_float() < *corner_hole
                }
            }
        }
    }

    /// `shouldSkipLocationSigned`.
    fn skip_signed(&self, r: &mut Random, dx: i32, y: i32, dz: i32, rad: i32, double: bool) -> bool {
        if matches!(self.kind, Foliage::DarkOak) && !(y != 0 || !double || dx != -rad && dx < rad || dz != -rad && dz < rad) {
            return true;
        }
        let (mx, mz) = if double { (dx.abs().min((dx - 1).abs()), dz.abs().min((dz - 1).abs())) } else { (dx.abs(), dz.abs()) };
        self.skip(r, mx, y, mz, rad, double)
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, o: P, rad: i32, y: i32, double: bool) {
        let off = if double { 1 } else { 0 };
        for dx in -rad..=rad + off {
            for dz in -rad..=rad + off {
                if !self.skip_signed(r, dx, y, dz, rad, double) {
                    try_leaf(t, l, r, s, o.offset(dx, y, dz));
                }
            }
        }
    }

    /// `placeLeavesRowWithHangingLeavesBelow`.
    #[allow(clippy::too_many_arguments)]
    fn row_hanging(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, o: P, rad: i32, y: i32, double: bool, chance: f32, ext: f32) {
        self.row(t, l, r, s, o, rad, y, double);
        let off = if double { 1 } else { 0 };
        let log = o.below();
        for along in Dir::HORIZONTAL {
            let to_edge = along.clockwise();
            let edge = if matches!(to_edge, Dir::South | Dir::East) { rad + off } else { rad };
            let mut p = o.offset(0, y - 1, 0).rel_n(to_edge, edge).rel_n(along, -rad);
            let mut i = -rad;
            while i < rad + off {
                let above = s.foliage.contains(p.above());
                if above && try_extension(t, l, r, s, chance, log, p) {
                    try_extension(t, l, r, s, ext, log, p.below());
                }
                i += 1;
                p = p.rel(along);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_foliage(&self, t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, _tree_height: i32, a: Att, fh: i32, leaf_radius: i32) {
        let offset = self.offset.sample(r);
        let double = a.double();
        match &self.kind {
            Foliage::Blob(_) => {
                let fho = fh + a.height_off;
                let mut yo = offset;
                while yo >= offset - fho {
                    let rad = (leaf_radius + a.radius - 1 - yo / 2).max(0);
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    yo -= 1;
                }
            }
            Foliage::Bush(_) => {
                let fho = fh + a.height_off;
                let mut yo = offset;
                while yo >= offset - fho {
                    let rad = leaf_radius + a.radius - 1 - yo;
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    yo -= 1;
                }
            }
            Foliage::Fancy(_) => {
                let mut yo = offset;
                while yo >= offset - fh {
                    let rad = leaf_radius + if yo != offset && yo != offset - fh { 1 } else { 0 };
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    yo -= 1;
                }
            }
            Foliage::Spruce(_) => {
                let mut rad = r.next_int_bound(2);
                let mut max_rad = 1;
                let mut min_rad = 0;
                let fho = fh + a.height_off;
                let mut yo = offset;
                while yo >= -fho {
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    if rad >= max_rad {
                        rad = min_rad;
                        min_rad = 1;
                        max_rad = (max_rad + 1).min(leaf_radius + a.radius);
                    } else {
                        rad += 1;
                    }
                    yo -= 1;
                }
            }
            Foliage::Pine(_) => {
                let mut rad = 0;
                let fho = fh + a.height_off;
                let mut yo = offset;
                while yo >= offset - fho {
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    if rad >= 1 && yo == offset - fho + 1 {
                        rad -= 1;
                    } else if rad < leaf_radius + a.radius {
                        rad += 1;
                    }
                    yo -= 1;
                }
            }
            Foliage::Acacia => {
                let fp = a.pos.above_n(offset);
                let fho = fh + a.height_off;
                self.row(t, l, r, s, fp, leaf_radius + a.radius, -1 - fho, double);
                self.row(t, l, r, s, fp, leaf_radius - 1, -fho, double);
                self.row(t, l, r, s, fp, leaf_radius + a.radius - 1, 0, double);
            }
            Foliage::Jungle(_) | Foliage::Round(_) => {
                let leaf_height = (if double || matches!(self.kind, Foliage::Round(_)) { fh } else { 1 + r.next_int_bound(2) }) + a.height_off;
                let mut yo = offset;
                while yo >= offset - leaf_height {
                    let rad = leaf_radius + a.radius + 1 - yo;
                    self.row(t, l, r, s, a.pos, rad, yo, double);
                    yo -= 1;
                }
            }
            Foliage::MegaPine(_, wider) => {
                let fp = a.pos;
                let mut prev = 0;
                let fho = fh + a.height_off;
                for yy in fp.y - fho + offset..=fp.y + offset {
                    let yo = fp.y - yy;
                    let smooth = leaf_radius + a.radius + floor_f(yo as f32 / fho as f32 * wider);
                    let jagged = if yo > 0 && smooth == prev && yy & 1 == 0 { smooth + 1 } else { smooth };
                    self.row(t, l, r, s, P::new(fp.x, yy, fp.z), jagged, 0, double);
                    prev = smooth;
                }
            }
            Foliage::DarkOak => {
                let p = a.pos.above_n(offset);
                if double {
                    self.row(t, l, r, s, p, leaf_radius + 2, -1, double);
                    self.row(t, l, r, s, p, leaf_radius + 3, 0, double);
                    self.row(t, l, r, s, p, leaf_radius + 2, 1, double);
                    if r.next_bool() {
                        self.row(t, l, r, s, p, leaf_radius, 2, double);
                    }
                } else {
                    self.row(t, l, r, s, p, leaf_radius + 2, -1, double);
                    self.row(t, l, r, s, p, leaf_radius + 1, 0, double);
                }
            }
            Foliage::RandomSpread(_, attempts) => {
                let o = a.pos;
                for _ in 0..*attempts {
                    let dx = r.next_int_bound(leaf_radius) - r.next_int_bound(leaf_radius);
                    let dy = r.next_int_bound(fh) - r.next_int_bound(fh);
                    let dz = r.next_int_bound(leaf_radius) - r.next_int_bound(leaf_radius);
                    try_leaf(t, l, r, s, o.offset(dx, dy, dz));
                }
            }
            Foliage::Cherry { hanging, hanging_ext, .. } => {
                let fp = a.pos.above_n(offset);
                let rad = leaf_radius + a.radius - 1;
                let fho = fh + a.height_off;
                self.row(t, l, r, s, fp, rad - 2, fho - 3, double);
                self.row(t, l, r, s, fp, rad - 1, fho - 4, double);
                let mut y = fho - 5;
                while y >= 0 {
                    self.row(t, l, r, s, fp, rad, y, double);
                    y -= 1;
                }
                self.row_hanging(t, l, r, s, fp, rad, -1, double, *hanging, *hanging_ext);
                self.row_hanging(t, l, r, s, fp, rad - 1, -2, double, *hanging, *hanging_ext);
            }
            Foliage::Layers { low, high, least, slope, .. } => {
                for y in (*low..=*high).rev() {
                    let rad = (least + (high - y) * slope.0 / slope.1).clamp(0, 16);
                    self.row(t, l, r, s, a.pos, rad, y, double);
                }
            }
            Foliage::Poplar { side_hole, .. } => {
                let fp = a.pos.above_n(offset);
                let rad = leaf_radius + a.radius - 1;
                let flip = r.next_bool();
                let fho = fh + a.height_off;
                let pr = |l: &mut Region, r: &mut Random, s: &mut Sets, rad: i32, y: i32| poplar_row(t, l, r, s, fp, rad, y, double, fho, flip, *side_hole);
                pr(l, r, s, rad - 2, fho - 1);
                pr(l, r, s, rad - 1, fho - 2);
                pr(l, r, s, rad - 1, fho - 3);
                let mut y = fho - 4;
                while y >= 1 {
                    pr(l, r, s, rad, y);
                    y -= 1;
                }
                poplar_logs(t, l, r, s, fp, rad, fho - 4, double, fho, flip);
                pr(l, r, s, rad - 1, 0);
                pr(l, r, s, (rad - 2).clamp(1, 2), -1);
            }
        }
    }
}

/// `FoliagePlacer.tryPlaceLeaf`.
fn try_leaf(t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, p: P) -> bool {
    let cur = l.get(p);
    if prop_bool(cur, "persistent") || !t.trunk_placer.room(l, p) {
        return false;
    }
    let mut st = t.foliage.get(l, r, p);
    if has_prop(st, "waterlogged") {
        st = with_prop(st, "waterlogged", if l.fluid(p).is_source_of(FLUID_WATER) { "true" } else { "false" });
    }
    s.leaf(l, p, st);
    true
}

/// `FoliagePlacer.tryPlaceExtension`.
fn try_extension(t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, chance: f32, log: P, p: P) -> bool {
    if p.manhattan(log) >= 7 {
        return false;
    }
    if r.next_float() > chance {
        return false;
    }
    try_leaf(t, l, r, s, p)
}

fn poplar_partial_row(fh: i32, y: i32) -> bool {
    fh - 1 == y || fh - 2 == y
}

fn poplar_corner_cut(dx: i32, dz: i32, rad: i32, partial: bool, flip: bool) -> i32 {
    let small = if flip { dx > 0 && dz > 0 || dz < 0 && dx < 0 } else { dx > 0 && dz < 0 || dz > 0 && dx < 0 };
    if small {
        rad - 1
    } else if partial {
        rad + 1
    } else {
        rad
    }
}

fn in_rhombus(rad: i32, ax: i32, az: i32, cut: i32, extra: i32) -> bool {
    ax + az <= rad * 2 - (cut + extra)
}

#[allow(clippy::too_many_arguments)]
fn poplar_row(t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, o: P, rad: i32, y: i32, double: bool, fh: i32, flip: bool, side_hole: f32) {
    let off = if double { 1 } else { 0 };
    for dx in -rad..=rad + off {
        for dz in -rad..=rad + off {
            let partial = poplar_partial_row(fh, y);
            let cut = poplar_corner_cut(dx, dz, rad, partial, flip);
            let (ax, az) = (dx.abs(), dz.abs());
            let edge = ax == rad || az == rad;
            let skip = if partial && edge {
                true
            } else {
                let extra = if r.next_float() <= side_hole { 1 } else { 0 };
                !in_rhombus(rad, ax, az, cut, extra)
            };
            if !skip {
                try_leaf(t, l, r, s, o.offset(dx, y, dz));
            }
        }
    }
}

/// `PoplarFoliagePlacer.replaceLeavesWithLog`: logs go in through the foliage setter.
#[allow(clippy::too_many_arguments)]
fn poplar_logs(t: &Tree, l: &mut Region, r: &mut Random, s: &mut Sets, o: P, rad: i32, y: i32, double: bool, fh: i32, flip: bool) {
    let off = if double { 1 } else { 0 };
    for dx in -rad..=rad + off {
        for dz in -rad..=rad + off {
            let (ax, az) = (dx.abs(), dz.abs());
            let cut = poplar_corner_cut(dx, dz, rad, poplar_partial_row(fh, y), flip);
            if in_rhombus(rad, ax, az, cut, 2) && (az == 0 && rad - ax >= 4 || ax == 0 && rad - az >= 4) {
                let p = o.offset(dx, y, dz);
                let axis = if az == 0 { "x" } else { "z" };
                let cur = l.get(p);
                if cur == t.foliage.get(l, r, p) {
                    let st = try_set(t.trunk.get(l, r, p), "axis", axis);
                    s.leaf(l, p, st);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- root placers

struct Roots {
    offset_y: IntP,
    provider: Arc<StateP>,
    above: Option<(Arc<StateP>, f32)>,
    through: BlockSet,
    muddy_in: BlockSet,
    muddy: Arc<StateP>,
    max_width: i32,
    max_length: i32,
    skew: f32,
}

impl Roots {
    fn parse(v: &Value) -> R<Roots> {
        if strip(ty(v)) != "mangrove_root_placer" {
            return Err(format!("unknown root placer {}", ty(v)));
        }
        let m = field(v, "mangrove_root_placement")?;
        Ok(Roots {
            offset_y: IntP::parse(field(v, "trunk_offset_y")?)?,
            provider: provider(field(v, "root_provider")?)?,
            above: match v.get("above_root_placement") {
                Some(a) => Some((provider(field(a, "above_root_provider")?)?, float(a, "above_root_placement_chance")?)),
                None => None,
            },
            through: BlockSet::parse(field(m, "can_grow_through")?)?,
            muddy_in: BlockSet::parse(field(m, "muddy_roots_in")?)?,
            muddy: provider(field(m, "muddy_roots_provider")?)?,
            max_width: int(m, "max_root_width")?,
            max_length: int(m, "max_root_length")?,
            skew: float(m, "random_skew_chance")?,
        })
    }

    fn can_place(&self, l: &Region, p: P) -> bool {
        valid_tree_pos(l, p) || self.through.contains(l.get(p))
    }

    fn waterlogged(l: &Region, p: P, s: u16) -> u16 {
        if has_prop(s, "waterlogged") { with_prop(s, "waterlogged", if l.fluid(p).is_water() { "true" } else { "false" }) } else { s }
    }

    fn place_roots(&self, l: &mut Region, r: &mut Random, s: &mut Sets, origin: P, trunk: P) -> bool {
        let mut c = origin;
        while c.y < trunk.y {
            if !self.can_place(l, c) {
                return false;
            }
            c = c.above();
        }
        let mut positions = vec![trunk.below()];
        for d in Dir::HORIZONTAL {
            let p = trunk.rel(d);
            let mut dirs = Vec::new();
            if !self.simulate(l, r, p, d, trunk, &mut dirs, 0) {
                return false;
            }
            positions.extend(dirs);
            positions.push(trunk.rel(d));
        }
        for p in positions {
            self.place_root(l, r, s, p);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn simulate(&self, l: &Region, r: &mut Random, p: P, d: Dir, origin: P, out: &mut Vec<P>, layer: i32) -> bool {
        if layer == self.max_length || out.len() as i32 > self.max_length {
            return false;
        }
        for q in self.potential(p, d, r, origin) {
            if self.can_place(l, q) {
                out.push(q);
                if !self.simulate(l, r, q, d, origin, out, layer + 1) {
                    return false;
                }
            }
        }
        true
    }

    fn potential(&self, p: P, d: Dir, r: &mut Random, origin: P) -> Vec<P> {
        let below = p.below();
        let next = p.rel(d);
        let width = p.manhattan(origin);
        if width > self.max_width - 3 && width <= self.max_width {
            if r.next_float() < self.skew { vec![below, next.below()] } else { vec![below] }
        } else if width > self.max_width || r.next_float() < self.skew {
            vec![below]
        } else if r.next_bool() {
            vec![next]
        } else {
            vec![below]
        }
    }

    fn place_root(&self, l: &mut Region, r: &mut Random, s: &mut Sets, p: P) {
        if self.muddy_in.contains(l.get(p)) {
            let st = self.muddy.get(l, r, p);
            s.root(l, p, Self::waterlogged(l, p, st));
            return;
        }
        if !self.can_place(l, p) {
            return;
        }
        let st = self.provider.get(l, r, p);
        s.root(l, p, Self::waterlogged(l, p, st));
        if let Some((prov, chance)) = &self.above {
            let up = p.above();
            if r.next_float() < *chance && l.is_air(up) {
                let st = prov.get(l, r, up);
                s.root(l, up, Self::waterlogged(l, up, st));
            }
        }
    }
}

// ---------------------------------------------------------------- decorators

/// `TreeDecorator.Context`: the placed blocks as lists sorted by y (stable).
struct Ctx {
    logs: Vec<P>,
    leaves: Vec<P>,
    roots: Vec<P>,
}

impl Ctx {
    fn new(trunks: &JSet, foliage: &JSet, roots: &JSet) -> Ctx {
        let sorted = |s: &JSet| {
            let mut v = s.to_vec();
            v.sort_by_key(|p| p.y);
            v
        };
        Ctx { logs: sorted(trunks), leaves: sorted(foliage), roots: sorted(roots) }
    }

    /// `TreeFeature.getLowestTrunkOrRootOfTree`.
    fn lowest(&self) -> Vec<P> {
        if self.roots.is_empty() {
            self.logs.clone()
        } else if !self.logs.is_empty() && self.roots[0].y == self.logs[0].y {
            self.logs.iter().chain(self.roots.iter()).copied().collect()
        } else {
            self.roots.clone()
        }
    }
}

/// The decoration setter: trees record what decorators place, fallen trees don't.
struct DecoSet<'a>(Option<&'a mut JSet>);

impl DecoSet<'_> {
    fn set(&mut self, l: &mut Region, p: P, s: u16) {
        if let Some(j) = self.0.as_mut() {
            j.insert(p);
        }
        l.set(p, s, 19);
    }
    fn vine(&mut self, l: &mut Region, p: P, face: &str) {
        self.set(l, p, with_prop(default_state("vine"), face, "true"));
    }
}

enum Deco {
    TrunkVine,
    LeaveVine(f32),
    Cocoa(f32),
    Beehive(f32),
    AlterGround(Arc<StateP>),
    PlaceOnGround { tries: i32, radius: i32, height: i32, provider: Arc<StateP> },
    AttachedToLeaves { chance: f32, ex_xz: i32, ex_y: i32, provider: Arc<StateP>, empty: i32, dirs: Vec<Dir> },
    AttachedToLogs { chance: f32, provider: Arc<StateP>, dirs: Vec<Dir> },
    CreakingHeart(f32),
    PaleMoss { leaves: f32, trunk: f32, ground: f32, patch: Arc<Feature> },
    ShelfMushroom(f32),
}

fn decorators(v: Option<&Value>) -> R<Vec<Deco>> {
    let Some(list) = v.and_then(|v| v.as_array()) else { return Ok(Vec::new()) };
    list.iter().map(Deco::parse).collect()
}

fn dirs(v: &Value) -> R<Vec<Dir>> {
    v.as_array().ok_or("directions")?.iter().map(|d| d.as_str().and_then(Dir::from_name).ok_or_else(|| "bad direction".to_string())).collect()
}

impl Deco {
    fn parse(v: &Value) -> R<Deco> {
        Ok(match strip(ty(v)) {
            "trunk_vine" => Deco::TrunkVine,
            "leave_vine" => Deco::LeaveVine(float(v, "probability")?),
            "cocoa" => Deco::Cocoa(float(v, "probability")?),
            "beehive" => Deco::Beehive(float(v, "probability")?),
            "alter_ground" => Deco::AlterGround(provider(field(v, "provider")?)?),
            "place_on_ground" => Deco::PlaceOnGround {
                tries: int_or(v, "tries", 128),
                radius: int_or(v, "radius", 2),
                height: int_or(v, "height", 1),
                provider: provider(field(v, "block_state_provider")?)?,
            },
            "attached_to_leaves" => Deco::AttachedToLeaves {
                chance: float(v, "probability")?,
                ex_xz: int(v, "exclusion_radius_xz")?,
                ex_y: int(v, "exclusion_radius_y")?,
                provider: provider(field(v, "block_provider")?)?,
                empty: int(v, "required_empty_blocks")?,
                dirs: dirs(field(v, "directions")?)?,
            },
            "attached_to_logs" => Deco::AttachedToLogs { chance: float(v, "probability")?, provider: provider(field(v, "block_provider")?)?, dirs: dirs(field(v, "directions")?)? },
            "creaking_heart" => Deco::CreakingHeart(float(v, "probability")?),
            "pale_moss" => Deco::PaleMoss {
                leaves: float(v, "leaves_probability")?,
                trunk: float(v, "trunk_probability")?,
                ground: float(v, "ground_probability")?,
                patch: super::configured_ref("minecraft:pale_moss_patch")?,
            },
            "shelf_mushroom" => Deco::ShelfMushroom(float(v, "probability")?),
            t => return Err(format!("unknown tree decorator {t}")),
        })
    }

    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, c: &Ctx, out: &mut DecoSet) {
        match self {
            Deco::TrunkVine => {
                for &p in &c.logs {
                    for (d, face) in [(Dir::West, "east"), (Dir::East, "west"), (Dir::North, "south"), (Dir::South, "north")] {
                        if r.next_int_bound(3) > 0 {
                            let q = p.rel(d);
                            if l.is_air(q) {
                                out.vine(l, q, face);
                            }
                        }
                    }
                }
            }
            Deco::LeaveVine(chance) => {
                for &p in &c.leaves {
                    for (d, face) in [(Dir::West, "east"), (Dir::East, "west"), (Dir::North, "south"), (Dir::South, "north")] {
                        if r.next_float() < *chance {
                            let q = p.rel(d);
                            if l.is_air(q) {
                                out.vine(l, q, face);
                                let mut below = q.below();
                                let mut n = 4;
                                while l.is_air(below) && n > 0 {
                                    out.vine(l, below, face);
                                    below = below.below();
                                    n -= 1;
                                }
                            }
                        }
                    }
                }
            }
            Deco::Cocoa(chance) => {
                if r.next_float() >= *chance || c.logs.is_empty() {
                    return;
                }
                let tree_y = c.logs[0].y;
                let cocoa = default_state("cocoa");
                for &p in c.logs.iter().filter(|p| p.y - tree_y <= 2) {
                    for d in Dir::HORIZONTAL {
                        if r.next_float() <= 0.25 {
                            let (sx, _, sz) = d.opposite().step();
                            let q = p.offset(sx, 0, sz);
                            if l.is_air(q) {
                                let st = with_prop(with_prop(cocoa, "age", &r.next_int_bound(3).to_string()), "facing", d.name());
                                out.set(l, q, st);
                            }
                        }
                    }
                }
            }
            Deco::Beehive(chance) => {
                if c.logs.is_empty() || r.next_float() >= *chance {
                    return;
                }
                let hive_y = if !c.leaves.is_empty() {
                    (c.leaves[0].y - 1).max(c.logs[0].y + 1)
                } else {
                    (c.logs[0].y + 1 + r.next_int_bound(3)).min(c.logs[c.logs.len() - 1].y)
                };
                let mut spots: Vec<P> = c.logs.iter().filter(|p| p.y == hive_y).flat_map(|p| [Dir::East, Dir::South, Dir::West].map(|d| p.rel(d))).collect();
                if spots.is_empty() {
                    return;
                }
                shuffle(&mut spots, r);
                let Some(&hive) = spots.iter().find(|&&p| l.is_air(p) && l.is_air(p.rel(Dir::South))) else { return };
                out.set(l, hive, with_prop(default_state("bee_nest"), "facing", "south"));
                if l.can_write(hive) {
                    use crate::nbt::{Compound, Tag};
                    let n = 2 + r.next_int_bound(2);
                    let mut bees = Vec::new();
                    for _ in 0..n {
                        let mut entity = Compound::new();
                        entity.insert("id", Tag::String("minecraft:bee".into()));
                        let mut bee = Compound::new();
                        bee.insert("entity_data", Tag::Compound(entity));
                        bee.insert("ticks_in_hive", Tag::Int(r.next_int_bound(599)));
                        bee.insert("min_ticks_in_hive", Tag::Int(600));
                        bees.push(Tag::Compound(bee));
                    }
                    let mut data = Compound::new();
                    data.insert("id", Tag::String("minecraft:beehive".into()));
                    data.insert("bees", Tag::List(10, bees));
                    l.set_block_entity(hive, data);
                }
            }
            Deco::AlterGround(prov) => {
                let positions = c.lowest();
                let Some(first) = positions.first() else { return };
                let min_y = first.y;
                for &p in positions.iter().filter(|p| p.y == min_y) {
                    alter_circle(l, r, out, prov, p.offset(-1, 0, -1));
                    alter_circle(l, r, out, prov, p.offset(2, 0, -1));
                    alter_circle(l, r, out, prov, p.offset(-1, 0, 2));
                    alter_circle(l, r, out, prov, p.offset(2, 0, 2));
                    for _ in 0..5 {
                        let n = r.next_int_bound(64);
                        let (xx, zz) = (n % 8, n / 8);
                        if xx == 0 || xx == 7 || zz == 0 || zz == 7 {
                            alter_circle(l, r, out, prov, p.offset(-3 + xx, 0, -3 + zz));
                        }
                    }
                }
            }
            Deco::PlaceOnGround { tries, radius, height, provider } => {
                let positions = c.lowest();
                let Some(&o) = positions.first() else { return };
                let min_y = o.y;
                let (mut x0, mut x1, mut z0, mut z1) = (o.x, o.x, o.z, o.z);
                for p in positions.iter().filter(|p| p.y == min_y) {
                    x0 = x0.min(p.x);
                    x1 = x1.max(p.x);
                    z0 = z0.min(p.z);
                    z1 = z1.max(p.z);
                }
                let vine = block_index("vine");
                for _ in 0..*tries {
                    let p = P::new(
                        between_inclusive(r, x0 - radius, x1 + radius),
                        between_inclusive(r, min_y - height, min_y + height),
                        between_inclusive(r, z0 - radius, z1 + radius),
                    );
                    let up = p.above();
                    let a = l.get(up);
                    if (is_air(a) || block_of(a) == vine) && solid_render(l.get(p)) && l.height_at(Hm::MotionBlockingNoLeaves, p.x, p.z) <= up.y {
                        let st = provider.get(l, r, up);
                        out.set(l, up, st);
                    }
                }
            }
            Deco::AttachedToLeaves { chance, ex_xz, ex_y, provider, empty, dirs } => {
                let mut blacklist: HashSet<P> = HashSet::new();
                let mut leaves = c.leaves.clone();
                shuffle(&mut leaves, r);
                for leaf in leaves {
                    let d = dirs[r.next_int_bound(dirs.len() as i32) as usize];
                    let q = leaf.rel(d);
                    if !blacklist.contains(&q) && r.next_float() < *chance && (1..=*empty).all(|i| l.is_air(leaf.rel_n(d, i))) {
                        for b in between_closed(q.offset(-ex_xz, -ex_y, -ex_xz), q.offset(*ex_xz, *ex_y, *ex_xz)) {
                            blacklist.insert(b);
                        }
                        let st = provider.get(l, r, q);
                        out.set(l, q, st);
                    }
                }
            }
            Deco::AttachedToLogs { chance, provider, dirs } => {
                let mut logs = c.logs.clone();
                shuffle(&mut logs, r);
                for p in logs {
                    let d = dirs[r.next_int_bound(dirs.len() as i32) as usize];
                    let q = p.rel(d);
                    if r.next_float() <= *chance && l.is_air(q) {
                        let st = provider.get(l, r, q);
                        out.set(l, q, st);
                    }
                }
            }
            Deco::CreakingHeart(chance) => {
                if c.logs.is_empty() || r.next_float() >= *chance {
                    return;
                }
                let mut spots = c.logs.clone();
                shuffle(&mut spots, r);
                if let Some(&p) = spots.iter().find(|&&p| Dir::ALL.iter().all(|d| is_logs(l.get(p.rel(*d))))) {
                    let st = with_prop(with_prop(default_state("creaking_heart"), "creaking_heart_state", "dormant"), "natural", "true");
                    out.set(l, p, st);
                }
            }
            Deco::PaleMoss { leaves, trunk, ground, patch } => {
                let mut logs = c.logs.clone();
                shuffle(&mut logs, r);
                if logs.is_empty() {
                    return;
                }
                // Collections.min: the first of the lowest logs in the shuffled order
                let mut origin = logs[0];
                for &p in &logs[1..] {
                    if p.y < origin.y {
                        origin = p;
                    }
                }
                if r.next_float() < *ground {
                    patch.place(f, l, r, origin.above());
                }
                for &p in &c.logs {
                    if r.next_float() < *trunk {
                        let down = p.below();
                        if l.is_air(down) {
                            moss_hanger(l, r, out, down);
                        }
                    }
                }
                for &p in &c.leaves {
                    if r.next_float() < *leaves {
                        let down = p.below();
                        if l.is_air(down) {
                            moss_hanger(l, r, out, down);
                        }
                    }
                }
            }
            Deco::ShelfMushroom(chance) => {
                if r.next_float() >= *chance || c.logs.is_empty() {
                    return;
                }
                let logs = &c.logs;
                let (first, last) = (logs[0], logs[logs.len() - 1]);
                if first.y == last.y {
                    let faces = if first.x != last.x { [Dir::North, Dir::South] } else { [Dir::East, Dir::West] };
                    for &p in logs {
                        for d in faces {
                            if r.next_float() <= 0.25 {
                                let (sx, _, sz) = d.step();
                                let q = p.offset(sx, 0, sz);
                                if shelf_replaceable(l, q) && !adjacent_shelf(l, q) && !adjacent_shelf(l, p) {
                                    place_shelf(l, r, out, q, d);
                                }
                            }
                        }
                    }
                } else {
                    let a = Dir::random_horizontal(r);
                    let faces = [a, a.clockwise()];
                    let base = first.y;
                    let shelf = block_index("shelf_mushroom");
                    for &p in logs {
                        let dy = p.y - base;
                        if !(1..=4).contains(&dy) {
                            continue;
                        }
                        for d in faces {
                            if r.next_float() <= 0.25 {
                                let (sx, _, sz) = d.step();
                                let q = p.offset(sx, 0, sz);
                                if shelf_replaceable(l, q) && !l.is(q.below(), shelf) {
                                    place_shelf(l, r, out, q, d);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// `AlterGroundDecorator.placeCircle`.
fn alter_circle(l: &mut Region, r: &mut Random, out: &mut DecoSet, prov: &StateP, p: P) {
    for xx in -2i32..=2 {
        for zz in -2i32..=2 {
            if xx.abs() != 2 || zz.abs() != 2 {
                let q = p.offset(xx, 0, zz);
                let mut dy = 2;
                while dy >= -3 {
                    let cursor = q.above_n(dy);
                    if let Some(st) = prov.get_optional(l, r, cursor) {
                        out.set(l, cursor, st);
                        break;
                    }
                    if !l.is_air(cursor) && dy < 0 {
                        break;
                    }
                    dy -= 1;
                }
            }
        }
    }
}

/// `PaleMossDecorator.addMossHanger`.
fn moss_hanger(l: &mut Region, r: &mut Random, out: &mut DecoSet, mut p: P) {
    let moss = default_state("pale_hanging_moss");
    while l.is_air(p.below()) && r.next_float() >= 0.5 {
        out.set(l, p, with_prop(moss, "tip", "false"));
        p = p.below();
    }
    out.set(l, p, with_prop(moss, "tip", "true"));
}

fn shelf_replaceable(l: &Region, p: P) -> bool {
    let water = blocks().water;
    replaceable(l.get(p)) && ![p, p.offset(1, 0, 0), p.offset(-1, 0, 0), p.offset(0, 0, -1), p.offset(0, 0, 1)].iter().any(|q| l.is(*q, water))
}

fn adjacent_shelf(l: &Region, p: P) -> bool {
    let shelf = block_index("shelf_mushroom");
    Dir::HORIZONTAL.iter().any(|d| l.is(p.rel(*d), shelf))
}

fn place_shelf(l: &mut Region, r: &mut Random, out: &mut DecoSet, p: P, d: Dir) {
    let st = with_prop(with_prop(default_state("shelf_mushroom"), "age", &r.next_int_bound(2).to_string()), "facing", d.name());
    out.set(l, p, st);
}

// ---------------------------------------------------------------- fallen trees

struct FallenTree {
    trunk: Arc<StateP>,
    length: IntP,
    stump: Vec<Deco>,
    log: Vec<Deco>,
}

impl FallenTree {
    fn log_block(&self, l: &mut Region, r: &mut Random, p: P, axis: Option<&str>) -> P {
        let mut st = self.trunk.get(l, r, p);
        if let Some(a) = axis {
            st = try_set(st, "axis", a);
        }
        l.set(p, st, 3);
        l.mark_above_for_post(p);
        p
    }

    fn over_solid(l: &Region, p: P) -> bool {
        facts().sturdy(l.get(p.below()), Dir::Up)
    }

    fn decorate(&self, f: &Features, l: &mut Region, r: &mut Random, logs: &JSet, decos: &[Deco]) {
        if decos.is_empty() {
            return;
        }
        let empty = JSet::new();
        let c = Ctx::new(logs, &empty, &empty);
        let mut out = DecoSet(None);
        for d in decos {
            d.place(f, l, r, &c, &mut out);
        }
    }
}

impl Place for FallenTree {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, origin: P) -> bool {
        let stump = self.log_block(l, r, origin, None);
        let mut one = JSet::new();
        one.insert(stump);
        self.decorate(f, l, r, &one, &self.stump);
        let dir = Dir::random_horizontal(r);
        let len = self.length.sample(r) - 2;
        let mut start = origin.rel_n(dir, 2 + r.next_int_bound(2));
        // setGroundHeightForFallenLogStartPos
        start = start.above();
        for _ in 0..6 {
            if valid_tree_pos(l, start) && Self::over_solid(l, start) {
                break;
            }
            start = start.below();
        }
        // canPlaceEntireFallenLog
        let mut gap = 0;
        let mut p = start;
        for _ in 0..len {
            if !valid_tree_pos(l, p) {
                return true;
            }
            if !Self::over_solid(l, p) {
                gap += 1;
                if gap > 2 {
                    return true;
                }
            } else {
                gap = 0;
            }
            p = p.rel(dir);
        }
        let mut logs = JSet::new();
        let mut p = start;
        let axis = axis_name(dir);
        for _ in 0..len {
            logs.insert(self.log_block(l, r, p, Some(axis)));
            p = p.rel(dir);
        }
        self.decorate(f, l, r, &logs, &self.log);
        true
    }
}
