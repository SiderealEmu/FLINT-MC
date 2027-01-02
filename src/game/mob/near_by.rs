//! Mobs near a Bedrock player whose line is good are told of in every tick.
//!
//! Everybody hears where a mob is every third tick, as vanilla's Java server says it, and the client
//! takes three ticks to get it there: what it shows is up to three ticks older than it need be. Mojang's Bedrock
//! server tells players of mobs closer than 22 blocks in every tick, to be there within one
//! (`far.rs` has the whole rule). That is three times as much to send, so here it goes to those whose line
//! has shown that it carries it (`net::tune::Tuner::plenty`).
//!
//! It is one more word about the mob, before all others of the tick, and the same for all of them
//! (`MobUpdate::Near`). Whoever took it lacks nothing when the word for everybody comes, and leaves that out;
//! whoever did not take it, because their line is busy right now, goes by that.

use super::track::{MobUpdate, Stance, pack_degrees};
use super::{Mob, MobType, far, types};

/// Closer than this, in blocks.
pub const NEAR: f64 = 22.0;
/// The chunks around a player in which such a mob can be.
pub const CHUNKS: i32 = 2;

/// What those near by were last told.
#[derive(Clone, Debug, Default)]
pub struct Told {
    pos: [f64; 3],
    turn: [u8; 3],
    ground: bool,
}

/// Whether a player at `eye` hears of a mob at `pos` in every tick.
pub fn is_near(pos: [f64; 3], eye: [f64; 3]) -> bool {
    (0..3).map(|k| (pos[k] - eye[k]).powi(2)).sum::<f64>() < NEAR * NEAR
}

/// After what a mob had to say in a tick went to `out`, from `first` on.
pub fn tick(m: &mut Mob, out: &mut Vec<MobUpdate>, first: usize) {
    if !types::get(m.shown_type()).has(MobType::LIVING) {
        return;
    }
    // (Who gets on or off something, or is put somewhere, is told of that first. The rest follows.)
    if out[first..].iter().any(|u| matches!(u, MobUpdate::Passengers { .. } | MobUpdate::Exact { .. } | MobUpdate::Move { sync: true, near: false, .. })) {
        return;
    }
    let placed = m.vehicle.is_none();
    let was = &m.tracker.near;
    let now = Told { pos: if placed { m.pos } else { was.pos }, turn: [m.pitch, m.yaw, m.head_yaw].map(pack_degrees), ground: m.on_ground };
    let bit = |differs: bool, bit: far::News| if differs { bit } else { 0 };
    let turned = (0..3).fold(0, |n, k| n | bit(was.turn[k] != now.turn[k], 8 << k));
    let news = far::gone(was.pos, now.pos) | turned | bit(was.ground != now.ground, far::GROUND);
    if news == 0 {
        return;
    }
    let at = Stance { ty: m.shown_type(), pos: now.pos, yaw: m.yaw, pitch: m.pitch, on_ground: m.on_ground };
    out.insert(first, MobUpdate::Near { id: m.id, head_yaw: m.head_yaw, at, news, placed });
    m.tracker.near = now;
}
