//! Items inside items: the components `container`, `bundle_contents` and
//! `charged_projectiles`, as a list and as slots that can be changed (vanilla
//! `ContainerComponent`, its `Mutable` and `ContainerComponentManipulator`).

use super::item::ItemStack;
use super::menu::bundle::{self, Contents, Frac};
use super::{component_format, container};
use crate::nbt::{Compound, Tag};

/// Which of an item's components holds the items.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holds {
    Container,
    Bundle,
    Projectiles,
}

/// `ItemContainerContents.MAX_SIZE`, `ChargedProjectiles.MAX_SIZE`.
const SLOTS: usize = 256;
const PROJECTILES: usize = 1024;

impl ItemStack {
    /// Give it a component (`ItemStack.set`): kept as vanilla writes it, and only where it is
    /// not what the item has anyway.
    pub fn put(&mut self, name: &str, v: Tag) {
        let v = component_format::component(name, &v).val.unwrap_or(v);
        let mut c = Compound::new();
        c.insert(format!("minecraft:{name}"), v);
        self.patched(c);
    }

    /// Take a component away (`ItemStack.remove`), its item's own as well.
    pub fn take_away(&mut self, name: &str) {
        let mut c = Compound::new();
        c.insert(format!("!minecraft:{name}"), Tag::Compound(Compound::new()));
        self.patched(c);
    }

    fn patched(&mut self, c: Compound) {
        // (Nothing cannot have components.)
        if self.id != 0 {
            self.apply_patch(c);
        }
    }
}

impl Holds {
    pub fn named(name: &str) -> Option<Holds> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "container" => Holds::Container,
            "bundle_contents" => Holds::Bundle,
            "charged_projectiles" => Holds::Projectiles,
            _ => return None,
        })
    }

    fn component(self) -> &'static str {
        match self {
            Holds::Container => "container",
            Holds::Bundle => "bundle_contents",
            Holds::Projectiles => "charged_projectiles",
        }
    }

    /// What is in it, an empty stack for a free slot in between; None if the item has no such
    /// component.
    pub fn items(self, s: &ItemStack) -> Option<Vec<ItemStack>> {
        let t = s.whole(self.component())?;
        let l = t.as_list().unwrap_or_default();
        Some(match self {
            Holds::Container => {
                let slots = l.iter().filter_map(|e| e.as_compound()?.int("slot")).max().map_or(0, |last| last as usize + 1);
                container::items_from_component(Some(&t), slots.min(SLOTS))
            }
            _ => l.iter().map(bundle::entry).collect(),
        })
    }

    /// Put these in, in place of what was there (`copyWithContents`).
    pub fn fill(self, s: &mut ItemStack, items: Vec<ItemStack>) {
        match self {
            Holds::Bundle => {
                let mut c = Contents::empty();
                for mut i in items {
                    c.try_insert(&mut i);
                }
                self.write(s, &c.items);
            }
            _ => self.write(s, &items),
        }
    }

    fn write(self, s: &mut ItemStack, items: &[ItemStack]) {
        let list = |l: Vec<Tag>| Tag::List(if l.is_empty() { 0 } else { 10 }, l);
        let t = match self {
            Holds::Container => container::items_to_component(&items[..items.len().min(SLOTS)]).unwrap_or_else(|| list(Vec::new())),
            _ => list(items.iter().filter(|s| !s.is_empty()).take(PROJECTILES).map(|s| Tag::Compound(s.to_template())).collect()),
        };
        s.put(self.component(), t);
    }
}

/// The items in an item as slots that can be changed (`ContainerComponent.asMutable`).
pub struct Slots {
    holds: Holds,
    pub items: Vec<ItemStack>,
    /// Of a bundle: what is in it weighs.
    weight: Frac,
    changed: bool,
}

impl Slots {
    pub fn open(holds: Holds, s: &ItemStack) -> Slots {
        let mut items = holds.items(s).unwrap_or_default();
        let weight = match holds {
            Holds::Bundle => bundle::weight(&items).unwrap_or_else(|| {
                items.clear();
                Frac::ZERO
            }),
            _ => Frac::ZERO,
        };
        Slots { holds, items, weight, changed: false }
    }

    /// `toImmutable`.
    pub fn store(mut self, s: &mut ItemStack) {
        if self.holds == Holds::Bundle && self.changed {
            self.merge();
        }
        self.holds.write(s, &self.items);
    }

    /// Put an item in a slot. A bundle does not take what is too much for it.
    pub fn set(&mut self, i: usize, s: ItemStack) -> bool {
        if self.holds == Holds::Bundle {
            let mut left = Some(self.weight);
            if !self.items[i].is_empty() {
                left = weight_of(&self.items[i]).and_then(|w| self.weight.sub(w));
            }
            let Some(w) = left.and_then(|w| if s.is_empty() { Some(w) } else { with(w, &s) }) else { return false };
            self.weight = w;
            self.changed = true;
        }
        self.items[i] = s;
        true
    }

    /// Whether there can be another slot (`canInsertNewSlots`).
    pub fn can_grow(&self) -> bool {
        match self.holds {
            Holds::Container => self.items.len() < SLOTS,
            Holds::Bundle => self.weight.less_than_one(),
            Holds::Projectiles => self.items.len() < PROJECTILES,
        }
    }

    /// Whether a new slot is made for an item only, never for nothing.
    pub fn wants_items(&self) -> bool {
        self.holds != Holds::Container
    }

    /// Another slot with this in it (`addSlotWithItem`).
    pub fn add(&mut self, s: ItemStack) -> bool {
        if self.holds == Holds::Bundle {
            let Some(w) = with(self.weight, &s) else { return false };
            self.weight = w;
            self.changed = true;
        }
        self.items.push(s);
        true
    }

    /// `BundleContents.Mutable.mergeIdenticalStacks`: into the last of a kind.
    fn merge(&mut self) {
        let mut i = 0;
        while i < self.items.len() {
            let s = &self.items[i];
            if s.is_empty() {
                self.items.remove(i);
                continue;
            }
            match (i + 1..self.items.len()).find(|&j| bundle::stackable(s) && self.items[j].stacks_with(s)) {
                Some(j) => {
                    let all = s.with_count(s.count + self.items[j].count);
                    self.items[j] = all;
                    self.items.remove(i);
                }
                None => i += 1,
            }
        }
    }
}

fn weight_of(s: &ItemStack) -> Option<Frac> {
    bundle::item_weight(s)?.times(s.count as i64)
}

/// `getWeightWithAddedItems`: None if it does not fit.
fn with(w: Frac, s: &ItemStack) -> Option<Frac> {
    if !bundle::fits(s) {
        return None;
    }
    w.add(weight_of(s)?).filter(|w| w.at_most_one())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), n)
    }

    #[test]
    fn filled_and_emptied() {
        let mut chest = stack("chest", 1);
        assert_eq!(Holds::Container.items(&chest), Some(Vec::new()));
        Holds::Container.fill(&mut chest, vec![stack("dirt", 3), ItemStack::EMPTY, stack("stone", 1), ItemStack::EMPTY]);
        assert_eq!(Holds::Container.items(&chest).unwrap(), [stack("dirt", 3), ItemStack::EMPTY, stack("stone", 1)]);
        Holds::Container.fill(&mut chest, Vec::new());
        // As a chest comes.
        assert_eq!(chest, stack("chest", 1));

        let mut dirt = stack("dirt", 1);
        assert_eq!(Holds::Container.items(&dirt), None);
        Holds::Container.fill(&mut dirt, Vec::new());
        assert_eq!(Holds::Container.items(&dirt), Some(Vec::new()));

        // The last goes in first, one kind on one stack, and no more than fits.
        let mut b = stack("bundle", 1);
        Holds::Bundle.fill(&mut b, vec![stack("dirt", 30), stack("stone", 20), stack("dirt", 10), stack("sand", 64)]);
        assert_eq!(Holds::Bundle.items(&b).unwrap(), [stack("sand", 4), stack("dirt", 40), stack("stone", 20)]);
    }

    #[test]
    fn slots_of_a_bundle() {
        let mut b = stack("bundle", 1);
        Holds::Bundle.fill(&mut b, vec![stack("dirt", 30), stack("stone", 20)]);
        let mut s = Slots::open(Holds::Bundle, &b);
        // Stone for the dirt: 40 of it are on one stack afterwards.
        assert!(!s.set(1, stack("stone", 45)));
        assert!(s.set(1, stack("stone", 20)));
        assert!(s.add(stack("sand", 1)));
        assert!(!s.add(stack("iron_sword", 1)));
        s.store(&mut b);
        assert_eq!(Holds::Bundle.items(&b).unwrap()[0], stack("stone", 40));
    }
}
