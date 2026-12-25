//! With which items an event is told to a plugin (`hear-with`). One with a wand of its own is asked
//! about clicks with that wand, and costs nothing at all the others there are.

use super::Ev;
use std::collections::HashSet;

/// So many items one plugin can name for an event.
const MOST: usize = 4096;
/// The events that have an item in them: the one that is used, or else what is in the main hand.
const WITH_ITEM: [Ev; 6] = [Ev::Interact, Ev::BlockBreak, Ev::BlockHit, Ev::Swing, Ev::ItemRelease, Ev::Consume];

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
                return Err(format!("there is no item {id}"));
            }
            items.ids.insert(id);
        }
        Ok(items)
    }

    fn has(&self, id: &str) -> bool {
        self.ids.contains(id) || id.split_once(':').is_some_and(|(space, _)| self.of.iter().any(|o| o == space))
    }
}

/// What one plugin said of this, for each event it said it of.
#[derive(Default)]
pub struct Holding(Vec<(Ev, Items)>);

impl Holding {
    /// From now on the event comes with these items only; with none named, with any and with
    /// empty hands again.
    pub fn set(&mut self, ev: Ev, items: &[String]) -> Result<(), String> {
        if !WITH_ITEM.contains(&ev) {
            let all: Vec<String> = WITH_ITEM.iter().map(|&ev| super::times::For::Event(ev).name()).collect();
            return Err(format!("that event has no item in the hand: only {} do", all.join(", ")));
        }
        let read = Items::read(items)?;
        self.0.retain(|(of, _)| *of != ev);
        if !items.is_empty() {
            self.0.push((ev, read));
        }
        Ok(())
    }

    /// Whether the plugin is told of this event with that item (None: nothing in the hand).
    pub fn hears(&self, ev: Ev, item: Option<&str>) -> bool {
        self.0.iter().find(|(of, _)| *of == ev).is_none_or(|(_, items)| item.is_some_and(|id| items.has(id)))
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
        assert!(h.hears(Ev::Interact, None) && h.hears(Ev::Interact, Some("minecraft:stick")), "nothing was said");
        h.set(Ev::Interact, &said(&["stick", "gems:*", "tools:saw"])).unwrap();
        for (item, hears) in [("minecraft:stick", true), ("gems:wand", true), ("tools:saw", true), ("tools:axe", false), ("minecraft:stone", false), ("gemstones:wand", false)] {
            assert_eq!(h.hears(Ev::Interact, Some(item)), hears, "{item}");
        }
        assert!(!h.hears(Ev::Interact, None), "an empty hand");
        assert!(h.hears(Ev::BlockBreak, None), "it was said of another event");
        // The last word counts, a wrong one changes nothing.
        h.set(Ev::Interact, &said(&["minecraft:stone"])).unwrap();
        assert!(h.set(Ev::Interact, &said(&["minecraft:stonk"])).unwrap_err().contains("there is no item minecraft:stonk"));
        assert!(h.set(Ev::Interact, &said(&["No Id"])).is_err() && h.set(Ev::Interact, &said(&["*"])).is_err() && h.set(Ev::Interact, &said(&["A b:*"])).is_err());
        assert!(h.hears(Ev::Interact, Some("minecraft:stone")) && !h.hears(Ev::Interact, Some("minecraft:stick")));
        h.set(Ev::Interact, &[]).unwrap();
        assert!(h.hears(Ev::Interact, None));
        assert!(h.set(Ev::Join, &said(&["stick"])).unwrap_err().contains("on_interact, on_block_break"));
    }
}
