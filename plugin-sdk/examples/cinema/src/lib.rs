//! Scenes: flights of a player's camera along places that somebody chose in the game.
//!
//! - `/scene add <scene> [<flight> [<stay>]]` adds the place where you stand, and the way you look,
//!   to a scene: the camera flies there in the first time (`4s`, `90t`) and stays for the second.
//! - `/scene play <scene> [<who>]` shows it. Whoever watches can sneak to leave.
//! - `/scene remove <scene>` forgets it, and `/scene list` tells which there are.
//!
//! They are for operators, or whom the owner gives `cinema.edit`. Another plugin can have a scene
//! shown with `server::run_command("scene play intro Alex")`.
//!
//! The screen goes dark before a scene and after it, so nobody sees the camera leave and come back.

use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::BTreeMap;

/// The list of names the commands complete.
const SCENES: &str = "scenes";
const BLACK: u32 = 0;
/// Ticks until the screen is dark, and until it is clear again.
const DARK: u32 = 12;
/// A game has only the land round its player: further away there is nothing to see.
const FURTHEST: f64 = 160.0;

/// Where somebody is in a scene.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Their screen goes dark, and the scene begins.
    Before,
    During,
    /// It goes dark again, and they get their eyes back.
    After,
}

struct Watcher {
    shots: Vec<CameraShot>,
    name: String,
    part: Part,
    timer: u32,
}

struct Cinema {
    /// By the players' ids.
    watchers: BTreeMap<i32, Watcher>,
}

fn key(name: &str) -> String {
    format!("scene.{}", name.to_lowercase())
}

fn names() -> Vec<String> {
    storage::keys("scene.").into_iter().map(|k| k["scene.".len()..].to_string()).collect()
}

fn tell_names() -> Result<(), String> {
    server::set_command_names(SCENES, &names())
}

/// A shot as a line of the storage.
fn line(s: &CameraShot) -> String {
    let at = &s.at;
    format!("{} {} {} {} {} {} {} {}", at.dimension.id(), at.x, at.y, at.z, at.yaw, at.pitch, s.ticks, s.stay)
}

fn shot(line: &str) -> Option<CameraShot> {
    let words: Vec<&str> = line.split(' ').collect();
    let n = |i: usize| words.get(i)?.parse::<f64>().ok();
    let at = Location { yaw: n(4)? as f32, pitch: n(5)? as f32, ..Location::in_dimension(Dimension::named(words[0])?, n(1)?, n(2)?, n(3)?) };
    Some(CameraShot::fly(&at, n(6)? as u32).stay(n(7)? as u32))
}

fn scene(name: &str) -> Option<Vec<CameraShot>> {
    storage::get(&key(name))?.lines().map(shot).collect()
}

fn add(p: &Player, name: &str, given: &Given) -> Result<String, String> {
    let ticks = |part: &str, or: i32| given.whole(part).unwrap_or(or).clamp(0, 72_000) as u32;
    // Their eyes, not their feet.
    let at = p.location.offset(0.0, 1.62, 0.0);
    let shot = CameraShot::fly(&at, ticks("flight", 60)).stay(ticks("stay", 0));
    let mut lines = storage::get(&key(name)).map_or_else(Vec::new, |s| s.lines().map(str::to_string).collect());
    lines.push(line(&shot));
    if lines.len() > 256 {
        return Err("A scene has at most 256 places".into());
    }
    storage::set(&key(name), lines.join("\n"))?;
    tell_names()?;
    Ok(format!("Place {} of the scene {name}", lines.len()))
}

impl Cinema {
    fn play(&mut self, p: &Player, name: &str, shots: &[CameraShot]) -> Result<(), String> {
        let first = shots.first().ok_or("There is nothing in this scene")?;
        if p.location.distance(&first.at) > FURTHEST {
            return Err(format!("{} is too far away from it to see it", p.name));
        }
        if self.watchers.contains_key(&p.id) {
            return Err(format!("{} watches a scene already", p.name));
        }
        // The first place is where it begins: nothing flies there.
        let mut shots = shots.to_vec();
        shots[0].ticks = 0;
        p.fade_screen(BLACK, DARK, 100, DARK);
        let timer = server::schedule(DARK, 0);
        self.watchers.insert(p.id, Watcher { shots, name: name.to_string(), part: Part::Before, timer });
        Ok(())
    }

    /// The next part of a scene, and when the one after it comes.
    fn go_on(&mut self, id: i32) {
        let Some(w) = self.watchers.get_mut(&id) else { return };
        let Some(p) = server::get_player(id) else {
            self.watchers.remove(&id);
            return;
        };
        let wait = match w.part {
            Part::Before if p.move_camera(&w.shots).is_ok() => {
                p.fade_screen(BLACK, 0, 2, DARK);
                p.send_title("", &w.name);
                p.send_action_bar("Sneak to leave");
                w.part = Part::During;
                w.shots.iter().map(|s| s.ticks + s.stay).sum::<u32>().max(40)
            }
            Part::During => {
                p.fade_screen(BLACK, DARK, 4, DARK);
                w.part = Part::After;
                DARK
            }
            // (Or they died on the way into it.)
            Part::Before | Part::After => {
                p.release_camera();
                self.watchers.remove(&id);
                return;
            }
        };
        w.timer = server::schedule(wait, 0);
    }
}

impl Plugin for Cinema {
    fn content() -> Content {
        // The pack that draws pictures for Java players also draws the dark.
        Content::new().pictures()
    }

    fn enable() -> Result<Self, String> {
        let named = |word: &str| [part::word(word), part::name("scene", SCENES)];
        Command::new("scene")
            .description("Scenes: flights of the camera")
            .op_level(2)
            .permission("cinema.edit")
            .form(named("add"))
            .form(named("add").into_iter().chain([part::time("flight")]))
            .form(named("add").into_iter().chain([part::time("flight"), part::time("stay")]))
            .form(named("play"))
            .form(named("play").into_iter().chain([part::players("who")]))
            .form(named("remove"))
            .form([part::word("list")])
            .register()?;
        tell_names()?;
        Ok(Cinema { watchers: BTreeMap::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        let name = given.text("scene").unwrap_or_default();
        let said = if given.has("add") {
            sender.player().ok_or("Stand where the camera is to be".to_string()).and_then(|p| add(p, name, &given))
        } else if given.has("remove") {
            if storage::get(&key(name)).is_none() {
                Err(format!("There is no scene called {name}"))
            } else {
                storage::delete(&key(name));
                tell_names().map(|()| format!("The scene {name} is gone"))
            }
        } else if given.has("list") {
            Ok(format!("Scenes: {}", names().join(", ")))
        } else {
            let who = if given.has("who") { given.players("who") } else { sender.player().cloned().into_iter().collect() };
            match scene(name) {
                None => Err(format!("There is no scene called {name}")),
                Some(_) if who.is_empty() => Err("Say who is to see it".into()),
                Some(shots) => who.iter().try_for_each(|p| self.play(p, name, &shots)).map(|()| format!("{} see {name}", who.len())),
            }
        };
        match said {
            Ok(s) => server::reply(&s),
            Err(s) => server::refuse(&s),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if let Some(id) = self.watchers.iter().find(|(_, w)| w.timer == task).map(|(id, _)| *id) {
            self.go_on(id);
        }
        Outcome::Allow
    }

    fn on_toggle_sneak(&mut self, player: Player, sneaking: bool) -> Outcome {
        if sneaking && self.watchers.get(&player.id).is_some_and(|w| w.part == Part::During) {
            server::cancel_task(self.watchers[&player.id].timer);
            self.go_on(player.id);
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        if let Some(w) = self.watchers.remove(&player.id) {
            server::cancel_task(w.timer);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Cinema);
