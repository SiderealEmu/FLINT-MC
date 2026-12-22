//! The loot tables of data packs and plugins that mobs roll (mob/drops.rs), with everything such
//! a table may ask of the world.

use super::*;
use crate::game::mob::drops::{About, Roll};

impl Sim {
    /// What a mob gets out of a table that it could not roll by itself.
    pub(super) fn mob_loot(&mut self, r: &Roll) -> Vec<ItemStack> {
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
                let player = killer.and_then(|id| self.players.get(&id));
                let luck = player.map_or(0.0, |p| p.attr(super::attribute::LUCK) as f32);
                LootCtx { damage: Some(*damage), killer: player.and(*killer), luck, random: self.sequences.seeded(*seed), ..at }
            }
        };
        self.roll_loot(&r.table, at)
    }
}
