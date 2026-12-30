//! A mount that came into the world in this very tick, for the one who sits on it.
//!
//! Clients hear of new entities at the end of a tick, all at once. Data packs that build their own
//! seats bring one, set the player on it and write something above the hotbar, in one function:
//! that hides "Press Left Shift to dismount", which the client writes there when it learns of the
//! seat. For that to come out as in vanilla, where it learns so at once, the line is written when
//! the player sits down, and what the pack wrote after it is written again after the client's own.

use super::*;
use crate::nbt::{Compound, Tag};
use crate::text::Text;

/// The mount, and what was written above the hotbar since.
pub(super) struct NewMount {
    vehicle: i32,
    above: Option<Text>,
}

impl Play {
    /// The player sits down on what the client is to hear of at the end of the tick.
    pub(super) fn sits_on_new(&mut self, vehicle: i32) {
        if !self.entities.contains(&vehicle) && !self.mobs.contains(&vehicle) {
            let mut key = Compound::new();
            key.insert("keybind", Tag::String("key.sneak".into()));
            self.raw_system_chat(&Text::tr("mount.onboard", vec![Text(Tag::Compound(key))]), true);
            self.new_mount = Some(Box::new(NewMount { vehicle, above: None }));
        }
    }

    /// Who rides something is told, but the client does not know it.
    pub(super) fn rides_unknown(&mut self, vehicle: i32, riders: &[i32]) {
        if !riders.contains(&self.id) && self.new_mount.as_ref().is_some_and(|m| m.vehicle == vehicle) {
            self.new_mount = None;
        }
    }

    /// Something is written above the hotbar.
    pub(super) fn above_hotbar(&mut self, text: &Text) {
        if let Some(m) = &mut self.new_mount {
            m.above = Some(text.clone());
        }
    }

    /// The client was told of new entities and who rides them.
    pub(super) fn knows_mount(&mut self) {
        if self.new_mount.as_ref().is_some_and(|m| self.entities.contains(&m.vehicle) || self.mobs.contains(&m.vehicle))
            && let Some(above) = self.new_mount.take().and_then(|m| m.above)
        {
            let with = self.with_low(&above);
            self.raw_system_chat(with.as_ref().unwrap_or(&above), true);
        }
    }
}
