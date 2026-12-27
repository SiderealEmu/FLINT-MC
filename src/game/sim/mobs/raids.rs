//! Raids (vanilla `Raids` and `Raid`). A player with Bad Omen in a village gets Raid Omen
//! instead; when that runs out, a raid starts round the village's occupied job sites, beds
//! and bells (or grows stronger, up to omen level 5). After 15 seconds the first wave
//! comes from the edge of the village with a horn call, then the next wave each time the
//! last raider of one is dead or lost: three, five or seven waves by the difficulty when
//! the raid began, and one more when the omen level is above 1. The red boss bar shows
//! the wave's health, or the time to the next wave. Players who killed a raider become
//! heroes of the village when the raid is won. A raid is lost when its village is gone,
//! and stops after an hour and forty minutes, on Peaceful or with the `raids` rule off.
//!
//! The sim owns the raids of each level (`Mobs.raids`, saved to the level's
//! `data/minecraft/raids.dat`); mobs read a picture of them in the scene
//! (`mob/raid.rs`) and change them only through actions (joining one, dying in one,
//! taking up a lost banner).

use crate::game::sim::areas::{Deal, Levels};
use super::Env;
use crate::game::envattr::Attr;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::effect::{self, Effect};
use crate::game::mob::kinds::raider;
use crate::game::mob::poi::Occupancy;
use crate::game::mob::raid::{self, RaidInfo, Status};
use crate::game::mob::spawn;
use crate::game::mob::types;
use crate::game::mob::types_gen::{self, id as ty};
use crate::game::mob::view::{BlockView, HM_WORLD_SURFACE, Region};
use crate::game::mob::{self as mob, Action, Difficulty, Mob, Rng, Scene, SpawnReason};
use crate::game::sim::Sim;
use crate::game::sim::plugins::api_pos;
use crate::plugin::{self as pl, RaidStep};
use crate::game::{Edition, Event};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::world::ChunkPos;
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// `Raid.RaiderType`: who comes with each wave, in this order, and how many before the
/// bonus spawns (by wave number; a bonus wave counts as the wave after the last).
const RAIDER_TYPES: [(u16, [i32; 8]); 5] = [
    (ty::VINDICATOR, [0, 0, 2, 0, 1, 4, 2, 5]),
    (ty::EVOKER, [0, 0, 0, 0, 0, 1, 1, 2]),
    (ty::PILLAGER, [0, 4, 3, 3, 4, 4, 4, 2]),
    (ty::WITCH, [0, 0, 0, 0, 3, 0, 0, 1]),
    (ty::RAVAGER, [0, 0, 0, 1, 0, 1, 0, 2]),
];

/// `RAID_TIMEOUT_TICKS`.
const RAID_TIMEOUT: i64 = 48000;
/// The ticks between waves (and before the first).
const PRE_RAID_TICKS: i32 = 300;
/// `POST_RAID_TICK_LIMIT`: two seconds with nobody left before the raid is won.
const POST_RAID_TICKS: i32 = 40;
/// Thirty seconds of the bar after a raid is won or lost.
const CELEBRATION_TICKS: i32 = 600;
/// A raider 112 blocks from the centre is out of the raid.
const RAIDER_LEAVE_DIST_SQR: f64 = 12544.0;
/// Bar colour red, ten notches (`BossEvent`).
const BAR_RED: u8 = 2;
const BAR_NOTCHED_10: u8 = 2;

/// A raider of a wave, by mob id, with its health as last seen (a raider whose chunk was
/// put away still counts towards the bar with it, as vanilla keeps the unloaded entity).
#[derive(Clone, Copy, Debug)]
struct Member {
    id: i32,
    health: f32,
}

/// A raid's boss bar (`ServerBossEvent`): the players who see it and what it shows.
struct Bar {
    uuid: Uuid,
    name: Text,
    progress: f32,
    visible: bool,
    players: Vec<i32>,
}

impl Bar {
    fn new(progress: f32) -> Bar {
        Bar { uuid: Uuid::new_v4(), name: Text::key("event.minecraft.raid"), progress, visible: true, players: Vec::new() }
    }

    fn add_op(&self) -> BossOp {
        BossOp::Add { name: self.name.clone(), progress: self.progress, color: BAR_RED, style: BAR_NOTCHED_10, flags: 0 }
    }
}

/// One raid (vanilla `Raid`).
pub(in crate::game::sim) struct Raid {
    started: bool,
    active: bool,
    ticks_active: i64,
    omen_level: i32,
    groups_spawned: i32,
    cooldown: i32,
    post_raid_ticks: i32,
    total_health: f32,
    /// `numGroups`: the waves, by the difficulty when it began.
    groups: i32,
    status: Status,
    center: [i32; 3],
    /// `heroesOfTheVillage`, in the order they came.
    heroes: Vec<Uuid>,
    celebration_ticks: i32,
    wave_spawn_pos: Option<[i32; 3]>,
    /// `groupRaiderMap`: the raiders of each wave.
    waves: BTreeMap<i32, Vec<Member>>,
    /// `groupToLeaderMap`.
    leaders: BTreeMap<i32, i32>,
    bar: Bar,
    rng: Rng,
}

impl Raid {
    /// `new Raid(center, difficulty)`: fifteen seconds to the first wave.
    fn new(center: [i32; 3], d: Difficulty, rng: Rng) -> Raid {
        Raid {
            started: false,
            active: true,
            ticks_active: 0,
            omen_level: 0,
            groups_spawned: 0,
            cooldown: PRE_RAID_TICKS,
            post_raid_ticks: 0,
            total_health: 0.0,
            groups: raid::num_groups(d),
            status: Status::Ongoing,
            center,
            heroes: Vec::new(),
            celebration_ticks: 0,
            wave_spawn_pos: None,
            waves: BTreeMap::new(),
            leaders: BTreeMap::new(),
            bar: Bar::new(0.0),
            rng,
        }
    }

    fn from_nbt(c: &Compound, rng: Rng) -> Option<Raid> {
        let center = match c.get("center") {
            Some(Tag::IntArray(v)) if v.len() == 3 => [v[0], v[1], v[2]],
            _ => return None,
        };
        let heroes = match c.get("heroes_of_the_village") {
            Some(Tag::List(_, l)) => l.iter().filter_map(uuid_of).collect(),
            _ => Vec::new(),
        };
        let int = |k: &str| c.int(k).unwrap_or(0) as i32;
        Some(Raid {
            started: c.flag("started"),
            active: c.flag("active"),
            ticks_active: c.long("ticks_active").unwrap_or(0),
            omen_level: int("raid_omen_level"),
            groups_spawned: int("groups_spawned"),
            cooldown: int("cooldown_ticks"),
            post_raid_ticks: int("post_raid_ticks"),
            total_health: c.get("total_health").and_then(Tag::as_f64).unwrap_or(0.0) as f32,
            groups: int("group_count"),
            status: c.str("status").and_then(Status::by_name)?,
            center,
            heroes,
            celebration_ticks: 0,
            wave_spawn_pos: None,
            waves: BTreeMap::new(),
            leaders: BTreeMap::new(),
            // A bar starts full (`BossEvent`): only a new raid sets it to empty.
            bar: Bar::new(1.0),
            rng,
        })
    }

    fn to_nbt(&self, id: i32) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::Int(id));
        c.insert("started", Tag::Byte(self.started as i8));
        c.insert("active", Tag::Byte(self.active as i8));
        c.insert("ticks_active", Tag::Long(self.ticks_active));
        c.insert("raid_omen_level", Tag::Int(self.omen_level));
        c.insert("groups_spawned", Tag::Int(self.groups_spawned));
        c.insert("cooldown_ticks", Tag::Int(self.cooldown));
        c.insert("post_raid_ticks", Tag::Int(self.post_raid_ticks));
        c.insert("total_health", Tag::Float(self.total_health));
        c.insert("group_count", Tag::Int(self.groups));
        c.insert("status", Tag::String(self.status.name().into()));
        c.insert("center", Tag::IntArray(self.center.to_vec()));
        c.insert("heroes_of_the_village", Tag::List(11, self.heroes.iter().map(uuid_tag).collect()));
        c
    }

    /// `getTotalRaidersAlive`.
    fn raiders_alive(&self) -> usize {
        self.waves.values().map(Vec::len).sum()
    }

    /// `hasBonusWave`: an omen level above 1 brings one more wave.
    fn has_bonus_wave(&self) -> bool {
        self.omen_level > 1
    }

    /// `isFinalWave`.
    fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.groups
    }

    /// `hasMoreWaves`.
    fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() { self.groups_spawned <= self.groups } else { !self.is_final_wave() }
    }

    /// `shouldSpawnBonusGroup`.
    fn should_spawn_bonus_group(&self) -> bool {
        self.is_final_wave() && self.raiders_alive() == 0 && self.has_bonus_wave()
    }

    /// `shouldSpawnGroup`.
    fn should_spawn_group(&self) -> bool {
        self.cooldown == 0 && (self.groups_spawned < self.groups || self.should_spawn_bonus_group()) && self.raiders_alive() == 0
    }

    /// `isBetweenWaves`.
    fn between_waves(&self) -> bool {
        self.groups_spawned > 0 && self.raiders_alive() == 0 && self.cooldown > 0
    }

    fn info(&self, id: i32) -> RaidInfo {
        RaidInfo {
            id,
            center: self.center,
            active: self.active,
            status: self.status,
            groups_spawned: self.groups_spawned,
            between_waves: self.between_waves(),
            omen_level: self.omen_level,
            groups: self.groups,
            leaders: self.leaders.iter().map(|(&w, &id)| (w, id)).collect(),
        }
    }

    /// `addWaveMob`: a raider joins a wave (once); with `count` its health joins the total.
    fn add_member(&mut self, wave: i32, id: i32, health: f32, count: bool) {
        let list = self.waves.entry(wave).or_default();
        match list.iter_mut().find(|m| m.id == id) {
            Some(m) => m.health = health,
            None => list.push(Member { id, health }),
        }
        if count {
            self.total_health += health;
        }
    }

    /// Take a raider out of its wave; whether it was there.
    fn remove_member(&mut self, wave: i32, id: i32) -> Option<Member> {
        let list = self.waves.get_mut(&wave)?;
        let i = list.iter().position(|m| m.id == id)?;
        Some(list.remove(i))
    }

    fn wave_of(&self, id: i32) -> Option<i32> {
        self.waves.iter().find(|(_, l)| l.iter().any(|m| m.id == id)).map(|(&w, _)| w)
    }
}

fn uuid_of(t: &Tag) -> Option<Uuid> {
    match t {
        Tag::IntArray(v) if v.len() == 4 => {
            let hi = ((v[0] as u32 as u64) << 32) | v[1] as u32 as u64;
            let lo = ((v[2] as u32 as u64) << 32) | v[3] as u32 as u64;
            Some(Uuid::from_u64_pair(hi, lo))
        }
        _ => None,
    }
}

fn uuid_tag(u: &Uuid) -> Tag {
    let (hi, lo) = u.as_u64_pair();
    Tag::IntArray(vec![(hi >> 32) as i32, hi as i32, (lo >> 32) as i32, lo as i32])
}

/// A level's raids (vanilla `Raids`, saved data "raids").
pub(in crate::game::sim) struct Raids {
    list: BTreeMap<i32, Raid>,
    next_id: i32,
    /// How far apart the numbers it gives out are (`beside`).
    stride: i32,
    tick: i32,
    /// Read from disk yet.
    loaded: bool,
    dirty: bool,
    /// Bells that rang lately, by position (their block entities' server side).
    bells: BTreeMap<[i32; 3], Bell>,
}

impl Raids {
    /// Raids on land that others have now go on there, and bells that rang there.
    pub(in crate::game::sim) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        for (id, r) in self.list.extract_if(.., |_, r| deal.at(r.center).is_some()) {
            let there = &mut to[deal.at(r.center).expect("it goes")].as_mut().expect("it is here").mobs.raids;
            there.dirty = true;
            there.list.insert(id, r);
        }
        deal.tree(&mut self.bells, to, |l| &mut l.mobs.raids.bells);
    }

    /// The raids of an area: it gives new ones numbers of its own.
    pub(in crate::game::sim) fn goes_beside(&mut self, all: &Raids, area: i32, of: i32) {
        (self.next_id, self.stride, self.tick, self.loaded) = (all.next_id + area, of, all.tick, all.loaded);
    }

    /// Numbers go on after all that an area has given.
    pub(in crate::game::sim) fn counts_on(&mut self, of: &Raids) {
        self.next_id = self.next_id.max(of.next_id);
    }

    /// Those of an area have come back: numbers go on after all it has given.
    pub(in crate::game::sim) fn after(&mut self, of: &mut Raids) {
        self.next_id = self.next_id.max(of.next_id);
        self.dirty |= std::mem::take(&mut of.dirty);
    }

    /// The middles of the raids.
    pub(in crate::game::sim) fn centers(&self) -> impl Iterator<Item = [i32; 3]> {
        self.list.values().map(|r| r.center)
    }
}

impl Default for Raids {
    fn default() -> Self {
        Raids { list: BTreeMap::new(), next_id: 1, stride: 1, tick: 0, loaded: false, dirty: false, bells: BTreeMap::new() }
    }
}

/// What a bell's block entity keeps on the server (`BellBlockEntity`): it swings for 50
/// ticks after a ring; if raiders are within 32 blocks 5 ticks in, it resonates, and two
/// seconds later every raider within 48 blocks glows for three seconds.
#[derive(Default)]
struct Bell {
    /// `lastRingTimestamp`: when it last looked for the mobs about it.
    last_ring: i64,
    ticks: i32,
    shaking: bool,
    /// `nearbyEntities`: the mobs within 48 blocks when it last looked (it looks again
    /// on a ring at most every 60 ticks).
    nearby: Vec<i32>,
    resonating: bool,
    resonation_ticks: i32,
}

const BELL_SHAKE_TICKS: i32 = 50;
const BELL_RESONATION_TICKS: i32 = 40;
const BELL_GLOW_TICKS: i32 = 60;

/// `Raids.getNearbyRaid(pos, 9216)` over the sim's raids: the nearest active one.
fn raid_at(list: &BTreeMap<i32, Raid>, pos: [i32; 3]) -> Option<i32> {
    let mut best = None;
    let mut best_d = raid::VALID_RAID_RADIUS_SQR;
    for (&id, r) in list {
        let d = raid::dist_sqr(r.center, pos);
        if r.active && d < best_d {
            best = Some(id);
            best_d = d;
        }
    }
    best
}

/// `getPotentialBonusSpawns`: more raiders by the difficulty (drawn with the raid's random).
fn bonus_spawns(t: u16, rng: &mut Rng, wave: i32, d: Difficulty, bonus_wave: bool) -> i32 {
    let (easy, normal) = (d == Difficulty::Easy, d == Difficulty::Normal);
    let b = match t {
        ty::VINDICATOR | ty::PILLAGER => {
            if easy {
                rng.int(2)
            } else if normal {
                1
            } else {
                2
            }
        }
        ty::WITCH => {
            if easy || wave <= 2 || wave == 4 {
                return 0;
            }
            1
        }
        ty::RAVAGER => (!easy && bonus_wave) as i32,
        _ => return 0,
    };
    if b > 0 { rng.int(b + 1) } else { 0 }
}

impl Sim {
    fn raids_dir(&self) -> std::path::PathBuf {
        self.dim().folder(&self.world.dir)
    }

    /// Read the level's raids the first time they are needed.
    fn load_raids(&mut self) {
        if self.mobs.raids.loaded {
            return;
        }
        self.mobs.raids.loaded = true;
        let path = self.raids_dir().join("data/minecraft/raids.dat");
        let Ok(root) = crate::world::read_gzip_nbt(&path) else { return };
        let Some(c) = root.compound("data") else { return };
        let r = &mut self.mobs.raids;
        r.next_id = c.int("next_id").map_or(1, |v| v as i32);
        r.tick = c.int("tick").unwrap_or(0) as i32;
        if let Some(Tag::List(_, l)) = c.get("raids") {
            for t in l {
                let Some(rc) = t.as_compound() else { continue };
                let (Some(id), Some(raid)) = (rc.int("id"), Raid::from_nbt(rc, Rng::seeded(fastrand::u64(..)))) else { continue };
                r.list.insert(id as i32, raid);
            }
        }
    }

    /// Write the level's raids if they changed (with the level's entities).
    pub(in crate::game::sim) fn save_raids(&mut self) {
        let r = &self.mobs.raids;
        if !r.loaded || !r.dirty {
            return;
        }
        let mut c = Compound::new();
        if !r.list.is_empty() {
            c.insert("raids", Tag::List(10, r.list.iter().map(|(&id, raid)| Tag::Compound(raid.to_nbt(id))).collect()));
        }
        c.insert("next_id", Tag::Int(r.next_id));
        c.insert("tick", Tag::Int(r.tick));
        match crate::world::write_saved_data(&self.raids_dir(), "raids", c) {
            Ok(()) => self.mobs.raids.dirty = false,
            Err(e) => log::warn!("could not save the raids: {e}"),
        }
    }

    /// The raids as mobs see them this tick.
    pub(in crate::game::sim) fn raid_infos(&self) -> Vec<RaidInfo> {
        self.mobs.raids.list.iter().map(|(&id, r)| r.info(id)).collect()
    }

    fn raid_mut(&mut self, id: i32) -> Option<&mut Raid> {
        self.mobs.raids.list.get_mut(&id)
    }

    // ------------------------------------------------------------- boss bar

    fn raid_bar_send(&self, id: i32, op: BossOp) {
        let Some(r) = self.mobs.raids.list.get(&id) else { return };
        if !r.bar.visible || r.bar.players.is_empty() {
            return;
        }
        let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: r.bar.uuid, op })));
        for p in r.bar.players.iter().filter_map(|pid| self.players.get(pid)) {
            let _ = p.tx.send(ev.clone());
        }
    }

    fn raid_bar_progress(&mut self, id: i32, v: f32) {
        let Some(r) = self.raid_mut(id) else { return };
        if r.bar.progress != v {
            r.bar.progress = v;
            self.raid_bar_send(id, BossOp::Progress(v));
        }
    }

    fn raid_bar_name(&mut self, id: i32, name: Text) {
        let Some(r) = self.raid_mut(id) else { return };
        if r.bar.name != name {
            r.bar.name = name.clone();
            self.raid_bar_send(id, BossOp::Name(name));
        }
    }

    /// The active level goes for good: no raid of it is shown to anyone any more.
    pub(super) fn raid_bars_go(&mut self) {
        let raids: Vec<i32> = self.mobs.raids.list.keys().copied().collect();
        raids.into_iter().for_each(|id| self.raid_bar_visible(id, false));
    }

    /// `ServerBossEvent.setVisible`: hidden bars are taken off every screen.
    fn raid_bar_visible(&mut self, id: i32, v: bool) {
        let Some(r) = self.raid_mut(id) else { return };
        if r.bar.visible == v {
            return;
        }
        let op = if v { r.bar.add_op() } else { BossOp::Remove };
        r.bar.visible = true;
        self.raid_bar_send(id, op);
        if let Some(r) = self.raid_mut(id) {
            r.bar.visible = v;
        }
    }

    /// `removeAllPlayers`.
    fn raid_bar_clear(&mut self, id: i32) {
        self.raid_bar_send(id, BossOp::Remove);
        if let Some(r) = self.raid_mut(id) {
            r.bar.players.clear();
        }
    }

    /// `Raid.updateBossbar`: the living raiders' health over the wave's total. `hurt` is a
    /// raider about to be hit, with its health before the blow.
    fn raid_update_bar(&mut self, id: i32, hurt: Option<(i32, f32)>) {
        let Some(r) = self.mobs.raids.list.get_mut(&id) else { return };
        let mut health = 0.0;
        for m in r.waves.values_mut().flatten() {
            if let Some(mob) = self.mobs.list.get(&m.id).filter(|x| !x.removed) {
                m.health = mob.health;
            }
            if let Some((h, before)) = hurt.filter(|h| h.0 == m.id) {
                let _ = h;
                m.health = before;
            }
            health += m.health;
        }
        let v = if r.total_health > 0.0 {
            (health / r.total_health).clamp(0.0, 1.0)
        } else if health > 0.0 {
            1.0
        } else {
            0.0
        };
        self.raid_bar_progress(id, v);
    }

    /// `updatePlayers`: the living players of the level for whom this is the raid nearby.
    fn raid_update_players(&mut self, id: i32) {
        let list = &self.mobs.raids.list;
        let mut valid: Vec<i32> = self
            .players
            .values()
            .filter(|p| p.alive() && raid_at(list, [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32]) == Some(id))
            .map(|p| p.snap.id)
            .collect();
        valid.sort_unstable();
        let Some(r) = self.mobs.raids.list.get(&id) else { return };
        let gone: Vec<i32> = r.bar.players.iter().copied().filter(|p| !valid.contains(p)).collect();
        let new: Vec<i32> = valid.iter().copied().filter(|p| !r.bar.players.contains(p)).collect();
        let (visible, uuid, add) = (r.bar.visible, r.bar.uuid, r.bar.add_op());
        for pid in new {
            if visible && let Some(p) = self.players.get(&pid) {
                p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid, op: add.clone() })));
            }
            if let Some(r) = self.raid_mut(id) {
                r.bar.players.push(pid);
            }
        }
        for pid in gone {
            if visible && let Some(p) = self.players.get(&pid) {
                p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid, op: BossOp::Remove })));
            }
            if let Some(r) = self.raid_mut(id) {
                r.bar.players.retain(|&x| x != pid);
            }
        }
    }

    /// `Raid.stop`.
    fn raid_stop(&mut self, id: i32) {
        self.raid_bar_clear(id);
        if self.mobs.raids.list.get(&id).is_some_and(|r| r.status == Status::Ongoing) {
            self.plugin_raid(id, RaidStep::Stopped);
        }
        if let Some(r) = self.raid_mut(id) {
            r.active = false;
            r.status = Status::Stopped;
        }
    }

    // ------------------------------------------------------------- for plugins

    /// The raids of this level that are not over yet.
    pub(in crate::game::sim) fn raid_ids(&mut self) -> Vec<i32> {
        self.load_raids();
        self.mobs.raids.list.iter().filter(|(_, r)| r.status != Status::Stopped).map(|(&id, _)| id).collect()
    }

    pub(in crate::game::sim) fn api_raid(&self, id: i32) -> Option<pl::Raid> {
        let r = self.mobs.raids.list.get(&id)?;
        Some(pl::Raid {
            id,
            center: api_pos(r.center, self.dim()),
            state: match r.status {
                Status::Victory => pl::RaidState::Won,
                Status::Loss => pl::RaidState::Lost,
                Status::Ongoing | Status::Stopped => pl::RaidState::Ongoing,
            },
            wave: r.groups_spawned as u32,
            waves: (r.groups + r.has_bonus_wave() as i32) as u32,
            omen: r.omen_level as u32,
            raiders: r.waves.values().flatten().map(|m| m.id).collect(),
            heroes: r.heroes.iter().map(Uuid::to_string).collect(),
        })
    }

    /// A plugin calls a raid off. False when there is none with this number.
    pub(in crate::game::sim) fn raid_called_off(&mut self, id: i32) -> bool {
        let there = self.raid_ids().contains(&id);
        if there {
            self.raid_stop(id);
        }
        there
    }

    /// A plugin brings a raid with an omen of this level on the village at `pos`.
    pub(in crate::game::sim) fn raid_by_plugin(&mut self, pos: [i32; 3], omen: i32) -> Result<i32, String> {
        if self.s.difficulty == 0 {
            return Err("there are no raids on peaceful difficulty".into());
        }
        if !self.rules.bool("raids") {
            return Err("the game rule raids is off".into());
        }
        if !self.env(Attr::CAN_START_RAID, pos).as_bool() {
            return Err("no raids come here".into());
        }
        if !self.mobs.poi.is_village(pos) {
            return Err("there is no village".into());
        }
        self.load_raids();
        let center = self.raid_center(pos);
        if raid_at(&self.mobs.raids.list, center).is_some() {
            return Err("a raid goes on there already".into());
        }
        let id = self.new_raid(center);
        self.mobs.raids.list.get_mut(&id).unwrap().omen_level = omen;
        self.mobs.raids.dirty = true;
        self.plugin_raid(id, RaidStep::Starts);
        Ok(id)
    }

    // ------------------------------------------------------------- bells

    /// A bell at `p` rang (`BellBlockEntity.triggerEvent(1, ...)`, which runs
    /// `updateEntities`): it starts swinging again, and the mobs it hears for are those
    /// within 48 blocks, looked up again only if it last looked over 60 ticks ago. Returns
    /// them (`bell_heard` tells those within 32 blocks).
    pub(in crate::game::sim) fn bell_rang(&mut self, p: [i32; 3]) -> Vec<i32> {
        let now = self.world.game_time() as i64;
        let fresh = self.mobs.raids.bells.get(&p).is_none_or(|b| now > b.last_ring + 60);
        let nearby = if fresh {
            let area = crate::game::physics::Aabb {
                min: [p[0] as f64 - 48.0, p[1] as f64 - 48.0, p[2] as f64 - 48.0],
                max: [p[0] as f64 + 49.0, p[1] as f64 + 49.0, p[2] as f64 + 49.0],
            };
            self.mobs.list.near(&area).into_iter().filter(|m| m.t.is_a(types_gen::base::LIVINGENTITY)).map(|m| m.id).collect()
        } else {
            Vec::new()
        };
        let b = self.mobs.raids.bells.entry(p).or_default();
        if fresh {
            b.last_ring = now;
            b.nearby = nearby;
        }
        b.resonation_ticks = 0;
        b.ticks = 0;
        b.shaking = true;
        b.nearby.clone()
    }

    /// `BellBlockEntity.serverTick` for the bells that rang lately (in loaded, ticking
    /// chunks), with the block entities: a bell is forgotten once it is still and has not
    /// rung for 60 ticks, or is gone.
    pub(in crate::game::sim) fn tick_bells(&mut self) {
        if self.mobs.raids.bells.is_empty() {
            return;
        }
        let now = self.world.game_time() as i64;
        let ps: Vec<[i32; 3]> = self.mobs.raids.bells.keys().copied().collect();
        for p in ps {
            if crate::data::blocks::registry().block_of(self.bs(p)).name != "bell" {
                self.mobs.raids.bells.remove(&p);
                continue;
            }
            if !self.chunk_ticks(ChunkPos::of_block(p[0], p[2])) {
                continue;
            }
            let raider = |m: &Mob, r: f64| m.alive() && !m.removed && types::is(m.ty, "raiders") && mob::brain::tasks::closer_to_center(p, m.pos, r);
            let Some(b) = self.mobs.raids.bells.get_mut(&p) else { continue };
            if b.shaking {
                b.ticks += 1;
            }
            if b.ticks >= BELL_SHAKE_TICKS {
                b.shaking = false;
                b.ticks = 0;
            }
            let mut resonate = false;
            let mut glow = Vec::new();
            if b.ticks >= 5 && b.resonation_ticks == 0 && b.nearby.iter().any(|id| self.mobs.list.get(id).is_some_and(|m| raider(m, 32.0))) {
                b.resonating = true;
                resonate = true;
            }
            if b.resonating {
                if b.resonation_ticks < BELL_RESONATION_TICKS {
                    b.resonation_ticks += 1;
                } else {
                    glow = b.nearby.iter().copied().filter(|id| self.mobs.list.get(id).is_some_and(|m| raider(m, 48.0))).collect();
                    b.resonating = false;
                }
            }
            let done = !b.shaking && !b.resonating && now > b.last_ring + 60;
            if done {
                self.mobs.raids.bells.remove(&p);
            }
            if resonate {
                // Bedrock bells have no resonance sound of their own (unverified).
                self.play(p, "block.bell.resonate", "", 1.0, 1.0);
            }
            for id in glow {
                self.with_mob(id, |m, _| mob::combat::add_effect(m, Effect::new(effect::GLOWING, BELL_GLOW_TICKS, 0)));
            }
        }
    }

    // ------------------------------------------------------------- ticking

    /// `Raids.tick`, before the level's entities (vanilla: after block ticks).
    pub(in crate::game::sim) fn tick_raids(&mut self) {
        self.load_raids();
        self.mobs.raids.tick += 1;
        let ids: Vec<i32> = self.mobs.raids.list.keys().copied().collect();
        if !ids.is_empty() {
            let env = self.mob_env();
            let raids_on = self.rules.bool("raids");
            for id in ids {
                if !raids_on {
                    self.raid_stop(id);
                }
                if self.mobs.raids.list.get(&id).is_some_and(|r| r.status == Status::Stopped) {
                    self.mobs.raids.list.remove(&id);
                    self.mobs.raids.dirty = true;
                } else {
                    self.tick_raid(id, &env);
                }
            }
        }
        if self.mobs.raids.tick % 200 == 0 {
            self.mobs.raids.dirty = true;
        }
    }

    /// `Raid.tick`.
    fn tick_raid(&mut self, id: i32, env: &Env) {
        let Some(status) = self.mobs.raids.list.get(&id).map(|r| r.status) else { return };
        match status {
            Status::Stopped => {}
            Status::Ongoing => self.tick_raid_ongoing(id, env),
            Status::Victory | Status::Loss => {
                let Some(r) = self.raid_mut(id) else { return };
                r.celebration_ticks += 1;
                if r.celebration_ticks >= CELEBRATION_TICKS {
                    self.raid_stop(id);
                    return;
                }
                if r.celebration_ticks % 20 == 0 {
                    self.raid_update_players(id);
                    self.raid_bar_visible(id, true);
                    if status == Status::Victory {
                        self.raid_bar_progress(id, 0.0);
                        self.raid_bar_name(id, Text::key("event.minecraft.raid.victory.full"));
                    } else {
                        self.raid_bar_name(id, Text::key("event.minecraft.raid.defeat.full"));
                    }
                }
            }
        }
    }

    fn tick_raid_ongoing(&mut self, id: i32, env: &Env) {
        let center = self.mobs.raids.list[&id].center;
        let active = self.world.is_loaded(ChunkPos::of_block(center[0], center[2]));
        let old_active = std::mem::replace(&mut self.raid_mut(id).unwrap().active, active);
        if env.difficulty == Difficulty::Peaceful {
            self.raid_stop(id);
            return;
        }
        if old_active != active {
            self.raid_bar_visible(id, active);
        }
        if !active {
            return;
        }
        if !self.mobs.poi.is_village(center) {
            self.move_raid_center(id);
        }
        let center = self.mobs.raids.list[&id].center;
        if !self.mobs.poi.is_village(center) {
            if self.mobs.raids.list[&id].groups_spawned > 0 {
                self.raid_mut(id).unwrap().status = Status::Loss;
                self.plugin_raid(id, RaidStep::Lost);
            } else {
                self.raid_stop(id);
            }
        }
        let r = self.raid_mut(id).unwrap();
        r.ticks_active += 1;
        if r.ticks_active >= RAID_TIMEOUT {
            self.raid_stop(id);
            return;
        }
        let alive = r.raiders_alive();
        if alive == 0 && r.has_more_waves() {
            if r.cooldown <= 0 {
                if r.cooldown == 0 && r.groups_spawned > 0 {
                    r.cooldown = PRE_RAID_TICKS;
                    self.raid_bar_name(id, Text::key("event.minecraft.raid"));
                    return;
                }
            } else {
                let cached = r.wave_spawn_pos;
                let mut find = cached.is_none() && r.cooldown % 5 == 0;
                if cached.is_some_and(|p| !self.chunk_lives(ChunkPos::of_block(p[0], p[2]))) {
                    find = true;
                }
                if find {
                    let p = self.raid_spawn_pos(id, 8);
                    self.raid_mut(id).unwrap().wave_spawn_pos = p;
                }
                let cd = self.mobs.raids.list[&id].cooldown;
                if cd == PRE_RAID_TICKS || cd % 20 == 0 {
                    self.raid_update_players(id);
                }
                let r = self.raid_mut(id).unwrap();
                r.cooldown -= 1;
                let v = ((PRE_RAID_TICKS - r.cooldown) as f32 / PRE_RAID_TICKS as f32).clamp(0.0, 1.0);
                self.raid_bar_progress(id, v);
            }
        }
        if self.mobs.raids.list[&id].ticks_active % 20 == 0 {
            self.raid_update_players(id);
            self.raid_update_raiders(id);
            let name = Text::key("event.minecraft.raid");
            let name = if alive > 0 && alive <= 2 {
                name.append(Text::plain(" - ")).append(Text::tr_raw("event.minecraft.raid.raiders_remaining", vec![Tag::Int(alive as i32)]))
            } else {
                name
            };
            self.raid_bar_name(id, name);
        }
        let mut horn = false;
        let mut attempt = 0;
        while self.mobs.raids.list.get(&id).is_some_and(Raid::should_spawn_group) {
            let pos = match self.mobs.raids.list[&id].wave_spawn_pos {
                Some(p) => Some(p),
                None => self.raid_spawn_pos(id, 20),
            };
            match pos {
                Some(p) => {
                    self.raid_mut(id).unwrap().started = true;
                    self.raid_spawn_group(id, p, env);
                    if !horn {
                        self.raid_horn(id, p);
                        horn = true;
                    }
                }
                None => attempt += 1,
            }
            if attempt > 5 {
                self.raid_stop(id);
                break;
            }
        }
        let Some(r) = self.raid_mut(id) else { return };
        if r.started && !r.has_more_waves() && alive == 0 {
            if r.post_raid_ticks < POST_RAID_TICKS {
                r.post_raid_ticks += 1;
            } else {
                r.status = Status::Victory;
                // Bedrock shows the heroes' picture to everybody there, heroes or not.
                for pid in r.bar.players.clone() {
                    self.picture_of(pid, effect::HERO_OF_THE_VILLAGE);
                }
                self.raid_heroes(id);
                self.plugin_raid(id, RaidStep::Won);
            }
        }
        self.mobs.raids.dirty = true;
    }

    /// `moveRaidCenterToNearbyVillageSection`: the centre of the nearest village section
    /// within two sections each way.
    fn move_raid_center(&mut self, id: i32) {
        let c = self.mobs.raids.list[&id].center;
        let s = [c[0] >> 4, c[1] >> 4, c[2] >> 4];
        let mut best: Option<(f64, [i32; 3])> = None;
        // `SectionPos.cube`: x fastest, then y, then z; the first nearest wins.
        for z in s[2] - 2..=s[2] + 2 {
            for y in s[1] - 2..=s[1] + 2 {
                for x in s[0] - 2..=s[0] + 2 {
                    let mid = [(x << 4) + 8, (y << 4) + 8, (z << 4) + 8];
                    if !self.mobs.poi.is_village(mid) {
                        continue;
                    }
                    let d = raid::dist_sqr(mid, c);
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, mid));
                    }
                }
            }
        }
        if let Some((_, mid)) = best {
            self.raid_mut(id).unwrap().center = mid;
        }
    }

    /// `findRandomSpawnPos`: a spot on the surface round the village, nearer the edge the
    /// longer the wave is away; inside the village only in the last seven seconds.
    fn raid_spawn_pos(&mut self, id: i32, tries: i32) -> Option<[i32; 3]> {
        let world = self.world.clone();
        let region = Region::new(&world);
        let r = self.mobs.raids.list.get_mut(&id)?;
        let secs = r.cooldown / 20;
        let how_far = 0.22 * secs as f32 - 0.24;
        let center = r.center;
        let mut rng = std::mem::replace(&mut r.rng, Rng::seeded(0));
        let start = rng.float() * std::f32::consts::TAU;
        let ravager = types::get(ty::RAVAGER);
        let mut found = None;
        for i in 0..tries {
            let angle = start + std::f32::consts::PI * i as f32 / 8.0;
            let x = center[0] + (mob::cos(angle) * 32.0 * how_far).floor() as i32 + rng.int(3) * how_far.floor() as i32;
            let z = center[2] + (mob::sin(angle) * 32.0 * how_far).floor() as i32 + rng.int(3) * how_far.floor() as i32;
            let y = region.height(HM_WORLD_SURFACE, x, z);
            if (y - center[1]).abs() > 96 {
                continue;
            }
            let p = [x, y, z];
            if self.mobs.poi.is_village(p) && secs > 7 {
                continue;
            }
            // `hasChunksAt` ten blocks round, and entities tick there.
            let loaded = ((x - 10) >> 4..=(x + 10) >> 4).all(|cx| ((z - 10) >> 4..=(z + 10) >> 4).all(|cz| region.loaded(cx * 16, cz * 16)));
            if !loaded || !self.chunk_lives(ChunkPos::of_block(x, z)) {
                continue;
            }
            let reg = crate::data::blocks::registry();
            let on_snow = reg.block_of(region.block(x, y - 1, z)).name == "snow" && reg.info(region.block(x, y, z)).has(crate::data::blocks::flag::AIR);
            if spawn::placement_ok(ravager, &region, p) || on_snow {
                found = Some(p);
                break;
            }
        }
        if let Some(r) = self.raid_mut(id) {
            r.rng = rng;
        }
        found
    }

    /// `Raid.playSound`: the horn, for every player of the level within 64 blocks of the
    /// wave (across the ground) or in the raid, 13 blocks from them towards it.
    fn raid_horn(&mut self, id: i32, at: [i32; 3]) {
        let Some(r) = self.raid_mut(id) else { return };
        let seed = r.rng.u64() as i64;
        let in_raid = r.bar.players.clone();
        let (rx, rz) = (at[0] as f64 + 0.5, at[2] as f64 + 0.5);
        for p in self.players.values() {
            let (px, pz) = (p.snap.pos.x, p.snap.pos.z);
            let d = ((rx - px) * (rx - px) + (rz - pz) * (rz - pz)).sqrt();
            if d <= 64.0 || in_raid.contains(&p.snap.id) {
                let pos = [px + 13.0 / d * (rx - px), p.snap.pos.y, pz + 13.0 / d * (rz - pz)];
                if p.snap.edition == Edition::Bedrock {
                    // Mojang's Bedrock server blows it where the wave comes from.
                    let pos = at.map(|v| v as f64);
                    p.send(Event::LevelSound { pos, name: "raid.horn", extra: -1, state: 0, entity: "" });
                    continue;
                }
                let ev = CmdEvent::Sound { id: "minecraft:event.raid.horn".into(), range: None, category: 6, pos, volume: 64.0, pitch: 1.0, seed };
                p.send(Event::Cmd(Arc::new(ev)));
            }
        }
    }

    /// `Raid.spawnGroup`: the next wave at `pos`, its first raider that can lead carrying
    /// the banner; ravagers of the fifth wave carry a pillager, of the seventh and later an
    /// evoker (the first) or a vindicator.
    fn raid_spawn_group(&mut self, id: i32, pos: [i32; 3], env: &Env) {
        let Some(r) = self.raid_mut(id) else { return };
        let wave = r.groups_spawned + 1;
        r.total_health = 0.0;
        let bonus = r.should_spawn_bonus_group();
        let (odds, groups) = (raid::enchant_odds(r.omen_level), r.groups);
        let world = self.world.clone();
        let region = Region::new(&world);
        let scene = self.scene_now();
        let mut out = Vec::new();
        let mut leader_set = false;
        for (t, counts) in RAIDER_TYPES {
            let base = counts[(if bonus { groups } else { wave }).clamp(0, 7) as usize];
            let extra = match self.raid_mut(id) {
                Some(r) => bonus_spawns(t, &mut r.rng, wave, env.difficulty, bonus),
                None => return,
            };
            let mut ravagers = 0;
            for _ in 0..base + extra {
                let leader = !leader_set && raider::can_be_leader(t);
                leader_set |= leader;
                let m = raid_raider(t, id, wave, pos, odds, leader, env, &region, &scene, &mut out);
                let vehicle = self.join_new_raider(id, m);
                if t == ty::RAVAGER {
                    let rider = if wave == raid::num_groups(Difficulty::Normal) {
                        Some(ty::PILLAGER)
                    } else if wave >= raid::num_groups(Difficulty::Hard) {
                        Some(if ravagers == 0 { ty::EVOKER } else { ty::VINDICATOR })
                    } else {
                        None
                    };
                    ravagers += 1;
                    if let Some(rt) = rider {
                        let mut m = raid_raider(rt, id, wave, pos, odds, false, env, &region, &scene, &mut out);
                        // `snapTo(pos, 0, 0)`.
                        m.pos = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
                        m.old_pos = m.pos;
                        (m.yaw, m.pitch) = (0.0, 0.0);
                        let rider = self.join_new_raider(id, m);
                        self.start_riding(rider, vehicle, false);
                    }
                }
            }
        }
        if let Some(r) = self.raid_mut(id) {
            r.wave_spawn_pos = None;
            r.groups_spawned += 1;
        }
        self.plugin_raid(id, RaidStep::Wave);
        self.raid_update_bar(id, None);
        self.mobs.raids.dirty = true;
        drop(scene);
        self.run_mob_actions(env, &region, out);
    }

    /// `joinRaid` for a raider made for a wave: into the world (which puts it in its wave,
    /// see `raider_entered`), its health added to the wave's.
    fn join_new_raider(&mut self, raid: i32, m: Mob) -> i32 {
        let health = m.health;
        let id = self.add_mob(m);
        if let Some(r) = self.raid_mut(raid) {
            r.total_health += health;
        }
        id
    }

    /// The heroes of a won raid: Hero of the Village for 40 minutes (stronger with the
    /// omen), the "raid_win" stat and the hero_of_the_village trigger.
    fn raid_heroes(&mut self, id: i32) {
        let Some(r) = self.mobs.raids.list.get(&id) else { return };
        let amp = (r.omen_level - 1).clamp(0, 255) as u8;
        let heroes: Vec<i32> =
            r.heroes.iter().filter_map(|u| self.players.values().find(|p| p.snap.uuid == *u && p.alive() && p.gamemode != 3)).map(|p| p.snap.id).collect();
        for pid in heroes {
            let mut e = Effect::new(effect::HERO_OF_THE_VILLAGE, 48000, amp);
            (e.ambient, e.particles, e.icon) = (false, false, true);
            self.add_effect(pid, e);
            self.award_custom(pid, crate::game::stats::custom::RAID_WIN, 1);
            self.adv_player(pid, crate::game::sim::commands::triggers::kind::HERO_OF_THE_VILLAGE);
        }
    }

    /// `updateRaiders` (every second): raiders gone, 112 blocks off, or idle outside the
    /// village for 30 checks leave the raid, their health taken off the wave's.
    fn raid_update_raiders(&mut self, id: i32) {
        let Some(r) = self.mobs.raids.list.get(&id) else { return };
        let center = r.center;
        let mut leave = Vec::new();
        let mut outside = Vec::new();
        for (&wave, list) in &r.waves {
            for mem in list {
                let Some(m) = self.mobs.list.get(&mem.id).filter(|m| !m.removed) else {
                    leave.push((wave, mem.id));
                    continue;
                };
                let bp = m.block_pos();
                if raid::dist_sqr(center, bp) >= RAIDER_LEAVE_DIST_SQR {
                    leave.push((wave, mem.id));
                } else if m.age > 600 {
                    let idle_outside = !self.mobs.poi.is_village(bp) && m.no_action_time > raid::MAX_NO_ACTION_TIME;
                    let ticks = raider::ticks_outside_raid(m) + idle_outside as i32;
                    outside.push((mem.id, ticks));
                    if ticks >= 30 {
                        leave.push((wave, mem.id));
                    }
                }
            }
        }
        for (mid, ticks) in outside {
            if let Some(m) = self.mobs.list.get_mut(&mid) {
                raider::set_ticks_outside_raid(m, ticks);
            }
        }
        for (wave, mid) in leave {
            self.raid_remove_raider(id, wave, mid, true);
            if self.mobs.list.get(&mid).is_some_and(|m| raider::is_leader(m)) {
                if let Some(r) = self.raid_mut(id) {
                    r.leaders.remove(&wave);
                }
            }
        }
    }

    /// `removeFromRaid`: out of its wave (with its health off the total when `uncount`),
    /// no longer in the raid.
    fn raid_remove_raider(&mut self, id: i32, wave: i32, mob_id: i32, uncount: bool) {
        let Some(r) = self.mobs.raids.list.get_mut(&id) else { return };
        let Some(mem) = r.remove_member(wave, mob_id) else { return };
        let health = self.mobs.list.get(&mob_id).filter(|m| !m.removed).map_or(mem.health, |m| m.health);
        if uncount {
            r.total_health -= health;
        }
        if let Some(m) = self.mobs.list.get_mut(&mob_id) {
            raider::leave(m);
        }
        self.raid_update_bar(id, None);
        self.mobs.raids.dirty = true;
    }

    // ------------------------------------------------------------- starting raids

    /// `Raids.createOrExtendRaid`, when a player's Raid Omen runs out (`amp` its level):
    /// a new raid round the occupied village places within 64 blocks (or at `pos`), or
    /// the raid going on there, takes the omen. Returns the raid.
    pub(in crate::game::sim) fn create_or_extend_raid(&mut self, player: i32, pos: [i32; 3], amp: u8) -> Option<i32> {
        let p = self.players.get(&player)?;
        if p.gamemode == 3 || !self.rules.bool("raids") || !self.env(Attr::CAN_START_RAID, pos).as_bool() {
            return None;
        }
        self.load_raids();
        let center = self.raid_center(pos);
        let there = raid_at(&self.mobs.raids.list, center);
        let id = there.unwrap_or_else(|| self.new_raid(center));
        let r = self.raid_mut(id)?;
        if !r.started || r.omen_level < 5 {
            // `absorbRaidOmen`.
            r.omen_level = (r.omen_level + amp as i32 + 1).clamp(0, 5);
            let first = r.groups_spawned == 0;
            if there.is_none() && !self.plugin_raid_starts(id, player) {
                self.mobs.raids.list.remove(&id);
                return None;
            }
            if first {
                self.award_custom(player, crate::game::stats::custom::RAID_TRIGGER, 1);
                self.adv_player(player, crate::game::sim::commands::triggers::kind::VOLUNTARY_EXILE);
            }
        }
        self.mobs.raids.dirty = true;
        Some(id)
    }

    /// The middle of the occupied village places within 64 blocks, or `pos`.
    fn raid_center(&self, pos: [i32; 3]) -> [i32; 3] {
        let mut sum = [0.0f64; 3];
        let mut n = 0;
        for rec in self.mobs.poi.in_range(|k| k.is_village(), pos, 64, Occupancy::IsOccupied) {
            for i in 0..3 {
                sum[i] += rec.pos[i] as f64;
            }
            n += 1;
        }
        if n > 0 { sum.map(|v| (v / n as f64).floor() as i32) } else { pos }
    }

    fn new_raid(&mut self, center: [i32; 3]) -> i32 {
        let d = self.mob_env().difficulty;
        self.mobs.raids.next_id += self.mobs.raids.stride;
        let id = self.mobs.raids.next_id;
        self.mobs.raids.list.insert(id, Raid::new(center, d, Rng::seeded(fastrand::u64(..))));
        id
    }

    /// Whether Bad Omen turns into Raid Omen for a player here (`BadOmenMobEffect`): not a
    /// spectator, not on Peaceful, in a village whose raid (if any) can still grow.
    pub(in crate::game::sim) fn bad_omen_turns(&mut self, player: i32) -> bool {
        let Some(p) = self.players.get(&player) else { return false };
        if p.gamemode == 3 || self.s.difficulty == 0 {
            return false;
        }
        let bp = [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32];
        if !self.mobs.poi.is_village(bp) {
            return false;
        }
        self.load_raids();
        raid_at(&self.mobs.raids.list, bp).is_none_or(|id| self.mobs.raids.list[&id].omen_level < 5)
    }

    // ------------------------------------------------------------- raiders

    /// A raider that comes into the world in a raid (loaded, summoned with a `RaidId`, or
    /// made for a wave): back in its wave and, as a patrol leader, the wave's leader with
    /// the banner (`Raider.readAdditionalSaveData`). One whose raid is gone is in none.
    pub(in crate::game::sim) fn raider_entered(&mut self, mob_id: i32) {
        let Some(rid) = self.mobs.list.get(&mob_id).and_then(|m| raider::raid_id(m)) else { return };
        self.load_raids();
        let Some(m) = self.mobs.list.get_mut(&mob_id) else { return };
        let Some(r) = self.mobs.raids.list.get_mut(&rid) else {
            raider::leave(m);
            return;
        };
        let wave = raider::wave(m);
        r.add_member(wave, mob_id, m.health, false);
        if raider::is_leader(m) {
            r.leaders.insert(wave, mob_id);
            raider::wear_leader_banner(m);
        }
        self.raid_update_bar(rid, None);
        self.mobs.raids.dirty = true;
    }

    /// What raiders did to their raids (`Action::JoinRaid`, `RaiderDied`, `RaiderHurt`).
    pub(in crate::game::sim) fn raid_action(&mut self, a: Action) {
        match a {
            Action::JoinRaid { id, raid } => {
                let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed && m.alive()) else { return };
                let Some(r) = self.mobs.raids.list.get_mut(&raid).filter(|r| r.active) else { return };
                if raider::in_raid(m) || !raider::may_join_raids(m) {
                    return;
                }
                let wave = r.groups_spawned;
                r.add_member(wave, id, m.health, true);
                raider::join(m, raid, wave);
                self.raid_update_bar(raid, None);
                self.mobs.raids.dirty = true;
            }
            Action::RaiderDied { id, raid, wave, leader, killer } => {
                let hero = killer.and_then(|k| self.players.get(&k)).map(|p| p.snap.uuid);
                let Some(r) = self.mobs.raids.list.get_mut(&raid) else { return };
                if leader {
                    r.leaders.remove(&wave);
                }
                if let Some(u) = hero.filter(|u| !r.heroes.contains(u)) {
                    r.heroes.push(u);
                }
                if r.remove_member(wave, id).is_some() {
                    self.raid_update_bar(raid, None);
                    self.mobs.raids.dirty = true;
                }
            }
            Action::RaiderHurt { id, raid, health } => {
                if self.mobs.raids.list.get(&raid).is_some_and(|r| r.active) {
                    self.raid_update_bar(raid, Some((id, health)));
                }
            }
            _ => {}
        }
    }

    /// `Raider.pickUpItem` for the ominous banner: a raider of an active raid whose wave
    /// has no leader takes it up and leads. Returns false when the item is not for it
    /// (the usual pickup goes on).
    pub(in crate::game::sim) fn take_raid_banner(&mut self, id: i32, item: i32, env: &Env, region: &Region, more: &mut Vec<Action>) -> bool {
        let Some(stack) = self.entities.get(&item).and_then(|e| match &e.body {
            crate::game::sim::Body::Item { stack, .. } if !stack.is_empty() => Some(stack.clone()),
            _ => None,
        }) else {
            return false;
        };
        if !raider::is_ominous_banner(&stack) {
            return false;
        }
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed && m.alive()) else { return false };
        let Some(rid) = raider::raid_id(m) else { return false };
        let wave = raider::wave(m);
        if !self.mobs.raids.list.get(&rid).is_some_and(|r| r.active && !r.leaders.contains_key(&wave)) {
            return false;
        }
        let scene = self.scene_now();
        let m = self.mobs.list.get_mut(&id).unwrap();
        let mut cx = env.cx(region, &scene, more);
        raider::take_banner(m, &mut cx, stack.clone());
        if let Some(r) = self.raid_mut(rid) {
            r.leaders.insert(wave, id);
        }
        self.broadcast(Event::TakeItem { collector: id, item, count: stack.count, orb: None });
        self.remove_light(item);
        self.broadcast(Event::EntitiesRemoved(vec![item]));
        true
    }
}

/// A raider made for a wave (`joinRaid` with a position): in its raid and wave, one block
/// above the spot, finalized as an event spawn, armed for the wave, standing.
#[allow(clippy::too_many_arguments)]
fn raid_raider(t: u16, raid: i32, wave: i32, pos: [i32; 3], odds: f32, leader: bool, env: &Env, region: &Region, scene: &Scene, out: &mut Vec<Action>) -> Mob {
    let mut m = Mob::new(t, 0, [pos[0] as f64 + 0.5, pos[1] as f64 + 1.0, pos[2] as f64 + 0.5], SpawnReason::Event);
    if leader {
        // `setPatrolLeader(true)`, `Raid.setLeader`.
        raider::set_leader(&mut m, true);
        raider::wear_leader_banner(&mut m);
    }
    raider::join(&mut m, raid, wave);
    let mut cx = env.cx(region, scene, out);
    let b = m.b;
    b.finalize_spawn(&mut m, &mut cx, &mut spawn::Group::default());
    let special = crate::game::mob::difficulty::at(&cx, m.block_pos()).special();
    raider::apply_raid_buffs(&mut m, wave, odds, special);
    m.on_ground = true;
    m
}

/// What the raid tests look at.
#[cfg(test)]
#[derive(Debug)]
pub(in crate::game::sim) struct RaidState {
    pub cooldown: i32,
    pub total_health: f32,
    /// (wave, mob id), by wave.
    pub members: Vec<(i32, i32)>,
    pub heroes: Vec<Uuid>,
    pub bar_players: Vec<i32>,
    pub bar_progress: f32,
    pub bar_visible: bool,
    pub ticks_active: i64,
}

#[cfg(test)]
impl Sim {
    pub(in crate::game::sim) fn raid_state(&self, id: i32) -> Option<RaidState> {
        let r = self.mobs.raids.list.get(&id)?;
        Some(RaidState {
            cooldown: r.cooldown,
            total_health: r.total_health,
            members: r.waves.iter().flat_map(|(&w, l)| l.iter().map(move |m| (w, m.id))).collect(),
            heroes: r.heroes.clone(),
            bar_players: r.bar.players.clone(),
            bar_progress: r.bar.progress,
            bar_visible: r.bar.visible,
            ticks_active: r.ticks_active,
        })
    }

    /// Bring the next wave closer (the countdown runs on from here).
    pub(in crate::game::sim) fn raid_set_cooldown(&mut self, id: i32, ticks: i32) {
        if let Some(r) = self.raid_mut(id) {
            r.cooldown = ticks;
        }
    }

    /// Write the level's raids and read them back, as after a restart.
    pub(in crate::game::sim) fn reload_raids(&mut self) {
        self.mobs.raids.dirty = true;
        self.save_raids();
        self.mobs.raids = Raids::default();
        self.load_raids();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_and_bonus_waves() {
        let mut r = Raid::new([0, 64, 0], Difficulty::Normal, Rng::seeded(1));
        assert_eq!((r.groups, r.cooldown, r.bar.progress), (5, 300, 0.0));
        assert!(r.has_more_waves() && !r.should_spawn_group());
        r.cooldown = 0;
        assert!(r.should_spawn_group());
        r.groups_spawned = 5;
        assert!(!r.has_more_waves() && !r.should_spawn_group(), "omen 1: no bonus wave");
        r.omen_level = 2;
        assert!(r.has_more_waves() && r.should_spawn_bonus_group() && r.should_spawn_group());
        r.add_member(6, 7, 24.0, true);
        assert!(!r.should_spawn_group() && !r.between_waves());
        r.groups_spawned = 6;
        assert!(!r.has_more_waves());
        assert_eq!(r.remove_member(6, 7).map(|m| m.id), Some(7));
        r.cooldown = 10;
        assert!(r.between_waves());
    }

    #[test]
    fn saves_like_vanilla() {
        let mut r = Raid::new([10, 70, -5], Difficulty::Hard, Rng::seeded(1));
        r.heroes.push(Uuid::from_u64_pair(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210));
        r.status = Status::Victory;
        let c = r.to_nbt(3);
        assert_eq!(c.int("id"), Some(3));
        assert!(matches!(c.get("center"), Some(Tag::IntArray(v)) if v == &vec![10, 70, -5]));
        let back = Raid::from_nbt(&c, Rng::seeded(1)).unwrap();
        assert_eq!((back.groups, back.status, back.center, back.heroes.clone()), (7, Status::Victory, [10, 70, -5], r.heroes.clone()));
        assert_eq!(back.bar.progress, 1.0, "a loaded raid's bar starts full");
    }

    #[test]
    fn bonus_spawns_by_difficulty() {
        let mut rng = Rng::seeded(5);
        assert_eq!(bonus_spawns(ty::EVOKER, &mut rng, 7, Difficulty::Hard, true), 0);
        assert_eq!(bonus_spawns(ty::WITCH, &mut rng, 4, Difficulty::Hard, false), 0);
        assert_eq!(bonus_spawns(ty::RAVAGER, &mut rng, 3, Difficulty::Hard, false), 0);
        for _ in 0..50 {
            assert!((0..=2).contains(&bonus_spawns(ty::PILLAGER, &mut rng, 1, Difficulty::Hard, false)));
            assert!((0..=1).contains(&bonus_spawns(ty::VINDICATOR, &mut rng, 1, Difficulty::Easy, false)));
        }
    }
}
