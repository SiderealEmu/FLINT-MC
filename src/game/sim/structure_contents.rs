//! The blocks of a moving structure and what they hold, for plugins (API 0.50): chests and
//! other blocks with items are filled and emptied on the way, by the rules hoppers follow in
//! the world, and blocks are changed, added and taken away.

use super::hopper::{Face, Inv, most, reachable, reachable_block, takes};
use super::plugins::{api_stack, hopper_side, item_name, keep_in, named_state, parse_snbt, slot_stack, snbt, state_string};
use super::*;
use crate::data::{behavior, block_entities};
use crate::game::container::{keeps_block_entity, settle_items};
use crate::game::kind::{set_bool, set_str};
use crate::game::mob::decor::moving::{self, MAX_PARTS, Moving, Part};
use crate::nbt::Compound;
use crate::plugin as pl;

/// How far a block of a structure may be from the one it turns round.
pub(super) const FAR: u32 = 512;

fn place(p: pl::StructurePos) -> [i32; 3] {
    [p.x, p.y, p.z]
}

fn none_there([x, y, z]: [i32; 3]) -> String {
    format!("the structure has no block at {x} {y} {z}")
}

/// The type of the block entity a block has, if it has one.
fn kind_of(state: u16) -> Option<&'static str> {
    block_entities::of_block(registry().block_of(state).name)
}

/// What a block looks like with these things in it: a bookshelf shows its books.
fn dressed(state: u16, c: &BlockInv) -> u16 {
    let full = |i: usize| c.items.get(i).is_some_and(|s| !s.is_empty());
    match c.ty {
        "chiseled_bookshelf" => super::bookshelf::SLOTS.iter().enumerate().fold(state, |s, (i, k)| set_bool(s, k, full(i))),
        "jukebox" => set_str(state, "has_record", if full(0) { "true" } else { "false" }),
        _ => state,
    }
}

/// Put items where they go, as a hopper does: `stack` is left with what did not fit.
fn stow(c: &mut BlockInv, stack: &mut ItemStack, face: Option<Face>) {
    for slot in slots(c, face) {
        if stack.is_empty() {
            break;
        }
        let there = &c.items[slot];
        if !takes(c, slot, stack) || !(there.is_empty() || there.stacks_with(stack)) {
            continue;
        }
        let n = stack.count.min(most(c.ty, stack).saturating_sub(there.count));
        if n > 0 {
            put(c, slot, stack.with_count(c.items[slot].count + n));
            stack.shrink(n);
        }
    }
}

/// Take up to `count` of one item out, as a hopper does.
fn draw(c: &mut BlockInv, count: u8, face: Option<Face>, wanted: impl Fn(&ItemStack) -> bool) -> ItemStack {
    let inv = Inv::one([0; 3], c.ty);
    let mut out = ItemStack::EMPTY;
    for slot in slots(c, face) {
        let s = c.items[slot].clone();
        if s.is_empty() || !wanted(&s) || face.is_some_and(|f| !Sim::inv_gives(&inv, slot, &s, f)) || !(out.is_empty() || out.stacks_with(&s)) {
            continue;
        }
        let n = count.min(s.max_stack()).saturating_sub(out.count).min(s.count);
        if n == 0 {
            break;
        }
        put(c, slot, s.with_count(s.count - n));
        out = s.with_count(out.count + n);
    }
    out
}

fn slots(c: &BlockInv, face: Option<Face>) -> Vec<usize> {
    match face {
        Some(f) => Inv::one([0; 3], c.ty).slots(f).iter().copied().filter(|&i| i < c.items.len()).collect(),
        None => (0..c.items.len()).collect(),
    }
}

/// What a block of a structure holds while something in the world is at it: a hopper, a dropper,
/// a machine. (Read once, and written back with every change.)
pub(super) struct Loan {
    part: (i32, [i32; 3]),
    c: BlockInv,
}

fn put(c: &mut BlockInv, slot: usize, new: ItemStack) {
    if let Some(m) = &mut c.machine {
        m.slot_set(slot, &c.items[slot], &new);
    }
    c.items[slot] = if new.count == 0 { ItemStack::EMPTY } else { new };
}

/// Write back what a block holds.
fn store(s: &mut Moving, at: [i32; 3], c: &BlockInv) {
    let Some(p) = s.part_mut(at) else { return };
    let data = c.to_nbt();
    p.data = (!data.0.is_empty()).then(|| Box::new(data));
    let looks = dressed(p.state, c);
    if looks != p.state {
        s.set_part(at, looks);
    }
}

impl Sim {
    /// A structure, its level entered.
    pub(super) fn find_structure(&mut self, id: i32) -> Result<&mut Moving, String> {
        self.plug_find(id);
        let m = self.structure_mut(id)?;
        moving::of_mut(m).ok_or_else(|| "not a structure".into())
    }

    fn structure_part(&mut self, pos: pl::StructurePos) -> Result<&mut Part, String> {
        self.find_structure(pos.structure)?.part_mut(place(pos)).ok_or_else(|| none_there(place(pos)))
    }

    /// What a block of a structure holds, to look at or to change with `store_part`. A chest
    /// nobody opened since it was generated gets its loot now.
    fn part_items(&mut self, pos: pl::StructurePos) -> Result<BlockInv, String> {
        let p = self.structure_part(pos)?;
        let ty = kind_of(p.state).filter(|t| reachable(t)).ok_or("that block holds no items")?;
        let mut c = BlockInv::load(p.data.as_deref().cloned(), ty);
        if self.fill_part(pos, &mut c) {
            self.store_part(pos, &c);
        }
        Ok(c)
    }

    /// The loot of a chest nobody opened yet; whether it was one.
    fn fill_part(&mut self, pos: pl::StructurePos, c: &mut BlockInv) -> bool {
        let Some(table) = c.rest.str("LootTable").map(str::to_string) else { return false };
        let seed = c.rest.long("LootTableSeed").unwrap_or(0);
        c.rest.remove("LootTable");
        c.rest.remove("LootTableSeed");
        let Some(m) = self.mobs.list.get(&pos.structure) else { return false };
        let here = moving::of(m).map_or(m.pos, |s| s.out(m.pos, place(pos).map(|v| v as f64)));
        self.fill_loot(&mut c.items, &table, seed, here, None);
        true
    }

    fn store_part(&mut self, pos: pl::StructurePos, c: &BlockInv) {
        if let Ok(s) = self.find_structure(pos.structure) {
            store(s, place(pos), c);
        }
    }

    // ----- hoppers, droppers and machines of the world -----

    /// The block of a moving structure of this level that stands in this place of the world (the
    /// middle of the place is in it), if it holds items and lets hoppers and the like reach them.
    pub(super) fn lend_part(&mut self, at: [i32; 3]) -> Option<Inv> {
        if self.mobs.moving.is_empty() {
            return None;
        }
        let middle = at.map(|v| v as f64 + 0.5);
        let part = self.mobs.moving.keys().find_map(|&id| {
            let m = self.mobs.list.get(&id).filter(|m| !m.removed)?;
            let s = moving::of(m).filter(|s| s.hoppers)?;
            let place = s.inside(m.pos, middle).map(|v| v.round() as i32);
            s.part(place).filter(|p| reachable_block(p.state).is_some()).map(|p| (id, p.at))
        })?;
        self.borrow_part(part)
    }

    /// Take what a block of a structure holds on loan, as it is now.
    pub(super) fn borrow_part(&mut self, part: (i32, [i32; 3])) -> Option<Inv> {
        self.loan = None;
        let (structure, [x, y, z]) = part;
        let p = moving::of_mut(self.mobs.list.get_mut(&structure).filter(|m| !m.removed)?)?.part_mut(part.1)?;
        let ty = reachable_block(p.state)?;
        let mut c = BlockInv::load(p.data.as_deref().cloned(), ty);
        let pos = pl::StructurePos { structure, x, y, z };
        let filled = self.fill_part(pos, &mut c);
        self.loan = Some(Loan { part, c });
        if filled {
            self.write_loan();
        }
        Some(Inv::of_structure(part, ty))
    }

    pub(super) fn on_loan(&self, part: (i32, [i32; 3])) -> Option<&BlockInv> {
        self.loan.as_ref().filter(|l| l.part == part).map(|l| &l.c)
    }

    pub(super) fn lent_put(&mut self, part: (i32, [i32; 3]), slot: usize, new: ItemStack) {
        let Some(l) = self.loan.as_mut().filter(|l| l.part == part && slot < l.c.items.len()) else { return };
        put(&mut l.c, slot, new);
        self.write_loan();
    }

    fn write_loan(&mut self) {
        let Some(l) = &self.loan else { return };
        if let Some(s) = self.mobs.list.get_mut(&l.part.0).and_then(|m| moving::of_mut(m)) {
            store(s, l.part.1, &l.c);
        }
    }

    /// The places of the world where a hopper may find a block of a structure that lets it reach
    /// what it holds.
    pub(super) fn places_lent(&self) -> Vec<[i32; 3]> {
        let mut out = Vec::new();
        for id in self.mobs.moving.keys() {
            let Some(m) = self.mobs.list.get(id).filter(|m| !m.removed) else { continue };
            let Some(s) = moving::of(m).filter(|s| s.hoppers) else { continue };
            for p in s.parts.iter().filter(|p| reachable_block(p.state).is_some()) {
                let middle = s.out(m.pos, p.at.map(|v| v as f64));
                // (As far as a corner is from the middle.)
                let [low, high] = [-0.87, 0.87].map(|d| middle.map(|v| (v + d - 0.5).round() as i32));
                let here = |c: &[i32; 3]| s.inside(m.pos, c.map(|v| v as f64 + 0.5)).map(|v| v.round() as i32) == p.at;
                for x in low[0]..=high[0] {
                    for y in low[1]..=high[1] {
                        out.extend((low[2]..=high[2]).map(|z| [x, y, z]).filter(here));
                    }
                }
            }
        }
        out
    }

    pub(super) fn part_container(&mut self, pos: pl::StructurePos) -> Option<Vec<Option<pl::ItemStack>>> {
        Some(self.part_items(pos).ok()?.items.iter().map(api_stack).collect())
    }

    pub(super) fn part_slot(&mut self, pos: pl::StructurePos, slot: u32, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        let mut c = self.part_items(pos)?;
        let (slot, n) = (slot as usize, c.items.len());
        if slot >= n {
            return Err(format!("slot {slot} is not 0..{n}"));
        }
        if !stack.is_empty() {
            if matches!(c.ty, "jukebox" | "chiseled_bookshelf") && stack.count > 1 {
                return Err(format!("a {} holds one item in a slot", c.ty.replace('_', " ")));
            }
            // (What is there makes way.)
            c.items[slot] = ItemStack::EMPTY;
            match c.ty {
                "jukebox" if !takes(&c, slot, &stack) => return Err("only music discs go into a jukebox".into()),
                "chiseled_bookshelf" if !takes(&c, slot, &stack) => return Err("only books go into a chiseled bookshelf".into()),
                _ => {}
            }
        }
        put(&mut c, slot, stack);
        self.store_part(pos, &c);
        Ok(())
    }

    pub(super) fn part_insert(&mut self, pos: pl::StructurePos, item: &pl::ItemStack, side: Option<pl::Direction>) -> Result<Option<pl::ItemStack>, String> {
        let mut stack = slot_stack(Some(item))?;
        let mut c = self.part_items(pos)?;
        stow(&mut c, &mut stack, side.map(hopper_side));
        self.store_part(pos, &c);
        Ok(api_stack(&stack))
    }

    pub(super) fn part_extract(
        &mut self,
        pos: pl::StructurePos,
        id: Option<&str>,
        count: u8,
        side: Option<pl::Direction>,
    ) -> Result<Option<pl::ItemStack>, String> {
        let wanted = id.map(|i| if i.contains(':') { i.to_string() } else { format!("minecraft:{i}") });
        let mut c = self.part_items(pos)?;
        let out = draw(&mut c, count, side.map(hopper_side), |s| wanted.as_ref().is_none_or(|w| item_name(s) == *w));
        self.store_part(pos, &c);
        Ok(api_stack(&out))
    }

    pub(super) fn part_data(&mut self, pos: pl::StructurePos) -> Option<String> {
        let p = self.structure_part(pos).ok()?;
        kind_of(p.state)?;
        Some(snbt(p.data.as_deref().cloned().unwrap_or_default()))
    }

    pub(super) fn merge_part_data(&mut self, pos: pl::StructurePos, data: &str) -> Result<(), String> {
        let patch = parse_snbt(data)?;
        let p = self.structure_part(pos)?;
        let ty = kind_of(p.state).ok_or("that block has no data")?;
        let mut all = p.data.as_deref().cloned().unwrap_or_default();
        commands::data::merge(&mut all, &patch);
        // (It has no place in the world, and what it is does not change.)
        for k in ["id", "x", "y", "z"] {
            all.remove(k);
        }
        settle_items(ty, &mut all);
        if reachable(ty) {
            self.store_part(pos, &BlockInv::load(Some(all), ty));
        } else {
            p.data = (!all.0.is_empty()).then(|| Box::new(all));
        }
        Ok(())
    }

    /// Read what plugins keep on a block of a structure.
    pub(super) fn part_kept<R>(&mut self, pos: pl::StructurePos, read: impl Fn(&Compound) -> Option<R>) -> Option<R> {
        read(self.structure_part(pos).ok()?.data.as_deref()?.compound("components")?.compound("minecraft:custom_data")?)
    }

    pub(super) fn part_keep(&mut self, pos: pl::StructurePos, plugin: &str, key: &str, value: Option<&str>) -> Result<(), String> {
        let p = self.structure_part(pos)?;
        kind_of(p.state).ok_or_else(|| format!("{} keeps no data", registry().block_of(p.state).name))?;
        let mut data = p.data.take().map(|d| *d).unwrap_or_default();
        let done = keep_in(&mut data, plugin, key, value);
        p.data = (!data.0.is_empty()).then(|| Box::new(data));
        done
    }

    pub(super) fn part_block(&mut self, pos: pl::StructurePos) -> Option<String> {
        Some(state_string(self.structure_part(pos).ok()?.state))
    }

    pub(super) fn set_part_block(&mut self, pos: pl::StructurePos, block: Option<&str>) -> Result<(), String> {
        let at = place(pos);
        let state = match block {
            Some(b) => Some(named_state(b).ok_or_else(|| crate::plugin::near::block(b))?).filter(|&s| !behavior::air(s)),
            None => None,
        };
        let s = self.find_structure(pos.structure)?;
        let Some(state) = state else {
            return match s.part(at) {
                None => Err(none_there(at)),
                Some(_) if s.parts.len() == 1 => Err("a structure has at least one block: remove-entity takes all of it away".into()),
                Some(_) => {
                    s.take_part(at);
                    Ok(())
                }
            };
        };
        let before = s.part(at).map(|p| p.state);
        if before == Some(state) {
            return Ok(());
        }
        if before.is_none() && s.parts.len() >= MAX_PARTS {
            return Err(format!("a structure has at most {MAX_PARTS} blocks"));
        }
        if at.iter().any(|v| v.unsigned_abs() > FAR) {
            return Err(format!("{} {} {} is too far from the middle", at[0], at[1], at[2]));
        }
        let name = |s: u16| registry().block_of(s).name;
        let keeps = before.is_some_and(|b| keeps_block_entity(name(b), name(state)));
        let p = s.set_part(at, state);
        if !keeps {
            p.data = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), n)
    }

    fn held(c: &BlockInv) -> Vec<(usize, &str, u8)> {
        c.items.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i, s.info().name, s.count)).collect()
    }

    /// What goes where in a furnace, a bookshelf and a chest, and what comes out of them.
    #[test]
    fn items_go_where_hoppers_put_them() {
        let mut c = BlockInv::load(None, "furnace");
        for (name, face, left) in [("iron_ore", Face::Up, 0), ("coal", Face::Side, 0), ("bread", Face::Side, 10)] {
            let mut s = stack(name, 10);
            stow(&mut c, &mut s, Some(face));
            assert_eq!(s.count, left, "{name}");
        }
        assert_eq!(held(&c), [(0, "iron_ore", 10), (1, "coal", 10)]);
        assert!(draw(&mut c, 64, Some(Face::Down), |_| true).is_empty(), "nothing is done, and coal is no bucket");
        assert_eq!(draw(&mut c, 4, None, |s| s.info().name == "coal").count, 4);

        let mut c = BlockInv::load(None, "chiseled_bookshelf");
        let mut books = stack("book", 8);
        stow(&mut c, &mut books, None);
        assert_eq!((books.count, held(&c).len()), (2, 6), "one in each slot");
        let looks = dressed(registry().block("chiseled_bookshelf").unwrap().default, &c);
        assert_eq!(registry().prop(looks, "slot_5_occupied"), Some("true"));
        let mut bread = stack("bread", 1);
        assert_eq!(draw(&mut c, 3, None, |_| true).count, 3);
        stow(&mut c, &mut bread, None);
        assert_eq!((bread.count, held(&c).len()), (1, 3), "no bread among the books");

        let mut c = BlockInv::load(None, "barrel");
        c.items[1] = stack("bread", 60);
        let mut bread = stack("bread", 10);
        stow(&mut c, &mut bread, Some(Face::Up));
        assert_eq!((bread.count, held(&c)), (0, vec![(0, "bread", 10), (1, "bread", 60)]), "the first slot that takes it, as hoppers do");
        assert_eq!(crate::game::container::size_of("barrel"), 27);
    }
}
