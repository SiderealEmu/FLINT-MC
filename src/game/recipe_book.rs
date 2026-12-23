//! The recipe book: which recipes each player knows (vanilla `ServerRecipeBook`), learned
//! through vanilla's recipe advancements and saved as the player's `recipeBook` tag.
//!
//! `assets/recipe_unlocks.txt` (tools/gen_recipe_unlocks.py) lists every recipe advancement:
//! its reward recipes and the criteria, any one of which unlocks them.

use super::inventory::Inventory;
use super::item::ItemStack;
use super::recipe::{Ing, recipes};
use crate::data::items::{self, tags};
use crate::nbt::{Compound, Tag};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

enum Crit {
    /// Every predicate matched by some item in the inventory.
    Inv(Vec<Ing>),
    /// At least this many occupied inventory slots.
    Slots(u8),
    /// Standing in water.
    Water,
    /// Unlocked at once.
    Tick,
}

struct Unlock {
    recipes: Vec<u16>,
    crits: Vec<Crit>,
}

struct Table {
    unlocks: Vec<Unlock>,
    /// Item id -> unlocks with an inventory criterion naming it.
    by_item: HashMap<u16, Vec<u32>>,
    slots: Vec<u32>,
    water: Vec<u32>,
    tick: Vec<u32>,
}

fn pred(p: &str) -> Ing {
    match p.strip_prefix('#') {
        Some(t) => {
            let vanilla = tags().item(t).map(|bits| (0..items::ITEMS.len() as u16).filter(|&i| bits.contains(i)).collect());
            Ing::new(vanilla.unwrap_or_default(), tags().own_items(t).iter().map(|id| id.as_str().into()).collect())
        }
        None => Ing::new(p.split('|').filter_map(items::item_id).collect(), Vec::new()),
    }
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let r = recipes();
        let mut t = Table { unlocks: Vec::new(), by_item: HashMap::new(), slots: Vec::new(), water: Vec::new(), tick: Vec::new() };
        for line in include_str!("../../assets/recipe_unlocks.txt").lines() {
            let mut cols = line.split('\t');
            let Some(rewards) = cols.next() else { continue };
            let recipes: Vec<u16> = rewards.split(' ').filter_map(|k| r.by_key.get(&format!("minecraft:{k}")).copied()).collect();
            if recipes.is_empty() {
                continue;
            }
            let idx = t.unlocks.len() as u32;
            let mut crits = Vec::new();
            for c in cols {
                if let Some(p) = c.strip_prefix("inv:") {
                    let preds: Vec<Ing> = p.split(';').map(pred).collect();
                    for p in &preds {
                        for &i in p.items() {
                            t.by_item.entry(i).or_default().push(idx);
                        }
                    }
                    crits.push(Crit::Inv(preds));
                } else if let Some(n) = c.strip_prefix("slots:") {
                    t.slots.push(idx);
                    crits.push(Crit::Slots(n.parse().unwrap_or(1)));
                } else if c == "water" {
                    t.water.push(idx);
                    crits.push(Crit::Water);
                } else if c == "tick" {
                    t.tick.push(idx);
                    crits.push(Crit::Tick);
                }
            }
            t.unlocks.push(Unlock { recipes, crits });
        }
        for v in t.by_item.values_mut() {
            v.dedup();
        }
        t
    })
}

/// NBT names of the four books' (open, filtering) settings (vanilla `RecipeBookSettings`).
const SETTINGS: [[&str; 2]; 4] = [
    ["isGuiOpen", "isFilteringCraftable"],
    ["isFurnaceGuiOpen", "isFurnaceFilteringCraftable"],
    ["isBlastingFurnaceGuiOpen", "isBlastingFurnaceFilteringCraftable"],
    ["isSmokerGuiOpen", "isSmokerFilteringCraftable"],
];

#[derive(Default)]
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

    fn done(&self, u: &Unlock) -> bool {
        let r = recipes();
        u.recipes.iter().all(|&i| self.known.contains(&i) || r.get(i).kind.is_special())
    }

    fn run(&mut self, cands: &[u32], hit: impl Fn(&Crit) -> bool) -> Vec<u16> {
        let t = table();
        let mut out = Vec::new();
        for &u in cands {
            let un = &t.unlocks[u as usize];
            if !self.done(un) && un.crits.iter().any(&hit) {
                out.extend(self.add(&un.recipes));
            }
        }
        out
    }

    /// Recipes unlocked by the inventory's contents; `changed` are the items that just
    /// entered it (vanilla's `inventory_changed` trigger).
    pub fn check_inventory(&mut self, inv: &Inventory, changed: &[u16]) -> Vec<u16> {
        let t = table();
        let held: Vec<&ItemStack> = inv.slots[..41].iter().filter(|s| !s.is_empty()).collect();
        let occupied = held.len();
        let mut cands: Vec<u32> = changed.iter().filter_map(|id| t.by_item.get(id)).flatten().copied().collect();
        cands.extend(&t.slots);
        cands.sort_unstable();
        cands.dedup();
        let mut new = self.run(&cands, |c| match c {
            Crit::Inv(preds) => preds.iter().all(|p| held.iter().any(|h| p.test(h))),
            Crit::Slots(n) => occupied >= *n as usize,
            _ => false,
        });
        // Plugins' recipes have no advancements: what goes into one teaches it.
        let r = recipes();
        for s in inv.slots[..41].iter().filter(|s| !s.is_empty() && changed.contains(&s.id)) {
            new.extend(self.add(r.taught_by(s)));
        }
        new
    }

    /// Recipes unlocked just by playing (the crafting table's).
    pub fn check_tick(&mut self) -> Vec<u16> {
        self.run(&table().tick, |c| matches!(c, Crit::Tick))
    }

    /// Whether some recipe still waits for the player to stand in water.
    pub fn wants_water(&self) -> bool {
        let t = table();
        t.water.iter().any(|&u| !self.done(&t.unlocks[u as usize]))
    }

    pub fn check_water(&mut self) -> Vec<u16> {
        self.run(&table().water, |c| matches!(c, Crit::Water))
    }

    pub fn to_nbt(&self) -> Compound {
        let r = recipes();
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
                *v = c.get(n).and_then(Tag::as_i64).unwrap_or(0) != 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::ItemStack;

    #[test]
    fn unlocks() {
        let r = recipes();
        let mut book = RecipeBook::default();
        let table_recipe = r.by_key["minecraft:crafting_table"];
        assert_eq!(book.check_tick(), vec![table_recipe]);
        assert!(book.check_tick().is_empty());
        let mut inv = Inventory::default();
        let planks = items::item_id("oak_planks").unwrap();
        inv.slots[3] = ItemStack::new(planks, 4);
        let got = book.check_inventory(&inv, &[planks]);
        assert!(got.contains(&r.by_key["minecraft:stick"]), "{} unlocked", got.len());
        assert!(book.highlight.contains(&r.by_key["minecraft:stick"]));
        assert!(book.wants_water());
        let boats = book.check_water();
        assert!(boats.contains(&r.by_key["minecraft:oak_boat"]));
        let mut again = RecipeBook::default();
        again.load_nbt(Some(&book.to_nbt()));
        assert_eq!(again.known, book.known);
        assert_eq!(again.highlight, book.highlight);
    }
}
