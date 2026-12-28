//! Small answers of single blocks to a player: the dragon egg jumps away, a pale moss
//! carpet climbs the walls beside it. (Copper golem statues are in copper_golem.rs.)

use super::interact::Use;
use super::update::*;
use super::*;

impl Sim {
    pub(super) fn dragon_egg_use(&mut self, id: i32, p: P, state: u16) -> Use {
        self.dragon_egg_teleport(p, state);
        self.swing(id);
        Use::Bare
    }

    /// `DragonEggBlock.teleport`: to an empty spot with something below it, close by.
    pub(super) fn dragon_egg_teleport(&mut self, p: P, state: u16) {
        let off = |n: i32| fastrand::i32(0..n) - fastrand::i32(0..n);
        for _ in 0..1000 {
            let d = [off(16), off(8), off(16)];
            let to = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
            let air = |s: u16| registry().info(s).has(flag::AIR);
            if !self.in_height(to[1]) || !air(self.bs(to)) || air(self.bs(rel(to, DOWN))) || !self.border_contains(self.dim(), to) {
                continue;
            }
            let [x, y, z] = p;
            // `BlockUtil.packDifferenceInPosition`: where it went, for the trail of particles.
            let data = ((d[0] + 16) & 0xff) << 16 | ((d[1] + 8) & 0xff) << 8 | ((d[2] + 16) & 0xff);
            self.broadcast_near(p.map(|c| c as f64 + 0.5), 64.0, Event::LevelEvent { x, y, z, java: 2015, bedrock: 0, data });
            // Bedrock counts from where it went, with the signs apart.
            let from = d.map(|v| -v);
            let data = from.iter().enumerate().fold(0, |sum, (i, v)| sum | v.abs() << (16 - 8 * i) | ((*v < 0) as i32) << (24 + i));
            self.broadcast_near(p.map(|c| c as f64 + 0.5), 64.0, Event::LevelEvent { x, y, z, java: 0, bedrock: 2010, data });
            self.deed_at(p, |s| {
                // (Where a plugin does not let it in it is not lost.)
                if s.set_block_flags(to, state, fl::CLIENTS) {
                    s.remove_block(p, false);
                }
            });
            return;
        }
    }

    /// The egg jumped away from a blow that would have broken it: the tool mines the air it left
    /// (`ServerPlayerGameMode.destroyBlock`), which counts as its use, and shears wear by it.
    pub(super) fn mines_the_air_it_left(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let (held, slot) = (p.inv.held(), p.inv.selected);
        let Some(wear) = held.tool().map(|t| t.damage_per_block()) else { return };
        let (tool, shears) = (held.id, held.info().class == "ShearsItem");
        if shears && wear > 0 {
            self.tool_wears(id, slot, wear);
        }
        self.mined_stats(id, 0, false, Some(tool));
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
