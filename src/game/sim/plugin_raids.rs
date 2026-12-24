//! What rings and what comes over the hill, for plugins (plugin API 0.95): bells, note blocks,
//! raids, and the button that has players on touch screens use somebody (`touch.rs`).

use super::plugins::api_pos;
use super::*;
use crate::plugin::{self as pl, Ev, News};

impl Sim {
    /// A bell is about to ring. False when a plugin keeps it from it.
    pub(super) fn plugin_bell(&mut self, bell: [i32; 3], by: Option<i32>) -> bool {
        if !self.plugins.subscribed(Ev::Bell) {
            return true;
        }
        let (at, by) = (api_pos(bell, self.dim()), by.and_then(|id| self.api_entity(id)));
        self.with_plugins(|rt, h| rt.on_bell(h, at, by.as_ref())).unwrap_or(true)
    }

    /// The same for a note block.
    pub(super) fn plugin_note(&mut self, state: u16, block: [i32; 3], by: Option<i32>) -> bool {
        if !self.plugins.subscribed(Ev::Note) {
            return true;
        }
        let at = api_pos(block, self.dim());
        let player = by.and_then(|id| self.api_player(id));
        let instrument = crate::game::kind::value(state, "instrument").unwrap_or("harp");
        let note = crate::game::kind::get_int(state, "note") as u32;
        self.with_plugins(|rt, h| rt.on_note(h, at, instrument, note, player.as_ref())).unwrap_or(true)
    }

    /// Whether the raid that a player's omen brings may begin.
    pub(super) fn plugin_raid_starts(&mut self, id: i32, by: i32) -> bool {
        if !self.plugins.subscribed(Ev::Raid) {
            return true;
        }
        let Some(raid) = self.api_raid(id) else { return true };
        let player = self.api_player(by);
        self.with_plugins(|rt, h| rt.on_raid(h, &raid, pl::RaidStep::Starts, player.as_ref())).unwrap_or(true)
    }

    /// Tell plugins, at their next turn, what became of a raid.
    pub(super) fn plugin_raid(&mut self, id: i32, step: pl::RaidStep) {
        if self.plugins.subscribed(Ev::Raid)
            && let Some(raid) = self.api_raid(id)
        {
            self.plugins.news.push(News::Raid(raid, step));
        }
    }

    pub(super) fn plug_raids(&mut self, dimension: pl::Dimension) -> Vec<pl::Raid> {
        if self.plug_enter(dimension).is_err() {
            return Vec::new();
        }
        self.raid_ids().into_iter().filter_map(|id| self.api_raid(id)).collect()
    }

    pub(super) fn plug_start_raid(&mut self, at: pl::BlockPos, omen: u32) -> Result<pl::Raid, String> {
        if !(1..=5).contains(&omen) {
            return Err("an omen is 1 to 5".into());
        }
        let at = self.plug_block(at)?;
        let id = self.raid_by_plugin(at, omen as i32)?;
        self.api_raid(id).ok_or_else(|| "it is over already".into())
    }

    pub(super) fn plug_stop_raid(&mut self, dimension: pl::Dimension, id: i32) -> bool {
        self.plug_enter(dimension).is_ok() && self.raid_called_off(id)
    }
}
