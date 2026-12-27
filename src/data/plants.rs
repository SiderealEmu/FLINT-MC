//! The game's small plants that bend in the wind (`plugin::plants`): grass, flowers, saplings, bushes and
//! what grows on farmland. What hangs, creeps, lies flat or stands under water keeps still, and so does all
//! that grows in the Nether and in the End.

/// How a plant bends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    /// How far its tip goes, against grass.
    pub reach: f32,
    /// How much later a gust comes by, in rounds: not all that stand together move as one.
    pub late: f32,
    /// How high the picture hangs over the root, and how high the whole plant is, in blocks.
    pub from: f32,
    pub height: f32,
    /// Its thin stalks are not to grow thicker with the distance (Java's `strict_cutout`).
    pub thin: bool,
}

pub const GRASS: Kind = Kind { reach: 1.0, late: 0.0, from: 0.0, height: 1.0, thin: false };
pub const FLOWER: Kind = Kind { reach: 0.8, late: 0.06, thin: true, ..GRASS };
pub const BUSH: Kind = Kind { reach: 0.45, late: 0.13, ..GRASS };

impl Kind {
    /// The two halves of a plant two blocks high.
    pub const fn lower(reach: f32) -> Kind {
        Kind { reach, late: 0.03, height: 2.0, ..GRASS }
    }

    pub const fn upper(reach: f32) -> Kind {
        Kind { from: 1.0, ..Kind::lower(reach) }
    }
}

/// What Java calls each picture, what Bedrock's block atlas calls the list it is in, and how it bends.
/// Pictures of one list stand in that list's order.
#[rustfmt::skip]
pub const PLANTS: &[(&str, &str, Kind)] = &[
    ("short_grass", "short_grass", GRASS),
    ("fern", "fern", GRASS),
    ("wheat_stage0", "wheat", GRASS),
    ("wheat_stage1", "wheat", GRASS),
    ("wheat_stage2", "wheat", GRASS),
    ("wheat_stage3", "wheat", GRASS),
    ("wheat_stage4", "wheat", GRASS),
    ("wheat_stage5", "wheat", GRASS),
    ("wheat_stage6", "wheat", GRASS),
    ("wheat_stage7", "wheat", GRASS),
    ("beetroots_stage0", "beetroot", GRASS),
    ("beetroots_stage1", "beetroot", GRASS),
    ("beetroots_stage2", "beetroot", GRASS),
    ("beetroots_stage3", "beetroot", GRASS),
    ("carrots_stage0", "carrots", GRASS),
    ("carrots_stage1", "carrots", GRASS),
    ("carrots_stage2", "carrots", GRASS),
    ("carrots_stage3", "carrots", GRASS),
    ("potatoes_stage0", "potatoes", GRASS),
    ("potatoes_stage1", "potatoes", GRASS),
    ("potatoes_stage2", "potatoes", GRASS),
    ("potatoes_stage3", "potatoes", GRASS),
    ("short_dry_grass", "short_dry_grass", GRASS),
    ("tall_dry_grass", "tall_dry_grass", GRASS),
    ("dandelion", "dandelion", FLOWER),
    ("golden_dandelion", "golden_dandelion", FLOWER),
    ("poppy", "poppy", FLOWER),
    ("blue_orchid", "blue_orchid", FLOWER),
    ("allium", "allium", FLOWER),
    ("azure_bluet", "azure_bluet", FLOWER),
    ("red_tulip", "red_tulip", FLOWER),
    ("orange_tulip", "orange_tulip", FLOWER),
    ("white_tulip", "white_tulip", FLOWER),
    ("pink_tulip", "pink_tulip", FLOWER),
    ("oxeye_daisy", "oxeye_daisy", FLOWER),
    ("cornflower", "cornflower", FLOWER),
    ("lily_of_the_valley", "lily_of_the_valley", FLOWER),
    ("wither_rose", "wither_rose", FLOWER),
    ("torchflower", "torchflower", FLOWER),
    ("torchflower_crop_stage0", "torchflower_crop", FLOWER),
    ("torchflower_crop_stage1", "torchflower_crop", FLOWER),
    ("closed_eyeblossom", "closed_eyeblossom", FLOWER),
    ("open_eyeblossom", "open_eyeblossom", FLOWER),
    ("open_eyeblossom_emissive", "open_eyeblossom", FLOWER),
    ("oak_sapling", "oak_sapling", BUSH),
    ("spruce_sapling", "spruce_sapling", BUSH),
    ("birch_sapling", "birch_sapling", BUSH),
    ("jungle_sapling", "jungle_sapling", BUSH),
    ("acacia_sapling", "acacia_sapling", BUSH),
    ("dark_oak_sapling", "dark_oak_sapling", BUSH),
    ("cherry_sapling", "cherry_sapling", BUSH),
    ("pale_oak_sapling", "pale_oak_sapling", BUSH),
    ("poplar_sapling", "poplar_sapling", BUSH),
    ("sweet_berry_bush_stage0", "sweet_berry_bush_0", BUSH),
    ("sweet_berry_bush_stage1", "sweet_berry_bush_1", BUSH),
    ("sweet_berry_bush_stage2", "sweet_berry_bush_2", BUSH),
    ("sweet_berry_bush_stage3", "sweet_berry_bush_3", BUSH),
    ("bush", "bush", BUSH),
    ("firefly_bush", "firefly_bush", BUSH),
    ("red_shrub", "red_shrub", BUSH),
    ("dead_bush", "deadbush", BUSH),
    ("tall_grass_bottom", "tall_grass_bottom", Kind::lower(1.8)),
    ("tall_grass_top", "tall_grass_top", Kind::upper(1.8)),
    ("large_fern_bottom", "large_fern_bottom", Kind::lower(1.62)),
    ("large_fern_top", "large_fern_top", Kind::upper(1.62)),
    ("peony_bottom", "peony_bottom", Kind::lower(1.26)),
    ("peony_top", "peony_top", Kind::upper(1.26)),
    ("rose_bush_bottom", "rose_bush_bottom", Kind::lower(1.08)),
    ("rose_bush_top", "rose_bush_top", Kind::upper(1.08)),
    ("lilac_bottom", "lilac_bottom", Kind::lower(1.08)),
    ("lilac_top", "lilac_top", Kind::upper(1.08)),
    ("sunflower_bottom", "sunflower_bottom", Kind::lower(0.81)),
    ("sunflower_top", "sunflower_top", Kind::upper(0.81)),
];

/// The rest of a list in Bedrock's atlas, behind those above: this one moves by itself.
pub const BEHIND: (&str, &str) = ("firefly_bush", "textures/blocks/firefly_bush_firefly");
