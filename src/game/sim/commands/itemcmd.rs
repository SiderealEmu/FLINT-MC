//! `/item replace|fill|override|modify` (vanilla 26.x `ItemCommands`): slot sources
//! (`container.*` names, data packs' ones or inline ones), item providers (replace: each item
//! once, fill: cycled, override: then empty) and item modifiers, on entity slots (players,
//! mobs, dropped items), container blocks and the contents of items (bundles, shulker boxes).

use super::*;
use super::entity::Tracker;
use super::predicate::{LootCtx, loot_entity};
use crate::command::args::IdOrInline;
use crate::game::contents::{Holds, Slots};
use crate::game::item::ItemStack;
use crate::game::mob::MobType;
use crate::game::predicate::{Target, tag_json};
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
    /// `slot_range`: slots of what the command names, an entity or the block.
    Range(SlotsOf, Vec<i32>),
    Group(Vec<SlotSrc>),
    Filtered(Box<SlotSrc>, Value),
    Limit(Box<SlotSrc>, i32),
    /// What is in the items in the slots.
    Contents(Box<SlotSrc>, Holds),
    Empty,
}

#[derive(Clone, Copy)]
enum SlotsOf {
    /// What the command names.
    Container,
    Entity(Target),
    Block,
}

/// Where a slot source is asked for slots.
struct Around<'a> {
    container: Option<Holder>,
    ctx: &'a LootCtx,
}

/// Slots a source picked (vanilla `SlotCollection`).
enum Coll {
    Slots(Vec<Addr>),
    Concat(Vec<Coll>),
    Filtered(Box<Coll>, Value),
    Limited(Box<Coll>, i32),
    Contents(Box<Coll>, Holds),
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

    /// With another condition on the slots.
    fn within<T>(&mut self, layer: Layer, f: impl FnOnce(&mut Selector) -> T) -> T {
        self.layers.push(layer);
        let r = f(self);
        self.layers.pop();
        r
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

    fn peek(&self) -> ItemStack {
        let at = if self.cycle { self.pos % self.items.len().max(1) } else { self.pos };
        self.items.get(at).cloned().unwrap_or_default()
    }

    fn next(&mut self) -> ItemStack {
        let s = self.peek();
        self.pos += (self.cycle || self.pos < self.items.len()) as usize;
        s
    }

    /// Go on to the next that is something; false, and stay, if nothing is left that is.
    fn find_item(&mut self) -> bool {
        let len = self.items.len();
        let left = if self.cycle { len } else { len.saturating_sub(self.pos) };
        match (0..left).find(|i| !self.items[(self.pos + i) % len].is_empty()) {
            Some(i) => {
                self.pos += i;
                true
            }
            None => false,
        }
    }
}

/// `ContainerComponent.Mutable.replaceSlotItems`: the slots that are there, then new ones for as
/// long as there are items and room.
fn replace_contents(inside: &mut Slots, items: &mut Provider, sel: &mut Selector) -> i32 {
    let mut n = 0;
    for i in 0..inside.items.len() {
        if !items.has_next() {
            break;
        }
        if sel.try_select(&inside.items[i]) && inside.set(i, items.next()) {
            n += 1;
        }
    }
    while items.has_next() && inside.can_grow() && sel.try_select(&ItemStack::EMPTY) {
        if inside.wants_items() && !items.find_item() || !inside.add(items.peek()) {
            break;
        }
        items.next();
        n += 1;
    }
    n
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
    crate::game::mob::decor::stand::made_for(s).map_or(crate::data::items::slot::MAINHAND, |s| s as u8 + 1)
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
            let stack = input.stack(a.int("count").unwrap_or(1))?;
            (vec![stack.clone()], Some(stack))
        } else {
            let source_kind = path.get(path.iter().position(|p| *p == "from").map_or(0, |i| i + 1)).copied().unwrap_or("entity");
            let source = self.item_holders(a, source_kind, "source", src)?;
            let source_slots = self.slot_arg(a, "sourceSlots")?;
            let modifier = if a.has("modifier") { Some(self.item_modifier(a)?) } else { None };
            let mut items = self.item_source_items(&source, &source_slots.src, src)?;
            if let Some(m) = &modifier {
                let (at, m) = (self.command_loot(src), loot::Modifier::of(m));
                items = self.with_loot(at, |ctx| items.into_iter().map(|s| limit_size(m.apply(ctx, s))).collect());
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
        let (at, modifier) = (self.command_loot(src), loot::Modifier::of(modifier));
        let mut change = |sim: &mut Sim, s: ItemStack| sim.with_loot(at.clone(), |ctx| limit_size(modifier.apply(ctx, s)));
        let mut sel = Selector::default();
        let mut tr = Tracker::new();
        let mut blocks = Vec::new();
        for &h in target {
            let coll = self.item_target_slots(h, &slots.src, src, &mut blocks)?;
            let n = self.modify_slots(&coll, &mut sel, &mut change);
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
                // (`ItemStack.toString`)
                Some(s) => CmdError::tr("commands.item.target.failed.known_item", vec![t(format!("{} minecraft:{}", s.count, s.info().name))]),
                None => CmdError::key("commands.item.target.failed"),
            });
        }
        let total = tr.total();
        if src.silent {
            return Ok(total);
        }
        let item = known.map(|s| self.item_display(s));
        let suffix = if item.is_some() { ".known_item" } else { "" };
        let msg = if kind == "block" {
            let Some(Holder::Block([x, y, z])) = target.first() else { return Ok(total) };
            let mut args = vec![t(total), t(*x), t(*y), t(*z)];
            args.extend(item);
            Text::tr(&format!("commands.item.block.{what}.success{suffix}"), args)
        } else if changed.len() == 1 {
            let mut args = vec![t(total), self.display_name(changed[0].0)];
            args.extend(item);
            Text::tr(&format!("commands.item.entity.{what}.success.single{suffix}"), args)
        } else {
            let mut args = vec![t(changed.len())];
            args.extend(item);
            Text::tr(&format!("commands.item.entity.{what}.success.multiple{suffix}"), args)
        };
        ok!(self, src, msg, true);
        Ok(total)
    }

    /// The entities or the block an `entity <target>` / `block <target>` branch names.
    fn item_holders(&mut self, a: &Args, kind: &str, name: &str, src: &Source) -> CResult<Vec<Holder>> {
        Ok(if kind == "block" { vec![Holder::Block(self.arg_loaded_pos(a, name, src)?)] } else { self.arg_entities(a, name, src)?.into_iter().map(Holder::Ent).collect() })
    }

    fn slot_arg(&self, a: &Args, name: &str) -> CResult<SlotArg> {
        match a.get(name) {
            Some(Arg::NamedSlots(n, v)) => Ok(SlotArg { src: SlotSrc::Range(SlotsOf::Container, v.clone()), name: Some(n.clone()) }),
            Some(Arg::Inline(source)) => {
                let (source, name) = match source {
                    IdOrInline::Inline(tag) => (tag_json(tag), None),
                    IdOrInline::Id(id) => (Value::String(id.clone()), Some(id.clone())),
                };
                Ok(SlotArg { src: slot_source(&source, 0), name })
            }
            _ => Err(CmdError::tr("slot.unknown", vec![t("")])),
        }
    }

    fn item_modifier(&self, a: &Args) -> CResult<Value> {
        Ok(match a.get("modifier") {
            Some(Arg::Inline(IdOrInline::Inline(tag))) => tag_json(tag),
            Some(Arg::Inline(IdOrInline::Id(id))) if loot::exists("item_modifier", id) => Value::String(id.clone()),
            Some(Arg::Inline(IdOrInline::Id(id))) => return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(id), t("minecraft:item_modifier")])),
            _ => Value::Null,
        })
    }

    /// `execute if items|slots`: copies of the items in the slots, and how many slots
    /// there are (vanilla `countItems` / `countSlots`).
    pub(in crate::game::sim) fn exec_slots(&mut self, a: &Args, kind: &str, src: &Source) -> CResult<(Vec<ItemStack>, i32)> {
        let holders = self.item_holders(a, kind, "source", src)?;
        let mut items = Vec::new();
        let mut size = 0;
        // Slots by their names on entities, which packs ask for all the time.
        if let (Some(Arg::NamedSlots(_, slots)), false) = (a.get("slots"), kind == "block") {
            for h in holders {
                let Holder::Ent(id) = h else { continue };
                self.in_ent_level(id, |s| {
                    for &n in slots.iter() {
                        let Some(mut stack) = s.entity_slot(id, n) else { continue };
                        if s.vehicle_loot_waits(id) {
                            s.unpack_vehicle_loot(id, None);
                            stack = s.entity_slot(id, n).unwrap_or_default();
                        }
                        items.push(stack);
                    }
                });
            }
            let size = items.len() as i32;
            return Ok((items, size));
        }
        let slots = self.slot_arg(a, "slots")?;
        let mut blocks = Vec::new();
        for &h in &holders {
            if let Holder::Block(pos) = h {
                self.item_block_open(pos, true, &mut blocks)?;
            }
            let coll = self.provide(&slots.src, &Around { container: Some(h), ctx: &self.command_loot(src) });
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
            Coll::Contents(inner, holds) => self.item_copies(inner).iter().filter_map(|s| holds.items(s)).map(|l| l.len() as i32).sum(),
        }
    }

    /// The items in the slots a source names in a loot table (the `slots` entry).
    pub(super) fn loot_slots(&mut self, source: &Value, ctx: &LootCtx) -> Vec<ItemStack> {
        let mut blocks = Vec::new();
        // A block entity that is out of the world already is put back for a moment.
        let mut lent = None;
        match (ctx.block, &ctx.block_entity) {
            (Some((state, pos)), Some(Some(be))) => {
                if let Some(ty) = crate::data::block_entities::of_block(registry().block_of(state).name).filter(|ty| is_container(ty)) {
                    lent = Some((pos, self.containers.insert(pos, crate::game::container::BlockInv::load(Some(be.clone()), ty))));
                }
            }
            (Some((_, pos)), None) => {
                let _ = self.item_block_open(pos, true, &mut blocks);
            }
            _ => {}
        }
        let coll = self.provide(&slot_source(source, 0), &Around { container: None, ctx });
        let items = self.item_copies(&coll);
        self.item_blocks_done(&blocks);
        if let Some((pos, there)) = lent {
            self.containers.remove(&pos);
            there.into_iter().for_each(|c| drop(self.containers.insert(pos, c)));
        }
        items
    }

    /// Copies of the items in the slots a source picks (vanilla `getSlots` + `itemCopies`).
    fn item_source_items(&mut self, holders: &[Holder], s: &SlotSrc, src: &Source) -> CResult<Vec<ItemStack>> {
        let mut out = Vec::new();
        let mut blocks = Vec::new();
        for &h in holders {
            if let Holder::Block(pos) = h {
                self.item_block_open(pos, true, &mut blocks)?;
            }
            let coll = self.provide(s, &Around { container: Some(h), ctx: &self.command_loot(src) });
            out.extend(self.item_copies(&coll));
        }
        self.item_blocks_done(&blocks);
        Ok(out)
    }

    fn item_target_slots(&mut self, h: Holder, s: &SlotSrc, src: &Source, blocks: &mut Vec<[i32; 3]>) -> CResult<Coll> {
        if let Holder::Block(pos) = h {
            self.item_block_open(pos, false, blocks)?;
        }
        Ok(self.provide(s, &Around { container: Some(h), ctx: &self.command_loot(src) }))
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

    /// Done with container blocks: comparators look again, and what changed is written back.
    /// They stay at hand for a while, as after a hopper: the next command often wants the same.
    /// (What clients never see of them is written back once it stays, `store_containers`.)
    pub(super) fn item_blocks_done(&mut self, blocks: &[[i32; 3]]) {
        for &pos in blocks {
            let Some(c) = self.containers.get(&pos) else { continue };
            let unseen = super::super::hopper::unseen(c.ty);
            // A decorated pot's `setTheItem` tells nobody: comparators keep their reading
            // until something else makes them look.
            if c.unsaved() && c.ty != "decorated_pot" {
                self.contents_changed(pos);
            }
            if !self.ticking.contains(&pos) {
                self.hopper_used.insert(pos, self.tick);
            }
            if !unseen {
                self.store_container(pos, false);
            }
        }
    }

    /// Vanilla `SlotSource.provide`.
    fn provide(&mut self, s: &SlotSrc, at: &Around) -> Coll {
        match s {
            SlotSrc::Range(of, slots) => {
                let h = match of {
                    SlotsOf::Container => at.container,
                    SlotsOf::Entity(who) => loot_entity(Some(self), *who, at.ctx).map(Holder::Ent),
                    SlotsOf::Block => at.ctx.block.map(|b| Holder::Block(b.1)),
                };
                let Some(h) = h else { return Coll::Slots(Vec::new()) };
                Coll::Slots(slots.iter().filter(|&&n| self.has_slot(h, n)).map(|&n| Addr(h, n)).collect())
            }
            SlotSrc::Group(l) => Coll::Concat(l.iter().map(|x| self.provide(x, at)).collect()),
            SlotSrc::Filtered(inner, p) => Coll::Filtered(Box::new(self.provide(inner, at)), p.clone()),
            SlotSrc::Limit(inner, n) => Coll::Limited(Box::new(self.provide(inner, at)), *n),
            SlotSrc::Contents(inner, holds) => Coll::Contents(Box::new(self.provide(inner, at)), *holds),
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
            Holder::Ent(id) => self.in_ent_level(id, |s| {
                s.unpack_vehicle_loot(id, None);
                s.entity_slot(id, a.1).unwrap_or_default()
            }),
        }
    }

    /// Put a stack in a slot (vanilla `SlotAccess.set`): false when the slot refuses it
    /// (armor slots take only matching armor). Comparators beside a block hear of it from
    /// `item_blocks_done`, once for all its slots.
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
                true
            }
            Holder::Ent(id) => self.in_ent_level(id, |s| s.set_entity_slot(id, n, stack)),
        }
    }

    /// A container block's own `setItem`.
    pub(super) fn block_slot_set(&mut self, pos: [i32; 3], n: i32, stack: ItemStack) -> bool {
        self.slot_set(Addr(Holder::Block(pos), n), stack)
    }

    /// Keep what was done to the item in a slot, in which it stays: nobody is told but those who
    /// look (no disc starts to play again).
    fn slot_touch(&mut self, a: Addr, stack: ItemStack) {
        match a.0 {
            Holder::Block(pos) => {
                let Some(c) = self.containers.get_mut(&pos) else { return };
                if let Some(s) = c.items.get_mut(a.1 as usize) {
                    *s = stack;
                    c.version = c.version.wrapping_add(1);
                }
            }
            Holder::Ent(_) => {
                self.slot_set(a, stack);
            }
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
                105 | 106 => {
                    let fits = stack.is_empty() || equip_slot_of(&stack) == slot::BODY + (n - 105) as u8;
                    if fits {
                        let old = std::mem::replace(&mut p.inv.tack[n as usize - 105], stack);
                        self.worn_by_command(id, crate::game::inventory::BODY + (n as usize - 105), &old);
                    }
                    return fits;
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
            p.put_away(i);
            let old = (98..=103).contains(&n).then(|| p.inv.slots[i].clone());
            p.inv.set(i, stack);
            if (500..=503).contains(&n) {
                p.own_grid_changed();
            }
            if let Some(old) = old {
                self.worn_by_command(id, i, &old);
            }
            self.tell_inventory(id);
            return true;
        }
        self.unpack_vehicle_loot(id, None);
        if let Some(m) = self.mob_mut(id) {
            if let Some(took) = super::mobslots::set(m, n, limit_size(stack.clone())) {
                return took;
            }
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
            if !matches!(e, ms::HEAD | ms::MAINHAND | ms::OFFHAND) && !stack.is_empty() && crate::game::mob::pickup::slot_for_item(m, &stack) != e {
                return false;
            }
            // `setItemSlot`: what goes on is heard, except on a mob that was only just made.
            if m.age == 0 {
                m.set_item(e, stack);
            } else {
                self.with_mob(id, |m, cx| crate::game::mob::gear::set(m, cx, e, stack));
            }
            return true;
        }
        if n != 0 {
            return false;
        }
        let there = self.entities.contains_key(&id);
        let Some(e) = self.light_ent_mut(id) else { return false };
        let Body::Item { stack: s, .. } = &mut e.body else { return false };
        // One with nothing in it goes away in its next tick, before clients hear of it.
        let tell = there && !stack.is_empty();
        *s = stack;
        if tell {
            let snap = e.changed(id);
            self.broadcast(Event::EntityChanged { now: snap, was: None });
        }
        true
    }

    /// Vanilla `SlotCollection.itemCopies`.
    fn item_copies(&mut self, c: &Coll) -> Vec<ItemStack> {
        match c {
            Coll::Slots(v) => v.iter().map(|&a| self.slot_get(a)).collect(),
            Coll::Concat(l) => l.iter().flat_map(|x| self.item_copies(x)).collect(),
            Coll::Filtered(inner, p) => self.item_copies(inner).into_iter().filter(|s| loot::item_matches(s, p)).collect(),
            Coll::Limited(inner, n) => self.item_copies(inner).into_iter().take(*n as usize).collect(),
            Coll::Contents(inner, holds) => self.item_copies(inner).iter().filter_map(|s| holds.items(s)).flatten().collect(),
        }
    }

    /// Go through the items in the slots and do something to what is in each.
    fn each_contents(&mut self, c: &Coll, holds: Holds, sel: &mut Selector, f: &mut dyn FnMut(&mut Sim, &mut Slots)) {
        self.visit(c, sel, &mut |sim, s| {
            let mut inside = Slots::open(holds, s);
            f(sim, &mut inside);
            inside.store(s);
        });
    }

    /// `SlotCollection.modifySlots` with something that changes the items where they are.
    fn visit(&mut self, c: &Coll, sel: &mut Selector, f: &mut dyn FnMut(&mut Sim, &mut ItemStack)) {
        match c {
            Coll::Slots(v) => {
                for &a in v {
                    let mut s = self.slot_get(a);
                    if sel.try_select(&s) {
                        // (Vanilla puts things into nothing as well, and counts them.)
                        let nothing = s.is_empty();
                        f(self, &mut s);
                        if !nothing {
                            self.slot_touch(a, s);
                        }
                    }
                }
            }
            Coll::Concat(l) => l.iter().for_each(|x| self.visit(x, sel, f)),
            Coll::Filtered(inner, p) => sel.within(Layer::Filter(p.clone()), |sel| self.visit(inner, sel, f)),
            Coll::Limited(inner, limit) => sel.within(Layer::Limit(*limit, 0), |sel| self.visit(inner, sel, f)),
            Coll::Contents(inner, holds) => self.each_contents(inner, *holds, &mut Selector::default(), &mut |sim, inside| {
                for i in 0..inside.items.len() {
                    if sel.try_select(&inside.items[i]) {
                        let mut s = inside.items[i].clone();
                        f(sim, &mut s);
                        if !inside.items[i].is_empty() {
                            inside.items[i] = s;
                        }
                    }
                }
            }),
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
            Coll::Filtered(inner, p) => sel.within(Layer::Filter(p.clone()), |sel| self.replace_slots(inner, items, sel)),
            Coll::Limited(inner, limit) => sel.within(Layer::Limit(*limit, 0), |sel| self.replace_slots(inner, items, sel)),
            Coll::Contents(inner, holds) => {
                let mut n = 0;
                self.each_contents(inner, *holds, &mut Selector::default(), &mut |_, inside| n += replace_contents(inside, items, sel));
                n
            }
        }
    }

    /// Vanilla `SlotCollection.modifySlots` with a `CountingModifier`: slots changed.
    fn modify_slots(&mut self, c: &Coll, sel: &mut Selector, f: &mut dyn FnMut(&mut Sim, ItemStack) -> ItemStack) -> i32 {
        match c {
            Coll::Slots(v) => {
                let mut n = 0;
                for &a in v {
                    let cur = self.slot_get(a);
                    if sel.try_select(&cur) {
                        let new = f(self, cur);
                        n += self.slot_set(a, new) as i32;
                    }
                }
                n
            }
            Coll::Concat(l) => l.iter().map(|x| self.modify_slots(x, sel, f)).sum(),
            Coll::Filtered(inner, p) => sel.within(Layer::Filter(p.clone()), |sel| self.modify_slots(inner, sel, f)),
            Coll::Limited(inner, limit) => sel.within(Layer::Limit(*limit, 0), |sel| self.modify_slots(inner, sel, f)),
            Coll::Contents(inner, holds) => {
                let mut n = 0;
                self.each_contents(inner, *holds, &mut Selector::default(), &mut |sim, inside| {
                    for i in 0..inside.items.len() {
                        if sel.try_select(&inside.items[i]) {
                            let new = f(sim, inside.items[i].clone());
                            n += inside.set(i, new) as i32;
                        }
                    }
                });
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

/// A slot source as it stands in a data pack: written out, an id or several of them (`group`).
/// (Commands and files are checked before: `loot_format::slot_source`.)
fn slot_source(v: &Value, depth: u8) -> SlotSrc {
    let nested = |v: &Value| slot_source(v, depth + 1);
    match v {
        // (One that names itself has no slots.)
        _ if depth > 64 => SlotSrc::Empty,
        Value::Array(l) => SlotSrc::Group(l.iter().map(nested).collect()),
        Value::String(tag) if tag.starts_with('#') => SlotSrc::Group(crate::game::predicate::tag_members("slot_source", &tag[1..]).unwrap_or_default().into_iter().map(|id| nested(&Value::String(id))).collect()),
        Value::String(id) => loot::file("slot_source", id).map_or(SlotSrc::Empty, |v| nested(&v)),
        v => {
            let inner = || Box::new(nested(&v["slot_source"]));
            match v["type"].as_str().map(|t| t.strip_prefix("minecraft:").unwrap_or(t)) {
                Some("slot_range") => {
                    let of = match v["source"].as_str() {
                        None | Some("container") => SlotsOf::Container,
                        Some("block_entity") => SlotsOf::Block,
                        Some(who) => match Target::named(who) {
                            Some(who) => SlotsOf::Entity(who),
                            None => return SlotSrc::Empty,
                        },
                    };
                    SlotSrc::Range(of, v["slots"].as_str().and_then(crate::command::args::slot_range).unwrap_or_default())
                }
                Some("group") => match nested(&v["terms"]) {
                    g @ SlotSrc::Group(_) => g,
                    one => SlotSrc::Group(vec![one]),
                },
                Some("filtered") => SlotSrc::Filtered(inner(), v["item_filter"].clone()),
                Some("limit_slots") => SlotSrc::Limit(inner(), v["limit"].as_i64().unwrap_or(0) as i32),
                Some("contents") => match v["component"].as_str().and_then(Holds::named) {
                    Some(holds) => SlotSrc::Contents(inner(), holds),
                    None => SlotSrc::Empty,
                },
                _ => SlotSrc::Empty,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::redstone_tests::sim;
    use super::*;

    fn run(s: &mut Sim, line: &str) -> String {
        s.console_command(line, false).join("\n")
    }

    #[test]
    fn item_reaches_what_mobs_and_vehicles_carry() {
        let mut s = sim("item-carried");
        for (mob, extra, slot, what) in [
            ("chest_minecart", "", "container.26", "Items"),
            ("hopper_minecart", "", "container.4", "Items"),
            ("oak_chest_boat", "", "container.0", "Items"),
            ("donkey", "Tame:1b,ChestedHorse:1b", "horse.14", "Items"),
            ("villager", "", "mob.inventory.7", "Inventory"),
            ("piglin", "", "mob.inventory.0", "Inventory"),
            ("pillager", "", "mob.inventory.4", "Inventory"),
            ("arrow", "", "contents", "item"),
            ("fireball", "", "contents", "Item"),
        ] {
            run(&mut s, "kill @e");
            run(&mut s, &format!("summon {mob} 2 -60 2 {{NoAI:1b,{extra}}}"));
            assert!(run(&mut s, &format!("item replace entity @e[type={mob}] {slot} with dirt")).starts_with("Replaced 1 slot"), "{mob}");
            assert!(run(&mut s, &format!("data get entity @e[type={mob},limit=1] {what}")).contains("minecraft:dirt"), "{mob}");
            assert!(run(&mut s, &format!("execute if items entity @e[type={mob}] {slot} dirt")).starts_with("Test passed"), "{mob}");
        }
        run(&mut s, "summon donkey 2 -60 2 {NoAI:1b,Tame:1b}");
        assert!(run(&mut s, "item replace entity @e[type=donkey] horse.0 with dirt").contains("horse.0"), "it carries no chest");
        assert!(run(&mut s, "item replace entity @e[type=donkey] horse.chest with chest").starts_with("Replaced 1 slot"));
        assert!(run(&mut s, "item replace entity @e[type=donkey] horse.0 with dirt").starts_with("Replaced 1 slot"));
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

    /// `TransientCraftingContainer.setItem` tells the inventory screen: what a command puts into the
    /// small grid makes something at once. `/clear` takes the grid but neither takes nor counts what
    /// it makes, which goes with it.
    #[test]
    fn commands_reach_the_small_grid() {
        use super::super::super::{Edition, ToGame};
        use crate::game::inventory::{CRAFT, RESULT};
        use std::sync::Arc;
        let mut t = sim("command-grid");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (reply, mut got) = tokio::sync::oneshot::channel();
        t.handle(ToGame::Join { uuid: uuid::Uuid::from_u128(7), name: "Crafter".into(), edition: Edition::Java, properties: Arc::new([]), bedrock: None, skin: None, ip: None, saved: None, resume: None, tx: tx.into(), reply });
        let id = got.try_recv().unwrap().unwrap_or_else(|e| panic!("{}", e.to_plain())).id;
        let made = |t: &Sim| (t.players[&id].inv.slots[RESULT].count, t.players[&id].inv.slots[CRAFT + 2].count);
        run(&mut t, "item replace entity Crafter player.crafting.2 with oak_log");
        assert_eq!(made(&t), (4, 1), "one log makes four planks");
        let said = run(&mut t, "clear Crafter");
        assert!(said.contains(" 1 item"), "{said}");
        assert_eq!(made(&t), (0, 0));
        run(&mut t, "gamerule limited_crafting true");
        run(&mut t, "item replace entity Crafter player.crafting.2 with oak_log");
        assert_eq!(made(&t), (0, 1), "a recipe nobody has shown them");
    }
}
