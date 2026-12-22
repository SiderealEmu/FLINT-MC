//! Doors, trapdoors and fence gates of plugins' own (`Shape::Door`, `Shape::Trapdoor` and
//! `Shape::Gate`): how they are drawn on both editions, and what a Bedrock player walks against.
//!
//! To the game they are vanilla's (`data::blocks`). A Java client is shown a state of real ones
//! (`data::java_blocks`), and its pack has the game's own models with the block's pictures. A
//! Bedrock client gets a geometry for each way one stands while it faces north, which it turns to
//! the way it faces.

use super::models::{Element, Face, FaceTex};
use crate::data::blocks::Shape;
use crate::data::java_blocks::swing_model;

/// How such a block stands, wherever it faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pose {
    Door { upper: bool, right: bool, open: bool },
    Trapdoor { top: bool, open: bool },
    Gate { in_wall: bool, open: bool },
}

/// What the pictures of a door's upper half are called in its geometry (and those of the lower
/// half `*`).
pub const UPPER: &str = "upper";

/// How one stands in one of its states, by its place among them. None for other blocks.
pub fn pose(shape: Shape, state: usize) -> Option<Pose> {
    let is = |name: &str, value: &str| shape.says(state, name) == value;
    let open = is("open", "true");
    match shape {
        Shape::Door(_) => Some(Pose::Door { upper: is("half", "upper"), right: is("hinge", "right"), open }),
        Shape::Trapdoor(_) => Some(Pose::Trapdoor { top: is("half", "top"), open }),
        Shape::Gate => Some(Pose::Gate { in_wall: is("in_wall", "true"), open }),
        _ => None,
    }
}

/// A state for each way such a block stands, all facing north, without redstone power and dry:
/// first the one its item looks like. None for other blocks.
pub fn looks(shape: Shape) -> Vec<usize> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let plain = |s: &usize| shape.says(*s, "facing") == "north" && shape.says(*s, "powered") == "false" && shape.says(*s, "waterlogged") != "true";
    let mut states: Vec<usize> = (0..count).filter(|&s| pose(shape, s).is_some()).filter(plain).collect();
    states.sort_by_key(|&s| match pose(shape, s) {
        Some(Pose::Door { upper, right, open }) => upper || right || open,
        Some(Pose::Trapdoor { top, open }) => top || open,
        Some(Pose::Gate { in_wall, open }) => in_wall || open,
        None => true,
    });
    states
}

type Box3 = ([f32; 3], [f32; 3]);

impl Pose {
    /// The boxes it is made of, in sixteenths of a block, for one that faces north.
    fn parts(self) -> Vec<Box3> {
        match self {
            // Shut it stands across from the way it faces, open on the side of its hinge.
            Pose::Door { open: false, .. } | Pose::Trapdoor { open: true, .. } => vec![([0.0, 0.0, 13.0], [16.0; 3])],
            Pose::Door { right: false, .. } => vec![([0.0; 3], [3.0, 16.0, 16.0])],
            Pose::Door { .. } => vec![([13.0, 0.0, 0.0], [16.0; 3])],
            Pose::Trapdoor { top, .. } => {
                let y = if top { 13.0 } else { 0.0 };
                vec![([0.0, y, 0.0], [16.0, y + 3.0, 16.0])]
            }
            Pose::Gate { in_wall, open } => {
                let y = if in_wall { -3.0 } else { 0.0 };
                let part = |x: [f32; 2], up: [f32; 2], z: [f32; 2]| ([x[0], up[0] + y, z[0]], [x[1], up[1] + y, z[1]]);
                let both = |x: [f32; 2], up: [f32; 2], z: [f32; 2]| [part(x, up, z), part([16.0 - x[1], 16.0 - x[0]], up, z)];
                let (low, high) = ([6.0, 9.0], [12.0, 15.0]);
                let mut out = both([0.0, 2.0], [5.0, 16.0], [7.0, 9.0]).to_vec();
                if open {
                    // Its halves point the way it faces.
                    out.extend(both([0.0, 2.0], [6.0, 15.0], [1.0, 3.0]));
                    out.extend([low, high].into_iter().flat_map(|up| both([0.0, 2.0], up, [3.0, 7.0])));
                } else {
                    out.push(part([6.0, 10.0], [6.0, 15.0], [7.0, 9.0]));
                    out.extend([low, high].into_iter().flat_map(|up| both([2.0, 6.0], up, [7.0, 9.0])));
                }
                out
            }
        }
    }

    /// What one walks against: nothing in an open gate, and a shut one is too high to jump over.
    pub fn walked(self) -> Vec<Box3> {
        match self {
            Pose::Gate { open: true, .. } => Vec::new(),
            Pose::Gate { .. } => vec![([0.0, 0.0, 6.0], [16.0, 24.0, 10.0])],
            _ => self.parts(),
        }
    }

    /// The box one points at.
    pub fn pointed(self) -> Box3 {
        match self {
            Pose::Gate { in_wall, .. } => ([0.0, 0.0, 6.0], [16.0, if in_wall { 13.0 } else { 16.0 }, 10.0]),
            _ => self.parts()[0],
        }
    }

    /// The boxes with their pictures: the one of a door's upper half is the picture 1, every
    /// other one 0. Faces that lie against another box are left out.
    pub fn elements(self) -> Vec<Element> {
        let key = matches!(self, Pose::Door { upper: true, .. }) as usize;
        let parts = self.parts();
        let element = |&(from, to): &Box3| {
            let faces = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East].into_iter().filter(|&face| {
                let (axis, up) = side(face);
                !parts.iter().any(|(a, b)| {
                    let touches = if up { a[axis] == to[axis] } else { b[axis] == from[axis] };
                    touches && (0..3).all(|i| i == axis || (a[i] <= from[i] && to[i] <= b[i]))
                })
            });
            let faces = faces.filter_map(|face| Some((face, FaceTex { key, uv: self.picture(face, from, to)?, rotation: 0 }))).collect();
            Element { from, to, rotation: None, faces }
        };
        parts.iter().map(element).collect()
    }

    /// The part of the picture on one face of one of its boxes. None for a face that is not
    /// drawn: the one between the halves of a door.
    fn picture(self, face: Face, from: [f32; 3], to: [f32; 3]) -> Option<[f32; 4]> {
        Some(match self {
            Pose::Door { upper, right, open } => {
                // The picture begins at the hinge, seen from either side.
                let (whole, mirrored) = ([0.0, 0.0, 16.0, 16.0], [16.0, 0.0, 0.0, 16.0]);
                let (first, last) = if right { (mirrored, whole) } else { (whole, mirrored) };
                match (face, open) {
                    (Face::Down, _) if upper => return None,
                    (Face::Up, _) if !upper => return None,
                    (Face::South, false) => first,
                    (Face::North, false) => last,
                    // (The hinge of an open one is in the south.)
                    (Face::East, true) => whole,
                    (Face::West, true) => mirrored,
                    // The narrow sides have the columns next to the hinge, and above and below
                    // one that is shut are the first and the last rows.
                    (Face::Down, false) => [first[0], 16.0, first[2], 13.0],
                    (Face::Up, false) => [first[0], 3.0, first[2], 0.0],
                    (Face::West, false) => [3.0, 0.0, 0.0, 16.0],
                    _ => [0.0, 0.0, 3.0, 16.0],
                }
            }
            // The first row of a trapdoor's picture lies at its hinge, which is in the south.
            Pose::Trapdoor { open: false, .. } => match face {
                Face::Up => [0.0, 16.0, 16.0, 0.0],
                Face::Down => [0.0, 0.0, 16.0, 16.0],
                _ => [0.0, 0.0, 16.0, 3.0],
            },
            Pose::Trapdoor { top, .. } => match (face, top) {
                (Face::North | Face::South, false) => [0.0, 16.0, 16.0, 0.0],
                (Face::North | Face::South, true) => [16.0, 0.0, 0.0, 16.0],
                (Face::Up, false) => [0.0, 3.0, 16.0, 0.0],
                (Face::Up, true) => [16.0, 3.0, 0.0, 0.0],
                (Face::Down, false) => [0.0, 0.0, 16.0, 3.0],
                (Face::Down, true) => [16.0, 0.0, 0.0, 3.0],
                (_, false) => [0.0, 16.0, 3.0, 0.0],
                (_, true) => [0.0, 0.0, 3.0, 16.0],
            },
            // (One in a wall has the same parts of the picture as one that is not.)
            Pose::Gate { in_wall, .. } => {
                let up = |v: [f32; 3]| [v[0], v[1] + if in_wall { 3.0 } else { 0.0 }, v[2]];
                face.default_uv(up(from), up(to))
            }
        })
    }

    /// The name of its geometry on Bedrock and that of the file (there is one `_` in it, and
    /// two in those of models).
    pub fn geometry(self) -> String {
        let one = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
        match self {
            Pose::Door { upper, right, open } => {
                format!("flint_door{}{}{}", one(upper, "top", "low"), one(right, "right", "left"), one(open, "open", ""))
            }
            Pose::Trapdoor { top, open } => format!("flint_trapdoor{}{}", one(top, "top", "low"), one(open, "open", "")),
            Pose::Gate { in_wall, open } => format!("flint_gate{}{}", one(in_wall, "wall", ""), one(open, "open", "")),
        }
    }
}

/// The axis a face lies across, and whether it is on its upper end.
fn side(face: Face) -> (usize, bool) {
    match face {
        Face::West => (0, false),
        Face::East => (0, true),
        Face::Down => (1, false),
        Face::Up => (1, true),
        Face::North => (2, false),
        Face::South => (2, true),
    }
}

/// What the name of one of the game's models has after the block's own, the folder the pack has
/// the block's in, and the game's model it takes its form from.
type JavaModel = (&'static str, &'static str, &'static str);

/// The models one needs on Java. (The first of a trapdoor or a gate is the one its item has too,
/// and is in no folder. The item of a door is a flat picture.)
pub fn java_models(shape: Shape) -> &'static [JavaModel] {
    match shape {
        Shape::Door(_) => &[
            ("_bottom_left", "door_bottom_left/", "door_bottom_left"),
            ("_bottom_left_open", "door_bottom_left_open/", "door_bottom_left_open"),
            ("_bottom_right", "door_bottom_right/", "door_bottom_right"),
            ("_bottom_right_open", "door_bottom_right_open/", "door_bottom_right_open"),
            ("_top_left", "door_top_left/", "door_top_left"),
            ("_top_left_open", "door_top_left_open/", "door_top_left_open"),
            ("_top_right", "door_top_right/", "door_top_right"),
            ("_top_right_open", "door_top_right_open/", "door_top_right_open"),
        ],
        Shape::Trapdoor(_) => &[
            ("_bottom", "", "template_orientable_trapdoor_bottom"),
            ("_top", "trapdoor_top/", "template_orientable_trapdoor_top"),
            ("_open", "trapdoor_open/", "template_orientable_trapdoor_open"),
        ],
        Shape::Gate => &[
            ("", "", "template_fence_gate"),
            ("_open", "gate_open/", "template_fence_gate_open"),
            ("_wall", "gate_wall/", "template_fence_gate_wall"),
            ("_wall_open", "gate_wall_open/", "template_fence_gate_wall_open"),
        ],
        _ => &[],
    }
}

/// The folder of the model one of its states has on Java, and how far that is turned (degrees
/// about x, then about y).
pub fn java_model(shape: Shape, state: usize) -> (&'static str, (u32, u32)) {
    let (model, turned) = swing_model(shape, state, true);
    (java_models(shape).iter().find(|m| m.0 == model).map_or("", |m| m.1), turned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::{Opens, registry};

    const ALL: [(Shape, &str); 7] = [
        (Shape::Door(Opens::Wood), "oak_door"),
        (Shape::Door(Opens::Copper), "waxed_copper_door"),
        (Shape::Door(Opens::Iron), "iron_door"),
        (Shape::Trapdoor(Opens::Wood), "oak_trapdoor"),
        (Shape::Trapdoor(Opens::Copper), "waxed_copper_trapdoor"),
        (Shape::Trapdoor(Opens::Iron), "iron_trapdoor"),
        (Shape::Gate, "oak_fence_gate"),
    ];

    /// How many quarter turns, clockwise from above, one that faces north is turned.
    fn quarters(shape: Shape, state: usize) -> usize {
        ["north", "east", "south", "west"].iter().position(|way| *way == shape.says(state, "facing")).unwrap()
    }

    /// A box turned so.
    fn turned((from, to): Box3, by: usize) -> Box3 {
        (0..by).fold((from, to), |(a, b), _| ([16.0 - b[2], a[1], a[0]], [16.0 - a[2], b[1], b[0]]))
    }

    /// Their states are vanilla's, and one walks against them and points at them as at those.
    #[test]
    fn they_have_the_boxes_vanillas_have() {
        let reg = registry();
        for (shape, name) in ALL {
            let b = reg.block(name).unwrap();
            for s in 0..b.state_count() as usize {
                let state = b.base + s as u16;
                for (property, value) in reg.props(state) {
                    assert_eq!(shape.says(s, property), value, "{name} {s} {property}");
                }
                let (pose, by) = (pose(shape, s).unwrap(), quarters(shape, s));
                let vanilla: Vec<Box3> = reg.shapes[reg.info(state).shape as usize]
                    .iter()
                    .map(|b| ([b[0], b[1], b[2]].map(|v| v * 16.0), [b[3], b[4], b[5]].map(|v| v * 16.0)))
                    .collect();
                assert_eq!(pose.walked().into_iter().map(|b| turned(b, by)).collect::<Vec<_>>(), vanilla, "{:?}", reg.props(state).collect::<Vec<_>>());
                let outline = crate::data::outlines::bounds(state, [0; 3]).unwrap().map(|v| (v * 16.0) as f32);
                let (from, to) = turned(pose.pointed(), by);
                assert_eq!([from[0], from[1], from[2], to[0], to[1], to[2]], outline, "{name} {s}");
            }
        }
        for (shape, first, count) in [
            (Shape::Door(Opens::Wood), Pose::Door { upper: false, right: false, open: false }, 8),
            (Shape::Trapdoor(Opens::Wood), Pose::Trapdoor { top: false, open: false }, 4),
            (Shape::Gate, Pose::Gate { in_wall: false, open: false }, 4),
        ] {
            let poses: Vec<Pose> = looks(shape).into_iter().filter_map(|s| pose(shape, s)).collect();
            assert_eq!((poses[0], poses.len()), (first, count));
            assert_eq!(poses.iter().map(|p| p.geometry()).collect::<std::collections::BTreeSet<_>>().len(), count);
        }
        assert!(looks(Shape::Cube).is_empty() && looks(Shape::Stairs).is_empty());
    }

    /// A door's picture begins at its hinge on both sides, open and shut, and its hinge stays
    /// where it is; a trapdoor's begins at its hinge as well.
    #[test]
    fn pictures_begin_at_the_hinge() {
        // Where the column 0 of the picture is on a face.
        let first_column = |e: &Element, face: Face| {
            let uv = e.faces.iter().find(|(f, _)| *f == face).unwrap().1.uv;
            let left = match face {
                Face::North => [e.to[0], e.from[2]],
                Face::South => [e.from[0], e.to[2]],
                Face::West => [e.from[0], e.from[2]],
                _ => [e.to[0], e.to[2]],
            };
            let right = match face {
                Face::North => [e.from[0], e.from[2]],
                Face::South => [e.to[0], e.to[2]],
                Face::West => [e.from[0], e.to[2]],
                _ => [e.to[0], e.from[2]],
            };
            if uv[0] == 0.0 { left } else { right }
        };
        for (right, x) in [(false, 0.0), (true, 16.0)] {
            for upper in [false, true] {
                let near = |[a, b]: [f32; 2]| (a - x).abs() <= 3.0 && (b - 16.0).abs() <= 3.0;
                let shut = &Pose::Door { upper, right, open: false }.elements()[0];
                let open = &Pose::Door { upper, right, open: true }.elements()[0];
                assert!([Face::North, Face::South].iter().all(|&f| near(first_column(shut, f))), "{right}");
                assert!([Face::West, Face::East].iter().all(|&f| near(first_column(open, f))), "{right}");
                // Nothing is drawn between the halves.
                let ends = |e: &Element| (e.faces.iter().any(|f| f.0 == Face::Down), e.faces.iter().any(|f| f.0 == Face::Up));
                assert_eq!((ends(shut), ends(open)), ((!upper, upper), (!upper, upper)));
                assert!(shut.faces.iter().chain(&open.faces).all(|(_, t)| t.key == upper as usize));
            }
        }
        for (top, v) in [(false, 16.0), (true, 0.0)] {
            let open = &Pose::Trapdoor { top, open: true }.elements()[0];
            assert!(open.faces.iter().filter(|f| matches!(f.0, Face::North | Face::South)).all(|f| f.1.uv[1] == v), "the first row is at the hinge");
            let shut = &Pose::Trapdoor { top, open: false }.elements()[0];
            let v = |face| shut.faces.iter().find(|f| f.0 == face).unwrap().1.uv[1];
            assert_eq!((v(Face::Up), v(Face::Down)), (16.0, 0.0), "its hinge is in the south");
        }
        // A shut gate's bars end in its posts, and those faces are not drawn.
        let gate = Pose::Gate { in_wall: false, open: false }.elements();
        assert_eq!(gate.iter().map(|e| e.faces.len()).collect::<Vec<_>>(), [6, 6, 6, 4, 4, 4, 4]);
        assert_eq!(Pose::Gate { in_wall: true, open: true }.elements().iter().map(|e| e.from[1]).fold(16.0, f32::min), 2.0);
    }

    /// The models on Java: each state has one of them, in the folder the pack has it in.
    #[test]
    fn each_state_has_a_model_on_java() {
        for (shape, name) in ALL {
            let count = registry().block(name).unwrap().state_count() as usize;
            let used: std::collections::BTreeSet<_> = (0..count).map(|s| java_model(shape, s).0).collect();
            assert_eq!(used, java_models(shape).iter().map(|m| m.1).collect());
        }
        let at = |shape: Shape, want: &[(&str, &str)]| {
            let count: usize = shape.properties().unwrap().iter().map(|p| p.1.len()).product();
            java_model(shape, (0..count).find(|&s| want.iter().all(|(k, v)| shape.says(s, k) == *v)).unwrap())
        };
        let door = Shape::Door(Opens::Wood);
        // As the game's `blockstates` have them.
        assert_eq!(at(door, &[("facing", "east"), ("half", "lower"), ("hinge", "left"), ("open", "false")]), ("door_bottom_left/", (0, 0)));
        assert_eq!(at(door, &[("facing", "north"), ("half", "upper"), ("hinge", "right"), ("open", "true")]), ("door_top_right_open/", (0, 180)));
        assert_eq!(at(door, &[("facing", "west"), ("half", "lower"), ("hinge", "left"), ("open", "true")]), ("door_bottom_left_open/", (0, 270)));
        assert_eq!(at(Shape::Trapdoor(Opens::Iron), &[("facing", "east"), ("half", "top"), ("open", "true")]), ("trapdoor_open/", (180, 270)));
        assert_eq!(at(Shape::Gate, &[("facing", "east"), ("in_wall", "true"), ("open", "true")]), ("gate_wall_open/", (0, 270)));
    }
}
