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

use super::mobs::{self, Shown};
use super::packets::*;
use crate::game::mob::track::{MobUpdate, Path};
use crate::game::mob::far::{self, ALL, GROUND, HEAD, News, TURN};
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
enum Entry {
    /// Each client has to be told in its own way.
    Own,
    /// A head turn that came along with the mob's move.
    Along,
    /// The packet of this number, for clients that know what it does not name.
    Packet(u32, News),
    /// A move that goes nowhere: nothing, for clients that know where it is.
    Rest,
}

/// What a client is told of an update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Say {
    Nothing,
    /// The shared packet of this number.
    Packet(u32),
    /// Its own words (`mobs::update`).
    Own,
}

impl Shared {
    pub fn new(list: &[MobUpdate]) -> Shared {
        let mut s = Shared { packets: Pieces::default(), entries: Vec::with_capacity(list.len()) };
        // The mob whose move was written last, and which way it had its head.
        let mut moved = None;
        for (i, u) in list.iter().enumerate() {
            let entry = match u {
                MobUpdate::Move { id, from, to, pos, rot, sync, near, head_yaw, path, .. } => match u.stance() {
                    Some(at) if !mobs::own_way(at.ty) => {
                        let at_once = *sync && !near;
                        let head = list[i + 1..].iter().take_while(|n| n.id() == *id).any(|n| matches!(n, MobUpdate::Head { head_yaw: h, .. } if h == head_yaw));
                        if head || at_once {
                            moved = Some((*id, *head_yaw));
                        }
                        let bits = |said: bool, bits: News| if said { bits } else { 0 };
                        let place = if *pos || *sync { far::gone(*from, *to) } else { 0 };
                        let news = if at_once { ALL } else { place | bits(*rot, TURN) | bits(head, HEAD) | bits(*sync, GROUND) };
                        if news == 0 { Entry::Rest } else { s.add(MOVE_ACTOR_DELTA, news, |b| mobs::put_move(b, *id, &at, *head_yaw, news, at_once, mobs::glide(at.ty, path))) }
                    }
                    _ => Entry::Own,
                },
                MobUpdate::Head { id, head_yaw, .. } if moved == Some((*id, *head_yaw)) => Entry::Along,
                MobUpdate::Head { id, head_yaw, at } if !mobs::own_way(at.ty) => s.add(MOVE_ACTOR_DELTA, HEAD, |b| mobs::put_move(b, *id, at, *head_yaw, HEAD, false, mobs::glide(at.ty, &Path::default()))),
                MobUpdate::Far { id, head_yaw, at, news, .. } if *news != 0 && !mobs::own_way(at.ty) => s.add(MOVE_ACTOR_DELTA, *news, |b| mobs::put_move(b, *id, at, *head_yaw, *news, false, far::EVERY)),
                MobUpdate::Near { id, head_yaw, at, news, .. } if !mobs::own_way(at.ty) => s.add(MOVE_ACTOR_DELTA, *news, |b| mobs::put_move(b, *id, at, *head_yaw, *news, false, 1)),
                _ => Entry::Own,
            };
            s.entries.push(entry);
        }
        s
    }

    fn add(&mut self, id: u32, news: News, write: impl FnOnce(&mut Vec<u8>)) -> Entry {
        let number = self.packets.push(|b| put_packet(b, id, write));
        Entry::Packet(number, news)
    }

    /// How to tell a client that has the mob as `shown` of update `u`, the `i`th, which it does not
    /// skip (`Shown::skips`). `together`: whether it may be one of the shared packets.
    pub fn say(&self, i: usize, u: &MobUpdate, shown: &mut Shown, together: bool) -> Say {
        match self.entries[i] {
            Entry::Packet(n, news) if together && shown.follow(u, news) => Say::Packet(n),
            Entry::Rest if shown.follow(u, 0) => Say::Nothing,
            Entry::Along if matches!(u, MobUpdate::Head { head_yaw, .. } if shown.faces(*head_yaw)) => Say::Nothing,
            _ => Say::Own,
        }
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
    use crate::game::mob::types_gen::id as ty;
    use crate::game::mob::{Mob, SpawnReason, near_by, track};
    use std::collections::HashMap;

    /// Where a client has a mob: MoveActorDelta's x, y, z and its three angles, and the ground.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Has([f32; 3], [u8; 3], bool);

    impl Has {
        /// Reads a move as `MoveActorDelta.Marshal` of gophertunnel does.
        fn hear(&mut self, b: &[u8]) {
            let mut at = b.iter().position(|b| *b < 0x80).unwrap() + 1;
            let mut next = |n: usize| {
                at += n;
                &b[at - n..at]
            };
            for c in &mut self.0 {
                if next(1)[0] == 1 {
                    *c = f32::from_le_bytes(next(4).try_into().unwrap());
                }
            }
            for a in &mut self.1 {
                if next(1)[0] == 1 {
                    *a = next(1)[0];
                }
            }
            self.2 = next(1)[0] == 1;
            next(4);
            assert_eq!(at, b.len());
        }
    }

    /// Players run to and fro among mobs that wander, turn, jump, are thrown about and ride each other.
    /// Whoever is near one has it where it was last told, whoever is far away six ticks later at most, and
    /// who is near with a good line in the tick in which it goes there.
    #[test]
    fn near_and_far_end_up_with_the_same() {
        let mut rng = fastrand::Rng::with_seed(11);
        let angle = |a: f32| (a.rem_euclid(360.0) / (360.0 / 256.0)) as u8;
        let (mut waited, mut prompt) = (0, 0);
        for _ in 0..40 {
            let kinds = [ty::COW, ty::ZOMBIE, ty::ALLAY, ty::BAT, ty::HORSE];
            let mut mobs: Vec<Mob> = (1..6).map(|id| Mob::new(kinds[id as usize - 1], id, [rng.f64() * 9.0, 64.0, 0.3], SpawnReason::Command)).collect();
            for m in &mut mobs {
                m.tracker = track::Tracker::start(m);
            }
            let new = |m: &Mob| {
                let s = track::spawn(m);
                let at = Has(s.pos.map(|c| c as f32), [angle(s.pitch), angle(s.yaw), angle(s.head_yaw)], s.on_ground);
                (Shown::of(&s, false), at)
            };
            let mut players: Vec<([f64; 3], HashMap<i32, (Shown, Has)>)> = (0..6).map(|i| ([i as f64 * 25.0, 64.0, 0.0], mobs.iter().map(|m| (m.id, new(m))).collect())).collect();
            let quiet = rng.i32(100..200);
            for tick in 0..quiet + 12 {
                let mut list = Vec::new();
                for m in &mut mobs {
                    if tick < quiet {
                        match rng.u8(..12) {
                            0..5 => m.pos = [m.pos[0] + rng.f64() - 0.5, m.pos[1], m.pos[2] + rng.f64() - 0.5],
                            5 => m.pos[0] += 0.25,
                            6 => (m.yaw, m.pitch) = (rng.f32() * 360.0 - 180.0, rng.f32() * 90.0 - 45.0),
                            7 => m.head_yaw = [0.0, 90.0][rng.usize(..2)],
                            8 => m.on_ground ^= true,
                            9 if rng.u8(..9) == 0 => m.pos[1] += 30.0,
                            10 => m.tracker.force = true,
                            11 if rng.u8(..9) == 0 => m.vehicle = m.vehicle.is_none().then_some(77),
                            _ => {}
                        }
                    }
                    let first = list.len();
                    track::changes(m, &mut list);
                    far::tick(m, &mut list, first);
                    near_by::tick(m, &mut list, first);
                }
                let shared = Shared::new(&list);
                for (n, (eye, has)) in players.iter_mut().enumerate() {
                    if tick < quiet && rng.u8(..8) == 0 {
                        eye[0] = rng.f64() * 140.0;
                    }
                    if tick < quiet && rng.u8(..40) == 0 {
                        let m = rng.choice(&mobs).unwrap();
                        has.insert(m.id, new(m));
                    }
                    // (Half of the lines are good ones, and busy now and then.)
                    let (close, mut heard) = (n % 2 == 0 && rng.u8(..5) > 0, None);
                    let mut own = None;
                    for (i, u) in list.iter().enumerate() {
                        let (shown, at) = has.get_mut(&u.id()).unwrap();
                        if let MobUpdate::Near { at, .. } = u {
                            if !close || !near_by::is_near(at.pos, *eye) {
                                continue;
                            }
                            heard = Some(u.id());
                        }
                        if heard == Some(u.id()) && shown.knows(u) {
                            continue;
                        }
                        if shown.skips(u, Some(*eye)) {
                            waited += matches!(u, MobUpdate::Move { .. }) as u32;
                            continue;
                        }
                        // (The second player on a device has every word to itself.)
                        match shared.say(i, u, shown, own != Some(u.id()) && n > 0) {
                            Say::Nothing => {}
                            Say::Packet(k) => {
                                let mut b = Vec::new();
                                shared.packets.copy(&[k], &mut b);
                                assert_eq!((b[0] as usize, b[1] as u32), (b.len() - 1, MOVE_ACTOR_DELTA));
                                at.hear(&b[2..]);
                            }
                            Say::Own => {
                                own = Some(u.id());
                                let mut out = Vec::new();
                                mobs::update(u, shown, &mut out);
                                out.iter().filter(|p| p.0 == MOVE_ACTOR_DELTA).for_each(|p| at.hear(&p.1));
                                assert!(out.iter().all(|p| p.0 != SET_ACTOR_MOTION && p.0 != MOVE_ACTOR_ABSOLUTE));
                            }
                        }
                    }
                    for m in &mobs {
                        let t = &m.tracker;
                        let at = &has[&m.id].1;
                        let gap = (0..3).map(|k| (t.base[k] - eye[k]).powi(2)).sum::<f64>().sqrt();
                        let turned = [t.pitch, t.yaw, t.head];
                        if tick >= quiet + 6 {
                            assert_eq!(at.1, turned, "{tick} of {quiet}: {}", m.id);
                        }
                        if heard == Some(m.id) {
                            prompt += 1;
                            assert_eq!(at.1, [m.pitch, m.yaw, m.head_yaw].map(angle), "{tick}: {} for {n}", m.id);
                            assert!(m.vehicle.is_some() || at.0 == m.pos.map(|c| c as f32), "{tick}: {} for {n}", m.id);
                        }
                        // (Who rides is where its seat is.)
                        if m.vehicle.is_none() && !t.was_riding && (tick >= quiet + 6 || t.far_now() && gap < 200.0) {
                            assert_eq!(*at, Has(t.base.map(|c| c as f32), turned, m.on_ground), "{tick} of {quiet}: {} for {n}", m.id);
                        }
                    }
                }
            }
        }
        assert!(waited > 1000 && prompt > 300, "{waited} {prompt}");
    }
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
                    if let Entry::Packet(n, _) = shared.entries[i]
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
