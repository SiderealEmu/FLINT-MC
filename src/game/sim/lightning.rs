//! Lightning, ported from vanilla 26.4.1 `LightningBolt`, `LightningRodBlock`,
//! `ServerLevel.tickThunder` / `findLightningTargetAround` and the channeling enchantment
//! (its `hit_block` and `post_attack` effects).
//!
//! A bolt is a mob-framework entity (`mob::lightning`), ticked here with the projectiles: it
//! strikes on its first tick (fire on normal and hard, the lightning rod under it, copper
//! scraped back a stage), then flashes one to three more times, setting fire again and
//! striking every entity within 3 blocks (6 more upwards) on each flash: 5 lightning damage
//! and 8 seconds of burning. Java clients draw the bolt and play its thunder themselves;
//! Bedrock clients are sent the thunder and impact sounds, as Geyser and Dragonfly do.

use super::redstone::prio;
use super::update::*;
use super::*;
use crate::data::blocks::registry;
use crate::game::mob::lightning::{self as lt};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::view::Region;
use crate::game::mob::{Mob, MobType, motion};
use crate::game::physics::Aabb;
use crate::world::chunk::{HM_MOTION_BLOCKING, HM_WORLD_SURFACE};

/// `LightningRodBlock.ACTIVATION_TICKS`.
const ROD_TICKS: u32 = 8;
/// How far a storm's bolt looks for a lightning rod (`LightningRodBlock.RANGE`).
const ROD_RANGE: i32 = 128;
/// Java level event: electric sparks along an axis (0 to 2) or on every face (-1).
const SPARKS: i32 = 3002;
/// Bedrock `LevelEvent` ParticlesElectricSpark (Geyser maps Java's sparks to it).
const BEDROCK_SPARKS: i32 = 2033;

#[inline]
fn powered(s: u16) -> bool {
    kind::get_bool(s, "powered")
}

#[inline]
fn facing(s: u16) -> u8 {
    kind::get_dir(s, "facing").unwrap_or(UP)
}

fn in_tag(tag: &str, s: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(s)))
}

/// `WeatheringCopper` blocks (any stage), by their vanilla class.
fn is_weathering(s: u16) -> bool {
    let c = crate::data::items::block_extra(kind::block(s)).class;
    c.starts_with("WeatheringCopper") || c == "WeatheringLanternBlock" || c == "WeatheringLightningRodBlock"
}

/// A copper block's name a stage less weathered (`WeatheringCopper.getPrevious`).
fn previous_name(name: &str) -> Option<String> {
    if let Some(b) = name.strip_prefix("oxidized_") {
        return Some(format!("weathered_{b}"));
    }
    if let Some(b) = name.strip_prefix("weathered_") {
        return Some(format!("exposed_{b}"));
    }
    name.strip_prefix("exposed_").map(|b| if b == "copper" { "copper_block".to_string() } else { b.to_string() })
}

/// The same block in `name`, keeping the properties both have.
fn with_name(s: u16, name: &str) -> Option<u16> {
    let b = registry().block(name)?;
    Some(crate::world::worldgen::feature::state::with_properties_of(b.default, s))
}

/// `WeatheringCopper.getPrevious`.
fn copper_previous(s: u16) -> Option<u16> {
    previous_name(registry().block_of(s).name).and_then(|n| with_name(s, &n))
}

/// `WeatheringCopper.getFirst`: back to unaffected copper.
fn copper_first(s: u16) -> u16 {
    let mut cur = s;
    while let Some(p) = copper_previous(cur) {
        cur = p;
    }
    cur
}

/// `LightningBolt.getStrikePosition`: the block just under the bolt.
fn strike_pos(pos: [f64; 3]) -> P {
    [pos[0].floor() as i32, (pos[1] - 1.0e-6).floor() as i32, pos[2].floor() as i32]
}

#[derive(Clone, Copy, Debug)]
enum Struck {
    Player(i32),
    Mob(i32),
    Simple(i32),
}

impl Sim {
    /// A bolt at `pos` (`EntityType.LIGHTNING_BOLT.create` and `addFreshEntity`); `cause` is
    /// the player whose channeling called it. Returns its entity id.
    pub(super) fn strike_lightning(&mut self, pos: [f64; 3], cause: Option<i32>, visual_only: bool) -> i32 {
        self.add_mob(lt::lightning(pos, cause, visual_only))
    }

    /// `LightningBolt.tick`.
    pub(super) fn lightning_tick(&mut self, m: &mut Mob) {
        let Some(b) = lt::bolt(m) else { return };
        let (pos, visual_only) = (m.pos, b.visual_only);
        if b.life == 2 {
            if matches!(self.s.difficulty, 2 | 3) {
                let n = self.lightning_fire(pos, visual_only, 4);
                lt::bolt_mut(m).unwrap().blocks_set_on_fire += n;
            }
            self.power_lightning_rod(strike_pos(pos));
            self.clear_copper_on_strike(strike_pos(pos));
            self.game_event_from(GameEvent::LightningStrike, pos, m, None);
            if !m.silent {
                for name in ["thunder", "explode"] {
                    self.broadcast(Event::LevelSound { pos, name, extra: -1, state: 0, entity: "minecraft:lightning_bolt" });
                }
            }
        }
        let b = lt::bolt_mut(m).unwrap();
        b.life -= 1;
        if b.life < 0 {
            if b.flashes == 0 {
                m.removed = true;
                self.adv_lightning_later(m);
            } else if b.life < -fastrand::i32(0..10) {
                b.flashes -= 1;
                b.life = 1;
                let n = self.lightning_fire(pos, visual_only, 0);
                lt::bolt_mut(m).unwrap().blocks_set_on_fire += n;
            }
        }
        if lt::bolt(m).unwrap().life >= 0 && !visual_only {
            let area = Aabb { min: [pos[0] - 3.0, pos[1] - 3.0, pos[2] - 3.0], max: [pos[0] + 3.0, pos[1] + 9.0, pos[2] + 3.0] };
            let struck = self.struck_in(&area, m.id);
            for &s in &struck {
                self.thunder_hit(s, m);
            }
            let b = lt::bolt_mut(m).unwrap();
            let mut ids = Vec::with_capacity(struck.len());
            for s in struck {
                let (Struck::Player(i) | Struck::Mob(i) | Struck::Simple(i)) = s;
                ids.push(i);
                if !b.hit.contains(&i) {
                    b.hit.push(i);
                }
            }
            if let Some(cause) = b.cause {
                self.adv_channeled(cause, &ids);
            }
        }
    }

    /// `LightningStrikeTrigger` as the bolt goes: for each player within 256 blocks, with
    /// the living entities near the bolt it did not strike. Fired once the bolt is back in
    /// the mob list (its entity condition tests the bolt).
    fn adv_lightning_later(&mut self, m: &Mob) {
        let at = m.pos;
        let mut players: Vec<i32> = self
            .players
            .values()
            .filter(|p| {
                let d = [p.snap.pos.x - at[0], p.snap.pos.y - at[1], p.snap.pos.z - at[2]];
                ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32) < 256.0
            })
            .map(|p| p.snap.id)
            .collect();
        players.retain(|&id| self.adv_wants(id, crate::game::sim::commands::triggers::kind::LIGHTNING_STRIKE));
        if players.is_empty() {
            return;
        }
        let hit = &lt::bolt(m).unwrap().hit;
        let area = Aabb { min: [at[0] - 15.0, at[1] - 15.0, at[2] - 15.0], max: [at[0] + 15.0, at[1] + 6.0 + 15.0, at[2] + 15.0] };
        let mut viewers = Vec::new();
        for p in self.players.values() {
            if !p.dead && Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], 0.6, 1.8).intersects(&area) {
                viewers.push(p.snap.id);
            }
        }
        for (&id, o) in &self.mobs.list {
            if id != m.id && o.alive() && o.bb().intersects(&area) {
                viewers.push(id);
            }
        }
        for (&id, e) in &self.entities {
            let s = e.size();
            if Aabb::at(e.pos, s, s).intersects(&area) {
                viewers.push(id);
            }
        }
        viewers.retain(|i| !hit.contains(i));
        viewers.sort_unstable();
        players.sort_unstable();
        for id in players {
            self.adv_lightning_queue(id, m.id, viewers.clone());
        }
    }

    /// The living (and simple) entities a flash reaches, in id order.
    fn struck_in(&self, area: &Aabb, me: i32) -> Vec<Struck> {
        let mut out = Vec::new();
        for p in self.players.values() {
            if p.dead || p.gamemode == 3 {
                continue;
            }
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            if Aabb::at(pos, 0.6, 1.8).intersects(area) {
                out.push(Struck::Player(p.snap.id));
            }
        }
        for (&id, o) in &self.mobs.list {
            if id != me && !o.removed && o.ty != ty::LIGHTNING_BOLT && o.bb().intersects(area) {
                out.push(Struck::Mob(id));
            }
        }
        for (&id, e) in &self.entities {
            let s = e.size();
            if Aabb::at(e.pos, s, s).intersects(area) {
                out.push(Struck::Simple(id));
            }
        }
        out.sort_by_key(|s| match *s {
            Struck::Player(i) | Struck::Mob(i) | Struck::Simple(i) => i,
        });
        out
    }

    /// `Entity.thunderHit` (and `ItemEntity`/`ExperienceOrb.hurtServer`): a tick closer to
    /// burning, 8 seconds of it from rest, and 5 lightning damage.
    fn thunder_hit(&mut self, s: Struck, bolt: &Mob) {
        match s {
            Struck::Player(id) => {
                let Some(p) = self.players.get_mut(&id) else { return };
                let f = p.env.fire + 1;
                super::environment::set_fire(p, f);
                if p.env.fire == 0 {
                    super::environment::ignite_for(p, 160);
                }
                self.hurt(id, 5.0, DamageKind::LightningBolt, None, 0.0);
            }
            Struck::Mob(id) => {
                if self.mob_thunder_hit(id, bolt) {
                    return;
                }
                let Some(m) = self.mobs.list.get_mut(&id) else { return };
                // Flint's mobs rest at 0 fire ticks where vanilla's rest at -1, so a mob at
                // rest catches fire as vanilla's does when the strike brings it to 0.
                if m.fire_ticks <= 0 {
                    motion::ignite_for_ticks(m, 160);
                } else {
                    m.fire_ticks += 1;
                }
                if m.t.has(MobType::LIVING) {
                    self.hurt_mob(id, 5.0, DamageKind::LightningBolt, None);
                }
            }
            Struck::Simple(id) => {
                // `Entity.thunderHit`: a tick more fire (eight seconds if that brings it to
                // nothing), then 5 damage, an item's or orb's whole health (netherite resists
                // fire, not lightning; an invulnerable one is only set burning).
                let Some(e) = self.entities.get_mut(&id).filter(|e| matches!(e.body, Body::Item { .. } | Body::Xp { .. })) else { return };
                e.fire += 1;
                if e.fire == 0 {
                    self.entity_ignite(id, 160);
                }
                self.entity_hurt(id, DamageKind::LightningBolt, 5.0, None);
            }
        }
    }

    /// What a mob does when lightning strikes it instead of burning and getting hurt
    /// (`thunderHit` overrides: creepers charge, pigs and villagers convert, mooshrooms change
    /// colour, turtles drop a bowl, copper golems). True when the mob handled the strike.
    /// The types' `Behavior::thunder_hit`.
    fn mob_thunder_hit(&mut self, id: i32, bolt: &Mob) -> bool {
        let bolt = bolt.id;
        self.with_mob(id, |m, cx| {
            let b = m.b;
            b.thunder_hit(m, cx, bolt)
        })
        .unwrap_or(false)
    }

    /// `LightningBolt.spawnFire`: fire where the bolt stands and at `extra` random blocks
    /// next to it, where fire may spread and would stay. Returns how many it lit.
    fn lightning_fire(&mut self, pos: [f64; 3], visual_only: bool, extra: i32) -> i32 {
        if visual_only {
            return 0;
        }
        let at = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
        if !self.can_spread_fire_around(at) {
            return 0;
        }
        let mut lit = 0;
        let mut light = |sim: &mut Sim, q: P| {
            let fire = sim.fire_state_at(q);
            if registry().info(sim.bs(q)).has(crate::data::blocks::flag::AIR) && sim.fire_survives(fire, q) {
                sim.set_and_update(q, fire);
                lit += 1;
            }
        };
        light(self, at);
        for _ in 0..extra {
            let q = [at[0] + fastrand::i32(0..3) - 1, at[1] + fastrand::i32(0..3) - 1, at[2] + fastrand::i32(0..3) - 1];
            light(self, q);
        }
        lit
    }

    // ---------- lightning rods ----------

    fn power_lightning_rod(&mut self, p: P) {
        let s = self.bs(p);
        if kind::of(s) == Kind::LightningRod {
            self.lightning_rod_strike(s, p);
        }
    }

    /// `LightningRodBlock.onLightningStrike`: powered for 8 ticks, strongly into the block
    /// it stands on, with sparks along it.
    pub(super) fn lightning_rod_strike(&mut self, s: u16, p: P) {
        self.set_and_update(p, kind::set_bool(s, "powered", true));
        self.rod_update_neighbours(s, p);
        self.schedule_block(p, kind::block(s), ROD_TICKS, prio::NORMAL);
        let axis = match facing(s) {
            WEST | EAST => 0,
            DOWN | UP => 1,
            _ => 2,
        };
        self.sparks(p, axis);
    }

    /// `LightningRodBlock.updateNeighbours`: the block behind the rod's tip.
    fn rod_update_neighbours(&mut self, s: u16, p: P) {
        let front = opposite(facing(s));
        let toward = self.initial_orientation(Some(front), None);
        self.update_neighbors_toward(rel(p, front), kind::block(s), toward);
    }

    /// `LightningRodBlock.tick`: unpowered again.
    pub(super) fn lightning_rod_tick(&mut self, s: u16, p: P) {
        self.set_and_update(p, kind::set_bool(s, "powered", false));
        self.rod_update_neighbours(s, p);
    }

    /// `LightningRodBlock.onPlace`: a powered rod placed (or loaded by a structure) turns off.
    pub(super) fn lightning_rod_on_place(&mut self, s: u16, p: P, old: u16) {
        if kind::block(old) != kind::block(s) && powered(s) && !self.has_block_tick(p, kind::block(s)) {
            self.schedule_block(p, kind::block(s), ROD_TICKS, prio::NORMAL);
        }
    }

    /// `LightningRodBlock.affectNeighborsAfterRemoval`.
    pub(super) fn lightning_rod_after_removal(&mut self, s: u16, p: P) {
        if powered(s) {
            self.rod_update_neighbours(s, p);
        }
    }

    fn sparks(&self, p: P, data: i32) {
        let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(c, 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: SPARKS, bedrock: 0, data });
        self.broadcast_near(c, 64.0, Event::BedrockLevelEvent { pos: [c[0] as f32, c[1] as f32, c[2] as f32], id: BEDROCK_SPARKS, data: 0 });
    }

    // ---------- copper ----------

    /// `LightningBolt.clearCopperOnLightningStrike`: struck weathering copper goes back to
    /// unaffected, and 3 to 5 random walks of up to 8 steps scrape copper nearby a stage back.
    fn clear_copper_on_strike(&mut self, p: P) {
        let s = self.bs(p);
        let weathering = is_weathering(s);
        let waxed = registry().block_of(s).name.starts_with("waxed_");
        if !weathering && !waxed {
            return;
        }
        if weathering {
            let first = copper_first(s);
            if first != s {
                self.set_and_update(p, first);
            }
        }
        for _ in 0..fastrand::i32(0..3) + 3 {
            let steps = fastrand::i32(0..8) + 1;
            let mut at = p;
            for _ in 0..steps {
                match self.copper_scrape_step(at) {
                    Some(q) => at = q,
                    None => break,
                }
            }
        }
    }

    /// `randomStepCleaningCopper`: the first weathering copper block of 10 random picks in
    /// the cube around `p` goes a stage back (with sparks on its faces).
    fn copper_scrape_step(&mut self, p: P) -> Option<P> {
        for _ in 0..10 {
            let q = [p[0] + fastrand::i32(-1..=1), p[1] + fastrand::i32(-1..=1), p[2] + fastrand::i32(-1..=1)];
            let s = self.bs(q);
            if is_weathering(s) {
                if let Some(prev) = copper_previous(s) {
                    self.set_and_update(q, prev);
                }
                self.sparks(q, -1);
                return Some(q);
            }
        }
        None
    }

    // ---------- storms ----------

    /// `ServerLevel.tickThunder` for a chunk near a player: one try in 100000 while it
    /// thunders, aimed by `find_lightning_target`, where it rains.
    pub(super) fn tick_thunder_chunk(&mut self, cp: ChunkPos) {
        if !self.time.is_raining() || !self.time.is_thundering() || fastrand::i32(0..100000) != 0 {
            return;
        }
        self.eng.rand_value = self.eng.rand_value.wrapping_mul(3).wrapping_add(1013904223);
        let v = self.eng.rand_value >> 2;
        let pos = self.find_lightning_target([cp.x * 16 + (v & 15), 0, cp.z * 16 + (v >> 8 & 15)]);
        if !self.is_raining_at(pos) {
            return;
        }
        let trap = self.thunder_trap(pos);
        self.strike_lightning([pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5], None, trap);
    }

    /// The skeleton trap roll of `tickThunder` (`spawn_mobs`, effective difficulty / 100, no
    /// lightning rod below), which spawns a trap skeleton horse and makes the bolt only a
    /// flash.
    fn thunder_trap(&mut self, pos: P) -> bool {
        if !self.rules.bool("spawn_mobs") {
            return false;
        }
        let env = self.mob_env();
        let world = self.world.clone();
        let region = Region::new(&world);
        let scene = Default::default();
        let mut out = Vec::new();
        let local = crate::game::mob::difficulty::at(&env.cx(&region, &scene, &mut out), pos);
        if fastrand::f64() >= local.effective as f64 * 0.01 || in_tag("lightning_rods", self.bs([pos[0], pos[1] - 1, pos[2]])) {
            return false;
        }
        self.spawn_skeleton_trap(pos.map(|v| v as f64));
        true
    }

    /// A skeleton horse that waits for a player to come near (`SkeletonHorse.setTrap`).
    pub(super) fn spawn_skeleton_trap(&mut self, pos: [f64; 3]) -> i32 {
        use crate::game::mob::{SpawnReason, kinds::horse, types_gen::id};
        let mut m = Mob::new(id::SKELETON_HORSE, 0, pos, SpawnReason::Event);
        horse::state_mut(&mut m).trap = true;
        self.add_mob(m)
    }

    /// `ServerLevel.findLightningTargetAround`: the closest lightning rod topping its column
    /// within 128 blocks (struck above its tip), else a random living entity under open sky
    /// near the column, else the top of the column.
    pub(super) fn find_lightning_target(&self, p: P) -> P {
        let top = |x: i32, z: i32, hm: usize| {
            self.world.with_loaded_chunk(ChunkPos::of_block(x, z), |c| c.heightmaps[hm][(((z & 15) << 4) | (x & 15)) as usize] as i32 + MIN_Y)
        };
        let Some(y) = top(p[0], p[2], HM_MOTION_BLOCKING) else { return p };
        let center = [p[0], y, p[2]];
        if let Some(rod) = self.closest_top_rod(center) {
            return rel(rod, UP);
        }
        let area = Aabb {
            min: [center[0] as f64 - 3.0, center[1] as f64 - 3.0, center[2] as f64 - 3.0],
            max: [center[0] as f64 + 4.0, self.dim().max_y() as f64 + 4.0, center[2] as f64 + 4.0],
        };
        let mut found: Vec<P> = Vec::new();
        for pl in self.players.values() {
            let pos = [pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z];
            let bp = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
            if !pl.dead && Aabb::at(pos, 0.6, 1.8).intersects(&area) && self.world.sky_light(bp[0], bp[1], bp[2]) >= 15 {
                found.push(bp);
            }
        }
        for m in self.mobs.list.values() {
            let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
            if !m.removed && m.t.has(MobType::LIVING) && m.bb().intersects(&area) && self.world.sky_light(bp[0], bp[1], bp[2]) >= 15 {
                found.push(bp);
            }
        }
        if !found.is_empty() {
            return found[fastrand::usize(0..found.len())];
        }
        if center[1] == MIN_Y - 1 { rel(rel(center, UP), UP) } else { center }
    }

    /// The lightning rod POI search: rods that are the top block of their column, the
    /// closest within 128 blocks of `center`.
    fn closest_top_rod(&self, center: P) -> Option<P> {
        let mut best: Option<(i64, P)> = None;
        let (c0, c1) = ((center[0] - ROD_RANGE) >> 4, (center[0] + ROD_RANGE) >> 4);
        let (d0, d1) = ((center[2] - ROD_RANGE) >> 4, (center[2] + ROD_RANGE) >> 4);
        for cx in c0..=c1 {
            for cz in d0..=d1 {
                let _ = self.world.with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| {
                    for i in 0..256usize {
                        let (x, z) = ((i & 15) as i32, (i >> 4) as i32);
                        let y = c.heightmaps[HM_WORLD_SURFACE][i] as i32 + MIN_Y - 1;
                        if y < MIN_Y || !in_tag("lightning_rods", c.get(x, y - MIN_Y, z)) {
                            continue;
                        }
                        let q = [cx * 16 + x, y, cz * 16 + z];
                        let d = (0..3).map(|k| ((q[k] - center[k]) as i64).pow(2)).sum::<i64>();
                        if d <= (ROD_RANGE as i64).pow(2) && best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, q));
                        }
                    }
                });
            }
        }
        best.map(|(_, q)| q)
    }

    /// Whether a storm may strike a chunk: some player who isn't spectating stands within
    /// 128 blocks of its centre (`ChunkMap.anyPlayerCloseEnoughForSpawning`).
    pub(super) fn thunder_reaches(&self, cp: ChunkPos) -> bool {
        let (x, z) = (cp.x as f64 * 16.0 + 8.0, cp.z as f64 * 16.0 + 8.0);
        self.players.values().any(|p| p.gamemode != 3 && (p.snap.pos.x - x).powi(2) + (p.snap.pos.z - z).powi(2) < 128.0 * 128.0)
    }

    // ---------- channeling ----------

    /// Channeling's `post_attack` effect, for a trident that hurt `victim` (standing at `at`)
    /// while it thunders under open sky: a bolt on the victim, called by the trident's owner,
    /// and the trident's thunder.
    pub(super) fn channeling_attack(&mut self, trident: &crate::game::ItemStack, owner: Option<i32>, at: [f64; 3]) {
        if trident.enchantment("channeling") == 0 || !self.time.is_thundering() {
            return;
        }
        let bp = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
        if self.world.sky_light(bp[0], bp[1], bp[2]) < 15 {
            return;
        }
        self.channel_lightning(owner, at);
    }

    /// Channeling's `hit_block` effect: a trident hitting a lightning rod under open sky while
    /// it thunders calls a bolt down onto it.
    pub(super) fn channeling_hit_block(&mut self, trident: &crate::game::ItemStack, owner: Option<i32>, block: P, hit: [f64; 3]) {
        if trident.enchantment("channeling") == 0 || !self.time.is_thundering() {
            return;
        }
        // `clampLocationWithin`: just inside the block that was hit.
        let e = 1.0e-5_f32 as f64;
        let at: [f64; 3] = std::array::from_fn(|k| hit[k].clamp(block[k] as f64 + e, block[k] as f64 + 1.0 - e));
        let bp = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
        if !in_tag("lightning_rods", self.bs(bp)) || self.world.sky_light(bp[0], bp[1], bp[2]) < 15 {
            return;
        }
        self.channel_lightning(owner, at);
    }

    /// `summon_entity` lightning_bolt (the cause is the owner if a player) and `play_sound`
    /// item.trident.thunder at volume 5.
    fn channel_lightning(&mut self, owner: Option<i32>, at: [f64; 3]) {
        let bp = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
        if !(-20_000_000..20_000_000).contains(&bp[1]) || bp[0].abs() >= 30_000_000 || bp[2].abs() >= 30_000_000 {
            return;
        }
        let cause = owner.filter(|o| self.players.contains_key(o));
        self.strike_lightning(at, cause, false);
        self.sound_at(at, "item.trident.thunder", "item.trident.thunder", 5.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copper_goes_back_a_stage_and_all_the_way() {
        let r = registry();
        let st = |n: &str| r.block(n).unwrap().default;
        assert_eq!(copper_previous(st("oxidized_cut_copper")), Some(st("weathered_cut_copper")));
        assert_eq!(copper_previous(st("exposed_copper")), Some(st("copper_block")));
        assert_eq!(copper_previous(st("copper_block")), None);
        assert_eq!(copper_first(st("oxidized_lightning_rod")), st("lightning_rod"));
        assert!(is_weathering(st("weathered_lightning_rod")) && !is_weathering(st("waxed_copper_block")));
        // Properties carry over.
        let stairs = kind::set_str(st("oxidized_cut_copper_stairs"), "facing", "east");
        assert_eq!(kind::value(copper_first(stairs), "facing"), Some("east"));
    }

    #[test]
    fn the_strike_is_in_the_block_under_the_bolt() {
        assert_eq!(strike_pos([0.5, 65.0, 0.5]), [0, 64, 0]);
        assert_eq!(strike_pos([-0.5, 64.5, 2.0]), [-1, 64, 2]);
    }
}
