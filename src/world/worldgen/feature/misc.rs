//! Surface and cave features with their own shapes: snow and ice, ice spikes, icebergs,
//! huge mushrooms, lakes, dungeons, bamboo, coral and crevasses.

use super::super::biome;
use super::super::mth;
use super::super::providers::IntP;
use super::super::rand::Random;
use super::level::*;
use super::placement::Placed;
use super::predicate::*;
use super::state::{StateP, provider, try_set};
use super::survive::can_survive;
use super::{Feature, Features, Place, placed};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "freeze_top_layer" => Arc::new(FreezeTopLayer),
        "spike" => Arc::new(Spike {
            state: parse_state(field(v, "state")?)?,
            can_place_on: BlockPred::parse(field(v, "can_place_on")?)?,
            can_replace: BlockPred::parse(field(v, "can_replace")?)?,
        }),
        "blue_ice" => Arc::new(BlueIce),
        "iceberg" => Arc::new(Iceberg { state: parse_state(field(v, "state")?)? }),
        "huge_brown_mushroom" | "huge_red_mushroom" => Arc::new(HugeMushroom {
            red: t == "huge_red_mushroom",
            cap: provider(field(v, "cap_provider")?)?,
            stem: provider(field(v, "stem_provider")?)?,
            radius: int_or(v, "foliage_radius", 2),
            can_place_on: BlockPred::parse(field(v, "can_place_on")?)?,
        }),
        "lake" => Arc::new(Lake {
            fluid: provider(field(v, "fluid")?)?,
            barrier: provider(field(v, "barrier")?)?,
            can_place: BlockPred::parse(field(v, "can_place_feature")?)?,
            can_replace_fluid: BlockPred::parse(field(v, "can_replace_with_air_or_fluid")?)?,
            can_replace_barrier: BlockPred::parse(field(v, "can_replace_with_barrier")?)?,
        }),
        "monster_room" => Arc::new(MonsterRoom),
        "bamboo" => Arc::new(Bamboo { probability: float(v, "probability")? }),
        "coral_claw" => Arc::new(CoralClaw(placed(field(v, "feature")?)?)),
        "coral_tree" => Arc::new(CoralTree(placed(field(v, "feature")?)?)),
        "crevasse" => Arc::new(Crevasse {
            max_width: int(v, "max_width")?,
            max_length: int(v, "max_length")?,
            min_footprint: int(v, "min_footprint")?,
            cursor_range: int(v, "cursor_surface_search_range")?,
            column_range: int(v, "column_surface_search_range")?,
            twistiness: float(v, "twistiness")?,
            tapering: float(v, "tapering")?,
            turn_factor: float(v, "turn_factor")?,
            carve_depth: IntP::parse(field(v, "carve_depth")?)?,
            fill_depth: IntP::parse(field(v, "fill_depth")?)?,
            surface: provider(field(v, "surface_block")?)?,
            fill: provider(field(v, "fill_block")?)?,
            carvable: BlockPred::parse(field(v, "carvable_blocks")?)?,
            barrier: BlockPred::parse(field(v, "acceptable_barrier")?)?,
        }),
        _ => return Ok(None),
    }))
}

struct B {
    ice: u16,
    packed_ice: u16,
    blue_ice: u16,
    snow: u16,
    snow_block: u16,
    chest: u16,
    spawner: u16,
    s_ice: u16,
    s_snow: u16,
    s_snow_block: u16,
    s_blue_ice: u16,
    s_cobble: u16,
    s_mossy: u16,
    s_podzol: u16,
    s_bamboo: u16,
    features_cannot_replace: &'static Bits,
    replaceable_by_mushrooms: &'static Bits,
    supports_bamboo: &'static Bits,
    beneath_bamboo: &'static Bits,
    base_stone: &'static Bits,
}

use crate::data::reloaded::Reloaded;
use crate::data::items::Bits;

fn b() -> &'static B {
    static X: Reloaded<B> = Reloaded::new();
    X.get_or_init(|| B {
        ice: block_index("ice"),
        packed_ice: block_index("packed_ice"),
        blue_ice: block_index("blue_ice"),
        snow: block_index("snow"),
        snow_block: block_index("snow_block"),
        chest: block_index("chest"),
        spawner: block_index("spawner"),
        s_ice: default_state("ice"),
        s_snow: default_state("snow"),
        s_snow_block: default_state("snow_block"),
        s_blue_ice: default_state("blue_ice"),
        s_cobble: default_state("cobblestone"),
        s_mossy: default_state("mossy_cobblestone"),
        s_podzol: default_state("podzol"),
        s_bamboo: default_state("bamboo"),
        features_cannot_replace: tag("features_cannot_replace"),
        replaceable_by_mushrooms: tag("replaceable_by_mushrooms"),
        supports_bamboo: tag("supports_bamboo"),
        beneath_bamboo: tag("beneath_bamboo_podzol_replaceable"),
        base_stone: tag("base_stone_overworld"),
    })
}

// ---------------------------------------------------------------- snow and ice

/// `Biome.shouldFreeze(level, pos, false)`. Block light is 0 before the light step.
pub fn should_freeze(l: &Region, bi: biome::BiomeId, p: P) -> bool {
    if biome::temperature(bi, p.x, p.y, p.z, l.sea_level) >= 0.15 {
        return false;
    }
    if l.is_outside_build_height(p.y) {
        return false;
    }
    let s = l.get(p);
    block_of(s) == blocks().water && facts().fluid(s).is_source_of(FLUID_WATER)
}

/// `Biome.shouldSnow`.
pub fn should_snow(l: &Region, bi: biome::BiomeId, p: P) -> bool {
    if !biome::data()[bi as usize].precipitation || biome::temperature(bi, p.x, p.y, p.z, l.sea_level) >= 0.15 {
        return false;
    }
    if l.is_outside_build_height(p.y) {
        return false;
    }
    let s = l.get(p);
    (is_air(s) || block_of(s) == b().snow) && can_survive(l, p, b().s_snow)
}

struct FreezeTopLayer;

impl Place for FreezeTopLayer {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        for dx in 0..16 {
            for dz in 0..16 {
                let (x, z) = (o.x + dx, o.z + dz);
                let y = l.height_at(Hm::MotionBlocking, x, z);
                let top = P::new(x, y, z);
                let below = top.below();
                let bi = l.biome(top);
                if should_freeze(l, bi, below) {
                    l.set2(below, b().s_ice);
                }
                if should_snow(l, bi, top) {
                    l.set2(top, b().s_snow);
                    let bs = l.get(below);
                    if has_prop(bs, "snowy") {
                        l.set2(below, with_prop(bs, "snowy", "true"));
                    }
                }
            }
        }
        true
    }
}

/// `Mth.ceil` (floats).
#[inline]
fn ceil_f(v: f32) -> i32 {
    let i = v as i32;
    if v > i as f32 { i + 1 } else { i }
}

struct Spike {
    state: u16,
    can_place_on: BlockPred,
    can_replace: BlockPred,
}

impl Place for Spike {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, mut o: P) -> bool {
        while l.is_air(o) && o.y > l.min_y + 2 {
            o = o.below();
        }
        if !self.can_place_on.test(l, o) {
            return false;
        }
        o = o.above_n(r.next_int_bound(4));
        let height = r.next_int_bound(4) + 7;
        let width = height / 4 + r.next_int_bound(2);
        if width > 1 && r.next_int_bound(60) == 0 {
            o = o.above_n(10 + r.next_int_bound(30));
        }
        for yo in 0..height {
            let scale = (1.0 - yo as f32 / height as f32) * width as f32;
            let nw = ceil_f(scale);
            for xo in -nw..=nw {
                let dx = xo.abs() as f32 - 0.25;
                for zo in -nw..=nw {
                    let dz = zo.abs() as f32 - 0.25;
                    let inside = xo == 0 && zo == 0 || !(dx * dx + dz * dz > scale * scale);
                    if inside && (xo != -nw && xo != nw && zo != -nw && zo != nw || !(r.next_float() > 0.75)) {
                        let q = o.offset(xo, yo, zo);
                        if l.is_air(q) || self.can_replace.test(l, q) {
                            l.set3(q, self.state);
                        }
                        if yo != 0 && nw > 1 {
                            let q = o.offset(xo, -yo, zo);
                            if l.is_air(q) || self.can_replace.test(l, q) {
                                l.set3(q, self.state);
                            }
                        }
                    }
                }
            }
        }
        let pillar = (width - 1).clamp(0, 1);
        for xo in -pillar..=pillar {
            for zo in -pillar..=pillar {
                let mut c = o.offset(xo, -1, zo);
                let mut run = 50;
                if xo.abs() == 1 && zo.abs() == 1 {
                    run = r.next_int_bound(5);
                }
                while c.y > 50 {
                    let s = l.get(c);
                    if !is_air(s) && !self.can_replace.test(l, c) && s != self.state {
                        break;
                    }
                    l.set3(c, self.state);
                    c = c.below();
                    run -= 1;
                    if run <= 0 {
                        c = c.below_n(r.next_int_bound(5) + 1);
                        run = r.next_int_bound(5);
                    }
                }
            }
        }
        true
    }
}

struct BlueIce;

impl Place for BlueIce {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if o.y > l.sea_level - 1 {
            return false;
        }
        let water = blocks().water;
        if !l.is(o, water) && !l.is(o.below(), water) {
            return false;
        }
        if !Dir::ALL.iter().any(|&d| d != Dir::Down && l.is(o.rel(d), b().packed_ice)) {
            return false;
        }
        l.set2(o, b().s_blue_ice);
        for _ in 0..200 {
            let yo = r.next_int_bound(5) - r.next_int_bound(6);
            let mut xz = 3;
            if yo < 2 {
                xz += yo / 2;
            }
            if xz >= 1 {
                let ox = r.next_int_bound(xz) - r.next_int_bound(xz);
                let oz = r.next_int_bound(xz) - r.next_int_bound(xz);
                let q = o.offset(ox, yo, oz);
                let s = l.get(q);
                let k = block_of(s);
                if is_air(s) || k == water || k == b().packed_ice || k == b().ice {
                    if Dir::ALL.iter().any(|&d| l.is(q.rel(d), b().blue_ice)) {
                        l.set2(q, b().s_blue_ice);
                    }
                }
            }
        }
        true
    }
}

// ---------------------------------------------------------------- icebergs

struct Iceberg {
    state: u16,
}

fn iceberg_state(s: u16) -> bool {
    let k = block_of(s);
    k == b().packed_ice || k == b().snow_block || k == b().blue_ice
}

fn ellipse_dist(xo: i32, zo: i32, ox: i32, oz: i32, a: i32, c: i32, angle: f64) -> f64 {
    let dx = (xo - ox) as f64;
    let dz = (zo - oz) as f64;
    let u = (dx * angle.cos() - dz * angle.sin()) / a as f64;
    let v = (dx * angle.sin() + dz * angle.cos()) / c as f64;
    u * u + v * v - 1.0
}

fn circle_dist(xo: i32, zo: i32, radius: i32, r: &mut Random) -> f64 {
    let off = 10.0f32 * r.next_float().clamp(0.2, 0.8) / radius as f32;
    let (x, z, rr) = (xo as f64, zo as f64, radius as f64);
    off as f64 + x * x + z * z - rr * rr
}

fn radius_round(r: &mut Random, yo: i32, height: i32, width: i32) -> i32 {
    let k = 3.5f32 - r.next_float();
    let mut scale = (1.0 - (yo * yo) as f32 / (height as f32 * k)) * width as f32;
    if height > 15 + r.next_int_bound(5) {
        let t = if yo < 3 + r.next_int_bound(6) { yo / 2 } else { yo };
        scale = (1.0 - t as f32 / (height as f32 * k * 0.4)) * width as f32;
    }
    ceil_f(scale / 2.0)
}

fn radius_ellipse(yo: i32, height: i32, width: i32) -> i32 {
    let scale = (1.0 - (yo * yo) as f32 / (height as f32 * 1.0)) * width as f32;
    ceil_f(scale / 2.0)
}

fn radius_steep(r: &mut Random, yo: i32, height: i32, width: i32) -> i32 {
    let k = 1.0 + r.next_float() / 2.0;
    let scale = (1.0 - yo as f32 / (height as f32 * k)) * width as f32;
    ceil_f(scale / 2.0)
}

struct Berg {
    ellipse: bool,
    ellipse_a: i32,
    ellipse_c: i32,
    angle: f64,
    snow_on_top: bool,
    main: u16,
}

impl Berg {
    #[allow(clippy::too_many_arguments)]
    fn block(&self, l: &mut Region, r: &mut Random, o: P, height: i32, xo: i32, yo: i32, zo: i32, radius: i32, a: i32) {
        let d = if self.ellipse {
            let mut c = self.ellipse_c;
            if yo > 0 && height - yo <= 3 {
                c -= 4 - (height - yo);
            }
            ellipse_dist(xo, zo, 0, 0, a, c, self.angle)
        } else {
            circle_dist(xo, zo, radius, r)
        };
        if d < 0.0 {
            let p = o.offset(xo, yo, zo);
            let cmp = if self.ellipse { -0.5 } else { (-6 - r.next_int_bound(3)) as f64 };
            if d > cmp && r.next_double() > 0.9 {
                return;
            }
            self.set(l, r, p, height - yo, height);
        }
    }

    fn set(&self, l: &mut Region, r: &mut Random, p: P, h_diff: i32, height: i32) {
        let s = l.get(p);
        let k = block_of(s);
        let water = k == blocks().water;
        if is_air(s) || k == b().snow_block || k == b().ice || water {
            let randomness = !self.ellipse || r.next_double() > 0.05;
            let divisor = if self.ellipse { 3 } else { 2 };
            if self.snow_on_top && !water && (h_diff as f64) <= (r.next_int_bound((height / divisor).max(1)) as f64) + height as f64 * 0.6 && randomness {
                l.set3(p, b().s_snow_block);
            } else {
                l.set3(p, self.main);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn carve(&self, l: &mut Region, radius: i32, yo: i32, o: P, under: bool, angle: f64, local: P) {
        let a = radius + 1 + self.ellipse_a / 3;
        let c = (radius - 3).min(3) + self.ellipse_c / 2 - 1;
        for xo in -a..a {
            for zo in -a..a {
                if ellipse_dist(xo, zo, local.x, local.z, a, c, angle) < 0.0 {
                    let p = o.offset(xo, yo, zo);
                    let s = l.get(p);
                    if iceberg_state(s) || block_of(s) == b().snow_block {
                        if under {
                            l.set3(p, blocks().s_water);
                        } else {
                            l.set3(p, blocks().s_air);
                            if l.is(p.above(), b().snow) {
                                l.set3(p.above(), blocks().s_air);
                            }
                        }
                    }
                }
            }
        }
    }

    fn cut_out(&self, l: &mut Region, r: &mut Random, width: i32, height: i32, o: P) {
        let sx = if r.next_bool() { -1 } else { 1 };
        let sz = if r.next_bool() { -1 } else { 1 };
        let mut xoff = r.next_int_bound((width / 2 - 2).max(1));
        if r.next_bool() {
            xoff = width / 2 + 1 - r.next_int_bound((width - width / 2 - 1).max(1));
        }
        let mut zoff = r.next_int_bound((width / 2 - 2).max(1));
        if r.next_bool() {
            zoff = width / 2 + 1 - r.next_int_bound((width - width / 2 - 1).max(1));
        }
        if self.ellipse {
            xoff = r.next_int_bound((self.ellipse_a - 5).max(1));
            zoff = xoff;
        }
        let local = P::new(sx * xoff, 0, sz * zoff);
        let angle = if self.ellipse { self.angle + std::f64::consts::FRAC_PI_2 } else { r.next_double() * 2.0 * std::f64::consts::PI };
        for yo in 0..height - 3 {
            let radius = radius_round(r, yo, height, width);
            self.carve(l, radius, yo, o, false, angle, local);
        }
        let mut yo = -1;
        while yo > -height + r.next_int_bound(5) {
            let radius = radius_steep(r, -yo, height, width);
            self.carve(l, radius, yo, o, true, angle, local);
            yo -= 1;
        }
    }

    fn smooth(&self, l: &mut Region, o: P, width: i32, height: i32) {
        let a = if self.ellipse { self.ellipse_a } else { width / 2 };
        for x in -a..=a {
            for z in -a..=a {
                for yo in 0..=height {
                    let p = o.offset(x, yo, z);
                    let s = l.get(p);
                    if iceberg_state(s) || block_of(s) == b().snow {
                        if l.is_air(p.below()) {
                            l.set3(p, blocks().s_air);
                            l.set3(p.above(), blocks().s_air);
                        } else if iceberg_state(s) {
                            let sides = [p.rel(Dir::West), p.rel(Dir::East), p.rel(Dir::North), p.rel(Dir::South)];
                            let open = sides.iter().filter(|&&q| !iceberg_state(l.get(q))).count();
                            if open >= 3 {
                                l.set3(p, blocks().s_air);
                            }
                        }
                    }
                }
            }
        }
    }
}

impl Place for Iceberg {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let o = P::new(o.x, l.sea_level, o.z);
        let snow_on_top = r.next_double() > 0.7;
        let angle = r.next_double() * 2.0 * std::f64::consts::PI;
        let ellipse_a = 11 - r.next_int_bound(5);
        let ellipse_c = 3 + r.next_int_bound(3);
        let ellipse = r.next_double() > 0.7;
        let mut over = if ellipse { r.next_int_bound(6) + 6 } else { r.next_int_bound(15) + 3 };
        if !ellipse && r.next_double() > 0.9 {
            over += r.next_int_bound(19) + 7;
        }
        let under = (over + r.next_int_bound(11)).min(18);
        let width = (over + r.next_int_bound(7) - r.next_int_bound(5)).min(11);
        let a = if ellipse { ellipse_a } else { 11 };
        let berg = Berg { ellipse, ellipse_a, ellipse_c, angle, snow_on_top, main: self.state };
        for xo in -a..a {
            for zo in -a..a {
                for yo in 0..over {
                    let radius = if ellipse { radius_ellipse(yo, over, width) } else { radius_round(r, yo, over, width) };
                    if ellipse || xo < radius {
                        berg.block(l, r, o, over, xo, yo, zo, radius, a);
                    }
                }
            }
        }
        berg.smooth(l, o, width, over);
        for xo in -a..a {
            for zo in -a..a {
                let mut yo = -1;
                while yo > -under {
                    let na = if ellipse { ceil_f(a as f32 * (1.0 - (yo * yo) as f32 / (under as f32 * 8.0))) } else { a };
                    let radius = radius_steep(r, -yo, under, width);
                    if xo < radius {
                        berg.block(l, r, o, under, xo, yo, zo, radius, na);
                    }
                    yo -= 1;
                }
            }
        }
        let cut = if ellipse { r.next_double() > 0.1 } else { r.next_double() > 0.7 };
        if cut {
            berg.cut_out(l, r, width, over, o);
        }
        true
    }
}

// ---------------------------------------------------------------- huge mushrooms

struct HugeMushroom {
    red: bool,
    cap: Arc<StateP>,
    stem: Arc<StateP>,
    radius: i32,
    can_place_on: BlockPred,
}

impl HugeMushroom {
    fn put(&self, l: &mut Region, p: P, s: u16) {
        let cur = l.get(p);
        if is_air(cur) || in_tag(cur, b().replaceable_by_mushrooms) {
            l.set3(p, s);
        }
    }

    /// `getTreeRadiusForHeight(-1, -1, foliageRadius, yo)`: the red variant always gives 0.
    fn check_radius(&self, yo: i32) -> i32 {
        if self.red {
            0
        } else if yo <= 3 {
            0
        } else {
            self.radius
        }
    }

    fn valid(&self, l: &Region, o: P, h: i32) -> bool {
        if o.y < l.min_y + 1 || o.y + h + 1 > l.max_y() {
            return false;
        }
        if !self.can_place_on.test(l, o.below()) {
            return false;
        }
        for dy in 0..=h {
            let rad = self.check_radius(dy);
            for dx in -rad..=rad {
                for dz in -rad..=rad {
                    let s = l.get(o.offset(dx, dy, dz));
                    if !is_air(s) && !in_tag(s, blocks().leaves) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn cap_brown(&self, l: &mut Region, r: &mut Random, o: P, h: i32) {
        let fr = self.radius;
        for dx in -fr..=fr {
            for dz in -fr..=fr {
                let (min_x, max_x, min_z, max_z) = (dx == -fr, dx == fr, dz == -fr, dz == fr);
                let (xe, ze) = (min_x || max_x, min_z || max_z);
                if !xe || !ze {
                    let p = o.offset(dx, h, dz);
                    let west = min_x || ze && dx == 1 - fr;
                    let east = max_x || ze && dx == fr - 1;
                    let north = min_z || xe && dz == 1 - fr;
                    let south = max_z || xe && dz == fr - 1;
                    let s = self.cap.get(l, r, o);
                    let s = try_set(s, "west", bs(west));
                    let s = try_set(s, "east", bs(east));
                    let s = try_set(s, "north", bs(north));
                    let s = try_set(s, "south", bs(south));
                    self.put(l, p, s);
                }
            }
        }
    }

    fn cap_red(&self, l: &mut Region, r: &mut Random, o: P, h: i32) {
        for dy in h - 3..=h {
            let rad = if dy < h { self.radius } else { self.radius - 1 };
            let center = self.radius - 2;
            for dx in -rad..=rad {
                for dz in -rad..=rad {
                    let xe = dx == -rad || dx == rad;
                    let ze = dz == -rad || dz == rad;
                    if dy >= h || xe != ze {
                        let p = o.offset(dx, dy, dz);
                        let s = self.cap.get(l, r, o);
                        let s = try_set(s, "up", bs(dy >= h - 1));
                        let s = try_set(s, "west", bs(dx < -center));
                        let s = try_set(s, "east", bs(dx > center));
                        let s = try_set(s, "north", bs(dz < -center));
                        let s = try_set(s, "south", bs(dz > center));
                        self.put(l, p, s);
                    }
                }
            }
        }
    }
}

#[inline]
fn bs(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

impl Place for HugeMushroom {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut h = r.next_int_bound(3) + 4;
        if r.next_int_bound(12) == 0 {
            h *= 2;
        }
        if !self.valid(l, o, h) {
            return false;
        }
        if self.red {
            self.cap_red(l, r, o, h);
        } else {
            self.cap_brown(l, r, o, h);
        }
        for dy in 0..h {
            let s = self.stem.get(l, r, o);
            self.put(l, o.above_n(dy), s);
        }
        true
    }
}

// ---------------------------------------------------------------- lakes

struct Lake {
    fluid: Arc<StateP>,
    barrier: Arc<StateP>,
    can_place: BlockPred,
    can_replace_fluid: BlockPred,
    can_replace_barrier: BlockPred,
}

impl Place for Lake {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if o.y <= l.min_y + 4 {
            return false;
        }
        let o = o.offset(-8, -4, -8);
        let mut grid = vec![false; 2048];
        let spots = r.next_int_bound(4) + 4;
        for _ in 0..spots {
            let xr = r.next_double() * 6.0 + 3.0;
            let yr = r.next_double() * 4.0 + 2.0;
            let zr = r.next_double() * 6.0 + 3.0;
            let xp = r.next_double() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
            let yp = r.next_double() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
            let zp = r.next_double() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
            for xx in 1..15 {
                for zz in 1..15 {
                    for yy in 1..7 {
                        let xd = (xx as f64 - xp) / (xr / 2.0);
                        let yd = (yy as f64 - yp) / (yr / 2.0);
                        let zd = (zz as f64 - zp) / (zr / 2.0);
                        if xd * xd + yd * yd + zd * zd < 1.0 {
                            grid[((xx * 16 + zz) * 8 + yy) as usize] = true;
                        }
                    }
                }
            }
        }
        let g = |x: i32, z: i32, y: i32| grid[((x * 16 + z) * 8 + y) as usize];
        let edge = |x: i32, z: i32, y: i32| {
            !g(x, z, y)
                && (x < 15 && g(x + 1, z, y) || x > 0 && g(x - 1, z, y) || z < 15 && g(x, z + 1, y) || z > 0 && g(x, z - 1, y) || y < 7 && g(x, z, y + 1) || y > 0 && g(x, z, y - 1))
        };
        let fluid = self.fluid.get(l, r, o);
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in 0..8 {
                    if edge(xx, zz, yy) {
                        let p = o.offset(xx, yy, zz);
                        let s = l.get(p);
                        if yy >= 4 && liquid(s) {
                            return false;
                        }
                        if yy < 4 && !is_solid(s) && s != fluid {
                            return false;
                        }
                        if !self.can_place.test(l, p) {
                            return false;
                        }
                    }
                }
            }
        }
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in 0..8 {
                    if g(xx, zz, yy) {
                        let p = o.offset(xx, yy, zz);
                        if self.can_replace_fluid.test(l, p) {
                            let air = yy >= 4;
                            l.set2(p, if air { blocks().s_cave_air } else { fluid });
                            if air {
                                l.schedule_block_tick(p, blocks().s_cave_air, 0);
                                l.mark_above_for_post(p);
                            }
                        }
                    }
                }
            }
        }
        let barrier = self.barrier.get(l, r, o);
        if !is_air(barrier) {
            for xx in 0..16 {
                for zz in 0..16 {
                    for yy in 0..8 {
                        if edge(xx, zz, yy) && (yy < 4 || r.next_int_bound(2) != 0) {
                            let p = o.offset(xx, yy, zz);
                            if is_solid(l.get(p)) && self.can_replace_barrier.test(l, p) {
                                l.set2(p, barrier);
                                l.mark_above_for_post(p);
                            }
                        }
                    }
                }
            }
        }
        if facts().fluid(fluid).is_water() {
            for xx in 0..16 {
                for zz in 0..16 {
                    let p = o.offset(xx, 4, zz);
                    let bi = l.biome(p);
                    if should_freeze(l, bi, p) && self.can_replace_fluid.test(l, p) {
                        l.set2(p, b().s_ice);
                    }
                }
            }
        }
        true
    }
}

// ---------------------------------------------------------------- dungeons

struct MonsterRoom;

/// `StructurePiece.reorient` for a chest (default facing north).
pub fn reorient(l: &Region, p: P, s: u16) -> u16 {
    let mut solid: Option<Dir> = None;
    for d in Dir::HORIZONTAL {
        let n = l.get(p.rel(d));
        if block_of(n) == b().chest {
            return s;
        }
        if solid_render(n) {
            if solid.is_some() {
                solid = None;
                break;
            }
            solid = Some(d);
        }
    }
    if let Some(d) = solid {
        return with_prop(s, "facing", d.opposite().name());
    }
    let mut lock = Dir::from_name(prop_value(s, "facing").unwrap_or("north")).unwrap_or(Dir::North);
    if solid_render(l.get(p.rel(lock))) {
        lock = lock.opposite();
    }
    if solid_render(l.get(p.rel(lock))) {
        lock = lock.clockwise();
    }
    if solid_render(l.get(p.rel(lock))) {
        lock = lock.opposite();
    }
    with_prop(s, "facing", lock.name())
}

impl Place for MonsterRoom {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let replaceable = |s: u16| !in_tag(s, b().features_cannot_replace);
        let xr = r.next_int_bound(2) + 2;
        let (min_x, max_x) = (-xr - 1, xr + 1);
        let zr = r.next_int_bound(2) + 2;
        let (min_z, max_z) = (-zr - 1, zr + 1);
        let mut holes = 0;
        for dx in min_x..=max_x {
            for dy in -1..=4 {
                for dz in min_z..=max_z {
                    let p = o.offset(dx, dy, dz);
                    let solid = is_solid(l.get(p));
                    if dy == -1 && !solid || dy == 4 && !solid {
                        return false;
                    }
                    if (dx == min_x || dx == max_x || dz == min_z || dz == max_z) && dy == 0 && l.is_air(p) && l.is_air(p.above()) {
                        holes += 1;
                    }
                }
            }
        }
        if !(1..=5).contains(&holes) {
            return false;
        }
        let cave_air = blocks().s_cave_air;
        for dx in min_x..=max_x {
            for dy in (-1..=3).rev() {
                for dz in min_z..=max_z {
                    let p = o.offset(dx, dy, dz);
                    let ws = l.get(p);
                    if dx == min_x || dy == -1 || dz == min_z || dx == max_x || dy == 4 || dz == max_z {
                        if p.y >= l.min_y && !is_solid(l.get(p.below())) {
                            l.set2(p, cave_air);
                        } else if is_solid(ws) && block_of(ws) != b().chest {
                            if dy == -1 && r.next_int_bound(4) != 0 {
                                l.safe_set(p, b().s_mossy, replaceable);
                            } else {
                                l.safe_set(p, b().s_cobble, replaceable);
                            }
                        }
                    } else if block_of(ws) != b().chest && block_of(ws) != b().spawner {
                        l.safe_set(p, cave_air, replaceable);
                    }
                }
            }
        }
        use crate::nbt::{Compound, Tag};
        for _ in 0..2 {
            for _ in 0..3 {
                let xc = o.x + r.next_int_bound(xr * 2 + 1) - xr;
                let zc = o.z + r.next_int_bound(zr * 2 + 1) - zr;
                let cp = P::new(xc, o.y, zc);
                if l.is_air(cp) {
                    let walls = Dir::HORIZONTAL.iter().filter(|&&d| is_solid(l.get(cp.rel(d)))).count();
                    if walls == 1 {
                        let chest = reorient(l, cp, default_state("chest"));
                        l.safe_set(cp, chest, replaceable);
                        if block_of(l.get(cp)) == b().chest && l.has_block_entity_at(cp) {
                            let seed = r.next_long();
                            let mut data = Compound::new();
                            data.insert("id", Tag::String("minecraft:chest".into()));
                            data.insert("LootTable", Tag::String("minecraft:chests/simple_dungeon".into()));
                            data.insert("LootTableSeed", Tag::Long(seed));
                            l.set_block_entity(cp, data);
                        }
                        break;
                    }
                }
            }
        }
        l.safe_set(o, default_state("spawner"), replaceable);
        if block_of(l.get(o)) == b().spawner && l.has_block_entity_at(o) {
            const MOBS: [&str; 4] = ["minecraft:skeleton", "minecraft:zombie", "minecraft:zombie", "minecraft:spider"];
            let mob = MOBS[r.next_int_bound(4) as usize];
            l.set_block_entity(o, spawner_nbt(mob));
        }
        true
    }
}

/// A fresh `SpawnerBlockEntity` that spawns `mob`, as vanilla saves it.
pub fn spawner_nbt(mob: &str) -> crate::nbt::Compound {
    use crate::nbt::{Compound, Tag};
    let mut entity = Compound::new();
    entity.insert("id", Tag::String(mob.into()));
    let mut spawn = Compound::new();
    spawn.insert("entity", Tag::Compound(entity));
    let mut data = Compound::new();
    data.insert("id", Tag::String("minecraft:mob_spawner".into()));
    data.insert("Delay", Tag::Short(20));
    data.insert("MinSpawnDelay", Tag::Short(200));
    data.insert("MaxSpawnDelay", Tag::Short(800));
    data.insert("SpawnCount", Tag::Short(4));
    data.insert("MaxNearbyEntities", Tag::Short(6));
    data.insert("RequiredPlayerRange", Tag::Short(16));
    data.insert("SpawnRange", Tag::Short(4));
    data.insert("SpawnData", Tag::Compound(spawn));
    data.insert("SpawnPotentials", Tag::List(0, Vec::new()));
    data
}

// ---------------------------------------------------------------- bamboo

struct Bamboo {
    probability: f32,
}

impl Place for Bamboo {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !l.is_air(o) {
            return false;
        }
        if in_tag(l.get(o.below()), b().supports_bamboo) {
            let height = r.next_int_bound(12) + 5;
            if r.next_float() < self.probability {
                let rad = r.next_int_bound(4) + 1;
                for xx in o.x - rad..=o.x + rad {
                    for zz in o.z - rad..=o.z + rad {
                        let (xd, zd) = (xx - o.x, zz - o.z);
                        if xd * xd + zd * zd <= rad * rad {
                            let p = P::new(xx, l.height_at(Hm::WorldSurface, xx, zz) - 1, zz);
                            if in_tag(l.get(p), b().beneath_bamboo) {
                                l.set2(p, b().s_podzol);
                            }
                        }
                    }
                }
            }
            let trunk = with_prop(with_prop(with_prop(b().s_bamboo, "age", "1"), "leaves", "none"), "stage", "0");
            let mut p = o;
            let mut i = 0;
            while i < height && l.is_air(p) {
                l.set2(p, trunk);
                p = p.above();
                i += 1;
            }
            if p.y - o.y >= 3 {
                l.set2(p, with_prop(with_prop(trunk, "leaves", "large"), "stage", "1"));
                l.set2(p.below(), with_prop(trunk, "leaves", "large"));
                l.set2(p.below_n(2), with_prop(trunk, "leaves", "small"));
            }
        }
        true
    }
}

// ---------------------------------------------------------------- coral

struct CoralClaw(Arc<Placed>);

impl Place for CoralClaw {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !self.0.place(f, l, r, o, false) {
            return false;
        }
        let claw = Dir::random_horizontal(r);
        let n = r.next_int_bound(2) + 2;
        let mut dirs = [claw, claw.clockwise(), claw.counter_clockwise()];
        shuffle(&mut dirs, r);
        for &branch in &dirs[..n as usize] {
            let mut p = o;
            let sideways = r.next_int_bound(2) + 1;
            p = p.rel(branch);
            let (segment, inway) = if branch == claw {
                (claw, r.next_int_bound(3) + 2)
            } else {
                p = p.above();
                let seg = [branch, Dir::Up][r.next_int_bound(2) as usize];
                (seg, r.next_int_bound(3) + 3)
            };
            let mut i = 0;
            while i < sideways && self.0.place(f, l, r, p, false) {
                p = p.rel(segment);
                i += 1;
            }
            p = p.rel(segment.opposite()).above();
            for _ in 0..inway {
                p = p.rel(claw);
                if !self.0.place(f, l, r, p, false) {
                    break;
                }
                if r.next_float() < 0.25 {
                    p = p.above();
                }
            }
        }
        true
    }
}

struct CoralTree(Arc<Placed>);

impl Place for CoralTree {
    fn place(&self, f: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut p = o;
        let trunk = r.next_int_bound(3) + 1;
        for _ in 0..trunk {
            if !self.0.place(f, l, r, p, false) {
                return true;
            }
            p = p.above();
        }
        let top = p;
        let n = r.next_int_bound(3) + 2;
        let mut dirs = Dir::HORIZONTAL;
        shuffle(&mut dirs, r);
        for &branch in &dirs[..n as usize] {
            p = top.rel(branch);
            let h = r.next_int_bound(5) + 2;
            let mut seg = 0;
            let mut j = 0;
            while j < h && self.0.place(f, l, r, p, false) {
                seg += 1;
                p = p.above();
                if j == 0 || seg >= 2 && r.next_float() < 0.25 {
                    p = p.rel(branch);
                    seg = 0;
                }
                j += 1;
            }
        }
        true
    }
}

// ---------------------------------------------------------------- crevasses

struct Crevasse {
    max_width: i32,
    max_length: i32,
    min_footprint: i32,
    cursor_range: i32,
    column_range: i32,
    twistiness: f32,
    tapering: f32,
    turn_factor: f32,
    carve_depth: IntP,
    fill_depth: IntP,
    surface: Arc<StateP>,
    fill: Arc<StateP>,
    carvable: BlockPred,
    barrier: BlockPred,
}

#[derive(Clone, Copy)]
struct CarveColumn {
    surface: P,
    original: u16,
    depth: i32,
}

impl CarveColumn {
    fn bottom(&self) -> i32 {
        self.surface.y - self.depth
    }
    fn contains_y(&self, y: i32) -> bool {
        y >= self.bottom() && y <= self.surface.y
    }
}

type Columns = HashMap<(i32, i32), CarveColumn>;

impl Crevasse {
    fn find_surface(&self, l: &Region, center: P, range: i32) -> Option<(P, u16)> {
        let p = center.above_n(range / 2);
        let mut above_empty = l.is_air(p.above());
        let min_y = l.min_y.max(p.y - range);
        let mut q = p;
        while q.y >= min_y {
            let s = l.get(q);
            if self.carvable.test(l, q) && above_empty {
                return Some((q, s));
            }
            above_empty = is_air(s);
            q = q.below();
        }
        None
    }

    fn steep(cols: &Columns, c: &CarveColumn) -> bool {
        Dir::HORIZONTAL.iter().any(|&d| {
            let n = c.surface.rel(d);
            cols.get(&(n.x, n.z)).is_some_and(|nc| (c.surface.y - nc.surface.y).abs() > 1)
        })
    }

    fn remove_disconnected(cols: &mut Columns, origin: P) {
        let Some(&oc) = cols.get(&(origin.x, origin.z)) else {
            cols.clear();
            return;
        };
        if Self::steep(cols, &oc) {
            cols.clear();
            return;
        }
        let mut connected = vec![oc];
        let mut seen: HashSet<(i32, i32)> = HashSet::new();
        seen.insert((origin.x, origin.z));
        let mut i = 0;
        while i < connected.len() {
            let c = connected[i];
            for d in Dir::HORIZONTAL {
                let n = c.surface.rel(d);
                if let Some(nc) = cols.get(&(n.x, n.z)) {
                    if !seen.contains(&(n.x, n.z)) && !Self::steep(cols, nc) {
                        connected.push(*nc);
                        seen.insert((n.x, n.z));
                    }
                }
            }
            i += 1;
        }
        cols.clear();
        for c in connected {
            cols.insert((c.surface.x, c.surface.z), c);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn branch(&self, cols: &mut Columns, l: &Region, origin: P, length: i32, carve_depth: i32, mut yaw: f32, r: &mut Random) {
        let mut cx = origin.x as f64;
        let mut cz = origin.z as f64;
        let mut prev_y = origin.y;
        let mut accel = 0f32;
        for step in 0..length {
            cx += (yaw as f64).cos();
            cz += (yaw as f64).sin();
            let turn_dir = r.next_gaussian() as f32;
            let turn_mag = r.next_float();
            accel = accel * 0.5 + turn_dir * turn_mag * self.twistiness;
            yaw += accel * self.turn_factor;
            let bx = mth::floor(cx);
            let bz = mth::floor(cz);
            let Some((sp, _)) = self.find_surface(l, P::new(bx, prev_y, bz), self.cursor_range) else { continue };
            let progress = step as f32 / length as f32;
            let taper = 1.0 - progress * self.tapering;
            let radius = (self.max_width as f32 * 0.5 * taper).max(0.5);
            let rsq = radius * radius;
            let max_depth = ((carve_depth as f32 * taper) as i32).max(1);
            let er = ceil_f(radius);
            for x in bx - er..=bx + er {
                for z in bz - er..=bz + er {
                    let (dx, dz) = (x - bx, z - bz);
                    if !(((dx * dx + dz * dz) as f32) > rsq) && !cols.contains_key(&(x, z)) {
                        if let Some((cp, cs)) = self.find_surface(l, P::new(x, sp.y, z), self.column_range) {
                            let mut depth = 1;
                            let mut t = cp.below();
                            while depth < max_depth && self.carvable.test(l, t) {
                                t = t.below();
                                depth += 1;
                            }
                            cols.insert((x, z), CarveColumn { surface: cp, original: cs, depth: depth - 1 });
                        }
                    }
                }
            }
            prev_y = sp.y;
        }
    }

    fn seal_sides(&self, l: &mut Region, cols: &Columns, c: &CarveColumn, p: P, placement: u16) {
        for d in Dir::HORIZONTAL {
            let n = p.rel(d);
            if !self.barrier.test(l, n) {
                let nc = cols.get(&(n.x, n.z));
                if nc.is_none_or(|nc| !nc.contains_y(p.y)) && block_of(l.get(n)) != placement {
                    l.set2(n, c.original);
                }
            }
        }
    }

    fn carve(&self, l: &mut Region, cols: &Columns, c: &CarveColumn, fill_level: i32, r: &mut Random) {
        let min_y = c.bottom();
        let mut carved = false;
        let mut p = c.surface;
        while p.y >= min_y {
            let fill = self.fill.get_optional(l, r, p);
            let should_fill = fill.is_some() && p.y <= fill_level;
            if !should_fill && Dir::HORIZONTAL.iter().any(|&d| !l.fluid(p.rel(d)).is_empty()) {
                break;
            }
            let placement = if should_fill { block_of(fill.unwrap()) } else { blocks().air };
            self.seal_sides(l, cols, c, p, placement);
            l.set2(p, if should_fill { fill.unwrap() } else { blocks().s_air });
            if should_fill && p.y == min_y {
                let below = p.below();
                if !self.barrier.test(l, below) && block_of(l.get(below)) != placement {
                    l.set2(below, c.original);
                }
            }
            carved = true;
            p = p.below();
        }
        if carved {
            if let Some(s) = self.surface.get_optional(l, r, c.surface) {
                l.set2(c.surface, s);
            }
        }
    }
}

impl Place for Crevasse {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let carve_depth = self.carve_depth.sample(r);
        if o.y <= l.min_y + carve_depth {
            return false;
        }
        let length = self.max_length / 2;
        let yaw = r.next_float() * (std::f64::consts::PI * 2.0) as f32;
        let fill_depth = self.fill_depth.sample(r);
        let mut cols: Columns = HashMap::new();
        for d in 0..2 {
            self.branch(&mut cols, l, o, length, carve_depth, yaw + d as f32 * std::f32::consts::PI, r);
        }
        Self::remove_disconnected(&mut cols, o);
        if (cols.len() as i32) < self.min_footprint {
            return false;
        }
        let lowest = cols.values().map(|c| c.surface.y).min().unwrap();
        let fill_level = (o.y - fill_depth).min(lowest - 1);
        let mut sorted: Vec<CarveColumn> = cols.values().copied().collect();
        sorted.sort_by_key(|c| (c.surface.x, c.surface.z));
        for c in &sorted {
            self.carve(l, &cols, c, fill_level, r);
        }
        true
    }
}
