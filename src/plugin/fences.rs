//! Fences, walls and panes of plugins' own (`Shape::Fence`, `Shape::Wall` and `Shape::Pane`): how
//! they are drawn on both editions, and what a Bedrock player walks against.
//!
//! To the game they are vanilla's (`data::blocks`). They are put together: a post, and what goes
//! on to each of the four sides. On Java the pack has the game's own models for those parts, with
//! the block's pictures, and says for each state a client is shown (`data::java_blocks`) which of
//! them there are. A Bedrock client gets one geometry with a bone for each part, and for each
//! bone the states it is seen in.

use super::models::{Element, Face, FaceTex};
use crate::data::blocks::{Body, Look, SIDES, Shape, registry};
use crate::data::java_blocks::{conditions, wall_models};

/// What the picture of a pane's narrow sides is called in its geometry (and that of the pane
/// itself `*`).
pub const EDGE: &str = "edge";

/// Whether a shape is one of those that are put together so.
pub fn is_joined(shape: Shape) -> bool {
    matches!(shape, Shape::Fence | Shape::Wall | Shape::Pane)
}

/// The models one needs on Java: the folder the pack has the block's in, and the game's model it
/// takes its form from. (The first of a fence or wall is the one its item has, and is in no
/// folder. The item of a pane is a flat picture.)
pub fn java_models(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Fence => &[("", "fence_inventory"), ("fence_post/", "fence_post"), ("fence_side/", "fence_side")],
        Shape::Wall => &[
            ("", "wall_inventory"),
            ("wall_post/", "template_wall_post"),
            ("wall_side/", "template_wall_side"),
            ("wall_side_tall/", "template_wall_side_tall"),
        ],
        Shape::Pane => &[
            ("pane_post/", "template_glass_pane_post"),
            ("pane_side/", "template_glass_pane_side"),
            ("pane_side_alt/", "template_glass_pane_side_alt"),
            ("pane_noside/", "template_glass_pane_noside"),
            ("pane_noside_alt/", "template_glass_pane_noside_alt"),
        ],
        _ => &[],
    }
}

/// The models one of its states has on Java: the folder of each, and how far it is turned about
/// y. The pictures of fences and walls stay where they are when their models are turned.
pub fn java_parts(shape: Shape, state: usize) -> Vec<(&'static str, u32)> {
    let sides = SIDES.iter().zip(shape.joins(state)).zip([0, 90, 180, 270]);
    match shape {
        Shape::Wall => {
            wall_models(state).into_iter().filter_map(|(part, y)| Some((java_models(shape).iter().find(|m| m.0 == format!("wall{part}/"))?.0, y))).collect()
        }
        Shape::Fence => std::iter::once(("fence_post/", 0)).chain(sides.filter(|((_, joins), _)| *joins).map(|(_, y)| ("fence_side/", y))).collect(),
        _ => {
            // (As the game's `blockstates/glass_pane.json` has them.)
            let side = |((side, joins), _): ((&&str, bool), u32)| match (*side, joins) {
                ("north", true) => ("pane_side/", 0),
                ("east", true) => ("pane_side/", 90),
                ("south", true) => ("pane_side_alt/", 0),
                (_, true) => ("pane_side_alt/", 90),
                ("north", false) => ("pane_noside/", 0),
                ("east", false) => ("pane_noside_alt/", 0),
                ("south", false) => ("pane_noside_alt/", 90),
                (_, false) => ("pane_noside/", 270),
            };
            std::iter::once(("pane_post/", 0)).chain(sides.map(side)).collect()
        }
    }
}

/// A part of one on Bedrock.
pub struct Bone {
    pub name: String,
    pub elements: Vec<Element>,
    /// In which of its states it is there: when this property has this value. (None: in all.)
    pub when: Option<(&'static str, &'static str)>,
}

type Box3 = ([f32; 3], [f32; 3]);

/// A box turned about the middle, by quarter turns clockwise from above.
fn turned((from, to): Box3, by: usize) -> Box3 {
    (0..by).fold((from, to), |(a, b), _| ([16.0 - b[2], a[1], a[0]], [16.0 - a[2], b[1], b[0]]))
}

/// The sides of a block clockwise from the north.
const AROUND: [Face; 4] = [Face::North, Face::East, Face::South, Face::West];

/// A box with pictures that lie as on a full block, without the faces that nobody sees.
fn plain((from, to): Box3, hidden: &[Face]) -> Element {
    let faces = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East];
    let shown = faces.into_iter().filter(|face| !hidden.contains(face));
    Element { from, to, rotation: None, faces: shown.map(|face| (face, FaceTex { key: 0, uv: face.default_uv(from, to), rotation: 0 })).collect() }
}

/// A part of a pane. The picture lies across all of it, and goes the same way on both sides.
/// (The game turns the picture of the edge with a pane that runs east to west; here it is
/// squeezed instead, as it cannot be turned by a quarter.)
fn pane((from, to): Box3, shown: &[Face]) -> Element {
    let uv = |face| match face {
        Face::North => [to[0], 0.0, from[0], 16.0],
        Face::South => [from[0], 0.0, to[0], 16.0],
        Face::West => [16.0 - from[2], 0.0, 16.0 - to[2], 16.0],
        Face::East => [16.0 - to[2], 0.0, 16.0 - from[2], 16.0],
        _ if to[0] - from[0] == to[2] - from[2] => [7.0, 7.0, 9.0, 9.0],
        _ => [7.0, 0.0, 9.0, 7.0],
    };
    let key = |face| matches!(face, Face::Up | Face::Down) as usize;
    Element { from, to, rotation: None, faces: shown.iter().map(|&face| (face, FaceTex { key: key(face), uv: uv(face), rotation: 0 })).collect() }
}

/// The parts one is put together from on Bedrock.
pub fn bones(shape: Shape) -> Vec<Bone> {
    let bone = |name: String, elements, when| Bone { name, elements, when };
    let sides = || SIDES.into_iter().zip(AROUND).enumerate();
    match shape {
        Shape::Fence => {
            let post = bone("post".into(), vec![plain(([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]), &[])], None);
            // (Its bars end in its post and in what it goes on to.)
            let bars = |(by, (side, face)): (usize, (&'static str, Face))| {
                let ends = [face, AROUND[(by + 2) % 4]];
                let bar = |low: f32| plain(turned(([7.0, low, 0.0], [9.0, low + 3.0, 6.0]), by), &ends);
                bone(side.into(), vec![bar(12.0), bar(6.0)], Some((side, "true")))
            };
            std::iter::once(post).chain(sides().map(bars)).collect()
        }
        Shape::Wall => {
            let post = bone("post".into(), vec![plain(([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]), &[])], Some(("up", "true")));
            let part = |(by, (side, _)): (usize, (&'static str, Face)), height: &'static str, up: f32| {
                bone(format!("{side}_{height}"), vec![plain(turned(([5.0, 0.0, 0.0], [11.0, up, 8.0]), by), &[AROUND[(by + 2) % 4]])], Some((side, height)))
            };
            std::iter::once(post).chain(sides().flat_map(|side| [part(side, "low", 14.0), part(side, "tall", 16.0)])).collect()
        }
        Shape::Pane => {
            let middle = ([7.0, 0.0, 7.0], [9.0, 16.0, 9.0]);
            let post = bone("post".into(), vec![pane(middle, &[Face::Down, Face::Up])], None);
            let parts = |(by, (side, face)): (usize, (&'static str, Face))| {
                let along = [Face::Down, Face::Up, AROUND[(by + 1) % 4], AROUND[(by + 3) % 4]];
                [
                    bone(side.into(), vec![pane(turned(([7.0, 0.0, 0.0], [9.0, 16.0, 7.0]), by), &along)], Some((side, "true"))),
                    bone(format!("no_{side}"), vec![pane(middle, &[face])], Some((side, "false"))),
                ]
            };
            std::iter::once(post).chain(sides().flat_map(parts)).collect()
        }
        _ => Vec::new(),
    }
}

/// What the item of a fence or wall is drawn with on Bedrock: a piece of it, as in vanilla. None
/// for a pane, whose item is a picture.
pub fn item(shape: Shape) -> Option<Vec<Element>> {
    let all = |boxes: &[Box3]| Some(boxes.iter().map(|b| plain(*b, &[])).collect());
    match shape {
        Shape::Fence => all(&[
            ([6.0, 0.0, 0.0], [10.0, 16.0, 4.0]),
            ([6.0, 0.0, 12.0], [10.0, 16.0, 16.0]),
            ([7.0, 12.0, 4.0], [9.0, 15.0, 12.0]),
            ([7.0, 6.0, 4.0], [9.0, 9.0, 12.0]),
        ]),
        Shape::Wall => all(&[([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]), ([5.0, 0.0, 0.0], [11.0, 13.0, 4.0]), ([5.0, 0.0, 12.0], [11.0, 13.0, 16.0])]),
        _ => None,
    }
}

/// The name of its geometry on Bedrock and that of the file, and those of its item's. (There is
/// one `_` in them, and two in those of models.)
pub fn geometry(shape: Shape) -> &'static str {
    match shape {
        Shape::Fence => "flint_fence",
        Shape::Wall => "flint_wall",
        _ => "flint_pane",
    }
}

pub fn item_geometry(shape: Shape) -> String {
    format!("{}item", geometry(shape))
}

/// The states with each way it can go on to its sides, in which one walks against the same: for
/// each way the first of its dry ones, and the conditions that say which all are. First the one
/// that joins nothing.
pub fn ways(shape: Shape) -> Vec<(usize, Vec<(&'static str, Vec<&'static str>)>)> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let of = |k: usize| {
        let sides = [0, 1, 2, 3].map(|i| k >> i & 1 == 1);
        let states = (0..count).filter(move |&s| shape.joins(s) == sides);
        let first = states.clone().find(|&s| shape.says(s, "waterlogged") == "false")?;
        Some((first, conditions(shape, states).pop()?))
    };
    (0..16).filter_map(of).collect()
}

/// What one walks against in one of its states and what one points at, in sixteenths of a block:
/// what the block has whose form it has (`Body::form`), so that both editions and the server go by
/// the same.
pub fn boxes(shape: Shape, state: usize) -> (Vec<Box3>, Box3) {
    let reg = registry();
    let body = Body { look: Look::SeeThrough, shape, wet: true, ..Body::default() };
    let form = body.form_state(state);
    let walked = reg.shapes[reg.info(form).shape as usize].iter().map(|b| ([b[0], b[1], b[2]].map(|v| v * 16.0), [b[3], b[4], b[5]].map(|v| v * 16.0)));
    let outline = crate::data::outlines::bounds(form, [0; 3]).unwrap_or([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]).map(|v| (v * 16.0) as f32);
    // (A Bedrock client does not know of a higher one to point at.)
    (walked.collect(), ([outline[0], outline[1], outline[2]], [outline[3], outline[4].min(16.0), outline[5]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::java_blocks::drawn;

    const ALL: [(Shape, &str); 3] = [(Shape::Fence, "oak_fence"), (Shape::Wall, "cobblestone_wall"), (Shape::Pane, "iron_bars")];

    fn count(shape: Shape) -> usize {
        shape.properties().unwrap().iter().map(|p| p.1.len()).product()
    }

    /// The corners of all that is seen of one in one of its states.
    fn seen(shape: Shape, state: usize) -> [f32; 6] {
        let there = bones(shape).into_iter().filter(|b| b.when.is_none_or(|(name, value)| shape.says(state, name) == value));
        there.flat_map(|b| b.elements).fold([16.0, 16.0, 16.0, 0.0, 0.0, 0.0], |all, e| {
            let ends = [e.from, e.to].concat();
            std::array::from_fn(|i| if i < 3 { all[i].min(ends[i]) } else { all[i].max(ends[i]) })
        })
    }

    /// On Bedrock one sees what vanilla's fill, in every state, and walks against what the server
    /// says one does.
    #[test]
    fn they_fill_what_vanillas_fill() {
        let reg = registry();
        for (shape, name) in ALL {
            let theirs = reg.block(name).unwrap();
            for s in 0..count(shape) {
                let state = theirs.base + s as u16;
                // (A wall that lacks a post where it would have one is seen as one that has it.)
                if let Some(outline) = crate::data::outlines::bounds(state, [0; 3]).filter(|_| drawn(shape, s) == s) {
                    assert_eq!(seen(shape, s), outline.map(|v| (v * 16.0) as f32), "{name} {:?}", reg.props(state).collect::<Vec<_>>());
                }
                let (walked, pointed) = boxes(shape, s);
                assert!(!walked.is_empty() && pointed.1[1] <= 16.0);
                let high = if shape == Shape::Pane || shape.joins(s) == [false; 4] { 16.0 } else { 24.0 };
                assert!(walked.iter().all(|(from, to)| (from[1], to[1]) == (0.0, high)), "{name} {s}");
                for (i, joins) in shape.joins(s).into_iter().enumerate() {
                    let ends = |(from, to): &Box3| [from[2] == 0.0, to[0] == 16.0, to[2] == 16.0, from[0] == 0.0][i];
                    assert_eq!(walked.iter().any(ends), joins, "{name} {s} {i}");
                }
            }
            // A way for each combination of sides, with conditions that hold in its states alone.
            let ways = ways(shape);
            assert_eq!((ways.len(), shape.joins(ways[0].0)), (16, [false; 4]));
            for (state, when) in &ways {
                assert_eq!(when.len(), 4);
                for s in 0..count(shape) {
                    let holds = when.iter().all(|(name, values)| values.contains(&shape.says(s, name)));
                    assert_eq!(holds, shape.joins(s) == shape.joins(*state));
                }
            }
        }
        assert!(bones(Shape::Gate).is_empty() && item(Shape::Pane).is_none() && java_models(Shape::Cube).is_empty());
    }

    /// The pictures of fences and walls lie as on a full block beside them. That of a pane goes
    /// across all of it, and its edge has a picture of its own.
    #[test]
    fn pictures_lie_across_them() {
        for shape in [Shape::Fence, Shape::Wall] {
            for e in bones(shape).iter().flat_map(|b| &b.elements).chain(&item(shape).unwrap()) {
                assert!(e.faces.iter().all(|(face, tex)| tex.uv == face.default_uv(e.from, e.to) && tex.key == 0));
            }
        }
        let pane = bones(Shape::Pane);
        assert_eq!(
            pane.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
            ["post", "north", "no_north", "east", "no_east", "south", "no_south", "west", "no_west"]
        );
        // As the game's own models have it, for a pane that runs north to south.
        let face = |bone: usize, face: Face| pane[bone].elements[0].faces.iter().find(|f| f.0 == face).map(|f| (f.1.uv, f.1.key));
        assert_eq!((face(1, Face::West), face(1, Face::East)), (Some(([16.0, 0.0, 9.0, 16.0], 0)), Some(([9.0, 0.0, 16.0, 16.0], 0))));
        assert_eq!((face(5, Face::West), face(5, Face::East)), (Some(([7.0, 0.0, 0.0, 16.0], 0)), Some(([0.0, 0.0, 7.0, 16.0], 0))));
        assert_eq!((face(2, Face::North), face(4, Face::East)), (Some(([9.0, 0.0, 7.0, 16.0], 0)), Some(([7.0, 0.0, 9.0, 16.0], 0))));
        assert_eq!((face(1, Face::Up), face(1, Face::North), face(1, Face::South)), (Some(([7.0, 0.0, 9.0, 7.0], 1)), None, None));
        // And one that runs east to west: from left to right on one side, and so on the other.
        assert_eq!((face(3, Face::South), face(3, Face::North)), (Some(([9.0, 0.0, 16.0, 16.0], 0)), Some(([16.0, 0.0, 9.0, 16.0], 0))));
    }

    /// The models on Java: a post, and one for each side, turned as the game turns them.
    #[test]
    fn they_are_put_together_on_java() {
        for (shape, _) in ALL {
            let used: std::collections::BTreeSet<_> = (0..count(shape)).flat_map(|s| java_parts(shape, s)).map(|p| p.0).collect();
            let known = java_models(shape).iter().map(|m| m.0).filter(|folder| !folder.is_empty());
            assert_eq!(used, known.collect());
        }
        let at = |shape: Shape, want: &[(&str, &str)]| java_parts(shape, want.iter().fold(count(shape) - 1, |s, (k, v)| shape.with(s, k, v)));
        assert_eq!(at(Shape::Fence, &[("west", "false")]), [("fence_post/", 0)]);
        assert_eq!(at(Shape::Fence, &[("east", "true"), ("west", "true")]), [("fence_post/", 0), ("fence_side/", 90), ("fence_side/", 270)]);
        let wall = [("east", "none"), ("north", "low"), ("south", "tall"), ("west", "none"), ("up", "true")];
        assert_eq!(at(Shape::Wall, &wall), [("wall_post/", 0), ("wall_side/", 0), ("wall_side_tall/", 180)]);
        assert_eq!(
            at(Shape::Pane, &[("south", "true"), ("west", "true")]),
            [("pane_post/", 0), ("pane_noside/", 0), ("pane_noside_alt/", 0), ("pane_side_alt/", 0), ("pane_side_alt/", 90)]
        );
    }
}
