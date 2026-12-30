//! Scenes that plugins show a player (plugin API 0.89, `game::scene`): the camera's way, a tick at
//! a time, what the player's client hears of it, and what their body may do meanwhile: nothing.

use super::plugins::{api_loc, game_dim};
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::scene::{Change, Curve, Eye, Fade, STRENGTHS, Scene, Shot, Told};
use crate::plugin::{self as pl, content, pictures};

/// The most shots of one call, and the longest of them: an hour.
const MOST: usize = 256;
const LONGEST: u32 = 72_000;

fn curve(e: pl::Ease) -> Curve {
    match e {
        pl::Ease::Linear => Curve::Linear,
        pl::Ease::SpeedUp => Curve::SpeedUp,
        pl::Ease::SlowDown => Curve::SlowDown,
        pl::Ease::Smooth => Curve::Smooth,
    }
}

fn tell(p: &Player, told: Told) {
    p.send(Event::Cmd(Arc::new(CmdEvent::Scene(told))));
}

/// A Java client draws the colour as a boss bar's title.
fn tell_fade(p: &Player, op: BossOp) {
    p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: pictures::FADE, op })));
}

/// The shots of a call, if they can be shown in the level `dim`.
fn shots_of(shots: &[pl::CameraShot], dim: Dim) -> Result<Vec<Shot>, String> {
    if shots.is_empty() || shots.len() > MOST {
        return Err(format!("a scene has 1 to {MOST} shots at a time, not {}", shots.len()));
    }
    let one = |(i, s): (usize, &pl::CameraShot)| {
        let at = &s.at;
        if game_dim(at.dimension) != dim {
            return Err(format!("shot {} is in another dimension than the player", i + 1));
        }
        if ![at.x, at.y, at.z].iter().all(|v| v.abs() < 3.0e7) || !at.yaw.is_finite() || !at.pitch.is_finite() {
            return Err(format!("shot {} is nowhere", i + 1));
        }
        if s.ticks > LONGEST || s.stay > LONGEST {
            return Err(format!("shot {} takes more than an hour", i + 1));
        }
        let eye = Eye { pos: [at.x, at.y, at.z], yaw: mob::wrap_degrees(at.yaw), pitch: at.pitch.clamp(-90.0, 90.0) };
        Ok(Shot { eye, ticks: s.ticks, curve: curve(s.ease), stay: s.stay })
    };
    shots.iter().enumerate().map(one).collect()
}

impl Sim {
    pub(super) fn plug_move_camera(&mut self, plugin: &str, id: i32, shots: &[pl::CameraShot]) -> Result<(), String> {
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        if p.dead {
            return Err("the player is dead".into());
        }
        let shots = shots_of(shots, p.snap.dim)?;
        if let Some(scene) = self.plugins.screens.scenes.get_mut(&id).filter(|s| s.dim == p.snap.dim) {
            scene.go_on(plugin, shots);
            return Ok(());
        }
        let at = p.snap.pos;
        let eye = Eye { pos: [at.x, at.y + p.eye_height(), at.z], yaw: at.yaw, pitch: at.pitch };
        self.plugins.screens.scenes.insert(id, Scene::new(plugin, p.snap.dim, eye, shots));
        p.in_scene = true;
        p.refresh_attrs();
        p.send_flight();
        // What they were doing with their hands.
        if p.dig.take().is_some() | p.late_dig.take().is_some() {
            self.broadcast(Event::BreakProgress { by: id, x: 0, y: 0, z: 0, stage: -1, ticks: 0 });
        }
        self.cease_using(id);
        Ok(())
    }

    pub(super) fn plug_release_camera(&mut self, plugin: &str, id: i32) {
        if self.plugins.screens.scenes.get(&id).is_some_and(|s| s.plugin == plugin)
            && let Some(scene) = self.plugins.screens.scenes.remove(&id)
        {
            self.scene_over(id, &scene);
        }
    }

    pub(super) fn plug_camera(&self, id: i32) -> Option<pl::Location> {
        let s = self.plugins.screens.scenes.get(&id)?;
        let Eye { pos: [x, y, z], yaw, pitch } = s.eye;
        Some(api_loc(Pos { x, y, z, yaw: mob::wrap_degrees(yaw), pitch, on_ground: false }, s.dim))
    }

    /// The player gets their own eyes back.
    fn scene_over(&mut self, id: i32, scene: &Scene) {
        let eyes = self.cmd.cameras.get(&id).copied().unwrap_or(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.in_scene = false;
        p.refresh_attrs();
        tell(p, Told::End { id: scene.camera, eyes });
        p.send_flight();
        // A Java client went on turning their head with the mouse, and says so from now on.
        if p.snap.edition == Edition::Java && p.vehicle.is_none() && !p.dead && p.snap.dim == scene.dim {
            p.send(Event::Teleport(p.snap.pos));
        }
    }

    pub(super) fn plug_fade(&mut self, id: i32, color: u32, [fade_in, stay, fade_out]: [u32; 3]) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let java = p.snap.edition == Edition::Java;
        if java && !(p.has_pack && content::get().is_some_and(|c| c.pictures)) {
            return false;
        }
        let fade = Fade { color: color & 0xff_ffff, fade_in, stay, fade_out, done: 0 };
        if !java {
            p.send(Event::Cmd(Arc::new(CmdEvent::Fade(fade))));
        }
        let fades = &mut self.plugins.screens.fades;
        match fade.strength() {
            Some(s) => {
                let text = pictures::fade(fade.color, s);
                let first = fades.insert(id, fade).is_none();
                if java {
                    tell_fade(
                        p,
                        if first { BossOp::Add { name: text, progress: 0.0, color: pictures::BLANK_BAR, style: 0, flags: 0 } } else { BossOp::Name(text) },
                    );
                }
            }
            None => {
                if fades.remove(&id).is_some() && java {
                    tell_fade(p, BossOp::Remove);
                }
            }
        }
        true
    }

    /// The plugins stop: every player sees again what there is to see.
    pub(super) fn plugin_scenes_gone(&mut self, sc: &mut pl::Screens) {
        for (id, scene) in std::mem::take(&mut sc.scenes) {
            self.scene_over(id, &scene);
        }
        for id in std::mem::take(&mut sc.fades).into_keys() {
            self.fade_gone(id);
        }
    }

    /// There is no colour over a player's screen any more.
    pub(super) fn end_fade(&mut self, id: i32) {
        if self.plugins.screens.fades.remove(&id).is_some() {
            self.fade_gone(id);
        }
    }

    fn fade_gone(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        match p.snap.edition {
            Edition::Java => tell_fade(p, BossOp::Remove),
            Edition::Bedrock => p.send(Event::Cmd(Arc::new(CmdEvent::Fade(Fade { color: 0, fade_in: 0, stay: 0, fade_out: 0, done: 0 })))),
        }
    }

    /// Every tick, once for all levels.
    pub(super) fn tick_plugin_scenes(&mut self) {
        if !self.plugins.screens.scenes.is_empty() {
            self.tick_cameras_of_plugins();
        }
        if self.plugins.screens.fades.is_empty() {
            return;
        }
        let mut fades = std::mem::take(&mut self.plugins.screens.fades);
        fades.retain(|id, f| {
            let Some(p) = self.players.get(id) else { return false };
            let was = f.strength();
            f.done += 1;
            let now = f.strength();
            if p.snap.edition == Edition::Java && now != was {
                tell_fade(p, now.map_or(BossOp::Remove, |s| BossOp::Name(pictures::fade(f.color, s))));
            }
            now.is_some()
        });
        self.plugins.screens.fades = fades;
    }

    fn tick_cameras_of_plugins(&mut self) {
        let mut scenes = std::mem::take(&mut self.plugins.screens.scenes);
        // (In the order of the players' ids.)
        scenes.retain(|id, scene| {
            let Some(p) = self.players.get(id) else { return false };
            if p.dead || p.snap.dim != scene.dim {
                self.scene_over(*id, scene);
                return false;
            }
            let java = p.snap.edition == Edition::Java;
            match scene.tick() {
                Change::Cut => {
                    // A client looks through a new entity from its first moment on, without a
                    // flight from where the last one was.
                    let new = self.alloc_id();
                    let before = scene.camera.replace(new);
                    if let Some(p) = self.players.get(id) {
                        tell(p, Told::Cut { id: new, eye: scene.eye, before });
                    }
                }
                Change::Off { to, ticks, curve } if !java => tell(p, Told::Fly { to, ticks, curve }),
                Change::Off { .. } | Change::On if java => {
                    if let Some(id) = scene.camera {
                        tell(p, Told::Move { id, eye: scene.eye });
                    }
                }
                _ => {}
            }
            true
        });
        self.plugins.screens.scenes = scenes;
    }

    /// Whether a player in a scene did this with their body: it does nothing. Their client is told
    /// what is there instead of what it thinks it did.
    pub(super) fn only_watches(&mut self, msg: &ToGame) -> bool {
        if self.plugins.screens.scenes.is_empty() && self.replays.watchers == 0 {
            return false;
        }
        let watches = |s: &Sim, id: &i32| s.players.get(id).is_some_and(|p| p.in_scene || p.watching.is_some());
        let near = |s: &Sim, id: &i32, [x, y, z]: [i32; 3]| s.players.get(id).is_some_and(|p| in_reach(p, x, y, z, 1.0));
        match msg {
            ToGame::Dig { id, x, y, z, seq, .. } if watches(self, id) => {
                if near(self, id, [*x, *y, *z]) {
                    self.resend_block(*id, [*x, *y, *z]);
                }
                self.ack(*id, *seq);
                true
            }
            ToGame::UseItemOn { id, x, y, z, face, seq, .. } if watches(self, id) => {
                if near(self, id, [*x, *y, *z]) {
                    self.resend_block(*id, [*x, *y, *z]);
                    self.resend_block(*id, commands::face_step([*x, *y, *z], *face));
                }
                self.ack(*id, *seq);
                true
            }
            ToGame::UseItem { id, seq, .. } if watches(self, id) => {
                self.ack(*id, *seq);
                true
            }
            // (The client has taken it out of the hand already.)
            ToGame::DropHeld { id, .. } | ToGame::DropFrom { id, .. } if watches(self, id) => {
                self.resync(*id);
                true
            }
            ToGame::Attack { id, .. }
            | ToGame::InteractEntity { id, .. }
            | ToGame::Stab { id }
            | ToGame::Swing { id, .. }
            | ToGame::Flying { id, .. }
            | ToGame::Glide { id, .. } => watches(self, id),
            _ => false,
        }
    }
}

/// The strongest a colour over the screen gets.
const _: () = assert!(STRENGTHS == pictures::FADES);
