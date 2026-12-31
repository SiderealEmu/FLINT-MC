//! One press of the use button with both hands.
//!
//! The button clicks with the main hand and then, if that did nothing, with the off hand. The
//! game decides that by itself, and it cannot know everything: a Bedrock game that may use
//! anything from the off hand (`[combat] bedrock_offhand`) sends both clicks whenever it does not
//! see a use for the item in the main hand, also at a crafting table, and neither game knows what
//! a plugin does with a click. So what the main hand did is remembered for a moment, and what the
//! off hand does in the same press is left undone and put right on the player's screen. Mojang's
//! Bedrock server does the same (script `bothhands` of tools/bedrock_diff).
//!
//! A Java game knows vanilla's rules, and vanilla takes both of its clicks: there only what a
//! plugin did ends the press.

use super::*;

/// How many ticks after the main hand's click the off hand's may come.
const SAME_PRESS: u64 = 2;

/// Whether the main hand eats, draws a bow or the like (but a Bedrock player's shield, which goes up
/// by sneaking, leaves the button free).
fn main_in_use(p: &Player) -> bool {
    p.using.as_ref().is_some_and(|u| u.hand == 0) && !p.inv.held().is_shield()
}

impl Sim {
    /// How many screens plugins have shown so far, for `main_hand_clicked`.
    pub(super) fn screens_shown(&self) -> u32 {
        self.plugins.screens.next
    }

    /// The main hand's click was handled; `shown`: `screens_shown` before it. `begins`: such a
    /// click is the first of its press (one at a block or a creature).
    pub(super) fn main_hand_clicked(&mut self, id: i32, shown: u32, begins: bool) {
        let by_plugin = self.click.refused || self.screens_shown() != shown;
        let (did, tick) = (self.click.done || self.block_answered.is_some(), self.tick);
        let Some(p) = self.players.get_mut(&id) else { return };
        let bedrock = p.snap.edition == Edition::Bedrock;
        let in_use = main_in_use(p);
        if by_plugin || bedrock && (did || in_use || p.menu.kind != MenuKind::Inventory) {
            p.main_did = Some(tick);
        } else if begins {
            p.main_did = None;
        }
    }

    /// Whether the main hand has done something in this press already, so that this click of the
    /// off hand is not to be. What its game did by itself with the item is put right.
    pub(super) fn main_hand_did(&mut self, id: i32) -> bool {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return false };
        if p.main_did.is_none_or(|t| tick - t > SAME_PRESS) && !(p.snap.edition == Edition::Bedrock && main_in_use(p)) {
            return false;
        }
        p.inv.dirty |= 1 << inventory::OFFHAND;
        if p.using.is_none() {
            p.send(Event::Using { id, hand: None });
        }
        true
    }
}
