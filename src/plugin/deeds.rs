//! What plugins did to players and to the server that is not to outlast them: a player who may
//! fly, a night that only one player sees, a face that is not theirs. Everybody can have only one
//! of each, so it belongs to the plugin that did it last, and ends when that one stops while the
//! others go on. (When all of them stop, all of it ends.)

use crate::world::dim::Dim;
use std::collections::BTreeMap;
use std::sync::Arc;

/// One such thing. The numbers are players' ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Deed {
    Flight(i32),
    /// They lie or crawl (`set-pose`).
    Flat(i32),
    Hidden(i32),
    /// Some do not see their body (`keep-out-of-view`).
    OutOfView(i32),
    Unnoticed(i32),
    Time(i32),
    Weather(i32),
    /// What one of the world's clocks shows them, by its place among them.
    Clock(i32, usize),
    Border(i32),
    ListName(i32),
    ListOrder(i32),
    NameTag(i32),
    Disguise(i32),
    Skin(i32),
    /// An animation of their body.
    Moves(i32),
    /// Seeing their own body.
    OwnBody(i32),
    /// A colour over their screen.
    Fade(i32),
    /// A screen of the game's own that was opened for them.
    Screen(i32),
    /// A block that they are shown and that is not there.
    Block(i32, Dim, [i32; 3]),
    /// A sea with waves (`show-sea`).
    Sea(i32),
    /// Leaves that shake as in a storm.
    StormLeaves(i32),
    /// Where their compass points.
    Compass(i32),
    /// How far they are shown the world.
    View(i32),
    /// Their view shakes.
    Shaking(i32),
    /// What they see is nearer.
    Zoom(i32),
    /// Their spyglass does not bring things as near as others.
    Spyglass(i32),
    /// What the server list says.
    ServerList,
    /// The look a biome wears.
    BiomeLook(u8),
    /// How many mobs of a category turn up in a dimension by themselves.
    Spawning(Dim, u8),
    /// An entity that is there for the moment (`set-saved`), by its id.
    Entity(i32),
}

impl Deed {
    /// The player it was done to.
    fn player(self) -> Option<i32> {
        match self {
            Deed::Flight(id)
            | Deed::Flat(id)
            | Deed::Hidden(id)
            | Deed::OutOfView(id)
            | Deed::Unnoticed(id)
            | Deed::Time(id)
            | Deed::Weather(id)
            | Deed::Clock(id, _)
            | Deed::Border(id) => Some(id),
            Deed::ListName(id) | Deed::ListOrder(id) | Deed::NameTag(id) | Deed::Disguise(id) | Deed::Skin(id) | Deed::Moves(id) => Some(id),
            Deed::OwnBody(id) | Deed::Fade(id) | Deed::Screen(id) | Deed::Block(id, ..) | Deed::Sea(id) | Deed::StormLeaves(id) => Some(id),
            Deed::Compass(id) | Deed::View(id) | Deed::Shaking(id) | Deed::Zoom(id) | Deed::Spyglass(id) => Some(id),
            Deed::ServerList | Deed::BiomeLook(_) | Deed::Spawning(..) | Deed::Entity(_) => None,
        }
    }
}

/// Entities come and go without a word: they are looked through when there are twice as many as
/// the last time, and this many at least.
const LOOK: usize = 4_096;

/// Whose each of them is.
#[derive(Default)]
pub struct Deeds {
    by: BTreeMap<Deed, Arc<str>>,
    /// How many entities there may be before they are looked through.
    look: usize,
    entities: usize,
}

impl Deeds {
    /// A plugin did this, or took it back (whoever did it). True when it is time to say which
    /// entities are still there (`keep_entities`).
    pub fn note(&mut self, plugin: &str, what: Deed, done: bool) -> bool {
        let had = match done {
            true if self.by.get(&what).is_some_and(|p| **p == *plugin) => return false,
            // (A plugin has many of them: its name is kept once for those of a kind.)
            true => {
                let name = self.by.range(..what).next_back().map(|(_, p)| p).filter(|p| ***p == *plugin).cloned();
                self.by.insert(what, name.unwrap_or_else(|| plugin.into()))
            }
            false => self.by.remove(&what),
        };
        if matches!(what, Deed::Entity(_)) {
            self.entities = (self.entities + done as usize).saturating_sub(had.is_some() as usize);
        }
        self.entities > self.look.max(LOOK)
    }

    /// Forget the entities that are gone.
    pub fn keep_entities(&mut self, there: impl Fn(i32) -> bool) {
        self.by.retain(|d, _| !matches!(d, Deed::Entity(id) if !there(*id)));
        self.count();
        self.look = self.entities * 2;
    }

    fn count(&mut self) {
        self.entities = self.by.range(Deed::Entity(i32::MIN)..=Deed::Entity(i32::MAX)).count();
    }

    /// All that is a plugin's: it is nobody's from now on.
    pub fn take(&mut self, plugin: &str) -> Vec<Deed> {
        let its = self.by.extract_if(.., |_, p| **p == *plugin).map(|(d, _)| d).collect();
        self.count();
        its
    }

    /// All of it, whosever it is.
    pub fn take_all(&mut self) -> Vec<Deed> {
        std::mem::take(self).by.into_keys().collect()
    }

    /// A player left.
    pub fn forget(&mut self, player: i32) {
        self.by.retain(|d, _| d.player() != Some(player));
    }

    /// A player sees all blocks as they are again.
    pub fn forget_blocks(&mut self, player: i32) {
        self.by.retain(|d, _| !matches!(d, Deed::Block(id, ..) if *id == player));
    }

    /// Whose something is.
    #[cfg(test)]
    pub fn whose(&self, what: Deed) -> Option<&str> {
        self.by.get(&what).map(|p| &**p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_has_it() {
        let mut d = Deeds::default();
        let block = Deed::Block(7, Dim::default(), [1, 2, 3]);
        for what in [Deed::Flight(7), Deed::Flight(8), Deed::ServerList, block] {
            d.note("a", what, true);
        }
        d.note("b", Deed::Flight(7), true);
        d.note("b", Deed::Time(7), true);
        assert_eq!((d.whose(Deed::Flight(7)), d.whose(Deed::Flight(8))), (Some("b"), Some("a")));
        // Taken back by whoever: it is nobody's.
        d.note("a", Deed::Time(7), false);
        assert_eq!(d.take("b"), [Deed::Flight(7)]);
        assert!(d.take("b").is_empty());
        d.forget_blocks(7);
        assert_eq!(d.whose(block), None);
        d.forget(8);
        assert_eq!(d.take("a"), [Deed::ServerList]);
    }

    /// A plugin may make entities for the moment all day long.
    #[test]
    fn entities_that_are_gone_are_forgotten() {
        let mut d = Deeds::default();
        let mut looks = 0;
        for id in 0..100_000 {
            if d.note("a", Deed::Entity(id), true) {
                looks += 1;
                d.keep_entities(|e| e > id - 10);
            }
            assert!(d.entities <= LOOK + 1);
        }
        assert!((10..30).contains(&looks), "{looks}");
        assert_eq!(d.entities, d.by.len());
        d.note("a", Deed::Entity(99_999), false);
        assert_eq!(d.entities, d.by.len());
        assert!(!d.take("a").is_empty() && d.entities == 0);
    }
}
