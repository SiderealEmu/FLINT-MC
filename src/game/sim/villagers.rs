//! What villagers do to blocks (mob/brain/village.rs decides, this applies): farmers
//! planting crops and using composters.

use super::update::P;
use super::*;
use crate::game::blockfx::tables::compost_chance;
use crate::game::mob::kinds::villager;

/// `WorkAtComposter.COMPOSTABLE_ITEMS`.
const COMPOSTABLE: [&str; 2] = ["wheat_seeds", "beetroot_seeds"];

impl Sim {
    /// `BellBlockEntity.updateEntities` when a bell rings: every living mob within 32
    /// blocks of its middle hears it (HEARD_BELL_TIME), so villagers run to hide. (Vanilla
    /// reuses the list of mobs near the bell for 60 ticks after a ring; here each ring
    /// looks again.)
    pub(super) fn bell_heard(&mut self, p: P) {
        let now = self.world.game_time() as i64;
        for m in self.mobs.list.values_mut() {
            if m.alive() && !m.removed && crate::game::mob::brain::tasks::closer_to_center(p, m.pos, 32.0) {
                m.ai.mind.set(crate::game::mob::brain::Mem::HeardBellTime, crate::game::mob::brain::Val::Long(now));
            }
        }
    }

    /// The end of `VillagerMakeLove` (`Action::VillagerBirth`): both villagers eat
    /// (`eatAndDigestFood`), then `tryToGiveBirth` with the bed the first one found. The
    /// bed is claimed here, as vanilla's `poiManager.take` claims it, so two couples in one
    /// tick never share a bed: the second couple looks angry, as with no bed at all. With
    /// the bed, both parents wait five minutes before the next baby, and a baby with no job
    /// appears where the first parent stood, hearts around it, the bed remembered as its
    /// HOME. Vanilla makes the partner eat and wait at once, so a partner that already had
    /// a baby this tick (both ending their courtship together) has none again.
    pub(super) fn villager_birth(&mut self, id: i32, partner: i32, bed: Option<P>, ty: i32, pos: [f64; 3], more: &mut Vec<crate::game::mob::Action>) {
        let ready = |s: &Self, id: i32| s.mobs.list.get(&id).is_some_and(|m| m.alive() && villager::can_breed(m));
        if !ready(self, id) || !ready(self, partner) {
            return;
        }
        for parent in [id, partner] {
            if let Some(m) = self.mobs.list.get_mut(&parent) {
                villager::eat_and_digest_food(m);
            }
        }
        let poi = &mut self.mobs.poi;
        let Some(bed) = bed.filter(|&b| poi.kind_at(b) == Some(crate::game::mob::poi::Kind::Home) && poi.acquire(b)) else {
            more.push(crate::game::mob::Action::EntityEvent { id: partner, event: 13 });
            more.push(crate::game::mob::Action::EntityEvent { id, event: 13 });
            return;
        };
        for parent in [id, partner] {
            if let Some(m) = self.mobs.list.get_mut(&parent) {
                m.set_baby_age(6000);
            }
        }
        let mut child = villager::baby(ty, pos);
        child.set_baby_age(-24000);
        child.old_pos = pos;
        child.yaw = 0.0;
        child.old_yaw = 0.0;
        child.pitch = 0.0;
        let dim: std::sync::Arc<str> = self.dim().key().into();
        child.ai.mind.set(crate::game::mob::brain::Mem::Home, crate::game::mob::brain::Val::Global(dim, bed));
        let child = self.add_mob(child);
        more.push(crate::game::mob::Action::EntityEvent { id: child, event: 12 });
    }

    /// `HarvestFarmland`'s planting: the crop goes in with a place game event and the
    /// planting sound (Java's `item.crop.plant` at the block's corner; Bedrock places the
    /// block with its own sound).
    pub(super) fn mob_plant(&mut self, by: i32, pos: P, state: u16) {
        if !crate::data::behavior::air(self.bs(pos)) {
            return;
        }
        self.set_and_update(pos, state);
        self.game_event_at(GameEvent::BlockPlace, pos, GameCtx::by_block(Some(by), state));
        let corner = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
        self.broadcast_near(corner, 16.0, Event::Sound { java: "item.crop.plant", bedrock: "", pos: corner, volume: 1.0, pitch: 1.0 });
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "place", extra: -1, state, entity: "" });
    }

    /// `WorkAtComposter.compostItems`: a ripe composter is emptied first (its bone meal pops
    /// out); then up to 20 seeds go in, never leaving the villager fewer than 10 of a kind
    /// (counted over its slots from the last), until the composter is full.
    pub(super) fn villager_compost(&mut self, id: i32, pos: P) {
        let mut state = self.bs(pos);
        if registry().block_of(state).name != "composter" {
            return;
        }
        let Some(mut inv) = self.mobs.list.get(&id).and_then(|m| villager::state(m)).map(|s| s.inventory.clone()) else { return };
        let fill = |s: u16| registry().prop(s, "level").and_then(|l| l.parse::<i32>().ok()).unwrap_or(0);
        if fill(state) == 8 {
            self.composter_extract(pos, state, id);
            state = self.bs(pos);
        }
        let before = state;
        let mut left = 20;
        let mut seen = [0i32; COMPOSTABLE.len()];
        'slots: for i in (0..inv.len()).rev() {
            if left <= 0 {
                break;
            }
            let stack = &mut inv[i];
            let Some(kind) = (!stack.is_empty()).then(|| COMPOSTABLE.iter().position(|n| *n == stack.info().name)).flatten() else { continue };
            let count = stack.count as i32;
            seen[kind] += count;
            let using = (seen[kind] - 10).min(left).min(count);
            if using <= 0 {
                continue;
            }
            left -= using;
            let chance = compost_chance(stack.id);
            for _ in 0..using {
                // `ComposterBlock.insertItem`.
                if fill(state) < 7 && chance > 0 {
                    state = self.composter_layer(pos, state, chance, Some(id));
                    stack.shrink(1);
                }
                if fill(state) == 7 {
                    break 'slots;
                }
            }
        }
        if let Some(m) = self.mobs.list.get_mut(&id) {
            villager::st(m).inventory = inv;
        }
        self.composter_fill_effects(pos, state != before);
    }
}
