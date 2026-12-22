//! Bundles (vanilla `BundleItem`, `BundleContents` and its `Mutable`): an item that holds
//! other items up to the weight of one full stack. An item weighs one over its stack size,
//! a bundle inside a bundle its own contents plus a sixteenth, a beehive with bees a whole
//! bundle. The newest stack is first in the list; taking one out takes the selected stack,
//! or the first.
//!
//! The contents live in the `bundle_contents` component as a list of item compounds. The
//! stack a player selected by scrolling over the tooltip is not part of the component
//! (vanilla keeps it on the stack object, unsaved and unsent): the open screen remembers it
//! as (slot, index) in `Menu::bundle_sel`.

use super::{Drops, Fx, Rule, View};
use crate::game::inventory::ReqSlot;
use crate::game::item::ItemStack;
use crate::nbt::{Compound, Tag};

/// What a bundle click sounded like (`Fx::Bundle`).
pub const INSERT: u8 = 0;
pub const INSERT_FAIL: u8 = 1;
pub const REMOVE_ONE: u8 = 2;

/// Whether an item is one of the bundles (plain or dyed).
pub fn is_bundle_item(name: &str) -> bool {
    name == "bundle" || name.ends_with("_bundle")
}

/// The stack's `bundle_contents`, its item's default (an empty list) included.
fn component(s: &ItemStack) -> Option<&[Tag]> {
    if s.is_empty() {
        return None;
    }
    match s.component("bundle_contents") {
        Some(Tag::List(_, l)) => Some(l),
        Some(_) => Some(&[]),
        None if is_bundle_item(s.info().name) && !s.components.as_ref().is_some_and(|c| c.get("!minecraft:bundle_contents").is_some()) => Some(&[]),
        None => None,
    }
}

/// A bundle that behaves as one: a bundle item that still has its contents component.
pub fn is_bundle(s: &ItemStack) -> bool {
    !s.is_empty() && is_bundle_item(s.info().name) && component(s).is_some()
}

/// One entry of the component: an item compound, or just an item's name.
pub fn entry(t: &Tag) -> ItemStack {
    match t {
        Tag::Compound(c) => ItemStack::from_nbt(c),
        Tag::String(id) => {
            let mut c = Compound::new();
            c.insert("id", Tag::String(id.clone()));
            ItemStack::from_nbt(&c)
        }
        _ => ItemStack::EMPTY,
    }
}

/// The stacks inside (newest first); empty for anything that is not holding any.
pub fn items(s: &ItemStack) -> Vec<ItemStack> {
    component(s).map(|l| l.iter().map(entry).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

/// An item as vanilla's template codec saves it: no count when it is one.
fn template(s: &ItemStack) -> Tag {
    Tag::Compound(s.to_template())
}

/// Write the stacks into the component. An empty list is a bundle item's default, which
/// vanilla keeps out of the stack's own components (so emptied bundles are all alike).
pub fn set_items(s: &mut ItemStack, items: &[ItemStack]) {
    if items.is_empty() && is_bundle_item(s.info().name) {
        s.remove_component("bundle_contents");
        if let Some(c) = &mut s.components {
            c.remove("!minecraft:bundle_contents");
            if c.0.is_empty() {
                s.components = None;
            }
        }
    } else {
        s.set_component("bundle_contents", Tag::List(if items.is_empty() { 0 } else { 10 }, items.iter().map(template).collect()));
    }
}

/// A weight as an exact fraction (vanilla uses Apache's `Fraction`). `None` from an
/// operation means the numbers ran out of range, vanilla's "excessive bundle weight".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frac(i64, i64);

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Frac {
    pub const ZERO: Frac = Frac(0, 1);
    pub const ONE: Frac = Frac(1, 1);

    fn new(n: i64, d: i64) -> Frac {
        let g = gcd(n, d);
        Frac(n / g, d / g)
    }

    pub fn add(self, o: Frac) -> Option<Frac> {
        Some(Frac::new(self.0.checked_mul(o.1)?.checked_add(o.0.checked_mul(self.1)?)?, self.1.checked_mul(o.1)?))
    }

    pub fn sub(self, o: Frac) -> Option<Frac> {
        self.add(Frac(-o.0, o.1))
    }

    pub fn times(self, n: i64) -> Option<Frac> {
        Some(Frac::new(self.0.checked_mul(n)?, self.1))
    }

    /// (Below the line is always more than nothing.)
    pub fn less_than_one(self) -> bool {
        self.0 < self.1
    }

    pub fn at_most_one(self) -> bool {
        self.0 <= self.1
    }

    /// How many whole times `o` goes into this.
    fn div_floor(self, o: Frac) -> Option<i64> {
        if o.0 <= 0 {
            return None;
        }
        Some(self.0.checked_mul(o.1)? / self.1.checked_mul(o.0)?)
    }

    #[cfg(test)]
    pub fn as_f32(self) -> f32 {
        self.0 as f32 / self.1 as f32
    }
}

/// `BundleContents.getWeight`: what one item of this stack weighs.
pub fn item_weight(s: &ItemStack) -> Option<Frac> {
    if let Some(inner) = component(s) {
        let inner: Vec<ItemStack> = inner.iter().map(entry).filter(|s| !s.is_empty()).collect();
        return weight(&inner)?.add(Frac(1, 16));
    }
    if matches!(s.component("bees"), Some(Tag::List(_, l)) if !l.is_empty()) {
        return Some(Frac::ONE);
    }
    Some(Frac(1, s.max_stack().max(1) as i64))
}

/// `computeContentWeight`: the weight of these stacks together.
pub fn weight(items: &[ItemStack]) -> Option<Frac> {
    let mut w = Frac::ZERO;
    for s in items {
        w = w.add(item_weight(s)?.times(s.count as i64)?)?;
    }
    Some(w)
}

/// How full a bundle is, 0 to 1 (`getFullnessDisplay`; an unreadable weight counts as full).
#[cfg(test)]
pub fn fullness(s: &ItemStack) -> f32 {
    weight(&items(s)).unwrap_or(Frac::ONE).as_f32()
}

/// `canItemBeInBundle`: anything but shulker boxes.
pub fn fits(s: &ItemStack) -> bool {
    !s.is_empty() && super::fits_in_shulker(s)
}

/// `ItemStack.isStackable`.
pub fn stackable(s: &ItemStack) -> bool {
    s.max_stack() > 1 && (!s.is_damageable() || s.damage() == 0)
}

/// A bundle's contents while they are being changed (`BundleContents.Mutable`).
pub struct Contents {
    pub items: Vec<ItemStack>,
    weight: Frac,
    /// The stack picked by scrolling, if any.
    pub selected: Option<usize>,
}

impl Contents {
    /// What a new bundle holds.
    pub fn empty() -> Contents {
        Contents { items: Vec::new(), weight: Frac::ZERO, selected: None }
    }

    /// Open a stack's contents; `None` when it has no such component. Contents whose weight
    /// cannot be worked out open empty, as in vanilla.
    pub fn open(s: &ItemStack, selected: Option<usize>) -> Option<Contents> {
        component(s)?;
        let items = items(s);
        Some(match weight(&items) {
            Some(weight) => Contents { items, weight, selected },
            None => Contents::empty(),
        })
    }

    /// Write the contents back into the stack.
    pub fn store(&self, s: &mut ItemStack) {
        set_items(s, &self.items);
    }

    /// `getMaxAmountToAdd`: how many items of this weight still fit.
    pub fn room_for(&self, item: Frac) -> u8 {
        Frac::ONE.sub(self.weight).and_then(|left| left.div_floor(item)).unwrap_or(0).clamp(0, 99) as u8
    }

    /// `tryInsert`: put as much of the stack in as fits, on top of a stack of its kind if
    /// there is one, which then comes to the front. Returns how many went in.
    pub fn try_insert(&mut self, s: &mut ItemStack) -> u8 {
        if !fits(s) {
            return 0;
        }
        let Some(w) = item_weight(s) else { return 0 };
        let n = s.count.min(self.room_for(w));
        if n == 0 {
            return 0;
        }
        let Some(total) = w.times(n as i64).and_then(|x| self.weight.add(x)) else { return 0 };
        self.weight = total;
        match self.items.iter().position(|i| stackable(s) && i.stacks_with(s)) {
            Some(at) => {
                let old = self.items.remove(at);
                let merged = old.with_count(old.count + n);
                s.shrink(n);
                self.items.insert(0, merged);
            }
            None => self.items.insert(0, s.split(n)),
        }
        n
    }

    /// `toggleSelectedItem`: select a stack; the same one again, or one that is not there,
    /// clears the selection.
    pub fn toggle(&mut self, index: i32) {
        let index = usize::try_from(index).ok().filter(|&i| i < self.items.len());
        self.selected = if index != self.selected { index } else { None };
    }

    /// `removeOne`: the selected stack, or the first, comes out.
    pub fn remove_one(&mut self) -> Option<ItemStack> {
        if self.items.is_empty() {
            return None;
        }
        let at = self.selected.filter(|&i| i < self.items.len()).unwrap_or(0);
        let s = self.items.remove(at);
        self.weight = weight(&self.items).unwrap_or(Frac::ZERO);
        self.selected = None;
        Some(s)
    }

}

impl View<'_> {
    /// A Bedrock item stack request puts `count` items from a slot into the bundle in
    /// another slot (`tryInsert`). Bedrock's client works out how many fit and asks for
    /// exactly that, so a count that does not fit is refused, as Mojang's Bedrock server does.
    pub(super) fn bundle_put(&mut self, count: u8, from: ReqSlot, bundle: ReqSlot, created: &mut ItemStack) -> Result<(), &'static str> {
        let mut src = self.req_get(from, created);
        let mut holder = self.req_get(bundle, created);
        if count == 0 || src.count < count || from == bundle {
            return Err("bad bundle count");
        }
        if !is_bundle(&holder) {
            return Err("no bundle in that slot");
        }
        if let Some(i) = self.req_index(from).filter(|_| from != ReqSlot::Created && from != ReqSlot::Cursor) {
            if !self.may_pickup(i) || (self.rule(i) == Rule::Take && count != src.count) {
                return Err("slot does not give that item");
            }
        }
        // `Slot.allowModification` of the bundle's own slot.
        if let Some(i) = self.req_index(bundle) {
            if !(self.may_pickup(i) && self.may_place(i, &holder)) {
                return Err("the bundle's slot is locked");
            }
        }
        let mut c = Contents::open(&holder, None).ok_or("no bundle in that slot")?;
        let mut part = src.with_count(count);
        if c.try_insert(&mut part) != count {
            return Err("that does not fit in the bundle");
        }
        src.shrink(count);
        c.store(&mut holder);
        self.req_set(from, src, created);
        self.req_set(bundle, holder, created);
        self.fx.push(Fx::Bundle(INSERT));
        Ok(())
    }

    /// A Bedrock item stack request takes `count` items of one stack out of the bundle in
    /// a slot. `slot` counts the stacks from the oldest (Bedrock's order, the reverse of
    /// the component's). Mojang's Bedrock server lets part of a stack leave, so this does too.
    pub(super) fn bundle_take(&mut self, count: u8, bundle: ReqSlot, slot: u8, to: ReqSlot, created: &mut ItemStack) -> Result<(), &'static str> {
        let mut holder = self.req_get(bundle, created);
        if !is_bundle(&holder) || to == bundle {
            return Err("no bundle in that slot");
        }
        if let Some(i) = self.req_index(bundle) {
            if !(self.may_pickup(i) && self.may_place(i, &holder)) {
                return Err("the bundle's slot is locked");
            }
        }
        let mut c = Contents::open(&holder, None).ok_or("no bundle in that slot")?;
        let at = c.items.len().checked_sub(1 + slot as usize).ok_or("no such stack in the bundle")?;
        if count == 0 || c.items[at].count < count {
            return Err("bad bundle count");
        }
        let out = c.items[at].with_count(count);
        if !self.req_accepts(to, &out) {
            return Err("slot does not take that item");
        }
        let mut dst = self.req_get(to, created);
        if dst.is_empty() {
            if count > self.req_max(to, &out) {
                return Err("stack too large");
            }
            dst = out;
        } else if dst.stacks_with(&out) && dst.count as u32 + count as u32 <= self.req_max(to, &out) as u32 {
            dst.count += count;
        } else {
            return Err("stacks do not merge");
        }
        c.items[at].shrink(count);
        if c.items[at].is_empty() {
            c.items.remove(at);
        }
        c.store(&mut holder);
        self.req_set(bundle, holder, created);
        self.req_set(to, dst, created);
        self.fx.push(Fx::Bundle(REMOVE_ONE));
        Ok(())
    }

    /// The stack selected in the bundle in screen slot `i`, if that is where the selection is.
    fn bundle_selected(&self, i: usize) -> Option<usize> {
        self.menu.bundle_sel.filter(|s| s.0 as usize == i).map(|s| s.1 as usize)
    }

    /// Java `bundle_item_selected` (`AbstractContainerMenu.setSelectedBundleItemIndex`): the
    /// player scrolled to a stack inside the bundle in a screen slot.
    pub fn bundle_select(&mut self, slot: i32, index: i32) {
        let Some(i) = usize::try_from(slot).ok().filter(|&i| i < self.menu.slots.len()) else { return };
        let Some(mut c) = Contents::open(&self.get(i), self.bundle_selected(i)) else { return };
        c.toggle(index);
        self.menu.bundle_sel = c.selected.map(|s| (i as u16, s as u16));
    }

    /// `AbstractContainerMenu.tryItemClickBehaviourOverride` for a left (0) or right (1)
    /// click on slot `i`: a bundle on the cursor acts on the slot, a bundle in the slot on
    /// the cursor. True when the click was a bundle's and nothing else may happen.
    pub(super) fn bundle_click(&mut self, i: usize, button: u8, drops: &mut Drops) -> bool {
        let selected = self.bundle_selected(i);
        if self.menu.bundle_sel.is_some_and(|s| s.0 as usize != i) {
            // The client drops its selection when the pointer leaves the bundle.
            self.menu.bundle_sel = None;
        }
        let (clicked, carried) = (self.get(i), self.carried());
        if is_bundle(&carried) && self.bundle_onto_slot(i, button, &clicked, carried.clone(), drops) {
            return true;
        }
        if is_bundle(&clicked) {
            return self.bundle_in_slot(i, button, clicked, carried, selected);
        }
        false
    }

    /// `BundleItem.overrideStackedOnOther`: the bundle on the cursor takes what is in the
    /// slot (left click on a filled slot) or puts its first stack down (right click on an
    /// empty one).
    fn bundle_onto_slot(&mut self, i: usize, button: u8, clicked: &ItemStack, mut bundle: ItemStack, drops: &mut Drops) -> bool {
        let Some(mut c) = Contents::open(&bundle, None) else { return false };
        if button == 0 && !clicked.is_empty() {
            // `tryTransfer`: only as much as fits leaves the slot.
            let mut n = 0;
            if let (Some(w), true) = (item_weight(clicked), fits(clicked)) {
                let mut taken = self.safe_take(i, clicked.count, c.room_for(w), drops);
                n = c.try_insert(&mut taken);
            }
            self.fx.push(Fx::Bundle(if n > 0 { INSERT } else { INSERT_FAIL }));
        } else if button == 1 && clicked.is_empty() {
            if let Some(stack) = c.remove_one() {
                let n = stack.count;
                let mut rest = self.safe_insert(i, stack, n);
                if rest.is_empty() {
                    self.fx.push(Fx::Bundle(REMOVE_ONE));
                } else {
                    c.try_insert(&mut rest);
                }
            }
        } else {
            return false;
        }
        c.store(&mut bundle);
        self.set_carried(bundle);
        true
    }

    /// `BundleItem.overrideOtherStackedOnMe`: the bundle in the slot takes what is on the
    /// cursor (left click) or gives its selected stack to an empty cursor (right click).
    fn bundle_in_slot(&mut self, i: usize, button: u8, mut bundle: ItemStack, mut carried: ItemStack, selected: Option<usize>) -> bool {
        if button == 0 && carried.is_empty() {
            self.menu.bundle_sel = None;
            return false;
        }
        let Some(mut c) = Contents::open(&bundle, selected) else { return false };
        // `Slot.allowModification`.
        let allowed = self.may_pickup(i) && self.may_place(i, &bundle);
        if button == 0 {
            let n = if allowed { c.try_insert(&mut carried) } else { 0 };
            self.fx.push(Fx::Bundle(if n > 0 { INSERT } else { INSERT_FAIL }));
            if n > 0 {
                self.set_carried(carried);
            }
        } else if button == 1 && carried.is_empty() {
            if allowed {
                if let Some(removed) = c.remove_one() {
                    self.fx.push(Fx::Bundle(REMOVE_ONE));
                    self.set_carried(removed);
                }
            }
        } else {
            self.menu.bundle_sel = None;
            return false;
        }
        self.menu.bundle_sel = c.selected.map(|s| (i as u16, s as u16));
        c.store(&mut bundle);
        self.set(i, bundle);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), n)
    }

    fn names(c: &Contents) -> Vec<(&'static str, u8)> {
        c.items.iter().map(|s| (s.info().name, s.count)).collect()
    }

    #[test]
    fn weights_follow_stack_sizes() {
        assert_eq!(item_weight(&stack("stone", 1)), Some(Frac(1, 64)));
        assert_eq!(item_weight(&stack("ender_pearl", 1)), Some(Frac(1, 16)));
        assert_eq!(item_weight(&stack("diamond_sword", 1)), Some(Frac(1, 1)));
        // An empty bundle inside a bundle weighs a sixteenth, a filled one its contents more.
        let mut inner = stack("bundle", 1);
        assert_eq!(item_weight(&inner), Some(Frac(1, 16)));
        set_items(&mut inner, &[stack("stone", 32)]);
        assert_eq!(item_weight(&inner), Some(Frac(9, 16)));
        assert_eq!(weight(&[stack("stick", 32), stack("ender_pearl", 8)]), Some(Frac::ONE));
        assert_eq!(fullness(&inner), 0.5);
    }

    #[test]
    fn items_go_in_until_the_bundle_is_full() {
        let bundle = stack("bundle", 1);
        let mut c = Contents::open(&bundle, None).unwrap();
        let mut sticks = stack("stick", 40);
        assert_eq!(c.try_insert(&mut sticks), 40);
        assert!(sticks.is_empty());
        let mut pearls = stack("ender_pearl", 16);
        assert_eq!(c.try_insert(&mut pearls), 6, "24 sixty-fourths are left: six pearls");
        assert_eq!(pearls.count, 10);
        assert_eq!(c.weight, Frac::ONE, "the bundle is full");
        assert_eq!(names(&c), [("ender_pearl", 6), ("stick", 40)], "the newest stack is first");
        assert_eq!(c.try_insert(&mut stack("stone", 1)), 0);
        // More of a kind that is inside joins its stack, which moves to the front.
        let mut c = Contents::open(&bundle, None).unwrap();
        c.try_insert(&mut stack("stick", 10));
        c.try_insert(&mut stack("stone", 5));
        c.try_insert(&mut stack("stick", 3));
        assert_eq!(names(&c), [("stick", 13), ("stone", 5)]);
        // Shulker boxes never fit, a sword only into an empty bundle.
        assert_eq!(c.try_insert(&mut stack("shulker_box", 1)), 0);
        assert_eq!(c.try_insert(&mut stack("diamond_sword", 1)), 0);
        let mut c = Contents::open(&bundle, None).unwrap();
        assert_eq!(c.try_insert(&mut stack("diamond_sword", 1)), 1);
    }

    #[test]
    fn the_selected_stack_comes_out_first() {
        let mut bundle = stack("bundle", 1);
        set_items(&mut bundle, &[stack("stone", 3), stack("dirt", 2), stack("stick", 1)]);
        let mut c = Contents::open(&bundle, None).unwrap();
        c.toggle(1);
        assert_eq!(c.selected, Some(1));
        c.toggle(1);
        assert_eq!(c.selected, None, "the same stack again clears the selection");
        c.toggle(7);
        assert_eq!(c.selected, None);
        c.toggle(2);
        assert_eq!(c.remove_one().map(|s| s.info().name), Some("stick"));
        assert_eq!(c.selected, None);
        assert_eq!(c.remove_one().map(|s| s.info().name), Some("stone"));
        assert_eq!(c.remove_one().map(|s| s.info().name), Some("dirt"));
        assert!(c.remove_one().is_none());
        c.store(&mut bundle);
        assert_eq!(bundle, stack("bundle", 1), "an emptied bundle is a fresh bundle again");
    }

    #[test]
    fn contents_are_saved_as_item_templates() {
        let mut bundle = stack("red_bundle", 1);
        set_items(&mut bundle, &[stack("stone", 1), stack("dirt", 2)]);
        assert_eq!(crate::command::snbt::to_snbt(bundle.component("bundle_contents").unwrap()), r#"[{id:"minecraft:stone"},{count:2,id:"minecraft:dirt"}]"#);
        assert_eq!(items(&bundle), [stack("stone", 1), stack("dirt", 2)]);
        // A stick that was given the component holds items but is no bundle.
        let mut stick = stack("stick", 1);
        stick.set_component("bundle_contents", Tag::List(8, vec![Tag::String("minecraft:stone".into())]));
        assert!(!is_bundle(&stick));
        assert_eq!(items(&stick), [stack("stone", 1)]);
        assert_eq!(item_weight(&stick), Some(Frac(5, 64)));
    }
}
