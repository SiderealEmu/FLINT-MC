//! Pressure plates and rails of plugins' own (`Shape::Plate` and `Shape::Rail`): how they are drawn
//! on both editions, and what a Bedrock player points at.
//!
//! To the game they are vanilla's (`data::blocks`). A Java client is shown something else that lies
//! as flat (`data::java_blocks`), and its pack has the game's own models with the block's pictures.
//! A Bedrock client gets a geometry for each form they have, which it turns. The picture is
//! `texture`, or `top` for a plate that is pressed, a rail that goes round a corner and one of the
//! other kinds that has power.

use super::models::{Element, Face, FaceTex};
use crate::data::blocks::Shape;

/// What one has the form of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Plate {
        pressed: bool,
    },
    /// Flat on the ground: a rail that goes straight on, or round a corner.
    Rail,
    /// A rail that goes up, to the south or to the north.
    Slope {
        south: bool,
    },
}

/// How one lies in one of its states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub form: Form,
    /// How many quarter turns it is turned, clockwise from above.
    pub turns: u32,
    /// It has the block's other picture.
    pub other: bool,
}

pub fn is_laid(shape: Shape) -> bool {
    matches!(shape, Shape::Plate(_) | Shape::Rail(_))
}

/// How one lies in one of its states, by its place among them. None for other blocks.
pub fn pose(shape: Shape, state: usize) -> Option<Pose> {
    let on = shape.is_on(state);
    match shape {
        Shape::Plate(_) => Some(Pose { form: Form::Plate { pressed: on }, turns: 0, other: on }),
        Shape::Rail(_) => {
            // (As the game's `blockstates` have it: a corner's picture goes from the south to the
            // east, and those that go up lie the same way up the picture.)
            let (form, turns, corner) = match shape.says(state, "shape") {
                "east_west" => (Form::Rail, 1, false),
                "ascending_north" => (Form::Slope { south: false }, 0, false),
                "ascending_east" => (Form::Slope { south: false }, 1, false),
                "ascending_south" => (Form::Slope { south: true }, 0, false),
                "ascending_west" => (Form::Slope { south: true }, 1, false),
                "south_east" => (Form::Rail, 0, true),
                "south_west" => (Form::Rail, 1, true),
                "north_west" => (Form::Rail, 2, true),
                "north_east" => (Form::Rail, 3, true),
                _ => (Form::Rail, 0, false),
            };
            Some(Pose { form, turns, other: on || corner })
        }
        _ => None,
    }
}

/// Its states that are not in water, the one its item looks like first: a plate nobody presses,
/// or a rail without power that runs from the north to the south.
pub fn dry_states(shape: Shape) -> Vec<usize> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let mut states: Vec<usize> = (0..count).filter(|&s| shape.says(s, "waterlogged") != "true").collect();
    states.sort_by_key(|&s| (shape.is_on(s), !matches!(shape.says(s, "shape"), "" | "north_south")));
    states
}

impl Form {
    /// The box one points at, in sixteenths of a block. Nobody bumps into any of them.
    pub fn pointed(self) -> ([f32; 3], [f32; 3]) {
        match self {
            Form::Plate { pressed } => ([1.0, 0.0, 1.0], [15.0, if pressed { 0.5 } else { 1.0 }, 15.0]),
            Form::Rail => ([0.0; 3], [16.0, 2.0, 16.0]),
            Form::Slope { .. } => ([0.0; 3], [16.0, 8.0, 16.0]),
        }
    }

    /// Its boxes with the picture on them, as in the game's own models.
    pub fn elements(self) -> Vec<Element> {
        let tex = |uv: [f32; 4]| FaceTex { key: 0, uv, rotation: 0 };
        // A rail has no thickness, and its picture on both sides.
        let sheet = vec![(Face::Up, tex([0.0, 0.0, 16.0, 16.0])), (Face::Down, tex([0.0, 16.0, 16.0, 0.0]))];
        let (from, to, rotation, faces) = match self {
            Form::Plate { .. } => {
                let (from, to) = self.pointed();
                let faces = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East].map(|face| match face {
                    Face::Down | Face::Up => (face, tex([1.0, 1.0, 15.0, 15.0])),
                    _ => (face, tex([1.0, 15.0, 15.0, 15.0 + to[1]])),
                });
                (from, to, None, faces.to_vec())
            }
            Form::Rail => ([0.0, 1.0, 0.0], [16.0, 1.0, 16.0], None, sheet),
            // At half a right angle it is so much longer.
            Form::Slope { south } => {
                let half = 8.0 * std::f32::consts::SQRT_2;
                ([0.0, 9.0, 8.0 - half], [16.0, 9.0, 8.0 + half], Some((0, if south { -45.0 } else { 45.0 }, [8.0, 9.0, 8.0])), sheet)
            }
        };
        vec![Element { from, to, rotation, faces }]
    }

    /// The name of its geometry on Bedrock and that of the file (with one `_`, as `doors` has it).
    pub fn geometry(self) -> &'static str {
        match self {
            Form::Plate { pressed: false } => "flint_plate",
            Form::Plate { pressed: true } => "flint_platepressed",
            Form::Rail => "flint_rail",
            Form::Slope { south: false } => "flint_railnorth",
            Form::Slope { south: true } => "flint_railsouth",
        }
    }
}

/// A model one needs on Java: the folder the pack has it in, the game's own that it takes its form
/// from, and whether it has the block's other picture.
type JavaModel = (&'static str, &'static str, bool);

/// The models one needs on Java. (The first of a plate is the one its item has too, and is in no
/// folder. The item of a rail is a flat picture.)
pub fn java_models(shape: Shape) -> &'static [JavaModel] {
    use crate::data::blocks::Rails;
    match shape {
        Shape::Plate(_) => &[("", "pressure_plate_up", false), ("plate_pressed/", "pressure_plate_down", true)],
        Shape::Rail(Rails::Plain) => &[
            ("rail/", "rail_flat", false),
            ("rail_corner/", "rail_curved", true),
            ("rail_north/", "template_rail_raised_ne", false),
            ("rail_south/", "template_rail_raised_sw", false),
        ],
        Shape::Rail(_) => &[
            ("rail/", "rail_flat", false),
            ("rail_north/", "template_rail_raised_ne", false),
            ("rail_south/", "template_rail_raised_sw", false),
            ("rail_on/", "rail_flat", true),
            ("rail_north_on/", "template_rail_raised_ne", true),
            ("rail_south_on/", "template_rail_raised_sw", true),
        ],
        _ => &[],
    }
}

/// The folder of the model one of its states has on Java, and how far that is turned (degrees
/// about x, then about y).
pub fn java_model(shape: Shape, state: usize) -> (&'static str, (u32, u32)) {
    let Some(pose) = pose(shape, state) else { return ("", (0, 0)) };
    let parent = |name: &str| match pose.form {
        Form::Plate { pressed } => name == if pressed { "pressure_plate_down" } else { "pressure_plate_up" },
        Form::Rail => name == "rail_flat" || name == "rail_curved",
        Form::Slope { south } => name == if south { "template_rail_raised_sw" } else { "template_rail_raised_ne" },
    };
    let folder = java_models(shape).iter().find(|(_, name, other)| *other == pose.other && parent(name)).map_or("", |m| m.0);
    (folder, (0, pose.turns * 90))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::{Presses, Rails};

    const ALL: [Shape; 7] = [
        Shape::Plate(Presses::Anything),
        Shape::Plate(Presses::Beings),
        Shape::Plate(Presses::Count),
        Shape::Rail(Rails::Plain),
        Shape::Rail(Rails::Powered),
        Shape::Rail(Rails::Activator),
        Shape::Rail(Rails::Detector),
    ];

    /// Where a rail's picture ends lie once it is turned: the middles of its first and last rows
    /// (or for a corner of its last row and its last column).
    fn ends(pose: Pose, corner: bool) -> Vec<[f32; 3]> {
        let e = &pose.form.elements()[0];
        let mid = [8.0, e.from[1], 0.0];
        let mut ends = if corner { vec![[8.0, 1.0, 16.0], [16.0, 1.0, 8.0]] } else { vec![[8.0, mid[1], e.from[2]], [8.0, mid[1], e.to[2]]] };
        for p in &mut ends {
            if let Some((0, angle, o)) = e.rotation {
                // Right-handed about x: up turns to the south.
                let (sin, cos) = angle.to_radians().sin_cos();
                let (y, z) = (p[1] - o[1], p[2] - o[2]);
                (p[1], p[2]) = (o[1] + y * cos - z * sin, o[2] + y * sin + z * cos);
            }
            for _ in 0..pose.turns {
                *p = [16.0 - p[2], p[1], p[0]];
            }
        }
        ends
    }

    /// Every rail leads to where its state says, a pixel above the ground, up to a block higher.
    #[test]
    fn rails_lead_where_they_say() {
        for shape in ALL.into_iter().filter(|s| matches!(s, Shape::Rail(_))) {
            for state in dry_states(shape) {
                let says = shape.says(state, "shape");
                let at = |way: &str, y: f32| match way {
                    "north" => [8.0, y, 0.0],
                    "south" => [8.0, y, 16.0],
                    "east" => [16.0, y, 8.0],
                    _ => [0.0, y, 8.0],
                };
                let (corner, mut want) = match says.split_once('_').unwrap() {
                    ("ascending", up) => {
                        let down = match up {
                            "north" => "south",
                            "south" => "north",
                            "east" => "west",
                            _ => "east",
                        };
                        (false, vec![at(up, 17.0), at(down, 1.0)])
                    }
                    (a, b) => (!matches!(says, "north_south" | "east_west"), vec![at(a, 1.0), at(b, 1.0)]),
                };
                let pose = pose(shape, state).unwrap();
                let mut is = ends(pose, corner);
                for ends in [&mut is, &mut want] {
                    ends.sort_by(|a, b| (a[0].round() as i32, a[2].round() as i32).cmp(&(b[0].round() as i32, b[2].round() as i32)));
                }
                for (a, b) in is.iter().zip(&want) {
                    assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-3), "{shape:?} {says}: {is:?} {want:?}");
                }
                assert_eq!(pose.other, corner || shape.is_on(state));
            }
        }
    }

    /// Each has the models its states name, one for each form with each picture, and the state its
    /// item looks like is the first.
    #[test]
    fn every_state_has_a_model() {
        for shape in ALL {
            let all = java_models(shape);
            let states = dry_states(shape);
            let first = pose(shape, states[0]).unwrap();
            assert_eq!((first.turns, first.other, java_model(shape, states[0]).0), (0, false, all[0].0), "{shape:?}");
            let used: std::collections::BTreeSet<&str> = states.iter().map(|&s| java_model(shape, s).0).collect();
            assert_eq!(used, all.iter().map(|m| m.0).collect());
            for &s in &states {
                let wet = shape.with(s, "waterlogged", "true");
                assert_eq!((pose(shape, wet), java_model(shape, wet)), (pose(shape, s), java_model(shape, s)));
            }
            let forms: std::collections::BTreeSet<Form> = states.iter().filter_map(|&s| pose(shape, s)).map(|p| p.form).collect();
            assert_eq!(forms.iter().map(|f| f.geometry()).collect::<std::collections::BTreeSet<_>>().len(), forms.len());
        }
        assert_eq!(pose(Shape::Thin, 0), None);
        assert_eq!(java_model(Shape::Rail(Rails::Plain), Shape::Rail(Rails::Plain).with(0, "shape", "south_west")), ("rail_corner/", (0, 90)));
    }
}
