//! Watching: somebody leaves their body behind and looks on as a spectator, at a player who is
//! in the game right now (`/watch`) or at a recording (replays.rs). Wherever that takes them,
//! they come back to where they were, as they were; should the server stop meanwhile, that is
//! what is saved of them.
//!
//! They fly about, or look through somebody's eyes. A Java client can do that by itself
//! (`set_camera`); for Bedrock's the camera is flown along (as in plugins' scenes, `game::scene`).

use super::commands::Origin;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::scene::{Curve, Eye, Told};
use crate::game::time::WeatherUpdate;
use crate::world::dim::Dim;

/// Where somebody was before they went to watch.
#[derive(Clone, Copy, Debug)]
pub(in crate::game) struct Back {
    pub dim: Dim,
    /// `Dim::made`: another world may have the place by then.
    pub world: u64,
    pub pos: Pos,
    pub gamemode: u8,
    pub before: Option<u8>,
    pub flying: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::game) enum What {
    /// This player, live.
    Player(i32),
    /// The show with this number.
    Show(u32),
}

#[derive(Clone, Copy, Debug)]
pub(in crate::game) struct Watching {
    pub back: Back,
    pub what: What,
    /// Through whose eyes: a player's id, or that of somebody in the recording.
    pub eyes: Option<i32>,
    /// A Bedrock client's camera is out of its body.
    camera: bool,
}

/// Where eyes are, and which way they look.
pub(super) struct Gaze {
    pub dim: Dim,
    pub feet: Pos,
    pub eye: f64,
}

fn scene(p: &Player, told: Told) {
    p.send(Event::Cmd(Arc::new(CmdEvent::Scene(told))));
}

impl Sim {
    /// Whether anybody watches something. (Looked at for each thing a player does.)
    fn anyone_watches(&self) -> bool {
        self.replays.watchers > 0
    }

    pub(super) fn watching(&self, id: i32) -> Option<Watching> {
        self.players.get(&id)?.watching.as_deref().copied()
    }

    /// Somebody goes to watch: from now on they are a spectator, and it is known where they were.
    pub(super) fn begin_watching(&mut self, id: i32, what: What) -> Result<(), String> {
        self.enter_player(id);
        let Some(p) = self.players.get(&id) else { return Err("You are not here.".into()) };
        if p.dead || p.portal.won_game {
            return Err("You can't watch while you are dead.".into());
        }
        if p.portal.trip.is_some() || p.portal.changing || p.in_scene {
            return Err("Wait a moment and try again.".into());
        }
        // (From one thing to the next: they still go back to where they came from.)
        if p.watching.is_some() {
            self.close_eyes(id);
            if let Some(w) = self.players.get_mut(&id).and_then(|p| p.watching.as_mut()) {
                w.what = what;
            }
            return Ok(());
        }
        self.wake_up(id);
        self.remove_vehicle(id);
        self.set_camera(id, None);
        self.close_screen(id, true);
        let Some(p) = self.players.get(&id) else { return Err("You are not here.".into()) };
        let back = Back { dim: p.snap.dim, world: p.snap.dim.made(), pos: p.snap.pos, gamemode: p.gamemode, before: p.previous_gamemode, flying: p.flying };
        if back.gamemode != 3 && !self.set_gamemode(id, 3) {
            return Err("A plugin does not let you become a spectator.".into());
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.watching = Some(Box::new(Watching { back, what, eyes: None, camera: false }));
            p.refresh_attrs();
            self.replays.watchers += 1;
        }
        Ok(())
    }

    /// They stop watching. `home`: and go back to where they were.
    pub(super) fn end_watching(&mut self, id: i32, home: bool) {
        self.close_eyes(id);
        self.enter_player(id);
        let Some(w) = self.players.get_mut(&id).and_then(|p| p.watching.take()) else { return };
        self.replays.watchers -= 1;
        let b = w.back;
        if home {
            let there = b.dim.there() && b.dim.made() == b.world;
            let (dim, pos) = if there {
                (b.dim, b.pos)
            } else {
                let (to, [x, y, z], yaw, pitch) = self.respawn_in_world();
                (to, Pos { x, y, z, yaw, pitch, on_ground: true })
            };
            if self.players.get(&id).is_some_and(|p| p.snap.dim == dim) {
                self.teleport_ent(id, [pos.x, pos.y, pos.z], Some([pos.yaw, pos.pitch]));
            } else {
                self.change_dimension(id, dim, pos, false);
            }
        }
        self.enter_player(id);
        self.set_gamemode(id, b.gamemode);
        if let Some(p) = self.players.get_mut(&id) {
            p.previous_gamemode = b.before;
            p.end_fall();
            p.refresh_attrs();
            if home && b.flying && p.fly_allowed | matches!(p.gamemode, 1 | 3) {
                p.flying = true;
            }
            p.send_flight();
        }
        self.tick_rate_sync(id);
        self.tell_sky(id);
    }

    /// The time and the weather there are, for somebody who saw others.
    fn tell_sky(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let (rain, thunder) = self.weather_for(p).unwrap_or((0.0, 0.0));
        p.send(Event::Time(Self::time_for(p, self.full_time_sync())));
        p.send(Event::Weather(WeatherUpdate { started: Some(rain > 0.0), rain: Some(rain), thunder: Some(thunder) }));
    }

    /// Everyone comes back. (The server goes on as another process, which knows nothing of this.)
    pub(super) fn end_all_watching(&mut self) {
        let mut all: Vec<i32> = self.players.all().filter(|p| p.watching.is_some()).map(|p| p.snap.id).collect();
        all.sort_unstable();
        all.into_iter().for_each(|id| self.stop_watching(id));
    }

    /// Somebody has seen enough of whatever it is.
    pub(super) fn stop_watching(&mut self, id: i32) {
        if let Some(Watching { what: What::Show(n), .. }) = self.watching(id) {
            self.leave_show(id, n);
        }
        self.end_watching(id, true);
    }

    /// Whether this is what somebody did with their body who only watches: it does nothing.
    pub(super) fn body_is_away(&self, id: i32) -> bool {
        self.anyone_watches() && self.players.get(&id).is_some_and(|p| p.watching.is_some())
    }

    // ---------- eyes ----------

    /// Where the eyes are that a watcher looks through.
    fn gaze(&self, w: &Watching) -> Option<Gaze> {
        let of = w.eyes?;
        match w.what {
            What::Player(_) => {
                let p = self.players.get(&of).filter(|p| !p.dead && !p.body_gone())?;
                Some(Gaze { dim: p.snap.dim, feet: p.snap.pos, eye: p.eye_height() })
            }
            What::Show(n) => self.gaze_in_show(n, of),
        }
    }

    /// Look through somebody's eyes.
    pub(super) fn open_eyes(&mut self, id: i32, of: i32) {
        self.close_eyes(id);
        if let Some(w) = self.players.get_mut(&id).and_then(|p| p.watching.as_mut()) {
            w.eyes = Some(of);
        }
        self.follow(id);
        self.see_through(id);
    }

    /// Their client is told whose eyes these are (again: it has just been told of the body).
    pub(super) fn see_through(&mut self, id: i32) {
        let Some(w) = self.watching(id) else { return };
        let (Some(of), Some(p)) = (w.eyes, self.players.get(&id)) else { return };
        match p.snap.edition {
            // (A body in front of the camera would be all they see.)
            Edition::Bedrock => p.send(Event::PlayersHidden(vec![of])),
            Edition::Java if matches!(w.what, What::Show(_)) => p.send(Event::Cmd(Arc::new(CmdEvent::Camera(of)))),
            Edition::Java => {}
        }
    }

    /// Back to flying about, from where the eyes were.
    pub(super) fn close_eyes(&mut self, id: i32) {
        let Some(w) = self.watching(id) else { return };
        let Some(of) = w.eyes else { return };
        self.enter_player(id);
        if let Some(w) = self.players.get_mut(&id).and_then(|p| p.watching.as_mut()) {
            (w.eyes, w.camera) = (None, false);
        }
        self.set_camera(id, None);
        let Some(p) = self.players.get(&id) else { return };
        match p.snap.edition {
            Edition::Java => {
                if matches!(w.what, What::Show(_)) {
                    p.send(Event::Cmd(Arc::new(CmdEvent::Camera(id))));
                    p.send(Event::Teleport(p.snap.pos));
                }
            }
            Edition::Bedrock => {
                if w.camera {
                    scene(p, Told::End { id: None, eyes: id });
                    p.send(Event::Teleport(p.snap.pos));
                }
                // The body that was in the way.
                match w.what {
                    What::Show(n) => self.show_again(id, n, of),
                    What::Player(_) => {
                        self.take_body_from(of, |p| p.snap.id == id);
                        self.track_players();
                    }
                }
            }
        }
    }

    /// Whoever sneaks flies about again.
    pub(super) fn watcher_sneaks(&mut self, id: i32) {
        if self.body_is_away(id) && self.watching(id).is_some_and(|w| w.eyes.is_some()) {
            self.close_eyes(id);
            self.send_to(Origin::Player(id), Text::plain("You fly about now.").color("gray"));
        }
    }

    /// Every tick, after all levels and shows: watchers go along with those they look at.
    pub(super) fn tick_watchers(&mut self) {
        if !self.anyone_watches() {
            return;
        }
        let mut all: Vec<i32> = self.players.all().filter(|p| p.watching.is_some()).map(|p| p.snap.id).collect();
        all.sort_unstable();
        for id in all {
            let Some(w) = self.watching(id) else { continue };
            // (A command or a plugin has them do something else.)
            if self.players.get(&id).is_some_and(|p| p.gamemode != 3 || p.dead) {
                if let What::Show(n) = w.what {
                    self.leave_show(id, n);
                }
                self.end_watching(id, matches!(w.what, What::Show(_)));
                continue;
            }
            if let What::Player(of) = w.what
                && !self.players.contains_key(&of)
            {
                self.stop_watching(id);
                self.send_to(Origin::Player(id), Text::plain("The player you watched has left. You are back where you were.").color("yellow"));
                continue;
            }
            if w.eyes.is_some() {
                self.follow(id);
            }
        }
    }

    /// The watcher is where the eyes are.
    fn follow(&mut self, id: i32) {
        let Some(w) = self.watching(id) else { return };
        // (Nobody to be seen for now, as after a death: they stay where they are.)
        let Some(g) = self.gaze(&w) else { return };
        self.enter_player(id);
        let Some(p) = self.players.get(&id) else { return };
        let bedrock = p.snap.edition == Edition::Bedrock;
        if p.snap.dim != g.dim {
            if p.portal.trip.is_some() {
                return;
            }
            self.set_camera(id, None);
            if let Some(w) = self.players.get_mut(&id).and_then(|p| p.watching.as_mut()) {
                w.camera = false;
            }
            self.change_dimension(id, g.dim, g.feet, false);
            if let What::Show(n) = w.what {
                self.arrive_in_show(id, n);
            }
            self.see_through(id);
        }
        if !bedrock && let (What::Player(_), Some(of)) = (w.what, w.eyes) {
            return self.set_camera(id, Some(of));
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let at = p.snap.pos;
        if !bedrock {
            if at != g.feet {
                p.snap.pos = g.feet;
                p.moved = true;
                p.send(Event::Cmd(Arc::new(CmdEvent::ViewPos(g.feet))));
                self.any_moved = true;
            }
            return;
        }
        let eye = Eye { pos: [g.feet.x, g.feet.y + g.eye, g.feet.z], yaw: g.feet.yaw, pitch: g.feet.pitch };
        let first = p.watching.as_mut().is_some_and(|w| !std::mem::replace(&mut w.camera, true));
        scene(p, if first { Told::Cut { id: 0, eye, before: None } } else { Told::Fly { to: eye, ticks: 2, curve: Curve::Linear } });
        // Their own body only has to stay near enough for the land around to be there.
        let far = (at.x - g.feet.x).powi(2) + (at.y - g.feet.y).powi(2) + (at.z - g.feet.z).powi(2);
        if first || far > 64.0 {
            self.teleport_ent(id, [g.feet.x, g.feet.y, g.feet.z], Some([g.feet.yaw, g.feet.pitch]));
        }
    }

    // ---------- /watch ----------

    /// `/watch <player>`, `/watch stop`.
    pub(super) fn cmd_watch(&mut self, id: i32, args: &[&str]) -> Vec<Text> {
        let red = |s: &str| vec![Text::plain(s).color("red")];
        match args {
            [] if self.watching(id).is_none() => {
                let mut names: Vec<String> = self.players.online().into_iter().filter(|p| p.snap.id != id && p.watching.is_none()).map(|p| p.snap.name.to_string()).collect();
                names.truncate(30);
                if names.is_empty() {
                    return red("Nobody else is here to be watched.");
                }
                let rows = names.into_iter().map(|n| (n.clone(), format!("watch {n}"))).collect();
                self.show_buttons(id, "Watch a player", "You see what they see, and come back to where you are now.", rows);
                Vec::new()
            }
            [] | ["stop"] => match self.watching(id) {
                Some(_) => {
                    self.stop_watching(id);
                    vec![Text::plain("You are back where you were.")]
                }
                None => red("You are not watching anybody."),
            },
            // (Names on Bedrock may have spaces.)
            name => {
                let name = name.join(" ");
                let Some(of) = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(&name)).map(|p| p.snap.id) else {
                    return red(&format!("{name} is not here."));
                };
                if of == id {
                    return red("You can't watch yourself.");
                }
                if self.players.get(&of).is_some_and(|p| p.watching.is_some()) {
                    return red(&format!("{name} is watching something."));
                }
                if let Some(Watching { what: What::Show(_), .. }) = self.watching(id) {
                    self.stop_watching(id);
                }
                if let Err(e) = self.begin_watching(id, What::Player(of)) {
                    return red(&e);
                }
                self.open_eyes(id, of);
                let name = self.players.get(&of).map_or(name, |p| p.snap.name.to_string());
                vec![Text::plain(format!("You see what {name} sees. Sneak to fly about, ")).append(Text::plain("/watch stop").color("aqua").run_on_click("/watch stop")).append(Text::plain(" to go back."))]
            }
        }
    }
}
