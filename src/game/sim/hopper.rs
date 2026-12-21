//! Hoppers moving items, ported from vanilla 26.4.1 `HopperBlockEntity`: every 8 ticks a
//! hopper pushes one item into the block it faces and pulls one item out of the block above
//! it (or picks up items lying on top of it).
//!
//! Blocks with sided inventories follow vanilla's `WorldlyContainer` rules: a furnace takes
//! its input from above and fuel from the sides and gives its output (and empty buckets)
//! from below; a brewing stand takes its reagent from above and bottles and blaze powder
//! from the sides; a crafter takes items only into switched-on slots, spreading them over
//! its grid. A double chest is one 54-slot inventory, right half first, and hoppers
//! reach it even when a block on top keeps it from opening.

use super::*;
use crate::game::container;
use crate::game::machine::{self, Machine};

/// Ticks a hopper waits after moving an item (vanilla `MOVE_ITEM_SPEED`).
const MOVE_ITEM_SPEED: i32 = 8;
/// A container a hopper touched stays loaded this long after the last touch.
const KEEP_LOADED: u64 = 100;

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

/// A block inventory as hoppers see it (vanilla `Container`): one block, or both halves of
/// a double chest with the right half's slots first (`CompoundContainer`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Inv {
    parts: [[i32; 3]; 2],
    double: bool,
    pub(super) ty: &'static str,
}

impl Inv {
    fn one(pos: [i32; 3], ty: &'static str) -> Inv {
        Inv { parts: [pos, pos], double: false, ty }
    }

    fn cells(&self) -> &[[i32; 3]] {
        if self.double { &self.parts } else { &self.parts[..1] }
    }

    fn size(&self) -> usize {
        container::size_of(self.ty) * if self.double { 2 } else { 1 }
    }

    /// Which block and which of its slots a slot number means.
    fn cell(&self, slot: usize) -> ([i32; 3], usize) {
        let n = container::size_of(self.ty);
        if self.double && slot >= n { (self.parts[1], slot - n) } else { (self.parts[0], slot) }
    }

    /// The slots reachable through a face (vanilla `getSlotsForFace`; plain containers and
    /// shulker boxes: all of them).
    fn slots(&self, face: Face) -> &'static [usize] {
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

/// Block entity types hoppers move items in and out of.
fn reachable(ty: &str) -> bool {
    matches!(ty, "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "hopper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "crafter" | "jukebox")
}

/// Vanilla `BlockState.isCollisionShapeFullBlock`.
fn full_block(state: u16) -> bool {
    let r = registry();
    let boxes = &r.shapes[r.info(state).shape as usize];
    boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
}

impl Sim {
    /// The inventory hoppers reach at a block, made live (vanilla `getBlockContainer`).
    pub(super) fn hopper_inv(&mut self, pos: [i32; 3]) -> Option<Inv> {
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        // A composter has no block entity, yet hoppers fill and empty it (composter.rs).
        if let Some(ty) = super::composter::container_of(state) {
            return Some(Inv::one(pos, ty));
        }
        let ty = crate::data::block_entities::of_block(r.block_of(state).name)?;
        if !reachable(ty) {
            return None;
        }
        let mut inv = Inv::one(pos, ty);
        if ty == "chest" || ty == "trapped_chest" {
            if let Some(other) = double_chest_partner(&self.world, pos, state) {
                inv.parts = if r.prop(state, "type") == Some("right") { [pos, other] } else { [other, pos] };
                inv.double = true;
            }
        }
        for &p in inv.cells() {
            self.load_container(p);
            // Touching a loot chest fills it (vanilla `unpackLootTable`).
            self.unpack_loot(p);
            if !self.ticking.contains(&p) {
                self.hopper_used.insert(p, self.tick);
            }
        }
        Some(inv)
    }

    pub(super) fn inv_get(&self, inv: &Inv, slot: usize) -> ItemStack {
        let (p, i) = inv.cell(slot);
        if inv.ty.starts_with("composter") {
            return self.composter_stack(p, inv.ty);
        }
        self.containers.get(&p).and_then(|c| c.items.get(i)).cloned().unwrap_or_default()
    }

    /// Replace a slot's stack (vanilla `setItem`, so a furnace given new input restarts).
    pub(super) fn inv_put(&mut self, inv: &Inv, slot: usize, new: ItemStack) {
        let (p, i) = inv.cell(slot);
        if inv.ty.starts_with("composter") {
            return self.composter_put(p, inv.ty, new);
        }
        if inv.ty == "jukebox" {
            // A disc put in starts playing; taken out, the music stops (jukebox.rs).
            return self.jukebox_set(p, new);
        }
        let Some(c) = self.containers.get_mut(&p) else { return };
        let Some(old) = c.items.get(i).cloned() else { return };
        if let Some(m) = &mut c.machine {
            m.slot_set(i, &old, &new);
            c.machine_dirty = true;
        }
        c.items[i] = new;
        c.version = c.version.wrapping_add(1);
        self.contents_changed(p);
    }

    fn inv_empty(&self, inv: &Inv) -> bool {
        inv.cells().iter().all(|p| self.containers.get(p).is_none_or(|c| c.items.iter().all(|s| s.is_empty())))
    }

    /// Vanilla `isFullContainer`: every slot reachable through the face holds a full stack.
    fn inv_full(&self, inv: &Inv, face: Face) -> bool {
        inv.slots(face).iter().all(|&s| {
            let st = self.inv_get(inv, s);
            !st.is_empty() && st.count >= st.max_stack()
        })
    }

    /// Vanilla `canPlaceItem`, and `canPlaceItemThroughFace` for sided inventories.
    fn inv_accepts(&self, inv: &Inv, slot: usize, s: &ItemStack) -> bool {
        match inv.ty {
            "furnace" | "blast_furnace" | "smoker" => match slot {
                2 => false,
                1 => {
                    let bucket = items::item_id("bucket");
                    machine::is_fuel(s) || (Some(s.id) == bucket && Some(self.inv_get(inv, 1).id) != bucket)
                }
                _ => true,
            },
            "brewing_stand" => match slot {
                4 => machine::is_brewing_fuel(s),
                3 => machine::is_reagent(s),
                _ => machine::is_potion_input(s) && self.inv_get(inv, slot).is_empty(),
            },
            "shulker_box" => !s.info().name.ends_with("shulker_box"),
            "composter_in" | "composter_out" | "composter_full" => self.composter_accepts(inv.parts[0], inv.ty, s),
            "jukebox" => self.jukebox_accepts(inv.parts[0], s),
            "crafter" => match self.containers.get(&inv.parts[0]) {
                Some(c) => match &c.machine {
                    Some(Machine::Crafter(m)) => m.accepts(&c.items, slot),
                    _ => true,
                },
                None => false,
            },
            _ => true,
        }
    }

    /// Vanilla `canTakeItemThroughFace`.
    fn inv_gives(inv: &Inv, slot: usize, s: &ItemStack, face: Face) -> bool {
        match inv.ty {
            "furnace" | "blast_furnace" | "smoker" if face == Face::Down && slot == 1 => {
                tags().item("furnace_fuel_bottom_takeable").is_some_and(|t| t.contains(s.id))
            }
            "brewing_stand" if slot == 3 => s.info().name == "glass_bottle",
            _ => true,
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

    /// Vanilla `tryMoveInItem`.
    fn try_move_in(&mut self, from: Option<&Inv>, inv: &Inv, mut stack: ItemStack, slot: usize) -> ItemStack {
        if !self.inv_accepts(inv, slot, &stack) {
            return stack;
        }
        let current = self.inv_get(inv, slot);
        let was_empty = self.inv_empty(inv);
        let mut moved = false;
        if current.is_empty() {
            let max = stack.max_stack().min(99);
            let n = stack.count.min(max);
            self.inv_put(inv, slot, stack.with_count(n));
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
        if moved && was_empty && inv.ty == "hopper" {
            // A hopper that was empty waits a full cooldown before passing the item on,
            // a tick less if it already ticked this game tick before the one feeding it.
            let from_ticked = from.filter(|f| f.ty == "hopper").and_then(|f| match self.containers.get(&f.parts[0]).and_then(|c| c.machine.as_ref()) {
                Some(Machine::Hopper(h)) => Some(h.ticked),
                _ => None,
            });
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

    /// One tick of a hopper (vanilla `pushItemsTick`).
    pub(super) fn tick_hopper(&mut self, pos: [i32; 3]) {
        let tick = self.tick;
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(Machine::Hopper(h)) = &mut c.machine else { return };
        let before = h.cooldown;
        h.cooldown -= 1;
        h.ticked = tick;
        if h.cooldown > 0 {
            c.machine_dirty = true;
            return;
        }
        h.cooldown = 0;
        if before != 0 {
            c.machine_dirty = true;
        }
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        if r.block_of(state).name != "hopper" || r.prop(state, "enabled") == Some("false") {
            return;
        }
        let me = Inv::one(pos, "hopper");
        let mut changed = false;
        if !self.inv_empty(&me) {
            changed = self.hopper_eject(&me, r.prop(state, "facing").unwrap_or("down"));
        }
        let full = (0..5).all(|i| {
            let s = self.inv_get(&me, i);
            !s.is_empty() && s.count == s.max_stack()
        });
        if !full {
            changed |= self.hopper_suck(&me);
        }
        if changed {
            if let Some(c) = self.containers.get_mut(&pos) {
                if let Some(Machine::Hopper(h)) = &mut c.machine {
                    h.cooldown = MOVE_ITEM_SPEED;
                }
                c.machine_dirty = true;
                c.version = c.version.wrapping_add(1);
            }
            self.contents_changed(pos);
        }
    }

    /// Vanilla `ejectItems`: one item of the first stack that fits into the block faced.
    fn hopper_eject(&mut self, me: &Inv, facing: &str) -> bool {
        let [x, y, z] = me.parts[0];
        let (dx, dy, dz) = place::facing_step(facing);
        let Some(target) = self.hopper_inv([x + dx, y + dy, z + dz]) else { return false };
        // The item goes in through the target's face opposite the hopper's facing.
        let face = if facing == "down" { Face::Up } else { Face::Side };
        if self.inv_full(&target, face) {
            return false;
        }
        for slot in 0..me.size() {
            let s = self.inv_get(me, slot);
            if s.is_empty() {
                continue;
            }
            if self.inv_add(Some(me), &target, s.with_count(1), Some(face)).is_empty() {
                self.inv_put(me, slot, s.with_count(s.count - 1));
                return true;
            }
        }
        false
    }

    /// Vanilla `suckInItems`: one item out of the block above, or dropped items on top.
    fn hopper_suck(&mut self, me: &Inv) -> bool {
        let [x, y, z] = me.parts[0];
        if let Some(src) = self.hopper_inv([x, y + 1, z]) {
            for &slot in src.slots(Face::Down) {
                let s = self.inv_get(&src, slot);
                if s.is_empty() || !Self::inv_gives(&src, slot, &s, Face::Down) {
                    continue;
                }
                // A jukebox only gives its disc to a hopper with an empty slot (`canTakeItem`).
                if src.ty == "jukebox" && !(0..me.size()).any(|i| self.inv_get(me, i).is_empty()) {
                    continue;
                }
                if self.inv_add(Some(&src), me, s.with_count(1), None).is_empty() {
                    self.inv_put(&src, slot, s.with_count(s.count - 1));
                    return true;
                }
            }
            return false;
        }
        let above = self.world.get_block(x, y + 1, z);
        if full_block(above) && !tags().block("does_not_block_hoppers").is_some_and(|t| t.contains(registry().block_index(above))) {
            return false;
        }
        // Items touching the space from the hopper's bowl to a block above it.
        let area = Aabb { min: [x as f64, y as f64 + 0.6875, z as f64], max: [x as f64 + 1.0, y as f64 + 2.0, z as f64 + 1.0] };
        if self.item_index.0 != self.tick {
            // Dropped items by block, built once a tick for all hoppers.
            let mut index: HashMap<[i32; 3], Vec<i32>> = HashMap::new();
            for (id, e) in &self.entities {
                if matches!(e.body, Body::Item { .. }) {
                    index.entry(e.pos.map(|v| v.floor() as i32)).or_default().push(*id);
                }
            }
            self.item_index = (self.tick, index);
        }
        // An item 0.25 wide touching the area stands in one of these 18 blocks.
        let mut found = Vec::new();
        for bx in x - 1..=x + 1 {
            for by in y..=y + 1 {
                for bz in z - 1..=z + 1 {
                    for id in self.item_index.1.get(&[bx, by, bz]).into_iter().flatten() {
                        if self.entities.get(id).is_some_and(|e| Aabb::at(e.pos, e.size(), e.size()).intersects(&area)) {
                            found.push(*id);
                        }
                    }
                }
            }
        }
        found.sort_unstable();
        for id in found {
            let Some(Body::Item { stack, .. }) = self.entities.get(&id).map(|e| &e.body) else { continue };
            let stack = stack.clone();
            let rest = self.inv_add(None, me, stack.clone(), None);
            if rest.is_empty() {
                self.entities.remove(&id);
                self.broadcast(Event::EntitiesRemoved(vec![id]));
                return true;
            }
            if rest != stack {
                if let Some(e) = self.entities.get_mut(&id) {
                    if let Body::Item { stack, .. } = &mut e.body {
                        *stack = rest;
                    }
                    let snap = e.snapshot(id);
                    self.broadcast(Event::EntityChanged(snap));
                }
            }
        }
        false
    }

    /// Write back and let go of containers no hopper has touched for a while.
    pub(super) fn release_idle_containers(&mut self) {
        if self.tick % 20 != 0 || self.hopper_used.is_empty() {
            return;
        }
        let tick = self.tick;
        let idle: Vec<[i32; 3]> = self.hopper_used.iter().filter(|(_, t)| tick - **t >= KEEP_LOADED).map(|(p, _)| *p).collect();
        for pos in idle {
            self.hopper_used.remove(&pos);
            let viewed = self.players.values().any(|p| p.menu.sources.contains(&Store::Block(pos)));
            if !self.ticking.contains(&pos) && !viewed {
                self.store_container(pos, true);
            }
        }
    }
}

/// The other half of a double chest, if the chest at `pos` is one.
pub(super) fn double_chest_partner(world: &World, [x, y, z]: [i32; 3], state: u16) -> Option<[i32; 3]> {
    let (px, pz) = crate::world::encode::chest_partner(x, z, state)?;
    let other = world.get_block(px, y, pz);
    let r = registry();
    (r.block_of(other).name == r.block_of(state).name && crate::world::encode::chest_partner(px, pz, other) == Some((x, z))).then_some([px, y, pz])
}
