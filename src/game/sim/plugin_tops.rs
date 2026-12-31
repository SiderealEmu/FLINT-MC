//! Statistics of whoever was here once, online or not (`statistic-of`, `top-statistic`), and what
//! a statistic is called: one of them, or all of a kind together.

use super::*;
use crate::game::stats::{self, Stat, Stats};
use crate::plugin::{self as pl, own_names};
use rayon::prelude::*;
use std::collections::BTreeMap;

/// For how many ticks what the files say stays here after a plugin last asked who has the most.
const KEPT: u64 = 12_000;
/// The most names an answer has.
const MOST: usize = 1000;

/// A statistic as a plugin asks for it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Asked {
    One(Stat),
    /// All of a kind together: whatever they mined.
    All(u8),
}

impl Asked {
    /// `mined` and `stone`, or one name: `mined` for all blocks together, `play_time` for that of
    /// `custom`.
    pub fn read(kind: &str, what: &str) -> Result<Asked, String> {
        let name = kind.strip_prefix("minecraft:").unwrap_or(kind);
        let ty = stats::TYPES.iter().position(|t| *t == name).map(|t| t as u8);
        match ty {
            Some(stats::CUSTOM) if what.is_empty() => Err("which one of `custom`: `play_time`, `deaths`, `jump`...?".into()),
            Some(ty) if what.is_empty() => Ok(Asked::All(ty)),
            None if what.is_empty() => Stat::parse("custom", name).map(Asked::One).ok_or_else(|| {
                let kinds = stats::TYPES.map(|t| format!("`{t}`")).join(", ");
                format!("there is no statistic {kind}: there are the kinds {kinds}, and the names of `custom` (`play_time`, `deaths`...)")
            }),
            _ => Stat::parse(kind, &own_names::own(what, |n| Stat::parse(kind, n).is_some())).map(Asked::One).ok_or_else(|| format!("there is no statistic {kind} {what}")),
        }
    }

    pub fn of(self, stats: &Stats) -> i32 {
        match self {
            Asked::One(stat) => stats.get(stat),
            Asked::All(ty) => stats.sum(ty),
        }
    }

    fn among(self, counted: &[(Stat, i32)]) -> i32 {
        match self {
            Asked::One(stat) => counted.binary_search_by_key(&stat, |c| c.0).map_or(0, |i| counted[i].1),
            Asked::All(ty) => stats::together(counted.iter().filter(|c| c.0.ty == ty).map(|c| c.1)),
        }
    }
}

/// What the files of those who are away say, once a plugin asked who has the most of something.
#[derive(Default)]
pub(super) struct Tops {
    pub away: BTreeMap<Uuid, Box<[(Stat, i32)]>>,
    /// The tick a plugin last asked. None: nothing is kept.
    asked: Option<u64>,
}

fn counted(stats: &Stats) -> Box<[(Stat, i32)]> {
    let mut all = stats.all();
    all.retain(|c| c.1 != 0);
    all.sort_unstable_by_key(|c| c.0);
    all.into()
}

impl Tops {
    /// Somebody leaves with this.
    pub fn left(&mut self, uuid: Uuid, stats: &Stats) {
        if self.asked.is_some() {
            self.away.insert(uuid, counted(stats));
        }
    }

    pub fn tidy(&mut self, tick: u64) {
        if self.asked.is_some_and(|asked| asked + KEPT < tick) {
            *self = Tops::default();
        }
    }
}

impl Sim {
    pub(super) fn plug_statistic_of(&mut self, uuid: &str, kind: &str, what: &str) -> Result<i32, String> {
        let asked = Asked::read(kind, what)?;
        let uuid = Uuid::parse_str(uuid).map_err(|_| format!("{uuid} is no UUID"))?;
        if let Some(p) = self.players.all().find(|p| p.snap.uuid == uuid) {
            return Ok(asked.of(&p.stats));
        }
        if let Some(counted) = self.aways.tops.away.get(&uuid) {
            return Ok(asked.among(counted));
        }
        if !self.cmd.admin.cache.iter().any(|k| k.uuid == uuid) && !stats::path(&self.world.dir, &uuid).exists() {
            return Err("nobody with that UUID was here".into());
        }
        Ok(asked.of(&Stats::load(&self.world.dir, &uuid)))
    }

    pub(super) fn plug_top_statistic(&mut self, most: u32, kind: &str, what: &str) -> Result<Vec<pl::Ranked>, String> {
        let asked = Asked::read(kind, what)?;
        let here: BTreeMap<Uuid, i32> = self.players.all().map(|p| (p.snap.uuid, asked.of(&p.stats))).collect();
        let (known, dir, tops) = (&self.cmd.admin.cache, &self.world.dir, &mut self.aways.tops);
        // (The files of all of them, once: who leaves from now on is told to `Tops`.)
        let new: Vec<Uuid> = known.iter().map(|k| k.uuid).filter(|u| !here.contains_key(u) && !tops.away.contains_key(u)).collect();
        tops.away.par_extend(new.into_par_iter().map(|uuid| (uuid, counted(&Stats::load(dir, &uuid)))));
        tops.asked = Some(self.tick);
        let has = |uuid: Uuid| here.get(&uuid).copied().unwrap_or_else(|| tops.away.get(&uuid).map_or(0, |c| asked.among(c)));
        let mut all: Vec<(i32, &str, Uuid)> = known.iter().map(|k| (has(k.uuid), k.name.as_str(), k.uuid)).filter(|r| r.0 > 0).collect();
        all.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)).then(a.2.cmp(&b.2)));
        all.truncate(MOST.min(most as usize));
        Ok(all.into_iter().map(|(value, name, uuid)| pl::Ranked { uuid: uuid.to_string(), name: name.into(), value }).collect())
    }
}
