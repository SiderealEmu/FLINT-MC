//! Entity types: the generated vanilla table (`types_gen.rs`) and lookups on it.

use crate::data::reloaded::Reloaded;
use super::types_gen::{TAGS, TYPES};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Vanilla `MobCategory`: what counts towards which natural spawning cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

impl Category {
    pub const SPAWNING: [Category; 7] = [
        Category::Monster,
        Category::Creature,
        Category::Ambient,
        Category::Axolotls,
        Category::UndergroundWaterCreature,
        Category::WaterCreature,
        Category::WaterAmbient,
    ];
    /// Mobs of this category per 289 chunks (vanilla `MobCategory.max`).
    pub fn max(self) -> i32 {
        match self {
            Category::Monster => 70,
            Category::Creature => 10,
            Category::Ambient => 15,
            Category::Axolotls | Category::UndergroundWaterCreature | Category::WaterCreature => 5,
            Category::WaterAmbient => 20,
            Category::Misc => -1,
        }
    }
    pub fn friendly(self) -> bool {
        self != Category::Monster
    }
    pub fn persistent(self) -> bool {
        matches!(self, Category::Creature | Category::Misc)
    }
    /// Beyond this distance a mob that may despawn is removed at once.
    pub fn despawn_distance(self) -> i32 {
        if self == Category::WaterAmbient { 64 } else { 128 }
    }
    pub const NO_DESPAWN_DISTANCE: i32 = 32;
    pub fn name(self) -> &'static str {
        match self {
            Category::Monster => "monster",
            Category::Creature => "creature",
            Category::Ambient => "ambient",
            Category::Axolotls => "axolotls",
            Category::UndergroundWaterCreature => "underground_water_creature",
            Category::WaterCreature => "water_creature",
            Category::WaterAmbient => "water_ambient",
            Category::Misc => "misc",
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Vanilla `SpawnPlacementTypes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    None,
    OnGround,
    InWater,
    InLava,
}

/// Vanilla `Heightmap.Types`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heightmap {
    WorldSurfaceWg,
    WorldSurface,
    OceanFloorWg,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

pub struct MobType {
    pub name: &'static str,
    /// Bedrock actor identifier ("" when Bedrock has nothing to show for it).
    pub bedrock: &'static str,
    /// Vanilla entity class (simple name).
    pub class: &'static str,
    pub category: Category,
    pub width: f32,
    pub height: f32,
    pub eye: f32,
    pub flags: u16,
    /// Client tracking range in chunks.
    pub tracking: u8,
    /// Ticks between position updates sent to clients (`i32::MAX`: never).
    pub interval: u32,
    /// Default loot table ("" for none), e.g. "entities/cow".
    pub loot: &'static str,
    pub placement: Placement,
    pub heightmap: Heightmap,
    /// Default attributes: (attribute id, base value).
    pub attrs: &'static [(u8, f64)],
    /// Number of synched data values the Java client expects.
    pub data_len: u8,
    /// Vanilla base classes and interfaces (`types_gen::base` bits).
    pub base: u64,
    /// `EntityAttachment.PASSENGER` points (seats) at full size, unrotated.
    pub passenger: &'static [[f32; 3]],
    /// `EntityAttachment.VEHICLE`: where this type sits on what it rides.
    pub vehicle: [f32; 3],
}

impl MobType {
    pub const FIRE_IMMUNE: u16 = 1;
    pub const SUMMON: u16 = 2;
    pub const SAVE: u16 = 4;
    pub const PEACEFUL: u16 = 8;
    pub const FAR: u16 = 16;
    pub const DELTAS: u16 = 32;
    pub const LIVING: u16 = 64;

    #[inline]
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
    /// Whether the type's class extends or implements a vanilla base (`types_gen::base`).
    #[inline]
    pub fn is_a(&self, b: u64) -> bool {
        self.base & b != 0
    }
    /// The default value of an attribute, if this type has it.
    pub fn attr(&self, id: u8) -> Option<f64> {
        self.attrs.iter().find(|a| a.0 == id).map(|a| a.1)
    }
}

#[inline]
pub fn get(ty: u16) -> &'static MobType {
    &TYPES[ty as usize]
}

/// How many types there are.
#[cfg(test)]
pub fn get_count() -> u16 {
    TYPES.len() as u16
}

/// Entity type id by name ("zombie" or "minecraft:zombie").
pub fn by_name(name: &str) -> Option<u16> {
    static M: OnceLock<rustc_hash::FxHashMap<&'static str, u16>> = OnceLock::new();
    let m = M.get_or_init(|| TYPES.iter().enumerate().map(|(i, t)| (t.name, i as u16)).collect());
    m.get(name.strip_prefix("minecraft:").unwrap_or(name)).copied()
}

/// The type that is this actor on Bedrock ("minecraft:zombie"): the one of the same name, if others are shown
/// as it, too (a giant), or else the first of them.
pub fn by_bedrock(identifier: &str) -> Option<&'static MobType> {
    let mut all = TYPES.iter().filter(|t| t.bedrock == identifier && !identifier.is_empty());
    let first = all.next()?;
    let name = identifier.trim_start_matches("minecraft:");
    Some(std::iter::once(first).chain(all).find(|t| t.name == name).unwrap_or(first))
}

/// Members of one of vanilla's entity type tags ("undead", "skeletons"...) as the data packs
/// have them now, by id; empty if unknown.
pub fn tag(name: &str) -> &'static [u16] {
    static M: Reloaded<rustc_hash::FxHashMap<&'static str, Vec<u16>>> = Reloaded::new();
    let m = M.get_or_init(|| {
        TAGS.iter().map(|&(n, _)| (n, crate::data::entity_tags::get(n).types().to_vec())).collect()
    });
    m.get(name.strip_prefix("minecraft:").unwrap_or(name)).map_or(&[], |v| v)
}

#[inline]
pub fn is(ty: u16, tag_name: &str) -> bool {
    tag(tag_name).binary_search(&ty).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::types_gen::{attr, id, meta};

    #[test]
    fn table_matches_vanilla() {
        let z = get(id::ZOMBIE);
        assert_eq!(z.name, "zombie");
        assert_eq!(z.category, Category::Monster);
        assert_eq!((z.width, z.height), (0.6, 1.95));
        assert_eq!(z.attr(attr::MAX_HEALTH), Some(20.0));
        assert_eq!(z.attr(attr::FOLLOW_RANGE), Some(35.0));
        assert_eq!(by_name("minecraft:cow"), Some(id::COW));
        assert_eq!(get(id::VILLAGER).bedrock, "minecraft:villager_v2");
        assert!(is(id::ZOMBIE, "undead"));
        assert!(is(id::SKELETON, "skeletons"));
        assert!(!is(id::COW, "undead"));
        assert_eq!(meta::SHEEP_WOOL, 18);
        assert_eq!(meta::LIVING_ENTITY_HEALTH, 9);
    }
}
