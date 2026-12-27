//! Sculk patches: `SculkPatchFeature` driving a world generation `SculkSpreader` with the
//! sculk and sculk vein charge behaviours.

use super::super::rand::Random;
use super::basic::{between_closed, can_attach_to};
use super::cave::{Multiface, has_face};
use super::level::*;
use super::predicate::*;
use super::{Feature, Features, Place};
use crate::data::reloaded::Reloaded;
use crate::data::items::Bits;
use serde_json::Value;
use std::sync::Arc;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    Ok(Some(match t {
        "sculk_patch" => Arc::new(SculkPatch {
            charges: int(v, "charge_count")?,
            amount: int(v, "amount_per_charge")?,
            attempts: int(v, "spread_attempts")?,
            growth_rounds: int(v, "growth_rounds")?,
            spread_rounds: int(v, "spread_rounds")?,
        }),
        _ => return Ok(None),
    }))
}

struct S {
    sculk: u16,
    vein: u16,
    s_sculk: u16,
    s_vein: u16,
    s_sensor: u16,
    s_shrieker: u16,
    replaceable: &'static Bits,
    replaceable_wg: &'static Bits,
    inhibitors: &'static Bits,
}

fn s() -> &'static S {
    static X: Reloaded<S> = Reloaded::new();
    X.get_or_init(|| S {
        sculk: block_index("sculk"),
        vein: block_index("sculk_vein"),
        s_sculk: default_state("sculk"),
        s_vein: default_state("sculk_vein"),
        s_sensor: default_state("sculk_sensor"),
        s_shrieker: default_state("sculk_shrieker"),
        replaceable: tag("sculk_replaceable"),
        replaceable_wg: tag("sculk_replaceable_world_gen"),
        inhibitors: tag("sculk_growth_inhibitors"),
    })
}

fn vein() -> Multiface {
    Multiface { block: s().vein, sculk: true }
}

/// World generation spreader settings (`SculkSpreader.createWorldGenSpreader`).
const GROWTH_COST: i32 = 50;
const NO_GROWTH_RADIUS: i32 = 1;
const CHARGE_DECAY: i32 = 5;
const ADDITIONAL_DECAY: i32 = 10;

#[derive(Clone, Copy, PartialEq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

fn behaviour(st: u16) -> Behaviour {
    let k = block_of(st);
    if k == s().sculk {
        Behaviour::Sculk
    } else if k == s().vein {
        Behaviour::Vein
    } else {
        Behaviour::Default
    }
}

struct Cursor {
    pos: P,
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    /// `facings`: None until the cursor sits on a sculk block; then the vein faces (empty
    /// for a sculk block).
    facings: Option<Vec<Dir>>,
}

/// The blocks around one, but for the corners, in vanilla's order: as numbers of `Region::around`.
const NEIGHBOURS: [u8; 18] = {
    let (mut out, mut n, mut i) = ([0; 18], 0, 0);
    // (`betweenClosed` goes along X first, then Y, then Z.)
    while i < 27 {
        let (x, y, z) = (i % 3, i / 3 % 3, i / 9);
        if (x == 1 || y == 1 || z == 1) && i != 13 {
            out[n] = (x * 9 + y * 3 + z) as u8;
            n += 1;
        }
        i += 1;
    }
    out
};

/// `SculkVeinBlock.regrow`.
fn regrow(l: &mut Region, p: P, existing: u16, faces: &[Dir]) -> bool {
    let mut ns = s().s_vein;
    let mut any = false;
    for &f in faces {
        if can_attach_to(l, p, f) {
            ns = with_prop(ns, f.name(), "true");
            any = true;
        }
    }
    if !any {
        return false;
    }
    if !facts().fluid(existing).is_empty() {
        ns = with_prop(ns, "waterlogged", "true");
    }
    l.set3(p, ns);
    true
}

fn attempt_spread_vein(l: &mut Region, p: P, st: u16, facings: Option<&[Dir]>, b: Behaviour) -> bool {
    let mf = vein();
    match (b, facings) {
        (Behaviour::Default, None) => {
            let cur = l.get(p);
            mf.spread_all(l, cur, p, true, true) > 0
        }
        (Behaviour::Default, Some(f)) if !f.is_empty() => {
            if !is_air(st) && !facts().fluid(st).is_source_of(FLUID_WATER) {
                false
            } else {
                regrow(l, p, st, f)
            }
        }
        _ => mf.spread_all(l, st, p, true, false) > 0,
    }
}

/// `SculkVeinBlock.onDischarged`.
fn vein_discharged(l: &mut Region, mut st: u16, p: P) {
    if block_of(st) != s().vein {
        return;
    }
    for d in Dir::ALL {
        if has_face(st, d) && l.is(p.rel(d), s().sculk) {
            st = with_prop(st, d.name(), "false");
        }
    }
    if !Dir::ALL.iter().any(|&d| has_face(st, d)) {
        st = if l.fluid(p).is_empty() { blocks().s_air } else { blocks().s_water };
    }
    l.set3(p, st);
}

fn discharged(l: &mut Region, b: Behaviour, st: u16, p: P) {
    if b == Behaviour::Vein {
        vein_discharged(l, st, p);
    }
}

/// `SculkBlock.canPlaceGrowth`.
fn can_place_growth(l: &Region, p: P) -> bool {
    let above = l.get(p.above());
    if !(is_air(above) || block_of(above) == blocks().water && facts().fluid(above).is_source_of(FLUID_WATER)) {
        return false;
    }
    let mut n = 0;
    for q in between_closed(p.offset(-4, 0, -4), p.offset(4, 2, 4)) {
        if in_tag(l.get(q), s().inhibitors) {
            n += 1;
            if n >= 3 {
                return false;
            }
        }
    }
    true
}

fn sculk_use_charge(c: &Cursor, l: &mut Region, origin: P, r: &mut Random) -> i32 {
    let charge = c.charge;
    if charge == 0 || r.next_int_bound(CHARGE_DECAY) != 0 {
        return charge;
    }
    let cp = c.pos;
    let close = (cp.dist_sqr(origin)) < (NO_GROWTH_RADIUS * NO_GROWTH_RADIUS) as f64;
    if !close && can_place_growth(l, cp) {
        if r.next_int_bound(GROWTH_COST) < charge {
            let gp = cp.above();
            let mut gs = if r.next_int_bound(11) == 0 { with_prop(s().s_shrieker, "can_summon", "true") } else { s().s_sensor };
            if has_prop(gs, "waterlogged") && !l.fluid(gp).is_empty() {
                gs = with_prop(gs, "waterlogged", "true");
            }
            l.set3(gp, gs);
        }
        return (charge - GROWTH_COST).max(0);
    }
    if r.next_int_bound(ADDITIONAL_DECAY) != 0 {
        return charge;
    }
    let penalty = if close {
        1
    } else {
        let d = cp.dist_sqr(origin).sqrt() as f32 - NO_GROWTH_RADIUS as f32;
        let outer = d * d;
        let max_reach = (24 - NO_GROWTH_RADIUS) * (24 - NO_GROWTH_RADIUS);
        let factor = (outer / max_reach as f32).min(1.0);
        ((charge as f32 * factor * 0.5) as i32).max(1)
    };
    charge - penalty
}

/// `SculkVeinBlock.attemptPlaceSculk`.
fn place_sculk(l: &mut Region, p: P, r: &mut Random) -> bool {
    let st = l.get(p);
    let mut dirs = Dir::ALL;
    shuffle(&mut dirs, r);
    for support in dirs {
        if !has_face(st, support) {
            continue;
        }
        let sp = p.rel(support);
        if in_tag(l.get(sp), s().replaceable_wg) {
            l.set3(sp, s().s_sculk);
            vein().spread_all(l, s().s_sculk, sp, true, false);
            let skip = support.opposite();
            for d in Dir::ALL {
                if d != skip {
                    let vp = sp.rel(d);
                    let vs = l.get(vp);
                    if block_of(vs) == s().vein {
                        vein_discharged(l, vs, vp);
                    }
                }
            }
            return true;
        }
    }
    false
}

fn use_charge(b: Behaviour, c: &Cursor, l: &mut Region, origin: P, r: &mut Random, spread_veins: bool) -> i32 {
    match b {
        Behaviour::Default => {
            if c.decay_delay > 0 {
                c.charge
            } else {
                0
            }
        }
        Behaviour::Sculk => sculk_use_charge(c, l, origin, r),
        Behaviour::Vein => {
            if spread_veins && place_sculk(l, c.pos, r) {
                c.charge - 1
            } else if r.next_int_bound(CHARGE_DECAY) == 0 {
                (c.charge as f32 * 0.5).floor() as i32
            } else {
                c.charge
            }
        }
    }
}

/// `SculkVeinBlock.hasSubstrateAccess`.
fn substrate_access(l: &Region, st: u16, p: P) -> bool {
    block_of(st) == s().vein && Dir::ALL.iter().any(|&d| has_face(st, d) && in_tag(l.get(p.rel(d)), s().replaceable))
}

fn unobstructed(l: &Region, from: P, d: Dir) -> bool {
    !l.sturdy(from.rel(d), d.opposite())
}

fn movement_unobstructed(l: &Region, from: P, to: P) -> bool {
    if from.manhattan(to) == 1 {
        return true;
    }
    let d = to.sub(from);
    let dx = if d.x < 0 { Dir::West } else { Dir::East };
    let dy = if d.y < 0 { Dir::Down } else { Dir::Up };
    let dz = if d.z < 0 { Dir::North } else { Dir::South };
    if d.x == 0 {
        unobstructed(l, from, dy) || unobstructed(l, from, dz)
    } else if d.y == 0 {
        unobstructed(l, from, dx) || unobstructed(l, from, dz)
    } else {
        unobstructed(l, from, dx) || unobstructed(l, from, dy)
    }
}

fn movement_pos(l: &Region, p: P, r: &mut Random, origin: P) -> Option<P> {
    let mut order = NEIGHBOURS;
    shuffle(&mut order, r);
    let around = l.around(p);
    let mut target = p;
    for i in order {
        let st = around[i as usize];
        if behaviour(st) == Behaviour::Default {
            continue;
        }
        let i = i as i32;
        let n = p.offset(i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1);
        let (dx, dz) = (origin.x - n.x, origin.z - n.z);
        if dx * dx + dz * dz <= 144 && movement_unobstructed(l, p, n) {
            target = n;
            if substrate_access(l, st, n) {
                break;
            }
        }
    }
    if target == p { None } else { Some(target) }
}

impl Cursor {
    fn update(&mut self, l: &mut Region, origin: P, r: &mut Random, spread_veins: bool) {
        if self.charge <= 0 {
            return;
        }
        if self.update_delay > 0 {
            self.update_delay -= 1;
            return;
        }
        let mut st = l.get(self.pos);
        let mut b = behaviour(st);
        if spread_veins && attempt_spread_vein(l, self.pos, st, self.facings.as_deref(), b) && b != Behaviour::Sculk {
            st = l.get(self.pos);
            b = behaviour(st);
        }
        self.charge = use_charge(b, self, l, origin, r, spread_veins);
        if self.charge <= 0 {
            discharged(l, b, st, self.pos);
            return;
        }
        match movement_pos(l, self.pos, r, origin) {
            Some(t) => {
                discharged(l, b, st, self.pos);
                self.pos = t;
                st = l.get(t);
            }
            None => {
                discharged(l, b, st, self.pos);
                self.charge = 0;
                return;
            }
        }
        if behaviour(st) != Behaviour::Default {
            self.facings = Some(if block_of(st) == s().vein { Dir::ALL.into_iter().filter(|&d| has_face(st, d)).collect() } else { Vec::new() });
        }
        self.decay_delay = if b == Behaviour::Default { (self.decay_delay - 1).max(0) } else { 1 };
        self.update_delay = 1;
    }
}

struct SculkPatch {
    charges: i32,
    amount: i32,
    attempts: i32,
    growth_rounds: i32,
    spread_rounds: i32,
}

impl SculkPatch {
    fn can_spread_from(l: &Region, o: P) -> bool {
        let st = l.get(o);
        if behaviour(st) != Behaviour::Default {
            return true;
        }
        if !is_air(st) && !(block_of(st) == blocks().water && facts().fluid(st).source) {
            return false;
        }
        Dir::ALL.iter().any(|&d| facts().collision_full_block(l.get(o.rel(d))))
    }
}

impl Place for SculkPatch {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        if !Self::can_spread_from(l, o) {
            return false;
        }
        let mut cursors: Vec<Cursor> = Vec::new();
        for round in 0..self.spread_rounds + self.growth_rounds {
            for _ in 0..self.charges {
                let mut charge = self.amount;
                while charge > 0 {
                    let c = charge.min(1000);
                    if cursors.len() < 32 {
                        cursors.push(Cursor { pos: o, charge: c, update_delay: 0, decay_delay: 1, facings: None });
                    }
                    charge -= c;
                }
            }
            let spread_veins = round < self.spread_rounds;
            for _ in 0..self.attempts {
                if cursors.is_empty() {
                    break;
                }
                for c in cursors.iter_mut() {
                    c.update(l, o, r, spread_veins);
                }
                cursors.retain(|c| c.charge > 0);
            }
            cursors.clear();
        }
        true
    }
}
