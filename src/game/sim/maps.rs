//! Maps carried by players (vanilla `Inventory.tick` -> `MapItem.inventoryTick`, and
//! `ServerPlayer.synchronizeSpecialItemUpdates`): every map in a player's inventory keeps
//! its carriers' markers current, a map in either hand draws the terrain around the
//! player, and each carrier is sent what changed. Also making a map from an empty one,
//! marking banners, and the cartography table's results.

use super::*;
use crate::game::map::{self, MapData};
use crate::nbt::Tag;
use std::sync::Arc;

/// Inventory slots vanilla ticks and syncs: the 36 inventory slots, armour and offhand.
const SLOTS: usize = 41;

const TAKE_RESULT: &str = "ui.cartography_table.take_result";

/// Items that carry a map id: filled maps and explorer maps.
pub(super) fn is_map(s: &ItemStack) -> bool {
    !s.is_empty() && tags().item("clonable_maps").is_some_and(|t| t.contains(s.id))
}

/// The map a stack shows, if it is a map with an id.
pub(super) fn map_id(s: &ItemStack) -> Option<i32> {
    if !is_map(s) {
        return None;
    }
    s.component("map_id").and_then(Tag::as_i64).map(|v| v as i32)
}

pub(super) fn carries(p: &Player, id: i32) -> bool {
    p.inv.slots[..SLOTS].iter().any(|s| map_id(s) == Some(id))
}

/// Something on the player's head (a carved pumpkin) hides them from others' maps.
pub(super) fn hidden_from_maps(p: &Player) -> bool {
    let Some(tag) = tags().item("map_invisibility_equipment") else { return false };
    p.inv.slots[inventory::FEET..=inventory::HEAD].iter().any(|s| !s.is_empty() && tag.contains(s.id))
}

impl Sim {
    /// Whether a player has a map with them, which has its turn after all players then.
    pub(super) fn note_maps(&mut self, id: i32) {
        let (Some(maps), tick) = (tags().item("clonable_maps"), self.tick) else { return };
        if self.players.get(&id).is_some_and(|p| p.inv.slots[..SLOTS].iter().any(|s| !s.is_empty() && maps.contains(s.id)))
            && let Some(p) = self.players.get_mut(&id)
        {
            p.maps_due = tick;
        }
    }

    /// The maps have their turn once all players had theirs: all levels share them, and whoever has
    /// a copy of one is told of all others who have one, wherever they are.
    pub(super) fn tick_all_maps(&mut self, levels: &[Dim]) {
        if self.tick % 10 == 0 {
            for &d in levels {
                let mut held = Vec::new();
                self.in_each_area(d, |s| held.append(&mut s.mobs.framed));
                self.tick_framed_maps(d, held);
            }
        }
        if self.tick % 100 == 0 {
            self.maps.tidy(self.world.look_at_clock());
        }
        let mut due: Vec<(i32, Dim)> = self.players.all().filter(|p| p.maps_due == self.tick).map(|p| (p.snap.id, p.snap.dim)).collect();
        // (In the order of their connections.)
        due.sort_unstable_by_key(|p| p.0);
        for (id, d) in due {
            self.enter_lightly(d);
            self.tick_maps(id);
        }
    }

    pub(super) fn tick_maps(&mut self, id: i32) {
        let tick = self.world.game_time();
        let here = self.dim();
        let Some(p) = self.players.get(&id) else { return };
        if p.dead {
            return;
        }
        let carried: Vec<(i32, bool, Option<Tag>)> = p.inv.slots[..SLOTS]
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((map_id(s)?, i == p.inv.selected || i == inventory::OFFHAND, s.component("map_decorations").cloned())))
            .collect();
        if carried.is_empty() {
            return;
        }
        let (px, pz) = (p.snap.pos.x, p.snap.pos.z);
        let name = p.snap.name.clone();
        let players = &self.players;
        for (mid, hand, statics) in &carried {
            let Some((data, land)) = self.maps.with_land(*mid) else { continue };
            // Vanilla `tickCarriedBy`.
            data.holder(id, &name);
            let holders: Vec<i32> = data.holders.iter().map(|h| h.player).collect();
            for other in holders {
                match players.get(&other) {
                    Some(o) if carries(o, *mid) => {
                        if data.tracking && o.snap.dim.key() == data.dimension {
                            data.add_decoration(map::PLAYER, &o.snap.name, o.snap.pos.x, o.snap.pos.z, o.snap.pos.yaw as f64, None, Some(tick));
                        }
                        if other != id && hidden_from_maps(o) {
                            data.remove_decoration(&o.snap.name);
                        }
                    }
                    _ => data.drop_holder(other),
                }
            }
            if let Some(Tag::Compound(fixed)) = statics {
                for (key, d) in &fixed.0 {
                    let Some(d) = d.as_compound() else { continue };
                    if data.has_decoration(key) {
                        continue;
                    }
                    let Some(ty) = d.str("type").and_then(map::decoration_id) else { continue };
                    let (x, z, rot) = (d.float("x").unwrap_or(0.0), d.float("z").unwrap_or(0.0), d.float("rotation").unwrap_or(0.0));
                    data.add_decoration(ty, key, x, z, rot, None, Some(tick));
                }
            }
            if !data.locked && *hand && here.key() == data.dimension {
                data.render(&self.world, land, id, &name, px, pz, here.has_ceiling());
            }
        }
        let mut updates = Vec::new();
        for (mid, ..) in &carried {
            if let Some(u) = self.maps.get(*mid).and_then(|d| d.next_update(*mid, id)) {
                updates.push(u);
            }
        }
        if let Some(p) = self.players.get(&id) {
            for u in updates {
                p.send(Event::MapData(Arc::new(u)));
            }
        }
    }

    /// A player left: they stop showing on maps.
    pub(super) fn maps_forget(&mut self, id: i32) {
        for m in self.maps.loaded_mut() {
            m.drop_holder(id);
        }
    }

    /// Bedrock asks for a map it has no picture of (`MapInfoRequest`).
    pub(super) fn map_request(&mut self, id: i32, map: i64) {
        let Ok(mid) = i32::try_from(map) else { return };
        let Some(data) = self.maps.get(mid) else { return };
        let u = data.full(mid);
        if let Some(p) = self.players.get(&id) {
            p.send(Event::MapData(Arc::new(u)));
        }
    }

    /// Vanilla `EmptyMapItem.use`: a new map of the area around the player.
    pub(super) fn use_empty_map(&mut self, id: i32, hand: u8) {
        let dim = self.dim().key();
        let Some(p) = self.players.get_mut(&id) else { return };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let (bx, bz) = (p.snap.pos.x.floor(), p.snap.pos.z.floor());
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let creative = p.gamemode == 1;
        let mid = self.maps.add(MapData::fresh(bx, bz, 0, true, false, dim));
        let Some(filled) = items::item_id("filled_map") else { return };
        let mut map = ItemStack::new(filled, 1);
        map.set_component("map_id", Tag::Int(mid));
        self.used_stat(id, slot);
        let Some(p) = self.players.get_mut(&id) else { return };
        let mut stack = p.inv.slots[slot].clone();
        if !creative {
            stack.shrink(1);
        }
        if stack.is_empty() {
            p.inv.set(slot, map);
        } else {
            p.inv.set(slot, stack);
            let rest = p.add_item(map);
            if !rest.is_empty() {
                self.lets_go(id, rest, true);
            }
        }
        self.sound_from(None, id, pos, TAKE_RESULT, 1.0, 1.0, 7);
        self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: TAKE_RESULT, extra: -1, state: 0, entity: "" });
        self.swing(id);
    }

    /// Vanilla `MapItem.useOn` for banners: mark or unmark the banner on the held map.
    /// None when the click is not the map's, else whether the arm swings (not when the banner
    /// could not be marked).
    pub(super) fn map_on_banner(&mut self, stack: &ItemStack, pos: [i32; 3], clicked: u16) -> Option<bool> {
        if !tags().block("banners").is_some_and(|t| t.contains(registry().block_index(clicked))) || stack.info().class != "MapItem" {
            return None;
        }
        let banner = map::banner_at(&self.world, pos);
        let Some(data) = map_id(stack).and_then(|mid| self.maps.get(mid)) else { return Some(true) };
        Some(banner.is_some_and(|b| data.toggle_banner(b)))
    }

    pub(super) fn save_maps(&mut self) {
        self.maps.save();
    }
}
