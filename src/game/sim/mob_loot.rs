//! The loot tables of data packs and plugins that mobs roll (mob/drops.rs), with everything such
//! a table may ask of the world.

use super::*;
use crate::game::mob::drops::{About, Roll};

impl Sim {
    /// What a mob gets out of a table that it could not roll by itself.
    pub(super) fn mob_loot(&mut self, r: &Roll) -> Vec<ItemStack> {
        if let About::Death { killer: Some(u), .. } = r.about {
            self.reach_player(u);
        }
        let Some(m) = self.mobs.list.get(&r.id) else { return Vec::new() };
        let me = Some(r.id);
        let at = LootCtx { this: me, origin: Some(m.pos), random: self.sequences.dice(), ..Default::default() };
        let at = match &r.about {
            About::Gift => at,
            About::Barter => LootCtx { origin: None, ..at },
            About::Shearing(tool) => LootCtx { tool: Some(tool.clone()), ..at },
            About::Interact { tool, by } => LootCtx { this: None, origin: None, target: me, interacting: *by, tool: Some(tool.clone()), ..at },
            About::Held(state, tool) => {
                let block = Some((*state, m.pos.map(|v| v.floor() as i32)));
                LootCtx { block, block_entity: Some(None), tool: Some(tool.clone()), ..at }
            }
            About::Death { damage, killer, seed } => {
                let killer = killer.and_then(|u| self.body_by_uuid(u));
                let luck = killer.and_then(|id| self.players.get(&id)).map_or(0.0, |p| p.attr(super::attribute::LUCK) as f32);
                LootCtx { damage: Some(*damage), killer, luck, random: self.sequences.seeded(*seed), ..at }
            }
        };
        self.roll_loot(&r.table, at)
    }

    /// What a dying player leaves besides their things: what a data pack's loot table for
    /// players says. Vanilla itself has none. (`LivingEntity.dropFromLootTable`.)
    pub(super) fn player_loot(&mut self, id: i32, damage: &mob::Damage) {
        const TABLE: &str = "entities/player";
        if !self.rules.bool("mob_drops") || !crate::game::loot::exists("loot_table", TABLE) {
            return;
        }
        let Some(p) = self.players.get(&id).filter(|p| p.gamemode != 3) else { return };
        let pos = p.feet();
        let killer = p.hurt_by_player.filter(|by| by.1 > 0).and_then(|by| self.players.get(&self.body_by_uuid(by.0)?));
        let luck = killer.map_or(0.0, |p| p.attr(super::attribute::LUCK) as f32);
        let at = LootCtx { this: Some(id), origin: Some(pos), damage: Some(*damage), killer: killer.map(|p| p.snap.id), luck, random: self.sequences.dice(), ..Default::default() };
        for stack in self.roll_loot(TABLE, at) {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
        }
    }
}
