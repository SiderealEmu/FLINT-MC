//! Per-state facts for block behaviour (redstone, pistons, fluids, fire), dumped from vanilla
//! by `tools/extractor/BehaviorDump.java` into `src/assets/behavior.bin`.

// Facts for the pistons, fluids and fire parts of milestone 7 are loaded ahead of their users.
#![allow(dead_code)]

use std::sync::OnceLock;

static RAW: &[u8] = include_bytes!("../assets/behavior.bin");

/// Directions in vanilla `Direction` ordinal order: down, up, north, south, west, east.
pub const DOWN: u8 = 0;
pub const UP: u8 = 1;

/// Fluid kinds (the fluid registry order: empty, water, lava).
pub const EMPTY: u8 = 0;
pub const WATER: u8 = 1;
pub const LAVA: u8 = 2;
/// Those of plugins (`blocks::fluids`) follow in their order, up to `MAX_OWN` of them.
pub const FIRST_OWN: u8 = 3;
pub const MAX_OWN: usize = 64;

/// Vanilla `PushReaction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Push {
    /// Pushed and pulled.
    Normal,
    /// Pushed but never pulled (glazed terracotta).
    PushOnly,
    /// Destroyed (dropping items) when pushed.
    Destroy,
    /// Stops pistons.
    Block,
    /// Ignored when moving entities.
    Ignore,
}

#[derive(Clone, Copy, Debug, Default)]
struct State {
    /// The kind, a bit for a source, and the amount (`packed`).
    fluid: u16,
    sturdy: [u8; 3],
    flags: u8,
    instrument: u8,
    flags2: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct BlockFacts {
    ignite: u8,
    burn: u8,
    class: u8,
}

struct Table {
    states: Vec<State>,
    blocks: Vec<BlockFacts>,
}

fn packed(kind: u8, amount: u8, source: bool) -> u16 {
    (kind as u16) << 8 | (source as u16) << 4 | amount as u16
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let n = u32::from_le_bytes(RAW[0..4].try_into().unwrap()) as usize;
        let mut i = 4;
        let states = (0..n)
            .map(|_| {
                // (In the file the kind has the lower two bits, then one for a source.)
                let fluid = packed(RAW[i] & 3, RAW[i] >> 3 & 15, RAW[i] & 4 != 0);
                let s = State { fluid, sturdy: [RAW[i + 1], RAW[i + 2], RAW[i + 3]], flags: RAW[i + 4], instrument: RAW[i + 5], flags2: RAW[i + 6] };
                i += 7;
                s
            })
            .collect();
        let nb = u16::from_le_bytes([RAW[i], RAW[i + 1]]) as usize;
        i += 2;
        let mut blocks: Vec<BlockFacts> = (0..nb)
            .map(|_| {
                let b = BlockFacts { ignite: RAW[i], burn: RAW[i + 1], class: RAW[i + 2] };
                i += 3;
                b
            })
            .collect();
        // Blocks plugins add behave as their templates do. This table's block rows are in
        // the order of the blocks' state ids, so a template's row is found by its rank.
        let r = crate::data::blocks::registry();
        let mut states: Vec<State> = states;
        r.extend_forms(&mut states);
        // (All but the note a note block plays on them, which is their material's, and what
        // the lightning rod and the sculk sensor do with redstone: a plugin block gives a
        // signal only when its plugin says so, or when it is a plate or a rail as vanilla's are.)
        for s in r.vanilla_states..r.state_count() {
            if let Some(template) = r.template_of(s as u16) {
                states[s].instrument = states[template as usize].instrument;
                if r.like(s as u16).is_none() {
                    states[s].flags &= !(8 | 16);
                }
                // A board on a wall goes when a piston pushes it, as a sign there does.
                if crate::data::blocks::custom_of(s as u16).is_some_and(|c| c.shape == crate::data::blocks::Shape::Panel) {
                    states[s].flags = states[s].flags & !7 | Push::Destroy as u8;
                }
                // A comparator reads how full one that holds items is.
                if r.info(s as u16).has(crate::data::blocks::flag::BLOCK_ENTITY) {
                    states[s].flags |= 16;
                }
                // One in water holds a source of it, whatever its form.
                if r.prop(s as u16, "waterlogged") == Some("true") {
                    states[s].fluid = packed(WATER, 8, true);
                }
            }
        }
        for (k, (c, base)) in crate::data::blocks::fluids().iter().enumerate() {
            let shape = c.body().shape;
            for state in 0..c.body().states() {
                let level = shape.says(state, "level").parse().unwrap_or(0);
                states[*base as usize + state].fluid = match level {
                    _ if shape.is_deep(state) => packed(FIRST_OWN + k as u8, 8, true),
                    1..=7 => packed(FIRST_OWN + k as u8, 8 - level, false),
                    _ => packed(FIRST_OWN + k as u8, 8, false),
                };
            }
        }
        for (custom, template, _) in r.custom() {
            let rank = r.blocks[..r.vanilla_blocks].iter().filter(|b| b.base < template).count();
            let mut facts = blocks[rank];
            use crate::data::blocks::Shape;
            let shape = custom.body().shape;
            if shape.has_power() || shape.is_flat() || shape.is_hung() || shape.is_fixed() || matches!(shape, Shape::Fluid | Shape::Bed(_)) {
                // Doors, trapdoors, gates, plates, rails, ladders, lanterns, buttons and beds burn as vanilla's do, which is
                // not as planks do. A liquid goes into a bucket.
                let kin = r.like(r.block(custom.name).map_or(0, |b| b.base)).map_or(template, |like| r.block_of(like).base);
                facts = blocks[r.blocks[..r.vanilla_blocks].iter().filter(|b| b.base < kin).count()];
            }
            if custom.fireproof {
                // Neither fire nor lava takes it (`ignite`, `burn`, `ignitedByLava`).
                facts = BlockFacts { ignite: 0, burn: 0, class: facts.class & !16 };
            }
            if custom.body().wet {
                // Water flows into it, and buckets take it out again.
                facts.class |= 1 | 2;
            }
            blocks.push(facts);
        }
        Table { states, blocks }
    })
}

/// Support kinds for `isFaceSturdy`.
#[derive(Clone, Copy)]
pub enum Support {
    Full = 0,
    Center = 1,
    Rigid = 2,
}

/// Vanilla `isFaceSturdy(face, support)`; `face` in vanilla direction order.
#[inline]
pub fn sturdy(state: u16, face: u8, support: Support) -> bool {
    table().states[state as usize].sturdy[support as usize] & (1 << face) != 0
}

/// The state's fluid: (kind, amount 0..=8, source).
#[inline]
pub fn fluid(state: u16) -> (u8, u8, bool) {
    let f = table().states[state as usize].fluid;
    ((f >> 8) as u8, f as u8 & 15, f & 16 != 0)
}

#[inline]
pub fn push(state: u16) -> Push {
    match table().states[state as usize].flags & 7 {
        0 => Push::Normal,
        1 => Push::PushOnly,
        2 => Push::Destroy,
        3 => Push::Block,
        _ => Push::Ignore,
    }
}

/// The note block instrument this state gives (vanilla `NoteBlockInstrument` ordinal, the
/// same order as the note block's `instrument` property).
#[inline]
pub fn instrument(state: u16) -> u8 {
    table().states[state as usize].instrument
}

/// Vanilla `isSolid` (the legacy "solid" flag signs, banners and fluids look at).
#[inline]
pub fn solid(state: u16) -> bool {
    table().states[state as usize].flags2 & 1 != 0
}

/// Vanilla `isAir`.
#[inline]
pub fn air(state: u16) -> bool {
    table().states[state as usize].flags2 & 2 != 0
}

/// Vanilla `canBeReplaced()` (no placement context).
#[inline]
pub fn replaceable(state: u16) -> bool {
    table().states[state as usize].flags2 & 4 != 0
}

/// Vanilla `isSolidRender`.
#[inline]
pub fn solid_render(state: u16) -> bool {
    table().states[state as usize].flags2 & 8 != 0
}

/// Vanilla `liquid()` (the legacy liquid flag).
#[inline]
pub fn liquid(state: u16) -> bool {
    table().states[state as usize].flags2 & 16 != 0
}

/// Vanilla `isSignalSource` (redstone wire always says yes).
#[inline]
pub fn signal_source(state: u16) -> bool {
    table().states[state as usize].flags & 8 != 0
}

/// Vanilla `hasAnalogOutputSignal` (comparators read it).
#[inline]
pub fn analog_output(state: u16) -> bool {
    table().states[state as usize].flags & 16 != 0
}

/// The collision shape is exactly the full block.
#[inline]
pub fn full_block_shape(state: u16) -> bool {
    table().states[state as usize].flags & 32 != 0
}

/// The collision shape is empty.
#[inline]
pub fn empty_shape(state: u16) -> bool {
    table().states[state as usize].flags & 64 != 0
}

/// Per-block facts by our block index. The table is in vanilla registry order (the order of
/// the blocks' state ids), while our block indices are alphabetical.
fn block_facts(block: u16) -> Option<&'static BlockFacts> {
    static ORDER: OnceLock<Vec<u16>> = OnceLock::new();
    let order = ORDER.get_or_init(|| {
        let r = crate::data::blocks::registry();
        let mut by_base: Vec<usize> = (0..r.blocks.len()).collect();
        by_base.sort_by_key(|&i| r.blocks[i].base);
        let mut order = vec![0u16; r.blocks.len()];
        for (rank, i) in by_base.into_iter().enumerate() {
            order[i] = rank as u16;
        }
        order
    });
    table().blocks.get(*order.get(block as usize)? as usize)
}

/// Fire: how readily the block catches fire from a neighbour (0: never).
#[inline]
pub fn ignite_odds(block: u16) -> u8 {
    block_facts(block).map_or(0, |b| b.ignite)
}

/// Fire: how readily a burning block is consumed.
#[inline]
pub fn burn_odds(block: u16) -> u8 {
    block_facts(block).map_or(0, |b| b.burn)
}

/// The block holds fluids itself (vanilla `LiquidBlockContainer`: waterloggable blocks, kelp...).
#[inline]
pub fn liquid_container(block: u16) -> bool {
    block_facts(block).is_some_and(|b| b.class & 1 != 0)
}

/// Vanilla `BucketPickup`.
#[inline]
pub fn bucket_pickup(block: u16) -> bool {
    block_facts(block).is_some_and(|b| b.class & 2 != 0)
}

/// `BlockBehaviour.Properties.ignitedByLava`: lava nearby can set it on fire.
#[inline]
pub fn ignited_by_lava(block: u16) -> bool {
    block_facts(block).is_some_and(|b| b.class & 16 != 0)
}

/// Vanilla `hasDynamicShape` (shape depends on more than the state).
#[inline]
pub fn dynamic_shape(block: u16) -> bool {
    block_facts(block).is_some_and(|b| b.class & 4 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::data::generated as ids;

    #[test]
    fn facts_match_vanilla() {
        let r = registry();
        assert!(sturdy(ids::STONE, UP, Support::Full));
        assert!(full_block_shape(ids::STONE));
        assert!(empty_shape(ids::AIR));
        assert_eq!(fluid(ids::WATER), (WATER, 8, true));
        let flowing = r.state("lava", |k| (k == "level").then_some("3")).unwrap();
        assert_eq!(fluid(flowing), (LAVA, 5, false));
        let falling = r.state("water", |k| (k == "level").then_some("8")).unwrap();
        assert_eq!(fluid(falling), (WATER, 8, false));
        let wl = r.state("oak_slab", |k| (k == "waterlogged").then_some("true")).unwrap();
        assert_eq!(fluid(wl).0, WATER);
        assert_eq!(push(r.state("obsidian", |_| None).unwrap()), Push::Block);
        assert_eq!(push(r.state("torch", |_| None).unwrap()), Push::Destroy);
        assert!(signal_source(r.state("redstone_wire", |_| None).unwrap()));
        assert!(analog_output(r.state("chest", |_| None).unwrap()));
        let planks = r.block("oak_planks").unwrap();
        assert_eq!((ignite_odds(r.block_index(planks.default)), burn_odds(r.block_index(planks.default))), (5, 20));
        assert!(liquid_container(r.block_index(wl)));
        // per-block facts line up with our (alphabetical) block indices
        let idx = |n: &str| r.block_index(r.block(n).unwrap().default);
        assert!(liquid_container(idx("spruce_stairs")) && liquid_container(idx("kelp")) && !liquid_container(idx("bamboo")));
        assert!(bucket_pickup(idx("powder_snow")) && !liquid_container(idx("stone")));
        assert_eq!((ignite_odds(idx("hay_block")), burn_odds(idx("hay_block"))), (60, 20));
        assert!(dynamic_shape(idx("moving_piston")) && !dynamic_shape(idx("stone")));
        let slab_bottom = r.state("oak_slab", |_| None).unwrap();
        assert!(sturdy(slab_bottom, DOWN, Support::Full) && !sturdy(slab_bottom, UP, Support::Full));
        // Note block instruments: stone is the bass drum (1), gold blocks bells (6), heads custom.
        assert_eq!(instrument(ids::STONE), 1);
        assert_eq!(instrument(r.state("gold_block", |_| None).unwrap()), 6);
        assert_eq!(instrument(r.state("zombie_head", |_| None).unwrap()), 20);
        assert!(solid(ids::STONE) && !solid(ids::AIR) && air(ids::AIR) && replaceable(ids::AIR) && replaceable(ids::WATER));
        assert!(liquid(ids::WATER) && !liquid(ids::STONE) && solid_render(ids::STONE));
    }

    #[test]
    fn plugin_blocks_burn_as_their_template_unless_fireproof() {
        use crate::data::blocks::{TEST_PLANKS, TEST_SHAFT};
        let r = registry();
        let idx = |n: &str| r.block_index(r.block(n).unwrap().default);
        // Both copy oak planks; the shaft is fireproof.
        assert_eq!((ignite_odds(idx(TEST_PLANKS)), burn_odds(idx(TEST_PLANKS))), (5, 20));
        assert!(ignited_by_lava(idx(TEST_PLANKS)));
        assert_eq!((ignite_odds(idx(TEST_SHAFT)), burn_odds(idx(TEST_SHAFT))), (0, 0));
        assert!(!ignited_by_lava(idx(TEST_SHAFT)));
    }
}
