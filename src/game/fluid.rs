//! Fluid states (vanilla `FluidState` for water and lava), read straight from block states:
//! water and lava blocks, waterlogged blocks and always-wet blocks (kelp, seagrass, bubble
//! columns). There is no separate fluid store. The liquids of plugins are blocks with the levels
//! of water (`blocks::Shape::Fluid`), each a kind of fluid of its own.

use crate::data::behavior::{self, FIRST_OWN, LAVA, WATER};
use crate::data::blocks::{self, registry};
use crate::data::generated as ids;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FluidState {
    /// `behavior::EMPTY`, `WATER`, `LAVA`, or one of plugins' (`own`).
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
            kind => own(kind).map_or(ids::AIR, |own| own.base + self.legacy_level() as u16),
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

/// What it is to whoever is in it: a plugin's liquid is water where it is deep, and nothing where
/// it flows (`blocks::Shape::is_deep`), as it is to a player's own game.
#[inline]
pub fn felt(state: u16) -> FluidState {
    let f = of(state);
    match f.kind {
        ..FIRST_OWN => f,
        _ if f.source => FluidState::source_of(WATER),
        _ => FluidState::EMPTY,
    }
}

/// A liquid a plugin brings.
pub struct Own {
    /// Its id, and that of its block and of its bucket: `vats:honey`.
    pub id: &'static str,
    /// The state of a source.
    pub base: u16,
    pub flows: blocks::Fluid,
    /// What it turns into next to which kinds of fluids.
    hardens: Vec<(u8, u16)>,
}

impl Own {
    /// By how much less there is of it with every block it flows on: as much as brings it as far
    /// as it is to go. (Water loses 1 of its 8, and lava 2.)
    pub fn drop_off(&self) -> i32 {
        match self.flows.reach {
            0 => 8,
            1 => 4,
            2 => 3,
            3 => 2,
            _ => 1,
        }
    }

    /// The least there is of it anywhere, so that one that loses little stops in time.
    pub fn least(&self) -> i32 {
        if self.drop_off() == 1 { 8 - self.flows.reach.min(7) as i32 } else { 1 }
    }

    /// The state it turns into where it meets a fluid of this kind.
    pub fn hardens(&self, kind: u8) -> Option<u16> {
        self.hardens.iter().find(|(with, _)| *with == kind).map(|(_, state)| *state)
    }
}

fn all_own() -> &'static [Own] {
    static T: OnceLock<Vec<Own>> = OnceLock::new();
    T.get_or_init(|| {
        let all = blocks::fluids();
        let kind = |id: &str| match id {
            "minecraft:water" => Some(WATER),
            "minecraft:lava" => Some(LAVA),
            id => all.iter().position(|(c, _)| c.name == id).map(|k| FIRST_OWN + k as u8),
        };
        let hard = |&(with, makes): &(&str, &str)| Some((kind(with)?, crate::game::sim::named_state(makes)?));
        all.iter()
            .filter_map(|&(c, base)| c.fluid.map(|flows| Own { id: c.name, base, flows, hardens: flows.hardens.iter().filter_map(hard).collect() }))
            .collect()
    })
}

/// The plugin's liquid of this kind. None for water, lava and nothing.
#[inline]
pub fn own(kind: u8) -> Option<&'static Own> {
    all_own().get((kind as usize).checked_sub(FIRST_OWN as usize)?)
}

/// The kind of a plugin's liquid, by its id.
pub fn kind_of(id: &str) -> Option<u8> {
    all_own().iter().position(|own| own.id == id).map(|k| FIRST_OWN + k as u8)
}

/// The id of a kind of fluid.
pub fn id_of(kind: u8) -> &'static str {
    match kind {
        WATER => "minecraft:water",
        LAVA => "minecraft:lava",
        _ => own(kind).map_or("minecraft:empty", |own| own.id),
    }
}

/// What a block leaves behind when it goes (vanilla `getFluidState().createLegacyBlock()`).
#[inline]
pub fn legacy_block(state: u16) -> u16 {
    let f = of(state);
    // (A plugin's liquid has one more level than water, `blocks::COVERED`, and stays as it is.)
    if f.kind >= FIRST_OWN { state } else { f.legacy_block() }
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
