//! A player's inventory and the Java container-click rules (vanilla `AbstractContainerMenu`
//! and `InventoryMenu`), applied by the server so it never has to trust the client.

use super::item::ItemStack;
use crate::data::items::slot;

/// Internal slot layout.
pub const MAIN_END: usize = 36; // 9..36 is the main inventory
pub const FEET: usize = 36;
pub const LEGS: usize = 37;
pub const CHEST: usize = 38;
pub const HEAD: usize = 39;
pub const OFFHAND: usize = 40;
pub const CRAFT: usize = 41; // 41..45: the 2×2 grid
pub const RESULT: usize = 45;
pub const SIZE: usize = 46;

/// Java container_click modes.
pub mod mode {
    pub const PICKUP: u8 = 0;
    pub const QUICK_MOVE: u8 = 1;
    pub const SWAP: u8 = 2;
    pub const CLONE: u8 = 3;
    pub const THROW: u8 = 4;
    pub const QUICK_CRAFT: u8 = 5;
    pub const PICKUP_ALL: u8 = 6;
}

pub struct Inventory {
    pub slots: Vec<ItemStack>,
    /// The stack held by the mouse (Java) while a screen is open.
    pub cursor: ItemStack,
    pub selected: usize,
    /// Bumped on every change; Java clients echo it so stale clicks can be detected.
    pub state_id: i32,
    /// Slots changed since the last flush (bit per internal slot), and the cursor.
    pub dirty: u64,
    pub cursor_dirty: bool,
    drag: Drag,
}

#[derive(Default)]
struct Drag {
    active: bool,
    kind: u8,
    slots: Vec<usize>,
}

/// A slot named by a Bedrock item stack request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReqSlot {
    /// An internal slot (see the layout above).
    Slot(u8),
    Cursor,
    /// The creative/crafting output, which only lives for one request.
    Created,
}

/// One action of a Bedrock item stack request.
#[derive(Clone, Debug)]
pub enum StackAction {
    /// Take or place: move `count` items, merging onto a matching stack.
    Move { count: u8, from: ReqSlot, to: ReqSlot },
    Swap { a: ReqSlot, b: ReqSlot },
    Drop { count: u8, from: ReqSlot },
    /// Creative only: delete items.
    Destroy { count: u8, from: ReqSlot },
    /// Creative only: put a full stack of this item in the created output.
    Creative { item: ItemStack },
}

/// Something a click wants thrown into the world.
pub type Drops = Vec<ItemStack>;

impl Default for Inventory {
    fn default() -> Self {
        Inventory { slots: vec![ItemStack::EMPTY; SIZE], cursor: ItemStack::EMPTY, selected: 0, state_id: 0, dirty: 0, cursor_dirty: false, drag: Drag::default() }
    }
}

/// Java inventory-menu slot number to internal slot.
pub fn from_java(s: i16) -> Option<usize> {
    Some(match s {
        0 => RESULT,
        1..=4 => CRAFT + (s as usize - 1),
        5 => HEAD,
        6 => CHEST,
        7 => LEGS,
        8 => FEET,
        9..=35 => s as usize,
        36..=44 => s as usize - 36,
        45 => OFFHAND,
        _ => return None,
    })
}

pub fn to_java(i: usize) -> i16 {
    match i {
        0..=8 => i as i16 + 36,
        9..=35 => i as i16,
        FEET => 8,
        LEGS => 7,
        CHEST => 6,
        HEAD => 5,
        OFFHAND => 45,
        RESULT => 0,
        _ => (i - CRAFT) as i16 + 1,
    }
}

/// Equipment slot an internal armor slot holds.
fn armor_kind(i: usize) -> Option<u8> {
    Some(match i {
        FEET => slot::FEET,
        LEGS => slot::LEGS,
        CHEST => slot::CHEST,
        HEAD => slot::HEAD,
        _ => return None,
    })
}

/// Internal armor slot for an equipment slot.
pub fn armor_slot(kind: u8) -> Option<usize> {
    Some(match kind {
        slot::FEET => FEET,
        slot::LEGS => LEGS,
        slot::CHEST => CHEST,
        slot::HEAD => HEAD,
        _ => return None,
    })
}

impl Inventory {
    pub fn set(&mut self, i: usize, s: ItemStack) {
        if self.slots[i] != s {
            self.slots[i] = s;
            self.dirty |= 1 << i;
            self.state_id = self.state_id.wrapping_add(1) & 0x7fff;
        }
    }

    fn set_cursor(&mut self, s: ItemStack) {
        if self.cursor != s {
            self.cursor = s;
            self.cursor_dirty = true;
            self.state_id = self.state_id.wrapping_add(1) & 0x7fff;
        }
    }

    pub fn held(&self) -> &ItemStack {
        &self.slots[self.selected]
    }

    pub fn all_dirty(&mut self) {
        self.dirty = (1 << SIZE) - 1;
        self.cursor_dirty = true;
    }

    pub fn take_dirty(&mut self) -> (Vec<usize>, bool) {
        let d = std::mem::take(&mut self.dirty);
        let c = std::mem::take(&mut self.cursor_dirty);
        ((0..SIZE).filter(|i| d >> i & 1 != 0).collect(), c)
    }

    /// Whether a stack may be put in a slot.
    pub fn may_place(&self, i: usize, s: &ItemStack) -> bool {
        match i {
            RESULT => false,
            _ => match armor_kind(i) {
                Some(k) => s.info().equip_slot == k,
                None => true,
            },
        }
    }

    fn slot_max(&self, i: usize, s: &ItemStack) -> u8 {
        if armor_kind(i).is_some() { 1 } else { s.max_stack() }
    }

    /// Add a stack to the main inventory (vanilla `Inventory.add`): first onto matching
    /// stacks (held slot, offhand, then in order), then into the first empty slot.
    /// Returns what did not fit.
    pub fn add(&mut self, mut s: ItemStack) -> ItemStack {
        let order = std::iter::once(self.selected).chain(std::iter::once(OFFHAND)).chain(0..MAIN_END);
        for i in order.collect::<Vec<_>>() {
            if s.is_empty() {
                return s;
            }
            let cur = &self.slots[i];
            if !cur.is_empty() && cur.stacks_with(&s) && cur.count < cur.max_stack() {
                let n = (cur.max_stack() - cur.count).min(s.count);
                let mut c = cur.clone();
                c.count += n;
                self.set(i, c);
                s.shrink(n);
            }
        }
        while !s.is_empty() {
            let Some(i) = (0..MAIN_END).find(|&i| self.slots[i].is_empty()) else { break };
            let n = s.max_stack().min(s.count);
            self.set(i, s.split(n));
        }
        s
    }

    /// Room for (part of) a stack, without changing anything (for hoppers, milestone 4).
    #[allow(dead_code)]
    pub fn can_take(&self, s: &ItemStack) -> bool {
        (0..MAIN_END).chain(std::iter::once(OFFHAND)).any(|i| {
            let c = &self.slots[i];
            (c.is_empty() && i != OFFHAND) || (c.stacks_with(s) && c.count < c.max_stack())
        })
    }

    /// Drop `n` items (or all) from a slot; returns what to throw.
    pub fn remove(&mut self, i: usize, n: u8) -> ItemStack {
        let mut s = self.slots[i].clone();
        let out = s.split(n);
        self.set(i, s);
        out
    }

    /// Move items into the range `[start, end)` (vanilla `moveItemStackTo`).
    fn move_to(&mut self, s: &mut ItemStack, range: impl Iterator<Item = usize> + Clone) {
        if s.max_stack() > 1 {
            for i in range.clone() {
                if s.is_empty() {
                    return;
                }
                let cur = self.slots[i].clone();
                if !cur.is_empty() && cur.stacks_with(s) {
                    let max = self.slot_max(i, &cur);
                    if cur.count < max {
                        let n = (max - cur.count).min(s.count);
                        self.set(i, cur.with_count(cur.count + n));
                        s.shrink(n);
                    }
                }
            }
        }
        for i in range {
            if s.is_empty() {
                return;
            }
            if self.slots[i].is_empty() && self.may_place(i, s) {
                let n = self.slot_max(i, s).min(s.count);
                self.set(i, s.split(n));
            }
        }
    }

    /// Shift-click (vanilla `InventoryMenu.quickMoveStack`), Java slot numbering semantics.
    fn quick_move(&mut self, i: usize) {
        let mut s = self.slots[i].clone();
        if s.is_empty() || i == RESULT {
            return; // crafting results are handled with recipes
        }
        let inv_all = (9..MAIN_END).chain(0..9); // Java 9..45: main then hotbar
        let kind = s.info().equip_slot;
        if (CRAFT..RESULT).contains(&i) || armor_kind(i).is_some() || i == OFFHAND {
            self.move_to(&mut s, inv_all);
        } else if let Some(a) = armor_slot(kind).filter(|&a| self.slots[a].is_empty()) {
            self.move_to(&mut s, a..a + 1);
        } else if kind == slot::OFFHAND && self.slots[OFFHAND].is_empty() {
            self.move_to(&mut s, OFFHAND..OFFHAND + 1);
        } else if (9..MAIN_END).contains(&i) {
            self.move_to(&mut s, 0..9);
        } else {
            self.move_to(&mut s, 9..MAIN_END);
        }
        self.set(i, s);
    }

    /// Apply a Java container click to the player's own inventory screen.
    /// `creative` enables middle-click cloning. Returns stacks to throw.
    pub fn click(&mut self, slot_num: i16, button: u8, mode: u8, creative: bool) -> Drops {
        let mut drops = Drops::new();
        if mode != mode::QUICK_CRAFT && self.drag.active {
            self.drag = Drag::default();
        }
        match mode {
            mode::PICKUP | mode::QUICK_MOVE if slot_num == -999 => {
                if mode == mode::PICKUP && !self.cursor.is_empty() {
                    let mut c = self.cursor.clone();
                    let out = if button == 0 { std::mem::take(&mut c) } else { c.split(1) };
                    self.set_cursor(c);
                    drops.push(out);
                }
            }
            mode::PICKUP => {
                let Some(i) = from_java(slot_num) else { return drops };
                if i == RESULT {
                    return drops;
                }
                let cur = self.slots[i].clone();
                let mut cursor = self.cursor.clone();
                if cur.is_empty() {
                    if !cursor.is_empty() && self.may_place(i, &cursor) {
                        let n = if button == 0 { cursor.count } else { 1 };
                        let n = n.min(self.slot_max(i, &cursor));
                        let put = cursor.split(n);
                        self.set(i, put);
                        self.set_cursor(cursor);
                    }
                } else if cursor.is_empty() {
                    let n = if button == 0 { cur.count } else { cur.count.div_ceil(2) };
                    let mut rest = cur;
                    let taken = rest.split(n);
                    self.set(i, rest);
                    self.set_cursor(taken);
                } else if cur.stacks_with(&cursor) {
                    if self.may_place(i, &cursor) {
                        let max = self.slot_max(i, &cur);
                        let want = if button == 0 { cursor.count } else { 1 };
                        let n = want.min(max.saturating_sub(cur.count));
                        if n > 0 {
                            self.set(i, cur.with_count(cur.count + n));
                            cursor.shrink(n);
                            self.set_cursor(cursor);
                        }
                    }
                } else if self.may_place(i, &cursor) && cursor.count <= self.slot_max(i, &cursor) {
                    self.set(i, cursor);
                    self.set_cursor(cur);
                }
            }
            mode::QUICK_MOVE => {
                if let Some(i) = from_java(slot_num) {
                    self.quick_move(i);
                }
            }
            mode::SWAP => {
                let Some(i) = from_java(slot_num) else { return drops };
                let other = match button {
                    0..=8 => button as usize,
                    40 => OFFHAND,
                    _ => return drops,
                };
                if i == RESULT || i == other {
                    return drops;
                }
                let (a, b) = (self.slots[i].clone(), self.slots[other].clone());
                if (b.is_empty() || self.may_place(i, &b)) && (a.is_empty() || self.may_place(other, &a)) {
                    if b.count <= self.slot_max(i, &b).max(1) {
                        self.set(i, b);
                        self.set(other, a);
                    }
                }
            }
            mode::CLONE => {
                if creative && self.cursor.is_empty() {
                    if let Some(i) = from_java(slot_num) {
                        let s = &self.slots[i];
                        if !s.is_empty() {
                            let c = s.with_count(s.max_stack());
                            self.set_cursor(c);
                        }
                    }
                }
            }
            mode::THROW => {
                if self.cursor.is_empty() {
                    if let Some(i) = from_java(slot_num).filter(|&i| i != RESULT) {
                        let n = if button == 0 { 1 } else { self.slots[i].count };
                        let out = self.remove(i, n);
                        if !out.is_empty() {
                            drops.push(out);
                        }
                    }
                }
            }
            mode::QUICK_CRAFT => self.drag(slot_num, button, creative),
            mode::PICKUP_ALL => {
                let mut cursor = self.cursor.clone();
                if cursor.is_empty() || from_java(slot_num).is_some_and(|i| !self.slots[i].is_empty()) {
                    return drops;
                }
                let max = cursor.max_stack();
                // Two passes: partial stacks first, then full ones (vanilla order: Java slot 0 up).
                for pass in 0..2 {
                    for js in 0..46i16 {
                        let Some(i) = from_java(js) else { continue };
                        if cursor.count >= max {
                            break;
                        }
                        let s = self.slots[i].clone();
                        if i == RESULT || s.is_empty() || !s.stacks_with(&cursor) {
                            continue;
                        }
                        if pass == 0 && s.count == s.max_stack() {
                            continue;
                        }
                        let n = (max - cursor.count).min(s.count);
                        cursor.count += n;
                        self.set(i, s.with_count(s.count - n));
                    }
                }
                self.set_cursor(cursor);
            }
            _ => {}
        }
        drops
    }

    /// Mouse drag across slots (QUICK_CRAFT): start, add slots, then spread the cursor.
    fn drag(&mut self, slot_num: i16, button: u8, creative: bool) {
        let stage = button & 3;
        let kind = (button >> 2) & 3;
        match stage {
            0 => {
                if kind == 2 && !creative {
                    return;
                }
                self.drag = Drag { active: true, kind, slots: Vec::new() };
            }
            1 => {
                if !self.drag.active || self.drag.kind != kind {
                    return;
                }
                let Some(i) = from_java(slot_num) else { return };
                let s = &self.slots[i];
                let fits = self.may_place(i, &self.cursor) && (s.is_empty() || s.stacks_with(&self.cursor));
                if fits && !self.drag.slots.contains(&i) && self.drag.slots.len() < (self.cursor.count as usize).max(if kind == 2 { 46 } else { 0 }) {
                    self.drag.slots.push(i);
                }
            }
            2 => {
                let d = std::mem::take(&mut self.drag);
                if !d.active || d.slots.is_empty() || d.kind != kind {
                    return;
                }
                let mut cursor = self.cursor.clone();
                if cursor.is_empty() {
                    return;
                }
                let n = d.slots.len() as u8;
                let per = cursor.count / n; // vanilla splits the starting stack evenly
                for &i in &d.slots {
                    if cursor.is_empty() && kind != 2 {
                        break;
                    }
                    let cur = self.slots[i].clone();
                    let max = self.slot_max(i, &cursor);
                    let base = if cur.is_empty() { 0 } else { cur.count };
                    let add = match kind {
                        0 => per,
                        1 => 1,
                        _ => max,
                    };
                    let target = (base + add).min(max);
                    let added = target.saturating_sub(base);
                    if added == 0 {
                        continue;
                    }
                    self.set(i, cursor.with_count(target));
                    if kind != 2 {
                        cursor.count -= added.min(cursor.count);
                    }
                }
                if cursor.count == 0 {
                    cursor = ItemStack::EMPTY;
                }
                self.set_cursor(cursor);
            }
            _ => {}
        }
    }

    /// Screen closed: whatever is on the cursor or in the crafting grid goes back into the
    /// inventory, or is thrown when there is no room.
    pub fn close(&mut self) -> Drops {
        let mut drops = Drops::new();
        let mut back = vec![std::mem::take(&mut self.cursor)];
        if !back[0].is_empty() {
            self.cursor_dirty = true;
        }
        for i in CRAFT..=RESULT {
            if i != RESULT && !self.slots[i].is_empty() {
                back.push(self.remove(i, 99));
            }
        }
        for s in back {
            if !s.is_empty() {
                let rest = self.add(s);
                if !rest.is_empty() {
                    drops.push(rest);
                }
            }
        }
        drops
    }

    // ---------- Bedrock item stack requests ----------

    fn req_get(&self, s: ReqSlot, created: &ItemStack) -> ItemStack {
        match s {
            ReqSlot::Slot(i) => self.slots[i as usize].clone(),
            ReqSlot::Cursor => self.cursor.clone(),
            ReqSlot::Created => created.clone(),
        }
    }

    fn req_set(&mut self, s: ReqSlot, v: ItemStack, created: &mut ItemStack) {
        match s {
            ReqSlot::Slot(i) => self.set(i as usize, v),
            ReqSlot::Cursor => self.set_cursor(v),
            ReqSlot::Created => *created = v,
        }
    }

    fn req_accepts(&self, s: ReqSlot, item: &ItemStack) -> bool {
        match s {
            ReqSlot::Slot(i) => (i as usize) < SIZE && self.may_place(i as usize, item),
            ReqSlot::Cursor => true,
            ReqSlot::Created => false,
        }
    }

    /// Apply one Bedrock item stack request: every action or none. Returns the slots it
    /// changed and what it threw out; the inventory is left untouched on failure.
    pub fn apply_request(&mut self, actions: &[StackAction], creative: bool) -> Result<(Vec<ReqSlot>, Drops), &'static str> {
        let (saved, saved_cursor, saved_state) = (self.slots.clone(), self.cursor.clone(), self.state_id);
        let (dirty, cursor_dirty) = (self.dirty, self.cursor_dirty);
        let mut created = ItemStack::EMPTY;
        let mut changed = Vec::new();
        let mut drops = Drops::new();
        let mut run = || -> Result<(), &'static str> {
            for a in actions {
                match *a {
                    StackAction::Move { count, from, to } => {
                        let mut src = self.req_get(from, &created);
                        let mut dst = self.req_get(to, &created);
                        if count == 0 || src.count < count || from == to {
                            return Err("bad move count");
                        }
                        if !self.req_accepts(to, &src) {
                            return Err("slot does not take that item");
                        }
                        let max = match to {
                            ReqSlot::Slot(i) => self.slot_max(i as usize, &src),
                            _ => src.max_stack(),
                        };
                        if dst.is_empty() {
                            if count > max {
                                return Err("stack too large");
                            }
                            dst = src.with_count(count);
                        } else if dst.stacks_with(&src) && dst.count as u32 + count as u32 <= max as u32 {
                            dst.count += count;
                        } else {
                            return Err("stacks do not merge");
                        }
                        src.shrink(count);
                        self.req_set(from, src, &mut created);
                        self.req_set(to, dst, &mut created);
                        changed.extend([from, to]);
                    }
                    StackAction::Swap { a, b } => {
                        let (x, y) = (self.req_get(a, &created), self.req_get(b, &created));
                        if (!y.is_empty() && !self.req_accepts(a, &y)) || (!x.is_empty() && !self.req_accepts(b, &x)) {
                            return Err("slot does not take that item");
                        }
                        self.req_set(a, y, &mut created);
                        self.req_set(b, x, &mut created);
                        changed.extend([a, b]);
                    }
                    StackAction::Drop { count, from } => {
                        let mut src = self.req_get(from, &created);
                        if count == 0 || src.count < count {
                            return Err("bad drop count");
                        }
                        drops.push(src.split(count));
                        self.req_set(from, src, &mut created);
                        changed.push(from);
                    }
                    StackAction::Destroy { count, from } => {
                        if !creative {
                            return Err("destroying items needs creative");
                        }
                        let mut src = self.req_get(from, &created);
                        if count == 0 || src.count < count {
                            return Err("bad destroy count");
                        }
                        src.shrink(count);
                        self.req_set(from, src, &mut created);
                        changed.push(from);
                    }
                    StackAction::Creative { ref item } => {
                        if !creative {
                            return Err("creative pick outside creative");
                        }
                        created = item.clone();
                    }
                }
            }
            Ok(())
        };
        match run() {
            Ok(()) => {
                changed.retain(|s| *s != ReqSlot::Created);
                changed.sort_unstable_by_key(|s| match s {
                    ReqSlot::Slot(i) => *i as u16,
                    ReqSlot::Cursor => 1000,
                    ReqSlot::Created => 1001,
                });
                changed.dedup();
                Ok((changed, drops))
            }
            Err(e) => {
                self.slots = saved;
                self.cursor = saved_cursor;
                self.state_id = saved_state;
                self.dirty = dirty;
                self.cursor_dirty = cursor_dirty;
                Err(e)
            }
        }
    }

    // ---------- save format ----------

    /// Vanilla's `Inventory` list (slots 0..36) and `equipment` compound.
    pub fn to_nbt(&self) -> (crate::nbt::Tag, crate::nbt::Compound) {
        use crate::nbt::{Compound, Tag};
        let mut list = Vec::new();
        for i in 0..MAIN_END {
            let s = &self.slots[i];
            if !s.is_empty() {
                let mut c = s.to_nbt();
                c.insert("Slot", Tag::Byte(i as i8));
                list.push(Tag::Compound(c));
            }
        }
        let mut eq = Compound::new();
        for (i, k) in [(FEET, "feet"), (LEGS, "legs"), (CHEST, "chest"), (HEAD, "head"), (OFFHAND, "offhand")] {
            if !self.slots[i].is_empty() {
                eq.insert(k, Tag::Compound(self.slots[i].to_nbt()));
            }
        }
        (Tag::List(10, list), eq)
    }

    pub fn load_nbt(&mut self, inv: Option<&[crate::nbt::Tag]>, eq: Option<&crate::nbt::Compound>) {
        for t in inv.unwrap_or(&[]) {
            let Some(c) = t.as_compound() else { continue };
            let s = ItemStack::from_nbt(c);
            match c.int("Slot").unwrap_or(-1) {
                n @ 0..=35 => self.slots[n as usize] = s,
                // Pre-1.21.5 saves keep armor and the offhand in the same list.
                100 => self.slots[FEET] = s,
                101 => self.slots[LEGS] = s,
                102 => self.slots[CHEST] = s,
                103 => self.slots[HEAD] = s,
                -106 => self.slots[OFFHAND] = s,
                _ => {}
            }
        }
        if let Some(eq) = eq {
            for (i, k) in [(FEET, "feet"), (LEGS, "legs"), (CHEST, "chest"), (HEAD, "head"), (OFFHAND, "offhand")] {
                if let Some(c) = eq.compound(k) {
                    self.slots[i] = ItemStack::from_nbt(c);
                }
            }
        }
        self.all_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(item_id(name).unwrap(), n)
    }

    #[test]
    fn clicks() {
        let mut inv = Inventory::default();
        assert!(inv.add(stack("dirt", 70)).is_empty());
        assert_eq!((inv.slots[0].count, inv.slots[1].count), (64, 6));
        // Right-click picks up half (rounded up), left-click on an empty slot puts it down.
        inv.click(36, 1, mode::PICKUP, false);
        assert_eq!((inv.cursor.count, inv.slots[0].count), (32, 32));
        inv.click(20, 0, mode::PICKUP, false);
        assert_eq!((inv.cursor.count, inv.slots[20].count), (0, 32));
        // Shift-click from the main inventory goes to the hotbar, merging first.
        inv.click(20, 0, mode::QUICK_MOVE, false);
        assert_eq!((inv.slots[20].count, inv.slots[0].count, inv.slots[1].count), (0, 64, 6));
        // Armor only fits its slot; shift-click equips it.
        assert!(inv.add(stack("iron_helmet", 1)).is_empty());
        let h = (0..36).find(|&i| inv.slots[i].id == item_id("iron_helmet").unwrap()).unwrap();
        inv.click(to_java(h), 0, mode::QUICK_MOVE, false);
        assert_eq!(inv.slots[HEAD].id, item_id("iron_helmet").unwrap());
        // Dirt cannot be worn.
        inv.click(36, 0, mode::PICKUP, false);
        inv.click(8, 0, mode::PICKUP, false);
        assert!(inv.slots[FEET].is_empty());
        // Drag 64 dirt left across 3 empty slots: 21 each, 1 left on the cursor.
        for (s, b) in [(-999, 0), (30, 1), (31, 1), (32, 1), (-999, 2)] {
            inv.click(s, b, mode::QUICK_CRAFT, false);
        }
        assert_eq!((inv.slots[30].count, inv.slots[31].count, inv.slots[32].count, inv.cursor.count), (21, 21, 21, 1));
        // Q on a slot throws one (only with nothing on the cursor).
        inv.click(33, 0, mode::PICKUP, false);
        let d = inv.click(30, 0, mode::THROW, false);
        assert_eq!((d.len(), d[0].count, inv.slots[30].count), (1, 1, 20));
        // Closing returns the cursor to the inventory.
        assert!(inv.close().is_empty());
        assert!(inv.cursor.is_empty());
    }
}
