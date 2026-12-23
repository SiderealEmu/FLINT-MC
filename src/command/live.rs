//! The names a world has at the moment that commands ask for (objectives, teams, boss bars...).
//! Java clients ask the server how a command could go on (`command::suggest`); Bedrock clients
//! never do. They are told these lists beforehand, and again when one changes.

use super::tree::{Parser, Suggest};
use std::sync::Arc;

/// One list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Live {
    Objectives,
    /// Objectives of the criterion `trigger`, which `/scoreboard players enable` opens.
    Triggers,
    /// Those the player may `/trigger` now.
    OpenTriggers,
    Teams,
    BossBars,
    Stopwatches,
    Storage,
    Sequences,
    Whitelist,
    Banned,
    BannedIps,
    Operators,
    Scheduled,
    PacksOn,
    PacksOff,
    TimeMarkers,
    Timelines,
    Dimensions,
    Functions,
    Templates,
}

impl Live {
    pub const ALL: [Live; 20] = [
        Live::Objectives,
        Live::Triggers,
        Live::OpenTriggers,
        Live::Teams,
        Live::BossBars,
        Live::Stopwatches,
        Live::Storage,
        Live::Sequences,
        Live::Whitelist,
        Live::Banned,
        Live::BannedIps,
        Live::Operators,
        Live::Scheduled,
        Live::PacksOn,
        Live::PacksOff,
        Live::TimeMarkers,
        Live::Timelines,
        Live::Dimensions,
        Live::Functions,
        Live::Templates,
    ];

    /// These only change with the data packs, and are long.
    pub fn of_packs(self) -> bool {
        matches!(self, Live::Functions | Live::Templates)
    }

    /// The list an argument is completed from (`game::sim::commands::suggest` has the same rules
    /// for Java). `path`: the words of the command before it.
    pub fn of(path: &[&str], name: &str, parser: &Parser, how: Option<&Suggest>) -> Option<Live> {
        match parser {
            Parser::Objective if how.is_none() => return Some(Live::Objectives),
            Parser::Team if how.is_none() => return Some(Live::Teams),
            Parser::Dimension => return Some(Live::Dimensions),
            Parser::Function => return Some(Live::Functions),
            _ => {}
        }
        if how != Some(&Suggest::AskServer) {
            return None;
        }
        let has = |word: &str| path.contains(&word);
        Some(match (*path.first()?, name) {
            ("deop", _) => Live::Operators,
            ("pardon", _) => Live::Banned,
            ("pardon-ip", _) => Live::BannedIps,
            ("whitelist", _) if has("remove") => Live::Whitelist,
            ("bossbar", _) => Live::BossBars,
            ("execute", "id") if has("bossbar") => Live::BossBars,
            ("stopwatch" | "execute", "id") => Live::Stopwatches,
            ("datapack", "name") if has("enable") => Live::PacksOff,
            ("datapack", _) => Live::PacksOn,
            ("schedule", _) if *parser == Parser::ResourceLocation => Live::Scheduled,
            ("place", "template") => Live::Templates,
            ("random", _) => Live::Sequences,
            ("scoreboard", "objective") => Live::Triggers,
            ("trigger", _) => Live::OpenTriggers,
            ("time", "timemarker") => Live::TimeMarkers,
            ("time", _) => Live::Timelines,
            (_, "target" | "source") if *parser == Parser::ResourceLocation => Live::Storage,
            _ => return None,
        })
    }
}

/// All lists, as one player may see them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists([Arc<Vec<String>>; Live::ALL.len()]);

impl Lists {
    pub fn get(&self, list: Live) -> &Arc<Vec<String>> {
        &self.0[list as usize]
    }

    pub fn set(&mut self, list: Live, names: Arc<Vec<String>>) {
        self.0[list as usize] = names;
    }
}
