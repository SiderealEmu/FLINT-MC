//! What changed on mobs in a tick as Bedrock packets, made once for every Bedrock player.
//!
//! Nearly everything a crowd of mobs has to say is where each of them is, and that reads the
//! same for everyone who sees it. So the first connection that needs a tick's updates writes
//! those packets for all of them, and a connection copies the ones of the mobs it shows.
//!
//! Compressing them is most of the work that is left, and that is shared as well, whichever of
//! the mobs somebody sees ([`crate::net::pieces`]).
//!
//! What depends on what a client was told before (data, equipment, displays, armour stands)
//! still goes through [`super::mobs::update`].

use super::mobs;
use super::packets::*;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types;
use crate::game::mob::types_gen::{base, id as ty};
use crate::net::buf::Put;
use crate::net::pieces::Pieces;

#[derive(Debug, Default)]
pub struct Shared {
    /// The packets, each after its length, as they lie in a batch.
    pub packets: Pieces,
    /// What each update comes to.
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    /// Each client has to be told in its own way.
    Own,
    /// A head turn that came along with the mob's move.
    Along,
    /// The packet of this number.
    Packet(u32),
}

/// Mobs whose moves are not told as they are: a stand turns by its one angle, a squid by how
/// far it leans, a display by its transformation.
fn own_way(kind: u16) -> bool {
    kind == ty::ARMOR_STAND || types::get(kind).is_a(base::SQUID) || types::get(kind).is_a(base::DISPLAY)
}

impl Shared {
    pub fn new(list: &[MobUpdate]) -> Shared {
        let mut s = Shared { packets: Pieces::default(), entries: Vec::with_capacity(list.len()) };
        // The mob whose move was written last, and which way it had its head.
        let mut moved = None;
        for u in list {
            let entry = match u {
                MobUpdate::Move { id, head_yaw, sync, .. } => match u.stance() {
                    Some(at) if !own_way(at.ty) => {
                        moved = Some((*id, *head_yaw));
                        s.add(MOVE_ACTOR_ABSOLUTE, |b| mobs::put_move(b, *id, &at, *head_yaw, *sync))
                    }
                    _ => Entry::Own,
                },
                MobUpdate::Head { id, head_yaw, .. } if moved == Some((*id, *head_yaw)) => Entry::Along,
                MobUpdate::Head { id, head_yaw, at } if !own_way(at.ty) => s.add(MOVE_ACTOR_ABSOLUTE, |b| mobs::put_move(b, *id, at, *head_yaw, false)),
                MobUpdate::Motion { id, vel } | MobUpdate::Unfelt { id, vel } => s.add(SET_ACTOR_MOTION, |b| mobs::put_motion(b, *id, *vel)),
                _ => Entry::Own,
            };
            s.entries.push(entry);
        }
        s
    }

    fn add(&mut self, id: u32, write: impl FnOnce(&mut Vec<u8>)) -> Entry {
        let number = self.packets.push(|b| put_packet(b, id, write));
        Entry::Packet(number)
    }

    pub fn entry(&self, i: usize) -> Entry {
        self.entries[i]
    }
}

/// A packet after its length, as it lies in a batch. It is shorter than 128 bytes.
pub fn put_packet(b: &mut Vec<u8>, id: u32, write: impl FnOnce(&mut Vec<u8>)) {
    let start = b.len();
    // (So its length is one byte.)
    b.push(0);
    b.uvar(id);
    write(b);
    let len = b.len() - start;
    debug_assert!(len <= 0x80);
    b[start] = len as u8 - 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::track::Stance;

    /// Whoever sees whichever mobs gets each packet of theirs once, those of a mob in order.
    #[test]
    fn everyone_gets_the_packets_of_the_mobs_they_see() {
        let mut rng = fastrand::Rng::with_seed(5);
        for _ in 0..200 {
            let mut list = Vec::new();
            for id in 1..rng.i32(2..300) {
                let pos = [rng.f64() * 200.0 - 100.0, 64.0, rng.f64() * 100.0];
                let at = Stance { ty: ty::COW, pos, yaw: rng.f32() * 360.0, pitch: 0.0, on_ground: true };
                if rng.u8(..3) == 0 {
                    list.push(MobUpdate::Motion { id, vel: [rng.f64(), 0.0, 0.0] });
                }
                if rng.bool() {
                    let sync = rng.bool();
                    list.push(MobUpdate::Move {
                        id,
                        ty: at.ty,
                        from: pos,
                        to: pos,
                        pos: true,
                        rot: true,
                        sync,
                        near: false,
                        yaw: at.yaw,
                        pitch: 0.0,
                        head_yaw: 7.0,
                        on_ground: true,
                        path: Default::default(),
                    });
                }
                if rng.bool() {
                    list.push(MobUpdate::Head { id, head_yaw: 7.0, at });
                }
            }
            let shared = Shared::new(&list);
            for _ in 0..4 {
                let all = rng.bool();
                let sees: Vec<bool> = (0..300).map(|_| all || rng.u8(..20) > 0).collect();
                let (mut picks, mut want) = (Vec::new(), vec![Vec::new(); 300]);
                for (i, u) in list.iter().enumerate() {
                    let id = u.id() as usize;
                    if let Entry::Packet(n) = shared.entry(i)
                        && sees[id]
                    {
                        picks.push(n);
                        let mut one = Vec::new();
                        shared.packets.copy(&[n], &mut one);
                        want[id].push(one);
                    }
                }
                let mut out = Vec::new();
                shared.packets.copy(&picks, &mut out);
                let mut got = vec![Vec::new(); 300];
                let mut left = &out[..];
                while !left.is_empty() {
                    let (packet, rest) = left.split_at(left[0] as usize + 1);
                    // (The id is a varint of one or two bytes here.)
                    let id = if packet[2] < 0x80 { packet[2] as usize } else { packet[2] as usize - 0x80 + ((packet[3] as usize) << 7) };
                    got[id].push(packet);
                    left = rest;
                }
                assert!(got == want);
            }
        }
    }
}
