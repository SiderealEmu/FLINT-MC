//! What copper golems do to the world (vanilla `CopperGolem`, `CopperGolemAi`,
//! `TransportItemsBetweenContainers`, `CopperGolemStatueBlock`): finding the next chest,
//! opening it, taking and putting down items, and standing still as statues that players
//! pose and wake. The golem itself is in mob/kinds/copper_golem.rs.

use super::hopper::double_chest_partner;
use super::interact::Use;
use super::update::{NORTH, P, fl, rel};
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::mob::kinds::copper_golem::{self as golem, OPEN_TICK, SOUND_TICK, state};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{SpawnReason, slot};
use crate::nbt::{Compound, Tag};

/// `TRANSPORT_ITEM_HORIZONTAL_SEARCH_RADIUS`, `TRANSPORT_ITEM_VERTICAL_SEARCH_RADIUS`.
const SEARCH: [i32; 2] = [32, 8];
/// `TRANSPORTED_ITEM_MAX_STACK_SIZE`.
const CARRIES: u8 = 16;

const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];

/// The yaw something has that looks the way a block faces (`Direction.toYRot`).
fn yaw_of(facing: Option<u8>) -> f32 {
    match facing {
        Some(4) => 90.0,
        Some(5) => 270.0,
        Some(3) => 0.0,
        _ => 180.0,
    }
}

/// A copper block's name as a kind of golem, statue or chest: its age (0 to 3) and wax.
fn copper_age(name: &str) -> i32 {
    let name = name.strip_prefix("waxed_").unwrap_or(name);
    golem::WEATHER.iter().position(|w| name.starts_with(w)).unwrap_or(0) as i32
}

/// The name of another copper block of the same age and wax (`kind`: `copper_chest`).
fn copper_like(name: &str, kind: &str) -> String {
    let wax = if name.starts_with("waxed_") { "waxed_" } else { "" };
    let age = copper_age(name);
    if age == 0 { format!("{wax}{kind}") } else { format!("{wax}{}_{kind}", golem::WEATHER[age as usize]) }
}

/// `CopperGolemStatueBlockEntity`'s name, kept with the block entity's components.
fn statue_name(be: &Compound) -> Option<Tag> {
    be.compound("components").and_then(|c| c.get("minecraft:custom_name")).cloned()
}

pub(super) fn is_statue(state: u16) -> bool {
    registry().block_of(state).name.ends_with("copper_golem_statue")
}

/// A statue's comparator signal: one more for each pose.
pub(super) fn statue_signal(state: u16) -> i32 {
    POSES.iter().position(|p| kind::value(state, "copper_golem_pose") == Some(p)).unwrap_or(0) as i32 + 1
}

impl Sim {
    /// `ChestBlock.isCatSittingOnChest`.
    pub(super) fn cat_on_chest(&self, [x, y, z]: P) -> bool {
        let above = Aabb { min: [x as f64, y as f64 + 1.0, z as f64], max: [x as f64 + 1.0, y as f64 + 2.0, z as f64 + 1.0] };
        self.mobs.list.values().any(|m| m.ty == ty::CAT && !m.removed && m.in_sitting_pose() && m.bb().intersects(&above))
    }

    /// `ChestBlock.isChestBlockedAt`, for either half of a double chest.
    fn golem_chest_blocked(&self, p: P, other: Option<P>) -> bool {
        [Some(p), other].into_iter().flatten().any(|q| conductor_above(&self.world, q[0], q[1], q[2]) || self.cat_on_chest(q))
    }

    /// `getTransportTarget`: the nearest chest within 32 blocks (8 up and down) the golem
    /// wants and has not been to. The chest that is as near and lies first wins a draw.
    pub(super) fn golem_seeks_chest(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed && m.alive()) else { return };
        let at = m.block_pos();
        let [wide, high] = if m.vehicle.is_some() { [1, 1] } else { SEARCH };
        let dim = self.dim().key();
        let mut found: Vec<(f64, P, u16)> = Vec::new();
        for cx in (at[0] - wide) >> 4..=(at[0] + wide + 1) >> 4 {
            for cz in (at[2] - wide) >> 4..=(at[2] + wide + 1) >> 4 {
                let Some(ch) = self.world.chunk_if_loaded(ChunkPos { x: cx, z: cz }) else { continue };
                for be in ch.block_entities.values() {
                    if !matches!(be.str("id"), Some("minecraft:chest" | "minecraft:trapped_chest" | "chest" | "trapped_chest")) {
                        continue;
                    }
                    let (Some(x), Some(y), Some(z)) = (be.int("x"), be.int("y"), be.int("z")) else { continue };
                    let p = [x as i32, y as i32, z as i32];
                    // `AABB.contains`: the search box ends one block past the golem's own.
                    let inside = |v: i32, c: i32, reach: i32| v >= c - reach && v < c + 1 + reach;
                    if !inside(p[0], at[0], wide) || !inside(p[1], at[1], high) || !inside(p[2], at[2], wide) {
                        continue;
                    }
                    let block = self.bs(p);
                    if golem::wants(m, block) {
                        let d: f64 = (0..3).map(|i| (p[i] as f64 + 0.5 - m.pos[i]).powi(2)).sum();
                        found.push((d, p, block));
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let next = found.into_iter().map(|(_, p, block)| (p, block)).find(|&(p, block)| {
            let other = double_chest_partner(&self.world, p, block);
            let been = golem::been_to(m, dim, p) || other.is_some_and(|q| golem::been_to(m, dim, q));
            !been && !self.golem_chest_locked(p) && !self.golem_chest_blocked(p, other)
        });
        if let Some(m) = self.mobs.list.get_mut(&id) {
            golem::found_chest(m, dim, next.map(|(p, _)| p));
        }
    }

    /// `BaseContainerBlockEntity.isLocked`.
    fn golem_chest_locked(&self, p: P) -> bool {
        match self.containers.get(&p) {
            Some(c) => c.rest.get("lock").is_some(),
            None => self.world.block_entity(p[0], p[1], p[2]).is_some_and(|be| be.get("lock").is_some()),
        }
    }

    /// `onReachedTargetInteraction` and `doReachedTargetInteraction`.
    pub(super) fn golem_at_chest(&mut self, id: i32, pos: P, tick: i32) {
        if tick >= golem::INTERACTION_TICKS {
            self.golem_lets_go(id);
        }
        let state = self.bs(pos);
        let partner = double_chest_partner(&self.world, pos, state);
        if !registry().block_of(state).name.ends_with("chest") || self.golem_chest_blocked(pos, partner) {
            return;
        }
        let Some(inv) = self.hopper_inv(pos) else { return };
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { return };
        let carried = golem::carried(m).clone();
        let at = m.pos;
        let stacks: Vec<ItemStack> = (0..inv.size()).map(|s| self.inv_get(&inv, s)).collect();
        let empty = stacks.iter().all(|s| s.is_empty());
        if tick == OPEN_TICK {
            let what = if carried.is_empty() {
                if empty { state::GETTING_NO_ITEM } else { state::GETTING_ITEM }
            } else if empty || stacks.iter().any(|s| !s.is_empty() && s.id == carried.id) {
                state::DROPPING_ITEM
            } else {
                state::DROPPING_NO_ITEM
            };
            if let Some(m) = self.mobs.list.get_mut(&id) {
                golem::set_state(m, what);
                golem::st(m).opened = Some(pos);
            }
            for p in [Some(pos), partner].into_iter().flatten() {
                self.bx.golem_lids.push((id, p));
                self.lid(p, 1, Some(id));
            }
        } else if tick == SOUND_TICK {
            let java = match self.mobs.list.get(&id).map(|m| golem::doing(m)) {
                Some(state::GETTING_ITEM) => "entity.copper_golem.no_item_get",
                Some(state::GETTING_NO_ITEM) => "entity.copper_golem.no_item_no_get",
                Some(state::DROPPING_ITEM) => "entity.copper_golem.item_drop",
                Some(state::DROPPING_NO_ITEM) => "entity.copper_golem.item_no_drop",
                _ => return,
            };
            // Mojang's Bedrock server leaves these to the client's animation.
            self.sound_at(at, java, "", 1.0, 1.0);
        } else if tick >= golem::INTERACTION_TICKS {
            if carried.is_empty() {
                // `pickupItemFromContainer`: up to 16 of the first stack.
                let Some(s) = stacks.iter().position(|s| !s.is_empty()) else { return };
                let mut left = stacks[s].clone();
                let mut taken = left.clone();
                taken.count = left.count.min(CARRIES as _);
                left.shrink(taken.count);
                self.inv_put(&inv, s, left);
                self.golem_holds(id, taken);
                self.golem_succeeded(id);
            } else if empty || stacks.iter().any(|s| !s.is_empty() && s.id == carried.id) {
                let mut hand = carried;
                for (s, there) in stacks.iter().enumerate() {
                    if there.is_empty() {
                        self.inv_put(&inv, s, std::mem::replace(&mut hand, ItemStack::EMPTY));
                        break;
                    }
                    if there.stacks_with(&hand) && there.count < there.max_stack() {
                        let mut more = there.clone();
                        let n = (there.max_stack() - there.count).min(hand.count);
                        more.count += n;
                        hand.shrink(n);
                        self.inv_put(&inv, s, more);
                        if hand.is_empty() {
                            hand = ItemStack::EMPTY;
                            break;
                        }
                    }
                }
                let done = hand.is_empty();
                self.golem_holds(id, hand);
                if done {
                    self.golem_succeeded(id);
                }
            }
        }
    }

    /// `setItemSlot(MAINHAND)`, and for something it holds `setGuaranteedDrop`.
    fn golem_holds(&mut self, id: i32, stack: ItemStack) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        if !stack.is_empty() {
            m.drop_chances[slot::MAINHAND] = 2.0;
        }
        m.set_item(slot::MAINHAND, stack);
    }

    fn golem_succeeded(&mut self, id: i32) {
        if let Some(m) = self.mobs.list.get_mut(&id) {
            golem::succeeded(m);
        }
    }

    /// `stopOpen`: the lids a golem holds up come down.
    fn golem_lets_go(&mut self, id: i32) {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.bx.golem_lids).into_iter().partition(|l| l.0 == id);
        self.bx.golem_lids = rest;
        for (_, p) in mine {
            self.lid(p, -1, Some(id));
        }
    }

    /// `ContainerOpenersCounter.recheckOpeners`, every 5 ticks: a golem that died, left or
    /// was startled no longer holds its chest open.
    pub(super) fn golem_lids_tick(&mut self) {
        let mut gone: Vec<i32> = Vec::new();
        for &(id, p) in &self.bx.golem_lids {
            let holds = self.mobs.list.get(&id).filter(|m| !m.removed && m.alive()).and_then(|m| golem::state(m)).and_then(|s| s.opened);
            if !holds.is_some_and(|q| q == p || self.bx.golem_lids.contains(&(id, q))) && !gone.contains(&id) {
                gone.push(id);
            }
        }
        for id in gone {
            self.golem_lets_go(id);
        }
    }

    // ----- statues -----

    /// `CopperGolem.turnToStatue`: where, when it did.
    pub(super) fn golem_becomes_statue(&mut self, id: i32) -> Option<P> {
        let m = self.mobs.list.get_mut(&id).filter(|m| !m.removed && m.alive())?;
        let p = m.block_pos();
        let pose = POSES[m.rng.int(POSES.len() as i32) as usize];
        let (at, name) = (m.pos, m.custom_name.clone());
        let facing = ["south", "west", "north", "east"][((m.yaw as f64 / 90.0 + 0.5).floor() as i32 & 3) as usize];
        if !registry().info(self.bs(p)).has(flag::AIR) {
            return None;
        }
        let statue = kind::set_str(kind::set_str(kind::default_state("oxidized_copper_golem_statue"), "copper_golem_pose", pose), "facing", facing);
        self.set_block_flags(p, statue, fl::ALL);
        if !is_statue(self.bs(p)) {
            return None;
        }
        self.name_statue(p, name.as_deref());
        // `dropPreservedEquipment`: what it was sure to drop.
        let m = self.mobs.list.get_mut(&id)?;
        let mut drops = Vec::new();
        for s in 0..slot::COUNT {
            if !m.equipment[s].is_empty() && m.drop_chances[s] > 1.0 {
                drops.push(m.equipment[s].clone());
                m.set_item(s, ItemStack::EMPTY);
            }
        }
        for stack in drops {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(at, vel, Body::Item { stack, pickup_delay: 10 });
        }
        self.golem_lets_go(id);
        let keep_lead = self.rules.bool("entity_drops");
        self.leash_drop(id, keep_lead);
        self.stop_riding(id);
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.removed = true;
        }
        self.sound_at(at, "entity.copper_golem_become_statue", "", 1.0, 1.0);
        Some(p)
    }

    /// `createStatue`: the statue keeps the golem's name.
    fn name_statue(&mut self, p: P, name: Option<&Tag>) {
        let Some(name) = name else { return };
        let mut be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        let mut components = be.compound("components").cloned().unwrap_or_default();
        components.insert("minecraft:custom_name", name.clone());
        be.insert("components", Tag::Compound(components));
        self.world.set_block_entity(p[0], p[1], p[2], "copper_golem_statue", be);
    }

    /// A statue placed from an item with a name.
    pub(super) fn statue_placed(&mut self, p: P, stack: &ItemStack) {
        self.name_statue(p, stack.component("custom_name"));
    }

    /// `CopperGolemStatueBlock.useItemOn`, `WeatheringCopperGolemStatueBlock.useItemOn`: a
    /// click puts it in its next pose; an axe wakes a statue that has neither rust nor wax.
    pub(super) fn statue_use(&mut self, id: i32, slot: usize, p: P, state: u16) -> Use {
        let Some(stack) = self.players.get(&id).map(|pl| pl.inv.slots[slot].clone()) else { return Use::Pass };
        let name = registry().block_of(state).name;
        let waxed = name.starts_with("waxed_");
        if golem::is_axe(&stack) {
            if waxed || copper_age(name) != 0 {
                return Use::Pass;
            }
            if let Some(pl) = self.players.get_mut(&id).filter(|pl| pl.survival_like()) {
                damage_item(pl, slot, 1);
            }
            self.wake_statue(p, state);
            self.broadcast(Event::Swing { id });
            return Use::Done;
        }
        if golem::is_honeycomb(&stack) && !waxed {
            return Use::Pass;
        }
        self.play(p, "entity.copper_golem_become_statue", "", 1.0, 1.0);
        let next = POSES[statue_signal(state) as usize % POSES.len()];
        self.set_block_flags(p, kind::set_str(state, "copper_golem_pose", next), fl::ALL);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by_block(Some(id), state));
        self.broadcast(Event::Swing { id });
        Use::Done
    }

    /// `CopperGolemStatueBlockEntity.removeStatue`.
    fn wake_statue(&mut self, p: P, state: u16) {
        let mut m = mob::Mob::new(ty::COPPER_GOLEM, 0, [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], SpawnReason::Triggered);
        let yaw = yaw_of(kind::get_dir(state, "facing"));
        (m.yaw, m.head_yaw, m.body_yaw, m.pitch) = (yaw, yaw, yaw, 0.0);
        if let Some(name) = self.world.block_entity(p[0], p[1], p[2]).as_ref().and_then(statue_name) {
            m.set_custom_name(Some(Arc::new(name)));
        }
        // Mojang's Bedrock server shows a scrape here.
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 0, bedrock: 2032, data: 0 });
        let id = self.add_mob(m);
        self.golem_spawn_sound(id);
        self.remove_block(p, false);
    }

    /// `playSpawnSound`.
    fn golem_spawn_sound(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        let (pos, entity) = (m.pos, mob::types::get(m.ty).bedrock);
        self.broadcast_near(
            pos,
            16.0,
            Event::MobSound { java: "entity.copper_golem.spawn", bedrock: "spawn", pos, volume: 1.0, pitch: 1.0, source: 6, entity, baby: false, block: 0 },
        );
    }

    // ----- building one -----

    /// `getWeatherStateFromPattern`, `replaceCopperBlockWithChest` and `CopperGolem.spawn`:
    /// the copper block under the pumpkin becomes a chest that faces as the pumpkin did.
    pub(super) fn copper_golem_built(&mut self, id: i32, at: P, copper: u16, facing: Option<&'static str>) {
        let r = registry();
        let name = r.block_of(copper).name;
        let chest = kind::default_state(&copper_like(name, "copper_chest"));
        let chest = facing.map_or(chest, |f| kind::set_str(chest, "facing", f));
        // `CopperChestBlock.getFromCopperBlock`: it joins a copper chest beside it.
        let looks = kind::get_dir(chest, "facing").unwrap_or(NORTH);
        let mut chest = kind::set_str(chest, "type", place::chest_type(chest, looks, |side| self.bs(rel(at, side))));
        if let Some(side) = place::chest_other_half(chest) {
            chest = place::least_oxidized_chest(chest, self.bs(rel(at, side)));
        }
        self.set_block_flags(at, chest, fl::CLIENTS);
        if let Some(m) = self.mobs.list.get_mut(&id) {
            golem::set_weather(m, copper_age(name));
        }
        self.golem_spawn_sound(id);
    }
}
