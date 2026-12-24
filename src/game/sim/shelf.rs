//! Shelves (vanilla `ShelfBlock`, `SideChainPartBlock` and `ShelfBlockEntity`): three
//! stacks shown on the front. A click on a slot swaps the held stack with it. A powered
//! shelf joins powered neighbours that face the same way into a row of up to three, and a
//! click then swaps the row with the right end of the hotbar. A comparator behind a shelf
//! reads which slots are filled. Hoppers and `/item` reach the three slots.

use super::interact::{hit_slot, Use};
use super::update::{NORTH, P, clockwise, counter_clockwise, fl, rel};
use super::*;

/// `SideChainPart`: where a shelf sits in its row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Unconnected,
    Right,
    Center,
    Left,
}

impl Part {
    fn of(state: u16) -> Part {
        match kind::value(state, "side_chain") {
            Some("right") => Part::Right,
            Some("center") => Part::Center,
            Some("left") => Part::Left,
            _ => Part::Unconnected,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Part::Unconnected => "unconnected",
            Part::Right => "right",
            Part::Center => "center",
            Part::Left => "left",
        }
    }

    fn connected(self) -> bool {
        self != Part::Unconnected
    }

    /// `isConnectionTowards`.
    fn towards(self, end: Part) -> bool {
        self == Part::Center || self == end
    }

    fn chain_end(self) -> bool {
        self != Part::Center
    }

    fn connected_right(self) -> Part {
        if matches!(self, Part::Unconnected | Part::Left) { Part::Left } else { Part::Center }
    }

    fn connected_left(self) -> Part {
        if matches!(self, Part::Unconnected | Part::Right) { Part::Right } else { Part::Center }
    }

    fn disconnected_right(self) -> Part {
        if matches!(self, Part::Unconnected | Part::Left) { Part::Unconnected } else { Part::Right }
    }

    fn disconnected_left(self) -> Part {
        if matches!(self, Part::Unconnected | Part::Right) { Part::Unconnected } else { Part::Left }
    }
}

fn facing(state: u16) -> u8 {
    kind::get_dir(state, "facing").unwrap_or(NORTH)
}

fn powered(state: u16) -> bool {
    kind::get_bool(state, "powered")
}

/// `isConnectable`: a powered shelf.
fn connectable(state: u16) -> bool {
    kind::of(state) == Kind::Shelf && powered(state)
}

const MAX_CHAIN: usize = 3;

impl Sim {
    // ---------- rows of powered shelves ----------

    /// `Neighbors.left(steps)` and `right(steps)`: the block that many steps along the row,
    /// and its part if it is a powered shelf facing the same way.
    fn shelf_neighbor(&self, center: P, facing_dir: u8, left: bool, steps: i32) -> (P, Option<Part>) {
        let d = if left { clockwise(facing_dir) } else { counter_clockwise(facing_dir) };
        let mut p = center;
        for _ in 0..steps {
            p = rel(p, d);
        }
        let st = self.bs(p);
        (p, (connectable(st) && facing(st) == facing_dir).then(|| Part::of(st)))
    }

    /// `getAllBlocksConnectedTo`: the row a powered shelf belongs to, from its left end.
    pub(super) fn shelf_chain(&self, pos: P) -> Vec<P> {
        let state = self.bs(pos);
        if !connectable(state) {
            return Vec::new();
        }
        let f = facing(state);
        let mut out = std::collections::VecDeque::from([pos]);
        for (left, end) in [(true, Part::Left), (false, Part::Right)] {
            for steps in 1..MAX_CHAIN as i32 {
                let (np, part) = self.shelf_neighbor(pos, f, left, steps);
                let Some(part) = part else { break };
                if part.towards(end) {
                    if left {
                        out.push_front(np);
                    } else {
                        out.push_back(np);
                    }
                }
                if part.chain_end() {
                    break;
                }
            }
        }
        out.into()
    }

    /// `setPart`.
    fn shelf_set_part(&mut self, pos: P, part: Part) {
        let state = self.bs(pos);
        if kind::of(state) == Kind::Shelf && Part::of(state) != part {
            self.set_block_flags(pos, kind::set_str(state, "side_chain", part.name()), fl::ALL);
        }
    }

    /// `updateSelfAndNeighborsOnPoweringUp`: a shelf that just got power joins the rows
    /// beside it while the row stays within three.
    fn shelf_powering_up(&mut self, state: u16, pos: P, old: u16) {
        if !connectable(state) {
            return;
        }
        // `isBeingUpdatedByNeighbor`: a neighbour is changing this shelf's part.
        if Part::of(state).connected() || (connectable(old) && Part::of(old).connected()) {
            return;
        }
        let f = facing(state);
        let (lp, lpart) = self.shelf_neighbor(pos, f, true, 1);
        let (rp, rpart) = self.shelf_neighbor(pos, f, false, 1);
        let left_chain = if lpart.is_some() { self.shelf_chain(lp).len() } else { 0 };
        let right_chain = if rpart.is_some() { self.shelf_chain(rp).len() } else { 0 };
        let mut part = Part::Unconnected;
        let mut len = 1;
        if let Some(lpart) = lpart.filter(|_| left_chain > 0 && len + left_chain <= MAX_CHAIN) {
            part = part.connected_left();
            self.shelf_set_part(lp, lpart.connected_right());
            len += left_chain;
        }
        if let Some(rpart) = rpart.filter(|_| right_chain > 0 && len + right_chain <= MAX_CHAIN) {
            part = part.connected_right();
            self.shelf_set_part(rp, rpart.connected_left());
        }
        self.shelf_set_part(pos, part);
    }

    /// `updateNeighborsAfterPoweringDown`: the shelves beside this one let go of it.
    fn shelf_powering_down(&mut self, state: u16, pos: P) {
        let f = facing(state);
        let (lp, lpart) = self.shelf_neighbor(pos, f, true, 1);
        if let Some(part) = lpart {
            self.shelf_set_part(lp, part.disconnected_right());
        }
        let (rp, rpart) = self.shelf_neighbor(pos, f, false, 1);
        if let Some(part) = rpart {
            self.shelf_set_part(rp, part.disconnected_left());
        }
    }

    /// `onPlace` (also when only the state changed).
    pub(super) fn shelf_on_place(&mut self, state: u16, pos: P, old: u16) {
        if powered(state) {
            self.shelf_powering_up(state, pos, old);
        } else {
            self.shelf_powering_down(state, pos);
        }
    }

    /// `affectNeighborsAfterRemoval`.
    pub(super) fn shelf_after_removal(&mut self, old: u16, pos: P) {
        self.update_neighbour_for_output_signal(pos, kind::block(old));
        self.shelf_powering_down(old, pos);
    }

    /// `neighborChanged`: the shelf follows the redstone signal around it.
    pub(super) fn shelf_neighbor_changed(&mut self, state: u16, pos: P) {
        let signal = self.has_neighbor_signal(pos);
        if powered(state) == signal {
            return;
        }
        let mut new = kind::set_bool(state, "powered", signal);
        if !signal {
            new = kind::set_str(new, "side_chain", Part::Unconnected.name());
        }
        self.set_block_flags(pos, new, fl::ALL);
        if signal {
            self.play_block(pos, "block.shelf.activate", "activate", state, 1.0, 1.0);
            self.game_event_at(GameEvent::BlockActivate, pos, GameCtx::block(new));
        } else {
            self.play_block(pos, "block.shelf.deactivate", "deactivate", state, 1.0, 1.0);
            self.game_event_at(GameEvent::BlockDeactivate, pos, GameCtx::block(new));
        }
    }

    /// `getStateForPlacement`: a shelf placed next to a signal starts powered.
    pub(super) fn shelf_placement_state(&self, state: u16, pos: P) -> u16 {
        kind::set_bool(state, "powered", self.has_neighbor_signal(pos))
    }

    // ---------- items ----------

    /// `ShelfBlockEntity.setChanged(event)`: comparators look again, the change is heard,
    /// and everyone near is sent the shelf with its items.
    fn shelf_changed(&mut self, pos: P, event: Option<GameEvent>) {
        self.stored_changed(pos);
        if let Some(ev) = event {
            let state = self.bs(pos);
            self.game_event_at(ev, pos, GameCtx::block(state));
        }
        self.mark_changed(pos);
    }

    /// `ShelfBlockEntity.setChanged`, when a command gave the shelf other data.
    pub(in crate::game::sim) fn shelf_heard(&mut self, pos: P) {
        self.game_event_at(GameEvent::BlockActivate, pos, GameCtx::block(self.bs(pos)));
    }

    /// A slot set from outside (a hopper, `/item`): `setItem`, then `setChanged`.
    pub(super) fn shelf_set(&mut self, pos: P, n: usize, stack: ItemStack) {
        let Some(c) = self.stored(pos) else { return };
        if n >= c.items.len() {
            return;
        }
        c.items[n] = stack;
        self.shelf_changed(pos, Some(GameEvent::BlockActivate));
    }

    /// `useItemOn` (the main hand only; a shelf has no `useWithoutItem`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn shelf_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, face: u8, cursor: [f32; 3]) -> Use {
        if hand != 0 {
            return Use::Pass;
        }
        let Some(n) = hit_slot(state, face, cursor, 1, 3) else { return Use::Pass };
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let creative = p.gamemode == 1;
        if !powered(state) {
            // `swapSingleItem`: the held stack and the slot's change places.
            let held = p.inv.slots[slot].clone();
            let Some(c) = self.stored(pos) else { return Use::Pass };
            let removed = std::mem::replace(&mut c.items[n], held.clone());
            let back = if creative && removed.is_empty() { held.clone() } else { removed.clone() };
            let silent = !back.is_empty() && !back.vibrates();
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.set(slot, back);
            }
            self.shelf_changed(pos, (!silent).then_some(GameEvent::ItemInteractFinish));
            if !removed.is_empty() {
                if held.is_empty() {
                    self.play_block(pos, "block.shelf.take_item", "place_item", state, 1.0, 1.0);
                } else {
                    self.play_block(pos, "block.shelf.single_swap", "single_swap", state, 1.0, 1.0);
                }
            } else {
                if held.is_empty() {
                    return Use::Pass;
                }
                self.play_block(pos, "block.shelf.place_item", "place_item", state, 1.0, 1.0);
            }
            self.swing_server(id);
            return Use::Done;
        }
        // `swapHotbar`: the row of shelves and the right end of the hotbar change places.
        let chain = self.shelf_chain(pos);
        let mut any = false;
        for (i, &part) in chain.iter().enumerate() {
            if self.stored(part).is_none() {
                continue;
            }
            for s in 0..3usize {
                let Some(hotbar) = (9usize).checked_sub((chain.len() - i) * 3).map(|base| base + s) else { continue };
                let Some(p) = self.players.get_mut(&id) else { return Use::Done };
                let placed = p.inv.slots[hotbar].clone();
                let Some(c) = self.containers.get_mut(&part) else { continue };
                let removed = std::mem::replace(&mut c.items[s], placed.clone());
                if !placed.is_empty() || !removed.is_empty() {
                    if let Some(p) = self.players.get_mut(&id) {
                        p.inv.set(hotbar, removed);
                    }
                    any = true;
                }
            }
            self.shelf_changed(part, Some(GameEvent::EntityInteract));
        }
        if !any {
            return Use::Done;
        }
        self.play_block(pos, "block.shelf.multi_swap", "multi_swap", state, 1.0, 1.0);
        self.swing_server(id);
        Use::Done
    }

    /// `getAnalogOutputSignal` for a comparator that reads towards `d`: only one behind the
    /// shelf reads it, a bit for each filled slot.
    pub(super) fn shelf_comparator(&self, state: u16, pos: P, d: u8) -> i32 {
        if d != facing(state) {
            return 0;
        }
        let bits = |items: &[ItemStack]| items.iter().take(3).enumerate().map(|(i, s)| (!s.is_empty() as i32) << i).sum();
        match self.containers.get(&pos) {
            Some(c) => bits(&c.items),
            None => {
                let be = self.world.block_entity(pos[0], pos[1], pos[2]);
                bits(&super::container::read_items(be.as_ref().and_then(|b| b.list("Items")), 3))
            }
        }
    }
}
