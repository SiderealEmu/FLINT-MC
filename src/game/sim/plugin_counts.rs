//! What is counted of players and what they carry, as plugins hear of it after each tick (plugin
//! API 0.123: `on-statistics`, `on-inventory-change`).

use super::plugins::api_stack;
use super::*;
use crate::data::start_files::full;
use crate::game::stats::{self, Stat, custom};
use crate::plugin::{self as pl, Ev};
use std::collections::BTreeMap;

/// How many ticks pass before plugins hear of ways and times, which are counted all the while.
const NOW_AND_THEN: u64 = 20;

/// Whether this grows as time goes by, or with every step.
fn goes_on(stat: Stat) -> bool {
    stat.ty == stats::CUSTOM && (custom::PLAY_TIME..=custom::NAUTILUS_ONE_CM).contains(&stat.id)
}

impl Sim {
    /// Something was counted: plugins hear of it after the tick.
    pub(super) fn plugin_counts(&mut self, id: i32, stat: Stat, n: i32) {
        if self.plugins.subscribed(Ev::Statistics)
            && let Some(p) = self.players.get_mut(&id)
        {
            let by = p.counted.entry(stat).or_default();
            *by = by.saturating_add(n);
        }
    }

    /// All levels are through with their tick.
    pub(super) fn plugin_counts_told(&mut self) {
        let (counts, items) = (self.plugins.subscribed(Ev::Statistics), self.plugins.subscribed(Ev::InventoryChange));
        if !counts && !items {
            return;
        }
        let all = self.tick % NOW_AND_THEN == 0;
        let mut news = Vec::new();
        for p in self.players.all_mut() {
            let counted = if counts { counted(p, all) } else { Vec::new() };
            let changes = if items { changes(p) } else { Vec::new() };
            if !counted.is_empty() || !changes.is_empty() {
                news.push((p.snap.id, counted, changes));
            }
        }
        news.sort_unstable_by_key(|n| n.0);
        for (id, counted, changes) in news {
            // (Whoever hears of the one may have done something to them before the other.)
            if let Some(p) = self.api_player(id).filter(|_| !counted.is_empty()) {
                self.with_plugins(|rt, h| rt.on_statistics(h, &p, &counted));
            }
            if let Some(p) = self.api_player(id).filter(|_| !changes.is_empty()) {
                self.with_plugins(|rt, h| rt.on_inventory_change(h, &p, &changes));
            }
        }
    }
}

/// What of a player was counted since it was told; what goes on and on only with `all`.
fn counted(p: &mut Player, all: bool) -> Vec<(Stat, pl::Counted)> {
    if !p.counted.keys().any(|&s| all || !goes_on(s)) {
        return Vec::new();
    }
    let (now, later) = std::mem::take(&mut p.counted).into_iter().partition(|&(s, _)| all || !goes_on(s));
    p.counted = later;
    let now: BTreeMap<Stat, i32> = now;
    let named = |(s, by): (Stat, i32)| {
        let what = full(s.value_name()?);
        Some((s, pl::Counted { kind: stats::TYPES[s.ty as usize].into(), what, by, now: p.stats.get(s) }))
    };
    now.into_iter().filter(|&(_, by)| by != 0).filter_map(named).collect()
}

/// The slots of a player that hold something else than when this was last looked at.
pub(super) fn changes(p: &mut Player) -> Vec<pl::InventoryChange> {
    let moved = std::mem::take(&mut p.inv.moved);
    let now = &p.inv.slots[..=inventory::OFFHAND];
    // (What they had with them when somebody first asked is no news.)
    let Some(was) = &mut p.carried else {
        p.carried = Some(now.into());
        return Vec::new();
    };
    let mut told = Vec::new();
    for i in (0..now.len()).filter(|i| moved >> i & 1 != 0) {
        if now[i] != was[i] {
            told.push(pl::InventoryChange { slot: i as u32, now: api_stack(&now[i]), was: api_stack(&was[i]) });
            was[i] = now[i].clone();
        }
    }
    told
}
