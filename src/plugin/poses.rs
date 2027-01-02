//! How a shape stands at each tick while its mob walks or stands about, worked out once for all mobs that have it.
//!
//! Most of them do nothing else most of the time, and how their bones stand then depends on nothing but how many
//! ticks ago they began to. So the first one that is seen has every tick of the movement written down (a movement
//! that begins again and again up to where it is in step with the ticks again), and from then on a bone's place is
//! looked up. Only the head and the bones on it also go by where the mob looks: of these the row has what the
//! movement says of them, and they are put on the neck when somebody asks.
//!
//! Movements that go by more than their own time, or that are too long to write down, have no such table.

use super::formula::{Facts, STEP};
use super::shapes::{Animation, End, Move, NO_MOVE, Placed, Shape};
use std::sync::OnceLock;

/// The most places a movement is written down at, of all bones together (40 bytes each).
const MOST: usize = 6000;
/// How many times a movement may have to begin again until it is in step with the ticks, and how far off (in ticks) is
/// in step (files have seconds with four digits behind the point).
const TURNS: u32 = 24;
const IN_STEP: f32 = 0.02;

/// Where a display finds its bone.
#[derive(Clone, Copy)]
enum At {
    /// In this place of a row.
    Row(u16),
    /// It is this one of those that go with the head.
    Head(u16),
}

pub struct Poses {
    /// For how many ticks it is written down, and whether it begins again after them or stays like that.
    ticks: u32,
    again: bool,
    /// For each display of the shape.
    at: Vec<At>,
    /// Row by row how the displays stand that do not go with the head, as `Shape::display` has them.
    rows: Vec<Placed>,
    wide: usize,
    /// The head and the bones on it, in their order, each with its place among them of the bone it is on.
    headed: Vec<(u16, Option<u16>)>,
    /// What the head is on, a tick each, and row by row what the movement does to those.
    necks: Vec<Placed>,
    moves: Vec<Move>,
}

/// After how many ticks a movement of so many seconds begins again just as it did.
fn in_step(length: f32) -> Option<u32> {
    (1..=TURNS).map(|n| length * n as f32 / STEP).find(|t| *t >= 1.0 && (t - t.round()).abs() < IN_STEP).map(|t| t.round() as u32)
}

impl Poses {
    /// Of a shape that does this all the time (`None`: nothing).
    fn new(s: &Shape, a: Option<&Animation>) -> Option<Poses> {
        if a.is_some_and(Animation::asks_more) {
            return None;
        }
        let (ticks, again) = match a.map(|a| (a, a.end)) {
            None => (1, false),
            // (The last one is how it is after that.)
            Some((a, End::Over)) => ((a.length / STEP) as u32 + 3, false),
            Some((a, _)) if !a.moves() => (1, false),
            Some((a, _)) if a.endless => return None,
            Some((a, End::Stays)) => ((a.length / STEP) as u32 + 3, false),
            Some((a, End::Again)) if a.length > 0.0 => (in_step(a.length)?, true),
            Some((_, End::Again)) => (1, false),
        };
        if ticks as usize * s.bones.len() > MOST {
            return None;
        }
        let mut headed: Vec<(u16, Option<u16>)> = Vec::new();
        for (i, b) in (0..).zip(&s.bones) {
            let on = b.parent.and_then(|p| headed.iter().position(|h| h.0 == p)).map(|on| on as u16);
            if on.is_some() || s.head == Some(i) {
                headed.push((i, on));
            }
        }
        let mut wide = 0;
        let at = (0..s.parts()).map(|k| match headed.iter().position(|h| h.0 == s.bone_of(k)) {
            Some(i) => At::Head(i as u16),
            None => {
                wide += 1;
                At::Row(wide - 1)
            }
        });
        let at: Vec<At> = at.collect();
        let mut p = Poses { ticks, again, at, rows: Vec::new(), wide: wide as usize, headed, necks: Vec::new(), moves: Vec::new() };
        let mut all = Vec::new();
        for t in 0..ticks {
            let plays = a.map(|a| (a, t as f32 * STEP));
            let moves = s.stand_still(plays, &mut all);
            p.rows.extend((0..s.parts()).filter(|&k| matches!(p.at[k], At::Row(_))).map(|k| s.display(k, &all[s.bone_of(k) as usize])));
            if let Some(&(head, _)) = p.headed.first() {
                p.necks.push(s.bones[head as usize].parent.map_or(Placed::FEET, |on| all[on as usize]));
                p.moves.extend(p.headed.iter().map(|h| moves[h.0 as usize]));
            }
        }
        Some(p)
    }

    /// How the `k`th display of the shape stands after so many ticks of it, looking like this. `heads`: the head and
    /// what is on it in that tick, which are worked out at most once.
    pub fn display(&self, s: &Shape, k: usize, after: u32, look: [f32; 2], heads: &mut Vec<Placed>) -> Placed {
        let row = if self.again { after % self.ticks } else { after.min(self.ticks - 1) } as usize;
        match self.at[k] {
            At::Row(i) => self.rows[row * self.wide + i as usize],
            At::Head(i) => {
                if heads.is_empty() {
                    self.turn_heads(s, row, look, heads);
                }
                s.display(k, &heads[i as usize])
            }
        }
    }

    fn turn_heads(&self, s: &Shape, row: usize, look: [f32; 2], out: &mut Vec<Placed>) {
        let n = self.headed.len();
        for (i, ((bone, on), m)) in self.headed.iter().zip(&self.moves[row * n..]).enumerate() {
            let m = if i == 0 { m.looking(look) } else { *m };
            let on = on.map_or(self.necks[row], |on| out[on as usize]);
            out.push(s.put(*bone, &on, &m));
        }
    }
}

/// Those of a shape for standing about and for walking. (They say nothing that the shape does not.)
#[derive(Default)]
pub struct Kept([OnceLock<Option<Box<Poses>>>; 2]);

impl Clone for Kept {
    fn clone(&self) -> Kept {
        Kept::default()
    }
}

impl PartialEq for Kept {
    fn eq(&self, _: &Kept) -> bool {
        true
    }
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("..")
    }
}

impl Shape {
    /// How it stands at each tick while it only walks or only stands about, if that can be written down.
    pub fn poses(&self, walks: bool) -> Option<&Poses> {
        let kept = self.kept.0[walks as usize].get_or_init(|| {
            let a = self.animation(if walks { super::shapes::WALK } else { super::shapes::IDLE });
            Poses::new(self, a.map(|a| &self.animations[a as usize])).map(Box::new)
        });
        kept.as_deref()
    }

    /// How all bones stand that do this and look ahead, and what it does to each.
    fn stand_still(&self, plays: Option<(&Animation, f32)>, all: &mut Vec<Placed>) -> [Move; super::shapes::MAX_BONES] {
        let mut moves = [NO_MOVE; super::shapes::MAX_BONES];
        super::shapes::moved(plays.into_iter(), &Facts::default(), &mut moves);
        all.clear();
        for i in 0..self.bones.len() {
            let on = self.bones[i].parent.map_or(Placed::FEET, |p| all[p as usize]);
            all.push(self.put(i as u16, &on, &moves[i]));
        }
        moves
    }
}

#[cfg(test)]
mod tests {
    use super::super::shapes::{self, Doing, IDLE, WALK, tests as made};
    use super::*;
    use serde_json::json;

    /// What is written down is what the movement comes to, at every tick and wherever the mob looks.
    #[test]
    fn written_down_is_as_worked_out() {
        let arm = |moves| {
            let bones = json!([
                { "name": "body", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 4, -4], "size": [8, 8, 8], "uv": [0, 16] }] },
                { "name": "head", "parent": "body", "pivot": [0, 12, 2], "cubes": [{ "origin": [-2, 12, 0], "size": [4, 4, 4], "uv": [0, 0] }] },
                { "name": "tail", "parent": "body", "pivot": [0, 6, 4], "cubes": [{ "origin": [-1, 6, 4], "size": [2, 2, 6], "uv": [0, 0] }] },
                { "name": "ear", "parent": "head", "pivot": [1, 16, 2], "cubes": [{ "origin": [1, 16, 2], "size": [1, 2, 1], "uv": [0, 0] }] },
                { "name": "rightItem", "parent": "ear", "pivot": [-6, 15, 1] },
            ]);
            let mut s = made::made(bones, Some(moves)).unwrap();
            s.head = Some(1);
            s
        };
        let bones = json!({
            "body": { "rotation": { "0.0": [0, 0, 0], "0.37": [10, 40, -5], "0.9": [0, 0, 0] } },
            "head": { "rotation": { "0.0": [3, 0, 0], "0.5": [20, 0, 9] }, "position": [0, 1, 0] },
            "ear": { "rotation": ["math.sin(query.anim_time * 360) * 30", 0, 5], "scale": 1.25 },
            "tail": { "rotation": { "0.1": [0, 0, 0], "0.8": [0, 77, 0] } },
        });
        let ends = [json!(true), json!(false), json!("hold_on_last_frame")];
        let mut all: Vec<Shape> = ends
            .iter()
            .flat_map(|end| [0.9, 1.0, 0.958_333_3].map(|long| (end, long)))
            .map(|(end, long)| {
                arm(json!({ "a.walk": { "loop": end, "animation_length": long, "bones": bones },
                    "a.idle": { "loop": end, "animation_length": 0.5, "bones": { "tail": { "rotation": [0, 30, 0] } } } }))
            })
            .collect();
        all.push(shapes::read("gems:ruby_beetle", &made::beetle(), 5000).unwrap());
        all.push(shapes::read("gems:knight", &made::knight(), 5000).unwrap());
        for (i, s) in all.iter().enumerate() {
            for (walks, name) in [(false, IDLE), (true, WALK)] {
                let poses = s.poses(walks).unwrap_or_else(|| panic!("{i} {name}"));
                for after in (0..130).chain(20_000..20_050) {
                    let look = [(after % 7) as f32 * 9.0 - 20.0, (after % 11) as f32 * -5.0];
                    let plays: Vec<_> = s.animation(name).map(|a| (a, after as f32 * STEP)).into_iter().collect();
                    let (mut bones, mut heads) = (Vec::new(), Vec::new());
                    s.stand(&Doing { plays: &plays, facts: Facts { look, ..Default::default() }, fallen: 0.0 }, &mut bones);
                    for k in 0..s.parts() {
                        let (a, b) = (poses.display(s, k, after, look, &mut heads), s.display(k, &bones[s.bone_of(k) as usize]));
                        let flat = |p: &Placed| [&p.at[..], &p.turn, &p.size].concat();
                        // (After a thousand seconds a time has no better than a few digits behind the point.)
                        let off = if after < 200 { 1e-3 } else { 0.1 };
                        assert!(flat(&a).iter().zip(flat(&b)).all(|(a, b)| (a - b).abs() < off), "{i} {name} {after} {k}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn movements_come_in_step_with_the_ticks() {
        assert_eq!([2.0, 0.05, 0.9583, 0.3333, 0.625, 0.02, 0.9871].map(in_step), [Some(40), Some(1), Some(115), Some(20), Some(25), Some(2), None]);
    }

    /// What goes by more than its own time is worked out anew each time.
    #[test]
    fn what_asks_for_more_is_not_written_down() {
        let of = |turn: &str, more: serde_json::Value| {
            let mut a = json!({ "loop": true, "bones": { "a": { "rotation": [turn, 0, 0] } } });
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let bones = json!([{ "name": "a", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 4, -4], "size": [8, 8, 8], "uv": [0, 16] }] }]);
            made::made(bones, Some(json!({ "a.idle": a }))).unwrap()
        };
        let long = json!({ "animation_length": 2.0 });
        assert!(of("query.anim_time * 90", long.clone()).poses(false).is_some());
        assert!(of("query.life_time * 90", long.clone()).poses(false).is_none());
        assert!(of("query.modified_distance_moved", long).poses(false).is_none());
        assert!(of("query.anim_time * 90", json!({})).poses(false).is_none(), "goes on for ever");
        assert!(of("query.anim_time * 90", json!({ "animation_length": 2.0, "anim_time_update": "query.anim_time + 0.1" })).poses(false).is_none());
        assert!(of("query.anim_time * 90", json!({ "animation_length": 299.0 })).poses(false).is_some());
        assert!(of("query.anim_time * 90", json!({ "animation_length": 301.0 })).poses(false).is_none(), "too long");
        assert!(of("query.anim_time * 90", json!({ "animation_length": 0.9871 })).poses(false).is_none(), "never in step");
    }
}
