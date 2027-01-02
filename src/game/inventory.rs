//! A player's inventory: the slots, the cursor, change tracking and the save format. The
//! click rules of every screen, this one included, are in `menu`.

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
/// Behind them, for `at` and `set` alone: what is in `Inventory::tack`.
pub const BODY: usize = SIZE;
pub const SADDLE: usize = SIZE + 1;
const TACK: [&str; 2] = ["body", "saddle"];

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

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub struct Inventory {
    pub slots: Vec<ItemStack>,
    /// What horses wear: body armour and saddle. Players have these places too, but no screen
    /// shows them: only commands, dispensers and items made for it get there.
    pub tack: [ItemStack; 2],
    /// The stack held by the mouse (Java) while a screen is open.
    pub cursor: ItemStack,
    /// What is on the cursor of the inventory's own screen while another is open over it, and
    /// whether the client has yet to be told of it (`InventoryMenu.carried`).
    aside: (ItemStack, bool),
    pub selected: usize,
    /// How often a Java client was told of slots of the screen `counted` (`incrementStateId`);
    /// it says the number with each click, so that one from before the last news is noticed.
    pub state_id: i32,
    counted: u8,
    /// The count of the own inventory's screen while another is open.
    own_state: i32,
    /// Slots the client has to be told of (bit per internal slot), and the cursor.
    pub dirty: u64,
    pub cursor_dirty: bool,
    /// Slots where a click has put another piece of the same kind (an old helmet for a new one):
    /// that is heard too, if it is worn there.
    pub replaced: u64,
    /// Slots with something else in them since advancements and recipes last looked; the same
    /// since a screen other than the inventory came up; and which that is (its window).
    pub changed: u64,
    /// What was in those of the inventory's own slots then.
    before: Vec<(u8, ItemStack)>,
    /// The same since plugins last looked (sim/plugin_counts.rs).
    pub moved: u64,
    behind: u64,
    screen: u8,
}

/// A slot named by a Bedrock item stack request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ReqSlot {
    /// An internal slot (see the layout above).
    Slot(u8),
    Cursor,
    /// The creative/crafting output, which only lives for one request.
    Created,
    /// A slot of the open screen (its index in the screen's slot list).
    Menu(u8),
}

/// One action of a Bedrock item stack request.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum StackAction {
    /// Take or place: move `count` items, merging onto a matching stack.
    Move { count: u8, from: ReqSlot, to: ReqSlot },
    Swap { a: ReqSlot, b: ReqSlot },
    Drop { count: u8, from: ReqSlot },
    /// Creative only: delete items.
    Destroy { count: u8, from: ReqSlot },
    /// Creative only: put a full stack of this item in the created output.
    Creative { item: ItemStack },
    /// Craft a recipe `times` times into the created output; `auto` when the recipe book
    /// takes the ingredients straight from the inventory.
    /// Without a recipe: whatever the grid makes.
    Craft { recipe: Option<u16>, times: u8, auto: bool },
    /// Use up crafting ingredients.
    Consume { count: u8, from: ReqSlot },
    /// A work block's craft (grindstone, anvil...) into the created output.
    Work(super::menu::WorkReq),
    /// Put `count` items of a slot into the bundle lying in another slot.
    BundleIn { count: u8, from: ReqSlot, bundle: ReqSlot },
    /// Take `count` items of a stack out of the bundle lying in a slot. `slot` is the
    /// stack's place as Bedrock counts them: the oldest stack is 0.
    BundleOut { count: u8, bundle: ReqSlot, slot: u8, to: ReqSlot },
}

/// Something a click wants thrown into the world.
pub type Drops = Vec<ItemStack>;

impl Default for Inventory {
    fn default() -> Self {
        Inventory { slots: vec![ItemStack::EMPTY; SIZE], tack: [ItemStack::EMPTY; 2], cursor: ItemStack::EMPTY, aside: Default::default(), selected: 0, state_id: 0, counted: 0, own_state: 0, dirty: 0, cursor_dirty: false, replaced: 0, changed: 0, before: Vec::new(), moved: 0, behind: 0, screen: 0 }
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

impl Inventory {
    /// What a slot holds, body armour and saddle included.
    pub fn at(&self, i: usize) -> &ItemStack {
        self.slots.get(i).unwrap_or_else(|| &self.tack[i - SIZE])
    }

    pub fn set(&mut self, i: usize, mut s: ItemStack) {
        // (Some air is no more than none.)
        if s.is_empty() {
            s = ItemStack::EMPTY;
        }
        if i >= SIZE {
            self.tack[i - SIZE] = s;
            return;
        }
        if self.slots[i] != s {
            let was = std::mem::replace(&mut self.slots[i], s);
            if i < CRAFT && self.changed & 1 << i == 0 {
                self.before.push((i as u8, was));
            }
            self.dirty |= 1 << i;
            self.changed |= 1 << i;
            self.moved |= 1 << i;
        }
    }

    pub fn set_cursor(&mut self, s: ItemStack) {
        if self.cursor != s {
            self.cursor = s;
            self.cursor_dirty = true;
        }
    }

    /// Another screen opens over the inventory's: that one starts with nothing on the cursor.
    pub fn put_aside(&mut self) {
        self.aside = (std::mem::take(&mut self.cursor), std::mem::take(&mut self.cursor_dirty));
    }

    /// It has closed, and the cursor holds again what it held before.
    pub fn take_back(&mut self) {
        (self.cursor, self.cursor_dirty) = std::mem::take(&mut self.aside);
    }

    /// Whether there is something on the cursor (also under another screen) or in the crafting grid beside the inventory.
    pub fn in_hand(&self) -> bool {
        !self.cursor.is_empty() || !self.aside.0.is_empty() || self.slots[CRAFT..RESULT].iter().any(|s| !s.is_empty())
    }

    /// What lies in the crafting grid beside the inventory is taken out.
    pub fn empty_grid(&mut self) -> Vec<ItemStack> {
        self.set(RESULT, ItemStack::EMPTY);
        (CRAFT..CRAFT + 4).map(|i| std::mem::take(&mut self.slots[i])).collect()
    }

    /// The state number of the open screen `window`: each has its own count.
    pub fn state(&mut self, window: u8) -> i32 {
        if window != self.counted {
            if self.counted == 0 {
                self.own_state = self.state_id;
            }
            self.state_id = if window == 0 { self.own_state } else { 0 };
            self.counted = window;
        }
        self.state_id
    }

    /// A new body's inventory: nothing was told of it yet.
    pub fn count_anew(&mut self) {
        (self.state_id, self.counted, self.own_state) = (0, 0, 0);
    }

    /// The same, one further: the client is about to be told of slots.
    pub fn next_state(&mut self, window: u8) -> i32 {
        self.state_id = (self.state(window) + 1) & 0x7fff;
        self.state_id
    }

    pub fn held(&self) -> &ItemStack {
        &self.slots[self.selected]
    }

    /// The slots `inventory_changed` is told of now (`ServerPlayer.containerListener`), while the
    /// window `screen` is open (0: none but the inventory). A screen begins with not knowing
    /// what is in the player's slots, and has none for armor and the other hand (a lectern's has
    /// none of them: `shown`); of those the inventory learns when it closes
    /// (`AbstractContainerMenu.transferState` takes the others over as they are).
    /// `looked`: this one has had a look at everything before anybody listens (`CrafterMenu`).
    pub fn take_changed(&mut self, screen: u8, shown: bool, looked: bool) -> u64 {
        let mut changed = std::mem::take(&mut self.changed) & ((1 << CRAFT) - 1);
        // (What is as it was at the last look is no news.)
        for (i, was) in self.before.drain(..) {
            if self.slots[i as usize] == was {
                changed &= !(1 << i);
            }
        }
        let mut now = changed;
        if screen != self.screen {
            self.screen = screen;
            now = match screen {
                0 => now | std::mem::take(&mut self.behind),
                _ if looked => 0,
                _ => now | self.filled(FEET),
            };
        }
        if screen != 0 {
            let here = if shown { (1 << FEET) - 1 } else { 0 };
            self.behind |= changed & !here;
            now &= here;
        }
        now
    }

    /// Whether `take_changed` may come to something.
    pub fn may_have_changed(&self, screen: u8) -> bool {
        self.changed & ((1 << CRAFT) - 1) != 0 || screen != self.screen
    }

    /// The slots before `end` that hold something.
    fn filled(&self, end: usize) -> u64 {
        (0..end).filter(|&i| !self.slots[i].is_empty()).fold(0, |m, i| m | 1 << i)
    }

    /// A new body: everything in it is news (`initInventoryMenu`), and the client is told.
    pub fn begin(&mut self) {
        self.before.clear();
        self.changed |= self.filled(CRAFT);
        self.all_dirty();
    }

    /// The client is told everything again.
    pub fn all_dirty(&mut self) {
        self.dirty = (1 << SIZE) - 1;
        self.moved = self.dirty;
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
                Some(k) => crate::game::mob::pickup::fits_player(s, k),
                None => true,
            },
        }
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
    pub fn can_take(&self, s: &ItemStack) -> bool {
        (0..MAIN_END).chain(std::iter::once(OFFHAND)).any(|i| {
            let c = &self.slots[i];
            (c.is_empty() && i != OFFHAND) || (c.stacks_with(s) && c.count < c.max_stack())
        })
    }

    /// How many of an item [`Self::add`] finds room for.
    pub fn room_for(&self, s: &ItemStack) -> u32 {
        let each = s.max_stack();
        let in_slot = |i: usize| {
            let c = &self.slots[i];
            match c.is_empty() {
                true if i == OFFHAND => 0,
                true => each,
                false if c.stacks_with(s) => each.saturating_sub(c.count),
                false => 0,
            }
        };
        (0..MAIN_END).chain([OFFHAND]).map(|i| in_slot(i) as u32).sum()
    }

    /// Drop `n` items (or all) from a slot; returns what to throw.
    pub fn remove(&mut self, i: usize, n: u8) -> ItemStack {
        let mut s = self.slots[i].clone();
        let out = s.split(n);
        self.set(i, s);
        out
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
        for (s, k) in self.tack.iter().zip(TACK) {
            if !s.is_empty() {
                eq.insert(k, Tag::Compound(s.to_nbt()));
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
            for (s, k) in self.tack.iter_mut().zip(TACK) {
                if let Some(c) = eq.compound(k) {
                    *s = ItemStack::from_nbt(c);
                }
            }
        }
        self.all_dirty();
    }
}
