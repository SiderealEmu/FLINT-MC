//! Item frames and paintings in the world (the entities themselves are in `mob::decor`):
//! hanging them with their items, what the simulation does for them (comparators looking
//! again, framed maps), and finding the frame in a block for a comparator.
//!
//! Frames are found by block through `Mobs::frames`, a map from block to the frames
//! hanging in it, so a comparator's look behind its block costs one lookup however many
//! frames a world has. Entries are checked when read (a frame that is gone or has moved
//! is dropped then) and a frame that finds itself under the wrong block asks to be filed
//! again on its next tick.

use super::update::{P, rel};
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::decor::{self, Note};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Mob, SpawnReason};
use crate::nbt::Tag;

impl Sim {
    /// The entity an item hangs on a wall, if it is one that does.
    pub(super) fn hanging_of_item(name: &str) -> Option<u16> {
        match name {
            "item_frame" => Some(mob::types_gen::id::ITEM_FRAME),
            "glow_item_frame" => Some(mob::types_gen::id::GLOW_ITEM_FRAME),
            "painting" => Some(mob::types_gen::id::PAINTING),
            _ => None,
        }
    }

    /// `HangingEntityItem.useOn`: the frame or painting goes into the block in front of the
    /// clicked face, facing out of it, if it can hang there. Paintings take the biggest
    /// picture that fits (a random one of those).
    pub(super) fn use_hanging_item(&mut self, id: i32, hand: u8, clicked: P, face: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let creative = p.gamemode == 1;
        let Some(ty) = Self::hanging_of_item(stack.info().name) else { return false };
        let pos = rel(clicked, face);
        // mayPlace: paintings only on the sides of blocks, frames anywhere inside the world.
        if ty == mob::types_gen::id::PAINTING {
            if !decor::horizontal(face) {
                return false;
            }
        } else if !(MIN_Y..MIN_Y + crate::world::HEIGHT).contains(&pos[1]) {
            return false;
        }
        let env = self.mob_env();
        let scene = self.mob_scene();
        let world = self.world.clone();
        let region = Region::new(&world);
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let mut m = Mob::new(ty, self.alloc_id(), at, SpawnReason::SpawnItemUse);
        decor::place(&mut m, pos, face);
        if ty == mob::types_gen::id::PAINTING {
            // Painting.create
            let mut fit: Vec<i32> = Vec::new();
            for &v in decor::placeable_variants() {
                decor::set_variant(&mut m, v);
                if decor::survives(&m, &region, &scene) {
                    fit.push(v);
                }
            }
            let area = |v: i32| {
                let (w, h) = decor::painting_size(v);
                w * h
            };
            let Some(largest) = fit.iter().map(|&v| area(v)).max() else { return false };
            fit.retain(|&v| area(v) >= largest);
            let pick = fit[m.rng.int(fit.len() as i32) as usize];
            decor::set_variant(&mut m, pick);
        }
        // EntityType.createDefaultStackConfig: the item's name, its picture, its entity data.
        if let Some(name) = stack.component("custom_name") {
            m.set_custom_name(Some(Arc::new(name.clone())));
        }
        if ty == mob::types_gen::id::PAINTING
            && let Some(v) = stack.component("painting_variant").and_then(|t| t.as_str()).and_then(decor::variant_id)
        {
            decor::set_variant(&mut m, v);
        }
        if let Some(crate::nbt::Tag::Compound(data)) = stack.component("entity_data")
            && data.str("id").is_none_or(|n| n.strip_prefix("minecraft:").unwrap_or(n) == m.t.name)
            && data.0.iter().any(|(k, _)| k != "id")
        {
            let mut c = mob::save::save(&m);
            for (k, v) in &data.0 {
                if k != "id" {
                    c.insert(k.clone(), v.clone());
                }
            }
            if let Some(mut loaded) = mob::save::load(&c, m.id) {
                loaded.uuid = m.uuid;
                loaded.spawn_reason = SpawnReason::SpawnItemUse;
                m = loaded;
            }
        }
        if !decor::survives(&m, &region, &scene) {
            return false;
        }
        let mut out = Vec::new();
        {
            let mut cx = env.cx(&region, &scene, &mut out);
            decor::play_placed(&m, &mut cx);
        }
        let at = m.pos;
        self.run_mob_actions(&env, &scene, &region, out);
        self.game_event(GameEvent::EntityPlace, at, GameCtx::by(id));
        self.add_mob(m);
        if let Some(p) = self.players.get_mut(&id) {
            if !creative {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
        }
        self.broadcast(Event::Swing { id });
        true
    }

    /// What an item frame or painting asked for while it ticked or was hit.
    pub(super) fn decor_note(&mut self, note: Note) {
        match note {
            Note::Output { pos } => self.update_neighbour_for_output_signal(pos, 0),
            Note::MapOut { map, pos, frame } => self.map_left_frame(map, pos, frame),
            Note::Index { frame } => self.index_frame(frame),
            Note::Crowded { frame, by } => {
                if by.iter().any(|o| self.mobs.list.get(o).is_some_and(|m| !m.removed)) {
                    self.with_mob(frame, |m, cx| decor::fall(m, cx));
                }
            }
        }
    }

    /// File an item frame under the block it hangs in.
    pub(super) fn index_frame(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        if m.removed || !decor::is_frame(m.ty) {
            return;
        }
        let Some(h) = decor::hang_mut(m) else { return };
        let (old, pos) = (h.indexed, h.pos);
        if old == Some(pos) {
            return;
        }
        h.indexed = Some(pos);
        if let Some(old) = old
            && let Some(list) = self.mobs.frames.get_mut(&old)
        {
            list.retain(|&f| f != id);
            if list.is_empty() {
                self.mobs.frames.remove(&old);
            }
        }
        let list = self.mobs.frames.entry(pos).or_default();
        if !list.contains(&id) {
            list.push(id);
        }
    }

    /// The item frames hanging in a block (ids in the order they were filed). Entries for
    /// frames that are gone or hang elsewhere now are dropped on the way.
    pub(super) fn frames_at(&mut self, pos: P) -> Vec<i32> {
        let Some(list) = self.mobs.frames.get(&pos) else { return Vec::new() };
        let live: Vec<i32> =
            list.iter().copied().filter(|id| self.mobs.list.get(id).is_some_and(|m| !m.removed && decor::hang(m).is_some_and(|h| h.pos == pos))).collect();
        if live.len() != list.len() {
            if live.is_empty() {
                self.mobs.frames.remove(&pos);
            } else {
                self.mobs.frames.insert(pos, live.clone());
            }
        }
        live
    }

    /// `ComparatorBlock.getItemFrame` and the frame's `getAnalogOutput`: what the one item
    /// frame hanging in a block and facing `dir` gives a comparator (nothing when there is
    /// no such frame, or more than one).
    pub(super) fn item_frame_signal(&mut self, pos: P, dir: u8) -> Option<i32> {
        if self.mobs.frames.is_empty() {
            return None;
        }
        let mut found = None;
        for id in self.frames_at(pos) {
            let m = &self.mobs.list[&id];
            if decor::direction(m) == dir {
                if found.is_some() {
                    return None;
                }
                found = Some(decor::analog_output(m));
            }
        }
        found
    }

    /// Something moved or pushed an entity that hangs on a wall (a piston, the shove of an
    /// explosion): it comes off. False for every other entity.
    pub(super) fn knock_off_hanging(&mut self, id: i32) -> bool {
        if !self.mobs.list.get(&id).is_some_and(|m| m.t.is_a(mob::types_gen::base::BLOCKATTACHEDENTITY)) {
            return false;
        }
        self.with_mob(id, |m, cx| decor::knocked_off(m, cx));
        true
    }

    /// `Entity.isInWater` for any entity (an explosion's source in water spares what hangs
    /// on walls).
    pub(super) fn entity_in_water(&self, id: i32) -> bool {
        if let Some(m) = self.mobs.list.get(&id) {
            return m.in_water();
        }
        self.entities.get(&id).is_some_and(|e| {
            let s = e.size();
            projectile::touching_fluid(&self.world, &Aabb::at(e.pos, s, s), true)
        })
    }

    /// `MapItemSavedData.removedFromFrame`: the map forgets the frame's marker.
    fn map_left_frame(&mut self, map: i32, pos: P, frame: i32) {
        if let Some(data) = self.maps.get(map) {
            data.removed_from_frame(pos, frame);
        }
    }

    /// `ServerEntity.sendChanges` for item frames holding maps, every tenth tick: every
    /// player of the level is kept up to date on the map (vanilla sends framed maps to all
    /// of a dimension's players, however far away, so a wall of maps is whole the moment
    /// it comes into view), and the frame gets its marker on the map.
    ///
    /// This reaches every player from every loaded frame: see the far-reach list in
    /// docs/multicore-ticking.md. Frames without maps cost one look each.
    pub(super) fn tick_framed_maps(&mut self) {
        if self.mobs.frames.is_empty() || self.players.is_empty() {
            return;
        }
        // (frame, map, block, facing in degrees, the map item's own markers)
        let mut held: Vec<(i32, i32, P, i32, Option<Tag>)> = Vec::new();
        for ids in self.mobs.frames.values() {
            for id in ids {
                let Some(m) = self.mobs.list.get(id).filter(|m| !m.removed) else { continue };
                let stack = decor::item(m);
                if stack.is_empty() || stack.info().name != "filled_map" {
                    continue;
                }
                let (Some(map), Some(h)) = (decor::framed_map(stack), decor::hang(m)) else { continue };
                held.push((*id, map, h.pos, decor::dir_2d(decor::direction(m)) * 90, stack.component("map_decorations").cloned()));
            }
        }
        if held.is_empty() {
            return;
        }
        held.sort_unstable_by_key(|h| h.0);
        let mut pids: Vec<i32> = self.players.keys().copied().collect();
        pids.sort_unstable();
        let tick = self.tick;
        for (frame, mid, pos, rotation, statics) in held {
            for &pid in &pids {
                let Some(p) = self.players.get(&pid) else { continue };
                let Some(data) = self.maps.get(mid) else { break };
                // `tickCarriedBy(player, stack, frame)`.
                let name = p.snap.name.clone();
                data.holder(pid, &name);
                if !maps::carries(p, mid) {
                    data.remove_decoration(&name);
                }
                let holders: Vec<i32> = data.holders.iter().map(|h| h.player).collect();
                for other in holders {
                    match self.players.get(&other) {
                        Some(o) if other != pid && maps::hidden_from_maps(o) => data.remove_decoration(&o.snap.name),
                        Some(_) => {}
                        None => data.drop_holder(other),
                    }
                }
                if data.tracking {
                    data.frame_marker(pos, rotation, frame, tick);
                }
                if let Some(Tag::Compound(fixed)) = &statics {
                    for (key, d) in &fixed.0 {
                        let Some(d) = d.as_compound() else { continue };
                        if data.has_decoration(key) {
                            continue;
                        }
                        let Some(ty) = d.str("type").and_then(crate::game::map::decoration_id) else { continue };
                        let (x, z, rot) = (d.float("x").unwrap_or(0.0), d.float("z").unwrap_or(0.0), d.float("rotation").unwrap_or(0.0));
                        data.add_decoration(ty, key, x, z, rot, None, Some(tick));
                    }
                }
                if let Some(u) = data.next_update(mid, pid) {
                    p.send(Event::MapData(Arc::new(u)));
                }
            }
        }
    }

    /// `ItemFrame.interact`: a filled map whose markers are past the limit (256 banners
    /// and frames) does not go into another frame.
    pub(super) fn frame_refuses_map(&mut self, target: i32, held: &ItemStack) -> bool {
        if held.is_empty() || held.info().name != "filled_map" {
            return false;
        }
        let empty_frame =
            self.mobs.list.get(&target).is_some_and(|m| decor::is_frame(m.ty) && decor::item(m).is_empty() && decor::hang(m).is_some_and(|h| !h.fixed));
        if !empty_frame {
            return false;
        }
        decor::framed_map(held).and_then(|map| self.maps.get(map)).is_some_and(|data| data.tracked_over(256))
    }
}
