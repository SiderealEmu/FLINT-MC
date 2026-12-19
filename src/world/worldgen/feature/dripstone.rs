//! Speleothems: pointed dripstone, icicles and sulfur spikes, alone, in clusters and as
//! large columns (`SpeleothemFeature`, `SpeleothemClusterFeature`, `LargeSpeleothemFeature`).

use super::super::mth;
use super::super::providers::{FloatP, IntP, between, between_inclusive, normal};
use super::super::rand::Random;
use super::cave::column_scan;
use super::level::*;
use super::predicate::*;
use super::{Feature, Features, Place};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    let common = || -> R<Common> {
        Ok(Common {
            base: block_of(parse_state(field(v, "base_block")?)?),
            pointed: v.get("pointed_block").map(|p| parse_state(p).map(block_of)).transpose()?.unwrap_or(0),
            replaceable: BlockSet::parse(field(v, "replaceable_blocks")?)?,
        })
    };
    Ok(Some(match t {
        "speleothem" => Arc::new(Speleothem {
            c: common()?,
            taller: float_or(v, "chance_of_taller_generation", 0.2),
            directional: float_or(v, "chance_of_directional_spread", 0.7),
            radius2: float_or(v, "chance_of_spread_radius2", 0.5),
            radius3: float_or(v, "chance_of_spread_radius3", 0.5),
        }),
        "speleothem_cluster" => {
            let opts = v.get("placement_options");
            let mode = opts.and_then(|o| o.get("placement_mode")).and_then(|m| m.as_str()).unwrap_or("floor_and_ceiling");
            Arc::new(Cluster {
                c: common()?,
                search: int(v, "floor_to_ceiling_search_range")?,
                height: IntP::parse(field(v, "height")?)?,
                radius: IntP::parse(field(v, "radius")?)?,
                max_diff: int(v, "max_stalagmite_stalactite_height_diff")?,
                deviation: int(v, "height_deviation")?,
                layer: IntP::parse(field(v, "speleothem_block_layer_thickness")?)?,
                density: FloatP::parse(field(v, "density")?)?,
                wetness: FloatP::parse(field(v, "wetness")?)?,
                chance_at_max: float(v, "chance_of_speleothem_at_max_distance_from_center")?,
                edge_dist: int(v, "max_distance_from_edge_affecting_chance_of_speleothem")?,
                center_dist: int(v, "max_distance_from_center_affecting_height_bias")?,
                floor: mode != "ceiling_only",
                ceiling: mode != "floor_only",
                both: mode == "floor_and_ceiling",
                attached: opts.and_then(|o| o.get("base_block_transformer")).and_then(|m| m.as_str()) == Some("set_attached"),
                water: opts.and_then(|o| o.get("allow_water_placement")).and_then(|m| m.as_bool()).unwrap_or(true),
            })
        }
        "large_speleothem" => Arc::new(Large {
            c: common()?,
            search: int_or(v, "floor_to_ceiling_search_range", 30),
            column_radius: IntP::parse(field(v, "column_radius")?)?,
            height_scale: FloatP::parse(field(v, "height_scale")?)?,
            ratio: float(v, "max_column_radius_to_cave_height_ratio")?,
            stalactite_blunt: FloatP::parse(field(v, "stalactite_bluntness")?)?,
            stalagmite_blunt: FloatP::parse(field(v, "stalagmite_bluntness")?)?,
            wind_speed: FloatP::parse(field(v, "wind_speed")?)?,
            min_radius_wind: int(v, "min_radius_for_wind")?,
            min_blunt_wind: float(v, "min_bluntness_for_wind")?,
        }),
        _ => return Ok(None),
    }))
}

/// Base block, pointed block and replaceable blocks (block indices).
struct Common {
    base: u16,
    pointed: u16,
    replaceable: BlockSet,
}

fn base_stone() -> &'static crate::data::items::Bits {
    static T: OnceLock<&'static crate::data::items::Bits> = OnceLock::new();
    T.get_or_init(|| tag("base_stone_overworld"))
}

/// `SpeleothemUtils.isEmptyOrWater`.
pub fn empty_or_water(s: u16) -> bool {
    is_air(s) || block_of(s) == blocks().water
}
fn empty_or_water_or_lava(s: u16) -> bool {
    is_air(s) || block_of(s) == blocks().water || block_of(s) == blocks().lava
}

fn default_of(block: u16) -> u16 {
    crate::data::blocks::registry().blocks[block as usize].default
}

impl Common {
    fn is_base(&self, s: u16) -> bool {
        block_of(s) == self.base || self.replaceable.contains(s)
    }
    fn is_base_or_lava(&self, s: u16) -> bool {
        self.is_base(s) || block_of(s) == blocks().lava
    }

    /// `placeBaseBlockIfPossible`.
    fn place_base(&self, l: &mut Region, p: P) -> bool {
        if self.replaceable.contains(l.get(p)) {
            l.set2(p, default_of(self.base));
            true
        } else {
            false
        }
    }

    fn pointed_state(&self, d: Dir, thickness: &str) -> u16 {
        with_prop(with_prop(default_of(self.pointed), "vertical_direction", d.name()), "thickness", thickness)
    }

    /// `growSpeleothem` with `buildBaseToTipColumn`.
    fn grow(&self, l: &mut Region, start: P, tip: Dir, height: i32, merged: bool, attached: bool) {
        if !self.is_base(l.get(start.rel(tip.opposite()))) {
            return;
        }
        let mut p = start;
        let mut remaining = height;
        while remaining > 0 {
            let column_base = remaining == height;
            let thickness = if remaining == 2 {
                "frustum"
            } else if remaining == 1 {
                if merged { "tip_merge" } else { "tip" }
            } else if column_base {
                "base"
            } else {
                "middle"
            };
            let mut s = self.pointed_state(tip, thickness);
            if column_base && attached {
                s = super::state::try_set(s, "attached", "true");
            }
            if block_of(s) == self.pointed && has_prop(s, "waterlogged") {
                s = with_prop(s, "waterlogged", if l.fluid(p).is_water() { "true" } else { "false" });
            }
            l.set2(p, s);
            p = p.rel(tip);
            remaining -= 1;
        }
    }
}

// ---------------------------------------------------------------- single speleothem

struct Speleothem {
    c: Common,
    taller: f32,
    directional: f32,
    radius2: f32,
    radius3: f32,
}

impl Place for Speleothem {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let above = self.c.is_base(l.get(o.above()));
        let below = self.c.is_base(l.get(o.below()));
        let tip = if above && below {
            if r.next_bool() { Dir::Down } else { Dir::Up }
        } else if above {
            Dir::Down
        } else if below {
            Dir::Up
        } else {
            return false;
        };
        let root = o.rel(tip.opposite());
        self.c.place_base(l, root);
        for d in Dir::HORIZONTAL {
            if !(r.next_float() > self.directional) {
                let p1 = root.rel(d);
                self.c.place_base(l, p1);
                if !(r.next_float() > self.radius2) {
                    let p2 = p1.rel(Dir::random(r));
                    self.c.place_base(l, p2);
                    if !(r.next_float() > self.radius3) {
                        let p3 = p2.rel(Dir::random(r));
                        self.c.place_base(l, p3);
                    }
                }
            }
        }
        let height = if r.next_float() < self.taller && empty_or_water(l.get(o.rel(tip))) { 2 } else { 1 };
        self.c.grow(l, o, tip, height, false, false);
        true
    }
}

// ---------------------------------------------------------------- clusters

struct Cluster {
    c: Common,
    search: i32,
    height: IntP,
    radius: IntP,
    max_diff: i32,
    deviation: i32,
    layer: IntP,
    density: FloatP,
    wetness: FloatP,
    chance_at_max: f32,
    edge_dist: i32,
    center_dist: i32,
    floor: bool,
    ceiling: bool,
    /// FLOOR_AND_CEILING
    both: bool,
    attached: bool,
    water: bool,
}

/// `Column` reduced to its floor and ceiling.
#[derive(Clone, Copy)]
struct Col {
    floor: Option<i32>,
    ceiling: Option<i32>,
}

impl Col {
    fn height(&self) -> Option<i32> {
        match (self.floor, self.ceiling) {
            (Some(f), Some(c)) => Some(c - f - 1),
            _ => None,
        }
    }
}

impl Cluster {
    fn can_place(&self, s: u16) -> bool {
        if self.water { empty_or_water(s) } else { is_air(s) }
    }

    fn available(&self, l: &Region, base: P, d: Dir, desired: i32) -> i32 {
        let mut p = base;
        let mut n = 0;
        while n < desired && self.can_place(l.get(p)) {
            n += 1;
            p = p.rel(d);
        }
        n
    }

    fn max_height(&self, scanned: Col, cluster_height: i32) -> i32 {
        match scanned.height() {
            Some(h) if !self.both => cluster_height.min(h),
            _ => cluster_height,
        }
    }

    fn spel_height(&self, r: &mut Random, dx: i32, dz: i32, density: f32, max: i32) -> i32 {
        if r.next_float() > density {
            return 0;
        }
        let dist = dx.abs() + dz.abs();
        let mean = mth::clamped_map(dist as f64, 0.0, self.center_dist as f64, max as f64 / 2.0, 0.0) as f32;
        normal(r, mean, self.deviation as f32).clamp(0.0, max as f32) as i32
    }

    fn can_place_pool(&self, l: &Region, p: P) -> bool {
        let s = l.get(p);
        let k = block_of(s);
        if k == blocks().water || k == self.c.base || k == self.c.pointed {
            return false;
        }
        if l.fluid(p.above()).is_water() {
            return false;
        }
        let adjacent = |q: P| in_tag(l.get(q), base_stone()) || l.fluid(q).is_water();
        Dir::HORIZONTAL.iter().all(|&d| adjacent(p.rel(d))) && adjacent(p.below())
    }

    fn replace_with_base(&self, l: &mut Region, first: P, count: i32, d: Dir) {
        let mut p = first;
        for _ in 0..count {
            if !self.c.place_base(l, p) {
                return;
            }
            p = p.rel(d);
        }
    }

    fn chance(&self, xr: i32, zr: i32, dx: i32, dz: i32) -> f64 {
        let edge = (xr - dx.abs()).min(zr - dz.abs());
        // Mth.clampedMap (floats)
        let t = (edge as f32 - 0.0) / (self.edge_dist as f32 - 0.0);
        let v = if t < 0.0 {
            self.chance_at_max
        } else if t > 1.0 {
            1.0
        } else {
            self.chance_at_max + t * (1.0 - self.chance_at_max)
        };
        v as f64
    }

    #[allow(clippy::too_many_arguments)]
    fn column(&self, l: &mut Region, r: &mut Random, p: P, dx: i32, dz: i32, wetness: f32, chance: f64, cluster_height: i32, density: f32) {
        let Some((floor, ceiling)) = column_scan(l, p, self.search, |s| self.can_place(s), |s| !empty_or_water(s)) else { return };
        let scanned = Col { floor, ceiling };
        let placement = Col { floor: if self.floor { floor } else { None }, ceiling: if self.ceiling { ceiling } else { None } };
        let ceiling = placement.ceiling;
        let base_floor = placement.floor;
        if ceiling.is_none() && base_floor.is_none() {
            return;
        }
        let want_pool = r.next_float() < wetness;
        let column = match base_floor {
            Some(f) if want_pool && self.can_place_pool(l, p.at_y(f)) => {
                l.set2(p.at_y(f), blocks().s_water);
                Col { floor: Some(f - 1), ceiling }
            }
            _ => placement,
        };
        let floor = column.floor;
        let want_stalactite = r.next_double() < chance;
        let stalactite = match ceiling {
            Some(c) if want_stalactite && !l.is(p.at_y(c), blocks().lava) => {
                let thick = self.layer.sample(r);
                self.replace_with_base(l, p.at_y(c), thick, Dir::Up);
                let mut max = self.max_height(scanned, cluster_height);
                if self.both {
                    if let Some(f) = floor {
                        max = cluster_height.min(c - f);
                    }
                }
                self.spel_height(r, dx, dz, density, max)
            }
            _ => 0,
        };
        let want_stalagmite = r.next_double() < chance;
        let stalagmite = match floor {
            Some(f) if want_stalagmite && !l.is(p.at_y(f), blocks().lava) => {
                let thick = self.layer.sample(r);
                self.replace_with_base(l, p.at_y(f), thick, Dir::Down);
                if ceiling.is_some() {
                    (stalactite + between_inclusive(r, -self.max_diff, self.max_diff)).max(0)
                } else {
                    let max = self.max_height(scanned, cluster_height);
                    self.spel_height(r, dx, dz, density, max)
                }
            }
            _ => 0,
        };
        let (mut act_tite, mut act_mite) = match (ceiling, floor) {
            (Some(c), Some(f)) if c - stalactite <= f + stalagmite => {
                let lowest_bottom = (c - stalactite).max(f + 1);
                let highest_top = (f + stalagmite).min(c - 1);
                let bottom = between_inclusive(r, lowest_bottom, highest_top + 1);
                (c - bottom, bottom - 1 - f)
            }
            _ => (stalactite, stalagmite),
        };
        if let Some(c) = ceiling {
            act_tite = self.available(l, p.at_y(c - 1), Dir::Down, act_tite);
        }
        if let Some(f) = floor {
            act_mite = self.available(l, p.at_y(f + 1), Dir::Up, act_mite);
        }
        let merge = r.next_bool() && act_tite > 0 && act_mite > 0 && column.height().is_some_and(|h| act_tite + act_mite == h);
        if let Some(c) = ceiling {
            self.c.grow(l, p.at_y(c - 1), Dir::Down, act_tite, merge, self.attached);
        }
        if let Some(f) = floor {
            self.c.grow(l, p.at_y(f + 1), Dir::Up, act_mite, merge, self.attached);
        }
    }
}

impl Place for Cluster {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !empty_or_water(l.get(o)) {
            return false;
        }
        let height = self.height.sample(r);
        let wetness = self.wetness.sample(r);
        let density = self.density.sample(r);
        let xr = self.radius.sample(r);
        let zr = self.radius.sample(r);
        for dx in -xr..=xr {
            for dz in -zr..=zr {
                let chance = self.chance(xr, zr, dx, dz);
                self.column(l, r, o.offset(dx, 0, dz), dx, dz, wetness, chance, height, density);
            }
        }
        true
    }
}

// ---------------------------------------------------------------- large speleothems

struct Large {
    c: Common,
    search: i32,
    column_radius: IntP,
    height_scale: FloatP,
    ratio: f32,
    stalactite_blunt: FloatP,
    stalagmite_blunt: FloatP,
    wind_speed: FloatP,
    min_radius_wind: i32,
    min_blunt_wind: f32,
}

/// `SpeleothemUtils.getSpeleothemHeight`.
fn spel_height(mut dist: f64, radius: f64, scale: f64, bluntness: f64) -> f64 {
    if dist < bluntness {
        dist = bluntness;
    }
    let r = dist / radius * 0.384;
    let p1 = 0.75 * r.powf(1.3333333333333333);
    let p2 = r.powf(0.6666666666666666);
    let p3 = 0.3333333333333333 * r.ln();
    let h = (scale * (p1 - p2 - p3)).max(0.0);
    h / 0.384 * radius
}

struct Wind {
    origin_y: i32,
    speed: Option<(f64, f64)>,
    max: i32,
}

impl Wind {
    fn offset(&self, p: P) -> P {
        let Some((sx, sz)) = self.speed else { return p };
        let dy = (self.origin_y - p.y) as f64;
        let dx = mth::floor(sx * dy).clamp(-self.max, self.max);
        let dz = mth::floor(sz * dy).clamp(-self.max, self.max);
        p.offset(dx, 0, dz)
    }
}

struct LargeSpel {
    root: P,
    up: bool,
    radius: i32,
    bluntness: f64,
    scale: f64,
}

impl LargeSpel {
    fn height_at(&self, check: f32) -> i32 {
        spel_height(check as f64, self.radius as f64, self.scale, self.bluntness) as i32
    }

    /// `isCircleMostlyEmbeddedInStone`.
    fn embedded(l: &Region, center: P, radius: i32) -> bool {
        if empty_or_water_or_lava(l.get(center)) {
            return false;
        }
        let inc = 6.0f32 / radius as f32;
        let mut angle = 0f32;
        while angle < std::f64::consts::TAU as f32 {
            let dx = (mth::cos(angle as f64) * radius as f32) as i32;
            let dz = (mth::sin(angle as f64) * radius as f32) as i32;
            if empty_or_water_or_lava(l.get(center.offset(dx, 0, dz))) {
                return false;
            }
            angle += inc;
        }
        true
    }

    fn settle(&mut self, l: &Region, wind: &Wind) -> bool {
        while self.radius > 1 {
            let mut p = self.root;
            let tries = 10.min(self.height_at(0.0));
            for _ in 0..tries {
                if l.is(p, blocks().lava) {
                    return false;
                }
                if Self::embedded(l, wind.offset(p), self.radius) {
                    self.root = p;
                    return true;
                }
                p = p.rel(if self.up { Dir::Down } else { Dir::Up });
            }
            self.radius /= 2;
        }
        false
    }

    fn place(&self, l: &mut Region, r: &mut Random, wind: &Wind, base: u16) {
        for dx in -self.radius..=self.radius {
            for dz in -self.radius..=self.radius {
                let cur = ((dx * dx + dz * dz) as f32).sqrt();
                if cur > self.radius as f32 {
                    continue;
                }
                let mut h = self.height_at(cur);
                if h <= 0 {
                    continue;
                }
                if (r.next_float() as f64) < 0.2 {
                    h = (h as f32 * between(r, 0.8, 1.0)) as i32;
                }
                let mut p = self.root.offset(dx, 0, dz);
                let mut out = false;
                let max_y = if self.up { l.height_at(Hm::WorldSurfaceWg, p.x, p.z) } else { i32::MAX };
                let mut i = 0;
                while i < h && p.y < max_y {
                    let q = wind.offset(p);
                    if empty_or_water_or_lava(l.get(q)) {
                        out = true;
                        l.set2(q, base);
                    } else if out && in_tag(l.get(q), base_stone()) {
                        break;
                    }
                    p = p.rel(if self.up { Dir::Up } else { Dir::Down });
                    i += 1;
                }
            }
        }
    }

    fn suits_wind(&self, min_radius: i32, min_blunt: f32) -> bool {
        self.radius >= min_radius && self.bluntness >= min_blunt as f64
    }
}

impl Place for Large {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !empty_or_water(l.get(o)) {
            return false;
        }
        let Some((Some(floor), Some(ceiling))) = column_scan(l, o, self.search, empty_or_water, |s| self.c.is_base_or_lava(s)) else { return false };
        let height = ceiling - floor - 1;
        if height < 4 {
            return false;
        }
        let by_height = (height as f32 * self.ratio) as i32;
        let (lo, hi) = (self.column_radius.min_inclusive(), self.column_radius.max_inclusive());
        let max_radius = by_height.clamp(lo, hi);
        let radius = between_inclusive(r, lo, max_radius);
        let b1 = self.stalactite_blunt.sample(r) as f64;
        let s1 = self.height_scale.sample(r) as f64;
        let mut tite = LargeSpel { root: o.at_y(ceiling - 1), up: false, radius, bluntness: b1, scale: s1 };
        let b2 = self.stalagmite_blunt.sample(r) as f64;
        let s2 = self.height_scale.sample(r) as f64;
        let mut mite = LargeSpel { root: o.at_y(floor + 1), up: true, radius, bluntness: b2, scale: s2 };
        let wind = if tite.suits_wind(self.min_radius_wind, self.min_blunt_wind) && mite.suits_wind(self.min_radius_wind, self.min_blunt_wind) {
            let speed = self.wind_speed.sample(r);
            let dir = between(r, 0.0, std::f32::consts::PI);
            Wind { origin_y: o.y, speed: Some(((mth::cos(dir as f64) * speed) as f64, (mth::sin(dir as f64) * speed) as f64)), max: 16 - radius }
        } else {
            Wind { origin_y: 0, speed: None, max: 0 }
        };
        let tite_ok = tite.settle(l, &wind);
        let mite_ok = mite.settle(l, &wind);
        let base = default_of(self.c.base);
        if tite_ok {
            tite.place(l, r, &wind, base);
        }
        if mite_ok {
            mite.place(l, r, &wind, base);
        }
        true
    }
}
