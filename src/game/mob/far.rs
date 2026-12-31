//! Mobs far from a Bedrock player are told of half as often.
//!
//! Mojang's own Bedrock server says where a mob is every (blocks to the player / 11) ticks and lets
//! the client take as many ticks to get it there (`MoveActorDelta`'s ticks): every tick close by,
//! every third at 33 blocks, every sixth from 66 on, and that is as seldom as it gets. Here everybody
//! hears of a mob every third tick, as vanilla has it; Bedrock players at least [`FAR`] away do every
//! sixth, which for a mob on natural land is most of the time.
//!
//! And what no client shows, how much air a mob has left, Bedrock players hear on those ticks only,
//! however near it is.
//!
//! What they are told is the same for all of them, so its packet is made once too: every sixth tick
//! a mob that did anything says what of it is new since the last time (`MobUpdate::Far`). A client that
//! was told something else meanwhile, because its player came closer or went away, is told
//! what it lacks (`Shown::follow`).

use super::track::{MobUpdate, Stance};
use super::types_gen::id;
use super::{Mob, MobType, types};

/// From here on it is every sixth tick.
pub const FAR: f64 = 66.0;
/// So often.
pub const EVERY: u16 = 6;

/// What a move says anew: a bit for x, y, z, pitch, yaw, the head's yaw, and whether it stands on
/// something (which is always said, and alone makes a move worth telling).
pub type News = u8;
pub const TURN: News = 0b11000;
pub const HEAD: News = 0b100000;
pub const GROUND: News = 0b1000000;
pub const ALL: News = 0b1111111;

/// Which of x, y and z differ to a client.
pub fn gone(from: [f64; 3], to: [f64; 3]) -> News {
    (0..3).filter(|&k| from[k] as f32 != to[k] as f32).fold(0, |n, k| n | 1 << k)
}

/// What those far away were last told.
#[derive(Clone, Debug, Default)]
pub struct Told {
    pos: [f64; 3],
    pitch: u8,
    yaw: u8,
    head: u8,
    ground: bool,
    /// The others were told something since.
    due: bool,
    /// Its air changed since.
    air: bool,
}

#[cfg(test)]
impl super::track::Tracker {
    /// Whether everybody has just been told all there is.
    pub fn far_now(&self) -> bool {
        (self.ticks - 1) % EVERY as i32 == 0
    }
}

/// Whether a player at `eye` can wait for the next `Far` instead of being told this. (A teleport is told
/// to all at once.)
pub fn waits(u: &MobUpdate, eye: [f64; 3]) -> bool {
    if let MobUpdate::Move { sync: true, near: false, .. } = u {
        return false;
    }
    u.stance().is_some_and(|at| types::get(at.ty).has(MobType::LIVING) && (0..3).map(|k| (at.pos[k] - eye[k]).powi(2)).sum::<f64>() >= FAR * FAR)
}

/// Whether a display goes by itself on Bedrock when it rides something: what shows it there does
/// not stand where the display is, but where its transformation has it, and no seat could say so.
pub fn goes_alone(ty: u16) -> bool {
    matches!(ty, id::ITEM_DISPLAY | id::BLOCK_DISPLAY)
}

/// How many of the next ticks have nothing to say here, if nothing happens to the mob.
pub fn silent(m: &Mob) -> i32 {
    let (far, every) = (&m.tracker.far, EVERY as i32);
    if far.due || far.air { (-m.tracker.ticks).rem_euclid(every) } else { i32::MAX }
}

/// After what a mob had to say in a tick went to `out`, from `first` on.
pub fn tick(m: &mut Mob, out: &mut Vec<MobUpdate>, first: usize) {
    if goes_alone(m.ty) {
        let told = &mut m.tracker.far.pos;
        if m.vehicle.is_none() {
            // (Everybody hears of its moves then, and what was told before is worth nothing.)
            if !told[0].is_nan() {
                told[0] = f64::NAN;
            }
        } else if *told != m.pos {
            *told = m.pos;
            out.push(MobUpdate::Flight { id: m.id, pos: m.pos, yaw: m.yaw, pitch: m.pitch });
        }
        return;
    }
    if !types::get(m.shown_type()).has(MobType::LIVING) {
        return;
    }
    let far = &mut m.tracker.far;
    far.due |= out[first..].iter().any(|u| matches!(u, MobUpdate::Move { .. } | MobUpdate::Head { .. }));
    far.air |= out[first..].iter().any(|u| matches!(u, MobUpdate::Air { .. }));
    // (Its clock has gone on already.)
    if (m.tracker.ticks - 1) % EVERY as i32 != 0 {
        return;
    }
    if std::mem::take(&mut far.air) {
        let data = if m.looks_like_a_person() { super::own::person(m) } else { m.data.snapshot() };
        out.push(MobUpdate::Air { id: m.id, data, due: true });
    }
    if !m.tracker.far.due {
        return;
    }
    let placed = m.vehicle.is_none();
    let t = &m.tracker;
    let now = Told { pos: if placed { t.base } else { t.far.pos }, pitch: t.pitch, yaw: t.yaw, head: t.head, ground: m.on_ground, due: false, air: false };
    let was = &t.far;
    let bit = |differs: bool, bit: News| if differs { bit } else { 0 };
    let news = gone(was.pos, now.pos)
        | bit(was.pitch != now.pitch, 0b1000)
        | bit(was.yaw != now.yaw, 0b10000)
        | bit(was.head != now.head, HEAD)
        | bit(was.ground != now.ground, GROUND);
    let at = Stance { ty: m.shown_type(), pos: now.pos, yaw: m.yaw, pitch: m.pitch, on_ground: m.on_ground };
    out.push(MobUpdate::Far { id: m.id, head_yaw: m.head_yaw, at, news, placed });
    m.tracker.far = now;
}
