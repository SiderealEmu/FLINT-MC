//! Plugins bring what a player sees nearer, with a spyglass or without (`game::zoom`).

use super::*;
use crate::game::command_out::{CameraWord, CmdEvent, ForBedrock};
use crate::game::zoom::SPYGLASS;

/// What Bedrock's game shows unless a player has it otherwise, and the narrowest it draws, in degrees.
const BEDROCK_VIEW: f32 = 60.0;
const BEDROCK_LEAST: f32 = 30.0;
/// The name of a smooth way there, among the eases of `/camera` (`in_out_sine`).
const SMOOTH: u8 = 16;

impl Sim {
    pub(super) fn plug_zoom(&mut self, id: i32, times: f32, ticks: u32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if std::mem::replace(&mut p.zoom.times, times) == times {
            return;
        }
        match p.snap.edition {
            Edition::Java => _ = self.plugins.nearer.insert(id),
            Edition::Bedrock => {
                let degrees = (times > 1.0).then(|| (BEDROCK_VIEW / times).max(BEDROCK_LEAST));
                let word = CameraWord::Angle { degrees, seconds: ticks as f32 / 20.0, ease: SMOOTH };
                p.send(Event::Cmd(Arc::new(CmdEvent::ForBedrock(ForBedrock::Camera(word)))));
            }
        }
    }

    pub(super) fn plug_spyglass(&mut self, id: i32, times: Option<f32>) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Java) else { return };
        if std::mem::replace(&mut p.zoom.spyglass, times) != times {
            self.plugins.nearer.insert(id);
        }
    }

    /// Whether they look through a spyglass that does less than others: in their game it is none,
    /// and is not put down after a minute.
    pub(super) fn looks_nearer(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.raised_spyglass().is_some())
    }

    /// Java's games are told what changed: also when somebody begins to run, to fly or to look.
    pub(super) fn plugin_zoom_tick(&mut self) {
        let players = &mut self.players;
        self.plugins.nearer.retain(|id| {
            let Some(p) = players.get_mut(id) else { return false };
            let now = (p.zoom.spyglass.is_some(), p.raised_spyglass());
            let before = std::mem::replace(&mut p.zoom.told, now);
            if before != now {
                p.send(Event::Spyglass { other: now.0, raised: now.1 });
                let slots = (0..p.inv.slots.len()).filter(|&i| p.inv.slots[i].id == *SPYGLASS && !p.inv.slots[i].is_empty());
                let of = slots.fold(0, |all, i| all | 1 << i);
                p.inv.dirty |= of;
            }
            let walk = p.walk_for_view();
            if p.zoom.walk != Some(walk) {
                p.zoom.walk = Some(walk);
                p.send_flight();
            }
            p.zoom.times > 1.0 || p.zoom.spyglass.is_some()
        });
    }
}
