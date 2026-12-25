//! Colours Bedrock's maps have that Java's do not.
//!
//! A map's file and Java's packets name one of vanilla's 62 colours for each pixel. Mojang's
//! Bedrock server sends real colours, and draws the grass, leaves and water of each biome in
//! that biome's own, purple blocks lighter and sculk bluer. So a map notes beside each pixel's
//! colour which of these Bedrock shows there: one byte, 0 for "the same as Java", which its
//! file keeps too. The bytes must keep their meaning: add biomes at the table's end only.
//!
//! Everything here was read off the maps of BDS 1.26.71 (`mapcolours` of tools/bedrock_diff).

use std::sync::OnceLock;

use crate::data::blocks::registry;

/// What a block's colour on Bedrock's maps goes by, where it is not Java's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    None,
    /// The biome's grass, leaves or water.
    Grass,
    Leaves,
    Water,
    Spruce,
    Birch,
    Purple,
    Sculk,
}

/// The first byte that stands for a biome's colour; those before it are of blocks.
const FIRST_BIOME: usize = 16;

/// The blocks whose colour is the same in every biome, at a map's normal shade.
const BLOCKS: [(Kind, u32); 4] = [(Kind::Spruce, 0x2d472d), (Kind::Birch, 0x3b4d27), (Kind::Purple, 0x844db0), (Kind::Sculk, 0x0b0f13)];

/// Grass, leaves and water of the biomes at a map's normal shade.
#[rustfmt::skip]
const BIOMES: [(&str, [u32; 3]); 68] = [
    // table
    ("badlands", [0x968d24, 0x433c23, 0x224181]),
    ("bamboo_jungle", [0x4baf33, 0x165605, 0x0853c5]),
    ("basalt_deltas", [0xa39d48, 0x504c13, 0x1b3de4]),
    ("beach", [0x7da24b, 0x374f15, 0x0940ab]),
    ("birch_forest", [0x75a058, 0x314e1d, 0x023dce]),
    ("cherry_grove", [0x9dbc53, 0x54662d, 0x2a5eff]),
    ("cold_ocean", [0x799e60, 0x344d23, 0x0e42c9]),
    ("crimson_forest", [0xa39d48, 0x504c13, 0x3f2e57]),
    ("dappled_forest", [0x75a058, 0x314e1d, 0x2a5eff]),
    ("dark_forest", [0x68a44d, 0x295116, 0x1a37d1]),
    ("deep_cold_ocean", [0x799e60, 0x344d23, 0x0e42c9]),
    ("deep_dark", [0x7da24b, 0x374f15, 0x2a5eff]),
    ("deep_frozen_ocean", [0x799e60, 0x344d23, 0x1039b5]),
    ("deep_lukewarm_ocean", [0x799e60, 0x344d23, 0x054ddb]),
    ("deep_ocean", [0x799e60, 0x344d23, 0x0a45d4]),
    ("desert", [0xa39d48, 0x504c13, 0x165598]),
    ("dripstone_caves", [0x789b76, 0x334b31, 0x2a5eff]),
    ("end_barrens", [0x799e60, 0x344d23, 0x2b2a9e]),
    ("end_highlands", [0x799e60, 0x344d23, 0x2b2a9e]),
    ("end_midlands", [0x799e60, 0x344d23, 0x2b2a9e]),
    ("eroded_badlands", [0x968d24, 0x433c23, 0x0853c5]),
    ("flower_forest", [0x68a44d, 0x295116, 0x0e54cc]),
    ("forest", [0x68a44d, 0x295116, 0x0d4ef2]),
    ("frozen_ocean", [0x6e9b81, 0x2c4b38, 0x1039b5]),
    ("frozen_peaks", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("frozen_river", [0x6e9b81, 0x2c4b38, 0x0a2a90]),
    ("grove", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("ice_caves", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("ice_spikes", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("jagged_peaks", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("jungle", [0x4baf33, 0x165605, 0x0853c5]),
    ("lukewarm_ocean", [0x799e60, 0x344d23, 0x054ddb]),
    ("lush_caves", [0x9e9c4e, 0x4d4c16, 0x2a5eff]),
    ("mangrove_swamp", [0x5ba942, 0x20540e, 0x2a5eff]),
    ("meadow", [0x739d6d, 0x314d2b, 0x2a5eff]),
    ("mushroom_fields", [0x49ae36, 0x145607, 0x3d4697]),
    ("nether_wastes", [0xa39d48, 0x504c13, 0x3f2e57]),
    ("ocean", [0x799e60, 0x344d23, 0x0a45d4]),
    ("old_growth_birch_forest", [0x75a058, 0x314e1d, 0x023dce]),
    ("old_growth_pine_taiga", [0x739d6d, 0x314d2b, 0x133877]),
    ("old_growth_spruce_taiga", [0x739c71, 0x304c2e, 0x133877]),
    ("pale_garden", [0x667062, 0x3f4137, 0x2a5eff]),
    ("plains", [0x7da24b, 0x374f15, 0x1e5af5]),
    ("river", [0x799e60, 0x344d23, 0x0044ff]),
    ("savanna", [0xa39d48, 0x504c13, 0x13479c]),
    ("savanna_plateau", [0xa39d48, 0x504c13, 0x104aa8]),
    ("small_end_islands", [0x799e60, 0x344d23, 0x2b2a9e]),
    ("snowy_beach", [0x6e9b81, 0x2c4b38, 0x0833a5]),
    ("snowy_plains", [0x6e9b81, 0x2c4b38, 0x082c9b]),
    ("snowy_slopes", [0x6e9b81, 0x2c4b38, 0x2a5eff]),
    ("snowy_taiga", [0x6e9b81, 0x2c4b38, 0x0e3083]),
    ("soul_sand_valley", [0xa39d48, 0x504c13, 0x3f2e57]),
    ("sparse_jungle", [0x56ac36, 0x1c5507, 0x0547e3]),
    ("stony_peaks", [0x84a33f, 0x3b500d, 0x2a5eff]),
    ("stony_shore", [0x779b75, 0x324b31, 0x0535bb]),
    ("sulfur_caves", [0x7da24b, 0x374f15, 0x2a5eff]),
    ("sunflower_plains", [0x7da24b, 0x374f15, 0x2a5eff]),
    ("swamp", [0x4b6332, 0x31341a, 0x2a3f64]),
    ("taiga", [0x739c71, 0x304c2e, 0x113982]),
    ("the_end", [0x799e60, 0x344d23, 0x2b2a9e]),
    ("the_void", [0x7da24b, 0x374f15, 0x1e5af5]),
    ("warm_ocean", [0x799e60, 0x344d23, 0x005be5]),
    ("warped_forest", [0xa39d48, 0x504c13, 0x3f2e57]),
    ("windswept_forest", [0x779b75, 0x324b31, 0x0633ab]),
    ("windswept_gravelly_hills", [0x779b75, 0x324b31, 0x0633ab]),
    ("windswept_hills", [0x779b75, 0x324b31, 0x003ff7]),
    ("windswept_savanna", [0xa39d48, 0x504c13, 0x2a5eff]),
    ("wooded_badlands", [0x968d24, 0x433c23, 0x25429e]),
    // end of table
];

/// The kind of each block state, unless water shows (see [`of_fluid`]).
fn kinds() -> &'static [Kind] {
    static K: OnceLock<Vec<Kind>> = OnceLock::new();
    K.get_or_init(|| {
        let r = registry();
        (0..r.state_count() as u32)
            .map(|s| {
                let name = r.block_of(s as u16).name;
                match name.strip_prefix("minecraft:").unwrap_or(name) {
                    "grass_block" | "short_grass" | "fern" | "flowering_azalea_leaves" => Kind::Grass,
                    "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" => Kind::Leaves,
                    "spruce_leaves" => Kind::Spruce,
                    "birch_leaves" => Kind::Birch,
                    n if n.starts_with("sculk") => Kind::Sculk,
                    _ if super::color_of(s as u16) == PURPLE => Kind::Purple,
                    _ => Kind::None,
                }
            })
            .collect()
    })
}

/// Java's colour id of purple blocks.
const PURPLE: u8 = 24;

/// What the colour of a block goes by.
#[inline]
pub fn of(state: u16) -> Kind {
    kinds().get(state as usize).copied().unwrap_or(Kind::None)
}

/// What the colour of a fluid that shows as `color` goes by.
#[inline]
pub fn of_fluid(color: u8) -> Kind {
    if color == super::WATER { Kind::Water } else { Kind::None }
}

/// The byte for a block of `kind` in the biome `biome` finds. A biome Bedrock lacks shows as
/// plains, as it does on the ground.
pub fn tint(kind: Kind, biome: impl FnOnce() -> u8) -> u8 {
    let of_biome = |i: usize| (FIRST_BIOME + place(biome()) * 3 + i) as u8;
    match kind {
        Kind::None => 0,
        Kind::Grass => of_biome(0),
        Kind::Leaves => of_biome(1),
        Kind::Water => of_biome(2),
        _ => BLOCKS.iter().position(|b| b.0 == kind).map_or(0, |i| i as u8 + 1),
    }
}

/// Where a biome stands in the table.
fn place(biome: u8) -> usize {
    static P: OnceLock<Vec<usize>> = OnceLock::new();
    let places = P.get_or_init(|| {
        let at = |name: &str| BIOMES.iter().position(|b| b.0 == name);
        let plains = at("plains").unwrap_or(0);
        registry().biomes.iter().map(|b| at(b.0).unwrap_or(plains)).collect()
    });
    places.get(biome as usize).copied().unwrap_or(0)
}

/// The colour a Bedrock player sees at a pixel: Java's packed one, or what `tint` says in its
/// place, darker and lighter with the lie of the land as Java's (water has one shade there).
pub fn rgb(packed: u8, tint: u8) -> Option<[u8; 3]> {
    let java = super::rgb(packed);
    java?;
    let (color, shaded) = match (tint as usize).checked_sub(FIRST_BIOME) {
        Some(i) => match BIOMES.get(i / 3) {
            Some(b) => (b.1[i % 3], i % 3 != 2),
            None => return java,
        },
        None => match (tint as usize).checked_sub(1).and_then(|i| BLOCKS.get(i)) {
            Some(b) => (b.1, true),
            None => return java,
        },
    };
    let shade = if shaded { super::BRIGHTNESS[(packed & 3) as usize] } else { NORMAL_SHADE };
    let of = |shift: u32| (((color >> shift & 255) * shade + NORMAL_SHADE / 2) / NORMAL_SHADE).min(255) as u8;
    Some([of(16), of(8), of(0)])
}

/// The brightness the table's colours were read at.
const NORMAL_SHADE: u32 = super::BRIGHTNESS[super::NORMAL as usize];
