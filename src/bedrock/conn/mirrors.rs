//! An illusioner's copies. While it is invisible, a Java client draws four of it around the
//! place where it is (`Illusioner.aiStep`, `IllusionerRenderer`): they do what it does, jump
//! together when it is hurt and apart again when the pain is over. A Bedrock client draws
//! none, so here they are bodies of their own, which only this client has. They cannot be hit.

use super::*;
use crate::bedrock::mobs::{self, Shown};
use crate::game::mob::data::{Synced, flag};
use crate::game::mob::far;
use crate::game::mob::track::{MobSpawn, MobUpdate, Stance};
use crate::game::mob::types_gen::{id::ILLUSIONER, meta};

const COPIES: usize = 4;
/// `LivingEntity.hurtDuration`.
const HURT: u8 = 10;
/// How long a copy takes to its new place, in ticks.
const WAY: u8 = 3;
/// They change places every so many ticks without being hurt.
const CHANGE: u32 = 1200;

/// The actor that is copy `i` of an entity.
fn copy_actor(id: i32, i: usize) -> i32 {
    id ^ (0x1000_0000 | (i as i32) << 26)
}

fn hidden(d: &Synced) -> bool {
    d.get(meta::ENTITY_SHARED_FLAGS).as_byte() & flag::INVISIBLE != 0
}

pub(super) struct Mirror {
    /// Ticks since this client first saw it (`Entity.tickCount`), and `hurtTime`.
    age: u32,
    hurt: u8,
    /// `clientSideIllusionTicks` and `clientSideIllusionOffsets`.
    way: u8,
    from: [[f64; 3]; COPIES],
    to: [[f64; 3]; COPIES],
    data: Arc<Synced>,
    health: [f32; 2],
    /// What the client was told of each, while it is invisible.
    copies: Option<Box<[Shown; COPIES]>>,
}

impl Mirror {
    fn new(data: Arc<Synced>, health: [f32; 2]) -> Mirror {
        Mirror { age: 0, hurt: 0, way: 0, from: [[0.0; 3]; COPIES], to: [[0.0; 3]; COPIES], data, health, copies: None }
    }

    /// A tick of the client: whether they jumped apart (in a cloud).
    fn tick(&mut self, mut random: impl FnMut(i32) -> i32) -> bool {
        self.age = self.age.wrapping_add(1);
        self.hurt = self.hurt.saturating_sub(1);
        if !hidden(&self.data) {
            return false;
        }
        self.way = self.way.saturating_sub(1);
        let apart = self.hurt == 1 || self.age % CHANGE == 0;
        if apart || self.hurt == HURT - 1 {
            self.way = WAY;
            self.from = self.to;
            self.to = if apart {
                std::array::from_fn(|_| [(random(13) - 6) as f64 * 0.5, (random(6) - 4).max(0) as f64, (random(13) - 6) as f64 * 0.5])
            } else {
                [[0.0; 3]; COPIES]
            };
        }
        apart
    }

    /// Where a copy is, from the place of the real one: on its way as far as at the end of this
    /// tick (`getIllusionOffsets`), and never quite still.
    fn offset(&self, i: usize) -> [f64; 3] {
        let old = (self.way.saturating_sub(1) as f64 / WAY as f64).powf(0.25);
        let (n, age) = (i as f64, self.age as f64);
        let sway = [(n + age * 0.5).cos() * 0.025, (n + age * 0.75).cos() * 0.0125, (n + age * 0.7).cos() * 0.025];
        std::array::from_fn(|k| self.to[i][k] * (1.0 - old) + self.from[i][k] * old + sway[k])
    }
}

impl Conn {
    /// A mob came into view.
    pub(super) fn mirror_seen(&mut self, m: &MobSpawn) {
        if m.ty == ILLUSIONER {
            self.mirrors.insert(m.id, Mirror::new(m.data.clone(), [m.health, m.max_health]));
            let mut out = Vec::new();
            self.mirror_turn(m.id, &mut out);
            self.send_all(out);
        }
    }

    /// It is gone, and its copies are too.
    pub(super) fn mirror_gone(&mut self, id: i32) -> Vec<(u32, Vec<u8>)> {
        let had = self.mirrors.remove(&id).is_some_and(|m| m.copies.is_some());
        (0..if had { COPIES } else { 0 }).map(|i| mobs::remove(copy_actor(id, i))).collect()
    }

    /// The actors of all copies.
    pub(super) fn mirror_actors(&self) -> impl Iterator<Item = i32> {
        self.mirrors.iter().filter(|(_, m)| m.copies.is_some()).flat_map(|(&id, _)| (0..COPIES).map(move |i| copy_actor(id, i)))
    }

    /// Something changed about the real one, which the client was told already: the copies
    /// do the same.
    pub(super) fn mirror_update(&mut self, u: &MobUpdate, out: &mut Vec<(u32, Vec<u8>)>) {
        let id = u.id();
        let Some(m) = self.mirrors.get_mut(&id) else { return };
        match u {
            MobUpdate::Data { data, health, max_health, .. } => {
                (m.data, m.health) = (data.clone(), [*health, *max_health]);
                self.mirror_turn(id, out);
            }
            MobUpdate::Damage { .. } => m.hurt = HURT,
            MobUpdate::Equipment { .. } | MobUpdate::Event { .. } | MobUpdate::Swing { .. } => {}
            _ => return,
        }
        let Some(m) = self.mirrors.get_mut(&id) else { return };
        let Some(copies) = &mut m.copies else { return };
        for (i, shown) in copies.iter_mut().enumerate() {
            if let Some(same) = mobs::for_copy(u, copy_actor(id, i)) {
                mobs::update(&same, shown, out);
            }
        }
        if matches!(u, MobUpdate::Equipment { .. }) {
            out.extend(mobs::empty_hands(id));
        }
    }

    /// Bring the copies, or take them away, as the real one goes invisible or can be seen again.
    /// What it holds is not to float where it is.
    fn mirror_turn(&mut self, id: i32, out: &mut Vec<(u32, Vec<u8>)>) {
        let (Some(m), Some(real)) = (self.mirrors.get_mut(&id), self.mobs.get(&id)) else { return };
        if hidden(&m.data) == m.copies.is_some() {
            return;
        }
        if m.copies.take().is_some() {
            out.extend((0..COPIES).map(|i| mobs::remove(copy_actor(id, i))));
            out.extend(mobs::in_hands_again(id, real));
            return;
        }
        let copies = std::array::from_fn(|i| {
            let off = m.offset(i);
            let (shown, packets) = mobs::copy(copy_actor(id, i), real, &m.data, m.health, off);
            out.extend(packets);
            shown
        });
        m.copies = Some(Box::new(copies));
        out.extend(mobs::empty_hands(id));
    }

    /// A tick of the client.
    pub(super) fn mirrors_tick(&mut self) {
        if self.mirrors.is_empty() || self.stage != Stage::Playing {
            return;
        }
        let (mut out, mut clouds) = (Vec::new(), Vec::new());
        for (&id, m) in &mut self.mirrors {
            let apart = m.tick(|n| fastrand::i32(0..n));
            let Some(real) = self.mobs.get(&id) else { continue };
            if m.copies.is_none() {
                continue;
            }
            if apart {
                clouds.push(real.pos);
            }
            for i in 0..COPIES {
                let off = m.offset(i);
                let at = Stance { ty: real.ty, pos: std::array::from_fn(|k| real.pos[k] + off[k]), yaw: real.yaw, pitch: real.pitch, on_ground: real.on_ground };
                let mut b = Vec::with_capacity(32);
                mobs::put_move(&mut b, copy_actor(id, i), &at, real.head_yaw, far::ALL, false, 3);
                out.push((MOVE_ACTOR_DELTA, b));
            }
        }
        self.send_all(out);
        for p in clouds {
            let Some(Ok(particle)) = crate::game::particle::by_name("minecraft:cloud").map(|ty| crate::game::particle::parse(ty, None)) else { return };
            // (`getRandomX(0.5)`, `getRandomY`, `getZ(0.5)`.)
            let pos = [p[0], p[1] + 0.975, p[2] + 0.3];
            self.cmd_event(&crate::game::command_out::CmdEvent::Particle { particle, force: false, pos, delta: [0.15, 0.5, 0.0], speed: 0.0, count: 16 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::data::Value;

    fn mirror(invisible: bool) -> Mirror {
        let mut data = Synced::new(ILLUSIONER);
        if invisible {
            data.vals[meta::ENTITY_SHARED_FLAGS as usize] = Value::Byte(flag::INVISIBLE);
        }
        Mirror::new(Arc::new(data), [32.0, 32.0])
    }

    fn near(m: &Mirror, i: usize, want: [f64; 3]) -> bool {
        (0..3).all(|k| (m.offset(i)[k] - want[k]).abs() <= 0.0251)
    }

    /// As Java draws them: all at one place first, apart 9 ticks after a blow, together at once
    /// with the next one, each on its way for three ticks.
    #[test]
    fn copies_jump_apart_when_the_real_one_was_hurt() {
        let mut m = mirror(true);
        assert!(!m.tick(|_| 0));
        assert!((0..COPIES).all(|i| near(&m, i, [0.0; 3])));
        m.hurt = HURT;
        for _ in 0..8 {
            assert!(!m.tick(|n| n - 1));
        }
        assert!(m.tick(|n| n - 1), "the pain is over");
        assert!(!near(&m, 0, [3.0, 1.0, 3.0]), "on its way");
        m.tick(|_| 0);
        m.tick(|_| 0);
        assert!((0..COPIES).all(|i| near(&m, i, [3.0, 1.0, 3.0])), "{:?}", m.offset(0));
        m.hurt = HURT;
        assert!(!m.tick(|_| 0));
        assert!(!near(&m, 0, [0.0; 3]));
        m.tick(|_| 0);
        m.tick(|_| 0);
        assert!(near(&m, 0, [0.0; 3]), "together again");
    }

    #[test]
    fn they_change_places_each_minute_and_only_while_nobody_sees_it() {
        let (mut hidden, mut seen) = (mirror(true), mirror(false));
        let jumps = |m: &mut Mirror| (1..=2400).filter(|_| m.tick(|_| 0)).count();
        assert_eq!((jumps(&mut hidden), jumps(&mut seen)), (2, 0));
        assert!(near(&hidden, 2, [-3.0, 0.0, -3.0]));
    }

    #[test]
    fn copies_have_numbers_of_their_own() {
        let all: std::collections::BTreeSet<i32> = (1..200).flat_map(|id| (0..COPIES).map(move |i| copy_actor(id, i))).collect();
        assert_eq!(all.len(), 199 * COPIES);
        assert!(all.iter().all(|&a| a > 1 << 26 && a & 0x6000_0000 == 0), "not those of name tags and blocks");
    }
}
