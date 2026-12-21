//! Bundles in the world (vanilla `BundleItem.use`, `onUseTick`, `dropContent` and the
//! sounds of `BundleItem`): holding use with a bundle in hand throws its stacks out one at
//! a time, the first at once, the next after twelve ticks and then one every other tick.
//! What happens to a bundle in a screen is in `menu/bundle.rs`.

use super::*;
use crate::game::menu::bundle::{self, Contents};
use crate::nbt::Tag;

/// `BundleItem.getUseDuration`.
const USE_TICKS: u64 = 200;
/// `TICKS_AFTER_FIRST_THROW` and `TICKS_BETWEEN_THROWS`.
const AFTER_FIRST: u64 = 10;
const BETWEEN: u64 = 2;

impl Sim {
    /// A bundle sound made by a player's own click or use (`Player.playSound`): everyone
    /// near hears it but the player, whose client plays it on its own. Bedrock players get
    /// nothing: Mojang's Bedrock server sends these sounds to nobody.
    pub(super) fn bundle_sound(&mut self, id: i32, kind: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let (java, volume, pitch) = match kind {
            bundle::INSERT => ("item.bundle.insert", 0.8, 0.8 + fastrand::f32() * 0.4),
            bundle::INSERT_FAIL => ("item.bundle.insert_fail", 1.0, 1.0),
            _ => ("item.bundle.remove_one", 0.8, 0.8 + fastrand::f32() * 0.4),
        };
        self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java, bedrock: "", pos, volume, pitch });
    }

    /// Java `bundle_item_selected`: the player scrolled to a stack in a bundle's tooltip.
    pub(super) fn bundle_select(&mut self, id: i32, slot: i32, index: i32) {
        if index < -1 {
            return;
        }
        self.with_view(id, |v| v.bundle_select(slot, index));
    }

    /// `BundleItem.use`: a player starts using the bundle in a hand; the first stack flies
    /// out at once. True when the item in that hand is a bundle.
    pub(super) fn bundle_use(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.is_empty() || !bundle::is_bundle_item(stack.info().name) {
            return false;
        }
        if p.snap.edition == Edition::Bedrock {
            // Bedrock has no holding: every use throws one stack out (Mojang's Bedrock
            // server, checked with tools/bedrock_diff).
            self.bundle_drop(id, hand);
            return true;
        }
        p.using = Some(Using { hand, start: self.tick, item: stack.id });
        self.broadcast(Event::Using { id, hand: Some(hand) });
        self.bundle_drop(id, hand);
        true
    }

    /// `BundleItem.onUseTick` for the ticks after the first: the next stacks follow while
    /// the player keeps using, and the use ends by itself after ten seconds.
    pub(super) fn bundle_use_tick(&mut self, id: i32) {
        let Some(u) = self.players.get(&id).and_then(|p| p.using.as_ref()) else { return };
        let (held, hand) = (self.tick.saturating_sub(u.start), u.hand);
        if held >= USE_TICKS {
            self.stop_using(id);
        } else if held > AFTER_FIRST && held % BETWEEN == 0 {
            self.bundle_drop(id, hand);
        }
    }

    /// Whether a dropped item holds other items that outlive it.
    pub(super) fn item_spills(stack: &ItemStack) -> bool {
        bundle::is_bundle(stack) || stack.component("container").is_some()
    }

    /// `BundleItem.onDestroyed` and `BlockItem.onDestroyed` (`ItemUtils.onContainerDestroyed`):
    /// a dropped bundle or filled shulker box was destroyed, and what it held is left behind
    /// as items of its own.
    pub(super) fn item_destroyed(&mut self, pos: [f64; 3], stack: &ItemStack) {
        let mut inside = if bundle::is_bundle(stack) { bundle::items(stack) } else { Vec::new() };
        if let Some(Tag::List(_, slots)) = stack.component("container") {
            inside.extend(slots.iter().filter_map(|t| t.as_compound()?.compound("item")).map(ItemStack::from_nbt).filter(|s| !s.is_empty()));
        }
        for s in inside {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(pos, vel, Body::Item { stack: s, pickup_delay: 0 });
        }
    }

    /// `BundleItem.dropContent`: the first stack leaves the bundle and is thrown the way a
    /// player drops an item.
    fn bundle_drop(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let mut stack = p.inv.slots[slot].clone();
        if !bundle::is_bundle(&stack) {
            return;
        }
        let Some(mut c) = Contents::open(&stack, None) else { return };
        let Some(out) = c.remove_one() else { return };
        c.store(&mut stack);
        let item = stack.id;
        let at = [p.snap.pos.x.floor() + 0.5, p.snap.pos.y.floor() + 0.5, p.snap.pos.z.floor() + 0.5];
        let body = [p.snap.pos.x, p.snap.pos.y + 0.9, p.snap.pos.z];
        p.inv.set(slot, stack);
        self.bundle_sound(id, bundle::REMOVE_ONE);
        self.drop_stats(id, &out);
        self.throw_from(id, out, false);
        let pitch = 0.8 + fastrand::f32() * 0.4;
        self.broadcast_near(at, 16.0, Event::Sound { java: "item.bundle.drop_contents", bedrock: "", pos: at, volume: 0.8, pitch });
        // Bedrock: the player's own sound, from the middle of the body (as Mojang's server sends it).
        self.broadcast_near(body, 16.0, Event::PlayerSound { id, pos: body, name: "bundle.drop_contents" });
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
    }
}
