//! Conduits (vanilla `ConduitBlockEntity`): every two seconds a conduit standing in water
//! counts the prismarine and sea lanterns of its frame (three rings of sixteen around it).
//! With sixteen or more it is awake: players within sixteen blocks for every seven frame
//! blocks who are in water or rain get Conduit Power. With the whole frame of forty-two it
//! also picks a monster in water or rain within eight blocks and hurts it every two seconds.
//!
//! What the conduit hunts is saved (`Target`, the mob's UUID, as vanilla does); whether it
//! is awake is counted again after a load. Java clients work out the frame and draw the
//! conduit themselves and are sent the sounds; Bedrock clients make the sounds too, apart
//! from the attack (Mojang's Bedrock server 1.26.71, recorded with tools/bedrock_diff),
//! and read the target from the Conduit block actor.

use super::update::P;
use super::*;
use crate::game::effect::{self, Effect};
use crate::nbt::{Compound, Tag};

/// The frame and the water are looked at every forty ticks; the long ambient sound plays
/// every eighty.
const CHECK_EVERY: u64 = 40;
const AMBIENT_EVERY: u64 = 80;
/// `MIN_ACTIVE_SIZE` and `MIN_KILL_SIZE`.
const MIN_AWAKE: usize = 16;
const MIN_HUNT: usize = 42;
/// How far a conduit hunts, and how hard it hits.
const HUNT_RANGE: f64 = 8.0;
const HIT: f32 = 4.0;
/// Conduit Power lasts thirteen seconds: it never runs out near a conduit that is awake.
const POWER_TICKS: i32 = 260;

/// The sounds, as Java names them (the attack's Bedrock name is `conduit.attack`).
const ACTIVATE: &str = "block.conduit.activate";
const DEACTIVATE: &str = "block.conduit.deactivate";
const AMBIENT: &str = "block.conduit.ambient";
const AMBIENT_SHORT: &str = "block.conduit.ambient.short";
const ATTACK: &str = "block.conduit.attack.target";

/// What a conduit keeps between its checks (vanilla's block entity fields).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Conduit {
    pub awake: bool,
    /// The mob it hunts (an entity id), once the saved UUID was looked up.
    pub target: Option<i32>,
    /// When the short ambient sound may play again.
    next_ambient: u64,
    /// Whether the saved target was read (the first check after a load).
    read: bool,
}

/// The forty-two frame spots around a conduit: two blocks out in each of the three planes
/// through it, the inner three-by-three left for the water (`updateShape`).
fn frame() -> &'static [[i32; 3]] {
    static F: std::sync::OnceLock<Vec<[i32; 3]>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let mut v = Vec::with_capacity(MIN_HUNT);
        for x in -2i32..=2 {
            for y in -2i32..=2 {
                for z in -2i32..=2 {
                    let (ax, ay, az) = (x.abs(), y.abs(), z.abs());
                    let out = ax > 1 || ay > 1 || az > 1;
                    let in_plane = x == 0 && (ay == 2 || az == 2) || y == 0 && (ax == 2 || az == 2) || z == 0 && (ax == 2 || ay == 2);
                    if out && in_plane {
                        v.push([x, y, z]);
                    }
                }
            }
        }
        v
    })
}

fn is_water(state: u16) -> bool {
    crate::game::fluid::of(state).kind == crate::data::behavior::WATER
}

impl Sim {
    /// `ConduitBlockEntity.serverTick`, every tick for a conduit in a ticking chunk.
    pub(super) fn conduit_tick(&mut self, pos: P) {
        let now = self.world.game_time();
        if now % CHECK_EVERY == 0 {
            self.conduit_check(pos);
        }
        let Some(c) = self.bx.conduits.get_mut(&pos) else { return };
        if !c.awake {
            return;
        }
        let mut sounds = [None, None];
        if now % AMBIENT_EVERY == 0 {
            sounds[0] = Some(AMBIENT);
        }
        if now > c.next_ambient {
            c.next_ambient = now + 60 + fastrand::u64(0..40);
            sounds[1] = Some(AMBIENT_SHORT);
        }
        for s in sounds.into_iter().flatten() {
            self.conduit_sound(pos, s);
        }
    }

    /// The check every two seconds: the frame, the sounds of waking up or falling asleep,
    /// the power for the players and the hunt.
    fn conduit_check(&mut self, pos: P) {
        let frame = self.conduit_frame(pos);
        let awake = frame >= MIN_AWAKE;
        let first = !self.bx.conduits.get(&pos).is_some_and(|c| c.read);
        let [x, y, z] = pos;
        if first && self.world.block_entity(x, y, z).is_none() {
            // A new conduit: give it a block entity (as vanilla saves one), so that it is
            // found and ticks again after a restart.
            self.world.set_block_entity(x, y, z, "conduit", Compound::new());
        }
        let saved = first.then(|| self.conduit_saved_target(pos));
        let c = self.bx.conduits.entry(pos).or_default();
        let was = c.awake;
        c.awake = awake;
        if let Some(t) = saved {
            c.read = true;
            c.target = t;
        }
        if awake != was {
            self.conduit_sound(pos, if awake { ACTIVATE } else { DEACTIVATE });
        }
        if awake {
            self.conduit_power(pos, frame);
            self.conduit_hunt(pos, frame >= MIN_HUNT);
        }
    }

    /// `updateShape`: the frame blocks around a conduit whose three-by-three is all water
    /// (the conduit's own block included), or 0.
    pub(super) fn conduit_frame(&self, [x, y, z]: P) -> usize {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if !is_water(self.world.get_block(x + dx, y + dy, z + dz)) {
                        return 0;
                    }
                }
            }
        }
        let Some(tag) = tags().block("conduit_effect_block") else { return 0 };
        let r = registry();
        frame().iter().filter(|o| tag.contains(r.block_index(self.world.get_block(x + o[0], y + o[1], z + o[2])))).count()
    }

    /// `applyEffects`: players within sixteen blocks for every seven frame blocks (up to
    /// the build limit above) who are in water or rain.
    fn conduit_power(&mut self, pos: P, frame: usize) {
        let range = (frame / 7 * 16) as i64;
        let ids: Vec<i32> = self
            .players
            .values()
            .filter(|p| !p.dead)
            .filter(|p| {
                let b = [p.snap.pos.x.floor() as i64, p.snap.pos.y.floor() as i64, p.snap.pos.z.floor() as i64];
                let d: i64 = (0..3).map(|a| (b[a] - pos[a] as i64).pow(2)).sum();
                d < range * range
            })
            .filter(|p| p.env.in_water || self.player_in_rain(p))
            .map(|p| p.snap.id)
            .collect();
        for id in ids {
            self.add_effect(id, Effect { ambient: true, ..Effect::new(effect::CONDUIT_POWER, POWER_TICKS, 0) });
        }
    }

    /// `updateAndAttackTarget`: keep or pick the monster to hunt (only with the whole
    /// frame), hit it, and tell clients when the target changed.
    fn conduit_hunt(&mut self, pos: P, hunting: bool) {
        let old = self.bx.conduits.get(&pos).and_then(|c| c.target);
        let new = if !hunting {
            None
        } else if let Some(t) = old {
            // `updateDestroyTarget`: a target that is gone or eight blocks away is let go
            // (another is only picked at the next check).
            self.mobs.list.get(&t).filter(|m| !m.removed && m.alive() && within(pos, m.pos, HUNT_RANGE)).map(|_| t)
        } else {
            self.conduit_pick(pos)
        };
        if let Some(t) = new {
            if let Some(at) = self.mobs.list.get(&t).map(|m| m.pos) {
                self.broadcast_near(at, 16.0, Event::Sound { java: ATTACK, bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
                let corner = pos.map(|v| v as f64);
                self.broadcast_near(corner, 16.0, Event::LevelSound { pos: corner, name: "conduit.attack", extra: -1, state: 0, entity: "" });
                self.hurt_mob(t, HIT, DamageKind::Magic, None);
            }
        }
        if new != old {
            if let Some(c) = self.bx.conduits.get_mut(&pos) {
                c.target = new;
            }
            let uuid = new.and_then(|t| self.mobs.list.get(&t)).map(|m| m.uuid);
            let [x, y, z] = pos;
            let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
            match uuid {
                Some(u) => {
                    be.insert("Target", Tag::IntArray(uuid_ints(u)));
                }
                None => {
                    be.remove("Target");
                }
            }
            self.world.set_block_entity(x, y, z, "conduit", be);
            self.mark_changed(pos);
        }
    }

    /// `selectNewTarget`: a monster in water or rain within eight blocks of the conduit's
    /// block, picked at random.
    pub(super) fn conduit_pick(&self, pos: P) -> Option<i32> {
        let (min, max) = (pos.map(|v| v as f64 - HUNT_RANGE), pos.map(|v| v as f64 + 1.0 + HUNT_RANGE));
        // The mob list is ordered by id, so the pick does not depend on how mobs are stored.
        let found: Vec<i32> = self
            .mobs
            .list
            .values()
            .filter(|m| !m.removed && m.alive() && m.t.base & mob::types_gen::base::ENEMY != 0)
            .filter(|m| m.bb().intersects(&crate::game::physics::Aabb { min, max }))
            .filter(|m| m.in_water() || self.raining_on(m))
            .map(|m| m.id)
            .collect();
        (!found.is_empty()).then(|| found[fastrand::usize(..found.len())])
    }

    /// `Entity.isInRain` for a mob: rain falls on its feet or its head.
    fn raining_on(&self, m: &mob::Mob) -> bool {
        let (x, z) = (m.pos[0].floor() as i32, m.pos[2].floor() as i32);
        self.is_raining_at([x, m.pos[1].floor() as i32, z]) || self.is_raining_at([x, m.bb().max[1].floor() as i32, z])
    }

    /// The target saved with the conduit, if that mob is here.
    fn conduit_saved_target(&self, [x, y, z]: P) -> Option<i32> {
        let be = self.world.block_entity(x, y, z)?;
        let Some(Tag::IntArray(a)) = be.get("Target") else { return None };
        let Ok(i) = <[i32; 4]>::try_from(a.as_slice()) else { return None };
        let uuid = uuid::Uuid::from_u128(i.iter().fold(0u128, |u, &v| u << 32 | v as u32 as u128));
        self.mobs.list.values().find(|m| m.uuid == uuid && !m.removed).map(|m| m.id)
    }

    fn conduit_sound(&self, pos: P, java: &'static str) {
        let at = pos_f(pos);
        self.broadcast_near(at, 16.0, Event::Sound { java, bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
    }

    /// What clients are told about a conduit: the saved data (the target's UUID, all a Java
    /// client gets) and, for the Bedrock block actor, whether it is awake and its target.
    pub(super) fn conduit_shown(&self, pos: P) -> Compound {
        let mut c = self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default();
        if let Some(s) = self.bx.conduits.get(&pos) {
            c.insert("Active", Tag::Byte(s.awake as i8));
            if let Some(t) = s.target {
                c.insert("target_id", Tag::Int(t));
            }
        }
        c
    }

    /// A conduit was replaced by another block: what it kept goes with it.
    #[inline]
    pub(super) fn conduit_replaced(&mut self, pos: P) {
        if !self.bx.conduits.is_empty() {
            self.bx.conduits.remove(&pos);
        }
    }
}

/// A UUID as NBT keeps it: four ints, most significant first.
pub(super) fn uuid_ints(u: uuid::Uuid) -> Vec<i32> {
    let u = u.as_u128();
    vec![(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32]
}

/// `BlockPos.closerThan(entity.blockPosition(), range)`.
fn within(pos: P, at: [f64; 3], range: f64) -> bool {
    let d: f64 = (0..3).map(|a| (at[a].floor() - pos[a] as f64).powi(2)).sum();
    d < range * range
}
