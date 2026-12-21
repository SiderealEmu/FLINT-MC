//! Lookups over the generated interaction tables (`data/interact_gen.rs`): built once,
//! then one array read by item or block.

use crate::data::interact_gen::{Bv, COMPOSTABLE, POTTED};
use crate::data::items::{ITEMS, item_id};
use crate::nbt::{Compound, Tag};
use crate::data::blocks::registry;
use std::sync::OnceLock;

/// The chance in percent that the item adds a layer to a composter (0: not compostable).
pub fn compost_chance(item: u16) -> u8 {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = vec![0; ITEMS.len()];
        for &(name, chance) in COMPOSTABLE {
            if let Some(i) = item_id(name) {
                t[i as usize] = chance;
            }
        }
        t
    });
    t.get(item as usize).copied().unwrap_or(0)
}

/// One potted plant.
#[derive(Clone, Copy)]
pub struct Potted {
    /// The potted block's state.
    pub state: u16,
    /// The item that goes in and comes out.
    pub item: u16,
    /// Its row in `POTTED` (the plant as a Bedrock block).
    row: usize,
}

struct Pots {
    /// By block index: the row + 1 of a potted plant.
    by_block: Vec<u8>,
    /// By item: the row + 1 of the plant it pots.
    by_item: Vec<u8>,
    rows: Vec<Potted>,
}

fn pots() -> &'static Pots {
    static T: OnceLock<Pots> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let mut p = Pots { by_block: vec![0; r.blocks.len()], by_item: vec![0; ITEMS.len()], rows: Vec::new() };
        for (row, &(block, item, _, _)) in POTTED.iter().enumerate() {
            let (Some(b), Some(item)) = (r.block(block), item_id(item)) else { continue };
            p.rows.push(Potted { state: b.default, item, row });
            p.by_block[r.block_index(b.default) as usize] = p.rows.len() as u8;
            p.by_item[item as usize] = p.rows.len() as u8;
        }
        p
    })
}

/// The plant a potted block holds.
pub fn potted(state: u16) -> Option<Potted> {
    let p = pots();
    match p.by_block[registry().block_index(state) as usize] {
        0 => None,
        i => Some(p.rows[i as usize - 1]),
    }
}

/// The potted plant an item makes in an empty flower pot (vanilla `POTTED_BY_CONTENT`).
pub fn potted_by_item(item: u16) -> Option<Potted> {
    let p = pots();
    match p.by_item.get(item as usize).copied().unwrap_or(0) {
        0 => None,
        i => Some(p.rows[i as usize - 1]),
    }
}

impl Potted {
    /// Bedrock's `PlantBlock` of a flower pot's block actor: the plant as a block state
    /// (none for a plant Bedrock does not have).
    pub fn bedrock_plant(&self) -> Option<Compound> {
        let (_, _, name, states) = POTTED[self.row];
        if name.is_empty() {
            return None;
        }
        let mut st = Compound::new();
        for &(k, v) in states {
            st.insert(k, match v {
                Bv::B(b) => Tag::Byte(b),
                Bv::I(i) => Tag::Int(i),
                Bv::S(s) => Tag::String(s.into()),
            });
        }
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("states", Tag::Compound(st));
        c.insert("version", Tag::Int(BEDROCK_BLOCK_VERSION));
        Some(c)
    }
}

/// The block state version of the Bedrock 1.26.70 block table these states come from.
const BEDROCK_BLOCK_VERSION: i32 = 18_168_865;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_resolve() {
        assert_eq!(compost_chance(item_id("wheat_seeds").unwrap()), 30);
        assert_eq!(compost_chance(item_id("cake").unwrap()), 100);
        assert_eq!(compost_chance(item_id("stone").unwrap()), 0);
        // Every row names a block and an item this version has.
        assert_eq!(pots().rows.len(), POTTED.len());
        let r = registry();
        let poppy = potted_by_item(item_id("poppy").unwrap()).unwrap();
        assert_eq!(r.block_of(poppy.state).name, "potted_poppy");
        assert_eq!(potted(poppy.state).unwrap().item, item_id("poppy").unwrap());
        assert!(potted(r.block("flower_pot").unwrap().default).is_none());
        let azalea = potted(r.block("potted_azalea_bush").unwrap().default).unwrap();
        assert_eq!(azalea.item, item_id("azalea").unwrap());
        let plant = potted_by_item(item_id("oak_sapling").unwrap()).unwrap().bedrock_plant().unwrap();
        assert_eq!(plant.str("name"), Some("minecraft:oak_sapling"));
        assert_eq!(plant.compound("states").and_then(|s| s.int("age_bit")), Some(0));
    }
}
