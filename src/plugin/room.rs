//! How much of the room for what plugins add is taken, for `/plugins room`. Java's game takes no
//! new blocks from a server: each plugin block is shown as a state of a vanilla block that nobody
//! needs (`data::java_blocks`), and there are only so many of those for each kind of block. All but
//! liquids go on past the last one, as entities.

use super::content;
use crate::data::blocks::{self, Body, Shape};
use crate::data::java_blocks::{self, Form, Pool};
use std::collections::BTreeMap;

/// One kind of thing plugins add: how many there are, and how many there can be.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub what: &'static str,
    pub taken: usize,
    pub of: usize,
    /// How many there are beyond those, which Java players see all the same.
    pub beyond: usize,
    /// Whether there can be more of them than that.
    pub goes_on: bool,
}

impl Room {
    fn new(what: &'static str, taken: usize, of: usize) -> Room {
        Room { what, taken, of, beyond: 0, goes_on: false }
    }

    fn percent(&self) -> usize {
        self.taken * 100 / self.of.max(1)
    }

    /// Whether the next plugin may find no room.
    pub fn is_tight(&self) -> bool {
        !self.goes_on && self.percent() >= 90
    }

    pub fn said(&self) -> String {
        let color = match self.percent() {
            90.. if !self.goes_on => "§c",
            70.. => "§e",
            _ => "§a",
        };
        let beyond = if self.beyond > 0 { format!(", and §e{}§r more", self.beyond) } else { String::new() };
        format!("{}: {color}{}§r of {}{beyond}", self.what, self.taken, self.of)
    }
}

/// What the blocks of a pool are called. (The order is the one they are told in.)
fn kind(pool: Pool) -> (u8, &'static str) {
    match (pool.form, pool.wet) {
        (Form::Solid, _) => (0, "Solid blocks, each way they turn and look"),
        (Form::Open, false) => (1, "Blocks with a model or see-through ones, the same way"),
        (Form::Open, true) => (2, "The same in water"),
        (Form::Slab, _) => (3, "Low blocks (half a block high)"),
        (Form::Rod(_), _) => (4, "Rods, and posts of fences and walls"),
        (Form::Panel(_), _) => (5, "Boards on walls"),
        (Form::Flat, false) => (6, "Sheets, plates, rails and levels of liquids"),
        (Form::Flat, true) => (7, "Rails, ladders and liquids in water"),
        (Form::Plant, _) => (8, "Plants, each stage, torches and levers"),
        (Form::Climbed, _) => (9, "Ladders and climbing plants"),
        (Form::Barrier(_), _) => (10, "Fences and walls"),
        (Form::Like(Shape::Stairs, _), _) => (11, "Stairs"),
        (Form::Like(Shape::Halves, _), _) => (12, "Slabs"),
        (Form::Like(Shape::Door(_), _), _) => (13, "Doors (of the material with the fewest left)"),
        (Form::Like(Shape::Trapdoor(_), _), _) => (14, "Trapdoors (of the material with the fewest left)"),
        (Form::Like(Shape::Gate, _), _) => (15, "Fence gates"),
        (Form::Like(Shape::Pane, _), _) => (16, "Panes and bars"),
        (Form::Like(Shape::Chain, _), _) => (17, "Chains"),
        (Form::Like(Shape::Lantern, _), _) => (18, "Lanterns"),
        (Form::Like(Shape::Button(_), _), _) => (19, "Buttons (of the material with the fewest left)"),
        (Form::OnWall(_), _) => (20, "Buttons, levers and torches on walls"),
        (Form::Hanging, _) => (21, "Levers on ceilings"),
        (Form::Like(Shape::Bed(_), _), _) => (22, "Beds"),
        (Form::Leaves(_), _) => (23, "Leaves that shake in a storm"),
        (Form::Like(..), _) => (24, "Others"),
    }
}

/// The fullest pool of each kind. (A block takes from several, one for each side a board can hang
/// on: the first that is full stops the next block.)
fn of_blocks(bodies: &[Body]) -> Vec<Room> {
    let mut kinds: BTreeMap<u8, Room> = BTreeMap::new();
    for (pool, (taken, beyond)) in java_blocks::taken(bodies) {
        let (place, what) = kind(pool);
        let room = Room { beyond, goes_on: true, ..Room::new(what, taken, pool.capacity()) };
        let known = kinds.entry(place).or_insert_with(|| room.clone());
        if (room.taken * known.of, room.beyond) > (known.taken * room.of, known.beyond) {
            *known = room;
        }
    }
    kinds.into_values().collect()
}

/// All kinds of which there is something.
pub fn rooms() -> Vec<Room> {
    let bodies: Vec<Body> = blocks::registry().custom().map(|(c, ..)| c.body()).collect();
    let states = Room::new("Blocks in all, each way they can be", bodies.iter().map(|b| b.states()).sum(), blocks::MAX_CUSTOM);
    let mut out = vec![states];
    out.extend(of_blocks(&bodies));
    if let Some(all) = content::get() {
        out.push(Room::new("Items, blocks' among them", all.items.len(), content::MAX_ITEMS));
        out.push(Room::new("Models", all.models.len(), super::models::MAX_MODELS));
        out.push(Room::new("Icons in text", all.icons.len(), content::MAX_ICONS));
        out.push(Room::new("Pictures for menus", all.menu_pictures().len(), super::menu_pictures::MAX_PICTURES));
        out.push(Room::new("Places for items on drawn screens", super::item_boards::places(all.item_boards()), super::item_boards::MAX_PLACES));
    }
    out.retain(|r| r.taken > 0);
    out
}

/// Who adds the most ways blocks can be, the most first.
pub fn takers() -> Vec<(String, usize)> {
    let mut by_plugin: BTreeMap<&str, usize> = BTreeMap::new();
    for (c, ..) in blocks::registry().custom() {
        *by_plugin.entry(c.name.split(':').next().unwrap_or(c.name)).or_default() += c.body().states();
    }
    let mut out: Vec<(String, usize)> = by_plugin.into_iter().map(|(p, n)| (p.to_string(), n)).collect();
    out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out
}

/// The blocks for which there was no room: those that Java players see as one of the game's, and
/// those that entities show them (`java::conn::apart`).
pub fn without() -> (Vec<&'static str>, Vec<&'static str>) {
    let all: Vec<_> = blocks::registry().custom().map(|(c, ..)| c).collect();
    let bodies: Vec<Body> = all.iter().map(|c| c.body()).collect();
    let none = all.iter().zip(java_blocks::find_room(&bodies)).filter(|(_, room)| !room.is_whole()).map(|(c, _)| *c);
    let (apart, plain): (Vec<&blocks::Custom>, Vec<&blocks::Custom>) = none.partition(|c| java_blocks::goes_on(c.body()));
    let drawn = apart.into_iter().filter(|c| c.look != blocks::Look::Unseen);
    (plain.into_iter().map(|c| c.name).collect(), drawn.map(|c| c.name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fullest_of_a_kind_is_told() {
        let cube = Body::default();
        let some = of_blocks(&[cube; 3]);
        assert_eq!(some, [Room { goes_on: true, ..Room::new("Solid blocks, each way they turn and look", 3, 1325) }]);
        assert!(!some[0].is_tight() && some[0].said().ends_with("§a3§r of 1325"), "{}", some[0].said());
        // More of those than Java has states for are shown all the same, with one of the states for all.
        let many = of_blocks(&[cube; 1400]);
        assert!(many[0].said().ends_with("§e1325§r of 1325, and §e76§r more") && !many[0].is_tight(), "{}", many[0].said());
        // So are those of the shapes that few find room for.
        let stairs = Body { shape: Shape::Stairs, look: blocks::Look::SeeThrough, wet: true, ..cube };
        let many = of_blocks(&[stairs; 100]);
        assert_eq!(many, [Room { beyond: 97, goes_on: true, ..Room::new("Stairs", 4, 4) }]);
        assert!(!many[0].is_tight());
        // What has an end is told in time.
        assert!(Room::new("Items", 9, 10).is_tight() && Room::new("Items", 9, 10).said().contains("§c9§r of 10"));
    }
}
