//! Lumps of stone in beds, one on another (`flint:layered_ore`), for plugins
//! (`plugin::land`). Vanilla has no such feature.
//!
//! A lump is a ball with a ragged rim. Its beds lie level, more or less at a slant, or stand on
//! end, and which bed comes next is chance.

use super::basic::raw;
use super::level::*;
use super::predicate::*;
use super::{Feature, Features, Place, pick_weighted};
use crate::world::worldgen::rand::Random;
use serde_json::Value;
use std::sync::Arc;

pub fn parse(t: &str, v: &Value) -> R<Option<Arc<Feature>>> {
    if t != "flint:layered_ore" {
        return Ok(None);
    }
    let list = |v: &Value, k: &'static str| -> R<Vec<Value>> { Ok(field(v, k)?.as_array().ok_or(k)?.clone()) };
    let within = list(v, "within")?.iter().map(RuleTest::parse).collect::<R<_>>()?;
    let beds: Vec<(Arc<Bed>, i32)> = list(v, "beds")?
        .iter()
        .map(|b| {
            let blocks = list(b, "blocks")?
                .iter()
                .map(|b| {
                    let instead =
                        list(b, "instead")?.iter().map(|e| Ok((RuleTest::parse(field(e, "target")?)?, parse_state(field(e, "state")?)?))).collect::<R<_>>()?;
                    Ok(BedBlock { state: b.get("state").map(parse_state).transpose()?, instead })
                })
                .collect::<R<Vec<_>>>()?;
            let (thinnest, thickest) = (int(b, "thinnest")?, int(b, "thickest")?);
            if blocks.is_empty() || thinnest < 1 || thinnest > thickest {
                return Err("a bed is one block thick at least, and made of something".into());
            }
            Ok((Arc::new(Bed { blocks, thinnest, thickest }), int(b, "weight")?.max(1)))
        })
        .collect::<R<_>>()?;
    let size = int(v, "size")?;
    if beds.is_empty() || !(1..=32).contains(&size) {
        return Err("a lump has beds, and is 1 to 32 blocks wide".into());
    }
    Ok(Some(Arc::new(Layered { within, beds, size })))
}

struct BedBlock {
    /// None: the stone that is there.
    state: Option<u16>,
    /// What comes in its place in other stone.
    instead: Vec<(RuleTest, u16)>,
}

struct Bed {
    blocks: Vec<BedBlock>,
    thinnest: i32,
    thickest: i32,
}

struct Layered {
    /// The stone it takes the place of.
    within: Vec<RuleTest>,
    beds: Vec<(Arc<Bed>, i32)>,
    /// How far it goes from end to end.
    size: i32,
}

impl Layered {
    /// The beds from one end of a lump to the other, a block thick each, with how far out they
    /// reach (of the lump's radius).
    fn pile(&self, r: &mut Random, high: usize) -> Vec<(Arc<Bed>, f64)> {
        let mut pile: Vec<(Arc<Bed>, f64)> = Vec::with_capacity(high);
        while pile.len() < high {
            let last = pile.last().map(|(b, _)| b.clone());
            let others: Vec<(Arc<Bed>, i32)> =
                self.beds.iter().filter(|(b, _)| self.beds.len() == 1 || last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, b))).cloned().collect();
            let Some(bed) = pick_weighted(&others, r).cloned() else { break };
            let reach = 0.75 + r.next_float() as f64 * 0.25;
            for _ in 0..r.next_int_between(bed.thinnest, bed.thickest) {
                pile.push((bed.clone(), reach));
            }
        }
        pile
    }
}

impl Place for Layered {
    fn place(&self, _: &Features, l: &mut Region, r: &mut Random, o: P) -> bool {
        // Under the ground, not in the sea or the air over it.
        if o.y >= l.height_at(Hm::OceanFloorWg, o.x, o.z) {
            return false;
        }
        // Which way is up for the beds: one time in four they stand on end.
        let slant = [r.next_float() as f64 * 1.5 - 0.75, r.next_float() as f64 * 1.5 - 0.75];
        let up = match r.next_int_bound(8) {
            0 => [1.0, slant[0], slant[1]],
            1 => [slant[0], slant[1], 1.0],
            _ => [slant[0], 1.0, slant[1]],
        };
        let long = up.iter().map(|a| a * a).sum::<f64>().sqrt();
        let radius = self.size as f64 / 2.0;
        let pile = self.pile(r, self.size as usize + 1);
        let half = self.size / 2;
        let mut any = false;
        for p in super::basic::between_closed(P::new(o.x - half, o.y - half, o.z - half), P::new(o.x + half, o.y + half, o.z + half)) {
            let d = [(p.x - o.x) as f64, (p.y - o.y) as f64, (p.z - o.z) as f64];
            let far = d.iter().map(|a| a * a).sum::<f64>();
            if far > radius * radius {
                continue;
            }
            let height = d.iter().zip(up).map(|(a, b)| a * b).sum::<f64>() / long + radius;
            let Some((bed, reach)) = pile.get(height as usize) else { continue };
            if far > radius * radius * reach * reach || l.is_outside_build_height(p.y) || !l.can_write(p) {
                continue;
            }
            let was = raw(l, p);
            if !self.within.iter().any(|t| t.test(was, p, r)) {
                continue;
            }
            let block = &bed.blocks[r.next_int_bound(bed.blocks.len() as i32) as usize];
            let state = block.instead.iter().find(|(t, _)| t.test(was, p, r)).map(|(_, s)| *s).or(block.state);
            if let Some(state) = state.filter(|_| l.shows(p)) {
                let (x, z) = (l.col(p.x), l.col(p.z));
                l.chunk_mut(p.x, p.z).set_raw(x, p.y, z, state);
                any = true;
            }
        }
        any
    }
}
