//! Plugins hear what the anti-cheat (guard.rs) finds wrong with a player, and may see it another
//! way than the server's rules do (plugin API 0.116).

use super::*;
use crate::game::guard::Wrong;
use crate::plugin::{self as pl, Ev, Suspicion, SuspicionOutcome};

/// What each is called there. (In the order of `Wrong`.)
const WRONG: [(Wrong, Suspicion); Wrong::COUNT] = [
    (Wrong::Speed, Suspicion::Speed),
    (Wrong::Flight, Suspicion::Flight),
    (Wrong::Pace, Suspicion::Pace),
    (Wrong::Landing, Suspicion::Landing),
    (Wrong::Walls, Suspicion::Walls),
    (Wrong::Reach, Suspicion::Reach),
    (Wrong::ThroughWall, Suspicion::ThroughWall),
    (Wrong::ManyAtOnce, Suspicion::ManyAtOnce),
    (Wrong::DigSpeed, Suspicion::DigSpeed),
    (Wrong::HiddenBlock, Suspicion::HiddenBlock),
    (Wrong::FarSide, Suspicion::FarSide),
];

impl Sim {
    /// What plugins say to something wrong. Whoever asks has to look anew at everything: they may
    /// have sent the player somewhere else, or away.
    pub(super) fn plugin_suspicion(&mut self, id: i32, what: Wrong, details: &str, times: u32, prevents: bool) -> SuspicionOutcome {
        let Some(player) = self.api_player(id).filter(|_| self.plugins.wants(Ev::Suspicion)) else { return SuspicionOutcome::Allow };
        let what = WRONG[what as usize].1;
        self.with_plugins(|rt, h| rt.on_suspicion(h, &player, what, details, times, prevents)).unwrap_or(SuspicionOutcome::Allow)
    }

    pub(super) fn plug_suspicions(&mut self, player: i32) -> Vec<(pl::Suspicion, u32)> {
        let all = WRONG.iter().map(|&(wrong, name)| (name, self.guard_tally(player, wrong).count));
        all.filter(|w| w.1 > 0).collect()
    }
}
