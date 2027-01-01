//! What a mob looked at while it was thought ahead, and what has changed since.
//!
//! The turns of a level's mobs come one after another, and each sees what those before it did
//! (`sim/turns.rs`). To use every core, mobs are thought ahead on copies, many at once, all on
//! the picture as it is at that moment (`sim/ahead.rs`). Whatever such a mob reads of others
//! is noted here, by the scene, the blocks and the points of interest themselves, so that no
//! mob code has to know of it. When its real turn comes and nothing in its notes has changed,
//! it would think exactly the same again: the copy takes its place. If something has, it has
//! its turn as ever.
//!
//! Notes may say too much (then a thought is thrown away for nothing), never too little.

use super::boxes::Boxes;
use super::scene::Kinds;
use crate::game::physics::Aabb;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, RefCell};

/// Parts of the scene that are noted, and change, as a whole.
pub mod part {
    /// The list of all players.
    pub const PLAYERS: u32 = 1;
    /// The entities others collide with.
    pub const SOLIDS: u32 = 1 << 1;
    /// Who is there at all (somebody was looked for and not found).
    pub const PRESENT: u32 = 1 << 2;
    /// The caravans of llamas.
    pub const LLAMAS: u32 = 1 << 3;
    pub const OPEN: u32 = 1 << 4;
    pub const MOVES: u32 = 1 << 5;
    pub const RIDERS: u32 = 1 << 6;
    pub const RAIDS: u32 = 1 << 7;
    pub const TEAMS: u32 = 1 << 8;
    /// Points of interest (these have a number of their own, `Poi::version`).
    pub const POI: u32 = 1 << 9;
    /// Where entities tick.
    pub const TICKING: u32 = 1 << 10;
    /// Plugins' solid structures, for those who are near one or ask about a certain one.
    pub const SHIPS: u32 = 1 << 11;
    /// Which land these are near to (`Ship::land`).
    pub const SHIPS_LAND: u32 = 1 << 12;
}

/// Everything one mob looked at.
#[derive(Debug, Default)]
pub struct Notes {
    pub parts: u32,
    /// It did something that can't be done ahead (it drew from the dice of the world).
    pub spoiled: bool,
    /// Whether it asked if there are dropped items, and what it heard.
    pub any_items: Option<bool>,
    /// It looked for dropped items in any way.
    pub items: bool,
    /// Entities and dropped items looked up by id, there or not.
    ids: Vec<i32>,
    /// The same of what only its own kind reads (villagers, traders, llamas).
    kin: Vec<i32>,
    /// Where it looked for entities, and for dropped items.
    areas: Vec<(Aabb, Kinds)>,
    item_areas: Vec<Aabb>,
    /// The chunks it read, and whether they were loaded.
    pub chunks: Vec<(i32, i32, bool)>,
    /// The hives it asked about, and whether they were full.
    pub hives: Vec<([i32; 3], bool)>,
}

impl Notes {
    const EMPTY: Notes = Notes {
        parts: 0,
        spoiled: false,
        any_items: None,
        items: false,
        ids: Vec::new(),
        kin: Vec::new(),
        areas: Vec::new(),
        item_areas: Vec::new(),
        chunks: Vec::new(),
        hives: Vec::new(),
    };

    /// Bring what will be compared to this core.
    #[inline]
    pub fn fetch(&self) {
        self.areas.first().into_iter().for_each(crate::game::crew::fetch);
        self.item_areas.first().into_iter().for_each(crate::game::crew::fetch);
        self.ids.first().into_iter().for_each(crate::game::crew::fetch);
        self.chunks.first().into_iter().for_each(crate::game::crew::fetch);
    }

    /// Take over what `new` has, in no more room than that needs: every mob keeps its notes.
    fn write(&mut self, new: &Notes) {
        fn all<T: Copy>(to: &mut Vec<T>, from: &[T]) {
            to.clear();
            to.reserve_exact(from.len());
            to.extend_from_slice(from);
        }
        (self.parts, self.spoiled, self.any_items, self.items) = (new.parts, new.spoiled, new.any_items, new.items);
        all(&mut self.ids, &new.ids);
        all(&mut self.kin, &new.kin);
        all(&mut self.areas, &new.areas);
        all(&mut self.item_areas, &new.item_areas);
        all(&mut self.chunks, &new.chunks);
        all(&mut self.hives, &new.hives);
    }

    fn clear(&mut self) {
        (self.parts, self.spoiled, self.any_items, self.items) = (0, false, None, false);
        self.ids.clear();
        self.kin.clear();
        self.areas.clear();
        self.item_areas.clear();
        self.chunks.clear();
        self.hives.clear();
    }
}

thread_local! {
    static TAKING: Cell<bool> = const { Cell::new(false) };
    static NOTES: RefCell<Notes> = const { RefCell::new(Notes::EMPTY) };
}

/// Whether this thread is thinking a mob ahead.
#[inline]
pub fn taking() -> bool {
    TAKING.get()
}

/// Think ahead: `f`. What it looked at goes to `notes`, over what is there.
pub fn take(notes: &mut Notes, f: impl FnOnce()) {
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            TAKING.set(false);
        }
    }
    let over = Over;
    NOTES.with_borrow_mut(Notes::clear);
    // Dice that are not the mob's own are everybody's: whoever rolls them has to wait for its
    // turn, and they are put back.
    let dice = fastrand::get_seed();
    TAKING.set(true);
    f();
    drop(over);
    NOTES.with_borrow(|n| notes.write(n));
    if fastrand::get_seed() != dice {
        notes.spoiled = true;
        fastrand::seed(dice);
    }
}

#[inline]
fn note(f: impl FnOnce(&mut Notes)) {
    if taking() {
        NOTES.with_borrow_mut(f);
    }
}

fn add<T: PartialEq>(list: &mut Vec<T>, t: T) {
    if !list.contains(&t) {
        list.push(t);
    }
}

#[inline]
pub fn part(p: u32) {
    note(|n| n.parts |= p);
}
#[inline]
pub fn spoil() {
    note(|n| n.spoiled = true);
}
#[inline]
pub fn id(id: i32) {
    note(|n| add(&mut n.ids, id));
}
#[inline]
pub fn kin(id: i32) {
    note(|n| add(&mut n.kin, id));
}
#[inline]
pub fn area(a: &Aabb) {
    area_of(a, Kinds::Any);
}
/// It looked for entities of some kinds there.
#[inline]
pub fn area_of(a: &Aabb, kinds: Kinds) {
    note(|n| n.areas.push((*a, kinds)));
}
#[inline]
pub fn item_area(a: &Aabb) {
    note(|n| {
        n.items = true;
        n.item_areas.push(*a);
    });
}
#[inline]
pub fn any_items(any: bool) {
    note(|n| {
        n.items = true;
        n.any_items = Some(any);
    });
}
/// A dropped item looked up by its id.
#[inline]
pub fn item(i: i32) {
    note(|n| {
        n.items = true;
        add(&mut n.ids, i);
    });
}
#[inline]
pub fn chunk(x: i32, z: i32, loaded: bool) {
    note(|n| add(&mut n.chunks, (x, z, loaded)));
}
#[inline]
pub fn hive(p: [i32; 3], full: bool) {
    note(|n| add(&mut n.hives, (p, full)));
}

/// The boxes and types of what changed, before and after, by the column of 16 x 16 blocks the entity
/// counts for (the scene's grid). (A hair too large, as `Boxes` are: that is only one more thought in vain.)
#[derive(Clone, Default)]
struct Places {
    cells: FxHashMap<(i32, i32), Boxes>,
}

impl Places {
    fn add(&mut self, cell: (i32, i32), bb: Aabb, ty: u16) {
        self.cells.entry(cell).or_default().push(0, ty, &bb, cell);
    }
    fn touched(&self, mut areas: impl Iterator<Item = (Aabb, Kinds)>) -> bool {
        !self.cells.is_empty()
            && areas.any(|(a, kinds)| {
                let a = &a;
                let ([x0, z0], [x1, z1]) = super::scene::cells_of(a);
                let hit = |k: (i32, i32), c: &Boxes| c.has(|ty| kinds.has(ty)) && c.touching(a, k).any(|(_, ty)| kinds.has(ty));
                if (x1 - x0 + 1) as i64 * (z1 - z0 + 1) as i64 > self.cells.len() as i64 {
                    return self.cells.iter().any(|(&(x, z), c)| (x0..=x1).contains(&x) && (z0..=z1).contains(&z) && hit((x, z), c));
                }
                (x0..=x1).any(|x| (z0..=z1).any(|z| self.cells.get(&(x, z)).is_some_and(|c| hit((x, z), c))))
            })
    }
}

/// What changed in a scene since mobs were thought ahead on it.
#[derive(Clone, Default)]
pub struct Changes {
    /// Somebody wants to know.
    pub on: bool,
    pub parts: u32,
    ids: FxHashSet<i32>,
    kin: FxHashSet<i32>,
    places: Places,
    item_places: Places,
}

impl Changes {
    /// Mobs are thought ahead on the scene as it is now.
    pub fn begin(&mut self) {
        self.on = true;
        self.parts = 0;
        self.ids.clear();
        self.kin.clear();
        self.places.cells.clear();
        self.item_places.cells.clear();
    }

    pub fn entity(&mut self, id: i32) {
        self.ids.insert(id);
    }
    pub fn kin(&mut self, id: i32) {
        self.kin.insert(id);
    }
    /// Whether this entity is another one by now.
    pub fn knows(&self, id: i32) -> bool {
        !self.ids.is_empty() && self.ids.contains(&id)
    }
    pub fn place(&mut self, cell: (i32, i32), bb: Aabb, ty: u16) {
        self.places.add(cell, bb, ty);
    }
    pub fn item(&mut self, cell: (i32, i32), bb: Aabb) {
        self.item_places.add(cell, bb, 0);
    }

    /// Whether all is as it was where a mob looked.
    pub fn spare(&self, n: &Notes) -> bool {
        self.on
            && n.parts & self.parts == 0
            && (self.ids.is_empty() || !n.ids.iter().any(|i| self.ids.contains(i)))
            && (self.kin.is_empty() || !n.kin.iter().any(|i| self.kin.contains(i)))
            && !self.places.touched(n.areas.iter().copied())
            && !self.item_places.touched(n.item_areas.iter().map(|a| (*a, Kinds::Any)))
    }
}
