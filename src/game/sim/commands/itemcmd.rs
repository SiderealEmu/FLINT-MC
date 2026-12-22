//! `/item replace|fill|override|modify` (vanilla 26.x `ItemCommands`): slot sources
//! (`container.*` names or inline `slot_range`/`group`/`filtered`/`limit_slots` sources),
//! item providers (replace: each item once, fill: cycled, override: then empty) and item
//! modifiers, on entity slots (players, mobs, dropped items) and container blocks.

use super::*;
use super::entity::Tracker;
use crate::command::args::IdOrInline;
use crate::game::item::ItemStack;
use crate::game::mob::MobType;
use crate::game::{inventory, loot};
use crate::nbt::Tag;
use serde_json::Value;

/// A slot holder: an entity or a container block (vanilla `SlotProvider`).
#[derive(Clone, Copy)]
enum Holder {
    Ent(i32),
    Block([i32; 3]),
}

/// One slot (vanilla `SlotAccess`).
#[derive(Clone, Copy)]
struct Addr(Holder, i32);

/// A slot source, parsed (vanilla `SlotSource` types).
enum SlotSrc {
    /// `slot_range`: slots of the container (or, `this`, of the command's entity).
    Range { this: bool, slots: Vec<i32> },
    Group(Vec<SlotSrc>),
    Filtered(Box<SlotSrc>, Value),
    Limit(Box<SlotSrc>, i32),
    Empty,
}

/// Slots a source picked (vanilla `SlotCollection`).
enum Coll {
    Slots(Vec<Addr>),
    Concat(Vec<Coll>),
    Filtered(Box<Coll>, Value),
    Limited(Box<Coll>, i32),
}

/// Vanilla `SlotSelector` chain, ending in a `TrackingSlotSelector`.
#[derive(Default)]
struct Selector {
    layers: Vec<Layer>,
    selected: i32,
}

enum Layer {
    Filter(Value),
    /// Limit and how many slots it has seen.
    Limit(i32, i32),
}

impl Selector {
    fn try_select(&mut self, item: &ItemStack) -> bool {
        for l in self.layers.iter_mut().rev() {
            match l {
                Layer::Filter(p) => {
                    if !loot::item_matches(item, p) {
                        return false;
                    }
                }
                Layer::Limit(limit, seen) => {
                    if *seen >= *limit {
                        return false;
                    }
                    *seen += 1;
                }
            }
        }
        self.selected += 1;
        true
    }
}

/// Vanilla `ItemProvider`: `of` (each item once), `cycle`, and `orElseProvide(EMPTY)`.
struct Provider {
    items: Vec<ItemStack>,
    pos: usize,
    cycle: bool,
    fallback: bool,
}

impl Provider {
    fn has_next(&self) -> bool {
        self.fallback || if self.cycle { !self.items.is_empty() } else { self.pos < self.items.len() }
    }
    fn next(&mut self) -> ItemStack {
        let s = if self.cycle {
            self.items[self.pos % self.items.len()].clone()
        } else if self.pos < self.items.len() {
            self.items[self.pos].clone()
        } else {
            return ItemStack::default();
        };
        self.pos += 1;
        s
    }
}

/// The parsed `slots` argument: the source and the name errors print.
struct SlotArg {
    src: SlotSrc,
    name: Option<String>,
}

/// Block entity types that are vanilla `Container`s and keep their items here.
pub(in crate::game::sim) fn is_container(ty: &str) -> bool {
    crate::data::block_entities::plugin_container(ty) || matches!(ty, "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "crafter" | "hopper" | "furnace" | "blast_furnace" | "smoker" | "brewing_stand" | "jukebox" | "decorated_pot" | "chiseled_bookshelf" | "shelf")
}

/// The equipment slot an item goes to (vanilla `getEquipmentSlotForItem`), as
/// `items::slot` numbers.
fn equip_slot_of(s: &ItemStack) -> u8 {
    use crate::data::items::slot;
    if let Some(Tag::Compound(c)) = s.component("equippable") {
        return match c.str("slot").map(|x| x.strip_prefix("minecraft:").unwrap_or(x)) {
            Some("feet") => slot::FEET,
            Some("legs") => slot::LEGS,
            Some("chest") => slot::CHEST,
            Some("head") => slot::HEAD,
            Some("body") => slot::BODY,
            Some("saddle") => slot::SADDLE,
            Some("offhand") => slot::OFFHAND,
            _ => slot::MAINHAND,
        };
    }
    match s.info().equip_slot {
        slot::NONE => slot::MAINHAND,
        e => e,
    }
}

/// A mob's equipment index for a vanilla slot number.
fn mob_equipment(slot: i32) -> Option<usize> {
    use crate::game::mob::slot as m;
    Some(match slot {
        98 => m::MAINHAND,
        99 => m::OFFHAND,
        100 => m::FEET,
        101 => m::LEGS,
        102 => m::CHEST,
        103 => m::HEAD,
        105 => m::BODY,
        106 => m::SADDLE,
        _ => return None,
    })
}

/// A player's inventory index for a vanilla slot number (main inventory, hands, armor,
/// 2×2 crafting grid).
fn player_index(selected: usize, slot: i32) -> Option<usize> {
    match slot {
        0..=35 => inventory::from_java(if slot < 9 { slot as i16 + 36 } else { slot as i16 }),
        98 => Some(selected),
        99 => Some(inventory::OFFHAND),
        100..=103 => inventory::from_java((8 - (slot - 100)) as i16),
        500..=503 => Some(inventory::CRAFT + (slot - 500) as usize),
        _ => None,
    }
}

impl Sim {
    pub(super) fn cmd_item(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let op = path.get(1).copied().unwrap_or("");
        let target_kind = path.get(2).copied().unwrap_or("entity");
        // Arguments in vanilla's order: the target first, then the slots.
        let target = self.item_holders(a, target_kind, "target", src)?;
        let slots = self.slot_arg(a, "slots")?;
        if op == "modify" {
            let modifier = self.item_modifier(a)?;
            return self.item_modify(src, target_kind, &target, &slots, &modifier);
        }
        let (items, known) = if path.contains(&"with") {
            let Some(Arg::Item(input)) = a.get("item") else { return Err(CmdError::key("argument.item.id.invalid")) };
            let count = a.int("count").unwrap_or(1);
            let mut stack = ItemStack { id: input.id, count: 1, components: input.components.clone().map(Box::new) };
            let max = stack.max_stack() as i32;
            if count > max {
                return Err(CmdError::tr("arguments.item.overstacked", vec![t(format!("minecraft:{}", crate::data::items::item(input.id).name)), t(max)]));
            }
            stack.count = count as u8;
            (vec![stack.clone()], Some(stack))
        } else {
            let source_kind = path.get(path.iter().position(|p| *p == "from").map_or(0, |i| i + 1)).copied().unwrap_or("entity");
            let source = self.item_holders(a, source_kind, "source", src)?;
            let source_slots = self.slot_arg(a, "sourceSlots")?;
            let modifier = if a.has("modifier") { Some(self.item_modifier(a)?) } else { None };
            let mut items = self.item_source_items(&source, &source_slots.src, src)?;
            if let Some(m) = &modifier {
                let ctx = loot::Ctx { origin: Some(src.pos), ..Default::default() };
                items = items.into_iter().map(|s| limit_size(loot::modify_stack(m, &ctx, s))).collect();
            }
            if op != "override" && items.is_empty() {
                return Err(match &source_slots.name {
                    Some(n) => CmdError::tr("commands.item.source.no_such_slot", vec![t(n)]),
                    None => CmdError::key("commands.item.source.no_such_slot.unnamed"),
                });
            }
            (items, None)
        };
        let mut provider = Provider { items, pos: 0, cycle: op == "fill", fallback: op == "override" };
        let mut sel = Selector::default();
        let mut tr = Tracker::new();
        let mut blocks = Vec::new();
        for &h in &target {
            let coll = self.item_target_slots(h, &slots.src, src, &mut blocks)?;
            provider.pos = 0;
            let n = self.replace_slots(&coll, &mut provider, &mut sel);
            tr.track(holder_key(h), n);
        }
        self.item_blocks_done(&blocks);
        if sel.selected == 0 {
            return Err(no_slot(&slots));
        }
        self.item_feedback(src, target_kind, &target, &tr, known.as_ref(), "replace")
    }

    fn item_modify(&mut self, src: &Source, kind: &str, target: &[Holder], slots: &SlotArg, modifier: &Value) -> CResult<i32> {
        let ctx = loot::Ctx { origin: Some(src.pos), ..Default::default() };
        let mut sel = Selector::default();
        let mut tr = Tracker::new();
        let mut blocks = Vec::new();
        for &h in target {
            let coll = self.item_target_slots(h, &slots.src, src, &mut blocks)?;
            let n = self.modify_slots(&coll, &mut sel, &mut |s| limit_size(loot::modify_stack(modifier, &ctx, s)));
            tr.track(holder_key(h), n);
        }
        self.item_blocks_done(&blocks);
        if sel.selected == 0 {
            return Err(no_slot(slots));
        }
        self.item_feedback(src, kind, target, &tr, None, "modify")
    }

    /// Vanilla `CommandResponseTracker` feedback for the item accessors.
    fn item_feedback(&mut self, src: &Source, kind: &str, target: &[Holder], tr: &Tracker, known: Option<&ItemStack>, what: &str) -> CResult<i32> {
        let changed: Vec<(i32, i32)> = tr.items.iter().filter(|x| x.1 != 0).copied().collect();
        if changed.is_empty() {
            return Err(match known {
                Some(s) => CmdError::tr("commands.item.target.failed.known_item", vec![self.item_display(s)]),
                None => CmdError::key("commands.item.target.failed"),
            });
        }
        let total = tr.total();
        let item = known.map(|s| self.item_display(s));
        let suffix = if item.is_some() { ".known_item" } else { "" };
        let msg = if kind == "block" {
            let Some(Holder::Block([x, y, z])) = target.first() else { return Ok(total) };
            let mut args = vec![t(total), t(*x), t(*y), t(*z)];
            args.extend(item);
            Text::tr(&format!("commands.item.block.{what}.success{suffix}"), args)
        } else if changed.len() == 1 {
            let mut args = vec![t(total), self.name_anywhere(changed[0].0)];
            args.extend(item);
            Text::tr(&format!("commands.item.entity.{what}.success.single{suffix}"), args)
        } else {
            let mut args = vec![t(changed.len())];
            args.extend(item);
            Text::tr(&format!("commands.item.entity.{what}.success.multiple{suffix}"), args)
        };
        self.ok(src, msg, true);
        Ok(total)
    }

    /// The entities or the block an `entity <target>` / `block <target>` branch names.
    fn item_holders(&mut self, a: &Args, kind: &str, name: &str, src: &Source) -> CResult<Vec<Holder>> {
        Ok(if kind == "block" { vec![Holder::Block(self.arg_loaded_pos(a, name, src)?)] } else { self.arg_entities(a, name, src)?.into_iter().map(Holder::Ent).collect() })
    }

    fn slot_arg(&self, a: &Args, name: &str) -> CResult<SlotArg> {
        match a.get(name) {
            Some(Arg::NamedSlots(n, v)) => Ok(SlotArg { src: SlotSrc::Range { this: false, slots: v.clone() }, name: Some(n.clone()) }),
            Some(Arg::Inline(IdOrInline::Inline(tag))) => Ok(SlotArg { src: parse_slot_source(&super::packs::tag_to_json(tag), 0)?, name: None }),
            Some(Arg::Inline(IdOrInline::Id(id))) => {
                let json = crate::data::items::datapack_json(&format!("slot_source/{}", id.strip_prefix("minecraft:").unwrap_or(id)));
                match json {
                    Some(j) => Ok(SlotArg { src: parse_slot_source(&j, 0)?, name: Some(id.clone()) }),
                    None => Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(id), t("minecraft:slot_source")])),
                }
            }
            _ => Err(CmdError::tr("slot.unknown", vec![t("")])),
        }
    }

    fn item_modifier(&self, a: &Args) -> CResult<Value> {
        let modifier = match a.get("modifier") {
            Some(Arg::Inline(IdOrInline::Inline(tag))) => super::packs::tag_to_json(tag),
            Some(Arg::Inline(IdOrInline::Id(id))) if loot::exists("item_modifier", id) => Value::String(id.clone()),
            Some(Arg::Inline(IdOrInline::Id(id))) => return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(id), t("minecraft:item_modifier")])),
            _ => return Ok(Value::Null),
        };
        super::lootctx::check("item_modifier", &modifier, super::lootctx::MODIFIER)?;
        Ok(modifier)
    }

    /// `execute if items|slots`: copies of the items in the slots, and how many slots
    /// there are (vanilla `countItems` / `countSlots`).
    pub(in crate::game::sim) fn exec_slots(&mut self, a: &Args, kind: &str, src: &Source) -> CResult<(Vec<ItemStack>, i32)> {
        let holders = self.item_holders(a, kind, "source", src)?;
        let slots = self.slot_arg(a, "slots")?;
        let mut items = Vec::new();
        let mut size = 0;
        let mut blocks = Vec::new();
        for &h in &holders {
            if let Holder::Block(pos) = h {
                self.item_block_open(pos, true, &mut blocks)?;
            }
            let coll = self.provide(&slots.src, h, src);
            size += self.coll_size(&coll);
            items.extend(self.item_copies(&coll));
        }
        self.item_blocks_done(&blocks);
        Ok((items, size))
    }

    /// Vanilla `SlotCollection.size`.
    fn coll_size(&mut self, c: &Coll) -> i32 {
        match c {
            Coll::Slots(v) => v.len() as i32,
            Coll::Concat(l) => l.iter().map(|x| self.coll_size(x)).sum(),
            Coll::Filtered(..) => self.item_copies(c).len() as i32,
            Coll::Limited(inner, n) => self.coll_size(inner).min(*n),
        }
    }

    /// Copies of the items in the slots a source picks (vanilla `getSlots` + `itemCopies`).
    fn item_source_items(&mut self, holders: &[Holder], s: &SlotSrc, src: &Source) -> CResult<Vec<ItemStack>> {
        let mut out = Vec::new();
        let mut blocks = Vec::new();
        for &h in holders {
            if let Holder::Block(pos) = h {
                self.item_block_open(pos, true, &mut blocks)?;
            }
            let coll = self.provide(s, h, src);
            out.extend(self.item_copies(&coll));
        }
        self.item_blocks_done(&blocks);
        Ok(out)
    }

    fn item_target_slots(&mut self, h: Holder, s: &SlotSrc, src: &Source, blocks: &mut Vec<[i32; 3]>) -> CResult<Coll> {
        if let Holder::Block(pos) = h {
            self.item_block_open(pos, false, blocks)?;
        }
        Ok(self.provide(s, h, src))
    }

    /// Make a container block's items live (unpacking its loot table, as vanilla's
    /// `getItem`/`setItem` do), or fail with "not a container".
    pub(super) fn item_block_open(&mut self, pos: [i32; 3], source: bool, blocks: &mut Vec<[i32; 3]>) -> CResult<()> {
        let [x, y, z] = pos;
        let ty = crate::data::block_entities::of_block(registry().block_of(self.world.get_block(x, y, z)).name);
        if !ty.is_some_and(is_container) {
            let key = if source { "commands.item.source.not_a_container" } else { "commands.item.target.not_a_container" };
            return Err(CmdError::tr(key, vec![t(x), t(y), t(z)]));
        }
        self.load_container(pos);
        self.unpack_loot(pos, None);
        blocks.push(pos);
        Ok(())
    }

    /// Done with container blocks: comparators look again, and copies nobody else uses are
    /// written back and let go.
    pub(super) fn item_blocks_done(&mut self, blocks: &[[i32; 3]]) {
        for &pos in blocks {
            let Some(c) = self.containers.get(&pos) else { continue };
            // A decorated pot's `setTheItem` tells nobody: comparators keep their reading
            // until something else makes them look.
            if c.unsaved() && c.ty != "decorated_pot" {
                self.contents_changed(pos);
            }
            let viewed = self.players.values().any(|p| p.menu.sources.contains(&crate::game::menu::Store::Block(pos)));
            if !viewed && !self.ticking.contains(&pos) && !self.hopper_used.contains_key(&pos) {
                self.store_container(pos, true);
            }
        }
    }

    /// Vanilla `SlotSource.provide` for one holder.
    fn provide(&mut self, s: &SlotSrc, h: Holder, src: &Source) -> Coll {
        match s {
            SlotSrc::Range { this, slots } => {
                let h = if *this {
                    match src.entity {
                        Some(id) => Holder::Ent(id),
                        None => return Coll::Slots(Vec::new()),
                    }
                } else {
                    h
                };
                Coll::Slots(slots.iter().filter(|&&n| self.has_slot(h, n)).map(|&n| Addr(h, n)).collect())
            }
            SlotSrc::Group(l) => Coll::Concat(l.iter().map(|x| self.provide(x, h, src)).collect()),
            SlotSrc::Filtered(inner, p) => Coll::Filtered(Box::new(self.provide(inner, h, src)), p.clone()),
            SlotSrc::Limit(inner, n) => Coll::Limited(Box::new(self.provide(inner, h, src)), *n),
            SlotSrc::Empty => Coll::Slots(Vec::new()),
        }
    }

    /// Whether a holder has a slot (vanilla `getSlot` not null).
    fn has_slot(&mut self, h: Holder, n: i32) -> bool {
        match h {
            Holder::Block(pos) => self.containers.get(&pos).is_some_and(|c| (0..c.items.len() as i32).contains(&n)),
            Holder::Ent(id) => self.in_ent_level(id, |s| s.entity_slot(id, n).is_some()),
        }
    }

    fn slot_get(&mut self, a: Addr) -> ItemStack {
        match a.0 {
            Holder::Block(pos) => self.containers.get(&pos).and_then(|c| c.items.get(a.1 as usize).cloned()).unwrap_or_default(),
            // Entities' slots in their own level.
            Holder::Ent(id) => self.in_ent_level(id, |s| s.entity_slot(id, a.1).unwrap_or_default()),
        }
    }

    /// Put a stack in a slot (vanilla `SlotAccess.set`): false when the slot refuses it
    /// (armor slots take only matching armor).
    fn slot_set(&mut self, a: Addr, stack: ItemStack) -> bool {
        let n = a.1;
        match a.0 {
            Holder::Block(pos) => {
                if n == 0 && self.containers.get(&pos).is_some_and(|c| c.ty == "jukebox") {
                    // A jukebox's `setItem`: a disc put in starts playing.
                    self.jukebox_set(pos, stack);
                    return true;
                }
                match self.containers.get(&pos).map(|c| c.ty) {
                    // Their own `setItem`: a bookshelf only takes books and shows them, a
                    // shelf is sent to everyone near.
                    Some("chiseled_bookshelf") if (0..6).contains(&n) => {
                        self.bookshelf_set(pos, n as usize, limit_size(stack));
                        return true;
                    }
                    Some("shelf") if (0..3).contains(&n) => {
                        self.shelf_set(pos, n as usize, limit_size(stack));
                        return true;
                    }
                    _ => {}
                }
                let Some(c) = self.containers.get_mut(&pos) else { return false };
                let Some(old) = c.items.get(n as usize).cloned() else { return false };
                let new = limit_size(stack);
                // The container's own `setItem`: a furnace given a new input times it afresh.
                if let Some(m) = &mut c.machine {
                    m.slot_set(n as usize, &old, &new);
                    c.machine_dirty = true;
                }
                c.items[n as usize] = new;
                c.version = c.version.wrapping_add(1);
                self.contents_changed(pos);
                true
            }
            Holder::Ent(id) => self.in_ent_level(id, |s| s.set_entity_slot(id, n, stack)),
        }
    }

    /// Put a stack in an entity's slot (vanilla `SlotAccess` numbering).
    pub(in crate::game::sim) fn set_entity_slot(&mut self, id: i32, n: i32, stack: ItemStack) -> bool {
        use crate::data::items::slot;
        if let Some(p) = self.players.get_mut(&id) {
            match n {
                200..=226 => {
                    let Some(s) = p.ender.get_mut((n - 200) as usize) else { return false };
                    if *s != stack {
                        *s = stack;
                        p.ender_version = p.ender_version.wrapping_add(1);
                    }
                    return true;
                }
                499 => {
                    p.inv.set_cursor(stack);
                    return true;
                }
                _ => {}
            }
            let Some(i) = player_index(p.inv.selected, n) else { return false };
            // Feet, legs and chest take only armor for them (the head takes anything).
            if (100..=102).contains(&n) && !stack.is_empty() && equip_slot_of(&stack) != slot::FEET + (n - 100) as u8 {
                return false;
            }
            p.inv.set(i, stack);
            return true;
        }
        if let Some(m) = self.mob_mut(id) {
            if !m.t.has(MobType::LIVING) {
                // What an item display or an item frame shows (`getSlot(0)`).
                if n == 0 && m.ty == crate::game::mob::types_gen::id::ITEM_DISPLAY {
                    crate::game::mob::decor::display::set_item(m, stack);
                    return true;
                }
                if n == 0 && crate::game::mob::decor::is_frame(m.ty) {
                    self.with_mob(id, |m, cx| crate::game::mob::decor::set_item(m, Some(cx), stack, true));
                    return true;
                }
                return false;
            }
            let Some(e) = mob_equipment(n) else { return false };
            use crate::game::mob::slot as ms;
            if !matches!(e, ms::HEAD | ms::MAINHAND | ms::OFFHAND) && !stack.is_empty() && equip_slot_of(&stack) != e as u8 + 1 {
                return false;
            }
            m.set_item(e, stack);
            return true;
        }
        if n != 0 {
            return false;
        }
        let Some(e) = self.entities.get_mut(&id) else { return false };
        let Body::Item { stack: s, .. } = &mut e.body else { return false };
        if stack.is_empty() {
            // An empty item entity goes away (vanilla discards it on its next tick).
            self.entities.remove(&id);
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            return true;
        }
        *s = stack;
        let snap = e.snapshot(id);
        self.broadcast(Event::EntityChanged(snap));
        true
    }

    /// Vanilla `SlotCollection.itemCopies`.
    fn item_copies(&mut self, c: &Coll) -> Vec<ItemStack> {
        match c {
            Coll::Slots(v) => v.iter().map(|&a| self.slot_get(a)).collect(),
            Coll::Concat(l) => l.iter().flat_map(|x| self.item_copies(x)).collect(),
            Coll::Filtered(inner, p) => self.item_copies(inner).into_iter().filter(|s| loot::item_matches(s, p)).collect(),
            Coll::Limited(inner, n) => self.item_copies(inner).into_iter().take(*n as usize).collect(),
        }
    }

    /// Vanilla `SlotCollection.replaceSlotItems`: slots changed.
    fn replace_slots(&mut self, c: &Coll, items: &mut Provider, sel: &mut Selector) -> i32 {
        match c {
            Coll::Slots(v) => {
                let mut n = 0;
                for &a in v {
                    if !items.has_next() {
                        break;
                    }
                    if sel.try_select(&self.slot_get(a)) {
                        let s = items.next();
                        if self.slot_set(a, s) {
                            n += 1;
                        }
                    }
                }
                n
            }
            Coll::Concat(l) => l.iter().map(|x| self.replace_slots(x, items, sel)).sum(),
            Coll::Filtered(inner, p) => {
                sel.layers.push(Layer::Filter(p.clone()));
                let n = self.replace_slots(inner, items, sel);
                sel.layers.pop();
                n
            }
            Coll::Limited(inner, limit) => {
                sel.layers.push(Layer::Limit(*limit, 0));
                let n = self.replace_slots(inner, items, sel);
                sel.layers.pop();
                n
            }
        }
    }

    /// Vanilla `SlotCollection.modifySlots` with a `CountingModifier`: slots changed.
    fn modify_slots(&mut self, c: &Coll, sel: &mut Selector, f: &mut dyn FnMut(ItemStack) -> ItemStack) -> i32 {
        match c {
            Coll::Slots(v) => {
                let mut n = 0;
                for &a in v {
                    let cur = self.slot_get(a);
                    if sel.try_select(&cur) && self.slot_set(a, f(cur)) {
                        n += 1;
                    }
                }
                n
            }
            Coll::Concat(l) => l.iter().map(|x| self.modify_slots(x, sel, f)).sum(),
            Coll::Filtered(inner, p) => {
                sel.layers.push(Layer::Filter(p.clone()));
                let n = self.modify_slots(inner, sel, f);
                sel.layers.pop();
                n
            }
            Coll::Limited(inner, limit) => {
                sel.layers.push(Layer::Limit(*limit, 0));
                let n = self.modify_slots(inner, sel, f);
                sel.layers.pop();
                n
            }
        }
    }
}

/// The tracker key of a holder (entity id; blocks have one holder).
fn holder_key(h: Holder) -> i32 {
    match h {
        Holder::Ent(id) => id,
        Holder::Block(_) => 0,
    }
}

fn no_slot(s: &SlotArg) -> CmdError {
    match &s.name {
        Some(n) => CmdError::tr("commands.item.target.no_such_slot", vec![t(n)]),
        None => CmdError::key("commands.item.target.no_such_slot.unnamed"),
    }
}

/// Vanilla `ItemStack.limitSize(getMaxStackSize())`.
fn limit_size(mut s: ItemStack) -> ItemStack {
    let max = s.max_stack();
    if s.count > max {
        s.count = max;
    }
    s
}

/// A slot source in its data-pack (JSON) form: a typed object, an id, or a list (`group`).
fn parse_slot_source(v: &Value, depth: u8) -> CResult<SlotSrc> {
    let bad = |m: &str| CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(m)]);
    if depth > 16 {
        return Err(bad("too deep"));
    }
    match v {
        Value::Array(l) => Ok(SlotSrc::Group(l.iter().map(|x| parse_slot_source(x, depth + 1)).collect::<CResult<_>>()?)),
        Value::String(id) => match crate::data::items::datapack_json(&format!("slot_source/{}", id.strip_prefix("minecraft:").unwrap_or(id))) {
            Some(j) => parse_slot_source(&j, depth + 1),
            None => Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(id), t("minecraft:slot_source")])),
        },
        Value::Object(o) => {
            let ty = o.get("type").and_then(Value::as_str).map(|x| x.strip_prefix("minecraft:").unwrap_or(x)).ok_or_else(|| bad("No key type"))?;
            let inner = || parse_slot_source(o.get("slot_source").ok_or_else(|| bad("No key slot_source"))?, depth + 1).map(Box::new);
            Ok(match ty {
                "slot_range" => {
                    let name = o.get("slots").and_then(Value::as_str).ok_or_else(|| bad("No key slots"))?;
                    let slots = crate::command::args::slot_range(name).ok_or_else(|| bad(&format!("Unknown slot '{name}'")))?;
                    let this = o.get("source").and_then(Value::as_str) == Some("this");
                    SlotSrc::Range { this, slots }
                }
                "group" => match o.get("terms") {
                    Some(terms) => match parse_slot_source(terms, depth + 1)? {
                        g @ SlotSrc::Group(_) => g,
                        one => SlotSrc::Group(vec![one]),
                    },
                    None => return Err(bad("No key terms")),
                },
                "filtered" => SlotSrc::Filtered(inner()?, o.get("item_filter").cloned().ok_or_else(|| bad("No key item_filter"))?),
                "limit_slots" => {
                    let n = o.get("limit").and_then(Value::as_i64).filter(|&n| n > 0).ok_or_else(|| bad("No key limit"))?;
                    SlotSrc::Limit(inner()?, n as i32)
                }
                // Items inside items (bundles, shulker boxes held as items) are not read yet.
                "contents" => {
                    inner()?;
                    SlotSrc::Empty
                }
                "empty" => SlotSrc::Empty,
                other => return Err(bad(&format!("Unknown slot source type {other}"))),
            })
        }
        _ => Err(bad("Not a slot source")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::redstone_tests::sim;
    use super::*;

    fn run(s: &mut Sim, line: &str) -> String {
        s.console_command(line, false).join("\n")
    }

    /// `/item replace` goes through the furnace's own `setItem`: a new input is timed afresh
    /// (200 with no fuel yet: no speed multiplier), so it is not cooked at once.
    #[test]
    fn item_replace_times_a_furnace_input() {
        let mut s = sim("item-smoker");
        run(&mut s, "setblock 2 -60 2 smoker");
        run(&mut s, "item replace block 2 -60 2 container.0 with kelp");
        assert!(run(&mut s, "data get block 2 -60 2 cooking_total_time").ends_with(" 200"));
        run(&mut s, "item replace block 2 -60 2 container.1 with coal");
        for _ in 0..20 {
            super::super::super::interact_tests::tick_block_entities(&mut s);
        }
        let items = run(&mut s, "data get block 2 -60 2 Items");
        assert!(items.contains("kelp") && !items.contains("dried_kelp"), "still cooking after 20 ticks: {items}");
        assert!(run(&mut s, "data get block 2 -60 2 cooking_total_time").ends_with(" 100"), "200 ticks at the smoker's double speed");
    }
}
