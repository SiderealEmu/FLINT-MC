//! `minecraft:tree_feature` of Bedrock's add-ons. Its trunks and crowns go by other names there and are Java's under
//! them, so a file becomes a `Tree` with Java's parts, and only what Java's trees do not have is here: what they may
//! grow on and in, the ground around them, and what hangs on them.

use super::super::addon::{Cx, Kinds, Part, block, chance, leaning, range};
use super::*;
use crate::data::blocks::registry;

pub(in super::super) struct AddonTree {
    kind: Kind,
    /// None: whatever is no air.
    on: Option<Kinds>,
    /// How deep in water it may begin.
    deep: i32,
    base: Option<Base>,
    trunk: Option<Hangs>,
    crown: Option<Hangs>,
    /// What is put at each of its logs.
    logs: Option<Part>,
}

enum Kind {
    Stands(Tree),
    Fallen { log: u16, stump: IntP, long: IntP, more: IntP, room: Option<Kinds> },
}

/// The ground under a tree becomes this, if it is none of these yet, and so does some of that around it.
struct Base {
    of: u16,
    fine: Kinds,
    around: Option<(Kinds, i32, i32)>,
}

/// What hangs on the sides of a trunk or a crown.
struct Hangs {
    chance: f32,
    /// How many of which.
    of: Vec<(u16, IntP)>,
    way: Way,
}

#[derive(Clone, Copy)]
enum Way {
    Down,
    Up,
    Out,
}

/// The highest a tree may be. (Java's highest are 32.)
const HIGH: i32 = 48;
/// The widest a crown may be. (What lies more than a chunk away can't be built.)
const WIDE: i32 = 14;

fn simple(v: &Value, key: &str) -> R<Arc<StateP>> {
    Ok(Arc::new(StateP::Simple(block(field(v, key)?)?)))
}

/// `[[block, weight]]`
fn leaves(v: &Value) -> R<Arc<StateP>> {
    let one = |v: &Value| Ok((block(v.get(0).unwrap_or(v))?, (v.get(1).and_then(Value::as_f64).unwrap_or(1.0) * 1000.0).clamp(1.0, 1e6) as i32));
    let all = field(v, "leaf_blocks")?.as_array().ok_or("leaf_blocks is no list")?.iter().map(one).collect::<R<Vec<_>>>()?;
    let total = all.iter().map(|e| e.1).fold(0, i32::saturating_add);
    if all.is_empty() { Err("leaf_blocks is empty".into()) } else { Ok(Arc::new(StateP::Weighted(all, total))) }
}

/// Which of these the file has.
fn one_of<'a>(v: &'a Value, names: &[&'static str]) -> Option<(&'static str, &'a Value)> {
    names.iter().find_map(|name| Some((*name, v.get(name)?)))
}

const TRUNKS: [&str; 8] = ["trunk", "acacia_trunk", "mega_trunk", "fancy_trunk", "cherry_trunk", "mangrove_trunk", "poplar_trunk", "fallen_trunk"];
const CROWNS: [&str; 12] = [
    "canopy",
    "acacia_canopy",
    "fancy_canopy",
    "mega_canopy",
    "mega_pine_canopy",
    "pine_canopy",
    "roofed_canopy",
    "spruce_canopy",
    "random_spread_canopy",
    "mangrove_canopy",
    "cherry_canopy",
    "poplar_canopy",
];

/// A chance as one of so many.
fn odds(v: Option<&Value>) -> (i32, i32) {
    let of = |key: &str| v.and_then(|v| v.get(key)?.as_i64()).map(|n| n.clamp(0, 1 << 20) as i32);
    match (of("numerator"), of("denominator")) {
        (Some(n), Some(d)) if d > 0 => (n, d),
        _ => ((chance(v, 0.0) * 10_000.0) as i32, 10_000),
    }
}

/// `{ base, intervals }`, a number and what may come to it by chance.
fn height(v: &Value) -> [i32; 3] {
    let of = v.get("trunk_height");
    let base = of.map_or(4, |v| int_or(v, "base", 4)).clamp(1, HIGH);
    let more = |i: usize| of.and_then(|v| v.get("intervals")?.get(i)?.as_i64()).unwrap_or(1).clamp(1, HIGH as i64 / 2) as i32 - 1;
    [base, more(0), more(1)]
}

/// How high a crown may be.
fn tall(v: &Value, key: &str) -> IntP {
    range(v.get(key), 3, [1, HIGH])
}

fn crown(name: &str, v: &Value) -> R<(FoliagePlacer, Arc<StateP>)> {
    let wide = |key: &str, usual: i32| int_or(v, key, usual).clamp(0, WIDE);
    let part = |key: &str| chance(v.get(key), 0.0);
    let placer = |radius: i32, offset: i32, kind: Foliage| FoliagePlacer { radius: IntP::Const(radius), offset: IntP::Const(offset), kind };
    let placer = match name {
        "canopy" => {
            let offset = field(v, "canopy_offset")?;
            let low = int_or(offset, "min", -3).clamp(-HIGH, HIGH);
            let slope = v.get("canopy_slope");
            let slope = |key: &str, usual: i32| slope.map_or(usual, |s| int_or(s, key, usual));
            let corners = match v.get("variation_chance") {
                Some(Value::Array(all)) => all.iter().map(|c| chance(Some(c), 0.0)).collect(),
                one => vec![chance(one, 0.0)],
            };
            let high = int_or(offset, "max", 0).clamp(low, low + HIGH);
            placer(0, 0, Foliage::Layers { low, high, least: wide("min_width", 1), slope: (slope("rise", 1).clamp(0, 16), slope("run", 2).max(1)), corners })
        }
        "acacia_canopy" => placer(wide("canopy_size", 2).max(1) - 1, 0, Foliage::Acacia),
        "fancy_canopy" => {
            let high = int_or(v, "height", 4).clamp(1, HIGH);
            placer(wide("radius", 3).max(1) - 1, high, Foliage::Fancy(high))
        }
        "mega_canopy" => {
            // (The highest layer is as wide as the trunk and this.)
            let high = match tall(v, "canopy_height") {
                IntP::Uniform(low, high) => IntP::Uniform(low - 1, high - 1),
                high => IntP::Const(high.min_inclusive() - 1),
            };
            placer(wide("base_radius", 2) + int_or(v, "core_width", 1).clamp(1, 2) - 2, 0, Foliage::Round(high))
        }
        "mega_pine_canopy" => {
            placer(wide("base_radius", 0), 0, Foliage::MegaPine(tall(v, "canopy_height"), float_or(v, "radius_step_modifier", 3.5).clamp(0.0, WIDE as f32)))
        }
        "pine_canopy" => placer(wide("base_radius", 1), 1, Foliage::Pine(tall(v, "canopy_height"))),
        "roofed_canopy" => placer((wide("outer_radius", 2) - 2).max(0), 0, Foliage::DarkOak),
        "spruce_canopy" => FoliagePlacer {
            radius: range(v.get("max_radius"), 2, [0, WIDE]),
            offset: range(v.get("upper_offset"), 0, [0, 16]),
            kind: Foliage::Spruce(range(v.get("lower_offset"), 1, [0, HIGH])),
        },
        "random_spread_canopy" | "mangrove_canopy" => FoliagePlacer {
            radius: range(v.get("canopy_radius"), 3, [1, WIDE]),
            offset: IntP::Const(0),
            kind: Foliage::RandomSpread(tall(v, "canopy_height"), int_or(v, "leaf_placement_attempts", 50).clamp(0, 512)),
        },
        "cherry_canopy" => FoliagePlacer {
            radius: range(v.get("radius"), 4, [3, WIDE]),
            offset: IntP::Const(0),
            kind: Foliage::Cherry {
                height: range(v.get("height"), 5, [4, 16]),
                wide_hole: part("wide_bottom_layer_hole_chance"),
                corner_hole: part("corner_hole_chance"),
                hanging: part("hanging_leaves_chance"),
                hanging_ext: part("hanging_leaves_extension_chance"),
            },
        },
        _ => {
            let radii: Vec<(IntP, i32)> = v.get("radius").and_then(Value::as_array).map_or_else(Vec::new, |all| {
                all.iter().map(|e| (IntP::Const(int_or(e, "value", 4).clamp(3, WIDE)), int_or(e, "weight", 1).clamp(1, 10_000))).collect()
            });
            let total = radii.iter().map(|e| e.1).sum();
            FoliagePlacer {
                radius: if radii.is_empty() { range(v.get("radius"), 4, [3, WIDE]) } else { IntP::Weighted(radii, total) },
                offset: IntP::Const(0),
                kind: Foliage::Poplar { height: tall(v, "height"), side_hole: float_or(v, "side_hole_chance", 0.0) },
            }
        }
    };
    Ok((placer, if v.get("leaf_blocks").is_some() { leaves(v)? } else { simple(v, "leaf_block")? }))
}

impl Hangs {
    /// `trunk_decoration`, `canopy_decoration`
    fn read(v: Option<&Value>) -> R<Option<Hangs>> {
        let Some(v) = v else { return Ok(None) };
        let of = match (v.get("decoration_blocks_sequence").and_then(Value::as_array), v.get("decoration_block")) {
            // (Here the end of the range counts.)
            (Some(all), _) => {
                let count = |v: &Value| match range(v.get("count"), 1, [0, 64]) {
                    IntP::Uniform(low, high) => IntP::Uniform(low, high + 1),
                    one => IntP::Uniform(
                        one.min_inclusive(),
                        v.get("count").map_or(1, |c| int_or(c, "range_max", one.min_inclusive())).clamp(one.min_inclusive(), 64),
                    ),
                };
                all.iter().map(|v| Ok((block(field(v, "block")?)?, count(v)))).collect::<R<Vec<_>>>()?
            }
            (None, Some(one)) => vec![(block(one)?, IntP::Const(int_or(v, "num_steps", 0).clamp(0, 64) + 1))],
            _ => return Ok(None),
        };
        let way = match v.get("step_direction").and_then(Value::as_str) {
            Some("up") => Way::Up,
            Some("out" | "away") => Way::Out,
            _ => Way::Down,
        };
        Ok(Some(Hangs { chance: chance(v.get("decoration_chance"), 0.0), of, way }))
    }

    fn put(&self, l: &mut Region, r: &mut Random, on: &[P], out: &mut DecoSet) {
        for &p in on {
            for d in Dir::HORIZONTAL {
                if r.next_float() >= self.chance {
                    continue;
                }
                let mut at = p.rel(d);
                'hangs: for (s, count) in &self.of {
                    let s = leaning(*s, d.opposite());
                    for _ in 0..count.sample(r) {
                        if !l.is_air(at) {
                            break 'hangs;
                        }
                        out.set(l, at, s);
                        at = match self.way {
                            Way::Down => at.below(),
                            Way::Up => at.above(),
                            Way::Out => at.rel(d),
                        };
                    }
                }
            }
        }
    }
}

impl Base {
    fn read(v: &Value) -> R<Option<Base>> {
        let Some(of) = v.get("base_block") else { return Ok(None) };
        let first = of.get(0).unwrap_or(of);
        let around = v.get("base_cluster").map(|c| {
            let over = Kinds::of(c, "may_replace").unwrap_or_default();
            (over, int_or(c, "num_clusters", 1).clamp(0, 64), int_or(c, "cluster_radius", 1).clamp(0, 8))
        });
        Ok(Some(Base { of: block(first)?, fine: Kinds::read(of), around }))
    }

    /// Patches of it on the ground around a tree.
    fn spread(&self, l: &mut Region, r: &mut Random, o: P) {
        let Some((over, patches, far)) = &self.around else { return };
        for _ in 0..*patches {
            let at = o.offset(r.next_int_bound(8) - 3, 0, r.next_int_bound(8) - 3);
            for x in -far..=*far {
                for z in -far..=*far {
                    if x.abs() == *far && z.abs() == *far && *far > 0 {
                        continue;
                    }
                    let ground = (-3..=2).rev().map(|y| at.offset(x, y, z)).find(|&p| !l.is_air(p));
                    if let Some(p) = ground.filter(|&p| over.has(l.get(p))) {
                        l.set3(p, self.of);
                    }
                }
            }
        }
    }
}

fn trunk(name: &str, v: &Value, through: &Value) -> R<(TrunkPlacer, Size)> {
    let boughs = v.get("branches");
    let layers = |limit, [lower, upper]: [i32; 2]| Size { limit, upper_limit: 1, lower, middle: upper, upper, three: false, min_clipped: None };
    let of = |v: Option<&Value>, key: &str, usual: i32, most: i32| range(v.and_then(|v| v.get(key)), usual, [0, most]);
    let (kind, [base, rand_a, rand_b], size) = match name {
        "trunk" => {
            let high = tall(v, "trunk_height");
            let more = range(v.get("height_modifier"), 0, [-HIGH, HIGH]);
            let wide = |of: &IntP| of.max_inclusive() - of.min_inclusive();
            let base = (high.min_inclusive() + more.min_inclusive()).max(1);
            // (A bush has a trunk of one block, and grows between others.)
            let bush = high.max_inclusive() == 1;
            (Trunk::Straight(IntP::Const(1)), [base, wide(&high), wide(&more)], layers(if bush { 0 } else { 1 }, if bush { [0, 0] } else { [0, 1] }))
        }
        "acacia_trunk" => {
            let lean = v.get("trunk_lean");
            let bough = boughs.map(|b| range(b.get("branch_length"), 2, [1, HIGH]));
            let thick = int_or(v, "trunk_width", 1) > 1;
            // (Where a thin one leans is counted from its highest block.)
            let lean = Lean {
                below: of(lean, "lean_height", 0, HIGH),
                steps: of(lean, "lean_steps", 0, 8),
                boughs: odds(boughs.and_then(|b| b.get("branch_chance"))),
                under: of(boughs, "branch_position", 1, HIGH),
            };
            let size = Size { limit: 1, upper_limit: 1, lower: 0, middle: 1, upper: 2, three: true, min_clipped: None };
            if thick { (Trunk::DarkOak { lean, bough }, height(v), size) } else { (Trunk::Forking { lean, bough }, height(v), layers(1, [0, 2])) }
        }
        "mega_trunk" => {
            let factor =
                |key: &str, usual: f32| boughs.and_then(|b| b.get("branch_altitude_factor")).map_or(usual, |f| float_or(f, key, usual)).clamp(0.0, 1.0);
            let kind = match boughs {
                Some(b) => Trunk::MegaJungle(Boughs {
                    long: int_or(b, "branch_length", 5).clamp(1, WIDE),
                    slope: float_or(b, "branch_slope", 0.5).clamp(0.0, 1.0),
                    apart: range(b.get("branch_interval"), 2, [1, HIGH]),
                    from: factor("min", 0.5),
                    to: factor("max", 1.0),
                }),
                None => match range(v.get("trunk_width"), 2, [1, 8]) {
                    IntP::Const(2) => Trunk::Giant,
                    wide => Trunk::Straight(wide),
                },
            };
            (kind, height(v), layers(1, [1, 2]))
        }
        "fancy_trunk" => {
            let high = field(v, "trunk_height")?;
            // (Two more than Java counts.)
            let more = int_or(high, "variance", 12).clamp(1, HIGH) - 1;
            (Trunk::Fancy, [(int_or(high, "base", 5).clamp(3, HIGH) - 2), more, 0], Size { min_clipped: Some(4), ..layers(0, [0, 0]) })
        }
        "cherry_trunk" => {
            let weights = boughs.and_then(|b| b.get("tree_type_weights"));
            let weight = |key: &str| weights.map_or(1, |w| int_or(w, key, 0)).clamp(0, 10_000);
            let all = [weight("one_branch"), weight("two_branches"), weight("two_branches_and_trunk")];
            let count = match all.iter().sum() {
                0 => IntP::Const(1),
                total => IntP::Weighted(all.into_iter().zip(1..).map(|(w, n)| (IntP::Const(n), w)).collect(), total),
            };
            let from = |key: &str, usual: i32| range(boughs.and_then(|b| b.get(key)), usual, [-HIGH, HIGH]);
            let start = from("branch_start_offset_from_top", -4);
            // (Two of them never begin at the same height, so there must be two to choose from.)
            let (low, high) = (start.min_inclusive().min(-1), start.max_inclusive().min(0));
            let kind = Trunk::Cherry {
                count,
                horizontal: range(boughs.and_then(|b| b.get("branch_horizontal_length")), 3, [1, WIDE]),
                start: (low.min(high - 1), high),
                end: from("branch_end_offset_from_top", -1),
            };
            let [base, a, b] = height(v);
            (kind, [base.max(2), a, b], layers(1, [0, 2]))
        }
        "mangrove_trunk" => {
            let high = field(v, "trunk_height")?;
            let kind = Trunk::Upwards {
                steps: of(boughs, "branch_steps", 1, HIGH),
                chance: chance(boughs.and_then(|b| b.get("branch_chance")), 0.0),
                length: of(boughs, "branch_length", 0, WIDE),
                through: BlockSet::parse(through)?,
            };
            let more = |key: &str| int_or(high, key, 0).clamp(0, HIGH / 2);
            (kind, [int_or(high, "base", 2).clamp(1, HIGH), more("height_rand_a"), more("height_rand_b")], layers(2, [0, 2]))
        }
        _ => {
            let high = tall(v, "trunk_height");
            let kind = Trunk::Poplar {
                above: of(Some(v), "remaining_trunk_height_above_branches", 1, HIGH),
                amount: of(Some(v), "amount_of_foliage_support_branches", 0, 16),
            };
            (kind, [high.min_inclusive(), high.max_inclusive() - high.min_inclusive(), 0], layers(1, [0, 1]))
        }
    };
    Ok((TrunkPlacer { base, rand_a, rand_b, kind, only: None }, size))
}

fn roots(v: &Value) -> R<Roots> {
    let above = v.get("above_root");
    Ok(Roots {
        offset_y: range(v.get("y_offset"), 1, [0, 16]),
        provider: simple(v, "root_block")?,
        above: match above.and_then(|a| a.get("above_root_block")) {
            Some(b) => Some((Arc::new(StateP::Simple(block(b)?)), chance(above.and_then(|a| a.get("above_root_chance")), 0.0))),
            None => None,
        },
        through: BlockSet::parse(&Kinds::of(v, "roots_may_grow_through").unwrap_or_default().names())?,
        muddy_in: BlockSet::parse(&Kinds::of(v, "mud_block").unwrap_or_default().names())?,
        muddy: simple(v, "muddy_root_block")?,
        max_width: int_or(v, "max_root_width", 8).clamp(1, WIDE),
        max_length: int_or(v, "max_root_length", 15).clamp(1, 64),
        skew: 0.2,
    })
}

impl AddonTree {
    pub(in super::super) fn read(v: &Value) -> R<AddonTree> {
        let (name, of) = one_of(v, &TRUNKS).ok_or("the tree has no trunk")?;
        let log = simple(of, "trunk_block")?;
        let deep = match of.get("can_be_submerged") {
            Some(Value::Bool(true)) => HIGH,
            Some(limit @ Value::Object(_)) => int_or(limit, "max_depth", 0).clamp(0, HIGH),
            _ => 0,
        };
        let only = Kinds::of(v, "may_replace").map(|kinds| kinds.and(&["air", "cave_air", "void_air"]).and(if deep > 0 { &["water"] } else { &[] }));
        let through = Kinds::of(v, "may_grow_through").unwrap_or_default();
        let mut crown_hangs = None;
        let kind = if name == "fallen_trunk" {
            Kind::Fallen {
                log: block(field(of, "trunk_block")?)?,
                stump: range(of.get("stump_height"), 1, [0, HIGH]),
                long: range(of.get("log_length"), 4, [1, WIDE]),
                more: range(of.get("height_modifier"), 0, [-WIDE, WIDE]),
                room: only,
            }
        } else {
            let (crown_name, crown_of) = one_of(v, &CROWNS).ok_or("the tree has no canopy")?;
            crown_hangs = Hangs::read(crown_of.get("canopy_decoration"))?;
            let (foliage_placer, foliage) = crown(crown_name, crown_of)?;
            let (mut trunk_placer, size) = trunk(name, of, &through.names())?;
            // (Trees also grow through what they may only pass.)
            trunk_placer.only = only.map(|kinds| kinds.with(through));
            let own = of.get("branches").and_then(|b| b.get("branch_canopy")).and_then(|c| one_of(c, &CROWNS));
            let boughs = match own {
                Some((own, of)) => {
                    let (foliage_placer, foliage) = crown(own, of)?;
                    let bare = TrunkPlacer { base: 0, rand_a: 0, rand_b: 0, kind: Trunk::Giant, only: trunk_placer.only.clone() };
                    let none = Size { limit: 0, upper_limit: 0, lower: 0, middle: 0, upper: 0, three: false, min_clipped: None };
                    Some(Box::new(Tree::of(log.clone(), bare, foliage, foliage_placer, none)))
                }
                None => None,
            };
            let mut tree = Tree::of(log, trunk_placer, foliage, foliage_placer, size);
            tree.boughs = boughs;
            tree.roots = v.get("mangrove_roots").map(roots).transpose()?;
            Kind::Stands(tree)
        };
        Ok(AddonTree {
            kind,
            on: Kinds::of(v, "may_grow_on"),
            deep,
            base: Base::read(v)?,
            trunk: Hangs::read(of.get("trunk_decoration"))?,
            crown: crown_hangs,
            logs: of.get("log_decoration_feature").map(Part::named).transpose()?,
        })
    }

    /// Where the next feature goes on: over the trunk.
    pub(in super::super) fn put(&self, cx: &mut Cx, p: P) -> Option<P> {
        let mut o = p;
        while cx.l.fluid(o.below()).is_water() && p.y - o.y <= self.deep {
            o = o.below();
        }
        if (0..=self.deep).all(|n| cx.l.fluid(o.above_n(n)).is_water()) {
            return None;
        }
        let under = cx.l.get(o.below());
        if self.on.as_ref().map_or(is_air(under), |on| !on.has(under)) {
            return None;
        }
        let (high, logs) = match &self.kind {
            Kind::Stands(tree) => {
                let mut logs = Vec::new();
                let grown = {
                    let logs = std::cell::RefCell::new(&mut logs);
                    let hang = |l: &mut Region, r: &mut Random, c: &Ctx, out: &mut DecoSet| {
                        let trunk: Vec<P> = c.logs.iter().copied().filter(|q| q.y >= o.y).collect();
                        if let Some(hangs) = &self.trunk {
                            hangs.put(l, r, &trunk, out);
                        }
                        if let Some(hangs) = &self.crown {
                            hangs.put(l, r, &c.leaves, out);
                        }
                        **logs.borrow_mut() = trunk;
                    };
                    tree.grow(cx.l, cx.r, o, Some(&hang))?
                };
                self.lay(cx, &logs, o);
                (grown, logs)
            }
            Kind::Fallen { log, stump, long, more, room } => {
                let logs = self.fall(cx, o, *log, [stump, long, more], room.as_ref())?;
                (1, logs)
            }
        };
        if let Some(part) = &self.logs {
            for log in logs {
                part.put(cx, log);
            }
        }
        Some(o.above_n(high))
    }

    /// The ground under the trunk, and around it.
    fn lay(&self, cx: &mut Cx, logs: &[P], o: P) {
        let Some(base) = &self.base else { return };
        for p in logs.iter().filter(|p| p.y == o.y).map(|p| p.below()) {
            let s = cx.l.get(p);
            if !base.fine.has(s) && is_solid(s) {
                cx.l.set3(p, base.of);
            }
        }
        base.spread(cx.l, cx.r, o);
    }

    /// A stump, and the trunk that lies near it, if there is room for it.
    fn fall(&self, cx: &mut Cx, o: P, log: u16, [stump, long, more]: [&IntP; 3], room: Option<&Kinds>) -> Option<Vec<P>> {
        let free = |l: &Region, p: P| room.map_or_else(|| valid_tree_pos(l, p), |room| room.has(l.get(p)));
        if !free(cx.l, o) {
            return None;
        }
        let high = stump.sample(cx.r);
        let long = (long.sample(cx.r) + more.sample(cx.r)).clamp(1, WIDE);
        let mut all: Vec<P> = (0..high).map(|n| o.above_n(n)).take_while(|&p| free(cx.l, p)).collect();
        for &p in &all {
            cx.l.set3(p, log);
        }
        self.lay(cx, &all, o);
        let dir = Dir::random_horizontal(cx.r);
        let far = if high > 0 { 2 + cx.r.next_int_bound(2) } else { 0 };
        let at = o.rel_n(dir, far);
        let holds = |l: &Region, p: P| facts().sturdy(l.get(p.below()), Dir::Up);
        let start = (-4..=1).rev().map(|y| at.offset(0, y, 0)).find(|&p| free(cx.l, p) && holds(cx.l, p));
        let lies = start.map(|start| (0..long).map(|n| start.rel_n(dir, n)).collect::<Vec<_>>());
        let fits = |ps: &Vec<P>| {
            let hollow = ps.iter().filter(|&&p| !holds(cx.l, p)).count();
            hollow <= 2 && ps.iter().all(|&p| free(cx.l, p))
        };
        if let Some(lies) = lies.filter(fits) {
            let s = if registry().values(log, "axis").is_empty() { log } else { with_prop(log, "axis", axis_name(dir)) };
            for &p in &lies {
                cx.l.set3(p, s);
            }
            all.extend(lies);
        }
        if let Some(hangs) = &self.trunk {
            hangs.put(cx.l, cx.r, &all, &mut DecoSet(None));
        }
        if all.is_empty() { None } else { Some(all) }
    }
}

impl Tree {
    fn of(trunk: Arc<StateP>, trunk_placer: TrunkPlacer, foliage: Arc<StateP>, foliage_placer: FoliagePlacer, size: Size) -> Tree {
        Tree {
            trunk,
            trunk_placer,
            foliage,
            foliage_placer,
            roots: None,
            size,
            decorators: Vec::new(),
            ignore_vines: true,
            below: Arc::new(StateP::RuleBased(None, Vec::new())),
            boughs: None,
        }
    }
}
