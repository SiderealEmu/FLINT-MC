//! Creaking hearts (vanilla `CreakingHeartBlock`, `CreakingHeartBlockEntity`): between two
//! pale oak logs in line with it a heart is awake at night and sends out a creaking when a
//! player is near. A blow at that creaking hurts the heart instead: resin seeps out of the
//! logs around it. The creaking falls apart at daybreak, too far away, or when its heart
//! breaks.
//!
//! Whether a heart is awake is its block state, the creaking it sent out is saved with it
//! (`creaking`, a UUID); the rest starts over when it comes back into range. Java clients
//! are sent the trail between the two bit by bit, Bedrock clients draw it from one level
//! event a tick (Mojang's Bedrock server 1.26.71, recorded with tools/bedrock_diff).

use super::update::{P, rel};
use super::*;
use crate::data::items::tags;
use crate::game::command_out::CmdEvent;
use crate::game::gameevent::GameEvent;
use crate::game::mob::kinds::creaking::{self, Ask};
use crate::game::mob::{Damage, SpawnReason, types_gen::id as mob_id};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::Dir;
use gameevent::GameCtx;

/// How far from its heart a creaking gets before it is let go, and how close a player has
/// to be for one to come.
const TOO_FAR: f64 = 34.0;
const PLAYER_WITHIN: f64 = 32.0;
/// A heart looks after itself every 20 to 24 ticks.
const UPDATE_TICKS: i32 = 20;
/// What a hurt heart does lasts 100 ticks, the trail half of that.
const HURT_TICKS: i32 = 100;
const TRAIL_TICKS: i32 = 50;
/// A creaking that is gone (not loaded yet) is waited for this long.
const GRACE_TICKS: u32 = 30;
/// The trail towards the creaking, and towards the heart.
pub(super) const ORANGE: i32 = 16545810;
pub(super) const GRAY: i32 = 6250335;

/// Bedrock level events: the smoke a heart's creaking comes out of (its size in the data),
/// the bits it falls into, and the trail.
const BEDROCK_SPAWN: i32 = 2004;
const BEDROCK_CRUMBLE: i32 = 16478;
const BEDROCK_TRAIL: i32 = 9816;

/// What a heart keeps between ticks (vanilla's block entity fields).
#[derive(Clone, Debug, Default)]
pub(super) struct Heart {
    /// The creaking it sent out, and its entity id once it was found.
    creaking: Option<Uuid>,
    id: Option<i32>,
    /// Ticks since the creaking was lost sight of, or since the heart was loaded.
    waited: u32,
    ticker: i32,
    /// Ticks left of being hurt, and where the creaking was last.
    hurt: i32,
    towards: [f64; 3],
    /// What a comparator reads.
    signal: i32,
}

fn state_of(state: u16) -> &'static str {
    kind::value(state, "creaking_heart_state").unwrap_or("uprooted")
}

fn with_state(state: u16, s: &str) -> u16 {
    kind::set_str(state, "creaking_heart_state", s)
}

fn is_heart(state: u16) -> bool {
    interact::ib(state) == interact::Ib::CreakingHeart
}

fn is_pale_oak_log(state: u16) -> bool {
    tags().block("pale_oak_logs").is_some_and(|t| t.contains(registry().block_index(state)))
}

fn centre(p: P) -> [f64; 3] {
    p.map(|c| c as f64 + 0.5)
}

/// How far along the trail the sound of a hurt heart is, by the ticks left (0.2 to 0.92),
/// and Bedrock's number for its pitch.
fn trail_progress(left: i32) -> (f32, i32) {
    let p = 0.2 + 0.8 * (HURT_TICKS - left) as f32 / HURT_TICKS as f32;
    (p, ((p - 0.5) * 2000.0) as i32)
}

/// The creaking that a heart's block entity names.
fn saved_creaking(be: &Compound) -> Option<Uuid> {
    crate::game::mob::save::uuid_of(be.get("creaking")?)
}

impl Sim {
    /// The `creaking_active` attribute: the night of the day timeline, a little longer than for
    /// other monsters.
    fn creakings_active(&self, p: P) -> bool {
        self.env(Attr::CREAKING_ACTIVE, p).as_bool()
    }

    /// What is known of the heart at `pos`, read from its block entity the first time.
    fn heart(&mut self, pos: P) -> &mut Heart {
        if !self.bx.hearts.contains_key(&pos) {
            let [x, y, z] = pos;
            let be = self.world.block_entity(x, y, z);
            if be.is_none() && is_heart(self.bs(pos)) {
                // A new heart: with a block entity it is found and ticks again after a restart.
                self.world.set_block_entity(x, y, z, "creaking_heart", Compound::new());
            }
            let creaking = be.and_then(|b| saved_creaking(&b));
            self.bx.hearts.insert(pos, Heart { creaking, ..Default::default() });
        }
        self.bx.hearts.get_mut(&pos).unwrap()
    }

    /// `loadAdditional`: a command wrote the block entity at `pos`, maybe a heart's.
    pub(super) fn creaking_heart_loaded(&mut self, pos: P) {
        if let Some(h) = self.bx.hearts.get_mut(&pos) {
            h.creaking = self.world.block_entity(pos[0], pos[1], pos[2]).and_then(|b| saved_creaking(&b));
            h.id = None;
            h.waited = 0;
        }
    }

    /// `setCreakingInfo` and `clearCreakingInfo`.
    fn heart_set_creaking(&mut self, pos: P, creaking: Option<(Uuid, i32)>) {
        let h = self.heart(pos);
        h.creaking = creaking.map(|c| c.0);
        h.id = creaking.map(|c| c.1);
        let [x, y, z] = pos;
        if !is_heart(self.bs(pos)) {
            return;
        }
        let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
        match creaking {
            Some((u, _)) => be.insert("creaking", Tag::IntArray(conduit::uuid_ints(u))),
            None => {
                be.remove("creaking");
            }
        }
        self.world.set_block_entity(x, y, z, "creaking_heart", be);
    }

    /// `getCreakingProtector`: the creaking the heart sent out, if it is in the world.
    fn heart_creaking(&mut self, pos: P) -> Option<i32> {
        let h = self.heart(pos);
        let uuid = h.creaking?;
        if let Some(id) = h.id {
            if self.mobs.list.get(&id).is_some_and(|m| !m.removed && m.uuid == uuid) {
                return Some(id);
            }
            let h = self.heart(pos);
            h.id = None;
            h.waited = 0;
        }
        let found = self.mobs.list.by_uuid(uuid).filter(|id| self.mobs.list[id].ty == mob_id::CREAKING);
        if found.is_some() {
            self.heart(pos).id = found;
        } else if self.heart(pos).waited >= GRACE_TICKS {
            self.heart_set_creaking(pos, None);
        }
        found
    }

    /// `serverTick`, for a heart in a ticking chunk.
    pub(super) fn creaking_heart_tick(&mut self, pos: P, state: u16) {
        if state_of(state) == "uprooted" {
            return;
        }
        self.heart(pos).waited += 1;
        let creaking = self.heart_creaking(pos);
        let signal = creaking.map_or(0, |id| 15 - (self.heart_distance(pos, id).clamp(0.0, 32.0) / 32.0 * 15.0).floor() as i32);
        let h = self.heart(pos);
        if h.signal != signal {
            h.signal = signal;
            self.update_neighbour_for_output_signal(pos, kind::block(state));
        }
        if self.heart(pos).hurt > 0 {
            self.heart_hurting(pos, creaking);
        }
        let h = self.heart(pos);
        h.ticker -= 1;
        if h.ticker + 1 >= 0 {
            return;
        }
        h.ticker = UPDATE_TICKS + fastrand::i32(0..5);
        let held = h.creaking.is_some();
        let now = with_state(state, if !held && !self.heart_has_logs(pos, state) { "uprooted" } else { self.heart_awake_state(pos) });
        if now != state {
            self.set_and_update(pos, now);
        }
        if !held {
            if state_of(now) == "awake" {
                self.heart_sends_creaking(pos, now);
            }
        } else if let Some(id) = self.heart_creaking(pos) {
            let day = !self.creakings_active(pos) && !self.mobs.list.get(&id).is_some_and(|m| m.persistent);
            if day || self.heart_distance(pos, id) > TOO_FAR || self.with_mob(id, |m, cx| creaking::holds_player(m, cx)) == Some(true) {
                self.heart_lets_go(pos, None);
            }
        }
    }

    fn heart_awake_state(&self, p: P) -> &'static str {
        if self.creakings_active(p) { "awake" } else { "dormant" }
    }

    /// `hasRequiredLogs`: pale oak logs on both sides of the heart, all in line.
    fn heart_has_logs(&self, pos: P, state: u16) -> bool {
        let axis = kind::value(state, "axis").unwrap_or("y");
        let sides = match axis {
            "x" => [4, 5],
            "z" => [2, 3],
            _ => [0, 1],
        };
        sides.into_iter().all(|d| {
            let s = self.bs(rel(pos, d));
            is_pale_oak_log(s) && kind::value(s, "axis").is_none_or(|a| a == axis)
        })
    }

    /// `distanceToCreaking`: from the middle of the heart's bottom.
    fn heart_distance(&self, pos: P, id: i32) -> f64 {
        let at = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
        self.mobs.list.get(&id).map_or(0.0, |m| m.dist_sqr(at).sqrt())
    }

    /// `updateState` of the block: a heart put between its logs, or given them, comes alive.
    pub(super) fn creaking_heart_state(&self, pos: P, state: u16) -> u16 {
        if state_of(state) == "uprooted" && self.heart_has_logs(pos, state) { with_state(state, self.heart_awake_state(pos)) } else { state }
    }

    /// The scheduled tick after a neighbour changed.
    pub(super) fn creaking_heart_updated(&mut self, pos: P, state: u16) {
        let now = self.creaking_heart_state(pos, state);
        if now != state {
            self.set_and_update(pos, now);
        }
    }

    /// `spawnProtector`, when monsters may spawn and a player is near.
    fn heart_sends_creaking(&mut self, pos: P, state: u16) {
        if self.s.difficulty == 0 || !self.rules.bool("spawn_mobs") || !self.rules.bool("spawn_monsters") {
            return;
        }
        let corner = pos_f(pos);
        let near = |p: &Player| {
            let d = [p.snap.pos.x - corner[0], p.snap.pos.y - corner[1], p.snap.pos.z - corner[2]];
            p.draws_mobs() && d.iter().map(|v| v * v).sum::<f64>() < PLAYER_WITHIN * PLAYER_WITHIN
        };
        if !self.players.values().any(near) {
            return;
        }
        let Some(id) = self.spawn_on_collider(mob_id::CREAKING, SpawnReason::Spawner, pos, 5, [16, 8], true) else { return };
        let Some((uuid, at, size)) = self.mobs.list.get(&id).map(|m| (m.uuid, m.pos, [m.width(), m.height()])) else { return };
        self.game_event(GameEvent::EntityPlace, at, GameCtx::by(id));
        self.mob_appears(id);
        let foot = at.map(|c| c.floor());
        let data = (size[0].ceil() as i32) | (size[1].ceil() as i32) << 8;
        self.broadcast_near(at, 64.0, Event::BedrockLevelEvent { pos: foot.map(|c| c as f32), id: BEDROCK_SPAWN, data });
        self.heart_set_creaking(pos, Some((uuid, id)));
        self.with_mob(id, |m, cx| {
            creaking::set_home(m, pos);
            crate::game::mob::combat::make_sound(m, cx, "entity.creaking.spawn", "creaking_heart_spawn");
        });
        self.heart_sound(centre(pos), "block.creaking_heart.spawn", 1.0);
        self.broadcast_near(corner, 16.0, Event::LevelSound { pos: corner, name: "creaking_heart_spawn", extra: -1, state, entity: "" });
    }

    /// What a creaking asks of its heart, or the world (`Action::Creaking`).
    pub(super) fn creaking_asks(&mut self, id: i32, ask: Ask) {
        match ask {
            Ask::Protected { home } => {
                if !self.heart_protects(home, id) {
                    if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed && m.health > 0.0) {
                        m.set_health(0.0);
                        // (Vanilla asks before its turn, which is the first of its death then.)
                        m.death_time += 1;
                    }
                }
            }
            Ask::Swayed { home, by_player } => {
                if self.heart_protects(home, id) {
                    if by_player {
                        self.heart_hurt(home, id);
                    }
                    self.with_mob(id, |m, cx| {
                        let (java, bedrock) = m.b.hurt_sound(m, &Damage::of(DamageKind::Generic));
                        crate::game::mob::combat::make_sound(m, cx, java, bedrock);
                    });
                }
            }
            Ask::Crumbles { centre, size } => {
                let spread = [size[0], size[1], size[0]].map(|v| (v * 0.3) as f32);
                for (name, props, count) in [("pale_oak_wood", None, 100), ("creaking_heart", Some(("creaking_heart_state", "awake")), 10)] {
                    let mut block = Compound::new();
                    block.insert("id", Tag::String(format!("minecraft:{name}")));
                    if let Some((k, v)) = props {
                        let mut p = Compound::new();
                        p.insert(k, Tag::String(v.into()));
                        block.insert("properties", Tag::Compound(p));
                    }
                    let mut options = Compound::new();
                    options.insert("block_state", Tag::Compound(block));
                    self.java_particle("block_crumble", &options, false, centre, spread, count);
                }
                self.broadcast_near(centre, 64.0, Event::BedrockLevelEvent { pos: centre.map(|c| c as f32), id: BEDROCK_CRUMBLE, data: 0 });
            }
        }
    }

    /// Particles only Java players are sent (`ServerLevel.sendParticles`; `far`: with
    /// `overrideLimiter` and `alwaysShow`, seen from 512 blocks).
    fn java_particle(&self, name: &str, options: &Compound, far: bool, pos: [f64; 3], delta: [f32; 3], count: i32) {
        use crate::game::particle;
        let Some(ty) = particle::by_name(&format!("minecraft:{name}")) else { return };
        let Ok(mut p) = particle::parse(ty, Some(options)) else { return };
        p.bedrock = "";
        p.always = far;
        let range = if far { 512.0 } else { 32.0 };
        self.broadcast_near(pos, range, Event::Cmd(Arc::new(CmdEvent::Particle { particle: p, force: far, pos, delta, speed: 0.0, count })));
    }

    /// A bit of a colour that flies from one place to another (`TrailParticleOption`), for Java
    /// players.
    pub(super) fn trail(&self, from: [f64; 3], to: [f64; 3], color: i32, ticks: i32, far: bool) {
        let mut o = Compound::new();
        o.insert("target", Tag::List(6, to.map(Tag::Double).to_vec()));
        o.insert("color", Tag::Int(color));
        o.insert("duration", Tag::Int(ticks));
        self.java_particle("trail", &o, far, from, [0.0; 3], 1);
    }

    /// `isProtector`. A heart that isn't loaded is taken at the creaking's word.
    fn heart_protects(&mut self, home: P, id: i32) -> bool {
        if !self.world.is_loaded(ChunkPos::of_block(home[0], home[2])) {
            return true;
        }
        is_heart(self.bs(home)) && self.heart_creaking(home) == Some(id)
    }

    /// `creakingHurt`: a player's blow at its creaking starts the trail and draws resin,
    /// unless the heart is still hurting.
    fn heart_hurt(&mut self, pos: P, id: i32) {
        if self.heart(pos).hurt > 0 {
            return;
        }
        self.heart_trail(pos, id, 0, 20);
        let state = self.bs(pos);
        if state_of(state) == "awake" {
            for _ in 0..fastrand::i32(2..=3) {
                if let Some(p) = self.spread_resin(pos) {
                    let resin = self.bs(p);
                    self.heart_sound(centre(p), "block.resin.place", 1.0);
                    self.broadcast_near(centre(p), 16.0, Event::LevelSound { pos: centre(p), name: "place", extra: -1, state: resin, entity: "" });
                    self.game_event_at(GameEvent::BlockPlace, p, GameCtx::block(state));
                }
            }
        }
        let middle = self.creaking_middle(id);
        let h = self.heart(pos);
        h.hurt = HURT_TICKS;
        h.towards = middle.unwrap_or(centre(pos));
    }

    fn creaking_middle(&self, id: i32) -> Option<[f64; 3]> {
        self.mobs.list.get(&id).map(|m| [m.pos[0], m.pos[1] + m.height() / 2.0, m.pos[2]])
    }

    /// A tick of a hurting heart: the trail for the first half, and ten times the sound that
    /// moves from the creaking to the heart.
    fn heart_hurting(&mut self, pos: P, creaking: Option<i32>) {
        let left = self.heart(pos).hurt;
        if let Some(id) = creaking.filter(|_| left > TRAIL_TICKS) {
            self.heart_trail(pos, id, 1, 1);
        }
        if left % 10 == 0 {
            if let Some(c) = creaking.and_then(|id| self.creaking_middle(id)) {
                self.heart(pos).towards = c;
            }
            let from = self.heart(pos).towards;
            let to = centre(pos);
            let (progress, pitch) = trail_progress(left);
            let at: [f64; 3] = std::array::from_fn(|a| (to[a] - from[a]) * progress as f64 + from[a]);
            self.heart_sound(at.map(|c| c.floor() + 0.5), "block.creaking_heart.hurt", left as f32 / 2.0 / 100.0 + 0.5);
            self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "block.creaking_heart.trail", extra: pitch, state: 0, entity: "" });
        }
        self.heart(pos).hurt = left - 1;
    }

    /// `emitParticles`: so many bits fly to the creaking, and so many to the heart.
    fn heart_trail(&self, pos: P, id: i32, to_creaking: i32, to_heart: i32) {
        let Some(bb) = self.mobs.list.get(&id).map(|m| m.bb()) else { return };
        let Some(middle) = self.creaking_middle(id) else { return };
        for (n, color, out) in [(to_creaking, ORANGE, true), (to_heart, GRAY, false)] {
            for _ in 0..n {
                let there: [f64; 3] = std::array::from_fn(|a| bb.min[a] + fastrand::f64() * (bb.max[a] - bb.min[a]));
                let here: [f64; 3] = std::array::from_fn(|a| pos[a] as f64 + fastrand::f64());
                let (from, to) = if out { (here, there) } else { (there, here) };
                self.trail(from, to, color, fastrand::i32(0..40) + 10, true);
            }
        }
        let mut tag = Compound::new();
        for (name, n, at) in [("Creaking", to_creaking, middle), ("Heart", to_heart, pos.map(f64::from))] {
            tag.insert(format!("{name}Amount"), Tag::Int(n));
            for (axis, v) in ["X", "Y", "Z"].into_iter().zip(at) {
                tag.insert(format!("{name}{axis}"), Tag::Float(v as f32));
            }
        }
        self.broadcast_near(middle, 64.0, Event::BedrockLevelEventNbt { pos: pos_f(pos), id: BEDROCK_TRAIL, body: gameevent::bedrock_nbt_body(&tag) });
    }

    /// `spreadResin`: a resin clump on the first free side of the pale oak logs within two
    /// steps of the heart, taken in random order.
    fn spread_resin(&mut self, heart: P) -> Option<P> {
        let shuffled = || {
            let mut d = [0u8, 1, 2, 3, 4, 5];
            fastrand::shuffle(&mut d);
            d
        };
        let resin = kind::default_state("resin_clump");
        let mut queue = std::collections::VecDeque::from([(heart, 0)]);
        let mut seen: Vec<P> = Vec::new();
        while let Some((p, depth)) = queue.pop_front() {
            if seen.contains(&p) {
                continue;
            }
            seen.push(p);
            if is_pale_oak_log(self.bs(p)) {
                for d in shuffled() {
                    let q = rel(p, d);
                    let there = self.bs(q);
                    let fluid = crate::game::fluid::of(there);
                    let clump = if registry().info(there).has(flag::AIR) {
                        resin
                    } else if registry().block_of(there).name == "water" && fluid == crate::game::fluid::FluidState::source_of(crate::data::behavior::WATER) {
                        kind::set_bool(resin, "waterlogged", true)
                    } else {
                        there
                    };
                    let side = Dir::ALL[d as usize].opposite().name();
                    if kind::block(clump) == kind::block(resin) && !kind::get_bool(clump, side) {
                        self.set_and_update(q, kind::set_bool(clump, side, true));
                        return Some(q);
                    }
                }
            }
            if seen.len() >= 64 {
                return None;
            }
            if depth < 2 {
                for d in shuffled() {
                    let q = rel(p, d);
                    if is_pale_oak_log(self.bs(q)) {
                        queue.push_back((q, depth + 1));
                    }
                }
            }
        }
        None
    }

    /// `removeProtector`: the heart's creaking falls apart, after some twitching when
    /// someone or something broke the heart (`by`).
    pub(super) fn heart_lets_go(&mut self, pos: P, by: Option<Damage>) {
        if let Some(id) = self.heart_creaking(pos) {
            self.with_mob(id, |m, cx| match by {
                Some(d) => creaking::heart_broken(m, cx, d),
                None => creaking::tear_down(m, cx),
            });
            self.heart_set_creaking(pos, None);
        }
    }

    /// `playerWillDestroy` and `onExplosionHit`: whoever broke the heart ends its creaking,
    /// and a natural one gives a player experience.
    pub(super) fn creaking_heart_broken(&mut self, pos: P, state: u16, by: Damage) {
        if !is_heart(state) {
            return;
        }
        self.heart_lets_go(pos, Some(by));
        let earns = by.attacker.and_then(|a| self.players.get(&a)).is_some_and(|p| p.gamemode != 1 && p.gamemode != 3);
        if earns && kind::get_bool(state, "natural") && self.rules.bool("block_drops") {
            self.award_xp(centre(pos), fastrand::i32(20..=24));
        }
    }

    /// Another block took the heart's place: its creaking falls apart. One that nobody told
    /// (`quietly`: a command) misses its heart with its next tick, and dies of that.
    pub(super) fn creaking_heart_replaced(&mut self, pos: P, old: u16, quietly: bool) {
        if !quietly {
            self.heart_lets_go(pos, None);
        }
        self.bx.hearts.remove(&pos);
        self.update_neighbour_for_output_signal(pos, kind::block(old));
    }

    /// The heart left everyone's range: it starts over from its block entity.
    pub(super) fn creaking_heart_left(&mut self, pos: P) {
        if !self.bx.hearts.is_empty() {
            self.bx.hearts.remove(&pos);
        }
    }

    /// `getAnalogOutputSignal`.
    pub(super) fn creaking_heart_signal(&self, state: u16, pos: P) -> i32 {
        if state_of(state) == "uprooted" { 0 } else { self.bx.hearts.get(&pos).map_or(0, |h| h.signal) }
    }

    fn heart_sound(&self, pos: [f64; 3], java: &'static str, volume: f32) {
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume, pitch: 1.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers Mojang's Bedrock server sends with the ten sounds of a hurt heart.
    #[test]
    fn trail_pitches() {
        let sent: Vec<i32> = (1..=10).rev().map(|n| trail_progress(n * 10).1).collect();
        assert_eq!(sent, [-600, -440, -279, -120, 39, 200, 360, 520, 679, 840]);
    }
}
