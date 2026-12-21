//! Bundles for Bedrock players.
//!
//! Bedrock does not send a bundle's contents inside the item. A bundle the player can open
//! carries a `bundle_id` in its NBT, and the stacks inside travel as a container of their
//! own: window 125, 64 slots, named `{dynamic container (63), bundle_id}`. The client asks
//! to fill or empty a bundle with the ordinary take and place actions of an item stack
//! request, naming that dynamic container on one side. What Mojang's Bedrock server 1.26.71
//! does was recorded with tools/bedrock_diff (the `bundle` script):
//!
//! - A bundle that reaches a slot of the player's view gets the next id (a counter from 0),
//!   and after the packet that carries the bundle an InventoryContent for window 125 with
//!   the bundle itself (id in its NBT, no stack id) as the storage item.
//! - An accepted request is answered with the dynamic slot in the response (the bundle's own
//!   slot is not listed), followed by an InventorySlot for window 125. A bundle keeps its id
//!   while the client moves it; moved between the inventory and an open container, its
//!   whole contents are sent again.
//! - Using the bundle in the hand throws one stack out per use: an InventorySlot for
//!   window 125, nothing for the bundle's own slot.
//! - ContainerRegistryCleanup for ids that are gone goes out late (seen right after the
//!   next id was handed out), so it is sent here with the next new bundle.
//!
//! Flint keeps a bundle as vanilla Java does, a list with the newest stack first and no
//! gaps. Bedrock slot `i` of `n` stacks is list entry `n - 1 - i`, so new stacks go to the
//! first free slot, which is where the client puts them. Mojang's Bedrock server keeps
//! gaps and never reorders; where that differs (a stack taken from the middle, a stack
//! added to one that is not the newest) the slots that changed are sent again.

use super::survival::{CURSOR, MENU_SLOTS, TRACKED};
use super::*;
use crate::bedrock::item;
use crate::game::inventory::{self, ReqSlot, StackAction};
use crate::game::menu::bundle;

/// `ContainerSlotType` of a dynamic container, and the window its contents are sent in.
pub(super) const SLOT_DYNAMIC: u8 = 63;
const WINDOW_DYNAMIC: u32 = 125;
/// Slots of a bundle's container.
const SIZE: usize = 64;

/// On the next flush: compare the contents with what the client has and send the slots
/// that changed.
const SYNC: u8 = 1;
/// Send the whole container.
const FULL: u8 = 2;
/// Send the bundle's own slot first: the client does not know its id yet.
const TELL: u8 = 4;

/// A bundle in a slot of this client's view.
struct Seen {
    /// Its tracked slot (an index of `Conn::inv`).
    at: usize,
    id: u32,
    /// The stack network id of its slot.
    stack: i32,
    /// What the client was last told is inside, in Bedrock's order, with stack ids.
    shown: Vec<(ItemStack, i32)>,
    /// The contents an answered request left, worked out for the response.
    next: Option<Vec<(ItemStack, i32)>>,
    todo: u8,
}

/// What an unanswered item stack request means for the bundles.
#[derive(Default)]
pub(super) struct Pending {
    /// Stacks it moves: (from, to, swapped), as tracked slots.
    pub(super) moves: Vec<(usize, usize, bool)>,
    /// Bundle slots it names: (bundle id, slot).
    named: Vec<(u32, u8)>,
}

#[derive(Default)]
pub(super) struct Bundles {
    seen: Vec<Seen>,
    next_id: u32,
    /// Ids whose bundle left the view, not yet cleaned up on the client.
    gone: Vec<u32>,
    /// An id was handed out since the last flush.
    fresh: bool,
    pending: HashMap<i32, Pending>,
}

/// The same bundle with other contents (or the same).
fn same_bundle(a: &ItemStack, b: &ItemStack) -> bool {
    if !bundle::is_bundle(a) || !bundle::is_bundle(b) || a.id != b.id {
        return false;
    }
    let (mut x, mut y) = (a.clone(), b.clone());
    bundle::set_items(&mut x, &[]);
    bundle::set_items(&mut y, &[]);
    x.stacks_with(&y)
}

/// Tracked slot -> the slot as requests to the game name it.
fn req_of(at: usize) -> Option<ReqSlot> {
    match at {
        CURSOR => Some(ReqSlot::Cursor),
        i if i < inventory::SIZE => Some(ReqSlot::Slot(i as u8)),
        i if i >= TRACKED && i - TRACKED < MENU_SLOTS => Some(ReqSlot::Menu((i - TRACKED) as u8)),
        _ => None,
    }
}

impl Conn {
    /// Whether a slot's stack network id may stay: a bundle that only changed inside.
    pub(super) fn bundle_same(&self, old: &ItemStack, new: &ItemStack) -> bool {
        same_bundle(old, new)
    }

    /// A tracked slot was given a stack (every slot the client is told about passes here).
    pub(super) fn bundle_track(&mut self, at: usize, s: &ItemStack, stack: i32) {
        let b = &mut self.bundles;
        let is = bundle::is_bundle(s);
        if b.seen.is_empty() && !is {
            return;
        }
        let pos = b.seen.iter().position(|e| e.at == at);
        match (pos, is) {
            (Some(p), true) => {
                b.seen[p].stack = stack;
                b.seen[p].todo |= SYNC;
            }
            (None, true) => {
                b.seen.push(Seen { at, id: b.next_id, stack, shown: Vec::new(), next: None, todo: FULL });
                b.next_id += 1;
                b.fresh = true;
            }
            (Some(p), false) => {
                let e = b.seen.remove(p);
                b.gone.push(e.id);
            }
            (None, false) => {}
        }
    }

    /// The bundle id to write into the item with this stack network id.
    pub(super) fn bundle_tag(&self, stack: i32) -> Option<u32> {
        if stack == 0 {
            return None;
        }
        self.bundles.seen.iter().find(|e| e.stack == stack).map(|e| e.id)
    }

    /// The open screen's slots are forgotten (another screen opens, or it closed).
    pub(super) fn bundle_screen_gone(&mut self) {
        let b = &mut self.bundles;
        let mut i = 0;
        while i < b.seen.len() {
            if b.seen[i].at >= TRACKED {
                let e = b.seen.remove(i);
                b.gone.push(e.id);
            } else {
                i += 1;
            }
        }
    }

    /// A take or place action with a bundle's container on one side: the action for the
    /// game, with the bundle named by the slot it lies in.
    pub(super) fn bundle_action(&mut self, count: u8, other: Option<ReqSlot>, id: Option<u32>, slot: u8, into: bool, p: &mut Pending) -> Option<(ReqSlot, StackAction)> {
        let e = self.bundles.seen.iter().find(|e| Some(e.id) == id)?;
        let holder = req_of(e.at)?;
        let other = other?;
        if slot as usize >= SIZE {
            return None;
        }
        p.named.push((e.id, slot));
        Some((holder, if into { StackAction::BundleIn { count, from: other, bundle: holder } } else { StackAction::BundleOut { count, bundle: holder, slot, to: other } }))
    }

    /// Remember what a request sent to the game does to bundles until its answer comes.
    pub(super) fn bundle_pending(&mut self, req: i32, p: Pending) {
        if self.bundles.seen.is_empty() {
            return;
        }
        if self.bundles.pending.len() >= 64 {
            self.bundles.pending.clear();
        }
        self.bundles.pending.insert(req, p);
    }

    /// A request was answered. If it was accepted the client has moved its bundles the way
    /// the request said, ids and all. Returns the bundle slots the request named.
    pub(super) fn bundle_answered(&mut self, req: i32, ok: bool) -> Vec<(u32, u8)> {
        let Some(p) = self.bundles.pending.remove(&req) else { return Vec::new() };
        if !ok {
            return Vec::new();
        }
        let seen = &mut self.bundles.seen;
        for &(from, to, swap) in &p.moves {
            let a = seen.iter().position(|e| e.at == from);
            let b = seen.iter().position(|e| e.at == to);
            let crossed = (from >= TRACKED) != (to >= TRACKED);
            match (a, b) {
                (Some(a), None) => {
                    seen[a].at = to;
                    seen[a].todo |= if crossed { FULL } else { 0 };
                }
                (None, Some(b)) if swap => {
                    seen[b].at = from;
                    seen[b].todo |= if crossed { FULL } else { 0 };
                }
                (Some(a), Some(b)) if swap => {
                    seen[a].at = to;
                    seen[b].at = from;
                }
                _ => {}
            }
        }
        p.named
    }

    /// The id of the bundle the client holds in a tracked slot.
    pub(super) fn bundle_known(&self, at: usize) -> Option<u32> {
        self.bundles.seen.iter().find(|e| e.at == at).map(|e| e.id)
    }

    /// A response left a bundle in a slot whose id the client was never told (one made in
    /// the creative screen or crafted): its slot has to be sent after the response.
    pub(super) fn bundle_tell(&mut self, at: usize) {
        if let Some(e) = self.bundles.seen.iter_mut().find(|e| e.at == at) {
            e.todo |= TELL;
        }
    }

    /// The bundle's own slot, with its id.
    fn bundle_own_slot(&mut self, at: usize, holder: &ItemStack, stack: i32, id: u32) {
        let Some((window, slot)) = self.tracked_window_slot(at) else { return };
        self.send(INVENTORY_SLOT, |b| {
            b.uvar(window);
            b.uvar(slot);
            b.bool(false); // no container name
            b.bool(false); // no storage item
            item::write_instance_bundle(b, holder, stack, Some(id));
        });
    }

    /// What is inside a bundle now, slot by slot in Bedrock's order, each stack with the
    /// stack network id it keeps or gets.
    fn bundle_layout(&mut self, idx: usize) -> Vec<(ItemStack, i32)> {
        let e = &self.bundles.seen[idx];
        let mut now = bundle::items(&self.inv[e.at].0);
        now.reverse();
        now.truncate(SIZE);
        let mut out = Vec::with_capacity(now.len());
        for (k, s) in now.into_iter().enumerate() {
            let id = match self.bundles.seen[idx].shown.get(k) {
                Some((old, id)) if old.stacks_with(&s) => *id,
                _ => {
                    self.next_stack_id += 1;
                    self.next_stack_id
                }
            };
            out.push((s, id));
        }
        out
    }

    /// For a response: what the named slot of a bundle holds after the request (count and
    /// stack network id).
    pub(super) fn bundle_slot_info(&mut self, id: u32, slot: u8) -> (u8, i32) {
        let Some(idx) = self.bundles.seen.iter().position(|e| e.id == id) else { return (0, 0) };
        if self.bundles.seen[idx].next.is_none() {
            let lay = self.bundle_layout(idx);
            self.bundles.seen[idx].next = Some(lay);
        }
        let e = &mut self.bundles.seen[idx];
        e.todo |= SYNC;
        e.next.as_ref().and_then(|l| l.get(slot as usize)).map_or((0, 0), |(s, id)| (s.count, *id))
    }

    /// Send what changed in the bundles since the last flush. Called after the packets that
    /// carry the bundles themselves.
    pub(super) fn bundle_flush(&mut self) {
        if self.bundles.seen.iter().all(|e| e.todo == 0) && !(self.bundles.fresh && !self.bundles.gone.is_empty()) {
            self.bundles.fresh = false;
            return;
        }
        for idx in 0..self.bundles.seen.len() {
            let todo = self.bundles.seen[idx].todo;
            if todo == 0 {
                continue;
            }
            let lay = match self.bundles.seen[idx].next.take() {
                Some(l) => l,
                None => self.bundle_layout(idx),
            };
            let e = &mut self.bundles.seen[idx];
            let old = std::mem::replace(&mut e.shown, lay.clone());
            e.todo = 0;
            let (at, id, stack) = (e.at, e.id, e.stack);
            let holder = self.inv[at].0.clone();
            if todo & TELL != 0 {
                self.bundle_own_slot(at, &holder, stack, id);
            }
            let name = |b: &mut Vec<u8>| {
                b.u8(SLOT_DYNAMIC);
                b.bool(true);
                b.u32_le(id);
            };
            if todo & FULL != 0 {
                self.send(INVENTORY_CONTENT, |b| {
                    b.uvar(WINDOW_DYNAMIC);
                    b.uvar(SIZE as u32);
                    for k in 0..SIZE {
                        match lay.get(k) {
                            Some((s, sid)) => item::write_instance(b, s, *sid),
                            None => item::write_instance(b, &ItemStack::EMPTY, 0),
                        }
                    }
                    name(b);
                    item::write_instance_bundle(b, &holder, 0, Some(id));
                });
                continue;
            }
            for k in 0..old.len().max(lay.len()) {
                let same = match (old.get(k), lay.get(k)) {
                    (Some((a, _)), Some((b, _))) => a.count == b.count && a.stacks_with(b),
                    (None, None) => true,
                    _ => false,
                };
                if same {
                    continue;
                }
                self.send(INVENTORY_SLOT, |b| {
                    b.uvar(WINDOW_DYNAMIC);
                    b.uvar(k as u32);
                    b.bool(true);
                    name(b);
                    b.bool(true);
                    item::write_instance_bundle(b, &holder, 0, Some(id));
                    match lay.get(k) {
                        Some((s, sid)) => item::write_instance(b, s, *sid),
                        None => item::write_instance(b, &ItemStack::EMPTY, 0),
                    }
                });
            }
        }
        if self.bundles.fresh && !self.bundles.gone.is_empty() {
            let gone = std::mem::take(&mut self.bundles.gone);
            self.send(CONTAINER_REGISTRY_CLEANUP, |b| {
                b.uvar(gone.len() as u32);
                for id in &gone {
                    b.u8(SLOT_DYNAMIC);
                    b.bool(true);
                    b.u32_le(*id);
                }
            });
        }
        self.bundles.fresh = false;
    }
}
