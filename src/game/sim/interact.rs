//! Right-clicks a block answers itself (vanilla `BlockBehaviour.useItemOn` and
//! `useWithoutItem`) for the blocks of this area: signs and hanging signs so far. One
//! table lookup by block tells whether a block has such a behaviour, so the common click
//! (placing a block against stone) costs an array read here.

use super::update::P;
use super::*;
use crate::game::blockfx::{Act, Fx};
use crate::world::dim::Dim;
use std::sync::OnceLock;

/// What a block makes of a right-click.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Use {
    /// The block took the click (vanilla `SUCCESS` or `CONSUME`): nothing else happens.
    Done,
    /// The block passes (vanilla `PASS`): the held item is used on it.
    Pass,
}

/// Blocks with an interaction of their own, by vanilla block class.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ib {
    None,
    StandingSign,
    WallSign,
    CeilingHangingSign,
    WallHangingSign,
}

fn table() -> &'static [Ib] {
    static T: OnceLock<Vec<Ib>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        (0..r.blocks.len())
            .map(|i| match block_extra(i as u16).class {
                "StandingSignBlock" => Ib::StandingSign,
                "WallSignBlock" => Ib::WallSign,
                "CeilingHangingSignBlock" => Ib::CeilingHangingSign,
                "WallHangingSignBlock" => Ib::WallHangingSign,
                _ => Ib::None,
            })
            .collect()
    })
}

/// The interaction a state's block has.
#[inline]
pub(super) fn ib(state: u16) -> Ib {
    table()[registry().block_index(state) as usize]
}

/// What these features keep between ticks.
#[derive(Default)]
pub(super) struct State {
    /// Signs being edited: who may send their text (vanilla `playerWhoMayEdit`), and the
    /// side their editor opened on (true: the front).
    pub sign_editors: HashMap<(Dim, P), (i32, bool)>,
}

impl Sim {
    /// A right-click on `state` at `pos` with the stack in `slot` (vanilla `useItemOn`,
    /// then `useWithoutItem` for the main hand).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, face: u8, _cursor: [f32; 3]) -> Use {
        match ib(state) {
            Ib::None => Use::Pass,
            k @ (Ib::StandingSign | Ib::WallSign | Ib::CeilingHangingSign | Ib::WallHangingSign) => self.sign_use(id, hand, slot, pos, state, k, face),
        }
    }

    /// A request from a client of these features.
    pub(super) fn block_act(&mut self, id: i32, act: Act) {
        match act {
            Act::SignText { pos, front, lines } => self.sign_update(id, pos, front, lines),
            Act::BedrockSign { pos, front, back } => self.sign_update_bedrock(id, pos, &front, &back),
        }
    }

    /// A block was placed by a player (vanilla `setPlacedBy`).
    pub(super) fn block_placed_by(&mut self, id: i32, pos: P) {
        let state = self.bs(pos);
        if ib(state) != Ib::None {
            self.sign_placed(id, pos);
        }
    }

    /// A player left: nothing of theirs stays behind.
    pub(super) fn block_player_left(&mut self, id: i32) {
        if !self.bx.sign_editors.is_empty() {
            self.bx.sign_editors.retain(|_, e| e.0 != id);
        }
    }

    /// Take one item off the stack in `slot` unless the player is in creative (vanilla
    /// `ItemStack.consume`).
    pub(super) fn consume_one(&mut self, id: i32, slot: usize) {
        if let Some(p) = self.players.get_mut(&id) {
            if p.gamemode != 1 {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
        }
    }

    /// The arm swing of an outcome the server decided (vanilla `SUCCESS_SERVER`).
    pub(super) fn swing_server(&self, id: i32, hand: u8) {
        self.broadcast(Event::Fx(Fx::Swing { id, offhand: hand != 0 }));
    }

    /// A sound at a block: Java's sound event and Bedrock's resource pack sound name.
    pub(super) fn play_named(&self, p: P, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let range = 16.0 * volume.max(1.0) as f64;
        self.broadcast_near(at, range, Event::Sound { java, bedrock: "", pos: at, volume, pitch });
        if !bedrock.is_empty() {
            self.broadcast_near(at, range, Event::Fx(Fx::BedrockSound { name: bedrock, pos: at, volume, pitch }));
        }
    }
}
