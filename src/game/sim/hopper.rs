//! Hoppers moving items, ported from vanilla 26.4.1 `HopperBlockEntity`: every 8 ticks a
//! hopper pushes one item into the block it faces and pulls one item out of the block above
//! it (or picks up items lying on top of it). Where there is no block inventory, a vehicle
//! with a chest standing in that space (a chest or hopper minecart, a chest boat) is one.
//! A hopper minecart pulls the same way, every tick.
//!
//! Blocks with sided inventories follow vanilla's `WorldlyContainer` rules: a furnace takes
//! its input from above and fuel from the sides and gives its output (and empty buckets)
//! from below; a brewing stand takes its reagent from above and bottles and blaze powder
//! from the sides; a crafter takes items only into switched-on slots, spreading them over
//! its grid. A double chest is one 54-slot inventory, right half first, and hoppers
//! reach it even when a block on top keeps it from opening.
//!
//! Most hoppers have nothing to do most of the time. One that has moved an item sleeps through
//! its wait, and one whose turn moved nothing until something it looked at changes
//! (tickers.rs).

use super::sections::turn;
use super::tickers::Rest;
use super::*;
use crate::game::container;
use crate::game::machine::{self, Hopper, Machine};
use crate::plugin::{DataHolder, Ev};
use std::borrow::Cow;

/// Ticks a hopper waits after moving an item (vanilla `MOVE_ITEM_SPEED`).
const MOVE_ITEM_SPEED: i32 = 8;
/// A container a hopper touched stays loaded this long after the last touch.
pub(super) const KEEP_LOADED: u64 = 100;

/// Slot numbers 0..54, to hand out as slices (a double chest has 54 slots).
static ALL_SLOTS: [usize; 54] = {
    let mut a = [0usize; 54];
    let mut i = 0;
    while i < 54 {
        a[i] = i;
        i += 1;
    }
    a
};

/// The side of a block an item goes in or out through, as sided inventories see it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Face {
    Down,
    Up,
    Side,
}

/// An inventory as hoppers see it (vanilla `Container`): one block, both halves of a double
/// chest with the right half's slots first (`CompoundContainer`), or the chest of a vehicle
/// (a chest or hopper minecart, a chest boat).
#[derive(Clone, Copy)]
pub(super) struct Inv {
    parts: [[i32; 3]; 2],
    /// Where those were in the row of containers (`Containers::at`), or anything if nobody knows.
    places: [u32; 2],
    double: bool,
    pub(super) ty: &'static str,
    /// A vehicle's chest instead of a block: the entity's id and its slot count.
    vehicle: Option<(i32, u8)>,
    /// A block of a moving structure instead: the structure and the place in it. What it holds
    /// is on loan (`Sim::on_loan`).
    pub(super) aboard: Option<(i32, [i32; 3])>,
}

/// `Inv::ty` of a vehicle's chest (no block entity is called this).
const VEHICLE: &str = "vehicle";

impl Inv {
    pub(super) fn one(pos: [i32; 3], ty: &'static str) -> Inv {
        Inv { parts: [pos, pos], places: [u32::MAX; 2], double: false, ty, vehicle: None, aboard: None }
    }

    fn of_vehicle(id: i32, slots: usize) -> Inv {
        Inv { parts: [[0; 3]; 2], places: [u32::MAX; 2], double: false, ty: VEHICLE, vehicle: Some((id, slots as u8)), aboard: None }
    }

    pub(super) fn of_structure(part: (i32, [i32; 3]), ty: &'static str) -> Inv {
        Inv { aboard: Some(part), ..Inv::one([0; 3], ty) }
    }

    /// Whether both are the same one.
    fn is(&self, other: &Inv) -> bool {
        (self.parts, self.double, self.ty, self.vehicle, self.aboard) == (other.parts, other.double, other.ty, other.vehicle, other.aboard)
    }

    fn cells(&self) -> &[[i32; 3]] {
        if self.vehicle.is_some() || self.aboard.is_some() {
            &[]
        } else if self.double {
            &self.parts
        } else {
            &self.parts[..1]
        }
    }

    pub(super) fn size(&self) -> usize {
        match self.vehicle {
            Some((_, n)) => n as usize,
            None => container::size_of(self.ty) * if self.double { 2 } else { 1 },
        }
    }

    /// Which of the parts and which of its slots a slot number means.
    #[inline]
    fn cell(&self, slot: usize) -> (usize, usize) {
        if !self.double {
            return (0, slot);
        }
        let n = container::size_of(self.ty);
        if slot >= n { (1, slot - n) } else { (0, slot) }
    }

    /// The slots reachable through a face (vanilla `getSlotsForFace`; plain containers and
    /// shulker boxes: all of them).
    pub(super) fn slots(&self, face: Face) -> &'static [usize] {
        match (self.ty, face) {
            ("furnace" | "blast_furnace" | "smoker", Face::Up) => &[0],
            ("furnace" | "blast_furnace" | "smoker", Face::Down) => &[2, 1],
            ("furnace" | "blast_furnace" | "smoker", Face::Side) => &[1],
            ("brewing_stand", Face::Up) => &[3],
            ("brewing_stand", Face::Down) => &[0, 1, 2, 3],
            ("brewing_stand", Face::Side) => &[0, 1, 2, 4],
            _ => match super::composter::container_slots(self.ty, face == Face::Up, face == Face::Down) {
                Some(slots) => slots,
                None => &ALL_SLOTS[..self.size().min(54)],
            },
        }
    }
}

/// The type of the block entity of a block if hoppers move items in and out of it.
pub(super) fn reachable_block(state: u16) -> Option<&'static str> {
    static OF: std::sync::OnceLock<Vec<Option<&'static str>>> = std::sync::OnceLock::new();
    let r = registry();
    let of = OF.get_or_init(|| r.blocks.iter().map(|b| crate::data::block_entities::of_block(b.name).filter(|ty| reachable(ty))).collect());
    of[r.block_index(state) as usize]
}

/// What a hopper's block says.
#[derive(Clone, Copy)]
struct Way {
    /// It is not switched off.
    works: bool,
    facing: &'static str,
    step: (i32, i32, i32),
}

/// None: there is another block.
#[inline]
fn way(state: u16) -> Option<&'static Way> {
    static OF: std::sync::OnceLock<(u16, Vec<Way>)> = std::sync::OnceLock::new();
    let (base, ways) = OF.get_or_init(|| {
        let r = registry();
        let base = r.block("hopper").expect("vanilla has it").base;
        let states = (base..r.state_count() as u16).take_while(|&s| r.block_of(s).name == "hopper");
        let way = |s| {
            let facing = r.prop(s, "facing").unwrap_or("down");
            Way { works: r.prop(s, "enabled") != Some("false"), facing, step: place::facing_step(facing) }
        };
        (base, states.map(way).collect())
    });
    ways.get(state.checked_sub(*base)? as usize)
}

/// The place an area's items stand in: they are 0.25 wide and tall.
fn item_blocks(area: &Aabb) -> impl Iterator<Item = [i32; 3]> {
    let lo = [(area.min[0] - 0.125).floor() as i32, (area.min[1] - 0.25).floor() as i32, (area.min[2] - 0.125).floor() as i32];
    let hi = [(area.max[0] + 0.125).floor() as i32, area.max[1].floor() as i32, (area.max[2] + 0.125).floor() as i32];
    (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
}

/// Block entity types hoppers move items in and out of.
pub(super) fn reachable(ty: &str) -> bool {
    crate::data::block_entities::plugin_container(ty) || matches!(ty, "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "hopper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "crafter" | "jukebox" | "decorated_pot" | "chiseled_bookshelf" | "shelf")
}

/// Where a hopper takes dropped items from: its bowl up to the top of the block above it.
fn suck_area([x, y, z]: [i32; 3]) -> Aabb {
    Aabb { min: [x as f64, y as f64 + 0.6875, z as f64], max: [x as f64 + 1.0, y as f64 + 2.0, z as f64 + 1.0] }
}

/// The hoppers whose `suck_area` a box may touch.
pub(super) fn bowls_under(b: &Aabb, mut f: impl FnMut([i32; 3])) {
    for x in b.min[0].floor() as i32..=b.max[0].floor() as i32 {
        for z in b.min[2].floor() as i32..=b.max[2].floor() as i32 {
            for y in (b.min[1] - 2.0).floor() as i32..=(b.max[1] - 0.6875).floor() as i32 {
                f([x, y, z]);
            }
        }
    }
}

/// Block entities that keep to themselves what they hold: nobody is sent it but who opens them.
pub(super) fn unseen(ty: &str) -> bool {
    matches!(ty, "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "hopper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "crafter")
}

/// Vanilla `BlockState.isCollisionShapeFullBlock`.
fn full_block(state: u16) -> bool {
    let r = registry();
    let boxes = &r.shapes[r.info(state).shape as usize];
    boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
}

/// `canPlaceItem` as commands ask it: only hoppers may not put a shulker box into another one.
pub(super) fn takes_by_command(c: &BlockInv, slot: usize, s: &ItemStack) -> bool {
    c.ty == "shulker_box" || takes(c, slot, s)
}

/// Whether a hopper may put an item into a slot of a block (`canPlaceItem`, `canPlaceItemThroughFace`).
pub(super) fn takes(c: &BlockInv, slot: usize, s: &ItemStack) -> bool {
    match c.ty {
        "hopper" | "chest" | "trapped_chest" | "barrel" | "dispenser" | "dropper" => true,
        "furnace" | "blast_furnace" | "smoker" => match slot {
            2 => false,
            1 => {
                let bucket = items::item_id("bucket");
                machine::is_fuel(s) || (Some(s.id) == bucket && c.items.get(1).is_none_or(|i| Some(i.id) != bucket))
            }
            _ => true,
        },
        "brewing_stand" => match slot {
            4 => machine::is_brewing_fuel(s),
            3 => machine::is_reagent(s),
            _ => machine::is_potion_input(s) && c.items.get(slot).is_none_or(|i| i.is_empty()),
        },
        "shulker_box" => !s.info().name.ends_with("shulker_box"),
        "jukebox" => crate::game::blockfx::tables::song_of(s).is_some() && c.items[0].is_empty(),
        "chiseled_bookshelf" => super::bookshelf::is_book(s) && c.items.get(slot).is_some_and(|i| i.is_empty()),
        // (Nothing at all counts as something of which one fits in a slot.)
        "shelf" => c.items.get(slot).is_some_and(|i| i.is_empty() || i.count < if s.is_empty() { 1 } else { s.max_stack() }),
        "crafter" => match &c.machine {
            Some(Machine::Crafter(m)) => m.accepts(&c.items, slot),
            _ => true,
        },
        // A plugin says which slots of its block are filled and which are emptied.
        ty => crate::data::blocks::holds(ty).is_none_or(|(_, h)| h.takes_in(slot)),
    }
}

/// The most of an item that goes into one slot of a block.
pub(super) fn most(ty: &str, s: &ItemStack) -> u8 {
    if ty == "chiseled_bookshelf" { 1 } else { s.max_stack().min(99) }
}

impl Sim {
    /// The inventory hoppers reach at a block, made live (vanilla `getBlockContainer`).
    pub(super) fn hopper_inv(&mut self, pos: [i32; 3]) -> Option<Inv> {
        let state = self.bs(pos);
        let r = registry();
        // A composter has no block entity, yet hoppers fill and empty it (composter.rs).
        if let Some(ty) = super::composter::container_of(state) {
            return Some(Inv::one(pos, ty));
        }
        // (A plugin block that takes several places has its items in the first of them.)
        let ty = reachable_block(state).filter(|_| !crate::data::places::is_other(state))?;
        let mut inv = Inv::one(pos, ty);
        if ty == "chest" || ty == "trapped_chest" {
            if let Some(other) = double_chest_partner(&self.world, pos, state) {
                inv.parts = if r.prop(state, "type") == Some("right") { [pos, other] } else { [other, pos] };
                inv.double = true;
            }
        }
        for i in 0..inv.cells().len() {
            let p = inv.parts[i];
            let there = match self.containers.reach(&p, self.tick) {
                Some(there) => Some(there),
                None => {
                    self.load_container(p);
                    self.containers.reach(&p, self.tick)
                }
            };
            let Some((place, plain)) = there else { continue };
            inv.places[i] = place;
            if !plain {
                // Touching a loot chest fills it (vanilla `unpackLootTable`).
                self.unpack_loot(p, None);
            }
        }
        Some(inv)
    }

    /// Vanilla `getContainerAt`: the block's inventory, or else a vehicle with a chest
    /// standing in the block's space. Before those, a block of a moving structure there that
    /// lets hoppers reach what it holds.
    pub(super) fn container_at(&mut self, pos: [i32; 3]) -> Option<Inv> {
        if let Some(inv) = self.hopper_inv(pos) {
            return Some(inv);
        }
        if let Some(inv) = self.lend_part(pos) {
            return Some(inv);
        }
        self.vehicle_inv([pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5])
    }

    /// Vanilla `getEntityContainer`: a living vehicle with a chest that touches the cube of
    /// side one around a point, one at random when there are several. Reaching into a loot
    /// chest fills it.
    pub(super) fn vehicle_inv(&mut self, c: [f64; 3]) -> Option<Inv> {
        let area = Aabb { min: [c[0] - 0.5, c[1] - 0.5, c[2] - 0.5], max: [c[0] + 0.5, c[1] + 0.5, c[2] + 0.5] };
        if !self.chest_rides_by(&area) {
            return None;
        }
        let mut found: Vec<i32> = self.mobs.list.near(&area).iter().filter(|m| mob::vehicle::chest(m).is_some()).map(|m| m.id).collect();
        found.sort_unstable();
        let id = match found.len() {
            0 => return None,
            1 => found[0],
            n => found[fastrand::usize(..n)],
        };
        self.unpack_vehicle_loot(id, None);
        let slots = self.mobs.list.get(&id).and_then(|m| mob::vehicle::chest(m)).map(|c| c.items.len())?;
        Some(Inv::of_vehicle(id, slots))
    }

    /// Whether a vehicle with a chest touches an area.
    fn chest_rides_by(&self, area: &Aabb) -> bool {
        // (Mostly there is none at all.)
        let any = mob::vehicle::with_chests().iter().any(|&ty| self.mobs.list.of_kind(ty).next().is_some());
        #[cfg(test)]
        assert!(any || !self.mobs.list.any_near(area, |m| mob::vehicle::chest(m).is_some()), "a vehicle with a chest that nobody knows of");
        any && self.mobs.list.any_near(area, |m| mob::vehicle::chest(m).is_some())
    }

    /// What one of the parts holds.
    #[inline]
    fn part(&self, inv: &Inv, i: usize) -> Option<&BlockInv> {
        self.containers.at(inv.places[i], &inv.parts[i])
    }

    /// The slots of blocks that hold stacks (a composter and a vehicle do not).
    fn block_stacks(&self, inv: &Inv) -> Option<[&[ItemStack]; 2]> {
        if let Some(part) = inv.aboard {
            return Some([self.on_loan(part).map_or(&[][..], |c| &c.items[..]), &[]]);
        }
        if inv.vehicle.is_some() || inv.ty.starts_with("composter") {
            return None;
        }
        let of = |i| self.part(inv, i).map_or(&[][..], |c| &c.items[..]);
        Some([of(0), if inv.double { of(1) } else { &[] }])
    }

    pub(super) fn inv_get(&self, inv: &Inv, slot: usize) -> ItemStack {
        if let Some((id, _)) = inv.vehicle {
            return self.mobs.list.get(&id).and_then(|m| mob::vehicle::chest(m)).and_then(|c| c.items.get(slot)).cloned().unwrap_or_default();
        }
        if let Some(part) = inv.aboard {
            return self.on_loan(part).and_then(|c| c.items.get(slot)).cloned().unwrap_or_default();
        }
        let (p, i) = inv.cell(slot);
        if inv.ty.starts_with("composter") {
            return self.composter_stack(inv.parts[p], inv.ty);
        }
        self.part(inv, p).and_then(|c| c.items.get(i)).cloned().unwrap_or_default()
    }

    /// Replace a slot's stack (vanilla `setItem`, so a furnace given new input restarts).
    pub(super) fn inv_put(&mut self, inv: &Inv, slot: usize, new: ItemStack) {
        if let Some((id, _)) = inv.vehicle {
            if let Some(c) = self.mobs.list.get_mut(&id).and_then(|m| mob::vehicle::chest_mut(m)) {
                if let Some(s) = c.items.get_mut(slot) {
                    *s = new;
                    c.version = c.version.wrapping_add(1);
                }
            }
            return;
        }
        if let Some(part) = inv.aboard {
            return self.lent_put(part, slot, new);
        }
        let (part, i) = inv.cell(slot);
        let p = inv.parts[part];
        if inv.ty.starts_with("composter") {
            return self.composter_put(p, inv.ty, new);
        }
        if inv.ty == "jukebox" {
            // A disc put in starts playing; taken out, the music stops (jukebox.rs).
            return self.jukebox_set(p, new);
        }
        match inv.ty {
            // A bookshelf shows the book and remembers the slot, a shelf is sent to everyone
            // near (bookshelf.rs, shelf.rs).
            "chiseled_bookshelf" => return self.bookshelf_set(p, i, new),
            "shelf" => return self.shelf_set(p, i, new),
            _ => {}
        }
        let Some(c) = self.containers.at_mut(inv.places[part], &p) else { return };
        let Some(slot) = c.items.get_mut(i) else { return };
        let old = std::mem::replace(slot, new);
        if let Some(m) = &mut c.machine {
            m.slot_set(i, &old, &c.items[i]);
            c.machine_dirty = true;
        }
        c.version = c.version.wrapping_add(1);
        let ty = c.ty;
        self.stacks_changed(p, ty);
    }

    fn inv_empty(&self, inv: &Inv) -> bool {
        if let Some((id, _)) = inv.vehicle {
            return self.mobs.list.get(&id).and_then(|m| mob::vehicle::chest(m)).is_none_or(|c| c.items.iter().all(|s| s.is_empty()));
        }
        if let Some(part) = inv.aboard {
            return self.on_loan(part).is_none_or(|c| c.items.iter().all(|s| s.is_empty()));
        }
        (0..inv.cells().len()).all(|i| self.part(inv, i).is_none_or(|c| c.items.iter().all(|s| s.is_empty())))
    }

    /// Vanilla `isFullContainer`: every slot reachable through the face holds a full stack.
    fn inv_full(&self, inv: &Inv, face: Face) -> bool {
        if let Some(parts) = self.block_stacks(inv) {
            let (n, slots) = (container::size_of(inv.ty), inv.slots(face));
            return slots.iter().all(|&s| {
                let st = if inv.double && s >= n { parts[1].get(s - n) } else { parts[0].get(s) };
                st.is_some_and(|st| !st.is_empty() && st.count >= st.max_stack())
            });
        }
        inv.slots(face).iter().all(|&s| {
            let st = self.inv_get(inv, s);
            !st.is_empty() && st.count >= st.max_stack()
        })
    }

    /// Vanilla `canPlaceItem`, and `canPlaceItemThroughFace` for sided inventories.
    fn inv_accepts(&self, inv: &Inv, slot: usize, s: &ItemStack) -> bool {
        if inv.vehicle.is_some() {
            return true;
        }
        if let Some(part) = inv.aboard {
            return self.on_loan(part).is_some_and(|c| takes(c, slot, s));
        }
        if inv.ty.starts_with("composter") {
            return self.composter_accepts(inv.parts[0], inv.ty, s);
        }
        let (p, i) = inv.cell(slot);
        self.part(inv, p).is_some_and(|c| takes(c, i, s))
    }

    /// Vanilla `canTakeItemThroughFace`.
    pub(super) fn inv_gives(inv: &Inv, slot: usize, s: &ItemStack, face: Face) -> bool {
        match inv.ty {
            "furnace" | "blast_furnace" | "smoker" if face == Face::Down && slot == 1 => {
                tags().item("furnace_fuel_bottom_takeable").is_some_and(|t| t.contains(s.id))
            }
            "brewing_stand" if slot == 3 => s.info().name == "glass_bottle",
            ty => crate::data::blocks::holds(ty).is_none_or(|(_, h)| h.gives_from(slot)),
        }
    }

    /// Vanilla `HopperBlockEntity.addItem(from, container, stack, direction)`: what is left.
    pub(super) fn inv_add(&mut self, from: Option<&Inv>, inv: &Inv, mut stack: ItemStack, face: Option<Face>) -> ItemStack {
        let slots = match face {
            Some(f) => inv.slots(f),
            None => &ALL_SLOTS[..inv.size().min(54)],
        };
        for &slot in slots {
            if stack.is_empty() {
                break;
            }
            stack = self.try_move_in(from, inv, stack, slot);
        }
        stack
    }

    /// The slot of an inventory that would take one of these, if one does.
    fn room_in(&self, inv: &Inv, s: &ItemStack, face: Option<Face>) -> Option<usize> {
        let slots = face.map_or(&ALL_SLOTS[..inv.size().min(54)], |f| inv.slots(f));
        let one = s.with_count(1);
        let room = |now: ItemStack| now.is_empty() || now.count < now.max_stack() && now.stacks_with(&one);
        slots.iter().copied().find(|&slot| self.inv_accepts(inv, slot, &one) && room(self.inv_get(inv, slot)))
    }

    /// What holds a slot, as plugins are told.
    fn holder(&self, inv: &Inv, slot: usize) -> DataHolder {
        if let Some((structure, [x, y, z])) = inv.aboard {
            return DataHolder::Structure(crate::plugin::StructurePos { structure, x, y, z });
        }
        match inv.vehicle {
            Some((id, _)) => DataHolder::Entity(id),
            None => DataHolder::Block(super::plugins::api_pos(inv.parts[inv.cell(slot).0], self.dim())),
        }
    }

    /// Whether an inventory is still where it was: a plugin had its say meanwhile.
    fn inv_there(&mut self, inv: &Inv) -> bool {
        if let Some(part) = inv.aboard {
            return self.borrow_part(part).is_some_and(|now| now.is(inv));
        }
        match inv.vehicle {
            Some((id, _)) => self.mobs.list.get(&id).is_some_and(|m| !m.removed),
            None if inv.ty.starts_with("composter") => super::composter::container_of(self.bs(inv.parts[0])) == Some(inv.ty),
            None => inv.cells().iter().all(|p| self.containers.contains_key(p)),
        }
    }

    /// Whether plugins let one item out of a slot into another inventory. When that has no room for
    /// it nobody is asked. `kept` is what they did not let pass this time.
    pub(super) fn lets_pass(&mut self, (src, slot): (&Inv, usize), s: &ItemStack, into: &Inv, face: Option<Face>, kept: &mut Vec<ItemStack>) -> bool {
        if !self.plugins.wants(Ev::HopperMove) {
            return true;
        }
        if kept.iter().any(|k| k.stacks_with(s)) {
            return false;
        }
        let Some(there) = self.room_in(into, s, face) else { return true };
        let (from, to) = (self.holder(src, slot), self.holder(into, there));
        if !self.hopper_may(from, to, &s.with_count(1)) {
            kept.push(s.clone());
            return false;
        }
        self.inv_there(src) && self.inv_there(into) && self.inv_get(src, slot) == *s
    }

    /// The same for a dropper, which has made up its mind which item it is.
    pub(super) fn dropper_may(&mut self, src: &Inv, into: &Inv, s: &ItemStack, face: Face) -> bool {
        if !self.plugins.wants(Ev::HopperMove) {
            return true;
        }
        let Some(there) = self.room_in(into, s, Some(face)) else { return true };
        let (from, to) = (self.holder(src, 0), self.holder(into, there));
        self.hopper_may(from, to, &s.with_count(1)) && self.inv_there(src) && self.inv_there(into)
    }

    /// Vanilla `tryMoveInItem`.
    fn try_move_in(&mut self, from: Option<&Inv>, inv: &Inv, mut stack: ItemStack, slot: usize) -> ItemStack {
        if !self.inv_accepts(inv, slot, &stack) {
            return stack;
        }
        let current = self.inv_get(inv, slot);
        let was_empty = inv.ty == "hopper" && self.inv_empty(inv);
        let mut moved = false;
        if current.is_empty() {
            let n = stack.count.min(most(inv.ty, &stack));
            self.inv_put(inv, slot, stack.with_count(n));
            // What does not fit is lost, as in vanilla (16 swords in one item, by `/summon`).
            stack = ItemStack::EMPTY;
            moved = true;
        } else if current.count <= current.max_stack() && current.stacks_with(&stack) {
            let n = stack.count.min(stack.max_stack().saturating_sub(current.count));
            if n > 0 {
                stack.shrink(n);
                self.inv_put(inv, slot, current.with_count(current.count + n));
                moved = true;
            }
        }
        if moved && was_empty && inv.aboard.is_none() {
            // A hopper that was empty waits a full cooldown before passing the item on,
            // a tick less if it already ticked this game tick before the one feeding it.
            let from_ticked = from.filter(|f| f.ty == "hopper").and_then(|f| match self.part(f, 0).and_then(|c| c.machine.as_ref()) {
                Some(Machine::Hopper(h)) => Some(h.ticked),
                _ => None,
            });
            self.wake_machine(&inv.parts[0]);
            if let Some(c) = self.containers.get_mut(&inv.parts[0]) {
                if let Some(Machine::Hopper(h)) = &mut c.machine {
                    if h.cooldown <= MOVE_ITEM_SPEED {
                        let skip = from_ticked.is_some_and(|t| h.ticked >= t) as i32;
                        h.cooldown = MOVE_ITEM_SPEED - skip;
                        c.machine_dirty = true;
                    }
                }
            }
        }
        stack
    }

    /// One turn of a hopper (vanilla `pushItemsTick`), the machine at place `i` in the order.
    /// False: there is no hopper. Afterwards it sleeps while it waits, or while nothing it
    /// looked at changes.
    pub(super) fn hopper_turn(&mut self, i: usize, pos: [i32; 3]) -> bool {
        let round = self.tickers.round();
        let Some(c) = self.containers.machine(&pos) else { return false };
        let h = match &mut c.machine {
            Some(Machine::Hopper(h)) => h,
            Some(Machine::Furnace(f)) => {
                // (It has just counted up to here.)
                f.asleep = None;
                return false;
            }
            Some(Machine::Campfire(f)) => {
                f.asleep = None;
                return false;
            }
            _ => return false,
        };
        if std::mem::take(&mut h.asleep) && h.cooldown > 0 {
            // The turns it slept through.
            h.cooldown -= (round - 1).saturating_sub(h.ticked) as i32;
            c.machine_dirty = true;
        }
        self.tickers.turn(i);
        h.ticked = round;
        // (The smallest number there is turns into the largest.)
        let left = h.cooldown.wrapping_sub(1);
        if left > 0 {
            h.cooldown = left;
            h.asleep = true;
            c.machine_dirty = true;
            self.tickers.wait(h.cooldown);
            return true;
        }
        if h.cooldown != 0 {
            h.cooldown = 0;
            c.machine_dirty = true;
        }
        self.containers.clock.turn = i as i64;
        if self.hopper_move(pos, Self::hopper_suck) {
            if let Some(Machine::Hopper(h)) = self.containers.machine(&pos).and_then(|c| c.machine.as_mut())
                && h.cooldown > 0
            {
                h.asleep = true;
                self.tickers.wait(h.cooldown);
            }
        } else if let Some(rest) = self.hopper_rest(pos) {
            if let Some(Machine::Hopper(h)) = self.containers.machine(&pos).and_then(|c| c.machine.as_mut()) {
                h.asleep = true;
                self.rests(&rest);
            }
        }
        true
    }

    /// Count the turns a sleeping hopper has slept through, for who wants to know how long it
    /// still waits.
    pub(super) fn hopper_settles(&mut self, pos: &[i32; 3]) {
        if let Some(c) = self.containers.machine(pos)
            && let Some(Machine::Hopper(h)) = &mut c.machine
            && h.asleep
            && let Some(last) = self.tickers.last_turn(pos)
            && last > h.ticked
        {
            if h.cooldown > 0 {
                h.cooldown -= (last - h.ticked) as i32;
                c.machine_dirty = true;
            }
            h.ticked = last;
        }
    }

    /// A machine as it is now, asleep or not.
    pub(super) fn machine_now(&self, pos: &[i32; 3]) -> Option<Cow<'_, Machine>> {
        let m = self.containers.machine_now(pos)?;
        if let Machine::Hopper(h) = &*m
            && h.asleep
            && h.cooldown > 0
            && let Some(last) = self.tickers.last_turn(pos)
        {
            let slept = last.saturating_sub(h.ticked) as i32;
            return Some(Cow::Owned(Machine::Hopper(Hopper { cooldown: h.cooldown - slept, ..h.clone() })));
        }
        Some(m)
    }

    #[cfg(test)]
    pub(super) fn hopper_finds_nothing(&mut self, pos: [i32; 3]) -> bool {
        !self.hopper_move(pos, Self::hopper_suck)
    }

    /// What the hopper at `pos` has just moved nothing by. None: that is not easily told (a
    /// composter, a crafter).
    fn hopper_rest(&self, pos: [i32; 3]) -> Option<Rest> {
        let mut rest = Rest::beside(pos);
        let r = registry();
        let way = way(self.bs(pos))?;
        // (Switched off, it looks at nothing else.)
        if !way.works {
            return Some(rest);
        }
        let [x, y, z] = pos;
        let me = Inv::one(pos, "hopper");
        let mut look = |at: [i32; 3]| {
            let state = self.bs(at);
            let ty = reachable_block(state);
            if matches!(ty, Some("crafter" | "jukebox")) || super::composter::container_of(state).is_some() {
                return None;
            }
            rest.saw(at);
            if ty.is_none() {
                rest.vehicles = true;
            } else if !self.containers.contains_key(&at) {
                return None;
            }
            if matches!(ty, Some("chest" | "trapped_chest")) && r.prop(state, "type") != Some("single") {
                let other = double_chest_partner(&self.world, at, state)?;
                if !self.containers.contains_key(&other) {
                    return None;
                }
                rest.saw(other);
            }
            Some((state, ty.is_some()))
        };
        if !self.inv_empty(&me) {
            let (dx, dy, dz) = way.step;
            look([x + dx, y + dy, z + dz])?;
        }
        if !self.hopper_is_full(&me) {
            let (above, container) = look([x, y + 1, z])?;
            rest.items = !container && !Self::shut_by(above);
        }
        Some(rest)
    }

    /// Whether no item falls into a hopper under this block.
    fn shut_by(above: u16) -> bool {
        full_block(above) && !tags().block("does_not_block_hoppers").is_some_and(|t| t.contains(registry().block_index(above)))
    }

    /// `inventoryFull`.
    fn hopper_is_full(&self, me: &Inv) -> bool {
        self.part(me, 0).is_some_and(|c| c.items.iter().all(|s| !s.is_empty() && s.count == s.max_stack()))
    }

    /// `HopperBlockEntity.entityInside`: an item that moves through a hopper's bowl goes in
    /// at once, before the hopper's own turn (which one outside the world border never gets).
    pub(super) fn hopper_touched(&mut self, id: i32, pos: [i32; 3]) {
        let bowl = suck_area(pos);
        let there = self.entities.get(&id).is_some_and(|e| matches!(e.body, Body::Item { .. }) && Aabb::at(e.pos, e.size(), e.size()).intersects(&bowl));
        if !there || self.hopper_inv(pos).is_none() {
            return;
        }
        self.wake_machine(&pos);
        if self.containers.get(&pos).is_some_and(|c| matches!(&c.machine, Some(Machine::Hopper(h)) if h.cooldown <= 0)) {
            self.hopper_move(pos, |s, me| s.inv_take_item(me, id));
        }
    }

    /// `tryMoveItems` of a hopper that is not cooling down: one item out of it, and in what
    /// `take` finds. Says whether anything moved, or would have but for a plugin.
    fn hopper_move(&mut self, pos: [i32; 3], take: impl FnOnce(&mut Sim, &Inv) -> bool) -> bool {
        let Some(way) = way(self.bs(pos)).filter(|w| w.works) else { return false };
        let mut me = Inv::one(pos, "hopper");
        me.places[0] = self.containers.place(&pos).unwrap_or(u32::MAX);
        let mut changed = false;
        self.plugins.hopper_kept = false;
        self.loan = None;
        if !self.inv_empty(&me) {
            changed = self.hopper_eject(&me, way);
        }
        if !self.hopper_is_full(&me) {
            changed |= take(self, &me);
        }
        // (What a structure holds is looked at again after the usual pause, too, for nobody
        // says when that changes.)
        let kept = std::mem::take(&mut self.plugins.hopper_kept) | self.loan.take().is_some();
        if kept
            && !changed
            && let Some(c) = self.containers.get_mut(&pos)
            && let Some(Machine::Hopper(h)) = &mut c.machine
        {
            // (A plugin that keeps it from something is asked again after the usual pause.)
            h.cooldown = MOVE_ITEM_SPEED;
            c.machine_dirty = true;
        }
        if changed {
            if let Some(c) = self.containers.at_mut(me.places[0], &pos) {
                if let Some(Machine::Hopper(h)) = &mut c.machine {
                    h.cooldown = MOVE_ITEM_SPEED;
                }
                c.machine_dirty = true;
                c.version = c.version.wrapping_add(1);
            }
            self.stacks_changed(pos, "hopper");
        }
        changed || kept
    }

    /// Vanilla `ejectItems`: one item of the first stack that fits into the block faced.
    fn hopper_eject(&mut self, me: &Inv, way: &Way) -> bool {
        let [x, y, z] = me.parts[0];
        let (dx, dy, dz) = way.step;
        let Some(target) = self.container_at([x + dx, y + dy, z + dz]) else { return false };
        // The item goes in through the target's face opposite the hopper's facing.
        let face = if way.facing == "down" { Face::Up } else { Face::Side };
        if self.inv_full(&target, face) {
            return false;
        }
        let mut kept = Vec::new();
        for slot in 0..me.size() {
            let s = self.inv_get(me, slot);
            if s.is_empty() || !self.lets_pass((me, slot), &s, &target, Some(face), &mut kept) {
                continue;
            }
            if self.inv_add(Some(me), &target, s.with_count(1), Some(face)).is_empty() {
                self.inv_put(me, slot, s.with_count(s.count - 1));
                return true;
            }
        }
        false
    }

    /// Vanilla `suckInItems`: one item out of the block above (or a vehicle's chest standing
    /// there), or dropped items on top.
    fn hopper_suck(&mut self, me: &Inv) -> bool {
        let [x, y, z] = me.parts[0];
        if let Some(src) = self.container_at([x, y + 1, z]) {
            return self.inv_pull(&src, me);
        }
        let above = self.bs([x, y + 1, z]);
        if Self::shut_by(above) {
            return false;
        }
        self.inv_take_items(me, &suck_area([x, y, z]))
    }

    /// The first of `slots` from the one with number `from` on that has something in it (or may
    /// have).
    fn next_stack(&self, inv: &Inv, slots: &[usize], from: usize) -> Option<usize> {
        let Some(parts) = self.block_stacks(inv) else { return (from < slots.len()).then_some(from) };
        let n = container::size_of(inv.ty);
        (from..slots.len()).find(|&k| {
            let slot = slots[k];
            let stack = if inv.double && slot >= n { parts[1].get(slot - n) } else { parts[0].get(slot) };
            stack.is_some_and(|s| !s.is_empty())
        })
    }

    /// The first half of `suckInItems`: one item out of a container's first stack that the
    /// taker has room for (`tryTakeInItemFromSlot` over the slots its bottom gives).
    fn inv_pull(&mut self, src: &Inv, me: &Inv) -> bool {
        let mut kept = Vec::new();
        let slots = src.slots(Face::Down);
        let mut next = 0;
        while let Some(k) = self.next_stack(src, slots, next) {
            next = k + 1;
            let slot = slots[k];
            let s = self.inv_get(src, slot);
            if s.is_empty() || !Self::inv_gives(src, slot, &s, Face::Down) {
                continue;
            }
            // A jukebox only gives its disc to a taker with an empty slot (`canTakeItem`).
            if src.ty == "jukebox" && !(0..me.size()).any(|i| self.inv_get(me, i).is_empty()) {
                continue;
            }
            if !self.lets_pass((src, slot), &s, me, None, &mut kept) {
                continue;
            }
            if self.inv_add(Some(src), me, s.with_count(1), None).is_empty() {
                self.inv_put(src, slot, s.with_count(s.count - 1));
                return true;
            }
            // Vanilla takes the item out before it looks for room and puts it back after. A
            // composter is empty once the bone meal is out, and nothing goes back in: a hopper
            // with no slot for it wastes it.
            if src.ty == "composter_out" {
                self.inv_put(src, slot, ItemStack::EMPTY);
            }
        }
        false
    }

    /// Finds the dropped items by block, once a tick for all hoppers.
    fn index_items(&mut self) {
        if self.item_index.0 == self.tick {
            return;
        }
        let mut index: HashMap<[i32; 3], Vec<i32>> = HashMap::new();
        for (id, e) in &self.entities {
            if matches!(e.body, Body::Item { .. }) {
                index.entry(e.pos.map(|v| v.floor() as i32)).or_default().push(*id);
            }
        }
        self.item_index = (self.tick, index);
    }

    /// Whether an item may touch an area: some stood in its blocks when they were looked for.
    fn items_stand_in(&self, area: &Aabb) -> bool {
        !self.item_index.1.is_empty() && item_blocks(area).any(|at| self.item_index.1.contains_key(&at))
    }

    /// Dropped items touching an area go into an inventory, in the order vanilla finds them, until one goes
    /// in whole (`HopperBlockEntity.addItem(container, itemEntity)` over the items found).
    fn inv_take_items(&mut self, me: &Inv, area: &Aabb) -> bool {
        self.index_items();
        if !self.items_stand_in(area) {
            return false;
        }
        let mut found = Vec::new();
        for at in item_blocks(area) {
            for id in self.item_index.1.get(&at).into_iter().flatten() {
                if let Some(e) = self.entities.get(id).filter(|e| !e.unheard && e.bb().intersects(area)) {
                    found.push((turn(&e.listed, e.pos), *id));
                }
            }
        }
        found.sort_unstable();
        found.into_iter().any(|(_, id)| self.inv_take_item(me, id))
    }

    /// `HopperBlockEntity.addItem(container, itemEntity)`: whether all of it went in.
    fn inv_take_item(&mut self, me: &Inv, id: i32) -> bool {
        let Some(Body::Item { stack, .. }) = self.entities.get(&id).map(|e| &e.body) else { return false };
        let stack = stack.clone();
        if self.plugins.wants(Ev::HopperMove)
            && let Some(slot) = self.room_in(me, &stack, None)
        {
            let to = self.holder(me, slot);
            if !self.hopper_may(DataHolder::Entity(id), to, &stack) || !self.inv_there(me) || !self.entities.get(&id).is_some_and(|e| matches!(&e.body, Body::Item { stack: s, .. } if *s == stack)) {
                return false;
            }
        }
        let rest = self.inv_add(None, me, stack.clone(), None);
        if rest.is_empty() {
            self.remove_light(id);
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            return true;
        }
        if rest != stack {
            if let Some(e) = self.entities.get_mut(&id) {
                if let Body::Item { stack, .. } = &mut e.body {
                    *stack = rest;
                }
                let snap = e.changed(id);
                self.broadcast(Event::EntityChanged { now: snap, was: None });
            }
        }
        false
    }

    /// `MinecartHopper.suckInItems`, each tick of a hopper cart that is switched on: one
    /// item out of the container over it, or else items lying over it, or else items it
    /// touches.
    pub(super) fn hopper_cart_suck(&mut self, id: i32) {
        if self.cart_rests(id) {
            return;
        }
        self.plugins.hopper_kept = false;
        self.cart_sucks(id);
        self.cart_had_turn(id, MOVE_ITEM_SPEED as u64);
    }

    fn cart_sucks(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { return };
        let Some(slots) = mob::vehicle::chest(m).map(|c| c.items.len()) else { return };
        let (at, bb) = (m.pos, m.bb());
        let me = Inv::of_vehicle(id, slots);
        // A hopper's bowl is half a block above the cart's feet; the source is the block a
        // whole block above that (`Hopper.getLevelY() + 1`), or a vehicle chest around the
        // same point.
        let above = [at[0].floor() as i32, (at[1] + 1.5).floor() as i32, at[2].floor() as i32];
        let src = match self.hopper_inv(above).or_else(|| self.lend_part(above)) {
            Some(inv) => Some(inv),
            None => self.vehicle_inv([at[0], at[1] + 1.5, at[2]]).filter(|inv| !inv.is(&me)),
        };
        if let Some(src) = src {
            self.inv_pull(&src, &me);
            return;
        }
        // A cart is not in line with the blocks, so a block over it does not stop it.
        let over = Aabb { min: [at[0] - 0.5, at[1] + 0.6875, at[2] - 0.5], max: [at[0] + 0.5, at[1] + 2.0, at[2] + 0.5] };
        if self.inv_take_items(&me, &over) {
            return;
        }
        let around = Aabb { min: [bb.min[0] - 0.25, bb.min[1], bb.min[2] - 0.25], max: [bb.max[0] + 0.25, bb.max[1], bb.max[2] + 0.25] };
        self.inv_take_items(&me, &around);
    }
}

/// The other half of a double chest, if the chest at `pos` is one.
pub(super) fn double_chest_partner(world: &World, [x, y, z]: [i32; 3], state: u16) -> Option<[i32; 3]> {
    let (px, pz) = crate::world::encode::chest_partner(x, z, state)?;
    let other = world.get_block(px, y, pz);
    let r = registry();
    (r.block_of(other).name == r.block_of(state).name && crate::world::encode::chest_partner(px, pz, other) == Some((x, z))).then_some([px, y, pz])
}
