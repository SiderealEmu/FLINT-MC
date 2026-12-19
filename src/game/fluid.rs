//! Fluid states (vanilla `FluidState` for water and lava), read straight from block states:
//! water and lava blocks, waterlogged blocks and always-wet blocks (kelp, seagrass, bubble
//! columns). There is no separate fluid store.

use crate::data::behavior::{self, LAVA, WATER};
use crate::data::blocks::registry;
use crate::data::generated as ids;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FluidState {
    /// `behavior::EMPTY`, `WATER` or `LAVA`.
    pub kind: u8,
    /// 1..=8 (8 for sources and falling fluid).
    pub amount: u8,
    pub source: bool,
}

impl FluidState {
    pub const EMPTY: FluidState = FluidState { kind: 0, amount: 0, source: false };

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.kind == 0
    }

    /// Flowing straight down (vanilla `isFalling`).
    #[inline]
    pub fn falling(&self) -> bool {
        !self.source && self.amount == 8
    }

    /// Vanilla `getOwnHeight`.
    #[inline]
    pub fn own_height(&self) -> f32 {
        self.amount as f32 / 9.0
    }

    pub fn source_of(kind: u8) -> FluidState {
        FluidState { kind, amount: 8, source: true }
    }

    pub fn flowing(kind: u8, amount: u8) -> FluidState {
        FluidState { kind, amount, source: false }
    }

    /// The liquid block's `level` property (vanilla `getLegacyLevel`).
    pub fn legacy_level(&self) -> i32 {
        if self.source {
            0
        } else {
            8 - (self.amount.min(8) as i32) + if self.falling() { 8 } else { 0 }
        }
    }

    /// The liquid block holding this fluid (vanilla `createLegacyBlock`), or air.
    pub fn legacy_block(&self) -> u16 {
        match self.kind {
            WATER => liquid_states().0[self.legacy_level() as usize],
            LAVA => liquid_states().1[self.legacy_level() as usize],
            _ => ids::AIR,
        }
    }
}

/// Water and lava block states by `level` (0..=15).
fn liquid_states() -> &'static ([u16; 16], [u16; 16]) {
    static T: OnceLock<([u16; 16], [u16; 16])> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let lvl = |name: &str, l: usize| r.state(name, |k| (k == "level").then(|| ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"][l])).unwrap();
        (std::array::from_fn(|l| lvl("water", l)), std::array::from_fn(|l| lvl("lava", l)))
    })
}

/// The fluid in a block state.
#[inline]
pub fn of(state: u16) -> FluidState {
    let (kind, amount, source) = behavior::fluid(state);
    FluidState { kind, amount, source }
}

/// What a block leaves behind when it goes (vanilla `getFluidState().createLegacyBlock()`).
#[inline]
pub fn legacy_block(state: u16) -> u16 {
    of(state).legacy_block()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_round_trip() {
        let r = registry();
        for l in 0..16 {
            for (name, kind) in [("water", WATER), ("lava", LAVA)] {
                let s = r.state(name, |k| (k == "level").then(|| ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"][l])).unwrap();
                let f = of(s);
                assert_eq!(f.kind, kind);
                if l < 8 || l == 8 {
                    assert_eq!(f.legacy_block(), s, "{name} level {l}");
                }
            }
        }
        assert_eq!(legacy_block(ids::STONE), ids::AIR);
        let wl = r.state("oak_slab", |k| (k == "waterlogged").then_some("true")).unwrap();
        assert_eq!(legacy_block(wl), ids::WATER);
        assert!(of(r.state("water", |k| (k == "level").then_some("9")).unwrap()).falling());
    }
}
