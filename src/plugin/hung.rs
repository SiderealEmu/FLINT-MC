//! Ladders, chains and lanterns of plugins' own (`Shape::is_hung`): how they are drawn on both
//! editions, and what a Bedrock player walks against and points at.
//!
//! To the game they are vanilla's (`data::blocks`). A Java client is shown something else of the same
//! form (`data::java_blocks`), and its pack has the game's own models with the block's picture, which
//! is laid out as the game's. A Bedrock client gets a geometry for each form, which it turns.

use super::models::{Element, Face, FaceTex};
use crate::data::blocks::Shape;
use crate::skin::image::Image;

/// What one has the form of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// A sheet in front of the wall it hangs on. It faces north.
    Ladder,
    /// Two crossed sheets, upright.
    Chain,
    Lantern {
        hanging: bool,
    },
}

/// How one hangs in one of its states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub form: Form,
    /// The way it is turned: where a ladder faces, or the axis a chain runs along.
    pub way: &'static str,
}

/// A box between two corners, in sixteenths of a block.
type Box3 = ([f32; 3], [f32; 3]);

/// How one hangs in one of its states, by its place among them. None for other blocks.
pub fn pose(shape: Shape, state: usize) -> Option<Pose> {
    let (form, way) = match shape {
        Shape::Ladder => (Form::Ladder, shape.says(state, "facing")),
        Shape::Chain => (Form::Chain, shape.says(state, "axis")),
        Shape::Lantern => (Form::Lantern { hanging: shape.says(state, "hanging") == "true" }, ""),
        _ => return None,
    };
    Some(Pose { form, way })
}

/// Its states that are not in water, the one its item looks like first.
pub fn dry_states(shape: Shape) -> Vec<usize> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let mut states: Vec<usize> = (0..count).filter(|&s| shape.says(s, "waterlogged") != "true").collect();
    states.sort_by_key(|&s| !matches!((shape.says(s, "facing"), shape.says(s, "axis"), shape.says(s, "hanging")), ("north", ..) | (_, "y", _) | (.., "false")));
    states
}

impl Form {
    /// The box one points at.
    pub fn pointed(self) -> Box3 {
        match self {
            Form::Ladder => ([0.0, 0.0, 13.0], [16.0; 3]),
            Form::Chain => ([6.5, 0.0, 6.5], [9.5, 16.0, 9.5]),
            Form::Lantern { hanging } => {
                let up = hanging as u8 as f32;
                ([5.0, up, 5.0], [11.0, 9.0 + up, 11.0])
            }
        }
    }

    /// The boxes one walks against: none for a ladder, which a Java client is shown a vine for.
    pub fn walked(self) -> Vec<Box3> {
        match self {
            Form::Ladder => Vec::new(),
            Form::Chain => vec![self.pointed()],
            Form::Lantern { hanging } => {
                let up = hanging as u8 as f32;
                vec![([5.0, up, 5.0], [11.0, 7.0 + up, 11.0]), ([6.0, 7.0 + up, 6.0], [10.0, 9.0 + up, 10.0])]
            }
        }
    }

    /// Its boxes with the picture on them, as in the game's own models.
    pub fn elements(self) -> Vec<Element> {
        let tex = |uv: [f32; 4]| FaceTex { key: 0, uv, rotation: 0 };
        // Two sheets that cross in the middle, `width` 3, with the part of the picture on each.
        let crossed = |(low, high): (f32, f32), one: [f32; 4], (from, to): (f32, f32), other: [f32; 4]| {
            let turned = Some((1, 45.0, [8.0; 3]));
            let back = |[a, b, c, d]: [f32; 4]| [c, b, a, d];
            [
                Element { from: [6.5, low, 8.0], to: [9.5, high, 8.0], rotation: turned, faces: vec![(Face::North, tex(back(one))), (Face::South, tex(one))] },
                Element { from: [8.0, from, 6.5], to: [8.0, to, 9.5], rotation: turned, faces: vec![(Face::West, tex(back(other))), (Face::East, tex(other))] },
            ]
        };
        match self {
            Form::Ladder => vec![Element {
                from: [0.0, 0.0, 15.2],
                to: [16.0, 16.0, 15.2],
                rotation: None,
                faces: vec![(Face::North, tex([0.0, 0.0, 16.0, 16.0])), (Face::South, tex([16.0, 0.0, 0.0, 16.0]))],
            }],
            Form::Chain => crossed((0.0, 16.0), [0.0, 0.0, 3.0, 16.0], (0.0, 16.0), [3.0, 0.0, 6.0, 16.0]).into(),
            Form::Lantern { hanging } => {
                let part = |(from, to): Box3, side: [f32; 4], end: [f32; 4]| {
                    let faces = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East];
                    let faces = faces.map(|face| (face, tex(if matches!(face, Face::Down | Face::Up) { end } else { side })));
                    Element { from, to, rotation: None, faces: faces.to_vec() }
                };
                let boxes = self.walked();
                let mut all = vec![part(boxes[0], [0.0, 2.0, 6.0, 9.0], [0.0, 9.0, 6.0, 15.0]), part(boxes[1], [1.0, 0.0, 5.0, 2.0], [1.0, 10.0, 5.0, 14.0])];
                // Its handle, or the chain it hangs on.
                all.extend(if hanging {
                    crossed((11.0, 15.0), [11.0, 1.0, 14.0, 5.0], (10.0, 16.0), [11.0, 6.0, 14.0, 12.0])
                } else {
                    crossed((9.0, 11.0), [11.0, 1.0, 14.0, 3.0], (9.0, 11.0), [11.0, 10.0, 14.0, 12.0])
                });
                all
            }
        }
    }

    /// The name of its geometry on Bedrock and that of the file (with one `_`, as `doors` has it).
    pub fn geometry(self) -> &'static str {
        match self {
            Form::Ladder => "flint_ladder",
            Form::Chain => "flint_chain",
            Form::Lantern { hanging: false } => "flint_lantern",
            Form::Lantern { hanging: true } => "flint_lanternhanging",
        }
    }
}

/// The models one needs on Java: the folder the pack has each in, and the game's own that it takes
/// its form from. The first is the one its first state has.
pub fn java_models(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Ladder => &[("ladder/", "ladder")],
        Shape::Chain => &[("chain/", "template_chain")],
        Shape::Lantern => &[("lantern/", "template_lantern"), ("lantern_hanging/", "template_hanging_lantern")],
        _ => &[],
    }
}

/// The names of the picture in those models.
pub fn java_pictures(shape: Shape) -> &'static [&'static str] {
    match shape {
        Shape::Lantern => &["lantern"],
        // (The particles of the game's ladder are named apart, and those of a chain are the chain.)
        _ => &["particle", "texture"],
    }
}

/// The folder of the model one of its states has on Java, and how far that is turned (degrees
/// about x, then about y).
pub fn java_model(shape: Shape, state: usize) -> (&'static str, (u32, u32)) {
    let Some(pose) = pose(shape, state) else { return ("", (0, 0)) };
    let turned = match (pose.form, pose.way) {
        (Form::Ladder, "east") => (0, 90),
        (Form::Ladder, "south") => (0, 180),
        (Form::Ladder, "west") => (0, 270),
        (Form::Chain, "x") => (90, 90),
        (Form::Chain, "z") => (90, 0),
        _ => (0, 0),
    };
    (java_models(shape)[(pose.form == Form::Lantern { hanging: true }) as usize].0, turned)
}

/// The picture of the item of one that has none of its own, from the block's: a ladder's is the
/// same, a chain's hangs in the middle, and a lantern's has the front of the lantern with its handle.
pub fn icon(shape: Shape, picture: &[u8]) -> Vec<u8> {
    let Ok(from) = Image::decode_png(picture) else { return picture.to_vec() };
    // (Of twice the size, since a chain is an odd number of pixels wide.)
    let k = (from.w / 16).max(1);
    let mut icon = Image::new(32 * k, 32 * k);
    let mut put = |[x, y, w, h]: [u32; 4], [to_x, to_y]: [u32; 2]| {
        icon.blit(&from, [x * k, y * k, w * k, h * k], [to_x * k, to_y * k, 2 * w * k, 2 * h * k], false);
    };
    match shape {
        Shape::Chain => put([0, 0, 3, 16], [13, 0]),
        Shape::Lantern => {
            put([11, 1, 3, 2], [13, 5]);
            put([1, 0, 4, 2], [12, 9]);
            put([0, 2, 6, 7], [10, 13]);
        }
        _ => return picture.to_vec(),
    }
    icon.encode_png()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Shape; 3] = [Shape::Ladder, Shape::Chain, Shape::Lantern];

    /// Each state has one of the models, turned as the game's `blockstates` turn it, water or not, and
    /// the state its item looks like comes first.
    #[test]
    fn every_state_has_a_model() {
        for (shape, count) in ALL.into_iter().zip([4, 3, 2]) {
            assert!(shape.is_hung());
            let states = dry_states(shape);
            assert_eq!(states.len(), count);
            assert_eq!(java_model(shape, states[0]), (java_models(shape)[0].0, (0, 0)), "{shape:?}");
            let used: std::collections::BTreeSet<_> = states.iter().map(|&s| java_model(shape, s)).collect();
            assert_eq!(used.len(), count, "each looks another way");
            for &s in &states {
                let wet = shape.with(s, "waterlogged", "true");
                assert_eq!((pose(shape, wet), java_model(shape, wet)), (pose(shape, s), java_model(shape, s)));
                assert!(wet != s && !states.contains(&wet));
            }
        }
        assert_eq!(pose(Shape::Panel, 0), None);
        assert_eq!(java_model(Shape::Chain, Shape::Chain.with(0, "axis", "x")), ("chain/", (90, 90)));
    }

    /// What one walks against and points at is the game's own, and nothing drawn is far from it.
    #[test]
    fn boxes_are_the_games() {
        let reg = crate::data::blocks::registry();
        let of = |name: &str, props: &[(&str, &str)]| {
            let s = props.iter().fold(reg.block(name).unwrap().default, |s, (k, v)| reg.with_prop(s, k, v));
            let [a, b, c, d, e, f] = crate::data::outlines::bounds(s, [0; 3]).unwrap().map(|v| v as f32 * 16.0);
            ([a, b, c], [d, e, f])
        };
        for (form, state) in [
            (Form::Ladder, of("ladder", &[("facing", "north")])),
            (Form::Chain, of("iron_chain", &[("axis", "y")])),
            (Form::Lantern { hanging: false }, of("lantern", &[("hanging", "false")])),
            (Form::Lantern { hanging: true }, of("lantern", &[("hanging", "true")])),
        ] {
            assert_eq!(form.pointed(), state, "{form:?}");
            assert!(form.elements().iter().all(|e| (0..3).all(|i| e.from[i] <= e.to[i] && e.from[i] >= 0.0 && e.to[i] <= 16.0)));
        }
    }

    /// The items of chains and lanterns show the thing, not the sheet its parts are on.
    #[test]
    fn items_show_the_thing() {
        let mut sheet = Image::new(16, 16);
        for (i, px) in sheet.rgba.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[i as u8 % 16, i as u8 / 16, 9, 255]);
        }
        let png = sheet.encode_png();
        assert_eq!(icon(Shape::Ladder, &png), png);
        let at = |shape: Shape, x: u32, y: u32| {
            let icon = Image::decode_png(&icon(shape, &png)).unwrap();
            assert_eq!((icon.w, icon.h), (32, 32));
            let i = (y * 32 + x) as usize * 4;
            <[u8; 4]>::try_from(&icon.rgba[i..i + 4]).unwrap()
        };
        assert_eq!((at(Shape::Chain, 13, 0), at(Shape::Chain, 18, 31), at(Shape::Chain, 19, 0)[3]), ([0, 0, 9, 255], [2, 15, 9, 255], 0));
        assert_eq!((at(Shape::Lantern, 10, 13), at(Shape::Lantern, 21, 26), at(Shape::Lantern, 9, 20)[3]), ([0, 2, 9, 255], [5, 8, 9, 255], 0));
        assert_eq!(icon(Shape::Chain, b"no picture"), b"no picture");
    }
}
