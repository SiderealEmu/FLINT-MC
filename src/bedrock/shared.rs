//! What changed on mobs in a tick as Bedrock packets, made once for every Bedrock player.
//!
//! Nearly everything a crowd of mobs has to say is where each of them is, and that reads the
//! same for everyone who sees it. So the first connection that needs a tick's updates writes
//! those packets for all of them, and a connection copies the ones of the mobs it shows.
//!
//! Compressing them is most of the work that is left, and it can be shared as well: the mobs
//! are put together by where they are, and the packets of a place with many mobs (a farm, a
//! village) are compressed once, as a piece of a deflate stream that can stand in anybody's
//! batch (`Conn::splice`). Who sees every mob of the place gets that piece; who sees some of
//! them gets those one by one.
//!
//! What depends on what a client was told before (data, equipment, displays, armour stands)
//! still goes through [`super::mobs::update`].

use super::mobs;
use super::packets::*;
use crate::game::mob::track::{MobUpdate, Stance};
use crate::game::mob::types;
use crate::game::mob::types_gen::{base, id as ty};
use crate::net::buf::Put;
use crate::net::deflate::with_deflater;
use std::collections::HashMap;
use std::sync::OnceLock;

/// From this many bytes on, the packets of the mobs in one place are compressed as one piece.
pub const CROWD_FROM: usize = 400;
/// Places are squares of this many blocks.
const PLACE: f64 = 64.0;
/// The place of a packet that is in no crowd.
const LOOSE: u16 = u16::MAX;

#[derive(Debug, Default)]
pub struct Shared {
    /// The packets, each after its length, as they lie in a batch.
    bytes: Vec<u8>,
    /// What each update comes to.
    entries: Vec<Entry>,
    crowds: Vec<Crowd>,
}

#[derive(Debug, Default)]
struct Crowd {
    /// Where its packets are.
    packets: Vec<(u32, u8)>,
    pressed: OnceLock<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    /// Each client has to be told in its own way.
    Own,
    /// A head turn that came along with the mob's move.
    Along,
    Packet {
        start: u32,
        len: u8,
        crowd: u16,
    },
}

/// The packets one client gets.
pub struct Picked {
    list: Vec<u32>,
    /// How many of each crowd's are among them, and how many it has.
    of: Vec<(u32, u32)>,
}

impl Picked {
    /// The client gets the packet of update `i`, of a mob in this crowd.
    pub fn take(&mut self, i: usize, crowd: u16) {
        self.list.push(i as u32);
        if let Some(n) = self.of.get_mut(crowd as usize) {
            n.0 += 1;
        }
    }

    fn has_all(&self, crowd: u16) -> bool {
        self.of.get(crowd as usize).is_some_and(|n| n.0 == n.1)
    }

    /// The crowds it gets all of.
    pub fn crowds(&self) -> impl Iterator<Item = usize> + '_ {
        self.of.iter().enumerate().filter(|(_, n)| n.0 == n.1).map(|(c, _)| c)
    }
}

/// Mobs whose moves are not told as they are: a stand turns by its one angle, a squid by how
/// far it leans, a display by its transformation.
fn own_way(kind: u16) -> bool {
    kind == ty::ARMOR_STAND || types::get(kind).is_a(base::SQUID) || types::get(kind).is_a(base::DISPLAY)
}

impl Shared {
    pub fn new(list: &[MobUpdate]) -> Shared {
        let mut s = Shared { bytes: Vec::with_capacity(list.len() * 22), entries: Vec::with_capacity(list.len()), crowds: Vec::new() };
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
                MobUpdate::Motion { id, vel } => s.add(SET_ACTOR_MOTION, |b| mobs::put_motion(b, *id, *vel)),
                _ => Entry::Own,
            };
            s.entries.push(entry);
        }
        if s.bytes.len() >= CROWD_FROM {
            s.find_crowds(list);
        }
        s
    }

    fn add(&mut self, id: u32, write: impl FnOnce(&mut Vec<u8>)) -> Entry {
        let start = self.bytes.len();
        // (No packet here is as long as 128 bytes, so its length is one byte.)
        self.bytes.push(0);
        self.bytes.uvar(id);
        write(&mut self.bytes);
        let len = self.bytes.len() - start;
        debug_assert!(len <= 0x80);
        self.bytes[start] = len as u8 - 1;
        Entry::Packet { start: start as u32, len: len as u8, crowd: LOOSE }
    }

    /// Puts the mobs together by where they are.
    fn find_crowds(&mut self, list: &[MobUpdate]) {
        let mut places: Vec<(usize, Vec<u32>)> = Vec::new();
        let mut known = HashMap::new();
        let mut from = 0;
        // (What there is to say of a mob comes in one stretch.)
        for one in list.chunk_by(|a, b| a.id() == b.id()) {
            let run = from..from + one.len();
            from = run.end;
            let Some(at) = one.iter().find_map(|u| u.stance()) else { continue };
            let place = [at.pos[0], at.pos[2]].map(|v| (v / PLACE).floor() as i32);
            let place = *known.entry(place).or_insert_with(|| {
                places.push((0, Vec::new()));
                places.len() - 1
            });
            for i in run {
                if let Entry::Packet { len, .. } = self.entries[i] {
                    places[place].0 += len as usize;
                    places[place].1.push(i as u32);
                }
            }
        }
        for (_, packets) in places.into_iter().filter(|p| p.0 >= CROWD_FROM).take(LOOSE as usize) {
            let number = self.crowds.len() as u16;
            let packets = packets.into_iter().filter_map(|i| match &mut self.entries[i as usize] {
                Entry::Packet { start, len, crowd } => {
                    *crowd = number;
                    Some((*start, *len))
                }
                _ => None,
            });
            self.crowds.push(Crowd { packets: packets.collect(), pressed: OnceLock::new() });
        }
    }

    pub fn entry(&self, i: usize) -> Entry {
        self.entries[i]
    }

    pub fn pick(&self) -> Picked {
        Picked { list: Vec::with_capacity(self.entries.len().min(256)), of: self.crowds.iter().map(|c| (0, c.packets.len() as u32)).collect() }
    }

    /// The packets of a crowd, compressed (by the first who needs them, at that player's level).
    pub fn pressed(&self, crowd: usize, level: u32) -> &[u8] {
        let crowd = &self.crowds[crowd];
        crowd.pressed.get_or_init(|| {
            let mut all = Vec::new();
            for &(start, len) in &crowd.packets {
                all.extend_from_slice(self.packet(start, len));
            }
            let mut out = Vec::new();
            with_deflater(level, |d| d.part(&all, &mut out));
            out
        })
    }

    pub fn packet(&self, start: u32, len: u8) -> &[u8] {
        &self.bytes[start as usize..start as usize + len as usize]
    }

    /// Copies what a client gets, but for the crowds it has all of when those come `pressed`.
    pub fn copy(&self, picked: &Picked, pressed: bool, out: &mut Vec<u8>) {
        let mut run = 0..0;
        for &i in &picked.list {
            let Entry::Packet { start, len, crowd } = self.entries[i as usize] else { continue };
            if pressed && picked.has_all(crowd) {
                continue;
            }
            if run.end != start as usize {
                out.extend_from_slice(&self.bytes[run]);
                run = start as usize..start as usize;
            }
            run.end = start as usize + len as usize;
        }
        out.extend_from_slice(&self.bytes[run]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::deflate::FINAL_BLOCK;
    use std::io::Read;

    /// Whoever sees whichever mobs gets each packet of theirs once, those of a mob in order.
    #[test]
    fn everyone_gets_the_packets_of_the_mobs_they_see() {
        let mut rng = fastrand::Rng::with_seed(5);
        let mut spliced = 0;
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
                        yaw: at.yaw,
                        pitch: 0.0,
                        head_yaw: 7.0,
                        on_ground: true,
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
                let (mut picked, mut want) = (shared.pick(), vec![Vec::new(); 300]);
                for (i, u) in list.iter().enumerate() {
                    let id = u.id() as usize;
                    if let Entry::Packet { start, len, crowd } = shared.entry(i)
                        && sees[id]
                    {
                        picked.take(i, crowd);
                        want[id].push(shared.packet(start, len));
                    }
                }
                let mut stream = Vec::new();
                for c in picked.crowds() {
                    stream.extend_from_slice(shared.pressed(c, 4));
                    spliced += 1;
                }
                stream.extend_from_slice(&FINAL_BLOCK);
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(&stream[..]).read_to_end(&mut out).unwrap();
                shared.copy(&picked, true, &mut out);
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
                let mut plain = Vec::new();
                shared.copy(&picked, false, &mut plain);
                assert_eq!(plain.len(), out.len());
            }
        }
        assert!(spliced > 300, "{spliced}");
    }
}
