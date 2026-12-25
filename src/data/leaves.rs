//! The game's leaves, and the blocks that stand in for them where they shake as in a storm
//! (`plugin::leaves`). Those are blocks of the server's own that nobody has or places: a player is
//! shown them in place of leaves (`Mirages::set_storm`), and the world never holds any.

use super::blocks::registry;
use std::sync::OnceLock;

/// One kind of leaves.
pub struct Kind {
    /// Its name, which its picture has on Java too.
    pub name: &'static str,
    /// What Bedrock's block atlas calls its pictures: one with holes, and one without for afar.
    pub tile: &'static str,
    /// The file of the first of them. (That of the second ends in `_opaque`.)
    pub picture: &'static str,
    /// How Bedrock colours it by where it grows.
    pub tint: &'static str,
}

const fn kind(name: &'static str, tile: &'static str, picture: &'static str, tint: &'static str) -> Kind {
    Kind { name, tile, picture, tint }
}

/// All that hang on trees. (Those of bamboo are part of its model.)
pub const KINDS: [Kind; 14] = [
    kind("acacia_leaves", "acacia_leaves", "leaves_acacia", "default_foliage"),
    kind("azalea_leaves", "azalea_leaves", "azalea_leaves", "none"),
    kind("birch_leaves", "birch_leaves", "leaves_birch", "birch_foliage"),
    kind("cherry_leaves", "cherry_leaves", "cherry_leaves", "none"),
    kind("dark_oak_leaves", "big_oak_leaves", "leaves_big_oak", "default_foliage"),
    kind("flowering_azalea_leaves", "azalea_leaves_flowered", "azalea_leaves_flowers", "none"),
    kind("jungle_leaves", "jungle_leaves", "leaves_jungle", "default_foliage"),
    kind("mangrove_leaves", "mangrove_leaves", "mangrove_leaves", "default_foliage"),
    kind("oak_leaves", "oak_leaves", "leaves_oak", "default_foliage"),
    kind("orange_poplar_leaves", "orange_poplar_leaves", "orange_poplar_leaves", "none"),
    kind("pale_oak_leaves", "pale_oak_leaves", "pale_oak_leaves", "none"),
    kind("red_poplar_leaves", "red_poplar_leaves", "red_poplar_leaves", "none"),
    kind("spruce_leaves", "spruce_leaves", "leaves_spruce", "evergreen_foliage"),
    kind("yellow_poplar_leaves", "yellow_poplar_leaves", "yellow_poplar_leaves", "none"),
];

/// What the names of the blocks that stand in for them begin with.
pub const STORM: &str = "storm_in_";

/// Which kind a block of this name (without its namespace) stands in for.
pub fn stands_for(name: &str) -> Option<u8> {
    let of = name.strip_prefix(STORM)?;
    KINDS.iter().position(|k| k.name == of).map(|k| k as u8)
}

/// The states of leaves, each with the one that stands in for it, in order. Empty when there are no
/// such blocks.
fn table() -> &'static [(u16, u16)] {
    static T: OnceLock<Vec<(u16, u16)>> = OnceLock::new();
    T.get_or_init(|| {
        let reg = registry();
        let mut out = Vec::new();
        for k in &KINDS {
            let (Some(own), Some(real)) = (reg.block(&format!("flint:{STORM}{}", k.name)), reg.block(k.name)) else { continue };
            let wet = |s: u16| reg.prop(s, "waterlogged").unwrap_or("false");
            out.extend((real.base..real.base + real.state_count()).map(|s| (s, reg.with_prop(own.default, "waterlogged", wet(s)))));
        }
        out.sort_unstable();
        out
    })
}

/// What leaves are shown as where they shake as in a storm. None for all that are no leaves.
pub fn in_storm(state: u16) -> Option<u16> {
    let all = table();
    // (Most blocks are not even near.)
    if state < all.first()?.0 || state > all.last()?.0 {
        return None;
    }
    all.binary_search_by_key(&state, |s| s.0).ok().map(|i| all[i].1)
}

/// Whether there are blocks to show for that.
pub fn can_storm() -> bool {
    !table().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::java_blocks;

    #[test]
    fn every_kind_of_leaves_is_there() {
        let reg = registry();
        let real: Vec<_> = reg.blocks.iter().filter(|b| b.name.ends_with("_leaves") && b.props.iter().any(|p| p.name == "distance")).map(|b| b.name).collect();
        assert_eq!(real.len(), KINDS.len());
        assert!(KINDS.iter().all(|k| real.contains(&k.name)) && KINDS.is_sorted_by_key(|k| k.name));
        assert_eq!((stands_for("storm_in_birch_leaves"), stands_for("birch_leaves"), stands_for("storm_in_stone")), (Some(2), None, None));
    }

    /// Oak leaves have a stand-in in every test build. It is as dry or wet as what it stands for, and a
    /// Java client is shown it as leaves of the same kind that no real ones are shown as.
    #[test]
    fn leaves_have_a_stand_in() {
        let reg = registry();
        let oak = reg.block("oak_leaves").unwrap();
        for s in oak.base..oak.base + oak.state_count() {
            let own = in_storm(s).unwrap();
            assert_eq!((reg.block_of(own).name, reg.prop(own, "waterlogged")), ("flint:storm_in_oak_leaves", reg.prop(s, "waterlogged")));
            let shown = java_blocks::shown(own);
            assert_eq!((reg.block_of(shown).name, reg.prop(shown, "waterlogged")), ("oak_leaves", reg.prop(s, "waterlogged")));
            assert_ne!(shown, java_blocks::shown(s));
            assert_eq!(in_storm(own), None);
            let (is, was) = (reg.info(own), reg.info(s));
            assert_eq!((is.shape, is.dampening, is.emission), (was.shape, was.dampening, was.emission));
        }
        assert_eq!((in_storm(0), in_storm(super::super::generated::STONE), in_storm(reg.block("birch_leaves").unwrap().default)), (None, None, None));
    }
}
