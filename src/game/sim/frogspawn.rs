//! Frogspawn, ported from vanilla 26.4.1 `FrogspawnBlock`: it floats on water and hatches
//! into two to five tadpoles after three to ten minutes. Also `PlaceOnFluidBlockItem`: how
//! frogspawn and lily pads are put on water by hand.

use super::update::*;
use super::*;
use crate::game::mob::kinds::tadpole;

pub(super) fn is_frogspawn(state: u16) -> bool {
    registry().block_of(state).name == "frogspawn"
}

impl Sim {
    /// `FrogspawnBlock.onPlace`: when it will hatch.
    pub(super) fn frogspawn_on_place(&mut self, state: u16, p: P) {
        if is_frogspawn(state) {
            self.schedule_block(p, kind::block(state), fastrand::u32(3600..12000), 0);
        }
    }

    /// `FrogspawnBlock.tick`.
    pub(super) fn frogspawn_tick(&mut self, state: u16, p: P) -> bool {
        if !is_frogspawn(state) {
            return false;
        }
        let floats = place::can_survive(&self.world, p[0], p[1], p[2], state);
        self.destroy_block_world(p, false, UPDATE_LIMIT);
        if floats {
            self.play(p, "block.frogspawn.hatch", "block.frog_spawn.hatch", 1.0, 1.0);
            self.hatch_tadpoles(p);
        }
        self.send_block_changes();
        true
    }

    /// `spawnTadpoles`: each somewhere in the water below, facing any way.
    fn hatch_tadpoles(&mut self, p: P) {
        let offset = || fastrand::f64().clamp(0.2_f32 as f64, 0.7999999970197678);
        for _ in 0..fastrand::u32(2..6) {
            let pos = [p[0] as f64 + offset(), p[1] as f64 - 0.5, p[2] as f64 + offset()];
            let yaw = fastrand::u32(1..=360) as f32;
            let id = self.alloc_id();
            self.add_mob(tadpole::hatch(id, pos, yaw));
        }
    }

    /// `PlaceOnFluidBlockItem.use`: the block goes above the source fluid (or the block) in
    /// view. `hit` is what a Bedrock client says it clicked; Java clients leave the ray to
    /// the server.
    pub(super) fn place_on_water(&mut self, id: i32, hand: u8, hit: Option<(P, u8)>) {
        let Some(pl) = self.players.get(&id) else { return };
        if pl.gamemode == 2 || pl.gamemode == 3 {
            return;
        }
        let slot = if hand == 0 { pl.inv.selected } else { inventory::OFFHAND };
        let stack = pl.inv.slots[slot].clone();
        let (eye, at) = (pl.eye(), pl.snap.pos);
        let range = if pl.gamemode == 1 { 5.0 } else { 4.5 };
        let Some(([x, y, z], face)) = hit.or_else(|| self.clip_view(eye, at.yaw, at.pitch, range, true)) else { return };
        let above = [x, y + 1, z];
        if above[1] >= MIN_Y + crate::world::HEIGHT {
            return self.build_limit_message(id, true);
        }
        if !self.may_interact(id, above) {
            return;
        }
        let c = Ctx { x, y: above[1], z, face, cursor: [0.5; 3], yaw: at.yaw, pitch: at.pitch, sneaking: false };
        self.place_block_item(id, hand, slot, c, stack);
    }
}
