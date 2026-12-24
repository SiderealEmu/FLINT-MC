//! Nether and End features: huge fungi, basalt deltas and columns, replace blobs, chorus
//! plants, End spikes, gateways, islands, the podium and platforms, plus the void start
//! platform and the bonus chest.

use crate::data::reloaded::BlockTag;
use super::super::mth;
use super::super::providers::{IntP, next_int};
use super::super::rand::Random;
use super::basic::between_closed;
use super::level::*;
use super::predicate::*;
use super::state::{StateP, provider, try_set};
use super::survive::can_survive;
use super::{Feature, Features, Place};
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "huge_fungus" => Arc::new(HugeFungus {
            base: block_of(parse_state(field(v, "valid_base_block")?)?),
            stem: parse_state(field(v, "stem_state")?)?,
            hat: parse_state(field(v, "hat_state")?)?,
            decor: parse_state(field(v, "decor_state")?)?,
            replaceable: BlockPred::parse(field(v, "replaceable_blocks")?)?,
            planted: bool_or(v, "planted", false),
        }),
        "delta_feature" => Arc::new(Delta {
            contents: parse_state(field(v, "contents")?)?,
            rim: parse_state(field(v, "rim")?)?,
            size: IntP::parse(field(v, "size")?)?,
            rim_size: IntP::parse(field(v, "rim_size")?)?,
        }),
        "netherrack_replace_blobs" => Arc::new(ReplaceBlobs {
            target: block_of(parse_state(field(v, "target")?)?),
            state: parse_state(field(v, "state")?)?,
            radius: IntP::parse(field(v, "radius")?)?,
        }),
        "stepped_column_cluster" => Arc::new(Columns {
            block: provider(field(v, "block")?)?,
            continue_through: BlockPred::parse(field(v, "continue_through")?)?,
            can_replace: BlockPred::parse(field(v, "can_replace")?)?,
            cannot_place_on: BlockSet::parse(field(v, "cannot_place_on")?)?,
            cluster_reach: IntP::parse(field(v, "cluster_reach")?)?,
            column_count: IntP::parse(field(v, "column_count")?)?,
            column_reach: IntP::parse(field(v, "column_reach")?)?,
            height: IntP::parse(field(v, "height")?)?,
        }),
        "chorus_plant" => Arc::new(Chorus),
        "end_spike" => {
            let spikes = match v.get("spikes").and_then(|s| s.as_array()) {
                Some(a) => a
                    .iter()
                    .map(|s| Spike {
                        x: int_or(s, "centerX", 0),
                        z: int_or(s, "centerZ", 0),
                        radius: int_or(s, "radius", 0),
                        height: int_or(s, "height", 0),
                        guarded: bool_or(s, "guarded", false),
                    })
                    .collect(),
                None => Vec::new(),
            };
            Arc::new(EndSpike {
                spikes,
                invulnerable: bool_or(v, "crystal_invulnerable", false),
                beam_target: match v.get("crystal_beam_target") {
                    Some(t) => Some(vec3(Some(t))?),
                    None => None,
                },
            })
        }
        "end_gateway" => Arc::new(EndGateway {
            exit: match v.get("exit") {
                Some(e) => Some(vec3(Some(e))?),
                None => None,
            },
            exact: bool_or(v, "exact", false),
        }),
        "end_island" => Arc::new(EndIsland),
        "end_platform" => Arc::new(EndPlatform),
        "end_podium" => Arc::new(EndPodium { active: bool_or(v, "active", false) }),
        "void_start_platform" => Arc::new(VoidStartPlatform),
        "bonus_chest" => Arc::new(BonusChest),
        _ => return Ok(None),
    }))
}

/// `BlockPos.withinBoxByManhattanDistance` (`manhattanOrdered`): positions by Manhattan
/// distance, x then y, each z with its mirror.
pub struct Manhattan {
    o: P,
    rx: i32,
    ry: i32,
    rz: i32,
    max_depth: i32,
    depth: i32,
    max_x: i32,
    max_y: i32,
    x: i32,
    y: i32,
    mirror: Option<P>,
}

impl Manhattan {
    pub fn new(o: P, rx: i32, ry: i32, rz: i32) -> Self {
        Manhattan { o, rx, ry, rz, max_depth: rx + ry + rz, depth: 0, max_x: 0, max_y: 0, x: 0, y: 0, mirror: None }
    }
}

impl Iterator for Manhattan {
    type Item = P;
    fn next(&mut self) -> Option<P> {
        if let Some(m) = self.mirror.take() {
            return Some(m);
        }
        loop {
            if self.y > self.max_y {
                self.x += 1;
                if self.x > self.max_x {
                    self.depth += 1;
                    if self.depth > self.max_depth {
                        return None;
                    }
                    self.max_x = self.rx.min(self.depth);
                    self.x = -self.max_x;
                }
                self.max_y = self.ry.min(self.depth - self.x.abs());
                self.y = -self.max_y;
            }
            let (xx, yy) = (self.x, self.y);
            let zz = self.depth - xx.abs() - yy.abs();
            self.y += 1;
            if zz <= self.rz {
                let p = P::new(self.o.x + xx, self.o.y + yy, self.o.z + zz);
                if zz != 0 {
                    self.mirror = Some(P::new(p.x, p.y, self.o.z - zz));
                }
                return Some(p);
            }
        }
    }
}

// ---------------------------------------------------------------- huge fungi

struct HugeFungus {
    base: u16,
    stem: u16,
    hat: u16,
    decor: u16,
    replaceable: BlockPred,
    planted: bool,
}

impl HugeFungus {
    fn replaceable_at(&self, l: &Region, p: P, plants: bool) -> bool {
        replaceable(l.get(p)) || plants && self.replaceable.test(l, p)
    }

    fn stem(&self, l: &mut Region, r: &mut Random, o: P, h: i32, huge: bool) {
        let rad: i32 = if huge { 1 } else { 0 };
        for dx in -rad..=rad {
            for dz in -rad..=rad {
                let corner = huge && dx.abs() == rad && dz.abs() == rad;
                for dy in 0..h {
                    let p = o.offset(dx, dy, dz);
                    if self.replaceable_at(l, p, true) {
                        if self.planted {
                            l.set3(p, self.stem);
                        } else if corner {
                            if r.next_float() < 0.1 {
                                l.set3(p, self.stem);
                            }
                        } else {
                            l.set3(p, self.stem);
                        }
                    }
                }
            }
        }
    }

    fn vines(l: &mut Region, r: &mut Random, hat: P) {
        let mut p = hat.below();
        if !l.is_air(p) {
            return;
        }
        let mut goal = next_int(r, 1, 5);
        if r.next_int_bound(7) == 0 {
            goal *= 2;
        }
        for h in 0..=goal {
            if l.is_air(p) {
                if h == goal || !l.is_air(p.below()) {
                    let age = next_int(r, 23, 25);
                    l.set2(p, with_prop(default_state("weeping_vines"), "age", &age.to_string()));
                    break;
                }
                l.set2(p, default_state("weeping_vines_plant"));
            }
            p = p.below();
        }
    }

    fn hat_block(&self, l: &mut Region, r: &mut Random, p: P, decor: f32, hat: f32, vines: f32) {
        if r.next_float() < decor {
            l.set3(p, self.decor);
        } else if r.next_float() < hat {
            l.set3(p, self.hat);
            if r.next_float() < vines {
                Self::vines(l, r, p);
            }
        }
    }

    fn hat_drop(&self, l: &mut Region, r: &mut Random, p: P, vines: bool) {
        if block_of(l.get(p.below())) == block_of(self.hat) {
            l.set3(p, self.hat);
        } else if (r.next_float() as f64) < 0.15 {
            l.set3(p, self.hat);
            if vines && r.next_int_bound(11) == 0 {
                Self::vines(l, r, p);
            }
        }
    }

    fn hat(&self, l: &mut Region, r: &mut Random, o: P, h: i32, huge: bool) {
        let vines = block_name(self.hat) == "nether_wart_block";
        let hat_h = (r.next_int_bound(1 + h / 3) + 5).min(h);
        let start = h - hat_h;
        for dy in start..=h {
            let mut rad = if dy < h - r.next_int_bound(3) { 2 } else { 1 };
            if hat_h > 8 && dy < start + 4 {
                rad = 3;
            }
            if huge {
                rad += 1;
            }
            for dx in -rad..=rad {
                for dz in -rad..=rad {
                    let ex = dx == -rad || dx == rad;
                    let ez = dz == -rad || dz == rad;
                    let inside = !ex && !ez && dy != h;
                    let corner = ex && ez;
                    let bottom = dy < start + 3;
                    let p = o.offset(dx, dy, dz);
                    if self.replaceable_at(l, p, false) {
                        if bottom {
                            if !inside {
                                self.hat_drop(l, r, p, vines);
                            }
                        } else if inside {
                            self.hat_block(l, r, p, 0.1, 0.2, if vines { 0.1 } else { 0.0 });
                        } else if corner {
                            self.hat_block(l, r, p, 0.01, 0.7, if vines { 0.083 } else { 0.0 });
                        } else {
                            self.hat_block(l, r, p, 5.0E-4, 0.98, if vines { 0.07 } else { 0.0 });
                        }
                    }
                }
            }
        }
    }
}

impl Place for HugeFungus {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if block_of(l.get(o.below())) != self.base {
            return false;
        }
        let mut h = next_int(r, 4, 13);
        if r.next_int_bound(12) == 0 {
            h *= 2;
        }
        if !self.planted && o.y + h + 1 >= l.anchors.height {
            return false;
        }
        let huge = !self.planted && r.next_float() < 0.06;
        l.set(o, blocks().s_air, 260);
        self.stem(l, r, o, h, huge);
        self.hat(l, r, o, h, huge);
        true
    }
}

// ---------------------------------------------------------------- basalt deltas, blobs, columns

struct Delta {
    contents: u16,
    rim: u16,
    size: IntP,
    rim_size: IntP,
}

impl Delta {
    fn clear(&self, l: &Region, p: P) -> bool {
        static NO: OnceLock<Vec<u16>> = OnceLock::new();
        let no = NO.get_or_init(|| {
            ["bedrock", "nether_bricks", "nether_brick_fence", "nether_brick_stairs", "nether_wart", "chest", "spawner"].iter().map(|n| block_index(n)).collect()
        });
        let s = l.get(p);
        if block_of(s) == block_of(self.contents) || no.contains(&block_of(s)) {
            return false;
        }
        for d in Dir::ALL {
            let air = l.is_air(p.rel(d));
            if air && d != Dir::Up || !air && d == Dir::Up {
                return false;
            }
        }
        true
    }
}

impl Place for Delta {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut any = false;
        let spawn_rim = r.next_double() < 0.9;
        let rim_x = if spawn_rim { self.rim_size.sample(r) } else { 0 };
        let rim_z = if spawn_rim { self.rim_size.sample(r) } else { 0 };
        let has_rim = spawn_rim && rim_x != 0 && rim_z != 0;
        let rx = self.size.sample(r);
        let rz = self.size.sample(r);
        let limit = rx.max(rz);
        for p in Manhattan::new(o, rx, 0, rz) {
            if p.manhattan(o) > limit {
                break;
            }
            if self.clear(l, p) {
                if has_rim {
                    any = true;
                    l.set3(p, self.rim);
                }
                let q = p.offset(rim_x, 0, rim_z);
                if self.clear(l, q) {
                    any = true;
                    l.set3(q, self.contents);
                }
            }
        }
        any
    }
}

struct ReplaceBlobs {
    target: u16,
    state: u16,
    radius: IntP,
}

impl Place for ReplaceBlobs {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut c = o.at_y(o.y.clamp(l.min_y + 1, l.max_y()));
        let center = loop {
            if c.y <= l.min_y + 1 {
                return false;
            }
            if block_of(l.get(c)) == self.target {
                break c;
            }
            c = c.below();
        };
        let rx = self.radius.sample(r);
        let ry = self.radius.sample(r);
        let rz = self.radius.sample(r);
        let max = rx.max(ry.max(rz));
        let mut any = false;
        for p in Manhattan::new(center, rx, ry, rz) {
            if p.manhattan(center) > max {
                break;
            }
            if block_of(l.get(p)) == self.target {
                l.set3(p, self.state);
                any = true;
            }
        }
        any
    }
}

struct Columns {
    block: Arc<StateP>,
    continue_through: BlockPred,
    can_replace: BlockPred,
    cannot_place_on: BlockSet,
    cluster_reach: IntP,
    column_count: IntP,
    column_reach: IntP,
    height: IntP,
}

impl Columns {
    fn can_place_at(&self, l: &Region, p: P) -> bool {
        if !self.can_replace.test(l, p) {
            return false;
        }
        let below = l.get(p.below());
        !is_air(below) && !self.cannot_place_on.contains(below)
    }

    fn find_surface(&self, l: &Region, mut p: P, mut limit: i32) -> Option<P> {
        while p.y > l.min_y + 1 && limit > 0 {
            limit -= 1;
            if self.can_place_at(l, p) {
                return Some(p);
            }
            p = p.below();
        }
        None
    }

    fn find_air(&self, l: &Region, mut p: P, mut limit: i32) -> Option<P> {
        while p.y <= l.max_y() && limit > 0 {
            limit -= 1;
            let s = l.get(p);
            if self.cannot_place_on.contains(s) {
                return None;
            }
            if is_air(s) {
                return Some(p);
            }
            p = p.above();
        }
        None
    }

    fn column(&self, l: &mut Region, r: &mut Random, o: P, height: i32, reach: i32) -> bool {
        let mut any = false;
        for p in between_closed(o.offset(-reach, 0, -reach), o.offset(reach, 0, reach)) {
            let step = p.manhattan(o);
            let col = if self.can_replace.test(l, p) { self.find_surface(l, p, step) } else { self.find_air(l, p, step) };
            let Some(mut c) = col else { continue };
            let mut n = height - step / 2;
            while n >= 0 {
                if self.can_replace.test(l, c) {
                    let s = self.block.get(l, r, c);
                    l.set3(c, s);
                    c = c.above();
                    any = true;
                } else {
                    if !self.continue_through.test(l, c) {
                        break;
                    }
                    c = c.above();
                }
                n -= 1;
            }
        }
        any
    }
}

impl Place for Columns {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !self.can_place_at(l, o) {
            return false;
        }
        let h = self.height.sample(r);
        let reach = h.min(self.cluster_reach.sample(r));
        let count = self.column_count.sample(r);
        let w = 2 * reach + 1;
        let mut placed = false;
        for _ in 0..count {
            let x = o.x - reach + r.next_int_bound(w);
            let y = o.y + r.next_int_bound(1);
            let z = o.z - reach + r.next_int_bound(w);
            let p = P::new(x, y, z);
            let n = h - p.manhattan(o);
            if n >= 0 {
                let cr = self.column_reach.sample(r);
                placed |= self.column(l, r, p, n, cr);
            }
        }
        placed
    }
}

// ---------------------------------------------------------------- chorus

struct Chorus;

fn chorus_connected(l: &Region, p: P) -> u16 {
    static B: OnceLock<(u16, u16, u16)> = OnceLock::new();
    static SUPPORTS: BlockTag = BlockTag::new("supports_chorus_plant");
    let (plant, flower, s_plant) = *B.get_or_init(|| (block_index("chorus_plant"), block_index("chorus_flower"), default_state("chorus_plant")));
    let is = |q: P| {
        let k = block_of(l.get(q));
        k == plant || k == flower
    };
    let down = l.get(p.below());
    let mut s = s_plant;
    s = try_set(s, "down", bs(block_of(down) == plant || block_of(down) == flower || SUPPORTS.has(block_of(down))));
    s = try_set(s, "up", bs(is(p.above())));
    s = try_set(s, "north", bs(is(p.rel(Dir::North))));
    s = try_set(s, "east", bs(is(p.rel(Dir::East))));
    s = try_set(s, "south", bs(is(p.rel(Dir::South))));
    try_set(s, "west", bs(is(p.rel(Dir::West))))
}

#[inline]
fn bs(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

fn neighbors_empty(l: &Region, p: P, ignore: Option<Dir>) -> bool {
    Dir::HORIZONTAL.iter().all(|&d| Some(d) == ignore || l.is_air(p.rel(d)))
}

fn chorus_grow(l: &mut Region, cur: P, r: &mut Random, start: P, spread: i32, depth: i32) {
    let mut h = r.next_int_bound(4) + 1;
    if depth == 0 {
        h += 1;
    }
    for i in 0..h {
        let t = cur.above_n(i + 1);
        if !neighbors_empty(l, t, None) {
            return;
        }
        let s = chorus_connected(l, t);
        l.set2(t, s);
        let s = chorus_connected(l, t.below());
        l.set2(t.below(), s);
    }
    let mut stem = false;
    if depth < 4 {
        let mut stems = r.next_int_bound(4);
        if depth == 0 {
            stems += 1;
        }
        for _ in 0..stems {
            let d = Dir::random_horizontal(r);
            let t = cur.above_n(h).rel(d);
            if (t.x - start.x).abs() < spread && (t.z - start.z).abs() < spread && l.is_air(t) && l.is_air(t.below()) && neighbors_empty(l, t, Some(d.opposite())) {
                stem = true;
                let s = chorus_connected(l, t);
                l.set2(t, s);
                let back = t.rel(d.opposite());
                let s = chorus_connected(l, back);
                l.set2(back, s);
                chorus_grow(l, t, r, start, spread, depth + 1);
            }
        }
    }
    if !stem {
        l.set2(cur.above_n(h), with_prop(default_state("chorus_flower"), "age", "5"));
    }
}

impl Place for Chorus {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if l.is_air(o) && in_tag(l.get(o.below()), tag("supports_chorus_plant")) {
            let s = chorus_connected(l, o);
            l.set2(o, s);
            chorus_grow(l, o, r, o, 8, 0);
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------- End spikes

#[derive(Clone, Copy, Debug)]
pub struct Spike {
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub height: i32,
    pub guarded: bool,
}

/// `EndSpikeFeature.getSpikesForLevel`: the ten obsidian pillars of a world seed.
pub fn spikes_for_seed(seed: i64) -> Vec<Spike> {
    static CACHE: OnceLock<Mutex<Vec<(i64, Vec<Spike>)>>> = OnceLock::new();
    let key = Random::legacy(seed).next_long() & 65535;
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, s)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return s.clone();
    }
    let mut sizes: Vec<i32> = (0..10).collect();
    let mut r = Random::legacy(key);
    let mut i = sizes.len();
    while i > 1 {
        let j = r.next_int_bound(i as i32) as usize;
        sizes.swap(i - 1, j);
        i -= 1;
    }
    let spikes: Vec<Spike> = (0..10)
        .map(|i| {
            let a = 2.0 * (-std::f64::consts::PI + (std::f64::consts::PI / 10.0) * i as f64);
            let size = sizes[i as usize];
            Spike {
                x: mth::floor(42.0 * a.cos()),
                z: mth::floor(42.0 * a.sin()),
                radius: 2 + size / 3,
                height: 76 + size * 3,
                guarded: size == 1 || size == 2,
            }
        })
        .collect();
    cache.lock().unwrap().push((key, spikes.clone()));
    spikes
}

struct EndSpike {
    spikes: Vec<Spike>,
    invulnerable: bool,
    beam_target: Option<P>,
}

impl EndSpike {
    fn place_spike(&self, l: &mut Region, r: &mut Random, s: &Spike) {
        let rad = s.radius;
        for p in between_closed(P::new(s.x - rad, l.min_y, s.z - rad), P::new(s.x + rad, s.height + 10, s.z + rad)) {
            let (dx, dz) = ((p.x - s.x) as f64, (p.z - s.z) as f64);
            if dx * dx + dz * dz <= (rad * rad + 1) as f64 && p.y < s.height {
                l.set3(p, default_state("obsidian"));
            } else if p.y > 65 {
                l.set3(p, blocks().s_air);
            }
        }
        if s.guarded {
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    for dy in 0..=3 {
                        let (xs, zs, top) = (dx.abs() == 2, dz.abs() == 2, dy == 3);
                        if xs || zs || top {
                            let xe = dx == -2 || dx == 2 || top;
                            let ze = dz == -2 || dz == 2 || top;
                            let mut st = default_state("iron_bars");
                            st = with_prop(st, "north", bs(xe && dz != -2));
                            st = with_prop(st, "south", bs(xe && dz != 2));
                            st = with_prop(st, "west", bs(ze && dx != -2));
                            st = with_prop(st, "east", bs(ze && dx != 2));
                            l.set3(P::new(s.x + dx, s.height + dy, s.z + dz), st);
                        }
                    }
                }
            }
        }
        use crate::nbt::{Compound, Tag};
        let yaw = r.next_float() * 360.0;
        let mut e = Compound::new();
        e.insert("id", Tag::String("minecraft:end_crystal".into()));
        e.insert("Pos", Tag::List(6, vec![Tag::Double(s.x as f64 + 0.5), Tag::Double((s.height + 1) as f64), Tag::Double(s.z as f64 + 0.5)]));
        e.insert("Rotation", Tag::List(5, vec![Tag::Float(yaw), Tag::Float(0.0)]));
        e.insert("ShowBottom", Tag::Byte(1));
        if self.invulnerable {
            e.insert("Invulnerable", Tag::Byte(1));
        }
        if let Some(t) = self.beam_target {
            e.insert("beam_target", Tag::IntArray(vec![t.x, t.y, t.z]));
        }
        let cp = P::new(s.x, s.height + 1, s.z);
        if l.can_write(cp) && l.shift == 0 {
            l.chunk_mut(cp.x, cp.z).extra.entities.push(e);
        }
        l.set3(cp.below(), default_state("bedrock"));
        // FireBlock.getState on bedrock: a plain fire
        l.set3(cp, default_state("fire"));
    }
}

impl Place for EndSpike {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let spikes = if self.spikes.is_empty() { spikes_for_seed(l.seed) } else { self.spikes.clone() };
        for s in &spikes {
            if o.x >> 4 == s.x >> 4 && o.z >> 4 == s.z >> 4 {
                self.place_spike(l, r, s);
            }
        }
        true
    }
}

// ---------------------------------------------------------------- End gateway, island, podium, platform

struct EndGateway {
    exit: Option<P>,
    exact: bool,
}

impl Place for EndGateway {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        for p in between_closed(o.offset(-1, -2, -1), o.offset(1, 2, 1)) {
            let (sx, sy, sz) = (p.x == o.x, p.y == o.y, p.z == o.z);
            let end = (p.y - o.y).abs() == 2;
            if sx && sy && sz {
                l.set3(p, default_state("end_gateway"));
                if let Some(e) = self.exit {
                    if l.has_block_entity_at(p) {
                        use crate::nbt::{Compound, Tag};
                        let mut data = Compound::new();
                        data.insert("id", Tag::String("minecraft:end_gateway".into()));
                        data.insert("Age", Tag::Long(0));
                        data.insert("exit_portal", Tag::IntArray(vec![e.x, e.y, e.z]));
                        if self.exact {
                            data.insert("ExactTeleport", Tag::Byte(1));
                        }
                        l.set_block_entity(p, data);
                    }
                }
            } else if sy {
                l.set3(p, blocks().s_air);
            } else if end && sx && sz || (sx || sz) && !end {
                l.set3(p, default_state("bedrock"));
            } else {
                l.set3(p, blocks().s_air);
            }
        }
        true
    }
}

struct EndIsland;

impl Place for EndIsland {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let mut size = r.next_int_bound(3) as f32 + 4.0;
        let mut y = 0;
        while size > 0.5 {
            for x in (-size).floor() as i32..=size.ceil() as i32 {
                for z in (-size).floor() as i32..=size.ceil() as i32 {
                    if ((x * x + z * z) as f32) <= (size + 1.0) * (size + 1.0) {
                        l.set3(o.offset(x, y, z), default_state("end_stone"));
                    }
                }
            }
            size -= r.next_int_bound(2) as f32 + 0.5;
            y -= 1;
        }
        true
    }
}

struct EndPodium {
    active: bool,
}

impl Place for EndPodium {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        let (bedrock, end_stone, air) = (default_state("bedrock"), default_state("end_stone"), blocks().s_air);
        let mut put = |l: &mut Region, p: P, s: u16, drop: bool| {
            if !drop || block_of(l.get(p)) != block_of(s) {
                l.set3(p, s);
            }
        };
        for p in between_closed(o.offset(-4, -1, -4), o.offset(4, 32, 4)) {
            let d = p.dist_sqr(o);
            let inside_rim = d < 2.5 * 2.5;
            if inside_rim || d < 3.5 * 3.5 {
                if p.y < o.y {
                    if inside_rim {
                        put(l, p, bedrock, false);
                    } else {
                        put(l, p, end_stone, self.active);
                    }
                } else if p.y > o.y {
                    put(l, p, air, self.active);
                } else if !inside_rim {
                    put(l, p, bedrock, false);
                } else if self.active {
                    put(l, p, default_state("end_portal"), true);
                } else {
                    put(l, p, air, false);
                }
            }
        }
        for y in 0..4 {
            l.set3(o.above_n(y), bedrock);
        }
        let c = o.above_n(2);
        for d in Dir::HORIZONTAL {
            l.set3(c.rel(d), with_prop(default_state("wall_torch"), "facing", d.name()));
        }
        true
    }
}

struct EndPlatform;

/// `EndPlatformFeature.createEndPlatform` (without dropping resources).
pub fn end_platform(l: &mut Region, o: P) {
    for dz in -2..=2 {
        for dx in -2..=2 {
            for dy in -1..3 {
                let p = o.offset(dx, dy, dz);
                let s = if dy == -1 { default_state("obsidian") } else { blocks().s_air };
                if block_of(l.get(p)) != block_of(s) {
                    l.set3(p, s);
                }
            }
        }
    }
}

impl Place for EndPlatform {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        end_platform(l, o);
        true
    }
}

struct VoidStartPlatform;

impl Place for VoidStartPlatform {
    fn place(&self, _: &Features, l: &mut Region, _: &mut Random, o: P) -> bool {
        let (cx, cz) = (o.x >> 4, o.z >> 4);
        if cx.abs().max(cz.abs()) > 1 {
            return true;
        }
        let po = P::new(8, o.y + 3, 8);
        for z in cz * 16..cz * 16 + 16 {
            for x in cx * 16..cx * 16 + 16 {
                if (po.x - x).abs().max((po.z - z).abs()) <= 16 {
                    let p = P::new(x, po.y, z);
                    l.set2(p, if p == po { default_state("cobblestone") } else { default_state("stone") });
                }
            }
        }
        true
    }
}

struct BonusChest;

impl Place for BonusChest {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        let (bx, bz) = (o.x & !15, o.z & !15);
        let mut xs: Vec<i32> = (bx..bx + 16).collect();
        shuffle(&mut xs, r);
        let mut zs: Vec<i32> = (bz..bz + 16).collect();
        shuffle(&mut zs, r);
        for &x in &xs {
            for &z in &zs {
                let p = P::new(x, l.height_at(Hm::MotionBlockingNoLeaves, x, z), z);
                let s = l.get(p);
                if is_air(s) || Dir::ALL.iter().all(|&d| !facts().collision_face_any(s, d)) {
                    l.set2(p, default_state("chest"));
                    if l.has_block_entity_at(p) {
                        use crate::nbt::{Compound, Tag};
                        let mut data = Compound::new();
                        data.insert("id", Tag::String("minecraft:chest".into()));
                        data.insert("LootTable", Tag::String("minecraft:chests/spawn_bonus_chest".into()));
                        data.insert("LootTableSeed", Tag::Long(r.next_long()));
                        l.set_block_entity(p, data);
                    }
                    let torch = default_state("torch");
                    for d in Dir::HORIZONTAL {
                        let tp = p.rel(d);
                        if can_survive(l, tp, torch) {
                            l.set2(tp, torch);
                        }
                    }
                    return true;
                }
            }
        }
        false
    }
}
