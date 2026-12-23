//! What villagers do to blocks and each other (mob/brain/village.rs decides, this
//! applies): farmers planting crops and using composters, babies, bells, iron golems.

use super::update::P;
use super::*;
use crate::game::mob::kinds::villager;

/// `WorkAtComposter.COMPOSTABLE_ITEMS`.
const COMPOSTABLE: [&str; 2] = ["wheat_seeds", "beetroot_seeds"];

impl Sim {
    /// `Villager.spawnGolemIfNeeded`: a villager that wants a golem (slept within a day,
    /// saw none lately) and enough others within 10 blocks that want one too (`needed` of
    /// the first five: 5 after gossip, 3 while panicking) call an iron golem up nearby.
    /// Every villager there then counts as having seen a golem (30 seconds).
    pub(super) fn spawn_golem_if_needed(&mut self, id: i32, needed: usize) {
        use crate::game::mob::brain::{Mem, Val};
        let now = self.world.game_time() as i64;
        let Some(m) = self.mobs.list.get(&id) else { return };
        if !m.alive() || !villager::wants_golem(m, now) {
            return;
        }
        let area = m.bb().inflate(10.0, 10.0, 10.0);
        let start = m.block_pos();
        let near: Vec<i32> =
            self.mobs.list.near(&area).into_iter().filter(|v| v.ty == crate::game::mob::types_gen::id::VILLAGER).map(|v| v.id).collect();
        let agree = near.iter().filter(|v| villager::wants_golem(&self.mobs.list[*v], now)).take(5).count();
        if agree < needed || self.spawn_golem_near(start).is_none() {
            return;
        }
        for v in near {
            if let Some(m) = self.mobs.list.get_mut(&v) {
                m.ai.mind.set_for(Mem::GolemDetectedRecently, Val::Bool(true), 599);
            }
        }
    }

    /// `SpawnUtil.trySpawnMob(IRON_GOLEM, MOB_SUMMONED, pos, 10, 8, 6, LEGACY_IRON_GOLEM,
    /// false)`: ten tries at a random spot up to 8 blocks off, each going down from 6 above
    /// to 6 below for a block the golem may stand on, then the golem's own room check.
    fn spawn_golem_near(&mut self, start: P) -> Option<i32> {
        use crate::game::mob::{Mob, SpawnReason, spawn, types_gen::id};
        for _ in 0..10 {
            let dx = fastrand::i32(-8..=8);
            let dz = fastrand::i32(-8..=8);
            let mut q = [start[0] + dx, start[1] + 6, start[2] + dz];
            if !self.border_contains(self.dim(), q) {
                continue;
            }
            // `moveToPossibleSpawnPosition`.
            let mut above = self.bs(q);
            let mut found = false;
            for _ in -6..=6 {
                q[1] -= 1;
                let cur = self.bs(q);
                if spawn::golem_can_spawn_on(cur, above) {
                    q[1] += 1;
                    found = true;
                    break;
                }
                above = cur;
            }
            if !found {
                continue;
            }
            let mut m = Mob::new(id::IRON_GOLEM, 0, [q[0] as f64 + 0.5, q[1] as f64, q[2] as f64 + 0.5], SpawnReason::MobSummoned);
            let yaw = crate::game::mob::wrap_degrees(fastrand::f32() * 360.0);
            m.yaw = yaw;
            m.head_yaw = yaw;
            m.body_yaw = yaw;
            let env = self.mob_env();
            let scene = self.scene_now();
            let world = self.world.clone();
            let region = crate::game::mob::view::Region::new(&world);
            let mut out = Vec::new();
            let ok = {
                let mut cx = env.cx(&region, &scene, &mut out);
                if spawn::mob_spawn_rules(&m, &cx) && spawn::spawn_obstruction_ok(&m, &cx, Some(&[])) {
                    let b = m.b;
                    b.finalize_spawn(&mut m, &mut cx, &mut spawn::Group::default());
                    crate::game::mob::tick::play_ambient_sound(&mut m, &mut cx);
                    true
                } else {
                    false
                }
            };
            if ok {
                let golem = self.add_mob(m);
                drop(scene);
                self.run_mob_actions(&env, &region, out);
                return Some(golem);
            }
        }
        None
    }

    /// `BellBlockEntity.updateEntities` when a bell rings: the living mobs within 32 blocks
    /// of its middle, of those the bell found about it (`bell_rang`, which keeps its list
    /// for 60 ticks), hear it (HEARD_BELL_TIME), so villagers run to hide.
    pub(super) fn bell_heard(&mut self, p: P) {
        let now = self.world.game_time() as i64;
        for id in self.bell_rang(p) {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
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
                if parent == id {
                    m.rests_on();
                }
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
            for _ in 0..using {
                // `ComposterBlock.insertItem`.
                if fill(state) < 7 && let Some(compost) = stack.compost() {
                    state = self.composter_layer(pos, state, compost, Some(id));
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
