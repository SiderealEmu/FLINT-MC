//! Recipes as clients had them before 1.21.2: whole, each by its name. The book, the ghost in
//! the grid and a click on one name them; the cuts of a stonecutter are counted in the
//! order the client puts them in by itself.

use super::screens::{Items, Shown, Slot};
use super::turn::{NOTHING, Turn};
use super::*;
use crate::game::ItemStack;
use crate::game::recipe::{Recipes, recipes};
use crate::java::packets::sb;
use crate::net::buf::DecodeError;

/// A recipe's name is ours; of one that is shown in more than one way, each way has its own.
const WAY: &str = "/flint_way_";

fn name(all: &Recipes, display: u32) -> Option<String> {
    let recipe = all.displays.get(display as usize)?.recipe;
    let key = &all.get(recipe).key;
    match all.displays_of.get(&recipe)?.iter().position(|&d| d == display)? {
        0 => Some(key.clone()),
        way => Some(format!("{key}{WAY}{way}")),
    }
}

fn display(all: &Recipes, name: &str) -> Option<u32> {
    let (key, way) = name.split_once(WAY).map_or((name, 0), |(k, n)| (k, n.parse().unwrap_or(usize::MAX)));
    all.displays_of.get(&all.by_name(key)?)?.get(way).copied()
}

/// What of a slot's items may lie in it.
fn choices(s: &Slot) -> Vec<ItemStack> {
    match s {
        Slot::Empty | Slot::Fuel => Vec::new(),
        Slot::AnyPotion(s) | Slot::With(s, _) | Slot::Dyed(_, s) | Slot::Trim(s, _, _) | Slot::Remainder(s, _) => choices(s),
        Slot::Item(n) => vec![ItemStack::new(*n as u16, 1)],
        Slot::Stack(s) => vec![(**s).clone()],
        Slot::Of(Items::These(l)) => l.iter().map(|&n| ItemStack::new(n as u16, 1)).collect(),
        Slot::Of(Items::Tag(t)) => {
            let names = crate::game::predicate::tag_members("item", t).unwrap_or_default();
            names.iter().filter_map(|n| crate::data::items::item_id(n)).map(|n| ItemStack::new(n, 1)).collect()
        }
        Slot::All(l) => l.iter().flat_map(choices).collect(),
    }
}

fn ingredient(t: &'static Tables, s: &Slot, b: &mut Vec<u8>) {
    let mut l = choices(s);
    let mut seen = Vec::with_capacity(l.len());
    l.retain(|s| {
        let n = items::shown(t, s.id).0;
        !s.is_empty() && (s.components.is_some() || !seen.contains(&n) && { seen.push(n); true })
    });
    b.var(l.len() as i32);
    l.iter().for_each(|s| items::stack(t, s, b));
}

/// What it makes. (Nothing cannot be written: then there is no such recipe.)
fn result(t: &'static Tables, s: &Slot, b: &mut Vec<u8>) -> DResult<()> {
    let s = choices(s).into_iter().find(|s| !s.is_empty()).ok_or(NOTHING)?;
    items::stack(t, &s, b);
    Ok(())
}

/// One recipe: what kind it is and all of it.
fn recipe(t: &'static Tables, entry: &[u8], notify: bool) -> DResult<(&'static str, Vec<u8>)> {
    let mut r = Reader::new(entry);
    r.var()?;
    let shown = Shown::read(&mut r)?;
    let group = match r.var()? {
        0 => String::new(),
        n => format!("g{n}"),
    };
    let category = crate::game::recipe_net::CATEGORIES.get(r.var()? as usize).copied().unwrap_or("");
    let mut b = Vec::new();
    let kind = match &shown {
        Shown::Shapeless { slots, result: made } => {
            b.str(&group);
            b.var(shelf(category));
            b.var(slots.len() as i32);
            slots.iter().for_each(|s| ingredient(t, s, &mut b));
            result(t, made, &mut b)?;
            "crafting_shapeless"
        }
        Shown::Shaped { w, h, slots, result: made } => {
            let size = |b: &mut Vec<u8>| {
                b.var(*w);
                b.var(*h);
            };
            if t.protocol < V1_20_3 {
                size(&mut b);
            }
            b.str(&group);
            b.var(shelf(category));
            if t.protocol >= V1_20_3 {
                size(&mut b);
            }
            slots.iter().for_each(|s| ingredient(t, s, &mut b));
            result(t, made, &mut b)?;
            b.bool(notify);
            "crafting_shaped"
        }
        Shown::Cooking { from, result: made, time, xp } => {
            b.str(&group);
            b.var(shelf(category));
            ingredient(t, from, &mut b);
            result(t, made, &mut b)?;
            b.f32_be(*xp);
            b.var(*time);
            match category {
                "campfire" => "campfire_cooking",
                c if c.starts_with("blast") => "blasting",
                c if c.starts_with("smoker") => "smoking",
                _ => "smelting",
            }
        }
        Shown::Cut { from, result: made } => {
            b.str(&group);
            ingredient(t, from, &mut b);
            result(t, made, &mut b)?;
            "stonecutting"
        }
        Shown::Smithing { template, base, addition, result: made } => {
            [template, base, addition].into_iter().for_each(|s| ingredient(t, s, &mut b));
            if matches!(made, Slot::Trim(..)) {
                "smithing_trim"
            } else {
                result(t, made, &mut b)?;
                "smithing_transform"
            }
        }
    };
    Ok((kind, b))
}

/// The part of the book a recipe is in, by its number there.
fn shelf(category: &str) -> i32 {
    match category {
        "crafting_building_blocks" | "furnace_food" | "smoker_food" | "campfire" => 0,
        "crafting_redstone" | "furnace_blocks" | "blast_furnace_blocks" => 1,
        "crafting_equipment" | "furnace_misc" | "blast_furnace_misc" => 2,
        _ => 3,
    }
}

/// Everything that can be made.
pub(super) fn all(p: &mut Turn) -> DResult<bool> {
    let all = recipes();
    let at = p.w.len();
    let mut n = 0;
    for (i, d) in all.displays.iter().enumerate() {
        let Some(name) = name(all, i as u32) else { continue };
        let (kind, data) = match recipe(p.t, &d.entry, all.get(d.recipe).show_notification) {
            Ok(r) => r,
            Err(e) if e.0 == NOTHING.0 => continue,
            Err(e) => return Err(e),
        };
        if p.v < V1_20_5 {
            p.w.str(&format!("minecraft:{kind}"));
            p.w.str(&name);
        } else {
            p.w.str(&name);
            p.w.var(serializer(kind));
        }
        p.w.bytes(&data);
        n += 1;
    }
    let mut count = Vec::new();
    count.var(n);
    p.w.splice(at..at, count);
    Ok(true)
}

/// The number of a kind of recipe, the same in 1.20.5 to 1.21.1.
fn serializer(kind: &str) -> i32 {
    match kind {
        "crafting_shaped" => 0,
        "crafting_shapeless" => 1,
        "smelting" => 15,
        "blasting" => 16,
        "smoking" => 17,
        "campfire_cooking" => 18,
        "stonecutting" => 19,
        "smithing_transform" => 20,
        _ => 21,
    }
}

impl Older {
    /// The book: how it stands comes along with every change of what is in it.
    pub(super) fn old_book(&mut self, id: i32, p: &mut Turn) -> DResult<bool> {
        const INIT: i32 = 0;
        const ADD: i32 = 1;
        const REMOVE: i32 = 2;
        let all = recipes();
        let (mut names, mut bright) = (Vec::new(), Vec::new());
        let what = match id {
            cb::RECIPE_BOOK_SETTINGS => {
                self.book = p.r.take(8)?.try_into().unwrap();
                return Ok(false);
            }
            cb::RECIPE_BOOK_REMOVE => {
                for _ in 0..p.r.var()? {
                    names.extend(name(all, p.r.var()? as u32));
                }
                REMOVE
            }
            _ => {
                for _ in 0..p.r.var()? {
                    let display = p.r.var()? as u32;
                    let entry = &all.displays.get(display as usize).ok_or(DecodeError("no such recipe"))?.entry;
                    let mut b = Vec::new();
                    b.var(display as i32);
                    p.r.skip(entry.len() - b.len())?;
                    let flags = p.r.u8()?;
                    let name = name(all, display).ok_or(NOTHING)?;
                    if flags & 2 != 0 {
                        bright.push(name.clone());
                    }
                    names.push(name);
                }
                if p.r.bool()? { INIT } else { ADD }
            }
        };
        let book = self.book;
        let b = self.packet("recipe", |b| {
            b.var(what);
            b.bytes(&book);
            for l in [&names, &bright][..if what == INIT { 2 } else { 1 }].iter() {
                b.var(l.len() as i32);
                l.iter().for_each(|n| b.str(n));
            }
        })?;
        self.more.push(b);
        Ok(false)
    }

    /// The recipe that shows in the grid.
    pub(super) fn old_ghost(&self, p: &mut Turn) -> DResult<bool> {
        p.window()?;
        let shown = p.r.rest();
        let all = recipes();
        let display = all.displays.iter().position(|d| *d.display == *shown).ok_or(NOTHING)?;
        p.w.str(&name(all, display as u32).ok_or(NOTHING)?);
        Ok(true)
    }

    /// A click on a recipe, or one that was looked at.
    pub(super) fn old_recipe_said(&mut self, id: i32, r: &mut Reader) -> DResult<()> {
        let mut b = Vec::new();
        if id == sb::PLACE_RECIPE {
            b.var(r.u8()? as i32);
        }
        // (One that is gone since: nothing to do.)
        let Some(display) = display(recipes(), r.str(32767)?) else { return Ok(()) };
        b.var(display as i32);
        b.bytes(r.rest());
        self.waiting.push_back((id, b));
        Ok(())
    }

    /// What lies in a stonecutter, whose window this may be.
    pub(super) fn in_slot(&mut self, window: i32, slot: i32, s: &ItemStack) {
        if let Some((w, item)) = &mut self.cutter
            && *w == window
            && slot == 0
        {
            *item = s.clone();
        }
    }

    /// The cuts of what lies in the stonecutter of this window, as the client lists them: their
    /// places in our list.
    pub(super) fn cuts(&self, window: i32) -> Option<Vec<i32>> {
        let (w, item) = self.cutter.as_ref()?;
        if self.v >= V1_21_2 || *w != window {
            return None;
        }
        let all = recipes();
        let mut l: Vec<(String, u64, i32)> = Vec::new();
        for (i, recipe) in all.stonecutting(item).into_iter().enumerate() {
            let crate::game::recipe::Kind::Stonecutting { result, .. } = &all.get(recipe).kind else { continue };
            let there = turn::item_there(self.t, crate::data::items::ITEMS[result.id as usize].name);
            let there = there.strip_prefix("minecraft:").unwrap_or(&there);
            let block = crate::data::items::item_id(there).is_some_and(|n| crate::data::items::ITEMS[n as usize].block != crate::data::items::NONE);
            // Those with the same name stay as they came; before 1.20.5 as they lay in a map.
            let place = if self.v < V1_20_5 { java_place(&all.get(recipe).key, all.stonecutter.len()) } else { all.displays_of.get(&recipe)?.first().copied()? as u64 };
            l.push((format!("{}.minecraft.{there}", if block { "block" } else { "item" }), place, i as i32));
        }
        l.sort();
        Some(l.into_iter().map(|c| c.2).collect())
    }
}

/// Where a `ResourceLocation` lies in a `HashMap` of so many.
fn java_place(id: &str, of: usize) -> u64 {
    let hash = |s: &str| s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32));
    let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let h = hash(space).wrapping_mul(31).wrapping_add(hash(path)) as u32;
    let mut size = 16;
    while of * 4 > size * 3 {
        size *= 2;
    }
    ((h ^ h >> 16) as usize & (size - 1)) as u64
}
