//! Plugins' models on players' bodies (`wear-model`): a backpack, wings, a quiver.
//!
//! What a player wears belongs to them and is no entity of the world: it is told along with their
//! body (`PlayerSnapshot::on_body`, `Event::OnBody`) and goes where they go. Java clients have an
//! item display for each that rides the player, which the server turns as the body turns. Bedrock
//! clients have the model's own actor linked to the player, as the parrots on their shoulders are,
//! which turns with them by itself.
//!
//! Where a model is, in blocks: across to the left, up and ahead of the feet of a body of the usual
//! size that stands. Java's numbers: players are drawn at 0.9375 of their model's size, of which
//! the trunk is 12 to 24 pixels high (`AvatarRenderer.scale`, `HumanoidModel.setupAnim` and
//! `AvatarRenderer.setupRotations` of the 26.4.1 client).

use super::Pos;
use super::effect::Look;
use super::mob::wrap_degrees;
use super::stance::pose;
use super::turn::{about, turned};
use serde::{Deserialize, Serialize};

/// How many of them one plugin can have a player wear.
pub const MOST: usize = 4;
/// How far from its place one can be, in blocks, and how small and large.
pub const FARTHEST: f32 = 4.0;
pub const SIZES: std::ops::RangeInclusive<f32> = 0.05..=4.0;

/// A pixel of a player's model.
const PIXEL: f64 = 0.9375 / 16.0;
/// Where the neck is, which the trunk hangs from, and where it is when they sneak.
const NECK: f64 = 24.0 * PIXEL;
const NECK_SNEAKING: f64 = (24.0 - 3.2) * PIXEL - 0.125;
/// How far the trunk leans then: half a radian.
const LEAN: f64 = 28.647_889_756_541_16;

/// One of a plugin's models on a body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// The entity clients have for it.
    pub id: i32,
    pub model: String,
    /// From where it lies on the trunk as made, in the model's directions.
    pub offset: [f32; 3],
    /// As `plugin::models::Look` has it.
    pub pose: [f32; 2],
    pub scale: f32,
}

/// How they hold their body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Held {
    #[default]
    Up,
    Sneaking,
    /// Turned ahead by so many degrees from standing. `low`: drawn lower, as swimmers are.
    Flat { ahead: f32, low: bool },
}

/// All that one wears.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnBody {
    pub models: Vec<Model>,
    pub held: Held,
    /// Their size (the attribute).
    pub size: f32,
    /// Which way their body faces. (Java clients hear of a turn on its own, Bedrock's turn it by themselves.)
    pub yaw: f32,
}

impl Held {
    /// How a player with this look holds it; None: nothing is seen on them.
    pub fn of(look: &Look, pitch: f32, in_water: bool) -> Option<Held> {
        if look.invisible || look.spectator || look.health <= 0.0 {
            return None;
        }
        // (Steps of 5 degrees: clients glide from one to the next.)
        let steep = (pitch / 5.0).round() * 5.0;
        match look.stance.pose {
            pose::SLEEPING => None,
            pose::CROUCHING => Some(Held::Sneaking),
            pose::SWIMMING => Some(Held::Flat { ahead: if in_water { 90.0 + steep } else { 90.0 }, low: true }),
            pose::FALL_FLYING | pose::SPIN_ATTACK => Some(Held::Flat { ahead: 90.0 + steep, low: false }),
            _ => Some(Held::Up),
        }
    }

    /// How far the trunk leans ahead, in degrees.
    pub fn lean(self) -> f64 {
        match self {
            Held::Up => 0.0,
            Held::Sneaking => LEAN,
            Held::Flat { ahead, .. } => ahead as f64,
        }
    }

    /// Where a point of a standing body is.
    fn takes(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let lean = about([1.0, 0.0, 0.0], self.lean()).unwrap_or(super::turn::NO_TURN);
        match self {
            Held::Up => [x, y, z],
            Held::Sneaking => {
                let [x, y, z] = turned(lean, [x, y - NECK, z]);
                [x, y + NECK_SNEAKING, z]
            }
            Held::Flat { low: true, .. } => turned(lean, [x, y - 1.0, z - 0.3]),
            Held::Flat { low: false, .. } => turned(lean, [x, y, z]),
        }
    }

    /// How high Java clients seat what rides a player who holds themself so: on top of them, or before
    /// 1.20.2 (`early`) at three quarters of their height.
    pub fn java_seat(self, early: bool) -> f64 {
        let part = if early { 0.75 } else { 1.0 };
        part * match self {
            Held::Up => 1.8,
            Held::Sneaking => 1.5,
            Held::Flat { .. } => 0.6,
        }
    }
}

impl OnBody {
    /// Where the middle of a model is: left, up and ahead of the feet, in blocks.
    pub fn middle(&self, m: &Model) -> [f64; 3] {
        // The trunk is 4 to 12, 0 to 12 and 6 to 10 of the model's sixteenths, and north is ahead.
        let [x, y, z] = m.offset.map(|v| v as f64 * 0.9375);
        self.held.takes([-x, y + 20.0 * PIXEL, -z]).map(|v| v * self.size as f64)
    }

    /// How far down whoever wears a model has to look to see it in front of their own eyes, in
    /// degrees from straight ahead, or None: never. `boxes`: its elements' corners, in the
    /// model's sixteenths. (The camera in the head would be between the straps of a backpack, or
    /// inside of it. A server does not know whose camera is behind them.)
    pub fn in_own_view(&self, m: &Model, points: impl Iterator<Item = [f32; 3]>) -> Option<f32> {
        // (Who swims or glides looks where the head is, and has all of it behind.)
        let eyes = self.size as f64
            * match self.held {
                Held::Up => 1.62,
                Held::Sneaking => 1.27,
                Held::Flat { .. } => return None,
            };
        let turn = crate::plugin::models::left_rotation(m.pose, 1, 0.0);
        let down = |p: [f32; 3]| {
            let p = crate::plugin::shapes::turned(turn, p.map(|v| (v - 8.0) / 16.0 * m.scale));
            let offset = std::array::from_fn(|i| m.offset[i] + p[i]);
            let [left, up, ahead] = self.middle(&Model { offset, ..m.clone() });
            // The head turns by up to 50 degrees before the body does.
            let aside = (left.atan2(ahead).to_degrees().abs() - 50.0).max(0.0);
            let ahead = left.hypot(ahead) * aside.to_radians().cos();
            (eyes - up).atan2(ahead).to_degrees()
        };
        let first = points.map(down).filter(|d| *d >= 0.0).fold(f64::MAX, f64::min);
        // Half of what the usual view shows, from top to bottom.
        // (Who looks straight ahead sees all of them from outside: it comes back a little before.)
        Some(first - 35.0).filter(|d| *d < 90.0).map(|d| d.max(5.0) as f32)
    }

    /// How large a model is drawn.
    pub fn scale(&self, m: &Model) -> f32 {
        m.scale * self.size * 0.9375
    }
}

/// The models that a player wears themself, for their own client: from which look down on it does
/// not show them, and whether it does not now.
#[derive(Default)]
pub struct Own(Vec<(i32, f32, bool)>);

impl Own {
    pub fn of(on: Option<&OnBody>, pitch: f32) -> Own {
        let Some((on, c)) = on.zip(crate::plugin::content::get()) else { return Own::default() };
        let from = |m: &Model| on.in_own_view(m, c.model(&m.model)?.corners());
        Own(on.models.iter().filter_map(|m| from(m).map(|at| (m.id, at, pitch > at))).collect())
    }

    pub fn hides(&self, id: i32) -> bool {
        self.0.iter().any(|m| m.0 == id && m.2)
    }

    /// They look up or down. Whether that hides or shows one.
    pub fn looks(&mut self, pitch: f32) -> bool {
        self.0.iter_mut().fold(false, |any, (_, at, hidden)| {
            // (Not to and fro with each small move.)
            let now = pitch > if *hidden { *at - 3.0 } else { *at };
            std::mem::replace(hidden, now) != now || any
        })
    }
}

/// Which way a body faces a tick on, that `went` so far and whose head looks to `head`
/// (`LivingEntity.tick`, `tickHeadTurn`).
pub fn body_yaw(body: f32, head: f32, went: [f64; 2], swings: bool) -> f32 {
    let mut to = body;
    if went[0] * went[0] + went[1] * went[1] > 0.0025 {
        let way = (went[1].atan2(went[0]).to_degrees() - 90.0) as f32;
        let off = (wrap_degrees(head) - way).abs();
        // Backwards, it still faces where it looks.
        to = if off > 95.0 && off < 265.0 { way - 180.0 } else { way };
    }
    if swings {
        to = head;
    }
    let turned = body + wrap_degrees(to - body) * 0.3;
    let off = wrap_degrees(head - turned);
    wrap_degrees(if off.abs() > 50.0 { turned + off - off.signum() * 50.0 } else { turned })
}

/// What a player wears of plugins' models, as the server keeps it.
#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub struct Wears {
    /// Whose each is, and what that plugin calls it.
    pub all: Vec<(String, String, Model)>,
    /// Which way the body faces, where it was then, and what clients were told of the two.
    yaw: f32,
    at: [f64; 2],
    told: Option<f32>,
}

impl Wears {
    /// A tick went by.
    pub fn turn(&mut self, now: Pos, swings: bool) -> f32 {
        let went = [now.x - self.at[0], now.z - self.at[1]];
        self.at = [now.x, now.z];
        // (Just put on, or carried off somewhere else.)
        let anew = self.told.is_none() || went[0].abs() + went[1].abs() > 10.0;
        self.yaw = if anew { now.yaw } else { body_yaw(self.yaw, now.yaw, went, swings) };
        self.yaw
    }

    /// Whether it is time to tell clients of the turn.
    pub fn tells(&mut self) -> bool {
        let news = self.told.is_none_or(|t| wrap_degrees(self.yaw - t).abs() >= 1.5);
        if news {
            self.told = Some(self.yaw);
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> Model {
        Model { id: 1, model: "t:pack".into(), offset: [0.0; 3], pose: [0.0; 2], scale: 1.0 }
    }

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 0.002)
    }

    #[test]
    fn a_model_follows_the_trunk() {
        let worn = |held, offset, size| {
            let b = OnBody { models: vec![], held, size, yaw: 0.0 };
            b.middle(&Model { offset, ..pack() })
        };
        assert!(near(worn(Held::Up, [0.0; 3], 1.0), [0.0, 1.1719, 0.0]));
        // Behind them by a block of their own size, to the right by half of one.
        assert!(near(worn(Held::Up, [0.5, 0.0, 1.0], 2.0), [-0.9375, 2.3437, -1.875]));
        // Who sneaks leans ahead from the neck, so the middle of the trunk goes down and back.
        assert!(near(worn(Held::Sneaking, [0.0; 3], 1.0), [0.0, 0.888, -0.1124]), "{:?}", worn(Held::Sneaking, [0.0; 3], 1.0));
        // What is on the chest is seen soon, what is on the back only by who looks far down, and
        // what is over the head, or on who lies, never.
        let seen = |held, points: [[f32; 3]; 1]| OnBody { models: vec![], held, size: 1.0, yaw: 0.0 }.in_own_view(&pack(), points.into_iter());
        let (chest, back, collar) = ([8.0, 11.0, 5.0], [12.0, 1.0, 11.0], [8.0, 11.0, 14.0]);
        assert!(seen(Held::Up, [chest]).unwrap() < 30.0);
        assert!((30.0..80.0).contains(&seen(Held::Up, [back]).unwrap()), "{:?}", seen(Held::Up, [back]));
        assert!(seen(Held::Up, [[8.0, 30.0, 14.0]]).is_none() && seen(Held::Up, [collar]).is_none() && seen(Held::Flat { ahead: 90.0, low: true }, [chest]).is_none());
        let mut own = Own(vec![(1, 40.0, false)]);
        assert!(!own.looks(39.0) && !own.hides(1) && own.looks(41.0) && own.hides(1) && !own.looks(38.0) && own.looks(36.0) && !own.hides(1));
        // Who swims straight on lies on their belly: what is on their back is up.
        let on_back = worn(Held::Flat { ahead: 90.0, low: true }, [0.0, 0.0, 0.25], 1.0);
        assert!(near(on_back, [0.0, 0.3 + 0.2344, 0.1719]), "{on_back:?}");
    }

    #[test]
    fn a_body_turns_as_games_turn_it() {
        // It stands still until the head is 50 degrees to the side.
        assert_eq!(body_yaw(0.0, 40.0, [0.0; 2], false), 0.0);
        assert_eq!(body_yaw(0.0, 80.0, [0.0; 2], false), 30.0);
        let mut w = Wears::default();
        let at = |x: f64, yaw: f32| Pos { x, y: 0.0, z: 0.0, yaw, pitch: 0.0, on_ground: true };
        assert_eq!(w.turn(at(100.0, 90.0), false), 90.0, "put on: as they look");
        assert!(w.tells() && !w.tells());
        w.turn(at(100.0, 91.0), false);
        assert!(!w.tells());
        w.turn(at(100.0, 180.0), false);
        assert!(w.tells());
    }
}
