//! Small answers of single blocks to a player: copper golem statues change their pose, the
//! dragon egg jumps away, a pale moss carpet climbs the walls beside it.

use super::gameevent::GameCtx;
use super::interact::Use;
use super::update::*;
use super::*;

const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];

impl Sim {
    /// `CopperGolemStatueBlock.useItemOn`: the next pose. An axe scrapes it instead.
    pub(super) fn statue_use(&mut self, id: i32, slot: usize, p: P, state: u16) -> Use {
        let Some(pl) = self.players.get(&id) else { return Use::Pass };
        let held = pl.inv.slots[slot].id;
        let weathers = crate::data::items::block_extra(registry().block_index(state)).class == "WeatheringCopperGolemStatueBlock";
        if registry_item_tag("axes", held) {
            // An axe frees the golem of a statue without rust or wax.
            if weathers && registry().block_of(state).name == "copper_golem_statue" && self.statue_wakes(p, state) {
                if let Some(pl) = self.players.get_mut(&id).filter(|p| p.gamemode != 1) {
                    damage_item(pl, slot, 1);
                }
                self.broadcast(Event::Swing { id });
                return Use::Done;
            }
            return Use::Pass;
        }
        // Honeycomb waxes it.
        if weathers && items::ITEMS[held as usize].name == "honeycomb" {
            return Use::Pass;
        }
        self.play(p, "entity.copper_golem_become_statue", "copper_golem_become_statue", 1.0, 1.0);
        let now = kind::value(state, "copper_golem_pose").and_then(|v| POSES.iter().position(|n| *n == v)).unwrap_or(0);
        self.set_and_update(p, kind::set_str(state, "copper_golem_pose", POSES[(now + 1) % POSES.len()]));
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by(id));
        self.broadcast(Event::Swing { id });
        Use::Done
    }

    /// `CopperGolemStatueBlockEntity.removeStatue`: the golem stands there again, under the
    /// name the statue had.
    fn statue_wakes(&mut self, p: P, state: u16) -> bool {
        use crate::nbt::{Compound, Tag};
        let yaw = match kind::value(state, "facing") {
            Some("west") => 90.0,
            Some("north") => 180.0,
            Some("east") => -90.0,
            _ => 0.0,
        };
        let mut c = Compound::new();
        c.insert("Rotation", Tag::List(5, vec![Tag::Float(yaw), Tag::Float(0.0)]));
        let be = self.block_entity_data(p).unwrap_or_default();
        if let Some(n) = crate::game::block_data::component("copper_golem_statue", &be, "custom_name") {
            c.insert("CustomName", n);
        }
        let at = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
        if self.summon_nbt("copper_golem", at, &c).is_none() {
            return false;
        }
        self.broadcast_near(at, 16.0, Event::MobSound { java: "entity.copper_golem.spawn", bedrock: "", pos: at, volume: 1.0, pitch: 1.0, source: 6, entity: "minecraft:copper_golem", baby: false, block: 0 });
        self.remove_block(p, false);
        true
    }

    pub(super) fn dragon_egg_use(&mut self, id: i32, p: P, state: u16) -> Use {
        self.dragon_egg_teleport(p, state);
        self.broadcast(Event::Swing { id });
        Use::Done
    }

    /// `DragonEggBlock.teleport`: to an empty spot with something below it, close by.
    pub(super) fn dragon_egg_teleport(&mut self, p: P, state: u16) {
        let off = |n: i32| fastrand::i32(0..n) - fastrand::i32(0..n);
        for _ in 0..1000 {
            let d = [off(16), off(8), off(16)];
            let to = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
            let air = |s: u16| registry().info(s).has(flag::AIR);
            if !(MIN_Y..MIN_Y + crate::world::HEIGHT).contains(&to[1]) || !air(self.bs(to)) || air(self.bs(rel(to, DOWN))) || !self.border_contains(self.dim(), to) {
                continue;
            }
            let [x, y, z] = p;
            // `BlockUtil.packDifferenceInPosition`: where it went, for the trail of particles.
            let data = ((d[0] + 16) & 0xff) << 16 | ((d[1] + 8) & 0xff) << 8 | ((d[2] + 16) & 0xff);
            self.broadcast_near(p.map(|c| c as f64 + 0.5), 64.0, Event::LevelEvent { x, y, z, java: 2015, bedrock: 0, data });
            self.set_block_flags(to, state, fl::CLIENTS);
            self.remove_block(p, false);
            return;
        }
    }

    /// `MossyCarpetBlock.setPlacedBy`: a layer above it on some of the walls around.
    pub(super) fn moss_carpet_placed(&mut self, p: P) {
        use crate::world::worldgen::feature::{basic, level as wl};
        let top = basic::carpet_topper(&*self.world, wl::P { x: p[0], y: p[1], z: p[2] }, fastrand::bool);
        if !wl::is_air(top) {
            self.set_and_update(rel(p, UP), top);
        }
    }
}

fn registry_item_tag(tag: &str, item: u16) -> bool {
    crate::data::items::tags().item(tag).is_some_and(|t| t.contains(item))
}
