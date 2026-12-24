//! The recipe book: which recipes each player knows (vanilla `ServerRecipeBook`), saved as the
//! player's `recipeBook` tag. They are learned as rewards of vanilla's recipe advancements
//! (sim/commands/advcmd.rs), so what a player already has the advancement for, or what a data pack
//! took out, is not learned again.

use super::inventory::Inventory;
use super::recipe::{Recipes, recipes};
use crate::nbt::{Compound, Tag};
use std::collections::HashSet;

/// NBT names of the four books' (open, filtering) settings (vanilla `RecipeBookSettings`).
const SETTINGS: [[&str; 2]; 4] = [
    ["isGuiOpen", "isFilteringCraftable"],
    ["isFurnaceGuiOpen", "isFurnaceFilteringCraftable"],
    ["isBlastingFurnaceGuiOpen", "isBlastingFurnaceFilteringCraftable"],
    ["isSmokerGuiOpen", "isSmokerFilteringCraftable"],
];

#[derive(Clone, Default)]
pub struct RecipeBook {
    pub known: HashSet<u16>,
    /// Learned but not yet looked at (shown highlighted).
    pub highlight: HashSet<u16>,
    /// (open, filtering) for the crafting, furnace, blast furnace and smoker books.
    pub settings: [[bool; 2]; 4],
}

impl RecipeBook {
    /// Learn recipes (vanilla `addRecipes`; special recipes are never learned). Returns the
    /// new ones, which start highlighted.
    pub fn add(&mut self, list: &[u16]) -> Vec<u16> {
        let r = recipes();
        let mut new = Vec::new();
        for &i in list {
            if !r.get(i).kind.is_special() && self.known.insert(i) {
                self.highlight.insert(i);
                new.push(i);
            }
        }
        new
    }

    /// Forget recipes (vanilla `removeRecipes`). Returns the ones that were known.
    pub fn remove(&mut self, list: &[u16]) -> Vec<u16> {
        let mut gone = Vec::new();
        for &i in list {
            if self.known.remove(&i) {
                self.highlight.remove(&i);
                gone.push(i);
            }
        }
        gone
    }

    /// Plugins' recipes have no advancements: what goes into one teaches it. `changed` are the items
    /// that just came into the inventory.
    pub fn taught(&mut self, inv: &Inventory, changed: &[u16]) -> Vec<u16> {
        let r = recipes();
        let mut new = Vec::new();
        for s in inv.slots[..41].iter().filter(|s| !s.is_empty() && changed.contains(&s.id)) {
            new.extend(self.add(r.taught_by(s)));
        }
        new
    }

    pub fn to_nbt(&self) -> Compound {
        self.written(recipes())
    }

    /// The same where `r` were the recipes there are.
    pub fn written(&self, r: &Recipes) -> Compound {
        let keys = |set: &HashSet<u16>| {
            let mut v: Vec<u16> = set.iter().copied().collect();
            v.sort_unstable();
            Tag::List(8, v.into_iter().map(|i| Tag::String(r.get(i).key.clone())).collect())
        };
        let mut c = Compound::new();
        c.insert("recipes", keys(&self.known));
        c.insert("toBeDisplayed", keys(&self.highlight));
        for (names, vals) in SETTINGS.iter().zip(self.settings) {
            // (Only what is on is saved.)
            for (n, _) in names.iter().zip(vals).filter(|(_, on)| *on) {
                c.insert(*n, Tag::Byte(1));
            }
        }
        c
    }

    pub fn load_nbt(&mut self, c: Option<&Compound>) {
        let Some(c) = c else { return };
        let r = recipes();
        let ids = |name: &str| -> Vec<u16> {
            c.list(name).unwrap_or(&[]).iter().filter_map(|t| t.as_str()).filter_map(|k| r.by_key.get(k).copied()).collect()
        };
        self.known = ids("recipes").into_iter().collect();
        self.highlight = ids("toBeDisplayed").into_iter().filter(|i| self.known.contains(i)).collect();
        for (names, vals) in SETTINGS.iter().zip(self.settings.iter_mut()) {
            for (n, v) in names.iter().zip(vals.iter_mut()) {
                *v = c.flag(n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_known_is_saved() {
        let r = recipes();
        let mut book = RecipeBook::default();
        let (sticks, boat) = (r.by_key["minecraft:stick"], r.by_key["minecraft:oak_boat"]);
        assert_eq!(book.add(&[sticks, boat]), [sticks, boat]);
        assert!(book.add(&[sticks]).is_empty(), "known already");
        book.highlight.remove(&boat);
        let mut again = RecipeBook::default();
        again.load_nbt(Some(&book.to_nbt()));
        assert_eq!(again.known, book.known);
        assert_eq!(again.highlight, book.highlight);
        assert_eq!(again.remove(&[boat, boat]), [boat]);
    }
}
