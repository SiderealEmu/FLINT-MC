//! Mobs with nothing to do: item frames, paintings, lead knots, displays, interactions and markers.
//! Their turns only count, and players are told nothing of them but, for some, once in three
//! seconds where they still are. So how many turns pass until there is more is known beforehand,
//! and the list of mobs leaves them out until then (`sim/at_rest.rs`).
//!
//! What a turn or `track::changes` does to one of these has to be known here, too: whoever is woken
//! is brought to where it would be now (`catch_up`). The test `those_at_rest_miss_nothing`
//! holds the two ways to each other.

use super::kinds::Kind;
use super::types_gen::{base, id};
use super::{Mob, decor, track};

/// What passed one by while it was left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Missed {
    /// Turns it would have had.
    pub turns: u32,
    /// Times that players would have been told of it (`track::changes`).
    pub rounds: u32,
}

/// Whether it may be of those at all.
#[inline]
pub fn may_rest(m: &Mob) -> bool {
    decor::display::is_inert(m.ty, m.t.base) || (m.t.base & base::BLOCKATTACHEDENTITY != 0 && m.ty != id::CUSHION)
}

/// How many turns of one that `may_rest` only count, from the next one on. (None: something is going
/// on.)
fn idle_turns(m: &Mob) -> Option<u32> {
    let still = m.old_pos == m.pos && m.old_yaw == m.yaw && m.old_look == [m.head_yaw, m.pitch] && m.spared <= 0;
    if !still || m.age < 2 || m.removed || m.dead || m.solid || m.vehicle.is_some() || !m.passengers.is_empty() || m.portal.inside.is_some() {
        return None;
    }
    match &m.kind {
        Kind::Hanging(h) if decor::is_frame(m.ty) && h.indexed != Some(h.pos) => None,
        // (With the 101st it looks at its wall.)
        Kind::Hanging(h) => Some((decor::LOOKS_EVERY - h.since_check).max(0) as u32),
        _ => Some(u32::MAX),
    }
}

/// How much of what comes one that `may_rest` can miss. `None`: nothing.
pub fn may_miss(m: &Mob) -> Option<Missed> {
    if m.effects_dirty || m.unheard || m.seen_by.is_some() || m.body.is_some() || decor::moving::lead(m).is_some() {
        return None;
    }
    let can = Missed { turns: idle_turns(m)?, rounds: track::silent_rounds(m)? };
    (can.turns > 1 && can.rounds > 1).then_some(can)
}

/// It is as if it had not been left out.
pub fn catch_up(m: &mut Mob, missed: Missed) {
    m.age = m.age.wrapping_add(missed.turns);
    if let Kind::Hanging(h) = &mut m.kind {
        h.since_check += missed.turns as i32;
    }
    track::rounds_missed(m, missed.rounds);
}
