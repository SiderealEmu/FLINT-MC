//! What an operator's client may ask to be told of the server's insides (vanilla's "debug
//! subscriptions"): how long ticks take (the chart that F3+2 shows), and for clients started with
//! those debug renderers which goals the mobs around them have, what is in the brains of those
//! with one, and the ways they found with all they looked at on the search. Vanilla has a dozen
//! more kinds for its own developers; they are not here.
//!
//! Costs nothing while nobody asks.

use super::*;
use crate::game::mob::brain::{Mem, simple_name};
use crate::game::mob::kinds::villager;
use crate::game::mob::path::Node;
use crate::game::mob::{Mob, MobType};
use crate::java::packets::JavaPut;
use crate::net::buf::Put;
use std::collections::BTreeMap;

/// Ids of the `debug_subscription` registry.
const TICK_TIME: u8 = 0;
const BRAINS: u8 = 2;
const GOALS: u8 = 4;
const PATHS: u8 = 5;

#[derive(Default)]
pub(super) struct DebugViews {
    /// What each player's client asked for, a bit for each id.
    asked: BTreeMap<i32, u16>,
    /// What each of them has been told of the mobs it sees, by kind of news and mob.
    told: BTreeMap<(i32, u8), BTreeMap<i32, Arc<[u8]>>>,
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
        self.told.retain(|k, _| k.0 != id);
        if what == 0 {
            self.asked.remove(&id);
        } else {
            self.asked.insert(id, what);
        }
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
            return;
        }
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
            told.retain(|m, _| seen.binary_search(m).is_ok());
            for m in seen.iter().filter_map(|m| self.mobs.list.get(m)).filter(|m| m.t.has(MobType::LIVING) && m.ty != mob::types_gen::id::ARMOR_STAND) {
                let value: Option<Arc<[u8]>> = value(m).map(Into::into);
                if told.get(&m.id) == value.as_ref() {
                    continue;
                }
                match &value {
                    Some(v) => told.insert(m.id, v.clone()),
                    None => told.remove(&m.id),
                };
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::DebugValue { id: m.id, what, value });
                }
            }
        }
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
