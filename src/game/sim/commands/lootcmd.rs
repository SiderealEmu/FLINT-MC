//! `/loot` (vanilla `LootCommand`): drops from a loot table, a fishing roll, a killed entity's
//! table or a mined block, given to players, inserted into or put in the slots of a container
//! or entity, or spawned as items.

use super::*;
use crate::command::args::IdOrInline;
use crate::data::{blocks, items};
use crate::game::item::ItemStack;
use crate::game::loot;
use crate::game::mob::kinds::raider;
use crate::game::mob::{MobType, combat};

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
                        let left = p.inv.add(d.clone());
                        if left.count < d.count {
                            used.track(d);
                        }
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
                        let s = drops.get(i as usize).cloned().unwrap_or_default();
                        if self.container_put(pos, start + i, s.clone()) {
                            used.track(&s);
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
        let msg = match (&used.first, used.count, &table) {
            (Some(s), 1, Some(tb)) => Text::tr("commands.drop.success.single_with_table", vec![t(s.count), self.item_display(s), t(tb)]),
            (Some(s), 1, None) => Text::tr("commands.drop.success.single", vec![t(s.count), self.item_display(s)]),
            (_, n, Some(tb)) => Text::tr("commands.drop.success.multiple_with_table", vec![t(n), t(tb)]),
            (_, n, None) => Text::tr("commands.drop.success.multiple", vec![t(n)]),
        };
        self.ok(src, msg, false);
        Ok(used.count)
    }

    /// `loot <loot_table>` (chest context) or `fish <loot_table> <pos> [tool]` (fishing).
    fn roll_loot_arg(&mut self, a: &Args, src: &Source, fishing: bool) -> CResult<Vec<ItemStack>> {
        let tool = if fishing { Some(self.loot_tool(a, src)?) } else { None };
        let origin = if fishing {
            let p = self.arg_loaded_pos(a, "pos", src)?;
            [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
        } else {
            src.pos
        };
        let given = if fishing { super::lootctx::FISHING } else { super::lootctx::CHEST };
        match a.get("loot_table") {
            Some(Arg::Inline(IdOrInline::Inline(tag))) => super::lootctx::check("loot_table", &super::packs::tag_to_json(tag), given)?,
            Some(Arg::Inline(IdOrInline::Id(id))) => super::lootctx::check("loot_table", &serde_json::Value::String(id.clone()), given)?,
            _ => {}
        }
        // Explorer maps (`exploration_map`) search for structures and make map data.
        let random = self.sequences.dice();
        let sim = std::cell::RefCell::new(&mut *self);
        let explore = |req: &loot::ExploreMap| sim.borrow_mut().explore_map(req);
        let ctx = loot::Ctx { tool: tool.as_ref(), origin: Some(origin), explore: Some(&explore), random, keep_empty: true, ..Default::default() };
        match a.get("loot_table") {
            Some(Arg::Inline(IdOrInline::Inline(tag))) => Ok(loot::roll_json(&super::packs::tag_to_json(tag), &ctx)),
            Some(Arg::Inline(IdOrInline::Id(id))) if loot::exists("loot_table", id) => Ok(loot::roll(id, &ctx)),
            Some(Arg::Inline(IdOrInline::Id(id))) => Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(id), t("minecraft:loot_table")])),
            _ => Ok(Vec::new()),
        }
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
            if let Some(m) = self.mob(id).filter(|m| m.t.has(MobType::LIVING)) {
                use crate::game::mob::slot;
                return Ok(m.equipment[if off { slot::OFFHAND } else { slot::MAINHAND }].clone());
            }
            return Err(CmdError::tr("commands.drop.no_held_items", vec![self.display_name(id)]));
        }
        Ok(match a.get("tool") {
            Some(Arg::Item(input)) => ItemStack { id: input.id, count: 1, components: input.components.clone().map(Box::new) },
            _ => ItemStack::default(),
        })
    }

    /// `kill <target>`: the entity's loot table, as if killed by magic by the source.
    fn kill_loot(&mut self, target: i32, src: &Source) -> CResult<(Vec<ItemStack>, Option<String>)> {
        let Some(table) = self.mob(target).and_then(|m| m.loot_table()).map(|t| t.strip_prefix("minecraft:").unwrap_or(t).to_string()) else {
            return Err(CmdError::tr("commands.drop.no_loot_table.entity", vec![self.display_name(target)]));
        };
        let killer = src.entity.and_then(|id| match self.players.get(&id) {
            Some(p) => Some(crate::game::sim::mobs::player_ent(p, self.world.game_time())),
            None => self.mob(id).map(crate::game::sim::mobs::mob_ent),
        });
        let by = killer.as_ref().map(combat::attacker_view);
        let this = self.mob(target).map(|m| {
            let raided = m.raider.is_some() && (raider::in_raid(m) || crate::game::mob::raid::raid_at(&self.raid_infos(), m.block_pos()).is_some());
            combat::loot_view(m, m.vehicle.and_then(|v| self.mob(v)).map(|v| v.ty), raided)
        });
        let ctx = loot::Ctx {
            killed_by_player: killer.as_ref().is_some_and(|k| k.player),
            looting: killer.as_ref().map_or(0, |k| k.looting),
            origin: Some(src.pos),
            this: this.as_ref(),
            attacker: by.as_ref(),
            direct: by.as_ref(),
            damage: Some(crate::game::DamageKind::Magic),
            random: self.sequences.dice(),
            keep_empty: true,
            ..Default::default()
        };
        let name = if table.contains(':') { table.clone() } else { format!("minecraft:{table}") };
        Ok((loot::roll(&table, &ctx), Some(name)))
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
        if self.containers.contains_key(&pos) {
            self.store_container(pos, false);
        }
        let be = self.world.block_entity(x, y, z);
        let drops = loot::roll(table, &loot::Ctx { tool: Some(&tool).filter(|t| !t.is_empty()), block_state: Some(state), block_entity: be.as_ref(), random: self.sequences.dice(), keep_empty: true, ..Default::default() });
        Ok((drops, Some(format!("minecraft:{table}"))))
    }

    /// Vanilla `distributeToContainer`: into the first empty slot, merging into matching
    /// stacks on the way. True if anything went in.
    fn distribute(&mut self, pos: [i32; 3], mut s: ItemStack) -> bool {
        let Some(c) = self.containers.get_mut(&pos) else { return false };
        let ty = c.ty;
        let mut changed = false;
        for i in 0..c.items.len() {
            if s.is_empty() {
                break;
            }
            if !can_place(ty, i, &s) {
                continue;
            }
            let cur = &mut c.items[i];
            if cur.is_empty() {
                *cur = s.clone();
                changed = true;
                break;
            }
            if cur.count <= cur.max_stack() && cur.stacks_with(&s) {
                let room = s.max_stack().saturating_sub(cur.count);
                let n = s.count.min(room);
                s.count -= n;
                cur.count += n;
                changed = true;
            }
        }
        if changed {
            c.version = c.version.wrapping_add(1);
        }
        changed
    }

    /// Put a stack in a container slot if the slot takes it (vanilla `canPlaceItem`).
    fn container_put(&mut self, pos: [i32; 3], slot: i32, s: ItemStack) -> bool {
        let Some(c) = self.containers.get_mut(&pos) else { return false };
        let i = slot as usize;
        if i >= c.items.len() || !can_place(c.ty, i, &s) {
            return false;
        }
        c.items[i] = s;
        c.version = c.version.wrapping_add(1);
        true
    }
}

/// Vanilla `Container.canPlaceItem` for the containers Flint keeps: furnace results and the
/// brewing stand's slots take only their items.
fn can_place(ty: &str, slot: usize, s: &ItemStack) -> bool {
    match ty {
        "furnace" | "blast_furnace" | "smoker" => slot != 2,
        "brewing_stand" => match slot {
            3 => s.is_empty() || crate::game::recipe::recipes().brewing_reagents.binary_search(&s.id).is_ok(),
            4 => s.is_empty() || items::item(s.id).name == "blaze_powder",
            _ => s.is_empty() || crate::game::recipe::recipes().brewing_inputs.binary_search(&s.id).is_ok() || matches!(items::item(s.id).name, "glass_bottle"),
        },
        _ => true,
    }
}
