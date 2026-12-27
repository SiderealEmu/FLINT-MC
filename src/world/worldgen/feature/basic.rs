//! The small feature types: single blocks, columns, selectors, ores, disks and piles.

use crate::game::physics::Whole;
use super::super::mth;
use super::super::providers::IntP;
use super::super::rand::Random;
use super::level::*;
use super::placement::Placed;
use super::predicate::*;
use super::state::{StateP, provider};
use super::survive::can_survive;
use super::{Feature, Features, Place, configured, pick_weighted, placed, placed_list, weighted};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// Parses the feature types this module implements.
pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    let _ = configured;
    Ok(Some(match t {
        "no_op" => Arc::new(NoOp),
        "vines" => Arc::new(Vines),
        "spring_feature" => {
            let st = field(v, "state")?;
            let fluid = strip(str_of(st, "id")?);
            let source = st.get("properties").and_then(|p| p.get("source")).and_then(|x| x.as_str()) != Some("false");
            let block = match fluid {
                "lava" => blocks().s_lava,
                "water" => blocks().s_water,
                f => return Err(format!("unknown fluid {f}")),
            };
            Arc::new(Spring {
                // createLegacyBlock: a source is the liquid block at level 0
                state: if source { block } else { with_prop(block, "level", "8") },
                tick: block,
                below: bool_or(v, "requires_block_below", true),
                rocks: int_or(v, "rock_count", 4),
                holes: int_or(v, "hole_count", 1),
                valid: BlockSet::parse(field(v, "valid_blocks")?)?,
            })
        }
        "simple_block" => Arc::new(SimpleBlock { to_place: provider(field(v, "to_place")?)?, schedule_tick: bool_or(v, "schedule_tick", false) }),
        "block_column" => Arc::new(BlockColumn {
            layers: field(v, "layers")?
                .as_array()
                .ok_or("layers")?
                .iter()
                .map(|l| Ok((IntP::parse(field(l, "height")?)?, provider(field(l, "provider")?)?)))
                .collect::<R<_>>()?,
            dir: dir(v, "direction")?,
            allowed: BlockPred::parse(field(v, "allowed_placement")?)?,
            prioritize_tip: bool_or(v, "prioritize_tip", false),
        }),
        "random_selector" => Arc::new(RandomSelector {
            features: field(v, "features")?
                .as_array()
                .ok_or("features")?
                .iter()
                .map(|e| Ok((placed(field(e, "feature")?)?, float(e, "chance")?)))
                .collect::<R<_>>()?,
            default: placed(field(v, "default")?)?,
        }),
        "sequence" => Arc::new(Sequence(placed_list(field(v, "features")?)?)),
        "overlay" => Arc::new(Overlay(placed_list(field(v, "features")?)?)),
        "weighted_random_selector" => Arc::new(WeightedSelector(weighted(field(v, "features")?, placed)?)),
        "simple_random_selector" => Arc::new(SimpleSelector(placed_list(field(v, "features")?)?)),
        "random_boolean_selector" => Arc::new(BooleanSelector(placed(field(v, "feature_true")?)?, placed(field(v, "feature_false")?)?)),
        "ore" | "scattered_ore" => {
            let targets = replacements(field(v, "targets")?)?;
            let ore = Ore { by_state: targets.iter().all(|(t, _)| t.is_of_state()), targets, size: int(v, "size")?, discard: float_or(v, "discard_chance_on_air_exposure", 0.0) };
            if t == "ore" { Arc::new(ore) } else { Arc::new(ScatteredOre(ore)) }
        }
        "replace_single_block" => Arc::new(ReplaceBlock(replacements(field(v, "targets")?)?)),
        "single_block_pillar" => Arc::new(Pillar {
            block: provider(field(v, "block")?)?,
            can_replace: match v.get("can_replace") {
                Some(c) => BlockPred::parse(c)?,
                None => BlockPred::True,
            },
            dir: dir(v, "direction")?,
            chance: float_or(v, "chance_to_continue", 1.0),
            cap: match v.get("cap_feature") {
                Some(c) => Some(placed(c)?),
                None => None,
            },
        }),
        "fill_layer" => Arc::new(FillLayer { height: int(v, "height")?, state: parse_state(field(v, "state")?)? }),
        "block_blob" => Arc::new(BlockBlob { state: parse_state(field(v, "state")?)?, can_place_on: BlockPred::parse(field(v, "can_place_on")?)? }),
        "block_pile" => Arc::new(BlockPile(provider(field(v, "state_provider")?)?)),
        "disk" => Arc::new(Disk {
            state: provider(field(v, "state_provider")?)?,
            target: BlockPred::parse(field(v, "target")?)?,
            radius: IntP::parse(field(v, "radius")?)?,
            half_height: int(v, "half_height")?,
        }),
        "projected_random_patchy_square" => Arc::new(PatchySquare {
            block: provider(field(v, "block")?)?,
            through: BlockPred::parse(field(v, "project_through")?)?,
            size: IntP::parse(field(v, "size")?)?,
            max_drop: int(v, "max_projection_height")?,
        }),
        "random_neighbor_spread" => Arc::new(NeighborSpread {
            block: provider(field(v, "block")?)?,
            neighbors: BlockSet::parse(field(v, "accepted_neighbors")?)?,
            can_replace: BlockPred::parse(field(v, "can_replace")?)?,
            attempts: IntP::parse(field(v, "attempts")?)?,
            xz: IntP::parse(field(v, "xz_offset")?)?,
            y: IntP::parse(field(v, "y_offset")?)?,
        }),
        _ => return Ok(None),
    }))
}

fn replacements(v: &Value) -> R<Vec<(RuleTest, u16)>> {
    v.as_array().ok_or("targets")?.iter().map(|e| Ok((RuleTest::parse(field(e, "target")?)?, parse_state(field(e, "state")?)?))).collect()
}

/// `BlockPos.betweenClosed`: x fastest, then y, then z.
pub fn between_closed(a: P, b: P) -> impl Iterator<Item = P> {
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    let (z0, z1) = (a.z.min(b.z), a.z.max(b.z));
    (z0..=z1).flat_map(move |z| (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| P::new(x, y, z))))
}

fn class(s: u16) -> &'static str {
    crate::data::items::block_extra(block_of(s)).class
}

/// `instanceof DoublePlantBlock`.
pub fn is_double_plant(s: u16) -> bool {
    matches!(class(s), "DoublePlantBlock" | "TallFlowerBlock" | "TallSeagrassBlock" | "SmallDripleafBlock" | "PitcherCropBlock")
}

/// `DoublePlantBlock.copyWaterloggedFrom`.
fn copy_waterlogged(l: &Region, p: P, s: u16) -> u16 {
    if has_prop(s, "waterlogged") { with_prop(s, "waterlogged", if l.fluid(p).is_water() { "true" } else { "false" }) } else { s }
}

/// `DoublePlantBlock.placeAt`.
pub fn place_double_plant(l: &mut Region, s: u16, p: P, flags: u32) {
    let lower = copy_waterlogged(l, p, with_prop(s, "half", "lower"));
    l.set(p, lower, flags);
    let up = p.above();
    let upper = copy_waterlogged(l, up, with_prop(s, "half", "upper"));
    l.set(up, upper, flags);
}

// ---------------------------------------------------------------- pale moss carpet

const SIDES: [(Dir, &str); 4] = [(Dir::North, "north"), (Dir::East, "east"), (Dir::South, "south"), (Dir::West, "west")];

/// `MultifaceBlock.canAttachTo`.
pub fn can_attach_to(l: &impl super::survive::View, p: P, d: Dir) -> bool {
    holds_face(l.get(p.rel(d)), d)
}

/// Whether what grows on the face of a block in direction `d` can hold on to this block there.
pub fn holds_face(n: u16, d: Dir) -> bool {
    let o = d.opposite();
    facts().sturdy(n, o) || facts().collision_face_full(n, o)
}

/// Whether a vine's face on the block above stays (`VineBlock.getUpdatedState`, which looks at
/// the top of that block, not at the side the vine is on).
pub fn vine_top_stays(l: &impl super::survive::View, p: P) -> bool {
    let above = l.get(p.above());
    facts().sturdy(above, Dir::Up) || facts().collision_face_full(above, Dir::Up)
}

fn pale_carpet() -> u16 {
    static B: OnceLock<u16> = OnceLock::new();
    *B.get_or_init(|| block_index("pale_moss_carpet"))
}

/// `MossyCarpetBlock.getUpdatedState`.
pub fn carpet_updated(mut s: u16, l: &impl super::survive::View, p: P, mut create_sides: bool) -> u16 {
    let carpet = pale_carpet();
    let mut above: Option<u16> = None;
    let mut below: Option<u16> = None;
    let base = prop_bool(s, "bottom");
    create_sides |= base;
    for (d, name) in SIDES {
        let mut side = if d != Dir::Up && can_attach_to(l, p, d) {
            if create_sides { "low" } else { prop_value(s, name).unwrap_or("none") }
        } else {
            "none"
        };
        if side == "low" {
            let a = *above.get_or_insert_with(|| l.get(p.above()));
            if block_of(a) == carpet && prop_value(a, name) != Some("none") && !prop_bool(a, "bottom") {
                side = "tall";
            }
            if !base {
                let b = *below.get_or_insert_with(|| l.get(p.below()));
                if block_of(b) == carpet && prop_value(b, name) == Some("none") {
                    side = "none";
                }
            }
        }
        s = with_prop(s, name, side);
    }
    s
}

pub fn carpet_has_faces(s: u16) -> bool {
    prop_bool(s, "bottom") || SIDES.iter().any(|(_, n)| prop_value(s, n) != Some("none"))
}

/// `MossyCarpetBlock.createTopperWithSideChance`.
pub fn carpet_topper(l: &impl super::survive::View, p: P, mut chance: impl FnMut() -> bool) -> u16 {
    let carpet = pale_carpet();
    let up = p.above();
    let prev = l.get(up);
    let is_carpet = block_of(prev) == carpet;
    let air = blocks().s_air;
    if (!is_carpet || !prop_bool(prev, "bottom")) && (is_carpet || replaceable(prev)) {
        let no_base = with_prop(crate::data::blocks::registry().blocks[carpet as usize].default, "bottom", "false");
        let mut s = carpet_updated(no_base, l, up, true);
        for (_, name) in SIDES {
            if prop_value(s, name) != Some("none") && !chance() {
                s = with_prop(s, name, "none");
            }
        }
        if carpet_has_faces(s) && s != prev { s } else { air }
    } else {
        air
    }
}

/// `MossyCarpetBlock.placeAt`.
pub fn place_mossy_carpet(l: &mut Region, p: P, flags: u32) {
    let simple = crate::data::blocks::registry().blocks[pale_carpet() as usize].default;
    let adjusted = carpet_updated(simple, l, p, true);
    l.set(p, adjusted, flags);
    let mut rng = std::mem::replace(&mut l.random, Random::legacy(0));
    let top = carpet_topper(l, p, || rng.next_bool());
    l.random = rng;
    if !is_air(top) {
        l.set(p.above(), top, flags);
        let again = carpet_updated(adjusted, l, p, true);
        l.set(p, again, flags);
    }
}

// ---------------------------------------------------------------- features

struct NoOp;
impl Place for NoOp {
    fn place(&self, _: &Features, _: &mut Region, _: &mut Random, _: P) -> bool {
        true
    }
}

struct SimpleBlock {
    to_place: Arc<StateP>,
    schedule_tick: bool,
}

impl Place for SimpleBlock {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let Some(s) = self.to_place.get_optional(l, r, p) else { return false };
        if !can_survive(l, p, s) {
            return false;
        }
        if is_double_plant(s) {
            let above = l.get(p.above());
            if !is_air(above) && (facts().fluid(s) != facts().fluid(above) || !replaceable(above)) {
                return false;
            }
            place_double_plant(l, s, p, 2);
        } else if block_of(s) == pale_carpet() {
            place_mossy_carpet(l, p, 2);
        } else {
            l.set(p, s, 2);
        }
        if self.schedule_tick {
            let now = l.get(p);
            l.schedule_block_tick(p, now, 1);
        }
        true
    }
}

struct BlockColumn {
    layers: Vec<(IntP, Arc<StateP>)>,
    dir: Dir,
    allowed: BlockPred,
    prioritize_tip: bool,
}

impl Place for BlockColumn {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let mut heights: Vec<i32> = self.layers.iter().map(|(h, _)| h.sample(r)).collect();
        let total: i32 = heights.iter().sum();
        if total == 0 {
            return false;
        }
        let mut next = p.rel(self.dir);
        for y in 0..total {
            if !self.allowed.test(l, next) {
                // truncate
                let mut remove = total - y;
                let n = heights.len() as i32;
                let (step, start, end) = if self.prioritize_tip { (1, 0, n) } else { (-1, n - 1, -1) };
                let mut i = start;
                while i != end && remove > 0 {
                    let take = heights[i as usize].min(remove);
                    remove -= take;
                    heights[i as usize] -= take;
                    i += step;
                }
                break;
            }
            next = next.rel(self.dir);
        }
        let mut q = p;
        for (i, &count) in heights.iter().enumerate() {
            for _ in 0..count {
                let s = self.layers[i].1.get(l, r, q);
                l.set(q, s, 2);
                q = q.rel(self.dir);
            }
        }
        true
    }
}

struct RandomSelector {
    features: Vec<(Arc<Placed>, f32)>,
    default: Arc<Placed>,
}

impl Place for RandomSelector {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        for (feat, chance) in &self.features {
            if r.next_float() < *chance {
                return feat.place(f, l, r, p, false);
            }
        }
        self.default.place(f, l, r, p, false)
    }
}

struct Sequence(Vec<Arc<Placed>>);
impl Place for Sequence {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        for feat in &self.0 {
            if !feat.place(f, l, r, p, false) {
                return false;
            }
        }
        true
    }
}

struct Overlay(Vec<Arc<Placed>>);
impl Place for Overlay {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let mut any = false;
        for feat in &self.0 {
            any |= feat.place(f, l, r, p, false);
        }
        any
    }
}

struct WeightedSelector(Vec<(Arc<Placed>, i32)>);
impl Place for WeightedSelector {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        match pick_weighted(&self.0, r) {
            Some(feat) => feat.clone().place(f, l, r, p, false),
            None => false,
        }
    }
}

struct SimpleSelector(Vec<Arc<Placed>>);
impl Place for SimpleSelector {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let i = r.next_int_bound(self.0.len() as i32) as usize;
        self.0[i].place(f, l, r, p, false)
    }
}

struct BooleanSelector(Arc<Placed>, Arc<Placed>);
impl Place for BooleanSelector {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        if r.next_bool() { self.0.place(f, l, r, p, false) } else { self.1.place(f, l, r, p, false) }
    }
}

// ---------------------------------------------------------------- ores

struct Ore {
    targets: Vec<(RuleTest, u16)>,
    /// Which target it is hangs on nothing but the block that is there.
    by_state: bool,
    size: i32,
    discard: f32,
}

impl Ore {
    /// `AbstractOreFeature.checkAirExposure`.
    fn air_ok(&self, get: impl Fn(P) -> u16, r: &mut Random, p: P) -> bool {
        let skip = if self.discard <= 0.0 {
            true
        } else if self.discard >= 1.0 {
            false
        } else {
            r.next_float() >= self.discard
        };
        skip || !Dir::ALL.iter().any(|&d| is_air(get(p.rel(d))))
    }
}

/// `BulkSectionAccess.getBlockState`: the raw section contents, air outside the build range.
pub(super) fn raw(l: &Region, p: P) -> u16 {
    if l.is_outside_build_height(p.y) {
        return blocks().s_air;
    }
    let Some(ch) = l.near(p.x, p.z) else { return blocks().s_air };
    ch.blocks[ch.idx(l.col(p.x), p.y, l.col(p.z))]
}

impl Place for Ore {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let size = self.size;
        let angle = r.next_float() * std::f32::consts::PI;
        let spread = size as f32 / 8.0;
        let max_radius = ((size as f32 / 16.0 * 2.0 + 1.0) / 2.0).ceil() as i32;
        let (sin, cos) = ((angle as f64).sin(), (angle as f64).cos());
        let x0 = o.x as f64 + sin * spread as f64;
        let x1 = o.x as f64 - sin * spread as f64;
        let z0 = o.z as f64 + cos * spread as f64;
        let z1 = o.z as f64 - cos * spread as f64;
        let y0 = (o.y + r.next_int_bound(3) - 2) as f64;
        let y1 = (o.y + r.next_int_bound(3) - 2) as f64;
        let cs = spread.ceil() as i32;
        let x_start = o.x - cs - max_radius;
        let y_start = o.y - 2 - max_radius;
        let z_start = o.z - cs - max_radius;
        let size_xz = 2 * (cs + max_radius);
        // anyHeightMatches(OCEAN_FLOOR_WG, ..., yStart, MAX)
        // (For the many veins that are up in the sky.)
        if l.highest_floor([x_start, z_start], [x_start + size_xz - 1, z_start + size_xz - 1]).is_some_and(|y| y < y_start) {
            return false;
        }
        let mut any = false;
        'outer: for z in z_start..z_start + size_xz {
            for x in x_start..x_start + size_xz {
                if l.height_at(Hm::OceanFloorWg, x, z) >= y_start {
                    any = true;
                    break 'outer;
                }
            }
        }
        if !any {
            return false;
        }
        self.do_place(l, r, x0, x1, z0, z1, y0, y1, x_start, z_start, size_xz)
    }
}

impl Ore {
    #[allow(clippy::too_many_arguments)]
    fn do_place(&self, l: &mut Region, r: &mut Random, x0: f64, x1: f64, z0: f64, z1: f64, y0: f64, y1: f64, x_start: i32, z_start: i32, size_xz: i32) -> bool {
        let size = self.size as usize;
        let mut data = vec![0f64; size * 4];
        let mut max_r = 0f64;
        for i in 0..size {
            let step = i as f32 / self.size as f32;
            let xx = mth::lerp(step as f64, x0, x1);
            let yy = mth::lerp(step as f64, y0, y1);
            let zz = mth::lerp(step as f64, z0, z1);
            let ss = r.next_double() * self.size as f64 / 16.0;
            let rr = ((mth::sin((std::f32::consts::PI * step) as f64) + 1.0) as f64 * ss + 1.0) / 2.0;
            data[i * 4] = xx;
            data[i * 4 + 1] = yy;
            data[i * 4 + 2] = zz;
            data[i * 4 + 3] = rr;
            max_r = max_r.max(rr);
        }
        let step_dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2) + (z1 - z0).powi(2)).sqrt() / self.size as f64;
        for i in 0..size.saturating_sub(1) {
            if data[i * 4 + 3] > 0.0 {
                let radius = data[i * 4 + 3];
                for j in i + 1..size {
                    let other = data[j * 4 + 3];
                    if other > 0.0 {
                        let dist = (j - i) as f64 * step_dist;
                        let dr = radius - other;
                        if dr * dr > dist * dist {
                            if dr <= 0.0 {
                                data[i * 4 + 3] = -1.0;
                                break;
                            }
                            data[j * 4 + 3] = -1.0;
                        }
                        if dist > max_r {
                            break;
                        }
                    }
                }
            }
        }
        let (lo, hi) = (l.min_y, l.max_y());
        let gmx = x_start + size_xz - 1;
        let gmz = z_start + size_xz - 1;
        let n = (size_xz * size_xz) as usize;
        // From where to where it goes in each column.
        let mut spans = vec![(i32::MAX, i32::MIN); n];
        let (mut tminx, mut tmaxx, mut tminz, mut tmaxz) = (size_xz, -1, size_xz, -1);
        for i in 0..size {
            let rr = data[i * 4 + 3];
            if rr < 0.0 {
                continue;
            }
            let rsq = rr * rr;
            let (xx, yy, zz) = (data[i * 4], data[i * 4 + 1], data[i * 4 + 2]);
            let xmin = ((xx - rr).floor() as i32).max(x_start);
            let zmin = ((zz - rr).floor() as i32).max(z_start);
            let xmax = ((xx + rr).floor() as i32).clamp(xmin, gmx);
            let zmax = ((zz + rr).floor() as i32).clamp(zmin, gmz);
            tminx = tminx.min(xmin - x_start);
            tmaxx = tmaxx.max(xmax - x_start);
            tminz = tminz.min(zmin - z_start);
            tmaxz = tmaxz.max(zmax - z_start);
            for x in xmin..=xmax {
                let dx = x as f64 + 0.5 - xx;
                let rem_x = rsq - dx * dx;
                if rem_x <= 0.0 {
                    continue;
                }
                let row = (x - x_start) * size_xz - z_start;
                for z in zmin..=zmax {
                    let dz = z as f64 + 0.5 - zz;
                    let rem = rem_x - dz * dz;
                    if rem <= 0.0 {
                        continue;
                    }
                    let half = rem.sqrt();
                    let ylow = ((yy - 0.5 - half).below() + 1).max(lo);
                    let yhigh = ((yy - 0.5 + half).above() - 1).min(hi);
                    if ylow <= yhigh {
                        let idx = (row + z) as usize;
                        spans[idx] = (spans[idx].0.min(ylow), spans[idx].1.max(yhigh));
                    }
                }
            }
        }
        let mut placed = 0;
        // The block met last and what it becomes: most of a vein is in one kind of stone.
        let mut last: Option<(u16, Option<u16>)> = None;
        // Nothing hangs on chance or on what is beside a block: whole columns at once.
        if self.by_state && self.discard <= 0.0 {
            let mut becomes: Option<(u16, Option<(u16, i16)>)> = None;
            for gx in tminx..=tmaxx {
                for gz in tminz..=tmaxz {
                    let (ymin, ymax) = spans[(gx * size_xz + gz) as usize];
                    let (x, z) = (x_start + gx, z_start + gz);
                    let column = P::new(x, ymin, z);
                    if ymin > ymax || !l.can_write(column) || !l.shows(column) {
                        continue;
                    }
                    let (lx, lz, slot) = (l.col(x), l.col(z), l.slot(x, z));
                    placed += l.chunks[slot].replace_up(lx, lz, ymin, ymax, |s| match becomes {
                        Some((of, to)) if of == s => to,
                        _ => {
                            let to = self.targets.iter().find(|(t, _)| t.test(s, column, r)).map(|t| (t.1, is_air(s) as i16 - is_air(t.1) as i16));
                            becomes = Some((s, to));
                            to
                        }
                    });
                }
            }
            return placed > 0;
        }
        for gx in tminx..=tmaxx {
            let x = x_start + gx;
            let row = gx * size_xz;
            for gz in tminz..=tmaxz {
                let idx = (row + gz) as usize;
                let (ymin, ymax) = spans[idx];
                let z = z_start + gz;
                let column = P::new(x, ymin, z);
                if ymin > ymax || !l.can_write(column) || !l.shows(column) {
                    continue;
                }
                let (lx, lz) = (l.col(x), l.col(z));
                let slot = l.slot(x, z);
                for y in ymin..=ymax {
                    let q = P::new(x, y, z);
                    let ch = &*l.chunks[slot];
                    let s = ch.blocks[ch.idx(lx, y, lz)];
                    let target = match last {
                        Some((state, target)) if state == s => target,
                        _ => {
                            let target = self.targets.iter().find(|(t, _)| t.test(s, q, r)).map(|t| t.1);
                            if self.by_state {
                                last = Some((s, target));
                            }
                            target
                        }
                    };
                    let Some(state) = target else { continue };
                    if self.air_ok(|p| raw(l, p), r, q) {
                        l.chunks[slot].set_raw(lx, y, lz, state);
                        placed += 1;
                    }
                }
            }
        }
        placed > 0
    }
}

struct ScatteredOre(Ore);

impl Place for ScatteredOre {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let ore = &self.0;
        let tries = r.next_int_bound(ore.size + 1);
        for i in 0..tries {
            let max = i.min(7);
            let mut axis = |r: &mut Random| ((r.next_float() - r.next_float()) * max as f32).round() as i32;
            let (dx, dy, dz) = (axis(r), axis(r), axis(r));
            let q = o.offset(dx, dy, dz);
            let s = l.get(q);
            for (target, state) in &ore.targets {
                if target.test(s, q, r) {
                    if ore.air_ok(|p| l.get(p), r, q) {
                        l.set(q, *state, 2);
                    }
                    break;
                }
            }
        }
        true
    }
}

struct ReplaceBlock(Vec<(RuleTest, u16)>);
impl Place for ReplaceBlock {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, p: P) -> bool {
        let s = l.get(p);
        for (target, state) in &self.0 {
            if target.test(s, p, r) {
                l.set(p, *state, 2);
                break;
            }
        }
        true
    }
}

struct Pillar {
    block: Arc<StateP>,
    can_replace: BlockPred,
    dir: Dir,
    chance: f32,
    cap: Option<Arc<Placed>>,
}

impl Place for Pillar {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut p = o;
        while self.can_replace.test(l, p) && r.next_float() < self.chance && !l.is_outside_build_height(p.y) {
            let s = self.block.get(l, r, p);
            l.set(p, s, 2);
            p = p.rel(self.dir);
        }
        p = p.rel(self.dir.opposite());
        if let Some(cap) = &self.cap {
            cap.place(f, l, r, p, false);
        }
        true
    }
}

struct FillLayer {
    height: i32,
    state: u16,
}

/// `FillLayerFeature`: `state` across the chunk `height` blocks above the world's bottom,
/// where there is air (a superflat world's layers that do not block motion).
pub fn fill_layer(height: i32, state: u16) -> Arc<Feature> {
    Arc::new(FillLayer { height, state })
}

impl Place for FillLayer {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        for dx in 0..16 {
            for dz in 0..16 {
                let p = P::new(o.x + dx, l.min_y + self.height, o.z + dz);
                if l.is_air(p) {
                    l.set(p, self.state, 2);
                }
            }
        }
        true
    }
}

struct BlockBlob {
    state: u16,
    can_place_on: BlockPred,
}

impl Place for BlockBlob {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, mut o: P) -> bool {
        while o.y > l.min_y + 3 && !self.can_place_on.test(l, o.below()) {
            o = o.below();
        }
        if o.y <= l.min_y + 3 {
            return false;
        }
        for _ in 0..3 {
            let xr = r.next_int_bound(2);
            let yr = r.next_int_bound(2);
            let zr = r.next_int_bound(2);
            let tr = (xr + yr + zr) as f32 * 0.333 + 0.5;
            for q in between_closed(o.offset(-xr, -yr, -zr), o.offset(xr, yr, zr)) {
                if q.dist_sqr(o) <= (tr * tr) as f64 {
                    l.set(q, self.state, 3);
                }
            }
            o = o.offset(-1 + r.next_int_bound(2), -r.next_int_bound(2), -1 + r.next_int_bound(2));
        }
        true
    }
}

struct BlockPile(Arc<StateP>);

impl BlockPile {
    fn try_place(&self, l: &mut Region, q: P, r: &mut Random) {
        if !l.is_air(q) {
            return;
        }
        let below = q.below();
        let bs = l.get(below);
        let ok = if block_index("dirt_path") == block_of(bs) { r.next_bool() } else { facts().sturdy(bs, Dir::Up) };
        if ok {
            let s = self.0.get(l, r, q);
            l.set(q, s, 260);
        }
    }
}

impl Place for BlockPile {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if o.y < l.min_y + 5 {
            return false;
        }
        let xr = 2 + r.next_int_bound(2);
        let zr = 2 + r.next_int_bound(2);
        for q in between_closed(o.offset(-xr, 0, -zr), o.offset(xr, 1, zr)) {
            let xd = o.x - q.x;
            let zd = o.z - q.z;
            if ((xd * xd + zd * zd) as f32) <= r.next_float() * 10.0 - r.next_float() * 6.0 {
                self.try_place(l, q, r);
            } else if (r.next_float() as f64) < 0.031 {
                self.try_place(l, q, r);
            }
        }
        true
    }
}

struct Disk {
    state: Arc<StateP>,
    target: BlockPred,
    radius: IntP,
    half_height: i32,
}

impl Place for Disk {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut any = false;
        let top = o.y + self.half_height;
        let bottom = o.y - self.half_height - 1;
        let rad = self.radius.sample(r);
        for c in between_closed(o.offset(-rad, 0, -rad), o.offset(rad, 0, rad)) {
            let xd = c.x - o.x;
            let zd = c.z - o.z;
            if xd * xd + zd * zd > rad * rad {
                continue;
            }
            let mut placed_above = false;
            let mut y = top;
            while y > bottom {
                let p = c.at_y(y);
                if self.target.test(l, p) {
                    if let Some(s) = self.state.get_optional(l, r, p) {
                        l.set(p, s, 2);
                        if !placed_above {
                            l.mark_above_for_post(p);
                        }
                        any = true;
                        placed_above = true;
                    }
                } else {
                    placed_above = false;
                }
                y -= 1;
            }
        }
        any
    }
}

struct PatchySquare {
    block: Arc<StateP>,
    through: BlockPred,
    size: IntP,
    max_drop: i32,
}

impl Place for PatchySquare {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let size = self.size.sample(r);
        let bound = size * size + 1;
        for dx in -size..=size {
            for dz in -size..=size {
                let prob = dx.abs() * dz.abs();
                if r.next_int_bound(bound) < bound - prob {
                    let mut base = o.offset(dx, 0, dz);
                    let mut drop = self.max_drop;
                    while self.through.test(l, base.below()) {
                        base = base.below();
                        drop -= 1;
                        if drop <= 0 {
                            break;
                        }
                    }
                    if let Some(s) = self.block.get_optional(l, r, base) {
                        l.set(base, s, 2);
                    }
                }
            }
        }
        true
    }
}

struct NeighborSpread {
    block: Arc<StateP>,
    neighbors: BlockSet,
    can_replace: BlockPred,
    attempts: IntP,
    xz: IntP,
    y: IntP,
}

impl Place for NeighborSpread {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let s = self.block.get(l, r, o);
        l.set(o, s, 2);
        let attempts = self.attempts.sample(r);
        for _ in 0..attempts {
            let dx = self.xz.sample(r);
            let dy = self.y.sample(r);
            let dz = self.xz.sample(r);
            let q = o.offset(dx, dy, dz);
            if self.can_replace.test(l, q) {
                let mut n = 0;
                for d in Dir::ALL {
                    if self.neighbors.contains(l.get(q.rel(d))) {
                        n += 1;
                    }
                    if n > 1 {
                        break;
                    }
                }
                if n == 1 {
                    let s = self.block.get(l, r, q);
                    l.set(q, s, 2);
                }
            }
        }
        true
    }
}

/// `MossyCarpetBlock.updateShape` after the survival check.
pub fn mossy_carpet_update(s: u16, l: &Region, p: P) -> u16 {
    let st = carpet_updated(s, l, p, false);
    if carpet_has_faces(st) { st } else { blocks().s_air }
}

// ---------------------------------------------------------------- vines and springs

/// `VinesFeature`: one vine on the first face (up, then the sides) that can hold it.
struct Vines;

impl Place for Vines {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, p: P) -> bool {
        if !l.is_air(p) {
            return false;
        }
        for d in Dir::ALL {
            if d != Dir::Down && can_attach_to(l, p, d) {
                l.set2(p, with_prop(default_state("vine"), d.name(), "true"));
                return true;
            }
        }
        false
    }
}

/// `SpringFeature`: a fluid source in a wall, ticked at once.
struct Spring {
    state: u16,
    tick: u16,
    below: bool,
    rocks: i32,
    holes: i32,
    valid: BlockSet,
}

impl Place for Spring {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, p: P) -> bool {
        let valid = |q: P| self.valid.contains(l.get(q));
        if !valid(p.above()) || self.below && !valid(p.below()) {
            return false;
        }
        let cur = l.get(p);
        if !is_air(cur) && !self.valid.contains(cur) {
            return false;
        }
        let sides = [p.offset(-1, 0, 0), p.offset(1, 0, 0), p.offset(0, 0, -1), p.offset(0, 0, 1), p.below()];
        let rocks = sides.iter().filter(|q| valid(**q)).count() as i32;
        let holes = sides.iter().filter(|q| l.is_air(**q)).count() as i32;
        if rocks == self.rocks && holes == self.holes {
            l.set2(p, self.state);
            l.schedule_fluid_tick(p, self.tick, 0);
            return true;
        }
        false
    }
}
