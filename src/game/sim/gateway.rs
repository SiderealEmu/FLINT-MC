//! End gateways: vanilla `EndGatewayBlock`, `TheEndGatewayBlockEntity` and the outer-island
//! end of `EndGatewayFeature`.
//!
//! A gateway's block entity keeps its age (the purple "spawning" beam shows for its first
//! 200 ticks), a 40-tick cooldown after anything goes through it (a beam flash, block event
//! 1, also every 2400 ticks of age on its own), and where it leads. The gateways the dragon
//! fight builds around the main island have no exit yet: the first trip searches 1024 blocks
//! out along the same direction for land (or makes an island), builds a gateway there
//! leading back, and remembers it.
//!
//! The state lives in `Sim.gateways` while its chunk ticks and goes back into the chunk's
//! block entity when the chunk stops ticking, at autosave, and when the exit or the
//! spawning beam changes (chunk packets carry the age, so players who see the gateway later
//! get the right beam).

use super::portal::{Exit, Rot};
use super::update::*;
use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::chunk::Chunk;
use crate::world::dim::Dim;
use std::sync::Arc;

/// `TheEndGatewayBlockEntity.SPAWN_TIME`.
const SPAWN_TIME: i64 = 200;
/// `COOLDOWN_TIME`.
const COOLDOWN_TIME: i32 = 40;
/// `ATTENTION_INTERVAL`: the beam flashes on its own this often.
const ATTENTION_INTERVAL: i64 = 2400;
/// `GATEWAY_HEIGHT_ABOVE_SURFACE`.
const HEIGHT_ABOVE_SURFACE: i32 = 10;

/// One gateway's block entity.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::game) struct Gateway {
    pub age: i64,
    pub cooldown: i32,
    pub exit: Option<P>,
    pub exact: bool,
}

/// Gateways whose block entity is in use, by dimension and position.
pub(in crate::game) type Gateways = HashMap<(Dim, P), Gateway>;

/// `Level.isInSpawnableBounds`.
pub(in crate::game) fn spawnable(p: P) -> bool {
    p[0].abs() < 30_000_000 && p[2].abs() < 30_000_000 && (-20_000_000..20_000_000).contains(&p[1])
}

impl Gateway {
    /// `loadAdditional`.
    pub fn load(c: &Compound) -> Gateway {
        let exit = match c.get("exit_portal") {
            Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]).filter(|&p| spawnable(p)),
            _ => None,
        };
        Gateway { age: c.long("Age").unwrap_or(0), cooldown: 0, exit, exact: c.flag("ExactTeleport") }
    }

    /// `saveAdditional`, over what the block entity already holds.
    pub fn save(&self, c: &mut Compound) {
        c.insert("Age", Tag::Long(self.age));
        match self.exit {
            Some(p) => c.insert("exit_portal", Tag::IntArray(p.to_vec())),
            None => {
                c.remove("exit_portal");
            }
        }
        if self.exact {
            c.insert("ExactTeleport", Tag::Byte(1));
        } else {
            c.remove("ExactTeleport");
        }
    }
}

/// Whole chunks read without a lock per block (the exit search looks at tens of thousands).
struct Snap<'a> {
    world: &'a crate::world::World,
    chunks: HashMap<ChunkPos, Arc<Chunk>>,
}

impl<'a> Snap<'a> {
    fn new(world: &'a crate::world::World) -> Self {
        Snap { world, chunks: HashMap::new() }
    }

    /// A chunk, loaded or generated if need be (vanilla `getChunk`, status FULL).
    fn chunk(&mut self, cp: ChunkPos) -> Arc<Chunk> {
        let w = self.world;
        self.chunks
            .entry(cp)
            .or_insert_with(|| {
                w.read_chunk(cp, |_| ());
                w.chunk_if_loaded(cp).unwrap_or_else(|| Arc::new(Chunk::empty_in(0, w.dim())))
            })
            .clone()
    }

    fn get(&mut self, p: P) -> u16 {
        self.chunk(ChunkPos::of_block(p[0], p[2])).at(p[0], p[1], p[2])
    }

    /// `getHighestFilledSectionIndex() == -1`.
    fn chunk_empty(&mut self, pos: [f64; 2]) -> bool {
        self.chunk(ChunkPos { x: (pos[0] / 16.0).floor() as i32, z: (pos[1] / 16.0).floor() as i32 }).highest_non_empty_section().is_none()
    }
}

fn is(state: u16, name: &str) -> bool {
    registry().block_of(state).name == name
}

/// `TheEndGatewayBlockEntity.findTallestBlock`: the highest full block in the square around
/// a position (its own column only when `allow_bedrock`), else the position itself.
fn tallest_block(s: &mut Snap, d: Dim, around: P, dist: i32, allow_bedrock: bool) -> P {
    let mut tallest: Option<P> = None;
    for xd in -dist..=dist {
        for zd in -dist..=dist {
            if xd == 0 && zd == 0 && !allow_bedrock {
                continue;
            }
            let floor = tallest.map_or(d.min_y(), |t| t[1]);
            let mut y = d.max_y() - 1;
            while y > floor {
                let p = [around[0] + xd, y, around[2] + zd];
                let state = s.get(p);
                if crate::data::behavior::full_block_shape(state) && (allow_bedrock || !is(state, "bedrock")) {
                    tallest = Some(p);
                    break;
                }
                y -= 1;
            }
        }
    }
    tallest.unwrap_or(around)
}

/// `findExitPortalXZPosTentative`: 1024 blocks out from the middle along the gateway's
/// direction, stepped back past land, then forward to the first chunk with blocks.
fn exit_xz_tentative(s: &mut Snap, entry: P) -> [f64; 2] {
    let len = ((entry[0] as f64).powi(2) + (entry[2] as f64).powi(2)).sqrt();
    // `Vec3.normalize`: zero when shorter than 1e-5 (a gateway at the very middle).
    let dir = if len < 1.0e-5 { [0.0, 0.0] } else { [entry[0] as f64 / len, entry[2] as f64 / len] };
    let mut pos = [dir[0] * 1024.0, dir[1] * 1024.0];
    let mut limit = 16;
    while !s.chunk_empty(pos) {
        if limit == 0 {
            break;
        }
        limit -= 1;
        pos = [pos[0] + dir[0] * -16.0, pos[1] + dir[1] * -16.0];
    }
    let mut limit = 16;
    while s.chunk_empty(pos) {
        if limit == 0 {
            break;
        }
        limit -= 1;
        pos = [pos[0] + dir[0] * 16.0, pos[1] + dir[1] * 16.0];
    }
    pos
}

/// `findValidSpawnInChunk`: whether a chunk has end stone with two blocks of room above it,
/// from y 30 up to the top of its highest section with blocks. Vanilla means to pick the
/// block nearest the world's middle, but keeps the position it walks the chunk with, so
/// what comes out is always where that walk ends: the chunk's far top corner.
fn valid_spawn_in_chunk(s: &mut Snap, cp: ChunkPos) -> Option<P> {
    let chunk = s.chunk(cp);
    let top = crate::world::min_y() + chunk.highest_non_empty_section()? as i32 * 16 + 15;
    let end_stone = registry().block_index(registry().block("end_stone")?.default);
    let room = |x: i32, y: i32, z: i32| y > top || !crate::data::behavior::full_block_shape(chunk.at(x, y, z));
    let found = (30..=top).any(|y| {
        (0..256).any(|i| {
            let (x, z) = (i & 15, i >> 4);
            registry().block_index(chunk.at(x, y, z)) == end_stone && room(x, y + 1, z) && room(x, y + 2, z)
        })
    });
    found.then_some([cp.x * 16 + 15, top, cp.z * 16 + 15])
}

/// Where a gateway without an exit leads: land that is there (true), or else the middle of an
/// island yet to be made.
fn land_for_gateway(s: &mut Snap, entry: P) -> (bool, P) {
    let xz = exit_xz_tentative(s, entry);
    let cp = ChunkPos { x: (xz[0] / 16.0).floor() as i32, z: (xz[1] / 16.0).floor() as i32 };
    match valid_spawn_in_chunk(s, cp) {
        Some(p) => (true, p),
        None => (false, [(xz[0] + 0.5).floor() as i32, 75, (xz[1] + 0.5).floor() as i32]),
    }
}

/// `BlockPos.asLong`.
fn pos_long(p: P) -> i64 {
    ((p[0] as i64 & 0x3FF_FFFF) << 38) | ((p[2] as i64 & 0x3FF_FFFF) << 12) | (p[1] as i64 & 0xFFF)
}

impl Sim {
    /// A gateway's block entity, from the chunk the first time it is needed.
    fn gateway_mut(&mut self, p: P) -> &mut Gateway {
        let key = (self.dim(), p);
        if !self.gateways.contains_key(&key) {
            let g = self.world.block_entity(p[0], p[1], p[2]).map(|c| Gateway::load(&c)).unwrap_or_default();
            self.gateways.insert(key, g);
        }
        self.gateways.get_mut(&key).expect("just inserted")
    }

    /// `TheEndGatewayBlockEntity.portalTick`, for each ticking gateway.
    pub(super) fn tick_gateway(&mut self, p: P) {
        let state = self.bs(p);
        if !is(state, "end_gateway") {
            return;
        }
        let g = self.gateway_mut(p);
        let (spawning, cooling) = (g.age < SPAWN_TIME, g.cooldown > 0);
        g.age = g.age.wrapping_add(1);
        if cooling {
            g.cooldown -= 1;
        } else if g.age % ATTENTION_INTERVAL == 0 {
            self.trigger_gateway(p, state, p);
        }
        if spawning && self.gateway_mut(p).age >= SPAWN_TIME {
            self.write_gateway(p);
        }
    }

    /// `triggerCooldown`: nothing goes through for 2 seconds. The block event, sent to `at`,
    /// makes the beam flash and starts the wait anew in the next tick.
    fn trigger_gateway(&mut self, p: P, state: u16, at: P) {
        self.gateway_mut(p).cooldown = COOLDOWN_TIME;
        self.block_event(at, kind::block(state), 1, 0);
    }

    /// `TheEndGatewayBlockEntity.triggerEvent`.
    pub(super) fn gateway_trigger_event(&mut self, p: P, a: i32) -> bool {
        if a != 1 {
            return false;
        }
        self.gateway_mut(p).cooldown = COOLDOWN_TIME;
        true
    }

    /// `EndGatewayBlock.entityInside`: a gateway that isn't cooling down lets the entity in
    /// and starts its cooldown. `body` is the space the entity takes up, `going` the way it
    /// moves.
    ///
    /// Vanilla hands the block event the position it walks the entity's blocks with, which
    /// has moved on to the last of them by the time the event runs: with an entity taller
    /// than the gateway the beam doesn't flash, and the wait is a tick shorter.
    pub(super) fn gateway_admits(&mut self, p: P, body: Aabb, going: [f64; 3]) -> bool {
        let state = self.bs(p);
        if !is(state, "end_gateway") || self.gateway_mut(p).cooldown > 0 {
            return false;
        }
        let last = |i: usize| (if going[i] >= 0.0 { body.max[i] - 1e-5 } else { body.min[i] + 1e-5 }).floor() as i32;
        self.trigger_gateway(p, state, [last(0), last(1), last(2)]);
        true
    }

    /// `EndGatewayBlock.getPortalDestination`: on top of the land beside the exit gateway
    /// (exactly at it for exact gateways), finding and building the far gateway first if
    /// this one has none yet (in the End only). Rotation and speed are kept; ender pearls
    /// come out still.
    pub(super) fn gateway_exit(&mut self, entry: P) -> Option<Exit> {
        if !is(self.bs(entry), "end_gateway") {
            return None;
        }
        let d = self.dim();
        if self.gateway_mut(entry).exit.is_none() && d == Dim::End {
            let surface = self.find_or_create_teleport_pos(entry);
            let exit = [surface[0], surface[1] + HEIGHT_ABOVE_SURFACE, surface[2]];
            self.spawn_gateway(exit, Some(entry), false);
            let g = self.gateway_mut(entry);
            g.exit = Some(exit);
            self.write_gateway(entry);
        }
        let g = self.gateway_mut(entry).clone();
        let exit = g.exit?;
        let at = if g.exact {
            exit
        } else {
            // `findExitPosition`.
            let world = self.world.clone();
            let t = tallest_block(&mut Snap::new(&world), d, [exit[0], exit[1] + 2, exit[2]], 5, false);
            [t[0], t[1] + 1, t[2]]
        };
        Some(Exit { dim: d, pos: [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5], rot: Rot::Add(0.0), sound: false, portal: None })
    }

    /// Whether all the chunks are there that `gateway_exit` looks at and builds on. Which ones
    /// that are shows as the search goes on.
    pub(super) fn gateway_ready(&mut self, entry: P) -> bool {
        if !is(self.bs(entry), "end_gateway") {
            return true;
        }
        let (d, world) = (self.dim(), self.world.clone());
        let g = self.gateway_mut(entry).clone();
        let mut s = Snap::new(&world);
        let mut around = |s: &mut Snap, p: P| {
            for cp in crate::world::ready::around(ChunkPos::of_block(p[0], p[2]), 1) {
                s.chunk(cp);
            }
        };
        let search = || match g.exit {
            Some(e) if !g.exact => {
                tallest_block(&mut s, d, [e[0], e[1] + 2, e[2]], 5, false);
            }
            None if d == Dim::End => {
                let (land, at) = land_for_gateway(&mut s, entry);
                around(&mut s, at);
                if land {
                    let top = tallest_block(&mut s, d, at, 16, true);
                    around(&mut s, top);
                }
            }
            _ => {}
        };
        crate::world::ready::without_waiting(search).is_some()
    }

    /// `findOrCreateValidTeleportPos`: land to put the far gateway above.
    fn find_or_create_teleport_pos(&mut self, entry: P) -> P {
        let world = self.world.clone();
        let d = self.dim();
        let (land, base) = land_for_gateway(&mut Snap::new(&world), entry);
        if !land {
            log::debug!("no land for the gateway: an island at {base:?}");
            self.place_feature_json(&serde_json::json!({ "type": "minecraft:end_island" }), base, crate::world::worldgen::rand::Random::legacy(pos_long(base)));
        }
        // The island may have changed the chunks: look again.
        tallest_block(&mut Snap::new(&world), d, base, 16, true)
    }

    /// `EndGatewayFeature` at a position, leading to `exit` if given.
    pub(super) fn spawn_gateway(&mut self, at: P, exit: Option<P>, exact: bool) {
        let mut json = serde_json::json!({ "type": "minecraft:end_gateway", "exact": exact });
        if let Some(e) = exit {
            json["exit"] = serde_json::json!(e);
        }
        self.place_feature_json(&json, at, crate::world::worldgen::rand::Random::legacy(fastrand::i64(..)));
        // The block entity the feature wrote is the one to use from now on.
        let d = self.dim();
        self.gateways.remove(&(d, at));
    }

    /// Run an inline configured feature on the live world (as `/place feature` does).
    pub(super) fn place_feature_json(&mut self, json: &serde_json::Value, at: P, mut random: crate::world::worldgen::rand::Random) -> bool {
        use crate::world::worldgen::feature;
        let f = match feature::configured(json) {
            Ok(f) => f,
            Err(e) => {
                log::warn!("feature {json}: {e}");
                return false;
            }
        };
        let (cx, cz) = (at[0] >> 4, at[2] >> 4);
        for dz in -1..=1 {
            for dx in -1..=1 {
                self.world.read_chunk(ChunkPos { x: cx + dx, z: cz + dz }, |_| ());
            }
        }
        let p = crate::world::worldgen::feature::level::P::new(at[0], at[1], at[2]);
        self.with_gen_region(cx, cz, |l| f.place(feature::Features::get(), l, &mut random, p)) == Some(true)
    }

    /// Put a gateway's state into its chunk's block entity.
    fn write_gateway(&mut self, p: P) {
        let Some(g) = self.gateways.get(&(self.dim(), p)).cloned() else { return };
        if !is(self.bs(p), "end_gateway") {
            let d = self.dim();
            self.gateways.remove(&(d, p));
            return;
        }
        let mut c = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        for k in ["id", "x", "y", "z"] {
            c.remove(k);
        }
        g.save(&mut c);
        self.world.set_block_entity(p[0], p[1], p[2], "end_gateway", c);
    }

    /// The gateway at `p` has read data (a command's, a template's).
    pub(super) fn gateway_read(&mut self, p: P) {
        if !is(self.bs(p), "end_gateway") || self.gateways.is_away() && self.knows().is_some_and(|s| s.no_gateways) {
            return;
        }
        let key = (self.dim(), p);
        if self.gateways.contains_key(&key)
            && let Some(c) = self.world.block_entity(p[0], p[1], p[2])
            && let Some(g) = self.gateways.get_mut(&key)
        {
            *g = Gateway { cooldown: g.cooldown, ..Gateway::load(&c) };
        }
    }

    /// Puts what a gateway holds by now into its saved data.
    pub(super) fn gateway_as_it_is(&self, p: P, c: &mut Compound) {
        if self.gateways.is_away() && self.knows().is_some_and(|s| s.no_gateways) {
            return;
        }
        if let Some(g) = self.gateways.get(&(self.dim(), p)) {
            g.save(c);
        }
    }

    /// A gateway's chunk stopped ticking (or the world is saving): write it back, and let
    /// it go if `forget`.
    pub(super) fn store_gateway(&mut self, p: P, forget: bool) {
        if self.gateways.is_away() && self.knows().is_some_and(|s| s.no_gateways) {
            return;
        }
        if !self.gateways.contains_key(&(self.dim(), p)) {
            return;
        }
        self.write_gateway(p);
        if forget {
            let d = self.dim();
            self.gateways.remove(&(d, p));
        }
    }

    /// Autosave: every gateway of the active level back into its chunk.
    pub(super) fn store_gateways(&mut self) {
        let d = self.dim();
        let mine: Vec<P> = self.gateways.keys().filter(|k| k.0 == d).map(|k| k.1).collect();
        for p in mine {
            self.write_gateway(p);
        }
    }
}
