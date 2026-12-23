//! Fluid state of a block, as mobs need it (vanilla `BlockState.getFluidState`): water or
//! lava, its amount (8 = source) and whether it is falling. Precomputed per block state.
//! A plugin's liquid is water to them where it is deep (`Shape::is_deep`), and nothing where it
//! flows, as it is to a player's own game.

use crate::data::behavior;
use crate::data::blocks::registry;
use crate::data::reloaded::FluidTag;
use std::sync::OnceLock;

/// What mobs keep their heads above (vanilla: water).
pub static FLOATABLE: FluidTag = FluidTag::new("entity_floatable");
/// What one swims in, players too (vanilla: water).
pub static SWIMMABLE: FluidTag = FluidTag::new("swimmable");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    None,
    Water,
    Lava,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    pub kind: Kind,
    /// 1..=8 (8 for sources and falling fluid).
    pub amount: u8,
    pub falling: bool,
}

impl Fluid {
    pub const NONE: Fluid = Fluid { kind: Kind::None, amount: 0, falling: false };
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.kind == Kind::None
    }
    #[inline]
    pub fn is_water(&self) -> bool {
        self.kind == Kind::Water
    }
    #[inline]
    pub fn is_lava(&self) -> bool {
        self.kind == Kind::Lava
    }
    #[inline]
    /// Whether a fluid tag has it.
    pub fn is_in(&self, tag: &FluidTag) -> bool {
        tag.has(match self.kind {
            Kind::None => behavior::EMPTY,
            Kind::Water => behavior::WATER,
            Kind::Lava => behavior::LAVA,
        })
    }
    pub fn is_source(&self) -> bool {
        self.amount == 8 && !self.falling
    }
    /// Vanilla `FluidState.getOwnHeight`.
    pub fn own_height(&self) -> f32 {
        if self.is_empty() { 0.0 } else { self.amount as f32 / 9.0 }
    }
}

/// Whether this state of a plugin's block is that of a liquid deep enough to be in.
fn deep(state: u16) -> bool {
    let (kind, amount, source) = behavior::fluid(state);
    kind >= behavior::FIRST_OWN && amount == 8 && source
}

fn table() -> &'static [u8] {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    T.get_or_init(|| {
        let reg = registry();
        let n = reg.info.len() as u16;
        let mut t = vec![0u8; n as usize];
        for s in 0..n {
            let name = reg.block_of(s).name;
            let (kind, level) = match name {
                "water" => (1u8, reg.prop(s, "level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0)),
                "lava" => (2u8, reg.prop(s, "level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0)),
                "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => (1, 0),
                _ if reg.is_custom(s) && deep(s) => (1, 0),
                _ if reg.prop(s, "waterlogged") == Some("true") => (1, 0),
                _ => (0, 0),
            };
            if kind == 0 {
                continue;
            }
            // Block level 0 is a source, 1..7 flowing (amount 8 - level), 8+ falling.
            let (amount, falling) = if level == 0 {
                (8u8, false)
            } else if level >= 8 {
                (8, true)
            } else {
                (8 - level, false)
            };
            t[s as usize] = kind << 6 | (falling as u8) << 5 | amount;
        }
        t
    })
}

#[inline]
pub fn of(state: u16) -> Fluid {
    let v = table().get(state as usize).copied().unwrap_or(0);
    let kind = match v >> 6 {
        1 => Kind::Water,
        2 => Kind::Lava,
        _ => return Fluid::NONE,
    };
    Fluid { kind, amount: v & 15, falling: v & 32 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fluids() {
        let reg = registry();
        let water = reg.block("water").unwrap().default;
        assert!(of(water).is_water() && of(water).is_source());
        let flowing = reg.with_prop(water, "level", "3");
        assert_eq!(of(flowing).amount, 5);
        let falling = reg.with_prop(water, "level", "9");
        assert!(of(falling).falling);
        let lava = reg.block("lava").unwrap().default;
        assert!(of(lava).is_lava());
        let slab = reg.with_prop(reg.block("oak_slab").unwrap().default, "waterlogged", "true");
        assert!(of(slab).is_water());
        assert!(of(reg.block("stone").unwrap().default).is_empty());
    }
}
