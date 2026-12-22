//! Blocks of plugins that are not here. A world outlives its plugins: one may be missing for
//! a day, or wait for a new version after the server was updated. Its blocks must not be
//! gone for good by then, so a chunk keeps what it cannot read: such a block stands as
//! bedrock, which nobody breaks by accident, and is saved as what it was. When the plugin is
//! back, so are its blocks.

use crate::data::generated as ids;
use crate::nbt::{Compound, Tag};
use parking_lot::Mutex;
use std::collections::BTreeSet;

/// What stands in the place of a block nobody knows.
pub const STAND_IN: u16 = ids::BEDROCK;

/// The blocks of a chunk that no plugin here knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Missing {
    /// The blocks as they were saved.
    palette: Vec<Tag>,
    /// Where each of them is (section, place in it) and which one, in that order.
    cells: Vec<(u16, u16, u16)>,
}

/// Whose blocks were found missing since the server started, to tell the owner. (Tests run
/// side by side in one process, and each has a world of its own.)
fn found<R>(f: impl FnOnce(&mut BTreeSet<String>) -> R) -> R {
    #[cfg(not(test))]
    {
        static WHOSE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
        f(&mut WHOSE.lock())
    }
    #[cfg(test)]
    {
        thread_local!(static WHOSE: Mutex<BTreeSet<String>> = const { Mutex::new(BTreeSet::new()) });
        WHOSE.with(|w| f(&mut w.lock()))
    }
}

/// The plugins (or mods) that blocks in this world belong to and that are not here.
pub fn whose() -> Vec<String> {
    found(|w| w.iter().cloned().collect())
}

/// A saved block nobody here knows that belongs to a plugin (`create:shaft`): its name. A
/// block of the game's own that is not known is an old name, and not worth keeping.
pub fn stranger(saved: &Tag) -> Option<&str> {
    let name = match saved {
        Tag::String(s) => s.as_str(),
        Tag::Compound(c) => c.str("id").or_else(|| c.str("Name"))?,
        _ => return None,
    };
    let (plugin, _) = name.split_once(':')?;
    if plugin.is_empty() || plugin == "minecraft" {
        return None;
    }
    if found(|w| !w.contains(plugin) && w.insert(plugin.to_string())) {
        log::warn!("The world has blocks of {plugin}, which is not here: they stand as bedrock and are kept until it is back");
    }
    Some(name)
}

impl Missing {
    /// Keep a block of a section's palette: its number, for `at`.
    pub fn keep(&mut self, saved: &Tag) -> u16 {
        // (In full, as chunks hold their palettes.)
        let saved = match saved {
            Tag::String(name) => {
                let mut c = Compound::new();
                c.insert("id", Tag::String(name.clone()));
                Tag::Compound(c)
            }
            other => other.clone(),
        };
        let k = self.palette.iter().position(|t| *t == saved).unwrap_or_else(|| {
            self.palette.push(saved);
            self.palette.len() - 1
        });
        k as u16
    }

    /// Block `k` was at place `i` (y << 8 | z << 4 | x) of section `si`. Sections come in
    /// any order, places in theirs.
    pub fn at(&mut self, si: usize, i: usize, k: u16) {
        self.cells.push((si as u16, i as u16, k));
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The missing blocks of section `si`: where, and as they were saved.
    pub fn of(&self, si: usize) -> impl Iterator<Item = (usize, &Tag)> {
        self.cells.iter().filter(move |c| c.0 as usize == si).map(|c| (c.1 as usize, &self.palette[c.2 as usize]))
    }
}
