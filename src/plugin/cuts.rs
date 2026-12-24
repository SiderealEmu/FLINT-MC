//! Stairs and slabs of plugins' own (`Shape::Stairs` and `Shape::Halves`): how each of their
//! states is drawn, and what one walks against, on both editions.
//!
//! To the game they are vanilla's stairs and slabs (`data::blocks`). A Java client is shown a
//! state of real ones (`data::java_blocks`), so its pack only needs the game's own models with
//! the block's pictures, turned as the game turns them. A Bedrock client knows a block as the
//! server describes it. For it each state has boxes of its own as they lie in the world: nothing
//! is turned, so a picture lies on each side as it does on a full block beside it.

use super::models::{Element, Face, box_elements};
use crate::data::blocks::Shape;

/// What a state of such a block fills of its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fills {
    Lower,
    Upper,
    All,
    /// A half, and quarters of the other one: stairs.
    Steps {
        /// The half that is full is the upper one.
        upper: bool,
        /// The quarters of the other half: north-west 1, north-east 2, south-west 4,
        /// south-east 8.
        quarters: u8,
    },
}

/// What a state fills, by its place among the block's states.
pub fn fills(shape: Shape, state: usize) -> Fills {
    match shape.says(state, "type") {
        "top" => return Fills::Upper,
        "bottom" => return Fills::Lower,
        "double" => return Fills::All,
        _ => {}
    }
    // Which way it goes up, and which way is to the left of that.
    let (x, z) = match shape.says(state, "facing") {
        "south" => (0, 1),
        "west" => (-1, 0),
        "east" => (1, 0),
        _ => (0, -1),
    };
    let left = (z, -x);
    let corner = shape.says(state, "shape");
    let quarters = (0..4).filter(|q| {
        let (qx, qz) = ((q & 1) * 2 - 1, (q >> 1) * 2 - 1);
        let ahead = qx * x + qz * z > 0;
        let on_left = qx * left.0 + qz * left.1 > 0;
        match corner {
            "inner_left" => ahead || on_left,
            "inner_right" => ahead || !on_left,
            "outer_left" => ahead && on_left,
            "outer_right" => ahead && !on_left,
            _ => ahead,
        }
    });
    Fills::Steps { upper: shape.says(state, "half") == "top", quarters: quarters.fold(0, |all, q| all | 1 << q) }
}

/// Lower and upper halves, in sixteenths of a block.
const LOWER: ([f32; 3], [f32; 3]) = ([0.0; 3], [16.0, 8.0, 16.0]);
const UPPER: ([f32; 3], [f32; 3]) = ([0.0, 8.0, 0.0], [16.0; 3]);

impl Fills {
    /// The quarters of a step as boxes, a half of it first if there is one: for each the
    /// quarters it is made of.
    fn steps(quarters: u8) -> Vec<u8> {
        let half = [0b0011, 0b1100, 0b0101, 0b1010].into_iter().find(|half| quarters & half == *half);
        let rest = quarters & !half.unwrap_or(0);
        half.into_iter().chain([1, 2, 4, 8].into_iter().filter(|q| rest & q != 0)).collect()
    }

    /// The box of some quarters that lie together, in the upper half or the lower.
    pub fn step(part: u8, upper: bool) -> ([f32; 3], [f32; 3]) {
        let y = if upper { 8.0 } else { 0.0 };
        let has = |side: u8| part & side != 0;
        let span = |first: bool, last: bool| (if first { 0.0 } else { 8.0 }, if last { 16.0 } else { 8.0 });
        let ((x0, x1), (z0, z1)) = (span(has(0b0101), has(0b1010)), span(has(0b0011), has(0b1100)));
        ([x0, y, z0], [x1, y + 8.0, z1])
    }

    /// What one walks against: boxes in sixteenths of a block.
    pub fn boxes(self) -> Vec<([f32; 3], [f32; 3])> {
        match self {
            Fills::Lower => vec![LOWER],
            Fills::Upper => vec![UPPER],
            Fills::All => vec![([0.0; 3], [16.0; 3])],
            Fills::Steps { upper, quarters } => {
                let steps = Fills::steps(quarters).into_iter().map(|part| Fills::step(part, !upper));
                std::iter::once(if upper { UPPER } else { LOWER }).chain(steps).collect()
            }
        }
    }

    /// The boxes it is drawn with, without the faces that lie inside it.
    pub fn elements(self) -> Vec<Element> {
        let mut out: Vec<Element> = self.boxes().into_iter().flat_map(|(from, to)| box_elements(from, to)).collect();
        if let Fills::Steps { upper, quarters } = self {
            for (e, part) in out[1..].iter_mut().zip(Fills::steps(quarters)) {
                // The quarters across from each of its sides, where those are in the block.
                e.faces.retain(|(face, _)| {
                    let across = !part
                        & match face {
                            Face::Down => return upper,
                            Face::Up => return !upper,
                            Face::West => (part & 0b1010) >> 1,
                            Face::East => (part & 0b0101) << 1,
                            Face::North => (part & 0b1100) >> 2,
                            Face::South => (part & 0b0011) << 2,
                        };
                    across == 0 || across & quarters != across
                });
            }
        }
        out
    }

    /// The name of its geometry on Bedrock and that of the file (there is one `_` in it, and
    /// two in those of models). None for a full cube, which is the game's own.
    pub fn geometry(self) -> Option<String> {
        Some(match self {
            Fills::Lower => "flint_slab".into(),
            Fills::Upper => "flint_slabtop".into(),
            Fills::All => return None,
            Fills::Steps { upper, quarters } => format!("flint_stairs{quarters}{}", if upper { "top" } else { "low" }),
        })
    }
}

/// The geometry a Bedrock client draws it with, by its name.
pub fn bedrock_geometry(fills: Fills) -> String {
    fills.geometry().map_or_else(|| super::content::FULL_CUBE.to_string(), |name| format!("geometry.{name}"))
}

/// The states of such a block that are not in water, by their places among all: the one it has
/// when it is placed first (what its item looks like), then the others.
pub fn dry_states(shape: Shape) -> Vec<usize> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let plain = |s: usize| match fills(shape, s) {
        Fills::Steps { upper: false, quarters } => quarters == 0b0011 && shape.says(s, "shape") == "straight",
        way => way == Fills::Lower,
    };
    let mut states: Vec<usize> = (0..count).filter(|&s| shape.says(s, "waterlogged") == "false").collect();
    states.sort_by_key(|&s| !plain(s));
    states
}

/// The models a block of the shape needs on Java: for each the folder it is in, and the game's
/// own model it takes its form from. (The first is the one its item has too, and is in none.)
pub fn java_models(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Stairs => &[("", "stairs"), ("inner_stairs/", "inner_stairs"), ("outer_stairs/", "outer_stairs")],
        Shape::Halves => &[("", "slab"), ("slab_top/", "slab_top"), ("double_slab/", "cube_bottom_top")],
        _ => &[],
    }
}

/// Which of those models one of its states has on Java, and how far that is turned (degrees
/// about x, then about y), as the game's own `blockstates` files have it.
pub fn java_model(shape: Shape, state: usize) -> (&'static str, (u32, u32)) {
    let folder = |k: usize| java_models(shape).get(k).map_or("", |m| m.0);
    match shape.says(state, "type") {
        "top" => return (folder(1), (0, 0)),
        "bottom" => return (folder(0), (0, 0)),
        "double" => return (folder(2), (0, 0)),
        _ => {}
    }
    let ahead = match shape.says(state, "facing") {
        "south" => 90,
        "west" => 180,
        "north" => 270,
        _ => 0,
    };
    let top = shape.says(state, "half") == "top";
    // The game's models of corners are right ones, or left ones when they stand on their heads.
    let (model, more) = match shape.says(state, "shape") {
        "inner_left" => (1, if top { 0 } else { 270 }),
        "inner_right" => (1, if top { 90 } else { 0 }),
        "outer_left" => (2, if top { 0 } else { 270 }),
        "outer_right" => (2, if top { 90 } else { 0 }),
        _ => (0, 0),
    };
    (folder(model), (if top { 180 } else { 0 }, (ahead + more) % 360))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;

    /// Every state of vanilla's stairs and slabs, with the shape and its place among them.
    fn all() -> Vec<(Shape, usize, u16)> {
        let of = |shape, name| {
            let b = registry().block(name).unwrap();
            (0..b.state_count() as usize).map(move |s| (shape, s, b.base + s as u16))
        };
        of(Shape::Stairs, "oak_stairs").chain(of(Shape::Halves, "oak_slab")).collect()
    }

    /// The parts of a block, eight of them, that some boxes fill.
    fn eighths(boxes: &[([f32; 3], [f32; 3])]) -> Vec<bool> {
        let middle = |i: usize, bit: usize| if i >> bit & 1 == 1 { 12.0 } else { 4.0 };
        (0..8).map(|i| boxes.iter().any(|(from, to)| (0..3).all(|a| (from[a]..to[a]).contains(&middle(i, a))))).collect()
    }

    /// They fill what vanilla's fill, and their states are vanilla's.
    #[test]
    fn they_have_the_boxes_vanillas_have() {
        let reg = registry();
        assert_eq!(all().len(), 86);
        for (shape, s, state) in all() {
            for (name, value) in reg.props(state) {
                assert_eq!(shape.says(s, name), value, "{shape:?} {s} {name}");
            }
            let vanilla: Vec<_> = reg.shapes[reg.info(state).shape as usize]
                .iter()
                .map(|b| ([b[0], b[1], b[2]].map(|v| v * 16.0), [b[3], b[4], b[5]].map(|v| v * 16.0)))
                .collect();
            assert_eq!(eighths(&fills(shape, s).boxes()), eighths(&vanilla), "{:?}", reg.props(state).collect::<Vec<_>>());
        }
        // 24 ways for stairs, and the two halves: the pack has geometry for each.
        let names: std::collections::BTreeSet<_> = all().into_iter().filter_map(|(shape, s, _)| fills(shape, s).geometry()).collect();
        assert_eq!(names.len(), 26);
        assert_eq!(dry_states(Shape::Halves).len(), 3);
        let first = dry_states(Shape::Stairs)[0];
        assert_eq!(["facing", "half", "shape", "waterlogged"].map(|k| Shape::Stairs.says(first, k)), ["north", "bottom", "straight", "false"]);
        assert_eq!(Shape::Halves.says(dry_states(Shape::Halves)[0], "type"), "bottom");
    }

    /// What is drawn is the outside of the boxes, and nothing in between them.
    #[test]
    fn no_face_lies_inside() {
        for (shape, s, _) in all() {
            let way = fills(shape, s);
            let full = eighths(&way.boxes());
            for e in way.elements() {
                for (face, _) in &e.faces {
                    // The eighths this face is a side of, and those across from it.
                    let (axis, up) = match face {
                        Face::West => (0, false),
                        Face::East => (0, true),
                        Face::Down => (1, false),
                        Face::Up => (1, true),
                        Face::North => (2, false),
                        Face::South => (2, true),
                    };
                    let mine: Vec<usize> = (0..8).filter(|i| eighths(&[(e.from, e.to)])[*i]).collect();
                    let across = mine.iter().filter(|&&i| (i >> axis & 1 == 1) == up || !mine.contains(&(i ^ 1 << axis)));
                    let seen = across.filter(|&&i| (i >> axis & 1 == 1) == up || !full[i ^ 1 << axis]).count();
                    assert!(seen > 0, "{way:?} {face:?} of {:?}", (e.from, e.to));
                }
            }
        }
    }

    /// The game's own models, turned as said, fill what the state does.
    #[test]
    fn javas_models_are_turned_to_fit() {
        for (shape, s, _) in all() {
            let (folder, (x, y)) = java_model(shape, s);
            let parent = java_models(shape).iter().find(|m| m.0 == folder).unwrap().1;
            // (As the game's `models/block` files have them: which eighths they fill, by x + 2y + 4z.)
            let model: &[usize] = match parent {
                "stairs" => &[0, 1, 4, 5, 3, 7],
                "inner_stairs" => &[0, 1, 4, 5, 3, 7, 6],
                "outer_stairs" => &[0, 1, 4, 5, 7],
                "slab" => &[0, 1, 4, 5],
                "slab_top" => &[2, 3, 6, 7],
                _ => &[0, 1, 2, 3, 4, 5, 6, 7],
            };
            let mut full = vec![false; 8];
            for &i in model {
                let [mut a, mut b, mut c] = [0, 1, 2].map(|bit| if i >> bit & 1 == 1 { 1 } else { -1 });
                if x == 180 {
                    (b, c) = (-b, -c);
                }
                for _ in 0..y / 90 {
                    // From above, clockwise: what is east goes south.
                    (a, c) = (-c, a);
                }
                full[[a, b, c].iter().enumerate().map(|(bit, v)| ((*v > 0) as usize) << bit).sum::<usize>()] = true;
            }
            assert_eq!(full, eighths(&fills(shape, s).boxes()), "{shape:?} {s}");
        }
    }
}
