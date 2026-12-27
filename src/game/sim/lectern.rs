//! Lecterns (vanilla `LecternBlock`, `LecternBlockEntity` and `LecternMenu`). A book or a
//! book and quill is put on an empty lectern; a click then opens it for reading. Turning a
//! page gives a two-tick redstone pulse, and a comparator reads how far the book is turned.
//! The book comes off again with the screen's button on Java and with a punch on Bedrock,
//! and drops when the lectern goes.
//!
//! The book and its page are a one-slot inventory of the container framework (type
//! "lectern", saved as `Book` and `Page`), so saving and `/data` use the shared paths; no
//! hopper reaches it, as in vanilla. Players read through a screen kept here, outside the menu
//! framework, because it has no player slots: Java's (menu type lectern) has the book in its
//! only slot and the page as its only data value, Bedrock's shows what the lectern's block
//! actor has and sends the pages its player turns to.

use super::books::{is_readable, page_count};
use super::commands::{Origin, Source};
use super::interact::Use;
use super::update::{DOWN, P, UP, opposite, rel};
use super::*;
use crate::game::blockfx::Fx;
use crate::game::container::BlockInv;
use crate::nbt::{Compound, Tag};

pub(super) fn has_book(state: u16) -> bool {
    kind::get_bool(state, "has_book")
}

/// Item tag `lectern_books`: written books and books and quills.
pub(super) fn is_lectern_book(s: &ItemStack) -> bool {
    !s.is_empty() && tags().item("lectern_books").is_some_and(|t| t.contains(s.id))
}

/// `LecternBlockEntity.getRedstoneSignal`: how far the book is turned, plus one for a book
/// that can be read.
fn signal(book: &ItemStack, page: i32) -> i32 {
    let count = page_count(book);
    let progress = if count > 1 { page as f32 / (count as f32 - 1.0) } else { 1.0 };
    (progress * 14.0).floor() as i32 + is_readable(book) as i32
}

fn page_of(c: &BlockInv) -> i32 {
    c.rest.int("Page").unwrap_or(0) as i32
}

impl Sim {
    /// `useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn lectern_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        if !has_book(state) {
            let Some(p) = self.players.get(&id) else { return Use::Pass };
            let stack = p.inv.slots[slot].clone();
            if is_lectern_book(&stack) {
                // `tryPlaceBook`.
                self.consume_one(id, slot);
                self.lectern_set_book(pos, stack.with_count(1), Some(id));
                self.lectern_reset(Some(id), pos, state, true);
                self.play(pos, "item.book.put", "item.book.put", 1.0, 1.0);
                self.swing(id);
                return Use::Done;
            }
            // An empty main hand passes; any other item in it ends in `useWithoutItem`,
            // which takes the click and does nothing.
            return if hand == 0 && !stack.is_empty() { Use::Bare } else { Use::Pass };
        }
        if hand != 0 {
            return Use::Pass;
        }
        self.award_custom(id, crate::game::stats::custom::INTERACT_WITH_LECTERN, 1);
        self.lectern_open(id, pos);
        self.swing(id);
        Use::Bare
    }

    /// `setPlacedBy`: a lectern item that carries a book in its block entity data (only a
    /// creative operator's counts) is placed showing it (`getStateForPlacement`).
    pub(super) fn lectern_placed(&mut self, pos: P, stack: &ItemStack) {
        let carries = matches!(stack.component("block_entity_data"), Some(Tag::Compound(c)) if c.get("Book").is_some());
        if carries {
            let state = self.bs(pos);
            self.set_block_flags(pos, kind::set_bool(state, "has_book", true), super::update::fl::CLIENTS);
            // The block entity took the item's data (`setChanged`): comparators look.
            self.update_neighbour_for_output_signal(pos, kind::block(state));
        }
    }

    /// `LecternBlockEntity.setBook`: the book goes on at its first page. A written book's
    /// selectors and scores are filled in as the lectern, for the player who put it there.
    fn lectern_set_book(&mut self, pos: P, mut book: ItemStack, by: Option<i32>) {
        // `createCommandSourceStack`: game master rights at the middle of the lectern.
        let src = by.and_then(|id| self.player_source(id)).unwrap_or_else(|| self.server_source(Origin::Quiet));
        self.lectern_resolve(pos, &mut book, src);
        let Some(c) = self.stored(pos) else { return };
        c.items[0] = book;
        c.rest.remove("Page");
        self.stored_changed(pos);
    }

    fn lectern_resolve(&mut self, pos: P, book: &mut ItemStack, src: Source) {
        let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let src = Source { level: 2, pos: at, rot: [0.0, 0.0], dim: self.world.dim(), ..src };
        self.book_resolve(book, Some(&src));
    }

    /// `loadAdditional`: a book that comes with typed data is filled in as the lectern.
    pub(super) fn lectern_loaded(&mut self, pos: P, c: &mut Compound) {
        let Some(mut book) = c.compound("Book").map(ItemStack::from_nbt) else { return };
        let src = self.server_source(Origin::Quiet);
        self.lectern_resolve(pos, &mut book, src);
        c.insert("Book", Tag::Compound(book.to_nbt()));
    }

    /// The book is changed by no player's hand (a plugin): it goes on at its first page, or
    /// comes off (an empty stack). False for anything that is no lectern's book.
    pub(super) fn lectern_put(&mut self, pos: P, book: ItemStack) -> bool {
        let has = !book.is_empty();
        if has && !is_lectern_book(&book) {
            return false;
        }
        self.lectern_close_viewers(pos);
        self.lectern_set_book(pos, book, None);
        self.lectern_reset(None, pos, self.bs(pos), has);
        true
    }

    /// `resetBookState`: the lectern shows (or stops showing) a book and is unpowered.
    fn lectern_reset(&mut self, by: Option<i32>, pos: P, state: u16, has: bool) {
        let new = kind::set_bool(kind::set_bool(state, "powered", false), "has_book", has);
        self.set_and_update(pos, new);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(by, new));
        self.lectern_update_below(pos, state);
    }

    /// `updateBelow`: a powered lectern strongly powers the block it stands on.
    fn lectern_update_below(&mut self, pos: P, state: u16) {
        let way = self.set_out(kind::get_dir(state, "facing").map(opposite), Some(UP));
        self.update_neighbors_way(rel(pos, DOWN), kind::block(state), 6, way);
    }

    /// The scheduled tick two ticks after a page turn: the pulse ends.
    pub(super) fn lectern_tick(&mut self, state: u16, pos: P) {
        self.set_and_update(pos, kind::set_bool(state, "powered", false));
        self.lectern_update_below(pos, state);
    }

    /// `affectNeighborsAfterRemoval`: a powered lectern that goes stops powering what was
    /// below it.
    pub(super) fn lectern_after_removal(&mut self, state: u16, pos: P) {
        if kind::get_bool(state, "powered") {
            self.lectern_update_below(pos, state);
        }
    }

    /// `getAnalogOutputSignal`.
    pub(super) fn lectern_comparator(&self, state: u16, pos: P) -> i32 {
        if !has_book(state) {
            return 0;
        }
        match self.containers.get(&pos) {
            Some(c) => signal(&c.items[0], page_of(c)),
            None => {
                let c = BlockInv::load(self.world.block_entity(pos[0], pos[1], pos[2]), "lectern");
                signal(&c.items[0], page_of(&c))
            }
        }
    }

    // ---------- reading ----------

    /// `openScreen`: the player gets the lectern's screen. (Mojang's Bedrock server opens it
    /// as a container too; the client shows the book the block actor has.)
    pub(super) fn lectern_open(&mut self, id: i32, pos: P) {
        let Some(c) = self.stored(pos) else { return };
        let (book, page) = (c.items[0].clone(), page_of(c));
        self.close_for_next(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        // (Nothing can be clicked meanwhile: what is on the cursor stays there.)
        p.inv.take_back();
        let window = p.next_window();
        p.using = None;
        p.send(Event::Fx(Fx::OpenLectern { window, book: Box::new(book), page, pos }));
        self.bx.lectern_viewers.push((id, window, Some(pos)));
    }

    /// A Bedrock player is shown a plugin's book, on a lectern that only their game sees (bedrock/conn/plugin_menu.rs).
    pub(super) fn book_shown(&mut self, id: i32, book: ItemStack) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let window = p.next_window();
        p.using = None;
        p.send(Event::Book { window, book: Box::new(book) });
        self.bx.lectern_viewers.push((id, window, None));
    }

    /// Whether a player has a lectern's screen open.
    pub(super) fn reads_lectern(&self, id: i32) -> bool {
        self.bx.lectern_viewers.iter().any(|v| v.0 == id)
    }

    /// A player's screen closed (any screen: a lectern's is the only one a player has).
    #[inline]
    pub(super) fn lectern_closed(&mut self, id: i32) {
        if !self.bx.lectern_viewers.is_empty() {
            self.bx.lectern_viewers.retain(|v| v.0 != id);
        }
    }

    /// The same when the server closes it.
    pub(super) fn lectern_told_closed(&mut self, id: i32) {
        if let Some(i) = self.bx.lectern_viewers.iter().position(|v| v.0 == id) {
            let (_, window, _) = self.bx.lectern_viewers.remove(i);
            if let Some(p) = self.players.get(&id) {
                p.send(Event::ScreenClosed { window });
            }
        }
    }

    /// Lectern screens that may not stay open close (`LecternMenu.stillValid`): the reader
    /// went away, or the book did. (Not when the reader dies: `Sim::screens_go`.)
    pub(super) fn lectern_viewers_tick(&mut self) {
        let open = self.bx.lectern_viewers.clone();
        let gone: Vec<(i32, u8)> = open
            .iter()
            .filter_map(|&(id, window, pos)| Some((id, window, pos?)))
            .filter(|&(id, _, pos)| {
                let near = self.players.get(&id).is_some_and(|p| p.snap.dim == self.players.dim && p.reaches_block(pos, 4.0));
                let book = self.stored(pos).is_some_and(|c| is_readable(&c.items[0]));
                !near || !book || super::interact::ib(self.bs(pos)) != super::interact::Ib::Lectern
            })
            .map(|(id, window, _)| (id, window))
            .collect();
        for (id, window) in gone {
            self.bx.lectern_viewers.retain(|v| v.0 != id);
            if let Some(p) = self.players.get(&id) {
                p.send(Event::ScreenClosed { window });
            }
        }
    }

    /// The screens open on the lectern at `pos` close.
    fn lectern_close_viewers(&mut self, pos: P) {
        if self.bx.lectern_viewers.is_empty() {
            return;
        }
        let viewers: Vec<(i32, u8)> = self.bx.lectern_viewers.iter().filter(|v| v.2 == Some(pos)).map(|v| (v.0, v.1)).collect();
        self.bx.lectern_viewers.retain(|v| v.2 != Some(pos));
        for (id, window) in viewers {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::ScreenClosed { window });
            }
        }
    }

    /// Java `container_button_click` on a lectern's screen (`LecternMenu.clickMenuButton`):
    /// 1 and 2 turn a page back and on, 3 takes the book, 100 and up jump to a page. False
    /// when the window is no lectern screen of this player.
    pub(super) fn lectern_button(&mut self, id: i32, window: u8, button: i32) -> bool {
        let Some(&(_, _, Some(pos))) = self.bx.lectern_viewers.iter().find(|v| v.0 == id && v.1 == window) else { return false };
        let Some(p) = self.players.get(&id) else { return true };
        if p.dead || p.gamemode == 3 || p.menu.kind != MenuKind::Inventory {
            return true;
        }
        let may_build = p.gamemode != 2;
        let Some(page) = self.stored(pos).map(|c| page_of(c)) else { return true };
        match button {
            1 => self.lectern_set_page(pos, page - 1),
            2 => self.lectern_set_page(pos, page + 1),
            3 if may_build => {
                // The screen is told that its book is gone before it closes.
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::ScreenSlots { window, state_id: 1, slots: vec![(0, ItemStack::EMPTY)] });
                }
                self.lectern_take(pos, Some(id));
            }
            b if b >= 100 => self.lectern_set_page(pos, b - 100),
            _ => {}
        }
        true
    }

    /// Bedrock `LecternUpdate`: the page a player turned the book to.
    pub(super) fn lectern_page_bedrock(&mut self, id: i32, pos: P, page: i32) {
        let near = self.players.get(&id).is_some_and(|p| p.alive() && p.gamemode != 3 && p.reaches_block(pos, 4.0));
        let state = self.bs(pos);
        if near && super::interact::ib(state) == super::interact::Ib::Lectern && has_book(state) {
            self.lectern_set_page(pos, page);
        }
    }

    /// `LecternBlockEntity.setPage`: the page changes within the book, the lectern pulses
    /// (`signalPageChange`) and every reader sees the new page.
    pub(super) fn lectern_set_page(&mut self, pos: P, page: i32) {
        let Some(c) = self.stored(pos) else { return };
        let new = page.clamp(0, (page_count(&c.items[0]) - 1).max(0));
        if new == page_of(c) {
            return;
        }
        c.rest.insert("Page", Tag::Int(new));
        self.stored_changed(pos);
        let state = self.bs(pos);
        self.set_and_update(pos, kind::set_bool(state, "powered", true));
        self.lectern_update_below(pos, state);
        self.schedule_block(pos, registry().block_index(state), 2, 0);
        let [x, y, z] = pos;
        self.broadcast_near(pos.map(|v| v as f64), 64.0, Event::LevelEvent { x, y, z, java: 1043, bedrock: 0, data: 0 });
        for &(id, window, at) in &self.bx.lectern_viewers {
            if at == Some(pos) {
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::Fx(Fx::LecternPage { window, page: new }));
                }
            }
        }
    }

    // ---------- the book leaving ----------

    /// The book comes off (`removeItemNoUpdate`, `onBookItemRemove`): into the inventory of
    /// the player who took it with the screen's button, else onto the ground.
    pub(super) fn lectern_take(&mut self, pos: P, by: Option<i32>) {
        let Some(c) = self.stored(pos) else { return };
        let book = std::mem::take(&mut c.items[0]);
        c.rest.remove("Page");
        let state = self.bs(pos);
        self.lectern_reset(None, pos, state, false);
        self.stored_changed(pos);
        match by {
            Some(id) => self.give_or_drop(id, book, false),
            None => self.lectern_drop(pos, state, book),
        }
        self.lectern_close_viewers(pos);
    }

    /// A Bedrock player punched the lectern (the start of digging): the book pops off, as
    /// Bedrock has no button for it. A creative punch breaks the lectern, book and all.
    pub(super) fn lectern_attack(&mut self, id: i32, pos: P, state: u16) {
        let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == crate::game::Edition::Bedrock && p.gamemode == 0);
        if bedrock && has_book(state) {
            self.lectern_take(pos, None);
        }
    }

    /// `preRemoveSideEffects`: the book drops a little in front of where the lectern stood.
    fn lectern_drop(&mut self, pos: P, state: u16, book: ItemStack) {
        if book.is_empty() {
            return;
        }
        let (dx, dz) = match kind::get_dir(state, "facing") {
            Some(2) => (0.0, -1.0),
            Some(3) => (0.0, 1.0),
            Some(4) => (-1.0, 0.0),
            Some(5) => (1.0, 0.0),
            _ => (0.0, 0.0),
        };
        let at = [pos[0] as f64 + 0.5 + (0.25f32 * dx) as f64, pos[1] as f64 + 1.0, pos[2] as f64 + 0.5 + (0.25f32 * dz) as f64];
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        self.spawn_entity(at, vel, Body::Item { stack: book, pickup_delay: 10 });
    }

    /// The lectern was replaced by another block: its book drops unless the change skips
    /// such effects, and open screens close.
    pub(super) fn lectern_replaced(&mut self, pos: P, old: u16, flags: u32) {
        if let Some(mut c) = self.containers.remove(&pos) {
            if flags & super::update::fl::SKIP_BE_SIDE_EFFECTS == 0 && has_book(old) {
                self.lectern_drop(pos, old, std::mem::take(&mut c.items[0]));
            }
        }
        self.hopper_used.remove(&pos);
        self.lectern_close_viewers(pos);
    }

    /// What a broken lectern's saved data leaves behind, for the ways of breaking that take
    /// the block entity before the block goes (a player's break, an explosion).
    pub(super) fn lectern_spill(&mut self, pos: P, state: u16, be: &Compound) {
        if has_book(state) {
            let mut c = BlockInv::load(Some(be.clone()), "lectern");
            self.lectern_drop(pos, state, std::mem::take(&mut c.items[0]));
        }
    }

    /// The lectern's block entity for Bedrock clients, which show the book from it: sent
    /// after every change of the block. Java clients are sent nothing, as in vanilla.
    pub(super) fn lectern_actor_event(&self, pos: P, state: u16) -> Option<Event> {
        let be = self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default();
        Some(Event::Fx(Fx::BlockActor { pos, state, data: Arc::new(be) }))
    }
}
