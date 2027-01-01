//! Scenes: a player sees through a camera that a plugin flies from shot to shot
//! (`server.move-camera`), and a colour over their whole screen (`server.fade-screen`).
//!
//! Here is where the camera is at each tick, the same for both editions. A Bedrock client flies
//! the camera itself once it is told where to, how long and by which curve; a Java client looks
//! through an entity that the server moves every tick (`java::conn::scene`).

use super::mob::wrap_degrees;
use crate::world::dim::Dim;
use std::collections::VecDeque;
use std::f64::consts::{FRAC_PI_2, PI};

/// Where a camera is and which way it looks.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Eye {
    pub pos: [f64; 3],
    /// Not kept within a half turn either way: a flight's end is less than half a turn from its
    /// start, so that a client which only goes from one number to the other turns the short way.
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Curve {
    Linear,
    SpeedUp,
    SlowDown,
    Smooth,
}

impl Curve {
    /// How much of the way is done at `t` of the time (Bedrock's sine curves).
    fn at(self, t: f64) -> f64 {
        match self {
            Curve::Linear => t,
            Curve::SpeedUp => 1.0 - (t * FRAC_PI_2).cos(),
            Curve::SlowDown => (t * FRAC_PI_2).sin(),
            Curve::Smooth => (1.0 - (t * PI).cos()) / 2.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shot {
    pub eye: Eye,
    pub ticks: u32,
    pub curve: Curve,
    pub stay: u32,
}

struct Flight {
    from: Eye,
    to: Eye,
    curve: Curve,
    ticks: u32,
    done: u32,
}

/// A player's camera while a plugin has it.
pub struct Scene {
    pub plugin: String,
    pub dim: Dim,
    /// Where it is now.
    pub eye: Eye,
    /// The entity a Java client looks through.
    pub camera: Option<i32>,
    begun: bool,
    flight: Option<Flight>,
    /// Ticks until the next shot.
    stay: u32,
    shots: VecDeque<Shot>,
}

/// What a tick did to a camera.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    /// It stays where it was.
    None,
    /// It is somewhere else at once.
    Cut,
    /// It sets out, and is a tick on its way.
    Off { to: Eye, ticks: u32, curve: Curve },
    /// It is another tick on its way.
    On,
}

impl Scene {
    /// A scene that begins at the player's `eye`s.
    pub fn new(plugin: &str, dim: Dim, eye: Eye, shots: Vec<Shot>) -> Scene {
        Scene { plugin: plugin.into(), dim, eye, camera: None, begun: false, flight: None, stay: 0, shots: shots.into() }
    }

    /// These shots now, from where the camera is.
    pub fn go_on(&mut self, plugin: &str, shots: Vec<Shot>) {
        self.plugin = plugin.into();
        (self.flight, self.stay, self.shots) = (None, 0, shots.into());
    }

    pub fn tick(&mut self) -> Change {
        // Its first flight is from the player's eyes, where the client has to put it first.
        if !std::mem::replace(&mut self.begun, true) && self.shots.front().is_some_and(|s| s.ticks > 0) {
            return Change::Cut;
        }
        let mut off = None;
        if self.flight.is_none() {
            if self.stay > 0 {
                self.stay -= 1;
                return Change::None;
            }
            let Some(s) = self.shots.pop_front() else { return Change::None };
            if s.ticks == 0 {
                // (This tick is the first that it is there.)
                (self.eye, self.stay) = (s.eye, s.stay.saturating_sub(1));
                return Change::Cut;
            }
            let to = Eye { yaw: self.eye.yaw + wrap_degrees(s.eye.yaw - self.eye.yaw), ..s.eye };
            self.stay = s.stay;
            self.flight = Some(Flight { from: self.eye, to, curve: s.curve, ticks: s.ticks, done: 0 });
            off = Some(Change::Off { to, ticks: s.ticks, curve: s.curve });
        }
        let Some(f) = &mut self.flight else { return Change::None };
        f.done += 1;
        if f.done >= f.ticks {
            self.eye = f.to;
            self.flight = None;
        } else {
            let part = f.curve.at(f.done as f64 / f.ticks as f64);
            let turn = |a: f32, b: f32| a + (b - a) * part as f32;
            self.eye = Eye {
                pos: std::array::from_fn(|i| f.from.pos[i] + (f.to.pos[i] - f.from.pos[i]) * part),
                yaw: turn(f.from.yaw, f.to.yaw),
                pitch: turn(f.from.pitch, f.to.pitch),
            };
        }
        off.unwrap_or(Change::On)
    }
}

/// What a client is told of its camera (`CmdEvent::Scene`).
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Told {
    /// The camera is here at once: `id` is a new entity for it (Java), in place of `before`.
    Cut { id: i32, eye: Eye, before: Option<i32> },
    /// Java's is here now.
    Move { id: i32, eye: Eye },
    /// Bedrock's flies there.
    Fly { to: Eye, ticks: u32, curve: Curve },
    /// The scene is over: they see through `eyes`, their own or those they look through as a
    /// spectator.
    End { id: Option<i32>, eyes: i32 },
}

/// A colour that comes over a player's screen, stays and goes.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Fade {
    pub color: u32,
    pub fade_in: u32,
    pub stay: u32,
    pub fade_out: u32,
    /// How many ticks it has been there.
    pub done: u32,
}

/// How many strengths a colour over the screen has.
pub const STRENGTHS: u32 = 32;

impl Fade {
    /// How strong the colour is in this tick, 0 to `STRENGTHS`. None: it is over.
    pub fn strength(&self) -> Option<u32> {
        let part = |done: u32, of: u32| ((done as u64 * STRENGTHS as u64).div_ceil(of as u64)) as u32;
        let t = self.done;
        let Some(t) = t.checked_sub(self.fade_in) else { return Some(part(t + 1, self.fade_in)) };
        let Some(t) = t.checked_sub(self.stay) else { return Some(STRENGTHS) };
        (t < self.fade_out).then(|| part(self.fade_out - t - 1, self.fade_out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye(x: f64, yaw: f32) -> Eye {
        Eye { pos: [x, 70.0, -8.0], yaw, pitch: 0.0 }
    }

    fn shot(x: f64, yaw: f32, ticks: u32, curve: Curve, stay: u32) -> Shot {
        Shot { eye: eye(x, yaw), ticks, curve, stay }
    }

    #[test]
    fn a_camera_goes_from_shot_to_shot() {
        let shots = vec![shot(10.0, 90.0, 4, Curve::Linear, 2), shot(50.0, 0.0, 0, Curve::Linear, 3), shot(60.0, 0.0, 2, Curve::Smooth, 0)];
        let mut s = Scene::new("tour", Dim::Overworld, eye(2.0, 90.0), shots);
        let mut run = |n: usize| (0..n).map(|_| (s.tick(), s.eye.pos[0])).collect::<Vec<_>>();
        // From the player's eyes, where it stands for a tick.
        assert_eq!(run(1), [(Change::Cut, 2.0)]);
        let off = Change::Off { to: eye(10.0, 90.0), ticks: 4, curve: Curve::Linear };
        assert_eq!(run(4), [(off, 4.0), (Change::On, 6.0), (Change::On, 8.0), (Change::On, 10.0)]);
        assert_eq!(run(2), [(Change::None, 10.0); 2]);
        assert_eq!(run(3), [(Change::Cut, 50.0), (Change::None, 50.0), (Change::None, 50.0)]);
        let off = Change::Off { to: eye(60.0, 0.0), ticks: 2, curve: Curve::Smooth };
        let there = run(4);
        assert_eq!((there[0].0, there[1], there[2], there[3]), (off, (Change::On, 60.0), (Change::None, 60.0), (Change::None, 60.0)));
        assert!((there[0].1 - 55.0).abs() < 1e-9);
        // Sent on from where it is, by a plugin that thought of something else.
        s.go_on("tour", vec![shot(80.0, 0.0, 2, Curve::Linear, 0)]);
        assert_eq!((s.tick(), s.eye.pos[0]), (Change::Off { to: eye(80.0, 0.0), ticks: 2, curve: Curve::Linear }, 70.0));
        s.go_on("tour", vec![shot(70.0, 0.0, 0, Curve::Linear, 0)]);
        assert_eq!((s.tick(), s.tick(), s.eye.pos[0]), (Change::Cut, Change::None, 70.0));
        // One that begins somewhere else is there at once.
        let mut s = Scene::new("tour", Dim::Overworld, eye(2.0, 90.0), vec![shot(9.0, 0.0, 0, Curve::Linear, 0)]);
        assert_eq!((s.tick(), s.eye.pos[0], s.tick()), (Change::Cut, 9.0, Change::None));
    }

    #[test]
    fn it_turns_the_short_way() {
        let mut s = Scene::new("tour", Dim::Overworld, eye(0.0, 170.0), vec![shot(0.0, -170.0, 2, Curve::Linear, 0), shot(0.0, 100.0, 1, Curve::Linear, 0)]);
        s.tick();
        s.tick();
        assert_eq!(s.eye.yaw, 180.0);
        s.tick();
        assert_eq!(s.eye.yaw, 190.0);
        s.tick();
        assert_eq!(s.eye.yaw, 100.0);
    }

    #[test]
    fn curves_begin_and_end_where_they_should() {
        for c in [Curve::Linear, Curve::SpeedUp, Curve::SlowDown, Curve::Smooth] {
            assert!(c.at(0.0).abs() < 1e-9 && (c.at(1.0) - 1.0).abs() < 1e-9, "{c:?}");
        }
        assert!(Curve::SpeedUp.at(0.2) < 0.1 && Curve::SlowDown.at(0.2) > 0.3 && Curve::Smooth.at(0.2) < 0.1 && Curve::Smooth.at(0.8) > 0.9);
    }

    #[test]
    fn a_colour_comes_stays_and_goes() {
        let run = |fade_in, stay, fade_out| {
            let mut f = Fade { color: 0, fade_in, stay, fade_out, done: 0 };
            std::iter::from_fn(|| {
                let s = f.strength();
                f.done += 1;
                s
            })
            .collect::<Vec<_>>()
        };
        assert_eq!(run(4, 2, 4), [8, 16, 24, 32, 32, 32, 24, 16, 8, 0]);
        assert_eq!(run(0, 0, 2), [16, 0]);
        assert_eq!(run(0, 1, 0), [32]);
        assert!(run(0, 0, 0).is_empty());
        assert!(run(100, 0, 0)[0] == 1);
    }
}
