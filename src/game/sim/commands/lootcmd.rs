//! `/loot` (vanilla `LootCommand`): drops from a loot table, a fishing roll, a killed entity's
//! table or a mined block, given to players, inserted into or put in the slots of a container
//! or entity, or spawned as items.

use super::*;
use crate::command::args::IdOrInline;
use crate::data::{blocks, items};
use crate::game::item::ItemStack;
use crate::game::loot;
use crate::game::mob::MobType;
use crate::game::predicate::tag_json;
use super::predicate::LootCtx;
use crate::game::sim::hopper;
use serde_json::Value;

/// Vanilla `CommandResponseTracker<ItemStack>`: the drops used, counted each time.
#[derive(Default)]
struct Used {
    first: Option<ItemStack>,
    count: i32,
}

impl Used {
    fn track(&mut self, s: &ItemStack) {
        self.count += 1;
        if self.count == 1 {
            self.first = Some(s.clone());
        }
    }
}

impl Sim {
    pub(super) fn cmd_loot(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        // The source branch follows the target branch.
        let source = path.iter().skip(1).copied().find(|p| matches!(*p, "fish" | "loot" | "kill" | "mine")).unwrap_or("loot");
        // Vanilla resolves the target's arguments before rolling the loot.
        let (drops, table) = match source {
            "loot" => (self.roll_loot_arg(a, src, false)?, None),
            "fish" => (self.roll_loot_arg(a, src, true)?, None),
            "kill" => {
                let target = self.arg_entity(a, "target", src)?;
                self.in_ent_level(target, |s| s.kill_loot(target, src))?
            }
            _ => self.mine_loot(a, src)?,
        };
        let mut used = Used::default();
        match path.get(1).copied().unwrap_or("") {
            "give" => {
                let players = self.arg_players(a, "players", src)?;
                for d in &drops {
                    for &id in &players {
                        let Some(p) = self.players.get_mut(&id) else { continue };
                        if p.add_item(d.clone()).is_empty() {
                            used.track(d);
                        }
                        self.tell_inventory(id);
                    }
                }
            }
            "insert" => {
                let pos = self.arg_loaded_pos(a, "targetPos", src)?;
                let mut blocks = Vec::new();
                self.item_block_open(pos, false, &mut blocks)?;
                for d in &drops {
                    if self.distribute(pos, d.clone()) {
                        used.track(d);
                    }
                }
                self.item_blocks_done(&blocks);
            }
            "spawn" => {
                let pos = self.arg_pos(a, "targetPos", src)?;
                for d in &drops {
                    if !d.is_empty() {
                        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
                        self.spawn_entity(pos, vel, Body::Item { stack: d.clone(), pickup_delay: 10 });
                    }
                    used.track(d);
                }
            }
            _ => {
                // replace block|entity: slots from `slot` on, `count` of them (default: one per drop).
                let start = match a.get("slot") {
                    Some(Arg::Slots(v)) => v.first().copied().unwrap_or(0),
                    _ => 0,
                };
                let count = a.int("count").unwrap_or(drops.len() as i32);
                if path.get(2) == Some(&"block") {
                    let pos = self.arg_loaded_pos(a, "targetPos", src)?;
                    let mut blocks = Vec::new();
                    self.item_block_open(pos, false, &mut blocks)?;
                    let size = self.containers.get(&pos).map_or(0, |c| c.items.len() as i32);
                    if !(0..size).contains(&start) {
                        self.item_blocks_done(&blocks);
                        return Err(CmdError::tr("commands.item.target.no_such_slot", vec![t(start)]));
                    }
                    for i in 0..count {
                        let (s, slot) = (drops.get(i as usize).cloned().unwrap_or_default(), start + i);
                        let put = if slot < size { self.container_put(pos, slot, s.clone()) } else { self.put_past_the_end(pos, &s) };
                        match put {
                            Some(true) => used.track(&s),
                            Some(false) => {}
                            None => {
                                self.item_blocks_done(&blocks);
                                self.break_chain(&format!("Index {slot} out of bounds for length {size}"));
                                return Ok(0);
                            }
                        }
                    }
                    self.item_blocks_done(&blocks);
                } else {
                    for id in self.arg_entities(a, "entities", src)? {
                        self.enter_ent(id);
                        for i in 0..count {
                            let s = drops.get(i as usize).cloned().unwrap_or_default();
                            if self.entity_slot(id, start + i).is_some() && self.set_entity_slot(id, start + i, s.clone()) {
                                used.track(&s);
                            }
                        }
                    }
                    self.enter(src.dim);
                }
            }
        }
        if src.silent {
            return Ok(used.count);
        }
        let msg = match (&used.first, used.count, &table) {
            (Some(s), 1, Some(tb)) => Text::tr("commands.drop.success.single_with_table", vec![t(s.count), self.item_display(s), t(tb)]),
            (Some(s), 1, None) => Text::tr("commands.drop.success.single", vec![t(s.count), self.item_display(s)]),
            (_, n, Some(tb)) => Text::tr("commands.drop.success.multiple_with_table", vec![t(n), t(tb)]),
            (_, n, None) => Text::tr("commands.drop.success.multiple", vec![t(n)]),
        };
        ok!(self, src, msg, false);
        Ok(used.count)
    }

    /// `loot <loot_table>` (chest context) or `fish <loot_table> <pos> [tool]` (fishing).
    fn roll_loot_arg(&mut self, a: &Args, src: &Source, fishing: bool) -> CResult<Vec<ItemStack>> {
        let origin = if fishing {
            let p = self.arg_loaded_pos(a, "pos", src)?;
            [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
        } else {
            src.pos
        };
        let tool = if fishing { Some(self.loot_tool(a, src)?) } else { None };
        let table = match a.get("loot_table") {
            Some(Arg::Inline(IdOrInline::Inline(tag))) => tag_json(tag),
            Some(Arg::Inline(IdOrInline::Id(id))) => Value::String(id.clone()),
            _ => return Ok(Vec::new()),
        };
        let at = LootCtx { tool, origin: Some(origin), ..self.command_loot(src) };
        Ok(self.with_loot(at, |ctx| {
            let ctx = &loot::Ctx { keep_empty: true, ..ctx.clone() };
            match &table {
                Value::String(id) => loot::roll(id, ctx),
                table => loot::roll_json(table, ctx),
            }
        }))
    }

    /// The tool a `fish`/`mine` source uses: an item, the source's main or off hand, or none.
    fn loot_tool(&self, a: &Args, src: &Source) -> CResult<ItemStack> {
        let path = a.path();
        let hand = if path.contains(&"mainhand") {
            Some(false)
        } else if path.contains(&"offhand") {
            Some(true)
        } else {
            None
        };
        if let Some(off) = hand {
            let id = self.source_entity(src)?;
            if let Some(p) = self.players.get(&id) {
                return Ok(if off { p.inv.slots[crate::game::inventory::OFFHAND].clone() } else { p.inv.held().clone() });
            }
            if let Some(m) = self.mob_anywhere(id).filter(|m| m.t.has(MobType::LIVING)) {
                use crate::game::mob::slot;
                return Ok(m.equipment[if off { slot::OFFHAND } else { slot::MAINHAND }].clone());
            }
            return Err(CmdError::tr("commands.drop.no_held_items", vec![self.display_name(id)]));
        }
        Ok(match a.get("tool") {
            Some(Arg::Item(input)) => input.stack(1)?,
            _ => ItemStack::default(),
        })
    }

    /// `kill <target>`: the entity's loot table, as if killed by magic by the source.
    fn kill_loot(&mut self, target: i32, src: &Source) -> CResult<(Vec<ItemStack>, Option<String>)> {
        let player = self.players.contains_key(&target).then_some("entities/player");
        let Some(table) = player.or_else(|| self.mob_anywhere(target).and_then(|m| m.loot_table())).map(|t| t.strip_prefix("minecraft:").unwrap_or(t).to_string()) else {
            return Err(CmdError::tr("commands.drop.no_loot_table.entity", vec![self.display_name(target)]));
        };
        let at = LootCtx {
            this: Some(target),
            attacker: src.entity,
            direct: src.entity,
            killer: src.entity.filter(|id| self.players.contains_key(id)),
            damage: Some(crate::game::mob::Damage::of(crate::game::DamageKind::Magic)),
            ..self.command_loot(src)
        };
        let drops = self.with_loot(at, |ctx| loot::roll(&table, &loot::Ctx { keep_empty: true, ..ctx.clone() }));
        let name = if table.contains(':') { table } else { format!("minecraft:{table}") };
        Ok((drops, Some(name)))
    }

    /// `mine <pos> [tool]`: what the block would drop.
    fn mine_loot(&mut self, a: &Args, src: &Source) -> CResult<(Vec<ItemStack>, Option<String>)> {
        let pos = self.arg_loaded_pos(a, "pos", src)?;
        let tool = self.loot_tool(a, src)?;
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let reg = blocks::registry();
        let table = items::block_extra(reg.block_index(state)).loot;
        if table.is_empty() {
            let name = Text::tr(&format!("block.minecraft.{}", reg.block_of(state).name), vec![]);
            return Err(CmdError::tr("commands.drop.no_loot_table.block", vec![name]));
        }
        let origin = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        let at = LootCtx { origin: Some(origin), block: Some((state, pos)), tool: Some(tool), ..self.command_loot(src) };
        let drops = self.with_loot(at, |ctx| loot::roll(table, &loot::Ctx { keep_empty: true, ..ctx.clone() }));
        Ok((drops, (!src.silent).then(|| format!("minecraft:{table}"))))
    }

    /// Vanilla `distributeToContainer`: into the first empty slot, merging into matching
    /// stacks on the way. True if anything went in.
    fn distribute(&mut self, pos: [i32; 3], mut s: ItemStack) -> bool {
        let mut changed = false;
        for i in 0..self.containers.get(&pos).map_or(0, |c| c.items.len()) {
            if s.is_empty() {
                break;
            }
            let Some(c) = self.containers.get_mut(&pos).filter(|c| hopper::takes(c, i, &s)) else { continue };
            let cur = &mut c.items[i];
            if cur.is_empty() {
                self.block_slot_set(pos, i as i32, s);
                return true;
            }
            if cur.count <= cur.max_stack() && cur.stacks_with(&s) {
                let n = s.count.min(s.max_stack().saturating_sub(cur.count));
                s.count -= n;
                cur.count += n;
                c.version = c.version.wrapping_add(1);
                changed = true;
            }
        }
        changed
    }

    /// Put a stack in a container slot if the slot takes it (vanilla `canPlaceItem`).
    fn container_put(&mut self, pos: [i32; 3], slot: i32, s: ItemStack) -> Option<bool> {
        let takes = self.containers.get(&pos).is_some_and(|c| hopper::takes(c, slot as usize, &s));
        Some(takes && self.block_slot_set(pos, slot, s))
    }

    /// The same for a slot after a container's last one, where vanilla does not stop. What has
    /// one slot loses the stack and says it took it; others say no to some items, and all else
    /// is an error that ends every command under way (None).
    fn put_past_the_end(&self, pos: [i32; 3], s: &ItemStack) -> Option<bool> {
        match self.containers.get(&pos)?.ty {
            "decorated_pot" => Some(true),
            "jukebox" => Some(crate::game::blockfx::tables::song_of(s).is_some()),
            "chiseled_bookshelf" if !crate::game::sim::bookshelf::is_book(s) => Some(false),
            "brewing_stand" if !crate::game::machine::is_potion_input(s) => Some(false),
            "shulker_box" if s.info().name.ends_with("shulker_box") => Some(false),
            // A plugin's own.
            ty if blocks::holds(ty).is_some() => Some(false),
            _ => None,
        }
    }
}
