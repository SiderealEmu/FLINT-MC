//! The End's dragon fight: vanilla `EnderDragonFight` and `DragonRespawnStage`.
//!
//! The fight keeps the boss bar for players within 192 blocks of the island's centre,
//! holds the arena (chunks within 9 of 0,0) loaded while anyone is on it, finds or makes
//! the dragon, counts the crystals on the pillars, and when the dragon dies lights the exit
//! portal, opens the next of the 20 gateways and (the first time) puts the egg on top.
//! Four crystals around the exit portal start the respawn: the pillars are rebuilt one by
//! one and a new dragon appears. Saved as vanilla's `ender_dragon_fight` saved data in the
//! End's folder.
//!
//! Dragons and crystals tell the fight what happens through `Action::Fight`
//! (`mob::dragon::FightEvent`), which `run_mob_actions` hands to `fight_event`.

use super::explosion::Interaction;
use super::update::*;
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::mob::dragon::{self, FightEvent, FightInfo};
use crate::game::mob::types_gen::id as mob_id;
use crate::game::mob::view::{HM_MOTION_BLOCKING, HM_MOTION_BLOCKING_NO_LEAVES};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::world::worldgen::feature::nether_end::{Spike, spikes_for_seed};
use std::path::Path;
use std::sync::Arc;
use uuid::Uuid;

/// `MAX_TICKS_BEFORE_DRAGON_RESPAWN`: a dragon not heard of for this long is looked for again.
const MAX_TICKS_UNSEEN: i32 = 1200;
/// `TIME_BETWEEN_CRYSTAL_SCANS`.
const CRYSTAL_SCAN_TICKS: i32 = 100;
/// `TIME_BETWEEN_PLAYER_SCANS`.
const PLAYER_SCAN_TICKS: i32 = 20;
/// `ARENA_TICKET_LEVEL`: the arena's chunks stay loaded this far from 0,0 (entities tick 2
/// chunks less far, as under vanilla's ticket).
pub(super) const ARENA_RADIUS: i32 = 9;
/// Chunks that may be loaded (and generated) in one tick while the arena loads.
const ARENA_LOADS_PER_TICK: usize = 8;
/// `DRAGON_SPAWN_Y`.
const DRAGON_Y: i32 = 128;

/// `DragonRespawnStage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Start,
    PreparingToSummonPillars,
    SummoningPillars,
    SummoningDragon,
    End,
}

impl Stage {
    const ALL: [Stage; 5] = [Stage::Start, Stage::PreparingToSummonPillars, Stage::SummoningPillars, Stage::SummoningDragon, Stage::End];
    fn name(self) -> &'static str {
        match self {
            Stage::Start => "start",
            Stage::PreparingToSummonPillars => "preparing_to_summon_pillars",
            Stage::SummoningPillars => "summoning_pillars",
            Stage::SummoningDragon => "summoning_dragon",
            Stage::End => "end",
        }
    }
    fn by_name(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|t| t.name() == s)
    }
}

/// The fight's state: what vanilla saves, then what it works out as it runs.
#[derive(Debug)]
pub(super) struct Fight {
    pub needs_scan: bool,
    pub killed: bool,
    pub previously_killed: bool,
    pub stage: Option<Stage>,
    pub respawn_time: i32,
    pub dragon: Option<Uuid>,
    pub exit: Option<P>,
    /// Gateways still to open, by index (the last one opens next).
    pub gateways: Vec<i32>,
    pub respawn_crystals: Vec<Uuid>,
    // ----- not saved -----
    bar: Uuid,
    /// Players who see the boss bar.
    pub bar_players: Vec<i32>,
    bar_visible: bool,
    bar_progress: f32,
    bar_name: Text,
    ticks_since_seen: i32,
    pub alive_crystals: i32,
    ticks_since_crystals: i32,
    ticks_since_player_scan: i32,
}

impl Fight {
    /// `EnderDragonFight.createDefault` followed by `init`.
    pub fn new(seed: i64) -> Fight {
        let mut f = Fight {
            needs_scan: true,
            killed: false,
            previously_killed: false,
            stage: None,
            respawn_time: 0,
            dragon: None,
            exit: None,
            gateways: Vec::new(),
            respawn_crystals: Vec::new(),
            bar: crate::game::ids::new_uuid(),
            bar_players: Vec::new(),
            bar_visible: true,
            bar_progress: 1.0,
            bar_name: Text::tr("entity.minecraft.ender_dragon", vec![]),
            ticks_since_seen: 0,
            alive_crystals: 0,
            ticks_since_crystals: 0,
            ticks_since_player_scan: 21,
        };
        f.init(seed);
        f
    }

    /// `init`: a world without gateways gets the 20 of them, shuffled by the seed.
    fn init(&mut self, seed: i64) {
        if self.gateways.is_empty() {
            let mut g: Vec<i32> = (0..20).collect();
            let mut r = crate::world::worldgen::rand::Random::legacy(seed);
            let mut i = g.len();
            while i > 1 {
                let j = r.next_int_bound(i as i32) as usize;
                g.swap(i - 1, j);
                i -= 1;
            }
            self.gateways = g;
        }
    }

    /// From the saved data's `data` compound (vanilla `EnderDragonFight.CODEC`).
    pub fn from_nbt(c: &Compound, seed: i64) -> Fight {
        let mut f = Fight::new(0);
        let flag = |k: &str, def: bool| c.bool(k).unwrap_or(def);
        f.needs_scan = flag("needs_state_scanning", true);
        f.killed = flag("dragon_killed", false);
        f.previously_killed = flag("previously_killed", false);
        f.stage = c.str("respawn_stage").and_then(Stage::by_name);
        f.respawn_time = c.int("respawn_time").unwrap_or(0) as i32;
        f.dragon = c.get("dragon_uuid").and_then(crate::game::mob::save::uuid_of);
        f.exit = c.ints("exit_portal_location");
        f.gateways = match c.get("gateways") {
            Some(Tag::IntArray(v)) => v.clone(),
            Some(Tag::List(_, l)) => l.iter().filter_map(|t| t.as_i64()).map(|v| v as i32).collect(),
            _ => Vec::new(),
        };
        f.respawn_crystals = c.list("respawn_crystals").map(|l| l.iter().filter_map(crate::game::mob::save::uuid_of).collect()).unwrap_or_default();
        f.init(seed);
        f
    }

    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("needs_state_scanning", Tag::Byte(self.needs_scan as i8));
        c.insert("dragon_killed", Tag::Byte(self.killed as i8));
        c.insert("previously_killed", Tag::Byte(self.previously_killed as i8));
        if let Some(s) = self.stage {
            c.insert("respawn_stage", Tag::String(s.name().into()));
        }
        c.insert("respawn_time", Tag::Int(self.respawn_time));
        if let Some(u) = self.dragon {
            c.insert("dragon_uuid", crate::game::mob::save::uuid_tag(u));
        }
        if let Some(e) = self.exit {
            c.insert("exit_portal_location", Tag::IntArray(e.to_vec()));
        }
        c.insert("gateways", Tag::List(3, self.gateways.iter().map(|&g| Tag::Int(g)).collect()));
        if !self.respawn_crystals.is_empty() {
            c.insert("respawn_crystals", Tag::List(11, self.respawn_crystals.iter().map(|u| crate::game::mob::save::uuid_tag(*u)).collect()));
        }
        c
    }

    fn bar_add(&self) -> BossOp {
        BossOp::Add { name: self.bar_name.clone(), progress: self.bar_progress, color: 0, style: 0, flags: 2 | 4 }
    }
}

fn is(state: u16, name: &str) -> bool {
    crate::data::blocks::registry().block_of(state).name == name
}

/// `exitPortalPattern`'s ring and base layers, row by row (`#`: bedrock). Every quarter turn
/// of the pattern is the same, so looking at it from above is enough.
const RING: [&str; 7] = ["  ###  ", " #   # ", "#     #", "#  #  #", "#     #", " #   # ", "  ###  "];
const BASE: [&str; 7] = ["       ", "  ###  ", " ##### ", " ##### ", " ##### ", "  ###  ", "       "];

/// `EndSpike.getTopBoundingBox`: the pillar's square, the world's whole height.
fn spike_box(s: &Spike) -> Aabb {
    Aabb { min: [(s.x - s.radius) as f64, -2048.0, (s.z - s.radius) as f64], max: [(s.x + s.radius) as f64, 2048.0, (s.z + s.radius) as f64] }
}

impl Sim {
    /// The fight file: `data/minecraft/ender_dragon_fight.dat` in the dimension's folder.
    fn fight_dir(&self) -> std::path::PathBuf {
        self.dim().folder(&self.world.dir)
    }

    fn load_fight(dir: &Path, seed: i64) -> Fight {
        match crate::world::read_gzip_nbt(&dir.join("data/minecraft/ender_dragon_fight.dat")) {
            Ok(root) => Fight::from_nbt(root.compound("data").unwrap_or(&root), seed),
            Err(_) => Fight::new(seed),
        }
    }

    /// Autosave and shutdown, for the active level.
    pub(super) fn save_fight(&mut self) {
        let Some(f) = &self.fight else { return };
        let data = f.to_nbt();
        if let Err(e) = crate::world::write_saved_data(&self.fight_dir(), "ender_dragon_fight", data) {
            log::warn!("could not save the dragon fight: {e}");
        }
    }

    /// What mobs in the active level know of its fight (only the End has one, unless data packs
    /// or plugins have more such dimensions).
    pub(super) fn fight_info(&self) -> Option<FightInfo> {
        self.fight.as_ref().map(|f| FightInfo { alive_crystals: f.alive_crystals, dragon: f.dragon, previously_killed: f.previously_killed })
    }

    /// Whether the arena is held loaded (the fight has players).
    pub(super) fn arena_active(&self) -> bool {
        self.fight.as_ref().is_some_and(|f| !f.bar_players.is_empty())
    }

    /// The dragon and body part an entity id names: Java clients number the eight parts
    /// after the dragon's own id (`EnderDragon.recreateFromPacket`), and Bedrock clients get
    /// the same ids for the parts' hit boxes.
    pub(super) fn dragon_part(&self, id: i32) -> Option<(i32, usize)> {
        for i in 1..=dragon::part::COUNT as i32 {
            if let Some(m) = self.mobs.list.get(&(id - i)) {
                if m.ty == mob_id::ENDER_DRAGON && !m.removed {
                    return Some((id - i, (i - 1) as usize));
                }
            }
        }
        None
    }

    /// `Entity.push` on a living entity (the dragon's wings): it speeds up. `sync`: a player
    /// is told even if no hurt goes with it, and so are those who see a mob (sim/player_motion.rs).
    pub(super) fn push_entity(&mut self, id: i32, vel: [f64; 3], sync: bool) {
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.vel = [m.vel[0] + vel[0], m.vel[1] + vel[1], m.vel[2] + vel[2]];
            m.tracker.force = true;
            m.tracker.sync_velocity |= sync;
        } else {
            self.push_player(id, vel, sync);
        }
    }

    /// `ServerLevel.globalLevelEvent`: every player online hears it, from its direction (32
    /// blocks away at most) in this level, or where they stand elsewhere. Without the
    /// `global_sound_events` rule it is an ordinary level event.
    pub(super) fn global_level_event(&mut self, java: i32, pos: P, data: i32, bedrock: &'static str) {
        let c = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        if !self.rules.bool("global_sound_events") {
            self.broadcast_near(c, 64.0, Event::GlobalLevelEvent { pos, java, data, bedrock, global: false });
            return;
        }
        self.reach(None);
        let here = self.dim();
        for p in self.players.all() {
            let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let s = if p.snap.dim == here {
                let d = [c[0] - at[0], c[1] - at[1], c[2] - at[2]];
                let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if l2 < 32.0 * 32.0 {
                    c
                } else {
                    let l = l2.sqrt();
                    [at[0] + d[0] / l * 32.0, at[1] + d[1] / l * 32.0, at[2] + d[2] / l * 32.0]
                }
            } else {
                at
            };
            p.send(Event::GlobalLevelEvent { pos: s.map(|v| v.floor() as i32), java, data, bedrock, global: true });
        }
    }

    /// Players leave the boss bar as soon as they leave the dimension or go offline (vanilla
    /// rescans every second, but the End stops ticking once nobody is in it).
    pub(super) fn fight_drop_absent(&mut self) {
        let here = (self.players.dim, &mut self.fight);
        let stored = Dim::every().zip(&mut self.levels).filter_map(|(d, l)| Some((d, &mut l.as_mut()?.fight)));
        let parts = Dim::every().zip(&mut self.areas).flat_map(|(d, a)| a.iter_mut().flat_map(|a| a.parts.iter_mut().flatten()).map(move |l| (d, &mut l.fight)));
        for (d, f) in std::iter::once(here).chain(stored).chain(parts) {
            let Some(f) = f.as_mut().filter(|f| !f.bar_players.is_empty()) else { continue };
            let (stay, gone): (Vec<i32>, Vec<i32>) = f.bar_players.iter().partition(|id| self.players.get(id).is_some_and(|p| p.snap.dim == d));
            f.bar_players = stay;
            if f.bar_visible && !gone.is_empty() {
                Sim::tell_wherever(&self.players, &None, &gone, Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: f.bar, op: BossOp::Remove })));
            }
        }
    }

    /// Bedrock clients: where each dragon's parts are this tick, and its flap and growl
    /// (vanilla clients work those out themselves: `isFlapping`, `growlTime`).
    pub(super) fn send_dragon_parts(&mut self) {
        let mut list = Vec::new();
        let dragons: Vec<i32> = self.mobs.list.of_kind(mob_id::ENDER_DRAGON).map(|m| m.id).collect();
        for id in dragons {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            let (id, silent) = (m.id, m.silent);
            let Some(d) = dragon::dragon_mut(m) else { continue };
            let tau = std::f32::consts::TAU;
            let flap = !silent && (d.flap[0] * tau).cos() <= -0.3 && (d.flap[1] * tau).cos() >= -0.3;
            let mut growl = false;
            if !silent && !d.phase.sitting() {
                d.growl_time -= 1;
                if d.growl_time < 0 {
                    growl = true;
                    d.growl_time = 200 + fastrand::i32(0..200);
                }
            }
            list.push(Event::DragonParts { id, parts: d.parts.map(|p| p.map(|v| v as f32)), flap, growl });
        }
        if list.is_empty() {
            return;
        }
        let list: Vec<Arc<Event>> = list.into_iter().map(Arc::new).collect();
        list.iter().for_each(|ev| self.players.overhear(ev));
        for p in self.players.values().filter(|p| matches!(p.snap.edition, Edition::Bedrock)) {
            for ev in &list {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    // ------------------------------------------------------------- boss bar

    fn fight_bar_send(&self, whom: &[i32], op: BossOp) {
        let Some(f) = &self.fight else { return };
        Sim::tell_wherever(&self.players, &self.apart, whom, Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: f.bar, op })));
    }

    fn fight_bar_broadcast(&self, op: BossOp) {
        let Some(f) = &self.fight else { return };
        if f.bar_visible {
            self.fight_bar_send(&f.bar_players, op);
        }
    }

    fn fight_bar_add_player(&mut self, id: i32) {
        let Some(f) = self.fight.as_mut() else { return };
        if f.bar_players.contains(&id) {
            return;
        }
        f.bar_players.push(id);
        if f.bar_visible {
            let op = f.bar_add();
            self.fight_bar_send(&[id], op);
        }
    }

    fn fight_bar_remove_player(&mut self, id: i32) {
        let Some(f) = self.fight.as_mut() else { return };
        let Some(i) = f.bar_players.iter().position(|&p| p == id) else { return };
        f.bar_players.remove(i);
        if f.bar_visible {
            self.fight_bar_send(&[id], BossOp::Remove);
        }
    }

    /// `ServerBossEvent.setVisible`.
    fn fight_bar_set_visible(&mut self, v: bool) {
        let Some(f) = self.fight.as_mut() else { return };
        if f.bar_visible == v {
            return;
        }
        let op = if v { f.bar_add() } else { BossOp::Remove };
        f.bar_visible = true;
        self.fight_bar_broadcast(op);
        self.fight.as_mut().unwrap().bar_visible = v;
    }

    fn fight_bar_set_progress(&mut self, v: f32) {
        let Some(f) = self.fight.as_mut() else { return };
        if f.bar_progress != v {
            f.bar_progress = v;
            self.fight_bar_broadcast(BossOp::Progress(v));
        }
    }

    fn fight_bar_set_name(&mut self, name: Text) {
        let Some(f) = self.fight.as_mut() else { return };
        if f.bar_name != name {
            f.bar_name = name.clone();
            self.fight_bar_broadcast(BossOp::Name(name));
        }
    }

    /// `updatePlayers`: living players within 192 blocks of the dragon's spawn point.
    fn fight_update_players(&mut self) {
        let valid: Vec<i32> = self
            .players
            .values()
            .filter(|p| {
                p.alive() && {
                    let (dx, dy, dz) = (p.snap.pos.x, p.snap.pos.y - DRAGON_Y as f64, p.snap.pos.z);
                    dx * dx + dy * dy + dz * dz < 192.0 * 192.0
                }
            })
            .map(|p| p.snap.id)
            .collect();
        for &id in &valid {
            self.fight_bar_add_player(id);
        }
        let gone: Vec<i32> = self.fight.as_ref().map_or_else(Vec::new, |f| f.bar_players.iter().copied().filter(|id| !valid.contains(id)).collect());
        for id in gone {
            self.fight_bar_remove_player(id);
        }
    }

    // ------------------------------------------------------------- tick

    /// `EnderDragonFight.tick`, for the active level.
    pub(super) fn fight_tick(&mut self) {
        // (While the level is in areas, one of them has it.)
        if !self.dim().has_dragon_fight() || !self.world.is_ours(ChunkPos { x: 0, z: 0 }) {
            return;
        }
        if self.fight.is_none() {
            let f = Sim::load_fight(&self.fight_dir(), self.world.seed());
            self.fight = Some(Box::new(f));
        }
        let killed = self.fight.as_ref().unwrap().killed;
        self.fight_bar_set_visible(!killed);
        let f = self.fight.as_mut().unwrap();
        f.ticks_since_player_scan += 1;
        if f.ticks_since_player_scan >= PLAYER_SCAN_TICKS {
            f.ticks_since_player_scan = 0;
            self.fight_update_players();
        }
        if self.fight.as_ref().unwrap().bar_players.is_empty() {
            return;
        }
        self.load_arena();
        if !self.arena_loaded() {
            return;
        }
        if self.fight.as_ref().unwrap().needs_scan {
            self.scan_state();
            self.fight.as_mut().unwrap().needs_scan = false;
        }
        if let Some(stage) = self.fight.as_ref().unwrap().stage {
            let crystals = self.respawn_crystal_ids();
            if crystals.is_empty() {
                self.abort_respawn();
                return;
            }
            let f = self.fight.as_mut().unwrap();
            let t = f.respawn_time;
            f.respawn_time += 1;
            self.respawn_stage_tick(stage, &crystals, t);
        }
        let f = self.fight.as_mut().unwrap();
        if !f.killed {
            f.ticks_since_seen += 1;
            if f.dragon.is_none() || f.ticks_since_seen >= MAX_TICKS_UNSEEN {
                f.ticks_since_seen = 0;
                self.find_or_create_dragon();
            }
            let f = self.fight.as_mut().unwrap();
            f.ticks_since_crystals += 1;
            if f.ticks_since_crystals >= CRYSTAL_SCAN_TICKS {
                self.update_crystal_count();
            }
        }
    }

    /// The dragon ticket: the arena's chunks load (a few a tick) and stay loaded.
    fn load_arena(&mut self) {
        let mut budget = ARENA_LOADS_PER_TICK;
        for r in 0..=ARENA_RADIUS {
            for z in -r..=r {
                for x in -r..=r {
                    if x.abs() != r && z.abs() != r {
                        continue;
                    }
                    let p = ChunkPos { x, z };
                    if !self.world.is_loaded(p) {
                        if budget == 0 {
                            return;
                        }
                        budget -= 1;
                        self.world.load_if_ready(p);
                    }
                }
            }
        }
        if self.tick % 20 == 0 {
            self.world.keep_loaded(ChunkPos { x: 0, z: 0 }, ARENA_RADIUS);
        }
    }

    /// `isArenaLoaded`: Flint waits for every chunk within 8 (vanilla looks at one row of
    /// them and generates the rest on the spot when it scans), and for the entities of the
    /// chunks around the centre.
    pub(super) fn arena_loaded(&self) -> bool {
        for z in -8..=8 {
            for x in -8..=8 {
                if !self.world.is_loaded(ChunkPos { x, z }) {
                    return false;
                }
            }
        }
        (-1..=1).all(|z| (-1..=1).all(|x| self.entities_loaded((x, z))))
    }

    /// The fight's alive dragons (`ServerLevel.getDragons`).
    fn dragons(&self) -> Vec<(i32, Uuid)> {
        self.mobs.list.of_kind(mob_id::ENDER_DRAGON).filter(|m| m.alive()).map(|m| (m.id, m.uuid)).collect()
    }

    fn mob_by_uuid(&self, u: Uuid) -> Option<i32> {
        self.mobs.list.by_uuid(u)
    }

    /// `scanState`: a world from before the fight was saved (or a new one) works out where
    /// it stands from the blocks and dragons there.
    fn scan_state(&mut self) {
        log::info!("Scanning for legacy world dragon fight...");
        let active = self.has_active_exit_portal();
        if active {
            log::info!("Found that the dragon has been killed in this world already.");
            self.fight.as_mut().unwrap().previously_killed = true;
        } else {
            log::info!("Found that the dragon has not yet been killed in this world.");
            self.fight.as_mut().unwrap().previously_killed = false;
            if self.find_podium().is_none() {
                self.spawn_podium(false);
            }
        }
        let dragons = self.dragons();
        let f = self.fight.as_mut().unwrap();
        match dragons.first() {
            None => f.killed = true,
            Some(&(id, uuid)) => {
                f.dragon = Some(uuid);
                f.killed = false;
                if !active {
                    log::info!("But we didn't have a portal, let's remove it.");
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        m.removed = true;
                    }
                    self.fight.as_mut().unwrap().dragon = None;
                }
            }
        }
        let f = self.fight.as_mut().unwrap();
        if !f.previously_killed && f.killed {
            f.killed = false;
        }
    }

    fn find_or_create_dragon(&mut self) {
        match self.dragons().first() {
            None => {
                log::debug!("Haven't seen the dragon, respawning it");
                self.create_new_dragon();
            }
            Some(&(_, uuid)) => {
                log::debug!("Haven't seen our dragon, but found another one to use.");
                self.fight.as_mut().unwrap().dragon = Some(uuid);
            }
        }
    }

    /// `createNewDragon`: at 0 128 0, circling, facing anywhere.
    fn create_new_dragon(&mut self) -> i32 {
        self.world.read_chunk(ChunkPos { x: 0, z: 0 }, |_| ());
        let yaw = fastrand::f32() * 360.0;
        let m = dragon::new_for_fight(0, [0.0, DRAGON_Y as f64, 0.0], yaw);
        self.fight.as_mut().unwrap().dragon = Some(m.uuid);
        self.add_mob(m)
    }

    /// Block entity positions of end portals (and gateways, whose block entity is a kind of
    /// end portal one in vanilla) in a chunk.
    fn portal_block_entities(&self, c: ChunkPos) -> Vec<P> {
        self.world.read_chunk(c, |ch| {
            ch.block_entities
                .values()
                .filter(|be| matches!(be.str("id"), Some("minecraft:end_portal" | "minecraft:end_gateway")))
                .filter_map(|be| Some([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32]))
                .collect()
        })
    }

    /// `hasActiveExitPortal`: any end portal (or gateway) block entity within 8 chunks.
    fn has_active_exit_portal(&self) -> bool {
        (-8..=8).any(|x| (-8..=8).any(|z| !self.portal_block_entities(ChunkPos { x, z }).is_empty()))
    }

    /// Whether the exit portal's bedrock frame stands with its ring centred on `c`.
    fn exit_pattern_at(&self, c: P) -> bool {
        let bedrock = |x: i32, y: i32, z: i32| is(self.bs([x, y, z]), "bedrock");
        if !(0..=3).all(|dy| bedrock(c[0], c[1] + dy, c[2])) {
            return false;
        }
        for (layer, dy) in [(&RING, 0), (&BASE, -1)] {
            for (row, line) in layer.iter().enumerate() {
                for (col, ch) in line.bytes().enumerate() {
                    if ch == b'#' && !bedrock(c[0] + col as i32 - 3, c[1] + dy, c[2] + row as i32 - 3) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// `BlockPattern.find` from `o` for the exit portal: the frames whose corner lies
    /// within 6 blocks above and beyond `o` in some orientation. Returns the ring's centre
    /// (`match.getBlock(3, 3, 3)`).
    fn exit_pattern_near(&self, o: P) -> Option<P> {
        for y in (o[1] - 3..=o[1] + 3).rev() {
            for z in o[2] - 3..=o[2] + 9 {
                for x in o[0] - 3..=o[0] + 9 {
                    if self.exit_pattern_at([x, y, z]) {
                        return Some([x, y, z]);
                    }
                }
            }
        }
        None
    }

    /// `findExitPortal`: from any end portal block entity nearby, else down the podium's
    /// column. Remembers the location the first time.
    fn find_podium(&mut self) -> Option<P> {
        let mut found = None;
        'chunks: for x in -8..=8 {
            for z in -8..=8 {
                for o in self.portal_block_entities(ChunkPos { x, z }) {
                    if let Some(c) = self.exit_pattern_near(o) {
                        found = Some(c);
                        break 'chunks;
                    }
                }
            }
        }
        if found.is_none() {
            let top = self.hm(HM_MOTION_BLOCKING, 0, 0);
            let min = self.dim().min_y();
            'column: for y in (min - 3..=top + 3).rev() {
                for z in -3..=9 {
                    for x in -3..=9 {
                        if self.exit_pattern_at([x, y, z]) {
                            found = Some([x, y, z]);
                            break 'column;
                        }
                    }
                }
            }
        }
        if let Some(c) = found {
            let f = self.fight.as_mut().unwrap();
            if f.exit.is_none() {
                f.exit = Some(c);
            }
        }
        found
    }

    /// The first free block above a column's top block of a heightmap.
    fn hm(&self, hm: usize, x: i32, z: i32) -> i32 {
        let top = self.world.read_chunk(ChunkPos::of_block(x, z), |c| c.top(hm, x, z));
        top.max(self.dim().min_y())
    }

    /// `spawnExitPortal`: the podium (lit or not) where the exit portal is, finding that
    /// spot the first time from the top of the centre column.
    fn spawn_podium(&mut self, active: bool) {
        let exit = match self.fight.as_ref().unwrap().exit {
            Some(e) => e,
            None => {
                let mut p = [0, self.hm(HM_MOTION_BLOCKING_NO_LEAVES, 0, 0) - 1, 0];
                while is(self.bs(p), "bedrock") && p[1] > 63 {
                    p[1] -= 1;
                }
                p[1] = p[1].max(self.dim().min_y() + 1);
                self.fight.as_mut().unwrap().exit = Some(p);
                p
            }
        };
        let json = serde_json::json!({ "type": "minecraft:end_podium", "active": active });
        self.place_feature_json(&json, exit, crate::world::worldgen::rand::Random::legacy(fastrand::i64(..)));
    }

    /// `spawnNewGateway`: the next of the 20 gateways, 96 blocks out at y 75.
    fn spawn_new_gateway(&mut self) {
        let Some(i) = self.fight.as_mut().unwrap().gateways.pop() else { return };
        let a = 2.0 * (-std::f64::consts::PI + std::f64::consts::PI / 20.0 * i as f64);
        let p = [(96.0 * a.cos()).floor() as i32, 75, (96.0 * a.sin()).floor() as i32];
        let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(c, 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 3000, bedrock: 2025, data: 0 });
        self.broadcast_near(c, 64.0, Event::LevelSound { pos: c, name: "explode", extra: -1, state: 0, entity: "" });
        self.spawn_gateway(p, None, false);
    }

    /// `setDragonKilled`.
    fn set_dragon_killed(&mut self, uuid: Uuid) {
        if self.fight.as_ref().unwrap().dragon != Some(uuid) {
            return;
        }
        self.fight_bar_set_progress(0.0);
        self.fight_bar_set_visible(false);
        self.spawn_podium(true);
        self.spawn_new_gateway();
        if !self.fight.as_ref().unwrap().previously_killed {
            let p = [0, self.hm(HM_MOTION_BLOCKING, 0, 0), 0];
            self.set_and_update(p, crate::world::worldgen::feature::level::default_state("dragon_egg"));
        }
        let f = self.fight.as_mut().unwrap();
        f.previously_killed = true;
        f.killed = true;
    }

    /// `updateCrystalCount`: crystals on (or above) the pillars.
    fn update_crystal_count(&mut self) {
        let n = self.crystals_on_pillars();
        let f = self.fight.as_mut().unwrap();
        f.ticks_since_crystals = 0;
        f.alive_crystals = n;
        log::debug!("Found {n} end crystals still alive");
    }

    pub(super) fn crystals_on_pillars(&self) -> i32 {
        let spikes = spikes_for_seed(self.world.seed());
        let boxes: Vec<Aabb> = spikes.iter().map(spike_box).collect();
        let mut n = 0;
        for m in self.mobs.list.of_kind(mob_id::END_CRYSTAL) {
            let b = m.bb();
            n += boxes.iter().filter(|s| s.intersects(&b)).count() as i32;
        }
        n
    }

    // ------------------------------------------------------------- respawning

    /// `tryRespawn` (after an end crystal is placed): a crystal on each side of
    /// the exit portal starts it.
    pub(super) fn try_respawn(&mut self) {
        if self.fight.is_none() {
            return;
        }
        let f = self.fight.as_ref().unwrap();
        if !f.killed || f.stage.is_some() {
            return;
        }
        let exit = match f.exit {
            Some(e) => e,
            None => {
                log::debug!("Tried to respawn, but need to find the portal first.");
                if self.find_podium().is_none() {
                    log::debug!("Couldn't find a portal, so we made one.");
                    self.spawn_podium(true);
                }
                let Some(e) = self.fight.as_ref().unwrap().exit else { return };
                e
            }
        };
        let center = [exit[0], exit[1] + 1, exit[2]];
        let mut crystals = Vec::new();
        for (dx, dz) in [(0, -3), (3, 0), (0, 3), (-3, 0)] {
            let p = [center[0] + dx, center[1], center[2] + dz];
            let area = Aabb { min: [p[0] as f64, p[1] as f64, p[2] as f64], max: [p[0] as f64 + 1.0, p[1] as f64 + 1.0, p[2] as f64 + 1.0] };
            let found: Vec<Uuid> =
                self.mobs.list.near(&area).into_iter().filter(|m| m.ty == mob_id::END_CRYSTAL).map(|m| m.uuid).collect();
            if found.is_empty() {
                return;
            }
            crystals.extend(found);
        }
        log::debug!("Found all crystals, respawning dragon.");
        self.respawn_dragon(crystals);
    }

    /// Four crystals around the exit, as players place them, and what comes of them. None when they
    /// found no place there.
    pub(super) fn call_dragon_back(&mut self) -> Option<()> {
        if self.fight.as_ref()?.exit.is_none() && self.find_podium().is_none() {
            self.spawn_podium(true);
        }
        let exit = self.fight.as_ref()?.exit?;
        for (dx, dz) in [(0, -3), (3, 0), (0, 3), (-3, 0)] {
            let p = [exit[0] + dx, exit[1] + 1, exit[2] + dz].map(f64::from);
            let area = Aabb { min: p, max: p.map(|v| v + 1.0) };
            if !self.mobs.list.near(&area).into_iter().any(|m| m.ty == mob_id::END_CRYSTAL) {
                self.add_mob(crate::game::mob::crystal::placed([p[0] + 0.5, p[1], p[2] + 0.5]));
            }
        }
        self.try_respawn();
        self.fight.as_ref()?.stage.map(|_| ())
    }

    /// `respawnDragon`: the exit portal turns back into end stone and the summoning starts.
    fn respawn_dragon(&mut self, crystals: Vec<Uuid>) {
        let f = self.fight.as_ref().unwrap();
        if !f.killed || f.stage.is_some() {
            return;
        }
        let stone = crate::world::worldgen::feature::level::default_state("end_stone");
        // Every frame found, until none is left (vanilla loops on findExitPortal).
        for _ in 0..8 {
            let Some(c) = self.find_podium() else { break };
            for dy in -1..=3 {
                for dz in -3..=3 {
                    for dx in -3..=3 {
                        let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                        let s = self.bs(p);
                        if is(s, "bedrock") || is(s, "end_portal") {
                            self.set_and_update(p, stone);
                        }
                    }
                }
            }
        }
        let f = self.fight.as_mut().unwrap();
        f.stage = Some(Stage::Start);
        f.respawn_time = 0;
        self.spawn_podium(false);
        self.fight.as_mut().unwrap().respawn_crystals = crystals;
    }

    /// The respawn crystals still in the world.
    fn respawn_crystal_ids(&self) -> Vec<i32> {
        let f = self.fight.as_ref().unwrap();
        f.respawn_crystals.iter().filter_map(|u| self.mob_by_uuid(*u)).collect()
    }

    fn set_beams(&mut self, crystals: &[i32], to: Option<P>) {
        for id in crystals {
            if let Some(m) = self.mobs.list.get_mut(id) {
                crate::game::mob::crystal::set_beam_target(m, to);
            }
        }
    }

    /// `setRespawnStage`.
    fn set_respawn_stage(&mut self, stage: Stage) {
        let f = self.fight.as_mut().unwrap();
        f.respawn_time = 0;
        if stage == Stage::End {
            f.stage = None;
            f.killed = false;
            let dragon = self.create_new_dragon();
            // Everyone on the fight's boss bar summoned it (advancements).
            let mut players = self.fight.as_ref().map_or_else(Vec::new, |f| f.bar_players.iter().copied().collect::<Vec<_>>());
            players.sort_unstable();
            for p in players {
                self.adv_entity(p, super::commands::triggers::kind::SUMMONED_ENTITY, dragon);
            }
        } else {
            f.stage = Some(stage);
        }
    }

    /// `DragonRespawnStage.tick`.
    fn respawn_stage_tick(&mut self, stage: Stage, crystals: &[i32], t: i32) {
        const SUMMON_AT: P = [0, DRAGON_Y, 0];
        let roar = |s: &Sim| {
            let at = [0.5, DRAGON_Y as f64 + 0.5, 0.5];
            s.broadcast_near(at, 64.0, Event::GlobalLevelEvent { pos: SUMMON_AT, java: 3001, data: 0, bedrock: "", global: false });
            s.broadcast_near(at, 64.0, Event::LevelSound { pos: SUMMON_AT.map(f64::from), name: "mad", extra: -1, state: 0, entity: "minecraft:ender_dragon" });
        };
        match stage {
            Stage::Start => {
                self.set_beams(crystals, Some(SUMMON_AT));
                self.set_respawn_stage(Stage::PreparingToSummonPillars);
            }
            Stage::PreparingToSummonPillars => {
                if t < 100 {
                    if t == 0 || t == 50 || t == 51 || t == 52 || t >= 95 {
                        roar(self);
                    }
                } else {
                    self.set_respawn_stage(Stage::SummoningPillars);
                }
            }
            Stage::SummoningPillars => {
                let start = t % 40 == 0;
                let end = t % 40 == 39;
                if start || end {
                    let spikes = spikes_for_seed(self.world.seed());
                    let i = (t / 40) as usize;
                    if let Some(s) = spikes.get(i) {
                        if start {
                            self.set_beams(crystals, Some([s.x, s.height + 1, s.z]));
                        } else {
                            for y in s.height - 10..=s.height + 10 {
                                for z in s.z - 10..=s.z + 10 {
                                    for x in s.x - 10..=s.x + 10 {
                                        if !self.dim().contains_y(y) || is(self.bs([x, y, z]), "air") {
                                            continue;
                                        }
                                        self.remove_block([x, y, z], false);
                                    }
                                }
                            }
                            self.explode([s.x as f64 + 0.5, s.height as f64, s.z as f64 + 0.5], 5.0, false, Interaction::Block, None, None);
                            let json = serde_json::json!({
                                "type": "minecraft:end_spike",
                                "crystal_invulnerable": true,
                                "crystal_beam_target": [0, DRAGON_Y, 0],
                                "spikes": [{ "centerX": s.x, "centerZ": s.z, "radius": s.radius, "height": s.height, "guarded": s.guarded }],
                            });
                            self.place_feature_json(&json, [s.x, 45, s.z], crate::world::worldgen::rand::Random::legacy(fastrand::i64(..)));
                        }
                    } else if start {
                        self.set_respawn_stage(Stage::SummoningDragon);
                    }
                }
            }
            Stage::SummoningDragon => {
                if t >= 100 {
                    self.set_respawn_stage(Stage::End);
                    self.reset_spike_crystals();
                    for &id in crystals {
                        let Some(m) = self.mobs.list.get_mut(&id) else { continue };
                        crate::game::mob::crystal::set_beam_target(m, None);
                        let pos = m.pos;
                        self.explode(pos, 6.0, false, Interaction::None, Some(id), None);
                        if let Some(m) = self.mobs.list.get_mut(&id) {
                            m.removed = true;
                        }
                    }
                } else if t >= 80 {
                    roar(self);
                } else if t == 0 {
                    self.set_beams(crystals, Some(SUMMON_AT));
                } else if t < 5 {
                    roar(self);
                }
            }
            Stage::End => {}
        }
    }

    /// `resetSpikeCrystals`: the pillars' crystals can be broken and stop beaming.
    fn reset_spike_crystals(&mut self) {
        let boxes: Vec<Aabb> = spikes_for_seed(self.world.seed()).iter().map(spike_box).collect();
        for m in self.mobs.list.still_mut() {
            if m.ty == mob_id::END_CRYSTAL && !m.removed {
                let b = m.bb();
                if boxes.iter().any(|s| s.intersects(&b)) {
                    m.invulnerable = false;
                    crate::game::mob::crystal::set_beam_target(m, None);
                }
            }
        }
    }

    /// `abortRespawnSequence`.
    fn abort_respawn(&mut self) {
        log::debug!("Aborting respawn sequence");
        let f = self.fight.as_mut().unwrap();
        f.stage = None;
        f.respawn_time = 0;
        self.reset_spike_crystals();
        self.spawn_podium(true);
    }

    // ------------------------------------------------------------- events

    /// What a dragon or crystal told the fight.
    pub(super) fn fight_event(&mut self, ev: FightEvent) {
        if self.fight.is_none() {
            return;
        }
        match ev {
            FightEvent::Seen { uuid, progress, name } => {
                if self.fight.as_ref().unwrap().dragon != Some(uuid) {
                    return;
                }
                self.fight_bar_set_progress(progress);
                self.fight.as_mut().unwrap().ticks_since_seen = 0;
                if let Some(n) = name {
                    self.fight_bar_set_name(Text((*n).clone()));
                }
            }
            FightEvent::Killed { uuid } => self.set_dragon_killed(uuid),
            FightEvent::DeathRoar { pos } => {
                self.global_level_event(1028, pos, 0, "");
                let at = pos.map(|v| v as f64 + 0.5);
                self.broadcast_near(at, 256.0, Event::LevelSound { pos: at, name: "death", extra: -1, state: 0, entity: "minecraft:ender_dragon" });
            }
            FightEvent::CrystalDestroyed { crystal, uuid, pos, attacker } => {
                let f = self.fight.as_ref().unwrap();
                if f.stage.is_some() && f.respawn_crystals.contains(&uuid) {
                    self.abort_respawn();
                    return;
                }
                self.update_crystal_count();
                let Some(d) = self.fight.as_ref().unwrap().dragon.and_then(|u| self.mob_by_uuid(u)) else { return };
                if self.mobs.list.get(&d).is_none_or(|m| m.ty != mob_id::ENDER_DRAGON) {
                    return;
                }
                let by_player = attacker.filter(|a| self.players.get(a).is_some());
                self.with_mob(d, |m, cx| {
                    let player = by_player.or_else(|| dragon::crystal_blame(cx, pos));
                    dragon::on_crystal_destroyed(m, cx, crystal, pos, player);
                });
            }
        }
    }

    // ------------------------------------------------------------- items

    /// `EndCrystalItem.useOn`: a crystal on top of obsidian or bedrock with nothing in the
    /// way; in the End it may start the respawn.
    pub(super) fn use_end_crystal(&mut self, id: i32, slot: usize, clicked: P, state: u16) -> bool {
        if !is(state, "obsidian") && !is(state, "bedrock") {
            return false;
        }
        let above = [clicked[0], clicked[1] + 1, clicked[2]];
        if !crate::data::behavior::air(self.bs(above)) {
            return false;
        }
        let (x, y, z) = (above[0] as f64, above[1] as f64, above[2] as f64);
        let area = Aabb { min: [x, y, z], max: [x + 1.0, y + 2.0, z + 1.0] };
        let player_in = self.players.values().any(|p| p.gamemode != 3 && p.bb().intersects(&area));
        if player_in || !self.entities_in_box(&area).is_empty() {
            return false;
        }
        self.add_mob(crate::game::mob::crystal::placed([x + 0.5, y, z + 0.5]));
        self.used_stat(id, slot);
        self.try_respawn();
        if let Some(p) = self.players.get_mut(&id) {
            if p.gamemode != 1 {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
        }
        self.swing(id);
        true
    }

    /// `BottleItem.use` near a cloud of the dragon's breath: the cloud shrinks and the
    /// bottle fills.
    pub(super) fn bottle_dragon_breath(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let area = p.bb().inflate(2.0, 2.0, 2.0);
        let dragons: Vec<Uuid> = self.mobs.list.of_kind(mob_id::ENDER_DRAGON).map(|m| m.uuid).collect();
        let cloud = self.mobs.list.near(&area).into_iter().find(|m| {
            m.ty == mob_id::AREA_EFFECT_CLOUD
                && crate::game::mob::cloud::cloud(m).and_then(|c| c.owner).is_some_and(|o| dragons.contains(&o))
        });
        let Some(cloud) = cloud.map(|m| m.id) else { return false };
        if let Some(m) = self.mobs.list.get_mut(&cloud) {
            let r = crate::game::mob::cloud::radius(m) - 0.5;
            crate::game::mob::cloud::set_radius(m, r);
        }
        self.broadcast_near(at, 16.0, Event::Sound { java: "item.bottle.fill_dragonbreath", bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "bottle.dragonbreath", extra: -1, state: 0, entity: "" });
        let Some(p) = self.players.get(&id) else { return true };
        let slot = if hand == 0 { p.inv.selected } else { crate::game::inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let Some(breath) = crate::data::items::item_id("dragon_breath") else { return true };
        let result = self.filled_result(id, slot, stack, ItemStack::new(breath, 1));
        if let Some(p) = self.players.get_mut(&id) {
            p.inv.set(slot, result);
        }
        self.swing(id);
        true
    }
}
