//! Chiseled bookshelves (vanilla `ChiseledBookShelfBlock` and its block entity): six slots,
//! two rows of three on the front, each holding one book. A click with a book on an empty
//! slot puts it there, a click on a filled slot takes the book out. The block's state shows
//! which slots are filled and a comparator reads the slot touched last. Hoppers and `/item`
//! go through the same `setItem`.

use super::interact::{hit_slot, Use};
use super::update::{P, fl};
use super::*;
use crate::nbt::Tag;

const SLOTS: [&str; 6] = ["slot_0_occupied", "slot_1_occupied", "slot_2_occupied", "slot_3_occupied", "slot_4_occupied", "slot_5_occupied"];

/// `acceptsItemType`: books, written and enchanted ones, books and quills.
pub(super) fn is_book(s: &ItemStack) -> bool {
    !s.is_empty() && tags().item("bookshelf_books").is_some_and(|t| t.contains(s.id))
}

impl Sim {
    /// `useItemOn`, then `useWithoutItem` for the main hand.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bookshelf_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, face: u8, cursor: [f32; 3]) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let held = p.inv.slots[slot].clone();
        let hit = hit_slot(state, face, cursor, 2, 3);
        if is_book(&held) {
            let Some(n) = hit else { return Use::Pass };
            if !kind::get_bool(state, SLOTS[n]) {
                // `addBook`.
                let enchanted = held.info().name == "enchanted_book";
                self.consume_one(id, slot);
                self.bookshelf_set(pos, n, held.with_count(1));
                let (java, bedrock) = if enchanted { ("block.chiseled_bookshelf.insert.enchanted", "insert_enchanted") } else { ("block.chiseled_bookshelf.insert", "insert") };
                self.play_block(pos, java, bedrock, state, 1.0, 1.0);
                self.broadcast(Event::Swing { id });
                return Use::Done;
            }
        }
        if hand != 0 {
            return Use::Pass;
        }
        let Some(n) = hit else { return Use::Pass };
        if !kind::get_bool(state, SLOTS[n]) {
            // An empty slot takes the click and nothing happens.
            return Use::Done;
        }
        // `removeBook`.
        let book = self.stored(pos).map(|c| c.items[n].clone()).unwrap_or_default();
        self.bookshelf_set(pos, n, ItemStack::EMPTY);
        let (java, bedrock) = if book.info().name == "enchanted_book" { ("block.chiseled_bookshelf.pickup.enchanted", "pickup_enchanted") } else { ("block.chiseled_bookshelf.pickup", "pickup") };
        self.play_block(pos, java, bedrock, state, 1.0, 1.0);
        self.give_or_drop(id, book);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by(id));
        self.broadcast(Event::Swing { id });
        Use::Done
    }

    /// `setItem` and `removeItem`: a book goes into a slot, or the slot is emptied. Anything
    /// that is not a book is refused.
    pub(super) fn bookshelf_set(&mut self, pos: P, n: usize, stack: ItemStack) {
        if !stack.is_empty() && !is_book(&stack) {
            return;
        }
        let Some(c) = self.stored(pos) else { return };
        if n >= c.items.len() || (stack.is_empty() && c.items[n].is_empty()) {
            return;
        }
        c.items[n] = stack;
        // `updateState`: the slot is remembered for comparators, the block shows its books.
        c.rest.insert("last_interacted_slot", Tag::Int(n as i32));
        let filled: Vec<bool> = c.items.iter().map(|s| !s.is_empty()).collect();
        self.stored_changed(pos);
        let state = self.bs(pos);
        let mut new = state;
        for (i, f) in filled.iter().enumerate() {
            new = kind::set_bool(new, SLOTS[i], *f);
        }
        self.set_block_flags(pos, new, fl::ALL);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::block(new));
    }

    /// `canPlaceItem`: a book, into an empty slot (the shelf holds one per slot).
    pub(super) fn bookshelf_accepts(&self, pos: P, n: usize, s: &ItemStack) -> bool {
        is_book(s) && self.containers.get(&pos).is_some_and(|c| c.items.get(n).is_some_and(|i| i.is_empty()))
    }

    /// `getAnalogOutputSignal`: the slot touched last, counted from one.
    pub(super) fn bookshelf_comparator(&self, pos: P) -> i32 {
        let slot = match self.containers.get(&pos) {
            Some(c) => c.rest.int("last_interacted_slot"),
            None => self.world.block_entity(pos[0], pos[1], pos[2]).and_then(|be| be.int("last_interacted_slot")),
        };
        slot.map_or(0, |s| s as i32 + 1)
    }
}
