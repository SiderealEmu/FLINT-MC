//! What an operator's client may ask to be told of the server's insides (vanilla's "debug
//! subscriptions"): how long ticks take (the chart that F3+2 shows), and for clients started with
//! those debug renderers
//! - of mobs their goals, what is in their brains, the ways they found with all they looked at on
//!   the search, where bees and breezes are off to, and how far wardens and allays hear;
//! - of blocks the bees in hives, the points of interest and who has claimed them, the sections of
//!   villages, how far sculk hears, what things go through, and which way redstone experiments
//!   send updates over wires;
//! - of chunks their raids and structures;
//! - game events that somebody listens to, and every update of a block.
//!
//! Values are told once and then when they change, as far as the client is sent chunks; vanilla
//! forgets to do so for village sections (when a claim makes one) and for what listened before
//! somebody asked. Costs nothing while nobody asks.

use super::commands::waypoint::in_view;
use super::*;
use crate::game::mob::brain::{Mem, simple_name};
use crate::game::mob::kinds::villager;
use crate::game::mob::path::Node;
use crate::game::mob::way::Passed;
use crate::game::mob::{Mob, MobType};
use crate::game::vibration::User;
use crate::java::packets::JavaPut;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use std::collections::BTreeMap;

/// Ids of the `debug_subscription` registry.
const TICK_TIME: u8 = 0;
const BEES: u8 = 1;
const BRAINS: u8 = 2;
const BREEZES: u8 = 3;
const GOALS: u8 = 4;
const PATHS: u8 = 5;
const PASSES: u8 = 6;
const HIVES: u8 = 7;
const POIS: u8 = 8;
pub(super) const WIRES: u8 = 9;
const VILLAGES: u8 = 10;
const RAIDS: u8 = 11;
const STRUCTURES: u8 = 12;
const LISTENERS: u8 = 13;
pub(super) const UPDATES: u8 = 14;
pub(super) const GAME_EVENTS: u8 = 15;

type P = [i32; 3];
/// What a client knows of one kind, as it reads it.
type Known = BTreeMap<DebugOf, Arc<[u8]>>;

#[derive(Default)]
pub(super) struct DebugViews {
    /// What each player's client asked for, a bit for each id.
    asked: BTreeMap<i32, u16>,
    /// What any of them who may asks for (looked up once a tick).
    on: u16,
    /// What each of them has been told of what is around it, by kind of news.
    told: BTreeMap<(i32, u8), Known>,
    /// The blocks things went through since that was last told.
    passed: BTreeMap<(Dim, P), Passed>,
    ticks: TickTimes,
}

/// What the tick chart is made of (vanilla `TpsDebugDimensions`).
#[derive(Default)]
struct TickTimes {
    /// When the last tick began, while somebody asks.
    began: Option<std::time::Instant>,
    tick: Duration,
    tasks: Duration,
}

impl DebugViews {
    /// A client changed what it wants to be told.
    pub(super) fn ask(&mut self, id: i32, what: u16) {
        self.forget(id);
        if what == 0 {
            self.asked.remove(&id);
        } else {
            self.asked.insert(id, what);
        }
    }

    /// A client starts over: what it was told is gone.
    pub(super) fn forget(&mut self, id: i32) {
        self.told.retain(|k, _| k.0 != id);
    }

    /// Whether anybody wants to be told of this.
    #[inline]
    pub(super) fn wants(&self, what: u8) -> bool {
        self.on & 1 << what != 0
    }

    /// Something the server did between two ticks.
    pub(super) fn between_ticks(&mut self, started: std::time::Instant) {
        if self.ticks.began.is_some() {
            self.ticks.tasks += started.elapsed();
        }
    }

    pub(super) fn tick_done(&mut self, started: std::time::Instant) {
        if self.ticks.began.is_some() {
            self.ticks.tick = started.elapsed();
        }
    }
}

impl Sim {
    /// `ServerPlayer.debugSubscriptions`: operators only.
    fn may_see(&self, p: &Player, what: u8) -> bool {
        self.debug.asked.get(&p.snap.id).is_some_and(|asked| asked & 1 << what != 0) && self.cmd.admin.is_op(p.snap.uuid, &p.snap.name)
    }

    /// At the start of a tick: how long the last one took, and what came after it.
    pub(super) fn tell_tick_times(&mut self, now: std::time::Instant) {
        if self.debug.asked.is_empty() {
            self.debug.ticks.began = None;
            self.debug.on = 0;
            return;
        }
        let ops = self.players.all().filter(|p| self.cmd.admin.is_op(p.snap.uuid, &p.snap.name));
        self.debug.on = ops.filter_map(|p| self.debug.asked.get(&p.snap.id)).fold(0, |on, asked| on | asked);
        let watch: Vec<&Player> = self.players.all().filter(|p| self.may_see(p, TICK_TIME)).collect();
        let t = &self.debug.ticks;
        if let Some(began) = t.began {
            let all = now.duration_since(began);
            let idle = all.saturating_sub(t.tick + t.tasks);
            let sample = [all, t.tick, t.tasks, idle].map(|d| d.as_nanos() as i64);
            for p in &watch {
                p.send(Event::DebugSample(sample));
            }
        }
        let began = (!watch.is_empty()).then_some(now);
        self.debug.ticks = TickTimes { began, ..Default::default() };
    }

    /// Once clients know what mobs there are: what changed in their heads.
    pub(super) fn tell_minds(&mut self) {
        if self.debug.asked.is_empty() {
            return;
        }
        self.tell_of_mobs(GOALS, |m| Some(goals_of(m)));
        self.tell_of_mobs(BRAINS, brain_of);
        self.tell_of_mobs(PATHS, path_of);
        self.tell_of_mobs(BEES, bee_of);
        self.tell_of_mobs(BREEZES, breeze_of);
        self.tell_of_mobs(LISTENERS, ears_of);
    }

    /// Whether searches have to keep what they looked at (`Cx::tell_paths`).
    pub(super) fn paths_are_watched(&self) -> bool {
        !self.debug.asked.is_empty() && self.players.values().any(|p| self.may_see(p, PATHS))
    }

    fn tell_of_mobs(&mut self, what: u8, value: impl Fn(&Mob) -> Option<Vec<u8>>) {
        let watch: Vec<(i32, bool)> = self.players.values().map(|p| (p.snap.id, self.may_see(p, what))).collect();
        for (id, may) in watch {
            let Some(seen) = self.mobs.seen.get(&id).filter(|_| may) else {
                self.debug.told.remove(&(id, what));
                continue;
            };
            let told = self.debug.told.entry((id, what)).or_default();
            told.retain(|of, _| !matches!(of, DebugOf::Entity(m) if seen.binary_search(m).is_err()));
            for m in seen.iter().filter_map(|m| self.mobs.list.get(m)).filter(|m| m.t.has(MobType::LIVING) && m.ty != mob::types_gen::id::ARMOR_STAND) {
                let value: Option<Arc<[u8]>> = value(m).map(Into::into);
                let of = DebugOf::Entity(m.id);
                if told.get(&of) == value.as_ref() {
                    continue;
                }
                match &value {
                    Some(v) => told.insert(of, v.clone()),
                    None => told.remove(&of),
                };
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::DebugValue { of, what, value });
                }
            }
        }
    }

    /// The same for blocks and chunks, as far as each client is sent any, at the end of a level's
    /// tick.
    pub(super) fn tell_places(&mut self) {
        self.tell_passes();
        let kinds = [HIVES, POIS, VILLAGES, RAIDS, STRUCTURES, LISTENERS];
        if !kinds.iter().any(|&what| self.debug.wants(what)) {
            return;
        }
        let watch: Vec<(i32, View, Vec<u8>)> = self
            .players
            .values()
            .filter_map(|p| Some((p.snap.id, self.debug_view(p)?, kinds.into_iter().filter(|&what| self.may_see(p, what)).collect())))
            .collect();
        for (id, view, kinds) in watch {
            for what in kinds {
                let mut told = self.debug.told.remove(&(id, what)).unwrap_or_default();
                let mut now = match what {
                    HIVES => self.hives_in(&view),
                    POIS => self.pois_in(&view),
                    VILLAGES => self.villages_in(&view),
                    RAIDS => self.raids_in(&view),
                    STRUCTURES => self.structures_in(&view, &told),
                    _ => self.ears_in(&view),
                };
                let Some(p) = self.players.get(&id) else { continue };
                // The client itself forgets what it is far from.
                told.retain(|&of, _| view.holds(of));
                for (&of, v) in now.iter().filter(|(of, v)| told.get(of) != Some(v)) {
                    // (A chunk without a structure is only noted.)
                    if what != STRUCTURES || !v.is_empty() {
                        p.send(Event::DebugValue { of, what, value: Some(v.clone()) });
                    }
                }
                told.retain(|of, _| !now.contains_key(of));
                for (of, v) in told {
                    if matches!(of, DebugOf::Entity(_)) {
                        now.insert(of, v);
                    } else {
                        p.send(Event::DebugValue { of, what, value: None });
                    }
                }
                self.debug.told.insert((id, what), now);
            }
        }
    }

    /// The chunks a player is sent.
    fn debug_view(&self, p: &Player) -> Option<View> {
        let (x, z) = (p.snap.pos.x.floor() as i32 >> 4, p.snap.pos.z.floor() as i32 >> 4);
        Some(View { center: (x, z), far: self.chunk_view(p)? })
    }

    /// Points of interest (`DebugPoiInfo`).
    fn pois_in(&self, view: &View) -> Known {
        let poi = &self.mobs.poi;
        let all = view.chunks().flat_map(|(x, z)| poi.in_chunk(x, z));
        all.map(|r| {
            let mut b = Vec::new();
            b.block_pos(r.pos[0], r.pos[1], r.pos[2]);
            b.var(r.kind as i32);
            b.var(r.free_tickets());
            (DebugOf::Block(r.pos), b.into())
        })
        .collect()
    }

    /// The middles of the sections that belong to a village.
    fn villages_in(&self, view: &View) -> Known {
        let all = self.mobs.poi.village_sections().into_iter().filter(|s| view.sees(s[0], s[2]));
        all.map(|s| (DebugOf::Block(s.map(|c| c * 16 + 8)), Arc::from([]))).collect()
    }

    /// Hives (`DebugHiveInfo`). All of them are points of interest.
    fn hives_in(&self, view: &View) -> Known {
        let all = view.chunks().flat_map(|(x, z)| self.mobs.poi.in_chunk(x, z)).filter(|r| r.kind.is_bee_home());
        all.map(|r| {
            let state = self.bs(r.pos);
            let mut b = Vec::new();
            b.var(registry().network_id(registry().block_index(state)) as i32);
            b.var(self.bees_in(r.pos) as i32);
            b.var(kind::get_int(state, "honey_level"));
            b.bool(self.smokey_pos(r.pos));
            (DebugOf::Block(r.pos), b.into())
        })
        .collect()
    }

    /// How far sculk hears (`DebugGameEventListenerInfo`).
    fn ears_in(&self, view: &View) -> Known {
        let all = self.eng.listeners.blocks.iter().map(|(&p, l)| (DebugOf::Block(p), l.kind.radius()));
        all.filter(|&(of, _)| view.holds(of)).map(|(of, r)| (of, var(r))).collect()
    }

    /// The raids of every chunk by their middle, mostly none.
    fn raids_in(&self, view: &View) -> Known {
        let none = var(0);
        let mut now: Known = view.chunks().map(|(x, z)| (DebugOf::Chunk(x, z), none.clone())).collect();
        let middles: Vec<P> = self.mobs.raids.centers().collect();
        for &[x, _, z] in &middles {
            let Some(v) = now.get_mut(&DebugOf::Chunk(x >> 4, z >> 4)) else { continue };
            let here: Vec<&P> = middles.iter().filter(|m| (m[0] >> 4, m[2] >> 4) == (x >> 4, z >> 4)).collect();
            let mut b = Vec::new();
            b.var(here.len() as i32);
            here.iter().for_each(|m| b.block_pos(m[0], m[1], m[2]));
            *v = b.into();
        }
        now
    }

    /// The structures that start in a chunk (`DebugStructureInfo`); nothing where there is none.
    /// What is `told` stays: they never change.
    fn structures_in(&self, view: &View, told: &Known) -> Known {
        let look = |(x, z)| {
            let of = DebugOf::Chunk(x, z);
            let known = told.get(&of).cloned();
            let v = known.or_else(|| self.world.with_loaded_chunk(crate::world::ChunkPos { x, z }, |c| structures_of(&c.extra)))?;
            Some((of, v))
        };
        view.chunks().filter_map(look).collect()
    }

    // ---------- what is told once and fades on the client ----------

    /// Whether anybody looks at what things go through (`way::Walker::shown`).
    pub(super) fn passes_are_watched(&self) -> bool {
        self.debug.wants(PASSES)
    }

    /// Something went through a block, or was in it.
    pub(super) fn passed(&mut self, p: P, how: Passed) {
        self.debug.passed.insert((self.dim(), p), how);
    }

    fn tell_passes(&mut self) {
        let dim = self.dim();
        for ((d, p), how) in std::mem::take(&mut self.debug.passed) {
            if d == dim {
                self.tell_block(PASSES, p, how as u8);
            } else {
                self.debug.passed.insert((d, p), how);
            }
        }
        if !self.passes_are_watched() {
            self.debug.passed.clear();
        }
    }

    /// Tell those who ask for `what` and see the block something of it.
    pub(super) fn tell_block(&self, what: u8, p: P, value: u8) {
        self.tell_watchers(what, p, || Event::DebugValue { of: DebugOf::Block(p), what, value: Some(Arc::from([value])) });
    }

    /// A block is updated.
    pub(super) fn tell_update(&self, p: P) {
        self.tell_watchers(UPDATES, p, || {
            let mut b = Vec::new();
            b.block_pos(p[0], p[1], p[2]);
            Event::DebugEvent { what: UPDATES, value: b.into() }
        });
    }

    /// A game event that somebody heard (`DebugGameEventInfo`).
    pub(super) fn tell_game_event(&self, ev: crate::game::gameevent::GameEvent, pos: [f64; 3]) {
        self.tell_watchers(GAME_EVENTS, pos.map(|c| c.floor() as i32), || {
            let mut b = Vec::new();
            b.var(ev as i32);
            pos.iter().for_each(|&c| b.f64_be(c));
            Event::DebugEvent { what: GAME_EVENTS, value: b.into() }
        });
    }

    fn tell_watchers(&self, what: u8, at: P, news: impl Fn() -> Event) {
        let sees = |p: &&Player| self.may_see(p, what) && self.debug_view(p).is_some_and(|v| v.holds(DebugOf::Block(at)));
        self.players.values().filter(sees).for_each(|p| p.send(news()));
    }
}

/// The chunks a client is sent.
struct View {
    center: (i32, i32),
    far: i32,
}

impl View {
    fn sees(&self, x: i32, z: i32) -> bool {
        in_view(self.center, self.far, (x, z))
    }

    fn holds(&self, of: DebugOf) -> bool {
        match of {
            DebugOf::Entity(_) => true,
            DebugOf::Block([x, _, z]) => self.sees(x >> 4, z >> 4),
            DebugOf::Chunk(x, z) => self.sees(x, z),
        }
    }

    fn chunks(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        let ((x, z), r) = (self.center, self.far + 1);
        (x - r..=x + r).flat_map(move |x| (z - r..=z + r).map(move |z| (x, z))).filter(|&(x, z)| self.sees(x, z))
    }
}

fn var(v: i32) -> Arc<[u8]> {
    let mut b = Vec::new();
    b.var(v);
    b.into()
}

/// The `DebugStructureInfo`s of a chunk's saved structures.
pub(super) fn structures_of(extra: &Compound) -> Arc<[u8]> {
    let corners = |b: &mut Vec<u8>, bb: &[i32]| {
        b.block_pos(bb[0], bb[1], bb[2]);
        b.block_pos(bb[3], bb[4], bb[5]);
    };
    let mut all = Vec::new();
    let starts = extra.compound("structures").and_then(|s| s.compound("starts"));
    for (id, start) in starts.iter().flat_map(|s| &s.0) {
        let pieces = start.as_compound().and_then(|s| s.list("Children")).unwrap_or(&[]);
        let boxes: Vec<&[i32]> = pieces
            .iter()
            .filter_map(|p| match p.as_compound()?.get("BB")? {
                Tag::IntArray(bb) if bb.len() == 6 => Some(&bb[..]),
                _ => None,
            })
            .collect();
        let Some(whole) = around(id, &boxes) else { continue };
        let mut b = Vec::new();
        corners(&mut b, &whole);
        b.var(boxes.len() as i32);
        for (i, bb) in boxes.iter().enumerate() {
            corners(&mut b, bb);
            b.bool(i == 0);
        }
        all.push(b);
    }
    if all.is_empty() {
        return Arc::from([]);
    }
    let mut b = Vec::new();
    b.var(all.len() as i32);
    b.extend(all.concat());
    b.into()
}

/// `StructureStart.getBoundingBox`: around all pieces, and 12 blocks more where the ground is
/// made to fit the structure.
fn around(id: &str, boxes: &[&[i32]]) -> Option<[i32; 6]> {
    let first = *boxes.first()?;
    let more = if crate::world::worldgen::structure::fits_the_ground(id) { 12 } else { 0 };
    Some(std::array::from_fn(|i| {
        let ends = boxes.iter().map(|b| b[i]);
        if i < 3 { ends.min().unwrap_or(first[i]) - more } else { ends.max().unwrap_or(first[i]) + more }
    }))
}

/// `DebugBeeInfo` as the client reads it.
fn bee_of(m: &Mob) -> Option<Vec<u8>> {
    let s = (m.ty == mob::types_gen::id::BEE).then(|| crate::game::mob::kinds::bee::state(m))??;
    let (ticks, unreachable) = s.journey();
    let mut b = Vec::new();
    for p in [s.hive, s.flower] {
        put_maybe(&mut b, p);
    }
    b.var(ticks);
    b.var(unreachable.len() as i32);
    unreachable.iter().for_each(|p| b.block_pos(p[0], p[1], p[2]));
    Some(b)
}

/// `DebugBreezeInfo` as the client reads it.
fn breeze_of(m: &Mob) -> Option<Vec<u8>> {
    if m.ty != mob::types_gen::id::BREEZE {
        return None;
    }
    let target = m.ai.mind.entity(Mem::AttackTarget);
    let mut b = Vec::new();
    b.bool(target.is_some());
    if let Some(id) = target {
        b.var(id);
    }
    put_maybe(&mut b, m.ai.mind.pos(Mem::BreezeJumpTarget));
    Some(b)
}

/// How far a mob hears (`DebugGameEventListenerInfo`). Of an allay's two ears vanilla tells the
/// one for jukeboxes last.
fn ears_of(m: &Mob) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    b.var(match m.b.vibration_user()? {
        User::Allay => 10,
        user => user.radius(),
    });
    Some(b)
}

fn put_maybe(b: &mut Vec<u8>, p: Option<P>) {
    b.bool(p.is_some());
    if let Some([x, y, z]) = p {
        b.block_pos(x, y, z);
    }
}

/// `DebugGoalInfo` as the client reads it.
fn goals_of(m: &Mob) -> Vec<u8> {
    let goals = &m.ai.goals;
    let mut b = Vec::new();
    b.var(goals.list().count() as i32);
    for (prio, running, name) in goals.list() {
        b.var(prio);
        b.bool(running);
        b.str(&class_name(name));
    }
    b
}

/// `DebugBrainDump` as the client reads it (without gossip).
fn brain_of(m: &Mob) -> Option<Vec<u8>> {
    let (mind, brain) = (&m.ai.mind, m.ai.brain.as_ref()?);
    let mut b = Vec::new();
    let villager = m.ty == mob::types_gen::id::VILLAGER;
    let profession = if villager { format!("minecraft:{}", villager::PROFESSIONS[villager::get(m).profession as usize]) } else { String::new() };
    b.str(m.t.name);
    b.str(&profession);
    b.i32_be(villager::xp(m));
    b.f32_be(m.health);
    b.f32_be(m.max_health());
    b.str("");
    b.bool(false);
    b.i32_be(-1);
    for list in [mind.activities(), brain.running(), mind.describe(), Vec::new()] {
        b.var(list.len() as i32);
        for text in list {
            b.str(&text);
        }
    }
    for places in [&[Mem::JobSite, Mem::Home, Mem::MeetingPoint][..], &[Mem::PotentialJobSite]] {
        let known: Vec<[i32; 3]> = places.iter().filter_map(|&k| mind.global(k)).map(|g| g.1).collect();
        b.var(known.len() as i32);
        for [x, y, z] in known {
            b.block_pos(x, y, z);
        }
    }
    Some(b)
}

/// `DebugPathInfo` as the client reads it: the way a mob is on, and the search that found it.
fn path_of(m: &Mob) -> Option<Vec<u8>> {
    let nav = &m.ai.nav;
    let path = nav.path.as_ref()?;
    let searched = path.searched.as_ref()?;
    let mut b = Vec::new();
    b.bool(path.reached);
    b.i32_be(path.next as i32);
    b.block_pos(path.target[0], path.target[1], path.target[2]);
    for nodes in [&path.nodes, &searched.open, &searched.closed, &searched.targets] {
        b.var(nodes.len() as i32);
        nodes.iter().for_each(|n| put_node(&mut b, n));
    }
    b.f32_be(nav.max_dist_to_waypoint);
    b.var(nav.stuck_countdown());
    Some(b)
}

fn put_node(b: &mut Vec<u8>, n: &Node) {
    [n.x, n.y, n.z].iter().for_each(|&c| b.i32_be(c));
    b.f32_be(n.walked);
    b.f32_be(n.cost_malus);
    b.bool(n.closed);
    b.var(n.ty as i32);
    b.f32_be(n.f);
}

/// Vanilla's name for a goal, as far as Flint's own tells it.
fn class_name(path: &str) -> String {
    let name = simple_name(path);
    if name.ends_with("Goal") { name.to_string() } else { format!("{name}Goal") }
}
