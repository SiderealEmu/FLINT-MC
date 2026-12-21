//! Java packets of the block-interaction features: the sign editor and its text, books
//! being written and opened, the lectern's screen.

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
            Fx::OpenBook { offhand } => self.c.send(cb::OPEN_BOOK, |b| b.var(*offhand as i32)),
            // Vanilla's `LecternMenu`: menu type 18, one slot (the book) and no player
            // slots, one data value (the page).
            Fx::OpenLectern { window, book, page } => {
                let w = *window as i32;
                self.c.send(cb::OPEN_SCREEN, |b| {
                    b.var(w);
                    b.var(18);
                    b.translate_nbt("container.lectern");
                });
                // No screen of the menu framework is open: inventory changes go to the
                // player's own inventory.
                self.screen = None;
                self.c.send(cb::CONTAINER_SET_CONTENT, |b| {
                    b.var(w);
                    b.var(0);
                    b.var(1);
                    book.write_java(b);
                    b.var(0); // nothing on the cursor
                });
                self.lectern_page(*window, *page);
            }
            Fx::LecternPage { window, page } => self.lectern_page(*window, *page),
            // `LevelEvent.PARTICLES_AND_SOUND_BRUSH_BLOCK_COMPLETE`.
            Fx::Brushed { pos, state } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
                    self.c.send(cb::LEVEL_EVENT, |b| {
                        b.i32_be(3008);
                        b.block_pos(pos[0], pos[1], pos[2]);
                        b.i32_be(*state as i32);
                        b.bool(false);
                    });
                }
            }
            Fx::BedrockSound { .. } | Fx::BlockActor { .. } | Fx::NowPlaying { .. } | Fx::UseRanOut { .. } => {}
        }
    }

    fn lectern_page(&mut self, window: u8, page: i32) {
        self.c.send(cb::CONTAINER_SET_DATA, |b| {
            b.var(window as i32);
            b.i16_be(0);
            b.i16_be(page as i16);
        });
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
            // `ServerboundEditBookPacket`: slot, up to 100 pages of 1024 characters, and a
            // title of up to 32 when the book is being signed.
            sb::EDIT_BOOK => {
                use crate::game::blockfx::components::{BOOK_PAGES, PAGE_CHARS, TITLE_CHARS};
                let slot = r.var()?;
                let n = r.var()?;
                if !(0..=BOOK_PAGES as i32).contains(&n) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "too many pages"));
                }
                let mut pages = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    pages.push(r.str(PAGE_CHARS)?.to_string());
                }
                let title = if r.bool()? { Some(r.str(TITLE_CHARS)?.to_string()) } else { None };
                self.game.send(ToGame::Act { id: me, act: Act::EditBook { slot, pages, title } });
            }
            // `ServerboundSelectBundleItemPacket`: a screen slot and the index of a stack in
            // the bundle there, or -1.
            sb::BUNDLE_ITEM_SELECTED => {
                let slot = r.var()?;
                let index = r.var()?;
                if index < -1 {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "bad bundle selection"));
                }
                self.game.send(ToGame::Act { id: me, act: Act::BundleSelect { slot, index } });
            }
            _ => {}
        }
        Ok(())
    }
}
