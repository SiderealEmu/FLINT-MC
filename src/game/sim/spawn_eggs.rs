//! Spawn eggs (`SpawnEggItem`): on blocks, on still water, on spawners (spawners.rs) and from
//! dispensers. The mob gets the egg's name, variant components and `entity_data`
//! (mob/from_item.rs); one used on a mob of its kind makes a baby (mob/interact.rs).

use super::*;
use crate::game::inventory;
use crate::game::mob::{self, MobType, SpawnReason, from_item, own};
use crate::game::physics;

const FACES: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

impl Sim {
    /// `EntityType.canSpawn`: in a peaceful world monsters do not come from eggs either.
    fn can_spawn(&self, ty: u16) -> bool {
        self.s.difficulty != 0 || mob::types::get(ty).has(MobType::PEACEFUL)
    }

    /// `EntityType.spawn` from an item: the mob stands in the middle of the block `pos`; with
    /// `drop` it falls from the block's top onto what is in it, with `below` onto what is in
    /// the block under it as well. `user` is the player whose item it is. None: no such mob.
    pub(super) fn spawn_from_egg(&mut self, stack: &ItemStack, pos: [i32; 3], reason: SpawnReason, drop: bool, below: bool, user: Option<i32>) -> Option<i32> {
        let (ty, own) = own::made_by(stack).filter(|&(ty, _)| self.can_spawn(ty))?;
        let mut y = pos[1] as f64;
        if drop {
            let t = mob::types::get(ty);
            y = physics::settled_y(&self.world, pos, t.width as f64, t.height as f64, below);
        }
        let op = user.and_then(|id| self.players.get(&id)).is_some_and(|p| self.cmd.admin.is_op(p.snap.uuid, &p.snap.name));
        let at = [pos[0] as f64 + 0.5, y, pos[2] as f64 + 0.5];
        // Data can name a type that is no mob: a dropped item, an orb, TNT, a falling block.
        let name = mob::types::get(ty).name;
        if matches!(name, "item" | "experience_orb" | "tnt" | "falling_block") {
            let mut data = stack.component("entity_data").and_then(|t| t.as_compound()).cloned().unwrap_or_default();
            data.remove("id");
            if name == "falling_block" && !op {
                data = Default::default();
            }
            return self.summon_simple(name, at, &data);
        }
        let id = self.spawn_mob_with((ty, own), at, reason, Some(fastrand::f32() * 360.0), |mut m| {
            from_item::apply_components(&mut m, stack);
            let mut m = from_item::apply_entity_data(m, stack, op);
            // (`TypedEntityData.loadInto`: its kind at least is read into it, and with that the health
            // it has, which is no more than its most: a horse draws that after it was made.)
            m.set_health(m.health);
            m
        });
        self.spawn_heard(id);
        Some(id)
    }

    /// Bedrock players hear a mob come out of its egg or bucket.
    pub(super) fn spawn_heard(&self, id: i32) {
        if let Some(m) = self.mobs.list.get(&id) {
            self.broadcast(Event::ActorSound { id, pos: m.eye(), name: "spawn", entity: m.t.bedrock });
        }
    }

    /// The player's egg made its mob at `pos`.
    fn egg_used(&mut self, id: i32, slot: usize, pos: [i32; 3]) {
        self.used_stat(id, slot);
        self.game_event_at(GameEvent::EntityPlace, pos, GameCtx::by(id));
        if let Some(p) = self.players.get_mut(&id).filter(|p| p.gamemode != 1) {
            let mut s = p.inv.slots[slot].clone();
            s.shrink(1);
            p.inv.set(slot, s);
        }
        self.swing(id);
    }

    /// `useOn`: the mob stands in the clicked block if that has no collision shape, else in
    /// front of the clicked face.
    pub(super) fn use_spawn_egg(&mut self, id: i32, slot: usize, clicked: [i32; 3], state: u16, face: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let stack = p.inv.slots[slot].clone();
        if !own::hatched_by(&stack).is_some_and(|(ty, _)| self.can_spawn(ty)) || self.egg_on_spawner(id, slot, clicked, state) {
            return;
        }
        let reg = registry();
        let empty = reg.shapes[reg.info(state).shape as usize].is_empty();
        let pos = if empty { clicked } else { [0, 1, 2].map(|a| clicked[a] + FACES[face as usize][a]) };
        if self.spawn_from_egg(&stack, pos, SpawnReason::SpawnItemUse, true, pos != clicked && face == 1, Some(id)).is_some() {
            self.egg_used(id, slot, pos);
        }
    }

    /// `use`: on still water (or lava) in view the mob comes out in it.
    pub(super) fn use_spawn_egg_on_water(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let Some(buckets::Seen { pos, face, .. }) = self.player_sees(p, buckets::Fluids::Sources) else { return };
        if !own::hatched_by(&stack).is_some_and(|(ty, _)| self.can_spawn(ty))
            || !matches!(registry().block_of(self.bs(pos)).name, "water" | "lava")
            || !self.may_interact(id, pos)
            || !self.may_use_on(id, &stack, super::update::rel(pos, face ^ 1))
        {
            return;
        }
        if self.spawn_from_egg(&stack, pos, SpawnReason::SpawnItemUse, false, false, Some(id)).is_some() {
            self.egg_used(id, slot, pos);
        }
    }
}
