//! Dimensions (vanilla `dimension_type`: overworld, the_nether, the_end).
//!
//! Every dimension's chunks use the same storage: 24 sections from y -64 to 320 (so code
//! indexing blocks by `MIN_Y` works everywhere). A dimension's own build range is a window
//! into that storage; the sections outside it stay empty. Disk and network formats only
//! ever see the window.

use super::MIN_Y;
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub enum Dim {
    #[default]
    Overworld = 0,
    Nether = 1,
    End = 2,
}

pub const ALL: [Dim; 3] = [Dim::Overworld, Dim::Nether, Dim::End];

impl Dim {
    /// The dimension's id (`minecraft:the_nether`...).
    pub fn key(self) -> &'static str {
        ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"][self as usize]
    }

    /// From an id, with or without the namespace, or a pre-1.16 numeric id (0, -1, 1).
    pub fn from_key(s: &str) -> Option<Dim> {
        match s.strip_prefix("minecraft:").unwrap_or(s) {
            "overworld" | "0" => Some(Dim::Overworld),
            "the_nether" | "-1" => Some(Dim::Nether),
            "the_end" | "1" => Some(Dim::End),
            _ => None,
        }
    }

    /// Every dimension, in vanilla's tick order.
    pub const ALL: [Dim; 3] = ALL;

    pub fn index(self) -> usize {
        self as usize
    }

    /// Bedrock's dimension id.
    pub fn bedrock_id(self) -> i32 {
        self as i32
    }

    pub fn min_y(self) -> i32 {
        if self == Dim::Overworld { -64 } else { 0 }
    }

    pub fn height(self) -> i32 {
        if self == Dim::Overworld { 384 } else { 256 }
    }

    /// One past the highest block a player can place.
    pub fn max_y(self) -> i32 {
        self.min_y() + self.height()
    }

    /// `logical_height`: portals and teleports stay below it.
    pub fn logical_height(self) -> i32 {
        match self {
            Dim::Overworld => 384,
            Dim::Nether => 128,
            Dim::End => 256,
        }
    }

    pub fn has_skylight(self) -> bool {
        self != Dim::Nether
    }

    pub fn has_ceiling(self) -> bool {
        self == Dim::Nether
    }

    /// Distances scale by this when travelling between dimensions.
    pub fn coordinate_scale(self) -> f64 {
        if self == Dim::Nether { 8.0 } else { 1.0 }
    }

    /// Whether `y` is inside the build range.
    pub fn contains_y(self, y: i32) -> bool {
        (self.min_y()..self.max_y()).contains(&y)
    }

    /// The storage index of the range's lowest section.
    pub fn first_section(self) -> usize {
        ((self.min_y() - MIN_Y) >> 4) as usize
    }

    /// How many sections the range has.
    pub fn sections(self) -> usize {
        (self.height() >> 4) as usize
    }

    /// The range's sections, as storage indices.
    pub fn section_range(self) -> Range<usize> {
        self.first_section()..self.first_section() + self.sections()
    }

    /// The range's light sections (one more below and above), as storage light indices.
    pub fn light_range(self) -> Range<usize> {
        self.first_section()..self.first_section() + self.sections() + 2
    }

    /// Storage heightmaps count from `MIN_Y`; vanilla's from the dimension's `min_y`.
    pub fn heightmap_offset(self) -> u16 {
        (self.min_y() - MIN_Y) as u16
    }

    /// Sub-chunks a Bedrock client keeps (its Nether is 128 blocks tall).
    pub fn bedrock_sections(self) -> usize {
        if self == Dim::Nether { 8 } else { self.sections() }
    }

    /// The folder holding the dimension's `region`, `entities` and `poi` folders: 26.x's
    /// `dimensions/minecraft/<name>`, or the older layout if only that exists.
    pub fn folder(self, world: &Path) -> PathBuf {
        let modern = world.join("dimensions/minecraft").join(self.key().trim_start_matches("minecraft:"));
        let legacy = match self {
            Dim::Overworld => world.to_path_buf(),
            Dim::Nether => world.join("DIM-1"),
            Dim::End => world.join("DIM1"),
        };
        if !modern.exists() && legacy.join("region").exists() { legacy } else { modern }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        assert_eq!(Dim::Overworld.section_range(), 0..24);
        assert_eq!(Dim::Nether.section_range(), 4..20);
        assert_eq!(Dim::End.light_range(), 4..22);
        assert_eq!(Dim::Nether.heightmap_offset(), 64);
        assert_eq!(Dim::from_key("minecraft:the_end"), Some(Dim::End));
        assert_eq!(Dim::from_key("-1"), Some(Dim::Nether));
    }
}
