//! Java packets of the block-interaction features: the sign editor and its text.

use super::*;
use crate::game::blockfx::{Act, Fx};

impl Play {
    pub(super) fn fx_event(&mut self, fx: &Fx) {
        match fx {
            Fx::OpenSign { pos, front, state } => {
                self.c.send(cb::BLOCK_UPDATE, |b| {
                    b.block_pos(pos[0], pos[1], pos[2]);
                    b.var(*state as i32);
                });
                self.c.send(cb::OPEN_SIGN_EDITOR, |b| {
                    b.block_pos(pos[0], pos[1], pos[2]);
                    // `SignTextSlot`: back 0, front 1.
                    b.var(*front as i32);
                });
            }
            Fx::Swing { id, offhand } => {
                if *id == self.id || self.entities.contains_key(id) {
                    self.c.send(cb::SWING_ANIMATION, |b| {
                        b.var(*id);
                        b.var(*offhand as i32);
                        b.var(1); // SwingAnimationType.WHACK
                        b.var(6); // duration
                    });
                }
            }
            Fx::BedrockSound { .. } | Fx::BlockActor { .. } | Fx::NowPlaying { .. } => {}
        }
    }

    /// A serverbound packet of these features.
    pub(super) fn fx_packet(&mut self, id: i32, r: &mut Reader) -> io::Result<()> {
        let me = self.id;
        match id {
            sb::SIGN_UPDATE => {
                let (x, y, z) = unpack_block_pos(r.i64_be()?);
                let mut lines: [String; 4] = Default::default();
                for l in &mut lines {
                    *l = r.str(384)?.to_string();
                }
                let front = r.var()? == 1;
                self.game.send(ToGame::Act { id: me, act: Act::SignText { pos: [x, y, z], front, lines } });
            }
            _ => {}
        }
        Ok(())
    }
}
