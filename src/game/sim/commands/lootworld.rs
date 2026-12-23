//! Loot tables and item modifiers of data packs in the world: what a roll knows of the entities,
//! blocks, scores and data around it (`loot::World`), and rolls that are made with all of it.

use super::predicate::{LootCtx, get_float, get_int, loot_entity};
use super::*;
use crate::command::args::stored_path;
use crate::command::reader::Reader;
use crate::game::loot::{self, ExploreMap};
use crate::game::mob::from_item;
use crate::game::predicate::{self, Target, json_tag};
use crate::nbt::{Compound, Tag};
use serde_json::Value;
use std::cell::RefCell;

struct LootWorld<'a> {
    sim: RefCell<&'a mut Sim>,
    at: LootCtx,
}

impl LootWorld<'_> {
    /// The entity that has a part in the roll ("this", "attacker"...).
    fn who(&self, of: &str) -> Option<i32> {
        loot_entity(Some(&**self.sim.borrow()), Target::named(of)?, &self.at)
    }
}

impl loot::World for LootWorld<'_> {
    fn holds(&self, condition: &Value) -> bool {
        predicate::condition(&json_tag(condition)).is_ok_and(|c| self.sim.borrow().test_cond(&c, &self.at, 0))
    }

    fn int(&self, provider: &Value) -> i32 {
        predicate::int_provider(&json_tag(provider)).map_or(0, |p| self.sim.borrow().get_int(&p, &self.at, 0))
    }

    fn float(&self, provider: &Value) -> f32 {
        predicate::float_provider(&json_tag(provider)).map_or(0.0, |p| self.sim.borrow().get_float(&p, &self.at, 0))
    }

    fn attackers_level(&self, enchantment: &str) -> i32 {
        self.who("attacker").map_or(0, |id| self.sim.borrow().worn_level(id, enchantment))
    }

    fn slots(&self, source: &Value) -> Vec<ItemStack> {
        self.sim.borrow_mut().loot_slots(source, &self.at)
    }

    fn name_of(&self, of: &str) -> Option<Option<Tag>> {
        let id = self.who(of)?;
        Some(self.sim.borrow().ent_nbt(id)?.get("CustomName").cloned())
    }

    fn profile_of(&self, of: &str) -> Option<Tag> {
        let id = self.who(of)?;
        let sim = self.sim.borrow();
        let p = &sim.players.get(&id)?.snap;
        Some(profiling::profile_tag(p.uuid, &p.name, &p.properties))
    }

    fn data(&self, source: &Value) -> Option<Tag> {
        let of = match source {
            Value::String(of) => of.as_str(),
            // `StorageNbtProvider`
            o if o["target"].is_null() => return Some(self.sim.borrow().cmd.storage.get(o["source"].as_str()?).clone()),
            o => o["target"].as_str()?,
        };
        let data = match of {
            "block_entity" => match &self.at.block_entity {
                Some(given) => given.clone().map(|c| self.sim.borrow().block_entity_as_saved(c, self.at.block.map_or(0, |b| b.0))),
                None => self.sim.borrow_mut().block_entity_data(self.at.block?.1),
            },
            of => {
                let id = self.who(of)?;
                self.sim.borrow().ent_compare_nbt(id)
            }
        };
        data.map(Tag::Compound)
    }

    fn components(&self, of: &str) -> Option<Vec<(String, Tag)>> {
        let id = self.who(of)?;
        Some(self.sim.borrow().entity_components(id).into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    fn fill_in(&self, text: Tag, of: &str) -> Tag {
        let Some(id) = self.who(of) else { return text };
        let mut sim = self.sim.borrow_mut();
        let Some(e) = sim.ent(id) else { return text };
        // `Entity.createCommandSourceStackForNameResolution`, with a game master's rights.
        let src = Source { origin: Origin::Quiet, level: 2, entity: Some(id), pos: e.pos, rot: e.rot, eyes: false, silent: true, stores: Vec::new(), forked: false, returning: false, dim: sim.dim() };
        // A text that cannot be resolved stays as it was written.
        sim.resolve_text(&Text(text.clone()), &src, Some(id), 0).map_or(text, |t| t.0)
    }
}

impl Sim {
    /// What a command has to offer to loot tables and item modifiers: its place and entity.
    pub(super) fn command_loot(&self, src: &Source) -> LootCtx {
        LootCtx { this: src.entity, origin: Some(src.pos), random: self.sequences.dice(), ..Default::default() }
    }

    /// Roll a loot table or use an item modifier with everything it may ask of the world.
    pub(in crate::game::sim) fn with_loot<T>(&mut self, at: LootCtx, f: impl FnOnce(&loot::Ctx) -> T) -> T {
        let block_entity = at.block_entity.clone().unwrap_or_else(|| {
            let (state, [x, y, z]) = at.block?;
            if !registry().info(state).has(flag::BLOCK_ENTITY) {
                return None;
            }
            self.block_entity_data([x, y, z])?;
            self.world.block_entity(x, y, z)
        });
        let world = LootWorld { sim: RefCell::new(self), at };
        let explore = |map: &ExploreMap| world.sim.borrow_mut().explore_map(map);
        let at = &world.at;
        f(&loot::Ctx {
            tool: at.tool.as_ref(),
            block_state: at.block.map(|b| b.0),
            explosion_radius: at.explosion,
            killed_by_player: at.killer.is_some(),
            origin: at.origin,
            block_entity: block_entity.as_ref(),
            damage: at.damage.map(|d| d.kind),
            luck: at.luck,
            additional_cost: at.additional_cost,
            explore: Some(&explore),
            random: at.random.clone(),
            world: Some(&world),
            ..Default::default()
        })
    }

    /// Roll one of the game's loot tables (`at.random` is the world's dice where it says nothing
    /// else).
    pub(in crate::game::sim) fn roll_loot(&mut self, table: &str, at: LootCtx) -> Vec<ItemStack> {
        self.with_loot(at, |ctx| loot::roll(table, ctx))
    }

    /// `Block.getDrops`: what a block drops that `by` broke with `tool` (nobody, with nothing in
    /// hand, where a block breaks on its own). `taken`: its block entity where that is out of the
    /// world by now.
    pub(in crate::game::sim) fn block_loot(&mut self, state: u16, p: [i32; 3], by: Option<i32>, tool: ItemStack, explosion: Option<f32>, taken: Option<Option<Compound>>) -> Vec<ItemStack> {
        // A block that a piston moves drops what it is (`MovingPistonBlock.getDrops`).
        let state = self.moved_block(state, p);
        let table = crate::data::items::block_extra(registry().block_index(state)).loot;
        if table.is_empty() {
            return Vec::new();
        }
        let origin = Some(p.map(|v| v as f64 + 0.5));
        self.roll_loot(table, LootCtx { this: by, origin, block: Some((state, p)), tool: Some(tool), explosion, block_entity: taken, random: self.sequences.dice(), ..Default::default() })
    }

    /// `Block.dropFromBlockInteractLootTable`: what comes out of a block that `by` uses.
    pub(in crate::game::sim) fn harvest_loot(&mut self, table: &str, state: u16, p: [i32; 3], tool: Option<&ItemStack>, by: Option<i32>) -> Vec<ItemStack> {
        let origin = Some(p.map(|v| v as f64 + 0.5));
        self.roll_loot(table, LootCtx { origin, block: Some((state, p)), tool: tool.cloned(), interacting: by, random: self.sequences.dice(), ..Default::default() })
    }

    /// The level of an enchantment on what an entity holds and wears, in the slots it works in
    /// (`EnchantmentHelper.getEnchantmentLevel`).
    pub(in crate::game::sim) fn worn_level(&self, id: i32, enchantment: &str) -> i32 {
        let slots = crate::game::enchant_fx::slots(enchantment);
        let worn = self.equipment_of(id);
        (0..worn.len()).filter(|i| slots & 1 << i != 0).filter_map(|i| worn[i]).map(|s| crate::game::enchant::level(s, enchantment)).max().unwrap_or(0)
    }

    /// The item components an entity has values for (`Entity.get(DataComponentType)`), as they
    /// are written.
    pub(in crate::game::sim) fn entity_components(&self, id: i32) -> Vec<(&'static str, Tag)> {
        let Some(saved) = self.ent_nbt(id) else { return Vec::new() };
        let mut all = from_item::components(self.mob(id).map(|m| m.ty), &saved);
        for (name, v) in &mut all {
            if let Some(as_written) = crate::game::component_format::component(name, v).val {
                *v = as_written;
            }
        }
        all
    }
}

// ---------- without a world ----------

/// The context of a roll that nobody can ask about the world.
fn alone(ctx: &loot::Ctx) -> LootCtx {
    LootCtx { tool: ctx.tool.cloned(), explosion: ctx.explosion_radius, random: ctx.random.clone(), ..Default::default() }
}

/// A number provider worked out where there is no world to ask.
pub(in crate::game) fn loot_float(provider: &Value, ctx: &loot::Ctx) -> f32 {
    predicate::float_provider(&json_tag(provider)).map_or(0.0, |p| get_float(None, &p, &alone(ctx), 0))
}

pub(in crate::game) fn loot_int(provider: &Value, ctx: &loot::Ctx) -> i32 {
    predicate::int_provider(&json_tag(provider)).map_or(0, |p| get_int(None, &p, &alone(ctx), 0))
}

/// `CopyCustomDataFunction`: parts of some data put into the data of an item. None if nothing of
/// it was there.
pub(in crate::game) fn copy_data(target: Compound, from: &Tag, ops: &[Value]) -> Option<Compound> {
    let mut to = Tag::Compound(target);
    let mut found = false;
    for op in ops {
        let path = |k: &str| stored_path(&mut Reader::new(op[k].as_str().unwrap_or(""))).ok();
        let (Some(source), Some(target)) = (path("source"), path("target").filter(|p| !p.nodes.is_empty())) else { continue };
        let Ok(parts) = data::path_get_checked(&source, from) else { continue };
        let parts: Vec<Tag> = parts.into_iter().map(std::borrow::Cow::into_owned).collect();
        let Some(last) = parts.last() else { continue };
        found = true;
        // (What a path cannot be put to is left out.)
        let _ = match op["op"].as_str() {
            Some("append") => data::path_append(&target, &mut to, &parts),
            Some("merge") => data::path_merge(&target, &mut to, &parts),
            _ => data::path_set(&target, &mut to, last.clone()),
        };
    }
    match to {
        Tag::Compound(c) if found => Some(c),
        _ => None,
    }
}
