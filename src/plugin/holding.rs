//! With which items and on which blocks an event is told to a plugin (`hear-with`, `hear-on`). One with a wand
//! of its own is asked about clicks with that wand, one with a machine about clicks on it, and all the others
//! there are cost nothing.

use super::Ev;
use super::changes::{blocks_of, each_once};
use crate::world::follow::States;
use std::collections::HashSet;

/// So many items one plugin can name for an event.
const MOST: usize = 4096;
/// The events that have an item in them: the one that is used, or else what is in the main hand.
const WITH_ITEM: [Ev; 6] = [Ev::Interact, Ev::BlockBreak, Ev::BlockHit, Ev::Swing, Ev::ItemRelease, Ev::Consume];

/// The events that are about one block.
const ON_BLOCK: [Ev; 3] = [Ev::Interact, Ev::BlockBreak, Ev::BlockHit];

/// Items given by id (`minecraft:stick`, `gems:wand`) or all of a plugin's (`gems:*`).
struct Items {
    ids: HashSet<String>,
    of: Vec<String>,
}

impl Items {
    fn read(said: &[String]) -> Result<Items, String> {
        if said.len() > MOST {
            return Err(format!("{} items are too many: at most {MOST}", said.len()));
        }
        let mut items = Items { ids: HashSet::new(), of: Vec::new() };
        for said in said {
            // (`*` alone would be all of the game's own.)
            if said == "*" {
                return Err("name the plugin whose items you mean, as in gems:*".into());
            }
            let id = if said.contains(':') { said.clone() } else { format!("minecraft:{said}") };
            let (space, name) = id.split_once(':').unwrap_or_default();
            if name == "*" && crate::command::reader::valid_id(&format!("{space}:a")).is_some() {
                items.of.push(space.into());
                continue;
            }
            if crate::command::reader::valid_id(&id).is_none() {
                return Err(format!("\"{said}\" is no id of an item"));
            }
            // (An item of another plugin's may only be there later.)
            if space == "minecraft" && crate::data::items::item_id(name).is_none_or(|i| i == 0) {
                return Err(super::near::not_item(format!("there is no item {id}"), &id));
            }
            items.ids.insert(id);
        }
        Ok(items)
    }

    fn has(&self, id: &str) -> bool {
        self.ids.contains(id) || id.split_once(':').is_some_and(|(space, _)| self.of.iter().any(|o| o == space))
    }
}

/// Blocks by id, by tag or all of a plugin's, and their states.
struct Blocks {
    said: Vec<String>,
    states: States,
}

impl Blocks {
    fn read(said: &[String]) -> Result<Blocks, String> {
        let mut states = States::default();
        blocks_of(said, |_, b| {
            (b.base..b.base + b.state_count()).for_each(|s| states.add(s));
            Ok(())
        })?;
        let mut said = said.to_vec();
        each_once(&mut said);
        Ok(Blocks { said, states })
    }
}

/// What one plugin said of this, for each event it said it of.
#[derive(Default)]
pub struct Holding {
    items: Vec<(Ev, Items)>,
    blocks: Vec<(Ev, Blocks)>,
}

fn names(of: &[Ev]) -> String {
    of.iter().map(|&ev| super::times::For::Event(ev).name()).collect::<Vec<_>>().join(", ")
}

impl Holding {
    /// From now on the event comes with these items only; with none named, with any and with
    /// empty hands again.
    pub fn set(&mut self, ev: Ev, items: &[String]) -> Result<(), String> {
        if !WITH_ITEM.contains(&ev) {
            return Err(format!("that event has no item in the hand: only {} do", names(&WITH_ITEM)));
        }
        let read = Items::read(items)?;
        self.items.retain(|(of, _)| *of != ev);
        if !items.is_empty() {
            self.items.push((ev, read));
        }
        Ok(())
    }

    /// From now on the event comes for these blocks only; with none named, for any again.
    pub fn set_blocks(&mut self, ev: Ev, kinds: &[String]) -> Result<(), String> {
        if !ON_BLOCK.contains(&ev) {
            return Err(format!("that event is not about a block: only {} are", names(&ON_BLOCK)));
        }
        let read = Blocks::read(kinds)?;
        self.blocks.retain(|(of, _)| *of != ev);
        if !kinds.is_empty() {
            self.blocks.push((ev, read));
        }
        Ok(())
    }

    /// The tags have other blocks in them now. (What is not there any more is no block.)
    pub fn tags_changed(&mut self) {
        for (_, b) in &mut self.blocks {
            b.states = States::default();
            for kind in &b.said {
                if let Ok(there) = Blocks::read(std::slice::from_ref(kind)) {
                    b.states.add_all(&there.states);
                }
            }
        }
    }

    /// Whether the plugin is told of this event with that item (None: nothing in the hand) on that
    /// block (None: on none). Where it named both items and blocks, one of the two is enough.
    pub fn hears(&self, ev: Ev, item: Option<&str>, block: Option<u16>) -> bool {
        let items = self.items.iter().find(|(of, _)| *of == ev).map(|(_, items)| item.is_some_and(|id| items.has(id)));
        let blocks = self.blocks.iter().find(|(of, _)| *of == ev).map(|(_, blocks)| block.is_some_and(|s| blocks.states.has(s)));
        match (items, blocks) {
            (None, None) => true,
            (items, blocks) => items == Some(true) || blocks == Some(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn an_event_comes_with_the_items_that_were_named() {
        let mut h = Holding::default();
        assert!(h.hears(Ev::Interact, None, None) && h.hears(Ev::Interact, Some("minecraft:stick"), None), "nothing was said");
        h.set(Ev::Interact, &said(&["stick", "gems:*", "tools:saw"])).unwrap();
        for (item, hears) in [("minecraft:stick", true), ("gems:wand", true), ("tools:saw", true), ("tools:axe", false), ("minecraft:stone", false), ("gemstones:wand", false)] {
            assert_eq!(h.hears(Ev::Interact, Some(item), None), hears, "{item}");
        }
        assert!(!h.hears(Ev::Interact, None, None), "an empty hand");
        assert!(h.hears(Ev::BlockBreak, None, None), "it was said of another event");
        // The last word counts, a wrong one changes nothing.
        h.set(Ev::Interact, &said(&["minecraft:stone"])).unwrap();
        assert!(h.set(Ev::Interact, &said(&["minecraft:stonk"])).unwrap_err().contains("there is no item minecraft:stonk"));
        assert!(h.set(Ev::Interact, &said(&["No Id"])).is_err() && h.set(Ev::Interact, &said(&["*"])).is_err() && h.set(Ev::Interact, &said(&["A b:*"])).is_err());
        assert!(h.hears(Ev::Interact, Some("minecraft:stone"), None) && !h.hears(Ev::Interact, Some("minecraft:stick"), None));
        h.set(Ev::Interact, &[]).unwrap();
        assert!(h.hears(Ev::Interact, None, None));
        assert!(h.set(Ev::Join, &said(&["stick"])).unwrap_err().contains("on_interact, on_block_break"));
    }

    #[test]
    fn an_event_comes_for_the_blocks_that_were_named() {
        let state = |id: &str| Some(crate::data::blocks::registry().block(id).unwrap().default);
        let (bell, stone, bed) = (state("bell"), state("stone"), state("red_bed"));
        let mut h = Holding::default();
        h.set_blocks(Ev::Interact, &said(&["bell", "#minecraft:beds"])).unwrap();
        assert_eq!([bell, bed, stone, None].map(|b| h.hears(Ev::Interact, Some("minecraft:stick"), b)), [true, true, false, false]);
        assert!(h.hears(Ev::BlockHit, None, stone), "it was said of another event");
        // All states of a block, not only the one it is placed in.
        assert!(h.hears(Ev::Interact, None, bell.map(|s| s + 1)));
        // With items named as well, one of the two is enough.
        h.set(Ev::Interact, &said(&["stick"])).unwrap();
        assert_eq!([(Some("minecraft:stick"), stone), (None, bell), (None, stone), (Some("minecraft:stick"), None)].map(|(i, b)| h.hears(Ev::Interact, i, b)), [true, true, false, true]);
        h.tags_changed();
        assert!(h.hears(Ev::Interact, None, bed) && !h.hears(Ev::Interact, None, stone));
        // A wrong one changes nothing, and none brings all of them back.
        assert!(h.set_blocks(Ev::Interact, &said(&["stonk"])).unwrap_err().contains("there is no block stonk"));
        assert!(h.set_blocks(Ev::Swing, &said(&["bell"])).unwrap_err().contains("on_interact, on_block_break, on_block_hit"));
        assert!(h.hears(Ev::Interact, None, bell) && !h.hears(Ev::Interact, None, stone));
        h.set(Ev::Interact, &[]).unwrap();
        h.set_blocks(Ev::Interact, &[]).unwrap();
        assert!(h.hears(Ev::Interact, None, stone) && h.hears(Ev::Interact, None, None));
    }
}
