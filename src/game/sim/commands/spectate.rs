//! `/spectate` (vanilla `SpectateCommand`) and spectator cameras (vanilla
//! `ServerPlayer.setCamera`): the player sees through the target and follows it until they
//! sneak, leave spectator mode, or the target goes away.

use super::*;
use crate::game::command_out::CmdEvent;

impl Sim {
    pub(super) fn cmd_spectate(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = if a.has("target") { Some(self.arg_entity(a, "target", src)?) } else { None };
        let player = if a.has("player") { self.arg_player(a, "player", src)? } else { self.source_player(src)? };
        if Some(player) == target {
            return Err(CmdError::key("commands.spectate.self"));
        }
        if self.players.get(&player).map(|p| p.gamemode) != Some(3) {
            return Err(CmdError::tr("commands.spectate.not_spectator", vec![self.display_name(player)]));
        }
        if let Some(t) = target {
            if self.in_ent_level(t, |s| s.mob(t).is_some_and(|m| m.t.tracking == 0)) {
                return Err(CmdError::tr("commands.spectate.cannot_spectate", vec![self.display_name(t)]));
            }
        }
        self.set_camera(player, target);
        match target {
            Some(t) => {
                let n = self.display_name(t);
                ok!(self, src, Text::tr("commands.spectate.success.started", vec![n]), false);
            }
            None => ok!(self, src, Text::key("commands.spectate.success.stopped"), false),
        }
        Ok(1)
    }

    /// Vanilla `setCamera`: look through `target` (None: the player's own eyes again).
    pub(in crate::game::sim) fn set_camera(&mut self, player: i32, target: Option<i32>) {
        let old = self.cmd.cameras.get(&player).copied();
        if old == target {
            return;
        }
        match target {
            Some(t) => self.cmd.cameras.insert(player, t),
            None => self.cmd.cameras.remove(&player),
        };
        let cam = target.unwrap_or(player);
        if let Some(e) = self.ent(cam) {
            let (pos, rot) = (e.pos, self.players.get(&player).map(|p| [p.snap.pos.yaw, p.snap.pos.pitch]));
            self.teleport_ent(player, pos, rot);
        }
        self.cmd.cameras_due.retain(|&p| p != player);
        // A client passes over a camera it does not know: one summoned just now, or far away.
        if target.is_some_and(|t| self.players.get(&t).is_none() && !self.knows_of(player, t)) {
            self.cmd.cameras_due.push(player);
        } else {
            self.tell_camera(player, cam);
        }
    }

    fn tell_camera(&self, player: i32, cam: i32) {
        // (A plugin's scene goes on, and leaves them with this camera.)
        if let Some(p) = self.players.get(&player).filter(|p| !p.in_scene) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Camera(cam))));
        }
    }

    /// Whether a player has been shown this mob or thing.
    fn knows_of(&self, player: i32, id: i32) -> bool {
        [&self.mobs.seen, &self.mobs.seen_entities].iter().any(|s| s.get(&player).is_some_and(|s| s.binary_search(&id).is_ok()))
    }

    /// Players have just been shown what is new around them: those who were to look through
    /// some of it do so now.
    pub(in crate::game::sim) fn cameras_at_sight(&mut self) {
        // (While somebody has a camera, levels do not tick side by side.)
        if self.knows().is_some() || self.cmd.cameras_due.is_empty() {
            return;
        }
        let mut due = std::mem::take(&mut self.cmd.cameras_due);
        due.retain(|&player| match self.cmd.cameras.get(&player) {
            Some(&t) if self.knows_of(player, t) => {
                self.tell_camera(player, t);
                false
            }
            still => still.is_some(),
        });
        self.cmd.cameras_due = due;
    }

    /// Vanilla `ServerPlayer.tick`: spectators follow their camera; it lets go when the
    /// target is gone.
    pub(in crate::game::sim) fn tick_cameras(&mut self) {
        // (While somebody has one, levels do not tick side by side.)
        if self.knows().is_some() || self.cmd.cameras.is_empty() {
            return;
        }
        let list: Vec<(i32, i32)> = self.cmd.cameras.iter().map(|(&p, &t)| (p, t)).collect();
        for (player, target) in list {
            // Cameras tick with their player's level.
            if self.players.get(&player).is_none_or(|p| p.snap.dim != self.dim()) {
                continue;
            }
            let removed = self.mobs.list.get(&target).is_some_and(|m| m.removed);
            let alive = self.ent(target).filter(|e| e.alive && !removed);
            let Some(e) = alive else {
                self.set_camera(player, None);
                continue;
            };
            let Some(p) = self.players.get_mut(&player) else { continue };
            let mut np = p.snap.pos;
            if [np.x, np.y, np.z] == e.pos && [np.yaw, np.pitch] == e.rot {
                continue;
            }
            np.x = e.pos[0];
            np.y = e.pos[1];
            np.z = e.pos[2];
            np.yaw = e.rot[0];
            np.pitch = e.rot[1];
            p.snap.pos = np;
            p.moved = true;
            p.send(Event::Cmd(Arc::new(CmdEvent::ViewPos(np))));
            self.any_moved = true;
        }
    }

    /// The player pressed or let go of sneak: spectators stop spectating.
    pub(in crate::game::sim) fn player_sneak(&mut self, id: i32, sneaking: bool) {
        if sneaking {
            self.watcher_sneaks(id);
        }
        if sneaking && self.cmd.cameras.contains_key(&id) {
            self.set_camera(id, None);
        }
    }

    /// A player left: nobody keeps spectating them, and their own camera goes.
    pub(in crate::game::sim) fn cameras_forget(&mut self, id: i32) {
        self.cmd.cameras.remove(&id);
        let watchers: Vec<i32> = self.cmd.cameras.iter().filter(|e| *e.1 == id).map(|e| *e.0).collect();
        for p in watchers {
            self.set_camera(p, None);
        }
    }
}
